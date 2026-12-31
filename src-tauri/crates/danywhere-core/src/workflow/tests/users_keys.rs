//! The user's keys as a witness: the table `users_keys_model.txt` is what
//! [`from_lists`] has to make of the same keys as lists, once equal circles
//! are merged, exit by exit.
//!
//! The table began as the model of the user's keys drawn by hand on
//! 2026-12-15 (the drawings' source, kept outside the repository), and differs from it where the reviews of 2026-12-17
//! decided, and nowhere else. Without Escape and the whole app's keys
//! (⌃⇧C, ⌃⇧V, ⌃⇧L, ⌃⇧A) and without the commands from outside, as the
//! drawings left them out (`GLOBAL` of their `model.py`), the drawn model
//! has 39 circles and 194 exits, a press that does nothing counted; the
//! table has 38 circles and 236 exits. A walk through both side by side
//! from rest finds 74 places where they differ, each one of these:
//! - an instruction key is one key: the drawn model's ⌃⇥, ⇧⇥ and ⌃⇧⇥, ⇥
//!   pressed with a held key's modifiers, are ⇥ here, and the walk pairs
//!   them without a difference; the combinations the system registers for
//!   it are `registration`'s, as `instruction_keys::bindings_while_holding_on`
//!   registers them today;
//! - a held key's modifiers may go up while its main key stays (519 a), so
//!   an end or another key can go down without them: ↩ while ⌃Space is
//!   held ends with ↩'s values (44 places, 44 exits more);
//! - a held key's release ends only the combination whose main key goes
//!   up (519 a): ⌃Space released while ⌃⇥ is down past its hold time leaves
//!   the end to ⇥, as today's coordinator does (5 places), and ⇥ stays down
//!   where the drawing forgot it (6 places);
//! - during a secret recording, another of rest's keys discards it, hands
//!   the held key on and does what it does at rest, as today
//!   (`from_lists::OWN_KEY_IN_SECRET_DOES_ITS_OWN`; 15 places, 15 exits
//!   more);
//! - a start and hold shortcut released within its hold time after it went
//!   on to the instruction leaves the instruction running, as today; the
//!   drawing sends there (`from_lists::SHORT_HOLD_WITH_INSTRUCTION_SENDS`;
//!   4 places).
//!
//! Each end appends what was typed meanwhile as its last step (`append_typed`,
//! since 2026-12-30), which the drawn model doesn't know.
//!
//! An exit for the time names the key it waits for; the drawing named none,
//! since one key's time runs in each of its circles. What becomes of the
//! pieces is no step.
//!
//! A line of the table: `<from> <event> <key> -> <to>: <steps>`, the steps
//! joined by ` · `, each its action's name with the parameters it sets as
//! JSON, and after ` | ` the exit's own rule for the pieces, if any.

use serde_json::{json, Value};

use super::super::keys::normalized;
use super::super::*;
use crate::end_keys::EndKey;
use crate::profiles::ProfileValues;
use crate::settings::{KeyboardImplementation, PostProcessMode};
use crate::start_keys::StartKey;

const MODEL: &str = include_str!("users_keys_model.txt");

fn end(id: &str, shortcut: &str, append_text: &str, post_processes: bool) -> EndKey {
    EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        append_text: append_text.to_string(),
        post_processes,
        ..EndKey::default()
    }
}

