use super::*;

impl LumeView {
    pub fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;
        let shift = event.keystroke.modifiers.shift;
        let alt = event.keystroke.modifiers.alt;
        let plain = !ctrl && !shift && !alt;

        // Inline rename modal captures all text input.
        if self.rename_active {
            match key {
                "escape" => self.cancel_rename(cx),
                "enter" => self.commit_rename(window, cx),
                "backspace" => {
                    self.rename_stem.pop();
                    cx.notify();
                }
                "v" if ctrl && !alt => {
                    if let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        let cleaned: String = clip
                            .chars()
                            .filter(|c| !c.is_control() && !matches!(c, '/' | '\\'))
                            .take(120)
                            .collect();
                        self.rename_stem.push_str(&cleaned);
                        cx.notify();
                    }
                }
                _ if !ctrl && !alt => {
                    if let Some(ch) = &event.keystroke.key_char {
                        for c in ch.chars() {
                            if !c.is_control() {
                                self.rename_stem.push(c);
                            }
                        }
                        cx.notify();
                    }
                }
                _ => {}
            }
            return;
        }

        // Quick Archive 1..9 modal captures digits 1..9, Tab (Copy/Move), and Esc.
        if self.show_quick_archive {
            match key {
                "escape" => {
                    self.show_quick_archive = false;
                    cx.notify();
                }
                "tab" if plain => self.toggle_quick_archive_move(cx),
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" if plain => {
                    let slot = (key.as_bytes()[0] - b'1') as usize;
                    self.quick_archive_run_slot(slot, window, cx);
                }
                _ => {}
            }
            return;
        }

        // Global shortcuts shared across normal and compare modes.
        match key {
            "escape" if plain => {
                if self.context_menu_pos.take().is_some() {
                    cx.notify();
                } else if self.show_video_enhance_menu {
                    self.show_video_enhance_menu = false;
                    cx.notify();
                } else if self.show_sort_menu {
                    self.show_sort_menu = false;
                    cx.notify();
                } else if self.show_filter_overflow {
                    self.show_filter_overflow = false;
                    cx.notify();
                } else if self.show_toolbar_overflow {
                    self.show_toolbar_overflow = false;
                    cx.notify();
                } else if self.show_settings {
                    self.show_settings = false;
                    cx.notify();
                } else if self.show_help {
                    self.show_help = false;
                    cx.notify();
                } else if self.color_picker_active {
                    self.toggle_color_picker(cx);
                } else if self.compare_active {
                    self.exit_compare_mode(window, cx);
                } else if !self.gallery_selection.is_empty() {
                    self.clear_gallery_selection(cx);
                } else if self.expected_fullscreen || window.is_fullscreen() {
                    self.expected_fullscreen = false;
                    self.show_clean_mode = false;
                    if window.is_fullscreen() {
                        window.toggle_fullscreen();
                    }
                    cx.notify();
                } else if self.show_clean_mode {
                    self.show_clean_mode = false;
                    cx.notify();
                }
                return;
            }
            "f11" if plain => {
                let next = !self.expected_fullscreen;
                self.expected_fullscreen = next;
                self.show_clean_mode = next;
                if next {
                    self.show_sort_menu = false;
                    self.show_video_enhance_menu = false;
                    self.show_filter_overflow = false;
                    self.show_toolbar_overflow = false;
                }
                window.toggle_fullscreen();
                cx.notify();
                return;
            }
            "f1" if plain => {
                self.show_help = !self.show_help;
                if self.show_help {
                    self.show_settings = false;
                    self.show_toolbar_overflow = false;
                    self.show_filter_overflow = false;
                    self.show_sort_menu = false;
                    self.show_video_enhance_menu = false;
                }
                cx.notify();
                return;
            }
            "?" if !ctrl && !alt => {
                self.show_help = !self.show_help;
                if self.show_help {
                    self.show_settings = false;
                    self.show_toolbar_overflow = false;
                    self.show_filter_overflow = false;
                    self.show_sort_menu = false;
                    self.show_video_enhance_menu = false;
                }
                cx.notify();
                return;
            }
            _ if self.show_settings || self.show_help => {
                return;
            }
            "o" if ctrl && alt && !shift => {
                self.open_with_current(cx);
                return;
            }
            "o" if ctrl && shift && !alt => {
                self.open_folder_dialog(window, cx);
                return;
            }
            "o" if ctrl && !shift && !alt => {
                self.open_file_dialog(window, cx);
                return;
            }
            "a" if ctrl && !shift && !alt && !self.compare_active => {
                self.gallery_select_all(cx);
                return;
            }
            "s" if ctrl && alt && !shift => {
                if self.active_video.is_some() {
                    self.video_screenshot_lossless(cx);
                }
                return;
            }
            "s" if ctrl && !shift && !alt => {
                self.save_as_dialog(window, cx);
                return;
            }
            "l" if ctrl && !shift && !alt => {
                if self.active_video.is_some() {
                    self.video_ab_loop_step(cx);
                }
                return;
            }
            "c" if ctrl && shift && !alt => {
                self.copy_path_to_clipboard(cx);
                return;
            }
            "c" if ctrl && !shift && !alt => {
                self.copy_image_to_clipboard(cx);
                return;
            }
            "e" if ctrl && shift && !alt => {
                self.export_favorites_to_folder(window, cx);
                return;
            }
            "e" if ctrl && !shift && !alt => {
                self.reveal_current(cx);
                return;
            }
            "m" if ctrl && !shift && !alt => {
                self.toggle_quick_archive(cx);
                return;
            }
            "v" if plain => {
                self.toggle_quick_archive(cx);
                return;
            }
            "f2" if plain => {
                self.open_rename_dialog(cx);
                return;
            }
            "e" if plain => {
                self.toggle_minimal_mode(window, cx);
                return;
            }
            "h" if plain => {
                self.show_clean_mode = !self.show_clean_mode;
                cx.notify();
                return;
            }
            "b" if plain => {
                self.cycle_checker(cx);
                return;
            }
            "g" if plain => {
                self.toggle_grayscale(cx);
                return;
            }
            "i" if plain => {
                if self.minimal_mode {
                    self.config.show_inspector = true;
                    self.config.save();
                    self.promote_to_enhanced(window, cx);
                } else {
                    self.toggle_inspector(cx);
                }
                return;
            }
            "t" if plain => {
                if self.minimal_mode {
                    self.config.show_gallery = true;
                    self.config.save();
                    self.promote_to_enhanced(window, cx);
                } else {
                    self.toggle_gallery(cx);
                }
                return;
            }
            "f" if plain => {
                if self.minimal_mode {
                    self.config.show_folder_tree = true;
                    self.config.save();
                    self.promote_to_enhanced(window, cx);
                } else {
                    self.toggle_folder_tree(cx);
                }
                return;
            }
            "q" if plain => {
                self.toggle_favorite_current(window, cx);
                return;
            }
            "f5" if plain => {
                self.refresh_current_dir(window, cx);
                return;
            }
            _ => {}
        }

        // Compare-mode scoped shortcuts.
        if self.compare_active {
            match key {
                "c" if plain => self.exit_compare_mode(window, cx),
                "x" if shift && !ctrl && !alt => self.compare_clear_selection(window, cx),
                "x" if plain => self.compare_toggle_current(window, cx),
                "n" if plain => self.compare_cycle_layout(cx),
                "tab" if plain => self.compare_toggle_view_mode(cx),
                "p" if plain => self.compare_toggle_loop(cx),
                "m" if plain => self.video_toggle_muted_hint(cx),
                "space" if plain => self.compare_toggle_play(window, cx),
                "[" if plain => self.compare_step_frame(-1, window, cx),
                "]" if plain => self.compare_step_frame(1, window, cx),
                "left" if shift && !ctrl && !alt => self.compare_seek_by(-5.0, window, cx),
                "right" if shift && !ctrl && !alt => self.compare_seek_by(5.0, window, cx),
                "left" | "a" if plain => self.compare_pan_step(1.0, 0.0, cx),
                "right" | "d" if plain => self.compare_pan_step(-1.0, 0.0, cx),
                "up" | "w" if plain => self.compare_pan_step(0.0, 1.0, cx),
                "down" | "s" if plain => self.compare_pan_step(0.0, -1.0, cx),
                "=" | "+" | "add" if !ctrl && !alt => self.compare_zoom_by(1.25, None, cx),
                "-" | "_" | "subtract" if !ctrl && !alt => {
                    self.compare_zoom_by(1.0 / 1.25, None, cx)
                }
                "0" if plain => self.compare_reset_view(cx),
                _ => {}
            }
            return;
        }

        // Single-view shortcuts (strict modifier matching prevents Shift+key misfires).
        match key {
            "c" if plain => self.toggle_compare_mode(window, cx),
            "x" if shift && !ctrl && !alt => self.compare_clear_selection(window, cx),
            "x" if plain => self.compare_toggle_current(window, cx),
            "left" if ctrl && !shift && !alt => self.rotate_ccw(window, cx),
            "right" if ctrl && !shift && !alt => self.rotate_cw(window, cx),
            "up" if ctrl && !shift && !alt => {
                if self.active_video.is_some() {
                    self.video_step_speed(1, cx);
                }
            }
            "down" if ctrl && !shift && !alt => {
                if self.active_video.is_some() {
                    self.video_step_speed(-1, cx);
                }
            }
            "left" if shift && !ctrl && !alt => {
                if self.active_video.is_some() {
                    self.video_seek_by(-5.0, window, cx);
                }
            }
            "right" if shift && !ctrl && !alt => {
                if self.active_video.is_some() {
                    self.video_seek_by(5.0, window, cx);
                }
            }
            "left" | "pageup" | "a" if plain => self.navigate(-1, window, cx),
            "right" | "pagedown" | "d" if plain => self.navigate(1, window, cx),
            "home" if plain => self.select_index(0, window, cx),
            "end" if plain => {
                if !self.entries.is_empty() {
                    self.select_index(self.entries.len() - 1, window, cx);
                }
            }
            "s" if plain => self.toggle_slideshow(window, cx),
            "delete" if plain => self.delete_current_to_trash(window, cx),
            "=" | "+" | "add" if !ctrl && !alt => self.zoom_by(1.25, None, cx),
            "-" | "_" | "subtract" if !ctrl && !alt => self.zoom_by(1.0 / 1.25, None, cx),
            "0" if plain => self.set_zoom_mode(ZoomMode::AutoFit, cx),
            "1" if plain => self.set_zoom_mode(ZoomMode::ActualSize, cx),
            "9" if plain => self.set_zoom_mode(ZoomMode::FitWindow, cx),
            "w" if plain => self.set_zoom_mode(ZoomMode::FitWidth, cx),
            "r" if plain => self.rotate_cw(window, cx),
            "l" if plain => self.rotate_ccw(window, cx),
            "h" if shift && !ctrl && !alt => self.flip_h(window, cx),
            "v" if shift && !ctrl && !alt => self.flip_v(window, cx),
            "k" if plain => self.toggle_color_picker(cx),
            "z" if plain => self.toggle_lock_zoom(cx),
            "p" if plain => {
                if self.active_video.is_some() {
                    self.video_toggle_loop(window, cx);
                }
            }
            "m" if plain => {
                if self.active_video.is_some() {
                    self.video_toggle_muted_hint(cx);
                }
            }
            "space" if plain => {
                if self.active_video.is_some() {
                    self.video_toggle_play(window, cx);
                } else {
                    self.toggle_animation(window, cx);
                }
            }
            "[" if plain => {
                if self.active_video.is_some() {
                    self.video_step_frame(-1, window, cx);
                } else {
                    self.step_frame(-1, cx);
                }
            }
            "]" if plain => {
                if self.active_video.is_some() {
                    self.video_step_frame(1, window, cx);
                } else {
                    self.step_frame(1, cx);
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
            self.swipe_start_pos = None;
            if event.click_count % 2 == 0 {
                self.toggle_fit_actual(Some((vx, vy)), cx);
            }
            return;
        }

        // When the image fits horizontally (AutoFit/FitWindow or zoomed out), record left-drag
        // start as a horizontal swipe gesture so phone RDP / touchpad users can swipe prev/next!
        let can_pan = !matches!(self.viewport.mode, ZoomMode::AutoFit | ZoomMode::FitWindow)
            && (self.last_rect.2 > self.viewport_size.0 + 2.0
                || self.last_rect.3 > self.viewport_size.1 + 2.0);
        if !can_pan {
            self.dragging = false;
            self.swipe_start_pos = Some((f32::from(event.position.x), f32::from(event.position.y)));
            return;
        }
        self.swipe_start_pos = None;
        self.dragging = true;
        self.drag_start_pos = (f32::from(event.position.x), f32::from(event.position.y));
        self.drag_start_pan = (self.viewport.pan_x, self.viewport.pan_y);
        cx.notify();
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
            if self.update_color_sample(vx, vy) {
                cx.notify();
            }
            return;
        }

        if self.dragging {
            if event.pressed_button != Some(MouseButton::Left) {
                self.dragging = false;
                cx.notify();
                return;
            }
            if let Some((w, h)) = self.displayed_dims() {
                if matches!(self.viewport.mode, ZoomMode::AutoFit | ZoomMode::FitWindow) {
                    self.dragging = false;
                    cx.notify();
                    return;
                }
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
                let prev_px = self.viewport.pan_x;
                let prev_py = self.viewport.pan_y;
                self.viewport.mode = ZoomMode::Manual;
                self.viewport.scale = scale;
                self.viewport.pan_x = self.drag_start_pan.0 + dx;
                self.viewport.pan_y = self.drag_start_pan.1 + dy;
                self.viewport.clamp_pan(vw, vh, dw, dh);
                if (self.viewport.pan_x - prev_px).abs() >= 0.25
                    || (self.viewport.pan_y - prev_py).abs() >= 0.25
                {
                    cx.notify();
                }
            } else {
                self.dragging = false;
            }
        }
    }

    pub fn handle_canvas_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((sx, sy)) = self.swipe_start_pos.take() {
            let dx = f32::from(event.position.x) - sx;
            let dy = f32::from(event.position.y) - sy;
            if dx.abs() >= 56.0 && dx.abs() > dy.abs() * 1.35 && self.entries.len() > 1 {
                self.navigate(if dx < 0.0 { 1 } else { -1 }, window, cx);
                return;
            }
        }
        if self.dragging {
            self.dragging = false;
            cx.notify();
        }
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

        let Some((w, h)) = self.displayed_dims() else {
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
        cx.notify();
    }

    pub fn handle_gallery_scroll(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.gallery_scroll_target = None;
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
        let win_w = f32::from(window.bounds().size.width).max(400.0);
        self.last_window_width = win_w;
        let total_w = self.entries.len() as f32 * crate::ui::GALLERY_ITEM_PITCH;
        let max_scroll = (total_w - win_w).max(0.0);
        self.gallery_scroll_offset = (self.gallery_scroll_offset + delta).clamp(0.0, max_scroll);
        let center = ((self.gallery_scroll_offset + win_w * 0.5) / crate::ui::GALLERY_ITEM_PITCH)
            .floor()
            .max(0.0) as usize;
        if !self.entries.is_empty() {
            self.request_visible_thumbs(center.min(self.entries.len() - 1));
            self.ensure_poll_loop(window, cx);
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
        if self.ole_drag_in_progress {
            return;
        }
        let dropped: Vec<PathBuf> = paths.paths().to_vec();
        self.open_paths(dropped, window, cx);
    }
}
