//! Crisp monochrome SVG icon data (24x24 / 16x16 viewBox) rendered via `resvg` + `tiny-skia`,
//! with Argus-style hover micro-animations cached lazily per quantized frame.
//!
//! Rasterizes each icon at 48x48 (3x supersampled for HiDPI sharpness) into a cached
//! tinted BGRA `RenderImage` so GPUI renders via the proven `img()` D3D11 texture path,
//! completely avoiding GPUI 0.3.0's `svg().data().text_color(...)` alpha-mask black-frame issue
//! observed on Windows.

use gpui::{
    AnyView, App, AppContext, IntoElement, ParentElement, RenderImage, Rgba, Styled, Window, div,
    img, px,
};
use image::{Frame, RgbaImage};
use parking_lot::Mutex;
use smallvec::smallvec;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::{Arc, LazyLock};

pub const WIN_MIN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.35" stroke-linecap="round"><path d="M3.5 8.5h9"/></svg>"##;
pub const WIN_MAX: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.3" stroke-linejoin="round"><rect x="3.5" y="3.5" width="9" height="9" rx="1.2"/></svg>"##;
pub const WIN_RESTORE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.25" stroke-linejoin="round"><rect x="3" y="5" width="8" height="8" rx="1"/><path d="M5.5 5V3.5A.5.5 0 0 1 6 3h6.5a.5.5 0 0 1 .5.5V10a.5.5 0 0 1-.5.5H11"/></svg>"##;
pub const WIN_CLOSE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round"><path d="M4 4l8 8M12 4l-8 8"/></svg>"##;

pub const CHEVRON_LEFT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 18l-6-6 6-6"/></svg>"##;
pub const CHEVRON_RIGHT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18l6-6-6-6"/></svg>"##;
pub const CHEVRON_UP: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 15l-6-6-6 6"/></svg>"##;
pub const CHEVRONS_RIGHT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 17l5-5-5-5M13 17l5-5-5-5"/></svg>"##;

pub const ZOOM_OUT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.2" stroke-linecap="round"><path d="M5 12h14"/></svg>"##;
pub const ZOOM_IN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.2" stroke-linecap="round"><path d="M12 5v14M5 12h14"/></svg>"##;

pub const GALLERY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 14h18M9 14v6M15 14v6"/></svg>"##;
pub const INFO: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M12 16v-4M12 8h.01"/></svg>"##;
pub const SETTINGS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.09a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.09a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>"##;
pub const MOON: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.79A9 9 0 1 1 11.21 3a7 7 0 0 0 9.79 9.79z"/></svg>"##;
pub const SUN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M4.93 19.07l1.41-1.41M17.66 6.34l1.41-1.41"/></svg>"##;
pub const HELP: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M9.5 9a2.5 2.5 0 0 1 4.8.8c0 1.7-2.3 2.1-2.3 3.4M12 17h.01"/></svg>"##;

pub const STEP_PREV: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M6 6v12"/><path d="M18 6l-9 6 9 6V6z" fill="#000000" stroke="none"/></svg>"##;
pub const STEP_NEXT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6v12"/><path d="M6 6l9 6-9 6V6z" fill="#000000" stroke="none"/></svg>"##;
pub const PLAY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#000000"><path d="M7 5.5v13a1 1 0 0 0 1.5.86l10.5-6.5a1 1 0 0 0 0-1.72L8.5 4.64A1 1 0 0 0 7 5.5z"/></svg>"##;
pub const PAUSE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#000000"><rect x="6" y="5" width="4.5" height="14" rx="1.2"/><rect x="13.5" y="5" width="4.5" height="14" rx="1.2"/></svg>"##;

