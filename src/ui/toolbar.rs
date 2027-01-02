use super::*;

#[derive(Clone, Copy)]
enum ToolbarAction {
    LockZoom,
    ToggleAnimPlay,
    RotateCcw,
    RotateCw,
    ToggleSlideshow,
    CopyImage,
    Delete,
}

impl ToolbarAction {
    fn run(self, t: &mut LumeView, w: &mut Window, cx: &mut Context<LumeView>) {
        match self {
            Self::LockZoom => t.toggle_lock_zoom(cx),
            Self::ToggleAnimPlay => t.toggle_animation(w, cx),
            Self::RotateCcw => t.rotate_ccw(w, cx),
            Self::RotateCw => t.rotate_cw(w, cx),
            Self::ToggleSlideshow => t.toggle_slideshow(w, cx),
            Self::CopyImage => t.copy_image_to_clipboard(cx),
            Self::Delete => {
                if t.current_entry().is_none() {
                    t.show_toast(tr("当前没有可删除的文件", "No file selected to delete"), cx);
                } else {
                    t.delete_current_to_trash(w, cx);
                }
            }
        }
    }
}

pub(super) struct ToolbarOverflowItem {
    id: &'static str,
    label: gpui::SharedString,
    pub(super) active: bool,
    enabled: bool,
    accent: Option<Rgba>,
    sep_before: bool,
    est_w: f32,
    action: ToolbarAction,
}

fn approx_pill_width(label: &str) -> f32 {
    let text_w: f32 = label
        .chars()
        .map(|c| if c.is_ascii() { 6.6 } else { 12.0 })
        .sum();
    text_w + 16.0
}

fn estimate_btn_width(label: &str) -> f32 {
    let text_w: f32 = label
        .chars()
        .map(|c| if c.is_ascii() { 7.6 } else { 13.0 })
        .sum();
    // Horizontal padding (16px) + small safety margin (4px) + gap (2px).
    (text_w + 22.0).ceil()
}

