use crate::app::{LumeView, SettingsTab};
use crate::compare::format_compare_time;
use crate::config::{
    VideoEnginePreference, VideoHdrHintMode, VideoInterpMode, VideoSuperResMode,
};
use crate::folder::{MediaFilter, SortBy, format_file_size};
use crate::folder_tree::FolderSortBy;
use crate::icons;
use crate::mpv::format_enhance_badge;
use crate::theme::{CheckerMode, Palette, ThemeMode};
use crate::updater::{
    APP_RELEASES_URL, APP_REPO_URL, APP_VERSION, ComponentKind, FFMPEG_RELEASES_URL,
    MPV_RELEASES_URL, ReleaseNoteBlock, StagedAppUpdate, TransferPhase,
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

pub(crate) fn badge_fg(bg: Rgba) -> Rgba {
    let lin = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let lum = 0.2126 * lin(bg.r) + 0.7152 * lin(bg.g) + 0.0722 * lin(bg.b);
    if lum > 0.36 {
        rgb(0x08202c)
    } else {
        rgb(0xffffff)
    }
}

pub(crate) fn format_speed_label(speed: f64) -> String {
    if (speed - speed.round()).abs() < 0.05 {
        format!("{}x", speed.round() as i32)
    } else {
        format!("{speed:.1}x")
    }
}

/// Clean flat surface for bars, HUDs, and playback controls.
pub(crate) fn glass_bar_surface(
    el: Div,
    p: Palette,
    _liquid_glass: bool,
    radius: f32,
    active: bool,
    _with_shadow: bool,
) -> Div {
    let border_col = if active { p.accent } else { p.border };
    el.rounded(px(radius.min(8.0)))
        .bg(p.chrome_bg)
        .border_1()
        .border_color(border_col)
}

/// Clean flat panel surface (Inspector, Help, Toast, Empty card).
pub(crate) fn glass_panel_surface(
    el: Div,
    p: Palette,
    _liquid_glass: bool,
    radius: f32,
    _active: bool,
    _with_shadow: bool,
) -> Div {
    el.rounded(px(radius.min(10.0)))
        .bg(p.panel_bg)
        .border_1()
        .border_color(p.border)
}

/// No-op spacer kept for clean minimal chrome without glossy highlight lines.
pub(crate) fn glass_highlight_strip(_p: Palette, _liquid_glass: bool) -> impl IntoElement {
    div()
}

pub(crate) fn sep(p: Palette) -> impl IntoElement {
    div()
        .flex_none()
        .w(px(1.0))
        .h(px(16.0))
        .mx(px(4.0))
        .bg(p.border)
}

pub(crate) fn glass_pill_btn(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    active: bool,
    enabled: bool,
    p: Palette,
    liquid_glass: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    glass_pill_btn_accent(id, label, active, enabled, p, p.accent, liquid_glass, on_click)
}

pub(crate) fn glass_pill_btn_accent(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    active: bool,
    enabled: bool,
    p: Palette,
    accent: Rgba,
    _liquid_glass: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    let fg = if !enabled {
        p.text_dim
    } else if active {
        accent
    } else {
        p.text
    };
    let bg = if active {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.16,
        }
    } else {
        rgba(0x00000000)
    };
    let border_col = if active && enabled {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.36,
        }
    } else {
        rgba(0x00000000)
    };
    let hover_bg = if active {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.25,
        }
    } else {
        p.surface_hover
    };

    div()
        .id(id)
        .flex_none()
        .h(px(26.0))
        .px(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .border_1()
        .border_color(border_col)
        .text_xs()
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(fg)
        .bg(bg)
        .when(enabled, move |el| {
            el.cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(on_click)
        })
        .child(label.into())
}

pub(crate) fn glass_pill_btn_icon(
    id: &'static str,
    svg_data: &'static [u8],
    motion: icons::IconMotion,
    label: impl Into<gpui::SharedString>,
    active: bool,
    enabled: bool,
    p: Palette,
    accent: Rgba,
    this: &LumeView,
    cx: &mut Context<LumeView>,
    on_click: impl Fn(&mut LumeView, &mut Window, &mut Context<LumeView>) + 'static,
) -> gpui::Stateful<Div> {
    let fg = if !enabled {
        p.text_dim
    } else if active {
        accent
    } else {
        p.text
    };
    let bg = if active {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.16,
        }
    } else {
        rgba(0x00000000)
    };
    let border_col = if active && enabled {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.36,
        }
    } else {
        rgba(0x00000000)
    };
    let hover_bg = if active {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.25,
        }
    } else {
        p.surface_hover
    };
    let anim_progress = this.icon_anim_progress(id);

    div()
        .id(id)
        .flex_none()
        .h(px(26.0))
        .px(px(8.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(border_col)
        .text_xs()
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(fg)
        .bg(bg)
        .when(enabled, move |el| {
            el.cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_hover(cx.listener(move |t, hovered, w, cx| {
                    if *hovered {
                        t.trigger_icon_anim(id, w, cx);
                    }
                }))
                .on_click(cx.listener(move |t, _, w, cx| on_click(t, w, cx)))
        })
        .child(icons::icon_animated(svg_data, 13.0, fg, motion, anim_progress))
        .child(label.into())
}

pub(crate) fn glass_icon_btn(
    id: &'static str,
    svg_data: &'static [u8],
    motion: icons::IconMotion,
    icon_size: f32,
    tooltip_label: &'static str,
    active: bool,
    enabled: bool,
    p: Palette,
    accent: Rgba,
    this: &LumeView,
    cx: &mut Context<LumeView>,
    on_click: impl Fn(&mut LumeView, &mut Window, &mut Context<LumeView>) + 'static,
) -> gpui::Stateful<Div> {
    let fg = if !enabled {
        p.text_dim
    } else if active {
        accent
    } else {
        p.text
    };
    let bg = if active {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.16,
        }
    } else {
        rgba(0x00000000)
    };
    let border_col = if active && enabled {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.36,
        }
    } else {
        rgba(0x00000000)
    };
    let hover_bg = if active {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.25,
        }
    } else {
        p.surface_hover
    };
    let anim_progress = this.icon_anim_progress(id);

    div()
        .id(id)
        .flex_none()
        .w(px(26.0))
        .h(px(26.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .border_1()
        .border_color(border_col)
        .text_color(fg)
        .bg(bg)
        .tooltip(icons::build_tooltip(
            tooltip_label,
            p.panel_bg,
            p.border,
            p.text,
        ))
        .when(enabled, move |el| {
            el.cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_hover(cx.listener(move |t, hovered, w, cx| {
                    if *hovered {
                        t.trigger_icon_anim(id, w, cx);
                    }
                }))
                .on_click(cx.listener(move |t, _, w, cx| on_click(t, w, cx)))
        })
        .child(icons::icon_animated(svg_data, icon_size, fg, motion, anim_progress))
}

/// 2-quad GPU checkerboard using GPUI's native `checkerboard` shader primitive.
pub(crate) fn paint_checkerboard_gpu(
    vis: Bounds<Pixels>,
    a: Rgba,
    b: Rgba,
    corner_radii: Corners<Pixels>,
    device_scale: f32,
    window: &mut Window,
) {
    let cell_px = (14.0 * device_scale.max(1.0)).max(8.0);
    window.paint_quad(quad(
        vis,
        corner_radii,
        a,
        Edges::default(),
        rgba(0x00000000),
        BorderStyle::Solid,
    ));
    window.paint_quad(quad(
        vis,
        corner_radii,
        checkerboard(b, cell_px),
        Edges::default(),
        rgba(0x00000000),
        BorderStyle::Solid,
    ));
}

/// Interactive click/drag scrubber track shared by single-video and compare playback capsules.
pub(crate) fn render_scrubber_track(
    id: &'static str,
    ratio: f32,
    p: Palette,
    fill_color: Rgba,
    on_seek: impl Fn(&f32, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let clamped = ratio.clamp(0.0, 1.0);
    let track_geom = Rc::new(Cell::new((0.0_f32, 1.0_f32)));
    let track_geom_down = Rc::clone(&track_geom);
    let track_geom_move = Rc::clone(&track_geom);
    let on_seek = Rc::new(on_seek);
    let on_seek_down = Rc::clone(&on_seek);
    let on_seek_move = Rc::clone(&on_seek);
    let last_drag_ratio = Rc::new(Cell::new(clamped));
    let last_drag_ratio_move = Rc::clone(&last_drag_ratio);

    div()
        .id(id)
        .flex_1()
        .min_w(px(90.0))
        .max_w(px(280.0))
        .h(px(22.0))
        .relative()
        .flex()
        .items_center()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            let (ox, w) = track_geom_down.get();
            if w > 1.0 {
                let r = ((f32::from(event.position.x) - ox) / w).clamp(0.0, 1.0);
                last_drag_ratio.set(r);
                on_seek_down(&r, window, cx);
            }
        })
        .on_mouse_move(move |event, window, cx| {
            if event.pressed_button != Some(MouseButton::Left) {
                return;
            }
            let (ox, w) = track_geom_move.get();
            if w > 1.0 {
                let r = ((f32::from(event.position.x) - ox) / w).clamp(0.0, 1.0);
                if (r - last_drag_ratio_move.get()).abs() >= 0.015 {
                    last_drag_ratio_move.set(r);
                    on_seek_move(&r, window, cx);
                }
            }
        })
        .child(
            canvas(
                move |bounds, _window, _cx| {
                    track_geom.set((f32::from(bounds.origin.x), f32::from(bounds.size.width)));
                    bounds
                },
                move |bounds, _state, window, _cx| {
                    let h = 5.0_f32;
                    let cy = f32::from(bounds.origin.y) + (f32::from(bounds.size.height) - h) * 0.5;
                    let bx = f32::from(bounds.origin.x);
                    let bw = f32::from(bounds.size.width).max(1.0);
                    let radii = Corners::all(px(3.0));

                    // Track background.
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(px(bx), px(cy)),
                            size: size(px(bw), px(h)),
                        },
                        radii,
                        p.glass_border_outer,
                        Edges::default(),
                        rgba(0x00000000),
                        BorderStyle::Solid,
                    ));

                    // Filled progress.
                    let fw = (bw * clamped).max(if clamped > 0.0 { 4.0 } else { 0.0 });
                    if fw > 0.0 {
                        window.paint_quad(quad(
                            Bounds {
                                origin: point(px(bx), px(cy)),
                                size: size(px(fw), px(h)),
                            },
                            radii,
                            fill_color,
                            Edges::default(),
                            rgba(0x00000000),
                            BorderStyle::Solid,
                        ));
                    }

                    // Thumb knob.
                    let knob = 11.0_f32;
                    let kx = (bx + bw * clamped - knob * 0.5).clamp(bx, (bx + bw - knob).max(bx));
                    let ky = f32::from(bounds.origin.y)
                        + (f32::from(bounds.size.height) - knob) * 0.5;
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(px(kx), px(ky)),
                            size: size(px(knob), px(knob)),
                        },
                        Corners::all(px(knob * 0.5)),
                        rgb(0xffffff),
                        Edges::all(px(1.5)),
                        fill_color,
                        BorderStyle::Solid,
                    ));
                },
            )
            .size_full(),
        )
}

