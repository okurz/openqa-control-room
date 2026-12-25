use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ocr_core::{
    AudioSettings, Cause, CauseRating, Evidence, EvidenceMark, GateRating, JobComparison,
    JobContext, Judgment, JudgmentSession, LeaderboardRow, LlmComment, MissingReason, Phase,
    PostOutbox, PostingSettings, ProgressReport, ReasonRating, Severity, SoundEffect,
    append_judgment, audio_settings_path, compare_jobs, evaluate_progress, leaderboard,
    load_judgments_lenient, outbox_path, posting_settings_path, rank_title,
    render_judgment_comment,
};
use serde::{Deserialize, Serialize};

use crate::assets::{JobData, Jobs};
use crate::cli::{Config, ViewKind};
use crate::model::{
    CauseChoice, CommentIds, MachineOutcome, RatingDraft, cause_choices, comments_sidecar_path,
    cycle_index, cycle_reason, existing_job_defects, failing_screenshot_index,
    first_failed_step_index, flip_gate, job_url, letterbox_rect_f32, log_evidence_mark,
    outcome_from_judgment, pop_note_char, post_host_configured, push_note_char, timeline_modules,
    timeline_steps,
};
use crate::tasks::{PostFinished, PostRequest, PostResult, TaskQueue};

pub const MAX_IMPORTED_JUDGMENTS: usize = 2048;
pub const MAX_IMPORT_FILE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneKind {
    Logs,
    Timeline,
    Steps,
    Facts,
    Reveal,
    Comment,
    DossierLeft,
    DossierRight,
}

