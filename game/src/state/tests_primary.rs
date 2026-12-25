use super::test_support::*;
use super::*;
use crate::cli::Args;
use clap::Parser;
use ocr_core::{
    Cause, CauseRating, Evidence, EvidenceMark, MissingReason, Phase, ProductDefect, ReasonRating,
    Severity,
};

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
        module: 0,
        step: 0,
        log_scroll: None,
        log_jump_line: None,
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
        "room",
        "inspect",
        "question",
        "reveal",
        "complete",
        "marked",
        "needle",
        "auto-post-prompt",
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
            "auto-post-prompt" => {
                assert!(matches!(
                    state.overlay,
                    Overlay::PostSettings { prompt: true }
                ));
                let Some(Overlay::Judge(judge)) = state.post_settings_return.as_deref() else {
                    panic!("expected completed judge behind prompt");
                };
                let complete = judge.complete.as_ref().expect("complete");
                assert_eq!(prompt_example_comment(&config, &state), complete.comment);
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
    dismiss_auto_post_prompt(&jobs, &config, &mut state, &tasks);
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
        CommentIds::load(&sidecar)
            .expect("load sidecar")
            .get("http://localhost:9999", "alice", 42),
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
