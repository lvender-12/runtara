use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::{Duration, SystemTime},
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use tokio::{
    process::{Child, Command},
    sync::Mutex,
};

use crate::{config::paths, package::manager::ServiceLaunchSpec};

#[cfg(windows)]
use super::win_job::KillOnCloseJob;

struct ManagedChild {
    child: Child,
    #[cfg(windows)]
    job: Option<KillOnCloseJob>,
}

#[derive(Clone, Default)]
pub struct ProcessManager {
    children: Arc<Mutex<HashMap<String, ManagedChild>>>,
    started: Arc<Mutex<HashMap<String, SystemTime>>>,
}

impl ProcessManager {
    pub async fn start(&self, spec: ServiceLaunchSpec) -> Result<(), String> {
        let mut children = self.children.lock().await;
        if let Some(managed) = children.get_mut(&spec.name) {
            match managed.child.try_wait() {
                Ok(None) => return Ok(()),
                Ok(Some(_)) | Err(_) => {
                    children.remove(&spec.name);
                    self.started.lock().await.remove(&spec.name);
                }
            }
        }
        if let Some(data_dir) = &spec.data_dir {
            tokio::fs::create_dir_all(data_dir)
                .await
                .map_err(|error| format!("could not create {}: {error}", data_dir.display()))?;
            if spec.adapter == "mysql" {
                initialize_database(&spec, data_dir).await?;
            }
        }
        let log_dir = paths::app_root().join("logs");
        tokio::fs::create_dir_all(&log_dir)
            .await
            .map_err(|e| format!("could not create service log directory: {e}"))?;
        let log_path = log_dir.join(format!("{}.log", spec.name));
        let stdout = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .map_err(|e| format!("could not open {}: {e}", log_path.display()))?;
        let stderr = stdout
            .try_clone()
            .map_err(|e| format!("could not open service log stream: {e}"))?;
        let mut command = Command::new(&spec.executable);
        hide_console(&mut command);
        command
            .current_dir(&spec.install_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr))
            .kill_on_drop(true);
        match spec.adapter.as_str() {
            "apache" => {
                let config = prepare_apache_config(&spec)?;
                if let Ok(php) = crate::package::manager::service_launch_spec("php") {
                    crate::tools::manager::ensure_adminer_route(&spec, php.default_port)?;
                    crate::tools::manager::ensure_phpmyadmin_route(&spec, php.default_port)?;
                }
                command
                    .arg("-f")
                    .arg(config)
                    .arg("-d")
                    .arg(&spec.install_dir);
            }
            "mysql" => {
                let data = spec
                    .data_dir
                    .as_ref()
                    .ok_or("mysql data directory is missing")?;
                command
                    .arg("--no-defaults")
                    .arg("--console")
                    .arg(format!("--basedir={}", spec.install_dir.display()))
                    .arg(format!("--datadir={}", data.display()))
                    .arg(format!("--port={}", spec.default_port))
                    .arg("--bind-address=127.0.0.1");
            }
            "fastcgi" => {
                let php_ini = prepare_php_config(&spec)?;
                command
                    .arg("-c")
                    .arg(php_ini)
                    .arg("-b")
                    .arg(format!("127.0.0.1:{}", spec.default_port));
            }
            "redis" => {
                let data = spec
                    .data_dir
                    .as_ref()
                    .ok_or("redis data directory is missing")?;
                command
                    .arg("run")
                    .arg("--foreground")
                    .arg("--port")
                    .arg(spec.default_port.to_string())
                    .arg("--dir")
                    .arg(data);
            }
            "redis-server" => {
                let data = spec
                    .data_dir
                    .as_ref()
                    .ok_or("redis data directory is missing")?;
                command
                    .arg("--port")
                    .arg(spec.default_port.to_string())
                    .arg("--bind")
                    .arg("127.0.0.1")
                    .arg("--dir")
                    .arg(cygwin_path(data));
            }
            "postgresql" => {
                let data = spec
                    .data_dir
                    .as_ref()
                    .ok_or("postgresql data directory is missing")?;
                initialize_postgresql(&spec, data).await?;
                command
                    .arg("-D")
                    .arg(data)
                    .arg("-p")
                    .arg(spec.default_port.to_string())
                    .arg("-h")
                    .arg("127.0.0.1");
            }
            "node" => {
                return Err(
                    "Node.js is not started as a background service; open a project terminal instead."
                        .into(),
                );
            }
            adapter => return Err(format!("unsupported service adapter '{adapter}'")),
        }
        let mut child = command.spawn().map_err(|e| {
            format!(
                "could not start {}: {e}; see {}",
                spec.name,
                log_path.display()
            )
        })?;

