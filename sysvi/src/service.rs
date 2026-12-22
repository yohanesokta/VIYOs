use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::compatibility::ValidatedBundle;
use crate::global::{RUNITRS_SERVICE_PATH, VI_STATE_PATH};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledServiceRecord {
    pub service_name: String,
    pub file_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageServiceManifest {
    pub package: String,
    pub services: Vec<InstalledServiceRecord>,
    pub has_setup_script: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceRegistrationResult {
    pub registered_services: Vec<String>,
    pub ran_setup_script: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceUnregistrationResult {
    pub removed_services: Vec<String>,
    pub had_compatibility: bool,
}

#[derive(Debug)]
pub enum ServiceError {
    Io(std::io::Error),
    Conflict { service_name: String, path: PathBuf },
    SetupScriptFailed { package: String, message: String },
    StateCorrupted(String),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "service I/O error: {e}"),
            Self::Conflict { service_name, path } => write!(
                f,
                "refusing to overwrite existing service '{service_name}' at {}",
                path.display()
            ),
            Self::SetupScriptFailed { package, message } => {
                write!(f, "bootstrap setup.sh for '{package}' failed: {message}")
            }
            Self::StateCorrupted(msg) => write!(f, "corrupted VI service state: {msg}"),
        }
    }
}

impl std::error::Error for ServiceError {}

impl From<std::io::Error> for ServiceError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

pub struct ServiceManager {
    service_dir: PathBuf,
    state_dir: PathBuf,
}

impl Default for ServiceManager {
    fn default() -> Self {
        Self {
            service_dir: PathBuf::from(RUNITRS_SERVICE_PATH),
            state_dir: PathBuf::from(VI_STATE_PATH),
        }
    }
}

impl ServiceManager {
    pub fn new(service_dir: impl Into<PathBuf>, state_dir: impl Into<PathBuf>) -> Self {
        Self {
            service_dir: service_dir.into(),
            state_dir: state_dir.into(),
        }
    }

    pub fn service_dir(&self) -> &Path {
        &self.service_dir
    }

    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    fn packages_state_dir(&self) -> PathBuf {
        self.state_dir.join("packages")
    }

    fn scripts_state_dir(&self, package: &str) -> PathBuf {
        self.state_dir.join("scripts").join(package)
    }

    fn manifest_path(&self, package: &str) -> PathBuf {
        self.packages_state_dir().join(format!("{package}.json"))
    }

    pub fn load_manifest(
        &self,
        package: &str,
    ) -> Result<Option<PackageServiceManifest>, ServiceError> {
        let path = self.manifest_path(package);
        if !path.exists() {
            return Ok(None);
        }
        let content = fs::read_to_string(&path)?;
        let manifest = serde_json::from_str(&content)
            .map_err(|e| ServiceError::StateCorrupted(format!("{}: {e}", path.display())))?;
        Ok(Some(manifest))
    }

    pub fn register_package_services(
        &self,
        bundle: &ValidatedBundle,
        execute_setup: bool,
    ) -> Result<ServiceRegistrationResult, ServiceError> {
        fs::create_dir_all(&self.service_dir)?;
        fs::create_dir_all(self.packages_state_dir())?;

        let existing_manifest = self.load_manifest(&bundle.package)?;
        let owned_paths: Vec<PathBuf> = existing_manifest
            .as_ref()
            .map(|m| m.services.iter().map(|s| s.file_path.clone()).collect())
            .unwrap_or_default();

        let mut planned_records = Vec::with_capacity(bundle.services.len());
        for svc in &bundle.services {
            let target_path = self
                .service_dir
                .join(format!("{}.yaml", svc.config.service.name));
            if target_path.exists() && !owned_paths.contains(&target_path) {
                return Err(ServiceError::Conflict {
                    service_name: svc.config.service.name.clone(),
                    path: target_path,
                });
            }
            planned_records.push((target_path, svc));
        }

        let mut registered_services = Vec::with_capacity(planned_records.len());
        let mut records = Vec::with_capacity(planned_records.len());

        for (target_path, svc) in planned_records {
            fs::write(&target_path, &svc.raw_yaml)?;
            registered_services.push(svc.config.service.name.clone());
            records.push(InstalledServiceRecord {
                service_name: svc.config.service.name.clone(),
                file_path: target_path,
            });
        }

        // Remove any stale service files previously owned by this package if the bundle changed.
        for old_path in owned_paths {
            if !records.iter().any(|r| r.file_path == old_path) && old_path.exists() {
                let _ = fs::remove_file(&old_path);
            }
        }

        let mut ran_setup_script = false;
        let has_setup_script = bundle.setup_script.is_some();

        let manifest = PackageServiceManifest {
            package: bundle.package.clone(),
            services: records,
            has_setup_script,
        };
        let manifest_json = serde_json::to_string_pretty(&manifest)
            .map_err(|e| ServiceError::StateCorrupted(e.to_string()))?;
        fs::write(self.manifest_path(&bundle.package), manifest_json)?;

        if let Some(script_content) = &bundle.setup_script {
            let script_dir = self.scripts_state_dir(&bundle.package);
            fs::create_dir_all(&script_dir)?;
            let script_path = script_dir.join("setup.sh");
            fs::write(&script_path, script_content)?;

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let perms = fs::Permissions::from_mode(0o700);
                fs::set_permissions(&script_path, perms)?;
            }

            if execute_setup {
                let output = Command::new("sh")
                    .arg(&script_path)
                    .env("VI_PACKAGE_NAME", &bundle.package)
                    .env("VI_SERVICE_DIR", &self.service_dir)
                    .output()?;

                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    let detail = if !stderr.is_empty() {
                        stderr
                    } else if !stdout.is_empty() {
                        stdout
                    } else {
                        format!("exit code {:?}", output.status.code())
                    };
                    return Err(ServiceError::SetupScriptFailed {
                        package: bundle.package.clone(),
                        message: detail,
                    });
                }
                ran_setup_script = true;
            }
        }

        Ok(ServiceRegistrationResult {
            registered_services,
            ran_setup_script,
        })
    }

    pub fn unregister_package_services(
        &self,
        package: &str,
    ) -> Result<ServiceUnregistrationResult, ServiceError> {
        let Some(manifest) = self.load_manifest(package)? else {
            return Ok(ServiceUnregistrationResult {
                removed_services: Vec::new(),
                had_compatibility: false,
            });
        };

        let mut removed_services = Vec::new();
        for record in manifest.services {
            // Only remove files inside our configured service_dir to avoid touching unrelated paths.
            if record.file_path.starts_with(&self.service_dir) && record.file_path.exists() {
                fs::remove_file(&record.file_path)?;
                removed_services.push(record.service_name);
            }
        }

        let manifest_path = self.manifest_path(package);
        if manifest_path.exists() {
            fs::remove_file(manifest_path)?;
        }

        let script_dir = self.scripts_state_dir(package);
        if script_dir.exists() {
            let _ = fs::remove_dir_all(script_dir);
        }

        Ok(ServiceUnregistrationResult {
            removed_services,
            had_compatibility: true,
        })
    }
}
