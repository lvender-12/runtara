use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    sync::{Mutex, mpsc},
};

use super::env::{project_environment, validate_project_root};
use super::model::ProjectProfile;
use crate::package::manager;

#[derive(Debug, Clone)]
pub enum ComposerEvent {
    Started { command: String },
    Output(String),
    Finished { exit_code: i32 },
    Cancelled,
    Error(String),
}

#[derive(Debug, Clone)]
pub struct ComposerRequest {
    pub project: ProjectProfile,
    pub args: Vec<String>,
    pub composer_path: Option<PathBuf>,
}

pub struct ComposerHandle {
    #[allow(dead_code)]
    child: Arc<Mutex<Option<tokio::process::Child>>>,
}

impl ComposerHandle {
    #[allow(dead_code)]
    pub async fn cancel(&self) -> Result<(), String> {
        let mut guard = self.child.lock().await;
        let Some(child) = guard.as_mut() else {
            return Ok(());
        };
        #[cfg(windows)]
        {
            if let Some(pid) = child.id() {
                let mut kill = Command::new("taskkill");
                kill.creation_flags(0x0800_0000);
                let _ = kill
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .output()
                    .await;
            }
        }
        #[cfg(not(windows))]
        {
            let _ = child.start_kill();
        }
        let _ = child.wait().await;
        *guard = None;
        Ok(())
    }
}

pub fn resolve_composer(
    _project: &ProjectProfile,
    custom: Option<&Path>,
) -> Result<PathBuf, String> {
    if let Some(path) = custom {
        if !path.is_file() {
            return Err(format!("Composer executable not found: {}", path.display()));
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !(name == "composer.bat"
            || name == "composer.phar"
            || name == "composer"
            || name == "composer.exe")
        {
            return Err(
                "local Composer path must be composer, composer.bat, composer.exe, or composer.phar"
                    .into(),
            );
        }
        return Ok(path.to_owned());
    }
    manager::installed_tool_file("composer", None)
}

pub fn resolve_php_for_project(project: &ProjectProfile) -> Result<PathBuf, String> {
    let version = project.runtime("php").ok_or_else(|| {
        "select a PHP version for this project before running Composer".to_owned()
    })?;
    let dir = manager::installed_package_dir("php", Some(version))?;
    let php = dir.join("php.exe");
    if !php.is_file() {
        return Err(format!("php.exe missing under {}", dir.display()));
    }
    Ok(php)
}

pub fn validate_composer_args(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err("Composer requires at least one argument (for example: install)".into());
    }
    for arg in args {
        if arg.is_empty() || arg.contains('\0') || arg.chars().any(|c| c.is_control()) {
            return Err("Composer arguments contain invalid control characters".into());
        }
    }
    Ok(())
}

pub async fn run_composer(
    request: ComposerRequest,
    events: mpsc::Sender<ComposerEvent>,
) -> Result<ComposerHandle, String> {
    validate_composer_args(&request.args)?;
    let root = validate_project_root(&request.project.root)?;
    let php = resolve_php_for_project(&request.project)?;
    let composer = resolve_composer(&request.project, request.composer_path.as_deref())?;
    let env_map = project_environment(&request.project)?;

    let mut command_display = format!("{} ", php.display());
    let mut cmd = Command::new(&php);
    if composer
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("phar"))
        || composer
            .file_name()
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("composer"))
    {
        cmd.arg(&composer);
        command_display.push_str(&format!("{} ", composer.display()));
    } else {
        cmd = Command::new(&composer);
        command_display = format!("{} ", composer.display());
        if let Some(php_dir) = php.parent() {
            let mut paths = vec![php_dir.to_owned()];
            if let Some(existing) = std::env::var_os("PATH") {
                paths.extend(std::env::split_paths(&existing));
            }
            if let Ok(joined) = std::env::join_paths(paths) {
                cmd.env("PATH", joined);
            }
        }
    }
    for arg in &request.args {
        cmd.arg(arg);
        command_display.push_str(arg);
        command_display.push(' ');
    }
    cmd.current_dir(&root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (key, value) in env_map {
        cmd.env(key, value);
    }
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }

    let _ = events
        .send(ComposerEvent::Started {
            command: command_display.trim().to_owned(),
        })
        .await;

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("could not start Composer: {e}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Composer stdout pipe missing".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "Composer stderr pipe missing".to_owned())?;
    let child = Arc::new(Mutex::new(Some(child)));
    let handle = ComposerHandle {
        child: child.clone(),
    };

    let events_out = events.clone();
    tokio::spawn(async move {
        let mut out_lines = BufReader::new(stdout).lines();
        let mut err_lines = BufReader::new(stderr).lines();
        loop {
            tokio::select! {
                line = out_lines.next_line() => {
                    match line {
                        Ok(Some(text)) => {
                            let _ = events_out.send(ComposerEvent::Output(text)).await;
                        }
                        Ok(None) => break,
                        Err(error) => {
                            let _ = events_out.send(ComposerEvent::Error(error.to_string())).await;
                            break;
                        }
                    }
                }
                line = err_lines.next_line() => {
                    match line {
                        Ok(Some(text)) => {
                            let _ = events_out.send(ComposerEvent::Output(text)).await;
                        }
                        Ok(None) => break,
                        Err(error) => {
                            let _ = events_out.send(ComposerEvent::Error(error.to_string())).await;
                            break;
                        }
                    }
                }
            }
        }
        let status = {
            let mut guard = child.lock().await;
            match guard.as_mut() {
                Some(child) => child.wait().await,
                None => {
                    let _ = events_out.send(ComposerEvent::Cancelled).await;
                    return;
                }
            }
        };
        match status {
            Ok(status) => {
                let code = status.code().unwrap_or(-1);
                let _ = events_out
                    .send(ComposerEvent::Finished { exit_code: code })
                    .await;
            }
            Err(error) => {
                let _ = events_out
                    .send(ComposerEvent::Error(format!(
                        "Composer process wait failed: {error}"
                    )))
                    .await;
            }
        }
        let mut guard = child.lock().await;
        *guard = None;
    });

    let _ = Duration::from_secs(1);
    Ok(handle)
}

#[cfg(test)]
#[path = "../../tests/unit/project_composer.rs"]
mod tests;
