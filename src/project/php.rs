use std::path::{Path, PathBuf};

use super::env::validate_project_root;
use super::model::{ProjectPhpConfig, ProjectProfile};
use crate::package::manager;

#[derive(Debug, Clone)]
pub struct PhpConfigPreview {
    pub target_ini: PathBuf,
    pub backup_ini: PathBuf,
    pub contents: String,
    pub changes: Vec<String>,
}

pub fn project_php_install_dir(project: &ProjectProfile) -> Result<PathBuf, String> {
    let version = project
        .runtime("php")
        .ok_or_else(|| "this project has no PHP version selected".to_owned())?;
    manager::installed_package_dir("php", Some(version))
}

pub fn validate_php_size(value: &str) -> Result<(), String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("size value is empty".into());
    }
    let (num, unit) = if let Some(last) = value.chars().last() {
        if last.is_ascii_alphabetic() {
            (
                &value[..value.len() - last.len_utf8()],
                last.to_ascii_uppercase(),
            )
        } else {
            (value, 'B')
        }
    } else {
        return Err("size value is empty".into());
    };
    if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("invalid PHP size '{value}' (examples: 128M, 2G)"));
    }
    if !matches!(unit, 'B' | 'K' | 'M' | 'G') {
        return Err(format!("unsupported PHP size unit in '{value}'"));
    }
    Ok(())
}

pub fn validate_extension_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(format!("invalid PHP extension name '{name}'"));
    }
    Ok(())
}

pub fn prepare_project_php_ini(project: &ProjectProfile) -> Result<PhpConfigPreview, String> {
    let install_dir = project_php_install_dir(project)?;
    let cfg = &project.php;
    validate_php_config(cfg)?;

    let project_config_dir = crate::config::paths::app_root()
        .join("config/projects")
        .join(&project.id);
    std::fs::create_dir_all(&project_config_dir)
        .map_err(|e| format!("could not create project PHP config dir: {e}"))?;
    let target_ini = if let Some(custom) = cfg.ini_path.as_deref().filter(|s| !s.trim().is_empty())
    {
        resolve_ini_path(project, custom)?
    } else {
        project_config_dir.join("php.ini")
    };
    let backup_ini = PathBuf::from(format!("{}.bak", target_ini.display()));

    let mut changes = Vec::new();
    let ext_dir = install_dir.join("ext");
    let sessions = project_config_dir.join("sessions");
    std::fs::create_dir_all(&sessions)
        .map_err(|e| format!("could not create PHP sessions dir: {e}"))?;
    let normalize = |path: PathBuf| path.to_string_lossy().replace('\\', "/");

    let mut contents = String::from("[PHP]\n");
    contents.push_str(&format!(
        "extension_dir = \"{}\"\n",
        normalize(ext_dir.clone())
    ));
    contents.push_str(&format!(
        "error_log = \"{}\"\n",
        normalize(
            crate::config::paths::app_root()
                .join("logs")
                .join(format!("php-{}.log", project.id))
        )
    ));
    contents.push_str("log_errors = On\ndisplay_errors = Off\ncgi.fix_pathinfo = 1\n");
    contents.push_str(&format!(
        "session.save_path = \"{}\"\n",
        normalize(sessions)
    ));

    if let Some(limit) = &cfg.memory_limit {
        contents.push_str(&format!("memory_limit = {limit}\n"));
        changes.push(format!("memory_limit = {limit}"));
    }
    if let Some(limit) = &cfg.upload_max_filesize {
        contents.push_str(&format!("upload_max_filesize = {limit}\n"));
        changes.push(format!("upload_max_filesize = {limit}"));
    }
    if let Some(limit) = &cfg.post_max_size {
        contents.push_str(&format!("post_max_size = {limit}\n"));
        changes.push(format!("post_max_size = {limit}"));
    }

    let extensions = if cfg.extensions.is_empty() {
        vec![
            "mysqli".into(),
            "mbstring".into(),
            "openssl".into(),
            "curl".into(),
            "zip".into(),
            "fileinfo".into(),
        ]
    } else {
        cfg.extensions.clone()
    };
    for extension in &extensions {
        validate_extension_name(extension)?;
        let dll = ext_dir.join(format!("php_{extension}.dll"));
        if dll.is_file() {
            contents.push_str(&format!("extension={extension}\n"));
            changes.push(format!("enable extension {extension}"));
        } else {
            changes.push(format!(
                "skip missing extension {extension} ({})",
                dll.display()
            ));
        }
    }

    Ok(PhpConfigPreview {
        target_ini,
        backup_ini,
        contents,
        changes,
    })
}

pub fn apply_project_php_ini(preview: &PhpConfigPreview) -> Result<(), String> {
    if let Some(parent) = preview.target_ini.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
    }
    if preview.target_ini.is_file() {
        std::fs::copy(&preview.target_ini, &preview.backup_ini).map_err(|e| {
            format!(
                "could not back up {} to {}: {e}",
                preview.target_ini.display(),
                preview.backup_ini.display()
            )
        })?;
    }
    std::fs::write(&preview.target_ini, &preview.contents).map_err(|e| {
        format!(
            "could not write project php.ini {}: {e}",
            preview.target_ini.display()
        )
    })
}

#[allow(dead_code)]
pub fn restore_project_php_ini_backup(preview: &PhpConfigPreview) -> Result<(), String> {
    if !preview.backup_ini.is_file() {
        return Err(format!(
            "no PHP config backup at {}",
            preview.backup_ini.display()
        ));
    }
    std::fs::copy(&preview.backup_ini, &preview.target_ini).map_err(|e| {
        format!(
            "could not restore {} from {}: {e}",
            preview.target_ini.display(),
            preview.backup_ini.display()
        )
    })?;
    Ok(())
}

fn validate_php_config(cfg: &ProjectPhpConfig) -> Result<(), String> {
    if let Some(v) = &cfg.memory_limit {
        validate_php_size(v)?;
    }
    if let Some(v) = &cfg.upload_max_filesize {
        validate_php_size(v)?;
    }
    if let Some(v) = &cfg.post_max_size {
        validate_php_size(v)?;
    }
    for extension in &cfg.extensions {
        validate_extension_name(extension)?;
    }
    Ok(())
}

fn resolve_ini_path(project: &ProjectProfile, custom: &str) -> Result<PathBuf, String> {
    let root = validate_project_root(&project.root)?;
    let path = if Path::new(custom).is_absolute() {
        PathBuf::from(custom)
    } else {
        root.join(custom)
    };
    let canon_root =
        std::fs::canonicalize(&root).map_err(|e| format!("could not resolve project root: {e}"))?;
    if path.exists() {
        let canon = std::fs::canonicalize(&path)
            .map_err(|e| format!("could not resolve php.ini path: {e}"))?;
        if !canon.starts_with(&canon_root)
            && !canon.starts_with(crate::config::paths::app_root().join("config/projects"))
        {
            return Err(
                "php.ini path must stay under the project or Runtara project config".into(),
            );
        }
        return Ok(canon);
    }
    if let Some(parent) = path.parent()
        && parent.exists()
    {
        let parent_canon = std::fs::canonicalize(parent)
            .map_err(|e| format!("could not resolve php.ini parent: {e}"))?;
        if parent_canon.starts_with(&canon_root)
            || parent_canon.starts_with(crate::config::paths::app_root().join("config/projects"))
        {
            return Ok(path);
        }
    }
    Err("php.ini path is outside the allowed directories".into())
}

#[cfg(test)]
#[path = "../../tests/unit/project_php.rs"]
mod tests;