// ---- Root view ----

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
    this.record_window_bounds(win_w, win_h, window.is_maximized(), window.is_fullscreen(), cx);
    let (tb_inline, tb_overflow, tb_left_offset) = if enhanced && this.config.show_toolbar {
        compute_toolbar_overflow(this, win_w)
    } else {
        (Vec::new(), Vec::new(), 12.0)
    };
    let show_overflow_menu =
        enhanced && this.config.show_toolbar && this.show_toolbar_overflow && !tb_overflow.is_empty();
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
    let gallery_visible = enhanced && this.config.show_gallery && !this.entries.is_empty();
    let filter_popup_bottom = 24.0 + if gallery_visible { 82.0 } else { 0.0 } + 30.0 + 4.0;
    let show_single_video_bar =
        !this.compare_active && is_video && this.active_video.is_some();
    let show_video_enhance_popover = show_single_video_bar
        && this.show_video_enhance_menu
        && this
            .active_video
            .as_ref()
            .is_some_and(crate::app::ActiveVideoPlayer::is_mpv);
    this.sync_active_mpv_bounds(compact_mode, show_single_video_bar);
    let show_inspector_panel = enhanced
        && !this.compare_active
        && this.config.show_inspector
        && has_media
        && !is_video;
    let lazy_qnote = if !this.compare_active && !is_video && (this.diag.is_any() || show_inspector_panel) {
        this.active_quality_note()
    } else {
        None
    };
    let show_single_anim_bar =
        !this.compare_active && is_anim_img && this.active_image.is_some();
    let show_minimal_image_bar = show_chrome
        && this.minimal_mode
        && !this.compare_active
        && has_media
        && !this.color_picker_active
        && !this.show_settings
        && !this.show_help
        && !this.rename_active
        && !this.show_quick_archive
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
        .on_mouse_up(MouseButton::Left, cx.listener(LumeView::handle_root_mouse_up))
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
                .when(enhanced && !compact_mode && this.config.show_folder_tree, |el| {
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
                })
                .when(enhanced && (compact_mode || !this.config.show_folder_tree), |el| {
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
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .relative()
                        .child(if this.compare_active {
                            crate::ui_compare::render_compare_view(this, p, cx).into_any_element()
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
                            render_empty_state(this.app_icon.clone(), p, liquid_glass, cx)
                                .into_any_element()
                        })
                        .when(show_minimal_image_bar, |el| {
                            el.child(render_minimal_image_bar(this, p, cx))
                        })
                        .when(show_compact_touch_bar, |el| {
                            el.child(render_compact_touch_bar(this, p, cx))
                        })
                        .when(show_single_video_bar, |el| {
                            el.child(render_video_controls(this, compact_mode, p, liquid_glass, cx))
                        })
                        .when(show_single_anim_bar, |el| {
                            el.child(render_anim_controls(this, p, liquid_glass, cx))
                        })
                        .when(!this.compare_active && this.color_picker_active, |el| {
                            el.child(render_color_picker_hud(this, p, liquid_glass))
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
                                    .child("幻灯片播放中 · 按 S 停止"),
                            )
                        }),
                )
                .when(
                    enhanced
                        && !compact_mode
                        && !this.compare_active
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
                .when(enhanced && compact_mode && this.config.show_folder_tree, |el| {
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
                })
                // Narrow/portrait phone RDP mode: float inspector as right slide-over drawer.
                .when(
                    enhanced
                        && compact_mode
                        && !this.compare_active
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
            el.child(render_gallery_strip(this, win_w, compact_mode, p, liquid_glass, cx))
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
        .when(this.rename_active, |el| {
            el.child(render_rename_overlay(this, p, cx))
        })
}

fn render_titlebar(
    this: &LumeView,
    p: Palette,
    _liquid_glass: bool,
    window: &Window,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let (title, mode_badge): (String, Option<(&'static str, Rgba)>) = if this.compare_active {
        (
            format!(
                "对比 {} 项  ·  {}  ·  {}",
                this.compare_selection.len(),
                this.compare_layout_mode.label(),
                this.compare_view_mode.label()
            ),
            Some(("对比", p.badge_compare)),
        )
    } else if let Some(entry) = this.current_entry() {
        let idx = this.current_index.unwrap_or(0) + 1;
        let badge = if entry.is_video() {
            Some(("VID", p.badge_video))
        } else if this
            .active_image
            .as_ref()
            .is_some_and(|i| i.meta.is_animated)
        {
            Some(("GIF", p.accent))
        } else {
            None
        };
        (
            format!("{}  ·  {}/{}", entry.name, idx, this.entries.len()),
            badge,
        )
    } else {
        ("LumeView — 轻量 GPU 图片与视频浏览器".to_string(), None)
    };

    let is_max = window.is_maximized() || this.expected_fullscreen;

    div()
        .h(px(36.0))
        .w_full()
        .flex_none()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .bg(p.chrome_bg)
        .border_b_1()
        .border_color(p.border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .pt(px(3.0))
                .px(px(12.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .window_control_area(WindowControlArea::Drag)
                .child(if let Some(icon) = this.app_icon.clone() {
                    img(icon)
                        .flex_none()
                        .w(px(20.0))
                        .h(px(20.0))
                        .into_any_element()
                } else {
                    div()
                        .flex_none()
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded(px(5.0))
                        .bg(p.accent_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent)
                        .child("L")
                        .into_any_element()
                })
                .when_some(mode_badge, |el, (label, col)| {
                    el.child(
                        div()
                            .flex_none()
                            .px(px(6.0))
                            .h(px(17.0))
                            .rounded(px(999.0))
                            .bg(col)
                            .flex()
                            .items_center()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(badge_fg(col))
                            .child(label),
                    )
                })
                .child(
                    div()
                        .min_w_0()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .truncate()
                        .child(title),
                ),
        )
        // Right titlebar controls: quick Minimal/Enhanced mode switch (+ Settings in Minimal Mode) + window controls.
        .child({
            let minimal = this.minimal_mode;
            div()
                .flex_none()
                .flex()
                .flex_row()
                .h_full()
                .pt(px(4.0))
                .pb(px(3.0))
                .pr(px(6.0))
                .gap(px(4.0))
                .items_center()
                .child(
                    div()
                        .id("titlebar-mode-toggle")
                        .h(px(24.0))
                        .px(px(9.0))
                        .rounded(px(6.0))
                        .bg(if minimal { p.surface } else { rgba(0x00000000) })
                        .border_1()
                        .border_color(if minimal { p.border } else { rgba(0x00000000) })
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(if minimal {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if minimal { p.text } else { p.text_muted })
                        .cursor_pointer()
                        .tooltip(icons::build_tooltip(
                            if minimal {
                                "切换到专业模式：展开工具栏、目录树、缩略图与对比 (E)"
                            } else {
                                "切换到极简模式：隐藏工具栏与侧边栏 (E)"
                            },
                            p.panel_bg,
                            p.border,
                            p.text,
                        ))
                        .hover(move |s| {
                            if minimal {
                                s.bg(p.surface_active)
                                    .border_color(p.accent)
                                    .text_color(p.accent)
                            } else {
                                s.bg(p.surface_hover).text_color(p.text)
                            }
                        })
                        .on_click(cx.listener(|t, _, w, cx| t.toggle_minimal_mode(w, cx)))
                        .child(if minimal { "专业模式" } else { "极简" }),
                )
                .when(minimal, |el| {
                    let prog = this.icon_anim_progress("titlebar-settings");
                    el.child(
                        div()
                            .id("titlebar-settings")
                            .w(px(26.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .tooltip(icons::build_tooltip("设置", p.panel_bg, p.border, p.text))
                            .hover(move |s| s.bg(p.surface_hover))
                            .on_hover(cx.listener(|t, hovered, w, cx| {
                                if *hovered {
                                    t.trigger_icon_anim("titlebar-settings", w, cx);
                                }
                            }))
                            .on_click(cx.listener(|t, _, _, cx| t.toggle_settings(cx)))
                            .child(icons::icon_animated(
                                icons::SETTINGS,
                                14.0,
                                p.text_muted,
                                icons::IconMotion::SpinGear,
                                prog,
                            )),
                    )
                })
                .child(div().w(px(1.0)).h(px(14.0)).mx(px(2.0)).bg(p.border))
                .child(win_ctrl_btn(
                    "win-min",
                    icons::WIN_MIN,
                    icons::IconMotion::NudgeDown,
                    p,
                    false,
                    WindowControlArea::Min,
                    this,
                    cx,
                    |_, w, _| w.minimize_window(),
                ))
                .child(win_ctrl_btn(
                    "win-max",
                    if is_max {
                        icons::WIN_RESTORE
                    } else {
                        icons::WIN_MAX
                    },
                    icons::IconMotion::PopUp,
                    p,
                    false,
                    WindowControlArea::Max,
                    this,
                    cx,
                    |t, w, cx| {
                        if t.expected_fullscreen {
                            t.expected_fullscreen = false;
                            t.show_clean_mode = false;
                            if w.is_fullscreen() {
                                w.toggle_fullscreen();
                            }
                            cx.notify();
                        } else {
                            w.zoom_window();
                        }
                    },
                ))
                .child(win_ctrl_btn(
                    "win-close",
                    icons::WIN_CLOSE,
                    icons::IconMotion::CloseTwist,
                    p,
                    true,
                    WindowControlArea::Close,
                    this,
                    cx,
                    |t, w, _| {
                        t.flush_window_bounds();
                        w.remove_window();
                    },
                ))
        })
}

fn win_ctrl_btn(
    id: &'static str,
    svg_data: &'static [u8],
    motion: icons::IconMotion,
    p: Palette,
    is_close: bool,
    area: WindowControlArea,
    this: &LumeView,
    cx: &mut Context<LumeView>,
    on_click: impl Fn(&mut LumeView, &mut Window, &mut Context<LumeView>) + 'static,
) -> impl IntoElement {
    let hover_fg = if is_close { rgb(0xffffff) } else { p.text };
    let prog = this.icon_anim_progress(id);
    div()
        .id(id)
        .group(id)
        .relative()
        .w(px(36.0))
        .h(px(28.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .window_control_area(area)
        .hover(move |s| {
            if is_close {
                s.bg(p.danger_hover)
            } else {
                s.bg(p.glass_control_hover)
            }
        })
        .on_hover(cx.listener(move |t, hovered, w, cx| {
            if *hovered {
                t.trigger_icon_anim(id, w, cx);
            }
        }))
        .on_click(cx.listener(move |t, _, w, cx| on_click(t, w, cx)))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .group_hover(id, |s| s.opacity(0.0))
                .child(icons::icon_animated(svg_data, 13.0, p.text_muted, motion, prog)),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .opacity(0.0)
                .group_hover(id, |s| s.opacity(1.0))
                .child(icons::icon_animated(svg_data, 13.0, hover_fg, motion, prog)),
        )
}

#[derive(Clone, Copy)]
enum ToolbarAction {
    ActualSize,
    LockZoom,
    TogglePlay { is_video: bool },
    RotateCcw,
    RotateCw,
    ToggleSlideshow,
    SaveAs,
    CopyImage,
    Reveal,
    Delete,
}

impl ToolbarAction {
    fn run(self, t: &mut LumeView, w: &mut Window, cx: &mut Context<LumeView>) {
        match self {
            Self::ActualSize => t.set_zoom_mode(ZoomMode::ActualSize, cx),
            Self::LockZoom => t.toggle_lock_zoom(cx),
            Self::TogglePlay { is_video } => {
                if is_video {
                    t.video_toggle_play(w, cx);
                } else {
                    t.toggle_animation(w, cx);
                }
            }
            Self::RotateCcw => t.rotate_ccw(w, cx),
            Self::RotateCw => t.rotate_cw(w, cx),
            Self::ToggleSlideshow => t.toggle_slideshow(w, cx),
            Self::SaveAs => t.save_as_dialog(w, cx),
            Self::CopyImage => t.copy_image_to_clipboard(cx),
            Self::Reveal => t.reveal_current(cx),
            Self::Delete => t.delete_current_to_trash(w, cx),
        }
    }
}

struct ToolbarOverflowItem {
    id: &'static str,
    label: gpui::SharedString,
    active: bool,
    enabled: bool,
    accent: Option<Rgba>,
    sep_before: bool,
    est_w: f32,
    action: ToolbarAction,
}

fn approx_pill_width(label: &str) -> f32 {
    let text_w: f32 = label
        .chars()
        .map(|c| if c.is_ascii() { 6.6 } else { 12.0 })
        .sum();
    text_w + 16.0
}

fn estimate_btn_width(label: &str) -> f32 {
    let text_w: f32 = label
        .chars()
        .map(|c| if c.is_ascii() { 7.6 } else { 13.0 })
        .sum();
    // Horizontal padding (16px) + small safety margin (4px) + gap (2px).
    (text_w + 22.0).ceil()
}

fn compute_toolbar_overflow(
    this: &LumeView,
    window_w: f32,
) -> (Vec<ToolbarOverflowItem>, Vec<ToolbarOverflowItem>, f32) {
    let has_img = this.active_image.is_some();
    let has_media = this.displayed_image().is_some();
    let is_video = this.is_active_video();
    let is_anim = !is_video
        && this
            .active_image
            .as_ref()
            .is_some_and(|i| i.meta.is_animated);
    let cmp_count = this.compare_selection.len();

    let mut items = vec![
        ToolbarOverflowItem {
            id: "tb-100",
            label: "1:1".into(),
            active: !this.compare_active && this.viewport.mode == ZoomMode::ActualSize,
            enabled: has_media && !this.compare_active,
            accent: None,
            sep_before: false,
            est_w: estimate_btn_width("1:1"),
            action: ToolbarAction::ActualSize,
        },
        ToolbarOverflowItem {
            id: "tb-zlock",
            label: "锁缩放".into(),
            active: this.config.lock_zoom,
            enabled: true,
            accent: None,
            sep_before: false,
            est_w: estimate_btn_width("锁缩放"),
            action: ToolbarAction::LockZoom,
        },
    ];

    if !this.compare_active && (is_video || is_anim) {
        let playing = if is_video {
            this.active_video.as_ref().is_some_and(|v| v.is_playing())
        } else {
            this.anim_playing
        };
        let label = if playing { "暂停" } else { "播放" };
        items.push(ToolbarOverflowItem {
            id: "tb-play",
            label: label.into(),
            active: playing,
            enabled: true,
            accent: Some(if is_video {
                this.palette().badge_video
            } else {
                this.palette().accent
            }),
            sep_before: true,
            est_w: estimate_btn_width(label),
            action: ToolbarAction::TogglePlay { is_video },
        });
    }

    items.extend([
        ToolbarOverflowItem {
            id: "tb-rotl",
            label: "左转".into(),
            active: false,
            enabled: has_img && !this.compare_active,
            accent: None,
            sep_before: true,
            est_w: estimate_btn_width("左转"),
            action: ToolbarAction::RotateCcw,
        },
        ToolbarOverflowItem {
            id: "tb-rotr",
            label: "右转".into(),
            active: false,
            enabled: has_img && !this.compare_active,
            accent: None,
            sep_before: false,
            est_w: estimate_btn_width("右转"),
            action: ToolbarAction::RotateCw,
        },
        ToolbarOverflowItem {
            id: "tb-slide",
            label: "幻灯".into(),
            active: this.slideshow_active,
            enabled: this.entries.len() > 1 && !this.compare_active,
            accent: None,
            sep_before: true,
            est_w: estimate_btn_width("幻灯"),
            action: ToolbarAction::ToggleSlideshow,
        },
        ToolbarOverflowItem {
            id: "tb-save",
            label: "保存".into(),
            active: false,
            enabled: has_media && !this.compare_active,
            accent: None,
            sep_before: true,
            est_w: estimate_btn_width("保存"),
            action: ToolbarAction::SaveAs,
        },
        ToolbarOverflowItem {
            id: "tb-copy",
            label: "复制".into(),
            active: false,
            enabled: has_media && !this.compare_active,
            accent: None,
            sep_before: false,
            est_w: estimate_btn_width("复制"),
            action: ToolbarAction::CopyImage,
        },
        ToolbarOverflowItem {
            id: "tb-reveal",
            label: "定位".into(),
            active: false,
            enabled: this.current_entry().is_some(),
            accent: None,
            sep_before: false,
            est_w: estimate_btn_width("定位"),
            action: ToolbarAction::Reveal,
        },
        ToolbarOverflowItem {
            id: "tb-del",
            label: "删除".into(),
            active: false,
            enabled: this.current_entry().is_some(),
            accent: None,
            sep_before: false,
            est_w: estimate_btn_width("删除"),
            action: ToolbarAction::Delete,
        },
    ]);

    // Actual compact widths after moving utility & nav controls to 26px crisp SVG icon buttons.
    let cmp_extra = if cmp_count >= 10 {
        31.0
    } else if cmp_count > 0 {
        24.0
    } else {
        0.0
    };
    let left_w = 422.0 + cmp_extra;
    let right_w = 138.0;
    let chrome_overhead = 20.0 + 18.0 + 16.0; // padding + 2 outer seps + outer gaps
    let avail = (window_w - left_w - right_w - chrome_overhead).max(0.0);

    let total_needed: f32 = items
        .iter()
        .map(|it| it.est_w + if it.sep_before { 11.0 } else { 0.0 })
        .sum();

    if total_needed <= avail {
        return (items, Vec::new(), right_w + 18.0);
    }

    let overflow_btn_w = 50.0;
    let budget = (avail - overflow_btn_w).max(0.0);
    let mut used = 0.0;
    let mut inline_anchor_w = 0.0;
    let mut inline = Vec::new();
    let mut overflow = Vec::new();
    let mut spilling = false;

    for it in items {
        let sep_w = if !inline.is_empty() && it.sep_before {
            11.0
        } else {
            0.0
        };
        let need = sep_w + it.est_w;
        if !spilling && used + need <= budget {
            used += need;
            inline_anchor_w += if !inline.is_empty() && it.sep_before {
                13.0
            } else {
                0.0
            } + approx_pill_width(&it.label)
                + 2.0;
            inline.push(it);
        } else {
            spilling = true;
            overflow.push(it);
        }
    }

    // Approximate left edge of `tb-overflow-btn` (placed immediately after inline items).
    let left_offset = (10.0 + left_w + 13.0 + inline_anchor_w)
        .clamp(8.0, (window_w - 160.0).max(8.0));

    (inline, overflow, left_offset)
}

fn render_toolbar(
    this: &LumeView,
    p: Palette,
    liquid_glass: bool,
    inline_items: Vec<ToolbarOverflowItem>,
    has_overflow: bool,
    overflow_has_active: bool,
    overflow_count: usize,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let has_media = this.displayed_image().is_some();
    let cmp_count = this.compare_selection.len();
    let cmp_label = if cmp_count > 0 {
        format!("对比 ({cmp_count})")
    } else {
        "对比".to_string()
    };

    let left_group = div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .child(glass_pill_btn_icon(
            "tb-open",
            icons::IMAGE_FILE,
            icons::IconMotion::PopUp,
            "打开",
            false,
            true,
            p,
            p.accent,
            this,
            cx,
            |t, w, cx| t.open_file_dialog(w, cx),
        ))
        .child(glass_pill_btn_icon(
            "tb-dir",
            icons::FOLDER_OPEN,
            icons::IconMotion::NudgeRight,
            "目录",
            false,
            true,
            p,
            p.accent,
            this,
            cx,
            |t, w, cx| t.open_folder_dialog(w, cx),
        ))
        .child(glass_pill_btn(
            "tb-multi",
            "多选",
            false,
            true,
            p,
            liquid_glass,
            cx.listener(|t, _, w, cx| t.open_multiple_files_dialog(w, cx)),
        ))
        .child(sep(p))
        .child(glass_icon_btn(
            "tb-prev",
            icons::CHEVRON_LEFT,
            icons::IconMotion::NudgeLeft,
            15.0,
            "上一张 (← / A)",
            false,
            !this.entries.is_empty(),
            p,
            p.accent,
            this,
            cx,
            |t, w, cx| t.navigate(-1, w, cx),
        ))
        .child(glass_icon_btn(
            "tb-next",
            icons::CHEVRON_RIGHT,
            icons::IconMotion::NudgeRight,
            15.0,
            "下一张 (→ / D)",
            false,
            !this.entries.is_empty(),
            p,
            p.accent,
            this,
            cx,
            |t, w, cx| t.navigate(1, w, cx),
        ))
        .child(sep(p))
        .child(glass_icon_btn(
            "tb-zout",
            icons::ZOOM_OUT,
            icons::IconMotion::PopDown,
            14.0,
            "缩小 (−)",
            false,
            has_media && !this.compare_active,
            p,
            p.accent,
            this,
            cx,
            |t, _, cx| t.zoom_by(1.0 / 1.25, None, cx),
        ))
        .child(glass_pill_btn(
            "tb-fit",
            "适应",
            !this.compare_active && this.viewport.mode == ZoomMode::AutoFit,
            has_media && !this.compare_active,
            p,
            liquid_glass,
            cx.listener(|t, _, _, cx| t.set_zoom_mode(ZoomMode::AutoFit, cx)),
        ))
        .child(glass_icon_btn(
            "tb-zin",
            icons::ZOOM_IN,
            icons::IconMotion::PopUp,
            14.0,
            "放大 (+)",
            false,
            has_media && !this.compare_active,
            p,
            p.accent,
            this,
            cx,
            |t, _, cx| t.zoom_by(1.25, None, cx),
        ))
        .child(sep(p))
        .child(glass_pill_btn_icon(
            "tb-compare",
            icons::COMPARE_SPLIT,
            icons::IconMotion::PopUp,
            cmp_label,
            this.compare_active,
            true,
            p,
            p.badge_compare,
            this,
            cx,
            |t, w, cx| t.toggle_compare_mode(w, cx),
        ));

    // Priority+ center group: items that don't fit cleanly collapse into the `»` overflow dropdown.
    let mut center_group = div()
        .id("tb-center-group")
        .flex_1()
        .min_w_0()
        .h(px(32.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .overflow_hidden();

    for (idx, it) in inline_items.into_iter().enumerate() {
        if idx > 0 && it.sep_before {
            center_group = center_group.child(sep(p));
        }
        let action = it.action;
        let accent = it.accent.unwrap_or(p.accent);
        center_group = center_group.child(glass_pill_btn_accent(
            it.id,
            it.label,
            it.active,
            it.enabled,
            p,
            accent,
            liquid_glass,
            cx.listener(move |t, _, w, cx| action.run(t, w, cx)),
        ));
    }

    if has_overflow {
        let ov_active = this.show_toolbar_overflow || overflow_has_active;
        let ov_icon = if this.show_toolbar_overflow {
            icons::CHEVRON_UP
        } else {
            icons::CHEVRONS_RIGHT
        };
        let fg = if ov_active { p.accent } else { p.text };
        let bg = if ov_active {
            Rgba {
                r: p.accent.r,
                g: p.accent.g,
                b: p.accent.b,
                a: 0.16,
            }
        } else {
            rgba(0x00000000)
        };
        let hover_bg = if ov_active {
            Rgba {
                r: p.accent.r,
                g: p.accent.g,
                b: p.accent.b,
                a: 0.25,
            }
        } else {
            p.surface_hover
        };
        center_group = center_group.child(
            div()
                .id("tb-overflow-btn")
                .flex_none()
                .h(px(26.0))
                .px(px(6.0))
                .rounded(px(6.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .bg(bg)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .cursor_pointer()
                .tooltip(icons::build_tooltip(
                    "更多操作",
                    p.panel_bg,
                    p.border,
                    p.text,
                ))
                .hover(move |s| s.bg(hover_bg))
                .on_hover(cx.listener(|t, hovered, w, cx| {
                    if *hovered {
                        t.trigger_icon_anim("tb-overflow-btn", w, cx);
                    }
                }))
                .on_click(cx.listener(|t, _, _, cx| t.toggle_toolbar_overflow(cx)))
                .child(icons::icon_animated(
                    ov_icon,
                    13.0,
                    fg,
                    if this.show_toolbar_overflow {
                        icons::IconMotion::NudgeUp
                    } else {
                        icons::IconMotion::NudgeRight
                    },
                    this.icon_anim_progress("tb-overflow-btn"),
                ))
                .when(!this.show_toolbar_overflow, |el| {
                    el.child(format!("{overflow_count}"))
                }),
        );
    }

    let (theme_icon, theme_motion) = match this.config.theme {
        ThemeMode::Light => (icons::SUN, icons::IconMotion::SunPulse),
        ThemeMode::Dark | ThemeMode::Oled => (icons::MOON, icons::IconMotion::Rock),
    };
    let theme_tip = match this.config.theme {
        ThemeMode::Dark => "切换主题（当前：深色）",
        ThemeMode::Oled => "切换主题（当前：纯黑）",
        ThemeMode::Light => "切换主题（当前：浅色）",
    };

    let right_group = div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .child(glass_icon_btn(
            "tb-gal",
            icons::GALLERY,
            icons::IconMotion::NudgeUp,
            15.0,
            "缩略图条 (T)",
            this.config.show_gallery,
            true,
            p,
            p.accent,
            this,
            cx,
            |t, _, cx| t.toggle_gallery(cx),
        ))
        .child(glass_icon_btn(
            "tb-info",
            icons::INFO,
            icons::IconMotion::NudgeUp,
            15.0,
            "信息面板 (I)",
            this.config.show_inspector,
            !this.compare_active,
            p,
            p.accent,
            this,
            cx,
            |t, _, cx| t.toggle_inspector(cx),
        ))
        .child(glass_icon_btn(
            "tb-settings",
            icons::SETTINGS,
            icons::IconMotion::SpinGear,
            15.0,
            "设置",
            this.show_settings,
            true,
            p,
            p.accent,
            this,
            cx,
            |t, _, cx| t.toggle_settings(cx),
        ))
        .child(glass_icon_btn(
            "tb-theme",
            theme_icon,
            theme_motion,
            15.0,
            theme_tip,
            false,
            true,
            p,
            p.accent,
            this,
            cx,
            |t, _, cx| t.cycle_theme(cx),
        ))
        .child(glass_icon_btn(
            "tb-help",
            icons::HELP,
            icons::IconMotion::Rock,
            15.0,
            "快捷键一览 (F1 / ?)",
            this.show_help,
            true,
            p,
            p.accent,
            this,
            cx,
            |t, _, cx| {
                t.show_help = !t.show_help;
                if t.show_help {
                    t.show_settings = false;
                    t.show_toolbar_overflow = false;
                    t.show_filter_overflow = false;
                    t.show_sort_menu = false;
                    t.show_video_enhance_menu = false;
                }
                cx.notify();
            },
        ));

    div()
        .id("toolbar-wrap")
        .h(px(40.0))
        .w_full()
        .flex_none()
        .px(px(10.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .bg(p.chrome_bg)
        .border_b_1()
        .border_color(p.border)
        .overflow_hidden()
        .child(left_group)
        .child(sep(p))
        .child(center_group)
        .child(sep(p))
        .child(right_group)
}

fn render_toolbar_overflow_menu(
    items: Vec<ToolbarOverflowItem>,
    left_offset: f32,
    win_h: f32,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let mut rows = Vec::with_capacity(items.len());
    for (idx, it) in items.into_iter().enumerate() {
        if idx > 0 && it.sep_before {
            rows.push(
                div()
                    .h(px(1.0))
                    .my(px(3.0))
                    .mx(px(4.0))
                    .bg(p.border)
                    .into_any_element(),
            );
        }
        let action = it.action;
        let accent = it.accent.unwrap_or(p.accent);
        let enabled = it.enabled;
        let active = it.active;
        let label = if active {
            format!("✓ {}", it.label)
        } else {
            format!("   {}", it.label)
        };
        rows.push(
            div()
                .id(ElementId::named_usize("tb-ov-item", idx))
                .h(px(28.0))
                .w_full()
                .px(px(10.0))
                .rounded(px(5.0))
                .flex()
                .flex_row()
                .items_center()
                .text_xs()
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if !enabled {
                    p.text_dim
                } else if active {
                    accent
                } else {
                    p.text
                })
                .bg(if active {
                    p.surface_active
                } else {
                    rgba(0x00000000)
                })
                .when(enabled, {
                    let view = cx.entity().clone();
                    move |el| {
                        el.cursor_pointer()
                            .hover(move |s| {
                                s.bg(if active {
                                    p.surface_active
                                } else {
                                    p.surface_hover
                                })
                            })
                            .on_click(move |_, w, cx| {
                                cx.stop_propagation();
                                view.update(cx, |t, cx| {
                                    t.show_toolbar_overflow = false;
                                    action.run(t, w, cx);
                                    cx.notify();
                                });
                            })
                    }
                })
                .child(label)
                .into_any_element(),
        );
    }

    div()
        .id("tb-overflow-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_click(cx.listener(|t, _, _, cx| {
            cx.stop_propagation();
            t.show_toolbar_overflow = false;
            cx.notify();
        }))
        .child(
            div()
                .id("tb-overflow-card")
                .absolute()
                .top(px(76.0))
                .left(px(left_offset))
                .w(px(148.0))
                .max_h(px((win_h - 92.0).max(120.0)))
                .overflow_y_scroll()
                .p(px(6.0))
                .rounded(px(8.0))
                .bg(p.panel_bg)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(1.0))
                .occlude()
                .on_click(|_, _, cx| cx.stop_propagation())
                .children(rows),
        )
}

fn render_viewport_canvas(
    this: &mut LumeView,
    compact_mode: bool,
    upgrading_bottom: f32,
    diag_quality_note: Option<String>,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let displayed = this.displayed_canvas_image();
    let has_displayed = displayed.is_some();
    let displayed_is_preview = displayed.as_ref().is_some_and(|(_, _, _, p)| *p);
    let frame_idx = this.current_frame;
    let grayscale = this.grayscale;
    let is_video = this.is_active_video();
    let is_mpv = this.is_active_mpv();
    let has_alpha = !is_video
        && !displayed_is_preview
        && this
            .active_image
            .as_ref()
            .is_some_and(|i| i.meta.has_alpha);
    let checker_mode = this.config.checker;
    let mut viewport = this.viewport;
    if displayed_is_preview && matches!(viewport.mode, ZoomMode::ActualSize | ZoomMode::Manual) {
        viewport.mode = ZoomMode::FitWindow;
    }
    let device_scale = this.device_scale;
    let padding = this.canvas_padding();
    let loading = (this.loading_active && this.loading_badge_visible)
        || (is_video
            && !is_mpv
            && this.active_video.is_some()
            && !has_displayed
            && this.video_error.is_none());
    let upgrading_full = this.is_upgrading_active_full_res();
    let img_err = this.load_error.clone();
    let vid_err = this.video_error.clone();
    let show_edge_nav = !compact_mode
        && !is_mpv
        && this.entries.len() > 1
        && !this.dragging
        && !this.color_picker_active;
    let cursor = if this.color_picker_active {
        CursorStyle::Crosshair
    } else if this.dragging {
        CursorStyle::ClosedHand
    } else if matches!(this.viewport.mode, ZoomMode::AutoFit | ZoomMode::FitWindow) {
        CursorStyle::Arrow
    } else {
        CursorStyle::OpenHand
    };
    let displayed_dims = displayed.as_ref().map(|(_, w, h, _)| (*w, *h));
    let entity = cx.entity().clone();
    let loading_text = if is_video {
        "正在启动视频解码…"
    } else {
        "正在高速解码…"
    };

    div()
        .id("viewer-canvas-wrap")
        .size_full()
        .relative()
        .overflow_hidden()
        .cursor(cursor)
        .on_mouse_down(MouseButton::Left, cx.listener(LumeView::handle_canvas_mouse_down))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|t, e: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                t.open_context_menu((f32::from(e.position.x), f32::from(e.position.y)), cx);
            }),
        )
        .on_mouse_move(cx.listener(LumeView::handle_canvas_mouse_move))
        .on_mouse_up(MouseButton::Left, cx.listener(LumeView::handle_canvas_mouse_up))
        .on_scroll(cx.listener(LumeView::handle_canvas_scroll))
        .child(
            canvas(
                move |bounds, window, cx| {
                    entity.update(cx, |this, cx| {
                        let new_size =
                            (f32::from(bounds.size.width), f32::from(bounds.size.height));
                        let new_rect = displayed_dims.map(|(w, h)| {
                            viewport.compute_rect(
                                new_size.0,
                                new_size.1,
                                w,
                                h,
                                device_scale,
                                padding,
                            )
                        });
                        if this.viewport_origin != bounds.origin {
                            this.viewport_origin = bounds.origin;
                        }
                        if this.viewport_size != new_size {
                            this.viewport_size = new_size;
                        }
                        if let Some(rect) = new_rect {
                            this.last_rect = rect;
                        }
                        this.maybe_upgrade_active_to_full_res(window, cx);
                        if this.is_active_mpv() {
                            let show_bar = !this.compare_active && this.active_video.is_some();
                            this.sync_active_mpv_bounds(compact_mode, show_bar);
                        }
                    });
                    bounds
                },
                move |bounds, _state, window, _cx| {
                    let Some((render_img, img_w, img_h, _is_preview)) = displayed else {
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

                    // Paint 2-quad GPU checkerboard only inside the visible region of transparent images.
                    let vis = bounds.intersect(&image_bounds);
                    if vis.size.width > Pixels::ZERO && vis.size.height > Pixels::ZERO {
                        if has_alpha && checker_mode != CheckerMode::None {
                            paint_checkerboard_gpu(
                                vis,
                                p.checker_a,
                                p.checker_b,
                                Corners::default(),
                                device_scale,
                                window,
                            );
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
                        window.paint_quad(outline(
                            vis,
                            p.glass_border_outer,
                            BorderStyle::Solid,
                        ));
                    }
                },
            )
            .size_full(),
        )
        .when(!is_video && !this.compare_active && this.diag.is_any(), |el| {
            let mut tags: Vec<&'static str> = Vec::new();
            if this.diag.exposure_warning {
                tags.push("曝光预警");
            }
            if this.diag.focus_peaking {
                tags.push("对焦峰值");
            }
            if this.diag.shadow_boost {
                tags.push("暗部提亮");
            }
            let summary = diag_quality_note
                .as_deref()
                .unwrap_or("曝光与锐度看起来正常");
            let text = format!("{} · {}", tags.join(" / "), summary);
            el.child(
                div()
                    .absolute()
                    .top(px(12.0))
                    .left(px(16.0))
                    .child(
                        glass_panel_surface(div(), p, liquid_glass, 999.0, false, true)
                            .relative()
                            .px(px(11.0))
                            .py(px(5.0))
                            .text_xs()
                            .text_color(p.text)
                            .child(glass_highlight_strip(p, liquid_glass))
                            .child(text),
                    ),
            )
        })
        .when(loading && !has_displayed, |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        glass_panel_surface(div(), p, liquid_glass, 999.0, false, true)
                            .relative()
                            .px(px(16.0))
                            .py(px(8.0))
                            .text_xs()
                            .text_color(p.text_muted)
                            .child(glass_highlight_strip(p, liquid_glass))
                            .child(loading_text),
                    ),
            )
        })
        .when(upgrading_full, |el| {
            el.child(
                div()
                    .absolute()
                    .right(px(14.0))
                    .bottom(px(upgrading_bottom))
                    .child(
                        glass_panel_surface(div(), p, liquid_glass, 999.0, false, true)
                            .relative()
                            .px(px(10.0))
                            .py(px(4.0))
                            .text_size(px(11.0))
                            .text_color(p.text_muted)
                            .child(glass_highlight_strip(p, liquid_glass))
                            .child("原图细节加载中…"),
                    ),
            )
        })
        .when_some(vid_err, |el, msg| {
            let missing_engine = {
                let lower = msg.to_ascii_lowercase();
                lower.contains("ffmpeg") || lower.contains("libmpv") || msg.contains("未找到视频引擎")
            };
            let direct_install = if missing_engine {
                if this.mpv_dll_path.is_none() {
                    Some(ComponentKind::Mpv)
                } else if this.video_tools.is_none() {
                    Some(ComponentKind::Ffmpeg)
                } else {
                    None
                }
            } else {
                None
            };
            let transfer_busy = this.active_transfer_label.is_some();
            let direct_btn_label = match direct_install {
                Some(ComponentKind::Mpv) => {
                    if this.active_transfer_component == Some(ComponentKind::Mpv) {
                        "正在安装 libmpv…"
                    } else {
                        "一键安装 libmpv（~29 MB）"
                    }
                }
                Some(ComponentKind::Ffmpeg) => {
                    if this.active_transfer_component == Some(ComponentKind::Ffmpeg) {
                        "正在安装 FFmpeg…"
                    } else {
                        "一键安装 FFmpeg（~82 MB）"
                    }
                }
                None => "",
            };
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(20.0))
                    .child(
                        glass_panel_surface(div(), p, liquid_glass, 16.0, false, true)
                            .relative()
                            .max_w(px(500.0))
                            .p(px(22.0))
                            .border_color(if missing_engine {
                                p.warning
                            } else {
                                p.danger_hover
                            })
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(glass_highlight_strip(p, liquid_glass))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .h(px(18.0))
                                            .rounded(px(999.0))
                                            .bg(p.badge_video)
                                            .flex()
                                            .items_center()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(badge_fg(p.badge_video))
                                            .child("VID"),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if missing_engine {
                                                p.warning
                                            } else {
                                                p.danger_hover
                                            })
                                            .child(if missing_engine {
                                                "未检测到视频播放组件"
                                            } else {
                                                "视频加载失败"
                                            }),
                                    ),
                            )
                            .child(div().text_xs().text_color(p.text_muted).child(msg))
                            .when_some(
                                direct_install.and_then(|kind| {
                                    render_component_inline_progress(this, kind, p)
                                }),
                                |el, bar| el.child(div().rounded(px(8.0)).overflow_hidden().child(bar)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap(px(8.0))
                                    .pt(px(4.0))
                                    .when_some(direct_install, |el, kind| {
                                        el.child(
                                            div()
                                                .id("vid-err-install-direct")
                                                .h(px(28.0))
                                                .px(px(12.0))
                                                .rounded(px(6.0))
                                                .bg(if transfer_busy { p.surface } else { p.accent })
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
                                                    b.cursor_pointer().on_click(cx.listener(
                                                        move |t, _, w, cx| {
                                                            t.start_component_install(kind, w, cx);
                                                        },
                                                    ))
                                                })
                                                .child(direct_btn_label),
                                        )
                                    })
                                    .when(missing_engine, |el| {
                                        el.child(glass_pill_btn(
                                            "vid-err-install",
                                            "前往设置安装组件",
                                            false,
                                            true,
                                            p,
                                            liquid_glass,
                                            cx.listener(|t, _, _, cx| {
                                                t.open_settings_tab(
                                                    SettingsTab::VideoComponents,
                                                    cx,
                                                );
                                            }),
                                        ))
                                    })
                                    .child(glass_pill_btn(
                                        "vid-err-open",
                                        "打开其他文件",
                                        false,
                                        true,
                                        p,
                                        liquid_glass,
                                        cx.listener(|t, _, w, cx| t.open_file_dialog(w, cx)),
                                    ))
                                    .child(glass_pill_btn(
                                        "vid-err-next",
                                        "下一项 ›",
                                        false,
                                        this.entries.len() > 1,
                                        p,
                                        liquid_glass,
                                        cx.listener(|t, _, w, cx| t.navigate(1, w, cx)),
                                    )),
                            ),
                    ),
            )
        })
        .when_some(img_err.filter(|_| !is_video), |el, msg| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(20.0))
                    .child(
                        glass_panel_surface(div(), p, liquid_glass, 14.0, false, true)
                            .relative()
                            .max_w(px(460.0))
                            .p(px(20.0))
                            .border_color(p.danger_hover)
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(glass_highlight_strip(p, liquid_glass))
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
        // Desktop subtle edge hover arrows (‹ / ›) for effortless one-handed mouse navigation.
        .when(show_edge_nav, |el| {
            let prev_prog = this.icon_anim_progress("canvas-edge-prev");
            let next_prog = this.icon_anim_progress("canvas-edge-next");
            el.child(
                div()
                    .id("canvas-edge-prev")
                    .group("edge-prev")
                    .absolute()
                    .left_0()
                    .top(px(64.0))
                    .bottom(px(64.0))
                    .w(px(52.0))
                    .flex()
                    .items_center()
                    .justify_start()
                    .pl(px(8.0))
                    .cursor_pointer()
                    .occlude()
                    .on_hover(cx.listener(|t, hovered, w, cx| {
                        if *hovered {
                            t.trigger_icon_anim("canvas-edge-prev", w, cx);
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|t, e: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            t.open_context_menu(
                                (f32::from(e.position.x), f32::from(e.position.y)),
                                cx,
                            );
                        }),
                    )
                    .on_click(cx.listener(|t, _, w, cx| {
                        cx.stop_propagation();
                        t.navigate(-1, w, cx);
                    }))
                    .child(
                        div()
                            .w(px(34.0))
                            .h(px(56.0))
                            .rounded(px(10.0))
                            .bg(rgba(0x0f172ac8))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(0.0)
                            .group_hover("edge-prev", |s| s.opacity(1.0))
                            .child(icons::icon_animated(
                                icons::CHEVRON_LEFT,
                                18.0,
                                rgb(0xffffff),
                                icons::IconMotion::NudgeLeft,
                                prev_prog,
                            )),
                    ),
            )
            .child(
                div()
                    .id("canvas-edge-next")
                    .group("edge-next")
                    .absolute()
                    .right_0()
                    .top(px(64.0))
                    .bottom(px(64.0))
                    .w(px(52.0))
                    .flex()
                    .items_center()
                    .justify_end()
                    .pr(px(8.0))
                    .cursor_pointer()
                    .occlude()
                    .on_hover(cx.listener(|t, hovered, w, cx| {
                        if *hovered {
                            t.trigger_icon_anim("canvas-edge-next", w, cx);
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|t, e: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            t.open_context_menu(
                                (f32::from(e.position.x), f32::from(e.position.y)),
                                cx,
                            );
                        }),
                    )
                    .on_click(cx.listener(|t, _, w, cx| {
                        cx.stop_propagation();
                        t.navigate(1, w, cx);
                    }))
                    .child(
                        div()
                            .w(px(34.0))
                            .h(px(56.0))
                            .rounded(px(10.0))
                            .bg(rgba(0x0f172ac8))
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(0.0)
                            .group_hover("edge-next", |s| s.opacity(1.0))
                            .child(icons::icon_animated(
                                icons::CHEVRON_RIGHT,
                                18.0,
                                rgb(0xffffff),
                                icons::IconMotion::NudgeRight,
                                next_prog,
                            )),
                    ),
            )
        })
}

/// Minimal-mode bottom floating pill for static images:
/// On desktop it stays unmounted (`0` canvas obstruction) until the cursor enters the bottom
/// `80 px` band, stays locked visible while hovering the pill, and hides smoothly on exit;
/// on narrow touch/phone RDP windows (`compact_mode`) it stays always accessible.
fn render_minimal_image_bar(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let can_nav = this.entries.len() > 1;
    let is_actual = matches!(this.viewport.mode, ZoomMode::ActualSize);
    let zoom_label = if matches!(this.viewport.mode, ZoomMode::AutoFit | ZoomMode::FitWindow) {
        "适应".to_string()
    } else {
        format!("{}%", (this.last_rect.4 * 100.0).round().max(1.0) as u32)
    };

    fn mini_icon_btn(
        id: &'static str,
        ico: &'static [u8],
        motion: icons::IconMotion,
        tip: &'static str,
        p: Palette,
        this: &LumeView,
        cx: &mut Context<LumeView>,
        on_click: impl Fn(&mut LumeView, &mut Window, &mut Context<LumeView>) + 'static,
    ) -> impl IntoElement {
        let prog = this.icon_anim_progress(id);
        div()
            .id(id)
            .w(px(28.0))
            .h(px(28.0))
            .rounded(px(999.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .tooltip(icons::build_tooltip(tip, p.panel_bg, p.border, p.text))
            .hover(move |s| s.bg(p.surface_hover))
            .on_hover(cx.listener(move |t, hovered, w, cx| {
                if *hovered {
                    t.trigger_icon_anim(id, w, cx);
                }
            }))
            .on_click(cx.listener(move |t, _, w, cx| {
                cx.stop_propagation();
                on_click(t, w, cx);
            }))
            .child(icons::icon_animated(ico, 14.0, p.text, motion, prog))
    }

    let pill = div()
        .id("minimal-image-pill")
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(999.0))
        .bg(p.panel_bg)
        .border_1()
        .border_color(p.border)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .occlude()
        .on_hover(cx.listener(|t, hovered, _, cx| t.handle_minimal_pill_hover(*hovered, cx)))
        .on_mouse_move(cx.listener(|t, _, _, _| t.handle_minimal_pill_mouse_move()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(can_nav, |el| {
            el.child(mini_icon_btn(
                "min-prev",
                icons::CHEVRON_LEFT,
                icons::IconMotion::NudgeLeft,
                "上一张 (←)",
                p,
                this,
                cx,
                |t, w, cx| t.navigate(-1, w, cx),
            ))
            .child(mini_icon_btn(
                "min-next",
                icons::CHEVRON_RIGHT,
                icons::IconMotion::NudgeRight,
                "下一张 (→)",
                p,
                this,
                cx,
                |t, w, cx| t.navigate(1, w, cx),
            ))
            .child(div().w(px(1.0)).h(px(14.0)).mx(px(3.0)).bg(p.border))
        })
        .child(mini_icon_btn(
            "min-zoom-out",
            icons::ZOOM_OUT,
            icons::IconMotion::PopDown,
            "缩小 (-)",
            p,
            this,
            cx,
            |t, _, cx| t.zoom_by(1.0 / 1.25, None, cx),
        ))
        .child(
            div()
                .id("min-zoom-fit")
                .h(px(28.0))
                .min_w(px(46.0))
                .px(px(8.0))
                .rounded(px(999.0))
                .bg(if is_actual {
                    p.surface_active
                } else {
                    rgba(0x00000000)
                })
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(if is_actual { p.accent } else { p.text })
                .cursor_pointer()
                .tooltip(icons::build_tooltip(
                    "切换 适应 / 1:1 原始像素",
                    p.panel_bg,
                    p.border,
                    p.text,
                ))
                .hover(move |s| s.bg(p.surface_hover))
                .on_click(cx.listener(|t, _, _, cx| {
                    cx.stop_propagation();
                    t.toggle_fit_actual(None, cx);
                }))
                .child(zoom_label),
        )
        .child(mini_icon_btn(
            "min-zoom-in",
            icons::ZOOM_IN,
            icons::IconMotion::PopUp,
            "放大 (+)",
            p,
            this,
            cx,
            |t, _, cx| t.zoom_by(1.25, None, cx),
        ))
        .child(div().w(px(1.0)).h(px(14.0)).mx(px(3.0)).bg(p.border))
        .child(
            div()
                .id("min-open-enhanced")
                .h(px(28.0))
                .px(px(10.0))
                .rounded(px(999.0))
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text_muted)
                .cursor_pointer()
                .tooltip(icons::build_tooltip(
                    "切换到专业模式 (E)",
                    p.panel_bg,
                    p.border,
                    p.text,
                ))
                .hover(move |s| s.bg(p.surface_active).text_color(p.accent))
                .on_click(cx.listener(|t, _, w, cx| {
                    cx.stop_propagation();
                    t.set_minimal_mode(false, w, cx);
                }))
                .child("专业"),
        );

    div()
        .absolute()
        .bottom(px(12.0))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(pill)
}

/// Floating bottom one-thumb quick control bar shown on narrow/portrait phone Remote Desktop windows.
fn render_compact_touch_bar(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let is_fav = this
        .current_entry()
        .is_some_and(|e| this.is_favorite_entry(e));
    let is_actual = matches!(this.viewport.mode, ZoomMode::ActualSize);
    let can_nav = this.entries.len() > 1;
    let is_video = this.is_active_video();

    let touch_btn = |id: &'static str,
                     label: &'static str,
                     active: bool,
                     active_bg: Rgba,
                     active_fg: Rgba,
                     on_click: Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static>| {
        div()
            .id(id)
            .h(px(34.0))
            .min_w(px(38.0))
            .px(px(10.0))
            .rounded(px(999.0))
            .bg(if active { active_bg } else { p.surface })
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if active { active_fg } else { p.text })
            .cursor_pointer()
            .occlude()
            .hover(move |s| {
                if active {
                    s.bg(active_bg)
                } else {
                    s.bg(p.surface_hover)
                }
            })
            .on_click(move |e, w, cx| {
                cx.stop_propagation();
                on_click(e, w, cx);
            })
            .child(label)
    };

    div()
        .absolute()
        .bottom(px(12.0))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .id("compact-touch-pill")
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(999.0))
                .bg(p.panel_bg)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .when(can_nav, |el| {
                    el.child(touch_btn(
                        "ctb-prev",
                        "‹",
                        false,
                        p.accent,
                        p.accent_text,
                        Box::new(cx.listener(|t, _, w, cx| t.navigate(-1, w, cx))),
                    ))
                })
                .child(touch_btn(
                    "ctb-fav",
                    if is_fav { "★ 已藏" } else { "☆ 收藏" },
                    is_fav,
                    rgb(0xf59e0b),
                    rgb(0x111827),
                    Box::new(cx.listener(|t, _, w, cx| t.toggle_favorite_current(w, cx))),
                ))
                .child(touch_btn(
                    "ctb-zoom",
                    if is_actual { "适应" } else { "1:1" },
                    is_actual,
                    p.surface_active,
                    p.accent,
                    Box::new(cx.listener(|t, _, _, cx| t.toggle_fit_actual(None, cx))),
                ))
                .when(!is_video, |el| {
                    el.child(touch_btn(
                        "ctb-rot",
                        "↻",
                        false,
                        p.surface_active,
                        p.accent,
                        Box::new(cx.listener(|t, _, w, cx| t.rotate_cw(w, cx))),
                    ))
                })
                .child(touch_btn(
                    "ctb-arch",
                    "归档",
                    this.show_quick_archive,
                    p.surface_active,
                    p.accent,
                    Box::new(cx.listener(|t, _, _, cx| t.toggle_quick_archive(cx))),
                ))
                .when(can_nav, |el| {
                    el.child(touch_btn(
                        "ctb-next",
                        "›",
                        false,
                        p.accent,
                        p.accent_text,
                        Box::new(cx.listener(|t, _, w, cx| t.navigate(1, w, cx))),
                    ))
                }),
        )
}

fn render_video_controls(
    this: &LumeView,
    compact_mode: bool,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let Some(player) = &this.active_video else {
        return div().into_any_element();
    };
    let meta = player.meta();
    let pos_secs = player.position().as_secs_f64();
    let dur_secs = player.duration().as_secs_f64();
    let ratio = if dur_secs > 0.0 {
        (pos_secs / dur_secs).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let is_playing = player.is_playing() && !player.is_ended();
    let time_text = format_compare_time(pos_secs, dur_secs);
    let speed_text = format_speed_label(this.video_speed);
    let looping = this.config.video_loop;
    let has_audio = meta.has_audio;
    let supports_audio = player.supports_audio();
    let muted = player.is_muted();
    let volume = this.config.video_volume;
    let hdr_badge = meta.hdr_transfer.badge();
    let engine_tag = if player.is_mpv() { "mpv" } else { "FF" };
    let enhance_badge = if player.is_mpv() {
        format_enhance_badge(
            this.config.video_sr_mode,
            this.config.video_rtx_hdr,
            this.config.video_interp_mode,
        )
    } else {
        None
    };
    let enhance_label = match &enhance_badge {
        Some(tag) if compact_mode => tag.clone(),
        Some(tag) => format!("增强 · {tag}"),
        None => "增强".to_string(),
    };
    let enhance_open = this.show_video_enhance_menu && player.is_mpv();
    let audio_label = if !has_audio {
        "无音轨".to_string()
    } else if !supports_audio {
        "静音 (FF)".to_string()
    } else if muted {
        "静音".to_string()
    } else {
        format!("音量 {volume}%")
    };

    div()
        .absolute()
        .bottom(px(12.0))
        .left(px(if compact_mode { 8.0 } else { 16.0 }))
        .right(px(if compact_mode { 8.0 } else { 16.0 }))
        .flex()
        .justify_center()
        .child(if compact_mode {
            // Compact/phone RDP two-row layout so every core control stays reachable at 360px.
            let compact_audio = if !has_audio {
                "无音轨".to_string()
            } else if !supports_audio || muted {
                "静音".to_string()
            } else {
                format!("{volume}%")
            };
            glass_bar_surface(div(), p, liquid_glass, 14.0, false, true)
                .id("video-control-pill")
                .relative()
                .w_full()
                .max_w(px(520.0))
                .px(px(8.0))
                .py(px(6.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(glass_highlight_strip(p, liquid_glass))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(render_scrubber_track(
                            "vc-scrubber",
                            ratio,
                            p,
                            p.badge_video,
                            cx.listener(|t, r: &f32, w, cx| t.video_seek_ratio(*r, w, cx)),
                        ))
                        .child(
                            div()
                                .flex_none()
                                .min_w(px(64.0))
                                .text_right()
                                .text_xs()
                                .text_color(p.text_muted)
                                .child(time_text),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(2.0))
                                .child(glass_icon_btn(
                                    "vc-prev",
                                    icons::STEP_PREV,
                                    icons::IconMotion::NudgeLeft,
                                    14.0,
                                    "上一帧 ([)",
                                    false,
                                    true,
                                    p,
                                    p.badge_video,
                                    this,
                                    cx,
                                    |t, w, cx| t.video_step_frame(-1, w, cx),
                                ))
                                .child(glass_icon_btn(
                                    "vc-play",
                                    if is_playing { icons::PAUSE } else { icons::PLAY },
                                    if is_playing {
                                        icons::IconMotion::PopDown
                                    } else {
                                        icons::IconMotion::NudgeRight
                                    },
                                    14.0,
                                    if is_playing {
                                        "暂停 (Space)"
                                    } else {
                                        "播放 (Space)"
                                    },
                                    is_playing,
                                    true,
                                    p,
                                    p.badge_video,
                                    this,
                                    cx,
                                    |t, w, cx| t.video_toggle_play(w, cx),
                                ))
                                .child(glass_icon_btn(
                                    "vc-next",
                                    icons::STEP_NEXT,
                                    icons::IconMotion::NudgeRight,
                                    14.0,
                                    "下一帧 (])",
                                    false,
                                    true,
                                    p,
                                    p.badge_video,
                                    this,
                                    cx,
                                    |t, w, cx| t.video_step_frame(1, w, cx),
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .id("vc-speed")
                                        .flex_none()
                                        .h(px(26.0))
                                        .px(px(6.0))
                                        .rounded(px(6.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.text)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(p.surface_hover))
                                        .on_click(
                                            cx.listener(|t, _, _, cx| t.video_cycle_speed(cx)),
                                        )
                                        .child(speed_text),
                                )
                                .child(glass_pill_btn_accent(
                                    "vc-loop",
                                    "循环",
                                    looping,
                                    true,
                                    p,
                                    p.badge_video,
                                    liquid_glass,
                                    cx.listener(|t, _, w, cx| t.video_toggle_loop(w, cx)),
                                ))
                                .child(glass_pill_btn_accent(
                                    "vc-audio",
                                    compact_audio,
                                    supports_audio && has_audio && !muted,
                                    true,
                                    p,
                                    if supports_audio && has_audio && !muted {
                                        p.accent
                                    } else if has_audio {
                                        p.warning
                                    } else {
                                        p.text_dim
                                    },
                                    liquid_glass,
                                    cx.listener(|t, _, _, cx| t.video_toggle_muted_hint(cx)),
                                ))
                                .when(player.is_mpv(), |el| {
                                    el.child(glass_pill_btn_accent(
                                        "vc-enhance",
                                        enhance_label,
                                        enhance_open || enhance_badge.is_some(),
                                        true,
                                        p,
                                        if enhance_badge.is_some() {
                                            p.accent
                                        } else {
                                            p.badge_video
                                        },
                                        liquid_glass,
                                        cx.listener(|t, _, _, cx| t.toggle_video_enhance_menu(cx)),
                                    ))
                                })
                                .when(!player.is_mpv(), |el| {
                                    let need_mpv = this.mpv_dll_path.is_none();
                                    el.child(glass_pill_btn_accent(
                                        "vc-get-mpv",
                                        if need_mpv { "安装 mpv" } else { "视频引擎" },
                                        need_mpv,
                                        true,
                                        p,
                                        if need_mpv { p.warning } else { p.text_muted },
                                        liquid_glass,
                                        cx.listener(|t, _, _, cx| {
                                            t.open_settings_tab(SettingsTab::VideoComponents, cx);
                                        }),
                                    ))
                                }),
                        ),
                )
        } else {
            glass_bar_surface(div(), p, liquid_glass, 999.0, false, true)
                .id("video-control-pill")
                .relative()
                .max_w(px(960.0))
                .w_full()
                .h(px(46.0))
                .px(px(12.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(glass_highlight_strip(p, liquid_glass))
                .child(glass_icon_btn(
                    "vc-prev",
                    icons::STEP_PREV,
                    icons::IconMotion::NudgeLeft,
                    14.0,
                    "上一帧 ([)",
                    false,
                    true,
                    p,
                    p.badge_video,
                    this,
                    cx,
                    |t, w, cx| t.video_step_frame(-1, w, cx),
                ))
                .child(glass_icon_btn(
                    "vc-play",
                    if is_playing { icons::PAUSE } else { icons::PLAY },
                    if is_playing {
                        icons::IconMotion::PopDown
                    } else {
                        icons::IconMotion::NudgeRight
                    },
                    14.0,
                    if is_playing {
                        "暂停 (Space)"
                    } else {
                        "播放 (Space)"
                    },
                    is_playing,
                    true,
                    p,
                    p.badge_video,
                    this,
                    cx,
                    |t, w, cx| t.video_toggle_play(w, cx),
                ))
                .child(glass_icon_btn(
                    "vc-next",
                    icons::STEP_NEXT,
                    icons::IconMotion::NudgeRight,
                    14.0,
                    "下一帧 (])",
                    false,
                    true,
                    p,
                    p.badge_video,
                    this,
                    cx,
                    |t, w, cx| t.video_step_frame(1, w, cx),
                ))
                .child(render_scrubber_track(
                    "vc-scrubber",
                    ratio,
                    p,
                    p.badge_video,
                    cx.listener(|t, r: &f32, w, cx| t.video_seek_ratio(*r, w, cx)),
                ))
                .child(
                    div()
                        .flex_none()
                        .min_w(px(76.0))
                        .text_center()
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(time_text),
                )
                .when_some(hdr_badge, |el, badge| {
                    el.child(
                        div()
                            .flex_none()
                            .px(px(6.0))
                            .h(px(20.0))
                            .rounded(px(4.0))
                            .bg(rgb(0xd97706))
                            .text_color(rgb(0xffffff))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .flex()
                            .items_center()
                            .child(badge),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .px(px(5.0))
                        .h(px(20.0))
                        .rounded(px(4.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border)
                        .text_xs()
                        .text_color(p.text_dim)
                        .flex()
                        .items_center()
                        .child(engine_tag),
                )
                .child(
                    div()
                        .id("vc-speed")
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
                        .on_click(cx.listener(|t, _, _, cx| t.video_cycle_speed(cx)))
                        .child(speed_text),
                )
                .child(glass_pill_btn_accent(
                    "vc-loop",
                    "循环",
                    looping,
                    true,
                    p,
                    p.badge_video,
                    liquid_glass,
                    cx.listener(|t, _, w, cx| t.video_toggle_loop(w, cx)),
                ))
                .when(supports_audio && has_audio, |el| {
                    el.child(
                        div()
                            .id("vc-vol-down")
                            .flex_none()
                            .w(px(22.0))
                            .h(px(24.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(p.text_muted)
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                            .on_click(cx.listener(|t, _, _, cx| t.video_step_volume(-10, cx)))
                            .child("−"),
                    )
                })
                .child(glass_pill_btn_accent(
                    "vc-audio",
                    audio_label,
                    supports_audio && has_audio && !muted,
                    true,
                    p,
                    if supports_audio && has_audio && !muted {
                        p.accent
                    } else if has_audio {
                        p.warning
                    } else {
                        p.text_dim
                    },
                    liquid_glass,
                    cx.listener(|t, _, _, cx| t.video_toggle_muted_hint(cx)),
                ))
                .when(supports_audio && has_audio, |el| {
                    el.child(
                        div()
                            .id("vc-vol-up")
                            .flex_none()
                            .w(px(22.0))
                            .h(px(24.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(p.text_muted)
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                            .on_click(cx.listener(|t, _, _, cx| t.video_step_volume(10, cx)))
                            .child("+"),
                    )
                })
                .when(player.is_mpv(), |el| {
                    el.child(glass_pill_btn_accent(
                        "vc-enhance",
                        enhance_label,
                        enhance_open || enhance_badge.is_some(),
                        true,
                        p,
                        if enhance_badge.is_some() {
                            p.accent
                        } else {
                            p.badge_video
                        },
                        liquid_glass,
                        cx.listener(|t, _, _, cx| t.toggle_video_enhance_menu(cx)),
                    ))
                })
                .when(!player.is_mpv(), |el| {
                    let need_mpv = this.mpv_dll_path.is_none();
                    el.child(glass_pill_btn_accent(
                        "vc-get-mpv",
                        if need_mpv { "安装 libmpv" } else { "视频组件" },
                        need_mpv,
                        true,
                        p,
                        if need_mpv { p.warning } else { p.text_muted },
                        liquid_glass,
                        cx.listener(|t, _, _, cx| {
                            t.open_settings_tab(SettingsTab::VideoComponents, cx);
                        }),
                    ))
                })
        })
        .into_any_element()
}

fn render_video_enhance_menu(
    this: &LumeView,
    bottom_offset: f32,
    win_w: f32,
    win_h: f32,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let vsr_on = this.config.video_sr_mode == VideoSuperResMode::RtxVsr2x;
    let rtx_hdr_on = this.config.video_rtx_hdr;
    let hdr_hint_mode = this.config.video_hdr_hint_mode;
    let interp = this.config.video_interp_mode;
    let card_w = (win_w - 32.0).clamp(280.0, 380.0);
    let max_card_h = (win_h - bottom_offset - 44.0).max(140.0);

    let notice = this
        .active_video
        .as_ref()
        .and_then(|v| v.enhance_status())
        .and_then(|s| s.notice.clone());

    div()
        .id("vid-enhance-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_click(cx.listener(|t, _, _, cx| {
            cx.stop_propagation();
            t.show_video_enhance_menu = false;
            cx.notify();
        }))
        .child(
            glass_bar_surface(div(), p, liquid_glass, 12.0, false, true)
                .id("vid-enhance-card")
                .absolute()
                .bottom(px(bottom_offset))
                .right(px(20.0))
                .w(px(card_w))
                .max_h(px(max_card_h))
                .overflow_y_scroll()
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child("视频增强（N 卡 / libmpv）"),
                        )
                        .child(
                            div()
                                .px(px(6.0))
                                .h(px(18.0))
                                .rounded(px(4.0))
                                .bg(p.surface)
                                .border_1()
                                .border_color(p.border)
                                .text_xs()
                                .text_color(p.text_muted)
                                .flex()
                                .items_center()
                                .child("D3D11"),
                        ),
                )
                .child(
                    div()
                        .rounded(px(8.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .flex_col()
                        .child(settings_toggle_row(
                            "ve-vsr",
                            "RTX VSR 2× 超分",
                            "D3D11VA 零拷贝 · 需 RTX 20+ 且在 NVIDIA App 开启",
                            vsr_on,
                            true,
                            p,
                            cx.listener(|t, _, w, cx| t.toggle_video_vsr(w, cx)),
                        ))
                        .child(settings_toggle_row(
                            "ve-rtx-hdr",
                            "RTX Video HDR",
                            "SDR→HDR10 · 仅 Windows HDR 开启时生效",
                            rtx_hdr_on,
                            true,
                            p,
                            cx.listener(|t, _, w, cx| t.toggle_video_rtx_hdr(w, cx)),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text_muted)
                                .child("HDR 输出模式（target-colorspace-hint-mode）"),
                        )
                        .child(
                            settings_segment_group(p)
                                .child(settings_segment_item(
                                    "ve-hdr-target",
                                    "精准映射",
                                    hdr_hint_mode == VideoHdrHintMode::Target,
                                    p,
                                    cx.listener(|t, _, w, cx| {
                                        t.set_video_hdr_hint_mode(
                                            VideoHdrHintMode::Target,
                                            w,
                                            cx,
                                        )
                                    }),
                                ))
                                .child(settings_segment_item(
                                    "ve-hdr-source",
                                    "原片直出",
                                    hdr_hint_mode == VideoHdrHintMode::Source,
                                    p,
                                    cx.listener(|t, _, w, cx| {
                                        t.set_video_hdr_hint_mode(
                                            VideoHdrHintMode::Source,
                                            w,
                                            cx,
                                        )
                                    }),
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text_muted)
                                .child("补帧与平滑（开启后后续视频默认沿用）"),
                        )
                        .child(
                            settings_segment_group(p)
                                .child(settings_segment_item(
                                    "ve-interp-off",
                                    "关",
                                    interp == VideoInterpMode::Off,
                                    p,
                                    cx.listener(|t, _, w, cx| {
                                        t.set_video_interp_mode(VideoInterpMode::Off, w, cx)
                                    }),
                                ))
                                .child(settings_segment_item(
                                    "ve-interp-res",
                                    "平滑",
                                    interp == VideoInterpMode::DisplayResample,
                                    p,
                                    cx.listener(|t, _, w, cx| {
                                        t.set_video_interp_mode(
                                            VideoInterpMode::DisplayResample,
                                            w,
                                            cx,
                                        )
                                    }),
                                ))
                                .child(settings_segment_item(
                                    "ve-interp-mot",
                                    "运动",
                                    interp == VideoInterpMode::PlaceboMotion,
                                    p,
                                    cx.listener(|t, _, w, cx| {
                                        t.set_video_interp_mode(
                                            VideoInterpMode::PlaceboMotion,
                                            w,
                                            cx,
                                        )
                                    }),
                                )),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_dim)
                        .child("三项均运行于 D3D11 管线，可同时开启且自动跟随屏幕刷新率。"),
                )
                .when(
                    this.active_video
                        .as_ref()
                        .is_some_and(crate::app::ActiveVideoPlayer::is_mpv),
                    |el| {
                        let (audio_tracks, sub_tracks) = this.video_tracks();
                        let (ab_a, ab_b) = this
                            .active_video
                            .as_ref()
                            .map(|v| v.ab_loop_state())
                            .unwrap_or((None, None));
                        let ab_label = match (ab_a, ab_b) {
                            (None, _) => "A-B 循环",
                            (Some(_), None) => "设 B 点",
                            (Some(_), Some(_)) => "清 A-B",
                        };
                        el.child(div().w_full().h(px(1.0)).bg(p.border))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.text_muted)
                                    .child("音轨 · 字幕 · 工具"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap(px(6.0))
                                    .child(settings_segment_item(
                                        "ve-shot",
                                        "无损截帧",
                                        false,
                                        p,
                                        cx.listener(|t, _, _, cx| {
                                            t.show_video_enhance_menu = false;
                                            t.video_screenshot_lossless(cx);
                                        }),
                                    ))
                                    .child(settings_segment_item(
                                        "ve-ab-loop",
                                        ab_label,
                                        ab_a.is_some(),
                                        p,
                                        cx.listener(|t, _, _, cx| t.video_ab_loop_step(cx)),
                                    ))
                                    .child(settings_segment_item(
                                        "ve-sub-add",
                                        "外挂字幕…",
                                        false,
                                        p,
                                        cx.listener(|t, _, w, cx| {
                                            t.show_video_enhance_menu = false;
                                            t.video_open_subtitle_dialog(w, cx);
                                        }),
                                    )),
                            )
                            .when(audio_tracks.len() > 1, |el| {
                                let mut row = div().flex().flex_row().flex_wrap().gap(px(5.0));
                                for tr in audio_tracks {
                                    let aid = tr.id;
                                    let lbl = tr.display_label();
                                    let sel = tr.selected;
                                    row = row.child(
                                        div()
                                            .id(ElementId::named_usize("ve-aud", aid.max(0) as usize))
                                            .px(px(8.0))
                                            .h(px(24.0))
                                            .rounded(px(5.0))
                                            .bg(if sel { p.accent_bg } else { p.surface })
                                            .border_1()
                                            .border_color(if sel { p.accent } else { p.border })
                                            .flex()
                                            .items_center()
                                            .text_xs()
                                            .text_color(if sel { p.accent } else { p.text })
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |t, _, _, cx| {
                                                t.video_set_audio_track(aid, cx);
                                            }))
                                            .child(lbl),
                                    );
                                }
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div().text_xs().text_color(p.text_dim).child("音轨"),
                                        )
                                        .child(row),
                                )
                            })
                            .when(!sub_tracks.is_empty(), |el| {
                                let any_sel = sub_tracks.iter().any(|s| s.selected);
                                let mut row = div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap(px(5.0))
                                    .child(
                                        div()
                                            .id("ve-sub-off")
                                            .px(px(8.0))
                                            .h(px(24.0))
                                            .rounded(px(5.0))
                                            .bg(if !any_sel { p.accent_bg } else { p.surface })
                                            .border_1()
                                            .border_color(if !any_sel {
                                                p.accent
                                            } else {
                                                p.border
                                            })
                                            .flex()
                                            .items_center()
                                            .text_xs()
                                            .text_color(if !any_sel {
                                                p.accent
                                            } else {
                                                p.text
                                            })
                                            .cursor_pointer()
                                            .on_click(cx.listener(|t, _, _, cx| {
                                                t.video_set_sub_track(None, cx);
                                            }))
                                            .child("关闭"),
                                    );
                                for tr in sub_tracks {
                                    let sid = tr.id;
                                    let lbl = tr.display_label();
                                    let sel = tr.selected;
                                    row = row.child(
                                        div()
                                            .id(ElementId::named_usize("ve-sub", sid.max(0) as usize))
                                            .px(px(8.0))
                                            .h(px(24.0))
                                            .rounded(px(5.0))
                                            .bg(if sel { p.accent_bg } else { p.surface })
                                            .border_1()
                                            .border_color(if sel { p.accent } else { p.border })
                                            .flex()
                                            .items_center()
                                            .text_xs()
                                            .text_color(if sel { p.accent } else { p.text })
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |t, _, _, cx| {
                                                t.video_set_sub_track(Some(sid), cx);
                                            }))
                                            .child(lbl),
                                    );
                                }
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div().text_xs().text_color(p.text_dim).child("字幕"),
                                        )
                                        .child(row),
                                )
                            })
                    },
                )
                .when_some(notice, |el, note| {
                    el.child(
                        div()
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.warning)
                            .text_xs()
                            .text_color(p.warning)
                            .child(note),
                    )
                }),
        )
        .into_any_element()
}

fn render_anim_controls(
    this: &LumeView,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let Some(img) = &this.active_image else {
        return div().into_any_element();
    };
    let frame_count = img.meta.frame_count.max(1);
    let cur = (this.current_frame + 1).min(frame_count);

    div()
        .absolute()
        .bottom(px(16.0))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            glass_bar_surface(div(), p, liquid_glass, 999.0, false, true)
                .id("anim-control-pill")
                .relative()
                .h(px(40.0))
                .px(px(12.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(glass_highlight_strip(p, liquid_glass))
                .child(glass_icon_btn(
                    "ac-prev",
                    icons::STEP_PREV,
                    icons::IconMotion::NudgeLeft,
                    14.0,
                    "上一帧 ([)",
                    false,
                    true,
                    p,
                    p.accent,
                    this,
                    cx,
                    |t, _, cx| t.step_frame(-1, cx),
                ))
                .child(glass_icon_btn(
                    "ac-play",
                    if this.anim_playing {
                        icons::PAUSE
                    } else {
                        icons::PLAY
                    },
                    if this.anim_playing {
                        icons::IconMotion::PopDown
                    } else {
                        icons::IconMotion::NudgeRight
                    },
                    14.0,
                    if this.anim_playing {
                        "暂停 (Space)"
                    } else {
                        "播放 (Space)"
                    },
                    this.anim_playing,
                    true,
                    p,
                    p.accent,
                    this,
                    cx,
                    |t, w, cx| t.toggle_animation(w, cx),
                ))
                .child(glass_icon_btn(
                    "ac-next",
                    icons::STEP_NEXT,
                    icons::IconMotion::NudgeRight,
                    14.0,
                    "下一帧 (])",
                    false,
                    true,
                    p,
                    p.accent,
                    this,
                    cx,
                    |t, _, cx| t.step_frame(1, cx),
                ))
                .child(
                    div()
                        .pl(px(4.0))
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(format!("帧 {cur}/{frame_count}")),
                ),
        )
        .into_any_element()
}

fn render_empty_folder_state(
    this: &LumeView,
    msg: String,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let dir_name = this
        .current_dir
        .as_deref()
        .map(crate::folder_tree::folder_display_name)
        .unwrap_or_else(|| "当前文件夹".to_string());
    let dir_full = this
        .current_dir
        .as_ref()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();

    div()
        .size_full()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .p(px(20.0))
        .child(
            glass_panel_surface(div(), p, liquid_glass, 10.0, false, false)
                .max_w(px(460.0))
                .w_full()
                .p(px(28.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.0))
                .child(folder_glyph(p, false))
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(dir_name),
                )
                .when(!dir_full.is_empty(), |el| {
                    el.child(
                        div()
                            .max_w_full()
                            .text_xs()
                            .text_color(p.text_dim)
                            .truncate()
                            .child(dir_full),
                    )
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_muted)
                        .text_center()
                        .child(msg),
                )
                .child(
                    div()
                        .pt(px(4.0))
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("empty-dir-pick")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(6.0))
                                .bg(p.accent)
                                .text_color(p.accent_text)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_xs()
                                .cursor_pointer()
                                .on_click(cx.listener(|t, _, w, cx| t.open_folder_dialog(w, cx)))
                                .child("打开其他文件夹"),
                        )
                        .when(
                            !this.effective_show_raw() && this.all_entries.iter().any(|e| e.is_raw()),
                            |el| {
                                el.child(glass_pill_btn_accent(
                                    "empty-dir-show-raw",
                                    "显示 RAW",
                                    true,
                                    true,
                                    p,
                                    p.accent,
                                    liquid_glass,
                                    cx.listener(|t, _, w, cx| {
                                        t.toggle_show_raw(w, cx);
                                    }),
                                ))
                            },
                        )
                        .when(
                            this.ext_filter.is_some()
                                || this.config.media_filter != MediaFilter::All
                                || this.favorites_only,
                            |el| {
                                el.child(glass_pill_btn_accent(
                                    "empty-dir-clear-filter",
                                    "重置筛选",
                                    true,
                                    true,
                                    p,
                                    p.accent,
                                    liquid_glass,
                                    cx.listener(|t, _, w, cx| {
                                        t.reset_all_filters(w, cx);
                                    }),
                                ))
                            },
                        )
                        .when(!this.config.show_folder_tree, |el| {
                            el.child(glass_pill_btn(
                                "empty-dir-show-tree",
                                "显示目录树 (F)",
                                false,
                                true,
                                p,
                                liquid_glass,
                                cx.listener(|t, _, _, cx| t.toggle_folder_tree(cx)),
                            ))
                        }),
                ),
        )
}

