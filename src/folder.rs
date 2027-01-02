use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Supported image extensions (lowercase, without leading dot).
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "apng", "webp", "gif", "bmp", "dib", "tif", "tiff", "ico",
    "tga", "icb", "vda", "vst", "pnm", "ppm", "pgm", "pbm", "pam", "dds", "qoi", "ff", "hdr",
    "exr", "svg", "svgz", "jxl", "avif", "heic", "heif", "hif",
];

/// Supported video extensions (lowercase, without leading dot).
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "flv", "mpg", "mpeg", "ts", "mts", "m2ts",
    "3gp", "ogv", "mxf", "f4v", "asf", "vob", "rmvb", "m3u8", "mpd",
];

/// Supported network stream URL schemes (lowercase, including `://`).
const STREAM_URL_SCHEMES: &[&str] = &[
    "http://", "https://", "rtsp://", "rtsps://", "rtmp://", "rtmps://", "mms://", "mmsh://",
];

/// Returns `true` if `raw` begins with a supported network video stream URL scheme.
pub fn is_stream_url_str(raw: &str) -> bool {
    let trimmed = raw.trim().trim_matches('"').trim();
    let lower = trimmed.to_ascii_lowercase();
    STREAM_URL_SCHEMES.iter().any(|scheme| {
        if let Some(rest) = lower.strip_prefix(scheme) {
            !rest.is_empty() && !rest.starts_with('/')
        } else {
            false
        }
    })
}

/// Returns `true` if `path` represents a network stream URL rather than a local filesystem path.
pub fn is_stream_url(path: &Path) -> bool {
    path.to_str().is_some_and(is_stream_url_str)
}

/// Returns `true` if `raw` is a network stream URL targeting a loopback host
/// (`localhost`, `127.0.0.0/8`, or `[::1]`), such as a local media proxy.
pub fn is_loopback_stream_url_str(raw: &str) -> bool {
    let trimmed = raw.trim().trim_matches('"').trim();
    if !is_stream_url_str(trimmed) {
        return false;
    }
    let Some((_, rest)) = trimmed.split_once("://") else {
        return false;
    };
    let authority = rest.split(&['/', '?', '#'][..]).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = if let Some(after_bracket) = host_port.strip_prefix('[') {
        after_bracket.split(']').next().unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    let lower = host.to_ascii_lowercase();
    if lower == "localhost" || lower == "localhost." || lower.ends_with(".localhost") {
        return true;
    }
    if let Ok(ip) = lower.parse::<std::net::Ipv4Addr>() {
        return ip.is_loopback();
    }
    if let Ok(ip) = lower.parse::<std::net::Ipv6Addr>() {
        return ip.is_loopback() || ip.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback());
    }
    false
}

/// Returns `true` if `path` is a loopback network stream URL.
pub fn is_loopback_stream_url(path: &Path) -> bool {
    path.to_str().is_some_and(is_loopback_stream_url_str)
}

/// Normalizes a user-pasted network stream URL, returning `None` if it is empty, contains control
/// characters / raw whitespace, or does not start with a supported stream scheme.
pub fn normalize_stream_url(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_matches(|c| c == '"' || c == '\'' || c == '<' || c == '>')
        .trim();
    if !is_stream_url_str(trimmed) || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    Some(trimmed.to_string())
}

