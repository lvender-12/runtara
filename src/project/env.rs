use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use super::model::ProjectProfile;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvParseError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for EnvParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

pub fn parse_dotenv(text: &str) -> Result<BTreeMap<String, String>, EnvParseError> {
    let mut map = BTreeMap::new();
    for (index, raw_line) in text.lines().enumerate() {
        let line_no = index + 1;
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line
            .strip_prefix("export ")
            .map(str::trim_start)
            .unwrap_or(line);
        let Some((key, rest)) = line.split_once('=') else {
            return Err(EnvParseError {
                line: line_no,
                message: "expected KEY=VALUE".into(),
            });
        };
        let key = key.trim();
        if !is_valid_key(key) {
            return Err(EnvParseError {
                line: line_no,
                message: format!("invalid environment key '{key}'"),
            });
        }
        let value = parse_value(rest.trim_start()).map_err(|message| EnvParseError {
            line: line_no,
            message,
        })?;
        map.insert(key.to_owned(), value);
    }
    Ok(map)
}

fn is_valid_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn parse_value(input: &str) -> Result<String, String> {
    if input.is_empty() {
        return Ok(String::new());
    }
    let bytes = input.as_bytes();
    match bytes[0] {
        b'\'' => parse_single_quoted(&input[1..]),
        b'"' => parse_double_quoted(&input[1..]),
        _ => {
            let end = input.find(" #").unwrap_or(input.len());
            Ok(input[..end].trim_end().to_owned())
        }
    }
}

fn parse_single_quoted(input: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = input.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('\'') => out.push('\''),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => return Err("unterminated single-quoted value".into()),
            },
            '\'' => {
                let rest = chars.as_str().trim();
                if !rest.is_empty() && !rest.starts_with('#') {
                    return Err("unexpected characters after single-quoted value".into());
                }
                return Ok(out);
            }
            other => out.push(other),
        }
    }
    Err("unterminated single-quoted value".into())
}

fn parse_double_quoted(input: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = input.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('$') => out.push('$'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => return Err("unterminated double-quoted value".into()),
            },
            '"' => {
                let rest = chars.as_str().trim();
                if !rest.is_empty() && !rest.starts_with('#') {
                    return Err("unexpected characters after double-quoted value".into());
                }
                return Ok(out);
            }
            other => out.push(other),
        }
    }
    Err("unterminated double-quoted value".into())
}

pub fn load_dotenv_file(root: &Path) -> Result<BTreeMap<String, String>, String> {
    let path = root.join(".env");
    if !path.is_file() {
        return Ok(BTreeMap::new());
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("could not read {}: {e}", path.display()))?;
    parse_dotenv(&text).map_err(|e| format!("invalid .env in {}: {e}", path.display()))
}

pub fn project_environment(project: &ProjectProfile) -> Result<BTreeMap<String, String>, String> {
    let root = validate_project_root(&project.root)?;
    let mut env = BTreeMap::new();
    if project.use_dotenv {
        env.extend(load_dotenv_file(&root)?);
    }
    for (key, value) in &project.env {
        if !is_valid_key(key) {
            return Err(format!("invalid project environment key '{key}'"));
        }
        env.insert(key.clone(), value.clone());
    }
    Ok(env)
}

pub fn validate_project_root(root: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(root);
    if root.trim().is_empty() {
        return Err("project root is empty".into());
    }
    if !path.is_absolute() {
        return Err(format!(
            "project root must be an absolute path: {}",
            path.display()
        ));
    }
    if !path.is_dir() {
        return Err(format!(
            "project folder is missing or not a directory: {}",
            path.display()
        ));
    }
    Ok(path)
}

pub fn redact_value(key: &str, value: &str) -> String {
    let upper = key.to_ascii_uppercase();
    let sensitive = [
        "PASSWORD",
        "SECRET",
        "TOKEN",
        "API_KEY",
        "PRIVATE",
        "CREDENTIAL",
        "AUTH",
        "PASS",
        "KEY",
    ]
    .iter()
    .any(|marker| upper.contains(marker));
    if sensitive || value.len() > 4 && looks_like_secret(value) {
        return "********".into();
    }
    value.to_owned()
}

fn looks_like_secret(value: &str) -> bool {
    value.len() >= 16
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'=' | b'+' | b'/'))
}

#[cfg(test)]
#[path = "../../tests/unit/project_env.rs"]
mod tests;
