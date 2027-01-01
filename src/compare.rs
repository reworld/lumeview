use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Minimum allowed uniform zoom level in compare mode.
pub const MIN_COMPARE_ZOOM: f32 = 0.2;
/// Maximum allowed uniform zoom level in compare mode.
pub const MAX_COMPARE_ZOOM: f32 = 24.0;

const DEFAULT_FALLBACK_ASPECT: f32 = 16.0 / 9.0;
const MIN_SAFE_ASPECT: f32 = 0.05;
const MAX_SAFE_ASPECT: f32 = 20.0;
const EXHAUSTIVE_PARTITION_LIMIT: usize = 9;
const MAX_DP_ROWS: usize = 24;

/// Layout strategy for arranging multiple selected media items into one canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CompareLayoutMode {
    /// Automatically choose the highest-utilization balanced row/column collage.
    #[default]
    Auto,
    /// Regular equal-slot `cols x rows` grid with each item aspect-fitted inside its slot.
    Grid,
    /// Single horizontal strip where all items share the same height.
    Row,
    /// Single vertical strip where all items share the same width.
    Column,
}

impl CompareLayoutMode {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Grid,
            Self::Grid => Self::Row,
            Self::Row => Self::Column,
            Self::Column => Self::Auto,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => crate::i18n::tr("智能拼接", "Auto Collage"),
            Self::Grid => crate::i18n::tr("规整网格", "Grid"),
            Self::Row => crate::i18n::tr("横排", "Row"),
            Self::Column => crate::i18n::tr("竖排", "Column"),
        }
    }
}

/// Interaction mode for zooming and panning in compare view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CompareViewMode {
    /// Zoom and pan the entire collage as one unified canvas.
    #[default]
    Collage,
    /// Zoom and pan every tile in lockstep around the same normalized coordinates.
    SyncedTile,
    /// Side-by-side interactive curtain wipe comparing items #1 (left) and #2 (right).
    SplitWipe,
    /// Aligned translucent overlay comparing item #1 (base) and item #2 (top).
    Overlay,
}

impl CompareViewMode {
    pub fn next(self) -> Self {
        match self {
            Self::Collage => Self::SyncedTile,
            Self::SyncedTile => Self::SplitWipe,
            Self::SplitWipe => Self::Overlay,
            Self::Overlay => Self::Collage,
        }
    }

    pub fn toggle(self) -> Self {
        self.next()
    }

    pub fn is_ab_mode(self) -> bool {
        matches!(self, Self::SplitWipe | Self::Overlay)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Collage => crate::i18n::tr("整图拼接", "Collage"),
            Self::SyncedTile => crate::i18n::tr("同步视角", "Synced"),
            Self::SplitWipe => crate::i18n::tr("卷帘对比", "Split Wipe"),
            Self::Overlay => crate::i18n::tr("叠图对比", "Overlay"),
        }
    }
}

/// Media dimensions passed to layout calculation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompareItemSize {
    pub width: u32,
    pub height: u32,
}

impl CompareItemSize {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Safe positive aspect ratio (`width / height`), falling back to `16:9` if invalid.
    pub fn aspect_ratio(self) -> f32 {
        safe_aspect_ratio(self.width, self.height)
    }
}

/// Lightweight descriptor for an item participating in a comparison session.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareItemRef {
    pub path: PathBuf,
    pub is_video: bool,
    pub aspect_w: u32,
    pub aspect_h: u32,
}

#[cfg(test)]
impl CompareItemRef {
    pub fn new(path: PathBuf, is_video: bool, aspect_w: u32, aspect_h: u32) -> Self {
        Self {
            path,
            is_video,
            aspect_w,
            aspect_h,
        }
    }

    /// Safe positive aspect ratio (`aspect_w / aspect_h`), falling back to `16:9` if invalid.
    pub fn aspect_ratio(&self) -> f32 {
        safe_aspect_ratio(self.aspect_w, self.aspect_h)
    }

    pub fn item_size(&self) -> CompareItemSize {
        CompareItemSize {
            width: self.aspect_w,
            height: self.aspect_h,
        }
    }
}

/// Ordered, deduplicated batch selection of media paths for comparison.
#[derive(Debug, Clone, Default)]
pub struct CompareSelection {
    items: Vec<PathBuf>,
    set: HashSet<PathBuf>,
}

impl PartialEq for CompareSelection {
    fn eq(&self, other: &Self) -> bool {
        self.items == other.items
    }
}

impl Eq for CompareSelection {}

impl CompareSelection {
    pub fn new() -> Self {
        Self::default()
    }

    /// Toggles membership of `path`. Returns `true` if `path` is now selected.
    #[cfg(test)]
    pub fn toggle(&mut self, path: PathBuf) -> bool {
        if self.set.contains(&path) {
            self.remove(&path);
            false
        } else {
            self.set.insert(path.clone());
            self.items.push(path);
            true
        }
    }

    /// Adds `path` at the end if not already present. Returns `true` if newly added.
    pub fn add(&mut self, path: PathBuf) -> bool {
        if self.set.insert(path.clone()) {
            self.items.push(path);
            true
        } else {
            false
        }
    }

    /// Adds multiple paths in order, skipping duplicates. Returns the count newly added.
    #[cfg(test)]
    pub fn add_many<I>(&mut self, paths: I) -> usize
    where
        I: IntoIterator<Item = PathBuf>,
    {
        let mut added = 0usize;
        for path in paths {
            if self.add(path) {
                added += 1;
            }
        }
        added
    }

    /// Selects the inclusive range between `anchor` and `target` within `entries` order.
    ///
    /// Existing selection order is preserved; missing items in the range are appended.
    /// If only `target` exists in `entries`, `target` alone is added.
    /// Returns the number of newly added paths.
    #[cfg(test)]
    pub fn range_select<I, P>(&mut self, entries: I, anchor: &Path, target: &Path) -> usize
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        let entry_paths: Vec<PathBuf> = entries
            .into_iter()
            .map(|p| p.as_ref().to_path_buf())
            .collect();

        let anchor_idx = entry_paths.iter().position(|p| p.as_path() == anchor);
        let target_idx = entry_paths.iter().position(|p| p.as_path() == target);

        let Some(t_idx) = target_idx else {
            return 0;
        };

        let (start, end) = match anchor_idx {
            Some(a_idx) if a_idx <= t_idx => (a_idx, t_idx),
            Some(a_idx) => (t_idx, a_idx),
            None => (t_idx, t_idx),
        };

        let mut added = 0usize;
        for path in &entry_paths[start..=end] {
            if self.add(path.clone()) {
                added += 1;
            }
        }
        added
    }

    /// Removes `path` while keeping the relative order of remaining items.
    pub fn remove(&mut self, path: &Path) -> bool {
        if !self.set.remove(path) {
            return false;
        }
        if let Some(pos) = self.items.iter().position(|p| p.as_path() == path) {
            self.items.remove(pos);
        }
        true
    }

    /// Moves the item at index `from` to index `to`. Returns `false` if out of bounds or unchanged.
    pub fn move_item(&mut self, from: usize, to: usize) -> bool {
        if from >= self.items.len() || to >= self.items.len() || from == to {
            return false;
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);
        true
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.set.clear();
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.set.contains(path)
    }

    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.items.iter().position(|p| p.as_path() == path)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn paths(&self) -> &[PathBuf] {
        &self.items
    }
}

/// Positioned media rectangle in the unscaled base collage coordinate space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompareCellRect {
    pub index: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Computed layout result in base container coordinates `[0, canvas_w] x [0, canvas_h]`.
#[derive(Debug, Clone, PartialEq)]
pub struct CompareLayout {
    pub canvas_w: f32,
    pub canvas_h: f32,
    pub cells: Vec<CompareCellRect>,
    pub rows: usize,
    /// Actual media area divided by container area, clamped to `0.0..=1.0`.
    pub utilization: f32,
}

