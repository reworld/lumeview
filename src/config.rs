use crate::folder::{MediaFilter, SortBy};
use crate::folder_tree::FolderSortBy;
use crate::i18n::{UiLanguage, tr};
use crate::reader_mode::{ReadingDirection, ReadingMode};
use crate::theme::{CheckerMode, ThemeMode};
use crate::viewport::ZoomMode;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, mpsc};

static SAVE_COUNTER: AtomicU64 = AtomicU64::new(0);

enum SaverMsg {
    Write(PathBuf, Vec<u8>),
    Flush(mpsc::Sender<()>),
}

static CONFIG_SAVER: LazyLock<mpsc::Sender<SaverMsg>> = LazyLock::new(|| {
    let (tx, rx) = mpsc::channel::<SaverMsg>();
    let _ = std::thread::Builder::new()
        .name("lumeview-cfg-save".into())
        .spawn(move || {
            let mut batch: Vec<(PathBuf, Vec<u8>)> = Vec::new();
            let mut flushes: Vec<mpsc::Sender<()>> = Vec::new();
            let push_write =
                |batch: &mut Vec<(PathBuf, Vec<u8>)>, path: PathBuf, bytes: Vec<u8>| {
                    if let Some(slot) = batch.iter_mut().find(|(p, _)| *p == path) {
                        slot.1 = bytes;
                    } else {
                        batch.push((path, bytes));
                    }
                };
            while let Ok(first) = rx.recv() {
                match first {
                    SaverMsg::Write(p, b) => push_write(&mut batch, p, b),
                    SaverMsg::Flush(ack) => flushes.push(ack),
                }
                // Coalesce bursty UI toggle saves per path while preserving Flush barriers.
                while let Ok(next) = rx.try_recv() {
                    match next {
                        SaverMsg::Write(p, b) => push_write(&mut batch, p, b),
                        SaverMsg::Flush(ack) => flushes.push(ack),
                    }
                }
                for (path, bytes) in batch.drain(..) {
                    let _ = write_file_atomic(&path, &bytes);
                }
                for ack in flushes.drain(..) {
                    let _ = ack.send(());
                }
            }
        });
    tx
});

/// Blocks briefly until all queued asynchronous config/favorites writes are safely flushed to disk.
pub fn flush_config_saver() {
    let (ack_tx, ack_rx) = mpsc::channel();
    if CONFIG_SAVER.send(SaverMsg::Flush(ack_tx)).is_ok() {
        let _ = ack_rx.recv_timeout(std::time::Duration::from_secs(2));
    }
}

fn backup_corrupt_json_file(path: &Path) {
    if let Ok(meta) = fs::metadata(path)
        && meta.len() > 0
    {
        let bak = path.with_extension("json.corrupt.bak");
        let _ = fs::copy(path, bak);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VideoEnginePreference {
    /// Prefer dynamic `libmpv-2.dll` (D3D11VA + audio + native HDR) when available,
    /// falling back seamlessly to the enhanced FFmpeg backend.
    #[default]
    Auto,
    /// Always use the built-in FFmpeg rawvideo pipe backend.
    FfmpegOnly,
}

impl VideoEnginePreference {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => tr("自动（优先 libmpv）", "Auto (Prefer libmpv)"),
            Self::FfmpegOnly => tr("仅使用 FFmpeg", "FFmpeg Only"),
        }
    }
}

/// Controls `libmpv`'s `target-colorspace-hint-mode` when HDR passthrough or RTX Video HDR is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VideoHdrHintMode {
    /// Map HDR peak luminance to DXGI-reported monitor luminance (accurate, avoids clipping).
    #[default]
    Target,
    /// Pass the source video's HDR metadata straight to the display firmware for tone-mapping.
    Source,
}

impl VideoHdrHintMode {
    pub fn mpv_value(self) -> &'static str {
        match self {
            Self::Target => "target",
            Self::Source => "source",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Target => tr("精准映射 (target)", "Target Mapped (target)"),
            Self::Source => tr("原片直出 (source)", "Source Passthrough (source)"),
        }
    }
}

/// Optional `libmpv` D3D11 super-resolution mode (persisted once enabled by the user).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VideoSuperResMode {
    #[default]
    Off,
    /// NVIDIA RTX Video Super Resolution (`d3d11vpp=scale=2:scaling-mode=nvidia`).
    RtxVsr2x,
}

