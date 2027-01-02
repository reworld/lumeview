#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod cache;
mod color;
mod compare;
mod config;
mod culling;
mod decoder;
mod dir_watch;
mod drag_out;
mod file_assoc;
mod folder;
mod folder_tree;
mod i18n;
mod icons;
mod lut;
mod metadata;
mod mpv;
mod raw;
mod reader_mode;
mod smart_cull;
mod theme;
mod thumb_cache;
mod ui;
mod updater;
mod video;
mod viewport;
mod wic;

use app::LumeView;
use config::AppConfig;
use gpui::{
    App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowOptions, px, size,
};
use gpui_platform::application;
use std::path::PathBuf;

fn main() {
    if let Some(code) = updater::handle_internal_update_args() {
        std::process::exit(code);
    }
    file_assoc::set_process_app_user_model_id();
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if raw_args.iter().any(|a| a == "--register") {
        let cfg = AppConfig::load();
        let scope = if raw_args.iter().any(|a| a == "--core") {
            file_assoc::FileAssocScope::Core
        } else if raw_args.iter().any(|a| a == "--common") {
            file_assoc::FileAssocScope::Common
        } else if raw_args.iter().any(|a| a == "--full") {
            file_assoc::FileAssocScope::Full
        } else {
            cfg.file_assoc_scope
        };
        let inc_raw = if raw_args.iter().any(|a| a == "--raw") {
            true
        } else if raw_args.iter().any(|a| a == "--no-raw") {
            false
        } else {
            cfg.file_assoc_include_raw
        };
        let inc_vid = if raw_args.iter().any(|a| a == "--video") {
            true
        } else if raw_args.iter().any(|a| a == "--no-video") {
            false
        } else {
            cfg.file_assoc_include_video
        };
        let _ = file_assoc::register_context_menu();
        let res = file_assoc::register_file_associations(inc_raw, inc_vid, scope);
        if res.is_ok() && !raw_args.iter().any(|a| a == "--no-ui") {
            let _ = file_assoc::open_windows_default_apps();
        }
        std::process::exit(if res.is_ok() { 0 } else { 1 });
    }
    if raw_args.iter().any(|a| a == "--unregister") {
        let _ = file_assoc::unregister_context_menu();
        let res = file_assoc::unregister_file_associations();
        std::process::exit(if res.is_ok() { 0 } else { 1 });
    }

    let initial_paths: Vec<PathBuf> = updater::filter_startup_paths(std::env::args_os().skip(1));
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
            cx.new(|cx| LumeView::new(cfg.clone(), initial_paths.clone(), window, cx))
        })
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}
