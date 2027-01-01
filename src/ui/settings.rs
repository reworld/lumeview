use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsBtnStyle {
    Primary,
    Secondary,
    Subtle,
    Danger,
}

pub(super) fn render_settings_overlay(
    this: &LumeView,
    win_w: f32,
    win_h: f32,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let tab = this.settings_tab;
    let sidebar_layout = win_w >= 680.0;
    let modal_w = (win_w - 40.0).clamp(320.0, 800.0);
    let modal_h = (win_h - 44.0).clamp(340.0, 640.0);

    let cs = &this.component_status;
    let mpv_ok = cs.mpv_path.is_some() || this.mpv_dll_path.is_some();
    let ff_ok = cs.ffmpeg_tools.is_some() || this.video_tools.is_some();
    let mpv_has_update = cs
        .mpv_managed
        .as_ref()
        .zip(this.mpv_release.as_ref())
        .is_some_and(|(m, r)| m.tag != r.tag_name || m.asset_name != r.asset_name);
    let ff_has_update = cs
        .ffmpeg_managed
        .as_ref()
        .zip(this.ffmpeg_release.as_ref())
        .is_some_and(|(m, r)| m.tag != r.tag_name || m.asset_name != r.asset_name);

    // Actionable-only nav dots: silent when configured & up-to-date; amber when unconfigured;
    // accent blue when a newer update is detected.
    let video_dot: Option<Rgba> = if mpv_has_update || ff_has_update {
        Some(p.accent)
    } else if this.startup_tools_probed && (!mpv_ok || !ff_ok) {
        Some(p.warning)
    } else {
        None
    };
    let assoc_dot: Option<Rgba> = if this.startup_assoc_probed
        && !this.file_assoc_registered
        && !this.context_menu_registered
    {
        Some(p.warning)
    } else {
        None
    };
    let update_dot: Option<Rgba> = if this.app_release.as_ref().is_some_and(|r| r.is_newer) {
        Some(p.accent)
    } else {
        None
    };

    type SettingsNavItem = (
        &'static str,
        SettingsTab,
        &'static str,
        &'static [u8],
        icons::IconMotion,
        Option<Rgba>,
    );
    let custom_shortcuts_dot = if !this.config.keybindings.is_empty() {
        Some(p.accent)
    } else {
        None
    };
    let nav_items: [SettingsNavItem; 5] = [
        (
            "stab-gen",
            SettingsTab::General,
            "浏览与性能",
            icons::SLIDERS,
            icons::IconMotion::SlidersGlide,
            None,
        ),
        (
            "stab-keys",
            SettingsTab::Shortcuts,
            "快捷键",
            icons::KEYBOARD,
            icons::IconMotion::NudgeUp,
            custom_shortcuts_dot,
        ),
        (
            "stab-assoc",
            SettingsTab::FileAssoc,
            "文件关联",
            icons::LINK_FILE,
            icons::IconMotion::CheckBounce,
            assoc_dot,
        ),
        (
            "stab-vid",
            SettingsTab::VideoComponents,
            "视频与组件",
            icons::FILM,
            icons::IconMotion::FilmScroll,
            video_dot,
        ),
        (
            "stab-upd",
            SettingsTab::AboutUpdate,
            "关于与更新",
            icons::INFO,
            icons::IconMotion::NudgeUp,
            update_dot,
        ),
    ];

    let (page_title, page_subtitle, page_icon) = match tab {
        SettingsTab::General => (
            "浏览与性能",
            "控制默认面板布局、微动效、翻页循环与解码缓存",
            icons::SLIDERS,
        ),
        SettingsTab::Shortcuts => (
            "快捷键",
            "自定义全局与浏览快捷键，自动检测冲突并即时同步帮助面板",
            icons::KEYBOARD,
        ),
        SettingsTab::FileAssoc => (
            "文件关联",
            "管理右键快捷菜单与 Windows 默认打开方式",
            icons::LINK_FILE,
        ),
        SettingsTab::VideoComponents => (
            "视频与组件",
            "配置视频播放引擎、HDR 策略与按需可选外部组件",
            icons::FILM,
        ),
        SettingsTab::AboutUpdate => (
            "关于与更新",
            "应用信息与 GitHub Releases 手动按需版本更新",
            icons::INFO,
        ),
    };

    let close_prog = this.icon_anim_progress("settings-close");
    let close_btn = div()
        .id("settings-close")
        .w(px(28.0))
        .h(px(28.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(rgba(0x00000000))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(p.surface_hover).border_color(p.border))
        .active(move |s| s.bg(p.surface_active))
        .tooltip(icons::build_tooltip(
            "关闭设置 (Esc)",
            p.panel_bg,
            p.border,
            p.text,
        ))
        .on_hover(cx.listener(|t, hovered, w, cx| {
            if *hovered {
                t.trigger_icon_anim("settings-close", w, cx);
            }
        }))
        .on_click(cx.listener(|t, _, _, cx| {
            t.show_settings = false;
            t.recording_shortcut = None;
            t.shortcut_conflict_msg = None;
            cx.notify();
        }))
        .child(icons::icon_animated(
            icons::WIN_CLOSE,
            13.0,
            p.text_muted,
            icons::IconMotion::CloseTwist,
            close_prog,
        ));

    let body_content = match tab {
        SettingsTab::General => render_settings_tab_general(this, p, cx).into_any_element(),
        SettingsTab::Shortcuts => {
            settings_shortcuts::render_settings_tab_shortcuts(this, p, cx).into_any_element()
        }
        SettingsTab::FileAssoc => render_settings_tab_file_assoc(this, p, cx).into_any_element(),
        SettingsTab::VideoComponents => {
            render_settings_tab_video_components(this, p, cx).into_any_element()
        }
        SettingsTab::AboutUpdate => {
            render_settings_tab_about_update(this, p, cx).into_any_element()
        }
    };

    let modal_card = if sidebar_layout {
        let app_icon = this.app_icon.clone();
        div()
            .id("settings-modal-card")
            .w(px(modal_w))
            .h(px(modal_h))
            .rounded(px(12.0))
            .bg(p.panel_bg)
            .border_1()
            .border_color(p.glass_border_outer)
            .flex()
            .flex_row()
            .overflow_hidden()
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            // Left navigation rail
            .child(
                div()
                    .w(px(196.0))
                    .h_full()
                    .flex_none()
                    .bg(p.chrome_bg)
                    .border_r_1()
                    .border_color(p.border)
                    .p(px(14.0))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            // Brand header
                            .child(
                                div()
                                    .px(px(6.0))
                                    .pt(px(2.0))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(9.0))
                                    .when_some(app_icon, |el, ico| {
                                        el.child(
                                            img(ico)
                                                .w(px(24.0))
                                                .h(px(24.0))
                                                .rounded(px(6.0))
                                                .object_fit(ObjectFit::Contain),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(p.text)
                                                    .child("LumeView"),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(p.text_dim)
                                                    .child("偏好设置"),
                                            ),
                                    ),
                            )
                            // Navigation items
                            .child(div().flex().flex_col().gap(px(3.0)).children(
                                nav_items.into_iter().map(
                                    |(id, target, label, ico, motion, dot)| {
                                        let active = tab == target;
                                        let fg = if active { p.accent } else { p.text_muted };
                                        let prog = this.icon_anim_progress(id);
                                        div()
                                            .id(id)
                                            .h(px(36.0))
                                            .px(px(8.0))
                                            .rounded(px(8.0))
                                            .bg(if active {
                                                p.surface_active
                                            } else {
                                                rgba(0x00000000)
                                            })
                                            .border_1()
                                            .border_color(if active {
                                                p.border
                                            } else {
                                                rgba(0x00000000)
                                            })
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .cursor_pointer()
                                            .hover(move |s| {
                                                if active {
                                                    s.bg(p.surface_active)
                                                } else {
                                                    s.bg(p.surface).text_color(p.text)
                                                }
                                            })
                                            .on_hover(cx.listener(move |t, hovered, w, cx| {
                                                if *hovered {
                                                    t.trigger_icon_anim(id, w, cx);
                                                }
                                            }))
                                            .on_click(cx.listener(move |t, _, _, cx| {
                                                t.set_settings_tab(target, cx)
                                            }))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .child(
                                                        div()
                                                            .w(px(3.0))
                                                            .h(px(14.0))
                                                            .rounded(px(2.0))
                                                            .bg(if active {
                                                                p.accent
                                                            } else {
                                                                rgba(0x00000000)
                                                            }),
                                                    )
                                                    .child(icons::icon_animated(
                                                        ico, 14.0, fg, motion, prog,
                                                    ))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_weight(if active {
                                                                FontWeight::SEMIBOLD
                                                            } else {
                                                                FontWeight::MEDIUM
                                                            })
                                                            .text_color(fg)
                                                            .child(label),
                                                    ),
                                            )
                                            .when_some(dot, |el, col| {
                                                el.child(
                                                    div()
                                                        .w(px(6.0))
                                                        .h(px(6.0))
                                                        .rounded(px(999.0))
                                                        .bg(col),
                                                )
                                            })
                                    },
                                ),
                            )),
                    )
                    // Sidebar footer
                    .child(
                        div()
                            .px(px(4.0))
                            .pt(px(10.0))
                            .border_t_1()
                            .border_color(p.border)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .bg(p.surface)
                                    .text_xs()
                                    .text_color(p.text_muted)
                                    .child(format!("v{APP_VERSION}")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .px(px(5.0))
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .bg(p.surface)
                                            .border_1()
                                            .border_color(p.border)
                                            .text_xs()
                                            .text_color(p.text_muted)
                                            .child("Esc"),
                                    )
                                    .child(div().text_xs().text_color(p.text_dim).child("关闭")),
                            ),
                    ),
            )
            // Right content pane
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .bg(p.panel_bg)
                    .child(
                        div()
                            .flex_none()
                            .px(px(22.0))
                            .py(px(14.0))
                            .border_b_1()
                            .border_color(p.border)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .flex_none()
                                            .w(px(30.0))
                                            .h(px(30.0))
                                            .rounded(px(8.0))
                                            .bg(p.accent_bg)
                                            .border_1()
                                            .border_color(p.border)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(icons::icon(page_icon, 15.0, p.accent)),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.0))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(p.text)
                                                    .child(page_title),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(p.text_dim)
                                                    .child(page_subtitle),
                                            ),
                                    ),
                            )
                            .child(close_btn),
                    )
                    .when_some(render_transfer_banner(this, p, cx), |el, bar| {
                        el.child(
                            div()
                                .flex_none()
                                .px(px(22.0))
                                .py(px(10.0))
                                .bg(p.panel_bg)
                                .border_b_1()
                                .border_color(p.border)
                                .child(bar),
                        )
                    })
                    .child(
                        div()
                            .id("settings-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(22.0))
                            .py(px(16.0))
                            .flex()
                            .flex_col()
                            .gap(px(16.0))
                            .child(body_content),
                    ),
            )
    } else {
        // Compact / Portrait RDP responsive layout
        div()
            .id("settings-modal-card")
            .w(px(modal_w))
            .max_h(px(modal_h))
            .rounded(px(10.0))
            .bg(p.panel_bg)
            .border_1()
            .border_color(p.border)
            .flex()
            .flex_col()
            .overflow_hidden()
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .px(px(14.0))
                    .py(px(10.0))
                    .bg(p.chrome_bg)
                    .border_b_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child("LumeView 设置"),
                            )
                            .child(close_btn),
                    )
                    .child(
                        div().flex().flex_row().flex_wrap().gap(px(4.0)).children(
                            nav_items
                                .into_iter()
                                .map(|(id, target, label, ico, motion, dot)| {
                                    let active = tab == target;
                                    let fg = if active { p.accent } else { p.text_muted };
                                    let prog = this.icon_anim_progress(id);
                                    div()
                                        .id(id)
                                        .px(px(9.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(if active {
                                            p.surface_active
                                        } else {
                                            rgba(0x00000000)
                                        })
                                        .border_1()
                                        .border_color(if active {
                                            p.accent
                                        } else {
                                            rgba(0x00000000)
                                        })
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(5.0))
                                        .cursor_pointer()
                                        .hover(move |s| {
                                            if active {
                                                s.bg(p.surface_active)
                                            } else {
                                                s.bg(p.surface).text_color(p.text)
                                            }
                                        })
                                        .on_hover(cx.listener(move |t, hovered, w, cx| {
                                            if *hovered {
                                                t.trigger_icon_anim(id, w, cx);
                                            }
                                        }))
                                        .on_click(cx.listener(move |t, _, _, cx| {
                                            t.set_settings_tab(target, cx)
                                        }))
                                        .child(icons::icon_animated(ico, 13.0, fg, motion, prog))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(if active {
                                                    FontWeight::SEMIBOLD
                                                } else {
                                                    FontWeight::MEDIUM
                                                })
                                                .text_color(fg)
                                                .child(label),
                                        )
                                        .when_some(dot, |el, col| {
                                            el.child(
                                                div()
                                                    .w(px(5.0))
                                                    .h(px(5.0))
                                                    .rounded(px(999.0))
                                                    .bg(col),
                                            )
                                        })
                                }),
                        ),
                    ),
            )
            .when_some(render_transfer_banner(this, p, cx), |el, bar| {
                el.child(
                    div()
                        .flex_none()
                        .px(px(14.0))
                        .py(px(8.0))
                        .bg(p.panel_bg)
                        .border_b_1()
                        .border_color(p.border)
                        .child(bar),
                )
            })
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(14.0))
                    .py(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(body_content),
            )
    };

    div()
        .id("settings-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x0000008c))
        .flex()
        .items_center()
        .justify_center()
        .p(px(16.0))
        .occlude()
        .on_click(cx.listener(|t, _, _, cx| {
            cx.stop_propagation();
            t.show_settings = false;
            t.recording_shortcut = None;
            t.shortcut_conflict_msg = None;
            cx.notify();
        }))
        .child(modal_card)
}

