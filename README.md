<p align="center">
  <img src="assets/lumeview_128.png" alt="LumeView Icon" width="88" height="88" />
</p>

<h1 align="center">LumeView</h1>

<p align="center">
  <strong>超轻量、原生 GPU 加速的 Rust + GPUI 图片 / 相机 RAW / 视频浏览器与多图对比选片工具</strong>
</p>

<p align="center">
  <a href="https://github.com/reworld/lumeview/actions/workflows/ci.yml"><img src="https://github.com/reworld/lumeview/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-38bdf8.svg" alt="MIT License" /></a>
  <a href="https://github.com/reworld/lumeview/releases"><img src="https://img.shields.io/github/v/release/reworld/lumeview?include_prereleases" alt="Release" /></a>
</p>

参考 ImageGlass 与专业摄影选片体验、基于 **Rust + GPUI 0.3.0（Windows D3D11 原生 GPU 渲染）** 构建的轻量高性能图片、RAW 与视频浏览器，单文件便携（~15 MiB，无 Electron / WebView2 / .NET 运行时依赖）。

## 特性

- **简洁极简界面**：单行扁平无边框工具栏、清晰 1px 分隔线、无多余高光渐变与嵌套胶囊；根画布保持不透明以保留 D3D11 `OpaqueQuadPipeline` 渲染性能；支持深色 / 纯黑 / 浅色三套高对比主题。
- **多格式原生图片与相机 RAW 解码**：JPG / PNG / APNG 动图 / WebP（含动图）/ GIF 动图 / BMP / TIFF / ICO / TGA / PNM / DDS / QOI / Farbfeld / HDR / EXR / SVG / SVGZ / JPEG XL（纯 Rust）；相机 RAW（`ARW / CR2 / CR3 / NEF / NRW / DNG / RAF / ORF / RW2 / PEF / SRW` 等）采用纯 Rust 机内高质量 JPEG 预览提取与 EXIF 读取（毫秒级秒开）。
- **分类筛选、RAW+JPG 同名联动、收藏精选与选片闭环**：缩略图条右上角默认显示收藏星标（`☆`/`★`，按 `Q` 快速收藏并持久化至 `%APPDATA%\LumeView\favorites.json`），支持 **RAW+JPG 同名成组联动**（`J+R` 徽章，删除/导出/归档/重命名自动同步同名 RAW）；筛选排序栏提供 **`全部 / 仅图片 / 仅RAW / 仅视频`**、**`★ 仅收藏`**、**`导出收藏`**（`Ctrl+Shift+E` 批量复制到目标目录）、**`写XMP`**（生成兼容 Lightroom/Darktable 的 `xmp:Rating="5"` 伴生文件）、**`归档`**（`V` / `Ctrl+M` 1–9 预设目录快捷复制/移动）、按需切换的 **`含RAW`**、动态扩展名筛选以及 **`名称 / 时间 / 大小 / 类型` 正倒序**；支持 `F2` 快捷重命名。
- **响应式工具栏、竖屏远程适配与交互精修**：工具栏采用 Priority+ 自动溢出下拉菜单（`»N`）与统一极简线性 SVG 图标 + Tooltip 快捷键提示，内嵌多尺寸 Windows 应用/任务栏/文件关联图标（`assets/lumeview.ico`），自动持久化窗口尺寸与最大化状态。针对手机通过 Windows 远程桌面访问等窄屏/竖屏场景（`< 780px`，最小支持 `360×420`）：目录树与信息面板自动切换为侧滑浮层抽屉不挤压画布、自动适应模式下支持**左右滑动手势切图**、底部呈现单手触控快控栏（上/下一张、收藏、1:1/适应、旋转、归档）并放大缩略图星标热区；桌面端支持画布边缘悬浮翻页箭与右键/手机长按快捷菜单。
- **Windows 默认应用注册（设置面板）**：采用 Win32 原生注册表 API 毫秒级写入用户级 `HKCU` 关联并通知资源管理器刷新（无需管理员权限，勾选状态自动保存），并通过 `ms-settings:defaultapps?registeredAppUser=LumeView` 直达 Windows 11 默认应用确认页；设置面板同步支持图形化指定或重置 FFmpeg 路径。
- **轻量 FFmpeg 视频播放**：动态发现本机 `ffmpeg` / `ffprobe`（纯视频画面播放，无额外音频库依赖），采用双段精准 Seek（长 GOP/VFR 防漂移），支持播放/暂停、逐帧步进、进度条点击/拖拽跳转、±5s 快进快退、倍速切换（`0.5x / 1x / 1.5x / 2x`）、循环开关、音轨/静音标识、视频元数据面板及缩略图 `VID` 徽章；窗口关闭或退出时同步清理子进程，零僵尸进程。
- **智能拼接、同步视角、卷帘与叠图对比模式**：支持命令行多文件参数直进对比、多文件打开、拖拽多文件、缩略图右上角 `#1`/`+` 角标或 `Ctrl+Click` / `Shift+Click` 多选（最多 16 项）。提供 **自动（双轴 Justified 最优排版）/ 网格 / 横排 / 竖排** 四种布局，以及 **整图拼接（Collage）/ 同步视角（SyncedTile）/ 卷帘对比（SplitWipe）/ 叠图对比（Overlay）** 四种视图模式；每个对比槽位均支持直接点星收藏（`★`）、左右换位（`←`/`→`）与淘汰移出（`×`），并配有底部统一视频/动图播放控制胶囊。
- **高性能缓存、实时直方图与 GPU 渲染**：相机 JPEG 128 KB 前缀 EXIF 内嵌缩略图秒提、多核缩略图池 + 有界 QOI 持久化磁盘缩略图缓存（`%LOCALAPPDATA%\LumeView\thumb_cache`）、单遍融合 `RGB8→BGRA8` 与向量化通道翻转、后台线程派生缩略图零主线程卡顿、异步目录扫描 + 点击单图零等待优先解码、目录树子目录探针缓存、单次 EXIF 与 PNG/WebP 静态图解码、SVG 系统字体支持、可配置 LRU 显存回收（默认 512 MB，`cx.drop_image`）、RAW `File + Seek` 机内预览切片读取、信息抽屉实时 RGB/亮度直方图、本地时区时间显示、PNG/JPEG/WebP AI 元数据读取、2-quad GPU 透明棋盘格、跨图缩放锁定、灰度预览、实时取色器 HUD、幻灯片、透明白底合成导出、复制图片/路径、安全移至回收站。
- **轻量便携**：单文件无控制台窗口，配置保存于 `%APPDATA%\LumeView\config.json`；默认不写入注册表，仅在「设置」中点击注册默认应用时按用户级 `HKCU` 写入（可随时取消）。

