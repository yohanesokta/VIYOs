use clap::{Subcommand};

#[derive(Subcommand)]
pub enum Commands {
    /// Install Packages
    Install {
        units: Vec<String>,
    },
}