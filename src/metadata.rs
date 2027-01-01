use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub const HISTOGRAM_BINS: usize = 64;

/// 64-bin RGB + Rec.709 luminance histogram computed once on the background decode thread.
#[derive(Debug, Clone)]
pub struct ImageHistogram {
    pub r: [u32; HISTOGRAM_BINS],
    pub g: [u32; HISTOGRAM_BINS],
    pub b: [u32; HISTOGRAM_BINS],
    pub luma: [u32; HISTOGRAM_BINS],
    pub max_count: u32,
}

/// Computes a 64-bin histogram from BGRA8 pixels, striding on huge images so it stays sub-millisecond.
pub fn compute_bgra_histogram(bgra: &[u8]) -> ImageHistogram {
    let mut r = [0u32; HISTOGRAM_BINS];
    let mut g = [0u32; HISTOGRAM_BINS];
    let mut b = [0u32; HISTOGRAM_BINS];
    let mut luma = [0u32; HISTOGRAM_BINS];

    let pixel_count = bgra.len() / 4;
    let stride_px = (pixel_count / 250_000).max(1);
    let step_bytes = stride_px * 4;
    let mut idx = 0usize;
    while idx + 4 <= bgra.len() {
        let bv = bgra[idx] as usize;
        let gv = bgra[idx + 1] as usize;
        let rv = bgra[idx + 2] as usize;
        let lv = (rv * 54 + gv * 183 + bv * 19) >> 8; // Rec.709 luma approximation
        r[rv >> 2] += 1;
        g[gv >> 2] += 1;
        b[bv >> 2] += 1;
        luma[(lv.min(255)) >> 2] += 1;
        idx += step_bytes;
    }

    let max_count = r
        .iter()
        .chain(g.iter())
        .chain(b.iter())
        .chain(luma.iter())
        .copied()
        .max()
        .unwrap_or(1)
        .max(1);

    ImageHistogram {
        r,
        g,
        b,
        luma,
        max_count,
    }
}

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
    pub frames_truncated: bool,
    pub decode_ms: f32,
    pub downscaled_for_gpu: bool,
    pub raw_is_preview: bool,
    pub raw_preview_dims: Option<(u32, u32)>,
    pub modified_text: String,
    pub icc_profile_name: Option<String>,
    pub exif: Vec<(String, String)>,
    pub histogram: Option<Arc<ImageHistogram>>,
}

impl ImageMetadata {
    pub fn megapixels(&self) -> f32 {
        (self.orig_width as f32 * self.orig_height as f32) / 1_000_000.0
    }
}

/// Single-pass EXIF extraction result so `decode_full` never opens a file twice for EXIF.
#[derive(Debug, Clone)]
pub struct ExifSummary {
    pub orientation: u32,
    pub sensor_dims: Option<(u32, u32)>,
    pub fields: Vec<(String, String)>,
}

impl Default for ExifSummary {
    fn default() -> Self {
        Self {
            orientation: 1,
            sensor_dims: None,
            fields: Vec::new(),
        }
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

/// Scans JPEG marker headers strictly up to `SOS` (`0xFF 0xDA`) and returns the `Exif\0\0`
/// TIFF payload if present, avoiding scanning megabytes of entropy-coded scan data.
fn extract_jpeg_exif_tiff_slice(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut pos = 2usize;
    while pos + 2 <= bytes.len() {
        if bytes[pos] != 0xFF {
            return None;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            return None;
        }
        let marker = bytes[pos];
        pos += 1;
        if marker == 0xDA || marker == 0xD9 {
            return None;
        }
        if matches!(marker, 0x01 | 0xD0..=0xD7) {
            continue;
        }
        if pos + 2 > bytes.len() {
            return None;
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            return None;
        }
        let payload = &bytes[pos + 2..pos + seg_len];
        if marker == 0xE1 && payload.len() > 6 && &payload[..6] == b"Exif\0\0" {
            return Some(&payload[6..]);
        }
        pos += seg_len;
    }
    None
}

/// Parses orientation, human-readable EXIF fields, and true sensor dimensions from an in-memory header slice.
pub fn read_exif_summary_from_bytes(bytes: &[u8]) -> ExifSummary {
    let reader = exif::Reader::new();
    let parsed = if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let Some(tiff) = extract_jpeg_exif_tiff_slice(bytes) else {
            return ExifSummary::default();
        };
        reader.read_raw(tiff.to_vec())
    } else {
        let mut cursor = std::io::Cursor::new(bytes);
        reader.read_from_container(&mut cursor)
    };
    let Ok(exif) = parsed else {
        return ExifSummary::default();
    };
    parse_exif_summary_from_exif(&exif)
}

/// Parses orientation, human-readable EXIF fields, and true sensor dimensions in a single file open.
pub fn read_exif_summary(path: &Path) -> ExifSummary {
    let Ok(file) = File::open(path) else {
        return ExifSummary::default();
    };
    let mut reader = BufReader::with_capacity(128 * 1024, file);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut reader) else {
        return ExifSummary::default();
    };
    parse_exif_summary_from_exif(&exif)
}

