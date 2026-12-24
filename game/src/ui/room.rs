use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn build_room_hud(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    total_jobs: usize,
    score: u32,
    cases_left: usize,
    target: Option<usize>,
    status: &str,
    toast: &str,
    config: &Config,
    jobs: &Jobs,
) {
    parent
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(16),
                top: px(16),
                padding: px(14).all(),
                border: px(1).all(),
                border_radius: BorderRadius::all(px(6)),
                flex_direction: FlexDirection::Column,
                row_gap: px(4),
                ..default()
            },
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            spawn_label(panel, assets, "openQA CONTROL ROOM", 26.0, TEXT_ACCENT);
            spawn_label(
                panel,
                assets,
                format!("Player: {}", config.player),
                16.0,
                TEXT_MAIN,
            );
            spawn_label(
                panel,
                assets,
                format!("Score: {score}   Cases left: {cases_left} / {total_jobs}"),
                18.0,
                TEXT_MAIN,
            );
            if !config.record_mode() {
                spawn_label(
                    panel,
                    assets,
                    "WASD move · Mouse look · E inspect · Esc release mouse",
                    13.0,
                    TEXT_DIM,
                );
                spawn_label(
                    panel,
                    assets,
                    "Click the window to capture the mouse",
                    13.0,
                    TEXT_DIM,
                );
            }
        });

    if !config.record_mode() {
        parent.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: percent(50),
                width: px(8),
                height: px(8),
                margin: UiRect {
                    left: px(-4),
                    top: px(-4),
                    ..default()
                },
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(Color::srgba(0.9, 0.97, 1.0, 0.75)),
            Pickable::IGNORE,
        ));
    }

    if !config.record_mode() {
        parent
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    bottom: px(46),
                    width: percent(100),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|row| {
                let (message, color) = if let Some(index) = target {
                    jobs.get(index)
                        .map(|job| {
                            (
                                format!(
                                    "E: inspect {} (#{})",
                                    job.snapshot.test.as_deref().unwrap_or(&job.snapshot.name),
                                    job.snapshot.job_id
                                ),
                                TEXT_ACCENT,
                            )
                        })
                        .unwrap_or_else(|| {
                            ("Look at a machine to inspect it".to_string(), TEXT_DIM)
                        })
                } else {
                    (
                        "WASD move · Mouse look · E inspect targeted machine".to_string(),
                        TEXT_DIM,
                    )
                };
                row.spawn((
                    Node {
                        padding: px(8).all(),
                        border: px(1).all(),
                        border_radius: BorderRadius::all(px(4)),
                        ..default()
                    },
                    BackgroundColor(PANEL_BG),
                    BorderColor::all(PANEL_BORDER),
                ))
                .with_children(|panel| {
                    spawn_label(panel, assets, message, 17.0, color);
                });
            });
    }
    if !toast.is_empty() {
        parent
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: percent(50),
                    top: px(20),
                    margin: UiRect {
                        left: px(-220),
                        ..default()
                    },
                    width: px(440),
                    padding: px(10).all(),
                    border: px(1).all(),
                    border_radius: BorderRadius::all(px(5)),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                BackgroundColor(PANEL_BG),
                BorderColor::all(TEXT_GOOD),
            ))
            .with_children(|panel| {
                spawn_label(panel, assets, toast, 16.0, TEXT_GOOD);
            });
    }

    if !status.is_empty() && !config.record_mode() {
        parent
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: px(16),
                    bottom: px(14),
                    padding: px(8).all(),
                    border: px(1).all(),
                    border_radius: BorderRadius::all(px(4)),
                    ..default()
                },
                BackgroundColor(PANEL_BG),
                BorderColor::all(PANEL_BORDER),
            ))
            .with_children(|panel| {
                spawn_label(panel, assets, status, 14.0, TEXT_DIM);
            });
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_inspect(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    inspect: &InspectState,
    status: &str,
    outcome: MachineOutcome,
    sizing: EvidenceSizing,
) {
    let snapshot = &job.snapshot;
    let test_name = snapshot.test.as_deref().unwrap_or(&snapshot.name);
    parent
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                width: percent(100),
                height: percent(100),
                padding: px(12).all(),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(OVERLAY_BG),
            UiZoomRoot,
            UiTransform::IDENTITY,
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: percent(100),
                    height: px(40),
                    flex_shrink: 0.0,
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: px(12),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|header| {
                spawn_label(
                    header,
                    assets,
                    format!("INSPECT  #{}  {test_name}", snapshot.job_id),
                    22.0,
                    TEXT_ACCENT,
                );
                header
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(8),
                        ..default()
                    })
                    .with_children(|buttons| {
                        if outcome == MachineOutcome::Fire {
                            spawn_button(
                                buttons,
                                assets,
                                "Judge [J]",
                                UiAction::StartJudging,
                                true,
                            );
                        } else {
                            spawn_label(
                                buttons,
                                assets,
                                format!("Judged: {}", outcome.label()),
                                13.0,
                                TEXT_WARN,
                            );
                        }
                        spawn_button(buttons, assets, "Open job [O]", UiAction::OpenJobUrl, false);
                        spawn_button(
                            buttons,
                            assets,
                            "Close [Esc]",
                            UiAction::CloseOverlay,
                            false,
                        );
                    });
            });

            root.spawn((
                Node {
                    width: percent(100),
                    height: px(0),
                    flex_grow: 1.0,
                    min_height: px(0),
                    flex_direction: FlexDirection::Row,
                    column_gap: px(10),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|body| {
                build_evidence_left(
                    body,
                    assets,
                    job,
                    inspect.screenshot,
                    inspect.show_needle,
                    false,
                    sizing,
                    inspect.step,
                );
                body.spawn((
                    Node {
                        width: percent(48),
                        height: percent(100),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(8),
                        min_width: px(0),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|right| {
                    build_timeline_panel(right, assets, job, inspect.module);
                    build_log_panel(right, assets, job, inspect);
                    build_steps_panel(right, assets, job, inspect.step);
                });
            });

            if !status.is_empty() {
                spawn_label(root, assets, status, 13.0, TEXT_DIM);
            }
        });
}

pub(super) fn panel_node(height: Val, flex_grow: f32, direction: FlexDirection) -> Node {
    Node {
        width: percent(100),
        height,
        flex_grow,
        flex_shrink: 0.0,
        min_height: px(0),
        flex_direction: direction,
        padding: px(8).all(),
        border: px(1).all(),
        border_radius: BorderRadius::all(px(5)),
        row_gap: px(4),
        ..default()
    }
}
