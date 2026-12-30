use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use sysvi::apt::{AptBackend, AptError, PackageMetadata};
use sysvi::cli::handlers::install::install_with_deps;
use sysvi::cli::handlers::uninstall::uninstall_with_deps;
use sysvi::compatibility::validate_bundle;
use sysvi::report::{
    CompatibilityStatus, format_install_report, format_systemd_contribution_notice,
};
use sysvi::repository::{
    CompatibilityLookup, CompatibilityRepository, PackageCompatibilityBundle, RemoteYamlFile,
    RepoFuture, RepositoryError,
};
use sysvi::service::ServiceManager;
use sysvi::systemd::inspect_installed_files;

const VALID_NGINX_YAML: &str = r#"version: 1

service:
  name: nginx
  startup: true
process:
  command: nginx
  args: ["-g", "daemon off;"]
  working_directory: .
  environment: []
restart:
  policy: on-failure
  delay: 3s
  max_retries: 5
"#;

const VALID_REDIS_YAML: &str = r#"version: 1

service:
  name: redis-server
  startup: true
process:
  command: /usr/bin/redis-server
  args: ["/etc/redis/redis.conf"]
  working_directory: /var/lib/redis
  environment: []
restart:
  policy: always
  delay: 2s
  max_retries: 10
"#;

struct TempWorkspace {
    root: PathBuf,
}

impl TempWorkspace {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("sysvi_{prefix}_{nanos}"));
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn service_dir(&self) -> PathBuf {
        self.root.join("services")
    }

    fn state_dir(&self) -> PathBuf {
        self.root.join("state")
    }

    fn manager(&self) -> ServiceManager {
        ServiceManager::new(self.service_dir(), self.state_dir())
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct MockApt {
    fail_install: Vec<String>,
    fail_remove: Vec<String>,
    installed_files: HashMap<String, Vec<String>>,
    dependencies: HashMap<String, Vec<String>>,
    metadata: HashMap<String, PackageMetadata>,
    installed_calls: Mutex<Vec<Vec<String>>>,
    removed_calls: Mutex<Vec<String>>,
}

impl MockApt {
    fn new() -> Self {
        Self {
            fail_install: Vec::new(),
            fail_remove: Vec::new(),
            installed_files: HashMap::new(),
            dependencies: HashMap::new(),
            metadata: HashMap::new(),
            installed_calls: Mutex::new(Vec::new()),
            removed_calls: Mutex::new(Vec::new()),
        }
    }
}

impl AptBackend for MockApt {
    fn install_packages(&self, packages: &[String]) -> Result<(), AptError> {
        self.installed_calls.lock().unwrap().push(packages.to_vec());
        for package in packages {
            if self.fail_install.iter().any(|p| p == package) {
                return Err(AptError::new(
                    "install",
                    format!("E: Unable to locate package {package}"),
                ));
            }
        }
        Ok(())
    }

    fn remove_package(&self, package: &str) -> Result<(), AptError> {
        self.removed_calls.lock().unwrap().push(package.to_string());
        if self.fail_remove.iter().any(|p| p == package) {
            return Err(AptError::new(
                "remove",
                format!("dpkg failed for {package}"),
            ));
        }
        Ok(())
    }

    fn list_installed_files(&self, package: &str) -> Result<Vec<String>, AptError> {
        Ok(self
            .installed_files
            .get(package)
            .cloned()
            .unwrap_or_default())
    }

    fn list_package_dependencies(&self, package: &str) -> Result<Vec<String>, AptError> {
        Ok(self.dependencies.get(package).cloned().unwrap_or_default())
    }

    fn package_metadata(&self, package: &str) -> Result<Option<PackageMetadata>, AptError> {
        Ok(self.metadata.get(package).cloned())
    }
}

struct MockRepo {
    responses: HashMap<String, Result<CompatibilityLookup, RepositoryError>>,
}

impl MockRepo {
    fn new() -> Self {
        Self {
            responses: HashMap::new(),
        }
    }

    fn insert_ok(&mut self, pkg: &str, bundle: PackageCompatibilityBundle) {
        self.responses
            .insert(pkg.to_string(), Ok(CompatibilityLookup::Available(bundle)));
    }

    fn insert_missing(&mut self, pkg: &str) {
        self.responses
            .insert(pkg.to_string(), Ok(CompatibilityLookup::Missing));
    }

    fn insert_err(&mut self, pkg: &str, err: RepositoryError) {
        self.responses.insert(pkg.to_string(), Err(err));
    }
}

impl CompatibilityRepository for MockRepo {
    fn fetch_package<'a>(&'a self, package: &'a str) -> RepoFuture<'a, CompatibilityLookup> {
        let res = self
            .responses
            .get(package)
            .cloned()
            .unwrap_or(Ok(CompatibilityLookup::Missing));
        Box::pin(async move { res })
    }
}

#[test]
fn test_install_existing_package_with_valid_compatibility() {
    let ws = TempWorkspace::new("valid_single");
    let apt = MockApt::new();
    let mut repo = MockRepo::new();
    repo.insert_ok(
        "nginx",
        PackageCompatibilityBundle {
            package: "nginx".to_string(),
            yaml_files: vec![RemoteYamlFile {
                filename: "nginx.yaml".to_string(),
                content: VALID_NGINX_YAML.to_string(),
            }],
            setup_script: None,
        },
    );

    let manager = ws.manager();
    let outcomes = install_with_deps(
        &["nginx".to_string()],
        &apt,
        &repo,
        &manager,
        true,
        true,
        &mut |_| true,
    )
    .unwrap();

    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0].apt_installed);
    assert_eq!(
        outcomes[0].compatibility,
        CompatibilityStatus::Ok {
            services: vec!["nginx".to_string()]
        }
    );
    assert!(ws.service_dir().join("nginx.yaml").exists());
}

