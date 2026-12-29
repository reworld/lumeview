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
use std::collections::VecDeque;
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Maximum number of decoded BGRA frames buffered between the decoder worker and UI thread.
const FRAME_QUEUE_CAP: usize = 2;
/// Maximum bytes retained from `ffmpeg` stderr for error diagnostics.
const MAX_STDERR_BYTES: usize = 4096;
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

/// Paths to the discovered `ffmpeg` and `ffprobe` executables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoTools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

/// User-facing guidance displayed when `ffmpeg` / `ffprobe` cannot be located.
pub fn missing_video_tools_message() -> &'static str {
    "未找到 ffmpeg / ffprobe。请将它们放在 LumeView 可执行文件同级目录、加入系统 PATH，或设置环境变量 LUMEVIEW_FFMPEG / FFMPEG_PATH（或在配置中指定 ffmpeg_path）。"
}

/// Discovers `ffmpeg` and `ffprobe` without hardcoded personal paths.
///
/// Search priority:
/// 1. `override_ffmpeg` (file path to `ffmpeg` or directory containing `ffmpeg` & `ffprobe`).
/// 2. Environment variables `LUMEVIEW_FFMPEG`, then `FFMPEG_PATH`.
/// 3. Directory containing the current executable (`lumeview.exe`).
/// 4. Entries in `PATH`.
pub fn find_video_tools(override_ffmpeg: Option<&str>) -> Option<VideoTools> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Some(raw) = override_ffmpeg.map(str::trim).filter(|s| !s.is_empty()) {
        candidates.push(PathBuf::from(raw));
    }
    for var in ["LUMEVIEW_FFMPEG", "FFMPEG_PATH"] {
        if let Some(val) = env::var_os(var) {
            let trimmed = val.to_string_lossy().trim().to_string();
            if !trimmed.is_empty() {
                candidates.push(PathBuf::from(trimmed));
            }
        }
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.to_path_buf());
        }
    }
    if let Some(path_var) = env::var_os("PATH") {
        candidates.extend(env::split_paths(&path_var));
    }

    let mut found_ffmpeg: Option<PathBuf> = None;
    let mut found_ffprobe: Option<PathBuf> = None;

    for candidate in candidates {
        if candidate.is_file() {
            let sibling_probe = sibling_tool_path(&candidate, "ffprobe");
            if is_executable_named(&candidate, "ffmpeg") {
                if let Some(probe) = sibling_probe.filter(|p| p.is_file()) {
                    return Some(VideoTools {
                        ffmpeg: candidate,
                        ffprobe: probe,
                    });
                }
                if found_ffmpeg.is_none() {
                    found_ffmpeg = Some(candidate);
                }
            } else if is_executable_named(&candidate, "ffprobe") {
                if found_ffprobe.is_none() {
                    found_ffprobe = Some(candidate);
                }
            }
        } else if candidate.is_dir() {
            let ff = find_tool_in_dir(&candidate, "ffmpeg");
            let fp = find_tool_in_dir(&candidate, "ffprobe");
            if let (Some(ffmpeg), Some(ffprobe)) = (ff.clone(), fp.clone()) {
                return Some(VideoTools { ffmpeg, ffprobe });
            }
            if found_ffmpeg.is_none() {
                found_ffmpeg = ff;
            }
            if found_ffprobe.is_none() {
                found_ffprobe = fp;
            }
        }
    }

    match (found_ffmpeg, found_ffprobe) {
        (Some(ffmpeg), Some(ffprobe)) => Some(VideoTools { ffmpeg, ffprobe }),
        _ => None,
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
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    stem.eq_ignore_ascii_case(base)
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

/// Technical metadata extracted from a video container via `ffprobe`.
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
        .or_else(|| parsed.streams.iter().find(|s| s.codec_type.as_deref() == Some("video")))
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

    let duration = parsed
        .format
        .as_ref()
        .and_then(|f| parse_duration_secs(f.duration.as_deref()))
        .or_else(|| parse_duration_secs(video_stream.duration.as_deref()))
        .unwrap_or(Duration::ZERO);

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
    })
}

