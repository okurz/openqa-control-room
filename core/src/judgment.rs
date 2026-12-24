use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::comment::LlmComment;
use crate::error::Error;
use crate::taxonomy::{
    Cause, DEFINITIONS_VERSION, Evidence, MissingReason, ProductDefect, QUESTIONS, Question,
    Severity, derive_product_defect,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    WrongPhase { expected: &'static str },
    AlreadyFinished,
    InvalidEvidence(&'static str),
    InconsistentRating { blind: Cause, llm: Cause },
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongPhase { expected } => write!(f, "session is not in phase: {expected}"),
            Self::AlreadyFinished => write!(f, "session is already finished or skipped"),
            Self::InvalidEvidence(reason) => write!(f, "invalid evidence mark: {reason}"),
            Self::InconsistentRating { blind, llm } => write!(
                f,
                "cause rating disagrees with LLM classification {llm:?} for blind cause {blind:?}"
            ),
        }
    }
}

impl std::error::Error for SessionError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EvidenceMark {
    LogLineRange {
        file: String,
        start_line: u32,
        end_line: u32,
    },
    ScreenshotRegion {
        screenshot: String,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        module: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<u64>,
    },
}

impl EvidenceMark {
    pub fn validate(&self) -> Result<(), SessionError> {
        match self {
            Self::LogLineRange {
                file,
                start_line,
                end_line,
            } => {
                if file.trim().is_empty() {
                    return Err(SessionError::InvalidEvidence("log file is empty"));
                }
                if *start_line == 0 || end_line < start_line {
                    return Err(SessionError::InvalidEvidence(
                        "log line range is empty or reversed",
                    ));
                }
            }
            Self::ScreenshotRegion {
                screenshot,
                width,
                height,
                ..
            } => {
                if screenshot.trim().is_empty() {
                    return Err(SessionError::InvalidEvidence("screenshot name is empty"));
                }
                if *width == 0 || *height == 0 {
                    return Err(SessionError::InvalidEvidence(
                        "screenshot region has zero size",
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CauseRating {
    Agree,
    DisagreeKeep,
    Revised(Cause),
}

impl CauseRating {
    pub fn agreement(&self) -> &'static str {
        match self {
            Self::Agree => "agree",
            Self::DisagreeKeep | Self::Revised(_) => "disagree",
        }
    }

    pub fn revised_cause(&self) -> Option<Cause> {
        match self {
            Self::Revised(cause) => Some(*cause),
            Self::Agree | Self::DisagreeKeep => None,
        }
    }

    fn final_cause(&self, original: Cause) -> Cause {
        self.revised_cause().unwrap_or(original)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateRating {
    Right,
    Wrong,
}

impl GateRating {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Wrong => "wrong",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReasonRating {
    Grounded,
    MissedCause,
    MadeUp,
}

impl ReasonRating {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grounded => "grounded",
            Self::MissedCause => "missed-cause",
            Self::MadeUp => "made-up",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rating {
    pub cause: CauseRating,
    pub bisect: GateRating,
    pub restart: GateRating,
    pub reasons: ReasonRating,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judgment {
    pub job_id: u64,
    pub test_name: String,
    pub player: String,
    pub definitions_version: String,
    pub blind_cause: Cause,
    pub cause: Cause,
    pub evidence: Evidence,
    pub evidence_mark: Option<EvidenceMark>,
    pub missing_reason: Option<MissingReason>,
    pub severity: Severity,
    pub cause_rating: CauseRating,
    pub bisect: GateRating,
    pub restart: GateRating,
    pub reasons: ReasonRating,
    pub note: Option<String>,
}

impl Judgment {
    pub fn product_defect(&self) -> ProductDefect {
        derive_product_defect(self.cause, self.evidence)
    }

    pub fn blind_product_defect(&self) -> ProductDefect {
        derive_product_defect(self.blind_cause, self.evidence)
    }

    pub fn score(&self) -> u32 {
        score(self)
    }
}

pub const POINTS_COMPLETED_AND_EVIDENCED: u32 = 10;

pub fn score(judgment: &Judgment) -> u32 {
    if judgment.evidence == Evidence::Decisive && judgment.evidence_mark.is_some() {
        POINTS_COMPLETED_AND_EVIDENCED
    } else {
        0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Question { index: usize },
    MarkEvidence,
    MissingReason,
    Severity,
    BlindComplete,
    Rating,
    Complete,
    Skipped,
}

pub struct JudgmentSession {
    job_id: u64,
    test_name: String,
    player: String,
    llm: LlmComment,
    phase: Phase,
    cause: Option<Cause>,
    evidence: Option<Evidence>,
    evidence_mark: Option<EvidenceMark>,
    missing_reason: Option<MissingReason>,
    severity: Option<Severity>,
}

impl JudgmentSession {
    pub fn new(
        job_id: u64,
        test_name: impl Into<String>,
        player: impl Into<String>,
        llm: LlmComment,
    ) -> Self {
        Self {
            job_id,
            test_name: test_name.into(),
            player: player.into(),
            llm,
            phase: Phase::Question { index: 0 },
            cause: None,
            evidence: None,
            evidence_mark: None,
            missing_reason: None,
            severity: None,
        }
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    pub fn current_question(&self) -> Option<&'static Question> {
        match self.phase {
            Phase::Question { index } => QUESTIONS.get(index),
            _ => None,
        }
    }

    pub fn llm_verdict(&self) -> Option<&LlmComment> {
        match self.phase {
            Phase::Rating | Phase::Complete => Some(&self.llm),
            _ => None,
        }
    }

    pub fn cause_matches_llm(&self) -> Option<bool> {
        match (&self.phase, self.cause, self.llm.classification) {
            (Phase::Rating | Phase::Complete, Some(blind), Some(llm)) => Some(blind == llm),
            _ => None,
        }
    }

    pub fn blind_cause(&self) -> Option<Cause> {
        self.cause
    }

    pub fn evidence(&self) -> Option<Evidence> {
        self.evidence
    }

    pub fn evidence_mark(&self) -> Option<EvidenceMark> {
        self.evidence_mark.clone()
    }

    pub fn severity(&self) -> Option<Severity> {
        self.severity
    }

    pub fn missing_reason(&self) -> Option<MissingReason> {
        self.missing_reason
    }

    pub fn is_skipped(&self) -> bool {
        self.phase == Phase::Skipped
    }

    pub fn skip(&mut self) -> Result<(), SessionError> {
        if matches!(self.phase, Phase::Rating | Phase::Complete | Phase::Skipped) {
            return Err(SessionError::AlreadyFinished);
        }
        self.phase = Phase::Skipped;
        Ok(())
    }

    pub fn answer(&mut self, yes: bool) -> Result<(), SessionError> {
        let Phase::Question { index } = self.phase else {
            return Err(SessionError::WrongPhase {
                expected: "question",
            });
        };
        let question = &QUESTIONS[index];
        if yes {
            self.cause = Some(question.cause);
            self.phase = Phase::MarkEvidence;
        } else if index + 1 < QUESTIONS.len() {
            self.phase = Phase::Question { index: index + 1 };
        } else {
            self.cause = Some(Cause::Test);
            self.evidence = Some(Evidence::Insufficient);
            self.phase = Phase::MissingReason;
        }
        Ok(())
    }

    pub fn mark_evidence(&mut self, mark: EvidenceMark) -> Result<(), SessionError> {
        if self.phase != Phase::MarkEvidence {
            return Err(SessionError::WrongPhase {
                expected: "mark evidence",
            });
        }
        mark.validate()?;
        self.evidence = Some(Evidence::Decisive);
        self.evidence_mark = Some(mark);
        self.phase = Phase::Severity;
        Ok(())
    }

    pub fn choose_missing_reason(&mut self, reason: MissingReason) -> Result<(), SessionError> {
        if self.phase != Phase::MissingReason {
            return Err(SessionError::WrongPhase {
                expected: "missing reason",
            });
        }
        self.missing_reason = Some(reason);
        self.phase = Phase::Severity;
        Ok(())
    }

    pub fn choose_severity(&mut self, severity: Severity) -> Result<(), SessionError> {
        if self.phase != Phase::Severity {
            return Err(SessionError::WrongPhase {
                expected: "severity",
            });
        }
        self.severity = Some(severity);
        self.phase = Phase::BlindComplete;
        Ok(())
    }

    pub fn reveal(&mut self) -> Result<&LlmComment, SessionError> {
        if self.phase != Phase::BlindComplete {
            return Err(SessionError::WrongPhase {
                expected: "blind phase complete",
            });
        }
        self.phase = Phase::Rating;
        Ok(&self.llm)
    }

    pub fn rate(&mut self, rating: Rating) -> Result<Judgment, SessionError> {
        if self.phase != Phase::Rating {
            return Err(SessionError::WrongPhase {
                expected: "revealed verdict",
            });
        }
        let cause = self
            .cause
            .ok_or(SessionError::WrongPhase { expected: "cause" })?;
        let evidence = self.evidence.ok_or(SessionError::WrongPhase {
            expected: "evidence",
        })?;
        let severity = self.severity.ok_or(SessionError::WrongPhase {
            expected: "severity",
        })?;
        let blind_cause = cause;
        if let Some(llm_cause) = self.llm.classification {
            let agrees = matches!(rating.cause, CauseRating::Agree);
            if agrees != (blind_cause == llm_cause) {
                return Err(SessionError::InconsistentRating {
                    blind: blind_cause,
                    llm: llm_cause,
                });
            }
        }
        let final_cause = rating.cause.final_cause(blind_cause);
        self.phase = Phase::Complete;
        Ok(Judgment {
            job_id: self.job_id,
            test_name: self.test_name.clone(),
            player: self.player.clone(),
            definitions_version: DEFINITIONS_VERSION.to_string(),
            blind_cause,
            cause: final_cause,
            evidence,
            evidence_mark: self.evidence_mark.clone(),
            missing_reason: self.missing_reason,
            severity,
            cause_rating: rating.cause,
            bisect: rating.bisect,
            restart: rating.restart,
            reasons: rating.reasons,
            note: rating.note,
        })
    }
}

pub fn append_judgment(path: &Path, judgment: &Judgment) -> Result<(), Error> {
    let mut line = serde_json::to_string(judgment)?;
    line.push('\n');
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line.as_bytes())?;
    Ok(())
}

pub fn load_judgments(path: &Path) -> Result<Vec<Judgment>, Error> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut judgments = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        judgments.push(serde_json::from_str(line)?);
    }
    Ok(judgments)
}

pub fn load_judgments_lenient(path: &Path) -> Result<(Vec<Judgment>, Vec<String>), Error> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((Vec::new(), Vec::new()));
        }
        Err(error) => return Err(error.into()),
    };
    let mut judgments = Vec::new();
    let mut warnings = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Judgment>(line) {
            Ok(judgment) => judgments.push(judgment),
            Err(error) => warnings.push(format!(
                "Warning: skipped corrupt judgment on line {}: {error}",
                index + 1
            )),
        }
    }
    Ok((judgments, warnings))
}
