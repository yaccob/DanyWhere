//! Tray menu internationalization
//!
//! Everything is auto-generated at compile time by build.rs from the
//! frontend locale files (src/i18n/locales/*/translation.json).
//!
//! The English translation.json is the single source of truth:
//! - TrayStrings struct fields are derived from the English "tray" keys, plus
//!   the notice titles and the words of the factory end shortcuts' names
//!   (`factory_end_name_*`, used by `end_keys::FactoryEndNames`), the keys'
//!   names (`key_name_*`, used by `key_combo::mac_names`) and the words of
//!   macOS's menu bar (`menu_bar_*`, used by `menu_bar`); see `build.rs`
//! - All languages are auto-discovered from the locales directory
//!
//! To add a new tray menu item:
//! 1. Add the key to en/translation.json under "tray"
//! 2. Add translations to other locale files
//! 3. Update tray.rs to use the new field (e.g., strings.new_field)

use crate::chinese_script::chinese_script_for_locale;
use crate::settings::ChineseScript;
use once_cell::sync::Lazy;
use std::collections::HashMap;

// Include the auto-generated TrayStrings struct and TRANSLATIONS static
include!(concat!(env!("OUT_DIR"), "/tray_translations.rs"));

/// Get localized tray menu strings based on the system locale.
///
/// Lookup order: exact locale → Chinese script/region fallback → language code → English.
pub fn get_tray_translations(locale: Option<String>) -> TrayStrings {
    let (normalized, fallback) = locale_candidates(locale.as_deref().unwrap_or("en"));

    let exact_match = TRANSLATIONS
        .iter()
        .find_map(|(code, strings)| code.eq_ignore_ascii_case(&normalized).then_some(strings));

    exact_match
        .or_else(|| TRANSLATIONS.get(fallback.as_str()))
        .or_else(|| TRANSLATIONS.get("en"))
        .cloned()
        .expect("English translations must exist")
}

/// The keys an app language is looked up by, before English: the locale
/// itself (lower case, `-` for `_`; compare it ignoring case), then the
/// Chinese script's or region's locale, or else the language's code.
pub(crate) fn locale_candidates(locale: &str) -> (String, String) {
    let normalized = locale.to_lowercase().replace('_', "-");
    let fallback = match chinese_script_for_locale(&normalized) {
        Some(ChineseScript::TraditionalTw | ChineseScript::TraditionalHk) => "zh-TW".to_string(),
        Some(_) => "zh".to_string(),
        None => normalized.split('-').next().unwrap_or("en").to_string(),
    };
    (normalized, fallback)
}

#[cfg(test)]
mod tests {
    use super::{get_tray_translations, TRANSLATIONS};

    /// DanyWhere: the locale files name the app themselves, and build.rs
    /// takes the tray texts as they are, so none may name Handy.
    #[test]
    fn no_tray_text_names_handy() {
        for (locale, strings) in TRANSLATIONS.iter() {
            let texts = format!("{strings:?}");
            assert!(!texts.to_lowercase().contains("handy"), "{locale}: {texts}");
        }
    }

    #[test]
    fn resolves_locale_fallbacks() {
        for (locale, expected) in [
            ("zh-Hant-TW", "zh-TW"),
            ("zh-Hant-HK", "zh-TW"),
            ("zh-HK", "zh-TW"),
            ("zh-MO", "zh-TW"),
            ("ZH-TW", "zh-TW"),
            ("zh_Hant_TW", "zh-TW"),
            ("zh-Hans-CN", "zh"),
            ("yue-Hant-HK", "zh-TW"),
            ("yue-Hans-CN", "zh"),
            ("fr-FR", "fr"),
            ("xx-YY", "en"),
        ] {
            assert_eq!(
                format!("{:?}", get_tray_translations(Some(locale.into()))),
                format!("{:?}", TRANSLATIONS[expected]),
                "{locale} should resolve to {expected}"
            );
        }
    }
}
