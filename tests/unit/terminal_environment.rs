use super::*;
use std::{fs, time::SystemTime};

fn temp_root() -> PathBuf {
    let token = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    env::temp_dir().join(format!("runtara-terminal-{token}"))
}

#[test]
fn runtime_path_includes_only_installed_runtimes_in_priority_order() {
    let root = temp_root();
    let mysql = root.join("bin/mysql/bin");
    let mariadb = root.join("bin/mariadb/bin");
    fs::create_dir_all(&mysql).unwrap();
    fs::create_dir_all(&mariadb).unwrap();
    fs::write(mysql.join("mysql.exe"), []).unwrap();
    fs::write(mariadb.join("mariadbd.exe"), []).unwrap();

    let paths = runtime_paths_for(&root, None);
    assert_eq!(paths, vec![mysql, mariadb]);

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn runtime_path_requires_the_expected_executable_and_keeps_mysql_before_mariadb() {
    let root = temp_root();
    let php = root.join("bin/php");
    let apache = root.join("bin/apache/bin");
    let mysql = root.join("bin/mysql/bin");
    let mariadb = root.join("bin/mariadb/bin");
    for directory in [&php, &apache, &mysql, &mariadb] {
        fs::create_dir_all(directory).unwrap();
    }
    fs::write(php.join("unrelated.exe"), []).unwrap();
    fs::write(apache.join("httpd.exe"), []).unwrap();
    fs::write(mysql.join("mysql.exe"), []).unwrap();
    fs::write(mariadb.join("mariadb.exe"), []).unwrap();

    assert_eq!(runtime_paths_for(&root, None), vec![apache, mysql, mariadb]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn virtual_path_preserves_windows_path_and_does_not_change_parent_environment() {
    let root = temp_root();
    let php = root.join("bin/php");
    fs::create_dir_all(&php).unwrap();
    fs::write(php.join("php.exe"), []).unwrap();
    let original = env::join_paths([PathBuf::from("C:\\Windows\\System32")]).unwrap();
    let parent_path = env::var_os("PATH");
    let result = virtual_path_for(&root, &original, None);
    let entries = env::split_paths(&result).collect::<Vec<_>>();

    assert_eq!(entries.first(), Some(&php));
    assert_eq!(
        entries.last(),
        Some(&PathBuf::from("C:\\Windows\\System32"))
    );
    assert_eq!(env::var_os("PATH"), parent_path);
    fs::remove_dir_all(root).unwrap();
}
