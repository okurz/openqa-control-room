use super::*;

pub fn update_drag_overlay(
    state: Res<UiState>,
    mut query: Query<&mut Node, With<DragRectOverlay>>,
) {
    let active = match &state.overlay {
        Overlay::Judge(judge)
            if judge.complete.is_none() && matches!(judge.session.phase(), Phase::MarkEvidence) =>
        {
            judge
                .drag
                .map(|drag| drag_fraction_rect(drag.start, drag.distance, drag.size))
        }
        _ => None,
    };
    for mut node in &mut query {
        match active {
            Some((left, top, width, height)) => {
                node.display = Display::Flex;
                node.left = percent(left * 100.0);
                node.top = percent(top * 100.0);
                node.width = percent(width * 100.0);
                node.height = percent(height * 100.0);
            }
            None => node.display = Display::None,
        }
    }
}

pub fn scroll_panes(
    scroll: Res<AccumulatedMouseScroll>,
    hover_map: Res<HoverMap>,
    pane_query: Query<(&ScrollPane, &ComputedNode, &mut ScrollPosition)>,
    kinds: Query<&ScrollPane>,
    parents: Query<&ChildOf>,
    mut state: ResMut<UiState>,
) {
    let mut hovered: Option<PaneKind> = None;
    'outer: for pointer_map in hover_map.values() {
        for &entity in pointer_map.keys() {
            let mut cursor = entity;
            for _ in 0..16 {
                if let Ok(pane) = kinds.get(cursor) {
                    hovered = Some(pane.0);
                    break 'outer;
                }
                if let Ok(child_of) = parents.get(cursor) {
                    cursor = child_of.parent();
                } else {
                    break;
                }
            }
        }
    }
    state.hovered_pane = hovered;
    if scroll.delta.y == 0.0 || matches!(state.overlay, Overlay::None) {
        return;
    }
    let target = hovered.unwrap_or(PaneKind::Logs);
    let delta = match scroll.unit {
        MouseScrollUnit::Line => -scroll.delta.y * 30.0,
        MouseScrollUnit::Pixel => -scroll.delta.y,
    };
    let mut log_scroll = None;
    for (pane, computed, mut position) in pane_query {
        if pane.0 != target {
            continue;
        }
        if pane.0 == PaneKind::Timeline {
            let content = computed.content_size().x * computed.inverse_scale_factor();
            let viewport = computed.size().x * computed.inverse_scale_factor();
            position.x = crate::model::clamped_scroll(position.x, delta, content, viewport);
            continue;
        }
        let content = computed.content_size().y * computed.inverse_scale_factor();
        let viewport = computed.size().y * computed.inverse_scale_factor();
        position.y = crate::model::clamped_scroll(position.y, delta, content, viewport);
        if pane.0 == PaneKind::Logs {
            log_scroll = Some(position.y);
        }
    }
    if let Some(y) = log_scroll {
        match &mut state.overlay {
            Overlay::Inspect(inspect) => {
                if inspect.log_scroll != Some(y) {
                    inspect.log_scroll = Some(y);
                    state.dirty = true;
                }
            }
            Overlay::Judge(judge) => {
                if judge.log_scroll != Some(y) {
                    judge.log_scroll = Some(y);
                    state.dirty = true;
                }
            }
            Overlay::None | Overlay::Dossier | Overlay::PostSettings { .. } => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn handle_action_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut text_events: MessageReader<KeyboardInput>,
    jobs: Res<Jobs>,
    config: Res<Config>,
    tasks: Res<TaskQueue>,
    mut state: ResMut<UiState>,
) {
    let note_editing = matches!(
        &state.overlay,
        Overlay::Judge(judge) if judge.complete.is_none() && judge.rating.note_editing
    );
    let typed: Vec<String> = text_events
        .read()
        .filter(|event| event.state.is_pressed())
        .filter_map(|event| event.text.as_ref().map(|text| text.to_string()))
        .collect();
    if !config.interactive {
        return;
    }
    if note_editing {
        for text in typed {
            handle_action(
                UiAction::NoteInput(text),
                &jobs,
                &config,
                &mut state,
                &tasks,
            );
        }
        if keys.just_pressed(KeyCode::Backspace) {
            handle_action(UiAction::NoteBackspace, &jobs, &config, &mut state, &tasks);
        }
        if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Escape) {
            handle_action(UiAction::ToggleNote, &jobs, &config, &mut state, &tasks);
        }
        return;
    }
    let mut actions: Vec<UiAction> = Vec::new();
    if keys.just_pressed(KeyCode::Tab) && !matches!(state.overlay, Overlay::PostSettings { .. }) {
        actions.push(UiAction::ToggleDossier);
    }
    if keys.just_pressed(KeyCode::KeyM) {
        actions.push(UiAction::ToggleMute);
    }
    if keys.just_pressed(KeyCode::Comma) {
        actions.push(UiAction::AdjustMusic(-0.1));
    }
    if keys.just_pressed(KeyCode::Period) {
        actions.push(UiAction::AdjustMusic(0.1));
    }
    if keys.just_pressed(KeyCode::Minus) {
        actions.push(UiAction::AdjustEffects(-0.1));
    }
    if keys.just_pressed(KeyCode::Equal) {
        actions.push(UiAction::AdjustEffects(0.1));
    }
    match &state.overlay {
        Overlay::None => {
            if keys.just_pressed(KeyCode::KeyE)
                && let Some(job) = state.target_job
            {
                actions.push(UiAction::OpenInspect(job));
            }
        }
        Overlay::Inspect(_) => {
            if keys.any_just_pressed([KeyCode::Escape, KeyCode::KeyE]) {
                actions.push(UiAction::CloseOverlay);
            }
            if keys.just_pressed(KeyCode::ArrowLeft) {
                actions.push(UiAction::StepBy(-1));
            }
            if keys.just_pressed(KeyCode::ArrowRight) {
                actions.push(UiAction::StepBy(1));
            }
            if keys.just_pressed(KeyCode::BracketLeft) {
                actions.push(UiAction::ModuleBy(-1));
            }
            if keys.just_pressed(KeyCode::BracketRight) {
                actions.push(UiAction::ModuleBy(1));
            }
            if keys.just_pressed(KeyCode::Home) {
                actions.push(UiAction::LogToTop);
            }
            if keys.just_pressed(KeyCode::KeyN) {
                actions.push(UiAction::ToggleNeedle);
            }
            if keys.just_pressed(KeyCode::KeyL) {
                actions.push(UiAction::CycleLogSource);
            }
            if keys.just_pressed(KeyCode::KeyO) {
                actions.push(UiAction::OpenJobUrl);
            }
            if keys.just_pressed(KeyCode::KeyJ) {
                actions.push(UiAction::StartJudging);
            }
        }
        Overlay::Judge(judge) => {
            let complete = judge.complete.is_some();
            let phase = judge.session.phase().clone();
            if complete {
                let confirming = judge
                    .complete
                    .as_ref()
                    .is_some_and(|complete| complete.send_confirm);
                if confirming {
                    if keys.any_just_pressed([KeyCode::Enter, KeyCode::KeyY]) {
                        actions.push(UiAction::ConfirmPost);
                    }
                    if keys.any_just_pressed([KeyCode::Escape, KeyCode::KeyN]) {
                        actions.push(UiAction::CancelPost);
                    }
                } else {
                    if keys.any_just_pressed([KeyCode::Escape, KeyCode::KeyE]) {
                        actions.push(UiAction::CloseOverlay);
                    }
                    if keys.just_pressed(KeyCode::KeyC) {
                        actions.push(UiAction::CopyAndOpen);
                    }
                    if keys.just_pressed(KeyCode::KeyP) {
                        actions.push(UiAction::RequestPost);
                    }
                    if keys.just_pressed(KeyCode::KeyA) {
                        actions.push(UiAction::OpenPostSettings);
                    }
                    if keys.just_pressed(KeyCode::KeyB) {
                        actions.push(UiAction::ReportProductBug);
                    }
                    if keys.just_pressed(KeyCode::KeyT) {
                        actions.push(UiAction::ReportTestIssue);
                    }
                }
            } else {
                if keys.any_just_pressed([KeyCode::Escape, KeyCode::KeyE]) {
                    actions.push(UiAction::CloseOverlay);
                }
                if keys.just_pressed(KeyCode::KeyS) {
                    actions.push(UiAction::Skip);
                }
                if keys.just_pressed(KeyCode::ArrowLeft) {
                    actions.push(UiAction::StepBy(-1));
                }
                if keys.just_pressed(KeyCode::ArrowRight) {
                    actions.push(UiAction::StepBy(1));
                }
                if keys.just_pressed(KeyCode::BracketLeft) {
                    actions.push(UiAction::ModuleBy(-1));
                }
                if keys.just_pressed(KeyCode::BracketRight) {
                    actions.push(UiAction::ModuleBy(1));
                }
                if keys.just_pressed(KeyCode::Home) {
                    actions.push(UiAction::LogToTop);
                }
                if keys.just_pressed(KeyCode::KeyL) {
                    actions.push(UiAction::CycleLogSource);
                }
                if keys.just_pressed(KeyCode::KeyO) {
                    actions.push(UiAction::OpenJobUrl);
                }
                match phase {
                    Phase::Question { .. } => {
                        if keys.any_just_pressed([KeyCode::Digit1, KeyCode::KeyY]) {
                            actions.push(UiAction::AnswerQuestion(true));
                        }
                        if keys.any_just_pressed([KeyCode::Digit2, KeyCode::KeyN]) {
                            actions.push(UiAction::AnswerQuestion(false));
                        }
                    }
                    Phase::MarkEvidence => {
                        if keys.just_pressed(KeyCode::Enter) {
                            actions.push(UiAction::ConfirmEvidence);
                        }
                        if keys.just_pressed(KeyCode::Backspace) {
                            actions.push(UiAction::ClearEvidence);
                        }
                        if keys.just_pressed(KeyCode::KeyN) {
                            actions.push(UiAction::ToggleNeedle);
                        }
                    }
                    Phase::MissingReason => {
                        for (index, (reason, _)) in missing_reason_choices().into_iter().enumerate()
                        {
                            let key = match index {
                                0 => KeyCode::Digit1,
                                1 => KeyCode::Digit2,
                                _ => KeyCode::Digit3,
                            };
                            if keys.just_pressed(key) {
                                actions.push(UiAction::ChooseMissing(reason));
                            }
                        }
                    }
                    Phase::Severity => {
                        for (index, (severity, _)) in severity_choices().into_iter().enumerate() {
                            let key = match index {
                                0 => KeyCode::Digit1,
                                1 => KeyCode::Digit2,
                                _ => KeyCode::Digit3,
                            };
                            if keys.just_pressed(key) {
                                actions.push(UiAction::ChooseSeverity(severity));
                            }
                        }
                    }
                    Phase::BlindComplete => {
                        if keys.just_pressed(KeyCode::KeyR) {
                            actions.push(UiAction::Reveal);
                        }
                    }
                    Phase::Rating => {
                        if keys.just_pressed(KeyCode::KeyC) {
                            actions.push(UiAction::CycleCause);
                        }
                        if keys.just_pressed(KeyCode::KeyB) {
                            actions.push(UiAction::ToggleBisect);
                        }
                        if keys.just_pressed(KeyCode::KeyR) {
                            actions.push(UiAction::ToggleRestart);
                        }
                        if keys.just_pressed(KeyCode::KeyG) {
                            actions.push(UiAction::CycleReasons);
                        }
                        if keys.just_pressed(KeyCode::KeyN) {
                            actions.push(UiAction::ToggleNote);
                        }
                        if keys.just_pressed(KeyCode::Enter) {
                            actions.push(UiAction::SubmitRating);
                        }
                    }
                    Phase::Complete | Phase::Skipped => {}
                }
            }
        }
        Overlay::Dossier => {
            if keys.just_pressed(KeyCode::Escape) {
                actions.push(UiAction::CloseOverlay);
            }
            if keys.just_pressed(KeyCode::KeyR) {
                actions.push(UiAction::RefreshComments);
            }
            if keys.just_pressed(KeyCode::KeyA) {
                actions.push(UiAction::OpenPostSettings);
            }
        }
        Overlay::PostSettings { prompt: true } => {
            if keys.just_pressed(KeyCode::Escape) {
                actions.push(UiAction::CloseOverlay);
            }
            if keys.any_just_pressed([KeyCode::Enter, KeyCode::KeyY]) {
                actions.push(UiAction::EnableAutoPost);
            }
            if keys.just_pressed(KeyCode::KeyN) {
                actions.push(UiAction::DisableAutoPost);
            }
        }
        Overlay::PostSettings { prompt: false } => {
            if keys.any_just_pressed([KeyCode::Escape, KeyCode::KeyA, KeyCode::Tab]) {
                actions.push(UiAction::CloseOverlay);
            }
            if keys.any_just_pressed([KeyCode::Enter, KeyCode::KeyY]) {
                actions.push(UiAction::EnableAutoPost);
            }
            if keys.just_pressed(KeyCode::KeyD) {
                actions.push(UiAction::DisableAutoPost);
            }
        }
    }
    for action in actions {
        handle_action(action, &jobs, &config, &mut state, &tasks);
    }
}

