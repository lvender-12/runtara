use super::*;
use crate::project::model::ProjectWebConfig;
use std::fs;

#[test]
fn rejects_document_root_outside_project() {
    let base = std::env::temp_dir().join(format!("runtara-web-{}", std::process::id()));
    let project_dir = base.join("proj");
    let outside = base.join("outside");
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&project_dir).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let project = ProjectProfile {
        id: "1".into(),
        name: "t".into(),
        root: project_dir.to_string_lossy().into_owned(),
        created_at: String::new(),
        updated_at: String::new(),
        runtimes: Default::default(),
        env: Default::default(),
        use_dotenv: false,
        web: ProjectWebConfig {
            document_root: Some(outside.to_string_lossy().into_owned()),
            port: Some(8080),
        },
        php: Default::default(),
        domain: None,
    };
    assert!(resolve_document_root(&project).is_err());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn validates_domains() {
    assert!(validate_local_domain("myapp.test").is_ok());
    assert!(validate_local_domain("-bad.test").is_err());
    assert!(validate_local_domain("has spaces.test").is_err());
}

#[test]
fn creates_http_https_and_custom_port_previews() {
    let base = std::env::temp_dir().join(format!("runtara-web-url-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    let mut project = ProjectProfile::new("demo", base.to_string_lossy());
    project.domain = Some("demo.test".into());
    assert_eq!(
        preview_local_url(&project).unwrap().url,
        "http://demo.test/"
    );
    project.web.port = Some(443);
    assert_eq!(
        preview_local_url(&project).unwrap().url,
        "https://demo.test/"
    );
    project.web.port = Some(8080);
    let preview = preview_local_url(&project).unwrap();
    assert_eq!(preview.url, "http://demo.test:8080/");
    assert_eq!(preview.warnings.len(), 1);
    let _ = fs::remove_dir_all(base);
}

#[test]
fn rejects_invalid_ports_and_path_traversal() {
    assert!(validate_port(0).is_err());
    assert!(is_safe_relative_document_root("public"));
    assert!(!is_safe_relative_document_root("../outside"));
    assert!(!is_safe_relative_document_root("C:/outside"));
}

#[test]
fn previews_local_url_with_port_and_document_root() {
    let base = std::env::temp_dir().join(format!(
        "runtara-web-preview-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let public = base.join("public");
    fs::create_dir_all(&public).unwrap();
    let mut project = ProjectProfile::new("demo", base.to_string_lossy());
    project.web = ProjectWebConfig {
        document_root: Some("public".into()),
        port: Some(8080),
    };
    project.domain = Some("demo.test".into());

    let preview = preview_local_url(&project).unwrap();
    assert_eq!(preview.url, "http://demo.test:8080/");
    assert_eq!(preview.document_root, fs::canonicalize(&public).unwrap());
    assert_eq!(preview.port, 8080);
    assert!(!preview.warnings.is_empty());
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn rejects_zero_port_and_invalid_domain_in_url_preview() {
    let root = std::env::temp_dir().join(format!("runtara-web-invalid-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let mut project = ProjectProfile::new("demo", root.to_string_lossy());
    project.web.port = Some(0);
    assert!(preview_local_url(&project).is_err());
    project.web.port = Some(80);
    project.domain = Some("bad domain.test".into());
    assert!(preview_local_url(&project).is_err());
    std::fs::remove_dir_all(root).unwrap();
}