fn parse_exif_summary_from_exif(exif: &exif::Exif) -> ExifSummary {
    let orientation = exif
        .get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .filter(|&v| (1..=8).contains(&v))
        .unwrap_or(1);

    let sensor_w = exif
        .get_field(exif::Tag::PixelXDimension, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .or_else(|| {
            exif.get_field(exif::Tag::ImageWidth, exif::In::PRIMARY)
                .and_then(|f| f.value.get_uint(0))
        });
    let sensor_h = exif
        .get_field(exif::Tag::PixelYDimension, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .or_else(|| {
            exif.get_field(exif::Tag::ImageLength, exif::In::PRIMARY)
                .and_then(|f| f.value.get_uint(0))
        });
    let sensor_dims = match (sensor_w, sensor_h) {
        (Some(w), Some(h)) if w > 0 && h > 0 => {
            if matches!(orientation, 5..=8) {
                Some((h, w))
            } else {
                Some((w, h))
            }
        }
        _ => None,
    };

    let tags: &[(exif::Tag, &str, &str)] = &[
        (exif::Tag::Make, "相机品牌", "Make"),
        (exif::Tag::Model, "相机型号", "Model"),
        (exif::Tag::LensModel, "镜头", "Lens"),
        (exif::Tag::DateTimeOriginal, "拍摄时间", "Date Taken"),
        (exif::Tag::FocalLength, "焦距", "Focal Length"),
        (exif::Tag::FocalLengthIn35mmFilm, "等效焦距", "35mm Equiv"),
        (exif::Tag::FNumber, "光圈", "Aperture"),
        (exif::Tag::ExposureTime, "快门", "Shutter"),
        (exif::Tag::PhotographicSensitivity, "ISO", "ISO"),
        (exif::Tag::ExposureBiasValue, "曝光补偿", "Exposure Bias"),
        (exif::Tag::Flash, "闪光灯", "Flash"),
        (exif::Tag::WhiteBalance, "白平衡", "White Balance"),
        (exif::Tag::ColorSpace, "色彩空间", "Color Space"),
        (exif::Tag::Software, "软件", "Software"),
        (exif::Tag::Orientation, "方向", "Orientation"),
    ];

    let mut fields = Vec::new();
    for &(tag, zh, en) in tags {
        let label = crate::i18n::tr(zh, en);
        if let Some(field) = exif.get_field(tag, exif::In::PRIMARY) {
            let val = field
                .display_value()
                .with_unit(exif)
                .to_string()
                .trim()
                .trim_matches('"')
                .to_string();
            if !val.is_empty() {
                fields.push((label.to_string(), val));
            }
        }
    }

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
        fields.push((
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

    ExifSummary {
        orientation,
        sensor_dims,
        fields,
    }
}

/// Formats a `SystemTime` in the user's local timezone on Windows (with UTC fallback elsewhere).
pub fn format_system_time_local(t: Option<SystemTime>) -> String {
    let Some(t) = t else {
        return "—".to_string();
    };
    #[cfg(windows)]
    if let Some(local) = format_windows_local_time(t) {
        return local;
    }
    format_system_time_utc(Some(t))
}

#[cfg(windows)]
fn format_windows_local_time(t: SystemTime) -> Option<String> {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct WinSystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FileTimeToLocalFileTime(lp_file_time: *const FileTime, lp_local: *mut FileTime) -> i32;
        fn FileTimeToSystemTime(lp_file_time: *const FileTime, lp_sys: *mut WinSystemTime) -> i32;
    }

    let dur = t.duration_since(UNIX_EPOCH).ok()?;
    // Windows FILETIME epoch is 1601-01-01, 11_644_473_600 seconds before 1970-01-01, in 100ns ticks.
    let ticks = (dur.as_secs().checked_add(11_644_473_600)?)
        .checked_mul(10_000_000)?
        .checked_add((dur.subsec_nanos() / 100) as u64)?;
    let utc_ft = FileTime {
        low: ticks as u32,
        high: (ticks >> 32) as u32,
    };
    let mut local_ft = FileTime { low: 0, high: 0 };
    let mut st = WinSystemTime::default();
    unsafe {
        if FileTimeToLocalFileTime(&utc_ft, &mut local_ft) == 0 {
            return None;
        }
        if FileTimeToSystemTime(&local_ft, &mut st) == 0 {
            return None;
        }
    }
    Some(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        st.year, st.month, st.day, st.hour, st.minute, st.second
    ))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn histogram_counts_bgra_channels_and_luma() {
        // 2 pure-red pixels (BGRA: 0, 0, 255, 255) + 1 pure-white pixel
        let bgra = [0, 0, 255, 255, 0, 0, 255, 255, 255, 255, 255, 255];
        let h = compute_bgra_histogram(&bgra);
        assert_eq!(h.r[63], 3);
        assert_eq!(h.g[0], 2);
        assert_eq!(h.g[63], 1);
        assert_eq!(h.b[0], 2);
        assert_eq!(h.b[63], 1);
        assert_eq!(h.max_count, 3);
    }

    #[test]
    fn local_and_utc_time_formatting_handle_none_and_epoch() {
        assert_eq!(format_system_time_local(None), "—");
        assert_eq!(
            format_system_time_utc(Some(UNIX_EPOCH)),
            "1970-01-01 00:00:00 UTC"
        );
        let local =
            format_system_time_local(Some(UNIX_EPOCH + std::time::Duration::from_secs(86_400)));
        assert!(local.starts_with("1970-01-0"));
    }
}
