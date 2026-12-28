use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::project::env::redact_value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticReport {
    pub generated_at: String,
    pub checks: Vec<DiagnosticCheck>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticCheck {
    pub id: String,
    pub title: String,
    pub status: DiagnosticStatus,
    pub detail: String,
    pub suggestion: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticStatus {
    Ok,
    Warn,
    Fail,
    Skip,
}

impl DiagnosticStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warn => "warn",
            Self::Fail => "fail",
            Self::Skip => "skip",
        }
    }
}

pub async fn run_diagnostics() -> DiagnosticReport {
    let mut checks = Vec::new();
    checks.push(check_app_root());
    checks.push(check_config_writable());
    checks.extend(check_installed_runtimes());
    checks.extend(check_ports().await);
    checks.push(check_manifest_cache());
    checks.push(check_projects());
    DiagnosticReport {
        generated_at: crate::project::model::utc_now(),
        checks,
    }
}

fn check_app_root() -> DiagnosticCheck {
    let root = crate::config::paths::app_root();
    if root.is_dir() {
        DiagnosticCheck {
            id: "app_root".into(),
            title: "Application root".into(),
            status: DiagnosticStatus::Ok,
            detail: root.display().to_string(),
            suggestion: None,
        }
    } else {
        DiagnosticCheck {
            id: "app_root".into(),
            title: "Application root".into(),
            status: DiagnosticStatus::Fail,
            detail: format!("missing: {}", root.display()),
            suggestion: Some("Set RUNTARA_HOME or reinstall Runtara.".into()),
        }
    }
}

fn check_config_writable() -> DiagnosticCheck {
    let dir = crate::config::paths::app_root().join("config");
    match std::fs::create_dir_all(&dir).and_then(|_| {
        let probe = dir.join(".runtara-write-probe");
        std::fs::write(&probe, b"ok")?;
        std::fs::remove_file(&probe)?;
        Ok(())
    }) {
        Ok(()) => DiagnosticCheck {
            id: "config_writable".into(),
            title: "Config folder writable".into(),
            status: DiagnosticStatus::Ok,
            detail: dir.display().to_string(),
            suggestion: None,
        },
        Err(error) => DiagnosticCheck {
            id: "config_writable".into(),
            title: "Config folder writable".into(),
            status: DiagnosticStatus::Fail,
            detail: error.to_string(),
            suggestion: Some("Check folder permissions for the Runtara config directory.".into()),
        },
    }
}

fn check_installed_runtimes() -> Vec<DiagnosticCheck> {
    let mut checks = Vec::new();
    let Ok(registry) = crate::package::manager::load_registry() else {
        checks.push(DiagnosticCheck {
            id: "registry".into(),
            title: "Package registry".into(),
            status: DiagnosticStatus::Fail,
            detail: "could not load package registry".into(),
            suggestion: Some("Inspect config/package_downloaded.toml".into()),
        });
        return checks;
    };
    if registry.packages.is_empty() {
        checks.push(DiagnosticCheck {
            id: "runtimes".into(),
            title: "Installed runtimes".into(),
            status: DiagnosticStatus::Warn,
            detail: "no packages registered".into(),
            suggestion: Some("Install runtimes from the Packages catalog.".into()),
        });
        return checks;
    }
    for (key, package) in registry.packages {
        let path = package.installed_path.as_deref().unwrap_or("");
        let exists = Path::new(path).exists();
        let exe_ok = if exists {
            find_likely_executable(Path::new(path)).is_some()
        } else {
            false
        };
        let (status, suggestion) = match (exists, exe_ok) {
            (true, true) => (DiagnosticStatus::Ok, None),
            (true, false) => (
                DiagnosticStatus::Warn,
                Some("Folder exists but expected executable was not found.".into()),
            ),
            (false, _) => (
                DiagnosticStatus::Fail,
                Some("Reinstall the package or remove the stale registry entry.".into()),
            ),
        };
        checks.push(DiagnosticCheck {
            id: format!("runtime:{key}"),
            title: format!("Runtime {key}"),
            status,
            detail: if path.is_empty() {
                "no installed_path".into()
            } else {
                path.to_owned()
            },
            suggestion,
        });
    }
    checks
}

fn find_likely_executable(root: &Path) -> Option<PathBuf> {
    const NAMES: &[&str] = &[
        "php.exe",
        "php-cgi.exe",
        "httpd.exe",
        "mysqld.exe",
        "mariadbd.exe",
        "redis-server.exe",
        "RedisService.exe",
        "postgres.exe",
        "node.exe",
    ];
    for name in NAMES {
        if root.join(name).is_file() {
            return Some(root.join(name));
        }
        if root.join("bin").join(name).is_file() {
            return Some(root.join("bin").join(name));
        }
    }
    None
}

