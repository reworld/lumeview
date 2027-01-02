//! Lightweight, zero-dependency GitHub Release updater and optional component manager
//! (`libmpv-2.dll` & `FFmpeg / FFprobe`).
//!
//! Strictly on-demand (never runs on startup or in background timers). On Windows, uses native
//! `winhttp.dll` (automatic system proxy + Schannel TLS), `bcrypt.dll` (CNG SHA-256), and inbox
//! `tar.exe` (`libarchive`) so `lumeview.exe` incurs zero heavy HTTP/TLS crate bloat.

use crate::config::managed_components_dir;
use crate::mpv::{
    invalidate_libmpv_api_cache, locate_libmpv_with_source, locate_ytdlp_with_source,
    probe_libmpv_api_version,
};
use crate::video::{
    FfmpegCapabilities, ToolSource, VideoTools, invalidate_ffmpeg_caps_cache,
    locate_video_tools_with_source, probe_ffmpeg_capabilities,
};
use anyhow::{Context, Result, anyhow};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::time::Duration;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_REPO: &str = "reworld/lumeview";
pub const APP_REPO_URL: &str = "https://github.com/reworld/lumeview";
pub const APP_RELEASES_URL: &str = "https://github.com/reworld/lumeview/releases";
pub const MPV_REPO: &str = "zhongfly/mpv-winbuild";
pub const MPV_RELEASES_URL: &str = "https://github.com/zhongfly/mpv-winbuild/releases";
pub const FFMPEG_REPO: &str = "BtbN/FFmpeg-Builds";
pub const FFMPEG_RELEASES_URL: &str = "https://github.com/BtbN/FFmpeg-Builds/releases";
pub const YTDLP_REPO: &str = "yt-dlp/yt-dlp";
pub const YTDLP_RELEASES_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentKind {
    Mpv,
    Ffmpeg,
    YtDlp,
}

impl ComponentKind {
    pub fn subdir(self) -> &'static str {
        match self {
            Self::Mpv => "mpv",
            Self::Ffmpeg => "ffmpeg",
            Self::YtDlp => "yt-dlp",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Mpv => "libmpv",
            Self::Ffmpeg => "FFmpeg",
            Self::YtDlp => "yt-dlp",
        }
    }
}

/// Persisted metadata stored alongside a LumeView-managed component installation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ComponentManifest {
    pub tag: String,
    pub asset_name: String,
    pub sha256: String,
    pub published_at: String,
}

/// Snapshot of local optional video components discovered on this machine.
#[derive(Debug, Clone, Default)]
pub struct LocalComponentStatus {
    pub mpv_path: Option<PathBuf>,
    pub mpv_source: Option<ToolSource>,
    pub mpv_api_version: Option<(u16, u16)>,
    pub mpv_managed: Option<ComponentManifest>,
    pub ffmpeg_tools: Option<VideoTools>,
    pub ffmpeg_source: Option<ToolSource>,
    pub ffmpeg_caps: Option<FfmpegCapabilities>,
    pub ffmpeg_managed: Option<ComponentManifest>,
    pub ytdlp_path: Option<PathBuf>,
    pub ytdlp_source: Option<ToolSource>,
    pub ytdlp_managed: Option<ComponentManifest>,
}

/// Structured block parsed from GitHub Release Markdown notes for native UI rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseNoteBlock {
    Heading {
        level: u8,
        text: String,
    },
    Bullet {
        indent: u8,
        lead: Option<String>,
        text: String,
    },
    Paragraph {
        text: String,
    },
    CodeBlock {
        lines: Vec<String>,
    },
}

/// Remote release metadata for LumeView itself.
#[derive(Debug, Clone)]
pub struct AppReleaseInfo {
    pub tag_name: String,
    pub published_at: String,
    pub html_url: String,
    pub notes_blocks: Vec<ReleaseNoteBlock>,
    pub is_newer: bool,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: u64,
    pub expected_sha256: Option<String>,
}

/// Remote release metadata for an optional media component (`libmpv` or `FFmpeg`).
#[derive(Debug, Clone)]
pub struct ComponentReleaseInfo {
    pub kind: ComponentKind,
    pub tag_name: String,
    pub published_at: String,
    pub html_url: String,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub checksum_url: Option<String>,
}

/// High-level lifecycle phase of a component or app update transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransferPhase {
    #[default]
    Preparing,
    Downloading,
    Verifying,
    Extracting,
    Installing,
    Done,
}

impl TransferPhase {
    /// 0-based index across the 4 visible steps (下载 / 校验 / 解压 / 安装); 4 means all done.
    pub fn step_index(self) -> u8 {
        match self {
            Self::Preparing | Self::Downloading => 0,
            Self::Verifying => 1,
            Self::Extracting => 2,
            Self::Installing => 3,
            Self::Done => 4,
        }
    }
}

/// Live transfer/install progress shared between background worker and UI thread.
#[derive(Debug, Clone, Default)]
pub struct TransferProgress {
    pub phase: TransferPhase,
    pub stage: String,
    pub downloaded: u64,
    pub total: u64,
}

impl TransferProgress {
    /// Raw byte-level download completion ratio (0.0..=1.0).
    pub fn download_ratio(&self) -> f32 {
        if self.total > 0 {
            (self.downloaded as f64 / self.total as f64).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    /// Unified lifecycle progress ratio (0.0..=1.0) from preparation through download, verify, extract, and install.
    pub fn overall_ratio(&self) -> f32 {
        match self.phase {
            TransferPhase::Preparing => 0.04,
            TransferPhase::Downloading => 0.05 + 0.70 * self.download_ratio(),
            TransferPhase::Verifying => 0.80,
            TransferPhase::Extracting => 0.88,
            TransferPhase::Installing => 0.95,
            TransferPhase::Done => 1.0,
        }
    }
}

/// Result of staging a LumeView self-update package.
#[derive(Debug, Clone)]
pub enum StagedAppUpdate {
    /// Current exe directory is writable; invoking `launch_staged_update` swaps and restarts
    /// natively via the staged GUI binary without spawning any console window.
    ReadyToRestart {
        staged_exe: PathBuf,
        target_exe: PathBuf,
    },
    /// Current exe directory is read-only; extracted files are ready for manual copy.
    ManualFolder { folder_path: PathBuf },
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    #[serde(default)]
    size: u64,
    browser_download_url: String,
}

/// Detects locally installed `libmpv` and `FFmpeg` components and probes their capabilities.
///
/// Designed to run on a background thread when opening Settings or after installing components.
pub fn probe_local_components(
    ffmpeg_override: Option<&str>,
    mpv_override: Option<&str>,
    ytdlp_override: Option<&str>,
) -> LocalComponentStatus {
    let mpv_found = locate_libmpv_with_source(mpv_override);
    let (mpv_path, mpv_source) = match mpv_found {
        Some((p, s)) => (Some(p), Some(s)),
        None => (None, None),
    };
    let mpv_api_version = mpv_path.as_deref().and_then(probe_libmpv_api_version);
    let mpv_managed = read_component_manifest(ComponentKind::Mpv);

    let ff_found = locate_video_tools_with_source(ffmpeg_override);
    let (ffmpeg_tools, ffmpeg_source) = match ff_found {
        Some((t, s)) => (Some(t), Some(s)),
        None => (None, None),
    };
    let ffmpeg_caps = ffmpeg_tools
        .as_ref()
        .map(|t| probe_ffmpeg_capabilities(&t.ffmpeg));
    let ffmpeg_managed = read_component_manifest(ComponentKind::Ffmpeg);

    let ytdlp_found = locate_ytdlp_with_source(ytdlp_override);
    let (ytdlp_path, ytdlp_source) = match ytdlp_found {
        Some((p, s)) => (Some(p), Some(s)),
        None => (None, None),
    };
    let ytdlp_managed = read_component_manifest(ComponentKind::YtDlp);

    LocalComponentStatus {
        mpv_path,
        mpv_source,
        mpv_api_version,
        mpv_managed,
        ffmpeg_tools,
        ffmpeg_source,
        ffmpeg_caps,
        ffmpeg_managed,
        ytdlp_path,
        ytdlp_source,
        ytdlp_managed,
    }
}

pub fn component_dir(kind: ComponentKind) -> Result<PathBuf> {
    let root = managed_components_dir().ok_or_else(|| anyhow!("无法定位用户本地应用数据目录"))?;
    Ok(root.join(kind.subdir()))
}

pub fn read_component_manifest(kind: ComponentKind) -> Option<ComponentManifest> {
    let path = component_dir(kind).ok()?.join("manifest.json");
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_component_manifest(kind: ComponentKind, manifest: &ComponentManifest) -> Result<()> {
    let dir = component_dir(kind)?;
    fs::create_dir_all(&dir)?;
    let path = dir.join("manifest.json");
    let json = serde_json::to_string_pretty(manifest)?;
    fs::write(path, json)?;
    Ok(())
}

/// Removes a LumeView-managed optional component directory cleanly.
pub fn remove_managed_component(kind: ComponentKind) -> Result<()> {
    let dir = component_dir(kind)?;
    if dir.exists() {
        fs::remove_dir_all(&dir).with_context(|| {
            format!(
                "无法删除托管的 {} 目录（请先停止当前视频播放再重试）",
                kind.display_name()
            )
        })?;
    }
    if kind == ComponentKind::Ffmpeg {
        invalidate_ffmpeg_caps_cache();
    } else if kind == ComponentKind::Mpv {
        invalidate_libmpv_api_cache();
    }
    Ok(())
}

/// Fetches latest LumeView release metadata from GitHub Releases.
pub fn check_app_release() -> Result<AppReleaseInfo> {
    let url = format!("https://api.github.com/repos/{APP_REPO}/releases/latest");
    let body = http_get_text(&url)?;
    let rel: GhRelease = serde_json::from_str(&body).context("解析 GitHub Release JSON 失败")?;

    let is_newer = compare_semver(&rel.tag_name, APP_VERSION) == Ordering::Greater;
    let zip_asset = rel.assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower.ends_with(".zip") && lower.contains("windows")
    });
    let notes_raw = rel.body.as_deref().unwrap_or("");
    let checksum_asset = rel.assets.iter().find(|a| {
        let n = a.name.to_ascii_lowercase();
        n == "sha256sums.txt" || n == "sha256sums" || n.ends_with(".sha256")
    });
    let mut expected_sha256 = zip_asset
        .and_then(|a| extract_sha256_from_text(notes_raw, Some(&a.name)))
        .or_else(|| extract_sha256_from_text(notes_raw, None));
    if expected_sha256.is_none()
        && let (Some(zip), Some(cs)) = (zip_asset, checksum_asset)
        && let Ok(cs_text) = http_get_text(&cs.browser_download_url)
    {
        expected_sha256 = extract_sha256_from_text(&cs_text, Some(&zip.name));
    }

    let notes_blocks = parse_release_notes_markdown(notes_raw);

    Ok(AppReleaseInfo {
        tag_name: rel.tag_name,
        published_at: short_date(&rel.published_at),
        html_url: if rel.html_url.is_empty() {
            APP_RELEASES_URL.to_string()
        } else {
            rel.html_url
        },
        notes_blocks,
        is_newer,
        asset_name: zip_asset.map(|a| a.name.clone()),
        asset_url: zip_asset.map(|a| a.browser_download_url.clone()),
        asset_size: zip_asset.map(|a| a.size).unwrap_or(0),
        expected_sha256,
    })
}

/// Fetches latest LGPL x86_64 `libmpv` release from `zhongfly/mpv-winbuild`.
pub fn check_mpv_release() -> Result<ComponentReleaseInfo> {
    let url = format!("https://api.github.com/repos/{MPV_REPO}/releases/latest");
    let body = http_get_text(&url)?;
    let rel: GhRelease = serde_json::from_str(&body).context("解析 mpv Release JSON 失败")?;

    let asset = pick_mpv_asset(&rel.assets)
        .ok_or_else(|| anyhow!("未在最新版本中找到 x86_64 libmpv 构建包"))?;
    let checksum_url = rel
        .assets
        .iter()
        .find(|a| {
            let n = a.name.to_ascii_lowercase();
            n == "sha256.txt" || n.ends_with(".sha256")
        })
        .map(|a| a.browser_download_url.clone());

    Ok(ComponentReleaseInfo {
        kind: ComponentKind::Mpv,
        tag_name: rel.tag_name,
        published_at: short_date(&rel.published_at),
        html_url: if rel.html_url.is_empty() {
            MPV_RELEASES_URL.to_string()
        } else {
            rel.html_url
        },
        asset_name: asset.name.clone(),
        asset_url: asset.browser_download_url.clone(),
        asset_size: asset.size,
        checksum_url,
    })
}

/// Fetches latest LGPL x86_64 shared `.zip` FFmpeg build from `BtbN/FFmpeg-Builds`.
pub fn check_ffmpeg_release() -> Result<ComponentReleaseInfo> {
    let url = format!("https://api.github.com/repos/{FFMPEG_REPO}/releases/latest");
    let body = http_get_text(&url)?;
    let rel: GhRelease = serde_json::from_str(&body).context("解析 FFmpeg Release JSON 失败")?;

    let asset = pick_ffmpeg_asset(&rel.assets)
        .ok_or_else(|| anyhow!("未在最新版本中找到 Windows x64 FFmpeg ZIP 包"))?;
    let checksum_url = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("checksums.sha256") || a.name.ends_with(".sha256"))
        .map(|a| a.browser_download_url.clone());

