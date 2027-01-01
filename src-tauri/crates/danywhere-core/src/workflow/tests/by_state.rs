//! What each place of a workflow needs registered
//! ([`super::super::registration::by_state`]), against what the evaluator
//! does there with every combination a person could press.

use std::collections::BTreeSet;

use super::super::evaluator::{Evaluator, Happening, Place};
use super::super::registration::by_state::{how, How, KeysNow};
use super::super::registration::{library_takes, registered_now, At};
use super::super::rules::Recording;
use super::super::*;
use super::{ending, exit};
use crate::append_text::KeyPlatform;
use crate::key_combo::registration::has_typing_guard;
use crate::key_combo::rules::may_be_typed;
use crate::key_sides::identical_press;
use crate::settings::KeyboardImplementation::{self, HandyKeys, Tauri};

/// Every place the keys lead to in `evaluator`'s workflow, up to `most`.
pub(super) fn places(evaluator: &Evaluator, most: usize) -> Vec<Place> {
    let mut found = vec![Place::rest()];
    let mut at = 0;
    while at < found.len() && found.len() < most {
        let place = found[at].clone();
        at += 1;
        for exit in evaluator.possible(&place) {
            let keys = exit.keys.unwrap_or_default().to_string();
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
pub(super) fn pressable(names: &[&str]) -> BTreeSet<String> {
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
/// went up, and, where letting go of the keys down ends the recording, whose
/// press does something after that and is none a person types; held back only
/// where the press begins secretly. On the main key of one that is down none is
/// missing that does something once that key is up, and on Linux none of rest
/// that does something in the recording.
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
                let registered = |now: &KeysNow| {
                    let at = At::State(now);
                    registered_now(Vec::new(), &settings, false, at, platform, library, &kept)
                };
                let rests = KeysNow::at(&evaluator, &Place::rest(), &[], platform);
                let rests = registered(&rests);
                for place in places(&evaluator, 400) {
                    looked += 1;
                    let told = format!("workflow {which}, {platform:?}, {library:?}, {place:?}");
                    let held: Vec<String> = place.down.iter().map(|one| one.keys.clone()).collect();
                    let now = KeysNow::at(&evaluator, &place, &held, platform);
                    let is = registered(&now);
                    let hows = how(&is, Some(&now), platform, library);
                    for keys in &presses {
                        expect(
                            (&whole, &evaluator),
                            &place,
                            keys,
                            (&is, &hows, &rests),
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
    (is, hows, rests): (&Is, &Hows, &Is),
    (platform, library): (KeyPlatform, KeyboardImplementation),
    told: &str,
) {
    let among = |of: &Is| {
        let mut all = of.values();
        let found = all.find(|one| identical_press(&one.current_binding, keys));
        found.cloned()
    };
    let there = among(is);
    let same = |down: &evaluator::Down| super::super::keys::same_key(&down.keys, keys);
    // Whether the press does something at a place, begins secretly, and is one
    // of rest.
    let press = |place: &Place| {
        let answer = evaluator.step(place, &Happening::Press(keys.to_string()), 0);
        let taken = answer.taken.last();
        let taken = taken.and_then(|id| whole.exits.iter().find(|exit| exit.id == *id));
        let taken = taken.filter(|exit| exit.on == On::Press);
        let own = taken.is_some_and(|exit| exit.keys.as_deref() != Some(OTHER_KEY));
        let mut acts = answer.acts.iter();
        let secret = acts.any(|act| act.step.action == Action::StartSecret);
        let from_rest = taken.is_some_and(|exit| exit.from == REST);
        (own && !answer.to_app, secret, from_rest)
    };
    let recording = place.records();
    let on_linux_only_rests = platform == KeyPlatform::Linux && recording && among(rests).is_none();
    let mac = (platform, library) == (KeyPlatform::Macos, HandyKeys);
    let system = |from_rest: bool| {
        let types = from_rest && !has_typing_guard(keys);
        library_takes(keys, library) && (mac || !types)
    };
    let mut down = place.down.iter().filter(|down| same(down));
    if let Some(down) = down.next() {
        if identical_press(&down.keys, keys) {
            assert!(there.is_some(), "{told}: {keys} is down and not registered");
            return;
        }
        // Once that key is up. One the state only ignores may be missing.
        let up = evaluator.let_go(place, &down.reported);
        let (_, _, from_rest) = press(&up);
        let exit = evaluator.pressed_exit(&up, keys, |_| false);
        let acts = exit.is_some_and(|exit| !exit.steps.is_empty());
        let needed = acts && system(from_rest) && !on_linux_only_rests;
        assert!(
            there.is_some() || !needed,
            "{told}: {keys} once {down:?} is up"
        );
        return;
    }
    let last_first = place.down.iter().rev();
    let after = last_first.fold(place.clone(), |after, down| {
        let release = Happening::Release(down.reported.clone());
        evaluator.step(&after, &release, 0).place
    });
    let ends = recording && !after.records();
    let (does_here, secret, from_rest) = press(place);
    let (does_next, secret_next, next_from_rest) = match ends {
        true => press(&after),
        false => (false, false, false),
    };
    let does = does_here || does_next && !may_be_typed(keys, platform);
    let secret = secret || secret_next && (!does_here || place.recording != Recording::Secret);
    let from_rest = if does_here { from_rest } else { next_from_rest };
    let wanted = does && system(from_rest);
    if on_linux_only_rests {
        assert!(there.is_none() || wanted, "{told}: {keys}");
        return;
    }
    assert_eq!(there.is_some(), wanted, "{told}: {keys}");
    let Some(there) = there else {
        return;
    };
    let held_back = matches!(hows[&there.id], How::HeldBack(_));
    assert_eq!(held_back, secret && mac, "{told}: {keys} held back");
}

/// F7 ends a recording F8 started only once F8 is up; F9 ends it with itself
/// left down at rest.
#[test]
fn the_key_of_a_box_that_doesnt_run_here_stays_with_the_app_in_front() {
    let start = || vec![Step::of(Action::StartRecording)];
    let workflow = Workflow {
        exits: vec![
            exit("f8 starts", 0, On::Press, Some("f8"), 1, start()),
            exit("f8 up", 1, On::Release, Some("f8"), 1, Vec::new()),
            exit("f7 ends", 1, On::Press, Some("f7"), 2, ending()),
            exit("f7 up", 2, On::Release, Some("f7"), 0, Vec::new()),
            exit("f8 up later", 2, On::Release, Some("f8"), 2, Vec::new()),
            exit("f9 ends", 1, On::Press, Some("f9"), 0, ending()),
        ],
        ..Workflow::new(300)
    };
    let runnable = std::sync::Arc::new(crate::workflow::runnable::Runnable::of(&workflow));
    let evaluator = Evaluator::of(&workflow).where_they_run(runnable);
    let event = Happening::Press("f8".to_string());
    let held = evaluator.step(&Place::rest(), &event, 1).place;
    let free = evaluator.let_go(&held, "f8");
    let keys = |place: &Place| {
        let now = KeysNow::at(&evaluator, place, &[], KeyPlatform::Macos);
        let keys = now.keys().iter().filter(|key| key.exit.is_some());
        keys.map(|key| key.combo.clone()).collect::<Vec<_>>()
    };
    assert_eq!(keys(&held), Vec::<String>::new(), "while F8 is down");
    assert_eq!(keys(&free), ["f7"], "once it is up");
}
