//! Declarative shortcut actions and key-chord resolution for LumeView.
//!
//! Centralizes keyboard shortcut metadata so `v0.6.0` customizable keybindings can serialize
//! overrides cleanly without modifying imperative dispatch logic.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub key: &'static str,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeyChord {
    pub const fn plain(key: &'static str) -> Self {
        Self {
            key,
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    pub const fn ctrl(key: &'static str) -> Self {
        Self {
            key,
            ctrl: true,
            shift: false,
            alt: false,
        }
    }

    pub const fn ctrl_shift(key: &'static str) -> Self {
        Self {
            key,
            ctrl: true,
            shift: true,
            alt: false,
        }
    }

    pub const fn ctrl_alt(key: &'static str) -> Self {
        Self {
            key,
            ctrl: true,
            shift: false,
            alt: true,
        }
    }

    pub const fn shift(key: &'static str) -> Self {
        Self {
            key,
            ctrl: false,
            shift: true,
            alt: false,
        }
    }

    pub fn matches(&self, key: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        self.key.eq_ignore_ascii_case(key)
            && self.ctrl == ctrl
            && self.shift == shift
            && self.alt == alt
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppAction {
    OpenFile,
    OpenMultipleFiles,
    OpenFolder,
    SaveAs,
    OpenWith,
    ToggleMinimalMode,
    ToggleCleanMode,
    ToggleSettings,
    ToggleHelp,
    ToggleFolderTree,
    ToggleGallery,
    ToggleInspector,
    ToggleCompareMode,
    ToggleFavoriteCurrent,
    ToggleFavoritesOnly,
    ToggleSlideshow,
    ToggleGrayscale,
    ToggleColorPicker,
    ToggleLockZoom,
    RotateCw,
    RotateCcw,
    FlipH,
    FlipV,
    RefreshDir,
    DeleteToTrash,
    RenameCurrent,
    CopyImage,
    CopyPath,
    RevealInExplorer,
}

pub const DEFAULT_KEYMAP: &[(KeyChord, AppAction)] = &[
    (KeyChord::ctrl("o"), AppAction::OpenFile),
    (KeyChord::ctrl_shift("o"), AppAction::OpenMultipleFiles),
    (KeyChord::ctrl_alt("o"), AppAction::OpenWith),
    (KeyChord::ctrl("s"), AppAction::SaveAs),
    (KeyChord::ctrl("c"), AppAction::CopyImage),
    (KeyChord::ctrl_shift("c"), AppAction::CopyPath),
    (KeyChord::ctrl("r"), AppAction::RefreshDir),
    (KeyChord::plain("f2"), AppAction::RenameCurrent),
    (KeyChord::plain("f5"), AppAction::RefreshDir),
    (KeyChord::plain("delete"), AppAction::DeleteToTrash),
    (KeyChord::plain("m"), AppAction::ToggleMinimalMode),
    (KeyChord::plain("t"), AppAction::ToggleFolderTree),
    (KeyChord::plain("g"), AppAction::ToggleGallery),
    (KeyChord::plain("i"), AppAction::ToggleInspector),
    (KeyChord::plain("v"), AppAction::ToggleCompareMode),
    (KeyChord::plain("s"), AppAction::ToggleFavoriteCurrent),
    (KeyChord::shift("s"), AppAction::ToggleFavoritesOnly),
    (KeyChord::plain("r"), AppAction::RotateCw),
    (KeyChord::shift("r"), AppAction::RotateCcw),
    (KeyChord::plain("h"), AppAction::FlipH),
    (KeyChord::shift("h"), AppAction::FlipV),
    (KeyChord::plain("k"), AppAction::ToggleGrayscale),
    (KeyChord::plain("p"), AppAction::ToggleColorPicker),
    (KeyChord::plain("l"), AppAction::ToggleLockZoom),
    (KeyChord::plain("e"), AppAction::RevealInExplorer),
];

/// Resolves a keystroke against the default shortcut table.
#[allow(dead_code)]
pub fn resolve_default_action(key: &str, ctrl: bool, shift: bool, alt: bool) -> Option<AppAction> {
    DEFAULT_KEYMAP
        .iter()
        .find(|(chord, _)| chord.matches(key, ctrl, shift, alt))
        .map(|(_, action)| *action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_keymap_has_no_duplicate_chords_and_resolves_core_actions() {
        let mut seen = std::collections::HashSet::new();
        for (chord, _) in DEFAULT_KEYMAP {
            assert!(
                seen.insert(*chord),
                "duplicate key chord in DEFAULT_KEYMAP: {chord:?}"
            );
        }
        assert_eq!(
            resolve_default_action("o", true, false, false),
            Some(AppAction::OpenFile)
        );
        assert_eq!(
            resolve_default_action("o", true, false, true),
            Some(AppAction::OpenWith)
        );
        assert_eq!(
            resolve_default_action("F2", false, false, false),
            Some(AppAction::RenameCurrent)
        );
    }
}
