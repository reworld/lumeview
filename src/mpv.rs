//! Dynamic `libmpv-2.dll` zero-copy D3D11 video playback engine (no compile-time link dep).
//!
//! Dynamically loads `libmpv-2.dll` (or `mpv-2.dll`) at runtime only while playing a video,
//! embedding `vo=gpu-next` + `gpu-api=d3d11` + `hwdec=auto-safe` inside a `WS_DISABLED` Win32
//! child `HWND` so GPUI retains all mouse/keyboard input, while automatically hiding the child
//! `HWND` whenever a GPUI modal, drawer, or menu overlaps the canvas.

use crate::config::{VideoHdrHintMode, VideoInterpMode, VideoSuperResMode};
use crate::video::{HdrTransfer, ToolSource, VideoMeta};
use anyhow::{Result, anyhow};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::env;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant, UNIX_EPOCH};

type MpvApiCacheKey = (PathBuf, u64, u64);
type MpvApiCacheMap = Mutex<HashMap<MpvApiCacheKey, Option<(u16, u16)>>>;

static MPV_API_CACHE: LazyLock<MpvApiCacheMap> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Clears cached `libmpv` API version probe results (e.g. after installing or removing a DLL).
pub fn invalidate_libmpv_api_cache() {
    MPV_API_CACHE.lock().clear();
}

/// Discovery candidate filenames for `libmpv` on Windows.
#[cfg(windows)]
const MPV_DLL_NAMES: &[&str] = &["libmpv-2.dll", "mpv-2.dll", "libmpv.dll"];

/// Discovers `libmpv-2.dll` along with its source priority.
///
/// Search order:
/// 1. Explicit `override_mpv` (file path or directory containing `libmpv-2.dll`).
/// 2. Environment variables `LUMEVIEW_MPV`, `MPV_PATH`.
/// 3. Managed components directory (`%LOCALAPPDATA%\LumeView\components\mpv[\bin]`).
/// 4. Directory containing `lumeview.exe`.
/// 5. System `PATH`.
pub fn locate_libmpv_with_source(override_mpv: Option<&str>) -> Option<(PathBuf, ToolSource)> {
    #[cfg(not(windows))]
    {
        let _ = override_mpv;
        None
    }
    #[cfg(windows)]
    {
        let mut candidates: Vec<(PathBuf, ToolSource)> = Vec::new();

        if let Some(path) = override_mpv.and_then(normalize_path_str) {
            candidates.push((path, ToolSource::Custom));
        }
        for var in ["LUMEVIEW_MPV", "MPV_PATH"] {
            if let Some(val) = env::var_os(var) {
                let lossy = val.to_string_lossy();
                if let Some(path) = normalize_path_str(&lossy) {
                    candidates.push((path, ToolSource::EnvVar));
                }
            }
        }
        if let Some(managed) = crate::config::managed_components_dir() {
            let root = managed.join("mpv");
            candidates.push((root.clone(), ToolSource::Managed));
            candidates.push((root.join("bin"), ToolSource::Managed));
        }
        if let Ok(exe) = env::current_exe()
            && let Some(dir) = exe.parent()
        {
            candidates.push((dir.to_path_buf(), ToolSource::AppDir));
        }
        if let Some(path_var) = env::var_os("PATH") {
            for p in env::split_paths(&path_var) {
                candidates.push((p, ToolSource::SystemPath));
            }
        }

        for (cand, src) in candidates {
            if cand.is_file() {
                if is_mpv_dll(&cand) {
                    return Some((cand, src));
                }
            } else if cand.is_dir() {
                for name in MPV_DLL_NAMES {
                    let p = cand.join(name);
                    if p.is_file() {
                        return Some((p, src));
                    }
                }
            }
        }
        None
    }
}

/// Convenience helper returning just the discovered `libmpv` DLL path.
pub fn find_libmpv(override_mpv: Option<&str>) -> Option<PathBuf> {
    locate_libmpv_with_source(override_mpv).map(|(p, _)| p)
}

/// Discovery candidate filenames for `yt-dlp` on Windows.
#[cfg(windows)]
const YTDLP_EXE_NAMES: &[&str] = &["yt-dlp.exe", "yt-dlp_x86.exe"];

/// Discovers `yt-dlp.exe` along with its source priority.
///
/// Search order:
/// 1. Explicit `override_ytdlp` (file path or directory containing `yt-dlp.exe`).
/// 2. Environment variables `LUMEVIEW_YTDLP`, `YTDLP_PATH`.
/// 3. Managed components directory (`%LOCALAPPDATA%\LumeView\components\yt-dlp`).
/// 4. Directory containing `lumeview.exe`.
/// 5. System `PATH`.
pub fn locate_ytdlp_with_source(override_ytdlp: Option<&str>) -> Option<(PathBuf, ToolSource)> {
    #[cfg(not(windows))]
    {
        let _ = override_ytdlp;
        None
    }
    #[cfg(windows)]
    {
        let mut candidates: Vec<(PathBuf, ToolSource)> = Vec::new();

        if let Some(path) = override_ytdlp.and_then(normalize_path_str) {
            candidates.push((path, ToolSource::Custom));
        }
        for var in ["LUMEVIEW_YTDLP", "YTDLP_PATH"] {
            if let Some(val) = env::var_os(var) {
                let lossy = val.to_string_lossy();
                if let Some(path) = normalize_path_str(&lossy) {
                    candidates.push((path, ToolSource::EnvVar));
                }
            }
        }
        if let Some(managed) = crate::config::managed_components_dir() {
            let root = managed.join("yt-dlp");
            candidates.push((root.clone(), ToolSource::Managed));
            candidates.push((root.join("bin"), ToolSource::Managed));
        }
        if let Ok(exe) = env::current_exe()
            && let Some(dir) = exe.parent()
        {
            candidates.push((dir.to_path_buf(), ToolSource::AppDir));
        }
        if let Some(path_var) = env::var_os("PATH") {
            for p in env::split_paths(&path_var) {
                candidates.push((p, ToolSource::SystemPath));
            }
        }

        for (cand, src) in candidates {
            if cand.is_file() {
                if is_ytdlp_exe(&cand) {
                    return Some((cand, src));
                }
            } else if cand.is_dir() {
                for name in YTDLP_EXE_NAMES {
                    let p = cand.join(name);
                    if p.is_file() {
                        return Some((p, src));
                    }
                }
            }
        }
        None
    }
}

/// Convenience helper returning just the discovered `yt-dlp.exe` path.
pub fn find_ytdlp(override_ytdlp: Option<&str>) -> Option<PathBuf> {
    locate_ytdlp_with_source(override_ytdlp).map(|(p, _)| p)
}

#[cfg(windows)]
fn is_ytdlp_exe(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    YTDLP_EXE_NAMES
        .iter()
        .any(|expected| name.eq_ignore_ascii_case(expected))
}

#[cfg(windows)]
fn normalize_path_str(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

#[cfg(windows)]
fn is_mpv_dll(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    MPV_DLL_NAMES
        .iter()
        .any(|expected| name.eq_ignore_ascii_case(expected))
}

/// Options supplied when opening a video via `libmpv`.
#[derive(Debug, Clone)]
pub struct MpvOpenOptions {
    pub looping: bool,
    pub muted: bool,
    pub volume: u8,
    pub speed: f64,
    pub hwdec: bool,
    pub hdr_passthrough: bool,
    pub hdr_hint_mode: VideoHdrHintMode,
    pub sr_mode: VideoSuperResMode,
    pub rtx_hdr: bool,
    pub interp_mode: VideoInterpMode,
    pub start_pos: Option<Duration>,
    pub start_paused: bool,
    pub image_lut: Option<String>,
    pub is_stream: bool,
    pub is_loopback_stream: bool,
    pub ytdlp_path: Option<PathBuf>,
}

/// Track category reported by `libmpv`'s `track-list`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MpvTrackKind {
    Audio,
    Sub,
}

/// Audio or subtitle track entry queried dynamically from `libmpv`.
#[derive(Debug, Clone)]
pub struct MpvTrack {
    pub id: i64,
    pub kind: MpvTrackKind,
    pub title: String,
    pub lang: String,
    pub selected: bool,
    pub external: bool,
}

impl MpvTrack {
    pub fn display_label(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if !self.title.is_empty() {
            parts.push(&self.title);
        }
        if !self.lang.is_empty()
            && !self
                .title
                .to_ascii_lowercase()
                .contains(&self.lang.to_ascii_lowercase())
        {
            parts.push(&self.lang);
        }
        if parts.is_empty() {
            if self.external {
                if crate::i18n::is_en() {
                    format!("External #{}", self.id)
                } else {
                    format!("外挂 #{}", self.id)
                }
            } else if crate::i18n::is_en() {
                format!("Track #{}", self.id)
            } else {
                format!("轨道 #{}", self.id)
            }
        } else {
            let mut s = parts.join(" · ");
            if self.external {
                s.push_str(crate::i18n::tr(" (外挂)", " (External)"));
            }
            s
        }
    }
}

/// Live activation state for optional NVIDIA / `libplacebo` D3D11 enhancements.
#[derive(Debug, Clone)]
pub struct MpvEnhanceStatus {
    pub vsr_requested: bool,
    pub vsr_active: bool,
    pub true_hdr_requested: bool,
    pub true_hdr_active: bool,
    pub interp_requested: VideoInterpMode,
    pub interp_active: bool,
    pub target_max_luma: Option<f64>,
    pub notice: Option<String>,
}

impl Default for MpvEnhanceStatus {
    fn default() -> Self {
        Self {
            vsr_requested: false,
            vsr_active: false,
            true_hdr_requested: false,
            true_hdr_active: false,
            interp_requested: VideoInterpMode::Off,
            interp_active: false,
            target_max_luma: None,
            notice: None,
        }
    }
}

