use std::fs;
use std::path::Path;

use crate::compatibility::{ProcessConfig, RestartConfig, RunitServiceConfig, ServiceConfig};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedSystemdUnit {
    pub unit_name: String,
    pub path: String,
    pub alias_target: Option<String>,
    pub exec_start: Option<String>,
    pub executable: Option<String>,
    pub working_directory: Option<String>,
    pub environment: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemdInspection {
    pub package: String,
    pub units: Vec<DetectedSystemdUnit>,
}

impl SystemdInspection {
    pub fn has_units(&self) -> bool {
        !self.units.is_empty()
    }
}

const SYSTEMD_UNIT_PREFIXES: [&str; 3] = [
    "/lib/systemd/system/",
    "/usr/lib/systemd/system/",
    "/etc/systemd/system/",
];

pub fn is_systemd_service_path(path: &str) -> bool {
    SYSTEMD_UNIT_PREFIXES
        .iter()
        .any(|prefix| path.starts_with(prefix))
        && path.ends_with(".service")
}

pub fn inspect_installed_files(package: &str, files: &[String]) -> SystemdInspection {
    let mut units = Vec::new();
    let mut seen_names = std::collections::HashSet::new();

    for file_path in files {
        if !is_systemd_service_path(file_path) {
            continue;
        }

        let path = Path::new(file_path);
        let Some(unit_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };

        if !seen_names.insert(unit_name.to_string()) {
            continue;
        }

        let alias_target = fs::read_link(path)
            .ok()
            .and_then(|target| target.file_name().map(|n| n.to_string_lossy().into_owned()));

        let content = fs::read_to_string(path).ok();
        let exec_start = content.as_deref().and_then(extract_exec_start);
        let executable = exec_start.as_deref().and_then(extract_executable);
        let working_directory = content.as_deref().and_then(extract_working_directory);
        let environment = content
            .as_deref()
            .map(extract_environment)
            .unwrap_or_default();

        units.push(DetectedSystemdUnit {
            unit_name: unit_name.to_string(),
            path: file_path.clone(),
            alias_target,
            exec_start,
            executable,
            working_directory,
            environment,
        });
    }

    SystemdInspection {
        package: package.to_string(),
        units,
    }
}

pub fn extract_exec_start(unit_content: &str) -> Option<String> {
    for line in unit_content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("ExecStart=") {
            let cmd = rest.trim();
            if !cmd.is_empty() {
                // Strip systemd prefix modifiers like '-', '@', '+', '!'
                let cleaned = cmd.trim_start_matches(['-', '@', '+', '!']);
                return Some(cleaned.trim().to_string());
            }
        }
    }
    None
}

fn extract_working_directory(unit_content: &str) -> Option<String> {
    for line in unit_content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("WorkingDirectory=") {
            let dir = rest.trim();
            if !dir.is_empty() {
                return Some(dir.to_string());
            }
        }
    }
    None
}

fn extract_environment(unit_content: &str) -> Vec<String> {
    let mut vars = Vec::new();
    for line in unit_content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Environment=") {
            for token in split_shell_words(rest) {
                if token.contains('=') {
                    vars.push(token);
                }
            }
        }
    }
    vars
}

fn extract_executable(exec_start: &str) -> Option<String> {
    split_shell_words(exec_start).into_iter().next()
}

fn split_shell_words(input: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;

    for ch in input.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    parts.push(std::mem::take(&mut current));
                }
            }
            None => current.push(ch),
        }
    }

    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

/// Generates a draft `runit-rs` YAML configuration from a detected systemd unit.
/// This is intended solely as a starting point for community contributions and is
/// never installed locally automatically.
pub fn generate_draft_runit_yaml(package: &str, unit: &DetectedSystemdUnit) -> String {
    let service_name = unit
        .unit_name
        .strip_suffix(".service")
        .filter(|s| !s.is_empty())
        .unwrap_or(package)
        .to_string();

    let mut words = unit
        .exec_start
        .as_deref()
        .map(split_shell_words)
        .unwrap_or_default();
    let command = if words.is_empty() {
        package.to_string()
    } else {
        words.remove(0)
    };

    let config = RunitServiceConfig {
        version: 1,
        service: ServiceConfig {
            name: service_name,
            startup: true,
            after: Vec::new(),
        },
        process: ProcessConfig {
            command,
            args: words,
            working_directory: unit
                .working_directory
                .clone()
                .unwrap_or_else(|| ".".to_string()),
            environment: unit.environment.clone(),
        },
        restart: RestartConfig {
            policy: "on-failure".to_string(),
            delay: "3s".to_string(),
            max_retries: 5,
        },
    };

    serde_yaml::to_string(&config).unwrap_or_default()
}
