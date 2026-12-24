use ocr_core::client::*;
use ocr_core::error::Error;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
struct RecordedRequest {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: String,
}

struct MockServer {
    url: String,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
}

impl MockServer {
    fn start(
        handler: impl Fn(&RecordedRequest) -> (u16, Vec<u8>, &'static str) + Send + Sync + 'static,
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
                let header_end = loop {
                    let count = stream.read(&mut chunk).unwrap();
                    if count == 0 {
                        break buffer.len();
                    }
                    buffer.extend_from_slice(&chunk[..count]);
                    if let Some(position) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                        break position + 4;
                    }
                };
                let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
                let mut lines = head.lines();
                let request_line = lines.next().unwrap_or("");
                let mut parts = request_line.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let path = parts.next().unwrap_or("").to_string();
                let mut headers = BTreeMap::new();
                for line in lines {
                    if let Some((name, value)) = line.split_once(':') {
                        headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
                    }
                }
                let content_length = headers
                    .get("content-length")
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(0);
                while buffer.len() < header_end + content_length {
                    let count = stream.read(&mut chunk).unwrap();
                    if count == 0 {
                        break;
                    }
                    buffer.extend_from_slice(&chunk[..count]);
                }
                let body =
                    String::from_utf8_lossy(&buffer[header_end..header_end + content_length])
                        .to_string();
                let request = RecordedRequest {
                    method,
                    path,
                    headers,
                    body,
                };
                recorded.lock().unwrap().push(request.clone());
                let (status, body, content_type) = handler(&request);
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

fn json_response(value: serde_json::Value) -> (u16, Vec<u8>, &'static str) {
    (200, serde_json::to_vec(&value).unwrap(), "application/json")
}

#[test]
fn parses_client_conf_for_the_requested_section_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("client.conf");
    fs::write(
        &path,
        "# comment\n; other\n[other]\nkey = nope\nsecret = nope\n[o3]\ngarbage\nkey = first\nkey = real\nsecret = s3cr3t\nunknown = x\n",
    )
    .unwrap();
    let credentials = ApiCredentials::from_client_conf(&path, "o3").unwrap();
    let _ = credentials;
    assert!(matches!(
        ApiCredentials::from_client_conf(&path, "missing"),
        Err(Error::MissingCredentials { .. })
    ));
    fs::write(&path, "[o3]\nkey = only\n").unwrap();
    assert!(matches!(
        ApiCredentials::from_client_conf(&path, "o3"),
        Err(Error::MissingCredentials { .. })
    ));
    fs::write(&path, "[o3]\nkey = \nsecret = s\n").unwrap();
    assert!(matches!(
        ApiCredentials::from_client_conf(&path, "o3"),
        Err(Error::MissingCredentials { .. })
    ));
    assert!(matches!(
        ApiCredentials::from_client_conf(&dir.path().join("absent.conf"), "o3"),
        Err(Error::MissingCredentials { .. })
    ));
    assert!(matches!(
        ApiCredentials::from_client_conf(dir.path(), "o3"),
        Err(Error::Io(_))
    ));
    assert!(matches!(
        ApiCredentials::from_default_config("no-such-host.invalid"),
        Err(Error::MissingCredentials { .. })
    ));
}

#[test]
fn signs_like_openqa_user_agent() {
    let signature = request_signature("secret", "/api/v1/jobs/1/comments", 1_700_000_000).unwrap();
    assert_eq!(signature, "d2cae1bc08e93161891f9300082a80770203ebd2");
    assert_eq!(
        request_signature("secret", "/a%20b", 1).unwrap(),
        request_signature("secret", "/a+b", 1).unwrap()
    );
    let long_secret = "x".repeat(65);
    assert_eq!(request_signature(&long_secret, "/x", 1).unwrap().len(), 40);
}

#[test]
fn builds_urls_and_rejects_empty_host() {
    assert!(matches!(
        OpenQaClient::with_rate_limit("   ", 0.0),
        Err(Error::InvalidInput(_))
    ));
    let bare = OpenQaClient::with_rate_limit("openqa.example.org/", 0.0).unwrap();
    assert_eq!(bare.host(), "openqa.example.org");
    let with_http = OpenQaClient::with_rate_limit("http://127.0.0.1:1234/path", 0.0).unwrap();
    assert_eq!(with_http.host(), "127.0.0.1:1234");
    let via_new = OpenQaClient::new("openqa.example.org").unwrap();
    assert_eq!(via_new.host(), "openqa.example.org");
}

#[test]
fn rate_limiter_waits_between_requests_and_handles_unlimited() {
    let server = MockServer::start(|_| json_response(serde_json::json!({"ok": true})));
    let limited = OpenQaClient::with_rate_limit(&server.url, 20.0).unwrap();
    limited.get_json("/one").unwrap();
    let start = Instant::now();
    limited.get_json("/two").unwrap();
    assert!(start.elapsed() >= Duration::from_millis(30));
    let unlimited = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    unlimited.get_json("/one").unwrap();
    unlimited.get_json("/two").unwrap();
}

#[test]
fn reads_json_and_surfaces_http_and_json_errors() {
    let server = MockServer::start(|request| match request.path.as_str() {
        "/ok" => json_response(serde_json::json!({"a": 1})),
        "/bad-json" => (200, b"not json".to_vec(), "application/json"),
        "/fail" => (500, b"broken".to_vec(), "text/plain"),
        _ => (404, b"missing".to_vec(), "text/plain"),
    });
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    assert_eq!(client.get_json("/ok").unwrap()["a"], 1);
    assert!(matches!(client.get_json("/bad-json"), Err(Error::Json(_))));
    assert!(matches!(client.get_json("/fail"), Err(Error::Http(_))));
    assert!(matches!(client.get_bytes("/fail"), Err(Error::Http(_))));
    assert_eq!(client.get_bytes("/ok").unwrap(), br#"{"a":1}"#);
}

#[test]
fn lists_jobs_with_and_without_group_and_parses_fields() {
    let server = MockServer::start(|request| match request.path.as_str() {
        "/api/v1/jobs?result=failed,softfailed&limit=10&offset=0&groupid=3" => json_response(
            serde_json::json!({"jobs": [{"id": 7, "name": "n", "result": "failed", "group": "g", "group_id": 3, "test": "t", "state": "done", "settings": {"BUILD": "1"}}]}),
        ),
        "/api/v1/jobs?result=failed,softfailed&limit=5&offset=2" => {
            json_response(serde_json::json!({"jobs": []}))
        }
        path => panic!("unexpected path {path}"),
    });
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let jobs = client.list_jobs(Some(3), 10, 0).unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].id, 7);
    assert_eq!(jobs[0].name.as_deref(), Some("n"));
    assert_eq!(jobs[0].settings.get("BUILD").map(String::as_str), Some("1"));
    assert!(client.list_jobs(None, 5, 2).unwrap().is_empty());
}

