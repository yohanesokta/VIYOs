pub mod commands;
use clap::Parser;
pub mod handlers;
mod parse_packages;

pub use commands::Commands;

#[derive(Parser)]
#[command(
    name = "vi cli package manager ",
    version = "1.0",
    about = "Helper Pacakge Manager VIYOs (OctaOSS)",
    author = "Yohanes Oktanio",
)]

pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

pub fn execute(command: Commands) -> Result<(), Box<dyn std::error::Error>> {
    match command {
        Commands::Install { units } => handlers::install::install(units),
    }
}