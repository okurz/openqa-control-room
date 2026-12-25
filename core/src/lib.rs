pub mod audio;
pub mod client;
pub mod comment;
pub mod error;
pub mod export;
pub mod judgment;
pub mod paths;
pub mod posting;
pub mod progression;
pub mod report;
pub mod snapshot;
pub mod taxonomy;

pub use audio::{
    AudioBuffer, AudioExport, AudioLevels, AudioSettings, SoundEffect, audio_settings_path,
    export_audio, synthesize_effect, synthesize_music,
};
pub use client::{
    ApiCredentials, HistoryJob, JobSummary, OpenQaClient, PostedComment, request_signature,
    split_host,
};
pub use comment::{
    CONTROL_ROOM_HEADER, CONTROL_ROOM_MARKER, FilteredComments, HiddenComment, JobComment,
    LLM_MARKER, LlmComment, filter_comments_for_player, is_control_room_comment, is_llm_comment,
    parse_llm_comment, parse_published_judgment, render_judgment_comment, sanitize_note,
};
pub use error::Error;
pub use export::{AuditedDataset, Conflict, ExportResult, export_agreed_judgments};
pub use judgment::{
    CauseRating, EvidenceMark, GateRating, Judgment, JudgmentSession,
    POINTS_COMPLETED_AND_EVIDENCED, Phase, Rating, ReasonRating, SessionError, append_judgment,
    load_judgments, load_judgments_lenient, score,
};
pub use paths::{
    APP_DIR_NAME, LOCAL_DATA_DIR, default_data_dir, default_data_dir_from, resolve_data_dir,
    resolve_judgments_path,
};
pub use posting::{
    CommentIds, CredentialSource, DEFAULT_POST_INTERVAL_SECONDS, EXAMPLE_POST_COMMENT,
    MAX_OUTBOX_ENTRIES, OUTBOX_BACKOFF_BASE_SECONDS, OUTBOX_BACKOFF_MAX_SECONDS, OutboxEntry,
    POSTING_CONSENT_VERSION, PendingPost, PostOptions, PostOutbox, PostTransport, Poster,
    PostingSettings, PostingTools, comments_sidecar_path, credential_source,
    credential_source_for_host, credential_source_from, default_client_conf_path,
    default_client_conf_path_from, env_credentials, env_credentials_from, existing_judgment_posts,
    find_in_path, find_on_path, outbox_backoff_seconds, outbox_path, posting_settings_path,
    resolve_credentials_from, resolve_transport, unix_now,
};
pub use progression::{
    AGREEMENT_NOTE, Achievement, AchievementId, JobComparison, JobContext, LeaderboardRow,
    PlayerComparison, ProgressReport, ScoreBreakdown, compare_job, compare_jobs, evaluate_progress,
    leaderboard, module_name_from_screenshot, published_judgments_from_comments, rank_title,
};
pub use report::{
    MAX_REPORT_NOTE_CHARS, MAX_REPORT_SUMMARY_CHARS, ReportActionKind, ReportContext,
    product_bug_report_url, report_actions_for_judgment, test_issue_report_url,
};
pub use snapshot::{
    AUTOINST_LOG_FILE, FailingModule, FetchOptions, FetchSummary, NeedleArea, NeedleCandidate,
    Snapshot, StepDetail, TimelineModule, compute_novelty, failure_excerpt, failure_excerpt_any,
    fetch_snapshots, load_snapshot, load_snapshots, load_snapshots_lenient, refresh_snapshots,
    sanitize_filename, strip_ansi, tail_excerpt,
};
pub use taxonomy::{
    Cause, DEFINITIONS_VERSION, Evidence, MissingReason, Novelty, ProductDefect, QUESTIONS,
    Question, Severity, derive_product_defect,
};
