use super::*;

pub(in crate::ui) fn settings_section(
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
                .border_color(p.border_subtle)
                .shadow(p.top_rim_shadow())
                .overflow_hidden(),
        )
}

pub(in crate::ui) fn settings_status_badge(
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
        .child(div().w(px(6.0)).h(px(6.0)).rounded(px(999.0)).bg(dot_color))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(text_color)
                .child(label.into()),
        )
}

pub(in crate::ui) fn settings_toggle_switch(checked: bool, p: Palette) -> Div {
    div()
        .flex_none()
        .w(px(38.0))
        .h(px(21.0))
        .rounded(px(999.0))
        .p(px(2.0))
        .bg(if checked { p.accent } else { p.surface_well })
        .border_1()
        .border_color(if checked { p.accent } else { p.border_subtle })
        .shadow(if checked {
            p.top_rim_shadow()
        } else {
            p.recessed_shadow()
        })
        .flex()
        .flex_row()
        .items_center()
        .when(checked, |el| el.justify_end())
        .child(
            div()
                .w(px(15.0))
                .h(px(15.0))
                .rounded(px(999.0))
                .bg(if checked { rgb(0xffffff) } else { p.text_muted })
                .shadow(vec![gpui::BoxShadow {
                    color: rgba(0x00000038).into(),
                    offset: point(px(0.0), px(1.0)),
                    blur_radius: px(2.0),
                    spread_radius: px(0.0),
                    inset: false,
                }]),
        )
}

pub(in crate::ui) fn settings_toggle_row(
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
        .when(top_divider, |el| {
            el.border_t_1().border_color(p.border_subtle)
        })
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(14.0))
        .cursor_pointer()
        .hover(move |s| s.bg(p.surface))
        .active(move |s| s.bg(p.surface_pressed))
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

pub(in crate::ui) fn settings_control_row(
    title: impl Into<gpui::SharedString>,
    subtitle: impl Into<gpui::SharedString>,
    top_divider: bool,
    p: Palette,
    control: impl IntoElement,
) -> Div {
    div()
        .px(px(14.0))
        .py(px(11.0))
        .when(top_divider, |el| {
            el.border_t_1().border_color(p.border_subtle)
        })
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

pub(in crate::ui) fn settings_segment_group(p: Palette) -> Div {
    div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(8.0))
        .bg(p.surface_well)
        .border_1()
        .border_color(p.border_subtle)
        .shadow(p.recessed_shadow())
}

pub(in crate::ui) fn settings_segment_item(
    id: impl Into<ElementId>,
    label: impl Into<gpui::SharedString>,
    active: bool,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(5.5))
        .bg(if active {
            p.surface_active
        } else {
            rgba(0x00000000)
        })
        .border_1()
        .border_color(if active {
            p.border_strong
        } else {
            rgba(0x00000000)
        })
        .when(active, |s| s.shadow(p.top_rim_shadow()))
        .text_xs()
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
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
        .active(move |s| s.bg(p.surface_pressed).shadow(p.recessed_shadow()))
        .on_click(on_click)
        .child(label.into())
}

pub(in crate::ui) fn settings_btn(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    leading_icon: Option<&'static [u8]>,
    style: SettingsBtnStyle,
    enabled: bool,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let (bg, border, fg, weight) = if !enabled {
        (
            p.surface_well,
            p.border_subtle,
            p.text_dim,
            FontWeight::NORMAL,
        )
    } else {
        match style {
            SettingsBtnStyle::Primary => (p.accent, p.accent, p.accent_text, FontWeight::SEMIBOLD),
            SettingsBtnStyle::Secondary => (p.surface, p.border_strong, p.text, FontWeight::MEDIUM),
            SettingsBtnStyle::Subtle => (
                rgba(0x00000000),
                p.border_subtle,
                p.text_muted,
                FontWeight::MEDIUM,
            ),
            SettingsBtnStyle::Danger => (
                rgba(0x00000000),
                rgba(0xe11d4844),
                p.danger_hover,
                FontWeight::MEDIUM,
            ),
        }
    };

    div()
        .id(id)
        .h(px(28.0))
        .px(px(12.0))
        .rounded(px(7.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .when(enabled && style == SettingsBtnStyle::Primary, |el| {
            el.shadow(p.primary_btn_shadow())
        })
        .when(enabled && style == SettingsBtnStyle::Secondary, |el| {
            el.shadow(p.top_rim_shadow())
        })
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
                    SettingsBtnStyle::Primary => s.bg(p.accent).opacity(0.92),
                    SettingsBtnStyle::Secondary => {
                        s.bg(p.surface_hover).border_color(p.border_strong)
                    }
                    SettingsBtnStyle::Subtle => s
                        .bg(p.surface)
                        .border_color(p.border_strong)
                        .text_color(p.text)
                        .shadow(p.top_rim_shadow()),
                    SettingsBtnStyle::Danger => s.bg(rgba(0xe11d481a)).border_color(p.danger_hover),
                })
                .active(move |s| match style {
                    SettingsBtnStyle::Primary => s.opacity(0.82),
                    SettingsBtnStyle::Secondary | SettingsBtnStyle::Subtle => {
                        s.bg(p.surface_pressed).shadow(p.recessed_shadow())
                    }
                    SettingsBtnStyle::Danger => s.bg(rgba(0xe11d482e)),
                })
                .on_click(on_click)
        })
        .when_some(leading_icon, |el, ico| el.child(icons::icon(ico, 13.0, fg)))
        .child(label.into())
}

pub(in crate::ui) fn format_transfer_detail(prog: &crate::updater::TransferProgress) -> String {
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
                if is_en() {
                    format!(
                        "Downloaded {} (size unknown)",
                        format_file_size(prog.downloaded)
                    )
                } else {
                    format!("已下载 {}（大小未知）", format_file_size(prog.downloaded))
                }
            } else {
                tr("连接中…", "Connecting…").to_string()
            }
        }
        _ => format!("{:.0}%", prog.overall_ratio() * 100.0),
    }
}

pub(in crate::ui) fn render_transfer_progress_track(
    ratio: f32,
    indeterminate: bool,
    p: Palette,
) -> impl IntoElement {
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

pub(in crate::ui) fn render_transfer_banner(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> Option<impl IntoElement> {
    let label = this.active_transfer_label.clone()?;
    let prog = this.transfer_progress.lock().clone();
    let ratio = prog.overall_ratio();
    let detail_text = format_transfer_detail(&prog);
    let cur_step = prog.phase.step_index();
    let steps: [(u8, &str); 4] = [
        (0, tr("1. 下载", "1. Download")),
        (1, tr("2. 校验", "2. Verify")),
        (2, tr("3. 解压", "3. Extract")),
        (3, tr("4. 安装", "4. Install")),
    ];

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
                        tr("取消", "Cancel"),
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
                    .child(div().text_xs().text_color(p.text_muted).child(detail_text)),
            )
            .child(render_transfer_progress_track(
                ratio,
                prog.phase == TransferPhase::Downloading && prog.total == 0,
                p,
            )),
    )
}
