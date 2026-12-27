//! The coordinator and the run by the rules on the app's whole way
//! ([`Desk`]): every short sequence of what a hand can do, on every system
//! with every keyboard library, twice: with the run by the rules reckoning
//! beside the coordinator, and with each of the two deciding at a desk of its
//! own, held against each other by what is carried out, what reaches the app
//! in front and the circle the workflow is in.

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

/// The same keyboard at two desks.
#[derive(Clone)]
struct Both {
    /// The coordinator decides, the rules reckon along.
    old: Desk,
    /// The rules decide.
    new: Desk,
}

impl Both {
    fn at(desk: &Desk, with: With) -> Self {
        let mut old = desk.clone();
        old.busy = with.busy;
        old.may_be_taken_off = true;
        old.reported.beside = Beside::new(true);
        let new = old.clone().by_rules();
        Self { old, new }
    }

    fn each(&mut self, does: impl Fn(&mut Desk)) {
        does(&mut self.old);
        does(&mut self.new);
    }

    /// How the two went apart, once whatever waits came to its end.
    fn differ(&self) -> Option<String> {
        let mut last = self.clone();
        last.each(|desk| desk.until(desk.now + 5_000));
        let mut old = last.old;
        old.command(Command::FlowStep(FlowStep::Transcribing));
        old.now += 1_000;
        old.command(Command::FlowStep(FlowStep::Transcribing));
        let beside = &old.reported.beside;
        if beside.differed > 0 {
            return beside.last.clone().map(|last| format!("beside: {last}"));
        }
        let mut new = last.new;
        assert_eq!(new.control.as_ref().unwrap().rules.torn, 0);
        let (circles, did) = ((old.circle(), new.circle()), (old.did(), new.did()));
        if did.0 != did.1 {
            return Some(format!("did: the coordinator {:?}, the rules {:?}", did.0, did.1));
        }
        let reached = (old.reached(), new.reached());
        if reached.0 != reached.1 {
            return Some(format!(
                "reached the app: the coordinator {:?}, the rules {:?}",
                reached.0, reached.1
            ));
        }
        (circles.0 != circles.1).then(|| format!("circles {circles:?}"))
    }
}

/// Every sequence of up to `longest` things over `keys`, from where `desk` is.
fn every(desk: &Desk, keys: &[String], longest: usize, with: With, found: &mut Compared) {
    let start = Both::at(desk, with);
    let mut done = Vec::new();
    go(&start, keys, longest, with, &mut done, &mut Vec::new(), found);
}

fn go(
    desk: &Both,
    keys: &[String],
    longest: usize,
    with: With,
    done: &mut Vec<Does>,
    down: &mut Vec<String>,
    found: &mut Compared,
) {
    if !done.is_empty() {
        found.sequences += 1;
        if let Some(what) = desk.differ() {
            let entry = found.differ.entry(what).or_insert((0, done.clone()));
            entry.0 += 1;
            if done.len() < entry.1.len() {
                entry.1 = done.clone();
            }
            return;
        }
        found.alike = found.alike.max(desk.old.reported.beside.alike);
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
    if matches!(desk.old.phase(), DictationPhase::Processing { .. }) {
        next.push(Does::Worked);
    }
    for does in next {
        let mut desk = desk.clone();
        let before = down.clone();
        match &does {
            Does::Press(keys) => {
                desk.each(|desk| desk.press(keys));
                down.push(keys.clone());
            }
            Does::Release(keys) => {
                desk.each(|desk| desk.release(keys));
                down.retain(|down| down != keys);
            }
            Does::Wait => desk.each(|desk| desk.until(desk.now + 400)),
            Does::Escape => desk.each(Desk::escape),
            Does::Command(name) => desk.each(|desk| {
                desk.until(desk.now + 90);
                desk.commanded(name);
            }),
            Does::Worked => desk.each(|desk| {
                desk.until(desk.now + 90);
                desk.finish();
            }),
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
