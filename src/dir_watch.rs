//! Lightweight Win32 `ReadDirectoryChangesW` live folder watcher (zero extra crates).
//!
//! Spawns a single dedicated OS thread immediately without running `CreateFileW` or `join()`
//! on the UI thread, so slow disks, network shares, or cloud folders can never stall startup
//! or context-menu interactions.

use crate::folder::is_supported_media;
use parking_lot::{Condvar, Mutex};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

/// Cloneable event-driven wait handle for `DirWatcher` (blocks a background executor task with
/// 0 Hz idle CPU/UI wakeups until a relevant media change occurs or the watcher stops).
#[derive(Clone)]
pub struct DirWatchSignal {
    change_seq: Arc<AtomicU64>,
    alive: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
    notify: Arc<(Mutex<u64>, Condvar)>,
}

impl DirWatchSignal {
    /// Blocks until `change_seq > after_seq`, returning `Some(new_seq)`, or `None` once stopped/exited.
    pub fn wait_for_change(&self, after_seq: u64) -> Option<u64> {
        let (lock, cv) = &*self.notify;
        let mut guard = lock.lock();
        loop {
            let cur = self.change_seq.load(Ordering::Acquire);
            if cur != after_seq {
                return Some(cur);
            }
            if self.stopped.load(Ordering::Acquire) || !self.alive.load(Ordering::Acquire) {
                return None;
            }
            cv.wait(&mut guard);
        }
    }

    /// Waits up to `timeout` for `change_seq != after_seq`, returning `Some(new_seq)` if changed
    /// or `None` on timeout / stop.
    pub fn wait_for_change_timeout(&self, after_seq: u64, timeout: Duration) -> Option<u64> {
        let (lock, cv) = &*self.notify;
        let mut guard = lock.lock();
        let cur = self.change_seq.load(Ordering::Acquire);
        if cur != after_seq {
            return Some(cur);
        }
        if self.stopped.load(Ordering::Acquire) || !self.alive.load(Ordering::Acquire) {
            return None;
        }
        let _ = cv.wait_for(&mut guard, timeout);
        let next = self.change_seq.load(Ordering::Acquire);
        if next != after_seq { Some(next) } else { None }
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire) && !self.stopped.load(Ordering::Acquire)
    }
}

/// Monitors a single directory (non-recursively) for added, removed, renamed, or modified
/// supported media files, bumping `change_seq()` whenever a rescan is warranted.
pub struct DirWatcher {
    dir: PathBuf,
    change_seq: Arc<AtomicU64>,
    alive: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
    notify: Arc<(Mutex<u64>, Condvar)>,
    #[cfg(windows)]
    stop_event: Arc<Mutex<isize>>,
    #[cfg(all(windows, test))]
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

