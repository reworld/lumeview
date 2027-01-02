use super::*;

pub(super) fn render_quick_archive_overlay(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let move_mode = this.config.quick_archive_move;
    let pair_raw = this.config.pair_raw_jpg;
    let dirs = this.config.quick_archive_dirs.clone();
    let cur_name = this
        .current_entry()
        .map(|e| e.name.clone())
        .unwrap_or_else(|| tr("未选中文件", "No file selected").to_string());

    div()
        .id("quick-archive-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x0000006e))
        .flex()
        .items_center()
        .justify_center()
        .p(px(20.0))
        .occlude()
        .on_click(cx.listener(|t, _, _, cx| {
            cx.stop_propagation();
            t.show_quick_archive = false;
            cx.notify();
        }))
        .child(
            div()
                .id("quick-archive-card")
                .w(px(500.0))
                .max_w_full()
                .max_h_full()
                .p(px(18.0))
                .rounded(px(10.0))
                .bg(p.panel_bg)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(12.0))
                .occlude()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .pb(px(8.0))
                        .border_b_1()
                        .border_color(p.border)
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
                                        .child(tr(
                                            "快捷归档面板 (按 1–9 瞬间归档)",
                                            "Quick Archive (Press 1–9)",
                                        )),
                                )
                                .child(div().text_xs().text_color(p.text_dim).child(if is_en() {
                                    format!("Current file: {cur_name}")
                                } else {
                                    format!("当前文件：{cur_name}")
                                })),
                        )
                        .child(
                            div()
                                .id("qa-close")
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .text_xs()
                                .text_color(p.text_muted)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                                .on_click(cx.listener(|t, _, _, cx| {
                                    t.show_quick_archive = false;
                                    cx.notify();
                                }))
                                .child(tr("关闭 (Esc)", "Close (Esc)")),
                        ),
                )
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
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(filter_chip(
                                    "qa-mode-copy",
                                    tr("复制模式", "Copy Mode"),
                                    !move_mode,
                                    p,
                                    cx.listener(|t, _, _, cx| {
                                        if t.config.quick_archive_move {
                                            t.toggle_quick_archive_move(cx);
                                        }
                                    }),
                                ))
                                .child(filter_chip(
                                    "qa-mode-move",
                                    tr("移动模式", "Move Mode"),
                                    move_mode,
                                    p,
                                    cx.listener(|t, _, _, cx| {
                                        if !t.config.quick_archive_move {
                                            t.toggle_quick_archive_move(cx);
                                        }
                                    }),
                                )),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(if pair_raw {
                                    p.badge_compare
                                } else {
                                    p.text_dim
                                })
                                .child(if pair_raw {
                                    tr("Tab 切模式 · 已联动同名 RAW", "Tab to switch · RAW paired")
                                } else {
                                    tr("Tab 切模式", "Tab to switch")
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .children((0..9usize).map(|slot| {
                            let existing = dirs.get(slot).cloned();
                            let short_name = existing.as_ref().map(|s| {
                                std::path::Path::new(s)
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .filter(|n| !n.is_empty())
                                    .unwrap_or_else(|| s.clone())
                            });
                            let has_dir = existing.is_some();
                            div()
                                .id(ElementId::named_usize("qa-slot", slot))
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(p.surface)
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover))
                                .on_click(cx.listener(move |t, _, w, cx| {
                                    t.quick_archive_run_slot(slot, w, cx);
                                }))
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .w(px(20.0))
                                                .h(px(20.0))
                                                .rounded(px(4.0))
                                                .bg(if has_dir {
                                                    p.surface_active
                                                } else {
                                                    p.chrome_bg
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(if has_dir {
                                                    p.accent
                                                } else {
                                                    p.text_dim
                                                })
                                                .child(format!("{}", slot + 1)),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .flex_1()
                                                .truncate()
                                                .text_xs()
                                                .text_color(if has_dir {
                                                    p.text
                                                } else {
                                                    p.text_dim
                                                })
                                                .child(match (short_name, existing) {
                                                    (Some(sn), Some(full)) => {
                                                        format!("{sn}  ({full})")
                                                    }
                                                    _ => tr(
                                                        "点击绑定目标文件夹…",
                                                        "Click to bind destination folder…",
                                                    )
                                                    .to_string(),
                                                }),
                                        ),
                                )
                                .when(has_dir, |el| {
                                    el.child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .id(ElementId::named_usize("qa-rebind", slot))
                                                    .px(px(6.0))
                                                    .py(px(2.0))
                                                    .rounded(px(4.0))
                                                    .text_xs()
                                                    .text_color(p.text_muted)
                                                    .hover(move |s| {
                                                        s.bg(p.chrome_bg).text_color(p.text)
                                                    })
                                                    .on_click(cx.listener(move |t, _, w, cx| {
                                                        cx.stop_propagation();
                                                        t.quick_archive_bind_slot(slot, w, cx);
                                                    }))
                                                    .child(tr("更改", "Change")),
                                            )
                                            .child(
                                                div()
                                                    .id(ElementId::named_usize("qa-del", slot))
                                                    .px(px(5.0))
                                                    .py(px(2.0))
                                                    .rounded(px(4.0))
                                                    .text_xs()
                                                    .text_color(p.text_dim)
                                                    .hover(move |s| {
                                                        s.bg(p.chrome_bg).text_color(p.danger_hover)
                                                    })
                                                    .on_click(cx.listener(move |t, _, _, cx| {
                                                        cx.stop_propagation();
                                                        t.quick_archive_clear_slot(slot, cx);
                                                    }))
                                                    .child("×"),
                                            ),
                                    )
                                })
                        })),
                ),
        )
}

fn split_ime_text<'a>(
    text: &'a str,
    marked: Option<&std::ops::Range<usize>>,
) -> (&'a str, Option<&'a str>, &'a str) {
    if let Some(r) = marked
        && r.start < r.end
        && r.end <= text.len()
        && text.is_char_boundary(r.start)
        && text.is_char_boundary(r.end)
    {
        (
            &text[..r.start],
            Some(&text[r.start..r.end]),
            &text[r.end..],
        )
    } else {
        (text, None, "")
    }
}