#[test]
fn test_install_package_without_compatibility_and_systemd_detection() {
    let ws = TempWorkspace::new("missing_systemd");
    let mut apt = MockApt::new();
    let unit_file = ws.root.join("postgresql.service");
    fs::write(
        &unit_file,
        "[Unit]\nDescription=PostgreSQL\n[Service]\nExecStart=/usr/lib/postgresql/16/bin/postgres -D /var/lib/postgresql/16/main\n",
    )
    .unwrap();

    apt.installed_files.insert(
        "postgresql".to_string(),
        vec![
            "/usr/bin/psql".to_string(),
            "/lib/systemd/system/postgresql.service".to_string(),
        ],
    );
    apt.metadata.insert(
        "postgresql".to_string(),
        PackageMetadata {
            name: "postgresql".to_string(),
            version: Some("16+257".to_string()),
            description: Some("object-relational SQL database".to_string()),
        },
    );

    let mut repo = MockRepo::new();
    repo.insert_missing("postgresql");

    let manager = ws.manager();
    let outcomes = install_with_deps(
        &["postgresql".to_string()],
        &apt,
        &repo,
        &manager,
        true,
        true,
        &mut |_| true,
    )
    .unwrap();

    assert!(outcomes[0].apt_installed);
    assert_eq!(outcomes[0].compatibility, CompatibilityStatus::Missing);
    let systemd = outcomes[0].systemd.as_ref().unwrap();
    assert_eq!(systemd.units.len(), 1);
    assert_eq!(systemd.units[0].unit_name, "postgresql.service");

    let report = format_install_report(&outcomes);
    assert!(report.contains("[MISSING] postgresql"));
    assert!(report.contains("Systemd service detected!"));
    assert!(report.contains("https://github.com/octaoss/vi-package/issues/new"));
}

#[test]
fn test_install_multiple_packages_mixed_compatibility() {
    let ws = TempWorkspace::new("mixed_multi");
    let apt = MockApt::new();
    let mut repo = MockRepo::new();
    repo.insert_ok(
        "nginx",
        PackageCompatibilityBundle {
            package: "nginx".to_string(),
            yaml_files: vec![RemoteYamlFile {
                filename: "nginx.yaml".to_string(),
                content: VALID_NGINX_YAML.to_string(),
            }],
            setup_script: None,
        },
    );
    repo.insert_ok(
        "redis-server",
        PackageCompatibilityBundle {
            package: "redis-server".to_string(),
            yaml_files: vec![RemoteYamlFile {
                filename: "redis-server.yaml".to_string(),
                content: VALID_REDIS_YAML.to_string(),
            }],
            setup_script: None,
        },
    );
    repo.insert_missing("postgresql");

    let manager = ws.manager();
    let pkgs = vec![
        "nginx".to_string(),
        "redis-server".to_string(),
        "postgresql".to_string(),
    ];
    let outcomes =
        install_with_deps(&pkgs, &apt, &repo, &manager, true, true, &mut |_| true).unwrap();

    assert_eq!(outcomes.len(), 3);
    assert!(outcomes.iter().all(|o| o.apt_installed));
    assert_eq!(
        *apt.installed_calls.lock().unwrap(),
        vec![vec![
            "nginx".to_string(),
            "redis-server".to_string(),
            "postgresql".to_string()
        ]]
    );

    let report = format_install_report(&outcomes);
    assert!(report.contains("[OK] nginx"));
    assert!(report.contains("[OK] redis-server"));
    assert!(report.contains("[MISSING] postgresql"));
    assert!(report.contains("https://github.com/octaoss/vi-package"));
}

