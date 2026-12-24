use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::picking::hover::HoverMap;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};

use crate::assets::{JobData, Jobs};
use crate::cli::Config;
use crate::model::{fact_rows, fit_size, needle_for_screenshot, wrap_text};
use crate::state::{InspectState, Overlay, PaneKind, UiAction, UiState, handle_action};
use crate::tasks::TaskQueue;

#[derive(Resource)]
pub struct UiAssets {
    pub font: Handle<Font>,
}

#[derive(Component)]
pub struct UiRoot;

#[derive(Component)]
pub struct ScrollPane(pub PaneKind);

#[derive(Resource, Default)]
pub struct ScreenshotState {
    pub frame: u32,
    pub requested: bool,
    pub done: bool,
}

pub const TEXT_MAIN: Color = Color::srgb(0.86, 0.93, 1.0);
pub const TEXT_DIM: Color = Color::srgb(0.55, 0.65, 0.75);
pub const TEXT_ACCENT: Color = Color::srgb(0.35, 0.85, 1.0);
pub const TEXT_WARN: Color = Color::srgb(1.0, 0.55, 0.3);
pub const TEXT_GOOD: Color = Color::srgb(0.35, 1.0, 0.55);
pub const PANEL_BG: Color = Color::srgba(0.025, 0.035, 0.05, 0.92);
pub const PANEL_BORDER: Color = Color::srgb(0.18, 0.35, 0.45);
pub const BUTTON_BG: Color = Color::srgb(0.08, 0.16, 0.21);
pub const BUTTON_SELECTED: Color = Color::srgb(0.12, 0.42, 0.32);
pub const OVERLAY_BG: Color = Color::srgba(0.012, 0.018, 0.03, 0.95);

pub fn setup_ui_assets(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
    let font = fonts.add(Font::from_bytes(
        include_bytes!("../assets/fonts/Hack-Regular.ttf").to_vec(),
    ));
    commands.insert_resource(UiAssets { font });
}

pub fn setup_ui_root(mut commands: Commands) {
    commands.spawn((
        UiRoot,
        Node {
            width: percent(100),
            height: percent(100),
            position_type: PositionType::Absolute,
            ..default()
        },
    ));
}

pub fn text_font(assets: &UiAssets, size: f32) -> TextFont {
    TextFont {
        font: assets.font.clone().into(),
        font_size: FontSize::Px(size),
        ..default()
    }
}

pub fn spawn_label(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    value: impl Into<String>,
    size: f32,
    color: Color,
) {
    parent.spawn((
        Text::new(value),
        text_font(assets, size),
        TextColor(color),
        Pickable::IGNORE,
    ));
}

