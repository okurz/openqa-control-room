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
    dismiss_auto_post_prompt(&jobs, &no_host, &mut state, &tasks);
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
    dismiss_auto_post_prompt(&jobs, &config, &mut restarted, &tasks);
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
fn auto_post_is_off_by_default_and_queues_after_submit_when_enabled() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("judgments.jsonl");
    let jobs = sample_jobs();
    let tasks = TaskQueue::default();

    let default_args = Args::try_parse_from([
        "control-room-game",
        "--judgments",
        path.to_str().unwrap_or("judgments.jsonl"),
        "--player",
        "alice",
    ])
    .expect("args");
    let default_config = Config::from_args(&default_args, "alice".to_string());
    let mut default_state = state_with_inspect();
    initialize_state(&default_config, &jobs, &mut default_state);
    finish_judging(&jobs, &default_config, &mut default_state, &tasks);
    assert_eq!(effective_auto_host(&default_config, &default_state), None);
    assert!(default_state.pending_post.is_none());
    assert!(default_state.outbox.entries.is_empty());
    assert!(!default_state.status.contains("Auto-post"));

    let auto_path = dir.path().join("auto-judgments.jsonl");
    let auto_args = Args::try_parse_from([
        "control-room-game",
        "--judgments",
        auto_path.to_str().unwrap_or("auto-judgments.jsonl"),
        "--player",
        "alice",
        "--auto-post",
        "http://localhost:9999/",
        "--transport",
        "builtin",
    ])
    .expect("args");
    let auto_config = Config::from_args(&auto_args, "alice".to_string());
    assert_eq!(
        auto_config.auto_post_host.as_deref(),
        Some("http://localhost:9999/")
    );
    assert_eq!(
        auto_config.transport,
        Some(ocr_core::PostTransport::Builtin)
    );
    let mut state = state_with_inspect();
    initialize_state(&auto_config, &jobs, &mut state);
    state
        .comment_ids
        .set("http://localhost:9999", "alice", 42, 77);
    finish_judging(&jobs, &auto_config, &mut state, &tasks);
    let comment = judge(&state)
        .complete
        .as_ref()
        .expect("complete")
        .comment
        .clone();
    assert_eq!(
        effective_auto_host(&auto_config, &state).as_deref(),
        Some("http://localhost:9999")
    );
    assert_eq!(state.outbox.entries.len(), 1);
    assert_eq!(state.outbox.entries[0].job_id, 42);
    assert_eq!(state.outbox.entries[0].text, comment);
    assert_eq!(state.outbox.entries[0].existing_id, Some(77));
    let request = state.pending_post.as_ref().expect("auto post request");
    assert_eq!(request.host, "http://localhost:9999");
    assert_eq!(request.job_id, 42);
    assert_eq!(request.player, "alice");
    assert_eq!(request.text, comment);
    assert_eq!(request.existing_id, Some(77));
    assert_eq!(request.transport, ocr_core::PostTransport::Builtin);
    assert!(state.post_in_flight);
    assert!(state.status.contains("Auto-post queued"));
    assert!(outbox_path(&auto_path).is_file());

    let finished = PostFinished {
        host: "http://localhost:9999".to_string(),
        player: "alice".to_string(),
        job_id: 42,
        comment: comment.clone(),
        url: "https://example.test/tests/42".to_string(),
        result: PostResult::Posted {
            id: 88,
            updated: true,
        },
    };
    assert!(apply_post_result(finished, &auto_config, &mut state).is_none());
    assert!(!state.post_in_flight);
    assert!(state.outbox.entries.is_empty());
    assert_eq!(
        state.comment_ids.get("http://localhost:9999", "alice", 42),
        Some(88)
    );
    assert!(state.status.contains("Auto-post posted"));
    assert!(state.status.contains("updated existing"));
    assert!(state.status.contains("Undo:"));
}

