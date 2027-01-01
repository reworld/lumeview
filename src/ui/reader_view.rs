use super::*;
use crate::reader_mode::{ReadingDirection, ReadingMode};

fn mode_description(mode: ReadingMode) -> &'static str {
    match mode {
        ReadingMode::Single => "GPU 单图精细缩放与审片",
        ReadingMode::DoublePage => "左右双页同屏，支持封面单页与宽图独占",
        ReadingMode::VerticalFlow => "连续纵向滚动，页间保留留白与圆角",
        ReadingMode::WebtoonSeamless => "零间距上下无缝衔接，适合条漫/长图",
        ReadingMode::GridOverview => "整窗缩略图画廊，点击任意项直达单页",
    }
}

/// Renders the active multi-mode gallery/reading viewport (all non-`Single` modes).
pub(super) fn render_reader_view(
    this: &LumeView,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> gpui::AnyElement {
    match this.config.reading_mode {
        ReadingMode::DoublePage => {
            render_double_page_view(this, p, liquid_glass, cx).into_any_element()
        }
        ReadingMode::VerticalFlow => {
            render_vertical_flow_view(this, false, p, liquid_glass, cx).into_any_element()
        }
        ReadingMode::WebtoonSeamless => {
            render_vertical_flow_view(this, true, p, liquid_glass, cx).into_any_element()
        }
        ReadingMode::GridOverview => {
            render_grid_overview_view(this, p, liquid_glass, cx).into_any_element()
        }
        ReadingMode::Single => div().size_full().into_any_element(),
    }
}

fn render_double_page_view(
    this: &LumeView,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let total = this.entries.len();
    let spread = this.reader_current_spread();
    let dir = this.config.reading_direction;
    let is_rtl = dir == ReadingDirection::Rtl;

    // Display page range label in logical ascending order (e.g. "第 2–3 页 / 42").
    let page_label = match spread.as_slice() {
        [] => format!("0 / {total}"),
        [a] => format!("第 {} 页 / {total}", a + 1),
        [a, b] => {
            let lo = (*a).min(*b) + 1;
            let hi = (*a).max(*b) + 1;
            format!("第 {lo}–{hi} 页 / {total}")
        }
        _ => format!("第 {} 页 / {total}", this.current_index.unwrap_or(0) + 1),
    };

    let mut pages_row = div()
        .size_full()
        .px(px(12.0))
        .pt(px(10.0))
        .pb(px(54.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(4.0));

    let single_page = spread.len() <= 1;
    for (slot, &idx) in spread.iter().enumerate() {
        if let Some(entry) = this.entries.get(idx) {
            let full_img = this
                .cache
                .peek(&entry.path)
                .map(|d| Arc::clone(&d.render_image));
            let fallback_thumb = if full_img.is_none() {
                this.cache.get_thumb(&entry.path)
            } else {
                None
            };
            let img_opt = full_img.or(fallback_thumb);
            let name = entry.name.clone();
            let is_fav = this.is_favorite(&entry.path);
            let align_right = !single_page && slot == 0;
            let align_left = !single_page && slot == 1;

            let mut slot_el = div()
                .id(("reader-dp-page", idx))
                .flex_1()
                .h_full()
                .min_w_0()
                .relative()
                .flex()
                .items_center();
            slot_el = if align_right {
                slot_el.justify_end()
            } else if align_left {
                slot_el.justify_start()
            } else {
                slot_el.justify_center()
            };

            let content = if let Some(render_img) = img_opt {
                img(render_img)
                    .max_w_full()
                    .max_h_full()
                    .object_fit(ObjectFit::Contain)
                    .into_any_element()
            } else {
                div()
                    .w(px(260.0))
                    .h(px(360.0))
                    .rounded(px(8.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .px(px(12.0))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_muted)
                            .child(format!("第 {} 页 · 加载中…", idx + 1)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_dim)
                            .truncate()
                            .child(name),
                    )
                    .into_any_element()
            };

            pages_row = pages_row.child(slot_el.child(content).when(is_fav, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(8.0))
                        .right(px(8.0))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(999.0))
                        .bg(rgba(0x00000088))
                        .text_xs()
                        .text_color(rgb(0xfbbf24))
                        .child("★"),
                )
            }));
        }
    }

    let left_delta: isize = if is_rtl { 1 } else { -1 };
    let right_delta: isize = if is_rtl { -1 } else { 1 };

    div()
        .id("reader-double-page-root")
        .size_full()
        .relative()
        .bg(p.canvas_bg)
        .overflow_hidden()
        .child(pages_row)
        // Left click zone (28% width)
        .child(
            div()
                .id("reader-dp-zone-left")
                .absolute()
                .top_0()
                .bottom(px(52.0))
                .left_0()
                .w(gpui::relative(0.28))
                .cursor_pointer()
                .on_click(cx.listener(move |t, _, w, cx| {
                    t.navigate(left_delta, w, cx);
                })),
        )
        // Right click zone (28% width)
        .child(
            div()
                .id("reader-dp-zone-right")
                .absolute()
                .top_0()
                .bottom(px(52.0))
                .right_0()
                .w(gpui::relative(0.28))
                .cursor_pointer()
                .on_click(cx.listener(move |t, _, w, cx| {
                    t.navigate(right_delta, w, cx);
                })),
        )
        // Bottom floating reading HUD
        .child(
            div()
                .absolute()
                .bottom(px(12.0))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    glass_bar_surface(div(), p, liquid_glass, 999.0, true, true)
                        .px(px(10.0))
                        .py(px(4.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .text_xs()
                        .child(glass_highlight_strip(p, liquid_glass))
                        .child(
                            div()
                                .id("reader-dp-prev")
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .text_color(p.text_muted)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                                .on_click(cx.listener(|t, _, w, cx| t.navigate(-1, w, cx)))
                                .child("‹ 上一页"),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text)
                                .child(page_label),
                        )
                        .child(
                            div()
                                .id("reader-dp-next")
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .text_color(p.text_muted)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                                .on_click(cx.listener(|t, _, w, cx| t.navigate(1, w, cx)))
                                .child("下一页 ›"),
                        )
                        .child(div().w(px(1.0)).h(px(12.0)).bg(p.border))
                        .child(
                            div()
                                .id("reader-dp-dir")
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .text_color(if is_rtl { p.accent } else { p.text_muted })
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                                .on_click(cx.listener(|t, _, _, cx| {
                                    t.toggle_reading_direction(cx);
                                }))
                                .child(dir.short_label()),
                        )
                        .child(
                            div()
                                .id("reader-dp-cover")
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .text_color(if this.config.reader_cover_single {
                                    p.accent
                                } else {
                                    p.text_dim
                                })
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                                .on_click(cx.listener(|t, _, _, cx| {
                                    t.toggle_reader_cover_single(cx);
                                }))
                                .child(if this.config.reader_cover_single {
                                    "封面单页 ✓"
                                } else {
                                    "封面双页"
                                }),
                        )
                        .child(
                            div()
                                .id("reader-dp-single")
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .text_color(p.text_muted)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                                .on_click(cx.listener(|t, _, w, cx| {
                                    t.set_reading_mode(ReadingMode::Single, w, cx);
                                }))
                                .child("单页"),
                        ),
                ),
        )
}

