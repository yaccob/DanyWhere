//! What each place of a workflow needs registered
//! ([`super::super::registration::by_state`]), against what the evaluator
//! does there with every combination a person could press.

use std::collections::BTreeSet;

use super::super::evaluator::{Evaluator, Happening, Place};
use super::super::keys_at::StatePhase;
use super::super::registration::by_state::{how, How, KeysNow};
use super::super::registration::{library_takes, registered_now, At};
use super::super::*;
use crate::append_text::KeyPlatform;
use crate::key_combo::registration::has_typing_guard;
use crate::key_sides::identical_press;
use crate::settings::KeyboardImplementation::{self, HandyKeys, Tauri};

/// Every place the keys lead to in `evaluator`'s workflow, up to `most`.
fn places(evaluator: &Evaluator, most: usize) -> Vec<Place> {
    let mut found = vec![Place::rest()];
    let mut at = 0;
    while at < found.len() && found.len() < most {
        let place = found[at].clone();
        at += 1;
        for exit in evaluator.possible(&place) {
            let keys = exit.keys.clone().unwrap_or_default();
            let event = match exit.on {
                On::Press if keys == OTHER_KEY => Happening::Press("ctrl+shift+f12".into()),
                On::Press => Happening::Press(keys),
                On::Release => Happening::Release(keys),
                On::Time => Happening::Hold(keys),
                _ => Happening::Command(keys),
            };
            let next = evaluator.step(&place, &event, 0).place;
            if !found.contains(&next) {
                found.push(next);
            }
        }
    }
    found
}

/// Each of `names`, alone and with every set of modifiers added.
fn pressable(names: &[&str]) -> BTreeSet<String> {
    let mut all = BTreeSet::new();
    for name in names {
        all.insert(name.to_string());
        let main = name.rsplit('+').next().unwrap_or(name);
        for set in 0..16u8 {
            let each = ["ctrl", "alt", "shift", "super"].iter().enumerate();
            let each = each.filter(|(bit, _)| set & 1 << bit != 0);
            let mut keys: Vec<&str> = each.map(|(_, name)| *name).collect();
            keys.push(main);
            all.insert(keys.join("+"));
        }
    }
    all
}

fn made_of(which: usize, platform: KeyPlatform, library: KeyboardImplementation) -> Kept {
    let mut values = match which {
        0 => {
            let facts = crate::settings::SystemFacts {
                platform: Some(platform),
                ..Default::default()
            };
            let settings = crate::settings::get_default_settings_for(&facts);
            crate::profiles::ProfileValues::from_settings(&settings)
        }
        _ => super::users_keys::users_keys(),
    };
    values.workflow = None;
    make(&values, 300, platform, library)
}

/// In every place exactly those combinations are registered whose press does
/// something there, that a key down is, or that a key down will be on once it
/// went up; held back only where the press begins secretly.
#[test]
fn a_place_registers_what_its_presses_do_and_nothing_else() {
    let mut looked = 0;
    for which in 0..2 {
        for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
            for library in [HandyKeys, Tauri] {
                let kept = made_of(which, platform, library);
                let whole = complete::complete(&kept.made.workflow);
                let evaluator = Evaluator::of(&whole);
                let mut settings = crate::settings::get_default_settings();
                kept.values.apply_to(&mut settings);
                let presses = pressable(&evaluator.press_names());
                for place in places(&evaluator, 400) {
                    looked += 1;
                    let told = format!("workflow {which}, {platform:?}, {library:?}, {place:?}");
                    let held: Vec<String> = place.down.iter().map(|one| one.keys.clone()).collect();
                    let now = KeysNow::at(&evaluator, &place, &held, platform);
                    let is = {
                        let at = At::State(&now);
                        registered_now(Vec::new(), &settings, false, at, platform, library, &kept)
                    };
                    let hows = how(&is, Some(&now), platform, library);
                    for keys in &presses {
                        expect(
                            (&whole, &evaluator),
                            &place,
                            keys,
                            (&is, &hows),
                            (platform, library),
                            &told,
                        );
                    }
                }
            }
        }
    }
    println!("{looked} places");
}

type Is = std::collections::BTreeMap<String, crate::settings::ShortcutBinding>;
type Hows = std::collections::BTreeMap<String, How>;

fn expect(
    (whole, evaluator): (&Workflow, &Evaluator),
    place: &Place,
    keys: &str,
    (is, hows): (&Is, &Hows),
    (platform, library): (KeyPlatform, KeyboardImplementation),
    told: &str,
) {
    let there = is
        .values()
        .find(|one| identical_press(&one.current_binding, keys));
    let same = |down: &evaluator::Down| super::super::keys::same_key(&down.keys, keys);
    let mut down = place.down.iter().filter(|down| same(down));
    if let Some(down) = down.next() {
        if identical_press(&down.keys, keys) {
            assert!(there.is_some(), "{told}: {keys} is down and not registered");
        }
        return;
    }
    let answer = evaluator.step(place, &Happening::Press(keys.to_string()), 0);
    let taken = answer.taken.last();
    let taken = taken.and_then(|id| whole.exits.iter().find(|exit| exit.id == *id));
    let taken = taken.filter(|exit| exit.on == On::Press);
    let does = taken.is_some_and(|exit| exit.keys.as_deref() != Some(OTHER_KEY)) && !answer.to_app;
    // One nobody drew that a box ignores as the key with fewer modifiers stays
    // the app's in front.
    let drawn = whole.exits.iter().any(|exit| {
        let named = exit.keys.as_deref();
        exit.on == On::Press && named.is_some_and(|named| identical_press(named, keys))
    });
    let ignores = taken.is_some_and(|exit| exit.steps.is_empty() && exit.to == exit.from);
    // The instruction's key never does, for it would leave the text's field.
    let instructs = taken.is_some_and(|exit| evaluator.is_the_instruction_s(exit));
    let does = does && (drawn || instructs || !ignores);
    let from_rest = taken.is_some_and(|exit| exit.from == REST);
    let mac = (platform, library) == (KeyPlatform::Macos, HandyKeys);
    let types = from_rest && !has_typing_guard(keys);
    let system = library_takes(keys, library) && (mac || !types);
    let recording = evaluator.records(place.state) != StatePhase::Idle;
    if platform == KeyPlatform::Linux && recording {
        assert!(there.is_none() || does && system, "{told}: {keys}");
        return;
    }
    let wanted = does && system;
    assert_eq!(there.is_some(), wanted, "{told}: {keys}");
    let Some(there) = there else {
        return;
    };
    let secret = answer
        .acts
        .iter()
        .any(|act| act.step.action == Action::StartSecret);
    let held_back = matches!(hows[&there.id], How::HeldBack(_));
    assert_eq!(held_back, secret && mac, "{told}: {keys} held back");
}
