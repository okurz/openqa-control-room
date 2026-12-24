use super::*;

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

pub(super) fn with_judge(state: &mut UiState, action: impl FnOnce(&mut JudgeState)) -> bool {
    if let Overlay::Judge(judge) = &mut state.overlay {
        action(judge);
        true
    } else {
        false
    }
}

pub(super) fn judge_mut(state: &mut UiState) -> Option<&mut JudgeState> {
    match &mut state.overlay {
        Overlay::Judge(judge) => Some(judge),
        _ => None,
    }
}

pub(super) fn open_inspect(jobs: &Jobs, state: &mut UiState, job: usize) {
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

pub(super) fn cycle_screenshot(jobs: &Jobs, state: &mut UiState, delta: i32) {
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

pub(super) fn toggle_needle(state: &mut UiState) {
    match &mut state.overlay {
        Overlay::Inspect(inspect) => inspect.show_needle = !inspect.show_needle,
        Overlay::Judge(judge) => judge.show_needle = !judge.show_needle,
        Overlay::None => return,
    }
    state.dirty = true;
}

pub(super) fn cycle_log_source(jobs: &Jobs, state: &mut UiState) {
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

pub(super) fn close_overlay(state: &mut UiState) {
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
