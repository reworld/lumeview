use super::*;

pub(super) fn render_settings_tab_file_assoc(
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
        settings_status_badge(
            tr("已注册", "Registered"),
            p.success,
            p.success,
            p.accent_bg,
        )
    } else {
        settings_status_badge(
            tr("未注册", "Not Registered"),
            p.text_dim,
            p.text_muted,
            p.surface,
        )
    };

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        // Section 1: Instant Explorer Context Menu
        .child(settings_section(
            tr("资源管理器右键菜单", "Explorer Context Menu"),
            Some(
                if ctx_menu {
                    settings_status_badge(
                        tr("已启用", "Enabled"),
                        p.success,
                        p.success,
                        p.accent_bg,
                    )
                } else {
                    settings_status_badge(
                        tr("未启用", "Disabled"),
                        p.text_dim,
                        p.text_muted,
                        p.surface,
                    )
                }
                .into_any_element(),
            ),
            div().flex().flex_col().child(settings_toggle_row(
                "set-ctx-menu",
                tr(
                    "添加右键「用 LumeView 查看 / 播放 / 浏览」",
                    "Add \"Open / Play / Browse with LumeView\" context menu",
                ),
                tr(
                    "在图片、视频及文件夹右键菜单中添加快捷入口，一键即时生效",
                    "Add right-click entries for images, videos, and folders (takes effect instantly)",
                ),
                ctx_menu,
                false,
                p,
                cx.listener(|t, _, _, cx| t.toggle_context_menu(cx)),
            )),
            p,
        ))
        // Section 2: Default App Registration (clean per-user HKCU)
        .child(settings_section(
            tr("系统默认打开方式", "Windows Default App Registration"),
            Some(reg_status_badge.into_any_element()),
            div()
                .flex()
                .flex_col()
                .child(settings_control_row(
                    tr("注册格式范围", "Format Scope"),
                    if is_en() {
                        format!("{img_n} base image formats — smaller scope is faster to confirm")
                    } else {
                        format!("当前基础图片 {img_n} 项，范围越精简点选越快")
                    },
                    false,
                    p,
                    settings_segment_group(p)
                        .child(settings_segment_item(
                            "set-assoc-core",
                            tr("极速核心", "Core"),
                            scope == FileAssocScope::Core,
                            p,
                            cx.listener(|t, _, _, cx| {
                                t.set_file_assoc_scope(FileAssocScope::Core, cx)
                            }),
                        ))
                        .child(settings_segment_item(
                            "set-assoc-compact",
                            tr("常用精简", "Common"),
                            scope == FileAssocScope::Common,
                            p,
                            cx.listener(|t, _, _, cx| {
                                t.set_file_assoc_scope(FileAssocScope::Common, cx)
                            }),
                        ))
                        .child(settings_segment_item(
                            "set-assoc-all",
                            tr("全量", "Full"),
                            scope == FileAssocScope::Full,
                            p,
                            cx.listener(|t, _, _, cx| {
                                t.set_file_assoc_scope(FileAssocScope::Full, cx)
                            }),
                        )),
                ))
                .child(settings_toggle_row(
                    "set-assoc-raw",
                    if is_en() {
                        format!("Include Camera RAW ({raw_n} formats)")
                    } else {
                        format!("包含相机 RAW（{raw_n} 项）")
                    },
                    tr(
                        "ARW / CR2 / CR3 / NEF / DNG 等主流相机原片",
                        "ARW / CR2 / CR3 / NEF / DNG and major camera RAW formats",
                    ),
                    inc_raw,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_file_assoc_raw(cx)),
                ))
                .child(settings_toggle_row(
                    "set-assoc-vid",
                    if is_en() {
                        format!("Include Video Formats ({vid_n} formats)")
                    } else {
                        format!("包含视频格式（{vid_n} 项）")
                    },
                    tr(
                        "MP4 / MKV / MOV 等常用视频容器",
                        "MP4 / MKV / MOV and common video containers",
                    ),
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
                                        tr("处理中…", "Working…").to_string()
                                    } else if is_en() {
                                        format!("Register {reg_count} & Open Default Apps")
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
                                            tr("打开系统设置", "Open Windows Settings"),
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
                                                tr("取消注册", "Unregister"),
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
                                .child(tr(
                                    "受 Windows 11 限制，注册后需在弹出的系统设置页点选确认。",
                                    "Due to Windows 11 policy, confirm defaults in the System Settings page after registering.",
                                )),
                        ),
                ),
            p,
        ))
        // Section 3: Live format ownership grid
        .child(settings_section(
            if is_en() {
                format!("Live Association Status ({owned_statuses} / {total_statuses} set as default)")
            } else {
                format!("实时接管状态（{owned_statuses} / {total_statuses} 已设为默认）")
            },
            Some(
                settings_btn(
                    "set-assoc-refresh",
                    tr("刷新", "Refresh"),
                    Some(icons::REFRESH),
                    SettingsBtnStyle::Subtle,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| {
                        t.refresh_file_assoc_status(cx);
                        t.show_toast(
                            tr(
                                "已刷新系统默认关联状态",
                                "Refreshed Windows file association status",
                            ),
                            cx,
                        );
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
                                .child(tr(
                                    "正在后台检测系统默认关联状态…",
                                    "Probing Windows default app associations…",
                                )),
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
                            .child(tr(
                                "点击灰色后缀可跳转系统默认应用页确认。",
                                "Click any gray extension to open Windows Default Apps and assign it.",
                            )),
                    )
                }),
            p,
        ))
}