/// Builds the `d3d11vpp` filter string for the requested D3D11 enhancement combination.
pub fn build_d3d11vpp_filter(sr_mode: VideoSuperResMode, enable_true_hdr: bool) -> Option<String> {
    match (sr_mode, enable_true_hdr) {
        (VideoSuperResMode::RtxVsr2x, true) => {
            Some("d3d11vpp=scale=2:scaling-mode=nvidia:format=x2bgr10:nvidia-true-hdr".to_string())
        }
        (VideoSuperResMode::RtxVsr2x, false) => {
            Some("d3d11vpp=scale=2:scaling-mode=nvidia".to_string())
        }
        (VideoSuperResMode::Off, true) => {
            Some("d3d11vpp=format=x2bgr10:nvidia-true-hdr".to_string())
        }
        (VideoSuperResMode::Off, false) => None,
    }
}

/// Formats a compact badge string representing the currently configured video enhancement state.
pub fn format_enhance_badge(
    sr_mode: VideoSuperResMode,
    rtx_hdr: bool,
    interp_mode: VideoInterpMode,
) -> Option<String> {
    let mut parts: Vec<&'static str> = Vec::new();
    if sr_mode == VideoSuperResMode::RtxVsr2x {
        parts.push("VSR");
    }
    if rtx_hdr {
        parts.push("HDR");
    }
    match interp_mode {
        VideoInterpMode::DisplayResample => parts.push(crate::i18n::tr("平滑", "Smooth")),
        VideoInterpMode::PlaceboMotion => parts.push(crate::i18n::tr("运动", "Motion")),
        VideoInterpMode::Off => {}
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("·"))
    }
}

/// Status update produced by [`MpvPlayer::poll`].
#[derive(Debug, Default)]
pub struct MpvPollUpdate {
    pub changed: bool,
    pub eof: bool,
    pub error: Option<String>,
}

/// Probes the client API `(major, minor)` version exported by a `libmpv-2.dll`,
/// immediately unloading the DLL afterwards so the file is never held locked.
/// Probes `libmpv-2.dll`'s C API version (`(major, minor)`) via `LoadLibraryExW` and caches
/// the result keyed by `(path, file_size, mtime)` so Settings switches never repeatedly load
/// and unload a 30+ MB DLL on disk.
pub fn probe_libmpv_api_version(dll_path: &Path) -> Option<(u16, u16)> {
    #[cfg(windows)]
    {
        let meta = std::fs::metadata(dll_path).ok()?;
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let cache_key = (dll_path.to_path_buf(), meta.len(), mtime);
        if let Some(hit) = MPV_API_CACHE.lock().get(&cache_key).copied() {
            return hit;
        }
        let result = (|| {
            let lib = win_mpv::MpvLibrary::load(dll_path).ok()?;
            let raw = unsafe { (lib.mpv_client_api_version)() };
            let major = ((raw >> 16) & 0xFFFF) as u16;
            let minor = (raw & 0xFFFF) as u16;
            Some((major, minor))
        })();
        MPV_API_CACHE.lock().insert(cache_key, result);
        result
    }
    #[cfg(not(windows))]
    {
        let _ = dll_path;
        None
    }
}

/// Extracts the Win32 `HWND` integer from a GPUI window via `raw-window-handle`.
pub fn extract_window_hwnd(window: &gpui::Window) -> Option<isize> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let handle = HasWindowHandle::window_handle(window).ok()?;
        match handle.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

#[cfg(windows)]
pub use win_mpv::MpvPlayer;

#[cfg(not(windows))]
pub struct MpvPlayer {
    path: PathBuf,
    meta: VideoMeta,
    enhance: MpvEnhanceStatus,
}

