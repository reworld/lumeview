use super::*;

pub(super) fn render_gallery_strip(
    this: &mut LumeView,
    win_w: f32,
    compact_mode: bool,
    p: Palette,
    _liquid_glass: bool,
    window: &mut Window,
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
    let mut queued_any_thumb = false;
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
        if thumb.is_none()
            && !this.dragging
            && !this.compare_dragging
            && this.gallery_scroll_target.is_none()
        {
            this.cache.request_thumb_async_only(&entry.path);
            queued_any_thumb = true;
        }
        let ext_label = if thumb.is_none() {
            entry.ext.to_ascii_uppercase()
        } else {
            String::new()
        };

        let left_px = i as f32 * ITEM_PITCH - scroll + 8.0;
        let is_highlighted = is_compared || is_batch_selected || is_active;
        let border_col = if is_compared {
            p.badge_compare
        } else if is_batch_selected || is_active {
            p.accent
        } else {
            p.border_subtle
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
                .bg(if is_highlighted {
                    p.surface_active
                } else {
                    p.surface
                })
                .when(is_highlighted, |el| el.border_2())
                .when(!is_highlighted, |el| el.border_1())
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
                        if let Some(path) = t.entries.get(i).map(|ent| ent.path.clone()) {
                            t.open_context_menu_for_path(
                                path,
                                (f32::from(e.position.x), f32::from(e.position.y)),
                                cx,
                            );
                        }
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
                    el.child(div().absolute().inset_0().bg(p.accent_bg)).child(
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
                // Bottom-left Smart Cull burst/similar group badge (#G / #G★).
                .when_some(
                    this.smart_cull_report
                        .as_ref()
                        .and_then(|r| r.badges.get(&entry.path).copied()),
                    |el, (group_id, is_best, _sharpness)| {
                        el.child(
                            div()
                                .absolute()
                                .bottom(px(3.0))
                                .left(px(3.0))
                                .px(px(4.0))
                                .h(px(14.0))
                                .rounded(px(4.0))
                                .bg(if is_best {
                                    rgb(0xf59e0b)
                                } else {
                                    rgba(0x0f172ad8)
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if is_best {
                                    rgb(0x111827)
                                } else {
                                    rgb(0xe2e8f0)
                                })
                                .child(if is_best {
                                    format!("#{group_id}★")
                                } else {
                                    format!("#{group_id}")
                                }),
                        )
                    },
                )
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
                                if let Some(path) = t.entries.get(i).map(|ent| ent.path.clone()) {
                                    t.open_context_menu_for_path(
                                        path,
                                        (f32::from(e.position.x), f32::from(e.position.y)),
                                        cx,
                                    );
                                }
                            }),
                        )
                        .hover(move |s| {
                            s.bg(p.badge_compare)
                                .border_color(p.badge_compare)
                                .text_color(badge_fg(p.badge_compare))
                        })
                        .on_click(cx.listener(move |t, _, w, cx| {
                            cx.stop_propagation();
                            if let Some(path) = t.entries.get(i).map(|ent| ent.path.clone()) {
                                t.compare_toggle_path(&path, w, cx);
                            }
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
                                if let Some(path) = t.entries.get(i).map(|ent| ent.path.clone()) {
                                    t.open_context_menu_for_path(
                                        path,
                                        (f32::from(e.position.x), f32::from(e.position.y)),
                                        cx,
                                    );
                                }
                            }),
                        )
                        .hover(move |s| {
                            s.bg(rgb(0xf59e0b))
                                .border_color(rgb(0xf59e0b))
                                .text_color(rgb(0x1c1200))
                        })
                        .on_click(cx.listener(move |t, _, w, cx| {
                            cx.stop_propagation();
                            if let Some(path) = t.entries.get(i).map(|ent| ent.path.clone()) {
                                t.toggle_favorite_path(&path, w, cx);
                            }
                        }))
                        .child(if is_fav { "★" } else { "☆" })
                        .into_any_element()
                }),
        );
    }

    if queued_any_thumb {
        this.ensure_poll_loop(window, cx);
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
        .border_color(p.border_subtle)
        .on_scroll(cx.listener(LumeView::handle_gallery_scroll))
        .children(items)
}
