//! A press that does nothing and stays in its state, as the lists of keys make
//! one for each key a recording state takes and has nothing for: what a person
//! would notice were it not there. Of the factory's workflow and of each
//! template, on every system with every keyboard library: at every place the
//! keys lead to, the keys registered and what the press does, with it and
//! without it. How the whole app takes it, over time, is played in
//! `transcription_coordinator/side_by_side/ignored.rs`. What the page says of
//! each (`WorkflowView::ignored`) is held to what is noticed here.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::super::evaluator::{Evaluator, Happening, Place};
use super::super::registration::by_state::{IgnoredKey, IgnoredKeyGoes, KeptOff, KeysNow};
use super::super::registration::{library_takes, registered_now, At};
use super::super::rules::rules;
use super::super::templates::{tests::values_of, Template};
use super::super::view::{that_runs, view_by};
use super::super::*;
use super::by_state::pressable;
use crate::append_text::KeyPlatform::{self, Linux, Macos, Windows};
use crate::key_combo::registration::key_registration;
use crate::key_sides::identical_press;
use crate::profile_layers::Scope;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::KeyboardImplementation::{self, HandyKeys, Tauri};
use crate::settings::{AppSettings, SystemFacts};

/// The factory's settings on `platform` with `library`, or with `template`
/// taken over: as `stored::apply_template` does it, which checks the lists by
/// the system this build is for.
pub(crate) fn settings_of(
    template: Option<Template>,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> AppSettings {
    let facts = SystemFacts {
        platform: Some(platform),
        ..Default::default()
    };
    let mut settings = crate::settings::get_default_settings_for(&facts);
    settings.keyboard_implementation = library;
    settings.hold_threshold_ms = 300;
    settings.default_values = Some(match template {
        Some(template) => values_of(template, platform),
        None => ProfileValues::from_settings(&settings),
    });
    crate::profiles::ensure_profiles(&mut settings);
    stored::settle(&mut settings, platform, None);
    if let Some(template) = template {
        let values = settings.default_values.clone().unwrap();
        let made = from_lists(&values, 300, platform, library);
        let extra = template.extra(&made).unwrap();
        stored::edit_layer(&mut settings, DEFAULT_PROFILE_ID, &extra, platform).unwrap();
        stored::settle(&mut settings, platform, None);
    }
    settings
}

/// The presses of `workflow` that do nothing and stay.
pub(crate) fn ignored(workflow: &Workflow) -> Vec<&Exit> {
    let exits = workflow.exits.iter();
    let ignored = exits.filter(|exit| exit.on == On::Press && rules().ignores(exit));
    ignored.collect()
}

/// What the page says of each.
fn ignored_of(settings: &AppSettings, platform: KeyPlatform) -> Vec<IgnoredKey> {
    let shown = view_by(settings, &Scope::Defaults, platform, false, true);
    shown.unwrap().ignored
}

/// A workflow as it runs, and what is registered for it.
struct Side {
    kept: Kept,
    evaluator: Evaluator,
    settings: AppSettings,
}

impl Side {
    /// `kept` without the exit `left_out`.
    fn of(kept: &Kept, settings: &AppSettings, left_out: Option<&str>) -> Self {
        let mut made = kept.made.clone();
        let exits = &mut made.workflow.exits;
        exits.retain(|exit| Some(exit.id.as_str()) != left_out);
        let kept = Kept::of(made, true, kept.values.clone(), kept.made_with);
        let whole = complete::as_it_runs(&kept.made.workflow);
        let mut settings = settings.clone();
        kept.values.apply_to(&mut settings);
        Self {
            evaluator: Evaluator::of(&whole).where_they_run(kept.runnable.clone()),
            settings,
            kept,
        }
    }

    /// The combinations registered at `place`.
    fn registered(&self, place: &Place) -> Vec<String> {
        let (_, platform, library) = self.kept.made_with.unwrap();
        let held: Vec<String> = place.down.iter().map(|one| one.reported.clone()).collect();
        let now = KeysNow::at(&self.evaluator, place, &held, platform);
        let is = registered_now(
            Vec::new(),
            &self.settings,
            place.records(),
            At::State(&now),
            platform,
            library,
            &self.kept,
        );
        let is = is.into_iter().filter(|(id, one)| {
            let keys = &one.current_binding;
            key_registration(id, keys, platform, library).registers()
                && library_takes(keys, library)
        });
        is.map(|(_, one)| one.current_binding).collect()
    }

    /// Every place the keys registered on the way lead to from rest, the keys
    /// down let go of and held on, and the commands from outside.
    fn places(&self) -> Vec<Place> {
        let commands = [TOGGLE, TOGGLE_POST_PROCESS].map(str::to_string);
        let mut found = vec![Place::rest()];
        let mut at = 0;
        while let Some(place) = found.get(at).cloned() {
            at += 1;
            let mut events: Vec<Happening> = self
                .registered(&place)
                .into_iter()
                .map(Happening::Press)
                .collect();
            for down in &place.down {
                events.push(Happening::Release(down.reported.clone()));
                events.push(Happening::Hold(down.reported.clone()));
            }
            events.extend(commands.iter().cloned().map(Happening::Command));
            for event in events {
                let next = self.evaluator.step(&place, &event, 0).place;
                if !found.contains(&next) {
                    found.push(next);
                }
            }
        }
        found
    }
}

/// What a person would notice without a press that does nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Without {
    /// The key goes to the app in front, which doesn't get it otherwise.
    ToTheApp,
    /// It ends the recording: with the modifiers of a key still down it
    /// counts as another combination on its main key, which ends it.
    Ends,
}