    let effective_tag =
        if rel.tag_name.eq_ignore_ascii_case("latest") && !rel.published_at.is_empty() {
            short_date(&rel.published_at)
        } else {
            rel.tag_name
        };

    Ok(ComponentReleaseInfo {
        kind: ComponentKind::Ffmpeg,
        tag_name: effective_tag,
        published_at: short_date(&rel.published_at),
        html_url: if rel.html_url.is_empty() {
            FFMPEG_RELEASES_URL.to_string()
        } else {
            rel.html_url
        },
        asset_name: asset.name.clone(),
        asset_url: asset.browser_download_url.clone(),
        asset_size: asset.size,
        checksum_url,
    })
}

/// Fetches latest standalone Windows x64 `yt-dlp.exe` release from `yt-dlp/yt-dlp`.
pub fn check_ytdlp_release() -> Result<ComponentReleaseInfo> {
    let url = format!("https://api.github.com/repos/{YTDLP_REPO}/releases/latest");
    let body = http_get_text(&url)?;
    let rel: GhRelease = serde_json::from_str(&body).context("解析 yt-dlp Release JSON 失败")?;

    let asset = pick_ytdlp_asset(&rel.assets)
        .ok_or_else(|| anyhow!("未在最新版本中找到 Windows x64 yt-dlp.exe"))?;
    let checksum_url = rel
        .assets
        .iter()
        .find(|a| {
            a.name.eq_ignore_ascii_case("SHA2-256SUMS")
                || a.name.eq_ignore_ascii_case("SHA256SUMS")
                || a.name.ends_with(".sha256")
        })
        .map(|a| a.browser_download_url.clone());

    Ok(ComponentReleaseInfo {
        kind: ComponentKind::YtDlp,
        tag_name: rel.tag_name,
        published_at: short_date(&rel.published_at),
        html_url: if rel.html_url.is_empty() {
            YTDLP_RELEASES_URL.to_string()
        } else {
            rel.html_url
        },
        asset_name: asset.name.clone(),
        asset_url: asset.browser_download_url.clone(),
        asset_size: asset.size,
        checksum_url,
    })
}

fn pick_ytdlp_asset(assets: &[GhAsset]) -> Option<&GhAsset> {
    assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("yt-dlp.exe"))
}

fn pick_mpv_asset(assets: &[GhAsset]) -> Option<&GhAsset> {
    // Strictly select LGPL dev packages only so LumeView never silently falls back to a GPL build.
    // Prefer universal (non-`-v3-`) archives before AVX2 `-v3-` builds for broader CPU support.
    assets
        .iter()
        .find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.starts_with("mpv-dev-lgpl-x86_64-") && !n.contains("-v3-") && n.ends_with(".7z")
        })
        .or_else(|| {
            assets.iter().find(|a| {
                let n = a.name.to_ascii_lowercase();
                n.starts_with("mpv-dev-lgpl-")
                    && n.contains("x86_64")
                    && !n.contains("-v3-")
                    && (n.ends_with(".7z") || n.ends_with(".zip"))
            })
        })
        .or_else(|| {
            assets.iter().find(|a| {
                let n = a.name.to_ascii_lowercase();
                n.starts_with("mpv-dev-lgpl-")
                    && n.contains("x86_64")
                    && (n.ends_with(".7z") || n.ends_with(".zip"))
            })
        })
}

fn pick_ffmpeg_asset(assets: &[GhAsset]) -> Option<&GhAsset> {
    // Prefer compact LGPL shared ZIP (~85 MB, native Win10/11 zip support, MIT-compatible).
    assets
        .iter()
        .find(|a| {
            a.name
                .eq_ignore_ascii_case("ffmpeg-master-latest-win64-lgpl-shared.zip")
        })
        .or_else(|| {
            assets.iter().find(|a| {
                let n = a.name.to_ascii_lowercase();
                n.contains("win64-lgpl-shared") && n.ends_with(".zip")
            })
        })
        .or_else(|| {
            assets.iter().find(|a| {
                let n = a.name.to_ascii_lowercase();
                n.contains("win64-lgpl") && n.ends_with(".zip")
            })
        })
}

