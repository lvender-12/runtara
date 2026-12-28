use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    archive,
    downloader::{self, PackageProgress},
};

static PACKAGE_LOCK: LazyLock<tokio::sync::Mutex<()>> =
    LazyLock::new(|| tokio::sync::Mutex::const_new(()));

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DownloadedPackage {
    pub version: String,
    pub path: String,
    #[serde(default)]
    pub installed_path: Option<String>,
    #[serde(default)]
    pub install_error: Option<String>,
    #[serde(default)]
    pub cleanup_error: Option<String>,
    #[serde(default)]
    pub checksum_verified: bool,
    #[serde(default = "default_source")]
    pub source: String,
}

fn default_source() -> String {
    "catalog".into()
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct DownloadRegistry {
    pub packages: BTreeMap<String, DownloadedPackage>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ActiveRuntimes {
    pub schema_version: u32,
    pub versions: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
struct PackageManifest {
    package: PackageMetadata,
    download: DownloadMetadata,
    install: InstallMetadata,
    executable: ExecutableMetadata,
    service: ServiceMetadata,
}
#[derive(Debug, Clone, Deserialize)]
struct PackageMetadata {
    name: String,
    display_name: String,
    version: String,
    vendor: String,
    platform: String,
}
#[derive(Debug, Clone, Deserialize)]
struct DownloadMetadata {
    url: String,
    filename: String,
    format: String,
    sha256: String,
}
#[derive(Debug, Clone, Deserialize)]
struct InstallMetadata {
    destination: String,
    strip_components: usize,
}
#[derive(Debug, Clone, Deserialize)]
struct ExecutableMetadata {
    server: String,
}
#[derive(Debug, Clone, Deserialize)]
struct ServiceMetadata {
    adapter: String,
    default_port: u16,
}

#[derive(Debug, Clone)]
pub struct ServiceLaunchSpec {
    pub name: String,
    pub executable: PathBuf,
    pub install_dir: PathBuf,
    pub data_dir: Option<PathBuf>,
    pub adapter: String,
    pub default_port: u16,
}

pub fn service_launch_spec(name: &str) -> Result<ServiceLaunchSpec, String> {
    service_launch_spec_version(name, None)
}

pub fn service_launch_spec_version(
    name: &str,
    version: Option<&str>,
) -> Result<ServiceLaunchSpec, String> {
    let root = crate::config::paths::app_root();
    let registry = load_registry()?;
    let selected_version = match version {
        Some(v) => v.to_owned(),
        None => active_version_for(name, &registry)?,
    };
    let package = find_installed_package(&registry, name, &selected_version)?;
    let install_dir = PathBuf::from(
        package
            .installed_path
            .as_deref()
            .ok_or_else(|| format!("{name}@{selected_version} installation path is missing"))?,
    );
    if !install_dir.is_dir() {
        return Err(format!(
            "{name}@{selected_version} is not installed at {}",
            install_dir.display()
        ));
    }

    if name == "redis" {
        let executable = find_file(&install_dir, "RedisService.exe")
            .map(|path| (path, "redis"))
            .or_else(|| {
                find_file(&install_dir, "redis-server.exe").map(|path| (path, "redis-server"))
            })
            .ok_or_else(|| {
                format!(
                    "Redis server executable was not found under {}",
                    install_dir.display()
                )
            })?;
        let executable_dir = executable.0.parent().unwrap_or(&install_dir).to_owned();
        return Ok(ServiceLaunchSpec {
            name: name.to_owned(),
            executable: executable.0,
            install_dir: executable_dir,
            data_dir: Some(root.join("data/redis")),
            adapter: executable.1.into(),
            default_port: 6379,
        });
    }

    if name == "postgresql" {
        let executable = [
            install_dir.join("bin/postgres.exe"),
            install_dir.join("pgsql/bin/postgres.exe"),
            install_dir.join("postgres.exe"),
        ]
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| format!("postgres.exe was not found under {}", install_dir.display()))?;
        let basedir = executable
            .parent()
            .and_then(|p| p.parent())
            .unwrap_or(&install_dir)
            .to_owned();
        return Ok(ServiceLaunchSpec {
            name: name.to_owned(),
            executable,
            install_dir: basedir,
            data_dir: Some(root.join("data/postgresql")),
            adapter: "postgresql".into(),
            default_port: 5432,
        });
    }

    if name == "node" {
        let executable = [
            install_dir.join("node.exe"),
            install_dir.join("bin/node.exe"),
        ]
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| format!("node.exe was not found under {}", install_dir.display()))?;
        return Ok(ServiceLaunchSpec {
            name: name.to_owned(),
            executable,
            install_dir: install_dir.clone(),
            data_dir: None,
            adapter: "node".into(),
            default_port: 0,
        });
    }

    let manifest = crate::package::catalog::load_cached_version(name, &selected_version)
        .or_else(|_| fallback_imported_manifest(name, &install_dir))?;
    let executable_relative = manifest
        .configuration
        .get("executable")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("cached {name} manifest has no service executable"))?;
    if executable_relative.is_empty()
        || Path::new(executable_relative)
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!("cached {name} executable path is unsafe"));
    }
    let executable = install_dir.join(executable_relative);
    if !executable.is_file() {
        return Err(format!(
            "service executable is missing: {}",
            executable.display()
        ));
    }
    let service = manifest
        .configuration
        .get("service")
        .ok_or_else(|| format!("cached {name} manifest has no service configuration"))?;
    let adapter = service
        .get("adapter")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("cached {name} service adapter is missing"))?;
    let default_port = service
        .get("default_port")
        .and_then(serde_json::Value::as_u64)
        .and_then(|port| u16::try_from(port).ok())
        .filter(|port| *port != 0)
        .ok_or_else(|| format!("cached {name} service port is invalid"))?;
    let data_dir = matches!(name, "mysql" | "mariadb").then(|| root.join("data").join(name));
    Ok(ServiceLaunchSpec {
        name: name.to_owned(),
        executable,
        install_dir,
        data_dir,
        adapter: adapter.to_owned(),
        default_port,
    })
}

