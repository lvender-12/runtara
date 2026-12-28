use super::*;
use std::io::Write;

fn temp_dir() -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "runtara-archive-test-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn rejects_zip_path_traversal_and_cleans_staging_at_caller() {
    let root = temp_dir();
    let archive_path = root.join("bad.zip");
    let file = fs::File::create(&archive_path).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    zip.start_file("../escape.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"bad").unwrap();
    zip.finish().unwrap();
    let stage = root.join("stage");
    assert!(extract_zip_with_progress(&archive_path, &stage, 0, |_, _| {}).is_err());
    assert!(!root.join("escape.txt").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn invalid_archive_leaves_only_partial_staging_tree() {
    let root = temp_dir();
    let archive_path = root.join("bad.zip");
    fs::write(&archive_path, b"not a zip").unwrap();
    let stage = root.join("stage");
    assert!(extract_zip_staged(&archive_path, &stage, 0, |_, _| {}).is_err());
    assert!(!stage.exists());
    assert!(archive_path.exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn extracts_fixture_zip_and_honors_strip_components() {
    let root = temp_dir();
    let archive_path = root.join("fixture.zip");
    let file = fs::File::create(&archive_path).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    zip.start_file(
        "outer/bin/tool.exe",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(b"fixture").unwrap();
    zip.finish().unwrap();
    let stage = root.join("stage");
    let mut updates = Vec::new();
    extract_zip_staged(&archive_path, &stage, 1, |processed, total| {
        updates.push((processed, total))
    })
    .unwrap();
    assert_eq!(fs::read(stage.join("bin/tool.exe")).unwrap(), b"fixture");
    assert_eq!(updates.last(), Some(&(1, 1)));
    assert!(archive_path.exists());
    fs::remove_dir_all(root).unwrap();
}
