use crate::app::{LumeView, SettingsTab};
use crate::compare::format_compare_time;
use crate::config::{VideoEnginePreference, VideoHdrHintMode, VideoInterpMode, VideoSuperResMode};
use crate::folder::{MediaFilter, SortBy, format_file_size};
use crate::folder_tree::FolderSortBy;
use crate::i18n::{is_en, tr};
use crate::icons;
use crate::mpv::format_enhance_badge;
use crate::theme::{CheckerMode, Palette, ThemeMode};
use crate::updater::{
    APP_RELEASES_URL, APP_REPO_URL, APP_VERSION, ComponentKind, FFMPEG_RELEASES_URL,
    MPV_RELEASES_URL, ReleaseNoteBlock, StagedAppUpdate, TransferPhase, YTDLP_RELEASES_URL,
};
use crate::viewport::ZoomMode;
use gpui::{
    BorderStyle, Bounds, Context, Corners, CursorStyle, Div, Edges, ElementId, ExternalPaths,
    FontWeight, MouseButton, ObjectFit, Pixels, RenderImage, Rgba, Window, WindowControlArea,
    canvas, checkerboard, div, img, outline, point, prelude::*, px, quad, rgb, rgba, size,
    uniform_list,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

mod canvas;
mod compare;
mod filter_bar;
mod folder_tree;
mod gallery;
mod inspector;
mod overlays;
mod reader_view;
mod settings;
mod smart_cull_modal;
mod titlebar;
mod toolbar;
mod video_controls;
mod widgets;

use canvas::*;
use filter_bar::*;
use folder_tree::*;
use gallery::*;
use inspector::*;
use overlays::*;
pub(crate) use settings::render_component_inline_progress;
use settings::*;
use titlebar::*;
use toolbar::*;
use video_controls::*;
pub(crate) use widgets::*;

pub(crate) const GALLERY_ITEM_W: f32 = 76.0;
pub(crate) const GALLERY_ITEM_GAP: f32 = 8.0;
pub(crate) const GALLERY_ITEM_PITCH: f32 = GALLERY_ITEM_W + GALLERY_ITEM_GAP;

pub fn render_root(
    this: &mut LumeView,
    window: &mut Window,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let p = this.palette();
    let liquid_glass = false;
    let has_media = this.current_entry().is_some();
    let is_video = this.is_active_video();
    let is_anim_img = !is_video
        && this
            .active_image
            .as_ref()
            .is_some_and(|i| i.meta.is_animated);
    let show_chrome = !this.show_clean_mode;
    let enhanced = show_chrome && !this.minimal_mode;
    let win_w = f32::from(window.bounds().size.width).max(320.0);
    let win_h = f32::from(window.bounds().size.height).max(240.0);
    let compact_mode = win_w < 780.0;
    this.record_window_bounds(
        win_w,
        win_h,
        window.is_maximized(),
        window.is_fullscreen(),
        cx,
    );
    let (tb_inline, tb_overflow, tb_left_offset) = if enhanced && this.config.show_toolbar {
        compute_toolbar_overflow(this, win_w)
    } else {
        (Vec::new(), Vec::new(), 12.0)
    };
    let show_overflow_menu = enhanced
        && this.config.show_toolbar
        && this.show_toolbar_overflow
        && !tb_overflow.is_empty();
    let show_filter_bar = enhanced && !this.all_entries.is_empty();
    let filter_layout = if show_filter_bar {
        compute_filter_bar_overflow(this, win_w)
    } else {
        FilterBarLayout::default()
    };
    let show_filter_menu =
        show_filter_bar && this.show_filter_overflow && filter_layout.has_overflow();
    let show_sort_popover = show_filter_bar
        && !this.show_clean_mode
        && this.show_sort_menu
        && filter_layout.compact_sort;
    if this.show_sort_menu && !show_sort_popover {
        this.show_sort_menu = false;
    }
    let gallery_visible = enhanced
        && this.config.show_gallery
        && !this.entries.is_empty()
        && this.config.reading_mode != crate::reader_mode::ReadingMode::GridOverview;
    let filter_popup_bottom = 24.0 + if gallery_visible { 82.0 } else { 0.0 } + 30.0 + 4.0;
    let show_single_video_bar = !this.compare_active && is_video && this.active_video.is_some();
    let show_video_enhance_popover = show_single_video_bar
        && this.show_video_enhance_menu
        && this
            .active_video
            .as_ref()
            .is_some_and(crate::app::ActiveVideoPlayer::is_mpv);
    this.sync_active_mpv_bounds(compact_mode, show_single_video_bar);
    let show_inspector_panel = enhanced
        && this.is_single_pro_mode()
        && this.config.show_inspector
        && has_media
        && !is_video;
    let lazy_qnote = if !this.compare_active
        && !is_video
        && this.config.reading_mode == crate::reader_mode::ReadingMode::Single
        && (this.diag.is_any() || show_inspector_panel)
    {
        this.active_quality_note()
    } else {
        None
    };
    let show_single_anim_bar = !this.compare_active && is_anim_img && this.active_image.is_some();
    let is_reader_multi_mode = has_media
        && !this.compare_active
        && !is_video
        && this.config.reading_mode != crate::reader_mode::ReadingMode::Single;
    let show_minimal_image_bar = show_chrome
        && this.minimal_mode
        && !this.compare_active
        && !is_reader_multi_mode
        && has_media
        && !this.color_picker_active
        && !this.show_settings
        && !this.show_help
        && !this.rename_active
        && !this.url_dialog_active
        && !this.show_quick_archive
        && !this.show_smart_cull
        && !this.show_reader_menu
        && this.context_menu_pos.is_none()
        && !show_single_video_bar
        && !show_single_anim_bar
        && (compact_mode || this.minimal_pill_visible);
    let show_compact_touch_bar = compact_mode
        && enhanced
        && !this.compare_active
        && has_media
        && !show_single_video_bar
        && !show_single_anim_bar;
    let toast_bottom = if this.compare_active && !this.compare_selection.is_empty() {
        66.0
    } else if show_single_video_bar {
        if compact_mode { 96.0 } else { 72.0 }
    } else if show_single_anim_bar {
        72.0
    } else if show_compact_touch_bar || show_minimal_image_bar {
        62.0
    } else {
        16.0
    };

    div()
        .id("lumeview-root")
        .key_context("LumeView")
        .track_focus(&this.focus_handle)
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .bg(p.canvas_bg)
        .text_color(p.text)
        .text_sm()
        .overflow_hidden()
        .on_key_down(cx.listener(LumeView::handle_key_down))
        .on_mouse_move(cx.listener(LumeView::handle_root_mouse_move))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(LumeView::handle_root_mouse_up),
        )
        .on_drop::<ExternalPaths>(cx.listener(LumeView::handle_external_drop))
        .when(show_chrome, |el| {
            el.child(render_titlebar(this, p, liquid_glass, window, cx))
        })
        .when(enhanced && this.config.show_toolbar, |el| {
            el.child(render_toolbar(
                this,
                p,
                liquid_glass,
                tb_inline,
                !tb_overflow.is_empty(),
                tb_overflow.iter().any(|it| it.active),
                tb_overflow.len(),
                cx,
            ))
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
                .when(
                    enhanced && !compact_mode && this.config.show_folder_tree,
                    |el| {
                        el.child(render_folder_tree(this, None, p, cx)).child(
                            div()
                                .id("folder-tree-splitter")
                                .w(px(4.0))
                                .h_full()
                                .flex_none()
                                .cursor(CursorStyle::ResizeLeftRight)
                                .bg(rgba(0x00000000))
                                .hover(move |s| s.bg(p.accent_bg))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(LumeView::handle_tree_resize_start),
                                ),
                        )
                    },
                )
                .when(
                    enhanced && (compact_mode || !this.config.show_folder_tree),
                    |el| {
                        el.child(
                            div()
                                .id("folder-tree-reopen")
                                .w(px(if compact_mode { 22.0 } else { 16.0 }))
                                .h_full()
                                .flex_none()
                                .bg(p.chrome_bg)
                                .border_r_1()
                                .border_color(p.border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(p.text_dim)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface_hover).text_color(p.accent))
                                .on_click(cx.listener(|t, _, _, cx| t.toggle_folder_tree(cx)))
                                .child("»"),
                        )
                    },
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .relative()
                        .child(if this.compare_active {
                            compare::render_compare_view(this, p, cx).into_any_element()
                        } else if is_reader_multi_mode {
                            let left_tree_w =
                                if enhanced && !compact_mode && this.config.show_folder_tree {
                                    this.config.folder_tree_width
                                } else if enhanced && !compact_mode && !this.config.show_folder_tree
                                {
                                    18.0
                                } else {
                                    0.0
                                };
                            let right_insp_w = 0.0;
                            let top_chrome = (if show_chrome { 34.0 } else { 0.0 })
                                + (if enhanced && this.config.show_toolbar {
                                    40.0
                                } else {
                                    0.0
                                });
                            let bottom_chrome = (if show_filter_bar { 30.0 } else { 0.0 })
                                + (if gallery_visible { 82.0 } else { 0.0 })
                                + (if enhanced { 26.0 } else { 0.0 });
                            let reader_w = (win_w - left_tree_w - right_insp_w).max(240.0);
                            let reader_h = (win_h - top_chrome - bottom_chrome).max(200.0);
                            this.reader_last_canvas_w = reader_w;
                            if matches!(
                                this.config.reading_mode,
                                crate::reader_mode::ReadingMode::VerticalFlow
                                    | crate::reader_mode::ReadingMode::WebtoonSeamless
                            ) {
                                this.reader_sync_scroll_focus(reader_w, reader_h, window, cx);
                            }
                            reader_view::render_reader_view(
                                this,
                                reader_w,
                                reader_h,
                                p,
                                liquid_glass,
                                cx,
                            )
                        } else if has_media {
                            render_viewport_canvas(
                                this,
                                compact_mode,
                                toast_bottom,
                                lazy_qnote.clone(),
                                p,
                                liquid_glass,
                                cx,
                            )
                            .into_any_element()
                        } else if let Some(msg) = this.folder_empty_message.clone() {
                            render_empty_folder_state(this, msg, p, liquid_glass, cx)
                                .into_any_element()
                        } else {
                            render_empty_state(this, p, liquid_glass, cx).into_any_element()
                        })
                        .when(show_minimal_image_bar, |el| {
                            el.child(render_minimal_image_bar(this, p, cx))
                        })
                        .when(show_compact_touch_bar, |el| {
                            el.child(render_compact_touch_bar(this, p, cx))
                        })
                        .when(show_single_video_bar, |el| {
                            el.child(render_video_controls(
                                this,
                                compact_mode,
                                p,
                                liquid_glass,
                                cx,
                            ))
                        })
                        .when(show_single_anim_bar, |el| {
                            el.child(render_anim_controls(this, p, liquid_glass, cx))
                        })
                        .when(
                            this.is_single_pro_mode() && this.color_picker_active,
                            |el| el.child(render_color_picker_hud(this, p, liquid_glass)),
                        )
                        .when_some(this.zoom_hud.clone(), |el, (msg, _, _)| {
                            el.child(render_zoom_hud(msg, p, liquid_glass))
                        })
                        .when_some(this.toast.clone(), |el, (msg, _, _)| {
                            el.child(render_toast(msg, toast_bottom, p, liquid_glass))
                        })
                        .when(!this.compare_active && this.slideshow_active, |el| {
                            el.child(
                                glass_bar_surface(div(), p, liquid_glass, 999.0, true, true)
                                    .absolute()
                                    .top(px(12.0))
                                    .left(px(16.0))
                                    .px(px(11.0))
                                    .py(px(5.0))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.accent)
                                    .child(glass_highlight_strip(p, liquid_glass))
                                    .child(tr(
                                        "幻灯片播放中 · 按 S 停止",
                                        "Slideshow playing · Press S to stop",
                                    )),
                            )
                        }),
                )
                .when(
                    enhanced
                        && !compact_mode
                        && this.is_single_pro_mode()
                        && this.config.show_inspector
                        && has_media,
                    |el| {
                        el.child(render_inspector(
                            this,
                            None,
                            lazy_qnote.clone(),
                            p,
                            liquid_glass,
                            cx,
                        ))
                    },
                )
                // Narrow/portrait phone RDP mode: float folder tree as slide-over drawer.
                .when(
                    enhanced && compact_mode && this.config.show_folder_tree,
                    |el| {
                        let drawer_w = (win_w * 0.78).clamp(220.0, 300.0);
                        el.child(
                            div()
                                .id("compact-tree-backdrop")
                                .absolute()
                                .inset_0()
                                .bg(rgba(0x00000066))
                                .flex()
                                .flex_row()
                                .occlude()
                                .on_click(cx.listener(|t, _, _, cx| {
                                    cx.stop_propagation();
                                    t.toggle_folder_tree(cx);
                                }))
                                .child(
                                    div()
                                        .id("compact-tree-panel")
                                        .h_full()
                                        .occlude()
                                        .on_click(|_, _, cx| cx.stop_propagation())
                                        .child(render_folder_tree(this, Some(drawer_w), p, cx)),
                                ),
                        )
                    },
                )
                // Narrow/portrait phone RDP mode: float inspector as right slide-over drawer.
                .when(
                    enhanced
                        && compact_mode
                        && this.is_single_pro_mode()
                        && this.config.show_inspector
                        && has_media,
                    |el| {
                        let drawer_w = (win_w * 0.86).clamp(260.0, 320.0);
                        el.child(
                            div()
                                .id("compact-insp-backdrop")
                                .absolute()
                                .inset_0()
                                .bg(rgba(0x00000066))
                                .flex()
                                .flex_row()
                                .justify_end()
                                .occlude()
                                .on_click(cx.listener(|t, _, _, cx| {
                                    cx.stop_propagation();
                                    t.toggle_inspector(cx);
                                }))
                                .child(
                                    div()
                                        .id("compact-insp-panel")
                                        .h_full()
                                        .occlude()
                                        .on_click(|_, _, cx| cx.stop_propagation())
                                        .child(render_inspector(
                                            this,
                                            Some(drawer_w),
                                            lazy_qnote.clone(),
                                            p,
                                            liquid_glass,
                                            cx,
                                        )),
                                ),
                        )
                    },
                ),
        )
        .when(show_filter_bar, |el| {
            el.child(render_filter_sort_bar(this, &filter_layout, p, cx))
        })
        .when(gallery_visible, |el| {
            el.child(render_gallery_strip(
                this,
                win_w,
                compact_mode,
                p,
                liquid_glass,
                cx,
            ))
        })
        .when(enhanced, |el| {
            el.child(render_status_bar(this, win_w, p, liquid_glass, cx))
        })
        .when(show_overflow_menu, |el| {
            el.child(render_toolbar_overflow_menu(
                tb_overflow,
                tb_left_offset,
                win_h,
                p,
                cx,
            ))
        })
        .when(show_filter_menu, |el| {
            el.child(render_filter_overflow_menu(
                this,
                &filter_layout,
                filter_popup_bottom,
                win_w,
                win_h,
                p,
                cx,
            ))
        })
        .when(show_sort_popover, |el| {
            el.child(render_sort_popover_menu(this, filter_popup_bottom, p, cx))
        })
        .when(show_video_enhance_popover, |el| {
            let enhance_bottom = (if compact_mode { 90.0 } else { 66.0 })
                + if enhanced { 24.0 } else { 0.0 }
                + if gallery_visible { 82.0 } else { 0.0 }
                + if show_filter_bar { 30.0 } else { 0.0 };
            el.child(render_video_enhance_menu(
                this,
                enhance_bottom,
                win_w,
                win_h,
                p,
                liquid_glass,
                cx,
            ))
        })
        .when_some(this.context_menu_pos, |el, pos| {
            el.child(render_context_menu(this, pos, win_w, win_h, p, cx))
        })
        .when(this.show_help, |el| {
            el.child(render_help_overlay(this, p, liquid_glass, cx))
        })
        .when(this.show_settings, |el| {
            el.child(render_settings_overlay(this, win_w, win_h, p, cx))
        })
        .when(this.show_quick_archive, |el| {
            el.child(render_quick_archive_overlay(this, p, cx))
        })
        .when(this.show_smart_cull, |el| {
            el.child(smart_cull_modal::render_smart_cull_overlay(
                this,
                p,
                liquid_glass,
                cx,
            ))
        })
        .when(this.show_reader_menu, |el| {
            el.child(reader_view::render_reader_mode_menu(
                this,
                p,
                liquid_glass,
                cx,
            ))
        })
        .when(this.rename_active, |el| {
            el.child(render_rename_overlay(this, p, cx))
        })
        .when(this.url_dialog_active, |el| {
            el.child(render_url_dialog_overlay(this, p, cx))
        })
}

