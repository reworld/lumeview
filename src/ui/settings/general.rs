use super::*;

pub(super) fn render_settings_tab_general(
    this: &LumeView,
    p: Palette,
    cx: &mut Context<LumeView>,
) -> impl IntoElement {
    use crate::i18n::{UiLanguage, is_en, tr};

    let cur_lang = this.config.language;
    let cur_interval = this.config.slideshow_interval_secs;
    let cur_cache = this.config.max_cache_mb;
    let start_minimal = this.config.start_minimal;
    let ui_animations = this.config.ui_animations;
    let wrap_around = this.config.wrap_around;
    let show_tree = this.config.show_folder_tree;
    let video_loop = this.config.video_loop;
    let pair_raw_jpg = this.config.pair_raw_jpg;

    let cache_badge = if is_en() {
        format!(
            "Used {:.0} MB · {} items",
            this.cache.cache_usage_mb(),
            this.cache.cached_count()
        )
    } else {
        format!(
            "已用 {:.0} MB · {} 张",
            this.cache.cache_usage_mb(),
            this.cache.cached_count()
        )
    };

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(settings_section(
            tr("界面与浏览行为", "Interface & Browsing"),
            None,
            div()
                .flex()
                .flex_col()
                .child(settings_control_row(
                    tr("界面语言 / Language", "Language / 界面语言"),
                    tr(
                        "支持即时切换简体中文与 English，自动模式跟随 Windows 系统语言",
                        "Switch between English and Simplified Chinese instantly; Auto follows Windows locale",
                    ),
                    false,
                    p,
                    settings_segment_group(p).children(
                        UiLanguage::ALL.iter().copied().enumerate().map(|(i, lang)| {
                            settings_segment_item(
                                ElementId::named_usize("set-lang", i),
                                lang.label(),
                                cur_lang == lang,
                                p,
                                cx.listener(move |t, _, _, cx| t.set_language(lang, cx)),
                            )
                        }),
                    ),
                ))
                .child(settings_control_row(
                    tr("打开图片默认模式", "Default Mode for Images"),
                    tr(
                        "极简模式隐藏全部工具栏（底部悬停浮现），开文件夹自动进专业模式",
                        "Minimal Mode hides toolbars (hover bottom to reveal); opening folders enters Pro Mode",
                    ),
                    true,
                    p,
                    settings_segment_group(p)
                        .child(settings_segment_item(
                            "set-mode-minimal",
                            tr("极简模式", "Minimal"),
                            start_minimal,
                            p,
                            cx.listener(|t, _, _, cx| t.set_start_minimal(true, cx)),
                        ))
                        .child(settings_segment_item(
                            "set-mode-enhanced",
                            tr("专业模式", "Pro Mode"),
                            !start_minimal,
                            p,
                            cx.listener(|t, _, _, cx| t.set_start_minimal(false, cx)),
                        )),
                ))
                .child(settings_toggle_row(
                    "set-ui-anim",
                    tr("界面微动效", "UI Micro-Animations"),
                    tr(
                        "鼠标悬停在按钮与导航项上时播放轻快的图标微动画",
                        "Play subtle icon animations when hovering over buttons and nav items",
                    ),
                    ui_animations,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_ui_animations(cx)),
                ))
                .child(settings_toggle_row(
                    "set-tree",
                    tr("专业模式显示侧边目录树", "Show Folder Tree in Pro Mode"),
                    tr(
                        "在左侧展示当前目录结构，随时可用快捷键 F 展开或收起",
                        "Display the folder sidebar on the left (toggle anytime with F)",
                    ),
                    show_tree,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_default_folder_tree(cx)),
                ))
                .child(settings_toggle_row(
                    "set-wrap",
                    tr("首尾循环翻页", "Wrap Around Navigation"),
                    tr(
                        "浏览到第一张或最后一张时自动循环衔接",
                        "Loop seamlessly between the first and last image in a folder",
                    ),
                    wrap_around,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_wrap_around(cx)),
                ))
                .child(settings_toggle_row(
                    "set-vloop",
                    tr("视频自动循环播放", "Loop Videos Automatically"),
                    tr(
                        "单视频播放结束后自动从头重播",
                        "Restart single videos automatically when playback finishes",
                    ),
                    video_loop,
                    true,
                    p,
                    cx.listener(|t, _, w, cx| t.video_toggle_loop(w, cx)),
                ))
                .child(settings_toggle_row(
                    "set-pair-raw",
                    tr("联动处理同名 RAW 文件", "Pair Matching RAW Files"),
                    tr(
                        "删除、导出、归档、重命名或拖出 JPG 时同步操作同名 RAW",
                        "Delete, export, archive, rename, or drag companion RAW files alongside JPG",
                    ),
                    pair_raw_jpg,
                    true,
                    p,
                    cx.listener(|t, _, _, cx| t.toggle_pair_raw_jpg(cx)),
                )),
            p,
        ))
        .child(settings_section(
            tr("播放与解码缓存", "Playback & Decode Cache"),
            Some(
                settings_status_badge(cache_badge, p.accent, p.text_muted, p.surface)
                    .into_any_element(),
            ),
            div()
                .flex()
                .flex_col()
                .child(settings_control_row(
                    tr("幻灯片播放间隔", "Slideshow Interval"),
                    tr("自动轮播时每张图片的停留时间", "Delay per image during automatic slideshow"),
                    false,
                    p,
                    settings_segment_group(p).children(
                        [1.0_f32, 2.0, 3.0, 5.0, 10.0].into_iter().map(|s| {
                            let active = (cur_interval - s).abs() < 0.1;
                            settings_segment_item(
                                ElementId::named_usize("set-slide", s as usize),
                                format!("{s:.0}s"),
                                active,
                                p,
                                cx.listener(move |t, _, _, cx| t.set_slideshow_interval(s, cx)),
                            )
                        }),
                    ),
                ))
                .child(settings_control_row(
                    tr("内存图像缓存上限", "Image Memory Cache Limit"),
                    tr(
                        "预解码相邻图片的常驻内存额度，越大连翻越顺滑",
                        "RAM budget for pre-decoded neighbors; higher values make rapid browsing smoother",
                    ),
                    true,
                    p,
                    settings_segment_group(p).children(
                        [256usize, 512, 1024, 2048].into_iter().map(|mb| {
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
                        }),
                    ),
                )),
            p,
        ))
}
