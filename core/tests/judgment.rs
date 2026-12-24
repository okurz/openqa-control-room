use ocr_core::comment::LlmComment;
use ocr_core::error::Error;
use ocr_core::judgment::*;
use ocr_core::taxonomy::{
    Cause, DEFINITIONS_VERSION, Evidence, MissingReason, ProductDefect, Severity,
};
use std::fs;

fn llm() -> LlmComment {
    LlmComment {
        raw: "**LLM Investigation summary:** Test issue".to_string(),
        summary: "needle mismatch".to_string(),
        classification: Some(Cause::Test),
        product_defect: Some(ProductDefect::No),
        evidence: Some(Evidence::Decisive),
        severity: Some(Severity::NonCritical),
        novelty: Some(ocr_core::taxonomy::Novelty::Recurring),
        action: None,
        bisect: Some(false),
        restart: Some(false),
    }
}

fn rating() -> Rating {
    Rating {
        cause: CauseRating::Agree,
        bisect: GateRating::Right,
        restart: GateRating::Right,
        reasons: ReasonRating::Grounded,
        note: Some("note".to_string()),
    }
}

fn new_session() -> JudgmentSession {
    JudgmentSession::new(123, "test@uefi", "alice", llm())
}

fn session_at_rating() -> JudgmentSession {
    let mut session = new_session();
    session.answer(false).unwrap();
    session.answer(true).unwrap();
    session
        .mark_evidence(EvidenceMark::LogLineRange {
            file: "autoinst-log.txt".to_string(),
            start_line: 1,
            end_line: 2,
        })
        .unwrap();
    session.choose_severity(Severity::NonCritical).unwrap();
    session.reveal().unwrap();
    session
}

#[test]
fn walks_infrastructure_yes_with_evidence_and_reveals_after_blind_phase() {
    let mut session = new_session();
    assert_eq!(
        session.current_question().unwrap().cause,
        Cause::Infrastructure
    );
    assert!(session.llm_verdict().is_none());
    session.skip().unwrap();
    assert!(session.is_skipped());
    assert_eq!(session.skip(), Err(SessionError::AlreadyFinished));

    let mut session = new_session();
    session.answer(true).unwrap();
    assert_eq!(session.phase(), &Phase::MarkEvidence);
    session
        .mark_evidence(EvidenceMark::ScreenshotRegion {
            screenshot: "failed.png".to_string(),
            x: 0,
            y: 0,
            width: 10,
            height: 20,
            module: None,
            step: None,
        })
        .unwrap();
    session.choose_severity(Severity::Critical).unwrap();
    assert_eq!(session.phase(), &Phase::BlindComplete);
    assert!(session.llm_verdict().is_none());
    assert!(session.reveal().is_ok());
    assert!(session.llm_verdict().is_some());
    let judgment = session
        .rate(Rating {
            cause: CauseRating::Revised(Cause::Product),
            bisect: GateRating::Wrong,
            restart: GateRating::Right,
            reasons: ReasonRating::MissedCause,
            note: Some("changed".to_string()),
        })
        .unwrap();
    assert_eq!(judgment.blind_cause, Cause::Infrastructure);
    assert_eq!(judgment.cause, Cause::Product);
    assert_eq!(judgment.product_defect(), ProductDefect::Yes);
    assert_eq!(judgment.blind_product_defect(), ProductDefect::No);
    assert_eq!(judgment.definitions_version, DEFINITIONS_VERSION);
    assert_eq!(judgment.product_defect(), ProductDefect::Yes);
    assert_eq!(judgment.score(), POINTS_COMPLETED_AND_EVIDENCED);
    assert_eq!(judgment.cause_rating.agreement(), "disagree");
}

