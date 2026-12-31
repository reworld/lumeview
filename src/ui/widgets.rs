use super::*;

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

/// Clean surface for floating bars, HUDs, and playback controls with hairline border and top rim highlight.
pub(crate) fn glass_bar_surface(
    el: Div,
    p: Palette,
    _liquid_glass: bool,
    radius: f32,
    active: bool,
    with_shadow: bool,
) -> Div {
    let border_col = if active { p.accent } else { p.border_subtle };
    let r = if radius >= 900.0 {
        crate::theme::RADIUS_PILL
    } else {
        radius.min(crate::theme::RADIUS_MD)
    };
    el.rounded(px(r))
        .bg(p.chrome_bg)
        .border_1()
        .border_color(border_col)
        .shadow(if with_shadow {
            p.surface_shadow(false)
        } else {
            p.top_rim_shadow()
        })
}

/// Clean surface for panels, menus, toasts, and modal cards with hairline border and elevation.
pub(crate) fn glass_panel_surface(
    el: Div,
    p: Palette,
    _liquid_glass: bool,
    radius: f32,
    _active: bool,
    with_shadow: bool,
) -> Div {
    let r = if radius >= 900.0 {
        crate::theme::RADIUS_PILL
    } else if radius >= 14.0 {
        crate::theme::RADIUS_LG
    } else {
        radius.min(crate::theme::RADIUS_MD)
    };
    let border_col = if radius >= 14.0 {
        p.border_strong
    } else {
        p.border_subtle
    };
    el.rounded(px(r))
        .bg(p.panel_bg)
        .border_1()
        .border_color(border_col)
        .when(with_shadow, |s| s.shadow(p.surface_shadow(radius >= 14.0)))
        .when(!with_shadow, |s| s.shadow(p.top_rim_shadow()))
}

/// No-op spacer kept for clean minimal chrome without glossy highlight lines.
pub(crate) fn glass_highlight_strip(_p: Palette, _liquid_glass: bool) -> impl IntoElement {
    div()
}

pub(crate) fn sep(p: Palette) -> impl IntoElement {
    div()
        .flex_none()
        .w(px(1.0))
        .h(px(14.0))
        .mx(px(4.0))
        .bg(p.border_subtle)
}

/// Recessed segmented control well for grouping related toolbar or titlebar controls.
pub(crate) fn segmented_well(p: Palette) -> Div {
    div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(1.0))
        .p(px(2.0))
        .rounded(px(8.0))
        .bg(p.surface_well)
        .border_1()
        .border_color(p.border_subtle)
        .shadow(p.recessed_shadow())
}

/// Compact text pill button tailored for inside a `segmented_well`.
pub(crate) fn seg_pill_btn(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    active: bool,
    enabled: bool,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    let fg = if !enabled {
        p.text_dim
    } else if active {
        p.accent
    } else {
        p.text_muted
    };
    let bg = if active {
        Rgba {
            r: p.accent.r,
            g: p.accent.g,
            b: p.accent.b,
            a: 0.16,
        }
    } else {
        rgba(0x00000000)
    };
    let border_col = if active && enabled {
        Rgba {
            r: p.accent.r,
            g: p.accent.g,
            b: p.accent.b,
            a: 0.40,
        }
    } else {
        rgba(0x00000000)
    };
    let hover_bg = if active {
        Rgba {
            r: p.accent.r,
            g: p.accent.g,
            b: p.accent.b,
            a: 0.24,
        }
    } else {
        p.surface_hover
    };
    let hover_fg = if active { p.accent } else { p.text };

    div()
        .id(id)
        .flex_none()
        .h(px(24.0))
        .px(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.5))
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
        .when(active && enabled, |el| el.shadow(p.top_rim_shadow()))
        .when(enabled, move |el| {
            el.cursor_pointer()
                .hover(move |s| {
                    s.bg(hover_bg)
                        .text_color(hover_fg)
                        .border_color(if active { border_col } else { p.border_subtle })
                        .shadow(p.top_rim_shadow())
                })
                .active(move |s| {
                    s.bg(p.surface_pressed)
                        .border_color(p.border_subtle)
                        .shadow(p.recessed_shadow())
                })
                .on_click(on_click)
        })
        .child(label.into())
}

/// Compact icon button tailored for inside a `segmented_well`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn seg_icon_btn(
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
        p.text_muted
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
            a: 0.40,
        }
    } else {
        rgba(0x00000000)
    };
    let hover_bg = if active {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.24,
        }
    } else {
        p.surface_hover
    };
    let anim_progress = this.icon_anim_progress(id);

    div()
        .id(id)
        .flex_none()
        .w(px(26.0))
        .h(px(24.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.5))
        .border_1()
        .border_color(border_col)
        .text_color(fg)
        .bg(bg)
        .when(active && enabled, |el| el.shadow(p.top_rim_shadow()))
        .tooltip(icons::build_tooltip(
            tooltip_label,
            p.panel_bg,
            p.border_strong,
            p.text,
        ))
        .when(enabled, move |el| {
            el.cursor_pointer()
                .hover(move |s| {
                    s.bg(hover_bg)
                        .border_color(if active { border_col } else { p.border_subtle })
                        .shadow(p.top_rim_shadow())
                })
                .active(move |s| {
                    s.bg(p.surface_pressed)
                        .border_color(p.border_subtle)
                        .shadow(p.recessed_shadow())
                })
                .on_hover(cx.listener(move |t, hovered, w, cx| {
                    if *hovered {
                        t.trigger_icon_anim(id, w, cx);
                    }
                }))
                .on_click(cx.listener(move |t, _, w, cx| on_click(t, w, cx)))
        })
        .child(icons::icon_animated(
            svg_data,
            icon_size,
            fg,
            motion,
            anim_progress,
        ))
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
    glass_pill_btn_accent(
        id,
        label,
        active,
        enabled,
        p,
        p.accent,
        liquid_glass,
        on_click,
    )
}

