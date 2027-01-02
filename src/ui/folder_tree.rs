use super::*;

pub(super) fn folder_glyph(p: Palette, is_drive: bool) -> impl IntoElement {
    let body_col = if is_drive {
        p.text_muted
    } else {
        match p.canvas_bg.r > 0.5 {
            true => rgb(0xc2820a),  // Warm amber on Light theme
            false => rgb(0xd4a03a), // Clean muted amber on Dark/OLED
        }
    };
    if is_drive {
        div()
            .flex_none()
            .w(px(14.0))
            .h(px(10.0))
            .rounded(px(2.0))
            .border_1()
            .border_color(body_col)
            .flex()
            .items_end()
            .justify_end()
            .pb(px(1.5))
            .pr(px(1.5))
            .child(div().w(px(3.0)).h(px(2.0)).bg(p.accent))
            .into_any_element()
    } else {
        div()
            .flex_none()
            .w(px(14.0))
            .h(px(12.0))
            .relative()
            .child(
                div()
                    .absolute()
                    .top(px(1.0))
                    .left_0()
                    .w(px(6.0))
                    .h(px(3.0))
                    .rounded_t(px(1.5))
                    .bg(body_col),
            )
            .child(
                div()
                    .absolute()
                    .top(px(3.0))
                    .left_0()
                    .w(px(14.0))
                    .h(px(9.0))
                    .rounded(px(1.5))
                    .bg(body_col),
            )
            .into_any_element()
    }
}

