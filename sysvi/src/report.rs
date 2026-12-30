use std::fmt::Write;

use crate::apt::PackageMetadata;
use crate::global::{VI_PACKAGE_NEW_ISSUE_URL, VI_PACKAGE_REPO_URL};
use crate::repository::HttpCompatibilityRepository;
use crate::systemd::{SystemdInspection, generate_draft_runit_yaml};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompatibilityStatus {
    Ok { services: Vec<String> },
    Converted { services: Vec<String>, warnings: Vec<String> },
    Missing,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageInstallOutcome {
    pub package: String,
    pub apt_installed: bool,
    pub skipped_by_user: bool,
    pub apt_error: Option<String>,
    pub compatibility: CompatibilityStatus,
    pub systemd: Option<SystemdInspection>,
    pub metadata: Option<PackageMetadata>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageUninstallOutcome {
    pub package: String,
    pub removed_services: Vec<String>,
    pub service_error: Option<String>,
    pub apt_removed: bool,
    pub apt_error: Option<String>,
}

pub fn format_install_report(outcomes: &[PackageInstallOutcome]) -> String {
    format_install_report_with_contrib(outcomes, true)
}

pub fn format_install_report_with_contrib(
    outcomes: &[PackageInstallOutcome],
    show_contrib: bool,
) -> String {
    let mut out = String::new();

    let installed: Vec<&PackageInstallOutcome> =
        outcomes.iter().filter(|o| o.apt_installed).collect();
    let skipped: Vec<&PackageInstallOutcome> =
        outcomes.iter().filter(|o| o.skipped_by_user).collect();
    let apt_failed: Vec<&PackageInstallOutcome> = outcomes
        .iter()
        .filter(|o| !o.apt_installed && !o.skipped_by_user)
        .collect();

    if apt_failed.is_empty() {
        let _ = writeln!(out, "Installation completed.\n");
    } else if installed.is_empty() {
        let _ = writeln!(out, "Installation failed.\n");
    } else {
        let _ = writeln!(out, "Installation completed with errors.\n");
    }

    if !installed.is_empty() {
        let _ = writeln!(out, "Installed packages:");
        for item in &installed {
            let _ = writeln!(out, "  {}", item.package);
        }
        let _ = writeln!(out);
    }

    if !skipped.is_empty() {
        let _ = writeln!(out, "Skipped packages:");
        for item in &skipped {
            let _ = writeln!(out, "  {} (declined by user)", item.package);
        }
        let _ = writeln!(out);
    }

    if !apt_failed.is_empty() {
        let _ = writeln!(out, "Failed packages (APT):");
        for item in &apt_failed {
            let err = item.apt_error.as_deref().unwrap_or("unknown error");
            let _ = writeln!(out, "  {} ({err})", item.package);
        }
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "Compatibility:");
    for item in outcomes {
        match &item.compatibility {
            CompatibilityStatus::Ok { .. } => {
                let _ = writeln!(out, "  [OK] {}", item.package);
            }
            CompatibilityStatus::Converted { services, warnings } => {
                let _ = writeln!(
                    out,
                    "  [CONVERTED] {} (services: {}, warnings: {})",
                    item.package,
                    services.join(", "),
                    warnings.len()
                );
            }
            CompatibilityStatus::Missing => {
                let _ = writeln!(out, "  [MISSING] {}", item.package);
            }
            CompatibilityStatus::Failed(reason) => {
                let _ = writeln!(out, "  [FAILED] {} ({reason})", item.package);
            }
        }
    }

    let missing_packages: Vec<&PackageInstallOutcome> = outcomes
        .iter()
        .filter(|o| matches!(o.compatibility, CompatibilityStatus::Missing))
        .collect();

    if show_contrib && !missing_packages.is_empty() {
        let _ = writeln!(out, "\nSome packages do not have VIYOs compatibility:\n");
        for item in &missing_packages {
            let _ = writeln!(out, "  - {}", item.package);
        }
        let _ = writeln!(
            out,
            "\nYou can contribute compatibility definitions:\n{VI_PACKAGE_REPO_URL}"
        );
    }

    if show_contrib {
        for item in &missing_packages {
            if let Some(systemd) = &item.systemd
                && systemd.has_units()
            {
                let _ = writeln!(out);
                let _ = write!(
                    out,
                    "{}",
                    format_systemd_contribution_notice(systemd, item.metadata.as_ref())
                );
            }
        }
    }

    out
}

pub fn format_systemd_contribution_notice(
    inspection: &SystemdInspection,
    metadata: Option<&PackageMetadata>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Systemd service detected!\n");
    let _ = writeln!(out, "Package: {}\n", inspection.package);

    if let Some(meta) = metadata {
        if let Some(ver) = &meta.version {
            let _ = writeln!(out, "Version: {ver}");
        }
        if let Some(desc) = &meta.description {
            let _ = writeln!(out, "Summary: {desc}");
        }
        if meta.version.is_some() || meta.description.is_some() {
            let _ = writeln!(out);
        }
    }

    let _ = writeln!(out, "Detected units:");
    for unit in &inspection.units {
        if let Some(alias) = &unit.alias_target {
            let _ = writeln!(out, "  {} (alias -> {alias})", unit.unit_name);
        } else {
            let _ = writeln!(out, "  {}", unit.unit_name);
        }
        if let Some(exec) = &unit.executable {
            let _ = writeln!(out, "    executable: {exec}");
        }
        if let Some(cmd) = &unit.exec_start {
            let _ = writeln!(out, "    command:    {cmd}");
        }
    }

    let suggested_dir = HttpCompatibilityRepository::package_rel_dir(&inspection.package)
        .unwrap_or_else(|_| format!("packages/<first>/{}", inspection.package));

    let _ = writeln!(
        out,
        "\nThis package does not have VIYOs compatibility yet.\n"
    );

    for unit in &inspection.units {
        let draft_yaml = generate_draft_runit_yaml(&inspection.package, unit);
        let _ = writeln!(
            out,
            "Draft runit-rs YAML for {} (review before submitting):",
            unit.unit_name
        );
        let _ = writeln!(out, "```yaml\n{}```", draft_yaml);
    }

    let issue_url = build_github_issue_url(inspection, metadata);
    let _ = writeln!(
        out,
        "\nHelp improve VIYOs compatibility (pre-filled issue):\n{issue_url}\n"
    );
    let _ = writeln!(
        out,
        "Or contribute a service.yaml definition through a pull request:"
    );
    let _ = writeln!(out, "  1. Fork {VI_PACKAGE_REPO_URL}");
    let _ = writeln!(out, "  2. Create directory: {suggested_dir}/");
    let _ = writeln!(
        out,
        "  3. Add {suggested_dir}/service.yaml (or {suggested_dir}/{}.yaml) compatible with runit-rs",
        inspection.package
    );
    let _ = writeln!(out, "  4. Test the service locally with runit-rs");
    let _ = writeln!(out, "  5. Submit a pull request");

    out
}

pub fn build_github_issue_url(
    inspection: &SystemdInspection,
    metadata: Option<&PackageMetadata>,
) -> String {
    let title = format!("Add VIYOs compatibility for {}", inspection.package);
    let suggested_dir = HttpCompatibilityRepository::package_rel_dir(&inspection.package)
        .unwrap_or_else(|_| format!("packages/<first>/{}", inspection.package));

    let mut body = String::new();
    let _ = writeln!(body, "## Package");
    let _ = writeln!(body, "- Name: `{}`", inspection.package);
    if let Some(meta) = metadata {
        if let Some(ver) = &meta.version {
            let _ = writeln!(body, "- Version: `{ver}`");
        }
        if let Some(desc) = &meta.description {
            let _ = writeln!(body, "- Summary: {desc}");
        }
    }
    let _ = writeln!(
        body,
        "- Suggested path: `{suggested_dir}/{}.yaml`",
        inspection.package
    );
    let _ = writeln!(body);
    let _ = writeln!(body, "## Detected systemd units");
    for unit in &inspection.units {
        let _ = writeln!(body, "- `{}` (`{}`)", unit.unit_name, unit.path);
    }
    let _ = writeln!(body);
    let _ = writeln!(body, "## Draft runit-rs YAML");
    for unit in &inspection.units {
        let draft = generate_draft_runit_yaml(&inspection.package, unit);
        let _ = writeln!(body, "### `{}`", unit.unit_name);
        let _ = writeln!(body, "```yaml\n{draft}```");
    }

    format!(
        "{VI_PACKAGE_NEW_ISSUE_URL}?title={}&body={}",
        percent_encode(&title),
        percent_encode(&body)
    )
}

fn percent_encode(input: &str) -> String {
    let mut encoded = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

pub fn format_uninstall_report(outcomes: &[PackageUninstallOutcome]) -> String {
    let mut out = String::new();
    let all_ok = outcomes
        .iter()
        .all(|o| o.apt_removed && o.service_error.is_none());

    if all_ok {
        let _ = writeln!(out, "Uninstallation completed.\n");
    } else {
        let _ = writeln!(out, "Uninstallation completed with errors.\n");
    }

    for item in outcomes {
        let apt_status = if item.apt_removed {
            "removed"
        } else {
            "failed"
        };
        let _ = writeln!(out, "Package: {} (APT: {apt_status})", item.package);
        if let Some(err) = &item.apt_error {
            let _ = writeln!(out, "  APT error: {err}");
        }
        if !item.removed_services.is_empty() {
            let _ = writeln!(
                out,
                "  Removed runit-rs services: {}",
                item.removed_services.join(", ")
            );
        } else {
            let _ = writeln!(out, "  Removed runit-rs services: none");
        }
        if let Some(err) = &item.service_error {
            let _ = writeln!(out, "  Service cleanup error: {err}");
        }
    }

    out
}
