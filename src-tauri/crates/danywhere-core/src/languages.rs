//! Names of transcription languages, for the tray menu.
//!
//! The settings window names languages with `Intl.DisplayNames` in the UI
//! language; the tray has no `Intl`, so it reads the same names from a
//! table: `data/language-names.json`, which `scripts/language-names.ts`
//! writes with the window's own function and `build.rs` compiles in.
//! What the table doesn't name gets its ISO 639 English name.

use isolang::Language;

/// Names people use that differ from ISO 639's ("Modern Greek", "Pushto").
const OVERRIDES: &[(&str, &str)] = &[
    ("el", "Greek"),
    ("ht", "Haitian Creole"),
    ("nb", "Norwegian"),
    ("pa", "Punjabi"),
    ("ps", "Pashto"),
    ("yue", "Cantonese"),
];

/// A language's English name from ISO 639, from any code a model or setting
/// uses (`en-US`, `jw`). Falls back to the code itself.
pub fn language_name(code: &str) -> String {
    let identity = crate::catalog::language_identity(code);
    if let Some((_, name)) = OVERRIDES.iter().find(|(c, _)| *c == identity) {
        return (*name).to_string();
    }
    let language = match identity.len() {
        2 => Language::from_639_1(&identity),
        3 => Language::from_639_3(&identity),
        _ => None,
    };
    language
        .map(|l| l.to_name().to_string())
        .unwrap_or(identity)
}

// `NAMES`: per app language a line `code\tname` for each language, in the
// order of its collation, from `data/language-names.json` (see `build.rs`).
include!(concat!(env!("OUT_DIR"), "/language_names.rs"));

/// The table's `(code, name)` pairs in the app language `locale`, found as
/// the tray's texts are (`tray_i18n::locale_candidates`), else the English
/// ones.
fn names_in(locale: &str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let (normalized, fallback) = crate::tray_i18n::locale_candidates(locale);
    let find = |wanted: &str| {
        NAMES
            .iter()
            .find(|(locale, _)| locale.eq_ignore_ascii_case(wanted))
            .map(|(_, names)| *names)
    };
    let lines = find(&normalized)
        .or_else(|| find(&fallback))
        .or_else(|| find("en"))
        .unwrap_or("");
    lines.lines().filter_map(|line| line.split_once('\t'))
}

/// A language's name in the app language `locale`, as the window shows it,
/// from any code a model or setting uses. A language the table doesn't
/// name there gets its English name.
pub fn language_name_in(code: &str, locale: &str) -> String {
    let identity = crate::catalog::language_identity(code);
    let named = |locale: &str| {
        names_in(locale)
            .find(|(code, _)| *code == identity)
            .map(|(_, name)| name.to_string())
    };
    named(locale)
        .or_else(|| named("en"))
        .unwrap_or_else(|| language_name(&identity))
}

/// Sorts `(code, name)` pairs by name as the app language `locale` orders
/// them: by its collation for the languages the table names there, then
/// the others by name.
pub fn sort_by_name(locale: &str, languages: &mut [(String, String)]) {
    let order: Vec<&str> = names_in(locale).map(|(code, _)| code).collect();
    let rank = |code: &str| {
        let identity = crate::catalog::language_identity(code);
        order
            .iter()
            .position(|code| *code == identity)
            .unwrap_or(usize::MAX)
    };
    languages.sort_by_cached_key(|(code, name)| (rank(code), name.clone()));
}

#[cfg(test)]
mod tests {
    use super::{language_name, language_name_in, sort_by_name};
    use std::path::Path;

    #[test]
    fn names_codes_however_spelled() {
        assert_eq!(language_name("en-US"), "English");
        assert_eq!(language_name("zh"), "Chinese");
        assert_eq!(language_name("no"), "Norwegian");
        assert_eq!(language_name("yue"), "Cantonese");
        assert_eq!(language_name("jw"), "Javanese");
        assert_eq!(language_name("xx"), "xx");
    }

