use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::picking::hover::HoverMap;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::text::LineBreak;
use bevy::window::PrimaryWindow;
use ocr_core::{
    Cause, EvidenceMark, GateRating, Phase, ReasonRating, ReportActionKind, SoundEffect,
    report_actions_for_judgment,
};

use crate::assets::{JobData, Jobs};
use crate::cli::Config;
use crate::model::{
    EvidenceSizing, MachineOutcome, NeedleAreaKind, areas_for_screenshot, cause_choices,
    drag_fraction_rect, evidence_image_max_height, evidence_sizing, fact_rows, find_failure_line,
    fit_size, log_line_heights, log_scroll_for_line, log_scroll_offset, missing_reason_choices,
    needle_area_kind, needle_area_rect, needle_for_screenshot, prompt_for_outcome, reveal_text,
    severity_choices, step_entries_scroll_offset, timeline_modules, visible_log_lines, wrap_text,
};
use crate::state::{
    InspectState, JudgeState, Overlay, PaneKind, UiAction, UiState, consent_host,
    effective_auto_host, effective_post_transport, handle_action, prompt_example_comment,
};
use crate::tasks::{TaskQueue, ensure_post_available};

#[derive(Resource)]
pub struct UiAssets {
    pub font: Handle<Font>,
}

#[derive(Component)]
pub struct UiRoot;

#[derive(Component)]
pub struct UiZoomRoot;

#[derive(Component)]
pub struct UiButtonAction(pub UiAction);

#[derive(Component)]
pub struct EvidenceFrame;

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
const STEP_LINE_GAP: f32 = 5.0;
const LOG_VIEWPORT_HEIGHT: f32 = 720.0;
const LOG_VISIBLE_BUFFER: usize = 30;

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
            UiButtonAction(action.clone()),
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
                state.pending_sounds.push(SoundEffect::Button);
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

pub fn spawn_chip(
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
                    left: px(6),
                    right: px(6),
                    top: px(2),
                    bottom: px(2),
                },
                border: px(1).all(),
                border_radius: BorderRadius::all(px(3)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                flex_shrink: 0.0,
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
                state.pending_sounds.push(SoundEffect::Button);
                handle_action(action.clone(), &jobs, &config, &mut state, &tasks);
            },
        )
        .with_children(|chip| {
            chip.spawn((
                Text::new(label),
                text_font(assets, 10.5),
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
            Overlay::Dossier => {
                build_dossier(parent, &assets, &config, &state);
            }
            Overlay::PostSettings { prompt } => {
                build_post_settings(parent, &assets, &config, &state, *prompt);
            }
            Overlay::None => {
                let toast = if state.toast_seconds > 0.0 {
                    state.toast_message.as_str()
                } else {
                    ""
                };
                build_room_hud(
                    parent,
                    &assets,
                    jobs.len(),
                    score,
                    cases_left,
                    target,
                    &status,
                    toast,
                    &config,
                    &jobs,
                );
            }
        });
    state.overlay = overlay;
}

mod dossier;
mod evidence;
mod input;
mod judge;
mod logs;
mod posting;
mod rating;
mod room;

use dossier::*;
use evidence::*;
pub use input::{
    drive_screenshot, handle_action_keys, mark_window_resize_dirty, scroll_panes,
    update_drag_overlay,
};
use judge::*;
use logs::*;
use posting::*;
use rating::*;
use room::*;
