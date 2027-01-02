//! Persistent bounded disk thumbnail cache using ultra-fast lossless QOI (`< 0.15 ms` decode).
//!
//! Stores pre-swizzled BGRA thumbnails keyed by `(normalized_path, file_size, mtime_secs, max_dim)`
//! under `%LOCALAPPDATA%\LumeView\thumb_cache` so revisiting multi-thousand-photo folders loads
//! filmstrips instantaneously with zero re-decoding or channel swizzling.

use gpui::RenderImage;
use image::{Frame, ImageFormat, RgbaImage};
use smallvec::smallvec;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_CACHE_FILES: usize = 4000;
const PRUNE_TARGET_FILES: usize = 3000;
const PRUNE_EVERY_N_STORES: u64 = 500;

static PRUNE_RUNNING: AtomicBool = AtomicBool::new(false);
static STORE_COUNTER: AtomicU64 = AtomicU64::new(0);
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
static CACHE_DIR_READY: AtomicBool = AtomicBool::new(false);
static CACHE_DIR_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();

pub fn cache_dir() -> Option<&'static Path> {
    CACHE_DIR_PATH
        .get_or_init(|| {
            let base = std::env::var_os("LOCALAPPDATA")
                .or_else(|| std::env::var_os("XDG_CACHE_HOME"))
                .or_else(|| std::env::var_os("APPDATA"))
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
            Some(base.join("LumeView").join("thumb_cache"))
        })
        .as_deref()
}

const CACHE_SCHEMA_VERSION: u8 = 2;

/// Stable 64-bit FNV-1a key incorporating path, file size, mtime, and requested thumbnail size.
pub fn thumb_cache_key(path: &Path, size_bytes: u64, mtime_secs: u64, max_dim: u32) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let feed = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= b as u64;
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    feed(&mut h, &[CACHE_SCHEMA_VERSION]);
    #[cfg(windows)]
    {
        let lossy = path.to_string_lossy();
        if lossy.is_ascii() {
            for &b in lossy.as_bytes() {
                h ^= b.to_ascii_lowercase() as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        } else {
            let norm = lossy.to_lowercase();
            feed(&mut h, norm.as_bytes());
        }
    }
    #[cfg(not(windows))]
    {
        feed(&mut h, path.to_string_lossy().as_bytes());
    }
    feed(&mut h, &size_bytes.to_le_bytes());
    feed(&mut h, &mtime_secs.to_le_bytes());
    feed(&mut h, &max_dim.to_le_bytes());
    h
}

fn file_stamp(path: &Path) -> Option<(u64, u64)> {
    let meta = fs::metadata(path).ok()?;
    let size = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Some((size, mtime))
}

fn cache_entry_path(dir: &Path, key: u64) -> PathBuf {
    dir.join(format!("{key:016x}.qoi"))
}

/// Fast existence check for an already-cached thumbnail (single `stat` + path check, no read/decode).
pub fn has_cached_thumb(path: &Path, max_dim: u32) -> bool {
    let Some(dir) = cache_dir() else {
        return false;
    };
    let Some((size, mtime)) = file_stamp(path) else {
        return false;
    };
    let key = thumb_cache_key(path, size, mtime, max_dim);
    cache_entry_path(dir, key).is_file()
}

/// Attempts to load a cached pre-swizzled BGRA thumbnail from disk.
pub fn load_cached_thumb(path: &Path, max_dim: u32) -> Option<Arc<RenderImage>> {
    let dir = cache_dir()?;
    load_cached_thumb_in(dir, path, max_dim)
}

pub fn load_cached_thumb_in(dir: &Path, path: &Path, max_dim: u32) -> Option<Arc<RenderImage>> {
    let (size, mtime) = file_stamp(path)?;
    let key = thumb_cache_key(path, size, mtime, max_dim);
    let file_path = cache_entry_path(dir, key);
    let bytes = fs::read(&file_path).ok()?;
    let img = image::load_from_memory_with_format(&bytes, ImageFormat::Qoi)
        .ok()?
        .into_rgba8();
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(img)])))
}

/// Persists a pre-swizzled BGRA `RenderImage` thumbnail to the disk cache (best-effort).
pub fn store_cached_thumb(path: &Path, max_dim: u32, render_image: &RenderImage) {
    let Some(dir) = cache_dir() else {
        return;
    };
    if !CACHE_DIR_READY.load(Ordering::Relaxed) && fs::create_dir_all(dir).is_ok() {
        CACHE_DIR_READY.store(true, Ordering::Relaxed);
    }
    let _ = store_cached_thumb_in(dir, path, max_dim, render_image);
    maybe_schedule_prune(dir.to_path_buf());
}