fn folder_glyph(p: Palette, is_drive: bool) -> impl IntoElement {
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

fn render_folder_tree(
    this: &mut LumeView,
    width_override: Option<f32>,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let sidebar_w = width_override.unwrap_or_else(|| this.config.folder_tree_width.clamp(160.0, 520.0));
    let root_label = this.folder_tree.root_label();
    let has_root = this.folder_tree.root.is_some();
    let tree_sort_by = this.config.folder_tree_sort_by;
    let tree_sort_desc = this.config.folder_tree_sort_desc;
    let active_dir = this.current_dir.clone();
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
                            "收起侧边栏 (F)",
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
                            "上级",
                            has_root,
                            p,
                            cx.listener(|t, _, _, cx| t.folder_tree_go_up(cx)),
                        ))
                        .child(tree_icon_btn(
                            "ft-open",
                            "打开",
                            true,
                            p,
                            cx.listener(|t, _, w, cx| t.open_folder_dialog(w, cx)),
                        ))
                        .child(tree_icon_btn(
                            "ft-refresh",
                            "刷新",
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
                        .child(tree_sort_btn("ft-srt-name", FolderSortBy::Name, "名称"))
                        .child(tree_sort_btn("ft-srt-time", FolderSortBy::Modified, "时间")),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .child(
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
                                                .on_click(move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    let pth = expand_path.clone();
                                                    view_exp.update(cx, |t, cx| {
                                                        t.folder_tree_toggle_expand(pth, cx);
                                                    });
                                                })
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
                                            .text_color(if is_active {
                                                p.text
                                            } else {
                                                p.text_muted
                                            })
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

fn render_empty_state(
    app_icon: Option<Arc<RenderImage>>,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    div()
        .size_full()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .p(px(20.0))
        .child(
            glass_panel_surface(div(), p, liquid_glass, 20.0, false, true)
                .relative()
                .max_w(px(490.0))
                .w_full()
                .p(px(34.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(14.0))
                .child(glass_highlight_strip(p, liquid_glass))
                .child(if let Some(icon) = app_icon {
                    img(icon)
                        .w(px(64.0))
                        .h(px(64.0))
                        .into_any_element()
                } else {
                    div()
                        .w(px(56.0))
                        .h(px(56.0))
                        .rounded(px(14.0))
                        .bg(p.accent_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent)
                        .child("LV")
                        .into_any_element()
                })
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
                        .text_center()
                        .child("拖拽图片、RAW 照片、视频或文件夹到此处；支持 JPG / PNG / WebP / GIF / SVG / JXL / ARW / CR2 / CR3 / NEF / RAF / DNG 及 MP4 / MOV / MKV / WebM（视频需 FFmpeg）"),
                )
                .child(
                    div()
                        .mt(px(6.0))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("empty-open-file")
                                .px(px(18.0))
                                .py(px(8.0))
                                .rounded(px(999.0))
                                .bg(p.accent)
                                .text_color(p.accent_text)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_xs()
                                .cursor_pointer()
                                .on_click(cx.listener(|t, _, w, cx| t.open_file_dialog(w, cx)))
                                .child("打开图片/视频 (Ctrl+O)"),
                        )
                        .child(
                            div()
                                .id("empty-open-multi")
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(999.0))
                                .bg(p.glass_control)
                                .border_1()
                                .border_color(p.badge_compare)
                                .text_color(p.badge_compare)
                                .font_weight(FontWeight::MEDIUM)
                                .text_xs()
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.glass_control_hover))
                                .on_click(
                                    cx.listener(|t, _, w, cx| t.open_multiple_files_dialog(w, cx)),
                                )
                                .child("打开多个对比"),
                        )
                        .child(
                            div()
                                .id("empty-open-dir")
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(999.0))
                                .bg(p.glass_control)
                                .border_1()
                                .border_color(p.glass_border_outer)
                                .text_color(p.text)
                                .font_weight(FontWeight::MEDIUM)
                                .text_xs()
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.glass_control_hover))
                                .on_click(cx.listener(|t, _, w, cx| t.open_folder_dialog(w, cx)))
                                .child("打开文件夹"),
                        ),
                ),
        )
}