/// Slot and base fitted media bounds for `CompareViewMode::SyncedTile`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompareSyncedTileRect {
    pub index: usize,
    /// Outer clipping rectangle `(x, y, w, h)` for the tile.
    pub slot_rect: (f32, f32, f32, f32),
    /// Aspect-fitted media rectangle `(x, y, w, h)` inside `slot_rect` at `zoom = 1.0`.
    pub media_rect: (f32, f32, f32, f32),
}

/// Unified zoom and pan state for compare views.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompareViewport {
    /// Uniform scale (`1.0` = collage fits container, clamped to `0.2..=24.0`).
    pub zoom: f32,
    /// Pan offset: logical px relative to center in `Collage` mode, or normalized fraction in `SyncedTile`.
    pub pan_x: f32,
    pub pan_y: f32,
}

impl Default for CompareViewport {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }
}

impl CompareViewport {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Zooms uniformly by `factor` while keeping `(cursor_x, cursor_y)` anchored.
    #[allow(clippy::too_many_arguments)]
    pub fn zoom_at(
        &mut self,
        factor: f32,
        cursor_x: f32,
        cursor_y: f32,
        view_w: f32,
        view_h: f32,
        layout_w: f32,
        layout_h: f32,
    ) {
        if !valid_positive(view_w)
            || !valid_positive(view_h)
            || !valid_positive(layout_w)
            || !valid_positive(layout_h)
            || !valid_positive(factor)
            || !cursor_x.is_finite()
            || !cursor_y.is_finite()
        {
            return;
        }
        let fit_scale = (view_w / layout_w).min(view_h / layout_h);
        let old_zoom = self.zoom.clamp(MIN_COMPARE_ZOOM, MAX_COMPARE_ZOOM);
        let new_zoom = (old_zoom * factor).clamp(MIN_COMPARE_ZOOM, MAX_COMPARE_ZOOM);
        let actual_factor = new_zoom / old_zoom;

        let old_w = layout_w * fit_scale * old_zoom;
        let old_h = layout_h * fit_scale * old_zoom;
        let old_ox = (view_w - old_w) * 0.5 + self.pan_x;
        let old_oy = (view_h - old_h) * 0.5 + self.pan_y;

        let new_w = old_w * actual_factor;
        let new_h = old_h * actual_factor;
        let new_ox = cursor_x - (cursor_x - old_ox) * actual_factor;
        let new_oy = cursor_y - (cursor_y - old_oy) * actual_factor;

        self.zoom = new_zoom;
        self.pan_x = new_ox - (view_w - new_w) * 0.5;
        self.pan_y = new_oy - (view_h - new_h) * 0.5;
        self.clamp_pan(view_w, view_h, layout_w, layout_h);
    }

    /// Pans the collage by `(dx, dy)` logical pixels with safe boundary clamping.
    pub fn pan_by(
        &mut self,
        dx: f32,
        dy: f32,
        view_w: f32,
        view_h: f32,
        layout_w: f32,
        layout_h: f32,
    ) {
        if dx.is_finite() {
            self.pan_x += dx;
        }
        if dy.is_finite() {
            self.pan_y += dy;
        }
        self.clamp_pan(view_w, view_h, layout_w, layout_h);
    }

    /// Steps pan along `(dx_sign, dy_sign)` by `step_px` logical pixels (for Arrow/WASD controls).
    ///
    /// Positive `dx_sign` shifts content right; positive `dy_sign` shifts content down.
    /// Zero leaves that axis unchanged.
    #[allow(clippy::too_many_arguments)]
    pub fn pan_step_dir(
        &mut self,
        dx_sign: f32,
        dy_sign: f32,
        step_px: f32,
        view_w: f32,
        view_h: f32,
        layout_w: f32,
        layout_h: f32,
    ) {
        if !step_px.is_finite() {
            return;
        }
        let dx = if dx_sign.is_finite() {
            dx_sign * step_px
        } else {
            0.0
        };
        let dy = if dy_sign.is_finite() {
            dy_sign * step_px
        } else {
            0.0
        };
        self.pan_by(dx, dy, view_w, view_h, layout_w, layout_h);
    }

    /// Clamps `pan_x` / `pan_y` so the collage cannot be dragged completely off-screen.
    pub fn clamp_pan(&mut self, view_w: f32, view_h: f32, layout_w: f32, layout_h: f32) {
        if !valid_positive(view_w)
            || !valid_positive(view_h)
            || !valid_positive(layout_w)
            || !valid_positive(layout_h)
        {
            self.pan_x = 0.0;
            self.pan_y = 0.0;
            return;
        }
        let fit_scale = (view_w / layout_w).min(view_h / layout_h);
        let zoom = self.zoom.clamp(MIN_COMPARE_ZOOM, MAX_COMPARE_ZOOM);
        let draw_w = layout_w * fit_scale * zoom;
        let draw_h = layout_h * fit_scale * zoom;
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

        self.pan_x = if self.pan_x.is_finite() {
            self.pan_x.clamp(-max_px, max_px)
        } else {
            0.0
        };
        self.pan_y = if self.pan_y.is_finite() {
            self.pan_y.clamp(-max_py, max_py)
        } else {
            0.0
        };
    }

