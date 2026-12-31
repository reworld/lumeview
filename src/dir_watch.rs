//! Lightweight Win32 `ReadDirectoryChangesW` live folder watcher (zero extra crates).
//!
//! Uses a single dedicated OS thread parked in `WaitForMultipleObjects` at 0% CPU while a
//! folder is open, waking immediately via `CancelIoEx` when the folder changes or on `Drop`.

use crate::folder::is_supported_media;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Monitors a single directory (non-recursively) for added, removed, renamed, or modified
/// supported media files, bumping `change_seq()` whenever a rescan is warranted.
pub struct DirWatcher {
    dir: PathBuf,
    change_seq: Arc<AtomicU64>,
    #[cfg(windows)]
    stop_event: isize,
    #[cfg(windows)]
    worker: Option<std::thread::JoinHandle<()>>,
}

impl DirWatcher {
    pub fn start(dir: PathBuf) -> Option<Self> {
        #[cfg(windows)]
        {
            win::start_watcher(dir)
        }
        #[cfg(not(windows))]
        {
            let _ = dir;
            None
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn change_seq(&self) -> u64 {
        self.change_seq.load(Ordering::Acquire)
    }
}

impl Drop for DirWatcher {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            win::stop_watcher(self.stop_event, self.worker.take());
        }
    }
}

/// Inspects a raw Win32 `FILE_NOTIFY_INFORMATION` byte buffer and returns `true` when at least
/// one entry refers to a supported media file (or when the buffer overflowed / is malformed).
pub(crate) fn notify_buffer_has_relevant_change(buf: &[u8]) -> bool {
    // Kernel signals overflow with bytes_returned == 0, meaning callers must rescan.
    if buf.is_empty() {
        return true;
    }

    let mut offset = 0usize;
    loop {
        if offset + 12 > buf.len() {
            return true;
        }
        let next_offset =
            u32::from_le_bytes(buf[offset..offset + 4].try_into().unwrap()) as usize;
        let name_len_bytes =
            u32::from_le_bytes(buf[offset + 8..offset + 12].try_into().unwrap()) as usize;
        let name_start = offset + 12;
        let Some(name_end) = name_start.checked_add(name_len_bytes) else {
            return true;
        };
        if name_end > buf.len() || name_len_bytes % 2 != 0 {
            return true;
        }

        let utf16: Vec<u16> = buf[name_start..name_end]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let name = String::from_utf16_lossy(&utf16);
        if is_supported_media(Path::new(&name)) {
            return true;
        }

        if next_offset == 0 {
            break;
        }
        if next_offset < 12 {
            return true;
        }
        let Some(next_pos) = offset.checked_add(next_offset) else {
            return true;
        };
        if next_pos >= buf.len() {
            return true;
        }
        offset = next_pos;
    }

    false
}

#[cfg(windows)]
mod win {
    use super::{DirWatcher, notify_buffer_has_relevant_change};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::ptr::null;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    type Handle = isize;

    const INVALID_HANDLE_VALUE: Handle = -1;
    const FILE_LIST_DIRECTORY: u32 = 0x0001;
    const FILE_SHARE_READ: u32 = 0x0001;
    const FILE_SHARE_WRITE: u32 = 0x0002;
    const FILE_SHARE_DELETE: u32 = 0x0004;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;

    const FILE_NOTIFY_CHANGE_FILE_NAME: u32 = 0x0000_0001;
    const FILE_NOTIFY_CHANGE_SIZE: u32 = 0x0000_0008;
    const FILE_NOTIFY_CHANGE_LAST_WRITE: u32 = 0x0000_0010;

    const ERROR_IO_PENDING: u32 = 997;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_OBJECT_1: u32 = 1;
    const INFINITE: u32 = 0xFFFF_FFFF;