#[derive(Debug, Clone)]
pub struct InspectState {
    pub job: usize,
    pub screenshot: usize,
    pub show_needle: bool,
    pub log_source: usize,
    pub module: usize,
    pub step: usize,
    pub log_scroll: Option<f32>,
    pub log_jump_line: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
pub struct DragState {
    pub start: (f32, f32),
    pub distance: (f32, f32),
    pub size: (f32, f32),
}

pub struct CompleteState {
    pub judgment: Judgment,
    pub comment: String,
    pub send_confirm: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyRequest {
    pub text: String,
    pub url: String,
}

pub struct JudgeState {
    pub job: usize,
    pub session: JudgmentSession,
    pub screenshot: usize,
    pub show_needle: bool,
    pub log_source: usize,
    pub module: usize,
    pub step: usize,
    pub log_scroll: Option<f32>,
    pub log_jump_line: Option<u32>,
    pub log_anchor: Option<u32>,
    pub log_focus: Option<u32>,
    pub pending_mark: Option<EvidenceMark>,
    pub drag: Option<DragState>,
    pub revealed: Option<LlmComment>,
    pub rating: RatingDraft,
    pub complete: Option<CompleteState>,
    pub error: Option<String>,
}

impl JudgeState {
    pub(super) fn new(
        job: usize,
        session: JudgmentSession,
        screenshot: usize,
        show_needle: bool,
        log_source: usize,
        module: usize,
        step: usize,
    ) -> Self {
        Self {
            job,
            session,
            screenshot,
            show_needle,
            log_source,
            module,
            step,
            log_scroll: None,
            log_jump_line: None,
            log_anchor: None,
            log_focus: None,
            pending_mark: None,
            drag: None,
            revealed: None,
            rating: RatingDraft::default(),
            complete: None,
            error: None,
        }
    }
}

#[allow(clippy::large_enum_variant)]
#[derive(Default)]
pub enum Overlay {
    #[default]
    None,
    Inspect(InspectState),
    Judge(JudgeState),
    Dossier,
    PostSettings {
        prompt: bool,
    },
}

#[derive(Debug, Clone)]
pub enum UiAction {
    CloseOverlay,
    OpenInspect(usize),
    StartJudging,
    Skip,
    CycleScreenshot(i32),
    StepBy(i32),
    ModuleBy(i32),
    SelectStep(usize),
    SelectModule(usize),
    LogToTop,
    ToggleNeedle,
    CycleLogSource,
    ToggleMute,
    AdjustMusic(f32),
    AdjustEffects(f32),
    OpenJobUrl,
    AnswerQuestion(bool),
    SelectLogLine(u32),
    ConfirmEvidence,
    ClearEvidence,
    DragStart { pos: (f32, f32), size: (f32, f32) },
    DragUpdate { distance: (f32, f32) },
    DragEnd { size: (f32, f32) },
    ChooseMissing(MissingReason),
    ChooseSeverity(Severity),
    Reveal,
    ChooseCause(CauseChoice),
    CycleCause,
    ToggleBisect,
    ToggleRestart,
    SetBisect(GateRating),
    SetRestart(GateRating),
    CycleReasons,
    SetReasons(ReasonRating),
    ToggleNote,
    NoteInput(String),
    NoteBackspace,
    SubmitRating,
    CopyAndOpen,
    RequestPost,
    CancelPost,
    ConfirmPost,
    ToggleDossier,
    RefreshComments,
    OpenPostSettings,
    EnableAutoPost,
    DisableAutoPost,
    ReportProductBug,
    ReportTestIssue,
}
#[derive(Resource)]
pub struct UiState {
    pub overlay: Overlay,
    pub outcomes: Vec<MachineOutcome>,
    pub score: u32,
    pub cases_left: usize,
    pub dirty: bool,
    pub status: String,
    pub target_job: Option<usize>,
    pub comment_ids: CommentIds,
    pub hovered_pane: Option<PaneKind>,
    pub pending_copy: Option<CopyRequest>,
    pub pending_post: Option<PostRequest>,
    pub post_in_flight: bool,
    pub progress: ProgressStore,
    pub comment_ids_writable: bool,
    pub audio_settings: AudioSettings,
    pub audio_settings_path: PathBuf,
    pub audio_settings_writable: bool,
    pub pending_sounds: Vec<SoundEffect>,
    pub local_judgments: Vec<Judgment>,
    pub imported_judgments: Vec<Judgment>,
    pub refreshed_judgments: Vec<Judgment>,
    pub contexts: BTreeMap<u64, JobContext>,
    pub published_jobs: BTreeSet<u64>,
    pub progression: ProgressReport,
    pub leaderboard: Vec<LeaderboardRow>,
    pub comparisons: Vec<JobComparison>,
    pub pending_comments_refresh: bool,
    pub comments_refresh_in_flight: bool,
    pub posting_settings: PostingSettings,
    pub posting_settings_path: PathBuf,
    pub posting_settings_writable: bool,
    pub outbox: PostOutbox,
    pub outbox_path: PathBuf,
    pub outbox_writable: bool,
    pub auto_post_session_off: bool,
    pub post_settings_return: Option<Box<Overlay>>,
    pub toast_message: String,
    pub toast_seconds: f32,
    pub dossier_return: Option<Box<Overlay>>,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            overlay: Overlay::None,
            outcomes: Vec::new(),
            score: 0,
            cases_left: 0,
            dirty: true,
            status: String::new(),
            target_job: None,
            comment_ids: CommentIds::default(),
            hovered_pane: None,
            pending_copy: None,
            pending_post: None,
            post_in_flight: false,
            progress: ProgressStore::default(),
            comment_ids_writable: true,
            audio_settings: AudioSettings::default(),
            audio_settings_path: PathBuf::new(),
            audio_settings_writable: true,
            pending_sounds: Vec::new(),
            local_judgments: Vec::new(),
            imported_judgments: Vec::new(),
            refreshed_judgments: Vec::new(),
            contexts: BTreeMap::new(),
            published_jobs: BTreeSet::new(),
            progression: empty_progress(),
            leaderboard: Vec::new(),
            comparisons: Vec::new(),
            pending_comments_refresh: false,
            comments_refresh_in_flight: false,
            posting_settings: PostingSettings::default(),
            posting_settings_path: PathBuf::new(),
            posting_settings_writable: true,
            outbox: PostOutbox::default(),
            outbox_path: PathBuf::new(),
            outbox_writable: true,
            auto_post_session_off: false,
            post_settings_return: None,
            toast_message: String::new(),
            toast_seconds: 0.0,
            dossier_return: None,
        }
    }
}

