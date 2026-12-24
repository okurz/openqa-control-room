use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ocr_core::{
    AudioSettings, Cause, Evidence, EvidenceMark, GateRating, Judgment, JudgmentSession,
    LlmComment, MissingReason, Phase, ReasonRating, Severity, SoundEffect, append_judgment,
    audio_settings_path, load_judgments_lenient, render_judgment_comment,
};
use serde::{Deserialize, Serialize};

use crate::assets::{JobData, Jobs};
use crate::cli::{Config, ViewKind};
use crate::model::{
    CauseChoice, CommentIds, MachineOutcome, RatingDraft, cause_choices, comments_sidecar_path,
    cycle_index, cycle_reason, existing_job_defects, failing_screenshot_index,
    first_failed_step_index, flip_gate, job_url, letterbox_rect_f32, log_evidence_mark,
    outcome_from_judgment, pop_note_char, post_host_configured, push_note_char, score_for_player,
    timeline_modules, timeline_steps,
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
            let mut judge = JudgeState::new(job, session, screenshot, show_needle, 0, module, step);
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

mod actions;
mod posting;
mod progress;
mod session;

pub use actions::handle_action;
use actions::*;
pub use posting::apply_post_result;
use posting::*;
pub use progress::{JobProgress, ProgressStore, progress_sidecar_path};
use session::*;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests_primary;
#[cfg(test)]
mod tests_secondary;
