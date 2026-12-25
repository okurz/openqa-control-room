use std::path::PathBuf;

use clap::{Parser, ValueEnum};
use ocr_core::PostTransport;

use crate::fire::{DEFAULT_ESCALATE_AFTER, FireStyle};

fn parse_transport(input: &str) -> Result<PostTransport, String> {
    input.parse()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ViewKind {
    Room,
    Inspect,
    Question,
    Reveal,
    Complete,
    Marked,
    Needle,
    Dossier,
    AutoPostPrompt,
}

pub fn parse_window_size(input: &str) -> Result<(u32, u32), String> {
    let normalized = input.trim().to_ascii_lowercase();
    let (width, height) = normalized
        .split_once('x')
        .ok_or_else(|| format!("window size must look like WIDTHxHEIGHT, got {input:?}"))?;
    let width: u32 = width
        .parse()
        .map_err(|_| format!("invalid window width in {input:?}"))?;
    let height: u32 = height
        .parse()
        .map_err(|_| format!("invalid window height in {input:?}"))?;
    if width < 320 || height < 240 {
        return Err(format!("window size {width}x{height} is too small"));
    }
    Ok((width, height))
}

pub fn parse_seconds(input: &str) -> Result<f32, String> {
    let value: f32 = input
        .trim()
        .parse()
        .map_err(|_| format!("seconds must be a number, got {input:?}"))?;
    if !value.is_finite() || value < 0.0 {
        return Err(format!(
            "seconds must be a finite non-negative number, got {input:?}"
        ));
    }
    Ok(value)
}

#[derive(Debug, Parser, Clone)]
#[command(
    name = "control-room-game",
    about = "openQA Control Room 3D judging game"
)]
pub struct Args {
    #[arg(
        long,
        help = "Snapshot directory (default: ./data if present, otherwise $XDG_DATA_HOME/openqa-control-room)"
    )]
    pub data: Option<PathBuf>,
    #[arg(
        long,
        help = "Judgments file (default: judgments.jsonl in the snapshot directory)"
    )]
    pub judgments: Option<PathBuf>,
    #[arg(long)]
    pub player: Option<String>,
    #[arg(long, default_value = "https://openqa.opensuse.org")]
    pub host: String,
    #[arg(long)]
    pub post_host: Option<String>,
    #[arg(
        long = "auto-post",
        help = "Automatically post each newly completed judgment to this host and skip the first-judgment prompt"
    )]
    pub auto_post: Option<String>,
    #[arg(long, value_parser = parse_transport)]
    pub transport: Option<PostTransport>,
    #[arg(long)]
    pub screenshot: Option<PathBuf>,
    #[arg(long)]
    pub record: Option<PathBuf>,
    #[arg(long)]
    pub benchmark: Option<f32>,
    #[arg(long, value_enum, default_value_t = ViewKind::Room)]
    pub view: ViewKind,
    #[arg(long)]
    pub job: Option<u64>,
    #[arg(long)]
    pub module: Option<String>,
    #[arg(long)]
    pub step: Option<usize>,
    #[arg(long = "import")]
    pub import: Vec<PathBuf>,
    #[arg(long)]
    pub demo: bool,
    #[arg(long, value_enum, default_value_t = FireStyle::Escalate)]
    pub fire: FireStyle,
    #[arg(
        long = "escalate-after",
        default_value_t = DEFAULT_ESCALATE_AFTER,
        value_parser = parse_seconds
    )]
    pub escalate_after: f32,
    #[arg(long, default_value = "1280x800", value_parser = parse_window_size)]
    pub window: (u32, u32),
}

#[derive(Debug, Clone, Resource)]
pub struct Config {
    pub data_dir: PathBuf,
    pub judgments_path: PathBuf,
    pub host: String,
    pub post_host: Option<String>,
    pub auto_post_host: Option<String>,
    pub transport: Option<PostTransport>,
    pub view: ViewKind,
    pub job: Option<u64>,
    pub module: Option<String>,
    pub step: Option<usize>,
    pub import_paths: Vec<PathBuf>,
    pub screenshot: Option<PathBuf>,
    pub record_dir: Option<PathBuf>,
    pub benchmark_seconds: Option<f32>,
    pub fire_style: FireStyle,
    pub escalate_after: f32,
    pub player: String,
    pub persist: bool,
    pub interactive: bool,
}

