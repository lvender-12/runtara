use std::path::{Component, Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::{
    config::paths,
    package::{archive, downloader},
    process::manager::ProcessManager,
};

#[derive(Debug, Clone, Deserialize)]
struct ToolManifest {
    tool: ToolMetadata,
    download: DownloadMetadata,
    install: InstallMetadata,
    web: WebMetadata,
}
#[derive(Debug, Clone, Deserialize)]
struct ToolMetadata {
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
struct WebMetadata {
    route: String,
    php_port: u16,
    database_port: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStatus {
    NotInstalled,
    Installed,
}

fn manifest() -> Result<ToolManifest, String> {
    let version = crate::package::catalog::load_cached_version("phpmyadmin", "5.2.3")?;
    let configuration = &version.configuration;
    let required_string = |key: &str| {
        configuration
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("cached phpMyAdmin configuration is missing {key}"))
    };
    let required_port = |key: &str| {
        configuration
            .get(key)
            .and_then(serde_json::Value::as_u64)
            .and_then(|port| u16::try_from(port).ok())
            .filter(|port| *port != 0)
            .ok_or_else(|| format!("cached phpMyAdmin configuration has invalid {key}"))
    };
    let platform = format!(
        "{}-{}",
        version.platform.operating_system, version.platform.architecture
    );
    let tool = ToolManifest {
        tool: ToolMetadata {
            name: "phpmyadmin".into(),
            display_name: "phpMyAdmin".into(),
            version: version.version,
            vendor: "The phpMyAdmin contributors".into(),
            platform,
        },
        download: DownloadMetadata {
            url: version.download.url,
            filename: version.download.filename,
            format: version.download.format,
            sha256: version.download.sha256,
        },
        install: InstallMetadata {
            // Always install under tools/ even if a stale catalog cache still
            // points at the older Apache htdocs location.
            destination: "tools/phpmyadmin".into(),
            strip_components: version.install.strip_components,
        },
        web: WebMetadata {
            route: required_string("route")?,
            php_port: required_port("php_port")?,
            database_port: required_port("database_port")?,
        },
    };
    let safe_identifier = |value: &str| {
        !value.is_empty()
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    };
    if tool.tool.name != "phpmyadmin"
        || tool.tool.display_name.is_empty()
        || tool.tool.vendor.is_empty()
        || tool.tool.version.is_empty()
    {
        return Err("tool metadata is incomplete or has an unexpected name".into());
    }
    if tool.tool.platform != "windows-x86_64" {
        return Err(format!(
            "unsupported phpMyAdmin platform '{}'; only windows-x86_64 is supported",
            tool.tool.platform
        ));
    }
    let url = reqwest::Url::parse(&tool.download.url)
        .map_err(|e| format!("invalid phpMyAdmin download URL: {e}"))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("phpMyAdmin download URL must be HTTPS without embedded credentials".into());
    }
    if tool.download.format != "zip"
        || !tool.download.filename.ends_with(".zip")
        || tool.download.filename.contains("..")
        || !tool
            .download
            .filename
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        return Err("phpMyAdmin manifest must use a ZIP archive".into());
    }
    if tool.download.sha256.len() != 64
        || !tool.download.sha256.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("phpMyAdmin manifest SHA-256 must contain 64 hexadecimal digits".into());
    }
    let path = Path::new(&tool.install.destination);
    let components: Vec<_> = path.components().collect();
    if components.len() != 2
        || components[0] != Component::Normal("tools".as_ref())
        || components[1] != Component::Normal("phpmyadmin".as_ref())
    {
        return Err("phpMyAdmin destination must be tools/phpmyadmin".into());
    }
    if !tool.web.route.starts_with('/')
        || !tool.web.route.ends_with('/')
        || tool.web.route.contains("//")
        || !tool
            .web
            .route
            .trim_matches('/')
            .split('/')
            .all(safe_identifier)
        || tool.web.php_port == 0
        || tool.web.database_port == 0
    {
        return Err("phpMyAdmin web route and ports are invalid".into());
    }
    Ok(tool)
}

