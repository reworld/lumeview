//! Lightweight, zero-dependency video probing, thumbnail extraction, and playback engine.
//!
//! Spawns `ffmpeg` / `ffprobe` subprocesses (discovered dynamically at runtime without
//! hardcoded paths) with `CREATE_NO_WINDOW` on Windows. Playback is intentionally video-only
//! (no audio library dependencies); inspect [`VideoMeta::has_audio`] in the UI to show a
//! muted / audio-present indicator.

use anyhow::{Context, Result, anyhow};
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use parking_lot::{Condvar, Mutex};
use serde::Deserialize;
use smallvec::smallvec;
use std::collections::{HashMap, VecDeque};
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Maximum number of decoded BGRA frames buffered between the decoder worker and UI thread.
const FRAME_QUEUE_CAP: usize = 2;
/// Maximum bytes retained from `ffmpeg` stderr for error diagnostics.
const MAX_STDERR_BYTES: usize = 4096;
/// Timeout applied to `ffprobe` metadata probing subprocesses.
const PROBE_TIMEOUT: Duration = Duration::from_secs(8);
/// Timeout applied to single-frame thumbnail extraction subprocesses.
const THUMB_TIMEOUT: Duration = Duration::from_secs(10);
/// Upper bound for captured `ffprobe` JSON stdout bytes.
const MAX_PROBE_STDOUT_BYTES: usize = 16 * 1024 * 1024;
/// Upper FPS cap when piping rawvideo frames to keep CPU and memory bounded.
const MAX_PLAYBACK_FPS: f64 = 60.0;
/// Fallback FPS when stream metadata does not expose a usable frame rate.
const DEFAULT_FPS: f64 = 30.0;
/// Minimum allowed playback speed multiplier.
const MIN_SPEED: f64 = 0.25;
/// Maximum allowed playback speed multiplier.
const MAX_SPEED: f64 = 4.0;
/// Minimum supported video scaling dimension (kept even).
const MIN_MAX_DIM: u32 = 64;
/// Upper safety cap for video decoding dimensions.
const HARD_MAX_DIM: u32 = 4096;
/// Maximum wait for an `ffmpeg` subprocess to exit naturally after closing stdout at EOF.
const EOF_EXIT_GRACE: Duration = Duration::from_secs(2);

/// Paths to the discovered `ffmpeg` and `ffprobe` executables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoTools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

/// Discovery source reported in the Settings UI for optional external media tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolSource {
    Custom,
    EnvVar,
    Managed,
    AppDir,
    SystemPath,
}

impl ToolSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Custom => crate::i18n::tr("自定义路径", "Custom Path"),
            Self::EnvVar => crate::i18n::tr("环境变量", "Env Var"),
            Self::Managed => crate::i18n::tr("LumeView 托管目录", "LumeView Managed"),
            Self::AppDir => crate::i18n::tr("程序同级目录", "App Directory"),
            Self::SystemPath => crate::i18n::tr("系统 PATH", "System PATH"),
        }
    }
}

/// Cached runtime capabilities probed from a discovered `ffmpeg` binary.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FfmpegCapabilities {
    pub version_line: String,
    pub has_d3d11va: bool,
    pub has_zscale_tonemap: bool,
    pub has_colorspace: bool,
}

static FFMPEG_CAPS_CACHE: LazyLock<Mutex<HashMap<PathBuf, FfmpegCapabilities>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Clears cached FFmpeg capability probes (call after installing/updating FFmpeg).
pub fn invalidate_ffmpeg_caps_cache() {
    FFMPEG_CAPS_CACHE.lock().clear();
}

/// Probes and caches `ffmpeg` version, D3D11VA hardware acceleration, and HDR tone-map filters.
pub fn probe_ffmpeg_capabilities(ffmpeg_path: &Path) -> FfmpegCapabilities {
    if let Some(cached) = FFMPEG_CAPS_CACHE.lock().get(ffmpeg_path).cloned() {
        return cached;
    }

    let timeout = Duration::from_secs(4);
    let version_line = {
        let mut cmd = new_hidden_command(ffmpeg_path);
        cmd.args(["-hide_banner", "-version"]);
        run_command_with_timeout(cmd, "ffmpeg -version", timeout, 8192)
            .ok()
            .filter(|(st, _, _)| st.success())
            .and_then(|(_, out, _)| {
                String::from_utf8_lossy(&out).lines().next().map(|l| {
                    let trimmed = l.trim();
                    trimmed
                        .split(" Copyright")
                        .next()
                        .unwrap_or(trimmed)
                        .trim()
                        .to_string()
                })
            })
            .unwrap_or_default()
    };

    let has_d3d11va = {
        let mut cmd = new_hidden_command(ffmpeg_path);
        cmd.args(["-hide_banner", "-hwaccels"]);
        run_command_with_timeout(cmd, "ffmpeg -hwaccels", timeout, 16 * 1024)
            .ok()
            .filter(|(st, _, _)| st.success())
            .is_some_and(|(_, out, _)| {
                String::from_utf8_lossy(&out)
                    .lines()
                    .any(|l| l.trim().eq_ignore_ascii_case("d3d11va"))
            })
    };

    let (has_zscale_tonemap, has_colorspace) = {
        let mut cmd = new_hidden_command(ffmpeg_path);
        cmd.args(["-hide_banner", "-filters"]);
        run_command_with_timeout(cmd, "ffmpeg -filters", timeout, 256 * 1024)
            .ok()
            .filter(|(st, _, _)| st.success())
            .map(|(_, out, _)| {
                let text = String::from_utf8_lossy(&out);
                let mut zscale = false;
                let mut tonemap = false;
                let mut colorspace = false;
                for line in text.lines() {
                    let mut parts = line.split_whitespace();
                    let _flags = parts.next();
                    if let Some(name) = parts.next() {
                        match name {
                            "zscale" => zscale = true,
                            "tonemap" => tonemap = true,
                            "colorspace" => colorspace = true,
                            _ => {}
                        }
                    }
                }
                (zscale && tonemap, colorspace)
            })
            .unwrap_or((false, false))
    };

    let caps = FfmpegCapabilities {
        version_line,
        has_d3d11va,
        has_zscale_tonemap,
        has_colorspace,
    };
    FFMPEG_CAPS_CACHE
        .lock()
        .insert(ffmpeg_path.to_path_buf(), caps.clone());
    caps
}

/// User-facing guidance displayed when `ffmpeg` / `ffprobe` cannot be located.
pub fn missing_video_tools_message() -> &'static str {
    crate::i18n::tr(
        "未找到视频引擎（libmpv 或 ffmpeg / ffprobe）。你可以在「设置 → 视频与组件」中一键下载安装，或将其加入系统 PATH / 环境变量 LUMEVIEW_FFMPEG / FFMPEG_PATH。",
        "No video engine found (libmpv or ffmpeg / ffprobe). Install one in Settings → Video & Components, or add it to PATH / LUMEVIEW_FFMPEG / FFMPEG_PATH.",
    )
}

/// Discovers `ffmpeg` and `ffprobe` without hardcoded personal paths.
///
/// Search priority:
/// 1. `override_ffmpeg` (file path to `ffmpeg` or directory containing `ffmpeg` & `ffprobe`).
/// 2. Environment variables `LUMEVIEW_FFMPEG`, then `FFMPEG_PATH`.
/// 3. Managed components directory (`%LOCALAPPDATA%\LumeView\components\ffmpeg[\bin]`).
/// 4. Directory containing the current executable (`lumeview.exe`).
/// 5. Entries in `PATH`.
pub fn find_video_tools(override_ffmpeg: Option<&str>) -> Option<VideoTools> {
    locate_video_tools_with_source(override_ffmpeg).map(|(tools, _)| tools)
}

/// Discovers `ffmpeg` and `ffprobe` along with the discovery source for the Settings UI.
pub fn locate_video_tools_with_source(
    override_ffmpeg: Option<&str>,
) -> Option<(VideoTools, ToolSource)> {
    let mut candidates: Vec<(PathBuf, ToolSource)> = Vec::new();

    if let Some(path) = override_ffmpeg.and_then(normalize_tool_path_str) {
        candidates.push((path, ToolSource::Custom));
    }
    for var in ["LUMEVIEW_FFMPEG", "FFMPEG_PATH"] {
        if let Some(val) = env::var_os(var) {
            let lossy = val.to_string_lossy();
            if let Some(path) = normalize_tool_path_str(&lossy) {
                candidates.push((path, ToolSource::EnvVar));
            }
        }
    }
    if let Some(managed) = crate::config::managed_components_dir() {
        let ff_root = managed.join("ffmpeg");
        candidates.push((ff_root.join("bin"), ToolSource::Managed));
        candidates.push((ff_root, ToolSource::Managed));
    }
    if let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push((dir.to_path_buf(), ToolSource::AppDir));
    }
    if let Some(path_var) = env::var_os("PATH") {
        for p in env::split_paths(&path_var) {
            candidates.push((p, ToolSource::SystemPath));
        }
    }

    let mut found_ffmpeg: Option<(PathBuf, ToolSource)> = None;
    let mut found_ffprobe: Option<PathBuf> = None;

    for (candidate, source) in candidates {
        if candidate.is_file() {
            let sibling_probe = sibling_tool_path(&candidate, "ffprobe");
            if is_executable_named(&candidate, "ffmpeg") {
                if let Some(probe) = sibling_probe.filter(|p| p.is_file()) {
                    let (ffmpeg, src) = found_ffmpeg.unwrap_or((candidate, source));
                    return Some((
                        VideoTools {
                            ffmpeg,
                            ffprobe: found_ffprobe.unwrap_or(probe),
                        },
                        src,
                    ));
                }
                if found_ffmpeg.is_none() {
                    found_ffmpeg = Some((candidate, source));
                }
            } else if is_executable_named(&candidate, "ffprobe") && found_ffprobe.is_none() {
                found_ffprobe = Some(candidate);
            }
        } else if candidate.is_dir() {
            let ff = find_tool_in_dir(&candidate, "ffmpeg");
            let fp = find_tool_in_dir(&candidate, "ffprobe");
            if let (Some(ffmpeg), Some(ffprobe)) = (ff.clone(), fp.clone()) {
                let (ffmpeg_final, src) = found_ffmpeg.unwrap_or((ffmpeg, source));
                return Some((
                    VideoTools {
                        ffmpeg: ffmpeg_final,
                        ffprobe: found_ffprobe.unwrap_or(ffprobe),
                    },
                    src,
                ));
            }
            if found_ffmpeg.is_none()
                && let Some(f) = ff
            {
                found_ffmpeg = Some((f, source));
            }
            if found_ffprobe.is_none() {
                found_ffprobe = fp;
            }
        }
    }

    match (found_ffmpeg, found_ffprobe) {
        (Some((ffmpeg, src)), Some(ffprobe)) => Some((VideoTools { ffmpeg, ffprobe }, src)),
        _ => None,
    }
}

