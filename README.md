<p align="center">
  <img src="assets/lumeview_128.png" alt="LumeView Icon" width="88" height="88" />
</p>

<h1 align="center">LumeView</h1>

<p align="center">
  <strong>极速、超轻量、原生 GPU 加速的 Windows 图片 / 相机真 RAW / 3D LUT 调色 / 漫画条漫 / HDR 与在线流视频浏览器</strong>
</p>

<p align="center">
  <strong>简体中文</strong> · <a href="README_EN.md">English</a>
</p>

<p align="center">
  <a href="https://github.com/reworld/lumeview/actions/workflows/ci.yml"><img src="https://github.com/reworld/lumeview/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/reworld/lumeview/releases"><img src="https://img.shields.io/github/v/release/reworld/lumeview?color=38bdf8" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%20x64-0ea5e9" alt="Windows x64" />
  <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20GPUI%20(D3D11)-f97316" alt="Rust + GPUI" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-22c55e" alt="MIT License" /></a>
</p>

<p align="center">
  <a href="#-功能截图">功能截图</a> ·
  <a href="#-下载与快速上手">快速下载</a> ·
  <a href="#-核心特性">核心特性</a> ·
  <a href="#-支持格式一览">支持格式</a> ·
  <a href="#-视频引擎与组件管理">视频与 HDR</a> ·
  <a href="#-常用快捷键">快捷键</a> ·
  <a href="#-架构设计与构建">架构与构建</a>
</p>

<p align="center">
  <img src="docs/screenshots/hero-pro-mode.jpg" alt="LumeView 专业模式主界面：原生 D3D11 渲染、EXIF 信息、RGB 直方图与底部胶片条" width="960" />
  <br />
  <sub>专业审片模式：原生 Direct3D 11 硬件渲染 · 实时 EXIF 与 RGB/亮度直方图 · 底部缩略图胶片条</sub>
</p>

---

**LumeView** 基于 **Rust 2024 + GPUI 0.3.0（Windows Direct3D 11 原生渲染）** 构建，专注解决传统看图软件“启动慢、拖动卡、选片效率低、条漫阅读体验差、视频支持弱”的痛点。

| 单文件绿色便携 | 原生 GPU 渲染 | 零依赖零打扰 | 全场景覆盖 |
| :--- | :--- | :--- | :--- |
| 约 **15.6 MiB**（CI 设 **19 MiB** 体积红线） | Direct3D 11 硬件管线，缩放拖动 `< 0.5 ms` | 零 Electron / WebView2 / .NET，启动零联网、零常驻 | 摄影选片、真 RAW 调色导出、3D LUT、条漫阅读、HDR & 在线流视频 |

---

## 🖼️ 功能截图

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/screenshots/compare-split.jpg" alt="多图卷帘与同屏对比模式" />
      <br />
      <strong>多图卷帘与同屏对比（最多 16 项）</strong>
      <br />
      <sub>支持整图拼接、同步视角、可拖动卷帘与透明叠图，统一缩放平移</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/screenshots/reader-double-page.jpg" alt="双页对开与漫画阅读模式" />
      <br />
      <strong>多模式阅读：双页对开 / 连续卷轴 / 条漫无缝</strong>
      <br />
      <sub>支持封面单页、宽图独占、LTR ⇄ 日漫 RTL 与条漫 0 间距无限滚动</sub>
    </td>
  </tr>
  <tr>
    <td align="center" colspan="2">
      <img src="docs/screenshots/grid-overview.jpg" alt="网格总览画廊模式" width="840" />
      <br />
      <strong>网格总览画廊</strong>
      <br />
      <sub>整窗自适应缩略图网格，点击任意作品直达单页精细审片</sub>
    </td>
  </tr>
</table>

---

## 📥 下载与快速上手

