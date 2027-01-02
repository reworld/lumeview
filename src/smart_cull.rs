//! Zero-dependency smart photo culling engine:
//! - EXIF capture-time burst grouping
//! - Pure-Rust 64-bit dHash perceptual similarity / duplicate detection
//! - Center-weighted Laplacian sharpness scoring to highlight the sharpest shot in each group

use crate::decoder::decode_thumbnail_luma;
use crate::folder::{ImageEntry, MediaKind};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;

/// Maximum time gap (seconds) between consecutive shots to be considered a burst candidate.
pub const BURST_GAP_SECS: i64 = 4;
/// Maximum dHash Hamming distance for visually similar / duplicate photos (regardless of time).
pub const DUPLICATE_HASH_MAX_DIST: u32 = 7;
/// Maximum dHash Hamming distance for burst shots taken within `BURST_GAP_SECS`.
pub const BURST_HASH_MAX_DIST: u32 = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CullGroupKind {
    /// Consecutive shots taken within a few seconds with similar framing.
    Burst,
    /// Visually near-duplicate images (same composition / near-identical dHash).
    Similar,
}

impl CullGroupKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Burst => crate::i18n::tr("连拍", "Burst"),
            Self::Similar => crate::i18n::tr("相似", "Similar"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AnalyzedPhoto {
    pub path: PathBuf,
    pub name: String,
    pub fav_key: String,
    /// Capture timestamp in seconds (EXIF DateTimeOriginal preferred, fallback to file mtime).
    pub capture_secs: Option<i64>,
    pub dhash: u64,
    /// Normalized sharpness score in `0.0..=100.0` (higher is sharper).
    pub sharpness: f32,
}

#[derive(Debug, Clone)]
pub struct CullGroupItem {
    pub path: PathBuf,
    pub name: String,
    pub fav_key: String,
    pub sharpness: f32,
    pub is_best: bool,
}

#[derive(Debug, Clone)]
pub struct CullGroup {
    pub id: usize,
    pub kind: CullGroupKind,
    pub items: Vec<CullGroupItem>,
}

#[derive(Debug, Clone, Default)]
pub struct SmartCullReport {
    pub scanned_count: usize,
    pub groups: Vec<CullGroup>,
    /// Quick lookup from `path` -> `(group_id, is_best, sharpness)` for gallery badges.
    pub badges: HashMap<PathBuf, (usize, bool, f32)>,
}

/// Computes a 64-bit difference hash (dHash) from an 8-bit grayscale image.
///
/// Resamples the image to `9x8` via fast box-area averaging and compares horizontal neighbors.
pub fn compute_dhash(width: u32, height: u32, luma: &[u8]) -> u64 {
    if width == 0 || height == 0 || luma.len() < (width as usize).saturating_mul(height as usize) {
        return 0;
    }
    let w = width as usize;
    let h = height as usize;
    let mut grid = [0u32; 9 * 8];

    for gy in 0..8 {
        let y0 = (gy * h) / 8;
        let y1 = (((gy + 1) * h) / 8).max(y0 + 1).min(h);
        for gx in 0..9 {
            let x0 = (gx * w) / 9;
            let x1 = (((gx + 1) * w) / 9).max(x0 + 1).min(w);
            let mut sum = 0u32;
            let mut cnt = 0u32;
            for y in y0..y1 {
                let row = y * w;
                for x in x0..x1 {
                    sum += luma[row + x] as u32;
                    cnt += 1;
                }
            }
            grid[gy * 9 + gx] = sum.checked_div(cnt).unwrap_or(0);
        }
    }

    let mut hash = 0u64;
    let mut bit = 0u32;
    for gy in 0..8 {
        let row = gy * 9;
        for gx in 0..8 {
            if grid[row + gx] > grid[row + gx + 1] {
                hash |= 1u64 << bit;
            }
            bit += 1;
        }
    }
    hash
}

/// Hamming distance between two 64-bit perceptual hashes.
#[inline]
pub fn dhash_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Estimates perceptual sharpness on a grayscale thumbnail using center-weighted Laplacian energy.
///
/// Returns a normalized score in `0.0..=100.0` (higher means crisper edges / better focus).
pub fn compute_sharpness_score(width: u32, height: u32, luma: &[u8]) -> f32 {
    if width < 3 || height < 3 || luma.len() < (width as usize).saturating_mul(height as usize) {
        return 0.0;
    }
    let w = width as usize;
    let h = height as usize;
    let cx0 = w / 5;
    let cx1 = w - cx0;
    let cy0 = h / 5;
    let cy1 = h - cy0;

    let mut weighted_energy = 0.0f64;
    let mut weight_sum = 0.0f64;

    for y in 1..(h - 1) {
        let row = y * w;
        let in_cy = y >= cy0 && y < cy1;
        for x in 1..(w - 1) {
            let c = luma[row + x] as i32;
            let lap = 4 * c
                - luma[row + x - 1] as i32
                - luma[row + x + 1] as i32
                - luma[row - w + x] as i32
                - luma[row + w + x] as i32;
            let wt = if in_cy && x >= cx0 && x < cx1 {
                1.5
            } else {
                1.0
            };
            let v = lap as f64;
            weighted_energy += wt * (v * v);
            weight_sum += wt;
        }
    }

    if weight_sum <= 0.0 {
        return 0.0;
    }
    let mean_sq = weighted_energy / weight_sum;
    // Smooth logarithmic mapping into 0..100 so scores are human-readable across scenes.
    let score = (mean_sq.ln_1p() / 7.5 * 100.0).clamp(0.0, 100.0);
    ((score * 10.0).round() / 10.0) as f32
}

/// Reads EXIF `DateTimeOriginal` / `DateTimeDigitized` (first 128 KB prefix) as Unix-like seconds.
pub fn extract_exif_capture_secs(path: &Path) -> Option<i64> {
    let file = File::open(path).ok()?;
    let mut limited = file.take(128 * 1024);
    let mut buf = Vec::with_capacity(32 * 1024);
    limited.read_to_end(&mut buf).ok()?;
    let mut cursor = BufReader::new(std::io::Cursor::new(buf));
    let exif = exif::Reader::new().read_from_container(&mut cursor).ok()?;
    for tag in [
        exif::Tag::DateTimeOriginal,
        exif::Tag::DateTimeDigitized,
        exif::Tag::DateTime,
    ] {
        if let Some(field) = exif.get_field(tag, exif::In::PRIMARY) {
            let raw = field.display_value().to_string();
            if let Some(ts) = parse_exif_datetime_secs(&raw) {
                return Some(ts);
            }
        }
    }
    None
}

/// Parses `"YYYY-MM-DD HH:MM:SS"` or `"YYYY:MM:DD HH:MM:SS"` into monotonic epoch seconds.
pub fn parse_exif_datetime_secs(s: &str) -> Option<i64> {
    let clean = s.trim().trim_matches('"');
    if clean.len() < 19 {
        return None;
    }
    let bytes = clean.as_bytes();
    let parse_num = |range: std::ops::Range<usize>| -> Option<i64> {
        std::str::from_utf8(bytes.get(range)?).ok()?.parse().ok()
    };
    let year = parse_num(0..4)?;
    let month = parse_num(5..7)?;
    let day = parse_num(8..10)?;
    let hour = parse_num(11..13)?;
    let min = parse_num(14..16)?;
    let sec = parse_num(17..19)?;
    if !(1970..=2150).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&min)
        || !(0..=60).contains(&sec)
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3600 + min * 60 + sec)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = m + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            if ra < rb {
                self.parent[rb] = ra;
            } else {
                self.parent[ra] = rb;
            }
        }
    }
}

