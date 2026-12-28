//! What a reset takes along with a profile's key, what a restore keeps of
//! what came since the reset, an update's install beside a reset, an
//! earlier backup that doesn't read, and no key in the log or the window.

use super::*;
use crate::log_capture;
use crate::profile_layers::{set_entry, set_value, Scope};
use crate::profiles::Profile;
use crate::transcription_coordinator::{PhaseBoard, StartsHolder};
use crate::updates::install::{AppWork, DictationGate, StartsGate};

const PROFILE: &str = "profile_1795300000001";

/// Settings with one profile, `Mails`, changed by `change` in its scope.
fn with_profile(change: impl FnOnce(&mut crate::settings::AppSettings, &Scope)) -> MemoryFile {
    let file = MemoryFile::default();
    crate::settings::update(&file, |settings| {
        let values = crate::profiles::default_values(settings);
        settings
            .profiles
            .push(Profile::new(PROFILE, "Mails", values));
        change(
            settings,
            &Scope::Profile {
                id: PROFILE.to_string(),
            },
        );
        Ok(())
    })
    .unwrap();
    file
}

fn custom_url(providers: &[crate::settings::PostProcessProvider]) -> String {
    providers
        .iter()
        .find(|provider| provider.id == "custom")
        .map(|provider| provider.base_url.clone())
        .unwrap_or_default()
}

/// The profile's key for `custom`, its address and its model.
fn custom_in(settings: &mut crate::settings::AppSettings, scope: &Scope, key: &str, url: &str) {
    set_entry(
        settings,
        scope,
        "post_process_api_keys",
        "custom",
        Value::String(key.into()),
    )
    .unwrap();
    let mut provider = settings
        .post_process_providers
        .iter()
        .find(|provider| provider.id == "custom")
        .cloned()
        .unwrap();
    provider.base_url = url.into();
    set_entry(
        settings,
        scope,
        "post_process_providers",
        "custom",
        serde_json::to_value(provider).unwrap(),
    )
    .unwrap();
    set_entry(
        settings,
        scope,
        "post_process_models",
        "custom",
        Value::String("made-up-model".into()),
    )
    .unwrap();
}

#[test]
fn a_profile_s_key_takes_its_address_and_model_along_where_the_defaults_have_none() {
    let file = with_profile(|settings, scope| {
        custom_in(
            settings,
            scope,
            "sk-made-up-custom",
            "http://llm.invalid/v1",
        )
    });
    reset_all(&file, &MemoryBackup::default(), 1, &|_| false).unwrap();
    let after = load(&file);
    let defaults = after.default_values.clone().unwrap();
    assert_eq!(
        defaults
            .post_process_api_keys
            .0
            .get("custom")
            .map(String::as_str),
        Some("sk-made-up-custom")
    );
    assert_eq!(
        custom_url(&defaults.post_process_providers),
        "http://llm.invalid/v1"
    );
    assert_eq!(
        defaults
            .post_process_models
            .get("custom")
            .map(String::as_str),
        Some("made-up-model")
    );
    // The flat values, which a dictation reads, say the same.
    assert_eq!(
        custom_url(&after.post_process_providers),
        "http://llm.invalid/v1"
    );
    assert_eq!(
        after.post_process_models.get("custom").map(String::as_str),
        Some("made-up-model")
    );
}

#[test]
fn where_the_defaults_have_a_key_of_their_own_their_address_and_the_factory_model_stay() {
    let file = with_profile(|settings, scope| {
        custom_in(
            settings,
            &Scope::Defaults,
            "sk-made-up-defaults",
            "http://defaults.invalid/v1",
        );
        custom_in(
            settings,
            scope,
            "sk-made-up-profile",
            "http://profile.invalid/v1",
        );
    });
    reset_all(&file, &MemoryBackup::default(), 1, &|_| false).unwrap();
    let defaults = load(&file).default_values.unwrap();
    assert_eq!(
        defaults
            .post_process_api_keys
            .0
            .get("custom")
            .map(String::as_str),
        Some("sk-made-up-defaults")
    );
    assert_eq!(
        custom_url(&defaults.post_process_providers),
        "http://defaults.invalid/v1"
    );
    let fresh = crate::profiles::default_values(&load(&MemoryFile::default()));
    assert_eq!(
        defaults.post_process_models.get("custom"),
        fresh.post_process_models.get("custom")
    );
}

/// A word list made after the reset.
fn new_list() -> Value {
    serde_json::json!({
        "id": "wordlist_1795400000001",
        "name": "Made after the reset",
        "words": ["Quarkwort"]
    })
}

