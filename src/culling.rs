//! Photo culling file operations: batch export/archive (with optional RAW+JPG companion sync),
//! standard XMP sidecar rating (`xmp:Rating`), and safe stem-preserving rename.

use anyhow::{Context, Result, anyhow};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TransferSummary {
    pub transferred: usize,
    pub raw_transferred: usize,
    pub skipped: usize,
    pub failed: usize,
}

/// Copies or moves each `(primary, optional_companion_raw)` into `dest_dir`.
///
/// Existing files at destination are skipped (never silently overwritten). Cross-volume moves
/// transparently fall back from `fs::rename` to `fs::copy` + `fs::remove_file`.
pub fn transfer_files_to_dir(
    items: &[(PathBuf, Option<PathBuf>)],
    dest_dir: &Path,
    move_files: bool,
) -> Result<TransferSummary> {
    if !dest_dir.exists() {
        fs::create_dir_all(dest_dir)
            .with_context(|| format!("无法创建目标目录: {}", dest_dir.display()))?;
    }
    if !dest_dir.is_dir() {
        return Err(anyhow!("目标路径不是目录: {}", dest_dir.display()));
    }

    let mut summary = TransferSummary::default();
    for (primary, companion_raw) in items {
        match transfer_single(primary, dest_dir, move_files) {
            Ok(SingleOutcome::Done) => {
                summary.transferred += 1;
                if let Some(raw_path) = companion_raw
                    && raw_path.is_file()
                {
                    match transfer_single(raw_path, dest_dir, move_files) {
                        Ok(SingleOutcome::Done) => summary.raw_transferred += 1,
                        Ok(SingleOutcome::Skipped) => {}
                        Err(_) => summary.failed += 1,
                    }
                }
            }
            Ok(SingleOutcome::Skipped) => summary.skipped += 1,
            Err(_) => summary.failed += 1,
        }
    }
    Ok(summary)
}

enum SingleOutcome {
    Done,
    Skipped,
}

fn transfer_single(src: &Path, dest_dir: &Path, move_file: bool) -> Result<SingleOutcome> {
    static COPY_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let file_name = src
        .file_name()
        .ok_or_else(|| anyhow!("无效文件名: {}", src.display()))?;
    let dest = dest_dir.join(file_name);
    if same_path_ci(src, &dest) || dest.exists() {
        return Ok(SingleOutcome::Skipped);
    }
    if move_file && fs::rename(src, &dest).is_ok() {
        return Ok(SingleOutcome::Done);
    }
    let seq = COPY_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp_name = format!(
        ".{}.{}.{seq}.lumeview.tmp",
        file_name.to_string_lossy(),
        std::process::id()
    );
    let tmp_dest = dest_dir.join(tmp_name);
    if let Err(err) = fs::copy(src, &tmp_dest) {
        let _ = fs::remove_file(&tmp_dest);
        return Err(err.into());
    }
    if let Err(err) = fs::rename(&tmp_dest, &dest) {
        let _ = fs::remove_file(&tmp_dest);
        return Err(err.into());
    }
    if move_file && let Err(err) = fs::remove_file(src) {
        // Roll back destination if source could not be removed during cross-volume move.
        let _ = fs::remove_file(&dest);
        return Err(err.into());
    }
    Ok(SingleOutcome::Done)
}

