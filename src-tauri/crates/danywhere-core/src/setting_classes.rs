//! DanyWhere: which settings belong to a profile and which to the app (the
//! user's decisions P6 and P11 of 2026-11-19).
//!
//! Every setting that concerns a dictation is a profile value with a
//! default: a field of [`ProfileValues`], mirrored by the flat field of
//! [`AppSettings`] with the same name. What concerns the machine, the app or
//! the state of the interface is an application setting, on one of the pages
//! of "Application Settings". Every field of [`AppSettings`] is in exactly
//! one class; a test fails when a field is in none or in two, e.g. after a
//! Handy merge adds one, so it is classified on purpose.
//!
//! The profile values are not listed here: they are the serde fields of
//! [`ProfileValues`], so a field moves into a profile by being added there.

// The lists are for the settings pages to come (strands E1 and E2); until
// then only the tests read them.
#![cfg_attr(not(test), allow(dead_code))]

#[cfg(test)]
use crate::profiles::ProfileValues;
#[cfg(test)]
use crate::settings::AppSettings;

/// What a field of [`AppSettings`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingClass {
    /// A profile value: a field of [`ProfileValues`] with the same name, or
    /// a struct whose parts are profile values ([`NESTED_PROFILE_FIELDS`]).
    Profile,
    /// An application setting, on its page.
    App(AppPage),
    /// Concerns a dictation, but is still the same for every profile: it
    /// becomes a profile value with other work.
    Global,
    /// Shared by all profiles, which choose from it (e.g. a collection of
    /// prompts), not a profile value of its own.
    Shared,
    /// The profiles themselves and how one is chosen.
    Profiles,
    /// State the app keeps for itself and never shows as a setting.
    Internal,
    /// Read only by a migration; another field replaced it.
    Legacy,
}

/// The pages of "Application Settings" (P11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppPage {
    General,
    /// DanyWhere: the DanyWhere server that recognizes speech instead of
    /// this computer (`speech_server`), and its post-processing
    /// (`post_process_place`).
    Server,
    Updates,
    Storage,
    Accessibility,
    Debug,
    /// DanyWhere: the page "Workflow": the hold time, which every workflow
    /// keeps as its own (`Workflow::hold_ms`), made from this value where
    /// the lists make one; on the Debug page until the workflows.
    Workflow,
}