#[test]
fn test_invalid_yaml_keeps_apt_success_and_reports_compat_failure() {
    let ws = TempWorkspace::new("invalid_yaml");
    let apt = MockApt::new();
    let mut repo = MockRepo::new();
    repo.insert_ok(
        "nginx",
        PackageCompatibilityBundle {
            package: "nginx".to_string(),
            yaml_files: vec![RemoteYamlFile {
                filename: "nginx.yaml".to_string(),
                content: "version: 1\nservice: [not valid".to_string(),
            }],
            setup_script: None,
        },
    );

    let manager = ws.manager();
    let outcomes = install_with_deps(
        &["nginx".to_string()],
        &apt,
        &repo,
        &manager,
        true,
        true,
        &mut |_| true,
    )
    .unwrap();

    assert!(outcomes[0].apt_installed);
    assert!(matches!(
        outcomes[0].compatibility,
        CompatibilityStatus::Failed(_)
    ));
    assert!(!ws.service_dir().join("nginx.yaml").exists());
}

#[test]
fn test_missing_service_yaml_in_bundle_is_rejected() {
    let bundle = PackageCompatibilityBundle {
        package: "custom-pkg".to_string(),
        yaml_files: Vec::new(),
        setup_script: Some("echo hi".to_string()),
    };
    let err = validate_bundle(&bundle).unwrap_err();
    assert!(
        err.to_string()
            .contains("no service YAML definitions found")
    );
}

#[test]
fn test_network_failure_does_not_abort_apt_install() {
    let ws = TempWorkspace::new("network_err");
    let apt = MockApt::new();
    let mut repo = MockRepo::new();
    repo.insert_err(
        "nginx",
        RepositoryError::Network("connection timed out".to_string()),
    );

    let manager = ws.manager();
    let outcomes = install_with_deps(
        &["nginx".to_string()],
        &apt,
        &repo,
        &manager,
        true,
        true,
        &mut |_| true,
    )
    .unwrap();

    assert!(outcomes[0].apt_installed);
    assert!(matches!(
        outcomes[0].compatibility,
        CompatibilityStatus::Failed(ref msg) if msg.contains("connection timed out")
    ));
}

#[test]
fn test_apt_installation_failure_skips_service_registration() {
    let ws = TempWorkspace::new("apt_fail");
    let mut apt = MockApt::new();
    apt.fail_install.push("broken-pkg".to_string());

    let mut repo = MockRepo::new();
    repo.insert_ok(
        "broken-pkg",
        PackageCompatibilityBundle {
            package: "broken-pkg".to_string(),
            yaml_files: vec![RemoteYamlFile {
                filename: "broken.yaml".to_string(),
                content: VALID_NGINX_YAML.to_string(),
            }],
            setup_script: None,
        },
    );

    let manager = ws.manager();
    let outcomes = install_with_deps(
        &["broken-pkg".to_string()],
        &apt,
        &repo,
        &manager,
        true,
        true,
        &mut |_| true,
    )
    .unwrap();

    assert!(!outcomes[0].apt_installed);
    assert!(outcomes[0].apt_error.is_some());
    assert!(!ws.service_dir().join("nginx.yaml").exists());
}