    /// Projects a base `CompareCellRect` into viewport coordinates `(x, y, w, h)`.
    pub fn transform_rect(
        &self,
        cell: &CompareCellRect,
        view_w: f32,
        view_h: f32,
        layout_w: f32,
        layout_h: f32,
    ) -> (f32, f32, f32, f32) {
        if !valid_positive(view_w)
            || !valid_positive(view_h)
            || !valid_positive(layout_w)
            || !valid_positive(layout_h)
        {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let fit_scale = (view_w / layout_w).min(view_h / layout_h);
        let zoom = self.zoom.clamp(MIN_COMPARE_ZOOM, MAX_COMPARE_ZOOM);
        let total_scale = fit_scale * zoom;
        let origin_x = (view_w - layout_w * total_scale) * 0.5 + self.pan_x;
        let origin_y = (view_h - layout_h * total_scale) * 0.5 + self.pan_y;
        (
            origin_x + cell.x * total_scale,
            origin_y + cell.y * total_scale,
            cell.w * total_scale,
            cell.h * total_scale,
        )
    }
}

/// Computes the media rectangle `(x, y, w, h)` inside `slot = (sx, sy, sw, sh)` for `SyncedTile`.
///
/// Each item is first aspect-fitted inside `slot` (`zoom = 1.0`), then scaled by `zoom`
/// and shifted by normalized coordinates `(norm_pan_x, norm_pan_y)` relative to the zoomed
/// media dimensions so matching regions stay aligned across different resolutions and slot sizes.
pub fn compute_synced_image_rect(
    slot: (f32, f32, f32, f32),
    img_w: u32,
    img_h: u32,
    zoom: f32,
    norm_pan_x: f32,
    norm_pan_y: f32,
) -> (f32, f32, f32, f32) {
    let (sx, sy, sw, sh) = slot;
    if !valid_positive(sw) || !valid_positive(sh) {
        return (sx, sy, 0.0, 0.0);
    }
    let ar = safe_aspect_ratio(img_w, img_h) as f64;
    let (_, _, base_w, base_h) = fit_aspect_in_rect(sx as f64, sy as f64, sw as f64, sh as f64, ar);
    let z = if zoom.is_finite() {
        zoom.clamp(MIN_COMPARE_ZOOM, MAX_COMPARE_ZOOM) as f64
    } else {
        1.0
    };
    let npx = if norm_pan_x.is_finite() {
        norm_pan_x.clamp(-0.5, 0.5) as f64
    } else {
        0.0
    };
    let npy = if norm_pan_y.is_finite() {
        norm_pan_y.clamp(-0.5, 0.5) as f64
    } else {
        0.0
    };
    let draw_w = base_w * z;
    let draw_h = base_h * z;
    let draw_x = sx as f64 + (sw as f64 - draw_w) * 0.5 + npx * draw_w;
    let draw_y = sy as f64 + (sh as f64 - draw_h) * 0.5 + npy * draw_h;
    (draw_x as f32, draw_y as f32, draw_w as f32, draw_h as f32)
}

/// Computes a non-overlapping, aspect-preserving collage layout inside `[0, container_w] x [0, container_h]`.
pub fn compute_compare_layout(
    items: &[CompareItemSize],
    container_w: f32,
    container_h: f32,
    gap: f32,
    mode: CompareLayoutMode,
) -> CompareLayout {
    let cw = if container_w.is_finite() && container_w > 0.0 {
        container_w
    } else {
        0.0
    };
    let ch = if container_h.is_finite() && container_h > 0.0 {
        container_h
    } else {
        0.0
    };
    if items.is_empty() || cw <= 0.0 || ch <= 0.0 {
        return CompareLayout {
            canvas_w: cw,
            canvas_h: ch,
            cells: Vec::new(),
            rows: 0,
            utilization: 0.0,
        };
    }

    let safe_gap = if gap.is_finite() && gap > 0.0 {
        gap as f64
    } else {
        0.0
    };
    let cw64 = cw as f64;
    let ch64 = ch as f64;

    let indexed: Vec<(usize, f64)> = items
        .iter()
        .enumerate()
        .map(|(i, s)| (i, s.aspect_ratio() as f64))
        .collect();

    if indexed.len() == 1 {
        let (x, y, w, h) = fit_aspect_in_rect(0.0, 0.0, cw64, ch64, indexed[0].1);
        let cell = clamp_cell(
            CompareCellRect {
                index: 0,
                x: x as f32,
                y: y as f32,
                w: w as f32,
                h: h as f32,
            },
            cw,
            ch,
        );
        let util = compute_utilization(&[cell], cw, ch);
        return CompareLayout {
            canvas_w: cw,
            canvas_h: ch,
            cells: vec![cell],
            rows: 1,
            utilization: util,
        };
    }

    let candidate = match mode {
        CompareLayoutMode::Row => {
            let range = 0..indexed.len();
            eval_justified_rows(
                &indexed,
                std::slice::from_ref(&range),
                cw64,
                ch64,
                safe_gap,
                true,
                true,
            )
        }
        CompareLayoutMode::Column => {
            let range = 0..indexed.len();
            eval_justified_cols(
                &indexed,
                std::slice::from_ref(&range),
                cw64,
                ch64,
                safe_gap,
                true,
                true,
            )
        }
        CompareLayoutMode::Grid => best_grid_candidate(&indexed, cw64, ch64, safe_gap, false),
        CompareLayoutMode::Auto => best_auto_candidate(&indexed, cw64, ch64, safe_gap),
    };

    let Some(mut cand) = candidate else {
        return CompareLayout {
            canvas_w: cw,
            canvas_h: ch,
            cells: Vec::new(),
            rows: 0,
            utilization: 0.0,
        };
    };

    // Normalize cell bounds into [0, cw] x [0, ch] and enforce zero float-drift overlap.
    enforce_row_col_non_overlap(&mut cand.cells, cw, ch);
    cand.cells.sort_by_key(|c| c.index);
    let util = compute_utilization(&cand.cells, cw, ch);

    CompareLayout {
        canvas_w: cw,
        canvas_h: ch,
        cells: cand.cells,
        rows: cand.rows,
        utilization: util,
    }
}

/// Computes outer clipping slots and base fitted media rectangles for `CompareViewMode::SyncedTile`.
pub fn compute_synced_tile_rects(
    items: &[CompareItemSize],
    container_w: f32,
    container_h: f32,
    gap: f32,
    mode: CompareLayoutMode,
) -> Vec<CompareSyncedTileRect> {
    let cw = if container_w.is_finite() && container_w > 0.0 {
        container_w
    } else {
        0.0
    };
    let ch = if container_h.is_finite() && container_h > 0.0 {
        container_h
    } else {
        0.0
    };
    if items.is_empty() || cw <= 0.0 || ch <= 0.0 {
        return Vec::new();
    }

    let safe_gap = if gap.is_finite() && gap > 0.0 {
        gap as f64
    } else {
        0.0
    };

    if mode == CompareLayoutMode::Grid {
        let indexed: Vec<(usize, f64)> = items
            .iter()
            .enumerate()
            .map(|(i, s)| (i, s.aspect_ratio() as f64))
            .collect();
        if let Some(cand) = best_grid_candidate(&indexed, cw as f64, ch as f64, safe_gap, true) {
            let mut tiles = cand.tiles;
            tiles.sort_by_key(|t| t.index);
            return tiles;
        }
        return Vec::new();
    }

    let layout = compute_compare_layout(items, cw, ch, gap, mode);
    let mut tiles: Vec<CompareSyncedTileRect> = layout
        .cells
        .into_iter()
        .map(|cell| {
            let ar = items[cell.index].aspect_ratio() as f64;
            let (mx, my, mw, mh) = fit_aspect_in_rect(
                cell.x as f64,
                cell.y as f64,
                cell.w as f64,
                cell.h as f64,
                ar,
            );
            let slot = (cell.x, cell.y, cell.w, cell.h);
            let media = (
                mx.clamp(cell.x as f64, (cell.x + cell.w) as f64) as f32,
                my.clamp(cell.y as f64, (cell.y + cell.h) as f64) as f32,
                mw.max(0.0).min(cell.w as f64) as f32,
                mh.max(0.0).min(cell.h as f64) as f32,
            );
            CompareSyncedTileRect {
                index: cell.index,
                slot_rect: slot,
                media_rect: media,
            }
        })
        .collect();
    tiles.sort_by_key(|t| t.index);
    tiles
}

/// Recommends a per-stream decode max dimension so multi-video comparisons stay smooth.
pub fn recommended_video_max_dim(video_count: usize) -> u32 {
    match video_count {
        0 | 1 => 1920,
        2 => 1280,
        3 | 4 => 960,
        _ => 640,
    }
}

/// Formats `(pos_secs, total_secs)` as `"MM:SS.t / MM:SS.t"` (or `"H:MM:SS.t"` when >= 1h).
pub fn format_compare_time(pos_secs: f64, total_secs: f64) -> String {
    format!(
        "{} / {}",
        format_single_time(pos_secs),
        format_single_time(total_secs)
    )
}

fn format_single_time(secs: f64) -> String {
    let clamped = if secs.is_finite() && secs > 0.0 {
        secs
    } else {
        0.0
    };
    let total_tenths = (clamped * 10.0).round() as u64;
    let tenths = total_tenths % 10;
    let total_whole = total_tenths / 10;
    let seconds = total_whole % 60;
    let minutes = (total_whole / 60) % 60;
    let hours = total_whole / 3600;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}.{tenths}")
    } else {
        format!("{minutes:02}:{seconds:02}.{tenths}")
    }
}

fn valid_positive(v: f32) -> bool {
    v.is_finite() && v > 0.0
}

fn safe_aspect_ratio(width: u32, height: u32) -> f32 {
    if width == 0 || height == 0 {
        return DEFAULT_FALLBACK_ASPECT;
    }
    let ratio = width as f32 / height as f32;
    if ratio.is_finite() && ratio > 0.0 {
        ratio.clamp(MIN_SAFE_ASPECT, MAX_SAFE_ASPECT)
    } else {
        DEFAULT_FALLBACK_ASPECT
    }
}