#[test]
fn auto_post_retries_failures_with_backoff_and_never_duplicates() {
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
        "--auto-post",
        "http://localhost:9999",
    ])
    .expect("args");
    let config = Config::from_args(&args, "alice".to_string());
    let mut state = state_with_inspect();
    initialize_state(&config, &jobs, &mut state);
    finish_judging(&jobs, &config, &mut state, &tasks);
    let comment = state
        .pending_post
        .as_ref()
        .expect("queued post")
        .text
        .clone();
    state.pending_post = None;
    state.post_in_flight = false;
    let now = ocr_core::unix_now();
    let failed = PostFinished {
        host: "http://localhost:9999".to_string(),
        player: "alice".to_string(),
        job_id: 42,
        comment,
        url: "https://example.test/tests/42".to_string(),
        result: PostResult::Failed("connection refused".to_string()),
    };
    assert!(apply_post_result(failed, &config, &mut state).is_none());
    assert!(!state.post_in_flight);
    assert_eq!(state.outbox.entries.len(), 1);
    let entry = &state.outbox.entries[0];
    assert_eq!(entry.attempts, 1);
    assert!(entry.next_attempt_at >= now + ocr_core::OUTBOX_BACKOFF_BASE_SECONDS);
    let retry_at = entry.next_attempt_at;
    assert!(state.status.contains("Auto-post failed"));
    assert!(state.status.contains("retrying"));

    assert!(!queue_next_auto_post(&config, &mut state, now));
    assert!(state.pending_post.is_none());
    assert!(queue_next_auto_post(&config, &mut state, retry_at));
    assert!(state.pending_post.is_some());
    assert!(state.post_in_flight);
    assert_eq!(state.outbox.entries.len(), 1);
    assert!(!queue_next_auto_post(&config, &mut state, retry_at + 100));
    let posted = PostFinished {
        host: "http://localhost:9999".to_string(),
        player: "alice".to_string(),
        job_id: 42,
        comment: "comment".to_string(),
        url: "https://example.test/tests/42".to_string(),
        result: PostResult::Posted {
            id: 99,
            updated: false,
        },
    };
    assert!(apply_post_result(posted, &config, &mut state).is_none());
    assert!(state.outbox.entries.is_empty());
    assert!(state.status.contains("Auto-post posted comment 99"));
    assert!(state.status.contains("Undo:"));
}

#[test]
fn auto_post_missing_credentials_falls_back_and_clears_outbox() {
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
        "--auto-post",
        "http://localhost:9999",
    ])
    .expect("args");
    let config = Config::from_args(&args, "alice".to_string());
    let mut state = state_with_inspect();
    initialize_state(&config, &jobs, &mut state);
    finish_judging(&jobs, &config, &mut state, &tasks);
    state.pending_post = None;
    state.post_in_flight = false;
    let fallback = apply_post_result(
        PostFinished {
            host: "http://localhost:9999".to_string(),
            player: "alice".to_string(),
            job_id: 42,
            comment: "comment".to_string(),
            url: "https://example.test/tests/42".to_string(),
            result: PostResult::MissingCredentials,
        },
        &config,
        &mut state,
    )
    .expect("clipboard fallback");
    assert_eq!(fallback.text, "comment");
    assert!(state.outbox.entries.is_empty());
    assert!(state.status.contains("Auto-post failed"));
    assert!(state.status.contains("no API credentials"));
}

