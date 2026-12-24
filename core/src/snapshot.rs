use std::collections::{BTreeMap, HashMap, HashSet};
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
const LOG_EXCERPT_BEFORE: usize = 15;
const LOG_EXCERPT_AFTER: usize = 10;
const LOG_EXCERPT_MAX_LINE_CHARS: usize = 300;
const LOG_EXCERPT_MAX_CHARS: usize = 8000;
const TIMELINE_PASSED_MODULES: usize = 5;
pub const AUTOINST_LOG_FILE: &str = "autoinst-log.txt";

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
    pub serial_log_excerpt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial_log_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial_log_start_line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autoinst_log_path: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timeline: Vec<TimelineModule>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineModule {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default)]
    pub result: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepDetail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_start_line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_end_line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FailingModule {
    pub name: String,
    pub category: Option<String>,
    pub result: String,
    pub details: Vec<StepDetail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autoinst_log_excerpt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autoinst_log_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autoinst_log_start_line: Option<u32>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NeedleArea {
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FetchSummary {
    pub fetched: usize,
    pub scanned: usize,
    pub warnings: Vec<String>,
}

pub fn fetch_snapshots(
    client: &OpenQaClient,
    data_dir: &Path,
    options: &FetchOptions,
) -> Result<FetchSummary, Error> {
    fs::create_dir_all(data_dir)?;
    let mut fetched = 0;
    let mut scanned = 0;
    let mut warnings = Vec::new();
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
            build_snapshot(
                client,
                data_dir,
                job.id,
                llm_comment,
                fetched_at,
                details,
                None,
                &mut warnings,
            )?;
            fetched += 1;
        }
        offset += batch_len;
        if batch_len < options.batch_size {
            break;
        }
    }
    Ok(FetchSummary {
        fetched,
        scanned,
        warnings,
    })
}

fn is_failed_or_softfailed_result(result: &str) -> bool {
    matches!(result, "failed" | "softfailed")
}