/// Groups analyzed photos into burst / similar clusters and marks the sharpest photo in each group.
pub fn build_cull_report(photos: &[AnalyzedPhoto]) -> SmartCullReport {
    let n = photos.len();
    if n < 2 {
        return SmartCullReport {
            scanned_count: n,
            groups: Vec::new(),
            badges: HashMap::new(),
        };
    }

    let mut uf = UnionFind::new(n);
    let mut is_burst_edge = vec![false; n];

    // 1. Burst edges: check consecutive neighbors in capture-time order.
    let mut by_time: Vec<usize> = (0..n).collect();
    by_time.sort_by_key(|&i| (photos[i].capture_secs.unwrap_or(i64::MAX), i));
    for pair in by_time.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if let (Some(ta), Some(tb)) = (photos[a].capture_secs, photos[b].capture_secs)
            && (tb - ta).abs() <= BURST_GAP_SECS
            && dhash_distance(photos[a].dhash, photos[b].dhash) <= BURST_HASH_MAX_DIST
        {
            uf.union(a, b);
            is_burst_edge[a] = true;
            is_burst_edge[b] = true;
        }
    }

    // 2. Exact global near-duplicate detection across ALL photos (no 2,000-photo cutoff) via
    // 8-band pigeonhole multi-index hashing: since DUPLICATE_HASH_MAX_DIST = 7 on a 64-bit dHash,
    // any two hashes with Hamming distance <= 7 must share at least one exact 8-bit band.
    let mut buckets: [Vec<Vec<usize>>; 8] = std::array::from_fn(|_| vec![Vec::new(); 256]);
    for (i, p) in photos.iter().enumerate() {
        let hi = p.dhash;
        // Ignore completely flat/blank hashes (all-0 or all-1) in global duplicate chaining so
        // unrelated black/solid images are not merged into a single mega-group.
        if hi == 0 || hi == u64::MAX {
            continue;
        }
        let mut checked = HashSet::new();
        for (band, table) in buckets.iter_mut().enumerate() {
            let key = ((hi >> (band * 8)) & 0xFF) as usize;
            let bucket = &mut table[key];
            for &prev in bucket.iter() {
                if checked.insert(prev)
                    && dhash_distance(hi, photos[prev].dhash) <= DUPLICATE_HASH_MAX_DIST
                {
                    uf.union(i, prev);
                }
            }
            bucket.push(i);
        }
    }

    // Collect clusters of size >= 2 in deterministic original-index order.
    let mut clusters: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        let root = uf.find(i);
        clusters.entry(root).or_default().push(i);
    }

    let mut cluster_list: Vec<Vec<usize>> = clusters
        .into_values()
        .filter(|members| members.len() >= 2)
        .collect();
    cluster_list.sort_by_key(|m| m[0]);

    let mut groups = Vec::with_capacity(cluster_list.len());
    let mut badges = HashMap::new();

    for (idx, members) in cluster_list.into_iter().enumerate() {
        let group_id = idx + 1;
        let kind = if members.iter().any(|&m| is_burst_edge[m]) {
            CullGroupKind::Burst
        } else {
            CullGroupKind::Similar
        };

        let mut best_member = members[0];
        let mut best_score = photos[best_member].sharpness;
        for &m in &members[1..] {
            if photos[m].sharpness > best_score {
                best_score = photos[m].sharpness;
                best_member = m;
            }
        }

        let mut items = Vec::with_capacity(members.len());
        for m in members {
            let p = &photos[m];
            let is_best = m == best_member;
            badges.insert(p.path.clone(), (group_id, is_best, p.sharpness));
            items.push(CullGroupItem {
                path: p.path.clone(),
                name: p.name.clone(),
                fav_key: p.fav_key.clone(),
                sharpness: p.sharpness,
                is_best,
            });
        }

        groups.push(CullGroup {
            id: group_id,
            kind,
            items,
        });
    }

    SmartCullReport {
        scanned_count: n,
        groups,
        badges,
    }
}

