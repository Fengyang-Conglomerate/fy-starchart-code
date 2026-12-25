//! Binary entry point for the `fy-starchart` CLI.

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    let cli = fy_starchart::cli::Cli::parse();
    if let Err(err) = fy_starchart::cli::run(cli) {
        eprintln!("error: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
