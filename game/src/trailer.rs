use std::collections::BTreeSet;
use std::f32::consts::PI;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::time::{TimeSystems, TimeUpdateStrategy};
use ocr_core::audio::{AudioBuffer, SoundEffect, synthesize_effect, synthesize_music};
use ocr_core::{Cause, GateRating, ReasonRating, Severity};

use crate::assets::Jobs;
use crate::cli::Config;
use crate::fire::{FireConfig, FireVisual, step_fire};
use crate::model::{CauseChoice, drag_fraction_rect};
use crate::state::{Overlay, UiAction, UiState, handle_action};
use crate::tasks::TaskQueue;
use crate::ui::{EvidenceFrame, UiAssets, UiButtonAction, UiZoomRoot};
use crate::world::{FireIgnition, FirstPersonCamera, LightingDimmer, machine_positions};

pub const TRAILER_FPS: u32 = 30;
pub const TRAILER_SECONDS: f32 = 75.0;

const CAPTIONS: [&str; 11] = [
    "Every fire is a failed openQA job.",
    "An LLM already investigates them. How often is it right?",
    "You are the investigator.",
    "The LLM blamed the last step. The trouble started earlier.",
    "The test missed a dependency conflict: the needle matched while still loading.",
    "Judge blind. Mark your evidence.",
    "Then see what the machine said.",
    "Rate the investigation: cause, bisect, restart, reasons.",
    "Product defect? Sound the alarm.",
    "Ignore it for too long...",
    "Your judgments can show where the investigator fails - and make it better.\nopenQA Control Room - prototype. Play a few cases.\n\ngithub.com/okurz/openqa-control-room\nmake fetch && make run",
];

const CAPTION_STARTS: [f32; 11] = [
    0.0, 6.0, 12.0, 18.0, 23.0, 29.0, 40.0, 45.0, 56.0, 66.0, 69.5,
];

const FADE_BOUNDARIES: [f32; 7] = [6.0, 23.0, 29.0, 40.0, 62.2, 66.0, 69.5];
const FADE_HALF_WIDTH: f32 = 0.28;
const END_CARD_INDEX: usize = 10;

fn fade_alpha(time: f32) -> f32 {
    let mut alpha = 0.0_f32;
    if time < 0.4 {
        alpha = alpha.max(1.0 - smoothstep(0.0, 0.4, time));
    }
    let tail = TRAILER_SECONDS - 0.5;
    if time > tail {
        alpha = alpha.max(smoothstep(tail, TRAILER_SECONDS, time));
    }
    for boundary in FADE_BOUNDARIES {
        let distance = (time - boundary).abs();
        if distance < FADE_HALF_WIDTH {
            let v = 1.0 - distance / FADE_HALF_WIDTH;
            alpha = alpha.max(v * v * (3.0 - 2.0 * v));
        }
    }
    alpha.clamp(0.0, 1.0)
}

#[derive(Clone, Copy)]
struct ZoomShot {
    focus: Vec2,
    target: Vec2,
    scale: f32,
}

const IDENTITY_ZOOM: ZoomShot = ZoomShot {
    focus: Vec2::new(960.0, 540.0),
    target: Vec2::new(960.0, 540.0),
    scale: 1.0,
};

const ZOOM_KEYS: [(f32, ZoomShot); 13] = [
    (0.0, IDENTITY_ZOOM),
    (
        12.35,
        ZoomShot {
            focus: Vec2::new(505.0, 340.0),
            target: Vec2::new(960.0, 440.0),
            scale: 1.6,
        },
    ),
    (
        15.0,
        ZoomShot {
            focus: Vec2::new(1300.0, 305.0),
            target: Vec2::new(960.0, 405.0),
            scale: 2.2,
        },
    ),
    (
        18.1,
        ZoomShot {
            focus: Vec2::new(505.0, 340.0),
            target: Vec2::new(960.0, 440.0),
            scale: 1.6,
        },
    ),
    (
        23.15,
        ZoomShot {
            focus: Vec2::new(497.0, 231.0),
            target: Vec2::new(960.0, 420.0),
            scale: 2.8,
        },
    ),
    (29.0, IDENTITY_ZOOM),
    (
        32.0,
        ZoomShot {
            focus: Vec2::new(505.0, 340.0),
            target: Vec2::new(960.0, 440.0),
            scale: 1.6,
        },
    ),
    (37.85, IDENTITY_ZOOM),
    (
        40.3,
        ZoomShot {
            focus: Vec2::new(1290.0, 230.0),
            target: Vec2::new(960.0, 430.0),
            scale: 2.1,
        },
    ),
    (
        45.1,
        ZoomShot {
            focus: Vec2::new(1460.0, 825.0),
            target: Vec2::new(960.0, 430.0),
            scale: 1.7,
        },
    ),
    (51.2, IDENTITY_ZOOM),
    (
        62.5,
        ZoomShot {
            focus: Vec2::new(1400.0, 240.0),
            target: Vec2::new(960.0, 430.0),
            scale: 1.65,
        },
    ),
    (66.0, IDENTITY_ZOOM),
];

fn zoom_at(time: f32) -> ZoomShot {
    let mut index = 0;
    for (candidate, (start, _)) in ZOOM_KEYS.iter().enumerate() {
        if time + 1e-4 >= *start {
            index = candidate;
        }
    }
    let current = ZOOM_KEYS[index].1;
    if index == 0 {
        return current;
    }
    let previous = ZOOM_KEYS[index - 1].1;
    let start = ZOOM_KEYS[index].0;
    let blend = smoothstep(start, start + 0.9, time);
    ZoomShot {
        focus: previous.focus.lerp(current.focus, blend),
        target: previous.target.lerp(current.target, blend),
        scale: previous.scale + (current.scale - previous.scale) * blend,
    }
}

#[derive(Component)]
pub struct TrailerCaptionRoot;

#[derive(Component)]
pub struct TrailerCaptionText;

#[derive(Component)]
pub struct TrailerEndBackdrop;

#[derive(Component)]
pub struct TrailerFade;

