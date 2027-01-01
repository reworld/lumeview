use super::*;

pub(super) fn render_settings_tab_about_update(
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
                                                .child(tr(
                                                    "轻量高性能 GPU 图片、相机 RAW 与视频浏览器",
                                                    "Lightweight GPU Image, Camera RAW & Video Viewer",
                                                )),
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
                                    tr("发行版 ↗", "Releases ↗"),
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
                                .child(tr(
                                    "渲染引擎：Rust + GPUI (Direct3D 11)",
                                    "Engine: Rust + GPUI (Direct3D 11)",
                                )),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_dim)
                                .child(tr("形态：单文件便携版", "Format: Single Portable EXE")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_dim)
                                .child(tr("网络策略：零后台常驻", "Network: Zero Background Daemons")),
                        ),
                ),
        )
        // Version Update Section
        .child(settings_section(
            tr("版本更新（GitHub Releases）", "Updates (GitHub Releases)"),
            Some(
                settings_status_badge(
                    tr("仅手动按需检查", "Manual On-Demand Only"),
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
                                .child(tr(
                                    "启动时绝不联网或驻留后台服务；点击检查后通过 Windows 原生 WinHTTP（自动跟随系统代理）查询新版本，下载后自动校验 SHA-256。",
                                    "Never connects on startup or runs background services. Clicking Check queries GitHub Releases via native WinHTTP (using system proxy) and verifies SHA-256.",
                                )),
                        )
                        .when_some(this.app_release.as_ref(), |el, rel| {
                            let status_line = if rel.is_newer {
                                let size_str = if rel.asset_size > 0 {
                                    format_file_size(rel.asset_size)
                                } else {
                                    tr("查看发布页", "View release page").to_string()
                                };
                                if is_en() {
                                    format!(
                                        "New version {} available (published {} · {size_str})",
                                        rel.tag_name, rel.published_at
                                    )
                                } else {
                                    format!(
                                        "发现新版本 {}（发布于 {} · {size_str}）",
                                        rel.tag_name, rel.published_at
                                    )
                                }
                            } else if is_en() {
                                format!(
                                    "✓ Up to date (latest release {} · {})",
                                    rel.tag_name, rel.published_at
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
                                        tr("检查中…", "Checking…")
                                    } else {
                                        tr("检查新版本", "Check for Updates")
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
                                            if is_en() {
                                                format!("Download Update {}", rel.tag_name)
                                            } else {
                                                format!("下载并准备更新 {}", rel.tag_name)
                                            },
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
                                        StagedAppUpdate::ReadyToRestart { .. } => {
                                            tr("立即替换并重启", "Replace & Restart Now")
                                        }
                                        StagedAppUpdate::ManualFolder { .. } => {
                                            tr("打开更新文件夹", "Open Update Folder")
                                        }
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
                                tr("本次发布页 ↗", "Release Notes ↗"),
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