fn render_vertical_flow_view(
    this: &LumeView,
    seamless: bool,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let total = this.entries.len();
    let cur = this.current_index.unwrap_or(0).min(total.saturating_sub(1));
    let win_start = cur.saturating_sub(10);
    let win_end = (cur + 22).min(total);
    let width_pct = this.config.reader_flow_width_pct.clamp(50, 100) as f32 / 100.0;

    let mut stack = div()
        .w(gpui::relative(width_pct))
        .max_w(px(1440.0))
        .flex()
        .flex_col()
        .items_center()
        .when(!seamless, |el| el.gap(px(14.0)).py(px(16.0)))
        .when(seamless, |el| el.gap(px(0.0)).py(px(0.0)));

    if win_start > 0 {
        let jump_prev = win_start.saturating_sub(12);
        stack = stack.child(
            div()
                .id("reader-flow-load-prev")
                .w_full()
                .py(px(10.0))
                .mb(px(if seamless { 0.0 } else { 4.0 }))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .when(!seamless, |el| el.rounded(px(8.0)))
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(p.accent)
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface_hover))
                .on_click(cx.listener(move |t, _, w, cx| {
                    t.select_index(jump_prev, w, cx);
                }))
                .child(format!("↑ 前面还有 {win_start} 页 — 点击加载前序页面")),
        );
    }

    for idx in win_start..win_end {
        let entry = &this.entries[idx];
        let full_img = this
            .cache
            .peek(&entry.path)
            .map(|d| Arc::clone(&d.render_image));
        let fallback_thumb = if full_img.is_none() {
            this.cache.get_thumb(&entry.path)
        } else {
            None
        };
        let img_opt = full_img.or(fallback_thumb);
        let is_cur = idx == cur;
        let name = entry.name.clone();

        let mut item = div()
            .id(("reader-flow-item", idx))
            .w_full()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .cursor_pointer()
            .on_click(cx.listener(move |t, _, w, cx| {
                t.select_index(idx, w, cx);
            }));

        if !seamless {
            item = item
                .rounded(px(8.0))
                .overflow_hidden()
                .border_1()
                .border_color(if is_cur { p.accent } else { p.border });
        }

        let body = if let Some(render_img) = img_opt {
            img(render_img)
                .w_full()
                .object_fit(ObjectFit::Contain)
                .into_any_element()
        } else {
            div()
                .w_full()
                .h(px(360.0))
                .bg(p.surface)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text_muted)
                        .child(format!("第 {} 页 · 点击聚焦加载", idx + 1)),
                )
                .child(div().text_xs().text_color(p.text_dim).child(name))
                .into_any_element()
        };

        stack = stack.child(item.child(body).when(!seamless, |el| {
            el.child(
                div()
                    .absolute()
                    .top(px(8.0))
                    .left(px(8.0))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(rgba(0x00000088))
                    .text_xs()
                    .text_color(if is_cur { p.accent } else { rgb(0xe5e7eb) })
                    .child(format!("#{}", idx + 1)),
            )
        }));
    }

    if win_end < total {
        let remaining = total - win_end;
        let jump_next = (win_end + 4).min(total - 1);
        stack = stack.child(
            div()
                .id("reader-flow-load-next")
                .w_full()
                .py(px(12.0))
                .mt(px(if seamless { 0.0 } else { 4.0 }))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .when(!seamless, |el| el.rounded(px(8.0)))
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(p.accent)
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface_hover))
                .on_click(cx.listener(move |t, _, w, cx| {
                    t.select_index(jump_next, w, cx);
                }))
                .child(format!("↓ 后面还有 {remaining} 页 — 点击继续加载")),
        );
    }

    // Bottom breathing room for floating HUD
    stack = stack.child(div().h(px(56.0)));

    div()
        .id("reader-flow-root")
        .size_full()
        .relative()
        .bg(p.canvas_bg)
        .overflow_hidden()
        .child(
            div()
                .id("reader-flow-scroll")
                .size_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .items_center()
                .child(stack),
        )
        .child(
            div().absolute().bottom(px(12.0)).right(px(16.0)).child(
                glass_bar_surface(div(), p, liquid_glass, 999.0, true, true)
                    .px(px(10.0))
                    .py(px(4.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .text_xs()
                    .child(glass_highlight_strip(p, liquid_glass))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.text)
                            .child(format!(
                                "{} · 第 {}/{} 页 · {}%",
                                if seamless {
                                    "条漫无缝"
                                } else {
                                    "连续卷轴"
                                },
                                cur + 1,
                                total,
                                this.config.reader_flow_width_pct
                            )),
                    )
                    .child(
                        div()
                            .id("reader-flow-toggle-seamless")
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .text_color(p.accent)
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.surface_hover))
                            .on_click(cx.listener(move |t, _, w, cx| {
                                let next = if seamless {
                                    ReadingMode::VerticalFlow
                                } else {
                                    ReadingMode::WebtoonSeamless
                                };
                                t.set_reading_mode(next, w, cx);
                            }))
                            .child(if seamless { "切卷轴" } else { "切无缝" }),
                    )
                    .child(
                        div()
                            .id("reader-flow-single")
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .text_color(p.text_muted)
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                            .on_click(cx.listener(|t, _, w, cx| {
                                t.set_reading_mode(ReadingMode::Single, w, cx);
                            }))
                            .child("单页"),
                    ),
            ),
        )
}