pub(super) fn compute_toolbar_overflow(
    this: &LumeView,
    window_w: f32,
) -> (Vec<ToolbarOverflowItem>, Vec<ToolbarOverflowItem>, f32) {
    let has_img = this.active_image.is_some();
    let has_media = this.displayed_image().is_some();
    let is_video = this.is_active_video();
    let is_anim = !is_video
        && this
            .active_image
            .as_ref()
            .is_some_and(|i| i.meta.is_animated);
    let cmp_count = this.compare_selection.len();
    let single_pro = this.is_single_pro_mode();

    let zlock_lbl = tr("锁缩放", "Lock");
    let mut items = vec![ToolbarOverflowItem {
        id: "tb-zlock",
        label: zlock_lbl.into(),
        active: single_pro && this.config.lock_zoom,
        enabled: single_pro,
        accent: None,
        sep_before: false,
        est_w: estimate_btn_width(zlock_lbl),
        action: ToolbarAction::LockZoom,
    }];

    // Video already has its own bottom playback bar; only show play/pause here for animated images (GIF/WebP/APNG).
    if single_pro && is_anim {
        let playing = this.anim_playing;
        let label = if playing {
            tr("暂停", "Pause")
        } else {
            tr("播放", "Play")
        };
        items.push(ToolbarOverflowItem {
            id: "tb-play",
            label: label.into(),
            active: playing,
            enabled: true,
            accent: Some(this.palette().accent),
            sep_before: true,
            est_w: estimate_btn_width(label),
            action: ToolbarAction::ToggleAnimPlay,
        });
    }

    let rotl_lbl = tr("左转", "Rot L");
    let rotr_lbl = tr("右转", "Rot R");
    let slide_lbl = tr("幻灯", "Slide");
    let copy_lbl = tr("复制", "Copy");
    let del_lbl = tr("删除", "Delete");
    items.extend([
        ToolbarOverflowItem {
            id: "tb-rotl",
            label: rotl_lbl.into(),
            active: false,
            enabled: has_img && single_pro,
            accent: None,
            sep_before: true,
            est_w: estimate_btn_width(rotl_lbl),
            action: ToolbarAction::RotateCcw,
        },
        ToolbarOverflowItem {
            id: "tb-rotr",
            label: rotr_lbl.into(),
            active: false,
            enabled: has_img && single_pro,
            accent: None,
            sep_before: false,
            est_w: estimate_btn_width(rotr_lbl),
            action: ToolbarAction::RotateCw,
        },
        ToolbarOverflowItem {
            id: "tb-slide",
            label: slide_lbl.into(),
            active: single_pro && this.slideshow_active,
            enabled: this.entries.len() > 1 && single_pro,
            accent: None,
            sep_before: true,
            est_w: estimate_btn_width(slide_lbl),
            action: ToolbarAction::ToggleSlideshow,
        },
        ToolbarOverflowItem {
            id: "tb-copy",
            label: copy_lbl.into(),
            active: false,
            enabled: has_media && single_pro,
            accent: None,
            sep_before: true,
            est_w: estimate_btn_width(copy_lbl),
            action: ToolbarAction::CopyImage,
        },
        ToolbarOverflowItem {
            id: "tb-del",
            label: del_lbl.into(),
            active: false,
            enabled: this.current_entry().is_some(),
            accent: None,
            sep_before: false,
            est_w: estimate_btn_width(del_lbl),
            action: ToolbarAction::Delete,
        },
    ]);

    // Actual compact widths for streamlined left group (Open + Folder | Zoom Well | Compare).
    let cmp_extra = if cmp_count >= 10 {
        31.0
    } else if cmp_count > 0 {
        24.0
    } else {
        0.0
    };
    let reader_extra = if is_en() { 96.0 } else { 84.0 };
    let left_w = (if is_en() { 456.0 } else { 412.0 }) + cmp_extra + reader_extra;
    let right_w = 152.0;
    let chrome_overhead = 20.0 + 18.0 + 16.0; // padding + 2 outer seps + outer gaps
    let avail = (window_w - left_w - right_w - chrome_overhead).max(0.0);

    let total_needed: f32 = items
        .iter()
        .map(|it| it.est_w + if it.sep_before { 11.0 } else { 0.0 })
        .sum();

    if total_needed <= avail {
        return (items, Vec::new(), right_w + 18.0);
    }

    let overflow_btn_w = 50.0;
    let budget = (avail - overflow_btn_w).max(0.0);
    let mut used = 0.0;
    let mut inline_anchor_w = 0.0;
    let mut inline = Vec::new();
    let mut overflow = Vec::new();
    let mut spilling = false;

    for it in items {
        let sep_w = if !inline.is_empty() && it.sep_before {
            11.0
        } else {
            0.0
        };
        let need = sep_w + it.est_w;
        if !spilling && used + need <= budget {
            used += need;
            inline_anchor_w += if !inline.is_empty() && it.sep_before {
                13.0
            } else {
                0.0
            } + approx_pill_width(&it.label)
                + 2.0;
            inline.push(it);
        } else {
            spilling = true;
            overflow.push(it);
        }
    }

    // Approximate left edge of `tb-overflow-btn` (placed immediately after inline items).
    let left_offset =
        (10.0 + left_w + 13.0 + inline_anchor_w).clamp(8.0, (window_w - 160.0).max(8.0));

    (inline, overflow, left_offset)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_toolbar(
    this: &LumeView,
    p: Palette,
    liquid_glass: bool,
    inline_items: Vec<ToolbarOverflowItem>,
    has_overflow: bool,
    overflow_has_active: bool,
    overflow_count: usize,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let has_media = this.displayed_image().is_some();
    let cmp_count = this.compare_selection.len();
    let cmp_label = if cmp_count > 0 {
        format!("{} ({cmp_count})", tr("对比", "Compare"))
    } else {
        tr("对比", "Compare").to_string()
    };

    let left_group = div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .child(glass_pill_btn_icon(
            "tb-open",
            icons::IMAGE_FILE,
            icons::IconMotion::PopUp,
            tr("打开", "Open"),
            false,
            true,
            p,
            p.accent,
            this,
            cx,
            |t, w, cx| t.open_file_dialog(w, cx),
        ))
        .child(glass_pill_btn_icon(
            "tb-dir",
            icons::FOLDER_OPEN,
            icons::IconMotion::NudgeRight,
            tr("目录", "Folder"),
            false,
            true,
            p,
            p.accent,
            this,
            cx,
            |t, w, cx| t.open_folder_dialog(w, cx),
        ))
        .child(glass_pill_btn_icon(
            "tb-url",
            icons::GLOBE_LINK,
            icons::IconMotion::PopUp,
            tr("链接", "URL"),
            this.url_dialog_active,
            true,
            p,
            p.accent,
            this,
            cx,
            |t, w, cx| t.open_url_dialog(w, cx),
        ))
        .child(sep(p))
        .child({
            let zoom_enabled = has_media && !this.compare_active;
            let zoom_disabled_msg: &'static str = if this.compare_active {
                tr(
                    "对比模式下请在画布上使用滚轮或 +/- 同步缩放",
                    "In Compare Mode, use mouse wheel or +/- on the canvas to zoom",
                )
            } else {
                tr("请先打开图片后再进行缩放", "Open an image first to zoom")
            };
            segmented_well(p)
                .child(
                    seg_icon_btn(
                        "tb-zout",
                        icons::ZOOM_OUT,
                        icons::IconMotion::PopDown,
                        14.0,
                        tr("缩小 (−)", "Zoom Out (−)"),
                        false,
                        zoom_enabled,
                        p,
                        p.accent,
                        this,
                        cx,
                        |t, _, cx| t.zoom_by(1.0 / 1.25, None, cx),
                    )
                    .when(!zoom_enabled, |el| {
                        el.on_click(cx.listener(move |t, _, _, cx| {
                            t.show_toast(zoom_disabled_msg, cx);
                        }))
                    }),
                )
                .child(
                    seg_pill_btn(
                        "tb-fit",
                        tr("适应", "Fit"),
                        !this.compare_active
                            && if this.is_reader_multi_mode() {
                                (this.reader_zoom - 1.0).abs() < 0.02
                            } else {
                                this.viewport.mode == ZoomMode::AutoFit
                            },
                        zoom_enabled,
                        p,
                        cx.listener(|t, _, _, cx| t.set_zoom_mode(ZoomMode::AutoFit, cx)),
                    )
                    .when(!zoom_enabled, |el| {
                        el.on_click(cx.listener(move |t, _, _, cx| {
                            t.show_toast(zoom_disabled_msg, cx);
                        }))
                    }),
                )
                .child(
                    seg_pill_btn(
                        "tb-100",
                        "1:1",
                        !this.compare_active
                            && if this.is_reader_multi_mode() {
                                this.reader_zoom >= 1.48
                            } else {
                                this.viewport.mode == ZoomMode::ActualSize
                            },
                        zoom_enabled,
                        p,
                        cx.listener(|t, _, _, cx| t.set_zoom_mode(ZoomMode::ActualSize, cx)),
                    )
                    .when(!zoom_enabled, |el| {
                        el.on_click(cx.listener(move |t, _, _, cx| {
                            t.show_toast(zoom_disabled_msg, cx);
                        }))
                    }),
                )
                .child(
                    seg_icon_btn(
                        "tb-zin",
                        icons::ZOOM_IN,
                        icons::IconMotion::PopUp,
                        14.0,
                        tr("放大 (+)", "Zoom In (+)"),
                        false,
                        zoom_enabled,
                        p,
                        p.accent,
                        this,
                        cx,
                        |t, _, cx| t.zoom_by(1.25, None, cx),
                    )
                    .when(!zoom_enabled, |el| {
                        el.on_click(cx.listener(move |t, _, _, cx| {
                            t.show_toast(zoom_disabled_msg, cx);
                        }))
                    }),
                )
        })
        .child(sep(p))
        .child(glass_pill_btn_icon(
            "tb-compare",
            icons::COMPARE_SPLIT,
            icons::IconMotion::PopUp,
            cmp_label,
            this.compare_active,
            true,
            p,
            p.badge_compare,
            this,
            cx,
            |t, w, cx| t.toggle_compare_mode(w, cx),
        ))
        .child(
            glass_pill_btn_accent(
                "tb-reader-mode",
                format!("{} ▾", this.config.reading_mode.short_label()),
                this.show_reader_menu
                    || this.config.reading_mode != crate::reader_mode::ReadingMode::Single,
                !this.compare_active,
                p,
                p.accent,
                liquid_glass,
                cx.listener(|t, _, _, cx| {
                    t.show_reader_menu = !t.show_reader_menu;
                    cx.notify();
                }),
            )
            .when(this.compare_active, |el| {
                el.on_click(cx.listener(|t, _, _, cx| {
                    t.show_toast(
                        tr(
                            "对比模式下无法切换阅读模式，请先退出对比模式",
                            "Exit Compare Mode before switching reading mode",
                        ),
                        cx,
                    );
                }))
            }),
        );

    // Priority+ center group: items that don't fit cleanly collapse into the `»` overflow dropdown.
    let mut center_group = div()
        .id("tb-center-group")
        .flex_1()
        .min_w_0()
        .h(px(32.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .overflow_hidden();

    for (idx, it) in inline_items.into_iter().enumerate() {
        if idx > 0 && it.sep_before {
            center_group = center_group.child(sep(p));
        }
        let action = it.action;
        let accent = it.accent.unwrap_or(p.accent);
        let enabled = it.enabled;
        center_group = center_group.child(
            glass_pill_btn_accent(
                it.id,
                it.label,
                it.active,
                enabled,
                p,
                accent,
                liquid_glass,
                cx.listener(move |t, _, w, cx| action.run(t, w, cx)),
            )
            .when(!enabled, |el| {
                el.on_click(cx.listener(move |t, _, w, cx| action.run(t, w, cx)))
            }),
        );
    }

    if has_overflow {
        let ov_active = this.show_toolbar_overflow || overflow_has_active;
        let ov_icon = if this.show_toolbar_overflow {
            icons::CHEVRON_UP
        } else {
            icons::CHEVRONS_RIGHT
        };
        let fg = if ov_active { p.accent } else { p.text_muted };
        let hover_fg = if ov_active { p.accent } else { p.text };
        let bg = if ov_active {
            Rgba {
                r: p.accent.r,
                g: p.accent.g,
                b: p.accent.b,
                a: 0.16,
            }
        } else {
            rgba(0x00000000)
        };
        let border_col = if ov_active {
            Rgba {
                r: p.accent.r,
                g: p.accent.g,
                b: p.accent.b,
                a: 0.42,
            }
        } else {
            rgba(0x00000000)
        };
        let hover_bg = if ov_active {
            Rgba {
                r: p.accent.r,
                g: p.accent.g,
                b: p.accent.b,
                a: 0.24,
            }
        } else {
            p.surface_hover
        };
        center_group = center_group.child(
            div()
                .id("tb-overflow-btn")
                .flex_none()
                .h(px(28.0))
                .px(px(7.0))
                .rounded(px(7.0))
                .border_1()
                .border_color(border_col)
                .when(ov_active, |el| el.shadow(p.top_rim_shadow()))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .bg(bg)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .cursor_pointer()
                .tooltip(icons::build_tooltip(
                    tr("更多操作", "More actions"),
                    p.panel_bg,
                    p.border_strong,
                    p.text,
                ))
                .hover(move |s| {
                    s.bg(hover_bg)
                        .text_color(hover_fg)
                        .border_color(if ov_active {
                            border_col
                        } else {
                            p.border_subtle
                        })
                        .shadow(p.top_rim_shadow())
                })
                .active(move |s| {
                    s.bg(p.surface_pressed)
                        .border_color(p.border_subtle)
                        .shadow(p.recessed_shadow())
                })
                .on_hover(cx.listener(|t, hovered, w, cx| {
                    if *hovered {
                        t.trigger_icon_anim("tb-overflow-btn", w, cx);
                    }
                }))
                .on_click(cx.listener(|t, _, _, cx| t.toggle_toolbar_overflow(cx)))
                .child(icons::icon_animated(
                    ov_icon,
                    13.0,
                    fg,
                    if this.show_toolbar_overflow {
                        icons::IconMotion::NudgeUp
                    } else {
                        icons::IconMotion::NudgeRight
                    },
                    this.icon_anim_progress("tb-overflow-btn"),
                ))
                .when(!this.show_toolbar_overflow, |el| {
                    el.child(format!("{overflow_count}"))
                }),
        );
    }

    let (theme_icon, theme_motion) = match this.config.theme {
        ThemeMode::Light => (icons::SUN, icons::IconMotion::SunPulse),
        ThemeMode::Dark | ThemeMode::Oled => (icons::MOON, icons::IconMotion::Rock),
    };
    let theme_tip = match this.config.theme {
        ThemeMode::Dark => tr("切换主题（当前：深色）", "Cycle Theme (Current: Dark)"),
        ThemeMode::Oled => tr("切换主题（当前：纯黑）", "Cycle Theme (Current: OLED)"),
        ThemeMode::Light => tr("切换主题（当前：浅色）", "Cycle Theme (Current: Light)"),
    };

    let right_group = div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .child({
            let gal_enabled =
                this.config.reading_mode != crate::reader_mode::ReadingMode::GridOverview;
            glass_icon_btn(
                "tb-gal",
                icons::GALLERY,
                icons::IconMotion::NudgeUp,
                15.0,
                tr("缩略图条 (T)", "Thumbnail Strip (T)"),
                gal_enabled && this.config.show_gallery,
                gal_enabled,
                p,
                p.accent,
                this,
                cx,
                |t, w, cx| t.toggle_gallery(w, cx),
            )
            .when(!gal_enabled, |el| {
                el.on_click(cx.listener(|t, _, w, cx| t.toggle_gallery(w, cx)))
            })
        })
        .child({
            let info_enabled = this.is_single_pro_mode();
            glass_icon_btn(
                "tb-info",
                icons::INFO,
                icons::IconMotion::NudgeUp,
                15.0,
                tr(
                    "信息面板 (I · 单页模式)",
                    "Inspector Panel (I · Single Mode)",
                ),
                info_enabled
                    && this.config.show_inspector
                    && this.inspector_tab == crate::app::InspectorTab::Info,
                info_enabled,
                p,
                p.accent,
                this,
                cx,
                |t, _, cx| t.toggle_inspector(cx),
            )
            .when(!info_enabled, |el| {
                el.on_click(cx.listener(|t, _, _, cx| t.toggle_inspector(cx)))
            })
        })
        .child({
            let lut_enabled_mode = this.is_single_pro_mode();
            let lut_active_btn = (lut_enabled_mode
                && this.config.show_inspector
                && this.inspector_tab == crate::app::InspectorTab::Lut)
                || this.is_grading_or_lut_active();
            glass_icon_btn(
                "tb-lut",
                icons::SLIDERS,
                icons::IconMotion::NudgeUp,
                15.0,
                tr("3D LUT 调色面板", "3D LUT Panel"),
                lut_active_btn,
                lut_enabled_mode,
                p,
                p.accent,
                this,
                cx,
                |t, _, cx| t.toggle_lut_panel(cx),
            )
            .when(!lut_enabled_mode, |el| {
                el.on_click(cx.listener(|t, _, _, cx| t.toggle_lut_panel(cx)))
            })
        })
        .child(glass_icon_btn(
            "tb-settings",
            icons::SETTINGS,
            icons::IconMotion::SpinGear,
            15.0,
            tr("设置", "Settings"),
            this.show_settings,
            true,
            p,
            p.accent,
            this,
            cx,
            |t, _, cx| t.toggle_settings(cx),
        ))
        .child(glass_icon_btn(
            "tb-theme",
            theme_icon,
            theme_motion,
            15.0,
            theme_tip,
            false,
            true,
            p,
            p.accent,
            this,
            cx,
            |t, _, cx| t.cycle_theme(cx),
        ))
        .child(glass_icon_btn(
            "tb-help",
            icons::HELP,
            icons::IconMotion::Rock,
            15.0,
            tr("快捷键一览 (F1 / ?)", "Keyboard Shortcuts (F1 / ?)"),
            this.show_help,
            true,
            p,
            p.accent,
            this,
            cx,
            |t, _, cx| {
                t.show_help = !t.show_help;
                if t.show_help {
                    t.show_settings = false;
                    t.show_toolbar_overflow = false;
                    t.show_filter_overflow = false;
                    t.show_sort_menu = false;
                    t.show_video_enhance_menu = false;
                }
                cx.notify();
            },
        ));

    div()
        .id("toolbar-wrap")
        .h(px(40.0))
        .w_full()
        .flex_none()
        .px(px(12.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .bg(p.chrome_bg)
        .border_b_1()
        .border_color(p.border_subtle)
        .overflow_hidden()
        .child(left_group)
        .child(sep(p))
        .child(center_group)
        .child(sep(p))
        .child(right_group)
}

pub(super) fn render_toolbar_overflow_menu(
    items: Vec<ToolbarOverflowItem>,
    left_offset: f32,
    win_h: f32,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let mut rows = Vec::with_capacity(items.len());
    for (idx, it) in items.into_iter().enumerate() {
        if idx > 0 && it.sep_before {
            rows.push(
                div()
                    .h(px(1.0))
                    .my(px(3.0))
                    .mx(px(4.0))
                    .bg(p.border_subtle)
                    .into_any_element(),
            );
        }
        let action = it.action;
        let accent = it.accent.unwrap_or(p.accent);
        let enabled = it.enabled;
        let active = it.active;
        let label = if active {
            format!("✓ {}", it.label)
        } else {
            format!("   {}", it.label)
        };
        rows.push(
            div()
                .id(ElementId::named_usize("tb-ov-item", idx))
                .h(px(28.0))
                .w_full()
                .px(px(10.0))
                .rounded(px(5.0))
                .flex()
                .flex_row()
                .items_center()
                .text_xs()
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if !enabled {
                    p.text_dim
                } else if active {
                    accent
                } else {
                    p.text
                })
                .bg(if active {
                    p.surface_active
                } else {
                    rgba(0x00000000)
                })
                .when(enabled, {
                    let view = cx.entity().clone();
                    move |el| {
                        el.cursor_pointer()
                            .hover(move |s| {
                                s.bg(if active {
                                    p.surface_active
                                } else {
                                    p.surface_hover
                                })
                            })
                            .active(move |s| s.bg(p.surface_pressed))
                            .on_click(move |_, w, cx| {
                                cx.stop_propagation();
                                view.update(cx, |t, cx| {
                                    t.show_toolbar_overflow = false;
                                    action.run(t, w, cx);
                                    cx.notify();
                                });
                            })
                    }
                })
                .when(!enabled, {
                    let view = cx.entity().clone();
                    move |el| {
                        el.on_click(move |_, w, cx| {
                            cx.stop_propagation();
                            view.update(cx, |t, cx| {
                                t.show_toolbar_overflow = false;
                                action.run(t, w, cx);
                                cx.notify();
                            });
                        })
                    }
                })
                .child(label)
                .into_any_element(),
        );
    }

    div()
        .id("tb-overflow-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_click(cx.listener(|t, _, _, cx| {
            cx.stop_propagation();
            t.show_toolbar_overflow = false;
            cx.notify();
        }))
        .child(
            glass_panel_surface(div(), p, false, 10.0, false, true)
                .id("tb-overflow-card")
                .absolute()
                .top(px(78.0))
                .left(px(left_offset))
                .w(px(148.0))
                .max_h(px((win_h - 94.0).max(120.0)))
                .overflow_y_scroll()
                .p(px(6.0))
                .flex()
                .flex_col()
                .gap(px(1.0))
                .occlude()
                .on_click(|_, _, cx| cx.stop_propagation())
                .children(rows),
        )
}
