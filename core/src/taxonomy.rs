use serde::{Deserialize, Serialize};

pub const DEFINITIONS_VERSION: &str = "1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    Infrastructure,
    Test,
    Product,
}

impl Cause {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Infrastructure => "infrastructure",
            Self::Test => "test",
            Self::Product => "product",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "infrastructure" | "infrastructure problem" | "infra" => Some(Self::Infrastructure),
            "test" | "test issue" => Some(Self::Test),
            "product" | "product bug" => Some(Self::Product),
            _ => None,
        }
    }

    pub fn dataset_label(self) -> &'static str {
        match self {
            Self::Infrastructure => "infra",
            Self::Test => "test",
            Self::Product => "product",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    Decisive,
    Insufficient,
}

impl Evidence {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Decisive => "decisive",
            Self::Insufficient => "insufficient",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MissingReason {
    TestReportsNothing,
    FileNotUploaded,
    Unknown,
}

impl MissingReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TestReportsNothing => "test-reports-nothing",
            Self::FileNotUploaded => "file-not-uploaded",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Severity {
    Critical,
    NonCritical,
    Unknown,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::NonCritical => "non-critical",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProductDefect {
    Yes,
    No,
    Unproven,
}

impl ProductDefect {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Yes => "yes",
            Self::No => "no",
            Self::Unproven => "unproven",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "yes" => Some(Self::Yes),
            "no" => Some(Self::No),
            "unproven" => Some(Self::Unproven),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Novelty {
    New,
    Recurring,
    Unknown,
}

impl Novelty {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Recurring => "recurring",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "new" => Some(Self::New),
            "recurring" => Some(Self::Recurring),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }
}

pub fn derive_product_defect(cause: Cause, evidence: Evidence) -> ProductDefect {
    if evidence == Evidence::Insufficient {
        ProductDefect::Unproven
    } else if cause == Cause::Product {
        ProductDefect::Yes
    } else {
        ProductDefect::No
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Question {
    pub cause: Cause,
    pub prompt: &'static str,
    pub definition: &'static str,
    pub example: &'static str,
}

pub const QUESTIONS: [Question; 3] = [
    Question {
        cause: Cause::Infrastructure,
        prompt: "Does the failure exist only through the execution environment (worker, network, mirror, openQA itself)?",
        definition: "The failure exists only through the execution environment: worker or VM host, hypervisor, network/DNS/proxy, mirror, OBS or asset server, openQA itself (scheduler, upload, cache).",
        example: "Worker stopped/restarted, 'No space left on device', asset fetch failure, backend died, or connection refused to a service outside the SUT while the product and test code are unchanged.",
    },
    Question {
        cause: Cause::Test,
        prompt: "Is the test suite wrong (module, needle, schedule, data, or a stale expectation for an intended product change)?",
        definition: "The scenario fails because the test suite is wrong: module logic, needle, schedule, YAML, test data, helper library, or a stale expectation for an intended product change.",
        example: "The investigation diff names a test or needle commit that explains the failure, the expected element is on screen under another name, or the assertion contradicts the documented behaviour.",
    },
    Question {
        cause: Cause::Product,
        prompt: "Does the product behave differently from what it promises?",
        definition: "The software under test behaves differently from what it promises: boot, installer, kernel, package, filesystem, SELinux, or a command of the product itself returning a wrong result.",
        example: "The same test code passed on the last good build, the investigation diff names no explaining test or needle commit, and the product's own log carries the error.",
    },
];
