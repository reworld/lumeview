use super::*;

pub(super) fn render_titlebar(
    this: &LumeView,
    p: Palette,
    _liquid_glass: bool,
    window: &Window,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let (title, mode_badge): (String, Option<(&'static str, Rgba)>) = if this.compare_active {
        (
            if is_en() {
                format!(
                    "Compare {} items  ·  {}  ·  {}",
                    this.compare_selection.len(),
                    this.compare_layout_mode.label(),
                    this.compare_view_mode.label()
                )
            } else {
                format!(
                    "对比 {} 项  ·  {}  ·  {}",
                    this.compare_selection.len(),
                    this.compare_layout_mode.label(),
                    this.compare_view_mode.label()
                )
            },
            Some((tr("对比", "CMP"), p.badge_compare)),
        )
    } else if let Some(entry) = this.current_entry() {
        let idx = this.current_index.unwrap_or(0) + 1;
        let badge = if entry.is_video() {
            Some(("VID", p.badge_video))
        } else if this
            .active_image
            .as_ref()
            .is_some_and(|i| i.meta.is_animated)
        {
            Some(("GIF", p.accent))
        } else {
            None
        };
        (
            format!("{}  ·  {}/{}", entry.name, idx, this.entries.len()),
            badge,
        )
    } else {
        (
            tr(
                "LumeView — 轻量 GPU 图片与视频浏览器",
                "LumeView — Lightweight GPU Image & Video Viewer",
            )
            .to_string(),
            None,
        )
    };

    let is_max = window.is_maximized() || this.expected_fullscreen;

    div()
        .h(px(36.0))
        .w_full()
        .flex_none()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .bg(p.chrome_bg)
        .border_b_1()
        .border_color(p.border_subtle)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .pt(px(3.0))
                .px(px(12.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .window_control_area(WindowControlArea::Drag)
                .child(if let Some(icon) = this.app_icon.clone() {
                    img(icon)
                        .flex_none()
                        .w(px(20.0))
                        .h(px(20.0))
                        .into_any_element()
                } else {
                    div()
                        .flex_none()
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded(px(5.0))
                        .bg(p.accent_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent)
                        .child("L")
                        .into_any_element()
                })
                .when_some(mode_badge, |el, (label, col)| {
                    el.child(
                        div()
                            .flex_none()
                            .px(px(6.0))
                            .h(px(17.0))
                            .rounded(px(999.0))
                            .bg(col)
                            .flex()
                            .items_center()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(badge_fg(col))
                            .child(label),
                    )
                })
                .child(
                    div()
                        .min_w_0()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .truncate()
                        .child(title),
                ),
        )
        // Right titlebar controls: quick Minimal/Enhanced mode switch (+ Settings in Minimal Mode) + window controls.
        .child({
            let minimal = this.minimal_mode;
            div()
                .flex_none()
                .flex()
                .flex_row()
                .h_full()
                .pt(px(4.0))
                .pb(px(3.0))
                .pr(px(6.0))
                .gap(px(4.0))
                .items_center()
                .child(
                    segmented_well(p)
                        .child(
                            div()
                                .id("titlebar-mode-minimal")
                                .h(px(21.0))
                                .px(px(8.0))
                                .rounded(px(5.0))
                                .bg(if minimal { p.surface } else { rgba(0x00000000) })
                                .border_1()
                                .border_color(if minimal {
                                    p.border_strong
                                } else {
                                    rgba(0x00000000)
                                })
                                .when(minimal, |s| s.shadow(p.top_rim_shadow()))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.0))
                                .font_weight(if minimal {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(if minimal { p.text } else { p.text_muted })
                                .cursor_pointer()
                                .tooltip(icons::build_tooltip(
                                    tr(
                                        "极简模式：隐藏工具栏与侧边栏 (E)",
                                        "Minimal Mode: hide toolbars & panels (E)",
                                    ),
                                    p.panel_bg,
                                    p.border_strong,
                                    p.text,
                                ))
                                .when(!minimal, |el| {
                                    el.hover(move |s| s.text_color(p.text))
                                        .active(move |s| s.bg(p.surface_pressed))
                                        .on_click(
                                            cx.listener(|t, _, w, cx| t.toggle_minimal_mode(w, cx)),
                                        )
                                })
                                .child(tr("极简", "Minimal")),
                        )
                        .child(
                            div()
                                .id("titlebar-mode-pro")
                                .h(px(21.0))
                                .px(px(8.0))
                                .rounded(px(5.0))
                                .bg(if !minimal {
                                    p.surface
                                } else {
                                    rgba(0x00000000)
                                })
                                .border_1()
                                .border_color(if !minimal {
                                    p.border_strong
                                } else {
                                    rgba(0x00000000)
                                })
                                .when(!minimal, |s| s.shadow(p.top_rim_shadow()))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.0))
                                .font_weight(if !minimal {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(if !minimal { p.text } else { p.text_muted })
                                .cursor_pointer()
                                .tooltip(icons::build_tooltip(
                                    tr(
                                        "专业模式：展开工具栏、目录树、缩略图与对比 (E)",
                                        "Pro Mode: show toolbar, folder tree, strip & compare (E)",
                                    ),
                                    p.panel_bg,
                                    p.border_strong,
                                    p.text,
                                ))
                                .when(minimal, |el| {
                                    el.hover(move |s| s.text_color(p.text))
                                        .active(move |s| s.bg(p.surface_pressed))
                                        .on_click(
                                            cx.listener(|t, _, w, cx| t.toggle_minimal_mode(w, cx)),
                                        )
                                })
                                .child(tr("专业", "Pro")),
                        ),
                )
                .when(minimal, |el| {
                    let prog = this.icon_anim_progress("titlebar-settings");
                    el.child(
                        div()
                            .id("titlebar-settings")
                            .w(px(26.0))
                            .h(px(26.0))
                            .rounded(px(6.5))
                            .border_1()
                            .border_color(rgba(0x00000000))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .tooltip(icons::build_tooltip(
                                tr("设置", "Settings"),
                                p.panel_bg,
                                p.border_strong,
                                p.text,
                            ))
                            .hover(move |s| {
                                s.bg(p.surface_hover)
                                    .border_color(p.border_subtle)
                                    .shadow(p.top_rim_shadow())
                            })
                            .active(move |s| s.bg(p.surface_pressed).shadow(p.recessed_shadow()))
                            .on_hover(cx.listener(|t, hovered, w, cx| {
                                if *hovered {
                                    t.trigger_icon_anim("titlebar-settings", w, cx);
                                }
                            }))
                            .on_click(cx.listener(|t, _, _, cx| t.toggle_settings(cx)))
                            .child(icons::icon_animated(
                                icons::SETTINGS,
                                14.0,
                                p.text_muted,
                                icons::IconMotion::SpinGear,
                                prog,
                            )),
                    )
                })
                .child(div().w(px(1.0)).h(px(14.0)).mx(px(2.0)).bg(p.border_subtle))
                .child(win_ctrl_btn(
                    "win-min",
                    icons::WIN_MIN,
                    icons::IconMotion::NudgeDown,
                    p,
                    false,
                    WindowControlArea::Min,
                    this,
                    cx,
                    |_, w, _| w.minimize_window(),
                ))
                .child(win_ctrl_btn(
                    "win-max",
                    if is_max {
                        icons::WIN_RESTORE
                    } else {
                        icons::WIN_MAX
                    },
                    icons::IconMotion::PopUp,
                    p,
                    false,
                    WindowControlArea::Max,
                    this,
                    cx,
                    |t, w, cx| {
                        if t.expected_fullscreen {
                            t.expected_fullscreen = false;
                            t.show_clean_mode = false;
                            if w.is_fullscreen() {
                                w.toggle_fullscreen();
                            }
                            cx.notify();
                        } else {
                            w.zoom_window();
                        }
                    },
                ))
                .child(win_ctrl_btn(
                    "win-close",
                    icons::WIN_CLOSE,
                    icons::IconMotion::CloseTwist,
                    p,
                    true,
                    WindowControlArea::Close,
                    this,
                    cx,
                    |t, w, _| {
                        t.flush_window_bounds();
                        w.remove_window();
                    },
                ))
        })
}

#[allow(clippy::too_many_arguments)]
fn win_ctrl_btn(
    id: &'static str,
    svg_data: &'static [u8],
    motion: icons::IconMotion,
    p: Palette,
    is_close: bool,
    area: WindowControlArea,
    this: &LumeView,
    cx: &mut Context<LumeView>,
    on_click: impl Fn(&mut LumeView, &mut Window, &mut Context<LumeView>) + 'static,
) -> impl IntoElement {
    let hover_fg = if is_close { rgb(0xffffff) } else { p.text };
    let prog = this.icon_anim_progress(id);
    div()
        .id(id)
        .group(id)
        .relative()
        .w(px(36.0))
        .h(px(28.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .window_control_area(area)
        .hover(move |s| {
            if is_close {
                s.bg(p.danger_hover)
            } else {
                s.bg(p.glass_control_hover)
            }
        })
        .active(move |s| {
            if is_close {
                s.bg(rgb(0xbe123c))
            } else {
                s.bg(p.surface_pressed)
            }
        })
        .on_hover(cx.listener(move |t, hovered, w, cx| {
            if *hovered {
                t.trigger_icon_anim(id, w, cx);
            }
        }))
        .on_click(cx.listener(move |t, _, w, cx| on_click(t, w, cx)))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .group_hover(id, |s| s.opacity(0.0))
                .child(icons::icon_animated(
                    svg_data,
                    13.0,
                    p.text_muted,
                    motion,
                    prog,
                )),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .opacity(0.0)
                .group_hover(id, |s| s.opacity(1.0))
                .child(icons::icon_animated(svg_data, 13.0, hover_fg, motion, prog)),
        )
}
