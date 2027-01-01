//! Per-user Windows file association (`HKCU`, zero administrator privileges required),
//! live default-app status detection, and Explorer context-menu integration.
//!
//! Uses native Win32 Registry (`advapi32.dll`) and Shell (`shell32.dll` / `shlwapi.dll`)
//! APIs directly:
//! - Curated format presets (`Core` / `Common` / `Full`) keep Windows 11's Default Apps page
//!   concise and automatically prune unchecked formats on re-register.
//! - Live read-only inspection via `AssocQueryStringW` + `UserChoice` shows exactly which
//!   formats are already owned by LumeView vs. other apps (`照片`, `mpv`, etc.).
//! - Optional HKCU Explorer right-click menu ("用 LumeView 查看 / 播放 / 浏览此文件夹")
//!   takes effect instantaneously with one click.

use crate::folder::{RAW_EXTENSIONS, SUPPORTED_EXTENSIONS, VIDEO_EXTENSIONS};
use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[cfg(windows)]
const PROG_ID_IMAGE: &str = "LumeView.Image";
#[cfg(windows)]
const PROG_ID_RAW: &str = "LumeView.Raw";
#[cfg(windows)]
const PROG_ID_VIDEO: &str = "LumeView.Video";
#[cfg(windows)]
const CAPABILITIES_REL: &str = r"Software\LumeView\Capabilities";
#[cfg(windows)]
const REGISTERED_APPS_REL: &str = r"Software\RegisteredApplications";
#[cfg(windows)]
const APP_USER_MODEL_ID: &str = "Reworld.LumeView";

/// Ultra-compact core image formats (4 everyday formats, fastest setup in Windows 11).
pub const CORE_IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp"];

/// Ultra-compact core camera RAW formats (4 most common camera ecosystems).
pub const CORE_RAW_EXTENSIONS: &[&str] = &["arw", "cr2", "cr3", "dng"];

/// Ultra-compact core video formats (3 everyday containers).
pub const CORE_VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "mov"];

/// Everyday image formats shown in curated (compact) registration mode.
pub const COMMON_IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff", "svg", "ico", "jxl",
];

/// Mainstream camera RAW formats shown in curated registration mode.
pub const COMMON_RAW_EXTENSIONS: &[&str] =
    &["arw", "cr2", "cr3", "nef", "dng", "raf", "orf", "rw2"];

/// Mainstream video formats shown in curated registration mode.
pub const COMMON_VIDEO_EXTENSIONS: &[&str] = &["mp4", "mov", "mkv", "webm", "avi", "m4v", "ts"];

/// Controls how many extensions are registered into Windows Default Apps `FileAssociations`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FileAssocScope {
    /// Minimal everyday core (4 image / 4 RAW / 3 video) for <10s setup in Windows 11.
    Core,
    /// Curated common formats (11 image / 8 RAW / 7 video).
    #[default]
    Common,
    /// Full supported format catalog (30 image / 19 RAW / 20 video).
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatCategory {
    Image,
    Raw,
    Video,
}

/// Live Windows default-handler status for a single file extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatAssocStatus {
    pub ext: &'static str,
    pub category: FormatCategory,
    pub is_lumeview: bool,
    pub current_app: String,
}

/// Builds the list of `(ext, category)` pairs to register based on preset flags.
pub fn extensions_for_registration_detailed(
    include_raw: bool,
    include_video: bool,
    scope: FileAssocScope,
) -> Vec<(&'static str, FormatCategory)> {
    let mut out = Vec::new();
    let imgs = match scope {
        FileAssocScope::Core => CORE_IMAGE_EXTENSIONS,
        FileAssocScope::Common => COMMON_IMAGE_EXTENSIONS,
        FileAssocScope::Full => SUPPORTED_EXTENSIONS,
    };
    for &e in imgs {
        out.push((e, FormatCategory::Image));
    }
    if include_raw {
        let raws = match scope {
            FileAssocScope::Core => CORE_RAW_EXTENSIONS,
            FileAssocScope::Common => COMMON_RAW_EXTENSIONS,
            FileAssocScope::Full => RAW_EXTENSIONS,
        };
        for &e in raws {
            out.push((e, FormatCategory::Raw));
        }
    }
    if include_video {
        let vids = match scope {
            FileAssocScope::Core => CORE_VIDEO_EXTENSIONS,
            FileAssocScope::Common => COMMON_VIDEO_EXTENSIONS,
            FileAssocScope::Full => VIDEO_EXTENSIONS,
        };
        for &e in vids {
            out.push((e, FormatCategory::Video));
        }
    }
    out
}

/// Builds the full list of file extensions (without leading dots) to register.
#[cfg(test)]
pub fn extensions_for_registration(include_raw: bool, include_video: bool) -> Vec<&'static str> {
    extensions_for_registration_detailed(include_raw, include_video, FileAssocScope::Full)
        .into_iter()
        .map(|(e, _)| e)
        .collect()
}

/// Sets the Windows taskbar & shell `AppUserModelID` for this process.
pub fn set_process_app_user_model_id() {
    #[cfg(windows)]
    win_reg::set_app_user_model_id(APP_USER_MODEL_ID);
}

#[cfg(windows)]
mod win_reg {
    use anyhow::{Result, anyhow};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::{null, null_mut};