pub(super) fn render_rename_overlay(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let ext_suffix = if this.rename_ext.is_empty() {
        String::new()
    } else {
        format!(".{}", this.rename_ext)
    };
    let has_raw = this.config.pair_raw_jpg
        && this
            .current_entry()
            .is_some_and(|e| e.companion_raw.is_some());
    let (pre, marked, post) = split_ime_text(&this.rename_stem, this.ime_marked_range.as_ref());
    let pre = pre.to_string();
    let marked = marked.map(str::to_string);
    let post = post.to_string();
    let ime_focus = this.focus_handle.clone();
    let ime_entity = cx.entity().clone();

    div()
        .id("rename-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000072))
        .flex()
        .items_center()
        .justify_center()
        .p(px(20.0))
        .occlude()
        .on_click(cx.listener(|t, _, _, cx| {
            cx.stop_propagation();
            t.cancel_rename(cx);
        }))
        .child(
            div()
                .id("rename-card")
                .w(px(440.0))
                .max_w_full()
                .p(px(18.0))
                .rounded(px(10.0))
                .bg(p.panel_bg)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(12.0))
                .occlude()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(tr("重命名文件 (F2)", "Rename File (F2)")),
                )
                .child(
                    div()
                        .relative()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(px(6.0))
                        .bg(p.chrome_bg)
                        .border_1()
                        .border_color(p.accent)
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            canvas(
                                |bounds, _, _| bounds,
                                move |bounds, _, window, cx| {
                                    window.handle_input(
                                        &ime_focus,
                                        gpui::ElementInputHandler::new(bounds, ime_entity),
                                        cx,
                                    );
                                },
                            )
                            .absolute()
                            .inset_0(),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .text_sm()
                                .text_color(p.text)
                                .when(!pre.is_empty(), |el| el.child(pre))
                                .when_some(marked, |el, m| {
                                    el.child(div().underline().text_color(p.accent).child(m))
                                })
                                .child(format!("{post}|")),
                        )
                        .child(div().text_sm().text_color(p.text_dim).child(ext_suffix)),
                )
                .child(div().text_xs().text_color(p.text_muted).child(if has_raw {
                    tr(
                        "直接键入或 Ctrl+V 粘贴新名称，Enter 确认（将同步重命名同名 RAW），Esc 取消",
                        "Type or paste (Ctrl+V) a new name, Enter to confirm (paired RAW renamed too), Esc to cancel",
                    )
                } else {
                    tr(
                        "直接键入或 Ctrl+V 粘贴新名称，Enter 确认，Esc 取消",
                        "Type or paste (Ctrl+V) a new name, Enter to confirm, Esc to cancel",
                    )
                }))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("rename-cancel")
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(p.surface)
                                .text_xs()
                                .text_color(p.text_muted)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                                .on_click(cx.listener(|t, _, _, cx| t.cancel_rename(cx)))
                                .child(tr("取消", "Cancel")),
                        )
                        .child(
                            div()
                                .id("rename-ok")
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(p.accent)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.accent_text)
                                .cursor_pointer()
                                .on_click(cx.listener(|t, _, w, cx| t.commit_rename(w, cx)))
                                .child(tr("确认重命名", "Rename")),
                        ),
                ),
        )
}

