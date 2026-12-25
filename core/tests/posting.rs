use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use ocr_core::judgment::{CauseRating, EvidenceMark, GateRating, ReasonRating};
use ocr_core::posting::*;
use ocr_core::taxonomy::{Cause, DEFINITIONS_VERSION, Evidence, Severity};
use ocr_core::{ApiCredentials, Error, Judgment};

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
                let mut lines = head.lines();
                let request_line = lines.next().unwrap_or("");
                let mut parts = request_line.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let path = parts.next().unwrap_or("").to_string();
                let headers: BTreeMap<String, String> = lines
                    .filter_map(|line| line.split_once(':'))
                    .map(|(name, value)| {
                        (name.trim().to_ascii_lowercase(), value.trim().to_string())
                    })
                    .collect();
                let content_length = headers
                    .get("content-length")
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(0);
                let mut body = buffer[header_end + 4..].to_vec();
                while body.len() < content_length {
                    let read = stream.read(&mut chunk).unwrap_or(0);
                    if read == 0 {
                        break;
                    }
                    body.extend_from_slice(&chunk[..read]);
                }
                let request = RecordedRequest {
                    method,
                    path,
                    headers,
                    body: String::from_utf8_lossy(&body).into_owned(),
                };
                recorded.lock().unwrap().push(request.clone());
                let (status, payload, content_type) = handler(&request);
                let head = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&payload);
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

fn script_guard() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&path, permissions).unwrap();
    path
}

fn tools_with_fake(dir: &Path, body: &str, name: &str) -> PostingTools {
    let fake = script(dir, name, body);
    PostingTools {
        openqa_cli: Some(fake.clone()),
        curl: fake,
    }
}

fn options(url: &str, transport: PostTransport, tools: PostingTools) -> PostOptions {
    let mut options = PostOptions::for_host(url).unwrap();
    options.transport = Some(transport);
    options.tools = tools;
    options.credentials = Some(ApiCredentials::new("mykey", "mysecret"));
    options.min_interval = Duration::ZERO;
    options
}

fn judgment(job_id: u64, player: &str, cause: Cause, note: Option<&str>) -> Judgment {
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
        note: note.map(str::to_string),
    }
}

#[test]
fn transports_parse_display_and_resolve() {
    for (text, expected) in [
        ("builtin", PostTransport::Builtin),
        ("openqa-cli", PostTransport::OpenQaCli),
        ("curl", PostTransport::Curl),
        (" CURL ", PostTransport::Curl),
    ] {
        assert_eq!(PostTransport::parse(text), Some(expected));
        assert_eq!(text.trim().parse::<PostTransport>().unwrap(), expected);
        assert_eq!(expected.as_str(), expected.to_string());
    }
    assert_eq!(PostTransport::parse("bogus"), None);
    assert!(
        "bogus"
            .parse::<PostTransport>()
            .unwrap_err()
            .contains("transport must")
    );

    let with_cli = PostingTools {
        openqa_cli: Some(PathBuf::from("/bin/true")),
        curl: PathBuf::from("/bin/true"),
    };
    let without_cli = PostingTools {
        openqa_cli: None,
        curl: PathBuf::from("/bin/true"),
    };
    assert_eq!(resolve_transport(None, &with_cli), PostTransport::OpenQaCli);
    assert_eq!(
        resolve_transport(None, &without_cli),
        PostTransport::Builtin
    );
    assert_eq!(
        resolve_transport(Some(PostTransport::Curl), &with_cli),
        PostTransport::Curl
    );
    let detected = PostingTools::detect();
    assert!(!detected.curl.as_os_str().is_empty());
}