/// Optional `libmpv` frame smoothing / interpolation mode (persisted once enabled by the user).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VideoInterpMode {
    #[default]
    Off,
    /// `libmpv` native temporal resampling (`video-sync=display-resample` + `interpolation=yes`).
    DisplayResample,
    /// `libplacebo` motion-compensated interpolation (`interpolation=motion` + `motion-algo=gather`).
    PlaceboMotion,
}

impl VideoInterpMode {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Off => tr("关", "Off"),
            Self::DisplayResample => tr("平滑", "Smooth"),
            Self::PlaceboMotion => tr("运动", "Motion"),
        }
    }
}

/// Returns the per-user managed optional components root (`%LOCALAPPDATA%\LumeView\components`).
pub fn managed_components_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("LumeView").join("components"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub language: UiLanguage,
    pub theme: ThemeMode,
    pub checker: CheckerMode,
    pub zoom_mode: ZoomMode,
    pub lock_zoom: bool,
    pub show_gallery: bool,
    pub show_folder_tree: bool,
    pub folder_tree_width: f32,
    pub folder_tree_sort_by: FolderSortBy,
    pub folder_tree_sort_desc: bool,
    pub show_inspector: bool,
    pub show_toolbar: bool,
    pub start_minimal: bool,
    pub ui_animations: bool,
    pub slideshow_interval_secs: f32,
    pub sort_by: SortBy,
    pub sort_desc: bool,
    pub media_filter: MediaFilter,
    pub show_raw: bool,
    pub pair_raw_jpg: bool,
    pub wrap_around: bool,
    pub window_width: f32,
    pub window_height: f32,
    pub window_maximized: bool,
    pub max_cache_mb: usize,
    pub prefetch_ahead: usize,
    pub prefetch_behind: usize,
    pub video_loop: bool,
    /// Defaults to `true` because the lightweight FFmpeg backend is video-only;
    /// when `libmpv` is active this controls real audio muting.
    pub video_muted: bool,
    pub video_volume: u8,
    pub video_engine: VideoEnginePreference,
    pub video_hwdec: bool,
    pub video_hdr_passthrough: bool,
    pub video_hdr_hint_mode: VideoHdrHintMode,
    pub video_sr_mode: VideoSuperResMode,
    pub video_rtx_hdr: bool,
    pub video_interp_mode: VideoInterpMode,
    pub compare_gap: f32,
    pub ffmpeg_path: Option<String>,
    pub mpv_path: Option<String>,
    pub ytdlp_path: Option<String>,
    pub file_assoc_include_raw: bool,
    pub file_assoc_include_video: bool,
    pub file_assoc_scope: crate::file_assoc::FileAssocScope,
    pub quick_archive_dirs: Vec<String>,
    pub quick_archive_move: bool,
    pub recent_dirs: Vec<String>,
    pub keybindings: BTreeMap<String, String>,
    pub reading_mode: ReadingMode,
    pub reading_direction: ReadingDirection,
    pub reader_cover_single: bool,
    pub reader_wide_solo: bool,
    pub reader_flow_width_pct: u8,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language: UiLanguage::Auto,
            theme: ThemeMode::Dark,
            checker: CheckerMode::Dark,
            zoom_mode: ZoomMode::AutoFit,
            lock_zoom: false,
            show_gallery: true,
            show_folder_tree: true,
            folder_tree_width: 240.0,
            folder_tree_sort_by: FolderSortBy::Name,
            folder_tree_sort_desc: false,
            show_inspector: false,
            show_toolbar: true,
            start_minimal: true,
            ui_animations: true,
            slideshow_interval_secs: 3.0,
            sort_by: SortBy::Name,
            sort_desc: false,
            media_filter: MediaFilter::All,
            show_raw: false,
            pair_raw_jpg: true,
            wrap_around: true,
            window_width: 1280.0,
            window_height: 820.0,
            window_maximized: false,
            max_cache_mb: 512,
            prefetch_ahead: 5,
            prefetch_behind: 2,
            video_loop: true,
            video_muted: true,
            video_volume: 80,
            video_engine: VideoEnginePreference::Auto,
            video_hwdec: true,
            video_hdr_passthrough: true,
            video_hdr_hint_mode: VideoHdrHintMode::Target,
            video_sr_mode: VideoSuperResMode::Off,
            video_rtx_hdr: false,
            video_interp_mode: VideoInterpMode::Off,
            compare_gap: 8.0,
            ffmpeg_path: None,
            mpv_path: None,
            ytdlp_path: None,
            file_assoc_include_raw: true,
            file_assoc_include_video: false,
            file_assoc_scope: crate::file_assoc::FileAssocScope::Common,
            quick_archive_dirs: Vec::new(),
            quick_archive_move: false,
            recent_dirs: Vec::new(),
            keybindings: BTreeMap::new(),
            reading_mode: ReadingMode::Single,
            reading_direction: ReadingDirection::Ltr,
            reader_cover_single: true,
            reader_wide_solo: true,
            reader_flow_width_pct: 82,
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

    pub fn sanitize(&mut self) {
        let d = Self::default();
        self.slideshow_interval_secs = sanitize_f32(
            self.slideshow_interval_secs,
            0.5,
            60.0,
            d.slideshow_interval_secs,
        );
        self.window_width = sanitize_f32(self.window_width, 360.0, 3840.0, d.window_width);
        self.window_height = sanitize_f32(self.window_height, 420.0, 2160.0, d.window_height);
        self.max_cache_mb = self.max_cache_mb.clamp(64, 8192);
        self.prefetch_ahead = self.prefetch_ahead.clamp(0, 16);
        self.prefetch_behind = self.prefetch_behind.clamp(0, 8);
        self.video_volume = self.video_volume.min(100);
        self.compare_gap = sanitize_f32(self.compare_gap, 0.0, 64.0, d.compare_gap);
        self.folder_tree_width =
            sanitize_f32(self.folder_tree_width, 160.0, 520.0, d.folder_tree_width);
        self.quick_archive_dirs.retain(|s| !s.trim().is_empty());
        self.quick_archive_dirs.truncate(9);
        self.recent_dirs.retain(|s| !s.trim().is_empty());
        self.recent_dirs.truncate(5);
        crate::app::keymap::sanitize_overrides(&mut self.keybindings);
        self.reader_flow_width_pct = self.reader_flow_width_pct.clamp(50, 100);
    }

    /// Records a recently opened directory at the front of the local history list (max 5).
    pub fn record_recent_dir(&mut self, dir: &Path) -> bool {
        let s = dir.to_string_lossy().into_owned();
        if s.trim().is_empty() {
            return false;
        }
        if self
            .recent_dirs
            .first()
            .is_some_and(|first| first.eq_ignore_ascii_case(&s))
        {
            return false;
        }
        self.recent_dirs.retain(|d| !d.eq_ignore_ascii_case(&s));
        self.recent_dirs.insert(0, s);
        self.recent_dirs.truncate(5);
        true
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(content) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut cfg: Self = match serde_json::from_str(&content) {
            Ok(c) => c,
            Err(_) => {
                backup_corrupt_json_file(&path);
                Self::default()
            }
        };
        cfg.sanitize();
        cfg
    }

    /// Queues an atomic config write on a dedicated coalescing background thread so UI toggles
    /// never block on NTFS/Defender file I/O.
    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = CONFIG_SAVER.send(SaverMsg::Write(path, json.into_bytes()));
        }
    }

    /// Writes config synchronously via the ordered saver barrier (used on window close / Drop)
    /// so it never races an earlier queued background snapshot on NTFS rename.
    pub fn save_sync(&self) {
        self.save();
        flush_config_saver();
    }
}

