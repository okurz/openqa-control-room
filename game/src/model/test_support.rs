use std::collections::BTreeMap;

use ocr_core::{
    Cause, CauseRating, EvidenceMark, GateRating, Judgment, LlmComment, MissingReason, Novelty,
    ProductDefect, ReasonRating, Severity, Snapshot,
};

pub(super) fn sample_llm() -> LlmComment {
    LlmComment {
        raw: "**LLM Investigation summary:** cause: test\nsummary line".to_string(),
        summary: "summary line".to_string(),
        classification: Some(Cause::Test),
        product_defect: Some(ProductDefect::No),
        evidence: Some(ocr_core::Evidence::Decisive),
        severity: Some(Severity::NonCritical),
        novelty: Some(Novelty::Recurring),
        action: Some("none".to_string()),
        bisect: Some(false),
        restart: Some(true),
    }
}

pub(super) fn sample_snapshot() -> Snapshot {
    let mut settings = BTreeMap::new();
    settings.insert("DISTRI".to_string(), "opensuse".to_string());
    settings.insert("VERSION".to_string(), "Tumbleweed".to_string());
    settings.insert("IGNORED".to_string(), "x".to_string());
    Snapshot {
        job_id: 42,
        name: "opensuse-Tumbleweed-job".to_string(),
        test: Some("install_only".to_string()),
        result: "failed".to_string(),
        group: Some("openSUSE Tumbleweed".to_string()),
        group_id: Some(1),
        settings,
        fetched_at: "now".to_string(),
        novelty: Novelty::New,
        llm_comment: sample_llm(),
        failing_modules: vec![ocr_core::FailingModule {
            name: "install_only".to_string(),
            category: Some("test".to_string()),
            result: "fail".to_string(),
            details: vec![
                ocr_core::StepDetail {
                    num: Some(2),
                    display_title: Some("boot".to_string()),
                    result: Some("fail".to_string()),
                    text: Some("boom".to_string()),
                    screenshot_file: Some("screenshots/boot-2.png".to_string()),
                    needle_image_file: Some("needles/boot.png".to_string()),
                    ..Default::default()
                },
                ocr_core::StepDetail {
                    num: Some(1),
                    result: Some("ok".to_string()),
                    text: None,
                    ..Default::default()
                },
            ],
            autoinst_log_excerpt: Some("line one\nline two".to_string()),
            autoinst_log_file: None,
            autoinst_log_start_line: None,
        }],
        screenshots: vec![
            "screenshots/boot-1.png".to_string(),
            "screenshots/boot-2.png".to_string(),
        ],
        needle_images: vec!["needles/a.png".to_string(), "needles/boot.png".to_string()],
        serial_log_excerpt: Some("serial line".to_string()),
        serial_log_file: None,
        serial_log_start_line: None,
        autoinst_log_path: None,
        timeline: Vec::new(),
    }
}

pub(super) fn sample_judgment(player: &str, defect: ProductDefect) -> Judgment {
    let cause = match defect {
        ProductDefect::Yes => Cause::Product,
        _ => Cause::Test,
    };
    let evidence = match defect {
        ProductDefect::Unproven => ocr_core::Evidence::Insufficient,
        _ => ocr_core::Evidence::Decisive,
    };
    Judgment {
        job_id: 42,
        test_name: "install_only".to_string(),
        player: player.to_string(),
        definitions_version: "1".to_string(),
        blind_cause: cause,
        cause,
        evidence,
        evidence_mark: if evidence == ocr_core::Evidence::Decisive {
            Some(EvidenceMark::LogLineRange {
                file: "autoinst-log.txt".to_string(),
                start_line: 1,
                end_line: 1,
            })
        } else {
            None
        },
        missing_reason: if evidence == ocr_core::Evidence::Insufficient {
            Some(MissingReason::Unknown)
        } else {
            None
        },
        severity: Severity::NonCritical,
        cause_rating: CauseRating::DisagreeKeep,
        bisect: GateRating::Right,
        restart: GateRating::Wrong,
        reasons: ReasonRating::Grounded,
        note: None,
    }
}
