use super::*;

pub(super) fn render_settings_tab_general(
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
                    "内存图像缓存上限",
                    "预解码相邻图片的常驻内存额度，越大连翻越顺滑",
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
