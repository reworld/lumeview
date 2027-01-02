use super::*;

pub(super) fn render_viewport_canvas(
    this: &mut LumeView,
    compact_mode: bool,
    upgrading_bottom: f32,
    diag_quality_note: Option<String>,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let displayed = this.displayed_canvas_image();
    let has_displayed = displayed.is_some();
    let displayed_is_preview = displayed.as_ref().is_some_and(|(_, _, _, p)| *p);
    let frame_idx = this.current_frame;
    let grayscale = this.grayscale;
    let is_video = this.is_active_video();
    let is_mpv = this.is_active_mpv();
    let has_alpha = !is_video
        && !displayed_is_preview
        && this.active_image.as_ref().is_some_and(|i| i.meta.has_alpha);
    let checker_mode = this.config.checker;
    let mut viewport = this.viewport;
    if displayed_is_preview && matches!(viewport.mode, ZoomMode::ActualSize | ZoomMode::Manual) {
        viewport.mode = ZoomMode::FitWindow;
    }
    let device_scale = this.device_scale;
    let padding = this.canvas_padding();
    let loading = (this.loading_active && this.loading_badge_visible)
        || (is_video
            && !is_mpv
            && this.active_video.is_some()
            && !has_displayed
            && this.video_error.is_none());
    let upgrading_full = this.is_upgrading_active_full_res();
    let img_err = this.load_error.clone();
    let vid_err = this.video_error.clone();
    let show_edge_nav = !compact_mode
        && !is_mpv
        && this.entries.len() > 1
        && !this.dragging
        && !this.color_picker_active
        && !this.wb_picker_active;
    let cursor = if this.color_picker_active || this.wb_picker_active {
        CursorStyle::Crosshair
    } else if this.dragging {
        CursorStyle::ClosedHand
    } else if matches!(this.viewport.mode, ZoomMode::AutoFit | ZoomMode::FitWindow) {
        CursorStyle::Arrow
    } else {
        CursorStyle::OpenHand
    };
    let displayed_dims = displayed.as_ref().map(|(_, w, h, _)| (*w, *h));
    let entity = cx.entity().clone();
    let loading_text = if is_video {
        tr("正在启动视频解码…", "Starting video decoder…")
    } else {
        tr("正在高速解码…", "Decoding…")
    };

    div()
        .id("viewer-canvas-wrap")
        .size_full()
        .relative()
        .overflow_hidden()
        .cursor(cursor)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(LumeView::handle_canvas_mouse_down),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|t, e: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if t.wb_picker_active {
                    t.wb_picker_active = false;
                    t.show_toast(tr("白平衡吸管已关闭", "WB Eyedropper: Off"), cx);
                    cx.notify();
                    return;
                }
                t.open_context_menu((f32::from(e.position.x), f32::from(e.position.y)), cx);
            }),
        )
        .on_mouse_move(cx.listener(LumeView::handle_canvas_mouse_move))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(LumeView::handle_canvas_mouse_up),
        )
        .on_scroll(cx.listener(LumeView::handle_canvas_scroll))
        .child(
            canvas(
                move |bounds, window, cx| {
                    entity.update(cx, |this, cx| {
                        let new_size =
                            (f32::from(bounds.size.width), f32::from(bounds.size.height));
                        let new_rect = displayed_dims.map(|(w, h)| {
                            viewport.compute_rect(
                                new_size.0,
                                new_size.1,
                                w,
                                h,
                                device_scale,
                                padding,
                            )
                        });
                        if this.viewport_origin != bounds.origin {
                            this.viewport_origin = bounds.origin;
                        }
                        if this.viewport_size != new_size {
                            this.viewport_size = new_size;
                        }
                        if let Some(rect) = new_rect {
                            this.last_rect = rect;
                        }
                        this.maybe_upgrade_active_to_full_res(window, cx);
                        if this.is_active_mpv() {
                            let show_bar = !this.compare_active && this.active_video.is_some();
                            this.sync_active_mpv_bounds(compact_mode, show_bar);
                        }
                    });
                    bounds
                },
                move |bounds, _state, window, _cx| {
                    let Some((render_img, img_w, img_h, _is_preview)) = displayed else {
                        return;
                    };
                    let vw = f32::from(bounds.size.width);
                    let vh = f32::from(bounds.size.height);
                    let (rx, ry, rw, rh, _scale) =
                        viewport.compute_rect(vw, vh, img_w, img_h, device_scale, padding);
                    let image_bounds = Bounds {
                        origin: point(bounds.origin.x + px(rx), bounds.origin.y + px(ry)),
                        size: size(px(rw), px(rh)),
                    };

                    // Paint 2-quad GPU checkerboard only inside the visible region of transparent images.
                    let vis = bounds.intersect(&image_bounds);
                    if vis.size.width > Pixels::ZERO && vis.size.height > Pixels::ZERO {
                        if has_alpha && checker_mode != CheckerMode::None {
                            paint_checkerboard_gpu(
                                vis,
                                p.checker_a,
                                p.checker_b,
                                Corners::default(),
                                device_scale,
                                window,
                            );
                        }
                        let safe_frame = frame_idx.min(render_img.frame_count().saturating_sub(1));
                        let _ = window.paint_image(
                            bounds,
                            image_bounds,
                            Corners::default(),
                            render_img,
                            safe_frame,
                            grayscale,
                        );
                        window.paint_quad(outline(vis, p.glass_border_outer, BorderStyle::Solid));
                    }
                },
            )
            .size_full(),
        )
        .when(!is_video && !this.compare_active && this.wb_picker_active, |el| {
            el.child(
                div()
                    .absolute()
                    .top(px(12.0))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded(px(999.0))
                            .bg(p.panel_bg)
                            .border_1()
                            .border_color(p.accent)
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.accent)
                            .child(tr(
                                "白平衡吸管：点击画面中性灰/白点校色 · Esc / 右键取消",
                                "WB Eyedropper: Click neutral gray/white point · Esc / Right-click to cancel",
                            )),
                    ),
            )
        })
        .when(
            !is_video
                && !this.compare_active
                && !this.wb_picker_active
                && this.has_any_grading_or_lut()
                && !this.lut_enabled,
            |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(12.0))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(999.0))
                                .bg(p.panel_bg)
                                .border_1()
                                .border_color(p.border)
                                .text_size(px(11.0))
                                .text_color(p.text_muted)
                                .child(tr(
                                    "原图对比（按 \\ 恢复调色预览）",
                                    "Before (Original) · Press \\ to restore grading",
                                )),
                        ),
                )
            },
        )
        .when(
            !is_video
                && !this.compare_active
                && (this.diag.is_any() || this.is_lut_effect_active()),
            |el| {
                let mut tags: Vec<String> = Vec::new();
                if this.is_lut_effect_active()
                    && let Some(lut) = &this.active_lut
                {
                    let pct = (this.lut_strength * 100.0).round() as i32;
                    if this.lut_split_compare {
                        tags.push(format!(
                            "LUT: {} ({pct}% · {})",
                            lut.display_name(),
                            tr("分屏", "Split")
                        ));
                    } else {
                        tags.push(format!("LUT: {} ({pct}%)", lut.display_name()));
                    }
                }
                if this.diag.exposure_warning {
                    tags.push(tr("曝光预警", "Exposure").to_string());
                }
                if this.diag.focus_peaking {
                    tags.push(tr("对焦峰值", "Focus Peaking").to_string());
                }
                if this.diag.shadow_boost {
                    tags.push(tr("暗部提亮", "Shadow Boost").to_string());
                }
                let text = if this.diag.is_any() {
                    let summary = diag_quality_note.as_deref().unwrap_or_else(|| {
                        tr("曝光与锐度看起来正常", "Exposure and sharpness look good")
                    });
                    format!("{} · {}", tags.join(" / "), summary)
                } else {
                    tags.join(" / ")
                };
                el.child(
                    div().absolute().top(px(12.0)).left(px(16.0)).child(
                        glass_panel_surface(div(), p, liquid_glass, 999.0, false, true)
                            .relative()
                            .px(px(11.0))
                            .py(px(5.0))
                            .text_xs()
                            .text_color(p.text)
                            .child(glass_highlight_strip(p, liquid_glass))
                            .child(text),
                    ),
                )
            },
        )
        .when(loading && !has_displayed, |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        glass_panel_surface(div(), p, liquid_glass, 999.0, false, true)
                            .relative()
                            .px(px(16.0))
                            .py(px(8.0))
                            .text_xs()
                            .text_color(p.text_muted)
                            .child(glass_highlight_strip(p, liquid_glass))
                            .child(loading_text),
                    ),
            )
        })
        .when(upgrading_full, |el| {
            el.child(
                div()
                    .absolute()
                    .right(px(14.0))
                    .bottom(px(upgrading_bottom))
                    .child(
                        glass_panel_surface(div(), p, liquid_glass, 999.0, false, true)
                            .relative()
                            .px(px(10.0))
                            .py(px(4.0))
                            .text_size(px(11.0))
                            .text_color(p.text_muted)
                            .child(glass_highlight_strip(p, liquid_glass))
                            .child(tr("原图细节加载中…", "Loading full resolution…")),
                    ),
            )
        })
        .when_some(vid_err, |el, msg| {
            let missing_engine = is_missing_video_engine_error(&msg);
            let direct_install = if missing_engine {
                if this.mpv_dll_path.is_none() {
                    Some(ComponentKind::Mpv)
                } else if this.video_tools.is_none() {
                    Some(ComponentKind::Ffmpeg)
                } else {
                    None
                }
            } else {
                None
            };
            let transfer_busy = this.active_transfer_label.is_some();
            let direct_btn_label = match direct_install {
                Some(ComponentKind::Mpv) => {
                    if this.active_transfer_component == Some(ComponentKind::Mpv) {
                        tr("正在安装 libmpv…", "Installing libmpv…")
                    } else {
                        tr("一键安装 libmpv（~29 MB）", "Install libmpv (~29 MB)")
                    }
                }
                Some(ComponentKind::Ffmpeg) => {
                    if this.active_transfer_component == Some(ComponentKind::Ffmpeg) {
                        tr("正在安装 FFmpeg…", "Installing FFmpeg…")
                    } else {
                        tr("一键安装 FFmpeg（~82 MB）", "Install FFmpeg (~82 MB)")
                    }
                }
                Some(ComponentKind::YtDlp) => {
                    if this.active_transfer_component == Some(ComponentKind::YtDlp) {
                        tr("正在安装 yt-dlp…", "Installing yt-dlp…")
                    } else {
                        tr("一键安装 yt-dlp（~17 MB）", "Install yt-dlp (~17 MB)")
                    }
                }
                None => "",
            };
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(20.0))
                    .child(
                        glass_panel_surface(div(), p, liquid_glass, 16.0, false, true)
                            .relative()
                            .max_w(px(500.0))
                            .p(px(22.0))
                            .border_color(if missing_engine {
                                p.warning
                            } else {
                                p.danger_hover
                            })
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(glass_highlight_strip(p, liquid_glass))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .h(px(18.0))
                                            .rounded(px(999.0))
                                            .bg(p.badge_video)
                                            .flex()
                                            .items_center()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(badge_fg(p.badge_video))
                                            .child("VID"),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if missing_engine {
                                                p.warning
                                            } else {
                                                p.danger_hover
                                            })
                                            .child(if missing_engine {
                                                tr("未检测到视频播放组件", "Video engine not found")
                                            } else {
                                                tr("视频加载失败", "Failed to load video")
                                            }),
                                    ),
                            )
                            .child(div().text_xs().text_color(p.text_muted).child(msg))
                            .when_some(
                                direct_install.and_then(|kind| {
                                    render_component_inline_progress(this, kind, p)
                                }),
                                |el, bar| {
                                    el.child(div().rounded(px(8.0)).overflow_hidden().child(bar))
                                },
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap(px(8.0))
                                    .pt(px(4.0))
                                    .when_some(direct_install, |el, kind| {
                                        el.child(
                                            div()
                                                .id("vid-err-install-direct")
                                                .h(px(28.0))
                                                .px(px(12.0))
                                                .rounded(px(6.0))
                                                .bg(if transfer_busy {
                                                    p.surface
                                                } else {
                                                    p.accent
                                                })
                                                .text_color(if transfer_busy {
                                                    p.text_dim
                                                } else {
                                                    p.accent_text
                                                })
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .flex()
                                                .items_center()
                                                .when(!transfer_busy, |b| {
                                                    b.cursor_pointer().on_click(cx.listener(
                                                        move |t, _, w, cx| {
                                                            t.start_component_install(kind, w, cx);
                                                        },
                                                    ))
                                                })
                                                .child(direct_btn_label),
                                        )
                                    })
                                    .when(missing_engine, |el| {
                                        el.child(glass_pill_btn(
                                            "vid-err-install",
                                            tr("前往设置安装组件", "Open Video Settings"),
                                            false,
                                            true,
                                            p,
                                            liquid_glass,
                                            cx.listener(|t, _, _, cx| {
                                                t.open_settings_tab(
                                                    SettingsTab::VideoComponents,
                                                    cx,
                                                );
                                            }),
                                        ))
                                    })
                                    .child(glass_pill_btn(
                                        "vid-err-open",
                                        tr("打开其他文件", "Open Another File"),
                                        false,
                                        true,
                                        p,
                                        liquid_glass,
                                        cx.listener(|t, _, w, cx| t.open_file_dialog(w, cx)),
                                    ))
                                    .child(glass_pill_btn(
                                        "vid-err-next",
                                        tr("下一项 ›", "Next ›"),
                                        false,
                                        this.entries.len() > 1,
                                        p,
                                        liquid_glass,
                                        cx.listener(|t, _, w, cx| t.navigate(1, w, cx)),
                                    )),
                            ),
                    ),
            )
        })
        .when_some(img_err.filter(|_| !is_video), |el, msg| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(20.0))
                    .child(
                        glass_panel_surface(div(), p, liquid_glass, 14.0, false, true)
                            .relative()
                            .max_w(px(460.0))
                            .p(px(20.0))
                            .border_color(p.danger_hover)
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(glass_highlight_strip(p, liquid_glass))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.danger_hover)
                                    .child(tr("图片加载失败", "Failed to load image")),
                            )
                            .child(div().text_xs().text_color(p.text_muted).child(msg)),
                    ),
            )
        })
        // Desktop subtle edge hover arrows (‹ / ›) for effortless one-handed mouse navigation.
        .when(show_edge_nav, |el| {
            let prev_prog = this.icon_anim_progress("canvas-edge-prev");
            let next_prog = this.icon_anim_progress("canvas-edge-next");
            el.child(
                div()
                    .id("canvas-edge-prev")
                    .group("edge-prev")
                    .absolute()
                    .left_0()
                    .top(px(64.0))
                    .bottom(px(64.0))
                    .w(px(52.0))
                    .flex()
                    .items_center()
                    .justify_start()
                    .pl(px(8.0))
                    .cursor_pointer()
                    .occlude()
                    .on_hover(cx.listener(|t, hovered, w, cx| {
                        if *hovered {
                            t.trigger_icon_anim("canvas-edge-prev", w, cx);
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|t, e: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            t.open_context_menu(
                                (f32::from(e.position.x), f32::from(e.position.y)),
                                cx,
                            );
                        }),
                    )
                    .on_click(cx.listener(|t, _, w, cx| {
                        cx.stop_propagation();
                        t.navigate(-1, w, cx);
                    }))
                    .child(
                        div()
                            .w(px(34.0))
                            .h(px(56.0))
                            .rounded(px(10.0))
                            .bg(rgba(0x0f172ac8))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(0.0)
                            .group_hover("edge-prev", |s| s.opacity(1.0))
                            .child(icons::icon_animated(
                                icons::CHEVRON_LEFT,
                                18.0,
                                rgb(0xffffff),
                                icons::IconMotion::NudgeLeft,
                                prev_prog,
                            )),
                    ),
            )
            .child(
                div()
                    .id("canvas-edge-next")
                    .group("edge-next")
                    .absolute()
                    .right_0()
                    .top(px(64.0))
                    .bottom(px(64.0))
                    .w(px(52.0))
                    .flex()
                    .items_center()
                    .justify_end()
                    .pr(px(8.0))
                    .cursor_pointer()
                    .occlude()
                    .on_hover(cx.listener(|t, hovered, w, cx| {
                        if *hovered {
                            t.trigger_icon_anim("canvas-edge-next", w, cx);
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|t, e: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            t.open_context_menu(
                                (f32::from(e.position.x), f32::from(e.position.y)),
                                cx,
                            );
                        }),
                    )
                    .on_click(cx.listener(|t, _, w, cx| {
                        cx.stop_propagation();
                        t.navigate(1, w, cx);
                    }))
                    .child(
                        div()
                            .w(px(34.0))
                            .h(px(56.0))
                            .rounded(px(10.0))
                            .bg(rgba(0x0f172ac8))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(0.0)
                            .group_hover("edge-next", |s| s.opacity(1.0))
                            .child(icons::icon_animated(
                                icons::CHEVRON_RIGHT,
                                18.0,
                                rgb(0xffffff),
                                icons::IconMotion::NudgeRight,
                                next_prog,
                            )),
                    ),
            )
        })
}

/// Minimal-mode bottom floating pill for static images:
/// On desktop it stays unmounted (`0` canvas obstruction) until the cursor enters the bottom
/// `80 px` band, stays locked visible while hovering the pill, and hides smoothly on exit;
/// on narrow touch/phone RDP windows (`compact_mode`) it stays always accessible.
pub(super) fn render_minimal_image_bar(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let can_nav = this.entries.len() > 1;
    let is_actual = matches!(this.viewport.mode, ZoomMode::ActualSize);
    let zoom_label = if matches!(this.viewport.mode, ZoomMode::AutoFit | ZoomMode::FitWindow) {
        tr("适应", "Fit").to_string()
    } else {
        format!("{}%", (this.last_rect.4 * 100.0).round().max(1.0) as u32)
    };

    #[allow(clippy::too_many_arguments)]
    fn mini_icon_btn(
        id: &'static str,
        ico: &'static [u8],
        motion: icons::IconMotion,
        tip: &'static str,
        p: Palette,
        this: &LumeView,
        cx: &mut Context<LumeView>,
        on_click: impl Fn(&mut LumeView, &mut Window, &mut Context<LumeView>) + 'static,
    ) -> impl IntoElement {
        let prog = this.icon_anim_progress(id);
        div()
            .id(id)
            .w(px(28.0))
            .h(px(28.0))
            .rounded(px(999.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .tooltip(icons::build_tooltip(tip, p.panel_bg, p.border, p.text))
            .hover(move |s| s.bg(p.surface_hover))
            .on_hover(cx.listener(move |t, hovered, w, cx| {
                if *hovered {
                    t.trigger_icon_anim(id, w, cx);
                }
            }))
            .on_click(cx.listener(move |t, _, w, cx| {
                cx.stop_propagation();
                on_click(t, w, cx);
            }))
            .child(icons::icon_animated(ico, 14.0, p.text, motion, prog))
    }

    let pill = div()
        .id("minimal-image-pill")
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(999.0))
        .bg(p.panel_bg)
        .border_1()
        .border_color(p.border)
        .shadow(p.elevation_shadow(false))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .occlude()
        .on_hover(cx.listener(|t, hovered, _, cx| t.handle_minimal_pill_hover(*hovered, cx)))
        .on_mouse_move(cx.listener(|t, _, _, _| t.handle_minimal_pill_mouse_move()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(can_nav, |el| {
            el.child(mini_icon_btn(
                "min-prev",
                icons::CHEVRON_LEFT,
                icons::IconMotion::NudgeLeft,
                tr("上一张 (←)", "Previous (←)"),
                p,
                this,
                cx,
                |t, w, cx| t.navigate(-1, w, cx),
            ))
            .child(mini_icon_btn(
                "min-next",
                icons::CHEVRON_RIGHT,
                icons::IconMotion::NudgeRight,
                tr("下一张 (→)", "Next (→)"),
                p,
                this,
                cx,
                |t, w, cx| t.navigate(1, w, cx),
            ))
            .child(div().w(px(1.0)).h(px(14.0)).mx(px(3.0)).bg(p.border))
        })
        .child(mini_icon_btn(
            "min-zoom-out",
            icons::ZOOM_OUT,
            icons::IconMotion::PopDown,
            tr("缩小 (-)", "Zoom out (-)"),
            p,
            this,
            cx,
            |t, _, cx| t.zoom_by(1.0 / 1.25, None, cx),
        ))
        .child(
            div()
                .id("min-zoom-fit")
                .h(px(28.0))
                .min_w(px(46.0))
                .px(px(8.0))
                .rounded(px(999.0))
                .bg(if is_actual {
                    p.surface_active
                } else {
                    rgba(0x00000000)
                })
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(if is_actual { p.accent } else { p.text })
                .cursor_pointer()
                .tooltip(icons::build_tooltip(
                    tr("切换 适应 / 1:1 原始像素", "Toggle Fit / 1:1"),
                    p.panel_bg,
                    p.border,
                    p.text,
                ))
                .hover(move |s| s.bg(p.surface_hover))
                .on_click(cx.listener(|t, _, _, cx| {
                    cx.stop_propagation();
                    t.toggle_fit_actual(None, cx);
                }))
                .child(zoom_label),
        )
        .child(mini_icon_btn(
            "min-zoom-in",
            icons::ZOOM_IN,
            icons::IconMotion::PopUp,
            tr("放大 (+)", "Zoom in (+)"),
            p,
            this,
            cx,
            |t, _, cx| t.zoom_by(1.25, None, cx),
        ))
        .child(div().w(px(1.0)).h(px(14.0)).mx(px(3.0)).bg(p.border))
        .child(mini_icon_btn(
            "min-open-url",
            icons::GLOBE_LINK,
            icons::IconMotion::PopUp,
            tr(
                "打开网络视频链接 (Ctrl+U)",
                "Open Network Video URL (Ctrl+U)",
            ),
            p,
            this,
            cx,
            |t, w, cx| t.open_url_dialog(w, cx),
        ))
        .child(
            div()
                .id("min-open-enhanced")
                .h(px(28.0))
                .px(px(10.0))
                .rounded(px(999.0))
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text_muted)
                .cursor_pointer()
                .tooltip(icons::build_tooltip(
                    tr("切换到专业模式 (E)", "Switch to Pro mode (E)"),
                    p.panel_bg,
                    p.border,
                    p.text,
                ))
                .hover(move |s| s.bg(p.surface_active).text_color(p.accent))
                .on_click(cx.listener(|t, _, w, cx| {
                    cx.stop_propagation();
                    t.set_minimal_mode(false, w, cx);
                }))
                .child(tr("专业", "Pro")),
        );

    div()
        .absolute()
        .bottom(px(12.0))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(pill)
}

/// Floating bottom one-thumb quick control bar shown on narrow/portrait phone Remote Desktop windows.
pub(super) fn render_compact_touch_bar(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let is_fav = this
        .current_entry()
        .is_some_and(|e| this.is_favorite_entry(e));
    let is_actual = matches!(this.viewport.mode, ZoomMode::ActualSize);
    let can_nav = this.entries.len() > 1;
    let is_video = this.is_active_video();

    type ClickHandler = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static>;
    let touch_btn = |id: &'static str,
                     label: &'static str,
                     active: bool,
                     active_bg: Rgba,
                     active_fg: Rgba,
                     on_click: ClickHandler| {
        div()
            .id(id)
            .h(px(34.0))
            .min_w(px(38.0))
            .px(px(10.0))
            .rounded(px(999.0))
            .bg(if active { active_bg } else { p.surface })
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if active { active_fg } else { p.text })
            .cursor_pointer()
            .occlude()
            .hover(move |s| {
                if active {
                    s.bg(active_bg)
                } else {
                    s.bg(p.surface_hover)
                }
            })
            .on_click(move |e, w, cx| {
                cx.stop_propagation();
                on_click(e, w, cx);
            })
            .child(label)
    };

    div()
        .absolute()
        .bottom(px(12.0))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .id("compact-touch-pill")
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(999.0))
                .bg(p.panel_bg)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .when(can_nav, |el| {
                    el.child(touch_btn(
                        "ctb-prev",
                        "‹",
                        false,
                        p.accent,
                        p.accent_text,
                        Box::new(cx.listener(|t, _, w, cx| t.navigate(-1, w, cx))),
                    ))
                })
                .child(touch_btn(
                    "ctb-fav",
                    if is_fav {
                        tr("★ 已藏", "★ Saved")
                    } else {
                        tr("☆ 收藏", "☆ Favorite")
                    },
                    is_fav,
                    rgb(0xf59e0b),
                    rgb(0x111827),
                    Box::new(cx.listener(|t, _, w, cx| t.toggle_favorite_current(w, cx))),
                ))
                .child(touch_btn(
                    "ctb-zoom",
                    if is_actual {
                        tr("适应", "Fit")
                    } else {
                        "1:1"
                    },
                    is_actual,
                    p.surface_active,
                    p.accent,
                    Box::new(cx.listener(|t, _, _, cx| t.toggle_fit_actual(None, cx))),
                ))
                .when(!is_video, |el| {
                    el.child(touch_btn(
                        "ctb-rot",
                        "↻",
                        false,
                        p.surface_active,
                        p.accent,
                        Box::new(cx.listener(|t, _, w, cx| t.rotate_cw(w, cx))),
                    ))
                })
                .child(touch_btn(
                    "ctb-arch",
                    tr("归档", "Archive"),
                    this.show_quick_archive,
                    p.surface_active,
                    p.accent,
                    Box::new(cx.listener(|t, _, _, cx| t.toggle_quick_archive(cx))),
                ))
                .when(can_nav, |el| {
                    el.child(touch_btn(
                        "ctb-next",
                        "›",
                        false,
                        p.accent,
                        p.accent_text,
                        Box::new(cx.listener(|t, _, w, cx| t.navigate(1, w, cx))),
                    ))
                }),
        )
}