#[test]
fn consent_settings_persist_toggle_and_require_consent_record() {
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
        "--host",
        "https://example.test/",
    ])
    .expect("args");
    let config = Config::from_args(&args, "alice".to_string());
    let mut state = UiState::default();
    initialize_state(&config, &jobs, &mut state);
    assert_eq!(effective_auto_host(&config, &state), None);
    assert_eq!(consent_host(&config, &state), "https://example.test");
    handle_action(
        UiAction::OpenPostSettings,
        &jobs,
        &config,
        &mut state,
        &tasks,
    );
    assert!(matches!(
        state.overlay,
        Overlay::PostSettings { prompt: false }
    ));
    handle_action(UiAction::CloseOverlay, &jobs, &config, &mut state, &tasks);
    assert!(matches!(state.overlay, Overlay::None));
    handle_action(
        UiAction::OpenPostSettings,
        &jobs,
        &config,
        &mut state,
        &tasks,
    );
    handle_action(UiAction::EnableAutoPost, &jobs, &config, &mut state, &tasks);
    assert_eq!(
        effective_auto_host(&config, &state).as_deref(),
        Some("https://example.test")
    );
    assert!(state.posting_settings.enabled);
    assert_eq!(
        state.posting_settings.consented_host.as_deref(),
        Some("https://example.test")
    );
    assert!(state.status.contains("Auto-post enabled"));
    let settings_sidecar = posting_settings_path(&path);
    assert!(settings_sidecar.is_file());
    let saved = PostingSettings::load(&settings_sidecar).expect("saved settings");
    assert!(saved.enabled);
    assert_eq!(saved.effective_enabled_host(), Some("https://example.test"));
    handle_action(
        UiAction::DisableAutoPost,
        &jobs,
        &config,
        &mut state,
        &tasks,
    );
    assert_eq!(effective_auto_host(&config, &state), None);
    assert!(state.auto_post_session_off);
    assert!(state.status.contains("Auto-post disabled"));
    assert!(!PostingSettings::load(&settings_sidecar).unwrap().enabled);

    let mut reloaded = UiState::default();
    initialize_state(&config, &jobs, &mut reloaded);
    assert_eq!(effective_auto_host(&config, &reloaded), None);
    fs::write(
        &settings_sidecar,
        r#"{"enabled":true,"host":"https://example.test","consented_host":"https://example.test","consent_version":0}"#,
    )
    .expect("write unconsented settings");
    initialize_state(&config, &jobs, &mut reloaded);
    assert!(reloaded.posting_settings.enabled);
    assert_eq!(effective_auto_host(&config, &reloaded), None);

    let mut imported = test_judgment(42, "bob", Cause::Test);
    imported.player = "bob".to_string();
    let import_path = dir.path().join("imported.jsonl");
    ocr_core::append_judgment(&import_path, &imported).expect("import");
    let import_args = Args::try_parse_from([
        "control-room-game",
        "--judgments",
        path.to_str().unwrap_or("judgments.jsonl"),
        "--player",
        "alice",
        "--import",
        import_path.to_str().unwrap_or("imported.jsonl"),
    ])
    .expect("args");
    let import_config = Config::from_args(&import_args, "alice".to_string());
    let mut import_state = UiState::default();
    initialize_state(&import_config, &jobs, &mut import_state);
    assert_eq!(effective_auto_host(&import_config, &import_state), None);
    assert!(import_state.pending_post.is_none());
}

#[test]
fn demo_benchmark_and_skip_modes_never_post() {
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
        "--demo",
        "--auto-post",
        "http://localhost:9999",
    ])
    .expect("args");
    let demo = Config::from_args(&args, "alice".to_string());
    assert!(!demo.posting_allowed());
    let mut state = state_with_inspect();
    initialize_state(&demo, &jobs, &mut state);
    assert_eq!(effective_auto_host(&demo, &state), None);
    handle_action(UiAction::EnableAutoPost, &jobs, &demo, &mut state, &tasks);
    assert!(!state.posting_settings.enabled);
    assert!(state.status.contains("unavailable"));
    finish_judging(&jobs, &demo, &mut state, &tasks);
    assert!(state.pending_post.is_none());
    assert!(state.outbox.entries.is_empty());

    fs::write(
        posting_settings_path(&path),
        r#"{"enabled":true,"host":"http://localhost:9999","consented_host":"http://localhost:9999","consent_version":1}"#,
    )
    .expect("write settings");
    let benchmark_args = Args::try_parse_from([
        "control-room-game",
        "--judgments",
        path.to_str().unwrap_or("judgments.jsonl"),
        "--player",
        "alice",
        "--benchmark",
        "0.5",
        "--auto-post",
        "http://localhost:9999",
    ])
    .expect("args");
    let benchmark = Config::from_args(&benchmark_args, "alice".to_string());
    assert!(!benchmark.posting_allowed());
    let mut bench_state = state_with_inspect();
    initialize_state(&benchmark, &jobs, &mut bench_state);
    assert!(!bench_state.posting_settings.enabled);
    assert_eq!(effective_auto_host(&benchmark, &bench_state), None);

    let auto_args = Args::try_parse_from([
        "control-room-game",
        "--judgments",
        path.to_str().unwrap_or("judgments.jsonl"),
        "--player",
        "alice",
        "--auto-post",
        "http://localhost:9999",
    ])
    .expect("args");
    let auto_config = Config::from_args(&auto_args, "alice".to_string());
    let mut skip_state = state_with_inspect();
    initialize_state(&auto_config, &jobs, &mut skip_state);
    handle_action(
        UiAction::StartJudging,
        &jobs,
        &auto_config,
        &mut skip_state,
        &tasks,
    );
    handle_action(UiAction::Skip, &jobs, &auto_config, &mut skip_state, &tasks);
    assert!(skip_state.pending_post.is_none());
    assert!(skip_state.outbox.entries.is_empty());
}

