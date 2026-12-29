//! An end shortcut the lists have new ends every recording of a drawn
//! workflow, one a person drew with nothing but an end of its own too: in the
//! defaults and in a profile, on every system, in both forms a workflow is
//! stored in.

use super::*;
use crate::key_sides::same_press;
use crate::workflow::checks::{phases_of, Phase};
use crate::workflow::complete::testing::{switched_off, switched_on};
use crate::workflow::stored::{previous, refusal, restore};
use crate::workflow::Exit;

mod beside_a_changed_box;

const NEW: &str = "f5";
/// Starts the recording a person drew.
const DRAWN: &str = "option+f9";
/// Goes on to the instruction where the lists have such a shortcut.
const INSTRUCTS: &str = "ctrl+f3";

/// How the drawn recording ends.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ends {
    /// Pressed once more: it runs on after its key went up.
    PressedAgain,
    /// As its key goes up.
    LetGo,
}

fn steps(actions: &[&str]) -> Value {
    actions.iter().map(|step| json!({ "do": step })).collect()
}

const ENDING: [&str; 4] = ["stop_recording", "recognize", "history", "insert"];

fn adds(from: Value, on: &str, keys: &str, to: Value, does: &[&str]) -> Value {
    json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
            "steps": steps(does), "like": null })
}

/// The drawn recording, begun with `starts` and ended by a box of its own,
/// with `more` drawn at the state it runs in.
fn drawing(ends: Ends, starts: &str, more: &[(&str, &[&str])]) -> Edit {
    let new = |nr: u32| json!({ "new": nr });
    let rest = || json!({ "circle": 0 });
    let ending: &[&str] = match starts {
        "start_instruction" => &[
            "stop_recording",
            "recognize",
            "post_process_with_instruction",
            "history",
            "insert",
        ],
        _ => &ENDING,
    };
    let mut edits = vec![adds(rest(), "press", DRAWN, new(1), &[starts])];
    let runs = match ends {
        Ends::PressedAgain => {
            edits.extend([
                adds(new(1), "release", DRAWN, new(2), &[]),
                adds(new(2), "press", DRAWN, new(3), ending),
                adds(new(3), "release", DRAWN, rest(), &[]),
            ]);
            2
        }
        Ends::LetGo => {
            edits.push(adds(new(1), "release", DRAWN, rest(), ending));
            1
        }
    };
    let more = more.iter();
    edits.extend(more.map(|(keys, does)| adds(new(runs), "press", keys, rest(), does)));
    serde_json::from_value(json!({ "op": "several", "edits": edits })).unwrap()
}

fn set(rig: &mut Rig, id: &str, list: &'static str, value: Value) -> Result<(), String> {
    let before = rig.settings.clone();
    let change = |settings: &mut AppSettings| match id {
        DEFAULT_PROFILE_ID => set_default_values(settings, &[(list, value)]),
        id => set_profile_values(settings, id, &[(list, value)]),
    };
    // Turned down before anything is stored, as `settings::update` does.
    let mut made = before.clone();
    change(&mut made)?;
    match refusal(&before, &made, rig.platform) {
        Some(code) => Err(code),
        None => rig.store(|settings| {
            *settings = made;
            Ok(())
        }),
    }
}

fn add_new_end(rig: &mut Rig, id: &str) -> Result<(), String> {
    let list = with(&rig.values(id), "end_keys", json!(end("new", NEW)));
    set(rig, id, "end_keys", list)
}

fn is_end(exit: &Exit) -> bool {
    exit.steps
        .iter()
        .any(|step| step.action == Action::StopRecording)
}

/// The states of layer `id` in which a recording runs that shows and no box
/// on `keys` ends it.
fn not_ended_by(rig: &Rig, id: &str, keys: &str) -> Vec<u32> {
    let workflow = rig.runs(id).workflow;
    let phases = phases_of(&workflow);
    let mut circles: Vec<u32> = phases
        .iter()
        .filter(|(_, phase)| matches!(phase, Phase::Text | Phase::Instruction))
        .map(|(circle, _)| *circle)
        .collect();
    assert!(!circles.is_empty(), "setup: a recording");
    circles.sort_unstable();
    circles.retain(|circle| {
        let mut exits = workflow.exits_from(*circle);
        !exits.any(|exit| {
            let on_it = exit.keys.as_deref().is_some_and(|k| same_press(k, keys));
            exit.on == On::Press && on_it && is_end(exit)
        })
    });
    circles
}

