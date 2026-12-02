//! DanyWhere: hands onboarding the languages it suggests, from the OS's
//! (`system_languages`), as a Tauri plugin's init script. Moved here from
//! `system_languages` (strand A4 of the backend rework): the plugin is the
//! app's.

use serde::Serialize;

use danywhere_core::language_guess::{suggested_chinese_script, suggested_languages};
use danywhere_core::settings::ChineseScript;
use danywhere_platform::system_languages::system_languages;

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
