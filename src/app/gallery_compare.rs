use super::*;

impl LumeView {
    pub fn gallery_select_all(&mut self, cx: &mut Context<Self>) {
        if self.compare_active || self.entries.is_empty() {
            return;
        }
        self.gallery_selection.clear();
        for e in &self.entries {
            self.gallery_selection.insert(e.path.clone());
        }
        self.show_toast(
            if is_en() {
                format!(
                    "Selected all {} items (drag thumbnails to desktop/folder: move on same drive, copy across drives)",
                    self.gallery_selection.len()
                )
            } else {
                format!(
                    "已全选 {} 项（拖动任意缩略图到桌面或文件夹：同盘移动 / 跨盘复制）",
                    self.gallery_selection.len()
                )
            },
            cx,
        );
        cx.notify();
    }

    pub fn clear_gallery_selection(&mut self, cx: &mut Context<Self>) {
        if !self.gallery_selection.is_empty() {
            self.gallery_selection.clear();
            cx.notify();
        }
    }

    pub fn handle_gallery_thumb_mouse_down(
        &mut self,
        index: usize,
        event: &MouseDownEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left
            || self.compare_active
            || self.ole_drag_in_progress
            || event.modifiers.control
            || event.modifiers.shift
            || index >= self.entries.len()
        {
            return;
        }
        self.gallery_drag_pending = Some((
            index,
            (f32::from(event.position.x), f32::from(event.position.y)),
        ));
    }

