use super::*;

#[test]
fn rejects_empty_label() {
    assert!(create_snapshot("", None, false).is_err());
}

#[test]
fn rejects_invalid_snapshot_ids_before_accessing_filesystem() {
    assert!(delete_snapshot("").is_err());
    assert!(delete_snapshot("../outside").is_err());
    assert!(delete_snapshot("not/a/id").is_err());
}

#[test]
fn copy_file_into_records_relative_path_and_exact_size() {
    let root = std::env::temp_dir().join(format!(
        "runtara-snapshot-copy-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let source = root.join("source.ini");
    let target = root.join("snapshot/config/source.ini");
    std::fs::write(&source, b"config-data").unwrap();
    let mut files = Vec::new();
    copy_file_into(&source, &target, &mut files, "config/source.ini").unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"config-data");
    assert_eq!(files[0].relative_path, "config/source.ini");
    assert_eq!(files[0].bytes, 11);
    std::fs::remove_dir_all(root).unwrap();
}
