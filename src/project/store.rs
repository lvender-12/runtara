use std::path::{Path, PathBuf};

use super::env::validate_project_root;
use super::model::{PROJECT_SCHEMA_VERSION, ProjectProfile, ProjectStore, utc_now};

pub fn store_path() -> PathBuf {
    crate::config::paths::app_root().join("config/projects.toml")
}

pub fn load_store() -> Result<ProjectStore, String> {
    let path = store_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not create config directory: {e}"))?;
    }
    if !path.exists() {
        let store = ProjectStore {
            schema_version: PROJECT_SCHEMA_VERSION,
            ..ProjectStore::default()
        };
        persist(&store)?;
        return Ok(store);
    }
    let text =
        std::fs::read_to_string(&path).map_err(|e| format!("could not read projects: {e}"))?;
    let mut store: ProjectStore =
        toml::from_str(&text).map_err(|e| format!("invalid projects.toml: {e}"))?;
    if store.schema_version == 0 {
        store.schema_version = PROJECT_SCHEMA_VERSION;
    }
    if store.schema_version > PROJECT_SCHEMA_VERSION {
        return Err(format!(
            "projects.toml schema {} is newer than supported {}",
            store.schema_version, PROJECT_SCHEMA_VERSION
        ));
    }
    Ok(store)
}

fn persist(store: &ProjectStore) -> Result<(), String> {
    let path = store_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let serialized =
        toml::to_string_pretty(store).map_err(|e| format!("could not serialize projects: {e}"))?;
    let temp = path.with_extension(format!("tmp.{}", std::process::id()));
    std::fs::write(&temp, serialized).map_err(|e| format!("could not write projects: {e}"))?;
    std::fs::rename(&temp, &path).map_err(|e| format!("could not finalize projects: {e}"))
}

pub fn active_project(store: &ProjectStore) -> Option<&ProjectProfile> {
    let id = store.active_project_id.as_deref()?;
    store.projects.iter().find(|p| p.id == id)
}

pub fn add_project(store: &mut ProjectStore, name: String, root: String) -> Result<String, String> {
    let root_path = validate_project_root(&root)?;
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err("project name is required".into());
    }
    if name.len() > 120 {
        return Err("project name is too long".into());
    }
    let root_display = root_path.to_string_lossy().into_owned();
    if store
        .projects
        .iter()
        .any(|p| Path::new(&p.root).eq_ignore_ascii_case(Path::new(&root_display)))
    {
        return Err(format!(
            "a project already uses folder {}",
            root_path.display()
        ));
    }
    let mut project = ProjectProfile::new(name, root_display);
    let id = project.id.clone();
    project.updated_at = utc_now();
    store.projects.push(project);
    if store.active_project_id.is_none() {
        store.active_project_id = Some(id.clone());
    }
    persist(store)?;
    Ok(id)
}

pub fn remove_project(store: &mut ProjectStore, id: &str) -> Result<(), String> {
    let before = store.projects.len();
    store.projects.retain(|p| p.id != id);
    if store.projects.len() == before {
        return Err(format!("project {id} was not found"));
    }
    if store.active_project_id.as_deref() == Some(id) {
        store.active_project_id = store.projects.first().map(|p| p.id.clone());
    }
    persist(store)
}

pub fn set_active_project(store: &mut ProjectStore, id: &str) -> Result<(), String> {
    if !store.projects.iter().any(|p| p.id == id) {
        return Err(format!("project {id} was not found"));
    }
    store.active_project_id = Some(id.to_owned());
    persist(store)
}

pub fn update_project(store: &mut ProjectStore, project: ProjectProfile) -> Result<(), String> {
    validate_project_root(&project.root)?;
    let Some(slot) = store.projects.iter_mut().find(|p| p.id == project.id) else {
        return Err(format!("project {} was not found", project.id));
    };
    let mut updated = project;
    updated.updated_at = utc_now();
    *slot = updated;
    persist(store)
}

pub fn set_runtime_version(
    store: &mut ProjectStore,
    project_id: &str,
    package: &str,
    version: Option<String>,
) -> Result<(), String> {
    if !is_safe_package_id(package) {
        return Err(format!("invalid package id '{package}'"));
    }
    if let Some(version) = version.as_deref()
        && !is_safe_version(version)
    {
        return Err(format!("invalid version '{version}'"));
    }
    let Some(project) = store.projects.iter_mut().find(|p| p.id == project_id) else {
        return Err(format!("project {project_id} was not found"));
    };
    match version {
        Some(v) => {
            project.runtimes.insert(package.to_owned(), v);
        }
        None => {
            project.runtimes.remove(package);
        }
    }
    project.updated_at = utc_now();
    persist(store)
}

fn is_safe_package_id(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn is_safe_version(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

trait PathEqIgnoreAsciiCase {
    fn eq_ignore_ascii_case(&self, other: &Path) -> bool;
}

impl PathEqIgnoreAsciiCase for Path {
    fn eq_ignore_ascii_case(&self, other: &Path) -> bool {
        self.to_string_lossy()
            .eq_ignore_ascii_case(&other.to_string_lossy())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/project_store.rs"]
mod tests;