/// What is noticed without `exit` of `with`'s workflow, at any of `places`,
/// whatever modifiers are reported with its key.
fn noticed(
    with: &Side,
    settings: &AppSettings,
    exit: &Exit,
    places: &[Place],
) -> BTreeSet<Without> {
    let less = Side::of(&with.kept, settings, Some(&exit.id));
    let presses = pressable(&[exit.keys.as_deref().unwrap()]);
    let mut noticed = BTreeSet::new();
    for place in places.iter().filter(|place| place.state == exit.from) {
        let registered = [with.registered(place), less.registered(place)];
        for keys in &presses {
            let heard = |side: usize| {
                let mut all = registered[side].iter();
                all.any(|one| identical_press(one, keys))
            };
            let press = |side: &Side| {
                let press = Happening::Press(keys.clone());
                side.evaluator.step(place, &press, 0)
            };
            // Only where this one takes the press.
            if !heard(0) || press(with).taken != [exit.id.clone()] {
                continue;
            }
            let acts = press(&less).acts;
            let mut steps = acts.iter().map(|act| &act.step.action);
            if !heard(1) {
                noticed.insert(Without::ToTheApp);
            } else if steps.any(|action| *action == Action::StopRecording) {
                noticed.insert(Without::Ends);
            } else {
                // Registered for what comes after, it does nothing either way.
                assert!(acts.is_empty(), "{keys} at {place:?}: {acts:?}");
            }
        }
    }
    noticed
}

/// None of them could go without a person noticing it: each keeps its key from
/// the app in front, which would get ⇥ in the middle of a spoken instruction,
/// and the hold key of "separate keys", pressed again while ⌃⇧ and ⇥ are still
/// down, would end the recording as ⌃Space.
#[test]
fn a_person_would_notice_each_press_that_does_nothing_if_it_were_gone() {
    use Template::{OneKeyAsSpoken, OneKeyTapPostProcesses, SeparateKeys};
    use Without::{Ends, ToTheApp};
    const HOLD: &str = "ctrl+shift+space";
    let tab = || ("tab", vec![ToTheApp]);
    let hold = |without: &[Without]| (HOLD, without.to_vec());
    for (platform, library) in [
        (Macos, HandyKeys),
        (Macos, Tauri),
        (Windows, HandyKeys),
        (Windows, Tauri),
        (Linux, HandyKeys),
        (Linux, Tauri),
    ] {
        let mut separate = vec![
            hold(&[ToTheApp]),
            hold(&[ToTheApp, Ends]),
            hold(&[ToTheApp]),
            tab(),
            hold(&[Ends]),
            tab(),
        ];
        // Elsewhere its hold key shows the recording at once, a state more.
        if (platform, library) != (Macos, HandyKeys) {
            separate.push(tab());
        }
        for (template, expected) in [
            (None, vec![tab(); 3]),
            (Some(OneKeyAsSpoken), vec![tab(); 3]),
            (Some(OneKeyTapPostProcesses), vec![tab(); 3]),
            (Some(SeparateKeys), separate),
        ] {
            let expected = match platform {
                Linux => vec![("ctrl+alt+shift+space", vec![ToTheApp])],
                _ => expected,
            };
            let settings = settings_of(template, platform, library);
            let values = settings.default_values.clone().unwrap();
            let kept = make(&values, 300, platform, library);
            let with = Side::of(&kept, &settings, None);
            let places = with.places();
            let is: Vec<(&str, Vec<Without>)> = ignored(&kept.made.workflow)
                .into_iter()
                .map(|exit| {
                    let noticed = noticed(&with, &settings, exit, &places);
                    (exit.keys.as_deref().unwrap(), noticed.into_iter().collect())
                })
                .collect();
            let name = format!("{template:?} on {platform:?} with {library:?}");
            assert_eq!(is, expected, "{name}");
            // And so says the page of each of them.
            let said: Vec<_> = ignored_of(&settings, platform)
                .into_iter()
                .map(|one| (one.keys, one.goes, one.keeps_off))
                .collect();
            let end = || KeptOff {
                keys: "ctrl+space".to_string(),
                while_down: "tab".to_string(),
            };
            let same: Vec<_> = expected
                .iter()
                .map(|(keys, without)| {
                    let end = without.contains(&Ends).then(end);
                    (keys.to_string(), IgnoredKeyGoes::Caught, end)
                })
                .collect();
            assert_eq!(said, same, "{name}");
        }
    }
}

