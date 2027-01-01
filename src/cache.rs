use crate::decoder::{
    DecodedImage, MAX_DISPLAY_DIM, decode_full_with_max_dim, decode_thumbnail,
    thumbnail_from_decoded,
};
use crate::folder::is_supported_video;
use crate::thumb_cache::{has_cached_thumb, load_cached_thumb, store_cached_thumb};
use crate::video::{VideoTools, decode_video_thumbnail, find_video_tools};
use gpui::RenderImage;
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::thread;

#[derive(Clone, Debug)]
struct FullTask {
    path: PathBuf,
    priority: u8, // 0 = active image, 1+ = prefetch
    generation: u64,
    max_dim: u32,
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
    pub cache_only: bool,
}

struct FullQueue {
    tasks: Vec<FullTask>,
    /// Tracks every concurrently executing task's `max_dim` per path so Stage-1 and Stage-2
    /// decodes on the same file are reference-counted accurately.
    executing_full: HashMap<PathBuf, Vec<u32>>,
    /// Number of currently running active/priority-0 decodes (single view or compare mode).
    executing_active: usize,
    /// Number of currently running background prefetch decodes (`priority > 0`).
    /// Capped at 1 so rapid switching never piles up 4–6 contended 33MP decodes in RAM/DRAM.
    executing_prefetch: usize,
    active_target: Option<PathBuf>,
    shutdown: bool,
}

fn push_executing(q: &mut FullQueue, path: PathBuf, max_dim: u32) {
    q.executing_full.entry(path).or_default().push(max_dim);
}

fn remove_executing(q: &mut FullQueue, path: &Path, max_dim: u32) {
    if let Some(dims) = q.executing_full.get_mut(path) {
        if let Some(pos) = dims.iter().position(|&d| d == max_dim) {
            dims.swap_remove(pos);
        } else {
            dims.pop();
        }
        if dims.is_empty() {
            q.executing_full.remove(path);
        }
    }
}

fn max_remaining_dim(q: &FullQueue, path: &Path) -> Option<u32> {
    let exec_max = q
        .executing_full
        .get(path)
        .and_then(|v| v.iter().copied().max());
    let queued_max = q
        .tasks
        .iter()
        .filter(|t| t.path.as_path() == path)
        .map(|t| t.max_dim)
        .max();
    match (exec_max, queued_max) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    }
}

const MAX_THUMB_QUEUE: usize = 96;

struct ThumbTask {
    path: PathBuf,
    cache_only: bool,
}

struct ThumbQueue {
    paths: VecDeque<ThumbTask>,
    dropped: Vec<PathBuf>,
    shutdown: bool,
}

/// Memory-bounded LRU cache for decoded images + priority background decode & thumbnail pools.
pub struct ImageCacheManager {
    max_bytes: usize,
    entries: HashMap<PathBuf, DecodedImage>,
    lru_stamps: HashMap<PathBuf, u64>,
    lru_clock: u64,
    current_bytes: usize,
    in_flight_full: HashMap<PathBuf, u32>,

    thumbnails: HashMap<PathBuf, Arc<RenderImage>>,
    failed_thumbs: HashSet<PathBuf>,
    thumb_order: VecDeque<PathBuf>,
    in_flight_thumb: HashSet<PathBuf>,
    max_thumbs: usize,

