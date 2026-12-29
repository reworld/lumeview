use crate::app::LumeView;
use crate::folder::format_file_size;
use crate::theme::{CheckerMode, Palette};
use crate::viewport::ZoomMode;
use gpui::{
    Bounds, Context, Corners, CursorStyle, ExternalPaths, FontWeight, MouseButton, ObjectFit,
    Pixels, RenderImage, Rgba, SharedString, Window, WindowControlArea, canvas, div, fill, img,
    outline, point, prelude::*, px, rgb, rgba, size,
};
use std::sync::Arc;

pub fn render_root(
    this: &mut LumeView,
    window: &mut Window,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let p = this.palette();
    let has_image = this.current_entry().is_some();
    let show_chrome = !this.show_clean_mode;

    div()
        .id("lumeview-root")
        .key_context("LumeView")
        .track_focus(&this.focus_handle)
        .size_full()
        .flex()
        .flex_col()
        .bg(p.canvas_bg)
        .text_color(p.text)
        .text_sm()
        .overflow_hidden()
        .on_key_down(cx.listener(LumeView::handle_key_down))
        .on_drop::<ExternalPaths>(cx.listener(LumeView::handle_external_drop))
        .when(show_chrome, |el| el.child(render_titlebar(this, p, window, cx)))
        .when(show_chrome && this.config.show_toolbar, |el| {
            el.child(render_toolbar(this, p, cx))
        })
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .relative()
                .flex()
                .flex_row()
                .overflow_hidden()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .relative()
                        .child(if has_image {
                            render_viewport_canvas(this, p, cx).into_any_element()
                        } else {
                            render_empty_state(p, cx).into_any_element()
                        })
                        .when(this.color_picker_active, |el| {
                            el.child(render_color_picker_hud(this, p))
                        })
                        .when_some(this.toast.clone(), |el, (msg, _, _)| {
                            el.child(render_toast(msg, p))
                        })
                        .when(this.show_help, |el| el.child(render_help_overlay(p, cx)))
                        .when(this.slideshow_active, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .top(px(12.0))
                                    .left(px(16.0))
                                    .px(px(10.0))
                                    .py(px(4.0))
                                    .rounded(px(999.0))
                                    .bg(p.chrome_bg_glass)
                                    .border_1()
                                    .border_color(p.accent)
                                    .text_xs()
                                    .text_color(p.accent)
                                    .child("幻灯片播放中 · 按 S 停止"),
                            )
                        }),
                )
                .when(show_chrome && this.config.show_inspector && has_image, |el| {
                    el.child(render_inspector(this, p, cx))
                }),
        )
        .when(show_chrome && this.config.show_gallery && !this.entries.is_empty(), |el| {
            el.child(render_gallery_strip(this, p, cx))
        })
        .when(show_chrome, |el| el.child(render_status_bar(this, p, cx)))
}

