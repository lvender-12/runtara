use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

use crate::project::model::ProjectProfile;

pub fn open_powershell(root: &Path) -> Result<&'static str, String> {
    open_powershell_in(root, root, None, BTreeMap::new())
}

pub fn open_project_powershell(project: &ProjectProfile) -> Result<&'static str, String> {
    let app_root = crate::config::paths::app_root();
    let project_root = crate::project::env::validate_project_root(&project.root)?;
    let env_map = crate::project::env::project_environment(project)?;
    open_powershell_in(&app_root, &project_root, Some(project), env_map)
}

fn open_powershell_in(
    app_root: &Path,
    cwd: &Path,
    project: Option<&ProjectProfile>,
    env_map: BTreeMap<String, String>,
) -> Result<&'static str, String> {
    let powershell = find_powershell().ok_or_else(|| {
        "Windows PowerShell (powershell.exe) was not found in the Windows system folders or PATH."
            .to_owned()
    })?;
    let original_path = env::var_os("PATH").unwrap_or_default();
    let session_path = super::environment::virtual_path_for(app_root, &original_path, project);

    if let Some(wt) = find_executable("wt.exe") {
        let command = powershell_command(cwd, &session_path, &env_map);
        let result = Command::new(wt)
            .arg("new-tab")
            .arg("--startingDirectory")
            .arg(cwd)
            .arg(&powershell)
            .args(["-NoLogo", "-NoExit", "-Command"])
            .arg(command)
            .spawn();
        return result
            .map(|_| "Windows Terminal")
            .map_err(|error| {
                format!(
                    "Windows Terminal was found but could not start PowerShell: {error}. The console host fallback was not started."
                )
            });
    }

    let mut command = Command::new(&powershell);
    command
        .args(["-NoLogo", "-NoExit"])
        .current_dir(cwd)
        .env("PATH", &session_path);
    for (key, value) in &env_map {
        command.env(key, value);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        command.creation_flags(CREATE_NEW_CONSOLE);
    }
    command
        .spawn()
        .map(|_| "Windows console host")
        .map_err(|error| {
            format!("Could not open Windows PowerShell in a new console window: {error}")
        })
}

fn powershell_command(
    cwd: &Path,
    path: &std::ffi::OsStr,
    env_map: &BTreeMap<String, String>,
) -> OsString {
    let cwd = quote_powershell_literal(&cwd.to_string_lossy());
    let path = quote_powershell_literal(&path.to_string_lossy());
    let mut script = format!("$env:PATH = {path}; Set-Location -LiteralPath {cwd}");
    for (key, value) in env_map {
        if !is_safe_env_key(key) {
            continue;
        }
        script.push_str(&format!(
            "; $env:{} = {}",
            key,
            quote_powershell_literal(value)
        ));
    }
    OsString::from(script)
}

fn is_safe_env_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn quote_powershell_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn find_powershell() -> Option<PathBuf> {
    let system_root = env::var_os("SystemRoot").map(PathBuf::from);
    let mut candidates = Vec::new();
    if let Some(root) = system_root {
        candidates.push(root.join("System32/WindowsPowerShell/v1.0/powershell.exe"));
        candidates.push(root.join("Sysnative/WindowsPowerShell/v1.0/powershell.exe"));
    }
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .or_else(|| find_executable("powershell.exe"))
}

fn find_executable(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let from_path = env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file());
    if from_path.is_some() || !name.eq_ignore_ascii_case("wt.exe") {
        return from_path;
    }
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|local| local.join("Microsoft/WindowsApps").join(name))
        .filter(|candidate| candidate.is_file())
}

#[cfg(test)]
#[path = "../../tests/unit/terminal_external.rs"]
mod tests;
