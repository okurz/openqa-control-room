use std::f32::consts::TAU;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const SAMPLE_RATE: u32 = 22_050;
pub const MUSIC_DURATION_SECS: f32 = 360.0;
const MUSIC_BPM: f32 = 96.0;
const MUSIC_SECTIONS: usize = 18;
const BARS_PER_SECTION: usize = 8;
const MUSIC_PEAK_TARGET: f32 = 0.42;

const SECTION_ARRANGEMENT: [usize; MUSIC_SECTIONS] =
    [0, 1, 2, 1, 3, 1, 4, 1, 0, 2, 5, 1, 3, 6, 1, 4, 2, 7];

const CHORD_PATTERNS: [[(i8, bool); BARS_PER_SECTION]; 8] = [
    [
        (0, true),
        (-1, false),
        (-2, true),
        (3, false),
        (0, true),
        (-1, false),
        (-4, true),
        (-5, false),
    ],
    [
        (0, true),
        (0, true),
        (5, false),
        (-1, false),
        (-2, true),
        (3, false),
        (-4, true),
        (-3, true),
    ],
    [
        (0, true),
        (2, false),
        (-1, false),
        (-2, true),
        (3, false),
        (0, true),
        (-5, false),
        (-4, true),
    ],
    [
        (-2, true),
        (-1, false),
        (0, true),
        (5, false),
        (3, false),
        (-4, true),
        (-2, true),
        (-5, false),
    ],
    [
        (0, false),
        (-1, true),
        (-2, false),
        (3, true),
        (5, false),
        (-1, true),
        (-4, false),
        (-5, true),
    ],
    [
        (3, false),
        (0, true),
        (-1, false),
        (-2, true),
        (-5, false),
        (-4, true),
        (0, false),
        (-3, true),
    ],
    [
        (-4, true),
        (0, true),
        (3, false),
        (-1, false),
        (-2, true),
        (5, false),
        (-5, false),
        (-1, false),
    ],
    [
        (0, true),
        (-5, false),
        (-4, true),
        (-3, true),
        (-2, false),
        (-1, true),
        (3, false),
        (0, true),
    ],
];

#[derive(Debug, Clone, PartialEq)]
pub struct AudioBuffer {
    pub sample_rate: u32,
    pub samples: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AudioLevels {
    pub peak: f32,
    pub rms: f32,
    pub duration_seconds: f32,
}

impl AudioBuffer {
    pub fn duration_seconds(&self) -> f32 {
        self.samples.len() as f32 / self.sample_rate as f32
    }

    pub fn peak(&self) -> f32 {
        self.samples
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
    }

    pub fn rms(&self) -> f32 {
        if self.samples.is_empty() {
            return 0.0;
        }
        let sum: f32 = self.samples.iter().map(|sample| sample * sample).sum();
        (sum / self.samples.len() as f32).sqrt()
    }

    pub fn levels(&self) -> AudioLevels {
        AudioLevels {
            peak: self.peak(),
            rms: self.rms(),
            duration_seconds: self.duration_seconds(),
        }
    }