fn render_titlebar(
    this: &LumeView,
    p: Palette,
    window: &Window,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let title = if let Some(entry) = this.current_entry() {
        let idx = this.current_index.unwrap_or(0) + 1;
        format!("{}  ·  {}/{}", entry.name, idx, this.entries.len())
    } else {
        "LumeView — 轻量 GPU 图片浏览器".to_string()
    };

    let is_max = window.is_maximized();

    div()
        .h(px(36.0))
        .w_full()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .bg(p.chrome_bg)
        .border_b_1()
        .border_color(p.border)
        .child(
            div()
                .flex_1()
                .h_full()
                .px(px(12.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .window_control_area(WindowControlArea::Drag)
                .child(
                    div()
                        .w(px(18.0))
                        .h(px(18.0))
                        .rounded(px(5.0))
                        .bg(p.accent_bg)
                        .border_1()
                        .border_color(p.accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent)
                        .child("L"),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .truncate()
                        .child(title),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .h_full()
                .items_center()
                .child(win_ctrl_btn("win-min", "—", p, false, WindowControlArea::Min, cx.listener(|_, _, w, _| w.minimize_window())))
                .child(win_ctrl_btn(
                    "win-max",
                    if is_max { "❐" } else { "□" },
                    p,
                    false,
                    WindowControlArea::Max,
                    cx.listener(|_, _, w, _| w.zoom_window()),
                ))
                .child(win_ctrl_btn("win-close", "×", p, true, WindowControlArea::Close, cx.listener(|_, _, w, _| w.remove_window()))),
        )
}

fn win_ctrl_btn(
    id: &'static str,
    glyph: &'static str,
    p: Palette,
    is_close: bool,
    area: WindowControlArea,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(44.0))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .text_color(p.text_muted)
        .cursor_pointer()
        .window_control_area(area)
        .hover(move |s| {
            if is_close {
                s.bg(p.danger_hover).text_color(rgb(0xffffff))
            } else {
                s.bg(p.surface_hover).text_color(p.text)
            }
        })
        .on_click(on_click)
        .child(glyph)
}

fn render_toolbar(this: &LumeView, p: Palette, cx: &mut Context<LumeView>) -> impl IntoElement {
    let has_img = this.active_image.is_some();
    let is_anim = this
        .active_image
        .as_ref()
        .is_some_and(|i| i.meta.is_animated);

    div()
        .h(px(44.0))
        .w_full()
        .flex_none()
        .px(px(10.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .bg(p.chrome_bg)
        .border_b_1()
        .border_color(p.border)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(tb_btn("tb-open", "打开", false, true, p, cx.listener(|t, _, w, cx| t.open_file_dialog(w, cx))))
                .child(tb_btn("tb-dir", "目录", false, true, p, cx.listener(|t, _, w, cx| t.open_folder_dialog(w, cx))))
                .child(sep(p))
                .child(tb_btn("tb-prev", "‹", false, !this.entries.is_empty(), p, cx.listener(|t, _, w, cx| t.navigate(-1, w, cx))))
                .child(tb_btn("tb-next", "›", false, !this.entries.is_empty(), p, cx.listener(|t, _, w, cx| t.navigate(1, w, cx))))
                .child(sep(p))
                .child(tb_btn("tb-zout", "−", false, has_img, p, cx.listener(|t, _, _, cx| t.zoom_by(1.0 / 1.25, None, cx))))
                .child(tb_btn("tb-fit", "适应", this.viewport.mode == ZoomMode::AutoFit, has_img, p, cx.listener(|t, _, _, cx| t.set_zoom_mode(ZoomMode::AutoFit, cx))))
                .child(tb_btn("tb-100", "1:1", this.viewport.mode == ZoomMode::ActualSize, has_img, p, cx.listener(|t, _, _, cx| t.set_zoom_mode(ZoomMode::ActualSize, cx))))
                .child(tb_btn("tb-zin", "+", false, has_img, p, cx.listener(|t, _, _, cx| t.zoom_by(1.25, None, cx))))
                .child(tb_btn("tb-zlock", "锁缩放", this.config.lock_zoom, true, p, cx.listener(|t, _, _, cx| t.toggle_lock_zoom(cx))))
                .child(sep(p))
                .child(tb_btn("tb-rotl", "↶", false, has_img, p, cx.listener(|t, _, w, cx| t.rotate_ccw(w, cx))))
                .child(tb_btn("tb-rotr", "↷", false, has_img, p, cx.listener(|t, _, w, cx| t.rotate_cw(w, cx))))
                .child(tb_btn("tb-fliph", "⇄", this.transform.flip_h, has_img, p, cx.listener(|t, _, w, cx| t.flip_h(w, cx))))
                .child(tb_btn("tb-flipv", "⇅", this.transform.flip_v, has_img, p, cx.listener(|t, _, w, cx| t.flip_v(w, cx))))
                .when(is_anim, |el| {
                    el.child(sep(p))
                        .child(tb_btn("tb-aprev", "|‹", false, true, p, cx.listener(|t, _, _, cx| t.step_frame(-1, cx))))
                        .child(tb_btn(
                            "tb-aplay",
                            if this.anim_playing { "暂停" } else { "播放" },
                            this.anim_playing,
                            true,
                            p,
                            cx.listener(|t, _, w, cx| t.toggle_animation(w, cx)),
                        ))
                        .child(tb_btn("tb-anext", "›|", false, true, p, cx.listener(|t, _, _, cx| t.step_frame(1, cx))))
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(tb_btn("tb-checker", this.config.checker.label(), this.config.checker != CheckerMode::None, true, p, cx.listener(|t, _, _, cx| t.cycle_checker(cx))))
                .child(tb_btn("tb-gray", "灰度", this.grayscale, has_img, p, cx.listener(|t, _, _, cx| t.toggle_grayscale(cx))))
                .child(tb_btn("tb-pick", "取色", this.color_picker_active, has_img, p, cx.listener(|t, _, _, cx| t.toggle_color_picker(cx))))
                .child(tb_btn("tb-slide", "幻灯", this.slideshow_active, this.entries.len() > 1, p, cx.listener(|t, _, w, cx| t.toggle_slideshow(w, cx))))
                .child(sep(p))
                .child(tb_btn("tb-save", "保存", false, has_img, p, cx.listener(|t, _, w, cx| t.save_as_dialog(w, cx))))
                .child(tb_btn("tb-copy", "复制", false, has_img, p, cx.listener(|t, _, _, cx| t.copy_image_to_clipboard(cx))))
                .child(tb_btn("tb-reveal", "定位", false, this.current_entry().is_some(), p, cx.listener(|t, _, _, cx| t.reveal_current(cx))))
                .child(tb_btn("tb-del", "删除", false, this.current_entry().is_some(), p, cx.listener(|t, _, w, cx| t.delete_current_to_trash(w, cx))))
                .child(sep(p))
                .child(tb_btn("tb-gal", "缩略图", this.config.show_gallery, true, p, cx.listener(|t, _, _, cx| t.toggle_gallery(cx))))
                .child(tb_btn("tb-info", "信息", this.config.show_inspector, true, p, cx.listener(|t, _, _, cx| t.toggle_inspector(cx))))
                .child(tb_btn("tb-theme", this.config.theme.label(), false, true, p, cx.listener(|t, _, _, cx| t.cycle_theme(cx))))
                .child(tb_btn("tb-help", "?", this.show_help, true, p, cx.listener(|t, _, _, cx| {
                    t.show_help = !t.show_help;
                    cx.notify();
                }))),
        )
}

fn sep(p: Palette) -> impl IntoElement {
    div().w(px(1.0)).h(px(18.0)).mx(px(3.0)).bg(p.border)
}

fn tb_btn(
    id: &'static str,
    label: &'static str,
    active: bool,
    enabled: bool,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let fg = if !enabled {
        p.text_dim
    } else if active {
        p.accent
    } else {
        p.text
    };
    div()
        .id(id)
        .h(px(28.0))
        .px(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .bg(if active { p.surface_active } else { p.surface })
        .border_1()
        .border_color(if active { p.accent } else { p.border })
        .when(enabled, move |el| {
            el.cursor_pointer()
                .hover(move |s| s.bg(if active { p.surface_active } else { p.surface_hover }))
                .on_click(on_click)
        })
        .child(label)
}

fn render_viewport_canvas(
    this: &mut LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let displayed = this.displayed_image();
    let frame_idx = this.current_frame;
    let grayscale = this.grayscale;
    let has_alpha = this
        .active_image
        .as_ref()
        .is_some_and(|i| i.meta.has_alpha);
    let checker_mode = this.config.checker;
    let viewport = this.viewport;
    let device_scale = this.device_scale;
    let padding = this.canvas_padding();
    let loading = this.loading_active;
    let err = this.load_error.clone();
    let cursor = if this.color_picker_active {
        CursorStyle::Crosshair
    } else if this.dragging {
        CursorStyle::ClosedHand
    } else if matches!(this.viewport.mode, ZoomMode::AutoFit | ZoomMode::FitWindow) {
        CursorStyle::Arrow
    } else {
        CursorStyle::OpenHand
    };
    let displayed_dims = displayed.as_ref().map(|(_, w, h)| (*w, *h));
    let entity = cx.entity().clone();

    div()
        .id("viewer-canvas-wrap")
        .size_full()
        .relative()
        .overflow_hidden()
        .cursor(cursor)
        .on_mouse_down(MouseButton::Left, cx.listener(LumeView::handle_canvas_mouse_down))
        .on_mouse_move(cx.listener(LumeView::handle_canvas_mouse_move))
        .on_mouse_up(MouseButton::Left, cx.listener(LumeView::handle_canvas_mouse_up))
        .on_scroll(cx.listener(LumeView::handle_canvas_scroll))
        .child(
            canvas(
                move |bounds, _window, cx| {
                    entity.update(cx, |this, _| {
                        this.viewport_origin = bounds.origin;
                        this.viewport_size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                        if let Some((w, h)) = displayed_dims {
                            this.last_rect = viewport.compute_rect(
                                f32::from(bounds.size.width),
                                f32::from(bounds.size.height),
                                w,
                                h,
                                device_scale,
                                padding,
                            );
                        }
                    });
                    bounds
                },
                move |bounds, _state, window, _cx| {
                    let Some((render_img, img_w, img_h)) = displayed else {
                        return;
                    };
                    let vw = f32::from(bounds.size.width);
                    let vh = f32::from(bounds.size.height);
                    let (rx, ry, rw, rh, _scale) =
                        viewport.compute_rect(vw, vh, img_w, img_h, device_scale, padding);
                    let image_bounds = Bounds {
                        origin: point(bounds.origin.x + px(rx), bounds.origin.y + px(ry)),
                        size: size(px(rw), px(rh)),
                    };

                    // Paint checkerboard only inside the visible part of transparent images (zero overdraw on opaque photos).
                    let vis = bounds.intersect(&image_bounds);
                    if vis.size.width > Pixels::ZERO && vis.size.height > Pixels::ZERO {
                        if has_alpha && checker_mode != CheckerMode::None {
                            paint_checkerboard(vis, p.checker_a, p.checker_b, window);
                        }
                        let safe_frame = frame_idx.min(render_img.frame_count().saturating_sub(1));
                        let _ = window.paint_image(
                            bounds,
                            image_bounds,
                            Corners::default(),
                            render_img,
                            safe_frame,
                            grayscale,
                        );
                        // Subtle 1px hairline border around image for crisp framing.
                        window.paint_quad(outline(vis, p.border, gpui::BorderStyle::Solid));
                    }
                },
            )
            .size_full(),
        )
        .when(loading && this.active_image.is_none(), |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(8.0))
                            .rounded(px(8.0))
                            .bg(p.chrome_bg_glass)
                            .border_1()
                            .border_color(p.border)
                            .text_color(p.text_muted)
                            .child("正在高速解码…"),
                    ),
            )
        })
        .when_some(err, |el, msg| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .max_w(px(460.0))
                            .p(px(18.0))
                            .rounded(px(10.0))
                            .bg(p.panel_bg)
                            .border_1()
                            .border_color(p.danger_hover)
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.danger_hover)
                                    .child("图片加载失败"),
                            )
                            .child(div().text_xs().text_color(p.text_muted).child(msg)),
                    ),
            )
        })
}

