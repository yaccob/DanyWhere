//! The OS's preferred languages, read once, and the guesses onboarding makes
//! from them (`language_guess`). The app hands them to the settings at its
//! start (`settings::set_system_facts`).

use log::{info, warn};
use once_cell::sync::Lazy;
use serde::Serialize;

use crate::language_guess::{suggested_chinese_script, suggested_languages};
use crate::settings::ChineseScript;

/// What reading the OS's languages found.
struct Read {
    languages: Vec<String>,
    /// Why the platform's own list couldn't be read, if it couldn't.
    problem: Option<String>,
}

/// Read once: they rarely change while Handy runs.
static READ: Lazy<Read> = Lazy::new(read);

/// The OS's preferred languages, most preferred first, as BCP-47 tags
/// (`en-US`, `zh-Hant-TW`).
pub fn system_languages() -> &'static [String] {
    &READ.languages
}

/// Logs what was read. Called from setup, since the first read precedes logging.
pub fn log_system_languages() {
    if let Some(problem) = &READ.problem {
        warn!("{problem}");
    }
    info!("System languages: {:?}", READ.languages);
}

/// Time & Language's list, which includes keyboard-only languages that
/// `sys-locale`'s display languages miss.
#[cfg(windows)]
fn read() -> Read {
    use windows::System::UserProfile::GlobalizationPreferences;
    let languages = GlobalizationPreferences::Languages()
        .map(|list| list.into_iter().map(|l| l.to_string()).collect::<Vec<_>>());
    match languages {
        Ok(languages) if !languages.is_empty() => Read {
            languages,
            problem: None,
        },
        result => Read {
            languages: sys_locale::get_locales().collect(),
            problem: Some(match result {
                Err(e) => format!(
                    "Couldn't read Windows' preferred languages ({e}); using the display languages"
                ),
                Ok(_) => {
                    "Windows listed no preferred languages; using the display languages".to_string()
                }
            }),
        },
    }
}

/// macOS: System Settings → Language & Region's Preferred Languages.
/// Linux: `LANGUAGE`, else the locale.
#[cfg(not(windows))]
fn read() -> Read {
    Read {
        languages: sys_locale::get_locales().collect(),
        problem: None,
    }
}

/// What onboarding suggests, from the OS's languages.
#[derive(Serialize)]
struct Suggestion {
    languages: Vec<String>,
    chinese_script: Option<ChineseScript>,
}

/// Injects the suggestion as `window.__HANDY_SYSTEM_LANGUAGES__`, since onboarding
/// needs it synchronously before a command could answer.
pub fn init<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    let tags = system_languages().iter().map(String::as_str);
    let suggestion = Suggestion {
        languages: suggested_languages(tags.clone()),
        chinese_script: suggested_chinese_script(tags),
    };
    let json = serde_json::to_string(&suggestion).expect("suggestion serializes");
    tauri::plugin::Builder::new("system-languages")
        .js_init_script(format!("window.__HANDY_SYSTEM_LANGUAGES__ = {json};"))
        .build()
}
