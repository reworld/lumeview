use super::*;

impl LumeView {
    pub(super) fn ensure_animation_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                        if let Some(img) = &this.active_image
                            && img.meta.is_animated
                            && this.anim_playing
                        {
                            let d = img
                                .frame_delays_ms
                                .get(this.current_frame)
                                .copied()
                                .unwrap_or(100)
                                .max(20);
                            return (true, d);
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
                        if let Some(img) = &this.active_image
                            && img.meta.is_animated
                            && this.anim_playing
                        {
                            this.current_frame =
                                (this.current_frame + 1) % img.meta.frame_count.max(1);
                            cx.notify();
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
        let cur = self.current_index.unwrap_or(0);
        let next = if self.config.reading_mode == crate::reader_mode::ReadingMode::DoublePage
            && self.active_video.is_none()
        {
            crate::reader_mode::compute_next_spread_index(
                cur,
                delta,
                len,
                self.config.reader_cover_single,
                self.config.reader_wide_solo,
                self.config.wrap_around,
                |i| self.reader_entry_is_wide(i),
            )
        } else if self.config.wrap_around {
            (cur as isize + delta).rem_euclid(len as isize) as usize
        } else {
            (cur as isize + delta).clamp(0, len as isize - 1) as usize
        };
        if self.current_index != Some(next) {
            self.select_index(next, window, cx);
        }
    }

    pub fn reader_entry_is_wide(&self, idx: usize) -> bool {
        let Some(entry) = self.entries.get(idx) else {
            return false;
        };
        if let Some((_, w, h)) = self.cache.peek_render_dims(&entry.path) {
            return crate::reader_mode::is_wide_aspect(w, h);
        }
        if let Some(&aspect_h_over_w) = self.reader_aspect_cache.get(&entry.path) {
            return aspect_h_over_w > 0.0
                && (1.0 / aspect_h_over_w) > crate::reader_mode::WIDE_SPREAD_ASPECT_THRESHOLD;
        }
        false
    }

    pub fn reader_current_spread(&self) -> Vec<usize> {
        let len = self.entries.len();
        if len == 0 {
            return Vec::new();
        }
        let cur = self.current_index.unwrap_or(0);
        let raw = crate::reader_mode::compute_spread_indices(
            cur,
            len,
            self.config.reader_cover_single,
            self.config.reader_wide_solo,
            |i| self.reader_entry_is_wide(i),
        );
        crate::reader_mode::order_spread_for_display(&raw, self.config.reading_direction)
    }

    pub fn reader_prefetch_active(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.reader_prefetch_internal(window, cx, true);
    }

    /// Soft scroll-window prefetch used during live scrolling: keeps in-flight neighbor decodes
    /// intact (no `clear_all_pending_full()` / no `cx.notify()` inside `render()`).
    pub fn reader_prefetch_flow_soft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reader_prefetch_internal(Some(window), cx, false);
    }

    fn reader_prefetch_internal(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
        hard_reset: bool,
    ) {
        let len = self.entries.len();
        if len == 0 {
            return;
        }
        let cur = self.current_index.unwrap_or(0).min(len - 1);
        // Screen-aware decode cap avoids decoding multi-gigapixel 8K textures when viewing at
        // screen scale (4x-6x faster CPU decode and 8x-16x lower RAM/VRAM pressure).
        let screen_dim = ((self.recommended_screen_decode_dim() as f32)
            * self.reader_zoom.clamp(1.0, 2.5))
        .round()
        .clamp(1400.0, 4096.0) as u32;

        match self.config.reading_mode {
            crate::reader_mode::ReadingMode::Single => {}
            crate::reader_mode::ReadingMode::DoublePage => {
                let cache_gen = self.cache.bump_generation();
                self.cache.clear_all_pending_full();
                let spread = self.reader_current_spread();
                // Always prioritize `cur` (not `spread.first()` which RTL swaps) as express target.
                if let Some(cur_ent) = self.entries.get(cur)
                    && !cur_ent.is_video()
                {
                    self.cache.set_active_target(Some(&cur_ent.path));
                }
                for &idx in &spread {
                    if let Some(entry) = self.entries.get(idx) {
                        if entry.is_video() {
                            if self.cache.get_thumb(&entry.path).is_none() {
                                self.cache.request_thumb_async_only(&entry.path);
                            }
                        } else {
                            let prio = if idx == cur { 0 } else { 1 };
                            self.cache.request_full_with_dim(
                                &entry.path,
                                prio,
                                cache_gen,
                                screen_dim,
                            );
                        }
                    }
                }
                // Prefetch both pages of immediate next & previous spreads symmetrically.
                let next_anchor = crate::reader_mode::compute_next_spread_index(
                    cur,
                    1,
                    len,
                    self.config.reader_cover_single,
                    self.config.reader_wide_solo,
                    self.config.wrap_around,
                    |i| self.reader_entry_is_wide(i),
                );
                let prev_anchor = crate::reader_mode::compute_next_spread_index(
                    cur,
                    -1,
                    len,
                    self.config.reader_cover_single,
                    self.config.reader_wide_solo,
                    self.config.wrap_around,
                    |i| self.reader_entry_is_wide(i),
                );
                for anchor in [next_anchor, prev_anchor] {
                    let neighbor = crate::reader_mode::compute_spread_indices(
                        anchor,
                        len,
                        self.config.reader_cover_single,
                        self.config.reader_wide_solo,
                        |i| self.reader_entry_is_wide(i),
                    );
                    for idx in neighbor {
                        if spread.contains(&idx) {
                            continue;
                        }
                        if let Some(entry) = self.entries.get(idx)
                            && !entry.is_video()
                        {
                            self.cache
                                .request_full_with_dim(&entry.path, 2, cache_gen, screen_dim);
                        }
                    }
                }
            }
            crate::reader_mode::ReadingMode::VerticalFlow
            | crate::reader_mode::ReadingMode::WebtoonSeamless => {
                let cache_gen = if hard_reset {
                    let g = self.cache.bump_generation();
                    self.cache.clear_all_pending_full();
                    g
                } else {
                    self.cache.current_generation()
                };
                if let Some(cur_ent) = self.entries.get(cur)
                    && !cur_ent.is_video()
                {
                    self.cache.set_active_target(Some(&cur_ent.path));
                }
                // Match live mounted window `[cur-3, cur+6)` exactly.
                let start = cur.saturating_sub(3);
                let end = (cur + 6).min(len);
                for idx in start..end {
                    let entry = &self.entries[idx];
                    if entry.is_video() {
                        if self.cache.get_thumb(&entry.path).is_none() {
                            self.cache.request_thumb_async_only(&entry.path);
                        }
                        continue;
                    }
                    // For tall webtoon strips (aspect h/w > 2.2), allow up to MAX_DISPLAY_DIM (8192)
                    // on the vertical long edge so narrow horizontal width isn't crushed into blur.
                    let aspect = self.reader_entry_aspect(idx);
                    let target_dim = if aspect > 2.2 {
                        MAX_DISPLAY_DIM
                    } else {
                        screen_dim.clamp(1600, 4096)
                    };
                    let prio = if idx == cur {
                        0
                    } else if idx > cur {
                        (idx - cur).min(6) as u8
                    } else {
                        (6 + (cur - idx)).min(9) as u8
                    };
                    self.cache
                        .request_full_with_dim(&entry.path, prio, cache_gen, target_dim);
                }
            }
            crate::reader_mode::ReadingMode::GridOverview => {
                let start = cur.saturating_sub(20);
                let end = (cur + 40).min(len);
                for idx in start..end {
                    let entry = &self.entries[idx];
                    if self.cache.get_thumb(&entry.path).is_none() {
                        self.cache.request_thumb_async_only(&entry.path);
                    }
                }
            }
        }
        if let Some(w) = window {
            self.ensure_poll_loop(w, cx);
        }
        if hard_reset {
            cx.notify();
        }
    }

    /// Paginates `GridOverview` without launching video playback or wasting a full-res 4K decode.
    pub fn reader_grid_jump(
        &mut self,
        target_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.entries.is_empty() {
            return;
        }
        let clamped = target_idx.min(self.entries.len() - 1);
        self.current_index = Some(clamped);
        self.reader_grid_scroll
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        self.reader_prefetch_active(Some(window), cx);
        self.update_window_title(window);
        cx.notify();
    }

    pub fn set_reading_mode(
        &mut self,
        mode: crate::reader_mode::ReadingMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.config.reading_mode == mode {
            self.show_reader_menu = false;
            cx.notify();
            return;
        }
        self.config.reading_mode = mode;
        self.reader_zoom = 1.0;
        self.config.save();
        self.show_reader_menu = false;
        if mode != crate::reader_mode::ReadingMode::Single {
            // Suspend single-image pro overlays, stale active image & background animation loop
            // so multi-mode scrolling never pins 50fps timers or exports wrong-page pixels on Ctrl+S.
            self.color_picker_active = false;
            self.clear_active_image(window, cx);
            self.clear_active_video(window, cx);
            if matches!(
                mode,
                crate::reader_mode::ReadingMode::VerticalFlow
                    | crate::reader_mode::ReadingMode::WebtoonSeamless
            ) {
                let cur = self.current_index.unwrap_or(0);
                self.reader_scroll_to_index(cur);
            } else if mode == crate::reader_mode::ReadingMode::GridOverview {
                self.reader_grid_scroll
                    .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
            }
            self.reader_prefetch_active(Some(window), cx);
        } else {
            // Immediately cancel any lingering multi-mode full/thumb background queue so
            // single-image decoding regains 100% uncontended CPU and disk I/O bandwidth.
            self.cache.bump_generation();
            self.cache.clear_all_pending_full();
            self.cache.clear_pending_thumbs();
            if let Some(cur) = self.current_index {
                self.select_index(cur, window, cx);
            }
            // Restore single-image diagnostics if they were enabled.
            self.rebuild_diag_override(window, cx);
        }
        let dir_hint = if mode == crate::reader_mode::ReadingMode::DoublePage {
            format!(" · {}", self.config.reading_direction.short_label())
        } else {
            String::new()
        };
        self.show_toast(
            if is_en() {
                format!("Reading mode: {}{dir_hint}", mode.label())
            } else {
                format!("阅读模式: {}{dir_hint}", mode.label())
            },
            cx,
        );
        cx.notify();
    }

    pub fn is_single_pro_mode(&self) -> bool {
        !self.compare_active && self.config.reading_mode == crate::reader_mode::ReadingMode::Single
    }

