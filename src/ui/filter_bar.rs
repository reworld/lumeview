use super::*;

pub(super) fn filter_chip(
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
    SmartCull,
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
            Self::SmartCull => {
                t.toggle_or_run_smart_cull(cx);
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
pub(super) struct FilterBarLayout {
    inline: Vec<FilterBarItem>,
    overflow: Vec<FilterBarItem>,
    pub(super) compact_sort: bool,
    popup_left: f32,
}

impl FilterBarLayout {
    pub(super) fn has_overflow(&self) -> bool {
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

pub(super) fn compute_filter_bar_overflow(this: &LumeView, window_w: f32) -> FilterBarLayout {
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
            tr("含RAW", "+RAW").to_string(),
            show_raw,
            false,
            FilterSection::Scope,
            FilterBarAction::ToggleShowRaw,
        );
    }
    push_item(
        "flt-fav".into(),
        if fav_count > 0 {
            format!("{} {fav_count}", tr("★ 仅收藏", "★ Favs"))
        } else {
            tr("★ 仅收藏", "★ Favs").to_string()
        },
        fav_only,
        false,
        FilterSection::Scope,
        FilterBarAction::ToggleFavOnly,
    );
    push_item(
        "flt-archive".into(),
        tr("归档", "Archive").to_string(),
        this.show_quick_archive,
        false,
        FilterSection::Scope,
        FilterBarAction::ToggleArchive,
    );
    let scull_label = if this.smart_cull_busy {
        let (d, tot) = this.smart_cull_progress;
        let pct = (d * 100).checked_div(tot).unwrap_or(0);
        format!("{} {pct}%", tr("选图", "Cull"))
    } else if let Some(rep) = &this.smart_cull_report {
        if rep.groups.is_empty() {
            tr("选图 (0)", "Cull (0)").to_string()
        } else if is_en() {
            format!("Cull ({})", rep.groups.len())
        } else {
            format!("选图 ({}组)", rep.groups.len())
        }
    } else {
        tr("聪明选图", "Smart Cull").to_string()
    };
    let scull_active = this.show_smart_cull
        || this.smart_cull_busy
        || this
            .smart_cull_report
            .as_ref()
            .is_some_and(|r| !r.groups.is_empty());
    push_item(
        "flt-smart-cull".into(),
        scull_label,
        scull_active,
        false,
        FilterSection::Scope,
        FilterBarAction::SmartCull,
    );
    if fav_count > 0 {
        push_item(
            "flt-fav-export".into(),
            tr("导出收藏", "Export Favs").to_string(),
            false,
            false,
            FilterSection::Scope,
            FilterBarAction::ExportFavs,
        );
        push_item(
            "flt-fav-xmp".into(),
            tr("写XMP", "Write XMP").to_string(),
            false,
            false,
            FilterSection::Scope,
            FilterBarAction::WriteFavXmp,
        );
    }
    if ext_items.len() > 1 {
        push_item(
            "ext-all".into(),
            tr("全部格式", "All Formats").to_string(),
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

pub(super) fn render_filter_sort_bar(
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
                    tr("▲ 收起", "▲ Less").to_string()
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
                        .child(if is_en() {
                            format!("{sel_count} sel ×")
                        } else {
                            format!("已选 {sel_count} ×")
                        }),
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
                        .child(if is_en() {
                            format!("{sel_count} selected ×")
                        } else {
                            format!("已选 {sel_count} 项 ×")
                        }),
                )
            })
            .child(
                div()
                    .flex_none()
                    .pr(px(2.0))
                    .text_xs()
                    .text_color(p.text_dim)
                    .child(tr("排序:", "Sort:")),
            )
            .child(sort_btn("srt-name", SortBy::Name, tr("名称", "Name")))
            .child(sort_btn("srt-time", SortBy::Modified, tr("时间", "Time")))
            .child(sort_btn("srt-size", SortBy::Size, tr("大小", "Size")))
            .child(sort_btn("srt-type", SortBy::Extension, tr("类型", "Type")))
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

pub(super) fn render_sort_popover_menu(
    this: &LumeView,
    bottom_offset: f32,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let cur_sort = this.config.sort_by;
    let sort_desc = this.config.sort_desc;
    let options: [(&'static str, SortBy, &'static str); 4] = [
        ("srt-pop-name", SortBy::Name, tr("名称", "Name")),
        ("srt-pop-time", SortBy::Modified, tr("时间", "Time")),
        ("srt-pop-size", SortBy::Size, tr("大小", "Size")),
        ("srt-pop-type", SortBy::Extension, tr("类型", "Type")),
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
                        .child(tr("排序方式", "Sort By")),
                )
                .children(options.into_iter().map(|(id, target, name)| {
                    let active = cur_sort == target;
                    let dir_label = if sort_desc {
                        tr("降序 ↓", "Desc ↓")
                    } else {
                        tr("升序 ↑", "Asc ↑")
                    };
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

pub(super) fn render_filter_overflow_menu(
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
    let left_px = layout
        .popup_left
        .clamp(8.0, (win_w - card_w - 8.0).max(8.0));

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
                                    .child(tr("筛选与操作", "Filters & Actions")),
                            )
                            .child(
                                div().flex().flex_row().flex_wrap().gap(px(4.0)).children(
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
                                    .child(tr("按格式筛选", "Filter by Format")),
                            )
                            .child(
                                div().flex().flex_row().flex_wrap().gap(px(4.0)).children(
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
                                    .child(tr("排序方式", "Sort By")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap(px(4.0))
                                    .child(sort_chip("flt-ov-sn", SortBy::Name, tr("名称", "Name")))
                                    .child(sort_chip(
                                        "flt-ov-st",
                                        SortBy::Modified,
                                        tr("时间", "Time"),
                                    ))
                                    .child(sort_chip("flt-ov-ss", SortBy::Size, tr("大小", "Size")))
                                    .child(sort_chip(
                                        "flt-ov-se",
                                        SortBy::Extension,
                                        tr("类型", "Type"),
                                    )),
                            ),
                    )
                }),
        )
}