pub const SLIDERS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h16M4 12h16M4 18h16"/><circle cx="9" cy="6" r="2.2" fill="#000000"/><circle cx="15" cy="12" r="2.2" fill="#000000"/><circle cx="10" cy="18" r="2.2" fill="#000000"/></svg>"##;
pub const LINK_FILE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/><path d="M9.5 14.5l1.8 1.8 3.5-3.8"/></svg>"##;
pub const FILM: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2.2"/><path d="M7.5 4v16M16.5 4v16M3 9.5h4.5M3 14.5h4.5M16.5 9.5H21M16.5 14.5H21"/></svg>"##;
pub const REFRESH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 11a8 8 0 1 0 1.8 5.2"/><path d="M20 4v7h-7"/></svg>"##;

pub const IMAGE_FILE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2.2"/><circle cx="8.5" cy="9.5" r="1.5" fill="#000000" stroke="none"/><path d="M21 16l-4.5-4.5a1.2 1.2 0 0 0-1.7 0L9 17.3l-2.3-2.3a1.2 1.2 0 0 0-1.7 0L3 17"/></svg>"##;
pub const FOLDER_OPEN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4.2l2 2H19a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z"/></svg>"##;
pub const GLOBE_LINK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M3.6 9h16.8M3.6 15h16.8"/><path d="M12 3a13.5 13.5 0 0 1 0 18M12 3a13.5 13.5 0 0 0 0 18"/></svg>"##;
pub const COMPARE_SPLIT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2.2"/><path d="M12 4v16"/></svg>"##;
pub const PANEL_LEFT_CLOSE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2.5"/><path d="M9 4v16"/><path d="M16 9.5L13.5 12 16 14.5"/></svg>"##;
pub const KEYBOARD: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="2.5" y="5" width="19" height="14" rx="2.5"/><path d="M6.5 9.5h.01M10 9.5h.01M13.5 9.5h.01M17 9.5h.01M7.5 12.5h.01M11 12.5h.01M14.5 12.5h.01M17.5 12.5h.01M8 15.5h8"/></svg>"##;

/// Semantic hover micro-animation curves played once when the pointer enters a button or nav item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconMotion {
    None,
    /// 45° clockwise gear rotation with subtle spring settle (matches 8-tooth gear symmetry).
    SpinGear,
    /// Gentle damped pendulum sway (moon / help).
    Rock,
    /// Sunburst rotation + subtle elastic pulse (sun).
    SunPulse,
    /// Directional nudge left + spring return (prev / step-prev).
    NudgeLeft,
    /// Directional nudge right + spring return (next / step-next / play / overflow).
    NudgeRight,
    /// Directional nudge up + spring return (gallery / info / collapse).
    NudgeUp,
    /// Directional nudge down + spring return (minimize).
    NudgeDown,
    /// Elastic scale-up pop (zoom-in / maximize / open / compare).
    PopUp,
    /// Elastic scale-down squeeze (zoom-out / pause).
    PopDown,
    /// Crisp 90° X twist with slight pop (close).
    CloseTwist,
    /// Multi-part SVG animation: 3 slider knobs glide in opposing phases (`SLIDERS`).
    SlidersGlide,
    /// Multi-part SVG animation: film sprocket dividers scroll smoothly (`FILM`).
    FilmScroll,
    /// Multi-part SVG animation: document checkmark lifts & pops (`LINK_FILE`).
    CheckBounce,
    /// Multi-part SVG animation: sidebar divider & chevron glide left inside steady frame (`PANEL_LEFT_CLOSE`).
    PanelCollapse,
}

/// Duration of a single hover micro-animation in milliseconds.
pub const ICON_ANIM_DURATION_MS: u64 = 280;
const ANIM_STEPS: u8 = 12;
const RASTER_PX: u32 = 48;
const MAX_ICON_CACHE_ENTRIES: usize = 1024;
const MAX_ANIM_ICON_CACHE_ENTRIES: usize = 2048;

type AnimAlphaKey = (usize, IconMotion, u8);
type AnimIconKey = (usize, IconMotion, u8, u32);

type AlphaMap<K> = Mutex<HashMap<K, Option<Arc<Vec<u8>>>>>;
type IconMap<K> = Mutex<HashMap<K, Arc<RenderImage>>>;

