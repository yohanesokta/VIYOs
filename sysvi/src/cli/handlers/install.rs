use std::collections::{HashSet, VecDeque};
use std::io::{self, Write};
use std::path::Path;

use crate::apt::{AptBackend, SystemAptBackend};
use crate::compatibility::{ValidatedBundle, ValidatedServiceFile, validate_bundle};
use crate::report::{
    CompatibilityStatus, PackageInstallOutcome, build_github_issue_url,
    format_install_report_with_contrib,
};
use crate::repository::{
    CompatibilityLookup, CompatibilityRepository, HttpCompatibilityRepository,
    LocalCompatibilityRepository, RepositoryError, validate_package_name,
};
use crate::service::ServiceManager;
use crate::systemd::{
    ConversionResult, SystemdInspection, convert_systemd_unit_file, inspect_installed_files,
};

pub fn install(
    units: Vec<String>,
    auto_yes: bool,
    contrib: bool,
    allow_setup: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if units.is_empty() {
        return Err("no packages specified".into());
    }

    let apt = SystemAptBackend;
    let service_manager = ServiceManager::default();

    let repo_box: Box<dyn CompatibilityRepository> =
        if let Ok(local_dir) = std::env::var("VI_PACKAGE_DIR")
            && !local_dir.trim().is_empty()
        {
            println!("[vi] Using local vi-package repository: {local_dir}");
            Box::new(LocalCompatibilityRepository::new(local_dir))
        } else {
            Box::new(HttpCompatibilityRepository::new()?)
        };

    let mut prompt_missing = prompt_install_without_compat;
    let mut prompt_setup = |pkg: &str, script: &str| {
        if allow_setup {
            println!("[vi] Displaying setup.sh for '{pkg}' (--allow-setup enabled):");
            print_script_preview(pkg, script);
            true
        } else {
            prompt_confirm_setup_script(pkg, script)
        }
    };
    let mut prompt_converted = |pkg: &str, conversions: &[ConversionResult]| {
        if auto_yes {
            print_conversion_preview(pkg, conversions);
            false
        } else {
            prompt_confirm_local_conversion(pkg, conversions)
        }
    };

    let outcomes = install_with_callbacks(
        &units,
        &apt,
        repo_box.as_ref(),
        &service_manager,
        auto_yes,
        &mut prompt_missing,
        &mut prompt_setup,
        &mut prompt_converted,
    )?;
    print!("{}", format_install_report_with_contrib(&outcomes, contrib));

    if contrib && !auto_yes {
        offer_open_issue_for_systemd(&outcomes);
    }

    if outcomes
        .iter()
        .all(|o| !o.apt_installed && !o.skipped_by_user)
    {
        return Err("all package installations failed".into());
    }

    Ok(())
}

fn offer_open_issue_for_systemd(outcomes: &[PackageInstallOutcome]) {
    for item in outcomes {
        if !item.apt_installed || !matches!(item.compatibility, CompatibilityStatus::Missing) {
            continue;
        }
        let Some(systemd) = &item.systemd else {
            continue;
        };
        if !systemd.has_units() {
            continue;
        }

        print!(
            "[vi] Open pre-filled GitHub issue in your browser for '{}' (with draft runit-rs YAML)? [y/N]: ",
            item.package
        );
        let _ = io::stdout().flush();

        let mut input = String::new();
        if io::stdin().read_line(&mut input).is_err() {
            continue;
        }
        if !matches!(input.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            continue;
        }

        let url = build_github_issue_url(systemd, item.metadata.as_ref());
        match std::process::Command::new("xdg-open").arg(&url).status() {
            Ok(status) if status.success() => {
                println!("[vi] Opened GitHub issue form in browser.");
            }
            _ => {
                println!("[vi] Could not launch browser automatically. Open this URL:\n{url}");
            }
        }
    }
}