#[derive(Component)]
pub struct TrailerCursor;

#[derive(Resource)]
pub struct TrailerState {
    pub dir: PathBuf,
    pub frame: u32,
    pub total_frames: u32,
    pub pending_frame: u32,
    pub waiting_capture: bool,
    pub capture_pending_request: bool,
    pub capture_done: bool,
    pub done: bool,
    pub fired: BTreeSet<&'static str>,
    pub drag_start: Option<f32>,
    pub job_index: usize,
    pub module_index: usize,
    pub step_index: usize,
    pub resolve_step2_index: usize,
    pub payoff_module_index: usize,
    pub payoff_step_index: usize,
    pub drama_jobs: [usize; 3],
    pub warmup: u32,
    pub time: f32,
    pub cursor_last: Vec2,
}

impl Default for TrailerState {
    fn default() -> Self {
        Self {
            dir: PathBuf::new(),
            frame: 0,
            total_frames: 0,
            pending_frame: 0,
            waiting_capture: false,
            capture_pending_request: false,
            capture_done: false,
            done: false,
            fired: BTreeSet::new(),
            drag_start: None,
            job_index: 0,
            module_index: 0,
            step_index: 0,
            resolve_step2_index: 0,
            payoff_module_index: 0,
            payoff_step_index: 0,
            drama_jobs: [0, 0, 0],
            warmup: 0,
            time: 0.0,
            cursor_last: Vec2::new(960.0, 540.0),
        }
    }
}

pub fn caption_at(time: f32) -> (&'static str, bool) {
    let mut index = 0;
    for (candidate, start) in CAPTION_STARTS.iter().enumerate() {
        if time >= *start {
            index = candidate;
        }
    }
    (CAPTIONS[index], index == END_CARD_INDEX)
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp_vec3(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a + (b - a) * t
}

fn once(trailer: &mut TrailerState, key: &'static str, at: f32, time: f32) -> bool {
    time + 1e-4 >= at && trailer.fired.insert(key)
}

pub fn setup_trailer(
    mut commands: Commands,
    config: Res<Config>,
    jobs: Res<Jobs>,
    ui_assets: Res<UiAssets>,
    mut trailer: ResMut<TrailerState>,
) {
    let Some(dir) = config.record_dir.clone() else {
        return;
    };
    let _ = fs::create_dir_all(&dir);
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if (name.starts_with("frame_") && (name.ends_with(".png") || name.ends_with(".jpg")))
                || name == "audio.wav"
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    trailer.dir = dir;
    trailer.total_frames = (TRAILER_SECONDS * TRAILER_FPS as f32).round() as u32;
    trailer.frame = 0;
    trailer.waiting_capture = false;
    trailer.capture_pending_request = false;
    trailer.capture_done = false;
    trailer.done = false;
    trailer.fired.clear();
    trailer.drag_start = None;
    trailer.warmup = 0;
    trailer.time = 0.0;
    trailer.cursor_last = Vec2::new(960.0, 540.0);
    commands.insert_resource(FireIgnition {
        levels: vec![0.0; jobs.len()],
    });
    commands.insert_resource(LightingDimmer { level: 0.14 });
    trailer.job_index = jobs.index_of_job_id(6425326).unwrap_or(0);
    if let Some(job) = jobs.get(trailer.job_index) {
        let modules = crate::model::timeline_modules(&job.snapshot);
        trailer.module_index = modules
            .iter()
            .position(|module| module.name == "resolve_dependency_issues")
            .unwrap_or(0);
        trailer.payoff_module_index = modules
            .iter()
            .position(|module| module.name == "installation_overview")
            .unwrap_or(trailer.module_index);
        trailer.step_index = job
            .timeline
            .iter()
            .position(|step| step.module_index == trailer.module_index)
            .unwrap_or(0);
        trailer.resolve_step2_index = job
            .timeline
            .iter()
            .position(|step| {
                step.module_index == trailer.module_index && step.detail.num == Some(2)
            })
            .unwrap_or(trailer.step_index);
        trailer.payoff_step_index = job
            .timeline
            .iter()
            .position(|step| {
                step.module_index == trailer.payoff_module_index && step.detail.num == Some(5)
            })
            .unwrap_or(trailer.step_index);
    }
    let len = jobs.len().max(1);
    let row = trailer.job_index / crate::world::MACHINE_COLUMNS;
    let col = trailer.job_index % crate::world::MACHINE_COLUMNS;
    let start_col = col.min(crate::world::MACHINE_COLUMNS.saturating_sub(3));
    let start = (row * crate::world::MACHINE_COLUMNS + start_col).min(len.saturating_sub(1));
    trailer.drama_jobs = [start, (start + 1) % len, (start + 2) % len];
    commands.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        1.0 / TRAILER_FPS as f64,
    )));

    commands.spawn((
        TrailerEndBackdrop,
        GlobalZIndex(900),
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: percent(100),
            height: percent(100),
            display: Display::None,
            ..default()
        },
        BackgroundColor(Color::srgba(0.004, 0.008, 0.015, 0.92)),
        Pickable::IGNORE,
    ));
    commands
        .spawn((
            TrailerCaptionRoot,
            GlobalZIndex(1000),
            Node {
                position_type: PositionType::Absolute,
                left: px(130),
                right: px(130),
                bottom: px(48),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: percent(100),
                    padding: UiRect {
                        left: px(30),
                        right: px(30),
                        top: px(16),
                        bottom: px(16),
                    },
                    border: px(1).all(),
                    border_radius: BorderRadius::all(px(8)),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.004, 0.008, 0.015, 0.92)),
                BorderColor::all(Color::srgb(0.35, 0.85, 1.0)),
                Pickable::IGNORE,
            ))
            .with_children(|panel| {
                panel.spawn((
                    TrailerCaptionText,
                    Node {
                        width: percent(100),
                        ..default()
                    },
                    Text::new(""),
                    TextFont {
                        font: ui_assets.font.clone().into(),
                        font_size: FontSize::Px(40.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.94, 0.97, 1.0)),
                    TextLayout::new(Justify::Center, LineBreak::WordBoundary),
                    Pickable::IGNORE,
                ));
            });
        });
    commands.spawn((
        TrailerFade,
        GlobalZIndex(2000),
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.0)),
        Pickable::IGNORE,
    ));
    commands.spawn((
        TrailerCursor,
        GlobalZIndex(1800),
        UiTransform::IDENTITY,
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: px(26),
            height: px(26),
            border: px(3).all(),
            border_radius: BorderRadius::MAX,
            display: Display::None,
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.92)),
        BorderColor::all(Color::srgb(0.02, 0.03, 0.05)),
        Pickable::IGNORE,
    ));
}

