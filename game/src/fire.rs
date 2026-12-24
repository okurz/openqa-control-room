use std::time::Instant;

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use clap::ValueEnum;
use ocr_core::SoundEffect;

use crate::assets::Jobs;
use crate::cli::Config;
use crate::state::UiState;

pub const DEFAULT_ESCALATE_AFTER: f32 = 420.0;
pub const SPREAD_SECONDS: f32 = 4.0;
pub const RAMP_SECONDS: f32 = 0.8;
pub const CALM_SECONDS: f32 = 3.0;
pub const CRACKLE_BOOST: f32 = 0.3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum FireStyle {
    Sparkles,
    Flames,
    Escalate,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FireConfig {
    pub style: FireStyle,
    pub escalate_after: f32,
    pub spread_seconds: f32,
    pub ramp_seconds: f32,
    pub calm_seconds: f32,
}

impl FireConfig {
    pub fn new(style: FireStyle, escalate_after: f32) -> Self {
        Self {
            style,
            escalate_after: escalate_after.max(0.0),
            spread_seconds: SPREAD_SECONDS,
            ramp_seconds: RAMP_SECONDS,
            calm_seconds: CALM_SECONDS,
        }
    }

    pub fn trailer_gag() -> Self {
        Self {
            style: FireStyle::Escalate,
            escalate_after: 0.0,
            spread_seconds: 2.4,
            ramp_seconds: 0.7,
            calm_seconds: CALM_SECONDS,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FireState {
    pub levels: Vec<f32>,
    pub cue_fired: bool,
}

impl FireState {
    pub fn new(machine_count: usize) -> Self {
        Self {
            levels: vec![0.0; machine_count],
            cue_fired: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FireFrame {
    pub state: FireState,
    pub cue: bool,
    pub crackle_gain: f32,
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let span = (edge1 - edge0).max(1e-5);
    let t = ((value - edge0) / span).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn move_toward(current: f32, target: f32, max_delta: f32) -> f32 {
    if current < target {
        (current + max_delta).min(target)
    } else {
        (current - max_delta).max(target)
    }
}

pub fn step_fire(
    previous: &FireState,
    config: FireConfig,
    idle_seconds: f32,
    machine_count: usize,
    dt: f32,
) -> FireFrame {
    let threshold = config.escalate_after.max(0.0);
    let idle_active = idle_seconds + 1e-4 >= threshold;
    let escalating = config.style == FireStyle::Escalate && idle_active;
    let cue = escalating && !previous.cue_fired;
    let cue_fired = escalating;
    let dt = dt.max(0.0);
    let mut levels = Vec::with_capacity(machine_count);
    for index in 0..machine_count {
        let previous_level = previous
            .levels
            .get(index)
            .copied()
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        let target = match config.style {
            FireStyle::Sparkles => 0.0,
            FireStyle::Flames => 1.0,
            FireStyle::Escalate => {
                if idle_active {
                    let delay = if machine_count <= 1 {
                        0.0
                    } else {
                        config.spread_seconds.max(0.0) * index as f32 / (machine_count as f32 - 1.0)
                    };
                    let start = threshold + delay;
                    smoothstep(start, start + config.ramp_seconds.max(0.001), idle_seconds)
                } else {
                    0.0
                }
            }
        };
        let level = if target >= previous_level {
            target
        } else {
            let step = if config.calm_seconds > 0.0 {
                dt / config.calm_seconds
            } else {
                1.0
            };
            move_toward(previous_level, target, step)
        };
        levels.push(level.clamp(0.0, 1.0));
    }
    let max_level = levels.iter().copied().fold(0.0_f32, f32::max);
    FireFrame {
        state: FireState { levels, cue_fired },
        cue,
        crackle_gain: 1.0 + CRACKLE_BOOST * max_level,
    }
}

#[derive(Resource, Debug, Clone)]
pub struct FireVisual {
    pub state: FireState,
    pub idle_seconds: f32,
    pub crackle_gain: f32,
}

impl Default for FireVisual {
    fn default() -> Self {
        Self {
            state: FireState::default(),
            idle_seconds: 0.0,
            crackle_gain: 1.0,
        }
    }
}

impl FireVisual {
    pub fn for_config(config: &Config, machine_count: usize) -> Self {
        let level = if config.record_mode() {
            0.0
        } else {
            match config.fire_style {
                FireStyle::Flames => 1.0,
                FireStyle::Sparkles | FireStyle::Escalate => 0.0,
            }
        };
        Self {
            state: FireState {
                levels: vec![level; machine_count],
                cue_fired: false,
            },
            idle_seconds: 0.0,
            crackle_gain: 1.0 + CRACKLE_BOOST * level,
        }
    }

    pub fn level(&self, job: usize) -> f32 {
        self.state.levels.get(job).copied().unwrap_or(0.0)
    }

    pub fn reset_sparkles(&mut self, machine_count: usize) {
        self.state = FireState::new(machine_count);
        self.idle_seconds = 0.0;
        self.crackle_gain = 1.0;
    }
}

#[derive(Resource)]
pub struct IdleTracker {
    last_input: Instant,
}

impl Default for IdleTracker {
    fn default() -> Self {
        Self {
            last_input: Instant::now(),
        }
    }
}

impl IdleTracker {
    pub fn touch(&mut self) {
        self.last_input = Instant::now();
    }

    pub fn idle_seconds(&self) -> f32 {
        self.last_input.elapsed().as_secs_f32()
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update_fire_state(
    config: Res<Config>,
    jobs: Res<Jobs>,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut idle: ResMut<IdleTracker>,
    mut visual: ResMut<FireVisual>,
    mut state: ResMut<UiState>,
) {
    if config.record_mode() {
        return;
    }
    let key_activity = keys.get_pressed().next().is_some()
        || keys.get_just_pressed().next().is_some()
        || keys.get_just_released().next().is_some();
    let mouse_activity = mouse_buttons.get_pressed().next().is_some()
        || mouse_buttons.get_just_pressed().next().is_some()
        || mouse_buttons.get_just_released().next().is_some();
    let active = key_activity
        || mouse_activity
        || motion.delta.length_squared() > 0.0
        || scroll.delta.length_squared() > 0.0;
    let idle_seconds = if active {
        idle.touch();
        0.0
    } else {
        idle.idle_seconds()
    };
    visual.idle_seconds = idle_seconds;
    let fire_config = FireConfig::new(config.fire_style, config.escalate_after);
    let dt = time.delta_secs().clamp(0.0, 0.25);
    let frame = step_fire(&visual.state, fire_config, idle_seconds, jobs.len(), dt);
    visual.state = frame.state;
    visual.crackle_gain = frame.crackle_gain;
    if frame.cue {
        state.pending_sounds.push(SoundEffect::Smoke);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    fn level_epsilon(value: f32, expected: f32) -> bool {
        (value - expected).abs() < 1e-3
    }

    #[test]
    fn sparkles_stay_off_and_flames_are_immediate() {
        let previous = FireState::new(3);
        let sparkles = step_fire(
            &previous,
            FireConfig::new(FireStyle::Sparkles, 420.0),
            1000.0,
            3,
            1.0 / 30.0,
        );
        assert_eq!(sparkles.state.levels, vec![0.0, 0.0, 0.0]);
        assert!(!sparkles.cue);
        assert!(level_epsilon(sparkles.crackle_gain, 1.0));

        let flames = step_fire(
            &previous,
            FireConfig::new(FireStyle::Flames, 420.0),
            0.0,
            3,
            1.0 / 30.0,
        );
        assert_eq!(flames.state.levels, vec![1.0, 1.0, 1.0]);
        assert!(!flames.cue);
        assert!(level_epsilon(flames.crackle_gain, 1.0 + CRACKLE_BOOST));
    }

    #[test]
    fn escalate_waits_for_threshold_then_spreads_machine_by_machine() {
        let config = FireConfig::new(FireStyle::Escalate, 420.0);
        let initial = FireState::new(5);
        let before = step_fire(&initial, config, 419.9, 5, 0.1);
        assert_eq!(before.state.levels, vec![0.0; 5]);
        assert!(!before.cue);
        assert!(!before.state.cue_fired);

        let start = step_fire(&before.state, config, 420.0, 5, 0.1);
        assert!(start.cue);
        assert!(start.state.cue_fired);
        assert!(level_epsilon(start.state.levels[0], 0.0));
        assert!(level_epsilon(start.state.levels[4], 0.0));

        let middle = step_fire(
            &start.state,
            config,
            420.0 + config.spread_seconds * 0.5 + config.ramp_seconds * 0.5,
            5,
            0.1,
        );
        assert!(middle.state.levels[0] > middle.state.levels[2]);
        assert!(middle.state.levels[2] > middle.state.levels[4]);

        let full = step_fire(
            &middle.state,
            config,
            420.0 + config.spread_seconds + config.ramp_seconds + 0.01,
            5,
            0.1,
        );
        assert!(full.state.levels.iter().all(|level| *level > 0.999));
        assert!(!full.cue);
        assert!(level_epsilon(full.crackle_gain, 1.0 + CRACKLE_BOOST));

        let repeat = step_fire(
            &full.state,
            config,
            420.0 + config.spread_seconds + config.ramp_seconds + 0.02,
            5,
            0.1,
        );
        assert!(!repeat.cue);
    }

    #[test]
    fn input_calms_flames_back_over_a_few_seconds_and_cue_rearms() {
        let config = FireConfig::new(FireStyle::Escalate, 10.0);
        let mut state = step_fire(
            &FireState::new(2),
            config,
            10.0 + config.spread_seconds + config.ramp_seconds,
            2,
            0.1,
        )
        .state;
        assert!(state.levels.iter().all(|level| *level > 0.99));
        let mut frames = 0;
        let mut last = 1.0_f32;
        while state.levels.iter().any(|level| *level > 0.01) && frames < 1000 {
            let frame = step_fire(&state, config, 0.0, 2, 0.1);
            assert!(!frame.cue);
            assert!(!frame.state.cue_fired);
            last = frame.state.levels[0];
            state = frame.state;
            frames += 1;
        }
        assert!(frames <= 31);
        assert!(last <= 0.02);
        let again = step_fire(&state, config, 10.0, 2, 0.1);
        assert!(again.cue);
    }

    #[test]
    fn single_machine_escalates_over_the_ramp() {
        let config = FireConfig::new(FireStyle::Escalate, 5.0);
        let before = FireState::new(1);
        let mid = step_fire(&before, config, 5.0 + config.ramp_seconds * 0.5, 1, 0.1);
        assert!(mid.state.levels[0] > 0.0 && mid.state.levels[0] < 1.0);
        let end = step_fire(&mid.state, config, 5.0 + config.ramp_seconds, 1, 0.1);
        assert!(end.state.levels[0] > 0.999);
    }

    #[test]
    fn fire_visual_initial_style_matches_config() {
        let mut config = Config::from_args(
            &crate::cli::Args::try_parse_from(["control-room-game"]).expect("parse"),
            "alice".to_string(),
        );
        assert!(level_epsilon(
            FireVisual::for_config(&config, 4).level(0),
            0.0
        ));
        config.fire_style = FireStyle::Flames;
        let flames = FireVisual::for_config(&config, 4);
        assert!(level_epsilon(flames.level(0), 1.0));
        assert!(flames.crackle_gain > 1.0);
        config.record_dir = Some(std::path::PathBuf::from("/tmp/frames"));
        let trailer = FireVisual::for_config(&config, 4);
        assert!(level_epsilon(trailer.level(0), 0.0));
    }
}