#[test]
fn fetches_comments_details_history_screenshots_logs_and_needles() {
    let server = MockServer::start(|request| match request.path.as_str() {
        "/api/v1/jobs/42/comments" => json_response(serde_json::json!([
            {"id": 1, "userName": "alice", "text": "hello", "created": "today"}
        ])),
        "/api/v1/jobs/42/details" => {
            json_response(serde_json::json!({"job": {"id": 42, "result": "failed"}}))
        }
        "/api/v1/jobs/43/details" => json_response(serde_json::json!({})),
        "/api/v1/jobs/42/history?previous_limit=50&next_limit=0" => json_response(
            serde_json::json!({"jobs": [{"id": 41, "result": "passed", "settings": {"BUILD": "old"}}]}),
        ),
        "/tests/42/images/failed%20screen.png" => (200, vec![1, 2, 3], "image/png"),
        "/tests/42/file/autoinst-log.txt" => (200, vec![b'o', b'k', 255], "text/plain"),
        "/needles/opensuse/needle-1.png" => (200, vec![9], "image/png"),
        "/needles/opensuse/missing.png" => (404, b"no".to_vec(), "text/plain"),
        "/needles/opensuse/broken.png" => (500, b"err".to_vec(), "text/plain"),
        path => panic!("unexpected path {path}"),
    });
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    let comments = client.fetch_comments(42).unwrap();
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].user_name, "alice");
    assert_eq!(client.fetch_job_details(42).unwrap()["id"], 42);
    assert!(matches!(
        client.fetch_job_details(43),
        Err(Error::InvalidInput(_))
    ));
    let history = client.fetch_job_history(42).unwrap();
    assert_eq!(history[0].id, 41);
    assert_eq!(
        client.fetch_screenshot(42, "failed screen.png").unwrap(),
        vec![1, 2, 3]
    );
    let log = client.fetch_log_file(42, "autoinst-log.txt").unwrap();
    assert!(log.starts_with("ok"));
    assert_eq!(
        client.fetch_needle_image("opensuse", "needle-1").unwrap(),
        Some(vec![9])
    );
    assert_eq!(
        client.fetch_needle_image("opensuse", "missing").unwrap(),
        None
    );
    assert!(matches!(
        client.fetch_needle_image("opensuse", "broken"),
        Err(Error::Http(_))
    ));
}

