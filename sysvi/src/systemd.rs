use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use runit_rs::r#struct::config::split_shell_words;

use crate::compatibility::{
    ExecCommand, LimitValue, LimitsConfig, ProcessConfig, RestartConfig, RunitServiceConfig,
    RuntimeDirectoryConfig, ServiceConfig, ServiceType,
};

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversionResult {
    pub unit_name: String,
    pub config: RunitServiceConfig,
    pub yaml: String,
    pub warnings: Vec<String>,
    pub applied_drop_ins: Vec<PathBuf>,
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

/// Convert a systemd `.service` file on disk (plus automatically discovered `.service.d/*.conf`
/// drop-in overrides and any extra drop-in directories provided) into a `runit-rs` config.
pub fn convert_systemd_unit_file(
    unit_path: &Path,
    extra_drop_in_dirs: &[PathBuf],
) -> Result<ConversionResult, String> {
    let unit_name = unit_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("invalid unit path '{}'", unit_path.display()))?
        .to_string();

    let base_content = fs::read_to_string(unit_path)
        .map_err(|e| format!("failed to read '{}': {e}", unit_path.display()))?;

    let mut drop_in_files = discover_drop_in_files(unit_path, &unit_name);
    for dir in extra_drop_in_dirs {
        collect_conf_files_from_dir(dir, &mut drop_in_files);
    }

    let mut drop_in_contents = Vec::new();
    let mut applied_drop_ins = Vec::new();
    for conf_path in drop_in_files {
        match fs::read_to_string(&conf_path) {
            Ok(content) => {
                applied_drop_ins.push(conf_path);
                drop_in_contents.push(content);
            }
            Err(e) => {
                return Err(format!(
                    "failed to read drop-in '{}': {e}",
                    conf_path.display()
                ));
            }
        }
    }

    let mut result = convert_systemd_unit_str(&unit_name, &base_content, &drop_in_contents)?;
    result.applied_drop_ins = applied_drop_ins;
    Ok(result)
}

fn discover_drop_in_files(unit_path: &Path, unit_name: &str) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let drop_in_dir_name = format!("{unit_name}.d");

    // Standard systemd search order (lowest to highest priority)
    for prefix in [
        "/usr/lib/systemd/system",
        "/lib/systemd/system",
        "/etc/systemd/system",
    ] {
        let candidate = Path::new(prefix).join(&drop_in_dir_name);
        if candidate.is_dir() && !dirs.contains(&candidate) {
            dirs.push(candidate);
        }
    }

    // Sibling `<unit>.service.d/` directory (useful for standalone files & tests)
    if let Some(parent) = unit_path.parent() {
        let sibling = parent.join(&drop_in_dir_name);
        if sibling.is_dir() && !dirs.contains(&sibling) {
            dirs.push(sibling);
        }
    }

    // Deduplicate by filename so higher-priority drop-in overrides same-named lower-priority one,
    // then sort lexically as systemd does.
    let mut by_name: std::collections::BTreeMap<String, PathBuf> =
        std::collections::BTreeMap::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("conf"))
            .collect();
        files.sort();
        for f in files {
            if let Some(fname) = f.file_name().and_then(|n| n.to_str()) {
                by_name.insert(fname.to_string(), f);
            }
        }
    }

    by_name.into_values().collect()
}

fn collect_conf_files_from_dir(dir: &Path, out: &mut Vec<PathBuf>) {
    if !dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("conf"))
        .collect();
    files.sort();
    for f in files {
        if !out.contains(&f) {
            out.push(f);
        }
    }
}

