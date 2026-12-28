use super::*;
#[test]
fn validates_repository_manifests_and_rejects_bad_metadata() {
    let text = include_str!("../../package/manifests/mysql.toml");
    assert!(validate_manifest(text, "mysql").is_ok());
    assert!(
        validate_manifest(&text.replace("bin/mysql", "bin/../data"), "mysql")
            .unwrap_err()
            .contains("install.destination")
    );
    assert!(
        validate_manifest(&text.replace("windows-x86_64", "linux-x86_64"), "mysql")
            .unwrap_err()
            .contains("platform")
    );
}
#[test]
fn checksum_mismatch_is_detected() {
    assert!(checksum_matches(
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
    ));
    assert!(!checksum_matches(
        "0000000000000000000000000000000000000000000000000000000000000000",
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    ));
}

#[test]
fn migrates_legacy_bare_registry_keys() {
    let mut registry = DownloadRegistry {
        packages: BTreeMap::from([(
            "php".into(),
            DownloadedPackage {
                version: "8.4.29".into(),
                path: String::new(),
                installed_path: Some("bin/php".into()),
                install_error: None,
                cleanup_error: None,
                checksum_verified: true,
                source: "catalog".into(),
            },
        )]),
    };
    assert!(migrate_registry_keys(&mut registry));
    assert!(!registry.packages.contains_key("php"));
    assert!(registry.packages.contains_key("php@8.4.29"));
    assert_eq!(registry.packages["php@8.4.29"].source, "legacy");
    assert!(!migrate_registry_keys(&mut registry));
}

#[test]
fn installed_package_lookup_requires_exact_package_and_version() {
    let registry = DownloadRegistry {
        packages: BTreeMap::from([(
            "php@8.4.1".into(),
            DownloadedPackage {
                version: "8.4.1".into(),
                path: String::new(),
                installed_path: None,
                install_error: None,
                cleanup_error: None,
                checksum_verified: true,
                source: "catalog".into(),
            },
        )]),
    };
    assert_eq!(
        find_installed_package(&registry, "php", "8.4.1")
            .unwrap()
            .version,
        "8.4.1"
    );
    assert!(find_installed_package(&registry, "php", "8.4.2").is_err());
    assert!(find_installed_package(&registry, "mysql", "8.4.1").is_err());
}

#[test]
fn legacy_fallback_manifest_is_limited_to_supported_runtime_ids() {
    let root = std::env::temp_dir().join(format!("runtara-fallback-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("php.exe"), b"").unwrap();
    let manifest = fallback_imported_manifest("php", &root).unwrap();
    assert_eq!(manifest.version, "imported");
    assert_eq!(manifest.configuration["service"]["adapter"], "fastcgi");
    assert!(fallback_imported_manifest("unknown", &root).is_err());
    std::fs::remove_dir_all(root).unwrap();
}
