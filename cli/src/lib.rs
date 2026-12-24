use std::fs;
use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand};
use ocr_core::{
    ApiCredentials, AuditedDataset, CommentIds, Error, FetchOptions, OpenQaClient, PostOptions,
    PostTransport, Poster, comments_sidecar_path, default_data_dir, existing_judgment_posts,
    export_agreed_judgments, export_audio, fetch_snapshots, load_judgments, refresh_snapshots,
    resolve_data_dir, resolve_judgments_path,
};

#[derive(Debug, Parser)]
#[command(
    name = "control-room",
    version,
    about = "openQA Control Room data tooling"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Fetch(FetchArgs),
    Export(ExportArgs),
    Audio(AudioArgs),
    Post(PostArgs),
}

#[derive(Debug, Args)]
pub struct PostArgs {
    #[arg(long)]
    pub host: String,
    #[arg(
        long,
        help = "Judgments file (default: judgments.jsonl in the snapshot directory)"
    )]
    pub judgments: Option<PathBuf>,
    #[arg(long)]
    pub job: Option<u64>,
    #[arg(long)]
    pub dry_run: bool,
    #[arg(long, value_parser = parse_transport)]
    pub transport: Option<PostTransport>,
}

fn parse_transport(value: &str) -> Result<PostTransport, String> {
    value.parse()
}

#[derive(Debug, Args)]
pub struct AudioArgs {
    #[arg(long, default_value = "./audio")]
    pub out: PathBuf,
}

#[derive(Debug, Args)]
pub struct FetchArgs {
    #[arg(long, default_value = "https://openqa.opensuse.org")]
    pub host: String,
    #[arg(
        long,
        help = "Snapshot directory (default: ./data if present, otherwise $XDG_DATA_HOME/openqa-control-room)"
    )]
    pub data: Option<PathBuf>,
    #[arg(long, default_value_t = 50)]
    pub limit: usize,
    #[arg(long)]
    pub group: Option<u64>,
    #[arg(long)]
    pub refresh: bool,
    #[arg(long)]
    pub job: Option<u64>,
}

#[derive(Debug, Args)]
pub struct ExportArgs {
    #[arg(
        long,
        help = "Judgments file (default: judgments.jsonl in the snapshot directory)"
    )]
    pub judgments: Option<PathBuf>,
    #[arg(long)]
    pub audited: Option<PathBuf>,
    #[arg(long)]
    pub maintainer: Option<String>,
    #[arg(long)]
    pub output: Option<PathBuf>,
}

fn run_command(command: Command) -> Result<(), Error> {
    match command {
        Command::Fetch(args) => run_fetch(&args),
        Command::Export(args) => run_export(&args),
        Command::Audio(args) => run_audio(&args),
        Command::Post(args) => run_post(&args),
    }
}

fn apply_client_conf(client: OpenQaClient, path: &Path) -> OpenQaClient {
    match ApiCredentials::from_client_conf(path, client.host()) {
        Ok(credentials) => client.with_credentials(credentials),
        Err(_) => client,
    }
}

pub fn run_fetch(args: &FetchArgs) -> Result<(), Error> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let client = apply_client_conf(
        OpenQaClient::new(&args.host)?,
        &home.join(".config/openqa/client.conf"),
    );
    let data_dir = resolve_data_dir(args.data.as_deref());
    let summary = if args.refresh || args.job.is_some() {
        refresh_snapshots(&client, &data_dir, args.job)?
    } else {
        let options = FetchOptions {
            limit: args.limit,
            group_id: args.group,
            ..FetchOptions::default()
        };
        fetch_snapshots(&client, &data_dir, &options)?
    };
    print_warnings(&summary.warnings);
    eprintln!(
        "fetched {} snapshot(s) after scanning {} job(s)",
        summary.fetched, summary.scanned
    );
    Ok(())
}

fn print_warnings(warnings: &[String]) {
    for warning in warnings {
        eprintln!("{warning}");
    }
}

pub fn run_export(args: &ExportArgs) -> Result<(), Error> {
    let judgments_path = resolve_judgments_path(args.judgments.as_deref(), &default_data_dir());
    let judgments = load_judgments(&judgments_path)?;
    let audited = match &args.audited {
        Some(path) => Some(AuditedDataset::from_path(path)?),
        None => None,
    };
    let result = export_agreed_judgments(&judgments, audited.as_ref(), args.maintainer.as_deref())?;
    for conflict in &result.conflicts {
        eprintln!("conflict: {conflict}");
    }
    let mut output = String::new();
    for row in &result.rows {
        output.push_str(&serde_json::to_string(row)?);
        output.push('\n');
    }
    match &args.output {
        Some(path) => fs::write(path, output)?,
        None => print!("{output}"),
    }
    Ok(())
}

pub fn run_audio(args: &AudioArgs) -> Result<(), Error> {
    let exports = export_audio(&args.out)?;
    for export in exports {
        println!(
            "{}: peak={:.4} rms={:.4} duration={:.2}s file={}",
            export.name,
            export.levels.peak,
            export.levels.rms,
            export.levels.duration_seconds,
            export.path.display()
        );
    }
    Ok(())
}

pub fn run_post(args: &PostArgs) -> Result<(), Error> {
    let mut options = PostOptions::for_host(&args.host)?;
    options.transport = args.transport;
    run_post_with_options(args, &options)
}

pub fn run_post_with_options(args: &PostArgs, options: &PostOptions) -> Result<(), Error> {
    let judgments_path = resolve_judgments_path(args.judgments.as_deref(), &default_data_dir());
    let judgments = load_judgments(&judgments_path)?;
    let host = args.host.trim().trim_end_matches('/');
    let sidecar = comments_sidecar_path(&judgments_path);
    let ids = if args.dry_run {
        CommentIds::default()
    } else {
        CommentIds::load(&sidecar).map_err(Error::InvalidInput)?
    };
    let posts = existing_judgment_posts(&judgments, args.job, host, &ids);
    if args.dry_run {
        for post in &posts {
            println!("{}", post.text);
        }
        return Ok(());
    }
    let poster = Poster::new(options.clone());
    let mut ids = ids;
    for post in posts {
        let posted = poster.post_text(post.job_id, &post.text, post.existing_id)?;
        ids.set(host, &post.player, post.job_id, posted.id);
        ids.save(&sidecar).map_err(Error::InvalidInput)?;
        eprintln!(
            "{} comment {} on {} for job #{} ({})",
            if posted.updated { "Updated" } else { "Posted" },
            posted.id,
            host,
            post.job_id,
            post.player
        );
    }
    Ok(())
}

pub fn run_cli(args: Vec<String>) -> Result<(), String> {
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) => {
            let code = error.exit_code();
            if code == 0 {
                print!("{error}");
                return Ok(());
            }
            return Err(error.to_string());
        }
    };
    run_command(cli.command).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_fetch_warnings() {
        print_warnings(&["warning one".to_string(), "warning two".to_string()]);
    }

    #[test]
    fn applies_credentials_from_client_conf_when_available() {
        let dir = tempfile::tempdir().expect("tempdir");
        let conf = dir.path().join("client.conf");
        fs::write(&conf, "[127.0.0.1:1]\nkey = k\nsecret = s\n").expect("write");
        let host = "http://127.0.0.1:1";
        let basic = OpenQaClient::new(host).expect("client");
        let with_conf = apply_client_conf(OpenQaClient::new(host).expect("client"), &conf);
        let missing = apply_client_conf(
            OpenQaClient::new(host).expect("client"),
            &dir.path().join("absent.conf"),
        );
        let _ = (basic, with_conf, missing);
    }
}