#[test]
fn finds_programs_on_path_and_config_paths() {
    let dir = tempfile::tempdir().unwrap();
    let program = script(dir.path(), "openqa-cli", "exit 0");
    let path = std::env::join_paths([dir.path()]).unwrap();
    assert_eq!(find_in_path("openqa-cli", &path), Some(program));
    assert_eq!(find_in_path("missing", &path), None);
    assert_eq!(find_on_path("also-missing"), None);
    assert_eq!(
        default_client_conf_path_from(Some(Path::new("/custom")), Some(Path::new("/home/u"))),
        PathBuf::from("/custom/client.conf")
    );
    assert_eq!(
        default_client_conf_path_from(Some(Path::new("")), Some(Path::new("/home/u"))),
        PathBuf::from("/home/u/.config/openqa/client.conf")
    );
    assert_eq!(
        default_client_conf_path_from(None, None),
        PathBuf::from(".config/openqa/client.conf")
    );
    assert!(!default_client_conf_path().as_os_str().is_empty());
    assert_eq!(
        default_client_conf_path_from(Some(Path::new("/x")), Some(Path::new("/y"))),
        PathBuf::from("/x/client.conf")
    );
    assert!(env_credentials_from(Some("k"), Some("s")).is_some());
    assert!(env_credentials_from(Some(""), Some("s")).is_none());
    assert!(env_credentials_from(Some("k"), Some("")).is_none());
    assert!(env_credentials_from(None, Some("s")).is_none());
    assert!(env_credentials_from(Some("k"), None).is_none());
    let _ = env_credentials();
}

#[test]
fn credential_sources_and_resolution_cover_all_paths() {
    let dir = tempfile::tempdir().unwrap();
    let conf = dir.path().join("client.conf");
    fs::write(&conf, "[o3]\nkey = k\nsecret = s\n").unwrap();
    assert_eq!(
        credential_source_from("o3", Some(ApiCredentials::new("k", "s")), &conf),
        CredentialSource::Environment
    );
    assert_eq!(
        credential_source_from("o3", None, &conf),
        CredentialSource::ClientConf(conf.clone())
    );
    assert_eq!(
        credential_source_from("other", None, &conf),
        CredentialSource::Missing
    );
    assert!(
        CredentialSource::Environment
            .describe()
            .contains("OPENQA_API_KEY")
    );
    assert!(
        CredentialSource::ClientConf(conf.clone())
            .describe()
            .contains("client.conf")
    );
    assert!(CredentialSource::Missing.describe().contains("clipboard"));
    assert_eq!(
        credential_source_for_host("https://o3/", &conf),
        credential_source("o3", &conf)
    );
    assert_eq!(
        credential_source_for_host("   ", &conf),
        CredentialSource::Missing
    );
    assert_eq!(
        resolve_credentials_from(
            "o3",
            Some(ApiCredentials::new("a", "b")),
            &dir.path().join("absent")
        )
        .unwrap()
        .signed_headers("/x", 1)
        .unwrap()[0]
            .1,
        "a"
    );
    assert!(resolve_credentials_from("o3", None, &conf).is_ok());
    assert!(matches!(
        resolve_credentials_from("missing", None, &conf),
        Err(Error::MissingCredentials { .. })
    ));
}

#[test]
fn builtin_poster_creates_and_updates_with_signing() {
    let server = MockServer::start(|request| match request.method.as_str() {
        "POST" => json_response(serde_json::json!({"id": 77})),
        "PUT" => json_response(serde_json::json!({"id": 78})),
        _ => (500, b"bad".to_vec(), "text/plain"),
    });
    let options = options(
        &server.url,
        PostTransport::Builtin,
        PostingTools {
            openqa_cli: None,
            curl: PathBuf::from("curl"),
        },
    );
    let poster = Poster::new(options);
    assert_eq!(poster.options().base_url, server.url);
    let created = poster
        .post_text(12, "**Control Room judgment** v1\nflag:verbatim", None)
        .unwrap();
    assert_eq!(
        created,
        ocr_core::PostedComment {
            id: 77,
            updated: false
        }
    );
    let updated = poster.post_text(12, "updated", Some(77)).unwrap();
    assert_eq!(
        updated,
        ocr_core::PostedComment {
            id: 78,
            updated: true
        }
    );
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].path, "/api/v1/jobs/12/comments");
    assert!(requests[0].body.contains("flag%3Averbatim"));
    assert_eq!(
        requests[0].headers.get("x-api-key").map(String::as_str),
        Some("mykey")
    );
    let timestamp: u64 = requests[0]
        .headers
        .get("x-api-microtime")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        requests[0].headers.get("x-api-hash").unwrap(),
        &ocr_core::request_signature("mysecret", &requests[0].path, timestamp).unwrap()
    );
    assert_eq!(requests[1].method, "PUT");
    assert_eq!(requests[1].path, "/api/v1/jobs/12/comments/77");
}