fn filter_chip(
    id: impl Into<ElementId>,
    label: impl Into<gpui::SharedString>,
    active: bool,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex_none()
        .h(px(22.0))
        .px(px(7.0))
        .rounded(px(4.0))
        .bg(if active {
            p.surface_active
        } else {
            rgba(0x00000000)
        })
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(if active { p.accent } else { p.text_muted })
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s.bg(p.surface_active)
            } else {
                s.bg(p.surface_hover).text_color(p.text)
            }
        })
        .on_click(on_click)
        .child(label.into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FilterSection {
    Scope,
    Ext,
}

#[derive(Clone)]
enum FilterBarAction {
    MediaScope(MediaFilter),
    ToggleShowRaw,
    ToggleFavOnly,
    ExportFavs,
    WriteFavXmp,
    ToggleArchive,
    ExtFilter(Option<String>),
}

impl FilterBarAction {
    fn run(self, t: &mut LumeView, w: &mut Window, cx: &mut Context<LumeView>) -> bool {
        match self {
            Self::MediaScope(f) => {
                t.set_media_filter(f, w, cx);
                false
            }
            Self::ToggleShowRaw => {
                t.toggle_show_raw(w, cx);
                false
            }
            Self::ToggleFavOnly => {
                t.toggle_favorites_only(w, cx);
                false
            }
            Self::ExportFavs => {
                t.export_favorites_to_folder(w, cx);
                true
            }
            Self::WriteFavXmp => {
                t.write_favorites_xmp(cx);
                true
            }
            Self::ToggleArchive => {
                t.toggle_quick_archive(cx);
                true
            }
            Self::ExtFilter(ext) => {
                t.set_ext_filter(ext, w, cx);
                false
            }
        }
    }
}

#[derive(Clone)]
struct FilterBarItem {
    id: ElementId,
    label: String,
    active: bool,
    sep_before: bool,
    est_w: f32,
    section: FilterSection,
    action: FilterBarAction,
}

#[derive(Default)]
struct FilterBarLayout {
    inline: Vec<FilterBarItem>,
    overflow: Vec<FilterBarItem>,
    compact_sort: bool,
    popup_left: f32,
}

impl FilterBarLayout {
    fn has_overflow(&self) -> bool {
        !self.overflow.is_empty() || self.compact_sort
    }

    fn overflow_has_active(&self) -> bool {
        self.overflow.iter().any(|it| it.active)
    }

    fn overflow_count(&self) -> usize {
        self.overflow.len() + if self.compact_sort { 1 } else { 0 }
    }
}

fn approx_chip_width(label: &str) -> f32 {
    let mut w = 16.0_f32;
    for ch in label.chars() {
        w += if ch.is_ascii() { 6.8 } else { 12.2 };
    }
    w
}

fn compute_filter_bar_overflow(this: &LumeView, window_w: f32) -> FilterBarLayout {
    let cur_filter = this.config.media_filter;
    let show_raw = this.effective_show_raw();
    let has_raw = this.dir_has_raw;
    let fav_only = this.favorites_only;
    let fav_count = this.current_dir_fav_count;
    let cur_ext = &this.ext_filter;
    let ext_items = &this.ext_summary;

    let mut items: Vec<FilterBarItem> = Vec::with_capacity(12 + ext_items.len());
    let mut push_item = |id: ElementId,
                         label: String,
                         active: bool,
                         sep_before: bool,
                         section: FilterSection,
                         action: FilterBarAction| {
        let est_w = approx_chip_width(&label) + 4.0;
        items.push(FilterBarItem {
            id,
            label,
            active,
            sep_before,
            est_w,
            section,
            action,
        });
    };

    push_item(
        "flt-all".into(),
        MediaFilter::All.label().to_string(),
        cur_ext.is_none() && cur_filter == MediaFilter::All,
        false,
        FilterSection::Scope,
        FilterBarAction::MediaScope(MediaFilter::All),
    );
    push_item(
        "flt-img".into(),
        MediaFilter::ImagesOnly.label().to_string(),
        cur_ext.is_none() && cur_filter == MediaFilter::ImagesOnly,
        false,
        FilterSection::Scope,
        FilterBarAction::MediaScope(MediaFilter::ImagesOnly),
    );
    push_item(
        "flt-raw".into(),
        MediaFilter::RawOnly.label().to_string(),
        cur_ext.is_none() && cur_filter == MediaFilter::RawOnly,
        false,
        FilterSection::Scope,
        FilterBarAction::MediaScope(MediaFilter::RawOnly),
    );
    push_item(
        "flt-vid".into(),
        MediaFilter::VideosOnly.label().to_string(),
        cur_ext.is_none() && cur_filter == MediaFilter::VideosOnly,
        false,
        FilterSection::Scope,
        FilterBarAction::MediaScope(MediaFilter::VideosOnly),
    );
    if has_raw || show_raw {
        push_item(
            "flt-show-raw".into(),
            "含RAW".to_string(),
            show_raw,
            false,
            FilterSection::Scope,
            FilterBarAction::ToggleShowRaw,
        );
    }
    push_item(
        "flt-fav".into(),
        if fav_count > 0 {
            format!("★ 仅收藏 {fav_count}")
        } else {
            "★ 仅收藏".to_string()
        },
        fav_only,
        false,
        FilterSection::Scope,
        FilterBarAction::ToggleFavOnly,
    );
    push_item(
        "flt-archive".into(),
        "归档".to_string(),
        this.show_quick_archive,
        false,
        FilterSection::Scope,
        FilterBarAction::ToggleArchive,
    );
    if fav_count > 0 {
        push_item(
            "flt-fav-export".into(),
            "导出收藏".to_string(),
            false,
            false,
            FilterSection::Scope,
            FilterBarAction::ExportFavs,
        );
        push_item(
            "flt-fav-xmp".into(),
            "写XMP".to_string(),
            false,
            false,
            FilterSection::Scope,
            FilterBarAction::WriteFavXmp,
        );
    }
    if ext_items.len() > 1 {
        push_item(
            "ext-all".into(),
            "全部格式".to_string(),
            cur_ext.is_none(),
            true,
            FilterSection::Ext,
            FilterBarAction::ExtFilter(None),
        );
        for (idx, (ext, cnt)) in ext_items.iter().enumerate() {
            push_item(
                ElementId::named_usize("ext-chip", idx),
                format!("{} {cnt}", ext.to_ascii_uppercase()),
                cur_ext.as_deref() == Some(ext.as_str()),
                false,
                FilterSection::Ext,
                FilterBarAction::ExtFilter(Some(ext.clone())),
            );
        }
    }

    let compact_sort = window_w < 860.0;
    let sort_w = if compact_sort { 84.0 } else { 236.0 };
    let sel_w = if !this.compare_active && !this.gallery_selection.is_empty() {
        90.0
    } else {
        0.0
    };
    let avail = (window_w - 24.0 - sort_w - sel_w).max(80.0);

    let total_w: f32 = items
        .iter()
        .enumerate()
        .map(|(i, it)| it.est_w + if i > 0 && it.sep_before { 13.0 } else { 0.0 })
        .sum();

    if !compact_sort && total_w <= avail {
        return FilterBarLayout {
            inline: items,
            overflow: Vec::new(),
            compact_sort: false,
            popup_left: 10.0,
        };
    }

    let overflow_btn_w = 52.0;
    let budget = (avail - overflow_btn_w).max(0.0);
    let mut used = 0.0;
    let mut inline = Vec::new();
    let mut overflow = Vec::new();
    let mut spilling = false;

    for it in items {
        let sep_w = if !inline.is_empty() && it.sep_before {
            13.0
        } else {
            0.0
        };
        let need = sep_w + it.est_w;
        if !spilling && used + need <= budget {
            used += need;
            inline.push(it);
        } else {
            spilling = true;
            overflow.push(it);
        }
    }

    let popup_left = (10.0 + used).clamp(8.0, (window_w - 332.0).max(8.0));
    FilterBarLayout {
        inline,
        overflow,
        compact_sort,
        popup_left,
    }
}

fn render_filter_sort_bar(
    this: &LumeView,
    layout: &FilterBarLayout,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let cur_sort = this.config.sort_by;
    let sort_desc = this.config.sort_desc;
    let sel_count = if !this.compare_active {
        this.gallery_selection.len()
    } else {
        0
    };

    let sort_btn = |id: &'static str, s: SortBy, base_label: &'static str| {
        let active = cur_sort == s;
        let label = if active {
            format!("{base_label} {}", if sort_desc { "↓" } else { "↑" })
        } else {
            base_label.to_string()
        };
        filter_chip(
            id,
            label,
            active,
            p,
            cx.listener(move |t, _, w, cx| t.set_sort(s, w, cx)),
        )
    };

    let mut left_row = div()
        .id("filter-bar-inline")
        .flex_1()
        .min_w_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .overflow_hidden();

    for (idx, it) in layout.inline.iter().enumerate() {
        if idx > 0 && it.sep_before {
            left_row = left_row.child(sep(p));
        }
        let action = it.action.clone();
        left_row = left_row.child(filter_chip(
            it.id.clone(),
            it.label.clone(),
            it.active,
            p,
            cx.listener(move |t, _, w, cx| {
                let _ = action.clone().run(t, w, cx);
            }),
        ));
    }

    if layout.has_overflow() {
        let open = this.show_filter_overflow;
        let has_active = layout.overflow_has_active();
        let cnt = layout.overflow_count();
        left_row = left_row.child(
            div()
                .id("flt-overflow-btn")
                .flex_none()
                .h(px(22.0))
                .px(px(7.0))
                .rounded(px(4.0))
                .bg(if open || has_active {
                    p.surface_active
                } else {
                    rgba(0x00000000)
                })
                .border_1()
                .border_color(if open || has_active {
                    p.accent
                } else {
                    p.border
                })
                .flex()
                .flex_row()
                .items_center()
                .gap(px(3.0))
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(if open || has_active {
                    p.accent
                } else {
                    p.text_muted
                })
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface_hover).text_color(p.text))
                .on_click(cx.listener(|t, _, _, cx| {
                    cx.stop_propagation();
                    t.toggle_filter_overflow(cx);
                }))
                .child(if open {
                    "▲ 收起".to_string()
                } else {
                    format!("▾ +{cnt}")
                }),
        );
    }

    let right_sort = if layout.compact_sort {
        let label = format!(
            "{} {} {}",
            cur_sort.label(),
            if sort_desc { "↓" } else { "↑" },
            if this.show_sort_menu { "▴" } else { "▾" }
        );
        div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .when(sel_count > 0, |el| {
                el.child(
                    div()
                        .id("flt-sel-clear")
                        .flex_none()
                        .h(px(22.0))
                        .px(px(7.0))
                        .rounded(px(4.0))
                        .bg(p.accent_bg)
                        .border_1()
                        .border_color(p.accent)
                        .flex()
                        .items_center()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.accent)
                        .cursor_pointer()
                        .on_click(cx.listener(|t, _, _, cx| t.clear_gallery_selection(cx)))
                        .child(format!("已选 {sel_count} ×")),
                )
            })
            .child(filter_chip(
                "srt-compact",
                label,
                true,
                p,
                cx.listener(|t, _, _, cx| {
                    cx.stop_propagation();
                    t.toggle_sort_menu(cx);
                }),
            ))
    } else {
        div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .when(sel_count > 0, |el| {
                el.child(
                    div()
                        .id("flt-sel-clear")
                        .flex_none()
                        .mr(px(6.0))
                        .h(px(22.0))
                        .px(px(7.0))
                        .rounded(px(4.0))
                        .bg(p.accent_bg)
                        .border_1()
                        .border_color(p.accent)
                        .flex()
                        .items_center()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.accent)
                        .cursor_pointer()
                        .on_click(cx.listener(|t, _, _, cx| t.clear_gallery_selection(cx)))
                        .child(format!("已选 {sel_count} 项 ×")),
                )
            })
            .child(
                div()
                    .flex_none()
                    .pr(px(2.0))
                    .text_xs()
                    .text_color(p.text_dim)
                    .child("排序:"),
            )
            .child(sort_btn("srt-name", SortBy::Name, "名称"))
            .child(sort_btn("srt-time", SortBy::Modified, "时间"))
            .child(sort_btn("srt-size", SortBy::Size, "大小"))
            .child(sort_btn("srt-type", SortBy::Extension, "类型"))
    };

    div()
        .id("filter-sort-bar")
        .h(px(30.0))
        .w_full()
        .flex_none()
        .px(px(10.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .bg(p.chrome_bg)
        .border_t_1()
        .border_color(p.border)
        .overflow_hidden()
        .child(left_row)
        .child(right_sort)
}

fn render_sort_popover_menu(
    this: &LumeView,
    bottom_offset: f32,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let cur_sort = this.config.sort_by;
    let sort_desc = this.config.sort_desc;
    let options: [(&'static str, SortBy, &'static str); 4] = [
        ("srt-pop-name", SortBy::Name, "名称"),
        ("srt-pop-time", SortBy::Modified, "时间"),
        ("srt-pop-size", SortBy::Size, "大小"),
        ("srt-pop-type", SortBy::Extension, "类型"),
    ];

    div()
        .id("srt-popover-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_click(cx.listener(|t, _, _, cx| {
            cx.stop_propagation();
            t.show_sort_menu = false;
            cx.notify();
        }))
        .child(
            div()
                .id("srt-popover-card")
                .absolute()
                .bottom(px(bottom_offset))
                .right(px(10.0))
                .w(px(164.0))
                .p(px(6.0))
                .rounded(px(8.0))
                .bg(p.panel_bg)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(2.0))
                .occlude()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(4.0))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text_dim)
                        .child("排序方式"),
                )
                .children(options.into_iter().map(|(id, target, name)| {
                    let active = cur_sort == target;
                    let dir_label = if sort_desc { "降序 ↓" } else { "升序 ↑" };
                    div()
                        .id(id)
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(if active {
                            p.accent_bg
                        } else {
                            rgba(0x00000000)
                        })
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .text_xs()
                        .font_weight(if active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if active { p.accent } else { p.text })
                        .cursor_pointer()
                        .hover(move |s| {
                            if active {
                                s.bg(p.accent_bg)
                            } else {
                                s.bg(p.surface_hover)
                            }
                        })
                        .on_click(cx.listener(move |t, _, w, cx| {
                            cx.stop_propagation();
                            let was_same = t.config.sort_by == target;
                            t.set_sort(target, w, cx);
                            if !was_same {
                                t.show_sort_menu = false;
                                cx.notify();
                            }
                        }))
                        .child(if active {
                            format!("✓ {name}")
                        } else {
                            format!("   {name}")
                        })
                        .when(active, |el| {
                            el.child(div().text_xs().text_color(p.accent).child(dir_label))
                        })
                })),
        )
}

