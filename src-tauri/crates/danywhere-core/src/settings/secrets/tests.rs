use super::*;

use serde_json::{json, Value};

use crate::profile_layers::{self, Scope};
use crate::profiles::{self, DEFAULT_PROFILE_ID};
use crate::settings::{factory_for_window, get_default_settings};

/// Every secret's value names its place, so that a search finds each.
const DEFAULTS_ANTHROPIC: &str = "sk-ant-DEFAULTS-0001";
const DEFAULTS_OPENAI: &str = "sk-openai-DEFAULTS-0002";
const PROFILE_ANTHROPIC: &str = "sk-ant-PROFILE-0004";
const PROFILE_OPENAI: &str = "sk-openai-PROFILE-0005";
const SERVER_KEY: &str = "dw-SERVER-0006";
const SHARPLIGHT_KEY: &str = "sl-SHARPLIGHT-0007";

const ALL_SECRETS: [&str; 6] = [
    DEFAULTS_ANTHROPIC,
    DEFAULTS_OPENAI,
    PROFILE_ANTHROPIC,
    PROFILE_OPENAI,
    SERVER_KEY,
    SHARPLIGHT_KEY,
];

const PROFILE: &str = "profile_1795300000001";

/// Settings with a secret in every place one can be: the values in use
/// (the defaults', which are in use), the defaults, a profile, the
/// server's key and the old Sharplight key.
fn settings_with_every_secret() -> AppSettings {
    let mut settings = get_default_settings();
    profiles::ensure_profiles(&mut settings);
    let profile = profiles::duplicate(&mut settings, DEFAULT_PROFILE_ID, "Mail", 1_795_300_000_001)
        .expect("a profile");
    assert_eq!(profile.id, PROFILE);
    for map in [
        &mut settings.post_process_api_keys,
        &mut settings
            .default_values
            .as_mut()
            .expect("the defaults")
            .post_process_api_keys,
    ] {
        map.insert("anthropic".into(), DEFAULTS_ANTHROPIC.into());
        map.insert("openai".into(), DEFAULTS_OPENAI.into());
    }
    let profile = Scope::Profile { id: PROFILE.into() };
    for (provider, key) in [("anthropic", PROFILE_ANTHROPIC), ("openai", PROFILE_OPENAI)] {
        profile_layers::set_entry(
            &mut settings,
            &profile,
            "post_process_api_keys",
            provider,
            json!(key),
        )
        .expect("the profile's own key");
    }
    settings.server_access_key = Secret::new(SERVER_KEY);
    settings.sharplight_access_key = Secret::new(SHARPLIGHT_KEY);
    settings
}

fn text_of(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).unwrap()
}

fn assert_no_secret_in(text: &str, what: &str) {
    for secret in ALL_SECRETS {
        assert!(!text.contains(secret), "{what} holds {secret}");
    }
}

fn profile_keys(settings: &AppSettings) -> &SecretMap {
    &settings
        .profiles
        .iter()
        .find(|profile| profile.id == PROFILE)
        .expect("the profile")
        .values
        .post_process_api_keys
}

fn defaults_keys(settings: &AppSettings) -> &SecretMap {
    &settings
        .default_values
        .as_ref()
        .unwrap()
        .post_process_api_keys
}

/// Every key of `settings`, by place, to compare before and after.
fn every_key(settings: &AppSettings) -> Vec<(String, String)> {
    let mut keys: Vec<(String, String)> = Vec::new();
    let mut add = |place: &str, map: &SecretMap| {
        for (provider, key) in map.iter() {
            keys.push((format!("{place}/{provider}"), key.clone()));
        }
    };
    add("in use", &settings.post_process_api_keys);
    add("defaults", defaults_keys(settings));
    for profile in &settings.profiles {
        add(&profile.id, &profile.values.post_process_api_keys);
    }
    keys.push(("server".into(), settings.server_access_key.expose().into()));
    keys.push((
        "sharplight".into(),
        settings.sharplight_access_key.expose().into(),
    ));
    keys.sort();
    keys
}

// ---- what the window gets ----------------------------------------------

#[test]
fn the_window_gets_no_secret_only_that_one_is_stored() {
    let marks = WindowMarks::new();
    let settings = settings_with_every_secret();
    let full = text_of(&settings);
    for secret in ALL_SECRETS {
        assert!(full.contains(secret), "the fixture holds {secret}");
    }

    let shown = hidden(settings, &marks);

    assert_no_secret_in(&text_of(&shown), "the settings for the window");
    assert!(shown.post_process_api_keys["anthropic"].starts_with(STORED_SECRET));
    assert!(defaults_keys(&shown)["anthropic"].starts_with(STORED_SECRET));
    assert!(profile_keys(&shown)["openai"].starts_with(STORED_SECRET));
    assert!(shown.server_access_key.expose().starts_with(STORED_SECRET));
    assert!(shown
        .sharplight_access_key
        .expose()
        .starts_with(STORED_SECRET));
}