fn render_status_bar(
    this: &LumeView,
    win_w: f32,
    p: Palette,
    _liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let narrow_status = win_w < 680.0;
    let left = if this.compare_active {
        let (has_video, has_anim) = this.compare_has_media();
        let zoom_pct = match this.compare_view_mode {
            crate::compare::CompareViewMode::Collage => {
                (this.compare_viewport.zoom * 100.0).round() as u32
            }
            crate::compare::CompareViewMode::SyncedTile
            | crate::compare::CompareViewMode::SplitWipe
            | crate::compare::CompareViewMode::Overlay => {
                (this.compare_synced_zoom * 100.0).round() as u32
            }
        };
        let media_note = match (has_video, has_anim) {
            (true, true) => tr("含视频与动图", "Videos & Animations"),
            (true, false) => tr("含视频", "Includes Video"),
            (false, true) => tr("含动图", "Includes Animation"),
            (false, false) => tr("静态图片", "Still Images"),
        };
        if is_en() {
            format!(
                "Compare · {} items · {} · {} · {}% · {media_note}",
                this.compare_selection.len(),
                this.compare_layout_mode.label(),
                this.compare_view_mode.label(),
                zoom_pct
            )
        } else {
            format!(
                "对比模式 · {} 项 · {} · {} · {}% · {media_note}",
                this.compare_selection.len(),
                this.compare_layout_mode.label(),
                this.compare_view_mode.label(),
                zoom_pct
            )
        }
    } else if this.is_reader_multi_mode() && !this.entries.is_empty() {
        let idx = this.current_index.unwrap_or(0) + 1;
        let total = this.entries.len();
        let zoom_pct = (this.reader_zoom * 100.0).round() as u32;
        match this.config.reading_mode {
            crate::reader_mode::ReadingMode::DoublePage => {
                let spread = this.reader_current_spread();
                let page_part = match spread.as_slice() {
                    [a, b] => {
                        let lo = (*a).min(*b) + 1;
                        let hi = (*a).max(*b) + 1;
                        if is_en() {
                            format!("Pages {lo}–{hi} / {total}")
                        } else {
                            format!("第 {lo}–{hi} 页 / {total}")
                        }
                    }
                    [a] => {
                        if is_en() {
                            format!("Page {} / {total}", a + 1)
                        } else {
                            format!("第 {} 页 / {total}", a + 1)
                        }
                    }
                    _ => format!("{idx}/{total}"),
                };
                format!(
                    "{}  ·  {page_part}  ·  {}  ·  {}  ·  {zoom_pct}%",
                    this.config.reading_mode.label(),
                    this.config.reading_direction.short_label(),
                    if this.config.reader_cover_single {
                        tr("封面单页", "Cover Solo")
                    } else {
                        tr("封面双页", "Cover Paired")
                    }
                )
            }
            crate::reader_mode::ReadingMode::VerticalFlow
            | crate::reader_mode::ReadingMode::WebtoonSeamless => {
                if is_en() {
                    format!(
                        "{}  ·  {idx}/{total}  ·  Width {}%  ·  Zoom {zoom_pct}%",
                        this.config.reading_mode.label(),
                        this.config.reader_flow_width_pct
                    )
                } else {
                    format!(
                        "{}  ·  {idx}/{total}  ·  宽 {}%  ·  缩放 {zoom_pct}%",
                        this.config.reading_mode.label(),
                        this.config.reader_flow_width_pct
                    )
                }
            }
            crate::reader_mode::ReadingMode::GridOverview => {
                if is_en() {
                    format!(
                        "{}  ·  {total} items  ·  #{idx}  ·  Zoom {zoom_pct}%",
                        this.config.reading_mode.label()
                    )
                } else {
                    format!(
                        "{}  ·  共 {total} 项  ·  当前 #{idx}  ·  缩放 {zoom_pct}%",
                        this.config.reading_mode.label()
                    )
                }
            }
            crate::reader_mode::ReadingMode::Single => format!("{idx}/{total}"),
        }
    } else if let Some(entry) = this.current_entry() {
        let idx = this.current_index.unwrap_or(0) + 1;
        let total = this.entries.len();
        let zoom_pct = (this.last_rect.4 * 100.0).round() as u32;
        if let Some(player) = &this.active_video {
            let vm = player.meta();
            let pos = player.position().as_secs_f64();
            let dur = player.duration().as_secs_f64();
            format!(
                "{idx}/{total}  ·  {}×{}  ·  {}  ·  {}  ·  {:.1} fps  ·  {}%  ·  {}",
                vm.display_width,
                vm.display_height,
                format_file_size(entry.size_bytes),
                format_compare_time(pos, dur),
                vm.effective_fps(),
                zoom_pct,
                format_speed_label(this.video_speed)
            )
        } else if let Some(img) = &this.active_image {
            let frame_part = if img.meta.is_animated {
                if is_en() {
                    format!(
                        " · Frame {}/{}",
                        this.current_frame + 1,
                        img.meta.frame_count
                    )
                } else {
                    format!(" · 帧 {}/{}", this.current_frame + 1, img.meta.frame_count)
                }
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
    } else if let Some(dir) = &this.current_dir {
        if is_en() {
            format!(
                "{}  ·  0 items (browse via folder tree)",
                crate::folder_tree::folder_display_name(dir)
            )
        } else {
            format!(
                "{}  ·  0 项（可在左侧目录树切换）",
                crate::folder_tree::folder_display_name(dir)
            )
        }
    } else {
        tr(
            "就绪 — 拖入图片、视频或按 Ctrl+O 打开",
            "Ready — Drop images/videos or press Ctrl+O to open",
        )
        .to_string()
    };

    let sort_label = format!(
        "{}: {} {}",
        tr("排序", "Sort"),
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
        .child(div().min_w_0().truncate().child(left))
        .child(
            div()
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .when(!narrow_status, |el| {
                    let cache_txt = if is_en() {
                        format!(
                            "Cache {} ({:.0} MB)",
                            this.cache.cached_count(),
                            this.cache.cache_usage_mb()
                        )
                    } else {
                        format!(
                            "缓存 {} 张 ({:.0} MB)",
                            this.cache.cached_count(),
                            this.cache.cache_usage_mb()
                        )
                    };
                    el.child(div().text_color(p.text_dim).child(cache_txt))
                })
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
                .when(!narrow_status, |el| {
                    el.child(div().text_color(p.text_dim).child(if this.compare_active {
                        this.compare_view_mode.label()
                    } else {
                        this.viewport.mode.label()
                    }))
                }),
        )
}