pub fn status() -> ToolStatus {
    let installed = paths::app_root().join("tools/phpmyadmin");
    if [installed, legacy_install_dir()].iter().any(|directory| {
        directory.join("index.php").is_file() && directory.join("config.inc.php").is_file()
    }) {
        ToolStatus::Installed
    } else {
        ToolStatus::NotInstalled
    }
}

pub async fn install(
    client: &reqwest::Client,
    progress_tx: tokio::sync::mpsc::Sender<downloader::PackageProgress>,
) -> Result<String, String> {
    let m = manifest()?;
    let root = paths::app_root();
    let destination = install_dir(&m);
    if destination.join("index.php").is_file() {
        let persistent_config = persistent_config_path();
        ensure_phpmyadmin_config(&persistent_config, &m)?;
        let installed_config = destination.join("config.inc.php");
        if !installed_config.is_file() {
            tokio::fs::copy(&persistent_config, &installed_config)
                .await
                .map_err(|e| format!("could not restore phpMyAdmin config: {e}"))?;
        }
        ensure_allow_no_password(&installed_config)?;
        return Ok(format!(
            "{} {} is already installed.",
            m.tool.display_name, m.tool.version
        ));
    }
    if destination.exists() {
        return Err(format!(
            "{} already exists but is incomplete; remove or repair it before installing",
            destination.display()
        ));
    }
    let tools_root = root.join("tools");
    tokio::fs::create_dir_all(&tools_root)
        .await
        .map_err(|e| format!("could not create tools directory: {e}"))?;

    let downloads = root.join("downloads");
    tokio::fs::create_dir_all(&downloads)
        .await
        .map_err(|e| format!("could not create downloads directory: {e}"))?;
    let archive_path = downloads.join(&m.download.filename);
    if !archive_path.is_file()
        || hash_file(&archive_path).await?.to_lowercase() != m.download.sha256.to_lowercase()
    {
        let temporary = downloads.join(format!("{}.part", m.download.filename));
        let _ = tokio::fs::remove_file(&temporary).await;
        downloader::download(client, &m.download.url, &temporary, |progress| {
            let _ = progress_tx.try_send(downloader::PackageProgress::Downloading(progress));
        })
        .await
        .map_err(|e| e.to_string())?;
        let actual = hash_file(&temporary).await?;
        if !actual.eq_ignore_ascii_case(&m.download.sha256) {
            let _ = tokio::fs::remove_file(&temporary).await;
            return Err(format!(
                "phpMyAdmin SHA-256 mismatch: expected {}, received {actual}",
                m.download.sha256
            ));
        }
        if archive_path.exists() {
            tokio::fs::remove_file(&archive_path)
                .await
                .map_err(|e| format!("could not replace old phpMyAdmin archive: {e}"))?;
        }
        tokio::fs::rename(&temporary, &archive_path)
            .await
            .map_err(|e| format!("could not finalize phpMyAdmin download: {e}"))?;
    }

    let stage = tools_root.join(format!(".phpmyadmin-staging-{}", uuid::Uuid::new_v4()));
    let archive_for_task = archive_path.clone();
    let stage_for_task = stage.clone();
    let strip = m.install.strip_components;
    let extraction_progress_tx = progress_tx.clone();
    let extraction = tokio::task::spawn_blocking(move || {
        archive::extract_zip_staged(
            &archive_for_task,
            &stage_for_task,
            strip,
            |processed_entries, total_entries| {
                let _ = extraction_progress_tx.try_send(downloader::PackageProgress::Extracting(
                    downloader::ExtractionProgress {
                        processed_entries,
                        total_entries,
                    },
                ));
            },
        )
    })
    .await
    .map_err(|e| format!("phpMyAdmin extraction task failed: {e}"))?;
    if let Err(error) = extraction {
        let _ = tokio::fs::remove_dir_all(&stage).await;
        return Err(error);
    }
    if !stage.join("index.php").is_file() {
        let _ = tokio::fs::remove_dir_all(&stage).await;
        return Err("phpMyAdmin archive did not contain index.php at its expected root".into());
    }
    let config = persistent_config_path();
    ensure_phpmyadmin_config(&config, &m)?;
    tokio::fs::copy(&config, stage.join("config.inc.php"))
        .await
        .map_err(|e| format!("could not install phpMyAdmin config: {e}"))?;
    tokio::fs::rename(&stage, &destination).await.map_err(|e| {
        let _ = std::fs::remove_dir_all(&stage);
        format!("could not publish phpMyAdmin installation: {e}")
    })?;
    if let (Ok(apache), Ok(php)) = (
        crate::package::manager::service_launch_spec("apache"),
        crate::package::manager::service_launch_spec("php"),
    ) {
        let _ = ensure_apache_integration(&apache, &m, php.default_port);
    }
    let message = match tokio::fs::remove_file(&archive_path).await {
        Ok(()) => format!("{} {} installed.", m.tool.display_name, m.tool.version),
        Err(error) => format!(
            "{} {} installed, but its ZIP archive could not be removed from {}: {error}",
            m.tool.display_name,
            m.tool.version,
            archive_path.display()
        ),
    };
    Ok(message)
}

