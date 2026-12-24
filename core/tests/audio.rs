use std::fs;

use ocr_core::audio::{
    AudioBuffer, AudioSettings, MUSIC_DURATION_SECS, SAMPLE_RATE, SoundEffect, audio_settings_path,
    export_audio, synthesize_effect, synthesize_music,
};

fn section_rms(samples: &[f32], sections: usize) -> Vec<f32> {
    let len = samples.len() / sections;
    samples
        .chunks(len.max(1))
        .map(|chunk| {
            let sum: f32 = chunk.iter().map(|sample| sample * sample).sum();
            (sum / chunk.len().max(1) as f32).sqrt()
        })
        .collect()
}

#[test]
fn music_loop_is_long_sparse_and_click_free() {
    let music = synthesize_music();
    assert_eq!(music.sample_rate, SAMPLE_RATE);
    let duration = music.duration_seconds();
    assert!(duration >= 300.0);
    assert!((duration - MUSIC_DURATION_SECS).abs() < 0.01);
    let peak = music.peak();
    let rms = music.rms();
    assert!(peak > 0.30 && peak <= 0.43);
    assert!(rms > 0.01 && rms < 0.25);
    assert!(music.samples[0].abs() < 0.001);
    assert!(music.samples[music.samples.len() - 1].abs() < 0.001);
    let sections = section_rms(&music.samples, 18);
    let min = sections.iter().copied().fold(f32::INFINITY, f32::min);
    let max = sections.iter().copied().fold(0.0_f32, f32::max);
    assert!(max - min > 0.0005);
    let tiny_rate = ocr_core::audio::synthesize_music_at(1);
    assert_eq!(tiny_rate.samples.len(), MUSIC_DURATION_SECS as usize);
}

#[test]
fn every_effect_is_short_quiet_and_pitch_clamped() {
    for effect in SoundEffect::ALL {
        let buffer = synthesize_effect(effect, 1.0);
        let duration = buffer.duration_seconds();
        assert!(duration > 0.03 && duration < 0.75, "{}", effect.name());
        let peak = buffer.peak();
        let rms = buffer.rms();
        assert!(peak > 0.02 && peak <= 0.4, "{} peak {peak}", effect.name());
        assert!(rms > 0.001 && rms < peak, "{} rms {rms}", effect.name());
        assert!(buffer.samples[0].abs() < 0.002);
        assert!(buffer.samples[buffer.samples.len() - 1].abs() < 0.002);
        assert!(effect.file_name().ends_with(".wav"));

        let low = synthesize_effect(effect, 0.5);
        let high = synthesize_effect(effect, 2.0);
        assert!(low.duration_seconds() > high.duration_seconds());
        assert_ne!(low.samples, high.samples);
        let clamped = synthesize_effect(effect, -3.0);
        assert_eq!(clamped.samples.len(), low.samples.len());
        let normalized = synthesize_effect(effect, f32::NAN);
        assert_eq!(normalized.samples.len(), buffer.samples.len());
    }
}

