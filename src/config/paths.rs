use std::path::PathBuf;

pub fn app_root() -> PathBuf {
    if let Some(path) = std::env::var_os("RUNTARA_HOME") {
        return PathBuf::from(path);
    }

    if let Ok(executable) = std::env::current_exe()
        && let Some(directory) = executable.parent()
        && directory.join(".runtara-root").is_file()
    {
        return directory.to_path_buf();
    }

    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}