#[test]
fn openqa_cli_transport_passes_args_without_shell_and_parses_output() {
    let _guard = script_guard();
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("args.log");
    let fake = script(
        dir.path(),
        "openqa-cli",
        &format!(
            "printf '%s\\n' \"$@\" > '{}'\nprintf '{{\"id\": 42}}\\n'",
            log.display()
        ),
    );
    let tools = PostingTools {
        openqa_cli: Some(fake),
        curl: PathBuf::from("curl"),
    };
    let poster = Poster::new(options(
        "https://openqa.example.test",
        PostTransport::OpenQaCli,
        tools,
    ));
    let posted = poster
        .post_text(12, "**Control Room judgment** v1\nflag:verbatim", None)
        .unwrap();
    assert_eq!(posted.id, 42);
    assert!(!posted.updated);
    let args = fs::read_to_string(&log).unwrap();
    assert_eq!(
        args,
        "api\n--host\nhttps://openqa.example.test\n-X\nPOST\njobs/12/comments\ntext=**Control Room judgment** v1\nflag:verbatim\n"
    );

    let updated = poster.post_text(12, "updated", Some(77)).unwrap();
    assert_eq!(updated.id, 42);
    assert!(updated.updated);
    let args = fs::read_to_string(&log).unwrap();
    assert!(args.contains("-X\nPUT\njobs/12/comments/77\ntext=updated\n"));
}

#[test]
fn openqa_cli_transport_reports_missing_program_bad_output_and_failures() {
    let _guard = script_guard();
    let dir = tempfile::tempdir().unwrap();
    let no_tools = PostingTools {
        openqa_cli: None,
        curl: PathBuf::from("curl"),
    };
    let poster = Poster::new(options(
        "https://openqa.example.test",
        PostTransport::OpenQaCli,
        no_tools,
    ));
    assert!(matches!(
        poster.post_text(1, "x", None),
        Err(Error::InvalidInput(_))
    ));

    let tools = tools_with_fake(dir.path(), "printf 'not json'", "openqa-cli");
    let poster = Poster::new(options(
        "https://openqa.example.test",
        PostTransport::OpenQaCli,
        tools,
    ));
    assert!(matches!(
        poster.post_text(1, "x", None),
        Err(Error::Json(_))
    ));

    let tools = tools_with_fake(dir.path(), "printf '{}'", "openqa-cli");
    let poster = Poster::new(options(
        "https://openqa.example.test",
        PostTransport::OpenQaCli,
        tools,
    ));
    assert!(matches!(
        poster.post_text(1, "x", None),
        Err(Error::InvalidInput(_))
    ));

    let tools = tools_with_fake(dir.path(), "echo denied >&2; exit 7", "openqa-cli");
    let poster = Poster::new(options(
        "https://openqa.example.test",
        PostTransport::OpenQaCli,
        tools,
    ));
    let error = poster.post_text(1, "x", None).unwrap_err().to_string();
    assert!(error.contains("denied"));

    let tools = tools_with_fake(dir.path(), "exit 3", "openqa-cli");
    let poster = Poster::new(options(
        "https://openqa.example.test",
        PostTransport::OpenQaCli,
        tools,
    ));
    let error = poster.post_text(1, "x", None).unwrap_err().to_string();
    assert!(error.contains("exited with exit status: 3") || error.contains("exited with"));
}