pub(super) fn render_url_dialog_overlay(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let cs = &this.component_status;
    let mpv_ok = cs.mpv_path.is_some() || this.mpv_dll_path.is_some();
    let ytdlp_ok = cs.ytdlp_path.is_some() || this.ytdlp_path.is_some();
    let busy = this.active_transfer_label.is_some();
    let has_input = !this.url_dialog_input.trim().is_empty();
    let url_empty = this.url_dialog_input.is_empty();
    let (url_pre, url_marked, url_post) =
        split_ime_text(&this.url_dialog_input, this.ime_marked_range.as_ref());
    let url_pre = url_pre.to_string();
    let url_marked = url_marked.map(str::to_string);
    let url_post = url_post.to_string();
    let ime_focus = this.focus_handle.clone();
    let ime_entity = cx.entity().clone();

    div()
        .id("url-dialog-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000078))
        .flex()
        .items_center()
        .justify_center()
        .p(px(20.0))
        .occlude()
        .on_click(cx.listener(|t, _, _, cx| {
            cx.stop_propagation();
            t.cancel_url_dialog(cx);
        }))
        .child(
            div()
                .id("url-dialog-card")
                .w(px(540.0))
                .max_w_full()
                .p(px(18.0))
                .rounded(px(10.0))
                .bg(p.panel_bg)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(12.0))
                .occlude()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child(tr(
                                    "打开网络视频链接 (Ctrl+U)",
                                    "Open Network Video URL (Ctrl+U)",
                                )),
                        )
                        .child(
                            div()
                                .id("url-dialog-close")
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .text_xs()
                                .text_color(p.text_muted)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                                .on_click(cx.listener(|t, _, _, cx| t.cancel_url_dialog(cx)))
                                .child("Esc"),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .px(px(10.0))
                        .py(px(9.0))
                        .rounded(px(6.0))
                        .bg(p.chrome_bg)
                        .border_1()
                        .border_color(if this.url_dialog_error.is_some() {
                            p.danger_hover
                        } else {
                            p.accent
                        })
                        .overflow_hidden()
                        .flex()
                        .flex_row()
                        .items_center()
                        .child(
                            canvas(
                                |bounds, _, _| bounds,
                                move |bounds, _, window, cx| {
                                    window.handle_input(
                                        &ime_focus,
                                        gpui::ElementInputHandler::new(bounds, ime_entity),
                                        cx,
                                    );
                                },
                            )
                            .absolute()
                            .inset_0(),
                        )
                        .child(if !url_empty {
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_row()
                                .items_center()
                                .text_xs()
                                .text_color(p.text)
                                .overflow_hidden()
                                .when(!url_pre.is_empty(), |el| el.child(url_pre))
                                .when_some(url_marked, |el, m| {
                                    el.child(div().underline().text_color(p.accent).child(m))
                                })
                                .child(format!("{url_post}|"))
                        } else {
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(p.text_dim)
                                .child(tr(
                                    "粘贴或输入直链 / HLS (.m3u8) / NAS / YouTube / Bilibili 链接…",
                                    "Paste or type direct URL / HLS (.m3u8) / RTSP / YouTube / Bilibili link…",
                                ))
                        }),
                )
                .when_some(this.url_dialog_error.as_ref(), |el, err| {
                    el.child(div().text_xs().text_color(p.danger_hover).child(err.clone()))
                })
                // Component readiness row (libmpv + optional yt-dlp)
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(px(6.0))
                        .bg(p.chrome_bg)
                        .border_1()
                        .border_color(p.border_subtle)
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
                                        .text_color(if mpv_ok { p.success } else { p.warning })
                                        .child(if mpv_ok {
                                            tr(
                                                "● libmpv 已就绪（支持直链、HLS/DASH、RTSP、NAS/WebDAV）",
                                                "● libmpv ready (direct links, HLS/DASH, RTSP, NAS/WebDAV)",
                                            )
                                        } else {
                                            tr(
                                                "○ 未安装 libmpv（播放在线视频必需）",
                                                "○ libmpv not installed (required for online streams)",
                                            )
                                        }),
                                )
                                .when(!mpv_ok, |el| {
                                    el.child(
                                        div()
                                            .id("url-install-mpv")
                                            .px(px(8.0))
                                            .py(px(3.0))
                                            .rounded(px(5.0))
                                            .bg(p.accent)
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(p.accent_text)
                                            .when(!busy, |s| {
                                                s.cursor_pointer().on_click(cx.listener(
                                                    |t, _, w, cx| {
                                                        t.url_dialog_active = false;
                                                        t.show_settings = true;
                                                        t.settings_tab = SettingsTab::VideoComponents;
                                                        t.start_component_install(
                                                            ComponentKind::Mpv,
                                                            w,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                            })
                                            .child(tr("一键安装", "Install")),
                                    )
                                }),
                        )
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
                                        .text_color(if ytdlp_ok {
                                            p.success
                                        } else {
                                            p.text_muted
                                        })
                                        .child(if ytdlp_ok {
                                            tr(
                                                "● yt-dlp 已就绪（可直接解析 YouTube / Bilibili 等网页链接）",
                                                "● yt-dlp ready (resolves YouTube / Bilibili & web video pages)",
                                            )
                                        } else {
                                            tr(
                                                "○ yt-dlp 未安装（可选：直链无需安装；播网页视频建议安装）",
                                                "○ yt-dlp not installed (optional: needed only for webpage links)",
                                            )
                                        }),
                                )
                                .when(!ytdlp_ok, |el| {
                                    el.child(
                                        div()
                                            .id("url-install-ytdlp")
                                            .px(px(8.0))
                                            .py(px(3.0))
                                            .rounded(px(5.0))
                                            .bg(p.surface)
                                            .border_1()
                                            .border_color(p.border)
                                            .text_xs()
                                            .text_color(p.text)
                                            .when(!busy, |s| {
                                                s.cursor_pointer()
                                                    .hover(move |s| s.bg(p.surface_hover))
                                                    .on_click(cx.listener(|t, _, w, cx| {
                                                        t.url_dialog_active = false;
                                                        t.show_settings = true;
                                                        t.settings_tab = SettingsTab::VideoComponents;
                                                        t.start_component_install(
                                                            ComponentKind::YtDlp,
                                                            w,
                                                            cx,
                                                        );
                                                    }))
                                            })
                                            .child(tr("安装 yt-dlp", "Install yt-dlp")),
                                    )
                                }),
                        ),
                )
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
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("url-dialog-paste")
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(p.surface)
                                        .text_xs()
                                        .text_color(p.text_muted)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                                        .on_click(cx.listener(|t, _, _, cx| t.paste_url_dialog(cx)))
                                        .child(tr("粘贴 (Ctrl+V)", "Paste (Ctrl+V)")),
                                )
                                .when(has_input, |el| {
                                    el.child(
                                        div()
                                            .id("url-dialog-clear")
                                            .px(px(10.0))
                                            .py(px(5.0))
                                            .rounded(px(6.0))
                                            .bg(p.surface)
                                            .text_xs()
                                            .text_color(p.text_muted)
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                                            .on_click(
                                                cx.listener(|t, _, _, cx| t.clear_url_dialog(cx)),
                                            )
                                            .child(tr("清空", "Clear")),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("url-dialog-cancel")
                                        .px(px(12.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(p.surface)
                                        .text_xs()
                                        .text_color(p.text_muted)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                                        .on_click(
                                            cx.listener(|t, _, _, cx| t.cancel_url_dialog(cx)),
                                        )
                                        .child(tr("取消", "Cancel")),
                                )
                                .child(
                                    div()
                                        .id("url-dialog-ok")
                                        .px(px(14.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(p.accent)
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.accent_text)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|t, _, w, cx| {
                                            t.submit_url_dialog(w, cx)
                                        }))
                                        .child(tr("打开播放", "Play URL")),
                                ),
                        ),
                ),
        )
}

pub(super) fn render_color_picker_hud(
    this: &LumeView,
    p: Palette,
    liquid_glass: bool,
) -> impl IntoElement {
    let content = if let Some(c) = &this.sampled_color {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded(px(7.0))
                    .bg(rgba(
                        ((c.rgba[0] as u32) << 24)
                            | ((c.rgba[1] as u32) << 16)
                            | ((c.rgba[2] as u32) << 8)
                            | (c.rgba[3] as u32),
                    ))
                    .border_1()
                    .border_color(p.text_dim),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(format!("{}  ({}, {})", c.hex, c.x, c.y)),
                    )
                    .child(div().text_xs().text_color(p.text_muted).child(format!(
                        "RGB({}, {}, {}, {}) · HSL({}°, {}%, {}%)",
                        c.rgba[0], c.rgba[1], c.rgba[2], c.rgba[3], c.hsl.0, c.hsl.1, c.hsl.2
                    ))),
            )
            .into_any_element()
    } else {
        div()
            .text_xs()
            .text_color(p.text_muted)
            .child(tr(
                "移动鼠标到像素上取色，左键复制 HEX，Esc 退出",
                "Hover over pixels to sample color, click to copy HEX, Esc to exit",
            ))
            .into_any_element()
    };

    glass_panel_surface(div(), p, liquid_glass, 12.0, true, true)
        .absolute()
        .top(px(14.0))
        .right(px(14.0))
        .px(px(12.0))
        .py(px(8.0))
        .child(glass_highlight_strip(p, liquid_glass))
        .child(content)
}

