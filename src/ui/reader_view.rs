use super::*;
use crate::reader_mode::{ReadingDirection, ReadingMode};

fn mode_description(mode: ReadingMode) -> &'static str {
    match mode {
        ReadingMode::Single => tr(
            "GPU 单图精细缩放与审片",
            "Precision GPU single-image zoom & inspection",
        ),
        ReadingMode::DoublePage => tr(
            "左右双页同屏，支持封面单页、宽图独占与缩放",
            "Side-by-side 2-page spread with cover solo & wide auto-solo",
        ),
        ReadingMode::VerticalFlow => tr(
            "分页纵向卷轴，页间留白+圆角卡片+页码标",
            "Paged vertical scroll with spacing, cards & page badges",
        ),
        ReadingMode::WebtoonSeamless => tr(
            "0 间距上下无缝拼接，去边框与页码，适合条漫",
            "Zero-gap seamless vertical strip ideal for webtoons",
        ),
        ReadingMode::GridOverview => tr(
            "整窗缩略图画廊，点击任意项直达单页",
            "Full-window thumbnail grid; click any item to open",
        ),
    }
}

/// Fetches the best cached image for `path` along with its exact `(width, height)` in pixels
/// without cloning `ImageMetadata` or histograms.
fn cached_image_with_dims(
    this: &LumeView,
    path: &std::path::Path,
) -> Option<(Arc<RenderImage>, f32, f32)> {
    if let Some((img, w, h)) = this.cache.peek_render_dims(path) {
        return Some((img, w as f32, h as f32));
    }
    if let Some(thumb) = this.cache.get_thumb(path) {
        let sz = thumb.size(0);
        let w = (sz.width.0.max(1)) as f32;
        let h = (sz.height.0.max(1)) as f32;
        return Some((thumb, w, h));
    }
    None
}

fn scroll_wheel_dy(ev: &gpui::ScrollEvent) -> f32 {
    match ev.delta {
        gpui::ScrollDelta::Lines(p) => p.y,
        gpui::ScrollDelta::Pixels(p) => f32::from(p.y) / 40.0,
    }
}

/// Renders the active multi-mode gallery/reading viewport (all non-`Single` modes).
pub(super) fn render_reader_view(
    this: &mut LumeView,
    canvas_w: f32,
    canvas_h: f32,
    p: Palette,
    liquid_glass: bool,
    window: &mut Window,
    cx: &mut Context<LumeView>,
) -> gpui::AnyElement {
    match this.config.reading_mode {
        ReadingMode::DoublePage => {
            render_double_page_view(this, canvas_w, canvas_h, p, liquid_glass, cx)
                .into_any_element()
        }
        ReadingMode::VerticalFlow => {
            render_vertical_flow_view(this, false, canvas_w, canvas_h, p, window, cx)
                .into_any_element()
        }
        ReadingMode::WebtoonSeamless => {
            render_vertical_flow_view(this, true, canvas_w, canvas_h, p, window, cx)
                .into_any_element()
        }
        ReadingMode::GridOverview => {
            render_grid_overview_view(this, p, liquid_glass, cx).into_any_element()
        }
        ReadingMode::Single => div().size_full().into_any_element(),
    }
}

