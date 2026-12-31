use super::*;

pub(super) fn render_inspector(
    this: &LumeView,
    width_override: Option<f32>,
    inspector_qnote: Option<String>,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let insp_w = width_override.unwrap_or(304.0);
    let entry = this.current_entry();
    let is_video = this.is_active_video();
    let video_player = this.active_video.as_ref();
    let video_meta = this.active_video_meta();
    let img_meta = this.active_image.as_ref().map(|i| &i.meta);
    let header_title = if is_video {
        "视频信息"
    } else {
        "图片信息与 EXIF"
    };

    glass_panel_surface(div(), p, liquid_glass, 0.0, false, false)
        .id("inspector-drawer")
        .relative()
        .w(px(insp_w))
        .h_full()
        .flex_none()
        .border_0()
        .border_l_1()
        .border_color(p.glass_border_outer)
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
            div()
                .h(px(38.0))
                .px(px(14.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(p.glass_border_outer)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .when(is_video, |el| {
                            el.child(
                                div()
                                    .px(px(5.0))
                                    .h(px(16.0))
                                    .rounded(px(999.0))
                                    .bg(p.badge_video)
                                    .flex()
                                    .items_center()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(badge_fg(p.badge_video))
                                    .child("VID"),
                            )
                        })
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child(header_title),
                        ),
                )
                .child(
                    div()
                        .id("insp-close")
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .text_xs()
                        .text_color(p.text_muted)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.glass_control_hover).text_color(p.text))
                        .on_click(cx.listener(|t, _, _, cx| t.toggle_inspector(cx)))
                        .child("×"),
                ),
        )
        .child(
            div()
                .id("inspector-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .when(is_video, |el| {
                    el.when_some(entry, |el, e| {
                        let rows = if let (Some(vm), Some(pl)) = (video_meta, video_player) {
                            let bitrate_text = vm
                                .bit_rate
                                .map(|b| {
                                    if b >= 1_000_000 {
                                        format!("{:.2} Mbps", b as f64 / 1_000_000.0)
                                    } else {
                                        format!("{} kbps", b / 1000)
                                    }
                                })
                                .unwrap_or_else(|| "—".into());
                            let res_text =
                                if vm.width != vm.display_width || vm.height != vm.display_height {
                                    format!(
                                        "{} × {}（原始 {} × {}）",
                                        vm.display_width, vm.display_height, vm.width, vm.height
                                    )
                                } else {
                                    format!("{} × {}", vm.display_width, vm.display_height)
                                };
                            let dur_secs = vm.duration.as_secs_f64();
                            vec![
                                ("文件名".into(), e.name.clone()),
                                ("大小".into(), format_file_size(e.size_bytes)),
                                ("容器格式".into(), vm.format_name.clone()),
                                ("分辨率".into(), res_text),
                                ("时长".into(), {
                                    let total = dur_secs.max(0.0);
                                    let h = (total / 3600.0) as u64;
                                    let m = ((total % 3600.0) / 60.0) as u64;
                                    let s = total % 60.0;
                                    if h > 0 {
                                        format!("{h:02}:{m:02}:{s:04.1} ({total:.2}s)")
                                    } else {
                                        format!("{m:02}:{s:04.1} ({total:.2}s)")
                                    }
                                }),
                                (
                                    "帧率 (FPS)".into(),
                                    format!("{:.3} fps", vm.effective_fps()),
                                ),
                                ("视频编码".into(), vm.codec.clone()),
                                ("播放引擎".into(), pl.backend_label()),
                                ("动态范围".into(), vm.hdr_transfer.label().into()),
                                ("像素 / 色彩".into(), {
                                    let mut parts = Vec::new();
                                    if let Some(pf) = &vm.pix_fmt {
                                        parts.push(pf.as_str());
                                    }
                                    if let Some(cp) = &vm.color_primaries {
                                        parts.push(cp.as_str());
                                    }
                                    if let Some(ct) = &vm.color_transfer {
                                        parts.push(ct.as_str());
                                    }
                                    if parts.is_empty() {
                                        "—".into()
                                    } else {
                                        parts.join(" · ")
                                    }
                                }),
                                ("码率".into(), bitrate_text),
                                ("旋转角度".into(), format!("{}°", vm.rotation_degrees)),
                                (
                                    "音轨状态".into(),
                                    if !vm.has_audio {
                                        "无音轨".into()
                                    } else if pl.supports_audio() {
                                        if pl.is_muted() {
                                            "含音轨 · 已静音 (按 M 取消)".into()
                                        } else {
                                            format!("含音轨 · 音量 {}%", this.config.video_volume)
                                        }
                                    } else {
                                        "含音轨（FFmpeg 静音兜底）".into()
                                    },
                                ),
                                (
                                    "倍速 / 循环".into(),
                                    format!(
                                        "{} / {}",
                                        format_speed_label(this.video_speed),
                                        if this.config.video_loop {
                                            "循环"
                                        } else {
                                            "单次"
                                        }
                                    ),
                                ),
                                (
                                    "LRU 缓存".into(),
                                    format!(
                                        "{} 张 · {:.1} MB",
                                        this.cache.cached_count(),
                                        this.cache.cache_usage_mb()
                                    ),
                                ),
                            ]
                        } else {
                            vec![
                                ("文件名".into(), e.name.clone()),
                                ("大小".into(), format_file_size(e.size_bytes)),
                                ("格式".into(), e.ext.to_ascii_uppercase()),
                                (
                                    "状态".into(),
                                    this.video_error
                                        .clone()
                                        .unwrap_or_else(|| "正在探测元数据…".into()),
                                ),
                                (
                                    "LRU 缓存".into(),
                                    format!(
                                        "{} 张 · {:.1} MB",
                                        this.cache.cached_count(),
                                        this.cache.cache_usage_mb()
                                    ),
                                ),
                            ]
                        };
                        el.child(section_block_owned("视频信息", p.badge_video, p, rows))
                    })
                })
                .when(!is_video, |el| {
                    el.when_some(img_meta.and_then(|m| m.histogram.clone()), |el, hist| {
                        el.child(render_histogram_section(
                            this,
                            hist,
                            inspector_qnote.clone(),
                            p,
                            cx,
                        ))
                    })
                    .when_some(entry, |el, e| {
                        el.child(section_block_owned(
                            "基础信息",
                            p.accent,
                            p,
                            vec![
                                ("文件名".into(), e.name.clone()),
                                ("大小".into(), format_file_size(e.size_bytes)),
                                (
                                    "格式".into(),
                                    img_meta
                                        .map(|m| m.format_name.clone())
                                        .unwrap_or_else(|| e.ext.to_ascii_uppercase()),
                                ),
                                (
                                    "分辨率".into(),
                                    img_meta
                                        .map(|m| {
                                            if m.raw_is_preview {
                                                if let Some((pw, ph)) = m.raw_preview_dims {
                                                    if pw != m.orig_width || ph != m.orig_height {
                                                        format!(
                                                            "{} × {} ({:.1} MP，机内预览 {}×{})",
                                                            m.orig_width,
                                                            m.orig_height,
                                                            m.megapixels(),
                                                            pw,
                                                            ph
                                                        )
                                                    } else {
                                                        format!(
                                                            "{} × {}（机内预览 {:.2} MP）",
                                                            pw,
                                                            ph,
                                                            m.megapixels()
                                                        )
                                                    }
                                                } else {
                                                    format!(
                                                        "{} × {} ({:.2} MP)",
                                                        m.orig_width,
                                                        m.orig_height,
                                                        m.megapixels()
                                                    )
                                                }
                                            } else if m.downscaled_for_gpu {
                                                format!(
                                                    "{} × {} ({:.1} MP, GPU限缩 {}×{})",
                                                    m.orig_width,
                                                    m.orig_height,
                                                    m.megapixels(),
                                                    m.display_width,
                                                    m.display_height
                                                )
                                            } else {
                                                format!(
                                                    "{} × {} ({:.2} MP)",
                                                    m.orig_width,
                                                    m.orig_height,
                                                    m.megapixels()
                                                )
                                            }
                                        })
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "色彩/透明".into(),
                                    img_meta
                                        .map(|m| {
                                            format!(
                                                "{} / {}",
                                                m.color_type,
                                                if m.has_alpha {
                                                    "含透明通道"
                                                } else {
                                                    "不透明"
                                                }
                                            )
                                        })
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "色彩配置".into(),
                                    img_meta
                                        .and_then(|m| m.icc_profile_name.clone())
                                        .unwrap_or_else(|| "未嵌入（默认 sRGB）".into()),
                                ),
                                (
                                    "解码耗时".into(),
                                    img_meta
                                        .map(|m| format!("{:.2} ms", m.decode_ms))
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "帧数".into(),
                                    img_meta
                                        .map(|m| {
                                            if m.is_animated {
                                                if m.frames_truncated {
                                                    format!(
                                                        "{} 帧（动图 · 已达内存上限截断）",
                                                        m.frame_count
                                                    )
                                                } else {
                                                    format!("{} 帧（动图）", m.frame_count)
                                                }
                                            } else {
                                                "1 帧".into()
                                            }
                                        })
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "修改时间".into(),
                                    img_meta
                                        .map(|m| m.modified_text.clone())
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "同名 RAW".into(),
                                    e.companion_raw
                                        .as_ref()
                                        .and_then(|r| r.file_name())
                                        .map(|n| {
                                            format!(
                                                "{} ({})",
                                                n.to_string_lossy(),
                                                if this.config.pair_raw_jpg {
                                                    "联动中"
                                                } else {
                                                    "未联动"
                                                }
                                            )
                                        })
                                        .unwrap_or_else(|| "无".into()),
                                ),
                                (
                                    "LRU 缓存".into(),
                                    format!(
                                        "{} 张 · {:.1} MB",
                                        this.cache.cached_count(),
                                        this.cache.cache_usage_mb()
                                    ),
                                ),
                            ],
                        ))
                    })
                    .when_some(img_meta.filter(|m| !m.exif.is_empty()), |el, m| {
                        el.child(section_block_refs("EXIF 拍摄参数", p.accent, p, &m.exif))
                    })
                }),
        )
}