    pub fn single_only_toast(&mut self, feature: &str, cx: &mut Context<Self>) {
        if self.compare_active {
            self.show_toast(
                if is_en() {
                    format!(
                        "{feature} is only available in Single Page mode; exit Compare mode first"
                    )
                } else {
                    format!("{feature}仅在单页模式下可用，请先退出对比模式")
                },
                cx,
            );
        } else {
            let key = crate::app::keymap::effective_chord(
                crate::app::keymap::AppAction::CycleReadingMode,
                &self.config.keybindings,
            )
            .format_label();
            self.show_toast(
                if is_en() {
                    format!("{feature} is only available in Single Page mode; use the top mode menu or {key} to return")
                } else {
                    format!("{feature}仅在单页模式下可用，请通过顶部模式菜单或 {key} 切回单页")
                },
                cx,
            );
        }
    }

    pub fn is_reader_multi_mode(&self) -> bool {
        !self.compare_active
            && self.active_video.is_none()
            && self.config.reading_mode != crate::reader_mode::ReadingMode::Single
    }

    pub fn reader_flow_col_w(&self, canvas_w: f32) -> f32 {
        let width_pct = self.config.reader_flow_width_pct.clamp(50, 100) as f32 / 100.0;
        let base_col_w = (canvas_w * width_pct).clamp(200.0, 1440.0);
        (base_col_w * self.reader_zoom.clamp(0.35, 3.0))
            .round()
            .clamp(160.0, (canvas_w * 3.0).max(2400.0))
    }

    /// Returns the best known `height / width` aspect ratio for entry `idx`.
    pub fn reader_entry_aspect(&self, idx: usize) -> f32 {
        let Some(entry) = self.entries.get(idx) else {
            return 1.35;
        };
        if let Some((_, w, h)) = self.cache.peek_render_dims(&entry.path) {
            return (h as f32 / w.max(1) as f32).clamp(0.2, 16.0);
        }
        if let Some(&cached) = self.reader_aspect_cache.get(&entry.path) {
            return cached;
        }
        if let Some(thumb) = self.cache.get_thumb(&entry.path) {
            let sz = thumb.size(0);
            let w = sz.width.0.max(1) as f32;
            let h = sz.height.0.max(1) as f32;
            return (h / w).clamp(0.2, 16.0);
        }
        1.35
    }

    pub fn reader_flow_item_height(&self, idx: usize, col_w: f32) -> f32 {
        (col_w * self.reader_entry_aspect(idx)).round().max(40.0)
    }

    pub fn reader_record_window_aspects(&mut self) {
        let len = self.entries.len();
        if len == 0 {
            return;
        }
        let cur = self.current_index.unwrap_or(0).min(len - 1);
        let is_flow = matches!(
            self.config.reading_mode,
            crate::reader_mode::ReadingMode::VerticalFlow
                | crate::reader_mode::ReadingMode::WebtoonSeamless
        );
        let col_w = self.reader_flow_col_w(self.reader_last_canvas_w.max(320.0));
        let mut delta_above = 0.0f32;
        let start = cur.saturating_sub(8);
        let end = (cur + 12).min(len);
        for idx in start..end {
            let path = &self.entries[idx].path;
            let dims = self.cache.peek_render_dims(path).map(|(_, w, h)| (w, h));
            if let Some((w, h)) = dims {
                let new_aspect = (h as f32 / w.max(1) as f32).clamp(0.2, 16.0);
                let old_aspect = self.reader_aspect_cache.get(path).copied().unwrap_or(1.35);
                if (new_aspect - old_aspect).abs() > 1e-3 {
                    if is_flow && idx < cur {
                        let old_h = (col_w * old_aspect).round().max(40.0);
                        let new_h = (col_w * new_aspect).round().max(40.0);
                        delta_above += new_h - old_h;
                    }
                    self.reader_aspect_cache.insert(path.clone(), new_aspect);
                }
            }
        }
        // Compensate scroll offset when an item above `cur` finishes async decoding so the
        // anchored viewport page does not jump downward/upward mid-read.
        if is_flow && delta_above.abs() >= 1.0 {
            let cur_y = (-f32::from(self.reader_flow_scroll.offset().y)).max(0.0);
            let next_y = (cur_y + delta_above).max(0.0);
            self.reader_flow_scroll
                .set_offset(gpui::point(gpui::px(0.0), gpui::px(-next_y)));
        }
    }