/// Downloads, SHA-256 verifies, extracts, and installs `libmpv` or `FFmpeg` into the managed dir.
pub fn install_component(
    release: &ComponentReleaseInfo,
    progress: &Arc<Mutex<TransferProgress>>,
    cancel: &Arc<AtomicBool>,
) -> Result<PathBuf> {
    let root = managed_components_dir().ok_or_else(|| anyhow!("无法定位本地组件目录"))?;
    let staging = root.join(format!(
        "_staging_{}_{}",
        release.kind.subdir(),
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging)?;

    let res = (|| -> Result<PathBuf> {
        let safe_asset_name = sanitize_filename(&release.asset_name);
        let archive_path = staging.join(&safe_asset_name);
        set_stage(
            progress,
            TransferPhase::Downloading,
            if crate::i18n::is_en() {
                format!("Downloading {}…", release.asset_name)
            } else {
                format!("正在下载 {}…", release.asset_name)
            },
            0,
            release.asset_size,
        );
        http_download_file(
            &release.asset_url,
            &archive_path,
            release.asset_size,
            progress,
            cancel,
        )?;
        if cancel.load(AtomicOrdering::Relaxed) {
            return Err(anyhow!(
                "{}",
                crate::i18n::tr("下载已取消", "Download cancelled")
            ));
        }

        set_stage(
            progress,
            TransferPhase::Verifying,
            crate::i18n::tr("正在校验 SHA-256 完整性…", "Verifying SHA-256 integrity…").to_string(),
            0,
            0,
        );
        let actual_sha = sha256_file(&archive_path)?;
        if let Some(cs_url) = &release.checksum_url {
            let cs_text = http_get_text(cs_url).context(crate::i18n::tr(
                "拉取官方 SHA-256 校验文件失败，为保障安全已中止安装（请检查网络后重试）",
                "Failed to fetch official SHA-256 checksum file; installation aborted for safety (check network and retry)",
            ))?;
            let expected = extract_sha256_from_text(&cs_text, Some(&release.asset_name))
                .ok_or_else(|| {
                    if crate::i18n::is_en() {
                        anyhow!(
                            "SHA-256 digest for {} not found in checksum file; installation aborted",
                            release.asset_name
                        )
                    } else {
                        anyhow!(
                            "校验文件中未找到 {} 对应的 SHA-256 摘要，已中止安装",
                            release.asset_name
                        )
                    }
                })?;
            if !actual_sha.eq_ignore_ascii_case(&expected) {
                let exp_short = &expected[..12.min(expected.len())];
                let act_short = &actual_sha[..12.min(actual_sha.len())];
                return Err(if crate::i18n::is_en() {
                    anyhow!("SHA-256 mismatch (expected {exp_short}…, got {act_short}…)")
                } else {
                    anyhow!("SHA-256 校验失败（期望 {exp_short}…，实际 {act_short}…）")
                });
            }
        }

        let extract_dir = staging.join("extracted");
        if release.kind != ComponentKind::YtDlp {
            set_stage(
                progress,
                TransferPhase::Extracting,
                crate::i18n::tr("正在解压组件文件…", "Extracting component files…").to_string(),
                0,
                0,
            );
            fs::create_dir_all(&extract_dir)?;
            extract_archive(&archive_path, &extract_dir)?;
        }

        set_stage(
            progress,
            TransferPhase::Installing,
            if crate::i18n::is_en() {
                format!("Installing {} files…", release.kind.display_name())
            } else {
                format!("正在安装 {} 文件…", release.kind.display_name())
            },
            0,
            0,
        );
        let dest_dir = component_dir(release.kind)?;
        let staged_install_dir = dest_dir.with_extension("new");
        let _ = fs::remove_dir_all(&staged_install_dir);
        let _staged_install_guard = DirCleanupGuard::new(staged_install_dir.clone());
        let installed_target = match release.kind {
            ComponentKind::YtDlp => {
                fs::create_dir_all(&staged_install_dir)?;
                let target_exe = staged_install_dir.join("yt-dlp.exe");
                fs::copy(&archive_path, &target_exe)?;
                if !target_exe.is_file() {
                    return Err(anyhow!("安装 yt-dlp.exe 失败"));
                }
                swap_dir_atomically(
                    &staged_install_dir,
                    &dest_dir,
                    "无法覆盖旧版 yt-dlp（请先停止当前视频播放再重试）",
                )?;
                dest_dir.join("yt-dlp.exe")
            }
            ComponentKind::Mpv => {
                let extract_canon = fs::canonicalize(&extract_dir)?;
                let dll_src = find_file_recursive(&extract_dir, &["libmpv-2.dll", "mpv-2.dll"])
                    .ok_or_else(|| anyhow!("压缩包中未找到 libmpv-2.dll"))?;
                let src_parent = dll_src.parent().unwrap_or(&extract_dir);
                fs::create_dir_all(&staged_install_dir)?;
                // Copy libmpv-2.dll plus any regular (non-symlink) companion runtime DLLs inside extract_dir.
                for entry in fs::read_dir(src_parent)?.flatten() {
                    let p = entry.path();
                    if is_safe_extracted_file(&p, &extract_canon)
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("dll"))
                        && let Some(name) = p.file_name()
                    {
                        fs::copy(&p, staged_install_dir.join(name))?;
                    }
                }
                let dll_name = dll_src
                    .file_name()
                    .unwrap_or_else(|| std::ffi::OsStr::new("libmpv-2.dll"));
                if !staged_install_dir.join(dll_name).is_file() {
                    return Err(anyhow!("安装 libmpv-2.dll 失败"));
                }
                swap_dir_atomically(
                    &staged_install_dir,
                    &dest_dir,
                    "无法覆盖旧版 libmpv（请先停止当前视频播放再重试）",
                )?;
                invalidate_libmpv_api_cache();
                dest_dir.join(dll_name)
            }
            ComponentKind::Ffmpeg => {
                let extract_canon = fs::canonicalize(&extract_dir)?;
                let ff_src = find_file_recursive(&extract_dir, &["ffmpeg.exe"])
                    .ok_or_else(|| anyhow!("压缩包中未找到 ffmpeg.exe"))?;
                let src_bin = ff_src.parent().unwrap_or(&extract_dir);
                let fp_src = src_bin.join("ffprobe.exe");
                if !is_safe_extracted_file(&fp_src, &extract_canon) {
                    return Err(anyhow!("压缩包中未找到同级 ffprobe.exe"));
                }
                let staged_bin = staged_install_dir.join("bin");
                fs::create_dir_all(&staged_bin)?;
                for entry in fs::read_dir(src_bin)?.flatten() {
                    let p = entry.path();
                    if is_safe_extracted_file(&p, &extract_canon) {
                        let keep = p
                            .extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("dll"))
                            || p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                                n.eq_ignore_ascii_case("ffmpeg.exe")
                                    || n.eq_ignore_ascii_case("ffprobe.exe")
                            });
                        if keep && let Some(name) = p.file_name() {
                            fs::copy(&p, staged_bin.join(name))?;
                        }
                    }
                }
                if !staged_bin.join("ffmpeg.exe").is_file()
                    || !staged_bin.join("ffprobe.exe").is_file()
                {
                    return Err(anyhow!("安装 FFmpeg 可执行文件失败"));
                }
                swap_dir_atomically(
                    &staged_install_dir,
                    &dest_dir,
                    "无法覆盖旧版 FFmpeg（请先停止当前视频播放再重试）",
                )?;
                invalidate_ffmpeg_caps_cache();
                dest_dir.join("bin").join("ffmpeg.exe")
            }
        };

        let manifest = ComponentManifest {
            tag: release.tag_name.clone(),
            asset_name: release.asset_name.clone(),
            sha256: actual_sha,
            published_at: release.published_at.clone(),
        };
        write_component_manifest(release.kind, &manifest)?;
        set_stage(
            progress,
            TransferPhase::Done,
            crate::i18n::tr("安装完成", "Installation complete").to_string(),
            0,
            0,
        );
        Ok(installed_target)
    })();

    let _ = fs::remove_dir_all(&staging);
    res
}

/// Replaces `dest_dir` with `staged_dir` using a rollback-safe rename dance so an interrupted
/// upgrade never leaves an existing component installation broken.
fn swap_dir_atomically(staged_dir: &Path, dest_dir: &Path, busy_msg: &str) -> Result<()> {
    let backup_dir = dest_dir.with_extension("old");
    if backup_dir.exists() {
        let _ = fs::remove_dir_all(&backup_dir);
    }
    let had_existing = dest_dir.exists();
    if had_existing {
        fs::rename(dest_dir, &backup_dir).with_context(|| busy_msg.to_string())?;
    }
    if let Err(err) = fs::rename(staged_dir, dest_dir) {
        if had_existing {
            let _ = fs::rename(&backup_dir, dest_dir);
        }
        let _ = fs::remove_dir_all(staged_dir);
        return Err(err).with_context(|| busy_msg.to_string());
    }
    if had_existing {
        let _ = fs::remove_dir_all(&backup_dir);
    }
    Ok(())
}

/// RAII guard that cleans up a temporary staging directory on error/early return unless disarmed.
struct DirCleanupGuard {
    path: Option<PathBuf>,
}

impl DirCleanupGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for DirCleanupGuard {
    fn drop(&mut self) {
        if let Some(p) = self.path.take() {
            let _ = fs::remove_dir_all(p);
        }
    }
}

