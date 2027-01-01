use super::*;
use crate::reader_mode::{ReadingDirection, ReadingMode};

fn mode_description(mode: ReadingMode) -> &'static str {
    match mode {
        ReadingMode::Single => "GPU 单图精细缩放与审片",
        ReadingMode::DoublePage => "左右双页同屏，支持封面单页、宽图独占与缩放",
        ReadingMode::VerticalFlow => "分页纵向卷轴，页间留白+圆角卡片+页码标",
        ReadingMode::WebtoonSeamless => "0 间距上下无缝拼接，去边框与页码，适合条漫",
        ReadingMode::GridOverview => "整窗缩略图画廊，点击任意项直达单页",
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
    this: &LumeView,
    canvas_w: f32,
    canvas_h: f32,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> gpui::AnyElement {
    match this.config.reading_mode {
        ReadingMode::DoublePage => {
            render_double_page_view(this, canvas_w, canvas_h, p, liquid_glass, cx)
                .into_any_element()
        }
        ReadingMode::VerticalFlow => {
            render_vertical_flow_view(this, false, canvas_w, p, liquid_glass, cx).into_any_element()
        }
        ReadingMode::WebtoonSeamless => {
            render_vertical_flow_view(this, true, canvas_w, p, liquid_glass, cx).into_any_element()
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
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let total = this.entries.len();
    let spread = this.reader_current_spread();
    let dir = this.config.reading_direction;
    let is_rtl = dir == ReadingDirection::Rtl;
    let zoom = this.reader_zoom.clamp(0.35, 3.0);
    let zoomed = zoom > 1.01;
    let zoom_pct = (zoom * 100.0).round() as u32;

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

    let single_page = spread.len() <= 1;
    let avail_h = (canvas_h - 68.0).max(160.0);
    let avail_w = (canvas_w - 28.0).max(200.0);
    let slot_max_w = if single_page {
        avail_w
    } else {
        (avail_w - 4.0) * 0.5
    };

    let mut pages_row = div()
        .min_w_full()
        .min_h_full()
        .px(px(12.0))
        .pt(px(10.0))
        .pb(px(56.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(4.0));

    for &idx in &spread {
        if let Some(entry) = this.entries.get(idx) {
            let name = entry.name.clone();
            let is_fav = this.is_favorite(&entry.path);
            let cached = cached_image_with_dims(this, &entry.path);

            let content = if let Some((render_img, nat_w, nat_h)) = cached {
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
                    .bottom(px(52.0))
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
                    .bottom(px(52.0))
                    .right_0()
                    .w(gpui::relative(0.28))
                    .cursor_pointer()
                    .on_click(cx.listener(move |t, _, w, cx| {
                        t.navigate(right_delta, w, cx);
                    })),
            )
        })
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
                                .id("reader-dp-zout")
                                .px(px(5.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .text_color(p.text_muted)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                                .on_click(cx.listener(|t, _, _, cx| {
                                    t.reader_zoom_by(1.0 / 1.2, cx);
                                }))
                                .child("−"),
                        )
                        .child(
                            div()
                                .id("reader-dp-zreset")
                                .px(px(5.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .text_color(if zoomed { p.accent } else { p.text_muted })
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                                .on_click(cx.listener(|t, _, _, cx| {
                                    t.reader_reset_zoom(cx);
                                }))
                                .child(format!("{zoom_pct}%")),
                        )
                        .child(
                            div()
                                .id("reader-dp-zin")
                                .px(px(5.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .text_color(p.text_muted)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                                .on_click(cx.listener(|t, _, _, cx| {
                                    t.reader_zoom_by(1.2, cx);
                                }))
                                .child("+"),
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
                                    "封面单页"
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
    canvas_w: f32,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let total = this.entries.len();
    let cur = this.current_index.unwrap_or(0).min(total.saturating_sub(1));
    // Keep at most 12 live images mounted in the GPUI layout/paint tree so scroll & zoom stay
    // locked at high FPS and D3D11 atlas memory stays bounded.
    let win_start = cur.saturating_sub(4);
    let win_end = (cur + 8).min(total);
    let width_pct = this.config.reader_flow_width_pct.clamp(50, 100) as f32 / 100.0;
    let zoom = this.reader_zoom.clamp(0.35, 3.0);
    let zoom_pct = (zoom * 100.0).round() as u32;

    // Compute exact column width in pixels so every image gets an exact aspect-matched height
    // (eliminating Taffy intrinsic-height letterboxing and ensuring 0px seamless stitching).
    let base_col_w = (canvas_w * width_pct).clamp(200.0, 1440.0);
    let col_w = (base_col_w * zoom)
        .round()
        .clamp(160.0, (canvas_w * 3.0).max(2400.0));

    let mut stack = div()
        .w(px(col_w))
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .when(!seamless, |el| el.gap(px(16.0)).py(px(16.0)))
        .when(seamless, |el| el.gap(px(0.0)).py(px(0.0)));

    if win_start > 0 {
        let jump_prev = win_start.saturating_sub(6);
        stack = stack.child(
            div()
                .id("reader-flow-load-prev")
                .w(px(col_w))
                .py(px(10.0))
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
        let cached = cached_image_with_dims(this, &entry.path);
        let is_cur = idx == cur;
        let name = entry.name.clone();

        let (item_h, body) = if let Some((render_img, nat_w, nat_h)) = cached {
            // Exact pixel-tight height from image aspect ratio => zero vertical letterboxing!
            let draw_h = (col_w * (nat_h / nat_w.max(1.0))).round().max(1.0);
            (
                draw_h,
                img(render_img)
                    .w(px(col_w))
                    .h(px(draw_h))
                    .object_fit(ObjectFit::Fill)
                    .into_any_element(),
            )
        } else {
            let ph_h = (col_w * 0.65).clamp(200.0, 420.0).round();
            (
                ph_h,
                div()
                    .w(px(col_w))
                    .h(px(ph_h))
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
                    .into_any_element(),
            )
        };

        let mut item = div()
            .id(("reader-flow-item", idx))
            .w(px(col_w))
            .h(px(item_h))
            .flex_none()
            .relative()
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
                .w(px(col_w))
                .py(px(12.0))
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

    // Bottom breathing room so the last page isn't covered by the floating HUD pill
    stack = stack.child(div().h(px(56.0)));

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
                .id("reader-flow-scroll")
                .size_full()
                .overflow_scroll()
                .track_scroll(&this.reader_flow_scroll)
                .child(scroll_inner),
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
                                "{} · 第 {}/{} 页",
                                if seamless {
                                    "条漫无缝"
                                } else {
                                    "连续卷轴"
                                },
                                cur + 1,
                                total
                            )),
                    )
                    .child(div().w(px(1.0)).h(px(12.0)).bg(p.border))
                    .child(
                        div()
                            .id("reader-flow-zout")
                            .px(px(5.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .text_color(p.text_muted)
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                            .on_click(cx.listener(|t, _, _, cx| {
                                t.reader_zoom_by(1.0 / 1.2, cx);
                            }))
                            .child("−"),
                    )
                    .child(
                        div()
                            .id("reader-flow-zreset")
                            .px(px(5.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .text_color(if (zoom - 1.0).abs() > 0.02 {
                                p.accent
                            } else {
                                p.text_muted
                            })
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                            .on_click(cx.listener(|t, _, _, cx| {
                                t.reader_reset_zoom(cx);
                            }))
                            .child(format!("{zoom_pct}%")),
                    )
                    .child(
                        div()
                            .id("reader-flow-zin")
                            .px(px(5.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .text_color(p.text_muted)
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                            .on_click(cx.listener(|t, _, _, cx| {
                                t.reader_zoom_by(1.2, cx);
                            }))
                            .child("+"),
                    )
                    .child(div().w(px(1.0)).h(px(12.0)).bg(p.border))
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
    // Cap live grid cards at 60 per batch so hover/scroll re-renders stay crisp even in 1000+ folders.
    let win_start = cur.saturating_sub(20);
    let win_end = (cur + 40).min(total);
    let zoom = this.reader_zoom.clamp(0.6, 2.0);
    let card_w = (176.0 * zoom).round();
    let thumb_h = (126.0 * zoom).round();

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
                                .child("卷轴 / 条漫显示宽度（Ctrl+滚轮 / +- 可缩放）"),
                        )
                        .child(width_row),
                ),
        )
}
