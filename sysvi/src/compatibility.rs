use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::repository::PackageCompatibilityBundle;

/// Service configuration matching `runit-rs`'s `Config` format.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct RunitServiceConfig {
    pub version: u32,
    pub service: ServiceConfig,
    pub process: ProcessConfig,
    pub restart: RestartConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct ServiceConfig {
    pub name: String,
    #[serde(default)]
    pub startup: bool,
    #[serde(default)]
    pub after: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct ProcessConfig {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub working_directory: String,
    #[serde(default)]
    pub environment: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct RestartConfig {
    pub policy: String,
    pub delay: String,
    pub max_retries: u32,
}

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
    let err = |msg: &str| CompatibilityError::Validation {
        filename: filename.to_string(),
        message: msg.to_string(),
    };

    if config.version == 0 {
        return Err(err("version must be >= 1"));
    }

    let svc_name = config.service.name.trim();
    if svc_name.is_empty()
        || svc_name != config.service.name
        || svc_name.contains('/')
        || svc_name.contains('\\')
        || svc_name.contains("..")
    {
        return Err(err("service.name must be a valid non-empty identifier"));
    }

    if config.process.command.trim().is_empty() {
        return Err(err("process.command must not be empty"));
    }

    match config.restart.policy.trim().to_lowercase().as_str() {
        "no" | "never" | "always" | "on-failure" | "on_failure" => {}
        other => {
            return Err(CompatibilityError::Validation {
                filename: filename.to_string(),
                message: format!(
                    "unknown restart.policy '{other}' (expected: no | never | always | on-failure)"
                ),
            });
        }
    }

    if !is_valid_duration(&config.restart.delay) {
        return Err(CompatibilityError::Validation {
            filename: filename.to_string(),
            message: format!("invalid restart.delay '{}'", config.restart.delay),
        });
    }

    for env in &config.process.environment {
        if !env.contains('=') {
            return Err(CompatibilityError::Validation {
                filename: filename.to_string(),
                message: format!("environment entry '{env}' must be in KEY=VALUE format"),
            });
        }
    }

    Ok(())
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

fn is_valid_duration(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() {
        return false;
    }

    let num = if let Some(n) = s.strip_suffix("ms") {
        n
    } else if let Some(n) = s.strip_suffix('s') {
        n
    } else if let Some(n) = s.strip_suffix('m') {
        n
    } else if let Some(n) = s.strip_suffix('h') {
        n
    } else {
        s
    };

    num.trim().parse::<u64>().is_ok()
}