fn fallback_imported_manifest(
    name: &str,
    install_dir: &Path,
) -> Result<crate::package::catalog::VersionManifest, String> {
    let (executable, adapter, port) = match name {
        "php" => {
            let exe = ["php-cgi.exe", "php.exe"]
                .into_iter()
                .find(|file| install_dir.join(file).is_file())
                .ok_or_else(|| "imported PHP folder has no php-cgi.exe/php.exe".to_owned())?;
            (exe, "fastcgi", 9000u16)
        }
        "mysql" => ("bin/mysqld.exe", "mysql", 3306u16),
        "apache" => ("bin/httpd.exe", "apache", 80u16),
        _ => {
            return Err(format!(
                "no cached manifest for {name} and no imported fallback is available"
            ));
        }
    };
    Ok(crate::package::catalog::VersionManifest {
        version: "imported".into(),
        channel: None,
        download: crate::package::catalog::Download {
            url: "https://localhost/imported".into(),
            sha256: "imported".into(),
            filename: "imported.zip".into(),
            format: "zip".into(),
        },
        platform: crate::package::catalog::Platform {
            operating_system: "windows".into(),
            architecture: "x86_64".into(),
        },
        install: crate::package::catalog::Install {
            directory: format!("bin/{name}"),
            entrypoint: None,
            strip_components: 0,
            method: "imported".into(),
        },
        dependencies: Vec::new(),
        environment: BTreeMap::new(),
        configuration: serde_json::json!({
            "executable": executable,
            "service": { "adapter": adapter, "default_port": port }
        }),
    })
}

pub fn installed_versions(name: &str) -> Result<Vec<String>, String> {
    let registry = load_registry()?;
    let mut versions = registry
        .packages
        .iter()
        .filter_map(|(key, package)| {
            let version = key
                .strip_prefix(&format!("{name}@"))
                .or_else(|| (key == name).then_some(package.version.as_str()))?;
            package
                .installed_path
                .as_ref()
                .filter(|path| Path::new(path).exists())
                .map(|_| version.to_owned())
        })
        .collect::<Vec<_>>();
    versions.sort();
    versions.dedup();
    Ok(versions)
}

pub fn installed_package_dir(name: &str, version: Option<&str>) -> Result<PathBuf, String> {
    let registry = load_registry()?;
    let selected = match version {
        Some(v) => v.to_owned(),
        None => active_version_for(name, &registry)?,
    };
    let package = find_installed_package(&registry, name, &selected)?;
    let path = PathBuf::from(
        package
            .installed_path
            .as_deref()
            .ok_or_else(|| format!("{name}@{selected} has no install path"))?,
    );
    if !path.exists() {
        return Err(format!(
            "{name}@{selected} is missing at {}",
            path.display()
        ));
    }
    Ok(path)
}

pub fn installed_tool_file(name: &str, version: Option<&str>) -> Result<PathBuf, String> {
    let registry = load_registry()?;
    let selected = match version {
        Some(v) => v.to_owned(),
        None => {
            let mut versions = installed_versions(name)?;
            if versions.is_empty() {
                return Err(format!("{name} is not installed"));
            }
            versions.remove(0)
        }
    };
    let package = find_installed_package(&registry, name, &selected)?;
    let path = PathBuf::from(
        package
            .installed_path
            .as_deref()
            .ok_or_else(|| format!("{name}@{selected} has no install path"))?,
    );
    if path.is_file() {
        return Ok(path);
    }
    if path.is_dir() {
        for candidate in [
            path.join("composer.phar"),
            path.join("composer.bat"),
            path.join("composer.exe"),
            path.join(&selected).join("composer.phar"),
            path.join("index.php"),
            path.join("adminer.php"),
            path.join(&selected).join("index.php"),
            path.join(&selected).join("adminer.php"),
        ] {
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(format!(
        "{name}@{selected} executable was not found under {}",
        path.display()
    ))
}

fn find_installed_package<'a>(
    registry: &'a DownloadRegistry,
    name: &str,
    version: &str,
) -> Result<&'a DownloadedPackage, String> {
    let key = format!("{name}@{version}");
    if let Some(package) = registry.packages.get(&key) {
        return Ok(package);
    }
    if let Some(package) = registry.packages.get(name)
        && package.version == version
    {
        return Ok(package);
    }
    Err(format!("{name}@{version} is not installed"))
}