        #[cfg(windows)]
        let job = match child.id() {
            Some(pid) => match KillOnCloseJob::new() {
                Ok(job) => match job.assign_pid(pid) {
                    Ok(()) => Some(job),
                    Err(error) => {
                        eprintln!(
                            "warning: could not assign {} (pid {pid}) to a Windows job: {error}",
                            spec.name
                        );
                        None
                    }
                },
                Err(error) => {
                    eprintln!(
                        "warning: could not create Windows job for {}: {error}",
                        spec.name
                    );
                    None
                }
            },
            None => None,
        };

        tokio::time::sleep(Duration::from_millis(400)).await;
        if let Some(status) = child
            .try_wait()
            .map_err(|e| format!("could not check {} startup: {e}", spec.name))?
        {
            return Err(format!(
                "{} exited during startup with {status}; see {}",
                spec.name,
                log_path.display()
            ));
        }
        children.insert(
            spec.name.clone(),
            ManagedChild {
                child,
                #[cfg(windows)]
                job,
            },
        );
        self.started
            .lock()
            .await
            .insert(spec.name.clone(), SystemTime::now());
        Ok(())
    }

    pub async fn stop(&self, name: &str) -> Result<(), String> {
        let mut children = self.children.lock().await;
        let Some(mut managed) = children.remove(name) else {
            return Ok(());
        };
        self.started.lock().await.remove(name);
        if managed
            .child
            .try_wait()
            .map_err(|e| format!("could not inspect {name}: {e}"))?
            .is_some()
        {
            return Ok(());
        }
        terminate_managed(&mut managed, name).await
    }

    pub async fn stop_all(&self) -> Result<(), String> {
        let names = self
            .children
            .lock()
            .await
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        let mut errors = Vec::new();
        for name in names {
            if let Err(error) = self.stop(&name).await {
                errors.push(error);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    /// Best-effort synchronous cleanup used after the UI event loop exits.
    ///
    /// GPUI only waits ~200ms for `on_app_quit` futures, which is not enough to
    /// stop Apache/MySQL/PHP process trees. Call this with the Tokio runtime
    /// still alive before dropping services.
    pub fn shutdown_blocking(&self, runtime: &tokio::runtime::Runtime, timeout: Duration) {
        match runtime.block_on(async {
            tokio::time::timeout(timeout, self.stop_all()).await
        }) {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                eprintln!("could not stop all services during shutdown: {error}");
            }
            Err(_) => {
                eprintln!(
                    "timed out after {}s waiting for services to stop; forcing remaining process trees",
                    timeout.as_secs().max(1)
                );
            }
        }
        self.force_kill_remaining();
    }

    fn force_kill_remaining(&self) {
        let Ok(mut children) = self.children.try_lock() else {
            return;
        };
        let remaining = std::mem::take(&mut *children);
        if let Ok(mut started) = self.started.try_lock() {
            started.clear();
        }
        for (name, mut managed) in remaining {
            if let Err(error) = force_terminate_managed(&mut managed, &name) {
                eprintln!("could not force-stop {name} during shutdown: {error}");
            }
        }
    }

    pub async fn is_running(&self, name: &str) -> bool {
        let mut children = self.children.lock().await;
        match children.get_mut(name) {
            Some(managed) => match managed.child.try_wait() {
                Ok(None) => true,
                Ok(Some(_)) | Err(_) => {
                    children.remove(name);
                    self.started.lock().await.remove(name);
                    false
                }
            },
            None => false,
        }
    }

    pub async fn started_at(&self, name: &str) -> Option<SystemTime> {
        if !self.is_running(name).await {
            return None;
        }
        self.started.lock().await.get(name).copied()
    }
}

impl Drop for ProcessManager {
    fn drop(&mut self) {
        // Only the last clone should tear down leftover services.
        if Arc::strong_count(&self.children) == 1 {
            self.force_kill_remaining();
        }
    }
}

async fn terminate_managed(managed: &mut ManagedChild, name: &str) -> Result<(), String> {
    #[cfg(windows)]
    if let Some(job) = managed.job.as_ref() {
        let _ = job.terminate();
    }

    #[cfg(windows)]
    {
        if let Some(pid) = managed.child.id() {
            let _ = taskkill_tree(pid, name).await;
        }
    }
    #[cfg(not(windows))]
    {
        managed
            .child
            .start_kill()
            .map_err(|error| format!("could not stop {name}: {error}"))?;
    }

    match tokio::time::timeout(Duration::from_secs(5), managed.child.wait()).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(error)) => Err(format!("could not wait for {name} to stop: {error}")),
        Err(_) => {
            force_terminate_managed(managed, name)?;
            let _ = managed.child.try_wait();
            Ok(())
        }
    }
}