#[allow(clippy::too_many_arguments)]
fn build_snapshot(
    client: &OpenQaClient,
    data_dir: &Path,
    job_id: u64,
    llm_comment: LlmComment,
    fetched_at: String,
    details: serde_json::Value,
    reuse: Option<&Snapshot>,
    warnings: &mut Vec<String>,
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
        serial_log_excerpt: None,
        serial_log_file: None,
        serial_log_start_line: None,
        autoinst_log_path: None,
        timeline: Vec::new(),
    };
    let autoinst_log = if raw.logs.iter().any(|name| name == "autoinst-log.txt") {
        Some(strip_ansi(
            &client.fetch_log_file(job_id, "autoinst-log.txt")?,
        ))
    } else {
        None
    };
    let autoinst_lines: Vec<&str> = autoinst_log
        .as_deref()
        .map(|log| log.lines().collect())
        .unwrap_or_default();
    if let Some(log) = autoinst_log.as_deref() {
        fs::write(job_dir.join(AUTOINST_LOG_FILE), log)?;
        snapshot.autoinst_log_path = Some(AUTOINST_LOG_FILE.to_string());
    }
    let distri = raw.settings.get("DISTRI").cloned();
    let raw_modules = raw.testresults;
    let failing_flags: Vec<bool> = raw_modules.iter().map(is_failing_module).collect();
    let last_failing = failing_flags.iter().rposition(|failing| *failing);
    let mut selected_indices: Vec<usize> = Vec::new();
    if let Some(last_failing) = last_failing {
        let passed_before: Vec<usize> = (0..last_failing)
            .filter(|index| !failing_flags[*index])
            .collect();
        let start = passed_before.len().saturating_sub(TIMELINE_PASSED_MODULES);
        selected_indices.extend_from_slice(&passed_before[start..]);
        for (index, failing) in failing_flags.iter().enumerate() {
            if *failing && !selected_indices.contains(&index) {
                selected_indices.push(index);
            }
        }
        selected_indices.sort_unstable();
    }
    let mut image_cache = reuse_image_cache(&job_dir, reuse);
    let mut timeline_entries: Vec<(bool, TimelineModule)> = Vec::new();
    for index in selected_indices {
        let module = &raw_modules[index];
        let module_result = module.result.clone().unwrap_or_default();
        let mut steps = module.details.clone();
        for detail in &mut steps {
            detail.text_data = detail.text_data.as_deref().map(strip_ansi);
        }
        ensure_step_images(
            client,
            job_id,
            &job_dir,
            &mut steps,
            distri.as_deref(),
            &mut snapshot,
            &mut image_cache,
            warnings,
        );
        let (log_start_line, log_end_line) = module_log_range(&autoinst_lines, &module.name);
        timeline_entries.push((
            failing_flags[index],
            TimelineModule {
                name: module.name.clone(),
                category: module.category.clone(),
                result: module_result,
                steps,
                log_start_line,
                log_end_line,
            },
        ));
    }
    for (failing, module) in &timeline_entries {
        if !*failing {
            continue;
        }
        let mut failing_module = FailingModule {
            name: module.name.clone(),
            category: module.category.clone(),
            result: module.result.clone(),
            details: module.steps.clone(),
            autoinst_log_excerpt: None,
            autoinst_log_file: None,
            autoinst_log_start_line: None,
        };
        if let Some(log) = autoinst_log.as_deref() {
            let (excerpt, start_line) =
                failure_excerpt_with_start(&autoinst_lines, Some(&module.name))
                    .unwrap_or_else(|| tail_excerpt_with_start(log));
            failing_module.autoinst_log_excerpt = Some(excerpt);
            failing_module.autoinst_log_file = Some(AUTOINST_LOG_FILE.to_string());
            failing_module.autoinst_log_start_line = Some(start_line);
        }
        snapshot.failing_modules.push(failing_module);
    }
    snapshot.timeline = timeline_entries
        .into_iter()
        .map(|(_, module)| module)
        .collect();
    if let Some(serial) = raw.logs.iter().find(|name| name.starts_with("serial")) {
        let log = strip_ansi(&client.fetch_log_file(job_id, serial)?);
        let lines: Vec<&str> = log.lines().collect();
        let (excerpt, start_line) = failure_excerpt_with_start(&lines, None)
            .unwrap_or_else(|| tail_excerpt_with_start(&log));
        snapshot.serial_log_excerpt = Some(excerpt);
        snapshot.serial_log_file = Some(serial.clone());
        snapshot.serial_log_start_line = Some(start_line);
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

fn reuse_image_cache(job_dir: &Path, existing: Option<&Snapshot>) -> ImageCache {
    let mut cache = ImageCache::default();
    let Some(existing) = existing else {
        return cache;
    };
    let timeline_details = existing
        .timeline
        .iter()
        .flat_map(|module| module.steps.iter());
    let failing_details = existing
        .failing_modules
        .iter()
        .flat_map(|module| module.details.iter());
    for detail in failing_details.chain(timeline_details) {
        if let (Some(name), Some(file)) = (
            detail.screenshot.as_deref(),
            detail.screenshot_file.as_deref(),
        ) && job_dir.join(file).is_file()
        {
            cache
                .screenshots
                .insert(name.to_string(), Some(file.to_string()));
        }
        let needle_name = detail.needle.clone().or_else(|| {
            detail
                .needles
                .first()
                .and_then(|candidate| candidate.name.clone())
        });
        if let (Some(name), Some(file)) = (needle_name, detail.needle_image_file.as_deref())
            && job_dir.join(file).is_file()
        {
            cache.needles.insert(name, Some(file.to_string()));
        }
    }
    cache
}

#[derive(Default)]
struct ImageCache {
    screenshots: HashMap<String, Option<String>>,
    needles: HashMap<String, Option<String>>,
}

#[allow(clippy::too_many_arguments)]
fn ensure_step_images(
    client: &OpenQaClient,
    job_id: u64,
    job_dir: &Path,
    details: &mut [StepDetail],
    distri: Option<&str>,
    snapshot: &mut Snapshot,
    cache: &mut ImageCache,
    warnings: &mut Vec<String>,
) {
    let mut stored_screenshots: HashSet<String> = snapshot.screenshots.iter().cloned().collect();
    let mut stored_needles: HashSet<String> = snapshot.needle_images.iter().cloned().collect();
    for detail in details {
        if let Some(screenshot) = detail.screenshot.clone()
            && !screenshot.trim().is_empty()
        {
            if !cache.screenshots.contains_key(&screenshot) {
                let result =
                    fetch_stored_screenshot(client, job_id, job_dir, &screenshot, warnings);
                cache.screenshots.insert(screenshot.clone(), result);
            }
            if let Some(relative) = cache.screenshots.get(&screenshot).cloned().flatten() {
                detail.screenshot_file = Some(relative.clone());
                if stored_screenshots.insert(relative.clone()) {
                    snapshot.screenshots.push(relative);
                }
            }
        }
        let needle_name = detail
            .needle
            .clone()
            .or_else(|| detail.needles.first().and_then(|c| c.name.clone()));
        if let Some(needle_name) = needle_name
            && let Some(distri) = distri
        {
            if !cache.needles.contains_key(&needle_name) {
                let result =
                    fetch_stored_needle(client, job_id, job_dir, distri, &needle_name, warnings);
                cache.needles.insert(needle_name.clone(), result);
            }
            if let Some(relative) = cache.needles.get(&needle_name).cloned().flatten() {
                detail.needle_image_file = Some(relative.clone());
                if stored_needles.insert(relative.clone()) {
                    snapshot.needle_images.push(relative);
                }
            }
        }
    }
}

fn fetch_stored_screenshot(
    client: &OpenQaClient,
    job_id: u64,
    job_dir: &Path,
    screenshot: &str,
    warnings: &mut Vec<String>,
) -> Option<String> {
    let bytes = match client.fetch_screenshot(job_id, screenshot) {
        Ok(bytes) => bytes,
        Err(error) => {
            warnings.push(format!(
                "Warning: skipped screenshot {screenshot} for job {job_id}: {error}"
            ));
            return None;
        }
    };
    let safe = sanitize_filename(screenshot);
    let relative = format!("screenshots/{safe}");
    let screenshot_dir = job_dir.join("screenshots");
    if let Err(error) = fs::create_dir_all(&screenshot_dir)
        .and_then(|_| fs::write(screenshot_dir.join(&safe), &bytes))
    {
        warnings.push(format!(
            "Warning: could not save screenshot {screenshot} for job {job_id}: {error}"
        ));
        return None;
    }
    Some(relative)
}

fn fetch_stored_needle(
    client: &OpenQaClient,
    job_id: u64,
    job_dir: &Path,
    distri: &str,
    needle_name: &str,
    warnings: &mut Vec<String>,
) -> Option<String> {
    match client.fetch_needle_image(distri, needle_name) {
        Ok(Some(bytes)) => {
            let safe_needle = format!("{}.png", sanitize_filename(needle_name));
            let relative = format!("needles/{safe_needle}");
            let needle_dir = job_dir.join("needles");
            if let Err(error) = fs::create_dir_all(&needle_dir)
                .and_then(|_| fs::write(needle_dir.join(&safe_needle), &bytes))
            {
                warnings.push(format!(
                    "Warning: could not save needle {needle_name} for job {job_id}: {error}"
                ));
                None
            } else {
                Some(relative)
            }
        }
        Ok(None) => None,
        Err(error) => {
            warnings.push(format!(
                "Warning: skipped needle {needle_name} for job {job_id}: {error}"
            ));
            None
        }
    }
}

fn module_log_range(lines: &[&str], module: &str) -> (Option<u32>, Option<u32>) {
    let mut first = None;
    let mut last = None;
    for (index, line) in lines.iter().enumerate() {
        if step_module(line) == Some(module) {
            let number = index as u32 + 1;
            first.get_or_insert(number);
            last = Some(number);
        }
    }
    (first, last)
}

fn step_module(line: &str) -> Option<&str> {
    let start = line.find("[step:")? + "[step:".len();
    let end = start + line[start..].find(']')?;
    let mut parts = line[start..end].split(',');
    let _category = parts.next()?;
    let module = parts.next()?;
    if module.is_empty() {
        None
    } else {
        Some(module)
    }
}

fn is_failure_marker(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    if lower.contains("test died") {
        return true;
    }
    if lower.contains("result: fail") {
        return true;
    }
    if lower.contains("called basetest::run_post_fail") {
        return true;
    }
    if lower.contains("post_fail_hook") {
        return true;
    }
    lower.contains("_check_backend_response: match=") && lower.contains("timed out")
}

fn mentions_module(line: &str, module: &str) -> bool {
    if line.contains(&format!("/{module}.pm")) {
        return true;
    }
    if line.contains(&format!("{module}::")) {
        return true;
    }
    line.contains(&format!(",{module},"))
}

fn bound_excerpt_with_start_line(text: String, start_line: u32, max_chars: usize) -> (String, u32) {
    let count = text.chars().count();
    if count <= max_chars {
        return (text, start_line);
    }
    let dropped = count - max_chars;
    let skipped_newlines = text
        .chars()
        .take(dropped)
        .filter(|character| *character == '\n')
        .count();
    let remaining: String = text.chars().skip(dropped).collect();
    (
        remaining,
        start_line.saturating_add(skipped_newlines as u32),
    )
}

fn render_excerpt_with_start(lines: &[&str], marker_index: usize) -> (String, u32) {
    let start = marker_index.saturating_sub(LOG_EXCERPT_BEFORE);
    let end = (marker_index + 1 + LOG_EXCERPT_AFTER).min(lines.len());
    let excerpt = lines[start..end]
        .iter()
        .map(|line| {
            line.chars()
                .take(LOG_EXCERPT_MAX_LINE_CHARS)
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    bound_excerpt_with_start_line(excerpt, start as u32 + 1, LOG_EXCERPT_MAX_CHARS)
}

fn failure_excerpt_with_start(lines: &[&str], module: Option<&str>) -> Option<(String, u32)> {
    let mut current_module: Option<&str> = None;
    for (index, line) in lines.iter().enumerate() {
        if let Some(found) = step_module(line) {
            current_module = Some(found);
        }
        if !is_failure_marker(line) {
            continue;
        }
        let matches = match module {
            None => true,
            Some(name) => current_module == Some(name) || mentions_module(line, name),
        };
        if matches {
            return Some(render_excerpt_with_start(lines, index));
        }
    }
    None
}

fn failure_excerpt_from_lines(lines: &[&str], module: Option<&str>) -> Option<String> {
    failure_excerpt_with_start(lines, module).map(|(excerpt, _)| excerpt)
}

fn tail_excerpt_with_start(content: &str) -> (String, u32) {
    let lines: Vec<&str> = content.lines().collect();
    let start = lines.len().saturating_sub(LOG_TAIL_LINES);
    bound_excerpt_with_start_line(lines[start..].join("\n"), start as u32 + 1, LOG_TAIL_CHARS)
}

pub fn strip_ansi(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '\u{1b}' {
            output.push(character);
            continue;
        }
        match chars.peek().copied() {
            Some('[') => {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            Some(']') => {
                chars.next();
                while let Some(next) = chars.next() {
                    if next == '\u{7}' {
                        break;
                    }
                    if next == '\u{1b}' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            Some(_) => {
                chars.next();
            }
            None => {}
        }
    }
    output
}

pub fn failure_excerpt(log: &str, module: &str) -> Option<String> {
    let cleaned = strip_ansi(log);
    let lines: Vec<&str> = cleaned.lines().collect();
    failure_excerpt_from_lines(&lines, Some(module))
}

pub fn failure_excerpt_any(log: &str) -> Option<String> {
    let cleaned = strip_ansi(log);
    let lines: Vec<&str> = cleaned.lines().collect();
    failure_excerpt_from_lines(&lines, None)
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
    tail_excerpt_with_start(content).0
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

pub fn refresh_snapshots(
    client: &OpenQaClient,
    data_dir: &Path,
    job_id: Option<u64>,
) -> Result<FetchSummary, Error> {
    let mut fetched = 0;
    let mut scanned = 0;
    let mut warnings = Vec::new();
    if let Some(job_id) = job_id {
        scanned += 1;
        refresh_one(client, data_dir, job_id, &mut fetched, &mut warnings);
        return Ok(FetchSummary {
            fetched,
            scanned,
            warnings,
        });
    }
    let mut job_ids = Vec::new();
    if data_dir.exists() {
        for entry in fs::read_dir(data_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.join("snapshot.json").is_file()
                && let Some(name) = path.file_name().and_then(|name| name.to_str())
                && let Ok(job_id) = name.parse::<u64>()
            {
                job_ids.push(job_id);
            }
        }
    }
    job_ids.sort_unstable();
    for job_id in job_ids {
        scanned += 1;
        refresh_one(client, data_dir, job_id, &mut fetched, &mut warnings);
    }
    Ok(FetchSummary {
        fetched,
        scanned,
        warnings,
    })
}

fn refresh_one(
    client: &OpenQaClient,
    data_dir: &Path,
    job_id: u64,
    fetched: &mut usize,
    warnings: &mut Vec<String>,
) {
    match refresh_job(client, data_dir, job_id, warnings) {
        Ok(true) => *fetched += 1,
        Ok(false) => {}
        Err(error) => warnings.push(format!("Warning: could not refresh job {job_id}: {error}")),
    }
}

fn refresh_job(
    client: &OpenQaClient,
    data_dir: &Path,
    job_id: u64,
    warnings: &mut Vec<String>,
) -> Result<bool, Error> {
    let snapshot_path = data_dir.join(job_id.to_string()).join("snapshot.json");
    let existing = if snapshot_path.is_file() {
        Some(load_snapshot(&snapshot_path)?)
    } else {
        None
    };
    let details = client.fetch_job_details(job_id)?;
    let llm_comment = match client.fetch_comments(job_id) {
        Ok(comments) => comments
            .iter()
            .find(|comment| is_llm_comment(&comment.text))
            .and_then(|comment| parse_llm_comment(&comment.text))
            .or_else(|| {
                existing
                    .as_ref()
                    .map(|snapshot| snapshot.llm_comment.clone())
            }),
        Err(error) => {
            if let Some(existing) = existing.as_ref() {
                warnings.push(format!(
                    "Warning: kept existing comment for job {job_id}: {error}"
                ));
                Some(existing.llm_comment.clone())
            } else {
                return Err(error);
            }
        }
    };
    let Some(llm_comment) = llm_comment else {
        warnings.push(format!(
            "Warning: skipped job {job_id}: no LLM investigation comment"
        ));
        return Ok(false);
    };
    let fetched_at = current_timestamp();
    build_snapshot(
        client,
        data_dir,
        job_id,
        llm_comment,
        fetched_at,
        details,
        existing.as_ref(),
        warnings,
    )?;
    Ok(true)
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

pub fn load_snapshots_lenient(data_dir: &Path) -> Result<(Vec<Snapshot>, Vec<String>), Error> {
    let mut snapshots = Vec::new();
    let mut warnings = Vec::new();
    for entry in fs::read_dir(data_dir)? {
        let entry = entry?;
        let snapshot_path = entry.path().join("snapshot.json");
        if !snapshot_path.is_file() {
            continue;
        }
        match load_snapshot(&snapshot_path) {
            Ok(snapshot) => snapshots.push(snapshot),
            Err(error) => warnings.push(format!(
                "Warning: skipped corrupt snapshot {}: {error}",
                snapshot_path.display()
            )),
        }
    }
    snapshots.sort_by_key(|snapshot| snapshot.job_id);
    Ok((snapshots, warnings))
}
