use super::*;

#[test]
fn preview_builds_marked_line() {
    let preview = preview_entry("abc-123", "myapp.test", "127.0.0.1").unwrap();
    assert!(preview.line.contains("myapp.test"));
    assert!(preview.line.contains("# runtara:abc-123"));
}

#[test]
fn rejects_non_local_ip() {
    assert!(preview_entry("abc", "myapp.test", "8.8.8.8").is_err());
}

#[test]
fn apply_plan_changes_only_marked_lines_and_keeps_backup() {
    let root = std::env::temp_dir().join(format!(
        "runtara-hosts-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("hosts");
    std::fs::write(
        &path,
        "127.0.0.1 localhost\n127.0.0.1 old.test # runtara:project1\n",
    )
    .unwrap();
    let plan = HostsApplyPlan {
        hosts_path: path.to_string_lossy().into_owned(),
        entries_to_add: vec!["127.0.0.1 new.test # runtara:project1".into()],
        entries_to_remove: vec!["127.0.0.1 old.test # runtara:project1".into()],
        requires_admin: false,
        explanation: String::new(),
    };
    apply_plan(&plan).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("127.0.0.1 localhost"));
    assert!(text.contains("127.0.0.1 new.test"));
    assert!(!text.contains("old.test"));
    assert!(path.with_extension("runtara.bak").is_file());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn rejects_invalid_project_marker_and_domain_conflicts_are_reported() {
    assert!(preview_entry("bad id", "myapp.test", "127.0.0.1").is_err());
    let result = plan_apply("project", "localhost", "127.0.0.1", false);
    assert!(result.is_ok() || result.unwrap_err().contains("already exists"));
}
