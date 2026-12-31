use super::*;

#[derive(Clone, Copy)]
enum ToolbarAction {
    ActualSize,
    LockZoom,
    TogglePlay { is_video: bool },
    RotateCcw,
    RotateCw,
    ToggleSlideshow,
    SaveAs,
    CopyImage,
    Reveal,
    Delete,
}

impl ToolbarAction {
    fn run(self, t: &mut LumeView, w: &mut Window, cx: &mut Context<LumeView>) {
        match self {
            Self::ActualSize => t.set_zoom_mode(ZoomMode::ActualSize, cx),
            Self::LockZoom => t.toggle_lock_zoom(cx),
            Self::TogglePlay { is_video } => {
                if is_video {
                    t.video_toggle_play(w, cx);
                } else {
                    t.toggle_animation(w, cx);
                }
            }
            Self::RotateCcw => t.rotate_ccw(w, cx),
            Self::RotateCw => t.rotate_cw(w, cx),
            Self::ToggleSlideshow => t.toggle_slideshow(w, cx),
            Self::SaveAs => t.save_as_dialog(w, cx),
            Self::CopyImage => t.copy_image_to_clipboard(cx),
            Self::Reveal => t.reveal_current(cx),
            Self::Delete => t.delete_current_to_trash(w, cx),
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

    let mut items = vec![
        ToolbarOverflowItem {
            id: "tb-100",
            label: "1:1".into(),
            active: !this.compare_active && this.viewport.mode == ZoomMode::ActualSize,
            enabled: has_media && !this.compare_active,
            accent: None,
            sep_before: false,
            est_w: estimate_btn_width("1:1"),
            action: ToolbarAction::ActualSize,
        },
        ToolbarOverflowItem {
            id: "tb-zlock",
            label: "锁缩放".into(),
            active: this.config.lock_zoom,
            enabled: true,
            accent: None,
            sep_before: false,
            est_w: estimate_btn_width("锁缩放"),
            action: ToolbarAction::LockZoom,
        },
    ];

    if !this.compare_active && (is_video || is_anim) {
        let playing = if is_video {
            this.active_video.as_ref().is_some_and(|v| v.is_playing())
        } else {
            this.anim_playing
        };
        let label = if playing { "暂停" } else { "播放" };
        items.push(ToolbarOverflowItem {
            id: "tb-play",
            label: label.into(),
            active: playing,
            enabled: true,
            accent: Some(if is_video {
                this.palette().badge_video
            } else {
                this.palette().accent
            }),
            sep_before: true,
            est_w: estimate_btn_width(label),
            action: ToolbarAction::TogglePlay { is_video },
        });
    }

    items.extend([
        ToolbarOverflowItem {
            id: "tb-rotl",
            label: "左转".into(),
            active: false,
            enabled: has_img && !this.compare_active,
            accent: None,
            sep_before: true,
            est_w: estimate_btn_width("左转"),
            action: ToolbarAction::RotateCcw,
        },
        ToolbarOverflowItem {
            id: "tb-rotr",
            label: "右转".into(),
            active: false,
            enabled: has_img && !this.compare_active,
            accent: None,
            sep_before: false,
            est_w: estimate_btn_width("右转"),
            action: ToolbarAction::RotateCw,
        },
        ToolbarOverflowItem {
            id: "tb-slide",
            label: "幻灯".into(),
            active: this.slideshow_active,
            enabled: this.entries.len() > 1 && !this.compare_active,
            accent: None,
            sep_before: true,
            est_w: estimate_btn_width("幻灯"),
            action: ToolbarAction::ToggleSlideshow,
        },
        ToolbarOverflowItem {
            id: "tb-save",
            label: "保存".into(),
            active: false,
            enabled: has_media && !this.compare_active,
            accent: None,
            sep_before: true,
            est_w: estimate_btn_width("保存"),
            action: ToolbarAction::SaveAs,
        },
        ToolbarOverflowItem {
            id: "tb-copy",
            label: "复制".into(),
            active: false,
            enabled: has_media && !this.compare_active,
            accent: None,
            sep_before: false,
            est_w: estimate_btn_width("复制"),
            action: ToolbarAction::CopyImage,
        },
        ToolbarOverflowItem {
            id: "tb-reveal",
            label: "定位".into(),
            active: false,
            enabled: this.current_entry().is_some(),
            accent: None,
            sep_before: false,
            est_w: estimate_btn_width("定位"),
            action: ToolbarAction::Reveal,
        },
        ToolbarOverflowItem {
            id: "tb-del",
            label: "删除".into(),
            active: false,
            enabled: this.current_entry().is_some(),
            accent: None,
            sep_before: false,
            est_w: estimate_btn_width("删除"),
            action: ToolbarAction::Delete,
        },
    ]);

    // Actual compact widths after moving utility & nav controls to 26px crisp SVG icon buttons.
    let cmp_extra = if cmp_count >= 10 {
        31.0
    } else if cmp_count > 0 {
        24.0
    } else {
        0.0
    };
    let left_w = 422.0 + cmp_extra;
    let right_w = 138.0;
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
        format!("对比 ({cmp_count})")
    } else {
        "对比".to_string()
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
            "打开",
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
            "目录",
            false,
            true,
            p,
            p.accent,
            this,
            cx,
            |t, w, cx| t.open_folder_dialog(w, cx),
        ))
        .child(glass_pill_btn(
            "tb-multi",
            "多选",
            false,
            true,
            p,
            liquid_glass,
            cx.listener(|t, _, w, cx| t.open_multiple_files_dialog(w, cx)),
        ))
        .child(sep(p))
        .child(glass_icon_btn(
            "tb-prev",
            icons::CHEVRON_LEFT,
            icons::IconMotion::NudgeLeft,
            15.0,
            "上一张 (← / A)",
            false,
            !this.entries.is_empty(),
            p,
            p.accent,
            this,
            cx,
            |t, w, cx| t.navigate(-1, w, cx),
        ))
        .child(glass_icon_btn(
            "tb-next",
            icons::CHEVRON_RIGHT,
            icons::IconMotion::NudgeRight,
            15.0,
            "下一张 (→ / D)",
            false,
            !this.entries.is_empty(),
            p,
            p.accent,
            this,
            cx,
            |t, w, cx| t.navigate(1, w, cx),
        ))
        .child(sep(p))
        .child(glass_icon_btn(
            "tb-zout",
            icons::ZOOM_OUT,
            icons::IconMotion::PopDown,
            14.0,
            "缩小 (−)",
            false,
            has_media && !this.compare_active,
            p,
            p.accent,
            this,
            cx,
            |t, _, cx| t.zoom_by(1.0 / 1.25, None, cx),
        ))
        .child(glass_pill_btn(
            "tb-fit",
            "适应",
            !this.compare_active && this.viewport.mode == ZoomMode::AutoFit,
            has_media && !this.compare_active,
            p,
            liquid_glass,
            cx.listener(|t, _, _, cx| t.set_zoom_mode(ZoomMode::AutoFit, cx)),
        ))
        .child(glass_icon_btn(
            "tb-zin",
            icons::ZOOM_IN,
            icons::IconMotion::PopUp,
            14.0,
            "放大 (+)",
            false,
            has_media && !this.compare_active,
            p,
            p.accent,
            this,
            cx,
            |t, _, cx| t.zoom_by(1.25, None, cx),
        ))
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
        ));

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
        center_group = center_group.child(glass_pill_btn_accent(
            it.id,
            it.label,
            it.active,
            it.enabled,
            p,
            accent,
            liquid_glass,
            cx.listener(move |t, _, w, cx| action.run(t, w, cx)),
        ));
    }

    if has_overflow {
        let ov_active = this.show_toolbar_overflow || overflow_has_active;
        let ov_icon = if this.show_toolbar_overflow {
            icons::CHEVRON_UP
        } else {
            icons::CHEVRONS_RIGHT
        };
        let fg = if ov_active { p.accent } else { p.text };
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
        let hover_bg = if ov_active {
            Rgba {
                r: p.accent.r,
                g: p.accent.g,
                b: p.accent.b,
                a: 0.25,
            }
        } else {
            p.surface_hover
        };
        center_group = center_group.child(
            div()
                .id("tb-overflow-btn")
                .flex_none()
                .h(px(26.0))
                .px(px(6.0))
                .rounded(px(6.0))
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
                    "更多操作",
                    p.panel_bg,
                    p.border,
                    p.text,
                ))
                .hover(move |s| s.bg(hover_bg))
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
        ThemeMode::Dark => "切换主题（当前：深色）",
        ThemeMode::Oled => "切换主题（当前：纯黑）",
        ThemeMode::Light => "切换主题（当前：浅色）",
    };

    let right_group = div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .child(glass_icon_btn(
            "tb-gal",
            icons::GALLERY,
            icons::IconMotion::NudgeUp,
            15.0,
            "缩略图条 (T)",
            this.config.show_gallery,
            true,
            p,
            p.accent,
            this,
            cx,
            |t, _, cx| t.toggle_gallery(cx),
        ))
        .child(glass_icon_btn(
            "tb-info",
            icons::INFO,
            icons::IconMotion::NudgeUp,
            15.0,
            "信息面板 (I)",
            this.config.show_inspector,
            !this.compare_active,
            p,
            p.accent,
            this,
            cx,
            |t, _, cx| t.toggle_inspector(cx),
        ))
        .child(glass_icon_btn(
            "tb-settings",
            icons::SETTINGS,
            icons::IconMotion::SpinGear,
            15.0,
            "设置",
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
            "快捷键一览 (F1 / ?)",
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
        .px(px(10.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .bg(p.chrome_bg)
        .border_b_1()
        .border_color(p.border)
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
                    .bg(p.border)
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
            div()
                .id("tb-overflow-card")
                .absolute()
                .top(px(76.0))
                .left(px(left_offset))
                .w(px(148.0))
                .max_h(px((win_h - 92.0).max(120.0)))
                .overflow_y_scroll()
                .p(px(6.0))
                .rounded(px(8.0))
                .bg(p.panel_bg)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(1.0))
                .occlude()
                .on_click(|_, _, cx| cx.stop_propagation())
                .children(rows),
        )
}
