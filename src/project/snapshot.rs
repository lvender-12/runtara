use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::model::{ProjectProfile, utc_now};

pub const SNAPSHOT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SnapshotMeta {
    pub schema_version: u32,
    pub id: String,
    pub created_at: String,
    pub label: String,
    pub project_id: Option<String>,
    pub runtime_versions: BTreeMap<String, String>,
    pub files: Vec<SnapshotFile>,
    #[serde(default)]
    pub include_database: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SnapshotFile {
    pub relative_path: String,
    pub source_path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone)]
pub struct RestorePreview {
    pub snapshot: SnapshotMeta,
    pub replacements: Vec<(PathBuf, PathBuf)>,
}

fn snapshots_root() -> PathBuf {
    crate::config::paths::app_root().join("config/snapshots")
}

pub fn list_snapshots() -> Result<Vec<SnapshotMeta>, String> {
    let root = snapshots_root();
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry in std::fs::read_dir(&root).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let meta_path = entry.path().join("snapshot.json");
        if !meta_path.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&meta_path).map_err(|e| e.to_string())?;
        let meta: SnapshotMeta =
            serde_json::from_str(&text).map_err(|e| format!("invalid snapshot meta: {e}"))?;
        items.push(meta);
    }
    items.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(items)
}

pub fn create_snapshot(
    label: &str,
    project: Option<&ProjectProfile>,
    include_database: bool,
) -> Result<SnapshotMeta, String> {
    let label = label.trim();
    if label.is_empty() || label.len() > 120 {
        return Err("snapshot label must be 1–120 characters".into());
    }
    let id = uuid::Uuid::new_v4().to_string();
    let root = snapshots_root().join(&id);
    let staging = snapshots_root().join(format!(".{id}-staging-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;

    let app = crate::config::paths::app_root();
    let mut sources: Vec<(PathBuf, String)> = vec![
        (app.join("config/apache"), "apache".into()),
        (app.join("config/php"), "php".into()),
        (app.join("config/projects.toml"), "projects.toml".into()),
    ];
    if let Some(project) = project {
        sources.push((
            app.join("config/projects").join(&project.id),
            format!("projects/{}", project.id),
        ));
    }
    if include_database {
        sources.push((app.join("data"), "data".into()));
    }

    let mut files = Vec::new();
    for (source, relative_root) in sources {
        if source.is_file() {
            copy_file_into(
                &source,
                &staging.join(&relative_root),
                &mut files,
                &relative_root,
            )?;
        } else if source.is_dir() {
            copy_dir_into(
                &source,
                &staging.join(&relative_root),
                &mut files,
                &relative_root,
            )?;
        }
    }

    let mut runtime_versions = BTreeMap::new();
    if let Ok(registry) = crate::package::manager::load_registry() {
        for (key, package) in registry.packages {
            if package
                .installed_path
                .as_ref()
                .is_some_and(|p| Path::new(p).exists())
            {
                runtime_versions.insert(key, package.version);
            }
        }
    }
    if let Some(project) = project {
        for (k, v) in &project.runtimes {
            runtime_versions.insert(format!("project:{k}"), v.clone());
        }
    }

    let meta = SnapshotMeta {
        schema_version: SNAPSHOT_SCHEMA_VERSION,
        id: id.clone(),
        created_at: utc_now(),
        label: label.to_owned(),
        project_id: project.map(|p| p.id.clone()),
        runtime_versions,
        files,
        include_database,
    };
    let meta_text = serde_json::to_string_pretty(&meta)
        .map_err(|e| format!("could not serialize snapshot: {e}"))?;
    std::fs::write(staging.join("snapshot.json"), meta_text).map_err(|e| e.to_string())?;

    if let Some(parent) = root.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&staging, &root).map_err(|e| {
        let _ = std::fs::remove_dir_all(&staging);
        format!("could not publish snapshot: {e}")
    })?;
    Ok(meta)
}

fn copy_file_into(
    source: &Path,
    dest: &Path,
    files: &mut Vec<SnapshotFile>,
    relative: &str,
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::copy(source, dest)
        .map_err(|e| format!("could not snapshot {}: {e}", source.display()))?;
    let bytes = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    files.push(SnapshotFile {
        relative_path: relative.to_owned(),
        source_path: source.to_string_lossy().into_owned(),
        bytes,
    });
    Ok(())
}

fn copy_dir_into(
    source: &Path,
    dest: &Path,
    files: &mut Vec<SnapshotFile>,
    relative_root: &str,
) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for entry in walk_files(source)? {
        let rel = entry
            .strip_prefix(source)
            .map_err(|_| "snapshot path escape".to_owned())?;
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let target = dest.join(rel);
        copy_file_into(
            &entry,
            &target,
            files,
            &format!("{relative_root}/{rel_str}"),
        )?;
    }
    Ok(())
}

fn walk_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let ft = entry.file_type().map_err(|e| e.to_string())?;
            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file() {
                out.push(path);
            }
        }
    }
    Ok(out)
}

pub fn preview_restore(id: &str) -> Result<RestorePreview, String> {
    let snapshot_dir = snapshots_root().join(id);
    let meta_path = snapshot_dir.join("snapshot.json");
    let text = std::fs::read_to_string(&meta_path)
        .map_err(|e| format!("could not read snapshot {id}: {e}"))?;
    let snapshot: SnapshotMeta =
        serde_json::from_str(&text).map_err(|e| format!("invalid snapshot: {e}"))?;
    if snapshot.schema_version > SNAPSHOT_SCHEMA_VERSION {
        return Err(format!(
            "snapshot schema {} is newer than supported {}",
            snapshot.schema_version, SNAPSHOT_SCHEMA_VERSION
        ));
    }
    let app = crate::config::paths::app_root();
    let mut replacements = Vec::new();
    for file in &snapshot.files {
        let from = snapshot_dir.join(&file.relative_path);
        if !from.is_file() {
            return Err(format!("snapshot file missing: {}", file.relative_path));
        }
        let to = match file.relative_path.as_str() {
            "projects.toml" => app.join("config/projects.toml"),
            other if other.starts_with("apache/") => app.join("config").join(other),
            other if other.starts_with("php/") => app.join("config").join(other),
            other if other.starts_with("projects/") => app.join("config").join(other),
            other if other.starts_with("data/") => {
                if !snapshot.include_database {
                    continue;
                }
                app.join(other)
            }
            other => return Err(format!("unexpected snapshot path '{other}'")),
        };
        replacements.push((from, to));
    }
    Ok(RestorePreview {
        snapshot,
        replacements,
    })
}

pub fn restore_snapshot(preview: &RestorePreview) -> Result<(), String> {
    for (from, to) in &preview.replacements {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let temp = to.with_extension(format!("restore-tmp-{}", std::process::id()));
        std::fs::copy(from, &temp)
            .map_err(|e| format!("could not stage restore for {}: {e}", to.display()))?;
        std::fs::rename(&temp, to).map_err(|e| {
            let _ = std::fs::remove_file(&temp);
            format!("could not restore {}: {e}", to.display())
        })?;
    }
    Ok(())
}

#[allow(dead_code)]
pub fn delete_snapshot(id: &str) -> Result<(), String> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return Err("invalid snapshot id".into());
    }
    let path = snapshots_root().join(id);
    if !path.is_dir() {
        return Err(format!("snapshot {id} was not found"));
    }
    std::fs::remove_dir_all(&path).map_err(|e| format!("could not delete snapshot: {e}"))
}

#[cfg(test)]
#[path = "../../tests/unit/project_snapshot.rs"]
mod tests;
