<p align="center">
  <img src="assets/lumeview_128.png" alt="LumeView Icon" width="88" height="88" />
</p>

<h1 align="center">LumeView</h1>

<p align="center">
  <strong>Ultra-fast, lightweight, GPU-accelerated Windows image, True RAW, 3D LUT color grading, manga/webtoon, HDR & online stream video viewer</strong>
</p>

<p align="center">
  <a href="README.md">简体中文</a> · <strong>English</strong>
</p>

<p align="center">
  <a href="https://github.com/reworld/lumeview/actions/workflows/ci.yml"><img src="https://github.com/reworld/lumeview/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/reworld/lumeview/releases"><img src="https://img.shields.io/github/v/release/reworld/lumeview?color=38bdf8" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%20x64-0ea5e9" alt="Windows x64" />
  <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20GPUI%20(D3D11)-f97316" alt="Rust + GPUI" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-22c55e" alt="MIT License" /></a>
</p>

<p align="center">
  <a href="#-screenshots">Screenshots</a> ·
  <a href="#-download--quick-start">Quick Start</a> ·
  <a href="#-key-features">Key Features</a> ·
  <a href="#-supported-formats">Formats</a> ·
  <a href="#-video-engines--components">Video & Streams</a> ·
  <a href="#-keyboard-shortcuts">Shortcuts</a> ·
  <a href="#-architecture--build">Build</a>
</p>

<p align="center">
  <img src="docs/screenshots/hero-pro-mode.jpg" alt="LumeView Pro Mode: native D3D11 rendering, EXIF inspector, RGB histogram, and filmstrip" width="960" />
  <br />
  <sub>Pro Review Mode: Native Direct3D 11 GPU rendering · Live EXIF & RGB/Luma Histogram · Bottom Filmstrip</sub>
</p>

---

**LumeView** is built with **Rust 2024 + GPUI 0.3.0 (native Windows Direct3D 11)** to solve the slow startup, sluggish panning, clunky photo culling, awkward webtoon reading, and weak video playback common in traditional image viewers.

| Single Portable Binary | Native GPU Rendering | Zero Bloat, Zero Telemetry | All-in-One Media Workflow |
| :--- | :--- | :--- | :--- |
| ~**15.6 MiB** (CI budget **19 MiB**) | Direct3D 11 pipeline, `< 0.5 ms` zoom & pan | No Electron / WebView2 / .NET; zero startup network | Photo culling, True RAW & 3D LUT export, manga/webtoon, HDR & online streams |

---

## 🖼️ Screenshots

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/screenshots/compare-split.jpg" alt="Multi-image SplitWipe and synchronized comparison" />
      <br />
      <strong>Multi-Image & Video Comparison (up to 16 items)</strong>
      <br />
      <sub>Collage, SyncedTile, draggable SplitWipe curtain, and Overlay with unified zoom & pan</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/screenshots/reader-double-page.jpg" alt="Double-page manga and comic reading mode" />
      <br />
      <strong>Multi-Mode Reader: Double Page / Scroll / Seamless Webtoon</strong>
      <br />
      <sub>Cover-page alignment, wide-spread solo, LTR ⇄ Manga RTL, and zero-gap virtualized webtoon scroll</sub>
    </td>
  </tr>
  <tr>
    <td align="center" colspan="2">
      <img src="docs/screenshots/grid-overview.jpg" alt="Grid overview gallery mode" width="840" />
      <br />
      <strong>Grid Overview Gallery</strong>
      <br />
      <sub>Responsive full-window thumbnail grid; click any item to jump straight into single-page inspection</sub>
    </td>
  </tr>
</table>

---

## 📥 Download & Quick Start

1. Download `lumeview-windows-x64.zip` from [**GitHub Releases**](../../releases/latest) (portable **Scoop** and **WinGet** manifests are also available in `packaging/`).
2. Extract and run `lumeview.exe` directly — ready out of the box for images, manga/webtoons, and camera RAWs (supports drag-and-drop and CLI arguments).
3. **Optional one-click enhancements** (inside **Settings** at the top-right):
   - **File Associations & Context Menu**: **Settings → File Associations** enables Explorer context menu and three preset tiers (`Core / Common / All`) under `HKCU` with no admin privileges required (`--register` / `--unregister` also supported).
   - **GPU Video Decode, HDR & Online Streams**: **Settings → Video & Components** downloads and SHA-256 verifies official LGPL `libmpv-2.dll`, `FFmpeg`, and optional `yt-dlp` (for webpage links like YouTube / Bilibili).
   - **Shortcut Editor & On-Demand Updates**: Visually rebind shortcuts in **Settings → Shortcuts** and check for updates manually in **Settings → About & Updates**.

---

## ✨ Key Features

