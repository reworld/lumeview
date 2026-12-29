use crate::folder::SortBy;
use crate::theme::{CheckerMode, ThemeMode};
use crate::viewport::ZoomMode;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme: ThemeMode,
    pub checker: CheckerMode,
    pub zoom_mode: ZoomMode,
    pub lock_zoom: bool,
    pub show_gallery: bool,
    pub show_inspector: bool,
    pub show_toolbar: bool,
    pub slideshow_interval_secs: f32,
    pub sort_by: SortBy,
    pub sort_desc: bool,
    pub wrap_around: bool,
    pub window_width: f32,
    pub window_height: f32,
    pub max_cache_mb: usize,
    pub prefetch_ahead: usize,
    pub prefetch_behind: usize,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            checker: CheckerMode::Dark,
            zoom_mode: ZoomMode::AutoFit,
            lock_zoom: false,
            show_gallery: true,
            show_inspector: false,
            show_toolbar: true,
            slideshow_interval_secs: 3.0,
            sort_by: SortBy::Name,
            sort_desc: false,
            wrap_around: true,
            window_width: 1280.0,
            window_height: 820.0,
            max_cache_mb: 512,
            prefetch_ahead: 3,
            prefetch_behind: 1,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        let base = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("LumeView").join("config.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(content) = fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&content).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(&path, json);
        }
    }
}