    /// Scrolls the virtualized vertical/webtoon container directly to `target_idx`.
    pub fn reader_scroll_to_index(&self, target_idx: usize) {
        let len = self.entries.len();
        if len == 0 {
            return;
        }
        let seamless = self.config.reading_mode == crate::reader_mode::ReadingMode::WebtoonSeamless;
        let gap = if seamless { 0.0 } else { 16.0 };
        let pad_top = if seamless { 0.0 } else { 16.0 };
        let col_w = self.reader_flow_col_w(self.reader_last_canvas_w.max(320.0));
        let clamped = target_idx.min(len - 1);
        let mut y = pad_top;
        for idx in 0..clamped {
            y += self.reader_flow_item_height(idx, col_w) + gap;
        }
        self.reader_flow_scroll
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(-y)));
    }

    pub fn reader_scroll_by(&mut self, delta_y: f32, cx: &mut Context<Self>) {
        let cur_y = (-f32::from(self.reader_flow_scroll.offset().y)).max(0.0);
        let max_y = f32::from(self.reader_flow_scroll.max_offset().y).abs();
        let next_y = if max_y > 0.0 {
            (cur_y + delta_y).clamp(0.0, max_y)
        } else {
            (cur_y + delta_y).max(0.0)
        };
        self.reader_flow_scroll
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(-next_y)));
        cx.notify();
    }

    /// Lightweight scroll-driven focus update: advances the virtualized decode/pin window
    /// without bumping generation or stalling in-flight neighbor decodes.
    pub fn reader_sync_scroll_focus(
        &mut self,
        canvas_w: f32,
        canvas_h: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let len = self.entries.len();
        if len == 0 {
            return;
        }
        let seamless = self.config.reading_mode == crate::reader_mode::ReadingMode::WebtoonSeamless;
        let gap = if seamless { 0.0 } else { 16.0 };
        let pad_top = if seamless { 0.0 } else { 16.0 };
        let col_w = self.reader_flow_col_w(canvas_w);
        let scroll_y = (-f32::from(self.reader_flow_scroll.offset().y)).max(0.0);
        let probe_y = scroll_y + canvas_h * 0.35;

        let mut acc = pad_top;
        let mut vis_idx = len - 1;
        for idx in 0..len {
            let h = self.reader_flow_item_height(idx, col_w);
            if probe_y < acc + h + gap * 0.5 {
                vis_idx = idx;
                break;
            }
            acc += h + gap;
        }

        if self.current_index != Some(vis_idx) {
            self.current_index = Some(vis_idx);
            self.active_image = None;
            self.active_image_path = None;
            self.reader_record_window_aspects();
            self.reader_prefetch_flow_soft(window, cx);
        }
    }

    pub fn reader_sync_focus_from_render(
        &mut self,
        vis_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.current_index != Some(vis_idx) && vis_idx < self.entries.len() {
            self.current_index = Some(vis_idx);
            self.active_image = None;
            self.active_image_path = None;
            self.reader_record_window_aspects();
            self.reader_prefetch_flow_soft(window, cx);
        }
    }

    pub fn reader_zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        let mut next = (self.reader_zoom * factor).clamp(0.35, 3.0);
        if (next - 1.0).abs() < 0.03 {
            next = 1.0;
        }
        self.reader_zoom = next;
        let pct = (next * 100.0).round() as u32;
        self.show_zoom_hud(format!("{pct}%"), cx);
        cx.notify();
    }

    pub fn reader_reset_zoom(&mut self, cx: &mut Context<Self>) {
        self.reader_zoom = 1.0;
        self.show_zoom_hud("100%", cx);
        cx.notify();
    }

    pub fn cycle_reading_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.config.reading_mode.next();
        self.set_reading_mode(next, window, cx);
    }

    pub fn toggle_reading_direction(&mut self, cx: &mut Context<Self>) {
        if self.is_reader_multi_mode()
            && matches!(
                self.config.reading_mode,
                crate::reader_mode::ReadingMode::VerticalFlow
                    | crate::reader_mode::ReadingMode::WebtoonSeamless
            )
        {
            let mode_name = self.config.reading_mode.label();
            self.show_toast(
                if is_en() {
                    format!(
                        "{mode_name} mode scrolls vertically and does not use LTR/RTL direction"
                    )
                } else {
                    format!("{mode_name}模式为纵向浏览，不支持切换左右翻页方向")
                },
                cx,
            );
            return;
        }
        self.config.reading_direction = self.config.reading_direction.toggle();
        self.config.save();
        self.show_toast(
            if is_en() {
                format!(
                    "Reading direction: {}",
                    self.config.reading_direction.short_label()
                )
            } else {
                format!("翻页方向: {}", self.config.reading_direction.short_label())
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_reader_cover_single(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_reader_multi_mode()
            && self.config.reading_mode != crate::reader_mode::ReadingMode::DoublePage
        {
            self.show_toast(
                tr(
                    "封面单页对齐仅在双页对开模式下生效",
                    "Single cover page only applies in Two-Page Spread mode",
                ),
                cx,
            );
            return;
        }
        self.config.reader_cover_single = !self.config.reader_cover_single;
        self.config.save();
        self.reader_prefetch_active(Some(window), cx);
        self.show_toast(
            if self.config.reader_cover_single {
                tr("双页封面单页对齐: 开启", "Single cover page: On")
            } else {
                tr("双页封面单页对齐: 关闭", "Single cover page: Off")
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_reader_wide_solo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.reader_wide_solo = !self.config.reader_wide_solo;
        self.config.save();
        self.reader_prefetch_active(Some(window), cx);
        self.show_toast(
            if self.config.reader_wide_solo {
                tr("横向跨页宽图自动独占: 开启", "Wide spreads solo: On")
            } else {
                tr("横向跨页宽图自动独占: 关闭", "Wide spreads solo: Off")
            },
            cx,
        );
        cx.notify();
    }

    pub fn set_reader_flow_width_pct(&mut self, pct: u8, cx: &mut Context<Self>) {
        self.config.reader_flow_width_pct = pct.clamp(50, 100);
        self.config.save();
        cx.notify();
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
            self.show_toast(tr("播放动画", "Playing animation"), cx);
        } else {
            self.show_toast(tr("已暂停动画", "Animation paused"), cx);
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
        self.grading_proxy_cache = None;
        if !self.transform.is_identity() {
            let (new_img, w, h) = apply_view_transform(&base, self.transform);
            self.transformed_override = Some((new_img, w, h));
        }
        self.rebuild_diag_override(window, cx);
        self.sampled_color = None;
        cx.notify();
    }

    pub fn active_quality_note(&mut self) -> Option<String> {
        let path = self.current_entry()?.path.clone();
        let active = self.active_image.as_ref()?;
        if active.meta.is_animated {
            return None;
        }
        let (w, h) = (active.width, active.height);
        if let Some((ref cp, cw, ch, ref cached)) = self.active_quality_note
            && cp == &path
            && cw == w
            && ch == h
        {
            return cached.clone();
        }
        let note = active.render_image.as_bytes(0).and_then(|bytes| {
            crate::color::analyze_quality_note(bytes, w, h, active.meta.raw_is_preview)
        });
        self.active_quality_note = Some((path, w, h, note.clone()));
        note
    }

    pub fn is_lut_effect_active(&self) -> bool {
        self.active_lut.is_some() && self.lut_enabled && self.lut_strength > 1e-4
    }

    pub fn has_any_grading_or_lut(&self) -> bool {
        self.active_lut.is_some() || !self.color_grading.is_identity()
    }

    pub fn is_grading_or_lut_active(&self) -> bool {
        self.lut_enabled && (self.is_lut_effect_active() || !self.color_grading.is_identity())
    }

    pub fn active_video_cube_lut_path(&self) -> Option<String> {
        if !self.lut_enabled {
            return None;
        }
        self.active_lut
            .as_ref()?
            .ensure_cube_path_for_video()
            .map(|p| p.to_string_lossy().into_owned())
    }

    /// Atomically bumps `diag_gen` (cancelling any in-flight Stage-2 full-res grading job).
    pub(super) fn bump_diag_gen(&mut self) -> u64 {
        self.diag_gen = self.diag_gen.wrapping_add(1);
        self.diag_gen_atomic
            .store(self.diag_gen, std::sync::atomic::Ordering::Release);
        self.diag_gen
    }

    /// Cancels in-flight grading jobs, drops GPU `diag_override`, clears proxy cache & WB picker.
    pub(super) fn clear_grading_override(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.bump_diag_gen();
        self.stage2_grading_pending = false;
        self.grading_proxy_cache = None;
        self.active_grading_slider = None;
        self.wb_picker_active = false;
        if let Some((old, _, _)) = self.diag_override.take() {
            cx.drop_image(old, Some(window));
        }
    }

    pub fn rebuild_diag_override(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let diag_gen = self.bump_diag_gen();

        let grade_or_lut_active = self.is_grading_or_lut_active();
        if !self.is_single_pro_mode()
            || (!self.diag.is_any() && !grade_or_lut_active)
            || self.is_active_video()
        {
            self.stage2_grading_pending = false;
            if let Some((old, _, _)) = self.diag_override.take() {
                cx.drop_image(old, Some(window));
            }
            return;
        }
        let (src_img, w, h) = if let Some((ov, w, h)) = &self.transformed_override {
            (ov.clone(), *w, *h)
        } else if let Some(d) = &self.active_image {
            (d.render_image.clone(), d.width, d.height)
        } else {
            self.stage2_grading_pending = false;
            if let Some((old, _, _)) = self.diag_override.take() {
                cx.drop_image(old, Some(window));
            }
            return;
        };
        let Some(bytes) = src_img.as_bytes(0) else {
            return;
        };

        const INTERACTIVE_PROXY_MAX_EDGE: u32 = 1600;
        let split = self.lut_split_compare.then_some(0.5);
        let grading = self.color_grading;
        let active_lut = self.active_lut.clone();
        let lut_strength = self.lut_strength;
        let diag = self.diag;

        let render_grade_buf = |buf: &[u8], bw: u32, bh: u32| -> Option<Arc<RenderImage>> {
            let mut lut_buf = if grade_or_lut_active {
                crate::lut::apply_grading_and_lut_to_bgra_copy(
                    buf,
                    bw,
                    bh,
                    &grading,
                    active_lut.as_deref(),
                    lut_strength,
                    split,
                )
            } else {
                None
            };
            if diag.is_any() {
                if let Some(ref mut owned) = lut_buf {
                    crate::color::apply_diagnostic_in_place(owned, bw, bh, diag);
                    let img = image::RgbaImage::from_raw(bw, bh, lut_buf.take()?)?;
                    Some(Arc::new(RenderImage::new(smallvec::smallvec![
                        image::Frame::new(img)
                    ])))
                } else {
                    crate::color::render_diagnostic_frame(buf, bw, bh, diag)
                }
            } else if let Some(out) = lut_buf
                && let Some(img) = image::RgbaImage::from_raw(bw, bh, out)
            {
                Some(Arc::new(RenderImage::new(smallvec::smallvec![
                    image::Frame::new(img)
                ])))
            } else {
                None
            }
        };

        if w.max(h) > INTERACTIVE_PROXY_MAX_EDGE {
            // Stage 1: instant (<4ms) interactive preview using cached <=1600px proxy keyed by GPUI ImageId
            let src_id = src_img.id;
            let need_rebuild_proxy = !matches!(
                self.grading_proxy_cache,
                Some((id, _, _, _)) if id == src_id
            );
            if need_rebuild_proxy {
                self.grading_proxy_cache =
                    crate::lut::downsample_bgra_fast(bytes, w, h, INTERACTIVE_PROXY_MAX_EDGE)
                        .map(|(pw, ph, pbytes)| (src_id, pw, ph, Arc::new(pbytes)));
            }
            if let Some((_, pw, ph, pbytes)) = &self.grading_proxy_cache
                && let Some(ov) = render_grade_buf(pbytes.as_slice(), *pw, *ph)
                && let Some((old, _, _)) = self.diag_override.replace((ov, w, h))
            {
                cx.drop_image(old, Some(window));
            }

            // Stage 2: single-flight, debounced, cancellable async full-resolution refinement
            self.stage2_grading_pending = true;
            self.schedule_stage2_full_res_grading(diag_gen, window, cx);
            return;
        }

        // Small/medium images (<=1600px): grade directly at full resolution
        self.stage2_grading_pending = false;
        if let Some(ov) = render_grade_buf(bytes, w, h) {
            if let Some((old, _, _)) = self.diag_override.replace((ov, w, h)) {
                cx.drop_image(old, Some(window));
            }
        } else if let Some((old, _, _)) = self.diag_override.take() {
            cx.drop_image(old, Some(window));
        }
    }

    fn schedule_stage2_full_res_grading(
        &mut self,
        diag_gen: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.stage2_grading_in_flight {
            // An earlier Stage-2 job is already aborting on `diag_gen_atomic`; it will re-trigger on exit.
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(160))
                .await;

            // Atomically claim the single-flight slot and snapshot current state
            let snapshot = this
                .update(cx, |this, _| {
                    if this.diag_gen != diag_gen
                        || !this.stage2_grading_pending
                        || this.stage2_grading_in_flight
                    {
                        return None;
                    }
                    let grade_or_lut_active = this.is_grading_or_lut_active();
                    if !this.is_single_pro_mode()
                        || (!this.diag.is_any() && !grade_or_lut_active)
                        || this.is_active_video()
                    {
                        this.stage2_grading_pending = false;
                        return None;
                    }
                    let (src_img, w, h) = if let Some((ov, w, h)) = &this.transformed_override {
                        (ov.clone(), *w, *h)
                    } else if let Some(d) = &this.active_image {
                        (d.render_image.clone(), d.width, d.height)
                    } else {
                        this.stage2_grading_pending = false;
                        return None;
                    };
                    this.stage2_grading_in_flight = true;
                    this.stage2_grading_pending = false;
                    Some((
                        src_img,
                        w,
                        h,
                        grade_or_lut_active,
                        this.color_grading,
                        this.active_lut.clone(),
                        this.lut_strength,
                        this.lut_split_compare.then_some(0.5),
                        this.diag,
                        Arc::clone(&this.diag_gen_atomic),
                    ))
                })
                .ok()
                .flatten();

            let Some((
                src_img,
                w,
                h,
                grade_or_lut_active,
                grading,
                active_lut,
                lut_strength,
                split,
                diag,
                gen_atom,
            )) = snapshot
            else {
                return;
            };

            let full_ov = cx
                .background_executor()
                .spawn(async move {
                    let full_bytes = src_img.as_bytes(0)?;
                    let mut lut_buf = if grade_or_lut_active {
                        crate::lut::apply_grading_and_lut_to_bgra_copy_cancellable(
                            full_bytes,
                            w,
                            h,
                            &grading,
                            active_lut.as_deref(),
                            lut_strength,
                            split,
                            Some((&gen_atom, diag_gen)),
                        )?
                    } else {
                        Vec::new()
                    };
                    if gen_atom.load(std::sync::atomic::Ordering::Relaxed) != diag_gen {
                        return None;
                    }
                    if diag.is_any() {
                        if grade_or_lut_active {
                            crate::color::apply_diagnostic_in_place(&mut lut_buf, w, h, diag);
                            let img = image::RgbaImage::from_raw(w, h, lut_buf)?;
                            Some(Arc::new(RenderImage::new(smallvec::smallvec![
                                image::Frame::new(img)
                            ])))
                        } else {
                            crate::color::render_diagnostic_frame(full_bytes, w, h, diag)
                        }
                    } else if grade_or_lut_active
                        && let Some(img) = image::RgbaImage::from_raw(w, h, lut_buf)
                    {
                        Some(Arc::new(RenderImage::new(smallvec::smallvec![
                            image::Frame::new(img)
                        ])))
                    } else {
                        None
                    }
                })
                .await;

            let _ = this.update_in(cx, |this, window, cx| {
                this.stage2_grading_in_flight = false;
                if let Some(ov) = full_ov {
                    if this.diag_gen != diag_gen {
                        cx.drop_image(ov, Some(window));
                    } else {
                        if let Some((old, _, _)) = this.diag_override.replace((ov, w, h)) {
                            cx.drop_image(old, Some(window));
                        }
                        cx.notify();
                    }
                }
                if this.stage2_grading_pending {
                    let latest_gen = this.diag_gen;
                    this.schedule_stage2_full_res_grading(latest_gen, window, cx);
                }
            });
        })
        .detach();
    }

    fn sync_active_video_lut(&mut self, cx: &mut Context<Self>) {
        let cube_path = if self.lut_enabled {
            self.active_lut
                .as_ref()
                .and_then(|l| l.ensure_cube_path_for_video())
        } else {
            None
        };
        if let Some(player) = self.active_video.as_mut() {
            if player.is_mpv() {
                let ok = player.set_image_lut(cube_path.as_deref());
                if cube_path.is_some() && !ok {
                    self.show_toast(
                        tr(
                            "当前 libmpv 不支持实时 image-lut（需 vo=gpu-next）",
                            "Current libmpv does not support live image-lut (requires vo=gpu-next)",
                        ),
                        cx,
                    );
                }
            } else if cube_path.is_some() {
                self.show_toast(
                    tr(
                        "视频 LUT 实时预览需要 libmpv 引擎（当前为 FFmpeg 兜底）",
                        "Live video LUT preview requires libmpv (currently using FFmpeg fallback)",
                    ),
                    cx,
                );
            }
        }
    }

    pub fn open_lut_panel(&mut self, cx: &mut Context<Self>) {
        if self.is_reader_multi_mode() || self.compare_active {
            self.single_only_toast(tr("3D LUT 调色面板", "3D LUT Panel"), cx);
            return;
        }
        if self.minimal_mode {
            self.minimal_mode = false;
        }
        self.inspector_tab = InspectorTab::Lut;
        self.config.show_inspector = true;
        self.config.save();
        cx.notify();
    }

    pub fn toggle_lut_panel(&mut self, cx: &mut Context<Self>) {
        if self.config.show_inspector && self.inspector_tab == InspectorTab::Lut {
            self.config.show_inspector = false;
            self.config.save();
            cx.notify();
        } else {
            self.open_lut_panel(cx);
        }
    }

    pub fn set_inspector_tab(&mut self, tab: InspectorTab, cx: &mut Context<Self>) {
        if self.inspector_tab != tab {
            self.inspector_tab = tab;
            cx.notify();
        }
    }

    pub fn apply_custom_lut(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(lut) = self.custom_luts.get(index).cloned() else {
            return;
        };
        let name = lut.display_name();
        let size = lut.size;
        self.active_lut = Some(lut);
        self.lut_enabled = true;
        self.rebuild_diag_override(window, cx);
        self.sync_active_video_lut(cx);
        self.show_toast(
            if is_en() {
                format!("Applied LUT: {name} ({size}³)")
            } else {
                format!("已套用 LUT：{name}（{size}³）")
            },
            cx,
        );
        cx.notify();
    }

    pub fn remove_custom_lut(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.custom_luts.len() {
            return;
        }
        let removed = self.custom_luts.remove(index);
        if self
            .active_lut
            .as_ref()
            .is_some_and(|cur| Arc::ptr_eq(cur, &removed))
        {
            self.active_lut = None;
            self.lut_split_compare = false;
            self.rebuild_diag_override(window, cx);
            self.sync_active_video_lut(cx);
        }
        cx.notify();
    }

    pub fn open_lut_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(
                tr(
                    "上传 3D LUT 文件（支持多选 .cube / Hald CLUT PNG）",
                    "Upload 3D LUT files (.cube / Hald CLUT PNG, multi-select)",
                )
                .into(),
            ),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && !paths.is_empty()
            {
                let loaded = cx
                    .background_executor()
                    .spawn(async move {
                        let mut ok_luts = Vec::new();
                        let mut errors = Vec::new();
                        for path in paths {
                            match crate::lut::Lut3D::load_from_path(&path) {
                                Ok(lut) => ok_luts.push(Arc::new(lut)),
                                Err(e) => errors.push(format!("{e:#}")),
                            }
                        }
                        (ok_luts, errors)
                    })
                    .await;
                let _ = this.update_in(cx, |this, window, cx| {
                    let (ok_luts, errors) = loaded;
                    if ok_luts.is_empty() {
                        if let Some(first_err) = errors.first() {
                            this.show_toast(
                                if is_en() {
                                    format!("Failed to load LUT: {first_err}")
                                } else {
                                    format!("上传 LUT 失败: {first_err}")
                                },
                                cx,
                            );
                        }
                        return;
                    }
                    let mut last_added: Option<Arc<crate::lut::Lut3D>> = None;
                    let added_count = ok_luts.len();
                    for lut in ok_luts {
                        if let Some(pos) = this.custom_luts.iter().position(|existing| {
                            existing.source_path.is_some()
                                && existing.source_path == lut.source_path
                        }) {
                            this.custom_luts[pos] = lut.clone();
                        } else {
                            this.custom_luts.push(lut.clone());
                        }
                        last_added = Some(lut);
                    }
                    this.inspector_tab = InspectorTab::Lut;
                    if this.is_single_pro_mode() {
                        this.config.show_inspector = true;
                    }
                    if added_count == 1
                        && let Some(lut) = last_added
                    {
                        let name = lut.display_name();
                        let size = lut.size;
                        this.active_lut = Some(lut);
                        this.lut_enabled = true;
                        this.rebuild_diag_override(window, cx);
                        this.sync_active_video_lut(cx);
                        this.show_toast(
                            if is_en() {
                                format!("Uploaded & applied LUT: {name} ({size}³)")
                            } else {
                                format!("已上传并套用 LUT：{name}（{size}³）")
                            },
                            cx,
                        );
                    } else {
                        this.show_toast(
                            if is_en() {
                                format!(
                                    "Uploaded {added_count} LUTs — click any in My LUTs to apply"
                                )
                            } else {
                                format!("已上传 {added_count} 个 LUT，点击列表项即可套用")
                            },
                            cx,
                        );
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn apply_lut_preset(
        &mut self,
        preset: crate::lut::LutPreset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lut = Arc::new(preset.build());
        let name = lut.display_name();
        self.active_lut = Some(lut);
        self.lut_enabled = true;
        self.lut_preset_category = preset.category();
        self.rebuild_diag_override(window, cx);
        self.sync_active_video_lut(cx);
        let msg = if is_en() {
            format!("Applied 3D LUT preset: {name}")
        } else {
            format!("已应用 3D LUT 预设：{name}")
        };
        self.show_toast(msg, cx);
        cx.notify();
    }

    pub fn set_lut_sub_tab(&mut self, tab: LutSubTab, cx: &mut Context<Self>) {
        if self.lut_sub_tab != tab {
            self.lut_sub_tab = tab;
            cx.notify();
        }
    }

    pub fn update_grading(
        &mut self,
        f: impl FnOnce(&mut crate::lut::ColorGrading),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prev = self.color_grading;
        f(&mut self.color_grading);
        if self.color_grading == prev {
            return;
        }
        if !self.color_grading.is_identity() {
            self.lut_enabled = true;
        } else if self.active_lut.is_none() {
            self.lut_split_compare = false;
        }
        self.rebuild_diag_override(window, cx);
        cx.notify();
    }

    /// Applies a `[0.0, 1.0]` slider track ratio to the captured grading slider.
    pub fn apply_grading_slider_ratio(
        &mut self,
        kind: GradingSliderKind,
        ratio: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = ratio.clamp(0.0, 1.0);
        let bipolar = r * 2.0 - 1.0;
        self.update_grading(
            |g| match kind {
                GradingSliderKind::Exposure => {
                    g.exposure = ((bipolar * 2.0).clamp(-2.0, 2.0) * 10.0).round() / 10.0;
                }
                GradingSliderKind::Contrast => {
                    g.contrast = (bipolar * 50.0).round().clamp(-50.0, 50.0) as i32;
                }
                GradingSliderKind::Highlights => {
                    g.highlights = (bipolar * 50.0).round().clamp(-50.0, 50.0) as i32;
                }
                GradingSliderKind::Shadows => {
                    g.shadows = (bipolar * 50.0).round().clamp(-50.0, 50.0) as i32;
                }
                GradingSliderKind::Dehaze => {
                    g.dehaze = (bipolar * 50.0).round().clamp(-50.0, 50.0) as i32;
                }
                GradingSliderKind::Temperature => {
                    g.temperature = (bipolar * 50.0).round().clamp(-50.0, 50.0) as i32;
                }
                GradingSliderKind::Tint => {
                    g.tint = (bipolar * 50.0).round().clamp(-50.0, 50.0) as i32;
                }
                GradingSliderKind::Vibrance => {
                    g.vibrance = (bipolar * 50.0).round().clamp(-50.0, 50.0) as i32;
                }
                GradingSliderKind::Saturation => {
                    g.saturation = (bipolar * 50.0).round().clamp(-50.0, 50.0) as i32;
                }
                GradingSliderKind::Sharpness => {
                    g.sharpness = (r * 100.0).round().clamp(0.0, 100.0) as i32;
                }
                GradingSliderKind::Curve(idx) if idx < 5 => {
                    g.curve[idx] = (bipolar * 30.0).round().clamp(-30.0, 30.0) as i32;
                }
                GradingSliderKind::Curve(_) => {}
            },
            window,
            cx,
        );
    }

    pub fn reset_grading_basic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.color_grading.is_basic_identity() {
            return;
        }
        self.color_grading.reset_basic();
        if !self.has_any_grading_or_lut() {
            self.lut_split_compare = false;
        }
        self.rebuild_diag_override(window, cx);
        self.show_toast(
            tr("已重置基础调色与锐度", "Basic grading & sharpness reset"),
            cx,
        );
        cx.notify();
    }

    pub fn reset_grading_curve(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.color_grading.is_curve_identity() {
            return;
        }
        self.color_grading.reset_curve();
        if !self.has_any_grading_or_lut() {
            self.lut_split_compare = false;
        }
        self.rebuild_diag_override(window, cx);
        self.show_toast(tr("已重置色调曲线", "Tone curve reset"), cx);
        cx.notify();
    }

    pub fn toggle_wb_picker(&mut self, cx: &mut Context<Self>) {
        if self.is_active_video() {
            return;
        }
        if !self.is_single_pro_mode() {
            self.single_only_toast(tr("白平衡吸管", "WB Eyedropper"), cx);
            return;
        }
        self.wb_picker_active = !self.wb_picker_active;
        if self.wb_picker_active {
            self.color_picker_active = false;
            self.sampled_color = None;
        }
        self.show_toast(
            if self.wb_picker_active {
                tr(
                    "白平衡吸管已开启：点击画面中的中性白/灰点校色（Esc / 右键取消）",
                    "WB Eyedropper: Click a neutral gray/white spot (Esc / Right-click to cancel)",
                )
            } else {
                tr("白平衡吸管已关闭", "WB Eyedropper: Off")
            },
            cx,
        );
        cx.notify();
    }

    pub fn pick_white_balance_at(
        &mut self,
        vx: f32,
        vy: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_active_video() {
            self.wb_picker_active = false;
            cx.notify();
            return;
        }
        let (rx, ry, rw, rh, _) = self.last_rect;
        if rw <= 0.0 || rh <= 0.0 || vx < rx || vy < ry || vx >= rx + rw || vy >= ry + rh {
            self.wb_picker_active = false;
            self.show_toast(tr("已取消白平衡取色", "WB pick canceled"), cx);
            cx.notify();
            return;
        }
        let u = ((vx - rx) / rw).clamp(0.0, 0.999999);
        let v = ((vy - ry) / rh).clamp(0.0, 0.999999);
        let Some((src_img, w, h)) = self
            .transformed_override
            .as_ref()
            .map(|(ov, w, h)| (ov.clone(), *w, *h))
            .or_else(|| {
                self.active_image
                    .as_ref()
                    .map(|d| (d.render_image.clone(), d.width, d.height))
            })
        else {
            self.wb_picker_active = false;
            cx.notify();
            return;
        };
        let Some(bytes) = src_img.as_bytes(0) else {
            self.wb_picker_active = false;
            cx.notify();
            return;
        };
        let px_x = (u * w as f32) as u32;
        let px_y = (v * h as f32) as u32;
        self.wb_picker_active = false;
        if let Some((temp, tint, rgb)) = crate::lut::estimate_wb_from_point(bytes, w, h, px_x, px_y)
        {
            self.color_grading.temperature = temp;
            self.color_grading.tint = tint;
            if self.has_any_grading_or_lut() {
                self.lut_enabled = true;
            }
            self.lut_sub_tab = LutSubTab::Adjust;
            self.rebuild_diag_override(window, cx);
            let hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
            let msg = if is_en() {
                format!("WB calibrated from {hex} (Temp {temp:+} · Tint {tint:+})")
            } else {
                format!("已按取色点 {hex} 校正白平衡（色温 {temp:+} · 色调 {tint:+}）")
            };
            self.show_toast(msg, cx);
        }
        cx.notify();
    }

    pub fn apply_auto_white_balance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_active_video() {
            return;
        }
        let Some((src_img, w, h)) = self
            .transformed_override
            .as_ref()
            .map(|(ov, w, h)| (ov.clone(), *w, *h))
            .or_else(|| {
                self.active_image
                    .as_ref()
                    .map(|d| (d.render_image.clone(), d.width, d.height))
            })
        else {
            return;
        };
        let Some(bytes) = src_img.as_bytes(0) else {
            return;
        };
        let (temp, tint) = crate::lut::estimate_auto_white_balance(bytes, w, h);
        self.color_grading.temperature = temp;
        self.color_grading.tint = tint;
        if self.has_any_grading_or_lut() {
            self.lut_enabled = true;
        }
        self.rebuild_diag_override(window, cx);
        let msg = if temp == 0 && tint == 0 {
            tr(
                "白平衡已接近中性，无需调整",
                "White balance is already near neutral",
            )
            .to_string()
        } else if is_en() {
            format!("Auto WB applied (Temp {temp:+} · Tint {tint:+})")
        } else {
            format!("已自动校正白平衡（色温 {temp:+} · 色调 {tint:+}）")
        };
        self.show_toast(msg, cx);
        cx.notify();
    }

    pub fn apply_auto_color(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_active_video() {
            return;
        }
        let Some((src_img, w, h)) = self
            .transformed_override
            .as_ref()
            .map(|(ov, w, h)| (ov.clone(), *w, *h))
            .or_else(|| {
                self.active_image
                    .as_ref()
                    .map(|d| (d.render_image.clone(), d.width, d.height))
            })
        else {
            return;
        };
        let Some(bytes) = src_img.as_bytes(0) else {
            return;
        };
        let cleared_lut = self.active_lut.take().is_some();
        let prev_sharpness = self.color_grading.sharpness;
        let mut auto = crate::lut::estimate_auto_color(bytes, w, h);
        auto.sharpness = prev_sharpness;
        self.color_grading = auto;
        if self.has_any_grading_or_lut() {
            self.lut_enabled = true;
        }
        self.lut_sub_tab = LutSubTab::Adjust;
        self.rebuild_diag_override(window, cx);
        let lut_note_zh = if cleared_lut {
            " · 已关闭 3D LUT"
        } else {
            ""
        };
        let lut_note_en = if cleared_lut {
            " · 3D LUT cleared"
        } else {
            ""
        };
        let msg = if auto.is_identity() {
            if is_en() {
                format!("Tone & white balance are already well balanced{lut_note_en}")
            } else {
                format!("画面影调与白平衡已较为均衡{lut_note_zh}")
            }
        } else if is_en() {
            format!(
                "Auto Color applied (Exp {:+.1} · Temp {:+} · Tint {:+} · Con {:+}{lut_note_en})",
                auto.exposure, auto.temperature, auto.tint, auto.contrast
            )
        } else {
            format!(
                "一键自动调色完成（曝光 {:+.1} · 色温 {:+} · 色调 {:+} · 对比 {:+}{lut_note_zh}）",
                auto.exposure, auto.temperature, auto.tint, auto.contrast
            )
        };
        self.show_toast(msg, cx);
        cx.notify();
    }

    pub fn reset_all_grading_and_lut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_any_grading_or_lut() {
            return;
        }
        self.active_lut = None;
        self.color_grading = crate::lut::ColorGrading::default();
        self.lut_split_compare = false;
        self.rebuild_diag_override(window, cx);
        self.sync_active_video_lut(cx);
        self.show_toast(tr("已重置全部调色与 LUT", "All grading & LUT reset"), cx);
        cx.notify();
    }

    pub fn toggle_lut_enabled(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_any_grading_or_lut() {
            return;
        }
        self.lut_enabled = !self.lut_enabled;
        self.rebuild_diag_override(window, cx);
        self.sync_active_video_lut(cx);
        self.show_toast(
            if self.lut_enabled {
                tr("已启用调色与 LUT 预览", "Grading & LUT Preview: On")
            } else {
                tr(
                    "已切换为原图对比（调色/LUT 暂停）",
                    "Original Preview (Grading & LUT bypassed)",
                )
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_lut_split_compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_any_grading_or_lut() {
            return;
        }
        self.lut_split_compare = !self.lut_split_compare;
        if self.lut_split_compare {
            self.lut_enabled = true;
        }
        self.rebuild_diag_override(window, cx);
        self.show_toast(
            if self.lut_split_compare {
                tr(
                    "已开启分屏对比（左=原图 · 右=调色后）",
                    "Split Compare: On (Left = Original · Right = Graded)",
                )
            } else {
                tr("已关闭分屏对比", "Split Compare: Off")
            },
            cx,
        );
        cx.notify();
    }

    pub fn set_lut_strength(&mut self, strength: f32, window: &mut Window, cx: &mut Context<Self>) {
        let clamped = (strength.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        if (self.lut_strength - clamped).abs() < 1e-4 {
            return;
        }
        self.lut_strength = clamped;
        if clamped > 0.0 {
            self.lut_enabled = true;
        }
        self.rebuild_diag_override(window, cx);
        cx.notify();
    }

    /// Toggles a camera RAW file between fast camera-embedded JPEG preview and true sensor RAW
    /// demosaicing (`flashraw`), stripping camera-baked looks before LUT grading & export.
    pub fn toggle_raw_sensor_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.current_entry() else {
            return;
        };
        if !crate::folder::is_supported_raw(&entry.path) {
            return;
        }
        let path = entry.path.clone();
        if self.raw_sensor_decoding_path.as_deref() == Some(path.as_path()) {
            return;
        }
        let currently_preview = self
            .active_image
            .as_ref()
            .is_none_or(|d| d.meta.raw_is_preview);

        // Switching back to camera preview can immediately reuse the cached preview when present.
        if !currently_preview
            && let Some(cached) = self.cache.get(&path)
            && cached.meta.raw_is_preview
        {
            if let Some(old) = self.active_image.take()
                && self.active_image_true_raw_user
            {
                cx.drop_image(old.render_image, Some(window));
            }
            if let Some((old_ov, _, _)) = self.transformed_override.take() {
                cx.drop_image(old_ov, Some(window));
            }
            self.grading_proxy_cache = None;
            self.active_image_true_raw_user = false;
            self.active_image_path = Some(path);
            if !self.transform.is_identity() {
                let (ov, tw, th) = apply_view_transform(&cached, self.transform);
                self.transformed_override = Some((ov, tw, th));
            }
            self.active_image = Some(cached);
            self.active_quality_note = None;
            self.rebuild_diag_override(window, cx);
            self.show_toast(
                tr("已切回机内预览", "Switched back to camera-embedded preview"),
                cx,
            );
            cx.notify();
            return;
        }

        self.raw_sensor_decoding_path = Some(path.clone());
        self.show_toast(
            if currently_preview {
                tr(
                    "正在解码真 RAW 传感器底片…",
                    "Decoding true RAW sensor data…",
                )
            } else {
                tr("正在切回机内预览…", "Switching back to camera preview…")
            },
            cx,
        );
        cx.notify();

        let target_true_raw = currently_preview;
        cx.spawn_in(window, async move |this, cx| {
            let decoded = cx
                .background_executor()
                .spawn(async move {
                    if target_true_raw {
                        crate::decoder::decode_raw_sensor_image(&path, Some(MAX_DISPLAY_DIM))
                            .map(|img| (path, img))
                            .map_err(|e| format!("{e:#}"))
                    } else {
                        crate::decoder::decode_full(&path)
                            .map(|img| (path, img))
                            .map_err(|e| format!("{e:#}"))
                    }
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                match decoded {
                    Ok((done_path, img)) => {
                        if this.raw_sensor_decoding_path.as_deref() == Some(done_path.as_path()) {
                            this.raw_sensor_decoding_path = None;
                        }
                        let still_same = this
                            .current_entry()
                            .is_some_and(|e| e.path == done_path);
                        if !still_same {
                            cx.drop_image(img.render_image, Some(window));
                            cx.notify();
                            return;
                        }
                        // Prevent a still-running Stage-1 preview decode from overwriting True RAW.
                        this.loading_active = false;
                        this.loading_badge_visible = false;
                        this.pending_active_decode = None;
                        let _ = this.cache.bump_generation();

                        if let Some(old) = this.active_image.take()
                            && this.active_image_true_raw_user
                        {
                            cx.drop_image(old.render_image, Some(window));
                        }
                        if let Some((old_ov, _, _)) = this.transformed_override.take() {
                            cx.drop_image(old_ov, Some(window));
                        }
                        this.grading_proxy_cache = None;
                        let (ow, oh, ms) = (img.meta.orig_width, img.meta.orig_height, img.meta.decode_ms);
                        if !this.transform.is_identity() {
                            let (ov, tw, th) = apply_view_transform(&img, this.transform);
                            this.transformed_override = Some((ov, tw, th));
                        }
                        this.active_image = Some(img);
                        this.active_image_path = Some(done_path);
                        this.active_image_true_raw_user = target_true_raw;
                        this.active_quality_note = None;
                        this.rebuild_diag_override(window, cx);
                        let msg = if target_true_raw {
                            if is_en() {
                                format!("True RAW sensor ready ({ow}×{oh} · {ms:.0} ms) — clean base for LUT")
                            } else {
                                format!("已还原真 RAW 底片（{ow}×{oh} · {ms:.0} ms），可直接套用 LUT 调色与导出")
                            }
                        } else if is_en() {
                            "Switched back to camera-embedded preview".to_string()
                        } else {
                            "已切回机内预览".to_string()
                        };
                        this.show_toast(msg, cx);
                        cx.notify();
                    }
                    Err(e) => {
                        this.raw_sensor_decoding_path = None;
                        this.show_toast(
                            if is_en() {
                                format!("True RAW decode failed: {e}")
                            } else {
                                format!("真 RAW 解码失败: {e}")
                            },
                            cx,
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn clear_lut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_lut.is_none() {
            return;
        }
        self.active_lut = None;
        if self.color_grading.is_identity() {
            self.lut_split_compare = false;
        }
        self.rebuild_diag_override(window, cx);
        self.sync_active_video_lut(cx);
        self.show_toast(tr("已清除 3D LUT 滤镜", "3D LUT cleared"), cx);
        cx.notify();
    }

    pub fn toggle_diag_exposure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_single_pro_mode() {
            self.single_only_toast(tr("曝光预警", "Exposure Warning"), cx);
            return;
        }
        self.diag.exposure_warning = !self.diag.exposure_warning;
        self.rebuild_diag_override(window, cx);
        self.show_toast(
            if self.diag.exposure_warning {
                tr(
                    "已开启曝光预警（红=过曝 · 蓝=死黑）",
                    "Exposure Warning: On (Red = blown · Blue = crushed)",
                )
            } else {
                tr("已关闭曝光预警", "Exposure Warning: Off")
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_diag_focus_peaking(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_single_pro_mode() {
            self.single_only_toast(tr("对焦峰值", "Focus Peaking"), cx);
            return;
        }
        self.diag.focus_peaking = !self.diag.focus_peaking;
        self.rebuild_diag_override(window, cx);
        self.show_toast(
            if self.diag.focus_peaking {
                tr(
                    "已开启对焦峰值（绿边=清晰合焦区）",
                    "Focus Peaking: On (Green = sharp edges)",
                )
            } else {
                tr("已关闭对焦峰值", "Focus Peaking: Off")
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_diag_shadow_boost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_single_pro_mode() {
            self.single_only_toast(tr("暗部提亮", "Shadow Boost"), cx);
            return;
        }
        self.diag.shadow_boost = !self.diag.shadow_boost;
        self.rebuild_diag_override(window, cx);
        self.show_toast(
            if self.diag.shadow_boost {
                tr(
                    "已开启暗部临时提亮（仅预览，不改原图）",
                    "Shadow Boost: On (preview only)",
                )
            } else {
                tr("已关闭暗部临时提亮", "Shadow Boost: Off")
            },
            cx,
        );
        cx.notify();
    }

    pub fn video_tracks(&self) -> (Vec<MpvTrack>, Vec<MpvTrack>) {
        let Some(player) = &self.active_video else {
            return (Vec::new(), Vec::new());
        };
        let mut audio = Vec::new();
        let mut subs = Vec::new();
        for t in player.list_tracks() {
            match t.kind {
                MpvTrackKind::Audio => audio.push(t),
                MpvTrackKind::Sub => subs.push(t),
            }
        }
        (audio, subs)
    }

    pub fn video_set_audio_track(&mut self, aid: i64, cx: &mut Context<Self>) {
        if let Some(player) = self.active_video.as_mut() {
            if player.set_audio_track(aid) {
                self.show_toast(
                    if is_en() {
                        format!("Switched to audio track #{aid}")
                    } else {
                        format!("已切换音轨 #{aid}")
                    },
                    cx,
                );
            }
            cx.notify();
        }
    }

    pub fn video_set_sub_track(&mut self, sid: Option<i64>, cx: &mut Context<Self>) {
        if let Some(player) = self.active_video.as_mut() {
            if player.set_sub_track(sid) {
                let msg = match sid {
                    Some(id) => {
                        if is_en() {
                            format!("Switched to subtitle #{id}")
                        } else {
                            format!("已切换字幕 #{id}")
                        }
                    }
                    None => tr("已关闭字幕", "Subtitles off").to_string(),
                };
                self.show_toast(msg, cx);
            }
            cx.notify();
        }
    }

    pub fn video_open_subtitle_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_active_mpv() {
            self.show_toast(
                tr(
                    "请先启用 libmpv 引擎以加载字幕",
                    "Enable libmpv to load subtitles",
                ),
                cx,
            );
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                tr(
                    "选择外挂字幕文件 (.srt / .ass / .vtt)",
                    "Select Subtitle File (.srt / .ass / .vtt)",
                )
                .into(),
            ),
        });
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(sub_path) = paths.into_iter().next()
            {
                let _ = weak_win.update(cx, |_, _window, cx| {
                    let _ = this.update(cx, |t, cx| {
                        if let Some(player) = t.active_video.as_mut() {
                            match player.add_external_subtitle(&sub_path) {
                                Ok(()) => {
                                    let name = sub_path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_default();
                                    t.show_toast(
                                        if is_en() {
                                            format!("Loaded subtitle: {name}")
                                        } else {
                                            format!("已加载字幕: {name}")
                                        },
                                        cx,
                                    );
                                }
                                Err(e) => t.show_toast(
                                    if is_en() {
                                        format!("Failed to load subtitle: {e}")
                                    } else {
                                        format!("字幕加载失败: {e}")
                                    },
                                    cx,
                                ),
                            }
                            cx.notify();
                        }
                    });
                });
            }
        })
        .detach();
    }

    pub fn video_ab_loop_step(&mut self, cx: &mut Context<Self>) {
        let Some(player) = self.active_video.as_mut() else {
            return;
        };
        if let Some(msg) = player.ab_loop_step() {
            self.show_toast(msg, cx);
            cx.notify();
        } else {
            self.show_toast(
                tr(
                    "当前处于 FFmpeg 兜底模式，A-B 循环需使用 libmpv",
                    "Currently in FFmpeg fallback; A-B loop requires libmpv",
                ),
                cx,
            );
        }
    }

    pub fn video_screenshot_lossless(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.current_entry() else {
            return;
        };
        if !self.is_active_video() {
            return;
        }
        let (parent_dir, stem) = if entry.is_stream() {
            let base_dir = std::env::var_os("USERPROFILE")
                .map(|p| PathBuf::from(p).join("Pictures"))
                .filter(|p| p.is_dir())
                .or_else(|| {
                    std::env::var_os("USERPROFILE")
                        .map(|p| PathBuf::from(p).join("Desktop"))
                        .filter(|p| p.is_dir())
                })
                .unwrap_or_else(std::env::temp_dir);
            let sanitized: String = entry
                .name
                .chars()
                .map(|c| {
                    if c.is_control()
                        || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                    {
                        '_'
                    } else {
                        c
                    }
                })
                .take(64)
                .collect();
            let clean = sanitized.trim_matches(|c| c == '_' || c == ' ' || c == '.');
            let stem = if clean.is_empty() {
                "stream".to_string()
            } else {
                clean.to_string()
            };
            (base_dir, stem)
        } else {
            let stem = entry
                .path
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("video")
                .to_string();
            let parent_dir = entry
                .path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(std::env::temp_dir);
            (parent_dir, stem)
        };
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut out_path = parent_dir.join(format!("{stem}_shot_{ts}.png"));
        let mut suffix = 1u32;
        while out_path.exists() && suffix < 100 {
            out_path = parent_dir.join(format!("{stem}_shot_{ts}_{suffix}.png"));
            suffix += 1;
        }

        let res = if let Some(ActiveVideoPlayer::Mpv(mpv)) = self.active_video.as_mut() {
            mpv.screenshot_lossless(&out_path)
        } else if let Some((frame, _, _)) = self.video_frame.clone() {
            save_frame_to_path(&frame, 0, &out_path)
        } else {
            Err(anyhow::anyhow!(
                "{}",
                tr(
                    "暂无可截取的视频画面",
                    "No video frame available to capture"
                )
            ))
        };

        match res {
            Ok(()) => {
                let name = out_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.show_toast(
                    if is_en() {
                        format!("Saved screenshot: {name}")
                    } else {
                        format!("已无损截帧: {name}")
                    },
                    cx,
                );
            }
            Err(e) => {
                self.show_toast(
                    if is_en() {
                        format!("Screenshot failed: {e}")
                    } else {
                        format!("截帧失败: {e}")
                    },
                    cx,
                );
            }
        }
    }

    pub fn rotate_cw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_single_pro_mode() {
            self.single_only_toast(tr("旋转与翻转", "Rotate & Flip"), cx);
            return;
        }
        if self.active_image.is_none() {
            self.show_toast(tr("当前没有可旋转的图片", "No image to rotate"), cx);
            return;
        }
        self.transform.rotate_cw();
        self.apply_transform_update(window, cx);
        self.show_toast(
            if is_en() {
                format!("Rotated CW → {}°", self.transform.quarter_turns * 90)
            } else {
                format!("顺时针旋转 → {}°", self.transform.quarter_turns * 90)
            },
            cx,
        );
    }

    pub fn rotate_ccw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_single_pro_mode() {
            self.single_only_toast(tr("旋转与翻转", "Rotate & Flip"), cx);
            return;
        }
        if self.active_image.is_none() {
            self.show_toast(tr("当前没有可旋转的图片", "No image to rotate"), cx);
            return;
        }
        self.transform.rotate_ccw();
        self.apply_transform_update(window, cx);
        self.show_toast(
            if is_en() {
                format!("Rotated CCW → {}°", self.transform.quarter_turns * 90)
            } else {
                format!("逆时针旋转 → {}°", self.transform.quarter_turns * 90)
            },
            cx,
        );
    }

    pub fn flip_h(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_single_pro_mode() {
            self.single_only_toast(tr("旋转与翻转", "Rotate & Flip"), cx);
            return;
        }
        if self.active_image.is_none() {
            self.show_toast(tr("当前没有可翻转的图片", "No image to flip"), cx);
            return;
        }
        self.transform.flip_h = !self.transform.flip_h;
        self.apply_transform_update(window, cx);
        self.show_toast(tr("水平翻转", "Flipped horizontally"), cx);
    }

    pub fn flip_v(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_single_pro_mode() {
            self.single_only_toast(tr("旋转与翻转", "Rotate & Flip"), cx);
            return;
        }
        if self.active_image.is_none() {
            self.show_toast(tr("当前没有可翻转的图片", "No image to flip"), cx);
            return;
        }
        self.transform.flip_v = !self.transform.flip_v;
        self.apply_transform_update(window, cx);
        self.show_toast(tr("垂直翻转", "Flipped vertically"), cx);
    }

    pub fn set_zoom_mode(&mut self, mode: ZoomMode, cx: &mut Context<Self>) {
        if self.is_reader_multi_mode() {
            match mode {
                ZoomMode::ActualSize => {
                    self.reader_zoom = 1.5;
                    self.show_zoom_hud("150%", cx);
                    cx.notify();
                }
                _ => self.reader_reset_zoom(cx),
            }
            return;
        }
        self.viewport.reset_to_mode(mode);
        if matches!(
            mode,
            ZoomMode::AutoFit
                | ZoomMode::FitWindow
                | ZoomMode::FitWidth
                | ZoomMode::FitHeight
                | ZoomMode::ActualSize
        ) {
            self.config.zoom_mode = mode;
            self.config.save();
        }
        cx.notify();
    }

    pub fn zoom_by(&mut self, factor: f32, anchor: Option<(f32, f32)>, cx: &mut Context<Self>) {
        if self.is_reader_multi_mode() {
            self.reader_zoom_by(factor, cx);
            return;
        }
        let Some((w, h)) = self.displayed_dims() else {
            return;
        };
        let (vw, vh) = self.viewport_size;
        let (ax, ay) = anchor.unwrap_or((vw * 0.5, vh * 0.5));
        self.viewport.zoom_at(
            factor,
            ax,
            ay,
            vw,
            vh,
            w,
            h,
            self.device_scale,
            self.canvas_padding(),
        );
        let pct = (self.viewport.scale * 100.0).round() as u32;
        self.show_zoom_hud(format!("{pct}%"), cx);
    }

    pub fn canvas_padding(&self) -> f32 {
        if self.show_clean_mode {
            0.0
        } else if self.minimal_mode {
            8.0
        } else {
            20.0
        }
    }

    pub fn toggle_fit_actual(&mut self, anchor: Option<(f32, f32)>, cx: &mut Context<Self>) {
        let is_zoomed_in = self.viewport.mode == ZoomMode::ActualSize
            || (self.viewport.mode == ZoomMode::Manual && self.viewport.scale >= 0.98);
        if is_zoomed_in {
            self.set_zoom_mode(ZoomMode::AutoFit, cx);
            self.show_zoom_hud(tr("适应窗口", "Fit Window"), cx);
            return;
        }

        let Some((w, h)) = self.displayed_dims() else {
            return;
        };
        let (vw, vh) = self.viewport_size;
        let padding = self.canvas_padding();
        let (_, _, _, _, old_scale) =
            self.viewport
                .compute_rect(vw, vh, w, h, self.device_scale, padding);
        if old_scale <= 0.0 {
            return;
        }
        // Zoom to 100% (1:1 device pixels); if already at/near 100% (small image), zoom to 200%.
        let target_scale = if old_scale < 0.98 { 1.0 } else { 2.0 };
        let (ax, ay) = anchor.unwrap_or((vw * 0.5, vh * 0.5));
        self.viewport.zoom_at(
            target_scale / old_scale,
            ax,
            ay,
            vw,
            vh,
            w,
            h,
            self.device_scale,
            padding,
        );
        self.show_zoom_hud(
            if (target_scale - 1.0).abs() < 0.01 {
                tr("100% · 原始大小", "100% · Actual Size")
            } else {
                "200%"
            },
            cx,
        );
    }

    pub fn toggle_lock_zoom(&mut self, cx: &mut Context<Self>) {
        if !self.is_single_pro_mode() {
            self.single_only_toast(tr("锁定缩放", "Lock Zoom"), cx);
            return;
        }
        self.config.lock_zoom = !self.config.lock_zoom;
        self.config.save();
        self.show_toast(
            if self.config.lock_zoom {
                tr("已锁定缩放比例", "Zoom locked")
            } else {
                tr("已解除缩放锁定", "Zoom unlocked")
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_slideshow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_single_pro_mode() {
            self.single_only_toast(tr("幻灯片放映", "Slideshow"), cx);
            return;
        }
        self.slideshow_active = !self.slideshow_active;
        self.slideshow_epoch = self.slideshow_epoch.wrapping_add(1);
        let epoch = self.slideshow_epoch;

        if self.slideshow_active {
            if self.entries.len() <= 1 {
                self.slideshow_active = false;
                self.show_toast(
                    tr(
                        "需要至少 2 张图片才能播放幻灯片",
                        "Need at least 2 images for slideshow",
                    ),
                    cx,
                );
                return;
            }
            let secs = self.config.slideshow_interval_secs.max(0.5);
            self.show_toast(
                if is_en() {
                    format!("Slideshow started ({secs:.1}s)")
                } else {
                    format!("幻灯片已开始 ({secs:.1}s)")
                },
                cx,
            );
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
            self.show_toast(tr("幻灯片已停止", "Slideshow stopped"), cx);
        }
        cx.notify();
    }

    pub fn cycle_checker(&mut self, cx: &mut Context<Self>) {
        self.config.checker = self.config.checker.next();
        self.config.save();
        self.show_toast(
            if is_en() {
                format!("Background: {}", self.config.checker.label())
            } else {
                format!("背景: {}", self.config.checker.label())
            },
            cx,
        );
        cx.notify();
    }

    pub fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        self.config.theme = self.config.theme.next();
        self.config.save();
        self.show_toast(
            if is_en() {
                format!("Theme: {}", self.config.theme.label())
            } else {
                format!("主题: {}", self.config.theme.label())
            },
            cx,
        );
        cx.notify();
    }

    pub fn cycle_sort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        self.config.sort_by = self.config.sort_by.next();
        self.config.save();
        sort_entries(
            &mut self.entries,
            self.config.sort_by,
            self.config.sort_desc,
        );
        if let Some(p) = cur_path
            && let Some(idx) = self.entries.iter().position(|e| e.path == p)
        {
            self.current_index = Some(idx);
            self.center_gallery_on(idx);
        }
        self.update_window_title(window);
        self.show_toast(
            if is_en() {
                format!(
                    "Sort: {} ({})",
                    self.config.sort_by.label(),
                    if self.config.sort_desc { "Desc" } else { "Asc" }
                )
            } else {
                format!(
                    "排序: {} ({})",
                    self.config.sort_by.label(),
                    if self.config.sort_desc {
                        "降序"
                    } else {
                        "升序"
                    }
                )
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_sort_order(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        self.config.sort_desc = !self.config.sort_desc;
        self.config.save();
        sort_entries(
            &mut self.entries,
            self.config.sort_by,
            self.config.sort_desc,
        );
        if let Some(p) = cur_path
            && let Some(idx) = self.entries.iter().position(|e| e.path == p)
        {
            self.current_index = Some(idx);
            self.center_gallery_on(idx);
        }
        self.update_window_title(window);
        self.show_toast(
            if self.config.sort_desc {
                tr("改为降序", "Sorted descending")
            } else {
                tr("改为升序", "Sorted ascending")
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_gallery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.compare_active
            && self.config.reading_mode == crate::reader_mode::ReadingMode::GridOverview
        {
            self.show_toast(
                tr(
                    "网格总览模式已展示全部缩略图，无需打开底部缩略图条",
                    "Grid Overview already displays all thumbnails",
                ),
                cx,
            );
            return;
        }
        self.config.show_gallery = !self.config.show_gallery;
        self.cache
            .set_derive_thumbs(!self.minimal_mode && self.config.show_gallery);
        self.config.save();
        if self.config.show_gallery
            && let Some(idx) = self.current_index
        {
            self.request_visible_thumbs(idx);
            self.center_gallery_on(idx);
            self.ensure_poll_loop(window, cx);
        }
        cx.notify();
    }

    pub fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        if !self.is_single_pro_mode() {
            self.single_only_toast(tr("信息与直方图面板", "Inspector & Histogram"), cx);
            return;
        }
        if self.config.show_inspector && self.inspector_tab != InspectorTab::Info {
            self.inspector_tab = InspectorTab::Info;
            cx.notify();
            return;
        }
        self.inspector_tab = InspectorTab::Info;
        self.config.show_inspector = !self.config.show_inspector;
        self.config.save();
        cx.notify();
    }

    pub fn close_inspector(&mut self, cx: &mut Context<Self>) {
        if self.config.show_inspector {
            self.config.show_inspector = false;
            self.config.save();
            cx.notify();
        }
    }

    pub fn toggle_grayscale(&mut self, cx: &mut Context<Self>) {
        if self.is_reader_multi_mode() {
            let key = crate::app::keymap::effective_chord(
                crate::app::keymap::AppAction::CycleReadingMode,
                &self.config.keybindings,
            )
            .format_label();
            self.show_toast(
                if is_en() {
                    format!("Grayscale preview is only available in Single Page or Compare mode; use the top mode menu or {key}")
                } else {
                    format!("灰度预览仅在单页或对比模式下可用，请通过顶部模式菜单或 {key} 切回单页")
                },
                cx,
            );
            return;
        }
        self.grayscale = !self.grayscale;
        self.show_toast(
            if self.grayscale {
                tr("灰度预览: 开", "Grayscale: On")
            } else {
                tr("灰度预览: 关", "Grayscale: Off")
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_color_picker(&mut self, cx: &mut Context<Self>) {
        if !self.is_single_pro_mode() {
            self.single_only_toast(tr("取色器", "Color Picker"), cx);
            return;
        }
        self.color_picker_active = !self.color_picker_active;
        if self.color_picker_active {
            self.wb_picker_active = false;
        } else {
            self.sampled_color = None;
        }
        self.show_toast(
            if self.color_picker_active {
                tr(
                    "取色器已开启 (左键复制 HEX)",
                    "Color Picker: On (click to copy HEX)",
                )
            } else {
                tr("取色器已关闭", "Color Picker: Off")
            },
            cx,
        );
        cx.notify();
    }

    pub fn copy_image_to_clipboard(&mut self, cx: &mut Context<Self>) {
        if !self.is_single_pro_mode() {
            self.single_only_toast(tr("复制单张图片", "Copy Image"), cx);
            return;
        }
        // Always copy from the clean base image (never baking 1600px Stage-1 proxy, split line, or diagnostic overlays).
        let base_img = if let Some((ov, _, _)) = &self.transformed_override {
            Some(ov.clone())
        } else if let Some(d) = &self.active_image {
            Some(d.render_image.clone())
        } else {
            self.displayed_image().map(|(img, _, _)| img)
        };
        let Some(base_img) = base_img else {
            self.show_toast(tr("没有可复制的图片", "No image to copy"), cx);
            return;
        };
        let src_path = self.current_entry().map(|e| e.path.clone());
        let is_true_raw = src_path
            .as_deref()
            .is_some_and(crate::folder::is_supported_raw)
            && self
                .active_image
                .as_ref()
                .is_some_and(|d| !d.meta.raw_is_preview);
        let needs_full_decode = self.active_video.is_none()
            && self.active_image.as_ref().is_some_and(|d| {
                d.is_progressive_proxy || (is_true_raw && d.meta.downscaled_for_gpu)
            });
        let transform = self.transform;
        let active_lut = if self.is_lut_effect_active() {
            self.active_lut.clone()
        } else {
            None
        };
        let active_grading = if self.lut_enabled && !self.color_grading.is_identity() {
            Some(self.color_grading)
        } else {
            None
        };
        let lut_strength = self.lut_strength;
        let frame_idx = self.current_frame;
        cx.spawn(async move |this, cx| {
            let encoded = cx
                .background_executor()
                .spawn(async move {
                    let mut target_img = if needs_full_decode {
                        if let Some(path) = src_path {
                            let full = if is_true_raw {
                                crate::decoder::decode_raw_sensor_image(&path, None)
                                    .map_err(|e| format!("{e:#}"))?
                            } else {
                                decode_full(&path).map_err(|e| format!("{e:#}"))?
                            };
                            if transform.is_identity() {
                                full.render_image
                            } else {
                                apply_view_transform(&full, transform).0
                            }
                        } else {
                            base_img
                        }
                    } else {
                        base_img
                    };
                    let mut out_frame = frame_idx;
                    if active_lut.is_some() || active_grading.is_some() {
                        target_img = crate::lut::apply_grading_and_lut_to_render_image(
                            &target_img,
                            frame_idx,
                            &active_grading.unwrap_or_default(),
                            active_lut.as_deref(),
                            lut_strength,
                        )
                        .ok_or_else(|| {
                            tr("应用调色与 LUT 失败", "Failed to apply grading & LUT").to_string()
                        })?;
                        out_frame = 0;
                    }
                    encode_frame_to_png_bytes(&target_img, out_frame).map_err(|e| format!("{e:#}"))
                })
                .await;
            let _ = this.update(cx, |this, cx| match encoded {
                Ok(png_bytes) => {
                    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
                        ImageFormat::Png,
                        png_bytes,
                    )));
                    this.show_toast(tr("图片已复制到剪贴板", "Image copied to clipboard"), cx);
                }
                Err(e) => this.show_toast(
                    if is_en() {
                        format!("Copy failed: {e}")
                    } else {
                        format!("复制失败: {e}")
                    },
                    cx,
                ),
            });
        })
        .detach();
    }

    pub fn copy_path_to_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.current_entry().map(|e| e.path.clone()) else {
            return;
        };
        self.copy_path_str(&path, cx);
    }

    pub fn copy_path_str(&mut self, path: &Path, cx: &mut Context<Self>) {
        let text = path.to_string_lossy().into_owned();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.show_toast(tr("路径已复制", "Path copied"), cx);
    }

    pub fn reveal_current(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.current_entry().map(|e| e.path.clone()) {
            self.reveal_path(&path, cx);
        }
    }

    pub fn reveal_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        if is_stream_url(path) {
            self.show_toast(
                tr(
                    "网络视频链接无本地文件路径",
                    "Network video streams have no local file path",
                ),
                cx,
            );
            return;
        }
        cx.reveal_path(path);
    }

    /// Launches the native Windows "Open With" dialog for the active media file on a
    /// background STA thread so GPUI's UI thread never stalls.
    pub fn open_with_current(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.current_entry().map(|e| e.path.clone()) else {
            return;
        };
        self.open_with_path(path, cx);
    }

    pub fn open_with_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if is_stream_url(&path) {
            self.open_external_url(&path.to_string_lossy(), cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { file_assoc::open_with_dialog(&path) })
                .await;
            if let Err(e) = res {
                let _ = this.update(cx, |t, cx| {
                    t.show_toast(format!("{e}"), cx);
                });
            }
        })
        .detach();
    }

    pub fn refresh_current_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.folder_tree.refresh();
        if self.compare_active {
            self.release_all_compare_resources(window, cx);
            let sel_paths: Vec<PathBuf> = self.compare_selection.paths().to_vec();
            for p in sel_paths {
                let dropped = self.cache.remove_path(&p);
                for img in dropped {
                    cx.drop_image(img, Some(window));
                }
            }
        }
        if let Some(dir) = self.current_dir.clone() {
            let cur_path = self.current_entry().map(|e| e.path.clone());
            if let Some(p) = cur_path.clone() {
                if self
                    .active_video
                    .as_ref()
                    .is_some_and(|v| v.path() == p.as_path())
                {
                    self.clear_active_video(window, cx);
                }
                let dropped = self.cache.remove_path(&p);
                for img in dropped {
                    cx.drop_image(img, Some(window));
                }
            }
            self.load_directory_async(dir, cur_path, false, window, cx);
            self.show_toast(tr("已刷新", "Refreshed"), cx);
            cx.notify();
        }
    }

    pub fn delete_current_to_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self
            .current_index
            .and_then(|i| self.entries.get(i))
            .map(|e| e.path.clone())
        else {
            return;
        };
        self.delete_path_to_trash(&path, window, cx);
    }

    pub fn delete_path_to_trash(
        &mut self,
        target: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if is_stream_url(target) {
            self.show_toast(
                tr(
                    "网络视频链接不支持移至回收站",
                    "Network video streams cannot be moved to Recycle Bin",
                ),
                cx,
            );
            return;
        }
        if self.compare_active {
            self.show_toast(
                tr(
                    "对比模式下请先退出对比 (C) 再删除文件",
                    "Exit Compare mode (C) before deleting files",
                ),
                cx,
            );
            return;
        }
        let Some(idx) = self.entries.iter().position(|e| e.path.as_path() == target) else {
            return;
        };
        let path = self.entries[idx].path.clone();
        let name = self.entries[idx].name.clone();
        let companion_raw = if self.config.pair_raw_jpg {
            self.entries[idx]
                .companion_raw
                .clone()
                .filter(|p| p.is_file())
        } else {
            None
        };

        // Release any active ffmpeg handles before trashing so Windows does not fail with sharing violation.
        let was_active_video = self
            .active_video
            .as_ref()
            .is_some_and(|p| p.path() == path.as_path());
        if was_active_video {
            self.clear_active_video(window, cx);
        }
        if self.compare_players.contains_key(&path) || self.compare_video_frames.contains_key(&path)
        {
            self.release_compare_video_entry(&path, window, cx);
        }

        match trash::delete(&path) {
            Ok(()) => {
                let mut raw_trashed = None;
                if let Some(raw_path) = companion_raw
                    && trash::delete(&raw_path).is_ok()
                {
                    raw_trashed = Some(raw_path);
                }
                let raw_note = if raw_trashed.is_some() {
                    tr(" (+同名 RAW)", " (+paired RAW)")
                } else {
                    ""
                };
                self.remove_paths_from_state(&path, raw_trashed.as_deref(), Some(idx), window, cx);
                self.show_toast(
                    if is_en() {
                        format!("Moved to Trash: {name}{raw_note}")
                    } else {
                        format!("已移至回收站: {name}{raw_note}")
                    },
                    cx,
                );
            }
            Err(e) => {
                if was_active_video {
                    self.select_index(idx, window, cx);
                }
                self.show_toast(
                    if is_en() {
                        format!("Delete failed: {e}")
                    } else {
                        format!("删除失败: {e}")
                    },
                    cx,
                );
            }
        }
    }

    pub fn update_color_sample(&mut self, vx: f32, vy: f32) -> bool {
        if !self.color_picker_active {
            return false;
        }
        let prev = self.sampled_color.as_ref().map(|c| (c.x, c.y, c.rgba));
        let Some((disp_img, logical_w, logical_h)) = self.displayed_image() else {
            let changed = self.sampled_color.is_some();
            self.sampled_color = None;
            return changed;
        };
        let (rx, ry, rw, rh, _) = self.last_rect;
        if rw <= 0.0 || rh <= 0.0 || vx < rx || vy < ry || vx >= rx + rw || vy >= ry + rh {
            let changed = self.sampled_color.is_some();
            self.sampled_color = None;
            return changed;
        }
        let u = ((vx - rx) / rw).clamp(0.0, 0.999999);
        let v = ((vy - ry) / rh).clamp(0.0, 0.999999);
        let tex_sz = disp_img.size(
            self.current_frame
                .min(disp_img.frame_count().saturating_sub(1)),
        );
        let tex_w = (tex_sz.width.0.max(1)) as u32;
        let tex_h = (tex_sz.height.0.max(1)) as u32;
        let sample_x = (u * tex_w as f32) as u32;
        let sample_y = (v * tex_h as f32) as u32;
        let px_x = (u * logical_w as f32) as u32;
        let px_y = (v * logical_h as f32) as u32;
        if let Some(rgba) = sample_bgra_frame(
            &disp_img,
            self.current_frame,
            tex_w,
            tex_h,
            sample_x,
            sample_y,
        ) {
            if prev == Some((px_x, px_y, rgba)) {
                return false;
            }
            let hex = if rgba[3] < 255 {
                format!(
                    "#{:02X}{:02X}{:02X}{:02X}",
                    rgba[0], rgba[1], rgba[2], rgba[3]
                )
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
            true
        } else {
            let changed = self.sampled_color.is_some();
            self.sampled_color = None;
            changed
        }
    }
}