/// Probes video container and stream metadata via `ffprobe`.
pub fn probe_video(path: &Path, tools: &VideoTools) -> Result<VideoMeta> {
    let file_size_bytes = fs::metadata(path)
        .with_context(|| format!("无法读取视频文件: {}", path.display()))?
        .len();

    let output = new_hidden_command(&tools.ffprobe)
        .args(["-v", "quiet", "-print_format", "json", "-show_format", "-show_streams", "-i"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .with_context(|| format!("无法启动 ffprobe: {}", tools.ffprobe.display()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        if detail.is_empty() {
            return Err(anyhow!("ffprobe 解析失败 (状态码 {:?}): {}", output.status.code(), path.display()));
        }
        return Err(anyhow!("ffprobe 解析失败: {detail}"));
    }

    let json = String::from_utf8(output.stdout).context("ffprobe 输出不是有效 UTF-8")?;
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

    match extract_single_frame_bgra(path, tools, target_secs, tw, th) {
        Ok(img) => Ok(img),
        Err(_first_err) if target_secs > 0.0 => {
            extract_single_frame_bgra(path, tools, 0.0, tw, th)
        }
        Err(err) => Err(err),
    }
}

fn extract_single_frame_bgra(
    path: &Path,
    tools: &VideoTools,
    seek_secs: f64,
    out_w: u32,
    out_h: u32,
) -> Result<Arc<RenderImage>> {
    let expected_len = (out_w as usize)
        .checked_mul(out_h as usize)
        .and_then(|v| v.checked_mul(4))
        .ok_or_else(|| anyhow!("缩略图尺寸溢出"))?;

    let vf = format!("scale={out_w}:{out_h}:flags=bilinear,setsar=1");
    let mut cmd = new_hidden_command(&tools.ffmpeg);
    cmd.args(["-nostdin", "-nostats", "-loglevel", "error"]);
    if seek_secs > 0.0 {
        cmd.args(["-ss", &format!("{seek_secs:.6}")]);
    }
    cmd.arg("-i")
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-an",
            "-sn",
            "-dn",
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

    let mut output = cmd
        .output()
        .with_context(|| format!("无法启动 ffmpeg: {}", tools.ffmpeg.display()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(anyhow!(
            "ffmpeg 抽取缩略图失败 ({}): {}",
            output.status,
            if detail.is_empty() { "无错误详情" } else { detail }
        ));
    }

    if output.stdout.len() < expected_len {
        return Err(anyhow!(
            "ffmpeg 输出帧数据不完整: 期望 {} 字节，实际 {} 字节",
            expected_len,
            output.stdout.len()
        ));
    }
    output.stdout.truncate(expected_len);

    let bgra = RgbaImage::from_raw(out_w, out_h, output.stdout)
        .ok_or_else(|| anyhow!("缩略图像素缓冲尺寸异常"))?;
    Ok(Arc::new(RenderImage::new(smallvec![Frame::new(bgra)])))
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
        // Interrupt the current ffmpeg process immediately so rapid seeks stay responsive.
        self.kill_active_child();
        self.wake_worker.notify_all();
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
    pub fn open(path: PathBuf, tools: VideoTools, max_dim: u32, looping: bool) -> Result<Self> {
        let meta = probe_video(&path, &tools)?;
        let clamped_max = clamp_max_dim(max_dim);
        let (out_w, out_h) = compute_scaled_dims(meta.display_width, meta.display_height, clamped_max);
        if out_w == 0 || out_h == 0 {
            return Err(anyhow!("视频缩放目标尺寸无效: {out_w}x{out_h}"));
        }

        let effective_fps = meta.effective_fps();
        let shared = Arc::new(SharedState {
            generation: AtomicU64::new(1),
            shutdown: AtomicBool::new(false),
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
                decoder_worker_loop(worker_shared, worker_tools, worker_path, effective_fps);
            })
            .context("无法启动视频解码线程")?;

        Ok(Self {
            path,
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

    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// Updates maximum decode resolution (useful when comparison slot counts change).
    /// Restarts the decoder pipe at the current timestamp only if the target dimensions change.
    pub fn set_max_dim(&mut self, max_dim: u32) {
        let clamped = clamp_max_dim(max_dim);
        self.max_dim = clamped;
        let (nw, nh) = compute_scaled_dims(self.meta.display_width, self.meta.display_height, clamped);
        if nw == 0 || nh == 0 || (nw == self.out_w && nh == self.out_h) {
            return;
        }
        self.out_w = nw;
        self.out_h = nh;
        let target = self.position;
        self.restart_stream_at(target, true);
    }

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
            {
                let mut inner = self.shared.inner.lock();
                let mut remaining = delta as usize;
                while remaining > 0 {
                    match inner.queue.front() {
                        Some(f) if f.generation != self.current_gen => {
                            inner.queue.pop_front();
                        }
                        Some(_) => {
                            if let Some(f) = inner.queue.pop_front() {
                                stepped = Some(f);
                                remaining -= 1;
                            }
                        }
                        None => break,
                    }
                }
                if stepped.is_some() {
                    self.shared.wake_worker.notify_all();
                }
            }
            if let Some(frame) = stepped {
                self.position = frame.pts;
                self.reanchor_clock(frame.pts);
                self.awaiting_initial_frame = false;
                self.staged_step_frame = Some((frame.image, frame.width, frame.height));
                return;
            }
            let target = self.position.saturating_add(frame_dur.mul_f64(delta as f64));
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
            if let Some((err_gen, msg)) = inner.error.as_ref() {
                if *err_gen == self.current_gen {
                    let msg = msg.clone();
                    inner.error = None;
                    self.last_error = Some(msg.clone());
                    self.playing = false;
                    self.ended = true;
                    update.error = Some(msg);
                }
            }

            // Handle EOF once all queued frames of the current generation are consumed.
            if chosen.is_none() && inner.queue.is_empty() && update.error.is_none() {
                if let Some((eof_gen, emitted_count)) = inner.eof_gen {
                    if eof_gen == self.current_gen {
                        inner.eof_gen = None;
                        if self.looping && emitted_count > 0 && !self.meta.duration.is_zero() {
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
            if let Some((old, _, _)) = self
                .current_image
                .replace((Arc::clone(&frame.image), frame.width, frame.height))
            {
                update.dropped_images.push(old);
            }
            update.new_frame = Some(frame.image);
            update.frame_size = (frame.width, frame.height);
        } else if should_loop_restart {
            self.restart_stream_at(Duration::ZERO, true);
        } else if self.playing && !self.awaiting_initial_frame {
            self.position = target_pts.min(self.max_clock_bound());
        }

        update.position = self.position;
        update
    }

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

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn tools(&self) -> &VideoTools {
        &self.tools
    }

    fn restart_stream_at(&mut self, pos: Duration, await_first_frame: bool) {
        self.position = pos;
        self.reanchor_clock(pos);
        self.awaiting_initial_frame = await_first_frame;
        self.staged_step_frame = None;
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

fn decoder_worker_loop(shared: Arc<SharedState>, tools: VideoTools, path: PathBuf, fps: f64) {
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

        run_decode_session(&shared, &tools, &path, fps, req);
    }
}

fn run_decode_session(
    shared: &Arc<SharedState>,
    tools: &VideoTools,
    path: &Path,
    fps: f64,
    req: DecodeRequest,
) {
    let frame_bytes = match (req.out_w as usize)
        .checked_mul(req.out_h as usize)
        .and_then(|v| v.checked_mul(4))
    {
        Some(n) if n > 0 => n,
        _ => {
            report_session_error(shared, req.generation, "视频帧缓冲尺寸无效".to_string());
            return;
        }
    };

    let vf = format!("scale={}:{}:flags=bilinear,setsar=1", req.out_w, req.out_h);
    let mut cmd = new_hidden_command(&tools.ffmpeg);
    cmd.args(["-nostdin", "-nostats", "-loglevel", "error"]);
    if req.start_pos > Duration::ZERO {
        cmd.args(["-ss", &format!("{:.6}", req.start_pos.as_secs_f64())]);
    }
    cmd.arg("-i")
        .arg(path)
        .args([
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
            return;
        }
    };

    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        report_session_error(shared, req.generation, "无法读取 ffmpeg 输出管道".to_string());
        return;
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
        return;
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

        let mut buf = vec![0u8; frame_bytes];
        match read_exact_or_eof(&mut stdout, &mut buf) {
            Ok(true) => {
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
            Ok(false) => {
                eof_clean = true;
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
            let _ = c.kill();
            c.wait().ok()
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
        return;
    }

    if let Some(err) = read_err {
        let detail = if stderr_text.trim().is_empty() {
            err
        } else {
            format!("{err}: {}", stderr_text.trim())
        };
        report_session_error(shared, req.generation, detail);
    } else if eof_clean {
        if frame_index == 0 {
            if let Some(status) = exit_status {
                if !status.success() && !stderr_text.trim().is_empty() {
                    report_session_error(
                        shared,
                        req.generation,
                        format!("ffmpeg 解码失败: {}", stderr_text.trim()),
                    );
                    return;
                }
            }
        }
        let mut inner = shared.inner.lock();
        if shared.generation.load(Ordering::SeqCst) == req.generation {
            inner.eof_gen = Some((req.generation, frame_index));
        }
    }
}

fn spawn_stderr_drain(mut stderr: impl Read + Send + 'static) -> JoinHandle<String> {
    thread::Builder::new()
        .name("lumeview-ffmpeg-stderr".to_string())
        .spawn(move || {
            let mut captured = Vec::new();
            let mut chunk = [0u8; 512];
            loop {
                match stderr.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if captured.len() < MAX_STDERR_BYTES {
                            let remain = MAX_STDERR_BYTES - captured.len();
                            let take = n.min(remain);
                            captured.extend_from_slice(&chunk[..take]);
                        }
                    }
                }
            }
            String::from_utf8_lossy(&captured).into_owned()
        })
        .unwrap_or_else(|_| thread::spawn(String::new))
}

/// Reads exactly `buf.len()` bytes, returning `Ok(false)` on EOF (including truncated trailing frame).
fn read_exact_or_eof(reader: &mut impl Read, buf: &mut [u8]) -> std::io::Result<bool> {
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => return Ok(false),
            Ok(n) => filled += n,
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(true)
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
    fn integration_probe_thumb_player_seek_and_drop_no_zombie() {
        let Some(tools) = find_video_tools(None) else {
            eprintln!("skipping ffmpeg integration test: tools not found");
            return;
        };

        let tmp_dir = env::temp_dir().join(format!(
            "lumeview-video-test-{}-{}",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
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
                "libx264",
                "-preset",
                "ultrafast",
            ])
            .arg(&video_path)
            .status()
            .expect("failed to invoke ffmpeg for testsrc generation");
        assert!(status.success(), "ffmpeg testsrc generation failed: {status}");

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
            assert!(upd.error.is_none(), "unexpected seek error: {:?}", upd.error);
            if upd.new_frame.is_some() {
                assert_eq!(upd.frame_size, (320, 240));
                got_seek_frame = true;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(got_seek_frame, "timed out waiting for post-seek video frame");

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
            assert!(upd.error.is_none(), "unexpected resize error: {:?}", upd.error);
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
        assert_eq!(player.tools().ffmpeg, find_video_tools(None).unwrap().ffmpeg);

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
                "libx264",
                "-preset",
                "ultrafast",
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
            assert!(upd.error.is_none(), "unexpected long error: {:?}", upd.error);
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

    #[cfg(windows)]
    fn process_is_alive(pid: u32) -> bool {
        let out = new_hidden_command(Path::new("tasklist"))
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output();
        match out {
            Ok(o) => {
                let txt = String::from_utf8_lossy(&o.stdout);
                txt.contains(&pid.to_string())
            }
            Err(_) => false,
        }
    }

    #[cfg(not(windows))]
    fn process_is_alive(_pid: u32) -> bool {
        false
    }
}
