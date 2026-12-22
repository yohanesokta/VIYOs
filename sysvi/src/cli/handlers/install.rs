use crate::cli::parse_packages::parse_yaml;
pub fn install(
    units: Vec<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Runtime::new()?;
    for unit in units {
        let yaml = runtime.block_on(parse_yaml(unit.clone()));
        if (yaml) {
            println!("{} can installing using VI", unit);
        } else {
            println!("{} cannot be installing using VI", unit);
        }
    }
    Ok(())
}