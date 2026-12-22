use clap::Parser;
use sysvi::cli::{Cli,execute};
fn main() {
    // let name = "nginx";
    // let domain_package = "octaoss.github.io";
    // // nantinya url misal nginx : https://octaoss.github.io/vi-package/packages/n/nginx/nginx.yaml
    // let url_generate_scripts = format!("https://{}/vi-package/packages/{}/{}/{}",domain_package, name.chars().nth(0).unwrap(), name, format!("{}.yaml",name));
    // println!("{}", url_generate_scripts);

    let cli = Cli::parse();

    if let Err(error) = execute(cli.command) {
        eprintln!("Error: {error}");
        std::process::exit(1);
    }
}