#[test]
fn auto_post_prompt_appears_after_first_judgment_and_skips_special_modes() {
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
        "--host",
        "https://example.test",
    ])
    .expect("args");
    let config = Config::from_args(&args, "alice".to_string());
    let mut state = state_with_inspect();
    initialize_state(&config, &jobs, &mut state);
    finish_judging(&jobs, &config, &mut state, &tasks);
    assert!(matches!(
        state.overlay,
        Overlay::PostSettings { prompt: true }
    ));
    let expected = match state.post_settings_return.as_deref() {
        Some(Overlay::Judge(judge)) => judge.complete.as_ref().expect("complete").comment.clone(),
        _ => panic!("expected completed judge behind prompt"),
    };
    assert_eq!(prompt_example_comment(&config, &state), expected);
    assert!(state.pending_post.is_none());
    assert!(state.outbox.entries.is_empty());
    assert!(
        !state
            .posting_settings
            .prompt_answered("https://example.test")
    );
    handle_action(UiAction::CloseOverlay, &jobs, &config, &mut state, &tasks);
    assert!(matches!(state.overlay, Overlay::Judge(_)));
    assert!(judge(&state).complete.is_some());
    assert!(
        !state
            .posting_settings
            .prompt_answered("https://example.test")
    );
    assert!(!posting_settings_path(&path).exists());

    let again_path = dir.path().join("again.jsonl");
    let again_args = Args::try_parse_from([
        "control-room-game",
        "--judgments",
        again_path.to_str().unwrap_or("again.jsonl"),
        "--player",
        "alice",
        "--host",
        "https://example.test",
    ])
    .expect("args");
    let again_config = Config::from_args(&again_args, "alice".to_string());
    let mut again_state = state_with_inspect();
    initialize_state(&again_config, &jobs, &mut again_state);
    finish_judging(&jobs, &again_config, &mut again_state, &tasks);
    assert!(matches!(
        again_state.overlay,
        Overlay::PostSettings { prompt: true }
    ));

    let auto_path = dir.path().join("auto.jsonl");
    let auto_args = Args::try_parse_from([
        "control-room-game",
        "--judgments",
        auto_path.to_str().unwrap_or("auto.jsonl"),
        "--player",
        "alice",
        "--auto-post",
        "http://localhost:9999",
    ])
    .expect("args");
    let auto_config = Config::from_args(&auto_args, "alice".to_string());
    let mut auto_state = state_with_inspect();
    initialize_state(&auto_config, &jobs, &mut auto_state);
    finish_judging(&jobs, &auto_config, &mut auto_state, &tasks);
    assert!(matches!(auto_state.overlay, Overlay::Judge(_)));
    assert!(auto_state.pending_post.is_some());
    assert_eq!(auto_state.outbox.entries.len(), 1);

    let demo_path = dir.path().join("demo.jsonl");
    let demo_args = Args::try_parse_from([
        "control-room-game",
        "--judgments",
        demo_path.to_str().unwrap_or("demo.jsonl"),
        "--player",
        "alice",
        "--host",
        "https://example.test",
        "--demo",
    ])
    .expect("args");
    let demo = Config::from_args(&demo_args, "alice".to_string());
    let mut demo_state = state_with_inspect();
    initialize_state(&demo, &jobs, &mut demo_state);
    finish_judging(&jobs, &demo, &mut demo_state, &tasks);
    assert!(matches!(demo_state.overlay, Overlay::Judge(_)));
    assert!(demo_state.pending_post.is_none());
    assert!(demo_state.outbox.entries.is_empty());

    let bench_path = dir.path().join("bench.jsonl");
    let bench_args = Args::try_parse_from([
        "control-room-game",
        "--judgments",
        bench_path.to_str().unwrap_or("bench.jsonl"),
        "--player",
        "alice",
        "--host",
        "https://example.test",
        "--benchmark",
        "0.5",
    ])
    .expect("args");
    let benchmark = Config::from_args(&bench_args, "alice".to_string());
    let mut bench_state = state_with_inspect();
    initialize_state(&benchmark, &jobs, &mut bench_state);
    finish_judging(&jobs, &benchmark, &mut bench_state, &tasks);
    assert!(matches!(bench_state.overlay, Overlay::Judge(_)));
    assert!(bench_state.pending_post.is_none());
    assert!(bench_state.outbox.entries.is_empty());

    let shot_path = dir.path().join("shot.png");
    let shot_judgments = dir.path().join("shot.jsonl");
    let shot_args = Args::try_parse_from([
        "control-room-game",
        "--screenshot",
        shot_path.to_str().unwrap_or("shot.png"),
        "--view",
        "complete",
        "--job",
        "42",
        "--judgments",
        shot_judgments.to_str().unwrap_or("shot.jsonl"),
        "--player",
        "alice",
        "--host",
        "https://example.test",
    ])
    .expect("args");
    let shot_config = Config::from_args(&shot_args, "alice".to_string());
    assert!(!shot_config.posting_allowed());
    let mut shot_state = UiState::default();
    initialize_state(&shot_config, &jobs, &mut shot_state);
    setup_initial_view(&shot_config, &jobs, &mut shot_state);
    assert!(matches!(shot_state.overlay, Overlay::Judge(_)));
    assert!(judge(&shot_state).complete.is_some());
    assert!(shot_state.pending_post.is_none());
    assert!(!shot_path.exists());
}