static ALPHA_CACHE: LazyLock<AlphaMap<usize>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static ICON_CACHE: LazyLock<IconMap<(usize, u32)>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static ANIM_ALPHA_CACHE: LazyLock<AlphaMap<AnimAlphaKey>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static ANIM_ICON_CACHE: LazyLock<IconMap<AnimIconKey>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn rgba_key(c: Rgba) -> (u8, u8, u8, u8, u32) {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = (c.a.clamp(0.0, 1.0) * 255.0).round() as u8;
    let key = ((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | (a as u32);
    (r, g, b, a, key)
}

fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    let c1 = 1.70158_f32;
    let c3 = c1 + 1.0;
    1.0 + c3 * t * t * t + c1 * t * t
}

fn bell_attack(t: f32) -> f32 {
    let s = (t.clamp(0.0, 1.0) * PI).sin();
    s.max(0.0).powf(0.82)
}

fn rasterize_tree_alpha(
    data: &[u8],
    transform_fn: impl FnOnce(tiny_skia::Transform) -> tiny_skia::Transform,
) -> Option<Arc<Vec<u8>>> {
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(data, &options).ok()?;
    let size = tree.size();
    let mut pixmap = tiny_skia::Pixmap::new(RASTER_PX, RASTER_PX)?;
    let sx = RASTER_PX as f32 / size.width().max(1.0);
    let sy = RASTER_PX as f32 / size.height().max(1.0);
    let base = tiny_skia::Transform::from_scale(sx, sy);
    let ts = transform_fn(base);
    resvg::render(&tree, ts, &mut pixmap.as_mut());
    let alpha: Vec<u8> = pixmap.pixels().iter().map(|p| p.alpha()).collect();
    Some(Arc::new(alpha))
}

fn rasterize_alpha(data: &'static [u8]) -> Option<Arc<Vec<u8>>> {
    let ptr = data.as_ptr() as usize;
    if let Some(hit) = ALPHA_CACHE.lock().get(&ptr) {
        return hit.clone();
    }
    let arc = rasterize_tree_alpha(data, |base| base)?;
    ALPHA_CACHE.lock().insert(ptr, Some(arc.clone()));
    Some(arc)
}

fn rasterize_animated_alpha(
    data: &'static [u8],
    motion: IconMotion,
    step: u8,
) -> Option<Arc<Vec<u8>>> {
    if step == 0 || motion == IconMotion::None {
        return rasterize_alpha(data);
    }
    let key_ptr = match motion {
        // Hardcoded multi-part motions ignore `data`; key strictly by `(0, motion, step)`
        // so cache entries are never duplicated or aliased across unrelated icons.
        IconMotion::SlidersGlide
        | IconMotion::FilmScroll
        | IconMotion::CheckBounce
        | IconMotion::PanelCollapse => 0,
        _ => data.as_ptr() as usize,
    };
    let key = (key_ptr, motion, step);
    if let Some(hit) = ANIM_ALPHA_CACHE.lock().get(&key) {
        return hit.clone();
    }

    let t = (step as f32) / (ANIM_STEPS as f32 + 1.0);
    let attack = bell_attack(t);
    let half = RASTER_PX as f32 * 0.5;

    let arc = match motion {
        IconMotion::None => rasterize_alpha(data),
        IconMotion::SlidersGlide => {
            debug_assert_eq!(data, SLIDERS);
            let c1 = 9.0 + 3.6 * attack;
            let c2 = 15.0 - 3.6 * attack;
            let c3 = 10.0 + 3.0 * attack;
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h16M4 12h16M4 18h16"/><circle cx="{c1:.2}" cy="6" r="2.2" fill="#000000"/><circle cx="{c2:.2}" cy="12" r="2.2" fill="#000000"/><circle cx="{c3:.2}" cy="18" r="2.2" fill="#000000"/></svg>"##
            );
            rasterize_tree_alpha(svg.as_bytes(), |base| base)
        }
        IconMotion::FilmScroll => {
            debug_assert_eq!(data, FILM);
            let y1 = 9.5 + 2.2 * attack;
            let y2 = 14.5 + 2.2 * attack;
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2.2"/><path d="M7.5 4v16M16.5 4v16M3 {y1:.2}h4.5M3 {y2:.2}h4.5M16.5 {y1:.2}H21M16.5 {y2:.2}H21"/></svg>"##
            );
            rasterize_tree_alpha(svg.as_bytes(), |base| base)
        }
        IconMotion::CheckBounce => {
            debug_assert_eq!(data, LINK_FILE);
            let dy = -1.7 * attack;
            let y_a = 14.5 + dy;
            let y_b = 16.3 + dy;
            let y_c = 12.5 + dy;
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/><path d="M9.5 {y_a:.2}L11.3 {y_b:.2}L14.8 {y_c:.2}"/></svg>"##
            );
            rasterize_tree_alpha(svg.as_bytes(), |base| base)
        }
        IconMotion::PanelCollapse => {
            debug_assert_eq!(data, PANEL_LEFT_CLOSE);
            let div_x = 9.0 - 1.4 * attack;
            let tip_x = 13.5 - 2.0 * attack;
            let tail_x = 16.0 - 2.0 * attack;
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2.5"/><path d="M{div_x:.2} 4v16"/><path d="M{tail_x:.2} 9.5L{tip_x:.2} 12 {tail_x:.2} 14.5"/></svg>"##
            );
            rasterize_tree_alpha(svg.as_bytes(), |base| base)
        }
        IconMotion::SpinGear => {
            let deg = 45.0 * ease_out_back(t);
            rasterize_tree_alpha(data, |base| {
                base.post_concat(tiny_skia::Transform::from_rotate_at(deg, half, half))
            })
        }
        IconMotion::Rock => {
            let deg = (t * 2.0 * PI).sin() * (1.0 - t * 0.35) * 14.0;
            rasterize_tree_alpha(data, |base| {
                base.post_concat(tiny_skia::Transform::from_rotate_at(deg, half, half))
            })
        }
        IconMotion::SunPulse => {
            let deg = 45.0 * ease_out_cubic(t);
            let s = 1.0 + 0.11 * attack;
            rasterize_tree_alpha(data, |base| {
                base.post_translate(-half, -half)
                    .post_scale(s, s)
                    .post_translate(half, half)
                    .post_concat(tiny_skia::Transform::from_rotate_at(deg, half, half))
            })
        }
        IconMotion::NudgeLeft => {
            let dx = -4.2 * attack;
            rasterize_tree_alpha(data, |base| base.post_translate(dx, 0.0))
        }
        IconMotion::NudgeRight => {
            let dx = 4.2 * attack;
            rasterize_tree_alpha(data, |base| base.post_translate(dx, 0.0))
        }
        IconMotion::NudgeUp => {
            let dy = -3.8 * attack;
            rasterize_tree_alpha(data, |base| base.post_translate(0.0, dy))
        }
        IconMotion::NudgeDown => {
            let dy = 3.4 * attack;
            rasterize_tree_alpha(data, |base| base.post_translate(0.0, dy))
        }
        IconMotion::PopUp => {
            let s = 1.0 + 0.15 * attack;
            rasterize_tree_alpha(data, |base| {
                base.post_translate(-half, -half)
                    .post_scale(s, s)
                    .post_translate(half, half)
            })
        }
        IconMotion::PopDown => {
            let s = 1.0 - 0.13 * attack;
            rasterize_tree_alpha(data, |base| {
                base.post_translate(-half, -half)
                    .post_scale(s, s)
                    .post_translate(half, half)
            })
        }
        IconMotion::CloseTwist => {
            let deg = 90.0 * ease_out_cubic(t);
            let s = 1.0 + 0.08 * attack;
            rasterize_tree_alpha(data, |base| {
                base.post_translate(-half, -half)
                    .post_scale(s, s)
                    .post_translate(half, half)
                    .post_concat(tiny_skia::Transform::from_rotate_at(deg, half, half))
            })
        }
    };

    ANIM_ALPHA_CACHE.lock().insert(key, arc.clone());
    arc
}

