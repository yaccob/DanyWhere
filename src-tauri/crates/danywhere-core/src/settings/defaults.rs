//! The settings' defaults: the factory value of each setting, the
//! post-processing providers, models and prompts a new installation
//! starts with, and the shortcut bindings of each platform.

use super::*;

pub(super) fn default_profile_auto_by_app() -> bool {
    true
}

pub(super) fn default_model() -> String {
    "".to_string()
}

pub(super) const CURRENT_SETTINGS_SCHEMA_VERSION: u32 = 5;

pub(super) fn default_settings_schema_version() -> u32 {
    CURRENT_SETTINGS_SCHEMA_VERSION
}

pub(super) fn default_hold_threshold_ms() -> u64 {
    300
}

pub(super) fn default_always_on_microphone() -> bool {
    false
}

pub(super) fn default_dictation_key_inserts() -> bool {
    true
}

pub(super) fn default_translate_to_english() -> bool {
    false
}

pub(super) fn default_start_hidden() -> bool {
    false
}

pub(super) fn default_autostart_enabled() -> bool {
    false
}

pub(super) fn default_news_after_update() -> bool {
    true
}

pub(super) fn default_whats_new_last_seen_version() -> String {
    whats_new_version_from(system_facts())
}

/// The version a new installation has seen the "What's New" of: the app's.
pub(super) fn whats_new_version_from(facts: &SystemFacts) -> String {
    facts
        .app_version
        .clone()
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}

pub(super) fn default_selected_language() -> String {
    "auto".to_string()
}

pub(super) fn default_overlay_position() -> OverlayPosition {
    // Position only matters when the overlay is shown; whether it shows at all is
    // `overlay_style` (off out of the box where the overlay is an ordinary
    // window). So a single default suffices.
    OverlayPosition::Bottom
}

/// The preview beside a model that doesn't stream is on from the factory,
/// so every model shows a dictation's words while it records.
pub(super) fn default_live_preview_beside_model() -> bool {
    true
}

pub(super) fn default_overlay_style() -> OverlayStyle {
    overlay_style_from(system_facts())
}

/// The factory overlay where `facts` hold: the live overlay, except where
/// the overlay is an ordinary window, which is Linux without the
/// compositor's layer shell (`overlay_look::is_ordinary_window`). There it
/// stays off, as it was on every Linux until 2026-12-07, and the user
/// switches it on knowing what that means (user, 2026-12-07). Position is
/// independent and only selects top vs. bottom placement.
pub(super) fn overlay_style_from(facts: &SystemFacts) -> OverlayStyle {
    if crate::overlay_look::is_ordinary_window(facts.platform(), facts.overlay_layer_shell) {
        OverlayStyle::None
    } else {
        OverlayStyle::Live
    }
}

pub(super) fn default_vad_enabled() -> bool {
    true
}

/// DanyWhere: the switch "Use Server" is on as it comes, and in a store
/// from before there was one: a server that is set stays in use.
pub(super) fn default_server_enabled() -> bool {
    true
}

/// DanyWhere: the switch to the server's speech model is due as it comes,
/// and in a store from before there was one (`server_model_switch_due`).
pub(super) fn default_server_model_switch_due() -> bool {
    true
}

/// DanyWhere: the Sharplight server's base address as it comes, and in a
/// store from before there was one.
pub(super) fn default_sharplight_address() -> String {
    crate::sharplight_server::FACTORY_ADDRESS.to_string()
}

pub(super) fn default_long_form_chunking() -> bool {
    true
}

pub(super) fn default_language_detection_window_secs() -> u32 {
    5
}

pub(super) fn default_filler_word_removal_enabled() -> bool {
    true
}

/// The Chinese script a new installation suggests from the OS's languages.
pub(super) fn chinese_script_from(facts: &SystemFacts) -> ChineseScript {
    crate::language_guess::suggested_chinese_script(facts.languages.iter().map(String::as_str))
        .unwrap_or_default()
}

/// The spoken languages a new installation starts with: guessed from the
/// OS's preferred languages, or its locale when the OS gave none, always
/// with English included (`language_guess::suggested_languages`).
pub(super) fn spoken_languages_from(facts: &SystemFacts) -> Vec<String> {
    if facts.languages.is_empty() {
        let app_language = app_language_from(facts);
        crate::language_guess::suggested_languages([app_language.as_str()])
    } else {
        crate::language_guess::suggested_languages(facts.languages.iter().map(String::as_str))
    }
}

