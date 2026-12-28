use super::*;

#[test]
fn sanitizes_key_value_tokens() {
    let text = sanitize_detail("path=C:/x DB_PASSWORD=supersecret");
    assert!(text.contains("********"));
    assert!(!text.contains("supersecret"));
}

#[test]
fn renders_status_suggestion_and_writes_report() {
    let report = DiagnosticReport {
        generated_at: "2026-12-27T00:00:00Z".into(),
        checks: vec![DiagnosticCheck {
            id: "config".into(),
            title: "Config".into(),
            status: DiagnosticStatus::Warn,
            detail: "DB_PASSWORD=secret".into(),
            suggestion: Some("Review config".into()),
        }],
    };
    assert_eq!(DiagnosticStatus::Warn.label(), "warn");
    let text = report_to_text(&report);
    assert!(text.contains("[warn] Config"));
    assert!(text.contains("suggestion: Review config"));
    assert!(!text.contains("secret"));
    let root = std::env::temp_dir().join(format!(
        "runtara-diagnostics-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    let path = root.join("nested/report.txt");
    write_report(&path, &report).unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), text);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn finds_supported_executables_at_root_and_bin_directory() {
    let root = std::env::temp_dir().join(format!(
        "runtara-diagnostic-exe-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(root.join("bin")).unwrap();
    std::fs::write(root.join("bin/node.exe"), b"").unwrap();
    assert_eq!(
        find_likely_executable(&root),
        Some(root.join("bin/node.exe"))
    );
    std::fs::remove_dir_all(root).unwrap();
}
