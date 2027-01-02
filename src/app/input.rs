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

        // Open Network Video URL modal captures all text input (printable & CJK IME text
        // flows via Windows `TranslateMessage` -> `EntityInputHandler`, so we only stop
        // propagation on command keys and modifier combos).
        if self.url_dialog_active {
            match key {
                "escape" => {
                    self.cancel_url_dialog(cx);
                    cx.stop_propagation();
                }
                "enter" => {
                    self.submit_url_dialog(window, cx);
                    cx.stop_propagation();
                }
                "backspace" if ctrl => {
                    self.clear_url_dialog(cx);
                    cx.stop_propagation();
                }
                "backspace" => {
                    self.ime_marked_range = None;
                    self.url_dialog_input.pop();
                    self.url_dialog_error = None;
                    cx.notify();
                    cx.stop_propagation();
                }
                "a" if ctrl && !alt => {
                    self.clear_url_dialog(cx);
                    cx.stop_propagation();
                }
                "v" if ctrl && !alt => {
                    self.paste_url_dialog(cx);
                    cx.stop_propagation();
                }
                _ if ctrl || alt => {
                    cx.stop_propagation();
                }
                _ => {}
            }
            return;
        }

        // Inline rename modal captures all text input (printable & CJK IME text flows via
        // `EntityInputHandler`, avoiding ASCII double-input while enabling full IME composition).
        if self.rename_active {
            match key {
                "escape" => {
                    self.cancel_rename(cx);
                    cx.stop_propagation();
                }
                "enter" => {
                    self.commit_rename(window, cx);
                    cx.stop_propagation();
                }
                "backspace" => {
                    self.ime_marked_range = None;
                    self.rename_stem.pop();
                    cx.notify();
                    cx.stop_propagation();
                }
                "v" if ctrl && !alt => {
                    if let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        self.ime_marked_range = None;
                        let cur_chars = self.rename_stem.chars().count();
                        let remaining = 200usize.saturating_sub(cur_chars);
                        if remaining > 0 {
                            let cleaned: String = clip
                                .chars()
                                .filter(|c| !c.is_control() && !matches!(c, '/' | '\\'))
                                .take(remaining.min(120))
                                .collect();
                            self.rename_stem.push_str(&cleaned);
                            cx.notify();
                        }
                    }
                    cx.stop_propagation();
                }
                _ if ctrl || alt => {
                    cx.stop_propagation();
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

        // Shortcut recorder inside Settings → Shortcuts captures the next keystroke.
        if self.show_settings
            && let Some(target_action) = self.recording_shortcut
        {
            if key == "escape" && plain {
                self.recording_shortcut = None;
                self.shortcut_conflict_msg = None;
                cx.notify();
                return;
            }
            let Some(chord) = keymap::KeyChord::from_keystroke(key, ctrl, shift, alt) else {
                // Ignore bare modifier keys while waiting for the primary key.
                return;
            };
            match keymap::set_override(&mut self.config.keybindings, target_action, chord.clone()) {
                Ok(()) => {
                    self.config.save();
                    self.recording_shortcut = None;
                    self.shortcut_conflict_msg = None;
                    self.show_toast(
                        if is_en() {
                            format!(
                                "Set \"{}\" to {}",
                                target_action.label(),
                                chord.format_label()
                            )
                        } else {
                            format!(
                                "已将「{}」设为 {}",
                                target_action.label(),
                                chord.format_label()
                            )
                        },
                        cx,
                    );
                }
                Err(msg) => {
                    self.shortcut_conflict_msg = Some(msg.clone());
                    self.show_toast(msg, cx);
                }
            }
            cx.notify();
            return;
        }

        // Reserved system shortcuts shared across all modes.
        match key {
            "escape" if plain => {
                if self.context_menu_pos.take().is_some() {
                    cx.notify();
                } else if self.show_video_enhance_menu {
                    self.show_video_enhance_menu = false;
                    cx.notify();
                } else if self.show_reader_menu {
                    self.show_reader_menu = false;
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
                    self.recording_shortcut = None;
                    self.shortcut_conflict_msg = None;
                    cx.notify();
                } else if self.show_smart_cull {
                    self.show_smart_cull = false;
                    cx.notify();
                } else if self.show_help {
                    self.show_help = false;
                    cx.notify();
                } else if self.wb_picker_active {
                    self.wb_picker_active = false;
                    self.show_toast(tr("白平衡吸管已关闭", "WB Eyedropper: Off"), cx);
                    cx.notify();
                } else if self.color_picker_active {
                    self.toggle_color_picker(cx);
                } else if self.compare_active {
                    self.exit_compare_mode(window, cx);
                } else if self.config.reading_mode == crate::reader_mode::ReadingMode::GridOverview
                {
                    self.set_reading_mode(crate::reader_mode::ReadingMode::Single, window, cx);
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
                    self.show_smart_cull = false;
                    self.recording_shortcut = None;
                    self.shortcut_conflict_msg = None;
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
                    self.show_smart_cull = false;
                    self.recording_shortcut = None;
                    self.shortcut_conflict_msg = None;
                    self.show_toolbar_overflow = false;
                    self.show_filter_overflow = false;
                    self.show_sort_menu = false;
                    self.show_video_enhance_menu = false;
                }
                cx.notify();
                return;
            }
            "\\" if plain
                && !self.show_settings
                && !self.show_help
                && !self.show_smart_cull
                && !self.compare_active =>
            {
                if self.is_single_pro_mode()
                    && !self.is_active_video()
                    && self.has_any_grading_or_lut()
                {
                    self.toggle_lut_enabled(window, cx);
                }
                return;
            }
            _ if self.show_settings || self.show_help || self.show_smart_cull => {
                return;
            }
            _ => {}
        }

        // Declarative global shortcuts (single source of truth in `keymap`).
        if let Some(action) = keymap::resolve_action(
            keymap::ShortcutScope::Global,
            key,
            ctrl,
            shift,
            alt,
            &self.config.keybindings,
        ) {
            let allowed_in_compare = matches!(
                action,
                keymap::AppAction::OpenFile
                    | keymap::AppAction::OpenFolder
                    | keymap::AppAction::OpenUrl
                    | keymap::AppAction::RefreshDir
                    | keymap::AppAction::ToggleCleanMode
                    | keymap::AppAction::ToggleGallery
                    | keymap::AppAction::ToggleFolderTree
                    | keymap::AppAction::CycleChecker
                    | keymap::AppAction::ToggleGrayscale
            );
            if !self.compare_active || allowed_in_compare {
                self.dispatch_keymap_action(action, window, cx);
                return;
            }
        }

        // Compare-mode scoped shortcuts.
        if self.compare_active {
            if let Some(action) = keymap::resolve_action(
                keymap::ShortcutScope::SingleView,
                key,
                ctrl,
                shift,
                alt,
                &self.config.keybindings,
            ) {
                match action {
                    keymap::AppAction::ToggleCompareMode => {
                        self.exit_compare_mode(window, cx);
                        return;
                    }
                    keymap::AppAction::CompareToggleCurrent => {
                        self.compare_toggle_current(window, cx);
                        return;
                    }
                    keymap::AppAction::CompareClearSelection => {
                        self.compare_clear_selection(window, cx);
                        return;
                    }
                    keymap::AppAction::VideoToggleLoop => {
                        self.compare_toggle_loop(cx);
                        return;
                    }
                    keymap::AppAction::VideoToggleMute => {
                        self.video_toggle_muted_hint(cx);
                        return;
                    }
                    keymap::AppAction::TogglePlayPause => {
                        self.compare_toggle_play(window, cx);
                        return;
                    }
                    keymap::AppAction::StepFramePrev => {
                        self.compare_step_frame(-1, window, cx);
                        return;
                    }
                    keymap::AppAction::StepFrameNext => {
                        self.compare_step_frame(1, window, cx);
                        return;
                    }
                    _ => {}
                }
            }
            match key {
                "n" if plain => self.compare_cycle_layout(cx),
                "tab" if plain => self.compare_toggle_view_mode(cx),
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

        // Declarative single-view shortcuts.
        if let Some(action) = keymap::resolve_action(
            keymap::ShortcutScope::SingleView,
            key,
            ctrl,
            shift,
            alt,
            &self.config.keybindings,
        ) {
            self.dispatch_keymap_action(action, window, cx);
            return;
        }

        // Fixed navigation, zoom, and video transport controls.
        match key {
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
            "left" | "a" if plain => {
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
                            format!("{mode_name} mode does not support left/right page turning; scroll or use ↑/↓ / PageUp/PageDown")
                        } else {
                            format!("{mode_name}模式不支持左右翻页，请使用滚轮、↑/↓ 或 PageUp/PageDown 上下浏览")
                        },
                        cx,
                    );
                    return;
                }
                let delta = if self.config.reading_direction
                    == crate::reader_mode::ReadingDirection::Rtl
                    && matches!(
                        self.config.reading_mode,
                        crate::reader_mode::ReadingMode::Single
                            | crate::reader_mode::ReadingMode::DoublePage
                    ) {
                    1
                } else {
                    -1
                };
                self.navigate(delta, window, cx);
            }
            "right" | "d" if plain => {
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
                            format!("{mode_name} mode does not support left/right page turning; scroll or use ↑/↓ / PageUp/PageDown")
                        } else {
                            format!("{mode_name}模式不支持左右翻页，请使用滚轮、↑/↓ 或 PageUp/PageDown 上下浏览")
                        },
                        cx,
                    );
                    return;
                }
                let delta = if self.config.reading_direction
                    == crate::reader_mode::ReadingDirection::Rtl
                    && matches!(
                        self.config.reading_mode,
                        crate::reader_mode::ReadingMode::Single
                            | crate::reader_mode::ReadingMode::DoublePage
                    ) {
                    -1
                } else {
                    1
                };
                self.navigate(delta, window, cx);
            }
            "up" if plain => {
                if self.is_reader_multi_mode()
                    && matches!(
                        self.config.reading_mode,
                        crate::reader_mode::ReadingMode::VerticalFlow
                            | crate::reader_mode::ReadingMode::WebtoonSeamless
                    )
                {
                    self.reader_scroll_by(-260.0, cx);
                }
            }
            "down" if plain => {
                if self.is_reader_multi_mode()
                    && matches!(
                        self.config.reading_mode,
                        crate::reader_mode::ReadingMode::VerticalFlow
                            | crate::reader_mode::ReadingMode::WebtoonSeamless
                    )
                {
                    self.reader_scroll_by(260.0, cx);
                }
            }
            "pageup" if plain => self.navigate(-1, window, cx),
            "pagedown" if plain => self.navigate(1, window, cx),
            "home" if plain => self.select_index(0, window, cx),
            "end" if plain => {
                if !self.entries.is_empty() {
                    self.select_index(self.entries.len() - 1, window, cx);
                }
            }
            "=" | "+" | "add" if !ctrl && !alt => self.zoom_by(1.25, None, cx),
            "-" | "_" | "subtract" if !ctrl && !alt => self.zoom_by(1.0 / 1.25, None, cx),
            _ => {}
        }
    }

    fn dispatch_keymap_action(
        &mut self,
        action: keymap::AppAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use keymap::AppAction;
        match action {
            AppAction::OpenFile => self.open_file_dialog(window, cx),
            AppAction::OpenFolder => self.open_folder_dialog(window, cx),
            AppAction::OpenUrl => self.open_url_dialog(window, cx),
            AppAction::OpenWith => self.open_with_current(cx),
            AppAction::SaveAs => self.save_as_dialog(window, cx),
            AppAction::CopyImage => self.copy_image_to_clipboard(cx),
            AppAction::CopyPath => self.copy_path_to_clipboard(cx),
            AppAction::RevealInExplorer => self.reveal_current(cx),
            AppAction::RenameCurrent => self.open_rename_dialog(cx),
            AppAction::DeleteToTrash => self.delete_current_to_trash(window, cx),
            AppAction::RefreshDir => self.refresh_current_dir(window, cx),
            AppAction::ToggleMinimalMode => self.toggle_minimal_mode(window, cx),
            AppAction::ToggleCleanMode => {
                self.show_clean_mode = !self.show_clean_mode;
                cx.notify();
            }
            AppAction::ToggleGallery => {
                if self.minimal_mode {
                    self.config.show_gallery = true;
                    self.config.save();
                    self.promote_to_enhanced(window, cx);
                } else {
                    self.toggle_gallery(window, cx);
                }
            }
            AppAction::ToggleFolderTree => {
                if self.minimal_mode {
                    self.config.show_folder_tree = true;
                    self.config.save();
                    self.promote_to_enhanced(window, cx);
                } else {
                    self.toggle_folder_tree(cx);
                }
            }
            AppAction::ToggleInspector => {
                if self.minimal_mode {
                    self.config.show_inspector = true;
                    self.config.save();
                    self.promote_to_enhanced(window, cx);
                } else {
                    self.toggle_inspector(cx);
                }
            }
            AppAction::ZoomAutoFit => self.set_zoom_mode(ZoomMode::AutoFit, cx),
            AppAction::ZoomActualSize => self.set_zoom_mode(ZoomMode::ActualSize, cx),
            AppAction::ZoomFitWindow => self.set_zoom_mode(ZoomMode::FitWindow, cx),
            AppAction::ZoomFitWidth => self.set_zoom_mode(ZoomMode::FitWidth, cx),
            AppAction::ToggleLockZoom => self.toggle_lock_zoom(cx),
            AppAction::ToggleSlideshow => self.toggle_slideshow(window, cx),
            AppAction::CycleReadingMode => self.cycle_reading_mode(window, cx),
            AppAction::ToggleReadingDirection => self.toggle_reading_direction(cx),
            AppAction::ToggleReaderCoverSingle => self.toggle_reader_cover_single(window, cx),
            AppAction::RotateCw => self.rotate_cw(window, cx),
            AppAction::RotateCcw => self.rotate_ccw(window, cx),
            AppAction::FlipH => self.flip_h(window, cx),
            AppAction::FlipV => self.flip_v(window, cx),
            AppAction::CycleChecker => self.cycle_checker(cx),
            AppAction::ToggleGrayscale => self.toggle_grayscale(cx),
            AppAction::ToggleColorPicker => self.toggle_color_picker(cx),
            AppAction::ToggleFavoriteCurrent => self.toggle_favorite_current(window, cx),
            AppAction::ExportFavorites => self.export_favorites_to_folder(window, cx),
            AppAction::ToggleQuickArchive => self.toggle_quick_archive(cx),
            AppAction::SelectAllGallery => self.gallery_select_all(cx),
            AppAction::ToggleCompareMode => self.toggle_compare_mode(window, cx),
            AppAction::CompareToggleCurrent => self.compare_toggle_current(window, cx),
            AppAction::CompareClearSelection => self.compare_clear_selection(window, cx),
            AppAction::TogglePlayPause => {
                if self.active_video.is_some() {
                    self.video_toggle_play(window, cx);
                } else {
                    self.toggle_animation(window, cx);
                }
            }
            AppAction::StepFramePrev => {
                if self.active_video.is_some() {
                    self.video_step_frame(-1, window, cx);
                } else {
                    self.step_frame(-1, cx);
                }
            }
            AppAction::StepFrameNext => {
                if self.active_video.is_some() {
                    self.video_step_frame(1, window, cx);
                } else {
                    self.step_frame(1, cx);
                }
            }
            AppAction::VideoToggleLoop => {
                if self.active_video.is_some() {
                    self.video_toggle_loop(window, cx);
                }
            }
            AppAction::VideoToggleMute => {
                if self.active_video.is_some() {
                    self.video_toggle_muted_hint(cx);
                }
            }
            AppAction::VideoScreenshot => {
                if self.active_video.is_some() {
                    self.video_screenshot_lossless(cx);
                }
            }
            AppAction::VideoAbLoop => {
                if self.active_video.is_some() {
                    self.video_ab_loop_step(cx);
                }
            }
        }
    }

    pub fn handle_canvas_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        let vx = f32::from(event.position.x - self.viewport_origin.x);
        let vy = f32::from(event.position.y - self.viewport_origin.y);

        if self.wb_picker_active {
            self.pick_white_balance_at(vx, vy, window, cx);
            return;
        }

        if self.color_picker_active {
            self.update_color_sample(vx, vy);
            if let Some(c) = &self.sampled_color {
                let hex = c.hex.clone();
                cx.write_to_clipboard(ClipboardItem::new_string(hex.clone()));
                self.show_toast(
                    if is_en() {
                        format!("Copied color {hex}")
                    } else {
                        format!("已复制颜色 {hex}")
                    },
                    cx,
                );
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

    fn active_text_input(&self) -> Option<&str> {
        if self.url_dialog_active {
            Some(self.url_dialog_input.as_str())
        } else if self.rename_active {
            Some(self.rename_stem.as_str())
        } else {
            None
        }
    }

    fn clamped_marked_byte_range(&self, buf: &str) -> Option<std::ops::Range<usize>> {
        let r = self.ime_marked_range.as_ref()?;
        let start = r.start.min(buf.len());
        let end = r.end.min(buf.len());
        if start <= end && buf.is_char_boundary(start) && buf.is_char_boundary(end) {
            Some(start..end)
        } else {
            None
        }
    }
}

fn utf16_offset_to_utf8(s: &str, utf16_idx: usize) -> usize {
    let mut u16_pos = 0usize;
    for (byte_idx, ch) in s.char_indices() {
        if u16_pos >= utf16_idx {
            return byte_idx;
        }
        u16_pos += ch.len_utf16();
    }
    s.len()
}

fn utf8_offset_to_utf16(s: &str, byte_idx: usize) -> usize {
    let clamped = byte_idx.min(s.len());
    let mut end = clamped;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].chars().map(char::len_utf16).sum()
}

