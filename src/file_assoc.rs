//! Per-user Windows file association helper (`HKCU`, no administrator privileges required).
//!
//! Uses native Win32 Registry APIs (`advapi32.dll` / `shell32.dll`) directly so registering
//! or unregistering dozens of extensions finishes in a few milliseconds without spawning
//! any `reg.exe` subprocesses, and notifies Windows Explorer via `SHChangeNotify`.

use crate::folder::{RAW_EXTENSIONS, SUPPORTED_EXTENSIONS, VIDEO_EXTENSIONS};
use anyhow::{Result, anyhow};

#[cfg(windows)]
const PROG_ID: &str = "LumeView.Image";
#[cfg(windows)]
const CAPABILITIES_REL: &str = r"Software\LumeView\Capabilities";
#[cfg(windows)]
const REGISTERED_APPS_REL: &str = r"Software\RegisteredApplications";

/// Builds the full list of file extensions (without leading dots) to register.
pub fn extensions_for_registration(include_raw: bool, include_video: bool) -> Vec<&'static str> {
    let mut exts: Vec<&'static str> = SUPPORTED_EXTENSIONS.to_vec();
    if include_raw {
        exts.extend_from_slice(RAW_EXTENSIONS);
    }
    if include_video {
        exts.extend_from_slice(VIDEO_EXTENSIONS);
    }
    exts
}

#[cfg(windows)]
mod win_reg {
    use anyhow::{Result, anyhow};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};

    pub type HKEY = isize;
    pub const HKEY_CURRENT_USER: HKEY = 0x8000_0001u32 as isize;
    pub const KEY_READ: u32 = 0x0002_0019;
    pub const KEY_WRITE: u32 = 0x0002_0006;
    pub const REG_OPTION_NON_VOLATILE: u32 = 0;
    pub const REG_NONE: u32 = 0;
    pub const REG_SZ: u32 = 1;
    pub const ERROR_SUCCESS: i32 = 0;
    pub const ERROR_FILE_NOT_FOUND: i32 = 2;
    pub const ERROR_PATH_NOT_FOUND: i32 = 3;
    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
    const SHCNF_IDLIST: u32 = 0x0000;
    const SW_SHOWNORMAL: i32 = 1;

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
            let status = unsafe {
                RegSetValueExW(self.0, name_w.as_ptr(), 0, REG_NONE, null(), 0)
            };
            if status != ERROR_SUCCESS {
                return Err(anyhow!(
                    "写入注册表标记 {value_name} 失败 (Win32 错误 {status})"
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
                other => Err(anyhow!("删除注册表值 {value_name} 失败 (Win32 错误 {other})")),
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
            other => Err(anyhow!("删除注册表分支 {sub_key} 失败 (Win32 错误 {other})")),
        }
    }

    pub fn notify_assoc_changed() {
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, null(), null());
        }
    }

    pub fn shell_open_uri(uri: &str) -> Result<()> {
        let op = to_wide("open");
        let target = to_wide(uri);
        let rc = unsafe {
            ShellExecuteW(0, op.as_ptr(), target.as_ptr(), null(), null(), SW_SHOWNORMAL)
        };
        if rc <= 32 {
            return Err(anyhow!("ShellExecuteW 打开系统设置失败 (代码 {rc})"));
        }
        Ok(())
    }

    pub fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }
}

#[cfg(windows)]
pub fn is_registered() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let exe_lower = exe.to_string_lossy().to_ascii_lowercase();
    let cmd_key = format!(r"Software\Classes\{PROG_ID}\shell\open\command");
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

#[cfg(windows)]
pub fn register_file_associations(include_raw: bool, include_video: bool) -> Result<usize> {
    let exe = std::env::current_exe()?;
    let exe_str = exe.to_string_lossy();
    let command = format!("\"{exe_str}\" \"%1\"");
    let icon = format!("\"{exe_str}\",0");

    let prog_rel = format!(r"Software\Classes\{PROG_ID}");
    win_reg::RegKey::create_hkcu(&prog_rel)?.set_sz(None, "LumeView 媒体文件")?;
    win_reg::RegKey::create_hkcu(&format!(r"{prog_rel}\DefaultIcon"))?.set_sz(None, &icon)?;
    win_reg::RegKey::create_hkcu(&format!(r"{prog_rel}\shell\open\command"))?
        .set_sz(None, &command)?;

    let app_key = win_reg::RegKey::create_hkcu(&format!(r"{prog_rel}\Application"))?;
    app_key.set_sz(Some("ApplicationName"), "LumeView")?;
    app_key.set_sz(Some("ApplicationDescription"), "轻量 GPU 图片、RAW 与视频浏览器")?;

    let cap_key = win_reg::RegKey::create_hkcu(CAPABILITIES_REL)?;
    cap_key.set_sz(Some("ApplicationName"), "LumeView")?;
    cap_key.set_sz(Some("ApplicationDescription"), "轻量 GPU 图片、RAW 与视频浏览器")?;
    cap_key.set_sz(Some("ApplicationIcon"), &icon)?;

    win_reg::RegKey::create_hkcu(REGISTERED_APPS_REL)?
        .set_sz(Some("LumeView"), CAPABILITIES_REL)?;

    let assoc_key = win_reg::RegKey::create_hkcu(&format!(r"{CAPABILITIES_REL}\FileAssociations"))?;
    let exts = extensions_for_registration(include_raw, include_video);
    let mut count = 0usize;
    for ext in exts {
        let dot_ext = format!(".{ext}");
        assoc_key.set_sz(Some(&dot_ext), PROG_ID)?;
        let open_with = format!(r"Software\Classes\{dot_ext}\OpenWithProgids");
        win_reg::RegKey::create_hkcu(&open_with)?.set_none(PROG_ID)?;
        count += 1;
    }

    win_reg::notify_assoc_changed();
    Ok(count)
}

#[cfg(not(windows))]
pub fn register_file_associations(_include_raw: bool, _include_video: bool) -> Result<usize> {
    Err(anyhow!("默认应用注册目前仅支持 Windows"))
}

#[cfg(windows)]
pub fn unregister_file_associations() -> Result<()> {
    let all_exts = extensions_for_registration(true, true);
    let mut errors = Vec::new();

    for ext in all_exts {
        let open_with = format!(r"Software\Classes\.{ext}\OpenWithProgids");
        match win_reg::RegKey::open_hkcu(&open_with, win_reg::KEY_WRITE) {
            Ok(Some(key)) => {
                if let Err(e) = key.delete_value_if_exists(PROG_ID) {
                    errors.push(format!(".{ext}: {e}"));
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

    for sub in [r"Software\LumeView".to_string(), format!(r"Software\Classes\{PROG_ID}")] {
        if let Err(e) = win_reg::delete_tree_hkcu_if_exists(&sub) {
            errors.push(e.to_string());
        }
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

    #[cfg(windows)]
    #[test]
    fn wide_string_null_terminated_and_preserves_unicode() {
        let w = win_reg::to_wide("LumeView 媒体");
        assert_eq!(w.last(), Some(&0));
        assert_eq!(String::from_utf16_lossy(&w[..w.len() - 1]), "LumeView 媒体");
    }
}