#[test]
fn walks_test_yes_then_severity() {
    let mut session = new_session();
    session.answer(false).unwrap();
    assert_eq!(session.current_question().unwrap().cause, Cause::Test);
    session.answer(true).unwrap();
    assert_eq!(session.phase(), &Phase::MarkEvidence);
    session
        .mark_evidence(EvidenceMark::LogLineRange {
            file: "serial0.txt".to_string(),
            start_line: 5,
            end_line: 5,
        })
        .unwrap();
    session.choose_severity(Severity::Unknown).unwrap();
    assert_eq!(session.reveal().unwrap().classification, Some(Cause::Test));
    let judgment = session.rate(rating()).unwrap();
    assert_eq!(judgment.evidence, Evidence::Decisive);
    assert_eq!(judgment.product_defect(), ProductDefect::No);
    assert_eq!(judgment.product_defect().as_str(), "no");
}

#[test]
fn all_no_requires_missing_reason_and_is_unproven_without_points() {
    let mut llm_comment = llm();
    llm_comment.classification = None;
    let mut session = JudgmentSession::new(123, "test@uefi", "alice", llm_comment);
    session.answer(false).unwrap();
    session.answer(false).unwrap();
    assert_eq!(session.current_question().unwrap().cause, Cause::Product);
    session.answer(false).unwrap();
    assert_eq!(session.phase(), &Phase::MissingReason);
    session
        .choose_missing_reason(MissingReason::FileNotUploaded)
        .unwrap();
    session.choose_severity(Severity::Unknown).unwrap();
    session.reveal().unwrap();
    let judgment = session
        .rate(Rating {
            cause: CauseRating::DisagreeKeep,
            bisect: GateRating::Wrong,
            restart: GateRating::Wrong,
            reasons: ReasonRating::MadeUp,
            note: None,
        })
        .unwrap();
    assert_eq!(judgment.blind_cause, Cause::Test);
    assert_eq!(judgment.cause, Cause::Test);
    assert_eq!(judgment.evidence, Evidence::Insufficient);
    assert_eq!(judgment.product_defect(), ProductDefect::Unproven);
    assert_eq!(judgment.score(), 0);
    assert_eq!(judgment.cause_rating.agreement(), "disagree");
}

#[test]
fn session_exposes_match_and_rejects_inconsistent_ratings() {
    let mut matching = new_session();
    matching.answer(false).unwrap();
    matching.answer(true).unwrap();
    assert_eq!(matching.cause_matches_llm(), None);
    matching
        .mark_evidence(EvidenceMark::LogLineRange {
            file: "log".to_string(),
            start_line: 1,
            end_line: 1,
        })
        .unwrap();
    matching.choose_severity(Severity::NonCritical).unwrap();
    assert_eq!(matching.cause_matches_llm(), None);
    matching.reveal().unwrap();
    assert_eq!(matching.cause_matches_llm(), Some(true));
    let error = matching
        .rate(Rating {
            cause: CauseRating::DisagreeKeep,
            bisect: GateRating::Right,
            restart: GateRating::Right,
            reasons: ReasonRating::Grounded,
            note: None,
        })
        .unwrap_err();
    assert_eq!(
        error,
        SessionError::InconsistentRating {
            blind: Cause::Test,
            llm: Cause::Test,
        }
    );
    assert_eq!(
        error.to_string(),
        "cause rating disagrees with LLM classification Test for blind cause Test"
    );
    assert_eq!(matching.phase(), &Phase::Rating);
    matching.rate(rating()).unwrap();
    assert_eq!(matching.cause_matches_llm(), Some(true));

    let mut differing = new_session();
    differing.answer(false).unwrap();
    differing.answer(false).unwrap();
    differing.answer(true).unwrap();
    differing
        .mark_evidence(EvidenceMark::LogLineRange {
            file: "log".to_string(),
            start_line: 1,
            end_line: 1,
        })
        .unwrap();
    differing.choose_severity(Severity::NonCritical).unwrap();
    differing.reveal().unwrap();
    assert_eq!(differing.cause_matches_llm(), Some(false));
    assert!(matches!(
        differing.rate(rating()),
        Err(SessionError::InconsistentRating {
            blind: Cause::Product,
            llm: Cause::Test,
        })
    ));
    let judgment = differing
        .rate(Rating {
            cause: CauseRating::Revised(Cause::Test),
            bisect: GateRating::Right,
            restart: GateRating::Right,
            reasons: ReasonRating::Grounded,
            note: None,
        })
        .unwrap();
    assert_eq!(judgment.blind_cause, Cause::Product);
    assert_eq!(judgment.cause, Cause::Test);

    let mut unparsed_llm = llm();
    unparsed_llm.classification = None;
    let mut unparsed = JudgmentSession::new(123, "test@uefi", "alice", unparsed_llm);
    unparsed.answer(false).unwrap();
    unparsed.answer(true).unwrap();
    unparsed
        .mark_evidence(EvidenceMark::LogLineRange {
            file: "log".to_string(),
            start_line: 1,
            end_line: 1,
        })
        .unwrap();
    unparsed.choose_severity(Severity::NonCritical).unwrap();
    unparsed.reveal().unwrap();
    assert_eq!(unparsed.cause_matches_llm(), None);
    unparsed.rate(rating()).unwrap();
    assert_eq!(unparsed.cause_matches_llm(), None);
}