pub async fn remove(processes: &ProcessManager) -> Result<String, String> {
    let destination = paths::app_root().join("tools/phpmyadmin");
    if destination.exists() {
        tokio::fs::remove_dir_all(&destination)
            .await
            .map_err(|e| format!("could not remove phpMyAdmin files: {e}"))?;
    }
    let legacy = legacy_install_dir();
    if legacy.exists() {
        tokio::fs::remove_dir_all(&legacy)
            .await
            .map_err(|e| format!("could not remove legacy phpMyAdmin files: {e}"))?;
    }
    let config_path = paths::app_root().join("config/apache/httpd.conf");
    if config_path.is_file() {
        let text = std::fs::read_to_string(&config_path)
            .map_err(|e| format!("could not read Apache config: {e}"))?;
        let marker = "# RUNTARA phpMyAdmin integration";
        if let Some(start) = text.find(marker) {
            let end_marker = "# END RUNTARA phpMyAdmin integration";
            let end = text[start..]
                .find(end_marker)
                .map(|relative| start + relative + end_marker.len())
                .unwrap_or(text.len());
            let mut updated = text;
            updated.replace_range(start..end, "");
            std::fs::write(&config_path, updated)
                .map_err(|e| format!("could not remove Apache phpMyAdmin route: {e}"))?;
        }
    }
    if processes.is_running("apache").await {
        Ok("phpMyAdmin was removed and database data was not changed. Restart Apache to unload its route.".into())
    } else {
        Ok("phpMyAdmin was removed. Database data was not changed.".into())
    }
}

