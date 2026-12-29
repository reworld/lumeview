use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Supported image extensions (lowercase, without leading dot).
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "apng", "webp", "gif", "bmp", "dib", "tif", "tiff",
    "ico", "tga", "icb", "vda", "vst", "pnm", "ppm", "pgm", "pbm", "pam", "dds", "qoi", "ff",
    "hdr", "exr", "svg", "svgz", "jxl",
];

/// Supported video extensions (lowercase, without leading dot).
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "flv", "mpg", "mpeg", "ts", "mts", "m2ts",
    "3gp", "ogv",
];

/// Supported camera RAW extensions (lowercase, without leading dot).
pub const RAW_EXTENSIONS: &[&str] = &[
    "arw", "cr2", "cr3", "nef", "nrw", "dng", "raf", "orf", "rw2", "pef", "srw", "erf", "mrw",
    "3fr", "iiq", "sr2", "srf", "kdc", "dcr",
];

/// High-level media category for a directory entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaKind {
    #[default]
    Image,
    Raw,
    Video,
}

/// Top-level media filter shown above the thumbnail strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MediaFilter {
    #[default]
    All,
    ImagesOnly,
    RawOnly,
    VideosOnly,
}

impl MediaFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::ImagesOnly => "仅图片",
            Self::RawOnly => "仅RAW",
            Self::VideosOnly => "仅视频",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SortBy {
    #[default]
    Name,
    Modified,
    Size,
    Extension,
}

impl SortBy {
    pub fn next(self) -> Self {
        match self {
            Self::Name => Self::Modified,
            Self::Modified => Self::Size,
            Self::Size => Self::Extension,
            Self::Extension => Self::Name,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "名称",
            Self::Modified => "修改时间",
            Self::Size => "大小",
            Self::Extension => "类型",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ImageEntry {
    pub path: PathBuf,
    pub name: String,
    pub name_lower: String,
    pub ext: String,
    pub size_bytes: u64,
    pub modified: Option<SystemTime>,
}

impl ImageEntry {
    /// Returns the media kind inferred from the pre-lowercased extension (`self.ext`), with zero allocation.
    pub fn kind(&self) -> MediaKind {
        if VIDEO_EXTENSIONS.contains(&self.ext.as_str()) {
            MediaKind::Video
        } else if RAW_EXTENSIONS.contains(&self.ext.as_str()) {
            MediaKind::Raw
        } else {
            MediaKind::Image
        }
    }

    /// Returns `true` if this entry is a supported video file.
    pub fn is_video(&self) -> bool {
        self.kind() == MediaKind::Video
    }

    /// Returns `true` if this entry is a camera RAW file.
    pub fn is_raw(&self) -> bool {
        self.kind() == MediaKind::Raw
    }

    /// Returns `true` if this entry is a normal raster/vector image or camera RAW photo.
    pub fn is_any_image(&self) -> bool {
        !self.is_video()
    }
}

pub fn is_supported_image(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    SUPPORTED_EXTENSIONS.contains(&lower.as_str())
}

pub fn is_supported_raw(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    RAW_EXTENSIONS.contains(&lower.as_str())
}

pub fn is_supported_video(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    VIDEO_EXTENSIONS.contains(&lower.as_str())
}

pub fn media_kind(path: &Path) -> Option<MediaKind> {
    let ext = path.extension().and_then(|e| e.to_str())?;
    let lower = ext.to_ascii_lowercase();
    if SUPPORTED_EXTENSIONS.contains(&lower.as_str()) {
        Some(MediaKind::Image)
    } else if RAW_EXTENSIONS.contains(&lower.as_str()) {
        Some(MediaKind::Raw)
    } else if VIDEO_EXTENSIONS.contains(&lower.as_str()) {
        Some(MediaKind::Video)
    } else {
        None
    }
}

pub fn is_supported_media(path: &Path) -> bool {
    media_kind(path).is_some()
}

/// Scans `dir` for supported image and video files (non-recursive) and sorts them.
pub fn scan_directory(dir: &Path, sort_by: SortBy, desc: bool) -> Vec<ImageEntry> {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        let path = item.path();
        if !is_supported_media(&path) {
            continue;
        }
        let Ok(meta) = item.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let name_lower = name.to_lowercase();
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        entries.push(ImageEntry {
            path,
            name,
            name_lower,
            ext,
            size_bytes: meta.len(),
            modified: meta.modified().ok(),
        });
    }

    sort_entries(&mut entries, sort_by, desc);
    entries
}

/// Filters `all` by high-level `media_filter`, `show_raw`, and optional lowercased `ext_filter`, then sorts.
/// Explicit `ext_filter` or `MediaFilter::RawOnly` bypasses `show_raw` so users can still inspect RAW on demand.
pub fn filter_and_sort_entries(
    all: &[ImageEntry],
    media_filter: MediaFilter,
    show_raw: bool,
    ext_filter: Option<&str>,
    sort_by: SortBy,
    desc: bool,
) -> Vec<ImageEntry> {
    let mut out: Vec<ImageEntry> = all
        .iter()
        .filter(|e| match ext_filter {
            Some(ext) => e.ext == ext,
            None => match media_filter {
                MediaFilter::All => show_raw || !e.is_raw(),
                MediaFilter::ImagesOnly => e.is_any_image() && (show_raw || !e.is_raw()),
                MediaFilter::RawOnly => e.is_raw(),
                MediaFilter::VideosOnly => e.is_video(),
            },
        })
        .cloned()
        .collect();
    sort_entries(&mut out, sort_by, desc);
    out
}

/// Summarizes available extensions and file counts inside `entries` (sorted by count desc, then name).
pub fn summarize_extensions(entries: &[ImageEntry]) -> Vec<(String, usize)> {
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for e in entries {
        *counts.entry(e.ext.clone()).or_insert(0) += 1;
    }
    let mut list: Vec<(String, usize)> = counts.into_iter().collect();
    list.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| natural_cmp(&a.0, &b.0)));
    list
}