pub fn active_version_for(name: &str, registry: &DownloadRegistry) -> Result<String, String> {
    let active = load_active_runtimes().ok();
    if let Some(version) = active.as_ref().and_then(|a| a.versions.get(name))
        && find_installed_package(registry, name, version).is_ok()
    {
        return Ok(version.clone());
    }
    let versions = installed_versions(name)?;
    match versions.as_slice() {
        [] => Err(format!("{name} is not installed")),
        [only] => Ok(only.clone()),
        many => Err(format!(
            "multiple {name} versions are installed ({}); select an active version in Services or a project before starting",
            many.join(", ")
        )),
    }
}

pub fn load_active_runtimes() -> Result<ActiveRuntimes, String> {
    let path = active_runtimes_path();
    if !path.exists() {
        return Ok(ActiveRuntimes {
            schema_version: 1,
            versions: BTreeMap::new(),
        });
    }
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    toml::from_str(&text).map_err(|e| format!("invalid active_runtimes.toml: {e}"))
}

pub fn set_active_runtime(name: &str, version: &str) -> Result<(), String> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err("invalid package name".into());
    }
    let registry = load_registry()?;
    find_installed_package(&registry, name, version)?;
    let mut active = load_active_runtimes()?;
    active.schema_version = 1;
    active.versions.insert(name.to_owned(), version.to_owned());
    persist_active_runtimes(&active)
}

fn persist_active_runtimes(active: &ActiveRuntimes) -> Result<(), String> {
    let path = active_runtimes_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = toml::to_string_pretty(active).map_err(|e| e.to_string())?;
    let temp = path.with_extension(format!("tmp.{}", std::process::id()));
    std::fs::write(&temp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&temp, &path).map_err(|e| e.to_string())
}

fn active_runtimes_path() -> PathBuf {
    crate::config::paths::app_root().join("config/active_runtimes.toml")
}

pub async fn register_imported_package(
    name: &str,
    version: &str,
    install_dir: &Path,
    _executable_name: Option<&str>,
) -> Result<DownloadedPackage, String> {
    let _guard = PACKAGE_LOCK.lock().await;
    if !install_dir.is_dir() {
        return Err(format!(
            "import path is not a directory: {}",
            install_dir.display()
        ));
    }
    let key = format!("{name}@{version}");
    let mut registry = load_registry()?;
    if registry.packages.contains_key(&key) {
        return Err(format!("{key} is already registered"));
    }
    let package = DownloadedPackage {
        version: version.to_owned(),
        path: String::new(),
        installed_path: Some(install_dir.to_string_lossy().into_owned()),
        install_error: None,
        cleanup_error: None,
        checksum_verified: false,
        source: "imported".into(),
    };
    registry.packages.insert(key, package.clone());
    persist_registry(&registry).await?;
    let active = load_active_runtimes().unwrap_or_default();
    if !active.versions.contains_key(name) {
        let _ = set_active_runtime(name, version);
    }
    Ok(package)
}

pub fn migrate_registry_keys(registry: &mut DownloadRegistry) -> bool {
    let mut changed = false;
    let legacy_keys = registry
        .packages
        .keys()
        .filter(|key| !key.contains('@'))
        .cloned()
        .collect::<Vec<_>>();
    for key in legacy_keys {
        let Some(mut package) = registry.packages.remove(&key) else {
            continue;
        };
        if package.source == "catalog" || package.source.is_empty() {
            package.source = "legacy".into();
        }
        let versioned = format!("{key}@{}", package.version);
        if !registry.packages.contains_key(&versioned) {
            registry.packages.insert(versioned.clone(), package);
            changed = true;
            let mut active = load_active_runtimes().unwrap_or_default();
            if let std::collections::btree_map::Entry::Vacant(entry) = active.versions.entry(key) {
                entry.insert(versioned.split('@').nth(1).unwrap_or("").to_owned());
                let _ = persist_active_runtimes(&active);
            }
        } else {
            changed = true;
        }
    }
    changed
}

