use std::fs;

use ocr_core::comment::LlmComment;
use ocr_core::export::{AuditedDataset, Conflict, export_agreed_judgments};
use ocr_core::judgment::{CauseRating, EvidenceMark, GateRating, Judgment, ReasonRating};
use ocr_core::taxonomy::{
    Cause, DEFINITIONS_VERSION, Evidence, MissingReason, ProductDefect, Severity,
};

fn judgment(job_id: u64, player: &str, cause: Cause) -> Judgment {
    Judgment {
        job_id,
        test_name: "test@uefi".to_string(),
        player: player.to_string(),
        definitions_version: DEFINITIONS_VERSION.to_string(),
        blind_cause: cause,
        cause,
        evidence: Evidence::Decisive,
        evidence_mark: Some(EvidenceMark::LogLineRange {
            file: "autoinst-log.txt".to_string(),
            start_line: 1,
            end_line: 2,
        }),
        missing_reason: None,
        severity: Severity::NonCritical,
        cause_rating: CauseRating::Agree,
        bisect: GateRating::Right,
        restart: GateRating::Wrong,
        reasons: ReasonRating::Grounded,
        note: None,
    }
}

#[test]
fn parses_audited_dataset_shapes_and_errors() {
    let object = AuditedDataset::from_json(
        r#"{"entries":[{"job_id":1,"label":"test"},{"not":"an entry"},"text"]}"#,
    )
    .unwrap();
    let judgments = vec![
        judgment(1, "alice", Cause::Test),
        judgment(1, "bob", Cause::Test),
    ];
    let result = export_agreed_judgments(&judgments, Some(&object), None).unwrap();
    assert_eq!(result.rows.len(), 1);
    let array = AuditedDataset::from_json(r#"[{"job_id":2,"label":"product"}]"#).unwrap();
    let product_judgments = vec![
        judgment(2, "alice", Cause::Product),
        judgment(2, "bob", Cause::Product),
    ];
    let result = export_agreed_judgments(&product_judgments, Some(&array), None).unwrap();
    assert_eq!(result.rows[0]["label"], "product");
    assert!(matches!(
        AuditedDataset::from_json(r#"{"rows":[]}"#),
        Err(ocr_core::Error::InvalidInput(_))
    ));
    assert!(matches!(
        AuditedDataset::from_json(r#""text""#),
        Err(ocr_core::Error::InvalidInput(_))
    ));
    assert!(matches!(
        AuditedDataset::from_json("not json"),
        Err(ocr_core::Error::Json(_))
    ));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audited.json");
    fs::write(&path, r#"{"entries":[]}"#).unwrap();
    let parsed = AuditedDataset::from_path(&path).unwrap();
    assert!(
        export_agreed_judgments(&[], Some(&parsed), None)
            .unwrap()
            .rows
            .is_empty()
    );
    assert!(matches!(
        AuditedDataset::from_path(&dir.path().join("absent.json")),
        Err(ocr_core::Error::Io(_))
    ));
}

#[test]
fn exports_two_agreeing_players_to_plan_029_schema() {
    let judgments = vec![
        judgment(10, "bob", Cause::Test),
        judgment(10, "alice", Cause::Test),
    ];
    let result = export_agreed_judgments(&judgments, None, None).unwrap();
    assert!(result.conflicts.is_empty());
    assert_eq!(result.rows.len(), 1);
    let row = &result.rows[0];
    assert_eq!(row["job_id"], 10);
    assert_eq!(row["test_name"], "test@uefi");
    assert_eq!(row["cause"], "test");
    assert_eq!(row["cause_confidence"], "plausible");
    assert_eq!(row["cause_source"], "control-room:agreement:alice+bob");
    assert_eq!(row["product_defect"], "no");
    assert_eq!(row["revised_cause"], serde_json::Value::Null);
    assert_eq!(row["label"], "test");
    assert_eq!(row["confidence"], "plausible");
    assert_eq!(row["evidence"], "decisive");
    assert_eq!(row["severity"], "non-critical");
    assert_eq!(row["reason_rating"], "grounded");
    assert_eq!(row["definitions_version"], DEFINITIONS_VERSION);
    assert_eq!(row["scored"], true);
}

#[test]
fn exports_blind_cause_and_reports_revision_separately() {
    let mut alice = judgment(80, "alice", Cause::Test);
    alice.cause = Cause::Product;
    alice.cause_rating = CauseRating::Revised(Cause::Product);
    alice.severity = Severity::Critical;
    let bob = judgment(80, "bob", Cause::Test);
    let result = export_agreed_judgments(&[bob, alice], None, None).unwrap();
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.rows[0]["cause"], "test");
    assert_eq!(result.rows[0]["product_defect"], "no");
    assert_eq!(result.rows[0]["label"], "test");
    assert_eq!(result.rows[0]["revised_cause"], "product");

    let mut revised_alice = judgment(81, "alice", Cause::Test);
    revised_alice.cause = Cause::Product;
    revised_alice.cause_rating = CauseRating::Revised(Cause::Product);
    let product_bob = judgment(81, "bob", Cause::Product);
    let result = export_agreed_judgments(&[revised_alice, product_bob], None, None).unwrap();
    assert!(result.rows.is_empty());

    let mut maintainer_judgment = judgment(82, "carol", Cause::Test);
    maintainer_judgment.cause = Cause::Product;
    maintainer_judgment.cause_rating = CauseRating::Revised(Cause::Product);
    let result = export_agreed_judgments(&[maintainer_judgment], None, Some("carol")).unwrap();
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.rows[0]["cause"], "test");
    assert_eq!(result.rows[0]["product_defect"], "no");
    assert_eq!(result.rows[0]["revised_cause"], "product");
}

#[test]
fn requires_two_players_or_maintainer_confirmation() {
    let single = vec![judgment(11, "alice", Cause::Test)];
    assert!(
        export_agreed_judgments(&single, None, None)
            .unwrap()
            .rows
            .is_empty()
    );
    let confirmed = export_agreed_judgments(&single, None, Some("alice")).unwrap();
    assert_eq!(confirmed.rows[0]["cause_confidence"], "certain");
    assert_eq!(
        confirmed.rows[0]["cause_source"],
        "control-room:maintainer:alice"
    );

    let agreeing = vec![
        judgment(12, "alice", Cause::Test),
        judgment(12, "bob", Cause::Test),
    ];
    let fallback = export_agreed_judgments(&agreeing, None, Some("carol")).unwrap();
    assert_eq!(
        fallback.rows[0]["cause_source"],
        "control-room:agreement:alice+bob"
    );

    let repeated = vec![
        judgment(13, "alice", Cause::Test),
        judgment(13, "alice", Cause::Product),
        judgment(13, "bob", Cause::Product),
    ];
    let result = export_agreed_judgments(&repeated, None, None).unwrap();
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.rows[0]["cause"], "product");
    assert_eq!(result.rows[0]["product_defect"], "yes");
}

#[test]
fn lists_player_disagreement_without_exporting() {
    let judgments = vec![
        judgment(20, "alice", Cause::Test),
        judgment(20, "bob", Cause::Test),
        judgment(20, "carol", Cause::Product),
        judgment(20, "dave", Cause::Product),
    ];
    let result = export_agreed_judgments(&judgments, None, None).unwrap();
    assert!(result.rows.is_empty());
    assert_eq!(
        result.conflicts,
        vec![Conflict::Disagreement { job_id: 20 }]
    );
    assert_eq!(
        result.conflicts[0].to_string(),
        "job 20: players disagree without a two-player majority"
    );
}

#[test]
fn preserves_audited_label_and_reports_conflict() {
    let audited = AuditedDataset::from_json(
        r#"{"entries":[
            {"job_id":30,"reference":"poo#123","label":"test","cause":"test","confidence":"certain","rationale":"ticket"},
            {"job_id":31,"label":"product","product_defect":"yes","cause_source":"rule:ticket","evidence":"decisive","scored":false}
        ]}"#,
    )
    .unwrap();
    let judgments = vec![
        judgment(30, "alice", Cause::Test),
        judgment(30, "bob", Cause::Test),
        judgment(31, "alice", Cause::Test),
        judgment(31, "bob", Cause::Test),
    ];
    let result = export_agreed_judgments(&judgments, Some(&audited), None).unwrap();
    assert_eq!(result.rows.len(), 2);
    let matching = &result.rows[0];
    assert_eq!(matching["label"], "test");
    assert_eq!(matching["cause"], "test");
    assert_eq!(matching["cause_confidence"], "plausible");
    assert_eq!(matching["confidence"], "certain");
    assert_eq!(matching["cause_source"], "ticket-audited:poo#123");
    assert_eq!(matching["product_defect"], "no");
    assert_eq!(matching["evidence"], "decisive");
    assert_eq!(matching["severity"], "non-critical");
    assert_eq!(matching["reason_rating"], "grounded");
    assert_eq!(matching["test_name"], "test@uefi");
    assert_eq!(matching["definitions_version"], DEFINITIONS_VERSION);
    assert_eq!(matching["scored"], true);

    let conflicting = &result.rows[1];
    assert_eq!(conflicting["label"], "product");
    assert_eq!(conflicting["cause"], "product");
    assert_eq!(conflicting["product_defect"], "yes");
    assert_eq!(conflicting["cause_source"], "rule:ticket");
    assert_eq!(conflicting["scored"], false);
    assert_eq!(conflicting["evidence"], "decisive");
    assert_eq!(
        result.conflicts,
        vec![Conflict::Audited {
            job_id: 31,
            audited: "product".to_string(),
            judged: "test".to_string(),
        }]
    );
    assert_eq!(
        result.conflicts[0].to_string(),
        "job 31: ticket-audited cause 'product' differs from judged cause 'test'"
    );
}