fn empty_progress() -> ProgressReport {
    ProgressReport {
        score: ocr_core::ScoreBreakdown::default(),
        personal_highscore: 0,
        cases: 0,
        rank: rank_title(0).to_string(),
        next_rank: ocr_core::progression::next_rank(0).map(|(title, _)| title.to_string()),
        points_to_next_rank: ocr_core::progression::next_rank(0).map(|(_, points)| points),
        achievements: Vec::new(),
    }
}

pub fn update_progression(config: &Config, state: &mut UiState, notify: bool) {
    let previous: Vec<&'static str> = state
        .progression
        .achievements
        .iter()
        .filter(|achievement| achievement.earned)
        .map(|achievement| achievement.id.id())
        .collect();
    let mut combined = state.local_judgments.clone();
    combined.extend(state.imported_judgments.iter().cloned());
    combined.extend(state.refreshed_judgments.iter().cloned());
    let report = evaluate_progress(
        &combined,
        &combined,
        &config.player,
        &state.contexts,
        &state.published_jobs,
    );
    if notify {
        let new_titles: Vec<&str> = report
            .achievements
            .iter()
            .filter(|achievement| achievement.earned && !previous.contains(&achievement.id.id()))
            .map(|achievement| achievement.title.as_str())
            .collect();
        if let Some(first) = new_titles.first() {
            let extra = new_titles.len().saturating_sub(1);
            state.toast_message = if extra == 0 {
                format!("Achievement unlocked: {first}")
            } else {
                format!("Achievements unlocked: {first} +{extra}")
            };
            state.toast_seconds = 4.5;
            state.pending_sounds.push(SoundEffect::Achievement);
        }
    }
    state.score = report.personal_highscore;
    state.progression = report;
    let mut published_by_player = BTreeMap::new();
    if !state.published_jobs.is_empty() {
        published_by_player.insert(config.player.clone(), state.published_jobs.clone());
    }
    state.leaderboard = leaderboard(&combined, &state.contexts, &published_by_player);
    state.comparisons = compare_jobs(&combined, &config.player);
}

pub fn tick_toast(time: Res<Time>, mut state: ResMut<UiState>) {
    if state.toast_seconds <= 0.0 {
        return;
    }
    state.toast_seconds -= time.delta_secs();
    if state.toast_seconds <= 0.0 {
        state.toast_seconds = 0.0;
        state.toast_message.clear();
        state.dirty = true;
    }
}

fn contexts_for_jobs(jobs: &Jobs) -> BTreeMap<u64, JobContext> {
    jobs.items
        .iter()
        .map(|job| {
            (
                job.snapshot.job_id,
                JobContext {
                    group: job.snapshot.group.clone(),
                    failing_modules: job
                        .snapshot
                        .failing_modules
                        .iter()
                        .map(|module| module.name.clone())
                        .collect(),
                    modules: timeline_modules(&job.snapshot)
                        .iter()
                        .map(|module| module.name.clone())
                        .collect(),
                },
            )
        })
        .collect()
}

