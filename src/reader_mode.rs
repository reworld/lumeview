//! Multi-mode gallery & comic/webtoon reading layout engine (inspired by EhView reader-core).
//!
//! Zero external dependencies: computes spread pairings (with cover-single alignment and
//! wide-image auto-solo), RTL/LTR navigation direction, and display ordering.

use serde::{Deserialize, Serialize};

/// Aspect ratio threshold above which an image is treated as a wide double-page spread
/// and automatically displayed solo in `DoublePage` mode.
pub const WIDE_SPREAD_ASPECT_THRESHOLD: f32 = 1.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ReadingMode {
    /// Standard single-image GPU viewport (default).
    #[default]
    Single,
    /// Side-by-side 2-page comic/manga spread with cover alignment and wide-image solo.
    DoublePage,
    /// Continuous vertical scrolling stream with spacing between pages.
    VerticalFlow,
    /// Seamless zero-gap Webtoon vertical scroll.
    WebtoonSeamless,
    /// Full-viewport thumbnail grid overview for rapid jump in large folders.
    GridOverview,
}

impl ReadingMode {
    pub const ALL: &'static [Self] = &[
        Self::Single,
        Self::DoublePage,
        Self::VerticalFlow,
        Self::WebtoonSeamless,
        Self::GridOverview,
    ];

    pub fn next(self) -> Self {
        match self {
            Self::Single => Self::DoublePage,
            Self::DoublePage => Self::VerticalFlow,
            Self::VerticalFlow => Self::WebtoonSeamless,
            Self::WebtoonSeamless => Self::GridOverview,
            Self::GridOverview => Self::Single,
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Single => crate::i18n::tr("单页", "Single"),
            Self::DoublePage => crate::i18n::tr("双页", "Spread"),
            Self::VerticalFlow => crate::i18n::tr("卷轴", "Scroll"),
            Self::WebtoonSeamless => crate::i18n::tr("条漫", "Webtoon"),
            Self::GridOverview => crate::i18n::tr("网格", "Grid"),
        }
    }

    pub fn is_vertical_flow(self) -> bool {
        matches!(self, Self::VerticalFlow | Self::WebtoonSeamless)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Single => crate::i18n::tr("单页浏览", "Single Page"),
            Self::DoublePage => crate::i18n::tr("漫画双页", "Double Page"),
            Self::VerticalFlow => crate::i18n::tr("连续卷轴", "Vertical Scroll"),
            Self::WebtoonSeamless => crate::i18n::tr("条漫无缝", "Webtoon Seamless"),
            Self::GridOverview => crate::i18n::tr("网格总览", "Grid Overview"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ReadingDirection {
    /// Left-to-right (standard / Western comics).
    #[default]
    Ltr,
    /// Right-to-left (Japanese manga: left key advances to next page, right page shows lower index).
    Rtl,
}

impl ReadingDirection {
    pub fn toggle(self) -> Self {
        match self {
            Self::Ltr => Self::Rtl,
            Self::Rtl => Self::Ltr,
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Ltr => "LTR",
            Self::Rtl => crate::i18n::tr("日漫 RTL", "Manga RTL"),
        }
    }
}

/// Computes the 0-based page indices to show together for `current_index` in `DoublePage` mode.
///
/// Partitions pages greedily from page `0` so parity shifts cleanly after every wide page,
/// guaranteeing zero duplicate pages and strict forward/backward navigation symmetry while
/// honoring `cover_single` and `wide_solo`.
pub fn compute_spread_indices(
    current_index: usize,
    total_pages: usize,
    cover_single: bool,
    wide_solo: bool,
    is_wide: impl Fn(usize) -> bool,
) -> Vec<usize> {
    if total_pages == 0 {
        return Vec::new();
    }
    let idx = current_index.min(total_pages - 1);
    if total_pages == 1 {
        return vec![0];
    }
    if !wide_solo {
        if cover_single && idx == 0 {
            return vec![0];
        }
        let pair_start = if cover_single {
            if idx % 2 == 1 { idx } else { idx - 1 }
        } else {
            (idx / 2) * 2
        };
        if pair_start + 1 < total_pages {
            return vec![pair_start, pair_start + 1];
        }
        return vec![pair_start];
    }

    let mut pos = 0usize;
    while pos < total_pages {
        let solo = (cover_single && pos == 0) || is_wide(pos);
        if solo {
            if idx == pos {
                return vec![pos];
            }
            pos += 1;
        } else if pos + 1 < total_pages && !is_wide(pos + 1) {
            if idx <= pos + 1 {
                return vec![pos, pos + 1];
            }
            pos += 2;
        } else {
            if idx == pos {
                return vec![pos];
            }
            pos += 1;
        }
    }
    vec![idx]
}

/// Computes the target page index when stepping forward (`delta > 0`) or backward (`delta < 0`)
/// in `DoublePage` mode.
pub fn compute_next_spread_index(
    current_index: usize,
    delta: isize,
    total_pages: usize,
    cover_single: bool,
    wide_solo: bool,
    wrap_around: bool,
    is_wide: impl Fn(usize) -> bool,
) -> usize {
    if total_pages <= 1 || delta == 0 {
        return 0;
    }
    let idx = current_index.min(total_pages - 1);
    let current_spread =
        compute_spread_indices(idx, total_pages, cover_single, wide_solo, &is_wide);
    let min_p = current_spread.first().copied().unwrap_or(idx);
    let max_p = current_spread.last().copied().unwrap_or(idx);

    if delta > 0 {
        if max_p + 1 < total_pages {
            max_p + 1
        } else if wrap_around {
            0
        } else {
            max_p
        }
    } else if min_p == 0 {
        if wrap_around { total_pages - 1 } else { 0 }
    } else {
        let prev_anchor = min_p - 1;
        let prev_spread =
            compute_spread_indices(prev_anchor, total_pages, cover_single, wide_solo, &is_wide);
        prev_spread.first().copied().unwrap_or(prev_anchor)
    }
}

/// Orders spread indices left-to-right for visual layout according to `direction`.
pub fn order_spread_for_display(indices: &[usize], direction: ReadingDirection) -> Vec<usize> {
    let mut out = indices.to_vec();
    if direction == ReadingDirection::Rtl && out.len() == 2 {
        out.swap(0, 1);
    }
    out
}

/// Returns whether an image with dimensions `(w, h)` qualifies as a wide double-page spread.
#[inline]
pub fn is_wide_aspect(w: u32, h: u32) -> bool {
    h > 0 && (w as f32 / h as f32) > WIDE_SPREAD_ASPECT_THRESHOLD
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spread_pairing_respects_cover_single_and_normal_pairing() {
        let no_wide = |_| false;
        // Cover single ON: [0], [1,2], [3,4], [5]
        assert_eq!(compute_spread_indices(0, 6, true, true, no_wide), vec![0]);
        assert_eq!(
            compute_spread_indices(1, 6, true, true, no_wide),
            vec![1, 2]
        );
        assert_eq!(
            compute_spread_indices(2, 6, true, true, no_wide),
            vec![1, 2]
        );
        assert_eq!(compute_spread_indices(5, 6, true, true, no_wide), vec![5]);

        // Cover single OFF: [0,1], [2,3], [4,5]
        assert_eq!(
            compute_spread_indices(0, 6, false, true, no_wide),
            vec![0, 1]
        );
        assert_eq!(
            compute_spread_indices(1, 6, false, true, no_wide),
            vec![0, 1]
        );
        assert_eq!(
            compute_spread_indices(2, 6, false, true, no_wide),
            vec![2, 3]
        );
    }

    #[test]
    fn spread_pairing_isolates_wide_pages_when_enabled() {
        // Page 2 is a wide double-page illustration.
        let is_wide = |i: usize| i == 2;
        assert_eq!(compute_spread_indices(1, 6, true, true, is_wide), vec![1]);
        assert_eq!(compute_spread_indices(2, 6, true, true, is_wide), vec![2]);
        assert_eq!(
            compute_spread_indices(3, 6, true, true, is_wide),
            vec![3, 4]
        );
    }

    #[test]
    fn next_spread_navigation_steps_cleanly_forward_and_backward() {
        let no_wide = |_| false;
        assert_eq!(
            compute_next_spread_index(0, 1, 6, true, true, false, no_wide),
            1
        );
        assert_eq!(
            compute_next_spread_index(1, 1, 6, true, true, false, no_wide),
            3
        );
        assert_eq!(
            compute_next_spread_index(3, 1, 6, true, true, false, no_wide),
            5
        );
        assert_eq!(
            compute_next_spread_index(5, 1, 6, true, true, true, no_wide),
            0
        );
        assert_eq!(
            compute_next_spread_index(3, -1, 6, true, true, false, no_wide),
            1
        );
        assert_eq!(
            compute_next_spread_index(1, -1, 6, true, true, false, no_wide),
            0
        );
    }

    #[test]
    fn spread_pairing_after_wide_page_has_no_duplicates_and_is_symmetric() {
        let wide1 = |i: usize| i == 1;
        assert_eq!(compute_spread_indices(0, 6, true, true, wide1), vec![0]);
        assert_eq!(compute_spread_indices(1, 6, true, true, wide1), vec![1]);
        assert_eq!(compute_spread_indices(2, 6, true, true, wide1), vec![2, 3]);
        assert_eq!(compute_spread_indices(4, 6, true, true, wide1), vec![4, 5]);
        assert_eq!(
            compute_next_spread_index(2, 1, 6, true, true, false, wide1),
            4
        );
        assert_eq!(
            compute_next_spread_index(4, -1, 6, true, true, false, wide1),
            2
        );

        let wide14 = |i: usize| i == 1 || i == 4;
        assert_eq!(
            compute_next_spread_index(2, 1, 6, true, true, false, wide14),
            4
        );
        assert_eq!(
            compute_next_spread_index(4, -1, 6, true, true, false, wide14),
            2
        );
    }

    #[test]
    fn rtl_reverses_two_page_visual_order() {
        assert_eq!(
            order_spread_for_display(&[1, 2], ReadingDirection::Ltr),
            vec![1, 2]
        );
        assert_eq!(
            order_spread_for_display(&[1, 2], ReadingDirection::Rtl),
            vec![2, 1]
        );
        assert_eq!(
            order_spread_for_display(&[0], ReadingDirection::Rtl),
            vec![0]
        );
    }
}
