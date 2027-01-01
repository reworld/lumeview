use super::settings::{SettingsBtnStyle, settings_btn, settings_section};
use super::*;
use crate::app::keymap::{self, AppAction, ShortcutCategory, effective_chord, is_customized};

pub(super) fn render_settings_tab_shortcuts(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    let custom_count = AppAction::ALL
        .iter()
        .filter(|&&a| is_customized(a, &this.config.keybindings))
        .count();

    let header_bar = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .p(px(10.0))
        .rounded(px(10.0))
        .bg(p.glass_bar)
        .border_1()
        .border_color(p.border_subtle)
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
                        .child(if let Some(target) = this.recording_shortcut {
                            format!(
                                "正在录制「{}」— 请直接按下新快捷键（Esc 取消）",
                                target.label()
                            )
                        } else if custom_count > 0 {
                            format!("已自定义 {custom_count} 项快捷键，点击右侧按键胶囊可重新录制")
                        } else {
                            "当前全部为默认键位，点击任意按键胶囊即可重新录制".to_string()
                        }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_dim)
                        .child("Esc / F1 / F11 为系统保留键；支持组合键（Ctrl / Alt / Shift）"),
                ),
        )
        .child(settings_btn(
            "shortcut-reset-all",
            "全部恢复默认",
            Some(icons::REFRESH),
            SettingsBtnStyle::Subtle,
            custom_count > 0 || this.recording_shortcut.is_some(),
            p,
            cx.listener(|t, _, _, cx| {
                t.config.keybindings.clear();
                t.config.save();
                t.recording_shortcut = None;
                t.shortcut_conflict_msg = None;
                t.show_toast("已恢复全部默认快捷键", cx);
                cx.notify();
            }),
        ));

    let conflict_banner = this.shortcut_conflict_msg.as_ref().map(|msg| {
        div()
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .bg(rgba(0xe11d481a))
            .border_1()
            .border_color(rgba(0xe11d4855))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(0xf43f5e))
                    .child(msg.clone()),
            )
            .child(
                div()
                    .id("shortcut-conflict-dismiss")
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(5.0))
                    .text_xs()
                    .text_color(p.text_muted)
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.surface).text_color(p.text))
                    .on_click(cx.listener(|t, _, _, cx| {
                        t.shortcut_conflict_msg = None;
                        cx.notify();
                    }))
                    .child("关闭"),
            )
    });

    let mut sections = Vec::with_capacity(ShortcutCategory::ALL.len());
    for &cat in ShortcutCategory::ALL {
        let actions: Vec<AppAction> = AppAction::ALL
            .iter()
            .copied()
            .filter(|a| a.category() == cat)
            .collect();

        let mut list = div().flex().flex_col();
        for (idx, action) in actions.into_iter().enumerate() {
            let chord = effective_chord(action, &this.config.keybindings);
            let customized = is_customized(action, &this.config.keybindings);
            let recording = this.recording_shortcut == Some(action);
            let row_id = format!("sc-row-{}", action.id());
            let key_btn_id = format!("sc-bind-{}", action.id());
            let reset_btn_id = format!("sc-reset-{}", action.id());
            let key_text = if recording {
                "按下新快捷键…".to_string()
            } else {
                chord.format_label()
            };

            let mut row = div()
                .id(ElementId::Name(row_id.into()))
                .px(px(12.0))
                .py(px(8.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0));
            if idx > 0 {
                row = row.border_t_1().border_color(p.border_subtle);
            }

            let left = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .min_w_0()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(action.label()),
                )
                .when(customized, |el| {
                    el.child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(p.surface_active)
                            .text_color(p.accent)
                            .text_size(px(10.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child("已改"),
                    )
                });

            let key_pill = div()
                .id(ElementId::Name(key_btn_id.into()))
                .h(px(26.0))
                .min_w(px(74.0))
                .px(px(10.0))
                .rounded(px(6.0))
                .bg(if recording {
                    p.accent
                } else if customized {
                    p.surface_active
                } else {
                    p.surface_well
                })
                .border_1()
                .border_color(if recording || customized {
                    p.accent
                } else {
                    p.border_strong
                })
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if recording {
                    p.accent_text
                } else if customized {
                    p.accent
                } else {
                    p.text
                })
                .cursor_pointer()
                .hover(move |s| {
                    if recording {
                        s.bg(p.accent)
                    } else {
                        s.bg(p.surface).border_color(p.accent)
                    }
                })
                .on_click(cx.listener(move |t, _, _, cx| {
                    cx.stop_propagation();
                    t.shortcut_conflict_msg = None;
                    if t.recording_shortcut == Some(action) {
                        t.recording_shortcut = None;
                    } else {
                        t.recording_shortcut = Some(action);
                    }
                    cx.notify();
                }))
                .child(key_text);

            let right = div()
                .flex()
                .flex_none()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .when(customized, |el| {
                    el.child(
                        div()
                            .id(ElementId::Name(reset_btn_id.into()))
                            .h(px(24.0))
                            .px(px(7.0))
                            .rounded(px(5.0))
                            .border_1()
                            .border_color(p.border_subtle)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .text_color(p.text_muted)
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.surface).text_color(p.text))
                            .on_click(cx.listener(move |t, _, _, cx| {
                                cx.stop_propagation();
                                t.config.keybindings.remove(action.id());
                                t.config.save();
                                if t.recording_shortcut == Some(action) {
                                    t.recording_shortcut = None;
                                }
                                t.shortcut_conflict_msg = None;
                                t.show_toast(
                                    format!(
                                        "已恢复「{}」为 {}",
                                        action.label(),
                                        keymap::effective_chord(action, &t.config.keybindings)
                                            .format_label()
                                    ),
                                    cx,
                                );
                                cx.notify();
                            }))
                            .child("重置"),
                    )
                })
                .child(key_pill);

            list = list.child(row.child(left).child(right));
        }

        sections.push(settings_section(cat.label(), None, list, p));
    }

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(header_bar)
        .when_some(conflict_banner, |el, banner| el.child(banner))
        .children(sections)
}
