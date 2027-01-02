use crate::cache::ImageCacheManager;
use crate::compare::{
    CompareLayout, CompareLayoutMode, CompareSelection, CompareSyncedTileRect, CompareViewMode,
    CompareViewport, MAX_COMPARE_ZOOM, MIN_COMPARE_ZOOM, recommended_video_max_dim,
};
use crate::config::{
    AppConfig, VideoEnginePreference, VideoHdrHintMode, VideoInterpMode, VideoSuperResMode,
    load_favorites, save_favorites,
};
use crate::culling::{rename_media_with_companion, transfer_files_to_dir, write_xmp_rating};
use crate::decoder::{
    DecodedImage, MAX_DISPLAY_DIM, ViewTransform, apply_view_transform, decode_full,
    encode_frame_to_png_bytes, rgb_to_hsl, sample_bgra_frame, save_frame_to_path,
};
use crate::file_assoc;
use crate::folder::{
    ImageEntry, MediaFilter, SortBy, attach_raw_companions, fav_key_for_path,
    filter_and_sort_entries, is_loopback_stream_url, is_stream_url, is_supported_media,
    is_supported_raw, is_supported_video, make_entry, normalize_stream_url, scan_directory,
    sort_entries, summarize_extensions,
};
use crate::folder_tree::{FolderSortBy, FolderTreeState};
use crate::i18n::{is_en, tr};
use crate::mpv::{
    MpvEnhanceStatus, MpvOpenOptions, MpvPlayer, MpvTrack, MpvTrackKind, extract_window_hwnd,
    find_libmpv, find_ytdlp,
};
use crate::theme::Palette;
use crate::updater::{
    AppReleaseInfo, ComponentKind, ComponentReleaseInfo, LocalComponentStatus, StagedAppUpdate,
    TransferPhase, TransferProgress, check_app_release, check_ffmpeg_release, check_mpv_release,
    check_ytdlp_release, download_and_stage_app_update, install_component, launch_staged_update,
    open_external_target, probe_local_components, read_component_manifest,
    remove_managed_component,
};
use crate::video::{
    VideoMeta, VideoPlayer, VideoTools, find_video_tools, missing_video_tools_message,
};
use crate::viewport::{Viewport, ZoomMode};
use gpui::{
    Bounds, ClipboardItem, Context, EntityInputHandler, ExternalPaths, FocusHandle, Image,
    ImageFormat, IntoElement, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PathPromptOptions, Pixels, Point, Render, RenderImage, ScrollDelta, ScrollEvent,
    UTF16Selection, UniformListScrollHandle, Window, point, px, size,
};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::time::{Duration, Instant};

const VIDEO_SPEED_STEPS: &[f64] = &[0.5, 1.0, 1.5, 2.0];
const MAX_COMPARE_ITEMS: usize = 16;

mod browser;
mod culling_tree;
mod gallery_compare;
mod input;
pub mod keymap;
mod playback;
mod settings_updater;
mod viewer_actions;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Shortcuts,
    FileAssoc,
    VideoComponents,
    AboutUpdate,
}

/// Unified single-viewport video player backed by either native `libmpv-2.dll` (D3D11VA + audio +
/// HDR passthrough) or the built-in enhanced `FFmpeg` pipe fallback.
pub enum ActiveVideoPlayer {
    Mpv(Box<MpvPlayer>),
    Ffmpeg(Box<VideoPlayer>),
}

impl ActiveVideoPlayer {
    pub fn is_mpv(&self) -> bool {
        matches!(self, Self::Mpv(_))
    }

    pub fn supports_audio(&self) -> bool {
        matches!(self, Self::Mpv(_))
    }

    pub fn meta(&self) -> &VideoMeta {
        match self {
            Self::Mpv(p) => p.meta(),
            Self::Ffmpeg(p) => p.meta(),
        }
    }

    pub fn position(&self) -> Duration {
        match self {
            Self::Mpv(p) => p.position(),
            Self::Ffmpeg(p) => p.position(),
        }
    }