fn normalize_tool_path_str(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

fn tool_file_names(base: &str) -> &'static [&'static str] {
    #[cfg(windows)]
    {
        match base {
            "ffmpeg" => &["ffmpeg.exe", "ffmpeg"],
            "ffprobe" => &["ffprobe.exe", "ffprobe"],
            _ => &[],
        }
    }
    #[cfg(not(windows))]
    {
        match base {
            "ffmpeg" => &["ffmpeg"],
            "ffprobe" => &["ffprobe"],
            _ => &[],
        }
    }
}

fn find_tool_in_dir(dir: &Path, base: &str) -> Option<PathBuf> {
    for name in tool_file_names(base) {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn sibling_tool_path(existing: &Path, target_base: &str) -> Option<PathBuf> {
    let dir = existing.parent()?;
    find_tool_in_dir(dir, target_base)
}

fn is_executable_named(path: &Path, base: &str) -> bool {
    let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    tool_file_names(base).iter().any(|expected| {
        #[cfg(windows)]
        {
            file_name.eq_ignore_ascii_case(expected)
        }
        #[cfg(not(windows))]
        {
            file_name == *expected
        }
    })
}

fn new_hidden_command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Detected HDR transfer characteristic for a video stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HdrTransfer {
    #[default]
    Sdr,
    Pq,
    Hlg,
    DolbyVision,
}

impl HdrTransfer {
    pub fn is_hdr(self) -> bool {
        !matches!(self, Self::Sdr)
    }

    pub fn badge(self) -> Option<&'static str> {
        match self {
            Self::Sdr => None,
            Self::Pq => Some("HDR10"),
            Self::Hlg => Some("HLG"),
            Self::DolbyVision => Some("DoVi"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Sdr => "SDR",
            Self::Pq => "HDR10 (PQ)",
            Self::Hlg => "HLG",
            Self::DolbyVision => "Dolby Vision",
        }
    }
}

/// Technical metadata extracted from a video container via `ffprobe` or `libmpv`.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoMeta {
    pub width: u32,
    pub height: u32,
    pub display_width: u32,
    pub display_height: u32,
    pub duration: Duration,
    pub fps: f64,
    pub codec: String,
    pub has_audio: bool,
    pub format_name: String,
    pub file_size_bytes: u64,
    pub bit_rate: Option<u64>,
    /// Normalized clockwise display rotation in degrees (`0`, `90`, `180`, `270`).
    pub rotation_degrees: i32,
    pub hdr_transfer: HdrTransfer,
    pub pix_fmt: Option<String>,
    pub color_space: Option<String>,
    pub color_primaries: Option<String>,
    pub color_transfer: Option<String>,
}

impl VideoMeta {
    /// Returns a clamped frame rate suitable for playback pacing and CFR pipe output.
    pub fn effective_fps(&self) -> f64 {
        if self.fps.is_finite() && self.fps >= 1.0 {
            self.fps.min(MAX_PLAYBACK_FPS)
        } else {
            DEFAULT_FPS
        }
    }

    pub fn is_hdr(&self) -> bool {
        self.hdr_transfer.is_hdr()
    }
}

/// Parses an `ffprobe` frame-rate string such as `"30000/1001"`, `"25/1"`, or `"29.97"`.
pub fn parse_fps(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let val = if let Some((num_s, den_s)) = s.split_once('/') {
        if den_s.contains('/') {
            return None;
        }
        let num: f64 = num_s.trim().parse().ok()?;
        let den: f64 = den_s.trim().parse().ok()?;
        if !num.is_finite() || !den.is_finite() || den <= 0.0 || num <= 0.0 {
            return None;
        }
        num / den
    } else {
        s.parse::<f64>().ok()?
    };
    if val.is_finite() && val > 0.0 && val <= 1000.0 {
        Some(val)
    } else {
        None
    }
}

/// Computes aspect-preserving, even-aligned video output dimensions within `max_dim`.
///
/// Never upscales dimensions larger than the source (except aligning a 1px edge to 2px).
pub fn compute_scaled_dims(width: u32, height: u32, max_dim: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (0, 0);
    }
    let cap_even = (max_dim.max(2) & !1).max(2);
    let longest = width.max(height);
    let (raw_w, raw_h) = if longest > cap_even {
        let scale = cap_even as f64 / longest as f64;
        (
            (width as f64 * scale).round() as u32,
            (height as f64 * scale).round() as u32,
        )
    } else {
        (width, height)
    };
    let align_even = |v: u32| -> u32 { (v & !1).clamp(2, cap_even) };
    (align_even(raw_w), align_even(raw_h))
}

#[derive(Debug, Deserialize)]
struct FfprobeOutput {
    #[serde(default)]
    streams: Vec<FfprobeStream>,
    #[serde(default)]
    format: Option<FfprobeFormat>,
}

#[derive(Debug, Deserialize)]
struct FfprobeStream {
    #[serde(default)]
    codec_type: Option<String>,
    #[serde(default)]
    codec_name: Option<String>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    sample_aspect_ratio: Option<String>,
    #[serde(default)]
    r_frame_rate: Option<String>,
    #[serde(default)]
    avg_frame_rate: Option<String>,
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    bit_rate: Option<serde_json::Value>,
    #[serde(default)]
    pix_fmt: Option<String>,
    #[serde(default)]
    color_space: Option<String>,
    #[serde(default)]
    color_primaries: Option<String>,
    #[serde(default)]
    color_transfer: Option<String>,
    #[serde(default)]
    disposition: Option<FfprobeDisposition>,
    #[serde(default)]
    tags: Option<FfprobeTags>,
    #[serde(default)]
    side_data_list: Vec<FfprobeSideData>,
}

#[derive(Debug, Deserialize)]
struct FfprobeDisposition {
    #[serde(default)]
    attached_pic: Option<i32>,
}

