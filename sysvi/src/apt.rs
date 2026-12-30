use std::fmt;
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageMetadata {
    pub name: String,
    pub version: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AptError {
    pub operation: String,
    pub message: String,
}

impl AptError {
    pub fn new(operation: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            operation: operation.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for AptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "APT {} failed: {}", self.operation, self.message)
    }
}

impl std::error::Error for AptError {}

pub trait AptBackend: Send + Sync {
    fn install_packages(&self, packages: &[String]) -> Result<(), AptError>;
    fn remove_package(&self, package: &str) -> Result<(), AptError>;
    fn list_installed_files(&self, package: &str) -> Result<Vec<String>, AptError>;
    fn list_package_dependencies(&self, package: &str) -> Result<Vec<String>, AptError> {
        let _ = package;
        Ok(Vec::new())
    }
    fn package_metadata(&self, package: &str) -> Result<Option<PackageMetadata>, AptError>;
}

const POLICY_RC_D_PATH: &str = "/usr/sbin/policy-rc.d";

/// RAII guard that temporarily installs `/usr/sbin/policy-rc.d` (exit 101) during
/// `apt-get install` if not already present, preventing Debian maintainer scripts
/// (`invoke-rc.d`) from launching daemons via sysvinit scripts that conflict with `runitrsd`.
struct PolicyRcGuard {
    created: bool,
}

impl PolicyRcGuard {
    fn acquire() -> Self {
        let path = Path::new(POLICY_RC_D_PATH);
        if path.exists() {
            return Self { created: false };
        }
        let script = "#!/bin/sh\n# Temporary VIYOs guard during apt-get install\nexit 101\n";
        if fs::write(path, script).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o755));
            }
            return Self { created: true };
        }
        Self { created: false }
    }
}

impl Drop for PolicyRcGuard {
    fn drop(&mut self) {
        if self.created {
            let _ = fs::remove_file(POLICY_RC_D_PATH);
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemAptBackend;

impl SystemAptBackend {
    fn apt_lists_empty() -> bool {
        let Ok(entries) = std::fs::read_dir("/var/lib/apt/lists") else {
            return true;
        };
        !entries
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("_Packages"))
    }

    fn run_interactive(program: &str, args: &[&str], operation: &str) -> Result<(), AptError> {
        let status = Command::new(program)
            .args(args)
            .status()
            .map_err(|e| AptError::new(operation, format!("failed to spawn {program}: {e}")))?;

        if !status.success() {
            return Err(AptError::new(
                operation,
                format!("exited with status {:?}", status.code()),
            ));
        }

        Ok(())
    }

    fn run_command(program: &str, args: &[&str], operation: &str) -> Result<String, AptError> {
        let output = Command::new(program)
            .args(args)
            .output()
            .map_err(|e| AptError::new(operation, format!("failed to spawn {program}: {e}")))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let detail = if !stderr.is_empty() {
                stderr
            } else if !stdout.is_empty() {
                stdout
            } else {
                format!("exited with status {:?}", output.status.code())
            };
            return Err(AptError::new(operation, detail));
        }

        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

impl AptBackend for SystemAptBackend {
    fn install_packages(&self, packages: &[String]) -> Result<(), AptError> {
        if packages.is_empty() {
            return Ok(());
        }
        let _policy_guard = PolicyRcGuard::acquire();
        if Self::apt_lists_empty() {
            println!("[vi] APT package index is empty, running 'apt-get update'...");
            Self::run_interactive("apt-get", &["update"], "update")?;
        }
        let mut args = vec!["install", "-y"];
        args.extend(packages.iter().map(String::as_str));
        Self::run_interactive("apt-get", &args, "install")
    }

    fn remove_package(&self, package: &str) -> Result<(), AptError> {
        let _policy_guard = PolicyRcGuard::acquire();
        Self::run_interactive("apt-get", &["remove", "-y", package], "remove")
    }

    fn list_installed_files(&self, package: &str) -> Result<Vec<String>, AptError> {
        let stdout = Self::run_command("dpkg", &["-L", package], "list files")?;
        Ok(stdout
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(ToOwned::to_owned)
            .collect())
    }

    fn list_package_dependencies(&self, package: &str) -> Result<Vec<String>, AptError> {
        let output = Command::new("dpkg-query")
            .args(["-W", "-f=${Depends}\n", package])
            .output()
            .map_err(|e| {
                AptError::new(
                    "query dependencies",
                    format!("failed to spawn dpkg-query: {e}"),
                )
            })?;

        if !output.status.success() {
            return Ok(Vec::new());
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(parse_dpkg_depends(&stdout))
    }

    fn package_metadata(&self, package: &str) -> Result<Option<PackageMetadata>, AptError> {
        let output = Command::new("dpkg-query")
            .args([
                "-W",
                "-f=${Package}\n${Version}\n${binary:Summary}\n",
                package,
            ])
            .output()
            .map_err(|e| {
                AptError::new("query metadata", format!("failed to spawn dpkg-query: {e}"))
            })?;

        if !output.status.success() {
            return Ok(None);
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut lines = stdout.lines();
        let name = lines.next().unwrap_or(package).trim().to_string();
        let version = lines
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let description = lines
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        Ok(Some(PackageMetadata {
            name,
            version,
            description,
        }))
    }
}

pub fn parse_dpkg_depends(depends_line: &str) -> Vec<String> {
    let mut deps = Vec::new();
    for group in depends_line.split(',') {
        for alt in group.split('|') {
            let name = alt
                .split('(')
                .next()
                .unwrap_or("")
                .split(':')
                .next()
                .unwrap_or("")
                .trim();
            if !name.is_empty() && !deps.iter().any(|d| d == name) {
                deps.push(name.to_string());
            }
        }
    }
    deps
}