#[test]
fn signs_and_sends_comment_create_and_update() {
    let server = MockServer::start(|request| match request.method.as_str() {
        "POST" => json_response(serde_json::json!({"id": 77})),
        "PUT" => json_response(serde_json::json!({"id": 78})),
        _ => (500, b"bad".to_vec(), "text/plain"),
    });
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0)
        .unwrap()
        .with_credentials(ApiCredentials::new("mykey", "mysecret"));
    let created = client
        .upsert_comment(12, "**Control Room judgment** v1\nflag:verbatim", None)
        .unwrap();
    assert_eq!(
        created,
        PostedComment {
            id: 77,
            updated: false
        }
    );
    let updated = client.upsert_comment(12, "updated", Some(77)).unwrap();
    assert_eq!(
        updated,
        PostedComment {
            id: 78,
            updated: true
        }
    );
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].path, "/api/v1/jobs/12/comments");
    assert!(requests[0].body.contains("text="));
    assert!(requests[0].body.contains("Control+Room"));
    assert_eq!(
        requests[0].headers.get("x-api-key").map(String::as_str),
        Some("mykey")
    );
    assert_eq!(
        requests[0].headers.get("user-agent").map(String::as_str),
        Some("curl/8.5.0")
    );
    let timestamp: u64 = requests[0]
        .headers
        .get("x-api-microtime")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        requests[0].headers.get("x-api-hash").unwrap(),
        &request_signature("mysecret", &requests[0].path, timestamp).unwrap()
    );
    assert_eq!(requests[1].method, "PUT");
    assert_eq!(requests[1].path, "/api/v1/jobs/12/comments/77");
}

#[test]
fn reports_missing_credentials_distinctly_and_loads_from_conf() {
    let dir = tempfile::tempdir().unwrap();
    let conf = dir.path().join("client.conf");
    let server = MockServer::start(|_| json_response(serde_json::json!({"id": 5})));
    let host = server.url.trim_start_matches("http://").to_string();
    fs::write(&conf, format!("[{host}]\nkey = k\nsecret = s\n")).unwrap();
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0).unwrap();
    assert!(matches!(
        client.create_comment(1, "x"),
        Err(Error::MissingCredentials { .. })
    ));
    let authed = client.with_credentials_from_client_conf(&conf).unwrap();
    assert_eq!(authed.create_comment(1, "x").unwrap(), 5);
    let requests = server.requests.lock().unwrap();
    assert_eq!(
        requests[0].headers.get("x-api-key").map(String::as_str),
        Some("k")
    );
    let timestamp: u64 = requests[0]
        .headers
        .get("x-api-microtime")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        requests[0].headers.get("x-api-hash").unwrap(),
        &request_signature("s", &requests[0].path, timestamp).unwrap()
    );
    assert!(matches!(
        OpenQaClient::with_rate_limit(&server.url, 0.0)
            .unwrap()
            .with_credentials_from_client_conf(&dir.path().join("missing.conf")),
        Err(Error::MissingCredentials { .. })
    ));
}

#[test]
fn rejects_comment_response_without_id() {
    let server = MockServer::start(|_| json_response(serde_json::json!({})));
    let client = OpenQaClient::with_rate_limit(&server.url, 0.0)
        .unwrap()
        .with_credentials(ApiCredentials::new("k", "s"));
    assert!(matches!(
        client.create_comment(1, "x"),
        Err(Error::InvalidInput(_))
    ));
    let failing = MockServer::start(|_| (403, b"forbidden".to_vec(), "text/plain"));
    let failing_client = OpenQaClient::with_rate_limit(&failing.url, 0.0)
        .unwrap()
        .with_credentials(ApiCredentials::new("k", "s"));
    assert!(matches!(
        failing_client.update_comment(1, 2, "x"),
        Err(Error::Http(_))
    ));
}
