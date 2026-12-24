use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::picking::hover::HoverMap;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::text::LineBreak;
use bevy::window::PrimaryWindow;
use ocr_core::{Cause, EvidenceMark, GateRating, Phase, ReasonRating};

use crate::assets::{JobData, Jobs};
use crate::cli::Config;
use crate::model::{
    EvidenceSizing, MachineOutcome, NeedleAreaKind, areas_for_screenshot, cause_choices,
    drag_fraction_rect, evidence_sizing, fact_rows, find_failure_line, fit_size, log_scroll_offset,
    missing_reason_choices, needle_area_kind, needle_area_rect, needle_for_screenshot,
    prompt_for_outcome, reveal_text, severity_choices, wrap_text,
};
use crate::state::{InspectState, JudgeState, Overlay, PaneKind, UiAction, UiState, handle_action};
use crate::tasks::{TaskQueue, ensure_post_available};

#[derive(Resource)]
pub struct UiAssets {
    pub font: Handle<Font>,
}

#[derive(Component)]
pub struct UiRoot;

#[derive(Component)]
pub struct ScrollPane(pub PaneKind);

#[derive(Component)]
pub struct DragRectOverlay;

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
pub const MARKER_BG: Color = Color::srgba(0.32, 0.42, 0.52, 0.45);
const LOG_WRAP_CHARS: usize = 68;
const STEP_WRAP_CHARS: usize = 68;
const LOG_LINE_HEIGHT: f32 = 15.0;
const LOG_LINE_GAP: f32 = 1.0;

pub fn setup_ui_assets(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
    let font = fonts.add(Font::from_bytes(
        include_bytes!("../assets/fonts/Hack-Regular.ttf").to_vec(),
    ));
    commands.insert_resource(UiAssets { font });
}

pub fn setup_ui_root(mut commands: Commands) {
    commands.spawn((
        UiRoot,
        GlobalZIndex(10),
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
    window: Query<&Window, With<PrimaryWindow>>,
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
    let (window_width, window_height) = window
        .single()
        .map(|window| (window.width(), window.height()))
        .unwrap_or((1280.0, 800.0));
    let sizing = evidence_sizing(window_width, window_height);
    let overlay = std::mem::take(&mut state.overlay);
    commands
        .entity(root)
        .with_children(|parent| match &overlay {
            Overlay::Inspect(inspect) => {
                if let Some(job) = jobs.get(inspect.job) {
                    let outcome = state
                        .outcomes
                        .get(inspect.job)
                        .copied()
                        .unwrap_or(MachineOutcome::Fire);
                    build_inspect(parent, &assets, job, inspect, &status, outcome, sizing);
                }
            }
            Overlay::Judge(judge) => {
                if let Some(job) = jobs.get(judge.job) {
                    build_judge(parent, &assets, job, judge, &status, &config, sizing);
                }
            }
            Overlay::None => {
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

#[allow(clippy::too_many_arguments)]
fn build_inspect(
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
                    build_log_panel(right, assets, job, inspect);
                    build_steps_panel(right, assets, job);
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

fn build_evidence_left(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    screenshot_index: usize,
    show_needle: bool,
    drag_enabled: bool,
    sizing: EvidenceSizing,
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

fn build_screenshot_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    screenshot_index: usize,
    show_needle: bool,
    drag_enabled: bool,
    sizing: EvidenceSizing,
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
                    spawn_label(controls, assets, caption, 12.0, TEXT_DIM);
                });
        });
}

fn build_facts_panel(parent: &mut ChildSpawnerCommands, assets: &UiAssets, job: &JobData) {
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

fn spawn_log_line(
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

fn build_log_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    inspect: &InspectState,
) {
    let source = job.log_sources.get(inspect.log_source);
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
                                inspect.log_source + 1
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
                            let wrapped = wrap_text(line, LOG_WRAP_CHARS);
                            let rows = wrapped.len().max(1);
                            let text = format!(
                                "{:>4}  {}",
                                source.original_line(index),
                                wrapped.join("\n      ")
                            );
                            let is_marker = marker == Some(index);
                            spawn_log_line(
                                scroll,
                                assets,
                                text,
                                rows,
                                if is_marker { MARKER_BG } else { Color::NONE },
                                if is_marker {
                                    Color::srgb(0.96, 0.99, 1.0)
                                } else {
                                    Color::srgb(0.78, 0.86, 0.95)
                                },
                                None,
                            );
                        }
                    } else {
                        spawn_label(scroll, assets, "No log excerpt available", 14.0, TEXT_DIM);
                    }
                });
        });
}

