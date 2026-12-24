use ocr_core::client::{HistoryJob, OpenQaClient};
use ocr_core::snapshot::*;
use ocr_core::taxonomy::Novelty;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

const COMMENTS: &str = include_str!("fixtures/comments_6414862.json");
const DETAILS: &str = include_str!("fixtures/details_6414862.json");
const HISTORY: &str = include_str!("fixtures/history_6414862.json");
const JOBS: &str = include_str!("fixtures/jobs_list.json");
const LOG_TAIL: &str = include_str!("fixtures/autoinst_log_tail.txt");

struct MockServer {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl MockServer {
    fn start(
        handler: impl Fn(&str) -> (u16, Vec<u8>, &'static str) + Send + Sync + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let handler = Arc::new(handler);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else {
                    break;
                };
                let mut buffer = Vec::new();
                let mut chunk = [0_u8; 1024];
                loop {
                    let count = stream.read(&mut chunk).unwrap();
                    if count == 0 {
                        break;
                    }
                    buffer.extend_from_slice(&chunk[..count]);
                    if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
                        break;
                    }
                }
                let head = String::from_utf8_lossy(&buffer).to_string();
                let path = head
                    .lines()
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("")
                    .to_string();
                recorded.lock().unwrap().push(path.clone());
                let (status, body, content_type) = handler(&path);
                let head = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(&body).unwrap();
                stream.flush().unwrap();
            }
        });
        Self {
            url: format!("http://{address}"),
            requests,
        }
    }
}

fn fixture_server() -> MockServer {
    MockServer::start(|path| match path {
        "/api/v1/jobs?result=failed,softfailed&limit=100&offset=0" => {
            (200, JOBS.as_bytes().to_vec(), "application/json")
        }
        "/api/v1/jobs/6414862/comments" => (200, COMMENTS.as_bytes().to_vec(), "application/json"),
        "/api/v1/jobs/6414862/details" => (200, DETAILS.as_bytes().to_vec(), "application/json"),
        "/api/v1/jobs/6414862/history?previous_limit=50&next_limit=0" => {
            (200, HISTORY.as_bytes().to_vec(), "application/json")
        }
        "/tests/6414862/images/agama-27.png"
        | "/tests/6414862/images/agama-28.png"
        | "/tests/6414862/images/agama-29.png" => (200, vec![1, 2, 3], "image/png"),
        "/needles/opensuse/agama-agma-storage-tab-20261021.png"
        | "/needles/opensuse/agama-encryption-tab-20260224.png" => (200, vec![4, 5], "image/png"),
        "/tests/6414862/file/autoinst-log.txt" => (200, LOG_TAIL.as_bytes().to_vec(), "text/plain"),
        "/tests/6414862/file/serial0.txt" => {
            (200, b"serial line 1\nserial line 2".to_vec(), "text/plain")
        }
        "/api/v1/jobs/6425486/comments" | "/api/v1/jobs/6425487/comments" => {
            (200, b"[]".to_vec(), "application/json")
        }
        path => panic!("unexpected request {path}"),
    })
}

#[test]
fn fetches_real_shape_fixture_into_snapshot_directory() {
    let server = fixture_server();
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let summary = fetch_snapshots(
        &client,
        dir.path(),
        &FetchOptions {
            limit: 10,
            group_id: None,
            batch_size: 100,
        },
    )
    .unwrap();
    assert_eq!(
        summary,
        FetchSummary {
            fetched: 1,
            scanned: 2,
            warnings: Vec::new()
        }
    );
    let snapshot = load_snapshot(&dir.path().join("6414862/snapshot.json")).unwrap();
    assert_eq!(snapshot.job_id, 6414862);
    assert_eq!(snapshot.result, "failed");
    assert_eq!(snapshot.group.as_deref(), Some("openSUSE Tumbleweed"));
    assert_eq!(
        snapshot.settings.get("BUILD").map(String::as_str),
        Some("20261218")
    );
    assert_eq!(snapshot.novelty, Novelty::New);
    assert_eq!(
        snapshot.llm_comment.classification,
        Some(ocr_core::taxonomy::Cause::Test)
    );
    assert_eq!(snapshot.llm_comment.bisect, Some(false));
    assert_eq!(snapshot.llm_comment.restart, Some(false));
    assert!(snapshot.llm_comment.summary.contains("needle"));
    assert_eq!(snapshot.failing_modules.len(), 1);
    assert_eq!(snapshot.failing_modules[0].name, "agama");
    let details = &snapshot.failing_modules[0].details;
    let failing = details
        .iter()
        .find(|detail| detail.screenshot.as_deref() == Some("agama-29.png"))
        .unwrap();
    assert_eq!(
        failing.screenshot_file.as_deref(),
        Some("screenshots/agama-29.png")
    );
    assert_eq!(
        failing.needle_image_file.as_deref(),
        Some("needles/agama-encryption-tab-20260224.png")
    );
    assert_eq!(
        snapshot.screenshots,
        vec![
            "screenshots/agama-27.png",
            "screenshots/agama-28.png",
            "screenshots/agama-29.png"
        ]
    );
    assert_eq!(
        snapshot.needle_images,
        vec![
            "needles/agama-agma-storage-tab-20261021.png",
            "needles/agama-encryption-tab-20260224.png"
        ]
    );
    assert!(
        dir.path()
            .join("6414862/screenshots/agama-29.png")
            .is_file()
    );
    assert!(
        dir.path()
            .join("6414862/needles/agama-encryption-tab-20260224.png")
            .is_file()
    );
    let excerpt = snapshot.failing_modules[0]
        .autoinst_log_excerpt
        .as_deref()
        .unwrap();
    assert!(excerpt.contains("Isotovideo exit status"));
    assert!(!excerpt.contains('\u{1b}'));
    assert_eq!(
        snapshot.serial_log_excerpt.as_deref(),
        Some("serial line 1\nserial line 2")
    );
    fs::write(dir.path().join("stray.txt"), "x").unwrap();
    let mut earlier = snapshot.clone();
    earlier.job_id = 1;
    fs::create_dir_all(dir.path().join("000001")).unwrap();
    fs::write(
        dir.path().join("000001/snapshot.json"),
        serde_json::to_string(&earlier).unwrap(),
    )
    .unwrap();
    let all = load_snapshots(dir.path()).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].job_id, 1);
    assert_eq!(all[1].job_id, 6414862);
    fs::create_dir_all(dir.path().join("broken")).unwrap();
    fs::write(dir.path().join("broken/snapshot.json"), "{not json").unwrap();
    assert!(load_snapshots(dir.path()).is_err());
    let (all, warnings) = load_snapshots_lenient(dir.path()).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("broken"));
    assert!(warnings[0].contains("skipped corrupt snapshot"));
    assert!(load_snapshots_lenient(&dir.path().join("missing")).is_err());
}