fn same_path_ci(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

/// Writes or non-destructively updates `xmp:Rating="{rating}"` in `<stem>.xmp` beside `media_path`
/// for interoperability with Lightroom, Capture One, and Darktable.
pub fn write_xmp_rating(media_path: &Path, rating: u8) -> Result<PathBuf> {
    let rating = rating.min(5);
    let xmp_path = media_path.with_extension("xmp");
    if xmp_path.exists() {
        let content = fs::read_to_string(&xmp_path)
            .with_context(|| format!("读取已有 XMP 失败: {}", xmp_path.display()))?;
        let updated = update_xmp_rating_text(&content, rating);
        fs::write(&xmp_path, updated.as_bytes())
            .with_context(|| format!("更新 XMP 失败: {}", xmp_path.display()))?;
    } else {
        let doc = format!(
            "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"LumeView\">\n\
  <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
    <rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmp:Rating=\"{rating}\"/>\n\
  </rdf:RDF>\n\
</x:xmpmeta>\n\
<?xpacket end=\"w\"?>\n"
        );
        fs::write(&xmp_path, doc.as_bytes())
            .with_context(|| format!("写入 XMP 失败: {}", xmp_path.display()))?;
    }
    Ok(xmp_path)
}

fn update_xmp_rating_text(content: &str, rating: u8) -> String {
    // 1. Replace attribute form: xmp:Rating="N" or xmp:Rating='N'
    for (prefix, quote) in [("xmp:Rating=\"", '"'), ("xmp:Rating='", '\'')] {
        if let Some(pos) = content.find(prefix) {
            let val_start = pos + prefix.len();
            if let Some(rel_end) = content[val_start..].find(quote) {
                let mut out = String::with_capacity(content.len() + 4);
                out.push_str(&content[..val_start]);
                out.push_str(&rating.to_string());
                out.push_str(&content[val_start + rel_end..]);
                return out;
            }
        }
    }
    // 2. Replace element form: <xmp:Rating>N</xmp:Rating>
    if let Some(pos) = content.find("<xmp:Rating>") {
        let val_start = pos + "<xmp:Rating>".len();
        if let Some(rel_end) = content[val_start..].find("</xmp:Rating>") {
            let mut out = String::with_capacity(content.len() + 4);
            out.push_str(&content[..val_start]);
            out.push_str(&rating.to_string());
            out.push_str(&content[val_start + rel_end..]);
            return out;
        }
    }
    // 3. Inject attribute into existing <rdf:Description ...>
    if let Some(pos) = content.find("<rdf:Description") {
        let after = pos + "<rdf:Description".len();
        let has_ns = content.contains("xmlns:xmp=");
        let injection = if has_ns {
            format!(" xmp:Rating=\"{rating}\"")
        } else {
            format!(" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmp:Rating=\"{rating}\"")
        };
        let mut out = String::with_capacity(content.len() + injection.len());
        out.push_str(&content[..after]);
        out.push_str(&injection);
        out.push_str(&content[after..]);
        return out;
    }
    content.to_string()
}

/// Validates a new filename stem (without extension) for Windows/cross-platform safety.
pub fn validate_new_stem(raw: &str) -> Result<String> {
    let stem = raw.trim();
    if stem.is_empty() {
        return Err(anyhow!(
            "{}",
            crate::i18n::tr("文件名不能为空", "Filename cannot be empty")
        ));
    }
    if stem.ends_with('.') || stem.ends_with(' ') {
        return Err(anyhow!(
            "{}",
            crate::i18n::tr(
                "文件名不能以空格或句点结尾",
                "Filename cannot end with a space or period",
            )
        ));
    }
    if stem.chars().any(|c| {
        matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control()
    }) {
        return Err(anyhow!(
            "{}",
            crate::i18n::tr("文件名包含非法字符", "Filename contains invalid characters")
        ));
    }
    let upper = stem.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    ) {
        return Err(anyhow!(
            "{}",
            crate::i18n::tr(
                "文件名不能使用系统保留名称",
                "Filename cannot use a Windows reserved name",
            )
        ));
    }
    Ok(stem.to_string())
}