    generation: Arc<AtomicU64>,
    derive_thumbs: Arc<AtomicBool>,
    active_full_count: Arc<AtomicUsize>,
    thumb_workers_started: bool,
    full_queue: Arc<(Mutex<FullQueue>, Condvar, Condvar)>,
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
        let active_full_count = Arc::new(AtomicUsize::new(0));
        let full_queue = Arc::new((
            Mutex::new(FullQueue {
                tasks: Vec::new(),
                executing_full: HashMap::new(),
                executing_active: 0,
                executing_prefetch: 0,
                active_target: None,
                shutdown: false,
            }),
            Condvar::new(),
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
        // Reserve dedicated express lane worker(s) exclusively for active (priority 0) decodes
        // so background prefetch tasks can NEVER starve the photo the user is currently viewing.
        let express_workers = if full_workers >= 3 { 2 } else { 1 };

        for idx in 0..full_workers {
            let fq = full_queue.clone();
            let tq_wake = thumb_queue.clone();
            let gen_ctr = generation.clone();
            let derive_flag = derive_thumbs.clone();
            let active_full = active_full_count.clone();
            let df = done_full.clone();
            let dt = done_thumb.clone();
            let is_express = idx < express_workers;
            thread::Builder::new()
                .name(format!("lumeview-decode-{idx}"))
                .spawn(move || {
                    loop {
                        let (task, is_active_target, counted_as_active) = {
                            let (lock, cv_express, cv_normal) = &*fq;
                            let my_cv = if is_express { cv_express } else { cv_normal };
                            let mut guard = lock.lock();
                            loop {
                                if guard.shutdown {
                                    return;
                                }
                                let active = guard.active_target.as_deref();
                                let allow_prefetch = !is_express
                                    && guard.executing_active == 0
                                    && guard.executing_prefetch == 0;
                                let best_idx = guard
                                    .tasks
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, t)| {
                                        let is_prio0 =
                                            t.priority == 0 || active == Some(t.path.as_path());
                                        if is_express {
                                            is_prio0
                                        } else {
                                            is_prio0 || allow_prefetch
                                        }
                                    })
                                    .min_by_key(|(_, t)| {
                                        let is_cur = active == Some(t.path.as_path());
                                        (!is_cur, t.priority, std::cmp::Reverse(t.generation))
                                    })
                                    .map(|(i, _)| i);
                                if let Some(best_idx) = best_idx {
                                    let task = guard.tasks.swap_remove(best_idx);
                                    let is_cur =
                                        guard.active_target.as_deref() == Some(task.path.as_path());
                                    let counted_active = is_cur || task.priority == 0;
                                    if counted_active {
                                        guard.executing_active += 1;
                                        active_full.fetch_add(1, Ordering::Release);
                                    } else {
                                        guard.executing_prefetch += 1;
                                    }
                                    push_executing(&mut guard, task.path.clone(), task.max_dim);
                                    break (task, is_cur, counted_active);
                                }
                                my_cv.wait(&mut guard);
                            }
                        };

                        // Skip superseded tasks immediately once a newer generation has started,
                        // while NEVER dropping the current active target.
                        let cur_gen = gen_ctr.load(Ordering::Relaxed);
                        let still_active = is_active_target
                            || fq.0.lock().active_target.as_deref() == Some(task.path.as_path());
                        if !still_active && task.generation < cur_gen {
                            // Remove from `executing_full` BEFORE pushing to `done_full` so
                            // `drain_completed_pinned` can never observe a finished item as still running.
                            {
                                let (lock, cv_express, cv_normal) = &*fq;
                                let mut guard = lock.lock();
                                let wake_thumbs = if counted_as_active {
                                    guard.executing_active =
                                        guard.executing_active.saturating_sub(1);
                                    active_full.fetch_sub(1, Ordering::AcqRel) == 1
                                } else {
                                    guard.executing_prefetch =
                                        guard.executing_prefetch.saturating_sub(1);
                                    false
                                };
                                remove_executing(&mut guard, &task.path, task.max_dim);
                                if !guard.tasks.is_empty() {
                                    let active_path = guard.active_target.as_deref();
                                    if guard.tasks.iter().any(|t| {
                                        t.priority == 0 || active_path == Some(t.path.as_path())
                                    }) {
                                        cv_express.notify_all();
                                        cv_normal.notify_one();
                                    } else if guard.executing_active == 0
                                        && guard.executing_prefetch == 0
                                    {
                                        cv_normal.notify_one();
                                    }
                                }
                                if wake_thumbs {
                                    drop(guard);
                                    let _tguard = tq_wake.0.lock();
                                    tq_wake.1.notify_all();
                                }
                            }
                            df.lock().push(FullLoadResult {
                                path: task.path.clone(),
                                result: Err("__stale__".to_string()),
                                thumb: None,
                            });
                            continue;
                        }

                        let res = decode_full_with_max_dim(&task.path, task.max_dim)
                            .map_err(|e| format!("{e:#}"));
                        // Deliver decoded full image to the UI thread IMMEDIATELY before any
                        // optional thumbnail resize/disk write (cuts 15-40ms latency on 33-60MP photos).
                        let decoded_for_thumb = if derive_flag.load(Ordering::Relaxed) {
                            res.as_ref().ok().cloned()
                        } else {
                            None
                        };
                        {
                            let (lock, cv_express, cv_normal) = &*fq;
                            let mut guard = lock.lock();
                            let wake_thumbs = if counted_as_active {
                                guard.executing_active = guard.executing_active.saturating_sub(1);
                                active_full.fetch_sub(1, Ordering::AcqRel) == 1
                            } else {
                                guard.executing_prefetch =
                                    guard.executing_prefetch.saturating_sub(1);
                                false
                            };
                            remove_executing(&mut guard, &task.path, task.max_dim);
                            if !guard.tasks.is_empty() {
                                let active_path = guard.active_target.as_deref();
                                if guard.tasks.iter().any(|t| {
                                    t.priority == 0 || active_path == Some(t.path.as_path())
                                }) {
                                    cv_express.notify_all();
                                    cv_normal.notify_one();
                                } else if guard.executing_active == 0
                                    && guard.executing_prefetch == 0
                                {
                                    cv_normal.notify_one();
                                }
                            }
                            if wake_thumbs {
                                drop(guard);
                                let _tguard = tq_wake.0.lock();
                                tq_wake.1.notify_all();
                            }
                        }
                        df.lock().push(FullLoadResult {
                            path: task.path.clone(),
                            result: res,
                            thumb: None,
                        });

                        // Only derive thumbnails on decode workers when no further full-image decode is queued,
                        // so rapid browsing never blocks full-res workers on 33–60MP thumbnail downscaling.
                        if let Some(decoded) = decoded_for_thumb {
                            let queue_idle = fq.0.lock().tasks.is_empty();
                            if queue_idle
                                && !has_cached_thumb(&task.path, 128)
                                && let Some(timg) = thumbnail_from_decoded(&decoded, 128)
                            {
                                store_cached_thumb(&task.path, 128, &timg);
                                dt.lock().push(ThumbLoadResult {
                                    path: task.path,
                                    image: Some(timg),
                                    cache_only: false,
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
            lru_stamps: HashMap::new(),
            lru_clock: 0,
            current_bytes: 0,
            in_flight_full: HashMap::new(),
            thumbnails: HashMap::new(),
            failed_thumbs: HashSet::new(),
            thumb_order: VecDeque::new(),
            in_flight_thumb: HashSet::new(),
            max_thumbs: 320,
            generation,
            derive_thumbs,
            active_full_count,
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
            .map(|n| (n.get() / 2).clamp(2, 3))
            .unwrap_or(2);
        for idx in 0..thumb_workers {
            let tq = self.thumb_queue.clone();
            let dt = self.done_thumb.clone();
            let vt = self.video_tools.clone();
            let active_full = self.active_full_count.clone();
            thread::Builder::new()
                .name(format!("lumeview-thumb-{idx}"))
                .spawn(move || {
                    loop {
                        let task = {
                            let (lock, cv) = &*tq;
                            let mut guard = lock.lock();
                            loop {
                                if guard.shutdown {
                                    return;
                                }
                                // Keep worker 0 always responsive so the filmstrip never stalls during
                                // rapid switching; secondary thumb workers yield while a full-res active
                                // photo is decoding so it gets uncontended CPU/I/O bandwidth.
                                let active_busy =
                                    idx > 0 && active_full.load(Ordering::Acquire) > 0;
                                let can_pop = !active_busy
                                    || guard.paths.back().is_some_and(|t| t.cache_only);
                                // LIFO so the most recently scrolled-to visible thumbnails render first.
                                if can_pop && let Some(t) = guard.paths.pop_back() {
                                    break t;
                                }
                                cv.wait(&mut guard);
                            }
                        };
                        let img = if let Some(hit) = load_cached_thumb(&task.path, 128) {
                            Some(hit)
                        } else if task.cache_only {
                            None
                        } else {
                            let decoded = if is_supported_video(&task.path) {
                                let tools = vt.lock().clone();
                                match tools {
                                    Some(tools) => {
                                        decode_video_thumbnail(&task.path, 128, &tools).ok()
                                    }
                                    None => None,
                                }
                            } else {
                                decode_thumbnail(&task.path, 128).ok()
                            };
                            if let Some(ref ri) = decoded {
                                store_cached_thumb(&task.path, 128, ri);
                            }
                            decoded
                        };
                        dt.lock().push(ThumbLoadResult {
                            path: task.path,
                            image: img,
                            cache_only: task.cache_only,
                        });
                    }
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

    pub fn current_generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    pub fn set_active_target(&mut self, path: Option<&Path>) {
        let (lock, cv_express, _) = &*self.full_queue;
        let mut q = lock.lock();
        q.active_target = path.map(Path::to_path_buf);
        if let Some(target) = path
            && q.tasks.iter().any(|t| t.path.as_path() == target)
        {
            cv_express.notify_one();
        }
    }

    pub fn is_full_in_flight(&self, path: &Path) -> bool {
        self.in_flight_full.contains_key(path)
    }

    pub fn is_full_in_flight_at_least(&self, path: &Path, min_dim: u32) -> bool {
        self.in_flight_full.get(path).copied().unwrap_or(0) >= min_dim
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

    /// Lightweight per-frame lookup returning only `Arc<RenderImage>` and logical dimensions,
    /// avoiding cloning `ImageMetadata` strings, EXIF fields, and histogram arrays during scrolling.
    pub fn peek_render_dims(&self, path: &Path) -> Option<(Arc<RenderImage>, u32, u32)> {
        self.entries.get(path).map(|d| {
            (
                Arc::clone(&d.render_image),
                d.logical_width.max(1),
                d.logical_height.max(1),
            )
        })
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
        self.request_full_with_dim(path, priority, generation, MAX_DISPLAY_DIM);
    }

    pub fn request_full_with_dim(
        &mut self,
        path: &Path,
        priority: u8,
        generation: u64,
        max_dim: u32,
    ) {
        if is_supported_video(path) {
            return;
        }
        let target_dim = max_dim.clamp(256, MAX_DISPLAY_DIM);
        if let Some(existing) = self.entries.get(path)
            && (!existing.is_progressive_proxy || existing.width.max(existing.height) >= target_dim)
        {
            self.touch_lru(path);
            return;
        }
        if let Some(&cur_dim) = self.in_flight_full.get(path) {
            let (lock, cv_express, cv_normal) = &*self.full_queue;
            let mut q = lock.lock();
            if let Some(t) = q.tasks.iter_mut().find(|t| t.path == path) {
                let prev_prio = t.priority;
                let prev_dim = t.max_dim;
                t.priority = t.priority.min(priority);
                t.generation = generation;
                if target_dim > t.max_dim {
                    t.max_dim = target_dim;
                }
                if target_dim > cur_dim {
                    self.in_flight_full.insert(path.to_path_buf(), target_dim);
                }
                if priority == 0 && (prev_prio > 0 || target_dim > prev_dim) {
                    cv_express.notify_all();
                } else if target_dim > prev_dim {
                    cv_normal.notify_one();
                }
                return;
            }
            if cur_dim >= target_dim {
                return;
            }
            // Stage-1 proxy is currently decoding on a worker, but user just zoomed in:
            // enqueue a Stage-2 full-resolution follow-up task.
            self.in_flight_full.insert(path.to_path_buf(), target_dim);
            q.tasks.push(FullTask {
                path: path.to_path_buf(),
                priority,
                generation,
                max_dim: target_dim,
            });
            if priority == 0 {
                cv_express.notify_all();
                cv_normal.notify_one();
            } else {
                cv_normal.notify_one();
            }
            return;
        }
        self.in_flight_full.insert(path.to_path_buf(), target_dim);
        let (lock, cv_express, cv_normal) = &*self.full_queue;
        let mut q = lock.lock();
        q.tasks.push(FullTask {
            path: path.to_path_buf(),
            priority,
            generation,
            max_dim: target_dim,
        });
        if priority == 0 {
            cv_express.notify_all();
            cv_normal.notify_one();
        } else {
            cv_normal.notify_one();
        }
    }

    pub fn request_thumb(&mut self, path: &Path) {
        self.request_thumb_inner(path, false, false);
    }

    /// Requests a thumbnail at the top of the LIFO thumb stack (moving it there if queued).
    pub fn request_thumb_priority(&mut self, path: &Path) {
        self.request_thumb_inner(path, true, false);
    }

    /// In minimal mode (no batch filmstrip scanning), opportunistically loads a thumbnail
    /// strictly when a disk-cached QOI entry already exists — probed asynchronously on the
    /// thumb worker pool so the UI thread never calls `fs::metadata` / `.is_file()`.
    pub fn request_cached_thumb_only(&mut self, path: &Path) {
        if is_supported_video(path)
            || self.thumbnails.contains_key(path)
            || self.failed_thumbs.contains(path)
            || self.in_flight_thumb.contains(path)
        {
            return;
        }
        self.request_thumb_inner(path, true, true);
    }

    /// Queues a thumbnail strictly on the background pool without ever resizing full-res images on the UI thread.
    pub fn request_thumb_async_only(&mut self, path: &Path) {
        self.request_thumb_inner(path, false, false);
    }

    fn request_thumb_inner(&mut self, path: &Path, high_priority: bool, cache_only: bool) {
        if self.thumbnails.contains_key(path) || self.failed_thumbs.contains(path) {
            return;
        }
        if self.in_flight_thumb.contains(path) {
            let (lock, cv) = &*self.thumb_queue;
            let mut q = lock.lock();
            if let Some(pos) = q.paths.iter().position(|t| t.path.as_path() == path) {
                let mut need_notify = false;
                if !cache_only && q.paths[pos].cache_only {
                    q.paths[pos].cache_only = false;
                    need_notify = true;
                }
                if high_priority && let Some(item) = q.paths.remove(pos) {
                    q.paths.push_back(item);
                    need_notify = true;
                }
                if need_notify {
                    cv.notify_one();
                }
            }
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
        q.paths.push_back(ThumbTask {
            path: path.to_path_buf(),
            cache_only,
        });
        // Bound stale backlog during fast scrolling over thousands of photos.
        while q.paths.len() > MAX_THUMB_QUEUE {
            if let Some(stale) = q.paths.pop_front() {
                q.dropped.push(stale.path);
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
        self.lru_stamps.remove(path);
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

    /// Drops all queued background thumbnail tasks so returning to single-image mode
    /// gets 100% uncontended CPU/L3/disk bandwidth.
    pub fn clear_pending_thumbs(&mut self) {
        let mut q = self.thumb_queue.0.lock();
        for task in q.paths.drain(..) {
            self.in_flight_thumb.remove(&task.path);
        }
        q.dropped.clear();
    }

    /// Drops ALL queued (not yet executing) full-image decode tasks, including stale
    /// priority-0 tasks left over from multi-page reading modes.
    pub fn clear_all_pending_full(&mut self) {
        let mut q = self.full_queue.0.lock();
        let dropped: Vec<PathBuf> = q.tasks.drain(..).map(|t| t.path).collect();
        for p in dropped {
            match max_remaining_dim(&q, &p) {
                Some(dim) => {
                    self.in_flight_full.insert(p, dim);
                }
                None => {
                    self.in_flight_full.remove(&p);
                }
            }
        }
    }

    pub fn clear_pending_prefetch(&mut self) {
        let mut q = self.full_queue.0.lock();
        let active = q.active_target.clone();
        let mut kept = Vec::with_capacity(1);
        let mut dropped = Vec::new();
        for t in q.tasks.drain(..) {
            let keep = match active.as_deref() {
                Some(target) => t.path.as_path() == target,
                None => t.priority == 0,
            };
            if keep {
                kept.push(t);
            } else {
                dropped.push(t.path);
            }
        }
        q.tasks = kept;
        for p in dropped {
            match max_remaining_dim(&q, &p) {
                Some(dim) => {
                    self.in_flight_full.insert(p, dim);
                }
                None => {
                    self.in_flight_full.remove(&p);
                }
            }
        }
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
            let remaining_dim = {
                let q = self.full_queue.0.lock();
                max_remaining_dim(&q, &item.path)
            };
            match remaining_dim {
                Some(dim) => {
                    self.in_flight_full.insert(item.path.clone(), dim);
                }
                None => {
                    self.in_flight_full.remove(&item.path);
                }
            }
            match item.result {
                Ok(decoded) => {
                    // Never downgrade an already-cached full-res entry or larger proxy with a smaller one.
                    let keep_existing_full = self.entries.get(&item.path).is_some_and(|prev| {
                        (!prev.is_progressive_proxy && decoded.is_progressive_proxy)
                            || (prev.is_progressive_proxy
                                && decoded.is_progressive_proxy
                                && prev.width.max(prev.height) > decoded.width.max(decoded.height))
                    });
                    if keep_existing_full {
                        evicted_candidates.push(decoded.render_image);
                        continue;
                    }
                    updated = true;
                    let sz = decoded.byte_size;
                    // Reuse worker-derived thumbnail with zero UI-thread resize or disk I/O.
                    if !self.thumbnails.contains_key(&item.path)
                        && let Some(timg) = item.thumb
                    {
                        self.thumbnails.insert(item.path.clone(), timg);
                        self.thumb_order.retain(|p| p != &item.path);
                        self.thumb_order.push_back(item.path.clone());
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
                    if pinned.contains(&item.path.as_path()) {
                        error = Some((item.path, msg));
                        updated = true;
                    }
                }
            }
        }

        while self.current_bytes > self.max_bytes && self.lru_stamps.len() > 1 {
            let candidate = self
                .lru_stamps
                .iter()
                .filter(|(p, _)| !pinned.contains(&p.as_path()))
                .min_by_key(|(_, stamp)| **stamp)
                .map(|(p, _)| p.clone());
            let Some(victim) = candidate else {
                break;
            };
            self.lru_stamps.remove(&victim);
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
            } else if !item.cache_only {
                self.failed_thumbs.insert(item.path);
            }
        }

        while self.thumb_order.len() > self.max_thumbs {
            if let Some(victim) = self.thumb_order.pop_front()
                && let Some(old) = self.thumbnails.remove(&victim)
            {
                evicted_candidates.push(old);
            }
        }

        let evicted = if evicted_candidates.is_empty() {
            Vec::new()
        } else {
            evicted_candidates
                .into_iter()
                .filter(|img| {
                    Arc::strong_count(img) == 1
                        || !Self::is_still_retained(&self.entries, &self.thumbnails, img)
                })
                .collect()
        };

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
        self.lru_clock = self.lru_clock.wrapping_add(1);
        let stamp = self.lru_clock;
        if let Some(slot) = self.lru_stamps.get_mut(path) {
            *slot = stamp;
        } else {
            self.lru_stamps.insert(path.to_path_buf(), stamp);
        }
    }
}

impl Drop for ImageCacheManager {
    fn drop(&mut self) {
        {
            let (lock, cv_express, cv_normal) = &*self.full_queue;
            lock.lock().shutdown = true;
            cv_express.notify_all();
            cv_normal.notify_all();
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
        let stale_active = PathBuf::from("nonexistent_stale_active.png");
        let active = PathBuf::from("nonexistent_active.png");
        let prefetch = PathBuf::from("nonexistent_prefetch.png");
        // Seed queue directly under lock before workers spin.
        {
            let mut q = cache.full_queue.0.lock();
            q.active_target = Some(active.clone());
            q.tasks.push(FullTask {
                path: stale_active.clone(),
                priority: 0,
                generation: 1,
                max_dim: MAX_DISPLAY_DIM,
            });
            q.tasks.push(FullTask {
                path: active.clone(),
                priority: 0,
                generation: 2,
                max_dim: MAX_DISPLAY_DIM,
            });
            q.tasks.push(FullTask {
                path: prefetch.clone(),
                priority: 1,
                generation: 2,
                max_dim: MAX_DISPLAY_DIM,
            });
        }
        cache
            .in_flight_full
            .insert(stale_active.clone(), MAX_DISPLAY_DIM);
        cache.in_flight_full.insert(active.clone(), MAX_DISPLAY_DIM);
        cache
            .in_flight_full
            .insert(prefetch.clone(), MAX_DISPLAY_DIM);

        cache.clear_pending_prefetch();

        assert!(cache.in_flight_full.contains_key(&active));
        assert!(!cache.in_flight_full.contains_key(&stale_active));
        assert!(!cache.in_flight_full.contains_key(&prefetch));
    }

    #[test]
    fn executing_full_refcount_tracks_concurrent_stage_dims() {
        let mut cache = ImageCacheManager::new_with_video(64, None);
        let p = PathBuf::from("concurrent_photo.jpg");
        {
            let mut q = cache.full_queue.0.lock();
            push_executing(&mut q, p.clone(), 2560);
            push_executing(&mut q, p.clone(), MAX_DISPLAY_DIM);
            assert_eq!(max_remaining_dim(&q, &p), Some(MAX_DISPLAY_DIM));

            // Stage-2 finishes first while Stage-1 is still running: must keep 2560 active.
            remove_executing(&mut q, &p, MAX_DISPLAY_DIM);
            assert_eq!(max_remaining_dim(&q, &p), Some(2560));

            // Stage-1 exits next: key must disappear cleanly.
            remove_executing(&mut q, &p, 2560);
            assert_eq!(max_remaining_dim(&q, &p), None);
            assert!(!q.executing_full.contains_key(&p));
        }

        // Prefetch dropped while a smaller Stage-1 decode executes must shrink `in_flight_full`.
        {
            let mut q = cache.full_queue.0.lock();
            q.active_target = None;
            push_executing(&mut q, p.clone(), 2560);
            q.tasks.push(FullTask {
                path: p.clone(),
                priority: 1,
                generation: 1,
                max_dim: MAX_DISPLAY_DIM,
            });
        }
        cache.in_flight_full.insert(p.clone(), MAX_DISPLAY_DIM);
        cache.clear_pending_prefetch();
        assert_eq!(cache.in_flight_full.get(&p).copied(), Some(2560));
    }

    #[test]
    fn request_thumb_priority_moves_queued_path_to_lifo_top() {
        let mut cache = ImageCacheManager::new_with_video(64, None);
        let target = PathBuf::from("lifo_target.jpg");
        let other = PathBuf::from("lifo_other.jpg");
        cache.thumb_workers_started = true; // Keep queue frozen for deterministic inspection.
        {
            let mut q = cache.thumb_queue.0.lock();
            q.paths.push_back(ThumbTask {
                path: target.clone(),
                cache_only: false,
            });
            q.paths.push_back(ThumbTask {
                path: other.clone(),
                cache_only: false,
            });
        }
        cache.in_flight_thumb.insert(target.clone());
        cache.in_flight_thumb.insert(other.clone());

        cache.request_thumb_priority(&target);
        let back = cache
            .thumb_queue
            .0
            .lock()
            .paths
            .back()
            .map(|t| t.path.clone());
        assert_eq!(back.as_ref(), Some(&target));
    }

    #[test]
    fn cache_only_thumb_miss_never_poisons_failed_thumbs_and_upgrades() {
        let mut cache = ImageCacheManager::new_with_video(64, None);
        let p = PathBuf::from("minimal_probe.jpg");
        cache.thumb_workers_started = true;

        cache.request_cached_thumb_only(&p);
        assert!(cache.thumb_queue.0.lock().paths[0].cache_only);

        // Calling full thumbnail request upgrades queued cache-only probe in place.
        cache.request_thumb_async_only(&p);
        assert!(!cache.thumb_queue.0.lock().paths[0].cache_only);

        // A cache-only miss drained from workers must not blacklist future Pro-mode decodes.
        cache.done_thumb.lock().push(ThumbLoadResult {
            path: p.clone(),
            image: None,
            cache_only: true,
        });
        let _ = cache.drain_completed_pinned(&[]);
        assert!(!cache.failed_thumbs.contains(&p));
        assert!(!cache.in_flight_thumb.contains(&p));
    }
}