fn utf16_range_to_utf8(s: &str, range: std::ops::Range<usize>) -> std::ops::Range<usize> {
    let start = utf16_offset_to_utf8(s, range.start);
    let end = utf16_offset_to_utf8(s, range.end.max(range.start));
    start..end
}

fn filter_dialog_text(text: &str, strip_path_seps: bool, max_chars: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control() && (!strip_path_seps || !matches!(c, '/' | '\\')))
        .take(max_chars)
        .collect()
}

impl EntityInputHandler for LumeView {
    fn accepts_text_input(&self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        self.url_dialog_active || self.rename_active
    }

    fn text_for_range(
        &mut self,
        range: std::ops::Range<usize>,
        adjusted_range: &mut Option<std::ops::Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let buf = self.active_text_input()?;
        let byte_range = utf16_range_to_utf8(buf, range);
        let adj_start = utf8_offset_to_utf16(buf, byte_range.start);
        let adj_end = utf8_offset_to_utf16(buf, byte_range.end);
        *adjusted_range = Some(adj_start..adj_end);
        Some(buf[byte_range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let buf = self.active_text_input()?;
        let end = buf.encode_utf16().count();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<std::ops::Range<usize>> {
        let buf = self.active_text_input()?;
        let r = self.clamped_marked_byte_range(buf)?;
        let start = utf8_offset_to_utf16(buf, r.start);
        let end = utf8_offset_to_utf16(buf, r.end);
        Some(start..end)
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.ime_marked_range.take().is_some() {
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<std::ops::Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_url = self.url_dialog_active;
        let is_rename = !is_url && self.rename_active;
        if !is_url && !is_rename {
            return;
        }
        let max_chars: usize = if is_url { 2048 } else { 200 };
        let marked = self.ime_marked_range.take();
        let buf = if is_url {
            &mut self.url_dialog_input
        } else {
            &mut self.rename_stem
        };
        let byte_range = if let Some(r16) = range {
            utf16_range_to_utf8(buf, r16)
        } else if let Some(mr) = marked
            && mr.start <= mr.end
            && mr.end <= buf.len()
            && buf.is_char_boundary(mr.start)
            && buf.is_char_boundary(mr.end)
        {
            mr
        } else {
            buf.len()..buf.len()
        };
        let kept_chars =
            buf[..byte_range.start].chars().count() + buf[byte_range.end..].chars().count();
        let budget = max_chars.saturating_sub(kept_chars);
        let cleaned = filter_dialog_text(text, is_rename, budget);
        buf.replace_range(byte_range, &cleaned);
        if is_url {
            self.url_dialog_error = None;
        }
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<std::ops::Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<std::ops::Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_url = self.url_dialog_active;
        let is_rename = !is_url && self.rename_active;
        if !is_url && !is_rename {
            return;
        }
        let max_chars: usize = if is_url { 2048 } else { 200 };
        let marked = self.ime_marked_range.take();
        let buf = if is_url {
            &mut self.url_dialog_input
        } else {
            &mut self.rename_stem
        };
        let byte_range = if let Some(r16) = range {
            utf16_range_to_utf8(buf, r16)
        } else if let Some(mr) = marked
            && mr.start <= mr.end
            && mr.end <= buf.len()
            && buf.is_char_boundary(mr.start)
            && buf.is_char_boundary(mr.end)
        {
            mr
        } else {
            buf.len()..buf.len()
        };
        let kept_chars =
            buf[..byte_range.start].chars().count() + buf[byte_range.end..].chars().count();
        let budget = max_chars.saturating_sub(kept_chars);
        let cleaned = filter_dialog_text(new_text, is_rename, budget);
        let start = byte_range.start;
        buf.replace_range(byte_range, &cleaned);
        let end = start + cleaned.len();
        self.ime_marked_range = if cleaned.is_empty() {
            None
        } else {
            Some(start..end)
        };
        if is_url {
            self.url_dialog_error = None;
        }
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: std::ops::Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if !self.url_dialog_active && !self.rename_active {
            return None;
        }
        let line_h = (f32::from(element_bounds.size.height) - 8.0).max(16.0);
        Some(Bounds {
            origin: point(
                element_bounds.origin.x + px(10.0),
                element_bounds.origin.y + px(4.0),
            ),
            size: size(px(2.0), px(line_h)),
        })
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let buf = self.active_text_input()?;
        Some(buf.encode_utf16().count())
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let buf = self.active_text_input()?;
        Some(buf.encode_utf16().count())
    }
}

#[cfg(test)]
mod ime_tests {
    use super::*;

    #[test]
    fn utf16_utf8_roundtrip_handles_cjk_and_surrogates() {
        let s = "照片_📷_test";
        // '照'(1), '片'(1), '_'(1), '📷'(2), '_'(1), 't'(1), 'e'(1), 's'(1), 't'(1) = 10 UTF-16 units
        assert_eq!(utf8_offset_to_utf16(s, s.len()), 10);
        assert_eq!(utf16_offset_to_utf8(s, 0), 0);
        assert_eq!(utf16_offset_to_utf8(s, 2), "照片".len());
        assert_eq!(utf16_offset_to_utf8(s, 3), "照片_".len());
        // Mid-surrogate (4) safely advances past the surrogate pair without panicking.
        let at_emoji_end = utf16_offset_to_utf8(s, 5);
        assert_eq!(&s[..at_emoji_end], "照片_📷");
        assert_eq!(utf16_offset_to_utf8(s, 999), s.len());
    }
}