#[test]
fn respects_limit_and_paginates() {
    let server = fixture_server();
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let zero = fetch_snapshots(&client, dir.path(), &FetchOptions::with_limit(0)).unwrap();
    assert_eq!(
        zero,
        FetchSummary {
            fetched: 0,
            scanned: 0,
            warnings: Vec::new()
        }
    );
    let one = fetch_snapshots(&client, dir.path(), &FetchOptions::with_limit(1)).unwrap();
    assert_eq!(
        one,
        FetchSummary {
            fetched: 1,
            scanned: 1,
            warnings: Vec::new()
        }
    );
    let empty_server = MockServer::start(|path| match path {
        "/api/v1/jobs?result=failed,softfailed&limit=100&offset=0" => {
            (200, b"{\"jobs\":[]}".to_vec(), "application/json")
        }
        other => panic!("unexpected {other}"),
    });
    let empty_client = OpenQaClient::with_rate_limit(&empty_server.url, 0.0).unwrap();
    let empty = fetch_snapshots(&empty_client, dir.path(), &FetchOptions::default()).unwrap();
    assert_eq!(
        empty,
        FetchSummary {
            fetched: 0,
            scanned: 0,
            warnings: Vec::new()
        }
    );
}

#[test]
fn handles_small_batches_and_non_failed_jobs() {
    let server = MockServer::start(|path| match path {
        "/api/v1/jobs?result=failed,softfailed&limit=2&offset=0&groupid=3" => (
            200,
            serde_json::json!({"jobs": [
                {"id": 1, "result": "passed"},
                {"id": 2, "result": "failed"}
            ]})
            .to_string()
            .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/2/comments" => (200, b"[]".to_vec(), "application/json"),
        "/api/v1/jobs?result=failed,softfailed&limit=2&offset=2&groupid=3" => {
            (200, b"{\"jobs\":[]}".to_vec(), "application/json")
        }
        other => panic!("unexpected {other}"),
    });
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let options = FetchOptions {
        limit: 10,
        group_id: Some(3),
        batch_size: 2,
    };
    let summary = fetch_snapshots(&client, dir.path(), &options).unwrap();
    assert_eq!(
        summary,
        FetchSummary {
            fetched: 0,
            scanned: 2,
            warnings: Vec::new()
        }
    );
}

#[test]
fn computes_novelty_from_earlier_builds_only() {
    let history = vec![
        HistoryJob {
            id: 10,
            result: Some("failed".to_string()),
            settings: BTreeMap::from([("BUILD".to_string(), "same".to_string())]),
        },
        HistoryJob {
            id: 20,
            result: Some("passed".to_string()),
            settings: BTreeMap::from([("BUILD".to_string(), "old".to_string())]),
        },
        HistoryJob {
            id: 5,
            result: Some("failed".to_string()),
            settings: BTreeMap::from([("BUILD".to_string(), "older".to_string())]),
        },
    ];
    assert_eq!(compute_novelty(21, Some("same"), &history), Novelty::New);
    assert_eq!(
        compute_novelty(10, Some("same"), &history),
        Novelty::Recurring
    );
    assert_eq!(compute_novelty(1, Some("same"), &history), Novelty::Unknown);
    assert_eq!(
        compute_novelty(
            20,
            None,
            &[HistoryJob {
                id: 19,
                result: Some("passed".to_string()),
                settings: BTreeMap::new(),
            }]
        ),
        Novelty::New
    );
}

#[test]
fn sanitizes_filenames_and_truncates_log_tails() {
    assert_eq!(sanitize_filename("a b/c.png"), "a_b_c.png");
    assert_eq!(sanitize_filename(""), "file");
    assert_eq!(tail_excerpt("a\nb\n"), "a\nb");
    let many: String = (0..50).map(|index| format!("line {index}\n")).collect();
    let tail = tail_excerpt(&many);
    assert!(tail.starts_with("line 10"));
    assert!(tail.ends_with("line 49"));
    let long = "x".repeat(9000);
    assert_eq!(tail_excerpt(&long).chars().count(), 8000);
}

#[test]
fn saves_needle_from_direct_needle_field_and_ignores_missing_needle_image() {
    let server = MockServer::start(|path| {
        match path {
        "/api/v1/jobs/5/history?previous_limit=50&next_limit=0" => {
            (200, b"{\"jobs\":[]}".to_vec(), "application/json")
        }
        "/api/v1/jobs/5/comments" => (
            200,
            serde_json::json!([{"id": 1, "userName": "geekotest", "text": "**LLM Investigation summary:** Test issue"}])
                .to_string()
                .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/5/details" => (
            200,
            serde_json::json!({"job": {
                "id": 5, "name": "j", "result": "softfailed", "settings": {"DISTRI": "opensuse", "BUILD": "1"},
                "logs": [],
                "testresults": [
                    {"name": "passed_module", "result": "passed", "details": []},
                    {"name": "m", "result": "softfailed", "details": [
                        {"result": "fail", "screenshot": "shot.png", "needle": "direct-needle"}
                    ]},
                    {"name": "missing_needle", "result": "failed", "details": [
                        {"result": "fail", "screenshot": "shot2.png", "needles": [{"name": "gone"}]}
                    ]},
                    {"name": "fallback", "result": "softfailed", "details": [
                        {"result": "ok", "screenshot": "fallback.png"}
                    ]},
                    {"name": "noscreen", "result": "failed", "details": [
                        {"result": "fail"}
                    ]}
                ]
            }})
            .to_string()
            .into_bytes(),
            "application/json",
        ),
        "/tests/5/images/shot.png" => (200, vec![1], "image/png"),
        "/tests/5/images/shot2.png" => (200, vec![2], "image/png"),
        "/tests/5/images/fallback.png" => (200, vec![4], "image/png"),
        "/needles/opensuse/direct-needle.png" => (200, vec![3], "image/png"),
        "/needles/opensuse/gone.png" => (404, b"no".to_vec(), "text/plain"),
        "/api/v1/jobs?result=failed,softfailed&limit=100&offset=0" => (
            200,
            b"{\"jobs\":[{\"id\":5,\"result\":\"softfailed\"}]}".to_vec(),
            "application/json",
        ),
        other => panic!("unexpected {other}"),
    }
    });
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let summary = fetch_snapshots(&client, dir.path(), &FetchOptions::with_limit(1)).unwrap();
    assert_eq!(summary.fetched, 1);
    let snapshot = load_snapshot(&dir.path().join("5/snapshot.json")).unwrap();
    assert_eq!(snapshot.failing_modules.len(), 4);
    assert_eq!(
        snapshot.failing_modules[0].details[0]
            .needle_image_file
            .as_deref(),
        Some("needles/direct-needle.png")
    );
    assert_eq!(
        snapshot.failing_modules[1].details[0].needle_image_file,
        None
    );
    assert_eq!(
        snapshot.failing_modules[2].details[0]
            .screenshot_file
            .as_deref(),
        Some("screenshots/fallback.png")
    );
    assert!(
        snapshot.failing_modules[3].details[0]
            .screenshot_file
            .is_none()
    );
    assert_eq!(snapshot.novelty, Novelty::Unknown);
    assert!(
        snapshot
            .failing_modules
            .iter()
            .all(|module| module.autoinst_log_excerpt.is_none())
    );
    assert_eq!(snapshot.serial_log_excerpt, None);
    assert!(snapshot.test.is_none());
    assert!(snapshot.group.is_none());
    assert!(server.requests.lock().unwrap().len() > 5);
}

#[test]
fn skips_needle_download_when_job_has_no_distri() {
    let server = MockServer::start(|path| {
        match path {
        "/api/v1/jobs?result=failed,softfailed&limit=100&offset=0" => (
            200,
            b"{\"jobs\":[{\"id\":6,\"result\":\"failed\"}]}".to_vec(),
            "application/json",
        ),
        "/api/v1/jobs/6/comments" => (
            200,
            serde_json::json!([{"id": 1, "userName": "geekotest", "text": "**LLM Investigation summary:** Test issue"}])
                .to_string()
                .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/6/details" => (
            200,
            serde_json::json!({"job": {
                "id": 6, "name": "j", "result": "failed", "settings": {"BUILD": "1"},
                "logs": [],
                "testresults": [
                    {"name": "m", "result": "failed", "details": [
                        {"result": "fail", "screenshot": "only.png", "needle": "some-needle"}
                    ]}
                ]
            }})
            .to_string()
            .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/6/history?previous_limit=50&next_limit=0" => {
            (200, b"{\"jobs\":[]}".to_vec(), "application/json")
        }
        "/tests/6/images/only.png" => (200, vec![7], "image/png"),
        other => panic!("unexpected {other}"),
    }
    });
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let summary = fetch_snapshots(&client, dir.path(), &FetchOptions::with_limit(1)).unwrap();
    assert_eq!(summary.fetched, 1);
    let snapshot = load_snapshot(&dir.path().join("6/snapshot.json")).unwrap();
    assert!(snapshot.needle_images.is_empty());
}

#[test]
fn skips_missing_screenshot_and_needle_with_warnings() {
    let server = MockServer::start(|path| {
        match path {
        "/api/v1/jobs?result=failed,softfailed&limit=100&offset=0" => (
            200,
            b"{\"jobs\":[{\"id\":7,\"result\":\"failed\"}]}".to_vec(),
            "application/json",
        ),
        "/api/v1/jobs/7/comments" => (
            200,
            serde_json::json!([{"id": 1, "userName": "geekotest", "text": "**LLM Investigation summary:** Test issue"}])
                .to_string()
                .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/7/details" => (
            200,
            serde_json::json!({"job": {
                "id": 7, "name": "j", "result": "failed", "settings": {"BUILD": "1", "DISTRI": "opensuse"},
                "logs": [],
                "testresults": [
                    {"name": "m", "result": "failed", "details": [
                        {"result": "fail", "screenshot": "missing.png"}
                    ]}
                ]
            }})
            .to_string()
            .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/7/history?previous_limit=50&next_limit=0" => {
            (200, b"{\"jobs\":[]}".to_vec(), "application/json")
        }
        "/tests/7/images/missing.png" => (500, b"err".to_vec(), "text/plain"),
        other => panic!("unexpected {other}"),
    }
    });
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let result = fetch_snapshots(&client, dir.path(), &FetchOptions::with_limit(1)).unwrap();
    assert_eq!(result.fetched, 1);
    assert_eq!(result.warnings.len(), 1);
    assert!(result.warnings[0].contains("missing.png"));
    let snapshot = load_snapshot(&dir.path().join("7/snapshot.json")).unwrap();
    assert!(snapshot.screenshots.is_empty());
    assert_eq!(snapshot.failing_modules[0].details[0].screenshot_file, None);
}

#[test]
fn skips_failing_needle_fetch_with_warning() {
    let server = MockServer::start(|path| {
        match path {
        "/api/v1/jobs?result=failed,softfailed&limit=100&offset=0" => (
            200,
            b"{\"jobs\":[{\"id\":9,\"result\":\"failed\"}]}".to_vec(),
            "application/json",
        ),
        "/api/v1/jobs/9/comments" => (
            200,
            serde_json::json!([{"id": 1, "userName": "geekotest", "text": "**LLM Investigation summary:** Test issue"}])
                .to_string()
                .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/9/details" => (
            200,
            serde_json::json!({"job": {
                "id": 9, "name": "j", "result": "failed", "settings": {"BUILD": "1", "DISTRI": "opensuse"},
                "logs": [],
                "testresults": [
                    {"name": "m", "result": "failed", "details": [
                        {"result": "fail", "screenshot": "shot.png", "needle": "badneedle"}
                    ]}
                ]
            }})
            .to_string()
            .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/9/history?previous_limit=50&next_limit=0" => {
            (200, b"{\"jobs\":[]}".to_vec(), "application/json")
        }
        "/tests/9/images/shot.png" => (200, vec![1, 2, 3], "image/png"),
        "/needles/opensuse/badneedle.png" => (500, b"err".to_vec(), "text/plain"),
        other => panic!("unexpected {other}"),
    }
    });
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let result = fetch_snapshots(&client, dir.path(), &FetchOptions::with_limit(1)).unwrap();
    assert_eq!(result.fetched, 1);
    assert_eq!(result.warnings.len(), 1);
    assert!(result.warnings[0].contains("badneedle"));
    let snapshot = load_snapshot(&dir.path().join("9/snapshot.json")).unwrap();
    assert_eq!(snapshot.screenshots.len(), 1);
    assert!(snapshot.needle_images.is_empty());
    assert_eq!(
        snapshot.failing_modules[0].details[0].needle_image_file,
        None
    );
}

#[test]
fn reports_screenshot_and_needle_save_errors_as_warnings() {
    let server = MockServer::start(|path| {
        match path {
        "/api/v1/jobs?result=failed,softfailed&limit=100&offset=0" => (
            200,
            b"{\"jobs\":[{\"id\":11,\"result\":\"failed\"},{\"id\":12,\"result\":\"failed\"}]}"
                .to_vec(),
            "application/json",
        ),
        "/api/v1/jobs/11/comments" | "/api/v1/jobs/12/comments" => (
            200,
            serde_json::json!([{"id": 1, "userName": "geekotest", "text": "**LLM Investigation summary:** Test issue"}])
                .to_string()
                .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/11/details" => (
            200,
            serde_json::json!({"job": {
                "id": 11, "name": "j", "result": "failed", "settings": {"BUILD": "1", "DISTRI": "opensuse"},
                "logs": [],
                "testresults": [
                    {"name": "m", "result": "failed", "details": [
                        {"result": "fail", "screenshot": "shot.png"}
                    ]}
                ]
            }})
            .to_string()
            .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/12/details" => (
            200,
            serde_json::json!({"job": {
                "id": 12, "name": "j", "result": "failed", "settings": {"BUILD": "1", "DISTRI": "opensuse"},
                "logs": [],
                "testresults": [
                    {"name": "m", "result": "failed", "details": [
                        {"result": "fail", "screenshot": "shot.png", "needle": "n1"}
                    ]}
                ]
            }})
            .to_string()
            .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/11/history?previous_limit=50&next_limit=0"
        | "/api/v1/jobs/12/history?previous_limit=50&next_limit=0" => {
            (200, b"{\"jobs\":[]}".to_vec(), "application/json")
        }
        "/tests/11/images/shot.png" | "/tests/12/images/shot.png" => {
            (200, vec![1, 2, 3], "image/png")
        }
        "/needles/opensuse/n1.png" => (200, vec![4, 5], "image/png"),
        other => panic!("unexpected {other}"),
    }
    });
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("11")).unwrap();
    fs::create_dir_all(dir.path().join("12")).unwrap();
    fs::write(dir.path().join("11/screenshots"), "block").unwrap();
    fs::write(dir.path().join("12/needles"), "block").unwrap();
    let summary = fetch_snapshots(
        &client,
        dir.path(),
        &FetchOptions {
            limit: 2,
            group_id: None,
            batch_size: 100,
        },
    )
    .unwrap();
    assert_eq!(summary.fetched, 2);
    assert_eq!(summary.warnings.len(), 2);
    assert!(summary.warnings[0].contains("could not save screenshot"));
    assert!(summary.warnings[1].contains("could not save needle"));
    let first = load_snapshot(&dir.path().join("11/snapshot.json")).unwrap();
    assert!(first.screenshots.is_empty());
    let second = load_snapshot(&dir.path().join("12/snapshot.json")).unwrap();
    assert_eq!(second.screenshots.len(), 1);
    assert!(second.needle_images.is_empty());
}

#[test]
fn strips_ansi_escape_sequences() {
    assert_eq!(strip_ansi("\u{1b}[33mred\u{1b}[0m plain"), "red plain");
    assert_eq!(strip_ansi("a\u{1b}]0;title\u{7}b"), "ab");
    assert_eq!(strip_ansi("a\u{1b}]0;title\u{1b}\\b"), "ab");
    assert_eq!(strip_ansi("a\u{1b}Xb"), "ab");
    assert_eq!(strip_ansi("a\u{1b}"), "a");
}

#[test]
fn extracts_failure_excerpts_for_each_marker_and_module() {
    let log = "context before\n[step:jeos,diskusage,1] setup\n\x1b[33m::: Test died: needle mismatch\x1b[0m\nstack trace\nafter\n";
    let excerpt = failure_excerpt(log, "diskusage").unwrap();
    assert!(excerpt.contains("Test died: needle mismatch"));
    assert!(excerpt.contains("setup"));
    assert!(excerpt.contains("after"));
    assert!(!excerpt.contains('\u{1b}'));
    assert_eq!(failure_excerpt(log, "other"), None);
    assert!(failure_excerpt_any(log).unwrap().contains("Test died"));

    for marker in [
        "[step:t,mod,1] # Result: fail",
        "[step:t,mod,1] called basetest::run_post_fail",
        "[step:t,mod,1] post_fail_hook",
        "[step:t,mod,1] >>> testapi::_check_backend_response: match=foo timed out after 60",
        "Test died: tests/t/mod.pm line 1",
        "Test died: mod::run",
        "Test died: x,mod,y",
    ] {
        assert!(
            failure_excerpt(marker, "mod").is_some(),
            "marker not detected: {marker}"
        );
    }
    assert_eq!(failure_excerpt("plain log", "mod"), None);
    assert_eq!(failure_excerpt("[step:t,,1] Test died", "mod"), None);
    let long = format!(
        "{}\n[step:t,mod,1] Test died\n{}\n{}",
        "a".repeat(400),
        "b".repeat(400),
        "c".repeat(400)
    );
    let excerpt = failure_excerpt(&long, "mod").unwrap();
    assert!(excerpt.lines().all(|line| line.chars().count() <= 300));
    assert!(excerpt.chars().count() <= 8000);
}

#[test]
fn tail_excerpt_starts_at_original_line_and_skips_trimmed_lines() {
    let many: String = (0..50).map(|index| format!("line {index}\n")).collect();
    let excerpt = tail_excerpt(&many);
    assert!(excerpt.starts_with("line 10"));
    let long: String = (0..50)
        .map(|index| format!("line {index:02} {}\n", "x".repeat(200)))
        .collect();
    let excerpt = tail_excerpt(&long);
    assert!(excerpt.chars().count() <= 8000);
    assert!(excerpt.contains("line "));
    let very_long: String = (0..50)
        .map(|index| format!("line {index:02} {}\n", "x".repeat(400)))
        .collect();
    let trimmed = tail_excerpt(&very_long);
    assert_eq!(trimmed.chars().count(), 8000);
    assert!(trimmed.lines().count() < 40);
}

#[test]
fn snapshots_fetch_failure_excerpts_and_strip_step_text_ansi() {
    let server = MockServer::start(|path| {
        match path {
        "/api/v1/jobs?result=failed,softfailed&limit=100&offset=0" => (
            200,
            b"{\"jobs\":[{\"id\":8,\"result\":\"failed\"}]}".to_vec(),
            "application/json",
        ),
        "/api/v1/jobs/8/comments" => (
            200,
            serde_json::json!([{"id": 1, "userName": "geekotest", "text": "**LLM Investigation summary:** Test issue"}])
                .to_string()
                .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/8/details" => (
            200,
            serde_json::json!({"job": {
                "id": 8, "name": "j", "result": "failed", "settings": {"BUILD": "1"},
                "logs": ["autoinst-log.txt", "serial0.txt"],
                "testresults": [
                    {"name": "m", "result": "failed", "details": [
                        {"result": "fail", "text_data": "\u{1b}[31mbad\u{1b}[0m", "screenshot": "s.png"}
                    ]},
                    {"name": "other", "result": "failed", "details": []}
                ]
            }})
            .to_string()
            .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/8/history?previous_limit=50&next_limit=0" => {
            (200, b"{\"jobs\":[]}".to_vec(), "application/json")
        }
        "/tests/8/images/s.png" => (200, vec![1], "image/png"),
        "/tests/8/file/autoinst-log.txt" => (
            200,
            b"[step:t,m,1] setup\n\x1b[33m::: Test died: needle mismatch\x1b[0m\nafter\ntail-only\n"
                .to_vec(),
            "text/plain",
        ),
        "/tests/8/file/serial0.txt" => (
            200,
            b"serial setup\n\x1b[31m# Result: fail\x1b[0m\nserial after\n".to_vec(),
            "text/plain",
        ),
        other => panic!("unexpected {other}"),
    }
    });
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let summary = fetch_snapshots(&client, dir.path(), &FetchOptions::with_limit(1)).unwrap();
    assert_eq!(summary.fetched, 1);
    let snapshot = load_snapshot(&dir.path().join("8/snapshot.json")).unwrap();
    let first = &snapshot.failing_modules[0];
    let excerpt = first.autoinst_log_excerpt.as_deref().unwrap();
    assert!(excerpt.contains("Test died: needle mismatch"));
    assert!(excerpt.contains("setup"));
    assert!(excerpt.contains("after"));
    assert!(!excerpt.contains('\u{1b}'));
    assert_eq!(first.autoinst_log_file.as_deref(), Some("autoinst-log.txt"));
    assert_eq!(first.autoinst_log_start_line, Some(1));
    assert_eq!(first.details[0].text_data.as_deref(), Some("bad"));
    let fallback = snapshot.failing_modules[1]
        .autoinst_log_excerpt
        .as_deref()
        .unwrap();
    assert!(fallback.contains("tail-only"));
    let serial = snapshot.serial_log_excerpt.as_deref().unwrap();
    assert!(serial.contains("# Result: fail"));
    assert!(serial.contains("serial after"));
    assert!(!serial.contains('\u{1b}'));
    assert_eq!(snapshot.serial_log_file.as_deref(), Some("serial0.txt"));
    assert_eq!(snapshot.serial_log_start_line, Some(1));
}

#[test]
fn stores_passed_module_timeline_full_log_and_unique_images() {
    let log = "\x1b[33m[step:t,p0,1] early\x1b[0m\n\
[step:t,p2,1] two\n[step:t,p3,1] three\n[step:t,p4,1] four\n\
[step:t,p5,1] five\n[step:t,p6,1] six\n[step:t,fail_mod,1] setup\n\
[step:t,fail_mod,2] failed\n::: Test died: boom\n";
    let server = MockServer::start(move |path| {
        match path {
        "/api/v1/jobs?result=failed,softfailed&limit=100&offset=0" => (
            200,
            b"{\"jobs\":[{\"id\":100,\"result\":\"failed\"}]}".to_vec(),
            "application/json",
        ),
        "/api/v1/jobs/100/comments" => (
            200,
            serde_json::json!([{"id": 1, "userName": "geekotest", "text": "**LLM Investigation summary:** Test issue"}])
                .to_string()
                .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/100/details" => (
            200,
            serde_json::json!({"job": {
                "id": 100, "name": "j", "result": "failed",
                "settings": {"BUILD": "1", "DISTRI": "opensuse"},
                "logs": ["autoinst-log.txt"],
                "testresults": [
                    {"name": "p0", "result": "passed", "details": [
                        {"num": 1, "result": "ok", "screenshot": "early.png"}
                    ]},
                    {"name": "p1", "result": "passed", "details": []},
                    {"name": "p2", "result": "passed", "details": [
                        {"num": 1, "result": "ok", "text": "two output"}
                    ]},
                    {"name": "p3", "result": "passed", "details": []},
                    {"name": "p4", "result": "passed", "details": []},
                    {"name": "p5", "result": "passed", "details": [
                        {"num": 1, "result": "ok", "screenshot": "other.png"}
                    ]},
                    {"name": "p6", "result": "passed", "details": [
                        {"num": 1, "result": "ok", "screenshot": "dup.png",
                         "needle": "sharedneedle", "display_title": "sixth",
                         "area": [{"type": "match", "x": 1, "y": 2, "w": 3, "h": 4}],
                         "tags": ["boot"], "text": "six output"}
                    ]},
                    {"name": "fail_mod", "result": "failed", "details": [
                        {"num": 1, "result": "ok", "screenshot": "dup.png",
                         "needle": "sharedneedle", "display_title": "setup"},
                        {"num": 2, "result": "fail", "text_data": "\u{1b}[31mboom\u{1b}[0m"}
                    ]}
                ]
            }})
            .to_string()
            .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/100/history?previous_limit=50&next_limit=0" => {
            (200, b"{\"jobs\":[]}".to_vec(), "application/json")
        }
        "/tests/100/images/early.png" => (200, vec![0], "image/png"),
        "/tests/100/images/other.png" => (200, vec![1], "image/png"),
        "/tests/100/images/dup.png" => (200, vec![2], "image/png"),
        "/needles/opensuse/sharedneedle.png" => (200, vec![3], "image/png"),
        "/tests/100/file/autoinst-log.txt" => (200, log.as_bytes().to_vec(), "text/plain"),
        other => panic!("unexpected {other}"),
    }
    });
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let summary = fetch_snapshots(&client, dir.path(), &FetchOptions::with_limit(1)).unwrap();
    assert_eq!(summary.fetched, 1);
    let snapshot = load_snapshot(&dir.path().join("100/snapshot.json")).unwrap();
    let names: Vec<&str> = snapshot
        .timeline
        .iter()
        .map(|module| module.name.as_str())
        .collect();
    assert_eq!(
        names,
        vec!["p0", "p1", "p2", "p3", "p4", "p5", "p6", "fail_mod"]
    );
    let p6 = &snapshot.timeline[6];
    let step = &p6.steps[0];
    assert_eq!(step.result.as_deref(), Some("ok"));
    assert_eq!(step.display_title.as_deref(), Some("sixth"));
    assert_eq!(step.text.as_deref(), Some("six output"));
    assert_eq!(step.tags, vec!["boot"]);
    assert_eq!(step.screenshot_file.as_deref(), Some("screenshots/dup.png"));
    assert_eq!(
        step.needle_image_file.as_deref(),
        Some("needles/sharedneedle.png")
    );
    assert_eq!(step.area.len(), 1);
    let failing = snapshot
        .timeline
        .iter()
        .find(|module| module.name == "fail_mod")
        .unwrap();
    assert_eq!(failing.log_start_line, Some(7));
    assert_eq!(failing.log_end_line, Some(8));
    assert_eq!(
        failing.steps[0].screenshot_file.as_deref(),
        Some("screenshots/dup.png")
    );
    assert_eq!(
        snapshot.failing_modules[0].details[0]
            .screenshot_file
            .as_deref(),
        Some("screenshots/dup.png")
    );
    assert_eq!(
        snapshot.failing_modules[0].details[1].text_data.as_deref(),
        Some("boom")
    );
    assert_eq!(
        snapshot.screenshots,
        vec![
            "screenshots/early.png",
            "screenshots/other.png",
            "screenshots/dup.png"
        ]
    );
    assert_eq!(snapshot.needle_images, vec!["needles/sharedneedle.png"]);
    assert_eq!(
        snapshot.autoinst_log_path.as_deref(),
        Some("autoinst-log.txt")
    );
    let stored_log = fs::read_to_string(dir.path().join("100/autoinst-log.txt")).unwrap();
    assert_eq!(
        stored_log,
        log.replace("\x1b[33m", "")
            .replace("\x1b[0m", "")
            .replace("\x1b[31m", "")
    );
    assert!(!stored_log.contains('\u{1b}'));
    let requests = server.requests.lock().unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|path| path.as_str() == "/tests/100/images/dup.png")
            .count(),
        1
    );
    assert_eq!(
        requests
            .iter()
            .filter(|path| path.as_str() == "/needles/opensuse/sharedneedle.png")
            .count(),
        1
    );
    assert_eq!(
        requests
            .iter()
            .filter(|path| path.as_str() == "/tests/100/images/early.png")
            .count(),
        1
    );
}