#[test]
fn curl_transport_sends_headers_on_stdin_and_text_as_argument() {
    let _guard = script_guard();
    let dir = tempfile::tempdir().unwrap();
    let args_log = dir.path().join("args.log");
    let config_log = dir.path().join("config.log");
    let fake = script(
        dir.path(),
        "curl",
        &format!(
            "cat > '{}'\nprintf '%s\\n' \"$@\" > '{}'\nprintf '{{\"id\": 55}}\\n'",
            config_log.display(),
            args_log.display()
        ),
    );
    let tools = PostingTools {
        openqa_cli: None,
        curl: fake,
    };
    let mut options = options("http://127.0.0.1:9", PostTransport::Curl, tools);
    options.credentials = Some(ApiCredentials::new("key\"x", "s\\ecret"));
    let poster = Poster::new(options);
    let posted = poster
        .post_text(12, "**Control Room judgment** v1\nflag:verbatim", None)
        .unwrap();
    assert_eq!(posted.id, 55);
    assert!(!posted.updated);
    let args = fs::read_to_string(&args_log).unwrap();
    assert!(args.contains("--config\n-\n"));
    assert!(args.contains("--request\nPOST\n"));
    assert!(args.contains("--url\nhttp://127.0.0.1:9/api/v1/jobs/12/comments\n"));
    assert!(args.contains("--data-urlencode\ntext=**Control Room judgment** v1\nflag:verbatim\n"));
    assert!(!args.contains("key\"x"));
    assert!(!args.contains("s\\ecret"));
    let config = fs::read_to_string(&config_log).unwrap();
    assert!(config.contains("header = \"Accept: application/json\"\n"));
    assert!(config.contains("header = \"X-API-Key: key\\\"x\"\n"));
    assert!(config.contains("header = \"X-API-Microtime: "));
    assert!(config.contains("header = \"X-API-Hash: "));
    assert!(!config.contains("s\\ecret"));

    let updated = poster.post_text(12, "updated", Some(77)).unwrap();
    assert_eq!(updated.id, 55);
    assert!(updated.updated);
    let args = fs::read_to_string(&args_log).unwrap();
    assert!(args.contains("--request\nPUT\n"));
    assert!(args.contains("--url\nhttp://127.0.0.1:9/api/v1/jobs/12/comments/77\n"));
}

#[test]
fn curl_transport_reports_failure_and_bad_output() {
    let _guard = script_guard();
    let dir = tempfile::tempdir().unwrap();
    let tools = tools_with_fake(dir.path(), "echo broken >&2; exit 22", "curl");
    let poster = Poster::new(options("http://127.0.0.1:9", PostTransport::Curl, tools));
    let error = poster.post_text(1, "x", None).unwrap_err().to_string();
    assert!(error.contains("curl exited") && error.contains("broken"));

    let tools = tools_with_fake(dir.path(), "printf '{}'", "curl");
    let poster = Poster::new(options("http://127.0.0.1:9", PostTransport::Curl, tools));
    assert!(matches!(
        poster.post_text(1, "x", None),
        Err(Error::InvalidInput(_))
    ));

    let server = MockServer::start(|_| (403, b"forbidden".to_vec(), "text/plain"));
    let poster = Poster::new(options(
        &server.url,
        PostTransport::Builtin,
        PostingTools {
            openqa_cli: None,
            curl: PathBuf::from("curl"),
        },
    ));
    assert!(matches!(
        poster.post_text(1, "x", None),
        Err(Error::Http(_))
    ));
}

#[test]
fn poster_rate_limits_posts() {
    let _guard = script_guard();
    let dir = tempfile::tempdir().unwrap();
    let tools = tools_with_fake(dir.path(), "printf '{\"id\": 1}'", "openqa-cli");
    let mut options = options(
        "https://openqa.example.test",
        PostTransport::OpenQaCli,
        tools,
    );
    options.min_interval = Duration::from_millis(30);
    let poster = Poster::new(options);
    poster.post_text(1, "one", None).unwrap();
    let start = Instant::now();
    poster.post_text(1, "two", None).unwrap();
    assert!(start.elapsed() >= Duration::from_millis(20));
}