pub(super) fn default_debug_mode() -> bool {
    false
}

pub(super) fn default_log_level() -> LogLevel {
    LogLevel::Debug
}

pub(super) fn default_paste_delay_ms() -> u64 {
    60
}

pub(super) fn default_clipboard_notice_ms() -> u64 {
    2500
}

pub(super) fn default_paste_delay_after_ms() -> u64 {
    paste_delay_after_ms_on(system_facts().platform())
}

pub(super) fn paste_delay_after_ms_on(platform: KeyPlatform) -> u64 {
    // Linux apps fetch the pasted text from Handy only when they handle the
    // key, so restoring the old clipboard too soon pastes the old content
    // (#502). Only new installs get this; existing settings keep their value.
    match platform {
        KeyPlatform::Linux => 500,
        KeyPlatform::Macos | KeyPlatform::Windows => 60,
    }
}

pub(super) fn default_auto_submit() -> bool {
    false
}

pub(super) fn default_history_limit() -> usize {
    5
}

pub(super) fn default_recording_retention_period() -> RecordingRetentionPeriod {
    RecordingRetentionPeriod::PreserveLimit
}

pub(super) fn default_audio_feedback_volume() -> f32 {
    1.0
}

pub(super) fn default_sound_theme() -> SoundTheme {
    SoundTheme::Marimba
}

pub(super) fn default_done_sound() -> bool {
    true
}

pub(super) fn default_theme() -> Theme {
    Theme::System
}

pub(super) fn default_app_language() -> String {
    app_language_from(system_facts())
}

pub(super) fn app_language_from(facts: &SystemFacts) -> String {
    facts
        .locale
        .as_deref()
        .map(|l| l.replace('_', "-"))
        .unwrap_or_else(|| "en".to_string())
}

/// The provider id of DanyWhere's own model on this computer. The same as
/// `local_llm::PROVIDER_ID`, which a test of the app layer checks
/// (`settings_store`); kept here so that the settings know no engine.
pub const LOCAL_MODEL_PROVIDER_ID: &str = "local";

/// The base URL the local model's provider is stored with; its real port is
/// chosen when the engine starts. The same as `local_llm::BASE_URL`
/// (checked in `settings_store`).
pub const LOCAL_MODEL_BASE_URL: &str = "http://127.0.0.1:0/v1";

/// The base URL of ChatGPT's plan through its sign-in, over the Responses
/// API. The same as `post_process_signin::chatgpt::API_BASE` (checked in
/// `settings_store`).
pub const CHATGPT_API_BASE: &str = "https://api.openai.com/v1";

pub(super) fn default_show_tray_icon() -> bool {
    true
}

pub(super) fn default_post_process_provider_id() -> String {
    "openai".to_string()
}

pub fn default_post_process_providers() -> Vec<PostProcessProvider> {
    default_post_process_providers_for(system_facts())
}

