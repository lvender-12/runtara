use crate::package::{import, manager};
use crate::project::{
    composer, export,
    model::{ProjectProfile, ProjectStore},
    php, snapshot, store, web,
};

pub fn load_projects() -> ProjectStore {
    store::load_store().unwrap_or_else(|_| ProjectStore {
        schema_version: crate::project::model::PROJECT_SCHEMA_VERSION,
        active_project_id: None,
        projects: Vec::new(),
    })
}

pub fn select_active_project(projects: &mut ProjectStore) -> Result<String, String> {
    if projects.projects.is_empty() {
        return Err("no projects yet — add a project first".into());
    }
    let list = projects
        .projects
        .iter()
        .map(|p| format!("{} ({})", p.name, p.id))
        .collect::<Vec<_>>()
        .join("\n");
    let default = projects
        .active_project_id
        .clone()
        .or_else(|| projects.projects.first().map(|p| p.id.clone()))
        .unwrap_or_default();
    #[cfg(windows)]
    let chosen = crate::platform::windows::prompt_text(
        "Runtara",
        &format!("Enter project id to activate:\n{list}"),
        &default,
    )?;
    #[cfg(not(windows))]
    let chosen: Option<String> = Some(default);
    let Some(id) = chosen else {
        return Err("project selection cancelled".into());
    };
    store::set_active_project(projects, &id)?;
    let name = store::active_project(projects)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| id.clone());
    Ok(format!("Active project is now '{name}'."))
}

pub fn remove_active_project(projects: &mut ProjectStore) -> Result<String, String> {
    let Some(project) = store::active_project(projects).cloned() else {
        return Err("no active project".into());
    };
    #[cfg(windows)]
    {
        let confirm = crate::platform::windows::prompt_text(
            "Runtara",
            &format!(
                "Type YES to remove project '{}' from Runtara (files on disk are kept).",
                project.name
            ),
            "",
        )?;
        if confirm.as_deref() != Some("YES") {
            return Err("project remove cancelled".into());
        }
    }
    store::remove_project(projects, &project.id)?;
    Ok(format!(
        "Removed project '{}' from Runtara (disk files kept).",
        project.name
    ))
}

pub fn add_project_interactive(projects: &mut ProjectStore) -> Result<String, String> {
    #[cfg(windows)]
    let folder = crate::platform::windows::pick_folder("Select project folder")?;
    #[cfg(not(windows))]
    let folder: Option<std::path::PathBuf> = None;
    let Some(folder) = folder else {
        return Err("project folder selection cancelled".into());
    };
    #[cfg(windows)]
    let name = crate::platform::windows::prompt_text(
        "Runtara",
        "Project name",
        folder
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Project"),
    )?;
    #[cfg(not(windows))]
    let name: Option<String> = None;
    let name = name.unwrap_or_else(|| {
        folder
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Project")
            .to_owned()
    });
    store::add_project(projects, name, folder.to_string_lossy().into_owned())
        .map(|id| format!("Added project (id {id})."))
}

pub fn set_project_runtime(projects: &mut ProjectStore, package: &str) -> Result<String, String> {
    let Some(project) = store::active_project(projects).cloned() else {
        return Err("no active project".into());
    };
    let versions = manager::installed_versions(package)?;
    if versions.is_empty() {
        return Err(format!("{package} is not installed"));
    }
    #[cfg(windows)]
    let chosen = crate::platform::windows::prompt_text(
        "Runtara",
        &format!(
            "Select {package} version for {}.\nInstalled: {}",
            project.name,
            versions.join(", ")
        ),
        project.runtime(package).unwrap_or(versions[0].as_str()),
    )?;
    #[cfg(not(windows))]
    let chosen: Option<String> = Some(versions[0].clone());
    let Some(version) = chosen else {
        return Err("version selection cancelled".into());
    };
    if !versions.iter().any(|v| v == &version) {
        return Err(format!("{package}@{version} is not installed"));
    }
    store::set_runtime_version(projects, &project.id, package, Some(version.clone()))?;
    Ok(format!(
        "Project '{}' now uses {package}@{version}.",
        project.name
    ))
}

pub fn open_active_project_terminal() -> Result<String, String> {
    let projects = store::load_store()?;
    let project = store::active_project(&projects)
        .cloned()
        .ok_or_else(|| "no active project — add or select one first".to_owned())?;
    let terminal = crate::terminal::open_project_powershell(&project)?;
    Ok(format!(
        "Opened project terminal for '{}' in {terminal}.",
        project.name
    ))
}