/// Whether pressing `keys` ends the drawn recording, `held` while its key is
/// still down, else after it went up.
fn plays_an_end(rig: &Rig, id: &str, keys: &str, held: bool) -> bool {
    let workflow = rig.runs(id).workflow;
    let mut position = Position::rest();
    let mut events = vec![Event::Press(DRAWN), Event::Release(DRAWN)];
    if held {
        events.pop();
    }
    events.push(Event::Press(keys));
    let mut last = Vec::new();
    for (nr, event) in events.into_iter().enumerate() {
        let ran = run::step(&workflow, &position, event, nr as u64 * 50);
        last = ran.taken.iter().map(|exit| is_end(exit)).collect();
        position = ran.position;
    }
    last.contains(&true)
}

/// Each system, form and layer the drawing is changed in.
fn everywhere(check: impl Fn(&dyn Fn() -> Rig, &str, &str)) {
    for platform in SYSTEMS {
        for id in [DEFAULT_PROFILE_ID, WORK] {
            let rig = || Rig::on(platform);
            let name = format!("{platform:?}, {id}");
            switched_off(|| check(&rig, id, &format!("{name}, as it is")));
            switched_on(|| check(&rig, id, &format!("{name}, complete")));
        }
    }
}

#[test]
fn a_new_end_ends_every_recording_one_a_person_drew_too() {
    everywhere(|rig, id, name| {
        for ends in [Ends::PressedAgain, Ends::LetGo] {
            let name = format!("{name}, {ends:?}");
            let mut rig = rig();
            rig.edit(id, &drawing(ends, "start_recording", &[]))
                .unwrap();
            let before = rig.runs(id).workflow;
            // What the ends the lists had do in the drawn recording.
            assert!(!plays_an_end(&rig, id, "ctrl+f1", true), "{name}: F1");

            add_new_end(&mut rig, id).unwrap_or_else(|code| panic!("{name}: {code}"));
            rig.restart();
            assert_eq!(not_ended_by(&rig, id, NEW), Vec::<u32>::new(), "{name}");
            assert!(plays_an_end(&rig, id, NEW, true), "{name}: held");
            if ends == Ends::PressedAgain {
                assert!(plays_an_end(&rig, id, NEW, false), "{name}: let go");
            }
            // Nothing drawn is another, and nothing but the new end is there.
            let now = rig.runs(id).workflow;
            let older = crate::workflow::complete::changing::older;
            let (before, now) = (older(&before), older(&now));
            for exit in &before.exits {
                assert!(now.exits.contains(exit), "{name}: {exit:?}");
            }
            for exit in &now.exits {
                let added = !before.exits.contains(exit);
                assert!(!added || exit.keys.as_deref() == Some(NEW), "{name}");
            }
        }
    });
}

#[test]
fn a_new_end_ends_a_drawn_instruction_too() {
    everywhere(|rig, id, name| {
        let mut rig = rig();
        let more = json!([end("i", INSTRUCTS)]);
        rig.store(|settings| {
            let lists = [("hold_keys", more.clone()), ("instruction_keys", more)];
            set_default_values(settings, &lists)
        })
        .unwrap();
        rig.edit(id, &drawing(Ends::PressedAgain, "start_instruction", &[]))
            .unwrap_or_else(|code| panic!("{name}: {code}"));
        add_new_end(&mut rig, id).unwrap_or_else(|code| panic!("{name}: {code}"));
        assert_eq!(not_ended_by(&rig, id, NEW), Vec::<u32>::new(), "{name}");
        assert!(plays_an_end(&rig, id, NEW, false), "{name}");
    });
}