fn tint_alpha_mask(mask: &[u8], r: u8, g: u8, b: u8, a: u8) -> Option<Arc<RenderImage>> {
    let mut bgra = Vec::with_capacity(mask.len() * 4);
    if a == 255 {
        for &ma in mask {
            bgra.extend_from_slice(&[b, g, r, ma]);
        }
    } else {
        let a16 = a as u16;
        for &ma in mask {
            let out_a = ((ma as u16 * a16 + 127) / 255) as u8;
            bgra.extend_from_slice(&[b, g, r, out_a]);
        }
    }
    let buf = RgbaImage::from_raw(RASTER_PX, RASTER_PX, bgra)?;
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(buf)])))
}

fn get_tinted_icon(data: &'static [u8], color: Rgba) -> Option<Arc<RenderImage>> {
    let ptr = data.as_ptr() as usize;
    let (r, g, b, a, ckey) = rgba_key(color);
    if let Some(hit) = ICON_CACHE.lock().get(&(ptr, ckey)) {
        return Some(hit.clone());
    }
    let mask = rasterize_alpha(data)?;
    let ri = tint_alpha_mask(&mask, r, g, b, a)?;
    let mut cache = ICON_CACHE.lock();
    if cache.len() >= MAX_ICON_CACHE_ENTRIES {
        cache.clear();
    }
    cache.insert((ptr, ckey), ri.clone());
    Some(ri)
}