/// Application settings by page.
pub const APP_SETTINGS: &[(&str, AppPage)] = &[
    ("autostart_enabled", AppPage::General),
    ("start_hidden", AppPage::General),
    // DanyWhere: what the window shows after the app starts (`start_page`).
    ("start_page", AppPage::General),
    // DanyWhere: whether the Dock shows DanyWhere without a window (macOS,
    // `window_close`).
    ("show_in_dock", AppPage::General),
    // DanyWhere: how large each window shows its page (`window_zoom`).
    ("window_zoom", AppPage::General),
    ("show_tray_icon", AppPage::General),
    ("app_language", AppPage::General),
    ("theme", AppPage::General),
    // DanyWhere: the DanyWhere server that recognizes speech instead of
    // this computer (`speech_server`); on the Debug page until 0.9.5.
    ("server_enabled", AppPage::Server),
    ("server_address", AppPage::Server),
    ("server_access_key", AppPage::Server),
    // DanyWhere: which kind of server that is, and a Sharplight server's own
    // address and key (`sharplight_server`), on the same page.
    ("server_kind", AppPage::Server),
    ("sharplight_address", AppPage::Server),
    ("sharplight_access_key", AppPage::Server),
    // DanyWhere: who post-processes when a DanyWhere server is in use, and
    // what follows when it doesn't (`post_process_place`); on the Debug page
    // until 2026-12-08.
    ("server_post_processing", AppPage::Server),
    ("server_post_processing_chosen", AppPage::Server),
    ("server_post_processing_choices", AppPage::Server),
    ("server_post_processing_fallback", AppPage::Server),
    // DanyWhere: whether the switch to a Sharplight server's speech model is
    // due (`server_model_choice`); no control of its own.
    ("server_model_switch_due", AppPage::Server),
    // DanyWhere: the speech model the person chose by hand in each layer,
    // which the server's choice leaves alone (`server_model_choice`); no
    // control of its own.
    ("speech_models_chosen_by_person", AppPage::Server),
    // DanyWhere: the server signed in to last, where another sign-in moves
    // nothing (`server_model_choice`); no control of its own.
    ("signed_in_server", AppPage::Server),
    // DanyWhere: whether the chosen speech models say where they run
    // (`model_choice`); no control of its own.
    ("speech_model_places_known", AppPage::Server),
    // DanyWhere: the one-time offer to dictate on DanyWhere's server, and
    // its box to delete the models downloaded here (`server_offer`).
    ("server_offer_seen", AppPage::Server),
    // DanyWhere: the same offer once more where no speech model runs
    // (`speech_here`).
    ("server_only_offer_seen", AppPage::Server),
    ("remove_models_on_server", AppPage::Server),
    ("update_checks", AppPage::Updates),
    ("news_after_update", AppPage::Updates),
    ("recording_storage_limit", AppPage::Storage),
    // DanyWhere: how long History keeps an entry (`history_keep`).
    ("history_keep_for", AppPage::Storage),
    ("model_unload_timeout", AppPage::Storage),
    ("accessibility_skipped", AppPage::Accessibility),
    // DanyWhere: what the overlay said of shortcuts that did nothing
    // (`key_hints`); no control of their own.
    ("too_short_hold_told", AppPage::Accessibility),
    ("elevated_programs_told", AppPage::Accessibility),
    ("keyboard_implementation", AppPage::Accessibility),
    ("dictation_key_inserts", AppPage::Accessibility),
    ("dictation_service_when_idle", AppPage::Accessibility),
    // DanyWhere: keys typed during a dictation follow its text (`typed_keys`);
    // on out of the box, and switched on once at the update (schema 5).
    ("forward_typed_keys", AppPage::Accessibility),
    ("debug_mode", AppPage::Debug),
    ("log_level", AppPage::Debug),
    ("hold_threshold_ms", AppPage::Workflow),
    ("paste_delay_ms", AppPage::Debug),
    ("paste_delay_after_ms", AppPage::Debug),
    ("reliable_paste", AppPage::Debug),
    ("extra_recording_buffer_ms", AppPage::Debug),
    ("lazy_stream_close", AppPage::Debug),
    ("transcribe_accelerator", AppPage::Debug),
    ("model_list_timeout_secs", AppPage::Debug),
];

/// Fields that concern a dictation but stay the same for every profile
/// until other work makes them profile values. Since strand D the shortcuts
/// (`bindings`, a map by id) and the end shortcuts (`end_keys`) are profile
/// values, since 2026-11-26 the start and hold shortcuts too.
pub const GLOBAL: &[&str] = &[];

/// Fields shared by all profiles, which choose from them.
pub const SHARED: &[&str] = &[
    // The prompt library; each profile's `post_process_prompt_order` says
    // which of them run, in what order (`prompt_library`).
    "post_process_prompts",
];

/// The profiles and how one is chosen.
pub const PROFILES: &[&str] = &[
    "profiles",
    "active_profile_id",
    "profile_auto_by_app",
    "default_values",
];

/// State the app keeps for itself.
pub const INTERNAL: &[&str] = &[
    "settings_schema_version",
    "onboarding_completed",
    "insert_service_shortcut_set",
    "dictation_service_shortcuts_written_at",
    "whats_new_last_seen_version",
    // DanyWhere: what is known of the newest version found (`updates::notice`).
    "update_notice",
    // The input method's setup guide was shown (`input_method`).
    "input_method_guide_seen",
    "history_box_height_newest",
    "history_box_height_other",
    // The post-processing setup (`post_process_setup`): its answers, the
    // sign-ins it made and what OpenRouter said about its key. For the app
    // as a whole, never in a profile or its export.
    "post_process_setup",
    "chatgpt_signed_in",
    "chatgpt_host_id",
    "openrouter_connection",
    // This computer's id in the requests to a language model (`llm_request`).
    "post_process_request_id",
    // The windows open last, and the settings' page then (`start_page`).
    "last_shown_page",
    "last_shown_manual",
    "last_shown_editor",
    // A dictation said that post-processing isn't set up (`not_set_up_notice`).
    "not_set_up_told",
    // Closing the window said that DanyWhere keeps running (`window_close`).
    "keeps_running_told",
];