#[test]
fn an_empty_key_stays_empty_for_the_window() {
    let marks = WindowMarks::new();
    let mut settings = get_default_settings();
    settings
        .post_process_api_keys
        .insert("openai".into(), String::new());

    let shown = hidden(settings, &marks);

    assert_eq!(shown.post_process_api_keys["openai"], "");
    assert!(shown.server_access_key.is_empty());
}

#[test]
fn a_profile_for_the_window_holds_no_secret() {
    let marks = WindowMarks::new();
    let mut profile = settings_with_every_secret().profiles.remove(0);

    hide_in_profile(&mut profile, &marks);

    assert_no_secret_in(&text_of(&profile), "the profile");
    assert!(profile.values.post_process_api_keys["anthropic"].starts_with(STORED_SECRET));
}

/// The defaults the window asks for hold no key at all.
#[test]
fn the_factory_settings_hold_no_secret() {
    let factory = factory_for_window();
    let text = text_of(&factory);
    assert!(!text.contains(STORED_SECRET));
    let defaults = factory.default_values.expect("the defaults' values");
    for keys in [
        &factory.post_process_api_keys,
        &defaults.post_process_api_keys,
    ] {
        for key in keys.values() {
            assert_eq!(key, "");
        }
    }
}

#[test]
fn a_mark_says_no_more_than_which_places_hold_the_same_key() {
    let marks = WindowMarks::new();
    let first = marks.mark(DEFAULTS_ANTHROPIC);

    assert_eq!(
        marks.mark(DEFAULTS_ANTHROPIC),
        first,
        "the same key, the same mark"
    );
    assert_ne!(
        marks.mark(DEFAULTS_OPENAI),
        first,
        "another key, another mark"
    );
    assert!(!first.contains("DEFAULTS") && !first.contains("sk-"));
    assert_eq!(
        WindowMarks::new().mark(DEFAULTS_ANTHROPIC).len(),
        first.len(),
        "every mark is as long as any other"
    );
    assert_ne!(
        WindowMarks::new().mark(DEFAULTS_ANTHROPIC),
        first,
        "another run, another mark"
    );
}

#[test]
fn the_marks_show_no_key_in_a_debug_line() {
    let marks = WindowMarks::new();
    marks.mark(SERVER_KEY);
    assert!(!format!("{marks:?}").contains(SERVER_KEY));
}

/// A new secret among the settings must be hidden too: this counts the
/// fields of a secret's type in the files that declare settings, so that
/// one added there fails here until `hidden` and `keep_stored` take it.
#[test]
fn every_secret_field_is_known_here() {
    let declared = |source: &str| {
        source
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("pub ") && !line.starts_with("pub fn"))
            .filter(|line| line.ends_with(": Secret,") || line.ends_with(": SecretMap,"))
            .count()
    };
    let settings = declared(include_str!("../mod.rs"));
    let profiles = declared(include_str!("../../profiles.rs"));
    // post_process_api_keys, server_access_key, sharplight_access_key
    assert_eq!(settings, 3, "secret fields of AppSettings");
    // ProfileValues::post_process_api_keys
    assert_eq!(profiles, 1, "secret fields of ProfileValues");
}

// ---- what the window writes back ---------------------------------------

/// The settings as stored and as the window got them.
fn stored_and_shown(marks: &WindowMarks) -> (AppSettings, AppSettings) {
    let stored = settings_with_every_secret();
    let shown = hidden(stored.clone(), marks);
    (stored, shown)
}

#[test]
fn changing_any_other_setting_keeps_every_key() {
    let marks = WindowMarks::new();
    let (mut stored, _) = stored_and_shown(&marks);
    let keys = every_key(&stored);

    change_keeping_secrets(&mut stored, &marks, |settings| {
        settings.selected_language = "fr".into();
        profile_layers::set_value(
            settings,
            &Scope::Defaults,
            "custom_words",
            json!(["Sayuri"]),
        )?;
        profile_layers::set_value(
            settings,
            &Scope::Profile { id: PROFILE.into() },
            "selected_language",
            json!("de"),
        )
    })
    .unwrap();

    assert_eq!(every_key(&stored), keys);
}

