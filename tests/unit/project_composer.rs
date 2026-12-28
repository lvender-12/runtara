use super::*;

#[test]
fn rejects_empty_and_control_args() {
    assert!(validate_composer_args(&[]).is_err());
    assert!(validate_composer_args(&["install".into()]).is_ok());
    assert!(validate_composer_args(&["in\0stall".into()]).is_err());
}

#[test]
fn validates_custom_composer_filename_and_presence() {
    let root = std::env::temp_dir().join(format!("runtara-composer-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let valid = root.join("composer.phar");
    std::fs::write(&valid, b"fixture").unwrap();
    let project = ProjectProfile::new("demo", root.to_string_lossy());
    assert_eq!(resolve_composer(&project, Some(&valid)).unwrap(), valid);
    let invalid = root.join("other.phar");
    std::fs::write(&invalid, b"fixture").unwrap();
    assert!(resolve_composer(&project, Some(&invalid)).is_err());
    assert!(resolve_composer(&project, Some(&root.join("missing/composer.phar"))).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn accepts_multiple_safe_composer_arguments() {
    let args = vec!["update".into(), "--no-dev".into(), "vendor/package".into()];
    assert!(validate_composer_args(&args).is_ok());
}
