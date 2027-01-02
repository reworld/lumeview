use super::*;

impl LumeView {
    pub(super) fn clear_active_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((ov, _, _)) = self.transformed_override.take() {
            cx.drop_image(ov, Some(window));
        }
        if let Some(old) = self.active_image.take()
            && self.active_image_true_raw_user
        {
            cx.drop_image(old.render_image, Some(window));
        }
        self.active_image_path = None;
        self.active_image_true_raw_user = false;
        self.loading_active = false;
        self.clear_grading_override(window, cx);
        self.transform.reset();
        self.current_frame = 0;
        self.sampled_color = None;
    }

    pub(super) fn clear_active_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let frame = self.video_frame.take().map(|(img, _, _)| img);
        if let Some(mut player) = self.active_video.take() {
            if let Some(pimg) = player.take_current_image()
                && frame.as_ref().is_none_or(|f| !Arc::ptr_eq(f, &pimg))
            {
                cx.drop_image(pimg, Some(window));
            }
            match player {
                ActiveVideoPlayer::Ffmpeg(ff) => {
                    // Offload blocking `child.kill()/wait()/worker.join()` off the GPUI UI thread.
                    cx.background_executor()
                        .spawn(async move {
                            drop(ff);
                        })
                        .detach();
                }
                ActiveVideoPlayer::Mpv(mpv) => {
                    drop(mpv);
                }
            }
        }
        if let Some(img) = frame {
            cx.drop_image(img, Some(window));
        }
        self.video_error = None;
        self.video_awaiting_frame = false;
    }

    pub fn select_index(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.select_index_with_resume(index, None, false, window, cx);
    }

    pub(super) fn select_index_with_resume(
        &mut self,
        index: usize,
        mpv_resume: Option<(Duration, bool)>,
        preserve_enhance_menu: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index >= self.entries.len() {
            return;
        }
        if !preserve_enhance_menu {
            self.show_video_enhance_menu = false;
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
        self.video_error = None;
        self.current_frame = 0;
        self.sampled_color = None;

        if let Some((ov, _, _)) = self.transformed_override.take() {
            cx.drop_image(ov, Some(window));
        }
        self.clear_grading_override(window, cx);
        self.transform.reset();

        if !self.config.lock_zoom {
            self.viewport.reset_to_mode(self.config.zoom_mode);
        }

        let target_path = self.entries[index].path.clone();
        let is_video = self.entries[index].is_video();
        let gen_id = self.cache.bump_generation();

        if is_video {
            self.pending_active_decode = None;
            self.loading_badge_visible = true;
            self.loading_started_at = None;
            if !self.startup_tools_probed {
                let tools = find_video_tools(self.config.ffmpeg_path.as_deref());
                self.video_tools = tools.clone();
                self.cache.set_video_tools(tools);
                self.mpv_dll_path = find_libmpv(self.config.mpv_path.as_deref());
                self.ytdlp_path = find_ytdlp(self.config.ytdlp_path.as_deref());
                self.startup_tools_probed = true;
            }
            let is_stream = is_stream_url(&target_path);
            let is_loopback_stream = is_loopback_stream_url(&target_path);
            self.cache.set_active_target(None);
            if let Some(old) = self.active_image.take()
                && self.active_image_true_raw_user
            {
                cx.drop_image(old.render_image, Some(window));
            }
            self.active_image_path = None;
            self.active_image_true_raw_user = false;
            self.clear_active_video(window, cx);
            self.video_open_seq = self.video_open_seq.wrapping_add(1);
            let open_seq = self.video_open_seq;

            // 1. Prefer dynamic `libmpv-2.dll` (zero-copy D3D11VA + audio + native HDR) when enabled.
            // Network streams always use libmpv (which handles HTTP/HLS/DASH/RTSP + yt-dlp natively).
            let mut mpv_fallback_reason: Option<String> = None;
            let try_mpv = (is_stream || self.config.video_engine == VideoEnginePreference::Auto)
                && !self.compare_active;
            if try_mpv
                && let Some(dll_path) = self.mpv_dll_path.clone()
                && let Some(parent_hwnd) = extract_window_hwnd(window)
            {
                let (start_pos, start_paused) = match mpv_resume {
                    Some((pos, paused)) => (Some(pos), paused),
                    None => (None, false),
                };
                let opts = MpvOpenOptions {
                    looping: self.config.video_loop,
                    muted: self.config.video_muted,
                    volume: self.config.video_volume,
                    speed: self.video_speed,
                    hwdec: self.config.video_hwdec,
                    hdr_passthrough: self.config.video_hdr_passthrough,
                    hdr_hint_mode: self.config.video_hdr_hint_mode,
                    sr_mode: self.config.video_sr_mode,
                    rtx_hdr: self.config.video_rtx_hdr,
                    interp_mode: self.config.video_interp_mode,
                    start_pos,
                    start_paused,
                    image_lut: self.active_video_cube_lut_path(),
                    is_stream,
                    is_loopback_stream,
                    ytdlp_path: if is_stream && !is_loopback_stream {
                        self.ytdlp_path.clone()
                    } else {
                        None
                    },
                };
                match MpvPlayer::open(target_path.clone(), &dll_path, parent_hwnd, opts) {
                    Ok(mut mpv) => {
                        let open_notice = mpv.take_pending_notice();
                        self.loading_active = false;
                        self.active_video = Some(ActiveVideoPlayer::Mpv(Box::new(mpv)));
                        let compact = self.last_window_width < 780.0;
                        let show_bar = !self.show_clean_mode;
                        self.sync_active_mpv_bounds(compact, show_bar);
                        self.ensure_video_poll_loop(window, cx);
                        if let Some(note) = open_notice {
                            self.show_toast(note, cx);
                        }
                    }
                    Err(err) => {
                        mpv_fallback_reason = Some(format!("{err:#}"));
                    }
                }
            }

            // 2. Fallback to enhanced FFmpeg (D3D11VA + HDR→SDR tone-mapping) when libmpv unavailable.
            if self.active_video.is_none() {
                self.show_video_enhance_menu = false;
                if is_stream {
                    self.loading_active = false;
                    self.video_error = Some(mpv_fallback_reason.unwrap_or_else(|| {
                        tr(
                            "播放在线视频需要 libmpv 组件。请点击下方「一键安装 libmpv」，如需直接打开 YouTube / Bilibili 等网页链接，建议同时安装可选组件 yt-dlp。",
                            "Playing online video streams requires libmpv. Click \"Install libmpv\" below; to open webpage links (YouTube / Bilibili, etc.), also install the optional yt-dlp component.",
                        )
                        .to_string()
                    }));
                } else if let Some(tools) = self.video_tools.clone() {
                    if let Some(reason) = mpv_fallback_reason {
                        self.show_toast(
                            if is_en() {
                                format!("libmpv failed to start, fell back to FFmpeg: {reason}")
                            } else {
                                format!("libmpv 启动失败，已回退 FFmpeg: {reason}")
                            },
                            cx,
                        );
                    }
                    self.loading_active = true;
                    let vp_longest = (self.viewport_size.0.max(self.viewport_size.1)
                        * self.device_scale)
                        .round() as u32;
                    let max_dim = if vp_longest >= 480 {
                        vp_longest.clamp(960, 2560)
                    } else {
                        recommended_video_max_dim(1)
                    };
                    let looping = self.config.video_loop;
                    let hwdec = self.config.video_hwdec;
                    let weak_win = window.window_handle();
                    cx.spawn(async move |this, cx| {
                        let res = cx
                            .background_executor()
                            .spawn(async move {
                                VideoPlayer::open_with_options(
                                    target_path,
                                    tools,
                                    max_dim,
                                    looping,
                                    hwdec,
                                )
                            })
                            .await;
                        let _ = weak_win.update(cx, |_, window, cx| {
                            let _ = this.update(cx, |t, cx| {
                                if t.video_open_seq != open_seq {
                                    drop(res);
                                    return;
                                }
                                t.loading_active = false;
                                match res {
                                    Ok(mut player) => {
                                        player.set_speed(t.video_speed);
                                        if t.compare_active {
                                            player.pause();
                                        } else {
                                            t.video_awaiting_frame = true;
                                        }
                                        t.active_video =
                                            Some(ActiveVideoPlayer::Ffmpeg(Box::new(player)));
                                        t.update_window_title(window);
                                        if !t.compare_active {
                                            t.ensure_video_poll_loop(window, cx);
                                        }
                                    }
                                    Err(err) => {
                                        t.video_error = Some(format!("{err:#}"));
                                    }
                                }
                                cx.notify();
                            });
                        });
                    })
                    .detach();
                } else {
                    self.loading_active = false;
                    self.video_error = Some(
                        mpv_fallback_reason
                            .unwrap_or_else(|| missing_video_tools_message().to_string()),
                    );
                }
            }
        } else {
            self.video_open_seq = self.video_open_seq.wrapping_add(1);
            self.clear_active_video(window, cx);
            self.cache.set_active_target(Some(&target_path));
            let screen_dim = self.recommended_screen_decode_dim();
            let now = Instant::now();
            let rapid_burst = self
                .last_image_switch_at
                .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(140));
            self.last_image_switch_at = Some(now);
            if let Some(cached) = self.cache.get(&target_path) {
                self.pending_active_decode = None;
                self.loading_active = false;
                self.loading_badge_visible = false;
                self.loading_started_at = None;
                if let Some(old) = self.active_image.take()
                    && self.active_image_true_raw_user
                {
                    cx.drop_image(old.render_image, Some(window));
                }
                self.active_image = Some(cached);
                self.active_image_path = Some(target_path.clone());
                self.active_image_true_raw_user = false;
                self.rebuild_diag_override(window, cx);
                self.ensure_animation_loop(window, cx);
            } else {
                if let Some(old) = self.active_image.take()
                    && self.active_image_true_raw_user
                {
                    cx.drop_image(old.render_image, Some(window));
                }
                self.active_image_path = None;
                self.active_image_true_raw_user = false;
                self.loading_active = true;
                self.loading_badge_visible = false;
                self.loading_started_at = Some(now);
                // Opportunistically show an existing disk-cached thumbnail in minimal mode too
                // without triggering batch filmstrip generation.
                if self.minimal_mode || !self.config.show_gallery {
                    self.cache.request_cached_thumb_only(&target_path);
                } else {
                    self.cache.request_thumb_priority(&target_path);
                }
                if rapid_burst {
                    // During rapid arrow-key sweeps, coalesce uncached image decodes briefly so
                    // passing high-res photos never clog the express worker lanes.
                    self.pending_active_decode = Some((target_path.clone(), gen_id, screen_dim));
                    self.pending_active_decode_seq = self.pending_active_decode_seq.wrapping_add(1);
                    let seq = self.pending_active_decode_seq;
                    let weak_win = window.window_handle();
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(55))
                            .await;
                        let _ = weak_win.update(cx, |_, window, cx| {
                            let _ = this.update(cx, |this, cx| {
                                if this.pending_active_decode_seq != seq {
                                    return;
                                }
                                if let Some((path, g, dim)) = this.pending_active_decode.take()
                                    && this.current_entry().is_some_and(|e| e.path == path)
                                    && this.loading_active
                                    && !this.compare_active
                                {
                                    this.cache.set_active_target(Some(&path));
                                    this.cache.request_full_with_dim(&path, 0, g, dim);
                                    this.ensure_poll_loop(window, cx);
                                }
                            });
                        });
                    })
                    .detach();
                } else {
                    self.pending_active_decode = None;
                    self.cache
                        .request_full_with_dim(&target_path, 0, gen_id, screen_dim);
                }
            }
        }

        if self.loading_active {
            // Give the active image 100% uncontended CPU/L3/RAM bandwidth first;
            // prefetch and neighbor thumbnails launch immediately once active_image finishes decoding.
            self.cache.clear_pending_prefetch();
        } else {
            self.schedule_prefetch(index, gen_id);
            self.request_visible_thumbs(index);
        }
        if self.is_reader_multi_mode() {
            if matches!(
                self.config.reading_mode,
                crate::reader_mode::ReadingMode::VerticalFlow
                    | crate::reader_mode::ReadingMode::WebtoonSeamless
            ) {
                self.reader_scroll_to_index(index);
            }
            self.reader_prefetch_active(Some(window), cx);
        }
        self.smooth_center_gallery_on(index, window, cx);
        self.ensure_poll_loop(window, cx);
        self.update_window_title(window);
        cx.notify();
    }

    pub(super) fn schedule_prefetch(&mut self, index: usize, gen_id: u64) {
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

        let screen_dim = self.recommended_screen_decode_dim();
        let mut prio = 1u8;
        for step in 1..=fwd {
            let idx = if self.config.wrap_around {
                (index + step) % len
            } else if index + step < len {
                index + step
            } else {
                break;
            };
            if idx != index && !self.entries[idx].is_video() {
                let p = self.entries[idx].path.clone();
                self.cache
                    .request_full_with_dim(&p, prio, gen_id, screen_dim);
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
            if idx != index && !self.entries[idx].is_video() {
                let p = self.entries[idx].path.clone();
                self.cache
                    .request_full_with_dim(&p, prio, gen_id, screen_dim);
                prio = prio.saturating_add(1);
            }
        }
    }

    pub fn request_visible_thumbs(&mut self, center_index: usize) {
        if self.minimal_mode || !self.config.show_gallery || self.entries.is_empty() {
            return;
        }
        let len = self.entries.len();
        let radius = 18usize;
        let start = center_index.saturating_sub(radius);
        let end = (center_index + radius + 1).min(len);
        // `thumb_queue` pops LIFO (`pop_back`), so push farthest neighbors first and
        // `center_index` last with priority so the active image always decodes first.
        let mut indices: Vec<usize> = (start..end).collect();
        indices.sort_by_key(|&i| std::cmp::Reverse(i.abs_diff(center_index)));
        for i in indices {
            let p = self.entries[i].path.clone();
            if i.abs_diff(center_index) <= 8 {
                self.cache.request_thumb_priority(&p);
            } else {
                self.cache.request_thumb(&p);
            }
        }
    }

    pub(super) fn center_gallery_on(&mut self, index: usize) {
        let view_w = self.last_window_width.max(400.0);
        let total_w = self.entries.len() as f32 * crate::ui::GALLERY_ITEM_PITCH;
        let desired = (index as f32 * crate::ui::GALLERY_ITEM_PITCH
            + crate::ui::GALLERY_ITEM_PITCH * 0.5)
            - view_w * 0.5;
        let max_scroll = (total_w - view_w).max(0.0);
        self.gallery_scroll_target = None;
        self.gallery_scroll_offset = desired.clamp(0.0, max_scroll);
    }

    pub(super) fn smooth_center_gallery_on(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view_w = self.last_window_width.max(400.0);
        let total_w = self.entries.len() as f32 * crate::ui::GALLERY_ITEM_PITCH;
        let desired = (index as f32 * crate::ui::GALLERY_ITEM_PITCH
            + crate::ui::GALLERY_ITEM_PITCH * 0.5)
            - view_w * 0.5;
        let max_scroll = (total_w - view_w).max(0.0);
        let target = desired.clamp(0.0, max_scroll);
        let dist = (target - self.gallery_scroll_offset).abs();
        // Snap immediately when animations are disabled, during active full-res decodes, or on large jumps
        // so rapid browsing never triggers 60fps UI redraw storms or intermediate thumbnail contention.
        if !self.config.ui_animations || self.loading_active || dist < 2.0 || dist > 360.0 {
            self.gallery_scroll_target = None;
            self.gallery_scroll_offset = target;
        } else {
            self.gallery_scroll_target = Some(target);
            self.ensure_icon_anim_loop(window, cx);
        }
    }

    pub(crate) fn ensure_poll_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.poll_task_running
            || (!self.cache.has_in_flight()
                && !self.cache.has_pending_done()
                && !self.loading_active)
        {
            return;
        }
        self.poll_task_running = true;
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                let sleep_ms = this
                    .read_with(cx, |this, _| if this.loading_active { 4 } else { 28 })
                    .unwrap_or(50);
                cx.background_executor()
                    .timer(Duration::from_millis(sleep_ms))
                    .await;

                let mut keep_going = false;
                let res = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let active_path = this.current_entry().map(|e| e.path.clone());
                        let mut pinned_owned: Vec<PathBuf> = Vec::new();
                        if let Some(p) = &active_path
                            && !is_supported_video(p)
                        {
                            pinned_owned.push(p.clone());
                        }
                        if this.compare_active {
                            for p in this.compare_selection.paths() {
                                if !is_supported_video(p) && !pinned_owned.contains(p) {
                                    pinned_owned.push(p.clone());
                                }
                            }
                        } else if this.is_reader_multi_mode() {
                            match this.config.reading_mode {
                                crate::reader_mode::ReadingMode::DoublePage => {
                                    for idx in this.reader_current_spread() {
                                        if let Some(ent) = this.entries.get(idx)
                                            && !ent.is_video()
                                            && !pinned_owned.contains(&ent.path)
                                        {
                                            pinned_owned.push(ent.path.clone());
                                        }
                                    }
                                }
                                crate::reader_mode::ReadingMode::VerticalFlow
                                | crate::reader_mode::ReadingMode::WebtoonSeamless => {
                                    let len = this.entries.len();
                                    let cur =
                                        this.current_index.unwrap_or(0).min(len.saturating_sub(1));
                                    let start = cur.saturating_sub(3);
                                    let end = (cur + 6).min(len);
                                    for ent in &this.entries[start..end] {
                                        if !ent.is_video() && !pinned_owned.contains(&ent.path) {
                                            pinned_owned.push(ent.path.clone());
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                        let pinned_refs: Vec<&Path> =
                            pinned_owned.iter().map(PathBuf::as_path).collect();
                        let (mut updated, evicted, active_err) =
                            this.cache.drain_completed_pinned(&pinned_refs);

                        for img in evicted {
                            cx.drop_image(img, Some(window));
                        }
                        if updated && this.is_reader_multi_mode() {
                            this.reader_record_window_aspects();
                        }

                        if let Some((err_path, msg)) = active_err {
                            if !this.compare_active && active_path.as_ref() == Some(&err_path) {
                                this.loading_active = false;
                                this.loading_badge_visible = false;
                                this.loading_started_at = None;
                                this.pending_active_decode = None;
                                this.active_image = None;
                                this.load_error = Some(msg);
                            } else if this.compare_active {
                                let name = err_path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                this.show_toast(
                                    if is_en() {
                                        format!("Failed to load compare image: {name}: {msg}")
                                    } else {
                                        format!("对比图片加载失败: {name}: {msg}")
                                    },
                                    cx,
                                );
                            }
                        }

                        if this.loading_active {
                            if !this.loading_badge_visible
                                && this
                                    .loading_started_at
                                    .is_some_and(|t| t.elapsed() >= Duration::from_millis(120))
                            {
                                this.loading_badge_visible = true;
                                updated = true;
                            }
                            if let Some(p) = &active_path {
                                if let Some(img) = this.cache.get(p) {
                                    this.loading_active = false;
                                    this.loading_badge_visible = false;
                                    this.loading_started_at = None;
                                    this.pending_active_decode = None;
                                    this.load_error = None;
                                    if let Some(old) = this.active_image.take()
                                        && this.active_image_true_raw_user
                                    {
                                        cx.drop_image(old.render_image, Some(window));
                                    }
                                    this.active_image = Some(img);
                                    this.active_image_path = Some(p.clone());
                                    this.active_image_true_raw_user = false;
                                    this.current_frame = 0;
                                    this.rebuild_diag_override(window, cx);
                                    if let Some(cur_idx) = this.current_index {
                                        if this.is_reader_multi_mode() {
                                            this.reader_prefetch_active(Some(window), cx);
                                        } else {
                                            let g = this.cache.current_generation();
                                            this.schedule_prefetch(cur_idx, g);
                                        }
                                        this.request_visible_thumbs(cur_idx);
                                    }
                                    this.update_window_title(window);
                                    this.ensure_animation_loop(window, cx);
                                } else if !is_supported_video(p)
                                    && this.load_error.is_none()
                                    && !this.cache.is_full_in_flight(p)
                                    && !this
                                        .pending_active_decode
                                        .as_ref()
                                        .is_some_and(|(pp, ..)| pp == p)
                                {
                                    // Self-heal if an in-flight prefetch was dropped as stale right as user landed on it.
                                    let gen_id = this.cache.current_generation();
                                    let screen_dim = this.recommended_screen_decode_dim();
                                    this.cache.set_active_target(Some(p));
                                    this.cache.request_full_with_dim(p, 0, gen_id, screen_dim);
                                }
                            }
                        } else if updated
                            && this
                                .active_image
                                .as_ref()
                                .is_some_and(|d| d.is_progressive_proxy)
                        {
                            // Seamless Stage-2 upgrade: swap screen-res proxy for full native resolution in-place.
                            // Never let a cached camera-JPEG RAW preview overwrite an active True RAW sensor decode.
                            let active_is_true_raw = this
                                .active_image
                                .as_ref()
                                .is_some_and(|d| !d.meta.raw_is_preview)
                                && active_path
                                    .as_deref()
                                    .is_some_and(crate::folder::is_supported_raw);
                            if let Some(p) = &active_path
                                && let Some(upgraded) = this.cache.get(p)
                                && !upgraded.is_progressive_proxy
                                && !(active_is_true_raw && upgraded.meta.raw_is_preview)
                            {
                                this.active_image = Some(upgraded);
                                this.active_image_path = Some(p.clone());
                                this.active_image_true_raw_user = false;
                                this.grading_proxy_cache = None;
                                if !this.transform.is_identity() {
                                    this.apply_transform_update(window, cx);
                                } else {
                                    this.rebuild_diag_override(window, cx);
                                }
                            }
                        }

                        if this.compare_active && updated {
                            let mut any_new_anim = false;
                            for p in this.compare_selection.paths() {
                                if !is_supported_video(p)
                                    && this.cache.is_cached_animated(p)
                                    && !this.compare_anim_frames.contains_key(p)
                                {
                                    this.compare_anim_frames.insert(p.clone(), 0);
                                    any_new_anim = true;
                                }
                            }
                            if any_new_anim {
                                this.ensure_compare_anim_loop(window, cx);
                            }
                        }

                        if updated {
                            cx.notify();
                        }

                        keep_going = this.cache.has_in_flight()
                            || this.cache.has_pending_done()
                            || this.pending_active_decode.is_some()
                            || (this.loading_active && !this.loading_badge_visible);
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

    pub(super) fn poll_active_video_once(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(player) = self.active_video.as_mut() else {
            self.video_awaiting_frame = false;
            return false;
        };

        match player {
            ActiveVideoPlayer::Mpv(mpv) => {
                // `video_awaiting_frame` is only for FFmpeg pipe frame delivery; never pin a
                // 60 Hz spin loop while paused in `libmpv` after seek/step/replay.
                self.video_awaiting_frame = false;
                let prev_dims = (mpv.meta().display_width, mpv.meta().display_height);
                let upd = mpv.poll();
                let new_dims = (mpv.meta().display_width, mpv.meta().display_height);
                let pending_notice = mpv.take_pending_notice();
                if new_dims != prev_dims && new_dims.0 > 0 {
                    self.update_window_title(window);
                }
                if let Some(note) = pending_notice {
                    self.show_toast(note, cx);
                }
                if let Some(err) = upd.error {
                    // Tear down the dead native Win32 child HWND immediately so GPUI's error card
                    // and action buttons are visible instead of hidden behind a black rectangle.
                    self.active_video = None;
                    self.show_video_enhance_menu = false;
                    self.video_error = Some(err);
                    return true;
                }
                upd.changed
            }
            ActiveVideoPlayer::Ffmpeg(ff) => {
                let poll = ff.poll_frame();
                let mut changed = false;

                if let Some(new_img) = poll.new_frame {
                    let (w, h) = poll.frame_size;
                    if let Some((old, _, _)) =
                        self.video_frame.replace((Arc::clone(&new_img), w, h))
                        && !Arc::ptr_eq(&old, &new_img)
                        && !poll.dropped_images.iter().any(|d| Arc::ptr_eq(d, &old))
                    {
                        cx.drop_image(old, Some(window));
                    }
                    for dropped in poll.dropped_images {
                        if !Arc::ptr_eq(&dropped, &new_img) {
                            cx.drop_image(dropped, Some(window));
                        }
                    }
                    self.video_awaiting_frame = false;
                    self.video_error = None;
                    changed = true;
                } else {
                    let cur_img = self.video_frame.as_ref().map(|(img, _, _)| img);
                    for dropped in poll.dropped_images {
                        if cur_img.is_none_or(|c| !Arc::ptr_eq(c, &dropped)) {
                            cx.drop_image(dropped, Some(window));
                        }
                    }
                }

                if poll.eof {
                    self.video_awaiting_frame = false;
                    changed = true;
                }
                if let Some(err) = poll.error {
                    self.video_awaiting_frame = false;
                    self.video_error = Some(err);
                    changed = true;
                }
                changed
            }
        }
    }

    pub(super) fn ensure_video_poll_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.video_poll_running || self.compare_active {
            return;
        }
        let should_run = self.active_video.as_ref().is_some_and(|p| {
            (p.is_playing() && !p.is_ended()) || self.video_awaiting_frame || p.needs_initial_poll()
        });
        if !should_run {
            return;
        }
        self.video_poll_running = true;
        let weak_win = window.window_handle();
        let mut tick_ms: u64 = if self
            .active_video
            .as_ref()
            .is_some_and(|p| p.is_mpv() && !p.needs_initial_poll())
        {
            100
        } else {
            16
        };
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(tick_ms))
                    .await;

                let mut keep_going = false;
                let mut next_tick_ms = 16u64;
                let res = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if this.compare_active {
                            this.video_poll_running = false;
                            return;
                        }
                        if this.poll_active_video_once(window, cx) {
                            cx.notify();
                        }
                        keep_going = this.active_video.as_ref().is_some_and(|p| {
                            (p.is_playing() && !p.is_ended())
                                || this.video_awaiting_frame
                                || p.needs_initial_poll()
                        });
                        if this
                            .active_video
                            .as_ref()
                            .is_some_and(|p| p.is_mpv() && !p.needs_initial_poll())
                        {
                            next_tick_ms = 100;
                        }
                        if !keep_going {
                            this.video_poll_running = false;
                        }
                    });
                });
                tick_ms = next_tick_ms;
                if res.is_err() || !keep_going {
                    let _ = this.update(cx, |this, _| {
                        this.video_poll_running = false;
                    });
                    break;
                }
            }
        })
        .detach();
    }

    pub fn video_toggle_play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(player) = self.active_video.as_mut() else {
            return;
        };
        let is_mpv = player.is_mpv();
        let was_ended = player.is_ended();
        let playing = player.toggle_play();
        if playing {
            if was_ended && !is_mpv {
                self.video_awaiting_frame = true;
            }
            self.ensure_video_poll_loop(window, cx);
            self.show_toast(tr("播放视频", "Playing video"), cx);
        } else {
            self.show_toast(tr("已暂停视频", "Video paused"), cx);
        }
        cx.notify();
    }

    pub fn video_step_frame(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(player) = self.active_video.as_mut() else {
            return;
        };
        let is_mpv = player.is_mpv();
        player.step_frame(delta);
        if !player.is_ended() && !is_mpv {
            self.video_awaiting_frame = true;
        }
        let _ = self.poll_active_video_once(window, cx);
        if self.video_awaiting_frame {
            self.ensure_video_poll_loop(window, cx);
        }
        cx.notify();
    }

    pub fn video_seek(&mut self, pos: Duration, window: &mut Window, cx: &mut Context<Self>) {
        let Some(player) = self.active_video.as_mut() else {
            return;
        };
        let is_mpv = player.is_mpv();
        player.seek(pos);
        if !is_mpv {
            self.video_awaiting_frame = true;
        }
        self.video_error = None;
        self.ensure_video_poll_loop(window, cx);
        cx.notify();
    }

    pub fn video_seek_ratio(&mut self, ratio: f32, window: &mut Window, cx: &mut Context<Self>) {
        if !ratio.is_finite() {
            return;
        }
        let Some(dur) = self.active_video.as_ref().map(ActiveVideoPlayer::duration) else {
            return;
        };
        if dur.is_zero() {
            return;
        }
        let target = Duration::from_secs_f64(dur.as_secs_f64() * ratio.clamp(0.0, 1.0) as f64);
        self.video_seek(target, window, cx);
    }

    pub fn video_seek_by(&mut self, delta_secs: f64, window: &mut Window, cx: &mut Context<Self>) {
        if !delta_secs.is_finite() {
            return;
        }
        let Some((cur, dur)) = self
            .active_video
            .as_ref()
            .map(|p| (p.position().as_secs_f64(), p.duration().as_secs_f64()))
        else {
            return;
        };
        let target = if dur > 0.0 {
            (cur + delta_secs).clamp(0.0, dur)
        } else {
            (cur + delta_secs).max(0.0)
        };
        self.video_seek(Duration::from_secs_f64(target), window, cx);
    }

    pub fn video_cycle_speed(&mut self, cx: &mut Context<Self>) {
        let next = next_speed_value(self.video_speed);
        self.video_speed = next;
        if let Some(player) = self.active_video.as_mut() {
            player.set_speed(next);
        }
        self.show_toast(
            if is_en() {
                format!("Speed: {next:.1}x")
            } else {
                format!("倍速: {next:.1}x")
            },
            cx,
        );
        cx.notify();
    }

    pub fn video_step_speed(&mut self, delta: i32, cx: &mut Context<Self>) {
        let next = step_speed_value(self.video_speed, delta);
        self.video_speed = next;
        if let Some(player) = self.active_video.as_mut() {
            player.set_speed(next);
        }
        self.show_toast(
            if is_en() {
                format!("Speed: {next:.1}x")
            } else {
                format!("倍速: {next:.1}x")
            },
            cx,
        );
        cx.notify();
    }

    pub fn video_toggle_loop(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.config.video_loop = !self.config.video_loop;
        self.config.save();
        if let Some(player) = self.active_video.as_mut() {
            player.set_looping(self.config.video_loop);
        }
        self.show_toast(
            if self.config.video_loop {
                tr("循环播放: 开", "Loop: On")
            } else {
                tr("循环播放: 关", "Loop: Off")
            },
            cx,
        );
        cx.notify();
    }

    pub fn video_toggle_muted_hint(&mut self, cx: &mut Context<Self>) {
        if let Some(player) = self.active_video.as_mut()
            && player.supports_audio()
        {
            let next_muted = !player.is_muted();
            player.set_muted(next_muted);
            self.config.video_muted = next_muted;
            self.config.save();
            self.show_toast(
                if next_muted {
                    tr("已静音", "Muted")
                } else {
                    tr("已开启声音", "Unmuted")
                },
                cx,
            );
            cx.notify();
            return;
        }
        self.config.video_muted = true;
        self.show_toast(
            tr(
                "FFmpeg 兜底模式为静音播放；安装 libmpv 组件即可启用原声与 HDR",
                "FFmpeg fallback is muted; install libmpv for audio & HDR",
            ),
            cx,
        );
        cx.notify();
    }

    pub fn video_step_volume(&mut self, delta: i32, cx: &mut Context<Self>) {
        let next = (self.config.video_volume as i32 + delta).clamp(0, 100) as u8;
        self.config.video_volume = next;
        if next > 0 && self.config.video_muted {
            self.config.video_muted = false;
        }
        self.config.save();
        if let Some(player) = self.active_video.as_mut()
            && player.supports_audio()
        {
            player.set_volume(next);
            player.set_muted(self.config.video_muted);
        }
        self.show_toast(
            if is_en() {
                format!("Volume: {next}%")
            } else {
                format!("音量: {next}%")
            },
            cx,
        );
        cx.notify();
    }

    // ---- Batch multi-select, native drag-out & compare mode ----
}