fn render_double_page_view(
    this: &LumeView,
    canvas_w: f32,
    canvas_h: f32,
    p: Palette,
    _liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let spread = this.reader_current_spread();
    let dir = this.config.reading_direction;
    let is_rtl = dir == ReadingDirection::Rtl;
    let zoom = this.reader_zoom.clamp(0.35, 3.0);
    let zoomed = zoom > 1.01;

    let single_page = spread.len() <= 1;
    let avail_h = (canvas_h - 20.0).max(160.0);
    let avail_w = (canvas_w - 24.0).max(200.0);
    let slot_max_w = if single_page {
        avail_w
    } else {
        (avail_w - 4.0) * 0.5
    };

    let mut pages_row = div()
        .min_w_full()
        .min_h_full()
        .px(px(12.0))
        .py(px(10.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(4.0));

    for &idx in &spread {
        if let Some(entry) = this.entries.get(idx) {
            let name = entry.name.clone();
            let is_fav = this.is_favorite(&entry.path);
            let is_video_entry = entry.is_video();
            let cached = cached_image_with_dims(this, &entry.path);

            let content = if is_video_entry {
                let thumb = this.cache.get_thumb(&entry.path);
                let card_w = (slot_max_w * 0.78).clamp(240.0, 520.0);
                let card_h = (card_w * 0.62).clamp(180.0, avail_h * 0.85);
                div()
                    .id(("reader-dp-page", idx))
                    .relative()
                    .w(px(card_w))
                    .h(px(card_h))
                    .rounded(px(10.0))
                    .overflow_hidden()
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .hover(move |s| s.border_color(p.accent))
                    .on_click(cx.listener(move |t, _, w, cx| {
                        cx.stop_propagation();
                        t.current_index = Some(idx);
                        t.set_reading_mode(ReadingMode::Single, w, cx);
                    }))
                    .when_some(thumb, |el, timg| {
                        el.child(img(timg).size_full().object_fit(ObjectFit::Cover))
                    })
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(rgba(0x00000066))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(6.0))
                            .px(px(12.0))
                            .child(
                                div()
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(999.0))
                                    .bg(p.accent)
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.accent_text)
                                    .child(tr("▶ 点击在单页播放视频", "▶ Click to Play Video")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0xf8fafc))
                                    .truncate()
                                    .child(name),
                            ),
                    )
                    .into_any_element()
            } else if let Some((render_img, nat_w, nat_h)) = cached {
                let fit_scale = (slot_max_w / nat_w).min(avail_h / nat_h);
                let draw_w = (nat_w * fit_scale * zoom).round().max(1.0);
                let draw_h = (nat_h * fit_scale * zoom).round().max(1.0);
                div()
                    .id(("reader-dp-page", idx))
                    .relative()
                    .flex_none()
                    .w(px(draw_w))
                    .h(px(draw_h))
                    .child(
                        img(render_img)
                            .w(px(draw_w))
                            .h(px(draw_h))
                            .object_fit(ObjectFit::Fill),
                    )
                    .when(is_fav, |el| {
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
                    })
                    .into_any_element()
            } else {
                div()
                    .id(("reader-dp-page", idx))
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
                            .child(if is_en() {
                                format!("Page {} · Loading…", idx + 1)
                            } else {
                                format!("第 {} 页 · 加载中…", idx + 1)
                            }),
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

            pages_row = pages_row.child(content);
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
        .on_scroll(cx.listener(|t, ev: &gpui::ScrollEvent, w, cx| {
            let dy = scroll_wheel_dy(ev);
            if dy.abs() < 1e-4 {
                return;
            }
            if ev.modifiers.control {
                cx.stop_propagation();
                let factor = if dy > 0.0 { 1.15 } else { 1.0 / 1.15 };
                t.reader_zoom_by(factor, cx);
            } else if t.reader_zoom <= 1.01 {
                cx.stop_propagation();
                let step = if dy > 0.0 { -1 } else { 1 };
                t.navigate(step, w, cx);
            }
        }))
        .child(
            div()
                .id("reader-dp-scroll")
                .size_full()
                .overflow_scroll()
                .child(pages_row),
        )
        // Left & right 28% click zones only when not zoomed in (so zoomed scrolling isn't hijacked)
        .when(!zoomed, |el| {
            el.child(
                div()
                    .id("reader-dp-zone-left")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(gpui::relative(0.28))
                    .cursor_pointer()
                    .on_click(cx.listener(move |t, _, w, cx| {
                        t.navigate(left_delta, w, cx);
                    })),
            )
            .child(
                div()
                    .id("reader-dp-zone-right")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(gpui::relative(0.28))
                    .cursor_pointer()
                    .on_click(cx.listener(move |t, _, w, cx| {
                        t.navigate(right_delta, w, cx);
                    })),
            )
        })
}

