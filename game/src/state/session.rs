use super::*;

pub(super) fn initial_screenshot(job_data: &JobData) -> usize {
    failing_screenshot_index(&job_data.snapshot).unwrap_or(0)
}

pub(super) fn configured_selection(
    job_data: &JobData,
    module_name: Option<&str>,
    step_number: Option<usize>,
    fallback: (usize, usize),
) -> (usize, usize) {
    let modules = timeline_modules(&job_data.snapshot);
    if modules.is_empty() {
        return fallback;
    }
    let (mut module_index, mut step_index) = fallback;
    if let Some(name) = module_name {
        let Some(index) = modules.iter().position(|module| module.name == name) else {
            return fallback;
        };
        module_index = index;
        if let Some((first, _)) = job_data
            .timeline
            .iter()
            .enumerate()
            .find(|(_, entry)| entry.module_index == index)
        {
            step_index = first;
        }
    }
    if let Some(requested) = step_number {
        let entries: Vec<(usize, &crate::model::TimelineStep)> = job_data
            .timeline
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.module_index == module_index)
            .collect();
        if let Some((index, _)) = entries
            .iter()
            .find(|(_, entry)| entry.detail.num == Some(requested as u64))
            .or_else(|| {
                if requested >= 1 {
                    entries.get(requested - 1)
                } else {
                    None
                }
            })
        {
            step_index = *index;
        }
    }
    (module_index, step_index)
}

pub(super) fn initial_selection(job_data: &JobData) -> (usize, usize) {
    let steps = if job_data.timeline.is_empty() {
        timeline_steps(&job_data.snapshot)
    } else {
        job_data.timeline.clone()
    };
    let step = first_failed_step_index(&steps);
    let module = steps.get(step).map(|entry| entry.module_index).unwrap_or(0);
    (module, step)
}

pub(super) fn selected_screenshot(job_data: &JobData, step: usize) -> Option<usize> {
    screenshot_for_step(job_data, step)
}

pub(super) fn screenshot_for_step(job_data: &JobData, step: usize) -> Option<usize> {
    let derived = if job_data.timeline.is_empty() {
        Some(timeline_steps(&job_data.snapshot))
    } else {
        None
    };
    let entries = derived.as_deref().unwrap_or(&job_data.timeline);
    let entry = entries.get(step)?;
    if let Some(screenshot) = entry.screenshot_index {
        return Some(screenshot);
    }
    entries[..step]
        .iter()
        .rev()
        .find(|candidate| {
            candidate.module_index == entry.module_index && candidate.screenshot_index.is_some()
        })
        .and_then(|candidate| candidate.screenshot_index)
        .or_else(|| {
            entries[..step]
                .iter()
                .rev()
                .find_map(|candidate| candidate.screenshot_index)
        })
        .or_else(|| {
            entries[step..]
                .iter()
                .find_map(|candidate| candidate.screenshot_index)
        })
}

pub(super) fn selected_step_log_line(job_data: &JobData, step: usize) -> Option<u32> {
    let derived = if job_data.timeline.is_empty() {
        Some(timeline_steps(&job_data.snapshot))
    } else {
        None
    };
    let entries = derived.as_deref().unwrap_or(&job_data.timeline);
    let entry = entries.get(step)?;
    if let Some(number) = entry.detail.num
        && let Some(source) = job_data.log_sources.first()
    {
        let marker = format!(",{},{}]", entry.module_name, number);
        if let Some(index) = source.lines.iter().position(|line| line.contains(&marker)) {
            return Some(source.original_line(index));
        }
    }
    let modules = timeline_modules(&job_data.snapshot);
    modules
        .get(entry.module_index)
        .and_then(|module| module.log_start_line)
}

pub(super) fn new_session(config: &Config, job_data: &JobData) -> JudgmentSession {
    let snapshot = &job_data.snapshot;
    let test_name = snapshot
        .test
        .clone()
        .unwrap_or_else(|| snapshot.name.clone());
    JudgmentSession::new(
        snapshot.job_id,
        test_name,
        config.player.clone(),
        snapshot.llm_comment.clone(),
    )
}

