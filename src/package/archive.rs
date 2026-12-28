use std::{
    fs, io,
    path::{Path, PathBuf},
};

fn extract_zip_with_progress(
    archive_path: &Path,
    destination: &Path,
    strip_components: usize,
    mut on_progress: impl FnMut(usize, usize),
) -> Result<(), String> {
    let archive_file = fs::File::open(archive_path)
        .map_err(|error| format!("could not open archive {}: {error}", archive_path.display()))?;
    let mut archive = zip::ZipArchive::new(archive_file)
        .map_err(|error| format!("could not read ZIP archive: {error}"))?;

    fs::create_dir_all(destination)
        .map_err(|error| format!("could not create {}: {error}", destination.display()))?;

    let total_entries = archive.len();
    for index in 0..total_entries {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("could not read ZIP entry {index}: {error}"))?;
        let entry_path = entry
            .enclosed_name()
            .ok_or_else(|| format!("ZIP entry {index} has an unsafe path"))?;
        let relative_path: PathBuf = entry_path.components().skip(strip_components).collect();
        if relative_path.as_os_str().is_empty() {
            on_progress(index + 1, total_entries);
            continue;
        }

        let output_path = destination.join(&relative_path);
        if !output_path.starts_with(destination) {
            return Err(format!(
                "ZIP entry {:?} escapes the staging directory",
                entry.name()
            ));
        }
        if entry.is_dir() {
            fs::create_dir_all(&output_path).map_err(|error| {
                format!(
                    "could not create directory {}: {error}",
                    output_path.display()
                )
            })?;
            on_progress(index + 1, total_entries);
            continue;
        }

        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                format!("could not create directory {}: {error}", parent.display())
            })?;
        }
        let mut output_file = fs::File::create(&output_path)
            .map_err(|error| format!("could not create {}: {error}", output_path.display()))?;
        io::copy(&mut entry, &mut output_file)
            .map_err(|error| format!("could not extract {}: {error}", output_path.display()))?;
        on_progress(index + 1, total_entries);
    }

    Ok(())
}

pub fn extract_zip_staged(
    archive_path: &Path,
    staging: &Path,
    strip_components: usize,
    on_progress: impl FnMut(usize, usize),
) -> Result<(), String> {
    match extract_zip_with_progress(archive_path, staging, strip_components, on_progress) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_dir_all(staging);
            Err(error)
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/package_archive.rs"]
mod tests;
