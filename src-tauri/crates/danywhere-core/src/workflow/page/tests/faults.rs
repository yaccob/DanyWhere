//! A box that can't run as it stands stops alone: whatever is wrong with it,
//! the workflow stays the one a person drew, every other box runs, every other
//! key stays registered, and the box says why (user, 2026-12-29). A change that
//! brings such a box is stored like any other.

use std::collections::BTreeSet;

use super::taking_away::{Page, LIBRARIES, SYSTEMS};
use super::*;
use crate::settings::KeyboardImplementation::{self, HandyKeys, Tauri};
use crate::settings::PostProcessMode;
use crate::workflow::registration::{library_takes, registered_now};
use crate::workflow::view::{view, WorkflowView};
use crate::workflow::{make, REST};

const START: &str = "ctrl+alt+f7";
const END: &str = "ctrl+alt+f8";
const ENDS: [&str; 4] = ["stop_recording", "recognize", "history", "insert"];
const POST_PROCESSES: [&str; 5] = [
    "stop_recording",
    "recognize",
    "post_process",
    "history",
    "insert",
];

fn adds(from: Value, on: &str, keys: &str, to: Value, does: &[&str]) -> Value {
    let steps: Vec<Value> = does.iter().map(|step| json!({ "do": step })).collect();
    json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
        "steps": steps, "like": null })
}

fn several(edits: &[Value]) -> Value {
    json!({ "op": "several", "edits": edits })
}

/// A dictation of its own: `start` begins it and `end`, drawn with its release,
/// ends it by `does`.
fn dictation(start: &str, end: &str, does: &[&str]) -> Value {
    let new = |nr: u32| json!({ "new": nr });
    several(&[
        adds(
            json!({ "circle": 0 }),
            "press",
            start,
            new(0),
            &["start_recording"],
        ),
        adds(new(0), "press", end, new(1), does),
        adds(new(1), "release", end, json!({ "circle": 0 }), &[]),
    ])
}

/// The page with a drawn dictation beside the factory's workflow.
struct Drawn {
    page: Page,
    platform: KeyPlatform,
    library: KeyboardImplementation,
}

impl Drawn {
    fn new(platform: KeyPlatform, library: KeyboardImplementation) -> Self {
        Self {
            page: Page::new(platform, library),
            platform,
            library,
        }
    }

    fn view(&self) -> WorkflowView {
        view(&self.page.settings, &Scope::Defaults, self.platform, false).unwrap()
    }

    fn id(&self, on: &str, keys: &str) -> String {
        let mut exits = self.page.reads().exits.into_iter();
        let is = |exit: &EditableExit| exit.on == on && exit.keys.as_deref() == Some(keys);
        exits.find(is).unwrap_or_else(|| panic!("{on} {keys}")).id
    }

    /// The boxes that don't run, each with what it lacks.
    fn not_running(&self) -> Vec<(String, Value)> {
        let told = self.view().not_running.into_iter();
        let mut told: Vec<(String, Value)> = told
            .map(|one| (one.id, serde_json::to_value(one.lacks).unwrap()))
            .collect();
        told.sort_by_key(|(id, _)| id.clone());
        told.dedup();
        told
    }

    /// The code of what is wrong with the box `id` itself, where it says so.
    fn fault(&self, id: &str) -> Option<String> {
        let mut told = self.not_running().into_iter();
        let (_, lacks) = told.find(|(of, _)| of == id)?;
        let lacks = lacks.as_array()?.first()?.clone();
        assert_eq!(lacks["kind"], "fault", "{id}: {lacks}");
        assert_eq!(lacks["exit"], id, "{lacks}");
        Some(lacks["code"].as_str()?.to_string())
    }

