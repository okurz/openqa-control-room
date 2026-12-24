use super::test_support::*;
use super::*;
use crate::assets::LoadedImage;
use crate::cli::Args;
use clap::Parser;
use ocr_core::{AudioSettings, SoundEffect, audio_settings_path};
use ocr_core::{
    Cause, CauseRating, Evidence, EvidenceMark, MissingReason, Phase, ReasonRating, Severity,
};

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
            module: 0,
            step: 0,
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

fn jobs_with_timeline() -> Jobs {
    let mut jobs = sample_jobs();
    let snapshot = &mut jobs.items[0].snapshot;
    snapshot.screenshots = vec![
        "screenshots/shot.png".to_string(),
        "screenshots/other.png".to_string(),
    ];
    snapshot.needle_images = vec!["needles/pass.png".to_string()];
    snapshot.timeline = vec![
        ocr_core::TimelineModule {
            name: "passed_mod".to_string(),
            category: None,
            result: "passed".to_string(),
            steps: vec![
                ocr_core::StepDetail {
                    num: Some(1),
                    result: Some("ok".to_string()),
                    text: Some("pass output".to_string()),
                    screenshot: Some("shot.png".to_string()),
                    screenshot_file: Some("screenshots/shot.png".to_string()),
                    needle_image_file: Some("needles/pass.png".to_string()),
                    ..Default::default()
                },
                ocr_core::StepDetail {
                    num: Some(2),
                    result: Some("ok".to_string()),
                    text: Some("pass step2".to_string()),
                    ..Default::default()
                },
            ],
            log_start_line: Some(3),
            log_end_line: Some(8),
        },
        ocr_core::TimelineModule {
            name: "fail_mod".to_string(),
            category: None,
            result: "failed".to_string(),
            steps: vec![ocr_core::StepDetail {
                num: Some(5),
                result: Some("fail".to_string()),
                text: Some("boom".to_string()),
                screenshot: Some("other.png".to_string()),
                screenshot_file: Some("screenshots/other.png".to_string()),
                ..Default::default()
            }],
            log_start_line: Some(20),
            log_end_line: Some(25),
        },
    ];
    let timeline = crate::model::timeline_steps(snapshot);
    let steps = crate::model::step_entries(snapshot);
    let job = &mut jobs.items[0];
    job.timeline = timeline;
    job.steps = steps;
    job.screenshots.push(LoadedImage {
        file: "screenshots/other.png".to_string(),
        handle: Handle::default(),
        size: (100, 100),
    });
    job.log_sources = vec![crate::model::LogSource {
        label: "autoinst-log.txt (full)".to_string(),
        file: "autoinst-log.txt".to_string(),
        start_line: Some(1),
        lines: (1..=30).map(|line| format!("line {line}")).collect(),
    }];
    jobs
}

#[test]
fn timeline_navigation_log_jump_and_screenshot_mark_location() {
    let jobs = jobs_with_timeline();
    let config = demo_config();
    let tasks = TaskQueue::default();
    let mut state = state_with_inspect();
    state.overlay = Overlay::None;
    handle_action(UiAction::OpenInspect(0), &jobs, &config, &mut state, &tasks);
    let inspect = match &state.overlay {
        Overlay::Inspect(inspect) => inspect.clone(),
        _ => panic!("expected inspect"),
    };
    assert_eq!(inspect.step, 2);
    assert_eq!(inspect.module, 1);
    assert_eq!(inspect.screenshot, 1);

    handle_action(UiAction::StepBy(-1), &jobs, &config, &mut state, &tasks);
    let inspect = match &state.overlay {
        Overlay::Inspect(inspect) => inspect.clone(),
        _ => panic!("expected inspect"),
    };
    assert_eq!(inspect.step, 1);
    assert_eq!(inspect.module, 0);
    assert_eq!(inspect.log_jump_line, Some(3));
    handle_action(UiAction::StepBy(-1), &jobs, &config, &mut state, &tasks);
    let inspect = match &state.overlay {
        Overlay::Inspect(inspect) => inspect.clone(),
        _ => panic!("expected inspect"),
    };
    assert_eq!(inspect.step, 0);
    assert_eq!(inspect.screenshot, 0);
    assert_eq!(inspect.log_jump_line, Some(3));

    handle_action(UiAction::ModuleBy(-1), &jobs, &config, &mut state, &tasks);
    let inspect = match &state.overlay {
        Overlay::Inspect(inspect) => inspect.clone(),
        _ => panic!("expected inspect"),
    };
    assert_eq!(inspect.module, 1);
    assert_eq!(inspect.step, 2);
    assert_eq!(inspect.log_jump_line, Some(20));

    handle_action(
        UiAction::SelectModule(0),
        &jobs,
        &config,
        &mut state,
        &tasks,
    );
    let inspect = match &state.overlay {
        Overlay::Inspect(inspect) => inspect.clone(),
        _ => panic!("expected inspect"),
    };
    assert_eq!(inspect.module, 0);
    assert_eq!(inspect.step, 0);
    assert_eq!(inspect.screenshot, 0);
    assert_eq!(inspect.log_jump_line, Some(3));
    assert_eq!(inspect.log_scroll, None);

    handle_action(UiAction::LogToTop, &jobs, &config, &mut state, &tasks);
    let inspect = match &state.overlay {
        Overlay::Inspect(inspect) => inspect.clone(),
        _ => panic!("expected inspect"),
    };
    assert_eq!(inspect.log_jump_line, Some(1));

    handle_action(UiAction::SelectStep(0), &jobs, &config, &mut state, &tasks);
    handle_action(UiAction::StartJudging, &jobs, &config, &mut state, &tasks);
    assert_eq!(judge(&state).step, 0);
    assert_eq!(judge(&state).module, 0);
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
    handle_action(
        UiAction::DragEnd {
            size: (100.0, 100.0),
        },
        &jobs,
        &config,
        &mut state,
        &tasks,
    );
    let mark = judge(&state)
        .session
        .evidence_mark()
        .expect("screenshot mark recorded");
    match mark {
        EvidenceMark::ScreenshotRegion { module, step, .. } => {
            assert_eq!(module.as_deref(), Some("passed_mod"));
            assert_eq!(step, Some(1));
        }
        other => panic!("unexpected mark {other:?}"),
    }
}