#[test]
fn posting_settings_require_consent_and_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state/judgments.jsonl.posting.json");
    let mut settings = PostingSettings::load(&path).unwrap();
    assert_eq!(settings, PostingSettings::default());
    assert_eq!(settings.effective_enabled_host(), None);
    settings.enabled = true;
    assert_eq!(settings.effective_enabled_host(), None);
    settings.consent_version = 1;
    settings.host = Some("https://o3/".to_string());
    assert_eq!(settings.effective_enabled_host(), None);
    settings.consented_host = Some("https://o3/".to_string());
    assert_eq!(settings.effective_enabled_host(), Some("https://o3/"));
    settings.host = Some(" ".to_string());
    assert_eq!(settings.effective_enabled_host(), None);
    settings.host = Some("https://other".to_string());
    assert_eq!(settings.effective_enabled_host(), None);
    settings.consented_host = None;
    assert_eq!(settings.effective_enabled_host(), None);
    settings.host = None;
    assert_eq!(settings.effective_enabled_host(), None);
    settings.consent_version = 2;
    assert_eq!(settings.effective_enabled_host(), None);

    let mut settings = PostingSettings::default();
    assert!(!settings.prompt_answered("https://o3"));
    settings.record_prompt_answer("https://o3/", false);
    assert_eq!(settings.prompt_host.as_deref(), Some("https://o3"));
    assert_eq!(settings.prompt_answer, Some(false));
    assert_eq!(settings.consent_version, POSTING_CONSENT_VERSION);
    assert!(settings.prompt_answered("https://o3"));
    assert!(!settings.prompt_answered("https://other"));
    settings.consent_version = 0;
    assert!(!settings.prompt_answered("https://o3"));
    settings.consent_version = POSTING_CONSENT_VERSION;
    assert!(settings.prompt_answered("https://o3/"));
    settings.prompt_answer = None;
    assert!(!settings.prompt_answered("https://o3"));
    settings.record_prompt_answer("https://o3", false);

    let legacy_path = dir.path().join("legacy-posting.json");
    fs::write(
        &legacy_path,
        r#"{"enabled":true,"host":"https://o3","consented_host":"https://o3","consent_version":1,"transport":"curl"}"#,
    )
    .unwrap();
    let legacy = PostingSettings::load(&legacy_path).unwrap();
    assert_eq!(legacy.effective_enabled_host(), Some("https://o3"));
    assert_eq!(legacy.prompt_host, None);
    assert_eq!(legacy.prompt_answer, None);
    assert!(!legacy.prompt_answered("https://o3"));

    let mut settings = PostingSettings::default();
    settings.enable("https://o3/", Some(PostTransport::Curl));
    assert_eq!(settings.effective_enabled_host(), Some("https://o3"));
    assert_eq!(settings.transport, Some(PostTransport::Curl));
    assert_eq!(settings.prompt_answer, Some(true));
    assert!(settings.prompt_answered("https://o3"));
    settings.save(&path).unwrap();
    assert_eq!(PostingSettings::load(&path).unwrap(), settings);
    settings.disable();
    assert_eq!(settings.effective_enabled_host(), None);
    assert!(settings.prompt_answered("https://o3"));
    settings.save(&path).unwrap();
    assert!(!PostingSettings::load(&path).unwrap().enabled);

    let broken = dir.path().join("broken.json");
    fs::write(&broken, "{").unwrap();
    assert!(
        PostingSettings::load(&broken)
            .unwrap_err()
            .contains("posting settings")
    );
    assert!(PostingSettings::load(dir.path()).is_err());
    let blocked = dir.path().join("blocked");
    fs::create_dir_all(&blocked).unwrap();
    assert!(settings.save(&blocked).is_err());
    assert!(!dir.path().join("blocked.tmp").exists());
    let unwritable = dir.path().join("unwritable.json");
    fs::create_dir_all(dir.path().join("unwritable.json.tmp")).unwrap();
    assert!(settings.save(&unwritable).is_err());
    let parent_file = dir.path().join("file");
    fs::write(&parent_file, "x").unwrap();
    assert!(settings.save(&parent_file.join("child.json")).is_err());
}

