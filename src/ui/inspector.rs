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
    let cur_tab = this.inspector_tab;
    let is_lut_tab = cur_tab == crate::app::InspectorTab::Lut;
    let lut_live = this.active_lut.is_some() && this.lut_enabled;
    let tab_active_bg = Rgba {
        r: p.accent.r,
        g: p.accent.g,
        b: p.accent.b,
        a: 0.16,
    };
    let info_tab_label = if is_video {
        tr("视频信息", "Video Info")
    } else {
        tr("信息与 EXIF", "Info & EXIF")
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
                .h(px(40.0))
                .px(px(10.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .border_b_1()
                .border_color(p.glass_border_outer)
                .child(
                    // Segmented sidebar tab switcher: Info & EXIF | 3D LUT
                    div()
                        .flex_1()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .id("insp-tab-info")
                                .flex_1()
                                .h(px(26.0))
                                .px(px(8.0))
                                .rounded(px(6.0))
                                .bg(if !is_lut_tab {
                                    tab_active_bg
                                } else {
                                    Rgba {
                                        r: 0.0,
                                        g: 0.0,
                                        b: 0.0,
                                        a: 0.0,
                                    }
                                })
                                .border_1()
                                .border_color(if !is_lut_tab {
                                    p.accent
                                } else {
                                    Rgba {
                                        r: 0.0,
                                        g: 0.0,
                                        b: 0.0,
                                        a: 0.0,
                                    }
                                })
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .gap(px(4.0))
                                .text_size(px(11.5))
                                .font_weight(if !is_lut_tab {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(if !is_lut_tab {
                                    p.accent
                                } else {
                                    p.text_muted
                                })
                                .cursor_pointer()
                                .hover(move |s| {
                                    s.bg(if !is_lut_tab {
                                        tab_active_bg
                                    } else {
                                        p.glass_control_hover
                                    })
                                    .text_color(if !is_lut_tab { p.accent } else { p.text })
                                })
                                .on_click(cx.listener(|t, _, _, cx| {
                                    t.set_inspector_tab(crate::app::InspectorTab::Info, cx);
                                }))
                                .when(is_video, |el| {
                                    el.child(
                                        div()
                                            .px(px(4.0))
                                            .h(px(14.0))
                                            .rounded(px(999.0))
                                            .bg(p.badge_video)
                                            .flex()
                                            .items_center()
                                            .text_size(px(9.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(badge_fg(p.badge_video))
                                            .child("VID"),
                                    )
                                })
                                .child(info_tab_label),
                        )
                        .child(
                            div()
                                .id("insp-tab-lut")
                                .flex_1()
                                .h(px(26.0))
                                .px(px(8.0))
                                .rounded(px(6.0))
                                .bg(if is_lut_tab {
                                    tab_active_bg
                                } else {
                                    Rgba {
                                        r: 0.0,
                                        g: 0.0,
                                        b: 0.0,
                                        a: 0.0,
                                    }
                                })
                                .border_1()
                                .border_color(if is_lut_tab {
                                    p.accent
                                } else {
                                    Rgba {
                                        r: 0.0,
                                        g: 0.0,
                                        b: 0.0,
                                        a: 0.0,
                                    }
                                })
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .gap(px(5.0))
                                .text_size(px(11.5))
                                .font_weight(if is_lut_tab {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(if is_lut_tab {
                                    p.accent
                                } else {
                                    p.text_muted
                                })
                                .cursor_pointer()
                                .hover(move |s| {
                                    s.bg(if is_lut_tab {
                                        tab_active_bg
                                    } else {
                                        p.glass_control_hover
                                    })
                                    .text_color(if is_lut_tab { p.accent } else { p.text })
                                })
                                .on_click(cx.listener(|t, _, _, cx| {
                                    t.set_inspector_tab(crate::app::InspectorTab::Lut, cx);
                                }))
                                .child(tr("3D LUT 调色", "3D LUT"))
                                .when(lut_live, |el| {
                                    el.child(
                                        div()
                                            .w(px(6.0))
                                            .h(px(6.0))
                                            .rounded(px(999.0))
                                            .bg(p.accent),
                                    )
                                }),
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
                        .on_click(cx.listener(|t, _, _, cx| t.close_inspector(cx)))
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
                .when(is_lut_tab, |el| {
                    el.child(render_lut_section(this, is_video, p, cx))
                })
                .when(!is_lut_tab && is_video, |el| {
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
                                    if is_en() {
                                        format!(
                                            "{} × {} (raw {} × {})",
                                            vm.display_width, vm.display_height, vm.width, vm.height
                                        )
                                    } else {
                                        format!(
                                            "{} × {}（原始 {} × {}）",
                                            vm.display_width, vm.display_height, vm.width, vm.height
                                        )
                                    }
                                } else {
                                    format!("{} × {}", vm.display_width, vm.display_height)
                                };
                            let dur_secs = vm.duration.as_secs_f64();
                            vec![
                                (tr("文件名", "Filename").into(), e.name.clone()),
                                (tr("大小", "Size").into(), format_file_size(e.size_bytes)),
                                (tr("容器格式", "Container").into(), vm.format_name.clone()),
                                (tr("分辨率", "Resolution").into(), res_text),
                                (tr("时长", "Duration").into(), {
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
                                    tr("帧率 (FPS)", "Frame Rate").into(),
                                    format!("{:.3} fps", vm.effective_fps()),
                                ),
                                (tr("视频编码", "Codec").into(), vm.codec.clone()),
                                (tr("播放引擎", "Engine").into(), pl.backend_label()),
                                (tr("动态范围", "Dynamic Range").into(), vm.hdr_transfer.label().into()),
                                (tr("像素 / 色彩", "Pixel / Color").into(), {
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
                                (tr("码率", "Bitrate").into(), bitrate_text),
                                (tr("旋转角度", "Rotation").into(), format!("{}°", vm.rotation_degrees)),
                                (
                                    tr("音轨状态", "Audio").into(),
                                    if !vm.has_audio {
                                        tr("无音轨", "No audio").into()
                                    } else if pl.supports_audio() {
                                        if pl.is_muted() {
                                            tr("含音轨 · 已静音 (按 M 取消)", "Audio · Muted (M to unmute)").into()
                                        } else if is_en() {
                                            format!("Audio · Vol {}%", this.config.video_volume)
                                        } else {
                                            format!("含音轨 · 音量 {}%", this.config.video_volume)
                                        }
                                    } else {
                                        tr("含音轨（FFmpeg 静音兜底）", "Audio (FFmpeg muted fallback)").into()
                                    },
                                ),
                                (
                                    tr("倍速 / 循环", "Speed / Loop").into(),
                                    format!(
                                        "{} / {}",
                                        format_speed_label(this.video_speed),
                                        if this.config.video_loop {
                                            tr("循环", "Loop")
                                        } else {
                                            tr("单次", "Once")
                                        }
                                    ),
                                ),
                                (
                                    tr("LRU 缓存", "LRU Cache").into(),
                                    if is_en() {
                                        format!(
                                            "{} items · {:.1} MB",
                                            this.cache.cached_count(),
                                            this.cache.cache_usage_mb()
                                        )
                                    } else {
                                        format!(
                                            "{} 张 · {:.1} MB",
                                            this.cache.cached_count(),
                                            this.cache.cache_usage_mb()
                                        )
                                    },
                                ),
                            ]
                        } else {
                            vec![
                                (tr("文件名", "Filename").into(), e.name.clone()),
                                (tr("大小", "Size").into(), format_file_size(e.size_bytes)),
                                (tr("格式", "Format").into(), e.ext.to_ascii_uppercase()),
                                (
                                    tr("状态", "Status").into(),
                                    this.video_error
                                        .clone()
                                        .unwrap_or_else(|| tr("正在探测元数据…", "Probing metadata…").into()),
                                ),
                                (
                                    tr("LRU 缓存", "LRU Cache").into(),
                                    if is_en() {
                                        format!(
                                            "{} items · {:.1} MB",
                                            this.cache.cached_count(),
                                            this.cache.cache_usage_mb()
                                        )
                                    } else {
                                        format!(
                                            "{} 张 · {:.1} MB",
                                            this.cache.cached_count(),
                                            this.cache.cache_usage_mb()
                                        )
                                    },
                                ),
                            ]
                        };
                        el.child(section_block_owned(
                            tr("视频信息", "Video Info"),
                            p.badge_video,
                            p,
                            rows,
                        ))
                    })
                })
                .when(!is_lut_tab && !is_video, |el| {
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
                            tr("基础信息", "Basic Info"),
                            p.accent,
                            p,
                            vec![
                                (tr("文件名", "Filename").into(), e.name.clone()),
                                (tr("大小", "Size").into(), format_file_size(e.size_bytes)),
                                (
                                    tr("格式", "Format").into(),
                                    img_meta
                                        .map(|m| m.format_name.clone())
                                        .unwrap_or_else(|| e.ext.to_ascii_uppercase()),
                                ),
                                (
                                    tr("分辨率", "Resolution").into(),
                                    img_meta
                                        .map(|m| {
                                            if m.raw_is_preview {
                                                if let Some((pw, ph)) = m.raw_preview_dims {
                                                    if pw != m.orig_width || ph != m.orig_height {
                                                        if is_en() {
                                                            format!(
                                                                "{} × {} ({:.1} MP, preview {}×{})",
                                                                m.orig_width,
                                                                m.orig_height,
                                                                m.megapixels(),
                                                                pw,
                                                                ph
                                                            )
                                                        } else {
                                                            format!(
                                                                "{} × {} ({:.1} MP，机内预览 {}×{})",
                                                                m.orig_width,
                                                                m.orig_height,
                                                                m.megapixels(),
                                                                pw,
                                                                ph
                                                            )
                                                        }
                                                    } else if is_en() {
                                                        format!(
                                                            "{} × {} (preview {:.2} MP)",
                                                            pw,
                                                            ph,
                                                            m.megapixels()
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
                                                if is_en() {
                                                    format!(
                                                        "{} × {} ({:.1} MP, GPU scaled {}×{})",
                                                        m.orig_width,
                                                        m.orig_height,
                                                        m.megapixels(),
                                                        m.display_width,
                                                        m.display_height
                                                    )
                                                } else {
                                                    format!(
                                                        "{} × {} ({:.1} MP, GPU限缩 {}×{})",
                                                        m.orig_width,
                                                        m.orig_height,
                                                        m.megapixels(),
                                                        m.display_width,
                                                        m.display_height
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
                                        })
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    tr("色彩/透明", "Color / Alpha").into(),
                                    img_meta
                                        .map(|m| {
                                            format!(
                                                "{} / {}",
                                                m.color_type,
                                                if m.has_alpha {
                                                    tr("含透明通道", "Alpha")
                                                } else {
                                                    tr("不透明", "Opaque")
                                                }
                                            )
                                        })
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    tr("色彩配置", "Color Profile").into(),
                                    img_meta
                                        .and_then(|m| m.icc_profile_name.clone())
                                        .unwrap_or_else(|| {
                                            tr("未嵌入（默认 sRGB）", "None (sRGB)").into()
                                        }),
                                ),
                                (
                                    tr("解码耗时", "Decode Time").into(),
                                    img_meta
                                        .map(|m| format!("{:.2} ms", m.decode_ms))
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    tr("帧数", "Frames").into(),
                                    img_meta
                                        .map(|m| {
                                            if m.is_animated {
                                                if m.frames_truncated {
                                                    if is_en() {
                                                        format!(
                                                            "{} frames (animated · capped by memory)",
                                                            m.frame_count
                                                        )
                                                    } else {
                                                        format!(
                                                            "{} 帧（动图 · 已达内存上限截断）",
                                                            m.frame_count
                                                        )
                                                    }
                                                } else if is_en() {
                                                    format!("{} frames (animated)", m.frame_count)
                                                } else {
                                                    format!("{} 帧（动图）", m.frame_count)
                                                }
                                            } else {
                                                tr("1 帧", "1 frame").into()
                                            }
                                        })
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    tr("修改时间", "Modified").into(),
                                    img_meta
                                        .map(|m| m.modified_text.clone())
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    tr("同名 RAW", "Paired RAW").into(),
                                    e.companion_raw
                                        .as_ref()
                                        .and_then(|r| r.file_name())
                                        .map(|n| {
                                            format!(
                                                "{} ({})",
                                                n.to_string_lossy(),
                                                if this.config.pair_raw_jpg {
                                                    tr("联动中", "Paired")
                                                } else {
                                                    tr("未联动", "Unpaired")
                                                }
                                            )
                                        })
                                        .unwrap_or_else(|| tr("无", "None").into()),
                                ),
                                (
                                    tr("LRU 缓存", "LRU Cache").into(),
                                    if is_en() {
                                        format!(
                                            "{} items · {:.1} MB",
                                            this.cache.cached_count(),
                                            this.cache.cache_usage_mb()
                                        )
                                    } else {
                                        format!(
                                            "{} 张 · {:.1} MB",
                                            this.cache.cached_count(),
                                            this.cache.cache_usage_mb()
                                        )
                                    },
                                ),
                            ],
                        ))
                    })
                    .when_some(img_meta.filter(|m| !m.exif.is_empty()), |el, m| {
                        el.child(section_block_refs(
                            tr("EXIF 拍摄参数", "EXIF Metadata"),
                            p.accent,
                            p,
                            &m.exif,
                        ))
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
    let note_text = quality_note.unwrap_or_else(|| {
        tr("曝光与锐度看起来正常", "Exposure and sharpness look good").to_string()
    });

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
                        .child(tr("RGB / 亮度直方图", "RGB / Luma Histogram")),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_dim)
                        .child(tr("暗 ← → 亮", "Dark ← → Bright")),
                ),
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
                    tr("曝光预警", "Exposure"),
                    tr(
                        "红=高光过曝，蓝=暗部死黑（仅预览，不改原图）",
                        "Red = blown highlights, Blue = crushed shadows (preview only)",
                    ),
                    exp_on,
                    rgb(0xef4444),
                    Box::new(cx.listener(|t, _, w, cx| t.toggle_diag_exposure(w, cx))),
                ))
                .child(chip(
                    "insp-diag-peak",
                    tr("对焦峰值", "Focus Peaking"),
                    tr(
                        "绿边=清晰合焦边缘（快速判断有没有拍虚）",
                        "Green edges = sharp in-focus areas",
                    ),
                    peak_on,
                    rgb(0x22c55e),
                    Box::new(cx.listener(|t, _, w, cx| t.toggle_diag_focus_peaking(w, cx))),
                ))
                .child(chip(
                    "insp-diag-shd",
                    tr("暗部提亮", "Shadow Boost"),
                    tr(
                        "临时提亮暗部看细节与噪点（不改原图）",
                        "Temporarily lift shadows to inspect detail & noise (preview only)",
                    ),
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

fn render_lut_section(
    this: &LumeView,
    is_video: bool,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let active_lut = this.active_lut.clone();
    let lut_on = this.lut_enabled;
    let split_on = this.lut_split_compare;
    let strength_pct = (this.lut_strength * 100.0).round() as i32;
    let active_preset = active_lut.as_ref().and_then(|l| l.preset);
    let mpv_lut_active = is_video
        && this
            .active_video
            .as_ref()
            .is_some_and(|v| v.image_lut_active());
    let is_mpv = is_video && this.is_active_mpv();

    let status_badge = if let Some(lut) = &active_lut {
        if is_video {
            if mpv_lut_active {
                tr("libmpv 生效中", "libmpv Live").to_string()
            } else if !lut_on {
                tr("已暂停", "Bypassed").to_string()
            } else {
                tr("未激活", "Inactive").to_string()
            }
        } else if !lut_on {
            tr("原图对比", "Original").to_string()
        } else if split_on {
            format!("{}% · {}", strength_pct, tr("分屏", "Split"))
        } else {
            format!("{}³ · {}%", lut.size, strength_pct)
        }
    } else {
        tr("未加载", "None").to_string()
    };

    let active_bg = Rgba {
        r: p.accent.r,
        g: p.accent.g,
        b: p.accent.b,
        a: 0.16,
    };

    let custom_luts = this.custom_luts.clone();
    let custom_count = custom_luts.len();
    let is_raw_file = !is_video
        && this
            .current_entry()
            .is_some_and(|e| crate::folder::is_supported_raw(&e.path));
    let raw_is_preview = this
        .active_image
        .as_ref()
        .is_none_or(|d| d.meta.raw_is_preview);
    let raw_decoding = this.raw_sensor_decoding;

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // 0. True RAW Sensor Mode Card (shown when viewing camera RAW files)
        .when(is_raw_file, |el| {
            let badge = if raw_decoding {
                tr("解码中…", "Decoding…")
            } else if !raw_is_preview {
                tr("真 RAW 底片", "True RAW")
            } else {
                tr("机内预览", "Camera Preview")
            };
            el.child(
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
                                    .child(tr("RAW 底片源", "RAW Source")),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(if !raw_is_preview || raw_decoding {
                                        p.accent
                                    } else {
                                        p.text_dim
                                    })
                                    .child(badge),
                            ),
                    )
                    .child(
                        div()
                            .p(px(10.0))
                            .rounded(px(10.0))
                            .bg(p.glass_control)
                            .border_1()
                            .border_color(if !raw_is_preview {
                                p.accent
                            } else {
                                p.glass_border_outer
                            })
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("insp-raw-sensor-toggle")
                                    .h(px(28.0))
                                    .px(px(10.0))
                                    .rounded(px(6.0))
                                    .bg(if !raw_is_preview {
                                        active_bg
                                    } else {
                                        p.surface
                                    })
                                    .border_1()
                                    .border_color(if !raw_is_preview {
                                        p.accent
                                    } else {
                                        p.border
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if !raw_is_preview {
                                        p.accent
                                    } else {
                                        p.text
                                    })
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        s.bg(if !raw_is_preview {
                                            active_bg
                                        } else {
                                            p.surface_hover
                                        })
                                    })
                                    .on_click(cx.listener(|t, _, w, cx| {
                                        cx.stop_propagation();
                                        t.toggle_raw_sensor_mode(w, cx);
                                    }))
                                    .child(if raw_decoding {
                                        tr("正在解码真 RAW 传感器数据…", "Decoding Sensor RAW…")
                                    } else if raw_is_preview {
                                        tr(
                                            "还原真 RAW 底片（去除机内风格）",
                                            "Decode True RAW (Strip Camera Look)",
                                        )
                                    } else {
                                        tr("切回机内预览（对比）", "Switch to Camera Preview")
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(p.text_dim)
                                    .child(if raw_is_preview {
                                        tr(
                                            "当前为相机内嵌 JPEG（已含机内风格）；点击上方按钮可解拜耳还原纯净底片后再套 LUT 与全分辨率导出。",
                                            "Currently showing camera JPEG preview. Decode sensor RAW above to strip in-camera style before LUT grading & full-res export.",
                                        )
                                    } else {
                                        tr(
                                            "已使用纯 Rust 真 RAW 传感器解码（无烘焙机内风格）；另存副本时将按原生传感器全分辨率套用当前 LUT 导出。",
                                            "Pure-Rust sensor RAW active (no baked camera look). Saving a copy exports at full native sensor resolution with your LUT.",
                                        )
                                    }),
                            ),
                    ),
            )
        })
        // 1. Active LUT Status & Controls Card
        .child(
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
                                .child(tr("当前滤镜", "Active Filter")),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(if active_lut.is_some() && lut_on {
                                    p.accent
                                } else {
                                    p.text_dim
                                })
                                .child(status_badge),
                        ),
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
                        .gap(px(8.0))
                        .when(active_lut.is_none(), |el| {
                            el.child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(p.text_dim)
                                    .child(tr(
                                        "尚未套用滤镜，可在下方上传 .cube / Hald 或直接点选内置预设。",
                                        "No LUT active. Upload .cube / Hald below or pick a built-in preset.",
                                    )),
                            )
                        })
                        .when_some(active_lut.clone(), |el, lut| {
                            let lut_title = format!("{} ({}³)", lut.display_name(), lut.size);
                            el.child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(p.text)
                                            .truncate()
                                            .child(lut_title),
                                    )
                                    .child(
                                        div()
                                            .id("insp-lut-clear")
                                            .h(px(22.0))
                                            .px(px(8.0))
                                            .rounded(px(5.0))
                                            .bg(p.surface)
                                            .border_1()
                                            .border_color(p.border)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(10.5))
                                            .text_color(p.text_muted)
                                            .cursor_pointer()
                                            .hover(move |s| {
                                                s.bg(p.surface_hover).text_color(p.text)
                                            })
                                            .on_click(cx.listener(|t, _, w, cx| {
                                                cx.stop_propagation();
                                                t.clear_lut(w, cx);
                                            }))
                                            .child(tr("清除", "Clear")),
                                    ),
                            )
                            .child(
                                // Enable / Split Compare toggle row
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .id("insp-lut-toggle")
                                            .flex_1()
                                            .h(px(24.0))
                                            .px(px(6.0))
                                            .rounded(px(5.0))
                                            .bg(if lut_on { active_bg } else { p.surface })
                                            .border_1()
                                            .border_color(if lut_on {
                                                p.accent
                                            } else {
                                                p.border
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(11.0))
                                            .text_color(if lut_on {
                                                p.accent
                                            } else {
                                                p.text_muted
                                            })
                                            .cursor_pointer()
                                            .hover(move |s| {
                                                s.bg(if lut_on {
                                                    active_bg
                                                } else {
                                                    p.surface_hover
                                                })
                                            })
                                            .on_click(cx.listener(|t, _, w, cx| {
                                                cx.stop_propagation();
                                                t.toggle_lut_enabled(w, cx);
                                            }))
                                            .child(if lut_on {
                                                tr("滤镜开启", "LUT On")
                                            } else {
                                                tr("原图对比", "Original")
                                            }),
                                    )
                                    .when(!is_video, |el| {
                                        el.child(
                                            div()
                                                .id("insp-lut-split")
                                                .flex_1()
                                                .h(px(24.0))
                                                .px(px(6.0))
                                                .rounded(px(5.0))
                                                .bg(if split_on { active_bg } else { p.surface })
                                                .border_1()
                                                .border_color(if split_on {
                                                    p.accent
                                                } else {
                                                    p.border
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(11.0))
                                                .text_color(if split_on {
                                                    p.accent
                                                } else {
                                                    p.text_muted
                                                })
                                                .cursor_pointer()
                                                .hover(move |s| {
                                                    s.bg(if split_on {
                                                        active_bg
                                                    } else {
                                                        p.surface_hover
                                                    })
                                                })
                                                .on_click(cx.listener(|t, _, w, cx| {
                                                    cx.stop_propagation();
                                                    t.toggle_lut_split_compare(w, cx);
                                                }))
                                                .child(tr("分屏对比", "Split 50/50")),
                                        )
                                    }),
                            )
                            .when(!is_video, |el| {
                                let steps: [(i32, &'static str); 4] =
                                    [(25, "25%"), (50, "50%"), (75, "75%"), (100, "100%")];
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(p.text_dim)
                                                        .child(tr("滤镜强度", "Intensity")),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(p.text)
                                                        .child(format!("{strength_pct}%")),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .gap(px(4.0))
                                                .child(
                                                    div()
                                                        .id("insp-lut-minus")
                                                        .w(px(24.0))
                                                        .h(px(22.0))
                                                        .rounded(px(4.0))
                                                        .bg(p.surface)
                                                        .border_1()
                                                        .border_color(p.border)
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_size(px(11.0))
                                                        .text_color(p.text_muted)
                                                        .cursor_pointer()
                                                        .hover(move |s| s.bg(p.surface_hover))
                                                        .on_click(cx.listener(|t, _, w, cx| {
                                                            cx.stop_propagation();
                                                            t.set_lut_strength(
                                                                t.lut_strength - 0.1,
                                                                w,
                                                                cx,
                                                            );
                                                        }))
                                                        .child("−"),
                                                )
                                                .children(steps.into_iter().map(|(pct, lbl)| {
                                                    let is_sel = strength_pct == pct;
                                                    div()
                                                        .id(("insp-lut-pct", pct as usize))
                                                        .flex_1()
                                                        .h(px(22.0))
                                                        .rounded(px(4.0))
                                                        .bg(if is_sel {
                                                            active_bg
                                                        } else {
                                                            p.surface
                                                        })
                                                        .border_1()
                                                        .border_color(if is_sel {
                                                            p.accent
                                                        } else {
                                                            p.border
                                                        })
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_size(px(10.5))
                                                        .text_color(if is_sel {
                                                            p.accent
                                                        } else {
                                                            p.text_muted
                                                        })
                                                        .cursor_pointer()
                                                        .hover(move |s| {
                                                            s.bg(if is_sel {
                                                                active_bg
                                                            } else {
                                                                p.surface_hover
                                                            })
                                                        })
                                                        .on_click(cx.listener(
                                                            move |t, _, w, cx| {
                                                                cx.stop_propagation();
                                                                t.set_lut_strength(
                                                                    pct as f32 / 100.0,
                                                                    w,
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                        .child(lbl)
                                                }))
                                                .child(
                                                    div()
                                                        .id("insp-lut-plus")
                                                        .w(px(24.0))
                                                        .h(px(22.0))
                                                        .rounded(px(4.0))
                                                        .bg(p.surface)
                                                        .border_1()
                                                        .border_color(p.border)
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_size(px(11.0))
                                                        .text_color(p.text_muted)
                                                        .cursor_pointer()
                                                        .hover(move |s| s.bg(p.surface_hover))
                                                        .on_click(cx.listener(|t, _, w, cx| {
                                                            cx.stop_propagation();
                                                            t.set_lut_strength(
                                                                t.lut_strength + 0.1,
                                                                w,
                                                                cx,
                                                            );
                                                        }))
                                                        .child("+"),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("insp-lut-export")
                                        .h(px(26.0))
                                        .px(px(8.0))
                                        .rounded(px(6.0))
                                        .bg(active_bg)
                                        .border_1()
                                        .border_color(p.accent)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.accent)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(p.surface_hover))
                                        .tooltip(icons::build_tooltip(
                                            tr(
                                                "按原图完整分辨率应用当前 LUT 并另存副本（绝不覆盖原图/RAW）",
                                                "Apply current LUT at full native resolution and save as a new copy (never overwrites original/RAW)",
                                            ),
                                            p.panel_bg,
                                            p.border,
                                            p.text,
                                        ))
                                        .on_click(cx.listener(|t, _, w, cx| {
                                            cx.stop_propagation();
                                            t.save_as_dialog(w, cx);
                                        }))
                                        .child(tr("另存滤镜副本…", "Save Filtered Copy…")),
                                )
                            })
                            .when(is_video, |el| {
                                let note = if !is_mpv {
                                    tr(
                                        "视频实时 LUT 预览需使用 libmpv 引擎",
                                        "Live video LUT preview requires libmpv engine",
                                    )
                                } else if mpv_lut_active {
                                    tr(
                                        "已通过 libmpv --image-lut 实时作用于视频画面",
                                        "Active on live video via libmpv --image-lut",
                                    )
                                } else {
                                    tr("视频 LUT 预览已暂停", "Video LUT preview paused")
                                };
                                el.child(
                                    div().text_size(px(10.5)).text_color(p.text_dim).child(note),
                                )
                            })
                        }),
                ),
        )
        // 2. Uploaded / Custom LUT Library Section
        .child(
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
                                .child(tr("我的 LUT", "My LUTs")),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(p.text_dim)
                                .child(if is_en() {
                                    format!("{custom_count} uploaded")
                                } else {
                                    format!("已上传 {custom_count} 个")
                                }),
                        ),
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
                        .child(
                            div()
                                .id("insp-lut-load")
                                .h(px(28.0))
                                .px(px(10.0))
                                .rounded(px(6.0))
                                .bg(p.surface)
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover))
                                .tooltip(icons::build_tooltip(
                                    tr(
                                        "上传一个或多个 Adobe .cube / Hald CLUT PNG 文件到此面板，随后点击套用",
                                        "Upload one or more Adobe .cube / Hald CLUT PNG files to this panel and click to apply",
                                    ),
                                    p.panel_bg,
                                    p.border,
                                    p.text,
                                ))
                                .on_click(cx.listener(|t, _, w, cx| {
                                    cx.stop_propagation();
                                    t.open_lut_dialog(w, cx);
                                }))
                                .child(tr("+ 上传 .cube / Hald LUT…", "+ Upload .cube / Hald LUT…")),
                        )
                        .when(custom_luts.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(p.text_dim)
                                    .child(tr(
                                        "支持多选上传，上传后保留在此列表中随时点击套用。",
                                        "Multi-select supported. Uploaded LUTs stay here for one-click apply.",
                                    )),
                            )
                        })
                        .children(custom_luts.into_iter().enumerate().map(|(idx, lut)| {
                            let is_active = active_lut
                                .as_ref()
                                .is_some_and(|cur| std::sync::Arc::ptr_eq(cur, &lut));
                            let name = lut.display_name();
                            let size_lbl = format!("{}³", lut.size);
                            div()
                                .id(("insp-custom-lut-row", idx))
                                .h(px(26.0))
                                .px(px(7.0))
                                .rounded(px(5.0))
                                .bg(if is_active { active_bg } else { p.surface })
                                .border_1()
                                .border_color(if is_active { p.accent } else { p.border })
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .cursor_pointer()
                                .hover(move |s| {
                                    s.bg(if is_active {
                                        active_bg
                                    } else {
                                        p.surface_hover
                                    })
                                })
                                .on_click(cx.listener(move |t, _, w, cx| {
                                    cx.stop_propagation();
                                    t.apply_custom_lut(idx, w, cx);
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .text_size(px(11.0))
                                        .text_color(if is_active { p.accent } else { p.text })
                                        .truncate()
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(p.text_dim)
                                        .child(size_lbl),
                                )
                                .child(
                                    div()
                                        .id(("insp-custom-lut-del", idx))
                                        .px(px(4.0))
                                        .rounded(px(4.0))
                                        .text_size(px(11.0))
                                        .text_color(p.text_dim)
                                        .cursor_pointer()
                                        .hover(move |s| {
                                            s.bg(p.glass_control_hover).text_color(p.text)
                                        })
                                        .on_click(cx.listener(move |t, _, w, cx| {
                                            cx.stop_propagation();
                                            t.remove_custom_lut(idx, w, cx);
                                        }))
                                        .child("×"),
                                )
                        })),
                ),
        )
        // 3. Categorized Built-in Presets Section
        .child(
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
                                .child(tr("内置品牌与胶片预设", "Built-in Brand & Film Presets")),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(p.text_dim)
                                .child(tr("27 套", "27 presets")),
                        ),
                )
                .child({
                    let current_cat = this.lut_preset_category;
                    let active_cat = active_preset.map(|pr| pr.category());
                    let cat_presets = current_cat.presets();
                    div()
                        .p(px(10.0))
                        .rounded(px(10.0))
                        .bg(p.glass_control)
                        .border_1()
                        .border_color(p.glass_border_outer)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            // Category tabs: Sony / Fuji / Nikon / Canon / Film
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(3.0))
                                .children(crate::lut::LutCategory::ALL.into_iter().map(|cat| {
                                    let is_cur = cat == current_cat;
                                    let has_active = active_cat == Some(cat);
                                    div()
                                        .id(("insp-lut-cat", cat as usize))
                                        .flex_1()
                                        .h(px(23.0))
                                        .px(px(2.0))
                                        .rounded(px(5.0))
                                        .bg(if is_cur { active_bg } else { p.surface })
                                        .border_1()
                                        .border_color(if is_cur || has_active {
                                            p.accent
                                        } else {
                                            p.border
                                        })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(10.5))
                                        .font_weight(if is_cur {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(if is_cur || has_active {
                                            p.accent
                                        } else {
                                            p.text_muted
                                        })
                                        .cursor_pointer()
                                        .hover(move |s| {
                                            s.bg(if is_cur { active_bg } else { p.surface_hover })
                                        })
                                        .on_click(cx.listener(move |t, _, _, cx| {
                                            cx.stop_propagation();
                                            t.lut_preset_category = cat;
                                            cx.notify();
                                        }))
                                        .child(cat.label())
                                })),
                        )
                        .children(cat_presets.chunks(2).map(|row| {
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(5.0))
                                .children(row.iter().copied().map(|preset| {
                                    let selected = active_preset == Some(preset);
                                    div()
                                        .id(("insp-lut-preset", preset as usize))
                                        .flex_1()
                                        .h(px(26.0))
                                        .px(px(6.0))
                                        .rounded(px(5.0))
                                        .bg(if selected { active_bg } else { p.surface })
                                        .border_1()
                                        .border_color(if selected { p.accent } else { p.border })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(10.5))
                                        .text_color(if selected { p.accent } else { p.text_muted })
                                        .cursor_pointer()
                                        .hover(move |s| {
                                            s.bg(if selected {
                                                active_bg
                                            } else {
                                                p.surface_hover
                                            })
                                        })
                                        .tooltip(icons::build_tooltip(
                                            preset.tooltip(),
                                            p.panel_bg,
                                            p.border,
                                            p.text,
                                        ))
                                        .on_click(cx.listener(move |t, _, w, cx| {
                                            cx.stop_propagation();
                                            t.apply_lut_preset(preset, w, cx);
                                        }))
                                        .child(preset.label())
                                }))
                        }))
                }),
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