/// Downloads, verifies, and stages a LumeView portable update for safe swap-and-restart.
pub fn download_and_stage_app_update(
    release: &AppReleaseInfo,
    progress: &Arc<Mutex<TransferProgress>>,
    cancel: &Arc<AtomicBool>,
) -> Result<StagedAppUpdate> {
    let asset_url = release
        .asset_url
        .as_deref()
        .ok_or_else(|| anyhow!("该版本未提供 Windows x64 ZIP 资产，请前往 GitHub 发布页下载"))?;
    let asset_name = sanitize_filename(
        release
            .asset_name
            .as_deref()
            .unwrap_or("lumeview-windows-x64.zip"),
    );

    let base = managed_components_dir()
        .and_then(|d| d.parent().map(|p| p.join("updates")))
        .unwrap_or_else(|| std::env::temp_dir().join("lumeview_updates"));
    let stage_dir = base.join(sanitize_filename(&release.tag_name));
    let _ = fs::remove_dir_all(&stage_dir);
    fs::create_dir_all(&stage_dir)?;
    let mut stage_guard = DirCleanupGuard::new(stage_dir.clone());

    let archive_path = stage_dir.join(&asset_name);
    set_stage(
        progress,
        TransferPhase::Downloading,
        if crate::i18n::is_en() {
            format!("Downloading {asset_name}…")
        } else {
            format!("正在下载 {asset_name}…")
        },
        0,
        release.asset_size,
    );
    http_download_file(
        asset_url,
        &archive_path,
        release.asset_size,
        progress,
        cancel,
    )?;
    if cancel.load(AtomicOrdering::Relaxed) {
        return Err(anyhow!(
            "{}",
            crate::i18n::tr("下载已取消", "Download cancelled")
        ));
    }

    set_stage(
        progress,
        TransferPhase::Verifying,
        crate::i18n::tr("正在校验安装包 SHA-256…", "Verifying package SHA-256…").to_string(),
        0,
        0,
    );
    let actual_sha = sha256_file(&archive_path)?;
    let expected = release.expected_sha256.as_deref().ok_or_else(|| {
        anyhow!(
            "{}",
            crate::i18n::tr(
                "未获取到官方 SHA-256 校验值，为保障安全已中止自动更新（请前往 GitHub 发布页核对下载）",
                "Official SHA-256 checksum unavailable; automatic update aborted for safety (verify manually on GitHub Releases)",
            )
        )
    })?;
    if !actual_sha.eq_ignore_ascii_case(expected) {
        let exp_short = &expected[..12.min(expected.len())];
        let act_short = &actual_sha[..12.min(actual_sha.len())];
        return Err(if crate::i18n::is_en() {
            anyhow!("Package SHA-256 mismatch (expected {exp_short}…, got {act_short}…)")
        } else {
            anyhow!("安装包 SHA-256 校验失败（期望 {exp_short}…，实际 {act_short}…）")
        });
    }

    set_stage(
        progress,
        TransferPhase::Extracting,
        crate::i18n::tr("正在解压新版本…", "Extracting new release…").to_string(),
        0,
        0,
    );
    let extract_dir = stage_dir.join("extracted");
    fs::create_dir_all(&extract_dir)?;
    extract_archive(&archive_path, &extract_dir)?;
    let _ = fs::remove_file(&archive_path);

    set_stage(
        progress,
        TransferPhase::Installing,
        crate::i18n::tr("正在准备更新文件…", "Preparing update files…").to_string(),
        0,
        0,
    );
    let new_exe = find_file_recursive(&extract_dir, &["lumeview.exe"]).ok_or_else(|| {
        anyhow!(
            "{}",
            crate::i18n::tr(
                "更新包中未找到 lumeview.exe",
                "lumeview.exe not found in update package"
            )
        )
    })?;

    let current_exe = std::env::current_exe().context("无法获取当前程序路径")?;
    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| anyhow!("无法获取当前程序所在目录"))?;

    // Probe write permission in the current executable directory before preparing auto-swap.
    let probe_path = exe_dir.join(format!(".lumeview_upd_probe_{}", std::process::id()));
    let writable = fs::write(&probe_path, b"ok").is_ok();
    let _ = fs::remove_file(&probe_path);

    if !writable {
        stage_guard.disarm();
        return Ok(StagedAppUpdate::ManualFolder {
            folder_path: extract_dir,
        });
    }

    let staged_exe = exe_dir.join("lumeview.update.exe");
    fs::copy(&new_exe, &staged_exe).context("写入临时更新程序失败")?;

    Ok(StagedAppUpdate::ReadyToRestart {
        staged_exe,
        target_exe: current_exe,
    })
}

const ARG_INTERNAL_APPLY_UPDATE: &str = "--internal-apply-update";
const ARG_INTERNAL_CLEANUP_UPDATE: &str = "--internal-cleanup-update";

/// Launches the staged `lumeview.update.exe` GUI binary in self-swap mode right before the
/// current process exits. Because the staged binary uses the Windows GUI subsystem, this never
/// flashes or hangs a CMD / Windows Terminal window and handles arbitrary Unicode paths cleanly.
pub fn launch_staged_update(staged_exe: &Path, target_exe: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        let pid = std::process::id().to_string();
        Command::new(staged_exe)
            .arg(ARG_INTERNAL_APPLY_UPDATE)
            .arg(pid)
            .arg(target_exe)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("启动更新替换程序失败")?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (staged_exe, target_exe);
        Err(anyhow!("自动替换重启仅支持 Windows"))
    }
}

/// Handles internal self-update CLI modes invoked during an in-place portable upgrade.
///
/// Returns `Some(exit_code)` when the process ran as the update helper and should exit
/// immediately; returns `None` for normal app startup (after spawning background cleanup if
/// `--internal-cleanup-update` was passed).
pub fn handle_internal_update_args() -> Option<i32> {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if args.first().and_then(|s| s.to_str()) == Some(ARG_INTERNAL_APPLY_UPDATE) {
        let old_pid = args
            .get(1)
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        let Some(target_exe) = args.get(2).map(PathBuf::from) else {
            return Some(1);
        };
        let ok = apply_self_update_helper(old_pid, &target_exe).is_ok();
        return Some(if ok { 0 } else { 1 });
    }

    if args.first().and_then(|s| s.to_str()) == Some(ARG_INTERNAL_CLEANUP_UPDATE)
        && let Some(staged_exe) = args.get(1).map(PathBuf::from)
    {
        // Strictly restrict cleanup to `lumeview.update.exe` in the current executable's directory
        // so `--internal-cleanup-update` can never be abused to delete arbitrary user files.
        let allowed = staged_exe
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("lumeview.update.exe"))
            && std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().and_then(|d| fs::canonicalize(d).ok()))
                .zip(staged_exe.parent().and_then(|d| fs::canonicalize(d).ok()))
                .is_some_and(|(cur_dir, staged_dir)| cur_dir == staged_dir);
        if allowed {
            std::thread::spawn(move || {
                for _ in 0..30 {
                    if !staged_exe.exists() || fs::remove_file(&staged_exe).is_ok() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(150));
                }
            });
        }
    }

    None
}

/// Strips internal update flags from `std::env::args_os()` so they are never treated as media paths.
pub fn filter_startup_paths(args: impl IntoIterator<Item = std::ffi::OsString>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        if arg.to_str() == Some(ARG_INTERNAL_CLEANUP_UPDATE) {
            let _ = iter.next();
            continue;
        }
        if arg.to_str() == Some(ARG_INTERNAL_APPLY_UPDATE) {
            let _ = iter.next();
            let _ = iter.next();
            continue;
        }
        out.push(PathBuf::from(arg));
    }
    out
}

fn apply_self_update_helper(old_pid: u32, target_exe: &Path) -> Result<()> {
    let self_exe = std::env::current_exe().context("无法获取更新程序路径")?;
    wait_for_pid_exit(old_pid, Duration::from_secs(15));
    atomic_replace_exe_with_retry(&self_exe, target_exe, 60, Duration::from_millis(100))?;

    Command::new(target_exe)
        .arg(ARG_INTERNAL_CLEANUP_UPDATE)
        .arg(&self_exe)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("重启新版 LumeView 失败")?;
    Ok(())
}