pub(super) fn settings_section(
    title: impl Into<gpui::SharedString>,
    trailing: Option<gpui::AnyElement>,
    body: Div,
    p: Palette,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .px(px(2.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text_muted)
                        .child(title.into()),
                )
                .when_some(trailing, |el, tr| el.child(tr)),
        )
        .child(
            body.rounded(px(10.0))
                .bg(p.glass_bar)
                .border_1()
                .border_color(p.border_subtle)
                .shadow(p.top_rim_shadow())
                .overflow_hidden(),
        )
}

fn settings_status_badge(
    label: impl Into<gpui::SharedString>,
    dot_color: Rgba,
    text_color: Rgba,
    bg_color: Rgba,
) -> Div {
    div()
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(999.0))
        .bg(bg_color)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .child(div().w(px(6.0)).h(px(6.0)).rounded(px(999.0)).bg(dot_color))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(text_color)
                .child(label.into()),
        )
}

fn settings_toggle_switch(checked: bool, p: Palette) -> Div {
    div()
        .flex_none()
        .w(px(38.0))
        .h(px(21.0))
        .rounded(px(999.0))
        .p(px(2.0))
        .bg(if checked { p.accent } else { p.surface_well })
        .border_1()
        .border_color(if checked { p.accent } else { p.border_subtle })
        .shadow(if checked {
            p.top_rim_shadow()
        } else {
            p.recessed_shadow()
        })
        .flex()
        .flex_row()
        .items_center()
        .when(checked, |el| el.justify_end())
        .child(
            div()
                .w(px(15.0))
                .h(px(15.0))
                .rounded(px(999.0))
                .bg(if checked { rgb(0xffffff) } else { p.text_muted })
                .shadow(vec![gpui::BoxShadow {
                    color: rgba(0x00000038).into(),
                    offset: point(px(0.0), px(1.0)),
                    blur_radius: px(2.0),
                    spread_radius: px(0.0),
                    inset: false,
                }]),
        )
}