/// An end the person took out of one state stays away there: the change
/// brings the new one alone.
#[test]
fn an_end_taken_away_in_the_drawing_doesn_t_come_back_with_a_new_one() {
    everywhere(|rig, id, name| {
        let mut rig = rig();
        rig.edit(id, &drawing(Ends::PressedAgain, "start_recording", &[]))
            .unwrap();
        let before = not_ended_by(&rig, id, "ctrl+f1");
        assert!(!before.is_empty(), "{name}: setup");
        add_new_end(&mut rig, id).unwrap();
        assert_eq!(not_ended_by(&rig, id, "ctrl+f1"), before, "{name}");
    });
}

/// Where the new end's key has a box in the drawn state already: one that
/// ends the recording stays as it is drawn, any other turns the change down.
#[test]
fn a_box_drawn_on_the_new_end_s_key_is_never_replaced() {
    everywhere(|rig, id, name| {
        let mut ended = rig();
        let own = drawing(Ends::PressedAgain, "start_recording", &[(NEW, &ENDING)]);
        ended.edit(id, &own).unwrap();
        let its = |rig: &Rig| -> Vec<Exit> {
            let exits = rig.runs(id).workflow.exits.into_iter();
            exits
                .filter(|exit| exit.keys.as_deref() == Some(NEW) && exit.on == On::Press)
                .collect()
        };
        let before = its(&ended);
        assert_eq!(before.len(), 1, "{name}: setup");
        add_new_end(&mut ended, id).unwrap_or_else(|code| panic!("{name}: {code}"));
        assert!(its(&ended).contains(&before[0]), "{name}");
        assert_eq!(not_ended_by(&ended, id, NEW), Vec::<u32>::new(), "{name}");

        let mut discards = rig();
        let other = [(NEW, &["discard_recording"][..])];
        let own = drawing(Ends::PressedAgain, "start_recording", &other);
        discards.edit(id, &own).unwrap();
        let all = |rig: &Rig| serde_json::to_value(&rig.settings).unwrap();
        let before = all(&discards);
        assert!(add_new_end(&mut discards, id).is_err(), "{name}");
        assert!(all(&discards) == before, "{name}: something changed");
    });
}

/// "Undo" of the change and "Previous State" each bring back what was there
/// before it, the lists and the workflow.
#[test]
fn undo_and_previous_state_bring_back_what_was_before_the_new_end() {
    everywhere(|rig, id, name| {
        let drawn = || {
            let mut rig = rig();
            rig.edit(id, &drawing(Ends::PressedAgain, "start_recording", &[]))
                .unwrap();
            rig
        };
        let state = |rig: &Rig| (rig.values(id).end_keys, rig.runs(id).workflow);
        let platform = drawn().platform;

        let mut rig = drawn();
        let before = state(&rig);
        let list = with(&rig.values(id), "end_keys", json!(end("new", NEW)));
        let undo =
            crate::workflow::stored::replaced_by(&rig.settings, platform, &[id], |next| match id {
                DEFAULT_PROFILE_ID => set_default_values(next, &[("end_keys", list)]),
                id => set_profile_values(next, id, &[("end_keys", list)]),
            })
            .undo;
        add_new_end(&mut rig, id).unwrap();
        assert!(plays_an_end(&rig, id, NEW, false), "{name}: not there");
        rig.store_made(MadeBy::TakenBack, |settings| {
            crate::workflow::page::undo_template(settings, &undo)
        })
        .unwrap_or_else(|code| panic!("{name}: {code}"));
        assert!(state(&rig) == before, "{name}: undone");

        let mut rig = drawn();
        add_new_end(&mut rig, id).unwrap();
        assert!(plays_an_end(&rig, id, NEW, false), "{name}: not there");
        let kept = rig.kept.clone();
        let offered = previous(&rig.settings, Some(&kept), id, platform);
        let offered = offered.unwrap_or_else(|| panic!("{name}: nothing offered"));
        rig.store_made(MadeBy::Restored, |settings| {
            restore(settings, Some(&kept), id, &offered.id, platform)
                .map(drop)
                .map_err(|refused| refused.code)
        })
        .unwrap_or_else(|code| panic!("{name}: {code}"));
        assert!(state(&rig) == before, "{name}: previous state");
    });
}