    #[allow(dead_code)]
    pub fn change_seq(&self) -> u64 {
        self.change_seq.load(Ordering::Acquire)
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire) && !self.stopped.load(Ordering::Acquire)
    }

    pub fn signal(&self) -> DirWatchSignal {
        DirWatchSignal {
            change_seq: Arc::clone(&self.change_seq),
            alive: Arc::clone(&self.alive),
            stopped: Arc::clone(&self.stopped),
            notify: Arc::clone(&self.notify),
        }
    }

    #[cfg(all(windows, test))]
    fn stop_and_join(mut self) {
        win::signal_stop(&self.stopped, &self.stop_event, &self.notify);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for DirWatcher {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            // Signal cancellation non-blockingly so switching folders or exiting never freezes UI.
            win::signal_stop(&self.stopped, &self.stop_event, &self.notify);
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
        let next_offset = u32::from_le_bytes([
            buf[offset],
            buf[offset + 1],
            buf[offset + 2],
            buf[offset + 3],
        ]) as usize;
        let name_len_bytes = u32::from_le_bytes([
            buf[offset + 8],
            buf[offset + 9],
            buf[offset + 10],
            buf[offset + 11],
        ]) as usize;
        let name_start = offset + 12;
        let Some(name_end) = name_start.checked_add(name_len_bytes) else {
            return true;
        };
        if name_end > buf.len() || name_len_bytes % 2 != 0 {
            return true;
        }

        let utf16: Vec<u16> = buf[name_start..name_end]
            .as_chunks::<2>()
            .0
            .iter()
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
    use parking_lot::{Condvar, Mutex};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::ptr::null;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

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
    const ERROR_NOTIFY_ENUM_DIR: u32 = 1022;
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

    fn bump_and_notify(seq: &AtomicU64, notify: &(Mutex<u64>, Condvar)) {
        let next = seq.fetch_add(1, Ordering::AcqRel) + 1;
        let mut g = notify.0.lock();
        *g = next;
        notify.1.notify_all();
    }

    pub fn start_watcher(dir: PathBuf) -> Option<DirWatcher> {
        let change_seq = Arc::new(AtomicU64::new(0));
        let alive = Arc::new(AtomicBool::new(true));
        let stopped = Arc::new(AtomicBool::new(false));
        let notify = Arc::new((Mutex::new(0u64), Condvar::new()));
        let stop_event = Arc::new(Mutex::new(0isize));

        let seq_bg = Arc::clone(&change_seq);
        let alive_bg = Arc::clone(&alive);
        let stopped_bg = Arc::clone(&stopped);
        let notify_bg = Arc::clone(&notify);
        let stop_ev_bg = Arc::clone(&stop_event);
        let dir_bg = dir.clone();

        let worker = std::thread::Builder::new()
            .name("lumeview-dir-watch".into())
            .spawn(move || {
                init_and_watch(dir_bg, alive_bg, stopped_bg, stop_ev_bg, seq_bg, notify_bg);
            })
            .ok()?;

        #[cfg(not(test))]
        drop(worker);

        Some(DirWatcher {
            dir,
            change_seq,
            alive,
            stopped,
            notify,
            stop_event,
            #[cfg(test)]
            worker: Some(worker),
        })
    }

    pub fn signal_stop(
        stopped: &AtomicBool,
        stop_event: &Mutex<Handle>,
        notify: &(Mutex<u64>, Condvar),
    ) {
        stopped.store(true, Ordering::Release);
        {
            let _g = notify.0.lock();
            notify.1.notify_all();
        }
        let guard = stop_event.lock();
        if *guard != 0 {
            unsafe {
                let _ = SetEvent(*guard);
            }
        }
    }

    fn init_and_watch(
        dir: PathBuf,
        alive: Arc<AtomicBool>,
        stopped: Arc<AtomicBool>,
        stop_event_slot: Arc<Mutex<Handle>>,
        seq: Arc<AtomicU64>,
        notify: Arc<(Mutex<u64>, Condvar)>,
    ) {
        struct AliveGuard {
            alive: Arc<AtomicBool>,
            notify: Arc<(Mutex<u64>, Condvar)>,
        }
        impl Drop for AliveGuard {
            fn drop(&mut self) {
                self.alive.store(false, Ordering::Release);
                let _g = self.notify.0.lock();
                self.notify.1.notify_all();
            }
        }
        let _alive_guard = AliveGuard {
            alive,
            notify: Arc::clone(&notify),
        };

        if stopped.load(Ordering::Acquire) || !dir.is_dir() {
            return;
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
            return;
        }

        let stop_event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if stop_event == 0 {
            unsafe {
                CloseHandle(dir_handle);
            }
            return;
        }
        let io_event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if io_event == 0 {
            unsafe {
                CloseHandle(stop_event);
                CloseHandle(dir_handle);
            }
            return;
        }

        {
            let mut slot = stop_event_slot.lock();
            if stopped.load(Ordering::Acquire) {
                drop(slot);
                unsafe {
                    CloseHandle(io_event);
                    CloseHandle(stop_event);
                    CloseHandle(dir_handle);
                }
                return;
            }
            *slot = stop_event;
        }

        watch_loop(dir_handle, stop_event, io_event, seq, &stopped, &notify);

        // Clear slot under lock before closing `stop_event` so `signal_stop` never touches a closed handle.
        let ev = {
            let mut slot = stop_event_slot.lock();
            std::mem::replace(&mut *slot, 0)
        };
        unsafe {
            if ev != 0 {
                CloseHandle(ev);
            }
            CloseHandle(io_event);
            CloseHandle(dir_handle);
        }
    }

    fn watch_loop(
        dir_handle: Handle,
        stop_event: Handle,
        io_event: Handle,
        seq: Arc<AtomicU64>,
        stopped: &AtomicBool,
        notify: &(Mutex<u64>, Condvar),
    ) {
        // 32 KiB aligned buffer for `FILE_NOTIFY_INFORMATION` records (reduces overflow on bursts).
        let mut buf = vec![0u32; 8192];
        let handles = [stop_event, io_event];
        let notify_filter =
            FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;

        while !stopped.load(Ordering::Acquire) {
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
                if err == ERROR_NOTIFY_ENUM_DIR {
                    // Kernel notification buffer overflowed: force a rescan and stay alive!
                    bump_and_notify(&seq, notify);
                    continue;
                }
                if err != ERROR_IO_PENDING {
                    break;
                }
            }

            let wait = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
            match wait {
                WAIT_OBJECT_0 => {
                    let mut drained: u32 = 0;
                    unsafe {
                        let _ = CancelIoEx(dir_handle, &mut overlapped);
                        let _ = GetOverlappedResult(dir_handle, &mut overlapped, &mut drained, 1);
                    }
                    break;
                }
                WAIT_OBJECT_1 => {
                    let mut bytes: u32 = 0;
                    let ok =
                        unsafe { GetOverlappedResult(dir_handle, &mut overlapped, &mut bytes, 0) };
                    if ok == 0 {
                        let err = unsafe { GetLastError() };
                        if err == ERROR_NOTIFY_ENUM_DIR {
                            bump_and_notify(&seq, notify);
                            continue;
                        }
                        break;
                    }
                    let byte_ptr = buf.as_ptr() as *const u8;
                    let byte_len = (bytes as usize).min(buf.len() * std::mem::size_of::<u32>());
                    let slice = unsafe { std::slice::from_raw_parts(byte_ptr, byte_len) };
                    if notify_buffer_has_relevant_change(slice) {
                        bump_and_notify(&seq, notify);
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
    }
}

#[cfg(test)]
mod tests {
    use super::notify_buffer_has_relevant_change;

    fn make_notify_record(action: u32, name: &str, is_last: bool) -> Vec<u8> {
        let utf16: Vec<u16> = name.encode_utf16().collect();
        let name_bytes = utf16.len() * 2;
        let raw_len = 12 + name_bytes;
        let padded_len = if is_last { raw_len } else { (raw_len + 3) & !3 };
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

        let dir =
            std::env::temp_dir().join(format!("lumeview-dirwatch-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let watcher = DirWatcher::start(dir.clone()).expect("start DirWatcher");
        assert_eq!(watcher.change_seq(), 0);

        // Give the background thread a brief moment to open the directory and arm I/O.
        std::thread::sleep(Duration::from_millis(100));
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
        watcher.stop_and_join();
        assert!(
            drop_start.elapsed() < Duration::from_secs(2),
            "DirWatcher must cancel I/O and join promptly"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