pub(super) fn settings_toggle_row(
    id: &'static str,
    title: impl Into<gpui::SharedString>,
    subtitle: impl Into<gpui::SharedString>,
    checked: bool,
    top_divider: bool,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px(px(14.0))
        .py(px(11.0))
        .when(top_divider, |el| {
            el.border_t_1().border_color(p.border_subtle)
        })
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(14.0))
        .cursor_pointer()
        .hover(move |s| s.bg(p.surface))
        .active(move |s| s.bg(p.surface_pressed))
        .on_click(on_click)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_dim)
                        .child(subtitle.into()),
                ),
        )
        .child(settings_toggle_switch(checked, p))
}

fn settings_control_row(
    title: impl Into<gpui::SharedString>,
    subtitle: impl Into<gpui::SharedString>,
    top_divider: bool,
    p: Palette,
    control: impl IntoElement,
) -> Div {
    div()
        .px(px(14.0))
        .py(px(11.0))
        .when(top_divider, |el| {
            el.border_t_1().border_color(p.border_subtle)
        })
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            div()
                .flex_1()
                .min_w(px(180.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_dim)
                        .child(subtitle.into()),
                ),
        )
        .child(control)
}

pub(super) fn settings_segment_group(p: Palette) -> Div {
    div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(8.0))
        .bg(p.surface_well)
        .border_1()
        .border_color(p.border_subtle)
        .shadow(p.recessed_shadow())
}

