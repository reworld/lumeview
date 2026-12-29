# LumeView

参考 ImageGlass 体验、基于 **Rust + GPUI 0.3.0（Windows D3D11 原生 GPU 渲染）** 构建的轻量高性能图片浏览器。

## 特性

- **多格式原生解码**：JPG / PNG / APNG 动图 / WebP（含动图）/ GIF 动图 / BMP / TIFF / ICO / TGA / PNM / DDS / QOI / Farbfeld / HDR / EXR / SVG / SVGZ / JPEG XL（纯 Rust）。
- **高性能缓存与预加载**：后台优先级解码池、方向性预读（默认向前 3 张 / 向后 1 张）、512 MB LRU 内存与显存回收（`cx.drop_image`）；已解码大图直接缩放生成 128px 缩略图，坏图自动记入 `failed_thumbs` 避免重试死循环。
- **浏览与工具**：鼠标锚定缩放（2%–3200%）、拖拽平移、跨图缩放锁定、EXIF 自动方向与参数面板、PNG/AI 生图元数据读取、透明棋盘格、灰度预览、实时取色器 HUD、动图播放/逐帧步进、幻灯片、旋转翻转另存为、复制图片/路径、安全移至回收站。
- **轻量便携**：单文件无控制台窗口，无注册表侵入，配置保存于 `%APPDATA%\LumeView\config.json`。

## 构建与测试

```powershell
cargo test
cargo build --release
```

产物位于 `target\release\lumeview.exe`。可直接传入图片或文件夹路径作为启动参数，也支持拖拽打开。

## 常用快捷键（软件内按 `F1` 或 `?`）

| 快捷键 | 功能 |
| :--- | :--- |
| `← / → / A / D / Shift+滚轮` | 上一张 / 下一张 |
| `Home / End` | 跳到首张 / 末张 |
| `滚轮 / + / -` | 以鼠标为中心缩放 |
| `双击左键` | 自动适应 ↔ 100% |
| `0 / 1 / 9 / W` | 自动适应 / 100% / 适应窗口 / 适宽 |
| `Z` | 锁定 / 解除跨图缩放比例 |
| `R / L`（或 `Ctrl+→/←`） | 顺时针 / 逆时针旋转 90° |
| `Shift+H / Shift+V` | 水平 / 垂直翻转 |
| `Space / [ / ]` | 动图播放暂停 / 上一帧 / 下一帧 |
| `S` | 幻灯片播放 / 停止 |
| `B / G / K` | 切换棋盘格 / 灰度 / 取色器 |
| `T / I / H / F11` | 缩略图条 / 信息面板 / 纯净模式 / 全屏 |
| `Ctrl+O / Ctrl+Shift+O / Ctrl+S` | 打开图片 / 打开文件夹 / 另存为 |
| `Ctrl+C / Ctrl+Shift+C / Ctrl+E` | 复制图片 / 复制路径 / 资源管理器定位 |
| `Delete / F5` | 移至回收站 / 刷新目录 |

## 目录结构

```text
src/
├── main.rs       # 入口、窗口初始化与 CLI 参数
├── app.rs        # 状态机、事件处理、缓存泵与快捷键调度
├── ui.rs         # 自定义无边框标题栏、GPU 画布、缩略图条与信息抽屉
├── decoder.rs    # 多格式解码、EXIF 方向、BGRA 转换、变换与导出
├── cache.rs      # LRU 显存/内存缓存与优先级后台解码/缩略图池
├── folder.rs     # 目录扫描、支持扩展名与自然排序
├── metadata.rs   # EXIF 与 PNG 文本/AI 元数据解析
├── viewport.rs   # 游标锚定缩放、平移边界与适应模式计算
├── config.rs     # JSON 配置持久化
└── theme.rs      # 深色 / 纯黑 / 浅色主题与棋盘格配色
```
