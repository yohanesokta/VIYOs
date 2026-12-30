use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::compatibility::parse_and_validate_yaml;
use crate::service::ServiceManager;

#[derive(Debug, Clone)]
pub struct ValidationReport {
    pub checked_files: usize,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl ValidationReport {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
}

pub fn validate_path(root: &Path) -> Result<ValidationReport, Box<dyn std::error::Error>> {
    if !root.exists() {
        return Err(format!("path '{}' does not exist", root.display()).into());
    }

    let mut files = Vec::new();
    if root.is_file() {
        files.push(root.to_path_buf());
    } else {
        collect_yaml_files(root, &mut files)?;
        files.sort();
    }

    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut names_by_dir: BTreeMap<PathBuf, HashSet<String>> = BTreeMap::new();

    for path in &files {
        let display = path.display().to_string();
        let raw = match fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                errors.push(format!("{display}: failed to read file: {e}"));
                continue;
            }
        };

        match parse_and_validate_yaml(&display, &raw) {
            Ok(cfg) => {
                let parent = path.parent().unwrap_or(Path::new("")).to_path_buf();
                let seen = names_by_dir.entry(parent).or_default();
                if !seen.insert(cfg.service.name.clone()) {
                    errors.push(format!(
                        "{display}: duplicate service.name '{}' in same directory",
                        cfg.service.name
                    ));
                }

                if cfg.is_template() && cfg.service.startup {
                    errors.push(format!(
                        "{display}: template service '{}' must have startup: false",
                        cfg.service.name
                    ));
                }

                if ServiceManager::is_builtin_service(&cfg.service.name)
                    && !display.contains("rootfs-overlay/etc/runitrs/services")
                {
                    warnings.push(format!(
                        "{display}: service name '{}' collides with a built-in VIYOs service",
                        cfg.service.name
                    ));
                }
            }
            Err(e) => {
                errors.push(format!("{display}: {e}"));
            }
        }
    }

    Ok(ValidationReport {
        checked_files: files.len(),
        errors,
        warnings,
    })
}

fn collect_yaml_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_yaml_files(&path, out)?;
        } else if path.is_file() {
            let is_yaml = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml"));
            if is_yaml {
                out.push(path);
            }
        }
    }
    Ok(())
}

pub fn validate(path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let report = validate_path(path)?;

    for w in &report.warnings {
        eprintln!("[WARN] {w}");
    }
    for e in &report.errors {
        eprintln!("[ERROR] {e}");
    }

    if report.checked_files == 0 {
        return Err(format!("no YAML files found in '{}'", path.display()).into());
    }

    if !report.is_ok() {
        return Err(format!(
            "validation failed: {} error(s) across {} file(s)",
            report.errors.len(),
            report.checked_files
        )
        .into());
    }

    println!(
        "[vi] Validation OK: {} YAML file(s) checked ({} warning(s)).",
        report.checked_files,
        report.warnings.len()
    );
    Ok(())
}
