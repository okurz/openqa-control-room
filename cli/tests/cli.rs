use std::fs;
use std::process::Command;

use ocr_cli::run_cli;

fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}
use ocr_core::judgment::{CauseRating, EvidenceMark, GateRating, Judgment, ReasonRating};
use ocr_core::taxonomy::{Cause, DEFINITIONS_VERSION, Evidence, Severity};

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
fn help_and_argument_errors_are_handled() {
    assert!(run_cli(args(&["control-room", "--help"])).is_ok());
    assert!(run_cli(args(&["control-room", "unknown"])).is_err());
}

#[test]
fn fetch_command_accepts_host_data_limit_and_group() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_str().unwrap();
    assert!(
        run_cli(args(&[
            "control-room",
            "fetch",
            "--host",
            "http://127.0.0.1:1",
            "--data",
            data,
            "--limit",
            "0",
        ]))
        .is_ok()
    );
    assert!(
        run_cli(args(&[
            "control-room",
            "fetch",
            "--host",
            "http://127.0.0.1:1",
            "--data",
            data,
            "--limit",
            "0",
            "--group",
            "3",
        ]))
        .is_ok()
    );
    assert!(
        run_cli(args(&[
            "control-room",
            "fetch",
            "--host",
            " ",
            "--limit",
            "0"
        ]))
        .is_err()
    );
}

#[test]
fn export_writes_agreed_judgments_and_reports_conflicts() {
    let dir = tempfile::tempdir().unwrap();
    let judgments_path = dir.path().join("judgments.jsonl");
    let lines = [
        serde_json::to_string(&judgment(10, "alice", Cause::Test)).unwrap(),
        serde_json::to_string(&judgment(10, "bob", Cause::Test)).unwrap(),
    ];
    fs::write(&judgments_path, format!("{}\n{}\n", lines[0], lines[1])).unwrap();
    let output_path = dir.path().join("rows.jsonl");
    assert!(
        run_cli(args(&[
            "control-room",
            "export",
            "--judgments",
            judgments_path.to_str().unwrap(),
            "--output",
            output_path.to_str().unwrap(),
        ]))
        .is_ok()
    );
    let output = fs::read_to_string(&output_path).unwrap();
    let row: serde_json::Value = serde_json::from_str(output.trim()).unwrap();
    assert_eq!(row["job_id"], 10);
    assert_eq!(row["cause"], "test");
    assert_eq!(row["cause_source"], "control-room:agreement:alice+bob");

    let audited_path = dir.path().join("audited.json");
    fs::write(
        &audited_path,
        r#"{"entries":[{"job_id":10,"label":"product"}]}"#,
    )
    .unwrap();
    assert!(
        run_cli(args(&[
            "control-room",
            "export",
            "--judgments",
            judgments_path.to_str().unwrap(),
            "--audited",
            audited_path.to_str().unwrap(),
        ]))
        .is_ok()
    );

    let single_path = dir.path().join("single.jsonl");
    fs::write(
        &single_path,
        format!(
            "{}\n",
            serde_json::to_string(&judgment(11, "alice", Cause::Test)).unwrap()
        ),
    )
    .unwrap();
    let confirmed_path = dir.path().join("confirmed.jsonl");
    assert!(
        run_cli(args(&[
            "control-room",
            "export",
            "--judgments",
            single_path.to_str().unwrap(),
            "--maintainer",
            "alice",
            "--output",
            confirmed_path.to_str().unwrap(),
        ]))
        .is_ok()
    );
    let row: serde_json::Value =
        serde_json::from_str(fs::read_to_string(&confirmed_path).unwrap().trim()).unwrap();
    assert_eq!(row["cause_confidence"], "certain");
}

#[test]
fn binary_reports_help_and_failures() {
    let binary = env!("CARGO_BIN_EXE_control-room");
    let help = Command::new(binary).arg("--help").output().unwrap();
    assert!(help.status.success());
    let failure = Command::new(binary).arg("unknown").output().unwrap();
    assert!(!failure.status.success());
}

#[test]
fn fetch_refresh_scans_existing_snapshot_directories() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_str().unwrap();
    assert!(
        run_cli(args(&[
            "control-room",
            "fetch",
            "--host",
            "http://127.0.0.1:1",
            "--data",
            data,
            "--refresh",
        ]))
        .is_ok()
    );
    assert!(
        run_cli(args(&[
            "control-room",
            "fetch",
            "--host",
            "http://127.0.0.1:1",
            "--data",
            data,
            "--refresh",
            "--job",
            "7",
        ]))
        .is_ok()
    );
}

#[test]
fn audio_command_exports_music_and_effects() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("audio");
    assert!(
        run_cli(args(&[
            "control-room",
            "audio",
            "--out",
            out.to_str().unwrap(),
        ]))
        .is_ok()
    );
    assert!(out.join("music_spy_lounge.wav").is_file());
    assert!(out.join("footstep.wav").is_file());
    assert!(out.join("achievement.wav").is_file());
    let blocked = dir.path().join("file");
    fs::write(&blocked, "x").unwrap();
    assert!(
        run_cli(args(&[
            "control-room",
            "audio",
            "--out",
            blocked.to_str().unwrap(),
        ]))
        .is_err()
    );
}
