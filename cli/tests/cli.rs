use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use ocr_cli::{PostArgs, run_cli, run_post_with_options};

fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}
use ocr_core::judgment::{CauseRating, EvidenceMark, GateRating, Judgment, ReasonRating};
use ocr_core::taxonomy::{Cause, DEFINITIONS_VERSION, Evidence, Severity};
use ocr_core::{
    ApiCredentials, CommentIds, PostOptions, PostTransport, comments_sidecar_path,
    render_judgment_comment,
};

#[derive(Debug, Clone)]
struct RecordedRequest {
    method: String,
    path: String,
}

struct MockServer {
    url: String,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
}

impl MockServer {
    fn start(status: u16, body: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else {
                    break;
                };
                let mut buffer = Vec::new();
                let mut chunk = [0_u8; 4096];
                let header_end = loop {
                    let read = stream.read(&mut chunk).unwrap_or(0);
                    if read == 0 {
                        break None;
                    }
                    buffer.extend_from_slice(&chunk[..read]);
                    if let Some(position) =
                        buffer.windows(4).position(|window| window == b"\r\n\r\n")
                    {
                        break Some(position);
                    }
                };
                let Some(header_end) = header_end else {
                    continue;
                };
                let head = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
                let request_line = head.lines().next().unwrap_or("");
                let mut parts = request_line.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let path = parts.next().unwrap_or("").to_string();
                let headers: BTreeMap<String, String> = head
                    .lines()
                    .skip(1)
                    .filter_map(|line| line.split_once(':'))
                    .map(|(name, value)| {
                        (name.trim().to_ascii_lowercase(), value.trim().to_string())
                    })
                    .collect();
                let content_length = headers
                    .get("content-length")
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(0);
                let mut body_bytes = buffer[header_end + 4..].to_vec();
                while body_bytes.len() < content_length {
                    let read = stream.read(&mut chunk).unwrap_or(0);
                    if read == 0 {
                        break;
                    }
                    body_bytes.extend_from_slice(&chunk[..read]);
                }
                recorded
                    .lock()
                    .unwrap()
                    .push(RecordedRequest { method, path });
                let response = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        Self {
            url: format!("http://{address}"),
            requests,
        }
    }
}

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
fn post_dry_run_prints_exact_text_without_sidecar_or_network() {
    let dir = tempfile::tempdir().unwrap();
    let judgments_path = dir.path().join("judgments.jsonl");
    let single = judgment(10, "alice", Cause::Test);
    let other = judgment(11, "bob", Cause::Product);
    fs::write(
        &judgments_path,
        format!(
            "{}\n{}\n",
            serde_json::to_string(&single).unwrap(),
            serde_json::to_string(&other).unwrap()
        ),
    )
    .unwrap();
    let path = judgments_path.to_str().unwrap();
    assert!(
        run_cli(args(&[
            "control-room",
            "post",
            "--host",
            "https://example.test",
            "--judgments",
            path,
            "--job",
            "10",
            "--transport",
            "builtin",
            "--dry-run",
        ]))
        .is_ok()
    );
    assert!(!comments_sidecar_path(&judgments_path).exists());
    assert!(
        run_cli(args(&[
            "control-room",
            "post",
            "--host",
            "https://example.test",
            "--judgments",
            path,
            "--dry-run",
            "--transport",
            "bogus",
        ]))
        .is_err()
    );
    assert!(run_cli(args(&["control-room", "post", "--judgments", path])).is_err());
    assert!(
        run_cli(args(&[
            "control-room",
            "post",
            "--host",
            " ",
            "--judgments",
            path,
            "--dry-run",
        ]))
        .is_err()
    );

    let binary = env!("CARGO_BIN_EXE_control-room");
    let output = Command::new(binary)
        .args([
            "post",
            "--host",
            "https://example.test",
            "--judgments",
            path,
            "--job",
            "10",
            "--dry-run",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{}\n", render_judgment_comment(&single))
    );
}

#[test]
fn post_creates_then_updates_comment_and_reports_errors() {
    let dir = tempfile::tempdir().unwrap();
    let judgments_path = dir.path().join("judgments.jsonl");
    fs::write(
        &judgments_path,
        format!(
            "{}\n",
            serde_json::to_string(&judgment(10, "alice", Cause::Test)).unwrap()
        ),
    )
    .unwrap();
    let args = PostArgs {
        host: "https://example.test".to_string(),
        judgments: Some(judgments_path.clone()),
        job: None,
        dry_run: false,
        transport: Some(PostTransport::Builtin),
    };
    let server = MockServer::start(200, r#"{"id": 77}"#);
    let mut options = PostOptions::for_host(&server.url).unwrap();
    options.transport = Some(PostTransport::Builtin);
    options.credentials = Some(ApiCredentials::new("key", "secret"));
    options.min_interval = Duration::ZERO;
    run_post_with_options(&args, &options).unwrap();
    let sidecar = comments_sidecar_path(&judgments_path);
    assert_eq!(
        CommentIds::load(&sidecar)
            .unwrap()
            .get("https://example.test", "alice", 10),
        Some(77)
    );

    let update_server = MockServer::start(200, r#"{"id": 78}"#);
    let mut update_options = PostOptions::for_host(&update_server.url).unwrap();
    update_options.transport = Some(PostTransport::Builtin);
    update_options.credentials = Some(ApiCredentials::new("key", "secret"));
    update_options.min_interval = Duration::ZERO;
    run_post_with_options(&args, &update_options).unwrap();
    assert_eq!(
        CommentIds::load(&sidecar)
            .unwrap()
            .get("https://example.test", "alice", 10),
        Some(78)
    );
    assert_eq!(update_server.requests.lock().unwrap()[0].method, "PUT");
    assert_eq!(
        update_server.requests.lock().unwrap()[0].path,
        "/api/v1/jobs/10/comments/77"
    );

    let failing = MockServer::start(500, "broken");
    let mut failing_options = PostOptions::for_host(&failing.url).unwrap();
    failing_options.transport = Some(PostTransport::Builtin);
    failing_options.credentials = Some(ApiCredentials::new("key", "secret"));
    failing_options.min_interval = Duration::ZERO;
    assert!(run_post_with_options(&args, &failing_options).is_err());

    fs::write(&sidecar, "{broken").unwrap();
    assert!(run_post_with_options(&args, &update_options).is_err());

    let bad_args = PostArgs {
        host: "https://example.test".to_string(),
        judgments: Some(dir.path().to_path_buf()),
        job: None,
        dry_run: false,
        transport: None,
    };
    assert!(run_post_with_options(&bad_args, &options).is_err());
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
