use std::fs;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use ocr_core::{
    AuditedDataset, Error, FetchOptions, OpenQaClient, export_agreed_judgments, fetch_snapshots,
    load_judgments,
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
}

#[derive(Debug, Args)]
pub struct FetchArgs {
    #[arg(long, default_value = "https://openqa.opensuse.org")]
    pub host: String,
    #[arg(long, default_value = "./data")]
    pub data: PathBuf,
    #[arg(long, default_value_t = 50)]
    pub limit: usize,
    #[arg(long)]
    pub group: Option<u64>,
}

#[derive(Debug, Args)]
pub struct ExportArgs {
    #[arg(long, default_value = "./data/judgments.jsonl")]
    pub judgments: PathBuf,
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
    }
}

pub fn run_fetch(args: &FetchArgs) -> Result<(), Error> {
    let client = OpenQaClient::new(&args.host)?;
    let options = FetchOptions {
        limit: args.limit,
        group_id: args.group,
        ..FetchOptions::default()
    };
    let summary = fetch_snapshots(&client, &args.data, &options)?;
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
    let judgments = load_judgments(&args.judgments)?;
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
}
