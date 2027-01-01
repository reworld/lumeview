use super::*;

pub(super) fn render_video_controls(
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
        Some(tag) => format!("{} · {tag}", tr("增强", "Enhance")),
        None => tr("增强", "Enhance").to_string(),
    };
    let enhance_open = this.show_video_enhance_menu && player.is_mpv();
    let audio_label = if !has_audio {
        tr("无音轨", "No Audio").to_string()
    } else if !supports_audio {
        tr("静音 (FF)", "Muted (FF)").to_string()
    } else if muted {
        tr("静音", "Muted").to_string()
    } else {
        format!("{} {volume}%", tr("音量", "Vol"))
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
                tr("无音轨", "No Audio").to_string()
            } else if !supports_audio || muted {
                tr("静音", "Mute").to_string()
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
                                    tr("上一帧 ([)", "Previous Frame ([)"),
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
                                    if is_playing {
                                        icons::PAUSE
                                    } else {
                                        icons::PLAY
                                    },
                                    if is_playing {
                                        icons::IconMotion::PopDown
                                    } else {
                                        icons::IconMotion::NudgeRight
                                    },
                                    14.0,
                                    if is_playing {
                                        tr("暂停 (Space)", "Pause (Space)")
                                    } else {
                                        tr("播放 (Space)", "Play (Space)")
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
                                    tr("下一帧 (])", "Next Frame (])"),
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
                                    tr("循环", "Loop"),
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
                                        if need_mpv {
                                            tr("安装 mpv", "Get mpv")
                                        } else {
                                            tr("视频引擎", "Engine")
                                        },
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
                    tr("上一帧 ([)", "Previous Frame ([)"),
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
                    if is_playing {
                        icons::PAUSE
                    } else {
                        icons::PLAY
                    },
                    if is_playing {
                        icons::IconMotion::PopDown
                    } else {
                        icons::IconMotion::NudgeRight
                    },
                    14.0,
                    if is_playing {
                        tr("暂停 (Space)", "Pause (Space)")
                    } else {
                        tr("播放 (Space)", "Play (Space)")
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
                    tr("下一帧 (])", "Next Frame (])"),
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
                    tr("循环", "Loop"),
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
                        if need_mpv {
                            tr("安装 libmpv", "Install libmpv")
                        } else {
                            tr("视频组件", "Video Deps")
                        },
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

pub(super) fn render_video_enhance_menu(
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
                                .child(tr(
                                    "视频增强（N 卡 / libmpv）",
                                    "Video Enhancements (NVIDIA / libmpv)",
                                )),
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
                            tr("RTX VSR 2× 超分", "RTX VSR 2× Super Res"),
                            tr(
                                "D3D11VA 零拷贝 · 需 RTX 20+ 且在 NVIDIA App 开启",
                                "Zero-copy D3D11VA · Requires RTX 20+ & NVIDIA App",
                            ),
                            vsr_on,
                            true,
                            p,
                            cx.listener(|t, _, w, cx| t.toggle_video_vsr(w, cx)),
                        ))
                        .child(settings_toggle_row(
                            "ve-rtx-hdr",
                            "RTX Video HDR",
                            tr(
                                "SDR→HDR10 · 仅 Windows HDR 开启时生效",
                                "SDR→HDR10 · Active only when Windows HDR is on",
                            ),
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
                                .child(tr(
                                    "HDR 输出模式（target-colorspace-hint-mode）",
                                    "HDR Output Mode (target-colorspace-hint-mode)",
                                )),
                        )
                        .child(
                            settings_segment_group(p)
                                .child(settings_segment_item(
                                    "ve-hdr-target",
                                    tr("精准映射", "Target"),
                                    hdr_hint_mode == VideoHdrHintMode::Target,
                                    p,
                                    cx.listener(|t, _, w, cx| {
                                        t.set_video_hdr_hint_mode(VideoHdrHintMode::Target, w, cx)
                                    }),
                                ))
                                .child(settings_segment_item(
                                    "ve-hdr-source",
                                    tr("原片直出", "Source"),
                                    hdr_hint_mode == VideoHdrHintMode::Source,
                                    p,
                                    cx.listener(|t, _, w, cx| {
                                        t.set_video_hdr_hint_mode(VideoHdrHintMode::Source, w, cx)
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
                                .child(tr(
                                    "补帧与平滑（开启后后续视频默认沿用）",
                                    "Frame Smoothing (persists for subsequent videos)",
                                )),
                        )
                        .child(
                            settings_segment_group(p)
                                .child(settings_segment_item(
                                    "ve-interp-off",
                                    tr("关", "Off"),
                                    interp == VideoInterpMode::Off,
                                    p,
                                    cx.listener(|t, _, w, cx| {
                                        t.set_video_interp_mode(VideoInterpMode::Off, w, cx)
                                    }),
                                ))
                                .child(settings_segment_item(
                                    "ve-interp-res",
                                    tr("平滑", "Smooth"),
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
                                    tr("运动", "Motion"),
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
                .child(div().text_xs().text_color(p.text_dim).child(tr(
                    "三项均运行于 D3D11 管线，可同时开启且自动跟随屏幕刷新率。",
                    "All run on D3D11, can be combined, and adapt to display refresh rate.",
                )))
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
                            (None, _) => tr("A-B 循环", "A-B Loop"),
                            (Some(_), None) => tr("设 B 点", "Set B"),
                            (Some(_), Some(_)) => tr("清 A-B", "Clear A-B"),
                        };
                        el.child(div().w_full().h(px(1.0)).bg(p.border))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.text_muted)
                                    .child(tr("音轨 · 字幕 · 工具", "Audio · Subtitles · Tools")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap(px(6.0))
                                    .child(settings_segment_item(
                                        "ve-shot",
                                        tr("无损截帧", "Screenshot"),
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
                                        tr("外挂字幕…", "Load Sub…"),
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
                                            .id(ElementId::named_usize(
                                                "ve-aud",
                                                aid.max(0) as usize,
                                            ))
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
                                            div()
                                                .text_xs()
                                                .text_color(p.text_dim)
                                                .child(crate::i18n::tr("音轨", "Audio Tracks")),
                                        )
                                        .child(row),
                                )
                            })
                            .when(!sub_tracks.is_empty(), |el| {
                                let any_sel = sub_tracks.iter().any(|s| s.selected);
                                let mut row =
                                    div().flex().flex_row().flex_wrap().gap(px(5.0)).child(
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
                                            .text_color(if !any_sel { p.accent } else { p.text })
                                            .cursor_pointer()
                                            .on_click(cx.listener(|t, _, _, cx| {
                                                t.video_set_sub_track(None, cx);
                                            }))
                                            .child(crate::i18n::tr("关闭", "Off")),
                                    );
                                for tr in sub_tracks {
                                    let sid = tr.id;
                                    let lbl = tr.display_label();
                                    let sel = tr.selected;
                                    row = row.child(
                                        div()
                                            .id(ElementId::named_usize(
                                                "ve-sub",
                                                sid.max(0) as usize,
                                            ))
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
                                            div()
                                                .text_xs()
                                                .text_color(p.text_dim)
                                                .child(crate::i18n::tr("字幕", "Subtitles")),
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
