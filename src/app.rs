use crate::cache::ImageCacheManager;
use crate::compare::{
    CompareLayout, CompareLayoutMode, CompareSelection, CompareSyncedTileRect, CompareViewMode,
    CompareViewport, MAX_COMPARE_ZOOM, MIN_COMPARE_ZOOM, recommended_video_max_dim,
};
use crate::config::{
    AppConfig, VideoEnginePreference, VideoHdrHintMode, VideoInterpMode, VideoSuperResMode,
    load_favorites, save_favorites,
};
use crate::culling::{
    rename_media_with_companion, transfer_files_to_dir, write_xmp_rating,
};
use crate::decoder::{
    DecodedImage, MAX_DISPLAY_DIM, ViewTransform, apply_view_transform, decode_full,
    encode_frame_to_png_bytes, rgb_to_hsl, sample_bgra_frame, save_frame_to_path,
};
use crate::folder::{
    ImageEntry, MediaFilter, SortBy, attach_raw_companions, fav_key_for_path,
    filter_and_sort_entries, is_supported_media, is_supported_raw, is_supported_video, make_entry,
    scan_directory, sort_entries, summarize_extensions,
};
use crate::file_assoc;
use crate::folder_tree::{FolderSortBy, FolderTreeState};
use crate::mpv::{
    MpvEnhanceStatus, MpvOpenOptions, MpvPlayer, MpvTrack, MpvTrackKind, extract_window_hwnd,
    find_libmpv,
};
use crate::theme::Palette;
use crate::updater::{
    AppReleaseInfo, ComponentKind, ComponentReleaseInfo, LocalComponentStatus, StagedAppUpdate,
    TransferPhase, TransferProgress, check_app_release, check_ffmpeg_release, check_mpv_release,
    download_and_stage_app_update, install_component, launch_update_script, open_external_target,
    probe_local_components, read_component_manifest, remove_managed_component,
};
use crate::video::{
    VideoMeta, VideoPlayer, VideoTools, find_video_tools, missing_video_tools_message,
};
use crate::viewport::{Viewport, ZoomMode};
use gpui::{
    ClipboardItem, Context, ExternalPaths, FocusHandle, Image, ImageFormat, IntoElement,
    KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PathPromptOptions, Pixels, Point, Render, RenderImage, ScrollDelta, ScrollEvent,
    UniformListScrollHandle, Window,
};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::time::{Duration, Instant};

const VIDEO_SPEED_STEPS: &[f64] = &[0.5, 1.0, 1.5, 2.0];
const MAX_COMPARE_ITEMS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    FileAssoc,
    VideoComponents,
    AboutUpdate,
}

/// Unified single-viewport video player backed by either native `libmpv-2.dll` (D3D11VA + audio +
/// HDR passthrough) or the built-in enhanced `FFmpeg` pipe fallback.
pub enum ActiveVideoPlayer {
    Mpv(MpvPlayer),
    Ffmpeg(VideoPlayer),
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
            Self::Ffmpeg(_) => Err(anyhow::anyhow!("当前处于 FFmpeg 兜底模式，请启用 libmpv 加载字幕")),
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
    /// Transformed GPU image when user rotates/flips.
    pub transformed_override: Option<(Arc<RenderImage>, u32, u32)>,
    pub transform: ViewTransform,
    /// Toggleable mass-friendly diagnostic overlays (default all OFF; non-destructive).
    pub diag: crate::color::DiagOptions,
    pub diag_override: Option<(Arc<RenderImage>, u32, u32)>,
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
    pub show_quick_archive: bool,
    pub rename_active: bool,
    pub rename_stem: String,
    pub rename_ext: String,
    pub show_toolbar_overflow: bool,
    pub show_filter_overflow: bool,
    pub show_sort_menu: bool,
    pub show_video_enhance_menu: bool,
    pub context_menu_pos: Option<(f32, f32)>,
    pub context_menu_target: Option<PathBuf>,
    pub ctx_menu_expanded: bool,
    dir_watcher: Option<crate::dir_watch::DirWatcher>,
    dir_watch_seen_seq: u64,
    dir_watch_pending_since: Option<Instant>,
    dir_watch_task_running: bool,
    dir_watch_gen: u64,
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

    pub cache: ImageCacheManager,
    pub poll_task_running: bool,
    pub last_rect: (f32, f32, f32, f32, f32),

