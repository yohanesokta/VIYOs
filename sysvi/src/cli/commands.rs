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
        units: Vec<String>,
    },
    /// Uninstall Packages
    Uninstall { units: Vec<String> },
}