fn paint_checkerboard(vis: Bounds<Pixels>, a: Rgba, b: Rgba, window: &mut Window) {
    // Base fill with color A, then draw color B squares only on alternating cells (half the quads!).
    window.paint_quad(fill(vis, a));
    let tile = 14.0_f32;
    let w = f32::from(vis.size.width);
    let h = f32::from(vis.size.height);
    let cols = (w / tile).ceil() as usize;
    let rows = (h / tile).ceil() as usize;
    // Cap quad count if viewport is massive; scale tile cleanly if needed.
    let eff_tile = if cols.saturating_mul(rows) > 3600 {
        ((w * h) / 1800.0).sqrt().max(tile)
    } else {
        tile
    };
    let eff_cols = (w / eff_tile).ceil() as usize;
    let eff_rows = (h / eff_tile).ceil() as usize;

    for r in 0..eff_rows {
        let ty = r as f32 * eff_tile;
        let th = (h - ty).min(eff_tile);
        let start_c = if r % 2 == 0 { 0 } else { 1 };
        let mut c = start_c;
        while c < eff_cols {
            let tx = c as f32 * eff_tile;
            let tw = (w - tx).min(eff_tile);
            window.paint_quad(fill(
                Bounds {
                    origin: point(vis.origin.x + px(tx), vis.origin.y + px(ty)),
                    size: size(px(tw), px(th)),
                },
                b,
            ));
            c += 2;
        }
    }
}