pub fn drive_screenshot(
    mut commands: Commands,
    time: Res<Time>,
    config: Res<Config>,
    mut shot: ResMut<ScreenshotState>,
    mut exit: MessageWriter<AppExit>,
) {
    if !config.screenshot_mode() {
        return;
    }
    if shot.done {
        exit.write(AppExit::Success);
        return;
    }
    shot.frame += 1;
    if shot.frame >= 30 && time.elapsed_secs() >= 3.0 && !shot.requested {
        if let Some(path) = config.screenshot.clone() {
            shot.requested = true;
            commands.spawn(Screenshot::primary_window()).observe(
                move |captured: On<ScreenshotCaptured>, mut shot: ResMut<ScreenshotState>| {
                    let image = captured.image.clone();
                    match image.try_into_dynamic() {
                        Ok(dynamic) => {
                            if let Err(error) = dynamic.save(&path) {
                                eprintln!("failed to save screenshot {}: {error}", path.display());
                            }
                        }
                        Err(error) => eprintln!("failed to convert screenshot: {error}"),
                    }
                    shot.done = true;
                },
            );
        } else {
            shot.done = true;
        }
    }
    if shot.frame > 1800 {
        eprintln!("screenshot timed out");
        exit.write(AppExit::Success);
    }
}

pub fn mark_window_resize_dirty(
    window: Query<&Window, With<PrimaryWindow>>,
    mut last: Local<(u32, u32)>,
    mut state: ResMut<UiState>,
) {
    let Some(window) = window.iter().next() else {
        return;
    };
    let size = (
        window.width().round().max(1.0) as u32,
        window.height().round().max(1.0) as u32,
    );
    if *last != size {
        *last = size;
        state.dirty = true;
    }
}
