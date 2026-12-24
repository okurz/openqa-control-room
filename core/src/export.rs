use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::error::Error;
use crate::judgment::Judgment;
use crate::taxonomy::{Cause, Evidence, ProductDefect, Severity, derive_product_defect};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conflict {
    Audited {
        job_id: u64,
        audited: String,
        judged: String,
    },
    Disagreement {
        job_id: u64,
    },
}

impl fmt::Display for Conflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Audited {
                job_id,
                audited,
                judged,
            } => write!(
                f,
                "job {job_id}: ticket-audited cause '{audited}' differs from judged cause '{judged}'"
            ),
            Self::Disagreement { job_id } => {
                write!(
                    f,
                    "job {job_id}: players disagree without a two-player majority"
                )
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct AuditedDataset {
    entries: Vec<Map<String, Value>>,
}

impl AuditedDataset {
    pub fn from_json(text: &str) -> Result<Self, Error> {
        let root: Value = serde_json::from_str(text)?;
        let items = match root {
            Value::Array(items) => items,
            Value::Object(mut object) => match object.remove("entries") {
                Some(Value::Array(items)) => items,
                _ => {
                    return Err(Error::InvalidInput(
                        "audited dataset lacks an entries array".to_string(),
                    ));
                }
            },
            _ => {
                return Err(Error::InvalidInput(
                    "audited dataset must be an array or an object".to_string(),
                ));
            }
        };
        let entries = items
            .into_iter()
            .filter_map(|value| match value {
                Value::Object(object) => Some(object),
                _ => None,
            })
            .collect();
        Ok(Self { entries })
    }

    pub fn from_path(path: &Path) -> Result<Self, Error> {
        let text = fs::read_to_string(path)?;
        Self::from_json(&text)
    }

    fn entry_for_job(&self, job_id: u64) -> Option<&Map<String, Value>> {
        self.entries
            .iter()
            .find(|entry| entry.get("job_id").and_then(Value::as_u64) == Some(job_id))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExportResult {
    pub rows: Vec<Value>,
    pub conflicts: Vec<Conflict>,
}

struct Selected<'a> {
    judgment: &'a Judgment,
    source: String,
    confidence: &'static str,
    members: Vec<&'a Judgment>,
}

enum Agreement<'a> {
    Agreed(Selected<'a>),
    Disagreement,
    None,
}

fn select_by_agreement<'a>(players: &BTreeMap<String, &'a Judgment>) -> Agreement<'a> {
    let mut by_axes: BTreeMap<(&'static str, &'static str), Vec<&'a Judgment>> = BTreeMap::new();
    for judgment in players.values() {
        by_axes
            .entry((judgment.blind_cause.as_str(), judgment.evidence.as_str()))
            .or_default()
            .push(*judgment);
    }
    let mut groups: Vec<Vec<&Judgment>> = by_axes
        .into_values()
        .filter(|group| group.len() >= 2)
        .collect();
    if groups.len() == 1 {
        let mut group = groups.remove(0);
        group.sort_by(|left, right| left.player.cmp(&right.player));
        let representative = group[0];
        let names = group
            .iter()
            .map(|judgment| judgment.player.as_str())
            .collect::<Vec<_>>()
            .join("+");
        return Agreement::Agreed(Selected {
            judgment: representative,
            source: format!("control-room:agreement:{names}"),
            confidence: "plausible",
            members: group,
        });
    }
    if !groups.is_empty() || players.len() > 1 {
        Agreement::Disagreement
    } else {
        Agreement::None
    }
}

fn base_row(selected: &Selected<'_>) -> Map<String, Value> {
    let judgment = selected.judgment;
    let mut row = Map::new();
    row.insert("job_id".to_string(), json!(judgment.job_id));
    row.insert("test_name".to_string(), json!(judgment.test_name));
    row.insert("cause".to_string(), json!(judgment.blind_cause.as_str()));
    row.insert("cause_confidence".to_string(), json!(selected.confidence));
    row.insert("cause_source".to_string(), json!(selected.source));
    row.insert(
        "product_defect".to_string(),
        json!(judgment.blind_product_defect().as_str()),
    );
    row.insert(
        "revised_cause".to_string(),
        json!(
            judgment
                .cause_rating
                .revised_cause()
                .map(crate::taxonomy::Cause::as_str)
        ),
    );
    row.insert(
        "label".to_string(),
        json!(judgment.blind_cause.dataset_label()),
    );
    row.insert("confidence".to_string(), json!(selected.confidence));
    row.insert("evidence".to_string(), json!(judgment.evidence.as_str()));
    let members = &selected.members;
    let first = members.first().copied().unwrap_or(judgment);
    let same_severity = members
        .iter()
        .all(|member| member.severity == first.severity);
    let severity = if same_severity {
        first.severity.as_str()
    } else {
        Severity::Unknown.as_str()
    };
    row.insert("severity".to_string(), json!(severity));
    let same_reasons = members.iter().all(|member| member.reasons == first.reasons);
    if same_reasons {
        row.insert("reason_rating".to_string(), json!(first.reasons.as_str()));
    }
    row.insert(
        "definitions_version".to_string(),
        json!(judgment.definitions_version),
    );
    row.insert("scored".to_string(), json!(true));
    row
}