pub(super) fn settings_segment_item(
    id: impl Into<ElementId>,
    label: impl Into<gpui::SharedString>,
    active: bool,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(5.5))
        .bg(if active {
            p.surface_active
        } else {
            rgba(0x00000000)
        })
        .border_1()
        .border_color(if active {
            p.border_strong
        } else {
            rgba(0x00000000)
        })
        .when(active, |s| s.shadow(p.top_rim_shadow()))
        .text_xs()
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if active { p.accent } else { p.text_muted })
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s.bg(p.surface_active)
            } else {
                s.bg(p.surface).text_color(p.text)
            }
        })
        .active(move |s| s.bg(p.surface_pressed).shadow(p.recessed_shadow()))
        .on_click(on_click)
        .child(label.into())
}

pub(super) fn settings_btn(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    leading_icon: Option<&'static [u8]>,
    style: SettingsBtnStyle,
    enabled: bool,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let (bg, border, fg, weight) = if !enabled {
        (
            p.surface_well,
            p.border_subtle,
            p.text_dim,
            FontWeight::NORMAL,
        )
    } else {
        match style {
            SettingsBtnStyle::Primary => (p.accent, p.accent, p.accent_text, FontWeight::SEMIBOLD),
            SettingsBtnStyle::Secondary => (p.surface, p.border_strong, p.text, FontWeight::MEDIUM),
            SettingsBtnStyle::Subtle => (
                rgba(0x00000000),
                p.border_subtle,
                p.text_muted,
                FontWeight::MEDIUM,
            ),
            SettingsBtnStyle::Danger => (
                rgba(0x00000000),
                rgba(0xe11d4844),
                p.danger_hover,
                FontWeight::MEDIUM,
            ),
        }
    };

    div()
        .id(id)
        .h(px(28.0))
        .px(px(12.0))
        .rounded(px(7.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .when(enabled && style == SettingsBtnStyle::Primary, |el| {
            el.shadow(p.primary_btn_shadow())
        })
        .when(enabled && style == SettingsBtnStyle::Secondary, |el| {
            el.shadow(p.top_rim_shadow())
        })
        .flex()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .text_xs()
        .font_weight(weight)
        .text_color(fg)
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(move |s| match style {
                    SettingsBtnStyle::Primary => s.bg(p.accent).opacity(0.92),
                    SettingsBtnStyle::Secondary => {
                        s.bg(p.surface_hover).border_color(p.border_strong)
                    }
                    SettingsBtnStyle::Subtle => s
                        .bg(p.surface)
                        .border_color(p.border_strong)
                        .text_color(p.text)
                        .shadow(p.top_rim_shadow()),
                    SettingsBtnStyle::Danger => s.bg(rgba(0xe11d481a)).border_color(p.danger_hover),
                })
                .active(move |s| match style {
                    SettingsBtnStyle::Primary => s.opacity(0.82),
                    SettingsBtnStyle::Secondary | SettingsBtnStyle::Subtle => {
                        s.bg(p.surface_pressed).shadow(p.recessed_shadow())
                    }
                    SettingsBtnStyle::Danger => s.bg(rgba(0xe11d482e)),
                })
                .on_click(on_click)
        })
        .when_some(leading_icon, |el, ico| el.child(icons::icon(ico, 13.0, fg)))
        .child(label.into())
}

fn format_transfer_detail(prog: &crate::updater::TransferProgress) -> String {
    match prog.phase {
        TransferPhase::Downloading => {
            if prog.total > 0 {
                format!(
                    "{} / {} ({:.0}%)",
                    format_file_size(prog.downloaded),
                    format_file_size(prog.total),
                    prog.download_ratio() * 100.0
                )
            } else if prog.downloaded > 0 {
                format!("已下载 {}（大小未知）", format_file_size(prog.downloaded))
            } else {
                "连接中…".to_string()
            }
        }
        _ => format!("{:.0}%", prog.overall_ratio() * 100.0),
    }
}

fn render_transfer_progress_track(ratio: f32, indeterminate: bool, p: Palette) -> impl IntoElement {
    let fill = if indeterminate {
        1.0
    } else {
        ratio.clamp(0.04, 1.0)
    };
    let bar_color = if indeterminate {
        Rgba {
            r: p.accent.r,
            g: p.accent.g,
            b: p.accent.b,
            a: 0.35,
        }
    } else {
        p.accent
    };
    div()
        .w_full()
        .h(px(6.0))
        .rounded(px(3.0))
        .bg(p.chrome_bg)
        .overflow_hidden()
        .flex()
        .flex_row()
        .child(
            div()
                .h_full()
                .w(gpui::relative(fill))
                .rounded(px(3.0))
                .bg(bar_color),
        )
}