pub fn spawn_button(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    label: impl Into<String>,
    action: UiAction,
    selected: bool,
) {
    parent
        .spawn((
            Node {
                padding: UiRect {
                    left: px(12),
                    right: px(12),
                    top: px(8),
                    bottom: px(8),
                },
                border: px(1).all(),
                border_radius: BorderRadius::all(px(4)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(if selected { BUTTON_SELECTED } else { BUTTON_BG }),
            BorderColor::all(if selected { TEXT_ACCENT } else { PANEL_BORDER }),
        ))
        .observe(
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
        )
        .with_children(|button| {
            button.spawn((
                Text::new(label),
                text_font(assets, 15.0),
                TextColor(TEXT_MAIN),
                Pickable::IGNORE,
            ));
        });
}

pub fn rebuild_ui(
    mut commands: Commands,
    root_query: Query<Entity, With<UiRoot>>,
    assets: Res<UiAssets>,
    jobs: Res<Jobs>,
    config: Res<Config>,
    mut state: ResMut<UiState>,
) {
    if !state.dirty {
        return;
    }
    let Ok(root) = root_query.single() else {
        return;
    };
    state.dirty = false;
    commands.entity(root).despawn_children();
    let status = state.status.clone();
    let score = state.score;
    let cases_left = state.cases_left;
    let target = state.target_job;
    let overlay = std::mem::take(&mut state.overlay);
    commands.entity(root).with_children(|parent| {
        if let Overlay::Inspect(inspect) = &overlay {
            if let Some(job) = jobs.get(inspect.job) {
                build_inspect(parent, &assets, job, inspect, &status);
            }
        } else {
            build_room_hud(
                parent,
                &assets,
                jobs.len(),
                score,
                cases_left,
                target,
                &status,
                &config,
                &jobs,
            );
        }
    });
    state.overlay = overlay;
}

#[allow(clippy::too_many_arguments)]
fn build_room_hud(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    total_jobs: usize,
    score: u32,
    cases_left: usize,
    target: Option<usize>,
    status: &str,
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
        });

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
                    .unwrap_or_else(|| ("Look at a machine to inspect it".to_string(), TEXT_DIM))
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

    if !status.is_empty() {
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

fn build_inspect(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    inspect: &InspectState,
    status: &str,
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
                ..default()
            },
            BackgroundColor(OVERLAY_BG),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: percent(100),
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
                        column_gap: px(8),
                        ..default()
                    })
                    .with_children(|buttons| {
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
                    flex_grow: 1.0,
                    min_height: px(0),
                    flex_direction: FlexDirection::Row,
                    column_gap: px(10),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|body| {
                body.spawn((
                    Node {
                        width: percent(44),
                        height: percent(100),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(8),
                        min_width: px(0),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|left| {
                    build_screenshot_panel(left, assets, job, inspect);
                    if inspect.show_needle {
                        build_needle_panel(left, assets, job, inspect);
                    }
                    build_facts_panel(left, assets, job);
                });

                body.spawn((
                    Node {
                        width: percent(56),
                        height: percent(100),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(8),
                        min_width: px(0),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|right| {
                    build_log_panel(right, assets, job, inspect, 0.5);
                    build_steps_panel(right, assets, job, 0.5);
                });
            });

            if !status.is_empty() {
                spawn_label(root, assets, status, 13.0, TEXT_DIM);
            }
        });
}

fn panel_node(height: Val, flex_grow: f32, direction: FlexDirection) -> Node {
    Node {
        width: percent(100),
        height,
        flex_grow,
        min_height: px(0),
        flex_direction: direction,
        padding: px(8).all(),
        border: px(1).all(),
        border_radius: BorderRadius::all(px(5)),
        row_gap: px(4),
        ..default()
    }
}

fn build_screenshot_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    inspect: &InspectState,
) {
    let total = job.screenshots.len();
    let current = inspect.screenshot.min(total.saturating_sub(1));
    parent
        .spawn((
            panel_node(Val::Px(338.0), 0.0, FlexDirection::Column),
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            panel
                .spawn(Node {
                    width: percent(100),
                    flex_grow: 1.0,
                    min_height: px(0),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    ..default()
                })
                .with_children(|area| {
                    if let Some(image) = job.screenshots.get(current) {
                        let (width, height) = fit_size(image.size, 520.0, 272.0);
                        area.spawn((
                            ImageNode::new(image.handle.clone()),
                            Node {
                                width: px(width),
                                height: px(height),
                                ..default()
                            },
                            Pickable::IGNORE,
                        ));
                    } else {
                        spawn_label(area, assets, "No screenshot", 18.0, TEXT_DIM);
                    }
                });
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(4),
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
                                align_items: AlignItems::Center,
                                column_gap: px(8),
                                ..default()
                            },
                            Pickable::IGNORE,
                        ))
                        .with_children(|row| {
                            spawn_button(
                                row,
                                assets,
                                "< Prev [←]",
                                UiAction::CycleScreenshot(-1),
                                false,
                            );
                            spawn_label(
                                row,
                                assets,
                                format!("{} / {}", if total == 0 { 0 } else { current + 1 }, total),
                                13.0,
                                TEXT_DIM,
                            );
                            spawn_button(
                                row,
                                assets,
                                "Next [→]",
                                UiAction::CycleScreenshot(1),
                                false,
                            );
                            spawn_button(
                                row,
                                assets,
                                "Needle [N]",
                                UiAction::ToggleNeedle,
                                inspect.show_needle,
                            );
                        });
                    let file = job
                        .screenshots
                        .get(current)
                        .map(|image| {
                            image
                                .file
                                .rsplit('/')
                                .next()
                                .unwrap_or(&image.file)
                                .to_string()
                        })
                        .unwrap_or_else(|| "no screenshot".to_string());
                    spawn_label(controls, assets, file, 12.0, TEXT_DIM);
                });
        });
}

fn build_needle_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    inspect: &InspectState,
) {
    let needle_index = needle_for_screenshot(&job.snapshot, inspect.screenshot);
    parent
        .spawn((
            panel_node(Val::Px(142.0), 0.0, FlexDirection::Row),
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            panel
                .spawn(Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4),
                    justify_content: JustifyContent::Center,
                    ..default()
                })
                .with_children(|info| {
                    if let Some(index) = needle_index {
                        let file = job
                            .snapshot
                            .needle_images
                            .get(index)
                            .cloned()
                            .unwrap_or_default();
                        spawn_label(info, assets, "NEEDLE", 14.0, TEXT_ACCENT);
                        spawn_label(info, assets, file, 12.0, TEXT_DIM);
                    } else {
                        spawn_label(info, assets, "No needle image", 14.0, TEXT_DIM);
                    }
                });
            if let Some(index) = needle_index
                && let Some(image) = job.needles.get(index)
            {
                let (width, height) = fit_size(image.size, 240.0, 118.0);
                panel
                    .spawn(Node {
                        flex_grow: 1.0,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::FlexEnd,
                        ..default()
                    })
                    .with_children(|area| {
                        area.spawn((
                            ImageNode::new(image.handle.clone()),
                            Node {
                                width: px(width),
                                height: px(height),
                                ..default()
                            },
                            Pickable::IGNORE,
                        ));
                    });
            }
        });
}

