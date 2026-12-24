use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::client::OpenQaClient;
use crate::comment::{LlmComment, is_llm_comment, parse_llm_comment};
use crate::error::Error;
use crate::taxonomy::Novelty;

const SETTINGS_OF_INTEREST: &[&str] = &[
    "DISTRI",
    "VERSION",
    "FLAVOR",
    "ARCH",
    "BUILD",
    "TEST",
    "TEST_SUITE_NAME",
    "MACHINE",
    "WORKER_CLASS",
    "DESKTOP",
    "ISO",
    "YAML_SCHEDULE",
    "JOB_DESCRIPTION",
];

const LOG_TAIL_LINES: usize = 40;
const LOG_TAIL_CHARS: usize = 8000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub job_id: u64,
    pub name: String,
    pub test: Option<String>,
    pub result: String,
    pub group: Option<String>,
    pub group_id: Option<u64>,
    pub settings: BTreeMap<String, String>,
    pub fetched_at: String,
    pub novelty: Novelty,
    pub llm_comment: LlmComment,
    pub failing_modules: Vec<FailingModule>,
    pub screenshots: Vec<String>,
    pub needle_images: Vec<String>,
    pub log_tails: LogTails,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FailingModule {
    pub name: String,
    pub category: Option<String>,
    pub result: String,
    pub details: Vec<StepDetail>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StepDetail {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_data: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub area: Vec<NeedleArea>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needles: Vec<NeedleCandidate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshot_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needle_image_file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NeedleArea {
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub w: Option<f64>,
    #[serde(default)]
    pub h: Option<f64>,
    #[serde(default)]
    pub similarity: Option<f64>,
    #[serde(default)]
    pub result: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeedleCandidate {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LogTails {
    pub autoinst_log_tail: Option<String>,
    pub serial_log_tail: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawJob {
    id: u64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    group_id: Option<u64>,
    #[serde(default)]
    test: Option<String>,
    #[serde(default)]
    settings: BTreeMap<String, String>,
    #[serde(default)]
    logs: Vec<String>,
    #[serde(default)]
    testresults: Vec<RawModule>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawModule {
    name: String,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    details: Vec<StepDetail>,
}

#[derive(Debug, Clone)]
pub struct FetchOptions {
    pub limit: usize,
    pub group_id: Option<u64>,
    pub batch_size: u32,
}

impl Default for FetchOptions {
    fn default() -> Self {
        Self {
            limit: 50,
            group_id: None,
            batch_size: 100,
        }
    }
}

impl FetchOptions {
    pub fn with_limit(limit: usize) -> Self {
        Self {
            limit,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FetchSummary {
    pub fetched: usize,
    pub scanned: usize,
}

pub fn fetch_snapshots(
    client: &OpenQaClient,
    data_dir: &Path,
    options: &FetchOptions,
) -> Result<FetchSummary, Error> {
    fs::create_dir_all(data_dir)?;
    let mut fetched = 0;
    let mut scanned = 0;
    let mut offset = 0_u32;
    while fetched < options.limit {
        let jobs = client.list_jobs(options.group_id, options.batch_size, offset)?;
        if jobs.is_empty() {
            break;
        }
        let batch_len = jobs.len() as u32;
        for job in jobs {
            if fetched >= options.limit {
                break;
            }
            scanned += 1;
            if !job
                .result
                .as_deref()
                .is_some_and(is_failed_or_softfailed_result)
            {
                continue;
            }
            let comments = client.fetch_comments(job.id)?;
            let llm_comment = comments
                .iter()
                .find(|comment| is_llm_comment(&comment.text))
                .and_then(|comment| parse_llm_comment(&comment.text));
            let Some(llm_comment) = llm_comment else {
                continue;
            };
            let details = client.fetch_job_details(job.id)?;
            let fetched_at = current_timestamp();
            build_snapshot(client, data_dir, job.id, llm_comment, fetched_at, details)?;
            fetched += 1;
        }
        offset += batch_len;
        if batch_len < options.batch_size {
            break;
        }
    }
    Ok(FetchSummary { fetched, scanned })
}

fn is_failed_or_softfailed_result(result: &str) -> bool {
    matches!(result, "failed" | "softfailed")
}

fn build_snapshot(
    client: &OpenQaClient,
    data_dir: &Path,
    job_id: u64,
    llm_comment: LlmComment,
    fetched_at: String,
    details: serde_json::Value,
) -> Result<Snapshot, Error> {
    let raw: RawJob = serde_json::from_value(details)?;
    let job_dir = data_dir.join(job_id.to_string());
    fs::create_dir_all(&job_dir)?;
    let settings = select_settings(&raw.settings);
    let current_build = raw.settings.get("BUILD").cloned();
    let history = client.fetch_job_history(job_id)?;
    let novelty = compute_novelty(job_id, current_build.as_deref(), &history);
    let mut snapshot = Snapshot {
        job_id: raw.id,
        name: raw.name.unwrap_or_default(),
        test: raw.test,
        result: raw.result.unwrap_or_default(),
        group: raw.group,
        group_id: raw.group_id,
        settings,
        fetched_at,
        novelty,
        llm_comment,
        failing_modules: Vec::new(),
        screenshots: Vec::new(),
        needle_images: Vec::new(),
        log_tails: LogTails::default(),
    };
    let distri = raw.settings.get("DISTRI").cloned();
    for module in raw.testresults.into_iter().filter(is_failing_module) {
        let module_result = module.result.unwrap_or_default();
        let mut failing = FailingModule {
            name: module.name,
            category: module.category,
            result: module_result,
            details: module.details,
        };
        save_failing_step_images(
            client,
            job_id,
            &job_dir,
            &mut failing,
            distri.as_deref(),
            &mut snapshot,
        )?;
        snapshot.failing_modules.push(failing);
    }
    if raw.logs.iter().any(|name| name == "autoinst-log.txt") {
        let text = client.fetch_log_file(job_id, "autoinst-log.txt")?;
        snapshot.log_tails.autoinst_log_tail = Some(tail_excerpt(&text));
    }
    if let Some(serial) = raw.logs.iter().find(|name| name.starts_with("serial")) {
        let text = client.fetch_log_file(job_id, serial)?;
        snapshot.log_tails.serial_log_tail = Some(tail_excerpt(&text));
    }
    let serialized = format!("{}\n", serde_json::to_string_pretty(&snapshot)?);
    fs::write(job_dir.join("snapshot.json"), serialized)?;
    Ok(snapshot)
}

fn is_failing_module(module: &RawModule) -> bool {
    module
        .result
        .as_deref()
        .is_some_and(is_failed_or_softfailed_result)
}

fn select_settings(settings: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut selected = BTreeMap::new();
    for key in SETTINGS_OF_INTEREST {
        if let Some(value) = settings.get(*key) {
            selected.insert((*key).to_string(), value.clone());
        }
    }
    selected
}

fn is_failing_step_result(result: &str) -> bool {
    matches!(result, "fail" | "failed" | "softfail" | "softfailed")
}

fn failing_step_indices(details: &[StepDetail]) -> Vec<usize> {
    let failing: Vec<usize> = details
        .iter()
        .enumerate()
        .filter(|(_, detail)| {
            detail.screenshot.is_some()
                && detail.result.as_deref().is_some_and(is_failing_step_result)
        })
        .map(|(index, _)| index)
        .collect();
    if !failing.is_empty() {
        return failing;
    }
    details
        .iter()
        .enumerate()
        .rev()
        .find(|(_, detail)| detail.screenshot.is_some())
        .map(|(index, _)| vec![index])
        .unwrap_or_default()
}

fn save_failing_step_images(
    client: &OpenQaClient,
    job_id: u64,
    job_dir: &Path,
    module: &mut FailingModule,
    distri: Option<&str>,
    snapshot: &mut Snapshot,
) -> Result<(), Error> {
    for index in failing_step_indices(&module.details) {
        let detail = &mut module.details[index];
        let screenshot = detail.screenshot.clone().unwrap_or_default();
        let bytes = client.fetch_screenshot(job_id, &screenshot)?;
        let safe = sanitize_filename(&screenshot);
        let relative = format!("screenshots/{safe}");
        let screenshot_dir = job_dir.join("screenshots");
        fs::create_dir_all(&screenshot_dir)?;
        fs::write(screenshot_dir.join(&safe), &bytes)?;
        detail.screenshot_file = Some(relative.clone());
        snapshot.screenshots.push(relative);
        let needle_name = detail
            .needle
            .clone()
            .or_else(|| detail.needles.first().and_then(|c| c.name.clone()));
        if let Some(needle_name) = needle_name
            && let Some(distri) = distri
            && let Some(bytes) = client.fetch_needle_image(distri, &needle_name)?
        {
            let safe_needle = format!("{}.png", sanitize_filename(&needle_name));
            let relative = format!("needles/{safe_needle}");
            let needle_dir = job_dir.join("needles");
            fs::create_dir_all(&needle_dir)?;
            fs::write(needle_dir.join(&safe_needle), &bytes)?;
            detail.needle_image_file = Some(relative.clone());
            snapshot.needle_images.push(relative);
        }
    }
    Ok(())
}

pub fn compute_novelty(
    job_id: u64,
    current_build: Option<&str>,
    history: &[crate::client::HistoryJob],
) -> Novelty {
    let previous = history
        .iter()
        .filter(|job| {
            let same_build = match (job.settings.get("BUILD").map(String::as_str), current_build) {
                (Some(build), Some(current)) => build == current,
                _ => false,
            };
            job.id < job_id
                && !same_build
                && job
                    .result
                    .as_deref()
                    .is_some_and(|result| matches!(result, "passed" | "failed" | "softfailed"))
        })
        .max_by_key(|job| job.id);
    match previous {
        None => Novelty::Unknown,
        Some(job) if job.result.as_deref() == Some("passed") => Novelty::New,
        Some(_) => Novelty::Recurring,
    }
}

pub fn sanitize_filename(name: &str) -> String {
    let mut sanitized = String::new();
    for character in name.chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
            sanitized.push(character);
        } else {
            sanitized.push('_');
        }
    }
    if sanitized.is_empty() {
        "file".to_string()
    } else {
        sanitized
    }
}

pub fn tail_excerpt(content: &str) -> String {
    let lines: Vec<&str> = content.lines().collect();
    let start = lines.len().saturating_sub(LOG_TAIL_LINES);
    let tail = lines[start..].join("\n");
    if tail.chars().count() > LOG_TAIL_CHARS {
        tail.chars()
            .skip(tail.chars().count() - LOG_TAIL_CHARS)
            .collect()
    } else {
        tail
    }
}

fn current_timestamp() -> String {
    let now = OffsetDateTime::now_utc();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

pub fn load_snapshot(path: &Path) -> Result<Snapshot, Error> {
    let text = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text)?)
}

pub fn load_snapshots(data_dir: &Path) -> Result<Vec<Snapshot>, Error> {
    let mut snapshots = Vec::new();
    for entry in fs::read_dir(data_dir)? {
        let entry = entry?;
        let snapshot_path = entry.path().join("snapshot.json");
        if snapshot_path.is_file() {
            snapshots.push(load_snapshot(&snapshot_path)?);
        }
    }
    snapshots.sort_by_key(|snapshot| snapshot.job_id);
    Ok(snapshots)
}