pub(super) fn render_transfer_banner(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> Option<impl IntoElement> {
    let label = this.active_transfer_label.clone()?;
    let prog = this.transfer_progress.lock().clone();
    let ratio = prog.overall_ratio();
    let detail_text = format_transfer_detail(&prog);
    let cur_step = prog.phase.step_index();
    let steps: [(u8, &str); 4] = [
        (0, "1. 下载"),
        (1, "2. 校验"),
        (2, "3. 解压"),
        (3, "4. 安装"),
    ];

    Some(
        div()
            .p(px(12.0))
            .rounded(px(10.0))
            .bg(p.accent_bg)
            .border_1()
            .border_color(p.accent)
            .flex()
            .flex_col()
            .gap(px(7.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(format!("{label} · {}", prog.stage)),
                    )
                    .child(settings_btn(
                        "set-cancel-xfer",
                        "取消",
                        None,
                        SettingsBtnStyle::Danger,
                        true,
                        p,
                        cx.listener(|t, _, _, cx| t.cancel_active_transfer(cx)),
                    )),
            )
            .child(render_transfer_progress_track(
                ratio,
                prog.phase == TransferPhase::Downloading && prog.total == 0,
                p,
            ))
            .child(
                div()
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
                            .children(steps.into_iter().map(|(idx, name)| {
                                let done = cur_step > idx;
                                let active = cur_step == idx;
                                let fg = if active {
                                    p.accent
                                } else if done {
                                    p.success
                                } else {
                                    p.text_dim
                                };
                                div()
                                    .text_xs()
                                    .font_weight(if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(fg)
                                    .child(if done {
                                        format!("✓ {name}")
                                    } else {
                                        name.to_string()
                                    })
                            })),
                    )
                    .child(div().text_xs().text_color(p.text_muted).child(detail_text)),
            ),
    )
}

pub(crate) fn render_component_inline_progress(
    this: &LumeView,
    kind: ComponentKind,
    p: Palette,
) -> Option<impl IntoElement> {
    if this.active_transfer_component != Some(kind) {
        return None;
    }
    let prog = this.transfer_progress.lock().clone();
    let ratio = prog.overall_ratio();
    let detail_text = format_transfer_detail(&prog);

    Some(
        div()
            .px(px(14.0))
            .py(px(10.0))
            .bg(p.accent_bg)
            .border_t_1()
            .border_color(p.accent)
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(prog.stage),
                    )
                    .child(div().text_xs().text_color(p.text_muted).child(detail_text)),
            )
            .child(render_transfer_progress_track(
                ratio,
                prog.phase == TransferPhase::Downloading && prog.total == 0,
                p,
            )),
    )
}

fn render_settings_tab_general(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let cur_interval = this.config.slideshow_interval_secs;
    let cur_cache = this.config.max_cache_mb;
    let start_minimal = this.config.start_minimal;
    let ui_animations = this.config.ui_animations;
    let wrap_around = this.config.wrap_around;
    let show_tree = this.config.show_folder_tree;
    let video_loop = this.config.video_loop;
    let pair_raw_jpg = this.config.pair_raw_jpg;

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(settings_section(
            "界面与浏览行为",
            None,
            div()
                .flex()
                .flex_col()
                .child(settings_control_row(
                    "打开图片默认模式",
                    "极简模式隐藏全部工具栏（底部悬停浮现），开文件夹自动进专业模式",
                    false,
                    p,
                    settings_segment_group(p)
                        .child(settings_segment_item(
                            "set-mode-minimal",
                            "极简模式",
                            start_minimal,
                            p,
                            cx.listener(|t, _, _, cx| t.set_start_minimal(true, cx)),
                        ))
                        .child(settings_segment_item(
                            "set-mode-enhanced",
                            "专业模式",
                            !start_minimal,
                            p,
                            cx.listener(|t, _, _, cx| t.set_start_minimal(false, cx)),
                        )),
                ))
                .child(settings_toggle_row(
                    "set-ui-anim",
                    "界面微动效",
                    "鼠标悬停在按钮与导航项上时播放轻快的图标微动画",
                    ui_animations,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_ui_animations(cx)),
                ))
                .child(settings_toggle_row(
                    "set-tree",
                    "专业模式显示侧边目录树",
                    "在左侧展示当前目录结构，随时可用快捷键 F 展开或收起",
                    show_tree,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_default_folder_tree(cx)),
                ))
                .child(settings_toggle_row(
                    "set-wrap",
                    "首尾循环翻页",
                    "浏览到第一张或最后一张时自动循环衔接",
                    wrap_around,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_wrap_around(cx)),
                ))
                .child(settings_toggle_row(
                    "set-vloop",
                    "视频自动循环播放",
                    "单视频播放结束后自动从头重播",
                    video_loop,
                    true,
                    p,
                    cx.listener(|t, _, w, cx| t.video_toggle_loop(w, cx)),
                ))
                .child(settings_toggle_row(
                    "set-pair-raw",
                    "联动处理同名 RAW 文件",
                    "删除、导出、归档、重命名或拖出 JPG 时同步操作同名 RAW",
                    pair_raw_jpg,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_pair_raw_jpg(cx)),
                )),
            p,
        ))
        .child(settings_section(
            "播放与解码缓存",
            Some(
                settings_status_badge(
                    format!(
                        "已用 {:.0} MB · {} 张",
                        this.cache.cache_usage_mb(),
                        this.cache.cached_count()
                    ),
                    p.accent,
                    p.text_muted,
                    p.surface,
                )
                .into_any_element(),
            ),
            div()
                .flex()
                .flex_col()
                .child(settings_control_row(
                    "幻灯片播放间隔",
                    "自动轮播时每张图片的停留时间",
                    false,
                    p,
                    settings_segment_group(p).children(
                        [1.0_f32, 2.0, 3.0, 5.0, 10.0].into_iter().map(|s| {
                            let active = (cur_interval - s).abs() < 0.1;
                            settings_segment_item(
                                ElementId::named_usize("set-slide", s as usize),
                                format!("{s:.0}s"),
                                active,
                                p,
                                cx.listener(move |t, _, _, cx| t.set_slideshow_interval(s, cx)),
                            )
                        }),
                    ),
                ))
                .child(settings_control_row(
                    "内存图像缓存上限",
                    "预解码相邻图片的常驻内存额度，越大连翻越顺滑",
                    true,
                    p,
                    settings_segment_group(p).children(
                        [256usize, 512, 1024, 2048].into_iter().map(|mb| {
                            let label = if mb >= 1024 {
                                format!("{} GB", mb / 1024)
                            } else {
                                format!("{mb} MB")
                            };
                            settings_segment_item(
                                ElementId::named_usize("set-cache", mb),
                                label,
                                cur_cache == mb,
                                p,
                                cx.listener(move |t, _, _, cx| t.set_max_cache_mb(mb, cx)),
                            )
                        }),
                    ),
                )),
            p,
        ))
}