#[test]
fn outbox_enqueues_dedupes_retries_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state/judgments.jsonl.outbox.json");
    let mut outbox = PostOutbox::load(&path).unwrap();
    assert!(outbox.entries.is_empty());
    outbox.enqueue("https://o3/", "alice", 42, "first", None, 100);
    assert!(outbox.contains("https://o3", "alice", 42));
    assert!(!outbox.contains("https://o3", "bob", 42));
    outbox.enqueue("https://o3/", "alice", 42, "second", Some(7), 100);
    assert_eq!(outbox.entries.len(), 1);
    assert_eq!(outbox.entries[0].text, "second");
    assert_eq!(outbox.entries[0].existing_id, Some(7));
    outbox.enqueue("https://o3", "bob", 42, "other", None, 100);
    outbox.enqueue("https://other", "alice", 42, "other host", None, 100);
    assert_eq!(outbox.entries.len(), 3);

    let due = outbox.due("https://o3", 100, 3).expect("due entry");
    assert_eq!(due.player, "alice");
    assert!(outbox.due("https://missing", 100, 3).is_none());
    outbox.mark_dispatched(100);
    assert!(outbox.due("https://o3", 101, 3).is_none());
    assert_eq!(outbox.due("https://o3", 103, 3).unwrap().player, "alice");
    outbox.entries[0].next_attempt_at = 500;
    assert_eq!(outbox.due("https://o3", 103, 3).unwrap().player, "bob");
    outbox.entries[1].next_attempt_at = 500;
    assert!(outbox.due("https://o3", 103, 3).is_none());
    outbox.entries[0].next_attempt_at = 100;

    let failed = outbox
        .record_failure("https://o3/", "alice", 42, "offline", 100)
        .expect("entry");
    assert_eq!(failed.attempts, 1);
    assert_eq!(failed.last_error.as_deref(), Some("offline"));
    assert_eq!(failed.next_attempt_at, 115);
    assert!(outbox.due("https://o3", 114, 0).is_none());
    assert!(outbox.due("https://o3", 115, 0).is_some());
    let failed = outbox
        .record_failure("https://o3/", "alice", 42, "offline", 115)
        .unwrap();
    assert_eq!(failed.attempts, 2);
    assert_eq!(failed.next_attempt_at, 145);
    assert!(
        outbox
            .record_failure("https://o3", "missing", 42, "x", 1)
            .is_none()
    );

    outbox.save(&path).unwrap();
    let mut loaded = PostOutbox::load(&path).unwrap();
    assert_eq!(loaded, outbox);
    assert_eq!(loaded.last_post_at, Some(100));
    assert_eq!(
        loaded.remove("https://o3/", "alice", 42).unwrap().job_id,
        42
    );
    assert!(loaded.remove("https://o3", "alice", 42).is_none());

    let broken = dir.path().join("broken.json");
    fs::write(&broken, "{").unwrap();
    assert!(
        PostOutbox::load(&broken)
            .unwrap_err()
            .contains("posting outbox")
    );
    assert!(PostOutbox::load(dir.path()).is_err());
    let blocked = dir.path().join("blocked");
    fs::create_dir_all(&blocked).unwrap();
    assert!(outbox.save(&blocked).is_err());

    let mut bounded = PostOutbox::default();
    for job_id in 0..=MAX_OUTBOX_ENTRIES as u64 {
        bounded.enqueue("https://o3", "alice", job_id, "text", None, 100);
    }
    assert_eq!(bounded.entries.len(), MAX_OUTBOX_ENTRIES);
    assert_eq!(bounded.entries[0].job_id, 1);
    assert_eq!(
        bounded.entries.last().map(|entry| entry.job_id),
        Some(MAX_OUTBOX_ENTRIES as u64)
    );
    let oversized_path = dir.path().join("oversized-outbox.json");
    let oversized = PostOutbox {
        entries: (0..=MAX_OUTBOX_ENTRIES as u64)
            .map(|job_id| OutboxEntry {
                host: "https://o3".to_string(),
                player: "alice".to_string(),
                job_id,
                text: "text".to_string(),
                existing_id: None,
                attempts: 0,
                next_attempt_at: 100,
                last_error: None,
            })
            .collect(),
        last_post_at: None,
    };
    oversized.save(&oversized_path).unwrap();
    let loaded_oversized = PostOutbox::load(&oversized_path).unwrap();
    assert_eq!(loaded_oversized.entries.len(), MAX_OUTBOX_ENTRIES);
    assert_eq!(loaded_oversized.entries[0].job_id, 1);
}