/// Safely renames `primary` (keeping its original extension) and optionally its paired RAW file.
pub fn rename_media_with_companion(
    primary: &Path,
    companion_raw: Option<&Path>,
    new_stem_raw: &str,
) -> Result<(PathBuf, Option<PathBuf>)> {
    let new_stem = validate_new_stem(new_stem_raw)?;
    let parent = primary
        .parent()
        .ok_or_else(|| anyhow!("无法定位文件所在目录"))?;
    let primary_ext = primary.extension().and_then(|e| e.to_str());
    let new_primary = match primary_ext {
        Some(ext) if !ext.is_empty() => parent.join(format!("{new_stem}.{ext}")),
        _ => parent.join(&new_stem),
    };
    if same_path_ci(primary, &new_primary) {
        return Err(anyhow!(
            "{}",
            crate::i18n::tr(
                "新文件名与当前名称相同",
                "New filename is the same as the current one"
            )
        ));
    }
    if new_primary.exists() {
        let fname = new_primary
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Err(anyhow!(
            "{}: {fname}",
            crate::i18n::tr("目标文件已存在", "Target file already exists")
        ));
    }

    let companion_plan = if let Some(raw_src) = companion_raw.filter(|p| p.is_file()) {
        let raw_ext = raw_src
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("raw");
        let raw_dst = parent.join(format!("{new_stem}.{raw_ext}"));
        if raw_dst.exists() && !same_path_ci(raw_src, &raw_dst) {
            let fname = raw_dst
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            return Err(anyhow!(
                "{}: {fname}",
                crate::i18n::tr(
                    "同名 RAW 目标文件已存在",
                    "Paired RAW target already exists"
                )
            ));
        }
        Some((raw_src.to_path_buf(), raw_dst))
    } else {
        None
    };

    fs::rename(primary, &new_primary).with_context(|| {
        format!(
            "{}: {}",
            crate::i18n::tr("重命名失败", "Rename failed"),
            primary.display()
        )
    })?;

    let renamed_raw = if let Some((raw_src, raw_dst)) = companion_plan {
        if let Err(err) = fs::rename(&raw_src, &raw_dst) {
            // Roll back primary rename if companion rename failed.
            let _ = fs::rename(&new_primary, primary);
            return Err(anyhow!(
                "{}: {err}",
                crate::i18n::tr("同步重命名 RAW 失败", "Failed to rename paired RAW")
            ));
        }
        Some(raw_dst)
    } else {
        None
    };

    Ok((new_primary, renamed_raw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let id = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "lumeview-culling-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn transfer_copies_and_moves_with_companion_raw_and_skips_existing() {
        let src = temp_dir("src");
        let dst = temp_dir("dst");
        let jpg = src.join("DSC001.JPG");
        let arw = src.join("DSC001.ARW");
        fs::write(&jpg, b"jpg-data").unwrap();
        fs::write(&arw, b"raw-data").unwrap();

        let s1 = transfer_files_to_dir(&[(jpg.clone(), Some(arw.clone()))], &dst, false).unwrap();
        assert_eq!(s1.transferred, 1);
        assert_eq!(s1.raw_transferred, 1);
        assert_eq!(s1.skipped, 0);
        assert!(dst.join("DSC001.JPG").is_file());
        assert!(dst.join("DSC001.ARW").is_file());

        // Second copy skips existing cleanly.
        let s2 = transfer_files_to_dir(&[(jpg.clone(), Some(arw.clone()))], &dst, false).unwrap();
        assert_eq!(s2.transferred, 0);
        assert_eq!(s2.skipped, 1);

        // Move into fresh folder removes originals.
        let dst2 = temp_dir("dst-move");
        let s3 = transfer_files_to_dir(&[(jpg.clone(), Some(arw.clone()))], &dst2, true).unwrap();
        assert_eq!(s3.transferred, 1);
        assert_eq!(s3.raw_transferred, 1);
        assert!(!jpg.exists());
        assert!(!arw.exists());
        assert!(dst2.join("DSC001.JPG").is_file());
        assert!(dst2.join("DSC001.ARW").is_file());

        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(&dst);
        let _ = fs::remove_dir_all(&dst2);
    }

    #[test]
    fn write_xmp_rating_creates_and_updates_without_clobbering_existing_tags() {
        let dir = temp_dir("xmp");
        let photo = dir.join("DSC002.JPG");
        fs::write(&photo, b"jpg").unwrap();

        let xmp = write_xmp_rating(&photo, 5).unwrap();
        let text = fs::read_to_string(&xmp).unwrap();
        assert!(text.contains("xmp:Rating=\"5\""));

        // Preserve existing Lightroom/Darktable fields when updating.
        let custom = "<x:xmpmeta><rdf:RDF><rdf:Description crs:Exposure2012=\"+0.50\" xmp:Rating=\"2\"/></rdf:RDF></x:xmpmeta>";
        fs::write(&xmp, custom).unwrap();
        write_xmp_rating(&photo, 5).unwrap();
        let updated = fs::read_to_string(&xmp).unwrap();
        assert!(updated.contains("crs:Exposure2012=\"+0.50\""));
        assert!(updated.contains("xmp:Rating=\"5\""));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_validates_stem_and_syncs_companion_raw() {
        assert!(validate_new_stem("").is_err());
        assert!(validate_new_stem("bad:name").is_err());
        assert!(validate_new_stem("CON").is_err());
        assert_eq!(validate_new_stem("  西湖日落_01 ").unwrap(), "西湖日落_01");

        let dir = temp_dir("rename");
        let jpg = dir.join("DSC009.JPG");
        let arw = dir.join("DSC009.ARW");
        fs::write(&jpg, b"jpg").unwrap();
        fs::write(&arw, b"raw").unwrap();

        let (new_jpg, new_arw) = rename_media_with_companion(&jpg, Some(&arw), "西湖_01").unwrap();
        assert_eq!(new_jpg, dir.join("西湖_01.JPG"));
        assert_eq!(new_arw, Some(dir.join("西湖_01.ARW")));
        assert!(new_jpg.is_file());
        assert!(dir.join("西湖_01.ARW").is_file());
        assert!(!jpg.exists());
        assert!(!arw.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
