use super::*;

fn spawn_line_node(
    scroll: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    text: String,
    height: f32,
    background: Color,
    color: Color,
    action: Option<UiAction>,
) {
    let mut entity = scroll.spawn((
        Node {
            width: percent(100),
            height: px(height),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(background),
        Pickable::default(),
    ));
    if let Some(action) = action {
        entity.observe(
            move |click: On<PointerClick>,
                  jobs: Res<Jobs>,
                  config: Res<Config>,
                  mut state: ResMut<UiState>,
                  tasks: Res<TaskQueue>| {
                if click.button != PointerButton::Primary {
                    return;
                }
                handle_action(action.clone(), &jobs, &config, &mut state, &tasks);
            },
        );
    }
    entity.with_children(|row| {
        row.spawn((
            Text::new(text),
            TextLayout::new(Justify::Left, LineBreak::NoWrap),
            text_font(assets, 12.5),
            TextColor(color),
            Pickable::IGNORE,
        ));
    });
}

pub(super) fn spawn_log_line(
    scroll: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    text: String,
    rows: usize,
    background: Color,
    color: Color,
    click_line: Option<u32>,
) {
    spawn_line_node(
        scroll,
        assets,
        text,
        rows as f32 * LOG_LINE_HEIGHT + LOG_LINE_GAP,
        background,
        color,
        click_line.map(UiAction::SelectLogLine),
    );
}

pub(super) fn build_log_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    inspect: &InspectState,
) {
    build_log_panel_view(
        parent,
        assets,
        job,
        inspect.log_source,
        None,
        false,
        inspect.log_scroll,
        inspect.log_jump_line,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_log_panel_view(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    log_source: usize,
    selection: Option<(u32, u32)>,
    clickable: bool,
    log_scroll: Option<f32>,
    log_jump_line: Option<u32>,
) {
    let source = job.log_sources.get(log_source);
    let title = source
        .map(|source| source.label.clone())
        .unwrap_or_else(|| "No log excerpt".to_string());
    let marker = source.and_then(|source| find_failure_line(&source.lines));
    let heights = source
        .map(|source| {
            log_line_heights(&source.lines, LOG_WRAP_CHARS, LOG_LINE_HEIGHT, LOG_LINE_GAP)
        })
        .unwrap_or_default();
    let initial_scroll = if let Some(scroll) = log_scroll {
        scroll
    } else if let Some(line) = log_jump_line {
        log_scroll_for_line(&heights, line.saturating_sub(1) as usize)
    } else {
        source
            .and_then(|source| {
                marker.map(|target| {
                    log_scroll_offset(
                        &source.lines,
                        target,
                        LOG_WRAP_CHARS,
                        LOG_LINE_HEIGHT,
                        LOG_LINE_GAP,
                        0.0,
                    )
                })
            })
            .unwrap_or(0.0)
    };
    let (visible_start, visible_end) = visible_log_lines(
        &heights,
        initial_scroll,
        LOG_VIEWPORT_HEIGHT,
        LOG_VISIBLE_BUFFER,
    );
    let total_height: f32 = heights.iter().sum();
    let top_spacer = log_scroll_for_line(&heights, visible_start);
    let bottom_spacer = (total_height - log_scroll_for_line(&heights, visible_end)).max(0.0);
    parent
        .spawn((
            panel_node(Val::Px(0.0), 1.8, FlexDirection::Column),
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Row,
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        column_gap: px(8),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|header| {
                    spawn_label(
                        header,
                        assets,
                        format!(
                            "LOG  {title}  ({} of {})",
                            if job.log_sources.is_empty() {
                                0
                            } else {
                                log_source + 1
                            },
                            job.log_sources.len()
                        ),
                        13.5,
                        TEXT_ACCENT,
                    );
                    header
                        .spawn((
                            Node {
                                flex_direction: FlexDirection::Row,
                                column_gap: px(6),
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            Pickable::IGNORE,
                        ))
                        .with_children(|buttons| {
                            spawn_button(buttons, assets, "Top [Home]", UiAction::LogToTop, false);
                            spawn_button(
                                buttons,
                                assets,
                                "Next log [L]",
                                UiAction::CycleLogSource,
                                false,
                            );
                        });
                });
            panel
                .spawn((
                    ScrollPane(PaneKind::Logs),
                    Node {
                        width: percent(100),
                        height: px(0),
                        flex_grow: 1.0,
                        min_height: px(0),
                        overflow: Overflow::scroll_y(),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    ScrollPosition(Vec2::new(0.0, initial_scroll)),
                ))
                .with_children(|scroll| {
                    if let Some(source) = source {
                        if top_spacer > 0.0 {
                            scroll.spawn((
                                Node {
                                    width: percent(100),
                                    height: px(top_spacer),
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                                Pickable::IGNORE,
                            ));
                        }
                        for index in visible_start..visible_end {
                            let Some(line) = source.lines.get(index) else {
                                continue;
                            };
                            let line_number = (index + 1) as u32;
                            let selected = clickable
                                && selection.is_some_and(|(start, end)| {
                                    line_number >= start && line_number <= end
                                });
                            let wrapped = wrap_text(line, LOG_WRAP_CHARS);
                            let rows = wrapped.len().max(1);
                            let text = format!(
                                "{:>4}  {}",
                                source.original_line(index),
                                wrapped.join("\n      ")
                            );
                            let is_marker = marker == Some(index);
                            let background = if selected {
                                Color::srgba(0.9, 0.48, 0.16, 0.45)
                            } else if is_marker {
                                MARKER_BG
                            } else {
                                Color::NONE
                            };
                            let color = if selected {
                                Color::srgb(1.0, 0.95, 0.85)
                            } else if is_marker {
                                Color::srgb(0.96, 0.99, 1.0)
                            } else {
                                Color::srgb(0.78, 0.86, 0.95)
                            };
                            spawn_log_line(
                                scroll,
                                assets,
                                text,
                                rows,
                                background,
                                color,
                                if clickable { Some(line_number) } else { None },
                            );
                        }
                        if bottom_spacer > 0.0 {
                            scroll.spawn((
                                Node {
                                    width: percent(100),
                                    height: px(bottom_spacer),
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                                Pickable::IGNORE,
                            ));
                        }
                    } else {
                        spawn_label(scroll, assets, "No log excerpt available", 14.0, TEXT_DIM);
                    }
                });
        });
}

pub(super) fn build_timeline_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    current_module: usize,
) {
    let modules = timeline_modules(&job.snapshot);
    if modules.is_empty() {
        return;
    }
    parent
        .spawn((
            Node {
                width: percent(100),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(5)),
                border: px(1).all(),
                border_radius: BorderRadius::all(px(4)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            spawn_label(
                panel,
                assets,
                format!(
                    "MODULES {}/{} — scroll sideways for more",
                    (current_module + 1).min(modules.len()),
                    modules.len()
                ),
                10.5,
                TEXT_ACCENT,
            );
            panel
                .spawn((
                    ScrollPane(PaneKind::Timeline),
                    Node {
                        width: percent(100),
                        height: px(24),
                        overflow: Overflow::scroll_x(),
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::NoWrap,
                        align_items: AlignItems::Center,
                        column_gap: px(4),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ScrollPosition::default(),
                    Pickable::default(),
                ))
                .with_children(|row| {
                    for (index, module) in modules.iter().enumerate() {
                        spawn_chip(
                            row,
                            assets,
                            format!("{} [{}]", module.name, module.result),
                            UiAction::SelectModule(index),
                            index == current_module,
                        );
                    }
                });
        });
}

pub(super) fn build_steps_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    selected_step: usize,
) {
    let initial_scroll = step_entries_scroll_offset(
        &job.steps,
        selected_step,
        STEP_WRAP_CHARS,
        LOG_LINE_HEIGHT,
        STEP_LINE_GAP,
    );
    parent
        .spawn((
            panel_node(Val::Px(0.0), 1.0, FlexDirection::Column),
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            spawn_label(
                panel,
                assets,
                format!("STEP OUTPUT ({} steps)", job.steps.len()),
                13.5,
                TEXT_ACCENT,
            );
            panel
                .spawn((
                    ScrollPane(PaneKind::Steps),
                    Node {
                        width: percent(100),
                        height: px(0),
                        flex_grow: 1.0,
                        min_height: px(0),
                        overflow: Overflow::scroll_y(),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    ScrollPosition(Vec2::new(0.0, initial_scroll)),
                ))
                .with_children(|scroll| {
                    if job.steps.is_empty() {
                        spawn_label(scroll, assets, "No step text output", 14.0, TEXT_DIM);
                    }
                    for (index, entry) in job.steps.iter().enumerate() {
                        let wrapped = wrap_text(entry, STEP_WRAP_CHARS);
                        let rows = wrapped.len().max(1);
                        let text = wrapped.join("\n");
                        let selected = index == selected_step;
                        spawn_line_node(
                            scroll,
                            assets,
                            text,
                            rows as f32 * LOG_LINE_HEIGHT + STEP_LINE_GAP,
                            if selected { MARKER_BG } else { Color::NONE },
                            if selected {
                                Color::srgb(0.96, 0.99, 1.0)
                            } else {
                                Color::srgb(0.82, 0.88, 0.95)
                            },
                            Some(UiAction::SelectStep(index)),
                        );
                    }
                });
        });
}

pub(super) fn spawn_wrapped(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    value: &str,
    size: f32,
    color: Color,
    width: usize,
) {
    let max_chars = ((570.0 / (size * 0.61)).floor() as usize).max(1);
    let text = wrap_text(value, width.min(max_chars)).join("\n");
    parent.spawn((
        Text::new(text),
        TextLayout::new(Justify::Left, LineBreak::NoWrap),
        text_font(assets, size),
        TextColor(color),
        Pickable::IGNORE,
    ));
}