pub(super) fn render_zoom_hud(msg: String, p: Palette, liquid_glass: bool) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            glass_panel_surface(div(), p, liquid_glass, 999.0, false, true)
                .px(px(16.0))
                .py(px(7.0))
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(msg),
        )
}

pub(super) fn render_toast(
    msg: String,
    bottom_px: f32,
    p: Palette,
    liquid_glass: bool,
) -> impl IntoElement {
    div()
        .absolute()
        .bottom(px(bottom_px))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            glass_panel_surface(div(), p, liquid_glass, 999.0, false, true)
                .relative()
                .px(px(15.0))
                .py(px(7.0))
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text)
                .child(glass_highlight_strip(p, liquid_glass))
                .child(msg),
        )
}

pub(super) fn render_help_overlay(
    this: &LumeView,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    use crate::app::keymap::{AppAction, effective_chord};
    let k = |action: AppAction| effective_chord(action, &this.config.keybindings).format_label();
    let shortcuts: Vec<(String, String)> = vec![
        (
            tr("← / → / A / D / Shift+滚轮", "← / → / A / D / Shift+Wheel").into(),
            tr(
                "上一项 / 下一项（对比模式下平移）",
                "Previous / Next (pans in Compare mode)",
            )
            .into(),
        ),
        (
            "Home / End".into(),
            tr("跳到首项 / 末项", "Jump to first / last").into(),
        ),
        (
            tr("滚轮 / + / - / 双击左键", "Wheel / + / - / Double-click").into(),
            tr(
                "鼠标锚定缩放 / 适应↔1:1",
                "Cursor-anchored zoom / Fit ↔ 1:1",
            )
            .into(),
        ),
        (
            format!(
                "{} / {} / {} / {} / {}",
                k(AppAction::ZoomAutoFit),
                k(AppAction::ZoomActualSize),
                k(AppAction::ZoomFitWindow),
                k(AppAction::ZoomFitWidth),
                k(AppAction::ToggleLockZoom)
            ),
            tr(
                "适应 / 100% / 适应窗 / 适宽 / 锁缩放",
                "Auto Fit / 100% / Fit Window / Fit Width / Lock Zoom",
            )
            .into(),
        ),
        (
            format!(
                "{} / {} / Ctrl+→/←",
                k(AppAction::RotateCw),
                k(AppAction::RotateCcw)
            ),
            tr("顺时针 / 逆时针旋转 90°", "Rotate 90° CW / CCW").into(),
        ),
        (
            format!("{} / {}", k(AppAction::FlipH), k(AppAction::FlipV)),
            tr("水平 / 垂直翻转", "Flip horizontal / vertical").into(),
        ),
        (
            format!(
                "{} / {} / {}",
                k(AppAction::TogglePlayPause),
                k(AppAction::StepFramePrev),
                k(AppAction::StepFrameNext)
            ),
            tr(
                "播放暂停 / 上一帧 / 下一帧（动图/视频/对比）",
                "Play/Pause / Prev Frame / Next Frame (GIF/Video/Compare)",
            )
            .into(),
        ),
        (
            "Shift+← / Shift+→".into(),
            tr(
                "视频或对比统一快退 / 快进 5 秒",
                "Seek backward / forward 5s (video & compare)",
            )
            .into(),
        ),
        (
            "Ctrl+↑ / Ctrl+↓".into(),
            tr(
                "单视频倍速加 / 减（0.5x–2x）",
                "Increase / decrease playback speed (0.5x–2x)",
            )
            .into(),
        ),
        (
            format!(
                "{} / {}",
                k(AppAction::VideoScreenshot),
                k(AppAction::VideoAbLoop)
            ),
            tr(
                "视频无损截帧 / A-B 循环（设 A → 设 B → 清除）",
                "Lossless screenshot / A-B loop (Set A → Set B → Clear)",
            )
            .into(),
        ),
        (
            format!(
                "{} / {}",
                k(AppAction::VideoToggleLoop),
                k(AppAction::VideoToggleMute)
            ),
            tr("循环开关 / 静音切换", "Toggle loop / Toggle mute").into(),
        ),
        (
            k(AppAction::ToggleCompareMode),
            tr(
                "进入 / 退出对比模式（开启后缩略图显示 +）",
                "Enter / exit Compare mode (shows + on thumbnails)",
            )
            .into(),
        ),
        (
            format!(
                "{} / {} / {}",
                k(AppAction::CycleReadingMode),
                k(AppAction::ToggleReadingDirection),
                k(AppAction::ToggleReaderCoverSingle)
            ),
            tr(
                "循环阅读模式（双页/卷轴/条漫/网格）/ LTR⇄RTL / 封面单页",
                "Cycle reading mode (2-Page/Scroll/Webtoon/Grid) / LTR⇄RTL / Single cover",
            )
            .into(),
        ),
        (
            format!(
                "{} / {}",
                k(AppAction::ToggleFavoriteCurrent),
                k(AppAction::ExportFavorites)
            ),
            tr(
                "收藏当前项 / 一键导出当前目录收藏（联动同名 RAW）",
                "Favorite current / Export folder favorites (with paired RAW)",
            )
            .into(),
        ),
        (
            if is_en() {
                format!("{} (1–9 / Tab)", k(AppAction::ToggleQuickArchive))
            } else {
                format!("{}（1–9 / Tab）", k(AppAction::ToggleQuickArchive))
            },
            tr(
                "快捷归档面板：按 1–9 瞬间复制或移动至预设目录",
                "Quick Archive: press 1–9 to copy/move to preset folders",
            )
            .into(),
        ),
        (
            k(AppAction::RenameCurrent),
            tr(
                "重命名当前文件（开启联动时同步重命名同名 RAW）",
                "Rename current file (renames paired RAW when enabled)",
            )
            .into(),
        ),
        (
            format!(
                "{} / {}",
                k(AppAction::CompareToggleCurrent),
                k(AppAction::CompareClearSelection)
            ),
            tr(
                "加入或移出当前项 / 清空对比选区",
                "Add/remove current in Compare / Clear Compare selection",
            )
            .into(),
        ),
        (
            if is_en() {
                format!(
                    "{} / Ctrl/Shift+Click thumbnail",
                    k(AppAction::SelectAllGallery)
                )
            } else {
                format!(
                    "{} / 缩略图 Ctrl/Shift+点击",
                    k(AppAction::SelectAllGallery)
                )
            },
            tr("全选 / 多选与范围选择", "Select all / Multi-select & range").into(),
        ),
        (
            tr("N / Tab（对比模式）", "N / Tab (Compare)").into(),
            tr(
                "布局循环 / 整图拼接 ↔ 同步视角 ↔ 卷帘 ↔ 叠图",
                "Cycle layout / Full ↔ Sync ↔ Swipe ↔ Overlay",
            )
            .into(),
        ),
        (
            tr(
                "WASD / 方向键 / 0（对比模式）",
                "WASD / Arrows / 0 (Compare)",
            )
            .into(),
            tr(
                "上下左右平移 / 重置对比视角",
                "Pan view / Reset Compare view",
            )
            .into(),
        ),
        (
            format!(
                "{} / {} / {} / {}",
                k(AppAction::CycleChecker),
                k(AppAction::ToggleGrayscale),
                k(AppAction::ToggleColorPicker),
                k(AppAction::ToggleSlideshow)
            ),
            tr(
                "棋盘格 / 灰度 / 取色器 / 幻灯片",
                "Checkerboard / Grayscale / Color Picker / Slideshow",
            )
            .into(),
        ),
        (
            k(AppAction::ToggleMinimalMode),
            tr("极简模式 ↔ 专业模式", "Minimal mode ↔ Pro mode").into(),
        ),
        (
            format!(
                "{} / {} / {} / {} / F11",
                k(AppAction::ToggleGallery),
                k(AppAction::ToggleFolderTree),
                k(AppAction::ToggleInspector),
                k(AppAction::ToggleCleanMode)
            ),
            tr(
                "缩略图条 / 侧边目录树 / 信息面板 / 纯净模式 / 全屏",
                "Thumbnails / Folder Tree / Inspector / Clean Mode / Fullscreen",
            )
            .into(),
        ),
        (
            format!(
                "{} / {} / {}",
                k(AppAction::OpenFile),
                k(AppAction::OpenFolder),
                k(AppAction::SaveAs)
            ),
            tr(
                "打开文件 / 打开文件夹 / 另存为",
                "Open File / Open Folder / Save As",
            )
            .into(),
        ),
        (
            k(AppAction::OpenUrl),
            tr(
                "打开网络视频链接（直链 / HLS / yt-dlp）",
                "Open Network Video URL (direct / HLS / yt-dlp)",
            )
            .into(),
        ),
        (
            k(AppAction::OpenWith),
            tr(
                "唤起系统「打开方式」选择其他软件打开",
                "Open Windows \"Open With\" dialog",
            )
            .into(),
        ),
        (
            format!(
                "{} / {} / {}",
                k(AppAction::CopyImage),
                k(AppAction::CopyPath),
                k(AppAction::RevealInExplorer)
            ),
            tr(
                "复制图片 / 复制路径 / 资源管理器定位",
                "Copy Image / Copy Path / Reveal in Explorer",
            )
            .into(),
        ),
        (
            tr("画布右键菜单", "Canvas Context Menu").into(),
            tr(
                "精简高频操作 + 右侧二级菜单「视图与工具」（诊断开关在信息面板直方图旁）",
                "Frequent actions + View & Tools submenu (diagnostics live next to Histogram)",
            )
            .into(),
        ),
        (
            format!(
                "{} / {} / F1 / ?",
                k(AppAction::DeleteToTrash),
                k(AppAction::RefreshDir)
            ),
            tr(
                "移至回收站 / 刷新 / 帮助（可在「设置 → 快捷键」自定义）",
                "Move to Trash / Refresh / Help (customizable in Settings → Shortcuts)",
            )
            .into(),
        ),
    ];

    div()
        .id("help-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x0000007a))
        .flex()
        .items_center()
        .justify_center()
        .p(px(20.0))
        .occlude()
        .on_click(cx.listener(|t, _, _, cx| {
            cx.stop_propagation();
            t.show_help = false;
            cx.notify();
        }))
        .child(
            glass_panel_surface(div(), p, liquid_glass, 16.0, true, true)
                .id("help-modal-card")
                .relative()
                .max_w(px(580.0))
                .w_full()
                .max_h_full()
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .overflow_hidden()
                .occlude()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(glass_highlight_strip(p, liquid_glass))
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .pb(px(4.0))
                        .border_b_1()
                        .border_color(p.glass_border_outer)
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child(tr("LumeView 快捷键一览", "LumeView Keyboard Shortcuts")),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.text_dim)
                                        .child(tr("F1 / ? / Esc 关闭", "F1 / ? / Esc to close")),
                                )
                                .child(glass_icon_btn(
                                    "help-close-btn",
                                    icons::WIN_CLOSE,
                                    icons::IconMotion::CloseTwist,
                                    13.0,
                                    tr("关闭 (Esc)", "Close (Esc)"),
                                    false,
                                    true,
                                    p,
                                    p.accent,
                                    this,
                                    cx,
                                    |t, _, cx| {
                                        t.show_help = false;
                                        cx.notify();
                                    },
                                )),
                        ),
                )
                .child(
                    div()
                        .id("help-scroll-list")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .children(shortcuts.iter().map(|(k, v)| {
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .py(px(4.0))
                                .border_b_1()
                                .border_color(p.glass_border_outer)
                                .child(
                                    div()
                                        .flex_none()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.accent)
                                        .child(k.clone()),
                                )
                                .child(div().text_xs().text_color(p.text_muted).child(v.clone()))
                        })),
                ),
        )
}

