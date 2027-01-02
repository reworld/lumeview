use super::*;

impl LumeView {
    pub fn open_paths(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let mut media_paths = Vec::new();
        let mut seen = HashSet::new();
        for p in &paths {
            if p.is_file() && is_supported_media(p) && seen.insert(p.clone()) {
                media_paths.push(p.clone());
            }
        }
        if media_paths.len() > 1 {
            self.minimal_mode = false;
            if let Some(parent) = media_paths[0].parent().map(Path::to_path_buf) {
                self.clear_smart_cull();
                self.reader_aspect_cache.clear();
                self.current_dir = Some(parent.clone());
                if self.folder_tree.root.is_none() {
                    self.folder_tree.set_root(parent.clone());
                } else {
                    self.folder_tree.sync_to_dir(&parent);
                }
                self.folder_empty_message = None;
                self.ext_filter = None;
                self.favorites_only = false;
                self.config.media_filter = MediaFilter::All;
                if media_paths.iter().any(|p| is_supported_raw(p)) {
                    self.session_allow_raw = true;
                }
                self.load_directory_async(parent, Some(media_paths[0].clone()), false, window, cx);
            }
            self.enter_compare_with_paths(media_paths, window, cx);
            return;
        }
        if let Some(first) = paths.into_iter().next() {
            self.open_path(first, window, cx);
        }
    }