#[test]
fn normalizes_audited_causes_and_unlabelled_entries() {
    let audited = AuditedDataset::from_json(
        r#"[{"job_id":40,"label":"infra"},{"job_id":41,"label":"unclear"},{"job_id":42,"label":"Product bug"}]"#,
    )
    .unwrap();
    let judgments = vec![
        judgment(40, "alice", Cause::Infrastructure),
        judgment(40, "bob", Cause::Infrastructure),
        judgment(41, "alice", Cause::Test),
        judgment(41, "bob", Cause::Test),
        judgment(42, "alice", Cause::Product),
        judgment(42, "bob", Cause::Product),
        judgment(45, "alice", Cause::Test),
        judgment(45, "bob", Cause::Test),
    ];
    let result = export_agreed_judgments(&judgments, Some(&audited), None).unwrap();
    assert_eq!(result.rows.len(), 4);
    assert_eq!(result.rows[0]["cause"], "infrastructure");
    assert_eq!(result.rows[0]["label"], "infra");
    assert_eq!(result.rows[0]["product_defect"], "no");
    assert_eq!(result.rows[0]["cause_source"], "ticket-audited:unknown");
    assert_eq!(result.rows[1]["cause"], "unclear");
    assert_eq!(result.rows[1]["label"], "unclear");
    assert_eq!(result.rows[1]["product_defect"], "unproven");
    assert_eq!(result.rows[1]["scored"], false);
    assert_eq!(result.rows[2]["cause"], "product");
    assert_eq!(result.rows[2]["product_defect"], "yes");
    assert_eq!(result.rows[3]["job_id"], 45);
    assert_eq!(result.rows[3]["cause"], "test");
    assert_eq!(result.conflicts.len(), 1);
}