#[test]
fn refresh_enriches_existing_snapshot_without_touching_other_files() {
    let server = MockServer::start(|path| {
        match path {
        "/api/v1/jobs?result=failed,softfailed&limit=100&offset=0" => (
            200,
            b"{\"jobs\":[{\"id\":10,\"result\":\"failed\"}]}".to_vec(),
            "application/json",
        ),
        "/api/v1/jobs/10/comments" => (
            200,
            serde_json::json!([{"id": 1, "userName": "geekotest", "text": "**LLM Investigation summary:** Test issue"}])
                .to_string()
                .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/10/details" => (
            200,
            serde_json::json!({"job": {
                "id": 10, "name": "j", "result": "failed",
                "settings": {"BUILD": "1", "DISTRI": "opensuse"},
                "logs": ["autoinst-log.txt"],
                "testresults": [
                    {"name": "mod", "result": "failed", "details": [
                        {"num": 1, "result": "fail", "screenshot": "shot.png",
                         "needles": [{"name": "reuse-needle"}], "text_data": "boom"}
                    ]}
                ]
            }})
            .to_string()
            .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/10/history?previous_limit=50&next_limit=0" => {
            (200, b"{\"jobs\":[]}".to_vec(), "application/json")
        }
        "/tests/10/images/shot.png" => (200, vec![1], "image/png"),
        "/needles/opensuse/reuse-needle.png" => (200, vec![2], "image/png"),
        "/tests/10/file/autoinst-log.txt" => {
            (200, b"[step:t,mod,1] failed\n::: Test died\n".to_vec(), "text/plain")
        }
        other => panic!("unexpected {other}"),
    }
    });
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    fetch_snapshots(&client, dir.path(), &FetchOptions::with_limit(1)).unwrap();
    let snapshot_path = dir.path().join("10/snapshot.json");
    let mut snapshot = load_snapshot(&snapshot_path).unwrap();
    snapshot.timeline.clear();
    snapshot.autoinst_log_path = None;
    snapshot.failing_modules[0]
        .details
        .push(ocr_core::StepDetail {
            screenshot: Some("absent.png".to_string()),
            screenshot_file: Some("screenshots/absent.png".to_string()),
            needle: Some("absent".to_string()),
            needle_image_file: Some("needles/absent.png".to_string()),
            ..Default::default()
        });
    fs::write(&snapshot_path, serde_json::to_string(&snapshot).unwrap()).unwrap();
    fs::remove_file(dir.path().join("10/autoinst-log.txt")).unwrap();
    let judgments = dir.path().join("judgments.jsonl");
    fs::write(&judgments, "{\"keep\":true}\n").unwrap();
    let sentinel = dir.path().join("10/keep.txt");
    fs::write(&sentinel, "keep me").unwrap();
    let old_image = dir.path().join("10/screenshots/old.png");
    fs::write(&old_image, vec![9]).unwrap();
    let stale_dir = dir.path().join("other");
    fs::create_dir_all(&stale_dir).unwrap();
    let summary = refresh_snapshots(&client, dir.path(), Some(10)).unwrap();
    assert_eq!(summary.fetched, 1);
    assert_eq!(summary.scanned, 1);
    let refreshed = load_snapshot(&snapshot_path).unwrap();
    assert_eq!(refreshed.timeline.len(), 1);
    assert_eq!(refreshed.timeline[0].name, "mod");
    assert_eq!(
        refreshed.autoinst_log_path.as_deref(),
        Some("autoinst-log.txt")
    );
    assert!(dir.path().join("10/autoinst-log.txt").is_file());
    assert_eq!(fs::read_to_string(&judgments).unwrap(), "{\"keep\":true}\n");
    assert_eq!(fs::read_to_string(&sentinel).unwrap(), "keep me");
    assert!(old_image.is_file());
    assert!(stale_dir.is_dir());
    let all = refresh_snapshots(&client, dir.path(), None).unwrap();
    assert_eq!(all.fetched, 1);
    assert_eq!(all.scanned, 1);
    assert_eq!(
        server
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|path| path.as_str() == "/tests/10/images/shot.png")
            .count(),
        1
    );
    assert_eq!(
        server
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|path| path.as_str() == "/needles/opensuse/reuse-needle.png")
            .count(),
        1
    );
    assert!(dir.path().join("10/needles/reuse-needle.png").is_file());
}