    /// Every key registered at rest, and during a recording, but those the
    /// keyboard library then turns down.
    fn registered(&self) -> [BTreeSet<String>; 2] {
        let settings = &self.page.settings;
        let values = settings.default_values.as_ref().unwrap();
        let hold_ms = settings.hold_threshold_ms;
        let kept = make(values, hold_ms, self.platform, self.library);
        [false, true].map(|recording| {
            let starting =
                crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys);
            let now = registered_now(
                starting,
                settings,
                recording,
                REST,
                self.platform,
                self.library,
                &kept,
            );
            let keys = now.into_values().map(|binding| binding.current_binding);
            keys.filter(|keys| library_takes(keys, self.library))
                .collect()
        })
    }

    /// Changes the box `id` in the file as another program would, and reads it
    /// as at the next start.
    fn in_the_file(&mut self, id: &str, change: impl Fn(&mut Value)) {
        self.in_its_boxes(|exits| {
            change(exits.iter_mut().find(|exit| exit["id"] == *id).unwrap());
        });
    }

    fn in_its_boxes(&mut self, change: impl Fn(&mut Vec<Value>)) {
        let settings = &mut self.page.settings;
        let values = settings.default_values.as_mut().unwrap();
        for stored in [values.workflow.as_mut(), settings.workflow.as_mut()] {
            change(stored.unwrap()["exits"].as_array_mut().unwrap());
        }
        self.starts_again();
    }

    /// The file read at the next start holds the same workflow, and it runs.
    fn starts_again(&mut self) {
        let of = |settings: &AppSettings| {
            let values = settings.default_values.as_ref().unwrap();
            values.workflow.clone().unwrap()
        };
        let before = of(&self.page.settings);
        let file = serde_json::to_value(&self.page.settings).unwrap();
        self.page.settings = serde_json::from_value(file).unwrap();
        stored::settle(&mut self.page.settings, self.platform, None);
        assert_eq!(of(&self.page.settings), before, "it stays in the file");
    }

    fn is_what_runs(&self, what: &str) {
        assert!(self.page.reads().runs, "{what}: the lists step in");
    }
}

fn each(check: impl Fn(Drawn, &str)) {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let name = format!("{platform:?} {library:?}");
            check(Drawn::new(platform, library), &name);
        }
    }
}

/// Changes a box in its JSON form.
type Breaks = fn(&mut Value);

/// What a file may say of a box that nobody can carry out, by the code of what
/// is wrong with it.
fn broken() -> Vec<(&'static str, Breaks)> {
    vec![
        ("unknown-step", |exit| {
            exit["steps"] = json!([{ "do": "dance" }])
        }),
        ("unknown-event", |exit| exit["on"] = json!("dance")),
        ("unreadable-key", |exit| exit["keys"] = json!("no such key")),
        ("missing-key", |exit| exit["keys"] = json!("")),
        ("unknown-step-value", |exit| {
            exit["steps"][0]["values"] = json!({ "dance": 1 })
        }),
        ("step-value-not-of-action", |exit| {
            exit["steps"][0]["prompt_id"] = json!("mail")
        }),
        ("unknown-piece-rule", |exit| {
            exit["pieces"] = json!({ "text": { "after": "dance" } })
        }),
    ]
}

#[test]
fn a_box_the_file_says_something_unknown_of_stops_alone() {
    each(|mut drawn, name| {
        drawn.page.made(dictation(START, START, &ENDS));
        let before = drawn.registered();
        let (start, end) = (drawn.id("press", START), drawn.id("release", START));
        let of_the_branch = |id: &String| {
            let page = drawn.page.reads();
            let state = page.exits.iter().find(|exit| exit.id == start).unwrap().to;
            let mut exits = page.exits.iter();
            *id == start || *id == end || exits.any(|exit| exit.id == *id && exit.from == state)
        };
        for (code, breaks) in broken() {
            let what = format!("{name}, {code}");
            let mut drawn = Drawn {
                page: Page::new(drawn.platform, drawn.library),
                ..drawn
            };
            drawn.page.made(dictation(START, START, &ENDS));
            drawn.in_the_file(&start, breaks);
            drawn.is_what_runs(&what);
            // A box on an event no picture has a sign for says it in a hint.
            match code {
                "unknown-event" => {
                    let hints = drawn.view().hints;
                    assert!(hints.iter().any(|hint| hint.code == code), "{what}");
                }
                _ => assert_eq!(drawn.fault(&start).as_deref(), Some(code), "{what}"),
            }
            let told = drawn.not_running().into_iter().map(|(id, _)| id);
            let others: Vec<String> = told.filter(|id| !of_the_branch(id)).collect();
            assert_eq!(others, Vec::<String>::new(), "{what}: only that branch");
            let mut left = before.clone();
            for keys in &mut left {
                keys.remove(START);
            }
            assert_eq!(drawn.registered(), left, "{what}: every other key stays");
        }
    });
}