    /// The app languages: the folders under `src/i18n/locales/`.
    fn app_languages() -> Vec<String> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src/i18n/locales");
        let mut locales: Vec<String> = std::fs::read_dir(dir)
            .expect("the locales' folder")
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        locales.sort();
        locales
    }

    /// The table as `scripts/language-names.ts` wrote it, read here apart
    /// from what `build.rs` compiled in.
    fn table() -> serde_json::Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/language-names.json");
        let text = std::fs::read_to_string(path).expect("data/language-names.json");
        serde_json::from_str(&text).expect("the table reads as JSON")
    }

    fn spelled(locale: &str, expected: &[(&str, &str)]) {
        assert_eq!(expected.len(), 10, "{locale}: ten languages");
        for (code, name) in expected {
            assert_eq!(language_name_in(code, locale), *name, "{locale} {code}");
        }
    }

    #[test]
    fn every_app_language_names_every_dictation_language() {
        let locales = app_languages();
        let codes = crate::catalog::offered_languages();
        assert!(locales.len() > 20 && codes.len() > 100, "{locales:?}");
        let mut as_in_english = Vec::new();
        for locale in &locales {
            for code in &codes {
                let name = language_name_in(code, locale);
                assert!(!name.trim().is_empty(), "{locale} {code}: empty");
                assert_ne!(name.to_lowercase(), *code, "{locale}: a code");
                if locale != "en" && name == language_name_in(code, "en") {
                    as_in_english.push(format!("{locale} {code} {name}"));
                }
            }
        }
        // Names that are the same in both languages ("Afrikaans" in German),
        // a few, not every one.
        println!(
            "{} names as in English: {as_in_english:?}",
            as_in_english.len()
        );
        assert!(
            as_in_english.len() < locales.len() * codes.len() / 10,
            "{} of {} names as in English",
            as_in_english.len(),
            locales.len() * codes.len()
        );
    }

    #[test]
    fn a_new_app_language_needs_the_script_run() {
        let table = table();
        let names = table["names"].as_object().expect("names");
        for locale in app_languages() {
            assert!(
                names.contains_key(&locale),
                "{locale} has no language names: run `bun run language-names`"
            );
        }
    }

    /// The tray's names are the table's, which `scripts/language-names.test.ts`
    /// compares with the window's.
    #[test]
    fn the_tray_names_languages_as_the_window_does() {
        let table = table();
        let mut compared = 0;
        for (locale, pairs) in table["names"].as_object().expect("names") {
            for pair in pairs.as_array().expect("pairs") {
                let code = pair[0].as_str().expect("code");
                let name = pair[1].as_str().expect("name");
                assert_eq!(language_name_in(code, locale), name, "{locale} {code}");
                compared += 1;
            }
        }
        assert!(compared > 2000, "{compared}");
    }

    #[test]
    fn spells_ten_languages_in_five_app_languages() {
        spelled(
            "de",
            &[
                ("de", "Deutsch"),
                ("en", "Englisch"),
                ("fr", "Französisch"),
                ("es", "Spanisch"),
                ("it", "Italienisch"),
                ("ja", "Japanisch"),
                ("zh", "Chinesisch"),
                ("ar", "Arabisch"),
                ("yue", "Kantonesisch"),
                ("nb", "Norwegisch"),
            ],
        );
        spelled(
            "fr",
            &[
                ("de", "allemand"),
                ("en", "anglais"),
                ("fr", "français"),
                ("es", "espagnol"),
                ("it", "italien"),
                ("ja", "japonais"),
                ("zh", "chinois"),
                ("ar", "arabe"),
                ("yue", "cantonais"),
                ("nb", "norvégien"),
            ],
        );
        spelled(
            "ar",
            &[
                ("de", "الألمانية"),
                ("en", "الإنجليزية"),
                ("fr", "الفرنسية"),
                ("es", "الإسبانية"),
                ("it", "الإيطالية"),
                ("ja", "اليابانية"),
                ("zh", "الصينية"),
                ("ar", "العربية"),
                ("ru", "الروسية"),
                ("nb", "النرويجية"),
            ],
        );
        spelled(
            "ja",
            &[
                ("de", "ドイツ語"),
                ("en", "英語"),
                ("fr", "フランス語"),
                ("es", "スペイン語"),
                ("it", "イタリア語"),
                ("ja", "日本語"),
                ("zh", "中国語"),
                ("ar", "アラビア語"),
                ("yue", "広東語"),
                ("nb", "ノルウェー語"),
            ],
        );
        spelled(
            "zh-TW",
            &[
                ("de", "德文"),
                ("en", "英文"),
                ("fr", "法文"),
                ("es", "西班牙文"),
                ("it", "義大利文"),
                ("ja", "日文"),
                ("zh", "中文"),
                ("ar", "阿拉伯文"),
                ("yue", "粵語"),
                ("nb", "挪威文"),
            ],
        );
    }

    #[test]
    fn finds_the_app_language_as_the_tray_texts_do() {
        assert_eq!(language_name_in("de", "de-AT"), "Deutsch");
        assert_eq!(language_name_in("de", "DE"), "Deutsch");
        assert_eq!(language_name_in("en", "pt-BR"), "Inglês");
        assert_eq!(language_name_in("en", "zh-Hant"), "英文");
        assert_eq!(language_name_in("en", "zh_HK"), "英文");
        assert_eq!(language_name_in("en", "zh-CN"), "英语");
        assert_eq!(language_name_in("en", "zh"), "英语");
        // No names in the app's language: the English ones.
        assert_eq!(language_name_in("de", "xx"), "German");
        assert_eq!(language_name_in("de", ""), "German");
    }

    #[test]
    fn names_codes_however_spelled_in_the_app_language() {
        assert_eq!(language_name_in("en-US", "de"), "Englisch");
        assert_eq!(language_name_in("no", "de"), "Norwegisch");
        assert_eq!(language_name_in("jw", "de"), "Javanisch");
        assert_eq!(language_name_in("iw", "fr"), "hébreu");
        // Not in the table: the English name, else the code as the last resort.
        assert_eq!(language_name_in("tlh", "de"), "Klingon");
        assert_eq!(language_name_in("xx", "de"), "xx");
    }

    fn sorted(locale: &str, codes: &[&str]) -> Vec<String> {
        let mut languages: Vec<(String, String)> = codes
            .iter()
            .map(|code| (code.to_string(), language_name_in(code, locale)))
            .collect();
        sort_by_name(locale, &mut languages);
        languages.into_iter().map(|(code, _)| code).collect()
    }

    #[test]
    fn sorts_by_the_shown_names_in_the_app_languages_order() {
        // English: German, Hungarian, Japanese; German: Deutsch, Japanisch, Ungarisch.
        assert_eq!(sorted("en", &["ja", "hu", "de"]), ["de", "hu", "ja"]);
        assert_eq!(sorted("de", &["ja", "hu", "de"]), ["de", "ja", "hu"]);
        // French puts "écossais" among the e, before "espagnol".
        assert_eq!(sorted("fr", &["yo", "es", "sco"]), ["sco", "es", "yo"]);
        // A name the table doesn't hold goes after those it does.
        assert_eq!(sorted("de", &["tlh", "ja", "de"]), ["de", "ja", "tlh"]);
    }
}