pub fn store_cached_thumb_in(
    dir: &Path,
    path: &Path,
    max_dim: u32,
    render_image: &RenderImage,
) -> Option<()> {
    let (size, mtime) = file_stamp(path)?;
    let sz = render_image.size(0);
    let w = sz.width.0.max(0) as u32;
    let h = sz.height.0.max(0) as u32;
    if w == 0 || h == 0 || w > 512 || h > 512 {
        return None;
    }
    let bgra = render_image.as_bytes(0)?;
    let img = RgbaImage::from_raw(w, h, bgra.to_vec())?;
    let mut encoded = Vec::with_capacity((w * h * 2) as usize);
    img.write_to(&mut Cursor::new(&mut encoded), ImageFormat::Qoi)
        .ok()?;

    if !dir.is_dir() {
        fs::create_dir_all(dir).ok()?;
    }
    let key = thumb_cache_key(path, size, mtime, max_dim);
    let dest = cache_entry_path(dir, key);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!("{key:016x}.{}.{seq}.tmp", std::process::id()));
    if fs::write(&tmp, &encoded).is_ok() && fs::rename(&tmp, &dest).is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Some(())
}

fn maybe_schedule_prune(dir: PathBuf) {
    let n = STORE_COUNTER.fetch_add(1, Ordering::Relaxed);
    if !n.is_multiple_of(PRUNE_EVERY_N_STORES) {
        return;
    }
    if PRUNE_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::Relaxed)
        .is_err()
    {
        return;
    }
    if std::thread::Builder::new()
        .name("lumeview-thumb-prune".to_string())
        .spawn(move || {
            prune_dir(&dir, MAX_CACHE_FILES, PRUNE_TARGET_FILES);
            PRUNE_RUNNING.store(false, Ordering::Release);
        })
        .is_err()
    {
        PRUNE_RUNNING.store(false, Ordering::Release);
    }
}

/// Removes oldest cached `.qoi` thumbnails when total count exceeds `max_files`,
/// and sweeps stale orphaned `.tmp` files older than 5 minutes.
pub fn prune_dir(dir: &Path, max_files: usize, target_files: usize) -> usize {
    let Ok(rd) = fs::read_dir(dir) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut files: Vec<(PathBuf, SystemTime)> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("qoi")) {
            let ts = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(UNIX_EPOCH);
            files.push((p, ts));
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("tmp")) {
            let stale = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| now.duration_since(t).ok())
                .is_none_or(|age| age > Duration::from_secs(300));
            if stale {
                let _ = fs::remove_file(&p);
            }
        }
    }
    if files.len() <= max_files {
        return 0;
    }
    files.sort_unstable_by_key(|(_, ts)| *ts);
    let remove_n = files.len().saturating_sub(target_files);
    let mut removed = 0usize;
    for (p, _) in files.into_iter().take(remove_n) {
        if fs::remove_file(p).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    static SEQ: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn disk_thumb_cache_roundtrip_and_prune() {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("lumeview-tcache-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cache = root.join("cache");
        fs::create_dir_all(&root).unwrap();

        let src = root.join("photo.jpg");
        fs::write(&src, b"dummy-image-bytes").unwrap();

        let mut bgra = RgbaImage::new(16, 12);
        bgra.put_pixel(3, 4, image::Rgba([200, 100, 50, 255]));
        let ri = Arc::new(RenderImage::new(smallvec![Frame::new(bgra)]));

        assert!(load_cached_thumb_in(&cache, &src, 128).is_none());
        store_cached_thumb_in(&cache, &src, 128, &ri).expect("store thumb");

        let hit = load_cached_thumb_in(&cache, &src, 128).expect("cache hit");
        assert_eq!((hit.size(0).width.0, hit.size(0).height.0), (16, 12));
        let bytes = hit.as_bytes(0).unwrap();
        let px = &bytes[(4 * 16 + 3) * 4..][..4];
        assert_eq!(px, &[200, 100, 50, 255]);

        // Modifying source file invalidates cache key cleanly.
        fs::write(&src, b"modified-image-bytes-longer").unwrap();
        assert!(load_cached_thumb_in(&cache, &src, 128).is_none());

        // Pruning trims oldest files above threshold.
        for i in 0..5 {
            fs::write(cache.join(format!("extra_{i:016x}.qoi")), b"x").unwrap();
        }
        let removed = prune_dir(&cache, 3, 2);
        assert!(removed >= 3);

        let _ = fs::remove_dir_all(&root);
    }
}
