use super::widgets::{glass_highlight_strip, glass_icon_btn, glass_panel_surface};
use super::*;

pub(super) fn render_smart_cull_overlay(
    this: &LumeView,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let busy = this.smart_cull_busy;
    let (done, total) = this.smart_cull_progress;
    let report = this.smart_cull_report.as_ref();
    let group_count = report.map(|r| r.groups.len()).unwrap_or(0);

    let header = div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .pb(px(8.0))
        .border_b_1()
        .border_color(p.glass_border_outer)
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
                            "聪明选图 · 连拍分组与相似图筛选",
                            "Smart Cull · Burst Grouping & Duplicate Finder",
                        )),
                )
                .child(div().text_xs().text_color(p.text_dim).child(if busy {
                    if is_en() {
                        format!("Analyzing EXIF bursts, dHash similarity & sharpness… ({done}/{total})")
                    } else {
                        format!("正在分析 EXIF 连拍、dHash 相似度与清晰度… ({done}/{total})")
                    }
                } else if let Some(r) = report {
                    if is_en() {
                        format!(
                            "Scanned {} photos · Found {} burst/similar group(s) (gold = sharpest)",
                            r.scanned_count,
                            r.groups.len()
                        )
                    } else {
                        format!(
                            "已扫描 {} 张图片 · 检出 {} 组连拍/相似图（金色标记为组内最清晰）",
                            r.scanned_count,
                            r.groups.len()
                        )
                    }
                } else {
                    tr(
                        "基于 EXIF 间隔 + 纯 Rust 感知哈希 + 清晰度粗评，快速挑出最佳一张",
                        "Uses EXIF burst timing, perceptual dHash, and Laplacian sharpness to pick the best shot",
                    )
                    .to_string()
                })),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .when(!busy && group_count > 0, |el| {
                    el.child(
                        div()
                            .id("scull-fav-all-best")
                            .h(px(26.0))
                            .px(px(10.0))
                            .rounded(px(6.0))
                            .bg(p.accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .hover(move |s| s.opacity(0.9))
                            .on_click(cx.listener(|t, _, _, cx| {
                                t.smart_cull_favorite_all_best(cx);
                            }))
                            .child(tr("★ 收藏全部最佳", "★ Favorite All Best")),
                    )
                })
                .when(!busy, |el| {
                    el.child(
                        div()
                            .id("scull-rescan")
                            .h(px(26.0))
                            .px(px(9.0))
                            .rounded(px(6.0))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border_strong)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(p.text)
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.surface_hover))
                            .on_click(cx.listener(|t, _, _, cx| {
                                t.start_smart_cull_scan(cx);
                            }))
                            .child(tr("重扫", "Rescan")),
                    )
                })
                .child(glass_icon_btn(
                    "scull-close-btn",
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
                        t.show_smart_cull = false;
                        cx.notify();
                    },
                )),
        );

    let body: gpui::AnyElement = if busy {
        let ratio = if total > 0 {
            (done as f32 / total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        div()
            .py(px(28.0))
            .px(px(16.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .w(px(360.0))
                    .max_w_full()
                    .h(px(6.0))
                    .rounded(px(999.0))
                    .bg(p.surface_well)
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(ratio))
                            .rounded(px(999.0))
                            .bg(p.accent),
                    ),
            )
            .child(div().text_xs().text_color(p.text_muted).child(if is_en() {
                format!("Analyzed {done} / {total} ({:.0}%)", ratio * 100.0)
            } else {
                format!("已完成 {done} / {total} 张（{:.0}%）", ratio * 100.0)
            }))
            .child(
                div()
                    .id("scull-cancel-btn")
                    .h(px(26.0))
                    .px(px(12.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(p.border_strong)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(p.text_muted)
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.surface).text_color(p.text))
                    .on_click(cx.listener(|t, _, _, cx| {
                        t.cancel_smart_cull_scan(cx);
                    }))
                    .child(tr("取消扫描", "Cancel Scan")),
            )
            .into_any_element()
    } else if let Some(r) = report {
        if r.groups.is_empty() {
            div()
                .py(px(32.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(tr(
                            "未检出连拍或相似重复图片",
                            "No burst or similar duplicate photos found",
                        )),
                )
                .child(div().text_xs().text_color(p.text_dim).child(tr(
                    "当前目录中每张图片的构图与拍摄时间差异均较明显",
                    "Every photo in this folder appears visually distinct",
                )))
                .into_any_element()
        } else {
            div()
                .id("scull-groups-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .children(r.groups.iter().enumerate().map(|(g_idx, group)| {
                    let badge_bg = match group.kind {
                        crate::smart_cull::CullGroupKind::Burst => p.accent,
                        crate::smart_cull::CullGroupKind::Similar => p.badge_compare,
                    };
                    let mut card = div()
                        .rounded(px(10.0))
                        .bg(p.glass_bar)
                        .border_1()
                        .border_color(p.border_subtle)
                        .p(px(10.0))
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
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(badge_bg)
                                                .text_size(px(10.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(p.accent_text)
                                                .child(format!(
                                                    "#{} {}",
                                                    group.id,
                                                    group.kind.label()
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(p.text_muted)
                                                .child(if is_en() {
                                                    format!("{} photos", group.items.len())
                                                } else {
                                                    format!("共 {} 张", group.items.len())
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .id(ElementId::named_usize("scull-cmp", g_idx))
                                                .h(px(24.0))
                                                .px(px(8.0))
                                                .rounded(px(5.0))
                                                .bg(p.surface)
                                                .border_1()
                                                .border_color(p.border_strong)
                                                .flex()
                                                .items_center()
                                                .text_xs()
                                                .text_color(p.text)
                                                .cursor_pointer()
                                                .hover(move |s| {
                                                    s.bg(p.surface_hover).border_color(p.accent)
                                                })
                                                .on_click(cx.listener(move |t, _, w, cx| {
                                                    t.smart_cull_compare_group(g_idx, w, cx);
                                                }))
                                                .child(tr("同屏对比", "Compare")),
                                        )
                                        .child(
                                            div()
                                                .id(ElementId::named_usize("scull-fav", g_idx))
                                                .h(px(24.0))
                                                .px(px(8.0))
                                                .rounded(px(5.0))
                                                .bg(p.surface_active)
                                                .border_1()
                                                .border_color(p.accent)
                                                .flex()
                                                .items_center()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(p.accent)
                                                .cursor_pointer()
                                                .hover(move |s| s.opacity(0.9))
                                                .on_click(cx.listener(move |t, _, _, cx| {
                                                    t.smart_cull_favorite_group_best(g_idx, cx);
                                                }))
                                                .child(tr("★ 收藏最佳", "★ Fav Best")),
                                        ),
                                ),
                        );

                    for (m_idx, item) in group.items.iter().enumerate() {
                        let is_fav = this.favorites.contains(&item.fav_key);
                        let item_path = item.path.clone();
                        let row_id = format!("scull-item-{g_idx}-{m_idx}");
                        card = card.child(
                            div()
                                .id(ElementId::Name(row_id.into()))
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(if item.is_best {
                                    p.surface_active
                                } else {
                                    rgba(0x00000000)
                                })
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover))
                                .on_click(cx.listener(move |t, _, w, cx| {
                                    t.smart_cull_jump_to_path(&item_path, w, cx);
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(if item.is_best {
                                                    FontWeight::SEMIBOLD
                                                } else {
                                                    FontWeight::NORMAL
                                                })
                                                .text_color(p.text)
                                                .child(item.name.clone()),
                                        )
                                        .when(item.is_best, |el| {
                                            el.child(
                                                div()
                                                    .px(px(5.0))
                                                    .py(px(1.0))
                                                    .rounded(px(4.0))
                                                    .bg(rgb(0xf59e0b))
                                                    .text_size(px(10.0))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(rgb(0x111827))
                                                    .child(tr("最佳", "BEST")),
                                            )
                                        })
                                        .when(is_fav, |el| {
                                            el.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(0xf59e0b))
                                                    .child("★"),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_xs()
                                        .text_color(if item.is_best {
                                            p.accent
                                        } else {
                                            p.text_dim
                                        })
                                        .child(if is_en() {
                                            format!("Sharp {:.1}", item.sharpness)
                                        } else {
                                            format!("清晰 {:.1}", item.sharpness)
                                        }),
                                ),
                        );
                    }
                    card
                }))
                .into_any_element()
        }
    } else {
        div().into_any_element()
    };

    div()
        .id("smart-cull-backdrop")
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
            t.show_smart_cull = false;
            cx.notify();
        }))
        .child(
            glass_panel_surface(div(), p, liquid_glass, 16.0, true, true)
                .id("smart-cull-modal-card")
                .relative()
                .max_w(px(640.0))
                .w_full()
                .max_h(px(620.0))
                .p(px(18.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .overflow_hidden()
                .occlude()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(glass_highlight_strip(p, liquid_glass))
                .child(header)
                .child(body),
        )
}
