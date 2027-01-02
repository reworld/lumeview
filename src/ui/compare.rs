use crate::app::{LumeView, SettingsTab};
use crate::compare::{
    CompareItemSize, CompareLayoutMode, CompareSyncedTileRect, CompareViewMode,
    compute_compare_layout, compute_synced_image_rect, compute_synced_tile_rects,
    format_compare_time,
};
use crate::folder::is_supported_video;
use crate::i18n::{is_en, tr};
use crate::theme::{CheckerMode, Palette};
use crate::ui::{
    badge_fg, format_speed_label, glass_bar_surface, glass_highlight_strip, glass_panel_surface,
    glass_pill_btn, glass_pill_btn_accent, paint_checkerboard_gpu,
    render_component_inline_progress, render_scrubber_track, sep,
};
use crate::updater::ComponentKind;
use gpui::{
    BorderStyle, Bounds, Context, Corners, CursorStyle, Edges, FontWeight, MouseButton, Pixels,
    RenderImage, canvas, div, img, point, prelude::*, px, quad, rgba, size,
};
use std::path::PathBuf;
use std::sync::Arc;

const CELL_RADIUS: f32 = 6.0;
const CANVAS_PAD: f32 = 12.0;

struct ResolvedCompareItem {
    path: PathBuf,
    name: String,
    is_video: bool,
    is_animated: bool,
    tag: &'static str,
    width: u32,
    height: u32,
    has_alpha: bool,
    frame_idx: usize,
    image: Option<Arc<RenderImage>>,
    error: Option<String>,
}

struct RenderedCellMeta {
    index: usize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

pub fn render_compare_view(
    this: &mut LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let liquid_glass = false;
    let selected: Vec<PathBuf> = this.compare_selection.paths().to_vec();
    let count = selected.len();

    let mut items: Vec<ResolvedCompareItem> = Vec::with_capacity(count);
    for path in selected {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        if is_supported_video(&path) {
            let err = this.compare_video_errors.get(&path).cloned();
            let frame = this.compare_video_frames.get(&path).cloned();
            let meta_dims = this
                .compare_players
                .get(&path)
                .map(|pl| {
                    let m = pl.meta();
                    (m.display_width, m.display_height)
                })
                .filter(|&(w, h)| w > 0 && h > 0);
            let (width, height) = meta_dims
                .or_else(|| frame.as_ref().map(|(_, w, h)| (*w, *h)))
                .unwrap_or((16, 9));
            let image = frame.map(|(img, _, _)| img);
            items.push(ResolvedCompareItem {
                path,
                name,
                is_video: true,
                is_animated: false,
                tag: "VID",
                width,
                height,
                has_alpha: false,
                frame_idx: 0,
                image,
                error: err,
            });
        } else if let Some((render_img, width, height, is_anim, has_alpha)) =
            this.cache.peek_compare_meta(&path)
        {
            let is_gif = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("gif"));
            let tag = if is_gif {
                "GIF"
            } else if is_anim {
                "ANIM"
            } else {
                "IMG"
            };
            let frame_idx = this.compare_anim_frames.get(&path).copied().unwrap_or(0);
            items.push(ResolvedCompareItem {
                path,
                name,
                is_video: false,
                is_animated: is_anim,
                tag,
                width,
                height,
                has_alpha,
                frame_idx,
                image: Some(render_img),
                error: None,
            });
        } else {
            items.push(ResolvedCompareItem {
                path,
                name,
                is_video: false,
                is_animated: false,
                tag: "IMG",
                width: 16,
                height: 9,
                has_alpha: false,
                frame_idx: 0,
                image: None,
                error: None,
            });
        }
    }

    let (has_video, has_anim) = this.compare_has_media();
    let show_playback_bar = count > 0 && (has_video || has_anim);

    div()
        .id("compare-view-root")
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(render_compare_hud(this, count, p, liquid_glass, cx))
        .child(render_compare_canvas(this, items, p, liquid_glass, cx))
        .when(show_playback_bar, |el| {
            el.child(render_compare_playback_bar(
                this,
                has_video,
                p,
                liquid_glass,
                cx,
            ))
        })
}

