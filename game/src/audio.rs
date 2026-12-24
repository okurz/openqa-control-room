use std::collections::{BTreeMap, BTreeSet, HashMap};

use bevy::audio::{
    AudioPlayer, AudioSink, AudioSinkPlayback, AudioSource, PlaybackMode, PlaybackSettings,
    SpatialAudioSink, Volume,
};
use bevy::prelude::*;
use ocr_core::{SoundEffect, synthesize_effect, synthesize_music};

use crate::assets::Jobs;
use crate::cli::Config;
use crate::fire::FireVisual;
use crate::model::MachineOutcome;
use crate::state::{Overlay, UiState};
use crate::world::{FirstPersonCamera, machine_positions};

#[derive(Component)]
pub struct MusicAudio;

#[derive(Component)]
pub struct FireCrackleAudio {
    pub job: usize,
}

#[derive(Resource)]
pub struct GameAudio {
    pub effect_handles: HashMap<SoundEffect, Handle<AudioSource>>,
    pub crackles: BTreeMap<usize, Entity>,
    rng: u32,
    last_camera: Option<Vec3>,
    footstep_distance: f32,
    last_target: Option<usize>,
    last_music_volume: Option<f32>,
    last_fire_volume: Option<f32>,
}

impl Default for GameAudio {
    fn default() -> Self {
        Self {
            effect_handles: HashMap::new(),
            crackles: BTreeMap::new(),
            rng: 0x00c0_ffee,
            last_camera: None,
            footstep_distance: 0.0,
            last_target: None,
            last_music_volume: None,
            last_fire_volume: None,
        }
    }
}

impl GameAudio {
    fn next_pitch(&mut self, spread: f32) -> f32 {
        let mut state = self.rng;
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        self.rng = state;
        let unit = ((state >> 8) & 0xffff) as f32 / 65_535.0 * 2.0 - 1.0;
        1.0 + unit * spread
    }
}

fn pitch_spread(effect: SoundEffect) -> f32 {
    match effect {
        SoundEffect::Footstep => 0.08,
        SoundEffect::Aim | SoundEffect::Button | SoundEffect::EvidenceMark => 0.03,
        _ => 0.015,
    }
}

fn effect_gain(effect: SoundEffect) -> f32 {
    match effect {
        SoundEffect::Footstep => 0.55,
        SoundEffect::Aim => 0.5,
        SoundEffect::FireCrackle => 0.25,
        _ => 1.0,
    }
}