/// The factory providers where `facts` hold.
pub fn default_post_process_providers_for(facts: &SystemFacts) -> Vec<PostProcessProvider> {
    let mut providers = vec![
        PostProcessProvider {
            id: "openai".to_string(),
            label: "OpenAI".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            allow_base_url_edit: false,
            models_endpoint: Some("/models".to_string()),
            supports_structured_output: true,
            api_format: PostProcessApiFormat::OpenAi,
        },
        PostProcessProvider {
            id: "zai".to_string(),
            label: "Z.AI".to_string(),
            base_url: "https://api.z.ai/api/paas/v4".to_string(),
            allow_base_url_edit: false,
            models_endpoint: Some("/models".to_string()),
            supports_structured_output: true,
            api_format: PostProcessApiFormat::OpenAi,
        },
        PostProcessProvider {
            id: "openrouter".to_string(),
            label: "OpenRouter".to_string(),
            base_url: "https://openrouter.ai/api/v1".to_string(),
            allow_base_url_edit: false,
            models_endpoint: Some("/models".to_string()),
            supports_structured_output: true,
            api_format: PostProcessApiFormat::OpenAi,
        },
        PostProcessProvider {
            id: "anthropic".to_string(),
            label: "Anthropic".to_string(),
            base_url: "https://api.anthropic.com/v1".to_string(),
            allow_base_url_edit: false,
            models_endpoint: Some("/models".to_string()),
            supports_structured_output: false,
            api_format: PostProcessApiFormat::Anthropic,
        },
        PostProcessProvider {
            id: "groq".to_string(),
            label: "Groq".to_string(),
            base_url: "https://api.groq.com/openai/v1".to_string(),
            allow_base_url_edit: false,
            models_endpoint: Some("/models".to_string()),
            supports_structured_output: false,
            api_format: PostProcessApiFormat::OpenAi,
        },
        PostProcessProvider {
            id: "cerebras".to_string(),
            label: "Cerebras".to_string(),
            base_url: "https://api.cerebras.ai/v1".to_string(),
            allow_base_url_edit: false,
            models_endpoint: Some("/models".to_string()),
            supports_structured_output: true,
            api_format: PostProcessApiFormat::OpenAi,
        },
    ];

    // Note: We always include Apple Intelligence on macOS ARM64 without checking availability
    // at startup. The availability check is deferred to when the user actually tries to use it
    // (in actions.rs). This prevents crashes on macOS 26.x beta where accessing
    // SystemLanguageModel.default during early app initialization causes SIGABRT.
    if facts.apple_intelligence {
        providers.push(PostProcessProvider {
            id: APPLE_INTELLIGENCE_PROVIDER_ID.to_string(),
            label: "Apple Intelligence".to_string(),
            base_url: "apple-intelligence://local".to_string(),
            allow_base_url_edit: false,
            models_endpoint: None,
            supports_structured_output: true,
            api_format: PostProcessApiFormat::OpenAi,
        });
    }

    // DanyWhere: its own model on this computer (`local_llm`), where the app
    // offers it ([`SystemFacts::local_model`]: wherever an engine runs it).
    if facts.local_model.is_some() {
        providers.push(PostProcessProvider {
            id: LOCAL_MODEL_PROVIDER_ID.to_string(),
            label: "DanyWhere (local)".to_string(),
            base_url: LOCAL_MODEL_BASE_URL.to_string(),
            allow_base_url_edit: false,
            models_endpoint: Some("/models".to_string()),
            supports_structured_output: true,
            api_format: PostProcessApiFormat::OpenAi,
        });
    }

    // AWS Bedrock via Mantle (OpenAI-compatible endpoint)
    providers.push(PostProcessProvider {
        id: "bedrock_mantle".to_string(),
        label: "AWS Bedrock (Mantle)".to_string(),
        base_url: "https://bedrock-mantle.us-east-1.api.aws/v1".to_string(),
        allow_base_url_edit: false,
        models_endpoint: Some("/models".to_string()),
        supports_structured_output: true,
        api_format: PostProcessApiFormat::OpenAi,
    });

    // DanyWhere: the providers of the post-processing setup (sidecar note
    // `2026-11-26_2250_nachbearbeitung-einstieg-umsetzung`, section 4.3).
    // ChatGPT's plan through its sign-in, over the Responses API; structured
    // output through `text.format` (tried on 2026-11-26, note
    // `2026-11-26_1955_nachbearbeitung-versuche`, section 1).
    providers.push(PostProcessProvider {
        id: "chatgpt".to_string(),
        label: "ChatGPT (subscription)".to_string(),
        base_url: CHATGPT_API_BASE.to_string(),
        allow_base_url_edit: false,
        models_endpoint: Some("/models".to_string()),
        supports_structured_output: true,
        api_format: PostProcessApiFormat::Responses,
    });
    // https://ai.google.dev/gemini-api/docs/openai: "Gemini models can output
    // JSON objects in any structure you define" through `response_format`.
    providers.push(PostProcessProvider {
        id: "gemini".to_string(),
        label: "Google Gemini".to_string(),
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai".to_string(),
        allow_base_url_edit: false,
        models_endpoint: Some("/models".to_string()),
        supports_structured_output: true,
        api_format: PostProcessApiFormat::OpenAi,
    });
    // https://huggingface.co/docs/inference-providers: the router; structured
    // output depends on the provider that serves the model (its guide
    // "Structured Outputs" picks one), so it isn't asked for.
    providers.push(PostProcessProvider {
        id: "huggingface".to_string(),
        label: "Hugging Face".to_string(),
        base_url: "https://router.huggingface.co/v1".to_string(),
        allow_base_url_edit: false,
        models_endpoint: Some("/models".to_string()),
        supports_structured_output: false,
        api_format: PostProcessApiFormat::OpenAi,
    });
    // https://docs.ollama.com/api/openai-compatibility (`https://ollama.com/v1`
    // with an API key); https://docs.ollama.com/cloud: "Cloud models currently
    // do not support structured outputs".
    providers.push(PostProcessProvider {
        id: "ollama_cloud".to_string(),
        label: "Ollama Cloud".to_string(),
        base_url: "https://ollama.com/v1".to_string(),
        allow_base_url_edit: false,
        models_endpoint: Some("/models".to_string()),
        supports_structured_output: false,
        api_format: PostProcessApiFormat::OpenAi,
    });

    // Custom provider always comes last
    providers.push(PostProcessProvider {
        id: "custom".to_string(),
        label: "Custom".to_string(),
        base_url: "http://localhost:11434/v1".to_string(),
        allow_base_url_edit: true,
        models_endpoint: Some("/models".to_string()),
        supports_structured_output: false,
        api_format: PostProcessApiFormat::OpenAi,
    });

    providers
}