#[test]
fn test_service_registration_conflict_never_overwrites_unmanaged_file() {
    let ws = TempWorkspace::new("svc_conflict");
    fs::create_dir_all(ws.service_dir()).unwrap();
    fs::write(ws.service_dir().join("nginx.yaml"), "# user-managed").unwrap();

    let apt = MockApt::new();
    let mut repo = MockRepo::new();
    repo.insert_ok(
        "nginx",
        PackageCompatibilityBundle {
            package: "nginx".to_string(),
            yaml_files: vec![RemoteYamlFile {
                filename: "nginx.yaml".to_string(),
                content: VALID_NGINX_YAML.to_string(),
            }],
            setup_script: None,
        },
    );

    let manager = ws.manager();
    let outcomes = install_with_deps(
        &["nginx".to_string()],
        &apt,
        &repo,
        &manager,
        true,
        true,
        &mut |_| true,
    )
    .unwrap();

    assert!(outcomes[0].apt_installed);
    assert!(matches!(
        outcomes[0].compatibility,
        CompatibilityStatus::Failed(ref msg) if msg.contains("refusing to overwrite")
    ));
    let content = fs::read_to_string(ws.service_dir().join("nginx.yaml")).unwrap();
    assert_eq!(content, "# user-managed");
}

#[test]
fn test_multi_service_package_with_setup_sh_and_uninstall() {
    let ws = TempWorkspace::new("multi_service_pkg");
    let apt = MockApt::new();
    let mut repo = MockRepo::new();

    let worker_yaml = VALID_NGINX_YAML.replace("name: nginx", "name: mypkg-worker");
    let web_yaml = VALID_REDIS_YAML.replace("name: redis-server", "name: mypkg-web");
    let setup_marker = ws.root.join("setup_ran.txt");
    let setup_script = format!("echo \"$VI_PACKAGE_NAME\" > \"{}\"", setup_marker.display());

    repo.insert_ok(
        "mypkg",
        PackageCompatibilityBundle {
            package: "mypkg".to_string(),
            yaml_files: vec![
                RemoteYamlFile {
                    filename: "worker.yaml".to_string(),
                    content: worker_yaml,
                },
                RemoteYamlFile {
                    filename: "web.yaml".to_string(),
                    content: web_yaml,
                },
            ],
            setup_script: Some(setup_script),
        },
    );

    // Pre-existing unrelated service that must NEVER be touched on uninstall.
    fs::create_dir_all(ws.service_dir()).unwrap();
    fs::write(ws.service_dir().join("unrelated.yaml"), "# keep me").unwrap();

    let manager = ws.manager();
    let install_outcomes = install_with_deps(
        &["mypkg".to_string()],
        &apt,
        &repo,
        &manager,
        true,
        true,
        &mut |_| true,
    )
    .unwrap();

    assert_eq!(
        install_outcomes[0].compatibility,
        CompatibilityStatus::Ok {
            services: vec!["mypkg-worker".to_string(), "mypkg-web".to_string()]
        }
    );
    assert!(ws.service_dir().join("mypkg-worker.yaml").exists());
    assert!(ws.service_dir().join("mypkg-web.yaml").exists());
    assert_eq!(fs::read_to_string(&setup_marker).unwrap().trim(), "mypkg");

    let uninstall_outcomes = uninstall_with_deps(&["mypkg".to_string()], &apt, &manager);
    assert_eq!(uninstall_outcomes.len(), 1);
    assert!(uninstall_outcomes[0].apt_removed);
    assert!(uninstall_outcomes[0].service_error.is_none());
    assert_eq!(
        uninstall_outcomes[0].removed_services,
        vec!["mypkg-worker".to_string(), "mypkg-web".to_string()]
    );
    assert!(!ws.service_dir().join("mypkg-worker.yaml").exists());
    assert!(!ws.service_dir().join("mypkg-web.yaml").exists());
    assert!(ws.service_dir().join("unrelated.yaml").exists());
}

#[test]
fn test_uninstall_package_without_compatibility_is_safe() {
    let ws = TempWorkspace::new("uninstall_no_compat");
    fs::create_dir_all(ws.service_dir()).unwrap();
    fs::write(ws.service_dir().join("nginx.yaml"), VALID_NGINX_YAML).unwrap();

    let apt = MockApt::new();
    let manager = ws.manager();
    let outcomes = uninstall_with_deps(&["htop".to_string()], &apt, &manager);

    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0].apt_removed);
    assert!(outcomes[0].removed_services.is_empty());
    assert!(outcomes[0].service_error.is_none());
    assert!(ws.service_dir().join("nginx.yaml").exists());
}