#[derive(Debug, Deserialize)]
struct FfprobeTags {
    #[serde(default)]
    rotate: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct FfprobeSideData {
    #[serde(default)]
    side_data_type: Option<String>,
    #[serde(default)]
    rotation: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct FfprobeFormat {
    #[serde(default)]
    format_name: Option<String>,
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    size: Option<serde_json::Value>,
    #[serde(default)]
    bit_rate: Option<serde_json::Value>,
}

fn parse_json_u64(val: &serde_json::Value) -> Option<u64> {
    match val {
        serde_json::Value::Number(n) => n.as_u64(),
        serde_json::Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

fn parse_json_i32(val: &serde_json::Value) -> Option<i32> {
    match val {
        serde_json::Value::Number(n) => n
            .as_i64()
            .map(|v| v as i32)
            .or_else(|| n.as_f64().map(|f| f.round() as i32)),
        serde_json::Value::String(s) => s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .map(|f| f.round() as i32),
        _ => None,
    }
}

fn normalize_rotation(deg: i32) -> i32 {
    let m = deg.rem_euclid(360);
    // Snap to nearest quarter turn if close, otherwise preserve normalized angle.
    match m {
        45..=134 => 90,
        135..=224 => 180,
        225..=314 => 270,
        _ => 0,
    }
}

fn parse_sar(raw: Option<&str>) -> Option<f64> {
    let s = raw?.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("n/a") {
        return None;
    }
    let (num_s, den_s) = s.split_once(':')?;
    let num: f64 = num_s.trim().parse().ok()?;
    let den: f64 = den_s.trim().parse().ok()?;
    if !num.is_finite() || !den.is_finite() || num <= 0.0 || den <= 0.0 {
        return None;
    }
    let ratio = num / den;
    if (0.25..=4.0).contains(&ratio) && (ratio - 1.0).abs() > 0.005 {
        Some(ratio)
    } else {
        None
    }
}

fn parse_duration_secs(raw: Option<&str>) -> Option<Duration> {
    let secs: f64 = raw?.trim().parse().ok()?;
    if secs.is_finite() && secs >= 0.0 {
        Some(Duration::from_secs_f64(secs))
    } else {
        None
    }
}

/// Parses JSON output from `ffprobe -v quiet -print_format json -show_format -show_streams`.
pub fn parse_ffprobe_json(json: &str, file_size_bytes: u64) -> Result<VideoMeta> {
    let parsed: FfprobeOutput =
        serde_json::from_str(json).context("解析 ffprobe JSON 元数据失败")?;

    let video_stream = parsed
        .streams
        .iter()
        .find(|s| {
            s.codec_type.as_deref() == Some("video")
                && s.disposition.as_ref().and_then(|d| d.attached_pic) != Some(1)
        })
        .or_else(|| {
            parsed
                .streams
                .iter()
                .find(|s| s.codec_type.as_deref() == Some("video"))
        })
        .ok_or_else(|| anyhow!("文件中未找到视频流"))?;

    let width = video_stream.width.unwrap_or(0);
    let height = video_stream.height.unwrap_or(0);
    if width == 0 || height == 0 {
        return Err(anyhow!("视频分辨率无效: {width}x{height}"));
    }

    let raw_rotation = video_stream
        .side_data_list
        .iter()
        .find_map(|sd| sd.rotation.as_ref().and_then(parse_json_i32))
        .or_else(|| {
            video_stream
                .tags
                .as_ref()
                .and_then(|t| t.rotate.as_ref())
                .and_then(parse_json_i32)
        })
        .unwrap_or(0);
    let rotation_degrees = normalize_rotation(raw_rotation);

    // Apply non-square pixel aspect ratio before rotating display dimensions.
    let sar_width = if let Some(sar) = parse_sar(video_stream.sample_aspect_ratio.as_deref()) {
        (width as f64 * sar).round().max(1.0) as u32
    } else {
        width
    };
    let (display_width, display_height) = if rotation_degrees == 90 || rotation_degrees == 270 {
        (height, sar_width)
    } else {
        (sar_width, height)
    };

    let has_audio = parsed
        .streams
        .iter()
        .any(|s| s.codec_type.as_deref() == Some("audio"));

    let format_duration = parsed
        .format
        .as_ref()
        .and_then(|f| parse_duration_secs(f.duration.as_deref()));
    let video_duration = parse_duration_secs(video_stream.duration.as_deref());
    // Prefer the shorter positive duration so audio-longer containers do not seek past video EOF.
    let duration = match (video_duration, format_duration) {
        (Some(v), Some(f)) if !v.is_zero() && !f.is_zero() => v.min(f),
        (Some(v), Some(f)) => {
            if !v.is_zero() {
                v
            } else {
                f
            }
        }
        (Some(v), None) => v,
        (None, Some(f)) => f,
        (None, None) => Duration::ZERO,
    };

    let fps = video_stream
        .avg_frame_rate
        .as_deref()
        .and_then(parse_fps)
        .or_else(|| video_stream.r_frame_rate.as_deref().and_then(parse_fps))
        .unwrap_or(0.0);

    let codec = video_stream
        .codec_name
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());

    let format_name = parsed
        .format
        .as_ref()
        .and_then(|f| f.format_name.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());

    let resolved_size = if file_size_bytes > 0 {
        file_size_bytes
    } else {
        parsed
            .format
            .as_ref()
            .and_then(|f| f.size.as_ref())
            .and_then(parse_json_u64)
            .unwrap_or(0)
    };

    let bit_rate = parsed
        .format
        .as_ref()
        .and_then(|f| f.bit_rate.as_ref())
        .and_then(parse_json_u64)
        .or_else(|| video_stream.bit_rate.as_ref().and_then(parse_json_u64));

    let has_dovi = video_stream.side_data_list.iter().any(|sd| {
        sd.side_data_type.as_deref().is_some_and(|t| {
            let lower = t.to_ascii_lowercase();
            lower.contains("dovi") || lower.contains("dolby vision")
        })
    });
    let color_transfer = video_stream
        .color_transfer
        .clone()
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"));
    let color_primaries = video_stream
        .color_primaries
        .clone()
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"));
    let color_space = video_stream
        .color_space
        .clone()
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"));
    let pix_fmt = video_stream
        .pix_fmt
        .clone()
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"));

    let hdr_transfer = if has_dovi {
        HdrTransfer::DolbyVision
    } else if color_transfer
        .as_deref()
        .is_some_and(|t| t.eq_ignore_ascii_case("smpte2084"))
    {
        HdrTransfer::Pq
    } else if color_transfer
        .as_deref()
        .is_some_and(|t| t.eq_ignore_ascii_case("arib-std-b67"))
    {
        HdrTransfer::Hlg
    } else {
        HdrTransfer::Sdr
    };

    Ok(VideoMeta {
        width,
        height,
        display_width,
        display_height,
        duration,
        fps,
        codec,
        has_audio,
        format_name,
        file_size_bytes: resolved_size,
        bit_rate,
        rotation_degrees,
        hdr_transfer,
        pix_fmt,
        color_space,
        color_primaries,
        color_transfer,
    })
}

/// Probes video container and stream metadata via `ffprobe`.
pub fn probe_video(path: &Path, tools: &VideoTools) -> Result<VideoMeta> {
    let file_size_bytes = fs::metadata(path)
        .with_context(|| format!("无法读取视频文件: {}", path.display()))?
        .len();

    let mut cmd = new_hidden_command(&tools.ffprobe);
    cmd.args([
        "-v",
        "quiet",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
        "-i",
    ])
    .arg(path);
    let (status, stdout, stderr_text) = run_command_with_timeout(
        cmd,
        &format!("ffprobe ({})", tools.ffprobe.display()),
        PROBE_TIMEOUT,
        MAX_PROBE_STDOUT_BYTES,
    )?;

    if !status.success() {
        let detail = stderr_text.trim();
        if detail.is_empty() {
            return Err(anyhow!(
                "ffprobe 解析失败 (状态码 {:?}): {}",
                status.code(),
                path.display()
            ));
        }
        return Err(anyhow!("ffprobe 解析失败: {detail}"));
    }

    let json = String::from_utf8(stdout).context("ffprobe 输出不是有效 UTF-8")?;
    parse_ffprobe_json(&json, file_size_bytes)
}

/// Extracts a single thumbnail frame (BGRA `RenderImage`) scaled to fit within `max_size`.
///
/// Targets `min(0.5s, duration * 0.1)` and falls back to `0.0s` if that yields no frame.
pub fn decode_video_thumbnail(
    path: &Path,
    max_size: u32,
    tools: &VideoTools,
) -> Result<Arc<RenderImage>> {
    let meta = probe_video(path, tools)?;
    let (tw, th) = compute_scaled_dims(meta.display_width, meta.display_height, max_size.max(2));
    if tw == 0 || th == 0 {
        return Err(anyhow!("无效的缩略图尺寸: {tw}x{th}"));
    }

    let dur_secs = meta.duration.as_secs_f64();
    let target_secs = if dur_secs > 0.05 {
        (dur_secs * 0.1).min(0.5)
    } else {
        0.0
    };
    let caps = if meta.is_hdr() {
        probe_ffmpeg_capabilities(&tools.ffmpeg)
    } else {
        FfmpegCapabilities::default()
    };

    let try_extract = |seek: f64| -> Result<Arc<RenderImage>> {
        if meta.is_hdr() {
            let vf_hdr = build_video_filter(tw, th, "bilinear", meta.hdr_transfer, &caps, true);
            if let Ok(img) = extract_single_frame_bgra(path, tools, seek, tw, th, &vf_hdr) {
                return Ok(img);
            }
        }
        let vf_sdr = build_video_filter(tw, th, "bilinear", HdrTransfer::Sdr, &caps, false);
        extract_single_frame_bgra(path, tools, seek, tw, th, &vf_sdr)
    };

    match try_extract(target_secs) {
        Ok(img) => Ok(img),
        Err(_first_err) if target_secs > 0.0 => try_extract(0.0),
        Err(err) => Err(err),
    }
}

/// Builds the FFmpeg `-vf` filter graph, adding HDR→SDR tone-mapping when appropriate.
pub fn build_video_filter(
    out_w: u32,
    out_h: u32,
    scale_flag: &str,
    hdr: HdrTransfer,
    caps: &FfmpegCapabilities,
    enable_tonemap: bool,
) -> String {
    if enable_tonemap && hdr.is_hdr() {
        if caps.has_zscale_tonemap {
            let trc = match hdr {
                HdrTransfer::Hlg => "arib-std-b67",
                _ => "smpte2084",
            };
            return format!(
                "scale={out_w}:{out_h}:flags={scale_flag},setsar=1,\
                 setparams=range=tv:color_primaries=bt2020:color_trc={trc}:colorspace=bt2020nc,\
                 zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,\
                 tonemap=tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=bgra"
            );
        }
        if caps.has_colorspace {
            return format!(
                "scale={out_w}:{out_h}:flags={scale_flag},setsar=1,\
                 colorspace=all=bt709:iall=bt2020:fast=1"
            );
        }
    }
    format!("scale={out_w}:{out_h}:flags={scale_flag},setsar=1")
}

fn extract_single_frame_bgra(
    path: &Path,
    tools: &VideoTools,
    seek_secs: f64,
    out_w: u32,
    out_h: u32,
    vf: &str,
) -> Result<Arc<RenderImage>> {
    let expected_len = (out_w as usize)
        .checked_mul(out_h as usize)
        .and_then(|v| v.checked_mul(4))
        .ok_or_else(|| anyhow!("缩略图尺寸溢出"))?;

    let mut cmd = new_hidden_command(&tools.ffmpeg);
    cmd.args(["-nostdin", "-nostats", "-loglevel", "error"]);
    if seek_secs > 0.0 {
        cmd.args(["-ss", &format!("{seek_secs:.6}")]);
    }
    cmd.arg("-i").arg(path).args([
        "-frames:v",
        "1",
        "-an",
        "-sn",
        "-dn",
        "-vf",
        vf,
        "-f",
        "rawvideo",
        "-pix_fmt",
        "bgra",
        "pipe:1",
    ]);

    let (status, mut stdout, stderr_text) = run_command_with_timeout(
        cmd,
        &format!("ffmpeg ({})", tools.ffmpeg.display()),
        THUMB_TIMEOUT,
        expected_len.saturating_add(1024),
    )?;

    if !status.success() {
        let detail = stderr_text.trim();
        return Err(anyhow!(
            "ffmpeg 抽取缩略图失败 ({status}): {}",
            if detail.is_empty() {
                "无错误详情"
            } else {
                detail
            }
        ));
    }

    if stdout.len() < expected_len {
        return Err(anyhow!(
            "ffmpeg 输出帧数据不完整: 期望 {} 字节，实际 {} 字节",
            expected_len,
            stdout.len()
        ));
    }
    stdout.truncate(expected_len);

    let bgra = RgbaImage::from_raw(out_w, out_h, stdout)
        .ok_or_else(|| anyhow!("缩略图像素缓冲尺寸异常"))?;
    Ok(Arc::new(RenderImage::new(smallvec![Frame::new(bgra)])))
}

fn run_command_with_timeout(
    mut cmd: Command,
    program_label: &str,
    timeout: Duration,
    max_stdout_bytes: usize,
) -> Result<(std::process::ExitStatus, Vec<u8>, String)> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .with_context(|| format!("无法启动 {program_label}"))?;

    let stdout_handle = child
        .stdout
        .take()
        .map(|s| spawn_bounded_stdout_drain(s, max_stdout_bytes));
    let stderr_handle = child.stderr.take().map(spawn_stderr_drain);

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    if let Some(h) = stdout_handle {
                        let _ = h.join();
                    }
                    if let Some(h) = stderr_handle {
                        let _ = h.join();
                    }
                    return Err(anyhow!(
                        "{program_label} 执行超时 (>{:.0}s)",
                        timeout.as_secs_f64()
                    ));
                }
                thread::sleep(Duration::from_millis(15));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                if let Some(h) = stdout_handle {
                    let _ = h.join();
                }
                if let Some(h) = stderr_handle {
                    let _ = h.join();
                }
                return Err(anyhow!("等待 {program_label} 失败: {e}"));
            }
        }
    };

    let stdout = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    Ok((status, stdout, stderr))
}

