use std::fs;
use std::path::{Path, PathBuf};

use crate::systemd::convert_systemd_unit_file;

pub fn convert(
    file: &Path,
    output: Option<&Path>,
    extra_drop_ins: &[PathBuf],
) -> Result<(), Box<dyn std::error::Error>> {
    let result = convert_systemd_unit_file(file, extra_drop_ins)?;

    if !result.applied_drop_ins.is_empty() {
        eprintln!("[vi] Applied drop-in override(s):");
        for p in &result.applied_drop_ins {
            eprintln!("  - {}", p.display());
        }
    }

    if !result.warnings.is_empty() {
        eprintln!("[vi] Conversion warnings ({}):", result.warnings.len());
        for w in &result.warnings {
            eprintln!("  [WARN] {w}");
        }
    }

    if let Some(out_path) = output {
        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(out_path, &result.yaml)?;
        eprintln!("[vi] Wrote converted YAML to {}", out_path.display());
    } else {
        print!("{}", result.yaml);
    }

    Ok(())
}
