use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

use bevy::prelude::*;
use ocr_core::{ApiCredentials, Error, OpenQaClient};

use crate::cli::Config;
use crate::model::post_host_configured;
use crate::state::{CopyRequest, UiState, apply_post_result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostRequest {
    pub host: String,
    pub job_id: u64,
    pub player: String,
    pub text: String,
    pub existing_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostResult {
    Posted { id: u64, updated: bool },
    MissingCredentials,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostFinished {
    pub host: String,
    pub player: String,
    pub job_id: u64,
    pub comment: String,
    pub url: String,
    pub result: PostResult,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskResult {
    Status(String),
    PostFinished(PostFinished),
}

#[derive(Resource)]
pub struct TaskQueue {
    sender: Sender<TaskResult>,
    receiver: Mutex<Receiver<TaskResult>>,
}

impl Default for TaskQueue {
    fn default() -> Self {
        let (sender, receiver) = channel();
        Self {
            sender,
            receiver: Mutex::new(receiver),
        }
    }
}

impl TaskQueue {
    pub fn send(&self, result: TaskResult) {
        let _ = self.sender.send(result);
    }

    pub fn try_recv(&self) -> Option<TaskResult> {
        self.receiver.lock().ok()?.try_recv().ok()
    }

    pub fn open_url(&self, url: String) {
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let message = match open_browser(&url) {
                Ok(()) => format!("Opened {url}"),
                Err(error) => format!("Could not open browser: {error}"),
            };
            let _ = sender.send(TaskResult::Status(message));
        });
    }

    pub fn copy_and_open(&self, request: CopyRequest) {
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let copied = copy_to_clipboard(&request.text);
            let opened = open_browser(&request.url);
            let message = match (copied, opened) {
                (Ok(()), Ok(())) => {
                    format!(
                        "Copied judgment comment to clipboard and opened {}",
                        request.url
                    )
                }
                (Ok(()), Err(error)) => {
                    format!("Copied judgment comment to clipboard; could not open browser: {error}")
                }
                (Err(error), Ok(())) => {
                    format!("Opened {}; clipboard copy failed: {error}", request.url)
                }
                (Err(copy_error), Err(open_error)) => format!(
                    "Clipboard copy failed: {copy_error}; could not open browser: {open_error}"
                ),
            };
            let _ = sender.send(TaskResult::Status(message));
        });
    }

    pub fn post_comment(&self, request: PostRequest, url: String) {
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = match ApiCredentials::from_default_config(&request.host) {
                Ok(credentials) => {
                    let client = OpenQaClient::new(&request.host)
                        .map(|client| client.with_credentials(credentials));
                    match client {
                        Ok(client) => match client.upsert_comment(
                            request.job_id,
                            &request.text,
                            request.existing_id,
                        ) {
                            Ok(posted) => PostResult::Posted {
                                id: posted.id,
                                updated: posted.updated,
                            },
                            Err(error) => classify_error(error),
                        },
                        Err(error) => classify_error(error),
                    }
                }
                Err(error) => classify_error(error),
            };
            let _ = sender.send(TaskResult::PostFinished(PostFinished {
                host: request.host,
                player: request.player,
                job_id: request.job_id,
                comment: request.text,
                url,
                result,
            }));
        });
    }
}

fn classify_error(error: Error) -> PostResult {
    match error {
        Error::MissingCredentials { .. } => PostResult::MissingCredentials,
        other => PostResult::Failed(other.to_string()),
    }
}

fn copy_to_clipboard(text: &str) -> Result<(), String> {
    const COMMANDS: [(&str, &[&str]); 2] =
        [("wl-copy", &[]), ("xclip", &["-selection", "clipboard"])];
    let mut last_error = String::from("no clipboard command available");
    for (command, args) in COMMANDS {
        let spawned = Command::new(command)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = spawned else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        match child.wait() {
            Ok(status) if status.success() => return Ok(()),
            Ok(status) => last_error = format!("{command} exited with {status}"),
            Err(error) => last_error = format!("{command} failed: {error}"),
        }
    }
    Err(last_error)
}

fn open_browser(url: &str) -> Result<(), String> {
    Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub fn dispatch_requests(tasks: Res<TaskQueue>, config: Res<Config>, mut state: ResMut<UiState>) {
    if let Some(copy) = state.pending_copy.take()
        && config.interactive
    {
        tasks.copy_and_open(copy);
    }
    if let Some(post) = state.pending_post.take() {
        let allowed = config.interactive
            && config.persist
            && config
                .post_host
                .as_deref()
                .map(str::trim)
                .is_some_and(|host| !host.is_empty() && host == post.host);
        if allowed {
            let url = crate::model::job_url(&config.host, post.job_id);
            tasks.post_comment(post, url);
        } else {
            state.post_in_flight = false;
            state.status = "Posting disabled.".to_string();
            state.dirty = true;
        }
    }
}

pub fn poll_tasks(tasks: Res<TaskQueue>, config: Res<Config>, mut state: ResMut<UiState>) {
    while let Some(result) = tasks.try_recv() {
        match result {
            TaskResult::Status(message) => {
                state.status = message;
                state.dirty = true;
            }
            TaskResult::PostFinished(finished) => {
                if let Some(copy) = apply_post_result(finished, &config, &mut state) {
                    tasks.copy_and_open(copy);
                }
                state.dirty = true;
            }
        }
    }
}

pub fn ensure_post_available(config: &Config) -> bool {
    config.persist && post_host_configured(config.post_host.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::MinimalPlugins;
    use clap::Parser;

    use crate::cli::Args;
    use crate::state::UiState;

    #[test]
    fn dispatch_blocks_posts_without_post_host_or_persist() {
        let args = Args::try_parse_from(["control-room-game", "--demo"]).expect("args");
        let config = Config::from_args(&args, "alice".to_string());
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TaskQueue::default())
            .insert_resource(config)
            .insert_resource(UiState {
                pending_post: Some(PostRequest {
                    host: "http://localhost:9999".to_string(),
                    job_id: 42,
                    player: "alice".to_string(),
                    text: "comment".to_string(),
                    existing_id: None,
                }),
                post_in_flight: true,
                ..UiState::default()
            })
            .add_systems(Update, dispatch_requests);
        app.update();
        let state = app.world().resource::<UiState>();
        assert!(state.pending_post.is_none());
        assert!(!state.post_in_flight);
        assert!(state.status.contains("Posting disabled"));
        assert!(app.world().resource::<TaskQueue>().try_recv().is_none());
    }

    #[test]
    fn post_availability_requires_persist_and_host() {
        let mut args = Args::try_parse_from(["control-room-game"]).expect("args");
        let mut config = Config::from_args(&args, "alice".to_string());
        assert!(!ensure_post_available(&config));
        config.post_host = Some("http://localhost:9999".to_string());
        assert!(ensure_post_available(&config));
        args.demo = true;
        let demo = Config::from_args(&args, "alice".to_string());
        assert!(!ensure_post_available(&demo));
    }
}