/// Convert systemd `.service` text + optional drop-in override texts into a `runit-rs` config.
pub fn convert_systemd_unit_str(
    unit_name: &str,
    base_content: &str,
    drop_ins: &[String],
) -> Result<ConversionResult, String> {
    let service_name = unit_name
        .strip_suffix(".service")
        .unwrap_or(unit_name)
        .trim()
        .to_string();

    if service_name.is_empty() {
        return Err("unit name is empty".to_string());
    }

    let is_template = service_name.ends_with('@');
    let mut warnings: Vec<String> = Vec::new();
    let mut seen_warnings: BTreeSet<String> = BTreeSet::new();
    let mut add_warn = |msg: String| {
        if seen_warnings.insert(msg.clone()) {
            warnings.push(msg);
        }
    };

    // Parsed state
    let mut after: Vec<String> = Vec::new();
    let mut requires: Vec<String> = Vec::new();
    let mut service_type = ServiceType::Simple;
    let mut pid_file: Option<String> = None;
    let mut remain_after_exit: Option<bool> = None;
    let mut user: Option<String> = None;
    let mut group: Option<String> = None;
    let mut working_directory = String::new();
    let mut environment: Vec<String> = Vec::new();
    let mut environment_file: Vec<String> = Vec::new();
    let mut runtime_dirs: Vec<String> = Vec::new();
    let mut runtime_dir_mode: Option<String> = None;
    let mut exec_start_list: Vec<String> = Vec::new();
    let mut exec_start_pre: Vec<ExecCommand> = Vec::new();
    let mut exec_start_post: Vec<ExecCommand> = Vec::new();
    let mut exec_stop: Option<ExecCommand> = None;
    let mut exec_reload: Option<ExecCommand> = None;
    let mut restart_policy = "no".to_string();
    let mut restart_delay = "3s".to_string();
    let mut restart_max_retries: u32 = 0;
    let mut stop_timeout: Option<String> = None;
    let mut limits = LimitsConfig::default();
    let mut wanted_by_boot = false;

    let all_docs = std::iter::once(base_content).chain(drop_ins.iter().map(String::as_str));

    for doc in all_docs {
        let mut current_section = String::new();
        for (key, raw_val) in parse_ini_directives(doc) {
            if key == "__SECTION__" {
                current_section = raw_val;
                continue;
            }
            let val = expand_static_specifiers(&raw_val, &service_name, is_template);

            match (current_section.as_str(), key.as_str()) {
                ("Unit", "Description") | ("Unit", "Documentation") => {}
                ("Unit", "After") => {
                    if val.is_empty() {
                        after.clear();
                    } else {
                        for tok in val.split_whitespace() {
                            if let Some(svc) = normalize_systemd_dep(tok) {
                                if !after.contains(&svc) {
                                    after.push(svc);
                                }
                            }
                        }
                    }
                }
                ("Unit", "Requires") => {
                    if val.is_empty() {
                        requires.clear();
                    } else {
                        for tok in val.split_whitespace() {
                            if let Some(svc) = normalize_systemd_dep(tok) {
                                if !requires.contains(&svc) {
                                    requires.push(svc);
                                }
                            }
                        }
                    }
                }
                ("Unit", "Wants") => {
                    if !val.is_empty() {
                        let non_targets: Vec<String> = val
                            .split_whitespace()
                            .filter_map(normalize_systemd_dep)
                            .collect();
                        if !non_targets.is_empty() {
                            add_warn(format!(
                                "Directive 'Wants={}' has no exact equivalent; review whether {} should be in after/requires",
                                val,
                                non_targets.join(", ")
                            ));
                        }
                    }
                }
                ("Unit", other) => {
                    add_warn(format!("Unsupported [Unit] directive '{other}={raw_val}'"));
                }

                ("Service", "Type") => match val.to_lowercase().as_str() {
                    "simple" | "exec" | "idle" => service_type = ServiceType::Simple,
                    "oneshot" => service_type = ServiceType::Oneshot,
                    "forking" => service_type = ServiceType::Forking,
                    "notify" | "notify-reload" => {
                        service_type = ServiceType::Simple;
                        add_warn(format!(
                            "Type={val} mapped to 'simple' (sd_notify is not supported by runit-rs; consider adding service.readiness)"
                        ));
                    }
                    "dbus" => {
                        service_type = ServiceType::Simple;
                        add_warn(
                            "Type=dbus mapped to 'simple' (D-Bus name readiness not automatic; consider adding service.readiness)".to_string(),
                        );
                    }
                    other => {
                        add_warn(format!(
                            "Unknown Service Type='{other}', defaulting to 'simple'"
                        ));
                        service_type = ServiceType::Simple;
                    }
                },
                ("Service", "PIDFile") => {
                    if val.is_empty() {
                        pid_file = None;
                    } else {
                        pid_file = Some(val);
                    }
                }
                ("Service", "RemainAfterExit") => {
                    remain_after_exit = Some(parse_systemd_bool(&val));
                }
                ("Service", "User") => {
                    user = if val.is_empty() { None } else { Some(val) };
                }
                ("Service", "Group") => {
                    group = if val.is_empty() { None } else { Some(val) };
                }
                ("Service", "WorkingDirectory") => {
                    let cleaned = val.strip_prefix('-').unwrap_or(&val).trim();
                    working_directory = cleaned.to_string();
                }
                ("Service", "Environment") => {
                    if val.is_empty() {
                        environment.clear();
                    } else {
                        for tok in split_shell_words(&val) {
                            if tok.contains('=') {
                                environment.push(tok);
                            } else {
                                add_warn(format!(
                                    "Ignored malformed Environment token '{tok}'"
                                ));
                            }
                        }
                    }
                }
                ("Service", "EnvironmentFile") => {
                    if val.is_empty() {
                        environment_file.clear();
                    } else {
                        environment_file.push(val);
                    }
                }
                ("Service", "RuntimeDirectory") => {
                    if val.is_empty() {
                        runtime_dirs.clear();
                    } else {
                        for tok in val.split_whitespace() {
                            if !runtime_dirs.contains(&tok.to_string()) {
                                runtime_dirs.push(tok.to_string());
                            }
                        }
                    }
                }
                ("Service", "RuntimeDirectoryMode") => {
                    runtime_dir_mode = if val.is_empty() { None } else { Some(val) };
                }
                ("Service", "ExecStart") => {
                    if val.is_empty() {
                        exec_start_list.clear();
                    } else {
                        exec_start_list.push(val);
                    }
                }
                ("Service", "ExecStartPre") => {
                    if val.is_empty() {
                        exec_start_pre.clear();
                    } else if let Some((cmd, warn)) = parse_systemd_exec(&val) {
                        if let Some(w) = warn {
                            add_warn(w);
                        }
                        exec_start_pre.push(cmd);
                    }
                }
                ("Service", "ExecStartPost") => {
                    if val.is_empty() {
                        exec_start_post.clear();
                    } else if let Some((cmd, warn)) = parse_systemd_exec(&val) {
                        if let Some(w) = warn {
                            add_warn(w);
                        }
                        exec_start_post.push(cmd);
                    }
                }
                ("Service", "ExecStop") => {
                    if val.is_empty() {
                        exec_stop = None;
                    } else if let Some((cmd, warn)) = parse_systemd_exec(&val) {
                        if let Some(w) = warn {
                            add_warn(w);
                        }
                        exec_stop = Some(cmd);
                    }
                }
                ("Service", "ExecReload") => {
                    if val.is_empty() {
                        exec_reload = None;
                    } else if let Some((cmd, warn)) = parse_systemd_exec(&val) {
                        if let Some(w) = warn {
                            add_warn(w);
                        }
                        exec_reload = Some(cmd);
                    }
                }
                ("Service", "Restart") => match val.to_lowercase().as_str() {
                    "no" => {
                        restart_policy = "no".to_string();
                        restart_max_retries = 0;
                    }
                    "always" => {
                        restart_policy = "always".to_string();
                        restart_max_retries = 10;
                    }
                    "on-failure" | "on-abnormal" | "on-abort" | "on-watchdog" => {
                        restart_policy = "on-failure".to_string();
                        restart_max_retries = 5;
                    }
                    "on-success" => {
                        restart_policy = "always".to_string();
                        restart_max_retries = 5;
                        add_warn(
                            "Restart=on-success mapped approximately to 'always'".to_string(),
                        );
                    }
                    other => {
                        add_warn(format!(
                            "Unsupported Restart='{other}', defaulting to 'on-failure'"
                        ));
                        restart_policy = "on-failure".to_string();
                        restart_max_retries = 5;
                    }
                },
                ("Service", "RestartSec") => {
                    if let Some(d) = normalize_systemd_duration(&val) {
                        restart_delay = d;
                    } else {
                        add_warn(format!(
                            "Could not parse RestartSec='{val}', keeping default '{restart_delay}'"
                        ));
                    }
                }
                ("Service", "TimeoutStopSec") => {
                    if let Some(d) = normalize_systemd_duration(&val) {
                        stop_timeout = Some(d);
                    } else {
                        add_warn(format!("Could not parse TimeoutStopSec='{val}'"));
                    }
                }
                ("Service", "LimitNOFILE") => match LimitValue::parse(&val) {
                    Ok(lv) => limits.nofile = Some(lv),
                    Err(e) => add_warn(format!("Invalid LimitNOFILE='{val}': {e}")),
                },
                ("Service", "LimitNPROC") => match LimitValue::parse(&val) {
                    Ok(lv) => limits.nproc = Some(lv),
                    Err(e) => add_warn(format!("Invalid LimitNPROC='{val}': {e}")),
                },
                ("Service", "LimitMEMLOCK") => match LimitValue::parse(&val) {
                    Ok(lv) => limits.memlock = Some(lv),
                    Err(e) => add_warn(format!("Invalid LimitMEMLOCK='{val}': {e}")),
                },
                ("Service", "LimitCORE") => match LimitValue::parse(&val) {
                    Ok(lv) => limits.core = Some(lv),
                    Err(e) => add_warn(format!("Invalid LimitCORE='{val}': {e}")),
                },
                ("Service", "LimitSTACK") => match LimitValue::parse(&val) {
                    Ok(lv) => limits.stack = Some(lv),
                    Err(e) => add_warn(format!("Invalid LimitSTACK='{val}': {e}")),
                },
                ("Service", other) => {
                    add_warn(format!(
                        "Unsupported [Service] directive '{other}={raw_val}'"
                    ));
                }

                ("Install", "WantedBy") | ("Install", "RequiredBy") => {
                    if val.split_whitespace().any(|t| {
                        matches!(
                            t,
                            "multi-user.target" | "default.target" | "graphical.target"
                        )
                    }) {
                        wanted_by_boot = true;
                    }
                }
                ("Install", "Alias") | ("Install", "Also") | ("Install", "DefaultInstance") => {}
                ("Install", other) => {
                    add_warn(format!(
                        "Unsupported [Install] directive '{other}={raw_val}'"
                    ));
                }

                (sec, other) => {
                    add_warn(format!(
                        "Unsupported [{sec}] directive '{other}={raw_val}'"
                    ));
                }
            }
        }
    }

    if exec_start_list.is_empty() {
        return Err(format!("unit '{unit_name}' has no ExecStart directive"));
    }

    if exec_start_list.len() > 1 {
        add_warn(format!(
            "Unit defines {} ExecStart commands; only the first is mapped to process.command (others moved to exec_start_post)",
            exec_start_list.len()
        ));
        for extra in exec_start_list.iter().skip(1) {
            if let Some((cmd, warn)) = parse_systemd_exec(extra) {
                if let Some(w) = warn {
                    add_warn(w);
                }
                exec_start_post.push(cmd);
            }
        }
    }

    let (main_exec, main_warn) = parse_systemd_exec(&exec_start_list[0])
        .ok_or_else(|| format!("unit '{unit_name}' has empty ExecStart"))?;
    if let Some(w) = main_warn {
        add_warn(w);
    }
    if main_exec.ignore_failure {
        add_warn(
            "ExecStart '-' prefix (ignore failure) is not enforced on main process.command"
                .to_string(),
        );
    }

    let runtime_directory: Vec<RuntimeDirectoryConfig> = runtime_dirs
        .into_iter()
        .map(|path| RuntimeDirectoryConfig {
            path,
            mode: runtime_dir_mode.clone(),
            user: None,
            group: None,
        })
        .collect();

    if service_type == ServiceType::Forking && pid_file.is_none() {
        add_warn(
            "Type=forking without PIDFile: runit-rs cannot track the forked daemon PID; prefer foreground mode or specify pid_file".to_string(),
        );
    }

    let config = RunitServiceConfig {
        version: 1,
        service: ServiceConfig {
            name: service_name,
            // Templates must never be auto-started as literal `foo@`
            startup: if is_template { false } else { wanted_by_boot },
            service_type,
            after,
            requires,
            pid_file,
            remain_after_exit,
            readiness: None,
        },
        process: ProcessConfig {
            command: main_exec.command,
            args: main_exec.args,
            working_directory,
            environment,
            environment_file,
            user,
            group,
            runtime_directory,
            limits: if limits.is_empty() {
                None
            } else {
                Some(limits)
            },
            exec_start_pre,
            exec_start_post,
            exec_stop,
            exec_reload,
            stop_timeout,
        },
        restart: RestartConfig {
            policy: restart_policy,
            delay: restart_delay,
            max_retries: restart_max_retries,
        },
    };

    let yaml = serde_yaml::to_string(&config)
        .map_err(|e| format!("failed to serialize converted YAML: {e}"))?;

    Ok(ConversionResult {
        unit_name: unit_name.to_string(),
        config,
        yaml,
        warnings,
        applied_drop_ins: Vec::new(),
    })
}