#[allow(clippy::too_many_arguments)]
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
        p.text_muted
    };
    let hover_fg = if active { accent } else { p.text };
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
            a: 0.42,
        }
    } else {
        rgba(0x00000000)
    };
    let hover_bg = if active {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.24,
        }
    } else {
        p.surface_hover
    };
    let pressed_bg = if active {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.12,
        }
    } else {
        p.surface_pressed
    };

    div()
        .id(id)
        .flex_none()
        .h(px(28.0))
        .px(px(9.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.0))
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
        .when(active && enabled, |el| el.shadow(p.top_rim_shadow()))
        .when(enabled, move |el| {
            el.cursor_pointer()
                .hover(move |s| {
                    s.bg(hover_bg)
                        .text_color(hover_fg)
                        .border_color(if active { border_col } else { p.border_subtle })
                        .shadow(p.top_rim_shadow())
                })
                .active(move |s| {
                    s.bg(pressed_bg)
                        .border_color(p.border_subtle)
                        .shadow(p.recessed_shadow())
                })
                .on_click(on_click)
        })
        .child(label.into())
}

#[allow(clippy::too_many_arguments)]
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
        p.text_muted
    };
    let hover_fg = if active { accent } else { p.text };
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
            a: 0.42,
        }
    } else {
        rgba(0x00000000)
    };
    let hover_bg = if active {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.24,
        }
    } else {
        p.surface_hover
    };
    let pressed_bg = if active {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.12,
        }
    } else {
        p.surface_pressed
    };
    let anim_progress = this.icon_anim_progress(id);

    div()
        .id(id)
        .flex_none()
        .h(px(28.0))
        .px(px(9.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .rounded(px(7.0))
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
        .when(active && enabled, |el| el.shadow(p.top_rim_shadow()))
        .when(enabled, move |el| {
            el.cursor_pointer()
                .hover(move |s| {
                    s.bg(hover_bg)
                        .text_color(hover_fg)
                        .border_color(if active { border_col } else { p.border_subtle })
                        .shadow(p.top_rim_shadow())
                })
                .active(move |s| {
                    s.bg(pressed_bg)
                        .border_color(p.border_subtle)
                        .shadow(p.recessed_shadow())
                })
                .on_hover(cx.listener(move |t, hovered, w, cx| {
                    if *hovered {
                        t.trigger_icon_anim(id, w, cx);
                    }
                }))
                .on_click(cx.listener(move |t, _, w, cx| on_click(t, w, cx)))
        })
        .child(icons::icon_animated(
            svg_data,
            13.0,
            fg,
            motion,
            anim_progress,
        ))
        .child(label.into())
}

#[allow(clippy::too_many_arguments)]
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
        p.text_muted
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
            a: 0.42,
        }
    } else {
        rgba(0x00000000)
    };
    let hover_bg = if active {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.24,
        }
    } else {
        p.surface_hover
    };
    let pressed_bg = if active {
        Rgba {
            r: accent.r,
            g: accent.g,
            b: accent.b,
            a: 0.12,
        }
    } else {
        p.surface_pressed
    };
    let anim_progress = this.icon_anim_progress(id);

    div()
        .id(id)
        .flex_none()
        .w(px(28.0))
        .h(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.0))
        .border_1()
        .border_color(border_col)
        .text_color(fg)
        .bg(bg)
        .when(active && enabled, |el| el.shadow(p.top_rim_shadow()))
        .tooltip(icons::build_tooltip(
            tooltip_label,
            p.panel_bg,
            p.border_strong,
            p.text,
        ))
        .when(enabled, move |el| {
            el.cursor_pointer()
                .hover(move |s| {
                    s.bg(hover_bg)
                        .border_color(if active { border_col } else { p.border_subtle })
                        .shadow(p.top_rim_shadow())
                })
                .active(move |s| {
                    s.bg(pressed_bg)
                        .border_color(p.border_subtle)
                        .shadow(p.recessed_shadow())
                })
                .on_hover(cx.listener(move |t, hovered, w, cx| {
                    if *hovered {
                        t.trigger_icon_anim(id, w, cx);
                    }
                }))
                .on_click(cx.listener(move |t, _, w, cx| on_click(t, w, cx)))
        })
        .child(icons::icon_animated(
            svg_data,
            icon_size,
            fg,
            motion,
            anim_progress,
        ))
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
                    let ky =
                        f32::from(bounds.origin.y) + (f32::from(bounds.size.height) - knob) * 0.5;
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
