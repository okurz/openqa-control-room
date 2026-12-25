use crate::comment::sanitize_note;
use crate::judgment::{EvidenceMark, Judgment};
use crate::snapshot::Snapshot;
use crate::taxonomy::{Cause, ProductDefect};

pub const MAX_REPORT_NOTE_CHARS: usize = 500;
pub const MAX_REPORT_SUMMARY_CHARS: usize = 1000;

const PROGRESS_TEST_ISSUE_URL: &str =
    "https://progress.opensuse.org/projects/openqatests/issues/new";
const PROGRESS_OPENQA_ISSUE_URL: &str =
    "https://progress.opensuse.org/projects/openqav3/issues/new";
const BUGZILLA_OPENSUSE_URL: &str = "https://bugzilla.opensuse.org/enter_bug.cgi";
const BUGZILLA_SUSE_URL: &str = "https://bugzilla.suse.com/enter_bug.cgi";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportActionKind {
    ProductBug,
    TestIssue,
}

impl ReportActionKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::ProductBug => "Report product bug",
            Self::TestIssue => "Report test issue",
        }
    }
}

pub fn report_actions_for_judgment(judgment: &Judgment) -> Vec<ReportActionKind> {
    let mut actions = Vec::new();
    if judgment.product_defect() == ProductDefect::Yes {
        actions.push(ReportActionKind::ProductBug);
    }
    if matches!(judgment.cause, Cause::Test | Cause::Infrastructure) {
        actions.push(ReportActionKind::TestIssue);
    }
    actions
}

#[derive(Debug, Clone, Copy)]
pub struct ReportContext<'a> {
    pub host: &'a str,
    pub snapshot: &'a Snapshot,
    pub judgment: &'a Judgment,
    pub module: &'a str,
    pub step: u64,
}

pub fn product_bug_report_url(
    host: &str,
    snapshot: &Snapshot,
    judgment: &Judgment,
    module: &str,
    step: u64,
) -> Option<String> {
    ReportContext {
        host,
        snapshot,
        judgment,
        module,
        step,
    }
    .product_bug_url()
}

pub fn test_issue_report_url(
    host: &str,
    snapshot: &Snapshot,
    judgment: &Judgment,
    module: &str,
    step: u64,
) -> Option<String> {
    ReportContext {
        host,
        snapshot,
        judgment,
        module,
        step,
    }
    .test_issue_url()
}

impl ReportContext<'_> {
    fn base_host(&self) -> Option<&str> {
        let host = self.host.trim().trim_end_matches('/');
        if host.is_empty() { None } else { Some(host) }
    }

    fn effective_module(&self) -> &str {
        let module = self.module.trim();
        if module.is_empty() { "unknown" } else { module }
    }

    fn effective_step(&self) -> u64 {
        self.step.max(1)
    }

    pub fn job_url(&self) -> Option<String> {
        let host = self.base_host()?;
        Some(format!("{host}/tests/{}", self.snapshot.job_id))
    }

    pub fn step_url(&self) -> Option<String> {
        let host = self.base_host()?;
        Some(format!(
            "{host}/tests/{}/modules/{}/steps/{}",
            self.snapshot.job_id,
            encode_path_segment(self.effective_module()),
            self.effective_step()
        ))
    }

    pub fn latest_url(&self) -> Option<String> {
        let host = self.base_host()?;
        let settings = &self.snapshot.settings;
        let value = |key: &str| settings.get(key).map(String::as_str).unwrap_or("");
        let query = [
            ("arch", value("ARCH")),
            ("distri", value("DISTRI")),
            ("flavor", value("FLAVOR")),
            ("machine", value("MACHINE")),
            ("test", value("TEST")),
            ("version", value("VERSION")),
        ]
        .into_iter()
        .map(|(key, value)| format!("{key}={}", encode_query_component(value)))
        .collect::<Vec<_>>()
        .join("&");
        Some(format!("{host}/tests/latest?{query}"))
    }

    pub fn product_bug_url(&self) -> Option<String> {
        let step_url = self.step_url()?;
        let distri = self
            .snapshot
            .settings
            .get("DISTRI")
            .map(String::as_str)
            .unwrap_or("")
            .trim();
        let Some(base) = bugzilla_base(distri) else {
            return Some(step_url);
        };
        let job_url = self.job_url()?;
        let latest = self.latest_url()?;
        let module = self.effective_module();
        let build = build_of(self.snapshot);
        let (product_name, distri_name) = bugzilla_product(self.snapshot);
        let product = format!("{distri_name} {product_name}");
        let body = self.body(&job_url, &step_url, &latest);
        let query = encode_query(&[
            (
                "short_desc",
                format!("[QE][Build {build}] openQA test fails in {module}"),
            ),
            ("comment", body),
            ("product", product),
            ("bug_file_loc", step_url),
            ("cf_foundby", "openQA".to_string()),
            ("cf_blocker", "Yes".to_string()),
        ]);
        Some(format!("{base}?{query}"))
    }

    pub fn test_issue_url(&self) -> Option<String> {
        let step_url = self.step_url()?;
        let job_url = self.job_url()?;
        let latest = self.latest_url()?;
        let module = self.effective_module();
        let body = self.body(&job_url, &step_url, &latest);
        let query = encode_query(&[
            ("issue[subject]", format!("test fails in {module}")),
            ("issue[description]", body),
            ("issue[category_id]", "152".to_string()),
        ]);
        Some(format!("{PROGRESS_TEST_ISSUE_URL}?{query}"))
    }

    fn body(&self, job_url: &str, step_url: &str, latest: &str) -> String {
        let snapshot = self.snapshot;
        let module = self.effective_module();
        let scenario = scenario_name(snapshot);
        let description = snapshot
            .settings
            .get("JOB_DESCRIPTION")
            .map(String::as_str)
            .unwrap_or("");
        let build = build_of(snapshot);
        let first_known_bad = format!("[{build}]({job_url}) (current job)");
        let verdict = verdict_section(
            snapshot,
            self.judgment,
            module,
            self.effective_step(),
            job_url,
        );
        format!(
            "## Observation\n\nopenQA test in scenario `{scenario}` fails in\n[{module}]({step_url})\n\n## Test suite description\n{description}\n\n## Reproducible\n\nFails since (at least) Build {first_known_bad}\n\n## Expected result\n\nLast good: (unknown) (or more recent)\n\n## Further details\n\nAlways latest result in this scenario: [latest]({latest})\n\n{verdict}"
        )
    }
}

