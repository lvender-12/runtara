use super::*;
use std::fs;

#[test]
fn active_project_tracks_selection() {
    let dir = std::env::temp_dir().join(format!("runtara-projects-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("app")).unwrap();
    let mut store = ProjectStore {
        schema_version: PROJECT_SCHEMA_VERSION,
        active_project_id: None,
        projects: Vec::new(),
    };
    let mut project = ProjectProfile::new("Demo", dir.join("app").to_string_lossy());
    let id = project.id.clone();
    project.runtimes.insert("php".into(), "8.6.1".into());
    store.projects.push(project);
    store.active_project_id = Some(id);
    assert_eq!(active_project(&store).unwrap().name, "Demo");
    assert_eq!(
        active_project(&store).unwrap().runtime("php"),
        Some("8.6.1")
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn active_project_is_none_for_missing_or_stale_selection() {
    let mut store = ProjectStore::default();
    assert!(active_project(&store).is_none());
    store.active_project_id = Some("missing".into());
    assert!(active_project(&store).is_none());
}

#[test]
fn package_and_version_identifiers_reject_path_syntax() {
    assert!(is_safe_package_id("php_legacy-1"));
    assert!(!is_safe_package_id("../php"));
    assert!(is_safe_version("8.4.1+nts"));
    assert!(!is_safe_version("../outside"));
    assert!(!is_safe_version(""));
}
