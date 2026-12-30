#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod cache;
mod compare;
mod config;
mod culling;
mod decoder;
mod drag_out;
mod file_assoc;
mod folder;
mod folder_tree;
mod icons;
mod metadata;
mod mpv;
mod raw;
mod theme;
mod thumb_cache;
mod ui;
mod ui_compare;
mod updater;
mod video;
mod viewport;

use app::LumeView;
use config::AppConfig;
use gpui::{
    App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowOptions, px, size,
};
use gpui_platform::application;
use std::path::PathBuf;

fn main() {
    let initial_paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let cfg = AppConfig::load();
    let win_w = cfg.window_width.clamp(360.0, 3840.0);
    let win_h = cfg.window_height.clamp(420.0, 2160.0);
    let maximized = cfg.window_maximized;

    application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(win_w), px(win_h)), cx);
        let window_bounds = if maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        };
        let options = WindowOptions {
            window_bounds: Some(window_bounds),
            titlebar: Some(TitlebarOptions {
                title: Some("LumeView".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            window_decorations: Some(WindowDecorations::Client),
            window_background: WindowBackgroundAppearance::Opaque,
            window_min_size: Some(size(px(360.0), px(420.0))),
            focus: true,
            ..Default::default()
        };

        cx.open_window(options, move |window, cx| {
            cx.new(|cx| LumeView::new(initial_paths.clone(), window, cx))
        })
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}
