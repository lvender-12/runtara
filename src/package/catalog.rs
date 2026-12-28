use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
};

pub const BASE_URL: &str =
    "https://raw.githubusercontent.com/lvender-12/runtara/main/package/manifests/";
pub const SUPPORTED_SCHEMA: u32 = 1;
static UPDATE_LOCK: LazyLock<tokio::sync::Mutex<()>> =
    LazyLock::new(|| tokio::sync::Mutex::const_new(()));

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogIndex {
    pub schema_version: u32,
    pub catalog_version: String,
    #[serde(default)]
    pub packages: Vec<CatalogEntry>,
    #[serde(default)]
    pub tools: Vec<CatalogEntry>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub id: String,
    pub manifest: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemManifest {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub category: Option<String>,
    pub versions: Vec<VersionRef>,
    pub default_version: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionRef {
    pub version: String,
    pub manifest: String,
    #[serde(default)]
    pub channel: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionManifest {
    pub version: String,
    #[serde(default)]
    pub channel: Option<String>,
    pub download: Download,
    pub platform: Platform,
    pub install: Install,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub environment: BTreeMap<String, String>,
    #[serde(default)]
    pub configuration: serde_json::Value,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Download {
    pub url: String,
    pub sha256: String,
    pub filename: String,
    pub format: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Platform {
    pub operating_system: String,
    pub architecture: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Install {
    pub directory: String,
    #[serde(default)]
    pub entrypoint: Option<String>,
    #[serde(default)]
    pub strip_components: usize,
    #[serde(default)]
    pub method: String,
}
#[derive(Debug, Clone)]
pub struct Catalog {
    pub index: CatalogIndex,
    pub items: BTreeMap<String, ItemManifest>,
    pub versions: BTreeMap<String, VersionManifest>,
}

fn cache_root() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or("LOCALAPPDATA is not set")?;
    Ok(base.join("Runtara").join("manifests"))
}
fn safe_relative(s: &str) -> bool {
    let p = Path::new(s);
    !p.is_absolute() && !p.components().any(|c| !matches!(c, Component::Normal(_)))
}
fn validate_index(i: &CatalogIndex) -> Result<(), String> {
    if i.schema_version != SUPPORTED_SCHEMA {
        return Err(format!(
            "unsupported manifest schema {}; this Runtara supports {}",
            i.schema_version, SUPPORTED_SCHEMA
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for (kind, entries) in [("packages", &i.packages), ("tools", &i.tools)] {
        for e in entries {
            if e.id.is_empty()
                || !e
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                || !safe_relative(&e.manifest)
                || !e.manifest.starts_with(&format!("{kind}/"))
                || !seen.insert(e.id.clone())
            {
                return Err(format!(
                    "invalid or duplicate catalog entry '{}': {}",
                    e.id, e.manifest
                ));
            }
        }
    }
    Ok(())
}
fn validate_item(expected: &str, item: &ItemManifest) -> Result<(), String> {
    if item.id != expected
        || item.name.trim().is_empty()
        || item.description.trim().is_empty()
        || !matches!(item.kind.as_str(), "package" | "tool")
        || item.versions.is_empty()
    {
        return Err(format!("invalid manifest metadata for {expected}"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for v in &item.versions {
        if v.version.trim().is_empty()
            || !safe_relative(&v.manifest)
            || !seen.insert(v.version.clone())
        {
            return Err(format!("invalid version entry in {expected}"));
        }
    }
    if !seen.contains(&item.default_version) {
        return Err(format!("default version missing for {expected}"));
    }
    Ok(())
}
fn validate_version(v: &VersionManifest) -> Result<(), String> {
    let url =
        reqwest::Url::parse(&v.download.url).map_err(|e| format!("invalid download URL: {e}"))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("download URL must be HTTPS without credentials".into());
    }
    if v.download.sha256 != "unverified"
        && (v.download.sha256.len() != 64
            || !v.download.sha256.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("download SHA-256 must contain 64 hexadecimal digits or explicitly be marked unverified".into());
    }
    if !safe_relative(&v.install.directory)
        || v.install.directory.is_empty()
        || !matches!(v.download.format.as_str(), "zip" | "file")
    {
        return Err("unsafe install directory or unsupported archive format".into());
    }
    Ok(())
}
fn parse<T: for<'de> Deserialize<'de>>(bytes: &[u8], label: &str) -> Result<T, String> {
    serde_json::from_slice(bytes).map_err(|e| format!("invalid {label} JSON: {e}"))
}

pub async fn load_cached() -> Result<Catalog, String> {
    let root = cache_root()?;
    load_from(&root).await
}

pub fn load_cached_version(id: &str, version: &str) -> Result<VersionManifest, String> {
    let root = cache_root()?;
    let index_bytes = std::fs::read(root.join("index.json"))
        .map_err(|error| format!("no usable cached catalog: {error}"))?;
    let index: CatalogIndex = parse(&index_bytes, "catalog index")?;
    validate_index(&index)?;
    let entry = index
        .packages
        .iter()
        .chain(&index.tools)
        .find(|entry| entry.id == id)
        .ok_or_else(|| format!("{id} is not listed in the cached catalog"))?;
    let item_bytes = std::fs::read(root.join(&entry.manifest))
        .map_err(|error| format!("cached {id} manifest unavailable: {error}"))?;
    let item: ItemManifest = parse(&item_bytes, "item manifest")?;
    validate_item(id, &item)?;
    let version_ref = item
        .versions
        .iter()
        .find(|entry| entry.version == version)
        .ok_or_else(|| format!("{id} {version} is not listed in its cached manifest"))?;
    let version_bytes = std::fs::read(root.join(&version_ref.manifest))
        .map_err(|error| format!("cached {id} {version} manifest unavailable: {error}"))?;
    let manifest: VersionManifest = parse(&version_bytes, "version manifest")?;
    if manifest.version != version {
        return Err(format!(
            "cached {id} version manifest does not match {version}"
        ));
    }
    validate_version(&manifest)?;
    Ok(manifest)
}

async fn load_from(root: &Path) -> Result<Catalog, String> {
    let data = tokio::fs::read(root.join("index.json"))
        .await
        .map_err(|e| format!("no usable cached catalog: {e}"))?;
    let index: CatalogIndex = parse(&data, "catalog index")?;
    validate_index(&index)?;
    let mut items = BTreeMap::new();
    let mut versions = BTreeMap::new();
    for e in index.packages.iter().chain(&index.tools) {
        let b = tokio::fs::read(root.join(&e.manifest))
            .await
            .map_err(|e| format!("cached {} unavailable: {e}", e))?;
        let item: ItemManifest = parse(&b, "item manifest")?;
        validate_item(&e.id, &item)?;
        for vr in &item.versions {
            let b = tokio::fs::read(root.join(&vr.manifest))
                .await
                .map_err(|e| format!("cached version unavailable: {e}"))?;
            let version: VersionManifest = parse(&b, "version manifest")?;
            if version.version != vr.version {
                return Err("version manifest version mismatch".into());
            }
            validate_version(&version)?;
            versions.insert(format!("{}/{}", e.id, vr.version), version);
        }
        items.insert(e.id.clone(), item);
    }
    Ok(Catalog {
        index,
        items,
        versions,
    })
}
pub async fn update(client: &reqwest::Client) -> Result<Catalog, String> {
    let _guard = UPDATE_LOCK.lock().await;
    let root = cache_root()?;
    let staging = root.with_file_name(format!("manifests-staging-{}", std::process::id()));
    let _ = tokio::fs::remove_dir_all(&staging).await;
    tokio::fs::create_dir_all(&staging)
        .await
        .map_err(|e| e.to_string())?;
    let result = async {
        let index_bytes = fetch(client, &format!("{BASE_URL}index.json")).await?;
        let index: CatalogIndex = parse(&index_bytes, "catalog index")?;
        validate_index(&index)?;
        for e in index.packages.iter().chain(&index.tools) {
            let bytes = fetch(client, &format!("{BASE_URL}{}", e.manifest)).await?;
            let item: ItemManifest = parse(&bytes, "item manifest")?;
            validate_item(&e.id, &item)?;
            write(&staging, &e.manifest, &bytes).await?;
            for vr in &item.versions {
                let bytes = fetch(client, &format!("{BASE_URL}{}", vr.manifest)).await?;
                let v: VersionManifest = parse(&bytes, "version manifest")?;
                if v.version != vr.version {
                    return Err("version manifest version mismatch".into());
                }
                validate_version(&v)?;
                write(&staging, &vr.manifest, &bytes).await?;
            }
        }
        write(&staging, "index.json", &index_bytes).await?;
        load_from(&staging).await
    }
    .await;
    match result {
        Ok(catalog) => {
            let backup = root.with_file_name(format!("manifests-old-{}", std::process::id()));
            let _ = tokio::fs::remove_dir_all(&backup).await;
            if root.exists() {
                tokio::fs::rename(&root, &backup)
                    .await
                    .map_err(|e| format!("could not stage old catalog: {e}"))?;
            }
            if let Err(e) = tokio::fs::rename(&staging, &root).await {
                if backup.exists() {
                    let _ = tokio::fs::rename(&backup, &root).await;
                }
                return Err(format!("could not activate catalog: {e}"));
            }
            let _ = tokio::fs::remove_dir_all(backup).await;
            Ok(catalog)
        }
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(staging).await;
            Err(e)
        }
    }
}
async fn fetch(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("manifest request failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("manifest request failed: {e}"))?;
    response
        .bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| format!("manifest read failed: {e}"))
}
async fn write(root: &Path, relative: &str, bytes: &[u8]) -> Result<(), String> {
    if !safe_relative(relative) {
        return Err("unsafe manifest path".into());
    }
    let path = root.join(relative);
    tokio::fs::create_dir_all(path.parent().ok_or("manifest path has no parent")?)
        .await
        .map_err(|e| e.to_string())?;
    tokio::fs::write(path, bytes)
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "../../tests/unit/package_catalog.rs"]
mod tests;
