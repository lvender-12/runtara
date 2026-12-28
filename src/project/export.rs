use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::env::{project_environment, redact_value, validate_project_root};
use super::model::{
    ProjectPhpConfig, ProjectProfile, ProjectWebConfig, SETUP_EXPORT_SCHEMA_VERSION, utc_now,
};
use super::web::is_safe_relative_document_root;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProjectSetupExport {
    pub schema_version: u32,
    pub exported_at: String,
    pub project_name: String,
    pub runtimes: BTreeMap<String, String>,
    pub web: ProjectWebConfig,
    pub php: ProjectPhpConfig,
    pub domain: Option<String>,
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub includes_secrets: bool,
    pub document_root_relative: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ImportPreview {
    pub setup: ProjectSetupExport,
    pub changes: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn export_setup(
    project: &ProjectProfile,
    include_secrets: bool,
) -> Result<ProjectSetupExport, String> {
    let root = validate_project_root(&project.root)?;
    let mut env = BTreeMap::new();
    let full = project_environment(project)?;
    for (key, value) in full {
        let redacted = redact_value(&key, &value);
        if include_secrets || redacted == value {
            env.insert(key, value);
        } else {
        }
    }

    let document_root_relative = match &project.web.document_root {
        Some(doc) if Path::new(doc).is_absolute() => {
            let abs = PathBuf::from(doc);
            abs.strip_prefix(&root)
                .ok()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
        }
        Some(doc) if is_safe_relative_document_root(doc) => Some(doc.clone()),
        Some(_) => None,
        None => Some(".".into()),
    };

    Ok(ProjectSetupExport {
        schema_version: SETUP_EXPORT_SCHEMA_VERSION,
        exported_at: utc_now(),
        project_name: project.name.clone(),
        runtimes: project.runtimes.clone(),
        web: project.web.clone(),
        php: project.php.clone(),
        domain: project.domain.clone(),
        env,
        includes_secrets: include_secrets,
        document_root_relative,
    })
}

pub fn write_export_file(path: &Path, setup: &ProjectSetupExport) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(setup)
        .map_err(|e| format!("could not serialize setup export: {e}"))?;
    let temp = path.with_extension(format!("tmp.{}", std::process::id()));
    std::fs::write(&temp, &text).map_err(|e| e.to_string())?;
    std::fs::rename(&temp, path).map_err(|e| format!("could not write export: {e}"))
}

pub fn read_export_file(path: &Path) -> Result<ProjectSetupExport, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("could not read setup file {}: {e}", path.display()))?;
    parse_export(&text)
}

pub fn parse_export(text: &str) -> Result<ProjectSetupExport, String> {
    let setup: ProjectSetupExport =
        serde_json::from_str(text).map_err(|e| format!("invalid setup JSON: {e}"))?;
    if setup.schema_version == 0 || setup.schema_version > SETUP_EXPORT_SCHEMA_VERSION {
        return Err(format!(
            "unsupported setup schema_version {} (supported 1..={})",
            setup.schema_version, SETUP_EXPORT_SCHEMA_VERSION
        ));
    }
    if setup.project_name.trim().is_empty() {
        return Err("setup file is missing project_name".into());
    }
    Ok(setup)
}

pub fn preview_import(
    current: &ProjectProfile,
    setup: &ProjectSetupExport,
) -> Result<ImportPreview, String> {
    let mut changes = Vec::new();
    let mut warnings = Vec::new();
    if current.name != setup.project_name {
        changes.push(format!(
            "name: '{}' → '{}'",
            current.name, setup.project_name
        ));
    }
    for (pkg, ver) in &setup.runtimes {
        match current.runtimes.get(pkg) {
            Some(existing) if existing == ver => {}
            Some(existing) => changes.push(format!("runtime {pkg}: {existing} → {ver}")),
            None => changes.push(format!("runtime {pkg}: (none) → {ver}")),
        }
        if crate::package::manager::installed_package_dir(pkg, Some(ver)).is_err() {
            warnings.push(format!(
                "{pkg}@{ver} is not installed locally; import will only record the selection"
            ));
        }
    }
    if current.web.document_root != setup.web.document_root {
        changes.push(format!(
            "document_root: {:?} → {:?}",
            current.web.document_root, setup.web.document_root
        ));
    }
    if current.web.port != setup.web.port {
        changes.push(format!(
            "port: {:?} → {:?}",
            current.web.port, setup.web.port
        ));
    }
    if current.domain != setup.domain {
        changes.push(format!("domain: {:?} → {:?}", current.domain, setup.domain));
    }
    if setup.includes_secrets {
        warnings.push(
            "This setup file includes secret environment values. Review them before applying."
                .into(),
        );
    }
    for key in setup.env.keys() {
        if !current.env.contains_key(key) {
            changes.push(format!("env +{key}"));
        }
    }
    if changes.is_empty() {
        changes.push("no differences detected".into());
    }
    Ok(ImportPreview {
        setup: setup.clone(),
        changes,
        warnings,
    })
}

pub fn apply_import(
    project: &mut ProjectProfile,
    setup: &ProjectSetupExport,
) -> Result<(), String> {
    if setup.schema_version > SETUP_EXPORT_SCHEMA_VERSION {
        return Err("setup schema is too new".into());
    }
    project.name = setup.project_name.clone();
    project.runtimes = setup.runtimes.clone();
    project.web = setup.web.clone();
    if let Some(rel) = &setup.document_root_relative
        && (is_safe_relative_document_root(rel) || rel == ".")
    {
        project.web.document_root = Some(rel.clone());
    }
    project.php = setup.php.clone();
    project.domain = setup.domain.clone();
    for (k, v) in &setup.env {
        project.env.insert(k.clone(), v.clone());
    }
    project.updated_at = utc_now();
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/project_export.rs"]
mod tests;
