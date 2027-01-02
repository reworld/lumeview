use crate::decoder::{
    DecodedImage, MAX_DISPLAY_DIM, decode_full_with_max_dim, decode_thumbnail,
    decode_thumbnail_fast_only, thumbnail_from_decoded,
};
use crate::folder::{is_stream_url, is_supported_video};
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
    folder_epoch: u64,
    max_dim: u32,
}

#[derive(Clone)]
pub struct FullLoadResult {
    pub path: PathBuf,
    pub result: Result<DecodedImage, String>,
    pub folder_epoch: u64,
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
    /// Fresh / unprobed thumbnail requests (LIFO: pop_back = most recently visible).
    /// Checked for instant disk `.qoi` cache (<0.2ms) and embedded EXIF thumb (<1ms).
    paths: VecDeque<ThumbTask>,
    /// Requests that had neither `.qoi` cache nor fast embedded EXIF thumb and require a heavy
    /// full-image decode fallback. Strictly drained LIFO when `any_full_count == 0` so heavy
    /// thumbnail decodes NEVER contend with active or prefetched 33-60MP full-res photos!
    heavy_paths: VecDeque<PathBuf>,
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
    folder_epoch: Arc<AtomicU64>,
    derive_thumbs: Arc<AtomicBool>,
    active_full_count: Arc<AtomicUsize>,
    any_full_count: Arc<AtomicUsize>,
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
        let folder_epoch = Arc::new(AtomicU64::new(0));
        let derive_thumbs = Arc::new(AtomicBool::new(derive_thumbs_init));
        let active_full_count = Arc::new(AtomicUsize::new(0));
        let any_full_count = Arc::new(AtomicUsize::new(0));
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
                heavy_paths: VecDeque::new(),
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
            let folder_ctr = folder_epoch.clone();
            let derive_flag = derive_thumbs.clone();
            let active_full = active_full_count.clone();
            let any_full = any_full_count.clone();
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
                                    any_full.fetch_add(1, Ordering::Release);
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
                                let wake_active = if counted_as_active {
                                    guard.executing_active =
                                        guard.executing_active.saturating_sub(1);
                                    active_full.fetch_sub(1, Ordering::AcqRel) == 1
                                } else {
                                    guard.executing_prefetch =
                                        guard.executing_prefetch.saturating_sub(1);
                                    false
                                };
                                let wake_all_idle = any_full.fetch_sub(1, Ordering::AcqRel) == 1;
                                let wake_thumbs = wake_active || wake_all_idle;
                                remove_executing(&mut guard, &task.path, task.max_dim);
                                // Push to `done_full` while holding `fq` lock so `clear_all_pending_full`
                                // cannot observe `in_flight_full` empty before `done_full` receives the item.
                                df.lock().push(FullLoadResult {
                                    path: task.path.clone(),
                                    result: Err("__stale__".to_string()),
                                    folder_epoch: task.folder_epoch,
                                });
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
                            continue;
                        }

                        let raw_res = decode_full_with_max_dim(&task.path, task.max_dim)
                            .map_err(|e| format!("{e:#}"));
                        // Only discard already-decoded work when the user switched to a DIFFERENT
                        // folder (`folder_epoch` advanced). Never throw away valid same-folder
                        // neighbor prefetches whose per-image `generation` advanced while decoding!
                        let cur_folder = folder_ctr.load(Ordering::Relaxed);
                        let decoded_for_thumb = {
                            let (lock, cv_express, cv_normal) = &*fq;
                            let mut guard = lock.lock();
                            let is_cur_now =
                                guard.active_target.as_deref() == Some(task.path.as_path());
                            let wrong_folder = !is_cur_now && task.folder_epoch < cur_folder;
                            let final_res = if wrong_folder {
                                Err("__stale__".to_string())
                            } else {
                                raw_res
                            };
                            let thumb_src = if !wrong_folder && derive_flag.load(Ordering::Relaxed)
                            {
                                final_res.as_ref().ok().cloned()
                            } else {
                                None
                            };
                            let wake_active = if counted_as_active {
                                guard.executing_active = guard.executing_active.saturating_sub(1);
                                active_full.fetch_sub(1, Ordering::AcqRel) == 1
                            } else {
                                guard.executing_prefetch =
                                    guard.executing_prefetch.saturating_sub(1);
                                false
                            };
                            let wake_all_idle = any_full.fetch_sub(1, Ordering::AcqRel) == 1;
                            let wake_thumbs = wake_active || wake_all_idle;
                            remove_executing(&mut guard, &task.path, task.max_dim);
                            df.lock().push(FullLoadResult {
                                path: task.path.clone(),
                                result: final_res,
                                folder_epoch: task.folder_epoch,
                            });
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
                            thumb_src
                        };

                        // Derive the 128px filmstrip thumbnail directly from the already-decoded
                        // BGRA frame (~0.1ms via 4-tap sampling, zero disk re-read!) so viewed and
                        // prefetched photos populate the bottom strip immediately without needing a
                        // heavy full-res re-decode on thumb workers. Only write `.qoi` to disk when
                        // the full-decode queue is idle.
                        if let Some(decoded) = decoded_for_thumb
                            && let Some(timg) = thumbnail_from_decoded(&decoded, 128)
                        {
                            let queue_idle = fq.0.lock().tasks.is_empty();
                            if queue_idle && !has_cached_thumb(&task.path, 128) {
                                store_cached_thumb(&task.path, 128, &timg);
                            }
                            {
                                let mut tq_guard = tq_wake.0.lock();
                                tq_guard.heavy_paths.retain(|p| p != &task.path);
                            }
                            dt.lock().push(ThumbLoadResult {
                                path: task.path,
                                image: Some(timg),
                                cache_only: false,
                            });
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
            folder_epoch,
            derive_thumbs,
            active_full_count,
            any_full_count,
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
            let any_full = self.any_full_count.clone();
            thread::Builder::new()
                .name(format!("lumeview-thumb-{idx}"))
                .spawn(move || {
                    loop {
                        // `(task, is_heavy_retry)`
                        let (task, is_heavy_retry) = {
                            let (lock, cv) = &*tq;
                            let mut guard = lock.lock();
                            loop {
                                if guard.shutdown {
                                    return;
                                }
                                let active_busy = active_full.load(Ordering::Acquire) > 0;
                                let any_busy = any_full.load(Ordering::Acquire) > 0;

                                // Tier 1 (fast lane `paths`): worker 0 is ALWAYS awake to serve
                                // `<0.2ms` `.qoi` disk cache hits and `<1ms` embedded EXIF thumbs;
                                // secondary workers join once `active_full == 0`.
                                let can_pop_fast = idx == 0
                                    || !active_busy
                                    || guard.paths.back().is_some_and(|t| t.cache_only);
                                if can_pop_fast && let Some(t) = guard.paths.pop_back() {
                                    break (t, false);
                                }

                                // Tier 2 (heavy lane `heavy_paths`): full-image decode fallback
                                // runs strictly when NO active or prefetch full decode is running
                                // (`any_full == 0`), keeping 33-60MP decode_ms uncontended (<200ms)
                                // while bursting across all thumb workers as soon as full workers idle.
                                if !any_busy && let Some(p) = guard.heavy_paths.pop_back() {
                                    break (
                                        ThumbTask {
                                            path: p,
                                            cache_only: false,
                                        },
                                        true,
                                    );
                                }
                                cv.wait(&mut guard);
                            }
                        };

                        if !is_heavy_retry {
                            if let Some(hit) = load_cached_thumb(&task.path, 128) {
                                dt.lock().push(ThumbLoadResult {
                                    path: task.path,
                                    image: Some(hit),
                                    cache_only: task.cache_only,
                                });
                                continue;
                            }
                            if task.cache_only {
                                dt.lock().push(ThumbLoadResult {
                                    path: task.path,
                                    image: None,
                                    cache_only: true,
                                });
                                continue;
                            }
                            if !is_supported_video(&task.path)
                                && let Some(fast_img) = decode_thumbnail_fast_only(&task.path, 128)
                            {
                                store_cached_thumb(&task.path, 128, &fast_img);
                                dt.lock().push(ThumbLoadResult {
                                    path: task.path,
                                    image: Some(fast_img),
                                    cache_only: false,
                                });
                                continue;
                            }
                            // No `.qoi` cache and no fast embedded EXIF thumbnail -> requires a
                            // heavy full-image decode. Defer while any full-res decode is running!
                            if any_full.load(Ordering::Acquire) > 0 {
                                let (lock, _) = &*tq;
                                let mut guard = lock.lock();
                                if !guard.shutdown {
                                    guard.heavy_paths.push_back(task.path);
                                    while guard.heavy_paths.len() > MAX_THUMB_QUEUE {
                                        if let Some(stale) = guard.heavy_paths.pop_front() {
                                            guard.dropped.push(stale);
                                        }
                                    }
                                }
                                continue;
                            }
                        } else if any_full.load(Ordering::Acquire) > 0 {
                            // A new active/prefetch full-res decode started right after popping
                            // from `heavy_paths`; put it back at the LIFO top immediately.
                            let (lock, _) = &*tq;
                            let mut guard = lock.lock();
                            if !guard.shutdown {
                                guard.heavy_paths.push_back(task.path);
                            }
                            continue;
                        }

                        // Heavy fallback decode (runs only when `any_full == 0`, so zero contention).
                        let decoded = if let Some(hit) = load_cached_thumb(&task.path, 128) {
                            Some(hit)
                        } else if is_supported_video(&task.path) {
                            let tools = vt.lock().clone();
                            match tools {
                                Some(tools) => decode_video_thumbnail(&task.path, 128, &tools).ok(),
                                None => None,
                            }
                        } else {
                            decode_thumbnail(&task.path, 128).ok()
                        };
                        if let Some(ref ri) = decoded
                            && !has_cached_thumb(&task.path, 128)
                        {
                            store_cached_thumb(&task.path, 128, ri);
                        }
                        dt.lock().push(ThumbLoadResult {
                            path: task.path,
                            image: decoded,
                            cache_only: false,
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

    /// Immediately evicts LRU entries exceeding `self.max_bytes` (preserving `pinned`)
    /// and returns unretained `RenderImage`s so callers can drop GPU textures immediately.
    pub fn evict_to_budget(&mut self, pinned: &[&Path]) -> Vec<Arc<RenderImage>> {
        let mut evicted_candidates = Vec::new();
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
        evicted_candidates
            .into_iter()
            .filter(|img| {
                Arc::strong_count(img) == 1
                    || !Self::is_still_retained(&self.entries, &self.thumbnails, img)
            })
            .collect()
    }

    pub fn is_cached_animated(&self, path: &Path) -> bool {
        self.entries.get(path).is_some_and(|d| d.meta.is_animated)
    }

    pub fn bump_generation(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Advances the folder epoch (on directory / stream switch) so late background decodes from
    /// a previously closed folder are discarded, while same-folder image switches keep prefetches.
    pub fn bump_folder_epoch(&self) -> u64 {
        self.folder_epoch.fetch_add(1, Ordering::Relaxed);
        self.bump_generation()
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

    /// Lightweight per-frame lookup for Compare Mode avoiding EXIF/metadata deep clones.
    /// Returns `(render_image, display_width, display_height, is_animated, has_alpha)`.
    pub fn peek_compare_meta(
        &self,
        path: &Path,
    ) -> Option<(Arc<RenderImage>, u32, u32, bool, bool)> {
        self.entries.get(path).map(|d| {
            (
                Arc::clone(&d.render_image),
                d.width.max(1),
                d.height.max(1),
                d.meta.is_animated,
                d.meta.has_alpha,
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

    pub fn request_full_with_dim(
        &mut self,
        path: &Path,
        priority: u8,
        generation: u64,
        max_dim: u32,
    ) {
        if is_supported_video(path) || is_stream_url(path) {
            return;
        }
        let target_dim = max_dim.clamp(256, MAX_DISPLAY_DIM);
        if let Some(existing) = self.entries.get(path)
            && (!existing.is_progressive_proxy || existing.width.max(existing.height) >= target_dim)
        {
            self.touch_lru(path);
            return;
        }
        let cur_folder = self.folder_epoch.load(Ordering::Relaxed);
        if let Some(&cur_dim) = self.in_flight_full.get(path) {
            let (lock, cv_express, cv_normal) = &*self.full_queue;
            let mut q = lock.lock();
            if let Some(t) = q.tasks.iter_mut().find(|t| t.path == path) {
                let prev_prio = t.priority;
                let prev_dim = t.max_dim;
                t.priority = t.priority.min(priority);
                t.generation = generation;
                t.folder_epoch = cur_folder;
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
                folder_epoch: cur_folder,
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
            folder_epoch: cur_folder,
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
            || is_stream_url(path)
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
        if is_stream_url(path)
            || self.thumbnails.contains_key(path)
            || self.failed_thumbs.contains(path)
        {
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
                    cv.notify_all();
                }
            } else if high_priority
                && let Some(pos) = q.heavy_paths.iter().position(|p| p.as_path() == path)
                && let Some(p) = q.heavy_paths.remove(pos)
            {
                q.heavy_paths.push_back(p);
                cv.notify_all();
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
        // Bound stale backlog during fast scrolling over thousands of photos, removing evicted
        // paths from `in_flight_thumb` immediately so they can never ghost-lock re-requests.
        while q.paths.len() > MAX_THUMB_QUEUE {
            if let Some(stale) = q.paths.pop_front() {
                self.in_flight_thumb.remove(&stale.path);
            }
        }
        // Wake all thumb workers so yielded secondary workers (`idx > 0`) cannot steal a
        // `notify_one` wakeup from always-responsive worker 0 while `active_full > 0`.
        cv.notify_all();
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
        for p in q.heavy_paths.drain(..) {
            self.in_flight_thumb.remove(&p);
        }
        for p in q.dropped.drain(..) {
            self.in_flight_thumb.remove(&p);
        }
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
        let mut updated = !dropped_thumbs.is_empty();
        for p in dropped_thumbs {
            self.in_flight_thumb.remove(&p);
        }

        let mut evicted_candidates = Vec::new();
        let mut error: Option<(PathBuf, String)> = None;

        let cur_folder = self.folder_epoch.load(Ordering::Relaxed);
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
                    // Only discard decodes from a previously closed folder (`folder_epoch`).
                    // Never discard completed same-folder prefetches across image switches!
                    let is_pinned = pinned.contains(&item.path.as_path());
                    if !is_pinned && item.folder_epoch < cur_folder {
                        evicted_candidates.push(decoded.render_image);
                        continue;
                    }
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
                folder_epoch: 0,
                max_dim: MAX_DISPLAY_DIM,
            });
            q.tasks.push(FullTask {
                path: active.clone(),
                priority: 0,
                generation: 2,
                folder_epoch: 0,
                max_dim: MAX_DISPLAY_DIM,
            });
            q.tasks.push(FullTask {
                path: prefetch.clone(),
                priority: 1,
                generation: 2,
                folder_epoch: 0,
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
                folder_epoch: 0,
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

    #[test]
    fn clear_pending_thumbs_drains_dropped_and_clears_in_flight() {
        let mut cache = ImageCacheManager::new_with_video(64, None);
        cache.thumb_workers_started = true;
        let queued = PathBuf::from("queued_thumb.jpg");
        let overflowed = PathBuf::from("overflowed_thumb.jpg");
        {
            let mut q = cache.thumb_queue.0.lock();
            q.paths.push_back(ThumbTask {
                path: queued.clone(),
                cache_only: false,
            });
            q.dropped.push(overflowed.clone());
        }
        cache.in_flight_thumb.insert(queued);
        cache.in_flight_thumb.insert(overflowed);
        assert!(cache.has_in_flight());

        cache.clear_pending_thumbs();
        assert!(!cache.has_in_flight());
        assert!(cache.thumb_queue.0.lock().dropped.is_empty());
    }

    #[test]
    fn same_folder_prefetch_survives_image_generation_bump_while_old_folder_is_dropped() {
        let mut cache = ImageCacheManager::new_with_video(64, None);
        let dir = std::env::temp_dir().join(format!("lumeview-cache-ep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img_a = dir.join("a.png");
        let img_b = dir.join("b.png");
        let sample = image::RgbaImage::new(8, 8);
        sample.save(&img_a).unwrap();
        sample.save(&img_b).unwrap();
        let dec_a = decode_full_with_max_dim(&img_a, 256).unwrap();
        let dec_b = decode_full_with_max_dim(&img_b, 256).unwrap();

        // Simulate switching images inside the same folder (`bump_generation()` only):
        // completed prefetch from earlier image generation MUST still be cached.
        let _ = cache.bump_generation();
        let _ = cache.bump_generation();
        cache.done_full.lock().push(FullLoadResult {
            path: img_a.clone(),
            result: Ok(dec_a),
            folder_epoch: 0,
        });
        let _ = cache.drain_completed_pinned(&[]);
        assert!(
            cache.peek(&img_a).is_some(),
            "same-folder prefetch must be kept across image switches"
        );

        // Simulate switching to a different folder (`bump_folder_epoch()`):
        // late decode from the old folder epoch MUST be discarded.
        let _ = cache.bump_folder_epoch();
        cache.done_full.lock().push(FullLoadResult {
            path: img_b.clone(),
            result: Ok(dec_b),
            folder_epoch: 0,
        });
        let _ = cache.drain_completed_pinned(&[]);
        assert!(
            cache.peek(&img_b).is_none(),
            "stale decode from old folder epoch should be discarded"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn thumb_queue_overflow_clears_evicted_from_in_flight_immediately() {
        let mut cache = ImageCacheManager::new_with_video(64, None);
        cache.thumb_workers_started = true; // Keep queue frozen for deterministic inspection.
        let first = PathBuf::from("overflow_0.jpg");
        for i in 0..(MAX_THUMB_QUEUE + 10) {
            cache.request_thumb(&PathBuf::from(format!("overflow_{i}.jpg")));
        }
        assert!(
            !cache.in_flight_thumb.contains(&first),
            "evicted front thumbnail must be removed from in_flight_thumb synchronously"
        );
        // Re-requesting the evicted path must immediately enqueue it at the LIFO top.
        cache.request_thumb(&first);
        assert!(cache.in_flight_thumb.contains(&first));
        assert_eq!(
            cache.thumb_queue.0.lock().paths.back().map(|t| &t.path),
            Some(&first)
        );
    }

    #[test]
    fn heavy_thumb_priority_promotes_and_clear_pending_drains_heavy_queue() {
        let mut cache = ImageCacheManager::new_with_video(64, None);
        cache.thumb_workers_started = true;
        let a = PathBuf::from("heavy_a.jpg");
        let b = PathBuf::from("heavy_b.jpg");
        {
            let mut q = cache.thumb_queue.0.lock();
            q.heavy_paths.push_back(a.clone());
            q.heavy_paths.push_back(b.clone());
        }
        cache.in_flight_thumb.insert(a.clone());
        cache.in_flight_thumb.insert(b.clone());

        cache.request_thumb_priority(&a);
        assert_eq!(
            cache.thumb_queue.0.lock().heavy_paths.back(),
            Some(&a),
            "priority request must move deferred heavy thumb to LIFO top"
        );

        cache.clear_pending_thumbs();
        assert!(!cache.has_in_flight());
        assert!(cache.thumb_queue.0.lock().heavy_paths.is_empty());
    }
}
