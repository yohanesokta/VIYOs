use clap::Parser;
use sysvi::cli::{Cli, execute};
fn main() {
    // let name = "nginx";
    // let domain_package = "octaoss.github.io";
    // // nantinya url misal nginx : https://octaoss.github.io/vi-package/packages/n/nginx/nginx.yaml
    // let url_generate_scripts = format!("https://{}/vi-package/packages/{}/{}/{}",domain_package, name.chars().nth(0).unwrap(), name, format!("{}.yaml",name));
    // println!("{}", url_generate_scripts);

    let cli = Cli::parse();

    if !is_root() {
        eprintln!("[vi] Peringatan: perintah ini harus dijalankan sebagai root (contoh: sudo vi ...).");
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