    pub fn open_url_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.url_dialog_error = None;
        self.ime_marked_range = None;
        if let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text())
            && let Some(valid) = normalize_stream_url(&clip)
        {
            self.url_dialog_input = valid;
        }
        self.url_dialog_active = true;
        self.show_settings = false;
        self.show_help = false;
        self.show_quick_archive = false;
        self.show_smart_cull = false;
        self.rename_active = false;
        self.context_menu_pos = None;
        self.show_video_enhance_menu = false;
        if !self.component_probed_once && !self.component_probing {
            self.refresh_local_component_status(cx);
        }
        cx.notify();
    }

    pub fn cancel_url_dialog(&mut self, cx: &mut Context<Self>) {
        self.url_dialog_active = false;
        self.url_dialog_error = None;
        self.ime_marked_range = None;
        cx.notify();
    }

    pub fn clear_url_dialog(&mut self, cx: &mut Context<Self>) {
        self.url_dialog_input.clear();
        self.url_dialog_error = None;
        self.ime_marked_range = None;
        cx.notify();
    }

    pub fn paste_url_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text()) {
            let cleaned: String = clip
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(2048)
                .collect();
            if !cleaned.is_empty() {
                self.ime_marked_range = None;
                if normalize_stream_url(&cleaned).is_some() || self.url_dialog_input.is_empty() {
                    self.url_dialog_input = cleaned;
                } else {
                    let cur_chars = self.url_dialog_input.chars().count();
                    let remaining = 2048usize.saturating_sub(cur_chars);
                    if remaining > 0 {
                        self.url_dialog_input
                            .extend(cleaned.chars().take(remaining));
                    }
                }
                self.url_dialog_error = None;
                cx.notify();
            }
        }
    }

    pub fn submit_url_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ime_marked_range = None;
        let Some(url) = normalize_stream_url(&self.url_dialog_input) else {
            self.url_dialog_error = Some(
                tr(
                    "请输入有效的网络视频链接（支持 http://、https://、rtsp://、rtmp:// 等）",
                    "Enter a valid network video URL (http://, https://, rtsp://, rtmp://, etc.)",
                )
                .to_string(),
            );
            cx.notify();
            return;
        };
        self.url_dialog_active = false;
        self.url_dialog_error = None;
        self.url_dialog_input = url.clone();
        self.open_stream_url(url, window, cx);
    }

    pub fn open_stream_url(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(clean_url) = normalize_stream_url(&url) else {
            self.show_toast(tr("无效的网络视频链接", "Invalid network video URL"), cx);
            return;
        };
        if self.compare_active {
            self.compare_active = false;
            self.compare_dragging = false;
            self.release_all_compare_resources(window, cx);
        }
        self.clear_smart_cull();
        self.reader_aspect_cache.clear();
        let _ = self.cache.bump_folder_epoch();
        self.cache.clear_all_pending_full();
        self.cache.clear_pending_thumbs();
        self.current_dir = None;
        self.dir_watcher = None;
        self.folder_empty_message = None;
        self.ext_filter = None;
        self.favorites_only = false;
        if matches!(
            self.config.media_filter,
            MediaFilter::ImagesOnly | MediaFilter::RawOnly
        ) {
            self.config.media_filter = MediaFilter::All;
        }
        let item = ImageEntry::from_stream_url(&clean_url);
        self.all_entries = vec![item.clone()];
        self.ext_summary = summarize_extensions(&self.all_entries);
        self.refresh_fav_count();
        self.entries = vec![item];
        self.select_index(0, window, cx);
    }

    pub fn open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if is_stream_url(&path) {
            self.open_stream_url(path.to_string_lossy().into_owned(), window, cx);
            return;
        }
        if !path.exists() {
            self.show_toast(tr("路径不存在", "Path does not exist"), cx);
            return;
        }
        if self.compare_active {
            self.compare_active = false;
            self.compare_dragging = false;
            self.release_all_compare_resources(window, cx);
        }
        if path.is_dir() {
            self.minimal_mode = false;
            self.cache.set_derive_thumbs(self.config.show_gallery);
            self.folder_tree.set_root(path.clone());
            self.load_directory_into_view(path, window, cx);
            return;
        }
        if !is_supported_media(&path) {
            self.show_toast(tr("不支持此文件格式", "Unsupported file format"), cx);
            return;
        }

        let Some(parent) = path.parent().map(Path::to_path_buf) else {
            self.show_toast(tr("无法定位所在文件夹", "Cannot locate parent folder"), cx);
            return;
        };

        let same_dir = self.current_dir.as_ref() == Some(&parent);
        if !same_dir || self.all_entries.is_empty() {
            self.clear_smart_cull();
            self.reader_aspect_cache.clear();
            self.current_dir = Some(parent.clone());
            if !self.minimal_mode {
                if self.folder_tree.root.is_none() {
                    self.folder_tree.set_root(parent.clone());
                } else {
                    self.folder_tree.sync_to_dir(&parent);
                }
            }
            self.ext_filter = None;
            self.folder_empty_message = None;
            if is_supported_raw(&path) {
                self.session_allow_raw = true;
            }
            if matches!(self.config.media_filter, MediaFilter::VideosOnly)
                && !is_supported_video(&path)
                || matches!(
                    self.config.media_filter,
                    MediaFilter::ImagesOnly | MediaFilter::RawOnly
                ) && is_supported_video(&path)
            {
                self.config.media_filter = MediaFilter::All;
            }
            self.favorites_only = false;

            // Show and decode the clicked file immediately without waiting for directory scan.
            let meta = std::fs::metadata(&path).ok();
            let item = make_entry(
                path.clone(),
                meta.as_ref().map(|m| m.len()).unwrap_or(0),
                meta.and_then(|m| m.modified().ok()),
            );
            self.all_entries = vec![item.clone()];
            self.ext_summary = summarize_extensions(&self.all_entries);
            self.refresh_fav_count();
            self.entries = vec![item];
            self.select_index(0, window, cx);

            // Scan sibling files asynchronously in the background and merge seamlessly.
            self.load_directory_async(parent, Some(path), false, window, cx);
            return;
        }

        if self.folder_tree.root.is_none() {
            self.folder_tree.set_root(parent.clone());
        } else {
            self.folder_tree.sync_to_dir(&parent);
        }
        self.folder_empty_message = None;

        // If the explicitly opened file is hidden by the active filter, relax the filter so it opens cleanly.
        if !self.entries.iter().any(|e| e.path == path) {
            self.config.media_filter = MediaFilter::All;
            if is_supported_raw(&path) {
                self.session_allow_raw = true;
            }
            self.ext_filter = None;
            self.favorites_only = false;
            self.refresh_fav_count();
            self.entries = self.compute_filtered_entries();
            if !self.gallery_selection.is_empty() {
                let visible_set: HashSet<&Path> =
                    self.entries.iter().map(|e| e.path.as_path()).collect();
                self.gallery_selection
                    .retain(|p| visible_set.contains(p.as_path()));
            }
        }

        if let Some(idx) = self.entries.iter().position(|e| e.path == path) {
            self.select_index(idx, window, cx);
        } else {
            // File might have been added externally; seed it immediately and rescan asynchronously.
            let meta = std::fs::metadata(&path).ok();
            let item = make_entry(
                path.clone(),
                meta.as_ref().map(|m| m.len()).unwrap_or(0),
                meta.and_then(|m| m.modified().ok()),
            );
            self.all_entries.insert(0, item.clone());
            attach_raw_companions(&mut self.all_entries);
            self.ext_summary = summarize_extensions(&self.all_entries);
            self.entries.insert(0, item);
            self.select_index(0, window, cx);
            self.load_directory_async(parent, Some(path), false, window, cx);
        }
    }

    pub fn open_file_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("打开图片或视频", "Open Image or Video").into()),
        });
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.open_path(path, window, cx);
                    });
                });
            }
        })
        .detach();
    }

    pub fn open_multiple_files_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(
                tr(
                    "选择多个图片或视频进行对比",
                    "Select Multiple Files to Compare",
                )
                .into(),
            ),
        });
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && !paths.is_empty()
            {
                let _ = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.open_paths(paths, window, cx);
                    });
                });
            }
        })
        .detach();
    }

    pub fn open_folder_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("打开文件夹", "Open Folder").into()),
        });
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.config.show_folder_tree = true;
                        this.config.save();
                        this.open_path(path, window, cx);
                    });
                });
            }
        })
        .detach();
    }

    /// Loads media entries from `dir` asynchronously without blocking the UI thread.
    pub(super) fn load_directory_into_view(
        &mut self,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_smart_cull();
        self.reader_aspect_cache.clear();
        let _ = self.cache.bump_folder_epoch();
        self.cache.clear_all_pending_full();
        self.cache.clear_pending_thumbs();
        self.cache.set_active_target(None);
        self.current_dir = Some(dir.clone());
        if self.config.record_recent_dir(&dir) {
            self.config.save();
            self.valid_recent_dirs.retain(|d| {
                !d.to_string_lossy()
                    .eq_ignore_ascii_case(&dir.to_string_lossy())
            });
            self.valid_recent_dirs.insert(0, dir.clone());
            self.valid_recent_dirs.truncate(4);
            self.refresh_valid_recent_dirs_async(cx);
        }
        self.ext_filter = None;
        self.load_directory_async(dir, None, true, window, cx);
    }

    pub(super) fn load_directory_async(
        &mut self,
        dir: PathBuf,
        preferred_path: Option<PathBuf>,
        clear_while_loading: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scan_seq = self.scan_seq.wrapping_add(1);
        let seq = self.scan_seq;
        self.scanning_dir = true;
        self.sync_dir_watcher(dir.clone(), window, cx);
        if clear_while_loading {
            self.folder_empty_message = None;
        }
        let sort_by = self.config.sort_by;
        let sort_desc = self.config.sort_desc;
        let weak_win = window.window_handle();
        let scan_dir = dir.clone();

        cx.spawn(async move |this, cx| {
            let scanned = cx
                .background_executor()
                .spawn(async move { scan_directory(&scan_dir, sort_by, sort_desc) })
                .await;
            let _ = weak_win.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.scan_seq != seq || this.current_dir.as_deref() != Some(dir.as_path()) {
                        return;
                    }
                    this.scanning_dir = false;
                    let keep_path =
                        preferred_path.or_else(|| this.current_entry().map(|e| e.path.clone()));
                    let already_loaded_same = keep_path.as_deref().is_some_and(|p| {
                        this.current_entry().is_some_and(|e| e.path.as_path() == p)
                            && (this.active_image.is_some()
                                || this.active_video.is_some()
                                || this.loading_active)
                    });
                    this.all_entries = scanned;
                    this.ext_summary = summarize_extensions(&this.all_entries);
                    this.refresh_fav_count();
                    if already_loaded_same && !this.compare_active {
                        this.entries = this.compute_filtered_entries();
                        if let Some(ref kp) = keep_path
                            && let Some(idx) = this.entries.iter().position(|e| &e.path == kp)
                        {
                            this.current_index = Some(idx);
                            this.request_visible_thumbs(idx);
                            this.center_gallery_on(idx);
                            if this.is_reader_multi_mode() {
                                if this.config.reading_mode.is_vertical_flow() {
                                    this.reader_scroll_to_index(idx);
                                }
                                this.reader_prefetch_active(Some(window), cx);
                            } else {
                                let gen_id = this.cache.bump_generation();
                                this.schedule_prefetch(idx, gen_id);
                                this.ensure_poll_loop(window, cx);
                            }
                            this.update_window_title(window);
                            cx.notify();
                            return;
                        }
                    }
                    this.apply_entries_filter(keep_path, window, cx);
                    if this.compare_active {
                        this.compare_sync_resources(window, cx);
                    }
                });
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn sync_dir_watcher(
        &mut self,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .dir_watcher
            .as_ref()
            .is_some_and(|w| w.dir() == dir.as_path() && w.is_alive())
        {
            return;
        }
        self.dir_watcher = crate::dir_watch::DirWatcher::start(dir.clone());
        self.dir_watch_gen = self.dir_watch_gen.wrapping_add(1);
        let watch_gen = self.dir_watch_gen;

        let Some(signal) = self.dir_watcher.as_ref().map(|w| w.signal()) else {
            return;
        };
        let weak_win = window.window_handle();
        // Event-driven watcher loop: blocks in background thread with 0 Hz UI wakeups when idle,
        // waking strictly on real media changes with 320ms quiet debounce and 1500ms max-wait cap.
        cx.spawn(async move |this, cx| {
            let mut seen_seq = 0u64;
            loop {
                let sig = signal.clone();
                let next_seq = cx
                    .background_executor()
                    .spawn(async move {
                        let first_seq = sig.wait_for_change(seen_seq)?;
                        let first_at = Instant::now();
                        let mut latest = first_seq;
                        while first_at.elapsed() < Duration::from_millis(1500) {
                            let remain = Duration::from_millis(1500)
                                .saturating_sub(first_at.elapsed())
                                .min(Duration::from_millis(320));
                            if remain.is_zero() {
                                break;
                            }
                            match sig.wait_for_change_timeout(latest, remain) {
                                Some(newer) => latest = newer,
                                None => break,
                            }
                        }
                        if sig.is_alive() { Some(latest) } else { None }
                    })
                    .await;
                let Some(latest_seq) = next_seq else {
                    break;
                };
                seen_seq = latest_seq;

                let mut still_active = false;
                let watch_dir = dir.clone();
                let res = weak_win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if this.dir_watch_gen != watch_gen
                            || this.current_dir.as_deref() != Some(watch_dir.as_path())
                        {
                            return;
                        }
                        still_active = true;
                        if this.ole_drag_in_progress || this.rename_active || this.scanning_dir {
                            return;
                        }
                        this.refresh_directory_live_async(watch_dir, window, cx);
                    });
                });
                if res.is_err() || !still_active {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn refresh_directory_live_async(
        &mut self,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.scanning_dir || self.current_dir.as_deref() != Some(dir.as_path()) {
            return;
        }
        if self.live_refresh_in_flight {
            self.live_refresh_dirty = true;
            return;
        }
        self.live_refresh_in_flight = true;
        self.live_refresh_dirty = false;
        let expected_scan_seq = self.scan_seq;
        let sort_by = self.config.sort_by;
        let sort_desc = self.config.sort_desc;
        let scan_dir = dir.clone();
        let weak_win = window.window_handle();

        cx.spawn(async move |this, cx| {
            let scanned = cx
                .background_executor()
                .spawn(async move { scan_directory(&scan_dir, sort_by, sort_desc) })
                .await;
            let _ = weak_win.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.live_refresh_in_flight = false;
                    let need_retrigger = this.live_refresh_dirty;
                    this.live_refresh_dirty = false;
                    if this.scan_seq != expected_scan_seq
                        || this.scanning_dir
                        || this.current_dir.as_deref() != Some(dir.as_path())
                    {
                        if need_retrigger && this.current_dir.as_deref() == Some(dir.as_path()) {
                            this.refresh_directory_live_async(dir, window, cx);
                        }
                        return;
                    }
                    if entries_signature_eq(&this.all_entries, &scanned) {
                        if need_retrigger {
                            this.refresh_directory_live_async(dir, window, cx);
                        }
                        return;
                    }

                    // Diff old vs new entries so externally modified or removed files are evicted
                    // from RAM/GPU caches and aspect caches (fixes Photoshop/Lightroom overwrite staleness).
                    let old_stamps: HashMap<&Path, (u64, Option<std::time::SystemTime>)> = this
                        .all_entries
                        .iter()
                        .map(|e| (e.path.as_path(), (e.size_bytes, e.modified)))
                        .collect();
                    let new_stamps: HashMap<&Path, (u64, Option<std::time::SystemTime>)> = scanned
                        .iter()
                        .map(|e| (e.path.as_path(), (e.size_bytes, e.modified)))
                        .collect();
                    let mut changed_paths: Vec<PathBuf> = Vec::new();
                    for (old_p, old_sig) in &old_stamps {
                        match new_stamps.get(old_p) {
                            None => changed_paths.push((*old_p).to_path_buf()),
                            Some(new_sig) if new_sig != old_sig => {
                                changed_paths.push((*old_p).to_path_buf());
                            }
                            _ => {}
                        }
                    }
                    let keep_path = this.current_entry().map(|e| e.path.clone());
                    let active_modified = keep_path
                        .as_ref()
                        .is_some_and(|kp| changed_paths.iter().any(|cp| cp == kp));
                    for p in &changed_paths {
                        let dropped = this.cache.remove_path(p);
                        for img in dropped {
                            cx.drop_image(img, Some(window));
                        }
                        this.reader_aspect_cache.remove(p);
                    }
                    if !changed_paths.is_empty() {
                        this.clear_smart_cull();
                    }

                    let already_loaded_same = !active_modified
                        && keep_path.as_deref().is_some_and(|p| {
                            this.current_entry().is_some_and(|e| e.path.as_path() == p)
                                && (this.active_image.is_some()
                                    || this.active_video.is_some()
                                    || this.loading_active)
                        });
                    let compare_missing = this.compare_active
                        && this
                            .compare_selection
                            .paths()
                            .iter()
                            .any(|cp| !scanned.iter().any(|e| &e.path == cp));
                    this.all_entries = scanned;
                    this.ext_summary = summarize_extensions(&this.all_entries);
                    this.refresh_fav_count();
                    if already_loaded_same && !this.compare_active {
                        this.entries = this.compute_filtered_entries();
                        this.clamp_gallery_scroll();
                        if !this.gallery_selection.is_empty() {
                            let visible_set: HashSet<&Path> =
                                this.entries.iter().map(|e| e.path.as_path()).collect();
                            this.gallery_selection
                                .retain(|p| visible_set.contains(p.as_path()));
                        }
                        if let Some(ref kp) = keep_path
                            && let Some(idx) = this.entries.iter().position(|e| &e.path == kp)
                        {
                            this.current_index = Some(idx);
                            if this.is_reader_multi_mode() {
                                this.reader_prefetch_active(Some(window), cx);
                            } else if !this.minimal_mode {
                                this.request_visible_thumbs(idx);
                                this.center_gallery_on(idx);
                                let gen_id = this.cache.bump_generation();
                                this.schedule_prefetch(idx, gen_id);
                                this.ensure_poll_loop(window, cx);
                            }
                            this.update_window_title(window);
                            cx.notify();
                            if need_retrigger {
                                this.refresh_directory_live_async(dir, window, cx);
                            }
                            return;
                        }
                    }
                    this.apply_entries_filter(keep_path.clone(), window, cx);
                    if active_modified
                        && let Some(kp) = keep_path
                        && let Some(idx) = this.entries.iter().position(|e| e.path == kp)
                    {
                        this.select_index(idx, window, cx);
                    }
                    if compare_missing {
                        this.compare_sync_resources(window, cx);
                    }
                    if need_retrigger {
                        this.refresh_directory_live_async(dir, window, cx);
                    }
                });
            });
        })
        .detach();
    }

    pub(super) fn clamp_gallery_scroll(&mut self) {
        let max_scroll = (self.entries.len() as f32 * crate::ui::GALLERY_ITEM_PITCH
            - self.last_window_width.max(320.0))
        .max(0.0);
        if self.gallery_scroll_offset > max_scroll {
            self.gallery_scroll_offset = max_scroll;
        }
    }

    pub fn effective_show_raw(&self) -> bool {
        self.config.show_raw || self.session_allow_raw
    }

    pub fn is_favorite_entry(&self, entry: &ImageEntry) -> bool {
        self.favorites.contains(&entry.fav_key)
    }

    pub fn is_favorite(&self, path: &Path) -> bool {
        self.favorites.contains(&fav_key_for_path(path))
    }

    pub(super) fn refresh_fav_count(&mut self) {
        let show_raw = self.effective_show_raw();
        let mut has_raw = false;
        let mut fav_count = 0usize;
        for e in &self.all_entries {
            let is_r = e.is_raw();
            has_raw |= is_r;
            if (show_raw || !is_r) && self.favorites.contains(&e.fav_key) {
                fav_count += 1;
            }
        }
        self.dir_has_raw = has_raw;
        self.current_dir_fav_count = fav_count;
    }

    pub fn open_context_menu(&mut self, pos: (f32, f32), cx: &mut Context<Self>) {
        self.show_toolbar_overflow = false;
        self.show_filter_overflow = false;
        self.show_sort_menu = false;
        self.show_video_enhance_menu = false;
        self.ctx_menu_expanded = false;
        self.context_menu_target = None;
        self.context_menu_pos = Some(pos);
        cx.notify();
    }

    pub fn open_context_menu_for_path(
        &mut self,
        path: PathBuf,
        pos: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        self.show_toolbar_overflow = false;
        self.show_filter_overflow = false;
        self.show_sort_menu = false;
        self.show_video_enhance_menu = false;
        self.ctx_menu_expanded = false;
        self.context_menu_target = Some(path);
        self.context_menu_pos = Some(pos);
        cx.notify();
    }

    pub fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        self.ctx_menu_expanded = false;
        self.context_menu_target = None;
        if self.context_menu_pos.take().is_some() {
            cx.notify();
        }
    }

    pub fn toggle_ctx_menu_expanded(&mut self, cx: &mut Context<Self>) {
        self.ctx_menu_expanded = !self.ctx_menu_expanded;
        cx.notify();
    }

    pub(super) fn compute_filtered_entries(&self) -> Vec<ImageEntry> {
        let mut list = filter_and_sort_entries(
            &self.all_entries,
            self.config.media_filter,
            self.effective_show_raw(),
            self.ext_filter.as_deref(),
            self.config.sort_by,
            self.config.sort_desc,
        );
        if self.favorites_only {
            list.retain(|e| self.favorites.contains(&e.fav_key));
        }
        list
    }

    pub fn toggle_favorite_path(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = fav_key_for_path(path);
        let added = if self.favorites.remove(&key) {
            false
        } else {
            self.favorites.insert(key);
            true
        };
        save_favorites(&self.favorites);
        self.refresh_fav_count();
        if self.favorites_only {
            let cur_path = self.current_entry().map(|e| e.path.clone());
            self.apply_entries_filter(cur_path, window, cx);
        } else {
            cx.notify();
        }
        self.show_toast(
            if added {
                tr("已加入收藏 ★", "Added to Favorites ★")
            } else {
                tr("已取消收藏", "Removed from Favorites")
            },
            cx,
        );
    }

    pub fn toggle_favorite_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.current_entry().map(|e| e.path.clone()) else {
            return;
        };
        self.toggle_favorite_path(&path, window, cx);
    }

    pub fn toggle_favorites_only(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        self.favorites_only = !self.favorites_only;
        self.apply_entries_filter(cur_path, window, cx);
        self.show_toast(
            if self.favorites_only {
                tr("筛选: 仅收藏 ★", "Filter: Favorites ★")
            } else {
                tr(
                    "显示全部（取消收藏筛选）",
                    "Showing all (favorites filter off)",
                )
            },
            cx,
        );
    }

    pub fn toggle_show_raw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        let next = !self.effective_show_raw();
        self.config.show_raw = next;
        self.session_allow_raw = false;
        if !next {
            if self.config.media_filter == MediaFilter::RawOnly {
                self.config.media_filter = MediaFilter::All;
            }
            if let Some(ext) = self.ext_filter.as_deref()
                && crate::folder::RAW_EXTENSIONS.contains(&ext)
            {
                self.ext_filter = None;
            }
        }
        self.config.save();
        self.refresh_fav_count();
        self.apply_entries_filter(cur_path, window, cx);
        self.show_toast(
            if next {
                tr("已显示 RAW 文件", "Showing RAW files")
            } else {
                tr("已隐藏 RAW 文件", "Hiding RAW files")
            },
            cx,
        );
    }

    pub fn reset_all_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        self.config.media_filter = MediaFilter::All;
        self.ext_filter = None;
        self.favorites_only = false;
        self.config.save();
        self.apply_entries_filter(cur_path, window, cx);
        self.show_toast(tr("已重置筛选", "Filters reset"), cx);
    }

    /// Re-filters and re-sorts `all_entries` into `entries` with zero disk I/O.
    pub(super) fn apply_entries_filter(
        &mut self,
        preserve_path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.entries = self.compute_filtered_entries();
        if !self.gallery_selection.is_empty() {
            let visible_set: HashSet<&Path> =
                self.entries.iter().map(|e| e.path.as_path()).collect();
            self.gallery_selection
                .retain(|p| visible_set.contains(p.as_path()));
        }

        if self.entries.is_empty() {
            if !self.compare_active {
                self.current_index = None;
                self.clear_active_image(window, cx);
                self.clear_active_video(window, cx);
                self.load_error = None;
            }
            let msg = if self.all_entries.is_empty() {
                let subdir_count = self
                    .current_dir
                    .as_deref()
                    .map(|d| self.folder_tree.immediate_subdir_count(d))
                    .unwrap_or(0);
                if subdir_count > 0 {
                    if is_en() {
                        format!(
                            "No images or videos directly in this folder; {subdir_count} subfolders available on the left"
                        )
                    } else {
                        format!("此文件夹暂无直接图片或视频，左侧可切换 {subdir_count} 个子文件夹")
                    }
                } else {
                    tr(
                        "此文件夹中没有找到支持的图片、RAW 或视频文件",
                        "No supported images, RAW files, or videos found in this folder",
                    )
                    .to_string()
                }
            } else {
                let raw_hidden =
                    !self.effective_show_raw() && self.all_entries.iter().any(|e| e.is_raw());
                if !self.favorites_only
                    && self.ext_filter.is_none()
                    && self.config.media_filter == MediaFilter::All
                    && raw_hidden
                {
                    if is_en() {
                        format!(
                            "This folder contains {} RAW files (RAW is hidden by default — click \"Show RAW\" or \"RAW Only\" to view)",
                            self.all_entries.len()
                        )
                    } else {
                        format!(
                            "此文件夹仅包含 {} 个 RAW 文件（已默认隐藏 RAW，可点“显示 RAW”或“仅RAW”查看）",
                            self.all_entries.len()
                        )
                    }
                } else {
                    let desc = if self.favorites_only {
                        tr("仅收藏", "Favorites").to_string()
                    } else {
                        self.ext_filter
                            .as_deref()
                            .map(|e| e.to_ascii_uppercase())
                            .unwrap_or_else(|| self.config.media_filter.label().to_string())
                    };
                    let suffix = if raw_hidden {
                        tr("，已默认隐藏 RAW", ", RAW hidden")
                    } else {
                        ""
                    };
                    if is_en() {
                        format!(
                            "No files match current filter ({desc}{suffix}); {} total items",
                            self.all_entries.len()
                        )
                    } else {
                        format!(
                            "当前筛选（{desc}{suffix}）下没有匹配文件，共 {} 项",
                            self.all_entries.len()
                        )
                    }
                }
            };
            self.folder_empty_message = Some(msg);
            self.update_window_title(window);
            cx.notify();
            return;
        }

        self.folder_empty_message = None;
        self.clamp_gallery_scroll();
        if self.compare_active {
            self.current_index = preserve_path
                .and_then(|p| self.entries.iter().position(|e| e.path == p))
                .or(Some(0));
            cx.notify();
            return;
        }
        if let Some(p) = preserve_path
            && let Some(idx) = self.entries.iter().position(|e| e.path == p)
        {
            self.current_index = Some(idx);
            self.request_visible_thumbs(idx);
            self.center_gallery_on(idx);
            if self.is_reader_multi_mode() {
                if self.config.reading_mode.is_vertical_flow() {
                    self.reader_scroll_to_index(idx);
                }
                self.reader_prefetch_active(Some(window), cx);
            } else {
                self.ensure_poll_loop(window, cx);
            }
            self.update_window_title(window);
            cx.notify();
            return;
        }
        self.select_index(0, window, cx);
        if self.is_reader_multi_mode() {
            if self.config.reading_mode.is_vertical_flow() {
                self.reader_scroll_to_index(0);
            }
            self.reader_prefetch_active(Some(window), cx);
        }
    }

    pub fn set_media_filter(
        &mut self,
        filter: MediaFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        self.config.media_filter = filter;
        self.ext_filter = None;
        self.config.save();
        self.apply_entries_filter(cur_path, window, cx);
        self.show_toast(
            if is_en() {
                format!("Filter: {}", filter.label())
            } else {
                format!("筛选: {}", filter.label())
            },
            cx,
        );
    }

    pub fn set_ext_filter(
        &mut self,
        ext: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        self.ext_filter = ext.map(|s| s.to_ascii_lowercase());
        if self.ext_filter.is_some() {
            // Selecting a specific extension overrides category filter so results are intuitive.
            self.config.media_filter = MediaFilter::All;
        }
        self.apply_entries_filter(cur_path, window, cx);
    }

    pub fn set_sort(&mut self, sort_by: SortBy, window: &mut Window, cx: &mut Context<Self>) {
        let cur_path = self.current_entry().map(|e| e.path.clone());
        if self.config.sort_by == sort_by {
            self.config.sort_desc = !self.config.sort_desc;
        } else {
            self.config.sort_by = sort_by;
            self.config.sort_desc = matches!(sort_by, SortBy::Modified | SortBy::Size);
        }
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
            if self.is_reader_multi_mode() {
                if self.config.reading_mode.is_vertical_flow() {
                    self.reader_scroll_to_index(idx);
                }
                self.reader_prefetch_active(Some(window), cx);
            }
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
                        "倒序"
                    } else {
                        "正序"
                    }
                )
            },
            cx,
        );
        cx.notify();
    }
}