/// Atomically replaces `dst` with a flushed copy of `src` using a rollback-safe `.bak` swap,
/// ensuring an interrupted write or AV lock never leaves `lumeview.exe` truncated on disk.
fn atomic_replace_exe_with_retry(
    src: &Path,
    dst: &Path,
    attempts: usize,
    delay: Duration,
) -> Result<()> {
    let parent = dst.parent().unwrap_or_else(|| Path::new("."));
    let tmp = parent.join(format!("lumeview.exe.new.{}.tmp", std::process::id()));
    let bak = parent.join(format!("lumeview.exe.bak.{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let _ = fs::remove_file(&bak);

    {
        let mut src_f = File::open(src).context("无法读取暂存更新程序")?;
        let mut tmp_f = File::create(&tmp).context("无法创建临时更新副本")?;
        std::io::copy(&mut src_f, &mut tmp_f)?;
        tmp_f.sync_all()?;
    }

    let mut last_err = None;
    let had_dst = dst.exists();
    for _ in 0..attempts.max(1) {
        if had_dst {
            match fs::rename(dst, &bak) {
                Ok(()) => {}
                Err(e) => {
                    last_err = Some(e);
                    std::thread::sleep(delay);
                    continue;
                }
            }
        }
        match fs::rename(&tmp, dst) {
            Ok(()) => {
                if had_dst {
                    let _ = fs::remove_file(&bak);
                }
                return Ok(());
            }
            Err(e) => {
                if had_dst {
                    let _ = fs::rename(&bak, dst);
                }
                last_err = Some(e);
                std::thread::sleep(delay);
            }
        }
    }

    let _ = fs::remove_file(&tmp);
    let _ = fs::remove_file(&bak);
    Err(last_err
        .map(anyhow::Error::from)
        .unwrap_or_else(|| anyhow!("覆盖目标可执行文件失败")))
}

#[cfg(windows)]
fn wait_for_pid_exit(pid: u32, timeout: Duration) {
    if pid == 0 {
        return;
    }
    const SYNCHRONIZE: u32 = 0x0010_0000;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> isize;
        fn WaitForSingleObject(handle: isize, milliseconds: u32) -> u32;
        fn CloseHandle(handle: isize) -> i32;
    }
    unsafe {
        let handle = OpenProcess(SYNCHRONIZE, 0, pid);
        if handle != 0 {
            let ms = timeout.as_millis().min(u32::MAX as u128) as u32;
            let _ = WaitForSingleObject(handle, ms);
            let _ = CloseHandle(handle);
        }
    }
}

#[cfg(not(windows))]
fn wait_for_pid_exit(_pid: u32, _timeout: Duration) {}

/// Opens a validated HTTPS/HTTP URL or existing local directory using the native Windows Shell (`ShellExecuteW`).
/// Initializes STA COM if needed so it is safe to call from background worker threads
/// (never call synchronously inside a GPUI event listener on the UI thread).
pub fn open_external_target(target: &str) -> Result<()> {
    let trimmed = target.trim();
    let lower = trimmed.to_ascii_lowercase();
    let is_http_url = lower.starts_with("https://") || lower.starts_with("http://");
    let is_local_dir = !is_http_url && Path::new(trimmed).is_dir();
    if !is_http_url && !is_local_dir {
        return Err(anyhow!(
            "拒绝打开不受信任的外部目标（仅支持 http/https 链接或本地目录）"
        ));
    }
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::{null, null_mut};

        const COINIT_APARTMENTTHREADED: u32 = 2;
        const COINIT_DISABLE_OLE1DDE: u32 = 4;

        #[link(name = "ole32")]
        unsafe extern "system" {
            fn CoInitializeEx(pv_reserved: *mut core::ffi::c_void, dw_co_init: u32) -> i32;
            fn CoUninitialize();
        }
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn ShellExecuteW(
                hwnd: isize,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }
        let co_hr = unsafe {
            CoInitializeEx(
                null_mut(),
                COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
            )
        };
        let need_uninit = co_hr == 0 || co_hr == 1;
        let op: Vec<u16> = OsStr::new("open")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let file: Vec<u16> = OsStr::new(trimmed)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let rc = unsafe { ShellExecuteW(0, op.as_ptr(), file.as_ptr(), null(), null(), 1) };
        if need_uninit {
            unsafe { CoUninitialize() };
        }
        if rc <= 32 {
            return Err(anyhow!("打开目标失败 (ShellExecuteW 返回 {rc})"));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = trimmed;
        Ok(())
    }
}

fn set_stage(
    progress: &Arc<Mutex<TransferProgress>>,
    phase: TransferPhase,
    stage: String,
    downloaded: u64,
    total: u64,
) {
    let mut g = progress.lock();
    g.phase = phase;
    g.stage = stage;
    g.downloaded = downloaded;
    g.total = total;
}

/// Resolves Windows inbox `tar.exe` from `%SystemRoot%\System32` so portable builds run from
/// `Downloads\` can never be hijacked by a planted `tar.exe` in the executable or working dir.
fn resolve_system_tar() -> PathBuf {
    if let Some(sys_root) = std::env::var_os("SystemRoot") {
        let p = PathBuf::from(sys_root).join("System32").join("tar.exe");
        if p.is_file() {
            return p;
        }
    }
    PathBuf::from(r"C:\Windows\System32\tar.exe")
}

/// Resolves `7z.exe` from standard fixed Program Files locations (never bare PATH / CWD lookup).
fn resolve_installed_7z() -> Option<PathBuf> {
    for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(env_key) {
            let p = PathBuf::from(base).join("7-Zip").join("7z.exe");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    for fixed in [
        r"C:\Program Files\7-Zip\7z.exe",
        r"C:\Program Files (x86)\7-Zip\7z.exe",
    ] {
        let p = PathBuf::from(fixed);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn extract_archive(archive: &Path, dest: &Path) -> Result<()> {
    let tar_path = resolve_system_tar();
    let mut cmd = hidden_cmd_path(&tar_path);
    cmd.args(["-xf"])
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let out = cmd.output();
    if let Ok(o) = out {
        if o.status.success() {
            return Ok(());
        }
        // On legacy Windows 10 builds where inbox tar.exe lacks 7z support, try installed 7z.exe.
        let is_7z = archive
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("7z"));
        if is_7z {
            if let Some(z_path) = resolve_installed_7z() {
                let mut z = hidden_cmd_path(&z_path);
                z.args(["x", "-y", &format!("-o{}", dest.display()), "--"])
                    .arg(archive)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                if let Ok(zo) = z.output()
                    && zo.status.success()
                {
                    return Ok(());
                }
            }
            return Err(anyhow!(
                "系统内置 tar.exe 无法解压 .7z（Windows 11 / 新版 Windows 10 原生支持），请安装 7-Zip 或前往发布页手动解压 libmpv-2.dll"
            ));
        }
        let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
        return Err(anyhow!(
            "解压失败: {}",
            if err.is_empty() {
                format!("tar 退出码 {:?}", o.status.code())
            } else {
                err
            }
        ));
    }
    Err(anyhow!("无法调用系统 System32\\tar.exe 解压压缩包"))
}

fn hidden_cmd_path(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Verifies `p` is a regular (non-symlink) file whose canonical path stays within `root_canon`.
fn is_safe_extracted_file(p: &Path, root_canon: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(p) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return false;
    }
    fs::canonicalize(p).is_ok_and(|c| c.starts_with(root_canon))
}

fn find_file_recursive(root: &Path, names: &[&str]) -> Option<PathBuf> {
    let root_canon = fs::canonicalize(root).ok()?;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if fs::canonicalize(&p).is_ok_and(|c| c.starts_with(&root_canon)) {
                    stack.push(p);
                }
            } else if meta.is_file()
                && fs::canonicalize(&p).is_ok_and(|c| c.starts_with(&root_canon))
                && let Some(fname) = p.file_name().and_then(|s| s.to_str())
                && names.iter().any(|n| fname.eq_ignore_ascii_case(n))
            {
                return Some(p);
            }
        }
    }
    None
}

fn short_date(iso: &str) -> String {
    iso.split('T').next().unwrap_or(iso).to_string()
}

fn sanitize_filename(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Parses full GitHub Release Markdown notes into structured blocks without truncating content.
pub fn parse_release_notes_markdown(body: &str) -> Vec<ReleaseNoteBlock> {
    let mut blocks = Vec::new();
    let mut in_code = false;
    let mut code_lines: Vec<String> = Vec::new();

    for raw_line in body.lines() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();

        if trimmed.starts_with("```") {
            if in_code {
                if !code_lines.is_empty() {
                    blocks.push(ReleaseNoteBlock::CodeBlock {
                        lines: std::mem::take(&mut code_lines),
                    });
                }
                in_code = false;
            } else {
                in_code = true;
            }
            continue;
        }
        if in_code {
            code_lines.push(line.to_string());
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        // Skip horizontal rules like `---`, `***`, `___`.
        if trimmed.len() >= 3
            && (trimmed.chars().all(|c| c == '-')
                || trimmed.chars().all(|c| c == '*')
                || trimmed.chars().all(|c| c == '_'))
        {
            continue;
        }

        // Markdown headings (`#` .. `####`).
        if trimmed.starts_with('#') {
            let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
            if hashes <= 6 && trimmed.as_bytes().get(hashes) == Some(&b' ') {
                let text = clean_inline_markdown(trimmed[hashes + 1..].trim());
                if !text.is_empty() {
                    blocks.push(ReleaseNoteBlock::Heading {
                        level: hashes as u8,
                        text,
                    });
                    continue;
                }
            }
        }

        // Bullet / numbered list items (supporting nested indentation).
        let leading_spaces = line
            .bytes()
            .take_while(|&b| b == b' ' || b == b'\t')
            .count();
        let after_indent = &line[leading_spaces..];
        let bullet_rest = if let Some(r) = after_indent
            .strip_prefix("- ")
            .or_else(|| after_indent.strip_prefix("* "))
            .or_else(|| after_indent.strip_prefix("+ "))
        {
            Some(r)
        } else {
            let digits = after_indent
                .bytes()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if digits > 0 && digits <= 3 {
                after_indent[digits..]
                    .strip_prefix(". ")
                    .or_else(|| after_indent[digits..].strip_prefix(") "))
            } else {
                None
            }
        };

        if let Some(rest) = bullet_rest {
            let indent = (leading_spaces / 2).min(2) as u8;
            let (lead, text) = split_bold_lead(rest.trim());
            if lead.is_some() || !text.is_empty() {
                blocks.push(ReleaseNoteBlock::Bullet { indent, lead, text });
                continue;
            }
        }

        let clean = clean_inline_markdown(trimmed);
        if !clean.is_empty() {
            blocks.push(ReleaseNoteBlock::Paragraph { text: clean });
        }
    }

    if in_code && !code_lines.is_empty() {
        blocks.push(ReleaseNoteBlock::CodeBlock { lines: code_lines });
    }
    blocks
}

fn split_bold_lead(raw: &str) -> (Option<String>, String) {
    if let Some(after_open) = raw.strip_prefix("**")
        && let Some(end_idx) = after_open.find("**")
    {
        let lead_raw = &after_open[..end_idx];
        let tail_raw = after_open[end_idx + 2..].trim_start();
        let lead_clean = clean_inline_markdown(lead_raw);
        if !lead_clean.is_empty() {
            let tail_trimmed = tail_raw
                .strip_prefix('：')
                .or_else(|| tail_raw.strip_prefix(':'))
                .or_else(|| tail_raw.strip_prefix("—"))
                .or_else(|| tail_raw.strip_prefix('-'))
                .map(str::trim_start)
                .unwrap_or(tail_raw);
            let tail_clean = clean_inline_markdown(tail_trimmed);
            return (Some(lead_clean), tail_clean);
        }
    }
    (None, clean_inline_markdown(raw))
}

fn clean_inline_markdown(input: &str) -> String {
    // 1. Replace `[label](url)` with `label`.
    let mut link_cleaned = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(lb) = rest.find('[') {
        link_cleaned.push_str(&rest[..lb]);
        let after_lb = &rest[lb + 1..];
        if let Some(rb) = after_lb.find("](") {
            let label = &after_lb[..rb];
            let after_mid = &after_lb[rb + 2..];
            if let Some(rp) = after_mid.find(')') {
                link_cleaned.push_str(label);
                rest = &after_mid[rp + 1..];
                continue;
            }
        }
        link_cleaned.push('[');
        rest = after_lb;
    }
    link_cleaned.push_str(rest);

    // 2. Strip emphasis (`**`, `__`) and inline code backticks cleanly.
    let no_bold = link_cleaned.replace("**", "").replace("__", "");
    let mut out = String::with_capacity(no_bold.len());
    for ch in no_bold.chars() {
        if ch != '`' {
            out.push(ch);
        }
    }
    out.trim().to_string()
}

/// Compares semantic version tags such as `"v0.2.0"` and `"0.1.9"`.
pub fn compare_semver(a: &str, b: &str) -> Ordering {
    let pa = parse_semver(a);
    let pb = parse_semver(b);
    pa.0.cmp(&pb.0)
        .then_with(|| pa.1.cmp(&pb.1))
        .then_with(|| pa.2.cmp(&pb.2))
        .then_with(|| match (pa.3.is_empty(), pb.3.is_empty()) {
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            _ => pa.3.cmp(&pb.3),
        })
}

fn parse_semver(raw: &str) -> (u64, u64, u64, String) {
    let s = raw.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, p.to_string()),
        None => (s, String::new()),
    };
    let mut parts = core.split('.');
    let major = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    (major, minor, patch, pre)
}