fn render_settings_tab_file_assoc(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    use crate::file_assoc::FileAssocScope;

    let registered = this.file_assoc_registered;
    let busy = this.file_assoc_busy;
    let ctx_menu = this.context_menu_registered;
    let inc_raw = this.config.file_assoc_include_raw;
    let inc_vid = this.config.file_assoc_include_video;
    let scope = this.config.file_assoc_scope;

    let reg_count =
        crate::file_assoc::extensions_for_registration_detailed(inc_raw, inc_vid, scope).len();
    let total_statuses = this.format_assoc_statuses.len();
    let owned_statuses = this
        .format_assoc_statuses
        .iter()
        .filter(|s| s.is_lumeview)
        .count();

    let (img_n, raw_n, vid_n) = match scope {
        FileAssocScope::Core => (4usize, 4usize, 3usize),
        FileAssocScope::Common => (11usize, 8usize, 7usize),
        FileAssocScope::Full => (30usize, 19usize, 20usize),
    };

    let reg_status_badge = if registered {
        settings_status_badge("已注册", p.success, p.success, p.accent_bg)
    } else {
        settings_status_badge("未注册", p.text_dim, p.text_muted, p.surface)
    };

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        // Section 1: Instant Explorer Context Menu
        .child(settings_section(
            "资源管理器右键菜单",
            Some(
                if ctx_menu {
                    settings_status_badge("已启用", p.success, p.success, p.accent_bg)
                } else {
                    settings_status_badge("未启用", p.text_dim, p.text_muted, p.surface)
                }
                .into_any_element(),
            ),
            div().flex().flex_col().child(settings_toggle_row(
                "set-ctx-menu",
                "添加右键「用 LumeView 查看 / 播放 / 浏览」",
                "在图片、视频及文件夹右键菜单中添加快捷入口，一键即时生效",
                ctx_menu,
                false,
                p,
                cx.listener(|t, _, _, cx| t.toggle_context_menu(cx)),
            )),
            p,
        ))
        // Section 2: Default App Registration (clean per-user HKCU)
        .child(settings_section(
            "系统默认打开方式",
            Some(reg_status_badge.into_any_element()),
            div()
                .flex()
                .flex_col()
                .child(settings_control_row(
                    "注册格式范围",
                    format!("当前基础图片 {img_n} 项，范围越精简点选越快"),
                    false,
                    p,
                    settings_segment_group(p)
                        .child(settings_segment_item(
                            "set-assoc-core",
                            "极速核心",
                            scope == FileAssocScope::Core,
                            p,
                            cx.listener(|t, _, _, cx| {
                                t.set_file_assoc_scope(FileAssocScope::Core, cx)
                            }),
                        ))
                        .child(settings_segment_item(
                            "set-assoc-compact",
                            "常用精简",
                            scope == FileAssocScope::Common,
                            p,
                            cx.listener(|t, _, _, cx| {
                                t.set_file_assoc_scope(FileAssocScope::Common, cx)
                            }),
                        ))
                        .child(settings_segment_item(
                            "set-assoc-all",
                            "全量",
                            scope == FileAssocScope::Full,
                            p,
                            cx.listener(|t, _, _, cx| {
                                t.set_file_assoc_scope(FileAssocScope::Full, cx)
                            }),
                        )),
                ))
                .child(settings_toggle_row(
                    "set-assoc-raw",
                    format!("包含相机 RAW（{raw_n} 项）"),
                    "ARW / CR2 / CR3 / NEF / DNG 等主流相机原片",
                    inc_raw,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_file_assoc_raw(cx)),
                ))
                .child(settings_toggle_row(
                    "set-assoc-vid",
                    format!("包含视频格式（{vid_n} 项）"),
                    "MP4 / MKV / MOV 等常用视频容器",
                    inc_vid,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_file_assoc_video(cx)),
                ))
                // Clean single-row action footer
                .child(
                    div()
                        .px(px(14.0))
                        .py(px(11.0))
                        .bg(p.chrome_bg)
                        .border_t_1()
                        .border_color(p.border)
                        .flex()
                        .flex_col()
                        .gap(px(7.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(settings_btn(
                                    "set-reg-open",
                                    if busy {
                                        "处理中…".to_string()
                                    } else {
                                        format!("注册 {reg_count} 项并打开默认应用")
                                    },
                                    None,
                                    SettingsBtnStyle::Primary,
                                    !busy,
                                    p,
                                    cx.listener(|t, _, _, cx| t.register_default_app(true, cx)),
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(settings_btn(
                                            "set-open-only",
                                            "打开系统设置",
                                            None,
                                            SettingsBtnStyle::Subtle,
                                            true,
                                            p,
                                            cx.listener(|t, _, _, cx| {
                                                t.open_default_apps_settings(cx)
                                            }),
                                        ))
                                        .when(registered, |el| {
                                            el.child(settings_btn(
                                                "set-unreg",
                                                "取消注册",
                                                None,
                                                SettingsBtnStyle::Danger,
                                                !busy,
                                                p,
                                                cx.listener(|t, _, _, cx| {
                                                    t.unregister_default_app(cx)
                                                }),
                                            ))
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_dim)
                                .child("受 Windows 11 限制，注册后需在弹出的系统设置页点选确认。"),
                        ),
                ),
            p,
        ))
        // Section 3: Live format ownership grid
        .child(settings_section(
            format!("实时接管状态（{owned_statuses} / {total_statuses} 已设为默认）"),
            Some(
                settings_btn(
                    "set-assoc-refresh",
                    "刷新",
                    Some(icons::REFRESH),
                    SettingsBtnStyle::Subtle,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| {
                        t.refresh_file_assoc_status(cx);
                        t.show_toast("已刷新系统默认关联状态", cx);
                    }),
                )
                .into_any_element(),
            ),
            div()
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .when(
                    this.format_assoc_statuses.is_empty() && this.file_assoc_probing,
                    |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(p.text_dim)
                                .child("正在后台检测系统默认关联状态…"),
                        )
                    },
                )
                .when(!this.format_assoc_statuses.is_empty(), |el| {
                    el.child(
                        div().flex().flex_row().flex_wrap().gap(px(6.0)).children(
                            this.format_assoc_statuses
                                .iter()
                                .enumerate()
                                .map(|(i, st)| {
                                    let owned = st.is_lumeview;
                                    let app_short: String =
                                        st.current_app.chars().take(10).collect();
                                    div()
                                        .id(ElementId::named_usize("assoc-st", i))
                                        .px(px(8.0))
                                        .py(px(4.0))
                                        .rounded(px(6.0))
                                        .bg(if owned { p.accent_bg } else { p.chrome_bg })
                                        .border_1()
                                        .border_color(if owned { p.success } else { p.border })
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.0))
                                        .text_xs()
                                        .when(!owned, |el| {
                                            el.cursor_pointer()
                                                .hover(move |s| s.bg(p.surface_hover))
                                                .on_click(cx.listener(|t, _, _, cx| {
                                                    t.register_default_app(true, cx);
                                                }))
                                        })
                                        .child(
                                            div()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(if owned { p.success } else { p.text })
                                                .child(if owned {
                                                    format!("✓ .{}", st.ext.to_ascii_uppercase())
                                                } else {
                                                    format!(".{}", st.ext.to_ascii_uppercase())
                                                }),
                                        )
                                        .when(!owned, |el| {
                                            el.child(
                                                div()
                                                    .text_color(p.text_dim)
                                                    .child(format!("· {app_short}")),
                                            )
                                        })
                                }),
                        ),
                    )
                })
                .when(owned_statuses < total_statuses, |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(p.text_dim)
                            .child("点击灰色后缀可跳转系统默认应用页确认。"),
                    )
                }),
            p,
        ))
}