#[cfg(not(windows))]
impl MpvPlayer {
    pub fn open(
        _path: PathBuf,
        _dll_path: &Path,
        _parent_hwnd: isize,
        _opts: MpvOpenOptions,
    ) -> Result<Self> {
        Err(anyhow!("libmpv 子窗口渲染当前仅支持 Windows"))
    }
    pub fn poll(&mut self) -> MpvPollUpdate {
        MpvPollUpdate::default()
    }
    pub fn play(&mut self) {}
    pub fn pause(&mut self) {}
    pub fn toggle_play(&mut self) -> bool {
        false
    }
    pub fn is_playing(&self) -> bool {
        false
    }
    pub fn is_ended(&self) -> bool {
        false
    }
    pub fn seek(&mut self, _pos: Duration) {}
    pub fn step_frame(&mut self, _delta: i32) {}
    pub fn set_speed(&mut self, _speed: f64) {}
    pub fn set_looping(&mut self, _looping: bool) {}
    pub fn set_muted(&mut self, _muted: bool) {}
    pub fn is_muted(&self) -> bool {
        true
    }
    pub fn set_volume(&mut self, _vol: u8) {}
    pub fn list_tracks(&self) -> Vec<MpvTrack> {
        Vec::new()
    }
    pub fn set_audio_track(&mut self, _aid: i64) -> bool {
        false
    }
    pub fn set_sub_track(&mut self, _sid: Option<i64>) -> bool {
        false
    }
    pub fn add_external_subtitle(&mut self, _path: &Path) -> Result<()> {
        Err(anyhow!("当前平台不支持 libmpv 字幕"))
    }
    pub fn screenshot_lossless(&mut self, _out_path: &Path) -> Result<()> {
        Err(anyhow!("当前平台不支持 libmpv 截帧"))
    }
    pub fn ab_loop_state(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    pub fn ab_loop_step(&mut self) -> String {
        "当前平台不支持 A-B 循环".to_string()
    }
    pub fn ab_loop_clear(&mut self) {}
    pub fn set_hdr_hint_mode(&mut self, _mode: VideoHdrHintMode) -> bool {
        false
    }
    pub fn set_d3d11_enhance(
        &mut self,
        _sr_mode: VideoSuperResMode,
        _rtx_hdr: bool,
        _interp_mode: VideoInterpMode,
    ) -> bool {
        false
    }
    pub fn set_image_lut(&mut self, _path: Option<&Path>) -> bool {
        false
    }
    pub fn image_lut_active(&self) -> bool {
        false
    }
    pub fn enhance_status(&self) -> &MpvEnhanceStatus {
        &self.enhance
    }
    pub fn take_pending_notice(&mut self) -> Option<String> {
        None
    }
    pub fn needs_initial_poll(&self) -> bool {
        false
    }
    pub fn sync_viewport(
        &mut self,
        _rect_phys: (i32, i32, i32, i32),
        _visible: bool,
        _zoom_ratio: f32,
        _pan_norm: (f32, f32),
    ) {
    }
    pub fn meta(&self) -> &VideoMeta {
        &self.meta
    }
    pub fn position(&self) -> Duration {
        Duration::ZERO
    }
    pub fn duration(&self) -> Duration {
        Duration::ZERO
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn backend_label(&self) -> String {
        "libmpv".to_string()
    }
}

#[cfg(windows)]
mod win_mpv {
    use super::*;
    use std::ffi::{CStr, CString, OsStr, c_char, c_double, c_int, c_ulong, c_void};
    use std::fs;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use std::sync::Once;

    #[allow(clippy::upper_case_acronyms)]
    type HMODULE = isize;
    #[allow(clippy::upper_case_acronyms)]
    type HWND = isize;
    #[allow(clippy::upper_case_acronyms)]
    type HINSTANCE = isize;
    #[allow(clippy::upper_case_acronyms)]
    type HBRUSH = isize;
    #[allow(clippy::upper_case_acronyms)]
    type ATOM = u16;
    #[allow(clippy::upper_case_acronyms)]
    type LRESULT = isize;
    #[allow(clippy::upper_case_acronyms)]
    type WPARAM = usize;
    #[allow(clippy::upper_case_acronyms)]
    type LPARAM = isize;
    #[allow(clippy::upper_case_acronyms)]
    type BOOL = i32;

    const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x0000_0008;
    const WS_CHILD: u32 = 0x4000_0000;
    const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
    const WS_CLIPCHILDREN: u32 = 0x0200_0000;
    const WS_DISABLED: u32 = 0x0800_0000;
    const WS_EX_NOPARENTNOTIFY: u32 = 0x0000_0004;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SW_HIDE: i32 = 0;
    const SW_SHOWNOACTIVATE: i32 = 4;
    const BLACK_BRUSH: i32 = 4;

    const MPV_FORMAT_FLAG: c_int = 3;
    const MPV_FORMAT_INT64: c_int = 4;
    const MPV_FORMAT_DOUBLE: c_int = 5;

    const MPV_EVENT_NONE: c_int = 0;
    const MPV_EVENT_SHUTDOWN: c_int = 1;
    const MPV_EVENT_LOG_MESSAGE: c_int = 2;
    const MPV_EVENT_END_FILE: c_int = 7;
    const MPV_EVENT_FILE_LOADED: c_int = 8;
    const MPV_EVENT_VIDEO_RECONFIG: c_int = 17;

    const MPV_END_FILE_REASON_EOF: c_int = 0;
    const MPV_END_FILE_REASON_ERROR: c_int = 4;

    const MPV_LOG_LEVEL_ERROR: c_int = 20;
    const MPV_LOG_LEVEL_WARN: c_int = 30;

    #[repr(C)]
    struct MpvEventLogMessage {
        prefix: *const c_char,
        level: *const c_char,
        text: *const c_char,
        log_level: c_int,
    }

    #[repr(C)]
    struct WndClassExW {
        cb_size: u32,
        style: u32,
        lpfn_wnd_proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: HINSTANCE,
        h_icon: isize,
        h_cursor: isize,
        h_br_background: HBRUSH,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
        h_icon_sm: isize,
    }

    #[repr(C)]
    struct MpvEvent {
        event_id: c_int,
        error: c_int,
        reply_userdata: u64,
        data: *mut c_void,
    }

    #[repr(C)]
    struct MpvEventEndFile {
        reason: c_int,
        error: c_int,
        playlist_entry_id: i64,
        playlist_insert_id: i64,
        playlist_insert_num_entries: c_int,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(lp_lib_file_name: *const u16, h_file: isize, dw_flags: u32) -> HMODULE;
        fn FreeLibrary(h_lib_module: HMODULE) -> BOOL;
        fn GetProcAddress(h_module: HMODULE, lp_proc_name: *const c_char) -> *const c_void;
        fn GetModuleHandleW(lp_module_name: *const u16) -> HINSTANCE;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassExW(lpwcx: *const WndClassExW) -> ATOM;
        fn DefWindowProcW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            hwnd_parent: HWND,
            h_menu: isize,
            h_instance: HINSTANCE,
            lp_param: *mut c_void,
        ) -> HWND;
        fn DestroyWindow(hwnd: HWND) -> BOOL;
        fn SetWindowPos(
            hwnd: HWND,
            hwnd_insert_after: HWND,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> BOOL;
        fn ShowWindow(hwnd: HWND, n_cmd_show: i32) -> BOOL;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn GetStockObject(i: i32) -> HBRUSH;
    }

    fn to_wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    fn to_wide_str(s: &str) -> Vec<u16> {
        to_wide(OsStr::new(s))
    }

    fn ensure_host_window_class() -> Vec<u16> {
        static REGISTER_ONCE: Once = Once::new();
        let class_name = to_wide_str("LumeViewMpvHostClass");
        REGISTER_ONCE.call_once(|| unsafe {
            let hinst = GetModuleHandleW(null());
            let wc = WndClassExW {
                cb_size: std::mem::size_of::<WndClassExW>() as u32,
                style: 0,
                lpfn_wnd_proc: DefWindowProcW,
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: hinst,
                h_icon: 0,
                h_cursor: 0,
                h_br_background: GetStockObject(BLACK_BRUSH),
                lpsz_menu_name: null(),
                lpsz_class_name: class_name.as_ptr(),
                h_icon_sm: 0,
            };
            let _ = RegisterClassExW(&wc);
        });
        class_name
    }

    /// Dynamically loaded `libmpv-2.dll` function table. Freed automatically on `Drop`.
    pub(super) struct MpvLibrary {
        module: HMODULE,
        pub mpv_client_api_version: unsafe extern "C" fn() -> c_ulong,
        mpv_create: unsafe extern "C" fn() -> *mut c_void,
        mpv_initialize: unsafe extern "C" fn(*mut c_void) -> c_int,
        mpv_terminate_destroy: unsafe extern "C" fn(*mut c_void),
        mpv_set_option:
            unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int,
        mpv_set_option_string:
            unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
        mpv_set_property:
            unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int,
        mpv_set_property_string:
            unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
        mpv_get_property:
            unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int,
        mpv_get_property_string: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char,
        mpv_free: unsafe extern "C" fn(*mut c_void),
        mpv_command: unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int,
        mpv_wait_event: unsafe extern "C" fn(*mut c_void, c_double) -> *const MpvEvent,
        mpv_error_string: unsafe extern "C" fn(c_int) -> *const c_char,
        mpv_request_log_messages: Option<unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int>,
    }

    impl MpvLibrary {
        pub fn load(dll_path: &Path) -> Result<Self> {
            // MSDN: LOAD_WITH_ALTERED_SEARCH_PATH has undefined behavior on relative paths.
            let load_flags = if dll_path.is_absolute() {
                LOAD_WITH_ALTERED_SEARCH_PATH
            } else {
                0
            };
            let wide = to_wide(dll_path.as_os_str());
            let module = unsafe { LoadLibraryExW(wide.as_ptr(), 0, load_flags) };
            if module == 0 {
                return Err(anyhow!(
                    "无法加载 libmpv 动态库: {}（请确认架构为 x64 且依赖完整）",
                    dll_path.display()
                ));
            }

            macro_rules! load_sym {
                ($name:literal, $ty:ty) => {{
                    let ptr = unsafe {
                        GetProcAddress(module, concat!($name, "\0").as_ptr().cast::<c_char>())
                    };
                    if ptr.is_null() {
                        unsafe { FreeLibrary(module) };
                        return Err(anyhow!("libmpv 缺少导出符号 {}", $name));
                    }
                    unsafe { std::mem::transmute::<*const c_void, $ty>(ptr) }
                }};
            }

            let mpv_client_api_version =
                load_sym!("mpv_client_api_version", unsafe extern "C" fn() -> c_ulong);
            let raw_ver = unsafe { mpv_client_api_version() };
            let major = raw_ver >> 16;
            if major != 2 {
                unsafe { FreeLibrary(module) };
                return Err(anyhow!(
                    "不兼容的 libmpv API 版本 v{major}.{}（需要 API v2 / libmpv-2.dll）",
                    raw_ver & 0xFFFF
                ));
            }

            Ok(Self {
                module,
                mpv_client_api_version,
                mpv_create: load_sym!("mpv_create", unsafe extern "C" fn() -> *mut c_void),
                mpv_initialize: load_sym!(
                    "mpv_initialize",
                    unsafe extern "C" fn(*mut c_void) -> c_int
                ),
                mpv_terminate_destroy: load_sym!(
                    "mpv_terminate_destroy",
                    unsafe extern "C" fn(*mut c_void)
                ),
                mpv_set_option: load_sym!(
                    "mpv_set_option",
                    unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int
                ),
                mpv_set_option_string: load_sym!(
                    "mpv_set_option_string",
                    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int
                ),
                mpv_set_property: load_sym!(
                    "mpv_set_property",
                    unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int
                ),
                mpv_set_property_string: load_sym!(
                    "mpv_set_property_string",
                    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int
                ),
                mpv_get_property: load_sym!(
                    "mpv_get_property",
                    unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int
                ),
                mpv_get_property_string: load_sym!(
                    "mpv_get_property_string",
                    unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char
                ),
                mpv_free: load_sym!("mpv_free", unsafe extern "C" fn(*mut c_void)),
                mpv_command: load_sym!(
                    "mpv_command",
                    unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int
                ),
                mpv_wait_event: load_sym!(
                    "mpv_wait_event",
                    unsafe extern "C" fn(*mut c_void, c_double) -> *const MpvEvent
                ),
                mpv_error_string: load_sym!(
                    "mpv_error_string",
                    unsafe extern "C" fn(c_int) -> *const c_char
                ),
                mpv_request_log_messages: {
                    let ptr =
                        unsafe { GetProcAddress(module, c"mpv_request_log_messages".as_ptr()) };
                    if ptr.is_null() {
                        None
                    } else {
                        Some(unsafe {
                            std::mem::transmute::<
                                *const c_void,
                                unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int,
                            >(ptr)
                        })
                    }
                },
            })
        }

        fn err_str(&self, code: c_int) -> String {
            let ptr = unsafe { (self.mpv_error_string)(code) };
            if ptr.is_null() {
                format!("mpv 错误 {code}")
            } else {
                unsafe { CStr::from_ptr(ptr) }
                    .to_string_lossy()
                    .into_owned()
            }
        }
    }

    impl Drop for MpvLibrary {
        fn drop(&mut self) {
            if self.module != 0 {
                unsafe { FreeLibrary(self.module) };
                self.module = 0;
            }
        }
    }

    /// Native GPU-accelerated video player backed by dynamically loaded `libmpv-2.dll`.
    pub struct MpvPlayer {
        path: PathBuf,
        lib: MpvLibrary,
        handle: *mut c_void,
        child_hwnd: HWND,
        vo_used: &'static str,
        hwdec_current: String,
        hdr_passthrough: bool,
        enhance: MpvEnhanceStatus,
        pending_notice: Option<String>,
        d3d11vpp_allowed: bool,
        true_hdr_applied: bool,
        file_loaded: bool,
        meta_probed_after_load: bool,
        last_meta_probe: Instant,
        cached_tracks: Vec<MpvTrack>,
        verbose_logs_enabled: bool,
        last_error_log: Option<Box<str>>,
        applied_vf: String,
        image_lut_active: bool,
        last_runtime_probe: Instant,
        pending_start_seek: Option<Duration>,
        meta: VideoMeta,
        playing: bool,
        ended: bool,
        looping: bool,
        muted: bool,
        volume: u8,
        speed: f64,
        position: Duration,
        last_rect: (i32, i32, i32, i32),
        last_visible: bool,
        last_zoom_log2: f64,
        last_pan: (f64, f64),
    }

    struct InitOutcome {
        ctx: *mut c_void,
        vo_used: &'static str,
        hwdec_requested: &'static str,
        d3d11vpp_allowed: bool,
        interp_active: bool,
        applied_vf: String,
        image_lut_active: bool,
        notice: Option<String>,
    }

    impl MpvPlayer {
        pub fn open(
            path: PathBuf,
            dll_path: &Path,
            parent_hwnd: isize,
            opts: MpvOpenOptions,
        ) -> Result<Self> {
            if parent_hwnd == 0 {
                return Err(anyhow!("无法获取有效的 Windows 主窗口句柄"));
            }
            let lib = MpvLibrary::load(dll_path)?;
            let class_name = ensure_host_window_class();
            let title = to_wide_str("");
            let hinst = unsafe { GetModuleHandleW(null()) };
            let child_hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_NOPARENTNOTIFY,
                    class_name.as_ptr(),
                    title.as_ptr(),
                    WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN | WS_DISABLED,
                    0,
                    0,
                    1,
                    1,
                    parent_hwnd,
                    0,
                    hinst,
                    null_mut(),
                )
            };
            if child_hwnd == 0 {
                return Err(anyhow!("创建 libmpv 嵌入子窗口失败"));
            }

            // Prefer modern libplacebo `gpu-next` on D3D11, falling back to `gpu` if unsupported.
            let init = match Self::init_mpv_instance(&lib, child_hwnd, "gpu-next", &opts) {
                Ok(out) => out,
                Err(_first_err) => match Self::init_mpv_instance(&lib, child_hwnd, "gpu", &opts) {
                    Ok(out) => out,
                    Err(err) => {
                        unsafe { DestroyWindow(child_hwnd) };
                        return Err(err);
                    }
                },
            };

            let file_size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let ext_fmt = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("video")
                .to_ascii_lowercase();

            let pending_notice = init.notice.clone();
            let enhance = MpvEnhanceStatus {
                vsr_requested: opts.sr_mode == VideoSuperResMode::RtxVsr2x,
                vsr_active: false,
                true_hdr_requested: opts.rtx_hdr,
                true_hdr_active: false,
                interp_requested: opts.interp_mode,
                interp_active: init.interp_active,
                target_max_luma: None,
                notice: init.notice,
            };

            let mut player = Self {
                path: path.clone(),
                lib,
                handle: init.ctx,
                child_hwnd,
                vo_used: init.vo_used,
                hwdec_current: init.hwdec_requested.to_string(),
                hdr_passthrough: opts.hdr_passthrough,
                enhance,
                pending_notice,
                d3d11vpp_allowed: init.d3d11vpp_allowed,
                true_hdr_applied: false,
                file_loaded: false,
                meta_probed_after_load: false,
                last_meta_probe: Instant::now()
                    .checked_sub(Duration::from_secs(1))
                    .unwrap_or_else(Instant::now),
                cached_tracks: Vec::new(),
                verbose_logs_enabled: false,
                last_error_log: None,
                applied_vf: init.applied_vf,
                image_lut_active: init.image_lut_active,
                last_runtime_probe: Instant::now(),
                pending_start_seek: opts.start_pos.filter(|&d| d > Duration::from_millis(50)),
                meta: VideoMeta {
                    width: 0,
                    height: 0,
                    display_width: 0,
                    display_height: 0,
                    duration: Duration::ZERO,
                    fps: 0.0,
                    codec: "loading".to_string(),
                    has_audio: true,
                    format_name: ext_fmt,
                    file_size_bytes,
                    bit_rate: None,
                    rotation_degrees: 0,
                    hdr_transfer: HdrTransfer::Sdr,
                    pix_fmt: None,
                    color_space: None,
                    color_primaries: None,
                    color_transfer: None,
                },
                playing: !opts.start_paused,
                ended: false,
                looping: opts.looping,
                muted: opts.muted,
                volume: opts.volume.min(100),
                speed: opts.speed.clamp(0.25, 4.0),
                position: opts.start_pos.unwrap_or(Duration::ZERO),
                last_rect: (0, 0, 1, 1),
                last_visible: false,
                last_zoom_log2: 0.0,
                last_pan: (0.0, 0.0),
            };

            // Subscribe to `error` logs by default so playback failures surface the real
            // underlying FFmpeg/HTTP/demuxer reason instead of only generic `loading failed`.
            // Upgrade to `v` only when `d3d11vpp` enhancements are requested.
            if player.enhance.vsr_requested || player.enhance.true_hdr_requested {
                player.set_verbose_logs(true);
            } else if let Some(req) = player.lib.mpv_request_log_messages
                && let Ok(lvl) = CString::new("error")
            {
                unsafe {
                    let _ = req(player.handle, lvl.as_ptr());
                }
            }

            let path_utf8 = path.to_string_lossy();
            player.command(&["loadfile", &path_utf8, "replace"])?;
            Ok(player)
        }

        fn set_verbose_logs(&mut self, enable: bool) {
            if self.verbose_logs_enabled == enable {
                return;
            }
            if let Some(req) = self.lib.mpv_request_log_messages {
                let target = if enable { "v" } else { "error" };
                if let Ok(lvl) = CString::new(target) {
                    unsafe {
                        let _ = req(self.handle, lvl.as_ptr());
                    }
                    self.verbose_logs_enabled = enable;
                }
            }
        }

        fn init_mpv_instance(
            lib: &MpvLibrary,
            child_hwnd: HWND,
            vo: &'static str,
            opts: &MpvOpenOptions,
        ) -> Result<InitOutcome> {
            let ctx = unsafe { (lib.mpv_create)() };
            if ctx.is_null() {
                return Err(anyhow!("mpv_create 返回空句柄"));
            }

            let set_opt = |name: &str, val: &str| -> Result<()> {
                let cn = CString::new(name)?;
                let cv = CString::new(val)?;
                let rc = unsafe { (lib.mpv_set_option_string)(ctx, cn.as_ptr(), cv.as_ptr()) };
                if rc < 0 {
                    return Err(anyhow!("mpv 设置 {name}={val} 失败: {}", lib.err_str(rc)));
                }
                Ok(())
            };

            let fail_destroy = |err: anyhow::Error| -> Result<InitOutcome> {
                unsafe { (lib.mpv_terminate_destroy)(ctx) };
                Err(err)
            };

            let mut wid: i64 = child_hwnd as i64;
            let wid_rc = unsafe {
                (lib.mpv_set_option)(
                    ctx,
                    c"wid".as_ptr(),
                    MPV_FORMAT_INT64,
                    (&mut wid as *mut i64).cast::<c_void>(),
                )
            };
            if wid_rc < 0 {
                return fail_destroy(anyhow!("mpv 绑定 wid 失败: {}", lib.err_str(wid_rc)));
            }

            if let Err(err) = set_opt("vo", vo).and_then(|_| set_opt("gpu-api", "d3d11")) {
                return fail_destroy(err);
            }

            let want_d3d11_vpp = opts.sr_mode == VideoSuperResMode::RtxVsr2x || opts.rtx_hdr;
            let mut notice: Option<String> = None;
            let mut push_notice = |msg: String| match &mut notice {
                Some(existing) => {
                    existing.push('；');
                    existing.push_str(&msg);
                }
                None => notice = Some(msg),
            };
            let mut d3d11vpp_allowed = true;
            let mut interp_active = false;
            let mut applied_vf = String::new();

            let hwdec_requested: &'static str = if want_d3d11_vpp {
                if opts.hwdec { "d3d11va" } else { "no" }
            } else if opts.hwdec {
                "auto-safe"
            } else {
                "no"
            };

            if let Err(err) = set_opt("hwdec", hwdec_requested) {
                return fail_destroy(err);
            }

            // Defer `nvidia-true-hdr` until `refresh_metadata()` confirms an HDR monitor
            // (`video-target-params/max-luma > 203`) and SDR input so SDR screens avoid an
            // unnecessary PQ1000 <-> SDR round-trip.
            if want_d3d11_vpp && let Some(vf) = build_d3d11vpp_filter(opts.sr_mode, false) {
                if set_opt("vf", &vf).is_ok() {
                    applied_vf = vf;
                } else {
                    d3d11vpp_allowed = false;
                    push_notice(
                        crate::i18n::tr(
                            "当前 libmpv 不支持 d3d11vpp 滤镜，已回退普通播放",
                            "Current libmpv does not support the d3d11vpp filter; fell back to standard playback",
                        )
                        .to_string(),
                    );
                }
            }

            match opts.interp_mode {
                VideoInterpMode::Off => {}
                VideoInterpMode::DisplayResample => {
                    if set_opt("video-sync", "display-resample").is_ok()
                        && set_opt("interpolation", "yes").is_ok()
                        && set_opt("tscale", "oversample").is_ok()
                    {
                        interp_active = true;
                    } else {
                        push_notice(
                            crate::i18n::tr(
                                "当前 libmpv 不支持平滑插值选项",
                                "Current libmpv does not support smooth interpolation options",
                            )
                            .to_string(),
                        );
                    }
                }
                VideoInterpMode::PlaceboMotion => {
                    let _ = set_opt("video-sync", "display-resample");
                    let _ = set_opt("tscale", "oversample");
                    if vo == "gpu-next" && set_opt("interpolation", "motion").is_ok() {
                        let _ = set_opt("motion-algo", "gather");
                        interp_active = true;
                    } else if set_opt("interpolation", "yes").is_ok() {
                        interp_active = true;
                        push_notice(
                            if vo != "gpu-next" {
                                crate::i18n::tr(
                                    "当前处于 vo=gpu 回退模式，运动插值已降级为平滑混合",
                                    "Running in vo=gpu fallback mode; motion interpolation downgraded to smooth blend",
                                )
                            } else {
                                crate::i18n::tr(
                                    "当前 libmpv 不支持 interpolation=motion，已回退平滑混合",
                                    "Current libmpv does not support interpolation=motion; fell back to smooth blend",
                                )
                            }
                            .to_string(),
                        );
                    } else {
                        push_notice(
                            crate::i18n::tr(
                                "当前 libmpv 不支持运动插值选项",
                                "Current libmpv does not support motion interpolation options",
                            )
                            .to_string(),
                        );
                    }
                }
            }

            // Only enable HDR output hint initially when user enabled native HDR passthrough;
            // `sync_true_hdr_state()` turns it on dynamically when `nvidia-true-hdr` activates.
            let _ = set_opt(
                "target-colorspace-hint",
                if opts.hdr_passthrough { "yes" } else { "no" },
            );
            let _ = set_opt(
                "target-colorspace-hint-mode",
                opts.hdr_hint_mode.mpv_value(),
            );
            let _ = set_opt("tone-mapping", "auto");
            let _ = set_opt("keep-open", "yes");
            let _ = set_opt("idle", "yes");
            let _ = set_opt("osc", "no");
            let _ = set_opt("osd-level", "0");
            let _ = set_opt("input-default-bindings", "no");
            let _ = set_opt("input-vo-keyboard", "no");
            let _ = set_opt("cursor-autohide", "no");
            let _ = set_opt("terminal", "no");
            // Keep terminal/formatter level at warn; `mpv_request_log_messages("v")` delivers
            // filter logs independently without inflating stdout/formatter overhead.
            let _ = set_opt("msg-level", "all=warn");
            let _ = set_opt("loop-file", if opts.looping { "inf" } else { "no" });
            let _ = set_opt("mute", if opts.muted { "yes" } else { "no" });
            let _ = set_opt("volume", &opts.volume.min(100).to_string());
            let _ = set_opt("speed", &format!("{:.3}", opts.speed.clamp(0.25, 4.0)));
            if opts.start_paused {
                let _ = set_opt("pause", "yes");
            }
            if opts.is_stream {
                let _ = set_opt("cache", "yes");
                let _ = set_opt("demuxer-max-bytes", "64MiB");
                let _ = set_opt("demuxer-max-back-bytes", "16MiB");
                let _ = set_opt("network-timeout", "20");
                if opts.is_loopback_stream {
                    // Local media proxies (e.g. LumeVault) often serve HLS sub-playlists and
                    // segments on extensionless routes; bypass ytdl_hook and relax FFmpeg's
                    // HLS extension whitelist for loopback streams only.
                    let _ = set_opt("ytdl", "no");
                    let _ = set_opt(
                        "demuxer-lavf-o",
                        "allowed_extensions=ALL,allowed_segment_extensions=ALL,extension_picky=0",
                    );
                } else if let Some(ytdlp) = opts.ytdlp_path.as_deref() {
                    let _ = set_opt("ytdl", "yes");
                    // Length-prefixed `%len%val` prevents commas in Windows usernames/paths from
                    // splitting mpv's comma-delimited `script-opts` option list.
                    let ytdlp_str = ytdlp.to_string_lossy();
                    let _ = set_opt(
                        "script-opts",
                        &format!("ytdl_hook-ytdl_path=%{}%{ytdlp_str}", ytdlp_str.len()),
                    );
                    let _ = set_opt(
                        "ytdl-format",
                        "bestvideo[height<=2160]+bestaudio/best[height<=2160]/best",
                    );
                } else {
                    let _ = set_opt("ytdl", "no");
                }
            } else {
                let _ = set_opt("ytdl", "no");
            }
            let mut image_lut_active = false;
            if let Some(lut_path) = opts.image_lut.as_deref().filter(|s| !s.is_empty()) {
                if set_opt("image-lut", lut_path).is_ok() || set_opt("lut", lut_path).is_ok() {
                    image_lut_active = true;
                } else {
                    push_notice(
                        crate::i18n::tr(
                            "当前 libmpv 不支持 image-lut，已跳过视频 LUT 预览",
                            "Current libmpv does not support image-lut; video LUT preview skipped",
                        )
                        .to_string(),
                    );
                }
            }

            let init_rc = unsafe { (lib.mpv_initialize)(ctx) };
            if init_rc < 0 {
                return fail_destroy(anyhow!(
                    "mpv_initialize ({vo}) 失败: {}",
                    lib.err_str(init_rc)
                ));
            }
            Ok(InitOutcome {
                ctx,
                vo_used: vo,
                hwdec_requested,
                d3d11vpp_allowed,
                interp_active,
                applied_vf,
                image_lut_active,
                notice,
            })
        }