fn bugzilla_base(distri: &str) -> Option<&'static str> {
    match distri {
        "sle" | "sle-micro" | "caasp" | "alp" => Some(BUGZILLA_SUSE_URL),
        "opensuse" | "kubic" | "microos" => Some(BUGZILLA_OPENSUSE_URL),
        "openqa" => Some(PROGRESS_OPENQA_ISSUE_URL),
        _ => None,
    }
}

fn bugzilla_product(snapshot: &Snapshot) -> (String, String) {
    let raw_distri = snapshot
        .settings
        .get("DISTRI")
        .map(String::as_str)
        .unwrap_or("");
    let mut distri_name = bugzilla_distri_name(raw_distri).to_string();
    let product_name = bugzilla_product_name(snapshot, raw_distri, &mut distri_name);
    (product_name, distri_name)
}

fn bugzilla_distri_name(raw_distri: &str) -> &'static str {
    match raw_distri {
        "sle" => "SUSE Linux Enterprise",
        "sle-micro" => "SUSE Linux",
        "opensuse" => "openSUSE",
        "caasp" => "SUSE CaaS Platform",
        "kubic" | "microos" => "openSUSE",
        "alp" => "ALP",
        _ => "UNKNOWN DISTRI",
    }
}

fn bugzilla_product_name(
    snapshot: &Snapshot,
    raw_distri: &str,
    distri_name: &mut String,
) -> String {
    let flavor = setting(snapshot, "FLAVOR");
    let version = setting(snapshot, "VERSION");
    match raw_distri {
        "sle" => sle_product(&flavor, &version, distri_name),
        "sle-micro" => sle_micro_product(&version),
        "opensuse" | "microos" => opensuse_product(&version),
        "caasp" => caasp_product(&version),
        "openqa" => "openQA".to_string(),
        _ => String::new(),
    }
}

fn sle_product(flavor: &str, version: &str, distri_name: &mut String) -> String {
    let subproduct = flavor
        .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
        .next()
        .unwrap_or("");
    if subproduct.is_empty() {
        return String::new();
    }
    let version = version.replace('-', " ");
    let version = if subproduct == "Server" && version == "12" {
        "12 (SLES 12)".to_string()
    } else {
        version
    };
    let sle_product = match subproduct {
        "Desktop" => "Desktop",
        "SAP" => "for SAP Applications",
        "Server" | "Leanos" | "Installer" => "Server",
        _ => "Server",
    };
    let public = match sle_product {
        "Server" => Some("Server"),
        "Desktop" => Some("Desktop"),
        _ => None,
    };
    if let Some(public) = public
        && is_public_sle_version(&version)
    {
        *distri_name = format!("PUBLIC {distri_name}");
        return format!("{public} {version}");
    }
    format!("{sle_product} {version}")
}

fn is_public_sle_version(version: &str) -> bool {
    let mut tokens = version.split_whitespace();
    let Some(major) = tokens.next().and_then(|value| value.parse::<u32>().ok()) else {
        return false;
    };
    let Some(service_pack) = tokens
        .next()
        .and_then(|value| value.strip_prefix("SP"))
        .and_then(|value| value.parse::<u32>().ok())
    else {
        return false;
    };
    major == 15 && service_pack >= 3
}

fn sle_micro_product(version: &str) -> String {
    let product = format!("Micro {version}");
    if version == "6.1" || version == "6.2" {
        product
    } else {
        format!("Enterprise {product}")
    }
}

