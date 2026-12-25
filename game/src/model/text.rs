use ocr_core::EvidenceMark;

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

pub fn wrapped_rows(text: &str, max_chars: usize) -> usize {
    let limit = max_chars.max(1);
    let mut count = 0usize;
    let mut current = String::new();
    for source in text.split('\n') {
        current.clear();
        if source.is_empty() {
            count += 1;
            continue;
        }
        let mut current_len = 0usize;
        for ch in source.chars() {
            if ch == '\r' {
                continue;
            }
            if current_len == limit {
                if ch == ' ' {
                    count += 1;
                    current.clear();
                    current_len = 0;
                    continue;
                }
                if let Some(split) = current.rfind(' ') {
                    let tail = current.split_off(split + 1);
                    count += 1;
                    current = tail;
                    current_len = current.chars().count();
                } else {
                    count += 1;
                    current.clear();
                    current_len = 0;
                }
            }
            current.push(ch);
            current_len += 1;
        }
        count += 1;
    }
    count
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

fn contains_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    let haystack = haystack.as_bytes();
    let needle = needle.as_bytes();
    if needle.is_empty() {
        return true;
    }
    haystack.windows(needle.len()).any(|window| {
        window
            .iter()
            .zip(needle)
            .all(|(left, right)| left.eq_ignore_ascii_case(right))
    })
}

pub fn find_failure_line(lines: &[String]) -> Option<usize> {
    const STRONG: [&str; 5] = [
        "test died",
        "post fail hook died",
        "job tainted",
        "no candidate needle",
        "died:",
    ];
    const WEAK: [&str; 5] = ["[error]", "[warn]", "failed", "failure", "timeout"];
    let mut weak_match = None;
    for (index, line) in lines.iter().enumerate() {
        if STRONG
            .iter()
            .any(|marker| contains_ignore_ascii_case(line, marker))
        {
            return Some(index);
        }
        if weak_match.is_none()
            && WEAK
                .iter()
                .any(|marker| contains_ignore_ascii_case(line, marker))
        {
            weak_match = Some(index);
        }
    }
    weak_match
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
        let rows = wrapped_rows(line, width).max(1) as f32;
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
