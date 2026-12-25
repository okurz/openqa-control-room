use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::client::{ApiCredentials, OpenQaClient, PostedComment, split_host};
use crate::comment::render_judgment_comment;
use crate::error::Error;
use crate::judgment::Judgment;

pub const DEFAULT_POST_INTERVAL_SECONDS: u64 = 3;
pub const POSTING_CONSENT_VERSION: u32 = 1;
pub const OUTBOX_BACKOFF_BASE_SECONDS: u64 = 15;
pub const OUTBOX_BACKOFF_MAX_SECONDS: u64 = 900;
pub const MAX_OUTBOX_ENTRIES: usize = 256;
pub const EXAMPLE_POST_COMMENT: &str = "**Control Room judgment** v1\n\n- cause: test · evidence: decisive · product defect: no · severity: non-critical\n- llm: classification agree · BISECT right · Restart wrong · reasons grounded\n- definitions: 2 · note: none\n\nflag:verbatim";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PostTransport {
    Builtin,
    OpenQaCli,
    Curl,
}

impl PostTransport {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "builtin" => Some(Self::Builtin),
            "openqa-cli" => Some(Self::OpenQaCli),
            "curl" => Some(Self::Curl),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::OpenQaCli => "openqa-cli",
            Self::Curl => "curl",
        }
    }
}