        fn command(&self, args: &[&str]) -> Result<()> {
            let cstrings: Vec<CString> = args
                .iter()
                .map(|s| CString::new(*s))
                .collect::<std::result::Result<_, _>>()?;
            let mut ptrs: Vec<*const c_char> = cstrings.iter().map(|s| s.as_ptr()).collect();
            ptrs.push(null());
            let rc = unsafe { (self.lib.mpv_command)(self.handle, ptrs.as_ptr()) };
            if rc < 0 {
                return Err(anyhow!(
                    "mpv 命令 {} 失败: {}",
                    args.first().copied().unwrap_or(""),
                    self.lib.err_str(rc)
                ));
            }
            Ok(())
        }

        fn set_prop_str_checked(&self, name: &str, val: &str) -> bool {
            let (Ok(cn), Ok(cv)) = (CString::new(name), CString::new(val)) else {
                return false;
            };
            unsafe {
                (self.lib.mpv_set_property_string)(self.handle, cn.as_ptr(), cv.as_ptr()) >= 0
            }
        }

        fn set_prop_str(&self, name: &str, val: &str) {
            let _ = self.set_prop_str_checked(name, val);
        }

        fn set_prop_flag(&self, name: &str, val: bool) {
            if let Ok(cn) = CString::new(name) {
                let mut flag: c_int = if val { 1 } else { 0 };
                unsafe {
                    (self.lib.mpv_set_property)(
                        self.handle,
                        cn.as_ptr(),
                        MPV_FORMAT_FLAG,
                        (&mut flag as *mut c_int).cast::<c_void>(),
                    );
                }
            }
        }

