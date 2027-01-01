use serde::{Deserialize, Serialize};

pub const MIN_ZOOM: f32 = 0.02;
pub const MAX_ZOOM: f32 = 32.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ZoomMode {
    /// Scale down oversized images to fit viewport; keep smaller images at 100%.
    #[default]
    AutoFit,
    /// Always scale image to fit inside the viewport (even small images).
    FitWindow,
    /// Fit image width to viewport width.
    FitWidth,
    /// Fit image height to viewport height.
    FitHeight,
    /// 1:1 actual pixel size.
    ActualSize,
    /// User manually zoomed/panned.
    Manual,
}

impl ZoomMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::AutoFit => crate::i18n::tr("自动适应", "Auto Fit"),
            Self::FitWindow => crate::i18n::tr("适应窗口", "Fit Window"),
            Self::FitWidth => crate::i18n::tr("适应宽度", "Fit Width"),
            Self::FitHeight => crate::i18n::tr("适应高度", "Fit Height"),
            Self::ActualSize => crate::i18n::tr("原始大小", "Actual Size"),
            Self::Manual => crate::i18n::tr("自由缩放", "Manual"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Viewport {
    pub mode: ZoomMode,
    /// Current scale in logical pixels per source display pixel.
    pub scale: f32,
    /// Center offset relative to viewport center, in logical pixels.
    pub pan_x: f32,
    pub pan_y: f32,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            mode: ZoomMode::AutoFit,
            scale: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }
}