#[test]
fn a_restore_keeps_word_lists_prompts_and_keys_made_or_changed_since_the_reset() {
    let (_, stored) = old_files().pop().unwrap();
    let file = MemoryFile::holding(stored);
    let before = now_in(&file);
    let backup = MemoryBackup::default();
    reset_all(&file, &backup, 1, &|_| false).unwrap();
    let reset_lists = load(&file).default_values.unwrap().word_lists;
    assert!(!reset_lists.is_empty(), "the file has word lists");
    let changed_id = reset_lists[0].id.clone();
    crate::settings::update(&file, |settings| {
        let mut lists = serde_json::to_value(&reset_lists).unwrap();
        lists[0]["words"] = serde_json::json!(["Geändert"]);
        lists.as_array_mut().unwrap().push(new_list());
        set_value(settings, &Scope::Defaults, "word_lists", lists).unwrap();
        let mut words = settings
            .default_values
            .as_ref()
            .unwrap()
            .custom_words
            .clone();
        words.push("Nachher".into());
        set_value(
            settings,
            &Scope::Defaults,
            "custom_words",
            serde_json::to_value(words).unwrap(),
        )
        .unwrap();
        settings
            .post_process_prompts
            .push(crate::settings::LLMPrompt {
                id: "prompt_1795400000002".into(),
                name: "Made after the reset".into(),
                prompt: "Make it short.".into(),
            });
        Ok(())
    })
    .unwrap();
    restore(&file, &backup, &|_| false).unwrap();
    let back = load(&file);
    let defaults = back.default_values.clone().unwrap();
    assert!(
        defaults
            .word_lists
            .iter()
            .any(|list| list.id == "wordlist_1795400000001"),
        "the word list made since went"
    );
    let changed = defaults
        .word_lists
        .iter()
        .find(|list| list.id == changed_id)
        .unwrap();
    assert_eq!(changed.words, vec!["Geändert".to_string()]);
    assert!(defaults.custom_words.contains(&"Nachher".to_string()));
    assert!(back
        .post_process_prompts
        .iter()
        .any(|prompt| prompt.id == "prompt_1795400000002"));
    // Everything else is as before the reset: the profiles, their keys and
    // lists among them.
    let now = now_in(&file);
    let others: Vec<String> = differences(&before, &now)
        .into_iter()
        .filter(|path| {
            ![
                "/word_lists",
                "/custom_words",
                "/default_values/word_lists",
                "/default_values/custom_words",
                "/post_process_prompts",
                "/post_process_prompt_order",
                "/default_values/post_process_prompt_order",
            ]
            .iter()
            .any(|field| path.starts_with(field))
                && !follows_defaults_in(&before, path)
                // Every order lists the new prompt, switched off.
                && !(path.starts_with("/profiles/")
                    && path.contains("/values/post_process_prompt_order/"))
        })
        .collect();
    assert_eq!(others, Vec::<String>::new());
}

#[test]
fn a_word_list_removed_since_the_reset_stays_removed_at_the_restore() {
    let (_, stored) = old_files().pop().unwrap();
    let file = MemoryFile::holding(stored);
    let backup = MemoryBackup::default();
    reset_all(&file, &backup, 1, &|_| false).unwrap();
    let lists = load(&file).default_values.unwrap().word_lists;
    let gone = lists[0].id.clone();
    crate::settings::update(&file, |settings| {
        set_value(
            settings,
            &Scope::Defaults,
            "word_lists",
            serde_json::to_value(&lists[1..]).unwrap(),
        )
        .unwrap();
        Ok(())
    })
    .unwrap();
    restore(&file, &backup, &|_| false).unwrap();
    let defaults = load(&file).default_values.unwrap();
    assert!(defaults.word_lists.iter().all(|list| list.id != gone));
}

/// Whether `path` lies in a value of a profile that follows the defaults'
/// word lists or words there (a coupled entry, or a coupled field), so
/// that the defaults' change since the reset reaches it.
pub(super) fn follows_defaults_in(settings: &Value, path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/profiles/[") else {
        return false;
    };
    let Some((index, rest)) = rest.split_once("]/values/") else {
        return false;
    };
    let field = rest.split('/').next().unwrap_or_default();
    if !["word_lists", "custom_words", "profile_words"].contains(&field) {
        return false;
    }
    let profile = &settings["profiles"][index.parse::<usize>().unwrap()];
    let own = |list: &Value| {
        list.as_array()
            .is_some_and(|list| list.iter().any(|own| own.as_str() == Some(field)))
    };
    !own(&profile["own"])
}

fn gate(board: &PhaseBoard, work: &AppWork, holder: StartsHolder) -> impl StartsGate {
    DictationGate::new(board.clone(), work.clone(), || false).held_as(holder)
}

#[test]
fn nothing_is_reset_while_an_update_installs() {
    let (_, stored) = old_files().pop().unwrap();
    let file = MemoryFile::holding(stored);
    let before = now_in(&file);
    let (board, work) = (PhaseBoard::default(), AppWork::default());
    let update = gate(&board, &work, StartsHolder::Update);
    assert!(update.hold_if_idle(), "the update's install begins");
    let reset = gate(&board, &work, StartsHolder::Reset);
    let done = reset_when_idle(
        &reset,
        &file,
        &MemoryBackup::default(),
        || 3,
        &|_| false,
        &|_| {},
    );
    assert_eq!(done, Err(ResetFailure::Busy));
    assert_eq!(differences(&before, &now_in(&file)), Vec::<String>::new());
    assert!(board.starts_held(), "the update's hold went");
    // Once the install is over, a reset goes.
    update.release();
    assert!(reset_when_idle(
        &reset,
        &file,
        &MemoryBackup::default(),
        || 3,
        &|_| false,
        &|_| {}
    )
    .is_ok());
}