#[test]
fn handles_job_without_failing_modules() {
    let server = MockServer::start(|path| {
        match path {
        "/api/v1/jobs?result=failed,softfailed&limit=100&offset=0" => (
            200,
            b"{\"jobs\":[{\"id\":20,\"result\":\"failed\"}]}".to_vec(),
            "application/json",
        ),
        "/api/v1/jobs/20/comments" => (
            200,
            serde_json::json!([{"id": 1, "userName": "geekotest", "text": "**LLM Investigation summary:** Test issue"}])
                .to_string()
                .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/20/details" => (
            200,
            serde_json::json!({"job": {
                "id": 20, "name": "j", "result": "failed",
                "settings": {"BUILD": "1"},
                "logs": [],
                "testresults": [
                    {"name": "passed", "result": "passed", "details": []}
                ]
            }})
            .to_string()
            .into_bytes(),
            "application/json",
        ),
        "/api/v1/jobs/20/history?previous_limit=50&next_limit=0" => {
            (200, b"{\"jobs\":[]}".to_vec(), "application/json")
        }
        other => panic!("unexpected {other}"),
    }
    });
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let summary = fetch_snapshots(&client, dir.path(), &FetchOptions::with_limit(1)).unwrap();
    assert_eq!(summary.fetched, 1);
    let snapshot = load_snapshot(&dir.path().join("20/snapshot.json")).unwrap();
    assert!(snapshot.timeline.is_empty());
    assert!(snapshot.failing_modules.is_empty());
    assert_eq!(snapshot.autoinst_log_path, None);
}

