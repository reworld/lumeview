use crate::cache::ImageCacheManager;
use crate::config::AppConfig;
use crate::decoder::{
    DecodedImage, ViewTransform, apply_view_transform, encode_frame_to_png_bytes, rgb_to_hsl,
    sample_bgra_frame, save_frame_to_path,
};
use crate::folder::{ImageEntry, is_supported_image, scan_directory, sort_entries};
use crate::theme::Palette;
use crate::viewport::{Viewport, ZoomMode};
use gpui::{
    ClipboardItem, Context, ExternalPaths, FocusHandle, Image, ImageFormat, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathPromptOptions,
    Pixels, Point, Render, RenderImage, ScrollDelta, ScrollEvent, Window,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct SampledColor {
    pub x: u32,
    pub y: u32,
    pub rgba: [u8; 4],
    pub hex: String,
    pub hsl: (u16, u8, u8),
}

pub struct LumeView {
    pub config: AppConfig,
    pub focus_handle: FocusHandle,
    pub current_dir: Option<PathBuf>,
    pub entries: Vec<ImageEntry>,
    pub current_index: Option<usize>,
    pub active_image: Option<DecodedImage>,
    /// Transformed GPU image when user rotates/flips.
    pub transformed_override: Option<(Arc<RenderImage>, u32, u32)>,
    pub transform: ViewTransform,
    pub load_error: Option<String>,
    pub loading_active: bool,
    pub browse_direction: i8, // +1 forward, -1 backward

    pub viewport: Viewport,
    pub viewport_origin: Point<Pixels>,
    pub viewport_size: (f32, f32),
    pub device_scale: f32,

    pub dragging: bool,
    pub drag_start_pos: (f32, f32),
    pub drag_start_pan: (f32, f32),

    pub grayscale: bool,
    pub color_picker_active: bool,
    pub sampled_color: Option<SampledColor>,
    pub cursor_viewport_pos: Option<(f32, f32)>,

    pub current_frame: usize,
    pub anim_playing: bool,
    pub anim_task_running: bool,

    pub slideshow_active: bool,
    pub slideshow_epoch: u64,

    pub show_help: bool,
    pub show_clean_mode: bool,
    pub is_dragging_files: bool,

    pub gallery_scroll_offset: f32,
    pub toast: Option<(String, Instant, u64)>,
    pub toast_seq: u64,

    pub cache: ImageCacheManager,
    pub poll_task_running: bool,
    pub last_rect: (f32, f32, f32, f32, f32),
}

impl LumeView {
    pub fn new(initial_path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = AppConfig::load();
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let cache = ImageCacheManager::new(config.max_cache_mb);
        let mut viewport = Viewport::default();
        viewport.mode = config.zoom_mode;

        let mut this = Self {
            config,
            focus_handle,
            current_dir: None,
            entries: Vec::new(),
            current_index: None,
            active_image: None,
            transformed_override: None,
            transform: ViewTransform::default(),
            load_error: None,
            loading_active: false,
            browse_direction: 1,

            viewport,
            viewport_origin: Point::default(),
            viewport_size: (1280.0, 720.0),
            device_scale: window.scale_factor(),

            dragging: false,
            drag_start_pos: (0.0, 0.0),
            drag_start_pan: (0.0, 0.0),

            grayscale: false,
            color_picker_active: false,
            sampled_color: None,
            cursor_viewport_pos: None,

            current_frame: 0,
            anim_playing: true,
            anim_task_running: false,

            slideshow_active: false,
            slideshow_epoch: 0,

            show_help: false,
            show_clean_mode: false,
            is_dragging_files: false,

            gallery_scroll_offset: 0.0,
            toast: None,
            toast_seq: 0,

            cache,
            poll_task_running: false,
            last_rect: (0.0, 0.0, 0.0, 0.0, 1.0),
        };

        if let Some(path) = initial_path {
            this.open_path(path, window, cx);
        }

        this
    }

    pub fn palette(&self) -> Palette {
        Palette::for_theme(self.config.theme, self.config.checker)
    }

    pub fn current_entry(&self) -> Option<&ImageEntry> {
        self.current_index.and_then(|i| self.entries.get(i))
    }

    pub fn displayed_image(&self) -> Option<(Arc<RenderImage>, u32, u32)> {
        if let Some(ov) = &self.transformed_override {
            return Some(ov.clone());
        }
        self.active_image
            .as_ref()
            .map(|d| (d.render_image.clone(), d.width, d.height))
    }

    pub fn update_window_title(&self, window: &mut Window) {
        if let Some(entry) = self.current_entry() {
            let idx = self.current_index.unwrap_or(0) + 1;
            let total = self.entries.len();
            let title = if let Some(img) = &self.active_image {
                format!(
                    "{} ({idx}/{total}) · {}×{} — LumeView",
                    entry.name, img.meta.orig_width, img.meta.orig_height
                )
            } else {
                format!("{} ({idx}/{total}) — LumeView", entry.name)
            };
            window.set_window_title(&title);
        } else {
            window.set_window_title("LumeView");
        }
    }

    pub fn show_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let seq = self.toast_seq;
        self.toast = Some((msg.into(), Instant::now() + Duration::from_millis(2200), seq));
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2300))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|t| t.2 == seq) {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !path.exists() {
            self.show_toast("路径不存在", cx);
            return;
        }
        if path.is_dir() {
            let entries = scan_directory(&path, self.config.sort_by, self.config.sort_desc);
            self.current_dir = Some(path);
            self.entries = entries;
            if self.entries.is_empty() {
                self.current_index = None;
                self.clear_active_image(window, cx);
                self.load_error = Some("此文件夹中没有找到支持的图片文件".to_string());
                self.update_window_title(window);
                cx.notify();
                return;
            }
            self.select_index(0, window, cx);
            return;
        }

        let Some(parent) = path.parent().map(Path::to_path_buf) else {
            self.show_toast("无法定位所在文件夹", cx);
            return;
        };

        let same_dir = self.current_dir.as_ref() == Some(&parent);
        if !same_dir || self.entries.is_empty() {
            self.current_dir = Some(parent.clone());
            self.entries = scan_directory(&parent, self.config.sort_by, self.config.sort_desc);
        }

        if let Some(idx) = self.entries.iter().position(|e| e.path == path) {
            self.select_index(idx, window, cx);
        } else if is_supported_image(&path) {
            // File might have been added since last scan; rescan once.
            self.entries = scan_directory(&parent, self.config.sort_by, self.config.sort_desc);
            if let Some(idx) = self.entries.iter().position(|e| e.path == path) {
                self.select_index(idx, window, cx);
            } else {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                let meta = std::fs::metadata(&path).ok();
                self.entries.insert(
                    0,
                    ImageEntry {
                        path,
                        name_lower: name.to_lowercase(),
                        name,
                        ext,
                        size_bytes: meta.as_ref().map(|m| m.len()).unwrap_or(0),
                        modified: meta.and_then(|m| m.modified().ok()),
                    },
                );
                self.select_index(0, window, cx);
            }
        } else {
            self.show_toast("不支持此文件格式", cx);
        }
    }

    pub fn open_file_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("打开图片".into()),
        });
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = weak_win.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.open_path(path, window, cx);
                        });
                    });
                }
            }
        })
        .detach();
    }

    pub fn open_folder_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("打开文件夹".into()),
        });
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = weak_win.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.open_path(path, window, cx);
                        });
                    });
                }
            }
        })
        .detach();
    }

    pub fn save_as_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some((disp_img, _, _)) = self.displayed_image() else {
            self.show_toast("当前没有可保存的图片", cx);
            return;
        };
        let Some(entry) = self.current_entry() else {
            return;
        };
        let dir = entry
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let stem = entry
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "image".to_string());
        let suggested = if self.transform.is_identity() {
            format!("{stem}_export.png")
        } else {
            format!("{stem}_edited.png")
        };
        let frame_idx = self.current_frame;
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(dest))) = rx.await {
                let save_res = cx
                    .background_executor()
                    .spawn(async move {
                        save_frame_to_path(&disp_img, frame_idx, &dest)
                            .map(|()| dest)
                            .map_err(|e| format!("{e:#}"))
                    })
                    .await;
                let _ = this.update(cx, |this, cx| match save_res {
                    Ok(p) => {
                        let name = p
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        this.show_toast(format!("已保存: {name}"), cx);
                    }
                    Err(e) => this.show_toast(format!("保存失败: {e}"), cx),
                });
            }
        })
        .detach();
    }

    fn clear_active_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((ov, _, _)) = self.transformed_override.take() {
            cx.drop_image(ov, Some(window));
        }
        self.active_image = None;
        self.transform.reset();
        self.current_frame = 0;
        self.sampled_color = None;
    }

    pub fn select_index(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.entries.len() {
            return;
        }
        if let Some(prev) = self.current_index {
            if index > prev {
                self.browse_direction = 1;
            } else if index < prev {
                self.browse_direction = -1;
            }
        }
        self.current_index = Some(index);
        self.load_error = None;
        self.current_frame = 0;
        self.sampled_color = None;

        if let Some((ov, _, _)) = self.transformed_override.take() {
            cx.drop_image(ov, Some(window));
        }
        self.transform.reset();

        if !self.config.lock_zoom {
            self.viewport.reset_to_mode(self.config.zoom_mode);
        }

        let target_path = self.entries[index].path.clone();
        let gen_id = self.cache.bump_generation();

        if let Some(cached) = self.cache.get(&target_path) {
            self.loading_active = false;
            self.active_image = Some(cached);
            self.ensure_animation_loop(window, cx);
        } else {
            self.loading_active = true;
            self.cache.request_full(&target_path, 0, gen_id);
        }

        self.schedule_prefetch(index, gen_id);
        self.request_visible_thumbs(index);
        self.center_gallery_on(index);
        self.ensure_poll_loop(window, cx);
        self.update_window_title(window);
        cx.notify();
    }

    fn schedule_prefetch(&mut self, index: usize, gen_id: u64) {
        let len = self.entries.len();
        if len <= 1 {
            return;
        }
        self.cache.clear_pending_prefetch();

        let ahead = self.config.prefetch_ahead;
        let behind = self.config.prefetch_behind;
        let (fwd, bwd) = if self.browse_direction >= 0 {
            (ahead, behind)
        } else {
            (behind, ahead)
        };

        let mut prio = 1u8;
        for step in 1..=fwd {
            let idx = if self.config.wrap_around {
                (index + step) % len
            } else if index + step < len {
                index + step
            } else {
                break;
            };
            if idx != index {
                let p = self.entries[idx].path.clone();
                self.cache.request_full(&p, prio, gen_id);
                prio = prio.saturating_add(1);
            }
        }
        for step in 1..=bwd {
            let idx = if self.config.wrap_around {
                (index + len - (step % len)) % len
            } else if index >= step {
                index - step
            } else {
                break;
            };
            if idx != index {
                let p = self.entries[idx].path.clone();
                self.cache.request_full(&p, prio, gen_id);
                prio = prio.saturating_add(1);
            }
        }
    }

    pub fn request_visible_thumbs(&mut self, center_index: usize) {
        if !self.config.show_gallery || self.entries.is_empty() {
            return;
        }
        let len = self.entries.len();
        let radius = 18usize;
        let start = center_index.saturating_sub(radius);
        let end = (center_index + radius + 1).min(len);
        // Request outward from center so closest thumbnails pop in immediately.
        let mut indices: Vec<usize> = (start..end).collect();
        indices.sort_by_key(|&i| i.abs_diff(center_index));
        for i in indices {
            let p = self.entries[i].path.clone();
            self.cache.request_thumb(&p);
        }
    }

    fn center_gallery_on(&mut self, index: usize) {
        const ITEM_PITCH: f32 = 82.0;
        let view_w = self.viewport_size.0.max(400.0);
        let total_w = self.entries.len() as f32 * ITEM_PITCH;
        let desired = (index as f32 * ITEM_PITCH + ITEM_PITCH * 0.5) - view_w * 0.5;
        let max_scroll = (total_w - view_w).max(0.0);
        self.gallery_scroll_offset = desired.clamp(0.0, max_scroll);
    }

    fn ensure_poll_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.poll_task_running || (!self.cache.has_in_flight() && !self.cache.has_pending_done()) {
            return;
        }
        self.poll_task_running = true;
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                let sleep_ms = this
                    .read_with(cx, |this, _| if this.loading_active { 8 } else { 28 })
                    .unwrap_or(50);
                cx.background_executor()
                    .timer(Duration::from_millis(sleep_ms))
                    .await;

                let mut keep_going = false;
                let res = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let active_path = this.current_entry().map(|e| e.path.clone());
                        let (updated, evicted, active_err) =
                            this.cache.drain_completed(active_path.as_deref());

                        for img in evicted {
                            cx.drop_image(img, Some(window));
                        }

                        if let Some((err_path, msg)) = active_err {
                            if active_path.as_ref() == Some(&err_path) {
                                this.loading_active = false;
                                this.active_image = None;
                                this.load_error = Some(msg);
                            }
                        }

                        if this.loading_active {
                            if let Some(p) = &active_path {
                                if let Some(img) = this.cache.get(p) {
                                    this.loading_active = false;
                                    this.load_error = None;
                                    this.active_image = Some(img);
                                    this.current_frame = 0;
                                    this.update_window_title(window);
                                    this.ensure_animation_loop(window, cx);
                                }
                            }
                        }

                        if updated {
                            cx.notify();
                        }

                        keep_going = this.cache.has_in_flight() || this.cache.has_pending_done();
                        if !keep_going {
                            this.poll_task_running = false;
                        }
                    });
                });
                if res.is_err() || !keep_going {
                    let _ = this.update(cx, |this, _| {
                        this.poll_task_running = false;
                    });
                    break;
                }
            }
        })
        .detach();
    }

    fn ensure_animation_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(img) = &self.active_image else {
            return;
        };
        if !img.meta.is_animated || !self.anim_playing || self.anim_task_running {
            return;
        }
        self.anim_task_running = true;
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                let (should_continue, delay_ms) = this
                    .read_with(cx, |this, _| {
                        if let Some(img) = &this.active_image {
                            if img.meta.is_animated && this.anim_playing {
                                let d = img
                                    .frame_delays_ms
                                    .get(this.current_frame)
                                    .copied()
                                    .unwrap_or(100)
                                    .max(20);
                                return (true, d);
                            }
                        }
                        (false, 0)
                    })
                    .unwrap_or((false, 0));

                if !should_continue {
                    let _ = this.update(cx, |this, _| this.anim_task_running = false);
                    break;
                }

                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms as u64))
                    .await;

                let res = weak_win.update(cx, |_, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if let Some(img) = &this.active_image {
                            if img.meta.is_animated && this.anim_playing {
                                this.current_frame =
                                    (this.current_frame + 1) % img.meta.frame_count.max(1);
                                cx.notify();
                            }
                        }
                    });
                });
                if res.is_err() {
                    let _ = this.update(cx, |this, _| this.anim_task_running = false);
                    break;
                }
            }
        })
        .detach();
    }

    pub fn navigate(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let len = self.entries.len();
        if len == 0 {
            return;
        }
        let cur = self.current_index.unwrap_or(0) as isize;
        let next = if self.config.wrap_around {
            (cur + delta).rem_euclid(len as isize) as usize
        } else {
            (cur + delta).clamp(0, len as isize - 1) as usize
        };
        if self.current_index != Some(next) {
            self.select_index(next, window, cx);
        }
    }

    pub fn step_frame(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(img) = &self.active_image else {
            return;
        };
        if !img.meta.is_animated {
            return;
        }
        self.anim_playing = false;
        let count = img.meta.frame_count.max(1) as isize;
        self.current_frame = (self.current_frame as isize + delta).rem_euclid(count) as usize;
        cx.notify();
    }

    pub fn toggle_animation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_anim = self
            .active_image
            .as_ref()
            .is_some_and(|i| i.meta.is_animated);
        if !is_anim {
            return;
        }
        self.anim_playing = !self.anim_playing;
        if self.anim_playing {
            self.ensure_animation_loop(window, cx);
            self.show_toast("播放动画", cx);
        } else {
            self.show_toast("已暂停动画", cx);
        }
        cx.notify();
    }

    pub fn apply_transform_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(base) = self.active_image.clone() else {
            return;
        };
        if let Some((old_ov, _, _)) = self.transformed_override.take() {
            cx.drop_image(old_ov, Some(window));
        }
        if !self.transform.is_identity() {
            let (new_img, w, h) = apply_view_transform(&base, self.transform);
            self.transformed_override = Some((new_img, w, h));
        }
        self.sampled_color = None;
        cx.notify();
    }

    pub fn rotate_cw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.transform.rotate_cw();
        self.apply_transform_update(window, cx);
        self.show_toast(format!("顺时针旋转 → {}°", self.transform.quarter_turns * 90), cx);
    }

    pub fn rotate_ccw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.transform.rotate_ccw();
        self.apply_transform_update(window, cx);
        self.show_toast(format!("逆时针旋转 → {}°", self.transform.quarter_turns * 90), cx);
    }

    pub fn flip_h(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.transform.flip_h = !self.transform.flip_h;
        self.apply_transform_update(window, cx);
        self.show_toast("水平翻转", cx);
    }

    pub fn flip_v(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.transform.flip_v = !self.transform.flip_v;
        self.apply_transform_update(window, cx);
        self.show_toast("垂直翻转", cx);
    }

    pub fn set_zoom_mode(&mut self, mode: ZoomMode, cx: &mut Context<Self>) {
        self.viewport.reset_to_mode(mode);
        if matches!(
            mode,
            ZoomMode::AutoFit | ZoomMode::FitWindow | ZoomMode::FitWidth | ZoomMode::FitHeight | ZoomMode::ActualSize
        ) {
            self.config.zoom_mode = mode;
            self.config.save();
        }
        cx.notify();
    }

    pub fn zoom_by(&mut self, factor: f32, anchor: Option<(f32, f32)>, cx: &mut Context<Self>) {
        let Some((_, w, h)) = self.displayed_image() else {
            return;
        };
        let (vw, vh) = self.viewport_size;
        let (ax, ay) = anchor.unwrap_or((vw * 0.5, vh * 0.5));
        self.viewport
            .zoom_at(factor, ax, ay, vw, vh, w, h, self.device_scale, self.canvas_padding());
        cx.notify();
    }

    pub fn canvas_padding(&self) -> f32 {
        if self.show_clean_mode { 0.0 } else { 20.0 }
    }

    pub fn toggle_fit_actual(&mut self, cx: &mut Context<Self>) {
        if self.viewport.mode == ZoomMode::ActualSize
            || (self.viewport.mode == ZoomMode::Manual && (self.viewport.scale - 1.0).abs() < 0.02)
        {
            self.set_zoom_mode(ZoomMode::AutoFit, cx);
            self.show_toast("自动适应", cx);
        } else {
            self.set_zoom_mode(ZoomMode::ActualSize, cx);
            self.show_toast("原始大小 (100%)", cx);
        }
    }

    pub fn toggle_lock_zoom(&mut self, cx: &mut Context<Self>) {
        self.config.lock_zoom = !self.config.lock_zoom;
        self.config.save();
        self.show_toast(
            if self.config.lock_zoom {
                "已锁定缩放比例"
            } else {
                "已解除缩放锁定"
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_slideshow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.slideshow_active = !self.slideshow_active;
        self.slideshow_epoch = self.slideshow_epoch.wrapping_add(1);
        let epoch = self.slideshow_epoch;

        if self.slideshow_active {
            if self.entries.len() <= 1 {
                self.slideshow_active = false;
                self.show_toast("需要至少 2 张图片才能播放幻灯片", cx);
                return;
            }
            let secs = self.config.slideshow_interval_secs.max(0.5);
            self.show_toast(format!("幻灯片已开始 ({secs:.1}s)"), cx);
            let weak_win = window.window_handle();
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_secs_f32(secs))
                        .await;
                    let mut keep = false;
                    let res = weak_win.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            if this.slideshow_active && this.slideshow_epoch == epoch {
                                this.navigate(1, window, cx);
                                keep = true;
                            }
                        });
                    });
                    if res.is_err() || !keep {
                        break;
                    }
                }
            })
            .detach();
        } else {
            self.show_toast("幻灯片已停止", cx);
        }
        cx.notify();
    }

    pub fn cycle_checker(&mut self, cx: &mut Context<Self>) {
        self.config.checker = self.config.checker.next();
        self.config.save();
        self.show_toast(format!("背景: {}", self.config.checker.label()), cx);
        cx.notify();
    }

    pub fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        self.config.theme = self.config.theme.next();
        self.config.save();
        self.show_toast(format!("主题: {}", self.config.theme.label()), cx);
        cx.notify();
    }

    pub fn cycle_sort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        self.config.sort_by = self.config.sort_by.next();
        self.config.save();
        sort_entries(&mut self.entries, self.config.sort_by, self.config.sort_desc);
        if let Some(p) = cur_path {
            if let Some(idx) = self.entries.iter().position(|e| e.path == p) {
                self.current_index = Some(idx);
                self.center_gallery_on(idx);
            }
        }
        self.update_window_title(window);
        self.show_toast(
            format!(
                "排序: {} ({})",
                self.config.sort_by.label(),
                if self.config.sort_desc { "降序" } else { "升序" }
            ),
            cx,
        );
        cx.notify();
    }

    pub fn toggle_sort_order(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        self.config.sort_desc = !self.config.sort_desc;
        self.config.save();
        sort_entries(&mut self.entries, self.config.sort_by, self.config.sort_desc);
        if let Some(p) = cur_path {
            if let Some(idx) = self.entries.iter().position(|e| e.path == p) {
                self.current_index = Some(idx);
                self.center_gallery_on(idx);
            }
        }
        self.update_window_title(window);
        self.show_toast(
            if self.config.sort_desc { "改为降序" } else { "改为升序" },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_gallery(&mut self, cx: &mut Context<Self>) {
        self.config.show_gallery = !self.config.show_gallery;
        self.config.save();
        if self.config.show_gallery {
            if let Some(idx) = self.current_index {
                self.request_visible_thumbs(idx);
                self.center_gallery_on(idx);
            }
        }
        cx.notify();
    }

    pub fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        self.config.show_inspector = !self.config.show_inspector;
        self.config.save();
        cx.notify();
    }

    pub fn toggle_grayscale(&mut self, cx: &mut Context<Self>) {
        self.grayscale = !self.grayscale;
        self.show_toast(
            if self.grayscale { "灰度预览: 开" } else { "灰度预览: 关" },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_color_picker(&mut self, cx: &mut Context<Self>) {
        self.color_picker_active = !self.color_picker_active;
        if !self.color_picker_active {
            self.sampled_color = None;
        }
        self.show_toast(
            if self.color_picker_active {
                "取色器已开启 (左键复制 HEX)"
            } else {
                "取色器已关闭"
            },
            cx,
        );
        cx.notify();
    }

    pub fn copy_image_to_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some((img, _, _)) = self.displayed_image() else {
            self.show_toast("没有可复制的图片", cx);
            return;
        };
        let frame_idx = self.current_frame;
        cx.spawn(async move |this, cx| {
            let encoded = cx
                .background_executor()
                .spawn(async move {
                    encode_frame_to_png_bytes(&img, frame_idx).map_err(|e| format!("{e:#}"))
                })
                .await;
            let _ = this.update(cx, |this, cx| match encoded {
                Ok(png_bytes) => {
                    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
                        ImageFormat::Png,
                        png_bytes,
                    )));
                    this.show_toast("图片已复制到剪贴板", cx);
                }
                Err(e) => this.show_toast(format!("复制失败: {e}"), cx),
            });
        })
        .detach();
    }

    pub fn copy_path_to_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.current_entry() else {
            return;
        };
        let text = entry.path.to_string_lossy().into_owned();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.show_toast("路径已复制", cx);
    }

    pub fn reveal_current(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = self.current_entry() {
            cx.reveal_path(&entry.path);
        }
    }

    pub fn delete_current_to_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(idx) = self.current_index else {
            return;
        };
        let path = self.entries[idx].path.clone();
        let name = self.entries[idx].name.clone();
        match trash::delete(&path) {
            Ok(()) => {
                let dropped = self.cache.remove_path(&path);
                for img in dropped {
                    cx.drop_image(img, Some(window));
                }
                self.entries.remove(idx);
                if self.entries.is_empty() {
                    self.current_index = None;
                    self.clear_active_image(window, cx);
                    self.update_window_title(window);
                    self.show_toast(format!("已移至回收站: {name}"), cx);
                    cx.notify();
                } else {
                    let next_idx = idx.min(self.entries.len() - 1);
                    self.select_index(next_idx, window, cx);
                    self.show_toast(format!("已移至回收站: {name}"), cx);
                }
            }
            Err(e) => {
                self.show_toast(format!("删除失败: {e}"), cx);
            }
        }
    }

    pub fn update_color_sample(&mut self, vx: f32, vy: f32) {
        if !self.color_picker_active {
            return;
        }
        let Some((disp_img, img_w, img_h)) = self.displayed_image() else {
            self.sampled_color = None;
            return;
        };
        let (rx, ry, rw, rh, _) = self.last_rect;
        if rw <= 0.0 || rh <= 0.0 || vx < rx || vy < ry || vx >= rx + rw || vy >= ry + rh {
            self.sampled_color = None;
            return;
        }
        let u = ((vx - rx) / rw).clamp(0.0, 0.999999);
        let v = ((vy - ry) / rh).clamp(0.0, 0.999999);
        let px_x = (u * img_w as f32) as u32;
        let px_y = (v * img_h as f32) as u32;
        if let Some(rgba) = sample_bgra_frame(&disp_img, self.current_frame, img_w, img_h, px_x, px_y) {
            let hex = if rgba[3] < 255 {
                format!("#{:02X}{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2], rgba[3])
            } else {
                format!("#{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2])
            };
            let hsl = rgb_to_hsl(rgba[0], rgba[1], rgba[2]);
            self.sampled_color = Some(SampledColor {
                x: px_x,
                y: px_y,
                rgba,
                hex,
                hsl,
            });
        } else {
            self.sampled_color = None;
        }
    }

    pub fn handle_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;
        let shift = event.keystroke.modifiers.shift;

        match key {
            "escape" => {
                if self.show_help {
                    self.show_help = false;
                    cx.notify();
                } else if self.color_picker_active {
                    self.toggle_color_picker(cx);
                } else if window.is_fullscreen() {
                    window.toggle_fullscreen();
                    self.show_clean_mode = false;
                    cx.notify();
                } else if self.show_clean_mode {
                    self.show_clean_mode = false;
                    cx.notify();
                }
            }
            "f11" => {
                window.toggle_fullscreen();
                self.show_clean_mode = !window.is_fullscreen();
                cx.notify();
            }
            "f1" => {
                self.show_help = !self.show_help;
                cx.notify();
            }
            "?" => {
                self.show_help = !self.show_help;
                cx.notify();
            }
            "left" if ctrl => self.rotate_ccw(window, cx),
            "right" if ctrl => self.rotate_cw(window, cx),
            "left" | "pageup" | "a" if !ctrl => self.navigate(-1, window, cx),
            "right" | "pagedown" | "d" if !ctrl => self.navigate(1, window, cx),
            "home" => self.select_index(0, window, cx),
            "end" => {
                if !self.entries.is_empty() {
                    self.select_index(self.entries.len() - 1, window, cx);
                }
            }
            "o" if ctrl && shift => self.open_folder_dialog(window, cx),
            "o" if ctrl => self.open_file_dialog(window, cx),
            "s" if ctrl => self.save_as_dialog(window, cx),
            "s" if !ctrl => self.toggle_slideshow(window, cx),
            "c" if ctrl && shift => self.copy_path_to_clipboard(cx),
            "c" if ctrl => self.copy_image_to_clipboard(cx),
            "e" if ctrl => self.reveal_current(cx),
            "delete" => self.delete_current_to_trash(window, cx),
            "=" | "+" | "add" => self.zoom_by(1.25, None, cx),
            "-" | "_" | "subtract" => self.zoom_by(1.0 / 1.25, None, cx),
            "0" => self.set_zoom_mode(ZoomMode::AutoFit, cx),
            "1" => self.set_zoom_mode(ZoomMode::ActualSize, cx),
            "9" => self.set_zoom_mode(ZoomMode::FitWindow, cx),
            "w" if !ctrl => self.set_zoom_mode(ZoomMode::FitWidth, cx),
            "r" if !ctrl => self.rotate_cw(window, cx),
            "l" if !ctrl => self.rotate_ccw(window, cx),
            "h" if shift => self.flip_h(window, cx),
            "v" if shift => self.flip_v(window, cx),
            "h" if !ctrl => {
                self.show_clean_mode = !self.show_clean_mode;
                cx.notify();
            }
            "b" if !ctrl => self.cycle_checker(cx),
            "g" if !ctrl => self.toggle_grayscale(cx),
            "i" if !ctrl => self.toggle_inspector(cx),
            "t" if !ctrl => self.toggle_gallery(cx),
            "k" if !ctrl => self.toggle_color_picker(cx),
            "z" if !ctrl => self.toggle_lock_zoom(cx),
            "space" => self.toggle_animation(window, cx),
            "[" => self.step_frame(-1, cx),
            "]" => self.step_frame(1, cx),
            "f5" => {
                if let Some(dir) = self.current_dir.clone() {
                    let cur_path = self.current_entry().map(|e| e.path.clone());
                    if let Some(p) = cur_path.clone() {
                        let dropped = self.cache.remove_path(&p);
                        for img in dropped {
                            cx.drop_image(img, Some(window));
                        }
                    }
                    self.entries = scan_directory(&dir, self.config.sort_by, self.config.sort_desc);
                    if let Some(p) = cur_path {
                        if let Some(idx) = self.entries.iter().position(|e| e.path == p) {
                            self.select_index(idx, window, cx);
                        } else if !self.entries.is_empty() {
                            self.select_index(0, window, cx);
                        }
                    }
                    self.show_toast("已刷新", cx);
                }
            }
            _ => {}
        }
    }

    pub fn handle_canvas_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        let vx = f32::from(event.position.x - self.viewport_origin.x);
        let vy = f32::from(event.position.y - self.viewport_origin.y);

        if self.color_picker_active {
            self.update_color_sample(vx, vy);
            if let Some(c) = &self.sampled_color {
                let hex = c.hex.clone();
                cx.write_to_clipboard(ClipboardItem::new_string(hex.clone()));
                self.show_toast(format!("已复制颜色 {hex}"), cx);
            }
            return;
        }

        if event.click_count >= 2 {
            self.toggle_fit_actual(cx);
            return;
        }

        self.dragging = true;
        self.drag_start_pos = (f32::from(event.position.x), f32::from(event.position.y));
        self.drag_start_pan = (self.viewport.pan_x, self.viewport.pan_y);
    }

    pub fn handle_canvas_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let vx = f32::from(event.position.x - self.viewport_origin.x);
        let vy = f32::from(event.position.y - self.viewport_origin.y);
        self.cursor_viewport_pos = Some((vx, vy));

        if self.color_picker_active {
            self.update_color_sample(vx, vy);
            cx.notify();
            return;
        }

        if self.dragging {
            if let Some((_, w, h)) = self.displayed_image() {
                let dx = f32::from(event.position.x) - self.drag_start_pos.0;
                let dy = f32::from(event.position.y) - self.drag_start_pos.1;
                let (vw, vh) = self.viewport_size;
                let (_, _, dw, dh, scale) = self.viewport.compute_rect(
                    vw,
                    vh,
                    w,
                    h,
                    self.device_scale,
                    self.canvas_padding(),
                );
                if !matches!(self.viewport.mode, ZoomMode::AutoFit | ZoomMode::FitWindow) {
                    self.viewport.mode = ZoomMode::Manual;
                    self.viewport.scale = scale;
                    self.viewport.pan_x = self.drag_start_pan.0 + dx;
                    self.viewport.pan_y = self.drag_start_pan.1 + dy;
                    self.viewport.clamp_pan(vw, vh, dw, dh);
                    cx.notify();
                }
            }
        }
    }

    pub fn handle_canvas_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.dragging = false;
    }

    pub fn handle_canvas_scroll(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dy = match event.delta {
            ScrollDelta::Lines(p) => p.y,
            ScrollDelta::Pixels(p) => f32::from(p.y) / 40.0,
        };
        if dy.abs() < 1e-4 {
            return;
        }

        // Shift+Wheel flips images; normal Wheel zooms anchored at cursor (ImageGlass default!).
        if event.modifiers.shift {
            self.navigate(if dy < 0.0 { 1 } else { -1 }, window, cx);
            return;
        }

        let Some((_, w, h)) = self.displayed_image() else {
            return;
        };
        let (vw, vh) = self.viewport_size;
        let ax = f32::from(event.position.x - self.viewport_origin.x);
        let ay = f32::from(event.position.y - self.viewport_origin.y);
        let factor = if dy > 0.0 {
            1.15_f32.powf(dy.min(3.0))
        } else {
            (1.0 / 1.15_f32).powf((-dy).min(3.0))
        };
        self.viewport
            .zoom_at(factor, ax, ay, vw, vh, w, h, self.device_scale, self.canvas_padding());
        cx.notify();
    }

    pub fn handle_gallery_scroll(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let delta = match event.delta {
            ScrollDelta::Lines(p) => {
                if p.x.abs() > p.y.abs() {
                    -p.x * 96.0
                } else {
                    -p.y * 96.0
                }
            }
            ScrollDelta::Pixels(p) => {
                if f32::from(p.x).abs() > f32::from(p.y).abs() {
                    -f32::from(p.x)
                } else {
                    -f32::from(p.y)
                }
            }
        };
        const ITEM_PITCH: f32 = 82.0;
        let total_w = self.entries.len() as f32 * ITEM_PITCH;
        let max_scroll = (total_w - self.viewport_size.0.max(400.0)).max(0.0);
        self.gallery_scroll_offset = (self.gallery_scroll_offset + delta).clamp(0.0, max_scroll);
        let center = ((self.gallery_scroll_offset + self.viewport_size.0 * 0.5) / ITEM_PITCH)
            .floor()
            .max(0.0) as usize;
        if !self.entries.is_empty() {
            self.request_visible_thumbs(center.min(self.entries.len() - 1));
        }
        cx.notify();
    }

    pub fn handle_external_drop(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_dragging_files = false;
        if let Some(first) = paths.paths().first() {
            self.open_path(first.clone(), window, cx);
        }
    }
}

impl Render for LumeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.device_scale = window.scale_factor();
        crate::ui::render_root(self, window, cx)
    }
}