fn find_file(root: &Path, filename: &str) -> Option<PathBuf> {
    let mut pending = vec![(root.to_owned(), 0usize)];
    while let Some((directory, depth)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_file()
                && entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(filename)
            {
                return Some(path);
            }
            if depth < 4 && file_type.is_dir() {
                pending.push((path, depth + 1));
            }
        }
    }
    None
}

pub async fn install_catalog_version(
    client: reqwest::Client,
    id: String,
    version: crate::package::catalog::VersionManifest,
    progress_tx: tokio::sync::mpsc::Sender<PackageProgress>,
) -> Result<DownloadedPackage, String> {
    let _guard = PACKAGE_LOCK.lock().await;
    if id == "phpmyadmin" && version.version == "5.2.3" {
        crate::tools::manager::install(&client, progress_tx).await?;
        let destination = crate::config::paths::app_root().join("tools/phpmyadmin");
        return Ok(DownloadedPackage {
            version: "5.2.3".into(),
            path: String::new(),
            installed_path: Some(destination.to_string_lossy().into_owned()),
            install_error: None,
            cleanup_error: None,
            checksum_verified: true,
            source: "catalog".into(),
        });
    }
    if version.download.sha256 == "unverified" {
        return Err("This catalog version has no verified SHA-256 checksum, so Runtara will not install it.".into());
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || !version
            .version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
    {
        return Err("invalid package id or version".into());
    }
    if !matches!(version.download.format.as_str(), "zip" | "file") {
        return Err("unsupported catalog download format".into());
    }
    if Path::new(&version.download.filename).components().count() != 1
        || !version
            .download
            .filename
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err("unsafe catalog download filename".into());
    }
    let root = crate::config::paths::app_root();
    // Keep web tools under tools/<id> even when a stale catalog cache still
    // points at Apache's htdocs (or another legacy path).
    let install_directory = match id.as_str() {
        "adminer" => "tools/adminer".to_owned(),
        _ => version.install.directory.clone(),
    };
    let base = root.join(&install_directory);
    // Adminer is a single PHP entrypoint: always use tools/adminer flat.
    // Other tools may nest under tools/<id>/<version> when the base already exists.
    let destination = if id == "adminer" {
        base.clone()
    } else if base.exists() {
        base.join(&version.version)
    } else {
        base.clone()
    };
    if destination.exists() {
        if let Some(installed_path) = complete_catalog_install_path(&destination, &version) {
            let package = DownloadedPackage {
                version: version.version.clone(),
                path: String::new(),
                installed_path: Some(installed_path.to_string_lossy().into_owned()),
                install_error: None,
                cleanup_error: None,
                checksum_verified: true,
                source: "catalog".into(),
            };
            let mut registry = load_registry()?;
            registry
                .packages
                .insert(format!("{id}@{}", package.version), package.clone());
            persist_registry(&registry).await?;
            return Ok(package);
        }
        if destination.is_dir() {
            tokio::fs::remove_dir_all(&destination).await.map_err(|e| {
                format!(
                    "could not clear incomplete install at {}: {e}",
                    destination.display()
                )
            })?;
        } else {
            tokio::fs::remove_file(&destination).await.map_err(|e| {
                format!(
                    "could not clear incomplete install at {}: {e}",
                    destination.display()
                )
            })?;
        }
    }
    let downloads = root.join("downloads");
    tokio::fs::create_dir_all(&downloads)
        .await
        .map_err(|e| e.to_string())?;
    let archive_path = downloads.join(&version.download.filename);
    let temporary = downloads.join(format!(
        "{}.{}.part",
        version.download.filename,
        std::process::id()
    ));
    let _ = tokio::fs::remove_file(&temporary).await;
    downloader::download(&client, &version.download.url, &temporary, |p| {
        let _ = progress_tx.try_send(PackageProgress::Downloading(p));
    })
    .await
    .map_err(|e| e.to_string())?;
    let actual = hash_file(&temporary).await?;
    if !checksum_matches(&version.download.sha256, &actual) {
        let _ = tokio::fs::remove_file(&temporary).await;
        return Err(format!(
            "SHA-256 mismatch for {}: expected {}, received {}",
            version.download.filename, version.download.sha256, actual
        ));
    }
    if version.download.format == "file" {
        let entry = version
            .install
            .entrypoint
            .as_deref()
            .unwrap_or(&version.download.filename);
        if !Path::new(entry)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
        {
            let _ = tokio::fs::remove_file(&temporary).await;
            return Err("unsafe installation filename".into());
        }
        let target = destination.join(entry);
        if target.exists() {
            let _ = tokio::fs::remove_file(&temporary).await;
            return Err(format!("{} is already installed", target.display()));
        }
        tokio::fs::create_dir_all(&destination)
            .await
            .map_err(|e| e.to_string())?;
        tokio::fs::rename(&temporary, &target)
            .await
            .map_err(|e| e.to_string())?;
        let package = DownloadedPackage {
            version: version.version,
            path: String::new(),
            installed_path: Some(target.to_string_lossy().into_owned()),
            install_error: None,
            cleanup_error: None,
            checksum_verified: true,
            source: "catalog".into(),
        };
        let mut registry = load_registry()?;
        registry
            .packages
            .insert(format!("{id}@{}", package.version), package.clone());
        persist_registry(&registry).await?;
        if id == "adminer"
            && let (Ok(apache), Ok(php)) =
                (service_launch_spec("apache"), service_launch_spec("php"))
        {
            let _ = crate::tools::manager::ensure_adminer_route(&apache, php.default_port);
        }
        return Ok(package);
    }
    if archive_path.exists() {
        tokio::fs::remove_file(&archive_path)
            .await
            .map_err(|e| e.to_string())?;
    }
    tokio::fs::rename(&temporary, &archive_path)
        .await
        .map_err(|e| e.to_string())?;
    let parent = destination
        .parent()
        .ok_or("installation directory has no parent")?;
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|e| e.to_string())?;
    let stage = parent.join(format!(
        ".{}.{}-staging-{}",
        id,
        version.version,
        std::process::id()
    ));
    let _ = tokio::fs::remove_dir_all(&stage).await;
    let archive_copy = archive_path.clone();
    let stage_copy = stage.clone();
    let strip = version.install.strip_components;
    let tx = progress_tx.clone();
    let extracted = tokio::task::spawn_blocking(move || {
        archive::extract_zip_staged(
            &archive_copy,
            &stage_copy,
            strip,
            |processed_entries, total_entries| {
                let _ = tx.try_send(PackageProgress::Extracting(
                    super::downloader::ExtractionProgress {
                        processed_entries,
                        total_entries,
                    },
                ));
            },
        )
    })
    .await
    .map_err(|e| format!("catalog extraction task failed: {e}"))?;
    if let Err(error) = extracted {
        let _ = tokio::fs::remove_dir_all(&stage).await;
        return Err(error);
    }
    tokio::fs::rename(&stage, &destination).await.map_err(|e| {
        let _ = std::fs::remove_dir_all(&stage);
        format!("could not publish installation: {e}")
    })?;
    let package = DownloadedPackage {
        version: version.version,
        path: String::new(),
        installed_path: Some(destination.to_string_lossy().into_owned()),
        install_error: None,
        cleanup_error: None,
        checksum_verified: true,
        source: "catalog".into(),
    };
    let mut registry = load_registry()?;
    registry
        .packages
        .insert(format!("{id}@{}", package.version), package.clone());
    persist_registry(&registry).await?;
    let _ = tokio::fs::remove_file(archive_path).await;
    Ok(package)
}