fn render_compare_hud(
    this: &LumeView,
    count: usize,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let layout_mode = this.compare_layout_mode;
    let view_mode = this.compare_view_mode;
    let is_ab = view_mode.is_ab_mode();
    let wipe_pct = (this.compare_wipe_ratio * 100.0).round() as u32;
    let overlay_alpha = this.compare_overlay_alpha;
    let zoom_pct = match view_mode {
        CompareViewMode::Collage => (this.compare_viewport.zoom * 100.0).round() as u32,
        CompareViewMode::SyncedTile | CompareViewMode::SplitWipe | CompareViewMode::Overlay => {
            (this.compare_synced_zoom * 100.0).round() as u32
        }
    };

    let hud_pill = glass_bar_surface(div(), p, liquid_glass, 999.0, count > 0, true)
        .id("compare-hud")
        .relative()
        .max_w_full()
        .h(px(40.0))
        .px(px(10.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .overflow_x_scroll()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(glass_highlight_strip(p, liquid_glass))
        .child(
            div()
                .flex_none()
                .px(px(9.0))
                .h(px(24.0))
                .rounded(px(999.0))
                .bg(p.badge_compare)
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(badge_fg(p.badge_compare))
                .child(if is_en() {
                    format!("{count} selected")
                } else {
                    format!("已选 {count} 项")
                }),
        )
        .child(glass_pill_btn(
            "cmp-add-all",
            tr("加全部", "Add All"),
            false,
            !this.entries.is_empty(),
            p,
            liquid_glass,
            cx.listener(|t, _, w, cx| t.compare_add_all_entries(w, cx)),
        ))
        .child(glass_pill_btn(
            "cmp-open-multi",
            tr("打开多个", "Open Files"),
            false,
            true,
            p,
            liquid_glass,
            cx.listener(|t, _, w, cx| t.open_multiple_files_dialog(w, cx)),
        ))
        .child(glass_pill_btn(
            "cmp-clear",
            tr("清空", "Clear"),
            false,
            count > 0,
            p,
            liquid_glass,
            cx.listener(|t, _, w, cx| t.compare_clear_selection(w, cx)),
        ))
        .child(sep(p))
        .when(!is_ab, |el| {
            el.child(layout_btn(
                "cmp-lay-auto",
                CompareLayoutMode::Auto,
                layout_mode,
                p,
                liquid_glass,
                cx,
            ))
            .child(layout_btn(
                "cmp-lay-grid",
                CompareLayoutMode::Grid,
                layout_mode,
                p,
                liquid_glass,
                cx,
            ))
            .child(layout_btn(
                "cmp-lay-row",
                CompareLayoutMode::Row,
                layout_mode,
                p,
                liquid_glass,
                cx,
            ))
            .child(layout_btn(
                "cmp-lay-col",
                CompareLayoutMode::Column,
                layout_mode,
                p,
                liquid_glass,
                cx,
            ))
            .child(sep(p))
        })
        .child(view_mode_btn(
            "cmp-vm-collage",
            CompareViewMode::Collage,
            tr("整图拼接", "Collage"),
            view_mode,
            true,
            p,
            liquid_glass,
            cx,
        ))
        .child(view_mode_btn(
            "cmp-vm-synced",
            CompareViewMode::SyncedTile,
            tr("同步视角", "Synced"),
            view_mode,
            true,
            p,
            liquid_glass,
            cx,
        ))
        .child(view_mode_btn(
            "cmp-vm-wipe",
            CompareViewMode::SplitWipe,
            tr("卷帘", "Wipe"),
            view_mode,
            count >= 2,
            p,
            liquid_glass,
            cx,
        ))
        .child(view_mode_btn(
            "cmp-vm-overlay",
            CompareViewMode::Overlay,
            tr("叠图", "Overlay"),
            view_mode,
            count >= 2,
            p,
            liquid_glass,
            cx,
        ))
        .when(is_ab && count >= 2, |el| {
            el.child(sep(p))
                .child(glass_pill_btn(
                    "cmp-swap-ab",
                    "A↔B",
                    false,
                    true,
                    p,
                    liquid_glass,
                    cx.listener(|t, _, _, cx| t.compare_swap_ab(cx)),
                ))
                .when(view_mode == CompareViewMode::SplitWipe, |e| {
                    e.child(
                        div()
                            .flex_none()
                            .px(px(4.0))
                            .text_xs()
                            .text_color(p.text_muted)
                            .child(format!("A {wipe_pct}% | B")),
                    )
                })
                .when(view_mode == CompareViewMode::Overlay, |e| {
                    let overlay_presets: [(&str, &str, f32); 5] = [
                        ("cmp-ov-0", tr("仅A", "A"), 0.0),
                        ("cmp-ov-25", "25%", 0.25),
                        ("cmp-ov-50", "50%", 0.5),
                        ("cmp-ov-75", "75%", 0.75),
                        ("cmp-ov-100", tr("仅B", "B"), 1.0),
                    ];
                    e.children(overlay_presets.into_iter().map(|(id, label, a)| {
                        let active = (overlay_alpha - a).abs() < 0.05;
                        glass_pill_btn_accent(
                            id,
                            label,
                            active,
                            true,
                            p,
                            p.badge_compare,
                            liquid_glass,
                            cx.listener(move |t, _, _, cx| t.compare_set_overlay_alpha(a, cx)),
                        )
                    }))
                })
        })
        .child(sep(p))
        .child(glass_pill_btn(
            "cmp-zout",
            "−",
            false,
            count > 0,
            p,
            liquid_glass,
            cx.listener(|t, _, _, cx| t.compare_zoom_by(1.0 / 1.25, None, cx)),
        ))
        .child(
            div()
                .flex_none()
                .min_w(px(40.0))
                .text_center()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text_muted)
                .child(format!("{zoom_pct}%")),
        )
        .child(glass_pill_btn(
            "cmp-zin",
            "+",
            false,
            count > 0,
            p,
            liquid_glass,
            cx.listener(|t, _, _, cx| t.compare_zoom_by(1.25, None, cx)),
        ))
        .child(glass_pill_btn(
            "cmp-zreset",
            tr("重置(0)", "Reset(0)"),
            false,
            count > 0,
            p,
            liquid_glass,
            cx.listener(|t, _, _, cx| t.compare_reset_view(cx)),
        ))
        .child(sep(p))
        .child(glass_pill_btn_accent(
            "cmp-exit",
            tr("退出对比(C)", "Exit(C)"),
            false,
            true,
            p,
            p.accent,
            liquid_glass,
            cx.listener(|t, _, w, cx| t.exit_compare_mode(w, cx)),
        ));

    div()
        .w_full()
        .flex_none()
        .px(px(12.0))
        .pt(px(8.0))
        .pb(px(4.0))
        .flex()
        .justify_center()
        .child(hud_pill)
}

fn layout_btn(
    id: &'static str,
    mode: CompareLayoutMode,
    current: CompareLayoutMode,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    glass_pill_btn_accent(
        id,
        mode.label(),
        current == mode,
        true,
        p,
        p.badge_compare,
        liquid_glass,
        cx.listener(move |t, _, _, cx| t.compare_set_layout(mode, cx)),
    )
}

#[allow(clippy::too_many_arguments)]
fn view_mode_btn(
    id: &'static str,
    mode: CompareViewMode,
    label: &'static str,
    current: CompareViewMode,
    enabled: bool,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    glass_pill_btn_accent(
        id,
        label,
        current == mode,
        enabled,
        p,
        p.badge_compare,
        liquid_glass,
        cx.listener(move |t, _, _, cx| t.compare_set_view_mode(mode, cx)),
    )
}

fn render_compare_canvas(
    this: &mut LumeView,
    items: Vec<ResolvedCompareItem>,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let count = items.len();
    let has_current = this.current_entry().is_some();
    let has_entries = !this.entries.is_empty();

    if count == 0 {
        return div()
            .id("compare-empty-wrap")
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(20.0))
            .child(
                glass_panel_surface(div(), p, liquid_glass, 18.0, true, true)
                    .relative()
                    .max_w(px(460.0))
                    .w_full()
                    .p(px(30.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.0))
                    .child(glass_highlight_strip(p, liquid_glass))
                    .child(if let Some(icon) = this.app_icon.clone() {
                        img(icon)
                            .w(px(52.0))
                            .h(px(52.0))
                            .into_any_element()
                    } else {
                        div()
                            .w(px(48.0))
                            .h(px(48.0))
                            .rounded(px(14.0))
                            .bg(p.accent_bg)
                            .border_1()
                            .border_color(p.badge_compare)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.badge_compare)
                            .child("⊞")
                            .into_any_element()
                    })
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(tr("对比模式选区为空", "Compare Selection Is Empty")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_muted)
                            .text_center()
                            .child(tr(
                                "选择 2–16 个图片或视频即可自动智能拼接对比，支持同步视角、统一缩放与逐帧播控。",
                                "Select 2–16 images or videos for auto-layout comparison with synced zoom, split wipe & frame-step playback.",
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .justify_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("cmp-empty-open")
                                    .px(px(16.0))
                                    .py(px(8.0))
                                    .rounded(px(6.0))
                                    .bg(p.accent)
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|t, _, w, cx| t.open_multiple_files_dialog(w, cx)))
                                    .child(tr("打开多个文件", "Open Multiple Files")),
                            )
                            .when(has_entries, |el| {
                                el.child(
                                    glass_pill_btn_accent(
                                        "cmp-empty-all",
                                        tr("加入当前目录媒体", "Add Folder Media"),
                                        false,
                                        true,
                                        p,
                                        p.badge_compare,
                                        liquid_glass,
                                        cx.listener(|t, _, w, cx| t.compare_add_all_entries(w, cx)),
                                    )
                                    .h(px(32.0))
                                    .px(px(14.0)),
                                )
                            })
                            .when(has_current, |el| {
                                el.child(
                                    glass_pill_btn(
                                        "cmp-empty-cur",
                                        tr("添加当前项", "Add Current"),
                                        false,
                                        true,
                                        p,
                                        liquid_glass,
                                        cx.listener(|t, _, w, cx| t.compare_toggle_current(w, cx)),
                                    )
                                    .h(px(32.0))
                                    .px(px(14.0)),
                                )
                            }),
                    ),
            )
            .into_any_element();
    }

    let gap = this.config.compare_gap.clamp(0.0, 48.0);
    let layout_mode = this.compare_layout_mode;
    let view_mode = this.compare_view_mode;
    let wipe_ratio = this.compare_wipe_ratio.clamp(0.02, 0.98);
    let overlay_alpha = this.compare_overlay_alpha.clamp(0.0, 1.0);
    let viewport = this.compare_viewport;
    let synced_zoom = this.compare_synced_zoom;
    let synced_pan = this.compare_synced_pan;
    let grayscale = this.grayscale;
    let checker_mode = this.config.checker;
    let device_scale = this.device_scale;
    let cursor = if this.compare_wipe_dragging {
        CursorStyle::ResizeLeftRight
    } else if this.compare_dragging {
        CursorStyle::ClosedHand
    } else {
        CursorStyle::OpenHand
    };

    let item_sizes: Vec<CompareItemSize> = items
        .iter()
        .map(|it| CompareItemSize::new(it.width, it.height))
        .collect();
    let item_sizes_paint = item_sizes.clone();

    // Compute overlay rects against the last known viewport size so DOM labels track smoothly.
    let (ov_vw, ov_vh) = this.compare_viewport_size;
    let eff_vw = ov_vw.max(120.0);
    let eff_vh = ov_vh.max(120.0);
    let inner_vw = (eff_vw - CANVAS_PAD * 2.0).max(1.0);
    let inner_vh = (eff_vh - CANVAS_PAD * 2.0).max(1.0);

    let overlay_cells: Vec<RenderedCellMeta> = match view_mode {
        CompareViewMode::Collage => {
            let layout = compute_compare_layout(&item_sizes, inner_vw, inner_vh, gap, layout_mode);
            layout
                .cells
                .iter()
                .map(|c| {
                    let (rx, ry, rw, rh) = viewport.transform_rect(
                        c,
                        inner_vw,
                        inner_vh,
                        layout.canvas_w,
                        layout.canvas_h,
                    );
                    RenderedCellMeta {
                        index: c.index,
                        x: CANVAS_PAD + rx,
                        y: CANVAS_PAD + ry,
                        w: rw,
                        h: rh,
                    }
                })
                .collect()
        }
        CompareViewMode::SyncedTile => {
            let tiles =
                compute_synced_tile_rects(&item_sizes, inner_vw, inner_vh, gap, layout_mode);
            tiles
                .iter()
                .map(|t| RenderedCellMeta {
                    index: t.index,
                    x: CANVAS_PAD + t.slot_rect.0,
                    y: CANVAS_PAD + t.slot_rect.1,
                    w: t.slot_rect.2,
                    h: t.slot_rect.3,
                })
                .collect()
        }
        CompareViewMode::SplitWipe | CompareViewMode::Overlay => Vec::new(),
    };

    type PaintItem = (Option<Arc<RenderImage>>, u32, u32, bool, usize);
    let paint_items: Vec<PaintItem> = items
        .iter()
        .map(|it| {
            (
                it.image.clone(),
                it.width,
                it.height,
                it.has_alpha,
                it.frame_idx,
            )
        })
        .collect();

    let mut overlay_nodes = Vec::with_capacity(overlay_cells.len());
    for cell in overlay_cells {
        let Some(item) = items.get(cell.index) else {
            continue;
        };
        if cell.w < 24.0 || cell.h < 22.0 {
            continue;
        }
        // Skip completely off-screen cells during pan/zoom.
        if cell.x + cell.w < -4.0
            || cell.y + cell.h < -4.0
            || cell.x > eff_vw + 4.0
            || cell.y > eff_vh + 4.0
        {
            continue;
        }

        let compact = cell.w < 150.0;
        let label_text = if compact {
            format!("#{}", cell.index + 1)
        } else if cell.w < 260.0 {
            format!("#{} · {} · {}", cell.index + 1, item.name, item.tag)
        } else {
            format!(
                "#{} · {} · {} · {}×{}",
                cell.index + 1,
                item.name,
                item.tag,
                item.width,
                item.height
            )
        };
        let tag_color = if item.is_video {
            p.badge_video
        } else if item.is_animated {
            p.accent
        } else {
            p.text
        };
        let remove_path = item.path.clone();
        let fav_path = item.path.clone();
        let is_fav = this.is_favorite(&item.path);
        let tile_idx = cell.index;
        let can_move_left = count > 1 && tile_idx > 0 && cell.w >= 145.0;
        let can_move_right = count > 1 && tile_idx + 1 < count && cell.w >= 145.0;
        let show_loading = item.image.is_none() && item.error.is_none();
        let err_msg = item.error.clone();
        let loading_label = if item.is_video {
            tr("正在启动视频…", "Starting video…")
        } else {
            tr("正在解码…", "Decoding…")
        };
        let is_missing_ffmpeg = item.error.as_deref().is_some_and(|m| {
            let lower = m.to_ascii_lowercase();
            m.contains("未找到视频引擎")
                || m.contains("未找到 ffmpeg")
                || m.contains("缺少 ffmpeg")
                || m.contains("需要 ffmpeg")
                || lower.contains("no video engine found")
                || lower.contains("ffmpeg not found")
                || lower.contains("missing ffmpeg")
                || lower.contains("requires ffmpeg")
        });
        let err_title = if is_missing_ffmpeg {
            tr("缺少 FFmpeg", "FFmpeg Missing")
        } else if item.is_video {
            tr("视频加载失败", "Failed to Load Video")
        } else {
            tr("图片加载失败", "Failed to Load Image")
        };

        overlay_nodes.push(
            div()
                .absolute()
                .left(px(cell.x))
                .top(px(cell.y))
                .w(px(cell.w))
                .h(px(cell.h))
                .rounded(px(CELL_RADIUS))
                .overflow_hidden()
                // Center loading/error states cleanly inside the cell.
                .when(show_loading, |el| {
                    el.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .px(px(8.0))
                            .child(
                                div()
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(px(999.0))
                                    .bg(p.glass_bar)
                                    .border_1()
                                    .border_color(p.glass_border_outer)
                                    .text_xs()
                                    .text_color(p.text_muted)
                                    .truncate()
                                    .child(loading_label),
                            ),
                    )
                })
                .when_some(err_msg, |el, msg| {
                    let transfer_busy = this.active_transfer_label.is_some();
                    let ff_installing =
                        this.active_transfer_component == Some(ComponentKind::Ffmpeg);
                    el.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .p(px(10.0))
                            .child(
                                div()
                                    .max_w(px(340.0))
                                    .px(px(12.0))
                                    .py(px(9.0))
                                    .rounded(px(10.0))
                                    .bg(p.glass_panel)
                                    .border_1()
                                    .border_color(if is_missing_ffmpeg {
                                        p.warning
                                    } else {
                                        p.danger_hover
                                    })
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .occlude()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if is_missing_ffmpeg {
                                                p.warning
                                            } else {
                                                p.danger_hover
                                            })
                                            .child(err_title),
                                    )
                                    .when(!compact, |e| {
                                        e.child(div().text_xs().text_color(p.text_muted).child(msg))
                                    })
                                    .when_some(
                                        if is_missing_ffmpeg {
                                            render_component_inline_progress(
                                                this,
                                                ComponentKind::Ffmpeg,
                                                p,
                                            )
                                        } else {
                                            None
                                        },
                                        |e, bar| {
                                            e.child(
                                                div().rounded(px(6.0)).overflow_hidden().child(bar),
                                            )
                                        },
                                    )
                                    .when(is_missing_ffmpeg, |e| {
                                        e.child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .flex_wrap()
                                                .gap(px(6.0))
                                                .pt(px(2.0))
                                                .child(
                                                    div()
                                                        .id(gpui::ElementId::named_usize(
                                                            "cmp-err-install-ff",
                                                            tile_idx,
                                                        ))
                                                        .h(px(24.0))
                                                        .px(px(10.0))
                                                        .rounded(px(6.0))
                                                        .bg(if transfer_busy {
                                                            p.surface
                                                        } else {
                                                            p.accent
                                                        })
                                                        .text_color(if transfer_busy {
                                                            p.text_dim
                                                        } else {
                                                            p.accent_text
                                                        })
                                                        .text_xs()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .flex()
                                                        .items_center()
                                                        .when(!transfer_busy, |b| {
                                                            b.cursor_pointer().on_click(
                                                                cx.listener(move |t, _, w, cx| {
                                                                    cx.stop_propagation();
                                                                    t.start_component_install(
                                                                        ComponentKind::Ffmpeg,
                                                                        w,
                                                                        cx,
                                                                    );
                                                                }),
                                                            )
                                                        })
                                                        .child(if ff_installing {
                                                            tr("安装中…", "Installing…")
                                                        } else if compact {
                                                            tr("安装 FFmpeg", "Install FFmpeg")
                                                        } else {
                                                            tr(
                                                                "一键安装 FFmpeg",
                                                                "One-Click Install FFmpeg",
                                                            )
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .id(gpui::ElementId::named_usize(
                                                            "cmp-err-settings",
                                                            tile_idx,
                                                        ))
                                                        .h(px(24.0))
                                                        .px(px(10.0))
                                                        .rounded(px(6.0))
                                                        .bg(p.glass_bar)
                                                        .border_1()
                                                        .border_color(p.glass_border_outer)
                                                        .text_xs()
                                                        .text_color(p.text)
                                                        .flex()
                                                        .items_center()
                                                        .cursor_pointer()
                                                        .hover(move |s| s.bg(p.surface_hover))
                                                        .on_click(cx.listener(|t, _, _, cx| {
                                                            cx.stop_propagation();
                                                            t.open_settings_tab(
                                                                SettingsTab::VideoComponents,
                                                                cx,
                                                            );
                                                        }))
                                                        .child(tr("前往设置", "Open Settings")),
                                                ),
                                        )
                                    }),
                            ),
                    )
                })
                // Top bar: flex row guarantees the info pill truncates cleanly before the × button.
                .child(
                    div()
                        .absolute()
                        .top(px(6.0))
                        .left(px(6.0))
                        .right(px(6.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .min_w_0()
                                .h(px(22.0))
                                .px(px(8.0))
                                .rounded(px(999.0))
                                .bg(p.glass_bar)
                                .border_1()
                                .border_color(if item.is_video {
                                    p.badge_video
                                } else {
                                    p.glass_border_outer
                                })
                                .flex()
                                .items_center()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(tag_color)
                                .overflow_hidden()
                                .child(div().min_w_0().truncate().child(label_text)),
                        )
                        .when(cell.w >= 54.0, |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .when(can_move_left, |e| {
                                        e.child(
                                            div()
                                                .id(gpui::ElementId::named_usize(
                                                    "cmp-mv-l", tile_idx,
                                                ))
                                                .flex_none()
                                                .w(px(22.0))
                                                .h(px(22.0))
                                                .rounded(px(999.0))
                                                .bg(p.glass_bar)
                                                .border_1()
                                                .border_color(p.glass_border_outer)
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .text_color(p.text_muted)
                                                .cursor_pointer()
                                                .occlude()
                                                .hover(move |s| {
                                                    s.bg(p.surface_hover).text_color(p.text)
                                                })
                                                .on_click(cx.listener(move |t, _, _, cx| {
                                                    cx.stop_propagation();
                                                    t.compare_move_item(tile_idx, tile_idx - 1, cx);
                                                }))
                                                .child("←"),
                                        )
                                    })
                                    .when(can_move_right, |e| {
                                        e.child(
                                            div()
                                                .id(gpui::ElementId::named_usize(
                                                    "cmp-mv-r", tile_idx,
                                                ))
                                                .flex_none()
                                                .w(px(22.0))
                                                .h(px(22.0))
                                                .rounded(px(999.0))
                                                .bg(p.glass_bar)
                                                .border_1()
                                                .border_color(p.glass_border_outer)
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .text_color(p.text_muted)
                                                .cursor_pointer()
                                                .occlude()
                                                .hover(move |s| {
                                                    s.bg(p.surface_hover).text_color(p.text)
                                                })
                                                .on_click(cx.listener(move |t, _, _, cx| {
                                                    cx.stop_propagation();
                                                    t.compare_move_item(tile_idx, tile_idx + 1, cx);
                                                }))
                                                .child("→"),
                                        )
                                    })
                                    .when(cell.w >= 82.0, |e| {
                                        e.child(
                                            div()
                                                .id(gpui::ElementId::named_usize(
                                                    "cmp-fav", tile_idx,
                                                ))
                                                .flex_none()
                                                .w(px(22.0))
                                                .h(px(22.0))
                                                .rounded(px(999.0))
                                                .bg(if is_fav {
                                                    gpui::rgb(0xf59e0b)
                                                } else {
                                                    p.glass_bar
                                                })
                                                .border_1()
                                                .border_color(if is_fav {
                                                    gpui::rgb(0xf59e0b)
                                                } else {
                                                    p.glass_border_outer
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(if is_fav {
                                                    gpui::rgb(0x111827)
                                                } else {
                                                    p.text_muted
                                                })
                                                .cursor_pointer()
                                                .occlude()
                                                .hover(move |s| {
                                                    s.bg(gpui::rgb(0xf59e0b))
                                                        .border_color(gpui::rgb(0xf59e0b))
                                                        .text_color(gpui::rgb(0x111827))
                                                })
                                                .on_click(cx.listener(move |t, _, w, cx| {
                                                    cx.stop_propagation();
                                                    t.toggle_favorite_path(&fav_path, w, cx);
                                                }))
                                                .child(if is_fav { "★" } else { "☆" }),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(gpui::ElementId::named_usize("cmp-rm", cell.index))
                                            .flex_none()
                                            .w(px(22.0))
                                            .h(px(22.0))
                                            .rounded(px(999.0))
                                            .bg(p.glass_bar)
                                            .border_1()
                                            .border_color(p.glass_border_outer)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(p.text)
                                            .cursor_pointer()
                                            .occlude()
                                            .hover(move |s| {
                                                s.bg(p.danger_hover)
                                                    .border_color(p.danger_hover)
                                                    .text_color(gpui::rgb(0xffffff))
                                            })
                                            .on_click(cx.listener(move |t, _, w, cx| {
                                                cx.stop_propagation();
                                                t.compare_remove_path(&remove_path, w, cx);
                                            }))
                                            .child("×"),
                                    ),
                            )
                        }),
                ),
        );
    }

    let entity = cx.entity().clone();
    let corner_radii = Corners::all(px(CELL_RADIUS));
    let border_widths = Edges::all(px(1.0));
    let tile_bg = p.surface;
    let tile_border = p.glass_border_outer;

    div()
        .id("compare-canvas-wrap")
        .flex_1()
        .min_h_0()
        .w_full()
        .relative()
        .overflow_hidden()
        .cursor(cursor)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(LumeView::handle_compare_mouse_down),
        )
        .on_mouse_move(cx.listener(LumeView::handle_compare_mouse_move))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(LumeView::handle_compare_mouse_up),
        )
        .on_scroll(cx.listener(LumeView::handle_compare_scroll))
        .child(
            canvas(
                move |bounds, _window, cx| {
                    let vw = f32::from(bounds.size.width).max(1.0);
                    let vh = f32::from(bounds.size.height).max(1.0);
                    let iw = (vw - CANVAS_PAD * 2.0).max(1.0);
                    let ih = (vh - CANVAS_PAD * 2.0).max(1.0);
                    entity.update(cx, |this, _| {
                        this.compare_viewport_origin = bounds.origin;
                        this.compare_viewport_size = (vw, vh);
                        match view_mode {
                            CompareViewMode::Collage => {
                                this.compare_last_layout =
                                    compute_compare_layout(&item_sizes, iw, ih, gap, layout_mode);
                                this.compare_last_synced_tiles.clear();
                            }
                            CompareViewMode::SyncedTile => {
                                this.compare_last_synced_tiles = compute_synced_tile_rects(
                                    &item_sizes,
                                    iw,
                                    ih,
                                    gap,
                                    layout_mode,
                                );
                            }
                            CompareViewMode::SplitWipe | CompareViewMode::Overlay => {
                                let (bw, bh) = item_sizes
                                    .first()
                                    .map(|s| (s.width.max(1), s.height.max(1)))
                                    .unwrap_or((16, 9));
                                let base_rect = compute_synced_image_rect(
                                    (0.0, 0.0, iw, ih),
                                    bw,
                                    bh,
                                    1.0,
                                    0.0,
                                    0.0,
                                );
                                this.compare_last_synced_tiles = vec![CompareSyncedTileRect {
                                    index: 0,
                                    slot_rect: (0.0, 0.0, iw, ih),
                                    media_rect: base_rect,
                                }];
                            }
                        }
                    });
                    bounds
                },
                move |bounds, _state, window, _cx| {
                    let vw = f32::from(bounds.size.width).max(1.0);
                    let vh = f32::from(bounds.size.height).max(1.0);
                    let iw = (vw - CANVAS_PAD * 2.0).max(1.0);
                    let ih = (vh - CANVAS_PAD * 2.0).max(1.0);
                    let pad_origin = point(
                        bounds.origin.x + px(CANVAS_PAD),
                        bounds.origin.y + px(CANVAS_PAD),
                    );

                    match view_mode {
                        CompareViewMode::Collage => {
                            let layout =
                                compute_compare_layout(&item_sizes_paint, iw, ih, gap, layout_mode);
                            for cell in &layout.cells {
                                let Some((img_opt, _w, _h, has_alpha, frame_idx)) =
                                    paint_items.get(cell.index)
                                else {
                                    continue;
                                };
                                let (rx, ry, rw, rh) = viewport.transform_rect(
                                    cell,
                                    iw,
                                    ih,
                                    layout.canvas_w,
                                    layout.canvas_h,
                                );
                                if rw <= 0.5 || rh <= 0.5 {
                                    continue;
                                }
                                let cell_bounds = Bounds {
                                    origin: point(pad_origin.x + px(rx), pad_origin.y + px(ry)),
                                    size: size(px(rw), px(rh)),
                                };
                                let vis = bounds.intersect(&cell_bounds);
                                if vis.size.width <= Pixels::ZERO || vis.size.height <= Pixels::ZERO
                                {
                                    continue;
                                }

                                // Tile backdrop.
                                window.paint_quad(quad(
                                    vis,
                                    corner_radii,
                                    tile_bg,
                                    Edges::default(),
                                    rgba(0x00000000),
                                    BorderStyle::Solid,
                                ));

                                if let Some(render_img) = img_opt {
                                    if *has_alpha && checker_mode != CheckerMode::None {
                                        paint_checkerboard_gpu(
                                            vis,
                                            p.checker_a,
                                            p.checker_b,
                                            corner_radii,
                                            device_scale,
                                            window,
                                        );
                                    }
                                    let safe_frame = (*frame_idx)
                                        .min(render_img.frame_count().saturating_sub(1));
                                    let _ = window.paint_image(
                                        bounds,
                                        cell_bounds,
                                        corner_radii,
                                        Arc::clone(render_img),
                                        safe_frame,
                                        grayscale,
                                    );
                                }

                                window.paint_quad(quad(
                                    cell_bounds,
                                    corner_radii,
                                    rgba(0x00000000),
                                    border_widths,
                                    tile_border,
                                    BorderStyle::Solid,
                                ));
                            }
                        }
                        CompareViewMode::SyncedTile => {
                            let tiles = compute_synced_tile_rects(
                                &item_sizes_paint,
                                iw,
                                ih,
                                gap,
                                layout_mode,
                            );
                            for tile in &tiles {
                                let Some((img_opt, img_w, img_h, has_alpha, frame_idx)) =
                                    paint_items.get(tile.index)
                                else {
                                    continue;
                                };
                                let (sx, sy, sw, sh) = tile.slot_rect;
                                if sw <= 0.5 || sh <= 0.5 {
                                    continue;
                                }
                                let slot_bounds = Bounds {
                                    origin: point(pad_origin.x + px(sx), pad_origin.y + px(sy)),
                                    size: size(px(sw), px(sh)),
                                };
                                let clip_bounds = bounds.intersect(&slot_bounds);
                                if clip_bounds.size.width <= Pixels::ZERO
                                    || clip_bounds.size.height <= Pixels::ZERO
                                {
                                    continue;
                                }

                                // Slot backdrop.
                                window.paint_quad(quad(
                                    clip_bounds,
                                    corner_radii,
                                    tile_bg,
                                    Edges::default(),
                                    rgba(0x00000000),
                                    BorderStyle::Solid,
                                ));

                                if let Some(render_img) = img_opt {
                                    let (ix, iy, irw, irh) = compute_synced_image_rect(
                                        tile.slot_rect,
                                        *img_w,
                                        *img_h,
                                        synced_zoom,
                                        synced_pan.0,
                                        synced_pan.1,
                                    );
                                    let img_bounds = Bounds {
                                        origin: point(pad_origin.x + px(ix), pad_origin.y + px(iy)),
                                        size: size(px(irw), px(irh)),
                                    };
                                    let img_vis = clip_bounds.intersect(&img_bounds);
                                    if img_vis.size.width > Pixels::ZERO
                                        && img_vis.size.height > Pixels::ZERO
                                    {
                                        if *has_alpha && checker_mode != CheckerMode::None {
                                            paint_checkerboard_gpu(
                                                img_vis,
                                                p.checker_a,
                                                p.checker_b,
                                                Corners::default(),
                                                device_scale,
                                                window,
                                            );
                                        }
                                        let safe_frame = (*frame_idx)
                                            .min(render_img.frame_count().saturating_sub(1));
                                        // Hard-clip zoomed media strictly to the tile's slot bounds.
                                        let _ = window.paint_image(
                                            clip_bounds,
                                            img_bounds,
                                            Corners::default(),
                                            Arc::clone(render_img),
                                            safe_frame,
                                            grayscale,
                                        );
                                    }
                                }

                                window.paint_quad(quad(
                                    slot_bounds,
                                    corner_radii,
                                    rgba(0x00000000),
                                    border_widths,
                                    tile_border,
                                    BorderStyle::Solid,
                                ));
                            }
                        }
                        CompareViewMode::SplitWipe => {
                            let slot_rect = (0.0, 0.0, iw, ih);
                            let slot_bounds = Bounds {
                                origin: pad_origin,
                                size: size(px(iw), px(ih)),
                            };
                            let clip_all = bounds.intersect(&slot_bounds);
                            if clip_all.size.width > Pixels::ZERO
                                && clip_all.size.height > Pixels::ZERO
                            {
                                window.paint_quad(quad(
                                    clip_all,
                                    corner_radii,
                                    tile_bg,
                                    Edges::default(),
                                    rgba(0x00000000),
                                    BorderStyle::Solid,
                                ));

                                let split_w = (iw * wipe_ratio).clamp(0.0, iw);
                                let left_clip = Bounds {
                                    origin: pad_origin,
                                    size: size(px(split_w), px(ih)),
                                }
                                .intersect(&clip_all);
                                let right_clip = Bounds {
                                    origin: point(pad_origin.x + px(split_w), pad_origin.y),
                                    size: size(px((iw - split_w).max(0.0)), px(ih)),
                                }
                                .intersect(&clip_all);

                                for (item_idx, side_clip) in
                                    [(0usize, left_clip), (1usize, right_clip)]
                                {
                                    if side_clip.size.width <= Pixels::ZERO
                                        || side_clip.size.height <= Pixels::ZERO
                                    {
                                        continue;
                                    }
                                    if let Some((
                                        Some(render_img),
                                        img_w,
                                        img_h,
                                        has_alpha,
                                        frame_idx,
                                    )) = paint_items.get(item_idx)
                                    {
                                        let (ix, iy, irw, irh) = compute_synced_image_rect(
                                            slot_rect,
                                            *img_w,
                                            *img_h,
                                            synced_zoom,
                                            synced_pan.0,
                                            synced_pan.1,
                                        );
                                        let img_bounds = Bounds {
                                            origin: point(
                                                pad_origin.x + px(ix),
                                                pad_origin.y + px(iy),
                                            ),
                                            size: size(px(irw), px(irh)),
                                        };
                                        let vis = side_clip.intersect(&img_bounds);
                                        if vis.size.width > Pixels::ZERO
                                            && vis.size.height > Pixels::ZERO
                                        {
                                            if *has_alpha && checker_mode != CheckerMode::None {
                                                paint_checkerboard_gpu(
                                                    vis,
                                                    p.checker_a,
                                                    p.checker_b,
                                                    Corners::default(),
                                                    device_scale,
                                                    window,
                                                );
                                            }
                                            let safe_frame = (*frame_idx)
                                                .min(render_img.frame_count().saturating_sub(1));
                                            let _ = window.paint_image(
                                                side_clip,
                                                img_bounds,
                                                Corners::default(),
                                                Arc::clone(render_img),
                                                safe_frame,
                                                grayscale,
                                            );
                                        }
                                    }
                                }

                                // Crisp vertical wipe divider line.
                                let line_bounds = Bounds {
                                    origin: point(pad_origin.x + px(split_w - 1.0), pad_origin.y),
                                    size: size(px(2.0), px(ih)),
                                };
                                window.paint_quad(quad(
                                    line_bounds,
                                    Corners::default(),
                                    p.accent,
                                    Edges::default(),
                                    rgba(0x00000000),
                                    BorderStyle::Solid,
                                ));
                                window.paint_quad(quad(
                                    slot_bounds,
                                    corner_radii,
                                    rgba(0x00000000),
                                    border_widths,
                                    tile_border,
                                    BorderStyle::Solid,
                                ));
                            }
                        }
                        CompareViewMode::Overlay => {
                            let slot_rect = (0.0, 0.0, iw, ih);
                            let slot_bounds = Bounds {
                                origin: pad_origin,
                                size: size(px(iw), px(ih)),
                            };
                            let clip_all = bounds.intersect(&slot_bounds);
                            if clip_all.size.width > Pixels::ZERO
                                && clip_all.size.height > Pixels::ZERO
                            {
                                window.paint_quad(quad(
                                    clip_all,
                                    corner_radii,
                                    tile_bg,
                                    Edges::default(),
                                    rgba(0x00000000),
                                    BorderStyle::Solid,
                                ));
                                if let Some((
                                    Some(render_img),
                                    img_w,
                                    img_h,
                                    has_alpha,
                                    frame_idx,
                                )) = paint_items.first()
                                {
                                    let (ix, iy, irw, irh) = compute_synced_image_rect(
                                        slot_rect,
                                        *img_w,
                                        *img_h,
                                        synced_zoom,
                                        synced_pan.0,
                                        synced_pan.1,
                                    );
                                    let img_bounds = Bounds {
                                        origin: point(pad_origin.x + px(ix), pad_origin.y + px(iy)),
                                        size: size(px(irw), px(irh)),
                                    };
                                    let vis = clip_all.intersect(&img_bounds);
                                    if vis.size.width > Pixels::ZERO
                                        && vis.size.height > Pixels::ZERO
                                    {
                                        if *has_alpha && checker_mode != CheckerMode::None {
                                            paint_checkerboard_gpu(
                                                vis,
                                                p.checker_a,
                                                p.checker_b,
                                                Corners::default(),
                                                device_scale,
                                                window,
                                            );
                                        }
                                        let safe_frame = (*frame_idx)
                                            .min(render_img.frame_count().saturating_sub(1));
                                        let _ = window.paint_image(
                                            clip_all,
                                            img_bounds,
                                            Corners::default(),
                                            Arc::clone(render_img),
                                            safe_frame,
                                            grayscale,
                                        );
                                    }
                                }
                                window.paint_quad(quad(
                                    slot_bounds,
                                    corner_radii,
                                    rgba(0x00000000),
                                    border_widths,
                                    tile_border,
                                    BorderStyle::Solid,
                                ));
                            }
                        }
                    }
                },
            )
            .size_full(),
        )
        .when(
            view_mode == CompareViewMode::Overlay && items.len() >= 2,
            |el| {
                let b = &items[1];
                if let Some(b_img) = b.image.clone() {
                    let bw = b.width;
                    let bh = b.height;
                    let b_frame = b.frame_idx;
                    let b_corner_radii = Corners::all(px(CELL_RADIUS));
                    el.child(
                        div().absolute().inset_0().opacity(overlay_alpha).child(
                            canvas(
                                move |bounds, _, _| bounds,
                                move |bounds, _, window, _| {
                                    let vw_b = f32::from(bounds.size.width).max(1.0);
                                    let vh_b = f32::from(bounds.size.height).max(1.0);
                                    let iw_b = (vw_b - CANVAS_PAD * 2.0).max(1.0);
                                    let ih_b = (vh_b - CANVAS_PAD * 2.0).max(1.0);
                                    let pad_origin_b = point(
                                        bounds.origin.x + px(CANVAS_PAD),
                                        bounds.origin.y + px(CANVAS_PAD),
                                    );
                                    let slot_bounds_b = Bounds {
                                        origin: pad_origin_b,
                                        size: size(px(iw_b), px(ih_b)),
                                    };
                                    let clip_all_b = bounds.intersect(&slot_bounds_b);
                                    if clip_all_b.size.width <= Pixels::ZERO
                                        || clip_all_b.size.height <= Pixels::ZERO
                                    {
                                        return;
                                    }
                                    let (ix, iy, irw, irh) = compute_synced_image_rect(
                                        (0.0, 0.0, iw_b, ih_b),
                                        bw,
                                        bh,
                                        synced_zoom,
                                        synced_pan.0,
                                        synced_pan.1,
                                    );
                                    let img_bounds = Bounds {
                                        origin: point(
                                            pad_origin_b.x + px(ix),
                                            pad_origin_b.y + px(iy),
                                        ),
                                        size: size(px(irw), px(irh)),
                                    };
                                    let safe_frame =
                                        b_frame.min(b_img.frame_count().saturating_sub(1));
                                    let _ = window.paint_image(
                                        clip_all_b,
                                        img_bounds,
                                        b_corner_radii,
                                        Arc::clone(&b_img),
                                        safe_frame,
                                        grayscale,
                                    );
                                },
                            )
                            .size_full(),
                        ),
                    )
                } else {
                    el
                }
            },
        )
        .when(
            view_mode == CompareViewMode::SplitWipe && items.len() >= 2,
            |el| {
                let handle_x = CANVAS_PAD + inner_vw * wipe_ratio;
                let handle_y = CANVAS_PAD + inner_vh * 0.5;
                el.child(
                    div()
                        .absolute()
                        .left(px(handle_x - 18.0))
                        .top(px(handle_y - 18.0))
                        .w(px(36.0))
                        .h(px(36.0))
                        .rounded(px(999.0))
                        .bg(p.accent)
                        .border_2()
                        .border_color(gpui::rgb(0xffffff))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent_text)
                        .cursor(CursorStyle::ResizeLeftRight)
                        .child("⇄"),
                )
            },
        )
        .when(view_mode.is_ab_mode() && items.len() >= 2, |el| {
            let a = &items[0];
            let b = &items[1];
            let a_fav = this.is_favorite(&a.path);
            let b_fav = this.is_favorite(&b.path);
            let a_path = a.path.clone();
            let b_path = b.path.clone();
            let a_label = format!("A · {} ({}×{})", a.name, a.width, a.height);
            let b_label = if view_mode == CompareViewMode::Overlay {
                format!(
                    "B ({}%) · {} ({}×{})",
                    (overlay_alpha * 100.0).round() as u32,
                    b.name,
                    b.width,
                    b.height
                )
            } else {
                format!("B · {} ({}×{})", b.name, b.width, b.height)
            };
            el.child(
                div()
                    .absolute()
                    .top(px(CANVAS_PAD + 8.0))
                    .left(px(CANVAS_PAD + 8.0))
                    .right(px(CANVAS_PAD + 8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .max_w(px(340.0))
                            .h(px(24.0))
                            .px(px(8.0))
                            .rounded(px(999.0))
                            .bg(p.glass_bar)
                            .border_1()
                            .border_color(p.accent)
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.text)
                                    .child(a_label),
                            )
                            .child(
                                div()
                                    .id("cmp-ab-fav-a")
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if a_fav {
                                        gpui::rgb(0xf59e0b)
                                    } else {
                                        p.text_dim
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |t, _, w, cx| {
                                        cx.stop_propagation();
                                        t.toggle_favorite_path(&a_path, w, cx);
                                    }))
                                    .child(if a_fav { "★" } else { "☆" }),
                            ),
                    )
                    .child(
                        div()
                            .max_w(px(340.0))
                            .h(px(24.0))
                            .px(px(8.0))
                            .rounded(px(999.0))
                            .bg(p.glass_bar)
                            .border_1()
                            .border_color(p.badge_compare)
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.text)
                                    .child(b_label),
                            )
                            .child(
                                div()
                                    .id("cmp-ab-fav-b")
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if b_fav {
                                        gpui::rgb(0xf59e0b)
                                    } else {
                                        p.text_dim
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |t, _, w, cx| {
                                        cx.stop_propagation();
                                        t.toggle_favorite_path(&b_path, w, cx);
                                    }))
                                    .child(if b_fav { "★" } else { "☆" }),
                            ),
                    ),
            )
        })
        .children(overlay_nodes)
        .when(count == 1, |el| {
            el.child(
                div().absolute().bottom(px(12.0)).right(px(14.0)).child(
                    glass_panel_surface(div(), p, liquid_glass, 999.0, true, true)
                        .relative()
                        .px(px(12.0))
                        .py(px(6.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(glass_highlight_strip(p, liquid_glass))
                        .child(div().text_xs().text_color(p.text_muted).child(tr(
                            "再添加 1 项开始并排对比",
                            "Add 1 more item to start side-by-side comparison",
                        )))
                        .child(glass_pill_btn(
                            "cmp-one-open",
                            tr("打开多个", "Open Files"),
                            false,
                            true,
                            p,
                            liquid_glass,
                            cx.listener(|t, _, w, cx| t.open_multiple_files_dialog(w, cx)),
                        ))
                        .when(has_entries, |e| {
                            e.child(glass_pill_btn_accent(
                                "cmp-one-all",
                                tr("加全部", "Add All"),
                                false,
                                true,
                                p,
                                p.badge_compare,
                                liquid_glass,
                                cx.listener(|t, _, w, cx| t.compare_add_all_entries(w, cx)),
                            ))
                        }),
                ),
            )
        })
        .into_any_element()
}

fn render_compare_playback_bar(
    this: &LumeView,
    has_video: bool,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let (pos_secs, dur_secs, is_playing) = this.compare_timeline_info();
    let ratio = if dur_secs > 0.0 {
        (pos_secs / dur_secs).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let time_label = format_compare_time(pos_secs, dur_secs);
    let speed_label = format_speed_label(this.compare_speed);
    let looping = this.compare_looping;

    let pill = glass_bar_surface(div(), p, liquid_glass, 999.0, false, true)
        .id("compare-playback-bar")
        .relative()
        .max_w(px(760.0))
        .w_full()
        .h(px(44.0))
        .px(px(12.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(glass_highlight_strip(p, liquid_glass))
        .child(glass_pill_btn(
            "cmp-pb-prev",
            "|‹",
            false,
            true,
            p,
            liquid_glass,
            cx.listener(|t, _, w, cx| t.compare_step_frame(-1, w, cx)),
        ))
        .child(glass_pill_btn_accent(
            "cmp-pb-play",
            if is_playing {
                tr("暂停", "Pause")
            } else {
                tr("播放", "Play")
            },
            is_playing,
            true,
            p,
            if has_video { p.badge_video } else { p.accent },
            liquid_glass,
            cx.listener(|t, _, w, cx| t.compare_toggle_play(w, cx)),
        ))
        .child(glass_pill_btn(
            "cmp-pb-next",
            "›|",
            false,
            true,
            p,
            liquid_glass,
            cx.listener(|t, _, w, cx| t.compare_step_frame(1, w, cx)),
        ))
        .when(has_video, |el| {
            el.child(render_scrubber_track(
                "cmp-pb-track",
                ratio,
                p,
                p.badge_video,
                cx.listener(|t, r: &f32, w, cx| t.compare_seek_ratio(*r, w, cx)),
            ))
            .child(
                div()
                    .flex_none()
                    .min_w(px(76.0))
                    .text_center()
                    .text_xs()
                    .text_color(p.text_muted)
                    .child(time_label),
            )
            .child(
                div()
                    .id("cmp-pb-speed")
                    .flex_none()
                    .h(px(26.0))
                    .px(px(8.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.text)
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.surface_hover))
                    .on_click(cx.listener(|t, _, _, cx| t.compare_cycle_speed(cx)))
                    .child(speed_label),
            )
            .child(glass_pill_btn_accent(
                "cmp-pb-loop",
                tr("循环", "Loop"),
                looping,
                true,
                p,
                p.badge_video,
                liquid_glass,
                cx.listener(|t, _, _, cx| t.compare_toggle_loop(cx)),
            ))
        })
        .when(!has_video, |el| {
            el.child(div().flex_1().text_xs().text_color(p.text_muted).child(tr(
                "动图同步播控 · Space 播放/暂停 · [ / ] 逐帧",
                "Synced Animation · Space Play/Pause · [ / ] Step Frame",
            )))
        });

    div()
        .w_full()
        .flex_none()
        .px(px(12.0))
        .pt(px(4.0))
        .pb(px(10.0))
        .flex()
        .justify_center()
        .child(pill)
}