impl std::fmt::Display for PostTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for PostTransport {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
            .ok_or_else(|| format!("transport must be curl, openqa-cli or builtin, got {value:?}"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostingTools {
    pub openqa_cli: Option<PathBuf>,
    pub curl: PathBuf,
}

impl PostingTools {
    pub fn detect() -> Self {
        Self {
            openqa_cli: find_on_path("openqa-cli"),
            curl: find_on_path("curl").unwrap_or(PathBuf::from("curl")),
        }
    }
}

pub fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    find_in_path(name, &path)
}

pub fn find_in_path(name: &str, path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
}

pub fn default_client_conf_path() -> PathBuf {
    let openqa_config = std::env::var_os("OPENQA_CONFIG").map(PathBuf::from);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    default_client_conf_path_from(openqa_config.as_deref(), home.as_deref())
}

pub fn default_client_conf_path_from(openqa_config: Option<&Path>, home: Option<&Path>) -> PathBuf {
    if let Some(directory) = openqa_config.filter(|path| !path.as_os_str().is_empty()) {
        return directory.join("client.conf");
    }
    home.unwrap_or_else(|| Path::new(""))
        .join(".config/openqa/client.conf")
}

pub fn env_credentials_from(key: Option<&str>, secret: Option<&str>) -> Option<ApiCredentials> {
    match (key, secret) {
        (Some(key), Some(secret)) if !key.is_empty() && !secret.is_empty() => {
            Some(ApiCredentials::new(key, secret))
        }
        _ => None,
    }
}

pub fn env_credentials() -> Option<ApiCredentials> {
    let key = std::env::var("OPENQA_API_KEY").ok();
    let secret = std::env::var("OPENQA_API_SECRET").ok();
    env_credentials_from(key.as_deref(), secret.as_deref())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CredentialSource {
    Environment,
    ClientConf(PathBuf),
    Missing,
}

impl CredentialSource {
    pub fn describe(&self) -> String {
        match self {
            Self::Environment => "OPENQA_API_KEY/OPENQA_API_SECRET environment".to_string(),
            Self::ClientConf(path) => format!("client.conf at {}", path.display()),
            Self::Missing => "no API key/secret found; clipboard fallback".to_string(),
        }
    }
}

pub fn credential_source_from(
    host: &str,
    env: Option<ApiCredentials>,
    client_conf: &Path,
) -> CredentialSource {
    if env.is_some() {
        return CredentialSource::Environment;
    }
    match ApiCredentials::from_client_conf(client_conf, host) {
        Ok(_) => CredentialSource::ClientConf(client_conf.to_path_buf()),
        Err(_) => CredentialSource::Missing,
    }
}

pub fn credential_source(host: &str, client_conf: &Path) -> CredentialSource {
    credential_source_from(host, env_credentials(), client_conf)
}

pub fn credential_source_for_host(host: &str, client_conf: &Path) -> CredentialSource {
    match split_host(host) {
        Ok((_, host_key)) => credential_source(&host_key, client_conf),
        Err(_) => CredentialSource::Missing,
    }
}

pub fn resolve_credentials_from(
    host: &str,
    env: Option<ApiCredentials>,
    client_conf: &Path,
) -> Result<ApiCredentials, Error> {
    if let Some(credentials) = env {
        return Ok(credentials);
    }
    ApiCredentials::from_client_conf(client_conf, host)
}

pub fn resolve_transport(requested: Option<PostTransport>, tools: &PostingTools) -> PostTransport {
    requested.unwrap_or_else(|| {
        if tools.openqa_cli.is_some() {
            PostTransport::OpenQaCli
        } else {
            PostTransport::Builtin
        }
    })
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[derive(Clone)]
pub struct PostOptions {
    pub host: String,
    pub base_url: String,
    pub transport: Option<PostTransport>,
    pub tools: PostingTools,
    pub credentials: Option<ApiCredentials>,
    pub client_conf: PathBuf,
    pub min_interval: Duration,
}

impl PostOptions {
    pub fn for_host(host: &str) -> Result<Self, Error> {
        let (base_url, host_key) = split_host(host)?;
        Ok(Self {
            host: host_key,
            base_url,
            transport: None,
            tools: PostingTools::detect(),
            credentials: None,
            client_conf: default_client_conf_path(),
            min_interval: Duration::from_secs(DEFAULT_POST_INTERVAL_SECONDS),
        })
    }

    pub fn resolve_transport(&self) -> PostTransport {
        resolve_transport(self.transport, &self.tools)
    }
}

pub struct Poster {
    options: PostOptions,
    next_post_at: Mutex<Option<Instant>>,
}

impl Poster {
    pub fn new(options: PostOptions) -> Self {
        Self {
            options,
            next_post_at: Mutex::new(None),
        }
    }

    pub fn options(&self) -> &PostOptions {
        &self.options
    }

    pub fn post_text(
        &self,
        job_id: u64,
        text: &str,
        existing_id: Option<u64>,
    ) -> Result<PostedComment, Error> {
        let env = self.options.credentials.clone().or_else(env_credentials);
        let credentials =
            resolve_credentials_from(&self.options.host, env, &self.options.client_conf)?;
        self.wait_for_slot();
        match self.options.resolve_transport() {
            PostTransport::Builtin => self.post_builtin(&credentials, job_id, text, existing_id),
            PostTransport::OpenQaCli => self.post_openqa_cli(job_id, text, existing_id),
            PostTransport::Curl => self.post_curl(&credentials, job_id, text, existing_id),
        }
    }

    fn wait_for_slot(&self) {
        let mut next_at = self
            .next_post_at
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        if let Some(next) = *next_at
            && next > now
        {
            std::thread::sleep(next - now);
        }
        *next_at = Some(Instant::now() + self.options.min_interval);
    }

    fn post_builtin(
        &self,
        credentials: &ApiCredentials,
        job_id: u64,
        text: &str,
        existing_id: Option<u64>,
    ) -> Result<PostedComment, Error> {
        OpenQaClient::with_rate_limit(&self.options.base_url, 0.0)?
            .with_credentials(credentials.clone())
            .upsert_comment(job_id, text, existing_id)
    }

    fn post_openqa_cli(
        &self,
        job_id: u64,
        text: &str,
        existing_id: Option<u64>,
    ) -> Result<PostedComment, Error> {
        let program = self
            .options
            .tools
            .openqa_cli
            .as_ref()
            .ok_or_else(|| Error::InvalidInput("openqa-cli is not installed".to_string()))?;
        let path = openqa_cli_path(job_id, existing_id);
        let method = if existing_id.is_some() { "PUT" } else { "POST" };
        let text_arg = format!("text={text}");
        let output = Command::new(program)
            .args([
                "api",
                "--host",
                &self.options.base_url,
                "-X",
                method,
                &path,
                &text_arg,
            ])
            .stdin(Stdio::null())
            .output()?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let message = stderr.trim();
            let suffix = if message.is_empty() {
                String::new()
            } else {
                format!(": {message}")
            };
            return Err(Error::Http(format!(
                "openqa-cli exited with {}{suffix}",
                output.status
            )));
        }
        let id = parse_comment_id(&String::from_utf8_lossy(&output.stdout))?;
        Ok(PostedComment {
            id,
            updated: existing_id.is_some(),
        })
    }

    fn post_curl(
        &self,
        credentials: &ApiCredentials,
        job_id: u64,
        text: &str,
        existing_id: Option<u64>,
    ) -> Result<PostedComment, Error> {
        let path = comment_path(job_id, existing_id);
        let method = if existing_id.is_some() { "PUT" } else { "POST" };
        let headers = credentials.signed_headers(&path, unix_now())?;
        let config = curl_config(&headers);
        let url = format!("{}{}", self.options.base_url, path);
        let text_arg = format!("text={text}");
        let mut child = Command::new(&self.options.tools.curl)
            .args([
                "--config",
                "-",
                "--silent",
                "--show-error",
                "--fail-with-body",
                "--request",
                method,
                "--url",
                &url,
                "--data-urlencode",
                &text_arg,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take().expect("curl stdin is piped");
        stdin.write_all(config.as_bytes())?;
        drop(stdin);
        let output = child.wait_with_output()?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(Error::Http(format!(
                "curl exited with {}: {}",
                output.status,
                stderr.trim()
            )));
        }
        let id = parse_comment_id(&String::from_utf8_lossy(&output.stdout))?;
        Ok(PostedComment {
            id,
            updated: existing_id.is_some(),
        })
    }
}

fn comment_path(job_id: u64, existing_id: Option<u64>) -> String {
    match existing_id {
        Some(comment_id) => format!("/api/v1/jobs/{job_id}/comments/{comment_id}"),
        None => format!("/api/v1/jobs/{job_id}/comments"),
    }
}

fn openqa_cli_path(job_id: u64, existing_id: Option<u64>) -> String {
    match existing_id {
        Some(comment_id) => format!("jobs/{job_id}/comments/{comment_id}"),
        None => format!("jobs/{job_id}/comments"),
    }
}

fn parse_comment_id(body: &str) -> Result<u64, Error> {
    let value: Value = serde_json::from_str(body.trim())?;
    value
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| Error::InvalidInput("comment response lacks id".to_string()))
}

fn curl_config(headers: &[(String, String)]) -> String {
    let mut config = String::from("header = \"Accept: application/json\"\n");
    for (name, value) in headers {
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        config.push_str(&format!("header = \"{name}: {escaped}\"\n"));
    }
    config
}

fn sidecar_path(judgments: &Path, suffix: &str) -> PathBuf {
    let mut value = judgments.as_os_str().to_owned();
    value.push(suffix);
    PathBuf::from(value)
}

pub fn comments_sidecar_path(judgments: &Path) -> PathBuf {
    sidecar_path(judgments, ".comments.json")
}

pub fn posting_settings_path(judgments: &Path) -> PathBuf {
    sidecar_path(judgments, ".posting.json")
}

pub fn outbox_path(judgments: &Path) -> PathBuf {
    sidecar_path(judgments, ".outbox.json")
}

fn load_json_or_default<T: DeserializeOwned + Default>(
    path: &Path,
    what: &str,
) -> Result<T, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|error| format!("invalid {what}: {error}")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error.to_string()),
    }
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let text = serde_json::to_string_pretty(value).expect("posting state serializes");
    let mut temp_os = path.as_os_str().to_os_string();
    temp_os.push(".tmp");
    let temp_path = PathBuf::from(temp_os);
    fs::write(&temp_path, format!("{text}\n")).map_err(|error| error.to_string())?;
    if let Err(error) = fs::rename(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(error.to_string());
    }
    Ok(())
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommentIds {
    #[serde(default)]
    entries: BTreeMap<String, u64>,
}

impl CommentIds {
    fn key(host: &str, player: &str, job_id: u64) -> String {
        format!("{}|{}|{}", host.trim_end_matches('/'), player, job_id)
    }