#[test]
fn buffers_write_valid_wav_headers_and_levels() {
    let empty = AudioBuffer {
        sample_rate: 8000,
        samples: Vec::new(),
    };
    assert_eq!(empty.duration_seconds(), 0.0);
    assert_eq!(empty.rms(), 0.0);
    assert_eq!(empty.peak(), 0.0);
    let buffer = AudioBuffer {
        sample_rate: 8000,
        samples: vec![0.0, 0.5, -1.5],
    };
    let levels = buffer.levels();
    assert_eq!(levels.peak, 1.5);
    assert!(levels.rms > 0.5);
    assert_eq!(levels.duration_seconds, 3.0 / 8000.0);
    let bytes = buffer.to_wav_bytes();
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    assert_eq!(bytes.len(), 44 + 6);
    assert_eq!(&bytes[36..40], b"data");
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("clip.wav");
    buffer.write_wav(&path).expect("write wav");
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[test]
fn audio_settings_persist_clamp_and_toggle() {
    let dir = tempfile::tempdir().expect("tempdir");
    let id = 5.0_f32;
    let default = AudioSettings::default();
    assert_eq!(default.music_volume, 0.55);
    assert_eq!(default.effects_volume, 0.7);
    assert!(!default.muted);
    assert_eq!(default.effective_music_volume(false), 0.55);
    assert!((default.effective_music_volume(true) - 0.1925).abs() < 0.001);
    assert_eq!(default.effective_effects_volume(), 0.7);

    let mut settings = default.clone();
    settings.toggle_mute();
    assert!(settings.muted);
    assert_eq!(settings.effective_music_volume(false), 0.0);
    assert_eq!(settings.effective_effects_volume(), 0.0);
    settings.toggle_mute();
    settings.adjust_music(2.0);
    settings.adjust_effects(-2.0);
    assert_eq!(settings.music_volume, 1.0);
    assert_eq!(settings.effects_volume, 0.0);
    let mut nan_settings = AudioSettings {
        music_volume: f32::NAN,
        effects_volume: f32::INFINITY,
        muted: false,
    };
    nan_settings.clamp();
    assert_eq!(nan_settings.music_volume, 0.0);
    assert_eq!(nan_settings.effects_volume, 0.0);
    let mut wide = AudioSettings {
        music_volume: -5.0,
        effects_volume: 9.0,
        muted: false,
    };
    wide.clamp();
    assert_eq!(wide.music_volume, 0.0);
    assert_eq!(wide.effects_volume, 1.0);
    let _ = id;

    let path = audio_settings_path(&dir.path().join("judgments.jsonl"));
    assert!(
        path.to_string_lossy()
            .ends_with("judgments.jsonl.audio.json")
    );
    assert_eq!(AudioSettings::load(&path).unwrap(), default);
    settings.save(&path).expect("save");
    assert_eq!(AudioSettings::load(&path).unwrap().music_volume, 1.0);
    assert!(!path.with_extension("json.tmp").exists());

    let corrupt = dir.path().join("corrupt.json");
    fs::write(&corrupt, "{broken").unwrap();
    assert!(AudioSettings::load(&corrupt).is_err());
    assert!(AudioSettings::load(dir.path()).is_err());
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, "x").unwrap();
    assert!(settings.save(&blocker.join("child.json")).is_err());

    let destination_dir = dir.path().join("destination");
    fs::create_dir_all(destination_dir.join("inside")).unwrap();
    assert!(settings.save(&destination_dir).is_err());
    assert!(!dir.path().join("destination.tmp").exists());
    assert!(settings.save(std::path::Path::new("/")).is_err());
}

#[test]
fn export_audio_writes_music_and_every_effect() {
    let dir = tempfile::tempdir().expect("tempdir");
    let exports = export_audio(&dir.path().join("out")).expect("export");
    assert_eq!(exports.len(), 1 + SoundEffect::ALL.len());
    assert_eq!(exports[0].name, "music_spy_lounge");
    assert!(exports[0].levels.peak <= 0.43);
    assert!(exports[0].levels.duration_seconds >= 300.0);
    for (entry, effect) in exports[1..].iter().zip(SoundEffect::ALL) {
        assert_eq!(entry.name, effect.name());
        assert!(entry.path.is_file());
        assert_eq!(fs::read(&entry.path).unwrap()[..4], *b"RIFF");
        assert!(entry.levels.peak > 0.02);
    }

    let blocked = dir.path().join("blocked");
    fs::write(&blocked, "x").unwrap();
    assert!(export_audio(&blocked).is_err());
    let music_blocked = dir.path().join("music-blocked");
    fs::create_dir_all(music_blocked.join("music_spy_lounge.wav")).unwrap();
    assert!(export_audio(&music_blocked).is_err());
    let effect_blocked = dir.path().join("effect-blocked");
    fs::create_dir_all(effect_blocked.join("footstep.wav")).unwrap();
    assert!(export_audio(&effect_blocked).is_err());
}
