use std::path::{Component, Path, PathBuf};

use super::env::validate_project_root;
use super::model::ProjectProfile;

#[derive(Debug, Clone)]
pub struct LocalUrlPreview {
    pub url: String,
    pub document_root: PathBuf,
    pub port: u16,
    pub warnings: Vec<String>,
}

pub fn resolve_document_root(project: &ProjectProfile) -> Result<PathBuf, String> {
    let root = validate_project_root(&project.root)?;
    let relative = project.web.document_root.as_deref().unwrap_or(".").trim();
    if relative.is_empty() {
        return Ok(root);
    }
    let candidate = if Path::new(relative).is_absolute() {
        PathBuf::from(relative)
    } else {
        root.join(relative)
    };
    let canonical_root = canonicalize_existing(&root)?;
    let canonical = if candidate.exists() {
        canonicalize_existing(&candidate)?
    } else {
        let parent = candidate
            .parent()
            .filter(|p| p.exists())
            .ok_or_else(|| format!("document root parent is missing: {}", candidate.display()))?;
        let parent_canon = canonicalize_existing(parent)?;
        if !parent_canon.starts_with(&canonical_root) {
            return Err("document root escapes the project folder".into());
        }
        return Ok(candidate);
    };
    if !canonical.starts_with(&canonical_root) {
        return Err(format!(
            "document root {} is outside project {}",
            canonical.display(),
            canonical_root.display()
        ));
    }
    if !canonical.is_dir() {
        return Err(format!(
            "document root is not a directory: {}",
            canonical.display()
        ));
    }
    Ok(canonical)
}

fn canonicalize_existing(path: &Path) -> Result<PathBuf, String> {
    std::fs::canonicalize(path).map_err(|e| format!("could not resolve {}: {e}", path.display()))
}

pub fn validate_port(port: u16) -> Result<u16, String> {
    if port == 0 {
        return Err("port must be between 1 and 65535".into());
    }
    Ok(port)
}

pub fn preview_local_url(project: &ProjectProfile) -> Result<LocalUrlPreview, String> {
    let document_root = resolve_document_root(project)?;
    let port = project.web.port.unwrap_or(80);
    validate_port(port)?;
    let host = project
        .domain
        .as_deref()
        .filter(|d| !d.trim().is_empty())
        .unwrap_or("127.0.0.1");
    validate_domain_or_ip(host)?;
    let mut warnings = Vec::new();
    if port != 80 && port != 443 {
        warnings.push(
            "Opening this URL assumes a server already listens on the chosen port. Runtara does not rewrite Apache config automatically."
                .into(),
        );
    }
    let url = if port == 80 {
        format!("http://{host}/")
    } else if port == 443 {
        format!("https://{host}/")
    } else {
        format!("http://{host}:{port}/")
    };
    Ok(LocalUrlPreview {
        url,
        document_root,
        port,
        warnings,
    })
}

pub fn validate_domain_or_ip(value: &str) -> Result<(), String> {
    let value = value.trim();
    if value == "127.0.0.1" || value == "localhost" {
        return Ok(());
    }
    validate_local_domain(value)
}

pub fn validate_local_domain(domain: &str) -> Result<(), String> {
    let domain = domain.trim().to_ascii_lowercase();
    if domain.is_empty() || domain.len() > 253 {
        return Err("domain is empty or too long".into());
    }
    if domain.starts_with('.') || domain.ends_with('.') || domain.contains("..") {
        return Err("domain has invalid dot placement".into());
    }
    if domain.parse::<std::net::Ipv4Addr>().is_ok() {
        return Err(
            "use a hostname such as myapp.test, not a bare IP, for local hosts entries".into(),
        );
    }
    for label in domain.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err("domain label is empty or too long".into());
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Err("domain labels cannot start or end with '-'".into());
        }
        if !label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("domain contains invalid characters".into());
        }
    }
    Ok(())
}

pub fn is_safe_relative_document_root(value: &str) -> bool {
    let path = Path::new(value);
    !path.is_absolute()
        && path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

#[cfg(test)]
#[path = "../../tests/unit/project_web.rs"]
mod tests;
