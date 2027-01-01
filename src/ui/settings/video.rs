use super::*;

pub(super) fn render_settings_tab_video_components(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let cs = &this.component_status;
    let busy = this.active_transfer_label.is_some();
    let engine = this.config.video_engine;
    let hwdec = this.config.video_hwdec;
    let hdr_pass = this.config.video_hdr_passthrough;

    let mpv_ok = cs.mpv_path.is_some() || this.mpv_dll_path.is_some();
    let mpv_path_display = cs
        .mpv_path
        .as_ref()
        .or(this.mpv_dll_path.as_ref())
        .map(|d| d.display().to_string());
    let mpv_meta = if mpv_path_display.is_some() {
        let src = cs.mpv_source.map(|s| s.label()).unwrap_or("已检测");
        let api = cs
            .mpv_api_version
            .map(|(ma, mi)| format!(" · API v{ma}.{mi}"))
            .unwrap_or_default();
        let tag = cs
            .mpv_managed
            .as_ref()
            .map(|m| format!(" · 托管版本 {}", m.tag))
            .unwrap_or_default();
        format!("{src}{api}{tag}")
    } else {
        "未安装。安装后单视频将启用 GPU 零拷贝硬解、原声音频同步与 HDR 直通/高质量色调映射（约 29 MB，按需加载，看图零占用）。".to_string()
    };

    let ff_ok = cs.ffmpeg_tools.is_some() || this.video_tools.is_some();
    let ff_path_display = cs
        .ffmpeg_tools
        .as_ref()
        .or(this.video_tools.as_ref())
        .map(|t| t.ffmpeg.display().to_string());
    let ff_meta = if ff_path_display.is_some() {
        let src = cs.ffmpeg_source.map(|s| s.label()).unwrap_or("已检测");
        let tag = cs
            .ffmpeg_managed
            .as_ref()
            .map(|m| format!(" · 托管日期 {}", m.tag))
            .unwrap_or_default();
        let ver = cs
            .ffmpeg_caps
            .as_ref()
            .map(|c| c.version_line.as_str())
            .filter(|v| !v.is_empty())
            .map(|v| format!(" · {v}"))
            .unwrap_or_default();
        format!("{src}{tag}{ver}")
    } else {
        "未安装。用于生成视频缩略图、多视频同屏对比以及 libmpv 不可用时的兜底播放（官方 LGPL 共享版约 82 MB）。".to_string()
    };

    let mpv_up_to_date = cs
        .mpv_managed
        .as_ref()
        .zip(this.mpv_release.as_ref())
        .is_some_and(|(m, r)| m.tag == r.tag_name && m.asset_name == r.asset_name);
    let ff_up_to_date = cs
        .ffmpeg_managed
        .as_ref()
        .zip(this.ffmpeg_release.as_ref())
        .is_some_and(|(m, r)| m.tag == r.tag_name && m.asset_name == r.asset_name);

    let mpv_install_label = match (&this.mpv_release, mpv_ok, mpv_up_to_date) {
        (Some(_), true, true) => "重新安装".to_string(),
        (Some(r), true, false) => {
            format!("更新到 {} ({})", r.tag_name, format_file_size(r.asset_size))
        }
        (Some(r), false, _) => {
            format!(
                "一键安装 {} ({})",
                r.tag_name,
                format_file_size(r.asset_size)
            )
        }
        (None, true, _) => "重装/更新托管版".to_string(),
        (None, false, _) => "一键下载安装".to_string(),
    };
    let ff_install_label = match (&this.ffmpeg_release, ff_ok, ff_up_to_date) {
        (Some(_), true, true) => "重新安装".to_string(),
        (Some(r), true, false) => {
            format!("更新到 {} ({})", r.tag_name, format_file_size(r.asset_size))
        }
        (Some(r), false, _) => {
            format!(
                "一键安装 {} ({})",
                r.tag_name,
                format_file_size(r.asset_size)
            )
        }
        (None, true, _) => "重装/更新托管版".to_string(),
        (None, false, _) => "一键下载安装".to_string(),
    };

    let mpv_primary = !mpv_ok || (this.mpv_release.is_some() && !mpv_up_to_date);
    let ff_primary = !ff_ok || (this.ffmpeg_release.is_some() && !ff_up_to_date);

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        // Section 1: Video Engine & HDR Strategy
        .child(settings_section(
            "视频引擎与 HDR 策略",
            Some(
                settings_btn(
                    "set-comp-reprobe",
                    if this.component_probing {
                        "检测中…"
                    } else {
                        "重新检测"
                    },
                    Some(icons::REFRESH),
                    SettingsBtnStyle::Subtle,
                    !this.component_probing,
                    p,
                    cx.listener(|t, _, _, cx| t.refresh_local_component_status(cx)),
                )
                .into_any_element(),
            ),
            div()
                .flex()
                .flex_col()
                .child(settings_control_row(
                    "默认播放引擎",
                    "优先调用 libmpv 硬解与音频，未安装时回退 FFmpeg",
                    false,
                    p,
                    settings_segment_group(p)
                        .child(settings_segment_item(
                            "set-eng-auto",
                            "自动 (libmpv)",
                            engine == VideoEnginePreference::Auto,
                            p,
                            cx.listener(|t, _, w, cx| {
                                t.set_video_engine(VideoEnginePreference::Auto, w, cx)
                            }),
                        ))
                        .child(settings_segment_item(
                            "set-eng-ff",
                            "仅 FFmpeg",
                            engine == VideoEnginePreference::FfmpegOnly,
                            p,
                            cx.listener(|t, _, w, cx| {
                                t.set_video_engine(VideoEnginePreference::FfmpegOnly, w, cx)
                            }),
                        )),
                ))
                .child(settings_toggle_row(
                    "set-vid-hwdec",
                    "D3D11VA GPU 硬件解码",
                    "显著降低 4K / 高帧率视频解码的 CPU 占用",
                    hwdec,
                    true,
                    p,
                    cx.listener(|t, _, w, cx| t.toggle_video_hwdec(w, cx)),
                ))
                .child(settings_toggle_row(
                    "set-vid-hdr",
                    "libmpv HDR 原生直通",
                    "HDR 显示器下直出高动态范围；SDR 屏幕下自动高质量色调映射",
                    hdr_pass,
                    true,
                    p,
                    cx.listener(|t, _, w, cx| t.toggle_video_hdr_passthrough(w, cx)),
                ))
                .child(settings_control_row(
                    "HDR 输出模式",
                    "target 按显示器峰值映射防过曝；source 直出原片元数据交由显示器处理",
                    true,
                    p,
                    settings_segment_group(p)
                        .child(settings_segment_item(
                            "set-hdr-target",
                            "精准映射",
                            this.config.video_hdr_hint_mode == VideoHdrHintMode::Target,
                            p,
                            cx.listener(|t, _, w, cx| {
                                t.set_video_hdr_hint_mode(VideoHdrHintMode::Target, w, cx)
                            }),
                        ))
                        .child(settings_segment_item(
                            "set-hdr-source",
                            "原片直出",
                            this.config.video_hdr_hint_mode == VideoHdrHintMode::Source,
                            p,
                            cx.listener(|t, _, w, cx| {
                                t.set_video_hdr_hint_mode(VideoHdrHintMode::Source, w, cx)
                            }),
                        )),
                )),
            p,
        ))
        // Section 1.5: Optional NVIDIA / libmpv Video Enhancements
        .child(settings_section(
            "高级视频增强（N 卡 · 单视频 libmpv）",
            None,
            div()
                .flex()
                .flex_col()
                .child(settings_toggle_row(
                    "set-vid-vsr",
                    "RTX VSR 2× 超分",
                    "D3D11VA 零拷贝超分（需 RTX 20+ 且在 NVIDIA App 开启）",
                    this.config.video_sr_mode == VideoSuperResMode::RtxVsr2x,
                    true,
                    p,
                    cx.listener(|t, _, w, cx| t.toggle_video_vsr(w, cx)),
                ))
                .child(settings_toggle_row(
                    "set-vid-rtx-hdr",
                    "RTX Video HDR",
                    "SDR→HDR10 增强（需 Windows HDR 开启，可与 VSR 同开）",
                    this.config.video_rtx_hdr,
                    true,
                    p,
                    cx.listener(|t, _, w, cx| t.toggle_video_rtx_hdr(w, cx)),
                ))
                .child(settings_control_row(
                    "补帧 / 平滑模式",
                    "均运行于 D3D11 管线并随屏幕刷新率自适应；播放时也可从底部「增强」切换",
                    true,
                    p,
                    settings_segment_group(p)
                        .child(settings_segment_item(
                            "set-interp-off",
                            "关",
                            this.config.video_interp_mode == VideoInterpMode::Off,
                            p,
                            cx.listener(|t, _, w, cx| {
                                t.set_video_interp_mode(VideoInterpMode::Off, w, cx)
                            }),
                        ))
                        .child(settings_segment_item(
                            "set-interp-res",
                            "平滑",
                            this.config.video_interp_mode == VideoInterpMode::DisplayResample,
                            p,
                            cx.listener(|t, _, w, cx| {
                                t.set_video_interp_mode(VideoInterpMode::DisplayResample, w, cx)
                            }),
                        ))
                        .child(settings_segment_item(
                            "set-interp-mot",
                            "运动",
                            this.config.video_interp_mode == VideoInterpMode::PlaceboMotion,
                            p,
                            cx.listener(|t, _, w, cx| {
                                t.set_video_interp_mode(VideoInterpMode::PlaceboMotion, w, cx)
                            }),
                        )),
                )),
            p,
        ))
        // Section 2: Optional External Components
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .px(px(2.0))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text_muted)
                        .child("按需可选外部组件（仅视频场景加载，看图零开销）"),
                )
                // libmpv card
                .child(
                    div()
                        .rounded(px(10.0))
                        .bg(p.glass_bar)
                        .border_1()
                        .border_color(p.border)
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .p(px(14.0))
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(p.text)
                                                        .child("libmpv-2.dll"),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(p.text_dim)
                                                        .child("推荐 · D3D11VA 硬解 · WASAPI 音频 · HDR"),
                                                ),
                                        )
                                        .child(if mpv_ok {
                                            settings_status_badge(
                                                "已就绪",
                                                p.success,
                                                p.success,
                                                p.accent_bg,
                                            )
                                        } else {
                                            settings_status_badge(
                                                "未安装",
                                                p.warning,
                                                p.warning,
                                                p.surface,
                                            )
                                        }),
                                )
                                .child(div().text_xs().text_color(p.text_muted).child(mpv_meta))
                                .when_some(mpv_path_display, |el, path_s| {
                                    el.child(
                                        div()
                                            .px(px(9.0))
                                            .py(px(5.0))
                                            .rounded(px(6.0))
                                            .bg(p.chrome_bg)
                                            .border_1()
                                            .border_color(p.border)
                                            .text_xs()
                                            .text_color(p.text_dim)
                                            .child(path_s),
                                    )
                                })
                                .when_some(this.mpv_release.as_ref(), |el, rel| {
                                    el.child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if mpv_up_to_date {
                                                p.success
                                            } else {
                                                p.accent
                                            })
                                            .child(if mpv_up_to_date {
                                                format!(
                                                    "✓ 当前已是最新官方 LGPL 构建（{} · {}）",
                                                    rel.tag_name, rel.published_at
                                                )
                                            } else {
                                                format!(
                                                    "发现新版官方 LGPL 构建：{}（{} · {} · SHA-256）",
                                                    rel.tag_name,
                                                    rel.published_at,
                                                    format_file_size(rel.asset_size)
                                                )
                                            }),
                                    )
                                })
                                .when_some(this.mpv_check_error.as_ref(), |el, err| {
                                    el.child(
                                        div().text_xs().text_color(p.danger_hover).child(err.clone()),
                                    )
                                }),
                        )
                        .when_some(
                            render_component_inline_progress(this, ComponentKind::Mpv, p),
                            |el, bar| el.child(bar),
                        )
                        // Structured 2-side footer
                        .child(
                            div()
                                .px(px(14.0))
                                .py(px(10.0))
                                .bg(p.chrome_bg)
                                .border_t_1()
                                .border_color(p.border)
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(settings_btn(
                                            "set-mpv-install",
                                            mpv_install_label,
                                            None,
                                            if mpv_primary {
                                                SettingsBtnStyle::Primary
                                            } else {
                                                SettingsBtnStyle::Secondary
                                            },
                                            !busy,
                                            p,
                                            cx.listener(|t, _, w, cx| {
                                                t.start_component_install(
                                                    ComponentKind::Mpv,
                                                    w,
                                                    cx,
                                                )
                                            }),
                                        ))
                                        .child(settings_btn(
                                            "set-mpv-check",
                                            if this.mpv_checking {
                                                "检查中…"
                                            } else {
                                                "检查更新"
                                            },
                                            None,
                                            SettingsBtnStyle::Secondary,
                                            !this.mpv_checking && !busy,
                                            p,
                                            cx.listener(|t, _, _, cx| {
                                                t.check_component_update(ComponentKind::Mpv, cx)
                                            }),
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(settings_btn(
                                            "set-mpv-pick",
                                            "指定路径…",
                                            None,
                                            SettingsBtnStyle::Subtle,
                                            !busy,
                                            p,
                                            cx.listener(|t, _, w, cx| t.pick_mpv_path(w, cx)),
                                        ))
                                        .when(this.config.mpv_path.is_some(), |el| {
                                            el.child(settings_btn(
                                                "set-mpv-reset",
                                                "恢复自动",
                                                None,
                                                SettingsBtnStyle::Subtle,
                                                !busy,
                                                p,
                                                cx.listener(|t, _, w, cx| {
                                                    t.clear_mpv_path(w, cx)
                                                }),
                                            ))
                                        })
                                        .when(cs.mpv_managed.is_some(), |el| {
                                            el.child(settings_btn(
                                                "set-mpv-rm",
                                                "移除托管",
                                                None,
                                                SettingsBtnStyle::Danger,
                                                !busy,
                                                p,
                                                cx.listener(|t, _, w, cx| {
                                                    t.remove_managed_component_ui(
                                                        ComponentKind::Mpv,
                                                        w,
                                                        cx,
                                                    )
                                                }),
                                            ))
                                        })
                                        .child(settings_btn(
                                            "set-mpv-web",
                                            "发布页 ↗",
                                            None,
                                            SettingsBtnStyle::Subtle,
                                            true,
                                            p,
                                            {
                                                let url = this
                                                    .mpv_release
                                                    .as_ref()
                                                    .map(|r| r.html_url.clone())
                                                    .unwrap_or_else(|| {
                                                        MPV_RELEASES_URL.to_string()
                                                    });
                                                cx.listener(move |t, _, _, cx| {
                                                    t.open_external_url(&url, cx)
                                                })
                                            },
                                        )),
                                ),
                        ),
                )
                // FFmpeg card
                .child(
                    div()
                        .rounded(px(10.0))
                        .bg(p.glass_bar)
                        .border_1()
                        .border_color(p.border)
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .p(px(14.0))
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(p.text)
                                                        .child("FFmpeg / FFprobe"),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(p.text_dim)
                                                        .child("视频缩略图 · 多视频对比 · 兜底播放"),
                                                ),
                                        )
                                        .child(if ff_ok {
                                            settings_status_badge(
                                                "已就绪",
                                                p.success,
                                                p.success,
                                                p.accent_bg,
                                            )
                                        } else {
                                            settings_status_badge(
                                                "未安装",
                                                p.warning,
                                                p.warning,
                                                p.surface,
                                            )
                                        }),
                                )
                                .child(div().text_xs().text_color(p.text_muted).child(ff_meta))
                                .when_some(cs.ffmpeg_caps.as_ref(), |el, caps| {
                                    el.child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .flex_wrap()
                                            .gap(px(6.0))
                                            .child(settings_status_badge(
                                                if caps.has_d3d11va {
                                                    "D3D11VA 硬解"
                                                } else {
                                                    "无 D3D11VA"
                                                },
                                                if caps.has_d3d11va {
                                                    p.success
                                                } else {
                                                    p.text_dim
                                                },
                                                if caps.has_d3d11va {
                                                    p.success
                                                } else {
                                                    p.text_dim
                                                },
                                                p.chrome_bg,
                                            ))
                                            .child(settings_status_badge(
                                                if caps.has_zscale_tonemap {
                                                    "zscale + Hable HDR→SDR"
                                                } else if caps.has_colorspace {
                                                    "基础色彩空间映射"
                                                } else {
                                                    "无 HDR 映射滤镜"
                                                },
                                                if caps.has_zscale_tonemap || caps.has_colorspace {
                                                    p.success
                                                } else {
                                                    p.text_dim
                                                },
                                                if caps.has_zscale_tonemap || caps.has_colorspace {
                                                    p.success
                                                } else {
                                                    p.text_dim
                                                },
                                                p.chrome_bg,
                                            )),
                                    )
                                })
                                .when_some(ff_path_display, |el, path_s| {
                                    el.child(
                                        div()
                                            .px(px(9.0))
                                            .py(px(5.0))
                                            .rounded(px(6.0))
                                            .bg(p.chrome_bg)
                                            .border_1()
                                            .border_color(p.border)
                                            .text_xs()
                                            .text_color(p.text_dim)
                                            .child(path_s),
                                    )
                                })
                                .when_some(this.ffmpeg_release.as_ref(), |el, rel| {
                                    el.child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if ff_up_to_date {
                                                p.success
                                            } else {
                                                p.accent
                                            })
                                            .child(if ff_up_to_date {
                                                format!(
                                                    "✓ 当前已是最新官方 LGPL 构建（{} · {}）",
                                                    rel.tag_name, rel.asset_name
                                                )
                                            } else {
                                                format!(
                                                    "发现新版官方 LGPL 构建：{}（{} · SHA-256）",
                                                    rel.asset_name,
                                                    format_file_size(rel.asset_size)
                                                )
                                            }),
                                    )
                                })
                                .when_some(this.ffmpeg_check_error.as_ref(), |el, err| {
                                    el.child(
                                        div().text_xs().text_color(p.danger_hover).child(err.clone()),
                                    )
                                }),
                        )
                        .when_some(
                            render_component_inline_progress(this, ComponentKind::Ffmpeg, p),
                            |el, bar| el.child(bar),
                        )
                        // Structured 2-side footer
                        .child(
                            div()
                                .px(px(14.0))
                                .py(px(10.0))
                                .bg(p.chrome_bg)
                                .border_t_1()
                                .border_color(p.border)
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(settings_btn(
                                            "set-ff-install",
                                            ff_install_label,
                                            None,
                                            if ff_primary {
                                                SettingsBtnStyle::Primary
                                            } else {
                                                SettingsBtnStyle::Secondary
                                            },
                                            !busy,
                                            p,
                                            cx.listener(|t, _, w, cx| {
                                                t.start_component_install(
                                                    ComponentKind::Ffmpeg,
                                                    w,
                                                    cx,
                                                )
                                            }),
                                        ))
                                        .child(settings_btn(
                                            "set-ff-check",
                                            if this.ffmpeg_checking {
                                                "检查中…"
                                            } else {
                                                "检查更新"
                                            },
                                            None,
                                            SettingsBtnStyle::Secondary,
                                            !this.ffmpeg_checking && !busy,
                                            p,
                                            cx.listener(|t, _, _, cx| {
                                                t.check_component_update(ComponentKind::Ffmpeg, cx)
                                            }),
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(settings_btn(
                                            "set-ffmpeg-pick",
                                            "指定路径…",
                                            None,
                                            SettingsBtnStyle::Subtle,
                                            !busy,
                                            p,
                                            cx.listener(|t, _, w, cx| t.pick_ffmpeg_path(w, cx)),
                                        ))
                                        .when(this.config.ffmpeg_path.is_some(), |el| {
                                            el.child(settings_btn(
                                                "set-ffmpeg-reset",
                                                "恢复自动",
                                                None,
                                                SettingsBtnStyle::Subtle,
                                                !busy,
                                                p,
                                                cx.listener(|t, _, w, cx| {
                                                    t.clear_ffmpeg_path(w, cx)
                                                }),
                                            ))
                                        })
                                        .when(cs.ffmpeg_managed.is_some(), |el| {
                                            el.child(settings_btn(
                                                "set-ff-rm",
                                                "移除托管",
                                                None,
                                                SettingsBtnStyle::Danger,
                                                !busy,
                                                p,
                                                cx.listener(|t, _, w, cx| {
                                                    t.remove_managed_component_ui(
                                                        ComponentKind::Ffmpeg,
                                                        w,
                                                        cx,
                                                    )
                                                }),
                                            ))
                                        })
                                        .child(settings_btn(
                                            "set-ff-web",
                                            "发布页 ↗",
                                            None,
                                            SettingsBtnStyle::Subtle,
                                            true,
                                            p,
                                            {
                                                let url = this
                                                    .ffmpeg_release
                                                    .as_ref()
                                                    .map(|r| r.html_url.clone())
                                                    .unwrap_or_else(|| {
                                                        FFMPEG_RELEASES_URL.to_string()
                                                    });
                                                cx.listener(move |t, _, _, cx| {
                                                    t.open_external_url(&url, cx)
                                                })
                                            },
                                        )),
                                ),
                        ),
                ),
        )
}
