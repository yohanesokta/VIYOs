use crate::global::GLOBAL_DOMAIN_PACKAGES;

pub fn generate_yaml_location(name_package: String) -> String {
    format!(
        "https://{}/vi-package/packages/{}/{}/{}.yaml",
        GLOBAL_DOMAIN_PACKAGES,
        name_package.chars().nth(0).unwrap(),
        name_package,
        name_package
    )
}
pub async fn parse_yaml(name_package: String) -> bool {
    println!(
        "YAML location: {}",
        generate_yaml_location(name_package.clone())
    );
    let url_yaml_location = generate_yaml_location(name_package);

    let response = match reqwest::get(url_yaml_location).await {
        Ok(response) => response,
        Err(_) => return false,
    };

    response.status().is_success()
}
