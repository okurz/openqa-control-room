use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};

use crate::assets::Jobs;
use crate::cli::Config;
use crate::state::{Overlay, UiState};

#[derive(Resource)]
pub struct UiAssets {
    pub font: Handle<Font>,
}

#[derive(Component)]
pub struct UiRoot;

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
pub const PANEL_BG: Color = Color::srgba(0.025, 0.035, 0.05, 0.9);
pub const PANEL_BORDER: Color = Color::srgb(0.18, 0.35, 0.45);
pub const BUTTON_BG: Color = Color::srgb(0.08, 0.16, 0.21);
pub const BUTTON_SELECTED: Color = Color::srgb(0.12, 0.42, 0.32);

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
    let overlay = matches!(state.overlay, Overlay::None);
    let _ = overlay;
    commands.entity(root).with_children(|parent| {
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
                spawn_label(panel, &assets, "openQA CONTROL ROOM", 26.0, TEXT_ACCENT);
                spawn_label(
                    panel,
                    &assets,
                    format!("Player: {}", config.player),
                    16.0,
                    TEXT_MAIN,
                );
                spawn_label(
                    panel,
                    &assets,
                    format!("Score: {score}   Cases left: {cases_left} / {}", jobs.len()),
                    18.0,
                    TEXT_MAIN,
                );
                spawn_label(
                    panel,
                    &assets,
                    "WASD move · Mouse look · E inspect · Esc release mouse",
                    13.0,
                    TEXT_DIM,
                );
                spawn_label(
                    panel,
                    &assets,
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
                    if let Some(job) = jobs.get(index) {
                        (
                            format!(
                                "E: inspect {} (#{})",
                                job.snapshot.test.as_deref().unwrap_or(&job.snapshot.name),
                                job.snapshot.job_id
                            ),
                            TEXT_ACCENT,
                        )
                    } else {
                        ("Look at a machine to inspect it".to_string(), TEXT_DIM)
                    }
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
                    spawn_label(panel, &assets, message, 17.0, color);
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
                    spawn_label(panel, &assets, status, 14.0, TEXT_DIM);
                });
        }
    });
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
    if shot.frame > 900 {
        eprintln!("screenshot timed out");
        exit.write(AppExit::Success);
    }
}