    pub fn get(&self, host: &str, player: &str, job_id: u64) -> Option<u64> {
        self.entries.get(&Self::key(host, player, job_id)).copied()
    }

    pub fn set(&mut self, host: &str, player: &str, job_id: u64, comment_id: u64) {
        self.entries
            .insert(Self::key(host, player, job_id), comment_id);
    }

    pub fn jobs_for(&self, host: &str, player: &str) -> std::collections::BTreeSet<u64> {
        let prefix = format!("{}|{}|", host.trim_end_matches('/'), player);
        self.entries
            .keys()
            .filter_map(|key| key.strip_prefix(&prefix)?.parse::<u64>().ok())
            .collect()
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        load_json_or_default(path, "comment id sidecar")
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        write_json_atomic(path, self)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostingSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<PostTransport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consented_host: Option<String>,
    #[serde(default)]
    pub consent_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_answer: Option<bool>,
}

fn normalized_host(host: &str) -> String {
    host.trim().trim_end_matches('/').to_string()
}

impl PostingSettings {
    pub fn effective_enabled_host(&self) -> Option<&str> {
        if !self.enabled || self.consent_version != POSTING_CONSENT_VERSION {
            return None;
        }
        let host = self.host.as_deref()?.trim();
        let consented = self.consented_host.as_deref()?.trim();
        if !host.is_empty() && host == consented {
            Some(host)
        } else {
            None
        }
    }

    pub fn prompt_answered(&self, host: &str) -> bool {
        let host = normalized_host(host);
        self.prompt_answer.is_some()
            && self.consent_version == POSTING_CONSENT_VERSION
            && self.prompt_host.as_deref().map(normalized_host).as_deref() == Some(host.as_str())
    }

    pub fn record_prompt_answer(&mut self, host: &str, enabled: bool) {
        self.prompt_host = Some(normalized_host(host));
        self.prompt_answer = Some(enabled);
        self.consent_version = POSTING_CONSENT_VERSION;
    }