## FFmpeg 视频支持配置

LumeView 会按以下顺序自动查找 `ffmpeg` 与 `ffprobe`（不依赖硬编码路径）：

1. 配置文件 `%APPDATA%\LumeView\config.json` 中的 `ffmpeg_path` 字段（可执行文件路径或所在目录）；
2. 环境变量 `LUMEVIEW_FFMPEG` 或 `FFMPEG_PATH`；
3. `lumeview.exe` 同级目录；
4. 系统 `PATH`。

未检测到 FFmpeg 时图片浏览与对比功能完全正常，打开视频时会显示清晰的引导卡片。

## 构建与测试

```powershell
cargo test
cargo build --release
```

产物位于 `target\release\lumeview.exe`。可直接传入图片、视频或文件夹路径作为启动参数，也支持拖拽单文件/多文件/文件夹打开。

## 常用快捷键（软件内按 `F1` 或 `?`）

| 快捷键 | 功能 |
| :--- | :--- |
| `← / → / A / D / Shift+滚轮` | 上一项 / 下一项（对比模式下平移） |
| `Home / End` | 跳到首项 / 末项 |
| `滚轮 / + / - / 双击左键` | 以鼠标为中心缩放 / 自动适应 ↔ 100% |
| `0 / 1 / 9 / W / Z` | 自动适应 / 100% / 适应窗口 / 适宽 / 锁缩放 |
| `R / L`（或 `Ctrl+→/←`） | 顺时针 / 逆时针旋转 90° |
| `Shift+H / Shift+V` | 水平 / 垂直翻转 |
| `Space / [ / ]` | 动图、视频或对比统一播放暂停 / 上一帧 / 下一帧 |
| `Shift+← / Shift+→` | 视频或对比统一快退 / 快进 5 秒 |
| `Ctrl+↑ / Ctrl+↓` | 单视频倍速加 / 减（`0.5x–2x`） |
| `P / M` | 视频/对比循环开关 / 静音状态提示 |
| `C` | 进入 / 退出对比模式（开启后缩略图显示 `+`） |
| `Q / Ctrl+Shift+E` | 收藏当前项 / 一键批量导出当前目录收藏（联动同名 RAW） |
| `V / Ctrl+M`（面板内 `1–9` / `Tab`） | 打开快捷归档面板 / 瞬间复制或移动至预设目录 / 切换复制与移动 |
| `F2` | 重命名当前文件（开启联动时同步重命名同名 RAW） |
| `X / Shift+X` | 加入或移出当前项 / 清空对比选区 |
| `缩略图 Ctrl+点击 / Shift+点击` | 多选加入 / 范围选择对比 |
| `N / Tab`（对比模式） | 布局循环（自动/网格/横排/竖排）/ 整图拼接 ↔ 同步视角 ↔ 卷帘 ↔ 叠图 |
| `WASD / 方向键 / 0`（对比模式） | 统一上下左右平移 / 重置对比视角 |
| `S` | 幻灯片播放 / 停止 |
| `B / G / K` | 切换棋盘格 / 灰度 / 取色器 |
| `T / F / I / H / F11` | 缩略图条 / 侧边文件目录树（或点左侧边缘 `»` 把手）/ 信息面板 / 纯净模式 / 全屏 |
| `Ctrl+O / Ctrl+Shift+O / Ctrl+S` | 打开文件 / 打开文件夹 / 另存为 |
| `Ctrl+C / Ctrl+Shift+C / Ctrl+E` | 复制图片 / 复制路径 / 资源管理器定位 |
| `Delete / F5` | 移至回收站 / 刷新目录 |

