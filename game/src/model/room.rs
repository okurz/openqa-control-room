use std::collections::BTreeMap;

use ocr_core::{Judgment, ProductDefect};

use super::text::wrap_text;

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