/// The page refuses what nobody can read only where it is new: the box a file has
/// it at can be changed around it, and mended.
#[test]
fn a_box_with_something_unknown_can_be_changed_and_mended() {
    each(|mut drawn, name| {
        drawn.page.made(dictation(START, START, &ENDS));
        let before = drawn.registered();
        let start = drawn.id("press", START);
        drawn.in_the_file(&start, broken()[0].1);
        let does = |steps: Value| json!({ "op": "set_steps", "exit": start, "steps": steps });
        let more = json!([{ "do": "start_recording" }, { "do": "dance" }]);
        drawn.page.made(does(more));
        assert_eq!(drawn.fault(&start).as_deref(), Some("unknown-step"));
        drawn.page.made(does(json!([{ "do": "start_recording" }])));
        assert_eq!(drawn.not_running(), [], "{name}");
        assert_eq!(drawn.registered(), before, "{name}");
        let new = drawn.page.make(&does(json!([{ "do": "dance" }]))).err();
        assert_eq!(new.as_deref(), Some("breaks:unknown-step"), "{name}");
    });
}

/// Without its only end the start doesn't run either: a recording nobody can
/// end is worse than none.
#[test]
fn a_start_whose_only_end_is_broken_begins_nothing() {
    each(|mut drawn, name| {
        drawn.page.made(dictation(START, START, &ENDS));
        let page = drawn.page.reads();
        let start = drawn.id("press", START);
        let state = page.exits.iter().find(|exit| exit.id == start).unwrap().to;
        let end = page.exits.iter().find(|exit| exit.from == state).unwrap();
        for (code, breaks) in broken() {
            let mut drawn = Drawn {
                page: Page::new(drawn.platform, drawn.library),
                ..drawn
            };
            drawn.page.made(dictation(START, START, &ENDS));
            drawn.in_the_file(&end.id, breaks);
            let what = format!("{name}, {code}");
            drawn.is_what_runs(&what);
            let told = drawn.not_running();
            assert!(told.iter().any(|(id, _)| *id == start), "{what}: {told:?}");
            assert!(!drawn.registered()[0].contains(START), "{what}");
        }
    });
}

/// A box drawn beside a broken one on the same release does its work.
#[test]
fn a_release_drawn_beside_a_broken_one_lets_the_start_run() {
    each(|mut drawn, name| {
        drawn.page.made(dictation(START, START, &ENDS));
        let before = drawn.registered();
        let release = drawn.id("release", START);
        drawn.in_the_file(&release, broken()[0].1);
        assert!(!drawn.registered()[0].contains(START), "{name}");
        drawn.in_its_boxes(|exits| {
            let mut another = exits.iter().find(|exit| exit["id"] == *release).cloned();
            let another = another.as_mut().unwrap();
            another["id"] = json!("x90");
            another["steps"] = json!([]);
            exits.push(another.clone());
        });
        let told: Vec<String> = drawn.not_running().into_iter().map(|(id, _)| id).collect();
        assert_eq!(told, [release], "{name}");
        assert_eq!(drawn.registered(), before, "{name}");
    });
}

