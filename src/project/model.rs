use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const PROJECT_SCHEMA_VERSION: u32 = 1;
pub const SETUP_EXPORT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ProjectStore {
    pub schema_version: u32,
    pub active_project_id: Option<String>,
    pub projects: Vec<ProjectProfile>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProjectProfile {
    pub id: String,
    pub name: String,
    pub root: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub runtimes: BTreeMap<String, String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub use_dotenv: bool,
    #[serde(default)]
    pub web: ProjectWebConfig,
    #[serde(default)]
    pub php: ProjectPhpConfig,
    #[serde(default)]
    pub domain: Option<String>,
}

fn default_true() -> bool {
    true
}

impl ProjectProfile {
    pub fn new(name: impl Into<String>, root: impl Into<String>) -> Self {
        let now = utc_now();
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            root: root.into(),
            created_at: now.clone(),
            updated_at: now,
            runtimes: BTreeMap::new(),
            env: BTreeMap::new(),
            use_dotenv: true,
            web: ProjectWebConfig::default(),
            php: ProjectPhpConfig::default(),
            domain: None,
        }
    }

    pub fn runtime(&self, package: &str) -> Option<&str> {
        self.runtimes.get(package).map(String::as_str)
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ProjectWebConfig {
    pub document_root: Option<String>,
    pub port: Option<u16>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ProjectPhpConfig {
    pub ini_path: Option<String>,
    pub memory_limit: Option<String>,
    pub upload_max_filesize: Option<String>,
    pub post_max_size: Option<String>,
    #[serde(default)]
    pub extensions: Vec<String>,
}

pub fn utc_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = secs / 86_400;
    let time = secs % 86_400;
    let hours = time / 3_600;
    let minutes = (time % 3_600) / 60;
    let seconds = time % 60;
    let (year, month, day) = civil_from_days(days as i64);
    format!("{year:04}-{month:02}-{day:02}T{hours:02}:{minutes:02}:{seconds:02}Z")
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m as u32, d as u32)
}
