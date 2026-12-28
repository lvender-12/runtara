use gpui::{
    App, Context, Image, ImageFormat, IntoElement, Render, Window, div, img, prelude::*, px, rgb,
};
use std::{
    path::Path,
    sync::{Arc, LazyLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::project::model::ProjectStore;
use crate::tools::manager as tool_manager;
use crate::ui::components::service_card::{ServiceCard, service_card};
use crate::ui::workspace;
use crate::{core::state::AppState, package::manager};

static RUNTARA_ICON: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image {
        format: ImageFormat::Png,
        bytes: include_bytes!("../../resources/icons/icon.png").to_vec(),
        id: 0x0052_554e_5441_5241,
    })
});

struct ServiceState {
    name: &'static str,
    package_name: &'static str,
    version: String,
    installed: bool,
    downloaded: bool,
    checksum_verified: bool,
    downloading: bool,
    installing: bool,
    removing: bool,
    progress: Option<crate::package::downloader::DownloadProgress>,
    extraction_progress: Option<crate::package::downloader::ExtractionProgress>,
    running: bool,
    service_transitioning: bool,
    started_at: Option<Instant>,
    port: Option<u16>,
}

#[derive(Clone, Copy)]
enum ActivityLevel {
    Progress,
    Success,
    Error,
}

impl ActivityLevel {
    fn icon(self) -> &'static str {
        match self {
            Self::Progress => ">",
            Self::Success => "+",
            Self::Error => "!",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Progress => "Working",
            Self::Success => "Done",
            Self::Error => "Error",
        }
    }

    fn color(self) -> u32 {
        match self {
            Self::Progress => 0x7657d5,
            Self::Success => 0x477b64,
            Self::Error => 0xc24141,
        }
    }
}

struct ActivityEntry {
    time: String,
    level: ActivityLevel,
    message: String,
}

impl ActivityEntry {
    fn new(message: String) -> Self {
        let lower = message.to_ascii_lowercase();
        let level = if lower.starts_with("could not")
            || lower.contains("failed")
            || lower.contains("error")
            || lower.contains("not installed")
            || lower.contains("exited during")
            || lower.contains("stopped unexpectedly")
        {
            ActivityLevel::Error
        } else if lower.ends_with("...")
            || lower.starts_with("downloading ")
            || lower.starts_with("extracting ")
            || lower.starts_with("installing ")
            || lower.starts_with("removing ")
            || lower.starts_with("starting ")
            || lower.starts_with("stopping ")
            || lower.starts_with("testing ")
        {
            ActivityLevel::Progress
        } else {
            ActivityLevel::Success
        };
        Self {
            time: utc_clock_time(),
            level,
            message,
        }
    }

    fn copy_text(&self) -> String {
        format!(
            "{} UTC | {} | {}",
            self.time,
            self.level.label(),
            self.message
        )
    }
}

pub struct Dashboard {
    services: Vec<ServiceState>,
    open_menu: Option<usize>,
    remove_confirmation: Option<usize>,
    activities: Vec<ActivityEntry>,
    tools_menu_open: bool,
    catalog_menu: CatalogMenu,
    phpmyadmin_status: tool_manager::ToolStatus,
    tool_busy: bool,
    catalog: Option<crate::package::catalog::Catalog>,
    catalog_message: String,
    catalog_installing: Option<String>,
    catalog_removing: Option<String>,
    installed_versions: std::collections::BTreeSet<String>,
    projects: ProjectStore,
}

#[derive(Clone)]
enum CatalogMenu {
    Root,
    Workspace,
    Items { is_tool: bool },
    Versions { id: String, is_tool: bool },
}

fn make_service(
    name: &'static str,
    package_name: &'static str,
    version: &str,
    (downloaded, installed, checksum_verified): (bool, bool, bool),
) -> ServiceState {
    ServiceState {
        name,
        package_name,
        version: version.to_owned(),
        installed,
        downloaded,
        checksum_verified,
        downloading: false,
        installing: false,
        removing: false,
        progress: None,
        extraction_progress: None,
        running: false,
        service_transitioning: false,
        started_at: None,
        port: None,
    }
}

impl Dashboard {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let registry = manager::load_registry();
        let package_status = |name: &str| {
            registry
                .as_ref()
                .ok()
                .and_then(|registry| registry.packages.get(name))
                .map(|package| {
                    let installed = package
                        .installed_path
                        .as_ref()
                        .is_some_and(|path| Path::new(path).is_dir());
                    (
                        Path::new(&package.path).is_file() || installed,
                        installed,
                        package.checksum_verified,
                    )
                })
                .unwrap_or_default()
        };
        let activities = registry
            .as_ref()
            .err()
            .map(|error| {
                vec![ActivityEntry::new(format!(
                    "Could not load package status: {error}"
                ))]
            })
            .unwrap_or_default();

        let mut services: Vec<ServiceState> = vec![
            make_service(
                "Apache",
                "apache",
                "2.4.72-261209",
                package_status("apache"),
            ),
            make_service("MySQL", "mysql", "9.7.4.1", package_status("mysql")),
            make_service("MariaDB", "mariadb", "13.1.2", package_status("mariadb")),
            make_service("PHP", "php", "8.6.1", package_status("php")),
        ]
        .into_iter()
        .filter(|service| service.installed)
        .collect();
        if let Ok(registry) = &registry {
            for (key, package) in &registry.packages {
                let Some((id, _version)) = key.split_once('@') else {
                    continue;
                };
                let Some(_path) = package
                    .installed_path
                    .as_deref()
                    .filter(|path| Path::new(path).is_dir())
                else {
                    continue;
                };
                let name = match id {
                    "apache" => "Apache",
                    "mysql" => "MySQL",
                    "mariadb" => "MariaDB",
                    "redis" => "Redis",
                    "php" => "PHP",
                    "postgresql" => "PostgreSQL",
                    _ => continue,
                };
                if !services.iter().any(|service| service.package_name == id) {
                    services.push(make_service(
                        name,
                        match id {
                            "apache" => "apache",
                            "mysql" => "mysql",
                            "mariadb" => "mariadb",
                            "redis" => "redis",
                            "php" => "php",
                            "postgresql" => "postgresql",
                            _ => unreachable!(),
                        },
                        &package.version,
                        (false, true, package.checksum_verified),
                    ));
                }
            }
        }
        let mut installed_versions: std::collections::BTreeSet<String> = registry
            .as_ref()
            .ok()
            .into_iter()
            .flat_map(|r| r.packages.iter())
            .filter_map(|(id, p)| {
                p.installed_path
                    .as_ref()
                    .filter(|path| Path::new(path).exists())
                    .map(|_| {
                        if id.contains('@') {
                            id.clone()
                        } else {
                            format!("{id}@{}", p.version)
                        }
                    })
            })
            .collect();
        if tool_manager::status() == tool_manager::ToolStatus::Installed {
            installed_versions.insert("phpmyadmin@5.2.3".into());
        }

        let dashboard = Self {
            services,
            open_menu: None,
            remove_confirmation: None,
            activities,
            tools_menu_open: false,
            catalog_menu: CatalogMenu::Root,
            phpmyadmin_status: tool_manager::status(),
            tool_busy: false,
            catalog: None,
            catalog_message: "Loading cached catalog...".into(),
            catalog_installing: None,
            catalog_removing: None,
            installed_versions,
            projects: workspace::load_projects(),
        };

