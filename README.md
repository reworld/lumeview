<p align="center">
  <img src="assets/lumeview_128.png" alt="LumeView Icon" width="88" height="88" />
</p>

<h1 align="center">LumeView</h1>

<p align="center">
  <strong>极速、超轻量、原生 GPU 加速的 Windows 图片 / 相机 RAW / HDR 视频浏览器与摄影选片对比工具</strong>
</p>

<p align="center">
  <a href="https://github.com/reworld/lumeview/actions/workflows/ci.yml"><img src="https://github.com/reworld/lumeview/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/reworld/lumeview/releases"><img src="https://img.shields.io/github/v/release/reworld/lumeview?color=38bdf8" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%20x64-0ea5e9" alt="Windows x64" />
  <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20GPUI%20(D3D11)-f97316" alt="Rust + GPUI" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-22c55e" alt="MIT License" /></a>
</p>

<p align="center">
  <a href="#-下载与快速上手">快速下载</a> ·
  <a href="#-核心特性">核心特性</a> ·
  <a href="#-支持格式一览">支持格式</a> ·
  <a href="#-视频引擎与组件管理">视频与 HDR</a> ·
  <a href="#-常用快捷键">快捷键</a> ·
  <a href="#-架构设计与构建">架构与构建</a>
</p>

---

**LumeView** 基于 **Rust + GPUI 0.3.0（Windows Direct3D 11 原生 GPU 渲染）** 构建，专注解决传统看图软件“启动慢、拖动卡、选片效率低、大屏小屏难兼顾、视频支持弱”的痛点。单文件绿色便携（约 **17.3 MiB**，CI 设 **19 MiB** 体积红线门禁），零 Electron / WebView2 / .NET 运行时依赖，启动零联网、零后台常驻进程。

## 📥 下载与快速上手