/// Which of the two is meant nobody says, so neither runs until one of them is
/// gone or on another key. The page draws no such box (`change::refused`), but a
/// file may have them, and an undo brings them back.
#[test]
fn two_boxes_on_one_key_in_one_state_stop_alone() {
    each(|mut drawn, name| {
        drawn.page.made(dictation(START, START, &ENDS));
        drawn.page.made(dictation(END, END, &ENDS));
        let before = drawn.registered();
        let (one, other) = (drawn.id("press", START), drawn.id("press", END));
        let change = json!({ "op": "change_key", "exits": [other], "keys": START });
        let refused = drawn.page.make(&change).err();
        assert_eq!(refused, Some(format!("key-in-state:{one}")), "{name}");
        drawn.in_the_file(&other, |exit| exit["keys"] = json!(START));
        drawn.is_what_runs(name);
        for id in [&one, &other] {
            assert_eq!(drawn.fault(id).as_deref(), Some("key-twice"), "{name}");
        }
        let now = drawn.registered();
        for (now, mut left) in now.into_iter().zip(before.clone()) {
            left.remove(START);
            left.remove(END);
            assert_eq!(now, left, "{name}: every other key stays");
        }
        let mended = json!({ "op": "change_key", "exits": [other], "keys": END });
        let done = drawn.page.made(mended);
        assert_eq!(drawn.not_running(), [], "{name}");
        assert_eq!(drawn.registered(), before, "{name}");
        drawn.page.made(done.undo.unwrap());
        assert_eq!(drawn.fault(&one).as_deref(), Some("key-twice"), "{name}");
    });
}

/// A press of [`START`] that stays at rest and sends that key.
fn stays_at_rest(id: &str) -> Value {
    json!({ "id": id, "from": REST, "on": "press", "keys": START, "to": REST,
        "steps": [{ "do": "send_key", "key": "pressed" }] })
}

/// A file may have a press that stays at rest beside a start on its key. The
/// one that leads somewhere is the one meant: the dictation begins, and the
/// others say why they don't run.
#[test]
fn beside_a_start_on_its_key_a_press_that_stays_at_rest_stops_alone() {
    each(|mut drawn, name| {
        drawn.page.made(dictation(START, END, &ENDS));
        let before = drawn.registered();
        let cases: [(&[&str], &[&str]); 4] = [
            (&["x90"], &[]),
            (&[], &["x90"]),
            (&["x90", "x91"], &[]),
            (&["x90"], &["x91"]),
        ];
        for (first, last) in cases {
            let what = format!("{name}, {first:?} before it, {last:?} after it");
            let mut drawn = Drawn::new(drawn.platform, drawn.library);
            drawn.page.made(dictation(START, END, &ENDS));
            drawn.in_its_boxes(|exits| {
                let there = std::mem::take(exits);
                exits.extend(first.iter().map(|id| stays_at_rest(id)));
                exits.extend(there);
                exits.extend(last.iter().map(|id| stays_at_rest(id)));
            });
            drawn.is_what_runs(&what);
            let told: Vec<String> = drawn.not_running().into_iter().map(|(id, _)| id).collect();
            assert_eq!(told, [first, last].concat(), "{what}");
            for id in &told {
                assert_eq!(drawn.fault(id).as_deref(), Some("key-twice"), "{what}");
            }
            assert_eq!(drawn.registered(), before, "{what}");
        }
    });
}

/// Of two starts on one key neither is the one meant, whatever else is on it.
#[test]
fn a_press_that_stays_at_rest_lets_no_second_start_on_its_key_run() {
    each(|mut drawn, name| {
        drawn.page.made(dictation(START, END, &ENDS));
        let start = drawn.id("press", START);
        drawn.in_its_boxes(|exits| {
            let mut second = exits.iter().find(|exit| exit["id"] == *start).cloned();
            second.as_mut().unwrap()["id"] = json!("x91");
            exits.push(stays_at_rest("x90"));
            exits.extend(second);
        });
        for id in [&start, "x90", "x91"] {
            assert_eq!(drawn.fault(id).as_deref(), Some("key-twice"), "{name}");
        }
        assert!(!drawn.registered()[0].contains(START), "{name}");
    });
}

/// Where the start doesn't run by itself, the other is alone on the key.
#[test]
fn a_press_that_stays_at_rest_runs_beside_a_start_that_doesnt() {
    each(|mut drawn, name| {
        drawn.page.made(dictation(START, END, &ENDS));
        let start = drawn.id("press", START);
        drawn.in_the_file(&start, |exit| exit["steps"] = json!([{ "do": "dance" }]));
        drawn.in_its_boxes(|exits| exits.push(stays_at_rest("x90")));
        let told = drawn.not_running().into_iter().map(|(id, _)| id);
        assert!(
            !told.collect::<Vec<_>>().contains(&"x90".to_string()),
            "{name}"
        );
        assert!(drawn.registered()[0].contains(START), "{name}");
    });
}

