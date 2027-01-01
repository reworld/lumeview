//! Single-source-of-truth declarative keyboard shortcuts for LumeView.
//!
//! Drives `src/app/input.rs` key dispatch, `src/ui/overlays.rs` help modal display,
//! `src/ui/settings.rs` shortcut editor, and `AppConfig::keybindings` persistence.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub key: String,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeyChord {
    pub fn new(key: impl Into<String>, ctrl: bool, shift: bool, alt: bool) -> Self {
        Self {
            key: normalize_key(&key.into()),
            ctrl,
            shift,
            alt,
        }
    }

    pub fn plain(key: &str) -> Self {
        Self::new(key, false, false, false)
    }

    pub fn ctrl(key: &str) -> Self {
        Self::new(key, true, false, false)
    }

    pub fn shift(key: &str) -> Self {
        Self::new(key, false, true, false)
    }

    pub fn ctrl_shift(key: &str) -> Self {
        Self::new(key, true, true, false)
    }

    pub fn ctrl_alt(key: &str) -> Self {
        Self::new(key, true, false, true)
    }

    /// Captures a GPUI keystroke as a bindable `KeyChord`, rejecting bare modifiers and `Escape`.
    pub fn from_keystroke(key: &str, ctrl: bool, shift: bool, alt: bool) -> Option<Self> {
        let norm = normalize_key(key);
        if norm.is_empty() || is_modifier_only_key(&norm) || norm == "escape" {
            return None;
        }
        Some(Self {
            key: norm,
            ctrl,
            shift,
            alt,
        })
    }

    pub fn matches(&self, key: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        self.ctrl == ctrl
            && self.shift == shift
            && self.alt == alt
            && self.key == normalize_key(key)
    }

    /// Formats the chord into a canonical, human-readable & config-storable string (e.g. `Ctrl+Shift+O`).
    pub fn format_label(&self) -> String {
        let mut parts: Vec<&str> = Vec::with_capacity(4);
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        let key_disp = display_key_name(&self.key);
        let mut out = parts.join("+");
        if !out.is_empty() {
            out.push('+');
        }
        out.push_str(&key_disp);
        out
    }

    /// Parses a persisted shortcut string like `"Ctrl+Shift+O"`, `"F2"`, or `"["`.
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let mut ctrl = false;
        let mut shift = false;
        let mut alt = false;
        let mut key_part: Option<String> = None;

        for token in trimmed.split('+') {
            let t = token.trim();
            if t.is_empty() {
                continue;
            }
            match t.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "shift" => shift = true,
                "alt" => alt = true,
                other => {
                    if key_part.is_some() {
                        return None;
                    }
                    key_part = Some(normalize_key(other));
                }
            }
        }

        let key = key_part?;
        if key.is_empty() || is_modifier_only_key(&key) || key == "escape" {
            return None;
        }
        Some(Self {
            key,
            ctrl,
            shift,
            alt,
        })
    }
}

pub fn normalize_key(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        " " | "spacebar" => "space".to_string(),
        "del" => "delete".to_string(),
        "esc" => "escape".to_string(),
        "pgup" => "pageup".to_string(),
        "pgdn" | "pgdown" => "pagedown".to_string(),
        "←" | "arrowleft" => "left".to_string(),
        "→" | "arrowright" => "right".to_string(),
        "↑" | "arrowup" => "up".to_string(),
        "↓" | "arrowdown" => "down".to_string(),
        _ => lower,
    }
}

fn is_modifier_only_key(norm: &str) -> bool {
    matches!(
        norm,
        "control" | "ctrl" | "shift" | "alt" | "meta" | "super" | "win" | "os"
    )
}

