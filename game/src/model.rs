use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use ocr_core::{
    Cause, CauseRating, EvidenceMark, GateRating, Judgment, LlmComment, MissingReason, NeedleArea,
    ProductDefect, ReasonRating, Severity, Snapshot,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachineOutcome {
    Fire,
    Alarm,
    Smoke,
    Safe,
}

impl MachineOutcome {
    pub fn from_product_defect(defect: ProductDefect) -> Self {
        match defect {
            ProductDefect::Yes => Self::Alarm,
            ProductDefect::No => Self::Safe,
            ProductDefect::Unproven => Self::Smoke,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fire => "UNJUDGED — FIRE",
            Self::Alarm => "PRODUCT DEFECT — ALARM",
            Self::Smoke => "UNPROVEN — SMOKE (NOT SAFE)",
            Self::Safe => "NO PRODUCT DEFECT — CLEAR",
        }
    }

    pub fn is_safe(self) -> bool {
        self == Self::Safe
    }
}

pub fn outcome_from_judgment(judgment: &Judgment) -> MachineOutcome {
    MachineOutcome::from_product_defect(judgment.product_defect())
}

pub fn existing_job_defects(judgments: &[Judgment], player: &str) -> BTreeMap<u64, ProductDefect> {
    let mut latest = BTreeMap::new();
    for judgment in judgments {
        if judgment.player == player {
            latest.insert(judgment.job_id, judgment.product_defect());
        }
    }
    latest
}

pub fn score_for_player(judgments: &[Judgment], player: &str) -> u32 {
    let mut latest: BTreeMap<u64, u32> = BTreeMap::new();
    for judgment in judgments {
        if judgment.player == player {
            latest.insert(judgment.job_id, judgment.score());
        }
    }
    latest.values().sum()
}

pub fn machine_label(test_name: &str, job_id: u64, outcome: MachineOutcome) -> String {
    let _ = outcome;
    let short_name = if test_name.chars().count() > 16 {
        let mut shortened: String = test_name.chars().take(15).collect();
        shortened.push('~');
        shortened
    } else {
        test_name.to_string()
    };
    format!("{short_name} #{job_id}")
}

pub fn layout_positions(
    count: usize,
    columns: usize,
    spacing_x: f32,
    spacing_z: f32,
) -> Vec<[f32; 3]> {
    if count == 0 || columns == 0 {
        return Vec::new();
    }
    let rows = count.div_ceil(columns);
    let mut positions = Vec::with_capacity(count);
    for index in 0..count {
        let row = index / columns;
        let column = index % columns;
        let items_in_row = if row + 1 == rows {
            count - row * columns
        } else {
            columns
        };
        let x = (column as f32 - (items_in_row as f32 - 1.0) / 2.0) * spacing_x;
        let z = (row as f32 - (rows as f32 - 1.0) / 2.0) * spacing_z;
        positions.push([x, 0.0, z]);
    }
    positions
}

pub fn pick_machine(
    origin: [f32; 3],
    forward: [f32; 3],
    positions: &[[f32; 3]],
    max_distance: f32,
) -> Option<usize> {
    let length =
        (forward[0] * forward[0] + forward[1] * forward[1] + forward[2] * forward[2]).sqrt();
    if length <= f32::EPSILON {
        return None;
    }
    let dir = [
        forward[0] / length,
        forward[1] / length,
        forward[2] / length,
    ];
    let half = [1.05, 1.6, 0.95];
    let center_y = 1.55;
    let mut best: Option<(usize, f32)> = None;
    for (index, position) in positions.iter().enumerate() {
        let center = [position[0], center_y, position[2]];
        let min = [
            center[0] - half[0],
            center[1] - half[1],
            center[2] - half[2],
        ];
        let max = [
            center[0] + half[0],
            center[1] + half[1],
            center[2] + half[2],
        ];
        if let Some(distance) = ray_box(origin, dir, min, max)
            && distance <= max_distance
            && best.is_none_or(|(_, best_d)| distance < best_d)
        {
            best = Some((index, distance));
        }
    }
    best.map(|(index, _)| index)
}

fn ray_box(origin: [f32; 3], dir: [f32; 3], min: [f32; 3], max: [f32; 3]) -> Option<f32> {
    let mut near = f32::NEG_INFINITY;
    let mut far = f32::INFINITY;
    for axis in 0..3 {
        if dir[axis].abs() < 1e-6 {
            if origin[axis] < min[axis] || origin[axis] > max[axis] {
                return None;
            }
            continue;
        }
        let mut t1 = (min[axis] - origin[axis]) / dir[axis];
        let mut t2 = (max[axis] - origin[axis]) / dir[axis];
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        near = near.max(t1);
        far = far.min(t2);
        if near > far {
            return None;
        }
    }
    if far < 0.0 {
        return None;
    }
    Some(if near >= 0.0 { near } else { far })
}

pub fn should_show_label(distance: f32, aimed: bool) -> bool {
    aimed || distance <= 8.5
}

pub fn blocked_by_machine(position: [f32; 2], machines: &[[f32; 3]], radius: f32) -> bool {
    machines.iter().any(|machine| {
        let dx = (position[0] - machine[0]).abs();
        let dz = (position[1] - machine[2]).abs();
        dx < 1.05 + radius && dz < 0.95 + radius
    })
}

pub fn wall_text(text: &str, max_chars: usize) -> Vec<String> {
    wrap_text(text, max_chars)
}

pub fn ui_label_box(
    anchor: (f32, f32),
    text: &str,
    char_width: f32,
    line_height: f32,
) -> (f32, f32, f32, f32) {
    let lines: Vec<&str> = text.split('\n').collect();
    let max_chars = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0);
    let width = (max_chars as f32 * char_width + 14.0).max(40.0);
    let height = (lines.len().max(1) as f32 * line_height + 10.0).max(24.0);
    (anchor.0 - width / 2.0, anchor.1 - height, width, height)
}

pub fn wrap_text(text: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(1);
    let mut lines = Vec::new();
    for source in text.split('\n') {
        if source.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut current_len = 0usize;
        for ch in source.chars() {
            if ch == '\r' {
                continue;
            }
            if current_len == limit {
                if ch == ' ' {
                    lines.push(current.trim_end().to_string());
                    current.clear();
                    current_len = 0;
                    continue;
                }
                if let Some(split) = current.rfind(' ') {
                    let tail = current.split_off(split + 1);
                    lines.push(current.trim_end().to_string());
                    current = tail;
                    current_len = current.chars().count();
                } else {
                    lines.push(std::mem::take(&mut current));
                    current_len = 0;
                }
            }
            current.push(ch);
            current_len += 1;
        }
        lines.push(current.trim_end().to_string());
    }
    lines
}

pub fn cycle_index(current: usize, delta: i32, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    (current as i64 + delta as i64).rem_euclid(len as i64) as usize
}

pub fn select_log_range(anchor: u32, focus: u32) -> (u32, u32) {
    if anchor <= focus {
        (anchor.max(1), focus.max(1))
    } else {
        (focus.max(1), anchor.max(1))
    }
}

pub fn clamped_scroll(current: f32, delta: f32, content: f32, viewport: f32) -> f32 {
    let max = (content - viewport).max(0.0);
    (current + delta).clamp(0.0, max)
}

pub fn drag_fraction_rect(
    start: (f32, f32),
    distance: (f32, f32),
    size: (f32, f32),
) -> (f32, f32, f32, f32) {
    let dx = if size.0.abs() > f32::EPSILON {
        distance.0 / size.0
    } else {
        0.0
    };
    let dy = if size.1.abs() > f32::EPSILON {
        distance.1 / size.1
    } else {
        0.0
    };
    let x0 = (start.0 + 0.5).clamp(0.0, 1.0);
    let x1 = (start.0 + dx + 0.5).clamp(0.0, 1.0);
    let y0 = (start.1 + 0.5).clamp(0.0, 1.0);
    let y1 = (start.1 + dy + 0.5).clamp(0.0, 1.0);
    (x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs())
}

pub fn push_note_char(note: &mut String, ch: char) {
    if ch.is_control() || note.chars().count() >= 300 {
        return;
    }
    note.push(ch);
}

pub fn pop_note_char(note: &mut String) {
    note.pop();
}

