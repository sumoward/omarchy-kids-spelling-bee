use crate::model::{AppState, ProfileStats, Settings, STATE_SCHEMA_VERSION};
use crate::starter_packs::builtin_starter_packs;
use chrono::Utc;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

pub fn default_state_path() -> PathBuf {
    if let Ok(override_path) = std::env::var("OMARCHY_SPELLING_BEE_STATE") {
        if !override_path.trim().is_empty() {
            return PathBuf::from(override_path);
        }
    }
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("omarchy-kids-spelling-bee").join("state.json")
}

pub fn load_or_init(path: &Path) -> Result<AppState, StorageError> {
    if path.is_file() {
        let raw = fs::read_to_string(path)?;
        let mut state: AppState = serde_json::from_str(&raw)?;
        state.normalize_today(Utc::now().date_naive());
        return Ok(state);
    }

    let now = Utc::now();
    let mut state = AppState {
        schema_version: STATE_SCHEMA_VERSION,
        parent_pin_hash: None,
        lists: builtin_starter_packs(now),
        progress: BTreeMap::new(),
        stats: ProfileStats::default(),
        settings: Settings::default(),
    };
    state.normalize_today(now.date_naive());
    save_atomic(path, &state)?;
    Ok(state)
}

pub fn save_atomic(path: &Path, state: &AppState) -> Result<(), StorageError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_path = path.with_extension("json.tmp");
    let serialized = serde_json::to_string_pretty(state)?;
    fs::write(&tmp_path, serialized)?;
    fs::rename(&tmp_path, path)?;
    Ok(())
}