/// Tauri's shortcuts take no side of a modifier.
#[test]
fn a_key_the_keyboard_library_doesnt_take_is_stored_and_its_box_says_so() {
    const SIDE: &str = "ctrl_right+f9";
    for platform in SYSTEMS {
        let mut drawn = Drawn::new(platform, Tauri);
        drawn.page.made(dictation(START, START, &ENDS));
        let before = drawn.registered();
        // As a start, and as the only end of one.
        for (start, end) in [(SIDE, SIDE), (END, SIDE)] {
            let what = format!("{platform:?}: {start} to {end}");
            let done = drawn.page.make(&dictation(start, end, &ENDS));
            let done = done.unwrap_or_else(|code| panic!("{what}: {code}"));
            drawn.starts_again();
            drawn.is_what_runs(&what);
            let id = drawn.id("press", SIDE);
            assert_eq!(drawn.fault(&id).as_deref(), Some("key-not-taken"), "{what}");
            let start = drawn.id("press", start);
            let told = drawn.not_running();
            assert!(told.iter().any(|(id, _)| *id == start), "{what}: {told:?}");
            assert_eq!(drawn.registered(), before, "{what}: every other key stays");
            drawn.page.made(done.undo.unwrap());
        }
    }
}

#[test]
fn post_processing_where_the_profile_never_does_is_stored_and_its_box_says_so() {
    each(|mut drawn, name| {
        let values = drawn.page.settings.default_values.as_mut().unwrap();
        values.post_process_mode = PostProcessMode::Never;
        drawn.page.settings.post_process_mode = PostProcessMode::Never;
        stored::settle(&mut drawn.page.settings, drawn.platform, None);
        let before = drawn.registered();
        let done = drawn.page.make(&dictation(START, START, &POST_PROCESSES));
        let done = done.unwrap_or_else(|code| panic!("{name}: {code}"));
        drawn.starts_again();
        drawn.is_what_runs(name);
        let start = drawn.id("press", START);
        let page = drawn.page.reads();
        let state = page.exits.iter().find(|exit| exit.id == start).unwrap().to;
        let end = page.exits.iter().find(|exit| exit.from == state).unwrap();
        let fault = drawn.fault(&end.id);
        assert_eq!(fault.as_deref(), Some("post-process-never"), "{name}");
        assert_eq!(drawn.registered(), before, "{name}: every other key stays");
        drawn.page.made(done.undo.unwrap());
        assert_eq!(drawn.not_running(), [], "{name}");
    });
}

/// On Linux nothing is registered for a recording alone. An end nobody hears
/// there is stored; a start with no other one begins nothing.
#[test]
fn an_end_linux_never_hears_is_stored_and_begins_no_recording() {
    each(|mut drawn, name| {
        let before = drawn.registered();
        let new = |nr: u32| json!({ "new": nr });
        let rest = || json!({ "circle": 0 });
        let done = drawn.page.make(&several(&[
            adds(rest(), "press", START, new(0), &["start_recording"]),
            adds(new(0), "press", END, new(1), &[]),
            adds(new(1), "release", END, rest(), &ENDS),
        ]));
        done.unwrap_or_else(|code| panic!("{name}: {code}"));
        drawn.starts_again();
        drawn.is_what_runs(name);
        let (start, end) = (drawn.id("press", START), drawn.id("release", END));
        if drawn.platform != KeyPlatform::Linux {
            assert_eq!(drawn.not_running(), [], "{name}");
            return;
        }
        assert_eq!(drawn.fault(&end).as_deref(), Some("end-not-on-linux"));
        let told = drawn.not_running();
        assert!(told.iter().any(|(id, _)| *id == start), "{name}: {told:?}");
        assert_eq!(drawn.registered(), before, "{name}");
        // The start's own key ends it too: then all run but that end's way.
        let mut exits = drawn.page.reads().exits.into_iter();
        let state = exits.find(|exit| exit.id == start).unwrap().to;
        drawn.page.made(several(&[
            adds(json!({ "circle": state }), "press", START, new(0), &[]),
            adds(new(0), "release", START, rest(), &ENDS),
        ]));
        let told: Vec<String> = drawn.not_running().into_iter().map(|(id, _)| id).collect();
        assert!(!told.contains(&start) && told.contains(&end), "{told:?}");
        assert!(drawn.registered()[0].contains(START), "{name}");
    });
}