pub fn letterbox_rect_f32(
    start: (f32, f32),
    end: (f32, f32),
    viewport: (f32, f32),
    pixels: (u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    if pixels.0 == 0 || pixels.1 == 0 || viewport.0 <= 0.0 || viewport.1 <= 0.0 {
        return None;
    }
    let image_w = pixels.0 as f32;
    let image_h = pixels.1 as f32;
    let scale = (viewport.0 / image_w).min(viewport.1 / image_h);
    let display_w = image_w * scale;
    let display_h = image_h * scale;
    let offset_x = (viewport.0 - display_w) / 2.0;
    let offset_y = (viewport.1 - display_h) / 2.0;
    let to_pixel_x = |norm: f32| {
        let viewport_x = (norm + 0.5).clamp(0.0, 1.0) * viewport.0 - offset_x;
        viewport_x.clamp(0.0, display_w) / display_w * image_w
    };
    let to_pixel_y = |norm: f32| {
        let viewport_y = (norm + 0.5).clamp(0.0, 1.0) * viewport.1 - offset_y;
        viewport_y.clamp(0.0, display_h) / display_h * image_h
    };
    let x_a = to_pixel_x(start.0.min(end.0));
    let x_b = to_pixel_x(start.0.max(end.0));
    let y_a = to_pixel_y(start.1.min(end.1));
    let y_b = to_pixel_y(start.1.max(end.1));
    let left = (x_a + 1e-4).floor().clamp(0.0, image_w) as u32;
    let right = (x_b - 1e-4).ceil().clamp(0.0, image_w) as u32;
    let top = (y_a + 1e-4).floor().clamp(0.0, image_h) as u32;
    let bottom = (y_b - 1e-4).ceil().clamp(0.0, image_h) as u32;
    if right <= left || bottom <= top {
        return None;
    }
    Some((left, top, right - left, bottom - top))
}

pub fn rect_from_normalized(
    start: (f32, f32),
    end: (f32, f32),
    pixels: (u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    letterbox_rect_f32(start, end, (pixels.0 as f32, pixels.1 as f32), pixels)
}

pub fn log_evidence_mark(file: &str, anchor: u32, focus: u32) -> EvidenceMark {
    let (start_line, end_line) = select_log_range(anchor, focus);
    EvidenceMark::LogLineRange {
        file: file.to_string(),
        start_line,
        end_line,
    }
}

pub fn find_failure_line(lines: &[String]) -> Option<usize> {
    const STRONG: [&str; 6] = [
        "test died",
        "post fail hook died",
        "job tainted",
        "check_asserted_screen",
        "no candidate needle",
        "died:",
    ];
    for (index, line) in lines.iter().enumerate() {
        let lower = line.to_ascii_lowercase();
        if STRONG.iter().any(|marker| lower.contains(marker)) {
            return Some(index);
        }
    }
    const WEAK: [&str; 5] = ["[error]", "[warn]", "failed", "failure", "timeout"];
    for (index, line) in lines.iter().enumerate() {
        let lower = line.to_ascii_lowercase();
        if WEAK.iter().any(|marker| lower.contains(marker)) {
            return Some(index);
        }
    }
    None
}

pub fn log_scroll_offset(
    lines: &[String],
    target: usize,
    width: usize,
    line_height: f32,
    line_padding: f32,
    lead: f32,
) -> f32 {
    let mut offset = 0.0;
    for line in lines.iter().take(target.min(lines.len())) {
        let rows = wrap_text(line, width).len().max(1) as f32;
        offset += rows * line_height + line_padding;
    }
    (offset - lead).max(0.0)
}

fn list_prefix_len(trimmed: &str) -> Option<usize> {
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return Some(2);
    }
    let bytes = trimmed.as_bytes();
    let mut index = 0;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index > 0
        && index + 1 < bytes.len()
        && matches!(bytes[index], b'.' | b')')
        && bytes[index + 1] == b' '
    {
        return Some(index + 2);
    }
    None
}

fn is_code_line(line: &str) -> bool {
    line.starts_with("    ") || line.starts_with('\t') || line.trim_start().starts_with("```")
}

fn wrap_list_item(prefix: &str, body: &str, width: usize) -> Vec<String> {
    let prefix_chars = prefix.chars().count();
    let available = width.saturating_sub(prefix_chars).max(1);
    let wrapped = wrap_text(body.trim(), available);
    let indent = " ".repeat(prefix_chars);
    wrapped
        .into_iter()
        .enumerate()
        .map(|(index, line)| {
            if index == 0 {
                format!("{prefix}{line}")
            } else {
                format!("{indent}{line}")
            }
        })
        .collect()
}

pub fn reflow_paragraphs(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let raw: Vec<&str> = text.lines().collect();
    let mut lines = Vec::new();
    let mut paragraph = String::new();
    let flush = |paragraph: &mut String, lines: &mut Vec<String>| {
        if !paragraph.trim().is_empty() {
            lines.extend(wrap_text(paragraph.trim(), width));
        }
        paragraph.clear();
    };
    let mut index = 0;
    while index < raw.len() {
        let line = raw[index].trim_end();
        if line.trim().is_empty() {
            flush(&mut paragraph, &mut lines);
            lines.push(String::new());
            index += 1;
            continue;
        }
        if is_code_line(line) {
            flush(&mut paragraph, &mut lines);
            lines.push(line.to_string());
            index += 1;
            continue;
        }
        let trimmed = line.trim_start();
        if let Some(prefix_len) = list_prefix_len(trimmed) {
            flush(&mut paragraph, &mut lines);
            let prefix = &trimmed[..prefix_len];
            let mut body = trimmed[prefix_len..].to_string();
            let mut next = index + 1;
            while next < raw.len() {
                let continuation = raw[next].trim();
                if continuation.is_empty()
                    || is_code_line(raw[next])
                    || list_prefix_len(raw[next].trim_start()).is_some()
                {
                    break;
                }
                if !body.is_empty() {
                    body.push(' ');
                }
                body.push_str(continuation);
                next += 1;
            }
            lines.extend(wrap_list_item(prefix, &body, width));
            index = next;
            continue;
        }
        if !paragraph.is_empty() {
            paragraph.push(' ');
        }
        paragraph.push_str(trimmed);
        index += 1;
    }
    flush(&mut paragraph, &mut lines);
    lines
}

pub fn fit_size(pixels: (u32, u32), max_width: f32, max_height: f32) -> (f32, f32) {
    if pixels.0 == 0 || pixels.1 == 0 {
        return (max_width, max_height);
    }
    let width = pixels.0 as f32;
    let height = pixels.1 as f32;
    let scale = (max_width / width).min(max_height / height).min(1.0);
    (width * scale, height * scale)
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CauseChoice {
    AgreeWithLlm,
    Keep(Cause),
    Revise(Cause),
}

impl CauseChoice {
    pub fn rating(&self) -> CauseRating {
        match self {
            Self::AgreeWithLlm => CauseRating::Agree,
            Self::Keep(_) => CauseRating::DisagreeKeep,
            Self::Revise(cause) => CauseRating::Revised(*cause),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::AgreeWithLlm => "Agree with LLM classification".to_string(),
            Self::Keep(cause) => format!("Keep my cause: {}", cause.as_str()),
            Self::Revise(cause) => format!("Change to: {}", cause.as_str()),
        }
    }
}

pub fn cause_choices(matches: Option<bool>, blind: Cause) -> Vec<CauseChoice> {
    if matches == Some(true) {
        return vec![CauseChoice::AgreeWithLlm];
    }
    let mut choices = vec![CauseChoice::Keep(blind)];
    for cause in [Cause::Infrastructure, Cause::Test, Cause::Product] {
        if cause != blind {
            choices.push(CauseChoice::Revise(cause));
        }
    }
    choices
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RatingDraft {
    pub cause: Option<CauseRating>,
    pub bisect: Option<GateRating>,
    pub restart: Option<GateRating>,
    pub reasons: Option<ReasonRating>,
    pub note: String,
    pub note_editing: bool,
}

impl RatingDraft {
    pub fn to_rating(&self) -> Option<ocr_core::Rating> {
        let note = self.note.trim();
        Some(ocr_core::Rating {
            cause: self.cause.clone()?,
            bisect: self.bisect?,
            restart: self.restart?,
            reasons: self.reasons?,
            note: if note.is_empty() {
                None
            } else {
                Some(note.to_string())
            },
        })
    }
}

pub fn toggle_gate(current: Option<GateRating>, value: GateRating) -> GateRating {
    match current {
        Some(existing) if existing == value => {
            if value == GateRating::Right {
                GateRating::Wrong
            } else {
                GateRating::Right
            }
        }
        Some(existing) => existing,
        None => value,
    }
}

pub fn flip_gate(current: Option<GateRating>) -> GateRating {
    match current {
        Some(GateRating::Right) => GateRating::Wrong,
        Some(GateRating::Wrong) => GateRating::Right,
        None => GateRating::Right,
    }
}

pub fn cycle_reason(current: Option<ReasonRating>) -> ReasonRating {
    match current {
        Some(ReasonRating::Grounded) => ReasonRating::MissedCause,
        Some(ReasonRating::MissedCause) => ReasonRating::MadeUp,
        _ => ReasonRating::Grounded,
    }
}

pub fn fact_rows(snapshot: &Snapshot) -> Vec<(String, String)> {
    let mut rows = vec![
        ("Job".to_string(), snapshot.job_id.to_string()),
        ("Result".to_string(), snapshot.result.clone()),
        ("Novelty".to_string(), snapshot.novelty.as_str().to_string()),
        (
            "Group".to_string(),
            snapshot
                .group
                .clone()
                .unwrap_or_else(|| "unknown".to_string()),
        ),
        (
            "Test".to_string(),
            snapshot
                .test
                .clone()
                .unwrap_or_else(|| snapshot.name.clone()),
        ),
    ];
    const KEYS: [&str; 9] = [
        "DISTRI",
        "VERSION",
        "FLAVOR",
        "ARCH",
        "BUILD",
        "MACHINE",
        "WORKER_CLASS",
        "TEST_SUITE_NAME",
        "DESKTOP",
    ];
    for key in KEYS {
        if let Some(value) = snapshot.settings.get(key) {
            rows.push((key.to_string(), value.clone()));
        }
    }
    rows
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogSource {
    pub label: String,
    pub file: String,
    pub start_line: Option<u32>,
    pub lines: Vec<String>,
}

impl LogSource {
    pub fn mark_file(&self) -> String {
        if self.start_line.is_some() || self.file.starts_with("excerpt:") {
            self.file.clone()
        } else {
            format!("excerpt:{}", self.file)
        }
    }

    pub fn original_line(&self, index: usize) -> u32 {
        match self.start_line {
            Some(start) => start.saturating_add(index as u32),
            None => index as u32 + 1,
        }
    }
}

pub fn log_sources(snapshot: &Snapshot) -> Vec<LogSource> {
    let mut sources = Vec::new();
    for module in &snapshot.failing_modules {
        if let Some(text) = module.autoinst_log_excerpt.as_deref()
            && !text.trim().is_empty()
        {
            let base_file = module
                .autoinst_log_file
                .clone()
                .unwrap_or_else(|| "autoinst-log.txt".to_string());
            let start = module.autoinst_log_start_line;
            let file = if start.is_some() {
                base_file.clone()
            } else {
                format!("excerpt:{base_file}")
            };
            let label = match start {
                Some(start) => format!("{base_file} · {} (from line {start})", module.name),
                None => format!("{base_file} · {} (excerpt-relative)", module.name),
            };
            sources.push(LogSource {
                label,
                file,
                start_line: start,
                lines: text.lines().map(ToString::to_string).collect(),
            });
        }
    }
    if let Some(text) = snapshot.serial_log_excerpt.as_deref()
        && !text.trim().is_empty()
    {
        let base_file = snapshot
            .serial_log_file
            .clone()
            .unwrap_or_else(|| "serial-log.txt".to_string());
        let start = snapshot.serial_log_start_line;
        let file = if start.is_some() {
            base_file.clone()
        } else {
            format!("excerpt:{base_file}")
        };
        let label = match start {
            Some(start) => format!("{base_file} (from line {start})"),
            None => format!("{base_file} (excerpt-relative)"),
        };
        sources.push(LogSource {
            label,
            file,
            start_line: start,
            lines: text.lines().map(ToString::to_string).collect(),
        });
    }
    sources
}

pub fn step_entries(snapshot: &Snapshot, limit: usize) -> Vec<String> {
    let mut entries: Vec<(String, bool)> = Vec::new();
    for module in &snapshot.failing_modules {
        for detail in &module.details {
            let result = detail.result.as_deref().unwrap_or("");
            let text = detail
                .text_data
                .as_deref()
                .filter(|value| !value.trim().is_empty())
                .or(detail.text.as_deref())
                .unwrap_or("")
                .trim();
            let is_failure = matches!(result, "fail" | "softfail");
            if text.is_empty() && !is_failure {
                continue;
            }
            let title = detail
                .display_title
                .as_deref()
                .or(detail.title.as_deref())
                .unwrap_or(module.name.as_str());
            let number = detail
                .num
                .map(|num| num.to_string())
                .unwrap_or_else(|| "?".to_string());
            let mut block = format!("#{number} [{result}] {title}");
            if !text.is_empty() {
                block.push('\n');
                block.push_str(text);
            }
            entries.push((block, is_failure));
        }
    }
    if let Some(first_failure) = entries.iter().position(|(_, failed)| *failed) {
        entries.drain(..first_failure);
    } else if entries.len() > limit {
        entries.drain(..entries.len() - limit);
    }
    entries.truncate(limit);
    entries.into_iter().map(|(block, _)| block).collect()
}

pub fn failing_screenshot_index(snapshot: &Snapshot) -> Option<usize> {
    if snapshot.screenshots.is_empty() {
        return None;
    }
    for module in &snapshot.failing_modules {
        for detail in module.details.iter().rev() {
            if let Some(file) = detail.screenshot_file.as_deref()
                && let Some(index) = snapshot.screenshots.iter().position(|item| item == file)
            {
                return Some(index);
            }
        }
    }
    Some(snapshot.screenshots.len() - 1)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EvidenceSizing {
    pub panel_height: f32,
    pub image_max_width: f32,
    pub image_max_height: f32,
}

pub fn evidence_sizing(window_width: f32, window_height: f32) -> EvidenceSizing {
    let body_width = (window_width - 24.0 - 10.0).max(240.0);
    let body_height = (window_height - 24.0 - 40.0 - 8.0).max(240.0);
    let left_width = body_width * 0.52;
    let panel_inner_width = (left_width - 18.0).max(100.0);
    let panel_height = (body_height * 0.62).max(180.0);
    EvidenceSizing {
        panel_height,
        image_max_width: (panel_inner_width - 4.0).max(80.0),
        image_max_height: (panel_height - 78.0).max(80.0),
    }
}

pub fn areas_for_screenshot(snapshot: &Snapshot, shot_index: usize) -> Vec<NeedleArea> {
    let Some(shot) = snapshot.screenshots.get(shot_index) else {
        return Vec::new();
    };
    for module in &snapshot.failing_modules {
        for detail in &module.details {
            if detail.screenshot_file.as_deref() == Some(shot.as_str()) {
                return detail.area.clone();
            }
        }
    }
    Vec::new()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NeedleAreaKind {
    Match,
    Exclude,
}

pub fn needle_area_kind(area: &NeedleArea) -> NeedleAreaKind {
    if let Some(kind) = area.kind.as_deref() {
        if kind.trim().eq_ignore_ascii_case("exclude") {
            return NeedleAreaKind::Exclude;
        }
        if kind.trim().eq_ignore_ascii_case("match") {
            return NeedleAreaKind::Match;
        }
    }
    if area
        .result
        .as_deref()
        .is_some_and(|result| result.trim().eq_ignore_ascii_case("fail"))
    {
        NeedleAreaKind::Exclude
    } else {
        NeedleAreaKind::Match
    }
}

pub fn needle_area_rect(
    area: &NeedleArea,
    image_pixels: (u32, u32),
) -> Option<(f32, f32, f32, f32)> {
    if image_pixels.0 == 0 || image_pixels.1 == 0 {
        return None;
    }
    let x = area.x?;
    let y = area.y?;
    let w = area.w?;
    let h = area.h?;
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0
    {
        return None;
    }
    let width = image_pixels.0 as f64;
    let height = image_pixels.1 as f64;
    let left = (x / width).clamp(0.0, 1.0);
    let top = (y / height).clamp(0.0, 1.0);
    let right = ((x + w) / width).clamp(0.0, 1.0);
    let bottom = ((y + h) / height).clamp(0.0, 1.0);
    if right <= left || bottom <= top {
        return None;
    }
    Some((
        left as f32,
        top as f32,
        (right - left) as f32,
        (bottom - top) as f32,
    ))
}

pub fn needle_for_screenshot(snapshot: &Snapshot, shot_index: usize) -> Option<usize> {
    if let Some(shot) = snapshot.screenshots.get(shot_index) {
        for module in &snapshot.failing_modules {
            for detail in &module.details {
                if detail.screenshot_file.as_deref() != Some(shot.as_str()) {
                    continue;
                }
                let file = detail.needle_image_file.as_deref()?;
                return snapshot.needle_images.iter().position(|item| item == file);
            }
        }
    }
    if snapshot.needle_images.is_empty() {
        None
    } else if snapshot.needle_images.len() == snapshot.screenshots.len() {
        Some(shot_index.min(snapshot.needle_images.len() - 1))
    } else {
        Some(0)
    }
}

fn reveal_facts_line(llm: &LlmComment) -> Option<String> {
    let mut facts = Vec::new();
    if let Some(cause) = llm.classification {
        facts.push(format!("classification: {}", cause.as_str()));
    }
    if let Some(defect) = llm.product_defect {
        facts.push(format!("product defect: {}", defect.as_str()));
    }
    if let Some(evidence) = llm.evidence {
        facts.push(format!("evidence: {}", evidence.as_str()));
    }
    if let Some(severity) = llm.severity {
        facts.push(format!("severity: {}", severity.as_str()));
    }
    if let Some(bisect) = llm.bisect {
        facts.push(format!("BISECT: {}", if bisect { "yes" } else { "no" }));
    }
    if let Some(restart) = llm.restart {
        facts.push(format!("Restart: {}", if restart { "yes" } else { "no" }));
    }
    if let Some(action) = llm.action.as_deref() {
        facts.push(format!("action: {action}"));
    }
    if facts.is_empty() {
        None
    } else {
        Some(format!("LLM: {}", facts.join(" · ")))
    }
}

pub fn reveal_lines(llm: &LlmComment) -> Vec<String> {
    let mut lines = Vec::new();
    if !llm.summary.trim().is_empty() {
        lines.push("Summary:".to_string());
        lines.extend(llm.summary.lines().map(ToString::to_string));
    }
    if let Some(facts) = reveal_facts_line(llm) {
        lines.push(facts);
    }
    lines
}

pub fn reveal_text(llm: &LlmComment, width: usize) -> String {
    let mut sections = Vec::new();
    let has_summary = !llm.summary.trim().is_empty();
    if has_summary {
        let mut summary = vec!["Summary:".to_string()];
        summary.extend(reflow_paragraphs(llm.summary.trim(), width));
        sections.push(summary.join("\n"));
    }
    if let Some(facts) = reveal_facts_line(llm) {
        sections.push(wrap_text(&facts, width).join("\n"));
    }
    if !has_summary && !llm.raw.trim().is_empty() {
        let mut raw = vec!["Raw comment:".to_string()];
        raw.extend(reflow_paragraphs(&llm.raw, width));
        sections.push(raw.join("\n"));
    }
    sections.join("\n\n")
}

pub fn prompt_for_outcome(product_defect: ProductDefect) -> String {
    match product_defect {
        ProductDefect::Yes => "ALARM — product defect proven".to_string(),
        ProductDefect::No => "FIRE OUT — no product defect".to_string(),
        ProductDefect::Unproven => "SMOKE — unproven, NOT safe".to_string(),
    }
}

pub fn outcome_hint(outcome: MachineOutcome) -> &'static str {
    match outcome {
        MachineOutcome::Fire => "Unjudged: fire burns until you judge this job.",
        MachineOutcome::Alarm => "Product defect confirmed: alarm light is spinning.",
        MachineOutcome::Smoke => "Unproven evidence: smoke remains, never shown as safe.",
        MachineOutcome::Safe => "No product defect: fire is out.",
    }
}

pub fn post_host_configured(host: Option<&str>) -> bool {
    host.is_some_and(|value| !value.trim().is_empty())
}

pub fn missing_reason_choices() -> [(MissingReason, &'static str); 3] {
    [
        (
            MissingReason::TestReportsNothing,
            "The test reports nothing useful",
        ),
        (
            MissingReason::FileNotUploaded,
            "A needed file was not uploaded",
        ),
        (MissingReason::Unknown, "Unknown"),
    ]
}

pub fn severity_choices() -> [(Severity, &'static str); 3] {
    [
        (Severity::Critical, "Critical"),
        (Severity::NonCritical, "Non-critical"),
        (Severity::Unknown, "Unknown"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocr_core::{Novelty, QUESTIONS, Question};
    use std::collections::BTreeMap;

    fn sample_llm() -> LlmComment {
        LlmComment {
            raw: "**LLM Investigation summary:** cause: test\nsummary line".to_string(),
            summary: "summary line".to_string(),
            classification: Some(Cause::Test),
            product_defect: Some(ProductDefect::No),
            evidence: Some(ocr_core::Evidence::Decisive),
            severity: Some(Severity::NonCritical),
            novelty: Some(Novelty::Recurring),
            action: Some("none".to_string()),
            bisect: Some(false),
            restart: Some(true),
        }
    }

    fn sample_snapshot() -> Snapshot {
        let mut settings = BTreeMap::new();
        settings.insert("DISTRI".to_string(), "opensuse".to_string());
        settings.insert("VERSION".to_string(), "Tumbleweed".to_string());
        settings.insert("IGNORED".to_string(), "x".to_string());
        Snapshot {
            job_id: 42,
            name: "opensuse-Tumbleweed-job".to_string(),
            test: Some("install_only".to_string()),
            result: "failed".to_string(),
            group: Some("openSUSE Tumbleweed".to_string()),
            group_id: Some(1),
            settings,
            fetched_at: "now".to_string(),
            novelty: Novelty::New,
            llm_comment: sample_llm(),
            failing_modules: vec![ocr_core::FailingModule {
                name: "install_only".to_string(),
                category: Some("test".to_string()),
                result: "fail".to_string(),
                details: vec![
                    ocr_core::StepDetail {
                        num: Some(2),
                        display_title: Some("boot".to_string()),
                        result: Some("fail".to_string()),
                        text: Some("boom".to_string()),
                        screenshot_file: Some("screenshots/boot-2.png".to_string()),
                        needle_image_file: Some("needles/boot.png".to_string()),
                        ..Default::default()
                    },
                    ocr_core::StepDetail {
                        num: Some(1),
                        result: Some("ok".to_string()),
                        text: None,
                        ..Default::default()
                    },
                ],
                autoinst_log_excerpt: Some("line one\nline two".to_string()),
                autoinst_log_file: None,
                autoinst_log_start_line: None,
            }],
            screenshots: vec![
                "screenshots/boot-1.png".to_string(),
                "screenshots/boot-2.png".to_string(),
            ],
            needle_images: vec!["needles/a.png".to_string(), "needles/boot.png".to_string()],
            serial_log_excerpt: Some("serial line".to_string()),
            serial_log_file: None,
            serial_log_start_line: None,
            autoinst_log_path: None,
        }
    }

    fn sample_judgment(player: &str, defect: ProductDefect) -> Judgment {
        let cause = match defect {
            ProductDefect::Yes => Cause::Product,
            _ => Cause::Test,
        };
        let evidence = match defect {
            ProductDefect::Unproven => ocr_core::Evidence::Insufficient,
            _ => ocr_core::Evidence::Decisive,
        };
        Judgment {
            job_id: 42,
            test_name: "install_only".to_string(),
            player: player.to_string(),
            definitions_version: "1".to_string(),
            blind_cause: cause,
            cause,
            evidence,
            evidence_mark: if evidence == ocr_core::Evidence::Decisive {
                Some(EvidenceMark::LogLineRange {
                    file: "autoinst-log.txt".to_string(),
                    start_line: 1,
                    end_line: 1,
                })
            } else {
                None
            },
            missing_reason: if evidence == ocr_core::Evidence::Insufficient {
                Some(MissingReason::Unknown)
            } else {
                None
            },
            severity: Severity::NonCritical,
            cause_rating: CauseRating::DisagreeKeep,
            bisect: GateRating::Right,
            restart: GateRating::Wrong,
            reasons: ReasonRating::Grounded,
            note: None,
        }
    }

    #[test]
    fn outcome_mapping_covers_all_defects() {
        assert_eq!(
            MachineOutcome::from_product_defect(ProductDefect::Yes),
            MachineOutcome::Alarm
        );
        assert_eq!(
            MachineOutcome::from_product_defect(ProductDefect::No),
            MachineOutcome::Safe
        );
        assert_eq!(
            MachineOutcome::from_product_defect(ProductDefect::Unproven),
            MachineOutcome::Smoke
        );
        assert!(MachineOutcome::Safe.is_safe());
        assert!(!MachineOutcome::Smoke.is_safe());
        assert!(MachineOutcome::Smoke.label().contains("NOT SAFE"));
        assert!(MachineOutcome::Fire.label().contains("UNJUDGED"));
        assert_eq!(
            prompt_for_outcome(ProductDefect::Unproven),
            "SMOKE — unproven, NOT safe"
        );
        assert!(outcome_hint(MachineOutcome::Alarm).contains("alarm"));
        let label = machine_label("very-long-test-name", 42, MachineOutcome::Smoke);
        assert!(label.contains("#42"));
        assert!(label.contains('~'));
        assert_eq!(machine_label("jeos", 42, MachineOutcome::Fire), "jeos #42");
    }

    #[test]
    fn existing_defects_last_judgment_wins_per_player() {
        let judgments = vec![
            sample_judgment("alice", ProductDefect::Yes),
            sample_judgment("bob", ProductDefect::No),
            sample_judgment("alice", ProductDefect::Unproven),
        ];
        let defects = existing_job_defects(&judgments, "alice");
        assert_eq!(defects.get(&42), Some(&ProductDefect::Unproven));
        assert_eq!(score_for_player(&judgments, "alice"), 0);
        let mut evidenced = sample_judgment("alice", ProductDefect::Yes);
        evidenced.evidence_mark = Some(EvidenceMark::LogLineRange {
            file: "autoinst-log.txt".to_string(),
            start_line: 2,
            end_line: 3,
        });
        assert_eq!(score_for_player(&[evidenced.clone()], "alice"), 10);
        assert_eq!(outcome_from_judgment(&evidenced), MachineOutcome::Alarm);
    }

    #[test]
    fn layout_centers_rows_and_respects_incomplete_last_row() {
        assert!(layout_positions(0, 5, 4.0, 4.0).is_empty());
        let positions = layout_positions(7, 5, 4.0, 6.0);
        assert_eq!(positions.len(), 7);
        assert_eq!(positions[0], [-8.0, 0.0, -3.0]);
        assert_eq!(positions[4], [8.0, 0.0, -3.0]);
        assert_eq!(positions[5], [-2.0, 0.0, 3.0]);
        assert_eq!(positions[6], [2.0, 0.0, 3.0]);
    }

    #[test]
    fn pick_machine_hits_box_and_ignores_behind() {
        let positions = vec![[0.0, 0.0, 0.0], [5.0, 0.0, 0.0]];
        assert_eq!(
            pick_machine([0.0, 1.5, 8.0], [0.0, 0.0, -1.0], &positions, 10.0),
            Some(0)
        );
        assert_eq!(
            pick_machine([0.0, 1.5, 8.0], [0.0, 0.0, -1.0], &positions, 3.0),
            None
        );
        assert_eq!(
            pick_machine([5.0, 1.5, 8.0], [0.0, 0.0, -1.0], &positions, 10.0),
            Some(1)
        );
        assert_eq!(
            pick_machine([0.0, 1.5, -8.0], [0.0, 0.0, -1.0], &positions, 10.0),
            None
        );
        assert_eq!(
            pick_machine([0.0, 1.5, 8.0], [0.0, 0.0, 0.0], &positions, 10.0),
            None
        );
        assert_eq!(
            pick_machine([0.0, 1.5, 8.0], [0.0, 1.0, 0.0], &positions, 10.0),
            None
        );
    }

    #[test]
    fn labels_show_only_when_near_or_aimed() {
        assert!(should_show_label(4.0, false));
        assert!(should_show_label(20.0, true));
        assert!(!should_show_label(12.0, false));
    }

    #[test]
    fn collision_detects_machine_footprints() {
        let machines = vec![[0.0, 0.0, 0.0]];
        assert!(blocked_by_machine([0.0, 0.0], &machines, 0.5));
        assert!(!blocked_by_machine([3.0, 0.0], &machines, 0.5));
    }

    #[test]
    fn ui_label_box_centers_above_anchor() {
        let (left, top, width, height) = ui_label_box((100.0, 200.0), "ab\ncdef", 8.0, 16.0);
        assert_eq!(width, 4.0 * 8.0 + 14.0);
        assert_eq!(height, 2.0 * 16.0 + 10.0);
        assert_eq!(left, 100.0 - width / 2.0);
        assert_eq!(top, 200.0 - height);
        let (_, _, min_width, min_height) = ui_label_box((0.0, 0.0), "", 8.0, 16.0);
        assert_eq!(min_width, 40.0);
        assert_eq!(min_height, 26.0);
    }

    #[test]
    fn wrap_text_breaks_words_and_long_tokens() {
        assert_eq!(
            wrap_text("hello world again", 11),
            vec!["hello world".to_string(), "again".to_string()]
        );
        assert_eq!(
            wrap_text("abcdefghij", 4),
            vec!["abcd".to_string(), "efgh".to_string(), "ij".to_string()]
        );
        assert_eq!(
            wrap_text("a\n\nb", 5),
            vec!["a".to_string(), String::new(), "b".to_string()]
        );
        assert_eq!(
            wrap_text("äöüß", 2),
            vec!["äö".to_string(), "üß".to_string()]
        );
        assert_eq!(wrap_text("x", 0), vec!["x".to_string()]);
        assert_eq!(
            wrap_text("a\r\nb", 5),
            vec!["a".to_string(), "b".to_string()]
        );
    }

    #[test]
    fn cycle_index_wraps_in_both_directions() {
        assert_eq!(cycle_index(0, 1, 3), 1);
        assert_eq!(cycle_index(2, 1, 3), 0);
        assert_eq!(cycle_index(0, -1, 3), 2);
        assert_eq!(cycle_index(5, 0, 0), 0);
        assert_eq!(cycle_index(1, 5, 4), 2);
    }

    #[test]
    fn select_log_range_normalizes_order() {
        assert_eq!(select_log_range(3, 7), (3, 7));
        assert_eq!(select_log_range(9, 4), (4, 9));
        assert_eq!(select_log_range(0, 0), (1, 1));
    }

    #[test]
    fn scroll_clamps_to_content_bounds() {
        assert_eq!(clamped_scroll(0.0, 20.0, 100.0, 30.0), 20.0);
        assert_eq!(clamped_scroll(65.0, 20.0, 100.0, 30.0), 70.0);
        assert_eq!(clamped_scroll(10.0, -50.0, 100.0, 30.0), 0.0);
        assert_eq!(clamped_scroll(5.0, 10.0, 20.0, 50.0), 0.0);
    }

    #[test]
    fn rect_from_normalized_converts_to_top_left_pixels() {
        assert_eq!(
            rect_from_normalized((-0.5, -0.5), (0.5, 0.5), (200, 100)),
            Some((0, 0, 200, 100))
        );
        assert_eq!(
            rect_from_normalized((0.0, 0.0), (-0.5, -0.5), (200, 100)),
            Some((0, 0, 100, 50))
        );
        assert_eq!(
            rect_from_normalized((-0.3, 0.1), (0.3, -0.1), (100, 50)),
            Some((20, 20, 60, 10))
        );
        assert_eq!(
            rect_from_normalized((0.2, 0.2), (0.2, 0.2), (100, 100)),
            None
        );
        assert_eq!(rect_from_normalized((-0.5, -0.5), (0.5, 0.5), (0, 0)), None);
        assert_eq!(
            rect_from_normalized((-2.0, -2.0), (2.0, 2.0), (10, 10)),
            Some((0, 0, 10, 10))
        );
    }

    #[test]
    fn drag_fraction_rect_normalizes_to_unit_square() {
        assert_eq!(
            drag_fraction_rect((-0.5, -0.5), (50.0, 20.0), (100.0, 40.0)),
            (0.0, 0.0, 0.5, 0.5)
        );
        assert_eq!(
            drag_fraction_rect((0.5, 0.5), (-100.0, -40.0), (100.0, 40.0)),
            (0.0, 0.0, 1.0, 1.0)
        );
        assert_eq!(
            drag_fraction_rect((0.0, 0.0), (10.0, 10.0), (0.0, 0.0)),
            (0.5, 0.5, 0.0, 0.0)
        );
        let (left, top, width, height) =
            drag_fraction_rect((0.2, 0.1), (-1000.0, 1000.0), (100.0, 100.0));
        assert!((left - 0.0).abs() < 1e-5);
        assert!((top - 0.6).abs() < 1e-5);
        assert!((width - 0.7).abs() < 1e-5);
        assert!((height - 0.4).abs() < 1e-5);
    }

    #[test]
    fn note_editing_filters_control_chars_and_caps_length() {
        let mut note = String::new();
        push_note_char(&mut note, 'a');
        push_note_char(&mut note, '\n');
        push_note_char(&mut note, 'b');
        assert_eq!(note, "ab");
        pop_note_char(&mut note);
        assert_eq!(note, "a");
        for _ in 0..350 {
            push_note_char(&mut note, 'x');
        }
        assert_eq!(note.chars().count(), 300);
    }

    #[test]
    fn letterbox_mapping_respects_aspect_fit_and_bars() {
        let image = (1024, 768);
        let viewport = (800.0, 800.0);
        assert_eq!(
            letterbox_rect_f32((-0.5, -0.5), (0.5, 0.5), viewport, image),
            Some((0, 0, 1024, 768))
        );
        assert_eq!(
            letterbox_rect_f32((-0.5, -0.5), (0.5, -0.4), viewport, image),
            None
        );
        assert_eq!(
            letterbox_rect_f32((-0.5, -0.375), (0.5, 0.0), viewport, image),
            Some((0, 0, 1024, 384))
        );
        assert_eq!(
            letterbox_rect_f32((-0.25, 0.0), (0.25, 0.25), viewport, image),
            Some((256, 384, 512, 256))
        );
        let pillarbox = (600.0, 800.0);
        assert_eq!(
            letterbox_rect_f32((-0.5, -0.5), (0.5, 0.5), pillarbox, image),
            Some((0, 0, 1024, 768))
        );
        assert_eq!(
            letterbox_rect_f32((0.0, 0.0), (0.5, 0.5), pillarbox, image),
            Some((512, 384, 512, 384))
        );
        assert_eq!(
            letterbox_rect_f32((-0.5, -0.5), (0.5, 0.5), (0.0, 100.0), image),
            None
        );
        assert_eq!(
            letterbox_rect_f32((-0.5, -0.5), (0.5, 0.5), viewport, (0, 0)),
            None
        );
    }

    #[test]
    fn evidence_marks_use_selected_range_and_file() {
        assert_eq!(
            log_evidence_mark("autoinst-log.txt", 4, 2),
            EvidenceMark::LogLineRange {
                file: "autoinst-log.txt".to_string(),
                start_line: 2,
                end_line: 4,
            }
        );
    }

    #[test]
    fn fit_size_preserves_aspect_and_caps_to_box() {
        assert_eq!(fit_size((800, 600), 400.0, 300.0), (400.0, 300.0));
        assert_eq!(fit_size((400, 800), 300.0, 300.0), (150.0, 300.0));
        assert_eq!(fit_size((100, 100), 400.0, 300.0), (100.0, 100.0));
        assert_eq!(fit_size((0, 0), 400.0, 300.0), (400.0, 300.0));
    }

    #[test]
    fn job_url_trims_trailing_slash() {
        assert_eq!(
            job_url("https://openqa.opensuse.org/", 123),
            "https://openqa.opensuse.org/tests/123"
        );
        assert_eq!(job_url("http://localhost", 7), "http://localhost/tests/7");
    }

    #[test]
    fn pseudonym_is_deterministic_and_persisted() {
        assert_eq!(pseudonym_from_bytes(&[0, 0]), "amber-badger-0000");
        assert_eq!(pseudonym_from_bytes(&[1, 2]), "brisk-dingo-0000");
        assert_eq!(
            pseudonym_from_bytes(&[0, 0, 0x12, 0x34]),
            "amber-badger-1234"
        );
        assert_eq!(pseudonym_from_bytes(&[]), "amber-comet-0000");
        assert_ne!(
            pseudonym_from_bytes(&[0, 0, 0, 1]),
            pseudonym_from_bytes(&[0, 0, 0, 2])
        );
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("player");
        let generated = resolve_player(None, &file);
        assert!(!generated.is_empty());
        assert_eq!(resolve_player(None, &file), generated);
        assert_eq!(resolve_player(Some("alice"), &file), "alice");
        assert_eq!(resolve_player(Some("  "), &file), generated);
        let legacy = dir.path().join("legacy-player");
        fs::write(&legacy, "amber-badger\n").expect("write");
        assert_eq!(resolve_player(None, &legacy), "amber-badger");
    }

    #[test]
    fn comment_ids_roundtrip_and_sidecar_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("state/comments.json");
        let mut ids = CommentIds::load(&path).expect("load missing");
        assert_eq!(ids.get("https://o3/", "alice", 42), None);
        ids.set("https://o3/", "alice", 42, 9);
        assert_eq!(ids.get("https://o3", "alice", 42), Some(9));
        ids.save(&path).expect("save");
        let mut temp = path.as_os_str().to_os_string();
        temp.push(".tmp");
        assert!(!PathBuf::from(temp).exists());
        let loaded = CommentIds::load(&path).expect("load saved");
        assert_eq!(loaded.get("https://o3", "alice", 42), Some(9));
        assert_eq!(
            comments_sidecar_path(Path::new("/tmp/judgments.jsonl")),
            PathBuf::from("/tmp/judgments.jsonl.comments.json")
        );
        let broken = dir.path().join("broken.json");
        fs::write(&broken, "{").expect("write");
        assert!(CommentIds::load(&broken).is_err());
        assert_eq!(fs::read_to_string(&broken).unwrap(), "{");
        assert!(CommentIds::load(dir.path()).is_err());
    }

    #[test]
    fn cause_choices_follow_llm_agreement_rule() {
        assert_eq!(
            cause_choices(Some(true), Cause::Test),
            vec![CauseChoice::AgreeWithLlm]
        );
        assert_eq!(CauseChoice::AgreeWithLlm.rating(), CauseRating::Agree);
        let mismatch = cause_choices(Some(false), Cause::Test);
        assert_eq!(mismatch.len(), 3);
        assert_eq!(mismatch[0], CauseChoice::Keep(Cause::Test));
        assert_eq!(mismatch[0].rating(), CauseRating::DisagreeKeep);
        assert_eq!(mismatch[0].label(), "Keep my cause: test");
        assert_eq!(mismatch[1], CauseChoice::Revise(Cause::Infrastructure));
        assert_eq!(
            CauseChoice::Revise(Cause::Product).rating(),
            CauseRating::Revised(Cause::Product)
        );
        assert_eq!(
            CauseChoice::Revise(Cause::Product).label(),
            "Change to: product"
        );
        assert_eq!(cause_choices(None, Cause::Product).len(), 3);
        assert_eq!(
            CauseChoice::AgreeWithLlm.label(),
            "Agree with LLM classification"
        );
    }

    #[test]
    fn rating_draft_requires_all_fields_and_trims_note() {
        let mut draft = RatingDraft::default();
        assert_eq!(draft.to_rating(), None);
        draft.cause = Some(CauseRating::Agree);
        assert_eq!(draft.to_rating(), None);
        draft.bisect = Some(GateRating::Right);
        assert_eq!(draft.to_rating(), None);
        draft.restart = Some(GateRating::Wrong);
        assert_eq!(draft.to_rating(), None);
        draft.reasons = Some(ReasonRating::Grounded);
        let rating = draft.to_rating().expect("rating");
        assert_eq!(rating.note, None);
        draft.note = "  note text \n".to_string();
        let rating = draft.to_rating().expect("rating");
        assert_eq!(rating.note.as_deref(), Some("note text"));
    }

    #[test]
    fn toggles_cycle_through_choices() {
        assert_eq!(toggle_gate(None, GateRating::Right), GateRating::Right);
        assert_eq!(
            toggle_gate(Some(GateRating::Right), GateRating::Right),
            GateRating::Wrong
        );
        assert_eq!(
            toggle_gate(Some(GateRating::Wrong), GateRating::Wrong),
            GateRating::Right
        );
        assert_eq!(
            toggle_gate(Some(GateRating::Right), GateRating::Wrong),
            GateRating::Right
        );
        assert_eq!(flip_gate(None), GateRating::Right);
        assert_eq!(flip_gate(Some(GateRating::Right)), GateRating::Wrong);
        assert_eq!(flip_gate(Some(GateRating::Wrong)), GateRating::Right);
        assert_eq!(cycle_reason(None), ReasonRating::Grounded);
        assert_eq!(
            cycle_reason(Some(ReasonRating::Grounded)),
            ReasonRating::MissedCause
        );
        assert_eq!(
            cycle_reason(Some(ReasonRating::MissedCause)),
            ReasonRating::MadeUp
        );
        assert_eq!(
            cycle_reason(Some(ReasonRating::MadeUp)),
            ReasonRating::Grounded
        );
    }

    #[test]
    fn fact_rows_include_selected_settings() {
        let snapshot = sample_snapshot();
        let rows = fact_rows(&snapshot);
        assert!(rows.contains(&("Job".to_string(), "42".to_string())));
        assert!(rows.contains(&("Result".to_string(), "failed".to_string())));
        assert!(rows.contains(&("Novelty".to_string(), "new".to_string())));
        assert!(rows.contains(&("DISTRI".to_string(), "opensuse".to_string())));
        assert!(!rows.iter().any(|(key, _)| key == "IGNORED"));
        let mut plain = sample_snapshot();
        plain.group = None;
        plain.test = None;
        assert!(fact_rows(&plain).contains(&("Group".to_string(), "unknown".to_string())));
    }

    #[test]
    fn log_sources_pick_module_then_serial() {
        let snapshot = sample_snapshot();
        let sources = log_sources(&snapshot);
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0].file, "excerpt:autoinst-log.txt");
        assert_eq!(sources[0].mark_file(), "excerpt:autoinst-log.txt");
        assert!(sources[0].label.contains("install_only"));
        assert!(sources[0].label.contains("excerpt-relative"));
        assert_eq!(sources[0].original_line(0), 1);
        assert_eq!(sources[0].lines, vec!["line one", "line two"]);
        assert_eq!(sources[1].file, "excerpt:serial-log.txt");
        assert_eq!(sources[1].original_line(1), 2);
        let mut empty = sample_snapshot();
        empty.failing_modules.clear();
        empty.serial_log_excerpt = None;
        assert!(log_sources(&empty).is_empty());
        let mut with_meta = sample_snapshot();
        if let Some(module) = with_meta.failing_modules.first_mut() {
            module.autoinst_log_file = Some("autoinst-log.txt".to_string());
            module.autoinst_log_start_line = Some(100);
        }
        with_meta.serial_log_file = Some("serial_terminal.txt".to_string());
        with_meta.serial_log_start_line = Some(50);
        let sources = log_sources(&with_meta);
        assert_eq!(sources[0].file, "autoinst-log.txt");
        assert_eq!(sources[0].mark_file(), "autoinst-log.txt");
        assert_eq!(sources[0].original_line(2), 102);
        assert_eq!(sources[1].file, "serial_terminal.txt");
        assert_eq!(sources[1].original_line(0), 50);
    }

    #[test]
    fn step_entries_format_failures_and_respect_limit() {
        let snapshot = sample_snapshot();
        let entries = step_entries(&snapshot, 10);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].contains("#2 [fail] boot"));
        assert!(entries[0].contains("boom"));
        let mut with_more = sample_snapshot();
        if let Some(module) = with_more.failing_modules.first_mut() {
            for index in 0..5 {
                module.details.push(ocr_core::StepDetail {
                    num: Some(10 + index),
                    result: Some("ok".to_string()),
                    text: Some(format!("extra {index}")),
                    ..Default::default()
                });
            }
        }
        assert_eq!(step_entries(&with_more, 2).len(), 2);
        let mut preferred = sample_snapshot();
        if let Some(detail) = preferred
            .failing_modules
            .first_mut()
            .and_then(|module| module.details.first_mut())
        {
            detail.text_data = Some("full output".to_string());
        }
        let entries = step_entries(&preferred, 10);
        assert!(entries[0].contains("full output"));
        assert!(!entries[0].contains("boom"));
    }

    #[test]
    fn screenshot_and_needle_selection_prefer_failing_step() {
        let snapshot = sample_snapshot();
        assert_eq!(failing_screenshot_index(&snapshot), Some(1));
        assert_eq!(needle_for_screenshot(&snapshot, 1), Some(1));
        let mut no_details = sample_snapshot();
        no_details.failing_modules.clear();
        assert_eq!(failing_screenshot_index(&no_details), Some(1));
        no_details.screenshots.clear();
        assert_eq!(failing_screenshot_index(&no_details), None);
        let mut single_needle = sample_snapshot();
        single_needle.failing_modules.clear();
        single_needle.needle_images = vec!["needles/only.png".to_string()];
        assert_eq!(needle_for_screenshot(&single_needle, 1), Some(0));
        single_needle.needle_images.clear();
        assert_eq!(needle_for_screenshot(&single_needle, 1), None);
    }

    #[test]
    fn reveal_lines_include_summary_and_facts() {
        let llm = sample_llm();
        let lines = reveal_lines(&llm);
        assert_eq!(lines[0], "Summary:");
        assert_eq!(lines[1], "summary line");
        assert!(lines[2].contains("classification: test"));
        assert!(lines[2].contains("BISECT: no"));
        assert!(lines[2].contains("Restart: yes"));
        let empty = LlmComment {
            raw: String::new(),
            summary: String::new(),
            classification: None,
            product_defect: None,
            evidence: None,
            severity: None,
            novelty: None,
            action: None,
            bisect: None,
            restart: None,
        };
        assert!(reveal_lines(&empty).is_empty());
    }

    #[test]
    fn choices_and_post_host_helpers() {
        assert!(!post_host_configured(None));
        assert!(!post_host_configured(Some("  ")));
        assert!(post_host_configured(Some("http://localhost")));
        assert_eq!(missing_reason_choices().len(), 3);
        assert_eq!(severity_choices()[1].0, Severity::NonCritical);
        assert_eq!(QUESTIONS.len(), 3);
        let question: &Question = &QUESTIONS[0];
        assert!(!question.prompt.is_empty());
        assert_eq!(
            wall_text("one two", 4),
            vec!["one".to_string(), "two".to_string()]
        );
    }

    #[test]
    fn failure_line_prefers_strong_markers() {
        let lines = vec![
            "info timeout=10".to_string(),
            "debug no change".to_string(),
            "info # Test died: no candidate needle".to_string(),
            "warn check_asserted_screen".to_string(),
        ];
        assert_eq!(find_failure_line(&lines), Some(2));
        let weak = vec![
            "debug progress".to_string(),
            "[warn] backend mismatch".to_string(),
        ];
        assert_eq!(find_failure_line(&weak), Some(1));
        let clean = vec!["all good".to_string()];
        assert_eq!(find_failure_line(&clean), None);
    }

    #[test]
    fn log_scroll_offset_counts_wrapped_rows() {
        let lines = vec![
            "first line".to_string(),
            "a very long line that wraps into several rows".to_string(),
            "Test died: needle mismatch".to_string(),
        ];
        let long_rows = wrap_text(&lines[1], 12).len() as f32;
        let offset = log_scroll_offset(&lines, 2, 12, 16.0, 2.0, 4.0);
        let expected = 16.0 + 2.0 + long_rows * 16.0 + 2.0 - 4.0;
        assert_eq!(offset, expected);
        assert_eq!(log_scroll_offset(&lines, 0, 12, 16.0, 2.0, 4.0), 0.0);
        let third_rows = wrap_text(&lines[2], 12).len() as f32;
        assert_eq!(
            log_scroll_offset(&lines, 10, 12, 16.0, 2.0, 4.0),
            16.0 + 2.0 + long_rows * 16.0 + 2.0 + third_rows * 16.0 + 2.0 - 4.0
        );
    }

    #[test]
    fn reflow_joins_prose_and_keeps_lists_and_code() {
        assert_eq!(
            reflow_paragraphs("alpha beta\ngamma delta.\n\nnext", 40),
            vec![
                "alpha beta gamma delta.".to_string(),
                String::new(),
                "next".to_string()
            ]
        );
        assert_eq!(
            reflow_paragraphs("* item one\n* item two", 40),
            vec!["* item one".to_string(), "* item two".to_string()]
        );
        assert_eq!(
            reflow_paragraphs("1. first item\n2. second item", 40),
            vec!["1. first item".to_string(), "2. second item".to_string()]
        );
        let wrapped = reflow_paragraphs("* alpha beta gamma delta", 12);
        assert_eq!(wrapped[0], "* alpha beta");
        assert!(wrapped[1].starts_with("  "));
        assert_eq!(
            reflow_paragraphs("prose\n    code line\n\tindented\nmore", 40),
            vec![
                "prose".to_string(),
                "    code line".to_string(),
                "\tindented".to_string(),
                "more".to_string()
            ]
        );
        assert_eq!(
            reflow_paragraphs("* item\ncontinuation text", 40),
            vec!["* item continuation text".to_string()]
        );
    }

    #[test]
    fn reveal_text_reflows_once_with_lists_preserved() {
        let mut llm = sample_llm();
        llm.summary = "first line\nsecond line\n\n* bullet one\n* bullet two".to_string();
        llm.raw = "**LLM Investigation summary:** Test issue\n\nline one\nline two with the last word.\n\n* item a\n* item b".to_string();
        let text = reveal_text(&llm, 80);
        assert!(text.contains("first line second line"));
        assert!(text.contains("* bullet one\n* bullet two"));
        assert!(text.contains("LLM: classification: test"));
        assert!(!text.contains("Raw comment:"));
        assert!(!text.contains("line one line two"));
    }

    #[test]
    fn reveal_text_falls_back_to_raw_without_summary() {
        let mut llm = sample_llm();
        llm.summary = String::new();
        llm.raw = "unparsed line one\nline two with the last word.".to_string();
        let text = reveal_text(&llm, 80);
        assert!(text.contains("Raw comment:"));
        assert!(text.contains("unparsed line one line two with the last word."));
        assert!(!text.contains("Summary:"));
    }

    #[test]
    fn step_entries_start_at_first_failed_step() {
        let mut snapshot = sample_snapshot();
        if let Some(module) = snapshot.failing_modules.first_mut() {
            module.details.insert(
                0,
                ocr_core::StepDetail {
                    num: Some(1),
                    result: Some("ok".to_string()),
                    text_data: Some("early ok output".to_string()),
                    ..Default::default()
                },
            );
            module.details[1].num = Some(2);
            module.details.push(ocr_core::StepDetail {
                num: Some(3),
                result: Some("ok".to_string()),
                text_data: Some("late ok output".to_string()),
                ..Default::default()
            });
        }
        let entries = step_entries(&snapshot, 10);
        assert!(entries[0].contains("[fail]"));
        assert!(entries.iter().any(|entry| entry.contains("late ok output")));
        assert!(
            !entries
                .iter()
                .any(|entry| entry.contains("early ok output"))
        );
    }

    #[test]
    fn evidence_sizing_scales_with_window() {
        let small = evidence_sizing(1280.0, 800.0);
        let large = evidence_sizing(1920.0, 1080.0);
        assert!(large.panel_height > small.panel_height * 1.3);
        assert!(large.image_max_width > small.image_max_width * 1.3);
        assert!(large.image_max_height > small.image_max_height * 1.3);
        let tiny = evidence_sizing(100.0, 100.0);
        assert!(tiny.panel_height >= 180.0);
        assert!(tiny.image_max_width >= 80.0);
        assert!(tiny.image_max_height >= 80.0);
    }

    #[test]
    fn needle_area_kind_and_rect_follow_snapshot_data() {
        let match_area = NeedleArea {
            kind: None,
            x: Some(100.0),
            y: Some(200.0),
            w: Some(200.0),
            h: Some(100.0),
            similarity: Some(98.0),
            result: Some("ok".to_string()),
        };
        assert_eq!(needle_area_kind(&match_area), NeedleAreaKind::Match);
        assert_eq!(
            needle_area_rect(&match_area, (1000, 500)),
            Some((0.1, 0.4, 0.2, 0.2))
        );
        let failed = NeedleArea {
            kind: None,
            result: Some("fail".to_string()),
            ..match_area.clone()
        };
        assert_eq!(needle_area_kind(&failed), NeedleAreaKind::Exclude);
        let exclude = NeedleArea {
            kind: Some("exclude".to_string()),
            result: Some("ok".to_string()),
            ..match_area.clone()
        };
        assert_eq!(needle_area_kind(&exclude), NeedleAreaKind::Exclude);
        let explicit_match = NeedleArea {
            kind: Some("match".to_string()),
            result: None,
            ..match_area.clone()
        };
        assert_eq!(needle_area_kind(&explicit_match), NeedleAreaKind::Match);
        let unknown_kind = NeedleArea {
            kind: Some("ocr".to_string()),
            result: Some("ok".to_string()),
            ..match_area.clone()
        };
        assert_eq!(needle_area_kind(&unknown_kind), NeedleAreaKind::Match);
        let clipped = NeedleArea {
            x: Some(900.0),
            y: Some(450.0),
            w: Some(500.0),
            h: Some(200.0),
            ..match_area.clone()
        };
        assert_eq!(
            needle_area_rect(&clipped, (1000, 500)),
            Some((0.9, 0.9, 0.1, 0.1))
        );
        let outside = NeedleArea {
            x: Some(2000.0),
            y: Some(0.0),
            w: Some(10.0),
            h: Some(10.0),
            ..match_area.clone()
        };
        assert_eq!(needle_area_rect(&outside, (1000, 500)), None);
        let zero = NeedleArea {
            w: Some(0.0),
            ..match_area.clone()
        };
        assert_eq!(needle_area_rect(&zero, (1000, 500)), None);
        let missing = NeedleArea {
            x: None,
            ..match_area
        };
        assert_eq!(needle_area_rect(&missing, (1000, 500)), None);
        assert_eq!(needle_area_rect(&missing, (0, 0)), None);
    }

    #[test]
    fn areas_for_screenshot_returns_step_areas() {
        let mut snapshot = sample_snapshot();
        if let Some(detail) = snapshot
            .failing_modules
            .first_mut()
            .and_then(|module| module.details.first_mut())
        {
            detail.area = vec![NeedleArea {
                kind: None,
                x: Some(10.0),
                y: Some(20.0),
                w: Some(30.0),
                h: Some(40.0),
                similarity: Some(100.0),
                result: Some("ok".to_string()),
            }];
        }
        assert_eq!(areas_for_screenshot(&snapshot, 1).len(), 1);
        assert!(areas_for_screenshot(&snapshot, 0).is_empty());
        assert!(areas_for_screenshot(&snapshot, 99).is_empty());
    }

    #[test]
    fn needle_follows_owning_step_per_screenshot() {
        let mut snapshot = sample_snapshot();
        if let Some(module) = snapshot.failing_modules.first_mut() {
            module.details = vec![
                ocr_core::StepDetail {
                    screenshot_file: Some("screenshots/boot-1.png".to_string()),
                    needle_image_file: Some("needles/a.png".to_string()),
                    ..Default::default()
                },
                ocr_core::StepDetail {
                    screenshot_file: Some("screenshots/boot-2.png".to_string()),
                    needle_image_file: Some("needles/boot.png".to_string()),
                    ..Default::default()
                },
            ];
        }
        assert_eq!(needle_for_screenshot(&snapshot, 0), Some(0));
        assert_eq!(needle_for_screenshot(&snapshot, 1), Some(1));
        if let Some(module) = snapshot.failing_modules.first_mut() {
            module.details[0].needle_image_file = None;
        }
        assert_eq!(needle_for_screenshot(&snapshot, 0), None);
        assert_eq!(needle_for_screenshot(&snapshot, 1), Some(1));
        assert_eq!(needle_for_screenshot(&snapshot, 9), Some(1));
    }
}