fn force_terminate_managed(managed: &mut ManagedChild, name: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        if let Some(job) = managed.job.take() {
            let _ = job.terminate();
            drop(job);
        }
        if let Some(pid) = managed.child.id() {
            sync_taskkill_tree(pid, name)?;
        }
        let _ = managed.child.start_kill();
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        managed
            .child
            .start_kill()
            .map_err(|error| format!("could not force-stop process: {error}"))
    }
}

#[cfg(windows)]
async fn taskkill_tree(pid: u32, name: &str) -> Result<(), String> {
    let mut command = Command::new("taskkill");
    hide_console(&mut command);
    let output = command
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .output()
        .await
        .map_err(|error| format!("could not stop {name} process tree: {error}"))?;
    if output.status.success()
        || String::from_utf8_lossy(&output.stderr).contains("not found")
        || String::from_utf8_lossy(&output.stderr).contains("not running")
    {
        Ok(())
    } else {
        Err(format!(
            "could not stop {name} process tree: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

#[cfg(windows)]
fn sync_taskkill_tree(pid: u32, name: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt as _;
    use std::process::Command as StdCommand;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = StdCommand::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|error| format!("could not force-stop {name} process tree: {error}"))?;
    if output.status.success()
        || String::from_utf8_lossy(&output.stderr).contains("not found")
        || String::from_utf8_lossy(&output.stderr).contains("not running")
    {
        Ok(())
    } else {
        Err(format!(
            "could not force-stop {name} process tree: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

async fn initialize_postgresql(spec: &ServiceLaunchSpec, data_dir: &Path) -> Result<(), String> {
    if data_dir.join("PG_VERSION").is_file() {
        return Ok(());
    }
    tokio::fs::create_dir_all(data_dir)
        .await
        .map_err(|e| format!("could not create {}: {e}", data_dir.display()))?;
    if std::fs::read_dir(data_dir)
        .map_err(|e| format!("could not inspect {}: {e}", data_dir.display()))?
        .next()
        .is_some()
    {
        return Err(format!(
            "{} exists but is not an initialized PostgreSQL data directory; refusing to modify it",
            data_dir.display()
        ));
    }
    let initdb = [
        spec.install_dir.join("bin/initdb.exe"),
        spec.install_dir.join("pgsql/bin/initdb.exe"),
    ]
    .into_iter()
    .find(|path| path.is_file())
    .ok_or_else(|| {
        format!(
            "initdb.exe was not found under {}",
            spec.install_dir.display()
        )
    })?;
    let mut command = Command::new(&initdb);
    hide_console(&mut command);
    let output = command
        .arg("-D")
        .arg(data_dir)
        .arg("-U")
        .arg("postgres")
        .arg("-A")
        .arg("trust")
        .arg("--locale=C")
        .arg("-E")
        .arg("UTF8")
        .current_dir(&spec.install_dir)
        .output()
        .await
        .map_err(|e| format!("could not initialize PostgreSQL data: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "PostgreSQL initdb failed: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

async fn initialize_database(spec: &ServiceLaunchSpec, data_dir: &Path) -> Result<(), String> {
    if data_dir.join("mysql").is_dir() {
        return Ok(());
    }
    tokio::fs::create_dir_all(data_dir)
        .await
        .map_err(|e| format!("could not create {}: {e}", data_dir.display()))?;
    if std::fs::read_dir(data_dir)
        .map_err(|e| format!("could not inspect {}: {e}", data_dir.display()))?
        .next()
        .is_some()
    {
        return Err(format!(
            "{} exists but is not initialized; refusing to modify existing data",
            data_dir.display()
        ));
    }
    let (program, args): (PathBuf, Vec<String>) = if spec.name == "mysql" {
        (
            spec.executable.clone(),
            vec![
                "--no-defaults".into(),
                "--initialize-insecure".into(),
                "--console".into(),
                format!("--basedir={}", spec.install_dir.display()),
                format!("--datadir={}", data_dir.display()),
            ],
        )
    } else {
        let helper = [
            spec.install_dir.join("bin/mariadb-install-db.exe"),
            spec.install_dir.join("bin/mysql_install_db.exe"),
        ]
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| {
            format!(
                "MariaDB database initializer was not found under {}",
                spec.install_dir.display()
            )
        })?;
        (
            helper,
            vec![
                format!("--datadir={}", data_dir.display()),
                format!("--port={}", spec.default_port),
            ],
        )
    };
    let mut command = Command::new(&program);
    command.args(args);
    hide_console(&mut command);
    let output = command
        .current_dir(&spec.install_dir)
        .output()
        .await
        .map_err(|e| format!("could not initialize {} data: {e}", spec.name))?;
    if !output.status.success() {
        return Err(format!(
            "{} data initialization failed: {}{}",
            spec.name,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn hide_console(command: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.as_std_mut().creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_: &mut Command) {}

#[cfg(windows)]
fn cygwin_path(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    if path.len() >= 2 && path.as_bytes()[1] == b':' {
        format!(
            "/cygdrive/{}/{}",
            path[..1].to_ascii_lowercase(),
            path[2..].trim_start_matches('/')
        )
    } else {
        path
    }
}

#[cfg(not(windows))]
fn cygwin_path(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn prepare_apache_config(spec: &ServiceLaunchSpec) -> Result<PathBuf, String> {
    let config_dir = paths::app_root().join("config/apache");
    std::fs::create_dir_all(&config_dir)
        .map_err(|e| format!("could not create Apache config directory: {e}"))?;
    let config = config_dir.join("httpd.conf");
    if config.exists() {
        return Ok(config);
    }
    let source = spec.install_dir.join("conf/httpd.conf");
    let text = std::fs::read_to_string(&source)
        .map_err(|e| format!("could not read Apache config {}: {e}", source.display()))?;
    let server_root = spec.install_dir.to_string_lossy().replace('\\', "/");
    let mut replaced = false;
    let contents = text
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
    std::fs::write(&config, contents)
        .map_err(|e| format!("could not write Apache config {}: {e}", config.display()))?;
    Ok(config)
}

fn prepare_php_config(spec: &ServiceLaunchSpec) -> Result<PathBuf, String> {
    let root = paths::app_root();
    let config_dir = root.join("config/php");
    let sessions_dir = config_dir.join("sessions");
    let log_dir = root.join("logs");
    std::fs::create_dir_all(&sessions_dir)
        .map_err(|error| format!("could not create PHP config directory: {error}"))?;
    std::fs::create_dir_all(&log_dir)
        .map_err(|error| format!("could not create PHP log directory: {error}"))?;

    let config = config_dir.join("php.ini");
    if config.is_file() {
        return Ok(config);
    }

    for extension in ["mysqli", "mbstring", "openssl"] {
        let dll = spec
            .install_dir
            .join("ext")
            .join(format!("php_{extension}.dll"));
        if !dll.is_file() {
            return Err(format!(
                "PHP extension '{extension}' was not found at {}; reinstall PHP or restore the extension file",
                dll.display()
            ));
        }
    }

    let normalize_path = |path: PathBuf| path.to_string_lossy().replace('\\', "/");
    let mut contents = format!(
        "[PHP]\nextension_dir = \"{}\"\nerror_log = \"{}\"\nlog_errors = On\ndisplay_errors = Off\nsession.save_path = \"{}\"\ncgi.fix_pathinfo = 1\n",
        normalize_path(spec.install_dir.join("ext")),
        normalize_path(log_dir.join("php-error.log")),
        normalize_path(sessions_dir),
    );
    for extension in ["mysqli", "mbstring", "openssl", "curl", "zip", "fileinfo"] {
        if spec
            .install_dir
            .join("ext")
            .join(format!("php_{extension}.dll"))
            .is_file()
        {
            contents.push_str(&format!("extension={extension}\n"));
        }
    }
    std::fs::write(&config, contents)
        .map_err(|error| format!("could not write PHP config {}: {error}", config.display()))?;
    Ok(config)
}

#[cfg(test)]
#[path = "../../tests/unit/process_manager.rs"]
mod tests;