    #[repr(C)]
    struct Overlapped {
        internal: usize,
        internal_high: usize,
        offset: u32,
        offset_high: u32,
        h_event: Handle,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *const core::ffi::c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: Handle,
        ) -> Handle;
        fn CreateEventW(
            lp_event_attributes: *const core::ffi::c_void,
            b_manual_reset: i32,
            b_initial_state: i32,
            lp_name: *const u16,
        ) -> Handle;
        fn ResetEvent(h_event: Handle) -> i32;
        fn SetEvent(h_event: Handle) -> i32;
        fn CloseHandle(h_object: Handle) -> i32;
        fn WaitForMultipleObjects(
            n_count: u32,
            lp_handles: *const Handle,
            b_wait_all: i32,
            dw_milliseconds: u32,
        ) -> u32;
        fn ReadDirectoryChangesW(
            h_directory: Handle,
            lp_buffer: *mut core::ffi::c_void,
            n_buffer_length: u32,
            b_watch_subtree: i32,
            dw_notify_filter: u32,
            lp_bytes_returned: *mut u32,
            lp_overlapped: *mut Overlapped,
            lp_completion_routine: *const core::ffi::c_void,
        ) -> i32;
        fn GetOverlappedResult(
            h_file: Handle,
            lp_overlapped: *mut Overlapped,
            lp_number_of_bytes_transferred: *mut u32,
            b_wait: i32,
        ) -> i32;
        fn CancelIoEx(h_file: Handle, lp_overlapped: *mut Overlapped) -> i32;
        fn GetLastError() -> u32;
    }

    pub fn start_watcher(dir: PathBuf) -> Option<DirWatcher> {
        if !dir.is_dir() {
            return None;
        }
        let dir_w: Vec<u16> = OsStr::new(&dir)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let dir_handle = unsafe {
            CreateFileW(
                dir_w.as_ptr(),
                FILE_LIST_DIRECTORY,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                0,
            )
        };
        if dir_handle == INVALID_HANDLE_VALUE || dir_handle == 0 {
            return None;
        }

        let stop_event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if stop_event == 0 {
            unsafe {
                CloseHandle(dir_handle);
            }
            return None;
        }
        let io_event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if io_event == 0 {
            unsafe {
                CloseHandle(stop_event);
                CloseHandle(dir_handle);
            }
            return None;
        }

        let change_seq = Arc::new(AtomicU64::new(0));
        let seq_bg = Arc::clone(&change_seq);
        let thread_res = std::thread::Builder::new()
            .name("lumeview-dir-watch".into())
            .spawn(move || {
                watch_loop(dir_handle, stop_event, io_event, seq_bg);
            });

        match thread_res {
            Ok(worker) => Some(DirWatcher {
                dir,
                change_seq,
                stop_event,
                worker: Some(worker),
            }),
            Err(_) => {
                unsafe {
                    CloseHandle(io_event);
                    CloseHandle(stop_event);
                    CloseHandle(dir_handle);
                }
                None
            }
        }
    }

    pub fn stop_watcher(stop_event: Handle, worker: Option<std::thread::JoinHandle<()>>) {
        if stop_event != 0 {
            unsafe {
                let _ = SetEvent(stop_event);
            }
        }
        if let Some(handle) = worker {
            let _ = handle.join();
        }
        if stop_event != 0 {
            unsafe {
                let _ = CloseHandle(stop_event);
            }
        }
    }

    fn watch_loop(dir_handle: Handle, stop_event: Handle, io_event: Handle, seq: Arc<AtomicU64>) {
        // 16 KiB aligned buffer for `FILE_NOTIFY_INFORMATION` records.
        let mut buf = vec![0u32; 4096];
        let handles = [stop_event, io_event];
        let notify_filter =
            FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;

        loop {
            unsafe {
                let _ = ResetEvent(io_event);
            }
            let mut overlapped = Overlapped {
                internal: 0,
                internal_high: 0,
                offset: 0,
                offset_high: 0,
                h_event: io_event,
            };
            let mut sync_bytes: u32 = 0;
            let rc = unsafe {
                ReadDirectoryChangesW(
                    dir_handle,
                    buf.as_mut_ptr().cast(),
                    (buf.len() * std::mem::size_of::<u32>()) as u32,
                    0,
                    notify_filter,
                    &mut sync_bytes,
                    &mut overlapped,
                    null(),
                )
            };
            if rc == 0 {
                let err = unsafe { GetLastError() };
                if err != ERROR_IO_PENDING {
                    break;
                }
            }

            let wait = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
            match wait {
                WAIT_OBJECT_0 => {
                    // Cancel pending overlapped I/O and wait so the kernel releases `buf`/`overlapped`.
                    let mut drained: u32 = 0;
                    unsafe {
                        let _ = CancelIoEx(dir_handle, &mut overlapped);
                        let _ = GetOverlappedResult(dir_handle, &mut overlapped, &mut drained, 1);
                    }
                    break;
                }
                WAIT_OBJECT_1 => {
                    let mut bytes: u32 = 0;
                    let ok = unsafe {
                        GetOverlappedResult(dir_handle, &mut overlapped, &mut bytes, 0)
                    };
                    if ok == 0 {
                        // Folder removed / unmounted / access revoked.
                        break;
                    }
                    let byte_ptr = buf.as_ptr() as *const u8;
                    let byte_len = (bytes as usize).min(buf.len() * std::mem::size_of::<u32>());
                    let slice = unsafe { std::slice::from_raw_parts(byte_ptr, byte_len) };
                    if notify_buffer_has_relevant_change(slice) {
                        seq.fetch_add(1, Ordering::Release);
                    }
                }
                _ => {
                    let mut drained: u32 = 0;
                    unsafe {
                        let _ = CancelIoEx(dir_handle, &mut overlapped);
                        let _ = GetOverlappedResult(dir_handle, &mut overlapped, &mut drained, 1);
                    }
                    break;
                }
            }
        }

        // `stop_event` is closed by `stop_watcher` after joining this thread.
        unsafe {
            let _ = CloseHandle(io_event);
            let _ = CloseHandle(dir_handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::notify_buffer_has_relevant_change;

    fn make_notify_record(action: u32, name: &str, is_last: bool) -> Vec<u8> {
        let utf16: Vec<u16> = name.encode_utf16().collect();
        let name_bytes = utf16.len() * 2;
        let raw_len = 12 + name_bytes;
        let padded_len = if is_last {
            raw_len
        } else {
            (raw_len + 3) & !3
        };
        let next_offset = if is_last { 0u32 } else { padded_len as u32 };
        let mut out = vec![0u8; padded_len];
        out[0..4].copy_from_slice(&next_offset.to_le_bytes());
        out[4..8].copy_from_slice(&action.to_le_bytes());
        out[8..12].copy_from_slice(&(name_bytes as u32).to_le_bytes());
        for (i, ch) in utf16.iter().enumerate() {
            let pos = 12 + i * 2;
            out[pos..pos + 2].copy_from_slice(&ch.to_le_bytes());
        }
        out
    }

    #[test]
    fn empty_overflow_buffer_triggers_rescan() {
        assert!(notify_buffer_has_relevant_change(&[]));
    }

    #[test]
    fn ignores_non_media_temp_and_sidecar_noise() {
        let mut buf = make_notify_record(1, "download.crdownload", false);
        buf.extend_from_slice(&make_notify_record(3, "IMG_001.xmp", false));
        buf.extend_from_slice(&make_notify_record(3, "desktop.ini", true));
        assert!(!notify_buffer_has_relevant_change(&buf));
    }

    #[test]
    fn detects_supported_media_anywhere_in_chain() {
        let mut buf = make_notify_record(2, "temp.tmp", false);
        buf.extend_from_slice(&make_notify_record(5, "照片_01.ARW", true));
        assert!(notify_buffer_has_relevant_change(&buf));

        let video_buf = make_notify_record(1, "clip.mp4", true);
        assert!(notify_buffer_has_relevant_change(&video_buf));
    }

    #[test]
    fn truncated_buffer_falls_back_to_rescan() {
        assert!(notify_buffer_has_relevant_change(&[0, 0, 0, 0, 1]));
    }

    #[cfg(windows)]
    #[test]
    fn live_watcher_detects_media_ignores_tmp_and_stops_cleanly() {
        use super::DirWatcher;
        use std::time::{Duration, Instant};

        let dir = std::env::temp_dir().join(format!(
            "lumeview-dirwatch-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let watcher = DirWatcher::start(dir.clone()).expect("start DirWatcher");
        assert_eq!(watcher.change_seq(), 0);

        // Give the background thread a brief moment to arm `ReadDirectoryChangesW`.
        std::thread::sleep(Duration::from_millis(60));
        std::fs::write(dir.join("noise.crdownload"), b"partial").expect("write noise");
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(watcher.change_seq(), 0, "non-media noise must not bump seq");

        std::fs::write(dir.join("photo.png"), b"img").expect("write media");
        let deadline = Instant::now() + Duration::from_secs(2);
        while watcher.change_seq() == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(watcher.change_seq() >= 1, "media creation must bump seq");

        let drop_start = Instant::now();
        drop(watcher);
        assert!(
            drop_start.elapsed() < Duration::from_secs(2),
            "DirWatcher::drop must cancel I/O and join promptly"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