fn build_steps_panel(parent: &mut ChildSpawnerCommands, assets: &UiAssets, job: &JobData) {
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

fn spawn_wrapped(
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

fn spawn_error(parent: &mut ChildSpawnerCommands, assets: &UiAssets, judge: &JudgeState) {
    if let Some(error) = &judge.error {
        spawn_wrapped(parent, assets, error, 14.0, TEXT_WARN, 78);
    }
}

fn build_judge(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    judge: &JudgeState,
    status: &str,
    config: &Config,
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
                header
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(14),
                        ..default()
                    })
                    .with_children(|titles| {
                        spawn_label(
                            titles,
                            assets,
                            format!("JUDGE  #{}  {test_name}", snapshot.job_id),
                            22.0,
                            TEXT_ACCENT,
                        );
                        spawn_label(titles, assets, phase_name(judge), 15.0, TEXT_WARN);
                    });
                header
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(8),
                        ..default()
                    })
                    .with_children(|buttons| {
                        if judge.complete.is_none() {
                            spawn_button(buttons, assets, "Skip [S]", UiAction::Skip, false);
                        }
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
                let drag_enabled = judge.complete.is_none()
                    && matches!(judge.session.phase(), Phase::MarkEvidence);
                build_evidence_left(
                    body,
                    assets,
                    job,
                    judge.screenshot,
                    judge.show_needle,
                    drag_enabled,
                    sizing,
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
                    if judge.complete.is_some() {
                        build_complete_panel(right, assets, judge, config);
                    } else if judge.revealed.is_some()
                        && matches!(judge.session.phase(), Phase::Rating)
                    {
                        build_llm_panel(right, assets, judge);
                        build_rating_panel(right, assets, judge);
                    } else {
                        build_phase_card(right, assets, judge);
                        let clickable = matches!(judge.session.phase(), Phase::MarkEvidence);
                        build_judge_log_panel(right, assets, job, judge, clickable);
                    }
                });
            });

            if !status.is_empty() {
                spawn_label(root, assets, status, 13.0, TEXT_DIM);
            }
        });
}

fn phase_name(judge: &JudgeState) -> String {
    if judge.complete.is_some() {
        return "JUDGMENT RECORDED".to_string();
    }
    match judge.session.phase() {
        Phase::Question { index } => format!("QUESTION {} / 3", index + 1),
        Phase::MarkEvidence => "MARK EVIDENCE".to_string(),
        Phase::MissingReason => "MISSING REASON".to_string(),
        Phase::Severity => "SEVERITY".to_string(),
        Phase::BlindComplete => "BLIND COMPLETE".to_string(),
        Phase::Rating => "RATE THE INVESTIGATION".to_string(),
        Phase::Complete => "JUDGMENT RECORDED".to_string(),
        Phase::Skipped => "SKIPPED".to_string(),
    }
}