/// Extracts a 64-hex SHA-256 digest from checksum files (`<hex>  <filename>`) or release notes,
/// matching the target filename by exact basename token rather than substring containment.
pub fn extract_sha256_from_text(text: &str, target_filename: Option<&str>) -> Option<String> {
    if let Some(target) = target_filename {
        let target_lower = target.to_ascii_lowercase();
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let matches_target = trimmed.split_whitespace().any(|tok| {
                let cleaned = tok
                    .trim_matches(|c: char| {
                        matches!(c, '`' | '*' | '"' | '\'' | '(' | ')' | ':' | ',' | ';')
                    })
                    .trim_start_matches("./")
                    .trim_start_matches(".\\");
                let base = cleaned.rsplit(&['/', '\\'][..]).next().unwrap_or(cleaned);
                base.eq_ignore_ascii_case(&target_lower)
            });
            if matches_target && let Some(hex) = find_64_hex_token(trimmed) {
                return Some(hex);
            }
        }
    }
    if target_filename.is_none() {
        for line in text.lines() {
            if line.to_ascii_lowercase().contains("sha256")
                && let Some(hex) = find_64_hex_token(line)
            {
                return Some(hex);
            }
        }
    }
    None
}

fn find_64_hex_token(line: &str) -> Option<String> {
    for tok in line.split(|c: char| !c.is_ascii_hexdigit()) {
        if tok.len() == 64 && tok.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(tok.to_ascii_lowercase());
        }
    }
    None
}

/// Parses an HTTP/HTTPS URL into `(is_https, host, port, path_and_query)`.
pub fn parse_http_url(url: &str) -> Result<(bool, String, u16, String)> {
    let trimmed = url.trim();
    let (is_https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(anyhow!("仅支持 HTTP/HTTPS 链接: {trimmed}"));
    };

    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        if let Ok(port_num) = p.parse::<u16>() {
            (h.to_string(), port_num)
        } else {
            (authority.to_string(), if is_https { 443 } else { 80 })
        }
    } else {
        (authority.to_string(), if is_https { 443 } else { 80 })
    };
    if host.is_empty() {
        return Err(anyhow!("URL 主机名为空: {trimmed}"));
    }
    Ok((is_https, host, port, path.to_string()))
}

#[cfg(windows)]
fn http_get_text(url: &str) -> Result<String> {
    let mut buf = Vec::new();
    win_net::winhttp_request(url, None, &mut |chunk, _, _| {
        if buf.len().saturating_add(chunk.len()) > 8 * 1024 * 1024 {
            return Err(anyhow!("API 响应超出 8 MB 上限"));
        }
        buf.extend_from_slice(chunk);
        Ok(())
    })?;
    String::from_utf8(buf).context("服务器返回内容不是有效 UTF-8")
}

#[cfg(windows)]
fn http_download_file(
    url: &str,
    dest: &Path,
    fallback_total: u64,
    progress: &Arc<Mutex<TransferProgress>>,
    cancel: &Arc<AtomicBool>,
) -> Result<()> {
    let mut file =
        File::create(dest).with_context(|| format!("无法创建文件: {}", dest.display()))?;
    let mut written: u64 = 0;
    win_net::winhttp_request(url, Some(cancel), &mut |chunk, _dl, total| {
        if cancel.load(AtomicOrdering::Relaxed) {
            return Err(anyhow!("下载已取消"));
        }
        file.write_all(chunk)?;
        written = written.saturating_add(chunk.len() as u64);
        let mut g = progress.lock();
        g.downloaded = written;
        g.total = if total > 0 { total } else { fallback_total };
        Ok(())
    })?;
    file.flush()?;
    Ok(())
}

#[cfg(not(windows))]
fn http_get_text(_url: &str) -> Result<String> {
    Err(anyhow!("原生 WinHTTP 仅支持 Windows"))
}

#[cfg(not(windows))]
fn http_download_file(
    _url: &str,
    _dest: &Path,
    _fallback_total: u64,
    _progress: &Arc<Mutex<TransferProgress>>,
    _cancel: &Arc<AtomicBool>,
) -> Result<()> {
    Err(anyhow!("原生 WinHTTP 仅支持 Windows"))
}

/// Computes lowercase hex SHA-256 of a file using Windows CNG (`bcrypt.dll`).
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file =
        File::open(path).with_context(|| format!("无法打开待校验文件: {}", path.display()))?;
    #[cfg(windows)]
    {
        win_cng::sha256_reader(&mut file)
    }
    #[cfg(not(windows))]
    {
        let _ = &mut file;
        Err(anyhow!("CNG SHA-256 仅支持 Windows"))
    }
}

