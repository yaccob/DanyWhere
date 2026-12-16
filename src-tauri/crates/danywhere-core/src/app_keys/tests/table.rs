//! Settings stored while the whole app's shortcuts were profile values,
//! read on each system: every one of them, with its keys in the defaults,
//! in the profile in use, in another profile or in none, against a start,
//! hold, end or instruction shortcut on the same keys in another layer.
//! No dictation's shortcut changes what it does, and a shortcut with a free
//! combination of its own anywhere keeps one.

use super::*;
use crate::end_keys::EndKey;
use crate::profiles::Profile;
use crate::start_keys::StartKey;

const PLATFORMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];

/// The keys the whole app's shortcut and a dictation's shortcut share.
const IN_THE_WAY: &str = "ctrl+alt+shift+f8";
/// Keys of the whole app's shortcut in another layer, which nothing has.
const FREE: &str = "ctrl+alt+shift+f9";
/// The id of the dictation's shortcut in the way.
const DICTATION_KEY: &str = "key_in_the_way";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Holder {
    Defaults,
    InUse,
    Other,
    Nobody,
}

#[derive(Clone, Copy, Debug)]
enum List {
    Start,
    Hold,
    End,
    Instruction,
}

fn facts(platform: KeyPlatform) -> SystemFacts {
    SystemFacts {
        platform: Some(platform),
        selection_on_request: Some(true),
        ..SystemFacts::default()
    }
}

/// An end shortcut of the factory's as a template for another list.
fn entry(values: &ProfileValues, keys: &str) -> EndKey {
    EndKey {
        id: DICTATION_KEY.to_string(),
        name: "Im Weg".to_string(),
        shortcut: keys.to_string(),
        ..values.end_keys[0].clone()
    }
}

fn put_dictation_key(values: &mut ProfileValues, list: List) {
    match list {
        List::Start => values.start_keys.push(StartKey {
            id: DICTATION_KEY.to_string(),
            shortcut: IN_THE_WAY.to_string(),
        }),
        List::Hold => {
            let key = entry(values, IN_THE_WAY);
            values.hold_keys.push(key)
        }
        List::End => {
            let key = entry(values, IN_THE_WAY);
            values.end_keys.push(key)
        }
        List::Instruction => {
            let key = entry(values, IN_THE_WAY);
            values.instruction_keys.push(key)
        }
    }
}

/// The layer (`None`: the defaults) that holds what.
fn layer_of(holder: Holder) -> Option<&'static str> {
    match holder {
        Holder::Defaults => None,
        Holder::InUse => Some(WORK),
        Holder::Other | Holder::Nobody => Some(HOME),
    }
}

/// A store from before the whole app's shortcuts on `platform`: "Work" in
/// use, "Home" beside it; `id` without keys everywhere but where `holder`
/// says, which has [`IN_THE_WAY`]; a dictation's shortcut of `list` on
/// those keys in another layer; with `also_free`, `id` has [`FREE`] in one
/// more layer.
fn store(
    platform: KeyPlatform,
    id: &str,
    holder: Holder,
    list: List,
    also_free: bool,
) -> serde_json::Value {
    let mut s = get_default_settings_for(&facts(platform));
    profiles::ensure_profiles(&mut s);
    let mut base = profiles::default_values(&s);
    base.bindings = s.bindings.clone();
    base.bindings.get_mut(id).unwrap().current_binding = String::new();
    // The dictation's shortcut lies in a layer the whole app's doesn't.
    let dictation_in = match holder {
        Holder::Defaults | Holder::InUse | Holder::Nobody => Some(HOME),
        Holder::Other => None,
    };
    let free_in = match holder {
        Holder::Defaults | Holder::Other => Some(WORK),
        Holder::InUse | Holder::Nobody => None,
    };
    let values_of = |layer: Option<&str>| {
        let mut values = base.clone();
        if holder != Holder::Nobody && layer == layer_of(holder) {
            values.bindings.get_mut(id).unwrap().current_binding = IN_THE_WAY.to_string();
        }
        if also_free && layer == free_in {
            values.bindings.get_mut(id).unwrap().current_binding = FREE.to_string();
        }
        if layer == dictation_in {
            put_dictation_key(&mut values, list);
        }
        values
    };
    let defaults = values_of(None);
    let profile = |id: &str, name: &str| {
        let mut profile = Profile::new(id, name, values_of(Some(id)));
        crate::profile_layers::couple_equal(&mut profile, &defaults);
        profile
    };
    s.profiles = vec![profile(WORK, "Work"), profile(HOME, "Home")];
    s.active_profile_id = WORK.to_string();
    let work = s.profiles[0].values.clone();
    work.apply_to(&mut s);
    s.bindings = work.bindings.clone();
    s.default_values = Some(defaults.clone());
    let mut json = serde_json::to_value(&s).expect("serializes");
    // `apply_to`'s and `Profile::new`'s settings keep them as they are; the
    // store from before had them in every layer.
    json["default_values"]["bindings"] = serde_json::to_value(&defaults.bindings).unwrap();
    for (index, layer) in [WORK, HOME].into_iter().enumerate() {
        json["profiles"][index]["values"]["bindings"] =
            serde_json::to_value(&values_of(Some(layer)).bindings).unwrap();
    }
    json["bindings"] = serde_json::to_value(&values_of(Some(WORK)).bindings).unwrap();
    json
}