pub(super) fn render_anim_controls(
    this: &LumeView,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let Some(img) = &this.active_image else {
        return div().into_any_element();
    };
    let frame_count = img.meta.frame_count.max(1);
    let cur = (this.current_frame + 1).min(frame_count);

    div()
        .absolute()
        .bottom(px(16.0))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            glass_bar_surface(div(), p, liquid_glass, 999.0, false, true)
                .id("anim-control-pill")
                .relative()
                .h(px(40.0))
                .px(px(12.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(glass_highlight_strip(p, liquid_glass))
                .child(glass_icon_btn(
                    "ac-prev",
                    icons::STEP_PREV,
                    icons::IconMotion::NudgeLeft,
                    14.0,
                    tr("上一帧 ([)", "Previous frame ([)"),
                    false,
                    true,
                    p,
                    p.accent,
                    this,
                    cx,
                    |t, _, cx| t.step_frame(-1, cx),
                ))
                .child(glass_icon_btn(
                    "ac-play",
                    if this.anim_playing {
                        icons::PAUSE
                    } else {
                        icons::PLAY
                    },
                    if this.anim_playing {
                        icons::IconMotion::PopDown
                    } else {
                        icons::IconMotion::NudgeRight
                    },
                    14.0,
                    if this.anim_playing {
                        tr("暂停 (Space)", "Pause (Space)")
                    } else {
                        tr("播放 (Space)", "Play (Space)")
                    },
                    this.anim_playing,
                    true,
                    p,
                    p.accent,
                    this,
                    cx,
                    |t, w, cx| t.toggle_animation(w, cx),
                ))
                .child(glass_icon_btn(
                    "ac-next",
                    icons::STEP_NEXT,
                    icons::IconMotion::NudgeRight,
                    14.0,
                    tr("下一帧 (])", "Next frame (])"),
                    false,
                    true,
                    p,
                    p.accent,
                    this,
                    cx,
                    |t, _, cx| t.step_frame(1, cx),
                ))
                .child(
                    div()
                        .pl(px(4.0))
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(if is_en() {
                            format!("Frame {cur}/{frame_count}")
                        } else {
                            format!("帧 {cur}/{frame_count}")
                        }),
                ),
        )
        .into_any_element()
}

pub(super) fn render_empty_folder_state(
    this: &LumeView,
    msg: String,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let dir_name = this
        .current_dir
        .as_deref()
        .map(crate::folder_tree::folder_display_name)
        .unwrap_or_else(|| tr("当前文件夹", "Current folder").to_string());
    let dir_full = this
        .current_dir
        .as_ref()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();

    div()
        .size_full()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .p(px(20.0))
        .child(
            glass_panel_surface(div(), p, liquid_glass, 10.0, false, false)
                .max_w(px(460.0))
                .w_full()
                .p(px(28.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.0))
                .child(folder_glyph(p, false))
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(dir_name),
                )
                .when(!dir_full.is_empty(), |el| {
                    el.child(
                        div()
                            .max_w_full()
                            .text_xs()
                            .text_color(p.text_dim)
                            .truncate()
                            .child(dir_full),
                    )
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_muted)
                        .text_center()
                        .child(msg),
                )
                .child(
                    div()
                        .pt(px(4.0))
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("empty-dir-pick")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(6.0))
                                .bg(p.accent)
                                .text_color(p.accent_text)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_xs()
                                .cursor_pointer()
                                .on_click(cx.listener(|t, _, w, cx| t.open_folder_dialog(w, cx)))
                                .child(tr("打开其他文件夹", "Open Another Folder")),
                        )
                        .when(
                            !this.effective_show_raw()
                                && this.all_entries.iter().any(|e| e.is_raw()),
                            |el| {
                                el.child(glass_pill_btn_accent(
                                    "empty-dir-show-raw",
                                    tr("显示 RAW", "Show RAW"),
                                    true,
                                    true,
                                    p,
                                    p.accent,
                                    liquid_glass,
                                    cx.listener(|t, _, w, cx| {
                                        t.toggle_show_raw(w, cx);
                                    }),
                                ))
                            },
                        )
                        .when(
                            this.ext_filter.is_some()
                                || this.config.media_filter != MediaFilter::All
                                || this.favorites_only,
                            |el| {
                                el.child(glass_pill_btn_accent(
                                    "empty-dir-clear-filter",
                                    tr("重置筛选", "Reset Filters"),
                                    true,
                                    true,
                                    p,
                                    p.accent,
                                    liquid_glass,
                                    cx.listener(|t, _, w, cx| {
                                        t.reset_all_filters(w, cx);
                                    }),
                                ))
                            },
                        )
                        .when(!this.config.show_folder_tree, |el| {
                            el.child(glass_pill_btn(
                                "empty-dir-show-tree",
                                tr("显示目录树 (F)", "Show Folder Tree (F)"),
                                false,
                                true,
                                p,
                                liquid_glass,
                                cx.listener(|t, _, _, cx| t.toggle_folder_tree(cx)),
                            ))
                        }),
                ),
        )
}

