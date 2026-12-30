//! Crisp monochrome SVG icon data (24x24 / 16x16 viewBox) rendered via `resvg` + `tiny-skia`.
//!
//! Rasterizes each icon once at 48x48 (3x supersampled for HiDPI sharpness) into a cached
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

const RASTER_PX: u32 = 48;

static ALPHA_CACHE: LazyLock<Mutex<HashMap<usize, Option<Arc<Vec<u8>>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static ICON_CACHE: LazyLock<Mutex<HashMap<(usize, u32), Arc<RenderImage>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn rgba_key(c: Rgba) -> (u8, u8, u8, u8, u32) {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = (c.a.clamp(0.0, 1.0) * 255.0).round() as u8;
    let key = ((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | (a as u32);
    (r, g, b, a, key)
}

fn rasterize_alpha(data: &'static [u8]) -> Option<Arc<Vec<u8>>> {
    let ptr = data.as_ptr() as usize;
    if let Some(hit) = ALPHA_CACHE.lock().get(&ptr) {
        return hit.clone();
    }
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(data, &options).ok()?;
    let size = tree.size();
    let mut pixmap = tiny_skia::Pixmap::new(RASTER_PX, RASTER_PX)?;
    let sx = RASTER_PX as f32 / size.width().max(1.0);
    let sy = RASTER_PX as f32 / size.height().max(1.0);
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(sx, sy),
        &mut pixmap.as_mut(),
    );
    let alpha: Vec<u8> = pixmap.pixels().iter().map(|p| p.alpha()).collect();
    let arc = Arc::new(alpha);
    ALPHA_CACHE.lock().insert(ptr, Some(arc.clone()));
    Some(arc)
}

fn get_tinted_icon(data: &'static [u8], color: Rgba) -> Option<Arc<RenderImage>> {
    let ptr = data.as_ptr() as usize;
    let (r, g, b, a, ckey) = rgba_key(color);
    if let Some(hit) = ICON_CACHE.lock().get(&(ptr, ckey)) {
        return Some(hit.clone());
    }
    let mask = rasterize_alpha(data)?;
    let mut bgra = Vec::with_capacity((RASTER_PX * RASTER_PX * 4) as usize);
    let af = a as f32 / 255.0;
    for &ma in mask.iter() {
        let out_a = ((ma as f32 * af).round() as u32).min(255) as u8;
        bgra.push(b);
        bgra.push(g);
        bgra.push(r);
        bgra.push(out_a);
    }
    let buf = RgbaImage::from_raw(RASTER_PX, RASTER_PX, bgra)?;
    let ri = Arc::new(RenderImage::new(smallvec![Frame::new(buf)]));
    ICON_CACHE.lock().insert((ptr, ckey), ri.clone());
    Some(ri)
}

pub fn icon(data: &'static [u8], size: f32, color: Rgba) -> impl IntoElement {
    if let Some(ri) = get_tinted_icon(data, color) {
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
    label: &'static str,
    bg: Rgba,
    border: Rgba,
    fg: Rgba,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| {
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
    label: &'static str,
    bg: Rgba,
    border: Rgba,
    fg: Rgba,
}

impl gpui::Render for SimpleTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(5.0))
            .bg(self.bg)
            .border_1()
            .border_color(self.border)
            .text_xs()
            .text_color(self.fg)
            .child(self.label)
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
        ];
        let fg = Rgba {
            r: 0.9,
            g: 0.94,
            b: 0.98,
            a: 1.0,
        };
        for (name, data) in icons {
            let ri = get_tinted_icon(data, fg).unwrap_or_else(|| panic!("{name} failed to rasterize"));
            let bytes = ri.as_bytes(0).expect("frame bytes");
            let nonzero_alpha = bytes.chunks_exact(4).filter(|p| p[3] > 0).count();
            assert!(
                nonzero_alpha >= 20,
                "{name} rendered too few visible pixels ({nonzero_alpha})"
            );
            // Verify BGRA tint (b >= r because fg.b > fg.r).
            let lit = bytes
                .chunks_exact(4)
                .find(|p| p[3] > 128)
                .expect("lit pixel");
            assert!(lit[0] >= lit[2], "{name} expected BGRA tint order, got {lit:?}");
        }
    }
}