#[cfg(windows)]
mod win_net {
    use super::*;
    use std::ffi::{OsStr, c_void};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};

    #[allow(clippy::upper_case_acronyms)]
    type HINTERNET = *mut c_void;
    #[allow(clippy::upper_case_acronyms)]
    type BOOL = i32;
    pub type ChunkCallback<'a> = &'a mut dyn FnMut(&[u8], u64, u64) -> Result<()>;

    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_QUERY_CONTENT_LENGTH: u32 = 5;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
    const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
    const WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP: u32 = 1;

    #[link(name = "winhttp")]
    unsafe extern "system" {
        fn WinHttpOpen(
            psz_agent_w: *const u16,
            dw_access_type: u32,
            psz_proxy_w: *const u16,
            psz_proxy_bypass_w: *const u16,
            dw_flags: u32,
        ) -> HINTERNET;
        fn WinHttpSetTimeouts(
            h_internet: HINTERNET,
            n_resolve_timeout: i32,
            n_connect_timeout: i32,
            n_send_timeout: i32,
            n_receive_timeout: i32,
        ) -> BOOL;
        fn WinHttpConnect(
            h_session: HINTERNET,
            pswz_server_name: *const u16,
            n_server_port: u16,
            dw_reserved: u32,
        ) -> HINTERNET;
        fn WinHttpOpenRequest(
            h_connect: HINTERNET,
            pwsz_verb: *const u16,
            pwsz_object_name: *const u16,
            pwsz_version: *const u16,
            pwsz_referrer: *const u16,
            ppwsz_accept_types: *const *const u16,
            dw_flags: u32,
        ) -> HINTERNET;
        fn WinHttpSetOption(
            h_internet: HINTERNET,
            dw_option: u32,
            lp_buffer: *const c_void,
            dw_buffer_length: u32,
        ) -> BOOL;
        fn WinHttpSendRequest(
            h_request: HINTERNET,
            lpsz_headers: *const u16,
            dw_headers_length: u32,
            lp_optional: *mut c_void,
            dw_optional_length: u32,
            dw_total_length: u32,
            dw_context: usize,
        ) -> BOOL;
        fn WinHttpReceiveResponse(h_request: HINTERNET, lp_reserved: *mut c_void) -> BOOL;
        fn WinHttpQueryHeaders(
            h_request: HINTERNET,
            dw_info_level: u32,
            pwsz_name: *const u16,
            lp_buffer: *mut c_void,
            lpdw_buffer_length: *mut u32,
            lpdw_index: *mut u32,
        ) -> BOOL;
        fn WinHttpReadData(
            h_request: HINTERNET,
            lp_buffer: *mut c_void,
            dw_number_of_bytes_to_read: u32,
            lpdw_number_of_bytes_read: *mut u32,
        ) -> BOOL;
        fn WinHttpCloseHandle(h_internet: HINTERNET) -> BOOL;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLastError() -> u32;
    }

    struct HandleGuard(HINTERNET);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn winhttp_request(
        url: &str,
        cancel: Option<&Arc<AtomicBool>>,
        on_chunk: ChunkCallback<'_>,
    ) -> Result<()> {
        let (is_https, host, port, path) = parse_http_url(url)?;
        if !is_https {
            return Err(anyhow!("更新器仅允许 HTTPS 安全连接: {url}"));
        }
        let host_lower = host.to_ascii_lowercase();
        let allowed_host = host_lower == "github.com"
            || host_lower.ends_with(".github.com")
            || host_lower == "githubusercontent.com"
            || host_lower.ends_with(".githubusercontent.com");
        if !allowed_host {
            return Err(anyhow!("拒绝连接非官方 GitHub 更新源: {host}"));
        }
        let ua = to_wide(&format!("LumeView/{APP_VERSION}"));

        let mut session = unsafe {
            WinHttpOpen(
                ua.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            )
        };
        if session.is_null() {
            session = unsafe {
                WinHttpOpen(
                    ua.as_ptr(),
                    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                    null(),
                    null(),
                    0,
                )
            };
        }
        if session.is_null() {
            let err = unsafe { GetLastError() };
            return Err(anyhow!("初始化 WinHTTP 失败 (错误码 {err})"));
        }
        let _session_guard = HandleGuard(session);

        unsafe {
            WinHttpSetTimeouts(session, 10_000, 15_000, 20_000, 45_000);
        }

        let host_w = to_wide(&host);
        let connect = unsafe { WinHttpConnect(session, host_w.as_ptr(), port, 0) };
        if connect.is_null() {
            let err = unsafe { GetLastError() };
            return Err(anyhow!("连接 {host} 失败 (WinHTTP {err})"));
        }
        let _connect_guard = HandleGuard(connect);

        let verb_w = to_wide("GET");
        let path_w = to_wide(&path);
        let flags = if is_https { WINHTTP_FLAG_SECURE } else { 0 };
        let req = unsafe {
            WinHttpOpenRequest(
                connect,
                verb_w.as_ptr(),
                path_w.as_ptr(),
                null(),
                null(),
                null(),
                flags,
            )
        };
        if req.is_null() {
            let err = unsafe { GetLastError() };
            return Err(anyhow!("创建 HTTPS 请求失败 (WinHTTP {err})"));
        }
        let _req_guard = HandleGuard(req);

        // Allow HTTPS->HTTPS redirects (e.g. GitHub -> objects.githubusercontent.com) while
        // strictly blocking HTTPS->HTTP plaintext downgrade redirects.
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        unsafe {
            WinHttpSetOption(
                req,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&policy as *const u32).cast::<c_void>(),
                std::mem::size_of::<u32>() as u32,
            );
        }

        let headers_w = to_wide("Accept: application/vnd.github+json\r\n");
        let sent = unsafe {
            WinHttpSendRequest(
                req,
                headers_w.as_ptr(),
                (headers_w.len() - 1) as u32,
                null_mut(),
                0,
                0,
                0,
            )
        };
        if sent == 0 {
            let err = unsafe { GetLastError() };
            return Err(anyhow!(
                "网络请求发送失败 (WinHTTP {err})，请检查网络或系统代理"
            ));
        }

        if unsafe { WinHttpReceiveResponse(req, null_mut()) } == 0 {
            let err = unsafe { GetLastError() };
            return Err(anyhow!("等待服务器响应失败 (WinHTTP {err})"));
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        if unsafe {
            WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast::<c_void>(),
                &mut status_len,
                null_mut(),
            )
        } == 0
        {
            let err = unsafe { GetLastError() };
            return Err(anyhow!("读取 HTTP 响应状态码失败 (WinHTTP {err})"));
        }
        if !(200..300).contains(&status) {
            return Err(anyhow!("服务器返回 HTTP {status}"));
        }

        // Parse Content-Length as string so >4GB or 64-bit sizes never truncate.
        let mut cl_buf = [0u16; 32];
        let mut cl_bytes = (cl_buf.len() * 2) as u32;
        let total = if unsafe {
            WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_CONTENT_LENGTH,
                null(),
                cl_buf.as_mut_ptr().cast::<c_void>(),
                &mut cl_bytes,
                null_mut(),
            )
        } != 0
        {
            let count = (cl_bytes as usize / 2).min(cl_buf.len());
            String::from_utf16_lossy(&cl_buf[..count])
                .trim()
                .parse::<u64>()
                .unwrap_or(0)
        } else {
            0
        };

        let mut buf = vec![0u8; 64 * 1024];
        let mut downloaded: u64 = 0;
        loop {
            if cancel.is_some_and(|c| c.load(AtomicOrdering::Relaxed)) {
                return Err(anyhow!("下载已取消"));
            }
            let mut read_len: u32 = 0;
            let ok = unsafe {
                WinHttpReadData(
                    req,
                    buf.as_mut_ptr().cast::<c_void>(),
                    buf.len() as u32,
                    &mut read_len,
                )
            };
            if ok == 0 {
                let err = unsafe { GetLastError() };
                return Err(anyhow!("读取网络数据中断 (WinHTTP {err})"));
            }
            if read_len == 0 {
                break;
            }
            downloaded = downloaded.saturating_add(read_len as u64);
            on_chunk(&buf[..read_len as usize], downloaded, total)?;
        }
        Ok(())
    }
}