pub(super) fn render_empty_state(
    this: &LumeView,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let app_icon = this.app_icon.clone();
    let recent_dirs: Vec<std::path::PathBuf> =
        this.valid_recent_dirs.iter().take(4).cloned().collect();
    let format_badges = [
        tr("RAW 相机", "Camera RAW"),
        "HEIC / AVIF",
        "JXL / SVG",
        tr("HDR 视频", "HDR Video"),
    ];

    div()
        .size_full()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .p(px(20.0))
        .child(
            glass_panel_surface(div(), p, liquid_glass, 14.0, false, true)
                .relative()
                .max_w(px(500.0))
                .w_full()
                .p(px(32.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(14.0))
                .child(glass_highlight_strip(p, liquid_glass))
                .child(if let Some(icon) = app_icon {
                    img(icon).w(px(64.0)).h(px(64.0)).into_any_element()
                } else {
                    div()
                        .w(px(56.0))
                        .h(px(56.0))
                        .rounded(px(14.0))
                        .bg(p.accent_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent)
                        .child("LV")
                        .into_any_element()
                })
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child("LumeView"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_muted)
                        .text_center()
                        .child(tr(
                            "拖入图片、相机 RAW、视频或文件夹即可秒开；支持多图同步对比与极速选片",
                            "Drop images, camera RAW, videos, or folders to open instantly; multi-image compare & fast culling built in",
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(6.0))
                        .children(format_badges.into_iter().map(|tag| {
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(crate::theme::RADIUS_XS))
                                .bg(p.surface_well)
                                .border_1()
                                .border_color(p.border_subtle)
                                .text_size(px(11.0))
                                .text_color(p.text_dim)
                                .child(tag)
                        })),
                )
                .child(
                    div()
                        .mt(px(6.0))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("empty-open-file")
                                .px(px(18.0))
                                .py(px(8.0))
                                .rounded(px(999.0))
                                .bg(p.accent)
                                .shadow(p.primary_btn_shadow())
                                .text_color(p.accent_text)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_xs()
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.accent).opacity(0.92))
                                .active(move |s| s.opacity(0.84))
                                .on_click(cx.listener(|t, _, w, cx| t.open_file_dialog(w, cx)))
                                .child(tr("打开图片/视频 (Ctrl+O)", "Open Image / Video (Ctrl+O)")),
                        )
                        .child(
                            div()
                                .id("empty-open-multi")
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(999.0))
                                .bg(p.surface)
                                .border_1()
                                .border_color(Rgba {
                                    r: p.badge_compare.r,
                                    g: p.badge_compare.g,
                                    b: p.badge_compare.b,
                                    a: 0.48,
                                })
                                .shadow(p.top_rim_shadow())
                                .text_color(p.badge_compare)
                                .font_weight(FontWeight::MEDIUM)
                                .text_xs()
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover).border_color(p.badge_compare))
                                .active(move |s| {
                                    s.bg(p.surface_pressed).shadow(p.recessed_shadow())
                                })
                                .on_click(
                                    cx.listener(|t, _, w, cx| t.open_multiple_files_dialog(w, cx)),
                                )
                                .child(tr("打开多个对比", "Compare Multiple")),
                        )
                        .child(
                            div()
                                .id("empty-open-dir")
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(999.0))
                                .bg(p.surface)
                                .border_1()
                                .border_color(p.border_strong)
                                .shadow(p.top_rim_shadow())
                                .text_color(p.text)
                                .font_weight(FontWeight::MEDIUM)
                                .text_xs()
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover))
                                .active(move |s| {
                                    s.bg(p.surface_pressed).shadow(p.recessed_shadow())
                                })
                                .on_click(cx.listener(|t, _, w, cx| t.open_folder_dialog(w, cx)))
                                .child(tr("打开文件夹", "Open Folder")),
                        )
                        .child(
                            div()
                                .id("empty-open-url")
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(999.0))
                                .bg(p.surface)
                                .border_1()
                                .border_color(p.border_strong)
                                .shadow(p.top_rim_shadow())
                                .text_color(p.text)
                                .font_weight(FontWeight::MEDIUM)
                                .text_xs()
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover))
                                .active(move |s| {
                                    s.bg(p.surface_pressed).shadow(p.recessed_shadow())
                                })
                                .on_click(cx.listener(|t, _, w, cx| t.open_url_dialog(w, cx)))
                                .child(tr("打开网络链接", "Open URL")),
                        ),
                )
                .when(!recent_dirs.is_empty(), |el| {
                    el.child(
                        div()
                            .w_full()
                            .mt(px(8.0))
                            .pt(px(12.0))
                            .border_t_1()
                            .border_color(p.border_subtle)
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(p.text_dim)
                                    .child(tr("最近打开", "Recent Folders")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .justify_center()
                                    .gap(px(6.0))
                                    .children(recent_dirs.into_iter().enumerate().map(
                                        |(idx, dir)| {
                                            let name = dir
                                                .file_name()
                                                .map(|n| n.to_string_lossy().into_owned())
                                                .filter(|s| !s.is_empty())
                                                .unwrap_or_else(|| {
                                                    dir.to_string_lossy().into_owned()
                                                });
                                            let full_tip = dir.to_string_lossy().into_owned();
                                            div()
                                                .id(ElementId::named_usize("empty-recent-dir", idx))
                                                .px(px(10.0))
                                                .py(px(4.0))
                                                .rounded(px(crate::theme::RADIUS_SM))
                                                .bg(p.surface)
                                                .border_1()
                                                .border_color(p.border)
                                                .text_xs()
                                                .text_color(p.text_muted)
                                                .cursor_pointer()
                                                .hover(move |s| {
                                                    s.bg(p.surface_hover)
                                                        .border_color(p.accent)
                                                        .text_color(p.text)
                                                })
                                                .tooltip(icons::build_tooltip(
                                                    full_tip, p.panel_bg, p.border, p.text,
                                                ))
                                                .on_click(cx.listener(move |t, _, w, cx| {
                                                    t.open_path(dir.clone(), w, cx);
                                                }))
                                                .child(name)
                                        },
                                    )),
                            ),
                    )
                }),
        )
}