pub fn setup_audio(
    mut commands: Commands,
    mut audio_assets: ResMut<Assets<AudioSource>>,
    config: Res<Config>,
    state: Res<UiState>,
    mut audio: ResMut<GameAudio>,
) {
    if config.silent_audio() {
        return;
    }
    let music = synthesize_music();
    let music_handle = audio_assets.add(AudioSource {
        bytes: music.to_wav_bytes().into(),
    });
    commands.spawn((
        MusicAudio,
        AudioPlayer::new(music_handle),
        PlaybackSettings {
            mode: PlaybackMode::Loop,
            volume: Volume::Linear(state.audio_settings.effective_music_volume(false)),
            ..default()
        },
    ));
    for effect in SoundEffect::ALL {
        let buffer = synthesize_effect(effect, 1.0);
        let handle = audio_assets.add(AudioSource {
            bytes: buffer.to_wav_bytes().into(),
        });
        audio.effect_handles.insert(effect, handle);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update_audio(
    mut commands: Commands,
    config: Res<Config>,
    jobs: Res<Jobs>,
    fire: Res<FireVisual>,
    mut state: ResMut<UiState>,
    mut audio: ResMut<GameAudio>,
    camera: Query<&GlobalTransform, With<FirstPersonCamera>>,
    mut music_sinks: Query<&mut AudioSink, With<MusicAudio>>,
    mut fire_sinks: Query<&mut SpatialAudioSink, With<FireCrackleAudio>>,
    crackle_entities: Query<(Entity, &FireCrackleAudio)>,
) {
    if config.silent_audio() {
        return;
    }
    let effects_volume = state.audio_settings.effective_effects_volume();
    for effect in std::mem::take(&mut state.pending_sounds) {
        if effect == SoundEffect::FireCrackle {
            continue;
        }
        let Some(handle) = audio.effect_handles.get(&effect).cloned() else {
            continue;
        };
        let pitch = audio.next_pitch(pitch_spread(effect));
        commands.spawn((
            AudioPlayer::new(handle),
            PlaybackSettings {
                mode: PlaybackMode::Despawn,
                volume: Volume::Linear(effects_volume * effect_gain(effect)),
                speed: pitch,
                ..default()
            },
        ));
    }
    if state.target_job != audio.last_target {
        audio.last_target = state.target_job;
        if matches!(state.overlay, Overlay::None) && state.target_job.is_some() {
            state.pending_sounds.push(SoundEffect::Aim);
        }
    }
    if let Ok(transform) = camera.single() {
        let position = transform.translation();
        if let Some(previous) = audio.last_camera
            && matches!(state.overlay, Overlay::None)
        {
            audio.footstep_distance += (position - previous).length();
        }
        audio.last_camera = Some(position);
    }
    if audio.footstep_distance > 1.7 && matches!(state.overlay, Overlay::None) {
        audio.footstep_distance = 0.0;
        if let Some(handle) = audio.effect_handles.get(&SoundEffect::Footstep).cloned() {
            let pitch = audio.next_pitch(pitch_spread(SoundEffect::Footstep));
            commands.spawn((
                AudioPlayer::new(handle),
                PlaybackSettings {
                    mode: PlaybackMode::Despawn,
                    volume: Volume::Linear(effects_volume * effect_gain(SoundEffect::Footstep)),
                    speed: pitch,
                    ..default()
                },
            ));
        }
    }
    let active_fire: BTreeSet<usize> = state
        .outcomes
        .iter()
        .enumerate()
        .filter(|(_, outcome)| **outcome == MachineOutcome::Fire)
        .map(|(job, _)| job)
        .collect();
    for (entity, emitter) in &crackle_entities {
        if !active_fire.contains(&emitter.job) {
            commands.entity(entity).despawn();
        }
    }
    audio.crackles.retain(|job, _| active_fire.contains(job));
    let positions = machine_positions(&jobs);
    for job in active_fire {
        if audio.crackles.contains_key(&job) {
            continue;
        }
        let Some(handle) = audio.effect_handles.get(&SoundEffect::FireCrackle).cloned() else {
            continue;
        };
        let position = positions
            .get(job)
            .map(|position| Vec3::new(position[0], 2.4, position[2]))
            .unwrap_or(Vec3::ZERO);
        let entity = commands
            .spawn((
                FireCrackleAudio { job },
                AudioPlayer::new(handle),
                PlaybackSettings {
                    mode: PlaybackMode::Loop,
                    spatial: true,
                    volume: Volume::Linear(
                        effects_volume * effect_gain(SoundEffect::FireCrackle) * fire.crackle_gain,
                    ),
                    ..default()
                },
                Transform::from_translation(position),
            ))
            .id();
        audio.crackles.insert(job, entity);
    }
    let ducked = matches!(state.overlay, Overlay::Inspect(_) | Overlay::Judge(_));
    let music_volume = state.audio_settings.effective_music_volume(ducked);
    if audio.last_music_volume != Some(music_volume)
        && let Some(mut sink) = music_sinks.iter_mut().next()
    {
        sink.set_volume(Volume::Linear(music_volume));
        audio.last_music_volume = Some(music_volume);
    }
    let fire_volume = effects_volume * effect_gain(SoundEffect::FireCrackle) * fire.crackle_gain;
    if audio.last_fire_volume != Some(fire_volume) {
        for mut sink in &mut fire_sinks {
            sink.set_volume(Volume::Linear(fire_volume));
        }
        audio.last_fire_volume = Some(fire_volume);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_variation_stays_in_range_and_differs() {
        let mut audio = GameAudio::default();
        let first = audio.next_pitch(0.08);
        let second = audio.next_pitch(0.08);
        assert!((0.92..=1.08).contains(&first));
        assert!((0.92..=1.08).contains(&second));
        assert_ne!(first, second);
        for effect in SoundEffect::ALL {
            assert!(pitch_spread(effect) > 0.0);
            assert!(effect_gain(effect) > 0.0 && effect_gain(effect) <= 1.0);
        }
    }
}