    // Single-viewport video playback state.
    pub video_tools: Option<VideoTools>,
    pub mpv_dll_path: Option<PathBuf>,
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
    pub fn new(initial_paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = AppConfig::load();
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let minimal_mode = config.start_minimal;
        let has_initial_video = initial_paths.iter().any(|p| is_supported_video(p));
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
        let compare_looping = config.video_loop;
        let folder_tree_resize_start_width = config.folder_tree_width;
        let mut folder_tree = FolderTreeState::new();
        folder_tree.set_sort(config.folder_tree_sort_by, config.folder_tree_sort_desc);
        let expected_fullscreen = window.is_fullscreen();
        let favorites = load_favorites();
        let app_icon = load_app_icon();
        let last_window_width = config.window_width.clamp(360.0, 3840.0);
        let last_window_height = config.window_height.clamp(380.0, 2160.0);
        let mut viewport = Viewport::default();
        viewport.mode = config.zoom_mode;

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
            transformed_override: None,
            transform: ViewTransform::default(),
            diag: crate::color::DiagOptions::default(),
            diag_override: None,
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
            show_quick_archive: false,
            rename_active: false,
            rename_stem: String::new(),
            rename_ext: String::new(),
            show_toolbar_overflow: false,
            show_filter_overflow: false,
            show_sort_menu: false,
            show_video_enhance_menu: false,
            context_menu_pos: None,
            context_menu_target: None,
            ctx_menu_expanded: false,
            dir_watcher: None,
            dir_watch_seen_seq: 0,
            dir_watch_pending_since: None,
            dir_watch_task_running: false,
            dir_watch_gen: 0,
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

            cache,
            poll_task_running: false,
            last_rect: (0.0, 0.0, 0.0, 0.0, 1.0),

            video_tools,
            mpv_dll_path,
            active_video: None,
            video_frame: None,
            video_error: None,
            video_speed: 1.0,
            video_poll_running: false,
            video_awaiting_frame: false,
            video_open_seq: 0,

            component_status: LocalComponentStatus::default(),
            component_probing: false,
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

        // Defer secondary startup discovery (PATH scan for FFmpeg/libmpv + HKCU registry flags)
        // off the UI thread so double-clicking a photo starts decoding at t=0ms with zero stalls.
        let ff_ov = this.config.ffmpeg_path.clone();
        let mpv_ov = this.config.mpv_path.clone();
        let need_tools = !has_initial_video;
        cx.spawn(async move |this, cx| {
            let (tools, mpv_p, reg, ctx_reg) = cx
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
                    let reg = file_assoc::is_registered();
                    let ctx_reg = file_assoc::is_context_menu_registered();
                    (tools, mpv_p, reg, ctx_reg)
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                if need_tools && !t.startup_tools_probed {
                    t.video_tools = tools.clone();
                    t.cache.set_video_tools(tools);
                    t.mpv_dll_path = mpv_p;
                    t.startup_tools_probed = true;
                }
                t.file_assoc_registered = reg;
                t.context_menu_registered = ctx_reg;
                t.startup_assoc_probed = true;
                if t.show_settings {
                    cx.notify();
                }
            });
        })
        .detach();

        this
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
        if self.config.lock_zoom && matches!(self.viewport.mode, ZoomMode::ActualSize | ZoomMode::Manual) {
            return MAX_DISPLAY_DIM;
        }
        let phys_long = (self.viewport_size.0.max(self.viewport_size.1) * self.device_scale).ceil() as u32;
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
    pub fn maybe_upgrade_active_to_full_res(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading_active || self.is_active_video() {
            return;
        }
        let Some(active) = &self.active_image else {
            return;
        };
        if !active.is_progressive_proxy {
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
        if self.cache.is_full_in_flight_at_least(&path, MAX_DISPLAY_DIM) {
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
            && self.active_image.as_ref().is_some_and(|d| d.is_progressive_proxy)
            && self
                .current_entry()
                .is_some_and(|e| self.cache.is_full_in_flight_at_least(&e.path, MAX_DISPLAY_DIM))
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
            if let Some(d) = &self.active_image {
                if d.logical_width > 0 && d.logical_height > 0 {
                    let (lw, lh) = if self.transform.quarter_turns % 2 == 1 {
                        (d.logical_height, d.logical_width)
                    } else {
                        (d.logical_width, d.logical_height)
                    };
                    return Some((dov.clone(), lw, lh));
                }
            }
            return Some((dov.clone(), *w, *h));
        }
        if let Some((ov, w, h)) = &self.transformed_override {
            if let Some(d) = &self.active_image {
                if d.logical_width > 0 && d.logical_height > 0 {
                    let (lw, lh) = if self.transform.quarter_turns % 2 == 1 {
                        (d.logical_height, d.logical_width)
                    } else {
                        (d.logical_width, d.logical_height)
                    };
                    return Some((ov.clone(), lw, lh));
                }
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
        if self.loading_active {
            if let Some(entry) = self.current_entry() {
                if !entry.is_video() {
                    if let Some(thumb) = self.cache.get_thumb(&entry.path) {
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
                }
            }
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
            || self.show_settings
            || self.show_help
            || self.show_quick_archive
            || self.rename_active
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

        let (zoom_ratio, pan_norm) = if matches!(
            self.viewport.mode,
            ZoomMode::AutoFit | ZoomMode::FitWindow
        ) || vw <= 1.0
            || vh <= 1.0
        {
            (1.0, (0.0, 0.0))
        } else {
            let m = mpv.meta();
            let mw = m.display_width.max(1);
            let mh = m.display_height.max(1);
            let mut fit_vp = Viewport::default();
            fit_vp.mode = ZoomMode::FitWindow;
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
            window.set_window_title(&format!(
                "对比模式 ({} 项) — LumeView",
                self.compare_selection.len()
            ));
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
        self.toast = Some((msg.into(), Instant::now() + Duration::from_millis(2200), seq));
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

    pub fn open_paths(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let mut media_paths = Vec::new();
        let mut seen = HashSet::new();
        for p in &paths {
            if p.is_file() && is_supported_media(p) && seen.insert(p.clone()) {
                media_paths.push(p.clone());
            }
        }
        if media_paths.len() > 1 {
            self.minimal_mode = false;
            if let Some(parent) = media_paths[0].parent().map(Path::to_path_buf) {
                self.current_dir = Some(parent.clone());
                if self.folder_tree.root.is_none() {
                    self.folder_tree.set_root(parent.clone());
                } else {
                    self.folder_tree.sync_to_dir(&parent);
                }
                self.folder_empty_message = None;
                self.ext_filter = None;
                self.favorites_only = false;
                self.config.media_filter = MediaFilter::All;
                if media_paths.iter().any(|p| is_supported_raw(p)) {
                    self.session_allow_raw = true;
                }
                self.load_directory_async(
                    parent,
                    Some(media_paths[0].clone()),
                    false,
                    window,
                    cx,
                );
            }
            self.enter_compare_with_paths(media_paths, window, cx);
            return;
        }
        if let Some(first) = paths.into_iter().next() {
            self.open_path(first, window, cx);
        }
    }

    pub fn open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !path.exists() {
            self.show_toast("路径不存在", cx);
            return;
        }
        if self.compare_active {
            self.compare_active = false;
            self.compare_dragging = false;
            self.release_all_compare_resources(window, cx);
        }
        if path.is_dir() {
            self.minimal_mode = false;
            self.cache.set_derive_thumbs(self.config.show_gallery);
            self.folder_tree.set_root(path.clone());
            self.load_directory_into_view(path, window, cx);
            return;
        }
        if !is_supported_media(&path) {
            self.show_toast("不支持此文件格式", cx);
            return;
        }

        let Some(parent) = path.parent().map(Path::to_path_buf) else {
            self.show_toast("无法定位所在文件夹", cx);
            return;
        };

        let same_dir = self.current_dir.as_ref() == Some(&parent);
        if !same_dir || self.all_entries.is_empty() {
            self.current_dir = Some(parent.clone());
            if !self.minimal_mode {
                if self.folder_tree.root.is_none() {
                    self.folder_tree.set_root(parent.clone());
                } else {
                    self.folder_tree.sync_to_dir(&parent);
                }
            }
            self.ext_filter = None;
            self.folder_empty_message = None;
            if is_supported_raw(&path) {
                self.session_allow_raw = true;
            }
            if matches!(self.config.media_filter, MediaFilter::VideosOnly) && !is_supported_video(&path)
                || matches!(self.config.media_filter, MediaFilter::ImagesOnly | MediaFilter::RawOnly)
                    && is_supported_video(&path)
            {
                self.config.media_filter = MediaFilter::All;
            }
            self.favorites_only = false;

            // Show and decode the clicked file immediately without waiting for directory scan.
            let meta = std::fs::metadata(&path).ok();
            let item = make_entry(
                path.clone(),
                meta.as_ref().map(|m| m.len()).unwrap_or(0),
                meta.and_then(|m| m.modified().ok()),
            );
            self.all_entries = vec![item.clone()];
            self.ext_summary = summarize_extensions(&self.all_entries);
            self.refresh_fav_count();
            self.entries = vec![item];
            self.select_index(0, window, cx);

            // Scan sibling files asynchronously in the background and merge seamlessly.
            self.load_directory_async(parent, Some(path), false, window, cx);
            return;
        }

        if self.folder_tree.root.is_none() {
            self.folder_tree.set_root(parent.clone());
        } else {
            self.folder_tree.sync_to_dir(&parent);
        }
        self.folder_empty_message = None;

        // If the explicitly opened file is hidden by the active filter, relax the filter so it opens cleanly.
        if !self.entries.iter().any(|e| e.path == path) {
            self.config.media_filter = MediaFilter::All;
            if is_supported_raw(&path) {
                self.session_allow_raw = true;
            }
            self.ext_filter = None;
            self.favorites_only = false;
            self.refresh_fav_count();
            self.entries = self.compute_filtered_entries();
        if !self.gallery_selection.is_empty() {
            let visible_set: HashSet<&Path> =
                self.entries.iter().map(|e| e.path.as_path()).collect();
            self.gallery_selection
                .retain(|p| visible_set.contains(p.as_path()));
        }
        }

        if let Some(idx) = self.entries.iter().position(|e| e.path == path) {
            self.select_index(idx, window, cx);
        } else {
            // File might have been added externally; seed it immediately and rescan asynchronously.
            let meta = std::fs::metadata(&path).ok();
            let item = make_entry(
                path.clone(),
                meta.as_ref().map(|m| m.len()).unwrap_or(0),
                meta.and_then(|m| m.modified().ok()),
            );
            self.all_entries.insert(0, item.clone());
            attach_raw_companions(&mut self.all_entries);
            self.ext_summary = summarize_extensions(&self.all_entries);
            self.entries.insert(0, item);
            self.select_index(0, window, cx);
            self.load_directory_async(parent, Some(path), false, window, cx);
        }
    }

    pub fn open_file_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("打开图片或视频".into()),
        });
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = weak_win.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.open_path(path, window, cx);
                        });
                    });
                }
            }
        })
        .detach();
    }

    pub fn open_multiple_files_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("选择多个图片或视频进行对比".into()),
        });
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if !paths.is_empty() {
                    let _ = weak_win.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.open_paths(paths, window, cx);
                        });
                    });
                }
            }
        })
        .detach();
    }

    pub fn open_folder_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("打开文件夹".into()),
        });
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = weak_win.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.config.show_folder_tree = true;
                            this.config.save();
                            this.open_path(path, window, cx);
                        });
                    });
                }
            }
        })
        .detach();
    }

    /// Loads media entries from `dir` asynchronously without blocking the UI thread.
    fn load_directory_into_view(
        &mut self,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.current_dir = Some(dir.clone());
        self.ext_filter = None;
        self.load_directory_async(dir, None, true, window, cx);
    }

    fn load_directory_async(
        &mut self,
        dir: PathBuf,
        preferred_path: Option<PathBuf>,
        clear_while_loading: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scan_seq = self.scan_seq.wrapping_add(1);
        let seq = self.scan_seq;
        self.scanning_dir = true;
        self.sync_dir_watcher(dir.clone(), window, cx);
        if clear_while_loading {
            self.folder_empty_message = None;
        }
        let sort_by = self.config.sort_by;
        let sort_desc = self.config.sort_desc;
        let weak_win = window.window_handle();
        let scan_dir = dir.clone();

        cx.spawn(async move |this, cx| {
            let scanned = cx
                .background_executor()
                .spawn(async move { scan_directory(&scan_dir, sort_by, sort_desc) })
                .await;
            let _ = weak_win.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.scan_seq != seq || this.current_dir.as_deref() != Some(dir.as_path()) {
                        return;
                    }
                    this.scanning_dir = false;
                    let keep_path = preferred_path
                        .or_else(|| this.current_entry().map(|e| e.path.clone()));
                    let already_loaded_same = keep_path
                        .as_deref()
                        .is_some_and(|p| {
                            this.current_entry().is_some_and(|e| e.path.as_path() == p)
                                && (this.active_image.is_some()
                                    || this.active_video.is_some()
                                    || this.loading_active)
                        });
                    this.all_entries = scanned;
                    this.ext_summary = summarize_extensions(&this.all_entries);
                    this.refresh_fav_count();
                    if already_loaded_same && !this.compare_active {
                        this.entries = this.compute_filtered_entries();
                        if let Some(ref kp) = keep_path {
                            if let Some(idx) = this.entries.iter().position(|e| &e.path == kp) {
                                this.current_index = Some(idx);
                                this.request_visible_thumbs(idx);
                                this.center_gallery_on(idx);
                                let gen_id = this.cache.bump_generation();
                                this.schedule_prefetch(idx, gen_id);
                                this.ensure_poll_loop(window, cx);
                                this.update_window_title(window);
                                cx.notify();
                                return;
                            }
                        }
                    }
                    this.apply_entries_filter(keep_path, window, cx);
                    if this.compare_active {
                        this.compare_sync_resources(window, cx);
                    }
                });
            });
        })
        .detach();
        cx.notify();
    }

    fn sync_dir_watcher(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.dir_watcher.as_ref().is_some_and(|w| w.dir() == dir.as_path()) {
            return;
        }
        self.dir_watcher = crate::dir_watch::DirWatcher::start(dir);
        self.dir_watch_seen_seq = 0;
        self.dir_watch_pending_since = None;
        self.dir_watch_gen = self.dir_watch_gen.wrapping_add(1);

        if self.dir_watcher.is_none() || self.dir_watch_task_running {
            return;
        }
        self.dir_watch_task_running = true;
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
                let mut keep_going = false;
                let res = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let Some(watcher) = this.dir_watcher.as_ref() else {
                            this.dir_watch_task_running = false;
                            return;
                        };
                        keep_going = true;
                        let watch_dir = watcher.dir().to_path_buf();
                        let seq = watcher.change_seq();
                        if this.current_dir.as_deref() != Some(watch_dir.as_path()) {
                            return;
                        }
                        if this.ole_drag_in_progress || this.rename_active || this.scanning_dir {
                            return;
                        }
                        if seq != this.dir_watch_seen_seq {
                            this.dir_watch_seen_seq = seq;
                            this.dir_watch_pending_since = Some(Instant::now());
                            return;
                        }
                        if this
                            .dir_watch_pending_since
                            .is_some_and(|t| t.elapsed() >= Duration::from_millis(320))
                        {
                            this.dir_watch_pending_since = None;
                            this.refresh_directory_live_async(watch_dir, window, cx);
                        }
                    });
                });
                if res.is_err() || !keep_going {
                    let _ = this.update(cx, |this, _| {
                        this.dir_watch_task_running = false;
                    });
                    break;
                }
            }
        })
        .detach();
    }

    fn refresh_directory_live_async(
        &mut self,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.scanning_dir || self.current_dir.as_deref() != Some(dir.as_path()) {
            return;
        }
        let expected_scan_seq = self.scan_seq;
        let sort_by = self.config.sort_by;
        let sort_desc = self.config.sort_desc;
        let scan_dir = dir.clone();
        let weak_win = window.window_handle();

        cx.spawn(async move |this, cx| {
            let scanned = cx
                .background_executor()
                .spawn(async move { scan_directory(&scan_dir, sort_by, sort_desc) })
                .await;
            let _ = weak_win.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.scan_seq != expected_scan_seq
                        || this.scanning_dir
                        || this.current_dir.as_deref() != Some(dir.as_path())
                    {
                        return;
                    }
                    if entries_signature_eq(&this.all_entries, &scanned) {
                        return;
                    }
                    let keep_path = this.current_entry().map(|e| e.path.clone());
                    let already_loaded_same = keep_path.as_deref().is_some_and(|p| {
                        this.current_entry().is_some_and(|e| e.path.as_path() == p)
                            && (this.active_image.is_some()
                                || this.active_video.is_some()
                                || this.loading_active)
                    });
                    let compare_missing = this.compare_active
                        && this.compare_selection.paths().iter().any(|cp| {
                            !scanned.iter().any(|e| &e.path == cp)
                        });
                    this.all_entries = scanned;
                    this.ext_summary = summarize_extensions(&this.all_entries);
                    this.refresh_fav_count();
                    if already_loaded_same && !this.compare_active {
                        this.entries = this.compute_filtered_entries();
                        if !this.gallery_selection.is_empty() {
                            let visible_set: HashSet<&Path> =
                                this.entries.iter().map(|e| e.path.as_path()).collect();
                            this.gallery_selection
                                .retain(|p| visible_set.contains(p.as_path()));
                        }
                        if let Some(ref kp) = keep_path {
                            if let Some(idx) = this.entries.iter().position(|e| &e.path == kp) {
                                this.current_index = Some(idx);
                                if !this.minimal_mode {
                                    this.request_visible_thumbs(idx);
                                    this.center_gallery_on(idx);
                                    let gen_id = this.cache.bump_generation();
                                    this.schedule_prefetch(idx, gen_id);
                                    this.ensure_poll_loop(window, cx);
                                }
                                this.update_window_title(window);
                                cx.notify();
                                return;
                            }
                        }
                    }
                    this.apply_entries_filter(keep_path, window, cx);
                    if compare_missing {
                        this.compare_sync_resources(window, cx);
                    }
                });
            });
        })
        .detach();
    }

    pub fn effective_show_raw(&self) -> bool {
        self.config.show_raw || self.session_allow_raw
    }

    pub fn is_favorite_entry(&self, entry: &ImageEntry) -> bool {
        self.favorites.contains(&entry.fav_key)
    }

    pub fn is_favorite(&self, path: &Path) -> bool {
        self.favorites.contains(&fav_key_for_path(path))
    }

    fn refresh_fav_count(&mut self) {
        let show_raw = self.effective_show_raw();
        let mut has_raw = false;
        let mut fav_count = 0usize;
        for e in &self.all_entries {
            let is_r = e.is_raw();
            has_raw |= is_r;
            if (show_raw || !is_r) && self.favorites.contains(&e.fav_key) {
                fav_count += 1;
            }
        }
        self.dir_has_raw = has_raw;
        self.current_dir_fav_count = fav_count;
    }

    pub fn open_context_menu(&mut self, pos: (f32, f32), cx: &mut Context<Self>) {
        self.show_toolbar_overflow = false;
        self.show_filter_overflow = false;
        self.show_sort_menu = false;
        self.show_video_enhance_menu = false;
        self.ctx_menu_expanded = false;
        self.context_menu_target = None;
        self.context_menu_pos = Some(pos);
        cx.notify();
    }

    pub fn open_context_menu_for_path(
        &mut self,
        path: PathBuf,
        pos: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        self.show_toolbar_overflow = false;
        self.show_filter_overflow = false;
        self.show_sort_menu = false;
        self.show_video_enhance_menu = false;
        self.ctx_menu_expanded = false;
        self.context_menu_target = Some(path);
        self.context_menu_pos = Some(pos);
        cx.notify();
    }

    pub fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        self.ctx_menu_expanded = false;
        self.context_menu_target = None;
        if self.context_menu_pos.take().is_some() {
            cx.notify();
        }
    }

    pub fn toggle_ctx_menu_expanded(&mut self, cx: &mut Context<Self>) {
        self.ctx_menu_expanded = !self.ctx_menu_expanded;
        cx.notify();
    }

    fn compute_filtered_entries(&self) -> Vec<ImageEntry> {
        let mut list = filter_and_sort_entries(
            &self.all_entries,
            self.config.media_filter,
            self.effective_show_raw(),
            self.ext_filter.as_deref(),
            self.config.sort_by,
            self.config.sort_desc,
        );
        if self.favorites_only {
            list.retain(|e| self.favorites.contains(&e.fav_key));
        }
        list
    }

    pub fn toggle_favorite_path(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = fav_key_for_path(path);
        let added = if self.favorites.remove(&key) {
            false
        } else {
            self.favorites.insert(key);
            true
        };
        save_favorites(&self.favorites);
        self.refresh_fav_count();
        if self.favorites_only {
            let cur_path = self.current_entry().map(|e| e.path.clone());
            self.apply_entries_filter(cur_path, window, cx);
        } else {
            cx.notify();
        }
        self.show_toast(if added { "已加入收藏 ★" } else { "已取消收藏" }, cx);
    }

    pub fn toggle_favorite_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.current_entry().map(|e| e.path.clone()) else {
            return;
        };
        self.toggle_favorite_path(&path, window, cx);
    }

    pub fn toggle_favorites_only(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        self.favorites_only = !self.favorites_only;
        self.apply_entries_filter(cur_path, window, cx);
        self.show_toast(
            if self.favorites_only {
                "筛选: 仅收藏 ★"
            } else {
                "显示全部（取消收藏筛选）"
            },
            cx,
        );
    }

    pub fn toggle_show_raw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        let next = !self.effective_show_raw();
        self.config.show_raw = next;
        self.session_allow_raw = false;
        if !next {
            if self.config.media_filter == MediaFilter::RawOnly {
                self.config.media_filter = MediaFilter::All;
            }
            if let Some(ext) = self.ext_filter.as_deref() {
                if crate::folder::RAW_EXTENSIONS.contains(&ext) {
                    self.ext_filter = None;
                }
            }
        }
        self.config.save();
        self.refresh_fav_count();
        self.apply_entries_filter(cur_path, window, cx);
        self.show_toast(
            if next {
                "已显示 RAW 文件"
            } else {
                "已隐藏 RAW 文件"
            },
            cx,
        );
    }

    pub fn reset_all_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        self.config.media_filter = MediaFilter::All;
        self.ext_filter = None;
        self.favorites_only = false;
        self.config.save();
        self.apply_entries_filter(cur_path, window, cx);
        self.show_toast("已重置筛选", cx);
    }

    /// Re-filters and re-sorts `all_entries` into `entries` with zero disk I/O.
    fn apply_entries_filter(
        &mut self,
        preserve_path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.entries = self.compute_filtered_entries();
        if !self.gallery_selection.is_empty() {
            let visible_set: HashSet<&Path> =
                self.entries.iter().map(|e| e.path.as_path()).collect();
            self.gallery_selection
                .retain(|p| visible_set.contains(p.as_path()));
        }

        if self.entries.is_empty() {
            if !self.compare_active {
                self.current_index = None;
                self.clear_active_image(window, cx);
                self.clear_active_video(window, cx);
                self.load_error = None;
            }
            let msg = if self.all_entries.is_empty() {
                let subdir_count = self
                    .current_dir
                    .as_deref()
                    .map(|d| self.folder_tree.immediate_subdir_count(d))
                    .unwrap_or(0);
                if subdir_count > 0 {
                    format!("此文件夹暂无直接图片或视频，左侧可切换 {subdir_count} 个子文件夹")
                } else {
                    "此文件夹中没有找到支持的图片、RAW 或视频文件".to_string()
                }
            } else {
                let raw_hidden =
                    !self.effective_show_raw() && self.all_entries.iter().any(|e| e.is_raw());
                if !self.favorites_only
                    && self.ext_filter.is_none()
                    && self.config.media_filter == MediaFilter::All
                    && raw_hidden
                {
                    format!(
                        "此文件夹仅包含 {} 个 RAW 文件（已默认隐藏 RAW，可点“显示 RAW”或“仅RAW”查看）",
                        self.all_entries.len()
                    )
                } else {
                    let desc = if self.favorites_only {
                        "仅收藏".to_string()
                    } else {
                        self.ext_filter
                            .as_deref()
                            .map(|e| e.to_ascii_uppercase())
                            .unwrap_or_else(|| self.config.media_filter.label().to_string())
                    };
                    let suffix = if raw_hidden { "，已默认隐藏 RAW" } else { "" };
                    format!(
                        "当前筛选（{desc}{suffix}）下没有匹配文件，共 {} 项",
                        self.all_entries.len()
                    )
                }
            };
            self.folder_empty_message = Some(msg);
            self.update_window_title(window);
            cx.notify();
            return;
        }

        self.folder_empty_message = None;
        if self.compare_active {
            self.current_index = preserve_path
                .and_then(|p| self.entries.iter().position(|e| e.path == p))
                .or(Some(0));
            cx.notify();
            return;
        }
        if let Some(p) = preserve_path {
            if let Some(idx) = self.entries.iter().position(|e| e.path == p) {
                self.current_index = Some(idx);
                self.request_visible_thumbs(idx);
                self.center_gallery_on(idx);
                self.update_window_title(window);
                cx.notify();
                return;
            }
        }
        self.select_index(0, window, cx);
    }

    pub fn set_media_filter(
        &mut self,
        filter: MediaFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        self.config.media_filter = filter;
        self.ext_filter = None;
        self.config.save();
        self.apply_entries_filter(cur_path, window, cx);
        self.show_toast(format!("筛选: {}", filter.label()), cx);
    }

    pub fn set_ext_filter(
        &mut self,
        ext: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        self.ext_filter = ext.map(|s| s.to_ascii_lowercase());
        if self.ext_filter.is_some() {
            // Selecting a specific extension overrides category filter so results are intuitive.
            self.config.media_filter = MediaFilter::All;
        }
        self.apply_entries_filter(cur_path, window, cx);
    }

    pub fn set_sort(
        &mut self,
        sort_by: SortBy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        if self.config.sort_by == sort_by {
            self.config.sort_desc = !self.config.sort_desc;
        } else {
            self.config.sort_by = sort_by;
            self.config.sort_desc = matches!(sort_by, SortBy::Modified | SortBy::Size);
        }
        self.config.save();
        sort_entries(&mut self.entries, self.config.sort_by, self.config.sort_desc);
        if let Some(p) = cur_path {
            if let Some(idx) = self.entries.iter().position(|e| e.path == p) {
                self.current_index = Some(idx);
                self.center_gallery_on(idx);
            }
        }
        self.update_window_title(window);
        self.show_toast(
            format!(
                "排序: {} ({})",
                self.config.sort_by.label(),
                if self.config.sort_desc { "倒序" } else { "正序" }
            ),
            cx,
        );
        cx.notify();
    }

    pub fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        self.show_settings = !self.show_settings;
        if self.show_settings {
            self.show_help = false;
            self.show_toolbar_overflow = false;
            self.show_filter_overflow = false;
            self.show_sort_menu = false;
            self.show_video_enhance_menu = false;
            // Zero synchronous Win32 registry/DLL work on UI thread — probe lazily per active tab.
            match self.settings_tab {
                SettingsTab::FileAssoc => self.refresh_file_assoc_status(cx),
                SettingsTab::VideoComponents if !self.component_probed_once => {
                    self.refresh_local_component_status(cx);
                }
                _ => {}
            }
            self.trigger_silent_settings_update_check(cx);
        }
        cx.notify();
    }

    pub fn open_settings_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.settings_tab = tab;
        self.show_settings = true;
        self.show_help = false;
        self.show_toolbar_overflow = false;
        self.show_filter_overflow = false;
        self.show_sort_menu = false;
        self.show_video_enhance_menu = false;
        match tab {
            SettingsTab::FileAssoc => self.refresh_file_assoc_status(cx),
            SettingsTab::VideoComponents if !self.component_probed_once => {
                self.refresh_local_component_status(cx);
            }
            _ => {}
        }
        self.trigger_silent_settings_update_check(cx);
        cx.notify();
    }

    /// Runs a one-shot silent background update check the first time Settings is opened in this
    /// session (never on app startup, never shows error toasts when offline) so nav badges only
    /// light up when an update is actually available.
    fn trigger_silent_settings_update_check(&mut self, cx: &mut Context<Self>) {
        if self.settings_auto_checked_updates {
            return;
        }
        self.settings_auto_checked_updates = true;
        let check_app = self.app_release.is_none() && !self.app_update_checking;
        let check_mpv = self.mpv_release.is_none() && !self.mpv_checking;
        let check_ff = self.ffmpeg_release.is_none() && !self.ffmpeg_checking;
        cx.spawn(async move |this, cx| {
            let (app_res, mpv_m, mpv_r, ff_m, ff_r) = cx
                .background_executor()
                .spawn(async move {
                    let app_res = if check_app {
                        check_app_release().ok()
                    } else {
                        None
                    };
                    let mpv_m = read_component_manifest(ComponentKind::Mpv);
                    let mpv_r = if check_mpv && mpv_m.is_some() {
                        check_mpv_release().ok()
                    } else {
                        None
                    };
                    let ff_m = read_component_manifest(ComponentKind::Ffmpeg);
                    let ff_r = if check_ff && ff_m.is_some() {
                        check_ffmpeg_release().ok()
                    } else {
                        None
                    };
                    (app_res, mpv_m, mpv_r, ff_m, ff_r)
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                let mut changed = false;
                if let Some(rel) = app_res {
                    if t.app_release.is_none() {
                        t.app_release = Some(rel);
                        changed = true;
                    }
                }
                if t.component_status.mpv_managed.is_none() && mpv_m.is_some() {
                    t.component_status.mpv_managed = mpv_m;
                    changed = true;
                }
                if let Some(rel) = mpv_r {
                    if t.mpv_release.is_none() {
                        t.mpv_release = Some(rel);
                        changed = true;
                    }
                }
                if t.component_status.ffmpeg_managed.is_none() && ff_m.is_some() {
                    t.component_status.ffmpeg_managed = ff_m;
                    changed = true;
                }
                if let Some(rel) = ff_r {
                    if t.ffmpeg_release.is_none() {
                        t.ffmpeg_release = Some(rel);
                        changed = true;
                    }
                }
                if changed {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn set_settings_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.settings_tab = tab;
        if tab == SettingsTab::VideoComponents
            && !self.component_probing
            && !self.component_probed_once
        {
            self.refresh_local_component_status(cx);
        } else if tab == SettingsTab::FileAssoc {
            self.refresh_file_assoc_status(cx);
        }
        cx.notify();
    }

    pub fn refresh_local_component_status(&mut self, cx: &mut Context<Self>) {
        if self.component_probing {
            return;
        }
        self.component_probing = true;
        let ff_ov = self.config.ffmpeg_path.clone();
        let mpv_ov = self.config.mpv_path.clone();
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move { probe_local_components(ff_ov.as_deref(), mpv_ov.as_deref()) })
                .await;
            let _ = this.update(cx, |t, cx| {
                t.component_probing = false;
                t.component_probed_once = true;
                t.startup_tools_probed = true;
                t.mpv_dll_path = status.mpv_path.clone();
                t.video_tools = status.ffmpeg_tools.clone();
                t.cache.set_video_tools(status.ffmpeg_tools.clone());
                t.component_status = status;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_video_engine(
        &mut self,
        engine: VideoEnginePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.config.video_engine == engine {
            return;
        }
        self.config.video_engine = engine;
        if engine == VideoEnginePreference::FfmpegOnly {
            self.show_video_enhance_menu = false;
        }
        self.config.save();
        self.show_toast(format!("视频引擎: {}", engine.label()), cx);
        self.reload_active_video_if_any(window, cx);
        cx.notify();
    }

    pub fn toggle_video_hwdec(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.video_hwdec = !self.config.video_hwdec;
        self.config.save();
        self.show_toast(
            if self.config.video_hwdec {
                "硬件解码 (D3D11VA): 开"
            } else {
                "硬件解码 (D3D11VA): 关"
            },
            cx,
        );
        self.reload_active_video_if_any(window, cx);
        cx.notify();
    }

    pub fn toggle_video_hdr_passthrough(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.video_hdr_passthrough = !self.config.video_hdr_passthrough;
        self.config.save();
        self.show_toast(
            if self.config.video_hdr_passthrough {
                "libmpv HDR 原生直通: 开"
            } else {
                "libmpv HDR 原生直通: 关（统一映射 SDR）"
            },
            cx,
        );
        self.reload_active_video_if_any(window, cx);
        cx.notify();
    }

    pub fn set_video_hdr_hint_mode(
        &mut self,
        mode: VideoHdrHintMode,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.config.video_hdr_hint_mode == mode {
            return;
        }
        self.config.video_hdr_hint_mode = mode;
        self.config.save();
        let mut applied_ok = true;
        if let Some(ActiveVideoPlayer::Mpv(mpv)) = self.active_video.as_mut() {
            applied_ok = mpv.set_hdr_hint_mode(mode);
        }
        if applied_ok {
            self.show_toast(format!("HDR 输出模式: {}", mode.label()), cx);
        } else {
            self.show_toast("当前 libmpv 不支持 target-colorspace-hint-mode 选项", cx);
        }
        cx.notify();
    }

    fn reload_active_video_if_any(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(idx) = self.current_index {
            if self.entries.get(idx).is_some_and(ImageEntry::is_video) && !self.compare_active {
                let resume = self
                    .active_video
                    .as_ref()
                    .map(|p| (p.position(), !p.is_playing() || p.is_ended()));
                self.select_index_with_resume(idx, resume, true, window, cx);
            }
        }
    }

    pub fn toggle_video_enhance_menu(&mut self, cx: &mut Context<Self>) {
        if !self.active_video.as_ref().is_some_and(ActiveVideoPlayer::is_mpv) {
            self.show_video_enhance_menu = false;
            return;
        }
        self.show_video_enhance_menu = !self.show_video_enhance_menu;
        if self.show_video_enhance_menu {
            self.show_help = false;
            self.show_settings = false;
            self.show_toolbar_overflow = false;
            self.show_filter_overflow = false;
            self.show_sort_menu = false;
            self.context_menu_pos = None;
        }
        cx.notify();
    }

    fn apply_video_enhance_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sr = self.config.video_sr_mode;
        let hdr = self.config.video_rtx_hdr;
        let interp = self.config.video_interp_mode;

        if let Some(ActiveVideoPlayer::Mpv(mpv)) = self.active_video.as_mut() {
            if mpv.set_d3d11_enhance(sr, hdr, interp) {
                if let Some(note) = mpv.take_pending_notice() {
                    self.show_toast(note, cx);
                }
            } else {
                self.reload_active_video_if_any(window, cx);
            }
        }
        cx.notify();
    }

    pub fn toggle_video_vsr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let turning_on = self.config.video_sr_mode == VideoSuperResMode::Off;
        self.config.video_sr_mode = if turning_on {
            VideoSuperResMode::RtxVsr2x
        } else {
            VideoSuperResMode::Off
        };
        self.config.save();

        let msg = if turning_on && !self.config.video_hwdec {
            "已开启 RTX VSR 2× 超分（建议开启 D3D11VA 硬解以获零拷贝性能）"
        } else if turning_on {
            "已开启 RTX VSR 2× 超分（后续播放默认开启）"
        } else {
            "已关闭 RTX VSR 2× 超分"
        };
        self.show_toast(msg, cx);
        self.apply_video_enhance_change(window, cx);
    }

    pub fn toggle_video_rtx_hdr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let turning_on = !self.config.video_rtx_hdr;
        self.config.video_rtx_hdr = turning_on;
        self.config.save();

        let msg = if turning_on && !self.config.video_hwdec {
            "已开启 RTX Video HDR（建议开启 D3D11VA 硬解，且需 Windows HDR 开启）"
        } else if turning_on {
            "已开启 RTX Video HDR（需 Windows HDR 开启，后续默认开启）"
        } else {
            "已关闭 RTX Video HDR"
        };
        self.show_toast(msg, cx);
        self.apply_video_enhance_change(window, cx);
    }

    pub fn set_video_interp_mode(
        &mut self,
        mode: VideoInterpMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.config.video_interp_mode == mode {
            return;
        }
        self.config.video_interp_mode = mode;
        self.config.save();

        let msg = match mode {
            VideoInterpMode::Off => "已关闭视频补帧/平滑",
            VideoInterpMode::DisplayResample => "已开启平滑混合（消除顿挫，后续默认开启）",
            VideoInterpMode::PlaceboMotion => "已开启运动插值（libplacebo，后续默认开启）",
        };
        self.show_toast(msg, cx);
        self.apply_video_enhance_change(window, cx);
    }

    pub fn pick_mpv_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: false,
            prompt: Some("选择 libmpv-2.dll 或所在目录".into()),
        });
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(chosen) = paths.into_iter().next() {
                    let chosen_str = chosen.to_string_lossy().into_owned();
                    let _ = weak_win.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.config.mpv_path = Some(chosen_str);
                            this.config.save();
                            this.reload_mpv_tool(window, cx);
                        });
                    });
                }
            }
        })
        .detach();
    }

    pub fn clear_mpv_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.mpv_path = None;
        self.config.save();
        self.reload_mpv_tool(window, cx);
    }

    fn reload_mpv_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let found = find_libmpv(self.config.mpv_path.as_deref());
        self.mpv_dll_path = found.clone();
        self.refresh_local_component_status(cx);
        if let Some(p) = found {
            self.show_toast(format!("已检测到 libmpv: {}", p.display()), cx);
            self.reload_active_video_if_any(window, cx);
        } else {
            self.show_toast("未在指定路径或托管目录中找到 libmpv-2.dll", cx);
        }
        cx.notify();
    }

    pub fn check_app_update(&mut self, cx: &mut Context<Self>) {
        if self.app_update_checking {
            return;
        }
        self.app_update_checking = true;
        self.app_update_error = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { check_app_release().map_err(|e| format!("{e:#}")) })
                .await;
            let _ = this.update(cx, |t, cx| {
                t.app_update_checking = false;
                match res {
                    Ok(info) => {
                        let msg = if info.is_newer {
                            format!("发现新版本 {}！", info.tag_name)
                        } else {
                            format!("当前已是最新版本 ({})", info.tag_name)
                        };
                        t.app_release = Some(info);
                        t.app_update_error = None;
                        t.show_toast(msg, cx);
                    }
                    Err(e) => {
                        t.app_update_error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn check_component_update(&mut self, kind: ComponentKind, cx: &mut Context<Self>) {
        match kind {
            ComponentKind::Mpv => {
                if self.mpv_checking {
                    return;
                }
                self.mpv_checking = true;
                self.mpv_check_error = None;
            }
            ComponentKind::Ffmpeg => {
                if self.ffmpeg_checking {
                    return;
                }
                self.ffmpeg_checking = true;
                self.ffmpeg_check_error = None;
            }
        }
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    match kind {
                        ComponentKind::Mpv => check_mpv_release().map_err(|e| format!("{e:#}")),
                        ComponentKind::Ffmpeg => {
                            check_ffmpeg_release().map_err(|e| format!("{e:#}"))
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                match kind {
                    ComponentKind::Mpv => {
                        t.mpv_checking = false;
                        match res {
                            Ok(info) => {
                                let up_to_date = t
                                    .component_status
                                    .mpv_managed
                                    .as_ref()
                                    .is_some_and(|m| m.tag == info.tag_name && m.asset_name == info.asset_name);
                                let msg = if up_to_date {
                                    format!("libmpv 已是最新版本 ({})", info.tag_name)
                                } else {
                                    format!("检测到 libmpv 构建版本 {}", info.tag_name)
                                };
                                t.mpv_release = Some(info);
                                t.mpv_check_error = None;
                                t.show_toast(msg, cx);
                            }
                            Err(e) => t.mpv_check_error = Some(e),
                        }
                    }
                    ComponentKind::Ffmpeg => {
                        t.ffmpeg_checking = false;
                        match res {
                            Ok(info) => {
                                let up_to_date = t
                                    .component_status
                                    .ffmpeg_managed
                                    .as_ref()
                                    .is_some_and(|m| m.tag == info.tag_name && m.asset_name == info.asset_name);
                                let msg = if up_to_date {
                                    format!("FFmpeg 已是最新版本 ({})", info.tag_name)
                                } else {
                                    format!("检测到 FFmpeg 构建版本 {}", info.tag_name)
                                };
                                t.ffmpeg_release = Some(info);
                                t.ffmpeg_check_error = None;
                                t.show_toast(msg, cx);
                            }
                            Err(e) => t.ffmpeg_check_error = Some(e),
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn start_component_install(
        &mut self,
        kind: ComponentKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_transfer_label.is_some() {
            self.show_toast("已有下载任务进行中，请稍候或先取消", cx);
            return;
        }
        let prev_video_error = self.video_error.clone();
        let prev_compare_errors = self.compare_video_errors.clone();
        // Release active video handles first so Windows never locks libmpv-2.dll / ffmpeg.exe.
        // Keep existing error cards visible while downloading so inline progress stays on screen.
        self.clear_active_video(window, cx);
        self.release_all_compare_resources(window, cx);
        self.video_error = prev_video_error;
        self.compare_video_errors = prev_compare_errors;

        let cached_rel = match kind {
            ComponentKind::Mpv => self.mpv_release.clone(),
            ComponentKind::Ffmpeg => self.ffmpeg_release.clone(),
        };
        self.active_transfer_label = Some(format!("正在安装 {}", kind.display_name()));
        self.active_transfer_component = Some(kind);
        {
            let mut g = self.transfer_progress.lock();
            g.phase = TransferPhase::Preparing;
            g.stage = format!("正在获取 {} 最新版本信息…", kind.display_name());
            g.downloaded = 0;
            g.total = 0;
        }
        self.transfer_cancel.store(false, AtomicOrdering::Relaxed);
        self.ensure_transfer_poll_loop(window, cx);

        let progress = Arc::clone(&self.transfer_progress);
        let cancel = Arc::clone(&self.transfer_cancel);
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let release = match cached_rel {
                        Some(r) => r,
                        None => match kind {
                            ComponentKind::Mpv => check_mpv_release()?,
                            ComponentKind::Ffmpeg => check_ffmpeg_release()?,
                        },
                    };
                    let installed = install_component(&release, &progress, &cancel)?;
                    Ok::<(ComponentReleaseInfo, PathBuf), anyhow::Error>((release, installed))
                })
                .await
                .map_err(|e| format!("{e:#}"));

            let _ = weak_win.update(cx, |_, window, cx| {
                let _ = this.update(cx, |t, cx| {
                    t.active_transfer_label = None;
                    t.active_transfer_component = None;
                    match res {
                        Ok((rel, _path)) => {
                            match kind {
                                ComponentKind::Mpv => {
                                    t.mpv_release = Some(rel);
                                    t.mpv_check_error = None;
                                    t.mpv_dll_path = find_libmpv(t.config.mpv_path.as_deref());
                                }
                                ComponentKind::Ffmpeg => {
                                    t.ffmpeg_release = Some(rel);
                                    t.ffmpeg_check_error = None;
                                    let tools = find_video_tools(t.config.ffmpeg_path.as_deref());
                                    t.video_tools = tools.clone();
                                    t.cache.set_video_tools(tools);
                                }
                            }
                            t.refresh_local_component_status(cx);
                            t.show_toast(format!("{} 安装完成，已生效！", kind.display_name()), cx);
                            if t.compare_active {
                                if kind == ComponentKind::Ffmpeg {
                                    t.compare_video_errors.clear();
                                }
                                t.compare_sync_resources(window, cx);
                            } else {
                                t.reload_active_video_if_any(window, cx);
                            }
                        }
                        Err(e) => {
                            match kind {
                                ComponentKind::Mpv => t.mpv_check_error = Some(e.clone()),
                                ComponentKind::Ffmpeg => t.ffmpeg_check_error = Some(e.clone()),
                            }
                            t.show_toast(format!("{} 安装未完成: {e}", kind.display_name()), cx);
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        cx.notify();
    }

    pub fn remove_managed_component_ui(
        &mut self,
        kind: ComponentKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_active_video(window, cx);
        self.release_all_compare_resources(window, cx);
        match remove_managed_component(kind) {
            Ok(()) => {
                self.mpv_dll_path = find_libmpv(self.config.mpv_path.as_deref());
                let tools = find_video_tools(self.config.ffmpeg_path.as_deref());
                self.video_tools = tools.clone();
                self.cache.set_video_tools(tools);
                self.refresh_local_component_status(cx);
                self.show_toast(format!("已清理托管的 {}", kind.display_name()), cx);
            }
            Err(e) => {
                self.show_toast(format!("{e:#}"), cx);
            }
        }
        cx.notify();
    }

    pub fn start_app_update_download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_transfer_label.is_some() {
            self.show_toast("已有下载任务进行中，请稍候或先取消", cx);
            return;
        }
        let Some(rel) = self.app_release.clone() else {
            self.check_app_update(cx);
            return;
        };
        self.active_transfer_label = Some(format!("正在下载 LumeView {}", rel.tag_name));
        self.active_transfer_component = None;
        self.staged_app_update = None;
        self.app_update_error = None;
        {
            let mut g = self.transfer_progress.lock();
            g.phase = TransferPhase::Preparing;
            g.stage = format!("准备下载 {}…", rel.tag_name);
            g.downloaded = 0;
            g.total = rel.asset_size;
        }
        self.transfer_cancel.store(false, AtomicOrdering::Relaxed);
        self.ensure_transfer_poll_loop(window, cx);

        let progress = Arc::clone(&self.transfer_progress);
        let cancel = Arc::clone(&self.transfer_cancel);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    download_and_stage_app_update(&rel, &progress, &cancel)
                        .map_err(|e| format!("{e:#}"))
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                t.active_transfer_label = None;
                t.active_transfer_component = None;
                match res {
                    Ok(staged) => {
                        let msg = match &staged {
                            StagedAppUpdate::ReadyToRestart { .. } => {
                                "新版本已校验就绪，点击「立即替换并重启」生效"
                            }
                            StagedAppUpdate::ManualFolder { .. } => {
                                "当前程序目录只读，新版本已解压至临时目录"
                            }
                        };
                        t.staged_app_update = Some(staged);
                        t.show_toast(msg, cx);
                    }
                    Err(e) => {
                        t.app_update_error = Some(e.clone());
                        t.show_toast(format!("更新下载失败: {e}"), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn apply_staged_app_update(&mut self, cx: &mut Context<Self>) {
        let Some(staged) = self.staged_app_update.clone() else {
            return;
        };
        match staged {
            StagedAppUpdate::ReadyToRestart { script_path } => {
                match launch_update_script(&script_path) {
                    Ok(()) => {
                        cx.quit();
                    }
                    Err(e) => {
                        self.show_toast(format!("启动替换脚本失败: {e:#}"), cx);
                    }
                }
            }
            StagedAppUpdate::ManualFolder { folder_path } => {
                let target = folder_path.to_string_lossy().into_owned();
                let task = cx
                    .background_executor()
                    .spawn(async move { open_external_target(&target) });
                cx.spawn(async move |this, cx| {
                    if let Err(e) = task.await {
                        let _ = this.update(cx, |t, cx| {
                            t.show_toast(format!("{e:#}"), cx);
                        });
                    }
                })
                .detach();
            }
        }
    }

    pub fn cancel_active_transfer(&mut self, cx: &mut Context<Self>) {
        self.transfer_cancel.store(true, AtomicOrdering::Relaxed);
        self.show_toast("正在取消下载…", cx);
        cx.notify();
    }

    pub fn open_external_url(&mut self, url: &str, cx: &mut Context<Self>) {
        let target = url.to_string();
        let task = cx
            .background_executor()
            .spawn(async move { open_external_target(&target) });
        cx.spawn(async move |this, cx| {
            if let Err(e) = task.await {
                let _ = this.update(cx, |t, cx| {
                    t.show_toast(format!("{e:#}"), cx);
                });
            }
        })
        .detach();
    }

    fn ensure_transfer_poll_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.transfer_poll_running {
            return;
        }
        self.transfer_poll_running = true;
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                let mut keep = false;
                let res = weak_win.update(cx, |_, _, cx| {
                    let _ = this.update(cx, |t, cx| {
                        keep = t.active_transfer_label.is_some();
                        if !keep {
                            t.transfer_poll_running = false;
                        }
                        cx.notify();
                    });
                });
                if res.is_err() || !keep {
                    let _ = this.update(cx, |t, _| {
                        t.transfer_poll_running = false;
                    });
                    break;
                }
            }
        })
        .detach();
    }

    pub fn toggle_toolbar_overflow(&mut self, cx: &mut Context<Self>) {
        self.show_toolbar_overflow = !self.show_toolbar_overflow;
        if self.show_toolbar_overflow {
            self.show_help = false;
            self.show_settings = false;
            self.show_filter_overflow = false;
            self.show_sort_menu = false;
            self.show_video_enhance_menu = false;
        }
        cx.notify();
    }

    pub fn toggle_filter_overflow(&mut self, cx: &mut Context<Self>) {
        self.show_filter_overflow = !self.show_filter_overflow;
        if self.show_filter_overflow {
            self.show_help = false;
            self.show_settings = false;
            self.show_toolbar_overflow = false;
            self.show_sort_menu = false;
            self.show_video_enhance_menu = false;
            self.context_menu_pos = None;
        }
        cx.notify();
    }

    pub fn toggle_sort_menu(&mut self, cx: &mut Context<Self>) {
        self.show_sort_menu = !self.show_sort_menu;
        if self.show_sort_menu {
            self.show_help = false;
            self.show_settings = false;
            self.show_toolbar_overflow = false;
            self.show_filter_overflow = false;
            self.show_video_enhance_menu = false;
            self.context_menu_pos = None;
        }
        cx.notify();
    }

    pub fn refresh_file_assoc_status(&mut self, cx: &mut Context<Self>) {
        self.file_assoc_probe_seq = self.file_assoc_probe_seq.wrapping_add(1);
        let seq = self.file_assoc_probe_seq;
        self.file_assoc_probing = true;
        let inc_raw = self.config.file_assoc_include_raw;
        let inc_vid = self.config.file_assoc_include_video;
        let scope = self.config.file_assoc_scope;
        cx.spawn(async move |this, cx| {
            let (registered, ctx_menu, statuses) = cx
                .background_executor()
                .spawn(async move {
                    let registered = file_assoc::is_registered();
                    let ctx_menu = file_assoc::is_context_menu_registered();
                    let statuses = file_assoc::query_format_statuses(inc_raw, inc_vid, scope);
                    (registered, ctx_menu, statuses)
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                if t.file_assoc_probe_seq != seq {
                    return;
                }
                t.file_assoc_probing = false;
                t.file_assoc_registered = registered;
                t.context_menu_registered = ctx_menu;
                t.startup_assoc_probed = true;
                t.format_assoc_statuses = statuses;
                cx.notify();
            });
        })
        .detach();
    }

    fn schedule_file_assoc_recheck(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            for wait_ms in [2500u64, 4000u64, 5000u64] {
                cx.background_executor()
                    .timer(Duration::from_millis(wait_ms))
                    .await;
                let keep = this
                    .update(cx, |t, cx| {
                        if t.show_settings && t.settings_tab == SettingsTab::FileAssoc {
                            t.refresh_file_assoc_status(cx);
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn toggle_file_assoc_raw(&mut self, cx: &mut Context<Self>) {
        self.config.file_assoc_include_raw = !self.config.file_assoc_include_raw;
        self.config.save();
        self.refresh_file_assoc_status(cx);
    }

    pub fn toggle_file_assoc_video(&mut self, cx: &mut Context<Self>) {
        self.config.file_assoc_include_video = !self.config.file_assoc_include_video;
        self.config.save();
        self.refresh_file_assoc_status(cx);
    }

    pub fn set_file_assoc_scope(
        &mut self,
        scope: file_assoc::FileAssocScope,
        cx: &mut Context<Self>,
    ) {
        if self.config.file_assoc_scope == scope {
            return;
        }
        self.config.file_assoc_scope = scope;
        self.config.save();
        self.refresh_file_assoc_status(cx);
    }

    pub fn toggle_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.file_assoc_busy {
            return;
        }
        let removing = self.context_menu_registered;
        self.file_assoc_busy = true;
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            if removing {
                file_assoc::unregister_context_menu()
            } else {
                file_assoc::register_context_menu()
            }
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |t, cx| {
                t.file_assoc_busy = false;
                match (removing, res) {
                    (true, Ok(())) => {
                        t.context_menu_registered = false;
                        t.show_toast("已移除资源管理器右键菜单", cx);
                    }
                    (true, Err(e)) => t.show_toast(format!("移除右键菜单失败: {e}"), cx),
                    (false, Ok(())) => {
                        t.context_menu_registered = true;
                        t.show_toast("已开启资源管理器右键菜单", cx);
                    }
                    (false, Err(e)) => t.show_toast(format!("开启右键菜单失败: {e}"), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn register_default_app(&mut self, open_settings: bool, cx: &mut Context<Self>) {
        if self.file_assoc_busy {
            return;
        }
        self.file_assoc_busy = true;
        let include_raw = self.config.file_assoc_include_raw;
        let include_video = self.config.file_assoc_include_video;
        let scope = self.config.file_assoc_scope;
        cx.notify();

        // Run all COM (IShellLinkW), SHChangeNotify, and ShellExecuteW calls on a background
        // thread so Win32 never pumps messages re-entrantly into GPUI's borrowed Window/App.
        let task = cx.background_executor().spawn(async move {
            let n = file_assoc::register_file_associations(include_raw, include_video, scope)?;
            if open_settings {
                let _ = file_assoc::open_windows_default_apps();
            }
            Ok::<usize, anyhow::Error>(n)
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |t, cx| {
                t.file_assoc_busy = false;
                match res {
                    Ok(n) => {
                        t.refresh_file_assoc_status(cx);
                        if open_settings {
                            t.schedule_file_assoc_recheck(cx);
                            t.show_toast(
                                format!("已注册 {n} 种格式并打开系统默认应用"),
                                cx,
                            );
                        } else {
                            t.show_toast(format!("已更新注册表列表（共 {n} 种格式）"), cx);
                        }
                    }
                    Err(e) => t.show_toast(format!("注册失败: {e}"), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn unregister_default_app(&mut self, cx: &mut Context<Self>) {
        if self.file_assoc_busy {
            return;
        }
        self.file_assoc_busy = true;
        cx.notify();

        let task = cx
            .background_executor()
            .spawn(async move { file_assoc::unregister_file_associations() });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |t, cx| {
                t.file_assoc_busy = false;
                match res {
                    Ok(()) => {
                        t.refresh_file_assoc_status(cx);
                        t.show_toast("已取消 LumeView 文件关联注册", cx);
                    }
                    Err(e) => t.show_toast(format!("取消失败: {e}"), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_default_apps_settings(&mut self, cx: &mut Context<Self>) {
        let task = cx
            .background_executor()
            .spawn(async move { file_assoc::open_windows_default_apps() });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |t, cx| match res {
                Ok(()) => {
                    t.schedule_file_assoc_recheck(cx);
                    t.show_toast("已打开 Windows 默认应用设置", cx);
                }
                Err(e) => t.show_toast(format!("打开失败: {e}"), cx),
            });
        })
        .detach();
    }

    pub fn set_slideshow_interval(&mut self, secs: f32, cx: &mut Context<Self>) {
        self.config.slideshow_interval_secs = secs.clamp(0.5, 60.0);
        self.config.save();
        self.show_toast(format!("幻灯片间隔: {secs:.1}s"), cx);
        cx.notify();
    }

    pub fn toggle_wrap_around(&mut self, cx: &mut Context<Self>) {
        self.config.wrap_around = !self.config.wrap_around;
        self.config.save();
        cx.notify();
    }

    pub fn set_start_minimal(&mut self, minimal: bool, cx: &mut Context<Self>) {
        if self.config.start_minimal == minimal {
            return;
        }
        self.config.start_minimal = minimal;
        self.config.save();
        self.show_toast(
            if minimal {
                "打开图片将默认以极简模式启动"
            } else {
                "打开图片将默认以专业模式启动"
            },
            cx,
        );
        cx.notify();
    }

    pub fn promote_to_enhanced(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.minimal_mode {
            return;
        }
        self.minimal_mode = false;
        self.minimal_pill_visible = false;
        self.minimal_pill_hovered = false;
        self.cache.set_derive_thumbs(self.config.show_gallery);
        if let Some(dir) = self.current_dir.clone() {
            if self.folder_tree.root.is_none() {
                self.folder_tree.set_root(dir);
            } else {
                self.folder_tree.sync_to_dir(&dir);
            }
        }
        if self.config.show_gallery {
            if let Some(idx) = self.current_index {
                self.request_visible_thumbs(idx);
                self.center_gallery_on(idx);
                self.ensure_poll_loop(window, cx);
            }
        }
        cx.notify();
    }

    pub fn set_minimal_mode(
        &mut self,
        minimal: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.minimal_mode == minimal {
            return;
        }
        if minimal {
            if self.compare_active {
                self.exit_compare_mode(window, cx);
            }
            self.minimal_mode = true;
            self.minimal_pill_visible = false;
            self.minimal_pill_hovered = false;
            self.cache.set_derive_thumbs(false);
            self.show_clean_mode = false;
            self.show_toolbar_overflow = false;
            self.show_filter_overflow = false;
            self.show_sort_menu = false;
            self.show_video_enhance_menu = false;
            self.show_quick_archive = false;
            self.color_picker_active = false;
            self.sampled_color = None;
            self.gallery_selection.clear();
            self.show_toast("已切换至极简模式（按 E 展开专业模式）", cx);
            cx.notify();
        } else {
            self.promote_to_enhanced(window, cx);
            self.show_toast("已切换至专业模式（按 E 返回极简模式）", cx);
        }
    }

    pub fn toggle_minimal_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_minimal_mode(!self.minimal_mode, window, cx);
    }

    pub fn toggle_default_folder_tree(&mut self, cx: &mut Context<Self>) {
        self.config.show_folder_tree = !self.config.show_folder_tree;
        self.config.save();
        cx.notify();
    }

    pub fn toggle_ui_animations(&mut self, cx: &mut Context<Self>) {
        self.config.ui_animations = !self.config.ui_animations;
        if !self.config.ui_animations {
            self.icon_anims.clear();
        }
        self.config.save();
        cx.notify();
    }

    pub fn trigger_icon_anim(
        &mut self,
        id: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.config.ui_animations {
            return;
        }
        self.icon_anims.insert(id, Instant::now());
        self.ensure_icon_anim_loop(window, cx);
        cx.notify();
    }

    pub fn icon_anim_progress(&self, id: &'static str) -> f32 {
        if !self.config.ui_animations {
            return 0.0;
        }
        let Some(&started) = self.icon_anims.get(id) else {
            return 0.0;
        };
        let dur_ms = crate::icons::ICON_ANIM_DURATION_MS as f32;
        let elapsed_ms = started.elapsed().as_secs_f32() * 1000.0;
        if elapsed_ms >= dur_ms {
            0.0
        } else {
            (elapsed_ms / dur_ms).clamp(0.0, 1.0)
        }
    }

    fn ensure_icon_anim_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.icon_anim_loop_running || self.icon_anims.is_empty() {
            return;
        }
        self.icon_anim_loop_running = true;
        let weak_win = window.window_handle();
        let dur = Duration::from_millis(crate::icons::ICON_ANIM_DURATION_MS);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(21))
                    .await;

                let mut keep_going = false;
                let res = weak_win.update(cx, |_, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let now = Instant::now();
                        this.icon_anims
                            .retain(|_, started| now.saturating_duration_since(*started) < dur);
                        keep_going = this.config.ui_animations && !this.icon_anims.is_empty();
                        if !keep_going {
                            this.icon_anim_loop_running = false;
                        }
                        cx.notify();
                    });
                });
                if res.is_err() || !keep_going {
                    let _ = this.update(cx, |this, _| this.icon_anim_loop_running = false);
                    break;
                }
            }
        })
        .detach();
    }

    pub fn toggle_pair_raw_jpg(&mut self, cx: &mut Context<Self>) {
        self.config.pair_raw_jpg = !self.config.pair_raw_jpg;
        self.config.save();
        self.show_toast(
            if self.config.pair_raw_jpg {
                "RAW+JPG 同名联动: 开"
            } else {
                "RAW+JPG 同名联动: 关"
            },
            cx,
        );
        cx.notify();
    }

    fn current_dir_favorite_export_items(&self) -> Vec<(PathBuf, Option<PathBuf>)> {
        let show_raw = self.effective_show_raw();
        let pair_raw = self.config.pair_raw_jpg;
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for e in &self.all_entries {
            if (show_raw || !e.is_raw()) && self.favorites.contains(&e.fav_key) {
                if seen.insert(e.path.clone()) {
                    let companion = if pair_raw {
                        e.companion_raw
                            .clone()
                            .filter(|raw| !self.favorites.contains(&fav_key_for_path(raw)))
                    } else {
                        None
                    };
                    out.push((e.path.clone(), companion));
                }
            }
        }
        out
    }

    /// Exports all favorited media in the current folder (plus companion RAWs if paired) to a chosen folder.
    pub fn export_favorites_to_folder(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let items = self.current_dir_favorite_export_items();
        if items.is_empty() {
            self.show_toast("当前文件夹暂无已收藏项（按 Q 收藏）", cx);
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择收藏导出目标文件夹".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(dest_dir) = paths.into_iter().next() {
                    let dest_label = dest_dir
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| dest_dir.display().to_string());
                    let res = cx
                        .background_executor()
                        .spawn(async move {
                            transfer_files_to_dir(&items, &dest_dir, false)
                                .map_err(|e| format!("{e:#}"))
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| match res {
                        Ok(s) => {
                            let raw_part = if s.raw_transferred > 0 {
                                format!(" (+{} RAW)", s.raw_transferred)
                            } else {
                                String::new()
                            };
                            let skip_part = if s.skipped > 0 {
                                format!("，跳过 {} 已存在", s.skipped)
                            } else {
                                String::new()
                            };
                            let fail_part = if s.failed > 0 {
                                format!("，失败 {}", s.failed)
                            } else {
                                String::new()
                            };
                            this.show_toast(
                                format!(
                                    "已导出 {} 张收藏{raw_part} 至 {dest_label}{skip_part}{fail_part}",
                                    s.transferred
                                ),
                                cx,
                            );
                        }
                        Err(e) => this.show_toast(format!("导出失败: {e}"), cx),
                    });
                }
            }
        })
        .detach();
    }

    /// Writes standard `xmp:Rating="5"` sidecars beside all favorited photos in the current folder.
    pub fn write_favorites_xmp(&mut self, cx: &mut Context<Self>) {
        let items = self.current_dir_favorite_export_items();
        if items.is_empty() {
            self.show_toast("当前文件夹暂无已收藏项（按 Q 收藏）", cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            let (ok_count, fail_count) = cx
                .background_executor()
                .spawn(async move {
                    let mut written = 0usize;
                    let mut failed = 0usize;
                    let mut seen_xmp = HashSet::new();
                    for (primary, companion_raw) in items {
                        // Prefer RAW path when paired so XMP targets the RAW stem; both share the same stem.
                        let target = companion_raw.unwrap_or(primary);
                        let xmp = target.with_extension("xmp");
                        if !seen_xmp.insert(xmp) {
                            continue;
                        }
                        match write_xmp_rating(&target, 5) {
                            Ok(_) => written += 1,
                            Err(_) => failed += 1,
                        }
                    }
                    (written, failed)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if fail_count == 0 {
                    this.show_toast(
                        format!("已为 {ok_count} 项收藏写入 XMP 5★ 评分文件"),
                        cx,
                    );
                } else {
                    this.show_toast(
                        format!("XMP 写入完成：成功 {ok_count}，失败 {fail_count}"),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    // ---- Quick Archive 1..9 panel ----

    pub fn toggle_quick_archive(&mut self, cx: &mut Context<Self>) {
        self.show_quick_archive = !self.show_quick_archive;
        if self.show_quick_archive {
            self.show_settings = false;
            self.show_help = false;
            self.show_toolbar_overflow = false;
            self.rename_active = false;
        }
        cx.notify();
    }

    pub fn toggle_quick_archive_move(&mut self, cx: &mut Context<Self>) {
        self.config.quick_archive_move = !self.config.quick_archive_move;
        self.config.save();
        cx.notify();
    }

    pub fn quick_archive_bind_slot(
        &mut self,
        slot: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if slot >= 9 {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(format!("为快捷归档槽位 {} 选择目标目录", slot + 1).into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(dir) = paths.into_iter().next() {
                    let dir_str = dir.to_string_lossy().into_owned();
                    let _ = this.update(cx, |this, cx| {
                        if slot < this.config.quick_archive_dirs.len() {
                            this.config.quick_archive_dirs[slot] = dir_str;
                        } else {
                            this.config.quick_archive_dirs.push(dir_str);
                        }
                        this.config.sanitize();
                        this.config.save();
                        this.show_toast(format!("已绑定归档槽位 {}", slot + 1), cx);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    pub fn quick_archive_clear_slot(&mut self, slot: usize, cx: &mut Context<Self>) {
        if slot < self.config.quick_archive_dirs.len() {
            self.config.quick_archive_dirs.remove(slot);
            self.config.save();
            cx.notify();
        }
    }

    pub fn quick_archive_run_slot(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_active {
            self.show_toast("请先退出对比模式再归档单张文件", cx);
            return;
        }
        let Some(dest_str) = self.config.quick_archive_dirs.get(slot).cloned() else {
            self.quick_archive_bind_slot(slot, window, cx);
            return;
        };
        let Some(idx) = self.current_index else {
            self.show_toast("当前没有可归档的媒体文件", cx);
            return;
        };
        let entry = self.entries[idx].clone();
        let move_files = self.config.quick_archive_move;
        let companion = if self.config.pair_raw_jpg {
            entry.companion_raw.clone()
        } else {
            None
        };
        let dest_dir = PathBuf::from(&dest_str);
        let dest_label = dest_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(dest_str);

        if move_files {
            let was_active_video = self
                .active_video
                .as_ref()
                .is_some_and(|p| p.path() == entry.path.as_path());
            if was_active_video {
                self.clear_active_video(window, cx);
            }
            if self.compare_players.contains_key(&entry.path)
                || self.compare_video_frames.contains_key(&entry.path)
            {
                self.release_compare_video_entry(&entry.path, window, cx);
            }
        }

        let res = transfer_files_to_dir(&[(entry.path.clone(), companion.clone())], &dest_dir, move_files);
        match res {
            Ok(s) if s.transferred > 0 => {
                let verb = if move_files { "已移动" } else { "已复制" };
                let raw_note = if s.raw_transferred > 0 {
                    " (+同名 RAW)"
                } else {
                    ""
                };
                if move_files {
                    self.remove_paths_from_state(&entry.path, companion.as_deref(), Some(idx), window, cx);
                }
                self.show_toast(
                    format!("{verb} {}{raw_note} → {dest_label}", entry.name),
                    cx,
                );
            }
            Ok(s) if s.skipped > 0 => {
                self.show_toast(format!("目标目录已存在同名文件: {}", entry.name), cx);
            }
            Ok(_) => self.show_toast("归档失败", cx),
            Err(e) => self.show_toast(format!("归档失败: {e}"), cx),
        }
    }

    // ---- Quick Rename (F2) ----

    pub fn open_rename_dialog(&mut self, cx: &mut Context<Self>) {
        if self.compare_active {
            self.show_toast("请先退出对比模式再重命名", cx);
            return;
        }
        let Some(entry) = self.current_entry() else {
            return;
        };
        let stem = entry
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| entry.name.clone());
        let ext = entry
            .path
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.rename_stem = stem;
        self.rename_ext = ext;
        self.rename_active = true;
        self.show_settings = false;
        self.show_help = false;
        self.show_quick_archive = false;
        self.show_toolbar_overflow = false;
        cx.notify();
    }

    pub fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.rename_active = false;
        cx.notify();
    }

    pub fn commit_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.rename_active {
            return;
        }
        let Some(idx) = self.current_index else {
            self.rename_active = false;
            cx.notify();
            return;
        };
        let entry = self.entries[idx].clone();
        let companion = if self.config.pair_raw_jpg {
            entry.companion_raw.clone()
        } else {
            None
        };
        let was_active_video = self
            .active_video
            .as_ref()
            .is_some_and(|p| p.path() == entry.path.as_path());
        if was_active_video {
            self.clear_active_video(window, cx);
        }

        match rename_media_with_companion(&entry.path, companion.as_deref(), &self.rename_stem) {
            Ok((new_primary, new_raw)) => {
                self.rename_active = false;
                let dropped = self.cache.remove_path(&entry.path);
                for img in dropped {
                    cx.drop_image(img, Some(window));
                }
                if let Some(old_raw) = companion.as_ref() {
                    for img in self.cache.remove_path(old_raw) {
                        cx.drop_image(img, Some(window));
                    }
                }
                // Preserve favorite status across rename.
                if self.favorites.remove(&entry.fav_key) {
                    self.favorites.insert(fav_key_for_path(&new_primary));
                    save_favorites(&self.favorites);
                }
                if let (Some(old_raw), Some(nr)) = (companion.as_ref(), new_raw.as_ref()) {
                    let old_rk = fav_key_for_path(old_raw);
                    if self.favorites.remove(&old_rk) {
                        self.favorites.insert(fav_key_for_path(nr));
                        save_favorites(&self.favorites);
                    }
                }
                let new_name = new_primary
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let raw_note = if new_raw.is_some() {
                    " (+同名 RAW)"
                } else {
                    ""
                };
                if let Some(dir) = self.current_dir.clone() {
                    self.load_directory_async(dir, Some(new_primary), false, window, cx);
                }
                self.show_toast(format!("已重命名为 {new_name}{raw_note}"), cx);
                cx.notify();
            }
            Err(e) => {
                if was_active_video {
                    self.select_index(idx, window, cx);
                }
                self.show_toast(format!("{e}"), cx);
            }
        }
    }

    fn remove_paths_from_state(
        &mut self,
        primary: &Path,
        companion_raw: Option<&Path>,
        entry_idx: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for p in std::iter::once(primary).chain(companion_raw) {
            let dropped = self.cache.remove_path(p);
            for img in dropped {
                cx.drop_image(img, Some(window));
            }
            self.compare_selection.remove(p);
            if self.selection_anchor.as_deref() == Some(p) {
                self.selection_anchor = None;
            }
            self.compare_anim_frames.remove(p);
            self.compare_anim_deadlines.remove(p);
            self.all_entries.retain(|e| e.path.as_path() != p);
            if self.favorites.remove(&fav_key_for_path(p)) {
                save_favorites(&self.favorites);
            }
        }
        attach_raw_companions(&mut self.all_entries);
        self.ext_summary = summarize_extensions(&self.all_entries);
        self.refresh_fav_count();

        let prev_idx = entry_idx
            .or_else(|| self.entries.iter().position(|e| e.path.as_path() == primary))
            .unwrap_or(0);
        self.entries
            .retain(|e| e.path.as_path() != primary && companion_raw.is_none_or(|r| e.path.as_path() != r));
        if self.entries.is_empty() {
            self.current_index = None;
            self.clear_active_image(window, cx);
            self.clear_active_video(window, cx);
            self.folder_empty_message = Some("此文件夹已无匹配的图片或视频文件".to_string());
            self.update_window_title(window);
            cx.notify();
        } else {
            let next_idx = prev_idx.min(self.entries.len() - 1);
            self.select_index(next_idx, window, cx);
        }
    }

    pub fn set_max_cache_mb(&mut self, mb: usize, cx: &mut Context<Self>) {
        let clamped = mb.clamp(64, 8192);
        self.config.max_cache_mb = clamped;
        self.config.save();
        self.cache.set_max_cache_mb(clamped);
        self.show_toast(format!("缓存上限已设为 {clamped} MB"), cx);
        cx.notify();
    }

    pub fn toggle_folder_tree(&mut self, cx: &mut Context<Self>) {
        self.folder_tree_resizing = false;
        self.config.show_folder_tree = !self.config.show_folder_tree;
        self.config.save();
        cx.notify();
    }

    pub fn folder_tree_toggle_expand(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.folder_tree.toggle_expand(&path);
        cx.notify();
    }

    pub fn folder_tree_select(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !path.is_dir() {
            self.show_toast("文件夹不存在或无法访问", cx);
            self.folder_tree.refresh();
            cx.notify();
            return;
        }
        if self.compare_active {
            self.compare_active = false;
            self.compare_dragging = false;
            self.release_all_compare_resources(window, cx);
        }
        self.folder_tree.sync_to_dir(&path);
        // On narrow/portrait remote screens, auto-close the overlay folder drawer after picking a folder.
        if self.last_window_width < 780.0 && self.config.show_folder_tree {
            self.config.show_folder_tree = false;
        }
        self.load_directory_into_view(path, window, cx);
    }

    pub fn folder_tree_go_up(&mut self, cx: &mut Context<Self>) {
        self.folder_tree.go_up();
        cx.notify();
    }

    pub fn folder_tree_set_sort(&mut self, sort_by: FolderSortBy, cx: &mut Context<Self>) {
        if self.config.folder_tree_sort_by == sort_by {
            self.config.folder_tree_sort_desc = !self.config.folder_tree_sort_desc;
        } else {
            self.config.folder_tree_sort_by = sort_by;
            self.config.folder_tree_sort_desc = matches!(sort_by, FolderSortBy::Modified);
        }
        self.folder_tree
            .set_sort(self.config.folder_tree_sort_by, self.config.folder_tree_sort_desc);
        self.config.save();
        cx.notify();
    }

    pub fn folder_tree_refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.folder_tree.refresh();
        if let Some(dir) = self.current_dir.clone() {
            if dir.is_dir() {
                let cur_path = self.current_entry().map(|e| e.path.clone());
                self.load_directory_async(dir, cur_path, false, window, cx);
            }
        }
        self.show_toast("目录已刷新", cx);
        cx.notify();
    }

    /// Prompts for a custom `ffmpeg.exe` or folder path and reloads video tooling live.
    pub fn pick_ffmpeg_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: false,
            prompt: Some("选择 ffmpeg.exe 或所在目录".into()),
        });
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(chosen) = paths.into_iter().next() {
                    let chosen_str = chosen.to_string_lossy().into_owned();
                    let _ = weak_win.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.config.ffmpeg_path = Some(chosen_str);
                            this.config.save();
                            this.reload_video_tools(window, cx);
                        });
                    });
                }
            }
        })
        .detach();
    }

    pub fn clear_ffmpeg_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.ffmpeg_path = None;
        self.config.save();
        self.reload_video_tools(window, cx);
    }

    fn reload_video_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tools = find_video_tools(self.config.ffmpeg_path.as_deref());
        self.video_tools = tools.clone();
        self.cache.set_video_tools(tools.clone());
        self.refresh_local_component_status(cx);
        if let Some(t) = tools {
            self.show_toast(format!("已检测到 FFmpeg: {}", t.ffmpeg.display()), cx);
            if let Some(idx) = self.current_index {
                if self.entries.get(idx).is_some_and(ImageEntry::is_video) {
                    self.select_index(idx, window, cx);
                }
            }
        } else {
            self.show_toast("未在指定路径或系统环境中找到 ffmpeg / ffprobe", cx);
        }
        cx.notify();
    }

    pub fn handle_tree_resize_start(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        self.folder_tree_resizing = true;
        self.dragging = false;
        self.compare_dragging = false;
        self.folder_tree_resize_start_x = f32::from(event.position.x);
        self.folder_tree_resize_start_width = self.config.folder_tree_width;
        cx.stop_propagation();
    }

    pub fn handle_tree_resize_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.folder_tree_resizing {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.folder_tree_resizing = false;
            self.config.save();
            return;
        }
        let dx = f32::from(event.position.x) - self.folder_tree_resize_start_x;
        let raw_w = self.folder_tree_resize_start_width + dx;
        if raw_w < 110.0 {
            self.folder_tree_resizing = false;
            self.config.show_folder_tree = false;
            self.config.folder_tree_width = self.folder_tree_resize_start_width.max(180.0);
            self.config.save();
            cx.notify();
            return;
        }
        let next_w = raw_w.clamp(160.0, 520.0);
        if (next_w - self.config.folder_tree_width).abs() >= 0.5 {
            self.config.folder_tree_width = next_w;
            cx.notify();
        }
    }

    /// Global mouse-move handler on the root container: keeps active drags alive across
    /// panel boundaries and immediately releases any drag if the left button is no longer held.
    pub fn handle_root_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let left_held = event.pressed_button == Some(MouseButton::Left);
        if !left_held {
            let mut changed = false;
            if self.folder_tree_resizing {
                self.folder_tree_resizing = false;
                self.config.save();
                changed = true;
            }
            if self.dragging {
                self.dragging = false;
                changed = true;
            }
            if self.compare_dragging || self.compare_wipe_dragging {
                self.compare_dragging = false;
                self.compare_wipe_dragging = false;
                changed = true;
            }
            self.gallery_drag_pending = None;
            if changed {
                cx.notify();
            }
            self.update_minimal_pill_for_cursor(event, window, cx);
            return;
        }
        if let Some((drag_idx, (sx, sy))) = self.gallery_drag_pending {
            let dx = f32::from(event.position.x) - sx;
            let dy = f32::from(event.position.y) - sy;
            if dx.hypot(dy) >= 6.0 {
                self.gallery_drag_pending = None;
                self.begin_gallery_ole_drag(drag_idx, window, cx);
                return;
            }
        }
        if self.folder_tree_resizing {
            self.handle_tree_resize_move(event, window, cx);
        } else if self.compare_dragging || self.compare_wipe_dragging {
            self.handle_compare_mouse_move(event, window, cx);
        } else if self.dragging {
            self.handle_canvas_mouse_move(event, window, cx);
        }
    }

    /// Global mouse-up handler on the root container so releasing outside the canvas
    /// never leaves an image stuck following the cursor (and completes fast edge swipes).
    pub fn handle_root_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((sx, sy)) = self.swipe_start_pos.take() {
            let dx = f32::from(event.position.x) - sx;
            let dy = f32::from(event.position.y) - sy;
            if dx.abs() >= 56.0 && dx.abs() > dy.abs() * 1.35 && self.entries.len() > 1 {
                self.navigate(if dx < 0.0 { 1 } else { -1 }, window, cx);
                return;
            }
        }
        let mut changed = false;
        if self.folder_tree_resizing {
            self.folder_tree_resizing = false;
            self.config.save();
            changed = true;
        }
        if self.dragging {
            self.dragging = false;
            changed = true;
        }
        if self.compare_dragging || self.compare_wipe_dragging {
            self.compare_dragging = false;
            self.compare_wipe_dragging = false;
            changed = true;
        }
        self.gallery_drag_pending = None;
        if changed {
            cx.notify();
        }
    }

    pub fn save_as_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some((disp_img, _, _)) = self.displayed_image() else {
            self.show_toast("当前没有可保存的图片", cx);
            return;
        };
        let Some(entry) = self.current_entry() else {
            return;
        };
        let src_path = entry.path.clone();
        let needs_full_decode = self.active_video.is_none()
            && self.active_image.as_ref().is_some_and(|d| d.is_progressive_proxy);
        let transform = self.transform;
        let dir = entry
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let stem = entry
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "image".to_string());
        let suggested = if self.transform.is_identity() {
            format!("{stem}_export.png")
        } else {
            format!("{stem}_edited.png")
        };
        let frame_idx = self.current_frame;
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(dest))) = rx.await {
                let save_res = cx
                    .background_executor()
                    .spawn(async move {
                        let target_img = if needs_full_decode {
                            let full = decode_full(&src_path).map_err(|e| format!("{e:#}"))?;
                            if transform.is_identity() {
                                full.render_image
                            } else {
                                apply_view_transform(&full, transform).0
                            }
                        } else {
                            disp_img
                        };
                        save_frame_to_path(&target_img, frame_idx, &dest)
                            .map(|()| dest)
                            .map_err(|e| format!("{e:#}"))
                    })
                    .await;
                let _ = this.update(cx, |this, cx| match save_res {
                    Ok(p) => {
                        let name = p
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        this.show_toast(format!("已保存: {name}"), cx);
                    }
                    Err(e) => this.show_toast(format!("保存失败: {e}"), cx),
                });
            }
        })
        .detach();
    }

    fn clear_active_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((ov, _, _)) = self.transformed_override.take() {
            cx.drop_image(ov, Some(window));
        }
        self.active_image = None;
        self.transform.reset();
        self.current_frame = 0;
        self.sampled_color = None;
    }

    fn clear_active_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let frame = self.video_frame.take().map(|(img, _, _)| img);
        if let Some(mut player) = self.active_video.take() {
            if let Some(pimg) = player.take_current_image() {
                if frame.as_ref().is_none_or(|f| !Arc::ptr_eq(f, &pimg)) {
                    cx.drop_image(pimg, Some(window));
                }
            }
            drop(player);
        }
        if let Some(img) = frame {
            cx.drop_image(img, Some(window));
        }
        self.video_error = None;
        self.video_awaiting_frame = false;
    }

    pub fn select_index(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.select_index_with_resume(index, None, false, window, cx);
    }

    fn select_index_with_resume(
        &mut self,
        index: usize,
        mpv_resume: Option<(Duration, bool)>,
        preserve_enhance_menu: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index >= self.entries.len() {
            return;
        }
        if !preserve_enhance_menu {
            self.show_video_enhance_menu = false;
        }
        if let Some(prev) = self.current_index {
            if index > prev {
                self.browse_direction = 1;
            } else if index < prev {
                self.browse_direction = -1;
            }
        }
        self.current_index = Some(index);
        self.load_error = None;
        self.video_error = None;
        self.current_frame = 0;
        self.sampled_color = None;

        if let Some((ov, _, _)) = self.transformed_override.take() {
            cx.drop_image(ov, Some(window));
        }
        if let Some((dov, _, _)) = self.diag_override.take() {
            cx.drop_image(dov, Some(window));
        }
        self.transform.reset();

        if !self.config.lock_zoom {
            self.viewport.reset_to_mode(self.config.zoom_mode);
        }

        let target_path = self.entries[index].path.clone();
        let is_video = self.entries[index].is_video();
        let gen_id = self.cache.bump_generation();

        if is_video {
            self.pending_active_decode = None;
            self.loading_badge_visible = true;
            self.loading_started_at = None;
            if !self.startup_tools_probed {
                let tools = find_video_tools(self.config.ffmpeg_path.as_deref());
                self.video_tools = tools.clone();
                self.cache.set_video_tools(tools);
                self.mpv_dll_path = find_libmpv(self.config.mpv_path.as_deref());
                self.startup_tools_probed = true;
            }
            self.cache.set_active_target(None);
            self.active_image = None;
            self.clear_active_video(window, cx);
            self.video_open_seq = self.video_open_seq.wrapping_add(1);
            let open_seq = self.video_open_seq;

            // 1. Prefer dynamic `libmpv-2.dll` (zero-copy D3D11VA + audio + native HDR) when enabled.
            let mut mpv_fallback_reason: Option<String> = None;
            let try_mpv = self.config.video_engine == VideoEnginePreference::Auto
                && !self.compare_active;
            if try_mpv {
                if let Some(dll_path) = self.mpv_dll_path.clone() {
                    if let Some(parent_hwnd) = extract_window_hwnd(window) {
                        let (start_pos, start_paused) = match mpv_resume {
                            Some((pos, paused)) => (Some(pos), paused),
                            None => (None, false),
                        };
                        let opts = MpvOpenOptions {
                            looping: self.config.video_loop,
                            muted: self.config.video_muted,
                            volume: self.config.video_volume,
                            speed: self.video_speed,
                            hwdec: self.config.video_hwdec,
                            hdr_passthrough: self.config.video_hdr_passthrough,
                            hdr_hint_mode: self.config.video_hdr_hint_mode,
                            sr_mode: self.config.video_sr_mode,
                            rtx_hdr: self.config.video_rtx_hdr,
                            interp_mode: self.config.video_interp_mode,
                            start_pos,
                            start_paused,
                        };
                        match MpvPlayer::open(target_path.clone(), &dll_path, parent_hwnd, opts) {
                            Ok(mut mpv) => {
                                let open_notice = mpv.take_pending_notice();
                                self.loading_active = false;
                                self.active_video = Some(ActiveVideoPlayer::Mpv(mpv));
                                let compact = self.last_window_width < 780.0;
                                let show_bar = !self.show_clean_mode;
                                self.sync_active_mpv_bounds(compact, show_bar);
                                self.ensure_video_poll_loop(window, cx);
                                if let Some(note) = open_notice {
                                    self.show_toast(note, cx);
                                }
                            }
                            Err(err) => {
                                mpv_fallback_reason = Some(format!("{err:#}"));
                            }
                        }
                    }
                }
            }

            // 2. Fallback to enhanced FFmpeg (D3D11VA + HDR→SDR tone-mapping) when libmpv unavailable.
            if self.active_video.is_none() {
                self.show_video_enhance_menu = false;
                if let Some(tools) = self.video_tools.clone() {
                    if let Some(reason) = mpv_fallback_reason {
                        self.show_toast(format!("libmpv 启动失败，已回退 FFmpeg: {reason}"), cx);
                    }
                    self.loading_active = true;
                    let vp_longest = (self.viewport_size.0.max(self.viewport_size.1)
                        * self.device_scale)
                        .round() as u32;
                    let max_dim = if vp_longest >= 480 {
                        vp_longest.clamp(960, 2560)
                    } else {
                        recommended_video_max_dim(1)
                    };
                    let looping = self.config.video_loop;
                    let hwdec = self.config.video_hwdec;
                    let weak_win = window.window_handle();
                    cx.spawn(async move |this, cx| {
                        let res = cx
                            .background_executor()
                            .spawn(async move {
                                VideoPlayer::open_with_options(
                                    target_path,
                                    tools,
                                    max_dim,
                                    looping,
                                    hwdec,
                                )
                            })
                            .await;
                        let _ = weak_win.update(cx, |_, window, cx| {
                            let _ = this.update(cx, |t, cx| {
                                if t.video_open_seq != open_seq {
                                    drop(res);
                                    return;
                                }
                                t.loading_active = false;
                                match res {
                                    Ok(mut player) => {
                                        player.set_speed(t.video_speed);
                                        if t.compare_active {
                                            player.pause();
                                        } else {
                                            t.video_awaiting_frame = true;
                                        }
                                        t.active_video = Some(ActiveVideoPlayer::Ffmpeg(player));
                                        t.update_window_title(window);
                                        if !t.compare_active {
                                            t.ensure_video_poll_loop(window, cx);
                                        }
                                    }
                                    Err(err) => {
                                        t.video_error = Some(format!("{err:#}"));
                                    }
                                }
                                cx.notify();
                            });
                        });
                    })
                    .detach();
                } else {
                    self.loading_active = false;
                    self.video_error = Some(
                        mpv_fallback_reason
                            .unwrap_or_else(|| missing_video_tools_message().to_string()),
                    );
                }
            }
        } else {
            self.video_open_seq = self.video_open_seq.wrapping_add(1);
            self.clear_active_video(window, cx);
            self.cache.set_active_target(Some(&target_path));
            let screen_dim = self.recommended_screen_decode_dim();
            let now = Instant::now();
            let rapid_burst = self
                .last_image_switch_at
                .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(140));
            self.last_image_switch_at = Some(now);
            if let Some(cached) = self.cache.get(&target_path) {
                self.pending_active_decode = None;
                self.loading_active = false;
                self.loading_badge_visible = false;
                self.loading_started_at = None;
                self.active_image = Some(cached);
                self.rebuild_diag_override(window, cx);
                self.ensure_animation_loop(window, cx);
            } else {
                self.active_image = None;
                self.loading_active = true;
                self.loading_badge_visible = false;
                self.loading_started_at = Some(now);
                // Opportunistically show an existing disk-cached thumbnail in minimal mode too
                // without triggering batch filmstrip generation.
                if self.minimal_mode || !self.config.show_gallery {
                    self.cache.request_cached_thumb_only(&target_path);
                }
                if rapid_burst {
                    // During rapid arrow-key sweeps, coalesce uncached image decodes briefly so
                    // passing high-res photos never clog the express worker lanes.
                    self.pending_active_decode = Some((target_path.clone(), gen_id, screen_dim));
                    self.pending_active_decode_seq = self.pending_active_decode_seq.wrapping_add(1);
                    let seq = self.pending_active_decode_seq;
                    let weak_win = window.window_handle();
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(55))
                            .await;
                        let _ = weak_win.update(cx, |_, window, cx| {
                            let _ = this.update(cx, |this, cx| {
                                if this.pending_active_decode_seq != seq {
                                    return;
                                }
                                if let Some((path, g, dim)) = this.pending_active_decode.take() {
                                    if this.current_entry().is_some_and(|e| e.path == path)
                                        && this.loading_active
                                        && !this.compare_active
                                    {
                                        this.cache.set_active_target(Some(&path));
                                        this.cache.request_full_with_dim(&path, 0, g, dim);
                                        this.ensure_poll_loop(window, cx);
                                    }
                                }
                            });
                        });
                    })
                    .detach();
                } else {
                    self.pending_active_decode = None;
                    self.cache
                        .request_full_with_dim(&target_path, 0, gen_id, screen_dim);
                }
            }
        }

        if self.loading_active {
            // Give the active image 100% uncontended CPU/L3/RAM bandwidth first;
            // prefetch and neighbor thumbnails launch immediately once active_image finishes decoding.
            self.cache.clear_pending_prefetch();
        } else {
            self.schedule_prefetch(index, gen_id);
            self.request_visible_thumbs(index);
        }
        self.center_gallery_on(index);
        self.ensure_poll_loop(window, cx);
        self.update_window_title(window);
        cx.notify();
    }

    fn schedule_prefetch(&mut self, index: usize, gen_id: u64) {
        let len = self.entries.len();
        if len <= 1 {
            return;
        }
        self.cache.clear_pending_prefetch();

        let ahead = self.config.prefetch_ahead;
        let behind = self.config.prefetch_behind;
        let (fwd, bwd) = if self.browse_direction >= 0 {
            (ahead, behind)
        } else {
            (behind, ahead)
        };

        let screen_dim = self.recommended_screen_decode_dim();
        let mut prio = 1u8;
        for step in 1..=fwd {
            let idx = if self.config.wrap_around {
                (index + step) % len
            } else if index + step < len {
                index + step
            } else {
                break;
            };
            if idx != index && !self.entries[idx].is_video() {
                let p = self.entries[idx].path.clone();
                self.cache.request_full_with_dim(&p, prio, gen_id, screen_dim);
                prio = prio.saturating_add(1);
            }
        }
        for step in 1..=bwd {
            let idx = if self.config.wrap_around {
                (index + len - (step % len)) % len
            } else if index >= step {
                index - step
            } else {
                break;
            };
            if idx != index && !self.entries[idx].is_video() {
                let p = self.entries[idx].path.clone();
                self.cache.request_full_with_dim(&p, prio, gen_id, screen_dim);
                prio = prio.saturating_add(1);
            }
        }
    }

    pub fn request_visible_thumbs(&mut self, center_index: usize) {
        if self.minimal_mode || !self.config.show_gallery || self.entries.is_empty() {
            return;
        }
        let len = self.entries.len();
        let radius = 18usize;
        let start = center_index.saturating_sub(radius);
        let end = (center_index + radius + 1).min(len);
        // `thumb_queue` pops LIFO (`pop_back`), so push farthest neighbors first and
        // `center_index` last with priority so the active image always decodes first.
        let mut indices: Vec<usize> = (start..end).collect();
        indices.sort_by_key(|&i| std::cmp::Reverse(i.abs_diff(center_index)));
        for i in indices {
            let p = self.entries[i].path.clone();
            if i == center_index {
                self.cache.request_thumb_priority(&p);
            } else {
                self.cache.request_thumb(&p);
            }
        }
    }

    fn center_gallery_on(&mut self, index: usize) {
        let view_w = self.last_window_width.max(400.0);
        let total_w = self.entries.len() as f32 * crate::ui::GALLERY_ITEM_PITCH;
        let desired = (index as f32 * crate::ui::GALLERY_ITEM_PITCH
            + crate::ui::GALLERY_ITEM_PITCH * 0.5)
            - view_w * 0.5;
        let max_scroll = (total_w - view_w).max(0.0);
        self.gallery_scroll_offset = desired.clamp(0.0, max_scroll);
    }

    fn ensure_poll_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.poll_task_running
            || (!self.cache.has_in_flight()
                && !self.cache.has_pending_done()
                && !self.loading_active)
        {
            return;
        }
        self.poll_task_running = true;
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                let sleep_ms = this
                    .read_with(cx, |this, _| if this.loading_active { 4 } else { 28 })
                    .unwrap_or(50);
                cx.background_executor()
                    .timer(Duration::from_millis(sleep_ms))
                    .await;

                let mut keep_going = false;
                let res = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let active_path = this.current_entry().map(|e| e.path.clone());
                        let mut pinned_owned: Vec<PathBuf> = Vec::new();
                        if let Some(p) = &active_path {
                            if !is_supported_video(p) {
                                pinned_owned.push(p.clone());
                            }
                        }
                        if this.compare_active {
                            for p in this.compare_selection.paths() {
                                if !is_supported_video(p) && !pinned_owned.contains(p) {
                                    pinned_owned.push(p.clone());
                                }
                            }
                        }
                        let pinned_refs: Vec<&Path> =
                            pinned_owned.iter().map(PathBuf::as_path).collect();
                        let (mut updated, evicted, active_err) =
                            this.cache.drain_completed_pinned(&pinned_refs);

                        for img in evicted {
                            cx.drop_image(img, Some(window));
                        }

                        if let Some((err_path, msg)) = active_err {
                            if !this.compare_active && active_path.as_ref() == Some(&err_path) {
                                this.loading_active = false;
                                this.loading_badge_visible = false;
                                this.loading_started_at = None;
                                this.pending_active_decode = None;
                                this.active_image = None;
                                this.load_error = Some(msg);
                            } else if this.compare_active {
                                let name = err_path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                this.show_toast(format!("对比图片加载失败: {name}: {msg}"), cx);
                            }
                        }

                        if this.loading_active {
                            if !this.loading_badge_visible
                                && this
                                    .loading_started_at
                                    .is_some_and(|t| t.elapsed() >= Duration::from_millis(120))
                            {
                                this.loading_badge_visible = true;
                                updated = true;
                            }
                            if let Some(p) = &active_path {
                                if let Some(img) = this.cache.get(p) {
                                    this.loading_active = false;
                                    this.loading_badge_visible = false;
                                    this.loading_started_at = None;
                                    this.pending_active_decode = None;
                                    this.load_error = None;
                                    this.active_image = Some(img);
                                    this.current_frame = 0;
                                    this.rebuild_diag_override(window, cx);
                                    if let Some(cur_idx) = this.current_index {
                                        let g = this.cache.current_generation();
                                        this.schedule_prefetch(cur_idx, g);
                                        this.request_visible_thumbs(cur_idx);
                                    }
                                    this.update_window_title(window);
                                    this.ensure_animation_loop(window, cx);
                                } else if !is_supported_video(p)
                                    && this.load_error.is_none()
                                    && !this.cache.is_full_in_flight(p)
                                    && !this
                                        .pending_active_decode
                                        .as_ref()
                                        .is_some_and(|(pp, ..)| pp == p)
                                {
                                    // Self-heal if an in-flight prefetch was dropped as stale right as user landed on it.
                                    let gen_id = this.cache.current_generation();
                                    let screen_dim = this.recommended_screen_decode_dim();
                                    this.cache.set_active_target(Some(p));
                                    this.cache.request_full_with_dim(p, 0, gen_id, screen_dim);
                                }
                            }
                        } else if updated
                            && this.active_image.as_ref().is_some_and(|d| d.is_progressive_proxy)
                        {
                            // Seamless Stage-2 upgrade: swap screen-res proxy for full native resolution in-place.
                            if let Some(p) = &active_path {
                                if let Some(upgraded) = this.cache.get(p) {
                                    if !upgraded.is_progressive_proxy {
                                        this.active_image = Some(upgraded);
                                        if !this.transform.is_identity() {
                                            this.apply_transform_update(window, cx);
                                        } else {
                                            this.rebuild_diag_override(window, cx);
                                        }
                                    }
                                }
                            }
                        }

                        if this.compare_active && updated {
                            let mut any_new_anim = false;
                            for p in this.compare_selection.paths() {
                                if !is_supported_video(p)
                                    && this.cache.is_cached_animated(p)
                                    && !this.compare_anim_frames.contains_key(p)
                                {
                                    this.compare_anim_frames.insert(p.clone(), 0);
                                    any_new_anim = true;
                                }
                            }
                            if any_new_anim {
                                this.ensure_compare_anim_loop(window, cx);
                            }
                        }

                        if updated {
                            cx.notify();
                        }

                        keep_going = this.cache.has_in_flight()
                            || this.cache.has_pending_done()
                            || this.pending_active_decode.is_some()
                            || (this.loading_active && !this.loading_badge_visible);
                        if !keep_going {
                            this.poll_task_running = false;
                        }
                    });
                });
                if res.is_err() || !keep_going {
                    let _ = this.update(cx, |this, _| {
                        this.poll_task_running = false;
                    });
                    break;
                }
            }
        })
        .detach();
    }

    fn poll_active_video_once(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(player) = self.active_video.as_mut() else {
            self.video_awaiting_frame = false;
            return false;
        };

        match player {
            ActiveVideoPlayer::Mpv(mpv) => {
                let prev_dims = (mpv.meta().display_width, mpv.meta().display_height);
                let upd = mpv.poll();
                let new_dims = (mpv.meta().display_width, mpv.meta().display_height);
                let pending_notice = mpv.take_pending_notice();
                if new_dims != prev_dims && new_dims.0 > 0 {
                    self.update_window_title(window);
                }
                if upd.eof {
                    self.video_awaiting_frame = false;
                }
                if let Some(note) = pending_notice {
                    self.show_toast(note, cx);
                }
                if let Some(err) = upd.error {
                    self.video_awaiting_frame = false;
                    self.video_error = Some(err);
                    return true;
                }
                upd.changed
            }
            ActiveVideoPlayer::Ffmpeg(ff) => {
                let poll = ff.poll_frame();
                let mut changed = false;

                if let Some(new_img) = poll.new_frame {
                    let (w, h) = poll.frame_size;
                    if let Some((old, _, _)) =
                        self.video_frame.replace((Arc::clone(&new_img), w, h))
                    {
                        if !Arc::ptr_eq(&old, &new_img)
                            && !poll.dropped_images.iter().any(|d| Arc::ptr_eq(d, &old))
                        {
                            cx.drop_image(old, Some(window));
                        }
                    }
                    for dropped in poll.dropped_images {
                        if !Arc::ptr_eq(&dropped, &new_img) {
                            cx.drop_image(dropped, Some(window));
                        }
                    }
                    self.video_awaiting_frame = false;
                    self.video_error = None;
                    changed = true;
                } else {
                    let cur_img = self.video_frame.as_ref().map(|(img, _, _)| img);
                    for dropped in poll.dropped_images {
                        if cur_img.is_none_or(|c| !Arc::ptr_eq(c, &dropped)) {
                            cx.drop_image(dropped, Some(window));
                        }
                    }
                }

                if poll.eof {
                    self.video_awaiting_frame = false;
                    changed = true;
                }
                if let Some(err) = poll.error {
                    self.video_awaiting_frame = false;
                    self.video_error = Some(err);
                    changed = true;
                }
                changed
            }
        }
    }

    fn ensure_video_poll_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.video_poll_running || self.compare_active {
            return;
        }
        let should_run = self.active_video.as_ref().is_some_and(|p| {
            (p.is_playing() && !p.is_ended())
                || self.video_awaiting_frame
                || p.needs_initial_poll()
        });
        if !should_run {
            return;
        }
        self.video_poll_running = true;
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;

                let mut keep_going = false;
                let res = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if this.compare_active {
                            this.video_poll_running = false;
                            return;
                        }
                        if this.poll_active_video_once(window, cx) {
                            cx.notify();
                        }
                        keep_going = this.active_video.as_ref().is_some_and(|p| {
                            (p.is_playing() && !p.is_ended())
                                || this.video_awaiting_frame
                                || p.needs_initial_poll()
                        });
                        if !keep_going {
                            this.video_poll_running = false;
                        }
                    });
                });
                if res.is_err() || !keep_going {
                    let _ = this.update(cx, |this, _| {
                        this.video_poll_running = false;
                    });
                    break;
                }
            }
        })
        .detach();
    }

    pub fn video_toggle_play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(player) = self.active_video.as_mut() else {
            return;
        };
        let was_ended = player.is_ended();
        let playing = player.toggle_play();
        if playing {
            if was_ended {
                self.video_awaiting_frame = true;
            }
            self.ensure_video_poll_loop(window, cx);
            self.show_toast("播放视频", cx);
        } else {
            self.show_toast("已暂停视频", cx);
        }
        cx.notify();
    }

    pub fn video_step_frame(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(player) = self.active_video.as_mut() else {
            return;
        };
        player.step_frame(delta);
        if !player.is_ended() {
            self.video_awaiting_frame = true;
        }
        let _ = self.poll_active_video_once(window, cx);
        if self.video_awaiting_frame {
            self.ensure_video_poll_loop(window, cx);
        }
        cx.notify();
    }

    pub fn video_seek(&mut self, pos: Duration, window: &mut Window, cx: &mut Context<Self>) {
        let Some(player) = self.active_video.as_mut() else {
            return;
        };
        player.seek(pos);
        self.video_awaiting_frame = true;
        self.video_error = None;
        self.ensure_video_poll_loop(window, cx);
        cx.notify();
    }

    pub fn video_seek_ratio(&mut self, ratio: f32, window: &mut Window, cx: &mut Context<Self>) {
        if !ratio.is_finite() {
            return;
        }
        let Some(dur) = self.active_video.as_ref().map(ActiveVideoPlayer::duration) else {
            return;
        };
        if dur.is_zero() {
            return;
        }
        let target = Duration::from_secs_f64(dur.as_secs_f64() * ratio.clamp(0.0, 1.0) as f64);
        self.video_seek(target, window, cx);
    }

    pub fn video_seek_by(&mut self, delta_secs: f64, window: &mut Window, cx: &mut Context<Self>) {
        if !delta_secs.is_finite() {
            return;
        }
        let Some((cur, dur)) = self
            .active_video
            .as_ref()
            .map(|p| (p.position().as_secs_f64(), p.duration().as_secs_f64()))
        else {
            return;
        };
        let target = if dur > 0.0 {
            (cur + delta_secs).clamp(0.0, dur)
        } else {
            (cur + delta_secs).max(0.0)
        };
        self.video_seek(Duration::from_secs_f64(target), window, cx);
    }

    pub fn video_cycle_speed(&mut self, cx: &mut Context<Self>) {
        let next = next_speed_value(self.video_speed);
        self.video_speed = next;
        if let Some(player) = self.active_video.as_mut() {
            player.set_speed(next);
        }
        self.show_toast(format!("倍速: {next:.1}x"), cx);
        cx.notify();
    }

    pub fn video_step_speed(&mut self, delta: i32, cx: &mut Context<Self>) {
        let next = step_speed_value(self.video_speed, delta);
        self.video_speed = next;
        if let Some(player) = self.active_video.as_mut() {
            player.set_speed(next);
        }
        self.show_toast(format!("倍速: {next:.1}x"), cx);
        cx.notify();
    }

    pub fn video_toggle_loop(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.config.video_loop = !self.config.video_loop;
        self.config.save();
        if let Some(player) = self.active_video.as_mut() {
            player.set_looping(self.config.video_loop);
        }
        self.show_toast(
            if self.config.video_loop {
                "循环播放: 开"
            } else {
                "循环播放: 关"
            },
            cx,
        );
        cx.notify();
    }

    pub fn video_toggle_muted_hint(&mut self, cx: &mut Context<Self>) {
        if let Some(player) = self.active_video.as_mut() {
            if player.supports_audio() {
                let next_muted = !player.is_muted();
                player.set_muted(next_muted);
                self.config.video_muted = next_muted;
                self.config.save();
                self.show_toast(
                    if next_muted {
                        "已静音"
                    } else {
                        "已开启声音"
                    },
                    cx,
                );
                cx.notify();
                return;
            }
        }
        self.config.video_muted = true;
        self.show_toast("FFmpeg 兜底模式为静音播放；安装 libmpv 组件即可启用原声与 HDR", cx);
        cx.notify();
    }

    pub fn video_step_volume(&mut self, delta: i32, cx: &mut Context<Self>) {
        let next = (self.config.video_volume as i32 + delta).clamp(0, 100) as u8;
        self.config.video_volume = next;
        if next > 0 && self.config.video_muted {
            self.config.video_muted = false;
        }
        self.config.save();
        if let Some(player) = self.active_video.as_mut() {
            if player.supports_audio() {
                player.set_volume(next);
                player.set_muted(self.config.video_muted);
            }
        }
        self.show_toast(format!("音量: {next}%"), cx);
        cx.notify();
    }

    // ---- Batch multi-select, native drag-out & compare mode ----

    pub fn gallery_select_all(&mut self, cx: &mut Context<Self>) {
        if self.compare_active || self.entries.is_empty() {
            return;
        }
        self.gallery_selection.clear();
        for e in &self.entries {
            self.gallery_selection.insert(e.path.clone());
        }
        self.show_toast(
            format!(
                "已全选 {} 项（拖动任意缩略图到桌面或文件夹：同盘移动 / 跨盘复制）",
                self.gallery_selection.len()
            ),
            cx,
        );
        cx.notify();
    }

    pub fn clear_gallery_selection(&mut self, cx: &mut Context<Self>) {
        if !self.gallery_selection.is_empty() {
            self.gallery_selection.clear();
            cx.notify();
        }
    }

    pub fn handle_gallery_thumb_mouse_down(
        &mut self,
        index: usize,
        event: &MouseDownEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left
            || self.compare_active
            || self.ole_drag_in_progress
            || event.modifiers.control
            || event.modifiers.shift
            || index >= self.entries.len()
        {
            return;
        }
        self.gallery_drag_pending = Some((
            index,
            (f32::from(event.position.x), f32::from(event.position.y)),
        ));
    }

    fn begin_gallery_ole_drag(
        &mut self,
        drag_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ole_drag_in_progress || self.compare_active || drag_idx >= self.entries.len() {
            return;
        }
        let clicked_path = &self.entries[drag_idx].path;
        let drag_entries: Vec<&ImageEntry> = if self.gallery_selection.contains(clicked_path) {
            self.entries
                .iter()
                .filter(|e| self.gallery_selection.contains(&e.path))
                .collect()
        } else {
            vec![&self.entries[drag_idx]]
        };

        let mut drag_paths: Vec<PathBuf> = Vec::with_capacity(drag_entries.len() * 2);
        let mut seen: HashSet<PathBuf> = HashSet::with_capacity(drag_entries.len() * 2);
        let pair_raw = self.config.pair_raw_jpg;
        for e in drag_entries {
            if seen.insert(e.path.clone()) {
                drag_paths.push(e.path.clone());
            }
            if pair_raw {
                if let Some(raw) = &e.companion_raw {
                    if raw.exists() && seen.insert(raw.clone()) {
                        drag_paths.push(raw.clone());
                    }
                }
            }
        }
        if drag_paths.is_empty() {
            return;
        }

        // Release active video handle before OLE drag so same-volume Move won't fail with sharing violation.
        let paused_video_path = self
            .active_video
            .as_ref()
            .map(|p| p.path().to_path_buf())
            .filter(|vp| seen.contains(vp));
        if paused_video_path.is_some() {
            self.clear_active_video(window, cx);
        }

        self.ole_drag_in_progress = true;
        let weak_win = window.window_handle();
        let drag_dir = self.current_dir.clone();
        // Run synchronous OLE DoDragDrop inside a foreground async task so no GPUI Entity
        // borrow is held while Windows pumps its modal drag message loop on the STA UI thread.
        cx.spawn(async move |this, cx| {
            let drag_res = crate::drag_out::drag_files_out(&drag_paths);
            let mut need_delayed_recheck = false;

            let _ = weak_win.update(cx, |_, window, cx| {
                let _ = this.update(cx, |t, cx| {
                    t.ole_drag_in_progress = false;
                    match drag_res {
                        Ok(crate::drag_out::DragOutOutcome::Dropped { effect }) => {
                            let moved = t.reconcile_moved_paths(&drag_paths, window, cx);
                            if moved > 0 {
                                t.show_toast(format!("已移动 {moved} 个文件"), cx);
                            } else if effect == 1 {
                                t.show_toast(format!("已复制 {} 个文件", drag_paths.len()), cx);
                            } else {
                                // Windows Explorer may complete an optimized shell move asynchronously.
                                need_delayed_recheck = true;
                            }
                        }
                        Ok(crate::drag_out::DragOutOutcome::Cancelled) => {}
                        Err(e) => {
                            t.show_toast(format!("拖出文件失败: {e:#}"), cx);
                        }
                    }
                    // Restore video playback if we paused it for drag and it wasn't moved away.
                    if let Some(vp) = &paused_video_path {
                        if vp.exists() && t.active_video.is_none() {
                            if let Some(idx) = t.entries.iter().position(|e| e.path == *vp) {
                                t.select_index(idx, window, cx);
                            }
                        }
                    }
                    cx.notify();
                });
            });

            if need_delayed_recheck {
                cx.background_executor()
                    .timer(Duration::from_millis(650))
                    .await;
                let _ = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |t, cx| {
                        let moved = t.reconcile_moved_paths(&drag_paths, window, cx);
                        if moved > 0 {
                            t.show_toast(format!("已移动 {moved} 个文件"), cx);
                        } else if let Some(dir) = drag_dir.filter(|d| t.current_dir.as_ref() == Some(d))
                        {
                            let cur = t.current_entry().map(|e| e.path.clone());
                            t.load_directory_async(dir, cur, false, window, cx);
                        }
                    });
                });
            }
        })
        .detach();
    }

    fn reconcile_moved_paths(
        &mut self,
        drag_paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let missing: HashSet<PathBuf> = drag_paths
            .iter()
            .filter(|p| !p.exists())
            .cloned()
            .collect();
        if missing.is_empty() {
            return 0;
        }

        let old_idx = self.current_index.unwrap_or(0);
        let cur_path = self.current_entry().map(|e| e.path.clone());
        let cur_moved = cur_path.as_ref().is_some_and(|p| missing.contains(p));

        for p in &missing {
            let dropped = self.cache.remove_path(p);
            for img in dropped {
                cx.drop_image(img, Some(window));
            }
            self.gallery_selection.remove(p);
            self.compare_selection.remove(p);
        }

        self.all_entries.retain(|e| !missing.contains(&e.path));
        attach_raw_companions(&mut self.all_entries);
        self.ext_summary = summarize_extensions(&self.all_entries);
        self.refresh_fav_count();

        let preserve = if cur_moved { None } else { cur_path };
        self.apply_entries_filter(preserve, window, cx);
        if cur_moved && !self.entries.is_empty() {
            let next_idx = old_idx.min(self.entries.len() - 1);
            self.select_index(next_idx, window, cx);
        }
        self.folder_tree.refresh();
        missing.len()
    }

    pub fn gallery_click_entry(
        &mut self,
        index: usize,
        modifiers: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index >= self.entries.len() {
            return;
        }
        let target = self.entries[index].path.clone();

        // In normal (non-compare) mode: unlimited Explorer-style Ctrl / Shift selection for drag-out!
        if !self.compare_active {
            if modifiers.control && !modifiers.shift {
                if self.gallery_selection.is_empty() {
                    if let Some(cur) = self.current_entry().map(|e| e.path.clone()) {
                        if cur != target {
                            self.gallery_selection.insert(cur);
                        }
                    }
                }
                if !self.gallery_selection.remove(&target) {
                    self.gallery_selection.insert(target.clone());
                }
                self.selection_anchor = Some(target);
                if self.gallery_selection.is_empty() {
                    self.show_toast("已取消多选", cx);
                } else {
                    self.show_toast(
                        format!(
                            "已选 {} 项（拖动缩略图到桌面/文件夹：同盘移动 / 跨盘复制）",
                            self.gallery_selection.len()
                        ),
                        cx,
                    );
                }
                cx.notify();
                return;
            } else if modifiers.shift {
                let anchor = self
                    .selection_anchor
                    .clone()
                    .or_else(|| self.current_entry().map(|e| e.path.clone()))
                    .unwrap_or_else(|| target.clone());
                let a_idx = self
                    .entries
                    .iter()
                    .position(|e| e.path == anchor)
                    .unwrap_or(index);
                let (start, end) = if a_idx <= index {
                    (a_idx, index)
                } else {
                    (index, a_idx)
                };
                if !modifiers.control {
                    self.gallery_selection.clear();
                }
                for entry in &self.entries[start..=end] {
                    self.gallery_selection.insert(entry.path.clone());
                }
                if self.selection_anchor.is_none() {
                    self.selection_anchor = Some(target);
                }
                self.show_toast(
                    format!(
                        "已选 {} 项（拖动缩略图到桌面/文件夹：同盘移动 / 跨盘复制）",
                        self.gallery_selection.len()
                    ),
                    cx,
                );
                cx.notify();
                return;
            } else {
                self.gallery_selection.clear();
                self.selection_anchor = Some(target);
                self.select_index(index, window, cx);
                return;
            }
        }

        if modifiers.control {
            if self.compare_selection.contains(&target) {
                self.compare_selection.remove(&target);
            } else if self.compare_selection.len() >= MAX_COMPARE_ITEMS {
                self.show_toast(format!("最多支持同时对比 {MAX_COMPARE_ITEMS} 项"), cx);
                return;
            } else {
                self.compare_selection.add(target.clone());
            }
            self.selection_anchor = Some(target);
            if self.compare_active {
                self.compare_sync_resources(window, cx);
            }
            self.show_toast(format!("对比选区: {} 项", self.compare_selection.len()), cx);
            cx.notify();
        } else if modifiers.shift {
            let anchor = self
                .selection_anchor
                .clone()
                .or_else(|| self.current_entry().map(|e| e.path.clone()))
                .unwrap_or_else(|| target.clone());
            let a_idx = self.entries.iter().position(|e| e.path == anchor).unwrap_or(index);
            let (start, end) = if a_idx <= index {
                (a_idx, index)
            } else {
                (index, a_idx)
            };
            let mut capped = false;
            for entry in &self.entries[start..=end] {
                if !self.compare_selection.contains(&entry.path) {
                    if self.compare_selection.len() >= MAX_COMPARE_ITEMS {
                        capped = true;
                        break;
                    }
                    self.compare_selection.add(entry.path.clone());
                }
            }
            if self.selection_anchor.is_none() {
                self.selection_anchor = Some(target);
            }
            if self.compare_active {
                self.compare_sync_resources(window, cx);
            }
            if capped {
                self.show_toast(
                    format!(
                        "选区已达上限 {MAX_COMPARE_ITEMS} 项（当前 {} 项）",
                        self.compare_selection.len()
                    ),
                    cx,
                );
            } else {
                self.show_toast(format!("对比选区: {} 项", self.compare_selection.len()), cx);
            }
            cx.notify();
        } else {
            self.selection_anchor = Some(target);
            if self.compare_active {
                self.compare_active = false;
                self.compare_dragging = false;
                self.release_all_compare_resources(window, cx);
            }
            self.select_index(index, window, cx);
        }
    }

    pub fn compare_toggle_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.compare_selection.contains(path) {
            self.compare_selection.remove(path);
        } else if self.compare_selection.len() >= MAX_COMPARE_ITEMS {
            self.show_toast(format!("最多支持同时对比 {MAX_COMPARE_ITEMS} 项"), cx);
            return;
        } else {
            self.compare_selection.add(path.to_path_buf());
            self.selection_anchor = Some(path.to_path_buf());
        }
        if self.compare_active {
            self.compare_sync_resources(window, cx);
        }
        self.show_toast(format!("对比选区: {} 项", self.compare_selection.len()), cx);
        cx.notify();
    }

    pub fn compare_toggle_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.current_entry().map(|e| e.path.clone()) else {
            return;
        };
        self.compare_toggle_path(&path, window, cx);
    }

    pub fn compare_add_all_entries(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.entries.is_empty() {
            return;
        }
        let mut added = 0usize;
        for entry in &self.entries {
            if self.compare_selection.len() >= MAX_COMPARE_ITEMS {
                break;
            }
            if self.compare_selection.add(entry.path.clone()) {
                added += 1;
            }
        }
        if self.compare_active {
            self.compare_sync_resources(window, cx);
        }
        if self.entries.len() > MAX_COMPARE_ITEMS {
            self.show_toast(
                format!(
                    "媒体较多，已保留上限 {MAX_COMPARE_ITEMS} 项（共 {} 项，新增 {added} 项）",
                    self.entries.len()
                ),
                cx,
            );
        } else {
            self.show_toast(format!("已加入对比选区（共 {} 项）", self.compare_selection.len()), cx);
        }
        cx.notify();
    }

    pub fn compare_clear_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.compare_selection.clear();
        self.selection_anchor = None;
        if self.compare_active {
            self.compare_sync_resources(window, cx);
        }
        self.show_toast("已清空对比选区", cx);
        cx.notify();
    }

    pub fn compare_remove_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if !self.compare_selection.remove(path) {
            return;
        }
        if self.selection_anchor.as_deref() == Some(path) {
            self.selection_anchor = None;
        }
        if self.compare_active {
            self.compare_sync_resources(window, cx);
        }
        cx.notify();
    }

    pub fn compare_move_item(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if self.compare_selection.move_item(from, to) {
            cx.notify();
        }
    }

    pub fn toggle_compare_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.compare_active {
            self.exit_compare_mode(window, cx);
            return;
        }
        if self.compare_selection.is_empty() && !self.gallery_selection.is_empty() {
            for e in &self.entries {
                if self.compare_selection.len() >= MAX_COMPARE_ITEMS {
                    break;
                }
                if self.gallery_selection.contains(&e.path) {
                    self.compare_selection.add(e.path.clone());
                }
            }
            self.gallery_selection.clear();
        }
        if self.compare_selection.is_empty() && !self.entries.is_empty() {
            let idx = self.current_index.unwrap_or(0).min(self.entries.len() - 1);
            self.compare_selection.add(self.entries[idx].path.clone());
            if self.entries.len() > 1 {
                let next_idx = (idx + 1) % self.entries.len();
                self.compare_selection.add(self.entries[next_idx].path.clone());
            }
        }
        if self.compare_selection.is_empty() {
            self.show_toast("请先打开至少 1 个图片或视频", cx);
            return;
        }
        self.promote_to_enhanced(window, cx);
        self.show_sort_menu = false;
        self.show_video_enhance_menu = false;
        self.show_filter_overflow = false;
        self.compare_active = true;
        self.compare_looping = self.config.video_loop;
        self.compare_reset_view_internal();
        if let Some(player) = self.active_video.as_mut() {
            player.pause();
        }
        self.compare_sync_resources(window, cx);
        self.show_toast(format!("已进入对比模式 ({} 项)", self.compare_selection.len()), cx);
        cx.notify();
    }

    pub fn enter_compare_with_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.promote_to_enhanced(window, cx);
        self.compare_selection.clear();
        let mut total_valid = 0usize;
        for p in paths {
            if is_supported_media(&p) {
                total_valid += 1;
                if self.compare_selection.len() < MAX_COMPARE_ITEMS {
                    self.compare_selection.add(p);
                }
            }
        }
        if self.compare_selection.is_empty() {
            self.show_toast("没有可用于对比的图片或视频", cx);
            return;
        }
        self.selection_anchor = self.compare_selection.paths().first().cloned();
        self.show_sort_menu = false;
        self.show_video_enhance_menu = false;
        self.show_filter_overflow = false;
        self.compare_active = true;
        self.compare_looping = self.config.video_loop;
        self.compare_reset_view_internal();
        if let Some(player) = self.active_video.as_mut() {
            player.pause();
        }
        self.compare_sync_resources(window, cx);
        if total_valid > MAX_COMPARE_ITEMS {
            self.show_toast(
                format!(
                    "已进入对比模式：已载入前 {MAX_COMPARE_ITEMS} 项（共 {total_valid} 项）"
                ),
                cx,
            );
        } else {
            self.show_toast(format!("已进入对比模式 ({} 项)", self.compare_selection.len()), cx);
        }
        cx.notify();
    }

    pub fn exit_compare_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.compare_active {
            return;
        }
        self.compare_active = false;
        self.compare_dragging = false;
        self.release_all_compare_resources(window, cx);

        if let Some(idx) = self.current_index {
            let is_vid = self.entries.get(idx).is_some_and(ImageEntry::is_video);
            if is_vid {
                if let Some(player) = self.active_video.as_mut() {
                    player.play();
                    self.video_awaiting_frame = true;
                    self.ensure_video_poll_loop(window, cx);
                } else if self.video_error.is_none() {
                    self.select_index(idx, window, cx);
                }
            } else if self.active_image.is_none() && self.load_error.is_none() {
                self.select_index(idx, window, cx);
            }
        }
        self.update_window_title(window);
        self.show_toast("已退出对比模式", cx);
        cx.notify();
    }

    fn release_compare_video_entry(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let frame = self.compare_video_frames.remove(path).map(|(img, _, _)| img);
        if let Some(mut player) = self.compare_players.remove(path) {
            if let Some(pimg) = player.take_current_image() {
                if frame.as_ref().is_none_or(|f| !Arc::ptr_eq(f, &pimg)) {
                    cx.drop_image(pimg, Some(window));
                }
            }
            drop(player);
        }
        if let Some(img) = frame {
            cx.drop_image(img, Some(window));
        }
        self.compare_video_errors.remove(path);
        self.compare_awaiting_videos.remove(path);
    }

    fn release_all_compare_resources(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let player_paths: Vec<PathBuf> = self.compare_players.keys().cloned().collect();
        for path in player_paths {
            self.release_compare_video_entry(&path, window, cx);
        }
        for (_, (img, _, _)) in self.compare_video_frames.drain() {
            cx.drop_image(img, Some(window));
        }
        self.compare_video_errors.clear();
        self.compare_anim_frames.clear();
        self.compare_anim_deadlines.clear();
        self.compare_awaiting_videos.clear();
        self.compare_opening_videos.clear();
        self.compare_last_layout.cells.clear();
        self.compare_last_synced_tiles.clear();
    }

    pub fn compare_sync_resources(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected: Vec<PathBuf> = self.compare_selection.paths().to_vec();
        let selected_set: HashSet<PathBuf> = selected.iter().cloned().collect();

        let stale_videos: Vec<PathBuf> = self
            .compare_players
            .keys()
            .filter(|p| !selected_set.contains(*p))
            .cloned()
            .collect();
        for path in stale_videos {
            self.release_compare_video_entry(&path, window, cx);
        }
        self.compare_video_frames.retain(|p, (img, _, _)| {
            if selected_set.contains(p) {
                true
            } else {
                cx.drop_image(Arc::clone(img), Some(window));
                false
            }
        });
        self.compare_video_errors.retain(|p, _| selected_set.contains(p));
        self.compare_awaiting_videos.retain(|p| selected_set.contains(p));
        self.compare_opening_videos.retain(|p| selected_set.contains(p));
        self.compare_anim_frames.retain(|p, _| selected_set.contains(p));
        self.compare_anim_deadlines.retain(|p, _| selected_set.contains(p));

        let video_count = selected.iter().filter(|p| is_supported_video(p)).count();
        let max_dim = recommended_video_max_dim(video_count);
        let gen_id = self.cache.bump_generation();
        let mut need_img_poll = false;

        for path in &selected {
            if is_supported_video(path) {
                if let Some(player) = self.compare_players.get_mut(path) {
                    player.set_max_dim(max_dim);
                    player.set_looping(self.compare_looping);
                    player.set_speed(self.compare_speed);
                } else if !self.compare_video_errors.contains_key(path)
                    && !self.compare_opening_videos.contains(path)
                {
                    if let Some(tools) = self.video_tools.clone() {
                        let open_path = path.clone();
                        let looping = self.compare_looping;
                        let hwdec = self.config.video_hwdec;
                        let weak_win = window.window_handle();
                        self.compare_opening_videos.insert(path.clone());
                        cx.spawn(async move |this, cx| {
                            let res = cx
                                .background_executor()
                                .spawn(async move {
                                    let opened = VideoPlayer::open_with_options(
                                        open_path.clone(),
                                        tools,
                                        max_dim,
                                        looping,
                                        hwdec,
                                    );
                                    (open_path, opened)
                                })
                                .await;
                            let _ = weak_win.update(cx, |_, window, cx| {
                                let _ = this.update(cx, |t, cx| {
                                    let (p, opened) = res;
                                    t.compare_opening_videos.remove(&p);
                                    match opened {
                                        Ok(mut player) => {
                                            if !t.compare_active
                                                || !t.compare_selection.contains(&p)
                                                || t.compare_players.contains_key(&p)
                                            {
                                                drop(player);
                                                return;
                                            }
                                            player.set_speed(t.compare_speed);
                                            if !t.compare_playing {
                                                player.pause();
                                            }
                                            t.compare_awaiting_videos.insert(p.clone());
                                            t.compare_players.insert(p, player);
                                            t.ensure_compare_poll_loop(window, cx);
                                        }
                                        Err(err) => {
                                            if t.compare_active && t.compare_selection.contains(&p) {
                                                t.compare_video_errors
                                                    .insert(p, format!("{err:#}"));
                                            }
                                        }
                                    }
                                    cx.notify();
                                });
                            });
                        })
                        .detach();
                    } else {
                        self.compare_video_errors
                            .insert(path.clone(), missing_video_tools_message().to_string());
                    }
                }
            } else if self.cache.get(path).is_some() {
                if self.cache.is_cached_animated(path) {
                    self.compare_anim_frames.entry(path.clone()).or_insert(0);
                }
            } else {
                self.cache.request_full(path, 0, gen_id);
                need_img_poll = true;
            }
        }

        if need_img_poll || self.cache.has_in_flight() || self.cache.has_pending_done() {
            self.ensure_poll_loop(window, cx);
        }
        self.ensure_compare_poll_loop(window, cx);
        self.ensure_compare_anim_loop(window, cx);
        self.update_window_title(window);
        cx.notify();
    }

    fn poll_compare_videos_once(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let paths: Vec<PathBuf> = self.compare_players.keys().cloned().collect();
        let mut changed = false;

        for path in paths {
            let Some(player) = self.compare_players.get_mut(&path) else {
                continue;
            };
            let poll = player.poll_frame();
            if let Some(new_img) = poll.new_frame {
                let (w, h) = poll.frame_size;
                if let Some((old, _, _)) = self
                    .compare_video_frames
                    .insert(path.clone(), (Arc::clone(&new_img), w, h))
                {
                    if !Arc::ptr_eq(&old, &new_img)
                        && !poll.dropped_images.iter().any(|d| Arc::ptr_eq(d, &old))
                    {
                        cx.drop_image(old, Some(window));
                    }
                }
                for dropped in poll.dropped_images {
                    if !Arc::ptr_eq(&dropped, &new_img) {
                        cx.drop_image(dropped, Some(window));
                    }
                }
                self.compare_awaiting_videos.remove(&path);
                self.compare_video_errors.remove(&path);
                changed = true;
            } else {
                let cur_img = self
                    .compare_video_frames
                    .get(&path)
                    .map(|(img, _, _)| img);
                for dropped in poll.dropped_images {
                    if cur_img.is_none_or(|c| !Arc::ptr_eq(c, &dropped)) {
                        cx.drop_image(dropped, Some(window));
                    }
                }
            }

            if poll.eof {
                self.compare_awaiting_videos.remove(&path);
                changed = true;
            }
            if let Some(err) = poll.error {
                self.compare_awaiting_videos.remove(&path);
                self.compare_video_errors.insert(path, err);
                changed = true;
            }
        }
        changed
    }

    fn compare_videos_need_polling(&self) -> bool {
        self.compare_active
            && self.compare_players.iter().any(|(path, p)| {
                (self.compare_playing && p.is_playing() && !p.is_ended())
                    || self.compare_awaiting_videos.contains(path)
            })
    }

    fn ensure_compare_poll_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.compare_poll_running || !self.compare_videos_need_polling() {
            return;
        }
        self.compare_poll_running = true;
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;

                let mut keep_going = false;
                let res = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if !this.compare_active {
                            this.compare_poll_running = false;
                            return;
                        }
                        if this.poll_compare_videos_once(window, cx) {
                            cx.notify();
                        }
                        keep_going = this.compare_videos_need_polling();
                        if !keep_going {
                            this.compare_poll_running = false;
                        }
                    });
                });
                if res.is_err() || !keep_going {
                    let _ = this.update(cx, |this, _| {
                        this.compare_poll_running = false;
                    });
                    break;
                }
            }
        })
        .detach();
    }

    fn ensure_compare_anim_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.compare_anim_running || !self.compare_active || !self.compare_playing {
            return;
        }
        let has_anim = self
            .compare_selection
            .paths()
            .iter()
            .any(|p| !is_supported_video(p) && self.cache.is_cached_animated(p));
        if !has_anim {
            return;
        }
        self.compare_anim_running = true;
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                let next_wait_ms = this
                    .read_with(cx, |this, _| {
                        if !this.compare_active || !this.compare_playing {
                            return None;
                        }
                        let now = Instant::now();
                        let mut min_ms: Option<u64> = None;
                        for p in this.compare_selection.paths() {
                            if is_supported_video(p) || !this.cache.is_cached_animated(p) {
                                continue;
                            }
                            let wait = match this.compare_anim_deadlines.get(p) {
                                Some(&deadline) if deadline > now => {
                                    deadline.duration_since(now).as_millis() as u64
                                }
                                _ => 20,
                            };
                            min_ms = Some(min_ms.map_or(wait, |m| m.min(wait)));
                        }
                        min_ms.map(|m| m.max(16))
                    })
                    .unwrap_or(None);

                let Some(wait_ms) = next_wait_ms else {
                    let _ = this.update(cx, |this, _| this.compare_anim_running = false);
                    break;
                };

                cx.background_executor()
                    .timer(Duration::from_millis(wait_ms))
                    .await;

                let res = weak_win.update(cx, |_, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if !this.compare_active || !this.compare_playing {
                            this.compare_anim_running = false;
                            return;
                        }
                        let now = Instant::now();
                        let mut changed = false;
                        let paths: Vec<PathBuf> = this.compare_selection.paths().to_vec();
                        for p in paths {
                            if is_supported_video(&p) {
                                continue;
                            }
                            let Some(img) = this.cache.get(&p) else {
                                continue;
                            };
                            if !img.meta.is_animated {
                                continue;
                            }
                            let due = this.compare_anim_deadlines.get(&p).copied();
                            if due.is_none() {
                                let cur = *this.compare_anim_frames.get(&p).unwrap_or(&0);
                                let d = img.frame_delays_ms.get(cur).copied().unwrap_or(100).max(20);
                                this.compare_anim_deadlines
                                    .insert(p, now + Duration::from_millis(d as u64));
                                continue;
                            }
                            if let Some(deadline) = due {
                                if now >= deadline {
                                    let count = img.meta.frame_count.max(1);
                                    let next_frame =
                                        (this.compare_anim_frames.get(&p).copied().unwrap_or(0) + 1)
                                            % count;
                                    this.compare_anim_frames.insert(p.clone(), next_frame);
                                    let d = img
                                        .frame_delays_ms
                                        .get(next_frame)
                                        .copied()
                                        .unwrap_or(100)
                                        .max(20);
                                    this.compare_anim_deadlines
                                        .insert(p, now + Duration::from_millis(d as u64));
                                    changed = true;
                                }
                            }
                        }
                        if changed {
                            cx.notify();
                        }
                    });
                });
                if res.is_err() {
                    let _ = this.update(cx, |this, _| this.compare_anim_running = false);
                    break;
                }
            }
        })
        .detach();
    }

    fn compare_reset_view_internal(&mut self) {
        self.compare_viewport.reset();
        self.compare_synced_zoom = 1.0;
        self.compare_synced_pan = (0.0, 0.0);
    }

    pub fn compare_cycle_layout(&mut self, cx: &mut Context<Self>) {
        self.compare_layout_mode = self.compare_layout_mode.next();
        self.compare_reset_view_internal();
        self.show_toast(format!("对比布局: {}", self.compare_layout_mode.label()), cx);
        cx.notify();
    }

    pub fn compare_set_layout(&mut self, mode: CompareLayoutMode, cx: &mut Context<Self>) {
        self.compare_layout_mode = mode;
        self.compare_reset_view_internal();
        self.show_toast(format!("对比布局: {}", mode.label()), cx);
        cx.notify();
    }

    pub fn compare_toggle_view_mode(&mut self, cx: &mut Context<Self>) {
        let mut next = self.compare_view_mode.toggle();
        if next.is_ab_mode() && self.compare_selection.len() < 2 {
            next = CompareViewMode::Collage;
        }
        self.compare_set_view_mode(next, cx);
    }

    pub fn compare_set_view_mode(&mut self, mode: CompareViewMode, cx: &mut Context<Self>) {
        if mode.is_ab_mode() && self.compare_selection.len() < 2 {
            self.show_toast("卷帘/叠图对比至少需要选中 2 项", cx);
            return;
        }
        self.compare_view_mode = mode;
        self.compare_wipe_dragging = false;
        self.compare_reset_view_internal();
        self.show_toast(format!("对比视图: {}", self.compare_view_mode.label()), cx);
        cx.notify();
    }

    pub fn compare_set_overlay_alpha(&mut self, alpha: f32, cx: &mut Context<Self>) {
        self.compare_overlay_alpha = alpha.clamp(0.0, 1.0);
        cx.notify();
    }

    pub fn compare_swap_ab(&mut self, cx: &mut Context<Self>) {
        if self.compare_selection.len() >= 2 {
            self.compare_move_item(0, 1, cx);
        }
    }

    pub fn compare_reset_view(&mut self, cx: &mut Context<Self>) {
        self.compare_wipe_ratio = 0.5;
        self.compare_reset_view_internal();
        cx.notify();
    }

    pub fn compare_zoom_by(
        &mut self,
        factor: f32,
        anchor: Option<(f32, f32)>,
        cx: &mut Context<Self>,
    ) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        match self.compare_view_mode {
            CompareViewMode::Collage => {
                let (vw, vh) = self.compare_viewport_size;
                let (ax, ay) = anchor.unwrap_or((vw * 0.5, vh * 0.5));
                let lw = self.compare_last_layout.canvas_w;
                let lh = self.compare_last_layout.canvas_h;
                if lw > 0.0 && lh > 0.0 {
                    self.compare_viewport
                        .zoom_at(factor, ax, ay, vw, vh, lw, lh);
                } else {
                    self.compare_viewport.zoom =
                        (self.compare_viewport.zoom * factor).clamp(MIN_COMPARE_ZOOM, MAX_COMPARE_ZOOM);
                }
            }
            CompareViewMode::SyncedTile | CompareViewMode::SplitWipe | CompareViewMode::Overlay => {
                let old_z = self
                    .compare_synced_zoom
                    .clamp(MIN_COMPARE_ZOOM, MAX_COMPARE_ZOOM);
                let new_z = (old_z * factor).clamp(MIN_COMPARE_ZOOM, MAX_COMPARE_ZOOM);
                if let Some((ax, ay)) = anchor {
                    if let Some(tile) = self.compare_last_synced_tiles.iter().find(|t| {
                        let (sx, sy, sw, sh) = t.slot_rect;
                        ax >= sx && ax <= sx + sw && ay >= sy && ay <= sy + sh
                    }) {
                        let (sx, sy, sw, sh) = tile.slot_rect;
                        let (_, _, bw, bh) = tile.media_rect;
                        if bw > 0.0 && bh > 0.0 {
                            let cx_slot = sx + sw * 0.5;
                            let cy_slot = sy + sh * 0.5;
                            let inv_diff = 1.0 / new_z - 1.0 / old_z;
                            self.compare_synced_pan.0 = (self.compare_synced_pan.0
                                + ((ax - cx_slot) / bw) * inv_diff)
                                .clamp(-0.5, 0.5);
                            self.compare_synced_pan.1 = (self.compare_synced_pan.1
                                + ((ay - cy_slot) / bh) * inv_diff)
                                .clamp(-0.5, 0.5);
                        }
                    }
                }
                self.compare_synced_zoom = new_z;
            }
        }
        cx.notify();
    }

    pub fn compare_pan_step(&mut self, dx_sign: f32, dy_sign: f32, cx: &mut Context<Self>) {
        match self.compare_view_mode {
            CompareViewMode::Collage => {
                let (vw, vh) = self.compare_viewport_size;
                let lw = self.compare_last_layout.canvas_w;
                let lh = self.compare_last_layout.canvas_h;
                self.compare_viewport
                    .pan_step_dir(dx_sign, dy_sign, 64.0, vw, vh, lw, lh);
            }
            CompareViewMode::SyncedTile | CompareViewMode::SplitWipe | CompareViewMode::Overlay => {
                let step = 0.08 / self.compare_synced_zoom.max(0.5);
                self.compare_synced_pan.0 =
                    (self.compare_synced_pan.0 + dx_sign * step).clamp(-0.5, 0.5);
                self.compare_synced_pan.1 =
                    (self.compare_synced_pan.1 + dy_sign * step).clamp(-0.5, 0.5);
            }
        }
        cx.notify();
    }

    pub fn compare_toggle_play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.compare_playing = !self.compare_playing;
        for (path, player) in &mut self.compare_players {
            if self.compare_playing {
                let was_ended = player.is_ended();
                player.play();
                if was_ended {
                    self.compare_awaiting_videos.insert(path.clone());
                }
            } else {
                player.pause();
            }
        }
        if self.compare_playing {
            self.compare_anim_deadlines.clear();
            self.ensure_compare_poll_loop(window, cx);
            self.ensure_compare_anim_loop(window, cx);
            self.show_toast("对比播放中", cx);
        } else {
            self.show_toast("对比已暂停", cx);
        }
        cx.notify();
    }

    pub fn compare_step_frame(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        self.compare_playing = false;
        for (path, player) in &mut self.compare_players {
            player.step_frame(delta);
            if !player.is_ended() {
                self.compare_awaiting_videos.insert(path.clone());
            }
        }
        let _ = self.poll_compare_videos_once(window, cx);
        let paths: Vec<PathBuf> = self.compare_selection.paths().to_vec();
        for p in paths {
            if is_supported_video(&p) {
                continue;
            }
            if let Some(img) = self.cache.get(&p) {
                if img.meta.is_animated {
                    let count = img.meta.frame_count.max(1) as isize;
                    let cur = self.compare_anim_frames.get(&p).copied().unwrap_or(0) as isize;
                    let next = (cur + delta as isize).rem_euclid(count) as usize;
                    self.compare_anim_frames.insert(p, next);
                }
            }
        }
        if !self.compare_awaiting_videos.is_empty() {
            self.ensure_compare_poll_loop(window, cx);
        }
        cx.notify();
    }

    pub fn compare_seek_ratio(&mut self, ratio: f32, window: &mut Window, cx: &mut Context<Self>) {
        if !ratio.is_finite() {
            return;
        }
        let r = ratio.clamp(0.0, 1.0) as f64;
        for (path, player) in &mut self.compare_players {
            let dur = player.duration().as_secs_f64();
            if dur > 0.0 {
                player.seek(Duration::from_secs_f64(dur * r));
                self.compare_awaiting_videos.insert(path.clone());
            }
        }
        self.ensure_compare_poll_loop(window, cx);
        cx.notify();
    }

    pub fn compare_seek_by(&mut self, delta_secs: f64, window: &mut Window, cx: &mut Context<Self>) {
        if !delta_secs.is_finite() {
            return;
        }
        for (path, player) in &mut self.compare_players {
            let cur = player.position().as_secs_f64();
            let dur = player.duration().as_secs_f64();
            let target = if dur > 0.0 {
                (cur + delta_secs).clamp(0.0, dur)
            } else {
                (cur + delta_secs).max(0.0)
            };
            player.seek(Duration::from_secs_f64(target));
            self.compare_awaiting_videos.insert(path.clone());
        }
        self.ensure_compare_poll_loop(window, cx);
        cx.notify();
    }

    pub fn compare_toggle_loop(&mut self, cx: &mut Context<Self>) {
        self.compare_looping = !self.compare_looping;
        self.config.video_loop = self.compare_looping;
        self.config.save();
        for player in self.compare_players.values_mut() {
            player.set_looping(self.compare_looping);
        }
        self.show_toast(
            if self.compare_looping {
                "对比循环: 开"
            } else {
                "对比循环: 关"
            },
            cx,
        );
        cx.notify();
    }

    pub fn compare_cycle_speed(&mut self, cx: &mut Context<Self>) {
        let next = next_speed_value(self.compare_speed);
        self.compare_speed = next;
        for player in self.compare_players.values_mut() {
            player.set_speed(next);
        }
        self.show_toast(format!("对比倍速: {next:.1}x"), cx);
        cx.notify();
    }

    pub fn compare_timeline_info(&self) -> (f64, f64, bool) {
        let mut best: Option<(f64, f64)> = None;
        for p in self.compare_selection.paths() {
            if let Some(player) = self.compare_players.get(p) {
                let dur = player.duration().as_secs_f64();
                let pos = player.position().as_secs_f64();
                if best.is_none_or(|(_, bd)| dur > bd) {
                    best = Some((pos, dur));
                }
            }
        }
        let (pos, dur) = best.unwrap_or((0.0, 0.0));
        (pos, dur, self.compare_playing)
    }

    pub fn compare_has_media(&self) -> (bool, bool) {
        let mut has_video = false;
        let mut has_anim = false;
        for p in self.compare_selection.paths() {
            if is_supported_video(p) {
                has_video = true;
            } else if self.cache.is_cached_animated(p) {
                has_anim = true;
            }
        }
        (has_video, has_anim)
    }

    pub fn handle_compare_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        if event.click_count == 2 {
            self.compare_reset_view(cx);
            return;
        }
        if event.click_count > 2 {
            return;
        }
        if self.compare_view_mode == CompareViewMode::SplitWipe {
            let local_x = f32::from(event.position.x) - f32::from(self.compare_viewport_origin.x);
            let inner_w = (self.compare_viewport_size.0 - 24.0).max(1.0);
            let divider_x = 12.0 + inner_w * self.compare_wipe_ratio;
            if (local_x - divider_x).abs() <= 28.0 {
                self.compare_wipe_dragging = true;
                self.compare_dragging = false;
                cx.notify();
                return;
            }
        }
        self.compare_dragging = true;
        self.compare_wipe_dragging = false;
        self.compare_drag_start_pos = (f32::from(event.position.x), f32::from(event.position.y));
        self.compare_drag_start_pan = match self.compare_view_mode {
            CompareViewMode::Collage => (self.compare_viewport.pan_x, self.compare_viewport.pan_y),
            CompareViewMode::SyncedTile | CompareViewMode::SplitWipe | CompareViewMode::Overlay => {
                self.compare_synced_pan
            }
        };
    }

    pub fn handle_compare_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_wipe_dragging {
            if event.pressed_button != Some(MouseButton::Left) {
                self.compare_wipe_dragging = false;
                cx.notify();
                return;
            }
            let local_x = f32::from(event.position.x) - f32::from(self.compare_viewport_origin.x);
            let inner_w = (self.compare_viewport_size.0 - 24.0).max(1.0);
            let next = ((local_x - 12.0) / inner_w).clamp(0.02, 0.98);
            if (next - self.compare_wipe_ratio).abs() >= 0.001 {
                self.compare_wipe_ratio = next;
                cx.notify();
            }
            return;
        }
        if !self.compare_dragging {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.compare_dragging = false;
            cx.notify();
            return;
        }
        let dx = f32::from(event.position.x) - self.compare_drag_start_pos.0;
        let dy = f32::from(event.position.y) - self.compare_drag_start_pos.1;
        let changed = match self.compare_view_mode {
            CompareViewMode::Collage => {
                let (vw, vh) = self.compare_viewport_size;
                let lw = self.compare_last_layout.canvas_w;
                let lh = self.compare_last_layout.canvas_h;
                let prev = (self.compare_viewport.pan_x, self.compare_viewport.pan_y);
                self.compare_viewport.pan_x = self.compare_drag_start_pan.0 + dx;
                self.compare_viewport.pan_y = self.compare_drag_start_pan.1 + dy;
                self.compare_viewport.clamp_pan(vw, vh, lw, lh);
                (self.compare_viewport.pan_x - prev.0).abs() >= 0.25
                    || (self.compare_viewport.pan_y - prev.1).abs() >= 0.25
            }
            CompareViewMode::SyncedTile | CompareViewMode::SplitWipe | CompareViewMode::Overlay => {
                let (bw, bh) = self
                    .compare_last_synced_tiles
                    .first()
                    .map(|t| (t.media_rect.2, t.media_rect.3))
                    .unwrap_or((
                        self.compare_viewport_size.0 * 0.5,
                        self.compare_viewport_size.1 * 0.5,
                    ));
                let ref_w = (bw * self.compare_synced_zoom).max(64.0);
                let ref_h = (bh * self.compare_synced_zoom).max(64.0);
                let next = (
                    (self.compare_drag_start_pan.0 + dx / ref_w).clamp(-0.5, 0.5),
                    (self.compare_drag_start_pan.1 + dy / ref_h).clamp(-0.5, 0.5),
                );
                let moved = (next.0 - self.compare_synced_pan.0).abs() >= 0.0005
                    || (next.1 - self.compare_synced_pan.1).abs() >= 0.0005;
                self.compare_synced_pan = next;
                moved
            }
        };
        if changed {
            cx.notify();
        }
    }

    pub fn handle_compare_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_dragging || self.compare_wipe_dragging {
            self.compare_dragging = false;
            self.compare_wipe_dragging = false;
            cx.notify();
        }
    }

    pub fn handle_compare_scroll(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dy = match event.delta {
            ScrollDelta::Lines(p) => p.y,
            ScrollDelta::Pixels(p) => f32::from(p.y) / 40.0,
        };
        if dy.abs() < 1e-4 {
            return;
        }
        let factor = if dy > 0.0 {
            1.15_f32.powf(dy.min(3.0))
        } else {
            (1.0 / 1.15_f32).powf((-dy).min(3.0))
        };
        let ax = f32::from(event.position.x - self.compare_viewport_origin.x);
        let ay = f32::from(event.position.y - self.compare_viewport_origin.y);
        self.compare_zoom_by(factor, Some((ax, ay)), cx);
    }

    fn ensure_animation_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(img) = &self.active_image else {
            return;
        };
        if !img.meta.is_animated || !self.anim_playing || self.anim_task_running {
            return;
        }
        self.anim_task_running = true;
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                let (should_continue, delay_ms) = this
                    .read_with(cx, |this, _| {
                        if let Some(img) = &this.active_image {
                            if img.meta.is_animated && this.anim_playing {
                                let d = img
                                    .frame_delays_ms
                                    .get(this.current_frame)
                                    .copied()
                                    .unwrap_or(100)
                                    .max(20);
                                return (true, d);
                            }
                        }
                        (false, 0)
                    })
                    .unwrap_or((false, 0));

                if !should_continue {
                    let _ = this.update(cx, |this, _| this.anim_task_running = false);
                    break;
                }

                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms as u64))
                    .await;

                let res = weak_win.update(cx, |_, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if let Some(img) = &this.active_image {
                            if img.meta.is_animated && this.anim_playing {
                                this.current_frame =
                                    (this.current_frame + 1) % img.meta.frame_count.max(1);
                                cx.notify();
                            }
                        }
                    });
                });
                if res.is_err() {
                    let _ = this.update(cx, |this, _| this.anim_task_running = false);
                    break;
                }
            }
        })
        .detach();
    }

    pub fn navigate(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let len = self.entries.len();
        if len == 0 {
            return;
        }
        let cur = self.current_index.unwrap_or(0) as isize;
        let next = if self.config.wrap_around {
            (cur + delta).rem_euclid(len as isize) as usize
        } else {
            (cur + delta).clamp(0, len as isize - 1) as usize
        };
        if self.current_index != Some(next) {
            self.select_index(next, window, cx);
        }
    }

    pub fn step_frame(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(img) = &self.active_image else {
            return;
        };
        if !img.meta.is_animated {
            return;
        }
        self.anim_playing = false;
        let count = img.meta.frame_count.max(1) as isize;
        self.current_frame = (self.current_frame as isize + delta).rem_euclid(count) as usize;
        cx.notify();
    }

    pub fn toggle_animation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_anim = self
            .active_image
            .as_ref()
            .is_some_and(|i| i.meta.is_animated);
        if !is_anim {
            return;
        }
        self.anim_playing = !self.anim_playing;
        if self.anim_playing {
            self.ensure_animation_loop(window, cx);
            self.show_toast("播放动画", cx);
        } else {
            self.show_toast("已暂停动画", cx);
        }
        cx.notify();
    }

    pub fn apply_transform_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(base) = self.active_image.clone() else {
            return;
        };
        if let Some((old_ov, _, _)) = self.transformed_override.take() {
            cx.drop_image(old_ov, Some(window));
        }
        if !self.transform.is_identity() {
            let (new_img, w, h) = apply_view_transform(&base, self.transform);
            self.transformed_override = Some((new_img, w, h));
        }
        self.rebuild_diag_override(window, cx);
        self.sampled_color = None;
        cx.notify();
    }

    pub fn active_quality_note(&mut self) -> Option<String> {
        let path = self.current_entry()?.path.clone();
        let active = self.active_image.as_ref()?;
        if active.meta.is_animated {
            return None;
        }
        let (w, h) = (active.width, active.height);
        if let Some((ref cp, cw, ch, ref cached)) = self.active_quality_note {
            if cp == &path && cw == w && ch == h {
                return cached.clone();
            }
        }
        let note = active.render_image.as_bytes(0).and_then(|bytes| {
            crate::color::analyze_quality_note(bytes, w, h, active.meta.raw_is_preview)
        });
        self.active_quality_note = Some((path, w, h, note.clone()));
        note
    }

    pub fn rebuild_diag_override(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((old, _, _)) = self.diag_override.take() {
            cx.drop_image(old, Some(window));
        }
        if !self.diag.is_any() || self.is_active_video() {
            return;
        }
        let (src_img, w, h) = if let Some((ov, w, h)) = &self.transformed_override {
            (ov.clone(), *w, *h)
        } else if let Some(d) = &self.active_image {
            (d.render_image.clone(), d.width, d.height)
        } else {
            return;
        };
        if let Some(bytes) = src_img.as_bytes(0) {
            if let Some(ov) = crate::color::render_diagnostic_frame(bytes, w, h, self.diag) {
                self.diag_override = Some((ov, w, h));
            }
        }
    }

    pub fn toggle_diag_exposure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.diag.exposure_warning = !self.diag.exposure_warning;
        self.rebuild_diag_override(window, cx);
        self.show_toast(
            if self.diag.exposure_warning {
                "已开启曝光预警（红=过曝 · 蓝=死黑）"
            } else {
                "已关闭曝光预警"
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_diag_focus_peaking(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.diag.focus_peaking = !self.diag.focus_peaking;
        self.rebuild_diag_override(window, cx);
        self.show_toast(
            if self.diag.focus_peaking {
                "已开启对焦峰值（绿边=清晰合焦区）"
            } else {
                "已关闭对焦峰值"
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_diag_shadow_boost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.diag.shadow_boost = !self.diag.shadow_boost;
        self.rebuild_diag_override(window, cx);
        self.show_toast(
            if self.diag.shadow_boost {
                "已开启暗部临时提亮（仅预览，不改原图）"
            } else {
                "已关闭暗部临时提亮"
            },
            cx,
        );
        cx.notify();
    }

    pub fn video_tracks(&self) -> (Vec<MpvTrack>, Vec<MpvTrack>) {
        let Some(player) = &self.active_video else {
            return (Vec::new(), Vec::new());
        };
        let mut audio = Vec::new();
        let mut subs = Vec::new();
        for t in player.list_tracks() {
            match t.kind {
                MpvTrackKind::Audio => audio.push(t),
                MpvTrackKind::Sub => subs.push(t),
            }
        }
        (audio, subs)
    }

    pub fn video_set_audio_track(&mut self, aid: i64, cx: &mut Context<Self>) {
        if let Some(player) = self.active_video.as_mut() {
            if player.set_audio_track(aid) {
                self.show_toast(format!("已切换音轨 #{aid}"), cx);
            }
            cx.notify();
        }
    }

    pub fn video_set_sub_track(&mut self, sid: Option<i64>, cx: &mut Context<Self>) {
        if let Some(player) = self.active_video.as_mut() {
            if player.set_sub_track(sid) {
                let msg = match sid {
                    Some(id) => format!("已切换字幕 #{id}"),
                    None => "已关闭字幕".to_string(),
                };
                self.show_toast(msg, cx);
            }
            cx.notify();
        }
    }

    pub fn video_open_subtitle_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_active_mpv() {
            self.show_toast("请先启用 libmpv 引擎以加载字幕", cx);
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择外挂字幕文件 (.srt / .ass / .vtt)".into()),
        });
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(sub_path) = paths.into_iter().next() {
                    let _ = weak_win.update(cx, |_, _window, cx| {
                        let _ = this.update(cx, |t, cx| {
                            if let Some(player) = t.active_video.as_mut() {
                                match player.add_external_subtitle(&sub_path) {
                                    Ok(()) => {
                                        let name = sub_path
                                            .file_name()
                                            .map(|n| n.to_string_lossy().into_owned())
                                            .unwrap_or_default();
                                        t.show_toast(format!("已加载字幕: {name}"), cx);
                                    }
                                    Err(e) => t.show_toast(format!("字幕加载失败: {e}"), cx),
                                }
                                cx.notify();
                            }
                        });
                    });
                }
            }
        })
        .detach();
    }

    pub fn video_ab_loop_step(&mut self, cx: &mut Context<Self>) {
        let Some(player) = self.active_video.as_mut() else {
            return;
        };
        if let Some(msg) = player.ab_loop_step() {
            self.show_toast(msg, cx);
            cx.notify();
        } else {
            self.show_toast("当前处于 FFmpeg 兜底模式，A-B 循环需使用 libmpv", cx);
        }
    }

    pub fn video_screenshot_lossless(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.current_entry() else {
            return;
        };
        if !self.is_active_video() {
            return;
        }
        let stem = entry
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("video")
            .to_string();
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let parent_dir = entry
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| std::env::temp_dir());
        let mut out_path = parent_dir.join(format!("{stem}_shot_{ts}.png"));
        let mut suffix = 1u32;
        while out_path.exists() && suffix < 100 {
            out_path = parent_dir.join(format!("{stem}_shot_{ts}_{suffix}.png"));
            suffix += 1;
        }

        let res = if let Some(ActiveVideoPlayer::Mpv(mpv)) = self.active_video.as_mut() {
            mpv.screenshot_lossless(&out_path)
        } else if let Some((frame, _, _)) = self.video_frame.clone() {
            save_frame_to_path(&frame, 0, &out_path)
        } else {
            Err(anyhow::anyhow!("暂无可截取的视频画面"))
        };

        match res {
            Ok(()) => {
                let name = out_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.show_toast(format!("已无损截帧: {name}"), cx);
            }
            Err(e) => {
                self.show_toast(format!("截帧失败: {e}"), cx);
            }
        }
    }

    pub fn rotate_cw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.transform.rotate_cw();
        self.apply_transform_update(window, cx);
        self.show_toast(format!("顺时针旋转 → {}°", self.transform.quarter_turns * 90), cx);
    }

    pub fn rotate_ccw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.transform.rotate_ccw();
        self.apply_transform_update(window, cx);
        self.show_toast(format!("逆时针旋转 → {}°", self.transform.quarter_turns * 90), cx);
    }

    pub fn flip_h(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.transform.flip_h = !self.transform.flip_h;
        self.apply_transform_update(window, cx);
        self.show_toast("水平翻转", cx);
    }

    pub fn flip_v(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.transform.flip_v = !self.transform.flip_v;
        self.apply_transform_update(window, cx);
        self.show_toast("垂直翻转", cx);
    }

    pub fn set_zoom_mode(&mut self, mode: ZoomMode, cx: &mut Context<Self>) {
        self.viewport.reset_to_mode(mode);
        if matches!(
            mode,
            ZoomMode::AutoFit | ZoomMode::FitWindow | ZoomMode::FitWidth | ZoomMode::FitHeight | ZoomMode::ActualSize
        ) {
            self.config.zoom_mode = mode;
            self.config.save();
        }
        cx.notify();
    }

    pub fn zoom_by(&mut self, factor: f32, anchor: Option<(f32, f32)>, cx: &mut Context<Self>) {
        let Some((w, h)) = self.displayed_dims() else {
            return;
        };
        let (vw, vh) = self.viewport_size;
        let (ax, ay) = anchor.unwrap_or((vw * 0.5, vh * 0.5));
        self.viewport
            .zoom_at(factor, ax, ay, vw, vh, w, h, self.device_scale, self.canvas_padding());
        cx.notify();
    }

    pub fn canvas_padding(&self) -> f32 {
        if self.show_clean_mode {
            0.0
        } else if self.minimal_mode {
            8.0
        } else {
            20.0
        }
    }

    pub fn toggle_fit_actual(&mut self, anchor: Option<(f32, f32)>, cx: &mut Context<Self>) {
        let is_zoomed_in = self.viewport.mode == ZoomMode::ActualSize
            || (self.viewport.mode == ZoomMode::Manual && self.viewport.scale >= 0.98);
        if is_zoomed_in {
            self.set_zoom_mode(ZoomMode::AutoFit, cx);
            self.show_toast("自动适应", cx);
            return;
        }

        let Some((w, h)) = self.displayed_dims() else {
            return;
        };
        let (vw, vh) = self.viewport_size;
        let padding = self.canvas_padding();
        let (_, _, _, _, old_scale) =
            self.viewport
                .compute_rect(vw, vh, w, h, self.device_scale, padding);
        if old_scale <= 0.0 {
            return;
        }
        // Zoom to 100% (1:1 device pixels); if already at/near 100% (small image), zoom to 200%.
        let target_scale = if old_scale < 0.98 { 1.0 } else { 2.0 };
        let (ax, ay) = anchor.unwrap_or((vw * 0.5, vh * 0.5));
        self.viewport.zoom_at(
            target_scale / old_scale,
            ax,
            ay,
            vw,
            vh,
            w,
            h,
            self.device_scale,
            padding,
        );
        self.show_toast(
            if (target_scale - 1.0).abs() < 0.01 {
                "原始大小 (100%)"
            } else {
                "放大 (200%)"
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_lock_zoom(&mut self, cx: &mut Context<Self>) {
        self.config.lock_zoom = !self.config.lock_zoom;
        self.config.save();
        self.show_toast(
            if self.config.lock_zoom {
                "已锁定缩放比例"
            } else {
                "已解除缩放锁定"
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_slideshow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.slideshow_active = !self.slideshow_active;
        self.slideshow_epoch = self.slideshow_epoch.wrapping_add(1);
        let epoch = self.slideshow_epoch;

        if self.slideshow_active {
            if self.entries.len() <= 1 {
                self.slideshow_active = false;
                self.show_toast("需要至少 2 张图片才能播放幻灯片", cx);
                return;
            }
            let secs = self.config.slideshow_interval_secs.max(0.5);
            self.show_toast(format!("幻灯片已开始 ({secs:.1}s)"), cx);
            let weak_win = window.window_handle();
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_secs_f32(secs))
                        .await;
                    let mut keep = false;
                    let res = weak_win.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            if this.slideshow_active && this.slideshow_epoch == epoch {
                                this.navigate(1, window, cx);
                                keep = true;
                            }
                        });
                    });
                    if res.is_err() || !keep {
                        break;
                    }
                }
            })
            .detach();
        } else {
            self.show_toast("幻灯片已停止", cx);
        }
        cx.notify();
    }

    pub fn cycle_checker(&mut self, cx: &mut Context<Self>) {
        self.config.checker = self.config.checker.next();
        self.config.save();
        self.show_toast(format!("背景: {}", self.config.checker.label()), cx);
        cx.notify();
    }

    pub fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        self.config.theme = self.config.theme.next();
        self.config.save();
        self.show_toast(format!("主题: {}", self.config.theme.label()), cx);
        cx.notify();
    }

    pub fn cycle_sort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        self.config.sort_by = self.config.sort_by.next();
        self.config.save();
        sort_entries(&mut self.entries, self.config.sort_by, self.config.sort_desc);
        if let Some(p) = cur_path {
            if let Some(idx) = self.entries.iter().position(|e| e.path == p) {
                self.current_index = Some(idx);
                self.center_gallery_on(idx);
            }
        }
        self.update_window_title(window);
        self.show_toast(
            format!(
                "排序: {} ({})",
                self.config.sort_by.label(),
                if self.config.sort_desc { "降序" } else { "升序" }
            ),
            cx,
        );
        cx.notify();
    }

    pub fn toggle_sort_order(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        self.config.sort_desc = !self.config.sort_desc;
        self.config.save();
        sort_entries(&mut self.entries, self.config.sort_by, self.config.sort_desc);
        if let Some(p) = cur_path {
            if let Some(idx) = self.entries.iter().position(|e| e.path == p) {
                self.current_index = Some(idx);
                self.center_gallery_on(idx);
            }
        }
        self.update_window_title(window);
        self.show_toast(
            if self.config.sort_desc { "改为降序" } else { "改为升序" },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_gallery(&mut self, cx: &mut Context<Self>) {
        self.config.show_gallery = !self.config.show_gallery;
        self.cache
            .set_derive_thumbs(!self.minimal_mode && self.config.show_gallery);
        self.config.save();
        if self.config.show_gallery {
            if let Some(idx) = self.current_index {
                self.request_visible_thumbs(idx);
                self.center_gallery_on(idx);
            }
        }
        cx.notify();
    }

    pub fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        self.config.show_inspector = !self.config.show_inspector;
        self.config.save();
        cx.notify();
    }

    pub fn toggle_grayscale(&mut self, cx: &mut Context<Self>) {
        self.grayscale = !self.grayscale;
        self.show_toast(
            if self.grayscale { "灰度预览: 开" } else { "灰度预览: 关" },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_color_picker(&mut self, cx: &mut Context<Self>) {
        self.color_picker_active = !self.color_picker_active;
        if !self.color_picker_active {
            self.sampled_color = None;
        }
        self.show_toast(
            if self.color_picker_active {
                "取色器已开启 (左键复制 HEX)"
            } else {
                "取色器已关闭"
            },
            cx,
        );
        cx.notify();
    }

    pub fn copy_image_to_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some((img, _, _)) = self.displayed_image() else {
            self.show_toast("没有可复制的图片", cx);
            return;
        };
        let src_path = self.current_entry().map(|e| e.path.clone());
        let needs_full_decode = self.active_video.is_none()
            && self.active_image.as_ref().is_some_and(|d| d.is_progressive_proxy);
        let transform = self.transform;
        let frame_idx = self.current_frame;
        cx.spawn(async move |this, cx| {
            let encoded = cx
                .background_executor()
                .spawn(async move {
                    let target_img = if needs_full_decode {
                        if let Some(path) = src_path {
                            let full = decode_full(&path).map_err(|e| format!("{e:#}"))?;
                            if transform.is_identity() {
                                full.render_image
                            } else {
                                apply_view_transform(&full, transform).0
                            }
                        } else {
                            img
                        }
                    } else {
                        img
                    };
                    encode_frame_to_png_bytes(&target_img, frame_idx).map_err(|e| format!("{e:#}"))
                })
                .await;
            let _ = this.update(cx, |this, cx| match encoded {
                Ok(png_bytes) => {
                    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
                        ImageFormat::Png,
                        png_bytes,
                    )));
                    this.show_toast("图片已复制到剪贴板", cx);
                }
                Err(e) => this.show_toast(format!("复制失败: {e}"), cx),
            });
        })
        .detach();
    }

    pub fn copy_path_to_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.current_entry().map(|e| e.path.clone()) else {
            return;
        };
        self.copy_path_str(&path, cx);
    }

    pub fn copy_path_str(&mut self, path: &Path, cx: &mut Context<Self>) {
        let text = path.to_string_lossy().into_owned();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.show_toast("路径已复制", cx);
    }

    pub fn reveal_current(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.current_entry().map(|e| e.path.clone()) {
            self.reveal_path(&path, cx);
        }
    }

    pub fn reveal_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        cx.reveal_path(path);
    }

    /// Launches the native Windows "Open With" dialog for the active media file on a
    /// background STA thread so GPUI's UI thread never stalls.
    pub fn open_with_current(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.current_entry().map(|e| e.path.clone()) else {
            return;
        };
        self.open_with_path(path, cx);
    }

    pub fn open_with_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { file_assoc::open_with_dialog(&path) })
                .await;
            if let Err(e) = res {
                let _ = this.update(cx, |t, cx| {
                    t.show_toast(format!("{e}"), cx);
                });
            }
        })
        .detach();
    }

    pub fn refresh_current_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.folder_tree.refresh();
        if self.compare_active {
            self.release_all_compare_resources(window, cx);
            let sel_paths: Vec<PathBuf> = self.compare_selection.paths().to_vec();
            for p in sel_paths {
                let dropped = self.cache.remove_path(&p);
                for img in dropped {
                    cx.drop_image(img, Some(window));
                }
            }
        }
        if let Some(dir) = self.current_dir.clone() {
            let cur_path = self.current_entry().map(|e| e.path.clone());
            if let Some(p) = cur_path.clone() {
                if self
                    .active_video
                    .as_ref()
                    .is_some_and(|v| v.path() == p.as_path())
                {
                    self.clear_active_video(window, cx);
                }
                let dropped = self.cache.remove_path(&p);
                for img in dropped {
                    cx.drop_image(img, Some(window));
                }
            }
            self.load_directory_async(dir, cur_path, false, window, cx);
            self.show_toast("已刷新", cx);
            cx.notify();
        }
    }

    pub fn delete_current_to_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.current_index.and_then(|i| self.entries.get(i)).map(|e| e.path.clone()) else {
            return;
        };
        self.delete_path_to_trash(&path, window, cx);
    }

    pub fn delete_path_to_trash(&mut self, target: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.compare_active {
            self.show_toast("对比模式下请先退出对比 (C) 再删除文件", cx);
            return;
        }
        let Some(idx) = self.entries.iter().position(|e| e.path.as_path() == target) else {
            return;
        };
        let path = self.entries[idx].path.clone();
        let name = self.entries[idx].name.clone();
        let companion_raw = if self.config.pair_raw_jpg {
            self.entries[idx]
                .companion_raw
                .clone()
                .filter(|p| p.is_file())
        } else {
            None
        };

        // Release any active ffmpeg handles before trashing so Windows does not fail with sharing violation.
        let was_active_video = self
            .active_video
            .as_ref()
            .is_some_and(|p| p.path() == path.as_path());
        if was_active_video {
            self.clear_active_video(window, cx);
        }
        if self.compare_players.contains_key(&path)
            || self.compare_video_frames.contains_key(&path)
        {
            self.release_compare_video_entry(&path, window, cx);
        }

        match trash::delete(&path) {
            Ok(()) => {
                let mut raw_trashed = None;
                if let Some(raw_path) = companion_raw {
                    if trash::delete(&raw_path).is_ok() {
                        raw_trashed = Some(raw_path);
                    }
                }
                let raw_note = if raw_trashed.is_some() {
                    " (+同名 RAW)"
                } else {
                    ""
                };
                self.remove_paths_from_state(&path, raw_trashed.as_deref(), Some(idx), window, cx);
                self.show_toast(format!("已移至回收站: {name}{raw_note}"), cx);
            }
            Err(e) => {
                if was_active_video {
                    self.select_index(idx, window, cx);
                }
                self.show_toast(format!("删除失败: {e}"), cx);
            }
        }
    }

    pub fn update_color_sample(&mut self, vx: f32, vy: f32) -> bool {
        if !self.color_picker_active {
            return false;
        }
        let prev = self.sampled_color.as_ref().map(|c| (c.x, c.y, c.rgba));
        let Some((disp_img, logical_w, logical_h)) = self.displayed_image() else {
            let changed = self.sampled_color.is_some();
            self.sampled_color = None;
            return changed;
        };
        let (rx, ry, rw, rh, _) = self.last_rect;
        if rw <= 0.0 || rh <= 0.0 || vx < rx || vy < ry || vx >= rx + rw || vy >= ry + rh {
            let changed = self.sampled_color.is_some();
            self.sampled_color = None;
            return changed;
        }
        let u = ((vx - rx) / rw).clamp(0.0, 0.999999);
        let v = ((vy - ry) / rh).clamp(0.0, 0.999999);
        let tex_sz = disp_img.size(self.current_frame.min(disp_img.frame_count().saturating_sub(1)));
        let tex_w = (tex_sz.width.0.max(1)) as u32;
        let tex_h = (tex_sz.height.0.max(1)) as u32;
        let sample_x = (u * tex_w as f32) as u32;
        let sample_y = (v * tex_h as f32) as u32;
        let px_x = (u * logical_w as f32) as u32;
        let px_y = (v * logical_h as f32) as u32;
        if let Some(rgba) = sample_bgra_frame(&disp_img, self.current_frame, tex_w, tex_h, sample_x, sample_y) {
            if prev == Some((px_x, px_y, rgba)) {
                return false;
            }
            let hex = if rgba[3] < 255 {
                format!("#{:02X}{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2], rgba[3])
            } else {
                format!("#{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2])
            };
            let hsl = rgb_to_hsl(rgba[0], rgba[1], rgba[2]);
            self.sampled_color = Some(SampledColor {
                x: px_x,
                y: px_y,
                rgba,
                hex,
                hsl,
            });
            true
        } else {
            let changed = self.sampled_color.is_some();
            self.sampled_color = None;
            changed
        }
    }

    pub fn handle_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;
        let shift = event.keystroke.modifiers.shift;
        let alt = event.keystroke.modifiers.alt;
        let plain = !ctrl && !shift && !alt;

        // Inline rename modal captures all text input.
        if self.rename_active {
            match key {
                "escape" => self.cancel_rename(cx),
                "enter" => self.commit_rename(window, cx),
                "backspace" => {
                    self.rename_stem.pop();
                    cx.notify();
                }
                "v" if ctrl && !alt => {
                    if let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        let cleaned: String = clip
                            .chars()
                            .filter(|c| !c.is_control() && !matches!(c, '/' | '\\'))
                            .take(120)
                            .collect();
                        self.rename_stem.push_str(&cleaned);
                        cx.notify();
                    }
                }
                _ if !ctrl && !alt => {
                    if let Some(ch) = &event.keystroke.key_char {
                        for c in ch.chars() {
                            if !c.is_control() {
                                self.rename_stem.push(c);
                            }
                        }
                        cx.notify();
                    }
                }
                _ => {}
            }
            return;
        }

        // Quick Archive 1..9 modal captures digits 1..9, Tab (Copy/Move), and Esc.
        if self.show_quick_archive {
            match key {
                "escape" => {
                    self.show_quick_archive = false;
                    cx.notify();
                }
                "tab" if plain => self.toggle_quick_archive_move(cx),
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" if plain => {
                    let slot = (key.as_bytes()[0] - b'1') as usize;
                    self.quick_archive_run_slot(slot, window, cx);
                }
                _ => {}
            }
            return;
        }

        // Global shortcuts shared across normal and compare modes.
        match key {
            "escape" if plain => {
                if self.context_menu_pos.take().is_some() {
                    cx.notify();
                } else if self.show_video_enhance_menu {
                    self.show_video_enhance_menu = false;
                    cx.notify();
                } else if self.show_sort_menu {
                    self.show_sort_menu = false;
                    cx.notify();
                } else if self.show_filter_overflow {
                    self.show_filter_overflow = false;
                    cx.notify();
                } else if self.show_toolbar_overflow {
                    self.show_toolbar_overflow = false;
                    cx.notify();
                } else if self.show_settings {
                    self.show_settings = false;
                    cx.notify();
                } else if self.show_help {
                    self.show_help = false;
                    cx.notify();
                } else if self.color_picker_active {
                    self.toggle_color_picker(cx);
                } else if self.compare_active {
                    self.exit_compare_mode(window, cx);
                } else if !self.gallery_selection.is_empty() {
                    self.clear_gallery_selection(cx);
                } else if self.expected_fullscreen || window.is_fullscreen() {
                    self.expected_fullscreen = false;
                    self.show_clean_mode = false;
                    if window.is_fullscreen() {
                        window.toggle_fullscreen();
                    }
                    cx.notify();
                } else if self.show_clean_mode {
                    self.show_clean_mode = false;
                    cx.notify();
                }
                return;
            }
            "f11" if plain => {
                let next = !self.expected_fullscreen;
                self.expected_fullscreen = next;
                self.show_clean_mode = next;
                if next {
                    self.show_sort_menu = false;
                    self.show_video_enhance_menu = false;
                    self.show_filter_overflow = false;
                    self.show_toolbar_overflow = false;
                }
                window.toggle_fullscreen();
                cx.notify();
                return;
            }
            "f1" if plain => {
                self.show_help = !self.show_help;
                if self.show_help {
                    self.show_settings = false;
                    self.show_toolbar_overflow = false;
                    self.show_filter_overflow = false;
                    self.show_sort_menu = false;
                    self.show_video_enhance_menu = false;
                }
                cx.notify();
                return;
            }
            "?" if !ctrl && !alt => {
                self.show_help = !self.show_help;
                if self.show_help {
                    self.show_settings = false;
                    self.show_toolbar_overflow = false;
                    self.show_filter_overflow = false;
                    self.show_sort_menu = false;
                    self.show_video_enhance_menu = false;
                }
                cx.notify();
                return;
            }
            _ if self.show_settings || self.show_help => {
                return;
            }
            "o" if ctrl && alt && !shift => {
                self.open_with_current(cx);
                return;
            }
            "o" if ctrl && shift && !alt => {
                self.open_folder_dialog(window, cx);
                return;
            }
            "o" if ctrl && !shift && !alt => {
                self.open_file_dialog(window, cx);
                return;
            }
            "a" if ctrl && !shift && !alt && !self.compare_active => {
                self.gallery_select_all(cx);
                return;
            }
            "s" if ctrl && alt && !shift => {
                if self.active_video.is_some() {
                    self.video_screenshot_lossless(cx);
                }
                return;
            }
            "s" if ctrl && !shift && !alt => {
                self.save_as_dialog(window, cx);
                return;
            }
            "l" if ctrl && !shift && !alt => {
                if self.active_video.is_some() {
                    self.video_ab_loop_step(cx);
                }
                return;
            }
            "c" if ctrl && shift && !alt => {
                self.copy_path_to_clipboard(cx);
                return;
            }
            "c" if ctrl && !shift && !alt => {
                self.copy_image_to_clipboard(cx);
                return;
            }
            "e" if ctrl && shift && !alt => {
                self.export_favorites_to_folder(window, cx);
                return;
            }
            "e" if ctrl && !shift && !alt => {
                self.reveal_current(cx);
                return;
            }
            "m" if ctrl && !shift && !alt => {
                self.toggle_quick_archive(cx);
                return;
            }
            "v" if plain => {
                self.toggle_quick_archive(cx);
                return;
            }
            "f2" if plain => {
                self.open_rename_dialog(cx);
                return;
            }
            "e" if plain => {
                self.toggle_minimal_mode(window, cx);
                return;
            }
            "h" if plain => {
                self.show_clean_mode = !self.show_clean_mode;
                cx.notify();
                return;
            }
            "b" if plain => {
                self.cycle_checker(cx);
                return;
            }
            "g" if plain => {
                self.toggle_grayscale(cx);
                return;
            }
            "i" if plain => {
                if self.minimal_mode {
                    self.config.show_inspector = true;
                    self.config.save();
                    self.promote_to_enhanced(window, cx);
                } else {
                    self.toggle_inspector(cx);
                }
                return;
            }
            "t" if plain => {
                if self.minimal_mode {
                    self.config.show_gallery = true;
                    self.config.save();
                    self.promote_to_enhanced(window, cx);
                } else {
                    self.toggle_gallery(cx);
                }
                return;
            }
            "f" if plain => {
                if self.minimal_mode {
                    self.config.show_folder_tree = true;
                    self.config.save();
                    self.promote_to_enhanced(window, cx);
                } else {
                    self.toggle_folder_tree(cx);
                }
                return;
            }
            "q" if plain => {
                self.toggle_favorite_current(window, cx);
                return;
            }
            "f5" if plain => {
                self.refresh_current_dir(window, cx);
                return;
            }
            _ => {}
        }

        // Compare-mode scoped shortcuts.
        if self.compare_active {
            match key {
                "c" if plain => self.exit_compare_mode(window, cx),
                "x" if shift && !ctrl && !alt => self.compare_clear_selection(window, cx),
                "x" if plain => self.compare_toggle_current(window, cx),
                "n" if plain => self.compare_cycle_layout(cx),
                "tab" if plain => self.compare_toggle_view_mode(cx),
                "p" if plain => self.compare_toggle_loop(cx),
                "m" if plain => self.video_toggle_muted_hint(cx),
                "space" if plain => self.compare_toggle_play(window, cx),
                "[" if plain => self.compare_step_frame(-1, window, cx),
                "]" if plain => self.compare_step_frame(1, window, cx),
                "left" if shift && !ctrl && !alt => self.compare_seek_by(-5.0, window, cx),
                "right" if shift && !ctrl && !alt => self.compare_seek_by(5.0, window, cx),
                "left" | "a" if plain => self.compare_pan_step(1.0, 0.0, cx),
                "right" | "d" if plain => self.compare_pan_step(-1.0, 0.0, cx),
                "up" | "w" if plain => self.compare_pan_step(0.0, 1.0, cx),
                "down" | "s" if plain => self.compare_pan_step(0.0, -1.0, cx),
                "=" | "+" | "add" if !ctrl && !alt => self.compare_zoom_by(1.25, None, cx),
                "-" | "_" | "subtract" if !ctrl && !alt => {
                    self.compare_zoom_by(1.0 / 1.25, None, cx)
                }
                "0" if plain => self.compare_reset_view(cx),
                _ => {}
            }
            return;
        }

        // Single-view shortcuts (strict modifier matching prevents Shift+key misfires).
        match key {
            "c" if plain => self.toggle_compare_mode(window, cx),
            "x" if shift && !ctrl && !alt => self.compare_clear_selection(window, cx),
            "x" if plain => self.compare_toggle_current(window, cx),
            "left" if ctrl && !shift && !alt => self.rotate_ccw(window, cx),
            "right" if ctrl && !shift && !alt => self.rotate_cw(window, cx),
            "up" if ctrl && !shift && !alt => {
                if self.active_video.is_some() {
                    self.video_step_speed(1, cx);
                }
            }
            "down" if ctrl && !shift && !alt => {
                if self.active_video.is_some() {
                    self.video_step_speed(-1, cx);
                }
            }
            "left" if shift && !ctrl && !alt => {
                if self.active_video.is_some() {
                    self.video_seek_by(-5.0, window, cx);
                }
            }
            "right" if shift && !ctrl && !alt => {
                if self.active_video.is_some() {
                    self.video_seek_by(5.0, window, cx);
                }
            }
            "left" | "pageup" | "a" if plain => self.navigate(-1, window, cx),
            "right" | "pagedown" | "d" if plain => self.navigate(1, window, cx),
            "home" if plain => self.select_index(0, window, cx),
            "end" if plain => {
                if !self.entries.is_empty() {
                    self.select_index(self.entries.len() - 1, window, cx);
                }
            }
            "s" if plain => self.toggle_slideshow(window, cx),
            "delete" if plain => self.delete_current_to_trash(window, cx),
            "=" | "+" | "add" if !ctrl && !alt => self.zoom_by(1.25, None, cx),
            "-" | "_" | "subtract" if !ctrl && !alt => self.zoom_by(1.0 / 1.25, None, cx),
            "0" if plain => self.set_zoom_mode(ZoomMode::AutoFit, cx),
            "1" if plain => self.set_zoom_mode(ZoomMode::ActualSize, cx),
            "9" if plain => self.set_zoom_mode(ZoomMode::FitWindow, cx),
            "w" if plain => self.set_zoom_mode(ZoomMode::FitWidth, cx),
            "r" if plain => self.rotate_cw(window, cx),
            "l" if plain => self.rotate_ccw(window, cx),
            "h" if shift && !ctrl && !alt => self.flip_h(window, cx),
            "v" if shift && !ctrl && !alt => self.flip_v(window, cx),
            "k" if plain => self.toggle_color_picker(cx),
            "z" if plain => self.toggle_lock_zoom(cx),
            "p" if plain => {
                if self.active_video.is_some() {
                    self.video_toggle_loop(window, cx);
                }
            }
            "m" if plain => {
                if self.active_video.is_some() {
                    self.video_toggle_muted_hint(cx);
                }
            }
            "space" if plain => {
                if self.active_video.is_some() {
                    self.video_toggle_play(window, cx);
                } else {
                    self.toggle_animation(window, cx);
                }
            }
            "[" if plain => {
                if self.active_video.is_some() {
                    self.video_step_frame(-1, window, cx);
                } else {
                    self.step_frame(-1, cx);
                }
            }
            "]" if plain => {
                if self.active_video.is_some() {
                    self.video_step_frame(1, window, cx);
                } else {
                    self.step_frame(1, cx);
                }
            }
            _ => {}
        }
    }

    pub fn handle_canvas_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        let vx = f32::from(event.position.x - self.viewport_origin.x);
        let vy = f32::from(event.position.y - self.viewport_origin.y);

        if self.color_picker_active {
            self.update_color_sample(vx, vy);
            if let Some(c) = &self.sampled_color {
                let hex = c.hex.clone();
                cx.write_to_clipboard(ClipboardItem::new_string(hex.clone()));
                self.show_toast(format!("已复制颜色 {hex}"), cx);
            }
            return;
        }

        if event.click_count >= 2 {
            self.swipe_start_pos = None;
            if event.click_count % 2 == 0 {
                self.toggle_fit_actual(Some((vx, vy)), cx);
            }
            return;
        }

        // When the image fits horizontally (AutoFit/FitWindow or zoomed out), record left-drag
        // start as a horizontal swipe gesture so phone RDP / touchpad users can swipe prev/next!
        let can_pan = !matches!(self.viewport.mode, ZoomMode::AutoFit | ZoomMode::FitWindow)
            && (self.last_rect.2 > self.viewport_size.0 + 2.0
                || self.last_rect.3 > self.viewport_size.1 + 2.0);
        if !can_pan {
            self.dragging = false;
            self.swipe_start_pos = Some((f32::from(event.position.x), f32::from(event.position.y)));
            return;
        }
        self.swipe_start_pos = None;
        self.dragging = true;
        self.drag_start_pos = (f32::from(event.position.x), f32::from(event.position.y));
        self.drag_start_pan = (self.viewport.pan_x, self.viewport.pan_y);
        cx.notify();
    }

    pub fn handle_canvas_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let vx = f32::from(event.position.x - self.viewport_origin.x);
        let vy = f32::from(event.position.y - self.viewport_origin.y);
        self.cursor_viewport_pos = Some((vx, vy));

        if self.color_picker_active {
            if self.update_color_sample(vx, vy) {
                cx.notify();
            }
            return;
        }

        if self.dragging {
            if event.pressed_button != Some(MouseButton::Left) {
                self.dragging = false;
                cx.notify();
                return;
            }
            if let Some((w, h)) = self.displayed_dims() {
                if matches!(self.viewport.mode, ZoomMode::AutoFit | ZoomMode::FitWindow) {
                    self.dragging = false;
                    cx.notify();
                    return;
                }
                let dx = f32::from(event.position.x) - self.drag_start_pos.0;
                let dy = f32::from(event.position.y) - self.drag_start_pos.1;
                let (vw, vh) = self.viewport_size;
                let (_, _, dw, dh, scale) = self.viewport.compute_rect(
                    vw,
                    vh,
                    w,
                    h,
                    self.device_scale,
                    self.canvas_padding(),
                );
                let prev_px = self.viewport.pan_x;
                let prev_py = self.viewport.pan_y;
                self.viewport.mode = ZoomMode::Manual;
                self.viewport.scale = scale;
                self.viewport.pan_x = self.drag_start_pan.0 + dx;
                self.viewport.pan_y = self.drag_start_pan.1 + dy;
                self.viewport.clamp_pan(vw, vh, dw, dh);
                if (self.viewport.pan_x - prev_px).abs() >= 0.25
                    || (self.viewport.pan_y - prev_py).abs() >= 0.25
                {
                    cx.notify();
                }
            } else {
                self.dragging = false;
            }
        }
    }

    pub fn handle_canvas_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((sx, sy)) = self.swipe_start_pos.take() {
            let dx = f32::from(event.position.x) - sx;
            let dy = f32::from(event.position.y) - sy;
            if dx.abs() >= 56.0 && dx.abs() > dy.abs() * 1.35 && self.entries.len() > 1 {
                self.navigate(if dx < 0.0 { 1 } else { -1 }, window, cx);
                return;
            }
        }
        if self.dragging {
            self.dragging = false;
            cx.notify();
        }
    }

    pub fn handle_canvas_scroll(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dy = match event.delta {
            ScrollDelta::Lines(p) => p.y,
            ScrollDelta::Pixels(p) => f32::from(p.y) / 40.0,
        };
        if dy.abs() < 1e-4 {
            return;
        }

        // Shift+Wheel flips images; normal Wheel zooms anchored at cursor (ImageGlass default!).
        if event.modifiers.shift {
            self.navigate(if dy < 0.0 { 1 } else { -1 }, window, cx);
            return;
        }

        let Some((w, h)) = self.displayed_dims() else {
            return;
        };
        let (vw, vh) = self.viewport_size;
        let ax = f32::from(event.position.x - self.viewport_origin.x);
        let ay = f32::from(event.position.y - self.viewport_origin.y);
        let factor = if dy > 0.0 {
            1.15_f32.powf(dy.min(3.0))
        } else {
            (1.0 / 1.15_f32).powf((-dy).min(3.0))
        };
        self.viewport
            .zoom_at(factor, ax, ay, vw, vh, w, h, self.device_scale, self.canvas_padding());
        cx.notify();
    }

    pub fn handle_gallery_scroll(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let delta = match event.delta {
            ScrollDelta::Lines(p) => {
                if p.x.abs() > p.y.abs() {
                    -p.x * 96.0
                } else {
                    -p.y * 96.0
                }
            }
            ScrollDelta::Pixels(p) => {
                if f32::from(p.x).abs() > f32::from(p.y).abs() {
                    -f32::from(p.x)
                } else {
                    -f32::from(p.y)
                }
            }
        };
        let win_w = f32::from(window.bounds().size.width).max(400.0);
        self.last_window_width = win_w;
        let total_w = self.entries.len() as f32 * crate::ui::GALLERY_ITEM_PITCH;
        let max_scroll = (total_w - win_w).max(0.0);
        self.gallery_scroll_offset = (self.gallery_scroll_offset + delta).clamp(0.0, max_scroll);
        let center = ((self.gallery_scroll_offset + win_w * 0.5) / crate::ui::GALLERY_ITEM_PITCH)
            .floor()
            .max(0.0) as usize;
        if !self.entries.is_empty() {
            self.request_visible_thumbs(center.min(self.entries.len() - 1));
            self.ensure_poll_loop(window, cx);
        }
        cx.notify();
    }

    pub fn handle_external_drop(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_dragging_files = false;
        if self.ole_drag_in_progress {
            return;
        }
        let dropped: Vec<PathBuf> = paths.paths().to_vec();
        self.open_paths(dropped, window, cx);
    }
}

