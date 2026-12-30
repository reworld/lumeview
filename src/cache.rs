use crate::decoder::{DecodedImage, decode_full, decode_thumbnail, thumbnail_from_decoded};
use crate::folder::is_supported_video;
use crate::thumb_cache::{has_cached_thumb, load_cached_thumb, store_cached_thumb};
use crate::video::{VideoTools, decode_video_thumbnail, find_video_tools};
use gpui::RenderImage;
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;

#[derive(Clone, Debug)]
struct FullTask {
    path: PathBuf,
    priority: u8, // 0 = active image, 1+ = prefetch
    generation: u64,
}

#[derive(Clone)]
pub struct FullLoadResult {
    pub path: PathBuf,
    pub result: Result<DecodedImage, String>,
    pub thumb: Option<Arc<RenderImage>>,
}

#[derive(Clone)]
pub struct ThumbLoadResult {
    pub path: PathBuf,
    pub image: Option<Arc<RenderImage>>,
}

struct FullQueue {
    tasks: Vec<FullTask>,
    executing_full: HashSet<PathBuf>,
    shutdown: bool,
}

const MAX_THUMB_QUEUE: usize = 96;

struct ThumbQueue {
    paths: VecDeque<PathBuf>,
    dropped: Vec<PathBuf>,
    shutdown: bool,
}

/// Memory-bounded LRU cache for decoded images + priority background decode & thumbnail pools.
pub struct ImageCacheManager {
    max_bytes: usize,
    entries: HashMap<PathBuf, DecodedImage>,
    lru_order: VecDeque<PathBuf>,
    current_bytes: usize,
    in_flight_full: HashSet<PathBuf>,

    thumbnails: HashMap<PathBuf, Arc<RenderImage>>,
    failed_thumbs: HashSet<PathBuf>,
    thumb_order: VecDeque<PathBuf>,
    in_flight_thumb: HashSet<PathBuf>,
    max_thumbs: usize,

    generation: Arc<AtomicU64>,
    derive_thumbs: Arc<AtomicBool>,
    thumb_workers_started: bool,
    full_queue: Arc<(Mutex<FullQueue>, Condvar)>,
    thumb_queue: Arc<(Mutex<ThumbQueue>, Condvar)>,

    done_full: Arc<Mutex<Vec<FullLoadResult>>>,
    done_thumb: Arc<Mutex<Vec<ThumbLoadResult>>>,
    video_tools: Arc<Mutex<Option<VideoTools>>>,
}

impl ImageCacheManager {
    pub fn new_with_video(max_cache_mb: usize, ffmpeg_override: Option<&str>) -> Self {
        Self::new_internal(max_cache_mb, find_video_tools(ffmpeg_override), true)
    }

    /// Ultra-fast cold startup constructor: skips synchronous `PATH` scanning for FFmpeg
    /// and delays spawning the thumbnail worker pool until thumbnails are actually requested.
    pub fn new_lazy(max_cache_mb: usize, derive_thumbs: bool) -> Self {
        Self::new_internal(max_cache_mb, None, derive_thumbs)
    }

