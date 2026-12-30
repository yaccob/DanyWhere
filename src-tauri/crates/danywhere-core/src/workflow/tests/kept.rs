//! The workflows worked out at a change of the settings and kept, so that
//! a press finds them made.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::super::*;
use super::users_keys::users_keys;
use crate::append_text::KeyPlatform;
use crate::settings::{AppSettings, KeyboardImplementation, SystemFacts};

/// A new installation's settings on macOS with the user's keys as the
/// defaults' and a second profile with the factory's.
fn settings_with_the_user_s_keys() -> AppSettings {
    let facts = SystemFacts {
        platform: Some(KeyPlatform::Macos),
        ..SystemFacts::default()
    };
    let mut settings = crate::settings::get_default_settings_for(&facts);
    let factory = crate::profiles::ProfileValues::from_settings(&settings);
    let users = users_keys();
    users.apply_to(&mut settings);
    settings.profiles = vec![
        crate::profiles::Profile::new("profile_1795300000001", "Mine", users),
        crate::profiles::Profile::new("profile_1795300000002", "Factory", factory),
    ];
    settings
}

#[test]
fn what_was_worked_out_at_a_change_is_what_a_press_gets() {
    let settings = settings_with_the_user_s_keys();
    let libraries = [
        KeyboardImplementation::HandyKeys,
        KeyboardImplementation::Tauri,
    ];
    let kept = KeptWorkflows::new();
    let took = kept.work_out(&settings, KeyPlatform::Macos, &libraries);
    eprintln!(
        "worked out {} layers with {} libraries in {:.1} ms",
        settings.profiles.len() + 1,
        libraries.len(),
        took.as_secs_f64() * 1000.0
    );
    for profile in std::iter::once(None).chain(settings.profiles.iter().map(Some)) {
        let now = crate::app_profiles::with_values(&settings, profile.map(|p| &p.values));
        for library in libraries {
            let first = kept.of(&now, KeyPlatform::Macos, library);
            let again = kept.of(&now, KeyPlatform::Macos, library);
            assert!(Arc::ptr_eq(&first, &again), "{library:?}: kept once");
            assert!(first.runs, "{library:?}: runs");
        }
    }
    // Worked out again, nothing changed: nothing is made anew.
    let before = kept.of(
        &settings,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    kept.work_out(&settings, KeyPlatform::Macos, &libraries);
    let after = kept.of(
        &settings,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    assert!(Arc::ptr_eq(&before, &after));
    // A changed key is another workflow.
    let mut changed = settings.clone();
    changed.end_keys[0].shortcut = "ctrl+f9".to_string();
    let other = kept.of(
        &changed,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    assert!(!Arc::ptr_eq(&before, &other));
    // So is another hold time.
    let mut slower = settings.clone();
    slower.hold_threshold_ms += 100;
    let other = kept.of(
        &slower,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    assert!(!Arc::ptr_eq(&before, &other));
    assert_eq!(other.made.workflow.hold_ms, slower.hold_threshold_ms);
}

/// How long the user's keys take to work out, and to find kept.
#[test]
fn the_user_s_keys_are_worked_out_in_milliseconds() {
    let settings = settings_with_the_user_s_keys();
    let values = crate::profiles::ProfileValues::from_settings(&settings);
    let started = Instant::now();
    let rounds = 20;
    for _ in 0..rounds {
        make(
            &values,
            300,
            KeyPlatform::Macos,
            KeyboardImplementation::HandyKeys,
        );
    }
    let making = started.elapsed() / rounds;
    let kept = KeptWorkflows::new();
    kept.of(
        &settings,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    let started = Instant::now();
    for _ in 0..rounds {
        kept.of(
            &settings,
            KeyPlatform::Macos,
            KeyboardImplementation::HandyKeys,
        );
    }
    let finding = started.elapsed() / rounds;
    eprintln!(
        "the user's keys: made in {:.2} ms, found kept in {:.3} ms",
        making.as_secs_f64() * 1000.0,
        finding.as_secs_f64() * 1000.0
    );
    assert!(
        finding < making,
        "finding it kept is quicker than making it"
    );
}

// ---- Equal settings find what was worked out, however they were read -------

const LIBRARIES: [KeyboardImplementation; 2] = [
    KeyboardImplementation::HandyKeys,
    KeyboardImplementation::Tauri,
];

/// [`settings_with_the_user_s_keys`] with several entries in every map of
/// the profile values, in the defaults and in `profiles` profiles with the
/// user's or the factory's keys in turn, each with a model of its own.
fn settings_with_full_maps(profiles: usize) -> AppSettings {
    let mut settings = settings_with_the_user_s_keys();
    let kinds: Vec<_> = settings.profiles.iter().map(|p| p.values.clone()).collect();
    let fill = |values: &mut crate::profiles::ProfileValues, own: usize| {
        values.selected_model = format!("model-{own}");
        for n in 0..6 {
            let provider = format!("provider_{n}");
            values
                .post_process_models
                .insert(provider.clone(), format!("model {n}"));
            values
                .post_process_efforts
                .insert(provider.clone(), "low".to_string());
            values
                .post_process_api_keys
                .insert(provider, format!("key {n}"));
        }
        let shortcut = values.bindings["cancel"].clone();
        for n in 0..6 {
            values
                .bindings
                .insert(format!("another_{n}"), shortcut.clone());
        }
    };
    let mut flat = crate::profiles::ProfileValues::from_settings(&settings);
    fill(&mut flat, 0);
    flat.apply_to(&mut settings);
    settings.profiles = (1..=profiles)
        .map(|n| {
            let mut values = kinds[n % kinds.len()].clone();
            fill(&mut values, n);
            // Its workflow is its own, not the defaults'.
            values.workflow = None;
            let mut profile =
                crate::profiles::Profile::new(format!("profile_{n}"), format!("P{n}"), values);
            profile.own.insert("workflow".to_string());
            profile
        })
        .collect();
    settings
}

/// `settings` as the next read of the file gives them: the same values in
/// maps of their own, whose order is another one.
fn read_again(settings: &AppSettings) -> AppSettings {
    serde_json::from_value(serde_json::to_value(settings).unwrap()).unwrap()
}

/// The settings the keys follow with each layer of `settings` in use: the
/// defaults' flat values, then each profile.
fn every_layer(settings: &AppSettings) -> Vec<AppSettings> {
    std::iter::once(None)
        .chain(settings.profiles.iter().map(Some))
        .map(|profile| crate::app_profiles::with_values(settings, profile.map(|p| &p.values)))
        .collect()
}

/// How many workflows are made when each layer of `settings` is asked for.
fn made_at_a_press(kept: &KeptWorkflows, settings: &AppSettings) -> usize {
    every_layer(settings)
        .iter()
        .flat_map(|now| {
            LIBRARIES.map(|library| kept.find_or_make(now, KeyPlatform::Macos, library))
        })
        .filter(|(_, new)| new.is_some())
        .count()
}

#[test]
fn settings_read_again_find_the_workflows_worked_out_before() {
    let settings = settings_with_full_maps(3);
    let kept = KeptWorkflows::new();
    kept.work_out(&read_again(&settings), KeyPlatform::Macos, &LIBRARIES);
    let made: usize = (0..10)
        .map(|_| made_at_a_press(&kept, &read_again(&settings)))
        .sum();
    assert_eq!(made, 0, "made anew in 10 reads of 4 layers, 2 libraries");
}

/// The files of every version as the app reads them, twice.
#[test]
fn every_settings_file_read_twice_finds_its_workflows() {
    let mut files = 0;
    for entry in std::fs::read_dir(SETTINGS_FILES).unwrap() {
        let path = entry.unwrap().path();
        let Ok(text) = std::fs::read_to_string(path.join("settings_store.json")) else {
            continue;
        };
        files += 1;
        let stored: serde_json::Value = serde_json::from_str(&text).unwrap();
        let file = crate::settings::testing::MemoryFile::holding(stored["settings"].clone());
        let kept = KeptWorkflows::new();
        // The first load migrates; the ones after it read what it wrote.
        crate::settings::load(&file);
        kept.work_out(
            &crate::settings::load(&file),
            KeyPlatform::Macos,
            &LIBRARIES,
        );
        for _ in 0..3 {
            let made = made_at_a_press(&kept, &crate::settings::load(&file));
            assert_eq!(made, 0, "{}", path.display());
        }
    }
    assert!(files >= 9, "only {files} files");
}

const SETTINGS_FILES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../danywhere-storage/settings-files"
);

/// More profiles than fit into any fixed number of places, and many changes
/// one after the other: what the settings hold now is always there.
#[test]
fn every_profile_s_workflow_stays_kept_however_many_there_are() {
    let mut settings = settings_with_full_maps(40);
    let kept = KeptWorkflows::new();
    kept.work_out(&settings, KeyPlatform::Macos, &LIBRARIES);
    assert_eq!(made_at_a_press(&kept, &settings), 0, "41 layers");
    // One profile changed again and again never pushes another one out.
    settings.profiles.truncate(3);
    kept.work_out(&settings, KeyPlatform::Macos, &LIBRARIES);
    for change in 0..70 {
        settings.profiles[0].values.post_process_timeout_secs = 1000 + change;
        kept.work_out(&settings, KeyPlatform::Macos, &LIBRARIES);
        assert_eq!(made_at_a_press(&kept, &settings), 0, "change {change}");
    }
}

/// Many changes one after the other, every other one met by a press before
/// anybody worked it out: what the settings no longer hold goes, but for the
/// few asked for last, such as the ones from before the last change.
#[test]
fn what_the_settings_no_longer_hold_goes() {
    const MOST_OTHERS: usize = 16;
    let mut settings = settings_with_full_maps(1);
    let kept = KeptWorkflows::new();
    let mut given = Vec::new();
    for change in 0..20 {
        settings.hold_threshold_ms = 300 + change;
        if change % 2 == 0 {
            kept.of(&settings, KeyPlatform::Macos, LIBRARIES[0]);
        }
        kept.work_out(&settings, KeyPlatform::Macos, &LIBRARIES);
        for now in every_layer(&settings) {
            for library in LIBRARIES {
                given.push(Arc::downgrade(&kept.of(&now, KeyPlatform::Macos, library)));
            }
        }
    }
    let there: Vec<bool> = given.iter().map(|one| one.strong_count() > 0).collect();
    let (before, now) = there.split_at(there.len() - 4);
    assert_eq!(now, [true; 4], "of the settings now");
    assert!(before.ends_with(&[true; 4]), "from before the last change");
    let left = before.iter().filter(|there| **there).count();
    assert!(
        left <= MOST_OTHERS,
        "{left} of {} from before are still there",
        before.len()
    );
}

/// Every place in `value` that holds no list or object with entries.
fn leaves(value: &serde_json::Value, at: String, found: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) if !map.is_empty() => {
            for (name, inner) in map {
                let name = name.replace('~', "~0").replace('/', "~1");
                leaves(inner, format!("{at}/{name}"), found);
            }
        }
        serde_json::Value::Array(list) if !list.is_empty() => {
            for (n, inner) in list.iter().enumerate() {
                leaves(inner, format!("{at}/{n}"), found);
            }
        }
        _ => found.push(at),
    }
}

/// Values to try in the place of `value`; a type refuses those that aren't
/// its own.
fn others(value: &serde_json::Value) -> Vec<serde_json::Value> {
    use serde_json::json;
    let mut others = vec![
        json!(!value.as_bool().unwrap_or(false)),
        json!(value.as_u64().unwrap_or(0) + 1),
        json!(0.25),
        json!(["another"]),
        json!({ "another": "another" }),
        json!("another"),
    ];
    // The names of the choices with a fixed set of values.
    for name in [
        "always",
        "never",
        "preferred",
        "simplified",
        "traditional",
        "pop",
        "top",
        "bottom",
        "none",
        "minimal",
        "live",
        "direct",
        "ctrl_v",
        "copy_to_clipboard",
        "dont_modify",
        "wtype",
        "window",
        "app",
        "with_instruction_key",
        "low",
        "off",
        "auto",
        "anthropic",
        "responses",
    ] {
        others.push(json!(name));
    }
    others
}

/// No value may be left out of what tells two workflows apart: with any one
/// of them changed, down to a list's entry and a map's, neither the old
/// workflow nor the old values are given.
#[test]
fn any_value_changed_is_another_workflow() {
    let settings = settings_with_full_maps(1);
    let values = settings.profiles[0].values.clone();
    let mut written = serde_json::to_value(&values).unwrap();
    // The lists that are empty or not set out of the box get an entry.
    written["word_lists"] = serde_json::json!([{ "id": "l", "name": "L", "words": ["w"] }]);
    written["workflow"] = super::super::stored::stored_form(
        &make(
            &values,
            300,
            KeyPlatform::Macos,
            KeyboardImplementation::HandyKeys,
        )
        .made
        .workflow,
        "0",
        false,
    );
    let values: crate::profiles::ProfileValues = serde_json::from_value(written).unwrap();
    let written = serde_json::to_value(&values).unwrap();
    let ask = |values: &crate::profiles::ProfileValues| {
        let mut now = settings.clone();
        values.apply_to(&mut now);
        now
    };
    let kept = KeptWorkflows::new();
    let (library, platform) = (KeyboardImplementation::HandyKeys, KeyPlatform::Macos);
    kept.of(&ask(&values), platform, library);
    assert!(kept.is_kept(&ask(&values), platform, library));

    let mut places = Vec::new();
    leaves(&written, String::new(), &mut places);
    let mut changed_fields = std::collections::BTreeSet::new();
    let mut same = Vec::new();
    for place in &places {
        let before = written.pointer(place).unwrap();
        let mut changed = false;
        for other in others(before) {
            let mut fields = written.clone();
            *fields.pointer_mut(place).unwrap() = other;
            let Ok(read) = serde_json::from_value::<crate::profiles::ProfileValues>(fields) else {
                continue;
            };
            if serde_json::to_value(&read).unwrap() == written {
                continue;
            }
            assert!(
                !kept.is_kept(&ask(&read), platform, library),
                "{place} changed and the old workflow was given"
            );
            changed_fields.insert(place.split('/').nth(1).unwrap().to_string());
            changed = true;
            break;
        }
        if !changed {
            same.push(place);
        }
    }
    let all: std::collections::BTreeSet<String> =
        written.as_object().unwrap().keys().cloned().collect();
    let left: Vec<_> = all.difference(&changed_fields).collect();
    assert!(left.is_empty(), "never changed: {left:?}");
    assert!(same.is_empty(), "never changed: {same:?}");
    assert!(places.len() > 500, "only {} places", places.len());

    // An entry more or less in each list or map.
    for (name, value) in written.as_object().unwrap() {
        let mut fields = written.clone();
        match &mut fields[name.as_str()] {
            serde_json::Value::Array(list) if !list.is_empty() => {
                list.pop();
            }
            serde_json::Value::Object(map) if name != "workflow" => {
                let first = map.keys().next().unwrap().clone();
                map.remove(&first);
            }
            _ => continue,
        }
        let read = serde_json::from_value(fields).unwrap();
        assert_ne!(&serde_json::to_value(&read).unwrap()[name], value);
        assert!(!kept.is_kept(&ask(&read), platform, library), "{name}");
    }

    // The three that aren't the profile's.
    let mut slower = ask(&values);
    slower.hold_threshold_ms += 1;
    assert!(!kept.is_kept(&slower, platform, library));
    assert!(!kept.is_kept(&ask(&values), KeyPlatform::Linux, library));
    for other in [KeyboardImplementation::Tauri, KeyboardImplementation::None] {
        assert!(!kept.is_kept(&ask(&values), platform, other));
    }
}

/// A changed key, hold time or mode is what the next press gets, also
/// where nobody worked it out yet, and the old one again once it is back.
#[test]
fn a_change_holds_at_once_and_so_does_its_way_back() {
    let settings = settings_with_full_maps(1);
    let kept = KeptWorkflows::new();
    let (library, platform) = (KeyboardImplementation::HandyKeys, KeyPlatform::Macos);
    kept.work_out(&settings, platform, &LIBRARIES);
    let before = kept.of(&settings, platform, library);
    let changes: [fn(&mut AppSettings); 4] = [
        |s| s.end_keys[0].shortcut = "ctrl+f9".to_string(),
        |s| s.end_keys[0].append_text = "changed".to_string(),
        |s| s.hold_threshold_ms += 100,
        |s| s.post_process_mode = crate::settings::PostProcessMode::Never,
    ];
    for (n, change) in changes.into_iter().enumerate() {
        let mut changed = read_again(&settings);
        change(&mut changed);
        let got = kept.of(&changed, platform, library);
        let fresh = make(
            &crate::profiles::ProfileValues::from_settings(&changed),
            changed.hold_threshold_ms,
            platform,
            library,
        );
        assert_eq!(got.made.workflow, fresh.made.workflow, "change {n}");
        assert_eq!(got.values, fresh.values, "change {n}");
        assert!(!Arc::ptr_eq(&got, &before));
        let back = kept.of(&read_again(&settings), platform, library);
        assert!(Arc::ptr_eq(&back, &before), "change {n} taken back");
    }
}

/// Whether some layer still has a workflow goes by the workflow alone, also
/// where nobody worked it out yet: another value of a profile's is no other
/// one, and a change of the defaults is one for each profile that follows them.
#[test]
fn a_workflow_is_followed_as_long_as_one_layer_has_it() {
    let mut settings = settings_with_the_user_s_keys();
    settings.profiles.remove(1);
    let (library, platform) = (KeyboardImplementation::HandyKeys, KeyPlatform::Macos);
    let kept = KeptWorkflows::new();
    let before = kept.of(&settings, platform, library);
    let follows = |settings: &AppSettings| {
        KeptWorkflows::new().is_followed(settings, platform, library, &before)
            && kept.is_followed(settings, platform, library, &before)
    };
    assert!(follows(&settings));
    let change = "ctrl+alt+shift+f9";
    // The defaults' keys are others; the profile has them still.
    let mut defaults = read_again(&settings);
    defaults.end_keys[0].shortcut = change.to_string();
    assert!(follows(&defaults));
    defaults.profiles[0].values.selected_language = "fr".to_string();
    assert!(follows(&defaults), "another language");
    // The profile's, and the defaults have them.
    let mut profile = read_again(&settings);
    profile.profiles[0].values.end_keys[0].shortcut = change.to_string();
    assert!(follows(&profile));
    // Both.
    defaults.profiles[0].values.end_keys[0].shortcut = change.to_string();
    assert!(!follows(&defaults));
    // The hold time is everybody's.
    let mut slower = read_again(&settings);
    slower.hold_threshold_ms += 100;
    assert!(!follows(&slower));
}

/// A workflow made at a press says what was new, by the names of the
/// settings alone.
#[test]
fn a_workflow_made_at_a_press_says_what_was_new_without_a_key_or_a_name() {
    let settings = settings_with_full_maps(1);
    let kept = KeptWorkflows::new();
    let (library, platform) = (KeyboardImplementation::HandyKeys, KeyPlatform::Macos);
    let said = |settings: &AppSettings, library| {
        kept.find_or_make(settings, platform, library)
            .1
            .map(|new| new.to_string())
    };
    assert_eq!(
        said(&settings, library).as_deref(),
        Some("none was kept yet")
    );
    assert_eq!(said(&settings, library), None);
    let mut changed = settings.clone();
    changed.end_keys[0].shortcut = "ctrl+f9".to_string();
    changed
        .post_process_api_keys
        .insert("Secret name".into(), "secret".into());
    assert_eq!(
        said(&changed, library).as_deref(),
        Some("new against the nearest of 1 kept: end_keys, post_process_api_keys")
    );
    changed.hold_threshold_ms += 1;
    assert_eq!(
        said(&changed, library).as_deref(),
        Some("new against the nearest of 2 kept: hold time")
    );
    assert_eq!(
        said(&changed, KeyboardImplementation::Tauri).as_deref(),
        Some("new against the nearest of 3 kept: keyboard library")
    );
}

/// The median and the slowest of `times`.
fn median_and_slowest(mut times: Vec<Duration>) -> String {
    times.sort();
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;
    format!(
        "{:.2} ms (slowest {:.2})",
        ms(times[times.len() / 2]),
        ms(times[times.len() - 1])
    )
}

/// A hundred recordings over the defaults and every profile in turn, the
/// press and the release of each with the settings read anew, as the app
/// reads them: how many workflows were made at one of the 200, and how long
/// they took.
fn a_hundred_recordings(settings: &AppSettings) -> (usize, String) {
    let file =
        crate::settings::testing::MemoryFile::holding(serde_json::to_value(settings).unwrap());
    // The first read moves the workflows in.
    crate::settings::load(&file);
    let kept = KeptWorkflows::new();
    kept.work_out(
        &crate::settings::load(&file),
        KeyPlatform::Macos,
        &LIBRARIES,
    );
    let mut made = 0;
    let (mut found, mut whole) = (Vec::new(), Vec::new());
    for recording in 0..100 {
        for _edge in ["press", "release"] {
            let began = Instant::now();
            let settings = crate::settings::load(&file);
            let layer = recording % (settings.profiles.len() + 1);
            let profile = layer.checked_sub(1).map(|n| &settings.profiles[n].values);
            let now = crate::app_profiles::with_values(&settings, profile);
            let looking = Instant::now();
            let (_, new) =
                kept.find_or_make(&now, KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
            found.push(looking.elapsed());
            whole.push(began.elapsed());
            made += usize::from(new.is_some());
        }
    }
    let times = format!(
        "the workflow in {}, with the settings' read in {}",
        median_and_slowest(found),
        median_and_slowest(whole)
    );
    (made, times)
}

#[test]
fn a_hundred_recordings_over_several_profiles_make_no_workflow() {
    // The profiles have the factory's keys and the user's in turn.
    let mut factory = settings_with_full_maps(5);
    let mut large = factory.clone();
    let keys = [
        factory.profiles[0].values.clone(),
        factory.profiles[1].values.clone(),
    ];
    assert!(keys[0].hold_keys.len() < keys[1].hold_keys.len());
    for (settings, keys) in [&mut factory, &mut large].into_iter().zip(&keys) {
        keys.apply_to(settings);
        for (n, profile) in settings.profiles.iter_mut().enumerate() {
            profile.values = keys.clone();
            profile.values.selected_model = format!("model-{n}");
        }
    }
    let many = settings_with_full_maps(40);
    let runs = [
        ("the factory's keys, 5 profiles", &factory),
        ("the user's keys, 5 profiles", &large),
        ("both in turn, 40 profiles", &many),
    ]
    .map(|(name, settings)| {
        let (made, times) = a_hundred_recordings(settings);
        eprintln!("{name}: {made} of 200 made one; {times}");
        (name, made)
    });
    for (name, made) in runs {
        assert_eq!(made, 0, "{name}");
    }
}
