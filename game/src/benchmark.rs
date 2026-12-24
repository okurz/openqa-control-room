use bevy::prelude::*;

use crate::cli::Config;

#[derive(Resource, Default)]
pub struct BenchmarkState {
    start: Option<f32>,
    frames: u64,
    total: f32,
    max: f32,
    min: f32,
    done: bool,
}

impl BenchmarkState {
    pub fn record(&mut self, delta: f32) {
        if self.frames == 0 || delta < self.min {
            self.min = delta;
        }
        if delta > self.max {
            self.max = delta;
        }
        self.frames += 1;
        self.total += delta;
    }

    pub fn summary(&self) -> (u64, f32, f32) {
        let average = self.total / self.frames.max(1) as f32;
        let fps = 1.0 / average.max(f32::EPSILON);
        (self.frames, average * 1000.0, fps)
    }

    pub fn max_ms(&self) -> f32 {
        self.max * 1000.0
    }

    pub fn min_ms(&self) -> f32 {
        self.min * 1000.0
    }
}

pub fn run_benchmark(
    time: Res<Time>,
    config: Res<Config>,
    mut bench: ResMut<BenchmarkState>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(seconds) = config.benchmark_seconds else {
        return;
    };
    if bench.done {
        return;
    }
    let start = *bench.start.get_or_insert(time.elapsed_secs());
    let elapsed = time.elapsed_secs() - start;
    if elapsed >= 1.0 && elapsed < 1.0 + seconds {
        bench.record(time.delta_secs());
    }
    if elapsed >= 1.0 + seconds {
        bench.done = true;
        let (frames, average_ms, fps) = bench.summary();
        eprintln!(
            "benchmark: frames={frames} avg_frame_ms={average_ms:.3} fps={fps:.1} max_frame_ms={:.3} min_frame_ms={:.3}",
            bench.max_ms(),
            bench.min_ms()
        );
        exit.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn benchmark_summary_reports_average_and_bounds() {
        let mut bench = BenchmarkState::default();
        bench.record(0.010);
        bench.record(0.020);
        bench.record(0.015);
        let (frames, average_ms, fps) = bench.summary();
        assert_eq!(frames, 3);
        assert!((average_ms - 15.0).abs() < 0.01);
        assert!((fps - 66.666).abs() < 0.1);
        assert!((bench.max_ms() - 20.0).abs() < 0.01);
        assert!((bench.min_ms() - 10.0).abs() < 0.01);
    }
}