pub fn apply_trailer_demo(config: &Config, jobs: &Jobs, state: &mut UiState) {
    state.overlay = Overlay::None;
    state.outcomes = jobs.items.iter().map(|_| MachineOutcome::Fire).collect();
    state.cases_left = jobs.len();
    state.score = 0;
    state.target_job = None;
    state.pending_copy = None;
    state.pending_post = None;
    state.post_in_flight = false;
    state.comment_ids = CommentIds::default();
    state.comment_ids_writable = false;
    state.progress = ProgressStore::default();
    state.audio_settings = AudioSettings::default();
    state.audio_settings_path = PathBuf::new();
    state.audio_settings_writable = false;
    state.pending_sounds.clear();
    state.local_judgments.clear();
    state.imported_judgments.clear();
    state.refreshed_judgments.clear();
    state.published_jobs.clear();
    state.contexts = contexts_for_jobs(jobs);
    state.progression = empty_progress();
    state.leaderboard.clear();
    state.comparisons.clear();
    state.pending_comments_refresh = false;
    state.comments_refresh_in_flight = false;
    state.posting_settings = PostingSettings::default();
    state.posting_settings_path = PathBuf::new();
    state.posting_settings_writable = false;
    state.outbox = PostOutbox::default();
    state.outbox_path = PathBuf::new();
    state.outbox_writable = false;
    state.auto_post_session_off = false;
    state.post_settings_return = None;
    state.toast_message.clear();
    state.toast_seconds = 0.0;
    state.dossier_return = None;
    state.status.clear();

    let target_id = 6425326_u64;
    let mut chosen: Vec<&JobData> = jobs
        .items
        .iter()
        .filter(|job| job.snapshot.job_id == target_id)
        .collect();
    let mut groups: BTreeSet<String> = chosen
        .iter()
        .filter_map(|job| job.snapshot.group.clone())
        .collect();
    for job in &jobs.items {
        if chosen.len() >= 5 {
            break;
        }
        if chosen
            .iter()
            .any(|selected| selected.snapshot.job_id == job.snapshot.job_id)
        {
            continue;
        }
        if groups.len() < 3
            && job
                .snapshot
                .group
                .as_ref()
                .is_some_and(|group| groups.contains(group))
        {
            continue;
        }
        if let Some(group) = &job.snapshot.group {
            groups.insert(group.clone());
        }
        chosen.push(job);
    }
    for job in &jobs.items {
        if chosen.len() >= 5 {
            break;
        }
        if !chosen
            .iter()
            .any(|selected| selected.snapshot.job_id == job.snapshot.job_id)
        {
            chosen.push(job);
        }
    }

    let mut rival_a = None;
    let mut rival_b = None;
    for (index, job) in chosen.iter().enumerate() {
        let snapshot = &job.snapshot;
        let test_name = snapshot
            .test
            .clone()
            .unwrap_or_else(|| snapshot.name.clone());
        let cause = match index % 3 {
            0 => Cause::Test,
            1 => Cause::Product,
            _ => Cause::Infrastructure,
        };
        let blind_cause = if index == 0 {
            snapshot.llm_comment.classification.unwrap_or(cause)
        } else {
            cause
        };
        let (evidence, mark, missing_reason) = match index {
            0 => {
                let modules = timeline_modules(snapshot);
                let passed_module = modules
                    .iter()
                    .find(|module| module.name.contains("resolve_dependency"))
                    .or_else(|| modules.iter().find(|module| module.result != "failed"))
                    .map(|module| module.name.clone())
                    .unwrap_or_else(|| "resolve_dependency_issues".to_string());
                (
                    Evidence::Decisive,
                    Some(EvidenceMark::ScreenshotRegion {
                        screenshot: "screenshots/resolve_dependency_issues-1.png".to_string(),
                        x: 40,
                        y: 30,
                        width: 220,
                        height: 80,
                        module: Some(passed_module),
                        step: Some(1),
                    }),
                    None,
                )
            }
            1 => (
                Evidence::Decisive,
                Some(EvidenceMark::LogLineRange {
                    file: "autoinst-log.txt".to_string(),
                    start_line: 20,
                    end_line: 24,
                }),
                None,
            ),
            2 => (
                Evidence::Decisive,
                Some(EvidenceMark::ScreenshotRegion {
                    screenshot: "screenshots/start_install-3.png".to_string(),
                    x: 120,
                    y: 80,
                    width: 260,
                    height: 100,
                    module: None,
                    step: Some(3),
                }),
                None,
            ),
            3 => (Evidence::Insufficient, None, Some(MissingReason::Unknown)),
            _ => (
                Evidence::Decisive,
                Some(EvidenceMark::ScreenshotRegion {
                    screenshot: "screenshots/step-1.png".to_string(),
                    x: 10,
                    y: 10,
                    width: 80,
                    height: 60,
                    module: None,
                    step: Some(1),
                }),
                None,
            ),
        };
        let judgment = Judgment {
            job_id: snapshot.job_id,
            test_name: test_name.clone(),
            player: config.player.clone(),
            definitions_version: "2".to_string(),
            blind_cause,
            cause,
            evidence,
            evidence_mark: mark.clone(),
            missing_reason,
            severity: if index % 2 == 0 {
                Severity::Critical
            } else {
                Severity::NonCritical
            },
            cause_rating: CauseRating::Agree,
            bisect: GateRating::Right,
            restart: GateRating::Wrong,
            reasons: ReasonRating::Grounded,
            note: Some("Demo dossier evidence".to_string()),
        };
        if index == 0 {
            rival_a = Some(Judgment {
                job_id: snapshot.job_id,
                test_name: test_name.clone(),
                player: "Agent Nova".to_string(),
                definitions_version: "2".to_string(),
                blind_cause,
                cause,
                evidence,
                evidence_mark: mark,
                missing_reason: None,
                severity: Severity::NonCritical,
                cause_rating: CauseRating::Agree,
                bisect: GateRating::Right,
                restart: GateRating::Wrong,
                reasons: ReasonRating::Grounded,
                note: None,
            });
            rival_b = Some(Judgment {
                job_id: snapshot.job_id,
                test_name,
                player: "Agent Cipher".to_string(),
                definitions_version: "2".to_string(),
                blind_cause: Cause::Product,
                cause: Cause::Product,
                evidence: Evidence::Decisive,
                evidence_mark: None,
                missing_reason: None,
                severity: Severity::Critical,
                cause_rating: CauseRating::Agree,
                bisect: GateRating::Right,
                restart: GateRating::Right,
                reasons: ReasonRating::MissedCause,
                note: None,
            });
        }
        state.local_judgments.push(judgment);
    }
    if let Some(job) = chosen.first() {
        state.published_jobs.insert(job.snapshot.job_id);
    }
    state.imported_judgments.extend(rival_a);
    state.imported_judgments.extend(rival_b);
    update_progression(config, state, false);
    state.status.clear();
    state.dirty = true;
}