fn render_empty_state(p: Palette, cx: &mut Context<LumeView>) -> impl IntoElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(440.0))
                .p(px(36.0))
                .rounded(px(16.0))
                .bg(p.chrome_bg)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(14.0))
                .child(
                    div()
                        .w(px(56.0))
                        .h(px(56.0))
                        .rounded(px(14.0))
                        .bg(p.accent_bg)
                        .border_1()
                        .border_color(p.accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent)
                        .child("LV"),
                )
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child("LumeView"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_muted)
                        .child("拖拽图片或文件夹到此处，支持 JPG / PNG / WebP / GIF / SVG / JXL / TIFF / EXR"),
                )
                .child(
                    div()
                        .mt(px(8.0))
                        .flex()
                        .flex_row()
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("empty-open-file")
                                .px(px(18.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(p.accent)
                                .text_color(rgb(0x082f49))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_xs()
                                .cursor_pointer()
                                .on_click(cx.listener(|t, _, w, cx| t.open_file_dialog(w, cx)))
                                .child("打开图片 (Ctrl+O)"),
                        )
                        .child(
                            div()
                                .id("empty-open-dir")
                                .px(px(18.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(p.surface)
                                .border_1()
                                .border_color(p.border)
                                .text_color(p.text)
                                .text_xs()
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover))
                                .on_click(cx.listener(|t, _, w, cx| t.open_folder_dialog(w, cx)))
                                .child("打开文件夹"),
                        ),
                ),
        )
}