        fn set_prop_f64(&self, name: &str, mut val: f64) {
            if let Ok(cn) = CString::new(name) {
                unsafe {
                    (self.lib.mpv_set_property)(
                        self.handle,
                        cn.as_ptr(),
                        MPV_FORMAT_DOUBLE,
                        (&mut val as *mut f64).cast::<c_void>(),
                    );
                }
            }
        }

        fn get_prop_f64(&self, name: &str) -> Option<f64> {
            let cn = CString::new(name).ok()?;
            let mut out: f64 = 0.0;
            let rc = unsafe {
                (self.lib.mpv_get_property)(
                    self.handle,
                    cn.as_ptr(),
                    MPV_FORMAT_DOUBLE,
                    (&mut out as *mut f64).cast::<c_void>(),
                )
            };
            if rc >= 0 && out.is_finite() {
                Some(out)
            } else {
                None
            }
        }

        fn get_prop_i64(&self, name: &str) -> Option<i64> {
            let cn = CString::new(name).ok()?;
            let mut out: i64 = 0;
            let rc = unsafe {
                (self.lib.mpv_get_property)(
                    self.handle,
                    cn.as_ptr(),
                    MPV_FORMAT_INT64,
                    (&mut out as *mut i64).cast::<c_void>(),
                )
            };
            if rc >= 0 { Some(out) } else { None }
        }

        fn get_prop_flag(&self, name: &str) -> Option<bool> {
            let cn = CString::new(name).ok()?;
            let mut out: c_int = 0;
            let rc = unsafe {
                (self.lib.mpv_get_property)(
                    self.handle,
                    cn.as_ptr(),
                    MPV_FORMAT_FLAG,
                    (&mut out as *mut c_int).cast::<c_void>(),
                )
            };
            if rc >= 0 { Some(out != 0) } else { None }
        }

        fn get_prop_str(&self, name: &str) -> Option<String> {
            let cn = CString::new(name).ok()?;
            let ptr = unsafe { (self.lib.mpv_get_property_string)(self.handle, cn.as_ptr()) };
            if ptr.is_null() {
                return None;
            }
            let s = unsafe { CStr::from_ptr(ptr) }
                .to_string_lossy()
                .into_owned();
            unsafe { (self.lib.mpv_free)(ptr.cast::<c_void>()) };
            if s.is_empty() { None } else { Some(s) }
        }

        fn refresh_metadata(&mut self) {
            if let Some(w) = self.get_prop_i64("width").filter(|&v| v > 0) {
                self.meta.width = w as u32;
            }
            if let Some(h) = self.get_prop_i64("height").filter(|&v| v > 0) {
                self.meta.height = h as u32;
            }
            let dw = self
                .get_prop_i64("dwidth")
                .filter(|&v| v > 0)
                .map(|v| v as u32)
                .unwrap_or(self.meta.width);
            let dh = self
                .get_prop_i64("dheight")
                .filter(|&v| v > 0)
                .map(|v| v as u32)
                .unwrap_or(self.meta.height);
            if dw > 0 && dh > 0 {
                self.meta.display_width = dw;
                self.meta.display_height = dh;
            }
            if let Some(dur) = self
                .get_prop_f64("duration")
                .and_then(|d| Duration::try_from_secs_f64(d).ok())
            {
                self.meta.duration = dur;
            }
            if let Some(fps) = self
                .get_prop_f64("container-fps")
                .or_else(|| self.get_prop_f64("estimated-vf-fps"))
                .filter(|&f| f > 0.0 && f <= 1000.0)
            {
                self.meta.fps = fps;
            }
            if let Some(codec) = self.get_prop_str("video-codec") {
                self.meta.codec = codec;
            }
            if let Some(fmt) = self.get_prop_str("file-format") {
                self.meta.format_name = fmt;
            }
            if let Some(br) = self.get_prop_f64("video-bitrate").filter(|&b| b > 0.0) {
                self.meta.bit_rate = Some(br as u64);
            }
            if let Some(rot) = self.get_prop_i64("video-params/rotate") {
                self.meta.rotation_degrees = (rot as i32).rem_euclid(360);
            }
            let has_audio = self.get_prop_str("audio-codec-name").is_some()
                || self.get_prop_i64("aid").is_some_and(|a| a > 0);
            self.meta.has_audio = has_audio;

            self.meta.pix_fmt = self.get_prop_str("video-params/pixelformat");
            self.meta.color_primaries = self.get_prop_str("video-params/primaries");
            self.meta.color_space = self.get_prop_str("video-params/colormatrix");
            let gamma = self.get_prop_str("video-params/gamma");
            self.meta.color_transfer = gamma.clone();
            self.meta.hdr_transfer = match gamma.as_deref() {
                Some("pq") | Some("smpte2084") => HdrTransfer::Pq,
                Some("hlg") | Some("arib-std-b67") => HdrTransfer::Hlg,
                _ => HdrTransfer::Sdr,
            };

            if let Some(hw) = self.get_prop_str("hwdec-current") {
                self.hwdec_current = hw;
            }

            if self.file_loaded {
                self.meta_probed_after_load = true;
            }
            self.last_meta_probe = Instant::now();
            self.refresh_cached_tracks();
            self.sync_true_hdr_state();
        }

