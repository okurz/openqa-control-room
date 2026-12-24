use ocr_core::{NeedleArea, Snapshot};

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