    #[allow(clippy::upper_case_acronyms)]
    pub type HKEY = isize;
    pub const HKEY_CURRENT_USER: HKEY = 0x8000_0001u32 as isize;
    pub const KEY_READ: u32 = 0x0002_0019;
    pub const KEY_WRITE: u32 = 0x0002_0006;
    pub const REG_OPTION_NON_VOLATILE: u32 = 0;
    pub const REG_NONE: u32 = 0;
    pub const REG_SZ: u32 = 1;
    pub const REG_DWORD: u32 = 4;
    pub const FTA_OPEN_IS_SAFE: u32 = 0x0001_0000;
    pub const ERROR_SUCCESS: i32 = 0;
    pub const ERROR_FILE_NOT_FOUND: i32 = 2;
    pub const ERROR_PATH_NOT_FOUND: i32 = 3;
    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
    const SHCNF_IDLIST: u32 = 0x0000;
    const SW_SHOWNORMAL: i32 = 1;
    const ASSOCF_NONE: u32 = 0;
    pub const ASSOCSTR_EXECUTABLE: i32 = 2;
    pub const ASSOCSTR_FRIENDLYAPPNAME: i32 = 4;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegCreateKeyExW(
            hkey: HKEY,
            lp_sub_key: *const u16,
            reserved: u32,
            lp_class: *const u16,
            dw_options: u32,
            sam_desired: u32,
            lp_security_attributes: *const core::ffi::c_void,
            phk_result: *mut HKEY,
            lpdw_disposition: *mut u32,
        ) -> i32;

        fn RegOpenKeyExW(
            hkey: HKEY,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut HKEY,
        ) -> i32;

        fn RegSetValueExW(
            hkey: HKEY,
            lp_value_name: *const u16,
            reserved: u32,
            dw_type: u32,
            lp_data: *const u8,
            cb_data: u32,
        ) -> i32;

        fn RegQueryValueExW(
            hkey: HKEY,
            lp_value_name: *const u16,
            lp_reserved: *mut u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;

        fn RegDeleteValueW(hkey: HKEY, lp_value_name: *const u16) -> i32;
        fn RegDeleteTreeW(hkey: HKEY, lp_sub_key: *const u16) -> i32;
        fn RegCloseKey(hkey: HKEY) -> i32;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHChangeNotify(
            w_event_id: i32,
            u_flags: u32,
            dw_item1: *const core::ffi::c_void,
            dw_item2: *const core::ffi::c_void,
        );

        fn ShellExecuteW(
            hwnd: isize,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;

        fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> i32;

        fn SHOpenWithDialog(hwnd_parent: isize, poainfo: *const OpenAsInfo) -> i32;
    }

    #[repr(C)]
    struct OpenAsInfo {
        pcsz_file: *const u16,
        pcsz_class: *const u16,
        oaif_in_flags: u32,
    }

    #[link(name = "shlwapi")]
    unsafe extern "system" {
        fn AssocQueryStringW(
            flags: u32,
            str_kind: i32,
            psz_assoc: *const u16,
            psz_extra: *const u16,
            psz_out: *mut u16,
            pcch_out: *mut u32,
        ) -> i32;
    }

    pub struct RegKey(HKEY);

    impl RegKey {
        pub fn create_hkcu(sub_key: &str) -> Result<Self> {
            let wide = to_wide(sub_key);
            let mut handle: HKEY = 0;
            let status = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    wide.as_ptr(),
                    0,
                    null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_WRITE,
                    null(),
                    &mut handle,
                    null_mut(),
                )
            };
            if status != ERROR_SUCCESS {
                return Err(anyhow!("创建注册表键 {sub_key} 失败 (Win32 错误 {status})"));
            }
            Ok(Self(handle))
        }