    fn new_internal(
        max_cache_mb: usize,
        initial_video_tools: Option<VideoTools>,
        derive_thumbs_init: bool,
    ) -> Self {
        let video_tools = Arc::new(Mutex::new(initial_video_tools));
        let generation = Arc::new(AtomicU64::new(0));
        let derive_thumbs = Arc::new(AtomicBool::new(derive_thumbs_init));
        let full_queue = Arc::new((
            Mutex::new(FullQueue {
                tasks: Vec::new(),
                executing_full: HashSet::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let thumb_queue = Arc::new((
            Mutex::new(ThumbQueue {
                paths: VecDeque::new(),
                dropped: Vec::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let done_full = Arc::new(Mutex::new(Vec::new()));
        let done_thumb = Arc::new(Mutex::new(Vec::new()));

        let full_workers = thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(2, 4))
            .unwrap_or(2);

        for idx in 0..full_workers {
            let fq = full_queue.clone();
            let gen_ctr = generation.clone();
            let derive_flag = derive_thumbs.clone();
            let df = done_full.clone();
            let dt = done_thumb.clone();
            thread::Builder::new()
                .name(format!("lumeview-decode-{idx}"))
                .spawn(move || loop {
                    let task = {
                        let (lock, cv) = &*fq;
                        let mut guard = lock.lock();
                        loop {
                            if guard.shutdown {
                                return;
                            }
                            if !guard.tasks.is_empty() {
                                // Pick highest priority (smallest number), preferring newest generation.
                                let best_idx = guard
                                    .tasks
                                    .iter()
                                    .enumerate()
                                    .min_by_key(|(_, t)| (t.priority, std::cmp::Reverse(t.generation)))
                                    .map(|(i, _)| i)
                                    .unwrap();
                                let task = guard.tasks.swap_remove(best_idx);
                                guard.executing_full.insert(task.path.clone());
                                break task;
                            }
                            cv.wait(&mut guard);
                        }
                    };

                    // Skip stale prefetch work immediately.
                    let cur_gen = gen_ctr.load(Ordering::Relaxed);
                    if task.priority > 0 && task.generation + 2 < cur_gen {
                        df.lock().push(FullLoadResult {
                            path: task.path.clone(),
                            result: Err("__stale__".to_string()),
                            thumb: None,
                        });
                        fq.0.lock().executing_full.remove(&task.path);
                        continue;
                    }

                    let res = decode_full(&task.path).map_err(|e| format!("{e:#}"));
                    // Deliver decoded full image to the UI thread IMMEDIATELY before any
                    // optional thumbnail resize/disk write (cuts 15-40ms latency on 33-60MP photos).
                    let decoded_for_thumb = if derive_flag.load(Ordering::Relaxed) {
                        res.as_ref().ok().cloned()
                    } else {
                        None
                    };
                    df.lock().push(FullLoadResult {
                        path: task.path.clone(),
                        result: res,
                        thumb: None,
                    });
                    fq.0.lock().executing_full.remove(&task.path);

                    if let Some(decoded) = decoded_for_thumb {
                        if !has_cached_thumb(&task.path, 128) {
                            if let Some(timg) = thumbnail_from_decoded(&decoded, 128) {
                                store_cached_thumb(&task.path, 128, &timg);
                                dt.lock().push(ThumbLoadResult {
                                    path: task.path,
                                    image: Some(timg),
                                });
                            }
                        }
                    }
                })
                .ok();
        }

        Self {
            max_bytes: max_cache_mb.max(64) * 1024 * 1024,
            entries: HashMap::new(),
            lru_order: VecDeque::new(),
            current_bytes: 0,
            in_flight_full: HashSet::new(),
            thumbnails: HashMap::new(),
            failed_thumbs: HashSet::new(),
            thumb_order: VecDeque::new(),
            in_flight_thumb: HashSet::new(),
            max_thumbs: 320,
            generation,
            derive_thumbs,
            thumb_workers_started: false,
            full_queue,
            thumb_queue,
            done_full,
            done_thumb,
            video_tools,
        }
    }

    /// Controls whether decoded full images also derive & persist filmstrip thumbnails.
    /// Disabled in Minimal Mode or when the filmstrip is hidden so single-photo viewing does
    /// zero unnecessary resizing or disk writes.
    pub fn set_derive_thumbs(&self, enabled: bool) {
        self.derive_thumbs.store(enabled, Ordering::Relaxed);
    }

    fn ensure_thumb_workers(&mut self) {
        if self.thumb_workers_started {
            return;
        }
        self.thumb_workers_started = true;
        let thumb_workers = thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(2, 6))
            .unwrap_or(2);
        for idx in 0..thumb_workers {
            let tq = self.thumb_queue.clone();
            let dt = self.done_thumb.clone();
            let vt = self.video_tools.clone();
            thread::Builder::new()
                .name(format!("lumeview-thumb-{idx}"))
                .spawn(move || loop {
                    let path = {
                        let (lock, cv) = &*tq;
                        let mut guard = lock.lock();
                        loop {
                            if guard.shutdown {
                                return;
                            }
                            // LIFO so the most recently scrolled-to visible thumbnails render first.
                            if let Some(p) = guard.paths.pop_back() {
                                break p;
                            }
                            cv.wait(&mut guard);
                        }
                    };
                    let img = if let Some(hit) = load_cached_thumb(&path, 128) {
                        Some(hit)
                    } else {
                        let decoded = if is_supported_video(&path) {
                            let tools = vt.lock().clone();
                            match tools {
                                Some(tools) => decode_video_thumbnail(&path, 128, &tools).ok(),
                                None => None,
                            }
                        } else {
                            decode_thumbnail(&path, 128).ok()
                        };
                        if let Some(ref ri) = decoded {
                            store_cached_thumb(&path, 128, ri);
                        }
                        decoded
                    };
                    dt.lock().push(ThumbLoadResult { path, image: img });
                })
                .ok();
        }
    }

    pub fn video_tools(&self) -> Option<VideoTools> {
        self.video_tools.lock().clone()
    }

    pub fn set_video_tools(&mut self, tools: Option<VideoTools>) {
        let has_tools = tools.is_some();
        *self.video_tools.lock() = tools;
        if has_tools {
            self.failed_thumbs.retain(|p| !is_supported_video(p));
        }
    }

    pub fn set_max_cache_mb(&mut self, max_cache_mb: usize) {
        self.max_bytes = max_cache_mb.max(64) * 1024 * 1024;
    }

    pub fn is_cached_animated(&self, path: &Path) -> bool {
        self.entries.get(path).is_some_and(|d| d.meta.is_animated)
    }

    pub fn bump_generation(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn get(&mut self, path: &Path) -> Option<DecodedImage> {
        if let Some(img) = self.entries.get(path).cloned() {
            self.touch_lru(path);
            return Some(img);
        }
        None
    }

    /// Reads a cached decoded image without mutating LRU order (avoids per-frame `VecDeque::retain` during drags).
    pub fn peek(&self, path: &Path) -> Option<DecodedImage> {
        self.entries.get(path).cloned()
    }

    pub fn get_thumb(&self, path: &Path) -> Option<Arc<RenderImage>> {
        self.thumbnails.get(path).cloned()
    }

    pub fn cache_usage_mb(&self) -> f32 {
        self.current_bytes as f32 / (1024.0 * 1024.0)
    }

    pub fn cached_count(&self) -> usize {
        self.entries.len()
    }

    pub fn request_full(&mut self, path: &Path, priority: u8, generation: u64) {
        if is_supported_video(path) {
            return;
        }
        if self.entries.contains_key(path) {
            self.touch_lru(path);
            return;
        }
        if self.in_flight_full.contains(path) {
            // Promote priority if it's already queued.
            let mut q = self.full_queue.0.lock();
            if let Some(t) = q.tasks.iter_mut().find(|t| t.path == path) {
                t.priority = t.priority.min(priority);
                t.generation = generation;
            }
            return;
        }
        self.in_flight_full.insert(path.to_path_buf());
        let (lock, cv) = &*self.full_queue;
        let mut q = lock.lock();
        q.tasks.push(FullTask {
            path: path.to_path_buf(),
            priority,
            generation,
        });
        cv.notify_one();
    }

    pub fn request_thumb(&mut self, path: &Path) {
        self.request_thumb_inner(path);
    }

    /// Queues a thumbnail strictly on the background pool without ever resizing full-res images on the UI thread.
    pub fn request_thumb_async_only(&mut self, path: &Path) {
        self.request_thumb_inner(path);
    }

    fn request_thumb_inner(&mut self, path: &Path) {
        if self.thumbnails.contains_key(path)
            || self.failed_thumbs.contains(path)
            || self.in_flight_thumb.contains(path)
        {
            return;
        }
        if is_supported_video(path) && self.video_tools.lock().is_none() {
            self.failed_thumbs.insert(path.to_path_buf());
            return;
        }
        self.ensure_thumb_workers();
        self.in_flight_thumb.insert(path.to_path_buf());
        let (lock, cv) = &*self.thumb_queue;
        let mut q = lock.lock();
        q.paths.push_back(path.to_path_buf());
        // Bound stale backlog during fast scrolling over thousands of photos.
        while q.paths.len() > MAX_THUMB_QUEUE {
            if let Some(stale) = q.paths.pop_front() {
                q.dropped.push(stale);
            }
        }
        cv.notify_one();
    }

    pub fn remove_path(&mut self, path: &Path) -> Vec<Arc<RenderImage>> {
        let mut candidates = Vec::new();
        if let Some(old) = self.entries.remove(path) {
            self.current_bytes = self.current_bytes.saturating_sub(old.byte_size);
            candidates.push(old.render_image);
        }
        self.lru_order.retain(|p| p != path);
        self.thumbnails
            .remove(path)
            .into_iter()
            .for_each(|t| candidates.push(t));
        self.failed_thumbs.remove(path);
        self.thumb_order.retain(|p| p != path);
        candidates
            .into_iter()
            .filter(|img| !Self::is_still_retained(&self.entries, &self.thumbnails, img))
            .collect()
    }

    pub fn clear_pending_prefetch(&mut self) {
        let mut q = self.full_queue.0.lock();
        let mut kept = Vec::with_capacity(q.tasks.len());
        let mut dropped = Vec::new();
        for t in q.tasks.drain(..) {
            if t.priority == 0 {
                kept.push(t);
            } else {
                dropped.push(t.path);
            }
        }
        for p in dropped {
            if !q.executing_full.contains(&p) && !kept.iter().any(|t| t.path == p) {
                self.in_flight_full.remove(&p);
            }
        }
        q.tasks = kept;
    }

    /// Drains completed decodes while protecting all paths in `pinned` from LRU eviction.
    ///
    /// Only returns `Arc<RenderImage>` handles that are no longer retained by `self.entries`
    /// or `self.thumbnails`, so callers can safely pass them to `cx.drop_image`.
    pub fn drain_completed_pinned(
        &mut self,
        pinned: &[&Path],
    ) -> (bool, Vec<Arc<RenderImage>>, Option<(PathBuf, String)>) {
        let full_batch: Vec<FullLoadResult> = {
            let mut lock = self.done_full.lock();
            std::mem::take(&mut *lock)
        };
        let thumb_batch: Vec<ThumbLoadResult> = {
            let mut lock = self.done_thumb.lock();
            std::mem::take(&mut *lock)
        };
        let dropped_thumbs: Vec<PathBuf> = {
            let mut q = self.thumb_queue.0.lock();
            std::mem::take(&mut q.dropped)
        };
        for p in dropped_thumbs {
            self.in_flight_thumb.remove(&p);
        }

        let mut updated = false;
        let mut evicted_candidates = Vec::new();
        let mut error: Option<(PathBuf, String)> = None;

        for item in full_batch {
            self.in_flight_full.remove(&item.path);
            match item.result {
                Ok(decoded) => {
                    updated = true;
                    let sz = decoded.byte_size;
                    // Reuse worker-derived thumbnail with zero UI-thread resize or disk I/O.
                    if !self.thumbnails.contains_key(&item.path) {
                        if let Some(timg) = item.thumb {
                            self.thumbnails.insert(item.path.clone(), timg);
                            self.thumb_order.retain(|p| p != &item.path);
                            self.thumb_order.push_back(item.path.clone());
                        }
                    }
                    if let Some(prev) = self.entries.insert(item.path.clone(), decoded) {
                        self.current_bytes = self.current_bytes.saturating_sub(prev.byte_size);
                        evicted_candidates.push(prev.render_image);
                    }
                    self.current_bytes = self.current_bytes.saturating_add(sz);
                    self.touch_lru(&item.path);
                }
                Err(msg) if msg == "__stale__" => {}
                Err(msg) => {
                    if pinned.iter().any(|p| *p == item.path.as_path()) {
                        error = Some((item.path, msg));
                        updated = true;
                    }
                }
            }
        }

        while self.current_bytes > self.max_bytes && self.lru_order.len() > 1 {
            let candidate = self
                .lru_order
                .iter()
                .find(|p| !pinned.iter().any(|pin| *pin == p.as_path()))
                .cloned();
            let Some(victim) = candidate else {
                break;
            };
            self.lru_order.retain(|p| p != &victim);
            if let Some(old) = self.entries.remove(&victim) {
                self.current_bytes = self.current_bytes.saturating_sub(old.byte_size);
                evicted_candidates.push(old.render_image);
            }
        }

        for item in thumb_batch {
            self.in_flight_thumb.remove(&item.path);
            if let Some(img) = item.image {
                updated = true;
                self.failed_thumbs.remove(&item.path);
                if let Some(prev) = self.thumbnails.insert(item.path.clone(), img) {
                    evicted_candidates.push(prev);
                }
                self.thumb_order.retain(|p| p != &item.path);
                self.thumb_order.push_back(item.path);
            } else {
                self.failed_thumbs.insert(item.path);
            }
        }

        while self.thumb_order.len() > self.max_thumbs {
            if let Some(victim) = self.thumb_order.pop_front() {
                if let Some(old) = self.thumbnails.remove(&victim) {
                    evicted_candidates.push(old);
                }
            }
        }

        let evicted = evicted_candidates
            .into_iter()
            .filter(|img| !Self::is_still_retained(&self.entries, &self.thumbnails, img))
            .collect();

        (updated, evicted, error)
    }

    fn is_still_retained(
        entries: &HashMap<PathBuf, DecodedImage>,
        thumbnails: &HashMap<PathBuf, Arc<RenderImage>>,
        img: &Arc<RenderImage>,
    ) -> bool {
        entries.values().any(|e| Arc::ptr_eq(&e.render_image, img))
            || thumbnails.values().any(|t| Arc::ptr_eq(t, img))
    }

    pub fn has_in_flight(&self) -> bool {
        !self.in_flight_full.is_empty() || !self.in_flight_thumb.is_empty()
    }

    pub fn has_pending_done(&self) -> bool {
        !self.done_full.lock().is_empty() || !self.done_thumb.lock().is_empty()
    }

    fn touch_lru(&mut self, path: &Path) {
        self.lru_order.retain(|p| p != path);
        self.lru_order.push_back(path.to_path_buf());
    }
}

impl Drop for ImageCacheManager {
    fn drop(&mut self) {
        {
            let (lock, cv) = &*self.full_queue;
            lock.lock().shutdown = true;
            cv.notify_all();
        }
        {
            let (lock, cv) = &*self.thumb_queue;
            lock.lock().shutdown = true;
            cv.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_pending_prefetch_releases_dropped_in_flight_paths() {
        let mut cache = ImageCacheManager::new_with_video(64, None);
        let active = PathBuf::from("nonexistent_active.png");
        let prefetch = PathBuf::from("nonexistent_prefetch.png");
        // Seed queue directly with shutdown paused state avoided: insert under lock before workers spin.
        {
            let mut q = cache.full_queue.0.lock();
            q.tasks.push(FullTask {
                path: active.clone(),
                priority: 0,
                generation: 1,
            });
            q.tasks.push(FullTask {
                path: prefetch.clone(),
                priority: 1,
                generation: 1,
            });
        }
        cache.in_flight_full.insert(active.clone());
        cache.in_flight_full.insert(prefetch.clone());

        cache.clear_pending_prefetch();

        assert!(cache.in_flight_full.contains(&active));
        assert!(!cache.in_flight_full.contains(&prefetch));
    }
}