        fn refresh_cached_tracks(&mut self) {
            let count = self
                .get_prop_i64("track-list/count")
                .unwrap_or(0)
                .clamp(0, 64);
            let mut out = Vec::with_capacity(count as usize);
            for i in 0..count {
                let Some(kind_str) = self.get_prop_str(&format!("track-list/{i}/type")) else {
                    continue;
                };
                let kind = match kind_str.as_str() {
                    "audio" => MpvTrackKind::Audio,
                    "sub" => MpvTrackKind::Sub,
                    _ => continue,
                };
                let Some(id) = self.get_prop_i64(&format!("track-list/{i}/id")) else {
                    continue;
                };
                let title = self
                    .get_prop_str(&format!("track-list/{i}/title"))
                    .unwrap_or_default();
                let lang = self
                    .get_prop_str(&format!("track-list/{i}/lang"))
                    .unwrap_or_default();
                let selected = self
                    .get_prop_flag(&format!("track-list/{i}/selected"))
                    .unwrap_or(false);
                let external = self
                    .get_prop_flag(&format!("track-list/{i}/external"))
                    .unwrap_or(false);
                out.push(MpvTrack {
                    id,
                    kind,
                    title,
                    lang,
                    selected,
                    external,
                });
            }
            self.cached_tracks = out;
        }

        fn sync_colorspace_hint(&self) {
            let want_hint = self.hdr_passthrough || self.true_hdr_applied;
            let _ = self.set_prop_str_checked(
                "target-colorspace-hint",
                if want_hint { "yes" } else { "no" },
            );
        }

        fn sync_true_hdr_state(&mut self) -> bool {
            let target_luma = self.get_prop_f64("video-target-params/max-luma");
            let prev_luma = self.enhance.target_max_luma;
            self.enhance.target_max_luma = target_luma;
            let mut changed = prev_luma != target_luma;

            if self.enhance.true_hdr_requested
                && self.d3d11vpp_allowed
                && self.meta.width > 0
                && self.meta.color_transfer.is_some()
            {
                let display_is_hdr = target_luma.is_some_and(|l| l > 203.0);
                let input_is_sdr = !self.meta.is_hdr();
                let want_true_hdr = display_is_hdr && input_is_sdr;
                if want_true_hdr != self.true_hdr_applied {
                    let sr = if self.enhance.vsr_requested {
                        VideoSuperResMode::RtxVsr2x
                    } else {
                        VideoSuperResMode::Off
                    };
                    let vf = build_d3d11vpp_filter(sr, want_true_hdr).unwrap_or_default();
                    if vf != self.applied_vf && self.set_prop_str_checked("vf", &vf) {
                        self.applied_vf = vf;
                        self.true_hdr_applied = want_true_hdr;
                        self.sync_colorspace_hint();
                        self.enhance.vsr_active = false;
                        self.enhance.true_hdr_active = false;
                        changed = true;
                    }
                }
                let is_hdr_standby_notice = self.enhance.notice.as_deref().is_some_and(|n| {
                    n.contains("未开启 Windows HDR")
                        || n.contains("已是原生 HDR")
                        || n.contains("Windows HDR is off")
                        || n.contains("already native HDR")
                });
                let desired_notice = if !display_is_hdr && target_luma.is_some() {
                    Some(crate::i18n::tr(
                        "显示器未开启 Windows HDR，RTX Video HDR 已待命",
                        "Windows HDR is off on this display; RTX Video HDR on standby",
                    ))
                } else if !input_is_sdr {
                    Some(crate::i18n::tr(
                        "当前视频已是原生 HDR，已跳过 RTX Video HDR",
                        "Video is already native HDR; RTX Video HDR skipped",
                    ))
                } else {
                    None
                };
                if (self.enhance.notice.is_none() || is_hdr_standby_notice)
                    && self.enhance.notice.as_deref() != desired_notice
                {
                    self.enhance.notice = desired_notice.map(str::to_string);
                    changed = true;
                }
            }
            changed
        }

        fn handle_log_message(&mut self, msg: &MpvEventLogMessage) -> bool {
            if msg.text.is_null() || msg.prefix.is_null() {
                return false;
            }
            let prefix_bytes = unsafe { CStr::from_ptr(msg.prefix) }.to_bytes();
            if msg.log_level > 0 && msg.log_level <= MPV_LOG_LEVEL_ERROR {
                let text = unsafe { CStr::from_ptr(msg.text) }.to_string_lossy();
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    let prefix = String::from_utf8_lossy(prefix_bytes);
                    let summary = format!("[{prefix}] {trimmed}");
                    let clipped = if summary.chars().count() > 240 {
                        let s: String = summary.chars().take(240).collect();
                        format!("{s}…")
                    } else {
                        summary
                    };
                    self.last_error_log = Some(clipped.into_boxed_str());
                }
            }
            // Fast raw-byte prefix filter avoids UTF-8 decoding and heap allocation for the
            // vast majority of unrelated verbose libmpv log lines.
            let is_d3d11vpp = prefix_bytes == b"d3d11vpp";
            let is_vf = prefix_bytes == b"vf";
            if !is_d3d11vpp && !is_vf {
                return false;
            }

            let text = unsafe { CStr::from_ptr(msg.text) }.to_string_lossy();

            if is_d3d11vpp {
                if text.contains("NVIDIA RTX Super Resolution enabled") {
                    if self.enhance.vsr_requested && !self.enhance.vsr_active {
                        self.enhance.vsr_active = true;
                        return true;
                    }
                    return false;
                }
                if text.contains("NVIDIA RTX Video HDR enabled") {
                    if self.enhance.true_hdr_requested && !self.enhance.true_hdr_active {
                        self.enhance.true_hdr_active = true;
                        return true;
                    }
                    return false;
                }
                if self.d3d11vpp_allowed
                    && (self.enhance.vsr_requested || self.enhance.true_hdr_requested)
                    && msg.log_level > 0
                    && msg.log_level <= MPV_LOG_LEVEL_WARN
                {
                    let lower = text.to_ascii_lowercase();
                    if lower.contains("failed")
                        || lower.contains("error")
                        || lower.contains("not supported")
                        || lower.contains("unavailable")
                    {
                        self.disable_d3d11vpp_with_notice();
                        return true;
                    }
                }
                return false;
            }