fn build_phase_card(parent: &mut ChildSpawnerCommands, assets: &UiAssets, judge: &JudgeState) {
    parent
        .spawn((
            panel_node(Val::Auto, 0.0, FlexDirection::Column),
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|card| {
            let phase = judge.session.phase().clone();
            match phase {
                Phase::Question { index } => {
                    if let Some(question) = judge.session.current_question() {
                        spawn_label(
                            card,
                            assets,
                            format!("QUESTION {} OF 3", index + 1),
                            15.0,
                            TEXT_ACCENT,
                        );
                        spawn_wrapped(card, assets, question.prompt, 19.0, TEXT_MAIN, 64);
                        spawn_wrapped(
                            card,
                            assets,
                            &format!("Definition: {}", question.definition),
                            13.0,
                            TEXT_DIM,
                            78,
                        );
                        spawn_wrapped(
                            card,
                            assets,
                            &format!("Example: {}", question.example),
                            12.5,
                            TEXT_DIM,
                            82,
                        );
                    }
                    card.spawn((
                        Node {
                            flex_direction: FlexDirection::Row,
                            flex_wrap: FlexWrap::Wrap,
                            column_gap: px(8),
                            row_gap: px(6),
                            margin: UiRect { top: px(6), ..default() },
                            ..default()
                        },
                        Pickable::IGNORE,
                    ))
                    .with_children(|row| {
                        spawn_button(
                            row,
                            assets,
                            "Yes [1/Y]",
                            UiAction::AnswerQuestion(true),
                            false,
                        );
                        spawn_button(
                            row,
                            assets,
                            "No [2/N]",
                            UiAction::AnswerQuestion(false),
                            false,
                        );
                        spawn_button(row, assets, "Skip [S]", UiAction::Skip, false);
                    });
                }
                Phase::MarkEvidence => {
                    spawn_label(card, assets, "MARK EVIDENCE FOR YOUR YES", 16.0, TEXT_ACCENT);
                    spawn_wrapped(
                        card,
                        assets,
                        "Click two log lines in the panel below, or drag a rectangle on the screenshot. Then confirm with Enter.",
                        14.0,
                        TEXT_MAIN,
                        78,
                    );
                    let pending = match &judge.pending_mark {
                        Some(EvidenceMark::LogLineRange {
                            file,
                            start_line,
                            end_line,
                        }) => format!(
                            "Selected: log lines {start_line}-{end_line} in {file}"
                        ),
                        Some(EvidenceMark::ScreenshotRegion {
                            screenshot,
                            x,
                            y,
                            width,
                            height,
                        }) => format!(
                            "Selected: {screenshot} region x={x} y={y} w={width} h={height}"
                        ),
                        None => "No evidence selected yet.".to_string(),
                    };
                    spawn_wrapped(card, assets, &pending, 14.0, TEXT_ACCENT, 78);
                    card.spawn((
                        Node {
                            flex_direction: FlexDirection::Row,
                            flex_wrap: FlexWrap::Wrap,
                            column_gap: px(8),
                            row_gap: px(6),
                            margin: UiRect { top: px(6), ..default() },
                            ..default()
                        },
                        Pickable::IGNORE,
                    ))
                    .with_children(|row| {
                        spawn_button(
                            row,
                            assets,
                            "Confirm evidence [Enter]",
                            UiAction::ConfirmEvidence,
                            true,
                        );
                        spawn_button(
                            row,
                            assets,
                            "Clear [Backspace]",
                            UiAction::ClearEvidence,
                            false,
                        );
                    });
                }
                Phase::MissingReason => {
                    spawn_label(card, assets, "WHAT IS MISSING?", 16.0, TEXT_ACCENT);
                    spawn_wrapped(
                        card,
                        assets,
                        "None of the three causes can be shown. Evidence becomes insufficient and product defect unproven (NOT safe).",
                        14.0,
                        TEXT_MAIN,
                        78,
                    );
                    for (number, (reason, label)) in missing_reason_choices().into_iter().enumerate() {
                        spawn_button(
                            card,
                            assets,
                            format!("{}. {label}", number + 1),
                            UiAction::ChooseMissing(reason),
                            false,
                        );
                    }
                }
                Phase::Severity => {
                    spawn_label(card, assets, "SEVERITY", 16.0, TEXT_ACCENT);
                    spawn_wrapped(
                        card,
                        assets,
                        "How severe is the failure for the product or build?",
                        14.0,
                        TEXT_MAIN,
                        78,
                    );
                    for (number, (severity, label)) in severity_choices().into_iter().enumerate() {
                        spawn_button(
                            card,
                            assets,
                            format!("{}. {label}", number + 1),
                            UiAction::ChooseSeverity(severity),
                            false,
                        );
                    }
                }
                Phase::BlindComplete => {
                    spawn_label(card, assets, "BLIND PHASE COMPLETE", 16.0, TEXT_ACCENT);
                    let cause = judge
                        .session
                        .blind_cause()
                        .map(|cause| cause.as_str())
                        .unwrap_or("?");
                    let evidence = judge
                        .session
                        .evidence()
                        .map(|value| value.as_str())
                        .unwrap_or("?");
                    let severity = judge
                        .session
                        .severity()
                        .map(|value| value.as_str())
                        .unwrap_or("?");
                    let missing = judge
                        .session
                        .missing_reason()
                        .map(|value| value.as_str())
                        .unwrap_or("none");
                    spawn_wrapped(
                        card,
                        assets,
                        &format!(
                            "Your verdict: cause {cause} · evidence {evidence} · severity {severity} · missing reason {missing}"
                        ),
                        15.0,
                        TEXT_MAIN,
                        76,
                    );
                    spawn_wrapped(
                        card,
                        assets,
                        "The LLM investigation is still hidden. Reveal it to compare and rate it.",
                        13.0,
                        TEXT_DIM,
                        78,
                    );
                    spawn_button(
                        card,
                        assets,
                        "Reveal LLM investigation [R]",
                        UiAction::Reveal,
                        true,
                    );
                }
                Phase::Rating | Phase::Complete | Phase::Skipped => {
                    spawn_label(card, assets, "SESSION", 16.0, TEXT_ACCENT);
                }
            }
            spawn_error(card, assets, judge);
        });
}

fn build_judge_log_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    judge: &JudgeState,
    clickable: bool,
) {
    let source = job.log_sources.get(judge.log_source);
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
                                judge.log_source + 1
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
                        let range = match (judge.log_anchor, judge.log_focus) {
                            (Some(anchor), Some(focus)) => {
                                Some((anchor.min(focus), anchor.max(focus)))
                            }
                            _ => None,
                        };
                        for (index, line) in source.lines.iter().enumerate() {
                            let line_number = (index + 1) as u32;
                            let selected = clickable
                                && range.is_some_and(|(start, end)| {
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

fn build_llm_panel(parent: &mut ChildSpawnerCommands, assets: &UiAssets, judge: &JudgeState) {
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
                "LLM INVESTIGATION (REVEALED)",
                15.0,
                TEXT_ACCENT,
            );
            panel
                .spawn((
                    ScrollPane(PaneKind::Reveal),
                    Node {
                        width: percent(100),
                        height: px(0),
                        flex_grow: 1.0,
                        min_height: px(0),
                        overflow: Overflow::scroll_y(),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    ScrollPosition::default(),
                ))
                .with_children(|scroll| {
                    if let Some(llm) = &judge.revealed {
                        scroll.spawn((
                            Text::new(reveal_text(llm, 74)),
                            TextLayout::new(Justify::Left, LineBreak::NoWrap),
                            text_font(assets, 12.5),
                            TextColor(Color::srgb(0.85, 0.9, 0.97)),
                            Pickable::IGNORE,
                        ));
                    } else {
                        spawn_label(scroll, assets, "No revealed comment", 14.0, TEXT_DIM);
                    }
                });
        });
}

fn build_rating_panel(parent: &mut ChildSpawnerCommands, assets: &UiAssets, judge: &JudgeState) {
    parent
        .spawn((
            panel_node(Val::Auto, 0.0, FlexDirection::Column),
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            spawn_label(panel, assets, "RATE THE INVESTIGATION", 14.5, TEXT_ACCENT);
            let llm_cause = judge
                .revealed
                .as_ref()
                .and_then(|llm| llm.classification)
                .map(|cause| cause.as_str())
                .unwrap_or("none");
            spawn_label(
                panel,
                assets,
                format!("CAUSE — LLM classification: {llm_cause}"),
                13.0,
                TEXT_ACCENT,
            );
            let matches = judge.session.cause_matches_llm();
            let blind = judge.session.blind_cause().unwrap_or(Cause::Test);
            let choices = cause_choices(matches, blind);
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        column_gap: px(6),
                        row_gap: px(5),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|row| {
                    for choice in choices {
                        let selected = judge.rating.cause.as_ref() == Some(&choice.rating());
                        spawn_button(
                            row,
                            assets,
                            choice.label(),
                            UiAction::ChooseCause(choice),
                            selected,
                        );
                    }
                });
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Row,
                        column_gap: px(12),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|row| {
                    row.spawn((
                        Node {
                            width: px(0),
                            flex_grow: 1.0,
                            flex_basis: px(0),
                            flex_direction: FlexDirection::Column,
                            row_gap: px(3),
                            min_width: px(0),
                            ..default()
                        },
                        Pickable::IGNORE,
                    ))
                    .with_children(|column| {
                        spawn_rating_row(
                            column,
                            assets,
                            "BISECT",
                            &[("Right", GateRating::Right), ("Wrong", GateRating::Wrong)],
                            judge.rating.bisect,
                            UiAction::SetBisect,
                        );
                    });
                    row.spawn((
                        Node {
                            width: px(0),
                            flex_grow: 1.0,
                            flex_basis: px(0),
                            flex_direction: FlexDirection::Column,
                            row_gap: px(3),
                            min_width: px(0),
                            ..default()
                        },
                        Pickable::IGNORE,
                    ))
                    .with_children(|column| {
                        spawn_rating_row(
                            column,
                            assets,
                            "RESTART",
                            &[("Right", GateRating::Right), ("Wrong", GateRating::Wrong)],
                            judge.rating.restart,
                            UiAction::SetRestart,
                        );
                    });
                });
            spawn_reason_row(panel, assets, judge);
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(8),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|row| {
                    spawn_label(row, assets, "NOTE (optional)", 13.0, TEXT_ACCENT);
                    spawn_button(
                        row,
                        assets,
                        "Edit note [N]",
                        UiAction::ToggleNote,
                        judge.rating.note_editing,
                    );
                });
            let note_text = if judge.rating.note.is_empty() {
                "(empty)".to_string()
            } else {
                judge.rating.note.clone()
            };
            let cursor = if judge.rating.note_editing { "_" } else { "" };
            spawn_wrapped(
                panel,
                assets,
                &format!("{note_text}{cursor}"),
                13.0,
                TEXT_MAIN,
                58,
            );
            if judge.rating.note_editing {
                spawn_label(
                    panel,
                    assets,
                    "Typing note: Enter finishes, Esc cancels editing.",
                    12.0,
                    TEXT_DIM,
                );
            }
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(10),
                        flex_shrink: 0.0,
                        margin: UiRect {
                            top: px(2),
                            ..default()
                        },
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|row| {
                    spawn_button(
                        row,
                        assets,
                        "Submit rating [Enter]",
                        UiAction::SubmitRating,
                        true,
                    );
                });
            spawn_error(panel, assets, judge);
        });
}

