use std::path::PathBuf;

use clap::Subcommand;

#[derive(Subcommand)]
pub enum Commands {
    /// Install Packages
    Install {
        /// Automatically answer yes to prompts for packages without VIYOs compatibility
        #[arg(short = 'y', long = "yes")]
        yes: bool,
        /// Show contribution details, draft runit-rs YAML, and GitHub issue prompt
        #[arg(short = 'c', long = "contrib")]
        contrib: bool,
        /// Allow executing setup.sh scripts without interactive confirmation (use with caution)
        #[arg(long = "allow-setup")]
        allow_setup: bool,
        units: Vec<String>,
    },
    /// Uninstall Packages
    Uninstall { units: Vec<String> },
    /// Convert a systemd .service unit file into runit-rs YAML
    Convert {
        /// Path to the systemd .service file
        file: PathBuf,
        /// Optional output path for the generated YAML (prints to stdout if omitted)
        #[arg(short = 'o', long = "output")]
        output: Option<PathBuf>,
        /// Extra drop-in override directories (*.conf) to apply
        #[arg(long = "drop-in")]
        drop_in: Vec<PathBuf>,
    },
    /// Validate runit-rs service YAML file(s) in a directory or path
    Validate {
        /// Path to a directory or single YAML file to validate
        path: PathBuf,
    },
}
