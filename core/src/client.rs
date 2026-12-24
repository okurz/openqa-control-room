use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use crate::comment::JobComment;
use crate::error::Error;

// openQA instances behind anubis challenge browser user agents on test file routes.
const USER_AGENT: &str = "curl/8.5.0";
const MAX_RESPONSE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone)]
pub struct ApiCredentials {
    key: String,
    secret: String,
}

impl ApiCredentials {
    pub fn new(key: impl Into<String>, secret: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            secret: secret.into(),
        }
    }

    pub fn signed_headers(
        &self,
        path_query: &str,
        timestamp: u64,
    ) -> Result<Vec<(String, String)>, Error> {
        let signature = request_signature(&self.secret, path_query, timestamp)?;
        Ok(vec![
            ("X-API-Key".to_string(), self.key.clone()),
            ("X-API-Microtime".to_string(), timestamp.to_string()),
            ("X-API-Hash".to_string(), signature),
        ])
    }

    pub fn from_client_conf(path: &Path, host: &str) -> Result<Self, Error> {
        let content = match fs::read_to_string(path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(Error::MissingCredentials {
                    host: host.to_string(),
                });
            }
            Err(error) => return Err(error.into()),
        };
        let (key, secret) =
            parse_client_conf(&content, host).ok_or_else(|| Error::MissingCredentials {
                host: host.to_string(),
            })?;
        Ok(Self { key, secret })
    }

    pub fn from_default_config(host: &str) -> Result<Self, Error> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        Self::from_client_conf(&home.join(".config/openqa/client.conf"), host)
    }
}

fn parse_client_conf(content: &str, section: &str) -> Option<(String, String)> {
    let mut in_section = false;
    let mut key: Option<String> = None;
    let mut secret: Option<String> = None;
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            in_section = name == section;
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some((name, value)) = line.split_once('=') {
            match name.trim() {
                "key" => key = Some(value.trim().to_string()),
                "secret" => secret = Some(value.trim().to_string()),
                _ => {}
            }
        }
    }
    match (key, secret) {
        (Some(key), Some(secret)) if !key.is_empty() && !secret.is_empty() => Some((key, secret)),
        _ => None,
    }
}

pub fn split_host(host: &str) -> Result<(String, String), Error> {
    let trimmed = host.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(Error::InvalidInput("host is empty".to_string()));
    }
    let base_url = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let without_scheme = base_url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(&base_url);
    let host_name = without_scheme
        .split('/')
        .next()
        .unwrap_or(without_scheme)
        .to_string();
    Ok((base_url, host_name))
}

pub fn request_signature(secret: &str, path_query: &str, timestamp: u64) -> Result<String, Error> {
    let normalized = path_query.replace("%20", "+");
    let message = format!("{normalized}{timestamp}");
    let secret_bytes = secret.as_bytes();
    let mut key_block = [0_u8; 64];
    if secret_bytes.len() > 64 {
        let digest = Sha1::digest(secret_bytes);
        key_block[..digest.len()].copy_from_slice(&digest);
    } else {
        key_block[..secret_bytes.len()].copy_from_slice(secret_bytes);
    }
    let mut inner_pad = [0_u8; 64];
    let mut outer_pad = [0_u8; 64];
    for index in 0..64 {
        inner_pad[index] = key_block[index] ^ 0x36;
        outer_pad[index] = key_block[index] ^ 0x5c;
    }
    let mut inner = Sha1::new();
    inner.update(inner_pad);
    inner.update(message.as_bytes());
    let inner_digest = inner.finalize();
    let mut outer = Sha1::new();
    outer.update(outer_pad);
    outer.update(inner_digest);
    Ok(hex::encode(outer.finalize()))
}

struct RateLimiter {
    min_interval: Duration,
    next_at: Mutex<Option<Instant>>,
}

