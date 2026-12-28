use super::RemoveOnDrop;

#[test]
fn cleanup_guard_preserves_successful_download_and_removes_failed_one() {
    let root = std::env::temp_dir().join(format!(
        "runtara-download-guard-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let successful = root.join("successful.part");
    std::fs::write(&successful, b"archive").unwrap();
    {
        let mut guard = RemoveOnDrop::new(&successful);
        guard.disarm();
    }
    assert!(successful.exists());

    let failed = root.join("failed.part");
    std::fs::write(&failed, b"partial").unwrap();
    drop(RemoveOnDrop::new(&failed));
    assert!(!failed.exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn download_errors_explain_length_and_io_failures() {
    let mismatch = super::DownloadError::LengthMismatch {
        expected: 20,
        received: 12,
    };
    assert!(
        mismatch
            .to_string()
            .contains("expected 20 bytes, received 12")
    );
    let io_error = super::DownloadError::Io(std::io::Error::other("disk full"));
    assert!(
        io_error
            .to_string()
            .contains("could not write downloaded package")
    );
}