fn fetch_hint(data_dir: &Path) -> String {
    if data_dir == ocr_core::default_data_dir() {
        return "run `control-room fetch` first".to_string();
    }
    format!(
        "run `control-room fetch --data {}` first",
        data_dir.display()
    )
}

pub fn snapshot_load_failure_status(data_dir: &Path, error: &str) -> String {
    format!(
        "Failed to load snapshots from {}: {error}. To fetch snapshots, {}.",
        data_dir.display(),
        fetch_hint(data_dir)
    )
}

pub fn initialize_state(config: &Config, jobs: &Jobs, state: &mut UiState) {
    if config.record_mode() {
        apply_trailer_demo(config, jobs, state);
        return;
    }
    let mut warnings = Vec::new();
    let judgments = match load_judgments_lenient(&config.judgments_path) {
        Ok((judgments, judgment_warnings)) => {
            warnings.extend(judgment_warnings);
            judgments
        }
        Err(error) => {
            warnings.push(format!("Warning: could not read judgments: {error}"));
            Vec::new()
        }
    };
    let defects = existing_job_defects(&judgments, &config.player);
    state.outcomes = jobs
        .items
        .iter()
        .map(|job| {
            defects
                .get(&job.snapshot.job_id)
                .map(|&defect| MachineOutcome::from_product_defect(defect))
                .unwrap_or(MachineOutcome::Fire)
        })
        .collect();
    let judged = state
        .outcomes
        .iter()
        .filter(|outcome| **outcome != MachineOutcome::Fire)
        .count();
    state.cases_left = jobs.len().saturating_sub(judged);
    match CommentIds::load(&comments_sidecar_path(&config.judgments_path)) {
        Ok(ids) => {
            state.comment_ids = ids;
            state.comment_ids_writable = true;
        }
        Err(error) => {
            state.comment_ids = CommentIds::default();
            state.comment_ids_writable = false;
            warnings.push(format!(
                "Warning: could not read comment id sidecar: {error}"
            ));
        }
    }
    match ProgressStore::load(&progress_sidecar_path(&config.judgments_path)) {
        Ok(progress) => state.progress = progress,
        Err(error) => {
            state.progress = ProgressStore::default();
            warnings.push(format!("Warning: could not read progress state: {error}"));
        }
    }
    let job_ids: BTreeSet<u64> = jobs.items.iter().map(|job| job.snapshot.job_id).collect();
    state.progress.retain_jobs(&job_ids);
    let audio_path = audio_settings_path(&config.judgments_path);
    match AudioSettings::load(&audio_path) {
        Ok(settings) => {
            state.audio_settings = settings;
            state.audio_settings_writable = true;
        }
        Err(error) => {
            state.audio_settings = AudioSettings::default();
            state.audio_settings_writable = false;
            warnings.push(format!("Warning: could not read audio settings: {error}"));
        }
    }
    state.audio_settings_path = audio_path;
    let settings_path = posting_settings_path(&config.judgments_path);
    let outbox_file_path = outbox_path(&config.judgments_path);
    if config.posting_allowed() {
        match PostingSettings::load(&settings_path) {
            Ok(settings) => {
                state.posting_settings = settings;
                state.posting_settings_writable = true;
            }
            Err(error) => {
                state.posting_settings = PostingSettings::default();
                state.posting_settings_writable = false;
                warnings.push(format!("Warning: could not read posting settings: {error}"));
            }
        }
        match PostOutbox::load(&outbox_file_path) {
            Ok(outbox) => {
                state.outbox = outbox;
                state.outbox_writable = true;
            }
            Err(error) => {
                state.outbox = PostOutbox::default();
                state.outbox_writable = false;
                warnings.push(format!("Warning: could not read posting outbox: {error}"));
            }
        }
    } else {
        state.posting_settings = PostingSettings::default();
        state.posting_settings_writable = false;
        state.outbox = PostOutbox::default();
        state.outbox_writable = false;
    }
    state.posting_settings_path = settings_path;
    state.outbox_path = outbox_file_path;
    state.auto_post_session_off = false;
    state.local_judgments = judgments.clone();
    state.imported_judgments.clear();
    state.refreshed_judgments.clear();
    for import_path in &config.import_paths {
        if !import_path.is_file() {
            warnings.push(format!(
                "Warning: import file not found: {}",
                import_path.display()
            ));
            continue;
        }
        if fs::metadata(import_path)
            .map(|metadata| metadata.len())
            .unwrap_or(0)
            > MAX_IMPORT_FILE_BYTES
        {
            warnings.push(format!(
                "Warning: import file {} exceeds {} bytes; skipped",
                import_path.display(),
                MAX_IMPORT_FILE_BYTES
            ));
            continue;
        }
        match load_judgments_lenient(import_path) {
            Ok((mut imported, import_warnings)) => {
                warnings.extend(import_warnings);
                let remaining =
                    MAX_IMPORTED_JUDGMENTS.saturating_sub(state.imported_judgments.len());
                if imported.len() > remaining {
                    warnings.push(format!(
                        "Warning: import bounded to {MAX_IMPORTED_JUDGMENTS} judgments; skipped {} from {}",
                        imported.len() - remaining,
                        import_path.display()
                    ));
                    imported.truncate(remaining);
                }
                state.imported_judgments.extend(imported);
            }
            Err(error) => warnings.push(format!(
                "Warning: could not import {}: {error}",
                import_path.display()
            )),
        }
    }
    state.contexts = contexts_for_jobs(jobs);
    let published_host = effective_auto_host(config, state)
        .or_else(|| config.post_host.clone())
        .unwrap_or_else(|| config.host.clone());
    state.published_jobs = state.comment_ids.jobs_for(&published_host, &config.player);
    update_progression(config, state, false);
    let mut status = if jobs.is_empty() {
        format!(
            "No failed openQA jobs with LLM investigations found in {}. To fetch snapshots, {}. Player: {}",
            config.data_dir.display(),
            fetch_hint(&config.data_dir),
            config.player
        )
    } else {
        format!(
            "Loaded {} failed jobs. Player: {}",
            jobs.len(),
            config.player
        )
    };
    for warning in warnings {
        status.push(' ');
        status.push_str(&warning);
    }
    state.status = status;
    state.dirty = true;
}