#[test]
fn fills_missing_audited_fields_from_cause_only_entries() {
    let audited = AuditedDataset::from_json(
        r#"[{"job_id":70,"cause":"product"},{"job_id":71,"cause":"test"},{"job_id":72,"cause":"infrastructure"},{"job_id":73,"cause":"weird"},{"job_id":74}]"#,
    )
    .unwrap();
    let mut judgments = Vec::new();
    for (job, cause) in [
        (70, Cause::Product),
        (71, Cause::Test),
        (72, Cause::Infrastructure),
        (73, Cause::Test),
        (74, Cause::Test),
    ] {
        judgments.push(judgment(job, "alice", cause));
        judgments.push(judgment(job, "bob", cause));
    }
    let result = export_agreed_judgments(&judgments, Some(&audited), None).unwrap();
    assert_eq!(result.rows.len(), 5);
    assert_eq!(result.rows[0]["label"], "product");
    assert_eq!(result.rows[0]["product_defect"], "yes");
    assert_eq!(result.rows[1]["label"], "test");
    assert_eq!(result.rows[1]["product_defect"], "no");
    assert_eq!(result.rows[2]["label"], "infra");
    assert_eq!(result.rows[2]["product_defect"], "no");
    assert_eq!(result.rows[3]["label"], "unclear");
    assert_eq!(result.rows[3]["product_defect"], "unproven");
    assert_eq!(result.rows[3]["scored"], false);
    assert_eq!(result.rows[4]["cause"], "test");
    assert_eq!(result.rows[4]["label"], "test");
    assert_eq!(result.rows[4]["product_defect"], "no");
    assert_eq!(result.conflicts.len(), 1);
}