fn render_gallery_strip(
    this: &mut LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    const ITEM_W: f32 = 74.0;
    const ITEM_GAP: f32 = 8.0;
    const ITEM_PITCH: f32 = ITEM_W + ITEM_GAP;

    let view_w = this.viewport_size.0.max(600.0);
    let scroll = this.gallery_scroll_offset;
    let total = this.entries.len();
    let first = ((scroll / ITEM_PITCH).floor() as isize - 2).max(0) as usize;
    let visible_count = ((view_w / ITEM_PITCH).ceil() as usize) + 6;
    let last = (first + visible_count).min(total);
    let active_idx = this.current_index;

    let mut items = Vec::with_capacity(last.saturating_sub(first));
    for i in first..last {
        let entry = this.entries[i].clone();
        let is_active = active_idx == Some(i);
        let thumb: Option<Arc<RenderImage>> = this.cache.get_thumb(&entry.path);
        if thumb.is_none() {
            this.cache.request_thumb(&entry.path);
        }
        let left_px = i as f32 * ITEM_PITCH - scroll + 8.0;

        items.push(
            div()
                .id(SharedString::from(format!("gal-{i}")))
                .absolute()
                .left(px(left_px))
                .top(px(8.0))
                .w(px(ITEM_W))
                .h(px(66.0))
                .rounded(px(7.0))
                .overflow_hidden()
                .bg(if is_active { p.surface_active } else { p.surface })
                .border_2()
                .border_color(if is_active { p.accent } else { rgba(0x00000000) })
                .cursor_pointer()
                .hover(move |s| s.border_color(p.accent))
                .on_click(cx.listener(move |t, _, w, cx| t.select_index(i, w, cx)))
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
                        .child(entry.ext.to_ascii_uppercase())
                        .into_any_element()
                }),
        );
    }

    div()
        .id("gallery-strip")
        .h(px(82.0))
        .w_full()
        .flex_none()
        .relative()
        .overflow_hidden()
        .bg(p.chrome_bg)
        .border_t_1()
        .border_color(p.border)
        .on_scroll(cx.listener(LumeView::handle_gallery_scroll))
        .children(items)
}

