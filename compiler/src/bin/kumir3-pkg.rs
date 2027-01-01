use clap::Parser;
use kumir3_compiler::packages;
use std::process::ExitCode;

/// Менеджер пакетов КуМир 3
#[derive(Parser)]
#[command(name = "kumir3-pkg", version)]
struct Cli {
    #[command(subcommand)]
    action: packages::Action,
}

fn main() -> ExitCode {
    match packages::run(Cli::parse().action) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