pub fn setup_initial_view(config: &Config, jobs: &Jobs, state: &mut UiState) {
    if !config.screenshot_mode() {
        return;
    }
    state.status.clear();
    state.dirty = true;
    if config.view == ViewKind::Room || jobs.is_empty() {
        return;
    }
    let job = config
        .job
        .and_then(|job_id| jobs.index_of_job_id(job_id))
        .unwrap_or(0);
    let Some(job_data) = jobs.get(job) else {
        return;
    };
    let fallback = initial_selection(job_data);
    let (module, step) =
        configured_selection(job_data, config.module.as_deref(), config.step, fallback);
    let screenshot =
        selected_screenshot(job_data, step).unwrap_or_else(|| initial_screenshot(job_data));
    let explicit_log_jump = if config.module.is_some() || config.step.is_some() {
        selected_step_log_line(job_data, step)
    } else {
        None
    };
    let show_needle = config.view == ViewKind::Needle;
    match config.view {
        ViewKind::Room => {}
        ViewKind::Dossier => {
            state.overlay = Overlay::Dossier;
        }
        ViewKind::Inspect | ViewKind::Needle => {
            state.overlay = Overlay::Inspect(InspectState {
                job,
                screenshot,
                show_needle,
                log_source: 0,
                module,
                step,
                log_scroll: None,
                log_jump_line: explicit_log_jump,
            });
        }
        ViewKind::Question => {
            let session = new_session(config, job_data);
            let mut judge = JudgeState::new(job, session, screenshot, show_needle, 0, module, step);
            judge.log_jump_line = explicit_log_jump;
            state.overlay = Overlay::Judge(judge);
        }
        ViewKind::Marked => {
            let mut session = new_session(config, job_data);
            let _ = session.answer(true);
            let mut judge = JudgeState::new(job, session, screenshot, show_needle, 0, module, step);
            judge.log_jump_line = explicit_log_jump;
            judge.drag = Some(DragState {
                start: (-0.35, -0.25),
                distance: (60.0, 40.0),
                size: (100.0, 100.0),
            });
            state.overlay = Overlay::Judge(judge);
        }
        ViewKind::Reveal | ViewKind::Complete | ViewKind::AutoPostPrompt => {
            let mut session = new_session(config, job_data);
            let (log_file, start_line, end_line) = match job_data.log_sources.first() {
                Some(source) => {
                    let last = source.lines.len().saturating_sub(1);
                    (
                        source.mark_file(),
                        source.original_line(0),
                        source.original_line(last.min(1)),
                    )
                }
                None => ("excerpt:autoinst-log.txt".to_string(), 1, 2),
            };
            let _ = session.answer(true);
            let _ = session.mark_evidence(EvidenceMark::LogLineRange {
                file: log_file,
                start_line,
                end_line,
            });
            let _ = session.choose_severity(Severity::NonCritical);
            let revealed = session.reveal().ok().cloned();
            let mut judge = JudgeState::new(job, session, screenshot, show_needle, 0, module, step);
            judge.revealed = revealed;
            if matches!(config.view, ViewKind::Complete | ViewKind::AutoPostPrompt) {
                let agrees = judge.session.cause_matches_llm() == Some(true);
                let cause = if agrees {
                    CauseChoice::AgreeWithLlm
                } else {
                    CauseChoice::Keep(judge.session.blind_cause().unwrap_or(ocr_core::Cause::Test))
                };
                judge.rating.cause = Some(cause.rating());
                judge.rating.bisect = Some(GateRating::Right);
                judge.rating.restart = Some(GateRating::Wrong);
                judge.rating.reasons = Some(ocr_core::ReasonRating::Grounded);
                judge.rating.note = "Screenshot demo".to_string();
                if let Some(rating) = judge.rating.to_rating()
                    && let Ok(judgment) = judge.session.rate(rating)
                {
                    let comment = render_judgment_comment(&judgment);
                    if let Some(slot) = state.outcomes.get_mut(job) {
                        *slot = outcome_from_judgment(&judgment);
                    }
                    judge.complete = Some(CompleteState {
                        judgment,
                        comment,
                        send_confirm: false,
                    });
                }
            }
            if config.view == ViewKind::AutoPostPrompt {
                state.post_settings_return = Some(Box::new(Overlay::Judge(judge)));
                state.overlay = Overlay::PostSettings { prompt: true };
            } else {
                state.overlay = Overlay::Judge(judge);
            }
        }
    }
}

mod actions;
mod posting;
mod progress;
mod report;
mod session;

pub use actions::handle_action;
use actions::*;
use posting::*;
pub use posting::{
    apply_post_result, consent_host, effective_auto_host, effective_post_transport, persist_outbox,
    prompt_example_comment, queue_next_auto_post,
};
pub use progress::{JobProgress, MAX_PROGRESS_ENTRIES, ProgressStore, progress_sidecar_path};
use report::*;
pub use report::{report_module_step, report_url};
use session::*;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests_primary;
#[cfg(test)]
mod tests_secondary;