pub fn open_active_project_url() -> Result<String, String> {
    let projects = store::load_store()?;
    let project = store::active_project(&projects).ok_or_else(|| "no active project".to_owned())?;
    let preview = web::preview_local_url(project)?;
    #[cfg(windows)]
    crate::platform::windows::open_url(&preview.url).map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    return Err("opening URLs is supported on Windows only".into());
    let mut message = format!(
        "Opened {} (document root {}, port {}).",
        preview.url,
        preview.document_root.display(),
        preview.port
    );
    for warning in preview.warnings {
        message.push(' ');
        message.push_str(&warning);
    }
    Ok(message)
}

pub fn apply_project_php_config() -> Result<String, String> {
    let projects = store::load_store()?;
    let project = store::active_project(&projects).ok_or_else(|| "no active project".to_owned())?;
    let preview = php::prepare_project_php_ini(project)?;
    let changes = preview.changes.join("; ");
    php::apply_project_php_ini(&preview)?;
    Ok(format!(
        "Wrote project PHP config to {}. Changes: {changes}. Backup: {}.",
        preview.target_ini.display(),
        preview.backup_ini.display()
    ))
}

pub fn configure_project_web() -> Result<String, String> {
    let mut projects = store::load_store()?;
    let mut project = store::active_project(&projects)
        .cloned()
        .ok_or_else(|| "no active project".to_owned())?;
    #[cfg(windows)]
    let doc = crate::platform::windows::prompt_text(
        "Runtara",
        "Document root relative to the project (example: public)",
        project.web.document_root.as_deref().unwrap_or("."),
    )?;
    #[cfg(not(windows))]
    let doc: Option<String> = Some(".".into());
    if let Some(doc) = doc {
        if !web::is_safe_relative_document_root(&doc) && doc != "." {
            return Err("document root must be a relative path inside the project".into());
        }
        project.web.document_root = Some(doc);
    }
    #[cfg(windows)]
    let port = crate::platform::windows::prompt_text(
        "Runtara",
        "Local port (1-65535)",
        &project.web.port.unwrap_or(80).to_string(),
    )?;
    #[cfg(not(windows))]
    let port: Option<String> = None;
    if let Some(port) = port {
        let port: u16 = port
            .parse()
            .map_err(|_| "port must be a number".to_owned())?;
        web::validate_port(port)?;
        project.web.port = Some(port);
    }
    let name = project.name.clone();
    store::update_project(&mut projects, project)?;
    Ok(format!("Updated web settings for '{name}'."))
}

#[allow(dead_code)]
pub fn run_composer_install(
    tokio: &tokio::runtime::Handle,
) -> Result<(String, tokio::task::JoinHandle<()>), String> {
    let projects = store::load_store()?;
    let project = store::active_project(&projects)
        .cloned()
        .ok_or_else(|| "no active project".to_owned())?;
    let (tx, mut rx) = tokio::sync::mpsc::channel(32);
    let request = composer::ComposerRequest {
        project,
        args: vec!["install".into(), "--no-interaction".into()],
        composer_path: None,
    };
    let handle = tokio.spawn(async move {
        if let Ok(_handle) = composer::run_composer(request, tx).await {
            while let Some(event) = rx.recv().await {
                let _ = event;
            }
        }
    });
    Ok(("Starting Composer install...".into(), handle))
}

pub async fn run_composer_install_events(
    events: tokio::sync::mpsc::Sender<composer::ComposerEvent>,
) -> Result<composer::ComposerHandle, String> {
    let projects = store::load_store()?;
    let project = store::active_project(&projects)
        .cloned()
        .ok_or_else(|| "no active project".to_owned())?;
    let request = composer::ComposerRequest {
        project,
        args: vec!["install".into(), "--no-interaction".into()],
        composer_path: None,
    };
    composer::run_composer(request, events).await
}

pub fn create_config_snapshot() -> Result<String, String> {
    let projects = store::load_store().ok();
    let active = projects
        .as_ref()
        .and_then(|store| store::active_project(store));
    #[cfg(windows)]
    let label =
        crate::platform::windows::prompt_text("Runtara", "Snapshot label", "config-backup")?
            .unwrap_or_else(|| "config-backup".into());
    #[cfg(not(windows))]
    let label = "config-backup".to_owned();
    let meta = snapshot::create_snapshot(&label, active, false)?;
    Ok(format!(
        "Created snapshot '{}' ({}) with {} file(s).",
        meta.label,
        meta.id,
        meta.files.len()
    ))
}