    pub fn enable(&mut self, host: &str, transport: Option<PostTransport>) {
        let host = normalized_host(host);
        self.enabled = true;
        self.host = Some(host.clone());
        self.consented_host = Some(host.clone());
        self.record_prompt_answer(&host, true);
        self.transport = transport;
    }

    pub fn disable(&mut self) {
        self.enabled = false;
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        load_json_or_default(path, "posting settings")
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        write_json_atomic(path, self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxEntry {
    pub host: String,
    pub player: String,
    pub job_id: u64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing_id: Option<u64>,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub next_attempt_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostOutbox {
    #[serde(default)]
    pub entries: Vec<OutboxEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_post_at: Option<u64>,
}

impl PostOutbox {
    pub fn enqueue(
        &mut self,
        host: &str,
        player: &str,
        job_id: u64,
        text: &str,
        existing_id: Option<u64>,
        now: u64,
    ) {
        let host = host.trim().trim_end_matches('/').to_string();
        let entry = OutboxEntry {
            host: host.clone(),
            player: player.to_string(),
            job_id,
            text: text.to_string(),
            existing_id,
            attempts: 0,
            next_attempt_at: now,
            last_error: None,
        };
        if let Some(slot) = self.entries.iter_mut().find(|candidate| {
            candidate.host == host && candidate.player == player && candidate.job_id == job_id
        }) {
            *slot = entry;
        } else {
            self.entries.push(entry);
        }
        self.enforce_limit();
    }

    fn enforce_limit(&mut self) {
        if self.entries.len() > MAX_OUTBOX_ENTRIES {
            let excess = self.entries.len() - MAX_OUTBOX_ENTRIES;
            self.entries.drain(..excess);
        }
    }

    pub fn contains(&self, host: &str, player: &str, job_id: u64) -> bool {
        let host = host.trim().trim_end_matches('/');
        self.entries
            .iter()
            .any(|entry| entry.host == host && entry.player == player && entry.job_id == job_id)
    }

    pub fn remove(&mut self, host: &str, player: &str, job_id: u64) -> Option<OutboxEntry> {
        let host = host.trim().trim_end_matches('/');
        let index = self.entries.iter().position(|entry| {
            entry.host == host && entry.player == player && entry.job_id == job_id
        })?;
        Some(self.entries.remove(index))
    }

    pub fn record_failure(
        &mut self,
        host: &str,
        player: &str,
        job_id: u64,
        error: &str,
        now: u64,
    ) -> Option<OutboxEntry> {
        let host = host.trim().trim_end_matches('/');
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.host == host && entry.player == player && entry.job_id == job_id)?;
        entry.attempts = entry.attempts.saturating_add(1);
        entry.last_error = Some(error.to_string());
        entry.next_attempt_at = now.saturating_add(outbox_backoff_seconds(entry.attempts));
        Some(entry.clone())
    }

    pub fn due(&self, host: &str, now: u64, min_interval: u64) -> Option<&OutboxEntry> {
        if let Some(last) = self.last_post_at
            && now < last.saturating_add(min_interval)
        {
            return None;
        }
        let host = host.trim().trim_end_matches('/');
        self.entries
            .iter()
            .find(|entry| entry.host == host && entry.next_attempt_at <= now)
    }

    pub fn mark_dispatched(&mut self, now: u64) {
        self.last_post_at = Some(now);
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let mut outbox: Self = load_json_or_default(path, "posting outbox")?;
        outbox.enforce_limit();
        Ok(outbox)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        write_json_atomic(path, self)
    }
}

pub fn outbox_backoff_seconds(attempts: u32) -> u64 {
    let exponent = attempts.saturating_sub(1).min(10);
    let delay = OUTBOX_BACKOFF_BASE_SECONDS.saturating_mul(1_u64 << exponent);
    delay.min(OUTBOX_BACKOFF_MAX_SECONDS)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPost {
    pub player: String,
    pub job_id: u64,
    pub text: String,
    pub existing_id: Option<u64>,
}

pub fn existing_judgment_posts(
    judgments: &[Judgment],
    job_filter: Option<u64>,
    host: &str,
    comment_ids: &CommentIds,
) -> Vec<PendingPost> {
    let mut latest: Vec<&Judgment> = Vec::new();
    for judgment in judgments {
        if job_filter.is_some_and(|job_id| job_id != judgment.job_id) {
            continue;
        }
        if let Some(existing) = latest.iter_mut().find(|candidate| {
            candidate.player == judgment.player && candidate.job_id == judgment.job_id
        }) {
            *existing = judgment;
        } else {
            latest.push(judgment);
        }
    }
    latest
        .into_iter()
        .map(|judgment| PendingPost {
            player: judgment.player.clone(),
            job_id: judgment.job_id,
            text: render_judgment_comment(judgment),
            existing_id: comment_ids.get(host, &judgment.player, judgment.job_id),
        })
        .collect()
}
