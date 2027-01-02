use super::*;

mod about;
mod components;
mod file_assoc;
mod general;
mod shortcuts;
mod video;

use about::render_settings_tab_about_update;
pub(crate) use components::render_component_inline_progress;
use components::*;
pub(super) use components::{
    render_transfer_banner, settings_btn, settings_section, settings_segment_group,
    settings_segment_item, settings_toggle_row,
};
use file_assoc::render_settings_tab_file_assoc;
use general::render_settings_tab_general;
use shortcuts::render_settings_tab_shortcuts;
use video::render_settings_tab_video_components;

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
    let ytdlp_has_update = cs
        .ytdlp_managed
        .as_ref()
        .zip(this.ytdlp_release.as_ref())
        .is_some_and(|(m, r)| m.tag != r.tag_name || m.asset_name != r.asset_name);

    // Actionable-only nav dots: silent when configured & up-to-date; amber when unconfigured;
    // accent blue when a newer update is detected.
    let video_dot: Option<Rgba> = if mpv_has_update || ff_has_update || ytdlp_has_update {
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
            tr("浏览与性能", "General"),
            icons::SLIDERS,
            icons::IconMotion::SlidersGlide,
            None,
        ),
        (
            "stab-keys",
            SettingsTab::Shortcuts,
            tr("快捷键", "Shortcuts"),
            icons::KEYBOARD,
            icons::IconMotion::NudgeUp,
            custom_shortcuts_dot,
        ),
        (
            "stab-assoc",
            SettingsTab::FileAssoc,
            tr("文件关联", "File Assoc"),
            icons::LINK_FILE,
            icons::IconMotion::CheckBounce,
            assoc_dot,
        ),
        (
            "stab-vid",
            SettingsTab::VideoComponents,
            tr("视频与组件", "Video & Deps"),
            icons::FILM,
            icons::IconMotion::FilmScroll,
            video_dot,
        ),
        (
            "stab-upd",
            SettingsTab::AboutUpdate,
            tr("关于与更新", "About & Update"),
            icons::INFO,
            icons::IconMotion::NudgeUp,
            update_dot,
        ),
    ];

    let (page_title, page_subtitle, page_icon) = match tab {
        SettingsTab::General => (
            tr("浏览与性能", "General & Performance"),
            tr(
                "控制默认面板布局、微动效、翻页循环与解码缓存",
                "Language, default layout, animations, wrap-around & decode cache",
            ),
            icons::SLIDERS,
        ),
        SettingsTab::Shortcuts => (
            tr("快捷键", "Keyboard Shortcuts"),
            tr(
                "自定义全局与浏览快捷键，自动检测冲突并即时同步帮助面板",
                "Customize global and viewer shortcuts with automatic conflict detection",
            ),
            icons::KEYBOARD,
        ),
        SettingsTab::FileAssoc => (
            tr("文件关联", "File Associations"),
            tr(
                "管理右键快捷菜单与 Windows 默认打开方式",
                "Manage Explorer context menus and Windows default app registration",
            ),
            icons::LINK_FILE,
        ),
        SettingsTab::VideoComponents => (
            tr("视频与组件", "Video & Components"),
            tr(
                "配置视频播放引擎、HDR 策略与按需可选外部组件",
                "Configure video engine, HDR policy, and optional external components",
            ),
            icons::FILM,
        ),
        SettingsTab::AboutUpdate => (
            tr("关于与更新", "About & Updates"),
            tr(
                "应用信息与 GitHub Releases 手动按需版本更新",
                "App info and on-demand manual updates via GitHub Releases",
            ),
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
            tr("关闭设置 (Esc)", "Close Settings (Esc)"),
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
        SettingsTab::Shortcuts => render_settings_tab_shortcuts(this, p, cx).into_any_element(),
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
                                                    .child(tr("偏好设置", "Preferences")),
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
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(p.text_dim)
                                            .child(tr("关闭", "Close")),
                                    ),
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
                                    .child(tr("LumeView 设置", "LumeView Settings")),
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