        let http = cx.global::<AppState>().http.clone();
        let tokio = cx.global::<AppState>().tokio.clone();
        cx.spawn(async move |this, cx| {
            let cached = tokio
                .spawn(crate::package::catalog::load_cached())
                .await
                .map_err(|e| format!("catalog cache task failed: {e}"))
                .and_then(|result| result);
            let _ = this.update(cx, |this, cx| {
                match cached {
                    Ok(catalog) => {
                        this.catalog = Some(catalog);
                        this.catalog_message = "Catalog loaded from cache.".into();
                    }
                    Err(error) => {
                        this.catalog_message = error;
                    }
                }
                cx.notify();
            });
            let refreshed = tokio
                .spawn(async move { crate::package::catalog::update(&http).await })
                .await
                .map_err(|e| format!("catalog update task failed: {e}"))
                .and_then(|result| result);
            let _ = this.update(cx, |this, cx| {
                match refreshed {
                    Ok(catalog) => {
                        this.catalog = Some(catalog);
                        this.catalog_message = format!(
                            "Catalog {} updated.",
                            this.catalog.as_ref().unwrap().index.catalog_version
                        );
                    }
                    Err(error) => {
                        if this.catalog.is_none() {
                            this.catalog_message = format!("Catalog unavailable: {error}");
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();

        let processes = cx.global::<AppState>().processes.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let mut observed = Vec::with_capacity(4);
                for name in ["apache", "mysql", "mariadb", "redis", "php", "postgresql"] {
                    observed.push((name, processes.is_running(name).await));
                }
                if this
                    .update(cx, |this, cx| {
                        let mut exited = Vec::new();
                        for (name, running) in observed {
                            if !running
                                && let Some(service) = this
                                    .services
                                    .iter_mut()
                                    .find(|service| service.package_name == name)
                                && service.running
                                && !service.service_transitioning
                            {
                                service.running = false;
                                service.started_at = None;
                                service.port = None;
                                exited.push(service.name);
                            }
                        }
                        for name in exited {
                            this.push_activity(format!("{name} stopped unexpectedly."));
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        dashboard
    }

    fn push_activity(&mut self, message: impl Into<String>) {
        const MAX_ACTIVITY_ITEMS: usize = 40;
        let message = message.into();
        if self
            .activities
            .last()
            .is_none_or(|last| last.message != message)
        {
            self.activities.push(ActivityEntry::new(message));
            if self.activities.len() > MAX_ACTIVITY_ITEMS {
                self.activities.remove(0);
            }
        }
    }

    fn update_catalog_activity(&mut self, display_name: &str, message: String) {
        let belongs_to_current = self.activities.last().is_some_and(|entry| {
            matches!(entry.level, ActivityLevel::Progress)
                && (entry
                    .message
                    .starts_with(&format!("Installing {display_name} "))
                    || entry
                        .message
                        .starts_with(&format!("Downloading {display_name}:"))
                    || entry
                        .message
                        .starts_with(&format!("Extracting {display_name}:")))
        });
        if belongs_to_current {
            if let Some(entry) = self.activities.last_mut() {
                entry.time = utc_clock_time();
                entry.message = message;
            }
        } else {
            self.push_activity(message);
        }
    }

    fn open_terminal(&mut self, cx: &mut Context<Self>) {
        self.push_activity("Opening PowerShell...");
        let root = crate::config::paths::app_root();
        let tokio = cx.global::<AppState>().tokio.clone();
        let task = tokio.spawn_blocking(move || crate::terminal::open_powershell(&root));
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.push_activity(match result {
                    Ok(Ok(terminal)) => format!("Opened PowerShell in {terminal}."),
                    Ok(Err(error)) => format!("Could not open terminal: {error}"),
                    Err(error) => format!("Terminal startup task failed: {error}"),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn reload_projects(&mut self) {
        self.projects = workspace::load_projects();
    }

    fn run_blocking_workspace(
        &mut self,
        cx: &mut Context<Self>,
        working: impl Into<String>,
        action: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) {
        self.tools_menu_open = false;
        self.catalog_menu = CatalogMenu::Root;
        self.push_activity(working);
        let tokio = cx.global::<AppState>().tokio.clone();
        let task = tokio.spawn_blocking(action);
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.reload_projects();
                this.push_activity(match result {
                    Ok(Ok(message)) => message,
                    Ok(Err(error)) => format!("Could not complete action: {error}"),
                    Err(error) => format!("Workspace task failed: {error}"),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn open_project_terminal(&mut self, cx: &mut Context<Self>) {
        self.run_blocking_workspace(cx, "Opening project terminal...", || {
            workspace::open_active_project_terminal()
        });
    }

    fn run_composer_install(&mut self, cx: &mut Context<Self>) {
        self.tools_menu_open = false;
        self.catalog_menu = CatalogMenu::Root;
        self.push_activity("Starting Composer install...");
        let tokio = cx.global::<AppState>().tokio.clone();
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        let task = tokio.spawn(async move { workspace::run_composer_install_events(tx).await });
        cx.spawn(async move |this, cx| {
            while let Some(event) = rx.recv().await {
                let message = match event {
                    crate::project::composer::ComposerEvent::Started { command } => {
                        format!("Composer: {command}")
                    }
                    crate::project::composer::ComposerEvent::Output(line) => {
                        format!("Composer> {line}")
                    }
                    crate::project::composer::ComposerEvent::Finished { exit_code } => {
                        format!("Composer finished with exit code {exit_code}.")
                    }
                    crate::project::composer::ComposerEvent::Cancelled => {
                        "Composer cancelled.".into()
                    }
                    crate::project::composer::ComposerEvent::Error(error) => {
                        format!("Composer error: {error}")
                    }
                };
                let _ = this.update(cx, |this, cx| {
                    this.push_activity(message);
                    cx.notify();
                });
            }
            match task.await {
                Ok(Ok(_)) => {}
                Ok(Err(error)) => {
                    let _ = this.update(cx, |this, cx| {
                        this.push_activity(format!("Could not start Composer: {error}"));
                        cx.notify();
                    });
                }
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.push_activity(format!("Composer task failed: {error}"));
                        cx.notify();
                    });
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn run_diagnostics(&mut self, cx: &mut Context<Self>) {
        self.tools_menu_open = false;
        self.catalog_menu = CatalogMenu::Root;
        self.push_activity("Running diagnostics...");
        let tokio = cx.global::<AppState>().tokio.clone();
        let task = tokio.spawn(async move {
            let report = crate::diagnostics::run_diagnostics().await;
            let text = crate::diagnostics::report_to_text(&report);
            let path = crate::config::paths::app_root()
                .join("logs")
                .join("diagnostics-latest.txt");
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            crate::diagnostics::write_report(&path, &report)?;
            Ok::<_, String>(format!(
                "Diagnostics finished ({} checks). Saved to {}. Copy from Activity or logs/diagnostics-latest.txt.\n{}",
                report.checks.len(),
                path.display(),
                text
            ))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.push_activity(match result {
                    Ok(Ok(message)) => message,
                    Ok(Err(error)) => format!("Diagnostics failed: {error}"),
                    Err(error) => format!("Diagnostics task failed: {error}"),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn import_local_runtime(&mut self, cx: &mut Context<Self>) {
        self.tools_menu_open = false;
        self.catalog_menu = CatalogMenu::Root;
        self.push_activity("Detecting local runtime...");
        let tokio = cx.global::<AppState>().tokio.clone();
        let task = tokio.spawn(async move { workspace::import_local_runtime().await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let message = match result {
                    Ok(Ok(message)) => {
                        if let Ok(registry) = manager::load_registry() {
                            let versions = registry
                                .packages
                                .iter()
                                .filter_map(|(id, p)| {
                                    p.installed_path
                                        .as_ref()
                                        .filter(|path| Path::new(path).exists())
                                        .map(|_| {
                                            if id.contains('@') {
                                                id.clone()
                                            } else {
                                                format!("{id}@{}", p.version)
                                            }
                                        })
                                })
                                .collect();
                            this.installed_versions = versions;
                        }
                        message
                    }
                    Ok(Err(error)) => format!("Could not import runtime: {error}"),
                    Err(error) => format!("Import task failed: {error}"),
                };
                this.push_activity(message);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn open_root(&mut self) {
        let root = crate::config::paths::app_root();
        #[cfg(windows)]
        let result =
            crate::platform::windows::open_folder(&root).map_err(|error| error.to_string());
        #[cfg(not(windows))]
        let result: Result<(), String> =
            Err("opening the Runtara root is supported on Windows only".into());
        self.push_activity(match result {
            Ok(()) => format!("Opened Runtara root: {}", root.display()),
            Err(error) => format!("Could not open Runtara root: {error}"),
        });
    }

    fn open_web(&mut self) {
        let url = "http://127.0.0.1/";
        #[cfg(windows)]
        let result = crate::platform::windows::open_url(url).map_err(|error| error.to_string());
        #[cfg(not(windows))]
        let result: Result<(), String> =
            Err("opening the local web page is supported on Windows only".into());
        self.push_activity(match result {
            Ok(()) => format!("Opened {url} in your browser."),
            Err(error) => format!("Could not open local web page: {error}"),
        });
    }

    fn open_data(&mut self) {
        let data = crate::config::paths::app_root().join("data");
        let result = std::fs::create_dir_all(&data)
            .map_err(|error| error.to_string())
            .and_then(|()| {
                #[cfg(windows)]
                {
                    crate::platform::windows::open_folder(&data).map_err(|error| error.to_string())
                }
                #[cfg(not(windows))]
                {
                    Err("opening the data folder is supported on Windows only".into())
                }
            });
        self.push_activity(match result {
            Ok(()) => format!("Opened database data folder: {}", data.display()),
            Err(error) => format!("Could not open database data folder: {error}"),
        });
    }

    #[allow(dead_code)]
    fn test_connections(&mut self, cx: &mut Context<Self>) {
        let database = self
            .services
            .iter()
            .find(|service| {
                service.running && matches!(service.package_name, "mysql" | "mariadb" | "redis")
            })
            .or_else(|| {
                self.services.iter().find(|service| {
                    service.installed
                        && matches!(service.package_name, "mysql" | "mariadb" | "redis")
                })
            })
            .map(|service| (service.package_name, service.name));
        self.push_activity("Testing local service connections...");

        let tokio = cx.global::<AppState>().tokio.clone();
        let task = tokio.spawn(async move {
            let web_port = crate::package::manager::service_launch_spec("apache")
                .map(|spec| spec.default_port);
            let database_service = database
                .ok_or_else(|| "no installed database service is available".to_owned())
                .and_then(|(package, name)| {
                    crate::package::manager::service_launch_spec(package)
                        .map(|spec| (name, spec.default_port))
                });
            let (web, database) = tokio::join!(
                async {
                    match web_port {
                        Ok(port) => probe_local_port(port).await.map(|()| port),
                        Err(error) => Err(error),
                    }
                },
                async {
                    match database_service {
                        Ok((name, port)) => probe_local_port(port)
                            .await
                            .map(|()| (name, port))
                            .map_err(|error| format!("port {port}: {error}")),
                        Err(error) => Err(error),
                    }
                }
            );
            (web, database)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok((web, database)) => {
                        this.push_activity(match web {
                            Ok(port) => format!("Apache check passed: 127.0.0.1:{port} accepts connections."),
                            Err(error) => format!("Could not reach Apache on 127.0.0.1: {error}"),
                        });
                        this.push_activity(match database {
                            Ok((service, port)) => format!("Database check passed: {service} on 127.0.0.1:{port} accepts connections."),
                            Err(error) => {
                                format!("Could not reach database: {error}")
                            }
                        });
                    }
                    Err(error) => this.push_activity(format!("Connection check failed: {error}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn toggle_service(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(service) = self.services.get_mut(index) else {
            return;
        };
        if !service.installed
            || service.downloading
            || service.removing
            || service.service_transitioning
        {
            return;
        }
        let name = service.package_name;
        let is_database = matches!(name, "mysql" | "mariadb");
        let display_name = service.name;
        let service_name = service.package_name;
        let starting = !service.running;
        service.service_transitioning = true;
        self.push_activity(format!(
            "{} {}...",
            if starting { "Starting" } else { "Stopping" },
            display_name
        ));

        let processes = cx.global::<AppState>().processes.clone();
        let tokio = cx.global::<AppState>().tokio.clone();
        let task = tokio.spawn(async move {
            if starting {
                let spec = crate::package::manager::service_launch_spec(name)?;
                let port = spec.default_port;
                processes.start(spec).await?;
                if !processes.is_running(name).await {
                    return Err(format!(
                        "{service_name} exited during startup; inspect its log under logs/"
                    ));
                }
                Ok(Some(port))
            } else {
                processes.stop(name).await?;
                Ok(None)
            }
        });
        cx.spawn(async move |this, cx| {
                let result = match task.await {
                Ok(result) => result,
                Err(error) => Err(format!("Service task failed: {error}")),
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(service) = this.services.get_mut(index) {
                    service.service_transitioning = false;
                    if result.is_ok() {
                        service.running = starting;
                        service.started_at = starting.then(Instant::now);
                        service.port = if starting { result.as_ref().ok().copied().flatten() } else { None };
                    }
                }
                this.push_activity(match result {
                    Ok(Some(port)) if starting && is_database => format!(
                        "{} started on localhost:{port}. Check the root account credentials before connecting.",
                        display_name
                    ),
                    Ok(Some(port)) => format!("{} started on localhost:{port}.", display_name),
                    Ok(None) => format!(
                        "{} {}.",
                        display_name,
                        "stopped"
                    ),
                    Err(error) => format!(
                        "Could not {} {}: {error}",
                        if starting { "start" } else { "stop" },
                        display_name
                    ),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn install_catalog_version(
        &mut self,
        id: String,
        display_name: String,
        version: crate::package::catalog::VersionManifest,
        is_tool: bool,
        cx: &mut Context<Self>,
    ) {
        let key = format!("{id}@{}", version.version);
        if self.catalog_installing.is_some() {
            self.push_activity("Another catalog installation is already running.");
            cx.notify();
            return;
        }
        self.catalog_installing = Some(key.clone());
        self.push_activity(format!("Installing {display_name} {}...", version.version));
        let state = cx.global::<AppState>();
        let tokio = state.tokio.clone();
        let client = state.http.clone();
        let (progress_tx, mut progress_rx) = tokio::sync::mpsc::channel(8);
        let task = tokio.spawn(manager::install_catalog_version(
            client,
            id.clone(),
            version.clone(),
            progress_tx,
        ));
        cx.spawn(async move |this, cx| {
            while let Some(progress) = progress_rx.recv().await {
                let message = match progress {
                    crate::package::downloader::PackageProgress::Downloading(p) => {
                        match p.total_bytes {
                            Some(total) if total > 0 => format!(
                                "Downloading {display_name}: {}% ({} / {})",
                                (p.received_bytes.saturating_mul(100) / total).min(100),
                                format_tool_bytes(p.received_bytes),
                                format_tool_bytes(total)
                            ),
                            _ => format!(
                                "Downloading {display_name}: {}",
                                format_tool_bytes(p.received_bytes)
                            ),
                        }
                    }
                    crate::package::downloader::PackageProgress::Extracting(p)
                        if p.total_entries > 0 =>
                    {
                        format!(
                            "Extracting {display_name}: {}/{} files ({}%)",
                            p.processed_entries,
                            p.total_entries,
                            (p.processed_entries.saturating_mul(100) / p.total_entries).min(100)
                        )
                    }
                    crate::package::downloader::PackageProgress::Extracting(p) => {
                        format!("Extracting {display_name}: {} files", p.processed_entries)
                    }
                };
                let _ = this.update(cx, |this, cx| {
                    this.catalog_message = message.clone();
                    this.update_catalog_activity(&display_name, message);
                    cx.notify();
                });
            }
            let result = task
                .await
                .map_err(|e| format!("Installer task failed: {e}"))
                .and_then(|result| result);
            let _ = this.update(cx, move |this, cx| {
                this.catalog_installing = None;
                match result {
                    Ok(package) => {
                        this.installed_versions.insert(key.clone());
                        if id == "phpmyadmin" {
                            this.phpmyadmin_status = tool_manager::status();
                        }
                        this.push_activity(format!(
                            "Installed {display_name} {} at {}.",
                            package.version,
                            package.installed_path.as_deref().unwrap_or("unknown path")
                        ));
                        if !is_tool {
                            let service_name = match id.as_str() {
                                "apache" => Some("Apache"),
                                "mysql" => Some("MySQL"),
                                "mariadb" => Some("MariaDB"),
                                "redis" => Some("Redis"),
                                "php" => Some("PHP"),
                                _ => None,
                            };
                            if let Some(name) = service_name
                                && !this.services.iter().any(|s| s.package_name == id)
                            {
                                let package_name = match id.as_str() {
                                    "apache" => "apache",
                                    "mysql" => "mysql",
                                    "mariadb" => "mariadb",
                                    "redis" => "redis",
                                    "php" => "php",
                                    _ => unreachable!(),
                                };
                                this.services.push(make_service(
                                    name,
                                    package_name,
                                    &package.version,
                                    (true, true, package.checksum_verified),
                                ));
                            }
                        }
                        this.catalog_message =
                            format!("Installed {} {}.", display_name, package.version);
                    }
                    Err(error) => {
                        this.push_activity(format!(
                            "Could not install {display_name} {}: {error}",
                            version.version
                        ));
                        this.catalog_message = format!("Installation failed: {error}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn remove_catalog_tool_version(
        &mut self,
        id: String,
        display_name: String,
        version: String,
        cx: &mut Context<Self>,
    ) {
        let key = format!("{id}@{version}");
        if self.catalog_installing.is_some() || self.catalog_removing.is_some() {
            self.push_activity("Another catalog operation is already running.");
            cx.notify();
            return;
        }
        self.catalog_removing = Some(key.clone());
        self.push_activity(format!("Removing {display_name} {version}..."));
        let tokio = cx.global::<AppState>().tokio.clone();
        let processes = cx.global::<AppState>().processes.clone();
        let task_id = id.clone();
        let task_version = version.clone();
        let is_phpmyadmin = id == "phpmyadmin";
        if is_phpmyadmin {
            self.tool_busy = true;
        }
        let task = tokio.spawn(async move {
            if task_id == "phpmyadmin" {
                tool_manager::remove(&processes).await.map(|_| ())
            } else {
                manager::remove_catalog_tool_version(&task_id, &task_version).await
            }
        });
        cx.spawn(async move |this, cx| {
            let result = match task.await {
                Ok(result) => result,
                Err(error) => Err(format!("Tool removal task failed: {error}")),
            };
            let _ = this.update(cx, |this, cx| {
                this.catalog_removing = None;
                if is_phpmyadmin {
                    this.tool_busy = false;
                }
                if result.is_ok() {
                    this.installed_versions.remove(&key);
                }
                if is_phpmyadmin {
                    this.phpmyadmin_status = tool_manager::status();
                }
                this.push_activity(match result {
                    Ok(()) => format!("Removed {display_name} {version}."),
                    Err(error) => format!("Could not remove {display_name} {version}: {error}"),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn open_phpmyadmin(&mut self, cx: &mut Context<Self>) {
        if self.tool_busy {
            return;
        }
        self.tools_menu_open = false;
        if self.phpmyadmin_status != tool_manager::ToolStatus::Installed {
            self.push_activity(
                "phpMyAdmin is not installed. Choose Install phpMyAdmin from Tools.",
            );
            cx.notify();
            return;
        }
        self.tool_busy = true;
        self.push_activity("Checking phpMyAdmin prerequisites...");
        let tokio = cx.global::<AppState>().tokio.clone();
        let client = cx.global::<AppState>().http.clone();
        let processes = cx.global::<AppState>().processes.clone();
        let task = tokio.spawn(async move { tool_manager::open(&client, &processes).await });
        cx.spawn(async move |this, cx| {
            let result = match task.await {
                Ok(result) => result,
                Err(error) => Err(format!("phpMyAdmin open task failed: {error}")),
            };
            let _ = this.update(cx, |this, cx| {
                this.tool_busy = false;
                this.push_activity(result.unwrap_or_else(|error| error));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn remove_phpmyadmin(&mut self, cx: &mut Context<Self>) {
        if self.tool_busy {
            return;
        }
        self.tool_busy = true;
        self.tools_menu_open = false;
        let tokio = cx.global::<AppState>().tokio.clone();
        let processes = cx.global::<AppState>().processes.clone();
        let task = tokio.spawn(async move { tool_manager::remove(&processes).await });
        cx.spawn(async move |this, cx| {
            let result = match task.await {
                Ok(result) => result,
                Err(error) => Err(format!("phpMyAdmin remove task failed: {error}")),
            };
            let _ = this.update(cx, |this, cx| {
                this.tool_busy = false;
                this.phpmyadmin_status = tool_manager::status();
                if result.is_ok() {
                    this.installed_versions.remove("phpmyadmin@5.2.3");
                }
                this.push_activity(
                    result.unwrap_or_else(|error| format!("Could not remove phpMyAdmin: {error}")),
                );
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn open_package_folder(&mut self, index: usize) {
        let Some(service) = self.services.get(index) else {
            return;
        };
        let service_name = service.name;
        let package_name = service.package_name;
        let installed = service.installed;
        self.open_menu = None;

        if !installed {
            self.push_activity(format!("{service_name} is not installed yet."));
            return;
        }

        let path = crate::config::paths::app_root()
            .join("bin")
            .join(package_name);
        let result: Result<(), String> = {
            #[cfg(windows)]
            {
                crate::platform::windows::open_folder(&path).map_err(|error| error.to_string())
            }
            #[cfg(not(windows))]
            {
                Err("opening runtime folders is currently supported on Windows only".to_owned())
            }
        };

        self.push_activity(match result {
            Ok(()) => format!("Opened {} in File Explorer.", path.display()),
            Err(error) => format!("Could not open {}: {error}", path.display()),
        });
    }

    fn start_download(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(service) = self.services.get_mut(index) else {
            return;
        };
        if service.downloading {
            return;
        }

        service.downloading = true;
        service.installing = false;
        service.removing = false;
        service.progress = None;
        service.extraction_progress = None;
        let service_name = service.name;
        let package_name = service.package_name.to_owned();
        self.open_menu = None;
        self.push_activity(format!("Downloading {service_name}…"));

        let app_state = cx.global::<AppState>();
        let tokio = app_state.tokio.clone();
        let client = app_state.http.clone();
        let (progress_tx, mut progress_rx) = tokio::sync::mpsc::channel(1);
        let task = tokio.spawn(manager::download_package(client, package_name, progress_tx));

        cx.spawn(async move |this, cx| {
            while let Some(progress) = progress_rx.recv().await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(service) = this.services.get_mut(index) {
                        match progress {
                            crate::package::downloader::PackageProgress::Downloading(progress) => {
                                service.installing = false;
                                service.progress = Some(progress);
                                service.extraction_progress = None;
                            }
                            crate::package::downloader::PackageProgress::Extracting(progress) => {
                                service.installing = true;
                                service.progress = None;
                                service.extraction_progress = Some(progress);
                            }
                        }
                    }
                    cx.notify();
                });
            }

            let result = match task.await {
                Ok(result) => result,
                Err(error) => Err(format!("Download task failed: {error}")),
            };

            let _ = this.update(cx, |this, cx| {
                if let Some(service) = this.services.get_mut(index) {
                    service.downloading = false;
                    service.installing = false;
                    service.removing = false;
                    service.progress = None;
                    service.extraction_progress = None;
                    if let Ok(package) = &result {
                        service.downloaded = true;
                        service.checksum_verified = package.checksum_verified;
                        service.installed = package
                            .installed_path
                            .as_ref()
                            .is_some_and(|path| Path::new(path).is_dir());
                    }
                }

                this.push_activity(match result {
                    Ok(package) if package.installed_path.is_some() => {
                        let verification = if package.checksum_verified {
                            "SHA-256 verified."
                        } else {
                            "SHA-256 unavailable; package is unverified."
                        };
                        let installed = format!(
                            "{} {} installed to {}. Services are not started automatically.",
                            service_name,
                            package.version,
                            package.installed_path.as_deref().unwrap_or_default()
                        );
                        match package.cleanup_error {
                            Some(error) => format!("{installed} {verification} {error}"),
                            None => format!("{installed} {verification}"),
                        }
                    }
                    Ok(package) if package.install_error.is_some() => format!(
                        "{} downloaded, but extraction failed: {}. {} Use Extract / Install to retry.",
                        service_name,
                        package.install_error.as_deref().unwrap_or_default(),
                        if package.checksum_verified { "SHA-256 verified." } else { "SHA-256 unavailable; package is unverified." }
                    ),
                    Ok(package) => format!(
                        "{} {} downloaded to {}. {}",
                        service_name,
                        package.version,
                        package.path,
                        if package.checksum_verified {
                            "SHA-256 verified."
                        } else {
                            "SHA-256 unavailable; package is unverified."
                        }
                    ),
                    Err(error) => format!("Could not download {service_name}: {error}"),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn start_package_action(&mut self, index: usize, cx: &mut Context<Self>) {
        if self
            .services
            .get(index)
            .is_some_and(|service| service.downloading || service.removing)
        {
            return;
        }
        if self
            .services
            .get(index)
            .is_some_and(|service| service.downloaded)
        {
            self.start_install(index, cx);
        } else {
            self.start_download(index, cx);
        }
    }

    fn start_install(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(service) = self.services.get_mut(index) else {
            return;
        };
        if service.downloading {
            return;
        }

        service.downloading = true;
        service.installing = true;
        service.removing = false;
        service.progress = None;
        service.extraction_progress = None;
        let service_name = service.name;
        let package_name = service.package_name;
        self.open_menu = None;
        self.push_activity(format!("Installing {service_name}..."));

        let tokio = cx.global::<AppState>().tokio.clone();
        let (progress_tx, mut progress_rx) = tokio::sync::mpsc::channel(1);
        let task = tokio.spawn(manager::install_package(package_name, progress_tx));
        cx.spawn(async move |this, cx| {
            while let Some(progress) = progress_rx.recv().await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(service) = this.services.get_mut(index) {
                        match progress {
                            crate::package::downloader::PackageProgress::Downloading(progress) => {
                                service.installing = false;
                                service.progress = Some(progress);
                                service.extraction_progress = None;
                            }
                            crate::package::downloader::PackageProgress::Extracting(progress) => {
                                service.installing = true;
                                service.progress = None;
                                service.extraction_progress = Some(progress);
                            }
                        }
                    }
                    cx.notify();
                });
            }
            let result = match task.await {
                Ok(result) => result,
                Err(error) => Err(format!("Install task failed: {error}")),
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(service) = this.services.get_mut(index) {
                    service.downloading = false;
                    service.installing = false;
                    service.removing = false;
                    service.extraction_progress = None;
                    if let Ok(package) = &result {
                        service.downloaded = true;
                        service.checksum_verified = package.checksum_verified;
                        service.installed = package
                            .installed_path
                            .as_ref()
                            .is_some_and(|path| Path::new(path).is_dir());
                    }
                }
                this.push_activity(match result {
                    Ok(package) => {
                        let installed = format!(
                            "{} {} installed to {}. {}",
                            service_name,
                            package.version,
                            package.installed_path.as_deref().unwrap_or_default(),
                            if package.checksum_verified {
                                "SHA-256 verified."
                            } else {
                                "SHA-256 unavailable; package is unverified."
                            }
                        );
                        match package.cleanup_error {
                            Some(error) => format!("{installed} {error}"),
                            None => installed,
                        }
                    }
                    Err(error) => format!("Could not install {service_name}: {error}"),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn remove_service(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(service) = self.services.get_mut(index) else {
            return;
        };
        if service.running || service.removing || service.service_transitioning {
            return;
        }

        let service_name = service.name;
        let package_name = service.package_name;
        service.downloading = true;
        service.removing = true;
        service.extraction_progress = None;
        self.remove_confirmation = None;
        self.push_activity(format!("Removing {service_name}..."));

        let tokio = cx.global::<AppState>().tokio.clone();
        let task = tokio.spawn(manager::remove_package(package_name));
        cx.spawn(async move |this, cx| {
            let result = match task.await {
                Ok(result) => result,
                Err(error) => Err(format!("Remove task failed: {error}")),
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(service) = this
                    .services
                    .iter_mut()
                    .find(|service| service.package_name == package_name)
                {
                    service.downloading = false;
                    service.removing = false;
                    if result.is_ok() {
                        service.installed = false;
                        service.downloaded = false;
                        service.checksum_verified = false;
                        service.running = false;
                    }
                }

                if result.is_ok() {
                    if let Some(index) = this
                        .services
                        .iter()
                        .position(|service| service.package_name == package_name)
                    {
                        this.services.remove(index);
                    }
                    this.installed_versions.retain(|key| {
                        key.as_str() != package_name
                            && !key.starts_with(&format!("{package_name}@"))
                    });
                }

                this.push_activity(match result {
                    Ok(()) => format!(
                        "Removed {service_name} runtime files and any downloaded package archive."
                    ),
                    Err(error) => format!("Could not remove {service_name}: {error}"),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for Dashboard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows = div().flex().flex_col().gap_2();

        for index in 0..self.services.len() {
            let service = &self.services[index];
            let card = ServiceCard {
                index,
                name: service.name,
                version: service.downloaded.then_some(service.version.clone()),
                installed: service.installed,
                downloaded: service.downloaded,
                checksum_verified: service.checksum_verified,
                downloading: service.downloading,
                installing: service.installing,
                removing: service.removing,
                progress: service.progress,
                extraction_progress: service.extraction_progress,
                running: service.running,
                running_for: service.started_at.map(|started| started.elapsed()),
                port: service.port,
                service_transitioning: service.service_transitioning,
                menu_open: self.open_menu == Some(index),
            };

            rows = rows.child(service_card(
                card,
                cx.listener(move |this, _, _, cx| {
                    this.toggle_service(index, cx);
                }),
                cx.listener(move |this, _, _, cx| {
                    this.open_menu = (this.open_menu != Some(index)).then_some(index);
                    cx.notify();
                }),
                cx.listener(move |this, _, _, cx| this.start_package_action(index, cx)),
                cx.listener(move |this, _, _, cx| {
                    this.open_package_folder(index);
                    cx.notify();
                }),
                cx.listener(move |this, _, _, cx| {
                    if this
                        .services
                        .get(index)
                        .is_some_and(|service| !service.running && !service.removing)
                    {
                        this.open_menu = None;
                        this.remove_confirmation = Some(index);
                        cx.notify();
                    }
                }),
                cx.listener(move |this, _, _, cx| {
                    if this.open_menu == Some(index) {
                        this.open_menu = None;
                        cx.notify();
                    }
                }),
            ));
        }

        let next_tools_menu_state = !self.tools_menu_open;
        let services_content = if self.services.is_empty() {
            div().rounded_lg().bg(rgb(0xf3f2f5)).p_3().text_sm().text_color(rgb(0x77747f)).child("No services installed yet. Open Packages from the menu to browse available runtimes.")
        } else {
            rows
        };
        let mut page = div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x25252a))
            .p(px(16.0))
            .child(header(
                self.tools_menu_open,
                cx.listener(move |this, _, _, cx| {
                    this.tools_menu_open = next_tools_menu_state;
                    if next_tools_menu_state {
                        this.catalog_menu = CatalogMenu::Root;
                    }
                    cx.notify();
                }),
            ))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.0))
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .child("Services"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(0x6c6a73))
                                            .child(format!("{} installed", self.services.len())),
                                    ),
                            )
                            .child(
                                div()
                                    .rounded_lg()
                                    .bg(rgb(0xf3f2f5))
                                    .px_2()
                                    .py_2()
                                    .text_xs()
                                    .text_color(rgb(0x4a4850))
                                    .child(format!(
                                        "Project: {}",
                                        workspace::project_summary(&self.projects)
                                    )),
                            )
                            .child(
                                div()
                                    .id("service-list")
                                    .flex_1()
                                    .min_h(px(0.0))
                                    .overflow_y_scroll()
                                    .child(services_content),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .text_xs()
                                    .text_color(rgb(0x77747f))
                                    .child(div().size_1p5().rounded_full().bg(rgb(0xa78bfa)))
                                    .child("Services run as child processes managed by Runtara."),
                            ),
                    )
                    .child(activity_panel(
                        &self.activities,
                        cx.listener(|this, _, _, cx| {
                            this.activities.clear();
                            cx.notify();
                        }),
                    )),
            );

        page = page.child(footer(
            cx.listener(|this, _, _, cx| {
                if crate::project::store::active_project(&this.projects).is_some() {
                    this.open_project_terminal(cx);
                } else {
                    this.open_terminal(cx);
                }
            }),
            cx.listener(|this, _, _, cx| {
                this.open_root();
                cx.notify();
            }),
            cx.listener(|this, _, _, cx| {
                if crate::project::store::active_project(&this.projects).is_some() {
                    this.run_blocking_workspace(cx, "Opening project URL...", || {
                        workspace::open_active_project_url()
                    });
                } else {
                    this.open_web();
                    cx.notify();
                }
            }),
            cx.listener(|this, _, _, cx| {
                this.open_data();
                cx.notify();
            }),
            cx.listener(|this, _, _, cx| this.run_diagnostics(cx)),
        ));

        if self.tools_menu_open {
            let mut menu = div()
                .id("catalog-menu")
                .w_full()
                .max_h(px(488.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_1()
                .text_color(rgb(0x25252a));
            match self.catalog_menu.clone() {
                CatalogMenu::Root => {
                    menu = menu
                        .child(
                            div()
                                .px_2()
                                .py_1()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(0x77747f))
                                .child("Catalogs"),
                        )
                        .child(tool_menu_action(
                            "open-packages-menu",
                            "▦",
                            "Packages",
                            cx.listener(|this, _, _, cx| {
                                this.catalog_menu = CatalogMenu::Items { is_tool: false };
                                cx.notify();
                            }),
                        ))
                        .child(tool_menu_action(
                            "open-tools-menu",
                            "◇",
                            "Tools",
                            cx.listener(|this, _, _, cx| {
                                this.catalog_menu = CatalogMenu::Items { is_tool: true };
                                cx.notify();
                            }),
                        ))
                        .child(tool_menu_action(
                            "open-workspace-menu",
                            "▣",
                            "Workspace",
                            cx.listener(|this, _, _, cx| {
                                this.catalog_menu = CatalogMenu::Workspace;
                                cx.notify();
                            }),
                        ))
                        .child(tool_menu_action(
                            "update-manifest",
                            "↻",
                            "Update Manifest",
                            cx.listener(|this, _, _, cx| {
                                let http = cx.global::<AppState>().http.clone();
                                let tokio = cx.global::<AppState>().tokio.clone();
                                this.catalog_message = "Updating manifest catalog...".into();
                                cx.notify();
                                cx.spawn(async move |this, cx| {
                                    let result = tokio
                                        .spawn(async move {
                                            crate::package::catalog::update(&http).await
                                        })
                                        .await
                                        .map_err(|e| format!("catalog update task failed: {e}"))
                                        .and_then(|r| r);
                                    let _ = this.update(cx, |this, cx| {
                                        match result {
                                            Ok(catalog) => {
                                                this.catalog_message = format!(
                                                    "Catalog {} updated.",
                                                    catalog.index.catalog_version
                                                );
                                                this.catalog = Some(catalog)
                                            }
                                            Err(error) => {
                                                this.catalog_message =
                                                    format!("Manifest update failed: {error}")
                                            }
                                        };
                                        cx.notify();
                                    });
                                })
                                .detach();
                            }),
                        ))
                        .child(tool_menu_action(
                            "run-diagnostics",
                            "✓",
                            "Diagnostics",
                            cx.listener(|this, _, _, cx| this.run_diagnostics(cx)),
                        ));
                    if self.phpmyadmin_status == tool_manager::ToolStatus::Installed
                        && !self.tool_busy
                    {
                        menu = menu
                            .child(tool_menu_action(
                                "open-phpmyadmin",
                                "↗",
                                "Open phpMyAdmin",
                                cx.listener(|this, _, _, cx| this.open_phpmyadmin(cx)),
                            ))
                            .child(tool_menu_action(
                                "remove-phpmyadmin",
                                "×",
                                "Remove phpMyAdmin",
                                cx.listener(|this, _, _, cx| this.remove_phpmyadmin(cx)),
                            ));
                    }
                }
                CatalogMenu::Workspace => {
                    menu = menu
                        .child(tool_menu_action(
                            "workspace-back-root",
                            "←",
                            "Back",
                            cx.listener(|this, _, _, cx| {
                                this.catalog_menu = CatalogMenu::Root;
                                cx.notify();
                            }),
                        ))
                        .child(
                            div()
                                .px_2()
                                .py_1()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(0x77747f))
                                .child("Workspace"),
                        )
                        .child(tool_menu_action(
                            "ws-add-project",
                            "+",
                            "Add Project",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(cx, "Adding project...", || {
                                    let mut projects = workspace::load_projects();
                                    workspace::add_project_interactive(&mut projects)
                                })
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-select-project",
                            "•",
                            "Select Project",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(cx, "Selecting project...", || {
                                    let mut projects = workspace::load_projects();
                                    workspace::select_active_project(&mut projects)
                                })
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-remove-project",
                            "×",
                            "Remove Project",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(cx, "Removing project...", || {
                                    let mut projects = workspace::load_projects();
                                    workspace::remove_active_project(&mut projects)
                                })
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-project-terminal",
                            "›",
                            "Project Terminal",
                            cx.listener(|this, _, _, cx| this.open_project_terminal(cx)),
                        ))
                        .child(tool_menu_action(
                            "ws-set-php",
                            "P",
                            "Set Project PHP",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(cx, "Setting project PHP...", || {
                                    let mut projects = workspace::load_projects();
                                    workspace::set_project_runtime(&mut projects, "php")
                                })
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-set-node",
                            "N",
                            "Set Project Node",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(cx, "Setting project Node...", || {
                                    let mut projects = workspace::load_projects();
                                    workspace::set_project_runtime(&mut projects, "node")
                                })
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-set-db",
                            "D",
                            "Set Project DB",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(
                                    cx,
                                    "Setting project database...",
                                    || {
                                        let mut projects = workspace::load_projects();
                                        let package = if manager::installed_versions("postgresql")
                                            .ok()
                                            .is_some_and(|v| !v.is_empty())
                                        {
                                            "postgresql"
                                        } else if manager::installed_versions("mariadb")
                                            .ok()
                                            .is_some_and(|v| !v.is_empty())
                                        {
                                            "mariadb"
                                        } else {
                                            "mysql"
                                        };
                                        workspace::set_project_runtime(&mut projects, package)
                                    },
                                )
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-web-config",
                            "W",
                            "Web Settings",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(cx, "Updating web settings...", || {
                                    workspace::configure_project_web()
                                })
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-open-url",
                            "↗",
                            "Open Project URL",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(cx, "Opening project URL...", || {
                                    workspace::open_active_project_url()
                                })
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-php-ini",
                            "I",
                            "Apply PHP Config",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(
                                    cx,
                                    "Applying project PHP config...",
                                    workspace::apply_project_php_config,
                                )
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-composer",
                            "C",
                            "Composer Install",
                            cx.listener(|this, _, _, cx| this.run_composer_install(cx)),
                        ))
                        .child(tool_menu_action(
                            "ws-snapshot",
                            "S",
                            "Create Snapshot",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(cx, "Creating snapshot...", || {
                                    workspace::create_config_snapshot()
                                })
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-restore-snapshot",
                            "R",
                            "Restore Snapshot",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(cx, "Restoring snapshot...", || {
                                    workspace::restore_latest_snapshot()
                                })
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-export",
                            "E",
                            "Export Setup",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(
                                    cx,
                                    "Exporting project setup...",
                                    || workspace::export_active_setup(false),
                                )
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-import-setup",
                            "↓",
                            "Import Setup",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(
                                    cx,
                                    "Importing project setup...",
                                    workspace::import_setup_into_active,
                                )
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-import-runtime",
                            "⇪",
                            "Import Runtime",
                            cx.listener(|this, _, _, cx| this.import_local_runtime(cx)),
                        ))
                        .child(tool_menu_action(
                            "ws-hosts-apply",
                            "H",
                            "Apply Local Host",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(cx, "Applying local host...", || {
                                    workspace::apply_local_host()
                                })
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-hosts-remove",
                            "−",
                            "Remove Local Host",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(cx, "Removing local host...", || {
                                    workspace::remove_local_host()
                                })
                            }),
                        ))
                        .child(tool_menu_action(
                            "ws-active-php",
                            "*",
                            "Active PHP Version",
                            cx.listener(|this, _, _, cx| {
                                this.run_blocking_workspace(cx, "Setting active PHP...", || {
                                    workspace::set_global_active_runtime("php")
                                })
                            }),
                        ));
                }
                CatalogMenu::Items { is_tool } => {
                    menu = menu
                        .child(tool_menu_action(
                            "catalog-back-root",
                            "←",
                            "Back",
                            cx.listener(|this, _, _, cx| {
                                this.catalog_menu = CatalogMenu::Root;
                                cx.notify();
                            }),
                        ))
                        .child(
                            div()
                                .px_2()
                                .py_1()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(if is_tool { "Tools" } else { "Packages" }),
                        );
                    if let Some(catalog) = &self.catalog {
                        let entries = if is_tool {
                            &catalog.index.tools
                        } else {
                            &catalog.index.packages
                        };
                        if entries.is_empty() {
                            menu = menu.child(
                                div()
                                    .px_2()
                                    .py_2()
                                    .text_xs()
                                    .text_color(rgb(0x77747f))
                                    .child("Catalog is empty. Try Update Manifest."),
                            );
                        }
                        for entry in entries {
                            let id = entry.id.clone();
                            let name = catalog
                                .items
                                .get(&id)
                                .map(|item| item.name.clone())
                                .unwrap_or_else(|| id.clone());
                            menu = menu.child(
                                div()
                                    .id(format!("catalog-item-{id}"))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .rounded_md()
                                    .px_2()
                                    .py_2()
                                    .cursor_pointer()
                                    .text_sm()
                                    .hover(|style| style.bg(rgb(0xf1eff4)))
                                    .child(div().w(px(20.0)).text_color(rgb(0x77747f)).child("›"))
                                    .child(div().flex_1().child(name))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.catalog_menu = CatalogMenu::Versions {
                                            id: id.clone(),
                                            is_tool,
                                        };
                                        cx.notify();
                                    })),
                            );
                        }
                    } else {
                        menu = menu.child(
                            div()
                                .px_2()
                                .py_2()
                                .text_xs()
                                .text_color(rgb(0x77747f))
                                .child(self.catalog_message.clone()),
                        );
                    }
                }
                CatalogMenu::Versions { id, is_tool } => {
                    menu = menu.child(tool_menu_action(
                        "catalog-back-items",
                        "←",
                        "Back",
                        cx.listener(move |this, _, _, cx| {
                            this.catalog_menu = CatalogMenu::Items { is_tool };
                            cx.notify();
                        }),
                    ));
                    if let Some(item) = self
                        .catalog
                        .as_ref()
                        .and_then(|catalog| catalog.items.get(&id))
                    {
                        menu = menu
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(item.name.clone()),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .pb_1()
                                    .text_xs()
                                    .text_color(rgb(0x77747f))
                                    .child(item.description.clone()),
                            );
                        for version_ref in &item.versions {
                            let Some(spec) = self
                                .catalog
                                .as_ref()
                                .and_then(|catalog| {
                                    catalog
                                        .versions
                                        .get(&format!("{id}/{}", version_ref.version))
                                })
                                .cloned()
                            else {
                                continue;
                            };
                            let version = version_ref.version.clone();
                            let name = item.name.clone();
                            let install_id = id.clone();
                            let install_key = format!("{id}@{version}");
                            let installed = self.installed_versions.contains(&install_key);
                            let no_checksum = spec.download.sha256 == "unverified";
                            let busy = self.catalog_installing.as_deref() == Some(&install_key);
                            let removing = self.catalog_removing.as_deref() == Some(&install_key);
                            let label = if removing {
                                "Removing..."
                            } else if installed && is_tool {
                                "Remove"
                            } else if installed {
                                "Installed"
                            } else if no_checksum {
                                "No checksum"
                            } else if busy {
                                "Downloading..."
                            } else {
                                "Download & Install"
                            };
                            menu = menu.child(
                                div()
                                    .id(format!("catalog-version-{id}-{version}"))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .rounded_md()
                                    .px_2()
                                    .py_2()
                                    .hover(|style| style.bg(rgb(0xf1eff4)))
                                    .child(div().text_xs().child(format!(
                                        "{}{}",
                                        version,
                                        if version == item.default_version {
                                            " · default"
                                        } else {
                                            ""
                                        }
                                    )))
                                    .child(
                                        div()
                                            .id(format!("download-version-{id}-{version}"))
                                            .cursor_pointer()
                                            .text_xs()
                                            .text_color(rgb(
                                                if removing
                                                    || busy
                                                    || (!is_tool && installed)
                                                    || (!installed && no_checksum)
                                                {
                                                    0x85838d
                                                } else if installed && is_tool {
                                                    0xc24141
                                                } else {
                                                    0x7657d5
                                                },
                                            ))
                                            .child(label)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if installed && is_tool && !removing && !busy {
                                                    this.remove_catalog_tool_version(
                                                        install_id.clone(),
                                                        name.clone(),
                                                        version.clone(),
                                                        cx,
                                                    )
                                                } else if !installed
                                                    && !no_checksum
                                                    && !busy
                                                    && !removing
                                                {
                                                    this.install_catalog_version(
                                                        install_id.clone(),
                                                        name.clone(),
                                                        spec.clone(),
                                                        is_tool,
                                                        cx,
                                                    )
                                                }
                                            })),
                                    ),
                            );
                        }
                    }
                }
            }
            page = page.child(
                div()
                    .absolute()
                    .top(px(48.0))
                    .right(px(16.0))
                    .w(px(280.0))
                    .max_h(px(520.0))
                    .overflow_hidden()
                    .rounded_lg()
                    .border_1()
                    .border_color(rgb(0xd9d7de))
                    .bg(rgb(0xfaf9fc))
                    .p_2()
                    .shadow_lg()
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.tools_menu_open = false;
                        this.catalog_menu = CatalogMenu::Root;
                        cx.notify();
                    }))
                    .child(menu),
            );
        }

        if let Some(index) = self.remove_confirmation
            && let Some(service) = self.services.get(index)
        {
            let name = service.name;
            page = page.child(remove_dialog(
                name,
                cx.listener(|this, _, _, cx| {
                    this.remove_confirmation = None;
                    cx.notify();
                }),
                cx.listener(move |this, _, _, cx| {
                    this.remove_service(index, cx);
                    cx.notify();
                }),
            ));
        }

        page
    }
}

fn activity_panel(
    activities: &[ActivityEntry],
    on_clear: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let mut messages = div()
        .id("activity-messages")
        .flex_1()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .gap_2()
        .overflow_y_scroll()
        .pt_2();

    if activities.is_empty() {
        messages = messages.child(
            div()
                .rounded_lg()
                .bg(rgb(0xf3f2f5))
                .px_2()
                .py_2()
                .text_xs()
                .text_color(rgb(0x77747f))
                .child("Runtara is ready. Activity will appear here."),
        );
    } else {
        for (index, message) in activities.iter().enumerate() {
            let message_to_copy = message.copy_text();
            messages = messages.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .text_color(rgb(message.level.color()))
                            .child(format!(
                                "{} {} UTC | {}",
                                message.level.icon(),
                                message.time,
                                message.level.label()
                            ))
                            .child(
                                div()
                                    .id(format!("copy-activity-{index}"))
                                    .cursor_pointer()
                                    .px_1()
                                    .text_color(rgb(0x6c6a73))
                                    .hover(|style| style.text_color(rgb(0x25252a)))
                                    .child("Copy")
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            message_to_copy.clone(),
                                        ));
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .rounded_lg()
                            .bg(rgb(0xf3f2f5))
                            .px_2()
                            .py_2()
                            .text_xs()
                            .text_color(rgb(0x4a4850))
                            .child(message.message.clone()),
                    ),
            );
        }
    }

    let all_activities = activities
        .iter()
        .map(ActivityEntry::copy_text)
        .collect::<Vec<_>>()
        .join("\n");
    div()
        .w(px(180.0))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .border_l_1()
        .border_color(rgb(0xe2e0e7))
        .pl_3()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(rgb(0xe2e0e7))
                .pb_2()
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child("Activity"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .id("copy-all-activity")
                                .cursor_pointer()
                                .px_1()
                                .text_xs()
                                .text_color(rgb(0x6c6a73))
                                .hover(|style| style.text_color(rgb(0x25252a)))
                                .child("Copy all")
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        all_activities.clone(),
                                    ));
                                }),
                        )
                        .child(
                            div()
                                .id("clear-activity")
                                .cursor_pointer()
                                .px_1()
                                .text_xs()
                                .text_color(rgb(0x6c6a73))
                                .hover(|style| style.text_color(rgb(0x25252a)))
                                .child("Clear")
                                .on_click(on_clear),
                        ),
                ),
        )
        .child(messages)
}

async fn probe_local_port(port: u16) -> Result<(), String> {
    match tokio::time::timeout(
        Duration::from_secs(2),
        tokio::net::TcpStream::connect(("127.0.0.1", port)),
    )
    .await
    {
        Ok(Ok(_stream)) => Ok(()),
        Ok(Err(error)) => Err(error.to_string()),
        Err(_) => Err("timed out".into()),
    }
}

fn utc_clock_time() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        % 86_400;
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3_600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

#[allow(dead_code)]
fn tool_progress_notice(progress: crate::package::downloader::PackageProgress) -> String {
    use crate::package::downloader::PackageProgress;

    match progress {
        PackageProgress::Downloading(progress) => {
            let received = format_tool_bytes(progress.received_bytes);
            match progress.total_bytes.filter(|total| *total > 0) {
                Some(total) => {
                    let percent = progress.received_bytes.saturating_mul(100) / total;
                    format!(
                        "Downloading phpMyAdmin: {}% ({received} / {})",
                        percent.min(100),
                        format_tool_bytes(total)
                    )
                }
                None => format!("Downloading phpMyAdmin: {received}"),
            }
        }
        PackageProgress::Extracting(progress) if progress.total_entries > 0 => format!(
            "Extracting phpMyAdmin: {}/{} files",
            progress.processed_entries, progress.total_entries
        ),
        PackageProgress::Extracting(_) => "Preparing phpMyAdmin extraction...".into(),
    }
}

#[allow(dead_code)]
fn format_tool_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn header(
    tools_menu_open: bool,
    on_tools: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(img(RUNTARA_ICON.clone()).size(px(36.0)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_base()
                                .font_weight(gpui::FontWeight::BOLD)
                                .child("Runtara"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(0x77747f))
                                .child("Local Development Environment"),
                        ),
                ),
        )
        .child(
            div()
                .id("global-tools-menu-button")
                .size(px(32.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .rounded_md()
                .text_xl()
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(if tools_menu_open {
                    rgb(0x7657d5)
                } else {
                    rgb(0x65626c)
                })
                .hover(|style| style.bg(rgb(0xe9e7ec)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(div().size(px(3.0)).rounded_full().bg(rgb(0x65626c)))
                        .child(div().size(px(3.0)).rounded_full().bg(rgb(0x65626c)))
                        .child(div().size(px(3.0)).rounded_full().bg(rgb(0x65626c))),
                )
                .on_click(on_tools),
        )
}

fn tool_menu_action(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .rounded_md()
        .px_2()
        .py_2()
        .cursor_pointer()
        .text_sm()
        .hover(|style| style.bg(rgb(0xf1eff4)))
        .child(div().w(px(20.0)).text_color(rgb(0x77747f)).child(icon))
        .child(label)
        .on_click(on_click)
}

fn footer(
    on_terminal: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    on_root: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    on_web: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    on_data: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    on_test: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let runtime_directory = crate::config::paths::app_root().join("bin");
    div()
        .mt_auto()
        .flex()
        .items_center()
        .justify_between()
        .border_t_1()
        .border_color(rgb(0x292831))
        .pt_1()
        .text_xs()
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(footer_action("terminal-toggle", "Terminal", on_terminal))
                .child(footer_action("root-folder", "Root", on_root))
                .child(footer_action("open-web", "Web", on_web))
                .child(footer_action("open-data", "Data", on_data))
                .child(footer_action("run-diagnostics-footer", "Diagnose", on_test)),
        )
        .child(
            div()
                .max_w(px(185.0))
                .overflow_hidden()
                .text_xs()
                .text_color(rgb(0x727079))
                .child(format!("{}", runtime_directory.display())),
        )
}

fn footer_action(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .rounded_md()
        .border_1()
        .border_color(rgb(0xe1dfe6))
        .px_2()
        .py(px(2.0))
        .text_xs()
        .text_color(rgb(0x504d57))
        .hover(|style| style.bg(rgb(0xf1eff4)))
        .child(label)
        .on_click(on_click)
}

fn remove_dialog(
    service_name: &'static str,
    on_cancel: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    on_confirm: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::rgba(0x000000aa))
        .child(
            div()
                .w(px(360.0))
                .flex()
                .flex_col()
                .gap_4()
                .rounded_xl()
                .border_1()
                .border_color(rgb(0xd9d7de))
                .bg(rgb(0xffffff))
                .p(px(20.0))
                .child(
                    div()
                        .text_lg()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(format!("Remove {service_name}?")),
                )
                .child(
                    div().text_sm().text_color(rgb(0x696670)).child(
                        "This removes the runtime files from bin and any downloaded archive.",
                    ),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(button("Cancel", false, on_cancel))
                        .child(button("Remove", true, on_confirm)),
                ),
        )
}

fn button(
    label: &'static str,
    primary: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (background, text) = if primary {
        (rgb(0x7657d5), rgb(0xffffff))
    } else {
        (rgb(0xe7e5ea), rgb(0x38363e))
    };

    div()
        .id(label)
        .cursor_pointer()
        .rounded_md()
        .bg(background)
        .px_3()
        .py_2()
        .text_sm()
        .text_color(text)
        .child(label)
        .on_click(on_click)
}
