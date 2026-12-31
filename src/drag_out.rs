//! Native Windows Shell OLE drag-out (`SHCreateDataObject` + `DoDragDrop`).
//!
//! Creates a genuine Windows Shell `IDataObject` for one or more local file paths and initiates
//! `DoDragDrop` with `DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK`, so Windows File
//! Explorer and Desktop automatically apply native Explorer semantics:
//! - Same volume -> **Move** (`DROPEFFECT_MOVE`)
//! - Different volume -> **Copy** (`DROPEFFECT_COPY`)
//! - `Ctrl` forces Copy, `Shift` forces Move, `Alt` creates Shortcut.

use anyhow::{Result, anyhow};
use std::path::PathBuf;

/// Outcome of a native OS file drag-out operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragOutOutcome {
    /// Drop target accepted the files.
    Dropped {
        /// Bitmask of `DROPEFFECT_*` reported by the drop target (`1=COPY, 2=MOVE, 4=LINK`).
        /// Note: Windows Explorer often reports `0` (`DROPEFFECT_NONE`) for optimized shell moves,
        /// so callers should still reconcile missing source files on disk.
        effect: u32,
    },
    /// User cancelled the drag (Esc or released over an invalid drop target).
    Cancelled,
}

/// Starts a synchronous Windows OLE drag-and-drop session for `paths`.
///
/// MUST be called on the Windows STA UI thread (outside any GPUI `Entity` borrow because
/// `DoDragDrop` pumps a nested Win32 modal message loop until the mouse button is released).
pub fn drag_files_out(paths: &[PathBuf]) -> Result<DragOutOutcome> {
    let existing: Vec<PathBuf> = paths.iter().filter(|p| p.exists()).cloned().collect();
    if existing.is_empty() {
        return Ok(DragOutOutcome::Cancelled);
    }

    #[cfg(windows)]
    {
        win_ole::drag_files_out_win(&existing)
    }
    #[cfg(not(windows))]
    {
        let _ = existing;
        Err(anyhow!("原生文件拖出当前仅支持 Windows"))
    }
}