fn render_inspector(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let entry = this.current_entry();
    let meta = this.active_image.as_ref().map(|i| &i.meta);

    div()
        .id("inspector-drawer")
        .w(px(300.0))
        .h_full()
        .flex_none()
        .bg(p.panel_bg)
        .border_l_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
            div()
                .h(px(38.0))
                .px(px(14.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(p.border)
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child("图片信息与 EXIF"),
                )
                .child(
                    div()
                        .id("insp-close")
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .text_xs()
                        .text_color(p.text_muted)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                        .on_click(cx.listener(|t, _, _, cx| t.toggle_inspector(cx)))
                        .child("×"),
                ),
        )
        .child(
            div()
                .id("inspector-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .when_some(entry, |el, e| {
                    el.child(section_block(
                        "基础信息",
                        p,
                        vec![
                            ("文件名".into(), e.name.clone()),
                            ("大小".into(), format_file_size(e.size_bytes)),
                            (
                                "格式".into(),
                                meta.map(|m| m.format_name.clone())
                                    .unwrap_or_else(|| e.ext.to_ascii_uppercase()),
                            ),
                            (
                                "分辨率".into(),
                                meta.map(|m| {
                                    if m.downscaled_for_gpu {
                                        format!(
                                            "{} × {} ({:.1} MP, GPU限缩 {}×{})",
                                            m.orig_width,
                                            m.orig_height,
                                            m.megapixels(),
                                            m.display_width,
                                            m.display_height
                                        )
                                    } else {
                                        format!(
                                            "{} × {} ({:.2} MP)",
                                            m.orig_width,
                                            m.orig_height,
                                            m.megapixels()
                                        )
                                    }
                                })
                                .unwrap_or_else(|| "—".into()),
                            ),
                            (
                                "色彩/透明".into(),
                                meta.map(|m| {
                                    format!(
                                        "{} / {}",
                                        m.color_type,
                                        if m.has_alpha { "含透明通道" } else { "不透明" }
                                    )
                                })
                                .unwrap_or_else(|| "—".into()),
                            ),
                            (
                                "解码耗时".into(),
                                meta.map(|m| format!("{:.2} ms", m.decode_ms))
                                    .unwrap_or_else(|| "—".into()),
                            ),
                            (
                                "帧数".into(),
                                meta.map(|m| {
                                    if m.is_animated {
                                        format!("{} 帧（动图）", m.frame_count)
                                    } else {
                                        "1 帧".into()
                                    }
                                })
                                .unwrap_or_else(|| "—".into()),
                            ),
                            (
                                "修改时间".into(),
                                meta.map(|m| m.modified_text.clone())
                                    .unwrap_or_else(|| "—".into()),
                            ),
                            (
                                "LRU 缓存".into(),
                                format!(
                                    "{} 张 · {:.1} MB",
                                    this.cache.cached_count(),
                                    this.cache.cache_usage_mb()
                                ),
                            ),
                        ],
                    ))
                })
                .when_some(meta.filter(|m| !m.exif.is_empty()), |el, m| {
                    el.child(section_block("EXIF 拍摄参数", p, m.exif.clone()))
                })
                .when_some(meta.filter(|m| !m.ai_prompt.is_empty()), |el, m| {
                    el.child(section_block("PNG / AI 元数据", p, m.ai_prompt.clone()))
                }),
        )
}

fn section_block(title: &'static str, p: Palette, rows: Vec<(String, String)>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.accent)
                .child(title),
        )
        .child(
            div()
                .p(px(10.0))
                .rounded(px(8.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(rows.into_iter().map(|(k, v)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(div().text_xs().text_color(p.text_dim).child(k))
                        .child(div().text_xs().text_color(p.text).child(v))
                })),
        )
}

fn render_color_picker_hud(this: &LumeView, p: Palette) -> impl IntoElement {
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
                    .rounded(px(6.0))
                    .bg(rgba(
                        ((c.rgba[0] as u32) << 24)
                            | ((c.rgba[1] as u32) << 16)
                            | ((c.rgba[2] as u32) << 8)
                            | (c.rgba[3] as u32),
                    ))
                    .border_1()
                    .border_color(rgb(0xffffff)),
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
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_muted)
                            .child(format!(
                                "RGB({}, {}, {}, {}) · HSL({}°, {}%, {}%)",
                                c.rgba[0], c.rgba[1], c.rgba[2], c.rgba[3], c.hsl.0, c.hsl.1, c.hsl.2
                            )),
                    ),
            )
            .into_any_element()
    } else {
        div()
            .text_xs()
            .text_color(p.text_muted)
            .child("移动鼠标到图片像素上取色，左键复制 HEX，Esc 退出")
            .into_any_element()
    };

    div()
        .absolute()
        .top(px(14.0))
        .right(px(14.0))
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .bg(p.panel_bg)
        .border_1()
        .border_color(p.accent)
        .child(content)
}

fn render_toast(msg: String, p: Palette) -> impl IntoElement {
    div()
        .absolute()
        .bottom(px(16.0))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .px(px(14.0))
                .py(px(7.0))
                .rounded(px(999.0))
                .bg(p.panel_bg)
                .border_1()
                .border_color(p.border)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text)
                .child(msg),
        )
}

