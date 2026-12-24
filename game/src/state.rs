use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ocr_core::{
    Cause, Evidence, EvidenceMark, GateRating, Judgment, JudgmentSession, LlmComment,
    MissingReason, Phase, ReasonRating, Severity, append_judgment, load_judgments_lenient,
    render_judgment_comment,
};
use serde::{Deserialize, Serialize};

use crate::assets::{JobData, Jobs};
use crate::cli::{Config, ViewKind};
use crate::model::{
    CauseChoice, CommentIds, MachineOutcome, RatingDraft, cause_choices, comments_sidecar_path,
    cycle_index, cycle_reason, existing_job_defects, failing_screenshot_index, flip_gate, job_url,
    letterbox_rect_f32, log_evidence_mark, outcome_from_judgment, pop_note_char,
    post_host_configured, push_note_char, score_for_player,
};
use crate::tasks::{PostFinished, PostRequest, PostResult, TaskQueue};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneKind {
    Logs,
    Steps,
    Facts,
    Reveal,
    Comment,
}

#[derive(Debug, Clone)]
pub struct InspectState {
    pub job: usize,
    pub screenshot: usize,
    pub show_needle: bool,
    pub log_source: usize,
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
    fn new(
        job: usize,
        session: JudgmentSession,
        screenshot: usize,
        show_needle: bool,
        log_source: usize,
    ) -> Self {
        Self {
            job,
            session,
            screenshot,
            show_needle,
            log_source,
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
}

#[derive(Debug, Clone)]
pub enum UiAction {
    CloseOverlay,
    OpenInspect(usize),
    StartJudging,
    Skip,
    CycleScreenshot(i32),
    ToggleNeedle,
    CycleLogSource,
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobProgress {
    pub job_id: u64,
    pub player: String,
    pub blind_cause: Cause,
    pub evidence: Evidence,
    pub evidence_mark: Option<EvidenceMark>,
    pub missing_reason: Option<MissingReason>,
    pub severity: Severity,
    pub screenshot: usize,
    pub show_needle: bool,
    pub log_source: usize,
    #[serde(default)]
    pub rating: RatingDraft,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressStore {
    #[serde(default)]
    entries: BTreeMap<String, JobProgress>,
}

impl ProgressStore {
    fn key(player: &str, job_id: u64) -> String {
        format!("{player}|{job_id}")
    }

    pub fn get(&self, player: &str, job_id: u64) -> Option<&JobProgress> {
        self.entries.get(&Self::key(player, job_id))
    }

    pub fn insert(&mut self, progress: JobProgress) {
        self.entries
            .insert(Self::key(&progress.player, progress.job_id), progress);
    }

    pub fn remove(&mut self, player: &str, job_id: u64) {
        self.entries.remove(&Self::key(player, job_id));
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).map_err(|error| error.to_string()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|error| error.to_string())?;
        fs::write(path, format!("{text}\n")).map_err(|error| error.to_string())
    }
}

pub fn progress_sidecar_path(judgments: &Path) -> PathBuf {
    let mut value = judgments.as_os_str().to_owned();
    value.push(".progress.json");
    PathBuf::from(value)
}

impl JobProgress {
    fn from_judge(job_id: u64, player: &str, judge: &JudgeState) -> Option<Self> {
        judge.revealed.as_ref()?;
        let session = &judge.session;
        Some(Self {
            job_id,
            player: player.to_string(),
            blind_cause: session.blind_cause()?,
            evidence: session.evidence()?,
            evidence_mark: session.evidence_mark(),
            missing_reason: session.missing_reason(),
            severity: session.severity()?,
            screenshot: judge.screenshot,
            show_needle: judge.show_needle,
            log_source: judge.log_source,
            rating: judge.rating.clone(),
        })
    }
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
        }
    }
}

pub fn initialize_state(config: &Config, jobs: &Jobs, state: &mut UiState) {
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
    state.score = score_for_player(&judgments, &config.player);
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
    let mut status = format!(
        "Loaded {} failed jobs. Player: {}",
        jobs.len(),
        config.player
    );
    for warning in warnings {
        status.push(' ');
        status.push_str(&warning);
    }
    state.status = status;
    state.dirty = true;
}

fn initial_screenshot(job_data: &JobData) -> usize {
    failing_screenshot_index(&job_data.snapshot).unwrap_or(0)
}

fn new_session(config: &Config, job_data: &JobData) -> JudgmentSession {
    let snapshot = &job_data.snapshot;
    let test_name = snapshot
        .test
        .clone()
        .unwrap_or_else(|| snapshot.name.clone());
    JudgmentSession::new(
        snapshot.job_id,
        test_name,
        config.player.clone(),
        snapshot.llm_comment.clone(),
    )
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
    let screenshot = initial_screenshot(job_data);
    let show_needle = config.view == ViewKind::Needle;
    match config.view {
        ViewKind::Room => {}
        ViewKind::Inspect | ViewKind::Needle => {
            state.overlay = Overlay::Inspect(InspectState {
                job,
                screenshot,
                show_needle,
                log_source: 0,
            });
        }
        ViewKind::Question => {
            let session = new_session(config, job_data);
            state.overlay =
                Overlay::Judge(JudgeState::new(job, session, screenshot, show_needle, 0));
        }
        ViewKind::Marked => {
            let mut session = new_session(config, job_data);
            let _ = session.answer(true);
            let mut judge = JudgeState::new(job, session, screenshot, show_needle, 0);
            judge.drag = Some(DragState {
                start: (-0.35, -0.25),
                distance: (60.0, 40.0),
                size: (100.0, 100.0),
            });
            state.overlay = Overlay::Judge(judge);
        }
        ViewKind::Reveal | ViewKind::Complete => {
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
            let mut judge = JudgeState::new(job, session, screenshot, show_needle, 0);
            judge.revealed = revealed;
            if config.view == ViewKind::Complete {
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
            state.overlay = Overlay::Judge(judge);
        }
    }
}

pub fn handle_action(
    action: UiAction,
    jobs: &Jobs,
    config: &Config,
    state: &mut UiState,
    tasks: &TaskQueue,
) {
    if !config.interactive {
        return;
    }
    match action {
        UiAction::CloseOverlay => close_overlay(state),
        UiAction::OpenInspect(job) => open_inspect(jobs, state, job),
        UiAction::StartJudging => start_judging(jobs, config, state),
        UiAction::Skip => skip_judging(jobs, state),
        UiAction::CycleScreenshot(delta) => cycle_screenshot(jobs, state, delta),
        UiAction::ToggleNeedle => toggle_needle(state),
        UiAction::CycleLogSource => cycle_log_source(jobs, state),
        UiAction::OpenJobUrl => {
            let job = match &state.overlay {
                Overlay::Inspect(inspect) => Some(inspect.job),
                Overlay::Judge(judge) => Some(judge.job),
                Overlay::None => state.target_job,
            };
            if let Some(index) = job
                && let Some(job_data) = jobs.get(index)
            {
                tasks.open_url(job_url(&config.host, job_data.snapshot.job_id));
            }
        }
        UiAction::AnswerQuestion(yes) => {
            if with_judge(state, |judge| {
                if judge.complete.is_some() {
                    return;
                }
                match judge.session.answer(yes) {
                    Ok(()) => {
                        judge.log_anchor = None;
                        judge.log_focus = None;
                        judge.pending_mark = None;
                        judge.drag = None;
                        judge.error = None;
                    }
                    Err(error) => judge.error = Some(error.to_string()),
                }
            }) {
                state.dirty = true;
            }
        }
        UiAction::SelectLogLine(index) => select_log_line(jobs, state, index),
        UiAction::ConfirmEvidence => confirm_evidence(state),
        UiAction::ClearEvidence => {
            if with_judge(state, |judge| {
                judge.pending_mark = None;
                judge.log_anchor = None;
                judge.log_focus = None;
                judge.drag = None;
                judge.error = None;
            }) {
                state.dirty = true;
            }
        }
        UiAction::DragStart { pos, size } => {
            with_judge(state, |judge| {
                if judge.complete.is_some() || *judge.session.phase() != Phase::MarkEvidence {
                    return;
                }
                judge.drag = Some(DragState {
                    start: pos,
                    distance: (0.0, 0.0),
                    size,
                });
                judge.pending_mark = None;
                judge.log_anchor = None;
                judge.log_focus = None;
                judge.error = None;
            });
        }
        UiAction::DragUpdate { distance } => {
            with_judge(state, |judge| {
                if let Some(drag) = &mut judge.drag {
                    drag.distance = distance;
                }
            });
        }
        UiAction::DragEnd { size } => finish_drag(jobs, state, size),
        UiAction::ChooseMissing(reason) => {
            if with_judge(state, |judge| {
                match judge.session.choose_missing_reason(reason) {
                    Ok(()) => judge.error = None,
                    Err(error) => judge.error = Some(error.to_string()),
                }
            }) {
                state.dirty = true;
            }
        }
        UiAction::ChooseSeverity(severity) => {
            if with_judge(state, |judge| {
                match judge.session.choose_severity(severity) {
                    Ok(()) => judge.error = None,
                    Err(error) => judge.error = Some(error.to_string()),
                }
            }) {
                state.dirty = true;
            }
        }
        UiAction::Reveal => {
            if with_judge(state, |judge| match judge.session.reveal() {
                Ok(llm) => {
                    judge.revealed = Some(llm.clone());
                    judge.error = None;
                }
                Err(error) => judge.error = Some(error.to_string()),
            }) {
                let progress = match &state.overlay {
                    Overlay::Judge(judge) => jobs.get(judge.job).and_then(|job_data| {
                        JobProgress::from_judge(job_data.snapshot.job_id, &config.player, judge)
                    }),
                    _ => None,
                };
                if let Some(progress) = progress {
                    state.progress.insert(progress);
                    persist_progress(config, state);
                }
                state.dirty = true;
            }
        }
        UiAction::ChooseCause(choice) => {
            if with_judge(state, |judge| {
                judge.rating.cause = Some(choice.rating());
                judge.error = None;
            }) {
                state.dirty = true;
            }
        }
        UiAction::CycleCause => {
            if with_judge(state, |judge| {
                let matches = judge.session.cause_matches_llm();
                let blind = judge.session.blind_cause().unwrap_or(ocr_core::Cause::Test);
                let choices = cause_choices(matches, blind);
                let current = choices
                    .iter()
                    .position(|choice| Some(&choice.rating()) == judge.rating.cause.as_ref());
                let next = cycle_index(
                    current.unwrap_or(choices.len().saturating_sub(1)),
                    1,
                    choices.len(),
                );
                if let Some(choice) = choices.get(next) {
                    judge.rating.cause = Some(choice.rating());
                }
            }) {
                state.dirty = true;
            }
        }
        UiAction::ToggleBisect => {
            if with_judge(state, |judge| {
                judge.rating.bisect = Some(flip_gate(judge.rating.bisect));
            }) {
                state.dirty = true;
            }
        }
        UiAction::SetBisect(value) => {
            if with_judge(state, |judge| judge.rating.bisect = Some(value)) {
                state.dirty = true;
            }
        }
        UiAction::ToggleRestart => {
            if with_judge(state, |judge| {
                judge.rating.restart = Some(flip_gate(judge.rating.restart));
            }) {
                state.dirty = true;
            }
        }
        UiAction::SetRestart(value) => {
            if with_judge(state, |judge| judge.rating.restart = Some(value)) {
                state.dirty = true;
            }
        }
        UiAction::CycleReasons => {
            if with_judge(state, |judge| {
                judge.rating.reasons = Some(cycle_reason(judge.rating.reasons));
            }) {
                state.dirty = true;
            }
        }
        UiAction::SetReasons(value) => {
            if with_judge(state, |judge| judge.rating.reasons = Some(value)) {
                state.dirty = true;
            }
        }
        UiAction::ToggleNote => {
            if with_judge(state, |judge| {
                if judge.complete.is_none() {
                    judge.rating.note_editing = !judge.rating.note_editing;
                }
            }) {
                state.dirty = true;
            }
        }
        UiAction::NoteInput(text) => {
            if with_judge(state, |judge| {
                for ch in text.chars() {
                    push_note_char(&mut judge.rating.note, ch);
                }
            }) {
                state.dirty = true;
            }
        }
        UiAction::NoteBackspace => {
            if with_judge(state, |judge| pop_note_char(&mut judge.rating.note)) {
                state.dirty = true;
            }
        }
        UiAction::SubmitRating => submit_rating(config, state),
        UiAction::CopyAndOpen => copy_and_open(config, state),
        UiAction::RequestPost => {
            if config.persist
                && post_host_configured(config.post_host.as_deref())
                && with_judge(state, |judge| {
                    if let Some(complete) = &mut judge.complete {
                        complete.send_confirm = true;
                    }
                })
            {
                state.dirty = true;
            }
        }
        UiAction::CancelPost => {
            if with_judge(state, |judge| {
                if let Some(complete) = &mut judge.complete {
                    complete.send_confirm = false;
                }
            }) {
                state.dirty = true;
            }
        }
        UiAction::ConfirmPost => confirm_post(config, state),
    }
}

fn copy_and_open(config: &Config, state: &mut UiState) {
    let (job_id, text) = match &state.overlay {
        Overlay::Judge(judge) => {
            let Some(complete) = &judge.complete else {
                return;
            };
            (complete.judgment.job_id, complete.comment.clone())
        }
        _ => return,
    };
    let url = job_url(&config.host, job_id);
    state.pending_copy = Some(CopyRequest { text, url });
    state.status = "Copying comment to clipboard and opening job page...".to_string();
    state.dirty = true;
}

fn confirm_post(config: &Config, state: &mut UiState) {
    if !config.persist {
        state.status = "Posting disabled in demo or screenshot mode.".to_string();
        state.dirty = true;
        return;
    }
    let Some(host) = config
        .post_host
        .as_deref()
        .map(str::trim)
        .filter(|host| !host.is_empty())
    else {
        state.status = "Posting disabled: start with --post-host HOST.".to_string();
        state.dirty = true;
        return;
    };
    if state.post_in_flight {
        state.status = "A posting request is already running.".to_string();
        state.dirty = true;
        return;
    }
    let (job_id, text, confirmed) = match &mut state.overlay {
        Overlay::Judge(judge) => {
            let Some(complete) = &mut judge.complete else {
                return;
            };
            let confirmed = complete.send_confirm;
            complete.send_confirm = false;
            (
                complete.judgment.job_id,
                complete.comment.clone(),
                confirmed,
            )
        }
        _ => return,
    };
    if !confirmed {
        state.status = "Posting requires explicit confirmation.".to_string();
        state.dirty = true;
        return;
    }
    let existing_id = state.comment_ids.get(host, &config.player, job_id);
    state.pending_post = Some(PostRequest {
        host: host.to_string(),
        job_id,
        player: config.player.clone(),
        text,
        existing_id,
    });
    state.post_in_flight = true;
    state.status = format!("Posting comment to {host}...");
    state.dirty = true;
}

pub fn apply_post_result(
    finished: PostFinished,
    config: &Config,
    state: &mut UiState,
) -> Option<CopyRequest> {
    state.post_in_flight = false;
    match finished.result {
        PostResult::Posted { id, updated } => {
            state
                .comment_ids
                .set(&finished.host, &finished.player, finished.job_id, id);
            let mut save_note = String::new();
            if config.persist {
                if state.comment_ids_writable {
                    let path = comments_sidecar_path(&config.judgments_path);
                    if let Err(error) = state.comment_ids.save(&path) {
                        save_note = format!(" (could not save comment id: {error})");
                    }
                } else {
                    save_note = " (comment id sidecar unreadable; not overwritten)".to_string();
                }
            }
            state.status = format!(
                "{} comment {id} on {}{save_note}",
                if updated { "Updated" } else { "Posted" },
                finished.host
            );
            None
        }
        PostResult::MissingCredentials => {
            state.status = format!(
                "No API credentials for {} in client.conf; copied comment and opened job page.",
                finished.host
            );
            Some(CopyRequest {
                text: finished.comment,
                url: finished.url,
            })
        }
        PostResult::Failed(message) => {
            state.status = format!("Posting failed: {message}");
            None
        }
    }
}

fn with_judge(state: &mut UiState, action: impl FnOnce(&mut JudgeState)) -> bool {
    if let Overlay::Judge(judge) = &mut state.overlay {
        action(judge);
        true
    } else {
        false
    }
}

fn judge_mut(state: &mut UiState) -> Option<&mut JudgeState> {
    match &mut state.overlay {
        Overlay::Judge(judge) => Some(judge),
        _ => None,
    }
}

fn open_inspect(jobs: &Jobs, state: &mut UiState, job: usize) {
    let Some(job_data) = jobs.get(job) else {
        return;
    };
    let screenshot = initial_screenshot(job_data);
    state.overlay = Overlay::Inspect(InspectState {
        job,
        screenshot,
        show_needle: false,
        log_source: 0,
    });
    state.status.clear();
    state.dirty = true;
}

fn cycle_screenshot(jobs: &Jobs, state: &mut UiState, delta: i32) {
    let changed = match &mut state.overlay {
        Overlay::Inspect(inspect) => {
            let len = jobs
                .get(inspect.job)
                .map(|job| job.screenshots.len())
                .unwrap_or(0);
            inspect.screenshot = cycle_index(inspect.screenshot, delta, len);
            true
        }
        Overlay::Judge(judge) => {
            let len = jobs
                .get(judge.job)
                .map(|job| job.screenshots.len())
                .unwrap_or(0);
            judge.screenshot = cycle_index(judge.screenshot, delta, len);
            judge.drag = None;
            if matches!(
                judge.pending_mark,
                Some(EvidenceMark::ScreenshotRegion { .. })
            ) {
                judge.pending_mark = None;
            }
            true
        }
        Overlay::None => false,
    };
    if changed {
        state.dirty = true;
    }
}

fn toggle_needle(state: &mut UiState) {
    match &mut state.overlay {
        Overlay::Inspect(inspect) => inspect.show_needle = !inspect.show_needle,
        Overlay::Judge(judge) => judge.show_needle = !judge.show_needle,
        Overlay::None => return,
    }
    state.dirty = true;
}

fn cycle_log_source(jobs: &Jobs, state: &mut UiState) {
    match &mut state.overlay {
        Overlay::Inspect(inspect) => {
            let len = jobs
                .get(inspect.job)
                .map(|job| job.log_sources.len())
                .unwrap_or(0);
            inspect.log_source = cycle_index(inspect.log_source, 1, len);
        }
        Overlay::Judge(judge) => {
            let len = jobs
                .get(judge.job)
                .map(|job| job.log_sources.len())
                .unwrap_or(0);
            judge.log_source = cycle_index(judge.log_source, 1, len);
            judge.log_anchor = None;
            judge.log_focus = None;
            if matches!(judge.pending_mark, Some(EvidenceMark::LogLineRange { .. })) {
                judge.pending_mark = None;
            }
        }
        Overlay::None => return,
    }
    state.dirty = true;
}

fn close_overlay(state: &mut UiState) {
    match &state.overlay {
        Overlay::None => {}
        Overlay::Inspect(_) => {
            state.overlay = Overlay::None;
            state.status.clear();
            state.dirty = true;
        }
        Overlay::Judge(judge) => {
            let job = judge.job;
            let screenshot = judge.screenshot;
            let show_needle = judge.show_needle;
            let log_source = judge.log_source;
            let complete = judge.complete.is_some();
            if complete {
                state.overlay = Overlay::None;
                state.status.clear();
            } else {
                state.overlay = Overlay::Inspect(InspectState {
                    job,
                    screenshot,
                    show_needle,
                    log_source,
                });
                state.status = "Left judging without recording a judgment.".to_string();
            }
            state.dirty = true;
        }
    }
}

fn start_judging(jobs: &Jobs, config: &Config, state: &mut UiState) {
    let Overlay::Inspect(inspect) = &state.overlay else {
        return;
    };
    let job = inspect.job;
    let screenshot = inspect.screenshot;
    let show_needle = inspect.show_needle;
    let log_source = inspect.log_source;
    if state.outcomes.get(job).copied() != Some(MachineOutcome::Fire) {
        state.status = "This job is already judged by you.".to_string();
        state.dirty = true;
        return;
    }
    let Some(job_data) = jobs.get(job) else {
        return;
    };
    if let Some(progress) = state
        .progress
        .get(&config.player, job_data.snapshot.job_id)
        .cloned()
    {
        match resume_judging(config, job, job_data, progress) {
            Ok(judge) => {
                state.overlay = Overlay::Judge(judge);
                state.status = "Resumed revealed judgment at rating.".to_string();
            }
            Err(error) => {
                state.status = format!(
                    "You already revealed this job but progress could not be restored: {error}"
                );
            }
        }
        state.dirty = true;
        return;
    }
    let session = new_session(config, job_data);
    state.overlay = Overlay::Judge(JudgeState::new(
        job,
        session,
        screenshot,
        show_needle,
        log_source,
    ));
    state.status.clear();
    state.dirty = true;
}

fn resume_judging(
    config: &Config,
    job: usize,
    job_data: &JobData,
    progress: JobProgress,
) -> Result<JudgeState, String> {
    let mut session = new_session(config, job_data);
    if progress.evidence == Evidence::Insufficient {
        for _ in 0..3 {
            session.answer(false).map_err(|error| error.to_string())?;
        }
        let reason = progress
            .missing_reason
            .ok_or_else(|| "missing reason absent".to_string())?;
        session
            .choose_missing_reason(reason)
            .map_err(|error| error.to_string())?;
        session
            .choose_severity(progress.severity)
            .map_err(|error| error.to_string())?;
    } else {
        let cause_index = ocr_core::QUESTIONS
            .iter()
            .position(|question| question.cause == progress.blind_cause)
            .ok_or_else(|| "unknown blind cause".to_string())?;
        for index in 0..3 {
            if index < cause_index {
                session.answer(false).map_err(|error| error.to_string())?;
            } else {
                session.answer(true).map_err(|error| error.to_string())?;
                break;
            }
        }
        let mark = progress
            .evidence_mark
            .clone()
            .ok_or_else(|| "evidence mark absent".to_string())?;
        session
            .mark_evidence(mark)
            .map_err(|error| error.to_string())?;
        session
            .choose_severity(progress.severity)
            .map_err(|error| error.to_string())?;
    }
    session.reveal().map_err(|error| error.to_string())?;
    let mut judge = JudgeState::new(
        job,
        session,
        progress.screenshot,
        progress.show_needle,
        progress.log_source,
    );
    judge.revealed = Some(job_data.snapshot.llm_comment.clone());
    judge.rating = progress.rating;
    Ok(judge)
}

fn persist_progress(config: &Config, state: &mut UiState) {
    if !config.persist {
        return;
    }
    let path = progress_sidecar_path(&config.judgments_path);
    if let Err(error) = state.progress.save(&path) {
        state.status = format!("Could not save progress: {error}");
    }
}

fn skip_judging(jobs: &Jobs, state: &mut UiState) {
    let Overlay::Judge(judge) = &mut state.overlay else {
        return;
    };
    if judge.complete.is_some() {
        return;
    }
    if judge.revealed.is_some() || *judge.session.phase() == Phase::Rating {
        judge.error = Some(
            "Cannot skip after reveal; finish the rating or close to resume later.".to_string(),
        );
        state.dirty = true;
        return;
    }
    if let Err(error) = judge.session.skip() {
        judge.error = Some(error.to_string());
        state.dirty = true;
        return;
    }
    let job = judge.job;
    let screenshot = judge.screenshot;
    let show_needle = judge.show_needle;
    let log_source = judge.log_source;
    let job_id = jobs.get(job).map(|job| job.snapshot.job_id).unwrap_or(0);
    state.overlay = Overlay::Inspect(InspectState {
        job,
        screenshot,
        show_needle,
        log_source,
    });
    state.status = format!("Skipped job #{job_id}: no judgment recorded, fire remains.");
    state.dirty = true;
}

fn select_log_line(jobs: &Jobs, state: &mut UiState, index: u32) {
    let (job, log_source) = match &state.overlay {
        Overlay::Judge(judge) if judge.complete.is_none() => (judge.job, judge.log_source),
        _ => return,
    };
    let Some(job_data) = jobs.get(job) else {
        return;
    };
    let source = job_data.log_sources.get(log_source).cloned();
    let changed = with_judge(state, |judge| {
        if *judge.session.phase() != Phase::MarkEvidence {
            return;
        }
        if judge.log_anchor.is_none() {
            judge.log_anchor = Some(index);
            judge.log_focus = Some(index);
        } else {
            judge.log_focus = Some(index);
        }
        if let (Some(anchor), Some(focus)) = (judge.log_anchor, judge.log_focus) {
            let (file, start_line, end_line) = match &source {
                Some(source) => (
                    source.mark_file(),
                    source.original_line(anchor.saturating_sub(1) as usize),
                    source.original_line(focus.saturating_sub(1) as usize),
                ),
                None => ("excerpt:autoinst-log.txt".to_string(), anchor, focus),
            };
            judge.pending_mark = Some(log_evidence_mark(&file, start_line, end_line));
            judge.error = None;
        }
        judge.drag = None;
    });
    if changed {
        state.dirty = true;
    }
}

fn confirm_evidence(state: &mut UiState) {
    let mark = match &state.overlay {
        Overlay::Judge(judge) if judge.complete.is_none() => judge.pending_mark.clone(),
        _ => None,
    };
    let Some(mark) = mark else {
        if let Some(judge) = judge_mut(state) {
            judge.error = Some("Select log lines or drag a screenshot region first.".to_string());
            state.dirty = true;
        }
        return;
    };
    let result = {
        let Some(judge) = judge_mut(state) else {
            return;
        };
        judge.session.mark_evidence(mark)
    };
    if let Some(judge) = judge_mut(state) {
        match result {
            Ok(()) => {
                judge.pending_mark = None;
                judge.log_anchor = None;
                judge.log_focus = None;
                judge.drag = None;
                judge.error = None;
            }
            Err(error) => judge.error = Some(error.to_string()),
        }
    }
    state.dirty = true;
}

fn finish_drag(jobs: &Jobs, state: &mut UiState, size: (f32, f32)) {
    let (job, screenshot, drag) = match &state.overlay {
        Overlay::Judge(judge) if judge.complete.is_none() => {
            (judge.job, judge.screenshot, judge.drag)
        }
        _ => return,
    };
    let Some(drag) = drag else {
        return;
    };
    let node_size = if drag.size.0.abs() > 1.0 && drag.size.1.abs() > 1.0 {
        drag.size
    } else {
        size
    };
    let end = if node_size.0.abs() > f32::EPSILON && node_size.1.abs() > f32::EPSILON {
        (
            drag.start.0 + drag.distance.0 / node_size.0,
            drag.start.1 + drag.distance.1 / node_size.1,
        )
    } else {
        drag.start
    };
    let mark = jobs.get(job).and_then(|job_data| {
        let image = job_data.screenshots.get(screenshot)?;
        letterbox_rect_f32(drag.start, end, node_size, image.size).map(|(x, y, width, height)| {
            EvidenceMark::ScreenshotRegion {
                screenshot: image.file.clone(),
                x,
                y,
                width,
                height,
            }
        })
    });
    let result = match (&mark, judge_mut(state)) {
        (Some(mark), Some(judge)) => Some(judge.session.mark_evidence(mark.clone())),
        _ => None,
    };
    if let Some(judge) = judge_mut(state) {
        judge.drag = None;
        match result {
            Some(Ok(())) => {
                judge.pending_mark = None;
                judge.log_anchor = None;
                judge.log_focus = None;
                judge.error = None;
            }
            Some(Err(error)) => judge.error = Some(error.to_string()),
            None => {
                judge.error =
                    Some("Drag a rectangle over the screenshot to mark evidence.".to_string())
            }
        }
    }
    state.dirty = true;
}

fn submit_rating(config: &Config, state: &mut UiState) {
    let (job, rating) = match &state.overlay {
        Overlay::Judge(judge) if judge.complete.is_none() => (judge.job, judge.rating.to_rating()),
        _ => return,
    };
    let Some(rating) = rating else {
        if let Some(judge) = judge_mut(state) {
            judge.error =
                Some("Select cause, BISECT, Restart and reasons before submitting.".to_string());
        }
        state.dirty = true;
        return;
    };
    let result: Result<Judgment, String> = {
        let Some(judge) = judge_mut(state) else {
            return;
        };
        judge
            .session
            .rate(rating)
            .map_err(|error| error.to_string())
    };
    let judgment = match result {
        Ok(judgment) => judgment,
        Err(error) => {
            if let Some(judge) = judge_mut(state) {
                judge.error = Some(error);
            }
            state.dirty = true;
            return;
        }
    };
    if config.persist
        && let Err(error) = append_judgment(&config.judgments_path, &judgment)
    {
        state.status = format!("Could not save judgment: {error}");
    }
    if let Some(slot) = state.outcomes.get_mut(job) {
        let was_fire = *slot == MachineOutcome::Fire;
        *slot = outcome_from_judgment(&judgment);
        if was_fire {
            state.cases_left = state.cases_left.saturating_sub(1);
        }
    }
    state.progress.remove(&config.player, judgment.job_id);
    persist_progress(config, state);
    state.score += judgment.score();
    let comment = render_judgment_comment(&judgment);
    if let Some(judge) = judge_mut(state) {
        judge.rating.note_editing = false;
        judge.error = None;
        judge.complete = Some(CompleteState {
            judgment,
            comment,
            send_confirm: false,
        });
    }
    state.dirty = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use clap::Parser;

    use ocr_core::{
        Cause, CauseRating, Evidence, FailingModule, LlmComment, Novelty, ProductDefect,
        ReasonRating, Snapshot,
    };

    use crate::assets::LoadedImage;
    use crate::cli::Args;

    fn sample_llm() -> LlmComment {
        LlmComment {
            raw: "**LLM Investigation summary:** Test issue\nneedle mismatch".to_string(),
            summary: "needle mismatch".to_string(),
            classification: Some(Cause::Test),
            product_defect: Some(ProductDefect::No),
            evidence: Some(Evidence::Decisive),
            severity: Some(Severity::NonCritical),
            novelty: Some(Novelty::Recurring),
            action: None,
            bisect: Some(false),
            restart: Some(false),
        }
    }

    fn sample_jobs() -> Jobs {
        let snapshot = Snapshot {
            job_id: 42,
            name: "opensuse-Tumbleweed-jeos".to_string(),
            test: Some("jeos".to_string()),
            result: "failed".to_string(),
            group: Some("group".to_string()),
            group_id: Some(1),
            settings: BTreeMap::new(),
            fetched_at: "now".to_string(),
            novelty: Novelty::New,
            llm_comment: sample_llm(),
            failing_modules: vec![FailingModule {
                name: "bootloader_uefi".to_string(),
                category: None,
                result: "fail".to_string(),
                details: vec![],
                autoinst_log_excerpt: Some("fail line".to_string()),
                autoinst_log_file: None,
                autoinst_log_start_line: None,
            }],
            screenshots: vec!["screenshots/shot.png".to_string()],
            needle_images: vec![],
            serial_log_excerpt: None,
            serial_log_file: None,
            serial_log_start_line: None,
            autoinst_log_path: None,
        };
        let image = LoadedImage {
            file: "screenshots/shot.png".to_string(),
            handle: Handle::default(),
            size: (100, 100),
        };
        Jobs {
            items: vec![JobData {
                snapshot,
                screenshots: vec![image],
                needles: vec![],
                log_sources: vec![crate::model::LogSource {
                    label: "autoinst-log.txt · bootloader_uefi (from line 1)".to_string(),
                    file: "autoinst-log.txt".to_string(),
                    start_line: Some(1),
                    lines: vec!["line one".to_string(), "line two".to_string()],
                }],
                steps: vec!["#1 [fail] boom".to_string()],
            }],
        }
    }

    fn demo_config() -> Config {
        let args = Args::try_parse_from(["control-room-game", "--demo"]).expect("args");
        let mut config = Config::from_args(&args, "alice".to_string());
        config.data_dir = PathBuf::from("/nonexistent");
        config.judgments_path = PathBuf::from("/nonexistent/judgments.jsonl");
        config
    }

    fn state_with_inspect() -> UiState {
        UiState {
            outcomes: vec![MachineOutcome::Fire],
            cases_left: 1,
            overlay: Overlay::Inspect(InspectState {
                job: 0,
                screenshot: 0,
                show_needle: false,
                log_source: 0,
            }),
            ..UiState::default()
        }
    }

    fn judge(state: &UiState) -> &JudgeState {
        match &state.overlay {
            Overlay::Judge(judge) => judge,
            _ => panic!("expected judge overlay"),
        }
    }

    #[test]
    fn full_judging_flow_updates_outcome_comment_and_score() {
        let jobs = sample_jobs();
        let config = demo_config();
        let tasks = TaskQueue::default();
        let mut state = state_with_inspect();
        handle_action(UiAction::StartJudging, &jobs, &config, &mut state, &tasks);
        assert!(matches!(state.overlay, Overlay::Judge(_)));
        assert!(judge(&state).revealed.is_none());
        handle_action(
            UiAction::AnswerQuestion(true),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        assert_eq!(*judge(&state).session.phase(), Phase::MarkEvidence);
        assert!(judge(&state).revealed.is_none());
        handle_action(
            UiAction::SelectLogLine(1),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        handle_action(
            UiAction::SelectLogLine(2),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        assert!(matches!(
            judge(&state).pending_mark,
            Some(EvidenceMark::LogLineRange {
                start_line: 1,
                end_line: 2,
                ..
            })
        ));
        handle_action(
            UiAction::ConfirmEvidence,
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        assert_eq!(*judge(&state).session.phase(), Phase::Severity);
        handle_action(
            UiAction::ChooseSeverity(Severity::NonCritical),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        assert_eq!(*judge(&state).session.phase(), Phase::BlindComplete);
        assert!(judge(&state).revealed.is_none());
        handle_action(UiAction::Reveal, &jobs, &config, &mut state, &tasks);
        assert_eq!(*judge(&state).session.phase(), Phase::Rating);
        assert!(judge(&state).revealed.is_some());
        handle_action(
            UiAction::ChooseCause(CauseChoice::Keep(Cause::Infrastructure)),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        handle_action(UiAction::ToggleBisect, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::ToggleRestart, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::CycleReasons, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::ToggleNote, &jobs, &config, &mut state, &tasks);
        handle_action(
            UiAction::NoteInput("note".to_string()),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        handle_action(UiAction::NoteBackspace, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::ToggleNote, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::SubmitRating, &jobs, &config, &mut state, &tasks);
        let complete = judge(&state).complete.as_ref().expect("complete");
        assert_eq!(complete.judgment.cause, Cause::Infrastructure);
        assert_eq!(complete.judgment.cause_rating, CauseRating::DisagreeKeep);
        assert_eq!(complete.judgment.note.as_deref(), Some("not"));
        assert!(complete.comment.contains("flag:verbatim"));
        assert!(complete.comment.contains("**Control Room judgment** v1"));
        assert_eq!(state.outcomes[0], MachineOutcome::Safe);
        assert_eq!(state.cases_left, 0);
        assert_eq!(state.score, 10);
        assert!(!config.judgments_path.exists());
    }

    #[test]
    fn unproven_path_leaves_smoke_and_never_reports_safe() {
        let jobs = sample_jobs();
        let config = demo_config();
        let tasks = TaskQueue::default();
        let mut state = state_with_inspect();
        handle_action(UiAction::StartJudging, &jobs, &config, &mut state, &tasks);
        for _ in 0..3 {
            handle_action(
                UiAction::AnswerQuestion(false),
                &jobs,
                &config,
                &mut state,
                &tasks,
            );
        }
        assert_eq!(*judge(&state).session.phase(), Phase::MissingReason);
        handle_action(
            UiAction::ChooseMissing(MissingReason::Unknown),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        handle_action(
            UiAction::ChooseSeverity(Severity::Unknown),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        handle_action(UiAction::Reveal, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::CycleCause, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::ToggleBisect, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::ToggleRestart, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::CycleReasons, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::SubmitRating, &jobs, &config, &mut state, &tasks);
        let complete = judge(&state).complete.as_ref().expect("complete");
        assert_eq!(complete.judgment.product_defect(), ProductDefect::Unproven);
        assert_eq!(state.outcomes[0], MachineOutcome::Smoke);
        assert!(!state.outcomes[0].is_safe());
        assert!(complete.comment.contains("product defect: unproven"));
    }

    #[test]
    fn skip_records_nothing_and_keeps_fire() {
        let jobs = sample_jobs();
        let config = demo_config();
        let tasks = TaskQueue::default();
        let mut state = state_with_inspect();
        handle_action(UiAction::StartJudging, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::Skip, &jobs, &config, &mut state, &tasks);
        assert!(matches!(state.overlay, Overlay::Inspect(_)));
        assert_eq!(state.outcomes[0], MachineOutcome::Fire);
        assert_eq!(state.cases_left, 1);
        assert_eq!(state.score, 0);
        assert!(state.status.contains("no judgment recorded"));
    }

    #[test]
    fn drag_marks_screenshot_region_as_evidence() {
        let jobs = sample_jobs();
        let config = demo_config();
        let tasks = TaskQueue::default();
        let mut state = state_with_inspect();
        handle_action(UiAction::StartJudging, &jobs, &config, &mut state, &tasks);
        handle_action(
            UiAction::AnswerQuestion(true),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        handle_action(
            UiAction::DragStart {
                pos: (-0.5, -0.5),
                size: (100.0, 100.0),
            },
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        handle_action(
            UiAction::DragUpdate {
                distance: (50.0, 50.0),
            },
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        assert!(judge(&state).drag.is_some());
        handle_action(
            UiAction::DragEnd {
                size: (100.0, 100.0),
            },
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        assert_eq!(*judge(&state).session.phase(), Phase::Severity);
        assert!(judge(&state).drag.is_none());
        let _ = ReasonRating::Grounded;
    }

    #[test]
    fn cycle_controls_and_close_behave() {
        let jobs = sample_jobs();
        let config = demo_config();
        let tasks = TaskQueue::default();
        let mut state = state_with_inspect();
        handle_action(
            UiAction::CycleScreenshot(1),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        handle_action(UiAction::ToggleNeedle, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::CycleLogSource, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::OpenInspect(9), &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::CloseOverlay, &jobs, &config, &mut state, &tasks);
        assert!(matches!(state.overlay, Overlay::None));
        handle_action(UiAction::CloseOverlay, &jobs, &config, &mut state, &tasks);
        state.overlay = Overlay::Inspect(InspectState {
            job: 0,
            screenshot: 0,
            show_needle: false,
            log_source: 0,
        });
        handle_action(UiAction::StartJudging, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::CloseOverlay, &jobs, &config, &mut state, &tasks);
        assert!(matches!(state.overlay, Overlay::Inspect(_)));
        let interactive = Config {
            interactive: true,
            persist: true,
            screenshot: None,
            ..config
        };
        state.overlay = Overlay::None;
        handle_action(
            UiAction::CloseOverlay,
            &jobs,
            &interactive,
            &mut state,
            &tasks,
        );
    }

    #[test]
    fn existing_player_judgments_restore_outcomes_and_score() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("judgments.jsonl");
        let jobs = sample_jobs();
        let judgment = Judgment {
            job_id: 42,
            test_name: "jeos".to_string(),
            player: "alice".to_string(),
            definitions_version: "1".to_string(),
            blind_cause: Cause::Product,
            cause: Cause::Product,
            evidence: Evidence::Decisive,
            evidence_mark: Some(EvidenceMark::LogLineRange {
                file: "autoinst-log.txt".to_string(),
                start_line: 1,
                end_line: 1,
            }),
            missing_reason: None,
            severity: Severity::Critical,
            cause_rating: CauseRating::DisagreeKeep,
            bisect: GateRating::Right,
            restart: GateRating::Right,
            reasons: ReasonRating::Grounded,
            note: None,
        };
        ocr_core::append_judgment(&path, &judgment).expect("append");
        let args = Args::try_parse_from([
            "control-room-game",
            "--judgments",
            path.to_str().unwrap_or("judgments.jsonl"),
            "--player",
            "alice",
        ])
        .expect("args");
        let config = Config::from_args(&args, "alice".to_string());
        let mut state = UiState::default();
        initialize_state(&config, &jobs, &mut state);
        assert_eq!(state.outcomes, vec![MachineOutcome::Alarm]);
        assert_eq!(state.cases_left, 0);
        assert_eq!(state.score, 10);
        let bob = Config {
            player: "bob".to_string(),
            ..config
        };
        let mut bob_state = UiState::default();
        initialize_state(&bob, &jobs, &mut bob_state);
        assert_eq!(bob_state.outcomes, vec![MachineOutcome::Fire]);
        assert_eq!(bob_state.cases_left, 1);
        assert_eq!(bob_state.score, 0);
    }

    #[test]
    fn screenshot_view_setup_covers_all_view_kinds_without_writing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let out = dir.path().join("shot.png");
        let path = dir.path().join("judgments.jsonl");
        let jobs = sample_jobs();
        for view in [
            "room", "inspect", "question", "reveal", "complete", "marked", "needle",
        ] {
            let args = Args::try_parse_from([
                "control-room-game",
                "--screenshot",
                out.to_str().unwrap_or("shot.png"),
                "--judgments",
                path.to_str().unwrap_or("judgments.jsonl"),
                "--view",
                view,
                "--job",
                "42",
            ])
            .expect("args");
            let config = Config::from_args(&args, "alice".to_string());
            let mut state = UiState {
                outcomes: vec![MachineOutcome::Fire],
                cases_left: 1,
                ..UiState::default()
            };
            setup_initial_view(&config, &jobs, &mut state);
            assert!(!config.persist);
            assert!(!config.interactive);
            match view {
                "room" => assert!(matches!(state.overlay, Overlay::None)),
                "inspect" => assert!(matches!(state.overlay, Overlay::Inspect(_))),
                "needle" => match &state.overlay {
                    Overlay::Inspect(inspect) => assert!(inspect.show_needle),
                    _ => panic!("expected inspect overlay"),
                },
                "marked" => {
                    let judge = judge(&state);
                    assert_eq!(*judge.session.phase(), Phase::MarkEvidence);
                    assert!(judge.drag.is_some());
                }
                "question" => {
                    let judge = judge(&state);
                    assert_eq!(*judge.session.phase(), Phase::Question { index: 0 });
                    assert!(judge.revealed.is_none());
                }
                "reveal" => {
                    let judge = judge(&state);
                    assert_eq!(*judge.session.phase(), Phase::Rating);
                    assert!(judge.revealed.is_some());
                }
                _ => {
                    let judge = judge(&state);
                    assert!(judge.complete.is_some());
                }
            }
            assert!(!path.exists());
        }
        let args = Args::try_parse_from([
            "control-room-game",
            "--screenshot",
            out.to_str().unwrap_or("shot.png"),
            "--view",
            "inspect",
            "--job",
            "999",
        ])
        .expect("args");
        let config = Config::from_args(&args, "alice".to_string());
        let mut state = UiState::default();
        setup_initial_view(&config, &jobs, &mut state);
        assert!(matches!(state.overlay, Overlay::Inspect(_)));
        let empty = Jobs::default();
        let mut empty_state = UiState::default();
        setup_initial_view(&config, &empty, &mut empty_state);
        assert!(matches!(empty_state.overlay, Overlay::None));
    }

    #[test]
    fn send_actions_use_confirmation_existing_id_and_fallbacks() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("judgments.jsonl");
        let args = Args::try_parse_from([
            "control-room-game",
            "--judgments",
            path.to_str().unwrap_or("judgments.jsonl"),
            "--player",
            "alice",
            "--host",
            "https://example.test",
            "--post-host",
            "http://localhost:9999",
        ])
        .expect("args");
        let config = Config::from_args(&args, "alice".to_string());
        assert!(config.persist);
        let jobs = sample_jobs();
        let tasks = TaskQueue::default();
        let mut state = state_with_inspect();
        handle_action(UiAction::StartJudging, &jobs, &config, &mut state, &tasks);
        for _ in 0..3 {
            handle_action(
                UiAction::AnswerQuestion(false),
                &jobs,
                &config,
                &mut state,
                &tasks,
            );
        }
        handle_action(
            UiAction::ChooseMissing(MissingReason::Unknown),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        handle_action(
            UiAction::ChooseSeverity(Severity::Unknown),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        handle_action(UiAction::Reveal, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::CycleCause, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::ToggleBisect, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::ToggleRestart, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::CycleReasons, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::SubmitRating, &jobs, &config, &mut state, &tasks);
        assert!(path.exists());
        let comment = judge(&state)
            .complete
            .as_ref()
            .expect("complete")
            .comment
            .clone();
        handle_action(UiAction::CopyAndOpen, &jobs, &config, &mut state, &tasks);
        let copy = state.pending_copy.clone().expect("copy request");
        assert_eq!(copy.text, comment);
        assert_eq!(copy.url, "https://example.test/tests/42");
        handle_action(UiAction::RequestPost, &jobs, &config, &mut state, &tasks);
        assert!(
            judge(&state)
                .complete
                .as_ref()
                .expect("complete")
                .send_confirm
        );
        handle_action(UiAction::CancelPost, &jobs, &config, &mut state, &tasks);
        assert!(
            !judge(&state)
                .complete
                .as_ref()
                .expect("complete")
                .send_confirm
        );
        handle_action(UiAction::RequestPost, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::ConfirmPost, &jobs, &config, &mut state, &tasks);
        let request = state.pending_post.clone().expect("post request");
        assert_eq!(request.host, "http://localhost:9999");
        assert_eq!(request.player, "alice");
        assert_eq!(request.job_id, 42);
        assert_eq!(request.text, comment);
        assert_eq!(request.existing_id, None);
        assert!(state.post_in_flight);
        handle_action(UiAction::ConfirmPost, &jobs, &config, &mut state, &tasks);
        assert!(state.status.contains("already running"));
        state.post_in_flight = false;
        state
            .comment_ids
            .set("http://localhost:9999", "alice", 42, 77);
        handle_action(UiAction::RequestPost, &jobs, &config, &mut state, &tasks);
        handle_action(UiAction::ConfirmPost, &jobs, &config, &mut state, &tasks);
        assert_eq!(
            state
                .pending_post
                .as_ref()
                .and_then(|post| post.existing_id),
            Some(77)
        );
        let finished = PostFinished {
            host: "http://localhost:9999".to_string(),
            player: "alice".to_string(),
            job_id: 42,
            comment: comment.clone(),
            url: "https://example.test/tests/42".to_string(),
            result: PostResult::Posted {
                id: 88,
                updated: false,
            },
        };
        let fallback = apply_post_result(finished.clone(), &config, &mut state);
        assert!(fallback.is_none());
        assert!(!state.post_in_flight);
        assert_eq!(
            state.comment_ids.get("http://localhost:9999", "alice", 42),
            Some(88)
        );
        assert!(state.status.starts_with("Posted comment 88"));
        let sidecar = comments_sidecar_path(&path);
        assert_eq!(
            CommentIds::load(&sidecar).expect("load sidecar").get(
                "http://localhost:9999",
                "alice",
                42
            ),
            Some(88)
        );
        let mut updated = finished.clone();
        updated.result = PostResult::Posted {
            id: 88,
            updated: true,
        };
        apply_post_result(updated, &config, &mut state);
        assert!(state.status.starts_with("Updated comment 88"));
        let mut missing = finished.clone();
        missing.result = PostResult::MissingCredentials;
        let fallback = apply_post_result(missing, &config, &mut state).expect("fallback copy");
        assert_eq!(fallback.text, comment);
        assert_eq!(fallback.url, "https://example.test/tests/42");
        assert!(state.status.contains("No API credentials"));
        let mut failed = finished;
        failed.result = PostResult::Failed("boom".to_string());
        assert!(apply_post_result(failed, &config, &mut state).is_none());
        assert!(state.status.contains("Posting failed: boom"));
        let mut demo = config.clone();
        demo.persist = false;
        state.post_in_flight = false;
        state.pending_post = None;
        handle_action(UiAction::RequestPost, &jobs, &demo, &mut state, &tasks);
        assert!(
            !judge(&state)
                .complete
                .as_ref()
                .expect("complete")
                .send_confirm
        );
        handle_action(UiAction::ConfirmPost, &jobs, &demo, &mut state, &tasks);
        assert!(state.pending_post.is_none());
        let mut no_post = config.clone();
        no_post.post_host = None;
        state.post_in_flight = false;
        handle_action(UiAction::ConfirmPost, &jobs, &no_post, &mut state, &tasks);
        assert!(state.status.contains("Posting disabled"));
    }

    fn finish_judging(jobs: &Jobs, config: &Config, state: &mut UiState, tasks: &TaskQueue) {
        handle_action(UiAction::StartJudging, jobs, config, state, tasks);
        for _ in 0..3 {
            handle_action(UiAction::AnswerQuestion(false), jobs, config, state, tasks);
        }
        handle_action(
            UiAction::ChooseMissing(MissingReason::Unknown),
            jobs,
            config,
            state,
            tasks,
        );
        handle_action(
            UiAction::ChooseSeverity(Severity::Unknown),
            jobs,
            config,
            state,
            tasks,
        );
        handle_action(UiAction::Reveal, jobs, config, state, tasks);
        handle_action(UiAction::CycleCause, jobs, config, state, tasks);
        handle_action(UiAction::ToggleBisect, jobs, config, state, tasks);
        handle_action(UiAction::ToggleRestart, jobs, config, state, tasks);
        handle_action(UiAction::CycleReasons, jobs, config, state, tasks);
        handle_action(UiAction::SubmitRating, jobs, config, state, tasks);
    }

    #[test]
    fn posting_requires_post_host_and_explicit_confirmation() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("judgments.jsonl");
        let jobs = sample_jobs();
        let tasks = TaskQueue::default();
        let args = Args::try_parse_from([
            "control-room-game",
            "--judgments",
            path.to_str().unwrap_or("judgments.jsonl"),
            "--player",
            "alice",
        ])
        .expect("args");
        let no_host = Config::from_args(&args, "alice".to_string());
        let mut state = state_with_inspect();
        finish_judging(&jobs, &no_host, &mut state, &tasks);
        handle_action(UiAction::RequestPost, &jobs, &no_host, &mut state, &tasks);
        assert!(
            !judge(&state)
                .complete
                .as_ref()
                .expect("complete")
                .send_confirm
        );
        handle_action(UiAction::ConfirmPost, &jobs, &no_host, &mut state, &tasks);
        assert!(state.pending_post.is_none());
        assert!(!state.post_in_flight);
        assert!(state.status.contains("--post-host"));

        let args = Args::try_parse_from([
            "control-room-game",
            "--judgments",
            path.to_str().unwrap_or("judgments.jsonl"),
            "--player",
            "alice",
            "--post-host",
            "http://localhost:9999",
        ])
        .expect("args");
        let with_host = Config::from_args(&args, "alice".to_string());
        handle_action(UiAction::ConfirmPost, &jobs, &with_host, &mut state, &tasks);
        assert!(state.pending_post.is_none());
        assert!(state.status.contains("confirmation"));
        handle_action(UiAction::RequestPost, &jobs, &with_host, &mut state, &tasks);
        assert!(
            judge(&state)
                .complete
                .as_ref()
                .expect("complete")
                .send_confirm
        );
        handle_action(UiAction::CancelPost, &jobs, &with_host, &mut state, &tasks);
        handle_action(UiAction::ConfirmPost, &jobs, &with_host, &mut state, &tasks);
        assert!(state.pending_post.is_none());
        handle_action(UiAction::RequestPost, &jobs, &with_host, &mut state, &tasks);
        handle_action(UiAction::ConfirmPost, &jobs, &with_host, &mut state, &tasks);
        assert!(state.pending_post.is_some());
        assert!(state.post_in_flight);

        state.pending_post = None;
        state.post_in_flight = false;
        let mut demo = with_host.clone();
        demo.persist = false;
        handle_action(UiAction::RequestPost, &jobs, &demo, &mut state, &tasks);
        assert!(
            !judge(&state)
                .complete
                .as_ref()
                .expect("complete")
                .send_confirm
        );
        handle_action(UiAction::ConfirmPost, &jobs, &demo, &mut state, &tasks);
        assert!(state.pending_post.is_none());
        assert!(state.status.contains("demo or screenshot"));
    }

    #[test]
    fn revealed_progress_persists_and_resumes_rating() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("judgments.jsonl");
        let args = Args::try_parse_from([
            "control-room-game",
            "--judgments",
            path.to_str().unwrap_or("judgments.jsonl"),
            "--player",
            "alice",
        ])
        .expect("args");
        let config = Config::from_args(&args, "alice".to_string());
        let jobs = sample_jobs();
        let tasks = TaskQueue::default();
        let mut state = state_with_inspect();
        handle_action(UiAction::StartJudging, &jobs, &config, &mut state, &tasks);
        for _ in 0..3 {
            handle_action(
                UiAction::AnswerQuestion(false),
                &jobs,
                &config,
                &mut state,
                &tasks,
            );
        }
        handle_action(
            UiAction::ChooseMissing(MissingReason::Unknown),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        handle_action(
            UiAction::ChooseSeverity(Severity::NonCritical),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        handle_action(UiAction::Reveal, &jobs, &config, &mut state, &tasks);
        let progress_path = progress_sidecar_path(&path);
        assert!(progress_path.exists());
        assert_eq!(
            ProgressStore::load(&progress_path)
                .expect("progress")
                .get("alice", 42),
            Some(&JobProgress {
                job_id: 42,
                player: "alice".to_string(),
                blind_cause: Cause::Test,
                evidence: Evidence::Insufficient,
                evidence_mark: None,
                missing_reason: Some(MissingReason::Unknown),
                severity: Severity::NonCritical,
                screenshot: 0,
                show_needle: false,
                log_source: 0,
                rating: RatingDraft::default(),
            })
        );
        handle_action(UiAction::CloseOverlay, &jobs, &config, &mut state, &tasks);
        assert!(matches!(state.overlay, Overlay::Inspect(_)));
        handle_action(UiAction::StartJudging, &jobs, &config, &mut state, &tasks);
        assert_eq!(*judge(&state).session.phase(), Phase::Rating);
        assert!(judge(&state).revealed.is_some());
        handle_action(UiAction::Skip, &jobs, &config, &mut state, &tasks);
        assert!(matches!(state.overlay, Overlay::Judge(_)));
        assert!(judge(&state).error.is_some());
        assert_eq!(*judge(&state).session.phase(), Phase::Rating);

        let mut restarted = state_with_inspect();
        initialize_state(&config, &jobs, &mut restarted);
        handle_action(
            UiAction::StartJudging,
            &jobs,
            &config,
            &mut restarted,
            &tasks,
        );
        assert_eq!(*judge(&restarted).session.phase(), Phase::Rating);
        assert!(judge(&restarted).revealed.is_some());
        handle_action(
            UiAction::ChooseCause(CauseChoice::AgreeWithLlm),
            &jobs,
            &config,
            &mut restarted,
            &tasks,
        );
        handle_action(
            UiAction::ToggleBisect,
            &jobs,
            &config,
            &mut restarted,
            &tasks,
        );
        handle_action(
            UiAction::ToggleRestart,
            &jobs,
            &config,
            &mut restarted,
            &tasks,
        );
        handle_action(
            UiAction::CycleReasons,
            &jobs,
            &config,
            &mut restarted,
            &tasks,
        );
        handle_action(
            UiAction::SubmitRating,
            &jobs,
            &config,
            &mut restarted,
            &tasks,
        );
        assert!(judge(&restarted).complete.is_some());
        assert!(
            ProgressStore::load(&progress_path)
                .expect("progress")
                .get("alice", 42)
                .is_none()
        );
    }

    #[test]
    fn log_evidence_marks_use_original_file_lines_or_mark_excerpt_relative() {
        let jobs = sample_jobs();
        let config = demo_config();
        let tasks = TaskQueue::default();
        let mut state = state_with_inspect();
        handle_action(UiAction::StartJudging, &jobs, &config, &mut state, &tasks);
        handle_action(
            UiAction::AnswerQuestion(true),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        handle_action(
            UiAction::SelectLogLine(1),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        handle_action(
            UiAction::SelectLogLine(2),
            &jobs,
            &config,
            &mut state,
            &tasks,
        );
        assert!(matches!(
            judge(&state).pending_mark,
            Some(EvidenceMark::LogLineRange {
                ref file,
                start_line: 1,
                end_line: 2,
            }) if file == "autoinst-log.txt"
        ));

        let mut old_jobs = sample_jobs();
        if let Some(source) = old_jobs.items[0].log_sources.first_mut() {
            source.start_line = None;
            source.file = "autoinst-log.txt".to_string();
        }
        let mut old_state = state_with_inspect();
        handle_action(
            UiAction::StartJudging,
            &old_jobs,
            &config,
            &mut old_state,
            &tasks,
        );
        handle_action(
            UiAction::AnswerQuestion(true),
            &old_jobs,
            &config,
            &mut old_state,
            &tasks,
        );
        handle_action(
            UiAction::SelectLogLine(1),
            &old_jobs,
            &config,
            &mut old_state,
            &tasks,
        );
        handle_action(
            UiAction::SelectLogLine(2),
            &old_jobs,
            &config,
            &mut old_state,
            &tasks,
        );
        assert!(matches!(
            judge(&old_state).pending_mark,
            Some(EvidenceMark::LogLineRange {
                ref file,
                start_line: 1,
                end_line: 2,
            }) if file == "excerpt:autoinst-log.txt"
        ));
    }

    #[test]
    fn corrupt_judgment_and_comment_sidecar_keep_good_data_and_warn() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("judgments.jsonl");
        let sidecar = comments_sidecar_path(&path);
        let judgment = Judgment {
            job_id: 42,
            test_name: "jeos".to_string(),
            player: "alice".to_string(),
            definitions_version: "1".to_string(),
            blind_cause: Cause::Product,
            cause: Cause::Product,
            evidence: Evidence::Decisive,
            evidence_mark: Some(EvidenceMark::LogLineRange {
                file: "autoinst-log.txt".to_string(),
                start_line: 1,
                end_line: 1,
            }),
            missing_reason: None,
            severity: Severity::Critical,
            cause_rating: CauseRating::DisagreeKeep,
            bisect: GateRating::Right,
            restart: GateRating::Right,
            reasons: ReasonRating::Grounded,
            note: None,
        };
        ocr_core::append_judgment(&path, &judgment).expect("append");
        let mut text = fs::read_to_string(&path).expect("read");
        text.push_str("not json\n");
        fs::write(&path, text).expect("write");
        fs::write(&sidecar, "{broken").expect("write sidecar");
        let args = Args::try_parse_from([
            "control-room-game",
            "--judgments",
            path.to_str().unwrap_or("judgments.jsonl"),
            "--player",
            "alice",
        ])
        .expect("args");
        let config = Config::from_args(&args, "alice".to_string());
        let jobs = sample_jobs();
        let mut state = UiState::default();
        initialize_state(&config, &jobs, &mut state);
        assert_eq!(state.outcomes, vec![MachineOutcome::Alarm]);
        assert!(state.status.contains("skipped corrupt judgment"));
        assert!(state.status.contains("comment id sidecar"));
        assert!(!state.comment_ids_writable);
        let fallback = apply_post_result(
            PostFinished {
                host: "http://localhost:9999".to_string(),
                player: "alice".to_string(),
                job_id: 42,
                comment: "comment".to_string(),
                url: "https://example.test/tests/42".to_string(),
                result: PostResult::Posted {
                    id: 99,
                    updated: false,
                },
            },
            &config,
            &mut state,
        );
        assert!(fallback.is_none());
        assert_eq!(fs::read_to_string(&sidecar).unwrap(), "{broken");
        assert!(state.status.contains("not overwritten"));
    }
}