pub(super) fn start_judging(jobs: &Jobs, config: &Config, state: &mut UiState) {
    let Overlay::Inspect(inspect) = &state.overlay else {
        return;
    };
    let job = inspect.job;
    let screenshot = inspect.screenshot;
    let show_needle = inspect.show_needle;
    let log_source = inspect.log_source;
    let module = inspect.module;
    let step = inspect.step;
    if state.outcomes.get(job).copied() != Some(MachineOutcome::Fire) {
        state.status = "This job is already judged by you.".to_string();
        state.dirty = true;
        return;
    }
    let Some(job_data) = jobs.get(job) else {
        return;
    };
    if let Some(progress) = state
        .progress
        .get(&config.player, job_data.snapshot.job_id)
        .cloned()
    {
        match resume_judging(config, job, job_data, progress) {
            Ok(judge) => {
                state.overlay = Overlay::Judge(judge);
                state.status = "Resumed revealed judgment at rating.".to_string();
            }
            Err(error) => {
                state.status = format!(
                    "You already revealed this job but progress could not be restored: {error}"
                );
            }
        }
        state.dirty = true;
        return;
    }
    let session = new_session(config, job_data);
    let mut judge = JudgeState::new(
        job,
        session,
        screenshot,
        show_needle,
        log_source,
        module,
        step,
    );
    judge.log_scroll = inspect.log_scroll;
    judge.log_jump_line = inspect.log_jump_line;
    state.overlay = Overlay::Judge(judge);
    state.status.clear();
    state.dirty = true;
}

pub(super) fn resume_judging(
    config: &Config,
    job: usize,
    job_data: &JobData,
    progress: JobProgress,
) -> Result<JudgeState, String> {
    let mut session = new_session(config, job_data);
    if progress.evidence == Evidence::Insufficient {
        for _ in 0..3 {
            session.answer(false).map_err(|error| error.to_string())?;
        }
        let reason = progress
            .missing_reason
            .ok_or_else(|| "missing reason absent".to_string())?;
        session
            .choose_missing_reason(reason)
            .map_err(|error| error.to_string())?;
        session
            .choose_severity(progress.severity)
            .map_err(|error| error.to_string())?;
    } else {
        let cause_index = ocr_core::QUESTIONS
            .iter()
            .position(|question| question.cause == progress.blind_cause)
            .ok_or_else(|| "unknown blind cause".to_string())?;
        for index in 0..3 {
            if index < cause_index {
                session.answer(false).map_err(|error| error.to_string())?;
            } else {
                session.answer(true).map_err(|error| error.to_string())?;
                break;
            }
        }
        let mark = progress
            .evidence_mark
            .clone()
            .ok_or_else(|| "evidence mark absent".to_string())?;
        session
            .mark_evidence(mark)
            .map_err(|error| error.to_string())?;
        session
            .choose_severity(progress.severity)
            .map_err(|error| error.to_string())?;
    }
    session.reveal().map_err(|error| error.to_string())?;
    let step_count = job_data
        .timeline
        .len()
        .max(timeline_steps(&job_data.snapshot).len());
    let step = progress.step.min(step_count.saturating_sub(1));
    let module = progress.module;
    let mut judge = JudgeState::new(
        job,
        session,
        progress.screenshot,
        progress.show_needle,
        progress.log_source,
        module,
        step,
    );
    judge.revealed = Some(job_data.snapshot.llm_comment.clone());
    judge.rating = progress.rating;
    Ok(judge)
}

pub(super) fn persist_progress(config: &Config, state: &mut UiState) {
    if !config.persist {
        return;
    }
    let path = progress_sidecar_path(&config.judgments_path);
    if let Err(error) = state.progress.save(&path) {
        state.status = format!("Could not save progress: {error}");
    }
}

pub(super) fn skip_judging(jobs: &Jobs, state: &mut UiState) {
    let Overlay::Judge(judge) = &mut state.overlay else {
        return;
    };
    if judge.complete.is_some() {
        return;
    }
    if judge.revealed.is_some() || *judge.session.phase() == Phase::Rating {
        judge.error = Some(
            "Cannot skip after reveal; finish the rating or close to resume later.".to_string(),
        );
        state.dirty = true;
        return;
    }
    if let Err(error) = judge.session.skip() {
        judge.error = Some(error.to_string());
        state.dirty = true;
        return;
    }
    let job = judge.job;
    let screenshot = judge.screenshot;
    let show_needle = judge.show_needle;
    let log_source = judge.log_source;
    let module = judge.module;
    let step = judge.step;
    let log_scroll = judge.log_scroll;
    let log_jump_line = judge.log_jump_line;
    let job_id = jobs.get(job).map(|job| job.snapshot.job_id).unwrap_or(0);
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
    state.status = format!("Skipped job #{job_id}: no judgment recorded, fire remains.");
    state.dirty = true;
}