    pub fn duration(&self) -> Duration {
        match self {
            Self::Mpv(p) => p.duration(),
            Self::Ffmpeg(p) => p.duration(),
        }
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::Mpv(p) => p.path(),
            Self::Ffmpeg(p) => p.path(),
        }
    }

    pub fn is_playing(&self) -> bool {
        match self {
            Self::Mpv(p) => p.is_playing(),
            Self::Ffmpeg(p) => p.is_playing(),
        }
    }

    pub fn is_ended(&self) -> bool {
        match self {
            Self::Mpv(p) => p.is_ended(),
            Self::Ffmpeg(p) => p.is_ended(),
        }
    }

    pub fn play(&mut self) {
        match self {
            Self::Mpv(p) => p.play(),
            Self::Ffmpeg(p) => p.play(),
        }
    }

    pub fn pause(&mut self) {
        match self {
            Self::Mpv(p) => p.pause(),
            Self::Ffmpeg(p) => p.pause(),
        }
    }

    pub fn toggle_play(&mut self) -> bool {
        match self {
            Self::Mpv(p) => p.toggle_play(),
            Self::Ffmpeg(p) => p.toggle_play(),
        }
    }

    pub fn seek(&mut self, pos: Duration) {
        match self {
            Self::Mpv(p) => p.seek(pos),
            Self::Ffmpeg(p) => p.seek(pos),
        }
    }

    pub fn step_frame(&mut self, delta: i32) {
        match self {
            Self::Mpv(p) => p.step_frame(delta),
            Self::Ffmpeg(p) => p.step_frame(delta),
        }
    }

    pub fn set_speed(&mut self, speed: f64) {
        match self {
            Self::Mpv(p) => p.set_speed(speed),
            Self::Ffmpeg(p) => p.set_speed(speed),
        }
    }

    pub fn set_looping(&mut self, looping: bool) {
        match self {
            Self::Mpv(p) => p.set_looping(looping),
            Self::Ffmpeg(p) => p.set_looping(looping),
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        if let Self::Mpv(p) = self {
            p.set_muted(muted);
        }
    }

    pub fn is_muted(&self) -> bool {
        match self {
            Self::Mpv(p) => p.is_muted(),
            Self::Ffmpeg(_) => true,
        }
    }

    pub fn set_volume(&mut self, vol: u8) {
        if let Self::Mpv(p) = self {
            p.set_volume(vol);
        }
    }

    pub fn list_tracks(&self) -> Vec<MpvTrack> {
        match self {
            Self::Mpv(p) => p.list_tracks(),
            Self::Ffmpeg(_) => Vec::new(),
        }
    }

    pub fn set_audio_track(&mut self, aid: i64) -> bool {
        match self {
            Self::Mpv(p) => p.set_audio_track(aid),
            Self::Ffmpeg(_) => false,
        }
    }

    pub fn set_sub_track(&mut self, sid: Option<i64>) -> bool {
        match self {
            Self::Mpv(p) => p.set_sub_track(sid),
            Self::Ffmpeg(_) => false,
        }
    }

    pub fn add_external_subtitle(&mut self, path: &Path) -> anyhow::Result<()> {
        match self {
            Self::Mpv(p) => p.add_external_subtitle(path),
            Self::Ffmpeg(_) => Err(anyhow::anyhow!(
                "{}",
                tr(
                    "当前处于 FFmpeg 兜底模式，请启用 libmpv 加载字幕",
                    "Currently in FFmpeg fallback mode; enable libmpv to load subtitles",
                )
            )),
        }
    }

    pub fn ab_loop_state(&self) -> (Option<f64>, Option<f64>) {
        match self {
            Self::Mpv(p) => p.ab_loop_state(),
            Self::Ffmpeg(_) => (None, None),
        }
    }

    pub fn ab_loop_step(&mut self) -> Option<String> {
        match self {
            Self::Mpv(p) => Some(p.ab_loop_step()),
            Self::Ffmpeg(_) => None,
        }
    }

    pub fn set_image_lut(&mut self, path: Option<&Path>) -> bool {
        match self {
            Self::Mpv(p) => p.set_image_lut(path),
            Self::Ffmpeg(_) => false,
        }
    }

    pub fn image_lut_active(&self) -> bool {
        match self {
            Self::Mpv(p) => p.image_lut_active(),
            Self::Ffmpeg(_) => false,
        }
    }

    pub fn enhance_status(&self) -> Option<&MpvEnhanceStatus> {
        match self {
            Self::Mpv(p) => Some(p.enhance_status()),
            Self::Ffmpeg(_) => None,
        }
    }

    pub fn needs_initial_poll(&self) -> bool {
        match self {
            Self::Mpv(p) => p.needs_initial_poll(),
            Self::Ffmpeg(_) => false,
        }
    }

    pub fn backend_label(&self) -> String {
        match self {
            Self::Mpv(p) => p.backend_label(),
            Self::Ffmpeg(p) => p.backend_label().to_string(),
        }
    }

    pub fn take_current_image(&mut self) -> Option<Arc<RenderImage>> {
        match self {
            Self::Mpv(_) => None,
            Self::Ffmpeg(p) => p.take_current_image(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Info,
    Lut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LutSubTab {
    #[default]
    Lut,
    Adjust,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradingSliderKind {
    Exposure,
    Contrast,
    Highlights,
    Shadows,
    Dehaze,
    Temperature,
    Tint,
    Vibrance,
    Saturation,
    Sharpness,
    Curve(usize),
}

#[derive(Clone, Debug)]
pub struct SampledColor {
    pub x: u32,
    pub y: u32,
    pub rgba: [u8; 4],
    pub hex: String,
    pub hsl: (u16, u8, u8),
}

pub struct LumeView {
    pub config: AppConfig,
    pub focus_handle: FocusHandle,
    pub current_dir: Option<PathBuf>,
    pub scanning_dir: bool,
    scan_seq: u64,
    pub all_entries: Vec<ImageEntry>,
    pub entries: Vec<ImageEntry>,
    pub ext_summary: Vec<(String, usize)>,
    pub ext_filter: Option<String>,
    pub favorites: HashSet<String>,
    pub favorites_only: bool,
    pub current_dir_fav_count: usize,
    pub dir_has_raw: bool,
    pub session_allow_raw: bool,
    pub app_icon: Option<Arc<RenderImage>>,
    pub last_window_width: f32,
    pub last_window_height: f32,
    pub window_bounds_dirty: bool,
    window_save_seq: u64,
    pub current_index: Option<usize>,
    pub active_image: Option<DecodedImage>,
    /// Path that `active_image` corresponds to (guards export/copy against multi-mode scroll drift).
    pub active_image_path: Option<PathBuf>,
    /// True when `active_image` was loaded directly via True RAW toggle (outside `self.cache`).
    pub active_image_true_raw_user: bool,
    /// Transformed GPU image when user rotates/flips.
    pub transformed_override: Option<(Arc<RenderImage>, u32, u32)>,
    pub transform: ViewTransform,
    /// Toggleable mass-friendly diagnostic overlays (default all OFF; non-destructive).
    pub diag: crate::color::DiagOptions,
    pub diag_override: Option<(Arc<RenderImage>, u32, u32)>,
    pub diag_gen: u64,
    /// Shared atomic mirror of `diag_gen` so in-flight Stage-2 full-res grading aborts immediately on edit.
    pub diag_gen_atomic: Arc<std::sync::atomic::AtomicU64>,
    /// Single-flight gate for Stage-2 full-res grading jobs (prevents multi-GB thread/RAM pile-up).
    pub stage2_grading_in_flight: bool,
    pub stage2_grading_pending: bool,
    /// Cached downscaled BGRA proxy (`(ImageId, w, h, bytes)`) for instant interactive slider grading.
    pub grading_proxy_cache: Option<(gpui::ImageId, u32, u32, Arc<Vec<u8>>)>,
    /// Captured inspector grading slider drag `(kind, track_origin_x, track_width)`.
    pub active_grading_slider: Option<(GradingSliderKind, f32, f32)>,
    /// Active 3D LUT filter (`.cube`, Hald CLUT PNG, or built-in preset; non-destructive).
    pub active_lut: Option<Arc<crate::lut::Lut3D>>,
    pub custom_luts: Vec<Arc<crate::lut::Lut3D>>,
    pub lut_enabled: bool,
    pub lut_strength: f32,
    pub lut_preset_category: crate::lut::LutCategory,
    pub lut_split_compare: bool,
    pub color_grading: crate::lut::ColorGrading,
    pub lut_sub_tab: LutSubTab,
    pub inspector_tab: InspectorTab,
    /// Path currently undergoing a background true-RAW sensor decode (`flashraw`), if any.
    pub raw_sensor_decoding_path: Option<PathBuf>,
    /// Lazily computed quality warning summary (only evaluated when Inspector or diagnostics open).
    active_quality_note: Option<(PathBuf, u32, u32, Option<String>)>,
    pub load_error: Option<String>,
    pub loading_active: bool,
    pub loading_badge_visible: bool,
    loading_started_at: Option<Instant>,
    last_image_switch_at: Option<Instant>,
    pending_active_decode: Option<(PathBuf, u64, u32)>,
    pending_active_decode_seq: u64,
    pub browse_direction: i8, // +1 forward, -1 backward

    pub viewport: Viewport,
    pub viewport_origin: Point<Pixels>,
    pub viewport_size: (f32, f32),
    pub device_scale: f32,

    pub dragging: bool,
    pub drag_start_pos: (f32, f32),
    pub drag_start_pan: (f32, f32),
    pub swipe_start_pos: Option<(f32, f32)>,

    pub grayscale: bool,
    pub color_picker_active: bool,
    pub wb_picker_active: bool,
    pub sampled_color: Option<SampledColor>,
    pub cursor_viewport_pos: Option<(f32, f32)>,

    pub current_frame: usize,
    pub anim_playing: bool,
    pub anim_task_running: bool,
    pub icon_anims: HashMap<&'static str, Instant>,
    icon_anim_loop_running: bool,

    pub slideshow_active: bool,
    pub slideshow_epoch: u64,

    pub show_help: bool,
    pub show_settings: bool,
    pub settings_tab: SettingsTab,
    pub recording_shortcut: Option<keymap::AppAction>,
    pub shortcut_conflict_msg: Option<String>,
    pub show_quick_archive: bool,
    pub show_smart_cull: bool,
    pub smart_cull_busy: bool,
    pub smart_cull_progress: (usize, usize),
    pub smart_cull_report: Option<crate::smart_cull::SmartCullReport>,
    pub(super) smart_cull_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub(super) smart_cull_gen: u64,
    pub rename_active: bool,
    pub rename_stem: String,
    pub rename_ext: String,
    pub url_dialog_active: bool,
    pub url_dialog_input: String,
    pub url_dialog_error: Option<String>,
    /// UTF-8 byte range of an in-progress CJK IME preedit composition inside the active dialog field.
    pub ime_marked_range: Option<std::ops::Range<usize>>,
    /// Asynchronously verified existing recent directories shown on the empty start page.
    pub valid_recent_dirs: Vec<PathBuf>,
    recent_dirs_probe_seq: u64,
    pub show_toolbar_overflow: bool,
    pub show_filter_overflow: bool,
    pub show_sort_menu: bool,
    pub show_reader_menu: bool,
    pub reader_zoom: f32,
    pub reader_flow_scroll: gpui::ScrollHandle,
    pub reader_grid_scroll: gpui::ScrollHandle,
    /// Remembered height/width aspect ratio per path so virtualized vertical/webtoon scroll
    /// keeps stable spacer heights even after off-screen pages are unloaded.
    pub reader_aspect_cache: HashMap<PathBuf, f32>,
    /// Last canvas width used for virtualized vertical flow layout.
    pub reader_last_canvas_w: f32,
    pub show_video_enhance_menu: bool,
    pub context_menu_pos: Option<(f32, f32)>,
    pub context_menu_target: Option<PathBuf>,
    pub ctx_menu_expanded: bool,
    dir_watcher: Option<crate::dir_watch::DirWatcher>,
    dir_watch_gen: u64,
    live_refresh_in_flight: bool,
    live_refresh_dirty: bool,
    pub file_assoc_registered: bool,
    pub file_assoc_busy: bool,
    pub file_assoc_probing: bool,
    file_assoc_probe_seq: u64,
    pub context_menu_registered: bool,
    pub format_assoc_statuses: Vec<file_assoc::FormatAssocStatus>,
    pub minimal_mode: bool,
    pub minimal_pill_visible: bool,
    minimal_pill_hovered: bool,
    minimal_pill_last_move: Instant,
    minimal_pill_idle_timeout_ms: u64,
    minimal_pill_timer_armed: bool,
    pub show_clean_mode: bool,
    pub expected_fullscreen: bool,
    pub is_dragging_files: bool,

    pub gallery_scroll_offset: f32,
    pub(super) gallery_scroll_target: Option<f32>,
    pub gallery_selection: HashSet<PathBuf>,
    gallery_drag_pending: Option<(usize, (f32, f32))>,
    ole_drag_in_progress: bool,
    pub folder_tree: FolderTreeState,
    pub folder_tree_scroll_handle: UniformListScrollHandle,
    pub folder_tree_resizing: bool,
    pub folder_tree_resize_start_x: f32,
    pub folder_tree_resize_start_width: f32,
    pub folder_empty_message: Option<String>,
    pub toast: Option<(String, Instant, u64)>,
    pub toast_seq: u64,
    pub zoom_hud: Option<(String, Instant, u64)>,
    zoom_hud_seq: u64,

    pub cache: ImageCacheManager,
    pub poll_task_running: bool,
    pub last_rect: (f32, f32, f32, f32, f32),

    // Single-viewport video playback state.
    pub video_tools: Option<VideoTools>,
    pub mpv_dll_path: Option<PathBuf>,
    pub ytdlp_path: Option<PathBuf>,
    pub active_video: Option<ActiveVideoPlayer>,
    pub video_frame: Option<(Arc<RenderImage>, u32, u32)>,
    pub video_error: Option<String>,
    pub video_speed: f64,
    pub video_poll_running: bool,
    video_awaiting_frame: bool,
    video_open_seq: u64,

    // On-demand Settings component detection & GitHub update state (zero startup network I/O).
    pub component_status: LocalComponentStatus,
    pub component_probing: bool,
    pub component_probe_seq: u64,
    component_probed_once: bool,
    pub startup_tools_probed: bool,
    pub startup_assoc_probed: bool,
    settings_auto_checked_updates: bool,
    pub app_update_checking: bool,
    pub app_release: Option<AppReleaseInfo>,
    pub app_update_error: Option<String>,
    pub staged_app_update: Option<StagedAppUpdate>,
    pub mpv_checking: bool,
    pub mpv_release: Option<ComponentReleaseInfo>,
    pub mpv_check_error: Option<String>,
    pub ffmpeg_checking: bool,
    pub ffmpeg_release: Option<ComponentReleaseInfo>,
    pub ffmpeg_check_error: Option<String>,
    pub ytdlp_checking: bool,
    pub ytdlp_release: Option<ComponentReleaseInfo>,
    pub ytdlp_check_error: Option<String>,
    pub active_transfer_label: Option<String>,
    pub active_transfer_component: Option<ComponentKind>,
    pub transfer_progress: Arc<Mutex<TransferProgress>>,
    pub transfer_cancel: Arc<AtomicBool>,
    transfer_poll_running: bool,

    // Batch multi-select & compare mode state.
    pub compare_active: bool,
    pub compare_selection: CompareSelection,
    pub selection_anchor: Option<PathBuf>,
    pub compare_layout_mode: CompareLayoutMode,
    pub compare_view_mode: CompareViewMode,
    pub compare_viewport: CompareViewport,
    pub compare_synced_zoom: f32,
    pub compare_synced_pan: (f32, f32),
    pub compare_viewport_origin: Point<Pixels>,
    pub compare_viewport_size: (f32, f32),
    pub compare_dragging: bool,
    pub compare_wipe_dragging: bool,
    pub compare_wipe_ratio: f32,
    pub compare_overlay_alpha: f32,
    pub compare_drag_start_pos: (f32, f32),
    pub compare_drag_start_pan: (f32, f32),
    pub compare_playing: bool,
    pub compare_looping: bool,
    pub compare_speed: f64,
    pub compare_players: HashMap<PathBuf, VideoPlayer>,
    pub compare_video_frames: HashMap<PathBuf, (Arc<RenderImage>, u32, u32)>,
    pub compare_video_errors: HashMap<PathBuf, String>,
    pub compare_anim_frames: HashMap<PathBuf, usize>,
    pub compare_last_layout: CompareLayout,
    pub compare_last_synced_tiles: Vec<CompareSyncedTileRect>,
    pub compare_poll_running: bool,
    pub compare_anim_running: bool,
    compare_awaiting_videos: HashSet<PathBuf>,
    compare_opening_videos: HashSet<PathBuf>,
    compare_anim_deadlines: HashMap<PathBuf, Instant>,
}

impl LumeView {
    pub fn new(
        config: AppConfig,
        initial_paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        crate::i18n::set_active_language(config.language);
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let minimal_mode = config.start_minimal;
        let has_initial_video = initial_paths
            .iter()
            .any(|p| is_supported_video(p) || is_stream_url(p));
        let derive_thumbs_init = !minimal_mode && config.show_gallery;
        let cache = if has_initial_video {
            let c = ImageCacheManager::new_with_video(
                config.max_cache_mb,
                config.ffmpeg_path.as_deref(),
            );
            c.set_derive_thumbs(derive_thumbs_init);
            c
        } else {
            ImageCacheManager::new_lazy(config.max_cache_mb, derive_thumbs_init)
        };
        let video_tools = cache.video_tools();
        let mpv_dll_path = if has_initial_video {
            find_libmpv(config.mpv_path.as_deref())
        } else {
            None
        };
        let ytdlp_path = if has_initial_video {
            find_ytdlp(config.ytdlp_path.as_deref())
        } else {
            None
        };
        let compare_looping = config.video_loop;
        let folder_tree_resize_start_width = config.folder_tree_width;
        let mut folder_tree = FolderTreeState::new();
        folder_tree.set_sort(config.folder_tree_sort_by, config.folder_tree_sort_desc);
        let expected_fullscreen = window.is_fullscreen();
        let favorites = load_favorites();
        let app_icon = load_app_icon();
        let last_window_width = config.window_width.clamp(360.0, 3840.0);
        let last_window_height = config.window_height.clamp(380.0, 2160.0);
        let viewport = Viewport {
            mode: config.zoom_mode,
            ..Viewport::default()
        };

        let mut this = Self {
            config,
            focus_handle,
            current_dir: None,
            scanning_dir: false,
            scan_seq: 0,
            all_entries: Vec::new(),
            entries: Vec::new(),
            ext_summary: Vec::new(),
            ext_filter: None,
            favorites,
            favorites_only: false,
            current_dir_fav_count: 0,
            dir_has_raw: false,
            session_allow_raw: false,
            app_icon,
            last_window_width,
            last_window_height,
            window_bounds_dirty: false,
            window_save_seq: 0,
            current_index: None,
            active_image: None,
            active_image_path: None,
            active_image_true_raw_user: false,
            transformed_override: None,
            transform: ViewTransform::default(),
            diag: crate::color::DiagOptions::default(),
            diag_override: None,
            diag_gen: 0,
            diag_gen_atomic: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            stage2_grading_in_flight: false,
            stage2_grading_pending: false,
            grading_proxy_cache: None,
            active_grading_slider: None,
            active_lut: None,
            custom_luts: Vec::new(),
            lut_enabled: true,
            lut_strength: 1.0,
            lut_preset_category: crate::lut::LutCategory::Sony,
            lut_split_compare: false,
            color_grading: crate::lut::ColorGrading::default(),
            lut_sub_tab: LutSubTab::Lut,
            inspector_tab: InspectorTab::Info,
            raw_sensor_decoding_path: None,
            active_quality_note: None,
            load_error: None,
            loading_active: false,
            loading_badge_visible: false,
            loading_started_at: None,
            last_image_switch_at: None,
            pending_active_decode: None,
            pending_active_decode_seq: 0,
            browse_direction: 1,

            viewport,
            viewport_origin: Point::default(),
            viewport_size: (1280.0, 720.0),
            device_scale: window.scale_factor(),

            dragging: false,
            drag_start_pos: (0.0, 0.0),
            drag_start_pan: (0.0, 0.0),
            swipe_start_pos: None,

            grayscale: false,
            color_picker_active: false,
            wb_picker_active: false,
            sampled_color: None,
            cursor_viewport_pos: None,

            current_frame: 0,
            anim_playing: true,
            anim_task_running: false,
            icon_anims: HashMap::new(),
            icon_anim_loop_running: false,

            slideshow_active: false,
            slideshow_epoch: 0,

            show_help: false,
            show_settings: false,
            settings_tab: SettingsTab::General,
            recording_shortcut: None,
            shortcut_conflict_msg: None,
            show_quick_archive: false,
            show_smart_cull: false,
            smart_cull_busy: false,
            smart_cull_progress: (0, 0),
            smart_cull_report: None,
            smart_cull_cancel: None,
            smart_cull_gen: 0,
            rename_active: false,
            rename_stem: String::new(),
            rename_ext: String::new(),
            url_dialog_active: false,
            url_dialog_input: String::new(),
            url_dialog_error: None,
            ime_marked_range: None,
            valid_recent_dirs: Vec::new(),
            recent_dirs_probe_seq: 0,
            show_toolbar_overflow: false,
            show_filter_overflow: false,
            show_sort_menu: false,
            show_reader_menu: false,
            reader_zoom: 1.0,
            reader_flow_scroll: gpui::ScrollHandle::new(),
            reader_grid_scroll: gpui::ScrollHandle::new(),
            reader_aspect_cache: HashMap::new(),
            reader_last_canvas_w: 1000.0,
            show_video_enhance_menu: false,
            context_menu_pos: None,
            context_menu_target: None,
            ctx_menu_expanded: false,
            dir_watcher: None,
            dir_watch_gen: 0,
            live_refresh_in_flight: false,
            live_refresh_dirty: false,
            file_assoc_registered: false,
            file_assoc_busy: false,
            file_assoc_probing: false,
            file_assoc_probe_seq: 0,
            context_menu_registered: false,
            format_assoc_statuses: Vec::new(),
            minimal_mode,
            minimal_pill_visible: false,
            minimal_pill_hovered: false,
            minimal_pill_last_move: Instant::now(),
            minimal_pill_idle_timeout_ms: 1600,
            minimal_pill_timer_armed: false,
            show_clean_mode: false,
            expected_fullscreen,
            is_dragging_files: false,

            gallery_scroll_offset: 0.0,
            gallery_scroll_target: None,
            gallery_selection: HashSet::new(),
            gallery_drag_pending: None,
            ole_drag_in_progress: false,
            folder_tree,
            folder_tree_scroll_handle: UniformListScrollHandle::new(),
            folder_tree_resizing: false,
            folder_tree_resize_start_x: 0.0,
            folder_tree_resize_start_width,
            folder_empty_message: None,
            toast: None,
            toast_seq: 0,
            zoom_hud: None,
            zoom_hud_seq: 0,

            cache,
            poll_task_running: false,
            last_rect: (0.0, 0.0, 0.0, 0.0, 1.0),

            video_tools,
            mpv_dll_path,
            ytdlp_path,
            active_video: None,
            video_frame: None,
            video_error: None,
            video_speed: 1.0,
            video_poll_running: false,
            video_awaiting_frame: false,
            video_open_seq: 0,

            component_status: LocalComponentStatus::default(),
            component_probing: false,
            component_probe_seq: 0,
            component_probed_once: false,
            startup_tools_probed: has_initial_video,
            startup_assoc_probed: false,
            settings_auto_checked_updates: false,
            app_update_checking: false,
            app_release: None,
            app_update_error: None,
            staged_app_update: None,
            mpv_checking: false,
            mpv_release: None,
            mpv_check_error: None,
            ffmpeg_checking: false,
            ffmpeg_release: None,
            ffmpeg_check_error: None,
            ytdlp_checking: false,
            ytdlp_release: None,
            ytdlp_check_error: None,
            active_transfer_label: None,
            active_transfer_component: None,
            transfer_progress: Arc::new(Mutex::new(TransferProgress::default())),
            transfer_cancel: Arc::new(AtomicBool::new(false)),
            transfer_poll_running: false,

            compare_active: false,
            compare_selection: CompareSelection::new(),
            selection_anchor: None,
            compare_layout_mode: CompareLayoutMode::Auto,
            compare_view_mode: CompareViewMode::Collage,
            compare_viewport: CompareViewport::default(),
            compare_synced_zoom: 1.0,
            compare_synced_pan: (0.0, 0.0),
            compare_viewport_origin: Point::default(),
            compare_viewport_size: (1280.0, 720.0),
            compare_dragging: false,
            compare_wipe_dragging: false,
            compare_wipe_ratio: 0.5,
            compare_overlay_alpha: 0.5,
            compare_drag_start_pos: (0.0, 0.0),
            compare_drag_start_pan: (0.0, 0.0),
            compare_playing: true,
            compare_looping,
            compare_speed: 1.0,
            compare_players: HashMap::new(),
            compare_video_frames: HashMap::new(),
            compare_video_errors: HashMap::new(),
            compare_anim_frames: HashMap::new(),
            compare_last_layout: CompareLayout {
                canvas_w: 0.0,
                canvas_h: 0.0,
                cells: Vec::new(),
                rows: 0,
                utilization: 0.0,
            },
            compare_last_synced_tiles: Vec::new(),
            compare_poll_running: false,
            compare_anim_running: false,
            compare_awaiting_videos: HashSet::new(),
            compare_opening_videos: HashSet::new(),
            compare_anim_deadlines: HashMap::new(),
        };

        if !initial_paths.is_empty() {
            this.open_paths(initial_paths, window, cx);
        }

        // Defer secondary startup discovery (PATH scan for FFmpeg/libmpv + HKCU registry flags
        // + recent-folder existence validation) off the UI thread so double-clicking a photo
        // starts decoding at t=0ms with zero stalls and the start page never calls `is_dir()` on paint.
        let ff_ov = this.config.ffmpeg_path.clone();
        let mpv_ov = this.config.mpv_path.clone();
        let ytdlp_ov = this.config.ytdlp_path.clone();
        let recent_snapshot = this.config.recent_dirs.clone();
        let need_tools = !has_initial_video;
        cx.spawn(async move |this, cx| {
            let (tools, mpv_p, ytdlp_p, reg, ctx_reg, valid_recents) = cx
                .background_executor()
                .spawn(async move {
                    let tools = if need_tools {
                        find_video_tools(ff_ov.as_deref())
                    } else {
                        None
                    };
                    let mpv_p = if need_tools {
                        find_libmpv(mpv_ov.as_deref())
                    } else {
                        None
                    };
                    let ytdlp_p = if need_tools {
                        find_ytdlp(ytdlp_ov.as_deref())
                    } else {
                        None
                    };
                    let reg = file_assoc::is_registered();
                    let ctx_reg = file_assoc::is_context_menu_registered();
                    let valid_recents: Vec<PathBuf> = recent_snapshot
                        .into_iter()
                        .map(PathBuf::from)
                        .filter(|d| d.is_dir())
                        .take(4)
                        .collect();
                    (tools, mpv_p, ytdlp_p, reg, ctx_reg, valid_recents)
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                if need_tools && !t.startup_tools_probed {
                    t.video_tools = tools.clone();
                    t.cache.set_video_tools(tools);
                    t.mpv_dll_path = mpv_p;
                    t.ytdlp_path = ytdlp_p;
                    t.startup_tools_probed = true;
                }
                t.file_assoc_registered = reg;
                t.context_menu_registered = ctx_reg;
                t.startup_assoc_probed = true;
                if t.recent_dirs_probe_seq == 0 && t.valid_recent_dirs != valid_recents {
                    t.valid_recent_dirs = valid_recents;
                    if t.current_entry().is_none() {
                        cx.notify();
                    }
                }
                if t.show_settings {
                    cx.notify();
                }
            });
        })
        .detach();

        this
    }

    /// Asynchronously refreshes `valid_recent_dirs` off the UI thread so the start page
    /// never performs synchronous `GetFileAttributesW` / `stat` calls on every render frame.
    pub(super) fn refresh_valid_recent_dirs_async(&mut self, cx: &mut Context<Self>) {
        self.recent_dirs_probe_seq = self.recent_dirs_probe_seq.wrapping_add(1);
        let seq = self.recent_dirs_probe_seq;
        let snapshot = self.config.recent_dirs.clone();
        cx.spawn(async move |this, cx| {
            let valid: Vec<PathBuf> = cx
                .background_executor()
                .spawn(async move {
                    snapshot
                        .into_iter()
                        .map(PathBuf::from)
                        .filter(|d| d.is_dir())
                        .take(4)
                        .collect()
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                if t.recent_dirs_probe_seq == seq && t.valid_recent_dirs != valid {
                    t.valid_recent_dirs = valid;
                    if t.current_entry().is_none() {
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn palette(&self) -> Palette {
        Palette::for_theme(self.config.theme, self.config.checker)
    }

    /// Tracks window geometry and schedules a debounced config save whenever size or
    /// maximized state changes (ignores fullscreen transient bounds).
    pub fn record_window_bounds(
        &mut self,
        win_w: f32,
        win_h: f32,
        maximized: bool,
        fullscreen: bool,
        cx: &mut Context<Self>,
    ) {
        self.last_window_width = win_w;
        self.last_window_height = win_h;
        if fullscreen {
            return;
        }
        let mut changed = false;
        if self.config.window_maximized != maximized {
            self.config.window_maximized = maximized;
            changed = true;
        }
        if !maximized {
            let cw = win_w.clamp(360.0, 3840.0).round();
            let ch = win_h.clamp(420.0, 2160.0).round();
            if (self.config.window_width - cw).abs() >= 2.0
                || (self.config.window_height - ch).abs() >= 2.0
            {
                self.config.window_width = cw;
                self.config.window_height = ch;
                changed = true;
            }
        }
        if changed {
            self.window_bounds_dirty = true;
            self.window_save_seq = self.window_save_seq.wrapping_add(1);
            let seq = self.window_save_seq;
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(450))
                    .await;
                let _ = this.update(cx, |this, _| {
                    if this.window_save_seq == seq && this.window_bounds_dirty {
                        this.window_bounds_dirty = false;
                        this.config.save();
                    }
                });
            })
            .detach();
        }
    }

    pub fn flush_window_bounds(&mut self) {
        if self.window_bounds_dirty {
            self.window_bounds_dirty = false;
            self.config.save_sync();
        }
    }

    pub fn current_entry(&self) -> Option<&ImageEntry> {
        self.current_index.and_then(|i| self.entries.get(i))
    }

    pub fn is_active_video(&self) -> bool {
        self.active_video.is_some() || self.current_entry().is_some_and(ImageEntry::is_video)
    }

    pub fn active_video_meta(&self) -> Option<&VideoMeta> {
        self.active_video.as_ref().map(ActiveVideoPlayer::meta)
    }

    pub fn is_active_mpv(&self) -> bool {
        self.active_video
            .as_ref()
            .is_some_and(ActiveVideoPlayer::is_mpv)
    }

    /// Bucketed physical-pixel decode cap for Stage-1 screen-resolution progressive decoding.
    /// Keeps 24MP–60MP photos 4x–10x faster and leaner in RAM/VRAM while browsing in fit modes,
    /// and switches directly to full native resolution when 1:1 / manual zoom is locked.
    pub fn recommended_screen_decode_dim(&self) -> u32 {
        if self.config.lock_zoom
            && matches!(self.viewport.mode, ZoomMode::ActualSize | ZoomMode::Manual)
        {
            return MAX_DISPLAY_DIM;
        }
        let phys_long =
            (self.viewport_size.0.max(self.viewport_size.1) * self.device_scale).ceil() as u32;
        if phys_long <= 2560 {
            2560
        } else if phys_long <= 3840 {
            3840
        } else {
            4096
        }
    }

    /// Automatically queues a Stage-2 full-resolution decode when the user zooms past the
    /// Stage-1 screen-resolution proxy (or moves the window onto a higher-DPI monitor).
    pub fn maybe_upgrade_active_to_full_res(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading_active || self.is_active_video() {
            return;
        }
        let Some(active) = &self.active_image else {
            return;
        };
        if !active.is_progressive_proxy {
            return;
        }
        if self.active_image_true_raw_user {
            return;
        }
        let drawn_phys_w = self.last_rect.2 * self.device_scale;
        let drawn_phys_h = self.last_rect.3 * self.device_scale;
        let (tex_w, tex_h) = if self.transform.quarter_turns % 2 == 1 {
            (active.height, active.width)
        } else {
            (active.width, active.height)
        };
        let needs_full = matches!(self.viewport.mode, ZoomMode::ActualSize)
            || drawn_phys_w > tex_w as f32 * 1.12
            || drawn_phys_h > tex_h as f32 * 1.12;
        if !needs_full {
            return;
        }
        let Some(path) = self.current_entry().map(|e| e.path.clone()) else {
            return;
        };
        if self
            .cache
            .is_full_in_flight_at_least(&path, MAX_DISPLAY_DIM)
        {
            return;
        }
        let gen_id = self.cache.current_generation();
        self.cache.set_active_target(Some(&path));
        self.cache
            .request_full_with_dim(&path, 0, gen_id, MAX_DISPLAY_DIM);
        self.ensure_poll_loop(window, cx);
    }

    pub fn is_upgrading_active_full_res(&self) -> bool {
        !self.loading_active
            && self
                .active_image
                .as_ref()
                .is_some_and(|d| d.is_progressive_proxy)
            && self.current_entry().is_some_and(|e| {
                self.cache
                    .is_full_in_flight_at_least(&e.path, MAX_DISPLAY_DIM)
            })
    }

    pub fn displayed_image(&self) -> Option<(Arc<RenderImage>, u32, u32)> {
        if let Some(player) = &self.active_video {
            return if player.is_mpv() {
                None
            } else {
                self.video_frame.clone()
            };
        }
        if let Some((dov, w, h)) = &self.diag_override {
            if let Some(d) = &self.active_image
                && d.logical_width > 0
                && d.logical_height > 0
            {
                let (lw, lh) = if self.transform.quarter_turns % 2 == 1 {
                    (d.logical_height, d.logical_width)
                } else {
                    (d.logical_width, d.logical_height)
                };
                return Some((dov.clone(), lw, lh));
            }
            return Some((dov.clone(), *w, *h));
        }
        if let Some((ov, w, h)) = &self.transformed_override {
            if let Some(d) = &self.active_image
                && d.logical_width > 0
                && d.logical_height > 0
            {
                let (lw, lh) = if self.transform.quarter_turns % 2 == 1 {
                    (d.logical_height, d.logical_width)
                } else {
                    (d.logical_width, d.logical_height)
                };
                return Some((ov.clone(), lw, lh));
            }
            return Some((ov.clone(), *w, *h));
        }
        if let Some(d) = &self.active_image {
            if d.logical_width > 0 && d.logical_height > 0 {
                return Some((d.render_image.clone(), d.logical_width, d.logical_height));
            }
            return Some((d.render_image.clone(), d.width, d.height));
        }
        None
    }

    /// Image to paint on the main viewport canvas: returns `(image, logical_w, logical_h, is_preview)`.
    /// When the active high-res image is still decoding, falls back to the cached thumbnail scaled up
    /// to full-display logical dimensions (`8192` long edge for downscaled thumbnails, true size for
    /// tiny `<128px` originals) so `AutoFit` / `FitWindow` keeps the exact same display size without
    /// a small-blurry -> large-sharp jump.
    pub fn displayed_canvas_image(&self) -> Option<(Arc<RenderImage>, u32, u32, bool)> {
        if let Some((img, w, h)) = self.displayed_image() {
            return Some((img, w, h, false));
        }
        if self.loading_active
            && let Some(entry) = self.current_entry()
            && !entry.is_video()
            && let Some(thumb) = self.cache.get_thumb(&entry.path)
        {
            let sz = thumb.size(0);
            let sw = sz.width.0.max(1) as u32;
            let sh = sz.height.0.max(1) as u32;
            let long_edge = sw.max(sh);
            let (tw, th) = if long_edge >= 128 {
                let scale = (8192.0_f32 / long_edge as f32).max(1.0);
                (
                    ((sw as f32 * scale).round() as u32).max(1),
                    ((sh as f32 * scale).round() as u32).max(1),
                )
            } else {
                (sw, sh)
            };
            return Some((thumb, tw, th, true));
        }
        None
    }

    /// Logical media dimensions for zoom/pan interactions, covering images, FFmpeg, and `libmpv`.
    pub fn displayed_dims(&self) -> Option<(u32, u32)> {
        if let Some(ActiveVideoPlayer::Mpv(mpv)) = &self.active_video {
            let m = mpv.meta();
            if m.display_width > 0 && m.display_height > 0 {
                return Some((m.display_width, m.display_height));
            }
            return Some((1920, 1080));
        }
        self.displayed_image().map(|(_, w, h)| (w, h))
    }

    /// Synchronizes the embedded `libmpv` Win32 child HWND bounds, zoom/pan, and overlay hiding.
    pub fn sync_active_mpv_bounds(&mut self, compact_mode: bool, show_video_controls: bool) {
        let overlay_blocking = self.compare_active
            || self.video_error.is_some()
            || self.show_settings
            || self.show_help
            || self.show_smart_cull
            || self.show_reader_menu
            || self.show_quick_archive
            || self.rename_active
            || self.url_dialog_active
            || (!self.minimal_mode && self.show_toolbar_overflow)
            || (!self.minimal_mode && self.show_filter_overflow)
            || (!self.minimal_mode && !self.show_clean_mode && self.show_sort_menu)
            || self.show_video_enhance_menu
            || self.context_menu_pos.is_some()
            || self.is_dragging_files
            || (!self.minimal_mode
                && !self.show_clean_mode
                && compact_mode
                && (self.config.show_folder_tree || self.config.show_inspector));

        let padding = self.canvas_padding();
        let Some(ActiveVideoPlayer::Mpv(mpv)) = self.active_video.as_mut() else {
            return;
        };

        let bottom_reserve = if show_video_controls {
            if compact_mode { 92.0 } else { 68.0 }
        } else {
            0.0
        };
        let scale = self.device_scale.max(0.5);
        let vw = self.viewport_size.0.max(0.0);
        let vh = (self.viewport_size.1 - bottom_reserve).max(0.0);
        let x = (f32::from(self.viewport_origin.x) * scale).round() as i32;
        let y = (f32::from(self.viewport_origin.y) * scale).round() as i32;
        let w = (vw * scale).round() as i32;
        let h = (vh * scale).round() as i32;

        let (zoom_ratio, pan_norm) =
            if matches!(self.viewport.mode, ZoomMode::AutoFit | ZoomMode::FitWindow)
                || vw <= 1.0
                || vh <= 1.0
            {
                (1.0, (0.0, 0.0))
            } else {
                let m = mpv.meta();
                let mw = m.display_width.max(1);
                let mh = m.display_height.max(1);
                let fit_vp = Viewport {
                    mode: ZoomMode::FitWindow,
                    ..Viewport::default()
                };
                let (_, _, _, _, fit_scale) = fit_vp.compute_rect(vw, vh, mw, mh, scale, 0.0);
                let (_, _, _, _, cur_scale) =
                    self.viewport.compute_rect(vw, vh, mw, mh, scale, padding);
                let ratio = if fit_scale > 1e-4 {
                    (cur_scale / fit_scale).clamp(0.1, 16.0)
                } else {
                    1.0
                };
                let px = (self.viewport.pan_x / (vw * ratio.max(1.0))).clamp(-2.5, 2.5);
                let py = (self.viewport.pan_y / (vh * ratio.max(1.0))).clamp(-2.5, 2.5);
                (ratio, (px, py))
            };

        mpv.sync_viewport((x, y, w, h), !overlay_blocking, zoom_ratio, pan_norm);
    }

    pub fn update_window_title(&self, window: &mut Window) {
        if self.compare_active {
            let title = if is_en() {
                format!(
                    "Compare Mode ({} items) — LumeView",
                    self.compare_selection.len()
                )
            } else {
                format!("对比模式 ({} 项) — LumeView", self.compare_selection.len())
            };
            window.set_window_title(&title);
            return;
        }
        if let Some(entry) = self.current_entry() {
            let idx = self.current_index.unwrap_or(0) + 1;
            let total = self.entries.len();
            let title = if let Some(player) = &self.active_video {
                let meta = player.meta();
                if meta.display_width > 0 && meta.display_height > 0 {
                    format!(
                        "{} ({idx}/{total}) · {}×{} · {} — LumeView",
                        entry.name,
                        meta.display_width,
                        meta.display_height,
                        format_duration_short(meta.duration)
                    )
                } else {
                    format!("{} ({idx}/{total}) — LumeView", entry.name)
                }
            } else if let Some(img) = &self.active_image {
                format!(
                    "{} ({idx}/{total}) · {}×{} — LumeView",
                    entry.name, img.meta.orig_width, img.meta.orig_height
                )
            } else {
                format!("{} ({idx}/{total}) — LumeView", entry.name)
            };
            window.set_window_title(&title);
        } else {
            window.set_window_title("LumeView");
        }
    }

    pub fn show_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let seq = self.toast_seq;
        self.toast = Some((
            msg.into(),
            Instant::now() + Duration::from_millis(2200),
            seq,
        ));
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2300))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|t| t.2 == seq) {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Shows a brief centered zoom indicator HUD (e.g. `125%`, `适应窗口`) that auto-hides.
    pub fn show_zoom_hud(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.zoom_hud_seq = self.zoom_hud_seq.wrapping_add(1);
        let seq = self.zoom_hud_seq;
        self.zoom_hud = Some((msg.into(), Instant::now() + Duration::from_millis(850), seq));
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(900))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.zoom_hud.as_ref().is_some_and(|z| z.2 == seq) {
                    this.zoom_hud = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Drop for LumeView {
    fn drop(&mut self) {
        self.clear_smart_cull();
        self.dir_watcher = None;
        self.flush_window_bounds();
        crate::config::flush_config_saver();
    }
}

fn entries_signature_eq(a: &[ImageEntry], b: &[ImageEntry]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(x, y)| {
            x.path == y.path
                && x.size_bytes == y.size_bytes
                && x.modified == y.modified
                && x.companion_raw == y.companion_raw
        })
}

fn load_app_icon() -> Option<Arc<RenderImage>> {
    let bytes = include_bytes!("../../assets/lumeview_128.png");
    let mut rgba = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    // GPUI RenderImage expects BGRA pixel order.
    for px in rgba.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(rgba)
    ])))
}

fn nearest_speed_idx(speed: f64) -> usize {
    VIDEO_SPEED_STEPS
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (*a - speed)
                .abs()
                .partial_cmp(&(*b - speed).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(i, _)| i)
        .unwrap_or(1)
}

fn next_speed_value(speed: f64) -> f64 {
    let idx = nearest_speed_idx(speed);
    VIDEO_SPEED_STEPS[(idx + 1) % VIDEO_SPEED_STEPS.len()]
}

fn step_speed_value(speed: f64, delta: i32) -> f64 {
    let idx = nearest_speed_idx(speed) as i32;
    let next = (idx + delta).clamp(0, VIDEO_SPEED_STEPS.len() as i32 - 1) as usize;
    VIDEO_SPEED_STEPS[next]
}

fn format_duration_short(dur: Duration) -> String {
    let total = dur.as_secs();
    let s = total % 60;
    let m = (total / 60) % 60;
    let h = total / 3600;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

impl LumeView {
    /// Updates minimal-mode bottom pill visibility from root cursor coordinates with hysteresis
    /// so moving near the bottom edge reveals the pill smoothly without `.occlude()` hover flicker.
    fn update_minimal_pill_for_cursor(
        &mut self,
        event: &MouseMoveEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let eligible = self.minimal_mode
            && !self.show_clean_mode
            && !self.compare_active
            && !self.color_picker_active
            && !self.show_settings
            && !self.show_help
            && !self.rename_active
            && !self.url_dialog_active
            && !self.show_quick_archive
            && self.context_menu_pos.is_none()
            && !self.is_active_video()
            && self.current_entry().is_some();
        if !eligible {
            if self.minimal_pill_visible {
                self.minimal_pill_visible = false;
                self.minimal_pill_hovered = false;
                cx.notify();
            }
            return;
        }

        let win_w = f32::from(window.bounds().size.width);
        let win_h = f32::from(window.bounds().size.height);
        let should_show = next_minimal_pill_visible(
            self.minimal_pill_visible,
            f32::from(event.position.x),
            f32::from(event.position.y),
            win_w,
            win_h,
        );
        if should_show {
            self.minimal_pill_last_move = Instant::now();
            self.minimal_pill_idle_timeout_ms = 1600;
            if !self.minimal_pill_visible {
                self.minimal_pill_visible = true;
                self.arm_minimal_pill_auto_hide(cx);
                cx.notify();
            } else if !self.minimal_pill_timer_armed && !self.minimal_pill_hovered {
                self.arm_minimal_pill_auto_hide(cx);
            }
        } else if self.minimal_pill_visible && !self.minimal_pill_hovered {
            self.minimal_pill_visible = false;
            cx.notify();
        }
    }

    pub fn handle_minimal_pill_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.minimal_pill_hovered = hovered;
        self.minimal_pill_last_move = Instant::now();
        if hovered {
            self.minimal_pill_idle_timeout_ms = 1600;
            if !self.minimal_pill_visible {
                self.minimal_pill_visible = true;
                cx.notify();
            }
        } else if self.minimal_pill_visible {
            self.minimal_pill_idle_timeout_ms = 600;
            self.arm_minimal_pill_auto_hide(cx);
        }
    }

    pub fn handle_minimal_pill_mouse_move(&mut self) {
        self.minimal_pill_hovered = true;
        self.minimal_pill_last_move = Instant::now();
    }

    fn arm_minimal_pill_auto_hide(&mut self, cx: &mut Context<Self>) {
        if self.minimal_pill_timer_armed {
            return;
        }
        self.minimal_pill_timer_armed = true;
        cx.spawn(async move |this, cx| {
            loop {
                let next_wait = this
                    .update(cx, |this, cx| {
                        if !this.minimal_pill_visible || !this.minimal_mode {
                            this.minimal_pill_timer_armed = false;
                            return None;
                        }
                        if this.minimal_pill_hovered {
                            return Some(Duration::from_millis(350));
                        }
                        let timeout = Duration::from_millis(this.minimal_pill_idle_timeout_ms);
                        let elapsed = this.minimal_pill_last_move.elapsed();
                        if elapsed >= timeout {
                            this.minimal_pill_visible = false;
                            this.minimal_pill_timer_armed = false;
                            cx.notify();
                            None
                        } else {
                            Some(
                                timeout
                                    .saturating_sub(elapsed)
                                    .max(Duration::from_millis(60)),
                            )
                        }
                    })
                    .ok()
                    .flatten();
                let Some(wait) = next_wait else {
                    break;
                };
                cx.background_executor().timer(wait).await;
            }
        })
        .detach();
    }
}

/// Schmitt-trigger bottom reveal check (`<= 80 px` reveals; `> 112 px` hides).
pub(crate) fn next_minimal_pill_visible(
    currently_visible: bool,
    cursor_x: f32,
    cursor_y: f32,
    win_w: f32,
    win_h: f32,
) -> bool {
    if win_w <= 0.0 || win_h <= 0.0 {
        return false;
    }
    let in_x = cursor_x >= 0.0 && cursor_x <= win_w;
    let dist_bottom = win_h - cursor_y;
    if currently_visible {
        in_x && (0.0..=112.0).contains(&dist_bottom)
    } else {
        in_x && (0.0..=80.0).contains(&dist_bottom)
    }
}

impl Render for LumeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.device_scale = window.scale_factor();
        crate::ui::render_root(self, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::next_minimal_pill_visible;

    #[test]
    fn minimal_pill_hysteresis_reveals_at_bottom_and_avoids_edge_flicker() {
        // Hidden initially in middle of 1280x800 window.
        assert!(!next_minimal_pill_visible(
            false, 640.0, 400.0, 1280.0, 800.0
        ));
        // Just above 80px trigger zone stays hidden.
        assert!(!next_minimal_pill_visible(
            false, 640.0, 710.0, 1280.0, 800.0
        ));
        // Entering bottom 80px reveals pill.
        assert!(next_minimal_pill_visible(
            false, 640.0, 740.0, 1280.0, 800.0
        ));
        // Once visible, moving into 80..112px deadband keeps it steady (no flicker).
        assert!(next_minimal_pill_visible(true, 640.0, 700.0, 1280.0, 800.0));
        // Moving above 112px from bottom hides immediately.
        assert!(!next_minimal_pill_visible(
            true, 640.0, 680.0, 1280.0, 800.0
        ));
        // Cursor outside window bounds hides cleanly.
        assert!(!next_minimal_pill_visible(true, -5.0, 760.0, 1280.0, 800.0));
        assert!(!next_minimal_pill_visible(
            true, 640.0, 810.0, 1280.0, 800.0
        ));
    }
}