fn render_filter_overflow_menu(
    this: &LumeView,
    layout: &FilterBarLayout,
    bottom_offset: f32,
    win_w: f32,
    win_h: f32,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let scope_items: Vec<FilterBarItem> = layout
        .overflow
        .iter()
        .filter(|it| it.section == FilterSection::Scope)
        .cloned()
        .collect();
    let ext_items: Vec<FilterBarItem> = layout
        .overflow
        .iter()
        .filter(|it| it.section == FilterSection::Ext)
        .cloned()
        .collect();
    let cur_sort = this.config.sort_by;
    let sort_desc = this.config.sort_desc;
    let card_w = (win_w - 16.0).clamp(220.0, 324.0);
    let left_px = layout.popup_left.clamp(8.0, (win_w - card_w - 8.0).max(8.0));

    let make_chip = |prefix: &'static str, idx: usize, it: FilterBarItem| {
        let action = it.action.clone();
        let active = it.active;
        let label = if active {
            format!("✓ {}", it.label)
        } else {
            it.label
        };
        filter_chip(
            ElementId::named_usize(prefix, idx),
            label,
            active,
            p,
            cx.listener(move |t, _, w, cx| {
                cx.stop_propagation();
                let should_close = action.clone().run(t, w, cx);
                if should_close {
                    t.show_filter_overflow = false;
                }
                cx.notify();
            }),
        )
    };

    let sort_chip = |id: &'static str, s: SortBy, base: &'static str| {
        let active = cur_sort == s;
        let label = if active {
            format!("{base} {}", if sort_desc { "↓" } else { "↑" })
        } else {
            base.to_string()
        };
        filter_chip(
            id,
            label,
            active,
            p,
            cx.listener(move |t, _, w, cx| {
                cx.stop_propagation();
                t.set_sort(s, w, cx);
            }),
        )
    };

    div()
        .id("flt-overflow-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_click(cx.listener(|t, _, _, cx| {
            cx.stop_propagation();
            t.show_filter_overflow = false;
            cx.notify();
        }))
        .child(
            div()
                .id("flt-overflow-card")
                .absolute()
                .bottom(px(bottom_offset))
                .left(px(left_px))
                .w(px(card_w))
                .max_h(px((win_h - bottom_offset - 48.0).max(120.0)))
                .overflow_y_scroll()
                .p(px(10.0))
                .rounded(px(8.0))
                .bg(p.panel_bg)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(10.0))
                .occlude()
                .on_click(|_, _, cx| cx.stop_propagation())
                .when(!scope_items.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text_dim)
                                    .child("筛选与操作"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap(px(4.0))
                                    .children(
                                        scope_items
                                            .into_iter()
                                            .enumerate()
                                            .map(|(i, it)| make_chip("flt-ov-sc", i, it)),
                                    ),
                            ),
                    )
                })
                .when(!ext_items.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text_dim)
                                    .child("按格式筛选"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap(px(4.0))
                                    .children(
                                        ext_items
                                            .into_iter()
                                            .enumerate()
                                            .map(|(i, it)| make_chip("flt-ov-ex", i, it)),
                                    ),
                            ),
                    )
                })
                .when(layout.compact_sort, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text_dim)
                                    .child("排序方式"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap(px(4.0))
                                    .child(sort_chip("flt-ov-sn", SortBy::Name, "名称"))
                                    .child(sort_chip("flt-ov-st", SortBy::Modified, "时间"))
                                    .child(sort_chip("flt-ov-ss", SortBy::Size, "大小"))
                                    .child(sort_chip("flt-ov-se", SortBy::Extension, "类型")),
                            ),
                    )
                }),
        )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsBtnStyle {
    Primary,
    Secondary,
    Subtle,
    Danger,
}

fn render_settings_overlay(
    this: &LumeView,
    win_w: f32,
    win_h: f32,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let tab = this.settings_tab;
    let sidebar_layout = win_w >= 680.0;
    let modal_w = (win_w - 40.0).clamp(320.0, 800.0);
    let modal_h = (win_h - 44.0).clamp(340.0, 640.0);

    let cs = &this.component_status;
    let mpv_ok = cs.mpv_path.is_some() || this.mpv_dll_path.is_some();
    let ff_ok = cs.ffmpeg_tools.is_some() || this.video_tools.is_some();
    let mpv_has_update = cs
        .mpv_managed
        .as_ref()
        .zip(this.mpv_release.as_ref())
        .is_some_and(|(m, r)| m.tag != r.tag_name || m.asset_name != r.asset_name);
    let ff_has_update = cs
        .ffmpeg_managed
        .as_ref()
        .zip(this.ffmpeg_release.as_ref())
        .is_some_and(|(m, r)| m.tag != r.tag_name || m.asset_name != r.asset_name);

    // Actionable-only nav dots: silent when configured & up-to-date; amber when unconfigured;
    // accent blue when a newer update is detected.
    let video_dot: Option<Rgba> = if mpv_has_update || ff_has_update {
        Some(p.accent)
    } else if this.startup_tools_probed && (!mpv_ok || !ff_ok) {
        Some(p.warning)
    } else {
        None
    };
    let assoc_dot: Option<Rgba> =
        if this.startup_assoc_probed && !this.file_assoc_registered && !this.context_menu_registered
        {
            Some(p.warning)
        } else {
            None
        };
    let update_dot: Option<Rgba> = if this.app_release.as_ref().is_some_and(|r| r.is_newer) {
        Some(p.accent)
    } else {
        None
    };

    let nav_items: [(
        &'static str,
        SettingsTab,
        &'static str,
        &'static [u8],
        icons::IconMotion,
        Option<Rgba>,
    ); 4] = [
        (
            "stab-gen",
            SettingsTab::General,
            "浏览与性能",
            icons::SLIDERS,
            icons::IconMotion::SlidersGlide,
            None,
        ),
        (
            "stab-assoc",
            SettingsTab::FileAssoc,
            "文件关联",
            icons::LINK_FILE,
            icons::IconMotion::CheckBounce,
            assoc_dot,
        ),
        (
            "stab-vid",
            SettingsTab::VideoComponents,
            "视频与组件",
            icons::FILM,
            icons::IconMotion::FilmScroll,
            video_dot,
        ),
        (
            "stab-upd",
            SettingsTab::AboutUpdate,
            "关于与更新",
            icons::INFO,
            icons::IconMotion::NudgeUp,
            update_dot,
        ),
    ];

    let (page_title, page_subtitle, page_icon) = match tab {
        SettingsTab::General => (
            "浏览与性能",
            "控制默认面板布局、微动效、翻页循环与解码缓存",
            icons::SLIDERS,
        ),
        SettingsTab::FileAssoc => (
            "文件关联",
            "管理右键快捷菜单与 Windows 默认打开方式",
            icons::LINK_FILE,
        ),
        SettingsTab::VideoComponents => (
            "视频与组件",
            "配置视频播放引擎、HDR 策略与按需可选外部组件",
            icons::FILM,
        ),
        SettingsTab::AboutUpdate => (
            "关于与更新",
            "应用信息与 GitHub Releases 手动按需版本更新",
            icons::INFO,
        ),
    };

    let close_prog = this.icon_anim_progress("settings-close");
    let close_btn = div()
        .id("settings-close")
        .w(px(28.0))
        .h(px(28.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(rgba(0x00000000))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(p.surface_hover).border_color(p.border))
        .active(move |s| s.bg(p.surface_active))
        .tooltip(icons::build_tooltip(
            "关闭设置 (Esc)",
            p.panel_bg,
            p.border,
            p.text,
        ))
        .on_hover(cx.listener(|t, hovered, w, cx| {
            if *hovered {
                t.trigger_icon_anim("settings-close", w, cx);
            }
        }))
        .on_click(cx.listener(|t, _, _, cx| {
            t.show_settings = false;
            cx.notify();
        }))
        .child(icons::icon_animated(
            icons::WIN_CLOSE,
            13.0,
            p.text_muted,
            icons::IconMotion::CloseTwist,
            close_prog,
        ));

    let body_content = match tab {
        SettingsTab::General => render_settings_tab_general(this, p, cx).into_any_element(),
        SettingsTab::FileAssoc => render_settings_tab_file_assoc(this, p, cx).into_any_element(),
        SettingsTab::VideoComponents => {
            render_settings_tab_video_components(this, p, cx).into_any_element()
        }
        SettingsTab::AboutUpdate => {
            render_settings_tab_about_update(this, p, cx).into_any_element()
        }
    };

    let modal_card = if sidebar_layout {
        let app_icon = this.app_icon.clone();
        div()
            .id("settings-modal-card")
            .w(px(modal_w))
            .h(px(modal_h))
            .rounded(px(12.0))
            .bg(p.panel_bg)
            .border_1()
            .border_color(p.glass_border_outer)
            .flex()
            .flex_row()
            .overflow_hidden()
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            // Left navigation rail
            .child(
                div()
                    .w(px(196.0))
                    .h_full()
                    .flex_none()
                    .bg(p.chrome_bg)
                    .border_r_1()
                    .border_color(p.border)
                    .p(px(14.0))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            // Brand header
                            .child(
                                div()
                                    .px(px(6.0))
                                    .pt(px(2.0))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(9.0))
                                    .when_some(app_icon, |el, ico| {
                                        el.child(
                                            img(ico)
                                                .w(px(24.0))
                                                .h(px(24.0))
                                                .rounded(px(6.0))
                                                .object_fit(ObjectFit::Contain),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(p.text)
                                                    .child("LumeView"),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(p.text_dim)
                                                    .child("偏好设置"),
                                            ),
                                    ),
                            )
                            // Navigation items
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .children(nav_items.into_iter().map(
                                        |(id, target, label, ico, motion, dot)| {
                                            let active = tab == target;
                                            let fg = if active { p.accent } else { p.text_muted };
                                            let prog = this.icon_anim_progress(id);
                                            div()
                                                .id(id)
                                                .h(px(36.0))
                                                .px(px(8.0))
                                                .rounded(px(8.0))
                                                .bg(if active {
                                                    p.surface_active
                                                } else {
                                                    rgba(0x00000000)
                                                })
                                                .border_1()
                                                .border_color(if active {
                                                    p.border
                                                } else {
                                                    rgba(0x00000000)
                                                })
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .cursor_pointer()
                                                .hover(move |s| {
                                                    if active {
                                                        s.bg(p.surface_active)
                                                    } else {
                                                        s.bg(p.surface).text_color(p.text)
                                                    }
                                                })
                                                .on_hover(cx.listener(move |t, hovered, w, cx| {
                                                    if *hovered {
                                                        t.trigger_icon_anim(id, w, cx);
                                                    }
                                                }))
                                                .on_click(cx.listener(move |t, _, _, cx| {
                                                    t.set_settings_tab(target, cx)
                                                }))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px(8.0))
                                                        .child(
                                                            div()
                                                                .w(px(3.0))
                                                                .h(px(14.0))
                                                                .rounded(px(2.0))
                                                                .bg(if active {
                                                                    p.accent
                                                                } else {
                                                                    rgba(0x00000000)
                                                                }),
                                                        )
                                                        .child(icons::icon_animated(
                                                            ico,
                                                            14.0,
                                                            fg,
                                                            motion,
                                                            prog,
                                                        ))
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_weight(if active {
                                                                    FontWeight::SEMIBOLD
                                                                } else {
                                                                    FontWeight::MEDIUM
                                                                })
                                                                .text_color(fg)
                                                                .child(label),
                                                        ),
                                                )
                                                .when_some(dot, |el, col| {
                                                    el.child(
                                                        div()
                                                            .w(px(6.0))
                                                            .h(px(6.0))
                                                            .rounded(px(999.0))
                                                            .bg(col),
                                                    )
                                                })
                                        },
                                    )),
                            ),
                    )
                    // Sidebar footer
                    .child(
                        div()
                            .px(px(4.0))
                            .pt(px(10.0))
                            .border_t_1()
                            .border_color(p.border)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .bg(p.surface)
                                    .text_xs()
                                    .text_color(p.text_muted)
                                    .child(format!("v{APP_VERSION}")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .px(px(5.0))
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .bg(p.surface)
                                            .border_1()
                                            .border_color(p.border)
                                            .text_xs()
                                            .text_color(p.text_muted)
                                            .child("Esc"),
                                    )
                                    .child(div().text_xs().text_color(p.text_dim).child("关闭")),
                            ),
                    ),
            )
            // Right content pane
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .bg(p.panel_bg)
                    .child(
                        div()
                            .flex_none()
                            .px(px(22.0))
                            .py(px(14.0))
                            .border_b_1()
                            .border_color(p.border)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .flex_none()
                                            .w(px(30.0))
                                            .h(px(30.0))
                                            .rounded(px(8.0))
                                            .bg(p.accent_bg)
                                            .border_1()
                                            .border_color(p.border)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(icons::icon(page_icon, 15.0, p.accent)),
                                    )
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
                                                    .child(page_title),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(p.text_dim)
                                                    .child(page_subtitle),
                                            ),
                                    ),
                            )
                            .child(close_btn),
                    )
                    .when_some(render_transfer_banner(this, p, cx), |el, bar| {
                        el.child(
                            div()
                                .flex_none()
                                .px(px(22.0))
                                .py(px(10.0))
                                .bg(p.panel_bg)
                                .border_b_1()
                                .border_color(p.border)
                                .child(bar),
                        )
                    })
                    .child(
                        div()
                            .id("settings-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(22.0))
                            .py(px(16.0))
                            .flex()
                            .flex_col()
                            .gap(px(16.0))
                            .child(body_content),
                    ),
            )
    } else {
        // Compact / Portrait RDP responsive layout
        div()
            .id("settings-modal-card")
            .w(px(modal_w))
            .max_h(px(modal_h))
            .rounded(px(10.0))
            .bg(p.panel_bg)
            .border_1()
            .border_color(p.border)
            .flex()
            .flex_col()
            .overflow_hidden()
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .px(px(14.0))
                    .py(px(10.0))
                    .bg(p.chrome_bg)
                    .border_b_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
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
                                    .child("LumeView 设置"),
                            )
                            .child(close_btn),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(4.0))
                            .children(nav_items.into_iter().map(
                                |(id, target, label, ico, motion, dot)| {
                                    let active = tab == target;
                                    let fg = if active { p.accent } else { p.text_muted };
                                    let prog = this.icon_anim_progress(id);
                                    div()
                                        .id(id)
                                        .px(px(9.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(if active {
                                            p.surface_active
                                        } else {
                                            rgba(0x00000000)
                                        })
                                        .border_1()
                                        .border_color(if active {
                                            p.accent
                                        } else {
                                            rgba(0x00000000)
                                        })
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(5.0))
                                        .cursor_pointer()
                                        .hover(move |s| {
                                            if active {
                                                s.bg(p.surface_active)
                                            } else {
                                                s.bg(p.surface).text_color(p.text)
                                            }
                                        })
                                        .on_hover(cx.listener(move |t, hovered, w, cx| {
                                            if *hovered {
                                                t.trigger_icon_anim(id, w, cx);
                                            }
                                        }))
                                        .on_click(cx.listener(move |t, _, _, cx| {
                                            t.set_settings_tab(target, cx)
                                        }))
                                        .child(icons::icon_animated(ico, 13.0, fg, motion, prog))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(if active {
                                                    FontWeight::SEMIBOLD
                                                } else {
                                                    FontWeight::MEDIUM
                                                })
                                                .text_color(fg)
                                                .child(label),
                                        )
                                        .when_some(dot, |el, col| {
                                            el.child(
                                                div()
                                                    .w(px(5.0))
                                                    .h(px(5.0))
                                                    .rounded(px(999.0))
                                                    .bg(col),
                                            )
                                        })
                                },
                            )),
                    ),
            )
            .when_some(render_transfer_banner(this, p, cx), |el, bar| {
                el.child(
                    div()
                        .flex_none()
                        .px(px(14.0))
                        .py(px(8.0))
                        .bg(p.panel_bg)
                        .border_b_1()
                        .border_color(p.border)
                        .child(bar),
                )
            })
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(14.0))
                    .py(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(body_content),
            )
    };

    div()
        .id("settings-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x0000008c))
        .flex()
        .items_center()
        .justify_center()
        .p(px(16.0))
        .occlude()
        .on_click(cx.listener(|t, _, _, cx| {
            cx.stop_propagation();
            t.show_settings = false;
            cx.notify();
        }))
        .child(modal_card)
}