fn render_grid_overview_view(
    this: &LumeView,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let total = this.entries.len();
    let cur = this.current_index.unwrap_or(0).min(total.saturating_sub(1));
    let win_start = cur.saturating_sub(48);
    let win_end = (cur + 96).min(total);

    let mut grid = div()
        .w_full()
        .p(px(16.0))
        .pb(px(64.0))
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(12.0))
        .content_start();

    if win_start > 0 {
        let jump_prev = win_start.saturating_sub(48);
        grid = grid.child(
            div()
                .id("reader-grid-prev-batch")
                .w_full()
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(p.accent)
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface_hover))
                .on_click(cx.listener(move |t, _, w, cx| {
                    t.select_index(jump_prev, w, cx);
                }))
                .child(format!("↑ 前面还有 {win_start} 项 — 点击查看前一批")),
        );
    }

    for idx in win_start..win_end {
        let entry = &this.entries[idx];
        let is_cur = idx == cur;
        let is_fav = this.is_favorite(&entry.path);
        let thumb = this.cache.get_thumb(&entry.path).or_else(|| {
            this.cache
                .peek(&entry.path)
                .map(|d| Arc::clone(&d.render_image))
        });
        let cull_badge = this
            .smart_cull_report
            .as_ref()
            .and_then(|r| r.badges.get(&entry.path).copied());
        let name = entry.name.clone();
        let ext = entry.ext.to_ascii_uppercase();

        let card = div()
            .id(("reader-grid-card", idx))
            .w(px(176.0))
            .rounded(px(8.0))
            .bg(p.surface)
            .border_2()
            .border_color(if is_cur { p.accent } else { p.border })
            .overflow_hidden()
            .flex()
            .flex_col()
            .cursor_pointer()
            .hover(move |s| s.border_color(p.accent))
            .on_click(cx.listener(move |t, _, w, cx| {
                t.select_index(idx, w, cx);
                t.set_reading_mode(ReadingMode::Single, w, cx);
            }))
            .child(
                div()
                    .w_full()
                    .h(px(126.0))
                    .relative()
                    .bg(p.canvas_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(if let Some(timg) = thumb {
                        img(timg)
                            .size_full()
                            .object_fit(ObjectFit::Cover)
                            .into_any_element()
                    } else {
                        div()
                            .text_xs()
                            .text_color(p.text_dim)
                            .child(ext)
                            .into_any_element()
                    })
                    .child(
                        div()
                            .absolute()
                            .top(px(5.0))
                            .left(px(5.0))
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(rgba(0x00000099))
                            .text_xs()
                            .text_color(if is_cur { p.accent } else { rgb(0xe5e7eb) })
                            .child(format!("#{}", idx + 1)),
                    )
                    .when(is_fav, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top(px(5.0))
                                .right(px(5.0))
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(rgba(0x00000099))
                                .text_xs()
                                .text_color(rgb(0xfbbf24))
                                .child("★"),
                        )
                    })
                    .when_some(cull_badge, |el, (group_id, is_best, _)| {
                        el.child(
                            div()
                                .absolute()
                                .bottom(px(5.0))
                                .left(px(5.0))
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(if is_best {
                                    rgba(0x16a34acc)
                                } else {
                                    rgba(0x00000099)
                                })
                                .text_xs()
                                .text_color(rgb(0xf8fafc))
                                .child(if is_best {
                                    format!("#{group_id}★")
                                } else {
                                    format!("#{group_id}")
                                }),
                        )
                    }),
            )
            .child(
                div()
                    .px(px(8.0))
                    .py(px(6.0))
                    .text_xs()
                    .text_color(if is_cur { p.accent } else { p.text_muted })
                    .truncate()
                    .child(name),
            );

        grid = grid.child(card);
    }

    if win_end < total {
        let remaining = total - win_end;
        let jump_next = (win_end + 12).min(total - 1);
        grid = grid.child(
            div()
                .id("reader-grid-next-batch")
                .w_full()
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(p.accent)
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface_hover))
                .on_click(cx.listener(move |t, _, w, cx| {
                    t.select_index(jump_next, w, cx);
                }))
                .child(format!("↓ 后面还有 {remaining} 项 — 点击查看下一批")),
        );
    }

    div()
        .id("reader-grid-root")
        .size_full()
        .relative()
        .bg(p.canvas_bg)
        .overflow_hidden()
        .child(
            div()
                .id("reader-grid-scroll")
                .size_full()
                .overflow_y_scroll()
                .child(grid),
        )
        .child(
            div().absolute().bottom(px(12.0)).right(px(16.0)).child(
                glass_bar_surface(div(), p, liquid_glass, 999.0, true, true)
                    .px(px(10.0))
                    .py(px(4.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .text_xs()
                    .child(glass_highlight_strip(p, liquid_glass))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.text)
                            .child(format!("网格总览 · 共 {total} 项")),
                    )
                    .child(
                        div()
                            .id("reader-grid-exit")
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .text_color(p.accent)
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.surface_hover))
                            .on_click(cx.listener(|t, _, w, cx| {
                                t.set_reading_mode(ReadingMode::Single, w, cx);
                            }))
                            .child("返回单页 (Esc)"),
                    ),
            ),
        )
}