/// Adds the Adminer Apache Alias for installs under `tools/adminer`, and still
/// recognizes older copies that lived under Apache's htdocs.
pub fn ensure_adminer_route(
    apache: &crate::package::manager::ServiceLaunchSpec,
    php_port: u16,
) -> Result<Option<PathBuf>, String> {
    let root = paths::app_root();
    let mut candidates = Vec::new();
    if let Ok(installed) = crate::package::manager::installed_tool_file("adminer", None) {
        candidates.push(installed);
    }
    candidates.extend([
        root.join("tools/adminer/index.php"),
        root.join("tools/adminer/adminer.php"),
        root.join("tools/adminer/6.3.4/index.php"),
        root.join("tools/adminer/6.3.4/adminer.php"),
        root.join("bin/apache/htdocs/adminer/index.php"),
        root.join("bin/apache/htdocs/adminer/adminer.php"),
    ]);
    let Some(entrypoint) = candidates.into_iter().find(|path| path.is_file()) else {
        return Ok(None);
    };
    let directory = entrypoint
        .parent()
        .ok_or("Adminer entrypoint has no parent directory")?;
    let directory = directory.to_string_lossy().replace('\\', "/");
    let alias = format!("Alias /adminer/ \"{directory}/\"");
    let marker = "# RUNTARA Adminer integration";
    let end_marker = "# END RUNTARA Adminer integration";
    let config = root.join("config/apache/httpd.conf");
    let mut text = std::fs::read_to_string(&config)
        .map_err(|error| format!("could not read Apache config {}: {error}", config.display()))?;
    let mut changed = false;

    for (module, file) in [
        ("proxy_module", "mod_proxy.so"),
        ("proxy_fcgi_module", "mod_proxy_fcgi.so"),
    ] {
        let active = format!("LoadModule {module} ");
        if text
            .lines()
            .any(|line| line.trim_start().starts_with(&active))
        {
            continue;
        }
        if !apache.install_dir.join("modules").join(file).is_file() {
            return Err(format!("Apache module {file} is required to serve Adminer"));
        }
        let mut uncommented = false;
        text = text
            .lines()
            .map(|line| {
                if line
                    .trim_start()
                    .trim_start_matches('#')
                    .trim_start()
                    .starts_with(&active)
                {
                    uncommented = true;
                    format!("LoadModule {module} modules/{file}")
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        if !uncommented {
            text.push_str(&format!("\nLoadModule {module} modules/{file}\n"));
        }
        changed = true;
    }

    let block = format!(
        r#"{marker}
RedirectMatch ^/adminer$ /adminer/
{alias}
<Directory "{directory}">
    DirectoryIndex index.php adminer.php index.html
    Options FollowSymLinks
    AllowOverride All
    Require local
    <FilesMatch "\.php$">
        SetHandler "proxy:fcgi://127.0.0.1:{php_port}//./"
    </FilesMatch>
</Directory>
{end_marker}"#
    );
    if let Some(start) = text.find(marker) {
        let end = text[start..]
            .find(end_marker)
            .map(|relative| start + relative + end_marker.len())
            .unwrap_or(text.len());
        if text[start..end] != block {
            text.replace_range(start..end, &block);
            changed = true;
        }
    } else {
        text.push_str(&format!("\n{block}\n"));
        changed = true;
    }
    if !text
        .lines()
        .any(|line| line.trim() == "ProxyFCGIBackendType GENERIC")
    {
        text.push_str("\nProxyFCGIBackendType GENERIC\n");
        changed = true;
    }
    if changed {
        std::fs::write(&config, text)
            .map_err(|error| format!("could not update Apache Adminer route: {error}"))?;
    }
    Ok(Some(config))
}

pub async fn open(client: &reqwest::Client, processes: &ProcessManager) -> Result<String, String> {
    let m = manifest()?;
    if status() != ToolStatus::Installed {
        return Err("phpMyAdmin is not installed. Choose Install phpMyAdmin first.".into());
    }
    migrate_legacy_install(&m, processes).await?;
    let persistent_config = persistent_config_path();
    ensure_phpmyadmin_config(&persistent_config, &m)?;
    let installed_config = live_install_dir(&m).join("config.inc.php");
    if !installed_config.is_file() {
        std::fs::copy(&persistent_config, &installed_config)
            .map_err(|e| format!("could not restore phpMyAdmin config: {e}"))?;
    }
    ensure_allow_no_password(&installed_config)?;
    let mut missing = Vec::new();
    for required in ["apache", "php"] {
        if crate::package::manager::service_launch_spec(required).is_err() {
            missing.push(format!("install {}", label(required)));
        } else if !processes.is_running(required).await {
            missing.push(format!("start {}", label(required)));
        }
    }
    let mut database_available = false;
    let mut database_installed = false;
    let mut active_database_ports = Vec::new();
    for database in ["mysql", "mariadb"] {
        if let Ok(spec) = crate::package::manager::service_launch_spec(database) {
            database_installed = true;
            if processes.is_running(database).await {
                database_available = true;
                active_database_ports.push(spec.default_port);
            }
        }
    }
    if !database_installed {
        missing.push("install MySQL or MariaDB".into());
    } else if !database_available {
        missing.push("start MySQL or MariaDB".into());
    }
    if !missing.is_empty() {
        return Err(format!("To open phpMyAdmin, {}.", missing.join(" and ")));
    }

    let apache = crate::package::manager::service_launch_spec("apache")?;
    let php = crate::package::manager::service_launch_spec("php")?;
    if php.default_port != m.web.php_port {
        return Err(format!(
            "phpMyAdmin expects PHP FastCGI port {}, but the PHP manifest uses {}",
            m.web.php_port, php.default_port
        ));
    }
    if !active_database_ports.contains(&m.web.database_port) {
        return Err(format!(
            "phpMyAdmin expects database port {}, but no running MySQL/MariaDB uses it",
            m.web.database_port
        ));
    }
    let config = ensure_apache_integration(&apache, &m, m.web.php_port)?;
    if let Some(started_at) = processes.started_at("apache").await
        && config
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|modified| modified > started_at)
    {
        return Err("Apache's phpMyAdmin route was updated. Restart Apache, then choose Open phpMyAdmin again.".into());
    }
    let url = format!("http://127.0.0.1:{}{}", apache.default_port, m.web.route);
    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("phpMyAdmin is not responding at {url}: {e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "phpMyAdmin endpoint returned HTTP {} at {url}; check logs/php.log, logs/php-error.log, and bin/apache/logs/error_log for details",
            response.status()
        ));
    }
    #[cfg(windows)]
    crate::platform::windows::open_url(&url)
        .map_err(|e| format!("could not open the default browser: {e}"))?;
    #[cfg(not(windows))]
    return Err("Opening local tools is supported on Windows only".into());
    Ok(format!("Opened phpMyAdmin at {url}."))
}