pub fn export_active_setup(include_secrets: bool) -> Result<String, String> {
    let projects = store::load_store()?;
    let project = store::active_project(&projects).ok_or_else(|| "no active project".to_owned())?;
    let setup = export::export_setup(project, include_secrets)?;
    let path = crate::config::paths::app_root()
        .join("config/exports")
        .join(format!("{}-setup.json", sanitize_filename(&project.name)));
    export::write_export_file(&path, &setup)?;
    Ok(format!(
        "Exported project setup to {} (secrets included: {}).",
        path.display(),
        include_secrets
    ))
}

pub fn import_setup_into_active() -> Result<String, String> {
    #[cfg(windows)]
    let folder = crate::platform::windows::pick_folder(
        "Select folder containing a Runtara setup JSON (or the export folder)",
    )?;
    #[cfg(not(windows))]
    let folder: Option<std::path::PathBuf> = None;
    let Some(folder) = folder else {
        return Err("import cancelled".into());
    };
    let path = if folder.is_file() {
        folder
    } else {
        #[cfg(windows)]
        let name = crate::platform::windows::prompt_text(
            "Runtara",
            "Setup JSON file name inside the folder",
            "setup.json",
        )?;
        #[cfg(not(windows))]
        let name: Option<String> = Some("setup.json".into());
        folder.join(name.unwrap_or_else(|| "setup.json".into()))
    };
    let setup = export::read_export_file(&path)?;
    let mut projects = store::load_store()?;
    let mut project = store::active_project(&projects)
        .cloned()
        .ok_or_else(|| "no active project".to_owned())?;
    let preview = export::preview_import(&project, &setup)?;
    export::apply_import(&mut project, &preview.setup)?;
    let name = project.name.clone();
    let warnings = preview.warnings;
    let changes = preview.changes;
    store::update_project(&mut projects, project)?;
    Ok(format!(
        "Imported setup into '{name}'. Changes: {}. Warnings: {}.",
        changes.join("; "),
        if warnings.is_empty() {
            "none".to_owned()
        } else {
            warnings.join("; ")
        }
    ))
}

pub async fn import_local_runtime() -> Result<String, String> {
    #[cfg(windows)]
    let folder =
        crate::platform::windows::pick_folder("Select an existing PHP, MySQL, or Apache folder")?;
    #[cfg(not(windows))]
    let folder: Option<std::path::PathBuf> = None;
    let Some(folder) = folder else {
        return Err("import cancelled".into());
    };
    let detection = import::detect_runtime(&folder)
        .await
        .map_err(|e| e.to_string())?;
    let summary = format!(
        "Detected {:?}: version={:?} exe={} notes={}",
        detection.kind,
        detection.version,
        detection.executable.display(),
        detection.notes.join("; ")
    );
    let package = import::confirm_import(&detection).await?;
    Ok(format!(
        "{summary}. Registered {}@{} at {} without copying files.",
        match detection.kind {
            import::ImportedKind::Php => "php",
            import::ImportedKind::Mysql => "mysql",
            import::ImportedKind::Apache => "apache",
        },
        package.version,
        package.installed_path.as_deref().unwrap_or("?")
    ))
}

pub fn apply_local_host() -> Result<String, String> {
    let mut projects = store::load_store()?;
    let mut project = store::active_project(&projects)
        .cloned()
        .ok_or_else(|| "no active project".to_owned())?;
    #[cfg(windows)]
    let domain = crate::platform::windows::prompt_text(
        "Runtara",
        "Local domain (example: myapp.test)",
        project.domain.as_deref().unwrap_or("myapp.test"),
    )?;
    #[cfg(not(windows))]
    let domain: Option<String> = None;
    let Some(domain) = domain else {
        return Err("domain entry cancelled".into());
    };
    web::validate_local_domain(&domain)?;
    let plan = crate::hosts::plan_apply(&project.id, &domain, "127.0.0.1", true)?;
    let preview = format!(
        "Hosts plan for {}:\n add: {}\n remove: {}\n{}",
        plan.hosts_path,
        plan.entries_to_add.join(" | "),
        plan.entries_to_remove.join(" | "),
        plan.explanation
    );
    #[cfg(windows)]
    {
        let confirm = crate::platform::windows::prompt_text(
            "Runtara",
            &format!(
                "{preview}\n\nType YES to apply. Windows may ask for administrator permission."
            ),
            "",
        )?;
        if confirm.as_deref() != Some("YES") {
            return Err("hosts update cancelled — type YES to confirm".into());
        }
    }
    crate::hosts::apply_plan(&plan)?;
    project.domain = Some(domain.clone());
    let name = project.name.clone();
    store::update_project(&mut projects, project)?;
    Ok(format!(
        "Applied local host '{domain}' for '{name}'. {preview}"
    ))
}

