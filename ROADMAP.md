# LumeView 迭代路线图

产品定位：**大众向、极致轻快、单文件便携的 Windows 图片 / 相机 RAW / HDR 视频浏览器与选片对比工具。**

核心约束（每个版本均须守住）：
- MIT 许可、绿色单便携 exe（保持 ~16–18 MiB 量级）、无重型运行时依赖；
- 启动零联网、零后台常驻进程、可选组件按需下载且默认关闭；
- 不做自研画笔 / 修复 / 曲线 / 透视等重修图 UI，精修交给外部专业工具。

---

## 已发布

### `v0.4.1`（2026-12-31）
- [x] **A5**：集成 Windows 原生 `SHOpenWithDialog`「打开方式…」（`Ctrl+Alt+O` / 画布右键菜单）；将低频开关收纳至右键菜单可折叠的「视图与工具」分组，精简顶部工具栏。
- [x] **A4**：基于 Win32 `ReadDirectoryChangesW` 异步重叠 I/O 实现文件夹实时监听与防抖静默刷新（空闲 0% CPU，过滤非媒体临时文件）。
- [x] **E3**：同步 `README.md` 覆盖 `v0.4.0` 与 `v0.4.1` 全部功能。

---

### `v0.5.3`（2027-01-01）
- [x] **原生静默在线自更新**：彻底移除 `.cmd` 批处理更新脚本，改由无控制台原生 GUI 子进程（`--internal-apply-update` + `WaitForSingleObject`）等待旧进程退出后原子覆盖替换并自动重启，解决 Windows 11 终端反复弹窗卡死问题。
- [x] **UI 精致化与工具栏精简**：引入发丝半透明描边、1px GPU 内嵌顶部高光、微凹分段胶囊槽（标题栏 `[极简 | 专业]` 与工具栏 `[− | 适应 | 1:1 | +]`）、按钮按下态阻尼反馈、居中自动隐藏缩放 HUD 及最近打开目录快捷入口，并移除工具栏重复低频按钮。
- [x] **快速切图解码调度优化**：缩略图条滑行/快速切图期间保留主缩略图线程常驻响应、辅助线程为主图让路，兼顾快切缩略图即时出图与停下后的主图满速解码。

### `v0.5.2`（2027-01-01）
- [x] **架构模块化**：将 `src/ui.rs` 拆分为 `src/ui/`（12 个子模块），将 `src/app.rs` 拆分为 `src/app/`（9 个子模块），并新增声明式快捷键基础层 `src/app/keymap.rs` 铺路 `v0.6.0`。
- [x] **安全与性能加固**：`updater.rs` SHA-256 校验改为 fail-closed 且组件升级支持原子目录替换与失败回滚；`cache.rs` LRU 访问更新升级为 O(1)；消除 `dir_watch.rs` 运行期 `.unwrap()`。
- [x] **工程门禁闭环**：清零全部 207 条 Clippy 警告并统一 `rustfmt`；修复 LGPL FFmpeg 下 HDR PQ 集成测试假绿灯；CI 新增 `fmt`/`clippy` 门禁及 `v*` tag 自动打包 ZIP + `SHA256SUMS.txt` 发布。

### `v0.5.0` & `v0.5.1`（2026-12-31）
- [x] **B1. ICC 色彩管理**：接入纯 Rust `moxcms`（BSD-3-Clause / Apache-2.0），修复广色域照片（Display P3 / Adobe RGB）发灰偏色。
- [x] **B2. AVIF + HEIC/HEIF 支持**：通过 Windows WIC 系统解码支持 HEIC/HEIF/AVIF（零体积、规避 HEVC 专利风险）。
- [x] **A2. 大众化画质/异常预警**：过曝红闪、死黑蓝区、对焦峰值边缘高亮 + 临时暗部提亮，并在信息面板给出通俗短标签提示。
- [x] **C1. 视频基础体验补全**：libmpv 字幕加载与切换、多音轨切换、无损截帧、A-B 循环，以及 `v0.5.1` 一键安装缺失视频组件。

---

## 规划中

### `v0.6.0` — 聪明选图、轻量滤镜预览 & 生态分发
- [ ] **A3. 连拍分组 + 清晰度粗评 + 相似/重复图筛选**：EXIF 时间间隔聚组 + 清晰度评分 + `image_hasher`（MIT/Apache-2.0）感知哈希，帮用户从连拍/重复图中快速挑出最佳一张（保留简单「收藏」，不引入星级/旗标/色标）。
- [ ] **F1. 轻量 3D LUT 滤镜预览与导出（`.cube` / Hald CLUT PNG）**：
  - 纯 Rust 零新增依赖解析 Adobe `.cube`（四面体 Tetrahedral 插值，减少天空/肤色断层）与 Hald CLUT PNG，支持强度滑块、实时预览及内置对比验收，**强制另存副本（不覆盖原图/RAW）**；
  - 同步联动 `libmpv`（`vo=gpu-next`）原生 `--image-lut` / `--lut` 属性，为 Log/普通视频提供实时 `.cube` 预览。
- [ ] **C2. 外置可选 `ArtCNN` 超分着色器**（MIT，按需下载、默认关闭，照顾非 N 卡及动漫场景）。
- [ ] **E1. WinGet / Scoop 便携源**：提交 `InstallerType: zip` + `NestedInstallerType: portable` 清单。
- [ ] **E2. 中英双语（i18n）+ 自定义快捷键**。

### `v0.7.0+` — 深度影像能力 & 远期备忘
- [ ] **B3. Ultra HDR / ISO 21496-1 静图 Gain Map**：引入 `ultrajpeg`（MIT/Apache-2.0）或 `ultrahdr-core`（Apache-2.0）；*前置验证*：先确认 GPUI 0.3.0 Windows D3D11 静图 swapchain 是否支持原生 HDR 输出（`SetColorSpace1`），再决定直通或兜底策略。
- [ ] **B4 + F2. 真 RAW 传感器解码 & RAW 套滤镜重新导出**（按需深度模式，不拖慢日常秒开）：
  - **纯 Rust 方案调研与实测**：优先验证 `flashraw`（MIT OR Apache-2.0，宣称支持 ~40 种 RAW 与 SIMD/ICC）vs `rawler`（LGPL-2.1）+ `demosaic`（MIT/Apache-2.0），评估色彩还原、体积增量与耗时后输出 16-bit 线性 RGB 再套用 3D LUT / 色调曲线并导出（注意区分 sRGB / 线性 / Log 输入空间，防止硬套发灰偏暗）。
  - **外置 CLI 零膨胀备选**：可选探测用户本机已安装的 `darktable-cli`（XMP `lut3d`）或 `rawtherapee-cli`（`.pp3` HaldCLUT），**均为 GPLv3，绝不随主程序捆绑**。
- [ ] **C3. 外置 VapourSynth / RIFE 挂载口**：仅开放高阶用户自配路径，本体不捆绑 Python 或 GPL 组件。
- [ ] **C4（远期备忘）**：字幕自动抓取（待 `C1` 基础字幕链路稳定后评估）。

---

## 明确暂不做
- **A1**：0–5 星评级 / 留弃旗标（Pick/Reject）/ 色标流程（大众场景保留「收藏」即可）；
- **赛道 D**：BYO AI API（智能选片 / 云端 AI 修图 / 自然语言标签搜图）；
- 自研画笔 / 仿制图章 / 修复 / 曲线 / 透视等重修图 UI；
- 主程序内捆绑 HEVC 解码器、Python/ONNX 运行时或 GPL 组件（`darktable` / `RawTherapee` / `vs-mlrt` / `FSRCNNX` 等）。
