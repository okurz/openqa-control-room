use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub use ocr_core::{CommentIds, comments_sidecar_path};

pub fn job_url(host: &str, job_id: u64) -> String {
    format!("{}/tests/{job_id}", host.trim_end_matches('/'))
}

pub fn pseudonym_from_bytes(bytes: &[u8]) -> String {
    const ADJECTIVES: [&str; 16] = [
        "amber", "brisk", "calm", "daring", "eager", "fuzzy", "gentle", "humble", "jolly", "keen",
        "lucky", "mellow", "nimble", "quiet", "steady", "witty",
    ];
    const NOUNS: [&str; 16] = [
        "badger", "comet", "dingo", "ember", "falcon", "gecko", "heron", "ibex", "jackal", "koala",
        "lemur", "marten", "osprey", "panda", "quokka", "raven",
    ];
    let first = bytes.first().copied().unwrap_or(0) as usize;
    let second = bytes.get(1).copied().unwrap_or(1) as usize;
    let suffix = ((bytes.get(2).copied().unwrap_or(0) as u32) << 8)
        | bytes.get(3).copied().unwrap_or(0) as u32;
    format!(
        "{}-{}-{suffix:04x}",
        ADJECTIVES[first % ADJECTIVES.len()],
        NOUNS[second % NOUNS.len()]
    )
}

pub fn default_player_file() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join(".config/ocr-game/player")
}

pub fn resolve_player(explicit: Option<&str>, file: &Path) -> String {
    if let Some(name) = explicit {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Ok(existing) = fs::read_to_string(file) {
        let trimmed = existing.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let mut seed = [0u8; 4];
    let filled = fs::File::open("/dev/urandom")
        .and_then(|mut handle| io::Read::read_exact(&mut handle, &mut seed))
        .is_ok();
    if !filled {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let mixed = nanos as u64 ^ ((std::process::id() as u64) << 17);
        seed = mixed.to_le_bytes()[..4]
            .try_into()
            .unwrap_or([7, 11, 13, 17]);
    }
    let name = pseudonym_from_bytes(&seed);
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(file, format!("{name}\n"));
    name
}