fn validate_manifest(text: &str, expected_name: &str) -> Result<PackageManifest, String> {
    let m: PackageManifest = toml::from_str(text).map_err(|e| format!("manifest TOML: {e}"))?;
    let ident = |s: &str| {
        !s.is_empty()
            && s.len() <= 64
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    if !ident(&m.package.name) || m.package.name != expected_name {
        return Err(format!(
            "package.name must be a safe identifier matching '{expected_name}'"
        ));
    }
    if m.package.version.trim().is_empty()
        || m.package.display_name.trim().is_empty()
        || m.package.vendor.trim().is_empty()
    {
        return Err(
            "package.version, package.display_name, and package.vendor must not be empty".into(),
        );
    }
    if m.package.platform != "windows-x86_64" {
        return Err(format!(
            "unsupported package.platform '{}'; only windows-x86_64 is supported",
            m.package.platform
        ));
    }
    if m.download.format != "zip" {
        return Err(format!(
            "unsupported download.format '{}'; only zip is supported",
            m.download.format
        ));
    }
    let url = reqwest::Url::parse(&m.download.url)
        .map_err(|e| format!("download.url is invalid: {e}"))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("download.url must be an HTTPS URL without embedded credentials".into());
    }
    let filename = Path::new(&m.download.filename);
    if filename.components().count() != 1
        || filename.file_name().is_none()
        || m.download.filename == "."
        || m.download.filename == ".."
        || !m
            .download
            .filename
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        || !m.download.filename.to_ascii_lowercase().ends_with(".zip")
    {
        return Err("download.filename must be a plain .zip filename".into());
    }
    if m.download.sha256 != "unverified"
        && (m.download.sha256.len() != 64
            || !m.download.sha256.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(
            "download.sha256 must contain 64 hexadecimal digits or the literal 'unverified'".into(),
        );
    }
    let dest = Path::new(&m.install.destination);
    let components: Vec<_> = dest.components().collect();
    if components.len() != 2
        || components[0] != Component::Normal("bin".as_ref())
        || components[1] != Component::Normal(m.package.name.as_str().as_ref())
    {
        return Err("install.destination must be exactly bin/<package name>".into());
    }
    let executable = Path::new(&m.executable.server);
    if executable.is_absolute()
        || executable
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(
            "executable.server must be a safe relative path inside the package directory".into(),
        );
    }
    if m.service.adapter.is_empty()
        || !m
            .service
            .adapter
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        || m.service.default_port == 0
    {
        return Err("service.adapter must not be empty and service.default_port must be between 1 and 65535".into());
    }
    Ok(m)
}

