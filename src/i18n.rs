//! Zero-dependency Chinese / English UI localization (`i18n`) with Windows system
//! locale auto-detection and instant live switching.

use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

/// User-selected UI language preference persisted in `config.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiLanguage {
    /// Follow the Windows / OS UI language (Chinese -> `ZhCn`, all others -> `EnUs`).
    #[default]
    Auto,
    /// Simplified Chinese (`简体中文`).
    ZhCn,
    /// English (`English`).
    EnUs,
}

/// Concrete resolved UI language used at render time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedLang {
    Zh,
    En,
}

impl UiLanguage {
    pub const ALL: &'static [Self] = &[Self::Auto, Self::ZhCn, Self::EnUs];

    /// Resolves `Auto` against the detected OS UI language.
    pub fn resolve(self) -> ResolvedLang {
        match self {
            Self::Auto => detect_system_lang(),
            Self::ZhCn => ResolvedLang::Zh,
            Self::EnUs => ResolvedLang::En,
        }
    }

    /// Display label for segmented selectors in Settings.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => tr("跟随系统", "Auto"),
            Self::ZhCn => "简体中文",
            Self::EnUs => "English",
        }
    }
}

/// Active resolved language stored as a lock-free byte (`0 = Zh`, `1 = En`)
/// so every enum `.label()` and UI builder can switch languages instantaneously
/// on the next `cx.notify()` without threading a locale context everywhere.
static ACTIVE_LANG: AtomicU8 = AtomicU8::new(0);

static SYSTEM_LANG: OnceLock<ResolvedLang> = OnceLock::new();

#[cfg(windows)]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

/// Maps a Win32 `LANGID` to `ResolvedLang` (primary language ID `0x04` = Chinese).
#[inline]
pub fn lang_from_win32_langid(lang_id: u16) -> ResolvedLang {
    if (lang_id & 0x03FF) == 0x04 {
        ResolvedLang::Zh
    } else {
        ResolvedLang::En
    }
}

/// Detects the OS UI language once and caches it for the process lifetime.
pub fn detect_system_lang() -> ResolvedLang {
    *SYSTEM_LANG.get_or_init(|| {
        #[cfg(windows)]
        {
            // SAFETY: `GetUserDefaultUILanguage` is a read-only kernel32 query taking no pointers.
            let lang_id = unsafe { GetUserDefaultUILanguage() };
            lang_from_win32_langid(lang_id)
        }
        #[cfg(not(windows))]
        {
            let env_lang = std::env::var("LC_ALL")
                .or_else(|_| std::env::var("LANG"))
                .unwrap_or_default()
                .to_ascii_lowercase();
            if env_lang.starts_with("zh") {
                ResolvedLang::Zh
            } else {
                ResolvedLang::En
            }
        }
    })
}

/// Updates the globally active UI language from `AppConfig.language`.
pub fn set_active_language(pref: UiLanguage) {
    let byte = match pref.resolve() {
        ResolvedLang::Zh => 0,
        ResolvedLang::En => 1,
    };
    ACTIVE_LANG.store(byte, Ordering::Relaxed);
}

/// Returns the currently active resolved language.
#[allow(dead_code)]
#[inline]
pub fn active_lang() -> ResolvedLang {
    if ACTIVE_LANG.load(Ordering::Relaxed) == 1 {
        ResolvedLang::En
    } else {
        ResolvedLang::Zh
    }
}

/// Returns `true` when English UI is currently active.
#[inline]
pub fn is_en() -> bool {
    ACTIVE_LANG.load(Ordering::Relaxed) == 1
}

/// Zero-allocation static string selector between Simplified Chinese and English.
#[inline]
pub fn tr(zh: &'static str, en: &'static str) -> &'static str {
    if is_en() { en } else { zh }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win32_langid_classification() {
        assert_eq!(lang_from_win32_langid(0x0804), ResolvedLang::Zh); // zh-CN
        assert_eq!(lang_from_win32_langid(0x0404), ResolvedLang::Zh); // zh-TW
        assert_eq!(lang_from_win32_langid(0x0C04), ResolvedLang::Zh); // zh-HK
        assert_eq!(lang_from_win32_langid(0x0409), ResolvedLang::En); // en-US
        assert_eq!(lang_from_win32_langid(0x0809), ResolvedLang::En); // en-GB
        assert_eq!(lang_from_win32_langid(0x0411), ResolvedLang::En); // ja-JP -> En fallback
    }

    #[test]
    fn live_switch_and_tr() {
        let prev = active_lang();
        set_active_language(UiLanguage::EnUs);
        assert!(is_en());
        assert_eq!(tr("中文", "English"), "English");
        assert_eq!(UiLanguage::Auto.label(), "Auto");

        set_active_language(UiLanguage::ZhCn);
        assert!(!is_en());
        assert_eq!(tr("中文", "English"), "中文");
        assert_eq!(UiLanguage::Auto.label(), "跟随系统");

        // Restore previous state so parallel tests remain deterministic.
        set_active_language(match prev {
            ResolvedLang::Zh => UiLanguage::ZhCn,
            ResolvedLang::En => UiLanguage::EnUs,
        });
    }

    #[test]
    fn serde_roundtrip() {
        for lang in UiLanguage::ALL {
            let json = serde_json::to_string(lang).unwrap();
            let back: UiLanguage = serde_json::from_str(&json).unwrap();
            assert_eq!(*lang, back);
        }
    }
}
