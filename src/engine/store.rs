use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use super::model::CategoryId;
use super::safety::home_dir;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub cache_age_days: u32,
    pub temp_age_days: u32,
    pub log_age_days: u32,
    pub include_packages: bool,
    pub smart_select: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            cache_age_days: 14,
            temp_age_days: 7,
            log_age_days: 7,
            include_packages: true,
            smart_select: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub timestamp: i64,
    pub freed: u64,
    pub files: u64,
    pub categories: Vec<(CategoryId, u64)>,
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home_dir().join(fallback))
        .join("saphira-dustoff")
}

fn settings_path() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("settings.json")
}

fn history_path() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join("history.json")
}

fn write_atomic(path: &PathBuf, data: &[u8]) {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, data).is_ok() {
        let _ = fs::rename(&tmp, path);
    }
}

impl Settings {
    pub fn load() -> Self {
        fs::read(settings_path())
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(data) = serde_json::to_vec_pretty(self) {
            write_atomic(&settings_path(), &data);
        }
    }
}

pub fn load_history() -> Vec<HistoryEntry> {
    fs::read(history_path())
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .unwrap_or_default()
}

pub fn save_history(entries: &[HistoryEntry]) {
    let start = entries.len().saturating_sub(200);
    if let Ok(data) = serde_json::to_vec(&entries[start..]) {
        write_atomic(&history_path(), &data);
    }
}