impl Viewport {
    /// Computes the effective scale factor and image rect `(x, y, w, h)` in viewport-local logical px.
    /// `orig_w/h` are the true image dimensions; `scale_factor` is window HiDPI scale (so 100% zoom maps
    /// 1 real image pixel to 1 physical device pixel, just like ImageGlass!).
    pub fn compute_rect(
        &self,
        view_w: f32,
        view_h: f32,
        img_w: u32,
        img_h: u32,
        device_scale: f32,
        padding: f32,
    ) -> (f32, f32, f32, f32, f32) {
        if img_w == 0 || img_h == 0 || view_w <= 0.0 || view_h <= 0.0 {
            return (0.0, 0.0, 0.0, 0.0, 1.0);
        }
        let dpr = device_scale.max(0.5);
        // Logical size of the image at true 100% (1 image pixel == 1 device pixel).
        let base_w = img_w as f32 / dpr;
        let base_h = img_h as f32 / dpr;
        let avail_w = (view_w - padding * 2.0).max(16.0);
        let avail_h = (view_h - padding * 2.0).max(16.0);

        let scale = match self.mode {
            ZoomMode::AutoFit => {
                let s = (avail_w / base_w).min(avail_h / base_h).min(1.0);
                s.clamp(MIN_ZOOM, MAX_ZOOM)
            }
            ZoomMode::FitWindow => {
                let s = (avail_w / base_w).min(avail_h / base_h);
                s.clamp(MIN_ZOOM, MAX_ZOOM)
            }
            ZoomMode::FitWidth => (avail_w / base_w).clamp(MIN_ZOOM, MAX_ZOOM),
            ZoomMode::FitHeight => (avail_h / base_h).clamp(MIN_ZOOM, MAX_ZOOM),
            ZoomMode::ActualSize => 1.0,
            ZoomMode::Manual => self.scale.clamp(MIN_ZOOM, MAX_ZOOM),
        };

        let draw_w = base_w * scale;
        let draw_h = base_h * scale;
        let (pan_x, pan_y) = if matches!(self.mode, ZoomMode::AutoFit | ZoomMode::FitWindow) {
            (0.0, 0.0)
        } else {
            (self.pan_x, self.pan_y)
        };

        let x = (view_w - draw_w) * 0.5 + pan_x;
        let y = (view_h - draw_h) * 0.5 + pan_y;
        (x, y, draw_w, draw_h, scale)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn zoom_at(
        &mut self,
        factor: f32,
        cursor_vx: f32,
        cursor_vy: f32,
        view_w: f32,
        view_h: f32,
        img_w: u32,
        img_h: u32,
        device_scale: f32,
        padding: f32,
    ) {
        if !factor.is_finite() || factor <= 0.0 || !cursor_vx.is_finite() || !cursor_vy.is_finite()
        {
            return;
        }
        let (old_x, old_y, old_w, old_h, old_scale) =
            self.compute_rect(view_w, view_h, img_w, img_h, device_scale, padding);
        if old_w <= 0.0 || old_h <= 0.0 || old_scale <= 0.0 {
            return;
        }
        let new_scale = (old_scale * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let actual_factor = new_scale / old_scale;

        // Keep the point under cursor anchored.
        let rel_x = (cursor_vx - old_x) * actual_factor;
        let rel_y = (cursor_vy - old_y) * actual_factor;
        let new_x = cursor_vx - rel_x;
        let new_y = cursor_vy - rel_y;
        let new_w = old_w * actual_factor;
        let new_h = old_h * actual_factor;

        self.mode = ZoomMode::Manual;
        self.scale = new_scale;
        self.pan_x = new_x - (view_w - new_w) * 0.5;
        self.pan_y = new_y - (view_h - new_h) * 0.5;
        self.clamp_pan(view_w, view_h, new_w, new_h);
    }

    pub fn clamp_pan(&mut self, view_w: f32, view_h: f32, draw_w: f32, draw_h: f32) {
        if !self.pan_x.is_finite() {
            self.pan_x = 0.0;
        }
        if !self.pan_y.is_finite() {
            self.pan_y = 0.0;
        }
        let edge_pad = 64.0_f32;
        let max_px = if draw_w > view_w {
            (draw_w - view_w) * 0.5 + edge_pad
        } else {
            ((view_w - draw_w) * 0.5).max((draw_w * 0.25).max(edge_pad))
        };
        let max_py = if draw_h > view_h {
            (draw_h - view_h) * 0.5 + edge_pad
        } else {
            ((view_h - draw_h) * 0.5).max((draw_h * 0.25).max(edge_pad))
        };
        self.pan_x = self.pan_x.clamp(-max_px, max_px);
        self.pan_y = self.pan_y.clamp(-max_py, max_py);
    }

    pub fn reset_to_mode(&mut self, mode: ZoomMode) {
        self.mode = mode;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        if mode == ZoomMode::ActualSize {
            self.scale = 1.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_at_keeps_cursor_anchor_stable() {
        let mut vp = Viewport {
            mode: ZoomMode::Manual,
            scale: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        };
        let (x0, y0, w0, h0, _) = vp.compute_rect(1000.0, 800.0, 500, 400, 1.0, 0.0);
        let cx = 300.0;
        let cy = 260.0;
        let u0 = (cx - x0) / w0;
        let v0 = (cy - y0) / h0;

        vp.zoom_at(2.0, cx, cy, 1000.0, 800.0, 500, 400, 1.0, 0.0);
        let (x1, y1, w1, h1, s1) = vp.compute_rect(1000.0, 800.0, 500, 400, 1.0, 0.0);
        assert!((s1 - 2.0).abs() < 1e-4);
        assert!(((cx - x1) / w1 - u0).abs() < 1e-3);
        assert!(((cy - y1) / h1 - v0).abs() < 1e-3);
    }

    #[test]
    fn autofit_double_click_to_actual_anchors_clicked_point() {
        let mut vp = Viewport::default();
        let (x0, y0, w0, h0, s0) = vp.compute_rect(1000.0, 800.0, 4000, 3000, 1.0, 20.0);
        assert!(s0 < 0.5);
        // Click near top-left quarter of the fitted image.
        let cx = x0 + w0 * 0.25;
        let cy = y0 + h0 * 0.30;
        let u0 = (cx - x0) / w0;
        let v0 = (cy - y0) / h0;

        vp.zoom_at(1.0 / s0, cx, cy, 1000.0, 800.0, 4000, 3000, 1.0, 20.0);
        let (x1, y1, w1, h1, s1) = vp.compute_rect(1000.0, 800.0, 4000, 3000, 1.0, 20.0);
        assert!((s1 - 1.0).abs() < 1e-4);
        assert!(((cx - x1) / w1 - u0).abs() < 1e-3);
        assert!(((cy - y1) / h1 - v0).abs() < 1e-3);
    }
}