fn install_dir(m: &ToolManifest) -> PathBuf {
    paths::app_root().join(&m.install.destination)
}

fn legacy_install_dir() -> PathBuf {
    paths::app_root().join("bin/apache/htdocs/phpmyadmin")
}

fn live_install_dir(m: &ToolManifest) -> PathBuf {
    let preferred = install_dir(m);
    if preferred.join("index.php").is_file() {
        return preferred;
    }
    let legacy = legacy_install_dir();
    if legacy.join("index.php").is_file() {
        legacy
    } else {
        preferred
    }
}

/// Ensures `/phpmyadmin/` is aliased when phpMyAdmin is present under tools/
/// or a legacy htdocs copy still exists.
pub fn ensure_phpmyadmin_route(
    apache: &crate::package::manager::ServiceLaunchSpec,
    php_port: u16,
) -> Result<Option<PathBuf>, String> {
    if status() != ToolStatus::Installed {
        return Ok(None);
    }
    // Prefer the catalog manifest when available; otherwise still wire the
    // route from the on-disk install so Apache start works offline/stale-cache.
    let m = match manifest() {
        Ok(manifest) => manifest,
        Err(_) => ToolManifest {
            tool: ToolMetadata {
                name: "phpmyadmin".into(),
                display_name: "phpMyAdmin".into(),
                version: "unknown".into(),
                vendor: "phpMyAdmin".into(),
                platform: "windows-x86_64".into(),
            },
            download: DownloadMetadata {
                url: "https://example.invalid/phpmyadmin.zip".into(),
                filename: "phpmyadmin.zip".into(),
                format: "zip".into(),
                sha256: "0".repeat(64),
            },
            install: InstallMetadata {
                destination: "tools/phpmyadmin".into(),
                strip_components: 1,
            },
            web: WebMetadata {
                route: "/phpmyadmin/".into(),
                php_port,
                database_port: 3306,
            },
        },
    };
    Ok(Some(ensure_apache_integration(apache, &m, php_port)?))
}

