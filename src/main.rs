mod commands;

use std::{path::PathBuf, process::ExitCode};

use clap::Parser;
use nihongoka_source2_kit::Repository;
use tracing::{Level, debug, error};

use crate::commands::Command;

#[derive(Parser)]
#[command(about = "Manage Source 2 localization repositories")]
struct Cli {
    #[command(subcommand)]
    command: Command,

    /// Directory containing .nihongoka.yaml.
    #[arg(long, env = "NIHONGOKA_REPO_PATH", global = true, default_value = ".")]
    repo_path: PathBuf,

    /// Enable debug logging.
    #[arg(short, long, global = true)]
    verbose: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let log_level = if cli.verbose {
        Level::DEBUG
    } else {
        Level::INFO
    };

    tracing_subscriber::fmt()
        .with_max_level(log_level)
        .with_target(false)
        .without_time()
        .with_writer(std::io::stderr)
        .init();

    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            error!("{err:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> anyhow::Result<()> {
    let repository = || {
        debug!(root = %cli.repo_path.display(), "Opening repository");
        Repository::load(cli.repo_path.clone())
    };

    match cli.command {
        Command::Build(command) => command.run(&repository()?),
        Command::Convert(command) => command.run(&repository()?),
        Command::Diff(command) => command.run(&cli.repo_path),
        Command::Diversion(command) => command.run(&repository()?),
        Command::Fetch(command) => command.run(&repository()?),
        Command::JsonToYaml(command) => command.run(),
    }
}