fn render_vertical_flow_view(
    this: &mut LumeView,
    seamless: bool,
    canvas_w: f32,
    canvas_h: f32,
    p: Palette,
    window: &mut Window,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let total = this.entries.len();
    let col_w = this.reader_flow_col_w(canvas_w);
    let gap = if seamless { 0.0 } else { 16.0 };
    let pad_y = if seamless { 0.0 } else { 16.0 };

    // Single-pass virtualized layout: compute heights and focus ONCE per frame (eliminating
    // the previous duplicate O(N) pass and `cx.notify()` churn inside `render()`).
    let scroll_y = (-f32::from(this.reader_flow_scroll.offset().y)).max(0.0);
    let probe_y = scroll_y + canvas_h * 0.35;

    let mut heights = Vec::with_capacity(total);
    let mut acc = pad_y;
    let mut vis_idx = total.saturating_sub(1);
    let mut found_vis = false;
    for idx in 0..total {
        let h = this.reader_flow_item_height(idx, col_w);
        heights.push(h);
        if !found_vis && probe_y < acc + h + gap * 0.5 {
            vis_idx = idx;
            found_vis = true;
        }
        acc += h + gap;
    }

    let focus = if total == 0 { 0 } else { vis_idx };
    if total > 0 {
        this.reader_sync_focus_from_render(focus, window, cx);
    }
    let win_start = focus.saturating_sub(3);
    let win_end = (focus + 6).min(total);

    let top_spacer_h: f32 = heights[..win_start]
        .iter()
        .map(|&h| h + gap)
        .sum::<f32>()
        .max(0.0);
    let bot_spacer_h: f32 = heights[win_end..]
        .iter()
        .map(|&h| h + gap)
        .sum::<f32>()
        .max(0.0);

    let mut stack = div()
        .w(px(col_w))
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .when(!seamless, |el| el.py(px(pad_y)));

    if top_spacer_h > 0.5 {
        stack = stack.child(div().w(px(col_w)).h(px(top_spacer_h)).flex_none());
    }

    for (pos, idx) in (win_start..win_end).enumerate() {
        let entry = &this.entries[idx];
        let is_video_entry = entry.is_video();
        let cached = if is_video_entry {
            None
        } else {
            cached_image_with_dims(this, &entry.path)
        };
        let is_cur = idx == focus;
        let name = entry.name.clone();
        let item_h = heights[idx];

        let body = if is_video_entry {
            let thumb = this.cache.get_thumb(&entry.path);
            div()
                .id(ElementId::named_usize("reader-flow-vid", idx))
                .w(px(col_w))
                .h(px(item_h))
                .relative()
                .bg(p.surface)
                .cursor_pointer()
                .on_click(cx.listener(move |t, _, w, cx| {
                    cx.stop_propagation();
                    t.current_index = Some(idx);
                    t.set_reading_mode(ReadingMode::Single, w, cx);
                }))
                .when_some(thumb, |el, timg| {
                    el.child(img(timg).size_full().object_fit(ObjectFit::Cover))
                })
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(rgba(0x00000066))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(999.0))
                                .bg(p.accent)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.accent_text)
                                .child(tr("▶ 视频项 · 点击在单页播放", "▶ Video · Click to Play")),
                        )
                        .child(div().text_xs().text_color(rgb(0xf8fafc)).child(name)),
                )
                .into_any_element()
        } else if let Some((render_img, _, _)) = cached {
            img(render_img)
                .w(px(col_w))
                .h(px(item_h))
                .object_fit(ObjectFit::Fill)
                .into_any_element()
        } else {
            div()
                .w(px(col_w))
                .h(px(item_h))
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
                        .child(if is_en() {
                            format!("Page {} · Loading…", idx + 1)
                        } else {
                            format!("第 {} 页 · 加载中…", idx + 1)
                        }),
                )
                .child(div().text_xs().text_color(p.text_dim).child(name))
                .into_any_element()
        };

        let mut item = div()
            .id(("reader-flow-item", idx))
            .w(px(col_w))
            .h(px(item_h))
            .flex_none()
            .relative()
            .when(!seamless && pos > 0, |el| el.mt(px(gap)));

        if !seamless {
            item = item
                .rounded(px(8.0))
                .overflow_hidden()
                .border_1()
                .border_color(if is_cur { p.accent } else { p.border });
        }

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

    if bot_spacer_h > 0.5 {
        let trailing_gap = if !seamless && win_end > win_start {
            gap
        } else {
            0.0
        };
        stack = stack.child(
            div()
                .w(px(col_w))
                .h(px((bot_spacer_h + trailing_gap).max(0.0)))
                .flex_none(),
        );
    }

    let scroll_inner = div()
        .min_w_full()
        .flex()
        .flex_col()
        .items_center()
        .child(stack);

    div()
        .id("reader-flow-root")
        .size_full()
        .relative()
        .bg(p.canvas_bg)
        .overflow_hidden()
        .on_scroll(cx.listener(move |t, ev: &gpui::ScrollEvent, w, cx| {
            if ev.modifiers.control {
                let dy = scroll_wheel_dy(ev);
                if dy.abs() > 1e-4 {
                    cx.stop_propagation();
                    let factor = if dy > 0.0 { 1.15 } else { 1.0 / 1.15 };
                    t.reader_zoom_by(factor, cx);
                }
            } else {
                t.reader_sync_scroll_focus(canvas_w, canvas_h, w, cx);
            }
        }))
        .child(
            div()
                .id("reader-flow-scroll")
                .size_full()
                .overflow_scroll()
                .track_scroll(&this.reader_flow_scroll)
                .child(scroll_inner),
        )
}

