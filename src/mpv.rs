//! Dynamic `libmpv-2.dll` zero-copy D3D11 video playback engine (no compile-time link dep).
//!
//! Dynamically loads `libmpv-2.dll` (or `mpv-2.dll`) at runtime only while playing a video,
//! embedding `vo=gpu-next` + `gpu-api=d3d11` + `hwdec=auto-safe` inside a `WS_DISABLED` Win32
//! child `HWND` so GPUI retains all mouse/keyboard input, while automatically hiding the child
//! `HWND` whenever a GPUI modal, drawer, or menu overlaps the canvas.

use crate::video::{HdrTransfer, ToolSource, VideoMeta};
use anyhow::{Result, anyhow};
use std::env;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::UNIX_EPOCH;

static MPV_API_CACHE: LazyLock<Mutex<HashMap<(PathBuf, u64, u64), Option<(u16, u16)>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Clears cached `libmpv` API version probe results (e.g. after installing or removing a DLL).
pub fn invalidate_libmpv_api_cache() {
    MPV_API_CACHE.lock().clear();
}
use std::time::Duration;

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
        if let Ok(exe) = env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push((dir.to_path_buf(), ToolSource::AppDir));
            }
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

    type HMODULE = isize;
    type HWND = isize;
    type HINSTANCE = isize;
    type HBRUSH = isize;
    type ATOM = u16;
    type LRESULT = isize;
    type WPARAM = usize;
    type LPARAM = isize;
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
    const MPV_EVENT_END_FILE: c_int = 7;
    const MPV_EVENT_FILE_LOADED: c_int = 8;
    const MPV_EVENT_VIDEO_RECONFIG: c_int = 17;

    const MPV_END_FILE_REASON_EOF: c_int = 0;
    const MPV_END_FILE_REASON_ERROR: c_int = 4;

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
        mpv_get_property_string:
            unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char,
        mpv_free: unsafe extern "C" fn(*mut c_void),
        mpv_command: unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int,
        mpv_wait_event: unsafe extern "C" fn(*mut c_void, c_double) -> *const MpvEvent,
        mpv_error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    }

    impl MpvLibrary {
        pub fn load(dll_path: &Path) -> Result<Self> {
            let wide = to_wide(dll_path.as_os_str());
            let module = unsafe { LoadLibraryExW(wide.as_ptr(), 0, LOAD_WITH_ALTERED_SEARCH_PATH) };
            if module == 0 {
                return Err(anyhow!(
                    "无法加载 libmpv 动态库: {}（请确认架构为 x64 且依赖完整）",
                    dll_path.display()
                ));
            }

            macro_rules! load_sym {
                ($name:literal, $ty:ty) => {{
                    let cname = CString::new($name).unwrap();
                    let ptr = unsafe { GetProcAddress(module, cname.as_ptr()) };
                    if ptr.is_null() {
                        unsafe { FreeLibrary(module) };
                        return Err(anyhow!("libmpv 缺少导出符号 {}", $name));
                    }
                    unsafe { std::mem::transmute::<*const c_void, $ty>(ptr) }
                }};
            }

            Ok(Self {
                module,
                mpv_client_api_version: load_sym!(
                    "mpv_client_api_version",
                    unsafe extern "C" fn() -> c_ulong
                ),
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
            let (handle, vo_used) = match Self::init_mpv_instance(&lib, child_hwnd, "gpu-next", &opts)
            {
                Ok(h) => (h, "gpu-next"),
                Err(_first_err) => match Self::init_mpv_instance(&lib, child_hwnd, "gpu", &opts) {
                    Ok(h) => (h, "gpu"),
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

            let player = Self {
                path: path.clone(),
                lib,
                handle,
                child_hwnd,
                vo_used,
                hwdec_current: if opts.hwdec {
                    "auto".to_string()
                } else {
                    "no".to_string()
                },
                hdr_passthrough: opts.hdr_passthrough,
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
                playing: true,
                ended: false,
                looping: opts.looping,
                muted: opts.muted,
                volume: opts.volume.min(100),
                speed: opts.speed.clamp(0.25, 4.0),
                position: Duration::ZERO,
                last_rect: (0, 0, 1, 1),
                last_visible: false,
                last_zoom_log2: 0.0,
                last_pan: (0.0, 0.0),
            };

            let path_utf8 = path.to_string_lossy();
            player.command(&["loadfile", &path_utf8, "replace"])?;
            Ok(player)
        }

        fn init_mpv_instance(
            lib: &MpvLibrary,
            child_hwnd: HWND,
            vo: &str,
            opts: &MpvOpenOptions,
        ) -> Result<*mut c_void> {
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

            let mut wid: i64 = child_hwnd as i64;
            let wid_name = CString::new("wid").unwrap();
            let wid_rc = unsafe {
                (lib.mpv_set_option)(
                    ctx,
                    wid_name.as_ptr(),
                    MPV_FORMAT_INT64,
                    (&mut wid as *mut i64).cast::<c_void>(),
                )
            };
            if wid_rc < 0 {
                unsafe { (lib.mpv_terminate_destroy)(ctx) };
                return Err(anyhow!("mpv 绑定 wid 失败: {}", lib.err_str(wid_rc)));
            }

            // Core rendering & UI isolation options.
            let _ = set_opt("vo", vo);
            let _ = set_opt("gpu-api", "d3d11");
            let _ = set_opt("hwdec", if opts.hwdec { "auto-safe" } else { "no" });
            let _ = set_opt(
                "target-colorspace-hint",
                if opts.hdr_passthrough { "yes" } else { "no" },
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
            let _ = set_opt("msg-level", "all=warn");
            let _ = set_opt("loop-file", if opts.looping { "inf" } else { "no" });
            let _ = set_opt("mute", if opts.muted { "yes" } else { "no" });
            let _ = set_opt("volume", &opts.volume.min(100).to_string());
            let _ = set_opt("speed", &format!("{:.3}", opts.speed.clamp(0.25, 4.0)));

            let init_rc = unsafe { (lib.mpv_initialize)(ctx) };
            if init_rc < 0 {
                unsafe { (lib.mpv_terminate_destroy)(ctx) };
                return Err(anyhow!("mpv_initialize ({vo}) 失败: {}", lib.err_str(init_rc)));
            }
            Ok(ctx)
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

        fn set_prop_str(&self, name: &str, val: &str) {
            if let (Ok(cn), Ok(cv)) = (CString::new(name), CString::new(val)) {
                unsafe {
                    (self.lib.mpv_set_property_string)(self.handle, cn.as_ptr(), cv.as_ptr());
                }
            }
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
            if let Some(dur) = self.get_prop_f64("duration").filter(|&d| d >= 0.0) {
                self.meta.duration = Duration::from_secs_f64(dur);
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
                        upd.changed = true;
                        break;
                    }
                    MPV_EVENT_FILE_LOADED | MPV_EVENT_VIDEO_RECONFIG => {
                        need_meta = true;
                        upd.changed = true;
                    }
                    MPV_EVENT_END_FILE => {
                        if !ev.data.is_null() {
                            let end = unsafe { &*(ev.data as *const MpvEventEndFile) };
                            if end.reason == MPV_END_FILE_REASON_ERROR {
                                let msg = format!(
                                    "libmpv 播放失败: {}",
                                    self.lib.err_str(end.error)
                                );
                                self.playing = false;
                                self.ended = true;
                                upd.error = Some(msg);
                                upd.changed = true;
                            } else if end.reason == MPV_END_FILE_REASON_EOF && !self.looping {
                                self.playing = false;
                                self.ended = true;
                                upd.eof = true;
                                upd.changed = true;
                            }
                        }
                    }
                    _ => {}
                }
            }

            if need_meta || self.meta.display_width == 0 {
                self.refresh_metadata();
                if self.meta.display_width > 0 {
                    upd.changed = true;
                }
            }

            if let Some(pos_secs) = self.get_prop_f64("time-pos").filter(|&p| p >= 0.0) {
                let new_pos = Duration::from_secs_f64(pos_secs);
                if new_pos.abs_diff(self.position) >= Duration::from_millis(25) {
                    self.position = new_pos;
                    upd.changed = true;
                }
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
            if let Some(p) = self.get_prop_f64("time-pos").filter(|&v| v >= 0.0) {
                self.position = Duration::from_secs_f64(p);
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
            if self.meta.is_hdr() && self.hdr_passthrough {
                format!("libmpv ({} · {hw} · HDR直通)", self.vo_used)
            } else {
                format!("libmpv ({} · {hw})", self.vo_used)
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
}