/// Parse systemd INI lines, joining backslash-continued lines cleanly.
fn parse_ini_directives(content: &str) -> Vec<(String, String)> {
    let mut logical_lines = Vec::new();
    let mut acc = String::new();
    let mut continuing = false;

    for raw_line in content.lines() {
        let trimmed_start = raw_line.trim_start();
        if !continuing && (trimmed_start.is_empty() || trimmed_start.starts_with('#') || trimmed_start.starts_with(';')) {
            continue;
        }
        if continuing && (trimmed_start.starts_with('#') || trimmed_start.starts_with(';')) {
            // Comments inside line continuations are ignored by systemd
            continue;
        }

        if let Some(stripped) = raw_line.strip_suffix('\\') {
            if continuing {
                acc.push(' ');
                acc.push_str(stripped.trim());
            } else {
                acc.push_str(stripped.trim_end());
                continuing = true;
            }
        } else if continuing {
            acc.push(' ');
            acc.push_str(raw_line.trim());
            logical_lines.push(std::mem::take(&mut acc));
            continuing = false;
        } else {
            logical_lines.push(raw_line.trim().to_string());
        }
    }
    if continuing && !acc.is_empty() {
        logical_lines.push(acc);
    }

    let mut directives = Vec::new();
    for line in logical_lines {
        if line.starts_with('[') && line.ends_with(']') {
            let section = line[1..line.len() - 1].trim().to_string();
            directives.push(("__SECTION__".to_string(), section));
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            directives.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    directives
}

fn parse_systemd_exec(raw: &str) -> Option<(ExecCommand, Option<String>)> {
    let mut s = raw.trim();
    let mut ignore_failure = false;
    let mut run_as_root = false;
    let mut warn: Option<String> = None;

    while let Some(first) = s.chars().next() {
        match first {
            '-' => {
                ignore_failure = true;
                s = &s[1..];
            }
            '+' => {
                run_as_root = true;
                s = &s[1..];
            }
            '@' | '!' | ':' => {
                warn = Some(format!(
                    "Systemd Exec prefix '{first}' in '{raw}' has no direct equivalent in runit-rs"
                ));
                s = &s[1..];
            }
            _ => break,
        }
    }

    let mut words = split_shell_words(s.trim());
    if words.is_empty() {
        return None;
    }
    let command = words.remove(0);
    Some((
        ExecCommand {
            command,
            args: words,
            ignore_failure,
            run_as_root,
        },
        warn,
    ))
}

fn normalize_systemd_dep(tok: &str) -> Option<String> {
    let tok = tok.trim();
    if tok.is_empty() {
        return None;
    }
    // Skip systemd virtual targets, sockets, mounts, slices, and systemd-* helper units
    if tok.ends_with(".target")
        || tok.ends_with(".mount")
        || tok.ends_with(".socket")
        || tok.ends_with(".slice")
        || tok.ends_with(".path")
        || tok.starts_with("systemd-")
    {
        return None;
    }
    let stripped = tok.strip_suffix(".service").unwrap_or(tok);
    if stripped.is_empty() || stripped.starts_with("systemd-") {
        return None;
    }
    Some(stripped.to_string())
}

fn parse_systemd_bool(val: &str) -> bool {
    matches!(
        val.trim().to_lowercase().as_str(),
        "1" | "yes" | "true" | "on"
    )
}

fn normalize_systemd_duration(val: &str) -> Option<String> {
    let s = val.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(secs) = s.parse::<u64>() {
        return Some(format!("{secs}s"));
    }
    if let Some(n) = s.strip_suffix("ms").and_then(|x| x.trim().parse::<u64>().ok()) {
        return Some(format!("{n}ms"));
    }
    if let Some(n) = s
        .strip_suffix("sec")
        .or_else(|| s.strip_suffix('s'))
        .and_then(|x| x.trim().parse::<u64>().ok())
    {
        return Some(format!("{n}s"));
    }
    if let Some(n) = s
        .strip_suffix("min")
        .or_else(|| s.strip_suffix('m'))
        .and_then(|x| x.trim().parse::<u64>().ok())
    {
        return Some(format!("{n}m"));
    }
    if let Some(n) = s
        .strip_suffix("h")
        .or_else(|| s.strip_suffix("hr"))
        .and_then(|x| x.trim().parse::<u64>().ok())
    {
        return Some(format!("{n}h"));
    }
    // Handle fractional seconds like "0.5s" or "1.5" -> ms
    let numeric_part = s.strip_suffix('s').unwrap_or(s).trim();
    if let Ok(f) = numeric_part.parse::<f64>() {
        if f >= 0.0 {
            let ms = (f * 1000.0).round() as u64;
            return Some(format!("{ms}ms"));
        }
    }
    None
}

/// Expand static systemd specifiers (`%t`, `%L`, `%S`, `%E`, and for non-templates `%n`, `%N`, `%p`, `%P`).
/// For template units (`foo@.service`), keep `%i`, `%I`, `%n`, `%p`, `%%` intact for runit-rs runtime instantiation.
fn expand_static_specifiers(input: &str, service_name: &str, is_template: bool) -> String {
    if !input.contains('%') {
        return input.to_string();
    }
    let prefix = service_name.strip_suffix('@').unwrap_or(service_name);
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            match chars.peek().copied() {
                Some('t') => {
                    chars.next();
                    out.push_str("/run");
                }
                Some('L') => {
                    chars.next();
                    out.push_str("/var/log");
                }
                Some('S') => {
                    chars.next();
                    out.push_str("/var/lib");
                }
                Some('E') => {
                    chars.next();
                    out.push_str("/etc");
                }
                Some('n') | Some('N') if !is_template => {
                    chars.next();
                    out.push_str(service_name);
                }
                Some('p') | Some('P') if !is_template => {
                    chars.next();
                    out.push_str(prefix);
                }
                Some('%') if !is_template => {
                    chars.next();
                    out.push('%');
                }
                Some(other) => {
                    chars.next();
                    out.push('%');
                    out.push(other);
                }
                None => out.push('%'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn extract_exec_start(unit_content: &str) -> Option<String> {
    for (k, v) in parse_ini_directives(unit_content) {
        if k == "ExecStart" && !v.is_empty() {
            let cleaned = v.trim_start_matches(['-', '@', '+', '!']);
            return Some(cleaned.trim().to_string());
        }
    }
    None
}

fn extract_working_directory(unit_content: &str) -> Option<String> {
    for (k, v) in parse_ini_directives(unit_content) {
        if k == "WorkingDirectory" && !v.is_empty() {
            return Some(v.strip_prefix('-').unwrap_or(&v).trim().to_string());
        }
    }
    None
}

fn extract_environment(unit_content: &str) -> Vec<String> {
    let mut vars = Vec::new();
    for (k, v) in parse_ini_directives(unit_content) {
        if k == "Environment" {
            if v.is_empty() {
                vars.clear();
            } else {
                for token in split_shell_words(&v) {
                    if token.contains('=') {
                        vars.push(token);
                    }
                }
            }
        }
    }
    vars
}

fn extract_executable(exec_start: &str) -> Option<String> {
    split_shell_words(exec_start).into_iter().next()
}

/// Generates a draft `runit-rs` YAML configuration from a detected systemd unit.
/// Uses the full converter when the unit file exists on disk, falling back to the
/// extracted summary fields (e.g. in unit tests with mocked paths).
pub fn generate_draft_runit_yaml(package: &str, unit: &DetectedSystemdUnit) -> String {
    let path = Path::new(&unit.path);
    if path.is_file() {
        if let Ok(converted) = convert_systemd_unit_file(path, &[]) {
            return converted.yaml;
        }
    }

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
            service_type: ServiceType::Simple,
            after: Vec::new(),
            requires: Vec::new(),
            pid_file: None,
            remain_after_exit: None,
            readiness: None,
        },
        process: ProcessConfig {
            command,
            args: words,
            working_directory: unit
                .working_directory
                .clone()
                .unwrap_or_else(|| ".".to_string()),
            environment: unit.environment.clone(),
            environment_file: Vec::new(),
            user: None,
            group: None,
            runtime_directory: Vec::new(),
            limits: None,
            exec_start_pre: Vec::new(),
            exec_start_post: Vec::new(),
            exec_stop: None,
            exec_reload: None,
            stop_timeout: None,
        },
        restart: RestartConfig {
            policy: "on-failure".to_string(),
            delay: "3s".to_string(),
            max_retries: 5,
        },
    };

    serde_yaml::to_string(&config).unwrap_or_default()
}