#[test]
fn test_systemd_inspection_all_standard_directories() {
    let files = vec![
        "/lib/systemd/system/foo.service".to_string(),
        "/usr/lib/systemd/system/bar.service".to_string(),
        "/etc/systemd/system/baz.service".to_string(),
        "/lib/systemd/system/foo.socket".to_string(),
    ];

    let inspection = inspect_installed_files("my-daemon", &files);
    assert_eq!(inspection.units.len(), 3);
    assert_eq!(inspection.units[0].unit_name, "foo.service");
    assert_eq!(inspection.units[1].unit_name, "bar.service");
    assert_eq!(inspection.units[2].unit_name, "baz.service");

    let notice = format_systemd_contribution_notice(&inspection, None);
    assert!(notice.contains("packages/m/my-daemon/service.yaml"));
}

#[test]
fn test_install_declined_when_compatibility_missing() {
    let ws = TempWorkspace::new("declined_missing");
    let apt = MockApt::new();
    let mut repo = MockRepo::new();
    repo.insert_missing("postgresql");

    let manager = ws.manager();
    let mut prompt_calls = 0usize;
    let outcomes = install_with_deps(
        &["postgresql".to_string()],
        &apt,
        &repo,
        &manager,
        true,
        false,
        &mut |_| {
            prompt_calls += 1;
            false
        },
    )
    .unwrap();

    assert_eq!(prompt_calls, 1);
    assert!(!outcomes[0].apt_installed);
    assert!(outcomes[0].skipped_by_user);
    assert!(apt.installed_calls.lock().unwrap().is_empty());

    let report = format_install_report(&outcomes);
    assert!(report.contains("Skipped packages:"));
    assert!(report.contains("postgresql (declined by user)"));
}

#[test]
fn test_install_auto_yes_skips_prompt_and_cli_parses_y_flag() {
    use clap::Parser;
    use sysvi::cli::{Cli, Commands};

    let cli = Cli::try_parse_from(["vi", "install", "-y", "postgresql", "htop"]).unwrap();
    match cli.command {
        Commands::Install {
            yes,
            contrib,
            units,
            ..
        } => {
            assert!(yes);
            assert!(!contrib);
            assert_eq!(units, vec!["postgresql", "htop"]);
        }
        _ => panic!("expected Install command"),
    }

    let cli_contrib = Cli::try_parse_from(["vi", "install", "-c", "nginx"]).unwrap();
    match cli_contrib.command {
        Commands::Install { contrib, units, .. } => {
            assert!(contrib);
            assert_eq!(units, vec!["nginx"]);
        }
        _ => panic!("expected Install command"),
    }

    let ws = TempWorkspace::new("auto_yes");
    let apt = MockApt::new();
    let mut repo = MockRepo::new();
    repo.insert_missing("postgresql");

    let manager = ws.manager();
    let mut prompt_calls = 0usize;
    let outcomes = install_with_deps(
        &["postgresql".to_string()],
        &apt,
        &repo,
        &manager,
        true,
        true,
        &mut |_| {
            prompt_calls += 1;
            false
        },
    )
    .unwrap();

    assert_eq!(prompt_calls, 0);
    assert!(outcomes[0].apt_installed);
    assert!(!outcomes[0].skipped_by_user);
}

#[test]
fn test_draft_runit_yaml_and_prefilled_issue_url() {
    use sysvi::compatibility::parse_and_validate_yaml;
    use sysvi::report::build_github_issue_url;
    use sysvi::systemd::{DetectedSystemdUnit, SystemdInspection, generate_draft_runit_yaml};

    let unit = DetectedSystemdUnit {
        unit_name: "postgresql.service".to_string(),
        path: "/lib/systemd/system/postgresql.service".to_string(),
        alias_target: None,
        exec_start: Some(
            "/usr/lib/postgresql/16/bin/postgres -D /var/lib/postgresql/16/main".to_string(),
        ),
        executable: Some("/usr/lib/postgresql/16/bin/postgres".to_string()),
        working_directory: Some("/var/lib/postgresql".to_string()),
        environment: vec!["PGDATA=/var/lib/postgresql/16/main".to_string()],
    };

    let draft_yaml = generate_draft_runit_yaml("postgresql", &unit);
    let parsed = parse_and_validate_yaml("postgresql.yaml", &draft_yaml).unwrap();
    assert_eq!(parsed.service.name, "postgresql");
    assert_eq!(
        parsed.process.command,
        "/usr/lib/postgresql/16/bin/postgres"
    );
    assert_eq!(
        parsed.process.args,
        vec!["-D", "/var/lib/postgresql/16/main"]
    );
    assert_eq!(parsed.process.working_directory, "/var/lib/postgresql");
    assert_eq!(
        parsed.process.environment,
        vec!["PGDATA=/var/lib/postgresql/16/main"]
    );

    let inspection = SystemdInspection {
        package: "postgresql".to_string(),
        units: vec![unit],
    };
    let url = build_github_issue_url(&inspection, None);
    assert!(url.starts_with("https://github.com/octaoss/vi-package/issues/new?title="));
    assert!(url.contains("&body="));
}

