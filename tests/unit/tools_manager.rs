use super::*;

#[test]
fn labels_known_services_and_preserves_unknown_names() {
    assert_eq!(label("apache"), "Apache");
    assert_eq!(label("php"), "PHP");
    assert_eq!(label("adminer"), "adminer");
}

#[test]
fn phpmyadmin_allow_no_password_setting_is_added_once_and_normalized() {
    let root = std::env::temp_dir().join(format!(
        "runtara-tool-config-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("config.inc.php");
    std::fs::write(&path, "<?php\n$cfg['Servers'][$i]['host'] = '127.0.0.1';\n").unwrap();
    ensure_allow_no_password(&path).unwrap();
    ensure_allow_no_password(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let setting = "$cfg['Servers'][$i]['AllowNoPassword'] = true;";
    assert_eq!(text.matches(setting).count(), 1);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn phpmyadmin_setting_replaces_duplicates_without_touching_other_lines() {
    let root = std::env::temp_dir().join(format!(
        "runtara-tool-config-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("config.inc.php");
    std::fs::write(&path, "<?php\n$cfg['Servers'][$i]['AllowNoPassword'] = false;\n$cfg['Servers'][$i]['host'] = 'db';\n$cfg['Servers'][$i]['AllowNoPassword'] = false;\n").unwrap();
    ensure_allow_no_password(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches("AllowNoPassword").count(), 1);
    assert!(text.contains("host'] = 'db'"));
    std::fs::remove_dir_all(root).unwrap();
}