1. 前往 [**GitHub Releases**](https://github.com/reworld/lumeview/releases/latest) 下载 `lumeview-vX.Y.Z-windows-x64.zip`。
2. 解压后直接运行 `lumeview.exe` 即可看图与浏览相机 RAW（支持拖入文件/文件夹或直接作为命令行参数传入）。
3. **可选增强**（均在软件右上角 **「设置」** 内一键完成）：
   - **设为默认看图软件与右键菜单**：「设置 → 文件关联」支持一键开启资源管理器右键「用 LumeView 查看 / 播放 / 浏览」、三档格式预设（`极速核心 / 常用精简 / 全量`）与实时接管状态查看（纯当前用户 `HKCU`，无需管理员权限；另支持命令行 `--register` / `--unregister`）。
   - **启用 GPU 视频硬解、原声与 HDR**：「设置 → 视频与组件」一键下载校验官方 LGPL 构建的 `libmpv-2.dll` 和 `FFmpeg`。
   - **版本检查与更新**：「设置 → 关于与更新」手动按需检查 GitHub 新版本并支持 SHA-256 校验后自动替换重启。

---

## ✨ 核心特性

### ⚡ 极简 / 专业双模式与毫秒冷启动
- **打开图片默认极简模式**：双击图片或视频启动时自动隐藏全部工具栏、目录树、缩略图条、筛选栏与状态栏，**跳过后台缩略图批量解码与目录树扫描**，更轻更快；看静图时底部迷你控制胶囊（切图 / 缩放 / 一键切专业）平时隐藏实现画面零遮挡，鼠标移至窗口底部自动浮现、悬停操作不闪烁、移回画面立即收起；看视频时保留完整播控条与音量调节。
- **一键切换专业模式（`E`）**：点右上角「专业模式」或按 `E`（打开文件夹或进入多图对比时自动切换）即可无损展开完整选片、目录树、筛选排序与同屏对比功能；亦可在「设置 → 浏览与性能」自定义启动默认模式。
- **原生 D3D11 渲染管线**：根画布保持不透明以走满 GPUI `OpaqueQuadPipeline` 硬件快路径，缩放、拖拽、滚轮切图丝滑不卡顿；双击缩放精准锚定点击点，支持跨图锁定缩放。
- **相机 JPEG & RAW 秒开与渐进式解码**：128 KB 前缀直提 EXIF 内嵌缩略图、纯 Rust `File + Seek` 切片提取相机 RAW 机内高质量预览、单遍融合 `RGB8→BGRA8` 与向量化通道翻转；大图采用屏幕分辨率代理图优先秒开 + 后台无感升级原图分辨率，快速切图期间保留主缩略图线程常驻响应、辅助线程为主图让路，兼顾快切缩略图即时出图与停下后的主图满速解码。
- **ICC 色彩管理（`moxcms`）与大众化画质预警**：自动将嵌入广色域 ICC（Display P3 / Adobe RGB 等）的 JPEG / PNG / WebP / TIFF 准确转换至 sRGB 并在信息面板展示配置名；在信息面板 **「RGB / 亮度直方图」** 下方直接提供 **曝光预警（红=过曝 / 蓝=死黑）**、**对焦峰值（绿边=清晰合焦区）** 与 **暗部临时提亮** 开关及通俗短标签提示（不改原图；RAW 注明基于机内预览）。
- **文件夹实时监听**：基于 Windows 原生 `ReadDirectoryChangesW` 异步重叠 I/O（零额外依赖、空闲 0% CPU、启停均不阻塞 UI 线程），下载新图、保存截图或联机拍摄写入当前目录时自动防抖无感入列刷新（自动过滤 `.tmp` / `.crdownload` / `.xmp` 等非媒体噪声）。
- **有界磁盘与显存双缓存**：多核缩略图池配合基于 QOI 的有界持久化磁盘缓存（`%LOCALAPPDATA%\LumeView\thumb_cache`，超限自动淘汰），搭配可调上限的 LRU 显存缓存（默认 512 MB）与实时 RGB/亮度直方图。

### 📸 摄影选片、批量多选与原生拖出
- **RAW+JPG 同名联动（`J+R`）**：同目录自动配对同名 JPG 与 RAW（默认折叠 RAW 提升选片速度，可按需切出 `含RAW`），删除、导出、归档、重命名、拖出自动同步同名 RAW。
- **Windows 原生资源管理器拖出（OLE）**：非对比状态下支持 **`Ctrl+A` 全选**、**`Shift+点击` 区间多选** 与 **`Ctrl+点击` 任意多选**（无数量上限，缩略图左上角带 `✓` 标识）。直接将缩略图拖到桌面或资源管理器文件夹，通过 Windows Shell 原生 `SHCreateDataObject + DoDragDrop` 执行与系统完全一致的语义：**同盘移动 / 跨盘复制**（`Ctrl` 强制复制、`Shift` 强制移动），移动后自动刷新列表与缓存。
- **完整选片工作流**：一键星标收藏（`Q`，持久化至 `%APPDATA%\LumeView\favorites.json`）、`★ 仅收藏` 筛选、`导出收藏`（`Ctrl+Shift+E`）、写入兼容 Lightroom / Darktable 的标准 `xmp:Rating="5"` 伴生文件、1–9 预设目录快捷归档（`V` / `Ctrl+M`）、`F2` 快捷重命名。

### 🎬 双引擎视频播放、HDR 与画质增强
- **优先引擎 — 动态 `libmpv-2.dll`（推荐）**：无编译期强依赖，仅播放视频时按需加载、停止即 `FreeLibrary` 卸载（看图零内存占用）。使用 `vo=gpu-next` + `gpu-api=d3d11` + `hwdec=auto-safe`（D3D11VA 零拷贝），支持 **WASAPI 原声音轨、静音切换（`M`）与音量调节、原生 HDR10/HLG 直通及 libplacebo 高质量色调映射**；打开弹窗/菜单时自动避让嵌入子窗口，无遮挡穿帮。
- **可选画质增强与日常播放工具（增强默认关闭，开启后记忆偏好）**：播控条内置「增强」胶囊并与设置页同步，支持 **RTX VSR 2× 超分辨率**（`d3d11vpp=scale=2:scaling-mode=nvidia`）、**RTX Video HDR**（SDR 自动升 HDR，需在 NVIDIA App 中开启 RTX 视频增强）、**HDR 输出模式切换**（`精准映射 target` / `原片直出 source`）以及 **帧平滑/插帧**（`平滑 display-resample` / `运动 libplacebo motion`）；同时支持 **多音轨切换、内嵌/外挂字幕加载（`.srt/.ass/.vtt`）、无损截帧（`Ctrl+Alt+S`）与 A-B 循环（`Ctrl+L`）**。
- **兜底与对比引擎 — 增强版 `FFmpeg / FFprobe`**：自动探测 `D3D11VA` 硬件解码（不支持时 0 帧自动降级 CPU）、识别 `HDR10 (PQ) / HLG / Dolby Vision` 并展示 `HDR` 徽标、自动启用 `zscale + Hable` HDR→SDR 色调映射（缩略图与播放均生效），采用双段精准 Seek（防长 GOP/VFR 漂移），退出时同步清理子进程零僵尸进程。

### 🧩 多图 / 多视频同屏对比（最多 16 项）
- 支持命令行多文件启动、多选打开、拖拽多文件，或在缩略图多选后按 `C` 一键进入对比。
- **4 种排版布局**：自动（双轴 Justified 空间最优排版）/ 网格 / 横排 / 竖排（`N` 循环切换）。
- **4 种对比视图**：整图拼接（Collage）/ 同步视角（SyncedTile）/ 卷帘对比（SplitWipe，可拖动分割幕布）/ 叠图对比（Overlay，`0%–100%` 透明度与 `A↔B` 切换）（`Tab` 切换）。
- 统一缩放、同步平移、统一播放/暂停/逐帧/倍速/进度跳转；每个槽位支持直接收藏（`★`）、换位（`←`/`→`）与淘汰移出（`×`）。

### 📱 扁平极简 UI、右键收纳、双重自动收束与手机远程桌面适配
- **精致扁平主题、微凹分段控件与轻动效图标**：深色 / 纯黑 (OLED) / 浅色三套主题，搭配发丝半透明描边、1px 内嵌顶部高光、微凹分段胶囊槽（标题栏 `[极简 | 专业]` 与工具栏 `[− | 适应 | 1:1 | +]`）、按钮按下态阻尼反馈、居中自动隐藏缩放 HUD 及最近打开目录快捷入口；内置统一线性 SVG 矢量图标（`resvg` 超采样着色缓存 + 悬停微动效，可在设置中关闭动效）与 Tooltip 快捷键提示，自动记住窗口尺寸与最大化状态。
- **原生「打开方式」与清爽侧边二级右键菜单**：画布右键菜单直接集成 Windows 原生 `SHOpenWithDialog` **「打开方式…」（`Ctrl+Alt+O`）**，自动匹配本机已安装的图片/视频/修图软件；**底部缩略图条（含角标）与画布边缘箭头均支持右键**（操作指定文件且不触发额外大图解码）；主右键菜单保持精简，低频操作（旋转、翻转、透明背景、灰度、取色、锁定缩放、幻灯片、快捷归档、刷新目录）收纳进 **「视图与工具 ▸」** 横向侧边二级浮层（默认向右展开，靠窗口右边缘自动向左翻）。
- **顶部工具栏 + 底部筛选排序栏双重 Priority+ 自动收束**：窗口变窄时自动将放不下的按钮收束到下拉/上拉展开面板（顶部 `»N`、底部 `▾ +N`），无文字截断、告别繁琐的横向滚动条。
- **窄屏 / 手机 Windows 远程桌面（RDP）适配（`< 780px`，最小支持 `360×420`）**：目录树与信息面板自动转为侧滑浮层抽屉不挤压画布，适应模式下支持左右滑动手势切图，底部提供单手触控快控栏并放大缩略图热区；桌面端提供画布边缘悬浮翻页箭与右键快捷菜单。

### ⚙️ 响应式双栏设置、文件关联与原生按需更新
- **全新双栏设置弹窗**：宽屏采用左侧图标导航栏 + 右侧分组设置行（滑块开关、分段选择器与实时状态徽章），窄屏/手机远程自动折叠为顶部导航栏，涵盖 **「浏览与性能」 / 「文件关联」 / 「视频与组件」 / 「关于与更新」** 四大模块。
- **高效文件关联与右键集成**：支持一键开启/移除 `HKCU` 资源管理器右键菜单（图片、视频与文件夹即时生效）、`极速核心 (4图/3视频)` / `常用精简` / `全量` 三档预设自动清理冷门冗余项、原生开始菜单快捷方式、实时默认归属探测与 `--register / --unregister` 命令行入口。
- **零重依赖原生静默按需更新与组件补齐**：基于 Windows 原生 `winhttp.dll`（自动跟随系统代理与 Schannel TLS）+ `bcrypt.dll`（fail-closed CNG SHA-256 完整性校验与原子目录回滚）+ 系统内置 `tar.exe`，自更新采用无控制台原生 GUI 子进程等待旧进程退出后原子覆盖替换并自动重启（告别终端窗口弹窗）；播放视频缺少引擎时支持一键安装缺失组件；**绝不在启动时自动联网或常驻后台**，仅在用户主动点击时联网。

---

## 📁 支持格式一览

| 类别 | 支持格式 | 解码方式 |
| :--- | :--- | :--- |
| **常规与专业图像** | `JPG / JPEG / JPE / JFIF / PNG / WebP / BMP / DIB / TIFF / ICO / TGA / PNM (PPM/PGM/PBM/PAM) / DDS / QOI / Farbfeld / HDR / EXR / JXL / AVIF / HEIC / HEIF / HIF` | 纯 Rust 原生解码（含 `moxcms` ICC→sRGB 转换、透明白底导出、EXIF 方向解析）；`AVIF/HEIC/HEIF` 通过 Windows WIC 系统解码（零体积、无专利捆绑） |
| **动图与矢量** | `GIF / APNG / 动图 WebP / SVG / SVGZ` | 逐帧播放控制 + 全局系统字体 SVG 渲染（`resvg`） |
| **相机 RAW（19 种）** | `ARW / CR2 / CR3 / NEF / NRW / DNG / RAF / ORF / RW2 / PEF / SRW / ERF / MRW / 3FR / IIQ / SR2 / SRF / KDC / DCR` | 纯 Rust 机内高质量预览切片直读 + EXIF / 原始传感器尺寸识别 |
| **视频容器（20 种）** | `MP4 / M4V / MOV / MKV / WebM / AVI / WMV / FLV / MPG / MPEG / TS / MTS / M2TS / 3GP / OGV / MXF / F4V / ASF / VOB / RMVB` | 动态 `libmpv-2.dll` 优先 + 增强版 `FFmpeg` 兜底（含 HDR10 / HLG / DoVi 识别） |

---

## 🎬 视频引擎与组件管理

无需手动配置环境变量，在软件内打开 **「设置 → 视频与组件」** 即可一键下载并校验官方 LGPL 构建至 `%LOCALAPPDATA%\LumeView\components\`（支持版本检测、更新与随时移除清理）：

- **`libmpv-2.dll`**（单视频推荐，约 29 MB）：来源 `zhongfly/mpv-winbuild` 官方 LGPL 构建 + `sha256.txt` 校验。
- **`FFmpeg / FFprobe`**（视频缩略图、对比模式与兜底播放，约 82 MB）：来源 `BtbN/FFmpeg-Builds` 官方 LGPL 共享构建 + `checksums.sha256` 校验。

组件按以下优先级自动发现（无硬编码个人路径）：
1. 设置中手动指定的自定义路径（`config.json` 中的 `mpv_path` / `ffmpeg_path`）；
2. 环境变量 `LUMEVIEW_MPV` / `MPV_PATH`、`LUMEVIEW_FFMPEG` / `FFMPEG_PATH`；
3. LumeView 托管组件目录 `%LOCALAPPDATA%\LumeView\components\`；
4. `lumeview.exe` 同级目录；
5. 系统 `PATH`。

> 纯看图用户完全不需要下载任何组件，图片、RAW 与图片对比功能 100% 开箱即用。

---

## ⌨️ 常用快捷键

软件内随时按 `F1` 或 `?` 查看完整快捷键速查。

### 浏览与缩放
| 快捷键 | 功能 |
| :--- | :--- |
| `← / → / A / D / Shift+滚轮` | 上一张 / 下一张（对比模式下平移） |
| `Home / End` | 跳到首项 / 末项 |
| `滚轮 / + / - / 双击左键` | 以鼠标为中心缩放 / 自动适应 ↔ 100% |
| `0 / 1 / 9 / W / Z` | 自动适应 / 100% / 适应窗口 / 适宽 / 锁定缩放 |
| `R / L`（或 `Ctrl+→ / ←`） | 顺时针 / 逆时针旋转 90° |
| `Shift+H / Shift+V` | 水平 / 垂直翻转 |
| `S / B / G / K` | 幻灯片 / 透明棋盘格 / 灰度预览 / 实时取色器 |

### 选片、批量多选与文件操作
| 快捷键 | 功能 |
| :--- | :--- |
| `Q / Ctrl+Shift+E` | 收藏当前项 / 批量导出当前目录收藏（联动同名 RAW） |
| `Ctrl+A`（非对比模式） | 全选当前筛选列表缩略图，拖动即可原生拖出到桌面/文件夹 |
| `缩略图 Ctrl+点击 / Shift+点击` | 非对比模式无上限多选或区间选（对比模式下增删对比项） |
| `Esc` | 依次关闭菜单/弹窗、退出对比或清空批量选区 |
| `V / Ctrl+M`（面板内 `1–9` / `Tab`） | 快捷归档面板 / 一键复制或移动至预设槽位 / 切换复制与移动 |
| `F2 / Delete / F5` | 重命名（联动同名 RAW）/ 移至回收站 / 刷新目录 |
| `Ctrl+O / Ctrl+Shift+O / Ctrl+S` | 打开文件 / 打开文件夹 / 另存为 |
| `Ctrl+Alt+O` | 唤起系统「打开方式」选择其他软件打开 |
| `Ctrl+C / Ctrl+Shift+C / Ctrl+E` | 复制图片 / 复制路径 / 在资源管理器中定位 |
| `画布右键菜单` | 打开方式、翻转 / 透明背景 / 灰度 / 取色等低频工具均收至「视图与工具」 |

### 视频与动图
| 快捷键 | 功能 |
| :--- | :--- |
| `Space / [ / ]` | 播放暂停 / 上一帧 / 下一帧 |
| `Shift+← / Shift+→` | 快退 / 快进 5 秒 |
| `Ctrl+↑ / Ctrl+↓` | 倍速加 / 减（`0.5x – 2.0x`） |
| `Ctrl+Alt+S / Ctrl+L` | 无损截帧（PNG）/ A-B 循环（设 A → 设 B → 清除） |
| `P / M` | 循环播放开关 / 静音切换（`libmpv` 原声模式生效） |

### 对比模式与界面
| 快捷键 | 功能 |
| :--- | :--- |
| `C / X / Shift+X` | 进入或退出对比模式 / 加入或移出当前项 / 清空对比选区 |
| `N / Tab`（对比模式） | 布局循环（自动/网格/横排/竖排）/ 视图切换（拼接/同步/卷帘/叠图） |
| `WASD / 方向键 / 0`（对比模式） | 统一平移 / 重置对比视角 |
| `E` | 极简模式 ↔ 专业模式 |
| `T / F / I / H / F11` | 缩略图条 / 侧边目录树（或点左缘 `»`）/ 信息面板 / 纯净模式 / 全屏 |

---

## 🏗️ 架构设计与构建

### 关键工程取舍
- **为什么采用 Direct3D 11 而不是 Direct3D 12？**  
  GPUI 0.3.0 在 Windows 上原生使用 `gpui_renderer_d3d11`。对于每帧仅绘制数十个 2D 纹理矩形的图片浏览器，D3D11 单帧 GPU 耗时已 `< 0.5 ms`，且冷启动开销更低、核显与 Windows 远程桌面（RDP）兼容性最好；同时 DX11 + DXGI 本身完全支持原生 HDR10（`libmpv` 的 `gpu-api=d3d11` 即可直通系统 HDR）。
- **为什么内置更新器与组件管理不会导致软件臃肿？**  
  全链路直接调用 Windows 原生 `winhttp.dll`、`bcrypt.dll`、`shell32.dll`、`ole32.dll`、`kernel32.dll` 与系统 `tar.exe`，未引入 `tokio`/`reqwest`/`rustls` 等重型依赖，且所有联网动作均为纯手动触发、可选组件外置存放在 `%LOCALAPPDATA%\LumeView\components\`，保持主程序单文件 ~17.3 MiB（CI 19 MiB 门禁）与毫秒级冷启动。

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
├── main.rs        # 入口、窗口初始化（Opaque D3D11）与 CLI 多文件参数
├── app/           # 核心状态机模块化拆分（mod / browser / culling_tree / gallery_compare / input / keymap / playback / settings_updater / viewer_actions）
├── ui/            # 界面渲染模块化拆分（mod / titlebar / toolbar / canvas / gallery / filter_bar / folder_tree / inspector / video_controls / overlays / settings / widgets）
├── ui_compare.rs  # 拼接 / 同步视角 / 卷帘 / 叠图对比视图与统一播控条
├── compare.rs     # 双轴 Justified 智能排版、同步瓦片计算与对比选择集
├── culling.rs     # 批量导出 / 快捷归档、标准 XMP 评分读写与 RAW 同名联动重命名
├── drag_out.rs    # Windows Shell 原生 OLE 文件拖出（SHCreateDataObject + DoDragDrop）
├── mpv.rs         # 按需动态加载 libmpv-2.dll（gpu-next / D3D11VA / 音频 / HDR 与避让）
├── video.rs       # 零依赖 FFmpeg/FFprobe 探测、D3D11VA 硬解、HDR→SDR 映射与双段 Seek
├── updater.rs     # 基于 WinHTTP + CNG SHA-256 + 系统 tar 的按需更新与组件管理器
├── decoder.rs     # 多格式图片单次解码、渐进式代理、EXIF 缩略图秒提、SVG 字体、白底合成与导出
├── color.rs       # 纯 Rust ICC 色彩管理（moxcms）与非破坏性画质预警 / 对焦峰值 / 暗部提亮
├── wic.rs         # Windows 原生 WIC（windowscodecs.dll）HEIC / HEIF / AVIF 解码器
├── dir_watch.rs   # Windows ReadDirectoryChangesW 异步目录实时监听与媒体噪声过滤
├── cache.rs       # LRU 显存缓存与多核优先级解码 / 缩略图后台池
├── folder.rs      # 图片/RAW/视频目录扫描、RAW+JPG 配对、媒体筛选与零分配自然排序
├── folder_tree.rs # 懒加载折叠目录树与子目录探针缓存
├── raw.rs         # 纯 Rust 相机 RAW 机内预览切片提取与方向处理
├── file_assoc.rs  # Windows Win32 原生 HKCU 文件关联、右键菜单、SHOpenWithDialog 与实时探测
├── metadata.rs    # 单次 EXIF、本地时区、AI 元数据读取与 64-bin RGB/亮度直方图
├── thumb_cache.rs # 基于 QOI 的有界持久化磁盘缩略图缓存
├── icons.rs       # 统一线性 SVG 矢量图标（resvg 超采样着色缓存 + 悬停微动效）
├── viewport.rs    # 游标锚定缩放、平移边界与适应模式计算
├── config.rs      # JSON 配置原子持久化与边界消毒
└── theme.rs       # 深色 / 纯黑 / 浅色三套高对比扁平主题配色
```

---

## 📄 开源协议

本项目基于 [MIT License](LICENSE) 开源。
