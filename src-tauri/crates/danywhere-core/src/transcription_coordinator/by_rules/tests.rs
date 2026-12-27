//! The run by the rules beside the coordinator, on the app's whole way
//! ([`Desk`]): every short sequence of what a hand can do, on every system
//! with every keyboard library, through both.

use std::collections::BTreeMap;

use super::super::by_rules::beside::Beside;
use super::workflow_states::{edited, everywhere, exit, factory, Desk, REST_, TWO};
use super::*;
use crate::append_text::KeyPlatform;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::KeyboardImplementation;
use crate::workflow::edit::Edit;
use crate::workflow::{On, OTHER_KEY, TOGGLE};

/// One thing a hand does.
#[derive(Debug, Clone, PartialEq)]
enum Does {
    Press(String),
    Release(String),
    /// Nothing, past every hold time.
    Wait,
    Escape,
    Command(&'static str),
    /// The dictation at work is worked through.
    Worked,
}

/// What the sequences may hold beside the keys.
#[derive(Clone, Copy, Default)]
struct With {
    escape: bool,
    command: bool,
    busy: bool,
}

/// The sequences through both, and where they differ.
#[derive(Default)]
struct Compared {
    sequences: usize,
    alike: u32,
    /// By what each of the two did, the shortest sequence and how many.
    differ: BTreeMap<String, (usize, Vec<Does>)>,
}

impl Compared {
    fn total(&self) -> usize {
        self.differ.values().map(|(times, _)| times).sum()
    }

    fn told(&self) -> String {
        let mut lines: Vec<String> = Vec::new();
        for (what, (times, shortest)) in &self.differ {
            lines.push(format!("{times} x {what}\n    {shortest:?}"));
        }
        format!(
            "{} sequences, {} effects alike, {} differ\n{}",
            self.sequences,
            self.alike,
            self.total(),
            lines.join("\n")
        )
    }
}

/// Every sequence of up to `longest` things over `keys`, from where `desk` is.
fn every(desk: &Desk, keys: &[String], longest: usize, with: With, found: &mut Compared) {
    let mut done = Vec::new();
    let mut start = desk.clone();
    start.busy = with.busy;
    start.may_be_taken_off = true;
    start.reported.beside = Beside::new(true);
    go(&start, keys, longest, with, &mut done, &mut Vec::new(), found);
}

fn go(
    desk: &Desk,
    keys: &[String],
    longest: usize,
    with: With,
    done: &mut Vec<Does>,
    down: &mut Vec<String>,
    found: &mut Compared,
) {
    if !done.is_empty() {
        found.sequences += 1;
        // Whatever still waits comes to an end.
        let mut last = desk.clone();
        last.until(last.now + 5_000);
        last.command(Command::FlowStep(FlowStep::Transcribing));
        last.now += 1_000;
        last.command(Command::FlowStep(FlowStep::Transcribing));
        let beside = &last.reported.beside;
        if beside.differed > 0 {
            let what = beside.last.clone().unwrap_or_default();
            let entry = found.differ.entry(what).or_insert((0, done.clone()));
            entry.0 += 1;
            if done.len() < entry.1.len() {
                entry.1 = done.clone();
            }
            return;
        }
        found.alike = found.alike.max(beside.alike);
    }
    if done.len() == longest {
        return;
    }
    let mut next: Vec<Does> = Vec::new();
    let main = |keys: &str| keys.rsplit('+').next().unwrap_or(keys).to_string();
    if down.len() < 2 {
        let free = |key: &&String| !down.iter().any(|down| main(down) == main(key));
        next.extend(keys.iter().filter(free).cloned().map(Does::Press));
    }
    next.extend(down.iter().cloned().map(Does::Release));
    if !down.is_empty() && done.last() != Some(&Does::Wait) {
        next.push(Does::Wait);
    }
    if with.escape {
        next.push(Does::Escape);
    }
    if with.command {
        next.push(Does::Command(TOGGLE));
    }
    if desk.state.stage == Stage::Processing {
        next.push(Does::Worked);
    }
    for does in next {
        let mut desk = desk.clone();
        let before = down.clone();
        match &does {
            Does::Press(keys) => {
                desk.press(keys);
                down.push(keys.clone());
            }
            Does::Release(keys) => {
                desk.release(keys);
                down.retain(|down| down != keys);
            }
            Does::Wait => desk.until(desk.now + 400),
            Does::Escape => desk.escape(),
            Does::Command(name) => {
                desk.until(desk.now + 90);
                desk.commanded(name);
            }
            Does::Worked => {
                desk.until(desk.now + 90);
                desk.finish();
            }
        }
        done.push(does);
        go(&desk, keys, longest, with, done, down, found);
        done.pop();
        *down = before;
    }
}

/// The combinations the workflow of `desk` presses, and one it doesn't know.
fn keys_of(desk: &Desk) -> Vec<String> {
    let kept = desk.shared.app().kept();
    let mut keys: Vec<String> = Vec::new();
    for exit in &kept.made.workflow.exits {
        let Some(named) = exit.keys.as_ref().filter(|_| exit.on == On::Press) else {
            continue;
        };
        if named != OTHER_KEY && !keys.contains(named) {
            keys.push(named.clone());
        }
    }
    keys.push("ctrl+f7".to_string());
    keys
}

/// Compares every sequence on `desk`, and says what differs.
fn compare(name: &str, desk: &Desk, longest: usize, with: With) -> Compared {
    let mut found = Compared::default();
    every(desk, &keys_of(desk), longest, with, &mut found);
    println!("{name}: {}", found.told());
    found
}

fn desk_with(
    edits: Vec<Edit>,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Desk {
    let settings = factory(platform, library);
    let settings = match edits.is_empty() {
        true => settings,
        false => edited(&settings, DEFAULT_PROFILE_ID, edits, platform),
    };
    Desk::new(&settings, platform, library)
}

/// Step 1: a key that switches to a named state and back, and no dictation.
#[test]
fn a_key_that_only_switches_goes_the_same_way() {
    let mut differ = 0;
    for (platform, library, name) in everywhere_list() {
        const KEY: &str = "alt+f9";
        let edits = vec![
            exit(REST_, On::Press, KEY, TWO),
            exit(TWO, On::Press, KEY, REST_),
        ];
        let desk = desk_with(edits, platform, library);
        differ += compare(&name, &desk, 3, With::default()).total();
    }
    assert_eq!(differ, 0);
}

fn everywhere_list() -> Vec<(KeyPlatform, KeyboardImplementation, String)> {
    let all = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        all.borrow_mut().push((platform, library, name.to_string()));
    });
    all.into_inner()
}

/// Step 2 and 3: the factory's workflow.
#[test]
fn the_factory_s_workflow_goes_the_same_way() {
    let mut differ = 0;
    for (platform, library, name) in everywhere_list() {
        let desk = desk_with(Vec::new(), platform, library);
        differ += compare(&name, &desk, 3, With::default()).total();
    }
    assert_eq!(differ, 0);
}