    pub fn to_wav_bytes(&self) -> Vec<u8> {
        let data_len = self.samples.len() * 2;
        let mut bytes = Vec::with_capacity(44 + data_len);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&self.sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(self.sample_rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(data_len as u32).to_le_bytes());
        for sample in &self.samples {
            let pcm = (sample.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
            bytes.extend_from_slice(&pcm.to_le_bytes());
        }
        bytes
    }

    pub fn write_wav(&self, path: &Path) -> std::io::Result<()> {
        fs::write(path, self.to_wav_bytes())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SoundEffect {
    Footstep,
    Aim,
    InspectOpen,
    InspectClose,
    Button,
    EvidenceMark,
    Reveal,
    Alarm,
    FireOut,
    Smoke,
    Achievement,
    FireCrackle,
}

impl SoundEffect {
    pub const ALL: [SoundEffect; 12] = [
        SoundEffect::Footstep,
        SoundEffect::Aim,
        SoundEffect::InspectOpen,
        SoundEffect::InspectClose,
        SoundEffect::Button,
        SoundEffect::EvidenceMark,
        SoundEffect::Reveal,
        SoundEffect::Alarm,
        SoundEffect::FireOut,
        SoundEffect::Smoke,
        SoundEffect::Achievement,
        SoundEffect::FireCrackle,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Footstep => "footstep",
            Self::Aim => "aim",
            Self::InspectOpen => "inspect_open",
            Self::InspectClose => "inspect_close",
            Self::Button => "button",
            Self::EvidenceMark => "evidence_mark",
            Self::Reveal => "reveal",
            Self::Alarm => "alarm",
            Self::FireOut => "fire_out",
            Self::Smoke => "smoke",
            Self::Achievement => "achievement",
            Self::FireCrackle => "fire_crackle",
        }
    }

    pub fn file_name(self) -> String {
        format!("{}.wav", self.name())
    }

    fn base_duration(self) -> f32 {
        match self {
            Self::Footstep => 0.09,
            Self::Aim => 0.12,
            Self::InspectOpen => 0.18,
            Self::InspectClose => 0.15,
            Self::Button => 0.055,
            Self::EvidenceMark => 0.14,
            Self::Reveal => 0.62,
            Self::Alarm => 0.48,
            Self::FireOut => 0.42,
            Self::Smoke => 0.46,
            Self::Achievement => 0.58,
            Self::FireCrackle => 0.6,
        }
    }

    fn peak_target(self) -> f32 {
        match self {
            Self::Footstep => 0.085,
            Self::Aim => 0.06,
            Self::InspectOpen => 0.14,
            Self::InspectClose => 0.12,
            Self::Button => 0.07,
            Self::EvidenceMark => 0.16,
            Self::Reveal => 0.38,
            Self::Alarm => 0.34,
            Self::FireOut => 0.24,
            Self::Smoke => 0.2,
            Self::Achievement => 0.32,
            Self::FireCrackle => 0.14,
        }
    }
}

fn midi_hz(note: f32) -> f32 {
    440.0 * 2.0_f32.powf((note - 69.0) / 12.0)
}

fn fade_edge(samples: &mut [f32], sample_rate: u32, lead_secs: f32, tail_secs: f32) {
    let lead = (lead_secs * sample_rate as f32).round() as usize;
    let tail = (tail_secs * sample_rate as f32).round() as usize;
    let len = samples.len();
    for (index, sample) in samples.iter_mut().take(lead.min(len)).enumerate() {
        *sample *= index as f32 / lead.max(1) as f32;
    }
    for (offset, sample) in samples.iter_mut().rev().take(tail.min(len)).enumerate() {
        *sample *= offset as f32 / tail.max(1) as f32;
    }
}

fn normalize_peak(samples: &mut [f32], target: f32) {
    let peak = samples
        .iter()
        .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
    let scale = target / peak.max(f32::EPSILON);
    for sample in samples {
        *sample *= scale;
    }
}

#[allow(clippy::too_many_arguments)]
fn add_tone_at(
    samples: &mut [f32],
    sample_rate: u32,
    start_secs: f32,
    duration_secs: f32,
    frequency: f32,
    amplitude: f32,
    decay: f32,
    harmonics: f32,
) {
    let start = (start_secs * sample_rate as f32).round() as usize;
    let end = (start + (duration_secs * sample_rate as f32).round() as usize).min(samples.len());
    let attack = 0.008_f32.min(duration_secs * 0.25);
    let release = 0.025_f32.min(duration_secs * 0.25);
    for (offset, sample) in samples.iter_mut().enumerate().take(end).skip(start) {
        let t = (offset - start) as f32 / sample_rate as f32;
        let env = (t / attack.max(0.0001)).min(1.0)
            * ((duration_secs - t) / release.max(0.0001)).clamp(0.0, 1.0)
            * (-t * decay).exp();
        let phase = TAU * frequency * t;
        let wave = phase.sin() + harmonics * (phase * 2.0).sin();
        *sample += amplitude * env * wave;
    }
}

#[allow(clippy::too_many_arguments)]
fn add_noise_at(
    samples: &mut [f32],
    sample_rate: u32,
    start_secs: f32,
    duration_secs: f32,
    amplitude: f32,
    decay: f32,
    seed: u32,
    brightness: f32,
) {
    let start = (start_secs * sample_rate as f32).round() as usize;
    let end = (start + (duration_secs * sample_rate as f32).round() as usize).min(samples.len());
    let mut state = seed ^ 0x9e37_79b9;
    let mut lowpass = 0.0_f32;
    for (offset, sample) in samples.iter_mut().enumerate().take(end).skip(start) {
        let t = (offset - start) as f32 / sample_rate as f32;
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = ((state >> 8) as f32 / 16_777_215.0) * 2.0 - 1.0;
        lowpass += (noise - lowpass) * brightness;
        let env = (-t * decay).exp() * ((duration_secs - t) / 0.015).clamp(0.0, 1.0);
        *sample += amplitude * env * lowpass;
    }
}

fn add_kick(samples: &mut [f32], sample_rate: u32, start_secs: f32, amplitude: f32) {
    let start = (start_secs * sample_rate as f32).round() as usize;
    let duration = 0.18_f32;
    let end = (start + (duration * sample_rate as f32).round() as usize).min(samples.len());
    for (offset, sample) in samples.iter_mut().enumerate().take(end).skip(start) {
        let t = (offset - start) as f32 / sample_rate as f32;
        let freq = 72.0 * (-t * 9.0).exp() + 42.0;
        let env = (-t * 16.0).exp() * (t / 0.005).min(1.0);
        *sample += amplitude * env * (TAU * freq * t).sin();
    }
}

fn add_voice_chord(
    samples: &mut [f32],
    sample_rate: u32,
    start_secs: f32,
    root: i8,
    minor: bool,
    amplitude: f32,
    vibes: bool,
) {
    let intervals: [i8; 4] = if minor { [0, 3, 7, 11] } else { [0, 4, 7, 11] };
    for interval in intervals {
        let frequency = midi_hz(57.0 + root as f32 + interval as f32);
        if vibes {
            add_tone_at(
                samples,
                sample_rate,
                start_secs,
                1.55,
                frequency,
                amplitude,
                2.6,
                0.32,
            );
        } else {
            add_tone_at(
                samples,
                sample_rate,
                start_secs,
                1.35,
                frequency,
                amplitude,
                1.5,
                0.18,
            );
        }
    }
}

fn add_tremolo_guitar(
    samples: &mut [f32],
    sample_rate: u32,
    start_secs: f32,
    note: f32,
    amplitude: f32,
) {
    let start = (start_secs * sample_rate as f32).round() as usize;
    let duration = 0.72_f32;
    let end = (start + (duration * sample_rate as f32).round() as usize).min(samples.len());
    let frequency = midi_hz(note);
    for (offset, sample) in samples.iter_mut().enumerate().take(end).skip(start) {
        let t = (offset - start) as f32 / sample_rate as f32;
        let env = (t / 0.02).min(1.0) * ((duration - t) / 0.06).clamp(0.0, 1.0) * (-t * 1.8).exp();
        let tremolo = 0.75 + 0.25 * (TAU * 6.2 * t).sin();
        let phase = TAU * frequency * t;
        *sample += amplitude * env * tremolo * (phase.sin() + 0.22 * (phase * 2.0).sin());
    }
}

pub fn synthesize_music() -> AudioBuffer {
    synthesize_music_at(SAMPLE_RATE)
}

pub fn synthesize_music_at(sample_rate: u32) -> AudioBuffer {
    let beat = 60.0 / MUSIC_BPM;
    let bar = beat * 4.0;
    let section_secs = bar * BARS_PER_SECTION as f32;
    assert!(
        (section_secs * MUSIC_SECTIONS as f32 - MUSIC_DURATION_SECS).abs() < 0.01,
        "music section layout must fill the loop duration"
    );
    let total_samples = (MUSIC_DURATION_SECS * sample_rate as f32).round() as usize;
    let mut samples = vec![0.0_f32; total_samples];
    for (section_index, pattern_index) in SECTION_ARRANGEMENT.iter().enumerate() {
        let section_start = section_index as f32 * section_secs;
        let pattern = CHORD_PATTERNS[*pattern_index];
        for bar_index in 0..BARS_PER_SECTION {
            let bar_start = section_start + bar_index as f32 * bar;
            let (root, minor) = pattern[bar_index];
            let (next_root, _) = pattern[(bar_index + 1) % BARS_PER_SECTION];
            let bass_root = 33.0 + root as f32;
            let third = if minor { 3.0 } else { 4.0 };
            let walking = [
                bass_root,
                bass_root + third,
                bass_root + 7.0,
                bass_root + (next_root - root) as f32 + 7.0,
            ];
            for (step, note) in walking.into_iter().enumerate() {
                add_tone_at(
                    &mut samples,
                    sample_rate,
                    bar_start + step as f32 * beat,
                    beat * 0.92,
                    midi_hz(note),
                    0.2,
                    2.2,
                    0.25,
                );
            }
            let vibes = (section_index + bar_index) % 2 == 0;
            add_voice_chord(
                &mut samples,
                sample_rate,
                bar_start,
                root,
                minor,
                0.038,
                vibes,
            );
            add_voice_chord(
                &mut samples,
                sample_rate,
                bar_start + beat * 2.5,
                root,
                minor,
                0.028,
                vibes,
            );
            add_kick(&mut samples, sample_rate, bar_start, 0.075);
            add_kick(&mut samples, sample_rate, bar_start + beat * 2.0, 0.05);
            for beat_index in 0..4 {
                let start = bar_start + beat_index as f32 * beat;
                if beat_index == 1 || beat_index == 3 {
                    add_noise_at(
                        &mut samples,
                        sample_rate,
                        start,
                        beat * 0.32,
                        0.042,
                        24.0,
                        (section_index * 97 + bar_index * 13 + beat_index) as u32,
                        0.28,
                    );
                }
                add_noise_at(
                    &mut samples,
                    sample_rate,
                    start + beat * 0.66,
                    beat * 0.22,
                    0.022,
                    32.0,
                    (section_index * 53 + bar_index * 7 + beat_index) as u32,
                    0.4,
                );
            }
            if section_index % 3 == 0 && bar_index >= 5 {
                let note = 69.0 + root as f32 + if minor { 7.0 } else { 4.0 };
                add_tremolo_guitar(
                    &mut samples,
                    sample_rate,
                    bar_start + beat * 2.0,
                    note,
                    0.055,
                );
                add_tremolo_guitar(
                    &mut samples,
                    sample_rate,
                    bar_start + beat * 3.0,
                    note + 3.0,
                    0.045,
                );
            } else if section_index % 3 == 1 && bar_index >= 6 {
                let note = 57.0 + root as f32 + 7.0;
                add_tone_at(
                    &mut samples,
                    sample_rate,
                    bar_start + beat * 1.0,
                    beat * 0.6,
                    midi_hz(note),
                    0.07,
                    5.0,
                    0.35,
                );
                add_tone_at(
                    &mut samples,
                    sample_rate,
                    bar_start + beat * 2.5,
                    beat * 0.55,
                    midi_hz(note - 1.0),
                    0.06,
                    6.0,
                    0.35,
                );
            }
        }
    }
    let delay = (sample_rate as f32 * 0.1875).round() as usize;
    if delay > 0 && delay < samples.len() {
        let mut line = vec![0.0_f32; delay];
        let mut cursor = 0;
        for sample in &mut samples {
            let echo = line[cursor];
            *sample += echo * 0.16;
            line[cursor] = *sample;
            cursor = (cursor + 1) % delay;
        }
    }
    normalize_peak(&mut samples, MUSIC_PEAK_TARGET);
    fade_edge(&mut samples, sample_rate, 0.03, 0.12);
    AudioBuffer {
        sample_rate,
        samples,
    }
}

pub fn synthesize_effect(effect: SoundEffect, pitch_scale: f32) -> AudioBuffer {
    synthesize_effect_at(effect, pitch_scale, SAMPLE_RATE)
}

pub fn synthesize_effect_at(
    effect: SoundEffect,
    pitch_scale: f32,
    sample_rate: u32,
) -> AudioBuffer {
    let pitch = if pitch_scale.is_finite() {
        pitch_scale.clamp(0.5, 2.0)
    } else {
        1.0
    };
    let duration = effect.base_duration() / pitch;
    let len = ((duration * sample_rate as f32).round() as usize).max(8);
    let mut samples = vec![0.0_f32; len];
    match effect {
        SoundEffect::Footstep => {
            add_noise_at(
                &mut samples,
                sample_rate,
                0.0,
                duration,
                0.6,
                38.0,
                11,
                0.12,
            );
            add_tone_at(
                &mut samples,
                sample_rate,
                0.0,
                duration * 0.8,
                95.0 * pitch,
                0.5,
                26.0,
                0.1,
            );
        }
        SoundEffect::Aim => {
            add_tone_at(
                &mut samples,
                sample_rate,
                0.0,
                duration,
                660.0 * pitch,
                0.7,
                12.0,
                0.12,
            );
            add_tone_at(
                &mut samples,
                sample_rate,
                0.03,
                duration * 0.7,
                440.0 * pitch,
                0.35,
                16.0,
                0.05,
            );
        }
        SoundEffect::InspectOpen => {
            add_tone_at(
                &mut samples,
                sample_rate,
                0.0,
                duration * 0.55,
                520.0 * pitch,
                0.6,
                8.0,
                0.2,
            );
            add_tone_at(
                &mut samples,
                sample_rate,
                0.07,
                duration * 0.6,
                780.0 * pitch,
                0.5,
                7.0,
                0.18,
            );
        }
        SoundEffect::InspectClose => {
            add_tone_at(
                &mut samples,
                sample_rate,
                0.0,
                duration * 0.6,
                620.0 * pitch,
                0.6,
                9.0,
                0.18,
            );
            add_tone_at(
                &mut samples,
                sample_rate,
                0.05,
                duration * 0.6,
                370.0 * pitch,
                0.45,
                10.0,
                0.12,
            );
        }
        SoundEffect::Button => {
            add_noise_at(&mut samples, sample_rate, 0.0, duration, 0.5, 70.0, 23, 0.5);
            add_tone_at(
                &mut samples,
                sample_rate,
                0.0,
                duration,
                1250.0 * pitch,
                0.4,
                45.0,
                0.15,
            );
        }
        SoundEffect::EvidenceMark => {
            add_tone_at(
                &mut samples,
                sample_rate,
                0.0,
                duration,
                880.0 * pitch,
                0.55,
                18.0,
                0.28,
            );
            add_tone_at(
                &mut samples,
                sample_rate,
                0.025,
                duration * 0.8,
                1320.0 * pitch,
                0.35,
                22.0,
                0.2,
            );
        }
        SoundEffect::Reveal => {
            add_voice_chord(&mut samples, sample_rate, 0.0, 0, true, 0.22, true);
            add_tone_at(
                &mut samples,
                sample_rate,
                0.05,
                duration * 0.75,
                880.0 * pitch,
                0.28,
                4.5,
                0.22,
            );
            add_noise_at(
                &mut samples,
                sample_rate,
                0.0,
                duration * 0.4,
                0.06,
                12.0,
                41,
                0.2,
            );
        }
        SoundEffect::Alarm => {
            add_tone_at(
                &mut samples,
                sample_rate,
                0.0,
                duration * 0.32,
                440.0 * pitch,
                0.55,
                5.0,
                0.3,
            );
            add_tone_at(
                &mut samples,
                sample_rate,
                0.14,
                duration * 0.34,
                392.0 * pitch,
                0.5,
                5.0,
                0.3,
            );
            add_tone_at(
                &mut samples,
                sample_rate,
                0.29,
                duration * 0.34,
                330.0 * pitch,
                0.45,
                4.0,
                0.28,
            );
        }
        SoundEffect::FireOut => {
            add_noise_at(
                &mut samples,
                sample_rate,
                0.0,
                duration,
                0.75,
                6.5,
                57,
                0.32,
            );
            add_tone_at(
                &mut samples,
                sample_rate,
                0.0,
                duration * 0.5,
                180.0 * pitch,
                0.25,
                12.0,
                0.1,
            );
        }
        SoundEffect::Smoke => {
            add_noise_at(
                &mut samples,
                sample_rate,
                0.0,
                duration,
                0.55,
                4.2,
                71,
                0.11,
            );
            add_tone_at(
                &mut samples,
                sample_rate,
                0.0,
                duration * 0.85,
                120.0 * pitch,
                0.25,
                5.0,
                0.05,
            );
        }
        SoundEffect::Achievement => {
            let notes = [74.0, 77.0, 81.0, 85.0];
            for (index, note) in notes.into_iter().enumerate() {
                add_tone_at(
                    &mut samples,
                    sample_rate,
                    index as f32 * 0.075,
                    0.4,
                    midi_hz(note) * pitch,
                    0.32,
                    7.5,
                    0.28,
                );
            }
        }
        SoundEffect::FireCrackle => {
            add_noise_at(&mut samples, sample_rate, 0.02, 0.07, 0.5, 55.0, 83, 0.55);
            add_noise_at(&mut samples, sample_rate, 0.2, 0.05, 0.36, 70.0, 89, 0.5);
            add_noise_at(&mut samples, sample_rate, 0.38, 0.09, 0.42, 48.0, 97, 0.45);
        }
    }
    normalize_peak(&mut samples, effect.peak_target());
    fade_edge(&mut samples, sample_rate, 0.002, 0.008);
    AudioBuffer {
        sample_rate,
        samples,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    pub music_volume: f32,
    pub effects_volume: f32,
    pub muted: bool,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            music_volume: 0.55,
            effects_volume: 0.7,
            muted: false,
        }
    }
}

impl AudioSettings {
    pub fn clamp(&mut self) {
        if !self.music_volume.is_finite() {
            self.music_volume = 0.0;
        }
        if !self.effects_volume.is_finite() {
            self.effects_volume = 0.0;
        }
        self.music_volume = self.music_volume.clamp(0.0, 1.0);
        self.effects_volume = self.effects_volume.clamp(0.0, 1.0);
    }