## 目录结构

```text
src/
├── main.rs        # 入口、窗口初始化（Opaque D3D11）与 CLI 参数
├── app.rs         # 状态机、事件处理、视频/对比调度与快捷键
├── ui.rs          # 简洁标题栏、单行工具栏、单视口视频控制、缩略图条与信息抽屉
├── ui_compare.rs  # 智能拼接与同步视角对比视图、顶部 HUD 与统一播控条
├── compare.rs     # 双轴 Justified 智能排版、同步瓦片计算与选择集
├── culling.rs     # 批量导出/快捷归档、标准 XMP 评分读写与联动重命名
├── icons.rs       # 20 枚线性 SVG 矢量图标（resvg 48×48 超采样缓存着色）
├── video.rs       # 零依赖 FFmpeg/FFprobe 探测、双段精准 Seek 与有界队列视频播放器
├── decoder.rs     # 多格式图片单次解码、SVG 系统字体、EXIF 方向、透明白底合成与导出
├── cache.rs       # LRU 显存/内存缓存与优先级后台解码/缩略图池（支持对比 pinning）
├── folder.rs      # 图片/RAW/视频目录扫描、RAW+JPG 同名配对、媒体筛选与自然排序
├── folder_tree.rs # 懒加载折叠目录树、子目录探针缓存与导航状态
├── raw.rs         # 纯 Rust 相机 RAW 机内预览切片提取与方向处理（ARW/CR2/CR3/NEF/RAF/DNG 等）
├── file_assoc.rs  # Windows Win32 原生 HKCU 文件关联与默认应用设置直达
├── metadata.rs    # 单次 EXIF、本地时区、PNG/JPEG/WebP AI 元数据与 RGB/亮度直方图
├── viewport.rs    # 游标锚定缩放、平移边界与适应模式计算
├── config.rs      # JSON 配置持久化（含窗口尺寸/最大化、归档槽位、RAW 联动与数值消毒）
├── thumb_cache.rs # 基于 QOI 的有界持久化磁盘缩略图缓存（自动淘汰旧项）
└── theme.rs       # 深色 / 纯黑 / 浅色三套高对比扁平主题配色
```

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。