            if self.d3d11vpp_allowed
                && (self.enhance.vsr_requested || self.enhance.true_hdr_requested)
                && text.contains("Disabling filter d3d11vpp")
            {
                self.disable_d3d11vpp_with_notice();
                return true;
            }
            false
        }

        fn disable_d3d11vpp_with_notice(&mut self) {
            self.d3d11vpp_allowed = false;
            self.enhance.vsr_active = false;
            self.enhance.true_hdr_active = false;
            self.true_hdr_applied = false;
            self.sync_colorspace_hint();
            if !self.applied_vf.is_empty() && self.set_prop_str_checked("vf", "") {
                self.applied_vf.clear();
            }
            let note = crate::i18n::tr(
                "RTX d3d11vpp 未激活（需 RTX 20+ 且在 NVIDIA App 开启），已回退普通播放",
                "RTX d3d11vpp inactive (requires RTX 20+ enabled in NVIDIA App); fell back to standard playback",
            )
            .to_string();
            self.enhance.notice = Some(note.clone());
            self.pending_notice = Some(note);
        }

        pub fn poll(&mut self) -> MpvPollUpdate {
            let mut upd = MpvPollUpdate::default();
            let mut need_meta = false;

            loop {
                let ev_ptr = unsafe { (self.lib.mpv_wait_event)(self.handle, 0.0) };
                if ev_ptr.is_null() {
                    break;
                }
                let ev = unsafe { &*ev_ptr };
                match ev.event_id {
                    MPV_EVENT_NONE => break,
                    MPV_EVENT_SHUTDOWN => {
                        self.playing = false;
                        self.ended = true;
                        self.pending_start_seek = None;
                        upd.changed = true;
                        break;
                    }
                    MPV_EVENT_LOG_MESSAGE => {
                        if !ev.data.is_null() {
                            let msg = unsafe { &*(ev.data as *const MpvEventLogMessage) };
                            if self.handle_log_message(msg) {
                                upd.changed = true;
                            }
                        }
                    }
                    MPV_EVENT_FILE_LOADED | MPV_EVENT_VIDEO_RECONFIG => {
                        need_meta = true;
                        upd.changed = true;
                        if ev.event_id == MPV_EVENT_FILE_LOADED {
                            self.file_loaded = true;
                            self.last_error_log = None;
                            if let Some(pos) = self.pending_start_seek.take() {
                                self.refresh_metadata();
                                need_meta = false;
                                self.seek(pos);
                            }
                        }
                    }
                    MPV_EVENT_END_FILE if !ev.data.is_null() => {
                        let end = unsafe { &*(ev.data as *const MpvEventEndFile) };
                        if end.reason == MPV_END_FILE_REASON_ERROR {
                            let base = if crate::i18n::is_en() {
                                format!("libmpv playback failed: {}", self.lib.err_str(end.error))
                            } else {
                                format!("libmpv 播放失败: {}", self.lib.err_str(end.error))
                            };
                            let msg = match self.last_error_log.take() {
                                Some(detail) => format!("{base}\n{detail}"),
                                None => base,
                            };
                            self.playing = false;
                            self.ended = true;
                            self.pending_start_seek = None;
                            upd.error = Some(msg);
                            upd.changed = true;
                        } else if end.reason == MPV_END_FILE_REASON_EOF && !self.looping {
                            self.playing = false;
                            self.ended = true;
                            self.pending_start_seek = None;
                            upd.eof = true;
                            upd.changed = true;
                        }
                    }
                    _ => {}
                }
            }

            if need_meta
                || (!self.meta_probed_after_load
                    && self.meta.display_width == 0
                    && self.last_meta_probe.elapsed() >= Duration::from_millis(500))
            {
                self.refresh_metadata();
                if self.meta.display_width > 0 {
                    upd.changed = true;
                }
            } else if self.enhance.true_hdr_requested
                && self.last_runtime_probe.elapsed() >= Duration::from_secs(1)
            {
                self.last_runtime_probe = Instant::now();
                if self.sync_true_hdr_state() {
                    upd.changed = true;
                }
            }

            if let Some(new_pos) = self
                .get_prop_f64("time-pos")
                .and_then(|p| Duration::try_from_secs_f64(p).ok())
                && new_pos.abs_diff(self.position) >= Duration::from_millis(100)
            {
                self.position = new_pos;
                upd.changed = true;
            }
            if let Some(eof_reached) = self.get_prop_flag("eof-reached") {
                if eof_reached && !self.looping && !self.ended {
                    self.ended = true;
                    self.playing = false;
                    upd.eof = true;
                    upd.changed = true;
                } else if !eof_reached && self.ended {
                    self.ended = false;
                    upd.changed = true;
                }
            }
            if let Some(paused) = self.get_prop_flag("pause") {
                let should_playing = !paused && !self.ended;
                if should_playing != self.playing {
                    self.playing = should_playing;
                    upd.changed = true;
                }
            }
            upd
        }

        pub fn play(&mut self) {
            if self.ended {
                self.seek(Duration::ZERO);
            }
            self.set_prop_flag("pause", false);
            self.playing = true;
            self.ended = false;
        }

        pub fn pause(&mut self) {
            self.set_prop_flag("pause", true);
            self.playing = false;
        }

        pub fn toggle_play(&mut self) -> bool {
            if self.playing && !self.ended {
                self.pause();
            } else {
                self.play();
            }
            self.playing
        }

        pub fn is_playing(&self) -> bool {
            self.playing
        }

        pub fn is_ended(&self) -> bool {
            self.ended
        }

        pub fn seek(&mut self, pos: Duration) {
            self.pending_start_seek = None;
            let clamped = if !self.meta.duration.is_zero() {
                pos.min(self.meta.duration)
            } else {
                pos
            };
            let secs = format!("{:.4}", clamped.as_secs_f64());
            let _ = self.command(&["seek", &secs, "absolute+exact"]);
            self.position = clamped;
            self.ended = false;
        }

        pub fn step_frame(&mut self, delta: i32) {
            self.pause();
            if delta > 0 {
                for _ in 0..delta.min(8) {
                    let _ = self.command(&["frame-step"]);
                }
            } else if delta < 0 {
                for _ in 0..(-delta).min(8) {
                    let _ = self.command(&["frame-back-step"]);
                }
            }
            if let Some(p) = self
                .get_prop_f64("time-pos")
                .and_then(|v| Duration::try_from_secs_f64(v).ok())
            {
                self.position = p;
            }
        }

        pub fn set_speed(&mut self, speed: f64) {
            if !speed.is_finite() {
                return;
            }
            let clamped = speed.clamp(0.25, 4.0);
            self.speed = clamped;
            self.set_prop_f64("speed", clamped);
        }

        pub fn set_looping(&mut self, looping: bool) {
            self.looping = looping;
            self.set_prop_str("loop-file", if looping { "inf" } else { "no" });
        }

        pub fn set_muted(&mut self, muted: bool) {
            self.muted = muted;
            self.set_prop_flag("mute", muted);
        }

        pub fn is_muted(&self) -> bool {
            self.muted
        }

        pub fn set_volume(&mut self, vol: u8) {
            let clamped = vol.min(100);
            self.volume = clamped;
            self.set_prop_f64("volume", clamped as f64);
        }

        pub fn list_tracks(&self) -> Vec<MpvTrack> {
            self.cached_tracks.clone()
        }

        pub fn set_audio_track(&mut self, aid: i64) -> bool {
            let ok = self.set_prop_str_checked("aid", &aid.to_string());
            if ok {
                self.refresh_cached_tracks();
            }
            ok
        }

        pub fn set_sub_track(&mut self, sid: Option<i64>) -> bool {
            let ok = match sid {
                Some(id) => self.set_prop_str_checked("sid", &id.to_string()),
                None => self.set_prop_str_checked("sid", "no"),
            };
            if ok {
                self.refresh_cached_tracks();
            }
            ok
        }

        pub fn add_external_subtitle(&mut self, path: &Path) -> Result<()> {
            let s = path.to_string_lossy();
            let res = self.command(&["sub-add", &s, "select"]);
            if res.is_ok() {
                self.refresh_cached_tracks();
            }
            res
        }

        pub fn screenshot_lossless(&mut self, out_path: &Path) -> Result<()> {
            // `video` mode captures the decoded video frame at native resolution without OSD.
            let _ = self.set_prop_str_checked("screenshot-format", "png");
            let s = out_path.to_string_lossy();
            self.command(&["screenshot-to-file", &s, "video"])
        }

        pub fn ab_loop_state(&self) -> (Option<f64>, Option<f64>) {
            let a = self.get_prop_f64("ab-loop-a").filter(|&v| v >= 0.0);
            let b = self.get_prop_f64("ab-loop-b").filter(|&v| v >= 0.0);
            (a, b)
        }

        pub fn ab_loop_step(&mut self) -> String {
            let (a, b) = self.ab_loop_state();
            let now = self
                .get_prop_f64("time-pos")
                .filter(|&v| v >= 0.0)
                .unwrap_or(self.position.as_secs_f64());
            match (a, b) {
                (None, _) => {
                    self.set_prop_f64("ab-loop-a", now);
                    self.set_prop_str("ab-loop-b", "no");
                    if crate::i18n::is_en() {
                        format!("A-B loop start set to {}", fmt_mm_ss(now))
                    } else {
                        format!("A-B 循环起点已设为 {}", fmt_mm_ss(now))
                    }
                }
                (Some(start), None) => {
                    let (lo, hi) = if now >= start + 0.1 {
                        (start, now)
                    } else if start >= now + 0.1 {
                        (now, start)
                    } else {
                        self.ab_loop_clear();
                        return crate::i18n::tr(
                            "A-B 区间过短，已清除循环",
                            "A-B interval too short; loop cleared",
                        )
                        .to_string();
                    };
                    self.set_prop_f64("ab-loop-a", lo);
                    self.set_prop_f64("ab-loop-b", hi);
                    if crate::i18n::is_en() {
                        format!("A-B loop active: {} – {}", fmt_mm_ss(lo), fmt_mm_ss(hi))
                    } else {
                        format!("A-B 循环已开启：{} – {}", fmt_mm_ss(lo), fmt_mm_ss(hi))
                    }
                }
                (Some(_), Some(_)) => {
                    self.ab_loop_clear();
                    crate::i18n::tr("已清除 A-B 循环", "A-B loop cleared").to_string()
                }
            }
        }

        pub fn ab_loop_clear(&mut self) {
            self.set_prop_str("ab-loop-a", "no");
            self.set_prop_str("ab-loop-b", "no");
        }

        /// Hot-updates `target-colorspace-hint-mode` (`target` vs `source`) without reloading.
        pub fn set_hdr_hint_mode(&mut self, mode: VideoHdrHintMode) -> bool {
            self.set_prop_str_checked("target-colorspace-hint-mode", mode.mpv_value())
        }

        /// Hot-updates D3D11 super-resolution, TrueHDR, and interpolation without reloading
        /// the DLL or flickering playback.
        pub fn set_d3d11_enhance(
            &mut self,
            sr_mode: VideoSuperResMode,
            rtx_hdr: bool,
            interp_mode: VideoInterpMode,
        ) -> bool {
            let prev_want_vpp = self.enhance.vsr_requested || self.enhance.true_hdr_requested;
            let want_vpp = sr_mode == VideoSuperResMode::RtxVsr2x || rtx_hdr;
            // If hot-enabling `d3d11vpp` while `auto-safe` picked a non-d3d11va hwdec backend
            // (e.g. `nvdec`/`dxva2`/`d3d11va-copy`), signal caller to reload with `hwdec=d3d11va`.
            if want_vpp
                && !prev_want_vpp
                && !matches!(self.hwdec_current.as_str(), "" | "no" | "d3d11va")
            {
                return false;
            }
            self.set_verbose_logs(want_vpp);

            let prev_sr_req = self.enhance.vsr_requested;
            let prev_hdr_req = self.enhance.true_hdr_requested;
            self.enhance.vsr_requested = sr_mode == VideoSuperResMode::RtxVsr2x;
            self.enhance.true_hdr_requested = rtx_hdr;
            let vpp_changed = prev_sr_req != self.enhance.vsr_requested
                || prev_hdr_req != self.enhance.true_hdr_requested;
            if vpp_changed {
                // Only re-arm `d3d11vpp` when the user actually changed VSR/HDR settings so
                // toggling interpolation after a previous fallback won't spam failure toasts.
                self.d3d11vpp_allowed = true;
                self.enhance.notice = None;
            }
            if !self.enhance.vsr_requested {
                self.enhance.vsr_active = false;
            }
            if !self.enhance.true_hdr_requested {
                self.enhance.true_hdr_active = false;
            }

            let display_is_hdr = self.enhance.target_max_luma.is_some_and(|l| l > 203.0);
            let input_is_sdr =
                self.meta.width > 0 && self.meta.color_transfer.is_some() && !self.meta.is_hdr();
            let enable_true_hdr =
                self.d3d11vpp_allowed && rtx_hdr && display_is_hdr && input_is_sdr;
            let vf = if self.d3d11vpp_allowed {
                build_d3d11vpp_filter(sr_mode, enable_true_hdr).unwrap_or_default()
            } else {
                String::new()
            };
            // Avoid tearing down and recreating the GPU filter chain when only interpolation changed.
            if vf != self.applied_vf {
                if self.set_prop_str_checked("vf", &vf) {
                    self.applied_vf = vf;
                    self.true_hdr_applied = enable_true_hdr;
                    self.enhance.vsr_active = false;
                    self.enhance.true_hdr_active = false;
                } else if want_vpp {
                    self.d3d11vpp_allowed = false;
                    self.true_hdr_applied = false;
                    let note = crate::i18n::tr(
                        "当前 libmpv 不支持 d3d11vpp 滤镜，已回退普通播放",
                        "Current libmpv does not support the d3d11vpp filter; fell back to standard playback",
                    )
                    .to_string();
                    self.enhance.notice = Some(note.clone());
                    self.pending_notice = Some(note);
                }
            }
            self.sync_colorspace_hint();

            self.enhance.interp_requested = interp_mode;
            match interp_mode {
                VideoInterpMode::Off => {
                    let _ = self.set_prop_str_checked("interpolation", "no");
                    let _ = self.set_prop_str_checked("video-sync", "audio");
                    self.enhance.interp_active = false;
                }
                VideoInterpMode::DisplayResample => {
                    let ok = self.set_prop_str_checked("video-sync", "display-resample")
                        && self.set_prop_str_checked("interpolation", "yes")
                        && self.set_prop_str_checked("tscale", "oversample");
                    self.enhance.interp_active = ok;
                    if !ok {
                        let note = crate::i18n::tr(
                            "当前 libmpv 不支持平滑插值选项",
                            "Current libmpv does not support smooth interpolation options",
                        )
                        .to_string();
                        self.enhance.notice = Some(note.clone());
                        self.pending_notice = Some(note);
                    }
                }
                VideoInterpMode::PlaceboMotion => {
                    let _ = self.set_prop_str_checked("video-sync", "display-resample");
                    let _ = self.set_prop_str_checked("tscale", "oversample");
                    if self.vo_used == "gpu-next"
                        && self.set_prop_str_checked("interpolation", "motion")
                    {
                        let _ = self.set_prop_str_checked("motion-algo", "gather");
                        self.enhance.interp_active = true;
                    } else if self.set_prop_str_checked("interpolation", "yes") {
                        self.enhance.interp_active = true;
                        let note = if self.vo_used != "gpu-next" {
                            crate::i18n::tr(
                                "当前处于 vo=gpu 回退模式，运动插值已降级为平滑混合",
                                "Running in vo=gpu fallback mode; motion interpolation downgraded to smooth blend",
                            )
                        } else {
                            crate::i18n::tr(
                                "当前 libmpv 不支持 interpolation=motion，已回退平滑混合",
                                "Current libmpv does not support interpolation=motion; fell back to smooth blend",
                            )
                        }
                        .to_string();
                        self.enhance.notice = Some(note.clone());
                        self.pending_notice = Some(note);
                    } else {
                        self.enhance.interp_active = false;
                        let note = crate::i18n::tr(
                            "当前 libmpv 不支持运动插值选项",
                            "Current libmpv does not support motion interpolation options",
                        )
                        .to_string();
                        self.enhance.notice = Some(note.clone());
                        self.pending_notice = Some(note);
                    }
                }
            }
            self.refresh_metadata();
            true
        }

        pub fn set_image_lut(&mut self, path: Option<&Path>) -> bool {
            match path {
                Some(p) => {
                    let s = p.to_string_lossy();
                    let ok = self.set_prop_str_checked("image-lut", &s)
                        || self.set_prop_str_checked("lut", &s);
                    self.image_lut_active = ok;
                    ok
                }
                None => {
                    let _ = self.set_prop_str_checked("image-lut", "");
                    let _ = self.set_prop_str_checked("lut", "");
                    self.image_lut_active = false;
                    true
                }
            }
        }

        pub fn image_lut_active(&self) -> bool {
            self.image_lut_active
        }

        pub fn enhance_status(&self) -> &MpvEnhanceStatus {
            &self.enhance
        }

        pub fn take_pending_notice(&mut self) -> Option<String> {
            self.pending_notice.take()
        }

        /// Returns `true` until initial `FILE_LOADED`, deferred start-seek, and post-load
        /// metadata probe have settled so paused reloads still run the poll loop to completion,
        /// without pinning the loop forever on errors, shutdown, or audio-only containers.
        pub fn needs_initial_poll(&self) -> bool {
            !self.ended
                && (!self.file_loaded
                    || self.pending_start_seek.is_some()
                    || !self.meta_probed_after_load)
        }

        /// Positions the embedded Win32 child HWND and syncs zoom/pan to `libmpv`.
        pub fn sync_viewport(
            &mut self,
            rect_phys: (i32, i32, i32, i32),
            visible: bool,
            zoom_ratio: f32,
            pan_norm: (f32, f32),
        ) {
            let (x, y, w, h) = rect_phys;
            let show = visible && w > 2 && h > 2;
            if show && rect_phys != self.last_rect {
                unsafe {
                    SetWindowPos(
                        self.child_hwnd,
                        0,
                        x,
                        y,
                        w,
                        h,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                self.last_rect = rect_phys;
            }
            if show != self.last_visible {
                unsafe {
                    ShowWindow(
                        self.child_hwnd,
                        if show { SW_SHOWNOACTIVATE } else { SW_HIDE },
                    );
                }
                self.last_visible = show;
            }

            let target_log2 = (zoom_ratio.clamp(0.1, 16.0) as f64).log2();
            if (target_log2 - self.last_zoom_log2).abs() > 0.004 {
                self.set_prop_f64("video-zoom", target_log2);
                self.last_zoom_log2 = target_log2;
            }
            let px = (pan_norm.0 as f64).clamp(-3.0, 3.0);
            let py = (pan_norm.1 as f64).clamp(-3.0, 3.0);
            if (px - self.last_pan.0).abs() > 0.001 {
                self.set_prop_f64("video-pan-x", px);
                self.last_pan.0 = px;
            }
            if (py - self.last_pan.1).abs() > 0.001 {
                self.set_prop_f64("video-pan-y", py);
                self.last_pan.1 = py;
            }
        }

        pub fn meta(&self) -> &VideoMeta {
            &self.meta
        }

        pub fn position(&self) -> Duration {
            self.position
        }

        pub fn duration(&self) -> Duration {
            self.meta.duration
        }

        pub fn path(&self) -> &Path {
            &self.path
        }

        pub fn backend_label(&self) -> String {
            let hw = match self.hwdec_current.as_str() {
                "" | "no" => "CPU",
                other => other,
            };
            let mut extras: Vec<&'static str> = Vec::new();
            if self.enhance.vsr_active {
                extras.push("RTX VSR");
            }
            if self.enhance.true_hdr_active {
                extras.push("RTX HDR");
            }
            if self.enhance.interp_active {
                extras.push(self.enhance.interp_requested.short_label());
            }
            if self.meta.is_hdr() && self.hdr_passthrough {
                extras.push(crate::i18n::tr("HDR直通", "HDR Passthrough"));
            }
            if self.image_lut_active {
                extras.push("LUT");
            }
            if extras.is_empty() {
                format!("libmpv ({} · {hw})", self.vo_used)
            } else {
                format!("libmpv ({} · {hw} · {})", self.vo_used, extras.join("+"))
            }
        }
    }

    impl Drop for MpvPlayer {
        fn drop(&mut self) {
            // Destroy mpv BEFORE destroying child HWND so DXGI swapchain tears down cleanly.
            if !self.handle.is_null() {
                unsafe { (self.lib.mpv_terminate_destroy)(self.handle) };
                self.handle = null_mut();
            }
            if self.child_hwnd != 0 {
                unsafe {
                    ShowWindow(self.child_hwnd, SW_HIDE);
                    DestroyWindow(self.child_hwnd);
                }
                self.child_hwnd = 0;
            }
        }
    }
}

