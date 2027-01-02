use super::*;

impl LumeView {
    pub fn toggle_pair_raw_jpg(&mut self, cx: &mut Context<Self>) {
        self.config.pair_raw_jpg = !self.config.pair_raw_jpg;
        self.config.save();
        self.show_toast(
            if self.config.pair_raw_jpg {
                tr("RAW+JPG 同名联动: 开", "RAW+JPG Pairing: On")
            } else {
                tr("RAW+JPG 同名联动: 关", "RAW+JPG Pairing: Off")
            },
            cx,
        );
        cx.notify();
    }

    pub(super) fn current_dir_favorite_export_items(&self) -> Vec<(PathBuf, Option<PathBuf>)> {
        let show_raw = self.effective_show_raw();
        let pair_raw = self.config.pair_raw_jpg;
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for e in &self.all_entries {
            if (show_raw || !e.is_raw())
                && self.favorites.contains(&e.fav_key)
                && seen.insert(e.path.clone())
            {
                let companion = if pair_raw {
                    e.companion_raw
                        .clone()
                        .filter(|raw| !self.favorites.contains(&fav_key_for_path(raw)))
                } else {
                    None
                };
                out.push((e.path.clone(), companion));
            }
        }
        out
    }

    /// Exports all favorited media in the current folder (plus companion RAWs if paired) to a chosen folder.
    pub fn export_favorites_to_folder(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let items = self.current_dir_favorite_export_items();
        if items.is_empty() {
            self.show_toast(
                tr(
                    "当前文件夹暂无已收藏项（按 Q 收藏）",
                    "No favorites in current folder (press Q to favorite)",
                ),
                cx,
            );
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("选择收藏导出目标文件夹", "Select Export Destination Folder").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(dest_dir) = paths.into_iter().next()
            {
                let dest_label = dest_dir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| dest_dir.display().to_string());
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        transfer_files_to_dir(&items, &dest_dir, false)
                            .map_err(|e| format!("{e:#}"))
                    })
                    .await;
                let _ = this.update(cx, |this, cx| match res {
                    Ok(s) => {
                        let raw_part = if s.raw_transferred > 0 {
                            format!(" (+{} RAW)", s.raw_transferred)
                        } else {
                            String::new()
                        };
                        let skip_part = if s.skipped > 0 {
                            if is_en() {
                                format!(", {} skipped", s.skipped)
                            } else {
                                format!("，跳过 {} 已存在", s.skipped)
                            }
                        } else {
                            String::new()
                        };
                        let fail_part = if s.failed > 0 {
                            if is_en() {
                                format!(", {} failed", s.failed)
                            } else {
                                format!("，失败 {}", s.failed)
                            }
                        } else {
                            String::new()
                        };
                        this.show_toast(
                            if is_en() {
                                format!(
                                    "Exported {} favorite(s){raw_part} to {dest_label}{skip_part}{fail_part}",
                                    s.transferred
                                )
                            } else {
                                format!(
                                    "已导出 {} 张收藏{raw_part} 至 {dest_label}{skip_part}{fail_part}",
                                    s.transferred
                                )
                            },
                            cx,
                        );
                    }
                    Err(e) => this.show_toast(
                        if is_en() {
                            format!("Export failed: {e}")
                        } else {
                            format!("导出失败: {e}")
                        },
                        cx,
                    ),
                });
            }
        })
        .detach();
    }

    /// Writes standard `xmp:Rating="5"` sidecars beside all favorited photos in the current folder.
    pub fn write_favorites_xmp(&mut self, cx: &mut Context<Self>) {
        let items = self.current_dir_favorite_export_items();
        if items.is_empty() {
            self.show_toast(
                tr(
                    "当前文件夹暂无已收藏项（按 Q 收藏）",
                    "No favorites in current folder (press Q to favorite)",
                ),
                cx,
            );
            return;
        }
        cx.spawn(async move |this, cx| {
            let (ok_count, fail_count) = cx
                .background_executor()
                .spawn(async move {
                    let mut written = 0usize;
                    let mut failed = 0usize;
                    let mut seen_xmp = HashSet::new();
                    for (primary, companion_raw) in items {
                        // Prefer RAW path when paired so XMP targets the RAW stem; both share the same stem.
                        let target = companion_raw.unwrap_or(primary);
                        let xmp = target.with_extension("xmp");
                        if !seen_xmp.insert(xmp) {
                            continue;
                        }
                        match write_xmp_rating(&target, 5) {
                            Ok(_) => written += 1,
                            Err(_) => failed += 1,
                        }
                    }
                    (written, failed)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if fail_count == 0 {
                    this.show_toast(
                        if is_en() {
                            format!("Wrote XMP 5★ sidecars for {ok_count} favorite(s)")
                        } else {
                            format!("已为 {ok_count} 项收藏写入 XMP 5★ 评分文件")
                        },
                        cx,
                    );
                } else {
                    this.show_toast(
                        if is_en() {
                            format!("XMP write finished: {ok_count} succeeded, {fail_count} failed")
                        } else {
                            format!("XMP 写入完成：成功 {ok_count}，失败 {fail_count}")
                        },
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    // ---- Quick Archive 1..9 panel ----

    pub fn toggle_quick_archive(&mut self, cx: &mut Context<Self>) {
        self.show_quick_archive = !self.show_quick_archive;
        if self.show_quick_archive {
            self.show_settings = false;
            self.show_help = false;
            self.show_toolbar_overflow = false;
            self.rename_active = false;
        }
        cx.notify();
    }

    pub fn toggle_quick_archive_move(&mut self, cx: &mut Context<Self>) {
        self.config.quick_archive_move = !self.config.quick_archive_move;
        self.config.save();
        cx.notify();
    }

    pub fn quick_archive_bind_slot(
        &mut self,
        slot: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if slot >= 9 {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                if is_en() {
                    format!(
                        "Select destination folder for Quick Archive slot {}",
                        slot + 1
                    )
                } else {
                    format!("为快捷归档槽位 {} 选择目标目录", slot + 1)
                }
                .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(dir) = paths.into_iter().next()
            {
                let dir_str = dir.to_string_lossy().into_owned();
                let _ = this.update(cx, |this, cx| {
                    if slot < this.config.quick_archive_dirs.len() {
                        this.config.quick_archive_dirs[slot] = dir_str;
                    } else {
                        this.config.quick_archive_dirs.push(dir_str);
                    }
                    this.config.sanitize();
                    this.config.save();
                    this.show_toast(
                        if is_en() {
                            format!("Bound Quick Archive slot {}", slot + 1)
                        } else {
                            format!("已绑定归档槽位 {}", slot + 1)
                        },
                        cx,
                    );
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn quick_archive_clear_slot(&mut self, slot: usize, cx: &mut Context<Self>) {
        if slot < self.config.quick_archive_dirs.len() {
            self.config.quick_archive_dirs.remove(slot);
            self.config.save();
            cx.notify();
        }
    }

    pub fn quick_archive_run_slot(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_active {
            self.show_toast(
                tr(
                    "请先退出对比模式再归档单张文件",
                    "Exit Compare mode before archiving",
                ),
                cx,
            );
            return;
        }
        let Some(dest_str) = self.config.quick_archive_dirs.get(slot).cloned() else {
            self.quick_archive_bind_slot(slot, window, cx);
            return;
        };
        let Some(idx) = self.current_index else {
            self.show_toast(
                tr("当前没有可归档的媒体文件", "No media file to archive"),
                cx,
            );
            return;
        };
        let entry = self.entries[idx].clone();
        if entry.is_stream() {
            self.show_toast(
                tr(
                    "网络视频链接不支持快速归档",
                    "Network video streams cannot be archived",
                ),
                cx,
            );
            return;
        }
        let move_files = self.config.quick_archive_move;
        let companion = if self.config.pair_raw_jpg {
            entry.companion_raw.clone()
        } else {
            None
        };
        let dest_dir = PathBuf::from(&dest_str);
        let dest_label = dest_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(dest_str);

        if move_files {
            let was_active_video = self
                .active_video
                .as_ref()
                .is_some_and(|p| p.path() == entry.path.as_path());
            if was_active_video {
                self.clear_active_video(window, cx);
            }
            if self.compare_players.contains_key(&entry.path)
                || self.compare_video_frames.contains_key(&entry.path)
            {
                self.release_compare_video_entry(&entry.path, window, cx);
            }
        }

        let src_path = entry.path.clone();
        let entry_name = entry.name.clone();
        let comp_bg = companion.clone();
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    transfer_files_to_dir(&[(src_path.clone(), comp_bg)], &dest_dir, move_files)
                        .map(|s| (src_path, s))
                        .map_err(|e| format!("{e}"))
                })
                .await;
            let _ = weak_win.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| match res {
                    Ok((done_path, s)) if s.transferred > 0 => {
                        let verb = if move_files {
                            tr("已移动", "Moved")
                        } else {
                            tr("已复制", "Copied")
                        };
                        let raw_note = if s.raw_transferred > 0 {
                            tr(" (+同名 RAW)", " (+paired RAW)")
                        } else {
                            ""
                        };
                        if move_files {
                            let cur_idx = this.entries.iter().position(|e| e.path == done_path);
                            this.remove_paths_from_state(
                                &done_path,
                                companion.as_deref(),
                                cur_idx,
                                window,
                                cx,
                            );
                        }
                        this.show_toast(
                            format!("{verb} {entry_name}{raw_note} → {dest_label}"),
                            cx,
                        );
                    }
                    Ok((_, s)) if s.skipped > 0 => {
                        this.show_toast(
                            if is_en() {
                                format!("File already exists in destination: {entry_name}")
                            } else {
                                format!("目标目录已存在同名文件: {entry_name}")
                            },
                            cx,
                        );
                    }
                    Ok(_) => this.show_toast(tr("归档失败", "Archive failed"), cx),
                    Err(e) => this.show_toast(
                        if is_en() {
                            format!("Archive failed: {e}")
                        } else {
                            format!("归档失败: {e}")
                        },
                        cx,
                    ),
                });
            });
        })
        .detach();
    }

    // ---- Quick Rename (F2) ----

    pub fn open_rename_dialog(&mut self, cx: &mut Context<Self>) {
        if self.compare_active {
            self.show_toast(
                tr(
                    "请先退出对比模式再重命名",
                    "Exit Compare mode before renaming",
                ),
                cx,
            );
            return;
        }
        let Some(entry) = self.current_entry() else {
            return;
        };
        if entry.is_stream() {
            self.show_toast(
                tr(
                    "网络视频链接不支持重命名",
                    "Network video streams cannot be renamed",
                ),
                cx,
            );
            return;
        }
        let stem = entry
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| entry.name.clone());
        let ext = entry
            .path
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.rename_stem = stem;
        self.rename_ext = ext;
        self.rename_active = true;
        self.ime_marked_range = None;
        self.show_settings = false;
        self.show_help = false;
        self.show_quick_archive = false;
        self.show_smart_cull = false;
        self.url_dialog_active = false;
        self.show_toolbar_overflow = false;
        cx.notify();
    }

    pub fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.rename_active = false;
        self.ime_marked_range = None;
        cx.notify();
    }

    pub fn commit_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.rename_active {
            return;
        }
        self.ime_marked_range = None;
        let Some(idx) = self.current_index else {
            self.rename_active = false;
            cx.notify();
            return;
        };
        let entry = self.entries[idx].clone();
        let companion = if self.config.pair_raw_jpg {
            entry.companion_raw.clone()
        } else {
            None
        };
        let was_active_video = self
            .active_video
            .as_ref()
            .is_some_and(|p| p.path() == entry.path.as_path());
        if was_active_video {
            self.clear_active_video(window, cx);
        }

        match rename_media_with_companion(&entry.path, companion.as_deref(), &self.rename_stem) {
            Ok((new_primary, new_raw)) => {
                self.rename_active = false;
                self.scan_seq = self.scan_seq.wrapping_add(1);
                self.clear_smart_cull();
                let dropped = self.cache.remove_path(&entry.path);
                for img in dropped {
                    cx.drop_image(img, Some(window));
                }
                if let Some(old_raw) = companion.as_ref() {
                    for img in self.cache.remove_path(old_raw) {
                        cx.drop_image(img, Some(window));
                    }
                }
                // Preserve favorite status across rename (coalesced into a single save).
                let mut favs_dirty = false;
                if self.favorites.remove(&entry.fav_key) {
                    self.favorites.insert(fav_key_for_path(&new_primary));
                    favs_dirty = true;
                }
                if let (Some(old_raw), Some(nr)) = (companion.as_ref(), new_raw.as_ref()) {
                    let old_rk = fav_key_for_path(old_raw);
                    if self.favorites.remove(&old_rk) {
                        self.favorites.insert(fav_key_for_path(nr));
                        favs_dirty = true;
                    }
                }
                if favs_dirty {
                    save_favorites(&self.favorites);
                }
                let new_name = new_primary
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let raw_note = if new_raw.is_some() {
                    tr(" (+同名 RAW)", " (+paired RAW)")
                } else {
                    ""
                };
                if let Some(dir) = self.current_dir.clone() {
                    self.load_directory_async(dir, Some(new_primary), false, window, cx);
                }
                self.show_toast(
                    if is_en() {
                        format!("Renamed to {new_name}{raw_note}")
                    } else {
                        format!("已重命名为 {new_name}{raw_note}")
                    },
                    cx,
                );
                cx.notify();
            }
            Err(e) => {
                if was_active_video {
                    self.select_index(idx, window, cx);
                }
                self.show_toast(format!("{e}"), cx);
            }
        }
    }

    pub(super) fn remove_paths_from_state(
        &mut self,
        primary: &Path,
        companion_raw: Option<&Path>,
        entry_idx: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Bump `scan_seq` so any in-flight live watcher rescan started before this delete/move
        // is discarded instead of resurrecting deleted files back into `all_entries`.
        self.scan_seq = self.scan_seq.wrapping_add(1);
        self.clear_smart_cull();
        let mut favs_dirty = false;
        for p in std::iter::once(primary).chain(companion_raw) {
            let dropped = self.cache.remove_path(p);
            for img in dropped {
                cx.drop_image(img, Some(window));
            }
            self.reader_aspect_cache.remove(p);
            self.compare_selection.remove(p);
            if self.selection_anchor.as_deref() == Some(p) {
                self.selection_anchor = None;
            }
            self.compare_anim_frames.remove(p);
            self.compare_anim_deadlines.remove(p);
            self.all_entries.retain(|e| e.path.as_path() != p);
            if self.favorites.remove(&fav_key_for_path(p)) {
                favs_dirty = true;
            }
        }
        if favs_dirty {
            save_favorites(&self.favorites);
        }
        attach_raw_companions(&mut self.all_entries);
        self.ext_summary = summarize_extensions(&self.all_entries);
        self.refresh_fav_count();

        let prev_idx = entry_idx
            .or_else(|| {
                self.entries
                    .iter()
                    .position(|e| e.path.as_path() == primary)
            })
            .unwrap_or(0);
        self.entries.retain(|e| {
            e.path.as_path() != primary && companion_raw.is_none_or(|r| e.path.as_path() != r)
        });
        if self.entries.is_empty() {
            self.current_index = None;
            self.clear_active_image(window, cx);
            self.clear_active_video(window, cx);
            self.folder_empty_message = Some(
                tr(
                    "此文件夹已无匹配的图片或视频文件",
                    "No matching images or videos left in this folder",
                )
                .to_string(),
            );
            self.update_window_title(window);
            cx.notify();
        } else {
            let next_idx = prev_idx.min(self.entries.len() - 1);
            self.select_index(next_idx, window, cx);
        }
    }

    pub fn set_max_cache_mb(&mut self, mb: usize, cx: &mut Context<Self>) {
        let clamped = mb.clamp(64, 8192);
        self.config.max_cache_mb = clamped;
        self.config.save();
        self.cache.set_max_cache_mb(clamped);
        let active_p = self.current_entry().map(|e| e.path.clone());
        let mut pinned_owned: Vec<PathBuf> = Vec::new();
        if let Some(p) = active_p {
            pinned_owned.push(p);
        }
        if self.compare_active {
            pinned_owned.extend(self.compare_selection.paths().iter().cloned());
        }
        let pinned_refs: Vec<&Path> = pinned_owned.iter().map(PathBuf::as_path).collect();
        let _ = self.cache.evict_to_budget(&pinned_refs);
        self.show_toast(
            if is_en() {
                format!("Cache limit set to {clamped} MB")
            } else {
                format!("缓存上限已设为 {clamped} MB")
            },
            cx,
        );
        cx.notify();
    }

    /// Spawns background directory enumeration for any expanded uncached folder-tree nodes so
    /// switching to Pro Mode or expanding large/network folders never blocks the UI thread.
    pub fn schedule_folder_tree_loads(&mut self, cx: &mut Context<Self>) {
        let (gen_id, pending) = self.folder_tree.take_pending_loads();
        if pending.is_empty() {
            return;
        }
        for dir in pending {
            cx.spawn(async move |this, cx| {
                let dir_bg = dir.clone();
                let children = cx
                    .background_executor()
                    .spawn(async move { crate::folder_tree::list_subdirectories(&dir_bg) })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this
                        .folder_tree
                        .apply_loaded_children(gen_id, dir, children)
                    {
                        this.schedule_folder_tree_loads(cx);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    pub fn toggle_folder_tree(&mut self, cx: &mut Context<Self>) {
        self.folder_tree_resizing = false;
        self.config.show_folder_tree = !self.config.show_folder_tree;
        if self.config.show_folder_tree {
            self.schedule_folder_tree_loads(cx);
        }
        self.config.save();
        cx.notify();
    }

    pub fn folder_tree_toggle_expand(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.folder_tree.toggle_expand(&path);
        self.schedule_folder_tree_loads(cx);
        cx.notify();
    }

    pub fn folder_tree_select(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            let exists = cx
                .background_executor()
                .spawn({
                    let p = path.clone();
                    async move { p.is_dir() }
                })
                .await;
            let _ = weak_win.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if !exists {
                        this.show_toast(
                            tr(
                                "文件夹不存在或无法访问",
                                "Folder does not exist or is inaccessible",
                            ),
                            cx,
                        );
                        this.folder_tree.refresh();
                        this.schedule_folder_tree_loads(cx);
                        cx.notify();
                        return;
                    }
                    if this.compare_active {
                        this.compare_active = false;
                        this.compare_dragging = false;
                        this.release_all_compare_resources(window, cx);
                    }
                    this.folder_tree.sync_to_dir(&path);
                    this.schedule_folder_tree_loads(cx);
                    // On narrow/portrait remote screens, auto-close the overlay folder drawer after picking a folder.
                    if this.last_window_width < 780.0 && this.config.show_folder_tree {
                        this.config.show_folder_tree = false;
                    }
                    this.load_directory_into_view(path, window, cx);
                });
            });
        })
        .detach();
    }

    pub fn folder_tree_go_up(&mut self, cx: &mut Context<Self>) {
        self.folder_tree.go_up();
        self.schedule_folder_tree_loads(cx);
        cx.notify();
    }

    pub fn folder_tree_set_sort(&mut self, sort_by: FolderSortBy, cx: &mut Context<Self>) {
        if self.config.folder_tree_sort_by == sort_by {
            self.config.folder_tree_sort_desc = !self.config.folder_tree_sort_desc;
        } else {
            self.config.folder_tree_sort_by = sort_by;
            self.config.folder_tree_sort_desc = matches!(sort_by, FolderSortBy::Modified);
        }
        self.folder_tree.set_sort(
            self.config.folder_tree_sort_by,
            self.config.folder_tree_sort_desc,
        );
        self.config.save();
        cx.notify();
    }

    pub fn folder_tree_refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.folder_tree.refresh();
        self.schedule_folder_tree_loads(cx);
        if let Some(dir) = self.current_dir.clone()
            && dir.is_dir()
        {
            let cur_path = self.current_entry().map(|e| e.path.clone());
            self.load_directory_async(dir, cur_path, false, window, cx);
        }
        self.show_toast(tr("目录已刷新", "Folder refreshed"), cx);
        cx.notify();
    }

    /// Prompts for a custom `ffmpeg.exe` or folder path and reloads video tooling live.
    pub fn pick_ffmpeg_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: false,
            prompt: Some(
                tr(
                    "选择 ffmpeg.exe 或所在目录",
                    "Select ffmpeg.exe or its folder",
                )
                .into(),
            ),
        });
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(chosen) = paths.into_iter().next()
            {
                let chosen_str = chosen.to_string_lossy().into_owned();
                let _ = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.config.ffmpeg_path = Some(chosen_str);
                        this.config.save();
                        this.reload_video_tools(window, cx);
                    });
                });
            }
        })
        .detach();
    }

    pub fn clear_ffmpeg_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.ffmpeg_path = None;
        self.config.save();
        self.reload_video_tools(window, cx);
    }

    pub(super) fn reload_video_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tools = find_video_tools(self.config.ffmpeg_path.as_deref());
        self.video_tools = tools.clone();
        self.cache.set_video_tools(tools.clone());
        self.refresh_local_component_status(cx);
        if let Some(t) = tools {
            self.show_toast(
                if is_en() {
                    format!("Detected FFmpeg: {}", t.ffmpeg.display())
                } else {
                    format!("已检测到 FFmpeg: {}", t.ffmpeg.display())
                },
                cx,
            );
            if let Some(idx) = self.current_index
                && self.entries.get(idx).is_some_and(ImageEntry::is_video)
            {
                self.select_index(idx, window, cx);
            }
        } else {
            self.show_toast(
                tr(
                    "未在指定路径或系统环境中找到 ffmpeg / ffprobe",
                    "ffmpeg / ffprobe not found at the specified path or in PATH",
                ),
                cx,
            );
        }
        cx.notify();
    }

    pub fn handle_tree_resize_start(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        self.folder_tree_resizing = true;
        self.dragging = false;
        self.compare_dragging = false;
        self.folder_tree_resize_start_x = f32::from(event.position.x);
        self.folder_tree_resize_start_width = self.config.folder_tree_width;
        cx.stop_propagation();
    }

    pub fn handle_tree_resize_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.folder_tree_resizing {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.folder_tree_resizing = false;
            self.config.save();
            return;
        }
        let dx = f32::from(event.position.x) - self.folder_tree_resize_start_x;
        let raw_w = self.folder_tree_resize_start_width + dx;
        if raw_w < 110.0 {
            self.folder_tree_resizing = false;
            self.config.show_folder_tree = false;
            self.config.folder_tree_width = self.folder_tree_resize_start_width.max(180.0);
            self.config.save();
            cx.notify();
            return;
        }
        let next_w = raw_w.clamp(160.0, 520.0);
        if (next_w - self.config.folder_tree_width).abs() >= 0.5 {
            self.config.folder_tree_width = next_w;
            cx.notify();
        }
    }

    /// Global mouse-move handler on the root container: keeps active drags alive across
    /// panel boundaries and immediately releases any drag if the left button is no longer held.
    pub fn handle_root_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let left_held = event.pressed_button == Some(MouseButton::Left);
        if !left_held {
            let mut changed = false;
            if self.active_grading_slider.take().is_some() {
                changed = true;
            }
            if self.folder_tree_resizing {
                self.folder_tree_resizing = false;
                self.config.save();
                changed = true;
            }
            if self.dragging {
                self.dragging = false;
                changed = true;
            }
            if self.compare_dragging || self.compare_wipe_dragging {
                self.compare_dragging = false;
                self.compare_wipe_dragging = false;
                changed = true;
            }
            self.gallery_drag_pending = None;
            if changed {
                cx.notify();
            }
            self.update_minimal_pill_for_cursor(event, window, cx);
            return;
        }
        if let Some((kind, ox, tw)) = self.active_grading_slider {
            if tw > 1.0 {
                let r = ((f32::from(event.position.x) - ox) / tw).clamp(0.0, 1.0);
                self.apply_grading_slider_ratio(kind, r, window, cx);
            }
            return;
        }
        if let Some((drag_idx, (sx, sy))) = self.gallery_drag_pending {
            let dx = f32::from(event.position.x) - sx;
            let dy = f32::from(event.position.y) - sy;
            if dx.hypot(dy) >= 6.0 {
                self.gallery_drag_pending = None;
                self.begin_gallery_ole_drag(drag_idx, window, cx);
                return;
            }
        }
        if self.folder_tree_resizing {
            self.handle_tree_resize_move(event, window, cx);
        } else if self.compare_dragging || self.compare_wipe_dragging {
            self.handle_compare_mouse_move(event, window, cx);
        } else if self.dragging {
            self.handle_canvas_mouse_move(event, window, cx);
        }
    }

    /// Global mouse-up handler on the root container so releasing outside the canvas
    /// never leaves an image stuck following the cursor (and completes fast edge swipes).
    pub fn handle_root_mouse_up(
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
        let mut changed = false;
        if self.active_grading_slider.take().is_some() {
            changed = true;
        }
        if self.folder_tree_resizing {
            self.folder_tree_resizing = false;
            self.config.save();
            changed = true;
        }
        if self.dragging {
            self.dragging = false;
            changed = true;
        }
        if self.compare_dragging || self.compare_wipe_dragging {
            self.compare_dragging = false;
            self.compare_wipe_dragging = false;
            changed = true;
        }
        self.gallery_drag_pending = None;
        if changed {
            cx.notify();
        }
    }

    pub fn save_as_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_as_dialog_with_ext("png", window, cx);
    }

    pub fn save_as_dialog_with_ext(
        &mut self,
        default_ext: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.current_entry() else {
            self.show_toast(tr("当前没有可保存的图片", "No image to save"), cx);
            return;
        };
        let src_path = entry.path.clone();
        if entry.is_video() || entry.is_stream() {
            self.show_toast(
                tr(
                    "视频或网络流请使用工具栏无损截图功能",
                    "Use Lossless Screenshot in the toolbar for videos or streams",
                ),
                cx,
            );
            return;
        }
        // Only reuse in-memory `active_image` when it belongs to `src_path`; in multi-mode
        // scrolling (`VerticalFlow`/`Webtoon`) `current_index` advances independently.
        let active_matches_src = !self.is_reader_multi_mode()
            && self.active_image.is_some()
            && self.active_image_path.as_deref() == Some(src_path.as_path());
        let base_img = if active_matches_src {
            if let Some((ov, _, _)) = &self.transformed_override {
                Some(ov.clone())
            } else {
                self.active_image.as_ref().map(|d| d.render_image.clone())
            }
        } else {
            self.cache.peek(&src_path).map(|d| d.render_image)
        };
        let is_true_raw = active_matches_src
            && is_supported_raw(&src_path)
            && self
                .active_image
                .as_ref()
                .is_some_and(|d| !d.meta.raw_is_preview);
        let needs_full_decode = !active_matches_src
            || base_img.is_none()
            || (self.active_video.is_none()
                && self.active_image.as_ref().is_some_and(|d| {
                    d.is_progressive_proxy || (is_true_raw && d.meta.downscaled_for_gpu)
                }));
        let transform = if active_matches_src {
            self.transform
        } else {
            ViewTransform::default()
        };
        let active_lut = if active_matches_src && self.is_lut_effect_active() {
            self.active_lut.clone()
        } else {
            None
        };
        let active_grading =
            if active_matches_src && self.lut_enabled && !self.color_grading.is_identity() {
                Some(self.color_grading)
            } else {
                None
            };
        let lut_strength = self.lut_strength;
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
        let ext = default_ext.trim_start_matches('.');
        let ext = if ext.is_empty() { "png" } else { ext };
        let default_ext_owned = ext.to_string();
        let suggested = if let Some(lut) = &active_lut {
            format!("{stem}_lut_{}.{ext}", lut.export_slug())
        } else if active_grading.is_some() {
            format!("{stem}_graded.{ext}")
        } else if transform.is_identity() {
            format!("{stem}_export.{ext}")
        } else {
            format!("{stem}_edited.{ext}")
        };
        let frame_idx = if active_matches_src {
            self.current_frame
        } else {
            0
        };
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut dest))) = rx.await {
                if dest.extension().is_none() {
                    dest.set_extension(&default_ext_owned);
                }
                let save_res = cx
                    .background_executor()
                    .spawn(async move {
                        let same_file = dest.to_string_lossy().eq_ignore_ascii_case(
                            &src_path.to_string_lossy(),
                        ) || (dest.exists()
                            && std::fs::canonicalize(&dest).ok()
                                == std::fs::canonicalize(&src_path).ok());
                        if same_file || is_supported_raw(&dest) {
                            return Err(tr(
                                "为保护原图/RAW，禁止覆盖源文件，请另存为新副本（PNG/JPG/WebP 等）",
                                "Cannot overwrite the original image or RAW file; please save as a new copy (PNG/JPG/WebP)",
                            )
                            .to_string());
                        }
                        let mut target_img = if needs_full_decode {
                            let full = if is_true_raw {
                                crate::decoder::decode_raw_sensor_image(&src_path, None)
                                    .map_err(|e| format!("{e:#}"))?
                            } else {
                                decode_full(&src_path).map_err(|e| format!("{e:#}"))?
                            };
                            if transform.is_identity() {
                                full.render_image
                            } else {
                                apply_view_transform(&full, transform).0
                            }
                        } else if let Some(img) = base_img {
                            img
                        } else {
                            return Err(tr("当前没有可保存的图片", "No image to save").to_string());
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
                                tr("应用调色与 LUT 失败", "Failed to apply grading & LUT")
                                    .to_string()
                            })?;
                            out_frame = 0;
                        }
                        save_frame_to_path(&target_img, out_frame, &dest)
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
                        this.show_toast(
                            if is_en() {
                                format!("Saved: {name}")
                            } else {
                                format!("已保存: {name}")
                            },
                            cx,
                        );
                    }
                    Err(e) => this.show_toast(
                        if is_en() {
                            format!("Save failed: {e}")
                        } else {
                            format!("保存失败: {e}")
                        },
                        cx,
                    ),
                });
            }
        })
        .detach();
    }

    pub fn clear_smart_cull(&mut self) {
        if let Some(flag) = self.smart_cull_cancel.take() {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.smart_cull_gen = self.smart_cull_gen.wrapping_add(1);
        self.smart_cull_busy = false;
        self.smart_cull_progress = (0, 0);
        self.smart_cull_report = None;
        self.show_smart_cull = false;
    }

    pub fn toggle_or_run_smart_cull(&mut self, cx: &mut Context<Self>) {
        if self.smart_cull_busy || self.smart_cull_report.is_some() {
            self.show_smart_cull = !self.show_smart_cull;
            if self.show_smart_cull {
                self.show_settings = false;
                self.show_help = false;
                self.show_quick_archive = false;
                self.rename_active = false;
                self.url_dialog_active = false;
                self.ime_marked_range = None;
                self.context_menu_pos = None;
            }
            cx.notify();
            return;
        }
        self.start_smart_cull_scan(cx);
    }

    pub fn start_smart_cull_scan(&mut self, cx: &mut Context<Self>) {
        let targets: Vec<ImageEntry> = self
            .entries
            .iter()
            .filter(|e| e.kind() != crate::folder::MediaKind::Video)
            .cloned()
            .collect();
        let total = targets.len();
        if total < 2 {
            self.show_toast(
                tr(
                    "当前列表不足 2 张图片，无需进行连拍/相似分组",
                    "Need at least 2 images to group bursts / similar shots",
                ),
                cx,
            );
            return;
        }
        if let Some(flag) = self.smart_cull_cancel.take() {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.smart_cull_gen = self.smart_cull_gen.wrapping_add(1);
        let scan_gen = self.smart_cull_gen;
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let done = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        self.smart_cull_cancel = Some(Arc::clone(&cancel));
        self.smart_cull_busy = true;
        self.smart_cull_progress = (0, total);
        self.show_smart_cull = true;
        self.show_settings = false;
        self.show_help = false;
        self.show_quick_archive = false;
        self.rename_active = false;
        self.url_dialog_active = false;
        self.ime_marked_range = None;
        self.context_menu_pos = None;
        cx.notify();

        let (tx, rx) = std::sync::mpsc::channel();
        let done_worker = Arc::clone(&done);
        let cancel_worker = Arc::clone(&cancel);
        std::thread::Builder::new()
            .name("lumeview-smart-cull".into())
            .spawn(move || {
                let report =
                    crate::smart_cull::analyze_entries(&targets, done_worker, cancel_worker);
                let _ = tx.send(report);
            })
            .ok();

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                let cur = done.load(std::sync::atomic::Ordering::Relaxed).min(total);
                match rx.try_recv() {
                    Ok(report) => {
                        let _ = this.update(cx, |this, cx| {
                            if this.smart_cull_gen != scan_gen {
                                return;
                            }
                            this.smart_cull_busy = false;
                            this.smart_cull_cancel = None;
                            this.smart_cull_progress = (total, total);
                            let group_cnt = report.groups.len();
                            let scanned = report.scanned_count;
                            this.smart_cull_report = Some(report);
                            if group_cnt == 0 {
                                this.show_toast(
                                    if is_en() {
                                        format!("Scanned {scanned} images; no bursts or similar duplicates found")
                                    } else {
                                        format!("已扫描 {scanned} 张图片，未发现连拍或相似重复图")
                                    },
                                    cx,
                                );
                            } else {
                                this.show_toast(
                                    if is_en() {
                                        format!(
                                            "Found {group_cnt} burst / similar groups; sharpest shots highlighted"
                                        )
                                    } else {
                                        format!(
                                            "已识别 {group_cnt} 组连拍 / 相似图，已标出每组最清晰照片"
                                        )
                                    },
                                    cx,
                                );
                            }
                            cx.notify();
                        });
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        let _ = this.update(cx, |this, cx| {
                            if this.smart_cull_gen == scan_gen {
                                this.smart_cull_busy = false;
                                this.smart_cull_cancel = None;
                                cx.notify();
                            }
                        });
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        let keep_going = this
                            .update(cx, |this, cx| {
                                if this.smart_cull_gen != scan_gen || !this.smart_cull_busy {
                                    return false;
                                }
                                let changed = this.smart_cull_progress.0 != cur;
                                this.smart_cull_progress = (cur, total);
                                if this.show_smart_cull && changed {
                                    cx.notify();
                                }
                                true
                            })
                            .unwrap_or(false);
                        if !keep_going {
                            break;
                        }
                    }
                }
            }
        })
        .detach();
    }

    pub fn cancel_smart_cull_scan(&mut self, cx: &mut Context<Self>) {
        if let Some(flag) = self.smart_cull_cancel.take() {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.smart_cull_gen = self.smart_cull_gen.wrapping_add(1);
        self.smart_cull_busy = false;
        self.show_smart_cull = false;
        cx.notify();
    }

    pub fn smart_cull_favorite_group_best(&mut self, group_idx: usize, cx: &mut Context<Self>) {
        let best_key = self
            .smart_cull_report
            .as_ref()
            .and_then(|r| r.groups.get(group_idx))
            .and_then(|g| g.items.iter().find(|it| it.is_best))
            .map(|it| (it.fav_key.clone(), it.name.clone()));
        let Some((key, name)) = best_key else {
            return;
        };
        if self.favorites.insert(key) {
            save_favorites(&self.favorites);
            self.refresh_fav_count();
            self.show_toast(
                if is_en() {
                    format!("Favorited group best: {name}")
                } else {
                    format!("已收藏组内最佳: {name}")
                },
                cx,
            );
        } else {
            self.show_toast(
                if is_en() {
                    format!("Already favorited: {name}")
                } else {
                    format!("已在收藏中: {name}")
                },
                cx,
            );
        }
        cx.notify();
    }

    pub fn smart_cull_favorite_all_best(&mut self, cx: &mut Context<Self>) {
        let Some(report) = &self.smart_cull_report else {
            return;
        };
        let mut added = 0usize;
        for g in &report.groups {
            if let Some(best) = g.items.iter().find(|it| it.is_best)
                && self.favorites.insert(best.fav_key.clone())
            {
                added += 1;
            }
        }
        if added > 0 {
            save_favorites(&self.favorites);
            self.refresh_fav_count();
            self.show_toast(
                if is_en() {
                    format!("Favorited {added} sharpest shot(s) across all groups")
                } else {
                    format!("已一键收藏 {added} 张组内最清晰照片")
                },
                cx,
            );
        } else {
            self.show_toast(
                tr(
                    "全部组内最佳照片均已在收藏中",
                    "All group best shots are already favorited",
                ),
                cx,
            );
        }
        cx.notify();
    }

    pub fn smart_cull_compare_group(
        &mut self,
        group_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = self
            .smart_cull_report
            .as_ref()
            .and_then(|r| r.groups.get(group_idx))
            .map(|g| g.items.iter().map(|it| it.path.clone()).collect::<Vec<_>>());
        let Some(paths) = paths else {
            return;
        };
        self.show_smart_cull = false;
        self.enter_compare_with_paths(paths, window, cx);
    }

    pub fn smart_cull_jump_to_path(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(idx) = self.entries.iter().position(|e| e.path == path) {
            self.show_smart_cull = false;
            self.select_index(idx, window, cx);
        }
    }
}