fn manifest(root: &Path, name: &str) -> Result<PackageManifest, String> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("invalid package name".into());
    }
    let path = root.join("package/manifests").join(format!("{name}.toml"));
    let contents = std::fs::read_to_string(&path)
        .map_err(|e| format!("could not read {}: {e}", path.display()))?;
    validate_manifest(&contents, name)
}

pub fn load_registry() -> Result<DownloadRegistry, String> {
    let path = registry_path();
    std::fs::create_dir_all(
        path.parent()
            .ok_or("package registry has no parent directory")?,
    )
    .map_err(|e| e.to_string())?;
    if !path.exists() {
        std::fs::write(&path, "").map_err(|e| e.to_string())?;
    }
    let contents = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut registry: DownloadRegistry =
        toml::from_str(&contents).map_err(|e| format!("invalid package registry TOML: {e}"))?;
    for (name, package) in &mut registry.packages {
        let root = crate::config::paths::app_root();
        if !name.contains('@') {
            let installed_folder = root.join("bin").join(name);
            if installed_folder.is_dir() {
                package.installed_path = Some(installed_folder.to_string_lossy().into_owned());
            }
        }
        if package
            .installed_path
            .as_ref()
            .is_some_and(|p| !Path::new(p).is_dir() && !Path::new(p).is_file())
        {
            package.installed_path = None;
        }
        if !package.path.is_empty() && !Path::new(&package.path).is_file() {
            package.path.clear();
        }
        if package.source.is_empty() {
            package.source = default_source();
        }
    }
    if migrate_registry_keys(&mut registry) {
        let serialized = toml::to_string_pretty(&registry)
            .map_err(|e| format!("could not serialize migrated registry: {e}"))?;
        let temp = path.with_extension(format!("migrate-tmp.{}", std::process::id()));
        std::fs::write(&temp, serialized).map_err(|e| e.to_string())?;
        std::fs::rename(&temp, &path).map_err(|e| e.to_string())?;
    }
    Ok(registry)
}

pub async fn download_package(
    client: reqwest::Client,
    package_name: String,
    progress_tx: tokio::sync::mpsc::Sender<PackageProgress>,
) -> Result<DownloadedPackage, String> {
    let _guard = PACKAGE_LOCK.lock().await;
    let root = crate::config::paths::app_root();
    let m = manifest(&root, &package_name)?;
    let dir = root.join("downloads");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("could not create download directory: {e}"))?;
    let final_path = dir.join(&m.download.filename);
    let temp_path = dir.join(format!("{}.part", m.download.filename));
    let _temp_cleanup = TempCleanup(temp_path.clone());
    let _ = tokio::fs::remove_file(&temp_path).await;
    downloader::download(&client, &m.download.url, &temp_path, |p| {
        let _ = progress_tx.try_send(PackageProgress::Downloading(p));
    })
    .await
    .map_err(|e| e.to_string())?;
    let actual = hash_file(&temp_path).await?;
    let verified = m.download.sha256 != "unverified";
    if verified && !checksum_matches(&m.download.sha256, &actual) {
        let _ = tokio::fs::remove_file(&temp_path).await;
        return Err(format!(
            "SHA-256 mismatch for {}: expected {}, received {}",
            m.download.filename, m.download.sha256, actual
        ));
    }
    if final_path.exists() {
        tokio::fs::remove_file(&final_path)
            .await
            .map_err(|e| format!("could not replace previous archive: {e}"))?;
    }
    tokio::fs::rename(&temp_path, &final_path)
        .await
        .map_err(|e| format!("could not finalize download: {e}"))?;
    let package = DownloadedPackage {
        version: m.package.version.clone(),
        path: final_path.to_string_lossy().into_owned(),
        installed_path: None,
        install_error: None,
        cleanup_error: None,
        checksum_verified: verified,
        source: "legacy".into(),
    };
    store_package(&package_name, package.clone()).await?;
    let _ = progress_tx.try_send(PackageProgress::Extracting(
        super::downloader::ExtractionProgress {
            processed_entries: 0,
            total_entries: 0,
        },
    ));
    match install_locked(&root, &package_name, m, package.clone(), progress_tx).await {
        Ok(installed) => Ok(installed),
        Err(error) => {
            let mut downloaded = package;
            downloaded.install_error = Some(error);
            store_package(&package_name, downloaded.clone()).await?;
            Ok(downloaded)
        }
    }
}

