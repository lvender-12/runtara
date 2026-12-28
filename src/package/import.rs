use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tokio::process::Command;

use super::manager::{self, DownloadedPackage};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ImportedKind {
    Php,
    Mysql,
    Apache,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportDetection {
    pub kind: ImportedKind,
    pub root: PathBuf,
    pub executable: PathBuf,
    pub version: Option<String>,
    pub version_source: String,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ImportValidationError {
    pub message: String,
    pub missing: Vec<String>,
}

impl std::fmt::Display for ImportValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.missing.is_empty() {
            write!(f, "{}", self.message)
        } else {
            write!(f, "{} (missing: {})", self.message, self.missing.join(", "))
        }
    }
}

pub async fn detect_runtime(folder: &Path) -> Result<ImportDetection, ImportValidationError> {
    if !folder.is_dir() {
        return Err(ImportValidationError {
            message: format!("folder not found: {}", folder.display()),
            missing: Vec::new(),
        });
    }
    if let Ok(detection) = detect_php(folder).await {
        return Ok(detection);
    }
    if let Ok(detection) = detect_mysql(folder).await {
        return Ok(detection);
    }
    if let Ok(detection) = detect_apache(folder).await {
        return Ok(detection);
    }
    Err(ImportValidationError {
        message: "folder is not a recognized PHP, MySQL, or Apache runtime".into(),
        missing: vec![
            "php.exe or php-cgi.exe".into(),
            "mysqld.exe".into(),
            "httpd.exe / bin/httpd.exe".into(),
        ],
    })
}

async fn detect_php(folder: &Path) -> Result<ImportDetection, ImportValidationError> {
    let mut missing = Vec::new();
    let php = [
        folder.join("php.exe"),
        folder.join("php-cgi.exe"),
        folder.join("bin/php.exe"),
    ]
    .into_iter()
    .find(|p| p.is_file());
    let Some(executable) = php else {
        missing.push("php.exe".into());
        return Err(ImportValidationError {
            message: "PHP executable not found".into(),
            missing,
        });
    };
    let root = executable.parent().unwrap_or(folder).to_owned();
    let (version, version_source, mut notes) = probe_version(
        &executable,
        &["-v"],
        "PHP",
        "Version detection runs `php -v` with a 3s timeout to read the banner.",
    )
    .await;
    if root.join("ext").is_dir() {
        notes.push("found ext/ directory".into());
    } else {
        notes.push("ext/ directory not found; some extensions may be unavailable".into());
    }
    Ok(ImportDetection {
        kind: ImportedKind::Php,
        root,
        executable,
        version,
        version_source,
        notes,
    })
}

async fn detect_mysql(folder: &Path) -> Result<ImportDetection, ImportValidationError> {
    let executable = [folder.join("bin/mysqld.exe"), folder.join("mysqld.exe")]
        .into_iter()
        .find(|p| p.is_file());
    let Some(executable) = executable else {
        return Err(ImportValidationError {
            message: "MySQL server executable not found".into(),
            missing: vec!["bin/mysqld.exe".into()],
        });
    };
    let root = if folder.join("bin").is_dir() {
        folder.to_owned()
    } else {
        executable.parent().unwrap_or(folder).to_owned()
    };
    let (version, version_source, notes) = probe_version(
        &executable,
        &["--version"],
        "MySQL",
        "Version detection runs `mysqld --version` with a 3s timeout.",
    )
    .await;
    Ok(ImportDetection {
        kind: ImportedKind::Mysql,
        root,
        executable,
        version,
        version_source,
        notes,
    })
}

async fn detect_apache(folder: &Path) -> Result<ImportDetection, ImportValidationError> {
    let executable = [folder.join("bin/httpd.exe"), folder.join("httpd.exe")]
        .into_iter()
        .find(|p| p.is_file());
    let Some(executable) = executable else {
        return Err(ImportValidationError {
            message: "Apache httpd executable not found".into(),
            missing: vec!["bin/httpd.exe".into()],
        });
    };
    let root = if folder.join("bin").is_dir() {
        folder.to_owned()
    } else {
        executable
            .parent()
            .and_then(|p| p.parent())
            .unwrap_or(folder)
            .to_owned()
    };
    let (version, version_source, mut notes) = probe_version(
        &executable,
        &["-v"],
        "Apache",
        "Version detection runs `httpd -v` with a 3s timeout.",
    )
    .await;
    if root.join("conf").is_dir() {
        notes.push("found conf/ directory".into());
    } else {
        notes.push("conf/ directory not found".into());
    }
    Ok(ImportDetection {
        kind: ImportedKind::Apache,
        root,
        executable,
        version,
        version_source,
        notes,
    })
}

async fn probe_version(
    executable: &Path,
    args: &[&str],
    label: &str,
    reason: &str,
) -> (Option<String>, String, Vec<String>) {
    let mut notes = vec![reason.to_owned()];
    let mut cmd = Command::new(executable);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
    let output = tokio::time::timeout(Duration::from_secs(3), cmd.output()).await;
    match output {
        Ok(Ok(output)) => {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let version = extract_version_token(&text);
            let source = if version.is_some() {
                format!("parsed from {label} banner")
            } else {
                format!("{label} ran but version could not be parsed")
            };
            (version, source, notes)
        }
        Ok(Err(error)) => {
            notes.push(format!("could not run executable: {error}"));
            (None, "execution failed".into(), notes)
        }
        Err(_) => {
            notes.push("version probe timed out after 3s".into());
            (None, "timed out".into(), notes)
        }
    }
}

fn extract_version_token(text: &str) -> Option<String> {
    for token in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')) {
        let parts = token.split('.').count();
        if parts >= 2
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
            && token.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            return Some(token.to_owned());
        }
    }
    None
}

pub async fn confirm_import(detection: &ImportDetection) -> Result<DownloadedPackage, String> {
    let package_id = match detection.kind {
        ImportedKind::Php => "php",
        ImportedKind::Mysql => "mysql",
        ImportedKind::Apache => "apache",
    };
    let version = detection
        .version
        .clone()
        .unwrap_or_else(|| "imported".to_owned());
    if !version
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
    {
        return Err(format!(
            "detected version '{version}' is not safe to register"
        ));
    }
    if !detection.root.is_dir() || !detection.executable.is_file() {
        return Err("detection paths are no longer valid".into());
    }
    manager::register_imported_package(
        package_id,
        &version,
        &detection.root,
        detection.executable.file_name().and_then(|n| n.to_str()),
    )
    .await
}

#[cfg(test)]
#[path = "../../tests/unit/package_import.rs"]
mod tests;
