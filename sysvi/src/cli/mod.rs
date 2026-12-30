pub mod commands;
use clap::Parser;
pub mod handlers;
pub mod parse_packages;

pub use commands::Commands;

#[derive(Parser)]
#[command(
    name = "vi cli package manager ",
    version = "1.0",
    about = "Helper Pacakge Manager VIYOs (OctaOSS)",
    author = "Yohanes Oktanio"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

pub fn requires_root(command: &Commands) -> bool {
    matches!(command, Commands::Install { .. } | Commands::Uninstall { .. })
}

pub fn execute(command: Commands) -> Result<(), Box<dyn std::error::Error>> {
    match command {
        Commands::Install {
            yes,
            contrib,
            allow_setup,
            units,
        } => handlers::install::install(units, yes, contrib, allow_setup),
        Commands::Uninstall { units } => handlers::uninstall::uninstall(units),
        Commands::Convert {
            file,
            output,
            drop_in,
        } => handlers::convert::convert(&file, output.as_deref(), &drop_in),
        Commands::Validate { path } => handlers::validate::validate(&path),
    }
}