pub fn sort_entries(entries: &mut [ImageEntry], sort_by: SortBy, desc: bool) {
    entries.sort_unstable_by(|a, b| {
        let ord = match sort_by {
            SortBy::Name => natural_cmp(&a.name_lower, &b.name_lower),
            SortBy::Modified => a
                .modified
                .cmp(&b.modified)
                .then_with(|| natural_cmp(&a.name_lower, &b.name_lower)),
            SortBy::Size => a
                .size_bytes
                .cmp(&b.size_bytes)
                .then_with(|| natural_cmp(&a.name_lower, &b.name_lower)),
            SortBy::Extension => a
                .ext
                .cmp(&b.ext)
                .then_with(|| natural_cmp(&a.name_lower, &b.name_lower)),
        };
        if desc { ord.reverse() } else { ord }
    });
}

/// Pure-Rust Windows Explorer-style natural comparison (`img2` < `img10`).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ia = a.bytes().peekable();
    let mut ib = b.bytes().peekable();

    loop {
        match (ia.peek().copied(), ib.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                // Skip leading zeros while tracking run length for tie-breaking.
                let mut za = 0usize;
                while ia.peek().copied() == Some(b'0') {
                    ia.next();
                    za += 1;
                }
                let mut zb = 0usize;
                while ib.peek().copied() == Some(b'0') {
                    ib.next();
                    zb += 1;
                }

                // Compare numeric chunks without overflow.
                let mut da = Vec::new();
                while let Some(d) = ia.peek().copied() {
                    if d.is_ascii_digit() {
                        da.push(d);
                        ia.next();
                    } else {
                        break;
                    }
                }
                let mut db = Vec::new();
                while let Some(d) = ib.peek().copied() {
                    if d.is_ascii_digit() {
                        db.push(d);
                        ib.next();
                    } else {
                        break;
                    }
                }

                let len_ord = da.len().cmp(&db.len());
                if len_ord != Ordering::Equal {
                    return len_ord;
                }
                let dig_ord = da.cmp(&db);
                if dig_ord != Ordering::Equal {
                    return dig_ord;
                }
                let zero_ord = za.cmp(&zb);
                if zero_ord != Ordering::Equal {
                    return zero_ord;
                }
            }
            (Some(ca), Some(cb)) => {
                let ord = ca.cmp(&cb);
                if ord != Ordering::Equal {
                    return ord;
                }
                ia.next();
                ib.next();
            }
        }
    }
}