pub(super) fn default_post_process_api_keys() -> SecretMap {
    default_post_process_api_keys_for(system_facts())
}

pub(super) fn default_post_process_api_keys_for(facts: &SystemFacts) -> SecretMap {
    let mut map = HashMap::new();
    for provider in default_post_process_providers_for(facts) {
        map.insert(provider.id, String::new());
    }
    SecretMap(map)
}

pub fn default_model_for_provider(provider_id: &str) -> String {
    default_model_for_provider_with(system_facts(), provider_id)
}

pub(super) fn default_model_for_provider_with(facts: &SystemFacts, provider_id: &str) -> String {
    match provider_id {
        APPLE_INTELLIGENCE_PROVIDER_ID => APPLE_INTELLIGENCE_DEFAULT_MODEL_ID.to_string(),
        // DanyWhere: the model the setup downloads (`local_llm::catalog`),
        // where the local model is offered.
        LOCAL_MODEL_PROVIDER_ID => facts.local_model.clone().unwrap_or_default(),
        // DanyWhere: through ChatGPT's plan it met every rule of the user's
        // long prompt, at 2.1 s in the median (sidecar note
        // `2026-11-26_1955_nachbearbeitung-versuche`, section 2).
        "chatgpt" => "gpt-6.2-sol".to_string(),
        // DanyWhere: "Our fastest, most cost-effective 3.5 model", stable
        // (https://ai.google.dev/gemini-api/docs/models, 2026-11-26).
        "gemini" => "gemini-3.5-flash-lite".to_string(),
        _ => String::new(),
    }
}

pub(super) fn default_post_process_models() -> HashMap<String, String> {
    default_post_process_models_for(system_facts())
}

pub(super) fn default_post_process_models_for(facts: &SystemFacts) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for provider in default_post_process_providers_for(facts) {
        map.insert(
            provider.id.clone(),
            default_model_for_provider_with(facts, &provider.id),
        );
    }
    map
}

pub(super) fn default_post_process_prompts() -> Vec<LLMPrompt> {
    vec![LLMPrompt {
        id: "default_improve_transcriptions".to_string(),
        name: "Improve Transcriptions".to_string(),
        // DanyWhere: Handy's text without what the fixed frame says; Handy's
        // own versions are in `prompt_frame::HANDY_IMPROVE_TRANSCRIPTIONS`.
        prompt: crate::prompt_frame::IMPROVE_TRANSCRIPTIONS.to_string(),
    }]
}

pub(super) fn default_typing_tool() -> TypingTool {
    TypingTool::Auto
}