### ⚡ Minimal / Pro Dual Mode & Instant Cold Start
- **Minimal-first startup**: Double-clicking a photo opens straight into Minimal Mode with zero chrome and no background thumbnail storms; a floating bottom pill stays hidden until you hover near the bottom edge. Press `E` to toggle Pro Mode anytime.
- **Fast Camera Preview & On-Demand True RAW**: Extracts embedded camera previews in milliseconds via pure-Rust `File + Seek`. Click **Decode True RAW** whenever you need full-sensor grading or export — powered by built-in pure-Rust `flashraw` demosaicing (`EdgeAware` + chroma denoise + subtle luma sharpen) that stays locked during zoom, copy, and full-res export.
- **ICC Color Management & Non-Destructive Diagnostics**: Built-in `moxcms` converts Display P3 / Adobe RGB profiles to sRGB; optional **Clipping Warnings** (red highlights / blue shadows), **Focus Peaking**, and **Shadow Boost** preview without touching originals.
- **Live Folder Watch & Two-Tier Cache**: Native Win32 `ReadDirectoryChangesW` (0% idle CPU) paired with a bounded QOI disk thumbnail cache and configurable LRU GPU texture cache (default 512 MB).

### 🎨 Non-Destructive 3D LUT, Color Grading & Fast Export
- **3D LUT Sidebar**: Native `.cube` and Hald CLUT (PNG) support with **27 categorized presets** (film looks, cinema, portrait, B&W) plus custom LUT imports; also applies live 3D LUTs to video via `libmpv`.
- **Basic Grading, Dehaze & 5-Band Tone Curve**: Exposure, Contrast, Highlights, Shadows, **Dark-Channel Dehaze** (positive dehaze / negative mist), Temperature, Tint, Vibrance, Saturation, Luma Sharpen, and a Fritsch-Carlson 5-band monotonic tone curve with live graph & 5 presets. Double-click any slider to reset.
- **One-Click Auto Color & WB Eyedropper**: **Auto Color** balances exposure, WB, contrast, and black/white points (mutually exclusive with 3D LUT to avoid double-grading), while **Auto WB** and the **5×5 WB Eyedropper** stack cleanly with LUTs.
- **Multi-Core Interactive Proxy & Sticky Export Bar**: Smooth 1600px multi-core preview while dragging sliders with async full-resolution upgrade on release; a sticky bottom **JPG / PNG Export Bar** exports graded JPEGs or True RAWs safely without overwriting originals.
- **Instant Before/After**: Hold or toggle `\` for instant original/graded comparison, or enable **50/50 Split Compare**.

### 📚 Multi-Mode Gallery & Manga / Webtoon Reader (`Shift+M`)
- **5 seamless view modes**: **Single** / **Double Page** / **Continuous Scroll** / **Seamless Webtoon** / **Grid Overview**, all supporting `+/-`, `0`, and `Ctrl+Wheel` zoom.
- **Manga Double-Page Spreads**: Cover-page single alignment (`Shift+C`), automatic wide-spread soloing, `LTR ⇄ RTL` reading direction (`Shift+D`), and click-half-page turning.
- **Virtualized Webtoon & Scroll**: Zero-gap vertical webtoon stitching with accurate aspect-ratio placeholders, lazy high-res loading near the viewport, and automatic VRAM release for off-screen pages.

### 📸 Photo Culling, Smart Burst Selection & Native Drag-Out
- **Smart Burst Culling**: Zero-dependency pure-Rust `dHash` burst clustering + center-weighted Laplacian sharpness scoring to pick the sharpest frame from burst sequences.
- **RAW+JPG Pairing (`J+R`)**: Automatically pairs same-stem JPG & RAW files so delete, export, archive, rename, and drag-out stay in sync.
- **Native Windows OLE Drag-Out**: Select multiple thumbnails (`Ctrl+A`, `Shift+Click`, `Ctrl+Click`) and drag straight to Desktop or Explorer (`SHCreateDataObject + DoDragDrop`).
- **Complete Culling Workflow**: Favorite (`Q`), `★ Favorites Only` filter, batch export (`Ctrl+Shift+E`), Lightroom/Darktable-compatible `xmp:Rating="5"` sidecar writing, 1–9 Quick Archive slots (`V` / `Ctrl+M`), and `F2` inline rename.

### 🧩 Multi-Image & Multi-Video Comparison (up to 16 items)
- Launch with multiple files, drag-and-drop a selection, or press `C` after selecting thumbnails.
- **4 Layouts** (`N`): Auto Justified / Grid / Horizontal / Vertical.
- **4 View Modes** (`Tab`): Collage / SyncedTile / SplitWipe (draggable curtain) / Overlay (`0%–100%` opacity & `A↔B` swap).
- Unified zoom, synced panning, and synchronized video play/frame-step/speed controls.

### 🎬 Dual-Engine Video, HDR, Frame Interpolation & Online Streams (`Ctrl+U`)
- **Primary Engine — Dynamic `libmpv-2.dll` (Recommended)**: Loaded on demand only while playing video and unloaded immediately on stop (zero memory overhead for image viewing). Uses `vo=gpu-next` + `d3d11` + `hwdec=auto-safe` with WASAPI audio, native HDR10/HLG passthrough, **NVIDIA RTX VSR 2×**, **RTX Video HDR**, **Smooth / `libplacebo` Motion Frame Interpolation**, multi-audio/subtitle tracks (`.srt/.ass/.vtt`), lossless frame capture (`Ctrl+Alt+S`), and A-B loop (`Ctrl+L`).
- **Online Network Streams & `yt-dlp` Web Resolution (`Ctrl+U`)**: Accessible from the top toolbar, minimal floating pill, canvas context menu, and empty state, with automatic clipboard URL detection. Plays HTTP/HTTPS direct links, HLS (`.m3u8`), DASH (`.mpd`), RTSP/RTMP, and NAS/WebDAV/Alist streams natively; install optional `yt-dlp` to open YouTube, Bilibili, and other webpage video URLs directly — with **full support for frame interpolation, RTX VSR/HDR, and live 3D LUTs**.
- **Fallback & Compare Engine — Enhanced `FFmpeg / FFprobe`**: Auto-detects D3D11VA hardware decode (graceful CPU fallback), HDR10/HLG/DoVi `zscale + Hable` tone-mapping, and fast dual-stage seeking.

### 📱 Neutral Darkroom UI, Bilingual i18n & Narrow-Screen Support
- **Neutral Achromatic Darkroom Palette**: Dark / Pure Black (OLED) / Light themes crafted to avoid color cast during photo grading, with quiet borderless controls, de-nested inspector panels, slim `40px` toolbar, and live Chinese / English UI switching.
- **Visual Shortcut Editor & Narrow/Mobile RDP Layout (`< 780px`, min `360×420`)**: Slide-over drawers for folder tree and inspector, swipe navigation, and one-handed bottom bar on narrow screens.

---

## 📁 Supported Formats

| Category | Formats | Decoder |
| :--- | :--- | :--- |
| **Standard & Pro Images** | `JPG / JPEG / JPE / JFIF / PNG / WebP / BMP / DIB / TIFF / ICO / TGA / PNM (PPM/PGM/PBM/PAM) / DDS / QOI / Farbfeld / HDR / EXR / JXL / AVIF / HEIC / HEIF / HIF` | Pure-Rust decoding (`moxcms` ICC→sRGB, EXIF orientation); `AVIF/HEIC/HEIF` via native Windows WIC (zero bundle bloat) |
| **Animated & Vector** | `GIF / APNG / Animated WebP / SVG / SVGZ` | Frame-by-frame playback + system-font SVG rendering (`resvg`) |
| **Camera RAW (19)** | `ARW / CR2 / CR3 / NEF / NRW / DNG / RAF / ORF / RW2 / PEF / SRW / ERF / MRW / 3FR / IIQ / SR2 / SRF / KDC / DCR` | Instant pure-Rust embedded preview + on-demand `flashraw` True RAW demosaicing & full-res export |
| **Video & Network Streams** | `MP4 / M4V / MOV / MKV / WebM / AVI / WMV / FLV / MPG / MPEG / TS / MTS / M2TS / 3GP / OGV / MXF / F4V / ASF / VOB / RMVB / M3U8 / MPD` + `HTTP(S) / RTSP / RTMP` | Dynamic `libmpv-2.dll` primary + enhanced `FFmpeg` fallback (HDR10/HLG/DoVi, frame interpolation, RTX VSR/HDR & optional `yt-dlp`) |

---

## 🎬 Video Engines & Components

No manual PATH setup required — open **Settings → Video & Components** to download and SHA-256 verify official builds into `%LOCALAPPDATA%\LumeView\components\` (check for updates or remove anytime):

- **`libmpv-2.dll`** (recommended for single video & online streams, ~29 MB): `zhongfly/mpv-winbuild` official LGPL build + `sha256.txt` verification.
- **`FFmpeg / FFprobe`** (video thumbnails, Compare Mode & fallback playback, ~82 MB): `BtbN/FFmpeg-Builds` official LGPL shared build + `checksums.sha256` verification.
- **`yt-dlp`** (optional web video resolver, ~17 MB): `yt-dlp/yt-dlp` official Windows x64 standalone `yt-dlp.exe` + `SHA2-256SUMS` verification (not needed for direct `.mp4`/`.m3u8`/NAS links).

Discovery priority: `config.json` custom path → environment variables (`LUMEVIEW_MPV`/`MPV_PATH`, `LUMEVIEW_FFMPEG`/`FFMPEG_PATH`, `LUMEVIEW_YTDLP`/`YTDLP_PATH`) → `%LOCALAPPDATA%\LumeView\components\` → alongside `lumeview.exe` → system `PATH`.

> Users who only browse photos, camera RAWs, and manga/webtoons do not need to download any optional components.

---

## ⌨️ Keyboard Shortcuts

Press `F1` or `?` inside the app for the full cheat sheet, or customize any binding in **Settings → Shortcuts**.

### Browsing, Reader Modes & Zoom
| Shortcut | Action |
| :--- | :--- |
| `← / → / A / D / Shift+Wheel` | Previous / Next item (pan in Compare Mode) |
| `↑ / ↓ / PageUp / PageDown` | Smooth scroll / page in Scroll & Webtoon modes |
| `Home / End` | Jump to first / last item |
| `Shift+M / Shift+D / Shift+C` | Cycle reader mode (Single/Double/Scroll/Webtoon/Grid) / `LTR ⇄ RTL` / Cover single-page toggle |
| `Wheel / + / - / Double-Click` | Cursor-anchored zoom / Toggle Auto-Fit ↔ 100% |
| `0 / 1 / 9 / W / Z` | Auto-Fit / 100% / Fit Window / Fit Width / Lock Zoom |
| `R / L` (or `Ctrl+→ / ←`) | Rotate 90° CW / CCW |
| `Shift+H / Shift+V` | Flip Horizontal / Vertical |
| `S / B / G / K / \` | Slideshow / Checkerboard / Grayscale / Color Picker / Original vs. Graded Toggle |

### Culling, Multi-Select & File Actions
| Shortcut | Action |
| :--- | :--- |
| `Q / Ctrl+Shift+E` | Toggle Favorite / Batch export favorites (with paired RAW) |
| `Ctrl+A` / `Ctrl+Click` / `Shift+Click` | Multi-select thumbnails for native OLE drag-out to Desktop/Explorer |
| `V / Ctrl+M` (`1–9` / `Tab` inside) | Quick Archive modal / Copy or Move to slot / Toggle Copy vs. Move |
| `F2 / Delete / F5` | Inline rename (paired RAW synced) / Move to Recycle Bin / Refresh folder |
| `Ctrl+O / Ctrl+Shift+O / Ctrl+U / Ctrl+S` | Open File / Open Folder / Open Network Video URL / Save As |
| `Ctrl+Alt+O / Ctrl+C / Ctrl+Shift+C / Ctrl+E` | Windows "Open With" / Copy Image / Copy Path / Reveal in Explorer |

### Video, Compare Mode & UI
| Shortcut | Action |
| :--- | :--- |
| `Space / [ / ]` | Play or Pause / Previous Frame / Next Frame |
| `Shift+← / Shift+→` / `Ctrl+↑ / ↓` | Seek ±5s / Playback Speed (`0.5x – 2.0x`) |
| `Ctrl+Alt+S / Ctrl+L / P / M` | Lossless Frame Capture (PNG) / A-B Loop / Loop / Mute |
| `C / X / Shift+X` | Toggle Compare Mode / Add or Remove item / Clear Compare selection |
| `N / Tab / 0` (Compare Mode) | Cycle Layout / Cycle View (Collage/Synced/SplitWipe/Overlay) / Reset View |
| `E / T / F / I / H / F11 / Esc` | Minimal ↔ Pro / Filmstrip / Folder Tree / Inspector / Clean Mode / Fullscreen / Exit or Clear |

---

## 🏗️ Architecture & Build

### Engineering Choices
- **Direct3D 11 via GPUI 0.3.0**: Delivers `< 0.5 ms` frame times for 2D media rendering with faster cold start, rock-solid iGPU & RDP compatibility, and full DXGI HDR10 passthrough via `libmpv` (`gpu-api=d3d11`).
- **Zero-Bloat Native Windows APIs**: Uses `winhttp.dll`, `bcrypt.dll`, `shell32.dll`, `ole32.dll`, and inbox `tar.exe` directly — no `tokio`/`reqwest`/`rustls` bloat, zero startup networking, and ~**15.6 MiB** single-file Release size (19 MiB CI gate).

### Build from Source

Requires Windows 10/11 and latest stable Rust (Edition 2024):

```powershell
cargo test
cargo build --release
```

The release binary is built at `target\release\lumeview.exe`. Settings live in `%APPDATA%\LumeView\config.json`, and disk thumbnail cache lives in `%LOCALAPPDATA%\LumeView\thumb_cache`.

---

## 📄 License

Licensed under the [MIT License](LICENSE).