/// Fields only a migration reads: the storage limit replaced the first two,
/// the "Append" field (now the end shortcuts', `end_keys`) the next three,
/// the prompt order (`prompt_library`) Handy's selected prompt.
pub const LEGACY: &[&str] = &[
    "history_limit",
    "recording_retention_period",
    "auto_submit",
    "auto_submit_key",
    "append_trailing_space",
    "post_process_selected_prompt_id",
];

/// Flat fields that are a struct whose parts are profile values of other
/// names, with those names. `profiles::ProfileValues` mirrors them by hand.
pub const NESTED_PROFILE_FIELDS: &[(&str, &[&str])] = &[(
    "dictation_context",
    &[
        "context_age_limit_minutes",
        "context_max_entries",
        "context_char_budget",
        "context_excluded_apps",
        "context_scope",
    ],
)];

/// Every class `field` is listed in, in the lists above or as a profile
/// value (`profile_values`: the serde names of [`ProfileValues`]). A sound
/// classification gives exactly one.
pub fn classes_of(field: &str, profile_values: &[String]) -> Vec<SettingClass> {
    let mut classes = Vec::new();
    if profile_values.iter().any(|name| name == field)
        || NESTED_PROFILE_FIELDS.iter().any(|(name, _)| *name == field)
    {
        classes.push(SettingClass::Profile);
    }
    for (name, page) in APP_SETTINGS {
        if *name == field {
            classes.push(SettingClass::App(*page));
        }
    }
    let lists: [(&[&str], SettingClass); 5] = [
        (GLOBAL, SettingClass::Global),
        (SHARED, SettingClass::Shared),
        (PROFILES, SettingClass::Profiles),
        (INTERNAL, SettingClass::Internal),
        (LEGACY, SettingClass::Legacy),
    ];
    for (list, class) in lists {
        if list.contains(&field) {
            classes.push(class);
        }
    }
    classes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The serde names of a struct's fields.
    fn field_names<T: serde::Serialize>(value: &T) -> Vec<String> {
        match serde_json::to_value(value).expect("serializes") {
            serde_json::Value::Object(map) => map.keys().cloned().collect(),
            other => panic!("not a struct: {other}"),
        }
    }

    fn profile_value_names() -> Vec<String> {
        field_names(&ProfileValues::default())
    }

    #[test]
    fn every_setting_is_in_exactly_one_class() {
        let profile_values = profile_value_names();
        let wrong: Vec<String> = field_names(&AppSettings::default())
            .into_iter()
            .filter_map(|field| {
                let classes = classes_of(&field, &profile_values);
                (classes.len() != 1).then(|| format!("{field}: {classes:?}"))
            })
            .collect();
        assert!(
            wrong.is_empty(),
            "Settings in no class or in more than one (classify them in \
             setting_classes.rs, or make them profile values):\n{}",
            wrong.join("\n")
        );
    }

    #[test]
    fn every_listed_name_is_a_setting() {
        let settings = field_names(&AppSettings::default());
        let listed = APP_SETTINGS
            .iter()
            .map(|(name, _)| *name)
            .chain(GLOBAL.iter().copied())
            .chain(SHARED.iter().copied())
            .chain(PROFILES.iter().copied())
            .chain(INTERNAL.iter().copied())
            .chain(LEGACY.iter().copied())
            .chain(NESTED_PROFILE_FIELDS.iter().map(|(name, _)| *name));
        let unknown: Vec<&str> = listed
            .filter(|name| !settings.iter().any(|field| field == name))
            .collect();
        assert!(unknown.is_empty(), "Not settings: {unknown:?}");
    }

    #[test]
    fn every_profile_value_mirrors_a_setting() {
        let settings = field_names(&AppSettings::default());
        let nested: Vec<&str> = NESTED_PROFILE_FIELDS
            .iter()
            .flat_map(|(_, parts)| parts.iter().copied())
            .collect();
        let orphans: Vec<String> = profile_value_names()
            .into_iter()
            .filter(|name| {
                !settings.iter().any(|field| field == name) && !nested.contains(&name.as_str())
            })
            .collect();
        assert!(
            orphans.is_empty(),
            "Profile values without a flat field: {orphans:?}"
        );
    }

    #[test]
    fn every_part_of_the_context_settings_is_a_profile_value() {
        let parts = field_names(&crate::dictation_context::DictationContextSettings::default());
        let (_, mirrored) = NESTED_PROFILE_FIELDS
            .iter()
            .find(|(name, _)| *name == "dictation_context")
            .expect("listed");
        assert_eq!(parts.len(), mirrored.len(), "{parts:?} vs {mirrored:?}");
        let values = profile_value_names();
        for name in mirrored.iter() {
            assert!(values.iter().any(|value| value == name), "{name}");
        }
    }

    /// The settings that became profile values on 2026-11-19 (P6): they
    /// concern a dictation, so a profile may have its own.
    #[test]
    fn what_concerns_a_dictation_is_a_profile_value() {
        let values = profile_value_names();
        let expected = [
            "start_keys",
            "hold_keys",
            "audio_feedback",
            "audio_feedback_volume",
            "sound_theme",
            "done_sound",
            "mute_while_recording",
            "raise_microphone_level",
            "always_on_microphone",
            "selected_microphone",
            "selected_channel",
            "clamshell_microphone",
            "selected_output_device",
            "airpods_mode",
            "overlay_position",
            "overlay_style",
            "paste_method",
            "clipboard_handling",
            "clipboard_notice_ms",
            "typing_tool",
            "external_script_path",
            "custom_words",
            "context_excluded_apps",
            "post_process_providers",
            "post_process_api_keys",
            "post_process_timeout_secs",
            "vad_enabled",
            "long_form_chunking",
            // DanyWhere: the word list check (`word_list_check`), 2026-11-24.
            "word_list_llm_check",
            // DanyWhere: the live preview beside the model (`live_preview`).
            "live_preview_beside_model",
        ];
        let missing: Vec<&str> = expected
            .iter()
            .copied()
            .filter(|name| !values.iter().any(|value| value == name))
            .collect();
        assert!(missing.is_empty(), "Not profile values yet: {missing:?}");
    }

    #[test]
    fn a_field_in_two_lists_is_reported_twice() {
        let values = vec!["selected_model".to_string()];
        assert_eq!(
            classes_of("selected_model", &values),
            vec![SettingClass::Profile]
        );
        assert_eq!(
            classes_of("debug_mode", &values),
            vec![SettingClass::App(AppPage::Debug)]
        );
        // DanyWhere: the server's settings are the page Server's, those of
        // its post-processing too (the Debug page's until 2026-12-08).
        for field in [
            "server_enabled",
            "server_address",
            "server_access_key",
            "server_post_processing",
            "server_post_processing_fallback",
        ] {
            assert_eq!(
                classes_of(field, &values),
                vec![SettingClass::App(AppPage::Server)],
                "{field}"
            );
        }
        // DanyWhere: the hold time stands on the page Workflow (an event
        // of the picture), no longer on the Debug page.
        assert_eq!(
            classes_of("hold_threshold_ms", &values),
            vec![SettingClass::App(AppPage::Workflow)]
        );
        assert!(classes_of("not_a_setting", &values).is_empty());
        let mut twice = values.clone();
        twice.push("debug_mode".to_string());
        assert_eq!(classes_of("debug_mode", &twice).len(), 2);
    }
}