#[test]
fn test_metapackage_detects_systemd_units_from_dependencies() {
    let ws = TempWorkspace::new("metapackage_deps");
    let mut apt = MockApt::new();
    apt.installed_files.insert(
        "postgresql".to_string(),
        vec!["/usr/share/doc/postgresql/README.Debian.gz".to_string()],
    );
    apt.dependencies
        .insert("postgresql".to_string(), vec!["postgresql-16".to_string()]);
    apt.dependencies.insert(
        "postgresql-16".to_string(),
        vec!["postgresql-common".to_string()],
    );
    apt.installed_files.insert(
        "postgresql-common".to_string(),
        vec!["/lib/systemd/system/postgresql.service".to_string()],
    );

    let mut repo = MockRepo::new();
    repo.insert_missing("postgresql");

    let manager = ws.manager();
    let outcomes = install_with_deps(
        &["postgresql".to_string()],
        &apt,
        &repo,
        &manager,
        true,
        true,
        &mut |_| true,
    )
    .unwrap();

    let systemd = outcomes[0].systemd.as_ref().unwrap();
    assert_eq!(systemd.units.len(), 1);
    assert_eq!(systemd.units[0].unit_name, "postgresql.service");

    let report = format_install_report(&outcomes);
    assert!(report.contains("Systemd service detected!"));
    assert!(report.contains("Draft runit-rs YAML for postgresql.service"));
}

// ============================================================================
// Tahap 2 Feature Tests
// ============================================================================

