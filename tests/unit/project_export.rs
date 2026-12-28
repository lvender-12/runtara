use super::*;

#[test]
fn export_roundtrip_without_secrets() {
    let mut project = ProjectProfile::new("Demo", "C:/tmp/demo-does-not-need-exist-for-parse");
    let setup = ProjectSetupExport {
        schema_version: 1,
        exported_at: "now".into(),
        project_name: "Demo".into(),
        runtimes: BTreeMap::from([("php".into(), "8.6.1".into())]),
        web: ProjectWebConfig {
            document_root: Some("public".into()),
            port: Some(8080),
        },
        php: ProjectPhpConfig::default(),
        domain: Some("demo.test".into()),
        env: BTreeMap::from([("APP_ENV".into(), "local".into())]),
        includes_secrets: false,
        document_root_relative: Some("public".into()),
    };
    let text = serde_json::to_string(&setup).unwrap();
    let parsed = parse_export(&text).unwrap();
    apply_import(&mut project, &parsed).unwrap();
    assert_eq!(project.runtime("php"), Some("8.6.1"));
    assert_eq!(project.web.port, Some(8080));
}

#[test]
fn rejects_future_schema_and_blank_project_name() {
    let mut setup = ProjectSetupExport {
        schema_version: SETUP_EXPORT_SCHEMA_VERSION + 1,
        exported_at: "now".into(),
        project_name: "Demo".into(),
        runtimes: BTreeMap::new(),
        web: ProjectWebConfig::default(),
        php: ProjectPhpConfig::default(),
        domain: None,
        env: BTreeMap::new(),
        includes_secrets: false,
        document_root_relative: None,
    };
    assert!(parse_export(&serde_json::to_string(&setup).unwrap()).is_err());
    setup.schema_version = SETUP_EXPORT_SCHEMA_VERSION;
    setup.project_name = "  ".into();
    assert!(parse_export(&serde_json::to_string(&setup).unwrap()).is_err());
}

#[test]
fn apply_import_does_not_apply_unsafe_document_root() {
    let mut project = ProjectProfile::new("old", "C:/tmp/unused");
    let setup = ProjectSetupExport {
        schema_version: SETUP_EXPORT_SCHEMA_VERSION,
        exported_at: "now".into(),
        project_name: "new".into(),
        runtimes: BTreeMap::new(),
        web: ProjectWebConfig {
            document_root: None,
            port: Some(8081),
        },
        php: ProjectPhpConfig::default(),
        domain: Some("new.test".into()),
        env: BTreeMap::new(),
        includes_secrets: false,
        document_root_relative: Some("../outside".into()),
    };
    apply_import(&mut project, &setup).unwrap();
    assert_eq!(project.name, "new");
    assert_eq!(project.web.document_root, None);
    assert_eq!(project.web.port, Some(8081));
}

#[test]
fn export_omits_secret_values_unless_explicitly_requested() {
    let root = std::env::temp_dir().join(format!(
        "runtara-export-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let mut project = ProjectProfile::new("export-test", root.to_string_lossy());
    project.use_dotenv = false;
    project
        .env
        .insert("DB_PASSWORD".into(), "never-export-by-default".into());
    project.env.insert("APP_ENV".into(), "local".into());

    let safe = export_setup(&project, false).unwrap();
    assert!(!safe.env.contains_key("DB_PASSWORD"));
    assert_eq!(safe.env.get("APP_ENV").unwrap(), "local");
    assert!(!safe.includes_secrets);

    let explicit = export_setup(&project, true).unwrap();
    assert_eq!(
        explicit.env.get("DB_PASSWORD").unwrap(),
        "never-export-by-default"
    );
    assert!(explicit.includes_secrets);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn import_preview_reports_runtime_and_secret_warnings() {
    let current = ProjectProfile::new("old", "C:/unused");
    let setup = ProjectSetupExport {
        schema_version: 1,
        exported_at: "now".into(),
        project_name: "new".into(),
        runtimes: BTreeMap::new(),
        web: ProjectWebConfig::default(),
        php: ProjectPhpConfig::default(),
        domain: None,
        env: BTreeMap::new(),
        includes_secrets: true,
        document_root_relative: None,
    };
    let preview = preview_import(&current, &setup).unwrap();
    assert!(
        preview
            .changes
            .iter()
            .any(|change| change.contains("name:"))
    );
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("secret"))
    );
}
