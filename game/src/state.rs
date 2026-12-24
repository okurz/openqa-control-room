use bevy::prelude::*;
use ocr_core::load_judgments;

use crate::assets::Jobs;
use crate::cli::Config;
use crate::model::{
    CommentIds, MachineOutcome, comments_sidecar_path, existing_job_defects, score_for_player,
};

#[derive(Debug, Default)]
pub enum Overlay {
    #[default]
    None,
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