pub fn favorites_path() -> Option<PathBuf> {
    AppConfig::config_path().and_then(|p| p.parent().map(|d| d.join("favorites.json")))
}

pub fn load_favorites() -> HashSet<String> {
    let Some(path) = favorites_path() else {
        return HashSet::new();
    };
    let Ok(content) = fs::read_to_string(&path) else {
        return HashSet::new();
    };
    let list: Vec<String> = match serde_json::from_str(&content) {
        Ok(v) => v,
        Err(_) => {
            backup_corrupt_json_file(&path);
            Vec::new()
        }
    };
    list.into_iter().collect()
}

pub fn save_favorites(favs: &HashSet<String>) {
    let Some(path) = favorites_path() else {
        return;
    };
    let mut list: Vec<&str> = favs.iter().map(String::as_str).collect();
    list.sort_unstable();
    if let Ok(json) = serde_json::to_string_pretty(&list) {
        let _ = CONFIG_SAVER.send(SaverMsg::Write(path, json.into_bytes()));
    }
}

fn sanitize_f32(val: f32, min: f32, max: f32, default: f32) -> f32 {
    if val.is_finite() {
        val.clamp(min, max)
    } else {
        default
    }
}

fn write_file_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let seq = SAVE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("config.json");
    let tmp_path = parent.join(format!("{file_name}.{}.{seq}.tmp", std::process::id()));

    let write_result = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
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
            "prefetch_behind": 2,
            "liquid_glass": true
        }"#;

        let cfg: AppConfig = serde_json::from_str(legacy_json).expect("legacy json should load");
        assert_eq!(cfg.theme, ThemeMode::Oled);
        assert_eq!(cfg.checker, CheckerMode::Light);
        assert_eq!(cfg.zoom_mode, ZoomMode::ActualSize);
        assert!(cfg.lock_zoom);
        assert!(!cfg.show_gallery);
        assert!(cfg.show_folder_tree);
        assert_eq!(cfg.folder_tree_width, 240.0);
        assert!(cfg.show_inspector);
        assert!(!cfg.show_toolbar);
        assert_eq!(cfg.max_cache_mb, 256);

        // Newly added fields default cleanly when missing from older configs.
        assert!(cfg.pair_raw_jpg);
        assert!(cfg.ui_animations);
        assert!(!cfg.window_maximized);
        assert!(cfg.file_assoc_include_raw);
        assert!(!cfg.file_assoc_include_video);
        assert!(cfg.quick_archive_dirs.is_empty());
        assert!(!cfg.quick_archive_move);
        assert!(cfg.video_loop);
        assert!(cfg.video_muted);
        assert_eq!(cfg.video_sr_mode, VideoSuperResMode::Off);
        assert_eq!(cfg.video_hdr_hint_mode, VideoHdrHintMode::Target);
        assert!(!cfg.video_rtx_hdr);
        assert_eq!(cfg.video_interp_mode, VideoInterpMode::Off);
        assert_eq!(cfg.compare_gap, 8.0);
        assert_eq!(cfg.ffmpeg_path, None);
    }

    #[test]
    fn empty_json_and_round_trip_preserve_new_fields() {
        let empty: AppConfig = serde_json::from_str("{}").expect("empty json should load");
        assert!(empty.pair_raw_jpg);
        assert!(!empty.window_maximized);
        assert!(empty.video_loop);
        assert!(empty.video_muted);
        assert_eq!(empty.compare_gap, 8.0);
        assert_eq!(empty.ffmpeg_path, None);

        let custom = AppConfig {
            pair_raw_jpg: false,
            window_maximized: true,
            file_assoc_include_raw: false,
            file_assoc_include_video: true,
            quick_archive_dirs: vec![r"D:\Picked".to_string()],
            quick_archive_move: true,
            video_loop: false,
            video_muted: false,
            video_hdr_hint_mode: VideoHdrHintMode::Source,
            video_sr_mode: VideoSuperResMode::RtxVsr2x,
            video_rtx_hdr: true,
            video_interp_mode: VideoInterpMode::PlaceboMotion,
            ui_animations: false,
            compare_gap: 12.5,
            ffmpeg_path: Some(r"C:\tools\ffmpeg.exe".to_string()),
            ..AppConfig::default()
        };
        let json = serde_json::to_string(&custom).expect("serialize config");
        let decoded: AppConfig = serde_json::from_str(&json).expect("deserialize round-trip");
        assert!(!decoded.pair_raw_jpg);
        assert!(decoded.window_maximized);
        assert!(!decoded.file_assoc_include_raw);
        assert!(decoded.file_assoc_include_video);
        assert_eq!(decoded.quick_archive_dirs, vec![r"D:\Picked".to_string()]);
        assert!(decoded.quick_archive_move);
        assert!(!decoded.video_loop);
        assert!(!decoded.video_muted);
        assert_eq!(decoded.video_hdr_hint_mode, VideoHdrHintMode::Source);
        assert_eq!(decoded.video_sr_mode, VideoSuperResMode::RtxVsr2x);
        assert!(decoded.video_rtx_hdr);
        assert_eq!(decoded.video_interp_mode, VideoInterpMode::PlaceboMotion);
        assert!(!decoded.ui_animations);
        assert_eq!(decoded.compare_gap, 12.5);
        assert_eq!(decoded.ffmpeg_path.as_deref(), Some(r"C:\tools\ffmpeg.exe"));
        assert!(decoded.start_minimal);

        let enhanced_cfg = AppConfig {
            start_minimal: false,
            ..AppConfig::default()
        };
        let round =
            serde_json::from_str::<AppConfig>(&serde_json::to_string(&enhanced_cfg).unwrap())
                .unwrap();
        assert!(!round.start_minimal);
    }

    #[test]
    fn recent_dirs_deduplicates_and_caps_at_five() {
        let mut cfg = AppConfig::default();
        for i in 1..=6 {
            assert!(cfg.record_recent_dir(Path::new(&format!(r"C:\photos\dir{i}"))));
        }
        assert_eq!(cfg.recent_dirs.len(), 5);
        assert_eq!(cfg.recent_dirs[0], r"C:\photos\dir6");
        // Re-opening current top is a no-op.
        assert!(!cfg.record_recent_dir(Path::new(r"c:\photos\dir6")));
        // Re-opening an older entry promotes it to front without duplicating.
        assert!(cfg.record_recent_dir(Path::new(r"C:\photos\dir3")));
        assert_eq!(cfg.recent_dirs[0], r"C:\photos\dir3");
        assert_eq!(cfg.recent_dirs.len(), 5);
    }

    #[test]
    fn sanitize_clamps_bounds_and_replaces_non_finite_values() {
        let defaults = AppConfig::default();
        let mut bad = AppConfig {
            slideshow_interval_secs: f32::NAN,
            window_width: f32::INFINITY,
            window_height: f32::NEG_INFINITY,
            max_cache_mb: 0,
            prefetch_ahead: 99,
            prefetch_behind: 42,
            compare_gap: f32::NAN,
            quick_archive_dirs: (0..12).map(|i| format!("dir_{i}")).collect(),
            ..AppConfig::default()
        };
        bad.sanitize();
        assert_eq!(
            bad.slideshow_interval_secs,
            defaults.slideshow_interval_secs
        );
        assert_eq!(bad.window_width, defaults.window_width);
        assert_eq!(bad.window_height, defaults.window_height);
        assert_eq!(bad.max_cache_mb, 64);
        assert_eq!(bad.prefetch_ahead, 16);
        assert_eq!(bad.prefetch_behind, 8);
        assert_eq!(bad.compare_gap, defaults.compare_gap);
        assert_eq!(bad.quick_archive_dirs.len(), 9);

        let mut out_of_range = AppConfig {
            slideshow_interval_secs: -2.0,
            window_width: 100.0,
            window_height: 9999.0,
            max_cache_mb: 100_000,
            compare_gap: -5.0,
            ..AppConfig::default()
        };
        out_of_range.sanitize();
        assert_eq!(out_of_range.slideshow_interval_secs, 0.5);
        assert_eq!(out_of_range.window_width, 360.0);
        assert_eq!(out_of_range.window_height, 2160.0);
        assert_eq!(out_of_range.max_cache_mb, 8192);
        assert_eq!(out_of_range.compare_gap, 0.0);

        let mut high = AppConfig {
            slideshow_interval_secs: f32::INFINITY,
            compare_gap: 128.0,
            window_width: 5000.0,
            window_height: 100.0,
            ..AppConfig::default()
        };
        high.sanitize();
        assert_eq!(
            high.slideshow_interval_secs,
            defaults.slideshow_interval_secs
        );
        assert_eq!(high.compare_gap, 64.0);
        assert_eq!(high.window_width, 3840.0);
        assert_eq!(high.window_height, 420.0);
    }

    #[test]
    fn write_file_atomic_creates_and_replaces_existing_file() {
        let dir = std::env::temp_dir().join(format!(
            "lumeview-config-atomic-{}-{}",
            std::process::id(),
            SAVE_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let path = dir.join("config.json");
        write_file_atomic(&path, br#"{"theme":"Dark"}"#).expect("initial atomic write");
        assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"theme":"Dark"}"#);

        write_file_atomic(&path, br#"{"theme":"Light"}"#).expect("overwrite atomic write");
        assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"theme":"Light"}"#);

        let names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.file_name()))
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("config.json")]);
        let _ = fs::remove_dir_all(&dir);
    }
}