fn settings_section(
    title: impl Into<gpui::SharedString>,
    trailing: Option<gpui::AnyElement>,
    body: Div,
    p: Palette,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .px(px(2.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text_muted)
                        .child(title.into()),
                )
                .when_some(trailing, |el, tr| el.child(tr)),
        )
        .child(
            body.rounded(px(10.0))
                .bg(p.glass_bar)
                .border_1()
                .border_color(p.border)
                .overflow_hidden(),
        )
}

fn settings_status_badge(
    label: impl Into<gpui::SharedString>,
    dot_color: Rgba,
    text_color: Rgba,
    bg_color: Rgba,
) -> Div {
    div()
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(999.0))
        .bg(bg_color)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .child(
            div()
                .w(px(6.0))
                .h(px(6.0))
                .rounded(px(999.0))
                .bg(dot_color),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(text_color)
                .child(label.into()),
        )
}

fn settings_toggle_switch(checked: bool, p: Palette) -> Div {
    div()
        .flex_none()
        .w(px(36.0))
        .h(px(20.0))
        .rounded(px(10.0))
        .p(px(2.0))
        .bg(if checked { p.accent } else { p.chrome_bg })
        .border_1()
        .border_color(if checked { p.accent } else { p.border })
        .flex()
        .flex_row()
        .items_center()
        .when(checked, |el| el.justify_end())
        .child(
            div()
                .w(px(14.0))
                .h(px(14.0))
                .rounded(px(7.0))
                .bg(if checked { p.accent_text } else { p.text_muted }),
        )
}

fn settings_toggle_row(
    id: &'static str,
    title: impl Into<gpui::SharedString>,
    subtitle: impl Into<gpui::SharedString>,
    checked: bool,
    top_divider: bool,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px(px(14.0))
        .py(px(11.0))
        .when(top_divider, |el| el.border_t_1().border_color(p.border))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(14.0))
        .cursor_pointer()
        .hover(move |s| s.bg(p.surface))
        .on_click(on_click)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_dim)
                        .child(subtitle.into()),
                ),
        )
        .child(settings_toggle_switch(checked, p))
}

fn settings_control_row(
    title: impl Into<gpui::SharedString>,
    subtitle: impl Into<gpui::SharedString>,
    top_divider: bool,
    p: Palette,
    control: impl IntoElement,
) -> Div {
    div()
        .px(px(14.0))
        .py(px(11.0))
        .when(top_divider, |el| el.border_t_1().border_color(p.border))
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            div()
                .flex_1()
                .min_w(px(180.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_dim)
                        .child(subtitle.into()),
                ),
        )
        .child(control)
}

fn settings_segment_group(p: Palette) -> Div {
    div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(7.0))
        .bg(p.chrome_bg)
        .border_1()
        .border_color(p.border)
}

fn settings_segment_item(
    id: impl Into<ElementId>,
    label: impl Into<gpui::SharedString>,
    active: bool,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .px(px(9.0))
        .py(px(4.0))
        .rounded(px(5.0))
        .bg(if active {
            p.surface_active
        } else {
            rgba(0x00000000)
        })
        .border_1()
        .border_color(if active {
            p.border
        } else {
            rgba(0x00000000)
        })
        .text_xs()
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(if active { p.accent } else { p.text_muted })
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s.bg(p.surface_active)
            } else {
                s.bg(p.surface).text_color(p.text)
            }
        })
        .active(move |s| s.bg(p.surface_active))
        .on_click(on_click)
        .child(label.into())
}

fn settings_btn(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    leading_icon: Option<&'static [u8]>,
    style: SettingsBtnStyle,
    enabled: bool,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let (bg, border, fg, weight) = if !enabled {
        (p.chrome_bg, p.border, p.text_dim, FontWeight::NORMAL)
    } else {
        match style {
            SettingsBtnStyle::Primary => (p.accent, p.accent, p.accent_text, FontWeight::SEMIBOLD),
            SettingsBtnStyle::Secondary => (p.surface, p.border, p.text, FontWeight::MEDIUM),
            SettingsBtnStyle::Subtle => {
                (rgba(0x00000000), p.border, p.text_muted, FontWeight::NORMAL)
            }
            SettingsBtnStyle::Danger => (
                rgba(0x00000000),
                p.border,
                p.danger_hover,
                FontWeight::NORMAL,
            ),
        }
    };

    div()
        .id(id)
        .h(px(26.0))
        .px(px(11.0))
        .rounded(px(6.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .text_xs()
        .font_weight(weight)
        .text_color(fg)
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(move |s| match style {
                    SettingsBtnStyle::Primary => s.bg(p.accent).opacity(0.9),
                    SettingsBtnStyle::Secondary => s.bg(p.surface_hover),
                    SettingsBtnStyle::Subtle => s.bg(p.surface).text_color(p.text),
                    SettingsBtnStyle::Danger => s.bg(p.surface),
                })
                .active(move |s| s.opacity(0.82))
                .on_click(on_click)
        })
        .when_some(leading_icon, |el, ico| el.child(icons::icon(ico, 13.0, fg)))
        .child(label.into())
}

fn format_transfer_detail(prog: &crate::updater::TransferProgress) -> String {
    match prog.phase {
        TransferPhase::Downloading => {
            if prog.total > 0 {
                format!(
                    "{} / {} ({:.0}%)",
                    format_file_size(prog.downloaded),
                    format_file_size(prog.total),
                    prog.download_ratio() * 100.0
                )
            } else if prog.downloaded > 0 {
                format!("已下载 {}（大小未知）", format_file_size(prog.downloaded))
            } else {
                "连接中…".to_string()
            }
        }
        _ => format!("{:.0}%", prog.overall_ratio() * 100.0),
    }
}

fn render_transfer_progress_track(ratio: f32, indeterminate: bool, p: Palette) -> impl IntoElement {
    let fill = if indeterminate {
        1.0
    } else {
        ratio.clamp(0.04, 1.0)
    };
    let bar_color = if indeterminate {
        Rgba {
            r: p.accent.r,
            g: p.accent.g,
            b: p.accent.b,
            a: 0.35,
        }
    } else {
        p.accent
    };
    div()
        .w_full()
        .h(px(6.0))
        .rounded(px(3.0))
        .bg(p.chrome_bg)
        .overflow_hidden()
        .flex()
        .flex_row()
        .child(
            div()
                .h_full()
                .w(gpui::relative(fill))
                .rounded(px(3.0))
                .bg(bar_color),
        )
}

fn render_transfer_banner(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> Option<impl IntoElement> {
    let label = this.active_transfer_label.clone()?;
    let prog = this.transfer_progress.lock().clone();
    let ratio = prog.overall_ratio();
    let detail_text = format_transfer_detail(&prog);
    let cur_step = prog.phase.step_index();
    let steps: [(u8, &str); 4] = [(0, "1. 下载"), (1, "2. 校验"), (2, "3. 解压"), (3, "4. 安装")];

    Some(
        div()
            .p(px(12.0))
            .rounded(px(10.0))
            .bg(p.accent_bg)
            .border_1()
            .border_color(p.accent)
            .flex()
            .flex_col()
            .gap(px(7.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(format!("{label} · {}", prog.stage)),
                    )
                    .child(settings_btn(
                        "set-cancel-xfer",
                        "取消",
                        None,
                        SettingsBtnStyle::Danger,
                        true,
                        p,
                        cx.listener(|t, _, _, cx| t.cancel_active_transfer(cx)),
                    )),
            )
            .child(render_transfer_progress_track(
                ratio,
                prog.phase == TransferPhase::Downloading && prog.total == 0,
                p,
            ))
            .child(
                div()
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
                            .children(steps.into_iter().map(|(idx, name)| {
                                let done = cur_step > idx;
                                let active = cur_step == idx;
                                let fg = if active {
                                    p.accent
                                } else if done {
                                    p.success
                                } else {
                                    p.text_dim
                                };
                                div()
                                    .text_xs()
                                    .font_weight(if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(fg)
                                    .child(if done {
                                        format!("✓ {name}")
                                    } else {
                                        name.to_string()
                                    })
                            })),
                    )
                    .child(div().text_xs().text_color(p.text_muted).child(detail_text)),
            ),
    )
}

pub(crate) fn render_component_inline_progress(
    this: &LumeView,
    kind: ComponentKind,
    p: Palette,
) -> Option<impl IntoElement> {
    if this.active_transfer_component != Some(kind) {
        return None;
    }
    let prog = this.transfer_progress.lock().clone();
    let ratio = prog.overall_ratio();
    let detail_text = format_transfer_detail(&prog);

    Some(
        div()
            .px(px(14.0))
            .py(px(10.0))
            .bg(p.accent_bg)
            .border_t_1()
            .border_color(p.accent)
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
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(prog.stage),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_muted)
                            .child(detail_text),
                    ),
            )
            .child(render_transfer_progress_track(
                ratio,
                prog.phase == TransferPhase::Downloading && prog.total == 0,
                p,
            )),
    )
}

fn render_settings_tab_general(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let cur_interval = this.config.slideshow_interval_secs;
    let cur_cache = this.config.max_cache_mb;
    let start_minimal = this.config.start_minimal;
    let ui_animations = this.config.ui_animations;
    let wrap_around = this.config.wrap_around;
    let show_tree = this.config.show_folder_tree;
    let video_loop = this.config.video_loop;
    let pair_raw_jpg = this.config.pair_raw_jpg;

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(settings_section(
            "界面与浏览行为",
            None,
            div()
                .flex()
                .flex_col()
                .child(settings_control_row(
                    "打开图片默认模式",
                    "极简模式隐藏全部工具栏（底部悬停浮现），开文件夹自动进专业模式",
                    false,
                    p,
                    settings_segment_group(p)
                        .child(settings_segment_item(
                            "set-mode-minimal",
                            "极简模式",
                            start_minimal,
                            p,
                            cx.listener(|t, _, _, cx| t.set_start_minimal(true, cx)),
                        ))
                        .child(settings_segment_item(
                            "set-mode-enhanced",
                            "专业模式",
                            !start_minimal,
                            p,
                            cx.listener(|t, _, _, cx| t.set_start_minimal(false, cx)),
                        )),
                ))
                .child(settings_toggle_row(
                    "set-ui-anim",
                    "界面微动效",
                    "鼠标悬停在按钮与导航项上时播放轻快的图标微动画",
                    ui_animations,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_ui_animations(cx)),
                ))
                .child(settings_toggle_row(
                    "set-tree",
                    "专业模式显示侧边目录树",
                    "在左侧展示当前目录结构，随时可用快捷键 F 展开或收起",
                    show_tree,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_default_folder_tree(cx)),
                ))
                .child(settings_toggle_row(
                    "set-wrap",
                    "首尾循环翻页",
                    "浏览到第一张或最后一张时自动循环衔接",
                    wrap_around,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_wrap_around(cx)),
                ))
                .child(settings_toggle_row(
                    "set-vloop",
                    "视频自动循环播放",
                    "单视频播放结束后自动从头重播",
                    video_loop,
                    true,
                    p,
                    cx.listener(|t, _, w, cx| t.video_toggle_loop(w, cx)),
                ))
                .child(settings_toggle_row(
                    "set-pair-raw",
                    "联动处理同名 RAW 文件",
                    "删除、导出、归档、重命名或拖出 JPG 时同步操作同名 RAW",
                    pair_raw_jpg,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_pair_raw_jpg(cx)),
                )),
            p,
        ))
        .child(settings_section(
            "播放与解码缓存",
            Some(
                settings_status_badge(
                    format!(
                        "已用 {:.0} MB · {} 张",
                        this.cache.cache_usage_mb(),
                        this.cache.cached_count()
                    ),
                    p.accent,
                    p.text_muted,
                    p.surface,
                )
                .into_any_element(),
            ),
            div()
                .flex()
                .flex_col()
                .child(settings_control_row(
                    "幻灯片播放间隔",
                    "自动轮播时每张图片的停留时间",
                    false,
                    p,
                    settings_segment_group(p).children([1.0_f32, 2.0, 3.0, 5.0, 10.0].into_iter().map(
                        |s| {
                            let active = (cur_interval - s).abs() < 0.1;
                            settings_segment_item(
                                ElementId::named_usize("set-slide", s as usize),
                                format!("{s:.0}s"),
                                active,
                                p,
                                cx.listener(move |t, _, _, cx| t.set_slideshow_interval(s, cx)),
                            )
                        },
                    )),
                ))
                .child(settings_control_row(
                    "内存图像缓存上限",
                    "预解码相邻图片的常驻内存额度，越大连翻越顺滑",
                    true,
                    p,
                    settings_segment_group(p).children([256usize, 512, 1024, 2048].into_iter().map(
                        |mb| {
                            let label = if mb >= 1024 {
                                format!("{} GB", mb / 1024)
                            } else {
                                format!("{mb} MB")
                            };
                            settings_segment_item(
                                ElementId::named_usize("set-cache", mb),
                                label,
                                cur_cache == mb,
                                p,
                                cx.listener(move |t, _, _, cx| t.set_max_cache_mb(mb, cx)),
                            )
                        },
                    )),
                )),
            p,
        ))
}

fn render_settings_tab_file_assoc(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    use crate::file_assoc::FileAssocScope;

    let registered = this.file_assoc_registered;
    let busy = this.file_assoc_busy;
    let ctx_menu = this.context_menu_registered;
    let inc_raw = this.config.file_assoc_include_raw;
    let inc_vid = this.config.file_assoc_include_video;
    let scope = this.config.file_assoc_scope;

    let reg_count =
        crate::file_assoc::extensions_for_registration_detailed(inc_raw, inc_vid, scope).len();
    let total_statuses = this.format_assoc_statuses.len();
    let owned_statuses = this
        .format_assoc_statuses
        .iter()
        .filter(|s| s.is_lumeview)
        .count();

    let (img_n, raw_n, vid_n) = match scope {
        FileAssocScope::Core => (4usize, 4usize, 3usize),
        FileAssocScope::Common => (11usize, 8usize, 7usize),
        FileAssocScope::Full => (30usize, 19usize, 20usize),
    };

    let reg_status_badge = if registered {
        settings_status_badge("已注册", p.success, p.success, p.accent_bg)
    } else {
        settings_status_badge("未注册", p.text_dim, p.text_muted, p.surface)
    };

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        // Section 1: Instant Explorer Context Menu
        .child(settings_section(
            "资源管理器右键菜单",
            Some(
                if ctx_menu {
                    settings_status_badge("已启用", p.success, p.success, p.accent_bg)
                } else {
                    settings_status_badge("未启用", p.text_dim, p.text_muted, p.surface)
                }
                .into_any_element(),
            ),
            div().flex().flex_col().child(settings_toggle_row(
                "set-ctx-menu",
                "添加右键「用 LumeView 查看 / 播放 / 浏览」",
                "在图片、视频及文件夹右键菜单中添加快捷入口，一键即时生效",
                ctx_menu,
                false,
                p,
                cx.listener(|t, _, _, cx| t.toggle_context_menu(cx)),
            )),
            p,
        ))
        // Section 2: Default App Registration (clean per-user HKCU)
        .child(settings_section(
            "系统默认打开方式",
            Some(reg_status_badge.into_any_element()),
            div()
                .flex()
                .flex_col()
                .child(settings_control_row(
                    "注册格式范围",
                    format!("当前基础图片 {img_n} 项，范围越精简点选越快"),
                    false,
                    p,
                    settings_segment_group(p)
                        .child(settings_segment_item(
                            "set-assoc-core",
                            "极速核心",
                            scope == FileAssocScope::Core,
                            p,
                            cx.listener(|t, _, _, cx| {
                                t.set_file_assoc_scope(FileAssocScope::Core, cx)
                            }),
                        ))
                        .child(settings_segment_item(
                            "set-assoc-compact",
                            "常用精简",
                            scope == FileAssocScope::Common,
                            p,
                            cx.listener(|t, _, _, cx| {
                                t.set_file_assoc_scope(FileAssocScope::Common, cx)
                            }),
                        ))
                        .child(settings_segment_item(
                            "set-assoc-all",
                            "全量",
                            scope == FileAssocScope::Full,
                            p,
                            cx.listener(|t, _, _, cx| {
                                t.set_file_assoc_scope(FileAssocScope::Full, cx)
                            }),
                        )),
                ))
                .child(settings_toggle_row(
                    "set-assoc-raw",
                    format!("包含相机 RAW（{raw_n} 项）"),
                    "ARW / CR2 / CR3 / NEF / DNG 等主流相机原片",
                    inc_raw,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_file_assoc_raw(cx)),
                ))
                .child(settings_toggle_row(
                    "set-assoc-vid",
                    format!("包含视频格式（{vid_n} 项）"),
                    "MP4 / MKV / MOV 等常用视频容器",
                    inc_vid,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_file_assoc_video(cx)),
                ))
                // Clean single-row action footer
                .child(
                    div()
                        .px(px(14.0))
                        .py(px(11.0))
                        .bg(p.chrome_bg)
                        .border_t_1()
                        .border_color(p.border)
                        .flex()
                        .flex_col()
                        .gap(px(7.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(settings_btn(
                                    "set-reg-open",
                                    if busy {
                                        "处理中…".to_string()
                                    } else {
                                        format!("注册 {reg_count} 项并打开默认应用")
                                    },
                                    None,
                                    SettingsBtnStyle::Primary,
                                    !busy,
                                    p,
                                    cx.listener(|t, _, _, cx| t.register_default_app(true, cx)),
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(settings_btn(
                                            "set-open-only",
                                            "打开系统设置",
                                            None,
                                            SettingsBtnStyle::Subtle,
                                            true,
                                            p,
                                            cx.listener(|t, _, _, cx| {
                                                t.open_default_apps_settings(cx)
                                            }),
                                        ))
                                        .when(registered, |el| {
                                            el.child(settings_btn(
                                                "set-unreg",
                                                "取消注册",
                                                None,
                                                SettingsBtnStyle::Danger,
                                                !busy,
                                                p,
                                                cx.listener(|t, _, _, cx| {
                                                    t.unregister_default_app(cx)
                                                }),
                                            ))
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_dim)
                                .child("受 Windows 11 限制，注册后需在弹出的系统设置页点选确认。"),
                        ),
                ),
            p,
        ))
        // Section 3: Live format ownership grid
        .child(settings_section(
            format!("实时接管状态（{owned_statuses} / {total_statuses} 已设为默认）"),
            Some(
                settings_btn(
                    "set-assoc-refresh",
                    "刷新",
                    Some(icons::REFRESH),
                    SettingsBtnStyle::Subtle,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| {
                        t.refresh_file_assoc_status(cx);
                        t.show_toast("已刷新系统默认关联状态", cx);
                    }),
                )
                .into_any_element(),
            ),
            div()
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .when(
                    this.format_assoc_statuses.is_empty() && this.file_assoc_probing,
                    |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(p.text_dim)
                                .child("正在后台检测系统默认关联状态…"),
                        )
                    },
                )
                .when(!this.format_assoc_statuses.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(6.0))
                            .children(this.format_assoc_statuses.iter().enumerate().map(|(i, st)| {
                                let owned = st.is_lumeview;
                                let app_short: String = st.current_app.chars().take(10).collect();
                                div()
                                    .id(ElementId::named_usize("assoc-st", i))
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .bg(if owned { p.accent_bg } else { p.chrome_bg })
                                    .border_1()
                                    .border_color(if owned { p.success } else { p.border })
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .text_xs()
                                    .when(!owned, |el| {
                                        el.cursor_pointer()
                                            .hover(move |s| s.bg(p.surface_hover))
                                            .on_click(cx.listener(|t, _, _, cx| {
                                                t.register_default_app(true, cx);
                                            }))
                                    })
                                    .child(
                                        div()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if owned { p.success } else { p.text })
                                            .child(if owned {
                                                format!("✓ .{}", st.ext.to_ascii_uppercase())
                                            } else {
                                                format!(".{}", st.ext.to_ascii_uppercase())
                                            }),
                                    )
                                    .when(!owned, |el| {
                                        el.child(
                                            div()
                                                .text_color(p.text_dim)
                                                .child(format!("· {app_short}")),
                                        )
                                    })
                            })),
                    )
                })
                .when(owned_statuses < total_statuses, |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(p.text_dim)
                            .child("点击灰色后缀可跳转系统默认应用页确认。"),
                    )
                }),
            p,
        ))
}