/// Those drawn by hand, which the lists never make: a key that does nothing
/// anywhere stays with the app in front during a recording, and a state without
/// one takes it all the same; of several keys each goes its own way.
#[test]
fn the_page_says_where_each_key_goes_that_does_nothing() {
    use IgnoredKeyGoes::{Caught, CaughtHere, ToApp};
    const ACTS: &str = "ctrl+alt+f9";
    const IDLE: &str = "ctrl+alt+f6";
    const NOWHERE: &str = "ctrl+alt+f5";
    for platform in [Macos, Windows, Linux] {
        for library in [HandyKeys, Tauri] {
            let mut settings = settings_of(None, platform, library);
            let mut edit = |edit: Value| {
                let edit = serde_json::from_value(edit).unwrap();
                stored::change_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform).unwrap();
                stored::settle(&mut settings, platform, None);
                let (_, made) = that_runs(&settings, &Scope::Defaults, platform).unwrap();
                made.workflow
            };
            let add = |from: &Value, keys: &str, to: &Value, does: &str| {
                let steps = (!does.is_empty()).then(|| json!({ "do": does }));
                let steps: Vec<_> = steps.into_iter().collect();
                json!({ "op": "add_exit", "from": from, "on": "press", "keys": keys,
                    "to": to, "steps": steps, "like": null })
            };
            let (rest, new) = (json!({ "circle": 0 }), json!({ "new": 0 }));
            let to_of = |workflow: &Workflow, keys: &str| {
                let mut exits = workflow.exits_from(REST);
                let exit = exits
                    .find(|exit| exit.keys.as_deref() == Some(keys))
                    .unwrap();
                json!({ "circle": exit.to })
            };
            let idle = to_of(&edit(add(&rest, ACTS, &new, "")), ACTS);
            let recording = to_of(&edit(add(&rest, IDLE, &new, "start_recording")), IDLE);
            edit(add(&idle, NOWHERE, &idle, ""));
            edit(add(&recording, "ctrl+alt+f4", &recording, ""));
            edit(add(&recording, OTHER_KEY, &recording, ""));
            let several = edit(add(&recording, "ctrl+alt+f3", &recording, ""));
            let several = several
                .exits
                .iter()
                .find(|exit| exit.keys.as_deref() == Some("ctrl+alt+f3"));
            let keys = json!([ACTS, "ctrl+alt+f3"]);
            edit(json!({ "op": "set_keys", "exit": several.unwrap().id, "keys": keys }));
            let said = ignored_of(&settings, platform);
            let goes = |keys: &str| {
                let mut of = said.iter().filter(|one| one.keys == keys);
                let goes = of.next().map(|one| one.goes);
                assert!(of.all(|one| Some(one.goes) == goes), "{keys}: {said:?}");
                goes
            };
            let name = format!("{platform:?} with {library:?}");
            assert_eq!(goes(NOWHERE), Some(CaughtHere), "{name}");
            assert_eq!(goes("ctrl+alt+f4"), Some(ToApp), "{name}");
            assert_eq!(goes(OTHER_KEY), Some(ToApp), "{name}");
            assert_eq!(goes(ACTS), Some(Caught), "{name}");
            assert_eq!(goes("ctrl+alt+f3"), Some(ToApp), "{name}");
            // None of them is said not to work here: each does what it says.
            let view = view_by(&settings, &Scope::Defaults, platform, false, true).unwrap();
            let is_one = |id: &String| said.iter().any(|one| one.exit == *id);
            assert!(!view.unregistered.iter().any(is_one), "{name}");
            assert!(
                !view.unregistered_keys.iter().any(|one| is_one(&one.exit)),
                "{name}"
            );
            let grey = view.unreached_transitions.iter();
            let mut grey =
                grey.filter_map(|at| view.diagram.transitions[*at as usize].exit.as_ref());
            assert!(!grey.any(is_one), "{name}");
        }
    }
}
