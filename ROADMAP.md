# LumeView 迭代路线图

产品定位：**大众向、极致轻快、单文件便携的 Windows 图片 / 相机 RAW / HDR 视频浏览器与选片对比工具。**

核心约束（每个版本均须守住）：
- MIT 许可、绿色单便携 exe（当前 `v0.5.3` 实测约 17.3 MiB / 18,111,488 bytes，保持 ~16–18 MiB 量级，CI 以 19 MiB 为告警/阻断上限）、无重型运行时依赖；
- 启动零联网、零后台常驻进程、可选组件按需下载且默认关闭；
- 不做自研画笔 / 修复 / 曲线 / 透视等重修图 UI，精修交给外部专业工具。

---

## 已发布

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

### `v0.4.1`（2026-12-31）
- [x] **A5**：集成 Windows 原生 `SHOpenWithDialog`「打开方式…」（`Ctrl+Alt+O` / 画布右键菜单）；将低频开关收纳至右键菜单可折叠的「视图与工具」分组，精简顶部工具栏。
- [x] **A4**：基于 Win32 `ReadDirectoryChangesW` 异步重叠 I/O 实现文件夹实时监听与防抖静默刷新（空闲 0% CPU，过滤非媒体临时文件）。
- [x] **E3**：同步 `README.md` 覆盖 `v0.4.0` 与 `v0.4.1` 全部功能。

---

## 规划中

### `v0.6.0` — 聪明选图、自定义快捷键、工程护栏 & Scoop 便携源
- [x] **A3. 连拍分组 + 清晰度粗评 + 相似/重复图筛选**：
  - EXIF 时间间隔聚组 + 清晰度评分 + **纯 Rust 零依赖 dHash / pHash**（复用现有缩略图管线，不引入 `image_hasher` 以免拉入双版本 `image` 导致体积膨胀），帮用户从连拍/重复图中快速挑出最佳一张（保留简单「收藏」，不引入星级/旗标/色标）。
- [x] **E2a. 自定义快捷键（单一事实源）**：
  - 先以 `src/app/input.rs` 现行键位为准修正 `src/app/keymap.rs`（解决 `M/E`、`S/Q`、`V/C` 等错位），由 `keymap.rs` 统一驱动 `input.rs` 事件分发、`ui/overlays.rs` 帮助面板展示与设置页绑定编辑；
  - 完成自定义快捷键持久化及冲突检测，并补齐 `keymap.rs` 与核心输入分发单元测试。
- [x] **E1a. Scoop 便携源分发**：发布 Scoop 清单，同时准备好 WinGet 便携清单模板（待 `v0.6.5` 双语完成后正式提交官方主源）。
- [x] **E4. 工程护栏与文档同步**：
  - 在 CI 新增 `lumeview.exe` 体积门禁（基线 ~17.3 MiB，超 19 MiB 告警/阻断），避免引入新依赖后无感膨胀；
  - 清零剩余 5 处非测试 `.unwrap()`（`src/mpv.rs` 3 处、`src/decoder.rs` 1 处、`src/wic.rs` 1 处）；
  - 同步 `README.md` 覆盖 `v0.5.1`–`v0.5.3` 的模块目录结构、体积实测、一键组件补齐、原生静默自更新、UI 精致化及工具栏精简变化。

### `v0.6.2` — 多模式阅读与画廊视图（漫画双页 / 条漫无极滚动）
- [x] **G1. 多模式阅读与画廊视图（参考 `ehview` 阅读器设计，零新增依赖）**：
  - **多模式浏览与偏好记忆**：支持单页（LTR / 日漫 RTL）、双页漫画对开（LTR / RTL）、上下连续卷轴（有间距）、Webtoon 条漫无极无缝滚动（0 间距、去阴影、适应宽度/居中限宽可调）及全屏网格画廊总览（百页图集快速定位跳转）；
  - **漫画阅读细节**：日漫 RTL 模式下自动反转左右键与画面左右点击翻页区（`Space`/`PageDown` 保持绝对向后翻页）；双页支持**封面单页对齐**（第 0 页独立，`1+2, 3+4…` 配对）与**横向跨页宽图（宽高比 > 1.25）自动独占单页**；
  - **原生性能管线**：条漫/卷轴模式基于视口虚拟化按需解码（仅保留视口 ±2 屏，复用现有 `cache.rs` LRU 显存回收，百页高清图不爆显存）；双页模式成对同步预取；复用 `v0.6.0` `E2a` 单一事实源快捷键体系。