fn display_key_name(norm: &str) -> String {
    match norm {
        "space" => "Space".to_string(),
        "delete" => "Delete".to_string(),
        "backspace" => "Backspace".to_string(),
        "enter" => "Enter".to_string(),
        "tab" => "Tab".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "pageup" => "PageUp".to_string(),
        "pagedown" => "PageDown".to_string(),
        "left" => "←".to_string(),
        "right" => "→".to_string(),
        "up" => "↑".to_string(),
        "down" => "↓".to_string(),
        other if other.starts_with('f') && other[1..].chars().all(|c| c.is_ascii_digit()) => {
            other.to_ascii_uppercase()
        }
        other if other.len() == 1 => other.to_ascii_uppercase(),
        other => other.to_string(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutCategory {
    FileAndSystem,
    ViewAndPanels,
    TransformAndTools,
    CullingAndCompare,
    VideoAndAnim,
}

impl ShortcutCategory {
    pub const ALL: &'static [Self] = &[
        Self::FileAndSystem,
        Self::ViewAndPanels,
        Self::TransformAndTools,
        Self::CullingAndCompare,
        Self::VideoAndAnim,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::FileAndSystem => "文件与系统",
            Self::ViewAndPanels => "浏览、缩放与界面",
            Self::TransformAndTools => "旋转、翻转与工具",
            Self::CullingAndCompare => "选片、归档与对比",
            Self::VideoAndAnim => "视频与动图控制",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutScope {
    Global,
    SingleView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppAction {
    // File & system
    OpenFile,
    OpenFolder,
    OpenWith,
    SaveAs,
    CopyImage,
    CopyPath,
    RevealInExplorer,
    RenameCurrent,
    DeleteToTrash,
    RefreshDir,

    // View & panels
    ToggleMinimalMode,
    ToggleCleanMode,
    ToggleGallery,
    ToggleFolderTree,
    ToggleInspector,
    ZoomAutoFit,
    ZoomActualSize,
    ZoomFitWindow,
    ZoomFitWidth,
    ToggleLockZoom,
    ToggleSlideshow,
    CycleReadingMode,
    ToggleReadingDirection,
    ToggleReaderCoverSingle,

    // Transform & tools
    RotateCw,
    RotateCcw,
    FlipH,
    FlipV,
    CycleChecker,
    ToggleGrayscale,
    ToggleColorPicker,

    // Culling & compare
    ToggleFavoriteCurrent,
    ExportFavorites,
    ToggleQuickArchive,
    SelectAllGallery,
    ToggleCompareMode,
    CompareToggleCurrent,
    CompareClearSelection,

    // Video & animation
    TogglePlayPause,
    StepFramePrev,
    StepFrameNext,
    VideoToggleLoop,
    VideoToggleMute,
    VideoScreenshot,
    VideoAbLoop,
}

impl AppAction {
    pub const ALL: &'static [Self] = &[
        // File & system
        Self::OpenFile,
        Self::OpenFolder,
        Self::OpenWith,
        Self::SaveAs,
        Self::CopyImage,
        Self::CopyPath,
        Self::RevealInExplorer,
        Self::RenameCurrent,
        Self::DeleteToTrash,
        Self::RefreshDir,
        // View & panels
        Self::ToggleMinimalMode,
        Self::ToggleCleanMode,
        Self::ToggleGallery,
        Self::ToggleFolderTree,
        Self::ToggleInspector,
        Self::ZoomAutoFit,
        Self::ZoomActualSize,
        Self::ZoomFitWindow,
        Self::ZoomFitWidth,
        Self::ToggleLockZoom,
        Self::ToggleSlideshow,
        Self::CycleReadingMode,
        Self::ToggleReadingDirection,
        Self::ToggleReaderCoverSingle,
        // Transform & tools
        Self::RotateCw,
        Self::RotateCcw,
        Self::FlipH,
        Self::FlipV,
        Self::CycleChecker,
        Self::ToggleGrayscale,
        Self::ToggleColorPicker,
        // Culling & compare
        Self::ToggleFavoriteCurrent,
        Self::ExportFavorites,
        Self::ToggleQuickArchive,
        Self::SelectAllGallery,
        Self::ToggleCompareMode,
        Self::CompareToggleCurrent,
        Self::CompareClearSelection,
        // Video & animation
        Self::TogglePlayPause,
        Self::StepFramePrev,
        Self::StepFrameNext,
        Self::VideoToggleLoop,
        Self::VideoToggleMute,
        Self::VideoScreenshot,
        Self::VideoAbLoop,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::OpenFile => "open_file",
            Self::OpenFolder => "open_folder",
            Self::OpenWith => "open_with",
            Self::SaveAs => "save_as",
            Self::CopyImage => "copy_image",
            Self::CopyPath => "copy_path",
            Self::RevealInExplorer => "reveal_in_explorer",
            Self::RenameCurrent => "rename_current",
            Self::DeleteToTrash => "delete_to_trash",
            Self::RefreshDir => "refresh_dir",
            Self::ToggleMinimalMode => "toggle_minimal_mode",
            Self::ToggleCleanMode => "toggle_clean_mode",
            Self::ToggleGallery => "toggle_gallery",
            Self::ToggleFolderTree => "toggle_folder_tree",
            Self::ToggleInspector => "toggle_inspector",
            Self::ZoomAutoFit => "zoom_auto_fit",
            Self::ZoomActualSize => "zoom_actual_size",
            Self::ZoomFitWindow => "zoom_fit_window",
            Self::ZoomFitWidth => "zoom_fit_width",
            Self::ToggleLockZoom => "toggle_lock_zoom",
            Self::ToggleSlideshow => "toggle_slideshow",
            Self::CycleReadingMode => "cycle_reading_mode",
            Self::ToggleReadingDirection => "toggle_reading_direction",
            Self::ToggleReaderCoverSingle => "toggle_reader_cover_single",
            Self::RotateCw => "rotate_cw",
            Self::RotateCcw => "rotate_ccw",
            Self::FlipH => "flip_h",
            Self::FlipV => "flip_v",
            Self::CycleChecker => "cycle_checker",
            Self::ToggleGrayscale => "toggle_grayscale",
            Self::ToggleColorPicker => "toggle_color_picker",
            Self::ToggleFavoriteCurrent => "toggle_favorite_current",
            Self::ExportFavorites => "export_favorites",
            Self::ToggleQuickArchive => "toggle_quick_archive",
            Self::SelectAllGallery => "select_all_gallery",
            Self::ToggleCompareMode => "toggle_compare_mode",
            Self::CompareToggleCurrent => "compare_toggle_current",
            Self::CompareClearSelection => "compare_clear_selection",
            Self::TogglePlayPause => "toggle_play_pause",
            Self::StepFramePrev => "step_frame_prev",
            Self::StepFrameNext => "step_frame_next",
            Self::VideoToggleLoop => "video_toggle_loop",
            Self::VideoToggleMute => "video_toggle_mute",
            Self::VideoScreenshot => "video_screenshot",
            Self::VideoAbLoop => "video_ab_loop",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|a| a.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OpenFile => "打开文件",
            Self::OpenFolder => "打开文件夹",
            Self::OpenWith => "打开方式…（系统弹窗）",
            Self::SaveAs => "另存为",
            Self::CopyImage => "复制图片",
            Self::CopyPath => "复制文件路径",
            Self::RevealInExplorer => "在资源管理器中定位",
            Self::RenameCurrent => "重命名当前文件",
            Self::DeleteToTrash => "移至回收站",
            Self::RefreshDir => "刷新当前目录",
            Self::ToggleMinimalMode => "极简模式 ↔ 专业模式",
            Self::ToggleCleanMode => "纯净无边框模式",
            Self::ToggleGallery => "显示 / 隐藏缩略图条",
            Self::ToggleFolderTree => "显示 / 隐藏侧边目录树",
            Self::ToggleInspector => "显示 / 隐藏信息面板",
            Self::ZoomAutoFit => "缩放：自动适应",
            Self::ZoomActualSize => "缩放：100% 原始尺寸",
            Self::ZoomFitWindow => "缩放：适应窗口",
            Self::ZoomFitWidth => "缩放：适应宽度",
            Self::ToggleLockZoom => "锁定跨图缩放",
            Self::ToggleSlideshow => "幻灯片自动播放",
            Self::CycleReadingMode => "切换阅读模式（单页/双页/卷轴/条漫/网格）",
            Self::ToggleReadingDirection => "切换阅读方向（LTR ⇄ 日漫 RTL）",
            Self::ToggleReaderCoverSingle => "切换双页封面单页对齐",
            Self::RotateCw => "顺时针旋转 90°",
            Self::RotateCcw => "逆时针旋转 90°",
            Self::FlipH => "水平翻转",
            Self::FlipV => "垂直翻转",
            Self::CycleChecker => "切换透明棋盘格背景",
            Self::ToggleGrayscale => "灰度预览",
            Self::ToggleColorPicker => "实时取色器",
            Self::ToggleFavoriteCurrent => "收藏 / 取消收藏当前项",
            Self::ExportFavorites => "导出当前目录收藏",
            Self::ToggleQuickArchive => "快捷归档面板（1–9 槽位）",
            Self::SelectAllGallery => "全选当前缩略图列表",
            Self::ToggleCompareMode => "进入 / 退出对比模式",
            Self::CompareToggleCurrent => "加入 / 移出对比选区",
            Self::CompareClearSelection => "清空对比选区",
            Self::TogglePlayPause => "播放 / 暂停（视频与动图）",
            Self::StepFramePrev => "上一帧",
            Self::StepFrameNext => "下一帧",
            Self::VideoToggleLoop => "视频循环播放开关",
            Self::VideoToggleMute => "视频静音切换",
            Self::VideoScreenshot => "视频无损截帧（PNG）",
            Self::VideoAbLoop => "视频 A-B 循环",
        }
    }

    pub fn category(self) -> ShortcutCategory {
        match self {
            Self::OpenFile
            | Self::OpenFolder
            | Self::OpenWith
            | Self::SaveAs
            | Self::CopyImage
            | Self::CopyPath
            | Self::RevealInExplorer
            | Self::RenameCurrent
            | Self::DeleteToTrash
            | Self::RefreshDir => ShortcutCategory::FileAndSystem,

            Self::ToggleMinimalMode
            | Self::ToggleCleanMode
            | Self::ToggleGallery
            | Self::ToggleFolderTree
            | Self::ToggleInspector
            | Self::ZoomAutoFit
            | Self::ZoomActualSize
            | Self::ZoomFitWindow
            | Self::ZoomFitWidth
            | Self::ToggleLockZoom
            | Self::ToggleSlideshow
            | Self::CycleReadingMode
            | Self::ToggleReadingDirection
            | Self::ToggleReaderCoverSingle => ShortcutCategory::ViewAndPanels,

            Self::RotateCw
            | Self::RotateCcw
            | Self::FlipH
            | Self::FlipV
            | Self::CycleChecker
            | Self::ToggleGrayscale
            | Self::ToggleColorPicker => ShortcutCategory::TransformAndTools,

            Self::ToggleFavoriteCurrent
            | Self::ExportFavorites
            | Self::ToggleQuickArchive
            | Self::SelectAllGallery
            | Self::ToggleCompareMode
            | Self::CompareToggleCurrent
            | Self::CompareClearSelection => ShortcutCategory::CullingAndCompare,

            Self::TogglePlayPause
            | Self::StepFramePrev
            | Self::StepFrameNext
            | Self::VideoToggleLoop
            | Self::VideoToggleMute
            | Self::VideoScreenshot
            | Self::VideoAbLoop => ShortcutCategory::VideoAndAnim,
        }
    }

    pub fn scope(self) -> ShortcutScope {
        match self {
            Self::OpenFile
            | Self::OpenFolder
            | Self::OpenWith
            | Self::SaveAs
            | Self::CopyImage
            | Self::CopyPath
            | Self::RevealInExplorer
            | Self::ExportFavorites
            | Self::SelectAllGallery
            | Self::ToggleQuickArchive
            | Self::RenameCurrent
            | Self::RefreshDir
            | Self::ToggleMinimalMode
            | Self::ToggleCleanMode
            | Self::CycleChecker
            | Self::ToggleGrayscale
            | Self::ToggleInspector
            | Self::ToggleGallery
            | Self::ToggleFolderTree
            | Self::ToggleFavoriteCurrent
            | Self::CycleReadingMode
            | Self::ToggleReadingDirection
            | Self::ToggleReaderCoverSingle
            | Self::VideoScreenshot
            | Self::VideoAbLoop => ShortcutScope::Global,

            Self::ToggleCompareMode
            | Self::CompareToggleCurrent
            | Self::CompareClearSelection
            | Self::ToggleSlideshow
            | Self::DeleteToTrash
            | Self::ZoomAutoFit
            | Self::ZoomActualSize
            | Self::ZoomFitWindow
            | Self::ZoomFitWidth
            | Self::RotateCw
            | Self::RotateCcw
            | Self::FlipH
            | Self::FlipV
            | Self::ToggleColorPicker
            | Self::ToggleLockZoom
            | Self::VideoToggleLoop
            | Self::VideoToggleMute
            | Self::TogglePlayPause
            | Self::StepFramePrev
            | Self::StepFrameNext => ShortcutScope::SingleView,
        }
    }

    pub fn default_chord(self) -> KeyChord {
        match self {
            Self::OpenFile => KeyChord::ctrl("o"),
            Self::OpenFolder => KeyChord::ctrl_shift("o"),
            Self::OpenWith => KeyChord::ctrl_alt("o"),
            Self::SaveAs => KeyChord::ctrl("s"),
            Self::CopyImage => KeyChord::ctrl("c"),
            Self::CopyPath => KeyChord::ctrl_shift("c"),
            Self::RevealInExplorer => KeyChord::ctrl("e"),
            Self::RenameCurrent => KeyChord::plain("f2"),
            Self::DeleteToTrash => KeyChord::plain("delete"),
            Self::RefreshDir => KeyChord::plain("f5"),

            Self::ToggleMinimalMode => KeyChord::plain("e"),
            Self::ToggleCleanMode => KeyChord::plain("h"),
            Self::ToggleGallery => KeyChord::plain("t"),
            Self::ToggleFolderTree => KeyChord::plain("f"),
            Self::ToggleInspector => KeyChord::plain("i"),
            Self::ZoomAutoFit => KeyChord::plain("0"),
            Self::ZoomActualSize => KeyChord::plain("1"),
            Self::ZoomFitWindow => KeyChord::plain("9"),
            Self::ZoomFitWidth => KeyChord::plain("w"),
            Self::ToggleLockZoom => KeyChord::plain("z"),
            Self::ToggleSlideshow => KeyChord::plain("s"),
            Self::CycleReadingMode => KeyChord::shift("m"),
            Self::ToggleReadingDirection => KeyChord::shift("d"),
            Self::ToggleReaderCoverSingle => KeyChord::shift("c"),

            Self::RotateCw => KeyChord::plain("r"),
            Self::RotateCcw => KeyChord::plain("l"),
            Self::FlipH => KeyChord::shift("h"),
            Self::FlipV => KeyChord::shift("v"),
            Self::CycleChecker => KeyChord::plain("b"),
            Self::ToggleGrayscale => KeyChord::plain("g"),
            Self::ToggleColorPicker => KeyChord::plain("k"),

            Self::ToggleFavoriteCurrent => KeyChord::plain("q"),
            Self::ExportFavorites => KeyChord::ctrl_shift("e"),
            Self::ToggleQuickArchive => KeyChord::plain("v"),
            Self::SelectAllGallery => KeyChord::ctrl("a"),
            Self::ToggleCompareMode => KeyChord::plain("c"),
            Self::CompareToggleCurrent => KeyChord::plain("x"),
            Self::CompareClearSelection => KeyChord::shift("x"),

            Self::TogglePlayPause => KeyChord::plain("space"),
            Self::StepFramePrev => KeyChord::plain("["),
            Self::StepFrameNext => KeyChord::plain("]"),
            Self::VideoToggleLoop => KeyChord::plain("p"),
            Self::VideoToggleMute => KeyChord::plain("m"),
            Self::VideoScreenshot => KeyChord::ctrl_alt("s"),
            Self::VideoAbLoop => KeyChord::ctrl("l"),
        }
    }

    /// Optional secondary default chord preserved for backward compatibility when not overridden.
    pub fn secondary_default_chord(self) -> Option<KeyChord> {
        match self {
            Self::ToggleQuickArchive => Some(KeyChord::ctrl("m")),
            Self::RotateCw => Some(KeyChord::ctrl("right")),
            Self::RotateCcw => Some(KeyChord::ctrl("left")),
            _ => None,
        }
    }
}

/// Returns the active `KeyChord` for `action`, applying any valid user override.
pub fn effective_chord(action: AppAction, overrides: &BTreeMap<String, String>) -> KeyChord {
    overrides
        .get(action.id())
        .and_then(|s| KeyChord::parse(s))
        .unwrap_or_else(|| action.default_chord())
}

/// Returns true if `action` currently differs from its default chord.
pub fn is_customized(action: AppAction, overrides: &BTreeMap<String, String>) -> bool {
    effective_chord(action, overrides) != action.default_chord()
}

/// Resolves a keystroke against all actions in `scope`.
pub fn resolve_action(
    scope: ShortcutScope,
    key: &str,
    ctrl: bool,
    shift: bool,
    alt: bool,
    overrides: &BTreeMap<String, String>,
) -> Option<AppAction> {
    // 1. Primary (effective) chords take precedence.
    for &action in AppAction::ALL {
        if action.scope() != scope {
            continue;
        }
        if effective_chord(action, overrides).matches(key, ctrl, shift, alt) {
            return Some(action);
        }
    }
    // 2. Secondary default chords apply when not shadowed by another action's effective chord.
    for &action in AppAction::ALL {
        if action.scope() != scope {
            continue;
        }
        if !is_customized(action, overrides)
            && let Some(sec) = action.secondary_default_chord()
            && sec.matches(key, ctrl, shift, alt)
        {
            return Some(action);
        }
    }
    None
}

/// Checks if binding `new_chord` to `target` conflicts with any other action's effective chord
/// or with reserved system shortcuts (`F1`, `F11`).
pub fn find_conflict(
    target: AppAction,
    new_chord: &KeyChord,
    overrides: &BTreeMap<String, String>,
) -> Option<AppAction> {
    for &action in AppAction::ALL {
        if action == target {
            continue;
        }
        if effective_chord(action, overrides) == *new_chord {
            return Some(action);
        }
    }
    None
}

/// Returns `Some(reason)` if `chord` is reserved for core window/navigation controls.
pub fn reserved_chord_reason(chord: &KeyChord) -> Option<&'static str> {
    if !chord.ctrl && !chord.shift && !chord.alt {
        match chord.key.as_str() {
            "escape" => return Some("Esc 保留用于关闭弹窗与退出模式"),
            "f1" => return Some("F1 保留用于打开快捷键帮助"),
            "f11" => return Some("F11 保留用于全屏切换"),
            _ => {}
        }
    }
    None
}

/// Applies a user override for `action`. Removes the entry if it matches the default chord.
pub fn set_override(
    overrides: &mut BTreeMap<String, String>,
    action: AppAction,
    new_chord: KeyChord,
) -> Result<(), String> {
    if let Some(reason) = reserved_chord_reason(&new_chord) {
        return Err(reason.to_string());
    }
    if let Some(conflict) = find_conflict(action, &new_chord, overrides) {
        return Err(format!(
            "按键 {} 已被「{}」占用",
            new_chord.format_label(),
            conflict.label()
        ));
    }
    if new_chord == action.default_chord() {
        overrides.remove(action.id());
    } else {
        overrides.insert(action.id().to_string(), new_chord.format_label());
    }
    Ok(())
}

/// Removes invalid, unknown, reserved, redundant, or colliding overrides loaded from disk.
pub fn sanitize_overrides(overrides: &mut BTreeMap<String, String>) {
    let mut cleaned = BTreeMap::new();
    let mut used: std::collections::HashSet<KeyChord> = std::collections::HashSet::new();

    // First validate explicit overrides in deterministic action order.
    for &action in AppAction::ALL {
        if let Some(raw) = overrides.get(action.id())
            && let Some(chord) = KeyChord::parse(raw)
            && reserved_chord_reason(&chord).is_none()
            && chord != action.default_chord()
            && used.insert(chord.clone())
        {
            cleaned.insert(action.id().to_string(), chord.format_label());
        }
    }

    // Ensure no override collides with an uncustomized action's default chord.
    let mut final_map = cleaned.clone();
    for (id, raw) in &cleaned {
        if let Some(action) = AppAction::from_id(id)
            && let Some(chord) = KeyChord::parse(raw)
        {
            let collides_default = AppAction::ALL.iter().any(|&other| {
                other != action
                    && !cleaned.contains_key(other.id())
                    && other.default_chord() == chord
            });
            if collides_default {
                final_map.remove(id);
            }
        }
    }

    *overrides = final_map;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn default_keymap_has_unique_ids_and_no_chord_collisions() {
        let mut seen_ids = HashSet::new();
        let mut seen_chords = HashSet::new();
        for &action in AppAction::ALL {
            assert!(
                seen_ids.insert(action.id()),
                "duplicate id: {}",
                action.id()
            );
            let chord = action.default_chord();
            assert!(
                reserved_chord_reason(&chord).is_none(),
                "action {:?} uses reserved chord {:?}",
                action,
                chord
            );
            assert!(
                seen_chords.insert(chord.clone()),
                "duplicate default chord {:?} on {:?}",
                chord,
                action
            );
        }
        // Secondary chords must also not collide with any primary default chord.
        for &action in AppAction::ALL {
            if let Some(sec) = action.secondary_default_chord() {
                assert!(
                    !seen_chords.contains(&sec),
                    "secondary chord {:?} on {:?} collides with a primary default chord",
                    sec,
                    action
                );
            }
        }
    }

    #[test]
    fn default_keymap_matches_legacy_muscle_memory() {
        let empty = BTreeMap::new();
        assert_eq!(
            resolve_action(ShortcutScope::Global, "e", false, false, false, &empty),
            Some(AppAction::ToggleMinimalMode)
        );
        assert_eq!(
            resolve_action(ShortcutScope::Global, "q", false, false, false, &empty),
            Some(AppAction::ToggleFavoriteCurrent)
        );
        assert_eq!(
            resolve_action(ShortcutScope::Global, "v", false, false, false, &empty),
            Some(AppAction::ToggleQuickArchive)
        );
        assert_eq!(
            resolve_action(ShortcutScope::Global, "m", true, false, false, &empty),
            Some(AppAction::ToggleQuickArchive)
        );
        assert_eq!(
            resolve_action(ShortcutScope::Global, "e", true, false, false, &empty),
            Some(AppAction::RevealInExplorer)
        );
        assert_eq!(
            resolve_action(ShortcutScope::Global, "o", true, false, true, &empty),
            Some(AppAction::OpenWith)
        );
        assert_eq!(
            resolve_action(ShortcutScope::SingleView, "c", false, false, false, &empty),
            Some(AppAction::ToggleCompareMode)
        );
        assert_eq!(
            resolve_action(ShortcutScope::SingleView, "s", false, false, false, &empty),
            Some(AppAction::ToggleSlideshow)
        );
        assert_eq!(
            resolve_action(ShortcutScope::SingleView, "m", false, false, false, &empty),
            Some(AppAction::VideoToggleMute)
        );
        assert_eq!(
            resolve_action(
                ShortcutScope::SingleView,
                "right",
                true,
                false,
                false,
                &empty
            ),
            Some(AppAction::RotateCw)
        );
    }

    #[test]
    fn keychord_parse_and_format_roundtrip() {
        let cases = [
            ("Ctrl+O", KeyChord::ctrl("o")),
            ("Ctrl+Shift+O", KeyChord::ctrl_shift("o")),
            ("Ctrl+Alt+S", KeyChord::ctrl_alt("s")),
            ("F2", KeyChord::plain("f2")),
            ("Delete", KeyChord::plain("delete")),
            ("Space", KeyChord::plain("space")),
            ("[", KeyChord::plain("[")),
        ];
        for (label, expected) in cases {
            let parsed = KeyChord::parse(label).expect("should parse");
            assert_eq!(parsed, expected);
            assert_eq!(parsed.format_label(), label);
        }
        assert!(KeyChord::parse("Escape").is_none());
        assert!(KeyChord::parse("Ctrl").is_none());
        assert!(KeyChord::from_keystroke("shift", false, true, false).is_none());
    }

    #[test]
    fn overrides_conflict_detection_and_reset_work() {
        let mut overrides = BTreeMap::new();
        // Conflicting with ToggleCompareMode ('c') should fail.
        let err = set_override(
            &mut overrides,
            AppAction::ToggleFavoriteCurrent,
            KeyChord::plain("c"),
        );
        assert!(err.is_err());

        // Reserved key F1 should fail.
        let err_reserved = set_override(
            &mut overrides,
            AppAction::ToggleFavoriteCurrent,
            KeyChord::plain("f1"),
        );
        assert!(err_reserved.is_err());

        // Valid custom override should succeed and resolve immediately.
        set_override(
            &mut overrides,
            AppAction::ToggleFavoriteCurrent,
            KeyChord::ctrl("j"),
        )
        .expect("should bind Ctrl+J");
        assert!(is_customized(AppAction::ToggleFavoriteCurrent, &overrides));
        assert_eq!(
            resolve_action(ShortcutScope::Global, "j", true, false, false, &overrides),
            Some(AppAction::ToggleFavoriteCurrent)
        );
        assert_eq!(
            resolve_action(ShortcutScope::Global, "q", false, false, false, &overrides),
            None
        );

        // Rebinding back to default removes the override entry.
        set_override(
            &mut overrides,
            AppAction::ToggleFavoriteCurrent,
            KeyChord::plain("q"),
        )
        .expect("should reset to default");
        assert!(overrides.is_empty());
    }

    #[test]
    fn sanitize_overrides_strips_unknown_invalid_and_colliding_entries() {
        let mut raw = BTreeMap::new();
        raw.insert("nonexistent_action".to_string(), "Ctrl+J".to_string());
        raw.insert("open_file".to_string(), "Ctrl+O".to_string()); // redundant default
        raw.insert("save_as".to_string(), "Escape".to_string()); // invalid
        raw.insert("copy_image".to_string(), "F1".to_string()); // reserved
        raw.insert("toggle_favorite_current".to_string(), "C".to_string()); // collides with Compare
        raw.insert("toggle_grayscale".to_string(), "Ctrl+Alt+G".to_string()); // valid

        sanitize_overrides(&mut raw);
        assert_eq!(raw.len(), 1);
        assert_eq!(
            raw.get("toggle_grayscale").map(String::as_str),
            Some("Ctrl+Alt+G")
        );
    }
}