fn fit_aspect_in_rect(x: f64, y: f64, w: f64, h: f64, ar: f64) -> (f64, f64, f64, f64) {
    if w <= 0.0 || h <= 0.0 || !ar.is_finite() || ar <= 0.0 {
        return (x, y, 0.0, 0.0);
    }
    let (draw_w, draw_h) = if w / h > ar { (h * ar, h) } else { (w, w / ar) };
    let draw_x = x + (w - draw_w) * 0.5;
    let draw_y = y + (h - draw_h) * 0.5;
    (draw_x, draw_y, draw_w, draw_h)
}

#[derive(Clone)]
struct LayoutCandidate {
    cells: Vec<CompareCellRect>,
    tiles: Vec<CompareSyncedTileRect>,
    rows: usize,
    score: f64,
}

fn consider_candidate(best: &mut Option<LayoutCandidate>, cand: Option<LayoutCandidate>) {
    if let Some(c) = cand
        && best.as_ref().is_none_or(|b| c.score > b.score)
    {
        *best = Some(c);
    }
}

fn best_auto_candidate(
    indexed: &[(usize, f64)],
    cw: f64,
    ch: f64,
    gap: f64,
) -> Option<LayoutCandidate> {
    let n = indexed.len();
    let mut best: Option<LayoutCandidate> = None;

    // Always include regular grid as a baseline candidate.
    consider_candidate(&mut best, best_grid_candidate(indexed, cw, ch, gap, false));

    // Try original order plus aspect-sorted orderings (deduplicated) so mixed portrait/landscape
    // batches pack naturally without extreme size imbalance.
    let mut orderings: Vec<(Vec<(usize, f64)>, bool)> = Vec::with_capacity(3);
    orderings.push((indexed.to_vec(), true));

    let mut desc = indexed.to_vec();
    desc.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    if !same_order(&desc, indexed) {
        orderings.push((desc, false));
    }

    let mut asc = indexed.to_vec();
    asc.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    if !same_order(&asc, indexed) && orderings.iter().all(|(o, _)| !same_order(o, &asc)) {
        orderings.push((asc, false));
    }

    let container_ar = cw / ch;

    for (ord, preserves_order) in &orderings {
        if n <= EXHAUSTIVE_PARTITION_LIMIT {
            let mut cur = Vec::with_capacity(n);
            eval_all_partitions(ord, 0, &mut cur, cw, ch, gap, *preserves_order, &mut best);
        } else {
            let ar_slice: Vec<f64> = ord.iter().map(|&(_, ar)| ar).collect();
            let inv_slice: Vec<f64> = ord.iter().map(|&(_, ar)| 1.0 / ar).collect();

            // Row-justified candidates via DP + greedy target sweep.
            let max_r = n.min(MAX_DP_ROWS);
            for r in 1..=max_r {
                let ranges = linear_partition_ranges(&ar_slice, r);
                consider_candidate(
                    &mut best,
                    eval_justified_rows(ord, &ranges, cw, ch, gap, *preserves_order, false),
                );

                let inv_ranges = linear_partition_ranges(&inv_slice, r);
                consider_candidate(
                    &mut best,
                    eval_justified_cols(ord, &inv_ranges, cw, ch, gap, *preserves_order, false),
                );
            }

            // Additional greedy justified breaks tuned around container aspect ratio.
            let total_ar: f64 = ar_slice.iter().sum();
            let ideal_row_ar = (total_ar * container_ar).sqrt().max(0.25);
            for &mult in &[0.65, 0.85, 1.0, 1.2, 1.45] {
                let ranges = greedy_partition_ranges(&ar_slice, ideal_row_ar * mult);
                consider_candidate(
                    &mut best,
                    eval_justified_rows(ord, &ranges, cw, ch, gap, *preserves_order, false),
                );
            }

            let total_inv: f64 = inv_slice.iter().sum();
            let ideal_col_ar = (total_inv / container_ar).sqrt().max(0.25);
            for &mult in &[0.65, 0.85, 1.0, 1.2, 1.45] {
                let ranges = greedy_partition_ranges(&inv_slice, ideal_col_ar * mult);
                consider_candidate(
                    &mut best,
                    eval_justified_cols(ord, &ranges, cw, ch, gap, *preserves_order, false),
                );
            }
        }
    }

    best
}

#[allow(clippy::too_many_arguments)]
fn eval_all_partitions(
    ord: &[(usize, f64)],
    start: usize,
    cur: &mut Vec<std::ops::Range<usize>>,
    cw: f64,
    ch: f64,
    gap: f64,
    preserves_order: bool,
    best: &mut Option<LayoutCandidate>,
) {
    if start == ord.len() {
        if let Some(c) = eval_justified_rows(ord, cur, cw, ch, gap, preserves_order, false)
            && best.as_ref().is_none_or(|b| c.score > b.score)
        {
            *best = Some(c);
        }
        if let Some(c) = eval_justified_cols(ord, cur, cw, ch, gap, preserves_order, false)
            && best.as_ref().is_none_or(|b| c.score > b.score)
        {
            *best = Some(c);
        }
        return;
    }

    for end in (start + 1)..=ord.len() {
        cur.push(start..end);
        eval_all_partitions(ord, end, cur, cw, ch, gap, preserves_order, best);
        cur.pop();
    }
}

fn same_order(a: &[(usize, f64)], b: &[(usize, f64)]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.0 == y.0)
}

/// DP partition into `num_groups` contiguous non-empty ranges minimizing sum of squared deviations
/// from the mean group weight.
fn linear_partition_ranges(weights: &[f64], num_groups: usize) -> Vec<std::ops::Range<usize>> {
    let n = weights.len();
    let k = num_groups.clamp(1, n);
    if k == 1 {
        return std::iter::once(0..n).collect();
    }
    if k == n {
        return (0..n).map(|i| i..i + 1).collect();
    }

    let mut prefix = vec![0.0_f64; n + 1];
    for i in 0..n {
        prefix[i + 1] = prefix[i] + weights[i];
    }
    let target = prefix[n] / k as f64;

    let mut dp = vec![vec![f64::INFINITY; n + 1]; k + 1];
    let mut split = vec![vec![0usize; n + 1]; k + 1];

    for i in 1..=n {
        let diff = prefix[i] - target;
        dp[1][i] = diff * diff;
    }

    for g in 2..=k {
        for i in g..=n {
            for j in (g - 1)..i {
                let seg = prefix[i] - prefix[j];
                let diff = seg - target;
                let cost = dp[g - 1][j] + diff * diff;
                if cost < dp[g][i] {
                    dp[g][i] = cost;
                    split[g][i] = j;
                }
            }
        }
    }

    let mut ranges = Vec::with_capacity(k);
    let mut end = n;
    for g in (1..=k).rev() {
        let start = if g == 1 { 0 } else { split[g][end] };
        ranges.push(start..end);
        end = start;
    }
    ranges.reverse();
    ranges
}