fn opensuse_product(version: &str) -> String {
    if version == "Tumbleweed" {
        "Tumbleweed".to_string()
    } else {
        "Distribution".to_string()
    }
}

fn caasp_product(version: &str) -> String {
    let mut result = String::new();
    let mut removed = false;
    let characters: Vec<char> = version.chars().collect();
    let mut index = 0;
    while index < characters.len() {
        if !removed
            && characters[index] == '.'
            && characters.get(index + 1).is_some_and(char::is_ascii_digit)
        {
            removed = true;
            index += 2;
            continue;
        }
        result.push(characters[index]);
        index += 1;
    }
    result
}

fn setting(snapshot: &Snapshot, key: &str) -> String {
    snapshot
        .settings
        .get(key)
        .map(|value| value.trim().to_string())
        .unwrap_or_default()
}

fn build_of(snapshot: &Snapshot) -> String {
    let build = setting(snapshot, "BUILD");
    if build.is_empty() {
        "unknown".to_string()
    } else {
        build
    }
}

fn scenario_name(snapshot: &Snapshot) -> String {
    let value = |key: &str| snapshot.settings.get(key).map(String::as_str).unwrap_or("");
    let mut scenario = format!(
        "{}-{}-{}-{}-{}",
        value("DISTRI"),
        value("VERSION"),
        value("FLAVOR"),
        value("ARCH"),
        value("TEST")
    );
    let machine = value("MACHINE");
    if !machine.is_empty() {
        scenario.push('@');
        scenario.push_str(machine);
    }
    scenario
}

fn verdict_section(
    snapshot: &Snapshot,
    judgment: &Judgment,
    module: &str,
    step: u64,
    job_url: &str,
) -> String {
    let location = evidence_location(judgment.evidence_mark.as_ref());
    let note = judgment
        .note
        .as_deref()
        .map(|note| clean_text(&sanitize_note(note), MAX_REPORT_NOTE_CHARS))
        .filter(|note| !note.is_empty())
        .map(|note| format!("- note: {note}\n"))
        .unwrap_or_default();
    let llm = &snapshot.llm_comment;
    let classification = llm.classification.map(Cause::as_str).unwrap_or("unknown");
    let summary = clean_text(&llm.summary, MAX_REPORT_SUMMARY_CHARS);
    let summary = if summary.is_empty() {
        "none".to_string()
    } else {
        summary
    };
    let rating = format!(
        "cause {} · BISECT {} · Restart {} · reasons {}",
        judgment.cause_rating.agreement(),
        judgment.bisect.as_str(),
        judgment.restart.as_str(),
        judgment.reasons.as_str()
    );
    format!(
        "## Control Room verdict\n\n- cause: {}\n- evidence: {}\n- product defect: {}\n- severity: {}\n- score: {}\n- module: {module} step: {step}\n- evidence location: {location}\n{note}- job: {job_url}\n- LLM verdict classification: {classification}\n- LLM verdict summary: {summary}\n- rating: {rating}",
        judgment.cause.as_str(),
        judgment.evidence.as_str(),
        judgment.product_defect().as_str(),
        judgment.severity.as_str(),
        judgment.score()
    )
}

fn evidence_location(mark: Option<&EvidenceMark>) -> String {
    match mark {
        Some(EvidenceMark::LogLineRange {
            file,
            start_line,
            end_line,
        }) => {
            if start_line == end_line {
                format!("log {file}:{start_line}")
            } else {
                format!("log {file}:{start_line}-{end_line}")
            }
        }
        Some(EvidenceMark::ScreenshotRegion {
            screenshot,
            x,
            y,
            width,
            height,
            module,
            step,
        }) => {
            let mut location = format!("screenshot {screenshot} region {x},{y} {width}x{height}");
            if let Some(module) = module {
                location.push_str(&format!(" module {module}"));
            }
            if let Some(step) = step {
                location.push_str(&format!(" step {step}"));
            }
            location
        }
        None => "none".to_string(),
    }
}

fn clean_text(value: &str, max_chars: usize) -> String {
    let cleaned: String = value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if cleaned.chars().count() <= max_chars {
        return cleaned;
    }
    let mut shortened: String = cleaned.chars().take(max_chars.saturating_sub(3)).collect();
    shortened.push_str("...");
    shortened
}

fn encode_component(value: &str, space: Option<char>) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else if byte == b' ' {
            match space {
                Some(space) => encoded.push(space),
                None => encoded.push_str("%20"),
            }
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn encode_path_segment(value: &str) -> String {
    encode_component(value, None)
}

fn encode_query_component(value: &str) -> String {
    encode_component(value, Some('+'))
}

fn encode_query(params: &[(&str, String)]) -> String {
    params
        .iter()
        .map(|(key, value)| {
            format!(
                "{}={}",
                encode_query_component(key),
                encode_query_component(value)
            )
        })
        .collect::<Vec<_>>()
        .join("&")
}