fn old_snapshot(job_id: u64) -> Snapshot {
    Snapshot {
        job_id,
        name: "old".to_string(),
        test: None,
        result: "failed".to_string(),
        group: None,
        group_id: None,
        settings: BTreeMap::new(),
        fetched_at: "old".to_string(),
        novelty: Novelty::New,
        llm_comment: ocr_core::LlmComment {
            raw: "**LLM Investigation summary:** old".to_string(),
            summary: "old".to_string(),
            classification: None,
            product_defect: None,
            evidence: None,
            severity: None,
            novelty: None,
            action: None,
            bisect: None,
            restart: None,
        },
        failing_modules: vec![],
        screenshots: vec![],
        needle_images: vec![],
        serial_log_excerpt: None,
        serial_log_file: None,
        serial_log_start_line: None,
        autoinst_log_path: None,
        timeline: vec![],
    }
}

fn write_old_snapshot(dir: &std::path::Path, job_id: u64) {
    fs::create_dir_all(dir.join(job_id.to_string())).unwrap();
    fs::write(
        dir.join(job_id.to_string()).join("snapshot.json"),
        serde_json::to_string(&old_snapshot(job_id)).unwrap(),
    )
    .unwrap();
}

fn refresh_server(
    job_id: u64,
    comments_status: u16,
    comments_body: Vec<u8>,
    details_status: u16,
) -> MockServer {
    MockServer::start(move |path| {
        let comments = format!("/api/v1/jobs/{job_id}/comments");
        let details = format!("/api/v1/jobs/{job_id}/details");
        let history = format!("/api/v1/jobs/{job_id}/history?previous_limit=50&next_limit=0");
        let image = format!("/tests/{job_id}/images/shot.png");
        let log = format!("/tests/{job_id}/file/autoinst-log.txt");
        if path == comments {
            (comments_status, comments_body.clone(), "application/json")
        } else if path == details {
            if details_status == 200 {
                (
                    200,
                    serde_json::json!({"job": {
                        "id": job_id, "name": "j", "result": "failed",
                        "settings": {"BUILD": "1", "DISTRI": "opensuse"},
                        "logs": ["autoinst-log.txt"],
                        "testresults": [
                            {"name": "mod", "result": "failed", "details": [
                                {"num": 1, "result": "fail", "screenshot": "shot.png"}
                            ]}
                        ]
                    }})
                    .to_string()
                    .into_bytes(),
                    "application/json",
                )
            } else {
                (details_status, b"err".to_vec(), "text/plain")
            }
        } else if path == history {
            (200, b"{\"jobs\":[]}".to_vec(), "application/json")
        } else if path == image {
            (200, vec![1], "image/png")
        } else if path == log {
            (
                200,
                b"[step:t,mod,1] failed\n::: Test died\n".to_vec(),
                "text/plain",
            )
        } else {
            panic!("unexpected {path}")
        }
    })
}