fn greedy_partition_ranges(weights: &[f64], target: f64) -> Vec<std::ops::Range<usize>> {
    let n = weights.len();
    if n == 0 {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut start = 0usize;
    let mut sum = 0.0_f64;

    for (i, &w) in weights.iter().enumerate() {
        if i == start {
            sum = w;
            continue;
        }
        let cur_err = (sum - target).abs();
        let next_err = (sum + w - target).abs();
        if next_err > cur_err && sum > 0.0 {
            ranges.push(start..i);
            start = i;
            sum = w;
        } else {
            sum += w;
        }
    }
    ranges.push(start..n);
    ranges
}

fn eval_justified_rows(
    ord: &[(usize, f64)],
    ranges: &[std::ops::Range<usize>],
    cw: f64,
    ch: f64,
    gap: f64,
    preserves_order: bool,
    allow_zero_gap_fallback: bool,
) -> Option<LayoutCandidate> {
    let r_count = ranges.len();
    if r_count == 0 {
        return None;
    }
    let max_k = ranges.iter().map(|r| r.len()).max().unwrap_or(0);
    if max_k == 0 {
        return None;
    }

    let eff_gap = resolve_row_gap(ord, ranges, cw, ch, gap, allow_zero_gap_fallback)?;

    let mut inv_a_sum = 0.0_f64;
    let mut gap_h_weighted = 0.0_f64;
    for range in ranges {
        let a_r: f64 = ord[range.clone()].iter().map(|&(_, ar)| ar).sum();
        if a_r <= 0.0 {
            return None;
        }
        inv_a_sum += 1.0 / a_r;
        gap_h_weighted += ((range.len().saturating_sub(1)) as f64 * eff_gap) / a_r;
    }
    let gap_v = (r_count.saturating_sub(1)) as f64 * eff_gap;
    let w_from_h = (ch - gap_v + gap_h_weighted) / inv_a_sum;
    let total_w = cw.min(w_from_h);
    if !total_w.is_finite() || total_w <= 0.0 {
        return None;
    }

    let mut row_heights = Vec::with_capacity(r_count);
    let mut total_h = gap_v;
    for range in ranges {
        let a_r: f64 = ord[range.clone()].iter().map(|&(_, ar)| ar).sum();
        let avail_w = total_w - (range.len().saturating_sub(1)) as f64 * eff_gap;
        if avail_w <= 0.0 {
            return None;
        }
        let h_r = avail_w / a_r;
        if !h_r.is_finite() || h_r <= 0.0 {
            return None;
        }
        row_heights.push(h_r);
        total_h += h_r;
    }

    if total_h > ch + 1e-3 {
        let scale = ((ch - gap_v).max(0.0) / (total_h - gap_v).max(1e-9)).min(1.0);
        for h_r in &mut row_heights {
            *h_r *= scale;
        }
        total_h = gap_v + row_heights.iter().sum::<f64>();
    }

    // Recompute actual max row width after any height clamp for accurate centering.
    let actual_w = ranges
        .iter()
        .zip(row_heights.iter())
        .map(|(range, &h_r)| {
            let a_r: f64 = ord[range.clone()].iter().map(|&(_, ar)| ar).sum();
            h_r * a_r + (range.len().saturating_sub(1)) as f64 * eff_gap
        })
        .fold(0.0_f64, f64::max);

    let ox = ((cw - actual_w) * 0.5).max(0.0);
    let oy = ((ch - total_h) * 0.5).max(0.0);

    let mut cells = Vec::with_capacity(ord.len());
    let mut cursor_y = oy;
    for (range, &h_r) in ranges.iter().zip(row_heights.iter()) {
        let a_r: f64 = ord[range.clone()].iter().map(|&(_, ar)| ar).sum();
        let row_w = h_r * a_r + (range.len().saturating_sub(1)) as f64 * eff_gap;
        let mut cursor_x = ox + ((actual_w - row_w) * 0.5).max(0.0);
        for &(orig_idx, ar) in &ord[range.clone()] {
            let w_i = h_r * ar;
            cells.push(clamp_cell(
                CompareCellRect {
                    index: orig_idx,
                    x: cursor_x as f32,
                    y: cursor_y as f32,
                    w: w_i as f32,
                    h: h_r as f32,
                },
                cw as f32,
                ch as f32,
            ));
            cursor_x += w_i + eff_gap;
        }
        cursor_y += h_r + eff_gap;
    }

    let score = score_cells(&cells, cw, ch, preserves_order);
    Some(LayoutCandidate {
        cells,
        tiles: Vec::new(),
        rows: r_count,
        score,
    })
}

fn eval_justified_cols(
    ord: &[(usize, f64)],
    ranges: &[std::ops::Range<usize>],
    cw: f64,
    ch: f64,
    gap: f64,
    preserves_order: bool,
    allow_zero_gap_fallback: bool,
) -> Option<LayoutCandidate> {
    let transposed: Vec<(usize, f64)> = ord.iter().map(|&(idx, ar)| (idx, 1.0 / ar)).collect();
    let mut cand = eval_justified_rows(
        &transposed,
        ranges,
        ch,
        cw,
        gap,
        preserves_order,
        allow_zero_gap_fallback,
    )?;
    for cell in &mut cand.cells {
        std::mem::swap(&mut cell.x, &mut cell.y);
        std::mem::swap(&mut cell.w, &mut cell.h);
    }
    cand.rows = ranges.iter().map(|r| r.len()).max().unwrap_or(1);
    cand.score = score_cells(&cand.cells, cw, ch, preserves_order);
    Some(cand)
}

fn resolve_row_gap(
    ord: &[(usize, f64)],
    ranges: &[std::ops::Range<usize>],
    cw: f64,
    ch: f64,
    requested_gap: f64,
    allow_zero_fallback: bool,
) -> Option<f64> {
    let gap_fits = |g: f64| -> bool {
        let mut inv_a_sum = 0.0_f64;
        let mut gap_h_weighted = 0.0_f64;
        for range in ranges {
            let a_r: f64 = ord[range.clone()].iter().map(|&(_, ar)| ar).sum();
            if a_r <= 0.0 {
                return false;
            }
            inv_a_sum += 1.0 / a_r;
            gap_h_weighted += ((range.len().saturating_sub(1)) as f64 * g) / a_r;
        }
        let gap_v = (ranges.len().saturating_sub(1)) as f64 * g;
        if gap_v >= ch {
            return false;
        }
        let total_w = cw.min((ch - gap_v + gap_h_weighted) / inv_a_sum);
        if !total_w.is_finite() || total_w <= 0.0 {
            return false;
        }
        let tol = if g > 0.0 {
            (cw.min(ch) * 1e-6).min(1e-6)
        } else {
            0.0
        };
        ranges
            .iter()
            .all(|range| total_w > (range.len().saturating_sub(1)) as f64 * g + tol)
    };

    if requested_gap <= 0.0 || gap_fits(requested_gap) {
        return Some(requested_gap.max(0.0));
    }

    if !allow_zero_fallback && !gap_fits(0.0) {
        return None;
    }

    let mut lo = 0.0_f64;
    let mut hi = requested_gap;
    for _ in 0..16 {
        let mid = (lo + hi) * 0.5;
        if gap_fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(lo)
}

fn best_grid_candidate(
    indexed: &[(usize, f64)],
    cw: f64,
    ch: f64,
    gap: f64,
    with_tiles: bool,
) -> Option<LayoutCandidate> {
    let n = indexed.len();
    if n == 0 {
        return None;
    }

    let sqrt_n = (n as f64).sqrt();
    let mut best: Option<(f64, LayoutCandidate)> = None;

    for cols in 1..=n {
        let rows = n.div_ceil(cols);
        // Skip grids that leave an entire trailing row empty.
        if (rows - 1) * cols >= n {
            continue;
        }

        let max_gx = if cols > 1 {
            (cw / (cols - 1) as f64 - 1e-3).max(0.0)
        } else {
            gap
        };
        let max_gy = if rows > 1 {
            (ch / (rows - 1) as f64 - 1e-3).max(0.0)
        } else {
            gap
        };
        let eff_gap = gap.min(max_gx).min(max_gy).max(0.0);

        let slot_w = (cw - (cols - 1) as f64 * eff_gap) / cols as f64;
        let slot_h = (ch - (rows - 1) as f64 * eff_gap) / rows as f64;
        if slot_w <= 0.0 || slot_h <= 0.0 {
            continue;
        }

        let mut cells = Vec::with_capacity(n);
        let mut tiles = if with_tiles {
            Vec::with_capacity(n)
        } else {
            Vec::new()
        };

        for (pos, &(orig_idx, ar)) in indexed.iter().enumerate() {
            let r = pos / cols;
            let c = pos % cols;
            let sx = c as f64 * (slot_w + eff_gap);
            let sy = r as f64 * (slot_h + eff_gap);
            let (mx, my, mw, mh) = fit_aspect_in_rect(sx, sy, slot_w, slot_h, ar);

            let cell = clamp_cell(
                CompareCellRect {
                    index: orig_idx,
                    x: mx as f32,
                    y: my as f32,
                    w: mw as f32,
                    h: mh as f32,
                },
                cw as f32,
                ch as f32,
            );
            cells.push(cell);

            if with_tiles {
                let s_rect = (
                    sx.clamp(0.0, cw) as f32,
                    sy.clamp(0.0, ch) as f32,
                    slot_w.max(0.0).min(cw - sx.max(0.0)) as f32,
                    slot_h.max(0.0).min(ch - sy.max(0.0)) as f32,
                );
                tiles.push(CompareSyncedTileRect {
                    index: orig_idx,
                    slot_rect: s_rect,
                    media_rect: (cell.x, cell.y, cell.w, cell.h),
                });
            }
        }

        let util = compute_utilization(&cells, cw as f32, ch as f32) as f64;
        let square_tie = -0.002 * (cols as f64 - sqrt_n).abs();
        let grid_rank = util + square_tie;
        let score = score_cells(&cells, cw, ch, true);

        if best.as_ref().is_none_or(|(br, _)| grid_rank > *br) {
            best = Some((
                grid_rank,
                LayoutCandidate {
                    cells,
                    tiles,
                    rows,
                    score,
                },
            ));
        }
    }

    best.map(|(_, c)| c)
}

fn score_cells(cells: &[CompareCellRect], cw: f64, ch: f64, preserves_order: bool) -> f64 {
    let container_area = cw * ch;
    if cells.is_empty() || container_area <= 0.0 {
        return 0.0;
    }

    let mut total_area = 0.0_f64;
    let mut min_area = f64::INFINITY;
    for cell in cells {
        let a = cell.w.max(0.0) as f64 * cell.h.max(0.0) as f64;
        total_area += a;
        if a < min_area {
            min_area = a;
        }
    }
    let utilization = (total_area / container_area).clamp(0.0, 1.0);
    let avg_area = total_area / cells.len() as f64;
    let min_rel = if avg_area > 0.0 {
        (min_area / avg_area).clamp(0.0, 1.0)
    } else {
        0.0
    };

    // Favor high space utilization while avoiding layouts that shrink any item to a tiny stamp.
    let imbalance_penalty = if min_rel < 0.45 {
        let deficit = 0.45 - min_rel;
        0.28 * deficit
            + if min_rel < 0.20 {
                0.35 * (0.20 - min_rel)
            } else {
                0.0
            }
    } else {
        0.0
    };

    let order_bonus = if preserves_order { 0.015 } else { 0.0 };
    utilization - imbalance_penalty + order_bonus
}

fn clamp_cell(cell: CompareCellRect, cw: f32, ch: f32) -> CompareCellRect {
    let x = cell.x.clamp(0.0, cw);
    let y = cell.y.clamp(0.0, ch);
    let w = cell.w.max(0.0).min((cw - x).max(0.0));
    let h = cell.h.max(0.0).min((ch - y).max(0.0));
    CompareCellRect {
        index: cell.index,
        x,
        y,
        w,
        h,
    }
}

/// Ensures floating-point rounding never causes adjacent cells to overlap by a fraction of a pixel.
fn enforce_row_col_non_overlap(cells: &mut [CompareCellRect], cw: f32, ch: f32) {
    for cell in cells.iter_mut() {
        *cell = clamp_cell(*cell, cw, ch);
    }
    let len = cells.len();
    for i in 0..len {
        for j in (i + 1)..len {
            let a = cells[i];
            let b = cells[j];
            let ox = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
            let oy = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
            if ox > 0.0 && oy > 0.0 {
                if ox <= oy {
                    if a.x <= b.x {
                        cells[i].w = (b.x - a.x).max(0.0).min(cells[i].w);
                    } else {
                        cells[j].w = (a.x - b.x).max(0.0).min(cells[j].w);
                    }
                } else if a.y <= b.y {
                    cells[i].h = (b.y - a.y).max(0.0).min(cells[i].h);
                } else {
                    cells[j].h = (a.y - b.y).max(0.0).min(cells[j].h);
                }
            }
        }
    }
}

fn compute_utilization(cells: &[CompareCellRect], cw: f32, ch: f32) -> f32 {
    let denom = cw as f64 * ch as f64;
    if denom <= 0.0 {
        return 0.0;
    }
    let area: f64 = cells
        .iter()
        .map(|c| c.w.max(0.0) as f64 * c.h.max(0.0) as f64)
        .sum();
    (area / denom).clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_valid_layout(layout: &CompareLayout, count: usize, cw: f32, ch: f32) {
        assert_eq!(layout.cells.len(), count, "cell count mismatch");
        assert!((layout.canvas_w - cw).abs() < 1e-3);
        assert!((layout.canvas_h - ch).abs() < 1e-3);
        assert!(layout.utilization >= 0.0 && layout.utilization <= 1.0 + 1e-5);

        let mut seen = vec![false; count];
        for cell in &layout.cells {
            assert!(cell.index < count, "index out of range: {}", cell.index);
            assert!(!seen[cell.index], "duplicate index {}", cell.index);
            seen[cell.index] = true;

            assert!(cell.w > 0.0 && cell.h > 0.0, "non-positive cell: {cell:?}");
            assert!(cell.x >= -1e-4, "cell x < 0: {cell:?}");
            assert!(cell.y >= -1e-4, "cell y < 0: {cell:?}");
            assert!(
                cell.x + cell.w <= cw + 1e-3,
                "cell exceeds width {cw}: {cell:?}"
            );
            assert!(
                cell.y + cell.h <= ch + 1e-3,
                "cell exceeds height {ch}: {cell:?}"
            );
        }

        // Pairwise zero-overlap check.
        for i in 0..layout.cells.len() {
            for j in (i + 1)..layout.cells.len() {
                let a = layout.cells[i];
                let b = layout.cells[j];
                let overlap_x = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
                let overlap_y = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
                assert!(
                    !(overlap_x > 1e-3 && overlap_y > 1e-3),
                    "cells overlap: {a:?} vs {b:?} (ox={overlap_x}, oy={overlap_y})"
                );
            }
        }
    }

    #[test]
    fn mode_cycles_and_labels_are_non_empty() {
        let mut lm = CompareLayoutMode::Auto;
        assert_eq!(lm.label(), "智能拼接");
        lm = lm.next();
        assert_eq!(lm, CompareLayoutMode::Grid);
        lm = lm.next();
        assert_eq!(lm, CompareLayoutMode::Row);
        lm = lm.next();
        assert_eq!(lm, CompareLayoutMode::Column);
        assert_eq!(lm.next(), CompareLayoutMode::Auto);

        let vm = CompareViewMode::Collage;
        assert_eq!(vm.toggle(), CompareViewMode::SyncedTile);
        assert_eq!(vm.next().next(), CompareViewMode::SplitWipe);
        assert_eq!(vm.next().next().next(), CompareViewMode::Overlay);
        assert_eq!(vm.next().next().next().next(), CompareViewMode::Collage);
        assert!(!vm.is_ab_mode());
        assert!(CompareViewMode::SplitWipe.is_ab_mode());
        assert!(CompareViewMode::Overlay.is_ab_mode());
        assert!(!vm.label().is_empty());
        assert!(!CompareViewMode::SyncedTile.label().is_empty());
        assert!(!CompareViewMode::SplitWipe.label().is_empty());
        assert!(!CompareViewMode::Overlay.label().is_empty());
    }

    #[test]
    fn zero_dimensions_fallback_safely() {
        let item = CompareItemRef::new(PathBuf::from("a.mp4"), true, 0, 0);
        assert!((item.aspect_ratio() - 16.0 / 9.0).abs() < 1e-4);
        assert_eq!(item.item_size(), CompareItemSize::new(0, 0));
        assert!((CompareItemSize::new(0, 100).aspect_ratio() - 16.0 / 9.0).abs() < 1e-4);
        assert!((CompareItemSize::new(100, 0).aspect_ratio() - 16.0 / 9.0).abs() < 1e-4);
    }

    #[test]
    fn layout_empty_and_single_item() {
        let empty = compute_compare_layout(&[], 1600.0, 900.0, 8.0, CompareLayoutMode::Auto);
        assert!(empty.cells.is_empty());
        assert_eq!(empty.rows, 0);
        assert_eq!(empty.utilization, 0.0);

        let single = [CompareItemSize::new(1920, 1080)];
        let layout = compute_compare_layout(&single, 1600.0, 900.0, 8.0, CompareLayoutMode::Auto);
        assert_valid_layout(&layout, 1, 1600.0, 900.0);
        assert_eq!(layout.rows, 1);
        assert!(layout.utilization > 0.99);
    }

    #[test]
    fn layout_two_landscapes_and_two_portraits() {
        let two_land = [
            CompareItemSize::new(1920, 1080),
            CompareItemSize::new(1920, 1080),
        ];
        // In a 4:3 container, stacking 2x 16:9 maximizes utilization (~65%+).
        let layout_43 =
            compute_compare_layout(&two_land, 1200.0, 900.0, 8.0, CompareLayoutMode::Auto);
        assert_valid_layout(&layout_43, 2, 1200.0, 900.0);
        assert!(
            layout_43.utilization > 0.64,
            "util={}",
            layout_43.utilization
        );

        let two_port = [
            CompareItemSize::new(1080, 1920),
            CompareItemSize::new(1080, 1920),
        ];
        // In a 16:9 container, side-by-side 2x 9:16 maximizes utilization (~62%+).
        let layout_port =
            compute_compare_layout(&two_port, 1600.0, 900.0, 8.0, CompareLayoutMode::Auto);
        assert_valid_layout(&layout_port, 2, 1600.0, 900.0);
        assert!(
            layout_port.utilization > 0.61,
            "util={}",
            layout_port.utilization
        );
    }

    #[test]
    fn layout_three_mixed_two_landscape_one_portrait() {
        let items = [
            CompareItemSize::new(1920, 1080),
            CompareItemSize::new(1080, 1920),
            CompareItemSize::new(1920, 1080),
        ];
        let auto = compute_compare_layout(&items, 1600.0, 900.0, 8.0, CompareLayoutMode::Auto);
        let grid = compute_compare_layout(&items, 1600.0, 900.0, 8.0, CompareLayoutMode::Grid);
        assert_valid_layout(&auto, 3, 1600.0, 900.0);
        assert_valid_layout(&grid, 3, 1600.0, 900.0);
        assert!(
            auto.utilization > 0.78,
            "expected justified columns > 78%, got {}",
            auto.utilization
        );
        assert!(auto.utilization > grid.utilization + 0.15);
    }

    #[test]
    fn layout_four_five_nine_twelve_sixteen_and_ultrawide_mix() {
        let land = CompareItemSize::new(1920, 1080);

        let four = vec![land; 4];
        let l4 = compute_compare_layout(&four, 1600.0, 900.0, 8.0, CompareLayoutMode::Auto);
        assert_valid_layout(&l4, 4, 1600.0, 900.0);
        assert!(l4.utilization > 0.95, "l4 util={}", l4.utilization);

        // 5x 16:9 in 16:9: justified (3, 2) must significantly beat regular 3x2 grid.
        let five = vec![land; 5];
        let l5 = compute_compare_layout(&five, 1600.0, 900.0, 8.0, CompareLayoutMode::Auto);
        let g5 = compute_compare_layout(&five, 1600.0, 900.0, 8.0, CompareLayoutMode::Grid);
        assert_valid_layout(&l5, 5, 1600.0, 900.0);
        assert_valid_layout(&g5, 5, 1600.0, 900.0);
        assert!(l5.utilization > 0.80, "l5 util={}", l5.utilization);
        assert!(
            l5.utilization > g5.utilization + 0.20,
            "auto={} vs grid={}",
            l5.utilization,
            g5.utilization
        );

        let nine = vec![land; 9];
        let l9 = compute_compare_layout(&nine, 1600.0, 900.0, 8.0, CompareLayoutMode::Auto);
        assert_valid_layout(&l9, 9, 1600.0, 900.0);
        assert!(l9.utilization > 0.95, "l9 util={}", l9.utilization);

        let twelve = vec![land; 12];
        let l12 = compute_compare_layout(&twelve, 1600.0, 900.0, 8.0, CompareLayoutMode::Auto);
        assert_valid_layout(&l12, 12, 1600.0, 900.0);
        assert!(l12.utilization > 0.72, "l12 util={}", l12.utilization);

        let sixteen = vec![land; 16];
        let l16 = compute_compare_layout(&sixteen, 1600.0, 900.0, 8.0, CompareLayoutMode::Auto);
        assert_valid_layout(&l16, 16, 1600.0, 900.0);
        assert!(l16.utilization > 0.93, "l16 util={}", l16.utilization);

        // Mixed ultrawide + portrait + square + standard landscape.
        let mixed = [
            CompareItemSize::new(3440, 1440),
            CompareItemSize::new(1080, 1920),
            CompareItemSize::new(1000, 1000),
            CompareItemSize::new(1920, 1080),
            CompareItemSize::new(5120, 1440),
            CompareItemSize::new(800, 1200),
        ];
        for mode in [
            CompareLayoutMode::Auto,
            CompareLayoutMode::Grid,
            CompareLayoutMode::Row,
            CompareLayoutMode::Column,
        ] {
            let lm = compute_compare_layout(&mixed, 1600.0, 900.0, 8.0, mode);
            assert_valid_layout(&lm, mixed.len(), 1600.0, 900.0);
            if mode == CompareLayoutMode::Auto {
                assert!(lm.utilization > 0.65, "mixed auto util={}", lm.utilization);
            } else if mode == CompareLayoutMode::Row {
                assert_eq!(lm.rows, 1);
                let h0 = lm.cells[0].h;
                assert!(lm.cells.iter().all(|c| (c.h - h0).abs() < 1e-2));
            } else if mode == CompareLayoutMode::Column {
                assert_eq!(lm.rows, mixed.len());
                let w0 = lm.cells[0].w;
                assert!(lm.cells.iter().all(|c| (c.w - w0).abs() < 1e-2));
            }
        }
    }

    #[test]
    fn layout_handles_large_gap_in_tiny_container() {
        let items = vec![CompareItemSize::new(1920, 1080); 6];
        for mode in [
            CompareLayoutMode::Auto,
            CompareLayoutMode::Grid,
            CompareLayoutMode::Row,
            CompareLayoutMode::Column,
        ] {
            let l = compute_compare_layout(&items, 80.0, 60.0, 40.0, mode);
            assert_valid_layout(&l, 6, 80.0, 60.0);
        }
    }

    #[test]
    fn selection_add_toggle_range_remove_move_clear() {
        let mut sel = CompareSelection::new();
        assert!(sel.is_empty());

        let a = PathBuf::from("a.png");
        let b = PathBuf::from("b.png");
        let c = PathBuf::from("c.png");
        let d = PathBuf::from("d.png");

        assert!(sel.add(a.clone()));
        assert!(!sel.add(a.clone()));
        assert_eq!(sel.len(), 1);
        assert!(sel.contains(&a));
        assert_eq!(sel.index_of(&a), Some(0));

        assert_eq!(sel.add_many([a.clone(), b.clone(), c.clone()]), 2);
        assert_eq!(sel.paths(), &[a.clone(), b.clone(), c.clone()]);

        assert!(!sel.toggle(b.clone()));
        assert!(!sel.contains(&b));
        assert_eq!(sel.paths(), &[a.clone(), c.clone()]);

        assert!(sel.toggle(b.clone()));
        assert_eq!(sel.paths(), &[a.clone(), c.clone(), b.clone()]);

        assert!(sel.move_item(2, 0));
        assert_eq!(sel.paths(), &[b.clone(), a.clone(), c.clone()]);
        assert!(!sel.move_item(0, 0));
        assert!(!sel.move_item(5, 0));

        // Reverse range selection across entries appends missing items in entry order.
        let entries = [a.clone(), b.clone(), c.clone(), d.clone()];
        let added = sel.range_select(&entries, &d, &b);
        assert_eq!(added, 1);
        assert_eq!(sel.paths(), &[b.clone(), a.clone(), c.clone(), d.clone()]);

        assert!(sel.remove(&a));
        assert!(!sel.remove(&a));
        assert_eq!(sel.paths(), &[b.clone(), c.clone(), d.clone()]);

        sel.clear();
        assert!(sel.is_empty());
        assert_eq!(sel.len(), 0);
    }

    #[test]
    fn viewport_zoom_at_anchors_cursor_and_pans_with_clamp() {
        let mut vp = CompareViewport::default();
        let view_w = 1200.0;
        let view_h = 800.0;
        let cell = CompareCellRect {
            index: 0,
            x: 100.0,
            y: 50.0,
            w: 500.0,
            h: 350.0,
        };

        let (x0, y0, w0, h0) = vp.transform_rect(&cell, view_w, view_h, view_w, view_h);
        let cx = 320.0;
        let cy = 210.0;
        let u0 = (cx - x0) / w0;
        let v0 = (cy - y0) / h0;

        vp.zoom_at(3.0, cx, cy, view_w, view_h, view_w, view_h);
        assert!((vp.zoom - 3.0).abs() < 1e-4);
        let (x1, y1, w1, h1) = vp.transform_rect(&cell, view_w, view_h, view_w, view_h);
        assert!(((cx - x1) / w1 - u0).abs() < 1e-3);
        assert!(((cy - y1) / h1 - v0).abs() < 1e-3);

        // Directional pan steps (right, left, down, up).
        let px_before = vp.pan_x;
        let py_before = vp.pan_y;
        vp.pan_step_dir(1.0, 0.0, 50.0, view_w, view_h, view_w, view_h);
        assert!((vp.pan_x - (px_before + 50.0)).abs() < 1e-3);
        vp.pan_step_dir(0.0, -1.0, 30.0, view_w, view_h, view_w, view_h);
        assert!((vp.pan_y - (py_before - 30.0)).abs() < 1e-3);

        // Extreme pan is clamped safely.
        vp.pan_by(100_000.0, -100_000.0, view_w, view_h, view_w, view_h);
        let max_px = (view_w * 3.0 - view_w) * 0.5 + 64.0;
        let max_py = (view_h * 3.0 - view_h) * 0.5 + 64.0;
        assert!((vp.pan_x - max_px).abs() < 1e-2);
        assert!((vp.pan_y + max_py).abs() < 1e-2);

        // Zoom bounds respected.
        vp.zoom_at(100.0, cx, cy, view_w, view_h, view_w, view_h);
        assert_eq!(vp.zoom, MAX_COMPARE_ZOOM);
        vp.zoom_at(0.001, cx, cy, view_w, view_h, view_w, view_h);
        assert_eq!(vp.zoom, MIN_COMPARE_ZOOM);

        vp.reset();
        assert_eq!(vp, CompareViewport::default());
    }

    #[test]
    fn synced_tile_rects_and_transform_align_across_resolutions() {
        let items = [
            CompareItemSize::new(800, 400),
            CompareItemSize::new(3840, 1920),
        ];
        let tiles = compute_synced_tile_rects(&items, 1200.0, 800.0, 8.0, CompareLayoutMode::Grid);
        assert_eq!(tiles.len(), 2);
        for t in &tiles {
            let (sx, sy, sw, sh) = t.slot_rect;
            let (mx, my, mw, mh) = t.media_rect;
            assert!(mx >= sx - 1e-3 && my >= sy - 1e-3);
            assert!(mx + mw <= sx + sw + 1e-3 && my + mh <= sy + sh + 1e-3);
        }

        // Different slot sizes and resolutions must map the same normalized point to slot center.
        let slot_a = (0.0, 0.0, 400.0, 200.0);
        let slot_b = (410.0, 0.0, 800.0, 400.0);
        let zoom = 4.0;
        let npx = 0.2;
        let npy = -0.15;

        let (ax, ay, aw, ah) = compute_synced_image_rect(slot_a, 800, 400, zoom, npx, npy);
        let (bx, by, bw, bh) = compute_synced_image_rect(slot_b, 3840, 1920, zoom, npx, npy);

        let ua = (slot_a.0 + slot_a.2 * 0.5 - ax) / aw;
        let va = (slot_a.1 + slot_a.3 * 0.5 - ay) / ah;
        let ub = (slot_b.0 + slot_b.2 * 0.5 - bx) / bw;
        let vb = (slot_b.1 + slot_b.3 * 0.5 - by) / bh;
        assert!((ua - ub).abs() < 1e-4);
        assert!((va - vb).abs() < 1e-4);
        assert!((ua - (0.5 - npx)).abs() < 1e-4);
        assert!((va - (0.5 - npy)).abs() < 1e-4);
    }

    #[test]
    fn helper_video_max_dim_and_time_format() {
        assert_eq!(recommended_video_max_dim(0), 1920);
        assert_eq!(recommended_video_max_dim(1), 1920);
        assert_eq!(recommended_video_max_dim(2), 1280);
        assert_eq!(recommended_video_max_dim(3), 960);
        assert_eq!(recommended_video_max_dim(4), 960);
        assert_eq!(recommended_video_max_dim(5), 640);
        assert_eq!(recommended_video_max_dim(12), 640);

        assert_eq!(format_compare_time(12.3, 65.0), "00:12.3 / 01:05.0");
        assert_eq!(format_compare_time(59.96, 120.0), "01:00.0 / 02:00.0");
        assert_eq!(format_compare_time(-5.0, f64::NAN), "00:00.0 / 00:00.0");
        assert_eq!(format_compare_time(3661.2, 7200.0), "1:01:01.2 / 2:00:00.0");
    }

    #[test]
    fn zoom_at_ignores_non_finite_cursor_and_tiny_containers_keep_cells() {
        let mut vp = CompareViewport {
            zoom: 2.5,
            pan_x: 12.0,
            pan_y: -8.0,
        };
        let snapshot = vp;
        vp.zoom_at(1.5, f32::NAN, 100.0, 1200.0, 800.0, 1200.0, 800.0);
        assert_eq!(vp, snapshot);
        vp.zoom_at(1.5, 100.0, f32::INFINITY, 1200.0, 800.0, 1200.0, 800.0);
        assert_eq!(vp, snapshot);
        vp.zoom_at(0.0, 100.0, 100.0, 1200.0, 800.0, 1200.0, 800.0);
        assert_eq!(vp, snapshot);
        vp.zoom_at(-2.0, 100.0, 100.0, 1200.0, 800.0, 1200.0, 800.0);
        assert_eq!(vp, snapshot);

        let items = vec![CompareItemSize::new(1920, 1080); 3];
        for (cw, ch) in [(1e-7_f32, 100.0_f32), (100.0_f32, 1e-7_f32)] {
            for mode in [CompareLayoutMode::Row, CompareLayoutMode::Column] {
                let layout = compute_compare_layout(&items, cw, ch, 8.0, mode);
                assert_eq!(
                    layout.cells.len(),
                    items.len(),
                    "mode={mode:?} cw={cw} ch={ch}"
                );
                for cell in &layout.cells {
                    assert!(cell.x.is_finite() && cell.y.is_finite());
                    assert!(cell.w > 0.0 && cell.h > 0.0);
                }
            }
        }
    }
}
