use ocr_core::{NeedleArea, Snapshot, StepDetail, TimelineModule};

use super::text::wrap_text;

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
    if let Some(source) = serial_log_source(snapshot) {
        sources.push(source);
    }
    sources
}

pub fn serial_log_source(snapshot: &Snapshot) -> Option<LogSource> {
    let text = snapshot.serial_log_excerpt.as_deref()?;
    if text.trim().is_empty() {
        return None;
    }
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
    Some(LogSource {
        label,
        file,
        start_line: start,
        lines: text.lines().map(ToString::to_string).collect(),
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimelineStep {
    pub module_index: usize,
    pub step_index: usize,
    pub module_name: String,
    pub detail: StepDetail,
    pub screenshot_index: Option<usize>,
    pub needle_index: Option<usize>,
}

pub fn timeline_modules(snapshot: &Snapshot) -> Vec<TimelineModule> {
    if !snapshot.timeline.is_empty() {
        return snapshot.timeline.clone();
    }
    snapshot
        .failing_modules
        .iter()
        .enumerate()
        .map(|(index, module)| {
            let log_end_line = module.autoinst_log_start_line.map(|start| {
                let lines = module
                    .autoinst_log_excerpt
                    .as_deref()
                    .map(|text| text.lines().count() as u32)
                    .unwrap_or(1)
                    .saturating_sub(1);
                start.saturating_add(lines)
            });
            TimelineModule {
                name: module.name.clone(),
                category: module.category.clone(),
                result: module.result.clone(),
                steps: module.details.clone(),
                log_start_line: module.autoinst_log_start_line,
                log_end_line: if index == 0 { log_end_line } else { None },
            }
        })
        .collect()
}

pub fn timeline_steps(snapshot: &Snapshot) -> Vec<TimelineStep> {
    let mut steps = Vec::new();
    for (module_index, module) in timeline_modules(snapshot).iter().enumerate() {
        for (step_index, detail) in module.steps.iter().enumerate() {
            let screenshot_index = detail
                .screenshot_file
                .as_deref()
                .and_then(|file| snapshot.screenshots.iter().position(|item| item == file));
            let needle_index = detail
                .needle_image_file
                .as_deref()
                .and_then(|file| snapshot.needle_images.iter().position(|item| item == file));
            steps.push(TimelineStep {
                module_index,
                step_index,
                module_name: module.name.clone(),
                detail: detail.clone(),
                screenshot_index,
                needle_index,
            });
        }
    }
    steps
}

pub fn is_failing_step_result(result: &str) -> bool {
    matches!(result, "fail" | "failed" | "softfail" | "softfailed")
}

pub fn first_failed_step_index(steps: &[TimelineStep]) -> usize {
    steps
        .iter()
        .position(|step| {
            step.detail
                .result
                .as_deref()
                .is_some_and(is_failing_step_result)
        })
        .unwrap_or(0)
}

pub fn step_entries(snapshot: &Snapshot) -> Vec<String> {
    timeline_steps(snapshot)
        .into_iter()
        .map(|step| {
            let detail = &step.detail;
            let result = detail.result.as_deref().unwrap_or("");
            let text = detail
                .text_data
                .as_deref()
                .filter(|value| !value.trim().is_empty())
                .or(detail.text.as_deref())
                .unwrap_or("")
                .trim();
            let title = detail
                .display_title
                .as_deref()
                .or(detail.title.as_deref())
                .unwrap_or(step.module_name.as_str());
            let number = detail
                .num
                .map(|num| num.to_string())
                .unwrap_or_else(|| "?".to_string());
            let mut block = format!("{}: #{number} [{result}] {title}", step.module_name);
            if !text.is_empty() {
                block.push('\n');
                block.push_str(text);
            }
            block
        })
        .collect()
}

pub fn log_line_heights(
    lines: &[String],
    wrap_chars: usize,
    line_height: f32,
    gap: f32,
) -> Vec<f32> {
    lines
        .iter()
        .map(|line| {
            let rows = wrap_text(line, wrap_chars).len().max(1);
            rows as f32 * line_height + gap
        })
        .collect()
}

pub fn visible_log_lines(
    heights: &[f32],
    scroll: f32,
    viewport: f32,
    buffer: usize,
) -> (usize, usize) {
    if heights.is_empty() {
        return (0, 0);
    }
    let scroll = scroll.max(0.0);
    let mut start = heights.len() - 1;
    let mut y = 0.0;
    for (index, height) in heights.iter().enumerate() {
        if y + height > scroll {
            start = index;
            break;
        }
        y += height;
    }
    let mut end = start;
    while end < heights.len() && y < scroll + viewport.max(1.0) {
        y += heights[end];
        end += 1;
    }
    let end = end.max(start + 1).min(heights.len());
    (
        start.saturating_sub(buffer),
        (end + buffer).min(heights.len()),
    )
}

pub fn log_scroll_for_line(heights: &[f32], line_index: usize) -> f32 {
    heights
        .iter()
        .take(line_index.min(heights.len()))
        .sum::<f32>()
}

pub fn failing_screenshot_index(snapshot: &Snapshot) -> Option<usize> {
    if snapshot.screenshots.is_empty() {
        return None;
    }
    for module in timeline_modules(snapshot).iter() {
        for detail in module.steps.iter().rev() {
            if detail.result.as_deref().is_some_and(is_failing_step_result)
                && let Some(file) = detail.screenshot_file.as_deref()
                && let Some(index) = snapshot.screenshots.iter().position(|item| item == file)
            {
                return Some(index);
            }
        }
    }
    for module in timeline_modules(snapshot).iter() {
        for detail in module.steps.iter().rev() {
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
        image_max_height: (panel_height - 150.0).max(80.0),
    }
}

pub const CONTROL_BUTTON_LABELS: [&str; 5] = [
    "Prev step [←]",
    "Next step [→]",
    "Prev mod [[",
    "Next mod ]]",
    "Needle [N]",
];

fn wrapped_control_rows(inner_width: f32) -> usize {
    let mut rows = 1usize;
    let mut used = 0.0f32;
    for label in CONTROL_BUTTON_LABELS {
        let width = label.chars().count() as f32 * 9.2 + 26.0;
        let needed = if used > 0.0 {
            used + 8.0 + width
        } else {
            width
        };
        if used > 0.0 && needed > inner_width {
            rows += 1;
            used = width;
        } else {
            used = needed;
        }
    }
    rows
}

fn caption_lines(text: &str, chars_per_line: f32) -> usize {
    let chars = text.chars().count() as f32;
    ((chars / chars_per_line.max(1.0)).ceil() as usize).max(1)
}

pub fn evidence_controls_height(inner_width: f32, step_caption: &str, caption: &str) -> f32 {
    let inner = inner_width.max(80.0);
    let rows = wrapped_control_rows(inner) as f32;
    let rows_height = rows * 38.0 + (rows - 1.0).max(0.0) * 4.0;
    let chars_per_line = (inner / 7.3).max(1.0);
    let lines =
        caption_lines(step_caption, chars_per_line) + caption_lines(caption, chars_per_line);
    rows_height + 6.0 + lines as f32 * 16.0
}

pub fn evidence_image_max_height(
    panel_height: f32,
    inner_width: f32,
    step_caption: &str,
    caption: &str,
    cap: f32,
) -> f32 {
    let controls = evidence_controls_height(inner_width, step_caption, caption);
    (panel_height - controls - 26.0).max(16.0).min(cap)
}

pub fn step_entries_scroll_offset(
    entries: &[String],
    selected: usize,
    wrap_chars: usize,
    line_height: f32,
    gap: f32,
) -> f32 {
    let heights: Vec<f32> = entries
        .iter()
        .map(|entry| {
            let rows = wrap_text(entry, wrap_chars).len().max(1);
            rows as f32 * line_height + gap
        })
        .collect();
    log_scroll_for_line(&heights, selected.min(heights.len()))
}

pub fn areas_for_screenshot(snapshot: &Snapshot, shot_index: usize) -> Vec<NeedleArea> {
    let Some(shot) = snapshot.screenshots.get(shot_index) else {
        return Vec::new();
    };
    for module in timeline_modules(snapshot).iter() {
        for detail in &module.steps {
            if detail.screenshot_file.as_deref() == Some(shot.as_str()) {
                return detail.area.clone();
            }
        }
    }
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
        for module in timeline_modules(snapshot).iter() {
            for detail in &module.steps {
                if detail.screenshot_file.as_deref() != Some(shot.as_str()) {
                    continue;
                }
                let file = detail.needle_image_file.as_deref()?;
                return snapshot.needle_images.iter().position(|item| item == file);
            }
        }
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