#[test]
fn refresh_reports_missing_comments_errors_and_missing_data_dir() {
    let dir = tempfile::tempdir().unwrap();
    let server = refresh_server(30, 200, b"[]".to_vec(), 200);
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let summary = refresh_snapshots(&client, dir.path(), Some(30)).unwrap();
    assert_eq!(summary.fetched, 0);
    assert_eq!(summary.warnings.len(), 1);
    assert!(summary.warnings[0].contains("no LLM investigation comment"));

    let server = refresh_server(31, 500, b"err".to_vec(), 200);
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let summary = refresh_snapshots(&client, dir.path(), Some(31)).unwrap();
    assert_eq!(summary.fetched, 0);
    assert!(summary.warnings[0].contains("could not refresh job 31"));

    let server = refresh_server(32, 200, b"[]".to_vec(), 500);
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let summary = refresh_snapshots(&client, dir.path(), Some(32)).unwrap();
    assert_eq!(summary.fetched, 0);
    assert!(summary.warnings[0].contains("could not refresh job 32"));

    let missing = dir.path().join("missing");
    let summary = refresh_snapshots(&client, &missing, None).unwrap();
    assert_eq!(summary.fetched, 0);
    assert_eq!(summary.scanned, 0);
}

#[test]
fn refresh_uses_existing_comment_when_endpoint_empty_or_failing() {
    let dir = tempfile::tempdir().unwrap();
    write_old_snapshot(dir.path(), 40);
    let server = refresh_server(40, 200, b"[]".to_vec(), 200);
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let summary = refresh_snapshots(&client, dir.path(), Some(40)).unwrap();
    assert_eq!(summary.fetched, 1);
    assert!(summary.warnings.is_empty());
    let refreshed = load_snapshot(&dir.path().join("40/snapshot.json")).unwrap();
    assert_eq!(refreshed.timeline.len(), 1);

    write_old_snapshot(dir.path(), 41);
    let server = refresh_server(41, 500, b"err".to_vec(), 200);
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let summary = refresh_snapshots(&client, dir.path(), Some(41)).unwrap();
    assert_eq!(summary.fetched, 1);
    assert_eq!(summary.warnings.len(), 1);
    assert!(summary.warnings[0].contains("kept existing comment"));
}
