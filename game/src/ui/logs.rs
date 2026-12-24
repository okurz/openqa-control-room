use super::*;

pub(super) fn spawn_log_line(
    scroll: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    text: String,
    rows: usize,
    background: Color,
    color: Color,
    click_line: Option<u32>,
) {
    let mut entity = scroll.spawn((
        Node {
            width: percent(100),
            height: px(rows as f32 * LOG_LINE_HEIGHT),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(background),
        Pickable::default(),
    ));
    if let Some(line_number) = click_line {
        entity.observe(
            move |click: On<PointerClick>,
                  jobs: Res<Jobs>,
                  config: Res<Config>,
                  mut state: ResMut<UiState>,
                  tasks: Res<TaskQueue>| {
                if click.button != PointerButton::Primary {
                    return;
                }
                handle_action(
                    UiAction::SelectLogLine(line_number),
                    &jobs,
                    &config,
                    &mut state,
                    &tasks,
                );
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

pub(super) fn build_log_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    inspect: &InspectState,
) {
    build_log_panel_view(parent, assets, job, inspect.log_source, None, false);
}

pub(super) fn build_log_panel_view(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    log_source: usize,
    selection: Option<(u32, u32)>,
    clickable: bool,
) {
    let source = job.log_sources.get(log_source);
    let title = source
        .map(|source| source.label.clone())
        .unwrap_or_else(|| "No log excerpt".to_string());
    let marker = source.and_then(|source| find_failure_line(&source.lines));
    let initial_scroll = match source {
        Some(source) => marker
            .map(|target| {
                log_scroll_offset(
                    &source.lines,
                    target,
                    LOG_WRAP_CHARS,
                    LOG_LINE_HEIGHT,
                    LOG_LINE_GAP,
                    0.0,
                )
            })
            .unwrap_or(0.0),
        None => 0.0,
    };
    parent
        .spawn((
            panel_node(Val::Px(0.0), 1.0, FlexDirection::Column),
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
                    spawn_button(
                        header,
                        assets,
                        "Next log [L]",
                        UiAction::CycleLogSource,
                        false,
                    );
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
                        row_gap: px(LOG_LINE_GAP),
                        ..default()
                    },
                    ScrollPosition(Vec2::new(0.0, initial_scroll)),
                ))
                .with_children(|scroll| {
                    if let Some(source) = source {
                        for (index, line) in source.lines.iter().enumerate() {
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
                    } else {
                        spawn_label(scroll, assets, "No log excerpt available", 14.0, TEXT_DIM);
                    }
                });
        });
}

pub(super) fn build_steps_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
) {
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
                format!(
                    "STEP OUTPUT ({} entries, from first failure)",
                    job.steps.len()
                ),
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
                        row_gap: px(5),
                        ..default()
                    },
                    ScrollPosition::default(),
                ))
                .with_children(|scroll| {
                    if job.steps.is_empty() {
                        spawn_label(scroll, assets, "No step text output", 14.0, TEXT_DIM);
                    }
                    for (index, entry) in job.steps.iter().enumerate() {
                        let wrapped = wrap_text(entry, STEP_WRAP_CHARS);
                        let rows = wrapped.len().max(1);
                        let text = wrapped.join("\n");
                        let first_failure = index == 0 && entry.contains("[fail]");
                        spawn_log_line(
                            scroll,
                            assets,
                            text,
                            rows,
                            if first_failure {
                                MARKER_BG
                            } else {
                                Color::NONE
                            },
                            Color::srgb(0.82, 0.88, 0.95),
                            None,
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