/// Derives a concise, human-readable display name and inferred extension from a stream URL,
/// stripping any `user:pass@` authority credentials so secrets never appear in UI chrome.
pub fn stream_url_display_name(url: &str) -> (String, String) {
    let without_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let without_query = without_scheme
        .split(&['?', '#'][..])
        .next()
        .unwrap_or(without_scheme);
    let trimmed = without_query.trim_end_matches('/');
    let raw_authority = trimmed.split('/').next().unwrap_or(trimmed);
    let host = raw_authority.rsplit('@').next().unwrap_or(raw_authority);
    let last_seg = trimmed
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty() && *s != raw_authority);

    let ext = last_seg
        .and_then(|seg| seg.rsplit_once('.'))
        .map(|(_, e)| e.to_ascii_lowercase())
        .filter(|e| !e.is_empty() && e.len() <= 6 && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or_else(|| "url".to_string());

    let display = match last_seg {
        Some(seg) if seg.len() >= 3 && seg.contains('.') => format!("{seg} ({host})"),
        Some(seg) if !host.is_empty() => format!("{host}/{seg}"),
        _ if !host.is_empty() => host.to_string(),
        _ => url.to_string(),
    };
    (display, ext)
}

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
            Self::All => crate::i18n::tr("全部", "All"),
            Self::ImagesOnly => crate::i18n::tr("仅图片", "Images"),
            Self::RawOnly => crate::i18n::tr("仅RAW", "RAW"),
            Self::VideosOnly => crate::i18n::tr("仅视频", "Videos"),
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
            Self::Name => crate::i18n::tr("名称", "Name"),
            Self::Modified => crate::i18n::tr("修改时间", "Modified"),
            Self::Size => crate::i18n::tr("大小", "Size"),
            Self::Extension => crate::i18n::tr("类型", "Type"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ImageEntry {
    pub path: PathBuf,
    pub name: String,
    pub name_lower: String,
    pub ext: String,
    pub fav_key: String,
    pub companion_raw: Option<PathBuf>,
    pub size_bytes: u64,
    pub modified: Option<SystemTime>,
}

/// Stable normalized key for favorites lookups (case-insensitive on Windows).
pub fn fav_key_for_path(path: &Path) -> String {
    #[cfg(windows)]
    {
        path.to_string_lossy().to_lowercase()
    }
    #[cfg(not(windows))]
    {
        path.to_string_lossy().into_owned()
    }
}

/// Constructs an `ImageEntry` with precomputed lowercase name, extension, and favorite key.
pub fn make_entry(path: PathBuf, size_bytes: u64, modified: Option<SystemTime>) -> ImageEntry {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name_lower = name.to_lowercase();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let fav_key = fav_key_for_path(&path);
    ImageEntry {
        path,
        name,
        name_lower,
        ext,
        fav_key,
        companion_raw: None,
        size_bytes,
        modified,
    }
}

/// Links non-RAW images (e.g. `DSC00516.JPG`) to same-stem RAW files (e.g. `DSC00516.ARW`)
/// within the same directory so culling/delete/export/rename can optionally keep RAWs in sync.
pub fn attach_raw_companions(entries: &mut [ImageEntry]) {
    let mut raw_by_stem: std::collections::HashMap<String, PathBuf> =
        std::collections::HashMap::new();
    for e in entries.iter() {
        if e.is_raw()
            && let Some(stem) = e.path.file_stem().and_then(|s| s.to_str())
        {
            raw_by_stem
                .entry(stem.to_lowercase())
                .or_insert_with(|| e.path.clone());
        }
    }
    if raw_by_stem.is_empty() {
        return;
    }
    for e in entries.iter_mut() {
        if !e.is_raw() && !e.is_video() {
            e.companion_raw = e
                .path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|stem| raw_by_stem.get(&stem.to_lowercase()).cloned());
        } else {
            e.companion_raw = None;
        }
    }
}

impl ImageEntry {
    /// Constructs a virtual `ImageEntry` representing a network video stream URL.
    pub fn from_stream_url(url: &str) -> Self {
        let path = PathBuf::from(url);
        let (name, ext) = stream_url_display_name(url);
        let name_lower = name.to_lowercase();
        let fav_key = fav_key_for_path(&path);
        Self {
            path,
            name,
            name_lower,
            ext,
            fav_key,
            companion_raw: None,
            size_bytes: 0,
            modified: None,
        }
    }

    /// Returns `true` if this entry points to a network stream URL rather than a local file.
    pub fn is_stream(&self) -> bool {
        is_stream_url(&self.path)
    }

    /// Returns the media kind inferred from the pre-lowercased extension (`self.ext`), with zero allocation.
    pub fn kind(&self) -> MediaKind {
        if self.is_stream() || VIDEO_EXTENSIONS.contains(&self.ext.as_str()) {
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

#[inline]
fn ext_in(ext: &str, list: &[&str]) -> bool {
    list.iter().any(|&cand| ext.eq_ignore_ascii_case(cand))
}

#[cfg(test)]
pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext_in(ext, SUPPORTED_EXTENSIONS))
}

pub fn is_supported_raw(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext_in(ext, RAW_EXTENSIONS))
}

pub fn is_supported_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext_in(ext, VIDEO_EXTENSIONS))
}