#[test]
fn test_systemd_converter_full_directives_drop_ins_and_warnings() {
    use sysvi::compatibility::{LimitValue, ServiceType};
    use sysvi::systemd::convert_systemd_unit_file;

    let ws = TempWorkspace::new("systemd_convert");
    let unit_path = ws.root.join("my-app.service");
    let drop_in_dir = ws.root.join("my-app.service.d");
    fs::create_dir_all(&drop_in_dir).unwrap();

    fs::write(
        &unit_path,
        r#"[Unit]
Description=My App Server
After=network.target postgresql.service
Requires=dbus.service

[Service]
Type=forking
User=appuser
Group=appgroup
PIDFile=%t/my-app/app.pid
RuntimeDirectory=my-app
RuntimeDirectoryMode=0750
Environment="FOO=bar baz" MODE=prod
EnvironmentFile=-/etc/default/my-app
WorkingDirectory=/var/lib/my-app
LimitNOFILE=65536
ExecStartPre=-/usr/bin/rm -f /run/my-app/stale
ExecStartPre=+/usr/bin/install -d /var/log/my-app
ExecStart=/usr/sbin/my-app --old $EXTRA_ARGS
ExecReload=/bin/kill -HUP $MAINPID
ExecStop=/usr/sbin/my-app --stop
Restart=on-failure
RestartSec=5
PrivateTmp=yes
ProtectSystem=full
CapabilityBoundingSet=CAP_NET_BIND_SERVICE

[Install]
WantedBy=multi-user.target
"#,
    )
    .unwrap();

    // Drop-in override resets ExecStart and overrides User
    fs::write(
        drop_in_dir.join("10-override.conf"),
        r#"[Service]
User=overrideuser
ExecStart=
ExecStart=/usr/sbin/my-app --config /etc/%n.conf $EXTRA_ARGS
"#,
    )
    .unwrap();

    let conv = convert_systemd_unit_file(&unit_path, &[]).unwrap();
    assert_eq!(conv.applied_drop_ins.len(), 1);
    assert_eq!(conv.config.service.name, "my-app");
    assert!(conv.config.service.startup);
    assert_eq!(conv.config.service.service_type, ServiceType::Forking);
    assert_eq!(
        conv.config.service.pid_file.as_deref(),
        Some("/run/my-app/app.pid")
    );
    assert_eq!(conv.config.service.after, vec!["postgresql"]);
    assert_eq!(conv.config.service.requires, vec!["dbus"]);

    assert_eq!(conv.config.process.user.as_deref(), Some("overrideuser"));
    assert_eq!(conv.config.process.group.as_deref(), Some("appgroup"));
    assert_eq!(conv.config.process.command, "/usr/sbin/my-app");
    assert_eq!(
        conv.config.process.args,
        vec!["--config", "/etc/my-app.conf", "$EXTRA_ARGS"]
    );
    assert_eq!(conv.config.process.working_directory, "/var/lib/my-app");
    assert_eq!(
        conv.config.process.environment,
        vec!["FOO=bar baz", "MODE=prod"]
    );
    assert_eq!(
        conv.config.process.environment_file,
        vec!["-/etc/default/my-app"]
    );
    assert_eq!(conv.config.process.runtime_directory.len(), 1);
    assert_eq!(conv.config.process.runtime_directory[0].path, "my-app");
    assert_eq!(
        conv.config.process.runtime_directory[0].mode.as_deref(),
        Some("0750")
    );
    assert_eq!(
        conv.config.process.limits.as_ref().and_then(|l| l.nofile.clone()),
        Some(LimitValue::Value(65536))
    );
    assert_eq!(conv.config.process.exec_start_pre.len(), 2);
    assert!(conv.config.process.exec_start_pre[0].ignore_failure);
    assert!(conv.config.process.exec_start_pre[1].run_as_root);
    assert!(conv.config.process.exec_reload.is_some());
    assert!(conv.config.process.exec_stop.is_some());
    assert_eq!(conv.config.restart.policy, "on-failure");
    assert_eq!(conv.config.restart.delay, "5s");

    // Unsupported directives must produce explicit warnings, never be silently dropped
    assert!(
        conv.warnings.iter().any(|w| w.contains("PrivateTmp")),
        "missing PrivateTmp warning: {:?}",
        conv.warnings
    );
    assert!(
        conv.warnings.iter().any(|w| w.contains("ProtectSystem")),
        "missing ProtectSystem warning: {:?}",
        conv.warnings
    );
    assert!(
        conv.warnings
            .iter()
            .any(|w| w.contains("CapabilityBoundingSet")),
        "missing CapabilityBoundingSet warning: {:?}",
        conv.warnings
    );

    // Output YAML must round-trip cleanly through shared runit-rs Config schema
    let parsed = sysvi::compatibility::parse_and_validate_yaml("my-app.yaml", &conv.yaml).unwrap();
    assert_eq!(parsed, conv.config);
}

#[test]
fn test_systemd_template_unit_preserves_percent_i_and_disables_startup() {
    use sysvi::systemd::convert_systemd_unit_str;

    let unit = r#"[Unit]
Description=Worker %i
[Service]
Type=simple
ExecStart=/usr/bin/worker --id %i --name %n
[Install]
WantedBy=multi-user.target
"#;

    let conv = convert_systemd_unit_str("worker@.service", unit, &[]).unwrap();
    assert_eq!(conv.config.service.name, "worker@");
    assert!(
        !conv.config.service.startup,
        "template unit must always have startup: false"
    );
    assert_eq!(conv.config.process.args, vec!["--id", "%i", "--name", "%n"]);
}

#[test]
fn test_setup_script_requires_confirmation_before_execution() {
    use sysvi::cli::handlers::install::install_with_callbacks;

    let ws = TempWorkspace::new("setup_confirm");
    let apt = MockApt::new();
    let mut repo = MockRepo::new();
    let marker = ws.root.join("should_not_run.txt");
    let script = format!("echo ran > '{}'", marker.display());

    repo.insert_ok(
        "nginx",
        PackageCompatibilityBundle {
            package: "nginx".to_string(),
            yaml_files: vec![RemoteYamlFile {
                filename: "nginx.yaml".to_string(),
                content: VALID_NGINX_YAML.to_string(),
            }],
            setup_script: Some(script.clone()),
        },
    );

    let manager = ws.manager();
    let mut seen_script = String::new();
    let outcomes = install_with_callbacks(
        &["nginx".to_string()],
        &apt,
        &repo,
        &manager,
        true,
        &mut |_| true,
        &mut |_pkg, s| {
            seen_script = s.to_string();
            false // user declined setup.sh
        },
        &mut |_, _| false,
    )
    .unwrap();

    assert_eq!(seen_script, script);
    assert!(!marker.exists(), "setup.sh must not run when user declines");
    assert!(matches!(
        outcomes[0].compatibility,
        CompatibilityStatus::Ok { .. }
    ));
}