#[test]
fn skip_records_nothing_and_rejects_late_calls() {
    let mut session = new_session();
    session.answer(false).unwrap();
    session.skip().unwrap();
    assert_eq!(session.phase(), &Phase::Skipped);
    assert!(session.is_skipped());
    assert_eq!(
        session.answer(true),
        Err(SessionError::WrongPhase {
            expected: "question"
        })
    );
    assert_eq!(session.current_question(), None);
    assert!(session.llm_verdict().is_none());
    assert_eq!(
        session.reveal().unwrap_err().to_string(),
        "session is not in phase: blind phase complete"
    );
    assert_eq!(
        session
            .choose_severity(Severity::Unknown)
            .unwrap_err()
            .to_string(),
        "session is not in phase: severity"
    );
    assert_eq!(
        session
            .choose_missing_reason(MissingReason::Unknown)
            .unwrap_err()
            .to_string(),
        "session is not in phase: missing reason"
    );
    assert_eq!(
        session
            .mark_evidence(EvidenceMark::LogLineRange {
                file: "x".to_string(),
                start_line: 1,
                end_line: 1
            })
            .unwrap_err()
            .to_string(),
        "session is not in phase: mark evidence"
    );
}

#[test]
fn rejects_invalid_evidence_marks() {
    let invalid_logs = [
        EvidenceMark::LogLineRange {
            file: " ".to_string(),
            start_line: 1,
            end_line: 1,
        },
        EvidenceMark::LogLineRange {
            file: "log".to_string(),
            start_line: 0,
            end_line: 1,
        },
        EvidenceMark::LogLineRange {
            file: "log".to_string(),
            start_line: 3,
            end_line: 2,
        },
        EvidenceMark::ScreenshotRegion {
            screenshot: " ".to_string(),
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            module: None,
            step: None,
        },
        EvidenceMark::ScreenshotRegion {
            screenshot: "a.png".to_string(),
            x: 0,
            y: 0,
            width: 0,
            height: 1,
            module: None,
            step: None,
        },
        EvidenceMark::ScreenshotRegion {
            screenshot: "a.png".to_string(),
            x: 0,
            y: 0,
            width: 1,
            height: 0,
            module: None,
            step: None,
        },
    ];
    for mark in invalid_logs {
        assert!(matches!(
            mark.validate(),
            Err(SessionError::InvalidEvidence(_))
        ));
        let mut session = new_session();
        session.answer(true).unwrap();
        assert!(session.mark_evidence(mark).is_err());
    }
}

