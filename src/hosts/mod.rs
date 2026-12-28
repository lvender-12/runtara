use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::project::web::validate_local_domain;

pub const MARKER_PREFIX: &str = "# runtara:";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostsEntryPreview {
    pub domain: String,
    pub ip: String,
    pub line: String,
    pub project_id: String,
    pub already_present: bool,
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostsApplyPlan {
    pub hosts_path: String,
    pub entries_to_add: Vec<String>,
    pub entries_to_remove: Vec<String>,
    pub requires_admin: bool,
    pub explanation: String,
}

pub fn hosts_path() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join(r"System32\drivers\etc\hosts")
}

pub fn marker_for(project_id: &str) -> String {
    format!("{MARKER_PREFIX}{project_id}")
}

pub fn preview_entry(
    project_id: &str,
    domain: &str,
    ip: &str,
) -> Result<HostsEntryPreview, String> {
    validate_local_domain(domain)?;
    if ip != "127.0.0.1" && ip != "::1" {
        return Err("local hosts entries must use 127.0.0.1 or ::1".into());
    }
    if project_id
        .bytes()
        .any(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
    {
        return Err("invalid project id for hosts marker".into());
    }
    let path = hosts_path();
    let text = fs::read_to_string(&path).unwrap_or_default();
    let domain_l = domain.to_ascii_lowercase();
    let mut conflicts = Vec::new();
    let mut already_present = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.split_whitespace().any(|part| part == domain_l) {
            if line.contains(&marker_for(project_id)) {
                already_present = true;
            } else {
                conflicts.push(line.to_owned());
            }
        }
    }
    let line = format!("{ip}\t{domain}\t{}", marker_for(project_id));
    Ok(HostsEntryPreview {
        domain: domain.to_owned(),
        ip: ip.to_owned(),
        line,
        project_id: project_id.to_owned(),
        already_present,
        conflicts,
    })
}

pub fn plan_apply(
    project_id: &str,
    domain: &str,
    ip: &str,
    remove_existing_for_project: bool,
) -> Result<HostsApplyPlan, String> {
    let preview = preview_entry(project_id, domain, ip)?;
    if !preview.conflicts.is_empty() {
        return Err(format!(
            "domain '{}' already exists in the hosts file without a Runtara marker for this project: {}",
            domain,
            preview.conflicts.join(" | ")
        ));
    }
    let path = hosts_path();
    let text = fs::read_to_string(&path).unwrap_or_default();
    let marker = marker_for(project_id);
    let mut entries_to_remove = Vec::new();
    if remove_existing_for_project {
        for line in text.lines() {
            if line.contains(&marker) {
                entries_to_remove.push(line.to_owned());
            }
        }
    }
    let mut entries_to_add = Vec::new();
    if !preview.already_present {
        entries_to_add.push(preview.line);
    }
    let requires_admin = cfg!(windows);
    Ok(HostsApplyPlan {
        hosts_path: path.display().to_string(),
        entries_to_add,
        entries_to_remove,
        requires_admin,
        explanation: if requires_admin {
            "Updating the Windows hosts file requires administrator permission. Runtara will ask the OS for elevation and will not raise privileges silently.".into()
        } else {
            "Hosts file will be updated in place.".into()
        },
    })
}

pub fn apply_plan(plan: &HostsApplyPlan) -> Result<(), String> {
    let path = PathBuf::from(&plan.hosts_path);
    let original = fs::read_to_string(&path)
        .map_err(|e| format!("could not read hosts file {}: {e}", path.display()))?;
    let mut lines: Vec<String> = original.lines().map(str::to_owned).collect();
    if !plan.entries_to_remove.is_empty() {
        lines.retain(|line| !plan.entries_to_remove.iter().any(|r| r == line));
    }
    for add in &plan.entries_to_add {
        if !lines.iter().any(|l| l == add) {
            lines.push(add.clone());
        }
    }
    let mut new_text = lines.join("\n");
    if !new_text.ends_with('\n') {
        new_text.push('\n');
    }
    match write_hosts_atomic(&path, &original, &new_text) {
        Ok(()) => Ok(()),
        Err(error) if plan.requires_admin => {
            #[cfg(windows)]
            {
                let backup_dir = crate::config::paths::app_root().join("config/hosts-backups");
                let _ = fs::create_dir_all(&backup_dir);
                let backup = backup_dir.join(format!(
                    "hosts-{}.bak",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs()
                ));
                let _ = fs::write(&backup, &original);
                crate::platform::windows::write_protected_file_with_elevation(&path, &new_text)
                    .map_err(|elev| {
                        format!(
                            "{error}. Elevation also failed: {elev}. Restore from {} if needed.",
                            backup.display()
                        )
                    })
            }
            #[cfg(not(windows))]
            {
                Err(error)
            }
        }
        Err(error) => Err(error),
    }
}

pub fn remove_project_entries(project_id: &str) -> Result<HostsApplyPlan, String> {
    let path = hosts_path();
    let text = fs::read_to_string(&path).unwrap_or_default();
    let marker = marker_for(project_id);
    let entries_to_remove = text
        .lines()
        .filter(|line| line.contains(&marker))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    Ok(HostsApplyPlan {
        hosts_path: path.display().to_string(),
        entries_to_add: Vec::new(),
        entries_to_remove,
        requires_admin: cfg!(windows),
        explanation: "Only hosts lines marked by Runtara for this project will be removed. Other entries stay untouched.".into(),
    })
}

fn write_hosts_atomic(path: &Path, original: &str, new_text: &str) -> Result<(), String> {
    let backup = path.with_extension("runtara.bak");
    fs::write(&backup, original).map_err(|e| {
        format!(
            "could not write hosts backup {}: {e}. Administrator permission may be required.",
            backup.display()
        )
    })?;
    let temp = path.with_extension(format!("runtara.tmp.{}", std::process::id()));
    fs::write(&temp, new_text).map_err(|e| {
        format!(
            "could not stage hosts update {}: {e}. Administrator permission may be required.",
            temp.display()
        )
    })?;
    fs::rename(&temp, path).map_err(|e| {
        let _ = fs::remove_file(&temp);
        format!(
            "could not replace hosts file {}: {e}. Run Runtara elevated or apply the previewed lines manually, then restore from {} if needed.",
            path.display(),
            backup.display()
        )
    })
}

#[cfg(test)]
#[path = "../../tests/unit/hosts.rs"]
mod tests;