fn normalize_cause_text(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "infra" | "infrastructure" | "infrastructure problem" => "infrastructure".to_string(),
        "product" | "product bug" => "product".to_string(),
        "test" | "test issue" => "test".to_string(),
        other => other.to_string(),
    }
}

fn audited_cause(entry: &Map<String, Value>) -> Option<String> {
    if let Some(cause) = entry.get("cause").and_then(Value::as_str) {
        return Some(normalize_cause_text(cause));
    }
    entry
        .get("label")
        .and_then(Value::as_str)
        .map(normalize_cause_text)
}

fn label_for_cause(cause: &str) -> &'static str {
    match cause {
        "product" => "product",
        "test" => "test",
        "infrastructure" => "infra",
        _ => "unclear",
    }
}

fn product_defect_for(entry: &Map<String, Value>, cause: &str) -> String {
    let evidence = match entry.get("evidence").and_then(Value::as_str) {
        Some(value) if value.eq_ignore_ascii_case(Evidence::Insufficient.as_str()) => {
            Evidence::Insufficient
        }
        _ => Evidence::Decisive,
    };
    let parsed_cause = match cause {
        "product" => Some(Cause::Product),
        "test" => Some(Cause::Test),
        "infrastructure" => Some(Cause::Infrastructure),
        _ => None,
    };
    match parsed_cause {
        Some(parsed) => derive_product_defect(parsed, evidence).as_str().to_string(),
        None => ProductDefect::Unproven.as_str().to_string(),
    }
}

fn copy_missing(target: &mut Map<String, Value>, source: &Map<String, Value>, key: &str) {
    if !target.contains_key(key) {
        target.extend(
            source
                .get(key)
                .cloned()
                .map(|value| (key.to_string(), value)),
        );
    }
}

fn merge_audited(
    mut audited: Map<String, Value>,
    generated: &Map<String, Value>,
) -> (Map<String, Value>, Option<String>, String) {
    let audited_cause = audited_cause(&audited);
    let judged_cause = generated
        .get("cause")
        .and_then(Value::as_str)
        .unwrap_or(Cause::Test.as_str())
        .to_string();
    let cause = audited_cause
        .clone()
        .unwrap_or_else(|| judged_cause.clone());
    if !audited.contains_key("cause") {
        audited.insert("cause".to_string(), json!(cause));
    }
    if !audited.contains_key("label") {
        audited.insert("label".to_string(), json!(label_for_cause(&cause)));
    }
    copy_missing(&mut audited, generated, "evidence");
    if !audited.contains_key("product_defect") {
        let defect = product_defect_for(&audited, &cause);
        audited.insert("product_defect".to_string(), json!(defect));
    }
    let confidence = generated
        .get("cause_confidence")
        .cloned()
        .unwrap_or(json!("certain"));
    if !audited.contains_key("cause_confidence") {
        audited.insert("cause_confidence".to_string(), confidence.clone());
    }
    if !audited.contains_key("confidence") {
        audited.insert("confidence".to_string(), confidence.clone());
    }
    if !audited.contains_key("cause_source") {
        let reference = audited
            .get("reference")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        audited.insert(
            "cause_source".to_string(),
            json!(format!("ticket-audited:{reference}")),
        );
    }
    copy_missing(&mut audited, generated, "severity");
    copy_missing(&mut audited, generated, "reason_rating");
    copy_missing(&mut audited, generated, "test_name");
    copy_missing(&mut audited, generated, "definitions_version");
    let label = audited
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if label == "unclear" {
        audited.insert("scored".to_string(), json!(false));
    } else if !audited.contains_key("scored") {
        audited.insert("scored".to_string(), json!(true));
    }
    (audited, audited_cause, judged_cause)
}

pub fn export_agreed_judgments(
    judgments: &[Judgment],
    audited: Option<&AuditedDataset>,
    maintainer: Option<&str>,
) -> Result<ExportResult, Error> {
    let mut by_job: BTreeMap<u64, BTreeMap<String, &Judgment>> = BTreeMap::new();
    for judgment in judgments {
        by_job
            .entry(judgment.job_id)
            .or_default()
            .insert(judgment.player.clone(), judgment);
    }
    let mut rows = Vec::new();
    let mut conflicts = Vec::new();
    for (job_id, players) in by_job {
        let selection = match maintainer.and_then(|name| players.get(name)) {
            Some(judgment) => Agreement::Agreed(Selected {
                judgment,
                source: format!("control-room:maintainer:{}", maintainer.unwrap_or_default()),
                confidence: "certain",
                members: vec![judgment],
            }),
            None => select_by_agreement(&players),
        };
        let selected = match selection {
            Agreement::Agreed(selected) => selected,
            Agreement::Disagreement => {
                conflicts.push(Conflict::Disagreement { job_id });
                continue;
            }
            Agreement::None => continue,
        };
        let generated = base_row(&selected);
        if let Some(dataset) = audited
            && let Some(existing) = dataset.entry_for_job(job_id)
        {
            let (merged, audited_cause, judged_cause) = merge_audited(existing.clone(), &generated);
            if let Some(audited_cause) = audited_cause
                && audited_cause != judged_cause
            {
                conflicts.push(Conflict::Audited {
                    job_id,
                    audited: audited_cause,
                    judged: judged_cause,
                });
            }
            rows.push(Value::Object(merged));
            continue;
        }
        rows.push(Value::Object(generated));
    }
    Ok(ExportResult { rows, conflicts })
}