#[test]
fn auto_post_prompt_yes_enables_and_queues_first_judgment_once() {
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
        "--host",
        "https://example.test",
    ])
    .expect("args");
    let config = Config::from_args(&args, "alice".to_string());
    let mut state = state_with_inspect();
    initialize_state(&config, &jobs, &mut state);
    finish_judging(&jobs, &config, &mut state, &tasks);
    let expected = match state.post_settings_return.as_deref() {
        Some(Overlay::Judge(judge)) => judge.complete.as_ref().expect("complete").comment.clone(),
        _ => panic!("expected completed judge behind prompt"),
    };
    assert!(matches!(
        state.overlay,
        Overlay::PostSettings { prompt: true }
    ));
    assert!(state.outbox.entries.is_empty());
    handle_action(UiAction::EnableAutoPost, &jobs, &config, &mut state, &tasks);
    assert!(matches!(state.overlay, Overlay::Judge(_)));
    assert!(state.posting_settings.enabled);
    assert_eq!(
        state.posting_settings.prompt_host.as_deref(),
        Some("https://example.test")
    );
    assert_eq!(state.posting_settings.prompt_answer, Some(true));
    assert!(
        state
            .posting_settings
            .prompt_answered("https://example.test")
    );
    assert_eq!(
        effective_auto_host(&config, &state).as_deref(),
        Some("https://example.test")
    );
    let saved = PostingSettings::load(&posting_settings_path(&path)).expect("settings");
    assert!(saved.enabled);
    assert_eq!(saved.prompt_answer, Some(true));
    assert_eq!(saved.prompt_host.as_deref(), Some("https://example.test"));
    assert_eq!(state.outbox.entries.len(), 1);
    assert_eq!(state.outbox.entries[0].job_id, 42);
    assert_eq!(state.outbox.entries[0].text, expected);
    let request = state.pending_post.as_ref().expect("queued post");
    assert_eq!(request.job_id, 42);
    assert_eq!(request.text, expected);
    assert_eq!(request.host, "https://example.test");
    assert!(state.post_in_flight);
    assert!(state.status.contains("Auto-post queued"));

    let mut reloaded = UiState::default();
    initialize_state(&config, &jobs, &mut reloaded);
    assert!(
        reloaded
            .posting_settings
            .prompt_answered("https://example.test")
    );
    assert_eq!(
        effective_auto_host(&config, &reloaded).as_deref(),
        Some("https://example.test")
    );
}