fn tree_icon_btn(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex_none()
        .h(px(22.0))
        .min_w(px(24.0))
        .px(px(6.0))
        .rounded(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .text_color(if enabled { p.text_muted } else { p.text_dim })
        .when(enabled, move |el| {
            el.cursor_pointer()
                .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                .on_click(on_click)
        })
        .child(label)
}

pub(super) fn render_folder_tree(
    this: &mut LumeView,
    width_override: Option<f32>,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let sidebar_w =
        width_override.unwrap_or_else(|| this.config.folder_tree_width.clamp(160.0, 520.0));
    let root_label = this.folder_tree.root_label();
    let has_root = this.folder_tree.root.is_some();
    let tree_sort_by = this.config.folder_tree_sort_by;
    let tree_sort_desc = this.config.folder_tree_sort_desc;
    let active_dir = this.current_dir.clone();
    if this.folder_tree.pending_loads_dirty {
        this.schedule_folder_tree_loads(cx);
    }
    let rows = this.folder_tree.visible_rows_arc();
    let row_count = rows.len();
    let view = cx.entity().clone();

    let tree_sort_btn = |id: &'static str, s: FolderSortBy, base: &'static str| {
        let active = tree_sort_by == s;
        let label = if active {
            format!("{base}{}", if tree_sort_desc { "↓" } else { "↑" })
        } else {
            base.to_string()
        };
        filter_chip(
            id,
            label,
            active,
            p,
            cx.listener(move |t, _, _, cx| t.folder_tree_set_sort(s, cx)),
        )
    };

    div()
        .id("folder-tree-sidebar")
        .w(px(sidebar_w))
        .h_full()
        .flex_none()
        .bg(p.chrome_bg)
        .border_r_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
            div()
                .h(px(34.0))
                .px(px(10.0))
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .border_b_1()
                .border_color(p.border)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .truncate()
                        .child(root_label),
                )
                .child({
                    let prog = this.icon_anim_progress("ft-close");
                    div()
                        .id("ft-close")
                        .flex_none()
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(rgba(0x00000000))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface_hover).border_color(p.border))
                        .active(move |s| s.bg(p.surface_active))
                        .tooltip(icons::build_tooltip(
                            tr("收起侧边栏 (F)", "Collapse Sidebar (F)"),
                            p.panel_bg,
                            p.border,
                            p.text,
                        ))
                        .on_hover(cx.listener(|t, hovered, w, cx| {
                            if *hovered {
                                t.trigger_icon_anim("ft-close", w, cx);
                            }
                        }))
                        .on_click(cx.listener(|t, _, _, cx| t.toggle_folder_tree(cx)))
                        .child(icons::icon_animated(
                            icons::PANEL_LEFT_CLOSE,
                            14.0,
                            p.text_muted,
                            icons::IconMotion::PanelCollapse,
                            prog,
                        ))
                }),
        )
        .child(
            div()
                .h(px(28.0))
                .px(px(6.0))
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(2.0))
                .border_b_1()
                .border_color(p.border)
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(1.0))
                        .child(tree_icon_btn(
                            "ft-up",
                            tr("上级", "Up"),
                            has_root,
                            p,
                            cx.listener(|t, _, _, cx| t.folder_tree_go_up(cx)),
                        ))
                        .child(tree_icon_btn(
                            "ft-open",
                            tr("打开", "Open"),
                            true,
                            p,
                            cx.listener(|t, _, w, cx| t.open_folder_dialog(w, cx)),
                        ))
                        .child(tree_icon_btn(
                            "ft-refresh",
                            tr("刷新", "Sync"),
                            true,
                            p,
                            cx.listener(|t, _, w, cx| t.folder_tree_refresh(w, cx)),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(1.0))
                        .child(tree_sort_btn(
                            "ft-srt-name",
                            FolderSortBy::Name,
                            tr("名称", "Name"),
                        ))
                        .child(tree_sort_btn(
                            "ft-srt-time",
                            FolderSortBy::Modified,
                            tr("时间", "Time"),
                        )),
                ),
        )
        .child(
            div().flex_1().min_h_0().w_full().overflow_hidden().child(
                uniform_list("folder-tree-list", row_count, move |range, _window, _cx| {
                    let mut out = Vec::with_capacity(range.len());
                    for idx in range {
                        let row = &rows[idx];
                        let is_active = active_dir.as_deref() == Some(row.path.as_path());
                        let indent = (row.depth as f32 * 14.0).min(168.0) + 4.0;
                        let expand_path = row.path.clone();
                        let select_path = row.path.clone();
                        let chevron = if !row.has_subdirs {
                            ""
                        } else if row.expanded {
                            "▾"
                        } else {
                            "▸"
                        };
                        let view_sel = view.clone();
                        let view_exp = view.clone();

                        out.push(
                            div()
                                .id(ElementId::named_usize("ft-row", idx))
                                .h(px(24.0))
                                .w_full()
                                .relative()
                                .pl(px(indent))
                                .pr(px(8.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .bg(if is_active {
                                    p.surface_active
                                } else {
                                    rgba(0x00000000)
                                })
                                .cursor_pointer()
                                .hover(move |s| {
                                    if is_active {
                                        s.bg(p.surface_active)
                                    } else {
                                        s.bg(p.surface_hover)
                                    }
                                })
                                .on_click(move |_, w, cx| {
                                    let pth = select_path.clone();
                                    view_sel.update(cx, |t, cx| {
                                        t.folder_tree_select(pth, w, cx);
                                    });
                                })
                                .when(is_active, |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .left_0()
                                            .top(px(3.0))
                                            .bottom(px(3.0))
                                            .w(px(2.0))
                                            .bg(p.accent),
                                    )
                                })
                                .child(
                                    div()
                                        .id(ElementId::named_usize("ft-exp", idx))
                                        .w(px(16.0))
                                        .h(px(20.0))
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(3.0))
                                        .text_xs()
                                        .text_color(p.text_dim)
                                        .when(row.has_subdirs, |el| {
                                            el.hover(move |s| {
                                                s.bg(p.surface_hover).text_color(p.text)
                                            })
                                            .on_click(
                                                move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    let pth = expand_path.clone();
                                                    view_exp.update(cx, |t, cx| {
                                                        t.folder_tree_toggle_expand(pth, cx);
                                                    });
                                                },
                                            )
                                        })
                                        .child(chevron),
                                )
                                .child(folder_glyph(p, row.is_drive))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .font_weight(if is_active {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(if is_active { p.text } else { p.text_muted })
                                        .truncate()
                                        .child(row.name.clone()),
                                ),
                        );
                    }
                    out
                })
                .track_scroll(&this.folder_tree_scroll_handle)
                .size_full(),
            ),
        )
}
