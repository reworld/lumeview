use super::*;

impl LumeView {
    pub fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        self.show_settings = !self.show_settings;
        if self.show_settings {
            self.show_help = false;
            self.show_toolbar_overflow = false;
            self.show_filter_overflow = false;
            self.show_sort_menu = false;
            self.show_video_enhance_menu = false;
            // Zero synchronous Win32 registry/DLL work on UI thread — probe lazily per active tab.
            match self.settings_tab {
                SettingsTab::FileAssoc => self.refresh_file_assoc_status(cx),
                SettingsTab::VideoComponents if !self.component_probed_once => {
                    self.refresh_local_component_status(cx);
                }
                _ => {}
            }
            self.trigger_silent_settings_update_check(cx);
        }
        cx.notify();
    }

    pub fn open_settings_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.settings_tab = tab;
        self.show_settings = true;
        self.show_help = false;
        self.show_toolbar_overflow = false;
        self.show_filter_overflow = false;
        self.show_sort_menu = false;
        self.show_video_enhance_menu = false;
        match tab {
            SettingsTab::FileAssoc => self.refresh_file_assoc_status(cx),
            SettingsTab::VideoComponents if !self.component_probed_once => {
                self.refresh_local_component_status(cx);
            }
            _ => {}
        }
        self.trigger_silent_settings_update_check(cx);
        cx.notify();
    }

    /// Runs a one-shot silent background update check the first time Settings is opened in this
    /// session (never on app startup, never shows error toasts when offline) so nav badges only
    /// light up when an update is actually available.
    pub(super) fn trigger_silent_settings_update_check(&mut self, cx: &mut Context<Self>) {
        if self.settings_auto_checked_updates {
            return;
        }
        self.settings_auto_checked_updates = true;
        let check_app = self.app_release.is_none() && !self.app_update_checking;
        let check_mpv = self.mpv_release.is_none() && !self.mpv_checking;
        let check_ff = self.ffmpeg_release.is_none() && !self.ffmpeg_checking;
        let check_yt = self.ytdlp_release.is_none() && !self.ytdlp_checking;
        cx.spawn(async move |this, cx| {
            let (app_res, mpv_m, mpv_r, ff_m, ff_r, yt_m, yt_r) = cx
                .background_executor()
                .spawn(async move {
                    let app_res = if check_app {
                        check_app_release().ok()
                    } else {
                        None
                    };
                    let mpv_m = read_component_manifest(ComponentKind::Mpv);
                    let mpv_r = if check_mpv && mpv_m.is_some() {
                        check_mpv_release().ok()
                    } else {
                        None
                    };
                    let ff_m = read_component_manifest(ComponentKind::Ffmpeg);
                    let ff_r = if check_ff && ff_m.is_some() {
                        check_ffmpeg_release().ok()
                    } else {
                        None
                    };
                    let yt_m = read_component_manifest(ComponentKind::YtDlp);
                    let yt_r = if check_yt && yt_m.is_some() {
                        check_ytdlp_release().ok()
                    } else {
                        None
                    };
                    (app_res, mpv_m, mpv_r, ff_m, ff_r, yt_m, yt_r)
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                let mut changed = false;
                if let Some(rel) = app_res
                    && t.app_release.is_none()
                {
                    t.app_release = Some(rel);
                    changed = true;
                }
                if t.component_status.mpv_managed.is_none() && mpv_m.is_some() {
                    t.component_status.mpv_managed = mpv_m;
                    changed = true;
                }
                if let Some(rel) = mpv_r
                    && t.mpv_release.is_none()
                {
                    t.mpv_release = Some(rel);
                    changed = true;
                }
                if t.component_status.ffmpeg_managed.is_none() && ff_m.is_some() {
                    t.component_status.ffmpeg_managed = ff_m;
                    changed = true;
                }
                if let Some(rel) = ff_r
                    && t.ffmpeg_release.is_none()
                {
                    t.ffmpeg_release = Some(rel);
                    changed = true;
                }
                if t.component_status.ytdlp_managed.is_none() && yt_m.is_some() {
                    t.component_status.ytdlp_managed = yt_m;
                    changed = true;
                }
                if let Some(rel) = yt_r
                    && t.ytdlp_release.is_none()
                {
                    t.ytdlp_release = Some(rel);
                    changed = true;
                }
                if changed {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn set_settings_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.settings_tab = tab;
        if tab == SettingsTab::VideoComponents
            && !self.component_probing
            && !self.component_probed_once
        {
            self.refresh_local_component_status(cx);
        } else if tab == SettingsTab::FileAssoc {
            self.refresh_file_assoc_status(cx);
        }
        cx.notify();
    }

    pub fn refresh_local_component_status(&mut self, cx: &mut Context<Self>) {
        self.component_probe_seq = self.component_probe_seq.wrapping_add(1);
        let seq = self.component_probe_seq;
        self.component_probing = true;
        let ff_ov = self.config.ffmpeg_path.clone();
        let mpv_ov = self.config.mpv_path.clone();
        let ytdlp_ov = self.config.ytdlp_path.clone();
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move {
                    probe_local_components(ff_ov.as_deref(), mpv_ov.as_deref(), ytdlp_ov.as_deref())
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                if t.component_probe_seq != seq {
                    return;
                }
                t.component_probing = false;
                t.component_probed_once = true;
                t.startup_tools_probed = true;
                t.mpv_dll_path = status.mpv_path.clone();
                t.ytdlp_path = status.ytdlp_path.clone();
                t.video_tools = status.ffmpeg_tools.clone();
                t.cache.set_video_tools(status.ffmpeg_tools.clone());
                t.component_status = status;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_video_engine(
        &mut self,
        engine: VideoEnginePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.config.video_engine == engine {
            return;
        }
        self.config.video_engine = engine;
        if engine == VideoEnginePreference::FfmpegOnly {
            self.show_video_enhance_menu = false;
        }
        self.config.save();
        self.show_toast(
            if is_en() {
                format!("Video engine: {}", engine.label())
            } else {
                format!("视频引擎: {}", engine.label())
            },
            cx,
        );
        self.reload_active_video_if_any(window, cx);
        cx.notify();
    }

    pub fn toggle_video_hwdec(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.video_hwdec = !self.config.video_hwdec;
        self.config.save();
        self.show_toast(
            if self.config.video_hwdec {
                tr("硬件解码 (D3D11VA): 开", "Hardware decode (D3D11VA): On")
            } else {
                tr("硬件解码 (D3D11VA): 关", "Hardware decode (D3D11VA): Off")
            },
            cx,
        );
        self.reload_active_video_if_any(window, cx);
        cx.notify();
    }

    pub fn toggle_video_hdr_passthrough(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.video_hdr_passthrough = !self.config.video_hdr_passthrough;
        self.config.save();
        self.show_toast(
            if self.config.video_hdr_passthrough {
                tr("libmpv HDR 原生直通: 开", "libmpv HDR passthrough: On")
            } else {
                tr(
                    "libmpv HDR 原生直通: 关（统一映射 SDR）",
                    "libmpv HDR passthrough: Off (SDR tone-mapping)",
                )
            },
            cx,
        );
        self.reload_active_video_if_any(window, cx);
        cx.notify();
    }

    pub fn set_video_hdr_hint_mode(
        &mut self,
        mode: VideoHdrHintMode,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.config.video_hdr_hint_mode == mode {
            return;
        }
        self.config.video_hdr_hint_mode = mode;
        self.config.save();
        let mut applied_ok = true;
        if let Some(ActiveVideoPlayer::Mpv(mpv)) = self.active_video.as_mut() {
            applied_ok = mpv.set_hdr_hint_mode(mode);
        }
        if applied_ok {
            self.show_toast(
                if is_en() {
                    format!("HDR output mode: {}", mode.label())
                } else {
                    format!("HDR 输出模式: {}", mode.label())
                },
                cx,
            );
        } else {
            self.show_toast(
                tr(
                    "当前 libmpv 不支持 target-colorspace-hint-mode 选项",
                    "Current libmpv does not support target-colorspace-hint-mode",
                ),
                cx,
            );
        }
        cx.notify();
    }

    pub(super) fn reload_active_video_if_any(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(idx) = self.current_index
            && self.entries.get(idx).is_some_and(ImageEntry::is_video)
            && !self.compare_active
        {
            let resume = self
                .active_video
                .as_ref()
                .map(|p| (p.position(), !p.is_playing() || p.is_ended()));
            self.select_index_with_resume(idx, resume, true, window, cx);
        }
    }

    pub fn toggle_video_enhance_menu(&mut self, cx: &mut Context<Self>) {
        if !self
            .active_video
            .as_ref()
            .is_some_and(ActiveVideoPlayer::is_mpv)
        {
            self.show_video_enhance_menu = false;
            return;
        }
        self.show_video_enhance_menu = !self.show_video_enhance_menu;
        if self.show_video_enhance_menu {
            self.show_help = false;
            self.show_settings = false;
            self.show_toolbar_overflow = false;
            self.show_filter_overflow = false;
            self.show_sort_menu = false;
            self.context_menu_pos = None;
        }
        cx.notify();
    }

    pub(super) fn apply_video_enhance_change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sr = self.config.video_sr_mode;
        let hdr = self.config.video_rtx_hdr;
        let interp = self.config.video_interp_mode;

        if let Some(ActiveVideoPlayer::Mpv(mpv)) = self.active_video.as_mut() {
            if mpv.set_d3d11_enhance(sr, hdr, interp) {
                if let Some(note) = mpv.take_pending_notice() {
                    self.show_toast(note, cx);
                }
            } else {
                self.reload_active_video_if_any(window, cx);
            }
        }
        cx.notify();
    }

    pub fn toggle_video_vsr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let turning_on = self.config.video_sr_mode == VideoSuperResMode::Off;
        self.config.video_sr_mode = if turning_on {
            VideoSuperResMode::RtxVsr2x
        } else {
            VideoSuperResMode::Off
        };
        self.config.save();

        let msg = if turning_on && !self.config.video_hwdec {
            tr(
                "已开启 RTX VSR 2× 超分（建议开启 D3D11VA 硬解以获零拷贝性能）",
                "RTX VSR 2× enabled (enable D3D11VA hwdec for zero-copy performance)",
            )
        } else if turning_on {
            tr(
                "已开启 RTX VSR 2× 超分（后续播放默认开启）",
                "RTX VSR 2× enabled (saved as default)",
            )
        } else {
            tr("已关闭 RTX VSR 2× 超分", "RTX VSR 2× disabled")
        };
        self.show_toast(msg, cx);
        self.apply_video_enhance_change(window, cx);
    }

    pub fn toggle_video_rtx_hdr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let turning_on = !self.config.video_rtx_hdr;
        self.config.video_rtx_hdr = turning_on;
        self.config.save();

        let msg = if turning_on && !self.config.video_hwdec {
            tr(
                "已开启 RTX Video HDR（建议开启 D3D11VA 硬解，且需 Windows HDR 开启）",
                "RTX Video HDR enabled (requires Windows HDR; D3D11VA recommended)",
            )
        } else if turning_on {
            tr(
                "已开启 RTX Video HDR（需 Windows HDR 开启，后续默认开启）",
                "RTX Video HDR enabled (requires Windows HDR; saved as default)",
            )
        } else {
            tr("已关闭 RTX Video HDR", "RTX Video HDR disabled")
        };
        self.show_toast(msg, cx);
        self.apply_video_enhance_change(window, cx);
    }

    pub fn set_video_interp_mode(
        &mut self,
        mode: VideoInterpMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.config.video_interp_mode == mode {
            return;
        }
        self.config.video_interp_mode = mode;
        self.config.save();

        let msg = match mode {
            VideoInterpMode::Off => tr("已关闭视频补帧/平滑", "Frame interpolation disabled"),
            VideoInterpMode::DisplayResample => tr(
                "已开启平滑混合（消除顿挫，后续默认开启）",
                "Smooth Blend enabled (eliminates judder; saved as default)",
            ),
            VideoInterpMode::PlaceboMotion => tr(
                "已开启运动插值（libplacebo，后续默认开启）",
                "Motion Interpolation enabled (libplacebo; saved as default)",
            ),
        };
        self.show_toast(msg, cx);
        self.apply_video_enhance_change(window, cx);
    }

    pub fn pick_mpv_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: false,
            prompt: Some(
                tr(
                    "选择 libmpv-2.dll 或所在目录",
                    "Select libmpv-2.dll or its folder",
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
                        this.config.mpv_path = Some(chosen_str);
                        this.config.save();
                        this.reload_mpv_tool(window, cx);
                    });
                });
            }
        })
        .detach();
    }

    pub fn clear_mpv_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.mpv_path = None;
        self.config.save();
        self.reload_mpv_tool(window, cx);
    }

    pub(super) fn reload_mpv_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let found = find_libmpv(self.config.mpv_path.as_deref());
        self.mpv_dll_path = found.clone();
        self.refresh_local_component_status(cx);
        if let Some(p) = found {
            self.show_toast(
                if is_en() {
                    format!("Detected libmpv: {}", p.display())
                } else {
                    format!("已检测到 libmpv: {}", p.display())
                },
                cx,
            );
            self.reload_active_video_if_any(window, cx);
        } else {
            self.show_toast(
                tr(
                    "未在指定路径或托管目录中找到 libmpv-2.dll",
                    "libmpv-2.dll not found at the specified path or managed directory",
                ),
                cx,
            );
        }
        cx.notify();
    }

    pub fn pick_ytdlp_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: false,
            prompt: Some(
                tr(
                    "选择 yt-dlp.exe 或所在目录",
                    "Select yt-dlp.exe or its folder",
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
                        this.config.ytdlp_path = Some(chosen_str);
                        this.config.save();
                        this.reload_ytdlp_tool(window, cx);
                    });
                });
            }
        })
        .detach();
    }

    pub fn clear_ytdlp_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.ytdlp_path = None;
        self.config.save();
        self.reload_ytdlp_tool(window, cx);
    }

    pub(super) fn reload_ytdlp_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let found = find_ytdlp(self.config.ytdlp_path.as_deref());
        self.ytdlp_path = found.clone();
        self.refresh_local_component_status(cx);
        if let Some(p) = found {
            self.show_toast(
                if is_en() {
                    format!("Detected yt-dlp: {}", p.display())
                } else {
                    format!("已检测到 yt-dlp: {}", p.display())
                },
                cx,
            );
            if self.current_entry().is_some_and(ImageEntry::is_stream) {
                self.reload_active_video_if_any(window, cx);
            }
        } else {
            self.show_toast(
                tr(
                    "未在指定路径或托管目录中找到 yt-dlp.exe",
                    "yt-dlp.exe not found at the specified path or managed directory",
                ),
                cx,
            );
        }
        cx.notify();
    }

    pub fn check_app_update(&mut self, cx: &mut Context<Self>) {
        if self.app_update_checking {
            return;
        }
        self.app_update_checking = true;
        self.app_update_error = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { check_app_release().map_err(|e| format!("{e:#}")) })
                .await;
            let _ = this.update(cx, |t, cx| {
                t.app_update_checking = false;
                match res {
                    Ok(info) => {
                        let msg = if info.is_newer {
                            if is_en() {
                                format!("New version {} available!", info.tag_name)
                            } else {
                                format!("发现新版本 {}！", info.tag_name)
                            }
                        } else if is_en() {
                            format!("Up to date ({})", info.tag_name)
                        } else {
                            format!("当前已是最新版本 ({})", info.tag_name)
                        };
                        t.app_release = Some(info);
                        t.app_update_error = None;
                        t.show_toast(msg, cx);
                    }
                    Err(e) => {
                        t.app_update_error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn check_component_update(&mut self, kind: ComponentKind, cx: &mut Context<Self>) {
        match kind {
            ComponentKind::Mpv => {
                if self.mpv_checking {
                    return;
                }
                self.mpv_checking = true;
                self.mpv_check_error = None;
            }
            ComponentKind::Ffmpeg => {
                if self.ffmpeg_checking {
                    return;
                }
                self.ffmpeg_checking = true;
                self.ffmpeg_check_error = None;
            }
            ComponentKind::YtDlp => {
                if self.ytdlp_checking {
                    return;
                }
                self.ytdlp_checking = true;
                self.ytdlp_check_error = None;
            }
        }
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    match kind {
                        ComponentKind::Mpv => check_mpv_release().map_err(|e| format!("{e:#}")),
                        ComponentKind::Ffmpeg => {
                            check_ffmpeg_release().map_err(|e| format!("{e:#}"))
                        }
                        ComponentKind::YtDlp => check_ytdlp_release().map_err(|e| format!("{e:#}")),
                    }
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                match kind {
                    ComponentKind::Mpv => {
                        t.mpv_checking = false;
                        match res {
                            Ok(info) => {
                                let up_to_date =
                                    t.component_status.mpv_managed.as_ref().is_some_and(|m| {
                                        m.tag == info.tag_name && m.asset_name == info.asset_name
                                    });
                                let msg = if up_to_date {
                                    if is_en() {
                                        format!("libmpv is up to date ({})", info.tag_name)
                                    } else {
                                        format!("libmpv 已是最新版本 ({})", info.tag_name)
                                    }
                                } else if is_en() {
                                    format!("Found libmpv build {}", info.tag_name)
                                } else {
                                    format!("检测到 libmpv 构建版本 {}", info.tag_name)
                                };
                                t.mpv_release = Some(info);
                                t.mpv_check_error = None;
                                t.show_toast(msg, cx);
                            }
                            Err(e) => t.mpv_check_error = Some(e),
                        }
                    }
                    ComponentKind::Ffmpeg => {
                        t.ffmpeg_checking = false;
                        match res {
                            Ok(info) => {
                                let up_to_date =
                                    t.component_status.ffmpeg_managed.as_ref().is_some_and(|m| {
                                        m.tag == info.tag_name && m.asset_name == info.asset_name
                                    });
                                let msg = if up_to_date {
                                    if is_en() {
                                        format!("FFmpeg is up to date ({})", info.tag_name)
                                    } else {
                                        format!("FFmpeg 已是最新版本 ({})", info.tag_name)
                                    }
                                } else if is_en() {
                                    format!("Found FFmpeg build {}", info.tag_name)
                                } else {
                                    format!("检测到 FFmpeg 构建版本 {}", info.tag_name)
                                };
                                t.ffmpeg_release = Some(info);
                                t.ffmpeg_check_error = None;
                                t.show_toast(msg, cx);
                            }
                            Err(e) => t.ffmpeg_check_error = Some(e),
                        }
                    }
                    ComponentKind::YtDlp => {
                        t.ytdlp_checking = false;
                        match res {
                            Ok(info) => {
                                let up_to_date =
                                    t.component_status.ytdlp_managed.as_ref().is_some_and(|m| {
                                        m.tag == info.tag_name && m.asset_name == info.asset_name
                                    });
                                let msg = if up_to_date {
                                    if is_en() {
                                        format!("yt-dlp is up to date ({})", info.tag_name)
                                    } else {
                                        format!("yt-dlp 已是最新版本 ({})", info.tag_name)
                                    }
                                } else if is_en() {
                                    format!("Found yt-dlp build {}", info.tag_name)
                                } else {
                                    format!("检测到 yt-dlp 构建版本 {}", info.tag_name)
                                };
                                t.ytdlp_release = Some(info);
                                t.ytdlp_check_error = None;
                                t.show_toast(msg, cx);
                            }
                            Err(e) => t.ytdlp_check_error = Some(e),
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn start_component_install(
        &mut self,
        kind: ComponentKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_transfer_label.is_some() {
            self.show_toast(
                tr(
                    "已有下载任务进行中，请稍候或先取消",
                    "A download is already in progress; wait or cancel it first",
                ),
                cx,
            );
            return;
        }
        let prev_video_error = self.video_error.clone();
        let prev_compare_errors = self.compare_video_errors.clone();
        // Release active video handles first so Windows never locks libmpv-2.dll / ffmpeg.exe.
        // Keep existing error cards visible while downloading so inline progress stays on screen.
        self.clear_active_video(window, cx);
        self.release_all_compare_resources(window, cx);
        self.video_error = prev_video_error;
        self.compare_video_errors = prev_compare_errors;

        let cached_rel = match kind {
            ComponentKind::Mpv => self.mpv_release.clone(),
            ComponentKind::Ffmpeg => self.ffmpeg_release.clone(),
            ComponentKind::YtDlp => self.ytdlp_release.clone(),
        };
        self.active_transfer_label = Some(if is_en() {
            format!("Installing {}", kind.display_name())
        } else {
            format!("正在安装 {}", kind.display_name())
        });
        self.active_transfer_component = Some(kind);
        {
            let mut g = self.transfer_progress.lock();
            g.phase = TransferPhase::Preparing;
            g.stage = if is_en() {
                format!("Fetching latest {} release info…", kind.display_name())
            } else {
                format!("正在获取 {} 最新版本信息…", kind.display_name())
            };
            g.downloaded = 0;
            g.total = 0;
        }
        self.transfer_cancel.store(false, AtomicOrdering::Relaxed);
        self.ensure_transfer_poll_loop(window, cx);

        let progress = Arc::clone(&self.transfer_progress);
        let cancel = Arc::clone(&self.transfer_cancel);
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let release = match cached_rel {
                        Some(r) => r,
                        None => match kind {
                            ComponentKind::Mpv => check_mpv_release()?,
                            ComponentKind::Ffmpeg => check_ffmpeg_release()?,
                            ComponentKind::YtDlp => check_ytdlp_release()?,
                        },
                    };
                    let installed = install_component(&release, &progress, &cancel)?;
                    Ok::<(ComponentReleaseInfo, PathBuf), anyhow::Error>((release, installed))
                })
                .await
                .map_err(|e| format!("{e:#}"));

            let _ = weak_win.update(cx, |_, window, cx| {
                let _ = this.update(cx, |t, cx| {
                    t.active_transfer_label = None;
                    t.active_transfer_component = None;
                    match res {
                        Ok((rel, _path)) => {
                            match kind {
                                ComponentKind::Mpv => {
                                    t.mpv_release = Some(rel);
                                    t.mpv_check_error = None;
                                    t.mpv_dll_path = find_libmpv(t.config.mpv_path.as_deref());
                                }
                                ComponentKind::Ffmpeg => {
                                    t.ffmpeg_release = Some(rel);
                                    t.ffmpeg_check_error = None;
                                    let tools = find_video_tools(t.config.ffmpeg_path.as_deref());
                                    t.video_tools = tools.clone();
                                    t.cache.set_video_tools(tools);
                                }
                                ComponentKind::YtDlp => {
                                    t.ytdlp_release = Some(rel);
                                    t.ytdlp_check_error = None;
                                    t.ytdlp_path = find_ytdlp(t.config.ytdlp_path.as_deref());
                                }
                            }
                            t.refresh_local_component_status(cx);
                            t.show_toast(
                                if is_en() {
                                    format!("{} installed and active!", kind.display_name())
                                } else {
                                    format!("{} 安装完成，已生效！", kind.display_name())
                                },
                                cx,
                            );
                            if t.compare_active {
                                if kind == ComponentKind::Ffmpeg {
                                    t.compare_video_errors.clear();
                                }
                                t.compare_sync_resources(window, cx);
                            } else {
                                t.reload_active_video_if_any(window, cx);
                            }
                        }
                        Err(e) => {
                            match kind {
                                ComponentKind::Mpv => t.mpv_check_error = Some(e.clone()),
                                ComponentKind::Ffmpeg => t.ffmpeg_check_error = Some(e.clone()),
                                ComponentKind::YtDlp => t.ytdlp_check_error = Some(e.clone()),
                            }
                            t.show_toast(
                                if is_en() {
                                    format!("{} installation incomplete: {e}", kind.display_name())
                                } else {
                                    format!("{} 安装未完成: {e}", kind.display_name())
                                },
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        cx.notify();
    }

    pub fn remove_managed_component_ui(
        &mut self,
        kind: ComponentKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_active_video(window, cx);
        self.release_all_compare_resources(window, cx);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { remove_managed_component(kind).map_err(|e| format!("{e:#}")) })
                .await;
            let _ = this.update(cx, |t, cx| {
                match res {
                    Ok(()) => {
                        t.refresh_local_component_status(cx);
                        t.show_toast(
                            if is_en() {
                                format!("Removed managed {}", kind.display_name())
                            } else {
                                format!("已清理托管的 {}", kind.display_name())
                            },
                            cx,
                        );
                    }
                    Err(e) => {
                        t.show_toast(e, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn start_app_update_download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_transfer_label.is_some() {
            self.show_toast(
                tr(
                    "已有下载任务进行中，请稍候或先取消",
                    "A download is already in progress; wait or cancel it first",
                ),
                cx,
            );
            return;
        }
        let Some(rel) = self.app_release.clone() else {
            self.check_app_update(cx);
            return;
        };
        self.active_transfer_label = Some(if is_en() {
            format!("Downloading LumeView {}", rel.tag_name)
        } else {
            format!("正在下载 LumeView {}", rel.tag_name)
        });
        self.active_transfer_component = None;
        self.staged_app_update = None;
        self.app_update_error = None;
        {
            let mut g = self.transfer_progress.lock();
            g.phase = TransferPhase::Preparing;
            g.stage = if is_en() {
                format!("Preparing download {}…", rel.tag_name)
            } else {
                format!("准备下载 {}…", rel.tag_name)
            };
            g.downloaded = 0;
            g.total = rel.asset_size;
        }
        self.transfer_cancel.store(false, AtomicOrdering::Relaxed);
        self.ensure_transfer_poll_loop(window, cx);

        let progress = Arc::clone(&self.transfer_progress);
        let cancel = Arc::clone(&self.transfer_cancel);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    download_and_stage_app_update(&rel, &progress, &cancel)
                        .map_err(|e| format!("{e:#}"))
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                t.active_transfer_label = None;
                t.active_transfer_component = None;
                match res {
                    Ok(staged) => {
                        let msg = match &staged {
                            StagedAppUpdate::ReadyToRestart { .. } => tr(
                                "新版本已校验就绪，点击「立即替换并重启」生效",
                                "Update verified and ready — click \"Replace & Restart\" to apply",
                            ),
                            StagedAppUpdate::ManualFolder { .. } => tr(
                                "当前程序目录只读，新版本已解压至临时目录",
                                "App folder is read-only; update extracted to temp folder",
                            ),
                        };
                        t.staged_app_update = Some(staged);
                        t.show_toast(msg, cx);
                    }
                    Err(e) => {
                        t.app_update_error = Some(e.clone());
                        t.show_toast(
                            if is_en() {
                                format!("Update download failed: {e}")
                            } else {
                                format!("更新下载失败: {e}")
                            },
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn apply_staged_app_update(&mut self, cx: &mut Context<Self>) {
        let Some(staged) = self.staged_app_update.clone() else {
            return;
        };
        match staged {
            StagedAppUpdate::ReadyToRestart {
                staged_exe,
                target_exe,
            } => match launch_staged_update(&staged_exe, &target_exe) {
                Ok(()) => {
                    cx.quit();
                }
                Err(e) => {
                    self.show_toast(
                        if is_en() {
                            format!("Failed to launch updater: {e:#}")
                        } else {
                            format!("启动更新替换程序失败: {e:#}")
                        },
                        cx,
                    );
                }
            },
            StagedAppUpdate::ManualFolder { folder_path } => {
                let target = folder_path.to_string_lossy().into_owned();
                let task = cx
                    .background_executor()
                    .spawn(async move { open_external_target(&target) });
                cx.spawn(async move |this, cx| {
                    if let Err(e) = task.await {
                        let _ = this.update(cx, |t, cx| {
                            t.show_toast(format!("{e:#}"), cx);
                        });
                    }
                })
                .detach();
            }
        }
    }

    pub fn cancel_active_transfer(&mut self, cx: &mut Context<Self>) {
        self.transfer_cancel.store(true, AtomicOrdering::Relaxed);
        self.show_toast(tr("正在取消下载…", "Cancelling download…"), cx);
        cx.notify();
    }

    pub fn open_external_url(&mut self, url: &str, cx: &mut Context<Self>) {
        let target = url.to_string();
        let task = cx
            .background_executor()
            .spawn(async move { open_external_target(&target) });
        cx.spawn(async move |this, cx| {
            if let Err(e) = task.await {
                let _ = this.update(cx, |t, cx| {
                    t.show_toast(format!("{e:#}"), cx);
                });
            }
        })
        .detach();
    }

    pub(super) fn ensure_transfer_poll_loop(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.transfer_poll_running {
            return;
        }
        self.transfer_poll_running = true;
        let weak_win = window.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                let mut keep = false;
                let res = weak_win.update(cx, |_, _, cx| {
                    let _ = this.update(cx, |t, cx| {
                        keep = t.active_transfer_label.is_some();
                        if !keep {
                            t.transfer_poll_running = false;
                        }
                        cx.notify();
                    });
                });
                if res.is_err() || !keep {
                    let _ = this.update(cx, |t, _| {
                        t.transfer_poll_running = false;
                    });
                    break;
                }
            }
        })
        .detach();
    }

    pub fn toggle_toolbar_overflow(&mut self, cx: &mut Context<Self>) {
        self.show_toolbar_overflow = !self.show_toolbar_overflow;
        if self.show_toolbar_overflow {
            self.show_help = false;
            self.show_settings = false;
            self.show_filter_overflow = false;
            self.show_sort_menu = false;
            self.show_video_enhance_menu = false;
        }
        cx.notify();
    }

    pub fn toggle_filter_overflow(&mut self, cx: &mut Context<Self>) {
        self.show_filter_overflow = !self.show_filter_overflow;
        if self.show_filter_overflow {
            self.show_help = false;
            self.show_settings = false;
            self.show_toolbar_overflow = false;
            self.show_sort_menu = false;
            self.show_video_enhance_menu = false;
            self.context_menu_pos = None;
        }
        cx.notify();
    }

    pub fn toggle_sort_menu(&mut self, cx: &mut Context<Self>) {
        self.show_sort_menu = !self.show_sort_menu;
        if self.show_sort_menu {
            self.show_help = false;
            self.show_settings = false;
            self.show_toolbar_overflow = false;
            self.show_filter_overflow = false;
            self.show_video_enhance_menu = false;
            self.context_menu_pos = None;
        }
        cx.notify();
    }

    pub fn refresh_file_assoc_status(&mut self, cx: &mut Context<Self>) {
        self.file_assoc_probe_seq = self.file_assoc_probe_seq.wrapping_add(1);
        let seq = self.file_assoc_probe_seq;
        self.file_assoc_probing = true;
        let inc_raw = self.config.file_assoc_include_raw;
        let inc_vid = self.config.file_assoc_include_video;
        let scope = self.config.file_assoc_scope;
        cx.spawn(async move |this, cx| {
            let (registered, ctx_menu, statuses) = cx
                .background_executor()
                .spawn(async move {
                    let registered = file_assoc::is_registered();
                    let ctx_menu = file_assoc::is_context_menu_registered();
                    let statuses = file_assoc::query_format_statuses(inc_raw, inc_vid, scope);
                    (registered, ctx_menu, statuses)
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                if t.file_assoc_probe_seq != seq {
                    return;
                }
                t.file_assoc_probing = false;
                t.file_assoc_registered = registered;
                t.context_menu_registered = ctx_menu;
                t.startup_assoc_probed = true;
                t.format_assoc_statuses = statuses;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn schedule_file_assoc_recheck(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            for wait_ms in [2500u64, 4000u64, 5000u64] {
                cx.background_executor()
                    .timer(Duration::from_millis(wait_ms))
                    .await;
                let keep = this
                    .update(cx, |t, cx| {
                        if t.show_settings && t.settings_tab == SettingsTab::FileAssoc {
                            t.refresh_file_assoc_status(cx);
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn toggle_file_assoc_raw(&mut self, cx: &mut Context<Self>) {
        self.config.file_assoc_include_raw = !self.config.file_assoc_include_raw;
        self.config.save();
        self.refresh_file_assoc_status(cx);
    }

    pub fn toggle_file_assoc_video(&mut self, cx: &mut Context<Self>) {
        self.config.file_assoc_include_video = !self.config.file_assoc_include_video;
        self.config.save();
        self.refresh_file_assoc_status(cx);
    }

    pub fn set_file_assoc_scope(
        &mut self,
        scope: file_assoc::FileAssocScope,
        cx: &mut Context<Self>,
    ) {
        if self.config.file_assoc_scope == scope {
            return;
        }
        self.config.file_assoc_scope = scope;
        self.config.save();
        self.refresh_file_assoc_status(cx);
    }

    pub fn toggle_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.file_assoc_busy {
            return;
        }
        let removing = self.context_menu_registered;
        self.file_assoc_busy = true;
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            if removing {
                file_assoc::unregister_context_menu()
            } else {
                file_assoc::register_context_menu()
            }
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |t, cx| {
                t.file_assoc_busy = false;
                match (removing, res) {
                    (true, Ok(())) => {
                        t.context_menu_registered = false;
                        t.show_toast(
                            tr("已移除资源管理器右键菜单", "Removed Explorer context menu"),
                            cx,
                        );
                    }
                    (true, Err(e)) => t.show_toast(
                        if is_en() {
                            format!("Failed to remove context menu: {e}")
                        } else {
                            format!("移除右键菜单失败: {e}")
                        },
                        cx,
                    ),
                    (false, Ok(())) => {
                        t.context_menu_registered = true;
                        t.show_toast(
                            tr("已开启资源管理器右键菜单", "Added Explorer context menu"),
                            cx,
                        );
                    }
                    (false, Err(e)) => t.show_toast(
                        if is_en() {
                            format!("Failed to add context menu: {e}")
                        } else {
                            format!("开启右键菜单失败: {e}")
                        },
                        cx,
                    ),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn register_default_app(&mut self, open_settings: bool, cx: &mut Context<Self>) {
        if self.file_assoc_busy {
            return;
        }
        self.file_assoc_busy = true;
        let include_raw = self.config.file_assoc_include_raw;
        let include_video = self.config.file_assoc_include_video;
        let scope = self.config.file_assoc_scope;
        cx.notify();

        // Run all COM (IShellLinkW), SHChangeNotify, and ShellExecuteW calls on a background
        // thread so Win32 never pumps messages re-entrantly into GPUI's borrowed Window/App.
        let task = cx.background_executor().spawn(async move {
            let n = file_assoc::register_file_associations(include_raw, include_video, scope)?;
            if open_settings {
                let _ = file_assoc::open_windows_default_apps();
            }
            Ok::<usize, anyhow::Error>(n)
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |t, cx| {
                t.file_assoc_busy = false;
                match res {
                    Ok(n) => {
                        t.refresh_file_assoc_status(cx);
                        if open_settings {
                            t.schedule_file_assoc_recheck(cx);
                            t.show_toast(
                                if is_en() {
                                    format!(
                                        "Registered {n} formats and opened Windows Default Apps"
                                    )
                                } else {
                                    format!("已注册 {n} 种格式并打开系统默认应用")
                                },
                                cx,
                            );
                        } else {
                            t.show_toast(
                                if is_en() {
                                    format!("Updated registry associations ({n} formats)")
                                } else {
                                    format!("已更新注册表列表（共 {n} 种格式）")
                                },
                                cx,
                            );
                        }
                    }
                    Err(e) => t.show_toast(
                        if is_en() {
                            format!("Registration failed: {e}")
                        } else {
                            format!("注册失败: {e}")
                        },
                        cx,
                    ),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn unregister_default_app(&mut self, cx: &mut Context<Self>) {
        if self.file_assoc_busy {
            return;
        }
        self.file_assoc_busy = true;
        cx.notify();

        let task = cx
            .background_executor()
            .spawn(async move { file_assoc::unregister_file_associations() });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |t, cx| {
                t.file_assoc_busy = false;
                match res {
                    Ok(()) => {
                        t.refresh_file_assoc_status(cx);
                        t.show_toast(
                            tr(
                                "已取消 LumeView 文件关联注册",
                                "Unregistered LumeView file associations",
                            ),
                            cx,
                        );
                    }
                    Err(e) => t.show_toast(
                        if is_en() {
                            format!("Unregister failed: {e}")
                        } else {
                            format!("取消失败: {e}")
                        },
                        cx,
                    ),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_default_apps_settings(&mut self, cx: &mut Context<Self>) {
        let task = cx
            .background_executor()
            .spawn(async move { file_assoc::open_windows_default_apps() });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |t, cx| match res {
                Ok(()) => {
                    t.schedule_file_assoc_recheck(cx);
                    t.show_toast(
                        tr(
                            "已打开 Windows 默认应用设置",
                            "Opened Windows Default Apps settings",
                        ),
                        cx,
                    );
                }
                Err(e) => t.show_toast(
                    if is_en() {
                        format!("Failed to open: {e}")
                    } else {
                        format!("打开失败: {e}")
                    },
                    cx,
                ),
            });
        })
        .detach();
    }

    pub fn set_slideshow_interval(&mut self, secs: f32, cx: &mut Context<Self>) {
        self.config.slideshow_interval_secs = secs.clamp(0.5, 60.0);
        self.config.save();
        self.show_toast(
            if is_en() {
                format!("Slideshow interval: {secs:.1}s")
            } else {
                format!("幻灯片间隔: {secs:.1}s")
            },
            cx,
        );
        cx.notify();
    }

    pub fn toggle_wrap_around(&mut self, cx: &mut Context<Self>) {
        self.config.wrap_around = !self.config.wrap_around;
        self.config.save();
        cx.notify();
    }

    pub fn set_language(&mut self, lang: crate::i18n::UiLanguage, cx: &mut Context<Self>) {
        if self.config.language == lang {
            return;
        }
        self.config.language = lang;
        crate::i18n::set_active_language(lang);
        self.config.save();
        self.show_toast(
            crate::i18n::tr(
                "界面语言已切换为简体中文",
                "UI language switched to English",
            ),
            cx,
        );
        cx.notify();
    }

    pub fn set_start_minimal(&mut self, minimal: bool, cx: &mut Context<Self>) {
        if self.config.start_minimal == minimal {
            return;
        }
        self.config.start_minimal = minimal;
        self.config.save();
        self.show_toast(
            if minimal {
                crate::i18n::tr(
                    "打开图片将默认以极简模式启动",
                    "Opening images will start in Minimal Mode",
                )
            } else {
                crate::i18n::tr(
                    "打开图片将默认以专业模式启动",
                    "Opening images will start in Pro Mode",
                )
            },
            cx,
        );
        cx.notify();
    }

    pub fn promote_to_enhanced(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.minimal_mode {
            return;
        }
        self.minimal_mode = false;
        self.minimal_pill_visible = false;
        self.minimal_pill_hovered = false;
        self.cache.set_derive_thumbs(self.config.show_gallery);
        if let Some(dir) = self.current_dir.clone() {
            if self.folder_tree.root.is_none() {
                self.folder_tree.set_root(dir);
            } else {
                self.folder_tree.sync_to_dir(&dir);
            }
            if self.config.show_folder_tree {
                self.schedule_folder_tree_loads(cx);
            }
        }
        if self.config.show_gallery
            && let Some(idx) = self.current_index
        {
            self.request_visible_thumbs(idx);
            self.center_gallery_on(idx);
            self.ensure_poll_loop(window, cx);
        }
        cx.notify();
    }

    pub fn set_minimal_mode(&mut self, minimal: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.minimal_mode == minimal {
            return;
        }
        if minimal {
            if self.compare_active {
                self.exit_compare_mode(window, cx);
            }
            self.minimal_mode = true;
            self.minimal_pill_visible = false;
            self.minimal_pill_hovered = false;
            self.cache.set_derive_thumbs(false);
            self.show_clean_mode = false;
            self.show_toolbar_overflow = false;
            self.show_filter_overflow = false;
            self.show_sort_menu = false;
            self.show_video_enhance_menu = false;
            self.show_quick_archive = false;
            self.color_picker_active = false;
            self.sampled_color = None;
            self.gallery_selection.clear();
            self.show_toast(
                tr(
                    "已切换至极简模式（按 E 展开专业模式）",
                    "Switched to Minimal Mode (press E for Pro Mode)",
                ),
                cx,
            );
            cx.notify();
        } else {
            self.promote_to_enhanced(window, cx);
            self.show_toast(
                tr(
                    "已切换至专业模式（按 E 返回极简模式）",
                    "Switched to Pro Mode (press E for Minimal Mode)",
                ),
                cx,
            );
        }
    }

    pub fn toggle_minimal_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_minimal_mode(!self.minimal_mode, window, cx);
    }

    pub fn toggle_default_folder_tree(&mut self, cx: &mut Context<Self>) {
        self.config.show_folder_tree = !self.config.show_folder_tree;
        self.config.save();
        cx.notify();
    }

    pub fn toggle_ui_animations(&mut self, cx: &mut Context<Self>) {
        self.config.ui_animations = !self.config.ui_animations;
        if !self.config.ui_animations {
            self.icon_anims.clear();
        }
        self.config.save();
        cx.notify();
    }

    pub fn trigger_icon_anim(
        &mut self,
        id: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.config.ui_animations {
            return;
        }
        self.icon_anims.insert(id, Instant::now());
        self.ensure_icon_anim_loop(window, cx);
        cx.notify();
    }

    pub fn icon_anim_progress(&self, id: &'static str) -> f32 {
        if !self.config.ui_animations {
            return 0.0;
        }
        let Some(&started) = self.icon_anims.get(id) else {
            return 0.0;
        };
        let dur_ms = crate::icons::ICON_ANIM_DURATION_MS as f32;
        let elapsed_ms = started.elapsed().as_secs_f32() * 1000.0;
        if elapsed_ms >= dur_ms {
            0.0
        } else {
            (elapsed_ms / dur_ms).clamp(0.0, 1.0)
        }
    }

    pub(super) fn ensure_icon_anim_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.icon_anim_loop_running
            || (self.icon_anims.is_empty() && self.gallery_scroll_target.is_none())
        {
            return;
        }
        self.icon_anim_loop_running = true;
        let weak_win = window.window_handle();
        let dur = Duration::from_millis(crate::icons::ICON_ANIM_DURATION_MS);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;

                let mut keep_going = false;
                let res = weak_win.update(cx, |_, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let now = Instant::now();
                        this.icon_anims
                            .retain(|_, started| now.saturating_duration_since(*started) < dur);
                        if let Some(target) = this.gallery_scroll_target {
                            let diff = target - this.gallery_scroll_offset;
                            if diff.abs() <= 0.8 || !this.config.ui_animations {
                                this.gallery_scroll_offset = target;
                                this.gallery_scroll_target = None;
                            } else {
                                this.gallery_scroll_offset += diff * 0.28;
                            }
                        }
                        keep_going = this.config.ui_animations
                            && (!this.icon_anims.is_empty()
                                || this.gallery_scroll_target.is_some());
                        if !keep_going {
                            this.icon_anim_loop_running = false;
                        }
                        cx.notify();
                    });
                });
                if res.is_err() || !keep_going {
                    let _ = this.update(cx, |this, _| this.icon_anim_loop_running = false);
                    break;
                }
            }
        })
        .detach();
    }
}
