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
    pub liquid_glass: bool,
    pub video_loop: bool,
    /// Defaults to `true` because the lightweight video backend currently runs
    /// muted without audio-track playback dependencies.
    pub video_muted: bool,
    pub compare_gap: f32,
    pub ffmpeg_path: Option<String>,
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
            liquid_glass: true,
            video_loop: true,
            video_muted: true,
            compare_gap: 8.0,
            ffmpeg_path: None,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_json_deserializes_with_new_field_defaults() {
        let legacy_json = r#"{
            "theme": "Oled",
            "checker": "Light",
            "zoom_mode": "ActualSize",
            "lock_zoom": true,
            "show_gallery": false,
            "show_inspector": true,
            "show_toolbar": false,
            "slideshow_interval_secs": 5.5,
            "sort_by": "Size",
            "sort_desc": true,
            "wrap_around": false,
            "window_width": 1600.0,
            "window_height": 900.0,
            "max_cache_mb": 256,
            "prefetch_ahead": 5,
            "prefetch_behind": 2
        }"#;

        let cfg: AppConfig = serde_json::from_str(legacy_json).expect("legacy json should load");
        assert_eq!(cfg.theme, ThemeMode::Oled);
        assert_eq!(cfg.checker, CheckerMode::Light);
        assert_eq!(cfg.zoom_mode, ZoomMode::ActualSize);
        assert!(cfg.lock_zoom);
        assert!(!cfg.show_gallery);
        assert!(cfg.show_inspector);
        assert!(!cfg.show_toolbar);
        assert_eq!(cfg.max_cache_mb, 256);

        // Newly added fields default cleanly when missing from older configs.
        assert!(cfg.liquid_glass);
        assert!(cfg.video_loop);
        assert!(cfg.video_muted);
        assert_eq!(cfg.compare_gap, 8.0);
        assert_eq!(cfg.ffmpeg_path, None);
    }

    #[test]
    fn empty_json_and_round_trip_preserve_new_fields() {
        let empty: AppConfig = serde_json::from_str("{}").expect("empty json should load");
        assert!(empty.liquid_glass);
        assert!(empty.video_loop);
        assert!(empty.video_muted);
        assert_eq!(empty.compare_gap, 8.0);
        assert_eq!(empty.ffmpeg_path, None);

        let custom = AppConfig {
            liquid_glass: false,
            video_loop: false,
            video_muted: false,
            compare_gap: 12.5,
            ffmpeg_path: Some(r"C:\tools\ffmpeg.exe".to_string()),
            ..AppConfig::default()
        };
        let json = serde_json::to_string(&custom).expect("serialize config");
        let decoded: AppConfig = serde_json::from_str(&json).expect("deserialize round-trip");
        assert!(!decoded.liquid_glass);
        assert!(!decoded.video_loop);
        assert!(!decoded.video_muted);
        assert_eq!(decoded.compare_gap, 12.5);
        assert_eq!(decoded.ffmpeg_path.as_deref(), Some(r"C:\tools\ffmpeg.exe"));
    }
}