/// The window sends a whole map back as it holds it, marks and all.
#[test]
fn a_whole_map_from_the_window_keeps_every_key() {
    let marks = WindowMarks::new();
    let (mut stored, shown) = stored_and_shown(&marks);
    let keys = every_key(&stored);
    let defaults_map = serde_json::to_value(defaults_keys(&shown)).unwrap();
    let profile_map = serde_json::to_value(profile_keys(&shown)).unwrap();

    change_keeping_secrets(&mut stored, &marks, |settings| {
        let defaults = Scope::Defaults;
        let profile = Scope::Profile { id: PROFILE.into() };
        profile_layers::set_value(settings, &defaults, "post_process_api_keys", defaults_map)?;
        profile_layers::set_value(settings, &profile, "post_process_api_keys", profile_map)
    })
    .unwrap();

    assert_eq!(every_key(&stored), keys);
    assert!(
        !text_of(&stored).contains(STORED_SECRET),
        "no mark is stored"
    );
}

/// An entry of the map, sent back as the window holds it (holding a
/// coupled entry as the profile's own).
#[test]
fn an_entry_held_from_the_window_keeps_its_key() {
    let marks = WindowMarks::new();
    let (mut stored, shown) = stored_and_shown(&marks);
    let mark = profile_keys(&shown)["anthropic"].clone();

    change_keeping_secrets(&mut stored, &marks, |settings| {
        let profile = Scope::Profile { id: PROFILE.into() };
        profile_layers::set_entry(
            settings,
            &profile,
            "post_process_api_keys",
            "anthropic",
            json!(mark),
        )
    })
    .unwrap();

    assert_eq!(profile_keys(&stored)["anthropic"], PROFILE_ANTHROPIC);
}

/// "Change the default instead": the window copies the profile's entry to
/// the defaults; the defaults get the profile's key, not their old one.
#[test]
fn a_profile_s_key_copied_to_the_defaults_is_that_key() {
    let marks = WindowMarks::new();
    let (mut stored, shown) = stored_and_shown(&marks);
    let mark = profile_keys(&shown)["anthropic"].clone();

    change_keeping_secrets(&mut stored, &marks, |settings| {
        profile_layers::set_entry(
            settings,
            &Scope::Defaults,
            "post_process_api_keys",
            "anthropic",
            json!(mark),
        )
    })
    .unwrap();

    assert_eq!(defaults_keys(&stored)["anthropic"], PROFILE_ANTHROPIC);
}

#[test]
fn deleting_a_key_deletes_it_and_only_it() {
    let marks = WindowMarks::new();
    let (mut stored, _) = stored_and_shown(&marks);

    change_keeping_secrets(&mut stored, &marks, |settings| {
        profile_layers::set_entry(
            settings,
            &Scope::Defaults,
            "post_process_api_keys",
            "anthropic",
            json!(""),
        )?;
        settings.server_access_key = Secret::new("");
        Ok(())
    })
    .unwrap();

    assert_eq!(defaults_keys(&stored)["anthropic"], "");
    assert!(stored.server_access_key.is_empty());
    assert_eq!(profile_keys(&stored)["anthropic"], PROFILE_ANTHROPIC);
    assert_eq!(stored.sharplight_access_key.expose(), SHARPLIGHT_KEY);
}

#[test]
fn replacing_a_key_replaces_it_and_the_other_provider_keeps_its_own() {
    let marks = WindowMarks::new();
    let (mut stored, _) = stored_and_shown(&marks);

    change_keeping_secrets(&mut stored, &marks, |settings| {
        let profile = Scope::Profile { id: PROFILE.into() };
        profile_layers::set_entry(
            settings,
            &profile,
            "post_process_api_keys",
            "openai",
            json!("sk-openai-NEW"),
        )
    })
    .unwrap();

    assert_eq!(profile_keys(&stored)["openai"], "sk-openai-NEW");
    assert_eq!(profile_keys(&stored)["anthropic"], PROFILE_ANTHROPIC);
    let shown = hidden(stored.clone(), &marks);
    assert_ne!(
        profile_keys(&shown)["openai"],
        profile_keys(&shown)["anthropic"],
        "two providers' keys get two marks"
    );
}