pub fn ensure_post_process_defaults(settings: &mut AppSettings) -> bool {
    let mut changed = false;
    for provider in default_post_process_providers() {
        // Use match to do a single lookup - either sync existing or add new
        match settings
            .post_process_providers
            .iter_mut()
            .find(|p| p.id == provider.id)
        {
            Some(existing) => {
                // Sync supports_structured_output field for existing providers (migration)
                if existing.supports_structured_output != provider.supports_structured_output {
                    debug!(
                        "Updating supports_structured_output for provider '{}' from {} to {}",
                        provider.id,
                        existing.supports_structured_output,
                        provider.supports_structured_output
                    );
                    existing.supports_structured_output = provider.supports_structured_output;
                    changed = true;
                }

                // Built-in providers have a fixed API format (migration); the
                // custom provider's format is a user choice and is left alone.
                if provider.id != "custom" && existing.api_format != provider.api_format {
                    debug!(
                        "Updating api_format for provider '{}' from {:?} to {:?}",
                        provider.id, existing.api_format, provider.api_format
                    );
                    existing.api_format = provider.api_format;
                    changed = true;
                }

                // DanyWhere: a built-in provider is the factory's entry as a
                // whole (its address, its model list); only the custom
                // provider's address is the user's.
                if provider.id != "custom" && *existing != provider {
                    debug!("Restoring the built-in provider '{}'", provider.id);
                    *existing = provider.clone();
                    changed = true;
                }
            }
            None => {
                // Provider doesn't exist, add it; DanyWhere: before the
                // custom one, which stays last.
                let custom = settings
                    .post_process_providers
                    .iter()
                    .position(|p| p.id == "custom")
                    .filter(|_| provider.id != "custom");
                match custom {
                    Some(at) => settings.post_process_providers.insert(at, provider.clone()),
                    None => settings.post_process_providers.push(provider.clone()),
                }
                changed = true;
            }
        }

        if !settings.post_process_api_keys.contains_key(&provider.id) {
            settings
                .post_process_api_keys
                .insert(provider.id.clone(), String::new());
            changed = true;
        }

        let default_model = default_model_for_provider(&provider.id);
        match settings.post_process_models.get_mut(&provider.id) {
            Some(existing) => {
                if existing.is_empty() && !default_model.is_empty() {
                    *existing = default_model.clone();
                    changed = true;
                }
            }
            None => {
                settings
                    .post_process_models
                    .insert(provider.id.clone(), default_model);
                changed = true;
            }
        }
    }

    // DanyWhere: Handy's untouched default prompt becomes the one without
    // what the fixed frame says (`prompt_frame`).
    if crate::prompt_frame::replace_untouched_handy_default(&mut settings.post_process_prompts) {
        changed = true;
    }

    changed
}

/// DanyWhere: [`ensure_post_process_defaults`] for the flat values and
/// every profile, since the providers, their keys and models are profile
/// values: a provider a new version brings reaches every profile.
pub fn ensure_post_process_defaults_everywhere(settings: &mut AppSettings) -> bool {
    let flat = ensure_post_process_defaults(settings);
    let profiles = crate::profiles::ensure_in_every_profile(settings, ensure_post_process_defaults);
    flat || profiles
}

pub const SETTINGS_STORE_PATH: &str = "settings_store.json";

pub fn get_default_settings() -> AppSettings {
    get_default_settings_for(system_facts())
}

/// The factory settings as the window gets them (the command
/// `get_default_settings`): [`get_default_settings`] with the defaults'
/// values (`default_values`) as a first start stores them, which the page
/// "Workflow" compares the defaults and every profile with and writes back
/// by "From the Factory". Without the workflow, as every settings the window
/// gets (`workflow::stored::for_window`).
pub fn factory_for_window() -> AppSettings {
    factory_for_window_on(system_facts())
}

/// [`factory_for_window`] where `facts` hold.
pub(super) fn factory_for_window_on(facts: &SystemFacts) -> AppSettings {
    let mut factory = get_default_settings_for(facts);
    factory.default_values = Some(crate::profiles::default_values(&factory));
    crate::workflow::stored::for_window(&mut factory);
    factory
}