#[test]
fn auto_post_prompt_no_persists_and_host_or_version_change_asks_again() {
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
        "--host",
        "https://example.test",
    ])
    .expect("args");
    let config = Config::from_args(&args, "alice".to_string());
    let mut state = state_with_inspect();
    initialize_state(&config, &jobs, &mut state);
    finish_judging(&jobs, &config, &mut state, &tasks);
    assert!(matches!(
        state.overlay,
        Overlay::PostSettings { prompt: true }
    ));
    handle_action(
        UiAction::DisableAutoPost,
        &jobs,
        &config,
        &mut state,
        &tasks,
    );
    assert!(matches!(state.overlay, Overlay::Judge(_)));
    assert!(!state.posting_settings.enabled);
    assert_eq!(state.posting_settings.prompt_answer, Some(false));
    assert_eq!(
        state.posting_settings.prompt_host.as_deref(),
        Some("https://example.test")
    );
    assert!(
        state
            .posting_settings
            .prompt_answered("https://example.test")
    );
    assert_eq!(effective_auto_host(&config, &state), None);
    assert!(state.pending_post.is_none());
    assert!(state.outbox.entries.is_empty());
    assert!(state.status.contains("won't ask again"));
    let saved = PostingSettings::load(&posting_settings_path(&path)).expect("settings");
    assert!(!saved.enabled);
    assert_eq!(saved.prompt_answer, Some(false));

    let mut next_state = state_with_inspect();
    initialize_state(&config, &jobs, &mut next_state);
    next_state.outcomes = vec![MachineOutcome::Fire];
    next_state.cases_left = 1;
    finish_judging(&jobs, &config, &mut next_state, &tasks);
    assert!(matches!(next_state.overlay, Overlay::Judge(_)));
    assert!(judge(&next_state).complete.is_some());

    let other_args = Args::try_parse_from([
        "control-room-game",
        "--judgments",
        path.to_str().unwrap_or("judgments.jsonl"),
        "--player",
        "alice",
        "--host",
        "https://other.test",
    ])
    .expect("args");
    let other_config = Config::from_args(&other_args, "alice".to_string());
    let mut other_state = state_with_inspect();
    initialize_state(&other_config, &jobs, &mut other_state);
    other_state.outcomes = vec![MachineOutcome::Fire];
    other_state.cases_left = 1;
    finish_judging(&jobs, &other_config, &mut other_state, &tasks);
    assert!(matches!(
        other_state.overlay,
        Overlay::PostSettings { prompt: true }
    ));
    assert!(
        !other_state
            .posting_settings
            .prompt_answered("https://other.test")
    );

    fs::write(
        posting_settings_path(&path),
        r#"{"enabled":false,"host":"https://other.test","consented_host":"https://other.test","consent_version":0,"prompt_host":"https://other.test","prompt_answer":false}"#,
    )
    .expect("write settings");
    let mut version_state = state_with_inspect();
    initialize_state(&other_config, &jobs, &mut version_state);
    version_state.outcomes = vec![MachineOutcome::Fire];
    version_state.cases_left = 1;
    finish_judging(&jobs, &other_config, &mut version_state, &tasks);
    assert!(matches!(
        version_state.overlay,
        Overlay::PostSettings { prompt: true }
    ));
}

