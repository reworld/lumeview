//! Per-user Windows file association helper (`HKCU`, no administrator privileges required).
//!
//! Registers LumeView's ProgID, `Capabilities\FileAssociations`, `RegisteredApplications`,
//! and `OpenWithProgids` entries, then opens Windows Default Apps (`ms-settings:defaultapps`)
//! so the user can confirm LumeView as their default viewer cleanly on Windows 10/11.

use crate::folder::{RAW_EXTENSIONS, SUPPORTED_EXTENSIONS, VIDEO_EXTENSIONS};
use anyhow::{Result, anyhow};

#[cfg(windows)]
const PROG_ID: &str = "LumeView.Image";
#[cfg(windows)]
const CAPABILITIES_KEY: &str = r"HKCU\Software\LumeView\Capabilities";
#[cfg(windows)]
const CAPABILITIES_REL: &str = r"Software\LumeView\Capabilities";
#[cfg(windows)]
const REGISTERED_APPS_KEY: &str = r"HKCU\Software\RegisteredApplications";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn is_reg_not_found(err: &anyhow::Error) -> bool {
    let s = err.to_string();
    s.contains("找不到") || s.contains("unable to find") || s.contains("cannot find")
}

#[cfg(windows)]
fn reg_cmd(args: &[&str]) -> Result<String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("reg.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(anyhow!(
            "reg.exe 失败 ({}): {stderr}",
            out.status.code().unwrap_or(-1)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

#[cfg(windows)]
pub fn is_registered() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let exe_lower = exe.to_string_lossy().to_ascii_lowercase();
    let key = format!(r"HKCU\Software\Classes\{PROG_ID}\shell\open\command");
    let Ok(cmd_out) = reg_cmd(&["query", &key, "/ve"]) else {
        return false;
    };
    if !cmd_out.to_ascii_lowercase().contains(&exe_lower) {
        return false;
    }
    reg_cmd(&["query", REGISTERED_APPS_KEY, "/v", "LumeView"]).is_ok()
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

    let prog_key = format!(r"HKCU\Software\Classes\{PROG_ID}");
    reg_cmd(&["add", &prog_key, "/ve", "/d", "LumeView 媒体文件", "/f"])?;
    reg_cmd(&[
        "add",
        &format!(r"{prog_key}\DefaultIcon"),
        "/ve",
        "/d",
        &icon,
        "/f",
    ])?;
    reg_cmd(&[
        "add",
        &format!(r"{prog_key}\shell\open\command"),
        "/ve",
        "/d",
        &command,
        "/f",
    ])?;
    reg_cmd(&[
        "add",
        &format!(r"{prog_key}\Application"),
        "/v",
        "ApplicationName",
        "/d",
        "LumeView",
        "/f",
    ])?;
    reg_cmd(&[
        "add",
        &format!(r"{prog_key}\Application"),
        "/v",
        "ApplicationDescription",
        "/d",
        "轻量 GPU 图片、RAW 与视频浏览器",
        "/f",
    ])?;

    reg_cmd(&[
        "add",
        CAPABILITIES_KEY,
        "/v",
        "ApplicationName",
        "/d",
        "LumeView",
        "/f",
    ])?;
    reg_cmd(&[
        "add",
        CAPABILITIES_KEY,
        "/v",
        "ApplicationDescription",
        "/d",
        "轻量 GPU 图片、RAW 与视频浏览器",
        "/f",
    ])?;
    reg_cmd(&[
        "add",
        CAPABILITIES_KEY,
        "/v",
        "ApplicationIcon",
        "/d",
        &icon,
        "/f",
    ])?;
    reg_cmd(&[
        "add",
        REGISTERED_APPS_KEY,
        "/v",
        "LumeView",
        "/d",
        CAPABILITIES_REL,
        "/f",
    ])?;

    let assoc_key = format!(r"{CAPABILITIES_KEY}\FileAssociations");
    let mut exts: Vec<&str> = SUPPORTED_EXTENSIONS.to_vec();
    if include_raw {
        exts.extend_from_slice(RAW_EXTENSIONS);
    }
    if include_video {
        exts.extend_from_slice(VIDEO_EXTENSIONS);
    }

    let mut count = 0usize;
    for ext in exts {
        let dot_ext = format!(".{ext}");
        reg_cmd(&["add", &assoc_key, "/v", &dot_ext, "/d", PROG_ID, "/f"])?;
        let open_with = format!(r"HKCU\Software\Classes\{dot_ext}\OpenWithProgids");
        reg_cmd(&[
            "add",
            &open_with,
            "/v",
            PROG_ID,
            "/t",
            "REG_NONE",
            "/f",
        ])?;
        count += 1;
    }

    Ok(count)
}

#[cfg(not(windows))]
pub fn register_file_associations(_include_raw: bool, _include_video: bool) -> Result<usize> {
    Err(anyhow!("默认应用注册目前仅支持 Windows"))
}

#[cfg(windows)]
pub fn unregister_file_associations() -> Result<()> {
    let mut all_exts: Vec<&str> = SUPPORTED_EXTENSIONS.to_vec();
    all_exts.extend_from_slice(RAW_EXTENSIONS);
    all_exts.extend_from_slice(VIDEO_EXTENSIONS);

    let mut errors = Vec::new();
    for ext in all_exts {
        let open_with = format!(r"HKCU\Software\Classes\.{ext}\OpenWithProgids");
        if let Err(e) = reg_cmd(&["delete", &open_with, "/v", PROG_ID, "/f"]) {
            if !is_reg_not_found(&e) {
                errors.push(format!(".{ext}: {e}"));
            }
        }
    }
    for args in [
        &["delete", REGISTERED_APPS_KEY, "/v", "LumeView", "/f"][..],
        &["delete", r"HKCU\Software\LumeView", "/f"][..],
        &[
            "delete",
            &format!(r"HKCU\Software\Classes\{PROG_ID}"),
            "/f",
        ][..],
    ] {
        if let Err(e) = reg_cmd(args) {
            if !is_reg_not_found(&e) {
                errors.push(e.to_string());
            }
        }
    }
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
    use std::os::windows::process::CommandExt;
    // Windows 11 21H2/22H2+ supports deep-linking directly to the app's registered HKCU page.
    let target = if is_registered() {
        "ms-settings:defaultapps?registeredAppUser=LumeView"
    } else {
        "ms-settings:defaultapps"
    };
    std::process::Command::new("cmd.exe")
        .args(["/C", "start", "", target])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    Ok(())
}

#[cfg(not(windows))]
pub fn open_windows_default_apps() -> Result<()> {
    Err(anyhow!("系统默认应用页面仅支持 Windows"))
}
