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

/// High-level media category for a directory entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaKind {
    #[default]
    Image,
    Video,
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
        } else {
            MediaKind::Image
        }
    }

    /// Returns `true` if this entry is a supported video file.
    pub fn is_video(&self) -> bool {
        self.kind() == MediaKind::Video
    }
}

pub fn is_supported_image(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    SUPPORTED_EXTENSIONS.contains(&lower.as_str())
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
}