#[test]
fn derives_unproven_when_audited_evidence_is_insufficient() {
    let audited = AuditedDataset::from_json(
        r#"[{"job_id":50,"label":"test","evidence":"insufficient","cause_confidence":"plausible"}]"#,
    )
    .unwrap();
    let mut unproven = judgment(50, "alice", Cause::Test);
    unproven.evidence = Evidence::Insufficient;
    unproven.evidence_mark = None;
    unproven.missing_reason = Some(MissingReason::TestReportsNothing);
    let mut bob = judgment(50, "bob", Cause::Test);
    bob.evidence = Evidence::Insufficient;
    bob.evidence_mark = None;
    bob.missing_reason = Some(MissingReason::FileNotUploaded);
    let judgments = vec![unproven.clone(), bob];
    let result = export_agreed_judgments(&judgments, Some(&audited), None).unwrap();
    assert_eq!(result.rows[0]["product_defect"], "unproven");
    assert_eq!(result.rows[0]["cause_confidence"], "plausible");
    assert_eq!(result.rows[0]["evidence"], "insufficient");
}

#[test]
fn judgment_product_defect_matches_export_values() {
    let mut j = judgment(60, "alice", Cause::Product);
    assert_eq!(j.product_defect(), ProductDefect::Yes);
    j.evidence = Evidence::Insufficient;
    assert_eq!(j.product_defect(), ProductDefect::Unproven);
    let _: Option<LlmComment> = None;
    let _ = EvidenceMark::ScreenshotRegion {
        screenshot: "a.png".to_string(),
        x: 1,
        y: 2,
        width: 3,
        height: 4,
        module: None,
        step: None,
    };
}

#[test]
fn agreement_requires_same_evidence_and_marks_axis_differences() {
    let alice = judgment(90, "alice", Cause::Test);
    let mut bob = judgment(90, "bob", Cause::Test);
    bob.evidence = Evidence::Insufficient;
    bob.evidence_mark = None;
    bob.missing_reason = Some(MissingReason::Unknown);
    let result = export_agreed_judgments(&[alice.clone(), bob], None, None).unwrap();
    assert!(result.rows.is_empty());
    assert_eq!(
        result.conflicts,
        vec![Conflict::Disagreement { job_id: 90 }]
    );

    let mut alice_severity = judgment(91, "alice", Cause::Test);
    alice_severity.severity = Severity::Critical;
    let bob_same_reason = judgment(91, "bob", Cause::Test);
    let mixed_severity =
        export_agreed_judgments(&[alice_severity, bob_same_reason], None, None).unwrap();
    assert_eq!(mixed_severity.rows[0]["severity"], "unknown");
    assert_eq!(mixed_severity.rows[0]["reason_rating"], "grounded");

    let mut alice_reason = judgment(92, "alice", Cause::Test);
    alice_reason.reasons = ReasonRating::MadeUp;
    let bob_reason = judgment(92, "bob", Cause::Test);
    let mixed_reason = export_agreed_judgments(&[alice_reason, bob_reason], None, None).unwrap();
    assert_eq!(mixed_reason.rows[0]["severity"], "non-critical");
    assert!(mixed_reason.rows[0].get("reason_rating").is_none());
}

#[test]
fn audited_product_defect_uses_copied_evidence_and_unclear_is_unscored() {
    let audited = AuditedDataset::from_json(
        r#"[{"job_id":55,"label":"product"},{"job_id":56,"label":"unclear","scored":false}]"#,
    )
    .unwrap();
    let mut alice = judgment(55, "alice", Cause::Test);
    alice.evidence = Evidence::Insufficient;
    alice.evidence_mark = None;
    alice.missing_reason = Some(MissingReason::Unknown);
    let mut bob = judgment(55, "bob", Cause::Test);
    bob.evidence = Evidence::Insufficient;
    bob.evidence_mark = None;
    bob.missing_reason = Some(MissingReason::Unknown);
    let mut unclear_alice = judgment(56, "alice", Cause::Test);
    let mut unclear_bob = judgment(56, "bob", Cause::Test);
    let result = export_agreed_judgments(
        &[alice, bob, unclear_alice.clone(), {
            unclear_bob.severity = Severity::Unknown;
            unclear_bob
        }],
        Some(&audited),
        None,
    )
    .unwrap();
    assert_eq!(result.rows.len(), 2);
    assert_eq!(result.rows[0]["product_defect"], "unproven");
    assert_eq!(result.rows[0]["evidence"], "insufficient");
    assert_eq!(result.rows[1]["label"], "unclear");
    assert_eq!(result.rows[1]["scored"], false);
    unclear_alice.reasons = ReasonRating::Grounded;
    assert_eq!(unclear_alice.reasons, ReasonRating::Grounded);
}
