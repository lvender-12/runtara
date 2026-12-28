use super::*;
use crate::package::manager::ServiceLaunchSpec;

fn temp_root(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "runtara-{label}-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn spec(name: &str, install_dir: PathBuf, data_dir: Option<PathBuf>) -> ServiceLaunchSpec {
    ServiceLaunchSpec {
        name: name.into(),
        executable: install_dir.join("server.exe"),
        install_dir,
        data_dir,
        adapter: name.into(),
        default_port: 3306,
    }
}

#[tokio::test]
async fn mysql_initializer_leaves_initialized_data_untouched() {
    let root = temp_root("mysql-initialized");
    let data = root.join("data");
    std::fs::create_dir_all(data.join("mysql")).unwrap();
    std::fs::write(data.join("mysql/keep"), b"safe").unwrap();
    initialize_database(&spec("mysql", root.clone(), Some(data.clone())), &data)
        .await
        .unwrap();
    assert_eq!(std::fs::read(data.join("mysql/keep")).unwrap(), b"safe");
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn database_initializers_refuse_nonempty_uninitialized_directories() {
    let root = temp_root("db-refusal");
    let data = root.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("user-file"), b"keep").unwrap();
    let error = initialize_database(&spec("mysql", root.clone(), Some(data.clone())), &data)
        .await
        .unwrap_err();
    assert!(error.contains("refusing to modify"));
    let pg_spec = ServiceLaunchSpec {
        adapter: "postgresql".into(),
        ..spec("postgresql", root.clone(), Some(data.clone()))
    };
    let error = initialize_postgresql(&pg_spec, &data).await.unwrap_err();
    assert!(error.contains("refusing to modify"));
    assert_eq!(std::fs::read(data.join("user-file")).unwrap(), b"keep");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn cygwin_path_is_normalized_for_current_platform() {
    let path = Path::new("folder\\data");
    #[cfg(windows)]
    assert_eq!(cygwin_path(path), "folder/data");
    #[cfg(not(windows))]
    assert_eq!(cygwin_path(path), path.to_string_lossy());
}