#[test]
fn configured_selection_handles_module_step_and_fallbacks() {
    let jobs = jobs_with_timeline();
    let job = jobs.get(0).expect("job");
    assert_eq!(
        configured_selection(job, Some("passed_mod"), Some(1), (1, 2)),
        (0, 0)
    );
    assert_eq!(
        configured_selection(job, Some("passed_mod"), Some(2), (1, 2)),
        (0, 1)
    );
    assert_eq!(
        configured_selection(job, Some("passed_mod"), Some(99), (1, 2)),
        (0, 0)
    );
    assert_eq!(
        configured_selection(job, Some("missing"), Some(1), (1, 2)),
        (1, 2)
    );
    assert_eq!(configured_selection(job, None, Some(5), (1, 2)), (1, 2));
    assert_eq!(configured_selection(job, None, None, (1, 2)), (1, 2));
}

#[test]
fn screenshot_view_uses_module_and_step_options() {
    let jobs = jobs_with_timeline();
    let args = Args::try_parse_from([
        "control-room-game",
        "--screenshot",
        "/tmp/out.png",
        "--view",
        "needle",
        "--module",
        "passed_mod",
        "--step",
        "2",
    ])
    .expect("args");
    let config = Config::from_args(&args, "alice".to_string());
    let mut state = UiState::default();
    setup_initial_view(&config, &jobs, &mut state);
    let Overlay::Inspect(inspect) = &state.overlay else {
        panic!("expected inspect");
    };
    assert_eq!(inspect.module, 0);
    assert_eq!(inspect.step, 1);
    assert_eq!(inspect.screenshot, 0);
    assert!(inspect.show_needle);
    assert_eq!(inspect.log_jump_line, Some(3));
}

#[test]
fn audio_settings_load_persist_and_warn_without_overwrite() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("judgments.jsonl");
    let audio_path = audio_settings_path(&path);
    let saved = AudioSettings {
        music_volume: 0.4,
        effects_volume: 0.6,
        muted: true,
    };
    saved.save(&audio_path).expect("save");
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
    let mut state = UiState::default();
    initialize_state(&config, &jobs, &mut state);
    assert!(state.audio_settings.muted);
    assert_eq!(state.audio_settings.music_volume, 0.4);
    handle_action(UiAction::ToggleMute, &jobs, &config, &mut state, &tasks);
    assert!(!state.audio_settings.muted);
    assert!(!AudioSettings::load(&audio_path).expect("load").muted);
    handle_action(
        UiAction::AdjustMusic(0.2),
        &jobs,
        &config,
        &mut state,
        &tasks,
    );
    handle_action(
        UiAction::AdjustEffects(-0.2),
        &jobs,
        &config,
        &mut state,
        &tasks,
    );
    let stored = AudioSettings::load(&audio_path).expect("load");
    assert!((stored.music_volume - 0.6).abs() < 0.001);
    assert!((stored.effects_volume - 0.4).abs() < 0.001);
    state.pending_sounds.clear();
    state.overlay = Overlay::None;
    handle_action(UiAction::OpenInspect(0), &jobs, &config, &mut state, &tasks);
    assert_eq!(state.pending_sounds, vec![SoundEffect::InspectOpen]);

    fs::write(&audio_path, "{broken").expect("write corrupt");
    let mut broken = UiState::default();
    initialize_state(&config, &jobs, &mut broken);
    assert!(!broken.audio_settings_writable);
    assert!(broken.status.contains("could not read audio settings"));
    handle_action(UiAction::ToggleMute, &jobs, &config, &mut broken, &tasks);
    assert_eq!(fs::read_to_string(&audio_path).unwrap(), "{broken");
    assert!(broken.status.contains("not overwritten"));
}