#[cfg(windows)]
mod win_cng {
    use super::*;
    use std::ffi::{OsStr, c_void};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};

    type NtStatus = i32;
    type BcryptAlgHandle = *mut c_void;
    type BcryptHashHandle = *mut c_void;

    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptOpenAlgorithmProvider(
            ph_algorithm: *mut BcryptAlgHandle,
            psz_alg_id: *const u16,
            psz_implementation: *const u16,
            dw_flags: u32,
        ) -> NtStatus;
        fn BCryptCloseAlgorithmProvider(h_algorithm: BcryptAlgHandle, dw_flags: u32) -> NtStatus;
        fn BCryptCreateHash(
            h_algorithm: BcryptAlgHandle,
            ph_hash: *mut BcryptHashHandle,
            pb_hash_object: *mut u8,
            cb_hash_object: u32,
            pb_secret: *mut u8,
            cb_secret: u32,
            dw_flags: u32,
        ) -> NtStatus;
        fn BCryptHashData(
            h_hash: BcryptHashHandle,
            pb_input: *const u8,
            cb_input: u32,
            dw_flags: u32,
        ) -> NtStatus;
        fn BCryptFinishHash(
            h_hash: BcryptHashHandle,
            pb_output: *mut u8,
            cb_output: u32,
            dw_flags: u32,
        ) -> NtStatus;
        fn BCryptDestroyHash(h_hash: BcryptHashHandle) -> NtStatus;
    }

    pub fn sha256_reader(reader: &mut impl Read) -> Result<String> {
        let alg_id: Vec<u16> = OsStr::new("SHA256")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut alg: BcryptAlgHandle = null_mut();
        let st = unsafe { BCryptOpenAlgorithmProvider(&mut alg, alg_id.as_ptr(), null(), 0) };
        if st < 0 || alg.is_null() {
            return Err(anyhow!("初始化 CNG SHA256 失败 (0x{:08x})", st as u32));
        }

        struct AlgGuard(BcryptAlgHandle);
        impl Drop for AlgGuard {
            fn drop(&mut self) {
                unsafe { BCryptCloseAlgorithmProvider(self.0, 0) };
            }
        }
        let _alg_guard = AlgGuard(alg);

        let mut hash: BcryptHashHandle = null_mut();
        let st = unsafe { BCryptCreateHash(alg, &mut hash, null_mut(), 0, null_mut(), 0, 0) };
        if st < 0 || hash.is_null() {
            return Err(anyhow!("创建 CNG SHA256 句柄失败 (0x{:08x})", st as u32));
        }

        struct HashGuard(BcryptHashHandle);
        impl Drop for HashGuard {
            fn drop(&mut self) {
                unsafe { BCryptDestroyHash(self.0) };
            }
        }
        let _hash_guard = HashGuard(hash);

        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            let st = unsafe { BCryptHashData(hash, buf.as_ptr(), n as u32, 0) };
            if st < 0 {
                return Err(anyhow!("SHA256 分块计算失败 (0x{:08x})", st as u32));
            }
        }

        let mut digest = [0u8; 32];
        let st = unsafe { BCryptFinishHash(hash, digest.as_mut_ptr(), 32, 0) };
        if st < 0 {
            return Err(anyhow!("SHA256 收尾失败 (0x{:08x})", st as u32));
        }

        let mut hex = String::with_capacity(64);
        for b in digest {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{b:02x}");
        }
        Ok(hex)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_semver_orders_versions_and_prereleases() {
        assert_eq!(compare_semver("v0.2.0", "0.1.0"), Ordering::Greater);
        assert_eq!(compare_semver("v0.1.0", "0.1.0"), Ordering::Equal);
        assert_eq!(compare_semver("0.1.0", "v0.1.1"), Ordering::Less);
        assert_eq!(compare_semver("v1.0.0", "v1.0.0-rc.1"), Ordering::Greater);
        assert_eq!(compare_semver("v0.10.0", "v0.2.9"), Ordering::Greater);
    }

    #[test]
    fn parse_http_url_extracts_scheme_host_port_and_path() {
        let (https, host, port, path) =
            parse_http_url("https://api.github.com/repos/reworld/lumeview/releases/latest")
                .unwrap();
        assert!(https);
        assert_eq!(host, "api.github.com");
        assert_eq!(port, 443);
        assert_eq!(path, "/repos/reworld/lumeview/releases/latest");

        let (https2, host2, port2, path2) =
            parse_http_url("http://127.0.0.1:8080/test?a=1").unwrap();
        assert!(!https2);
        assert_eq!(host2, "127.0.0.1");
        assert_eq!(port2, 8080);
        assert_eq!(path2, "/test?a=1");
    }

    #[test]
    fn extract_sha256_matches_checksum_files_and_release_notes() {
        let sha_txt = "82862d7fe56656b42ee7fcb1645424a489803aef7e033ac8c7a40c4bfe8ecfa0 mpv-dev-lgpl-x86_64-20261229-git-58b912f0c0.7z\n";
        assert_eq!(
            extract_sha256_from_text(
                sha_txt,
                Some("mpv-dev-lgpl-x86_64-20261229-git-58b912f0c0.7z")
            )
            .as_deref(),
            Some("82862d7fe56656b42ee7fcb1645424a489803aef7e033ac8c7a40c4bfe8ecfa0")
        );

        let notes = "SHA256: `b900cd033c20b5f3f72fe179bd280d1eeb5a53a8f93415954d729689bfbf679d`";
        assert_eq!(
            extract_sha256_from_text(notes, None).as_deref(),
            Some("b900cd033c20b5f3f72fe179bd280d1eeb5a53a8f93415954d729689bfbf679d")
        );
    }

    #[test]
    fn parse_release_notes_markdown_preserves_full_structure() {
        let md = r#"## LumeView v0.3.0

轻量、极速的 [LumeView](https://example.com) 浏览器。

---

### ✨ 本次更新亮点

- **极简 / 专业双模式**：支持按 `E` 一键切换
  - 静图底部胶囊悬停浮现
- 普通列表项含 **加粗** 与 `代码`

```powershell
.\lumeview.exe --register
```
"#;
        let blocks = parse_release_notes_markdown(md);
        assert_eq!(
            blocks[0],
            ReleaseNoteBlock::Heading {
                level: 2,
                text: "LumeView v0.3.0".to_string()
            }
        );
        assert_eq!(
            blocks[1],
            ReleaseNoteBlock::Paragraph {
                text: "轻量、极速的 LumeView 浏览器。".to_string()
            }
        );
        assert_eq!(
            blocks[2],
            ReleaseNoteBlock::Heading {
                level: 3,
                text: "✨ 本次更新亮点".to_string()
            }
        );
        assert_eq!(
            blocks[3],
            ReleaseNoteBlock::Bullet {
                indent: 0,
                lead: Some("极简 / 专业双模式".to_string()),
                text: "支持按 E 一键切换".to_string(),
            }
        );
        assert_eq!(
            blocks[4],
            ReleaseNoteBlock::Bullet {
                indent: 1,
                lead: None,
                text: "静图底部胶囊悬停浮现".to_string(),
            }
        );
        assert_eq!(
            blocks[5],
            ReleaseNoteBlock::Bullet {
                indent: 0,
                lead: None,
                text: "普通列表项含 加粗 与 代码".to_string(),
            }
        );
        assert_eq!(
            blocks[6],
            ReleaseNoteBlock::CodeBlock {
                lines: vec![r".\lumeview.exe --register".to_string()],
            }
        );
    }

    #[test]
    fn pick_mpv_asset_never_falls_back_to_non_lgpl() {
        let gpl_only = vec![GhAsset {
            name: "mpv-dev-x86_64-20261229-git-abc.7z".to_string(),
            browser_download_url: "https://example.com/gpl.7z".to_string(),
            size: 100,
        }];
        assert!(pick_mpv_asset(&gpl_only).is_none());

        let mixed = vec![
            GhAsset {
                name: "mpv-dev-x86_64-20261229-git-abc.7z".to_string(),
                browser_download_url: "https://example.com/gpl.7z".to_string(),
                size: 100,
            },
            GhAsset {
                name: "mpv-dev-lgpl-x86_64-v3-20261229-git-abc.7z".to_string(),
                browser_download_url: "https://example.com/lgpl-v3.7z".to_string(),
                size: 100,
            },
            GhAsset {
                name: "mpv-dev-lgpl-x86_64-20261229-git-abc.7z".to_string(),
                browser_download_url: "https://example.com/lgpl.7z".to_string(),
                size: 100,
            },
        ];
        assert_eq!(
            pick_mpv_asset(&mixed).map(|a| a.name.as_str()),
            Some("mpv-dev-lgpl-x86_64-20261229-git-abc.7z")
        );
    }

    #[test]
    fn transfer_progress_ratios_are_bounded_and_monotonic() {
        let mut p = TransferProgress {
            phase: TransferPhase::Downloading,
            ..TransferProgress::default()
        };
        assert_eq!(p.download_ratio(), 0.0);
        let r0 = p.overall_ratio();
        assert!(r0.is_finite() && (0.0..=1.0).contains(&r0));

        p.total = 1000;
        p.downloaded = 500;
        let r_half = p.overall_ratio();
        assert!(r_half >= r0 && r_half <= 1.0);

        p.downloaded = 2000;
        assert_eq!(p.download_ratio(), 1.0);

        p.phase = TransferPhase::Verifying;
        let r_ver = p.overall_ratio();
        p.phase = TransferPhase::Extracting;
        let r_ext = p.overall_ratio();
        p.phase = TransferPhase::Installing;
        let r_inst = p.overall_ratio();
        p.phase = TransferPhase::Done;
        let r_done = p.overall_ratio();
        assert!(r_half <= r_ver && r_ver <= r_ext && r_ext <= r_inst && r_inst <= r_done);
        assert_eq!(r_done, 1.0);
    }

    #[cfg(windows)]
    #[test]
    fn cng_sha256_matches_nist_vectors() {
        let mut empty: &[u8] = b"";
        assert_eq!(
            win_cng::sha256_reader(&mut empty).unwrap(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        let mut abc: &[u8] = b"abc";
        assert_eq!(
            win_cng::sha256_reader(&mut abc).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "live GitHub API verification over WinHTTP"]
    fn live_winhttp_checks_github_releases() {
        let app = check_app_release().expect("check_app_release via WinHTTP");
        assert!(!app.tag_name.is_empty());
        assert!(
            app.asset_url.is_some(),
            "expected Windows zip asset in release"
        );
        eprintln!(
            "APP: {} ({}) sha={:?}",
            app.tag_name, app.published_at, app.expected_sha256
        );

        let mpv = check_mpv_release().expect("check_mpv_release via WinHTTP");
        assert!(mpv.asset_name.contains("mpv-dev"));
        assert!(mpv.checksum_url.is_some());
        eprintln!(
            "MPV: {} -> {} ({} B)",
            mpv.tag_name, mpv.asset_name, mpv.asset_size
        );

        let ff = check_ffmpeg_release().expect("check_ffmpeg_release via WinHTTP");
        assert!(ff.asset_name.ends_with(".zip"));
        assert!(ff.checksum_url.is_some());
        eprintln!(
            "FFMPEG: {} -> {} ({} B)",
            ff.tag_name, ff.asset_name, ff.asset_size
        );
    }

    #[test]
    fn filter_startup_paths_strips_internal_update_flags() {
        let args = vec![
            std::ffi::OsString::from(ARG_INTERNAL_CLEANUP_UPDATE),
            std::ffi::OsString::from(r"C:\apps\lumeview.update.exe"),
            std::ffi::OsString::from(r"D:\photos\img.jpg"),
        ];
        assert_eq!(
            filter_startup_paths(args),
            vec![PathBuf::from(r"D:\photos\img.jpg")]
        );

        let args2 = vec![
            std::ffi::OsString::from(ARG_INTERNAL_APPLY_UPDATE),
            std::ffi::OsString::from("12345"),
            std::ffi::OsString::from(r"C:\apps\lumeview.exe"),
        ];
        assert!(filter_startup_paths(args2).is_empty());
    }

    #[test]
    fn pick_ytdlp_asset_selects_windows_x64_exe() {
        let mk = |name: &str| GhAsset {
            name: name.to_string(),
            browser_download_url: format!("{}://{}/{}", "https", "downloads.test", name),
            size: 17_000_000,
        };
        let assets = vec![
            mk("yt-dlp"),
            mk("yt-dlp_x86.exe"),
            mk("yt-dlp_win.zip"),
            mk("yt-dlp.exe"),
            mk("SHA2-256SUMS"),
        ];
        let picked = pick_ytdlp_asset(&assets).expect("should pick yt-dlp.exe");
        assert_eq!(picked.name, "yt-dlp.exe");

        let sums = "\
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  yt-dlp_x86.exe\n\
bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb  yt-dlp.exe\n";
        assert_eq!(
            extract_sha256_from_text(sums, Some("yt-dlp.exe")).as_deref(),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        );
    }

    #[test]
    fn extract_sha256_rejects_substring_filename_collisions() {
        let sums = "\
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  yt-dlp.exe.sig\n\
cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc  evil-yt-dlp.exe\n";
        assert_eq!(extract_sha256_from_text(sums, Some("yt-dlp.exe")), None);
    }

    #[test]
    fn open_external_target_rejects_unsafe_schemes_and_unc() {
        assert!(open_external_target("file:///C:/Windows/System32/calc.exe").is_err());
        assert!(open_external_target("javascript:alert(1)").is_err());
        assert!(open_external_target(r"\\evil.invalid\share\payload.exe").is_err());
    }
}
