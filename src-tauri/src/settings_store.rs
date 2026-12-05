//! The app's settings file and the access to the settings through the app's
//! handle: the app-layer part of the settings (layer rework, step S1). The
//! settings' model, defaults, migrations and the rules of reading and
//! changing them are in the core module `settings`, which knows neither
//! Tauri nor the OS; this module gives it the store plugin's file
//! ([`StoreFile`]) and the [`SystemFacts`] of this system.

use log::debug;
use tauri::AppHandle;
use tauri_plugin_store::StoreExt;

use danywhere_core::append_text::KeyPlatform;
use danywhere_core::settings;
use danywhere_core::settings::{AppSettings, SettingsFile, SystemFacts, SETTINGS_STORE_PATH};

/// Whether `a` and `b` are the same text, at compile time.
const fn same_text(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

// The settings keep their own copies of these, so that they know no engine
// and no sign-in; the build fails when a copy and its module part.
const _: () = assert!(same_text(
    settings::LOCAL_MODEL_PROVIDER_ID,
    crate::local_llm::PROVIDER_ID
));
const _: () = assert!(same_text(
    settings::LOCAL_MODEL_BASE_URL,
    crate::local_llm::BASE_URL
));
const _: () = assert!(same_text(
    settings::CHATGPT_API_BASE,
    crate::post_process_signin::chatgpt::API_BASE
));

/// The app's settings file, `settings_store.json` of the store plugin.
pub struct StoreFile<'a>(pub &'a AppHandle);

impl StoreFile<'_> {
    fn store(&self) -> std::sync::Arc<tauri_plugin_store::Store<tauri::Wry>> {
        self.0
            .store(crate::portable::store_path(SETTINGS_STORE_PATH))
            .expect("Failed to initialize store")
    }
}

impl SettingsFile for StoreFile<'_> {
    fn read(&self) -> Option<serde_json::Value> {
        self.store().get("settings")
    }

    fn write(&self, value: serde_json::Value) {
        self.store().set("settings", value);
    }
}

impl danywhere_core::settings_access::SettingsAccess for crate::app_ports::AppSide {
    fn settings_file(&self) -> Box<dyn SettingsFile + '_> {
        Box::new(StoreFile(&self.0))
    }
}

/// The app's settings ([`settings::load`] from its [`StoreFile`]).
pub fn get_settings(app: &AppHandle) -> AppSettings {
    settings::load(&StoreFile(app))
}

/// Startup entry point. Same load-or-create/salvage/migrate behavior as
/// [`get_settings`]; kept as a named alias for call-site clarity, plus one
/// line about the loaded settings that holds none of the user's texts
/// ([`settings::log_line`]).
pub fn load_or_create_app_settings(app: &AppHandle) -> AppSettings {
    let settings = get_settings(app);
    debug!("{}", settings::log_line(&settings));
    settings
}

/// [`settings::update`] of the app's settings.
pub fn update_settings(
    app: &AppHandle,
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<(AppSettings, AppSettings), String> {
    settings::update(&StoreFile(app), change)
}

/// What the settings' defaults take from this system and this build: its
/// locale and preferred languages (read from the OS) and [`build_facts`].
/// Handed to the settings once at the start ([`settings::set_system_facts`]).
pub fn system_facts_here() -> SystemFacts {
    SystemFacts {
        locale: tauri_plugin_os::locale(),
        languages: danywhere_platform::system_languages::system_languages().to_vec(),
        ..build_facts()
    }
}

/// The facts this build knows by itself: its platform, whether it offers
/// Apple Intelligence and DanyWhere's own model (and which model the setup
/// suggests), and its version. The own model is offered wherever an engine
/// runs it (`local_llm::engine::runs_here`): Macs with Apple silicon,
/// Windows and Linux; not Intel Macs, nor an x86_64 processor without
/// x86-64-v3 (AVX2).
pub fn build_facts() -> SystemFacts {
    SystemFacts {
        platform: Some(KeyPlatform::current()),
        apple_intelligence: cfg!(all(target_os = "macos", target_arch = "aarch64")),
        local_model: crate::local_llm::engine::runs_here()
            .then(|| crate::local_llm::catalog::suggested().id.to_string()),
        app_version: Some(env!("CARGO_PKG_VERSION").to_string()),
        ..SystemFacts::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::settings::{
        get_default_settings_for, PasteMethod, PostProcessApiFormat,
        APPLE_INTELLIGENCE_PROVIDER_ID, CHATGPT_API_BASE, LOCAL_MODEL_BASE_URL,
        LOCAL_MODEL_PROVIDER_ID,
    };

    /// The settings keep their own copies of these, so that they know no
    /// engine; they must stay the engine's (also checked when building).
    #[test]
    fn the_settings_name_the_local_model_and_chatgpt_as_their_modules_do() {
        assert_eq!(LOCAL_MODEL_PROVIDER_ID, crate::local_llm::PROVIDER_ID);
        assert_eq!(LOCAL_MODEL_BASE_URL, crate::local_llm::BASE_URL);
        assert!(crate::model_warmup::is_local_base_url(LOCAL_MODEL_BASE_URL));
        assert_eq!(
            CHATGPT_API_BASE,
            crate::post_process_signin::chatgpt::API_BASE
        );
        assert!(same_text("abc", "abc"));
        assert!(!same_text("abc", "abd"));
        assert!(!same_text("abc", "ab"));
    }

    /// Moved from `settings` (it was `the_local_model_is_a_provider_where_
    /// an_engine_runs_it`): the facts of this build offer the local model
    /// where `local_llm` runs it.
    #[test]
    fn the_local_model_is_a_provider_where_this_build_offers_it() {
        let settings = get_default_settings_for(&build_facts());
        let local = settings.post_process_provider(LOCAL_MODEL_PROVIDER_ID);
        if !crate::local_llm::engine::runs_here() {
            assert!(local.is_none());
            return;
        }
        let local = local.expect("the local model's provider");
        assert_eq!(local.base_url, crate::local_llm::BASE_URL);
        assert!(!local.allow_base_url_edit);
        assert!(local.supports_structured_output);
        assert_eq!(local.api_format, PostProcessApiFormat::OpenAi);
        assert_eq!(
            settings.post_process_models[LOCAL_MODEL_PROVIDER_ID],
            crate::local_llm::catalog::suggested().id
        );
        assert!(crate::model_warmup::is_local_base_url(&local.base_url));
    }

    /// The defaults with this build's facts are what they were before the
    /// facts came from here (`cfg` in the settings).
    #[test]
    fn this_build_states_its_platform_apple_intelligence_and_version() {
        let facts = build_facts();
        assert_eq!(facts.platform(), KeyPlatform::current());
        assert_eq!(
            facts.app_version.as_deref(),
            Some(env!("CARGO_PKG_VERSION"))
        );
        let settings = get_default_settings_for(&facts);
        assert_eq!(
            settings
                .post_process_provider(APPLE_INTELLIGENCE_PROVIDER_ID)
                .is_some(),
            cfg!(all(target_os = "macos", target_arch = "aarch64"))
        );
        assert_eq!(
            settings.paste_method,
            if cfg!(target_os = "linux") {
                PasteMethod::ShiftInsert
            } else {
                PasteMethod::CtrlV
            }
        );
    }
}