### `v0.6.5` — 大文件治理、中英双语（i18n） & WinGet 官方源
- [x] **E5. 大文件按需拆分（先拆再翻）**：已将 `src/ui/settings.rs`（2,839 行）+ `settings_shortcuts.rs` 拆分为 `src/ui/settings/`（`mod / components / general / shortcuts / file_assoc / video / about` 7 个模块），并将 `src/ui_compare.rs`（1,886 行）归位至 `src/ui/compare.rs`，大幅降低后续 i18n 与迭代回归面。
- [x] **E2b. 全量中英双语（i18n）**：在结构拆稳后，新增零外部依赖的 `src/i18n.rs`（支持 `自动（跟随系统）` / `简体中文` / `English` 实时切换与 `config.json` 持久化，通过 Win32 `GetUserDefaultUILanguage` 自动识别系统语言），完成全部设置页、主界面、弹窗/帮助、对比视图、信息面板、交互 Toast 及底层模块文案的中英双语化。
- [ ] **E1b. WinGet 官方便携源上架**：已完成 `en-US` / `zh-CN` 双语 WinGet 清单、`update-winget-manifest.ps1` 自动更新脚本及本地 `winget validate` 校验通过（`InstallerType: zip` + `NestedInstallerType: portable`）；待正式发布 `v0.6.5` GitHub Release 后填入真实 `SHA256` 并向 `microsoft/winget-pkgs` 提 PR。

### `v0.7.0` — 轻量 3D LUT 滤镜预览与导出
- [x] **F1. 轻量 3D LUT 滤镜预览与导出（`.cube` / Hald CLUT PNG）**：
  - 纯 Rust 零新增依赖解析 Adobe `.cube`（四面体 Tetrahedral 插值，减少天空/肤色断层）与 Hald CLUT PNG，支持强度滑块、实时预览及内置对比验收，**强制另存副本（不覆盖原图/RAW）**；
  - 同步联动 `libmpv`（`vo=gpu-next`）原生 `--image-lut` / `--lut` 属性，为 Log/普通视频提供实时 `.cube` 预览。

### `v0.8.0+` — 深度影像能力 & 远期备忘
- [ ] **C2. 外置可选 `ArtCNN` 超分着色器**（MIT，按需下载、默认关闭，照顾非 N 卡及动漫场景）。
- [ ] **B3. Ultra HDR / ISO 21496-1 静图 Gain Map**：引入 `ultrajpeg`（MIT/Apache-2.0）或 `ultrahdr-core`（Apache-2.0）；*前置验证*：先确认 GPUI 0.3.0 Windows D3D11 静图 swapchain 是否支持原生 HDR 输出（`SetColorSpace1`），再决定直通或兜底策略。
- [ ] **B4 + F2. 真 RAW 传感器解码 & RAW 套滤镜重新导出**（按需深度模式，不拖慢日常秒开）：
  - **纯 Rust 方案调研与实测**：优先验证 `flashraw`（MIT OR Apache-2.0，宣称支持 ~40 种 RAW 与 SIMD/ICC）vs `rawler`（LGPL-2.1）+ `demosaic`（MIT/Apache-2.0），评估色彩还原、体积增量与耗时后输出 16-bit 线性 RGB 再套用 3D LUT / 色调曲线并导出（注意区分 sRGB / 线性 / Log 输入空间，防止硬套发灰偏暗）。
  - **外置 CLI 零膨胀备选**：可选探测用户本机已安装的 `darktable-cli`（XMP `lut3d`）或 `rawtherapee-cli`（`.pp3` HaldCLUT），**均为 GPLv3，绝不随主程序捆绑**。
- [ ] **C3. 外置 VapourSynth / RIFE 挂载口**：仅开放高阶用户自配路径，本体不捆绑 Python 或 GPL 组件。
- [ ] **G2. 免解压直看 `.cbz` / `.zip` 漫画包**：复用现有 `flate2` 依赖按需流式读取目录与页面，承接 `ehview` 等工具导出的 CBZ 归档，不增加重型依赖。
- [ ] **C4（远期备忘）**：字幕自动抓取（待 `C1` 基础字幕链路稳定后评估）。

---

## 明确暂不做
- **A1**：0–5 星评级 / 留弃旗标（Pick/Reject）/ 色标流程（大众场景保留「收藏」即可）；
- **赛道 D**：BYO AI API（智能选片 / 云端 AI 修图 / 自然语言标签搜图）；
- 自研画笔 / 仿制图章 / 修复 / 曲线 / 透视等重修图 UI；
- 主程序内捆绑 HEVC 解码器、Python/ONNX 运行时或 GPL 组件（`darktable` / `RawTherapee` / `vs-mlrt` / `FSRCNNX` 等）。