/// Returns `true` only when a video error message specifically indicates that a required
/// playback engine (`libmpv` or `ffmpeg`) is not installed, rather than a runtime playback
/// failure from an already-loaded engine (such as `libmpv 播放失败: loading failed`).
fn is_missing_video_engine_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    msg.contains("未找到视频引擎")
        || msg.contains("需要 libmpv 组件")
        || lower.contains("no video engine found")
        || lower.contains("video engine not found")
        || lower.contains("requires libmpv")
}

#[cfg(test)]
mod tests {
    use super::is_missing_video_engine_error;

    #[test]
    fn missing_video_engine_error_does_not_misclassify_runtime_failures() {
        assert!(!is_missing_video_engine_error(
            "libmpv 播放失败: loading failed"
        ));
        assert!(!is_missing_video_engine_error(
            "libmpv playback failed: loading failed"
        ));
        assert!(!is_missing_video_engine_error(
            "mpv_initialize (gpu-next) 失败: error initializing"
        ));
        assert!(!is_missing_video_engine_error("ffmpeg decode error: EOF"));

        assert!(is_missing_video_engine_error(
            crate::video::missing_video_tools_message()
        ));
        assert!(is_missing_video_engine_error(
            "未找到视频引擎（libmpv 或 ffmpeg / ffprobe）。"
        ));
        assert!(is_missing_video_engine_error(
            "No video engine found (libmpv or ffmpeg / ffprobe)."
        ));
        assert!(is_missing_video_engine_error(
            "播放在线视频需要 libmpv 组件。请点击下方「一键安装 libmpv」"
        ));
        assert!(is_missing_video_engine_error(
            "Playing online video streams requires libmpv. Click \"Install libmpv\" below."
        ));
    }
}