/// The factory bindings on `platform`.
pub fn default_bindings_on(
    platform: KeyPlatform,
    reads_selection: bool,
) -> HashMap<String, ShortcutBinding> {
    // DanyWhere: the start and hold shortcuts are lists of their own
    // (`start_keys`, 2026-11-26), no bindings; ⌃ instead of ⌥ on macOS
    // there (user, 2026-11-13), and the others follow so all shortcuts stay
    // alike.
    let modifier = match platform {
        KeyPlatform::Macos => "ctrl",
        KeyPlatform::Windows | KeyPlatform::Linux => "alt",
    };
    let mut bindings = HashMap::new();
    let default_paste_last_shortcut = format!("{modifier}+shift+v");

    bindings.insert(
        "paste_last_transcript".to_string(),
        ShortcutBinding {
            id: "paste_last_transcript".to_string(),
            name: "Paste Last Transcript".to_string(),
            description: "Pastes the most recent transcript again.".to_string(),
            default_binding: default_paste_last_shortcut.to_string(),
            current_binding: default_paste_last_shortcut.to_string(),
        },
    );
    // DanyWhere: puts the last transcript on the clipboard; during a
    // dictation it ends it onto the clipboard ("End Without Inserting").
    // Its combination ⌃⇧C went to "Add to Context" of the collected
    // context (`context_keys`), so it has none out of the box, where a
    // selection can be read; elsewhere it keeps it.
    let copy_last = crate::context_keys::factory_copy_last(platform, reads_selection);
    bindings.insert(copy_last.id.clone(), copy_last);
    // DanyWhere: the shortcuts of the collected context (`context_keys`).
    for binding in crate::context_keys::factory_bindings(platform, reads_selection) {
        bindings.insert(binding.id.clone(), binding);
    }
    // DanyWhere: goes to the next profile (`app_keys`), with the
    // combination "Switch Word List" had, which it replaced. L for "list";
    // Control/Alt+Shift like the paste-last shortcut. Not W: on German Mac
    // keyboards Option+Shift+W types the opening quote „ (when it was ⌥).
    let cycle_profile = crate::app_keys::factory_cycle_profile(modifier);
    bindings.insert(cycle_profile.id.clone(), cycle_profile);
    // DanyWhere: turns choosing the profile by application on and off
    // (`app_profiles`). A for "application"; Control/Alt+Shift like the
    // profile shortcut. Registered only while applications are assigned.
    let default_toggle_profile_auto_shortcut = format!("{modifier}+shift+a");

    bindings.insert(
        crate::app_profiles::TOGGLE_BINDING.to_string(),
        ShortcutBinding {
            id: crate::app_profiles::TOGGLE_BINDING.to_string(),
            name: "Choose Profile by Application".to_string(),
            description: "Turns choosing the profile by application on or off.".to_string(),
            default_binding: default_toggle_profile_auto_shortcut.to_string(),
            current_binding: default_toggle_profile_auto_shortcut.to_string(),
        },
    );
    bindings.insert(
        "cancel".to_string(),
        ShortcutBinding {
            id: "cancel".to_string(),
            name: "Cancel".to_string(),
            description: "Cancels the current recording.".to_string(),
            default_binding: "escape".to_string(),
            current_binding: "escape".to_string(),
        },
    );
    bindings
}