    pub fn effective_music_volume(&self, ducked: bool) -> f32 {
        if self.muted {
            0.0
        } else if ducked {
            self.music_volume * 0.35
        } else {
            self.music_volume
        }
    }

    pub fn effective_effects_volume(&self) -> f32 {
        if self.muted { 0.0 } else { self.effects_volume }
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
    }

    pub fn adjust_music(&mut self, delta: f32) {
        self.music_volume += delta;
        self.clamp();
    }

    pub fn adjust_effects(&mut self, delta: f32) {
        self.effects_volume += delta;
        self.clamp();
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => {
                let mut settings: Self =
                    serde_json::from_str(&text).map_err(|error| error.to_string())?;
                settings.clamp();
                Ok(settings)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let mut clamped = self.clone();
        clamped.clamp();
        let text = serde_json::to_string_pretty(&clamped)
            .expect("audio settings with clamped finite values serialize");
        let mut temp = path.as_os_str().to_os_string();
        temp.push(".tmp");
        let temp_path = PathBuf::from(temp);
        fs::write(&temp_path, format!("{text}\n")).map_err(|error| error.to_string())?;
        if let Err(error) = fs::rename(&temp_path, path) {
            let _ = fs::remove_file(&temp_path);
            return Err(error.to_string());
        }
        Ok(())
    }
}

pub fn audio_settings_path(judgments: &Path) -> PathBuf {
    let mut value = judgments.as_os_str().to_owned();
    value.push(".audio.json");
    PathBuf::from(value)
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioExport {
    pub name: String,
    pub path: PathBuf,
    pub levels: AudioLevels,
}

pub fn export_audio(dir: &Path) -> std::io::Result<Vec<AudioExport>> {
    fs::create_dir_all(dir)?;
    let mut exports = Vec::new();
    let music = synthesize_music();
    let music_path = dir.join("music_spy_lounge.wav");
    music.write_wav(&music_path)?;
    exports.push(AudioExport {
        name: "music_spy_lounge".to_string(),
        path: music_path,
        levels: music.levels(),
    });
    for effect in SoundEffect::ALL {
        let buffer = synthesize_effect(effect, 1.0);
        let path = dir.join(effect.file_name());
        buffer.write_wav(&path)?;
        exports.push(AudioExport {
            name: effect.name().to_string(),
            path,
            levels: buffer.levels(),
        });
    }
    Ok(exports)
}
