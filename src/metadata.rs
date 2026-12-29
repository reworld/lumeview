use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default)]
pub struct ImageMetadata {
    pub format_name: String,
    pub orig_width: u32,
    pub orig_height: u32,
    pub display_width: u32,
    pub display_height: u32,
    pub color_type: String,
    pub has_alpha: bool,
    pub frame_count: usize,
    pub is_animated: bool,
    pub decode_ms: f32,
    pub downscaled_for_gpu: bool,
    pub modified_text: String,
    pub exif: Vec<(String, String)>,
    pub ai_prompt: Vec<(String, String)>,
}

impl ImageMetadata {
    pub fn megapixels(&self) -> f32 {
        (self.orig_width as f32 * self.orig_height as f32) / 1_000_000.0
    }
}

/// Reads EXIF orientation (1..=8), defaulting to 1 if missing/unreadable.
pub fn read_exif_orientation(path: &Path) -> u32 {
    let Ok(file) = File::open(path) else {
        return 1;
    };
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut reader) else {
        return 1;
    };
    exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .filter(|&v| (1..=8).contains(&v))
        .unwrap_or(1)
}

/// Parses human-readable EXIF fields for the inspector drawer.
pub fn read_exif_fields(path: &Path) -> Vec<(String, String)> {
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let mut reader = BufReader::with_capacity(128 * 1024, file);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut reader) else {
        return Vec::new();
    };

    let tags: &[(exif::Tag, &str)] = &[
        (exif::Tag::Make, "相机品牌"),
        (exif::Tag::Model, "相机型号"),
        (exif::Tag::LensModel, "镜头"),
        (exif::Tag::DateTimeOriginal, "拍摄时间"),
        (exif::Tag::FocalLength, "焦距"),
        (exif::Tag::FocalLengthIn35mmFilm, "等效焦距"),
        (exif::Tag::FNumber, "光圈"),
        (exif::Tag::ExposureTime, "快门"),
        (exif::Tag::PhotographicSensitivity, "ISO"),
        (exif::Tag::ExposureBiasValue, "曝光补偿"),
        (exif::Tag::Flash, "闪光灯"),
        (exif::Tag::WhiteBalance, "白平衡"),
        (exif::Tag::ColorSpace, "色彩空间"),
        (exif::Tag::Software, "软件"),
        (exif::Tag::Orientation, "方向"),
    ];

    let mut out = Vec::new();
    for &(tag, label) in tags {
        if let Some(field) = exif.get_field(tag, exif::In::PRIMARY) {
            let val = field
                .display_value()
                .with_unit(&exif)
                .to_string()
                .trim()
                .trim_matches('"')
                .to_string();
            if !val.is_empty() {
                out.push((label.to_string(), val));
            }
        }
    }

    // GPS coordinates if present
    if let (Some(lat), Some(lat_ref), Some(lon), Some(lon_ref)) = (
        exif.get_field(exif::Tag::GPSLatitude, exif::In::PRIMARY),
        exif.get_field(exif::Tag::GPSLatitudeRef, exif::In::PRIMARY),
        exif.get_field(exif::Tag::GPSLongitude, exif::In::PRIMARY),
        exif.get_field(exif::Tag::GPSLongitudeRef, exif::In::PRIMARY),
    ) {
        let lat_s = lat.display_value().to_string();
        let lon_s = lon.display_value().to_string();
        let lr = lat_ref.display_value().to_string();
        let lo = lon_ref.display_value().to_string();
        out.push((
            "GPS".to_string(),
            format!(
                "{} {}, {} {}",
                lat_s.trim(),
                lr.trim().trim_matches('"'),
                lon_s.trim(),
                lo.trim().trim_matches('"')
            ),
        ));
    }

    out
}

/// Extracts PNG text metadata chunks (e.g., Stable Diffusion / ComfyUI / NovelAI prompts).
pub fn read_png_text_metadata(path: &Path) -> Vec<(String, String)> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext != "png" && ext != "apng" {
        return Vec::new();
    }
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let decoder = png::Decoder::new(BufReader::with_capacity(64 * 1024, file));
    let Ok(reader) = decoder.read_info() else {
        return Vec::new();
    };
    let info = reader.info();
    let mut out = Vec::new();

    for chunk in &info.uncompressed_latin1_text {
        let k = chunk.keyword.trim();
        let v = chunk.text.trim();
        if !k.is_empty() && !v.is_empty() {
            out.push((k.to_string(), truncate_meta(v, 1600)));
        }
    }
    for chunk in &info.compressed_latin1_text {
        if let Ok(text) = chunk.get_text() {
            let k = chunk.keyword.trim();
            let v = text.trim();
            if !k.is_empty() && !v.is_empty() {
                out.push((k.to_string(), truncate_meta(v, 1600)));
            }
        }
    }
    for chunk in &info.utf8_text {
        if let Ok(text) = chunk.get_text() {
            let k = chunk.keyword.trim();
            let v = text.trim();
            if !k.is_empty() && !v.is_empty() {
                out.push((k.to_string(), truncate_meta(v, 1600)));
            }
        }
    }
    out
}

fn truncate_meta(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push_str("…");
        out
    }
}

pub fn format_system_time_utc(t: Option<SystemTime>) -> String {
    let Some(t) = t else {
        return "—".to_string();
    };
    let Ok(dur) = t.duration_since(UNIX_EPOCH) else {
        return "—".to_string();
    };
    let secs = dur.as_secs() as i64;
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let hour = tod / 3600;
    let min = (tod % 3600) / 60;
    let sec = tod % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02}:{sec:02} UTC")
}

/// Howard Hinnant's branch-free civil date algorithm (days since 1970-01-01).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}