#[test]
fn rejects_rate_before_reveal_and_after_finish() {
    let mut blind = new_session();
    blind.answer(true).unwrap();
    blind
        .mark_evidence(EvidenceMark::LogLineRange {
            file: "x".to_string(),
            start_line: 1,
            end_line: 1,
        })
        .unwrap();
    blind.choose_severity(Severity::Unknown).unwrap();
    assert!(blind.rate(rating()).is_err());
    let mut completed = session_at_rating();
    let judgment = completed.rate(rating()).unwrap();
    assert_eq!(completed.phase(), &Phase::Complete);
    assert_eq!(score(&judgment), POINTS_COMPLETED_AND_EVIDENCED);
    let mut finished = new_session();
    finished.skip().unwrap();
    assert_eq!(finished.skip(), Err(SessionError::AlreadyFinished));
    assert_eq!(
        SessionError::AlreadyFinished.to_string(),
        "session is already finished or skipped"
    );
    assert_eq!(
        SessionError::WrongPhase { expected: "x" }.to_string(),
        "session is not in phase: x"
    );
    assert_eq!(
        SessionError::InvalidEvidence("x").to_string(),
        "invalid evidence mark: x"
    );
}

#[test]
fn score_is_zero_for_unmarked_decisive_judgment() {
    let mut complete = session_at_rating();
    let mut judgment = complete.rate(rating()).unwrap();
    judgment.evidence_mark = None;
    assert_eq!(score(&judgment), 0);
    judgment.evidence_mark = Some(EvidenceMark::LogLineRange {
        file: "x".to_string(),
        start_line: 1,
        end_line: 1,
    });
    judgment.evidence = Evidence::Insufficient;
    assert_eq!(score(&judgment), 0);
}

#[test]
fn stores_and_loads_json_lines_and_ignores_blank_lines() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("judgments.jsonl");
    assert!(load_judgments(&path).unwrap().is_empty());
    let judgment = session_at_rating().rate(rating()).unwrap();
    append_judgment(&path, &judgment).unwrap();
    fs::write(&path, format!("{}\n\n", fs::read_to_string(&path).unwrap())).unwrap();
    assert_eq!(load_judgments(&path).unwrap(), vec![judgment]);
    fs::write(&path, "not json").unwrap();
    assert!(matches!(load_judgments(&path), Err(Error::Json(_))));
    let dir_path = dir.path();
    assert!(matches!(load_judgments(dir_path), Err(Error::Io(_))));
}

#[test]
fn serializes_rating_helpers_and_evidence_marks() {
    assert_eq!(GateRating::Right.as_str(), "right");
    assert_eq!(GateRating::Wrong.as_str(), "wrong");
    assert_eq!(ReasonRating::Grounded.as_str(), "grounded");
    assert_eq!(ReasonRating::MissedCause.as_str(), "missed-cause");
    assert_eq!(ReasonRating::MadeUp.as_str(), "made-up");
    assert_eq!(CauseRating::Agree.agreement(), "agree");
    assert_eq!(CauseRating::Revised(Cause::Test).agreement(), "disagree");
    assert_eq!(
        CauseRating::Revised(Cause::Test).revised_cause(),
        Some(Cause::Test)
    );
    assert_eq!(CauseRating::Agree.revised_cause(), None);
    assert_eq!(CauseRating::DisagreeKeep.revised_cause(), None);
    let mark = EvidenceMark::ScreenshotRegion {
        screenshot: "a.png".to_string(),
        x: 1,
        y: 2,
        width: 3,
        height: 4,
        module: None,
        step: None,
    };
    let json = serde_json::to_string(&mark).unwrap();
    assert!(json.contains("screenshot_region"));
    assert_eq!(serde_json::from_str::<EvidenceMark>(&json).unwrap(), mark);
    let legacy =
        r#"{"type":"screenshot_region","screenshot":"old.png","x":1,"y":2,"width":3,"height":4}"#;
    assert_eq!(
        serde_json::from_str::<EvidenceMark>(legacy).unwrap(),
        EvidenceMark::ScreenshotRegion {
            screenshot: "old.png".to_string(),
            x: 1,
            y: 2,
            width: 3,
            height: 4,
            module: None,
            step: None,
        }
    );
    let with_location = EvidenceMark::ScreenshotRegion {
        screenshot: "a.png".to_string(),
        x: 1,
        y: 2,
        width: 3,
        height: 4,
        module: Some("boot".to_string()),
        step: Some(7),
    };
    let located = serde_json::to_string(&with_location).unwrap();
    assert!(located.contains("\"module\":\"boot\""));
    assert!(located.contains("\"step\":7"));
    assert_eq!(
        serde_json::from_str::<EvidenceMark>(&located).unwrap(),
        with_location
    );
    let rating = Rating {
        cause: CauseRating::Revised(Cause::Product),
        bisect: GateRating::Right,
        restart: GateRating::Wrong,
        reasons: ReasonRating::Grounded,
        note: None,
    };
    let json = serde_json::to_string(&rating).unwrap();
    assert_eq!(serde_json::from_str::<Rating>(&json).unwrap(), rating);
}

