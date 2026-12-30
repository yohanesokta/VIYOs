use std::collections::HashSet;
use std::fmt;

// Single source of truth: re-export config structs directly from `runit-rs`.
pub use runit_rs::r#struct::config::{
    Config as RunitServiceConfig, ExecCommand, LimitValue, LimitsConfig, ProcessConfig,
    ReadinessConfig, RestartConfig, RuntimeDirectoryConfig, ServiceConfig, ServiceType,
};

use crate::repository::PackageCompatibilityBundle;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedServiceFile {
    pub filename: String,
    pub raw_yaml: String,
    pub config: RunitServiceConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedBundle {
    pub package: String,
    pub services: Vec<ValidatedServiceFile>,
    pub setup_script: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompatibilityError {
    NoServiceDefinitions(String),
    YamlParse { filename: String, message: String },
    Validation { filename: String, message: String },
    DuplicateServiceName(String),
}

impl fmt::Display for CompatibilityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoServiceDefinitions(pkg) => {
                write!(f, "no service YAML definitions found for package '{pkg}'")
            }
            Self::YamlParse { filename, message } => {
                write!(f, "invalid YAML in '{filename}': {message}")
            }
            Self::Validation { filename, message } => {
                write!(f, "invalid runit-rs config in '{filename}': {message}")
            }
            Self::DuplicateServiceName(name) => {
                write!(f, "duplicate service name '{name}' in compatibility bundle")
            }
        }
    }
}

impl std::error::Error for CompatibilityError {}

pub fn parse_and_validate_yaml(
    filename: &str,
    raw_yaml: &str,
) -> Result<RunitServiceConfig, CompatibilityError> {
    let config: RunitServiceConfig =
        serde_yaml::from_str(raw_yaml).map_err(|e| CompatibilityError::YamlParse {
            filename: filename.to_string(),
            message: e.to_string(),
        })?;

    validate_config(filename, &config)?;
    Ok(config)
}

pub fn validate_config(
    filename: &str,
    config: &RunitServiceConfig,
) -> Result<(), CompatibilityError> {
    config
        .validate()
        .map_err(|message| CompatibilityError::Validation {
            filename: filename.to_string(),
            message,
        })
}

pub fn validate_bundle(
    bundle: &PackageCompatibilityBundle,
) -> Result<ValidatedBundle, CompatibilityError> {
    if bundle.yaml_files.is_empty() {
        return Err(CompatibilityError::NoServiceDefinitions(
            bundle.package.clone(),
        ));
    }

    let mut seen_names = HashSet::new();
    let mut services = Vec::with_capacity(bundle.yaml_files.len());

    for file in &bundle.yaml_files {
        let config = parse_and_validate_yaml(&file.filename, &file.content)?;
        if !seen_names.insert(config.service.name.clone()) {
            return Err(CompatibilityError::DuplicateServiceName(
                config.service.name,
            ));
        }
        services.push(ValidatedServiceFile {
            filename: file.filename.clone(),
            raw_yaml: file.content.clone(),
            config,
        });
    }

    Ok(ValidatedBundle {
        package: bundle.package.clone(),
        services,
        setup_script: bundle.setup_script.clone(),
    })
}
