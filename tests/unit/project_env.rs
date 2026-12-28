use super::*;

#[test]
fn parses_basic_and_quoted_values() {
    let text = r#"
# comment
FOO=bar
export BAZ=qux
EMPTY=
SINGLE='a b # not comment'
DOUBLE="line\nwith \"quote\""
"#;
    let map = parse_dotenv(text).unwrap();
    assert_eq!(map.get("FOO").unwrap(), "bar");
    assert_eq!(map.get("BAZ").unwrap(), "qux");
    assert_eq!(map.get("EMPTY").unwrap(), "");
    assert_eq!(map.get("SINGLE").unwrap(), "a b # not comment");
    assert_eq!(map.get("DOUBLE").unwrap(), "line\nwith \"quote\"");
}

#[test]
fn rejects_invalid_keys_and_shell_like_lines() {
    assert!(parse_dotenv("1BAD=x").is_err());
    assert!(parse_dotenv("NOVALUE").is_err());
}

#[test]
fn redacts_sensitive_keys() {
    assert_eq!(redact_value("DB_PASSWORD", "secret"), "********");
    assert_eq!(redact_value("APP_NAME", "runtara"), "runtara");
}

#[test]
fn reports_line_number_for_malformed_dotenv_and_ignores_expansion() {
    let error = parse_dotenv("# header\nGOOD=yes\nBAD").unwrap_err();
    assert_eq!(error.line, 3);
    let parsed = parse_dotenv("VALUE=$HOME $(whoami)").unwrap();
    assert_eq!(parsed["VALUE"], "$HOME $(whoami)");
}

#[test]
fn secret_detection_covers_tokens_and_long_secret_like_values() {
    assert_eq!(redact_value("ACCESS_TOKEN", "abc"), "********");
    assert_eq!(
        redact_value("APP_VALUE", "AbCdEf0123456789+/=="),
        "********"
    );
    assert_eq!(redact_value("APP_NAME", "runtara"), "runtara");
}

#[test]
fn project_environment_merges_dotenv_then_explicit_overrides() {
    let root = std::env::temp_dir().join(format!(
        "runtara-env-merge-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join(".env"), "APP_ENV=dotenv\nFROM_FILE=yes\n").unwrap();
    let mut project = ProjectProfile::new("env-test", root.to_string_lossy());
    project.env.insert("APP_ENV".into(), "project".into());
    project.env.insert("EXPLICIT_ONLY".into(), "yes".into());

    let effective = project_environment(&project).unwrap();
    assert_eq!(effective.get("APP_ENV").unwrap(), "project");
    assert_eq!(effective.get("FROM_FILE").unwrap(), "yes");
    assert_eq!(effective.get("EXPLICIT_ONLY").unwrap(), "yes");

    project.use_dotenv = false;
    let explicit_only = project_environment(&project).unwrap();
    assert!(!explicit_only.contains_key("FROM_FILE"));
    assert_eq!(explicit_only.get("APP_ENV").unwrap(), "project");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn project_environment_rejects_invalid_explicit_keys() {
    let root = std::env::temp_dir().join(format!("runtara-env-invalid-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut project = ProjectProfile::new("env-test", root.to_string_lossy());
    project.use_dotenv = false;
    project.env.insert("BAD-KEY".into(), "value".into());
    assert!(project_environment(&project).is_err());
    std::fs::remove_dir_all(root).unwrap();
}