#[test]
fn no_update_begins_while_a_reset_holds() {
    let (board, work) = (PhaseBoard::default(), AppWork::default());
    let reset = gate(&board, &work, StartsHolder::Reset);
    assert!(reset.hold_if_idle());
    let update = gate(&board, &work, StartsHolder::Update);
    assert!(!update.hold_if_idle(), "an update's install began");
    let replaced = gate(&board, &work, StartsHolder::Replaced);
    assert!(
        !replaced.hold_if_idle(),
        "a replaced package's restart began"
    );
    reset.release();
    assert!(update.hold_if_idle());
}

#[test]
fn an_earlier_backup_that_doesnt_read_is_set_aside_not_overwritten() {
    for (case, backup) in [
        (
            "unreadable",
            MemoryBackup::unreadable("it doesn't read as JSON (line 1)"),
        ),
        (
            "of another format",
            MemoryBackup::holding(serde_json::json!({"format": 99, "made_at_ms": 5})),
        ),
    ] {
        log_capture::start();
        let lines_before = log_capture::mine().len();
        let file = MemoryFile::holding(old_files().pop().unwrap().1);
        let done = reset_all(&file, &backup, 4_000, &|_| false).expect(case);
        assert!(!done.earlier_backup_kept, "{case}");
        assert_eq!(backup.set_aside_count(), 1, "{case}: nothing was set aside");
        assert_eq!(backup_made_at(&backup), Some(4_000), "{case}");
        let lines = log_capture::mine().split_off(lines_before);
        assert!(
            lines.iter().any(|line| line.contains("set aside")),
            "{case}: no line says so: {lines:?}"
        );
        assert!(
            lines.iter().all(|line| !line.contains("\"format\"")),
            "{case}: {lines:?}"
        );
    }
}

#[test]
fn an_earlier_backup_that_can_t_be_set_aside_resets_nothing() {
    let file = MemoryFile::holding(old_files().pop().unwrap().1);
    let before = now_in(&file);
    let backup = MemoryBackup::unreadable("cut off");
    backup.refuse_set_aside("read-only");
    let done = reset_all(&file, &backup, 1, &|_| false);
    assert!(
        matches!(done, Err(ResetFailure::BackupNotWritten(_))),
        "{done:?}"
    );
    assert_eq!(differences(&before, &now_in(&file)), Vec::<String>::new());
}

const MADE_UP_KEYS: &[&str] = &[
    "sk-made-up-defaults-7f3a",
    "sk-made-up-profile-92bc",
    "dw-made-up-server-41d0",
    "sl-made-up-sharplight-5e17",
];

fn without_keys(case: &str, text: &str) {
    for key in MADE_UP_KEYS {
        assert!(!text.contains(key), "{case} holds {key}");
    }
}

#[test]
fn no_key_reaches_the_log_or_the_window_through_a_reset_and_a_restore() {
    log_capture::start();
    let lines_before = log_capture::mine().len();
    let file = with_profile(|settings, scope| {
        set_entry(
            settings,
            &Scope::Defaults,
            "post_process_api_keys",
            "openai",
            Value::String(MADE_UP_KEYS[0].into()),
        )
        .unwrap();
        set_entry(
            settings,
            scope,
            "post_process_api_keys",
            "anthropic",
            Value::String(MADE_UP_KEYS[1].into()),
        )
        .unwrap();
        settings.server_access_key = Secret::new(MADE_UP_KEYS[2]);
        settings.sharplight_access_key = Secret::new(MADE_UP_KEYS[3]);
    });
    let backup = MemoryBackup::default();
    let marks = crate::settings::secrets::WindowMarks::new();
    let window = |file: &MemoryFile| {
        serde_json::to_string(&crate::settings::secrets::hidden(load(file), &marks)).unwrap()
    };
    let done = reset_all(&file, &backup, 1, &|_| false).unwrap();
    without_keys("the reset's answer", &format!("{done:?}"));
    without_keys("the window after the reset", &window(&file));
    without_keys(
        "the backup's date",
        &format!("{:?}", backup_made_at(&backup)),
    );
    restore(&file, &backup, &|_| false).unwrap();
    without_keys("the window after the restore", &window(&file));
    for failure in [
        ResetFailure::BackupNotWritten("the disk is full".into()),
        ResetFailure::NoBackup,
        ResetFailure::Busy,
    ] {
        without_keys("a failure", &format!("{failure} {}", failure.code()));
    }
    let lines = log_capture::mine().split_off(lines_before);
    assert!(!lines.is_empty(), "the reset logs nothing");
    without_keys("the log", &lines.join("\n"));
    // The keys themselves are still there, for the dictations.
    let back = load(&file);
    assert_eq!(back.server_access_key.expose(), MADE_UP_KEYS[2]);
}