fn render_grid_overview_view(
    this: &LumeView,
    p: Palette,
    _liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let total = this.entries.len();
    let cur = this.current_index.unwrap_or(0).min(total.saturating_sub(1));
    // Cap live grid cards at 60 per batch so hover/scroll re-renders stay crisp even in 1000+ folders.
    let win_start = cur.saturating_sub(20);
    let win_end = (cur + 40).min(total);
    let zoom = this.reader_zoom.clamp(0.6, 2.0);
    let card_w = (176.0 * zoom).round();
    let thumb_h = (126.0 * zoom).round();

    let mut grid = div()
        .w_full()
        .p(px(16.0))
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(12.0))
        .content_start();

    if win_start > 0 {
        let jump_prev = win_start.saturating_sub(20);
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
                    t.reader_grid_jump(jump_prev, w, cx);
                }))
                .child(if is_en() {
                    format!("↑ {win_start} earlier items — click to load previous batch")
                } else {
                    format!("↑ 前面还有 {win_start} 项 — 点击查看前一批")
                }),
        );
    }

    for idx in win_start..win_end {
        let entry = &this.entries[idx];
        let is_cur = idx == cur;
        let is_fav = this.is_favorite(&entry.path);
        let thumb = this.cache.get_thumb(&entry.path).or_else(|| {
            this.cache
                .peek_render_dims(&entry.path)
                .map(|(img, _, _)| img)
        });
        let cull_badge = this
            .smart_cull_report
            .as_ref()
            .and_then(|r| r.badges.get(&entry.path).copied());
        let name = entry.name.clone();
        let ext = entry.ext.to_ascii_uppercase();

        let card = div()
            .id(("reader-grid-card", idx))
            .w(px(card_w))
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
                    .h(px(thumb_h))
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
                    t.reader_grid_jump(jump_next, w, cx);
                }))
                .child(if is_en() {
                    format!("↓ {remaining} more items — click to load next batch")
                } else {
                    format!("↓ 后面还有 {remaining} 项 — 点击查看下一批")
                }),
        );
    }

    div()
        .id("reader-grid-root")
        .size_full()
        .relative()
        .bg(p.canvas_bg)
        .overflow_hidden()
        .on_scroll(cx.listener(|t, ev: &gpui::ScrollEvent, _, cx| {
            if ev.modifiers.control {
                let dy = scroll_wheel_dy(ev);
                if dy.abs() > 1e-4 {
                    cx.stop_propagation();
                    let factor = if dy > 0.0 { 1.15 } else { 1.0 / 1.15 };
                    t.reader_zoom_by(factor, cx);
                }
            }
        }))
        .child(
            div()
                .id("reader-grid-scroll")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&this.reader_grid_scroll)
                .child(grid),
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
                            el.child(
                                div()
                                    .text_xs()
                                    .text_color(p.accent)
                                    .child(tr("当前", "Active")),
                            )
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
                                .child(tr("阅读与画廊模式", "Reading & Gallery Modes")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_dim)
                                .child(tr("Shift+M 循环切换", "Shift+M to cycle")),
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
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_muted)
                                .child(tr("翻页方向", "Direction")),
                        )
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
                                .on_click(cx.listener(|t, _, w, cx| {
                                    t.toggle_reader_cover_single(w, cx);
                                }))
                                .child(if cover_single {
                                    tr("封面单页 ✓", "Cover Solo ✓")
                                } else {
                                    tr("封面单页", "Cover Solo")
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
                                .on_click(cx.listener(|t, _, w, cx| {
                                    t.toggle_reader_wide_solo(w, cx);
                                }))
                                .child(if wide_solo {
                                    tr("宽图独占 ✓", "Wide Solo ✓")
                                } else {
                                    tr("宽图独占", "Wide Solo")
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(div().text_xs().text_color(p.text_muted).child(tr(
                            "卷轴 / 条漫显示宽度（Ctrl+滚轮 / +- 可缩放）",
                            "Scroll / Webtoon Width (Ctrl+Wheel or +/- to zoom)",
                        )))
                        .child(width_row),
                ),
        )
}
