use bevy::prelude::*;
use ocr_core::load_judgments;

use crate::assets::Jobs;
use crate::cli::{Config, ViewKind};
use crate::model::{
    CommentIds, MachineOutcome, comments_sidecar_path, cycle_index, existing_job_defects,
    failing_screenshot_index, job_url, needle_for_screenshot, score_for_player,
};
use crate::tasks::TaskQueue;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneKind {
    Logs,
    Steps,
    Facts,
}

#[derive(Debug, Clone)]
pub struct InspectState {
    pub job: usize,
    pub screenshot: usize,
    pub show_needle: bool,
    pub log_source: usize,
}

#[derive(Debug, Default)]
pub enum Overlay {
    #[default]
    None,
    Inspect(InspectState),
}

#[derive(Debug, Clone)]
pub enum UiAction {
    CloseOverlay,
    OpenInspect(usize),
    CycleScreenshot(i32),
    ToggleNeedle,
    CycleLogSource,
    OpenJobUrl,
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
        }
    }
}

pub fn initialize_state(config: &Config, jobs: &Jobs, state: &mut UiState) {
    let judgments = load_judgments(&config.judgments_path).unwrap_or_default();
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
    state.comment_ids = CommentIds::load(&comments_sidecar_path(&config.judgments_path));
    state.status = format!(
        "Loaded {} failed jobs. Player: {}",
        jobs.len(),
        config.player
    );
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
    if config.view == ViewKind::Inspect {
        state.overlay = Overlay::Inspect(InspectState {
            job,
            screenshot: failing_screenshot_index(&job_data.snapshot).unwrap_or(0),
            show_needle: needle_for_screenshot(
                &job_data.snapshot,
                failing_screenshot_index(&job_data.snapshot).unwrap_or(0),
            )
            .is_some(),
            log_source: 0,
        });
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
        UiAction::CloseOverlay => {
            state.overlay = Overlay::None;
            state.status.clear();
            state.dirty = true;
        }
        UiAction::OpenInspect(job) => {
            let Some(job_data) = jobs.get(job) else {
                return;
            };
            state.overlay = Overlay::Inspect(InspectState {
                job,
                screenshot: failing_screenshot_index(&job_data.snapshot).unwrap_or(0),
                show_needle: needle_for_screenshot(
                    &job_data.snapshot,
                    failing_screenshot_index(&job_data.snapshot).unwrap_or(0),
                )
                .is_some(),
                log_source: 0,
            });
            state.dirty = true;
        }
        UiAction::CycleScreenshot(delta) => {
            if let Overlay::Inspect(inspect) = &mut state.overlay {
                let len = jobs
                    .get(inspect.job)
                    .map(|job| job.screenshots.len())
                    .unwrap_or(0);
                inspect.screenshot = cycle_index(inspect.screenshot, delta, len);
                state.dirty = true;
            }
        }
        UiAction::ToggleNeedle => {
            if let Overlay::Inspect(inspect) = &mut state.overlay {
                inspect.show_needle = !inspect.show_needle;
                state.dirty = true;
            }
        }
        UiAction::CycleLogSource => {
            if let Overlay::Inspect(inspect) = &mut state.overlay {
                let len = jobs
                    .get(inspect.job)
                    .map(|job| job.log_sources.len())
                    .unwrap_or(0);
                inspect.log_source = cycle_index(inspect.log_source, 1, len);
                state.dirty = true;
            }
        }
        UiAction::OpenJobUrl => {
            let job = match &state.overlay {
                Overlay::Inspect(inspect) => Some(inspect.job),
                Overlay::None => state.target_job,
            };
            if let Some(index) = job
                && let Some(job_data) = jobs.get(index)
            {
                tasks.open_url(job_url(&config.host, job_data.snapshot.job_id));
            }
        }
    }
}