#[test]
fn exposes_blind_phase_details_for_the_game_ui() {
    let mut session = JudgmentSession::new(123, "test@uefi", "alice", llm());
    assert_eq!(session.blind_cause(), None);
    assert_eq!(session.evidence(), None);
    assert_eq!(session.severity(), None);
    assert_eq!(session.missing_reason(), None);
    session.answer(true).unwrap();
    assert_eq!(session.blind_cause(), Some(Cause::Infrastructure));
    session
        .mark_evidence(EvidenceMark::LogLineRange {
            file: "autoinst-log.txt".to_string(),
            start_line: 1,
            end_line: 2,
        })
        .unwrap();
    assert_eq!(session.evidence(), Some(Evidence::Decisive));
    assert!(session.evidence_mark().is_some());
    session.choose_severity(Severity::NonCritical).unwrap();
    assert_eq!(session.severity(), Some(Severity::NonCritical));
    let mut missing = JudgmentSession::new(123, "test@uefi", "alice", llm());
    missing.answer(false).unwrap();
    missing.answer(false).unwrap();
    missing.answer(false).unwrap();
    missing
        .choose_missing_reason(MissingReason::FileNotUploaded)
        .unwrap();
    assert_eq!(
        missing.missing_reason(),
        Some(MissingReason::FileNotUploaded)
    );
}

#[test]
fn loads_v1_judgments_when_definitions_version_is_newer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("judgments.jsonl");
    let mut judgment = session_at_rating().rate(rating()).unwrap();
    judgment.definitions_version = "1".to_string();
    append_judgment(&path, &judgment).unwrap();
    let loaded = load_judgments(&path).unwrap();
    assert_eq!(loaded, vec![judgment]);
    assert_eq!(DEFINITIONS_VERSION, "2");
}

#[test]
fn refuses_skip_after_reveal() {
    let mut session = session_at_rating();
    assert_eq!(session.skip(), Err(SessionError::AlreadyFinished));
    assert!(matches!(session.phase(), Phase::Rating));
    let mut skipped = new_session();
    skipped.skip().unwrap();
    assert!(skipped.is_skipped());
    assert_eq!(skipped.skip(), Err(SessionError::AlreadyFinished));
    let mut complete = session_at_rating();
    complete.rate(rating()).unwrap();
    assert_eq!(complete.skip(), Err(SessionError::AlreadyFinished));
}

#[test]
fn lenient_load_keeps_good_lines_and_reports_corrupt_ones() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("judgments.jsonl");
    let judgment = session_at_rating().rate(rating()).unwrap();
    append_judgment(&path, &judgment).unwrap();
    fs::write(
        &path,
        format!("{}not json\n\n", fs::read_to_string(&path).unwrap()),
    )
    .unwrap();
    let (loaded, warnings) = load_judgments_lenient(&path).unwrap();
    assert_eq!(loaded, vec![judgment]);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("line 2"));
    let missing = dir.path().join("missing.jsonl");
    let (loaded, warnings) = load_judgments_lenient(&missing).unwrap();
    assert!(loaded.is_empty());
    assert!(warnings.is_empty());
    let err_path = dir.path();
    assert!(load_judgments_lenient(err_path).is_err());
}
