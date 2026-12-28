use super::*;

#[test]
fn extracts_version_tokens() {
    assert_eq!(
        extract_version_token("PHP 8.6.1 (cli)"),
        Some("8.6.1".into())
    );
    assert_eq!(
        extract_version_token("mysqld  Ver 9.7.4 for Win64"),
        Some("9.7.4".into())
    );
}

#[test]
fn ignores_text_without_a_version_and_keeps_hyphenated_versions() {
    assert_eq!(extract_version_token("runtime ready"), None);
    assert_eq!(
        extract_version_token("PHP 8.3.0-rc1"),
        Some("8.3.0-rc1".into())
    );
}