/// The user's keys as lists, on macOS with handy-keys: ⌃Space starts and
/// holds; Space, ⇧Space, ↩, ⌃↩ and ⌃⇧↩ hold (their short press goes to
/// the app in front); Space, ⇧Space, ↩ and ⇧↩ end a running recording;
/// ⇥ goes on to the instruction; every key but ⌃Space held post-processes.
pub(crate) fn users_keys() -> ProfileValues {
    let mut values = ProfileValues::from_settings(&crate::settings::get_default_settings());
    values.post_process_mode = PostProcessMode::WithInstructionKey;
    values.start_keys = vec![StartKey {
        id: "start".to_string(),
        shortcut: "ctrl+space".to_string(),
    }];
    values.hold_keys = vec![
        end("hold_ctrl_space", "ctrl+space", " {Enter}", false),
        end("hold_space", "space", " {Enter}", true),
        end("hold_shift_space", "shift+space", " {Shift+Enter}", true),
        end("hold_return", "return", "\\n\\n", true),
        end("hold_ctrl_return", "ctrl+return", "{Enter}", true),
        end(
            "hold_ctrl_shift_return",
            "ctrl+shift+return",
            "{Shift+Enter}",
            true,
        ),
    ];
    values.end_keys = vec![
        end("space", "space", " ", true),
        end("shift_space", "shift+space", "", true),
        end("return", "return", "{Enter}", true),
        end("shift_return", "shift+return", "{Shift+Enter}", true),
    ];
    values.instruction_keys = vec![end("tab", "tab", " ", false)];
    values
}

/// The user's keys' workflow, without the commands from outside.
fn made() -> Workflow {
    let mut made = from_lists(
        &users_keys(),
        300,
        crate::append_text::KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    )
    .workflow;
    made.exits.retain(|exit| exit.on != On::Command);
    made.merged()
}

/// A step as the table writes it.
fn step_text(step: &Step) -> String {
    let mut value = serde_json::to_value(step).unwrap();
    let object = value.as_object_mut().unwrap();
    object.remove("do");
    if let Some(Value::String(key)) = object.get_mut("key") {
        if step.action == Action::PassKey && key != OTHER_KEY {
            *key = normalized(key);
        }
    }
    if object.is_empty() {
        step.action.name().to_string()
    } else {
        format!("{}{value}", step.action.name())
    }
}

/// A step the table wrote.
fn step_of(text: &str) -> Step {
    let (name, params) = match text.find('{') {
        Some(at) => (&text[..at], serde_json::from_str(&text[at..]).unwrap()),
        None => (text, json!({})),
    };
    let mut value = params;
    value["do"] = json!(name);
    serde_json::from_value(value).unwrap()
}

/// A merged workflow as the table's lines.
fn lines(workflow: &Workflow) -> Vec<String> {
    workflow
        .exits
        .iter()
        .map(|exit| {
            let steps: Vec<String> = exit.steps.iter().map(step_text).collect();
            let pieces = exit
                .pieces
                .as_ref()
                .map(|pieces| format!(" | {}", serde_json::to_string(pieces).unwrap()))
                .unwrap_or_default();
            let steps = if steps.is_empty() {
                String::new()
            } else {
                format!(" {}", steps.join(" · "))
            };
            format!(
                "{} {} {} -> {}:{steps}{pieces}",
                exit.from,
                exit.on.name(),
                exit.keys.as_deref().map(normalized).unwrap_or_default(),
                exit.to,
            )
        })
        .collect()
}

/// The table as a workflow.
fn the_model() -> Workflow {
    let mut workflow = Workflow::new(300);
    for (index, line) in MODEL.lines().filter(|line| !line.is_empty()).enumerate() {
        let (head, rest) = line.split_once(" -> ").unwrap();
        let mut head = head.split(' ');
        let (from, on, keys) = (
            head.next().unwrap().parse().unwrap(),
            On::from(head.next().unwrap().to_string()),
            head.next().unwrap().to_string(),
        );
        let (to, rest) = rest.split_once(':').unwrap();
        let rest = rest.trim_start();
        let (steps, pieces) = match rest.split_once(" | ") {
            Some((steps, pieces)) => (steps, Some(serde_json::from_str(pieces).unwrap())),
            None => (rest, None),
        };
        workflow.exits.push(Exit {
            id: format!("x{}", index + 1),
            from,
            on,
            keys: Some(keys),
            more_keys: Vec::new(),
            ms: None,
            to: to.parse().unwrap(),
            steps: steps
                .split(" · ")
                .filter(|step| !step.is_empty())
                .map(step_of)
                .collect(),
            pieces,
            extra: Default::default(),
        });
    }
    workflow
}

