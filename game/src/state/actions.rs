use super::*;
use ocr_core::ReportActionKind;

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
        UiAction::StepBy(delta) => step_by(jobs, state, delta),
        UiAction::ModuleBy(delta) => module_by(jobs, state, delta),
        UiAction::SelectStep(index) => select_step(jobs, state, index),
        UiAction::SelectModule(index) => select_module(jobs, state, index),
        UiAction::LogToTop => log_to_top(state),
        UiAction::ToggleNeedle => toggle_needle(state),
        UiAction::CycleLogSource => cycle_log_source(jobs, state),
        UiAction::ToggleDossier => toggle_dossier(state),
        UiAction::RefreshComments => {
            let judged: BTreeSet<u64> = state
                .local_judgments
                .iter()
                .filter(|judgment| judgment.player == config.player)
                .map(|judgment| judgment.job_id)
                .collect();
            if judged.is_empty() {
                state.status = "Judge a job before refreshing others' comments.".to_string();
            } else if state.comments_refresh_in_flight {
                state.status = "Comment refresh already running.".to_string();
            } else {
                state.pending_comments_refresh = true;
                state.status = "Refreshing other players' comments...".to_string();
            }
            state.dirty = true;
        }
        UiAction::ToggleMute => {
            state.audio_settings.toggle_mute();
            if persist_audio_settings(config, state) {
                state.status = if state.audio_settings.muted {
                    "Audio muted".to_string()
                } else {
                    "Audio unmuted".to_string()
                };
            }
            state.dirty = true;
        }
        UiAction::AdjustMusic(delta) => {
            state.audio_settings.adjust_music(delta);
            persist_audio_settings(config, state);
            state.dirty = true;
        }
        UiAction::AdjustEffects(delta) => {
            state.audio_settings.adjust_effects(delta);
            persist_audio_settings(config, state);
            state.dirty = true;
        }
        UiAction::OpenJobUrl => {
            let job = match &state.overlay {
                Overlay::Inspect(inspect) => Some(inspect.job),
                Overlay::Judge(judge) => Some(judge.job),
                Overlay::None => state.target_job,
                Overlay::Dossier | Overlay::PostSettings { .. } => None,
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
            let mut revealed = false;
            if with_judge(state, |judge| match judge.session.reveal() {
                Ok(llm) => {
                    judge.revealed = Some(llm.clone());
                    judge.error = None;
                    revealed = true;
                }
                Err(error) => judge.error = Some(error.to_string()),
            }) {
                if revealed {
                    state.pending_sounds.push(SoundEffect::Reveal);
                }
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
            if config.posting_allowed()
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
        UiAction::OpenPostSettings => open_post_settings(config, state),
        UiAction::EnableAutoPost => enable_auto_post(config, state),
        UiAction::DisableAutoPost => disable_auto_post(config, state),
        UiAction::ReportProductBug => {
            open_report(ReportActionKind::ProductBug, jobs, config, state, tasks)
        }
        UiAction::ReportTestIssue => {
            open_report(ReportActionKind::TestIssue, jobs, config, state, tasks)
        }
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
    let (module, step) = initial_selection(job_data);
    let screenshot =
        selected_screenshot(job_data, step).unwrap_or_else(|| initial_screenshot(job_data));
    state.overlay = Overlay::Inspect(InspectState {
        job,
        screenshot,
        show_needle: false,
        log_source: 0,
        module,
        step,
        log_scroll: None,
        log_jump_line: None,
    });
    state.pending_sounds.push(SoundEffect::InspectOpen);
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
        Overlay::None | Overlay::Dossier | Overlay::PostSettings { .. } => false,
    };
    if changed {
        state.dirty = true;
    }
}

pub(super) fn toggle_needle(state: &mut UiState) {
    match &mut state.overlay {
        Overlay::Inspect(inspect) => inspect.show_needle = !inspect.show_needle,
        Overlay::Judge(judge) => judge.show_needle = !judge.show_needle,
        Overlay::None | Overlay::Dossier | Overlay::PostSettings { .. } => return,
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
        Overlay::None | Overlay::Dossier | Overlay::PostSettings { .. } => return,
    }
    state.dirty = true;
}

fn step_by(jobs: &Jobs, state: &mut UiState, delta: i32) {
    let changed = match &mut state.overlay {
        Overlay::Inspect(inspect) => {
            let Some(job_data) = jobs.get(inspect.job) else {
                return;
            };
            let len = job_data.timeline.len();
            if len == 0 {
                return;
            }
            let next = cycle_index(inspect.step.min(len - 1), delta, len);
            apply_step_index(
                job_data,
                next,
                &mut inspect.module,
                &mut inspect.step,
                &mut inspect.screenshot,
                &mut inspect.log_scroll,
                &mut inspect.log_jump_line,
            )
        }
        Overlay::Judge(judge) => {
            let Some(job_data) = jobs.get(judge.job) else {
                return;
            };
            let len = job_data.timeline.len();
            if len == 0 {
                return;
            }
            let old_shot = judge.screenshot;
            let next = cycle_index(judge.step.min(len - 1), delta, len);
            let changed = apply_step_index(
                job_data,
                next,
                &mut judge.module,
                &mut judge.step,
                &mut judge.screenshot,
                &mut judge.log_scroll,
                &mut judge.log_jump_line,
            );
            if changed {
                judge.drag = None;
                if old_shot != judge.screenshot
                    && matches!(
                        judge.pending_mark,
                        Some(EvidenceMark::ScreenshotRegion { .. })
                    )
                {
                    judge.pending_mark = None;
                }
            }
            changed
        }
        Overlay::None | Overlay::Dossier | Overlay::PostSettings { .. } => false,
    };
    if changed {
        state.dirty = true;
    }
}

fn module_by(jobs: &Jobs, state: &mut UiState, delta: i32) {
    let changed = match &mut state.overlay {
        Overlay::Inspect(inspect) => {
            let Some(job_data) = jobs.get(inspect.job) else {
                return;
            };
            apply_module_step(
                job_data,
                delta,
                true,
                &mut inspect.module,
                &mut inspect.step,
                &mut inspect.screenshot,
                &mut inspect.log_scroll,
                &mut inspect.log_jump_line,
            )
        }
        Overlay::Judge(judge) => {
            let Some(job_data) = jobs.get(judge.job) else {
                return;
            };
            let changed = apply_module_step(
                job_data,
                delta,
                true,
                &mut judge.module,
                &mut judge.step,
                &mut judge.screenshot,
                &mut judge.log_scroll,
                &mut judge.log_jump_line,
            );
            if changed {
                judge.drag = None;
                if matches!(
                    judge.pending_mark,
                    Some(EvidenceMark::ScreenshotRegion { .. })
                ) {
                    judge.pending_mark = None;
                }
            }
            changed
        }
        Overlay::None | Overlay::Dossier | Overlay::PostSettings { .. } => false,
    };
    if changed {
        state.dirty = true;
    }
}

fn select_module(jobs: &Jobs, state: &mut UiState, index: usize) {
    let changed = match &mut state.overlay {
        Overlay::Inspect(inspect) => {
            let Some(job_data) = jobs.get(inspect.job) else {
                return;
            };
            apply_module_index(
                job_data,
                index,
                &mut inspect.module,
                &mut inspect.step,
                &mut inspect.screenshot,
                &mut inspect.log_scroll,
                &mut inspect.log_jump_line,
            )
        }
        Overlay::Judge(judge) => {
            let Some(job_data) = jobs.get(judge.job) else {
                return;
            };
            let changed = apply_module_index(
                job_data,
                index,
                &mut judge.module,
                &mut judge.step,
                &mut judge.screenshot,
                &mut judge.log_scroll,
                &mut judge.log_jump_line,
            );
            if changed {
                judge.drag = None;
                if matches!(
                    judge.pending_mark,
                    Some(EvidenceMark::ScreenshotRegion { .. })
                ) {
                    judge.pending_mark = None;
                }
            }
            changed
        }
        Overlay::None | Overlay::Dossier | Overlay::PostSettings { .. } => false,
    };
    if changed {
        state.dirty = true;
    }
}

fn select_step(jobs: &Jobs, state: &mut UiState, index: usize) {
    let changed = match &mut state.overlay {
        Overlay::Inspect(inspect) => {
            let Some(job_data) = jobs.get(inspect.job) else {
                return;
            };
            apply_step_index(
                job_data,
                index,
                &mut inspect.module,
                &mut inspect.step,
                &mut inspect.screenshot,
                &mut inspect.log_scroll,
                &mut inspect.log_jump_line,
            )
        }
        Overlay::Judge(judge) => {
            let Some(job_data) = jobs.get(judge.job) else {
                return;
            };
            let old_shot = judge.screenshot;
            let changed = apply_step_index(
                job_data,
                index,
                &mut judge.module,
                &mut judge.step,
                &mut judge.screenshot,
                &mut judge.log_scroll,
                &mut judge.log_jump_line,
            );
            if changed {
                judge.drag = None;
                if old_shot != judge.screenshot
                    && matches!(
                        judge.pending_mark,
                        Some(EvidenceMark::ScreenshotRegion { .. })
                    )
                {
                    judge.pending_mark = None;
                }
            }
            changed
        }
        Overlay::None | Overlay::Dossier | Overlay::PostSettings { .. } => false,
    };
    if changed {
        state.dirty = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_module_step(
    job_data: &JobData,
    delta: i32,
    cycle: bool,
    module: &mut usize,
    step: &mut usize,
    screenshot: &mut usize,
    log_scroll: &mut Option<f32>,
    log_jump_line: &mut Option<u32>,
) -> bool {
    let modules = timeline_modules(&job_data.snapshot);
    if modules.is_empty() {
        return false;
    }
    let current = (*module).min(modules.len() - 1);
    let next = if cycle {
        cycle_index(current, delta, modules.len())
    } else {
        (current as i32 + delta).clamp(0, modules.len() as i32 - 1) as usize
    };
    apply_module_index(
        job_data,
        next,
        module,
        step,
        screenshot,
        log_scroll,
        log_jump_line,
    )
}

fn apply_module_index(
    job_data: &JobData,
    index: usize,
    module: &mut usize,
    step: &mut usize,
    screenshot: &mut usize,
    log_scroll: &mut Option<f32>,
    log_jump_line: &mut Option<u32>,
) -> bool {
    let modules = timeline_modules(&job_data.snapshot);
    if index >= modules.len() {
        return false;
    }
    *module = index;
    if let Some((step_index, _)) = job_data
        .timeline
        .iter()
        .enumerate()
        .find(|(_, entry)| entry.module_index == index)
    {
        *step = step_index;
    }
    if let Some(shot) = screenshot_for_step(job_data, *step) {
        *screenshot = shot;
    }
    *log_jump_line = selected_step_log_line(job_data, *step).or(modules[index].log_start_line);
    *log_scroll = None;
    true
}

fn apply_step_index(
    job_data: &JobData,
    index: usize,
    module: &mut usize,
    step: &mut usize,
    screenshot: &mut usize,
    log_scroll: &mut Option<f32>,
    log_jump_line: &mut Option<u32>,
) -> bool {
    if index >= job_data.timeline.len() {
        return false;
    }
    if *step == index {
        return false;
    }
    *step = index;
    if let Some(entry) = job_data.timeline.get(index) {
        *module = entry.module_index;
        if let Some(shot) = screenshot_for_step(job_data, index) {
            *screenshot = shot;
        }
        *log_jump_line = selected_step_log_line(job_data, index);
        *log_scroll = None;
    }
    true
}

fn log_to_top(state: &mut UiState) {
    match &mut state.overlay {
        Overlay::Inspect(inspect) => {
            inspect.log_jump_line = Some(1);
            inspect.log_scroll = None;
            state.dirty = true;
        }
        Overlay::Judge(judge) => {
            judge.log_jump_line = Some(1);
            judge.log_scroll = None;
            state.dirty = true;
        }
        Overlay::None | Overlay::Dossier | Overlay::PostSettings { .. } => {}
    }
}

fn persist_audio_settings(config: &Config, state: &mut UiState) -> bool {
    if !config.persist {
        return true;
    }
    if !state.audio_settings_writable {
        state.status = "Audio settings file unreadable; not overwritten".to_string();
        return false;
    }
    if let Err(error) = state.audio_settings.save(&state.audio_settings_path) {
        state.status = format!("Could not save audio settings: {error}");
        return false;
    }
    true
}

fn toggle_dossier(state: &mut UiState) {
    if matches!(state.overlay, Overlay::Dossier) {
        state.overlay = state
            .dossier_return
            .take()
            .map(|overlay| *overlay)
            .unwrap_or(Overlay::None);
    } else {
        let previous = std::mem::take(&mut state.overlay);
        state.dossier_return = Some(Box::new(previous));
        state.overlay = Overlay::Dossier;
    }
    state.dirty = true;
}

pub(super) fn close_overlay(state: &mut UiState) {
    match &state.overlay {
        Overlay::None => {}
        Overlay::Dossier => {
            toggle_dossier(state);
        }
        Overlay::PostSettings { .. } => {
            close_post_settings(state);
        }
        Overlay::Inspect(_) => {
            state.overlay = Overlay::None;
            state.pending_sounds.push(SoundEffect::InspectClose);
            state.status.clear();
            state.dirty = true;
        }
        Overlay::Judge(judge) => {
            let job = judge.job;
            let screenshot = judge.screenshot;
            let show_needle = judge.show_needle;
            let log_source = judge.log_source;
            let module = judge.module;
            let step = judge.step;
            let log_scroll = judge.log_scroll;
            let log_jump_line = judge.log_jump_line;
            let complete = judge.complete.is_some();
            state.pending_sounds.push(SoundEffect::InspectClose);
            if complete {
                state.overlay = Overlay::None;
                state.status.clear();
            } else {
                state.overlay = Overlay::Inspect(InspectState {
                    job,
                    screenshot,
                    show_needle,
                    log_source,
                    module,
                    step,
                    log_scroll,
                    log_jump_line,
                });
                state.status = "Left judging without recording a judgment.".to_string();
            }
            state.dirty = true;
        }
    }
}
