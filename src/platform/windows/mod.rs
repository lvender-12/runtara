use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

pub fn open_folder(path: &Path) -> io::Result<()> {
    Command::new("explorer.exe").arg(path).spawn().map(|_| ())
}

pub fn open_url(url: &str) -> io::Result<()> {
    Command::new("explorer.exe").arg(url).spawn().map(|_| ())
}

pub fn pick_folder(title: &str) -> Result<Option<PathBuf>, String> {
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; \
         $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
         $d.Description = {title}; \
         $d.ShowNewFolderButton = $true; \
         if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ $d.SelectedPath }}",
        title = powershell_single_quote(title)
    );
    run_powershell_capture(&script).map(|text| {
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
    })
}

pub fn prompt_text(title: &str, prompt: &str, default: &str) -> Result<Option<String>, String> {
    let script = format!(
        "Add-Type -AssemblyName Microsoft.VisualBasic; \
         $r = [Microsoft.VisualBasic.Interaction]::InputBox({prompt}, {title}, {default}); \
         if ($null -eq $r) {{ '' }} else {{ $r }}",
        prompt = powershell_single_quote(prompt),
        title = powershell_single_quote(title),
        default = powershell_single_quote(default)
    );
    run_powershell_capture(&script).map(|text| {
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}

pub fn elevated_replace_file(staged: &Path, target: &Path) -> Result<(), String> {
    if !staged.is_file() {
        return Err(format!("staged file missing: {}", staged.display()));
    }
    let staged_s = staged.display().to_string().replace('\'', "''");
    let target_s = target.display().to_string().replace('\'', "''");
    let script = format!(
        "$p = Start-Process -FilePath 'powershell.exe' -Verb RunAs -Wait -PassThru \
         -ArgumentList @('-NoProfile','-Command',\"Copy-Item -LiteralPath '{staged_s}' -Destination '{target_s}' -Force\"); \
         if ($null -eq $p) {{ 'cancelled' }} elseif ($p.ExitCode -ne 0) {{ \"exit $($p.ExitCode)\" }} else {{ 'ok' }}"
    );
    let result = run_powershell_capture(&script)?;
    match result.trim() {
        "ok" => Ok(()),
        "cancelled" => {
            Err("administrator consent was cancelled; hosts file was not changed".into())
        }
        other => Err(format!("elevated hosts update failed: {other}")),
    }
}

pub fn write_protected_file_with_elevation(target: &Path, contents: &str) -> Result<(), String> {
    let staging_dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Runtara")
        .join("tmp");
    fs::create_dir_all(&staging_dir).map_err(|e| e.to_string())?;
    let staged = staging_dir.join(format!("hosts-stage-{}.txt", std::process::id()));
    fs::write(&staged, contents).map_err(|e| format!("could not stage protected file: {e}"))?;
    let result = elevated_replace_file(&staged, target);
    let _ = fs::remove_file(&staged);
    result
}

fn powershell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn run_powershell_capture(script: &str) -> Result<String, String> {
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-Command", script])
        .output()
        .map_err(|e| format!("could not start PowerShell dialog: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "dialog failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