#[test]
fn from_lists_makes_the_user_s_model_of_his_keys() {
    let (theirs, ours) = (lines(&the_model()), lines(&made()));
    let missing: Vec<&String> = theirs.iter().filter(|line| !ours.contains(line)).collect();
    let more: Vec<&String> = ours.iter().filter(|line| !theirs.contains(line)).collect();
    assert!(
        missing.is_empty() && more.is_empty(),
        "only in the model:\n{}\nonly made from the lists:\n{}",
        missing
            .iter()
            .map(|l| l.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        more.iter()
            .map(|l| l.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_eq!(theirs, ours);
}

#[test]
fn the_model_reads_back_as_written_and_merges_into_itself() {
    let model = the_model();
    let text: Vec<&str> = MODEL.lines().filter(|line| !line.is_empty()).collect();
    assert_eq!(lines(&model), text);
    assert_eq!(lines(&model.merged()), text);
}

#[test]
fn the_user_s_keys_and_the_model_pass_every_check() {
    super::passing(&users_keys(), super::on_macos(), "the user's keys");
    assert_eq!(check(&the_model(), &super::on_macos()), vec![]);
}

/// Every circle of the table that some run reaches: a breadth-first walk
/// over all positions `run::step` can come to from rest, by every press and
/// release of the table's keys (and one other) after every gap that matters
/// (none, short of the hold time, at it, past it), until nothing new turns
/// up. A position is its circle and each held key's age, its name and
/// whether its hold time passed.
/// Events in a run the walk follows.
const DEPTH: u32 = 6;

fn reached_circles(workflow: &Workflow) -> std::collections::BTreeSet<u32> {
    use super::super::run::{step, Event, Position};
    use std::collections::{BTreeSet, VecDeque};

    let mut keys: Vec<String> = workflow
        .exits
        .iter()
        .filter_map(|exit| exit.keys.clone())
        .collect();
    keys.push("other".to_string());
    keys.sort();
    keys.dedup();
    let hold = workflow.hold_ms;
    let gaps = [0, hold - 1, hold, hold + 1];
    let key_of = |position: &Position, now: u64| {
        (
            position.circle,
            position
                .held
                .iter()
                .map(|held| {
                    (
                        held.keys.clone(),
                        held.named.clone(),
                        held.passed,
                        if held.passed { 0 } else { now - held.since_ms },
                    )
                })
                .collect::<Vec<_>>(),
        )
    };
    let mut seen = BTreeSet::new();
    let mut circles = BTreeSet::new();
    let mut queue = VecDeque::new();
    let start = Position::rest();
    seen.insert(key_of(&start, 0));
    queue.push_back((start, 0u64, 0u32));
    while let Some((position, now, depth)) = queue.pop_front() {
        if depth == DEPTH {
            continue;
        }
        circles.insert(position.circle);
        for gap in gaps {
            let at = now + gap;
            let mut events = vec![Event::Tick];
            for key in &keys {
                events.push(Event::Press(key));
                events.push(Event::Release(key));
            }
            for event in events {
                let ran = step(workflow, &position, event, at);
                circles.insert(ran.position.circle);
                for taken in &ran.taken {
                    circles.insert(taken.to);
                }
                if seen.insert(key_of(&ran.position, at)) {
                    queue.push_back((ran.position, at, depth + 1));
                }
            }
        }
    }
    circles
}

#[test]
fn every_circle_of_the_table_is_reached_by_some_run() {
    let workflow = the_model();
    let reached = reached_circles(&workflow);
    let mut all: Vec<u32> = workflow.exits.iter().map(|exit| exit.from).collect();
    all.sort_unstable();
    all.dedup();
    let never: Vec<u32> = all
        .into_iter()
        .filter(|circle| !reached.contains(circle))
        .collect();
    assert_eq!(never, Vec::<u32>::new(), "circles no run reaches");
}