        pub fn open_hkcu(sub_key: &str, access: u32) -> Result<Option<Self>> {
            let wide = to_wide(sub_key);
            let mut handle: HKEY = 0;
            let status =
                unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, wide.as_ptr(), 0, access, &mut handle) };
            match status {
                ERROR_SUCCESS => Ok(Some(Self(handle))),
                ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
                other => Err(anyhow!("打开注册表键 {sub_key} 失败 (Win32 错误 {other})")),
            }
        }

        pub fn set_sz(&self, value_name: Option<&str>, data: &str) -> Result<()> {
            let name_w = value_name.map(to_wide);
            let data_w = to_wide(data);
            let bytes = (data_w.len() * 2) as u32;
            let status = unsafe {
                RegSetValueExW(
                    self.0,
                    name_w.as_ref().map_or(null(), |w| w.as_ptr()),
                    0,
                    REG_SZ,
                    data_w.as_ptr() as *const u8,
                    bytes,
                )
            };
            if status != ERROR_SUCCESS {
                return Err(anyhow!(
                    "写入注册表值 {:?} 失败 (Win32 错误 {status})",
                    value_name.unwrap_or("(Default)")
                ));
            }
            Ok(())
        }

        pub fn set_none(&self, value_name: &str) -> Result<()> {
            let name_w = to_wide(value_name);
            let status = unsafe { RegSetValueExW(self.0, name_w.as_ptr(), 0, REG_NONE, null(), 0) };
            if status != ERROR_SUCCESS {
                return Err(anyhow!(
                    "写入注册表标记 {value_name} 失败 (Win32 错误 {status})"
                ));
            }
            Ok(())
        }

        pub fn set_dword(&self, value_name: &str, value: u32) -> Result<()> {
            let name_w = to_wide(value_name);
            let status = unsafe {
                RegSetValueExW(
                    self.0,
                    name_w.as_ptr(),
                    0,
                    REG_DWORD,
                    (&value as *const u32).cast::<u8>(),
                    std::mem::size_of::<u32>() as u32,
                )
            };
            if status != ERROR_SUCCESS {
                return Err(anyhow!(
                    "写入注册表数值 {value_name} 失败 (Win32 错误 {status})"
                ));
            }
            Ok(())
        }

        pub fn query_sz(&self, value_name: Option<&str>) -> Option<String> {
            let name_w = value_name.map(to_wide);
            let name_ptr = name_w.as_ref().map_or(null(), |w| w.as_ptr());
            let mut val_type: u32 = 0;
            let mut byte_len: u32 = 0;
            let status = unsafe {
                RegQueryValueExW(
                    self.0,
                    name_ptr,
                    null_mut(),
                    &mut val_type,
                    null_mut(),
                    &mut byte_len,
                )
            };
            if status != ERROR_SUCCESS || byte_len < 2 {
                return None;
            }
            let u16_len = (byte_len as usize).div_ceil(2);
            let mut buf = vec![0u16; u16_len];
            let mut actual = byte_len;
            let status2 = unsafe {
                RegQueryValueExW(
                    self.0,
                    name_ptr,
                    null_mut(),
                    &mut val_type,
                    buf.as_mut_ptr() as *mut u8,
                    &mut actual,
                )
            };
            if status2 != ERROR_SUCCESS {
                return None;
            }
            let chars = (actual as usize / 2).min(buf.len());
            let slice = &buf[..chars];
            let trimmed = slice.strip_suffix(&[0]).unwrap_or(slice);
            Some(String::from_utf16_lossy(trimmed))
        }

        pub fn delete_value_if_exists(&self, value_name: &str) -> Result<()> {
            let name_w = to_wide(value_name);
            let status = unsafe { RegDeleteValueW(self.0, name_w.as_ptr()) };
            match status {
                ERROR_SUCCESS | ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
                other => Err(anyhow!(
                    "删除注册表值 {value_name} 失败 (Win32 错误 {other})"
                )),
            }
        }
    }

    impl Drop for RegKey {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    pub fn delete_tree_hkcu_if_exists(sub_key: &str) -> Result<()> {
        let wide = to_wide(sub_key);
        let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide.as_ptr()) };
        match status {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
            other => Err(anyhow!(
                "删除注册表分支 {sub_key} 失败 (Win32 错误 {other})"
            )),
        }
    }

    pub fn notify_assoc_changed() {
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, null(), null());
        }
    }

    pub fn shell_open_uri(uri: &str) -> Result<()> {
        let co_hr = unsafe {
            CoInitializeEx(
                null_mut(),
                COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
            )
        };
        let need_uninit = co_hr == 0 || co_hr == 1;
        let op = to_wide("open");
        let target = to_wide(uri);
        let rc = unsafe {
            ShellExecuteW(
                0,
                op.as_ptr(),
                target.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if need_uninit {
            unsafe { CoUninitialize() };
        }
        if rc <= 32 {
            return Err(anyhow!("ShellExecuteW 打开系统设置失败 (代码 {rc})"));
        }
        Ok(())
    }

    /// Opens the native Windows "Open With" dialog for `path` and executes the chosen app.
    /// Returns `Ok(false)` when the user cancels the dialog.
    pub fn shell_open_with_dialog(path: &Path) -> Result<bool> {
        const OAIF_ALLOW_REGISTRATION: u32 = 0x0000_0001;
        const OAIF_EXEC: u32 = 0x0000_0004;
        const HRESULT_CANCELLED: i32 = 0x8007_04C7u32 as i32;

        let co_hr = unsafe {
            CoInitializeEx(
                null_mut(),
                COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
            )
        };
        let need_uninit = co_hr == 0 || co_hr == 1;
        let file_w = to_wide(&path.to_string_lossy());
        let info = OpenAsInfo {
            pcsz_file: file_w.as_ptr(),
            pcsz_class: null(),
            oaif_in_flags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC,
        };
        let hr = unsafe { SHOpenWithDialog(0, &info) };
        if need_uninit {
            unsafe { CoUninitialize() };
        }
        if hr == 0 {
            Ok(true)
        } else if hr == HRESULT_CANCELLED {
            Ok(false)
        } else {
            Err(anyhow!("唤起系统「打开方式」失败 (HRESULT {hr:#010x})"))
        }
    }

    pub fn set_app_user_model_id(id: &str) {
        let w = to_wide(id);
        unsafe {
            let _ = SetCurrentProcessExplicitAppUserModelID(w.as_ptr());
        }
    }

    pub fn assoc_query_string(dot_ext: &str, str_kind: i32) -> Option<String> {
        let ext_w = to_wide(dot_ext);
        let mut len: u32 = 0;
        let hr1 = unsafe {
            AssocQueryStringW(
                ASSOCF_NONE,
                str_kind,
                ext_w.as_ptr(),
                null(),
                null_mut(),
                &mut len,
            )
        };
        if hr1 < 0 && len == 0 {
            return None;
        }
        if len <= 1 || len > 4096 {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        let mut out_len = len;
        let hr2 = unsafe {
            AssocQueryStringW(
                ASSOCF_NONE,
                str_kind,
                ext_w.as_ptr(),
                null(),
                buf.as_mut_ptr(),
                &mut out_len,
            )
        };
        if hr2 < 0 {
            return None;
        }
        let used = (out_len as usize).min(buf.len());
        let slice = &buf[..used];
        let trimmed = slice.strip_suffix(&[0]).unwrap_or(slice);
        let s = String::from_utf16_lossy(trimmed).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }

    pub fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    // Native COM IShellLinkW + IPersistFile for creating Start Menu shortcut without subprocesses.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const CLSID_SHELL_LINK: Guid = Guid {
        data1: 0x0002_1401,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_ISHELL_LINK_W: Guid = Guid {
        data1: 0x0002_14F9,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IPERSIST_FILE: Guid = Guid {
        data1: 0x0000_010B,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const CLSCTX_INPROC_SERVER: u32 = 1;
    const COINIT_APARTMENTTHREADED: u32 = 2;
    const COINIT_DISABLE_OLE1DDE: u32 = 4;

    #[repr(C)]
    struct IShellLinkWVtbl {
        query_interface: unsafe extern "system" fn(
            *mut core::ffi::c_void,
            *const Guid,
            *mut *mut core::ffi::c_void,
        ) -> i32,
        _add_ref: *const core::ffi::c_void,
        release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32,
        _get_path: *const core::ffi::c_void,
        _get_id_list: *const core::ffi::c_void,
        _set_id_list: *const core::ffi::c_void,
        _get_description: *const core::ffi::c_void,
        set_description: unsafe extern "system" fn(*mut core::ffi::c_void, *const u16) -> i32,
        _get_working_directory: *const core::ffi::c_void,
        set_working_directory: unsafe extern "system" fn(*mut core::ffi::c_void, *const u16) -> i32,
        _get_arguments: *const core::ffi::c_void,
        _set_arguments: *const core::ffi::c_void,
        _get_hotkey: *const core::ffi::c_void,
        _set_hotkey: *const core::ffi::c_void,
        _get_show_cmd: *const core::ffi::c_void,
        _set_show_cmd: *const core::ffi::c_void,
        _get_icon_location: *const core::ffi::c_void,
        set_icon_location:
            unsafe extern "system" fn(*mut core::ffi::c_void, *const u16, i32) -> i32,
        _set_relative_path: *const core::ffi::c_void,
        _resolve: *const core::ffi::c_void,
        set_path: unsafe extern "system" fn(*mut core::ffi::c_void, *const u16) -> i32,
    }

    #[repr(C)]
    struct IPersistFileVtbl {
        _query_interface: *const core::ffi::c_void,
        _add_ref: *const core::ffi::c_void,
        release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32,
        _get_class_id: *const core::ffi::c_void,
        _is_dirty: *const core::ffi::c_void,
        _load: *const core::ffi::c_void,
        save: unsafe extern "system" fn(*mut core::ffi::c_void, *const u16, i32) -> i32,
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(pv_reserved: *mut core::ffi::c_void, dw_co_init: u32) -> i32;
        fn CoUninitialize();
        fn CoCreateInstance(
            rclsid: *const Guid,
            p_unk_outer: *mut core::ffi::c_void,
            dw_cls_context: u32,
            riid: *const Guid,
            ppv: *mut *mut core::ffi::c_void,
        ) -> i32;
    }

    pub fn create_shortcut(
        target_exe: &std::path::Path,
        lnk_path: &std::path::Path,
        description: &str,
    ) -> Result<()> {
        if let Some(parent) = lnk_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let co_hr = unsafe { CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED) };
        let need_uninit = co_hr == 0 || co_hr == 1;

        let res = (|| -> Result<()> {
            let mut link_ptr: *mut core::ffi::c_void = null_mut();
            let hr = unsafe {
                CoCreateInstance(
                    &CLSID_SHELL_LINK,
                    null_mut(),
                    CLSCTX_INPROC_SERVER,
                    &IID_ISHELL_LINK_W,
                    &mut link_ptr,
                )
            };
            if hr < 0 || link_ptr.is_null() {
                return Err(anyhow!("创建 IShellLinkW 失败 (0x{:08x})", hr as u32));
            }
            let link_vtbl = unsafe { &**(link_ptr as *const *const IShellLinkWVtbl) };

            let target_w = to_wide(&target_exe.to_string_lossy());
            let desc_w = to_wide(description);
            unsafe {
                let _ = (link_vtbl.set_path)(link_ptr, target_w.as_ptr());
                let _ = (link_vtbl.set_description)(link_ptr, desc_w.as_ptr());
                let _ = (link_vtbl.set_icon_location)(link_ptr, target_w.as_ptr(), 0);
                if let Some(dir) = target_exe.parent() {
                    let dir_w = to_wide(&dir.to_string_lossy());
                    let _ = (link_vtbl.set_working_directory)(link_ptr, dir_w.as_ptr());
                }
            }

            let mut pf_ptr: *mut core::ffi::c_void = null_mut();
            let qi_hr =
                unsafe { (link_vtbl.query_interface)(link_ptr, &IID_IPERSIST_FILE, &mut pf_ptr) };
            let save_res = if qi_hr >= 0 && !pf_ptr.is_null() {
                let pf_vtbl = unsafe { &**(pf_ptr as *const *const IPersistFileVtbl) };
                let lnk_w = to_wide(&lnk_path.to_string_lossy());
                let sh = unsafe { (pf_vtbl.save)(pf_ptr, lnk_w.as_ptr(), 1) };
                unsafe { (pf_vtbl.release)(pf_ptr) };
                if sh >= 0 {
                    Ok(())
                } else {
                    Err(anyhow!("保存开始菜单快捷方式失败 (0x{:08x})", sh as u32))
                }
            } else {
                Err(anyhow!("查询 IPersistFile 失败 (0x{:08x})", qi_hr as u32))
            };
            unsafe { (link_vtbl.release)(link_ptr) };
            save_res
        })();

        if need_uninit {
            unsafe { CoUninitialize() };
        }
        res
    }

    pub fn start_menu_shortcut_path() -> Option<std::path::PathBuf> {
        std::env::var_os("APPDATA").map(|a| {
            std::path::PathBuf::from(a)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("LumeView.lnk")
        })
    }
}

#[cfg(windows)]
fn prog_id_for_category(cat: FormatCategory) -> &'static str {
    match cat {
        FormatCategory::Image => PROG_ID_IMAGE,
        FormatCategory::Raw => PROG_ID_RAW,
        FormatCategory::Video => PROG_ID_VIDEO,
    }
}

#[cfg(windows)]
pub fn is_registered() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let exe_lower = exe.to_string_lossy().to_ascii_lowercase();
    let cmd_key = format!(r"Software\Classes\{PROG_ID_IMAGE}\shell\open\command");
    let Ok(Some(k)) = win_reg::RegKey::open_hkcu(&cmd_key, win_reg::KEY_READ) else {
        return false;
    };
    let Some(cmd_val) = k.query_sz(None) else {
        return false;
    };
    if !cmd_val.to_ascii_lowercase().contains(&exe_lower) {
        return false;
    }
    let Ok(Some(reg_apps)) = win_reg::RegKey::open_hkcu(REGISTERED_APPS_REL, win_reg::KEY_READ)
    else {
        return false;
    };
    reg_apps.query_sz(Some("LumeView")).is_some()
}

#[cfg(not(windows))]
pub fn is_registered() -> bool {
    false
}

/// Checks whether Explorer HKCU context-menu entries ("用 LumeView 查看/浏览") are active.
#[cfg(windows)]
pub fn is_context_menu_registered() -> bool {
    let key_path = r"Software\Classes\SystemFileAssociations\image\shell\LumeView\command";
    win_reg::RegKey::open_hkcu(key_path, win_reg::KEY_READ)
        .ok()
        .flatten()
        .and_then(|k| k.query_sz(None))
        .is_some()
}

#[cfg(not(windows))]
pub fn is_context_menu_registered() -> bool {
    false
}

/// Adds instant per-user (`HKCU`) Windows Explorer right-click entries for images, videos,
/// and folders (takes effect immediately without requiring Windows Settings confirmation).
#[cfg(windows)]
pub fn register_context_menu() -> Result<()> {
    let exe = std::env::current_exe()?;
    let exe_str = exe.to_string_lossy();
    let icon = format!("\"{exe_str}\",0");
    let open_file_cmd = format!("\"{exe_str}\" \"%1\"");
    let open_bg_cmd = format!("\"{exe_str}\" \"%V\"");

    let entries = [
        (
            r"Software\Classes\SystemFileAssociations\image\shell\LumeView",
            crate::i18n::tr("用 LumeView 查看", "View with LumeView"),
            open_file_cmd.as_str(),
        ),
        (
            r"Software\Classes\SystemFileAssociations\video\shell\LumeView",
            crate::i18n::tr("用 LumeView 播放", "Play with LumeView"),
            open_file_cmd.as_str(),
        ),
        (
            r"Software\Classes\Directory\shell\LumeView",
            crate::i18n::tr("用 LumeView 浏览此文件夹", "Browse folder in LumeView"),
            open_file_cmd.as_str(),
        ),
        (
            r"Software\Classes\Directory\Background\shell\LumeView",
            crate::i18n::tr("用 LumeView 浏览此文件夹", "Browse folder in LumeView"),
            open_bg_cmd.as_str(),
        ),
    ];

    for (base, label, cmd) in entries {
        let k = win_reg::RegKey::create_hkcu(base)?;
        k.set_sz(None, label)?;
        k.set_sz(Some("Icon"), &icon)?;
        win_reg::RegKey::create_hkcu(&format!(r"{base}\command"))?.set_sz(None, cmd)?;
    }

    win_reg::notify_assoc_changed();
    Ok(())
}

#[cfg(not(windows))]
pub fn register_context_menu() -> Result<()> {
    Err(anyhow!("右键菜单集成目前仅支持 Windows"))
}

/// Removes all LumeView Explorer right-click context-menu entries from `HKCU`.
#[cfg(windows)]
pub fn unregister_context_menu() -> Result<()> {
    for base in [
        r"Software\Classes\SystemFileAssociations\image\shell\LumeView",
        r"Software\Classes\SystemFileAssociations\video\shell\LumeView",
        r"Software\Classes\Directory\shell\LumeView",
        r"Software\Classes\Directory\Background\shell\LumeView",
    ] {
        win_reg::delete_tree_hkcu_if_exists(base)?;
    }
    win_reg::notify_assoc_changed();
    Ok(())
}

#[cfg(not(windows))]
pub fn unregister_context_menu() -> Result<()> {
    Err(anyhow!("右键菜单集成目前仅支持 Windows"))
}

/// Opens the native Windows "Open With" dialog for `path`.
/// Safe to invoke from a background worker thread; returns `Ok(false)` if cancelled.
#[cfg(windows)]
pub fn open_with_dialog(path: &Path) -> Result<bool> {
    win_reg::shell_open_with_dialog(path)
}

#[cfg(not(windows))]
pub fn open_with_dialog(path: &Path) -> Result<bool> {
    let _ = path;
    Err(anyhow!("系统「打开方式」目前仅支持 Windows"))
}

/// Queries live Windows default-app ownership for each curated format in the active presets.
#[cfg(windows)]
pub fn query_format_statuses(
    include_raw: bool,
    include_video: bool,
    scope: FileAssocScope,
) -> Vec<FormatAssocStatus> {
    let query_scope = match scope {
        FileAssocScope::Core => FileAssocScope::Core,
        FileAssocScope::Common | FileAssocScope::Full => FileAssocScope::Common,
    };
    let items = extensions_for_registration_detailed(include_raw, include_video, query_scope);
    items
        .into_iter()
        .map(|(ext, category)| {
            let dot_ext = format!(".{ext}");
            let user_choice_prog_id = win_reg::RegKey::open_hkcu(
                &format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{dot_ext}\UserChoice"),
                win_reg::KEY_READ,
            )
            .ok()
            .flatten()
            .and_then(|k| k.query_sz(Some("ProgId")));

            let exe_str = win_reg::assoc_query_string(&dot_ext, win_reg::ASSOCSTR_EXECUTABLE);
            let friendly = win_reg::assoc_query_string(&dot_ext, win_reg::ASSOCSTR_FRIENDLYAPPNAME);

            let is_lumeview = user_choice_prog_id
                .as_deref()
                .is_some_and(|p| p.starts_with("LumeView."))
                || exe_str
                    .as_deref()
                    .is_some_and(|e| e.to_ascii_lowercase().ends_with("lumeview.exe"));

            let current_app = if is_lumeview {
                "LumeView".to_string()
            } else if let Some(name) = friendly {
                name
            } else if let Some(exe) = exe_str {
                std::path::Path::new(&exe)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_else(|| crate::i18n::tr("其他应用", "Other App"))
                    .to_string()
            } else if let Some(pid) = user_choice_prog_id {
                if pid.starts_with("AppX") {
                    crate::i18n::tr("系统应用", "System App").to_string()
                } else {
                    pid
                }
            } else {
                crate::i18n::tr("未设置", "Not Set").to_string()
            };

            FormatAssocStatus {
                ext,
                category,
                is_lumeview,
                current_app,
            }
        })
        .collect()
}

#[cfg(not(windows))]
pub fn query_format_statuses(
    include_raw: bool,
    include_video: bool,
    scope: FileAssocScope,
) -> Vec<FormatAssocStatus> {
    let query_scope = match scope {
        FileAssocScope::Core => FileAssocScope::Core,
        FileAssocScope::Common | FileAssocScope::Full => FileAssocScope::Common,
    };
    extensions_for_registration_detailed(include_raw, include_video, query_scope)
        .into_iter()
        .map(|(ext, category)| FormatAssocStatus {
            ext,
            category,
            is_lumeview: false,
            current_app: "—".to_string(),
        })
        .collect()
}

/// Registers LumeView ProgIDs, `Capabilities\FileAssociations`, `Applications\lumeview.exe`,
/// and `App Paths\lumeview.exe` under `HKCU`, cleanly pruning any previously registered formats
/// that are no longer selected so Windows 11's Default Apps list stays concise and accurate.
#[cfg(windows)]
pub fn register_file_associations(
    include_raw: bool,
    include_video: bool,
    scope: FileAssocScope,
) -> Result<usize> {
    let exe = std::env::current_exe()?;
    let exe_str = exe.to_string_lossy();
    let exe_dir = exe
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let command = format!("\"{exe_str}\" \"%L\"");
    let icon = format!("\"{exe_str}\",0");

    // 1. Register dedicated ProgIDs per media category (with FTA_OpenIsSafe & "%L" long path).
    let app_desc = crate::i18n::tr(
        "轻量 GPU 图片、RAW 与视频浏览器",
        "Lightweight GPU image, RAW, and video viewer",
    );
    for (prog_id, doc_name) in [
        (
            PROG_ID_IMAGE,
            crate::i18n::tr("LumeView 图片", "LumeView Image"),
        ),
        (
            PROG_ID_RAW,
            crate::i18n::tr("LumeView 相机 RAW", "LumeView Camera RAW"),
        ),
        (
            PROG_ID_VIDEO,
            crate::i18n::tr("LumeView 视频", "LumeView Video"),
        ),
    ] {
        let prog_rel = format!(r"Software\Classes\{prog_id}");
        let root_k = win_reg::RegKey::create_hkcu(&prog_rel)?;
        root_k.set_sz(None, doc_name)?;
        root_k.set_sz(Some("FriendlyTypeName"), doc_name)?;
        root_k.set_dword("EditFlags", win_reg::FTA_OPEN_IS_SAFE)?;
        win_reg::RegKey::create_hkcu(&format!(r"{prog_rel}\DefaultIcon"))?.set_sz(None, &icon)?;
        let open_k = win_reg::RegKey::create_hkcu(&format!(r"{prog_rel}\shell\open"))?;
        open_k.set_sz(Some("FriendlyAppName"), "LumeView")?;
        win_reg::RegKey::create_hkcu(&format!(r"{prog_rel}\shell\open\command"))?
            .set_sz(None, &command)?;
        let app_key = win_reg::RegKey::create_hkcu(&format!(r"{prog_rel}\Application"))?;
        app_key.set_sz(Some("ApplicationName"), "LumeView")?;
        app_key.set_sz(Some("ApplicationDescription"), app_desc)?;
        app_key.set_sz(Some("ApplicationIcon"), &icon)?;
    }

    // 2. Register Applications\lumeview.exe + App Paths + SystemFileAssociations OpenWithList.
    let app_cls = r"Software\Classes\Applications\lumeview.exe";
    let app_cls_k = win_reg::RegKey::create_hkcu(app_cls)?;
    app_cls_k.set_sz(Some("FriendlyAppName"), "LumeView")?;
    win_reg::RegKey::create_hkcu(&format!(r"{app_cls}\DefaultIcon"))?.set_sz(None, &icon)?;
    let app_open_k = win_reg::RegKey::create_hkcu(&format!(r"{app_cls}\shell\open"))?;
    app_open_k.set_sz(Some("FriendlyAppName"), "LumeView")?;
    win_reg::RegKey::create_hkcu(&format!(r"{app_cls}\shell\open\command"))?
        .set_sz(None, &command)?;
    let supported_types_rel = format!(r"{app_cls}\SupportedTypes");
    let _ = win_reg::delete_tree_hkcu_if_exists(&supported_types_rel);
    let supported_types_k = win_reg::RegKey::create_hkcu(&supported_types_rel)?;

    win_reg::RegKey::create_hkcu(
        r"Software\Classes\SystemFileAssociations\image\OpenWithList\lumeview.exe",
    )?
    .set_sz(None, "")?;
    win_reg::RegKey::create_hkcu(
        r"Software\Classes\SystemFileAssociations\video\OpenWithList\lumeview.exe",
    )?
    .set_sz(None, "")?;

    let app_paths_k = win_reg::RegKey::create_hkcu(
        r"Software\Microsoft\Windows\CurrentVersion\App Paths\lumeview.exe",
    )?;
    app_paths_k.set_sz(None, &exe_str)?;
    if !exe_dir.is_empty() {
        app_paths_k.set_sz(Some("Path"), &exe_dir)?;
    }

    // 3. Rewrite Capabilities\FileAssociations cleanly (delete stale entries first!).
    let cap_key = win_reg::RegKey::create_hkcu(CAPABILITIES_REL)?;
    cap_key.set_sz(Some("ApplicationName"), "LumeView")?;
    cap_key.set_sz(Some("ApplicationDescription"), app_desc)?;
    cap_key.set_sz(Some("ApplicationIcon"), &icon)?;

    win_reg::RegKey::create_hkcu(REGISTERED_APPS_REL)?
        .set_sz(Some("LumeView"), CAPABILITIES_REL)?;

    let file_assoc_rel = format!(r"{CAPABILITIES_REL}\FileAssociations");
    let _ = win_reg::delete_tree_hkcu_if_exists(&file_assoc_rel);
    let assoc_key = win_reg::RegKey::create_hkcu(&file_assoc_rel)?;

    let selected = extensions_for_registration_detailed(include_raw, include_video, scope);
    let selected_set: std::collections::HashSet<&'static str> =
        selected.iter().map(|(e, _)| *e).collect();

    // Remove stale OpenWithProgids for extensions no longer in the selected list.
    for (ext, _) in extensions_for_registration_detailed(true, true, FileAssocScope::Full) {
        if !selected_set.contains(ext) {
            let open_with = format!(r"Software\Classes\.{ext}\OpenWithProgids");
            if let Ok(Some(k)) = win_reg::RegKey::open_hkcu(&open_with, win_reg::KEY_WRITE) {
                for pid in [PROG_ID_IMAGE, PROG_ID_RAW, PROG_ID_VIDEO] {
                    let _ = k.delete_value_if_exists(pid);
                }
            }
        }
    }

    let mut count = 0usize;
    for (ext, cat) in selected {
        let dot_ext = format!(".{ext}");
        let pid = prog_id_for_category(cat);
        assoc_key.set_sz(Some(&dot_ext), pid)?;
        supported_types_k.set_sz(Some(&dot_ext), "")?;
        let open_with = format!(r"Software\Classes\{dot_ext}\OpenWithProgids");
        win_reg::RegKey::create_hkcu(&open_with)?.set_none(pid)?;
        count += 1;
    }

    // 4. Create per-user Start Menu shortcut so Windows Search & Settings index LumeView cleanly.
    if let Some(lnk) = win_reg::start_menu_shortcut_path() {
        let _ = win_reg::create_shortcut(
            &exe,
            &lnk,
            crate::i18n::tr(
                "LumeView 图片、RAW 与视频浏览器",
                "LumeView Image, RAW & Video Viewer",
            ),
        );
    }

    win_reg::notify_assoc_changed();
    Ok(count)
}

#[cfg(not(windows))]
pub fn register_file_associations(
    _include_raw: bool,
    _include_video: bool,
    _scope: FileAssocScope,
) -> Result<usize> {
    Err(anyhow!("默认应用注册目前仅支持 Windows"))
}

#[cfg(windows)]
pub fn unregister_file_associations() -> Result<()> {
    let all_exts = extensions_for_registration_detailed(true, true, FileAssocScope::Full);
    let mut errors = Vec::new();

    for (ext, _) in all_exts {
        let open_with = format!(r"Software\Classes\.{ext}\OpenWithProgids");
        match win_reg::RegKey::open_hkcu(&open_with, win_reg::KEY_WRITE) {
            Ok(Some(key)) => {
                for pid in [PROG_ID_IMAGE, PROG_ID_RAW, PROG_ID_VIDEO] {
                    if let Err(e) = key.delete_value_if_exists(pid) {
                        errors.push(format!(".{ext}: {e}"));
                    }
                }
            }
            Ok(None) => {}
            Err(e) => errors.push(format!(".{ext}: {e}")),
        }
    }

    match win_reg::RegKey::open_hkcu(REGISTERED_APPS_REL, win_reg::KEY_WRITE) {
        Ok(Some(key)) => {
            if let Err(e) = key.delete_value_if_exists("LumeView") {
                errors.push(e.to_string());
            }
        }
        Ok(None) => {}
        Err(e) => errors.push(e.to_string()),
    }

    for sub in [
        r"Software\LumeView".to_string(),
        format!(r"Software\Classes\{PROG_ID_IMAGE}"),
        format!(r"Software\Classes\{PROG_ID_RAW}"),
        format!(r"Software\Classes\{PROG_ID_VIDEO}"),
        r"Software\Classes\Applications\lumeview.exe".to_string(),
        r"Software\Classes\SystemFileAssociations\image\OpenWithList\lumeview.exe".to_string(),
        r"Software\Classes\SystemFileAssociations\video\OpenWithList\lumeview.exe".to_string(),
        r"Software\Microsoft\Windows\CurrentVersion\App Paths\lumeview.exe".to_string(),
    ] {
        if let Err(e) = win_reg::delete_tree_hkcu_if_exists(&sub) {
            errors.push(e.to_string());
        }
    }

    if let Some(lnk) = win_reg::start_menu_shortcut_path()
        && lnk.is_file()
    {
        let _ = std::fs::remove_file(lnk);
    }

    win_reg::notify_assoc_changed();

    if errors.is_empty() {
        Ok(())
    } else {
        Err(anyhow!("部分注册表项清理失败: {}", errors.join("; ")))
    }
}

#[cfg(not(windows))]
pub fn unregister_file_associations() -> Result<()> {
    Err(anyhow!("默认应用取消注册目前仅支持 Windows"))
}

#[cfg(windows)]
pub fn open_windows_default_apps() -> Result<()> {
    let target = if is_registered() {
        "ms-settings:defaultapps?registeredAppUser=LumeView"
    } else {
        "ms-settings:defaultapps"
    };
    win_reg::shell_open_uri(target)
}

#[cfg(not(windows))]
pub fn open_windows_default_apps() -> Result<()> {
    Err(anyhow!("系统默认应用页面仅支持 Windows"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_for_registration_respects_flags() {
        let base = extensions_for_registration(false, false);
        assert!(base.contains(&"jpg"));
        assert!(base.contains(&"jxl"));
        assert!(!base.contains(&"arw"));
        assert!(!base.contains(&"mp4"));

        let with_raw = extensions_for_registration(true, false);
        assert!(with_raw.contains(&"arw"));
        assert!(with_raw.contains(&"cr3"));
        assert!(!with_raw.contains(&"mp4"));

        let all = extensions_for_registration(true, true);
        assert!(all.contains(&"arw"));
        assert!(all.contains(&"mp4"));
        assert_eq!(
            all.len(),
            SUPPORTED_EXTENSIONS.len() + RAW_EXTENSIONS.len() + VIDEO_EXTENSIONS.len()
        );
    }

    #[test]
    fn curated_preset_keeps_default_apps_list_compact() {
        let core_img = extensions_for_registration_detailed(false, false, FileAssocScope::Core);
        assert_eq!(core_img.len(), CORE_IMAGE_EXTENSIONS.len());

        let curated_img =
            extensions_for_registration_detailed(false, false, FileAssocScope::Common);
        assert_eq!(curated_img.len(), COMMON_IMAGE_EXTENSIONS.len());
        assert!(
            curated_img
                .iter()
                .any(|(e, c)| *e == "jpg" && *c == FormatCategory::Image)
        );
        assert!(!curated_img.iter().any(|(e, _)| *e == "icb"));

        let curated_all = extensions_for_registration_detailed(true, true, FileAssocScope::Common);
        assert_eq!(
            curated_all.len(),
            COMMON_IMAGE_EXTENSIONS.len()
                + COMMON_RAW_EXTENSIONS.len()
                + COMMON_VIDEO_EXTENSIONS.len()
        );
    }

    #[cfg(windows)]
    #[test]
    fn wide_string_null_terminated_and_preserves_unicode() {
        let w = win_reg::to_wide("LumeView 媒体");
        assert_eq!(w.last(), Some(&0));
        assert_eq!(String::from_utf16_lossy(&w[..w.len() - 1]), "LumeView 媒体");
    }

    #[cfg(windows)]
    #[test]
    fn query_format_statuses_returns_live_entries() {
        let statuses = query_format_statuses(false, true, FileAssocScope::Common);
        assert_eq!(
            statuses.len(),
            COMMON_IMAGE_EXTENSIONS.len() + COMMON_VIDEO_EXTENSIONS.len()
        );
        assert!(
            statuses
                .iter()
                .any(|s| s.ext == "jpg" && !s.current_app.is_empty())
        );

        let core_statuses = query_format_statuses(false, true, FileAssocScope::Core);
        assert_eq!(
            core_statuses.len(),
            CORE_IMAGE_EXTENSIONS.len() + CORE_VIDEO_EXTENSIONS.len()
        );
    }

    #[cfg(windows)]
    #[test]
    fn create_shortcut_writes_valid_lnk_file() {
        let dir = std::env::temp_dir().join(format!("lumeview-lnk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let lnk = dir.join("LumeViewTest.lnk");
        let exe = std::env::current_exe().unwrap();
        win_reg::create_shortcut(&exe, &lnk, "LumeView Test").expect("create_shortcut");
        assert!(lnk.is_file());
        assert!(std::fs::metadata(&lnk).unwrap().len() > 64);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