fn fmt_mm_ss(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locate_libmpv_handles_empty_or_nonexistent_override_safely() {
        let _ = locate_libmpv_with_source(Some(""));
        let _ = locate_libmpv_with_source(Some(r"Z:\definitely_missing_mpv_dir_12345"));
    }

    #[cfg(windows)]
    #[test]
    fn mpv_dll_filename_matching_is_case_insensitive() {
        assert!(is_mpv_dll(Path::new(r"C:\mpv\libmpv-2.dll")));
        assert!(is_mpv_dll(Path::new(r"C:\mpv\LIBMPV-2.DLL")));
        assert!(is_mpv_dll(Path::new(r"C:\mpv\mpv-2.dll")));
        assert!(!is_mpv_dll(Path::new(r"C:\mpv\mpv.exe")));
    }

    #[test]
    fn enhancement_filter_builders_and_badges_match_expected_syntax() {
        assert_eq!(build_d3d11vpp_filter(VideoSuperResMode::Off, false), None);
        assert_eq!(
            build_d3d11vpp_filter(VideoSuperResMode::RtxVsr2x, false).as_deref(),
            Some("d3d11vpp=scale=2:scaling-mode=nvidia")
        );
        assert_eq!(
            build_d3d11vpp_filter(VideoSuperResMode::Off, true).as_deref(),
            Some("d3d11vpp=format=x2bgr10:nvidia-true-hdr")
        );
        assert_eq!(
            build_d3d11vpp_filter(VideoSuperResMode::RtxVsr2x, true).as_deref(),
            Some("d3d11vpp=scale=2:scaling-mode=nvidia:format=x2bgr10:nvidia-true-hdr")
        );
        assert_eq!(
            format_enhance_badge(VideoSuperResMode::Off, false, VideoInterpMode::Off),
            None
        );
        assert_eq!(
            format_enhance_badge(
                VideoSuperResMode::RtxVsr2x,
                true,
                VideoInterpMode::PlaceboMotion,
            )
            .as_deref(),
            Some("VSR·HDR·运动")
        );
        assert_eq!(
            format_enhance_badge(
                VideoSuperResMode::Off,
                false,
                VideoInterpMode::DisplayResample,
            )
            .as_deref(),
            Some("平滑")
        );
    }
}