fn build_facts_panel(parent: &mut ChildSpawnerCommands, assets: &UiAssets, job: &JobData) {
    parent
        .spawn((
            panel_node(Val::Auto, 1.0, FlexDirection::Column),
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
                        let text = wrap_text(&format!("{key}: {value}"), 46).join("\n");
                        scroll.spawn((
                            Text::new(text),
                            text_font(assets, 14.0),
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

fn build_log_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    inspect: &InspectState,
    ratio: f32,
) {
    let source = job.log_sources.get(inspect.log_source);
    let title = source
        .map(|source| source.label.clone())
        .unwrap_or_else(|| "No log excerpt".to_string());
    parent
        .spawn((
            panel_node(Val::Percent(ratio * 100.0), 1.0, FlexDirection::Column),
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
                                inspect.log_source + 1
                            },
                            job.log_sources.len()
                        ),
                        14.0,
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
                        flex_grow: 1.0,
                        min_height: px(0),
                        overflow: Overflow::scroll_y(),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(1),
                        ..default()
                    },
                    ScrollPosition::default(),
                ))
                .with_children(|scroll| {
                    if let Some(source) = source {
                        for (index, line) in source.lines.iter().enumerate() {
                            let wrapped = wrap_text(line, 84).join("\n      ");
                            scroll.spawn((
                                Text::new(format!("{:>4}  {wrapped}", index + 1)),
                                text_font(assets, 12.5),
                                TextColor(Color::srgb(0.78, 0.86, 0.95)),
                                Pickable::IGNORE,
                            ));
                        }
                    } else {
                        spawn_label(scroll, assets, "No log excerpt available", 14.0, TEXT_DIM);
                    }
                });
        });
}

fn build_steps_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    ratio: f32,
) {
    parent
        .spawn((
            panel_node(Val::Percent(ratio * 100.0), 1.0, FlexDirection::Column),
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            spawn_label(
                panel,
                assets,
                format!("STEP OUTPUT ({} entries, latest)", job.steps.len()),
                14.0,
                TEXT_ACCENT,
            );
            panel
                .spawn((
                    ScrollPane(PaneKind::Steps),
                    Node {
                        width: percent(100),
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
                    for entry in &job.steps {
                        let text = wrap_text(entry, 84).join("\n");
                        scroll.spawn((
                            Text::new(text),
                            text_font(assets, 12.5),
                            TextColor(Color::srgb(0.82, 0.88, 0.95)),
                            Pickable::IGNORE,
                        ));
                    }
                });
        });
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
    for (pane, computed, mut position) in pane_query {
        if pane.0 != target {
            continue;
        }
        let content = computed.content_size().y * computed.inverse_scale_factor();
        let viewport = computed.size().y * computed.inverse_scale_factor();
        position.y = crate::model::clamped_scroll(position.y, delta, content, viewport);
    }
}

pub fn handle_overlay_keys(
    keys: Res<ButtonInput<KeyCode>>,
    jobs: Res<Jobs>,
    config: Res<Config>,
    tasks: Res<TaskQueue>,
    mut state: ResMut<UiState>,
) {
    if !config.interactive || matches!(state.overlay, Overlay::None) {
        return;
    }
    let actions = [
        (
            keys.any_pressed([KeyCode::Escape, KeyCode::KeyE]),
            UiAction::CloseOverlay,
        ),
        (
            keys.just_pressed(KeyCode::ArrowLeft),
            UiAction::CycleScreenshot(-1),
        ),
        (
            keys.just_pressed(KeyCode::ArrowRight),
            UiAction::CycleScreenshot(1),
        ),
        (keys.just_pressed(KeyCode::KeyN), UiAction::ToggleNeedle),
        (keys.just_pressed(KeyCode::KeyL), UiAction::CycleLogSource),
        (keys.just_pressed(KeyCode::KeyO), UiAction::OpenJobUrl),
    ];
    for (active, action) in actions {
        if active {
            handle_action(action, &jobs, &config, &mut state, &tasks);
        }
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