/// The window sends each provider's mark for the other provider: each
/// place gets the key the mark stands for, so nothing mixes unnoticed and
/// nothing is lost.
#[test]
fn two_providers_marks_resolve_to_their_own_keys() {
    let marks = WindowMarks::new();
    let (mut stored, shown) = stored_and_shown(&marks);
    let anthropic = shown.post_process_api_keys["anthropic"].clone();
    let openai = shown.post_process_api_keys["openai"].clone();

    change_keeping_secrets(&mut stored, &marks, |settings| {
        settings
            .post_process_api_keys
            .insert("anthropic".into(), anthropic);
        settings
            .post_process_api_keys
            .insert("openai".into(), openai);
        Ok(())
    })
    .unwrap();

    assert_eq!(
        stored.post_process_api_keys["anthropic"],
        DEFAULTS_ANTHROPIC
    );
    assert_eq!(stored.post_process_api_keys["openai"], DEFAULTS_OPENAI);
}

#[test]
fn a_key_typed_after_the_mark_is_that_key() {
    let marks = WindowMarks::new();
    let (mut stored, shown) = stored_and_shown(&marks);
    let typed = format!("{} sk-ant-TYPED", shown.server_access_key.expose());

    change_keeping_secrets(&mut stored, &marks, |settings| {
        settings.server_access_key = Secret::new(typed);
        Ok(())
    })
    .unwrap();

    assert_eq!(stored.server_access_key.expose(), "sk-ant-TYPED");
}

/// A mark this run never gave out (the window of an earlier run, a hand
/// edit) can't name a key: the place keeps what it held, and where it held
/// none it gets none.
#[test]
fn a_mark_nobody_gave_out_keeps_what_the_place_held() {
    let marks = WindowMarks::new();
    let (mut stored, _) = stored_and_shown(&marks);
    let stranger = format!("{STORED_SECRET}0123456789abcdef");

    change_keeping_secrets(&mut stored, &marks, |settings| {
        settings
            .post_process_api_keys
            .insert("anthropic".into(), stranger.clone());
        settings
            .post_process_api_keys
            .insert("groq".into(), stranger.clone());
        settings
            .post_process_api_keys
            .insert("invented".into(), stranger.clone());
        settings.server_access_key = Secret::new(stranger.clone());
        Ok(())
    })
    .unwrap();

    assert_eq!(
        stored.post_process_api_keys["anthropic"],
        DEFAULTS_ANTHROPIC
    );
    assert_eq!(
        stored.post_process_api_keys["groq"], "",
        "held none, holds none"
    );
    assert!(!stored.post_process_api_keys.contains_key("invented"));
    assert_eq!(stored.server_access_key.expose(), SERVER_KEY);
}

#[test]
fn a_change_that_fails_leaves_the_settings_to_the_caller() {
    let marks = WindowMarks::new();
    let (mut stored, _) = stored_and_shown(&marks);
    let refused: Result<(), String> =
        change_keeping_secrets(&mut stored, &marks, |_| Err("refused".into()));
    assert_eq!(refused, Err("refused".into()));
}

/// What is stored after a round through the window is what was stored.
#[test]
fn the_window_s_whole_settings_written_back_are_the_stored_ones() {
    let marks = WindowMarks::new();
    let (mut stored, shown) = stored_and_shown(&marks);
    let before: Value = serde_json::to_value(&stored).unwrap();

    change_keeping_secrets(&mut stored, &marks, |settings| {
        *settings = shown;
        Ok(())
    })
    .unwrap();

    assert_eq!(serde_json::to_value(&stored).unwrap(), before);
}

// ---- through `settings::update` ----------------------------------------

/// The app's settings file: it hands the window marks out.
struct WindowFile {
    file: crate::settings::testing::MemoryFile,
    marks: WindowMarks,
}

impl crate::settings::SettingsFile for WindowFile {
    fn read(&self) -> Option<Value> {
        self.file.read()
    }

    fn write(&self, value: Value) {
        self.file.write(value);
    }

    fn window_marks(&self) -> Option<&WindowMarks> {
        Some(&self.marks)
    }
}

#[test]
fn every_change_of_a_file_the_window_reads_keeps_the_keys() {
    let stored = settings_with_every_secret();
    let file = WindowFile {
        file: crate::settings::testing::MemoryFile::holding(serde_json::to_value(&stored).unwrap()),
        marks: WindowMarks::new(),
    };
    let keys = every_key(&crate::settings::load(&file));
    let shown = hidden(crate::settings::load(&file), &file.marks);

    crate::settings::update(&file, |settings| {
        *settings = shown;
        settings.selected_language = "fr".into();
        Ok(())
    })
    .unwrap();

    let after = crate::settings::load(&file);
    assert_eq!(every_key(&after), keys);
    assert_eq!(after.selected_language, "fr");
    assert!(!file
        .file
        .stored()
        .unwrap()
        .to_string()
        .contains(STORED_SECRET));
}