impl RateLimiter {
    fn new(requests_per_second: f64) -> Self {
        let min_interval = if requests_per_second > 0.0 {
            Duration::from_secs_f64(1.0 / requests_per_second)
        } else {
            Duration::ZERO
        };
        Self {
            min_interval,
            next_at: Mutex::new(None),
        }
    }

    fn wait(&self) {
        let mut next_at = self
            .next_at
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        if let Some(next) = *next_at
            && next > now
        {
            std::thread::sleep(next - now);
        }
        *next_at = Some(Instant::now() + self.min_interval);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobSummary {
    pub id: u64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub result: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub group_id: Option<u64>,
    #[serde(default)]
    pub test: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryJob {
    pub id: u64,
    #[serde(default)]
    pub result: Option<String>,
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostedComment {
    pub id: u64,
    pub updated: bool,
}

#[derive(Debug, Deserialize)]
struct JobsResponse {
    #[serde(default)]
    jobs: Vec<JobSummary>,
}

#[derive(Debug, Deserialize)]
struct HistoryResponse {
    #[serde(default)]
    jobs: Vec<HistoryJob>,
}

pub struct OpenQaClient {
    base_url: String,
    host: String,
    agent: ureq::Agent,
    rate_limiter: RateLimiter,
    credentials: Option<ApiCredentials>,
}

impl OpenQaClient {
    pub fn new(host: &str) -> Result<Self, Error> {
        Self::with_rate_limit(host, 2.0)
    }

    pub fn with_rate_limit(host: &str, requests_per_second: f64) -> Result<Self, Error> {
        let (base_url, host_name) = split_host(host)?;
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .user_agent(USER_AGENT)
            .build();
        Ok(Self {
            base_url,
            host: host_name,
            agent: ureq::Agent::new_with_config(config),
            rate_limiter: RateLimiter::new(requests_per_second),
            credentials: None,
        })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn with_credentials(mut self, credentials: ApiCredentials) -> Self {
        self.credentials = Some(credentials);
        self
    }

    pub fn with_credentials_from_client_conf(mut self, path: &Path) -> Result<Self, Error> {
        let credentials = ApiCredentials::from_client_conf(path, &self.host)?;
        self.credentials = Some(credentials);
        Ok(self)
    }

    fn url(&self, path_query: &str) -> String {
        format!("{}{}", self.base_url, path_query)
    }

    pub fn get_json(&self, path_query: &str) -> Result<serde_json::Value, Error> {
        self.rate_limiter.wait();
        let mut response = self
            .agent
            .get(&self.url(path_query))
            .header("Accept", "application/json")
            .call()
            .map_err(map_ureq)?;
        let text = response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES)
            .read_to_string()
            .map_err(map_ureq)?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn get_bytes(&self, path_query: &str) -> Result<Vec<u8>, Error> {
        self.rate_limiter.wait();
        let mut response = self
            .agent
            .get(&self.url(path_query))
            .call()
            .map_err(map_ureq)?;
        response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES)
            .read_to_vec()
            .map_err(map_ureq)
    }

    fn get_optional_bytes(&self, path_query: &str) -> Result<Option<Vec<u8>>, Error> {
        self.rate_limiter.wait();
        match self.agent.get(&self.url(path_query)).call() {
            Ok(mut response) => Ok(Some(
                response
                    .body_mut()
                    .with_config()
                    .limit(MAX_RESPONSE_BYTES)
                    .read_to_vec()
                    .map_err(map_ureq)?,
            )),
            Err(ureq::Error::StatusCode(404)) => Ok(None),
            Err(error) => Err(map_ureq(error)),
        }
    }

    pub fn list_jobs(
        &self,
        group_id: Option<u64>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<JobSummary>, Error> {
        let mut path_query =
            format!("/api/v1/jobs?result=failed,softfailed&limit={limit}&offset={offset}");
        if let Some(group) = group_id {
            path_query.push_str(&format!("&groupid={group}"));
        }
        let value = self.get_json(&path_query)?;
        let response: JobsResponse = serde_json::from_value(value)?;
        Ok(response.jobs)
    }

    pub fn fetch_comments(&self, job_id: u64) -> Result<Vec<JobComment>, Error> {
        let value = self.get_json(&format!("/api/v1/jobs/{job_id}/comments"))?;
        Ok(serde_json::from_value(value)?)
    }

    pub fn fetch_job_details(&self, job_id: u64) -> Result<serde_json::Value, Error> {
        let value = self.get_json(&format!("/api/v1/jobs/{job_id}/details"))?;
        value
            .get("job")
            .cloned()
            .ok_or_else(|| Error::InvalidInput("job details response lacks job".to_string()))
    }

    pub fn fetch_job_history(&self, job_id: u64) -> Result<Vec<HistoryJob>, Error> {
        let value = self.get_json(&format!(
            "/api/v1/jobs/{job_id}/history?previous_limit=50&next_limit=0"
        ))?;
        let response: HistoryResponse = serde_json::from_value(value)?;
        Ok(response.jobs)
    }

    pub fn fetch_screenshot(&self, job_id: u64, filename: &str) -> Result<Vec<u8>, Error> {
        let encoded = encode_path_segment(filename);
        self.get_bytes(&format!("/tests/{job_id}/images/{encoded}"))
    }

    pub fn fetch_log_file(&self, job_id: u64, filename: &str) -> Result<String, Error> {
        let encoded = encode_path_segment(filename);
        let bytes = self.get_bytes(&format!("/tests/{job_id}/file/{encoded}"))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn fetch_needle_image(&self, distri: &str, needle: &str) -> Result<Option<Vec<u8>>, Error> {
        let distri = encode_path_segment(distri);
        let needle = encode_path_segment(needle);
        self.get_optional_bytes(&format!("/needles/{distri}/{needle}.png"))
    }

    fn auth_headers(&self, path_query: &str) -> Result<Vec<(String, String)>, Error> {
        let credentials = self
            .credentials
            .as_ref()
            .ok_or_else(|| Error::MissingCredentials {
                host: self.host.clone(),
            })?;
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        credentials.signed_headers(path_query, timestamp)
    }

    fn write_comment(&self, method: &str, path_query: &str, text: &str) -> Result<u64, Error> {
        let headers = self.auth_headers(path_query)?;
        self.rate_limiter.wait();
        let url = self.url(path_query);
        let builder = if method == "PUT" {
            self.agent.put(&url)
        } else {
            self.agent.post(&url)
        };
        let mut builder = builder;
        for (name, value) in headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        let mut response = builder.send_form([("text", text)]).map_err(map_ureq)?;
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES)
            .read_to_string()
            .map_err(map_ureq)?;
        let value: serde_json::Value = serde_json::from_str(&body)?;
        value
            .get("id")
            .and_then(|id| id.as_u64())
            .ok_or_else(|| Error::InvalidInput("comment response lacks id".to_string()))
    }

    pub fn create_comment(&self, job_id: u64, text: &str) -> Result<u64, Error> {
        let path = format!("/api/v1/jobs/{job_id}/comments");
        self.write_comment("POST", &path, text)
    }

    pub fn update_comment(&self, job_id: u64, comment_id: u64, text: &str) -> Result<u64, Error> {
        let path = format!("/api/v1/jobs/{job_id}/comments/{comment_id}");
        self.write_comment("PUT", &path, text)
    }

    pub fn upsert_comment(
        &self,
        job_id: u64,
        text: &str,
        existing_comment_id: Option<u64>,
    ) -> Result<PostedComment, Error> {
        match existing_comment_id {
            Some(comment_id) => {
                let id = self.update_comment(job_id, comment_id, text)?;
                Ok(PostedComment { id, updated: true })
            }
            None => {
                let id = self.create_comment(job_id, text)?;
                Ok(PostedComment { id, updated: false })
            }
        }
    }
}

fn map_ureq(error: ureq::Error) -> Error {
    Error::Http(error.to_string())
}

fn encode_path_segment(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}
