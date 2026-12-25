use super::*;
use std::collections::BTreeMap;
use std::path::PathBuf;

use clap::Parser;

use ocr_core::{Cause, Evidence, FailingModule, LlmComment, Novelty, ProductDefect, Snapshot};

use crate::assets::LoadedImage;
use crate::cli::Args;

pub(super) fn sample_llm() -> LlmComment {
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

pub(super) fn sample_jobs() -> Jobs {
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
        timeline: Vec::new(),
    };
    let image = LoadedImage {
        file: "screenshots/shot.png".to_string(),
        handle: Handle::default(),
        size: (100, 100),
    };
    let timeline = crate::model::timeline_steps(&snapshot);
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
            timeline,
        }],
        ..Jobs::default()
    }
}

pub(super) fn demo_config() -> Config {
    let args = Args::try_parse_from(["control-room-game", "--demo"]).expect("args");
    let mut config = Config::from_args(&args, "alice".to_string());
    config.data_dir = PathBuf::from("/nonexistent");
    config.judgments_path = PathBuf::from("/nonexistent/judgments.jsonl");
    config
}

pub(super) fn state_with_inspect() -> UiState {
    UiState {
        outcomes: vec![MachineOutcome::Fire],
        cases_left: 1,
        overlay: Overlay::Inspect(InspectState {
            job: 0,
            screenshot: 0,
            show_needle: false,
            log_source: 0,
            module: 0,
            step: 0,
            log_scroll: None,
            log_jump_line: None,
        }),
        ..UiState::default()
    }
}

pub(super) fn judge(state: &UiState) -> &JudgeState {
    match &state.overlay {
        Overlay::Judge(judge) => judge,
        _ => panic!("expected judge overlay"),
    }
}

pub(super) fn dismiss_auto_post_prompt(
    jobs: &Jobs,
    config: &Config,
    state: &mut UiState,
    tasks: &TaskQueue,
) {
    if matches!(state.overlay, Overlay::PostSettings { prompt: true }) {
        handle_action(UiAction::DisableAutoPost, jobs, config, state, tasks);
    }
}

pub(super) fn finish_judging(jobs: &Jobs, config: &Config, state: &mut UiState, tasks: &TaskQueue) {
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