impl Config {
    pub fn from_args(args: &Args, player: String) -> Self {
        let screenshot_mode = args.screenshot.is_some();
        let data_dir = ocr_core::resolve_data_dir(args.data.as_deref());
        let judgments_path = ocr_core::resolve_judgments_path(args.judgments.as_deref(), &data_dir);
        Self {
            data_dir,
            judgments_path,
            host: args.host.clone(),
            post_host: args.post_host.clone(),
            auto_post_host: args.auto_post.clone(),
            transport: args.transport,
            view: args.view,
            job: args.job,
            module: args.module.clone(),
            step: args.step,
            import_paths: args.import.clone(),
            screenshot: args.screenshot.clone(),
            record_dir: args.record.clone(),
            benchmark_seconds: args.benchmark,
            fire_style: args.fire,
            escalate_after: args.escalate_after.max(0.0),
            player: if args.record.is_some() {
                "Demo Agent".to_string()
            } else {
                player
            },
            persist: !screenshot_mode && args.record.is_none() && !args.demo,
            interactive: !screenshot_mode,
        }
    }

    pub fn screenshot_mode(&self) -> bool {
        self.screenshot.is_some()
    }

    pub fn record_mode(&self) -> bool {
        self.record_dir.is_some()
    }

    pub fn silent_audio(&self) -> bool {
        self.screenshot_mode() || self.record_mode() || self.benchmark_seconds.is_some()
    }

    pub fn posting_allowed(&self) -> bool {
        self.persist
            && self.interactive
            && self.screenshot.is_none()
            && self.record_dir.is_none()
            && self.benchmark_seconds.is_none()
    }
}