async fn migrate_legacy_install(
    m: &ToolManifest,
    processes: &ProcessManager,
) -> Result<(), String> {
    let legacy = legacy_install_dir();
    let destination = install_dir(m);
    if !legacy.exists() {
        return Ok(());
    }
    if processes.is_running("apache").await {
        return Err("Stop Apache once so Runtara can move phpMyAdmin into tools/phpmyadmin, then choose Open phpMyAdmin again.".into());
    }
    if destination.exists() {
        return Err(format!(
            "Cannot move phpMyAdmin because both the old folder ({}) and tools folder ({}) exist; remove the duplicate manually after backing it up.",
            legacy.display(),
            destination.display()
        ));
    }
    let tools_root = destination
        .parent()
        .ok_or("phpMyAdmin destination has no parent directory")?;
    tokio::fs::create_dir_all(tools_root)
        .await
        .map_err(|error| format!("could not create tools directory: {error}"))?;
    let apache = crate::package::manager::service_launch_spec("apache")?;
    tokio::fs::rename(&legacy, &destination)
        .await
        .map_err(|error| format!("could not move phpMyAdmin into tools/: {error}"))?;
    ensure_apache_integration(&apache, m, m.web.php_port)?;
    Ok(())
}

fn persistent_config_path() -> PathBuf {
    paths::app_root().join("config/tools/phpmyadmin/config.inc.php")
}

fn ensure_phpmyadmin_config(path: &Path, m: &ToolManifest) -> Result<(), String> {
    if path.is_file() {
        return ensure_allow_no_password(path);
    }
    let parent = path
        .parent()
        .ok_or("phpMyAdmin config has no parent directory")?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("could not create phpMyAdmin config directory: {e}"))?;
    let secret = uuid::Uuid::new_v4().simple().to_string();
    let text = format!(
        "<?php\n$cfg['blowfish_secret'] = '{secret}';\n$i = 0;\n$i++;\n$cfg['Servers'][$i]['auth_type'] = 'cookie';\n$cfg['Servers'][$i]['host'] = '127.0.0.1';\n$cfg['Servers'][$i]['port'] = '{}';\n$cfg['Servers'][$i]['AllowNoPassword'] = true;\n",
        m.web.database_port
    );
    std::fs::write(path, text).map_err(|e| format!("could not write phpMyAdmin config: {e}"))
}

fn ensure_allow_no_password(path: &Path) -> Result<(), String> {
    let contents = std::fs::read_to_string(path).map_err(|error| {
        format!(
            "could not read phpMyAdmin config {}: {error}",
            path.display()
        )
    })?;
    let setting = r#"$cfg['Servers'][$i]['AllowNoPassword']"#;
    let mut found = false;
    let mut updated = Vec::new();
    for line in contents.lines() {
        if line.trim_start().starts_with(setting) {
            if !found {
                updated.push(format!("{setting} = true;"));
                found = true;
            }
        } else {
            updated.push(line.to_owned());
        }
    }
    if !found {
        updated.push(format!("{setting} = true;"));
    }
    let updated = updated.join("\n") + "\n";
    if updated != contents {
        std::fs::write(path, updated).map_err(|error| {
            format!(
                "could not update phpMyAdmin config {}: {error}",
                path.display()
            )
        })?;
    }
    Ok(())
}