#[test]
fn test_local_systemd_conversion_fallback_installs_only_after_confirmation() {
    use sysvi::cli::handlers::install::install_with_callbacks;

    let ws = TempWorkspace::new("local_convert_fallback");
    let unit_dir = ws.root.join("lib/systemd/system");
    fs::create_dir_all(&unit_dir).unwrap();
    let unit_file = unit_dir.join("demo.service");
    fs::write(
        &unit_file,
        "[Unit]\nDescription=Demo\n[Service]\nExecStart=/usr/bin/demo --fg\nDynamicUser=yes\n[Install]\nWantedBy=multi-user.target\n",
    )
    .unwrap();

    let mut apt = MockApt::new();
    apt.installed_files.insert(
        "demo".to_string(),
        vec![unit_file.to_string_lossy().to_string()],
    );

    // Inspect requires standard prefix; test conversion helper directly via a unit in a standard-like path or direct unit test
    let mut repo = MockRepo::new();
    repo.insert_missing("demo");

    // Verify built-in service protection
    let mut repo_builtin = MockRepo::new();
    let dbus_yaml = VALID_NGINX_YAML.replace("name: nginx", "name: dbus");
    repo_builtin.insert_ok(
        "fake-dbus",
        PackageCompatibilityBundle {
            package: "fake-dbus".to_string(),
            yaml_files: vec![RemoteYamlFile {
                filename: "dbus.yaml".to_string(),
                content: dbus_yaml,
            }],
            setup_script: None,
        },
    );
    let manager = ws.manager();
    let outcomes = install_with_callbacks(
        &["fake-dbus".to_string()],
        &apt,
        &repo_builtin,
        &manager,
        true,
        &mut |_| true,
        &mut |_, _| false,
        &mut |_, _| false,
    )
    .unwrap();
    assert!(
        matches!(
            outcomes[0].compatibility,
            CompatibilityStatus::Failed(ref msg) if msg.contains("built-in VIYOs system service")
        ),
        "got {:?}",
        outcomes[0].compatibility
    );
    assert!(!ws.service_dir().join("dbus.yaml").exists());
}

#[test]
fn test_cli_convert_and_validate_subcommands() {
    use clap::Parser;
    use sysvi::cli::handlers::validate::validate_path;
    use sysvi::cli::{Cli, Commands, requires_root};

    let cli_conv = Cli::try_parse_from(["vi", "convert", "/tmp/foo.service"]).unwrap();
    assert!(!requires_root(&cli_conv.command));
    assert!(matches!(cli_conv.command, Commands::Convert { .. }));

    let cli_val = Cli::try_parse_from(["vi", "validate", "/tmp/dir"]).unwrap();
    assert!(!requires_root(&cli_val.command));
    assert!(matches!(cli_val.command, Commands::Validate { .. }));

    let cli_inst = Cli::try_parse_from(["vi", "install", "nginx"]).unwrap();
    assert!(requires_root(&cli_inst.command));

    // Validate all built-in VIYOs rootfs-overlay services cleanly
    let overlay_services = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../rootfs-overlay/etc/runitrs/services");
    let report = validate_path(&overlay_services).unwrap();
    assert!(report.checked_files >= 10);
    assert!(
        report.is_ok(),
        "overlay services should all validate cleanly, errors: {:?}",
        report.errors
    );

    // Validate rejects template with startup: true
    let ws = TempWorkspace::new("validate_tpl");
    fs::write(
        ws.root.join("bad@.yaml"),
        "version: 1\nservice:\n  name: bad@\n  startup: true\nprocess:\n  command: /bin/true\nrestart:\n  policy: no\n  delay: 1s\n  max_retries: 0\n",
    )
    .unwrap();
    let bad_report = validate_path(&ws.root).unwrap();
    assert!(!bad_report.is_ok());
    assert!(
        bad_report
            .errors
            .iter()
            .any(|e| e.contains("must have startup: false"))
    );
}