fn test_judgment(job_id: u64, player: &str, cause: Cause) -> Judgment {
    Judgment {
        job_id,
        test_name: "jeos".to_string(),
        player: player.to_string(),
        definitions_version: "1".to_string(),
        blind_cause: cause,
        cause,
        evidence: Evidence::Decisive,
        evidence_mark: Some(EvidenceMark::ScreenshotRegion {
            screenshot: "screenshots/shot.png".to_string(),
            x: 1,
            y: 1,
            width: 10,
            height: 10,
            module: None,
            step: None,
        }),
        missing_reason: None,
        severity: Severity::NonCritical,
        cause_rating: CauseRating::Agree,
        bisect: GateRating::Right,
        restart: GateRating::Wrong,
        reasons: ReasonRating::Grounded,
        note: None,
    }
}

#[test]
fn imports_leaderboard_comparison_dossier_and_refresh_requests() {
    let dir = tempfile::tempdir().expect("tempdir");
    let local_path = dir.path().join("judgments.jsonl");
    let import_path = dir.path().join("import.jsonl");
    ocr_core::append_judgment(&local_path, &test_judgment(42, "alice", Cause::Test))
        .expect("local");
    ocr_core::append_judgment(&import_path, &test_judgment(42, "bob", Cause::Product))
        .expect("import");
    let missing_import = dir.path().join("missing.jsonl");
    let args = Args::try_parse_from([
        "control-room-game",
        "--judgments",
        local_path.to_str().unwrap_or("judgments.jsonl"),
        "--import",
        import_path.to_str().unwrap_or("import.jsonl"),
        "--import",
        missing_import.to_str().unwrap_or("missing.jsonl"),
        "--player",
        "alice",
    ])
    .expect("args");
    let config = Config::from_args(&args, "alice".to_string());
    let jobs = sample_jobs();
    let tasks = TaskQueue::default();
    let mut state = UiState::default();
    initialize_state(&config, &jobs, &mut state);
    assert_eq!(state.local_judgments.len(), 1);
    assert_eq!(state.imported_judgments.len(), 1);
    assert!(state.status.contains("import file not found"));
    assert_eq!(state.score, 10);
    assert_eq!(state.progression.personal_highscore, 10);
    assert_eq!(state.leaderboard.len(), 2);
    assert_eq!(state.comparisons.len(), 1);
    assert_eq!(state.comparisons[0].entries.len(), 1);
    assert!(!state.comparisons[0].entries[0].agrees_with_viewer);

    let mut inspect_state = state_with_inspect();
    handle_action(
        UiAction::ToggleDossier,
        &jobs,
        &config,
        &mut inspect_state,
        &tasks,
    );
    assert!(matches!(inspect_state.overlay, Overlay::Dossier));
    handle_action(
        UiAction::ToggleDossier,
        &jobs,
        &config,
        &mut inspect_state,
        &tasks,
    );
    assert!(matches!(inspect_state.overlay, Overlay::Inspect(_)));
    handle_action(
        UiAction::ToggleDossier,
        &jobs,
        &config,
        &mut inspect_state,
        &tasks,
    );
    handle_action(
        UiAction::CloseOverlay,
        &jobs,
        &config,
        &mut inspect_state,
        &tasks,
    );
    assert!(matches!(inspect_state.overlay, Overlay::Inspect(_)));

    state.pending_comments_refresh = false;
    handle_action(
        UiAction::RefreshComments,
        &jobs,
        &config,
        &mut state,
        &tasks,
    );
    assert!(state.pending_comments_refresh);
    state.pending_comments_refresh = false;
    let mut unjudged = state_with_inspect();
    unjudged.local_judgments.clear();
    handle_action(
        UiAction::RefreshComments,
        &jobs,
        &config,
        &mut unjudged,
        &tasks,
    );
    assert!(!unjudged.pending_comments_refresh);
    assert!(unjudged.status.contains("Judge a job"));

    let mut insufficient = test_judgment(43, "alice", Cause::Test);
    insufficient.evidence = Evidence::Insufficient;
    state.local_judgments.push(insufficient);
    state
        .contexts
        .insert(43, crate::state::JobContext::default());
    update_progression(&config, &mut state, true);
    assert!(state.toast_seconds > 0.0);
    assert!(state.toast_message.contains("Achievement unlocked"));
}

#[test]
fn reports_fetch_hint_when_no_snapshots_can_be_loaded() {
    let config = demo_config();
    let jobs = Jobs::default();
    let mut state = UiState::default();
    initialize_state(&config, &jobs, &mut state);
    assert!(state.status.contains("No failed openQA jobs"));
    assert!(
        state
            .status
            .contains("control-room fetch --data /nonexistent")
    );
    assert!(state.status.contains("/nonexistent"));
    let failure = snapshot_load_failure_status(&config.data_dir, "No such file or directory");
    assert!(failure.contains("Failed to load snapshots"));
    assert!(failure.contains("control-room fetch --data /nonexistent"));
    assert!(failure.contains("/nonexistent"));
    let default_dir = ocr_core::default_data_dir();
    let default_hint = snapshot_load_failure_status(&default_dir, "missing");
    assert!(default_hint.contains("run `control-room fetch` first"));
}