fn render_settings_tab_video_components(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let cs = &this.component_status;
    let busy = this.active_transfer_label.is_some();
    let engine = this.config.video_engine;
    let hwdec = this.config.video_hwdec;
    let hdr_pass = this.config.video_hdr_passthrough;

    let mpv_ok = cs.mpv_path.is_some() || this.mpv_dll_path.is_some();
    let mpv_path_display = cs
        .mpv_path
        .as_ref()
        .or(this.mpv_dll_path.as_ref())
        .map(|d| d.display().to_string());
    let mpv_meta = if mpv_path_display.is_some() {
        let src = cs.mpv_source.map(|s| s.label()).unwrap_or("已检测");
        let api = cs
            .mpv_api_version
            .map(|(ma, mi)| format!(" · API v{ma}.{mi}"))
            .unwrap_or_default();
        let tag = cs
            .mpv_managed
            .as_ref()
            .map(|m| format!(" · 托管版本 {}", m.tag))
            .unwrap_or_default();
        format!("{src}{api}{tag}")
    } else {
        "未安装。安装后单视频将启用 GPU 零拷贝硬解、原声音频同步与 HDR 直通/高质量色调映射（约 29 MB，按需加载，看图零占用）。".to_string()
    };

    let ff_ok = cs.ffmpeg_tools.is_some() || this.video_tools.is_some();
    let ff_path_display = cs
        .ffmpeg_tools
        .as_ref()
        .or(this.video_tools.as_ref())
        .map(|t| t.ffmpeg.display().to_string());
    let ff_meta = if ff_path_display.is_some() {
        let src = cs.ffmpeg_source.map(|s| s.label()).unwrap_or("已检测");
        let tag = cs
            .ffmpeg_managed
            .as_ref()
            .map(|m| format!(" · 托管日期 {}", m.tag))
            .unwrap_or_default();
        let ver = cs
            .ffmpeg_caps
            .as_ref()
            .map(|c| c.version_line.as_str())
            .filter(|v| !v.is_empty())
            .map(|v| format!(" · {v}"))
            .unwrap_or_default();
        format!("{src}{tag}{ver}")
    } else {
        "未安装。用于生成视频缩略图、多视频同屏对比以及 libmpv 不可用时的兜底播放（官方 LGPL 共享版约 82 MB）。".to_string()
    };

    let mpv_up_to_date = cs
        .mpv_managed
        .as_ref()
        .zip(this.mpv_release.as_ref())
        .is_some_and(|(m, r)| m.tag == r.tag_name && m.asset_name == r.asset_name);
    let ff_up_to_date = cs
        .ffmpeg_managed
        .as_ref()
        .zip(this.ffmpeg_release.as_ref())
        .is_some_and(|(m, r)| m.tag == r.tag_name && m.asset_name == r.asset_name);

    let mpv_install_label = match (&this.mpv_release, mpv_ok, mpv_up_to_date) {
        (Some(_), true, true) => "重新安装".to_string(),
        (Some(r), true, false) => {
            format!("更新到 {} ({})", r.tag_name, format_file_size(r.asset_size))
        }
        (Some(r), false, _) => {
            format!("一键安装 {} ({})", r.tag_name, format_file_size(r.asset_size))
        }
        (None, true, _) => "重装/更新托管版".to_string(),
        (None, false, _) => "一键下载安装".to_string(),
    };
    let ff_install_label = match (&this.ffmpeg_release, ff_ok, ff_up_to_date) {
        (Some(_), true, true) => "重新安装".to_string(),
        (Some(r), true, false) => {
            format!("更新到 {} ({})", r.tag_name, format_file_size(r.asset_size))
        }
        (Some(r), false, _) => {
            format!("一键安装 {} ({})", r.tag_name, format_file_size(r.asset_size))
        }
        (None, true, _) => "重装/更新托管版".to_string(),
        (None, false, _) => "一键下载安装".to_string(),
    };

    let mpv_primary = !mpv_ok || (this.mpv_release.is_some() && !mpv_up_to_date);
    let ff_primary = !ff_ok || (this.ffmpeg_release.is_some() && !ff_up_to_date);

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        // Section 1: Video Engine & HDR Strategy
        .child(settings_section(
            "视频引擎与 HDR 策略",
            Some(
                settings_btn(
                    "set-comp-reprobe",
                    if this.component_probing {
                        "检测中…"
                    } else {
                        "重新检测"
                    },
                    Some(icons::REFRESH),
                    SettingsBtnStyle::Subtle,
                    !this.component_probing,
                    p,
                    cx.listener(|t, _, _, cx| t.refresh_local_component_status(cx)),
                )
                .into_any_element(),
            ),
            div()
                .flex()
                .flex_col()
                .child(settings_control_row(
                    "默认播放引擎",
                    "优先调用 libmpv 硬解与音频，未安装时回退 FFmpeg",
                    false,
                    p,
                    settings_segment_group(p)
                        .child(settings_segment_item(
                            "set-eng-auto",
                            "自动 (libmpv)",
                            engine == VideoEnginePreference::Auto,
                            p,
                            cx.listener(|t, _, w, cx| {
                                t.set_video_engine(VideoEnginePreference::Auto, w, cx)
                            }),
                        ))
                        .child(settings_segment_item(
                            "set-eng-ff",
                            "仅 FFmpeg",
                            engine == VideoEnginePreference::FfmpegOnly,
                            p,
                            cx.listener(|t, _, w, cx| {
                                t.set_video_engine(VideoEnginePreference::FfmpegOnly, w, cx)
                            }),
                        )),
                ))
                .child(settings_toggle_row(
                    "set-vid-hwdec",
                    "D3D11VA GPU 硬件解码",
                    "显著降低 4K / 高帧率视频解码的 CPU 占用",
                    hwdec,
                    true,
                    p,
                    cx.listener(|t, _, w, cx| t.toggle_video_hwdec(w, cx)),
                ))
                .child(settings_toggle_row(
                    "set-vid-hdr",
                    "libmpv HDR 原生直通",
                    "HDR 显示器下直出高动态范围；SDR 屏幕下自动高质量色调映射",
                    hdr_pass,
                    true,
                    p,
                    cx.listener(|t, _, w, cx| t.toggle_video_hdr_passthrough(w, cx)),
                ))
                .child(settings_control_row(
                    "HDR 输出模式",
                    "target 按显示器峰值映射防过曝；source 直出原片元数据交由显示器处理",
                    true,
                    p,
                    settings_segment_group(p)
                        .child(settings_segment_item(
                            "set-hdr-target",
                            "精准映射",
                            this.config.video_hdr_hint_mode == VideoHdrHintMode::Target,
                            p,
                            cx.listener(|t, _, w, cx| {
                                t.set_video_hdr_hint_mode(VideoHdrHintMode::Target, w, cx)
                            }),
                        ))
                        .child(settings_segment_item(
                            "set-hdr-source",
                            "原片直出",
                            this.config.video_hdr_hint_mode == VideoHdrHintMode::Source,
                            p,
                            cx.listener(|t, _, w, cx| {
                                t.set_video_hdr_hint_mode(VideoHdrHintMode::Source, w, cx)
                            }),
                        )),
                )),
            p,
        ))
        // Section 1.5: Optional NVIDIA / libmpv Video Enhancements
        .child(settings_section(
            "高级视频增强（N 卡 · 单视频 libmpv）",
            None,
            div()
                .flex()
                .flex_col()
                .child(settings_toggle_row(
                    "set-vid-vsr",
                    "RTX VSR 2× 超分",
                    "D3D11VA 零拷贝超分（需 RTX 20+ 且在 NVIDIA App 开启）",
                    this.config.video_sr_mode == VideoSuperResMode::RtxVsr2x,
                    true,
                    p,
                    cx.listener(|t, _, w, cx| t.toggle_video_vsr(w, cx)),
                ))
                .child(settings_toggle_row(
                    "set-vid-rtx-hdr",
                    "RTX Video HDR",
                    "SDR→HDR10 增强（需 Windows HDR 开启，可与 VSR 同开）",
                    this.config.video_rtx_hdr,
                    true,
                    p,
                    cx.listener(|t, _, w, cx| t.toggle_video_rtx_hdr(w, cx)),
                ))
                .child(settings_control_row(
                    "补帧 / 平滑模式",
                    "均运行于 D3D11 管线并随屏幕刷新率自适应；播放时也可从底部「增强」切换",
                    true,
                    p,
                    settings_segment_group(p)
                        .child(settings_segment_item(
                            "set-interp-off",
                            "关",
                            this.config.video_interp_mode == VideoInterpMode::Off,
                            p,
                            cx.listener(|t, _, w, cx| {
                                t.set_video_interp_mode(VideoInterpMode::Off, w, cx)
                            }),
                        ))
                        .child(settings_segment_item(
                            "set-interp-res",
                            "平滑",
                            this.config.video_interp_mode == VideoInterpMode::DisplayResample,
                            p,
                            cx.listener(|t, _, w, cx| {
                                t.set_video_interp_mode(VideoInterpMode::DisplayResample, w, cx)
                            }),
                        ))
                        .child(settings_segment_item(
                            "set-interp-mot",
                            "运动",
                            this.config.video_interp_mode == VideoInterpMode::PlaceboMotion,
                            p,
                            cx.listener(|t, _, w, cx| {
                                t.set_video_interp_mode(VideoInterpMode::PlaceboMotion, w, cx)
                            }),
                        )),
                )),
            p,
        ))
        // Section 2: Optional External Components
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .px(px(2.0))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text_muted)
                        .child("按需可选外部组件（仅视频场景加载，看图零开销）"),
                )
                // libmpv card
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
                                .p(px(14.0))
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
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
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(p.text)
                                                        .child("libmpv-2.dll"),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(p.text_dim)
                                                        .child("推荐 · D3D11VA 硬解 · WASAPI 音频 · HDR"),
                                                ),
                                        )
                                        .child(if mpv_ok {
                                            settings_status_badge(
                                                "已就绪",
                                                p.success,
                                                p.success,
                                                p.accent_bg,
                                            )
                                        } else {
                                            settings_status_badge(
                                                "未安装",
                                                p.warning,
                                                p.warning,
                                                p.surface,
                                            )
                                        }),
                                )
                                .child(div().text_xs().text_color(p.text_muted).child(mpv_meta))
                                .when_some(mpv_path_display, |el, path_s| {
                                    el.child(
                                        div()
                                            .px(px(9.0))
                                            .py(px(5.0))
                                            .rounded(px(6.0))
                                            .bg(p.chrome_bg)
                                            .border_1()
                                            .border_color(p.border)
                                            .text_xs()
                                            .text_color(p.text_dim)
                                            .child(path_s),
                                    )
                                })
                                .when_some(this.mpv_release.as_ref(), |el, rel| {
                                    el.child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if mpv_up_to_date {
                                                p.success
                                            } else {
                                                p.accent
                                            })
                                            .child(if mpv_up_to_date {
                                                format!(
                                                    "✓ 当前已是最新官方 LGPL 构建（{} · {}）",
                                                    rel.tag_name, rel.published_at
                                                )
                                            } else {
                                                format!(
                                                    "发现新版官方 LGPL 构建：{}（{} · {} · SHA-256）",
                                                    rel.tag_name,
                                                    rel.published_at,
                                                    format_file_size(rel.asset_size)
                                                )
                                            }),
                                    )
                                })
                                .when_some(this.mpv_check_error.as_ref(), |el, err| {
                                    el.child(
                                        div().text_xs().text_color(p.danger_hover).child(err.clone()),
                                    )
                                }),
                        )
                        .when_some(
                            render_component_inline_progress(this, ComponentKind::Mpv, p),
                            |el, bar| el.child(bar),
                        )
                        // Structured 2-side footer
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
                                            "set-mpv-install",
                                            mpv_install_label,
                                            None,
                                            if mpv_primary {
                                                SettingsBtnStyle::Primary
                                            } else {
                                                SettingsBtnStyle::Secondary
                                            },
                                            !busy,
                                            p,
                                            cx.listener(|t, _, w, cx| {
                                                t.start_component_install(
                                                    ComponentKind::Mpv,
                                                    w,
                                                    cx,
                                                )
                                            }),
                                        ))
                                        .child(settings_btn(
                                            "set-mpv-check",
                                            if this.mpv_checking {
                                                "检查中…"
                                            } else {
                                                "检查更新"
                                            },
                                            None,
                                            SettingsBtnStyle::Secondary,
                                            !this.mpv_checking && !busy,
                                            p,
                                            cx.listener(|t, _, _, cx| {
                                                t.check_component_update(ComponentKind::Mpv, cx)
                                            }),
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(settings_btn(
                                            "set-mpv-pick",
                                            "指定路径…",
                                            None,
                                            SettingsBtnStyle::Subtle,
                                            !busy,
                                            p,
                                            cx.listener(|t, _, w, cx| t.pick_mpv_path(w, cx)),
                                        ))
                                        .when(this.config.mpv_path.is_some(), |el| {
                                            el.child(settings_btn(
                                                "set-mpv-reset",
                                                "恢复自动",
                                                None,
                                                SettingsBtnStyle::Subtle,
                                                !busy,
                                                p,
                                                cx.listener(|t, _, w, cx| {
                                                    t.clear_mpv_path(w, cx)
                                                }),
                                            ))
                                        })
                                        .when(cs.mpv_managed.is_some(), |el| {
                                            el.child(settings_btn(
                                                "set-mpv-rm",
                                                "移除托管",
                                                None,
                                                SettingsBtnStyle::Danger,
                                                !busy,
                                                p,
                                                cx.listener(|t, _, w, cx| {
                                                    t.remove_managed_component_ui(
                                                        ComponentKind::Mpv,
                                                        w,
                                                        cx,
                                                    )
                                                }),
                                            ))
                                        })
                                        .child(settings_btn(
                                            "set-mpv-web",
                                            "发布页 ↗",
                                            None,
                                            SettingsBtnStyle::Subtle,
                                            true,
                                            p,
                                            {
                                                let url = this
                                                    .mpv_release
                                                    .as_ref()
                                                    .map(|r| r.html_url.clone())
                                                    .unwrap_or_else(|| {
                                                        MPV_RELEASES_URL.to_string()
                                                    });
                                                cx.listener(move |t, _, _, cx| {
                                                    t.open_external_url(&url, cx)
                                                })
                                            },
                                        )),
                                ),
                        ),
                )
                // FFmpeg card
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
                                .p(px(14.0))
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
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
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(p.text)
                                                        .child("FFmpeg / FFprobe"),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(p.text_dim)
                                                        .child("视频缩略图 · 多视频对比 · 兜底播放"),
                                                ),
                                        )
                                        .child(if ff_ok {
                                            settings_status_badge(
                                                "已就绪",
                                                p.success,
                                                p.success,
                                                p.accent_bg,
                                            )
                                        } else {
                                            settings_status_badge(
                                                "未安装",
                                                p.warning,
                                                p.warning,
                                                p.surface,
                                            )
                                        }),
                                )
                                .child(div().text_xs().text_color(p.text_muted).child(ff_meta))
                                .when_some(cs.ffmpeg_caps.as_ref(), |el, caps| {
                                    el.child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .flex_wrap()
                                            .gap(px(6.0))
                                            .child(settings_status_badge(
                                                if caps.has_d3d11va {
                                                    "D3D11VA 硬解"
                                                } else {
                                                    "无 D3D11VA"
                                                },
                                                if caps.has_d3d11va {
                                                    p.success
                                                } else {
                                                    p.text_dim
                                                },
                                                if caps.has_d3d11va {
                                                    p.success
                                                } else {
                                                    p.text_dim
                                                },
                                                p.chrome_bg,
                                            ))
                                            .child(settings_status_badge(
                                                if caps.has_zscale_tonemap {
                                                    "zscale + Hable HDR→SDR"
                                                } else if caps.has_colorspace {
                                                    "基础色彩空间映射"
                                                } else {
                                                    "无 HDR 映射滤镜"
                                                },
                                                if caps.has_zscale_tonemap || caps.has_colorspace {
                                                    p.success
                                                } else {
                                                    p.text_dim
                                                },
                                                if caps.has_zscale_tonemap || caps.has_colorspace {
                                                    p.success
                                                } else {
                                                    p.text_dim
                                                },
                                                p.chrome_bg,
                                            )),
                                    )
                                })
                                .when_some(ff_path_display, |el, path_s| {
                                    el.child(
                                        div()
                                            .px(px(9.0))
                                            .py(px(5.0))
                                            .rounded(px(6.0))
                                            .bg(p.chrome_bg)
                                            .border_1()
                                            .border_color(p.border)
                                            .text_xs()
                                            .text_color(p.text_dim)
                                            .child(path_s),
                                    )
                                })
                                .when_some(this.ffmpeg_release.as_ref(), |el, rel| {
                                    el.child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if ff_up_to_date {
                                                p.success
                                            } else {
                                                p.accent
                                            })
                                            .child(if ff_up_to_date {
                                                format!(
                                                    "✓ 当前已是最新官方 LGPL 构建（{} · {}）",
                                                    rel.tag_name, rel.asset_name
                                                )
                                            } else {
                                                format!(
                                                    "发现新版官方 LGPL 构建：{}（{} · SHA-256）",
                                                    rel.asset_name,
                                                    format_file_size(rel.asset_size)
                                                )
                                            }),
                                    )
                                })
                                .when_some(this.ffmpeg_check_error.as_ref(), |el, err| {
                                    el.child(
                                        div().text_xs().text_color(p.danger_hover).child(err.clone()),
                                    )
                                }),
                        )
                        .when_some(
                            render_component_inline_progress(this, ComponentKind::Ffmpeg, p),
                            |el, bar| el.child(bar),
                        )
                        // Structured 2-side footer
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
                                            "set-ff-install",
                                            ff_install_label,
                                            None,
                                            if ff_primary {
                                                SettingsBtnStyle::Primary
                                            } else {
                                                SettingsBtnStyle::Secondary
                                            },
                                            !busy,
                                            p,
                                            cx.listener(|t, _, w, cx| {
                                                t.start_component_install(
                                                    ComponentKind::Ffmpeg,
                                                    w,
                                                    cx,
                                                )
                                            }),
                                        ))
                                        .child(settings_btn(
                                            "set-ff-check",
                                            if this.ffmpeg_checking {
                                                "检查中…"
                                            } else {
                                                "检查更新"
                                            },
                                            None,
                                            SettingsBtnStyle::Secondary,
                                            !this.ffmpeg_checking && !busy,
                                            p,
                                            cx.listener(|t, _, _, cx| {
                                                t.check_component_update(ComponentKind::Ffmpeg, cx)
                                            }),
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(settings_btn(
                                            "set-ffmpeg-pick",
                                            "指定路径…",
                                            None,
                                            SettingsBtnStyle::Subtle,
                                            !busy,
                                            p,
                                            cx.listener(|t, _, w, cx| t.pick_ffmpeg_path(w, cx)),
                                        ))
                                        .when(this.config.ffmpeg_path.is_some(), |el| {
                                            el.child(settings_btn(
                                                "set-ffmpeg-reset",
                                                "恢复自动",
                                                None,
                                                SettingsBtnStyle::Subtle,
                                                !busy,
                                                p,
                                                cx.listener(|t, _, w, cx| {
                                                    t.clear_ffmpeg_path(w, cx)
                                                }),
                                            ))
                                        })
                                        .when(cs.ffmpeg_managed.is_some(), |el| {
                                            el.child(settings_btn(
                                                "set-ff-rm",
                                                "移除托管",
                                                None,
                                                SettingsBtnStyle::Danger,
                                                !busy,
                                                p,
                                                cx.listener(|t, _, w, cx| {
                                                    t.remove_managed_component_ui(
                                                        ComponentKind::Ffmpeg,
                                                        w,
                                                        cx,
                                                    )
                                                }),
                                            ))
                                        })
                                        .child(settings_btn(
                                            "set-ff-web",
                                            "发布页 ↗",
                                            None,
                                            SettingsBtnStyle::Subtle,
                                            true,
                                            p,
                                            {
                                                let url = this
                                                    .ffmpeg_release
                                                    .as_ref()
                                                    .map(|r| r.html_url.clone())
                                                    .unwrap_or_else(|| {
                                                        FFMPEG_RELEASES_URL.to_string()
                                                    });
                                                cx.listener(move |t, _, _, cx| {
                                                    t.open_external_url(&url, cx)
                                                })
                                            },
                                        )),
                                ),
                        ),
                ),
        )
}