/// The rule every box is asked by finds nothing at what the app makes itself,
/// also once a person changed something else in it.
#[test]
fn no_box_of_the_factory_or_a_template_is_at_fault() {
    use crate::workflow::templates::Template;
    let here = crate::settings::system_platform();
    each(|drawn, name| {
        // A template takes the keys the system it runs on takes.
        let templates = match drawn.platform == here || here != KeyPlatform::Linux {
            true => &Template::ALL[..],
            false => &[],
        };
        for template in std::iter::once(None).chain(templates.iter().map(Some)) {
            let mut page = Page::new(drawn.platform, drawn.library);
            if let Some(template) = template {
                let settings = &mut page.settings;
                apply_template(settings, &Scope::Defaults, *template, drawn.platform).unwrap();
                stored::settle(settings, drawn.platform, None);
            }
            let as_made = Drawn { page, ..drawn };
            assert_eq!(as_made.not_running(), [], "{name}, {template:?}");
            let mut changed = as_made;
            changed.page.made(json!({ "op": "set_hold_ms", "ms": 700 }));
            assert!(changed.page.reads().changed);
            assert_eq!(changed.not_running(), [], "{name}, {template:?}, changed");
        }
    });
}

/// Two states both a dictation and a spoken instruction lead to, each with the
/// command that ends the recording: in one it post-processes the text, in the
/// other by the instruction. Neither ever ends what the other does, so neither is
/// in the other's way.
#[test]
fn two_ends_of_one_command_that_never_end_the_same_recording_both_run() {
    use crate::workflow::{TOGGLE, TOGGLE_POST_PROCESS};
    for platform in SYSTEMS {
        let mut drawn = Drawn::new(platform, HandyKeys);
        let settings = &mut drawn.page.settings;
        let values = settings.default_values.as_mut().unwrap();
        values.post_process_mode = PostProcessMode::WithInstructionKey;
        settings.post_process_mode = PostProcessMode::WithInstructionKey;
        stored::settle(settings, platform, None);
        let page = drawn.page.reads();
        let at_rest = |command: &str| {
            let mut exits = page.exits.iter();
            let is = |exit: &&EditableExit| exit.from == 0 && exit.keys.as_deref() == Some(command);
            exits.find(is).unwrap().id.clone()
        };
        let end_of = |command: &str| {
            let mut exits = page.exits.iter();
            let is =
                |exit: &&EditableExit| exit.end.is_some() && exit.keys.as_deref() == Some(command);
            exits.find(is).unwrap().id.clone()
        };
        let new = |nr: u32| json!({ "new": nr });
        let rest = || json!({ "circle": 0 });
        let by_command = |from: u32, command: &str, does: &[&str]| {
            let mut adds = adds(new(from), "command", command, rest(), does);
            adds["like"] = json!(end_of(command));
            adds
        };
        let mut instructed = POST_PROCESSES;
        instructed[2] = "post_process_with_instruction";
        let leads = |command: &str, to: u32| json!({ "op": "set_target", "exit": at_rest(command), "to": new(to) });
        drawn.page.made(several(&[
            leads(TOGGLE, 0),
            adds(rest(), "press", START, new(0), &["start_instruction"]),
            adds(new(0), "press", START, new(2), &ENDS),
            adds(new(2), "release", START, rest(), &[]),
            by_command(0, TOGGLE, &POST_PROCESSES),
            leads(TOGGLE_POST_PROCESS, 1),
            adds(rest(), "press", END, new(1), &["start_instruction"]),
            adds(new(1), "press", END, new(3), &ENDS),
            adds(new(3), "release", END, rest(), &[]),
            by_command(1, TOGGLE, &instructed),
            by_command(1, TOGGLE_POST_PROCESS, &POST_PROCESSES),
        ]));
        let page = drawn.page.reads();
        let to = |command: &str| {
            let mut exits = page.exits.iter();
            let is = |exit: &&EditableExit| exit.from == 0 && exit.keys.as_deref() == Some(command);
            exits.find(is).unwrap().to
        };
        let toggle_in = |state: u32| {
            let mut exits = page.exits.iter();
            let is =
                |exit: &&EditableExit| exit.from == state && exit.keys.as_deref() == Some(TOGGLE);
            exits.find(is).unwrap().id.clone()
        };
        // What is recorded where the box doesn't run, and what it lacks there.
        let stops = |id: String| -> Vec<(Value, Value)> {
            let told = drawn.view().not_running.into_iter();
            let told = told.filter(|one| one.id == id);
            told.map(|one| (json!(one.phase), json!(one.lacks)[0]["kind"].clone()))
                .collect()
        };
        let step = |phase: &str| vec![(json!(phase), json!("step"))];
        let of_the_text = stops(toggle_in(to(TOGGLE)));
        assert_eq!(of_the_text, step("instruction"), "{platform:?}");
        let of_the_instruction = stops(toggle_in(to(TOGGLE_POST_PROCESS)));
        assert_eq!(of_the_instruction, step("text"), "{platform:?}");
    }
}