fn prompt_yes_no(prompt: &str) -> bool {
    print!("{prompt}");
    let _ = io::stdout().flush();

    let mut input = String::new();
    if io::stdin().read_line(&mut input).is_err() {
        return false;
    }

    matches!(input.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

fn prompt_install_without_compat(package: &str) -> bool {
    prompt_yes_no(&format!(
        "[vi] Package '{package}' does not have VIYOs compatibility. Continue installing via APT? [y/N]: "
    ))
}

fn print_script_preview(package: &str, script: &str) {
    println!("\n========== setup.sh for '{package}' (from vi-package) ==========");
    println!("{script}");
    if !script.ends_with('\n') {
        println!();
    }
    println!("================================================================");
}

fn prompt_confirm_setup_script(package: &str, script: &str) -> bool {
    print_script_preview(package, script);
    prompt_yes_no(&format!(
        "[vi] Run setup.sh for '{package}' shown above? [y/N]: "
    ))
}

fn print_conversion_preview(package: &str, conversions: &[ConversionResult]) {
    println!(
        "\n[vi] Local systemd -> runit-rs conversion for '{package}' ({} unit(s)):",
        conversions.len()
    );
    for conv in conversions {
        println!("--- {} -> {}.yaml ---", conv.unit_name, conv.config.service.name);
        if !conv.warnings.is_empty() {
            for w in &conv.warnings {
                println!("  [WARN] {w}");
            }
        }
        print!("{}", conv.yaml);
        if !conv.yaml.ends_with('\n') {
            println!();
        }
    }
}

fn prompt_confirm_local_conversion(package: &str, conversions: &[ConversionResult]) -> bool {
    print_conversion_preview(package, conversions);
    prompt_yes_no(&format!(
        "[vi] Install the locally converted runit-rs service(s) for '{package}' above? [y/N]: "
    ))
}

struct PlannedPackage {
    package: String,
    lookup: Result<CompatibilityLookup, RepositoryError>,
}

/// Backward-compatible wrapper used by existing unit tests.
pub fn install_with_deps<F>(
    units: &[String],
    apt: &dyn AptBackend,
    repo: &dyn CompatibilityRepository,
    service_manager: &ServiceManager,
    execute_setup: bool,
    auto_yes: bool,
    confirm_without_compat: &mut F,
) -> Result<Vec<PackageInstallOutcome>, Box<dyn std::error::Error>>
where
    F: FnMut(&str) -> bool,
{
    let mut confirm_setup = |_pkg: &str, _script: &str| execute_setup;
    let mut confirm_local = |_pkg: &str, _convs: &[ConversionResult]| false;
    install_with_callbacks(
        units,
        apt,
        repo,
        service_manager,
        auto_yes,
        confirm_without_compat,
        &mut confirm_setup,
        &mut confirm_local,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn install_with_callbacks<F, G, H>(
    units: &[String],
    apt: &dyn AptBackend,
    repo: &dyn CompatibilityRepository,
    service_manager: &ServiceManager,
    auto_yes: bool,
    confirm_without_compat: &mut F,
    confirm_setup_script: &mut G,
    confirm_local_conversion: &mut H,
) -> Result<Vec<PackageInstallOutcome>, Box<dyn std::error::Error>>
where
    F: FnMut(&str) -> bool,
    G: FnMut(&str, &str) -> bool,
    H: FnMut(&str, &[ConversionResult]) -> bool,
{
    let runtime = tokio::runtime::Runtime::new()?;
    let mut seen = HashSet::new();
    let mut outcomes = Vec::with_capacity(units.len());
    let mut planned = Vec::with_capacity(units.len());

    for pkg in units {
        if !seen.insert(pkg.clone()) {
            continue;
        }

        if let Err(err) = validate_package_name(pkg) {
            outcomes.push(PackageInstallOutcome {
                package: pkg.clone(),
                apt_installed: false,
                skipped_by_user: false,
                apt_error: Some(err.to_string()),
                compatibility: CompatibilityStatus::Failed(err.to_string()),
                systemd: None,
                metadata: None,
            });
            continue;
        }

        println!("[vi] Checking compatibility for '{pkg}'...");
        let lookup_result = runtime.block_on(repo.fetch_package(pkg));
        match &lookup_result {
            Ok(CompatibilityLookup::Available(bundle)) => {
                let setup_note = if bundle.setup_script.is_some() {
                    " + setup.sh"
                } else {
                    ""
                };
                println!(
                    "[vi] Compatibility found for '{pkg}' ({} YAML file(s){setup_note}).",
                    bundle.yaml_files.len()
                );
            }
            Ok(CompatibilityLookup::Missing) => {
                println!("[vi] No compatibility definition found for '{pkg}'.");
                if !auto_yes && !confirm_without_compat(pkg) {
                    println!("[vi] Skipping '{pkg}'.");
                    outcomes.push(PackageInstallOutcome {
                        package: pkg.clone(),
                        apt_installed: false,
                        skipped_by_user: true,
                        apt_error: None,
                        compatibility: CompatibilityStatus::Missing,
                        systemd: None,
                        metadata: None,
                    });
                    continue;
                }
            }
            Err(err) => {
                eprintln!("[vi] Compatibility lookup warning for '{pkg}': {err}");
            }
        }

        planned.push(PlannedPackage {
            package: pkg.clone(),
            lookup: lookup_result,
        });
    }

    if planned.is_empty() {
        return Ok(outcomes);
    }

    let apt_packages: Vec<String> = planned.iter().map(|p| p.package.clone()).collect();
    println!(
        "[vi] Installing {} package(s) via APT: {}...",
        apt_packages.len(),
        apt_packages.join(" ")
    );

    if let Err(apt_err) = apt.install_packages(&apt_packages) {
        eprintln!("[vi] APT installation failed: {apt_err}");
        for item in planned {
            let compatibility = match &item.lookup {
                Ok(CompatibilityLookup::Available(_)) => {
                    CompatibilityStatus::Failed("skipped (APT installation failed)".to_string())
                }
                Ok(CompatibilityLookup::Missing) => CompatibilityStatus::Missing,
                Err(repo_err) => CompatibilityStatus::Failed(repo_err.to_string()),
            };

            outcomes.push(PackageInstallOutcome {
                package: item.package,
                apt_installed: false,
                skipped_by_user: false,
                apt_error: Some(apt_err.to_string()),
                compatibility,
                systemd: None,
                metadata: None,
            });
        }
        return Ok(outcomes);
    }

    for item in planned {
        let pkg = item.package;
        let (compatibility, systemd, metadata) = match item.lookup {
            Ok(CompatibilityLookup::Available(bundle)) => match validate_bundle(&bundle) {
                Ok(validated) => {
                    let run_setup = match &validated.setup_script {
                        Some(script) => {
                            let approved = confirm_setup_script(&pkg, script);
                            if approved {
                                println!("[vi] Running approved setup.sh for '{pkg}'...");
                            } else {
                                println!("[vi] Skipping setup.sh for '{pkg}' (not confirmed).");
                            }
                            approved
                        }
                        None => false,
                    };
                    println!(
                        "[vi] Registering {} runit-rs service(s) for '{pkg}'...",
                        validated.services.len()
                    );
                    match service_manager.register_package_services(&validated, run_setup) {
                        Ok(reg) => (
                            CompatibilityStatus::Ok {
                                services: reg.registered_services,
                            },
                            None,
                            None,
                        ),
                        Err(svc_err) => {
                            eprintln!("[vi] Service registration failed for '{pkg}': {svc_err}");
                            (CompatibilityStatus::Failed(svc_err.to_string()), None, None)
                        }
                    }
                }
                Err(compat_err) => {
                    eprintln!("[vi] Compatibility validation failed for '{pkg}': {compat_err}");
                    (
                        CompatibilityStatus::Failed(compat_err.to_string()),
                        None,
                        None,
                    )
                }
            },
            Ok(CompatibilityLookup::Missing) => {
                println!("[vi] Inspecting installed files of '{pkg}' for systemd units...");
                let inspection = inspect_with_dependencies(apt, &pkg);
                let metadata = apt.package_metadata(&pkg).ok().flatten();

                // Fallback: try local conversion of real systemd unit files on disk,
                // display YAML + warnings to user, and only install after confirmation.
                let mut conversions = Vec::new();
                for unit in &inspection.units {
                    if unit.alias_target.is_some() {
                        continue;
                    }
                    let unit_path = Path::new(&unit.path);
                    if unit_path.is_file() {
                        if let Ok(conv) = convert_systemd_unit_file(unit_path, &[]) {
                            conversions.push(conv);
                        }
                    }
                }

                if !conversions.is_empty() && confirm_local_conversion(&pkg, &conversions) {
                    let mut all_warnings = Vec::new();
                    let mut svc_files = Vec::new();
                    for conv in &conversions {
                        all_warnings.extend(conv.warnings.iter().cloned());
                        svc_files.push(ValidatedServiceFile {
                            filename: format!("{}.yaml", conv.config.service.name),
                            raw_yaml: conv.yaml.clone(),
                            config: conv.config.clone(),
                        });
                    }
                    let local_bundle = ValidatedBundle {
                        package: pkg.clone(),
                        services: svc_files,
                        setup_script: None,
                    };
                    match service_manager.register_package_services(&local_bundle, false) {
                        Ok(reg) => (
                            CompatibilityStatus::Converted {
                                services: reg.registered_services,
                                warnings: all_warnings,
                            },
                            Some(inspection),
                            metadata,
                        ),
                        Err(svc_err) => (
                            CompatibilityStatus::Failed(svc_err.to_string()),
                            Some(inspection),
                            metadata,
                        ),
                    }
                } else {
                    (CompatibilityStatus::Missing, Some(inspection), metadata)
                }
            }
            Err(repo_err) => (
                CompatibilityStatus::Failed(repo_err.to_string()),
                None,
                None,
            ),
        };

        outcomes.push(PackageInstallOutcome {
            package: pkg,
            apt_installed: true,
            skipped_by_user: false,
            apt_error: None,
            compatibility,
            systemd,
            metadata,
        });
    }

    Ok(outcomes)
}

fn inspect_with_dependencies(apt: &dyn AptBackend, pkg: &str) -> SystemdInspection {
    let mut all_files = apt.list_installed_files(pkg).unwrap_or_default();
    let initial = inspect_installed_files(pkg, &all_files);
    if initial.has_units() {
        return initial;
    }

    const MAX_DEPTH: usize = 3;
    const MAX_PACKAGES: usize = 32;

    let mut visited = HashSet::new();
    visited.insert(pkg.to_string());
    let mut queue = VecDeque::new();

    if let Ok(deps) = apt.list_package_dependencies(pkg) {
        for dep in deps {
            if visited.insert(dep.clone()) {
                queue.push_back((dep, 1usize));
            }
        }
    }

    let mut inspected = 0usize;
    while let Some((dep, depth)) = queue.pop_front() {
        if inspected >= MAX_PACKAGES {
            break;
        }
        inspected += 1;

        if let Ok(dep_files) = apt.list_installed_files(&dep) {
            all_files.extend(dep_files);
        }

        if depth < MAX_DEPTH
            && let Ok(sub_deps) = apt.list_package_dependencies(&dep)
        {
            for sub in sub_deps {
                if visited.insert(sub.clone()) {
                    queue.push_back((sub, depth + 1));
                }
            }
        }
    }

    inspect_installed_files(pkg, &all_files)
}