1. 前往 [**GitHub Releases**](https://github.com/reworld/lumeview/releases/latest) 下载 `lumeview-windows-x64.zip`（另在 `packaging/` 目录提供 **Scoop** 与 **WinGet** 便携安装清单）。
2. 解压后直接运行 `lumeview.exe` 即可看图、阅读漫画/条漫与浏览相机 RAW（支持拖入文件/文件夹或直接命令行传参）。
3. **可选增强**（均在软件右上角 **「设置」** 内一键完成）：
   - **默认看图软件与右键菜单**：「设置 → 文件关联」一键开启资源管理器右键菜单与三档格式预设（`极速核心 / 常用精简 / 全量`，纯当前用户 `HKCU` 无需管理员权限；支持 `--register` / `--unregister`）。
   - **GPU 视频硬解、HDR 与在线流播放**：「设置 → 视频与组件」一键下载并 SHA-256 校验官方 LGPL 构建的 `libmpv-2.dll`、`FFmpeg` 以及可选的 `yt-dlp`（用于直接打开 YouTube / Bilibili 等网页视频链接）。
   - **自定义快捷键与按需更新**：「设置 → 快捷键」可视化录制按键；「设置 → 关于与更新」手动按需检查新版本并校验后静默替换重启。

---

## ✨ 核心特性

### ⚡ 极简 / 专业双模式与毫秒冷启动
- **极简优先冷启动**：双击图片启动默认进入极简模式，隐藏全部面板并跳过后台批量缩略图扫描；底部迷你悬浮控制胶囊自动隐藏实现零遮挡，鼠标移至底缘即时浮现。按 `E` 一键切换专业模式。
- **相机 JPEG & 真 RAW 双模式解码**：默认通过纯 Rust `File + Seek` 切片直提相机 RAW 机内高质量预览实现毫秒秒开；需要调色或全分辨率出片时，一键 **「还原真 RAW」** 即可按需启用内置纯 Rust `flashraw` 传感器解拜耳（`EdgeAware` 边缘感知 + 色度降噪 + 轻量亮度锐化），缩放与复制不回退预览，导出直出传感器原生分辨率。
- **ICC 色彩管理与非破坏性画质预警**：内置 `moxcms` 自动将 Display P3 / Adobe RGB 等广色域 ICC 转换至 sRGB；单页信息面板直方图下方提供 **曝光预警（红过曝 / 蓝死黑）**、**对焦峰值（绿合焦边）** 与 **暗部临时提亮**（仅预览，不改原图）。
- **实时目录监听与双层缓存**：基于 Windows 原生 `ReadDirectoryChangesW` 异步 I/O（空闲 0% CPU）自动监听新图写入；配合 QOI 有界持久化磁盘缩略图缓存与可调上限的 LRU 显存缓存（默认 512 MB）。

### 🎨 非破坏性 3D LUT、基础调色与一键校色
- **独立 3D LUT 调色侧栏**：原生支持 `.cube` 与 Hald CLUT（PNG），内置 **27 款分类预设**（品牌胶片、电影色调、人像、黑白等），支持自定义 LUT 导入管理；视频播放时支持通过 `libmpv` 实时挂载 3D LUT。
- **可量化基础调色、去雾与 5 段单调曲线**：内置曝光、对比度、高光、阴影、**暗通道去雾（Dehaze，正值去雾 / 负值柔雾）**、色温、色调、自然饱和度、饱和度、亮度锐化与 Fritsch-Carlson 5 段单调色调曲线（含实时曲线图与 5 套预设）。全部滑块支持直接拖动、色温/色调彩色轨道提示与双击单项归零。
- **一键自动调色 & 白平衡吸管**：提供 **一键自动调色**（自动均衡曝光、白平衡、对比与黑白场，与 3D LUT 互斥防叠色冲突）、**自动白平衡**（中性加权 + Shades-of-Gray 融合估计）与 **点击白平衡吸管**（点击画面中性白/灰点采样 5×5 干净原图均值反算精准色温色调，可与 3D LUT 叠用）。
- **多核流畅预览与吸顶快速导出**：拖动滑块时自动启用 1600px 多核交互代理保持顺滑跟手，松手后后台异步升级至全分辨率；调色栏底部常驻吸顶 **JPG / PNG 快速导出条**，无论调色 JPG 还是还原后的真 RAW 均可一键无损出片（绝不覆盖原文件）。
- **无损管线与即时对比**：严格按 `去雾 → 基础调色 → 色调曲线 → 3D LUT → 亮度锐化` 串联渲染；支持 **`\` 键瞬间切换原图/调色后** 与 **50/50 分屏对比**。

### 📚 多模式画廊与漫画 / 条漫阅读（`Shift+M`）
- **5 种阅读视图无缝切换**：**单页** / **双页对开** / **连续卷轴** / **条漫无缝** / **网格总览**，全模式支持 `+/-`、`0`、`Ctrl+滚轮` 自由缩放。
- **漫画双页对开**：支持封面单页对齐（`Shift+C`）、横向跨页宽图自动独占、左右阅读方向 `LTR ⇄ 日漫 RTL`（`Shift+D`）及点击左右半屏翻页。
- **条漫无缝 & 连续卷轴虚拟化无限滚动**：条漫模式采用 0 间距上下无缝拼接与精确像素纵横比布局；基于 `ScrollHandle` 实现虚拟化无限滚动，自动为视口与即将滚入的页面加载高清图，已读远端页面自动卸载并释放显存。

### 📸 摄影选片、智能连拍筛选与原生拖出
- **智能选片与连拍分组**：零外部依赖纯 Rust `dHash` 感知哈希连拍聚类 + 中心加权 Laplacian 清晰度自动评分排序，快速挑出连拍组中最清晰的一张。
- **RAW+JPG 同名联动（`J+R`）**：自动折叠配对同名 JPG 与 RAW，删除、导出、归档、重命名、拖出自动同步同名 RAW。
- **Windows 原生 OLE 批量拖出**：支持 `Ctrl+A` 全选、`Shift+点击` 区间选与 `Ctrl+点击` 任意多选，直接拖至桌面或资源管理器即触发系统原生移动/复制语义（`SHCreateDataObject + DoDragDrop`）。
- **完整选片工作流**：一键收藏（`Q`）、`★ 仅收藏` 筛选、批量导出（`Ctrl+Shift+E`）、写入兼容 Lightroom / Darktable 的标准 `xmp:Rating="5"` 伴生文件、1–9 槽位快捷归档（`V` / `Ctrl+M`）、`F2` 重命名。

### 🧩 多图 / 多视频同屏对比（最多 16 项）
- 支持命令行多文件启动、多选拖拽，或在缩略图多选后按 `C` 一键进入对比。
- **4 种排版布局**（`N` 切换）：自动双轴 Justified 最优排版 / 网格 / 横排 / 竖排。
- **4 种对比视图**（`Tab` 切换）：整图拼接（Collage）/ 同步视角（SyncedTile）/ 卷帘对比（SplitWipe，可拖动分割幕布）/ 叠图对比（Overlay，`0%–100%` 透明度与 `A↔B` 切换）。
- 统一缩放、同步平移、统一视频播放/逐帧/倍速控制；每个槽位支持直接收藏（`★`）、换位与移出（`×`）。

### 🎬 双引擎视频播放、HDR、补帧与在线流媒体（`Ctrl+U`）
- **优先引擎 — 动态 `libmpv-2.dll`（推荐）**：仅播放视频时按需加载、停止即 `FreeLibrary` 卸载（纯看图零内存占用）；使用 `vo=gpu-next` + `d3d11` + `hwdec=auto-safe`，支持 WASAPI 原声、原生 HDR10/HLG 直通、**RTX VSR 2× 超分**、**RTX Video HDR**、**平滑插值 / `libplacebo` 运动补帧**、多音轨/字幕加载（`.srt/.ass/.vtt`）、无损截帧（`Ctrl+Alt+S`）与 A-B 循环（`Ctrl+L`）。
- **在线网络视频直链与 `yt-dlp` 网页解析（`Ctrl+U`）**：顶部工具栏、极简模式底部悬浮胶囊、画布右键菜单与空画布均提供一键入口，自动识别剪贴板链接。支持 HTTP/HTTPS 直链、HLS (`.m3u8`)、DASH (`.mpd`)、RTSP/RTMP 与 NAS/WebDAV/Alist，安装可选组件 `yt-dlp` 后可直接打开 YouTube / Bilibili 等网页视频链接，且**完整支持补帧、RTX 超分、HDR 与 3D LUT 实时预览**。
- **兜底与对比引擎 — 增强版 `FFmpeg / FFprobe`**：自动探测 D3D11VA 硬解（0 帧自动降级 CPU）、识别 HDR10/HLG/DoVi 并自动 `zscale + Hable` 色调映射、双段精准 Seek。

### 📱 暗房中性极简 UI、双语切换、快捷键自定义与多屏适配
- **中性无色偏暗房美学 + 中英双语（i18n）**：深色 / 纯黑 (OLED) / 浅色三套中性色板避免干扰调色判断；去框化静谧控件、去嵌套扁平检视面板与更紧凑的 `40px` 工具栏；零依赖原生简体中文 / English 实时切换，统一线性 SVG 矢量图标（悬停微动效可关闭）与顶部/底部双重 Priority+ 自动收束。
- **可视化快捷键编辑器**：在「设置 → 快捷键」内支持单源配置、实时按键录制、冲突检测与一键重置。
- **原生右键集成与窄屏/手机 RDP 适配（`< 780px`，最小 `360×420`）**：集成 Windows 原生「打开方式…」（`Ctrl+Alt+O`）；窄屏下目录树与信息面板自动转为侧滑抽屉，适应模式支持左右滑动切图与底部单手触控栏。

---

## 📁 支持格式一览

| 类别 | 支持格式 | 解码方式 |
| :--- | :--- | :--- |
| **常规与专业图像** | `JPG / JPEG / JPE / JFIF / PNG / WebP / BMP / DIB / TIFF / ICO / TGA / PNM (PPM/PGM/PBM/PAM) / DDS / QOI / Farbfeld / HDR / EXR / JXL / AVIF / HEIC / HEIF / HIF` | 纯 Rust 原生解码（含 `moxcms` ICC→sRGB、透明白底导出、EXIF 方向）；`AVIF/HEIC/HEIF` 走 Windows 原生 WIC（零体积捆绑） |
| **动图与矢量** | `GIF / APNG / 动图 WebP / SVG / SVGZ` | 逐帧播放控制 + 系统字体 SVG 渲染（`resvg`） |
| **相机 RAW（19 种）** | `ARW / CR2 / CR3 / NEF / NRW / DNG / RAF / ORF / RW2 / PEF / SRW / ERF / MRW / 3FR / IIQ / SR2 / SRF / KDC / DCR` | 纯 Rust 机内高质量预览秒开 + 按需 `flashraw` 传感器真 RAW 解拜耳与全分辨率导出 |
| **视频容器与网络流** | `MP4 / M4V / MOV / MKV / WebM / AVI / WMV / FLV / MPG / MPEG / TS / MTS / M2TS / 3GP / OGV / MXF / F4V / ASF / VOB / RMVB / M3U8 / MPD` 及 `HTTP(S) / RTSP / RTMP` 在线流 | 动态 `libmpv-2.dll` 优先 + 增强版 `FFmpeg` 兜底（含 HDR10 / HLG / DoVi 识别、补帧、RTX VSR/HDR 与可选 `yt-dlp` 网页解析） |

---

## 🎬 视频引擎与组件管理

无需手动配置环境变量，打开 **「设置 → 视频与组件」** 即可一键下载并校验官方 LGPL 构建至 `%LOCALAPPDATA%\LumeView\components\`（支持版本检查、更新与随时移除）：

- **`libmpv-2.dll`**（单视频与在线流推荐，约 29 MB）：`zhongfly/mpv-winbuild` 官方 LGPL 构建 + `sha256.txt` 校验。
- **`FFmpeg / FFprobe`**（视频缩略图、对比模式与兜底播放，约 82 MB）：`BtbN/FFmpeg-Builds` 官方 LGPL 共享构建 + `checksums.sha256` 校验。
- **`yt-dlp`**（可选网页视频解析，约 17 MB）：`yt-dlp/yt-dlp` 官方 Windows x64 单文件 `yt-dlp.exe` + `SHA2-256SUMS` 校验（播普通直链 / HLS / NAS 无需安装）。

组件按优先级自动发现：`config.json` 自定义路径 → 环境变量（`LUMEVIEW_MPV`/`MPV_PATH`、`LUMEVIEW_FFMPEG`/`FFMPEG_PATH`、`LUMEVIEW_YTDLP`/`YTDLP_PATH`）→ `%LOCALAPPDATA%\LumeView\components\` → `lumeview.exe` 同级目录 → 系统 `PATH`。

> 纯看图、看 RAW 与漫画/条漫用户无需下载任何组件，100% 开箱即用。

---

## ⌨️ 常用快捷键

软件内随时按 `F1` 或 `?` 查看完整速查，也可在 **「设置 → 快捷键」** 中自由改键。

### 浏览、阅读模式与缩放
| 快捷键 | 功能 |
| :--- | :--- |
| `← / → / A / D / Shift+滚轮` | 上一张 / 下一张（对比模式下平移；纵向卷轴/条漫模式禁用左右翻页） |
| `↑ / ↓ / PageUp / PageDown` | 卷轴与条漫模式平滑上下滚动 / 翻页 |
| `Home / End` | 跳到首项 / 末项 |
| `Shift+M / Shift+D / Shift+C` | 循环阅读模式（单页/双页/卷轴/条漫/网格）/ 翻页方向 `LTR ⇄ RTL` / 双页封面单页对齐 |
| `滚轮 / + / - / 双击左键` | 鼠标锚定缩放 / 自动适应 ↔ 100%（多页模式同样支持 `Ctrl+滚轮` 与 `+/-`） |
| `0 / 1 / 9 / W / Z` | 自动适应 / 100% / 适应窗口 / 适宽 / 锁定缩放（单页） |
| `R / L`（或 `Ctrl+→ / ←`） | 顺时针 / 逆时针旋转 90°（单页） |
| `Shift+H / Shift+V` | 水平 / 垂直翻转（单页） |
| `S / B / G / K / \` | 幻灯片 / 透明棋盘格 / 灰度预览 / 实时取色器 / 原图与调色后快速对比 |

### 选片、批量多选与文件操作
| 快捷键 | 功能 |
| :--- | :--- |
| `Q / Ctrl+Shift+E` | 收藏当前项 / 批量导出当前目录收藏（联动同名 RAW） |
| `Ctrl+A` / `Ctrl+点击` / `Shift+点击` | 非对比模式全选 / 多选 / 区间选缩略图，拖动即可原生拖出到桌面或文件夹 |
| `V / Ctrl+M`（面板内 `1–9` / `Tab`） | 快捷归档面板 / 一键复制或移动至预设槽位 / 切换复制与移动 |
| `F2 / Delete / F5` | 重命名（联动同名 RAW）/ 移至回收站 / 刷新目录 |
| `Ctrl+O / Ctrl+Shift+O / Ctrl+U / Ctrl+S` | 打开文件 / 打开文件夹 / 打开网络视频链接 / 另存为 |
| `Ctrl+Alt+O / Ctrl+C / Ctrl+Shift+C / Ctrl+E` | 系统「打开方式」 / 复制图片 / 复制路径 / 在资源管理器中定位 |

### 视频、对比模式与界面
| 快捷键 | 功能 |
| :--- | :--- |
| `Space / [ / ]` | 播放暂停 / 上一帧 / 下一帧 |
| `Shift+← / Shift+→` / `Ctrl+↑ / ↓` | 快退或快进 5 秒 / 倍速调节（`0.5x – 2.0x`） |
| `Ctrl+Alt+S / Ctrl+L / P / M` | 无损截帧（PNG）/ A-B 循环 / 循环开关 / 静音切换 |
| `C / X / Shift+X` | 进入或退出对比模式 / 加入或移出当前项 / 清空对比选区 |
| `N / Tab / 0`（对比模式） | 循环布局 / 切换视图（拼接/同步/卷帘/叠图）/ 重置视角 |
| `E / T / F / I / H / F11 / Esc` | 极简↔专业 / 缩略图条 / 目录树 / 信息面板 / 纯净模式 / 全屏 / 退出或清空选区 |

---

## 🏗️ 架构设计与构建

### 关键工程取舍
- **为什么采用 Direct3D 11 而不是 Direct3D 12？**  
  GPUI 0.3.0 在 Windows 上原生使用 `gpui_renderer_d3d11`。对于每帧仅绘制数十个 2D 纹理矩形的图片浏览器，D3D11 单帧 GPU 耗时已 `< 0.5 ms`，冷启动更快、核显与 Windows 远程桌面（RDP）兼容性最好；同时 DX11 + DXGI 完全支持原生 HDR10（`libmpv` 的 `gpu-api=d3d11` 即可直通系统 HDR）。
- **为什么内置更新器与组件管理不会导致软件臃肿？**  
  全链路直接调用 Windows 原生 `winhttp.dll`、`bcrypt.dll`、`shell32.dll`、`ole32.dll`、`kernel32.dll` 与系统 `tar.exe`，未引入 `tokio`/`reqwest`/`rustls` 等重型依赖，所有联网动作均为纯手动触发；配合 `opt-level = "z"` + `fat LTO` + 核心解码器定向 `O3` 的 Release 配置，即使内置完整真 RAW 解拜耳与 3D LUT 引擎，主程序依然仅约 **15.6 MiB**（CI 19 MiB 门禁）。

### 从源码构建

需要 Windows 10/11 与最新稳定版 Rust 工具链（Edition 2024）：

```powershell
cargo test
cargo build --release
```

Release 产物位于 `target\release\lumeview.exe`。配置保存于 `%APPDATA%\LumeView\config.json`，磁盘缩略图缓存位于 `%LOCALAPPDATA%\LumeView\thumb_cache`。

### 目录结构

```text
src/
├── main.rs          # 入口、窗口初始化（Opaque D3D11）与 CLI 多文件参数
├── app/             # 核心状态机（mod / browser / culling_tree / gallery_compare / input / keymap / playback / settings_updater / viewer_actions）
├── ui/              # 界面渲染（mod / titlebar / toolbar / canvas / compare / reader_view / gallery / filter_bar / folder_tree / inspector / video_controls / smart_cull_modal / overlays / settings/ / widgets）
├── reader_mode.rs   # 多模式阅读布局（双页对开、封面单页、宽图独占、LTR/RTL 与虚拟化卷轴）
├── smart_cull.rs    # 零依赖 dHash 感知哈希连拍聚类与中心加权 Laplacian 清晰度评分
├── compare.rs       # 双轴 Justified 智能排版、同步瓦片计算与对比选择集
├── culling.rs       # 批量导出 / 快捷归档、标准 XMP 评分读写与 RAW 同名联动重命名
├── drag_out.rs      # Windows Shell 原生 OLE 文件拖出（SHCreateDataObject + DoDragDrop）
├── mpv.rs           # 按需动态加载 libmpv-2.dll（gpu-next / D3D11VA / 音频 / HDR 与避让）
├── video.rs         # 零依赖 FFmpeg/FFprobe 探测、D3D11VA 硬解、HDR→SDR 映射与双段 Seek
├── updater.rs       # 基于 WinHTTP + CNG SHA-256 + 系统 tar 的按需更新与组件管理器
├── decoder.rs       # 多格式单次解码、渐进式代理、EXIF 缩略图秒提、SVG 字体与导出
├── lut.rs           # 3D LUT (.cube/Hald CLUT)、27 套预设、基础调色、暗通道去雾、5 段单调曲线与自动校色/吸管
├── color.rs         # 纯 Rust ICC 色彩管理（moxcms）与非破坏性画质预警 / 对焦峰值 / 暗部提亮
├── i18n.rs          # 零依赖简体中文 / English 双语运行时切换
├── wic.rs           # Windows 原生 WIC（windowscodecs.dll）HEIC / HEIF / AVIF 解码器
├── dir_watch.rs     # Windows ReadDirectoryChangesW 异步目录实时监听与媒体噪声过滤
├── cache.rs         # LRU 显存缓存、多核优先级解码池与可见窗口固定保护
├── folder.rs        # 图片/RAW/视频目录扫描、RAW+JPG 配对、媒体筛选与自然排序
├── folder_tree.rs   # 懒加载折叠目录树与子目录探针缓存
├── raw.rs           # 纯 Rust 相机 RAW 机内预览切片直提 + 按需 flashraw 真 RAW 传感器解拜耳
├── file_assoc.rs    # Windows Win32 原生 HKCU 文件关联、右键菜单、SHOpenWithDialog 与实时探测
├── metadata.rs      # 单次 EXIF、本地时区、AI 元数据读取与 64-bin RGB/亮度直方图
├── thumb_cache.rs   # 基于 QOI 的有界持久化磁盘缩略图缓存
├── icons.rs         # 统一线性 SVG 矢量图标（resvg 超采样着色缓存 + 悬停微动效）
├── viewport.rs      # 游标锚定缩放、平移边界与适应模式计算
├── config.rs        # JSON 配置原子持久化与边界消毒
└── theme.rs         # 深色 / 纯黑 / 浅色三套高对比扁平主题配色
```

---

## 📄 开源协议

本项目基于 [MIT License](LICENSE) 开源。