#[test]
fn outbox_backoff_grows_and_caps() {
    assert_eq!(outbox_backoff_seconds(0), OUTBOX_BACKOFF_BASE_SECONDS);
    assert_eq!(outbox_backoff_seconds(1), 15);
    assert_eq!(outbox_backoff_seconds(2), 30);
    assert_eq!(outbox_backoff_seconds(3), 60);
    assert_eq!(outbox_backoff_seconds(20), OUTBOX_BACKOFF_MAX_SECONDS);
}

#[test]
fn comment_ids_and_sidecar_paths_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state/judgments.jsonl.comments.json");
    let mut ids = CommentIds::load(&path).unwrap();
    assert_eq!(ids.get("https://o3/", "alice", 42), None);
    ids.set("https://o3/", "alice", 42, 9);
    ids.set("https://o3", "bob", 7, 3);
    assert_eq!(ids.get("https://o3", "alice", 42), Some(9));
    assert_eq!(
        ids.jobs_for("https://o3/", "alice"),
        [42].into_iter().collect()
    );
    assert!(ids.jobs_for("https://other", "alice").is_empty());
    ids.save(&path).unwrap();
    assert!(!PathBuf::from(format!("{}.tmp", path.display())).exists());
    assert_eq!(CommentIds::load(&path).unwrap(), ids);
    assert_eq!(
        comments_sidecar_path(Path::new("/tmp/judgments.jsonl")),
        PathBuf::from("/tmp/judgments.jsonl.comments.json")
    );
    assert_eq!(
        posting_settings_path(Path::new("/tmp/judgments.jsonl")),
        PathBuf::from("/tmp/judgments.jsonl.posting.json")
    );
    assert_eq!(
        outbox_path(Path::new("/tmp/judgments.jsonl")),
        PathBuf::from("/tmp/judgments.jsonl.outbox.json")
    );
    let broken = dir.path().join("broken.json");
    fs::write(&broken, "{").unwrap();
    assert!(
        CommentIds::load(&broken)
            .unwrap_err()
            .contains("comment id sidecar")
    );
    assert!(CommentIds::load(dir.path()).is_err());
    let blocked = dir.path().join("blocked");
    fs::create_dir_all(&blocked).unwrap();
    assert!(ids.save(&blocked).is_err());
    let parent_file = dir.path().join("file");
    fs::write(&parent_file, "x").unwrap();
    assert!(ids.save(&parent_file.join("ids.json")).is_err());
}

#[test]
fn existing_judgment_posts_keep_latest_per_player_and_job() {
    let mut ids = CommentIds::default();
    ids.set("https://example.test", "alice", 42, 55);
    let judgments = vec![
        judgment(42, "alice", Cause::Test, Some("early")),
        judgment(42, "bob", Cause::Product, None),
        judgment(42, "alice", Cause::Product, Some("final flag:verbatim")),
        judgment(43, "alice", Cause::Infrastructure, None),
    ];
    let posts = existing_judgment_posts(&judgments, None, "https://example.test", &ids);
    assert_eq!(posts.len(), 3);
    assert_eq!(posts[0].player, "alice");
    assert_eq!(posts[0].job_id, 42);
    assert_eq!(posts[0].existing_id, Some(55));
    assert!(posts[0].text.contains("cause: product"));
    assert!(posts[0].text.contains("note: final"));
    assert!(posts[0].text.ends_with("flag:verbatim"));
    assert_eq!(posts[1].player, "bob");
    assert_eq!(posts[1].existing_id, None);
    assert_eq!(posts[2].job_id, 43);
    let filtered = existing_judgment_posts(&judgments, Some(43), "https://example.test", &ids);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].job_id, 43);
    assert!(EXAMPLE_POST_COMMENT.contains("**Control Room judgment** v1"));
    assert!(EXAMPLE_POST_COMMENT.ends_with("flag:verbatim"));
    let _ = OsStr::new("x");
    let _ = unix_now();
}