fn render_settings_tab_about_update(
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
                                                .child("轻量高性能 GPU 图片、相机 RAW 与视频浏览器"),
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
                                    "发行版 ↗",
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
                                .child("渲染引擎：Rust + GPUI (Direct3D 11)"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_dim)
                                .child("形态：单文件便携版"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_dim)
                                .child("网络策略：零后台常驻"),
                        ),
                ),
        )
        // Version Update Section
        .child(settings_section(
            "版本更新（GitHub Releases）",
            Some(
                settings_status_badge(
                    "仅手动按需检查",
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
                                .child("启动时绝不联网或驻留后台服务；点击检查后通过 Windows 原生 WinHTTP（自动跟随系统代理）查询新版本，下载后自动校验 SHA-256。"),
                        )
                        .when_some(this.app_release.as_ref(), |el, rel| {
                            let status_line = if rel.is_newer {
                                format!(
                                    "发现新版本 {}（发布于 {} · {}）",
                                    rel.tag_name,
                                    rel.published_at,
                                    if rel.asset_size > 0 {
                                        format_file_size(rel.asset_size)
                                    } else {
                                        "查看发布页".to_string()
                                    }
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
                                        "检查中…"
                                    } else {
                                        "检查新版本"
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
                                            format!("下载并准备更新 {}", rel.tag_name),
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
                                        StagedAppUpdate::ReadyToRestart { .. } => "立即替换并重启",
                                        StagedAppUpdate::ManualFolder { .. } => "打开更新文件夹",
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
                                "本次发布页 ↗",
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

fn render_gallery_strip(
    this: &mut LumeView,
    win_w: f32,
    compact_mode: bool,
    p: Palette,
    _liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    const ITEM_W: f32 = GALLERY_ITEM_W;
    const ITEM_PITCH: f32 = GALLERY_ITEM_PITCH;
    let badge_sz = if compact_mode { 25.0 } else { 19.0 };

    let view_w = win_w.max(600.0);
    let scroll = this.gallery_scroll_offset;
    let total = this.entries.len();
    let first = ((scroll / ITEM_PITCH).floor() as isize - 2).max(0) as usize;
    let visible_count = ((view_w / ITEM_PITCH).ceil() as usize) + 6;
    let last = (first + visible_count).min(total);
    let active_idx = this.current_index;
    let in_compare = this.compare_active;

    let mut items = Vec::with_capacity(last.saturating_sub(first));
    for i in first..last {
        let entry = &this.entries[i];
        let is_active = !this.compare_active && active_idx == Some(i);
        let is_video = entry.is_video();
        let is_raw = entry.is_raw();
        let has_paired_raw =
            !is_video && !is_raw && this.config.pair_raw_jpg && entry.companion_raw.is_some();
        let is_fav = this.is_favorite_entry(entry);
        let compare_idx = this.compare_selection.index_of(&entry.path);
        let is_compared = compare_idx.is_some();
        let is_batch_selected = !in_compare && this.gallery_selection.contains(&entry.path);
        let show_compare_badge = in_compare || is_compared;
        let thumb: Option<Arc<RenderImage>> = this.cache.get_thumb(&entry.path);
        if thumb.is_none() && !this.dragging && !this.compare_dragging {
            this.cache.request_thumb_async_only(&entry.path);
        }
        let ext_label = if thumb.is_none() {
            entry.ext.to_ascii_uppercase()
        } else {
            String::new()
        };
        let badge_path = entry.path.clone();
        let rc_path = entry.path.clone();
        let rc_cmp_path = entry.path.clone();
        let rc_fav_path = entry.path.clone();
        let left_px = i as f32 * ITEM_PITCH - scroll + 8.0;
        let border_col = if is_compared {
            p.badge_compare
        } else if is_batch_selected || is_active {
            p.accent
        } else {
            p.glass_border_outer
        };

        items.push(
            div()
                .id(ElementId::named_usize("gal", i))
                .absolute()
                .left(px(left_px))
                .top(px(8.0))
                .w(px(ITEM_W))
                .h(px(66.0))
                .rounded(px(8.0))
                .overflow_hidden()
                .bg(if is_active || is_compared || is_batch_selected {
                    p.surface_active
                } else {
                    p.surface
                })
                .border_2()
                .border_color(border_col)
                .cursor_pointer()
                .hover(move |s| {
                    s.border_color(if is_compared {
                        p.badge_compare
                    } else {
                        p.accent
                    })
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |t, event: &gpui::MouseDownEvent, w, cx| {
                        t.handle_gallery_thumb_mouse_down(i, event, w, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |t, e: &gpui::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        t.open_context_menu_for_path(
                            rc_path.clone(),
                            (f32::from(e.position.x), f32::from(e.position.y)),
                            cx,
                        );
                    }),
                )
                .on_click(cx.listener(move |t, event: &gpui::ClickEvent, w, cx| {
                    t.gallery_click_entry(i, event.modifiers(), w, cx);
                }))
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
                        .text_color(if is_video { p.badge_video } else { p.text_dim })
                        .child(ext_label)
                        .into_any_element()
                })
                .when(is_batch_selected, |el| {
                    el.child(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(rgba(0x38bdf826)),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(3.0))
                            .left(px(3.0))
                            .w(px(16.0))
                            .h(px(16.0))
                            .rounded(px(4.0))
                            .bg(p.accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.accent_text)
                            .child("✓"),
                    )
                })
                // Bottom-right VID / RAW / J+R badge.
                .when(is_video || is_raw || has_paired_raw, |el| {
                    let badge_bg = if is_video {
                        p.badge_video
                    } else if is_raw {
                        p.warning
                    } else {
                        p.badge_compare
                    };
                    let badge_txt = if is_video {
                        "VID"
                    } else if is_raw {
                        "RAW"
                    } else {
                        "J+R"
                    };
                    el.child(
                        div()
                            .absolute()
                            .bottom(px(3.0))
                            .right(px(3.0))
                            .px(px(4.0))
                            .h(px(14.0))
                            .rounded(px(4.0))
                            .bg(badge_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(badge_fg(badge_bg))
                            .child(badge_txt),
                    )
                })
                // Top-right badge: compare (#N / +) only when compare mode is active (or already picked);
                // otherwise show the favorite star (★ / ☆) for effortless culling!
                .child(if show_compare_badge {
                    div()
                        .id(ElementId::named_usize("gal-cmp", i))
                        .absolute()
                        .top(px(3.0))
                        .right(px(3.0))
                        .min_w(px(badge_sz))
                        .h(px(badge_sz))
                        .px(px(4.0))
                        .rounded(px(999.0))
                        .bg(if is_compared {
                            p.badge_compare
                        } else {
                            rgba(0x0f172ac0)
                        })
                        .border_1()
                        .border_color(if is_compared {
                            p.badge_compare
                        } else {
                            rgba(0xffffff66)
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if is_compared {
                            badge_fg(p.badge_compare)
                        } else {
                            rgb(0xffffff)
                        })
                        .cursor_pointer()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |t, e: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                t.open_context_menu_for_path(
                                    rc_cmp_path.clone(),
                                    (f32::from(e.position.x), f32::from(e.position.y)),
                                    cx,
                                );
                            }),
                        )
                        .hover(move |s| {
                            s.bg(p.badge_compare)
                                .border_color(p.badge_compare)
                                .text_color(badge_fg(p.badge_compare))
                        })
                        .on_click(cx.listener(move |t, _, w, cx| {
                            cx.stop_propagation();
                            t.compare_toggle_path(&badge_path, w, cx);
                        }))
                        .child(if let Some(pos) = compare_idx {
                            format!("#{}", pos + 1)
                        } else {
                            "+".to_string()
                        })
                        .into_any_element()
                } else {
                    div()
                        .id(ElementId::named_usize("gal-fav", i))
                        .absolute()
                        .top(px(3.0))
                        .right(px(3.0))
                        .w(px(badge_sz))
                        .h(px(badge_sz))
                        .rounded(px(999.0))
                        .bg(if is_fav {
                            rgb(0xf59e0b)
                        } else {
                            rgba(0x0f172a70)
                        })
                        .border_1()
                        .border_color(if is_fav {
                            rgb(0xf59e0b)
                        } else {
                            rgba(0xffffff44)
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if is_fav {
                            rgb(0x1c1200)
                        } else {
                            rgba(0xffffffcc)
                        })
                        .cursor_pointer()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |t, e: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                t.open_context_menu_for_path(
                                    rc_fav_path.clone(),
                                    (f32::from(e.position.x), f32::from(e.position.y)),
                                    cx,
                                );
                            }),
                        )
                        .hover(move |s| {
                            s.bg(rgb(0xf59e0b))
                                .border_color(rgb(0xf59e0b))
                                .text_color(rgb(0x1c1200))
                        })
                        .on_click(cx.listener(move |t, _, w, cx| {
                            cx.stop_propagation();
                            t.toggle_favorite_path(&badge_path, w, cx);
                        }))
                        .child(if is_fav { "★" } else { "☆" })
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
    width_override: Option<f32>,
    inspector_qnote: Option<String>,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let insp_w = width_override.unwrap_or(304.0);
    let entry = this.current_entry();
    let is_video = this.is_active_video();
    let video_player = this.active_video.as_ref();
    let video_meta = this.active_video_meta();
    let img_meta = this.active_image.as_ref().map(|i| &i.meta);
    let header_title = if is_video {
        "视频信息"
    } else {
        "图片信息与 EXIF"
    };

    glass_panel_surface(div(), p, liquid_glass, 0.0, false, false)
        .id("inspector-drawer")
        .relative()
        .w(px(insp_w))
        .h_full()
        .flex_none()
        .border_0()
        .border_l_1()
        .border_color(p.glass_border_outer)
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
                .border_color(p.glass_border_outer)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .when(is_video, |el| {
                            el.child(
                                div()
                                    .px(px(5.0))
                                    .h(px(16.0))
                                    .rounded(px(999.0))
                                    .bg(p.badge_video)
                                    .flex()
                                    .items_center()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(badge_fg(p.badge_video))
                                    .child("VID"),
                            )
                        })
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child(header_title),
                        ),
                )
                .child(
                    div()
                        .id("insp-close")
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .text_xs()
                        .text_color(p.text_muted)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.glass_control_hover).text_color(p.text))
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
                .when(is_video, |el| {
                    el.when_some(entry, |el, e| {
                        let rows = if let (Some(vm), Some(pl)) = (video_meta, video_player) {
                            let bitrate_text = vm
                                .bit_rate
                                .map(|b| {
                                    if b >= 1_000_000 {
                                        format!("{:.2} Mbps", b as f64 / 1_000_000.0)
                                    } else {
                                        format!("{} kbps", b / 1000)
                                    }
                                })
                                .unwrap_or_else(|| "—".into());
                            let res_text = if vm.width != vm.display_width
                                || vm.height != vm.display_height
                            {
                                format!(
                                    "{} × {}（原始 {} × {}）",
                                    vm.display_width, vm.display_height, vm.width, vm.height
                                )
                            } else {
                                format!("{} × {}", vm.display_width, vm.display_height)
                            };
                            let dur_secs = vm.duration.as_secs_f64();
                            vec![
                                ("文件名".into(), e.name.clone()),
                                ("大小".into(), format_file_size(e.size_bytes)),
                                ("容器格式".into(), vm.format_name.clone()),
                                ("分辨率".into(), res_text),
                                (
                                    "时长".into(),
                                    {
                                        let total = dur_secs.max(0.0);
                                        let h = (total / 3600.0) as u64;
                                        let m = ((total % 3600.0) / 60.0) as u64;
                                        let s = total % 60.0;
                                        if h > 0 {
                                            format!("{h:02}:{m:02}:{s:04.1} ({total:.2}s)")
                                        } else {
                                            format!("{m:02}:{s:04.1} ({total:.2}s)")
                                        }
                                    },
                                ),
                                ("帧率 (FPS)".into(), format!("{:.3} fps", vm.effective_fps())),
                                ("视频编码".into(), vm.codec.clone()),
                                ("播放引擎".into(), pl.backend_label()),
                                ("动态范围".into(), vm.hdr_transfer.label().into()),
                                (
                                    "像素 / 色彩".into(),
                                    {
                                        let mut parts = Vec::new();
                                        if let Some(pf) = &vm.pix_fmt {
                                            parts.push(pf.as_str());
                                        }
                                        if let Some(cp) = &vm.color_primaries {
                                            parts.push(cp.as_str());
                                        }
                                        if let Some(ct) = &vm.color_transfer {
                                            parts.push(ct.as_str());
                                        }
                                        if parts.is_empty() {
                                            "—".into()
                                        } else {
                                            parts.join(" · ")
                                        }
                                    },
                                ),
                                ("码率".into(), bitrate_text),
                                ("旋转角度".into(), format!("{}°", vm.rotation_degrees)),
                                (
                                    "音轨状态".into(),
                                    if !vm.has_audio {
                                        "无音轨".into()
                                    } else if pl.supports_audio() {
                                        if pl.is_muted() {
                                            "含音轨 · 已静音 (按 M 取消)".into()
                                        } else {
                                            format!("含音轨 · 音量 {}%", this.config.video_volume)
                                        }
                                    } else {
                                        "含音轨（FFmpeg 静音兜底）".into()
                                    },
                                ),
                                (
                                    "倍速 / 循环".into(),
                                    format!(
                                        "{} / {}",
                                        format_speed_label(this.video_speed),
                                        if this.config.video_loop { "循环" } else { "单次" }
                                    ),
                                ),
                                (
                                    "LRU 缓存".into(),
                                    format!(
                                        "{} 张 · {:.1} MB",
                                        this.cache.cached_count(),
                                        this.cache.cache_usage_mb()
                                    ),
                                ),
                            ]
                        } else {
                            vec![
                                ("文件名".into(), e.name.clone()),
                                ("大小".into(), format_file_size(e.size_bytes)),
                                ("格式".into(), e.ext.to_ascii_uppercase()),
                                (
                                    "状态".into(),
                                    this.video_error
                                        .clone()
                                        .unwrap_or_else(|| "正在探测元数据…".into()),
                                ),
                                (
                                    "LRU 缓存".into(),
                                    format!(
                                        "{} 张 · {:.1} MB",
                                        this.cache.cached_count(),
                                        this.cache.cache_usage_mb()
                                    ),
                                ),
                            ]
                        };
                        el.child(section_block_owned("视频信息", p.badge_video, p, rows))
                    })
                })
                .when(!is_video, |el| {
                    el.when_some(
                        img_meta.and_then(|m| m.histogram.clone()),
                        |el, hist| {
                            el.child(render_histogram_section(
                                this,
                                hist,
                                inspector_qnote.clone(),
                                p,
                                cx,
                            ))
                        },
                    )
                    .when_some(entry, |el, e| {
                        el.child(section_block_owned(
                            "基础信息",
                            p.accent,
                            p,
                            vec![
                                ("文件名".into(), e.name.clone()),
                                ("大小".into(), format_file_size(e.size_bytes)),
                                (
                                    "格式".into(),
                                    img_meta
                                        .map(|m| m.format_name.clone())
                                        .unwrap_or_else(|| e.ext.to_ascii_uppercase()),
                                ),
                                (
                                    "分辨率".into(),
                                    img_meta
                                        .map(|m| {
                                            if m.raw_is_preview {
                                                if let Some((pw, ph)) = m.raw_preview_dims {
                                                    if pw != m.orig_width || ph != m.orig_height {
                                                        format!(
                                                            "{} × {} ({:.1} MP，机内预览 {}×{})",
                                                            m.orig_width,
                                                            m.orig_height,
                                                            m.megapixels(),
                                                            pw,
                                                            ph
                                                        )
                                                    } else {
                                                        format!(
                                                            "{} × {}（机内预览 {:.2} MP）",
                                                            pw,
                                                            ph,
                                                            m.megapixels()
                                                        )
                                                    }
                                                } else {
                                                    format!(
                                                        "{} × {} ({:.2} MP)",
                                                        m.orig_width,
                                                        m.orig_height,
                                                        m.megapixels()
                                                    )
                                                }
                                            } else if m.downscaled_for_gpu {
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
                                    img_meta
                                        .map(|m| {
                                            format!(
                                                "{} / {}",
                                                m.color_type,
                                                if m.has_alpha { "含透明通道" } else { "不透明" }
                                            )
                                        })
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "色彩配置".into(),
                                    img_meta
                                        .and_then(|m| m.icc_profile_name.clone())
                                        .unwrap_or_else(|| "未嵌入（默认 sRGB）".into()),
                                ),
                                (
                                    "解码耗时".into(),
                                    img_meta
                                        .map(|m| format!("{:.2} ms", m.decode_ms))
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "帧数".into(),
                                    img_meta
                                        .map(|m| {
                                            if m.is_animated {
                                                if m.frames_truncated {
                                                    format!("{} 帧（动图 · 已达内存上限截断）", m.frame_count)
                                                } else {
                                                    format!("{} 帧（动图）", m.frame_count)
                                                }
                                            } else {
                                                "1 帧".into()
                                            }
                                        })
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "修改时间".into(),
                                    img_meta
                                        .map(|m| m.modified_text.clone())
                                        .unwrap_or_else(|| "—".into()),
                                ),
                                (
                                    "同名 RAW".into(),
                                    e.companion_raw
                                        .as_ref()
                                        .and_then(|r| r.file_name())
                                        .map(|n| {
                                            format!(
                                                "{} ({})",
                                                n.to_string_lossy(),
                                                if this.config.pair_raw_jpg {
                                                    "联动中"
                                                } else {
                                                    "未联动"
                                                }
                                            )
                                        })
                                        .unwrap_or_else(|| "无".into()),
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
                    .when_some(img_meta.filter(|m| !m.exif.is_empty()), |el, m| {
                        el.child(section_block_refs("EXIF 拍摄参数", p.accent, p, &m.exif))
                    })
                }),
        )
}

fn render_histogram_section(
    this: &LumeView,
    hist: Arc<crate::metadata::ImageHistogram>,
    quality_note: Option<String>,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let hist_paint = Arc::clone(&hist);
    let bg = p.chrome_bg;
    let border = p.border;
    let luma_col = rgba(0xe2e8f052);
    let r_col = rgba(0xef444488);
    let g_col = rgba(0x22c55e88);
    let b_col = rgba(0x3b82f688);
    let exp_on = this.diag.exposure_warning;
    let peak_on = this.diag.focus_peaking;
    let shd_on = this.diag.shadow_boost;
    let has_warning = quality_note.is_some();
    let note_text = quality_note.unwrap_or_else(|| "曝光与锐度看起来正常".to_string());

    let chip = |id: &'static str,
                label: &'static str,
                tip: &'static str,
                active: bool,
                active_col: Rgba,
                on_click: Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static>| {
        let active_bg = Rgba {
            r: active_col.r,
            g: active_col.g,
            b: active_col.b,
            a: 0.16,
        };
        div()
            .id(id)
            .flex_1()
            .h(px(24.0))
            .px(px(6.0))
            .rounded(px(5.0))
            .bg(if active { active_bg } else { p.surface })
            .border_1()
            .border_color(if active { active_col } else { p.border })
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .text_color(if active { active_col } else { p.text_muted })
            .cursor_pointer()
            .hover(move |s| s.bg(if active { active_bg } else { p.surface_hover }))
            .tooltip(icons::build_tooltip(tip, p.panel_bg, p.border, p.text))
            .on_click(move |e, w, cx| {
                cx.stop_propagation();
                on_click(e, w, cx);
            })
            .child(label)
    };

    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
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
                        .text_color(p.accent)
                        .child("RGB / 亮度直方图"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_dim)
                        .child("暗 ← → 亮"),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(72.0))
                .rounded(px(6.0))
                .bg(bg)
                .border_1()
                .border_color(border)
                .overflow_hidden()
                .p(px(4.0))
                .child(
                    canvas(
                        move |bounds, _, _| bounds,
                        move |bounds, _, window, _| {
                            let w = f32::from(bounds.size.width).max(1.0);
                            let h = f32::from(bounds.size.height).max(1.0);
                            let bins = crate::metadata::HISTOGRAM_BINS;
                            let bar_w = (w / bins as f32).max(1.0);
                            let max_sqrt = (hist_paint.max_count.max(1) as f32).sqrt();
                            let draw_series = |values: &[u32; crate::metadata::HISTOGRAM_BINS],
                                               col: Rgba,
                                               win: &mut Window| {
                                for (i, &cnt) in values.iter().enumerate() {
                                    if cnt == 0 {
                                        continue;
                                    }
                                    let norm = ((cnt as f32).sqrt() / max_sqrt).clamp(0.0, 1.0);
                                    let bh = (norm * h).max(1.0);
                                    let bx = f32::from(bounds.origin.x) + i as f32 * bar_w;
                                    let by = f32::from(bounds.origin.y) + (h - bh);
                                    win.paint_quad(quad(
                                        Bounds {
                                            origin: point(px(bx), px(by)),
                                            size: size(px(bar_w.ceil()), px(bh)),
                                        },
                                        Corners::default(),
                                        col,
                                        Edges::default(),
                                        rgba(0x00000000),
                                        BorderStyle::Solid,
                                    ));
                                }
                            };
                            draw_series(&hist_paint.luma, luma_col, window);
                            draw_series(&hist_paint.r, r_col, window);
                            draw_series(&hist_paint.g, g_col, window);
                            draw_series(&hist_paint.b, b_col, window);
                        },
                    )
                    .size_full(),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(5.0))
                .child(chip(
                    "insp-diag-exp",
                    "曝光预警",
                    "红=高光过曝，蓝=暗部死黑（仅预览，不改原图）",
                    exp_on,
                    rgb(0xef4444),
                    Box::new(cx.listener(|t, _, w, cx| t.toggle_diag_exposure(w, cx))),
                ))
                .child(chip(
                    "insp-diag-peak",
                    "对焦峰值",
                    "绿边=清晰合焦边缘（快速判断有没有拍虚）",
                    peak_on,
                    rgb(0x22c55e),
                    Box::new(cx.listener(|t, _, w, cx| t.toggle_diag_focus_peaking(w, cx))),
                ))
                .child(chip(
                    "insp-diag-shd",
                    "暗部提亮",
                    "临时提亮暗部看细节与噪点（不改原图）",
                    shd_on,
                    p.accent,
                    Box::new(cx.listener(|t, _, w, cx| t.toggle_diag_shadow_boost(w, cx))),
                )),
        )
        .child(
            div()
                .px(px(2.0))
                .text_size(px(11.0))
                .text_color(if has_warning { p.warning } else { p.text_dim })
                .child(note_text),
        )
}

fn section_block_owned(
    title: &'static str,
    accent: Rgba,
    p: Palette,
    rows: Vec<(String, String)>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(accent)
                .child(title),
        )
        .child(
            div()
                .p(px(10.0))
                .rounded(px(10.0))
                .bg(p.glass_control)
                .border_1()
                .border_color(p.glass_border_outer)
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

fn section_block_refs(
    title: &'static str,
    accent: Rgba,
    p: Palette,
    rows: &[(String, String)],
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(accent)
                .child(title),
        )
        .child(
            div()
                .p(px(10.0))
                .rounded(px(10.0))
                .bg(p.glass_control)
                .border_1()
                .border_color(p.glass_border_outer)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(rows.iter().map(|(k, v)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(div().text_xs().text_color(p.text_dim).child(k.clone()))
                        .child(div().text_xs().text_color(p.text).child(v.clone()))
                })),
        )
}

fn render_quick_archive_overlay(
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
        .unwrap_or_else(|| "未选中文件".to_string());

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
                                        .child("快捷归档面板 (按 1–9 瞬间归档)"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.text_dim)
                                        .child(format!("当前文件：{cur_name}")),
                                ),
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
                                .child("关闭 (Esc)"),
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
                                    "复制模式",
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
                                    "移动模式",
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
                                .text_color(if pair_raw { p.badge_compare } else { p.text_dim })
                                .child(if pair_raw {
                                    "Tab 切模式 · 已联动同名 RAW"
                                } else {
                                    "Tab 切模式"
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
                                                .bg(if has_dir { p.surface_active } else { p.chrome_bg })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(if has_dir { p.accent } else { p.text_dim })
                                                .child(format!("{}", slot + 1)),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .flex_1()
                                                .truncate()
                                                .text_xs()
                                                .text_color(if has_dir { p.text } else { p.text_dim })
                                                .child(match (short_name, existing) {
                                                    (Some(sn), Some(full)) => format!("{sn}  ({full})"),
                                                    _ => "点击绑定目标文件夹…".to_string(),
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
                                                    .hover(move |s| s.bg(p.chrome_bg).text_color(p.text))
                                                    .on_click(cx.listener(move |t, _, w, cx| {
                                                        cx.stop_propagation();
                                                        t.quick_archive_bind_slot(slot, w, cx);
                                                    }))
                                                    .child("更改"),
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

fn render_rename_overlay(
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
                        .child("重命名文件 (F2)"),
                )
                .child(
                    div()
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
                            div()
                                .text_sm()
                                .text_color(p.text)
                                .child(format!("{}|", this.rename_stem)),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(p.text_dim)
                                .child(ext_suffix),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(if has_raw {
                            "直接键入或 Ctrl+V 粘贴新名称，Enter 确认（将同步重命名同名 RAW），Esc 取消"
                        } else {
                            "直接键入或 Ctrl+V 粘贴新名称，Enter 确认，Esc 取消"
                        }),
                )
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
                                .child("取消"),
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
                                .child("确认重命名"),
                        ),
                ),
        )
}

fn render_color_picker_hud(this: &LumeView, p: Palette, liquid_glass: bool) -> impl IntoElement {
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
            .child("移动鼠标到像素上取色，左键复制 HEX，Esc 退出")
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

fn render_toast(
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

fn render_help_overlay(
    this: &LumeView,
    p: Palette,
    liquid_glass: bool,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let shortcuts: &[(&str, &str)] = &[
        ("← / → / A / D / Shift+滚轮", "上一项 / 下一项（对比模式下平移）"),
        ("Home / End", "跳到首项 / 末项"),
        ("滚轮 / + / - / 双击左键", "鼠标锚定缩放 / 适应↔1:1"),
        ("0 / 1 / 9 / W / Z", "适应 / 100% / 适应窗 / 适宽 / 锁缩放"),
        ("R / L / Ctrl+→/←", "顺时针 / 逆时针旋转 90°"),
        ("Shift+H / Shift+V", "水平 / 垂直翻转"),
        ("Space / [ / ]", "播放暂停 / 上一帧 / 下一帧（动图/视频/对比）"),
        ("Shift+← / Shift+→", "视频或对比统一快退 / 快进 5 秒"),
        ("Ctrl+↑ / Ctrl+↓", "单视频倍速加 / 减（0.5x–2x）"),
        ("Ctrl+Alt+S / Ctrl+L", "视频无损截帧 / A-B 循环（设 A → 设 B → 清除）"),
        ("P / M", "循环开关 / 静音状态提示"),
        ("C", "进入 / 退出对比模式（开启后缩略图显示 +）"),
        ("Q / Ctrl+Shift+E", "收藏当前项 / 一键导出当前目录收藏（联动同名 RAW）"),
        ("V / Ctrl+M（1–9 / Tab）", "快捷归档面板：按 1–9 瞬间复制或移动至预设目录"),
        ("F2", "重命名当前文件（开启联动时同步重命名同名 RAW）"),
        ("X / Shift+X", "加入或移出当前项 / 清空对比选区"),
        ("缩略图 Ctrl+点击 / Shift+点击", "多选加入 / 范围选择对比"),
        ("N / Tab（对比模式）", "布局循环 / 整图拼接 ↔ 同步视角 ↔ 卷帘 ↔ 叠图"),
        ("WASD / 方向键 / 0（对比模式）", "上下左右平移 / 重置对比视角"),
        ("B / G / K / S", "棋盘格 / 灰度 / 取色器 / 幻灯片"),
        ("E", "极简模式 ↔ 专业模式"),
        ("T / F / I / H / F11", "缩略图条 / 侧边目录树 / 信息面板 / 纯净模式 / 全屏"),
        ("Ctrl+O / Ctrl+Shift+O / Ctrl+S", "打开文件 / 打开文件夹 / 另存为"),
        ("Ctrl+Alt+O", "唤起系统「打开方式」选择其他软件打开"),
        ("Ctrl+C / Ctrl+Shift+C / Ctrl+E", "复制图片 / 复制路径 / 资源管理器定位"),
        ("画布右键菜单", "精简高频操作 + 右侧二级菜单「视图与工具」（诊断开关在信息面板直方图旁）"),
        ("Delete / F5 / F1 / ?", "移至回收站 / 刷新 / 帮助"),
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
                                .child("LumeView 快捷键一览"),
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
                                        .child("F1 / ? / Esc 关闭"),
                                )
                                .child(glass_icon_btn(
                                    "help-close-btn",
                                    icons::WIN_CLOSE,
                                    icons::IconMotion::CloseTwist,
                                    13.0,
                                    "关闭 (Esc)",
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
                                        .child(*k),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.text_muted)
                                        .child(*v),
                                )
                        })),
                ),
        )
}

fn render_context_menu(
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

    let item = |id: &'static str,
                label: String,
                hint: &'static str,
                danger: bool,
                active: bool,
                on_click: Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static>| {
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
            .child(if active { format!("✓ {label}") } else { label })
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
        let is_active = this
            .current_entry()
            .is_some_and(|e| e.path == target_path);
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
                        "查看此项".into(),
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
                    "打开方式…".into(),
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
                    "资源管理器定位".into(),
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
                        "★ 取消收藏".into()
                    } else {
                        "☆ 加入收藏".into()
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
                        "移出对比选区".into()
                    } else {
                        "加入对比选区".into()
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
                    "复制文件路径".into(),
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
                    "移至回收站".into(),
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
        "透明背景 · {}",
        match this.config.checker {
            CheckerMode::None => "无",
            CheckerMode::Dark => "深色",
            CheckerMode::Light => "浅色",
        }
    );
    let main_est_h: f32 = if is_video { 386.0 } else { 378.0 };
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
                "切换到专业模式".into()
            } else {
                "切换到极简模式".into()
            },
            "E",
            false,
            false,
            Box::new(cx.listener(|t, _, w, cx| {
                t.close_context_menu(cx);
                t.toggle_minimal_mode(w, cx);
            })),
        ))
        .when(has_entry, |el| {
            el.child(divider())
                .child(item(
                    "ctx-open-with",
                    "打开方式…".into(),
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
                    "资源管理器定位".into(),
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
                "★ 取消收藏".into()
            } else {
                "☆ 加入收藏".into()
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
                "移出对比选区".into()
            } else {
                "加入对比选区".into()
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
            "开启对比模式".into(),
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
                "复制图片".into(),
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
                "另存为…".into(),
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
                "无损截帧".into(),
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
                    "A-B 循环".into(),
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
                    "加载外挂字幕…".into(),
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
            "ctx-copy-path",
            "复制文件路径".into(),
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
            "重命名文件".into(),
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
                .child("视图与工具")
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
            "移至回收站".into(),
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
                "顺时针旋转 90°".into(),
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
                "逆时针旋转 90°".into(),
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
                "水平翻转".into(),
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
                "垂直翻转".into(),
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
            "灰度预览".into(),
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
                "取色器".into(),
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
            "锁定缩放".into(),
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
            "幻灯片".into(),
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
            "快捷归档 (1–9)".into(),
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
            "刷新目录".into(),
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
            (true, true) => "含视频与动图",
            (true, false) => "含视频",
            (false, true) => "含动图",
            (false, false) => "静态图片",
        };
        format!(
            "对比模式 · {} 项 · {} · {} · {}% · {media_note}",
            this.compare_selection.len(),
            this.compare_layout_mode.label(),
            this.compare_view_mode.label(),
            zoom_pct
        )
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
    } else if let Some(dir) = &this.current_dir {
        format!(
            "{}  ·  0 项（可在左侧目录树切换）",
            crate::folder_tree::folder_display_name(dir)
        )
    } else {
        "就绪 — 拖入图片、视频或按 Ctrl+O 打开".to_string()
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
        .child(div().min_w_0().truncate().child(left))
        .child(
            div()
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .when(!narrow_status, |el| {
                    el.child(
                        div()
                            .text_color(p.text_dim)
                            .child(format!(
                                "缓存 {} 张 ({:.0} MB)",
                                this.cache.cached_count(),
                                this.cache.cache_usage_mb()
                            )),
                    )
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
                    el.child(
                        div()
                            .text_color(p.text_dim)
                            .child(if this.compare_active {
                                this.compare_view_mode.label()
                            } else {
                                this.viewport.mode.label()
                            }),
                    )
                }),
        )
}
