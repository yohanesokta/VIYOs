use std::collections::HashSet;

use crate::apt::{AptBackend, SystemAptBackend};
use crate::report::{PackageUninstallOutcome, format_uninstall_report};
use crate::repository::validate_package_name;
use crate::service::ServiceManager;

pub fn uninstall(units: Vec<String>) -> Result<(), Box<dyn std::error::Error>> {
    if units.is_empty() {
        return Err("no packages specified".into());
    }

    let apt = SystemAptBackend;
    let service_manager = ServiceManager::default();

    let outcomes = uninstall_with_deps(&units, &apt, &service_manager);
    print!("{}", format_uninstall_report(&outcomes));

    if outcomes
        .iter()
        .any(|o| !o.apt_removed || o.service_error.is_some())
    {
        return Err("one or more packages failed to uninstall cleanly".into());
    }

    Ok(())
}

pub fn uninstall_with_deps(
    units: &[String],
    apt: &dyn AptBackend,
    service_manager: &ServiceManager,
) -> Vec<PackageUninstallOutcome> {
    let mut seen = HashSet::new();
    let mut outcomes = Vec::with_capacity(units.len());

    for pkg in units {
        if !seen.insert(pkg.clone()) {
            continue;
        }

        if let Err(err) = validate_package_name(pkg) {
            outcomes.push(PackageUninstallOutcome {
                package: pkg.clone(),
                removed_services: Vec::new(),
                service_error: Some(err.to_string()),
                apt_removed: false,
                apt_error: Some(err.to_string()),
            });
            continue;
        }

        println!("[vi] Checking runit-rs services for '{pkg}'...");
        service_manager.stop_package_services(pkg);
        let (removed_services, service_error) =
            match service_manager.unregister_package_services(pkg) {
                Ok(res) => {
                    if !res.removed_services.is_empty() {
                        println!(
                            "[vi] Unregistered runit-rs service(s): {}",
                            res.removed_services.join(", ")
                        );
                    }
                    (res.removed_services, None)
                }
                Err(err) => {
                    eprintln!("[vi] Service cleanup failed for '{pkg}': {err}");
                    (Vec::new(), Some(err.to_string()))
                }
            };

        println!("[vi] Removing '{pkg}' via APT...");
        let (apt_removed, apt_error) = match apt.remove_package(pkg) {
            Ok(()) => (true, None),
            Err(err) => {
                eprintln!("[vi] APT removal failed for '{pkg}': {err}");
                (false, Some(err.to_string()))
            }
        };

        outcomes.push(PackageUninstallOutcome {
            package: pkg.clone(),
            removed_services,
            service_error,
            apt_removed,
            apt_error,
        });
    }

    outcomes
}