/// Every start, hold, end and instruction shortcut of a layer, by list and
/// id.
fn dictation_keys(values: &ProfileValues) -> Vec<(String, String)> {
    values
        .start_keys
        .iter()
        .map(|key| (format!("start:{}", key.id), key.shortcut.clone()))
        .chain(
            values
                .hold_keys
                .iter()
                .map(|key| (format!("hold:{}", key.id), key.shortcut.clone())),
        )
        .chain(
            values
                .end_keys
                .iter()
                .map(|key| (format!("end:{}", key.id), key.shortcut.clone())),
        )
        .chain(
            values
                .instruction_keys
                .iter()
                .map(|key| (format!("instruction:{}", key.id), key.shortcut.clone())),
        )
        .collect()
}

fn all_layers(s: &AppSettings) -> Vec<(String, ProfileValues)> {
    std::iter::once(("defaults".to_string(), profiles::default_values(s)))
        .chain(
            s.profiles
                .iter()
                .map(|profile| (profile.id.clone(), profile.values.clone())),
        )
        .collect()
}

#[test]
fn no_dictation_shortcut_changes_its_meaning_and_a_free_key_of_its_own_stays() {
    let mut cases = 0;
    let mut wrong = Vec::new();
    for platform in PLATFORMS {
        let factory = get_default_settings_for(&facts(platform)).bindings;
        for id in APP_BINDINGS {
            for holder in [
                Holder::Defaults,
                Holder::InUse,
                Holder::Other,
                Holder::Nobody,
            ] {
                for list in [List::Start, List::Hold, List::End, List::Instruction] {
                    for also_free in [false, true] {
                        if holder == Holder::Nobody && also_free {
                            continue;
                        }
                        cases += 1;
                        let case =
                            format!("{platform:?} {id} {holder:?} {list:?} free={also_free}");
                        let stored = store(platform, id, holder, list, also_free);
                        let before: AppSettings = serde_json::from_value(stored.clone()).unwrap();
                        let s = crate::settings::loaded_for(&facts(platform), stored);
                        let keys = s.bindings[id].current_binding.clone();
                        // Every dictation's shortcut is where it was.
                        let before_layers = all_layers(&before);
                        for (layer, values) in all_layers(&s) {
                            let was = before_layers
                                .iter()
                                .find(|(other, _)| *other == layer)
                                .map(|(_, values)| dictation_keys(values))
                                .unwrap();
                            for (key, shortcut) in dictation_keys(&values) {
                                if !keys.is_empty()
                                    && crate::key_sides::same_press(&keys, &shortcut)
                                {
                                    wrong.push(format!(
                                        "{case}: {id} {keys} fires {layer}'s {key} {shortcut}"
                                    ));
                                }
                            }
                            if let Some((key, _)) =
                                was.iter().find(|(key, _)| key.ends_with(DICTATION_KEY))
                            {
                                if !dictation_keys(&values)
                                    .iter()
                                    .any(|(other, shortcut)| other == key && shortcut == IN_THE_WAY)
                                {
                                    wrong.push(format!("{case}: {layer} lost {key}"));
                                }
                            }
                        }
                        let factory_keys = factory[id].current_binding.clone();
                        let expected = match (holder, also_free) {
                            (Holder::Nobody, _) => String::new(),
                            (_, true) => FREE.to_string(),
                            (_, false) => factory_keys,
                        };
                        if keys != expected {
                            wrong.push(format!("{case}: {id} has {keys:?}, expected {expected:?}"));
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 3 * APP_BINDINGS.len() * 4 * 7);
    assert!(
        wrong.is_empty(),
        "{} of {cases} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Two of them, `first` before `second` in [`APP_BINDINGS`]: the defaults
/// have `first` on [`IN_THE_WAY`], a start shortcut of "Work" in use, and
/// `second` on `first`'s factory keys, free of every dictation's shortcut.
fn store_of_two(platform: KeyPlatform, first: &str, second: &str) -> serde_json::Value {
    let mut s = get_default_settings_for(&facts(platform));
    profiles::ensure_profiles(&mut s);
    let factory = s.bindings.clone();
    let mut defaults = profiles::default_values(&s);
    defaults.bindings = s.bindings.clone();
    for id in APP_BINDINGS {
        defaults.bindings.get_mut(id).unwrap().current_binding = String::new();
    }
    defaults.bindings.get_mut(first).unwrap().current_binding = IN_THE_WAY.to_string();
    defaults.bindings.get_mut(second).unwrap().current_binding =
        factory[first].current_binding.clone();
    let mut work_values = defaults.clone();
    put_dictation_key(&mut work_values, List::Start);
    let mut work = Profile::new(WORK, "Work", work_values.clone());
    crate::profile_layers::couple_equal(&mut work, &defaults);
    s.profiles = vec![work];
    s.active_profile_id = WORK.to_string();
    work_values.apply_to(&mut s);
    s.default_values = Some(defaults.clone());
    let mut json = serde_json::to_value(&s).expect("serializes");
    json["default_values"]["bindings"] = serde_json::to_value(&defaults.bindings).unwrap();
    json["profiles"][0]["values"]["bindings"] =
        serde_json::to_value(&work_values.bindings).unwrap();
    json["bindings"] = serde_json::to_value(&work_values.bindings).unwrap();
    json
}

#[test]
fn a_fallback_to_the_factory_keys_never_takes_another_ones_own_keys() {
    let mut cases = 0;
    let mut wrong = Vec::new();
    for platform in PLATFORMS {
        let factory = get_default_settings_for(&facts(platform)).bindings;
        for (at, first) in APP_BINDINGS.iter().enumerate() {
            if factory[*first].current_binding.trim().is_empty() {
                continue;
            }
            for second in &APP_BINDINGS[at + 1..] {
                cases += 1;
                let case = format!("{platform:?} {first} then {second}");
                let s = crate::settings::loaded_for(
                    &facts(platform),
                    store_of_two(platform, first, second),
                );
                let first_factory = &factory[*first].current_binding;
                if &s.bindings[*second].current_binding != first_factory {
                    wrong.push(format!(
                        "{case}: {second} has {:?}, its own {first_factory:?} expected",
                        s.bindings[*second].current_binding
                    ));
                }
                let first_keys = &s.bindings[*first].current_binding;
                if !first_keys.is_empty() {
                    wrong.push(format!("{case}: {first} has {first_keys:?}, none expected"));
                }
                let work = &s.profiles[0].values;
                if !work
                    .start_keys
                    .iter()
                    .any(|key| key.id == DICTATION_KEY && key.shortcut == IN_THE_WAY)
                {
                    wrong.push(format!("{case}: Work lost its start shortcut"));
                }
            }
        }
    }
    assert!(cases > 20, "{cases}");
    assert!(
        wrong.is_empty(),
        "{} of {cases} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Two of them, `first` before `second` in [`APP_BINDINGS`], quarrelling
/// over keys through a profile: the defaults have `first` on
/// [`IN_THE_WAY`], a start shortcut of "Work" in use, and `second` on
/// [`FREE`]; the profile `quarrel_in` ("Work" or "Home") has `first` on
/// [`FREE`], a combination further on in `first`'s order than
/// `second`'s, which counts first.
fn store_of_a_quarrel(
    platform: KeyPlatform,
    first: &str,
    second: &str,
    quarrel_in: &str,
) -> serde_json::Value {
    let mut s = get_default_settings_for(&facts(platform));
    profiles::ensure_profiles(&mut s);
    let mut defaults = profiles::default_values(&s);
    defaults.bindings = s.bindings.clone();
    for id in APP_BINDINGS {
        defaults.bindings.get_mut(id).unwrap().current_binding = String::new();
    }
    defaults.bindings.get_mut(first).unwrap().current_binding = IN_THE_WAY.to_string();
    defaults.bindings.get_mut(second).unwrap().current_binding = FREE.to_string();
    let values_of = |id: &str| {
        let mut values = defaults.clone();
        if id == WORK {
            put_dictation_key(&mut values, List::Start);
        }
        if id == quarrel_in {
            values.bindings.get_mut(first).unwrap().current_binding = FREE.to_string();
        }
        values
    };
    let profile = |id: &str, name: &str| {
        let mut profile = Profile::new(id, name, values_of(id));
        crate::profile_layers::couple_equal(&mut profile, &defaults);
        profile
    };
    s.profiles = vec![profile(WORK, "Work"), profile(HOME, "Home")];
    s.active_profile_id = WORK.to_string();
    let work = values_of(WORK);
    work.apply_to(&mut s);
    s.default_values = Some(defaults.clone());
    let mut json = serde_json::to_value(&s).expect("serializes");
    json["default_values"]["bindings"] = serde_json::to_value(&defaults.bindings).unwrap();
    for (index, layer) in [WORK, HOME].into_iter().enumerate() {
        json["profiles"][index]["values"]["bindings"] =
            serde_json::to_value(&values_of(layer).bindings).unwrap();
    }
    json["bindings"] = serde_json::to_value(&work.bindings).unwrap();
    json
}

#[test]
fn a_key_that_counts_goes_before_another_ones_key_of_a_profile() {
    let mut cases = 0;
    let mut wrong = Vec::new();
    for platform in PLATFORMS {
        for (at, first) in APP_BINDINGS.iter().enumerate() {
            for second in &APP_BINDINGS[at + 1..] {
                for quarrel_in in [WORK, HOME] {
                    cases += 1;
                    let case = format!("{platform:?} {first} then {second}, in {quarrel_in}");
                    let s = crate::settings::loaded_for(
                        &facts(platform),
                        store_of_a_quarrel(platform, first, second, quarrel_in),
                    );
                    let second_keys = &s.bindings[*second].current_binding;
                    if second_keys != FREE {
                        wrong.push(format!(
                            "{case}: {second} has {second_keys:?}, its own {FREE:?} expected"
                        ));
                    }
                    let first_keys = &s.bindings[*first].current_binding;
                    if crate::key_sides::same_press(first_keys, FREE)
                        || crate::key_sides::same_press(first_keys, IN_THE_WAY)
                    {
                        wrong.push(format!("{case}: {first} has {first_keys:?}"));
                    }
                    let work = &s.profiles[0].values;
                    if !work
                        .start_keys
                        .iter()
                        .any(|key| key.id == DICTATION_KEY && key.shortcut == IN_THE_WAY)
                    {
                        wrong.push(format!("{case}: Work lost its start shortcut"));
                    }
                }
            }
        }
    }
    // Every pair of the whole app's shortcuts, in either profile, on each
    // platform.
    let pairs = APP_BINDINGS.len() * (APP_BINDINGS.len() - 1) / 2;
    assert_eq!(cases, PLATFORMS.len() * pairs * 2);
    assert!(
        wrong.is_empty(),
        "{} of {cases} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn an_imported_profile_without_end_shortcuts_gets_every_one_of_the_defaults() {
    // Its start, hold and end shortcuts lie on F13, which "End Without
    // Inserting" has here: every end shortcut of the defaults that is free
    // takes their place, on each system (macOS has six).
    let copy = crate::context_keys::COPY_LAST_BINDING;
    for platform in PLATFORMS {
        let (settings, result) =
            super::importing_into(get_default_settings_for(&facts(platform)), copy, |values| {
                values.start_keys.truncate(1);
                values.start_keys[0].shortcut = "f13".to_string();
                values.hold_keys.truncate(1);
                values.hold_keys[0].shortcut = "f13".to_string();
                values.end_keys.truncate(1);
                values.end_keys[0].shortcut = "f13".to_string();
            });
        let profile = result.profile.expect("imported");
        let defaults = profiles::default_values(&settings);
        assert!(!defaults.end_keys.is_empty(), "{platform:?}");
        let ids = |ends: &[EndKey]| ends.iter().map(|end| end.id.clone()).collect::<Vec<_>>();
        assert_eq!(
            ids(&profile.values.end_keys),
            ids(&defaults.end_keys),
            "{platform:?}"
        );
        assert_eq!(profile.values.end_keys, defaults.end_keys, "{platform:?}");
    }
}
