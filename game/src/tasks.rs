use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

use bevy::prelude::*;
use ocr_core::{
    ApiCredentials, Error, JobComment, OpenQaClient, PostOptions, PostTransport, Poster,
    published_judgments_from_comments, unix_now,
};

use crate::cli::Config;
use crate::model::post_host_configured;
use crate::state::{
    CopyRequest, UiState, apply_post_result, effective_auto_host, queue_next_auto_post,
    update_progression,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostRequest {
    pub host: String,
    pub job_id: u64,
    pub player: String,
    pub text: String,
    pub existing_id: Option<u64>,
    pub transport: PostTransport,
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
pub struct CommentRefreshRequest {
    pub host: String,
    pub jobs: Vec<(u64, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentFetchResult {
    pub job_id: u64,
    pub test_name: String,
    pub comments: Result<Vec<JobComment>, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentRefreshFinished {
    pub host: String,
    pub results: Vec<CommentFetchResult>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskResult {
    Status(String),
    PostFinished(PostFinished),
    CommentsFinished(CommentRefreshFinished),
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

    pub fn refresh_comments(&self, request: CommentRefreshRequest) {
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let client =
                ApiCredentials::from_default_config(&request.host).and_then(|credentials| {
                    OpenQaClient::new(&request.host)
                        .map(|client| client.with_credentials(credentials))
                });
            let results = match client {
                Ok(client) => request
                    .jobs
                    .iter()
                    .map(|(job_id, test_name)| CommentFetchResult {
                        job_id: *job_id,
                        test_name: test_name.clone(),
                        comments: client
                            .fetch_comments(*job_id)
                            .map_err(|error| error.to_string()),
                    })
                    .collect(),
                Err(error) => request
                    .jobs
                    .iter()
                    .map(|(job_id, test_name)| CommentFetchResult {
                        job_id: *job_id,
                        test_name: test_name.clone(),
                        comments: Err(error.to_string()),
                    })
                    .collect(),
            };
            let _ = sender.send(TaskResult::CommentsFinished(CommentRefreshFinished {
                host: request.host,
                results,
            }));
        });
    }

    pub fn post_comment(&self, request: PostRequest, url: String) {
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = match PostOptions::for_host(&request.host) {
                Ok(mut options) => {
                    options.transport = Some(request.transport);
                    let poster = Poster::new(options);
                    match poster.post_text(request.job_id, &request.text, request.existing_id) {
                        Ok(posted) => PostResult::Posted {
                            id: posted.id,
                            updated: posted.updated,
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
    if state.pending_comments_refresh {
        state.pending_comments_refresh = false;
        if !config.interactive {
            state.comments_refresh_in_flight = false;
            state.status = "Comment refresh disabled in screenshot mode.".to_string();
        } else {
            let mut jobs: Vec<(u64, String)> = Vec::new();
            for judgment in &state.local_judgments {
                if judgment.player == config.player
                    && !jobs.iter().any(|(job_id, _)| *job_id == judgment.job_id)
                {
                    jobs.push((judgment.job_id, judgment.test_name.clone()));
                }
            }
            if jobs.is_empty() {
                state.comments_refresh_in_flight = false;
                state.status = "Judge a job before refreshing others' comments.".to_string();
            } else {
                state.comments_refresh_in_flight = true;
                tasks.refresh_comments(CommentRefreshRequest {
                    host: config.host.clone(),
                    jobs,
                });
            }
        }
        state.dirty = true;
    }
    if state.pending_post.is_none() && !state.post_in_flight {
        queue_next_auto_post(&config, &mut state, unix_now());
    }
    if let Some(post) = state.pending_post.take() {
        if post_dispatch_allowed(&config, &state, &post.host) {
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
            TaskResult::CommentsFinished(finished) => {
                apply_comment_refresh(finished, &config, &mut state);
            }
        }
    }
}

pub fn apply_comment_refresh(
    finished: CommentRefreshFinished,
    config: &Config,
    state: &mut UiState,
) {
    state.comments_refresh_in_flight = false;
    let mut warnings = Vec::new();
    let mut updated = 0;
    for result in finished.results {
        match result.comments {
            Ok(comments) => {
                let judged = state.local_judgments.iter().any(|judgment| {
                    judgment.player == config.player && judgment.job_id == result.job_id
                });
                let parsed = published_judgments_from_comments(
                    result.job_id,
                    &result.test_name,
                    &comments,
                    &config.player,
                    judged,
                );
                state
                    .refreshed_judgments
                    .retain(|judgment| judgment.job_id != result.job_id);
                state.refreshed_judgments.extend(parsed);
                updated += 1;
            }
            Err(error) => warnings.push(format!("job #{}: {error}", result.job_id)),
        }
    }
    update_progression(config, state, false);
    state.status = if warnings.is_empty() {
        format!(
            "Refreshed published comments for {updated} judged job(s) from {}.",
            finished.host
        )
    } else {
        format!(
            "Refreshed {updated} job(s) with warnings: {}",
            warnings.join("; ")
        )
    };
    state.dirty = true;
}

pub fn ensure_post_available(config: &Config) -> bool {
    config.posting_allowed() && post_host_configured(config.post_host.as_deref())
}

pub fn post_dispatch_allowed(config: &Config, state: &UiState, host: &str) -> bool {
    if !config.interactive || !config.posting_allowed() {
        return false;
    }
    let normalized = host.trim().trim_end_matches('/');
    let manual_host = config
        .post_host
        .as_deref()
        .map(str::trim)
        .filter(|candidate| !candidate.is_empty());
    let manual_matches =
        manual_host.is_some_and(|candidate| candidate.trim_end_matches('/') == normalized);
    let auto_matches = effective_auto_host(config, state)
        .is_some_and(|candidate| candidate.trim_end_matches('/') == normalized);
    manual_matches || auto_matches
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
                    transport: PostTransport::Builtin,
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
    fn comment_refresh_parses_only_judged_visible_published_comments() {
        use ocr_core::{
            Cause, CauseRating, Evidence, GateRating, Judgment, ReasonRating, Severity,
        };
        let args = Args::try_parse_from(["control-room-game", "--demo"]).expect("args");
        let config = Config::from_args(&args, "alice".to_string());
        let mut state = UiState::default();
        let local = Judgment {
            job_id: 10,
            test_name: "test@64".to_string(),
            player: "alice".to_string(),
            definitions_version: "1".to_string(),
            blind_cause: Cause::Test,
            cause: Cause::Test,
            evidence: Evidence::Decisive,
            evidence_mark: None,
            missing_reason: None,
            severity: Severity::NonCritical,
            cause_rating: CauseRating::Agree,
            bisect: GateRating::Right,
            restart: GateRating::Wrong,
            reasons: ReasonRating::Grounded,
            note: None,
        };
        state.local_judgments.push(local);
        let comment = JobComment {
            id: 1,
            user_name: "bob".to_string(),
            text: "**Control Room judgment** v1\n\n- cause: test · evidence: decisive · product defect: no · severity: non-critical\n- llm: classification agree · BISECT right · Restart wrong · reasons grounded\n- definitions: 1 · note: none\n\nflag:verbatim".to_string(),
            created: None,
            updated: None,
        };
        let hidden = JobComment {
            id: 2,
            user_name: "carol".to_string(),
            text: comment.text.clone(),
            created: None,
            updated: None,
        };
        apply_comment_refresh(
            CommentRefreshFinished {
                host: "https://example.test".to_string(),
                results: vec![
                    CommentFetchResult {
                        job_id: 10,
                        test_name: "test@64".to_string(),
                        comments: Ok(vec![comment]),
                    },
                    CommentFetchResult {
                        job_id: 11,
                        test_name: "other".to_string(),
                        comments: Ok(vec![hidden]),
                    },
                    CommentFetchResult {
                        job_id: 12,
                        test_name: "bad".to_string(),
                        comments: Err("network down".to_string()),
                    },
                ],
            },
            &config,
            &mut state,
        );
        assert_eq!(state.refreshed_judgments.len(), 1);
        assert_eq!(state.refreshed_judgments[0].player, "bob");
        assert_eq!(state.refreshed_judgments[0].job_id, 10);
        assert!(state.status.contains("warnings"));
        assert!(state.status.contains("network down"));
        assert!(!state.comments_refresh_in_flight);
    }

    #[test]
    fn post_dispatch_allows_only_configured_manual_or_auto_hosts() {
        let mut args = Args::try_parse_from([
            "control-room-game",
            "--post-host",
            "http://manual.test/",
            "--auto-post",
            "http://auto.test/",
        ])
        .expect("args");
        let config = Config::from_args(&args, "alice".to_string());
        let state = UiState::default();
        assert!(post_dispatch_allowed(&config, &state, "http://manual.test"));
        assert!(post_dispatch_allowed(&config, &state, "http://auto.test"));
        assert!(!post_dispatch_allowed(&config, &state, "http://other.test"));
        args.demo = true;
        let demo = Config::from_args(&args, "alice".to_string());
        assert!(!post_dispatch_allowed(&demo, &state, "http://auto.test"));
        args.demo = false;
        args.benchmark = Some(0.5);
        let benchmark = Config::from_args(&args, "alice".to_string());
        assert!(!post_dispatch_allowed(
            &benchmark,
            &state,
            "http://auto.test"
        ));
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
