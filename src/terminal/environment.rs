use std::{
    env,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

use crate::project::model::ProjectProfile;

pub fn runtime_paths_for(root: &Path, project: Option<&ProjectProfile>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let prefer = |package: &str| -> Option<PathBuf> {
        let version = project.and_then(|p| p.runtime(package))?;
        crate::package::manager::installed_package_dir(package, Some(version)).ok()
    };

    push_php(&mut paths, root, prefer("php"));
    push_apache(&mut paths, root, prefer("apache"));
    push_mysql_family(&mut paths, root, "mysql", prefer("mysql"));
    push_mysql_family(&mut paths, root, "mariadb", prefer("mariadb"));
    push_node(&mut paths, root, prefer("node"));
    push_postgresql(&mut paths, root, prefer("postgresql"));

    if let Some(redis_cli_dir) = find_executable_dir(&root.join("bin/redis"), "redis-cli.exe") {
        paths.push(redis_cli_dir);
    }
    paths
}

fn push_php(paths: &mut Vec<PathBuf>, root: &Path, preferred: Option<PathBuf>) {
    if let Some(dir) = preferred
        && dir.join("php.exe").is_file()
    {
        paths.push(dir);
        return;
    }
    let directory = root.join("bin/php");
    if directory.join("php.exe").is_file() {
        paths.push(directory);
        return;
    }
    if let Ok(versions) = crate::package::manager::installed_versions("php")
        && let Ok(dir) = crate::package::manager::installed_package_dir(
            "php",
            versions.first().map(String::as_str),
        )
        && dir.join("php.exe").is_file()
    {
        paths.push(dir);
    }
}

fn push_apache(paths: &mut Vec<PathBuf>, root: &Path, preferred: Option<PathBuf>) {
    let candidates = preferred
        .into_iter()
        .chain([root.join("bin/apache")])
        .collect::<Vec<_>>();
    for base in candidates {
        let directory = base.join("bin");
        if directory.join("httpd.exe").is_file() {
            paths.push(directory);
            return;
        }
    }
}

fn push_mysql_family(
    paths: &mut Vec<PathBuf>,
    root: &Path,
    name: &str,
    preferred: Option<PathBuf>,
) {
    let bases = preferred
        .into_iter()
        .chain([root.join("bin").join(name)])
        .collect::<Vec<_>>();
    for base in bases {
        let directory = base.join("bin");
        let ok = ["mysql.exe", "mariadb.exe", "mariadbd.exe", "mysqld.exe"]
            .iter()
            .any(|exe| directory.join(exe).is_file());
        if ok {
            paths.push(directory);
            return;
        }
    }
}

fn push_node(paths: &mut Vec<PathBuf>, root: &Path, preferred: Option<PathBuf>) {
    if let Some(dir) = preferred
        && dir.join("node.exe").is_file()
    {
        paths.push(dir);
        return;
    }
    let directory = root.join("bin/node");
    if directory.join("node.exe").is_file() {
        paths.push(directory);
    } else if let Ok(versions) = crate::package::manager::installed_versions("node")
        && let Ok(dir) = crate::package::manager::installed_package_dir(
            "node",
            versions.first().map(String::as_str),
        )
        && dir.join("node.exe").is_file()
    {
        paths.push(dir);
    }
}

fn push_postgresql(paths: &mut Vec<PathBuf>, root: &Path, preferred: Option<PathBuf>) {
    let bases = preferred
        .into_iter()
        .chain([root.join("bin/postgresql")])
        .collect::<Vec<_>>();
    for base in bases {
        for directory in [base.join("bin"), base.join("pgsql/bin"), base.clone()] {
            if directory.join("psql.exe").is_file() || directory.join("postgres.exe").is_file() {
                paths.push(directory);
                return;
            }
        }
    }
}

fn find_executable_dir(root: &Path, executable: &str) -> Option<PathBuf> {
    let mut pending = vec![(root.to_owned(), 0usize)];
    while let Some((directory, depth)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_file()
                && entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(executable)
            {
                return path.parent().map(Path::to_owned);
            }
            if file_type.is_dir() && depth < 4 {
                pending.push((path, depth + 1));
            }
        }
    }
    None
}

pub fn virtual_path_for(
    root: &Path,
    original: &OsStr,
    project: Option<&ProjectProfile>,
) -> OsString {
    let mut paths = runtime_paths_for(root, project);
    for entry in env::split_paths(original) {
        if !paths
            .iter()
            .any(|path| path.eq_ignore_ascii_case_path(&entry))
        {
            paths.push(entry);
        }
    }
    env::join_paths(paths).unwrap_or_else(|_| original.to_owned())
}

trait PathEqIgnoreCase {
    fn eq_ignore_ascii_case_path(&self, other: &Path) -> bool;
}

impl PathEqIgnoreCase for PathBuf {
    fn eq_ignore_ascii_case_path(&self, other: &Path) -> bool {
        self.to_string_lossy()
            .eq_ignore_ascii_case(&other.to_string_lossy())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/terminal_environment.rs"]
mod tests;