/// Floating popover menu to configure reading mode, direction, double-page options, and flow width.
pub(super) fn render_reader_mode_menu(
    this: &LumeView,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let cur_mode = this.config.reading_mode;
    let cur_dir = this.config.reading_direction;
    let cover_single = this.config.reader_cover_single;
    let wide_solo = this.config.reader_wide_solo;
    let cur_width = this.config.reader_flow_width_pct;

    let mut mode_list = div().flex().flex_col().gap(px(4.0));
    for &mode in ReadingMode::ALL {
        let active = mode == cur_mode;
        mode_list = mode_list.child(
            div()
                .id(("reader-menu-mode", mode as usize))
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(6.0))
                .bg(if active { p.surface_hover } else { p.surface })
                .border_1()
                .border_color(if active { p.accent } else { p.border })
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface_hover))
                .on_click(cx.listener(move |t, _, w, cx| {
                    t.show_reader_menu = false;
                    t.set_reading_mode(mode, w, cx);
                }))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if active { p.accent } else { p.text })
                                .child(mode.label()),
                        )
                        .when(active, |el| {
                            el.child(div().text_xs().text_color(p.accent).child("当前"))
                        }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_dim)
                        .child(mode_description(mode)),
                ),
        );
    }

    let mut width_row = div().flex().flex_row().items_center().gap(px(6.0));
    for pct in [60u8, 75, 82, 100] {
        let active = cur_width == pct;
        width_row = width_row.child(
            div()
                .id(("reader-menu-width", pct as usize))
                .flex_1()
                .py(px(4.0))
                .rounded(px(5.0))
                .bg(if active { p.surface_hover } else { p.surface })
                .border_1()
                .border_color(if active { p.accent } else { p.border })
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(if active { p.accent } else { p.text_muted })
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface_hover))
                .on_click(cx.listener(move |t, _, _, cx| {
                    t.set_reader_flow_width_pct(pct, cx);
                }))
                .child(format!("{pct}%")),
        );
    }

    div()
        .id("reader-menu-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_click(cx.listener(|t, _, _, cx| {
            cx.stop_propagation();
            t.show_reader_menu = false;
            cx.notify();
        }))
        .child(
            glass_bar_surface(div(), p, liquid_glass, 12.0, true, true)
                .id("reader-menu-card")
                .absolute()
                .top(px(74.0))
                .left(px(260.0))
                .w(px(300.0))
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .occlude()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(glass_highlight_strip(p, liquid_glass))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child("阅读与画廊模式"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_dim)
                                .child("Shift+M 循环切换"),
                        ),
                )
                .child(mode_list)
                .child(div().h(px(1.0)).w_full().bg(p.border))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().text_color(p.text_muted).child("翻页方向"))
                        .child(
                            div()
                                .id("reader-menu-dir")
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(5.0))
                                .bg(p.surface)
                                .border_1()
                                .border_color(if cur_dir == ReadingDirection::Rtl {
                                    p.accent
                                } else {
                                    p.border
                                })
                                .text_xs()
                                .text_color(if cur_dir == ReadingDirection::Rtl {
                                    p.accent
                                } else {
                                    p.text
                                })
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover))
                                .on_click(cx.listener(|t, _, _, cx| {
                                    t.toggle_reading_direction(cx);
                                }))
                                .child(format!("{} (Shift+D)", cur_dir.short_label())),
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
                                .id("reader-menu-cover")
                                .flex_1()
                                .py(px(5.0))
                                .rounded(px(5.0))
                                .bg(if cover_single {
                                    p.surface_hover
                                } else {
                                    p.surface
                                })
                                .border_1()
                                .border_color(if cover_single { p.accent } else { p.border })
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(if cover_single { p.accent } else { p.text_muted })
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover))
                                .on_click(cx.listener(|t, _, _, cx| {
                                    t.toggle_reader_cover_single(cx);
                                }))
                                .child(if cover_single {
                                    "封面单页 ✓"
                                } else {
                                    "封面单页"
                                }),
                        )
                        .child(
                            div()
                                .id("reader-menu-wide")
                                .flex_1()
                                .py(px(5.0))
                                .rounded(px(5.0))
                                .bg(if wide_solo {
                                    p.surface_hover
                                } else {
                                    p.surface
                                })
                                .border_1()
                                .border_color(if wide_solo { p.accent } else { p.border })
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(if wide_solo { p.accent } else { p.text_muted })
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover))
                                .on_click(cx.listener(|t, _, _, cx| {
                                    t.toggle_reader_wide_solo(cx);
                                }))
                                .child(if wide_solo {
                                    "宽图独占 ✓"
                                } else {
                                    "宽图独占"
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_muted)
                                .child("卷轴 / 条漫显示宽度"),
                        )
                        .child(width_row),
                ),
        )
}