/// Where a drawn workflow doesn't run as a whole, one of a newer form, the kept
/// workflow is the lists': they say whether what is typed meanwhile is held back
/// and appended, whatever the ends of the drawn one say.
#[test]
fn where_the_lists_run_they_say_what_becomes_of_what_was_typed() {
    each(|mut drawn, name| {
        drawn.page.made(dictation(START, START, &ENDS));
        let appends = |step: &Value| step["do"] == "append_typed";
        for (what, most) in [("one end", 1), ("every end", usize::MAX)] {
            drawn.in_its_boxes(|exits| {
                let steps = exits
                    .iter_mut()
                    .filter_map(|exit| exit["steps"].as_array_mut());
                let ends = steps.filter(|steps| steps.iter().any(appends));
                ends.take(most)
                    .for_each(|steps| steps.retain(|step| !appends(step)));
            });
            let mut values = drawn.page.settings.default_values.clone().unwrap();
            let hold_ms = drawn.page.settings.hold_threshold_ms;
            values.workflow.as_mut().unwrap()["format"] = json!(99);
            let kept = make(&values, hold_ms, drawn.platform, drawn.library);
            values.workflow = None;
            let alone = make(&values, hold_ms, drawn.platform, drawn.library);
            assert!(kept.runs && alone.holds_typed(), "{name}, {what}");
            assert_eq!(kept.made.workflow, alone.made.workflow, "{name}, {what}");
            assert!(kept.holds_typed(), "{name}, {what}");
            for exit in &alone.made.workflow.exits {
                let drops = [&kept, &alone].map(|one| one.drops_typed(&exit.id));
                assert_eq!(drops[0], drops[1], "{name}, {what}: {}", exit.id);
            }
        }
    });
}

/// macOS Secure Input: Tauri's shortcuts take the keys over from the library in
/// use, which has a key they don't take. The workflow stays the same one: the keys
/// they take begin and end its recordings as before.
#[test]
fn the_fallback_of_secure_input_runs_the_same_workflow() {
    use crate::workflow::KeptWorkflows;
    const ONLY_HANDY: &str = "fn+f9";
    let mut drawn = Drawn::new(KeyPlatform::Macos, HandyKeys);
    for (start, end) in [(ONLY_HANDY, END), (START, ONLY_HANDY)] {
        drawn.page.made(dictation(start, end, &ENDS));
    }
    assert_eq!(drawn.not_running(), []);
    let workflows = KeptWorkflows::new();
    let kept = |settings: &AppSettings, library| {
        workflows
            .of(settings, drawn.platform, library)
            .made
            .workflow
            .clone()
    };
    let mut settings = drawn.page.settings.clone();
    let fallback = kept(&settings, Tauri);
    assert_eq!(fallback, kept(&settings, HandyKeys));
    // With Tauri's in use those boxes can't run, and neither can the starts of
    // recordings they alone begin or end.
    settings.keyboard_implementation = Tauri;
    assert!(kept(&settings, Tauri).exits.len() + 4 <= fallback.exits.len());
}
