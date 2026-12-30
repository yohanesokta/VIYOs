use clap::Parser;
use sysvi::cli::{Cli, execute, requires_root};

fn main() {
    let cli = Cli::parse();

    if requires_root(&cli.command) && !is_root() {
        eprintln!(
            "[vi] Peringatan: perintah ini harus dijalankan sebagai root (contoh: sudo vi ...)."
        );
        std::process::exit(1);
    }

    if let Err(error) = execute(cli.command) {
        eprintln!("Error: {error}");
        std::process::exit(1);
    }
}

fn is_root() -> bool {
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
        return false;
    };
    status
        .lines()
        .find(|line| line.starts_with("Uid:"))
        .and_then(|line| line.split_whitespace().nth(2))
        .is_some_and(|euid| euid == "0")
}