fn render_histogram_section(
    this: &LumeView,
    hist: Arc<crate::metadata::ImageHistogram>,
    quality_note: Option<String>,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let hist_paint = Arc::clone(&hist);
    let bg = p.chrome_bg;
    let border = p.border;
    let luma_col = rgba(0xe2e8f052);
    let r_col = rgba(0xef444488);
    let g_col = rgba(0x22c55e88);
    let b_col = rgba(0x3b82f688);
    let exp_on = this.diag.exposure_warning;
    let peak_on = this.diag.focus_peaking;
    let shd_on = this.diag.shadow_boost;
    let has_warning = quality_note.is_some();
    let note_text = quality_note.unwrap_or_else(|| "曝光与锐度看起来正常".to_string());

    type ClickHandler = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static>;
    let chip = |id: &'static str,
                label: &'static str,
                tip: &'static str,
                active: bool,
                active_col: Rgba,
                on_click: ClickHandler| {
        let active_bg = Rgba {
            r: active_col.r,
            g: active_col.g,
            b: active_col.b,
            a: 0.16,
        };
        div()
            .id(id)
            .flex_1()
            .h(px(24.0))
            .px(px(6.0))
            .rounded(px(5.0))
            .bg(if active { active_bg } else { p.surface })
            .border_1()
            .border_color(if active { active_col } else { p.border })
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .text_color(if active { active_col } else { p.text_muted })
            .cursor_pointer()
            .hover(move |s| s.bg(if active { active_bg } else { p.surface_hover }))
            .tooltip(icons::build_tooltip(tip, p.panel_bg, p.border, p.text))
            .on_click(move |e, w, cx| {
                cx.stop_propagation();
                on_click(e, w, cx);
            })
            .child(label)
    };

    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.accent)
                        .child("RGB / 亮度直方图"),
                )
                .child(div().text_xs().text_color(p.text_dim).child("暗 ← → 亮")),
        )
        .child(
            div()
                .w_full()
                .h(px(72.0))
                .rounded(px(6.0))
                .bg(bg)
                .border_1()
                .border_color(border)
                .overflow_hidden()
                .p(px(4.0))
                .child(
                    canvas(
                        move |bounds, _, _| bounds,
                        move |bounds, _, window, _| {
                            let w = f32::from(bounds.size.width).max(1.0);
                            let h = f32::from(bounds.size.height).max(1.0);
                            let bins = crate::metadata::HISTOGRAM_BINS;
                            let bar_w = (w / bins as f32).max(1.0);
                            let max_sqrt = (hist_paint.max_count.max(1) as f32).sqrt();
                            let draw_series =
                                |values: &[u32; crate::metadata::HISTOGRAM_BINS],
                                 col: Rgba,
                                 win: &mut Window| {
                                    for (i, &cnt) in values.iter().enumerate() {
                                        if cnt == 0 {
                                            continue;
                                        }
                                        let norm = ((cnt as f32).sqrt() / max_sqrt).clamp(0.0, 1.0);
                                        let bh = (norm * h).max(1.0);
                                        let bx = f32::from(bounds.origin.x) + i as f32 * bar_w;
                                        let by = f32::from(bounds.origin.y) + (h - bh);
                                        win.paint_quad(quad(
                                            Bounds {
                                                origin: point(px(bx), px(by)),
                                                size: size(px(bar_w.ceil()), px(bh)),
                                            },
                                            Corners::default(),
                                            col,
                                            Edges::default(),
                                            rgba(0x00000000),
                                            BorderStyle::Solid,
                                        ));
                                    }
                                };
                            draw_series(&hist_paint.luma, luma_col, window);
                            draw_series(&hist_paint.r, r_col, window);
                            draw_series(&hist_paint.g, g_col, window);
                            draw_series(&hist_paint.b, b_col, window);
                        },
                    )
                    .size_full(),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(5.0))
                .child(chip(
                    "insp-diag-exp",
                    "曝光预警",
                    "红=高光过曝，蓝=暗部死黑（仅预览，不改原图）",
                    exp_on,
                    rgb(0xef4444),
                    Box::new(cx.listener(|t, _, w, cx| t.toggle_diag_exposure(w, cx))),
                ))
                .child(chip(
                    "insp-diag-peak",
                    "对焦峰值",
                    "绿边=清晰合焦边缘（快速判断有没有拍虚）",
                    peak_on,
                    rgb(0x22c55e),
                    Box::new(cx.listener(|t, _, w, cx| t.toggle_diag_focus_peaking(w, cx))),
                ))
                .child(chip(
                    "insp-diag-shd",
                    "暗部提亮",
                    "临时提亮暗部看细节与噪点（不改原图）",
                    shd_on,
                    p.accent,
                    Box::new(cx.listener(|t, _, w, cx| t.toggle_diag_shadow_boost(w, cx))),
                )),
        )
        .child(
            div()
                .px(px(2.0))
                .text_size(px(11.0))
                .text_color(if has_warning { p.warning } else { p.text_dim })
                .child(note_text),
        )
}

fn section_block_owned(
    title: &'static str,
    accent: Rgba,
    p: Palette,
    rows: Vec<(String, String)>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(accent)
                .child(title),
        )
        .child(
            div()
                .p(px(10.0))
                .rounded(px(10.0))
                .bg(p.glass_control)
                .border_1()
                .border_color(p.glass_border_outer)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(rows.into_iter().map(|(k, v)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(div().text_xs().text_color(p.text_dim).child(k))
                        .child(div().text_xs().text_color(p.text).child(v))
                })),
        )
}

fn section_block_refs(
    title: &'static str,
    accent: Rgba,
    p: Palette,
    rows: &[(String, String)],
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(accent)
                .child(title),
        )
        .child(
            div()
                .p(px(10.0))
                .rounded(px(10.0))
                .bg(p.glass_control)
                .border_1()
                .border_color(p.glass_border_outer)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(rows.iter().map(|(k, v)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(div().text_xs().text_color(p.text_dim).child(k.clone()))
                        .child(div().text_xs().text_color(p.text).child(v.clone()))
                })),
        )
}
