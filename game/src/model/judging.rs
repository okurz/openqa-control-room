use ocr_core::{
    Cause, CauseRating, GateRating, MissingReason, ProductDefect, ReasonRating, Severity,
};
use serde::{Deserialize, Serialize};

use super::room::MachineOutcome;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CauseChoice {
    AgreeWithLlm,
    Keep(Cause),
    Revise(Cause),
}

impl CauseChoice {
    pub fn rating(&self) -> CauseRating {
        match self {
            Self::AgreeWithLlm => CauseRating::Agree,
            Self::Keep(_) => CauseRating::DisagreeKeep,
            Self::Revise(cause) => CauseRating::Revised(*cause),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::AgreeWithLlm => "Agree with LLM classification".to_string(),
            Self::Keep(cause) => format!("Keep my cause: {}", cause.as_str()),
            Self::Revise(cause) => format!("Change to: {}", cause.as_str()),
        }
    }
}

pub fn cause_choices(matches: Option<bool>, blind: Cause) -> Vec<CauseChoice> {
    if matches == Some(true) {
        return vec![CauseChoice::AgreeWithLlm];
    }
    let mut choices = vec![CauseChoice::Keep(blind)];
    for cause in [Cause::Infrastructure, Cause::Test, Cause::Product] {
        if cause != blind {
            choices.push(CauseChoice::Revise(cause));
        }
    }
    choices
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RatingDraft {
    pub cause: Option<CauseRating>,
    pub bisect: Option<GateRating>,
    pub restart: Option<GateRating>,
    pub reasons: Option<ReasonRating>,
    pub note: String,
    pub note_editing: bool,
}

impl RatingDraft {
    pub fn to_rating(&self) -> Option<ocr_core::Rating> {
        let note = self.note.trim();
        Some(ocr_core::Rating {
            cause: self.cause.clone()?,
            bisect: self.bisect?,
            restart: self.restart?,
            reasons: self.reasons?,
            note: if note.is_empty() {
                None
            } else {
                Some(note.to_string())
            },
        })
    }
}

pub fn toggle_gate(current: Option<GateRating>, value: GateRating) -> GateRating {
    match current {
        Some(existing) if existing == value => {
            if value == GateRating::Right {
                GateRating::Wrong
            } else {
                GateRating::Right
            }
        }
        Some(existing) => existing,
        None => value,
    }
}

pub fn flip_gate(current: Option<GateRating>) -> GateRating {
    match current {
        Some(GateRating::Right) => GateRating::Wrong,
        Some(GateRating::Wrong) => GateRating::Right,
        None => GateRating::Right,
    }
}

pub fn cycle_reason(current: Option<ReasonRating>) -> ReasonRating {
    match current {
        Some(ReasonRating::Grounded) => ReasonRating::MissedCause,
        Some(ReasonRating::MissedCause) => ReasonRating::MadeUp,
        _ => ReasonRating::Grounded,
    }
}

pub fn prompt_for_outcome(product_defect: ProductDefect) -> String {
    match product_defect {
        ProductDefect::Yes => "ALARM — product defect proven".to_string(),
        ProductDefect::No => "FIRE OUT — no product defect".to_string(),
        ProductDefect::Unproven => "SMOKE — unproven, NOT safe".to_string(),
    }
}

pub fn outcome_hint(outcome: MachineOutcome) -> &'static str {
    match outcome {
        MachineOutcome::Fire => "Unjudged: fire burns until you judge this job.",
        MachineOutcome::Alarm => "Product defect confirmed: alarm light is spinning.",
        MachineOutcome::Smoke => "Unproven evidence: smoke remains, never shown as safe.",
        MachineOutcome::Safe => "No product defect: fire is out.",
    }
}

pub fn post_host_configured(host: Option<&str>) -> bool {
    host.is_some_and(|value| !value.trim().is_empty())
}

pub fn missing_reason_choices() -> [(MissingReason, &'static str); 3] {
    [
        (
            MissingReason::TestReportsNothing,
            "The test reports nothing useful",
        ),
        (
            MissingReason::FileNotUploaded,
            "A needed file was not uploaded",
        ),
        (MissingReason::Unknown, "Unknown"),
    ]
}

pub fn severity_choices() -> [(Severity, &'static str); 3] {
    [
        (Severity::Critical, "Critical"),
        (Severity::NonCritical, "Non-critical"),
        (Severity::Unknown, "Unknown"),
    ]
}
