use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn build_evidence_left(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    screenshot_index: usize,
    show_needle: bool,
    drag_enabled: bool,
    sizing: EvidenceSizing,
    step: usize,
) {
    parent
        .spawn((
            Node {
                width: percent(52),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                min_width: px(0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|left| {
            build_screenshot_panel(
                left,
                assets,
                job,
                screenshot_index,
                show_needle,
                drag_enabled,
                sizing,
                step,
            );
            left.spawn((
                Node {
                    width: percent(100),
                    height: px(0),
                    flex_grow: 1.0,
                    min_height: px(0),
                    flex_direction: FlexDirection::Row,
                    column_gap: px(8),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|lower| {
                build_facts_panel(lower, assets, job);
            });
        });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_screenshot_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    screenshot_index: usize,
    show_needle: bool,
    drag_enabled: bool,
    sizing: EvidenceSizing,
    step: usize,
) {
    let total = job.screenshots.len();
    let current = screenshot_index.min(total.saturating_sub(1));
    let needle_index = show_needle
        .then(|| needle_for_screenshot(&job.snapshot, current))
        .flatten();
    let shown_needle =
        needle_index.and_then(|index| job.needles.get(index).map(|image| (index, image)));
    parent
        .spawn((
            panel_node(Val::Px(sizing.panel_height), 0.0, FlexDirection::Column),
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        height: px(0),
                        flex_grow: 1.0,
                        min_height: px(0),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|area| {
                    if show_needle {
                        if let Some((index, image)) = shown_needle {
                            let (width, height) = fit_size(
                                image.size,
                                sizing.image_max_width,
                                sizing.image_max_height,
                            );
                            area.spawn((
                                Node {
                                    width: px(width),
                                    height: px(height),
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                                Pickable::IGNORE,
                            ))
                            .with_children(|frame| {
                                frame.spawn((
                                    ImageNode::new(image.handle.clone()),
                                    Node {
                                        width: percent(100),
                                        height: percent(100),
                                        ..default()
                                    },
                                    Pickable::IGNORE,
                                ));
                                for needle_area in areas_for_screenshot(&job.snapshot, current) {
                                    let Some((left, top, width, height)) =
                                        needle_area_rect(&needle_area, image.size)
                                    else {
                                        continue;
                                    };
                                    let (fill, border) = match needle_area_kind(&needle_area) {
                                        NeedleAreaKind::Match => (
                                            Color::srgba(0.2, 1.0, 0.4, 0.18),
                                            Color::srgb(0.3, 1.0, 0.55),
                                        ),
                                        NeedleAreaKind::Exclude => (
                                            Color::srgba(1.0, 0.2, 0.15, 0.2),
                                            Color::srgb(1.0, 0.45, 0.35),
                                        ),
                                    };
                                    frame.spawn((
                                        Node {
                                            position_type: PositionType::Absolute,
                                            left: percent(left * 100.0),
                                            top: percent(top * 100.0),
                                            width: percent(width * 100.0),
                                            height: percent(height * 100.0),
                                            border: px(2).all(),
                                            ..default()
                                        },
                                        BackgroundColor(fill),
                                        BorderColor::all(border),
                                        Pickable::IGNORE,
                                    ));
                                }
                            });
                            let _ = index;
                        } else {
                            spawn_label(area, assets, "No needle image", 18.0, TEXT_DIM);
                        }
                    } else if let Some(image) = job.screenshots.get(current) {
                        let (width, height) =
                            fit_size(image.size, sizing.image_max_width, sizing.image_max_height);
                        if drag_enabled {
                            area.spawn((
                                Node {
                                    width: px(width),
                                    height: px(height),
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                                Pickable::default(),
                            ))
                            .observe(
                                |event: On<PointerDragStart>,
                                 nodes: Query<&ComputedNode>,
                                 jobs: Res<Jobs>,
                                 config: Res<Config>,
                                 mut state: ResMut<UiState>,
                                 tasks: Res<TaskQueue>| {
                                    let Some(pos) = event.hit.position else {
                                        return;
                                    };
                                    let size = nodes
                                        .get(event.entity)
                                        .map(|node| {
                                            let size = node.size();
                                            (size.x.max(1.0), size.y.max(1.0))
                                        })
                                        .unwrap_or((1.0, 1.0));
                                    handle_action(
                                        UiAction::DragStart {
                                            pos: (pos.x, pos.y),
                                            size,
                                        },
                                        &jobs,
                                        &config,
                                        &mut state,
                                        &tasks,
                                    );
                                },
                            )
                            .observe(
                                |event: On<PointerDrag>,
                                 jobs: Res<Jobs>,
                                 config: Res<Config>,
                                 mut state: ResMut<UiState>,
                                 tasks: Res<TaskQueue>| {
                                    let distance = event.distance;
                                    handle_action(
                                        UiAction::DragUpdate {
                                            distance: (distance.x, distance.y),
                                        },
                                        &jobs,
                                        &config,
                                        &mut state,
                                        &tasks,
                                    );
                                },
                            )
                            .observe(
                                |event: On<PointerDragEnd>,
                                 nodes: Query<&ComputedNode>,
                                 jobs: Res<Jobs>,
                                 config: Res<Config>,
                                 mut state: ResMut<UiState>,
                                 tasks: Res<TaskQueue>| {
                                    let _ = event.distance;
                                    let size = nodes
                                        .get(event.entity)
                                        .map(|node| {
                                            let size = node.size();
                                            (size.x.max(1.0), size.y.max(1.0))
                                        })
                                        .unwrap_or((1.0, 1.0));
                                    handle_action(
                                        UiAction::DragEnd { size },
                                        &jobs,
                                        &config,
                                        &mut state,
                                        &tasks,
                                    );
                                },
                            )
                            .with_children(|frame| {
                                frame.spawn((
                                    ImageNode::new(image.handle.clone()),
                                    Node {
                                        width: percent(100),
                                        height: percent(100),
                                        ..default()
                                    },
                                    Pickable::IGNORE,
                                ));
                                frame.spawn((
                                    DragRectOverlay,
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: percent(0),
                                        top: percent(0),
                                        width: percent(0),
                                        height: percent(0),
                                        display: Display::None,
                                        border: px(2).all(),
                                        ..default()
                                    },
                                    BackgroundColor(Color::srgba(1.0, 0.3, 0.1, 0.3)),
                                    BorderColor::all(Color::srgb(1.0, 0.85, 0.2)),
                                    Pickable::IGNORE,
                                ));
                            });
                        } else {
                            area.spawn((
                                ImageNode::new(image.handle.clone()),
                                Node {
                                    width: px(width),
                                    height: px(height),
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                                Pickable::IGNORE,
                            ));
                        }
                    } else {
                        spawn_label(area, assets, "No screenshot", 18.0, TEXT_DIM);
                    }
                });
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Column,
                        flex_shrink: 0.0,
                        row_gap: px(3),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|controls| {
                    controls
                        .spawn((
                            Node {
                                width: percent(100),
                                flex_direction: FlexDirection::Row,
                                flex_wrap: FlexWrap::Wrap,
                                align_items: AlignItems::Center,
                                column_gap: px(8),
                                row_gap: px(4),
                                ..default()
                            },
                            Pickable::IGNORE,
                        ))
                        .with_children(|row| {
                            spawn_button(row, assets, "Prev step [←]", UiAction::StepBy(-1), false);
                            spawn_button(row, assets, "Next step [→]", UiAction::StepBy(1), false);
                            spawn_button(row, assets, "Prev mod [[", UiAction::ModuleBy(-1), false);
                            spawn_button(row, assets, "Next mod ]]", UiAction::ModuleBy(1), false);
                            spawn_button(
                                row,
                                assets,
                                "Needle [N]",
                                UiAction::ToggleNeedle,
                                show_needle,
                            );
                        });
                    let caption = if show_needle {
                        match shown_needle {
                            Some((_, image)) => {
                                let file = image.file.rsplit('/').next().unwrap_or(&image.file);
                                format!("Needle: {file}   green=match · red=exclude")
                            }
                            None => "No needle image".to_string(),
                        }
                    } else {
                        job.screenshots
                            .get(current)
                            .map(|image| {
                                image
                                    .file
                                    .rsplit('/')
                                    .next()
                                    .unwrap_or(&image.file)
                                    .to_string()
                            })
                            .unwrap_or_else(|| "no screenshot".to_string())
                    };
                    let entry = job.timeline.get(step);
                    let step_caption = entry
                        .map(|entry| {
                            format!(
                                "Step {} of {} · module {} {}{}  screenshot {} / {}",
                                step + 1,
                                job.timeline.len(),
                                entry.module_index + 1,
                                entry.module_name,
                                entry
                                    .detail
                                    .num
                                    .map(|num| format!(" #{num}"))
                                    .unwrap_or_default(),
                                if total == 0 { 0 } else { current + 1 },
                                total
                            )
                        })
                        .unwrap_or_else(|| {
                            format!(
                                "screenshot {} / {}",
                                if total == 0 { 0 } else { current + 1 },
                                total
                            )
                        });
                    spawn_label(controls, assets, step_caption, 12.0, TEXT_ACCENT);
                    spawn_label(controls, assets, caption, 12.0, TEXT_DIM);
                });
        });
}

pub(super) fn build_facts_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
) {
    parent
        .spawn((
            Node {
                width: px(0),
                height: percent(100),
                flex_grow: 1.0,
                flex_basis: px(0),
                min_width: px(0),
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                padding: px(8).all(),
                border: px(1).all(),
                border_radius: BorderRadius::all(px(5)),
                row_gap: px(4),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            spawn_label(panel, assets, "JOB FACTS", 14.0, TEXT_ACCENT);
            panel
                .spawn((
                    ScrollPane(PaneKind::Facts),
                    Node {
                        width: percent(100),
                        height: px(0),
                        flex_grow: 1.0,
                        min_height: px(0),
                        overflow: Overflow::scroll_y(),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(2),
                        ..default()
                    },
                    ScrollPosition::default(),
                ))
                .with_children(|scroll| {
                    for (key, value) in fact_rows(&job.snapshot) {
                        let text = wrap_text(&format!("{key}: {value}"), 44).join("\n");
                        scroll.spawn((
                            Text::new(text),
                            TextLayout::new(Justify::Left, LineBreak::NoWrap),
                            text_font(assets, 13.5),
                            TextColor(if key == "Result" || key == "Novelty" {
                                TEXT_MAIN
                            } else {
                                TEXT_DIM
                            }),
                            Pickable::IGNORE,
                        ));
                    }
                });
        });
}