fn spawn_rating_row(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    title: &str,
    options: &[(&str, GateRating)],
    current: Option<GateRating>,
    make_action: impl Fn(GateRating) -> UiAction,
) {
    spawn_label(parent, assets, title, 13.0, TEXT_ACCENT);
    parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(6),
                row_gap: px(5),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|row| {
            for (label, value) in options {
                spawn_button(
                    row,
                    assets,
                    *label,
                    make_action(*value),
                    current == Some(*value),
                );
            }
        });
}

fn spawn_reason_row(parent: &mut ChildSpawnerCommands, assets: &UiAssets, judge: &JudgeState) {
    spawn_label(parent, assets, "REASONS AND SUMMARY", 13.0, TEXT_ACCENT);
    parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(6),
                row_gap: px(5),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|row| {
            for (label, value) in [
                ("Grounded", ReasonRating::Grounded),
                ("Missed the cause", ReasonRating::MissedCause),
                ("Made something up", ReasonRating::MadeUp),
            ] {
                spawn_button(
                    row,
                    assets,
                    label,
                    UiAction::SetReasons(value),
                    judge.rating.reasons == Some(value),
                );
            }
        });
}

fn build_complete_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    judge: &JudgeState,
    config: &Config,
) {
    let Some(complete) = &judge.complete else {
        return;
    };
    let defect = complete.judgment.product_defect();
    let (color, outcome) = match defect {
        ocr_core::ProductDefect::Yes => (Color::srgb(1.0, 0.35, 0.3), prompt_for_outcome(defect)),
        ocr_core::ProductDefect::No => (TEXT_GOOD, prompt_for_outcome(defect)),
        ocr_core::ProductDefect::Unproven => (TEXT_WARN, prompt_for_outcome(defect)),
    };
    parent
        .spawn((
            panel_node(Val::Auto, 0.0, FlexDirection::Column),
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            spawn_label(panel, assets, outcome, 22.0, color);
            spawn_wrapped(
                panel,
                assets,
                &format!(
                    "cause: {} · evidence: {} · product defect: {} · severity: {} · score +{}",
                    complete.judgment.cause.as_str(),
                    complete.judgment.evidence.as_str(),
                    defect.as_str(),
                    complete.judgment.severity.as_str(),
                    complete.judgment.score()
                ),
                14.0,
                TEXT_MAIN,
                78,
            );
            if let Some(note) = &complete.judgment.note {
                spawn_wrapped(panel, assets, &format!("note: {note}"), 13.0, TEXT_DIM, 78);
            }
        });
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
                "COMMENT FOR openQA (exact text)",
                15.0,
                TEXT_ACCENT,
            );
            panel
                .spawn((
                    ScrollPane(PaneKind::Comment),
                    Node {
                        width: percent(100),
                        flex_grow: 1.0,
                        min_height: px(0),
                        overflow: Overflow::scroll_y(),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    ScrollPosition::default(),
                ))
                .with_children(|scroll| {
                    scroll.spawn((
                        Text::new(wrap_text(&complete.comment, 74).join("\n")),
                        TextLayout::new(Justify::Left, LineBreak::NoWrap),
                        text_font(assets, 13.5),
                        TextColor(Color::srgb(0.9, 0.95, 1.0)),
                        Pickable::IGNORE,
                    ));
                });
        });
    let host = config
        .post_host
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let can_post = ensure_post_available(config);
    parent
        .spawn((
            panel_node(Val::Auto, 0.0, FlexDirection::Column),
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        align_items: AlignItems::Center,
                        column_gap: px(8),
                        row_gap: px(6),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|row| {
                    spawn_button(
                        row,
                        assets,
                        "Copy to clipboard and open job page [C]",
                        UiAction::CopyAndOpen,
                        true,
                    );
                    if can_post {
                        if complete.send_confirm {
                            spawn_button(
                                row,
                                assets,
                                "Confirm post [Y]",
                                UiAction::ConfirmPost,
                                true,
                            );
                            spawn_button(row, assets, "Cancel [Esc]", UiAction::CancelPost, false);
                        } else {
                            spawn_button(
                                row,
                                assets,
                                format!("Post to {host} [P]"),
                                UiAction::RequestPost,
                                false,
                            );
                        }
                    }
                });
            if complete.send_confirm {
                spawn_wrapped(
                    panel,
                    assets,
                    &format!("Post this comment publicly as {} to {host}?", config.player),
                    13.0,
                    TEXT_WARN,
                    78,
                );
            } else if !can_post {
                let message = if config.post_host.is_none() {
                    "Posting disabled: start with --post-host HOST to enable."
                } else {
                    "Posting disabled in demo/screenshot mode."
                };
                spawn_label(panel, assets, message, 12.5, TEXT_DIM);
            }
        });
}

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
    for (pane, computed, mut position) in pane_query {
        if pane.0 != target {
            continue;
        }
        let content = computed.content_size().y * computed.inverse_scale_factor();
        let viewport = computed.size().y * computed.inverse_scale_factor();
        position.y = crate::model::clamped_scroll(position.y, delta, content, viewport);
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
                actions.push(UiAction::CycleScreenshot(-1));
            }
            if keys.just_pressed(KeyCode::ArrowRight) {
                actions.push(UiAction::CycleScreenshot(1));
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
                }
            } else {
                if keys.any_just_pressed([KeyCode::Escape, KeyCode::KeyE]) {
                    actions.push(UiAction::CloseOverlay);
                }
                if keys.just_pressed(KeyCode::KeyS) {
                    actions.push(UiAction::Skip);
                }
                if keys.just_pressed(KeyCode::ArrowLeft) {
                    actions.push(UiAction::CycleScreenshot(-1));
                }
                if keys.just_pressed(KeyCode::ArrowRight) {
                    actions.push(UiAction::CycleScreenshot(1));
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