#[cfg(windows)]
mod win_ole {
    use super::*;
    use std::ffi::{OsStr, c_void};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicU32, Ordering};

    type Hresult = i32;

    const S_OK: Hresult = 0;
    const S_FALSE: Hresult = 1;
    const E_NOINTERFACE: Hresult = 0x8000_4002u32 as i32;
    const DRAGDROP_S_DROP: Hresult = 0x0004_0100u32 as i32;
    const DRAGDROP_S_CANCEL: Hresult = 0x0004_0101u32 as i32;
    const DRAGDROP_S_USEDEFAULTCURSORS: Hresult = 0x0004_0102u32 as i32;

    const DROPEFFECT_COPY: u32 = 1;
    const DROPEFFECT_MOVE: u32 = 2;
    const DROPEFFECT_LINK: u32 = 4;
    const MK_LBUTTON: u32 = 0x0001;

    #[repr(C)]
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const IID_IUNKNOWN: Guid = Guid {
        data1: 0x0000_0000,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IDROPSOURCE: Guid = Guid {
        data1: 0x0000_0121,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IDATAOBJECT: Guid = Guid {
        data1: 0x0000_010E,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn OleInitialize(pv_reserved: *mut c_void) -> Hresult;
        fn OleUninitialize();
        fn CoTaskMemFree(pv: *mut c_void);
        fn DoDragDrop(
            p_data_obj: *mut c_void,
            p_drop_source: *mut c_void,
            dw_ok_effects: u32,
            pdw_effect: *mut u32,
        ) -> Hresult;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHParseDisplayName(
            psz_name: *const u16,
            pbc: *mut c_void,
            ppidl: *mut *mut c_void,
            sfgao_in: u32,
            psfgao_out: *mut u32,
        ) -> Hresult;
        fn ILFindLastID(pidl: *const c_void) -> *const c_void;
        fn SHCreateDataObject(
            pidl_folder: *const c_void,
            cidl: u32,
            apidl: *const *const c_void,
            pdt_inner: *mut c_void,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> Hresult;
    }

    #[repr(C)]
    struct IUnknownVtbl {
        _query_interface: *const c_void,
        _add_ref: *const c_void,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
    }

    /// Minimal COM `IDropSource` implementation delegating cursor feedback to Windows Shell.
    #[repr(C)]
    struct DropSourceVtbl {
        query_interface: unsafe extern "system" fn(
            *mut SimpleDropSource,
            *const Guid,
            *mut *mut c_void,
        ) -> Hresult,
        add_ref: unsafe extern "system" fn(*mut SimpleDropSource) -> u32,
        release: unsafe extern "system" fn(*mut SimpleDropSource) -> u32,
        query_continue_drag: unsafe extern "system" fn(*mut SimpleDropSource, i32, u32) -> Hresult,
        give_feedback: unsafe extern "system" fn(*mut SimpleDropSource, u32) -> Hresult,
    }

    #[repr(C)]
    struct SimpleDropSource {
        vtbl: *const DropSourceVtbl,
        ref_count: AtomicU32,
    }

    static DROP_SOURCE_VTBL: DropSourceVtbl = DropSourceVtbl {
        query_interface: ds_query_interface,
        add_ref: ds_add_ref,
        release: ds_release,
        query_continue_drag: ds_query_continue_drag,
        give_feedback: ds_give_feedback,
    };

    unsafe extern "system" fn ds_query_interface(
        this: *mut SimpleDropSource,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> Hresult {
        if ppv.is_null() {
            return E_NOINTERFACE;
        }
        if !riid.is_null() {
            let id = unsafe { *riid };
            if id == IID_IUNKNOWN || id == IID_IDROPSOURCE {
                unsafe {
                    *ppv = this.cast::<c_void>();
                    ds_add_ref(this);
                }
                return S_OK;
            }
        }
        unsafe { *ppv = null_mut() };
        E_NOINTERFACE
    }

    unsafe extern "system" fn ds_add_ref(this: *mut SimpleDropSource) -> u32 {
        unsafe { (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1 }
    }

    unsafe extern "system" fn ds_release(this: *mut SimpleDropSource) -> u32 {
        let prev = unsafe { (*this).ref_count.fetch_sub(1, Ordering::Release) };
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            unsafe { drop(Box::from_raw(this)) };
        }
        prev.saturating_sub(1)
    }

    unsafe extern "system" fn ds_query_continue_drag(
        _this: *mut SimpleDropSource,
        f_escape_pressed: i32,
        grf_key_state: u32,
    ) -> Hresult {
        if f_escape_pressed != 0 {
            DRAGDROP_S_CANCEL
        } else if (grf_key_state & MK_LBUTTON) == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    unsafe extern "system" fn ds_give_feedback(
        _this: *mut SimpleDropSource,
        _dw_effect: u32,
    ) -> Hresult {
        DRAGDROP_S_USEDEFAULTCURSORS
    }

    struct ComPtr(*mut c_void);
    impl Drop for ComPtr {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let vtbl = *(self.0 as *const *const IUnknownVtbl);
                    ((*vtbl).release)(self.0);
                }
                self.0 = null_mut();
            }
        }
    }

    struct PidlGuard(*mut c_void);
    impl Drop for PidlGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CoTaskMemFree(self.0) };
                self.0 = null_mut();
            }
        }
    }

    struct OleScope(bool);
    impl Drop for OleScope {
        fn drop(&mut self) {
            if self.0 {
                unsafe { OleUninitialize() };
            }
        }
    }

    fn to_wide_path(path: &Path) -> Vec<u16> {
        let s = path.as_os_str();
        // Strip extended verbatim prefix `\\?\` so Shell `SHParseDisplayName` accepts the path.
        let lossy = s.to_string_lossy();
        if let Some(stripped) = lossy.strip_prefix(r"\\?\") {
            OsStr::new(stripped)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect()
        } else {
            s.encode_wide().chain(std::iter::once(0)).collect()
        }
    }

    fn parse_pidl(path: &Path) -> Result<PidlGuard> {
        let wide = to_wide_path(path);
        let mut pidl: *mut c_void = null_mut();
        let hr = unsafe { SHParseDisplayName(wide.as_ptr(), null_mut(), &mut pidl, 0, null_mut()) };
        if hr < 0 || pidl.is_null() {
            return Err(anyhow!(
                "SHParseDisplayName 失败 (0x{:08x}): {}",
                hr as u32,
                path.display()
            ));
        }
        Ok(PidlGuard(pidl))
    }

    /// Creates a Windows Shell `IDataObject` for `paths` via `SHCreateDataObject`.
    pub(super) fn create_shell_data_object(paths: &[PathBuf]) -> Result<*mut c_void> {
        let common_parent: Option<&Path> = paths.first().and_then(|p| p.parent()).filter(|first| {
            paths
                .iter()
                .all(|p| p.parent().is_some_and(|par| par == *first))
        });

        let mut full_pidls: Vec<PidlGuard> = Vec::with_capacity(paths.len());
        for p in paths {
            full_pidls.push(parse_pidl(p)?);
        }

        let (parent_guard, apidl): (Option<PidlGuard>, Vec<*const c_void>) =
            if let Some(parent_dir) = common_parent {
                let pg = parse_pidl(parent_dir)?;
                let rels: Vec<*const c_void> = full_pidls
                    .iter()
                    .map(|g| unsafe { ILFindLastID(g.0) })
                    .collect();
                (Some(pg), rels)
            } else {
                let abs: Vec<*const c_void> =
                    full_pidls.iter().map(|g| g.0 as *const c_void).collect();
                (None, abs)
            };

        let mut data_obj: *mut c_void = null_mut();
        let parent_ptr = parent_guard
            .as_ref()
            .map(|g| g.0 as *const c_void)
            .unwrap_or(null());
        let hr = unsafe {
            SHCreateDataObject(
                parent_ptr,
                apidl.len() as u32,
                apidl.as_ptr(),
                null_mut(),
                &IID_IDATAOBJECT,
                &mut data_obj,
            )
        };
        if hr < 0 || data_obj.is_null() {
            return Err(anyhow!("SHCreateDataObject 失败 (0x{:08x})", hr as u32));
        }
        Ok(data_obj)
    }

    pub fn drag_files_out_win(paths: &[PathBuf]) -> Result<DragOutOutcome> {
        let ole_hr = unsafe { OleInitialize(null_mut()) };
        let _ole_guard = OleScope(ole_hr == S_OK || ole_hr == S_FALSE);

        let data_obj = ComPtr(create_shell_data_object(paths)?);
        let drop_source = ComPtr(
            Box::into_raw(Box::new(SimpleDropSource {
                vtbl: &DROP_SOURCE_VTBL,
                ref_count: AtomicU32::new(1),
            }))
            .cast::<c_void>(),
        );

        let mut effect: u32 = 0;
        let hr = unsafe {
            DoDragDrop(
                data_obj.0,
                drop_source.0,
                DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK,
                &mut effect,
            )
        };

        if hr == DRAGDROP_S_DROP {
            Ok(DragOutOutcome::Dropped { effect })
        } else {
            Ok(DragOutOutcome::Cancelled)
        }
    }

    #[cfg(test)]
    pub(super) fn test_create_and_release_data_object(paths: &[PathBuf]) -> Result<()> {
        let ole_hr = unsafe { OleInitialize(null_mut()) };
        let _ole_guard = OleScope(ole_hr == S_OK || ole_hr == S_FALSE);
        let ptr = create_shell_data_object(paths)?;
        if ptr.is_null() {
            return Err(anyhow!("null IDataObject"));
        }
        let _ = ComPtr(ptr);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[cfg(windows)]
    #[test]
    fn shell_data_object_creates_cleanly_for_multiple_files() {
        let dir = std::env::temp_dir().join(format!("lumeview-dragout-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let a = dir.join("alpha.jpg");
        let b = dir.join("beta_中文.png");
        fs::write(&a, b"123").unwrap();
        fs::write(&b, b"456").unwrap();

        win_ole::test_create_and_release_data_object(&[a, b]).expect("SHCreateDataObject");

        let _ = fs::remove_dir_all(&dir);
    }
}