/// Analyzes a batch of directory entries (images & RAWs, skipping videos) on worker threads.
///
/// Updates `done_counter` as each file finishes and aborts early if `cancel` becomes `true`.
pub fn analyze_entries(
    entries: &[ImageEntry],
    done_counter: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
) -> SmartCullReport {
    let targets: Vec<ImageEntry> = entries
        .iter()
        .filter(|e| e.kind() != MediaKind::Video)
        .cloned()
        .collect();
    let total = targets.len();
    if total < 2 {
        done_counter.store(total, Ordering::Relaxed);
        return SmartCullReport {
            scanned_count: total,
            groups: Vec::new(),
            badges: HashMap::new(),
        };
    }

    let workers = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 6))
        .unwrap_or(4)
        .min(total);
    let next_idx = Arc::new(AtomicUsize::new(0));
    let targets = Arc::new(targets);

    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        let targets = Arc::clone(&targets);
        let next_idx = Arc::clone(&next_idx);
        let done_counter = Arc::clone(&done_counter);
        let cancel = Arc::clone(&cancel);

        handles.push(std::thread::spawn(move || {
            let mut local: Vec<(usize, AnalyzedPhoto)> = Vec::new();
            loop {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let i = next_idx.fetch_add(1, Ordering::Relaxed);
                if i >= targets.len() {
                    break;
                }
                let entry = &targets[i];
                if let Ok((w, h, luma)) = decode_thumbnail_luma(&entry.path, 256) {
                    let dhash = compute_dhash(w, h, &luma);
                    let sharpness = compute_sharpness_score(w, h, &luma);
                    let capture_secs = extract_exif_capture_secs(&entry.path).or_else(|| {
                        entry
                            .modified
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_secs() as i64)
                    });
                    local.push((
                        i,
                        AnalyzedPhoto {
                            path: entry.path.clone(),
                            name: entry.name.clone(),
                            fav_key: entry.fav_key.clone(),
                            capture_secs,
                            dhash,
                            sharpness,
                        },
                    ));
                }
                done_counter.fetch_add(1, Ordering::Relaxed);
            }
            local
        }));
    }

    let mut indexed: Vec<(usize, AnalyzedPhoto)> = Vec::with_capacity(total);
    for h in handles {
        if let Ok(mut part) = h.join() {
            indexed.append(&mut part);
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return SmartCullReport::default();
    }
    indexed.sort_by_key(|(i, _)| *i);
    let photos: Vec<AnalyzedPhoto> = indexed.into_iter().map(|(_, p)| p).collect();
    build_cull_report(&photos)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_gradient_luma(w: u32, h: u32, invert: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity((w * h) as usize);
        for _y in 0..h {
            for x in 0..w {
                let v = ((x * 255) / w.max(1)) as u8;
                out.push(if invert { 255 - v } else { v });
            }
        }
        out
    }

    #[test]
    fn dhash_identical_and_inverted_images_behave_as_expected() {
        let a = make_gradient_luma(90, 80, false);
        let b = a.iter().map(|&v| v.saturating_add(12)).collect::<Vec<u8>>();
        let c = make_gradient_luma(90, 80, true);

        let ha = compute_dhash(90, 80, &a);
        let hb = compute_dhash(90, 80, &b);
        let hc = compute_dhash(90, 80, &c);

        assert_eq!(dhash_distance(ha, ha), 0);
        assert!(
            dhash_distance(ha, hb) <= 8,
            "brightness shift should stay close"
        );
        assert!(
            dhash_distance(ha, hc) >= 48,
            "inverted gradient should have large Hamming distance"
        );
    }

    #[test]
    fn sharpness_ranks_crisp_edges_above_flat_blur() {
        let flat = vec![128u8; 64 * 64];
        let mut crisp = vec![20u8; 64 * 64];
        for y in 0..64 {
            for x in 0..64 {
                if (x / 4 + y / 4) % 2 == 0 {
                    crisp[y * 64 + x] = 235;
                }
            }
        }
        let s_flat = compute_sharpness_score(64, 64, &flat);
        let s_crisp = compute_sharpness_score(64, 64, &crisp);
        assert!(s_flat < 1.0);
        assert!(
            s_crisp > 60.0,
            "expected crisp checkerboard > 60, got {s_crisp}"
        );
    }

    #[test]
    fn parse_exif_datetime_supports_colon_and_dash_formats() {
        let t1 = parse_exif_datetime_secs("2026:12:31 10:00:00").expect("colon format");
        let t2 = parse_exif_datetime_secs("2026-12-31 10:00:02").expect("dash format");
        assert_eq!(t2 - t1, 2);
        assert!(parse_exif_datetime_secs("invalid").is_none());
    }

    #[test]
    fn build_cull_report_groups_burst_and_similar_and_picks_sharpest() {
        let photos = vec![
            AnalyzedPhoto {
                path: PathBuf::from("a1.jpg"),
                name: "a1.jpg".into(),
                fav_key: "a1.jpg".into(),
                capture_secs: Some(1000),
                dhash: 0b1111_0000_1111_0000,
                sharpness: 52.0,
            },
            AnalyzedPhoto {
                path: PathBuf::from("a2.jpg"),
                name: "a2.jpg".into(),
                fav_key: "a2.jpg".into(),
                capture_secs: Some(1001),
                dhash: 0b1111_0000_1111_0011, // dist 2, within 1s -> burst
                sharpness: 84.5,
            },
            AnalyzedPhoto {
                path: PathBuf::from("solo.jpg"),
                name: "solo.jpg".into(),
                fav_key: "solo.jpg".into(),
                capture_secs: Some(2000),
                dhash: 0xAAAA_5555_AAAA_5555,
                sharpness: 70.0,
            },
            AnalyzedPhoto {
                path: PathBuf::from("dup1.jpg"),
                name: "dup1.jpg".into(),
                fav_key: "dup1.jpg".into(),
                capture_secs: Some(3000),
                dhash: 0x00FF_00FF_00FF_00FF,
                sharpness: 61.0,
            },
            AnalyzedPhoto {
                path: PathBuf::from("dup2.jpg"),
                name: "dup2.jpg".into(),
                fav_key: "dup2.jpg".into(),
                capture_secs: Some(9000), // far apart in time, dist 1 -> similar
                dhash: 0x00FF_00FF_00FF_00FE,
                sharpness: 40.0,
            },
        ];

        let report = build_cull_report(&photos);
        assert_eq!(report.scanned_count, 5);
        assert_eq!(report.groups.len(), 2);

        assert_eq!(report.groups[0].kind, CullGroupKind::Burst);
        assert_eq!(
            report.groups[0]
                .items
                .iter()
                .find(|it| it.is_best)
                .map(|it| it.path.as_path()),
            Some(Path::new("a2.jpg"))
        );
        assert_eq!(report.groups[1].kind, CullGroupKind::Similar);
        assert_eq!(
            report.groups[1]
                .items
                .iter()
                .find(|it| it.is_best)
                .map(|it| it.path.as_path()),
            Some(Path::new("dup1.jpg"))
        );
        assert!(!report.badges.contains_key(&PathBuf::from("solo.jpg")));
    }
}