#[test]
fn report_buttons_build_urls_for_product_and_test_verdicts() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("judgments.jsonl");
    let mut jobs = sample_jobs();
    let snapshot = &mut jobs.items[0].snapshot;
    snapshot
        .settings
        .insert("DISTRI".to_string(), "opensuse".to_string());
    snapshot
        .settings
        .insert("VERSION".to_string(), "Tumbleweed".to_string());
    snapshot
        .settings
        .insert("FLAVOR".to_string(), "NET".to_string());
    snapshot
        .settings
        .insert("ARCH".to_string(), "x86_64".to_string());
    snapshot
        .settings
        .insert("TEST".to_string(), "jeos".to_string());
    snapshot
        .settings
        .insert("BUILD".to_string(), "20261223".to_string());
    snapshot.failing_modules[0]
        .details
        .push(ocr_core::StepDetail {
            num: Some(3),
            result: Some("fail".to_string()),
            ..Default::default()
        });
    let tasks = TaskQueue::default();
    let args = Args::try_parse_from([
        "control-room-game",
        "--judgments",
        path.to_str().unwrap_or("judgments.jsonl"),
        "--player",
        "alice",
        "--host",
        "https://openqa.opensuse.org",
    ])
    .expect("args");
    let config = Config::from_args(&args, "alice".to_string());
    let mut state = state_with_inspect();
    finish_judging(&jobs, &config, &mut state, &tasks);
    dismiss_auto_post_prompt(&jobs, &config, &mut state, &tasks);
    let test_judge = judge(&state);
    let (module, step) = report_module_step(&jobs.items[0], test_judge);
    assert_eq!(module, "bootloader_uefi");
    assert_eq!(step, 3);
    let test_url = report_url(
        ocr_core::ReportActionKind::TestIssue,
        &config.host,
        &jobs.items[0],
        test_judge,
    )
    .expect("test issue url");
    assert!(test_url.starts_with("https://progress.opensuse.org/projects/openqatests/issues/new?"));
    assert!(
        report_url(
            ocr_core::ReportActionKind::ProductBug,
            &config.host,
            &jobs.items[0],
            test_judge
        )
        .is_none()
    );

    let mut product_state = state_with_inspect();
    finish_judging(&jobs, &config, &mut product_state, &tasks);
    dismiss_auto_post_prompt(&jobs, &config, &mut product_state, &tasks);
    if let Overlay::Judge(judge) = &mut product_state.overlay
        && let Some(complete) = &mut judge.complete
    {
        complete.judgment.cause = Cause::Product;
        complete.judgment.blind_cause = Cause::Product;
        complete.judgment.evidence = Evidence::Decisive;
        complete.judgment.evidence_mark = Some(EvidenceMark::ScreenshotRegion {
            screenshot: "screenshots/shot.png".to_string(),
            x: 1,
            y: 2,
            width: 3,
            height: 4,
            module: Some("bootloader_uefi".to_string()),
            step: Some(3),
        });
    }
    let product_judge = judge(&product_state);
    let product_url = report_url(
        ocr_core::ReportActionKind::ProductBug,
        &config.host,
        &jobs.items[0],
        product_judge,
    )
    .expect("product url");
    assert!(product_url.starts_with("https://bugzilla.opensuse.org/enter_bug.cgi?"));
    assert!(
        report_url(
            ocr_core::ReportActionKind::TestIssue,
            &config.host,
            &jobs.items[0],
            product_judge
        )
        .is_none()
    );

    let no_complete = JudgeState::new(
        0,
        crate::state::session::new_session(&config, &jobs.items[0]),
        0,
        false,
        0,
        0,
        0,
    );
    assert!(
        report_url(
            ocr_core::ReportActionKind::TestIssue,
            &config.host,
            &jobs.items[0],
            &no_complete
        )
        .is_none()
    );

    let mut blank_host = config.clone();
    blank_host.host = " ".to_string();
    handle_action(
        UiAction::ReportTestIssue,
        &jobs,
        &blank_host,
        &mut state,
        &tasks,
    );
    assert!(state.status.contains("unavailable"));
    handle_action(
        UiAction::ReportProductBug,
        &jobs,
        &config,
        &mut state,
        &tasks,
    );
    assert!(state.status.contains("not available"));
}

#[test]
fn imported_judgments_and_progress_sidecar_are_bounded() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("judgments.jsonl");
    let import_path = dir.path().join("imported.jsonl");
    let line = serde_json::to_string(&test_judgment(42, "bob", Cause::Test)).expect("json");
    let mut content = String::new();
    for _ in 0..MAX_IMPORTED_JUDGMENTS + 5 {
        content.push_str(&line);
        content.push('\n');
    }
    fs::write(&import_path, content).expect("write import");
    let args = Args::try_parse_from([
        "control-room-game",
        "--judgments",
        path.to_str().unwrap_or("judgments.jsonl"),
        "--player",
        "alice",
        "--import",
        import_path.to_str().unwrap_or("imported.jsonl"),
    ])
    .expect("args");
    let config = Config::from_args(&args, "alice".to_string());
    let jobs = sample_jobs();
    let mut state = UiState::default();
    initialize_state(&config, &jobs, &mut state);
    assert_eq!(state.imported_judgments.len(), MAX_IMPORTED_JUDGMENTS);
    assert!(state.status.contains("import bounded"));

    let progress = |job_id: u64| JobProgress {
        job_id,
        player: "alice".to_string(),
        blind_cause: Cause::Test,
        evidence: Evidence::Decisive,
        evidence_mark: None,
        missing_reason: None,
        severity: Severity::NonCritical,
        screenshot: 0,
        show_needle: false,
        log_source: 0,
        module: 0,
        step: 0,
        rating: RatingDraft::default(),
    };
    let mut store = ProgressStore::default();
    for index in 0..MAX_PROGRESS_ENTRIES + 5 {
        store.insert(progress(10_000 + index as u64));
    }
    assert_eq!(store.len(), MAX_PROGRESS_ENTRIES);
    let mut kept = ProgressStore::default();
    kept.insert(progress(42));
    kept.insert(progress(43));
    kept.retain_jobs(&[42].into_iter().collect());
    assert_eq!(kept.len(), 1);
    assert!(kept.get("alice", 42).is_some());
    assert!(kept.get("alice", 43).is_none());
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