fn render_help_overlay(p: Palette, cx: &mut Context<LumeView>) -> impl IntoElement {
    let shortcuts: &[(&str, &str)] = &[
        ("← / → / A / D / Shift+滚轮", "上一张 / 下一张"),
        ("Home / End", "跳到首张 / 末张"),
        ("滚轮 / + / -", "以鼠标为中心缩放"),
        ("双击左键", "适应窗口 ↔ 1:1 切换"),
        ("0 / 1 / 9 / W", "自动适应 / 100% / 适应窗口 / 适宽"),
        ("Z", "锁定 / 解除跨图缩放比例"),
        ("R / L 或 Ctrl+→/←", "顺时针 / 逆时针旋转 90°"),
        ("Shift+H / Shift+V", "水平 / 垂直翻转"),
        ("Space / [ / ]", "动图播放暂停 / 上一帧下一帧"),
        ("S", "开始 / 停止幻灯片"),
        ("B / G / K", "切换透明棋盘格 / 灰度 / 取色器"),
        ("T / I / H / F11", "缩略图条 / 信息面板 / 纯净模式 / 全屏"),
        ("Ctrl+O / Ctrl+Shift+O / Ctrl+S", "打开图片 / 文件夹 / 另存为"),
        ("Ctrl+C / Ctrl+Shift+C / Ctrl+E", "复制图片 / 复制路径 / 资源管理器定位"),
        ("Delete / F5", "移至回收站 / 刷新目录"),
    ];

    div()
        .id("help-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000088))
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(|t, _, _, cx| {
            t.show_help = false;
            cx.notify();
        }))
        .child(
            div()
                .w(px(520.0))
                .p(px(20.0))
                .rounded(px(14.0))
                .bg(p.panel_bg)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(10.0))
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
                                .child("快捷键一览 (F1 / ? 关闭)"),
                        )
                        .child(div().text_xs().text_color(p.accent).child("Esc 关闭")),
                )
                .children(shortcuts.iter().map(|(k, v)| {
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .py(px(3.0))
                        .border_b_1()
                        .border_color(p.border)
                        .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.accent).child(*k))
                        .child(div().text_xs().text_color(p.text_muted).child(*v))
                })),
        )
}

fn render_status_bar(this: &LumeView, p: Palette, cx: &mut Context<LumeView>) -> impl IntoElement {
    let left = if let Some(entry) = this.current_entry() {
        let idx = this.current_index.unwrap_or(0) + 1;
        let total = this.entries.len();
        let zoom_pct = (this.last_rect.4 * 100.0).round() as u32;
        if let Some(img) = &this.active_image {
            let frame_part = if img.meta.is_animated {
                format!(" · 帧 {}/{}", this.current_frame + 1, img.meta.frame_count)
            } else {
                String::new()
            };
            format!(
                "{idx}/{total}  ·  {}×{}  ·  {}  ·  {}%{}  ·  {:.1} ms",
                img.meta.orig_width,
                img.meta.orig_height,
                format_file_size(entry.size_bytes),
                zoom_pct,
                frame_part,
                img.meta.decode_ms
            )
        } else {
            format!("{idx}/{total}  ·  {}", format_file_size(entry.size_bytes))
        }
    } else {
        "就绪 — 拖入图片或按 Ctrl+O 打开".to_string()
    };

    let sort_label = format!(
        "排序: {} {}",
        this.config.sort_by.label(),
        if this.config.sort_desc { "↓" } else { "↑" }
    );

    div()
        .h(px(26.0))
        .w_full()
        .flex_none()
        .px(px(12.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .bg(p.chrome_bg)
        .border_t_1()
        .border_color(p.border)
        .text_xs()
        .text_color(p.text_muted)
        .child(div().truncate().child(left))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .text_color(p.text_dim)
                        .child(format!(
                            "缓存 {} 张 ({:.0} MB)",
                            this.cache.cached_count(),
                            this.cache.cache_usage_mb()
                        )),
                )
                .child(
                    div()
                        .id("sb-sort")
                        .cursor_pointer()
                        .hover(move |s| s.text_color(p.text))
                        .on_click(cx.listener(|t, _, w, cx| t.cycle_sort(w, cx)))
                        .child(sort_label),
                )
                .child(
                    div()
                        .id("sb-order")
                        .cursor_pointer()
                        .hover(move |s| s.text_color(p.text))
                        .on_click(cx.listener(|t, _, w, cx| t.toggle_sort_order(w, cx)))
                        .child("⇅"),
                )
                .child(div().text_color(p.text_dim).child(this.viewport.mode.label())),
        )
}