/// The defaults where `facts` hold: a new installation's settings. The
/// settings' own defaults ([`get_default_settings`]) are these for the facts
/// the app handed over.
pub fn get_default_settings_for(facts: &SystemFacts) -> AppSettings {
    let platform = facts.platform();
    let bindings = default_bindings_on(platform, facts.reads_selection());
    // DanyWhere: this system's factory end (since 2026-12-16 one, on the
    // start combination, which post-processes; until then on macOS the six
    // of variant b, `end_keys::variant_b_end_keys_on`).
    let app_language = app_language_from(facts);
    let end_keys = crate::end_keys::factory_end_keys_on(platform);
    AppSettings {
        settings_schema_version: default_settings_schema_version(),
        bindings,
        hold_threshold_ms: default_hold_threshold_ms(),
        // DanyWhere: on in a new installation (user, 2026-11-27, "Töne ab
        // Werk an"); Handy's was off. A store without the key stays off.
        audio_feedback: true,
        audio_feedback_volume: default_audio_feedback_volume(),
        sound_theme: default_sound_theme(),
        done_sound: default_done_sound(),
        start_hidden: default_start_hidden(),
        start_page: crate::start_page::StartPage::default(),
        last_shown_page: None,
        last_shown_manual: false,
        last_shown_editor: false,
        show_in_dock: crate::window_close::ShowInDock::default(),
        window_zoom: crate::window_zoom::WindowZoom::default(),
        autostart_enabled: default_autostart_enabled(),
        update_checks: crate::updates::UpdateChecks::default(),
        update_notice: crate::updates::UpdateNotice::default(),
        news_after_update: default_news_after_update(),
        whats_new_last_seen_version: whats_new_version_from(facts),
        selected_model: "".to_string(),
        onboarding_completed: false,
        accessibility_skipped: false,
        insert_service_shortcut_set: false,
        dictation_key_inserts: default_dictation_key_inserts(),
        dictation_service_when_idle: DictationServiceWhenIdle::default(),
        dictation_service_shortcuts_written_at: None,
        input_method_guide_seen: false,
        always_on_microphone: false,
        spoken_languages: spoken_languages_from(facts),
        selected_microphone: None,
        selected_channel: None,
        clamshell_microphone: None,
        selected_output_device: None,
        translate_to_english: false,
        selected_language: "auto".to_string(),
        overlay_position: default_overlay_position(),
        debug_mode: false,
        log_level: default_log_level(),
        custom_words: Vec::new(),
        word_lists: Vec::new(),
        active_word_list_id: None,
        dictation_context: Default::default(),
        model_unload_timeout: ModelUnloadTimeout::default(),
        history_limit: default_history_limit(),
        recording_retention_period: default_recording_retention_period(),
        recording_storage_limit: RecordingStorageLimit::default(),
        history_keep_for: crate::history_keep::HistoryKeepFor::default(),
        paste_method: PasteMethod::factory_on(platform),
        clipboard_handling: ClipboardHandling::default(),
        auto_submit: default_auto_submit(),
        auto_submit_key: AutoSubmitKey::default(),
        post_process_mode: PostProcessMode::default(),
        post_process_provider_id: default_post_process_provider_id(),
        post_process_providers: default_post_process_providers_for(facts),
        post_process_api_keys: default_post_process_api_keys_for(facts),
        post_process_models: default_post_process_models_for(facts),
        post_process_efforts: HashMap::new(),
        post_process_prompts: default_post_process_prompts(),
        post_process_selected_prompt_id: None,
        post_process_prompt_order: crate::prompt_library::default_order(
            &default_post_process_prompts(),
        ),
        post_process_timeout_secs: crate::llm_timeouts::default_post_process_timeout_secs(),
        model_list_timeout_secs: crate::llm_timeouts::default_model_list_timeout_secs(),
        mute_while_recording: false,
        raise_microphone_level: false,
        append_trailing_space: false,
        app_language,
        theme: default_theme(),
        lazy_stream_close: false,
        airpods_mode: false,
        keyboard_implementation: KeyboardImplementation::factory_on(platform),
        show_tray_icon: default_show_tray_icon(),
        paste_delay_ms: default_paste_delay_ms(),
        clipboard_notice_ms: default_clipboard_notice_ms(),
        paste_delay_after_ms: paste_delay_after_ms_on(platform),
        reliable_paste: false,
        forward_typed_keys: true,
        typing_tool: default_typing_tool(),
        external_script_path: None,
        filler_word_removal_enabled: default_filler_word_removal_enabled(),
        custom_filler_words: None,
        word_list_llm_check: false,
        chinese_script: chinese_script_from(facts),
        transcribe_accelerator: TranscribeAcceleratorSetting::default(),
        server_address: String::new(),
        server_access_key: Secret::default(),
        server_enabled: default_server_enabled(),
        server_kind: Default::default(),
        sharplight_address: default_sharplight_address(),
        sharplight_access_key: Secret::default(),
        server_post_processing: crate::post_process_place::ServerPostProcessing::Off,
        server_post_processing_chosen: false,
        server_post_processing_choices: Vec::new(),
        server_post_processing_fallback: crate::post_process_place::ServerFallback::KeepText,
        server_model_switch_due: default_server_model_switch_due(),
        speech_models_chosen_by_person: std::collections::BTreeMap::new(),
        signed_in_server: String::new(),
        speech_model_places_known: true,
        server_offer_seen: true,
        server_only_offer_seen: true,
        remove_models_on_server: false,
        post_process_request_id: String::new(),
        too_short_hold_told: 0,
        not_set_up_told: false,
        elevated_programs_told: Vec::new(),
        keeps_running_told: false,
        extra_recording_buffer_ms: 0,
        vad_enabled: default_vad_enabled(),
        long_form_chunking: default_long_form_chunking(),
        language_detection: LanguageDetectionMode::default(),
        language_detection_window_secs: default_language_detection_window_secs(),
        overlay_style: overlay_style_from(facts),
        live_preview_beside_model: default_live_preview_beside_model(),
        profiles: Vec::new(),
        active_profile_id: String::new(),
        default_values: None,
        profile_words: Vec::new(),
        profile_auto_by_app: default_profile_auto_by_app(),
        end_keys,
        start_keys: crate::start_keys::factory_start_keys_on(platform),
        hold_keys: crate::start_keys::factory_hold_keys_on(platform),
        instruction_keys: crate::instruction_keys::factory_instruction_keys_on(platform),
        history_box_height_newest: None,
        history_box_height_other: None,
        post_process_setup: Default::default(),
        chatgpt_signed_in: false,
        chatgpt_host_id: None,
        openrouter_connection: None,
        workflow: None,
        local_models: Default::default(),
        effort_memory: Default::default(),
    }
}