pub async fn install_package(
    name: &str,
    progress_tx: tokio::sync::mpsc::Sender<PackageProgress>,
) -> Result<DownloadedPackage, String> {
    let _guard = PACKAGE_LOCK.lock().await;
    let root = crate::config::paths::app_root();
    let m = manifest(&root, name)?;
    let package = load_registry()?
        .packages
        .get(name)
        .cloned()
        .ok_or_else(|| format!("{name} has not been downloaded"))?;
    install_locked(&root, name, m, package, progress_tx).await
}

async fn install_locked(
    root: &Path,
    name: &str,
    m: PackageManifest,
    mut package: DownloadedPackage,
    progress_tx: tokio::sync::mpsc::Sender<PackageProgress>,
) -> Result<DownloadedPackage, String> {
    let archive_path = if package.path.is_empty() {
        root.join("downloads").join(&m.download.filename)
    } else {
        PathBuf::from(&package.path)
    };
    if !archive_path.is_file() {
        return Err(format!(
            "download archive is missing: {}",
            archive_path.display()
        ));
    }
    let actual = hash_file(&archive_path).await?;
    package.checksum_verified = m.download.sha256 != "unverified";
    if package.checksum_verified && !checksum_matches(&m.download.sha256, &actual) {
        return Err(format!(
            "SHA-256 mismatch for {}: expected {}, received {}",
            m.download.filename, m.download.sha256, actual
        ));
    }
    let destination = root.join(&m.install.destination);
    if destination.exists() {
        return Err(format!(
            "{} is already installed; remove it before replacing",
            destination.display()
        ));
    }
    let bin = root.join("bin");
    tokio::fs::create_dir_all(&bin)
        .await
        .map_err(|e| format!("could not create bin directory: {e}"))?;
    let stage = bin.join(format!(".{name}.staging-{}", std::process::id()));
    if stage.exists() {
        tokio::fs::remove_dir_all(&stage)
            .await
            .map_err(|e| format!("could not clear stale staging directory: {e}"))?;
    }
    let a = archive_path.clone();
    let s = stage.clone();
    let strip = m.install.strip_components;
    let extracted = tokio::task::spawn_blocking(move || {
        archive::extract_zip_staged(&a, &s, strip, |processed_entries, total_entries| {
            let _ = progress_tx.try_send(PackageProgress::Extracting(
                super::downloader::ExtractionProgress {
                    processed_entries,
                    total_entries,
                },
            ));
        })
    })
    .await
    .map_err(|e| format!("package extraction task failed: {e}"))?;
    if let Err(error) = extracted {
        let _ = tokio::fs::remove_dir_all(&stage).await;
        return Err(error);
    }
    if let Err(error) = tokio::fs::rename(&stage, &destination).await {
        let _ = tokio::fs::remove_dir_all(&stage).await;
        return Err(format!("could not publish package installation: {error}"));
    }
    package.installed_path = Some(destination.to_string_lossy().into_owned());
    package.install_error = None;
    package.cleanup_error = None;
    store_package(name, package.clone()).await?;
    match tokio::fs::remove_file(&archive_path).await {
        Ok(()) => package.path.clear(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => package.path.clear(),
        Err(e) => {
            package.cleanup_error = Some(format!(
                "installed successfully, but could not remove download archive: {e}"
            ))
        }
    }
    store_package(name, package.clone()).await?;
    Ok(package)
}

pub async fn remove_package(name: &str) -> Result<(), String> {
    let _guard = PACKAGE_LOCK.lock().await;
    let root = crate::config::paths::app_root();
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err("invalid package name".into());
    }
    let mut registry = load_registry()?;
    let destination = root.join("bin").join(name);
    if destination.exists() {
        tokio::fs::remove_dir_all(&destination)
            .await
            .map_err(|e| format!("could not remove {}: {e}", destination.display()))?;
    }
    let download_dir = root.join("downloads");
    let archive_paths = registry
        .packages
        .iter()
        .filter(|(key, _)| key == &name || key.starts_with(&format!("{name}@")))
        .filter(|&(_, package)| !package.path.is_empty())
        .map(|(_, package)| PathBuf::from(&package.path))
        .filter(|path| path.starts_with(&download_dir))
        .collect::<Vec<_>>();
    for archive_path in archive_paths {
        if archive_path.is_file() {
            tokio::fs::remove_file(&archive_path)
                .await
                .map_err(|e| format!("could not remove {}: {e}", archive_path.display()))?;
        }
    }
    registry
        .packages
        .retain(|key, _| key != name && !key.starts_with(&format!("{name}@")));
    persist_registry(&registry).await
}