fn get_tinted_animated_icon(
    data: &'static [u8],
    motion: IconMotion,
    progress: f32,
    color: Rgba,
) -> Option<Arc<RenderImage>> {
    if motion == IconMotion::None || progress <= 0.0 || progress >= 1.0 {
        return get_tinted_icon(data, color);
    }
    let step = ((progress * (ANIM_STEPS as f32 + 1.0)).round() as u8).clamp(1, ANIM_STEPS);
    let ptr = data.as_ptr() as usize;
    let (r, g, b, a, ckey) = rgba_key(color);
    let key = (ptr, motion, step, ckey);
    if let Some(hit) = ANIM_ICON_CACHE.lock().get(&key) {
        return Some(hit.clone());
    }
    let mask = rasterize_animated_alpha(data, motion, step)?;
    let ri = tint_alpha_mask(&mask, r, g, b, a)?;
    let mut cache = ANIM_ICON_CACHE.lock();
    if cache.len() >= MAX_ANIM_ICON_CACHE_ENTRIES {
        cache.clear();
    }
    cache.insert(key, ri.clone());
    Some(ri)
}

pub fn icon(data: &'static [u8], size: f32, color: Rgba) -> impl IntoElement {
    icon_animated(data, size, color, IconMotion::None, 0.0)
}

pub fn icon_animated(
    data: &'static [u8],
    size: f32,
    color: Rgba,
    motion: IconMotion,
    progress: f32,
) -> impl IntoElement {
    if let Some(ri) = get_tinted_animated_icon(data, motion, progress, color) {
        img(ri)
            .flex_none()
            .w(px(size))
            .h(px(size))
            .into_any_element()
    } else {
        div().flex_none().w(px(size)).h(px(size)).into_any_element()
    }
}

pub fn build_tooltip(
    label: impl Into<gpui::SharedString>,
    bg: Rgba,
    border: Rgba,
    fg: Rgba,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let label = label.into();
    move |_, cx| {
        let label = label.clone();
        cx.new(move |_| SimpleTooltip {
            label,
            bg,
            border,
            fg,
        })
        .into()
    }
}

struct SimpleTooltip {
    label: gpui::SharedString,
    bg: Rgba,
    border: Rgba,
    fg: Rgba,
}