fn render_settings_tab_video_components(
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

fn render_settings_tab_about_update(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let busy = this.active_transfer_label.is_some();
    let app_icon = this.app_icon.clone();

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        // Hero card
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
                        .p(px(16.0))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(12.0))
                                .when_some(app_icon, |el, ico| {
                                    el.child(
                                        img(ico)
                                            .w(px(44.0))
                                            .h(px(44.0))
                                            .rounded(px(10.0))
                                            .object_fit(ObjectFit::Contain),
                                    )
                                })
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .text_base()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(p.text)
                                                        .child("LumeView"),
                                                )
                                                .child(
                                                    div()
                                                        .px(px(6.0))
                                                        .py(px(1.0))
                                                        .rounded(px(999.0))
                                                        .bg(p.accent_bg)
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(p.accent)
                                                        .child(format!("v{APP_VERSION}")),
                                                )
                                                .child(
                                                    div()
                                                        .px(px(6.0))
                                                        .py(px(1.0))
                                                        .rounded(px(999.0))
                                                        .bg(p.chrome_bg)
                                                        .text_xs()
                                                        .text_color(p.text_dim)
                                                        .child("MIT"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.text_muted)
                                                .child("轻量高性能 GPU 图片、相机 RAW 与视频浏览器"),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(settings_btn(
                                    "set-open-repo",
                                    "GitHub ↗",
                                    None,
                                    SettingsBtnStyle::Secondary,
                                    true,
                                    p,
                                    cx.listener(|t, _, _, cx| t.open_external_url(APP_REPO_URL, cx)),
                                ))
                                .child(settings_btn(
                                    "set-open-releases",
                                    "发行版 ↗",
                                    None,
                                    SettingsBtnStyle::Subtle,
                                    true,
                                    p,
                                    cx.listener(|t, _, _, cx| {
                                        t.open_external_url(APP_RELEASES_URL, cx)
                                    }),
                                )),
                        ),
                )
                .child(
                    div()
                        .px(px(16.0))
                        .py(px(9.0))
                        .bg(p.chrome_bg)
                        .border_t_1()
                        .border_color(p.border)
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(16.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_dim)
                                .child("渲染引擎：Rust + GPUI (Direct3D 11)"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_dim)
                                .child("形态：单文件便携版"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_dim)
                                .child("网络策略：零后台常驻"),
                        ),
                ),
        )
        // Version Update Section
        .child(settings_section(
            "版本更新（GitHub Releases）",
            Some(
                settings_status_badge(
                    "仅手动按需检查",
                    p.accent,
                    p.text_muted,
                    p.surface,
                )
                .into_any_element(),
            ),
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .p(px(14.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_muted)
                                .child("启动时绝不联网或驻留后台服务；点击检查后通过 Windows 原生 WinHTTP（自动跟随系统代理）查询新版本，下载后自动校验 SHA-256。"),
                        )
                        .when_some(this.app_release.as_ref(), |el, rel| {
                            let status_line = if rel.is_newer {
                                format!(
                                    "发现新版本 {}（发布于 {} · {}）",
                                    rel.tag_name,
                                    rel.published_at,
                                    if rel.asset_size > 0 {
                                        format_file_size(rel.asset_size)
                                    } else {
                                        "查看发布页".to_string()
                                    }
                                )
                            } else {
                                format!(
                                    "✓ 当前已是最新版本（最新发行版 {} · {}）",
                                    rel.tag_name, rel.published_at
                                )
                            };
                            el.child(
                                div()
                                    .p(px(10.0))
                                    .rounded(px(8.0))
                                    .bg(p.chrome_bg)
                                    .border_1()
                                    .border_color(if rel.is_newer { p.accent } else { p.border })
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if rel.is_newer {
                                                p.accent
                                            } else {
                                                p.success
                                            })
                                            .child(status_line),
                                    )
                                    .when(!rel.notes_blocks.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .id("release-notes-scroll")
                                                .max_h(px(210.0))
                                                .overflow_y_scroll()
                                                .pt(px(6.0))
                                                .pr(px(6.0))
                                                .border_t_1()
                                                .border_color(p.border)
                                                .flex()
                                                .flex_col()
                                                .gap(px(5.0))
                                                .children(rel.notes_blocks.iter().enumerate().map(
                                                    |(idx, block)| match block {
                                                        ReleaseNoteBlock::Heading { level, text } => {
                                                            div()
                                                                .pt(px(if idx > 0 { 4.0 } else { 0.0 }))
                                                                .text_xs()
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(if *level <= 2 {
                                                                    p.text
                                                                } else {
                                                                    p.accent
                                                                })
                                                                .child(text.clone())
                                                                .into_any_element()
                                                        }
                                                        ReleaseNoteBlock::Bullet {
                                                            indent,
                                                            lead,
                                                            text,
                                                        } => div()
                                                            .pl(px((*indent as f32) * 12.0))
                                                            .flex()
                                                            .flex_row()
                                                            .items_start()
                                                            .gap(px(6.0))
                                                            .child(
                                                                div()
                                                                    .flex_none()
                                                                    .text_xs()
                                                                    .text_color(if *indent == 0 {
                                                                        p.accent
                                                                    } else {
                                                                        p.text_dim
                                                                    })
                                                                    .child(if *indent == 0 {
                                                                        "•"
                                                                    } else {
                                                                        "◦"
                                                                    }),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .flex()
                                                                    .flex_col()
                                                                    .gap(px(1.0))
                                                                    .when_some(
                                                                        lead.as_ref(),
                                                                        |el, l| {
                                                                            el.child(
                                                                                div()
                                                                                    .text_xs()
                                                                                    .font_weight(
                                                                                        FontWeight::SEMIBOLD,
                                                                                    )
                                                                                    .text_color(
                                                                                        p.text,
                                                                                    )
                                                                                    .child(
                                                                                        l.clone(),
                                                                                    ),
                                                                            )
                                                                        },
                                                                    )
                                                                    .when(!text.is_empty(), |el| {
                                                                        el.child(
                                                                            div()
                                                                                .text_xs()
                                                                                .text_color(
                                                                                    p.text_muted,
                                                                                )
                                                                                .child(
                                                                                    text.clone(),
                                                                                ),
                                                                        )
                                                                    }),
                                                            )
                                                            .into_any_element(),
                                                        ReleaseNoteBlock::Paragraph { text } => {
                                                            div()
                                                                .text_xs()
                                                                .text_color(p.text_muted)
                                                                .child(text.clone())
                                                                .into_any_element()
                                                        }
                                                        ReleaseNoteBlock::CodeBlock { lines } => {
                                                            div()
                                                                .px(px(8.0))
                                                                .py(px(5.0))
                                                                .rounded(px(5.0))
                                                                .bg(p.panel_bg)
                                                                .border_1()
                                                                .border_color(p.border)
                                                                .text_xs()
                                                                .text_color(p.text)
                                                                .child(lines.join("\n"))
                                                                .into_any_element()
                                                        }
                                                    },
                                                )),
                                        )
                                    }),
                            )
                        })
                        .when_some(this.app_update_error.as_ref(), |el, err| {
                            el.child(div().text_xs().text_color(p.danger_hover).child(err.clone()))
                        }),
                )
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
                                    "set-app-check",
                                    if this.app_update_checking {
                                        "检查中…"
                                    } else {
                                        "检查新版本"
                                    },
                                    Some(icons::REFRESH),
                                    if this.app_release.is_none() {
                                        SettingsBtnStyle::Primary
                                    } else {
                                        SettingsBtnStyle::Secondary
                                    },
                                    !this.app_update_checking && !busy,
                                    p,
                                    cx.listener(|t, _, _, cx| t.check_app_update(cx)),
                                ))
                                .when_some(
                                    this.app_release
                                        .as_ref()
                                        .filter(|r| r.is_newer && r.asset_url.is_some()),
                                    |el, rel| {
                                        el.child(settings_btn(
                                            "set-app-dl",
                                            format!("下载并准备更新 {}", rel.tag_name),
                                            None,
                                            SettingsBtnStyle::Primary,
                                            !busy,
                                            p,
                                            cx.listener(|t, _, w, cx| {
                                                t.start_app_update_download(w, cx)
                                            }),
                                        ))
                                    },
                                )
                                .when_some(this.staged_app_update.as_ref(), |el, staged| {
                                    let label = match staged {
                                        StagedAppUpdate::ReadyToRestart { .. } => "立即替换并重启",
                                        StagedAppUpdate::ManualFolder { .. } => "打开更新文件夹",
                                    };
                                    el.child(settings_btn(
                                        "set-app-apply",
                                        label,
                                        None,
                                        SettingsBtnStyle::Primary,
                                        true,
                                        p,
                                        cx.listener(|t, _, _, cx| t.apply_staged_app_update(cx)),
                                    ))
                                }),
                        )
                        .when_some(this.app_release.as_ref(), |el, rel| {
                            let url = rel.html_url.clone();
                            el.child(settings_btn(
                                "set-app-rel-web",
                                "本次发布页 ↗",
                                None,
                                SettingsBtnStyle::Subtle,
                                true,
                                p,
                                cx.listener(move |t, _, _, cx| t.open_external_url(&url, cx)),
                            ))
                        }),
                ),
            p,
        ))
}