pub(super) fn render_context_menu(
    this: &LumeView,
    pos: (f32, f32),
    win_w: f32,
    win_h: f32,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    const MENU_W: f32 = 224.0;
    let target_override = this.context_menu_target.clone();
    let is_thumb_menu = target_override.is_some();
    let menu_est_h: f32 = if is_thumb_menu {
        228.0
    } else if this.ctx_menu_expanded {
        480.0
    } else {
        376.0
    };
    let left = pos.0.clamp(8.0, (win_w - MENU_W - 8.0).max(8.0));
    let top = pos.1.clamp(8.0, (win_h - menu_est_h - 8.0).max(8.0));

    type ClickHandler = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static>;
    let item = |id: &'static str,
                label: String,
                hint: &'static str,
                danger: bool,
                active: bool,
                on_click: ClickHandler| {
        div()
            .id(id)
            .w_full()
            .h(px(26.0))
            .px(px(10.0))
            .rounded(px(5.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .text_xs()
            .text_color(if danger {
                p.danger_hover
            } else if active {
                p.accent
            } else {
                p.text
            })
            .cursor_pointer()
            .hover(move |s| s.bg(p.surface_hover))
            .on_click(move |e, w, cx| {
                cx.stop_propagation();
                on_click(e, w, cx);
            })
            .child(if active {
                format!("✓ {label}")
            } else {
                label
            })
            .child(div().text_color(p.text_dim).child(hint))
    };

    let divider = || div().w_full().h(px(1.0)).my(px(3.0)).bg(p.border);

    let backdrop = div()
        .id("ctx-menu-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_click(cx.listener(|t, _, _, cx| {
            cx.stop_propagation();
            t.close_context_menu(cx);
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|t, _, _, cx| {
                cx.stop_propagation();
                t.close_context_menu(cx);
            }),
        );

    if let Some(target_path) = target_override {
        let is_active = this.current_entry().is_some_and(|e| e.path == target_path);
        let is_fav = this.is_favorite(&target_path);
        let in_cmp = this.compare_selection.contains(&target_path);
        let p_view = target_path.clone();
        let p_open = target_path.clone();
        let p_reveal = target_path.clone();
        let p_fav = target_path.clone();
        let p_cmp = target_path.clone();
        let p_copy = target_path.clone();
        let p_del = target_path.clone();

        return backdrop.child(
            div()
                .id("ctx-menu-card")
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(MENU_W))
                .max_h(px((win_h - 16.0).max(120.0)))
                .overflow_y_scroll()
                .p(px(5.0))
                .rounded(px(8.0))
                .bg(p.panel_bg)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .occlude()
                .on_click(|_, _, cx| cx.stop_propagation())
                .when(!is_active, |el| {
                    el.child(item(
                        "ctx-t-view",
                        tr("查看此项", "View Item").into(),
                        "",
                        false,
                        false,
                        Box::new(cx.listener(move |t, _, w, cx| {
                            t.close_context_menu(cx);
                            if let Some(idx) = t.entries.iter().position(|e| e.path == p_view) {
                                t.select_index(idx, w, cx);
                            }
                        })),
                    ))
                    .child(divider())
                })
                .child(item(
                    "ctx-t-open-with",
                    tr("打开方式…", "Open With…").into(),
                    "",
                    false,
                    false,
                    Box::new(cx.listener(move |t, _, _, cx| {
                        t.close_context_menu(cx);
                        t.open_with_path(p_open.clone(), cx);
                    })),
                ))
                .child(item(
                    "ctx-t-reveal",
                    tr("资源管理器定位", "Reveal in Explorer").into(),
                    "",
                    false,
                    false,
                    Box::new(cx.listener(move |t, _, _, cx| {
                        t.close_context_menu(cx);
                        t.reveal_path(&p_reveal, cx);
                    })),
                ))
                .child(divider())
                .child(item(
                    "ctx-t-fav",
                    if is_fav {
                        tr("★ 取消收藏", "★ Unfavorite").into()
                    } else {
                        tr("☆ 加入收藏", "☆ Favorite").into()
                    },
                    "",
                    false,
                    false,
                    Box::new(cx.listener(move |t, _, w, cx| {
                        t.close_context_menu(cx);
                        t.toggle_favorite_path(&p_fav, w, cx);
                    })),
                ))
                .child(item(
                    "ctx-t-cmp",
                    if in_cmp {
                        tr("移出对比选区", "Remove from Compare").into()
                    } else {
                        tr("加入对比选区", "Add to Compare").into()
                    },
                    "",
                    false,
                    false,
                    Box::new(cx.listener(move |t, _, w, cx| {
                        t.close_context_menu(cx);
                        t.compare_toggle_path(&p_cmp, w, cx);
                    })),
                ))
                .child(item(
                    "ctx-t-copy-path",
                    tr("复制文件路径", "Copy File Path").into(),
                    "",
                    false,
                    false,
                    Box::new(cx.listener(move |t, _, _, cx| {
                        t.close_context_menu(cx);
                        t.copy_path_str(&p_copy, cx);
                    })),
                ))
                .child(divider())
                .child(item(
                    "ctx-t-del",
                    tr("移至回收站", "Move to Trash").into(),
                    "",
                    true,
                    false,
                    Box::new(cx.listener(move |t, _, w, cx| {
                        t.close_context_menu(cx);
                        t.delete_path_to_trash(&p_del, w, cx);
                    })),
                )),
        );
    }

    let is_fav = this
        .current_entry()
        .is_some_and(|e| this.is_favorite_entry(e));
    let in_cmp = this
        .current_entry()
        .is_some_and(|e| this.compare_selection.contains(&e.path));
    let is_video = this.is_active_video();
    let has_entry = this.current_entry().is_some();
    let checker_lbl = format!(
        "{} · {}",
        tr("透明背景", "Transparency"),
        match this.config.checker {
            CheckerMode::None => tr("无", "None"),
            CheckerMode::Dark => tr("深色", "Dark"),
            CheckerMode::Light => tr("浅色", "Light"),
        }
    );
    let main_est_h: f32 = if is_video { 414.0 } else { 406.0 };
    let top = pos.1.clamp(8.0, (win_h - main_est_h - 8.0).max(8.0));
    let sub_w: f32 = 204.0;
    let sub_est_h: f32 = if is_video { 188.0 } else { 296.0 };
    let open_left = left + MENU_W + 4.0 + sub_w > win_w - 8.0;
    let sub_left = if open_left {
        (left - sub_w - 4.0).max(8.0)
    } else {
        left + MENU_W + 4.0
    };
    let sub_top = (top + (main_est_h - sub_est_h - 34.0).max(0.0))
        .clamp(8.0, (win_h - sub_est_h - 8.0).max(8.0));

    let main_card = div()
        .id("ctx-menu-card")
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(MENU_W))
        .max_h(px((win_h - 16.0).max(120.0)))
        .overflow_y_scroll()
        .p(px(5.0))
        .rounded(px(8.0))
        .bg(p.panel_bg)
        .border_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .occlude()
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(item(
            "ctx-toggle-mode",
            if this.minimal_mode {
                tr("切换到专业模式", "Switch to Pro Mode").into()
            } else {
                tr("切换到极简模式", "Switch to Minimal Mode").into()
            },
            "E",
            false,
            false,
            Box::new(cx.listener(|t, _, w, cx| {
                t.close_context_menu(cx);
                t.toggle_minimal_mode(w, cx);
            })),
        ))
        .child(item(
            "ctx-open-url",
            tr("打开网络视频链接…", "Open Network Video URL…").into(),
            "Ctrl+U",
            false,
            false,
            Box::new(cx.listener(|t, _, w, cx| {
                t.close_context_menu(cx);
                t.open_url_dialog(w, cx);
            })),
        ))
        .when(has_entry, |el| {
            el.child(divider())
                .child(item(
                    "ctx-open-with",
                    tr("打开方式…", "Open With…").into(),
                    "Ctrl+Alt+O",
                    false,
                    false,
                    Box::new(cx.listener(|t, _, _, cx| {
                        t.close_context_menu(cx);
                        t.open_with_current(cx);
                    })),
                ))
                .child(item(
                    "ctx-reveal",
                    tr("资源管理器定位", "Reveal in Explorer").into(),
                    "Ctrl+E",
                    false,
                    false,
                    Box::new(cx.listener(|t, _, _, cx| {
                        t.close_context_menu(cx);
                        t.reveal_current(cx);
                    })),
                ))
        })
        .child(divider())
        .child(item(
            "ctx-fav",
            if is_fav {
                tr("★ 取消收藏", "★ Unfavorite").into()
            } else {
                tr("☆ 加入收藏", "☆ Favorite").into()
            },
            "Q",
            false,
            false,
            Box::new(cx.listener(|t, _, w, cx| {
                t.close_context_menu(cx);
                t.toggle_favorite_current(w, cx);
            })),
        ))
        .child(item(
            "ctx-cmp-add",
            if in_cmp {
                tr("移出对比选区", "Remove from Compare").into()
            } else {
                tr("加入对比选区", "Add to Compare").into()
            },
            "X",
            false,
            false,
            Box::new(cx.listener(|t, _, w, cx| {
                t.close_context_menu(cx);
                t.compare_toggle_current(w, cx);
            })),
        ))
        .child(item(
            "ctx-cmp-mode",
            tr("开启对比模式", "Enter Compare Mode").into(),
            "C",
            false,
            false,
            Box::new(cx.listener(|t, _, w, cx| {
                t.close_context_menu(cx);
                t.toggle_compare_mode(w, cx);
            })),
        ))
        .child(divider())
        .when(!is_video, |el| {
            el.child(item(
                "ctx-copy-img",
                tr("复制图片", "Copy Image").into(),
                "Ctrl+C",
                false,
                false,
                Box::new(cx.listener(|t, _, _, cx| {
                    t.close_context_menu(cx);
                    t.copy_image_to_clipboard(cx);
                })),
            ))
            .child(item(
                "ctx-save",
                if this.is_lut_effect_active() {
                    tr("另存滤镜副本…", "Save Filtered Copy…").into()
                } else {
                    tr("另存为…", "Save As…").into()
                },
                "Ctrl+S",
                false,
                false,
                Box::new(cx.listener(|t, _, w, cx| {
                    t.close_context_menu(cx);
                    t.save_as_dialog(w, cx);
                })),
            ))
        })
        .when(is_video, |el| {
            let is_mpv = this.is_active_mpv();
            el.child(item(
                "ctx-vid-shot",
                tr("无损截帧", "Lossless Screenshot").into(),
                "Ctrl+Alt+S",
                false,
                false,
                Box::new(cx.listener(|t, _, _, cx| {
                    t.close_context_menu(cx);
                    t.video_screenshot_lossless(cx);
                })),
            ))
            .when(is_mpv, |el| {
                el.child(item(
                    "ctx-vid-ab",
                    tr("A-B 循环", "A-B Loop").into(),
                    "Ctrl+L",
                    false,
                    this.active_video
                        .as_ref()
                        .is_some_and(|v| v.ab_loop_state().0.is_some()),
                    Box::new(cx.listener(|t, _, _, cx| {
                        t.close_context_menu(cx);
                        t.video_ab_loop_step(cx);
                    })),
                ))
                .child(item(
                    "ctx-vid-sub",
                    tr("加载外挂字幕…", "Load Subtitle…").into(),
                    "",
                    false,
                    false,
                    Box::new(cx.listener(|t, _, w, cx| {
                        t.close_context_menu(cx);
                        t.video_open_subtitle_dialog(w, cx);
                    })),
                ))
            })
        })
        .child(item(
            "ctx-lut-panel",
            tr("3D LUT 调色面板", "3D LUT Panel").into(),
            "",
            false,
            this.config.show_inspector && this.inspector_tab == crate::app::InspectorTab::Lut,
            Box::new(cx.listener(|t, _, _, cx| {
                t.close_context_menu(cx);
                t.open_lut_panel(cx);
            })),
        ))
        .when(this.has_any_grading_or_lut(), |el| {
            el.child(item(
                "ctx-lut-toggle",
                if this.lut_enabled {
                    tr("暂停调色/LUT（看原图）", "Bypass Grading/LUT (Original)").into()
                } else {
                    tr("恢复调色/LUT 预览", "Enable Grading/LUT Preview").into()
                },
                "",
                false,
                this.lut_enabled,
                Box::new(cx.listener(|t, _, w, cx| {
                    t.close_context_menu(cx);
                    t.toggle_lut_enabled(w, cx);
                })),
            ))
        })
        .child(item(
            "ctx-copy-path",
            tr("复制文件路径", "Copy File Path").into(),
            "Ctrl+Shift+C",
            false,
            false,
            Box::new(cx.listener(|t, _, _, cx| {
                t.close_context_menu(cx);
                t.copy_path_to_clipboard(cx);
            })),
        ))
        .child(item(
            "ctx-rename",
            tr("重命名文件", "Rename File").into(),
            "F2",
            false,
            false,
            Box::new(cx.listener(|t, _, _, cx| {
                t.close_context_menu(cx);
                t.open_rename_dialog(cx);
            })),
        ))
        .child(divider())
        .child(
            div()
                .id("ctx-more-toggle")
                .w_full()
                .h(px(26.0))
                .px(px(10.0))
                .rounded(px(5.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .text_xs()
                .bg(if this.ctx_menu_expanded {
                    p.surface_hover
                } else {
                    rgba(0x00000000)
                })
                .text_color(if this.ctx_menu_expanded {
                    p.accent
                } else {
                    p.text
                })
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface_hover))
                .on_hover(cx.listener(|t, hovered, _, cx| {
                    if *hovered && !t.ctx_menu_expanded {
                        t.ctx_menu_expanded = true;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(|t, _, _, cx| {
                    cx.stop_propagation();
                    t.toggle_ctx_menu_expanded(cx);
                }))
                .child(tr("视图与工具", "View & Tools"))
                .child(icons::icon(
                    if open_left {
                        icons::CHEVRON_LEFT
                    } else {
                        icons::CHEVRON_RIGHT
                    },
                    12.0,
                    if this.ctx_menu_expanded {
                        p.accent
                    } else {
                        p.text_dim
                    },
                )),
        )
        .child(divider())
        .child(item(
            "ctx-del",
            tr("移至回收站", "Move to Trash").into(),
            "Del",
            true,
            false,
            Box::new(cx.listener(|t, _, w, cx| {
                t.close_context_menu(cx);
                t.delete_current_to_trash(w, cx);
            })),
        ));

    let submenu_card = div()
        .id("ctx-submenu-card")
        .absolute()
        .left(px(sub_left))
        .top(px(sub_top))
        .w(px(sub_w))
        .max_h(px((win_h - 16.0).max(120.0)))
        .overflow_y_scroll()
        .p(px(5.0))
        .rounded(px(8.0))
        .bg(p.panel_bg)
        .border_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .occlude()
        .on_click(|_, _, cx| cx.stop_propagation())
        .when(!is_video, |el| {
            el.child(item(
                "ctx-rot",
                tr("顺时针旋转 90°", "Rotate 90° CW").into(),
                "R",
                false,
                false,
                Box::new(cx.listener(|t, _, w, cx| {
                    t.close_context_menu(cx);
                    t.rotate_cw(w, cx);
                })),
            ))
            .child(item(
                "ctx-rot-ccw",
                tr("逆时针旋转 90°", "Rotate 90° CCW").into(),
                "L",
                false,
                false,
                Box::new(cx.listener(|t, _, w, cx| {
                    t.close_context_menu(cx);
                    t.rotate_ccw(w, cx);
                })),
            ))
            .child(item(
                "ctx-fliph",
                tr("水平翻转", "Flip Horizontal").into(),
                "Shift+H",
                false,
                this.transform.flip_h,
                Box::new(cx.listener(|t, _, w, cx| {
                    t.close_context_menu(cx);
                    t.flip_h(w, cx);
                })),
            ))
            .child(item(
                "ctx-flipv",
                tr("垂直翻转", "Flip Vertical").into(),
                "Shift+V",
                false,
                this.transform.flip_v,
                Box::new(cx.listener(|t, _, w, cx| {
                    t.close_context_menu(cx);
                    t.flip_v(w, cx);
                })),
            ))
            .child(divider())
        })
        .child(item(
            "ctx-checker",
            checker_lbl,
            "B",
            false,
            this.config.checker != CheckerMode::None,
            Box::new(cx.listener(|t, _, _, cx| {
                t.close_context_menu(cx);
                t.cycle_checker(cx);
            })),
        ))
        .child(item(
            "ctx-gray",
            tr("灰度预览", "Grayscale").into(),
            "G",
            false,
            this.grayscale,
            Box::new(cx.listener(|t, _, _, cx| {
                t.close_context_menu(cx);
                t.toggle_grayscale(cx);
            })),
        ))
        .when(!is_video, |el| {
            el.child(item(
                "ctx-pick",
                tr("取色器", "Color Picker").into(),
                "K",
                false,
                this.color_picker_active,
                Box::new(cx.listener(|t, _, _, cx| {
                    t.close_context_menu(cx);
                    t.toggle_color_picker(cx);
                })),
            ))
        })
        .child(item(
            "ctx-zlock",
            tr("锁定缩放", "Lock Zoom").into(),
            "Z",
            false,
            this.config.lock_zoom,
            Box::new(cx.listener(|t, _, _, cx| {
                t.close_context_menu(cx);
                t.toggle_lock_zoom(cx);
            })),
        ))
        .child(item(
            "ctx-slide",
            tr("幻灯片", "Slideshow").into(),
            "S",
            false,
            this.slideshow_active,
            Box::new(cx.listener(|t, _, w, cx| {
                t.close_context_menu(cx);
                t.toggle_slideshow(w, cx);
            })),
        ))
        .child(divider())
        .child(item(
            "ctx-arch",
            tr("快捷归档 (1–9)", "Quick Archive (1–9)").into(),
            "V",
            false,
            false,
            Box::new(cx.listener(|t, _, _, cx| {
                t.close_context_menu(cx);
                t.toggle_quick_archive(cx);
            })),
        ))
        .child(item(
            "ctx-refresh",
            tr("刷新目录", "Refresh Folder").into(),
            "F5",
            false,
            false,
            Box::new(cx.listener(|t, _, w, cx| {
                t.close_context_menu(cx);
                t.refresh_current_dir(w, cx);
            })),
        ));

    backdrop
        .child(main_card)
        .when(this.ctx_menu_expanded, |el| el.child(submenu_card))
}