pub fn trailer_clock(
    config: Res<Config>,
    trailer: Res<TrailerState>,
    mut strategy: ResMut<TimeUpdateStrategy>,
) {
    if !config.record_mode() {
        return;
    }
    let duration = if trailer.waiting_capture || trailer.done || trailer.warmup < 2 {
        Duration::ZERO
    } else {
        Duration::from_secs_f64(1.0 / TRAILER_FPS as f64)
    };
    *strategy = TimeUpdateStrategy::ManualDuration(duration);
}

fn update_caption(
    time: f32,
    texts: &mut Query<(&mut Text, &mut TextFont), With<TrailerCaptionText>>,
    roots: &mut Query<&mut Node, With<TrailerCaptionRoot>>,
    backdrops: &mut Query<&mut Node, (With<TrailerEndBackdrop>, Without<TrailerCaptionRoot>)>,
    fades: &mut Query<&mut BackgroundColor, With<TrailerFade>>,
) {
    let (caption, end_card) = caption_at(time);
    let fade = fade_alpha(time);
    for mut background in fades.iter_mut() {
        background.0 = Color::srgba(0.0, 0.0, 0.0, fade);
    }
    for mut backdrop in backdrops.iter_mut() {
        backdrop.display = if end_card {
            Display::Flex
        } else {
            Display::None
        };
    }
    for (mut text, mut font) in texts.iter_mut() {
        if text.0 != caption {
            text.0 = caption.to_string();
        }
        let size = if end_card || caption.chars().count() > 60 {
            34.0
        } else {
            40.0
        };
        if font.font_size != FontSize::Px(size) {
            font.font_size = FontSize::Px(size);
        }
    }
    for mut node in roots.iter_mut() {
        if end_card {
            node.left = px(160);
            node.right = px(160);
            node.bottom = Val::Auto;
            node.top = px(250);
        } else {
            node.left = px(130);
            node.right = px(130);
            node.top = Val::Auto;
            node.bottom = px(48);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_script(
    time: f32,
    jobs: &Jobs,
    config: &Config,
    state: &mut UiState,
    tasks: &TaskQueue,
    trailer: &mut TrailerState,
) {
    if once(trailer, "open_inspect", 12.0, time) {
        handle_action(
            UiAction::OpenInspect(trailer.job_index),
            jobs,
            config,
            state,
            tasks,
        );
    }
    if once(trailer, "select_module", 12.05, time) {
        handle_action(
            UiAction::SelectModule(trailer.module_index),
            jobs,
            config,
            state,
            tasks,
        );
    }
    if once(trailer, "needle_on", 18.0, time) && matches!(state.overlay, Overlay::Inspect(_)) {
        handle_action(UiAction::ToggleNeedle, jobs, config, state, tasks);
    }
    if once(trailer, "payoff_step", 23.0, time) && matches!(state.overlay, Overlay::Inspect(_)) {
        if matches!(&state.overlay, Overlay::Inspect(inspect) if inspect.show_needle) {
            handle_action(UiAction::ToggleNeedle, jobs, config, state, tasks);
        }
        handle_action(
            UiAction::SelectModule(trailer.payoff_module_index),
            jobs,
            config,
            state,
            tasks,
        );
        handle_action(
            UiAction::SelectStep(trailer.payoff_step_index),
            jobs,
            config,
            state,
            tasks,
        );
    }
    if once(trailer, "judge_module", 29.0, time) && matches!(state.overlay, Overlay::Inspect(_)) {
        handle_action(
            UiAction::SelectModule(trailer.module_index),
            jobs,
            config,
            state,
            tasks,
        );
    }
    if once(trailer, "judge_step", 29.02, time) && matches!(state.overlay, Overlay::Inspect(_)) {
        handle_action(
            UiAction::SelectStep(trailer.resolve_step2_index),
            jobs,
            config,
            state,
            tasks,
        );
    }
    if once(trailer, "start_judging", 29.1, time) && matches!(state.overlay, Overlay::Inspect(_)) {
        handle_action(UiAction::StartJudging, jobs, config, state, tasks);
    }
    if once(trailer, "needle_off", 29.15, time)
        && matches!(&state.overlay, Overlay::Judge(judge) if judge.show_needle)
    {
        handle_action(UiAction::ToggleNeedle, jobs, config, state, tasks);
    }
    if once(trailer, "answer_no_first", 30.0, time) {
        handle_action(UiAction::AnswerQuestion(false), jobs, config, state, tasks);
    }
    if once(trailer, "answer_no_second", 30.8, time) {
        handle_action(UiAction::AnswerQuestion(false), jobs, config, state, tasks);
    }
    if once(trailer, "answer_yes_product", 31.6, time) {
        handle_action(UiAction::AnswerQuestion(true), jobs, config, state, tasks);
    }
    if once(trailer, "drag_start", 32.9, time) {
        handle_action(
            UiAction::DragStart {
                pos: (-0.26, -0.24),
                size: (1024.0, 768.0),
            },
            jobs,
            config,
            state,
            tasks,
        );
        trailer.drag_start = Some(time);
    }
    if let Some(start) = trailer.drag_start {
        let progress = ((time - start) / 1.8).clamp(0.0, 1.0);
        let eased = progress * progress * (3.0 - 2.0 * progress);
        if time < 37.7 {
            handle_action(
                UiAction::DragUpdate {
                    distance: (614.0 * eased, 538.0 * eased),
                },
                jobs,
                config,
                state,
                tasks,
            );
        }
    }
    if once(trailer, "drag_end", 37.7, time) {
        handle_action(
            UiAction::DragEnd {
                size: (1024.0, 768.0),
            },
            jobs,
            config,
            state,
            tasks,
        );
        trailer.drag_start = None;
    }
    if once(trailer, "severity", 40.0, time) {
        handle_action(
            UiAction::ChooseSeverity(Severity::NonCritical),
            jobs,
            config,
            state,
            tasks,
        );
    }
    if once(trailer, "reveal", 40.2, time) {
        handle_action(UiAction::Reveal, jobs, config, state, tasks);
    }
    if once(trailer, "rating_cause", 46.6, time) {
        handle_action(
            UiAction::ChooseCause(CauseChoice::Keep(Cause::Product)),
            jobs,
            config,
            state,
            tasks,
        );
    }
    if once(trailer, "rating_bisect", 47.7, time) {
        handle_action(
            UiAction::SetBisect(GateRating::Right),
            jobs,
            config,
            state,
            tasks,
        );
    }
    if once(trailer, "rating_restart", 48.8, time) {
        handle_action(
            UiAction::SetRestart(GateRating::Wrong),
            jobs,
            config,
            state,
            tasks,
        );
    }
    if once(trailer, "rating_reasons", 49.9, time) {
        handle_action(
            UiAction::SetReasons(ReasonRating::MissedCause),
            jobs,
            config,
            state,
            tasks,
        );
    }
    if once(trailer, "submit_rating", 51.3, time) {
        handle_action(UiAction::SubmitRating, jobs, config, state, tasks);
    }
    if once(trailer, "drama_outcomes", 56.0, time) {
        for _ in 0..3 {
            if !matches!(state.overlay, Overlay::None) {
                handle_action(UiAction::CloseOverlay, jobs, config, state, tasks);
            }
        }
        state.status.clear();
        let [safe_job, alarm_job, smoke_job] = trailer.drama_jobs;
        if let Some(slot) = state.outcomes.get_mut(safe_job) {
            *slot = crate::model::MachineOutcome::Safe;
        }
        if let Some(slot) = state.outcomes.get_mut(alarm_job) {
            *slot = crate::model::MachineOutcome::Alarm;
        }
        if let Some(slot) = state.outcomes.get_mut(smoke_job) {
            *slot = crate::model::MachineOutcome::Smoke;
        }
        state.pending_sounds.push(SoundEffect::FireOut);
        state.pending_sounds.push(SoundEffect::Alarm);
        state.pending_sounds.push(SoundEffect::Smoke);
        state.dirty = true;
    }
    if once(trailer, "open_dossier", 62.2, time) && matches!(state.overlay, Overlay::None) {
        handle_action(UiAction::ToggleDossier, jobs, config, state, tasks);
        state.status.clear();
        state.dirty = true;
    }
    if once(trailer, "gag_start", 66.0, time) {
        if matches!(state.overlay, Overlay::Dossier) {
            handle_action(UiAction::ToggleDossier, jobs, config, state, tasks);
        }
        state.overlay = Overlay::None;
        state.status.clear();
        state.dirty = true;
    }
    if once(trailer, "end_card", 69.5, time) {
        if matches!(state.overlay, Overlay::Dossier) {
            handle_action(UiAction::ToggleDossier, jobs, config, state, tasks);
        }
        state.overlay = Overlay::None;
        state.status.clear();
        state.dirty = true;
    }
}

fn scene_two_pose(u: f32) -> (Vec3, Vec3) {
    let position = Vec3::new(
        1.8 + 0.55 * (u * 2.0 * PI).sin(),
        2.0 + 0.35 * (u * PI).sin(),
        16.0 - 19.0 * u,
    );
    let look = Vec3::new(
        position.x + 4.2 * (u * PI).sin() - 0.8,
        1.65 + 0.25 * u,
        position.z - 5.5,
    );
    (position, look)
}

fn apply_camera(
    time: f32,
    jobs: &Jobs,
    trailer: &TrailerState,
    state: &UiState,
    camera: &mut Transform,
) {
    let positions = machine_positions(jobs);
    let job_position = positions
        .get(trailer.job_index)
        .map(|position| Vec3::new(position[0], 1.75, position[2] + 2.75))
        .unwrap_or(Vec3::new(0.0, 1.75, 14.0));
    let job_look = positions
        .get(trailer.job_index)
        .map(|position| Vec3::new(position[0], 1.85, position[2] + 0.35))
        .unwrap_or(Vec3::new(0.0, 1.8, 0.0));
    let alarm_base = positions
        .get(trailer.job_index)
        .map(|position| Vec3::new(position[0], 0.0, position[2]))
        .unwrap_or(Vec3::new(0.0, 0.0, 0.0));
    let (position, look) = if time < 6.0 {
        let u = (time / 6.0).clamp(0.0, 1.0);
        let position = Vec3::new(1.4 * (u * PI).sin(), 2.45 - 0.35 * u, 17.2 - 3.4 * u);
        let look = Vec3::new(0.0, 1.6 + 0.15 * u, -3.0);
        (position, look)
    } else if time < 12.0 {
        let u = ((time - 6.0) / 5.4).clamp(0.0, 1.0);
        scene_two_pose(u)
    } else if time < 56.0 {
        (job_position, job_look)
    } else if time < 62.2 {
        let pull = smoothstep(56.0, 62.2, time);
        let start_position = Vec3::new(alarm_base.x + 0.3, 2.05, alarm_base.z + 3.2);
        let end_position = Vec3::new(alarm_base.x + 1.8, 3.0, alarm_base.z + 8.0);
        let start_look = Vec3::new(alarm_base.x + 0.55, 2.65, alarm_base.z + 0.25);
        let end_look = Vec3::new(alarm_base.x, 2.1, alarm_base.z);
        (
            lerp_vec3(start_position, end_position, pull),
            lerp_vec3(start_look, end_look, pull),
        )
    } else if time < 66.0 {
        (job_position, job_look)
    } else if time < 69.5 {
        (Vec3::new(0.0, 2.6, 9.0), Vec3::new(0.0, 2.0, 0.0))
    } else {
        let u = ((time - 69.5) / (TRAILER_SECONDS - 69.5)).clamp(0.0, 1.0);
        let position = Vec3::new(3.5 * (u * PI * 0.8).sin(), 3.0 - 0.4 * u, 16.8 - 2.0 * u);
        let look = Vec3::new(0.0, 1.55, -2.0);
        (position, look)
    };
    let _ = state;
    camera.translation = position;
    camera.look_at(look, Vec3::Y);
}

#[allow(clippy::too_many_arguments)]
pub fn trailer_drive(
    config: Res<Config>,
    jobs: Res<Jobs>,
    tasks: Res<TaskQueue>,
    mut state: ResMut<UiState>,
    mut trailer: ResMut<TrailerState>,
    mut ignition: ResMut<FireIgnition>,
    mut dimmer: ResMut<LightingDimmer>,
    mut fire_visual: ResMut<FireVisual>,
    mut camera_query: Query<&mut Transform, With<FirstPersonCamera>>,
    mut caption_texts: Query<(&mut Text, &mut TextFont), With<TrailerCaptionText>>,
    mut caption_roots: Query<&mut Node, With<TrailerCaptionRoot>>,
    mut caption_backdrops: Query<
        &mut Node,
        (With<TrailerEndBackdrop>, Without<TrailerCaptionRoot>),
    >,
    mut caption_fades: Query<&mut BackgroundColor, With<TrailerFade>>,
) {
    if !config.record_mode() || trailer.done || trailer.waiting_capture {
        return;
    }
    if trailer.warmup < 2 {
        trailer.warmup += 1;
        return;
    }
    if trailer.frame >= trailer.total_frames {
        return;
    }
    let time = trailer.frame as f32 / TRAILER_FPS as f32;
    trailer.time = time;
    if ignition.levels.len() < state.outcomes.len() {
        ignition.levels.resize(state.outcomes.len(), 1.0);
    }
    for (index, level) in ignition.levels.iter_mut().enumerate() {
        if time < 6.0 {
            let ignite_at = 0.25 + index as f32 * 0.18;
            *level = smoothstep(ignite_at, ignite_at + 0.55, time);
        } else {
            *level = 1.0;
        }
    }
    dimmer.level = if time < 6.0 {
        0.14 + 0.86 * smoothstep(0.4, 5.7, time)
    } else {
        1.0
    };
    let machine_count = state.outcomes.len();
    if time < 66.0 {
        fire_visual.reset_sparkles(machine_count);
    } else {
        if fire_visual.state.levels.len() != machine_count {
            fire_visual.reset_sparkles(machine_count);
        }
        let idle_seconds = (time - 66.0).max(0.0);
        let frame = step_fire(
            &fire_visual.state,
            FireConfig::trailer_gag(),
            idle_seconds,
            machine_count,
            1.0 / TRAILER_FPS as f32,
        );
        fire_visual.state = frame.state;
        fire_visual.crackle_gain = frame.crackle_gain;
        fire_visual.idle_seconds = idle_seconds;
    }
    apply_script(time, &jobs, &config, &mut state, &tasks, &mut trailer);
    if let Ok(mut camera) = camera_query.single_mut() {
        apply_camera(time, &jobs, &trailer, &state, &mut camera);
    }
    update_caption(
        time,
        &mut caption_texts,
        &mut caption_roots,
        &mut caption_backdrops,
        &mut caption_fades,
    );
    trailer.pending_frame = trailer.frame;
    trailer.frame += 1;
    trailer.capture_pending_request = true;
}

pub fn trailer_ui_zoom(
    config: Res<Config>,
    trailer: Res<TrailerState>,
    mut roots: Query<&mut UiTransform, With<UiZoomRoot>>,
) {
    if !config.record_mode() {
        return;
    }
    let shot = zoom_at(trailer.time);
    let center = Vec2::new(960.0, 540.0);
    let translation = shot.target - center - (shot.focus - center) * shot.scale;
    for mut transform in &mut roots {
        transform.scale = Vec2::splat(shot.scale);
        transform.translation = bevy::ui::Val2::px(translation.x, translation.y);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CursorButton {
    AnswerNo,
    AnswerYes,
    CauseKeepProduct,
    BisectRight,
    RestartWrong,
    ReasonMissedCause,
    SubmitRating,
}

fn cursor_button_matches(target: CursorButton, action: &UiAction) -> bool {
    match target {
        CursorButton::AnswerNo => matches!(action, UiAction::AnswerQuestion(false)),
        CursorButton::AnswerYes => matches!(action, UiAction::AnswerQuestion(true)),
        CursorButton::CauseKeepProduct => {
            matches!(
                action,
                UiAction::ChooseCause(CauseChoice::Keep(Cause::Product))
            )
        }
        CursorButton::BisectRight => matches!(action, UiAction::SetBisect(GateRating::Right)),
        CursorButton::RestartWrong => matches!(action, UiAction::SetRestart(GateRating::Wrong)),
        CursorButton::ReasonMissedCause => {
            matches!(action, UiAction::SetReasons(ReasonRating::MissedCause))
        }
        CursorButton::SubmitRating => matches!(action, UiAction::SubmitRating),
    }
}

#[derive(Clone, Copy)]
enum CursorTarget {
    Screen(Vec2),
    Button(CursorButton),
    DragStart,
    DragEnd,
}

struct CursorKey {
    time: f32,
    target: CursorTarget,
}

const CURSOR_KEYS: [CursorKey; 23] = [
    CursorKey {
        time: 29.3,
        target: CursorTarget::Screen(Vec2::new(960.0, 560.0)),
    },
    CursorKey {
        time: 29.9,
        target: CursorTarget::Button(CursorButton::AnswerNo),
    },
    CursorKey {
        time: 30.0,
        target: CursorTarget::Button(CursorButton::AnswerNo),
    },
    CursorKey {
        time: 30.7,
        target: CursorTarget::Button(CursorButton::AnswerNo),
    },
    CursorKey {
        time: 30.8,
        target: CursorTarget::Button(CursorButton::AnswerNo),
    },
    CursorKey {
        time: 31.5,
        target: CursorTarget::Button(CursorButton::AnswerYes),
    },
    CursorKey {
        time: 31.6,
        target: CursorTarget::Button(CursorButton::AnswerYes),
    },
    CursorKey {
        time: 32.75,
        target: CursorTarget::DragStart,
    },
    CursorKey {
        time: 32.9,
        target: CursorTarget::DragStart,
    },
    CursorKey {
        time: 37.7,
        target: CursorTarget::DragEnd,
    },
    CursorKey {
        time: 38.0,
        target: CursorTarget::DragEnd,
    },
    CursorKey {
        time: 45.4,
        target: CursorTarget::Screen(Vec2::new(960.0, 600.0)),
    },
    CursorKey {
        time: 46.2,
        target: CursorTarget::Button(CursorButton::CauseKeepProduct),
    },
    CursorKey {
        time: 46.6,
        target: CursorTarget::Button(CursorButton::CauseKeepProduct),
    },
    CursorKey {
        time: 47.3,
        target: CursorTarget::Button(CursorButton::BisectRight),
    },
    CursorKey {
        time: 47.7,
        target: CursorTarget::Button(CursorButton::BisectRight),
    },
    CursorKey {
        time: 48.4,
        target: CursorTarget::Button(CursorButton::RestartWrong),
    },
    CursorKey {
        time: 48.8,
        target: CursorTarget::Button(CursorButton::RestartWrong),
    },
    CursorKey {
        time: 49.5,
        target: CursorTarget::Button(CursorButton::ReasonMissedCause),
    },
    CursorKey {
        time: 49.9,
        target: CursorTarget::Button(CursorButton::ReasonMissedCause),
    },
    CursorKey {
        time: 50.8,
        target: CursorTarget::Button(CursorButton::SubmitRating),
    },
    CursorKey {
        time: 51.3,
        target: CursorTarget::Button(CursorButton::SubmitRating),
    },
    CursorKey {
        time: 51.8,
        target: CursorTarget::Button(CursorButton::SubmitRating),
    },
];

const CURSOR_CLICKS: [f32; 9] = [30.0, 30.8, 31.6, 37.7, 46.6, 47.7, 48.8, 49.9, 51.3];
const CURSOR_WINDOWS: [(f32, f32); 2] = [(29.3, 38.1), (45.4, 51.8)];

fn button_center(
    target: CursorButton,
    buttons: &Query<(&UiButtonAction, &UiGlobalTransform)>,
) -> Option<Vec2> {
    for (action, transform) in buttons.iter() {
        if cursor_button_matches(target, &action.0) {
            let (_, _, translation) = transform.to_scale_angle_translation();
            if translation.x > 1.0
                && translation.y > 1.0
                && translation.x < 1919.0
                && translation.y < 1079.0
            {
                return Some(translation);
            }
        }
    }
    None
}

fn evidence_screen_point(
    fraction: Vec2,
    zoom_scale: f32,
    evidence: &Query<(&ComputedNode, &UiGlobalTransform), With<EvidenceFrame>>,
) -> Option<Vec2> {
    let (node, transform) = evidence.iter().next()?;
    let (_, _, center) = transform.to_scale_angle_translation();
    let size = node.size() * node.inverse_scale_factor() * zoom_scale;
    Some(center + (fraction - Vec2::splat(0.5)) * size)
}

fn drag_cursor_fraction(state: &UiState) -> Option<Vec2> {
    let Overlay::Judge(judge) = &state.overlay else {
        return None;
    };
    let drag = judge.drag?;
    let (left, top, width, height) = drag_fraction_rect(drag.start, drag.distance, drag.size);
    Some(Vec2::new(left + width, top + height))
}

fn cursor_target_position(
    target: CursorTarget,
    trailer: &TrailerState,
    state: &UiState,
    buttons: &Query<(&UiButtonAction, &UiGlobalTransform)>,
    evidence: &Query<(&ComputedNode, &UiGlobalTransform), With<EvidenceFrame>>,
) -> Option<Vec2> {
    match target {
        CursorTarget::Screen(point) => Some(point),
        CursorTarget::Button(button) => button_center(button, buttons),
        CursorTarget::DragStart => {
            evidence_screen_point(Vec2::new(0.24, 0.26), zoom_at(trailer.time).scale, evidence)
        }
        CursorTarget::DragEnd => drag_cursor_fraction(state)
            .and_then(|fraction| {
                evidence_screen_point(fraction, zoom_at(trailer.time).scale, evidence)
            })
            .or(Some(trailer.cursor_last)),
    }
}

pub fn trailer_cursor(
    config: Res<Config>,
    state: Res<UiState>,
    mut trailer: ResMut<TrailerState>,
    buttons: Query<(&UiButtonAction, &UiGlobalTransform)>,
    evidence: Query<(&ComputedNode, &UiGlobalTransform), With<EvidenceFrame>>,
    mut cursors: Query<
        (
            &mut Node,
            &mut UiTransform,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        With<TrailerCursor>,
    >,
) {
    if !config.record_mode() {
        return;
    }
    let time = trailer.time;
    let visible = CURSOR_WINDOWS
        .iter()
        .any(|(start, end)| time >= *start && time <= *end);
    let pulse = CURSOR_CLICKS
        .iter()
        .filter_map(|click| {
            let distance = (time - click).abs();
            if distance < 0.12 {
                Some(1.0 - distance / 0.12)
            } else {
                None
            }
        })
        .fold(0.0_f32, f32::max);
    if !visible {
        for (mut node, _, _, _) in &mut cursors {
            node.display = Display::None;
        }
        return;
    }
    let drag_active = (32.9..=37.7).contains(&time)
        && matches!(
            &state.overlay,
            Overlay::Judge(judge) if judge.drag.is_some()
        );
    let position = if drag_active {
        drag_cursor_fraction(&state)
            .and_then(|fraction| evidence_screen_point(fraction, zoom_at(time).scale, &evidence))
            .or(Some(trailer.cursor_last))
    } else {
        let mut index = 0;
        for (candidate, key) in CURSOR_KEYS.iter().enumerate() {
            if time + 1e-4 >= key.time {
                index = candidate;
            }
        }
        if time <= CURSOR_KEYS[0].time {
            cursor_target_position(CURSOR_KEYS[0].target, &trailer, &state, &buttons, &evidence)
        } else if index + 1 >= CURSOR_KEYS.len() {
            cursor_target_position(
                CURSOR_KEYS[index].target,
                &trailer,
                &state,
                &buttons,
                &evidence,
            )
        } else {
            let previous = &CURSOR_KEYS[index];
            let next = &CURSOR_KEYS[index + 1];
            let a = cursor_target_position(previous.target, &trailer, &state, &buttons, &evidence)
                .unwrap_or(trailer.cursor_last);
            let b = cursor_target_position(next.target, &trailer, &state, &buttons, &evidence)
                .unwrap_or(trailer.cursor_last);
            let blend = smoothstep(previous.time, next.time, time);
            Some(a.lerp(b, blend))
        }
    };
    let Some(position) = position else {
        return;
    };
    trailer.cursor_last = position;
    for (mut node, mut transform, mut background, mut border) in &mut cursors {
        node.display = Display::Flex;
        transform.translation = bevy::ui::Val2::px(position.x - 13.0, position.y - 13.0);
        let scale = if pulse > 0.0 { 1.0 - 0.35 * pulse } else { 1.0 };
        transform.scale = Vec2::splat(scale);
        background.0 = if pulse > 0.0 {
            Color::srgba(1.0, 0.9, 0.2, 0.98)
        } else {
            Color::srgba(0.25, 0.85, 1.0, 0.95)
        };
        *border = BorderColor::all(if pulse > 0.0 {
            Color::srgb(0.0, 0.2, 0.3)
        } else {
            Color::srgb(0.02, 0.03, 0.05)
        });
    }
}

pub fn trailer_capture(
    mut commands: Commands,
    config: Res<Config>,
    mut trailer: ResMut<TrailerState>,
) {
    if !config.record_mode()
        || trailer.done
        || trailer.waiting_capture
        || !trailer.capture_pending_request
    {
        return;
    }
    let frame = trailer.pending_frame;
    let path = trailer.dir.join(format!("frame_{frame:06}.ppm"));
    trailer.capture_pending_request = false;
    trailer.waiting_capture = true;
    commands.spawn(Screenshot::primary_window()).observe(
        move |captured: On<ScreenshotCaptured>, mut trailer: ResMut<TrailerState>| {
            let image = captured.image.clone();
            match image.try_into_dynamic() {
                Ok(dynamic) => {
                    let rgb = dynamic.to_rgb8();
                    let raw = scale_rgb_frame(&rgb, 1920, 1080);
                    let write_result = fs::File::create(&path).and_then(|file| {
                        let mut writer = std::io::BufWriter::new(file);
                        write!(writer, "P6\n1920 1080\n255\n").map_err(std::io::Error::other)?;
                        writer.write_all(&raw).map_err(std::io::Error::other)?;
                        writer.flush().map_err(std::io::Error::other)
                    });
                    if let Err(error) = write_result {
                        eprintln!("trailer: failed to write {}: {error}", path.display());
                    }
                }
                Err(error) => eprintln!("trailer: failed to convert frame: {error}"),
            }
            trailer.capture_done = true;
        },
    );
}

fn scale_rgb_frame(rgb: &image::RgbImage, width: u32, height: u32) -> Vec<u8> {
    let (source_w, source_h) = rgb.dimensions();
    let source = rgb.as_raw();
    if source_w == width && source_h == height {
        return source.clone();
    }
    let mut output = vec![0_u8; (width * height * 3) as usize];
    for y in 0..height {
        let source_y = (y as u64 * source_h as u64 / height as u64) as usize;
        let source_row = source_y * source_w as usize * 3;
        let target_row = y as usize * width as usize * 3;
        for x in 0..width {
            let source_x = (x as u64 * source_w as u64 / width as u64) as usize;
            let from = source_row + source_x * 3;
            let to = target_row + x as usize * 3;
            output[to..to + 3].copy_from_slice(&source[from..from + 3]);
        }
    }
    output
}

pub fn trailer_finish(
    config: Res<Config>,
    mut trailer: ResMut<TrailerState>,
    mut exit: MessageWriter<AppExit>,
) {
    if !config.record_mode() || !trailer.waiting_capture || !trailer.capture_done {
        return;
    }
    trailer.capture_done = false;
    trailer.waiting_capture = false;
    if trailer.frame < trailer.total_frames {
        return;
    }
    trailer.done = true;
    match write_trailer_audio(&trailer.dir) {
        Ok(levels) => eprintln!(
            "trailer: wrote {} frames at {} fps to {}; audio peak={:.4} rms={:.4}",
            trailer.total_frames,
            TRAILER_FPS,
            trailer.dir.display(),
            levels.0,
            levels.1
        ),
        Err(error) => eprintln!("trailer: could not write audio mix: {error}"),
    }
    exit.write(AppExit::Success);
}

fn write_trailer_audio(dir: &Path) -> std::io::Result<(f32, f32)> {
    let music = synthesize_music();
    let sample_rate = music.sample_rate;
    let total = (TRAILER_SECONDS * sample_rate as f32).round() as usize;
    let mut samples = vec![0.0_f32; total];
    for (index, sample) in music.samples.iter().take(total).enumerate() {
        samples[index] += sample * 0.82;
    }
    let cues = [
        (0.3, SoundEffect::FireCrackle, 0.9),
        (1.3, SoundEffect::FireCrackle, 0.8),
        (2.4, SoundEffect::FireCrackle, 0.85),
        (3.5, SoundEffect::FireCrackle, 0.8),
        (4.6, SoundEffect::FireCrackle, 0.75),
        (5.5, SoundEffect::FireCrackle, 0.7),
        (12.0, SoundEffect::InspectOpen, 1.0),
        (12.05, SoundEffect::Button, 0.7),
        (18.0, SoundEffect::Button, 0.8),
        (23.0, SoundEffect::Button, 0.8),
        (29.0, SoundEffect::Button, 0.8),
        (30.0, SoundEffect::Button, 0.9),
        (30.8, SoundEffect::Button, 0.9),
        (31.6, SoundEffect::Button, 0.9),
        (37.7, SoundEffect::EvidenceMark, 1.1),
        (40.0, SoundEffect::Button, 0.8),
        (40.2, SoundEffect::Reveal, 1.0),
        (46.6, SoundEffect::Button, 0.9),
        (47.7, SoundEffect::Button, 0.9),
        (48.8, SoundEffect::Button, 0.9),
        (49.9, SoundEffect::Button, 0.9),
        (51.3, SoundEffect::Button, 1.0),
        (56.05, SoundEffect::Alarm, 1.0),
        (58.05, SoundEffect::Alarm, 0.85),
        (60.05, SoundEffect::Alarm, 0.85),
        (62.2, SoundEffect::Achievement, 1.0),
        (66.05, SoundEffect::Smoke, 0.8),
        (66.7, SoundEffect::FireCrackle, 0.45),
        (67.4, SoundEffect::FireCrackle, 0.45),
    ];
    for (time, effect, gain) in cues {
        let effect_buffer = synthesize_effect(effect, 1.0);
        let start = (time * sample_rate as f32).round() as usize;
        for (offset, sample) in effect_buffer.samples.iter().enumerate() {
            if start + offset < total {
                samples[start + offset] += sample * gain;
            }
        }
    }
    let fade_in = (0.35 * sample_rate as f32).round() as usize;
    for (index, sample) in samples.iter_mut().take(fade_in.min(total)).enumerate() {
        *sample *= index as f32 / fade_in.max(1) as f32;
    }
    let fade_out = (1.2 * sample_rate as f32).round() as usize;
    for (index, sample) in samples
        .iter_mut()
        .rev()
        .take(fade_out.min(total))
        .enumerate()
    {
        *sample *= index as f32 / fade_out.max(1) as f32;
    }
    let peak = samples
        .iter()
        .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
    if peak > 0.9 {
        let scale = 0.9 / peak;
        for sample in &mut samples {
            *sample *= scale;
        }
    }
    let buffer = AudioBuffer {
        sample_rate,
        samples,
    };
    buffer.write_wav(&dir.join("audio.wav"))?;
    let levels = buffer.levels();
    Ok((levels.peak, levels.rms))
}

pub fn trailer_systems(app: &mut App) {
    app.add_systems(First, trailer_clock.before(TimeSystems))
        .add_systems(Update, trailer_cursor.after(trailer_ui_zoom))
        .add_systems(PostUpdate, trailer_capture)
        .add_systems(Last, trailer_finish);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_match_storyboard_times_and_text() {
        assert_eq!(caption_at(0.0), (CAPTIONS[0], false));
        assert_eq!(caption_at(8.0), (CAPTIONS[1], false));
        assert_eq!(caption_at(15.0), (CAPTIONS[2], false));
        assert_eq!(caption_at(20.0), (CAPTIONS[3], false));
        assert_eq!(caption_at(25.0), (CAPTIONS[4], false));
        assert!(
            caption_at(25.0)
                .0
                .contains("test missed a dependency conflict")
        );
        assert_eq!(caption_at(32.0), (CAPTIONS[5], false));
        assert_eq!(caption_at(42.0), (CAPTIONS[6], false));
        assert_eq!(caption_at(48.0), (CAPTIONS[7], false));
        assert_eq!(
            caption_at(48.0).0,
            "Rate the investigation: cause, bisect, restart, reasons."
        );
        assert_eq!(caption_at(58.0), (CAPTIONS[8], false));
        assert_eq!(caption_at(67.0), (CAPTIONS[9], false));
        assert_eq!(caption_at(67.0).0, "Ignore it for too long...");
        let (end, end_card) = caption_at(72.0);
        assert!(end_card);
        assert!(end.contains(
            "Your judgments can show where the investigator fails - and make it better."
        ));
        assert!(end.contains("openQA Control Room - prototype. Play a few cases."));
        assert!(end.contains("github.com/okurz/openqa-control-room"));
        assert!(end.contains("make fetch && make run"));
        assert_eq!(zoom_at(0.0).scale, 1.0);
        assert!(zoom_at(25.0).scale > 1.5);
        assert!(zoom_at(48.0).scale > 1.5);
        assert_eq!(zoom_at(72.0).scale, 1.0);
        assert_eq!(fade_alpha(6.0), 1.0);
        assert_eq!(fade_alpha(12.0), 0.0);
        assert_eq!(fade_alpha(62.2), 1.0);
        assert_eq!(fade_alpha(56.0), 0.0);
        assert_eq!(smoothstep(0.0, 1.0, -1.0), 0.0);
        assert_eq!(smoothstep(0.0, 1.0, 2.0), 1.0);
        assert!((smoothstep(0.0, 1.0, 0.5) - 0.5).abs() < 0.001);
        assert!(cursor_button_matches(
            CursorButton::CauseKeepProduct,
            &UiAction::ChooseCause(CauseChoice::Keep(Cause::Product))
        ));
        assert!(cursor_button_matches(
            CursorButton::ReasonMissedCause,
            &UiAction::SetReasons(ReasonRating::MissedCause)
        ));
        assert_eq!(CURSOR_CLICKS.len(), 9);
        let source =
            image::RgbImage::from_raw(2, 2, vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255])
                .unwrap();
        let scaled = scale_rgb_frame(&source, 4, 4);
        assert_eq!(scaled.len(), 4 * 4 * 3);
        assert_eq!(&scaled[0..3], &[255, 0, 0]);
        assert_eq!(scale_rgb_frame(&source, 2, 2), source.into_raw());
    }
}