fn ensure_apache_integration(
    apache: &crate::package::manager::ServiceLaunchSpec,
    m: &ToolManifest,
    php_port: u16,
) -> Result<PathBuf, String> {
    let config_dir = paths::app_root().join("config/apache");
    std::fs::create_dir_all(&config_dir)
        .map_err(|e| format!("could not create Apache config directory: {e}"))?;
    let config = config_dir.join("httpd.conf");
    if !config.exists() {
        let source = apache.install_dir.join("conf/httpd.conf");
        let text = std::fs::read_to_string(&source)
            .map_err(|e| format!("could not read Apache config {}: {e}", source.display()))?;
        let server_root = apache.install_dir.to_string_lossy().replace('\\', "/");
        let mut replaced = false;
        let text = text
            .lines()
            .map(|line| {
                if line.trim_start().starts_with("Define SRVROOT") {
                    replaced = true;
                    format!("Define SRVROOT \"{server_root}\"")
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        if !replaced {
            return Err(format!(
                "Apache config {} has no Define SRVROOT directive",
                source.display()
            ));
        }
        std::fs::write(&config, text)
            .map_err(|e| format!("could not create Apache config: {e}"))?;
    }
    let mut text = std::fs::read_to_string(&config)
        .map_err(|e| format!("could not read Apache config: {e}"))?;
    let mut changed = false;
    for (module, file) in [
        ("proxy_module", "mod_proxy.so"),
        ("proxy_fcgi_module", "mod_proxy_fcgi.so"),
    ] {
        let active = format!("LoadModule {module} ");
        if text
            .lines()
            .any(|line| line.trim_start().starts_with(&active))
        {
            continue;
        }
        if !apache.install_dir.join("modules").join(file).is_file() {
            return Err(format!(
                "Apache module {file} is required to serve phpMyAdmin"
            ));
        }
        let mut uncommented = false;
        text = text
            .lines()
            .map(|line| {
                if line
                    .trim_start()
                    .trim_start_matches('#')
                    .trim_start()
                    .starts_with(&active)
                {
                    uncommented = true;
                    format!("LoadModule {module} modules/{file}")
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        if !uncommented {
            text.push_str(&format!("\nLoadModule {module} modules/{file}\n"));
        }
        changed = true;
    }
    let marker = "# RUNTARA phpMyAdmin integration";
    let end_marker = "# END RUNTARA phpMyAdmin integration";
    let backend_type = "ProxyFCGIBackendType GENERIC";
    let root = live_install_dir(m).to_string_lossy().replace('\\', "/");
    let route = m.web.route.trim_end_matches('/');
    let alias = format!("Alias {}/ \"{root}/\"", route);
    let block = format!(
        r#"{marker}
RedirectMatch ^{route}$ {route}/
{alias}
<Directory "{root}">
    DirectoryIndex index.php index.html
    Options FollowSymLinks
    AllowOverride All
    Require local
    <FilesMatch "\.php$">
        SetHandler "proxy:fcgi://127.0.0.1:{php_port}//./"
    </FilesMatch>
</Directory>
{end_marker}"#
    );
    if let Some(start) = text.find(marker) {
        let end = text[start..]
            .find(end_marker)
            .map(|relative| start + relative + end_marker.len())
            .unwrap_or(text.len());
        if text[start..end] != block {
            text.replace_range(start..end, &block);
            changed = true;
        }
    } else {
        text.push_str(&format!("\n{block}\n"));
        changed = true;
    }
    if !text.lines().any(|line| line.trim() == backend_type) {
        text.push_str(&format!("\n{backend_type}\n"));
        changed = true;
    }
    if changed {
        std::fs::write(&config, text)
            .map_err(|e| format!("could not update Apache config: {e}"))?;
    }
    Ok(config)
}

fn label(name: &str) -> String {
    match name {
        "apache" => "Apache".into(),
        "php" => "PHP".into(),
        _ => name.to_owned(),
    }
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
                .map_err(|e| format!("could not hash phpMyAdmin archive: {e}"))?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
        }
        Ok(format!("{:x}", hasher.finalize()))
    })
    .await
    .map_err(|e| format!("phpMyAdmin checksum task failed: {e}"))?
}

#[cfg(test)]
#[path = "../../tests/unit/tools_manager.rs"]
mod tests;