pub fn media_kind(path: &Path) -> Option<MediaKind> {
    let ext = path.extension().and_then(|e| e.to_str())?;
    if ext_in(ext, SUPPORTED_EXTENSIONS) {
        Some(MediaKind::Image)
    } else if ext_in(ext, RAW_EXTENSIONS) {
        Some(MediaKind::Raw)
    } else if ext_in(ext, VIDEO_EXTENSIONS) {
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
        entries.push(make_entry(path, meta.len(), meta.modified().ok()));
    }

    attach_raw_companions(&mut entries);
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
    let mut counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for e in entries {
        *counts.entry(e.ext.as_str()).or_insert(0) += 1;
    }
    let mut list: Vec<(String, usize)> = counts
        .into_iter()
        .map(|(ext, count)| (ext.to_string(), count))
        .collect();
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

/// Pure-Rust zero-allocation Windows Explorer-style natural comparison (`img2` < `img10`).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let mut i = 0usize;
    let mut j = 0usize;

    loop {
        match (ab.get(i).copied(), bb.get(j).copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                // Skip leading zeros while tracking run length for tie-breaking.
                let z_start_a = i;
                while i < ab.len() && ab[i] == b'0' {
                    i += 1;
                }
                let za = i - z_start_a;

                let z_start_b = j;
                while j < bb.len() && bb[j] == b'0' {
                    j += 1;
                }
                let zb = j - z_start_b;

                // Compare numeric slices directly without heap allocation or integer overflow.
                let d_start_a = i;
                while i < ab.len() && ab[i].is_ascii_digit() {
                    i += 1;
                }
                let da = &ab[d_start_a..i];

                let d_start_b = j;
                while j < bb.len() && bb[j].is_ascii_digit() {
                    j += 1;
                }
                let db = &bb[d_start_b..j];

                let len_ord = da.len().cmp(&db.len());
                if len_ord != Ordering::Equal {
                    return len_ord;
                }
                let dig_ord = da.cmp(db);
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
                i += 1;
                j += 1;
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
        let mut names = vec![
            "img10.png",
            "img2.png",
            "img1.png",
            "img02.png",
            "img20.png",
        ];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            vec![
                "img1.png",
                "img2.png",
                "img02.png",
                "img10.png",
                "img20.png"
            ]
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
            assert!(
                is_supported_video(Path::new(&p)),
                "missing video ext: {ext}"
            );
            assert_eq!(media_kind(Path::new(&p)), Some(MediaKind::Video));
            assert!(is_supported_media(Path::new(&p)));
            assert!(!is_supported_image(Path::new(&p)));
        }
        assert_eq!(media_kind(Path::new("photo.png")), Some(MediaKind::Image));
        assert_eq!(media_kind(Path::new("readme.md")), None);
        assert!(!is_supported_media(Path::new("readme.md")));

        let video_entry = make_entry(PathBuf::from("demo.MP4"), 42, None);
        assert_eq!(video_entry.kind(), MediaKind::Video);
        assert!(video_entry.is_video());

        let img_entry = make_entry(PathBuf::from("demo.png"), 42, None);
        assert_eq!(img_entry.kind(), MediaKind::Image);
        assert!(!img_entry.is_video());
    }

    #[test]
    fn scan_directory_includes_images_and_videos_and_pairs_raw_companions() {
        let dir = std::env::temp_dir().join(format!("lumeview-folder-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("DSC001.JPG"), b"jpg").unwrap();
        fs::write(dir.join("DSC001.ARW"), b"raw").unwrap();
        fs::write(dir.join("b.mp4"), b"vid").unwrap();
        fs::write(dir.join("c.txt"), b"txt").unwrap();

        let entries = scan_directory(&dir, SortBy::Name, false);
        assert_eq!(entries.len(), 3);
        let jpg = entries.iter().find(|e| e.name == "DSC001.JPG").unwrap();
        assert_eq!(jpg.kind(), MediaKind::Image);
        assert_eq!(
            jpg.companion_raw.as_deref(),
            Some(dir.join("DSC001.ARW").as_path())
        );
        let arw = entries.iter().find(|e| e.name == "DSC001.ARW").unwrap();
        assert!(arw.companion_raw.is_none());
        let vid = entries.iter().find(|e| e.name == "b.mp4").unwrap();
        assert_eq!(vid.kind(), MediaKind::Video);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn raw_filter_and_extension_summary_work() {
        let mk = |name: &str| make_entry(PathBuf::from(name), 100, None);
        assert!(is_supported_raw(Path::new("DSC00516.ARW")));
        assert!(is_supported_raw(Path::new("shot.CR3")));
        assert_eq!(media_kind(Path::new("photo.nef")), Some(MediaKind::Raw));
        assert!(!is_supported_image(Path::new("photo.arw")));

        let all = vec![mk("a.arw"), mk("b.jpg"), mk("c.jpg"), mk("d.mp4")];
        assert_eq!(
            filter_and_sort_entries(&all, MediaFilter::All, false, None, SortBy::Name, false).len(),
            3
        );
        assert_eq!(
            filter_and_sort_entries(&all, MediaFilter::All, true, None, SortBy::Name, false).len(),
            4
        );
        assert_eq!(
            filter_and_sort_entries(
                &all,
                MediaFilter::ImagesOnly,
                false,
                None,
                SortBy::Name,
                false
            )
            .len(),
            2
        );
        assert_eq!(
            filter_and_sort_entries(
                &all,
                MediaFilter::ImagesOnly,
                true,
                None,
                SortBy::Name,
                false
            )
            .len(),
            3
        );
        assert_eq!(
            filter_and_sort_entries(&all, MediaFilter::RawOnly, false, None, SortBy::Name, false)
                .len(),
            1
        );
        assert_eq!(
            filter_and_sort_entries(
                &all,
                MediaFilter::VideosOnly,
                false,
                None,
                SortBy::Name,
                false
            )
            .len(),
            1
        );
        assert_eq!(
            filter_and_sort_entries(
                &all,
                MediaFilter::All,
                false,
                Some("arw"),
                SortBy::Name,
                false
            )
            .len(),
            1
        );
        assert_eq!(
            filter_and_sort_entries(
                &all,
                MediaFilter::All,
                false,
                Some("jpg"),
                SortBy::Name,
                false
            )
            .len(),
            2
        );
        let summary = summarize_extensions(&all);
        assert_eq!(summary[0], ("jpg".to_string(), 2));
    }

    #[test]
    fn stream_url_detection_and_entry_creation() {
        let mp4 = concat!("https", "://media.test/video/demo.mp4");
        let mkv = concat!("http", "://nas.local:5244/d/movie.mkv");
        let rtsp = concat!("rtsp", "://cam.local/live/stream1");
        let quoted_hls = concat!("  \"https", "://cdn.test/live/index.m3u8?token=abc\" ");
        assert!(is_stream_url_str(mp4));
        assert!(is_stream_url_str(mkv));
        assert!(is_stream_url_str(rtsp));
        assert!(is_stream_url_str(quoted_hls));
        assert!(!is_stream_url_str(r"C:\Videos\clip.mp4"));
        assert!(!is_stream_url_str(concat!("https", "://")));
        assert!(!is_stream_url_str(concat!("file", ":///C:/clip.mp4")));

        assert_eq!(
            normalize_stream_url(&format!("  \"{mp4}\"  ")).as_deref(),
            Some(mp4)
        );
        assert_eq!(normalize_stream_url("not a url"), None);

        let hls = concat!("https", "://cdn.test/hls/master.m3u8?sig=1");
        let e = ImageEntry::from_stream_url(hls);
        assert!(e.is_stream());
        assert_eq!(e.kind(), MediaKind::Video);
        assert_eq!(e.ext, "m3u8");
        assert_eq!(e.name, "master.m3u8 (cdn.test)");

        let page = ImageEntry::from_stream_url(concat!("https", "://video.test/watch?v=demo123"));
        assert!(page.is_stream());
        assert_eq!(page.kind(), MediaKind::Video);
        assert_eq!(page.ext, "url");
    }

    #[test]
    fn loopback_stream_url_detection() {
        assert!(is_loopback_stream_url_str(concat!(
            "http",
            "://127.0.0.1:18080/hls/tok?u=abc"
        )));
        assert!(is_loopback_stream_url_str(concat!(
            "http",
            "://127.0.0.2:9000/stream"
        )));
        assert!(is_loopback_stream_url_str(concat!(
            "http",
            "://localhost:3000/video.m3u8"
        )));
        assert!(is_loopback_stream_url_str(concat!(
            "http",
            "://[::1]:8080/hls/master"
        )));
        assert!(is_loopback_stream_url_str(concat!(
            "http",
            "://[0:0:0:0:0:0:0:1]:8080/hls/master"
        )));
        assert!(is_loopback_stream_url_str(concat!(
            "http",
            "://[::ffff:127.0.0.1]:8080/hls/master"
        )));
        assert!(is_loopback_stream_url_str(concat!(
            "http",
            "://localhost.:3000/video.m3u8"
        )));
        assert!(is_loopback_stream_url_str(concat!(
            "http",
            "://sub.localhost:3000/video.m3u8"
        )));
        assert!(is_loopback_stream_url_str(concat!(
            "https",
            "://user:pass@127.0.0.1:8443/live"
        )));
        assert!(!is_loopback_stream_url_str(concat!(
            "http",
            "://127.0.0.1.evil.test/a.m3u8"
        )));
        assert!(!is_loopback_stream_url_str(concat!(
            "http",
            "://localhost.evil.test/a.m3u8"
        )));
        assert!(!is_loopback_stream_url_str(concat!(
            "https",
            "://cdn.test/127.0.0.1/a.m3u8"
        )));
        assert!(!is_loopback_stream_url_str(r"C:\Videos\localhost.mp4"));
    }

    #[test]
    fn stream_url_sanitization_and_credential_stripping() {
        assert!(normalize_stream_url("https://example.com/a b.mp4").is_none());
        assert!(normalize_stream_url("https://example.com/a\0b.mp4").is_none());
        let (disp, ext) = stream_url_display_name(concat!(
            "https",
            "://alice:s3cr3t@nas.local:8443/movies/demo.mp4"
        ));
        assert!(
            !disp.contains("s3cr3t"),
            "display name leaked password: {disp}"
        );
        assert!(!disp.contains("alice"), "display name leaked user: {disp}");
        assert!(disp.contains("demo.mp4"));
        assert!(disp.contains("nas.local"));
        assert_eq!(ext, "mp4");
    }
}
