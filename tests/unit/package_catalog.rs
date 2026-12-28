use super::*;
#[test]
fn rejects_unsafe_or_duplicate_index_paths() {
    let i = CatalogIndex {
        schema_version: 1,
        catalog_version: "x".into(),
        packages: vec![CatalogEntry {
            id: "php".into(),
            manifest: "../x".into(),
        }],
        tools: vec![],
    };
    assert!(validate_index(&i).is_err());
}

#[test]
fn rejects_credentials_and_non_https_download_urls() {
    let mut version: VersionManifest = serde_json::from_value(serde_json::json!({
        "version":"1", "download":{"url":"https://example.com/a.zip","sha256":"unverified","filename":"a.zip","format":"zip"},
        "platform":{"operating_system":"windows","architecture":"x64"},
        "install":{"directory":"bin/a","method":"archive"}
    })).unwrap();
    assert!(validate_version(&version).is_ok());
    version.download.url = "https://user:pass@example.com/a.zip".into();
    assert!(validate_version(&version).is_err());
    version.download.url = "http://example.com/a.zip".into();
    assert!(validate_version(&version).is_err());
}

#[test]
fn rejects_invalid_item_default_and_duplicate_versions() {
    let item = ItemManifest {
        id: "php".into(),
        name: "PHP".into(),
        description: "runtime".into(),
        kind: "package".into(),
        category: None,
        versions: vec![
            VersionRef {
                version: "8.4".into(),
                manifest: "versions/php.json".into(),
                channel: None,
            },
            VersionRef {
                version: "8.4".into(),
                manifest: "versions/php2.json".into(),
                channel: None,
            },
        ],
        default_version: "9.0".into(),
    };
    assert!(validate_item("php", &item).is_err());
}

#[test]
fn rejects_duplicate_ids_across_packages_and_tools() {
    let index = CatalogIndex {
        schema_version: 1,
        catalog_version: "test".into(),
        packages: vec![CatalogEntry {
            id: "same".into(),
            manifest: "packages/same.toml".into(),
        }],
        tools: vec![CatalogEntry {
            id: "same".into(),
            manifest: "tools/same.toml".into(),
        }],
    };
    assert!(validate_index(&index).is_err());
}
#[test]
fn rejects_invalid_download_metadata() {
    let v = VersionManifest {
        version: "1".into(),
        channel: None,
        download: Download {
            url: "http://example.com/a.zip".into(),
            sha256: "x".into(),
            filename: "a.zip".into(),
            format: "zip".into(),
        },
        platform: Platform {
            operating_system: "windows".into(),
            architecture: "x64".into(),
        },
        install: Install {
            directory: "bin/a".into(),
            entrypoint: None,
            strip_components: 1,
            method: "archive".into(),
        },
        dependencies: vec![],
        environment: BTreeMap::new(),
        configuration: serde_json::Value::Null,
    };
    assert!(validate_version(&v).is_err());
}

#[tokio::test]
async fn repository_catalog_and_all_version_files_validate() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("package/manifests");
    let catalog = load_from(&root)
        .await
        .expect("repository manifests must agree with index and schema");
    assert!(catalog.items.contains_key("composer"));
    assert!(catalog.items.contains_key("adminer"));
    assert!(catalog.items["php"].versions.len() >= 2);
    assert!(catalog.items["composer"].versions.len() >= 2);
}