pub fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.2} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_sort_orders_numbers_logically() {
        let mut names = vec!["img10.png", "img2.png", "img1.png", "img02.png", "img20.png"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            vec!["img1.png", "img2.png", "img02.png", "img10.png", "img20.png"]
        );
    }

    #[test]
    fn supported_extensions_match_case_insensitively() {
        assert!(is_supported_image(Path::new("C:\\test\\PHOTO.JPG")));
        assert!(is_supported_image(Path::new("vector.svgz")));
        assert!(is_supported_image(Path::new("nextgen.jxl")));
        assert!(!is_supported_image(Path::new("notes.txt")));
        assert!(!is_supported_image(Path::new("clip.mp4")));
    }

    #[test]
    fn video_and_media_helpers_classify_entries() {
        for ext in VIDEO_EXTENSIONS {
            let p = format!("C:\\clips\\sample.{}", ext.to_ascii_uppercase());
            assert!(is_supported_video(Path::new(&p)), "missing video ext: {ext}");
            assert_eq!(media_kind(Path::new(&p)), Some(MediaKind::Video));
            assert!(is_supported_media(Path::new(&p)));
            assert!(!is_supported_image(Path::new(&p)));
        }
        assert_eq!(media_kind(Path::new("photo.png")), Some(MediaKind::Image));
        assert_eq!(media_kind(Path::new("readme.md")), None);
        assert!(!is_supported_media(Path::new("readme.md")));

        let video_entry = ImageEntry {
            path: PathBuf::from("demo.MP4"),
            name: "demo.MP4".to_string(),
            name_lower: "demo.mp4".to_string(),
            ext: "mp4".to_string(),
            size_bytes: 42,
            modified: None,
        };
        assert_eq!(video_entry.kind(), MediaKind::Video);
        assert!(video_entry.is_video());

        let img_entry = ImageEntry {
            path: PathBuf::from("demo.png"),
            name: "demo.png".to_string(),
            name_lower: "demo.png".to_string(),
            ext: "png".to_string(),
            size_bytes: 42,
            modified: None,
        };
        assert_eq!(img_entry.kind(), MediaKind::Image);
        assert!(!img_entry.is_video());
    }

    #[test]
    fn scan_directory_includes_images_and_videos() {
        let dir = std::env::temp_dir().join(format!("lumeview-folder-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.png"), b"img").unwrap();
        fs::write(dir.join("b.mp4"), b"vid").unwrap();
        fs::write(dir.join("c.txt"), b"txt").unwrap();

        let entries = scan_directory(&dir, SortBy::Name, false);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "a.png");
        assert_eq!(entries[0].kind(), MediaKind::Image);
        assert_eq!(entries[1].name, "b.mp4");
        assert_eq!(entries[1].kind(), MediaKind::Video);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn raw_filter_and_extension_summary_work() {
        let mk = |name: &str, ext: &str| ImageEntry {
            path: PathBuf::from(name),
            name: name.to_string(),
            name_lower: name.to_lowercase(),
            ext: ext.to_string(),
            size_bytes: 100,
            modified: None,
        };
        assert!(is_supported_raw(Path::new("DSC00516.ARW")));
        assert!(is_supported_raw(Path::new("shot.CR3")));
        assert_eq!(media_kind(Path::new("photo.nef")), Some(MediaKind::Raw));
        assert!(!is_supported_image(Path::new("photo.arw")));

        let all = vec![
            mk("a.arw", "arw"),
            mk("b.jpg", "jpg"),
            mk("c.jpg", "jpg"),
            mk("d.mp4", "mp4"),
        ];
        assert_eq!(
            filter_and_sort_entries(&all, MediaFilter::All, false, None, SortBy::Name, false).len(),
            3
        );
        assert_eq!(
            filter_and_sort_entries(&all, MediaFilter::All, true, None, SortBy::Name, false).len(),
            4
        );
        assert_eq!(
            filter_and_sort_entries(&all, MediaFilter::ImagesOnly, false, None, SortBy::Name, false)
                .len(),
            2
        );
        assert_eq!(
            filter_and_sort_entries(&all, MediaFilter::ImagesOnly, true, None, SortBy::Name, false)
                .len(),
            3
        );
        assert_eq!(
            filter_and_sort_entries(&all, MediaFilter::RawOnly, false, None, SortBy::Name, false)
                .len(),
            1
        );
        assert_eq!(
            filter_and_sort_entries(&all, MediaFilter::VideosOnly, false, None, SortBy::Name, false)
                .len(),
            1
        );
        assert_eq!(
            filter_and_sort_entries(&all, MediaFilter::All, false, Some("arw"), SortBy::Name, false)
                .len(),
            1
        );
        assert_eq!(
            filter_and_sort_entries(&all, MediaFilter::All, false, Some("jpg"), SortBy::Name, false)
                .len(),
            2
        );
        let summary = summarize_extensions(&all);
        assert_eq!(summary[0], ("jpg".to_string(), 2));
    }
}