pub(super) fn select_log_line(jobs: &Jobs, state: &mut UiState, index: u32) {
    let (job, log_source) = match &state.overlay {
        Overlay::Judge(judge) if judge.complete.is_none() => (judge.job, judge.log_source),
        _ => return,
    };
    let Some(job_data) = jobs.get(job) else {
        return;
    };
    let source = job_data.log_sources.get(log_source).cloned();
    let changed = with_judge(state, |judge| {
        if *judge.session.phase() != Phase::MarkEvidence {
            return;
        }
        if judge.log_anchor.is_none() {
            judge.log_anchor = Some(index);
            judge.log_focus = Some(index);
        } else {
            judge.log_focus = Some(index);
        }
        if let (Some(anchor), Some(focus)) = (judge.log_anchor, judge.log_focus) {
            let (file, start_line, end_line) = match &source {
                Some(source) => (
                    source.mark_file(),
                    source.original_line(anchor.saturating_sub(1) as usize),
                    source.original_line(focus.saturating_sub(1) as usize),
                ),
                None => ("excerpt:autoinst-log.txt".to_string(), anchor, focus),
            };
            judge.pending_mark = Some(log_evidence_mark(&file, start_line, end_line));
            judge.error = None;
        }
        judge.drag = None;
    });
    if changed {
        state.dirty = true;
    }
}

pub(super) fn confirm_evidence(state: &mut UiState) {
    let mark = match &state.overlay {
        Overlay::Judge(judge) if judge.complete.is_none() => judge.pending_mark.clone(),
        _ => None,
    };
    let Some(mark) = mark else {
        if let Some(judge) = judge_mut(state) {
            judge.error = Some("Select log lines or drag a screenshot region first.".to_string());
            state.dirty = true;
        }
        return;
    };
    let result = {
        let Some(judge) = judge_mut(state) else {
            return;
        };
        judge.session.mark_evidence(mark)
    };
    if let Some(judge) = judge_mut(state) {
        match result {
            Ok(()) => {
                judge.pending_mark = None;
                judge.log_anchor = None;
                judge.log_focus = None;
                judge.drag = None;
                judge.error = None;
                state.pending_sounds.push(SoundEffect::EvidenceMark);
            }
            Err(error) => judge.error = Some(error.to_string()),
        }
    }
    state.dirty = true;
}

pub(super) fn finish_drag(jobs: &Jobs, state: &mut UiState, size: (f32, f32)) {
    let (job, screenshot, drag, selected_module, selected_step) = match &state.overlay {
        Overlay::Judge(judge) if judge.complete.is_none() => {
            let selected = jobs
                .get(judge.job)
                .and_then(|job_data| job_data.timeline.get(judge.step));
            (
                judge.job,
                judge.screenshot,
                judge.drag,
                selected.map(|entry| entry.module_name.clone()),
                selected.map(|entry| {
                    entry
                        .detail
                        .num
                        .unwrap_or_else(|| entry.step_index as u64 + 1)
                }),
            )
        }
        _ => return,
    };
    let Some(drag) = drag else {
        return;
    };
    let node_size = if drag.size.0.abs() > 1.0 && drag.size.1.abs() > 1.0 {
        drag.size
    } else {
        size
    };
    let end = if node_size.0.abs() > f32::EPSILON && node_size.1.abs() > f32::EPSILON {
        (
            drag.start.0 + drag.distance.0 / node_size.0,
            drag.start.1 + drag.distance.1 / node_size.1,
        )
    } else {
        drag.start
    };
    let mark = jobs.get(job).and_then(|job_data| {
        let image = job_data.screenshots.get(screenshot)?;
        letterbox_rect_f32(drag.start, end, node_size, image.size).map(|(x, y, width, height)| {
            EvidenceMark::ScreenshotRegion {
                screenshot: image.file.clone(),
                x,
                y,
                width,
                height,
                module: selected_module.clone(),
                step: selected_step,
            }
        })
    });
    let result = match (&mark, judge_mut(state)) {
        (Some(mark), Some(judge)) => Some(judge.session.mark_evidence(mark.clone())),
        _ => None,
    };
    if let Some(judge) = judge_mut(state) {
        judge.drag = None;
        match result {
            Some(Ok(())) => {
                judge.pending_mark = None;
                judge.log_anchor = None;
                judge.log_focus = None;
                judge.error = None;
                state.pending_sounds.push(SoundEffect::EvidenceMark);
            }
            Some(Err(error)) => judge.error = Some(error.to_string()),
            None => {
                judge.error =
                    Some("Drag a rectangle over the screenshot to mark evidence.".to_string())
            }
        }
    }
    state.dirty = true;
}