use bevy::prelude::Resource;

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Args {
        Args::try_parse_from(args).expect("parse")
    }

    #[test]
    fn defaults_match_plan() {
        let args = parse(&["control-room-game"]);
        assert_eq!(args.data, None);
        assert_eq!(args.judgments, None);
        assert_eq!(args.host, "https://openqa.opensuse.org");
        assert_eq!(args.view, ViewKind::Room);
        assert_eq!(args.post_host, None);
        assert_eq!(args.module, None);
        assert_eq!(args.step, None);
        assert!(args.import.is_empty());
        assert_eq!(args.benchmark, None);
        assert_eq!(args.window, (1280, 800));
        assert!(!args.demo);
        assert_eq!(args.fire, FireStyle::Escalate);
        assert_eq!(args.escalate_after, 420.0);
        let config = Config::from_args(&args, "alice".to_string());
        assert_eq!(config.data_dir, ocr_core::default_data_dir());
        assert_eq!(
            config.judgments_path,
            config.data_dir.join("judgments.jsonl")
        );
        assert!(config.persist);
        assert!(config.interactive);
        assert!(!config.screenshot_mode());
        assert!(!config.silent_audio());
        assert_eq!(config.fire_style, FireStyle::Escalate);
        assert_eq!(config.escalate_after, 420.0);
    }

    #[test]
    fn parses_fire_style_and_escalation_options() {
        for (name, expected) in [
            ("sparkles", FireStyle::Sparkles),
            ("flames", FireStyle::Flames),
            ("escalate", FireStyle::Escalate),
        ] {
            let args = parse(&["control-room-game", "--fire", name]);
            assert_eq!(args.fire, expected);
            let config = Config::from_args(&args, "alice".to_string());
            assert_eq!(config.fire_style, expected);
        }
        let args = parse(&[
            "control-room-game",
            "--fire",
            "sparkles",
            "--escalate-after",
            "3.5",
        ]);
        assert_eq!(args.escalate_after, 3.5);
        let config = Config::from_args(&args, "alice".to_string());
        assert_eq!(config.fire_style, FireStyle::Sparkles);
        assert_eq!(config.escalate_after, 3.5);
        assert!(parse_seconds("0").is_ok());
        assert!(parse_seconds("12.5").is_ok());
        assert!(parse_seconds("-1").is_err());
        assert!(parse_seconds("nan").is_err());
        assert!(parse_seconds("abc").is_err());
        assert!(Args::try_parse_from(["control-room-game", "--fire", "bogus"]).is_err());
        assert!(Args::try_parse_from(["control-room-game", "--escalate-after", "-2"]).is_err());
    }

    #[test]
    fn parses_auto_post_and_transport_options() {
        let args = parse(&[
            "control-room-game",
            "--auto-post",
            "http://localhost:9999",
            "--transport",
            "curl",
        ]);
        assert_eq!(args.auto_post.as_deref(), Some("http://localhost:9999"));
        let config = Config::from_args(&args, "alice".to_string());
        assert_eq!(
            config.auto_post_host.as_deref(),
            Some("http://localhost:9999")
        );
        assert_eq!(config.transport, Some(ocr_core::PostTransport::Curl));
        let openqa_cli = parse(&["control-room-game", "--transport", "openqa-cli"]);
        assert_eq!(
            Config::from_args(&openqa_cli, "alice".to_string()).transport,
            Some(ocr_core::PostTransport::OpenQaCli)
        );
        let builtin = parse(&["control-room-game", "--transport", "builtin"]);
        assert_eq!(
            Config::from_args(&builtin, "alice".to_string()).transport,
            Some(ocr_core::PostTransport::Builtin)
        );
        assert!(Args::try_parse_from(["control-room-game", "--transport", "bogus"]).is_err());
        let benchmark = parse(&["control-room-game", "--benchmark", "1"]);
        assert!(!Config::from_args(&benchmark, "alice".to_string()).posting_allowed());
    }

    #[test]
    fn resolves_explicit_data_and_judgments_paths() {
        let args = parse(&["control-room-game", "--data", "/tmp/snapshots"]);
        let config = Config::from_args(&args, "alice".to_string());
        assert_eq!(config.data_dir, PathBuf::from("/tmp/snapshots"));
        assert_eq!(
            config.judgments_path,
            PathBuf::from("/tmp/snapshots/judgments.jsonl")
        );
        let specialized = parse(&[
            "control-room-game",
            "--data",
            "/tmp/snapshots",
            "--judgments",
            "/tmp/elsewhere/judgments.jsonl",
        ]);
        let config = Config::from_args(&specialized, "alice".to_string());
        assert_eq!(config.data_dir, PathBuf::from("/tmp/snapshots"));
        assert_eq!(
            config.judgments_path,
            PathBuf::from("/tmp/elsewhere/judgments.jsonl")
        );
    }

    #[test]
    fn screenshot_and_demo_modes_disable_persistence() {
        let shot = parse(&[
            "control-room-game",
            "--screenshot",
            "/tmp/out.png",
            "--view",
            "reveal",
            "--job",
            "6425244",
        ]);
        let config = Config::from_args(&shot, "alice".to_string());
        assert!(config.screenshot_mode());
        assert!(!config.persist);
        assert!(!config.interactive);
        assert_eq!(config.view, ViewKind::Reveal);
        let complete = parse(&[
            "control-room-game",
            "--screenshot",
            "/tmp/out.png",
            "--view",
            "complete",
        ]);
        assert_eq!(
            Config::from_args(&complete, "alice".to_string()).view,
            ViewKind::Complete
        );
        let marked = parse(&[
            "control-room-game",
            "--screenshot",
            "/tmp/out.png",
            "--view",
            "marked",
        ]);
        assert_eq!(
            Config::from_args(&marked, "alice".to_string()).view,
            ViewKind::Marked
        );
        assert_eq!(config.job, Some(6425244));
        let sized = parse(&["control-room-game", "--window", "1920X1080"]);
        assert_eq!(sized.window, (1920, 1080));
        assert!(parse_window_size("800x600").is_ok());
        assert!(parse_window_size("800").is_err());
        assert!(parse_window_size("ax600").is_err());
        assert!(parse_window_size("800xb").is_err());
        assert!(parse_window_size("100x100").is_err());
        let needle = parse(&[
            "control-room-game",
            "--screenshot",
            "/tmp/out.png",
            "--view",
            "needle",
        ]);
        assert_eq!(
            Config::from_args(&needle, "alice".to_string()).view,
            ViewKind::Needle
        );
        let demo = parse(&["control-room-game", "--demo"]);
        let config = Config::from_args(&demo, "alice".to_string());
        assert!(!config.persist);
        assert!(config.interactive);
    }

    #[test]
    fn record_mode_uses_demo_player_and_disables_persistence() {
        let args = parse(&[
            "control-room-game",
            "--record",
            "/tmp/frames",
            "--player",
            "real-user",
        ]);
        let config = Config::from_args(&args, "real-user".to_string());
        assert!(config.record_mode());
        assert_eq!(config.player, "Demo Agent");
        assert!(!config.persist);
        assert!(config.interactive);
        assert!(config.silent_audio());
        assert_eq!(config.record_dir, Some(PathBuf::from("/tmp/frames")));
    }

    #[test]
    fn parses_screenshot_module_and_step_selectors() {
        let args = parse(&[
            "control-room-game",
            "--screenshot",
            "/tmp/out.png",
            "--view",
            "needle",
            "--job",
            "6425326",
            "--module",
            "resolve_dependency_issues",
            "--step",
            "1",
        ]);
        assert_eq!(args.module.as_deref(), Some("resolve_dependency_issues"));
        assert_eq!(args.step, Some(1));
        let config = Config::from_args(&args, "alice".to_string());
        assert_eq!(config.module.as_deref(), Some("resolve_dependency_issues"));
        assert_eq!(config.step, Some(1));
        let with_import = parse(&[
            "control-room-game",
            "--import",
            "/tmp/other.jsonl",
            "--view",
            "dossier",
        ]);
        assert_eq!(with_import.import, vec![PathBuf::from("/tmp/other.jsonl")]);
        assert_eq!(
            Config::from_args(&with_import, "alice".to_string()).view,
            ViewKind::Dossier
        );
        assert_eq!(
            Config::from_args(&with_import, "alice".to_string()).import_paths,
            vec![PathBuf::from("/tmp/other.jsonl")]
        );
    }
}