async fn check_ports() -> Vec<DiagnosticCheck> {
    let mut checks = Vec::new();
    for (name, port) in [
        ("apache", 80u16),
        ("php", 9000),
        ("mysql", 3306),
        ("redis", 6379),
        ("postgresql", 5432),
    ] {
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            tokio::net::TcpStream::connect(("127.0.0.1", port)),
        )
        .await;
        let (status, detail) = match result {
            Ok(Ok(_)) => (
                DiagnosticStatus::Ok,
                format!("127.0.0.1:{port} accepts connections"),
            ),
            Ok(Err(error)) => (
                DiagnosticStatus::Skip,
                format!("127.0.0.1:{port} not accepting connections ({error})"),
            ),
            Err(_) => (
                DiagnosticStatus::Warn,
                format!("timed out probing 127.0.0.1:{port}"),
            ),
        };
        checks.push(DiagnosticCheck {
            id: format!("port:{name}"),
            title: format!("Port check ({name})"),
            status,
            detail,
            suggestion: None,
        });
    }
    checks
}

fn check_manifest_cache() -> DiagnosticCheck {
    let cache = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|base| base.join("Runtara/manifests/index.json"));
    match cache
        .as_ref()
        .and_then(|path| std::fs::read_to_string(path).ok())
    {
        Some(text) => match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(index) => DiagnosticCheck {
                id: "manifest_cache".into(),
                title: "Manifest cache".into(),
                status: DiagnosticStatus::Ok,
                detail: format!(
                    "catalog {} ({} packages, {} tools)",
                    index
                        .get("catalog_version")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown"),
                    index
                        .get("packages")
                        .and_then(|v| v.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0),
                    index
                        .get("tools")
                        .and_then(|v| v.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0)
                ),
                suggestion: None,
            },
            Err(error) => DiagnosticCheck {
                id: "manifest_cache".into(),
                title: "Manifest cache".into(),
                status: DiagnosticStatus::Warn,
                detail: error.to_string(),
                suggestion: Some("Use Update Manifest while online.".into()),
            },
        },
        None => DiagnosticCheck {
            id: "manifest_cache".into(),
            title: "Manifest cache".into(),
            status: DiagnosticStatus::Warn,
            detail: "no local manifest cache".into(),
            suggestion: Some("Use Update Manifest while online.".into()),
        },
    }
}

fn check_projects() -> DiagnosticCheck {
    match crate::project::store::load_store() {
        Ok(store) => {
            let mut missing = 0usize;
            for project in &store.projects {
                if !Path::new(&project.root).is_dir() {
                    missing += 1;
                }
            }
            if missing > 0 {
                DiagnosticCheck {
                    id: "projects".into(),
                    title: "Projects".into(),
                    status: DiagnosticStatus::Warn,
                    detail: format!(
                        "{} project(s), {} missing folder(s)",
                        store.projects.len(),
                        missing
                    ),
                    suggestion: Some(
                        "Remove or retarget projects whose folders were moved or deleted.".into(),
                    ),
                }
            } else {
                DiagnosticCheck {
                    id: "projects".into(),
                    title: "Projects".into(),
                    status: DiagnosticStatus::Ok,
                    detail: format!("{} project(s)", store.projects.len()),
                    suggestion: None,
                }
            }
        }
        Err(error) => DiagnosticCheck {
            id: "projects".into(),
            title: "Projects".into(),
            status: DiagnosticStatus::Fail,
            detail: error,
            suggestion: Some("Inspect config/projects.toml".into()),
        },
    }
}

pub fn report_to_text(report: &DiagnosticReport) -> String {
    let mut out = String::new();
    out.push_str(&format!("Runtara diagnostics {}\n", report.generated_at));
    out.push_str("================================\n");
    for check in &report.checks {
        out.push_str(&format!(
            "[{}] {} — {}\n",
            check.status.label(),
            check.title,
            sanitize_detail(&check.detail)
        ));
        if let Some(suggestion) = &check.suggestion {
            out.push_str(&format!("  suggestion: {suggestion}\n"));
        }
    }
    out
}

fn sanitize_detail(detail: &str) -> String {
    detail
        .split_whitespace()
        .map(|token| {
            if let Some((key, value)) = token.split_once('=') {
                format!("{}={}", key, redact_value(key, value))
            } else {
                token.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn write_report(path: &Path, report: &DiagnosticReport) -> Result<(), String> {
    let text = report_to_text(report);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, text).map_err(|e| format!("could not write diagnostics: {e}"))
}

#[cfg(test)]
#[path = "../../tests/unit/diagnostics.rs"]
mod tests;
