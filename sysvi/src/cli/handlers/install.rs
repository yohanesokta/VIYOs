use std::collections::{HashSet, VecDeque};
use std::io::{self, Write};

use crate::apt::{AptBackend, SystemAptBackend};
use crate::compatibility::validate_bundle;
use crate::report::{
    CompatibilityStatus, PackageInstallOutcome, build_github_issue_url,
    format_install_report_with_contrib,
};
use crate::repository::{
    CompatibilityLookup, CompatibilityRepository, HttpCompatibilityRepository, RepositoryError,
    validate_package_name,
};
use crate::service::ServiceManager;
use crate::systemd::{SystemdInspection, inspect_installed_files};

pub fn install(
    units: Vec<String>,
    auto_yes: bool,
    contrib: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if units.is_empty() {
        return Err("no packages specified".into());
    }

    let apt = SystemAptBackend;
    let repo = HttpCompatibilityRepository::new()?;
    let service_manager = ServiceManager::default();

    let mut prompt = prompt_install_without_compat;
    let outcomes = install_with_deps(
        &units,
        &apt,
        &repo,
        &service_manager,
        true,
        auto_yes,
        &mut prompt,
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

fn prompt_install_without_compat(package: &str) -> bool {
    print!(
        "[vi] Package '{package}' does not have VIYOs compatibility. Continue installing via APT? [y/N]: "
    );
    let _ = io::stdout().flush();

    let mut input = String::new();
    if io::stdin().read_line(&mut input).is_err() {
        return false;
    }

    matches!(input.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

struct PlannedPackage {
    package: String,
    lookup: Result<CompatibilityLookup, RepositoryError>,
}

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
                    println!(
                        "[vi] Registering {} runit-rs service(s) for '{pkg}'...",
                        validated.services.len()
                    );
                    if validated.setup_script.is_some() && execute_setup {
                        println!("[vi] Running bootstrap setup.sh for '{pkg}'...");
                    }
                    match service_manager.register_package_services(&validated, execute_setup) {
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
                let systemd = Some(inspection);
                let metadata = apt.package_metadata(&pkg).ok().flatten();
                (CompatibilityStatus::Missing, systemd, metadata)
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

    // Metapackages (e.g. postgresql -> postgresql-16 -> postgresql-common) may place
    // their systemd units in transitive dependencies, so inspect up to depth 3.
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