impl Drop for LumeView {
    fn drop(&mut self) {
        self.dir_watcher = None;
        self.flush_window_bounds();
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
    let bytes = include_bytes!("../assets/lumeview_128.png");
    let mut rgba = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    // GPUI RenderImage expects BGRA pixel order.
    for px in rgba.chunks_exact_mut(4) {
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
        in_x && dist_bottom >= 0.0 && dist_bottom <= 112.0
    } else {
        in_x && dist_bottom >= 0.0 && dist_bottom <= 80.0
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
        assert!(!next_minimal_pill_visible(false, 640.0, 400.0, 1280.0, 800.0));
        // Just above 80px trigger zone stays hidden.
        assert!(!next_minimal_pill_visible(false, 640.0, 710.0, 1280.0, 800.0));
        // Entering bottom 80px reveals pill.
        assert!(next_minimal_pill_visible(false, 640.0, 740.0, 1280.0, 800.0));
        // Once visible, moving into 80..112px deadband keeps it steady (no flicker).
        assert!(next_minimal_pill_visible(true, 640.0, 700.0, 1280.0, 800.0));
        // Moving above 112px from bottom hides immediately.
        assert!(!next_minimal_pill_visible(true, 640.0, 680.0, 1280.0, 800.0));
        // Cursor outside window bounds hides cleanly.
        assert!(!next_minimal_pill_visible(true, -5.0, 760.0, 1280.0, 800.0));
        assert!(!next_minimal_pill_visible(true, 640.0, 810.0, 1280.0, 800.0));
    }
}