pub async fn remove_catalog_tool_version(id: &str, version: &str) -> Result<(), String> {
    let _guard = PACKAGE_LOCK.lock().await;
    let safe_identifier = |value: &str| {
        !value.is_empty()
            && value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'+')
            })
    };
    if !safe_identifier(id) || !safe_identifier(version) {
        return Err("invalid tool id or version".into());
    }
    let key = format!("{id}@{version}");
    let root = crate::config::paths::app_root();
    let base = root.join("tools").join(id);
    let mut registry = load_registry()?;
    let package = registry
        .packages
        .get(&key)
        .cloned()
        .ok_or_else(|| format!("{id} {version} is not registered as installed"))?;

    if let Some(installed_path) = package.installed_path.as_deref() {
        let installed = Path::new(installed_path);
        let relative = installed
            .strip_prefix(&base)
            .map_err(|_| format!("refusing to remove tool outside {}", base.display()))?;
        if relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err("tool install path is unsafe".into());
        }
        if installed == base {
            let protected = registry
                .packages
                .iter()
                .filter(|(other_key, _)| {
                    other_key.starts_with(&format!("{id}@")) && *other_key != &key
                })
                .filter_map(|(_, other)| other.installed_path.as_deref())
                .filter_map(|path| Path::new(path).strip_prefix(&base).ok())
                .filter_map(|path| path.components().next())
                .filter_map(|component| match component {
                    Component::Normal(name) => Some(name.to_owned()),
                    _ => None,
                })
                .collect::<std::collections::BTreeSet<_>>();
            if installed.is_dir() {
                for entry in std::fs::read_dir(installed).map_err(|error| {
                    format!("could not inspect {}: {error}", installed.display())
                })? {
                    let entry = entry.map_err(|error| error.to_string())?;
                    if protected.contains(&entry.file_name()) {
                        continue;
                    }
                    let path = entry.path();
                    if entry
                        .file_type()
                        .map_err(|error| error.to_string())?
                        .is_dir()
                    {
                        tokio::fs::remove_dir_all(&path).await.map_err(|error| {
                            format!("could not remove {}: {error}", path.display())
                        })?;
                    } else {
                        tokio::fs::remove_file(&path).await.map_err(|error| {
                            format!("could not remove {}: {error}", path.display())
                        })?;
                    }
                }
            }
        } else if installed.is_dir() {
            tokio::fs::remove_dir_all(installed)
                .await
                .map_err(|error| format!("could not remove {}: {error}", installed.display()))?;
        } else if installed.is_file() {
            tokio::fs::remove_file(installed)
                .await
                .map_err(|error| format!("could not remove {}: {error}", installed.display()))?;
        }
    }

    registry.packages.remove(&key);
    persist_registry(&registry).await
}

async fn store_package(name: &str, package: DownloadedPackage) -> Result<(), String> {
    let mut registry = load_registry()?;
    registry.packages.insert(name.into(), package);
    persist_registry(&registry).await
}
async fn persist_registry(registry: &DownloadRegistry) -> Result<(), String> {
    let serialized = toml::to_string_pretty(registry)
        .map_err(|e| format!("could not serialize package registry: {e}"))?;
    let path = registry_path();
    tokio::fs::create_dir_all(path.parent().ok_or("registry parent missing")?)
        .await
        .map_err(|e| e.to_string())?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    tokio::fs::write(&temp, serialized)
        .await
        .map_err(|e| format!("could not write package registry: {e}"))?;
    tokio::fs::rename(&temp, &path)
        .await
        .map_err(|e| format!("could not atomically update package registry: {e}"))
}
fn registry_path() -> PathBuf {
    crate::config::paths::app_root().join("config/package_downloaded.toml")
}
struct TempCleanup(PathBuf);
impl Drop for TempCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
fn complete_catalog_install_path(
    destination: &Path,
    version: &crate::package::catalog::VersionManifest,
) -> Option<PathBuf> {
    match version.download.format.as_str() {
        "file" => {
            let entry = version
                .install
                .entrypoint
                .as_deref()
                .unwrap_or(&version.download.filename);
            let target = destination.join(entry);
            target.is_file().then_some(target)
        }
        "zip" => {
            if !destination.is_dir() {
                return None;
            }
            let has_content = std::fs::read_dir(destination)
                .ok()?
                .filter_map(Result::ok)
                .any(|entry| {
                    let name = entry.file_name();
                    name != "." && name != ".."
                });
            has_content.then(|| destination.to_path_buf())
        }
        _ => None,
    }
}

fn checksum_matches(expected: &str, actual: &str) -> bool {
    expected.eq_ignore_ascii_case(actual)
}
async fn hash_file(path: &Path) -> Result<String, String> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut file = std::fs::File::open(&path)
            .map_err(|e| format!("could not read {}: {e}", path.display()))?;
        let mut hasher = Sha256::new();
        let mut buffer = [0_u8; 64 * 1024];
        loop {
            let n = file
                .read(&mut buffer)
                .map_err(|e| format!("could not hash archive: {e}"))?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
        }
        Ok(format!("{:x}", hasher.finalize()))
    })
    .await
    .map_err(|e| format!("checksum task failed: {e}"))?
}

#[cfg(test)]
#[path = "../../tests/unit/package_manager.rs"]
mod tests;