fn spawn_bounded_stdout_drain(
    mut stdout: impl Read + Send + 'static,
    max_bytes: usize,
) -> JoinHandle<Vec<u8>> {
    thread::Builder::new()
        .name("lumeview-cmd-stdout".to_string())
        .spawn(move || {
            let mut captured = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                match stdout.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        if captured.len() < max_bytes {
                            let remain = max_bytes - captured.len();
                            captured.extend_from_slice(&chunk[..n.min(remain)]);
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            captured
        })
        .unwrap_or_else(|_| thread::spawn(Vec::new))
}

/// Result returned by [`VideoPlayer::poll_frame`].
#[derive(Debug, Default)]
pub struct VideoPollUpdate {
    /// Newly presented frame (if playback advanced or a seek frame arrived).
    pub new_frame: Option<Arc<RenderImage>>,
    /// Previously presented frames that the UI should release via `cx.drop_image`.
    pub dropped_images: Vec<Arc<RenderImage>>,
    /// `true` once playback reaches end-of-file while looping is disabled.
    pub eof: bool,
    /// Latest decode error message, if any.
    pub error: Option<String>,
    /// Current playback timestamp.
    pub position: Duration,
    /// Dimensions `(width, height)` of the active frame (`(0, 0)` before the first frame).
    pub frame_size: (u32, u32),
}

struct DecodedVideoFrame {
    generation: u64,
    pts: Duration,
    width: u32,
    height: u32,
    image: Arc<RenderImage>,
}

struct DecodeRequest {
    generation: u64,
    start_pos: Duration,
    out_w: u32,
    out_h: u32,
}

struct SharedState {
    generation: AtomicU64,
    shutdown: AtomicBool,
    hwaccel_active: AtomicBool,
    tonemap_active: AtomicBool,
    active_child: Mutex<Option<(u64, Child)>>,
    inner: Mutex<SharedInner>,
    wake_worker: Condvar,
}

struct SharedInner {
    pending_request: Option<DecodeRequest>,
    queue: VecDeque<DecodedVideoFrame>,
    /// Generation that reached EOF after emitting zero or more frames.
    eof_gen: Option<(u64, usize)>,
    /// Error produced for a generation.
    error: Option<(u64, String)>,
}

impl SharedState {
    fn kill_active_child(&self) {
        if let Some((_, child)) = self.active_child.lock().as_mut() {
            let _ = child.kill();
        }
    }

    fn take_and_reap_child(&self) {
        let child_opt = self.active_child.lock().take();
        if let Some((_, mut child)) = child_opt {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn request_stream(&self, start_pos: Duration, out_w: u32, out_h: u32) -> u64 {
        let next_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut inner = self.inner.lock();
            inner.queue.clear();
            inner.eof_gen = None;
            inner.error = None;
            inner.pending_request = Some(DecodeRequest {
                generation: next_gen,
                start_pos,
                out_w,
                out_h,
            });
        }
        // Wake waiting worker right after dropping `inner` lock, then kill active ffmpeg.
        self.wake_worker.notify_all();
        self.kill_active_child();
        next_gen
    }
}

/// Lightweight streaming video player backed by a single `ffmpeg` rawvideo BGRA pipe.
///
/// Designed for both single-media viewing and multi-video comparison views. Dropping a
/// `VideoPlayer` synchronously kills the active `ffmpeg` child process and joins its
/// background worker thread so no zombie subprocesses remain.
///
/// Note: Playback is intentionally video-only (no audio output dependency). Use
/// `meta().has_audio` to show a muted/audio badge in the UI.
pub struct VideoPlayer {
    path: PathBuf,
    #[cfg(test)]
    tools: VideoTools,
    meta: VideoMeta,
    max_dim: u32,
    out_w: u32,
    out_h: u32,
    playing: bool,
    looping: bool,
    ended: bool,
    speed: f64,
    position: Duration,
    /// Generation currently active on the UI consumer side.
    current_gen: u64,
    /// Start timestamp requested for `current_gen`.
    current_stream_start_pos: Duration,
    /// Wall-clock anchor for smooth playback timing and arbitrary speed changes.
    clock_anchor_instant: Instant,
    clock_anchor_pts: Duration,
    /// Force displaying the first decoded frame of `current_gen` even while paused.
    awaiting_initial_frame: bool,
    /// Frame promoted immediately by `step_frame` to be surfaced on the next `poll_frame`.
    staged_step_frame: Option<(Arc<RenderImage>, u32, u32)>,
    /// Currently displayed frame and its dimensions.
    current_image: Option<(Arc<RenderImage>, u32, u32)>,
    /// Previously displayed frames waiting to be handed to UI for `cx.drop_image`.
    pending_drops: Vec<Arc<RenderImage>>,
    last_error: Option<String>,
    shared: Arc<SharedState>,
    worker: Option<JoinHandle<()>>,
}

impl VideoPlayer {
    /// Probes `path`, starts a background `ffmpeg` BGRA decoder pipeline, and begins playing.
    #[cfg(test)]
    pub fn open(path: PathBuf, tools: VideoTools, max_dim: u32, looping: bool) -> Result<Self> {
        Self::open_with_options(path, tools, max_dim, looping, true)
    }

    /// Probes `path` with explicit hardware decode preference (`d3d11va` with auto CPU fallback)
    /// and automatic HDR→SDR tone-mapping when `meta.is_hdr()`.
    pub fn open_with_options(
        path: PathBuf,
        tools: VideoTools,
        max_dim: u32,
        looping: bool,
        hwdec_enabled: bool,
    ) -> Result<Self> {
        let meta = probe_video(&path, &tools)?;
        let clamped_max = clamp_max_dim(max_dim);
        let (out_w, out_h) =
            compute_scaled_dims(meta.display_width, meta.display_height, clamped_max);
        if out_w == 0 || out_h == 0 {
            return Err(anyhow!("视频缩放目标尺寸无效: {out_w}x{out_h}"));
        }

        let caps = probe_ffmpeg_capabilities(&tools.ffmpeg);
        let use_hwaccel = cfg!(windows) && hwdec_enabled && caps.has_d3d11va;
        let use_tonemap = meta.is_hdr() && (caps.has_zscale_tonemap || caps.has_colorspace);

        let effective_fps = meta.effective_fps();
        let hdr_transfer = meta.hdr_transfer;
        let shared = Arc::new(SharedState {
            generation: AtomicU64::new(1),
            shutdown: AtomicBool::new(false),
            hwaccel_active: AtomicBool::new(use_hwaccel),
            tonemap_active: AtomicBool::new(use_tonemap),
            active_child: Mutex::new(None),
            inner: Mutex::new(SharedInner {
                pending_request: Some(DecodeRequest {
                    generation: 1,
                    start_pos: Duration::ZERO,
                    out_w,
                    out_h,
                }),
                queue: VecDeque::with_capacity(FRAME_QUEUE_CAP),
                eof_gen: None,
                error: None,
            }),
            wake_worker: Condvar::new(),
        });

        let worker_shared = Arc::clone(&shared);
        let worker_tools = tools.clone();
        let worker_path = path.clone();
        let worker = thread::Builder::new()
            .name("lumeview-video-decoder".to_string())
            .spawn(move || {
                decoder_worker_loop(
                    worker_shared,
                    worker_tools,
                    worker_path,
                    effective_fps,
                    hdr_transfer,
                    caps,
                );
            })
            .context("无法启动视频解码线程")?;

        Ok(Self {
            path,
            #[cfg(test)]
            tools,
            meta,
            max_dim: clamped_max,
            out_w,
            out_h,
            playing: true,
            looping,
            ended: false,
            speed: 1.0,
            position: Duration::ZERO,
            current_gen: 1,
            current_stream_start_pos: Duration::ZERO,
            clock_anchor_instant: Instant::now(),
            clock_anchor_pts: Duration::ZERO,
            awaiting_initial_frame: true,
            staged_step_frame: None,
            current_image: None,
            pending_drops: Vec::new(),
            last_error: None,
            shared,
            worker: Some(worker),
        })
    }

    pub fn play(&mut self) {
        if self.ended {
            self.seek(Duration::ZERO);
        }
        if !self.playing {
            self.playing = true;
            self.reanchor_clock(self.position);
        }
    }

    pub fn pause(&mut self) {
        if self.playing {
            self.position = self.current_playback_clock().min(self.max_clock_bound());
            self.playing = false;
            self.reanchor_clock(self.position);
        }
    }

    /// Toggles playback state and returns the resulting `is_playing` value.
    pub fn toggle_play(&mut self) -> bool {
        if self.playing {
            self.pause();
        } else {
            self.play();
        }
        self.playing
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    #[cfg(test)]
    pub fn is_looping(&self) -> bool {
        self.looping
    }

    /// Sets playback speed multiplier (clamped to `0.25..=4.0`) without restarting `ffmpeg`.
    pub fn set_speed(&mut self, speed: f64) {
        if !speed.is_finite() {
            return;
        }
        let clamped = speed.clamp(MIN_SPEED, MAX_SPEED);
        let now_pos = if self.playing {
            self.current_playback_clock().min(self.max_clock_bound())
        } else {
            self.position
        };
        self.speed = clamped;
        self.position = now_pos;
        self.reanchor_clock(now_pos);
    }

    #[cfg(test)]
    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// Updates maximum decode resolution (useful when comparison slot counts change).
    /// Restarts the decoder pipe at the current timestamp only if the target dimensions change.
    pub fn set_max_dim(&mut self, max_dim: u32) {
        let clamped = clamp_max_dim(max_dim);
        self.max_dim = clamped;
        let (nw, nh) =
            compute_scaled_dims(self.meta.display_width, self.meta.display_height, clamped);
        if nw == 0 || nh == 0 || (nw == self.out_w && nh == self.out_h) {
            return;
        }
        self.out_w = nw;
        self.out_h = nh;
        let target = self.clamp_seek_target(self.position);
        self.restart_stream_at(target, true);
    }

    #[cfg(test)]
    pub fn max_dim(&self) -> u32 {
        self.max_dim
    }

    /// Seeks to `pos` (clamped to the video duration) and discards stale frames via generation counter.
    pub fn seek(&mut self, pos: Duration) {
        let target = self.clamp_seek_target(pos);
        self.ended = false;
        self.last_error = None;
        self.restart_stream_at(target, true);
    }

    /// Pauses playback and steps forward (`delta > 0`) or backward (`delta < 0`) by `delta` frames.
    pub fn step_frame(&mut self, delta: i32) {
        self.pause();
        if delta == 0 {
            return;
        }
        let frame_dur = self.frame_duration();

        if delta > 0 {
            // Try consuming directly from the already-decoded bounded lookahead queue first.
            let mut stepped: Option<DecodedVideoFrame> = None;
            let mut notify_worker = false;
            {
                let mut inner = self.shared.inner.lock();
                let mut remaining = delta as usize;
                while remaining > 0 {
                    match inner.queue.front() {
                        Some(f) if f.generation != self.current_gen => {
                            inner.queue.pop_front();
                            notify_worker = true;
                        }
                        Some(_) => {
                            if let Some(f) = inner.queue.pop_front() {
                                stepped = Some(f);
                                notify_worker = true;
                                remaining -= 1;
                            }
                        }
                        None => break,
                    }
                }
            }
            if notify_worker {
                self.shared.wake_worker.notify_all();
            }
            if let Some(frame) = stepped {
                self.position = frame.pts;
                self.reanchor_clock(frame.pts);
                self.awaiting_initial_frame = false;
                self.staged_step_frame = Some((frame.image, frame.width, frame.height));
                return;
            }
            let target = self
                .position
                .saturating_add(frame_dur.mul_f64(delta as f64));
            if !self.meta.duration.is_zero() && target >= self.meta.duration {
                self.ended = true;
                self.position = self.meta.duration;
                return;
            }
            self.seek(target);
        } else {
            let back = frame_dur.mul_f64((-delta) as f64);
            let target = self.position.saturating_sub(back);
            self.seek(target);
        }
    }

    /// Polls decoded frames according to playback clock and returns texture lifecycle updates.
    pub fn poll_frame(&mut self) -> VideoPollUpdate {
        let mut update = VideoPollUpdate {
            dropped_images: std::mem::take(&mut self.pending_drops),
            position: self.position,
            frame_size: self
                .current_image
                .as_ref()
                .map(|(_, w, h)| (*w, *h))
                .unwrap_or((0, 0)),
            ..Default::default()
        };

        // Surface a frame already popped by `step_frame` immediately.
        if let Some((img, w, h)) = self.staged_step_frame.take() {
            if let Some((old, _, _)) = self.current_image.replace((Arc::clone(&img), w, h)) {
                update.dropped_images.push(old);
            }
            update.new_frame = Some(img);
            update.frame_size = (w, h);
            update.position = self.position;
            return update;
        }

        let mut should_loop_restart = false;
        let mut notify_worker = false;
        let queue_empty_after_poll;
        let target_pts = if self.playing {
            self.current_playback_clock()
        } else {
            self.position
        };

        let mut chosen: Option<DecodedVideoFrame> = None;

        {
            let mut inner = self.shared.inner.lock();

            // Drop any stale frames from prior generations.
            while let Some(front) = inner.queue.front() {
                if front.generation != self.current_gen {
                    inner.queue.pop_front();
                    notify_worker = true;
                } else {
                    break;
                }
            }

            if self.awaiting_initial_frame {
                if let Some(frame) = inner.queue.pop_front() {
                    chosen = Some(frame);
                    notify_worker = true;
                }
            } else if self.playing {
                // Present the latest frame whose PTS <= target_pts; skip overdue intermediates.
                while let Some(front) = inner.queue.front() {
                    if front.pts <= target_pts {
                        chosen = inner.queue.pop_front();
                        notify_worker = true;
                    } else {
                        break;
                    }
                }
            }

            // Surface errors belonging to the current generation.
            if let Some((err_gen, msg)) = inner.error.as_ref()
                && *err_gen == self.current_gen
            {
                let msg = msg.clone();
                inner.error = None;
                self.last_error = Some(msg.clone());
                self.playing = false;
                self.ended = true;
                update.error = Some(msg);
            }

            queue_empty_after_poll = inner.queue.is_empty();

            // Handle EOF once all queued frames of the current generation are consumed.
            if chosen.is_none()
                && queue_empty_after_poll
                && update.error.is_none()
                && let Some((eof_gen, emitted_count)) = inner.eof_gen
                && eof_gen == self.current_gen
            {
                inner.eof_gen = None;
                if self.looping
                    && (emitted_count > 0 || self.current_stream_start_pos > Duration::ZERO)
                {
                    should_loop_restart = true;
                } else if self.looping && emitted_count == 0 {
                    let msg = "视频解码提前结束（未输出任何帧）".to_string();
                    self.last_error = Some(msg.clone());
                    self.playing = false;
                    self.ended = true;
                    update.error = Some(msg);
                } else {
                    self.playing = false;
                    self.ended = true;
                    if !self.meta.duration.is_zero() {
                        self.position = self.meta.duration;
                    }
                    update.eof = true;
                }
            }
        }

        if notify_worker {
            self.shared.wake_worker.notify_all();
        }

        if let Some(frame) = chosen {
            let was_initial = self.awaiting_initial_frame;
            self.awaiting_initial_frame = false;
            self.position = frame.pts;
            if was_initial {
                self.reanchor_clock(frame.pts);
            }
            if let Some((old, _, _)) =
                self.current_image
                    .replace((Arc::clone(&frame.image), frame.width, frame.height))
            {
                update.dropped_images.push(old);
            }
            update.new_frame = Some(frame.image);
            update.frame_size = (frame.width, frame.height);
        } else if should_loop_restart {
            self.restart_stream_at(Duration::ZERO, true);
        } else if self.playing && !self.awaiting_initial_frame && queue_empty_after_poll {
            // Do not let playback timestamp or clock drift arbitrarily ahead of presented frames
            // when decoding falls behind real time (e.g., high playback speeds on heavy clips).
            let max_drift = self
                .frame_duration()
                .mul_f64(2.0)
                .max(Duration::from_millis(100));
            if target_pts > self.position.saturating_add(max_drift) {
                self.reanchor_clock(self.position);
            }
        }

        update.position = self.position;
        update
    }

    #[cfg(test)]
    pub fn current_image(&self) -> Option<(Arc<RenderImage>, u32, u32)> {
        self.current_image.clone()
    }

    /// Takes ownership of the currently displayed image so the UI can pass it to `cx.drop_image`.
    pub fn take_current_image(&mut self) -> Option<Arc<RenderImage>> {
        self.current_image.take().map(|(img, _, _)| img)
    }

    pub fn meta(&self) -> &VideoMeta {
        &self.meta
    }

    pub fn position(&self) -> Duration {
        self.position
    }

    pub fn duration(&self) -> Duration {
        self.meta.duration
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_ended(&self) -> bool {
        self.ended
    }

    pub fn backend_label(&self) -> &'static str {
        let hw = self.shared.hwaccel_active.load(Ordering::Relaxed);
        let tm = self.shared.tonemap_active.load(Ordering::Relaxed);
        match (hw, tm) {
            (true, true) => crate::i18n::tr(
                "FFmpeg (D3D11VA · HDR映射)",
                "FFmpeg (D3D11VA · HDR Tone-Map)",
            ),
            (true, false) => "FFmpeg (D3D11VA)",
            (false, true) => {
                crate::i18n::tr("FFmpeg (CPU · HDR映射)", "FFmpeg (CPU · HDR Tone-Map)")
            }
            (false, false) => "FFmpeg (CPU)",
        }
    }

    #[cfg(test)]
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    #[cfg(test)]
    pub fn tools(&self) -> &VideoTools {
        &self.tools
    }

    fn restart_stream_at(&mut self, pos: Duration, await_first_frame: bool) {
        self.position = pos;
        self.current_stream_start_pos = pos;
        self.reanchor_clock(pos);
        self.awaiting_initial_frame = await_first_frame;
        if let Some((img, _, _)) = self.staged_step_frame.take() {
            self.pending_drops.push(img);
        }
        self.current_gen = self.shared.request_stream(pos, self.out_w, self.out_h);
    }

    fn reanchor_clock(&mut self, pts: Duration) {
        self.clock_anchor_instant = Instant::now();
        self.clock_anchor_pts = pts;
    }

    fn current_playback_clock(&self) -> Duration {
        let elapsed = self.clock_anchor_instant.elapsed().as_secs_f64() * self.speed;
        self.clock_anchor_pts
            .saturating_add(Duration::from_secs_f64(elapsed.max(0.0)))
    }

    fn frame_duration(&self) -> Duration {
        Duration::from_secs_f64(1.0 / self.meta.effective_fps())
    }

    fn max_clock_bound(&self) -> Duration {
        if self.meta.duration.is_zero() {
            Duration::MAX
        } else {
            self.meta.duration
        }
    }

    fn clamp_seek_target(&self, pos: Duration) -> Duration {
        if self.meta.duration.is_zero() {
            return Duration::ZERO;
        }
        let frame_dur = self.frame_duration();
        let max_seek = if self.meta.duration > frame_dur {
            self.meta.duration.saturating_sub(frame_dur)
        } else {
            Duration::ZERO
        };
        pos.min(max_seek)
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::SeqCst);
        self.shared.generation.fetch_add(1, Ordering::SeqCst);
        // Acquire and release `inner` before notifying so the worker cannot miss the wakeup
        // between checking `shutdown`/`generation` and entering `wake_worker.wait`.
        drop(self.shared.inner.lock());
        self.shared.wake_worker.notify_all();
        // Synchronously terminate and reap the active ffmpeg subprocess so zero zombies remain.
        self.shared.take_and_reap_child();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn clamp_max_dim(max_dim: u32) -> u32 {
    max_dim.clamp(MIN_MAX_DIM, HARD_MAX_DIM)
}

fn decoder_worker_loop(
    shared: Arc<SharedState>,
    tools: VideoTools,
    path: PathBuf,
    fps: f64,
    hdr: HdrTransfer,
    caps: FfmpegCapabilities,
) {
    loop {
        let req = {
            let mut inner = shared.inner.lock();
            loop {
                if shared.shutdown.load(Ordering::SeqCst) {
                    return;
                }
                if let Some(req) = inner.pending_request.take() {
                    break req;
                }
                shared.wake_worker.wait(&mut inner);
            }
        };

        if shared.shutdown.load(Ordering::SeqCst)
            || shared.generation.load(Ordering::SeqCst) != req.generation
        {
            continue;
        }

        // Attempt with hardware decode + HDR tone-mapping first; if a session yields 0 frames
        // and errors out (e.g. RDP virtual GPU lacking D3D11VA or exotic colorspace), gracefully
        // fall back to CPU decode and then plain SDR scale before surfacing any error.
        let mut attempt = 0u8;
        loop {
            let use_hw = shared.hwaccel_active.load(Ordering::Relaxed);
            let use_tm = shared.tonemap_active.load(Ordering::Relaxed);
            let outcome = run_decode_session(
                &shared, &tools, &path, fps, hdr, &caps, use_hw, use_tm, &req,
            );
            match outcome {
                SessionOutcome::Done => break,
                SessionOutcome::ZeroFrameFailure(err_msg) => {
                    if shared.shutdown.load(Ordering::SeqCst)
                        || shared.generation.load(Ordering::SeqCst) != req.generation
                    {
                        break;
                    }
                    if use_hw && attempt < 2 {
                        shared.hwaccel_active.store(false, Ordering::Relaxed);
                        attempt += 1;
                        continue;
                    }
                    if use_tm && attempt < 2 {
                        shared.tonemap_active.store(false, Ordering::Relaxed);
                        attempt += 1;
                        continue;
                    }
                    report_session_error(&shared, req.generation, err_msg);
                    break;
                }
            }
        }
    }
}

enum SessionOutcome {
    Done,
    ZeroFrameFailure(String),
}

#[allow(clippy::too_many_arguments)]
fn run_decode_session(
    shared: &Arc<SharedState>,
    tools: &VideoTools,
    path: &Path,
    fps: f64,
    hdr: HdrTransfer,
    caps: &FfmpegCapabilities,
    use_hwaccel: bool,
    use_tonemap: bool,
    req: &DecodeRequest,
) -> SessionOutcome {
    let frame_bytes = match (req.out_w as usize)
        .checked_mul(req.out_h as usize)
        .and_then(|v| v.checked_mul(4))
    {
        Some(n) if n > 0 => n,
        _ => {
            report_session_error(shared, req.generation, "视频帧缓冲尺寸无效".to_string());
            return SessionOutcome::Done;
        }
    };

    let vf = build_video_filter(
        req.out_w,
        req.out_h,
        "fast_bilinear",
        hdr,
        caps,
        use_tonemap,
    );
    let mut cmd = new_hidden_command(&tools.ffmpeg);
    cmd.args([
        "-nostdin",
        "-nostats",
        "-loglevel",
        "error",
        "-threads",
        "0",
    ]);
    if use_hwaccel {
        cmd.args(["-hwaccel", "d3d11va"]);
    }
    // Two-stage seek: fast keyframe jump before `-i` + frame-accurate fine seek after `-i`
    // avoids long-GOP / VFR drift without decoding from 0 on deep seeks.
    let start_secs = req.start_pos.as_secs_f64();
    let fine_seek = if start_secs > 2.5 {
        let coarse = (start_secs - 2.0).max(0.0);
        cmd.args(["-ss", &format!("{coarse:.6}")]);
        Some(start_secs - coarse)
    } else if start_secs > 0.0 {
        Some(start_secs)
    } else {
        None
    };
    cmd.arg("-i").arg(path);
    if let Some(fine) = fine_seek {
        cmd.args(["-ss", &format!("{fine:.6}")]);
    }
    cmd.args([
        "-an",
        "-sn",
        "-dn",
        "-fps_mode",
        "cfr",
        "-r",
        &format!("{fps:.6}"),
        "-vf",
        &vf,
        "-f",
        "rawvideo",
        "-pix_fmt",
        "bgra",
        "pipe:1",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            report_session_error(
                shared,
                req.generation,
                format!("无法启动 ffmpeg ({}): {e}", tools.ffmpeg.display()),
            );
            return SessionOutcome::Done;
        }
    };

    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        report_session_error(
            shared,
            req.generation,
            "无法读取 ffmpeg 输出管道".to_string(),
        );
        return SessionOutcome::Done;
    };
    let stderr_handle = child.stderr.take().map(spawn_stderr_drain);

    // Register child before checking cancellation so Drop/seek can always interrupt it.
    let unstored_child = {
        let mut active = shared.active_child.lock();
        if shared.shutdown.load(Ordering::SeqCst)
            || shared.generation.load(Ordering::SeqCst) != req.generation
        {
            Some(child)
        } else {
            *active = Some((req.generation, child));
            None
        }
    };

    if let Some(mut aborted) = unstored_child {
        drop(stdout);
        let _ = aborted.kill();
        let _ = aborted.wait();
        if let Some(h) = stderr_handle {
            let _ = h.join();
        }
        return SessionOutcome::Done;
    }

    let mut frame_index: usize = 0;
    let mut eof_clean = false;
    let mut read_err: Option<String> = None;

    loop {
        if shared.shutdown.load(Ordering::SeqCst)
            || shared.generation.load(Ordering::SeqCst) != req.generation
        {
            break;
        }

        // Wait for space in the bounded frame queue before decoding the next frame.
        // While blocked here, the OS pipe backpressures ffmpeg to near-zero CPU usage.
        {
            let mut inner = shared.inner.lock();
            while inner.queue.len() >= FRAME_QUEUE_CAP {
                if shared.shutdown.load(Ordering::SeqCst)
                    || shared.generation.load(Ordering::SeqCst) != req.generation
                {
                    break;
                }
                shared.wake_worker.wait(&mut inner);
            }
            if shared.shutdown.load(Ordering::SeqCst)
                || shared.generation.load(Ordering::SeqCst) != req.generation
            {
                break;
            }
        }

        let mut buf = Vec::with_capacity(frame_bytes);
        match read_frame_or_eof(&mut stdout, &mut buf, frame_bytes) {
            Ok(ReadFrameStatus::Complete) => {
                if shared.shutdown.load(Ordering::SeqCst)
                    || shared.generation.load(Ordering::SeqCst) != req.generation
                {
                    break;
                }
                if let Some(rgba) = RgbaImage::from_raw(req.out_w, req.out_h, buf) {
                    let pts = req
                        .start_pos
                        .saturating_add(Duration::from_secs_f64(frame_index as f64 / fps));
                    let image = Arc::new(RenderImage::new(smallvec![Frame::new(rgba)]));
                    let mut inner = shared.inner.lock();
                    if shared.generation.load(Ordering::SeqCst) == req.generation
                        && !shared.shutdown.load(Ordering::SeqCst)
                    {
                        inner.queue.push_back(DecodedVideoFrame {
                            generation: req.generation,
                            pts,
                            width: req.out_w,
                            height: req.out_h,
                            image,
                        });
                        frame_index += 1;
                    } else {
                        break;
                    }
                } else {
                    read_err = Some("视频像素缓冲构建失败".to_string());
                    break;
                }
            }
            Ok(ReadFrameStatus::CleanEof) => {
                eof_clean = true;
                break;
            }
            Ok(ReadFrameStatus::Truncated(got)) => {
                read_err = Some(format!(
                    "视频帧数据不完整: 期望 {frame_bytes} 字节，实际 {got} 字节"
                ));
                break;
            }
            Err(e) => {
                read_err = Some(format!("读取视频帧失败: {e}"));
                break;
            }
        }
    }

    // Drop stdout first so ffmpeg receives broken-pipe immediately if still writing.
    drop(stdout);

    let exit_status = {
        let owned = {
            let mut active = shared.active_child.lock();
            if active.as_ref().map(|(g, _)| *g) == Some(req.generation) {
                active.take().map(|(_, c)| c)
            } else {
                None
            }
        };
        if let Some(mut c) = owned {
            let should_graceful_wait = eof_clean
                && !shared.shutdown.load(Ordering::SeqCst)
                && shared.generation.load(Ordering::SeqCst) == req.generation;
            if should_graceful_wait {
                wait_child_with_cancel_or_timeout(&mut c, shared, req.generation, EOF_EXIT_GRACE)
            } else {
                let _ = c.kill();
                c.wait().ok()
            }
        } else {
            None
        }
    };

    let stderr_text = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    let is_current = !shared.shutdown.load(Ordering::SeqCst)
        && shared.generation.load(Ordering::SeqCst) == req.generation;
    if !is_current {
        return SessionOutcome::Done;
    }

    if let Some(err) = read_err {
        let detail = if stderr_text.trim().is_empty() {
            err
        } else {
            format!("{err}: {}", stderr_text.trim())
        };
        if frame_index == 0 {
            return SessionOutcome::ZeroFrameFailure(detail);
        }
        report_session_error(shared, req.generation, detail);
    } else if eof_clean {
        if let Some(status) = exit_status
            && !status.success()
        {
            let detail = stderr_text.trim();
            let msg = if detail.is_empty() {
                format!("ffmpeg 解码异常退出 ({status})")
            } else {
                format!("ffmpeg 解码失败 ({status}): {detail}")
            };
            if frame_index == 0 {
                return SessionOutcome::ZeroFrameFailure(msg);
            }
            report_session_error(shared, req.generation, msg);
            return SessionOutcome::Done;
        }
        let mut inner = shared.inner.lock();
        if shared.generation.load(Ordering::SeqCst) == req.generation {
            inner.eof_gen = Some((req.generation, frame_index));
        }
    }
    SessionOutcome::Done
}

fn wait_child_with_cancel_or_timeout(
    child: &mut Child,
    shared: &SharedState,
    generation: u64,
    timeout: Duration,
) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {
                if shared.shutdown.load(Ordering::SeqCst)
                    || shared.generation.load(Ordering::SeqCst) != generation
                    || Instant::now() >= deadline
                {
                    let _ = child.kill();
                    return child.wait().ok();
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(_) => {
                let _ = child.kill();
                return child.wait().ok();
            }
        }
    }
}

enum ReadFrameStatus {
    Complete,
    CleanEof,
    Truncated(usize),
}

fn spawn_stderr_drain(mut stderr: impl Read + Send + 'static) -> JoinHandle<String> {
    thread::Builder::new()
        .name("lumeview-ffmpeg-stderr".to_string())
        .spawn(move || {
            let mut captured = Vec::new();
            let mut chunk = [0u8; 512];
            loop {
                match stderr.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        if captured.len() < MAX_STDERR_BYTES {
                            let remain = MAX_STDERR_BYTES - captured.len();
                            let take = n.min(remain);
                            captured.extend_from_slice(&chunk[..take]);
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            String::from_utf8_lossy(&captured).into_owned()
        })
        .unwrap_or_else(|_| thread::spawn(String::new))
}

/// Reads up to `frame_bytes` directly into `buf` without pre-zeroing.
fn read_frame_or_eof(
    reader: &mut impl Read,
    buf: &mut Vec<u8>,
    frame_bytes: usize,
) -> std::io::Result<ReadFrameStatus> {
    buf.clear();
    let read = reader.by_ref().take(frame_bytes as u64).read_to_end(buf)?;
    if read == 0 {
        Ok(ReadFrameStatus::CleanEof)
    } else if read == frame_bytes {
        Ok(ReadFrameStatus::Complete)
    } else {
        Ok(ReadFrameStatus::Truncated(read))
    }
}

fn report_session_error(shared: &Arc<SharedState>, generation: u64, msg: String) {
    let mut inner = shared.inner.lock();
    if shared.generation.load(Ordering::SeqCst) == generation
        && !shared.shutdown.load(Ordering::SeqCst)
    {
        inner.error = Some((generation, msg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn missing_tools_message_mentions_discovery_env_vars() {
        let msg = missing_video_tools_message();
        assert!(msg.contains("LUMEVIEW_FFMPEG"));
        assert!(msg.contains("FFMPEG_PATH"));
        assert!(msg.contains("PATH"));
    }

    #[test]
    fn parse_fps_handles_integers_fractions_and_invalid_values() {
        assert!((parse_fps("30").unwrap() - 30.0).abs() < 1e-6);
        assert!((parse_fps("25/1").unwrap() - 25.0).abs() < 1e-6);
        assert!((parse_fps("30000/1001").unwrap() - 29.97002997).abs() < 1e-5);
        assert!((parse_fps("29.97").unwrap() - 29.97).abs() < 1e-5);
        assert_eq!(parse_fps("0/0"), None);
        assert_eq!(parse_fps("30/0"), None);
        assert_eq!(parse_fps("-30/1"), None);
        assert_eq!(parse_fps("0"), None);
        assert_eq!(parse_fps("abc"), None);
        assert_eq!(parse_fps("10/2/1"), None);
        assert_eq!(parse_fps(""), None);
    }

    #[test]
    fn compute_scaled_dims_aligns_even_and_preserves_aspect_without_upscale() {
        assert_eq!(compute_scaled_dims(0, 1080, 1920), (0, 0));
        assert_eq!(compute_scaled_dims(640, 360, 1920), (640, 360));
        assert_eq!(compute_scaled_dims(1920, 1080, 1920), (1920, 1080));
        assert_eq!(compute_scaled_dims(3840, 2160, 1920), (1920, 1080));
        assert_eq!(compute_scaled_dims(3840, 2160, 1000), (1000, 562));
        assert_eq!(compute_scaled_dims(321, 241, 1920), (320, 240));
        assert_eq!(compute_scaled_dims(1921, 1081, 1920), (1920, 1080));
        assert_eq!(compute_scaled_dims(1080, 1920, 960), (540, 960));
    }

    #[test]
    fn parse_ffprobe_json_extracts_metadata_and_rotation() {
        let sample = r#"{
            "streams": [
                {
                    "codec_type": "video",
                    "codec_name": "h264",
                    "width": 1920,
                    "height": 1080,
                    "sample_aspect_ratio": "1:1",
                    "r_frame_rate": "60/1",
                    "avg_frame_rate": "30000/1001",
                    "disposition": { "attached_pic": 0 },
                    "side_data_list": [{ "rotation": -90 }]
                },
                {
                    "codec_type": "audio",
                    "codec_name": "aac"
                }
            ],
            "format": {
                "format_name": "mov,mp4,m4a,3gp,3g2,mj2",
                "duration": "12.345",
                "size": "4567890",
                "bit_rate": "2960123"
            }
        }"#;
        let meta = parse_ffprobe_json(sample, 12345).unwrap();
        assert_eq!(meta.width, 1920);
        assert_eq!(meta.height, 1080);
        assert_eq!(meta.display_width, 1080);
        assert_eq!(meta.display_height, 1920);
        assert_eq!(meta.rotation_degrees, 270);
        assert!((meta.fps - 30000.0 / 1001.0).abs() < 1e-4);
        assert!((meta.duration.as_secs_f64() - 12.345).abs() < 1e-4);
        assert_eq!(meta.codec, "h264");
        assert!(meta.has_audio);
        assert_eq!(meta.format_name, "mov,mp4,m4a,3gp,3g2,mj2");
        assert_eq!(meta.file_size_bytes, 12345);
        assert_eq!(meta.bit_rate, Some(2_960_123));
    }

    #[test]
    fn parse_ffprobe_json_skips_attached_pic_and_handles_tag_rotate() {
        let sample = r#"{
            "streams": [
                {
                    "codec_type": "video",
                    "codec_name": "mjpeg",
                    "width": 500,
                    "height": 500,
                    "disposition": { "attached_pic": 1 }
                },
                {
                    "codec_type": "video",
                    "codec_name": "hevc",
                    "width": 1280,
                    "height": 720,
                    "r_frame_rate": "24/1",
                    "avg_frame_rate": "0/0",
                    "duration": "5.5",
                    "tags": { "rotate": "90" }
                }
            ],
            "format": {
                "format_name": "mp4",
                "size": "99999"
            }
        }"#;
        let meta = parse_ffprobe_json(sample, 0).unwrap();
        assert_eq!(meta.codec, "hevc");
        assert_eq!(meta.display_width, 720);
        assert_eq!(meta.display_height, 1280);
        assert_eq!(meta.rotation_degrees, 90);
        assert!((meta.fps - 24.0).abs() < 1e-6);
        assert!((meta.duration.as_secs_f64() - 5.5).abs() < 1e-6);
        assert!(!meta.has_audio);
        assert_eq!(meta.file_size_bytes, 99_999);
        assert_eq!(meta.bit_rate, None);
    }

    #[test]
    fn parse_ffprobe_json_prefers_shorter_video_duration_over_container() {
        let sample = r#"{
            "streams": [
                {
                    "codec_type": "video",
                    "codec_name": "h264",
                    "width": 640,
                    "height": 360,
                    "r_frame_rate": "30/1",
                    "duration": "5.0"
                },
                {
                    "codec_type": "audio",
                    "codec_name": "aac",
                    "duration": "12.0"
                }
            ],
            "format": {
                "format_name": "mp4",
                "duration": "12.0"
            }
        }"#;
        let meta = parse_ffprobe_json(sample, 1000).unwrap();
        assert!((meta.duration.as_secs_f64() - 5.0).abs() < 1e-6);
    }

    #[test]
    fn parse_ffprobe_json_detects_hdr_pq_hlg_and_dovi() {
        let pq_json = r#"{
            "streams": [{
                "codec_type": "video",
                "codec_name": "hevc",
                "width": 3840,
                "height": 2160,
                "pix_fmt": "yuv420p10le",
                "color_space": "bt2020nc",
                "color_primaries": "bt2020",
                "color_transfer": "smpte2084",
                "r_frame_rate": "60/1"
            }],
            "format": { "format_name": "mp4", "duration": "10.0" }
        }"#;
        let pq = parse_ffprobe_json(pq_json, 1000).unwrap();
        assert_eq!(pq.hdr_transfer, HdrTransfer::Pq);
        assert!(pq.is_hdr());
        assert_eq!(pq.hdr_transfer.badge(), Some("HDR10"));
        assert_eq!(pq.pix_fmt.as_deref(), Some("yuv420p10le"));

        let hlg_json = pq_json.replace("smpte2084", "arib-std-b67");
        let hlg = parse_ffprobe_json(&hlg_json, 1000).unwrap();
        assert_eq!(hlg.hdr_transfer, HdrTransfer::Hlg);
        assert_eq!(hlg.hdr_transfer.badge(), Some("HLG"));

        let dovi_json = r#"{
            "streams": [{
                "codec_type": "video",
                "codec_name": "hevc",
                "width": 3840,
                "height": 2160,
                "color_transfer": "smpte2084",
                "side_data_list": [{ "side_data_type": "DOVI configuration record" }]
            }],
            "format": { "format_name": "mov", "duration": "5.0" }
        }"#;
        let dovi = parse_ffprobe_json(dovi_json, 1000).unwrap();
        assert_eq!(dovi.hdr_transfer, HdrTransfer::DolbyVision);
        assert_eq!(dovi.hdr_transfer.badge(), Some("DoVi"));
    }

    #[test]
    fn build_video_filter_selects_tonemap_or_fast_scale() {
        let full_caps = FfmpegCapabilities {
            version_line: "ffmpeg test".into(),
            has_d3d11va: true,
            has_zscale_tonemap: true,
            has_colorspace: true,
        };
        let sdr_vf = build_video_filter(
            1920,
            1080,
            "fast_bilinear",
            HdrTransfer::Sdr,
            &full_caps,
            true,
        );
        assert_eq!(sdr_vf, "scale=1920:1080:flags=fast_bilinear,setsar=1");

        let pq_vf = build_video_filter(
            1920,
            1080,
            "fast_bilinear",
            HdrTransfer::Pq,
            &full_caps,
            true,
        );
        assert!(pq_vf.contains("color_trc=smpte2084"));
        assert!(pq_vf.contains("tonemap=tonemap=hable"));

        let hlg_vf = build_video_filter(1280, 720, "bilinear", HdrTransfer::Hlg, &full_caps, true);
        assert!(hlg_vf.contains("color_trc=arib-std-b67"));

        let cs_caps = FfmpegCapabilities {
            has_colorspace: true,
            ..Default::default()
        };
        let cs_vf = build_video_filter(1280, 720, "fast_bilinear", HdrTransfer::Pq, &cs_caps, true);
        assert!(cs_vf.contains("colorspace=all=bt709"));

        let disabled_vf = build_video_filter(
            1280,
            720,
            "fast_bilinear",
            HdrTransfer::Pq,
            &full_caps,
            false,
        );
        assert_eq!(disabled_vf, "scale=1280:720:flags=fast_bilinear,setsar=1");
    }

    #[test]
    fn tool_name_matching_and_quote_stripping_are_strict() {
        assert_eq!(
            normalize_tool_path_str(r#"  "C:\tools\ffmpeg.exe"  "#),
            Some(PathBuf::from(r"C:\tools\ffmpeg.exe"))
        );
        assert_eq!(normalize_tool_path_str(r#" "" "#), None);

        assert!(is_executable_named(Path::new("/usr/bin/ffmpeg"), "ffmpeg"));
        assert!(!is_executable_named(
            Path::new("/usr/bin/ffmpeg.txt"),
            "ffmpeg"
        ));
        assert!(!is_executable_named(
            Path::new("/usr/bin/ffprobe.log"),
            "ffprobe"
        ));
        #[cfg(windows)]
        {
            assert!(is_executable_named(
                Path::new(r"C:\bin\FFMPEG.EXE"),
                "ffmpeg"
            ));
            assert!(is_executable_named(
                Path::new(r"C:\bin\ffprobe.exe"),
                "ffprobe"
            ));
            assert!(!is_executable_named(
                Path::new(r"C:\bin\ffmpeg.bat"),
                "ffmpeg"
            ));
        }
    }

    fn unique_test_dir(prefix: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        env::temp_dir().join(format!("{prefix}-{}-{ts}-{seq}", std::process::id()))
    }

    #[test]
    fn find_video_tools_keeps_override_ffmpeg_when_sibling_ffprobe_missing() {
        let dir_a = unique_test_dir("lumeview-tool-a");
        fs::create_dir_all(&dir_a).unwrap();

        let ff_a = dir_a.join(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        });
        let txt_a = dir_a.join("ffprobe.txt");
        fs::write(&ff_a, b"stub").unwrap();
        fs::write(&txt_a, b"not-exe").unwrap();

        let quoted = format!("\"{}\"", ff_a.display());
        let found = find_video_tools(Some(&quoted));
        if let Some(tools) = found {
            assert_eq!(tools.ffmpeg, ff_a);
            assert_ne!(tools.ffprobe, txt_a);
        }

        let _ = fs::remove_dir_all(&dir_a);
    }

    #[test]
    fn read_frame_or_eof_distinguishes_complete_clean_and_truncated() {
        let mut buf = Vec::with_capacity(8);

        let mut complete_src: &[u8] = &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        assert!(matches!(
            read_frame_or_eof(&mut complete_src, &mut buf, 8).unwrap(),
            ReadFrameStatus::Complete
        ));
        assert_eq!(buf, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        assert!(matches!(
            read_frame_or_eof(&mut complete_src, &mut buf, 8).unwrap(),
            ReadFrameStatus::Truncated(2)
        ));
        assert_eq!(buf, vec![9, 10]);
        assert!(matches!(
            read_frame_or_eof(&mut complete_src, &mut buf, 8).unwrap(),
            ReadFrameStatus::CleanEof
        ));
        assert!(buf.is_empty());
    }

    #[test]
    fn run_command_with_timeout_kills_stalled_subprocess() {
        #[cfg(windows)]
        let cmd = {
            let mut c = new_hidden_command(Path::new("powershell"));
            c.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 5"]);
            c
        };
        #[cfg(not(windows))]
        let cmd = {
            let mut c = new_hidden_command(Path::new("sleep"));
            c.arg("5");
            c
        };

        let start = Instant::now();
        let err = run_command_with_timeout(cmd, "sleep-test", Duration::from_millis(200), 1024)
            .expect_err("stalled subprocess should time out");
        let msg = err.to_string();
        assert!(msg.contains("超时"), "unexpected timeout message: {msg}");
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn integration_probe_thumb_player_seek_and_drop_no_zombie() {
        let Some(tools) = find_video_tools(None) else {
            eprintln!("skipping ffmpeg integration test: tools not found");
            return;
        };

        let tmp_dir = unique_test_dir("lumeview-video-test");
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();
        let video_path = tmp_dir.join("testsrc.mp4");

        // Generate a 0.5s 320x240 24fps test video via ffmpeg lavfi testsrc.
        let status = new_hidden_command(&tools.ffmpeg)
            .args([
                "-y",
                "-nostdin",
                "-nostats",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=0.5:size=320x240:rate=24",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "mpeg4",
                "-q:v",
                "5",
            ])
            .arg(&video_path)
            .status()
            .expect("failed to invoke ffmpeg for testsrc generation");
        assert!(
            status.success(),
            "ffmpeg testsrc generation failed: {status}"
        );

        let meta = probe_video(&video_path, &tools).unwrap();
        assert_eq!(meta.width, 320);
        assert_eq!(meta.height, 240);
        assert!(meta.duration.as_secs_f64() >= 0.4);
        assert!((meta.fps - 24.0).abs() < 1.0);
        assert!(!meta.has_audio);

        let thumb = decode_video_thumbnail(&video_path, 160, &tools).unwrap();
        let thumb_sz = thumb.size(0);
        assert_eq!((thumb_sz.width.0, thumb_sz.height.0), (160, 120));

        let mut player = VideoPlayer::open(video_path.clone(), tools, 320, false).unwrap();
        assert!(player.is_playing());

        // Poll until at least 1 frame arrives.
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut got_frame = false;
        while Instant::now() < deadline {
            let upd = player.poll_frame();
            assert!(upd.error.is_none(), "unexpected error: {:?}", upd.error);
            if upd.new_frame.is_some() {
                assert_eq!(upd.frame_size, (320, 240));
                got_frame = true;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(got_frame, "timed out waiting for first video frame");

        // Seek near middle and verify a post-seek frame arrives with no error.
        player.seek(Duration::from_millis(250));
        let seek_deadline = Instant::now() + Duration::from_secs(5);
        let mut got_seek_frame = false;
        while Instant::now() < seek_deadline {
            let upd = player.poll_frame();
            assert!(
                upd.error.is_none(),
                "unexpected seek error: {:?}",
                upd.error
            );
            if upd.new_frame.is_some() {
                assert_eq!(upd.frame_size, (320, 240));
                got_seek_frame = true;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            got_seek_frame,
            "timed out waiting for post-seek video frame"
        );

        // Verify VideoPlayer lifecycle controls and dropped_images reporting.
        player.set_speed(1.5);
        assert!((player.speed() - 1.5).abs() < 1e-6);
        player.set_looping(true);
        assert!(player.is_looping());
        player.set_looping(false);
        assert!(!player.is_looping());
        player.set_max_dim(240);
        assert_eq!(player.max_dim(), 240);
        let resize_deadline = Instant::now() + Duration::from_secs(5);
        let mut got_resized = false;
        let mut saw_dropped = false;
        while Instant::now() < resize_deadline {
            let upd = player.poll_frame();
            assert!(
                upd.error.is_none(),
                "unexpected resize error: {:?}",
                upd.error
            );
            if !upd.dropped_images.is_empty() {
                saw_dropped = true;
            }
            if upd.new_frame.is_some() && upd.frame_size == (240, 180) {
                got_resized = true;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(got_resized, "timed out waiting for resized video frame");
        assert!(saw_dropped, "expected replaced frame in dropped_images");
        assert!(player.current_image().is_some());
        assert_eq!(player.meta().width, 320);
        assert!(player.position() <= player.duration());
        assert!(!player.is_ended());
        assert!(player.last_error().is_none());
        assert_eq!(player.path(), video_path.as_path());
        assert!(player.duration().as_secs_f64() >= 0.4);
        assert_eq!(
            player.tools().ffmpeg,
            find_video_tools(None).unwrap().ffmpeg
        );

        player.step_frame(1);
        assert!(!player.is_playing());
        player.step_frame(-1);
        assert!(!player.is_playing());
        assert!(player.toggle_play());
        assert!(player.is_playing());
        player.pause();
        assert!(!player.is_playing());
        player.play();
        assert!(player.is_playing());
        assert!(player.take_current_image().is_some());
        assert!(player.current_image().is_none());

        // Use a slightly longer clip so ffmpeg is guaranteed to still be alive when Drop runs.
        let long_path = tmp_dir.join("testsrc_long.mp4");
        let long_status = new_hidden_command(&player.tools().ffmpeg)
            .args([
                "-y",
                "-nostdin",
                "-nostats",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=10:size=320x240:rate=24",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "mpeg4",
                "-q:v",
                "5",
            ])
            .arg(&long_path)
            .status()
            .expect("failed to invoke ffmpeg for long testsrc generation");
        assert!(long_status.success(), "long testsrc generation failed");
        let long_tools = player.tools().clone();
        drop(player);

        let mut long_player = VideoPlayer::open(long_path, long_tools, 320, true).unwrap();
        let pid_deadline = Instant::now() + Duration::from_secs(5);
        let mut child_pid = None;
        while Instant::now() < pid_deadline {
            let upd = long_player.poll_frame();
            assert!(
                upd.error.is_none(),
                "unexpected long error: {:?}",
                upd.error
            );
            if upd.new_frame.is_some() {
                child_pid = long_player
                    .shared
                    .active_child
                    .lock()
                    .as_ref()
                    .map(|(_, c)| c.id());
                if child_pid.is_some() {
                    break;
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        let pid = child_pid.expect("expected active ffmpeg child process before Drop");
        drop(long_player);
        assert!(
            !process_is_alive(pid),
            "ffmpeg child PID {pid} is still alive after VideoPlayer::drop"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn integration_hdr_pq_probe_thumbnail_and_tonemap_playback() {
        let Some(tools) = find_video_tools(None) else {
            eprintln!("skipping HDR integration test: ffmpeg not found");
            return;
        };

        let tmp_dir = unique_test_dir("lumeview-hdr-test");
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();
        // Synthesize a 0.4s 320x180 10-bit PQ (HDR10) BT.2020 clip.
        // Prefer native LGPL `ffv1` in MKV so LGPL FFmpeg builds run the full HDR test too,
        // falling back to 10-bit `libx264` in MP4 if needed.
        let candidates: [(&str, &[&str]); 2] = [
            ("hdr_pq.mkv", &["-c:v", "ffv1", "-level", "3"]),
            (
                "hdr_pq.mp4",
                &[
                    "-c:v",
                    "libx264",
                    "-profile:v",
                    "high10",
                    "-preset",
                    "ultrafast",
                ],
            ),
        ];
        let mut hdr_path = None;
        for (filename, codec_args) in candidates {
            let candidate_path = tmp_dir.join(filename);
            let out = new_hidden_command(&tools.ffmpeg)
                .args([
                    "-y",
                    "-nostdin",
                    "-nostats",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=duration=0.4:size=320x180:rate=24",
                    "-pix_fmt",
                    "yuv420p10le",
                    "-color_primaries",
                    "bt2020",
                    "-color_trc",
                    "smpte2084",
                    "-colorspace",
                    "bt2020nc",
                ])
                .args(codec_args)
                .arg(&candidate_path)
                .output();
            if let Ok(o) = out
                && o.status.success()
                && candidate_path.is_file()
            {
                hdr_path = Some(candidate_path);
                break;
            }
        }
        let Some(hdr_path) = hdr_path else {
            eprintln!("skipping HDR integration test: no 10-bit PQ encoder available in ffmpeg");
            let _ = fs::remove_dir_all(&tmp_dir);
            return;
        };

        let meta = probe_video(&hdr_path, &tools).unwrap();
        assert_eq!(meta.hdr_transfer, HdrTransfer::Pq);
        assert!(meta.is_hdr());

        let thumb = decode_video_thumbnail(&hdr_path, 160, &tools).unwrap();
        assert_eq!(thumb.size(0).width.0, 160);

        let mut player = VideoPlayer::open_with_options(hdr_path, tools, 320, false, true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(6);
        let mut got_frame = false;
        while Instant::now() < deadline {
            let upd = player.poll_frame();
            assert!(upd.error.is_none(), "HDR playback error: {:?}", upd.error);
            if upd.new_frame.is_some() {
                assert_eq!(upd.frame_size, (320, 180));
                got_frame = true;
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        assert!(got_frame, "timed out waiting for tone-mapped HDR frame");
        drop(player);
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[cfg(windows)]
    fn process_is_alive(pid: u32) -> bool {
        let pid_str = pid.to_string();
        let out = new_hidden_command(Path::new("tasklist"))
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output();
        match out {
            Ok(o) => {
                let txt = String::from_utf8_lossy(&o.stdout);
                txt.lines().any(|line| {
                    let trimmed = line.trim_start();
                    if !trimmed.starts_with('"') {
                        return false;
                    }
                    trimmed
                        .split(',')
                        .nth(1)
                        .is_some_and(|col| col.trim().trim_matches('"') == pid_str)
                })
            }
            Err(_) => false,
        }
    }

    #[cfg(not(windows))]
    fn process_is_alive(_pid: u32) -> bool {
        false
    }
}