impl gpui::Render for SimpleTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .bg(self.bg)
            .border_1()
            .border_color(self.border)
            .text_xs()
            .text_color(self.fg)
            .child(self.label.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_icons_rasterize_and_tint_non_empty() {
        let icons: &[(&str, &[u8])] = &[
            ("win_min", WIN_MIN),
            ("win_max", WIN_MAX),
            ("win_restore", WIN_RESTORE),
            ("win_close", WIN_CLOSE),
            ("chevron_left", CHEVRON_LEFT),
            ("chevron_right", CHEVRON_RIGHT),
            ("chevron_up", CHEVRON_UP),
            ("chevrons_right", CHEVRONS_RIGHT),
            ("zoom_out", ZOOM_OUT),
            ("zoom_in", ZOOM_IN),
            ("gallery", GALLERY),
            ("info", INFO),
            ("settings", SETTINGS),
            ("moon", MOON),
            ("sun", SUN),
            ("help", HELP),
            ("step_prev", STEP_PREV),
            ("step_next", STEP_NEXT),
            ("play", PLAY),
            ("pause", PAUSE),
            ("sliders", SLIDERS),
            ("link_file", LINK_FILE),
            ("film", FILM),
            ("refresh", REFRESH),
            ("image_file", IMAGE_FILE),
            ("folder_open", FOLDER_OPEN),
            ("compare_split", COMPARE_SPLIT),
            ("panel_left_close", PANEL_LEFT_CLOSE),
        ];
        let fg = Rgba {
            r: 0.9,
            g: 0.94,
            b: 0.98,
            a: 1.0,
        };
        for (name, data) in icons {
            let ri =
                get_tinted_icon(data, fg).unwrap_or_else(|| panic!("{name} failed to rasterize"));
            let bytes = ri.as_bytes(0).expect("frame bytes");
            let nonzero_alpha = bytes.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count();
            assert!(
                nonzero_alpha >= 20,
                "{name} rendered too few visible pixels ({nonzero_alpha})"
            );
            // Verify BGRA tint (b >= r because fg.b > fg.r).
            let lit = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .find(|p| p[3] > 128)
                .expect("lit pixel");
            assert!(
                lit[0] >= lit[2],
                "{name} expected BGRA tint order, got {lit:?}"
            );
        }
    }

    #[test]
    fn all_icon_motions_render_non_empty_mid_frames() {
        let cases: &[(&str, &[u8], IconMotion)] = &[
            ("spin_gear", SETTINGS, IconMotion::SpinGear),
            ("rock", MOON, IconMotion::Rock),
            ("sun_pulse", SUN, IconMotion::SunPulse),
            ("nudge_left", CHEVRON_LEFT, IconMotion::NudgeLeft),
            ("nudge_right", CHEVRON_RIGHT, IconMotion::NudgeRight),
            ("nudge_up", GALLERY, IconMotion::NudgeUp),
            ("nudge_down", WIN_MIN, IconMotion::NudgeDown),
            ("pop_up", ZOOM_IN, IconMotion::PopUp),
            ("pop_down", ZOOM_OUT, IconMotion::PopDown),
            ("close_twist", WIN_CLOSE, IconMotion::CloseTwist),
            ("sliders_glide", SLIDERS, IconMotion::SlidersGlide),
            ("film_scroll", FILM, IconMotion::FilmScroll),
            ("check_bounce", LINK_FILE, IconMotion::CheckBounce),
            (
                "panel_collapse",
                PANEL_LEFT_CLOSE,
                IconMotion::PanelCollapse,
            ),
        ];
        let fg = Rgba {
            r: 0.22,
            g: 0.74,
            b: 0.97,
            a: 1.0,
        };
        for &(name, data, motion) in cases {
            let ri = get_tinted_animated_icon(data, motion, 0.45, fg)
                .unwrap_or_else(|| panic!("{name} animated frame failed to rasterize"));
            let bytes = ri.as_bytes(0).expect("frame bytes");
            let nonzero_alpha = bytes.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count();
            assert!(
                nonzero_alpha >= 20,
                "{name} animated frame rendered too few visible pixels ({nonzero_alpha})"
            );
        }
    }
}
