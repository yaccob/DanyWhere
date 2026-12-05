//! DanyWhere: the one line about the settings the log gets at the start.
//!
//! The log file is what a user attaches to a bug report, so the line says
//! only what helps find a fault: counts, switches, choices and the ids of
//! models and providers. It never holds a prompt, a word list, a name the
//! user gave (profiles, lists, end shortcuts), an application, an address, a
//! device's name, a path or a key.

use super::AppSettings;

/// The settings in one line for the log (see the module).
pub fn log_line(settings: &AppSettings) -> String {
    let s = settings;
    let set = |value: bool| if value { "set" } else { "none" };
    let on = |value: bool| if value { "on" } else { "off" };
    let active_prompts = s
        .post_process_prompt_order
        .iter()
        .filter(|entry| entry.active)
        .count();
    let words_in_lists: usize = s.word_lists.iter().map(|list| list.words.len()).sum();
    let profiles_with_apps = s
        .profiles
        .iter()
        .filter(|profile| !profile.apps.is_empty())
        .count();
    let custom_address = s
        .post_process_provider("custom")
        .is_some_and(|custom| !custom.base_url.trim().is_empty());
    let keys = s
        .post_process_api_keys
        .values()
        .filter(|key| !key.is_empty())
        .count();
    let providers: Vec<&str> = s
        .post_process_providers
        .iter()
        .map(|provider| provider.id.as_str())
        .collect();
    let model = s
        .post_process_models
        .get(&s.post_process_provider_id)
        .map(String::as_str)
        .unwrap_or("none");
    format!(
        "Settings: schema {schema}; model {model_id}; language {language}, spoken {spoken:?}, \
         detection {detection:?}, translate {translate}; profiles {profiles} \
         ({profiles_with_apps} with apps, by app {by_app}, in use {active_profile}); \
         prompts {prompts} ({active_prompts} active); word lists {lists} ({words_in_lists} words, \
         one in use {list_in_use}); custom words {custom_words}; profile words {profile_words}; \
         post-processing {mode:?}, provider {provider}, model {model}, providers {providers:?}, \
         custom address {custom_address}, API keys {keys}, ChatGPT {chatgpt}; \
         paste {paste:?}, typing tool {typing:?}, clipboard {clipboard:?}, keyboard {keyboard:?}, \
         external script {script}, auto submit {auto_submit}; start keys {start_keys}, \
         hold keys {hold_keys}, end keys {end_keys}, instruction keys {instruction_keys}; \
         microphone {microphone}, channel {channel:?}, always on {always_on}, clamshell microphone \
         {clamshell}, output {output}; VAD {vad} ({vad_backend:?}), long form {long_form}, \
         accelerator {accelerator:?}, GPU device {gpu}; overlay {overlay:?}; sounds {sounds}; \
         context {context_entries} entries, {excluded} apps excluded; history limit {history}; \
         app language {app_language}; log level {log_level:?}, debug mode {debug}, \
         experimental {experimental}, onboarding done {onboarding}, accessibility skipped \
         {accessibility_skipped}",
        schema = s.settings_schema_version,
        model_id = s.selected_model,
        language = s.selected_language,
        spoken = s.spoken_languages,
        detection = s.language_detection,
        translate = on(s.translate_to_english),
        profiles = s.profiles.len(),
        by_app = on(s.profile_auto_by_app),
        active_profile = if s.active_profile_id.is_empty() {
            "the defaults"
        } else {
            s.active_profile_id.as_str()
        },
        prompts = s.post_process_prompts.len(),
        lists = s.word_lists.len(),
        list_in_use = s.active_word_list_id.is_some(),
        custom_words = s.custom_words.len(),
        profile_words = s.profile_words.len(),
        mode = s.post_process_mode,
        provider = s.post_process_provider_id,
        custom_address = set(custom_address),
        chatgpt = if s.chatgpt_signed_in {
            "signed in"
        } else {
            "signed out"
        },
        paste = s.paste_method,
        typing = s.typing_tool,
        clipboard = s.clipboard_handling,
        keyboard = s.keyboard_implementation,
        script = set(s
            .external_script_path
            .as_deref()
            .is_some_and(|path| !path.trim().is_empty())),
        auto_submit = on(s.auto_submit),
        start_keys = s.start_keys.len(),
        hold_keys = s.hold_keys.len(),
        end_keys = s.end_keys.len(),
        instruction_keys = s.instruction_keys.len(),
        microphone = if s.selected_microphone.is_some() {
            "chosen"
        } else {
            "default"
        },
        channel = s.selected_channel,
        always_on = on(s.always_on_microphone),
        clamshell = set(s.clamshell_microphone.is_some()),
        output = if s.selected_output_device.is_some() {
            "chosen"
        } else {
            "default"
        },
        vad = on(s.vad_enabled),
        vad_backend = s.vad_backend,
        long_form = on(s.long_form_chunking),
        accelerator = s.transcribe_accelerator,
        gpu = set(s.transcribe_gpu_device.is_some()),
        overlay = s.overlay_style,
        sounds = on(s.audio_feedback),
        context_entries = s.dictation_context.max_entries,
        excluded = s.dictation_context.excluded_apps.len(),
        history = s.history_limit,
        app_language = s.app_language,
        log_level = s.log_level,
        debug = on(s.debug_mode),
        experimental = on(s.experimental_enabled),
        onboarding = s.onboarding_completed,
        accessibility_skipped = s.accessibility_skipped,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::{Profile, ProfileValues};
    use crate::settings::{get_default_settings, LLMPrompt, PostProcessProvider};
    use crate::word_lists::WordList;

    /// Every text the user can put into the settings, each marked with
    /// "sentinel", where the factory settings have a place for it.
    fn settings_full_of_the_users_text() -> AppSettings {
        let mut settings = get_default_settings();
        settings.post_process_prompts.push(LLMPrompt {
            id: "prompt_1795300000001".into(),
            name: "Sentinel prompt name".into(),
            prompt: "Sentinel prompt text about Mrs Example".into(),
        });
        settings.word_lists.push(WordList {
            id: "list_1795300000002".into(),
            name: "Sentinel list name".into(),
            words: vec!["SentinelWordOne".into(), "SentinelWordTwo".into()],
        });
        settings.active_word_list_id = Some("list_1795300000002".into());
        settings.custom_words = vec!["SentinelCustomWord".into()];
        settings.profile_words = vec!["SentinelProfileWord".into()];
        settings.custom_filler_words = Some(vec!["sentinelfiller".into()]);
        settings.selected_microphone = Some("Sentinel's AirPods".into());
        settings.clamshell_microphone = Some("Sentinel's desk microphone".into());
        settings.selected_output_device = Some("Sentinel's speakers".into());
        settings.external_script_path = Some("/Users/sentinel/bin/paste.sh".into());
        settings.dictation_context.excluded_apps = vec!["com.sentinel.secret".into()];
        settings
            .post_process_api_keys
            .insert("openai".into(), "sk-sentinel-key".into());
        if let Some(custom) = settings.post_process_provider_mut("custom") {
            custom.base_url = "https://sentinel.example.org/v1".into();
            custom.label = "Sentinel's server".into();
        } else {
            settings.post_process_providers.push(PostProcessProvider {
                id: "custom".into(),
                label: "Sentinel's server".into(),
                base_url: "https://sentinel.example.org/v1".into(),
                allow_base_url_edit: true,
                models_endpoint: None,
                supports_structured_output: false,
                api_format: Default::default(),
            });
        }
        for end in settings.end_keys.iter_mut() {
            end.name = "Sentinel end name".into();
            end.append_text = "Kind regards, Sentinel".into();
        }
        let mut values = ProfileValues::from_settings(&settings);
        values.profile_words = vec!["SentinelOtherProfileWord".into()];
        let mut profile = Profile::new("profile_1795300000003", "Sentinel profile", values);
        profile.apps = vec!["com.sentinel.mail".into()];
        settings.profiles.push(profile);
        settings
    }

    #[test]
    fn the_line_holds_none_of_the_users_text() {
        let line = log_line(&settings_full_of_the_users_text());
        assert!(
            !line.to_lowercase().contains("sentinel"),
            "the user's text in the log line: {line}"
        );
        assert!(!line.contains("Mrs Example"), "{line}");
        assert!(!line.contains("sk-"), "{line}");
        assert!(!line.contains("http"), "{line}");
        // Model ids may hold a "/" (OpenRouter's "vendor/model"), paths and
        // addresses don't get in.
        assert!(!line.contains("/Users"), "a path: {line}");
        assert!(!line.contains("://"), "an address: {line}");
    }

    #[test]
    fn the_line_is_one_line() {
        let line = log_line(&settings_full_of_the_users_text());
        assert!(!line.contains('\n'), "{line}");
        assert!(line.len() < 2000, "{} characters", line.len());
    }

    /// What helps find a fault stays: counts and choices.
    #[test]
    fn the_line_says_what_helps_find_a_fault() {
        let settings = settings_full_of_the_users_text();
        let line = log_line(&settings);
        for part in [
            format!("model {}", settings.selected_model),
            format!("language {}", settings.selected_language),
            format!("prompts {}", settings.post_process_prompts.len()),
            format!("word lists {}", settings.word_lists.len()),
            format!("profiles {}", settings.profiles.len()),
            format!("provider {}", settings.post_process_provider_id),
            format!("paste {:?}", settings.paste_method),
            format!("log level {:?}", settings.log_level),
            format!("end keys {}", settings.end_keys.len()),
            "external script set".to_string(),
            "custom address set".to_string(),
            "API keys 1".to_string(),
            "microphone chosen".to_string(),
        ] {
            assert!(line.contains(&part), "{part:?} missing in: {line}");
        }
    }

    #[test]
    fn the_factory_settings_have_no_script_and_the_default_microphone() {
        let line = log_line(&get_default_settings());
        assert!(line.contains("external script none"), "{line}");
        assert!(line.contains("microphone default"), "{line}");
        assert!(line.contains("API keys 0"), "{line}");
    }
}