    pub(super) fn begin_gallery_ole_drag(
        &mut self,
        drag_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ole_drag_in_progress || self.compare_active || drag_idx >= self.entries.len() {
            return;
        }
        let clicked_path = &self.entries[drag_idx].path;
        let drag_entries: Vec<&ImageEntry> = if self.gallery_selection.contains(clicked_path) {
            self.entries
                .iter()
                .filter(|e| self.gallery_selection.contains(&e.path))
                .collect()
        } else {
            vec![&self.entries[drag_idx]]
        };

        let mut drag_paths: Vec<PathBuf> = Vec::with_capacity(drag_entries.len() * 2);
        let mut seen: HashSet<PathBuf> = HashSet::with_capacity(drag_entries.len() * 2);
        let pair_raw = self.config.pair_raw_jpg;
        for e in drag_entries {
            if seen.insert(e.path.clone()) {
                drag_paths.push(e.path.clone());
            }
            if pair_raw
                && let Some(raw) = &e.companion_raw
                && raw.exists()
                && seen.insert(raw.clone())
            {
                drag_paths.push(raw.clone());
            }
        }
        if drag_paths.is_empty() {
            return;
        }

        // Release active video handle before OLE drag so same-volume Move won't fail with sharing violation.
        let paused_video_path = self
            .active_video
            .as_ref()
            .map(|p| p.path().to_path_buf())
            .filter(|vp| seen.contains(vp));
        if paused_video_path.is_some() {
            self.clear_active_video(window, cx);
        }

        self.ole_drag_in_progress = true;
        let weak_win = window.window_handle();
        let drag_dir = self.current_dir.clone();
        // Run synchronous OLE DoDragDrop inside a foreground async task so no GPUI Entity
        // borrow is held while Windows pumps its modal drag message loop on the STA UI thread.
        cx.spawn(async move |this, cx| {
            let drag_res = crate::drag_out::drag_files_out(&drag_paths);
            let mut need_delayed_recheck = false;

            let _ = weak_win.update(cx, |_, window, cx| {
                let _ = this.update(cx, |t, cx| {
                    t.ole_drag_in_progress = false;
                    match drag_res {
                        Ok(crate::drag_out::DragOutOutcome::Dropped { effect }) => {
                            let moved = t.reconcile_moved_paths(&drag_paths, window, cx);
                            if moved > 0 {
                                t.show_toast(
                                    if is_en() {
                                        format!("Moved {moved} file(s)")
                                    } else {
                                        format!("已移动 {moved} 个文件")
                                    },
                                    cx,
                                );
                            } else if effect == 1 {
                                t.show_toast(
                                    if is_en() {
                                        format!("Copied {} file(s)", drag_paths.len())
                                    } else {
                                        format!("已复制 {} 个文件", drag_paths.len())
                                    },
                                    cx,
                                );
                            } else {
                                // Windows Explorer may complete an optimized shell move asynchronously.
                                need_delayed_recheck = true;
                            }
                        }
                        Ok(crate::drag_out::DragOutOutcome::Cancelled) => {}
                        Err(e) => {
                            t.show_toast(
                                if is_en() {
                                    format!("Drag-out failed: {e:#}")
                                } else {
                                    format!("拖出文件失败: {e:#}")
                                },
                                cx,
                            );
                        }
                    }
                    // Restore video playback if we paused it for drag and it wasn't moved away.
                    if let Some(vp) = &paused_video_path
                        && vp.exists()
                        && t.active_video.is_none()
                        && let Some(idx) = t.entries.iter().position(|e| e.path == *vp)
                    {
                        t.select_index(idx, window, cx);
                    }
                    cx.notify();
                });
            });

            if need_delayed_recheck {
                cx.background_executor()
                    .timer(Duration::from_millis(650))
                    .await;
                let _ = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |t, cx| {
                        let moved = t.reconcile_moved_paths(&drag_paths, window, cx);
                        if moved > 0 {
                            t.show_toast(
                                if is_en() {
                                    format!("Moved {moved} file(s)")
                                } else {
                                    format!("已移动 {moved} 个文件")
                                },
                                cx,
                            );
                        } else if let Some(dir) =
                            drag_dir.filter(|d| t.current_dir.as_ref() == Some(d))
                        {
                            let cur = t.current_entry().map(|e| e.path.clone());
                            t.load_directory_async(dir, cur, false, window, cx);
                        }
                    });
                });
            }
        })
        .detach();
    }

    pub(super) fn reconcile_moved_paths(
        &mut self,
        drag_paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let missing: HashSet<PathBuf> =
            drag_paths.iter().filter(|p| !p.exists()).cloned().collect();
        if missing.is_empty() {
            return 0;
        }
        self.scan_seq = self.scan_seq.wrapping_add(1);
        self.clear_smart_cull();

        let old_idx = self.current_index.unwrap_or(0);
        let cur_path = self.current_entry().map(|e| e.path.clone());
        let cur_moved = cur_path.as_ref().is_some_and(|p| missing.contains(p));

        for p in &missing {
            let dropped = self.cache.remove_path(p);
            for img in dropped {
                cx.drop_image(img, Some(window));
            }
            self.reader_aspect_cache.remove(p);
            self.gallery_selection.remove(p);
            self.compare_selection.remove(p);
        }

        self.all_entries.retain(|e| !missing.contains(&e.path));
        attach_raw_companions(&mut self.all_entries);
        self.ext_summary = summarize_extensions(&self.all_entries);
        self.refresh_fav_count();

        let preserve = if cur_moved { None } else { cur_path };
        self.apply_entries_filter(preserve, window, cx);
        if cur_moved && !self.entries.is_empty() {
            let next_idx = old_idx.min(self.entries.len() - 1);
            self.select_index(next_idx, window, cx);
        }
        self.folder_tree.refresh();
        missing.len()
    }

    pub fn gallery_click_entry(
        &mut self,
        index: usize,
        modifiers: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index >= self.entries.len() {
            return;
        }
        let target = self.entries[index].path.clone();

        // In normal (non-compare) mode: unlimited Explorer-style Ctrl / Shift selection for drag-out!
        if !self.compare_active {
            if modifiers.control && !modifiers.shift {
                if self.gallery_selection.is_empty()
                    && let Some(cur) = self.current_entry().map(|e| e.path.clone())
                    && cur != target
                {
                    self.gallery_selection.insert(cur);
                }
                if !self.gallery_selection.remove(&target) {
                    self.gallery_selection.insert(target.clone());
                }
                self.selection_anchor = Some(target);
                if self.gallery_selection.is_empty() {
                    self.show_toast(tr("已取消多选", "Selection cleared"), cx);
                } else {
                    self.show_toast(
                        if is_en() {
                            format!(
                                "Selected {} items (drag thumbnails to desktop/folder: move on same drive, copy across drives)",
                                self.gallery_selection.len()
                            )
                        } else {
                            format!(
                                "已选 {} 项（拖动缩略图到桌面/文件夹：同盘移动 / 跨盘复制）",
                                self.gallery_selection.len()
                            )
                        },
                        cx,
                    );
                }
                cx.notify();
                return;
            } else if modifiers.shift {
                let anchor = self
                    .selection_anchor
                    .clone()
                    .or_else(|| self.current_entry().map(|e| e.path.clone()))
                    .unwrap_or_else(|| target.clone());
                let a_idx = self
                    .entries
                    .iter()
                    .position(|e| e.path == anchor)
                    .unwrap_or(index);
                let (start, end) = if a_idx <= index {
                    (a_idx, index)
                } else {
                    (index, a_idx)
                };
                if !modifiers.control {
                    self.gallery_selection.clear();
                }
                for entry in &self.entries[start..=end] {
                    self.gallery_selection.insert(entry.path.clone());
                }
                if self.selection_anchor.is_none() {
                    self.selection_anchor = Some(target);
                }
                self.show_toast(
                    if is_en() {
                        format!(
                            "Selected {} items (drag thumbnails to desktop/folder: move on same drive, copy across drives)",
                            self.gallery_selection.len()
                        )
                    } else {
                        format!(
                            "已选 {} 项（拖动缩略图到桌面/文件夹：同盘移动 / 跨盘复制）",
                            self.gallery_selection.len()
                        )
                    },
                    cx,
                );
                cx.notify();
                return;
            } else {
                self.gallery_selection.clear();
                self.selection_anchor = Some(target);
                self.select_index(index, window, cx);
                return;
            }
        }

        if modifiers.control {
            if self.compare_selection.contains(&target) {
                self.compare_selection.remove(&target);
            } else if self.compare_selection.len() >= MAX_COMPARE_ITEMS {
                self.show_toast(
                    if is_en() {
                        format!("Up to {MAX_COMPARE_ITEMS} items can be compared at once")
                    } else {
                        format!("最多支持同时对比 {MAX_COMPARE_ITEMS} 项")
                    },
                    cx,
                );
                return;
            } else {
                self.compare_selection.add(target.clone());
            }
            self.selection_anchor = Some(target);
            if self.compare_active {
                self.compare_sync_resources(window, cx);
            }
            self.show_toast(
                if is_en() {
                    format!("Compare selection: {} items", self.compare_selection.len())
                } else {
                    format!("对比选区: {} 项", self.compare_selection.len())
                },
                cx,
            );
            cx.notify();
        } else if modifiers.shift {
            let anchor = self
                .selection_anchor
                .clone()
                .or_else(|| self.current_entry().map(|e| e.path.clone()))
                .unwrap_or_else(|| target.clone());
            let a_idx = self
                .entries
                .iter()
                .position(|e| e.path == anchor)
                .unwrap_or(index);
            let (start, end) = if a_idx <= index {
                (a_idx, index)
            } else {
                (index, a_idx)
            };
            let mut capped = false;
            for entry in &self.entries[start..=end] {
                if !self.compare_selection.contains(&entry.path) {
                    if self.compare_selection.len() >= MAX_COMPARE_ITEMS {
                        capped = true;
                        break;
                    }
                    self.compare_selection.add(entry.path.clone());
                }
            }
            if self.selection_anchor.is_none() {
                self.selection_anchor = Some(target);
            }
            if self.compare_active {
                self.compare_sync_resources(window, cx);
            }
            if capped {
                self.show_toast(
                    if is_en() {
                        format!(
                            "Compare limit reached ({MAX_COMPARE_ITEMS} max; {} selected)",
                            self.compare_selection.len()
                        )
                    } else {
                        format!(
                            "选区已达上限 {MAX_COMPARE_ITEMS} 项（当前 {} 项）",
                            self.compare_selection.len()
                        )
                    },
                    cx,
                );
            } else {
                self.show_toast(
                    if is_en() {
                        format!("Compare selection: {} items", self.compare_selection.len())
                    } else {
                        format!("对比选区: {} 项", self.compare_selection.len())
                    },
                    cx,
                );
            }
            cx.notify();
        } else {
            self.selection_anchor = Some(target);
            if self.compare_active {
                self.compare_active = false;
                self.compare_dragging = false;
                self.release_all_compare_resources(window, cx);
            }
            self.select_index(index, window, cx);
        }
    }

    pub fn compare_toggle_path(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_selection.contains(path) {
            self.compare_selection.remove(path);
        } else if self.compare_selection.len() >= MAX_COMPARE_ITEMS {
            self.show_toast(
                if is_en() {
                    format!("Up to {MAX_COMPARE_ITEMS} items can be compared at once")
                } else {
                    format!("最多支持同时对比 {MAX_COMPARE_ITEMS} 项")
                },
                cx,
            );
            return;
        } else {
            self.compare_selection.add(path.to_path_buf());
            self.selection_anchor = Some(path.to_path_buf());
        }
        if self.compare_active {
            self.compare_sync_resources(window, cx);
        }
        self.show_toast(
            if is_en() {
                format!("Compare selection: {} items", self.compare_selection.len())
            } else {
                format!("对比选区: {} 项", self.compare_selection.len())
            },
            cx,
        );
        cx.notify();
    }

    pub fn compare_toggle_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.current_entry().map(|e| e.path.clone()) else {
            return;
        };
        self.compare_toggle_path(&path, window, cx);
    }

    pub fn compare_add_all_entries(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.entries.is_empty() {
            return;
        }
        let mut added = 0usize;
        for entry in &self.entries {
            if self.compare_selection.len() >= MAX_COMPARE_ITEMS {
                break;
            }
            if self.compare_selection.add(entry.path.clone()) {
                added += 1;
            }
        }
        if self.compare_active {
            self.compare_sync_resources(window, cx);
        }
        if self.entries.len() > MAX_COMPARE_ITEMS {
            self.show_toast(
                if is_en() {
                    format!(
                        "Too many items; kept up to {MAX_COMPARE_ITEMS} ({} total, +{added} added)",
                        self.entries.len()
                    )
                } else {
                    format!(
                        "媒体较多，已保留上限 {MAX_COMPARE_ITEMS} 项（共 {} 项，新增 {added} 项）",
                        self.entries.len()
                    )
                },
                cx,
            );
        } else {
            self.show_toast(
                if is_en() {
                    format!("Added to Compare ({} items)", self.compare_selection.len())
                } else {
                    format!("已加入对比选区（共 {} 项）", self.compare_selection.len())
                },
                cx,
            );
        }
        cx.notify();
    }

    pub fn compare_clear_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.compare_selection.clear();
        self.selection_anchor = None;
        if self.compare_active {
            self.compare_sync_resources(window, cx);
        }
        self.show_toast(tr("已清空对比选区", "Compare selection cleared"), cx);
        cx.notify();
    }

    pub fn compare_remove_path(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.compare_selection.remove(path) {
            return;
        }
        if self.selection_anchor.as_deref() == Some(path) {
            self.selection_anchor = None;
        }
        if self.compare_active {
            self.compare_sync_resources(window, cx);
        }
        cx.notify();
    }

    pub fn compare_move_item(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if self.compare_selection.move_item(from, to) {
            cx.notify();
        }
    }

    pub fn toggle_compare_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.compare_active {
            self.exit_compare_mode(window, cx);
            return;
        }
        if self.compare_selection.is_empty() && !self.gallery_selection.is_empty() {
            for e in &self.entries {
                if self.compare_selection.len() >= MAX_COMPARE_ITEMS {
                    break;
                }
                if !e.is_stream() && self.gallery_selection.contains(&e.path) {
                    self.compare_selection.add(e.path.clone());
                }
            }
            self.gallery_selection.clear();
        }
        if self.compare_selection.is_empty() && !self.entries.is_empty() {
            let idx = self.current_index.unwrap_or(0).min(self.entries.len() - 1);
            if !self.entries[idx].is_stream() {
                self.compare_selection.add(self.entries[idx].path.clone());
            }
            if self.entries.len() > 1 {
                let next_idx = (idx + 1) % self.entries.len();
                if !self.entries[next_idx].is_stream() {
                    self.compare_selection
                        .add(self.entries[next_idx].path.clone());
                }
            }
        }
        if self.compare_selection.is_empty() {
            self.show_toast(
                tr(
                    "请先打开至少 1 个本地图片或视频（暂不支持对比网络流）",
                    "Open at least 1 local image or video first (streams cannot be compared)",
                ),
                cx,
            );
            return;
        }
        self.promote_to_enhanced(window, cx);
        self.clear_grading_override(window, cx);
        self.show_sort_menu = false;
        self.show_video_enhance_menu = false;
        self.show_filter_overflow = false;
        self.compare_active = true;
        self.compare_looping = self.config.video_loop;
        self.compare_reset_view_internal();
        if let Some(player) = self.active_video.as_mut() {
            player.pause();
        }
        self.compare_sync_resources(window, cx);
        self.show_toast(
            if is_en() {
                format!(
                    "Entered Compare mode ({} items)",
                    self.compare_selection.len()
                )
            } else {
                format!("已进入对比模式 ({} 项)", self.compare_selection.len())
            },
            cx,
        );
        cx.notify();
    }

    pub fn enter_compare_with_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.promote_to_enhanced(window, cx);
        self.compare_selection.clear();
        let mut total_valid = 0usize;
        for p in paths {
            if !is_stream_url(&p) && is_supported_media(&p) {
                total_valid += 1;
                if self.compare_selection.len() < MAX_COMPARE_ITEMS {
                    self.compare_selection.add(p);
                }
            }
        }
        if self.compare_selection.is_empty() {
            self.show_toast(
                tr(
                    "没有可用于对比的本地图片或视频",
                    "No supported local images or videos to compare",
                ),
                cx,
            );
            return;
        }
        self.selection_anchor = self.compare_selection.paths().first().cloned();
        self.clear_grading_override(window, cx);
        self.show_sort_menu = false;
        self.show_video_enhance_menu = false;
        self.show_filter_overflow = false;
        self.compare_active = true;
        self.compare_looping = self.config.video_loop;
        self.compare_reset_view_internal();
        if let Some(player) = self.active_video.as_mut() {
            player.pause();
        }
        self.compare_sync_resources(window, cx);
        if total_valid > MAX_COMPARE_ITEMS {
            self.show_toast(
                if is_en() {
                    format!("Entered Compare mode: loaded first {MAX_COMPARE_ITEMS} of {total_valid} items")
                } else {
                    format!("已进入对比模式：已载入前 {MAX_COMPARE_ITEMS} 项（共 {total_valid} 项）")
                },
                cx,
            );
        } else {
            self.show_toast(
                if is_en() {
                    format!(
                        "Entered Compare mode ({} items)",
                        self.compare_selection.len()
                    )
                } else {
                    format!("已进入对比模式 ({} 项)", self.compare_selection.len())
                },
                cx,
            );
        }
        cx.notify();
    }

    pub fn exit_compare_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.compare_active {
            return;
        }
        self.compare_active = false;
        self.compare_dragging = false;
        self.release_all_compare_resources(window, cx);

        if let Some(idx) = self.current_index {
            let is_vid = self.entries.get(idx).is_some_and(ImageEntry::is_video);
            if is_vid {
                if let Some(player) = self.active_video.as_mut() {
                    let is_mpv = player.is_mpv();
                    player.play();
                    if !is_mpv {
                        self.video_awaiting_frame = true;
                    }
                    self.ensure_video_poll_loop(window, cx);
                } else if self.video_error.is_none() {
                    self.select_index(idx, window, cx);
                }
            } else if self.active_image.is_none() && self.load_error.is_none() {
                self.select_index(idx, window, cx);
            }
        }
        self.update_window_title(window);
        self.show_toast(tr("已退出对比模式", "Exited Compare mode"), cx);
        cx.notify();
    }

    pub(super) fn release_compare_video_entry(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let frame = self
            .compare_video_frames
            .remove(path)
            .map(|(img, _, _)| img);
        if let Some(mut player) = self.compare_players.remove(path) {
            if let Some(pimg) = player.take_current_image()
                && frame.as_ref().is_none_or(|f| !Arc::ptr_eq(f, &pimg))
            {
                cx.drop_image(pimg, Some(window));
            }
            cx.background_executor()
                .spawn(async move {
                    drop(player);
                })
                .detach();
        }
        if let Some(img) = frame {
            cx.drop_image(img, Some(window));
        }
        self.compare_video_errors.remove(path);
        self.compare_awaiting_videos.remove(path);
    }

    pub(super) fn release_all_compare_resources(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let player_paths: Vec<PathBuf> = self.compare_players.keys().cloned().collect();
        for path in player_paths {
            self.release_compare_video_entry(&path, window, cx);
        }
        for (_, (img, _, _)) in self.compare_video_frames.drain() {
            cx.drop_image(img, Some(window));
        }
        self.compare_video_errors.clear();
        self.compare_anim_frames.clear();
        self.compare_anim_deadlines.clear();
        self.compare_awaiting_videos.clear();
        self.compare_opening_videos.clear();
        self.compare_last_layout.cells.clear();
        self.compare_last_synced_tiles.clear();
    }

    pub fn compare_sync_resources(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected: Vec<PathBuf> = self.compare_selection.paths().to_vec();
        let selected_set: HashSet<PathBuf> = selected.iter().cloned().collect();

        let stale_videos: Vec<PathBuf> = self
            .compare_players
            .keys()
            .filter(|p| !selected_set.contains(*p))
            .cloned()
            .collect();
        for path in stale_videos {
            self.release_compare_video_entry(&path, window, cx);
        }
        self.compare_video_frames.retain(|p, (img, _, _)| {
            if selected_set.contains(p) {
                true
            } else {
                cx.drop_image(Arc::clone(img), Some(window));
                false
            }
        });
        self.compare_video_errors
            .retain(|p, _| selected_set.contains(p));
        self.compare_awaiting_videos
            .retain(|p| selected_set.contains(p));
        self.compare_opening_videos
            .retain(|p| selected_set.contains(p));
        self.compare_anim_frames
            .retain(|p, _| selected_set.contains(p));
        self.compare_anim_deadlines
            .retain(|p, _| selected_set.contains(p));

        let video_count = selected.iter().filter(|p| is_supported_video(p)).count();
        let max_dim = recommended_video_max_dim(video_count);
        // Scale image tile decode cap by grid count so comparing 8-16 high-MP photos stays crisp
        // without pinning 3-4+ GB of full 8K textures in RAM/VRAM simultaneously.
        let image_tile_dim = if selected.len() <= 2 {
            4096
        } else if selected.len() <= 4 {
            2560
        } else if selected.len() <= 9 {
            1920
        } else {
            1440
        };
        if video_count > 0 && !self.startup_tools_probed {
            let tools = find_video_tools(self.config.ffmpeg_path.as_deref());
            self.video_tools = tools.clone();
            self.cache.set_video_tools(tools);
            self.mpv_dll_path = find_libmpv(self.config.mpv_path.as_deref());
            self.ytdlp_path = find_ytdlp(self.config.ytdlp_path.as_deref());
            self.startup_tools_probed = true;
        }
        let gen_id = self.cache.bump_generation();
        let mut need_img_poll = false;

        for path in &selected {
            if is_stream_url(path) {
                continue;
            }
            if is_supported_video(path) {
                if let Some(player) = self.compare_players.get_mut(path) {
                    player.set_max_dim(max_dim);
                    player.set_looping(self.compare_looping);
                    player.set_speed(self.compare_speed);
                } else if !self.compare_video_errors.contains_key(path)
                    && !self.compare_opening_videos.contains(path)
                {
                    if let Some(tools) = self.video_tools.clone() {
                        let open_path = path.clone();
                        let looping = self.compare_looping;
                        let hwdec = self.config.video_hwdec;
                        let weak_win = window.window_handle();
                        self.compare_opening_videos.insert(path.clone());
                        cx.spawn(async move |this, cx| {
                            let res = cx
                                .background_executor()
                                .spawn(async move {
                                    let opened = VideoPlayer::open_with_options(
                                        open_path.clone(),
                                        tools,
                                        max_dim,
                                        looping,
                                        hwdec,
                                    );
                                    (open_path, opened)
                                })
                                .await;
                            let _ = weak_win.update(cx, |_, window, cx| {
                                let _ = this.update(cx, |t, cx| {
                                    let (p, opened) = res;
                                    t.compare_opening_videos.remove(&p);
                                    match opened {
                                        Ok(mut player) => {
                                            if !t.compare_active
                                                || !t.compare_selection.contains(&p)
                                                || t.compare_players.contains_key(&p)
                                            {
                                                cx.background_executor()
                                                    .spawn(async move {
                                                        drop(player);
                                                    })
                                                    .detach();
                                                return;
                                            }
                                            player.set_speed(t.compare_speed);
                                            if !t.compare_playing {
                                                player.pause();
                                            }
                                            t.compare_awaiting_videos.insert(p.clone());
                                            t.compare_players.insert(p, player);
                                            t.ensure_compare_poll_loop(window, cx);
                                        }
                                        Err(err) => {
                                            if t.compare_active && t.compare_selection.contains(&p)
                                            {
                                                t.compare_video_errors
                                                    .insert(p, format!("{err:#}"));
                                            }
                                        }
                                    }
                                    cx.notify();
                                });
                            });
                        })
                        .detach();
                    } else {
                        self.compare_video_errors
                            .insert(path.clone(), missing_video_tools_message().to_string());
                    }
                }
            } else if self.cache.get(path).is_some() {
                if self.cache.is_cached_animated(path) {
                    self.compare_anim_frames.entry(path.clone()).or_insert(0);
                }
            } else {
                self.cache
                    .request_full_with_dim(path, 0, gen_id, image_tile_dim);
                need_img_poll = true;
            }
        }

        if need_img_poll || self.cache.has_in_flight() || self.cache.has_pending_done() {
            self.ensure_poll_loop(window, cx);
        }
        self.ensure_compare_poll_loop(window, cx);
        self.ensure_compare_anim_loop(window, cx);
        self.update_window_title(window);
        cx.notify();
    }

    pub(super) fn poll_compare_videos_once(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let paths: Vec<PathBuf> = self.compare_players.keys().cloned().collect();
        let mut changed = false;

        for path in paths {
            let Some(player) = self.compare_players.get_mut(&path) else {
                continue;
            };
            let poll = player.poll_frame();
            if let Some(new_img) = poll.new_frame {
                let (w, h) = poll.frame_size;
                if let Some((old, _, _)) = self
                    .compare_video_frames
                    .insert(path.clone(), (Arc::clone(&new_img), w, h))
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
                self.compare_awaiting_videos.remove(&path);
                self.compare_video_errors.remove(&path);
                changed = true;
            } else {
                let cur_img = self.compare_video_frames.get(&path).map(|(img, _, _)| img);
                for dropped in poll.dropped_images {
                    if cur_img.is_none_or(|c| !Arc::ptr_eq(c, &dropped)) {
                        cx.drop_image(dropped, Some(window));
                    }
                }
            }

            if poll.eof {
                self.compare_awaiting_videos.remove(&path);
                changed = true;
            }
            if let Some(err) = poll.error {
                self.compare_awaiting_videos.remove(&path);
                self.compare_video_errors.insert(path, err);
                changed = true;
            }
        }
        changed
    }

    pub(super) fn compare_videos_need_polling(&self) -> bool {
        self.compare_active
            && self.compare_players.iter().any(|(path, p)| {
                (self.compare_playing && p.is_playing() && !p.is_ended())
                    || self.compare_awaiting_videos.contains(path)
            })
    }

    pub(super) fn ensure_compare_poll_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.compare_poll_running || !self.compare_videos_need_polling() {
            return;
        }
        self.compare_poll_running = true;
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;

                let mut keep_going = false;
                let res = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if !this.compare_active {
                            this.compare_poll_running = false;
                            return;
                        }
                        if this.poll_compare_videos_once(window, cx) {
                            cx.notify();
                        }
                        keep_going = this.compare_videos_need_polling();
                        if !keep_going {
                            this.compare_poll_running = false;
                        }
                    });
                });
                if res.is_err() || !keep_going {
                    let _ = this.update(cx, |this, _| {
                        this.compare_poll_running = false;
                    });
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn ensure_compare_anim_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.compare_anim_running || !self.compare_active || !self.compare_playing {
            return;
        }
        let has_anim = self
            .compare_selection
            .paths()
            .iter()
            .any(|p| !is_supported_video(p) && self.cache.is_cached_animated(p));
        if !has_anim {
            return;
        }
        self.compare_anim_running = true;
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                let next_wait_ms = this
                    .read_with(cx, |this, _| {
                        if !this.compare_active || !this.compare_playing {
                            return None;
                        }
                        let now = Instant::now();
                        let mut min_ms: Option<u64> = None;
                        for p in this.compare_selection.paths() {
                            if is_supported_video(p) || !this.cache.is_cached_animated(p) {
                                continue;
                            }
                            let wait = match this.compare_anim_deadlines.get(p) {
                                Some(&deadline) if deadline > now => {
                                    deadline.duration_since(now).as_millis() as u64
                                }
                                _ => 20,
                            };
                            min_ms = Some(min_ms.map_or(wait, |m| m.min(wait)));
                        }
                        min_ms.map(|m| m.max(16))
                    })
                    .unwrap_or(None);

                let Some(wait_ms) = next_wait_ms else {
                    let _ = this.update(cx, |this, _| this.compare_anim_running = false);
                    break;
                };

                cx.background_executor()
                    .timer(Duration::from_millis(wait_ms))
                    .await;

                let res = weak_win.update(cx, |_, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if !this.compare_active || !this.compare_playing {
                            this.compare_anim_running = false;
                            return;
                        }
                        let now = Instant::now();
                        let mut changed = false;
                        let paths: Vec<PathBuf> = this.compare_selection.paths().to_vec();
                        for p in paths {
                            if is_supported_video(&p) {
                                continue;
                            }
                            let Some(img) = this.cache.get(&p) else {
                                continue;
                            };
                            if !img.meta.is_animated {
                                continue;
                            }
                            let due = this.compare_anim_deadlines.get(&p).copied();
                            if due.is_none() {
                                let cur = *this.compare_anim_frames.get(&p).unwrap_or(&0);
                                let d =
                                    img.frame_delays_ms.get(cur).copied().unwrap_or(100).max(20);
                                this.compare_anim_deadlines
                                    .insert(p, now + Duration::from_millis(d as u64));
                                continue;
                            }
                            if let Some(deadline) = due
                                && now >= deadline
                            {
                                let count = img.meta.frame_count.max(1);
                                let next_frame =
                                    (this.compare_anim_frames.get(&p).copied().unwrap_or(0) + 1)
                                        % count;
                                this.compare_anim_frames.insert(p.clone(), next_frame);
                                let d = img
                                    .frame_delays_ms
                                    .get(next_frame)
                                    .copied()
                                    .unwrap_or(100)
                                    .max(20);
                                this.compare_anim_deadlines
                                    .insert(p, now + Duration::from_millis(d as u64));
                                changed = true;
                            }
                        }
                        if changed {
                            cx.notify();
                        }
                    });
                });
                if res.is_err() {
                    let _ = this.update(cx, |this, _| this.compare_anim_running = false);
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn compare_reset_view_internal(&mut self) {
        self.compare_viewport.reset();
        self.compare_synced_zoom = 1.0;
        self.compare_synced_pan = (0.0, 0.0);
    }

    pub fn compare_cycle_layout(&mut self, cx: &mut Context<Self>) {
        self.compare_layout_mode = self.compare_layout_mode.next();
        self.compare_reset_view_internal();
        self.show_toast(
            if is_en() {
                format!("Compare layout: {}", self.compare_layout_mode.label())
            } else {
                format!("对比布局: {}", self.compare_layout_mode.label())
            },
            cx,
        );
        cx.notify();
    }

    pub fn compare_set_layout(&mut self, mode: CompareLayoutMode, cx: &mut Context<Self>) {
        self.compare_layout_mode = mode;
        self.compare_reset_view_internal();
        self.show_toast(
            if is_en() {
                format!("Compare layout: {}", mode.label())
            } else {
                format!("对比布局: {}", mode.label())
            },
            cx,
        );
        cx.notify();
    }

    pub fn compare_toggle_view_mode(&mut self, cx: &mut Context<Self>) {
        let mut next = self.compare_view_mode.toggle();
        if next.is_ab_mode() && self.compare_selection.len() < 2 {
            next = CompareViewMode::Collage;
        }
        self.compare_set_view_mode(next, cx);
    }

    pub fn compare_set_view_mode(&mut self, mode: CompareViewMode, cx: &mut Context<Self>) {
        if mode.is_ab_mode() && self.compare_selection.len() < 2 {
            self.show_toast(
                tr(
                    "卷帘/叠图对比至少需要选中 2 项",
                    "Swipe / Overlay compare requires at least 2 items",
                ),
                cx,
            );
            return;
        }
        self.compare_view_mode = mode;
        self.compare_wipe_dragging = false;
        self.compare_reset_view_internal();
        self.show_toast(
            if is_en() {
                format!("Compare view: {}", self.compare_view_mode.label())
            } else {
                format!("对比视图: {}", self.compare_view_mode.label())
            },
            cx,
        );
        cx.notify();
    }

    pub fn compare_set_overlay_alpha(&mut self, alpha: f32, cx: &mut Context<Self>) {
        self.compare_overlay_alpha = alpha.clamp(0.0, 1.0);
        cx.notify();
    }

    pub fn compare_swap_ab(&mut self, cx: &mut Context<Self>) {
        if self.compare_selection.len() >= 2 {
            self.compare_move_item(0, 1, cx);
        }
    }

    pub fn compare_reset_view(&mut self, cx: &mut Context<Self>) {
        self.compare_wipe_ratio = 0.5;
        self.compare_reset_view_internal();
        cx.notify();
    }

    pub fn compare_zoom_by(
        &mut self,
        factor: f32,
        anchor: Option<(f32, f32)>,
        cx: &mut Context<Self>,
    ) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        match self.compare_view_mode {
            CompareViewMode::Collage => {
                let (vw, vh) = self.compare_viewport_size;
                let (ax, ay) = anchor.unwrap_or((vw * 0.5, vh * 0.5));
                let lw = self.compare_last_layout.canvas_w;
                let lh = self.compare_last_layout.canvas_h;
                if lw > 0.0 && lh > 0.0 {
                    self.compare_viewport
                        .zoom_at(factor, ax, ay, vw, vh, lw, lh);
                } else {
                    self.compare_viewport.zoom = (self.compare_viewport.zoom * factor)
                        .clamp(MIN_COMPARE_ZOOM, MAX_COMPARE_ZOOM);
                }
            }
            CompareViewMode::SyncedTile | CompareViewMode::SplitWipe | CompareViewMode::Overlay => {
                let old_z = self
                    .compare_synced_zoom
                    .clamp(MIN_COMPARE_ZOOM, MAX_COMPARE_ZOOM);
                let new_z = (old_z * factor).clamp(MIN_COMPARE_ZOOM, MAX_COMPARE_ZOOM);
                if let Some((ax, ay)) = anchor
                    && let Some(tile) = self.compare_last_synced_tiles.iter().find(|t| {
                        let (sx, sy, sw, sh) = t.slot_rect;
                        ax >= sx && ax <= sx + sw && ay >= sy && ay <= sy + sh
                    })
                {
                    let (sx, sy, sw, sh) = tile.slot_rect;
                    let (_, _, bw, bh) = tile.media_rect;
                    if bw > 0.0 && bh > 0.0 {
                        let cx_slot = sx + sw * 0.5;
                        let cy_slot = sy + sh * 0.5;
                        let inv_diff = 1.0 / new_z - 1.0 / old_z;
                        self.compare_synced_pan.0 = (self.compare_synced_pan.0
                            + ((ax - cx_slot) / bw) * inv_diff)
                            .clamp(-0.5, 0.5);
                        self.compare_synced_pan.1 = (self.compare_synced_pan.1
                            + ((ay - cy_slot) / bh) * inv_diff)
                            .clamp(-0.5, 0.5);
                    }
                }
                self.compare_synced_zoom = new_z;
            }
        }
        cx.notify();
    }

    pub fn compare_pan_step(&mut self, dx_sign: f32, dy_sign: f32, cx: &mut Context<Self>) {
        match self.compare_view_mode {
            CompareViewMode::Collage => {
                let (vw, vh) = self.compare_viewport_size;
                let lw = self.compare_last_layout.canvas_w;
                let lh = self.compare_last_layout.canvas_h;
                self.compare_viewport
                    .pan_step_dir(dx_sign, dy_sign, 64.0, vw, vh, lw, lh);
            }
            CompareViewMode::SyncedTile | CompareViewMode::SplitWipe | CompareViewMode::Overlay => {
                let step = 0.08 / self.compare_synced_zoom.max(0.5);
                self.compare_synced_pan.0 =
                    (self.compare_synced_pan.0 + dx_sign * step).clamp(-0.5, 0.5);
                self.compare_synced_pan.1 =
                    (self.compare_synced_pan.1 + dy_sign * step).clamp(-0.5, 0.5);
            }
        }
        cx.notify();
    }

    pub fn compare_toggle_play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.compare_playing = !self.compare_playing;
        for (path, player) in &mut self.compare_players {
            if self.compare_playing {
                let was_ended = player.is_ended();
                player.play();
                if was_ended {
                    self.compare_awaiting_videos.insert(path.clone());
                }
            } else {
                player.pause();
            }
        }
        if self.compare_playing {
            self.compare_anim_deadlines.clear();
            self.ensure_compare_poll_loop(window, cx);
            self.ensure_compare_anim_loop(window, cx);
            self.show_toast(tr("对比播放中", "Compare playing"), cx);
        } else {
            self.show_toast(tr("对比已暂停", "Compare paused"), cx);
        }
        cx.notify();
    }

    pub fn compare_step_frame(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        self.compare_playing = false;
        for (path, player) in &mut self.compare_players {
            player.step_frame(delta);
            if !player.is_ended() {
                self.compare_awaiting_videos.insert(path.clone());
            }
        }
        let _ = self.poll_compare_videos_once(window, cx);
        let paths: Vec<PathBuf> = self.compare_selection.paths().to_vec();
        for p in paths {
            if is_supported_video(&p) {
                continue;
            }
            if let Some(img) = self.cache.get(&p)
                && img.meta.is_animated
            {
                let count = img.meta.frame_count.max(1) as isize;
                let cur = self.compare_anim_frames.get(&p).copied().unwrap_or(0) as isize;
                let next = (cur + delta as isize).rem_euclid(count) as usize;
                self.compare_anim_frames.insert(p, next);
            }
        }
        if !self.compare_awaiting_videos.is_empty() {
            self.ensure_compare_poll_loop(window, cx);
        }
        cx.notify();
    }

    pub fn compare_seek_ratio(&mut self, ratio: f32, window: &mut Window, cx: &mut Context<Self>) {
        if !ratio.is_finite() {
            return;
        }
        let r = ratio.clamp(0.0, 1.0) as f64;
        for (path, player) in &mut self.compare_players {
            let dur = player.duration().as_secs_f64();
            if dur > 0.0 {
                player.seek(Duration::from_secs_f64(dur * r));
                self.compare_awaiting_videos.insert(path.clone());
            }
        }
        self.ensure_compare_poll_loop(window, cx);
        cx.notify();
    }

    pub fn compare_seek_by(
        &mut self,
        delta_secs: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !delta_secs.is_finite() {
            return;
        }
        for (path, player) in &mut self.compare_players {
            let cur = player.position().as_secs_f64();
            let dur = player.duration().as_secs_f64();
            let target = if dur > 0.0 {
                (cur + delta_secs).clamp(0.0, dur)
            } else {
                (cur + delta_secs).max(0.0)
            };
            player.seek(Duration::from_secs_f64(target));
            self.compare_awaiting_videos.insert(path.clone());
        }
        self.ensure_compare_poll_loop(window, cx);
        cx.notify();
    }

    pub fn compare_toggle_loop(&mut self, cx: &mut Context<Self>) {
        self.compare_looping = !self.compare_looping;
        self.config.video_loop = self.compare_looping;
        self.config.save();
        for player in self.compare_players.values_mut() {
            player.set_looping(self.compare_looping);
        }
        self.show_toast(
            if self.compare_looping {
                tr("对比循环: 开", "Compare loop: On")
            } else {
                tr("对比循环: 关", "Compare loop: Off")
            },
            cx,
        );
        cx.notify();
    }

    pub fn compare_cycle_speed(&mut self, cx: &mut Context<Self>) {
        let next = next_speed_value(self.compare_speed);
        self.compare_speed = next;
        for player in self.compare_players.values_mut() {
            player.set_speed(next);
        }
        self.show_toast(
            if is_en() {
                format!("Compare speed: {next:.1}x")
            } else {
                format!("对比倍速: {next:.1}x")
            },
            cx,
        );
        cx.notify();
    }

    pub fn compare_timeline_info(&self) -> (f64, f64, bool) {
        let mut best: Option<(f64, f64)> = None;
        for p in self.compare_selection.paths() {
            if let Some(player) = self.compare_players.get(p) {
                let dur = player.duration().as_secs_f64();
                let pos = player.position().as_secs_f64();
                if best.is_none_or(|(_, bd)| dur > bd) {
                    best = Some((pos, dur));
                }
            }
        }
        let (pos, dur) = best.unwrap_or((0.0, 0.0));
        (pos, dur, self.compare_playing)
    }

    pub fn compare_has_media(&self) -> (bool, bool) {
        let mut has_video = false;
        let mut has_anim = false;
        for p in self.compare_selection.paths() {
            if is_supported_video(p) {
                has_video = true;
            } else if self.cache.is_cached_animated(p) {
                has_anim = true;
            }
        }
        (has_video, has_anim)
    }

    pub fn handle_compare_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        if event.click_count == 2 {
            self.compare_reset_view(cx);
            return;
        }
        if event.click_count > 2 {
            return;
        }
        if self.compare_view_mode == CompareViewMode::SplitWipe {
            let local_x = f32::from(event.position.x) - f32::from(self.compare_viewport_origin.x);
            let inner_w = (self.compare_viewport_size.0 - 24.0).max(1.0);
            let divider_x = 12.0 + inner_w * self.compare_wipe_ratio;
            if (local_x - divider_x).abs() <= 28.0 {
                self.compare_wipe_dragging = true;
                self.compare_dragging = false;
                cx.notify();
                return;
            }
        }
        self.compare_dragging = true;
        self.compare_wipe_dragging = false;
        self.compare_drag_start_pos = (f32::from(event.position.x), f32::from(event.position.y));
        self.compare_drag_start_pan = match self.compare_view_mode {
            CompareViewMode::Collage => (self.compare_viewport.pan_x, self.compare_viewport.pan_y),
            CompareViewMode::SyncedTile | CompareViewMode::SplitWipe | CompareViewMode::Overlay => {
                self.compare_synced_pan
            }
        };
    }

    pub fn handle_compare_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_wipe_dragging {
            if event.pressed_button != Some(MouseButton::Left) {
                self.compare_wipe_dragging = false;
                cx.notify();
                return;
            }
            let local_x = f32::from(event.position.x) - f32::from(self.compare_viewport_origin.x);
            let inner_w = (self.compare_viewport_size.0 - 24.0).max(1.0);
            let next = ((local_x - 12.0) / inner_w).clamp(0.02, 0.98);
            if (next - self.compare_wipe_ratio).abs() >= 0.001 {
                self.compare_wipe_ratio = next;
                cx.notify();
            }
            return;
        }
        if !self.compare_dragging {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.compare_dragging = false;
            cx.notify();
            return;
        }
        let dx = f32::from(event.position.x) - self.compare_drag_start_pos.0;
        let dy = f32::from(event.position.y) - self.compare_drag_start_pos.1;
        let changed = match self.compare_view_mode {
            CompareViewMode::Collage => {
                let (vw, vh) = self.compare_viewport_size;
                let lw = self.compare_last_layout.canvas_w;
                let lh = self.compare_last_layout.canvas_h;
                let prev = (self.compare_viewport.pan_x, self.compare_viewport.pan_y);
                self.compare_viewport.pan_x = self.compare_drag_start_pan.0 + dx;
                self.compare_viewport.pan_y = self.compare_drag_start_pan.1 + dy;
                self.compare_viewport.clamp_pan(vw, vh, lw, lh);
                (self.compare_viewport.pan_x - prev.0).abs() >= 0.25
                    || (self.compare_viewport.pan_y - prev.1).abs() >= 0.25
            }
            CompareViewMode::SyncedTile | CompareViewMode::SplitWipe | CompareViewMode::Overlay => {
                let (bw, bh) = self
                    .compare_last_synced_tiles
                    .first()
                    .map(|t| (t.media_rect.2, t.media_rect.3))
                    .unwrap_or((
                        self.compare_viewport_size.0 * 0.5,
                        self.compare_viewport_size.1 * 0.5,
                    ));
                let ref_w = (bw * self.compare_synced_zoom).max(64.0);
                let ref_h = (bh * self.compare_synced_zoom).max(64.0);
                let next = (
                    (self.compare_drag_start_pan.0 + dx / ref_w).clamp(-0.5, 0.5),
                    (self.compare_drag_start_pan.1 + dy / ref_h).clamp(-0.5, 0.5),
                );
                let moved = (next.0 - self.compare_synced_pan.0).abs() >= 0.0005
                    || (next.1 - self.compare_synced_pan.1).abs() >= 0.0005;
                self.compare_synced_pan = next;
                moved
            }
        };
        if changed {
            cx.notify();
        }
    }

    pub fn handle_compare_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_dragging || self.compare_wipe_dragging {
            self.compare_dragging = false;
            self.compare_wipe_dragging = false;
            cx.notify();
        }
    }

    pub fn handle_compare_scroll(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dy = match event.delta {
            ScrollDelta::Lines(p) => p.y,
            ScrollDelta::Pixels(p) => f32::from(p.y) / 40.0,
        };
        if dy.abs() < 1e-4 {
            return;
        }
        let factor = if dy > 0.0 {
            1.15_f32.powf(dy.min(3.0))
        } else {
            (1.0 / 1.15_f32).powf((-dy).min(3.0))
        };
        let ax = f32::from(event.position.x - self.compare_viewport_origin.x);
        let ay = f32::from(event.position.y - self.compare_viewport_origin.y);
        self.compare_zoom_by(factor, Some((ax, ay)), cx);
    }
}
