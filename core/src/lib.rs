pub mod audio;
pub mod client;
pub mod comment;
pub mod error;
pub mod export;
pub mod judgment;
pub mod snapshot;
pub mod taxonomy;

pub use audio::{
    AudioBuffer, AudioExport, AudioLevels, AudioSettings, SoundEffect, audio_settings_path,
    export_audio, synthesize_effect, synthesize_music,
};
pub use client::{
    ApiCredentials, HistoryJob, JobSummary, OpenQaClient, PostedComment, request_signature,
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
pub use judgment::{
    CauseRating, EvidenceMark, GateRating, Judgment, JudgmentSession,
    POINTS_COMPLETED_AND_EVIDENCED, Phase, Rating, ReasonRating, SessionError, append_judgment,
    load_judgments, load_judgments_lenient, score,
};
pub use progression::{
    AGREEMENT_NOTE, Achievement, AchievementId, JobComparison, JobContext, LeaderboardRow,
    PlayerComparison, ProgressReport, ScoreBreakdown, compare_job, compare_jobs, evaluate_progress,
    leaderboard, module_name_from_screenshot, published_judgments_from_comments, rank_title,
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
