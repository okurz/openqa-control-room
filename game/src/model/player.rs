use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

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

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommentIds {
    #[serde(default)]
    entries: BTreeMap<String, u64>,
}

impl CommentIds {
    fn key(host: &str, player: &str, job_id: u64) -> String {
        format!("{}|{}|{}", host.trim_end_matches('/'), player, job_id)
    }

    pub fn get(&self, host: &str, player: &str, job_id: u64) -> Option<u64> {
        self.entries.get(&Self::key(host, player, job_id)).copied()
    }

    pub fn set(&mut self, host: &str, player: &str, job_id: u64, comment_id: u64) {
        self.entries
            .insert(Self::key(host, player, job_id), comment_id);
    }

    pub fn jobs_for(&self, host: &str, player: &str) -> std::collections::BTreeSet<u64> {
        let prefix = format!("{}|{}|", host.trim_end_matches('/'), player);
        self.entries
            .keys()
            .filter_map(|key| key.strip_prefix(&prefix)?.parse::<u64>().ok())
            .collect()
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|error| format!("invalid comment id sidecar: {error}")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        let mut temp_os = path.as_os_str().to_os_string();
        temp_os.push(".tmp");
        let temp_path = PathBuf::from(temp_os);
        fs::write(&temp_path, format!("{text}\n"))?;
        if let Err(error) = fs::rename(&temp_path, path) {
            let _ = fs::remove_file(&temp_path);
            return Err(error);
        }
        Ok(())
    }
}

pub fn comments_sidecar_path(judgments: &Path) -> PathBuf {
    let mut value = judgments.as_os_str().to_owned();
    value.push(".comments.json");
    PathBuf::from(value)
}
