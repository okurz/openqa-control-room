use std::collections::BTreeMap;

use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyboardInput;
use bevy::prelude::*;
use clap::Parser;
use ocr_core::{Evidence, LlmComment, Novelty, Phase, ProductDefect, Severity, Snapshot};
use ocr_game::assets::{JobData, Jobs, LoadedImage};
use ocr_game::cli::{Args, Config};
use ocr_game::model::{LogSource, MachineOutcome};
use ocr_game::state::{Overlay, UiState};
use ocr_game::tasks::TaskQueue;
use ocr_game::ui::handle_action_keys;

fn sample_jobs() -> Jobs {
    let llm = LlmComment {
        raw: "**LLM Investigation summary:** Test issue".to_string(),
        summary: "needle mismatch".to_string(),
        classification: Some(ocr_core::Cause::Test),
        product_defect: Some(ProductDefect::No),
        evidence: Some(Evidence::Decisive),
        severity: Some(Severity::NonCritical),
        novelty: Some(Novelty::Recurring),
        action: None,
        bisect: Some(false),
        restart: Some(false),
    };
    let snapshot = Snapshot {
        job_id: 42,
        name: "job".to_string(),
        test: Some("jeos".to_string()),
        result: "failed".to_string(),
        group: None,
        group_id: None,
        settings: BTreeMap::new(),
        fetched_at: "now".to_string(),
        novelty: Novelty::New,
        llm_comment: llm,
        failing_modules: vec![],
        screenshots: vec!["screenshots/shot.png".to_string()],
        needle_images: vec![],
        serial_log_excerpt: Some("Test died: needle".to_string()),
        serial_log_file: None,
        serial_log_start_line: None,
        autoinst_log_path: None,
        timeline: Vec::new(),
    };
    let timeline = ocr_game::model::timeline_steps(&snapshot);
    Jobs {
        items: vec![JobData {
            snapshot,
            screenshots: vec![LoadedImage {
                file: "screenshots/shot.png".to_string(),
                handle: Handle::default(),
                size: (100, 100),
            }],
            needles: vec![],
            log_sources: vec![LogSource {
                label: "serial-log.txt".to_string(),
                file: "serial-log.txt".to_string(),
                start_line: Some(1),
                lines: vec!["Test died: needle".to_string()],
            }],
            steps: vec!["#1 [fail] boom".to_string()],
            timeline,
        }],
        ..Jobs::default()
    }
}

fn config() -> Config {
    let args = Args::try_parse_from(["control-room-game", "--demo"]).expect("args");
    Config::from_args(&args, "alice".to_string())
}

fn app_with(jobs: Jobs, state: UiState) -> App {
    let mut app = App::new();
    app.add_message::<KeyboardInput>()
        .insert_resource(jobs)
        .insert_resource(state)
        .insert_resource(config())
        .insert_resource(TaskQueue::default())
        .init_resource::<ButtonInput<KeyCode>>()
        .add_systems(Update, handle_action_keys);
    app
}

fn tap(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(key);
    app.update();
}

fn hold(app: &mut App, key: KeyCode, frames: usize) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(key);
    for _ in 0..frames {
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
    }
}

#[test]
fn held_e_keeps_inspect_open_after_opening_it() {
    let jobs = sample_jobs();
    let state = UiState {
        outcomes: vec![MachineOutcome::Fire],
        cases_left: 1,
        target_job: Some(0),
        ..UiState::default()
    };
    let mut app = app_with(jobs, state);
    hold(&mut app, KeyCode::KeyE, 5);
    let state = app.world().resource::<UiState>();
    assert!(matches!(state.overlay, Overlay::Inspect(_)));
}

#[test]
fn timeline_keys_move_steps_modules_and_log_top() {
    let mut jobs = sample_jobs();
    let snapshot = &mut jobs.items[0].snapshot;
    snapshot.timeline = vec![
        ocr_core::TimelineModule {
            name: "passed".to_string(),
            category: None,
            result: "passed".to_string(),
            steps: vec![ocr_core::StepDetail {
                num: Some(1),
                result: Some("ok".to_string()),
                ..Default::default()
            }],
            log_start_line: Some(2),
            log_end_line: Some(4),
        },
        ocr_core::TimelineModule {
            name: "failed".to_string(),
            category: None,
            result: "failed".to_string(),
            steps: vec![ocr_core::StepDetail {
                num: Some(2),
                result: Some("fail".to_string()),
                ..Default::default()
            }],
            log_start_line: Some(8),
            log_end_line: Some(9),
        },
    ];
    let timeline = ocr_game::model::timeline_steps(snapshot);
    let steps = ocr_game::model::step_entries(snapshot);
    let job = &mut jobs.items[0];
    job.timeline = timeline;
    job.steps = steps;
    job.log_sources = vec![LogSource {
        label: "autoinst-log.txt (full)".to_string(),
        file: "autoinst-log.txt".to_string(),
        start_line: Some(1),
        lines: (1..=20).map(|line| format!("line {line}")).collect(),
    }];
    let state = UiState {
        outcomes: vec![MachineOutcome::Fire],
        cases_left: 1,
        overlay: Overlay::Inspect(ocr_game::state::InspectState {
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
    };
    let mut app = app_with(jobs, state);
    tap(&mut app, KeyCode::ArrowRight);
    let state = app.world().resource::<UiState>();
    let Overlay::Inspect(inspect) = &state.overlay else {
        panic!("expected inspect");
    };
    assert_eq!(inspect.step, 1);
    assert_eq!(inspect.module, 1);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::BracketLeft);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    let state = app.world().resource::<UiState>();
    let Overlay::Inspect(inspect) = &state.overlay else {
        panic!("expected inspect");
    };
    assert_eq!(inspect.module, 0);
    assert_eq!(inspect.step, 0);
    assert_eq!(inspect.log_jump_line, Some(2));
    tap(&mut app, KeyCode::Home);
    let state = app.world().resource::<UiState>();
    let Overlay::Inspect(inspect) = &state.overlay else {
        panic!("expected inspect");
    };
    assert_eq!(inspect.log_jump_line, Some(1));
}

#[test]
fn held_answer_key_answers_exactly_one_question() {
    let jobs = sample_jobs();
    let state = UiState {
        outcomes: vec![MachineOutcome::Fire],
        cases_left: 1,
        overlay: Overlay::Inspect(ocr_game::state::InspectState {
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
    };
    let mut app = app_with(jobs, state);
    tap(&mut app, KeyCode::KeyJ);
    assert!(matches!(
        app.world().resource::<UiState>().overlay,
        Overlay::Judge(_)
    ));
    hold(&mut app, KeyCode::Digit2, 5);
    let state = app.world().resource::<UiState>();
    match &state.overlay {
        Overlay::Judge(judge) => {
            assert_eq!(*judge.session.phase(), Phase::Question { index: 1 });
        }
        _ => panic!("expected judge overlay"),
    }
}

#[test]
fn held_yes_key_answers_yes_once_and_stops() {
    let jobs = sample_jobs();
    let state = UiState {
        outcomes: vec![MachineOutcome::Fire],
        cases_left: 1,
        overlay: Overlay::Inspect(ocr_game::state::InspectState {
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
    };
    let mut app = app_with(jobs, state);
    tap(&mut app, KeyCode::KeyJ);
    hold(&mut app, KeyCode::KeyY, 5);
    let state = app.world().resource::<UiState>();
    match &state.overlay {
        Overlay::Judge(judge) => {
            assert_eq!(*judge.session.phase(), Phase::MarkEvidence);
            assert!(judge.error.is_none());
        }
        _ => panic!("expected judge overlay"),
    }
}