pub fn remove_local_host() -> Result<String, String> {
    let mut projects = store::load_store()?;
    let project = store::active_project(&projects)
        .cloned()
        .ok_or_else(|| "no active project".to_owned())?;
    let plan = crate::hosts::remove_project_entries(&project.id)?;
    if plan.entries_to_remove.is_empty() {
        return Ok(format!(
            "No Runtara hosts entries found for project '{}'.",
            project.name
        ));
    }
    #[cfg(windows)]
    {
        let confirm = crate::platform::windows::prompt_text(
            "Runtara",
            &format!(
                "Remove these hosts lines?\n{}\n\nType YES to confirm.",
                plan.entries_to_remove.join("\n")
            ),
            "",
        )?;
        if confirm.as_deref() != Some("YES") {
            return Err("hosts remove cancelled".into());
        }
    }
    crate::hosts::apply_plan(&plan)?;
    if let Some(mut active) = store::active_project(&projects).cloned() {
        active.domain = None;
        store::update_project(&mut projects, active)?;
    }
    Ok(format!(
        "Removed Runtara hosts entries for project '{}': {}",
        project.name,
        plan.entries_to_remove.join(" | ")
    ))
}

#[allow(dead_code)]
pub fn run_diagnostics_blocking(tokio: &tokio::runtime::Handle) -> Result<String, String> {
    let report = tokio.block_on(crate::diagnostics::run_diagnostics());
    let text = crate::diagnostics::report_to_text(&report);
    let path = crate::config::paths::app_root()
        .join("logs")
        .join("diagnostics-latest.txt");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    crate::diagnostics::write_report(&path, &report)?;
    Ok(format!(
        "Diagnostics finished ({} checks). Report saved to {}. Summary:\n{}",
        report.checks.len(),
        path.display(),
        text
    ))
}

pub fn restore_latest_snapshot() -> Result<String, String> {
    let list = snapshot::list_snapshots()?;
    let Some(latest) = list.first() else {
        return Err("no snapshots available".into());
    };
    let preview = snapshot::preview_restore(&latest.id)?;
    let files = preview
        .replacements
        .iter()
        .map(|(_, to)| to.display().to_string())
        .collect::<Vec<_>>()
        .join("\n");
    #[cfg(windows)]
    {
        let confirm = crate::platform::windows::prompt_text(
            "Runtara",
            &format!(
                "Restore snapshot '{}'?\nFiles to replace:\n{files}\n\nType YES to confirm.",
                preview.snapshot.label
            ),
            "",
        )?;
        if confirm.as_deref() != Some("YES") {
            return Err("snapshot restore cancelled".into());
        }
    }
    snapshot::restore_snapshot(&preview)?;
    Ok(format!(
        "Restored snapshot '{}' ({}).",
        preview.snapshot.label, preview.snapshot.id
    ))
}

pub fn set_global_active_runtime(package: &str) -> Result<String, String> {
    let versions = manager::installed_versions(package)?;
    if versions.is_empty() {
        return Err(format!("{package} is not installed"));
    }
    #[cfg(windows)]
    let chosen = crate::platform::windows::prompt_text(
        "Runtara",
        &format!(
            "Active {package} version (does not auto-pick highest).\nInstalled: {}",
            versions.join(", ")
        ),
        versions[0].as_str(),
    )?;
    #[cfg(not(windows))]
    let chosen: Option<String> = Some(versions[0].clone());
    let Some(version) = chosen else {
        return Err("cancelled".into());
    };
    manager::set_active_runtime(package, &version)?;
    Ok(format!("Active {package} version is now {version}."))
}

pub fn project_summary(store: &ProjectStore) -> String {
    match store::active_project(store) {
        Some(project) => {
            let runtimes = project
                .runtimes
                .iter()
                .map(|(k, v)| format!("{k}@{v}"))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "{} · {} · {}",
                project.name,
                project.root,
                if runtimes.is_empty() {
                    "no runtimes pinned".into()
                } else {
                    runtimes
                }
            )
        }
        None => "No active project".into(),
    }
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

#[allow(dead_code)]
pub fn touch_project(_project: &ProjectProfile) {}
