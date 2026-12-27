//! The coordinator and the run by the rules on the app's whole way
//! ([`Desk`]): every short sequence of what a hand can do, on every system
//! with every keyboard library, twice: with the run by the rules reckoning
//! beside the coordinator, and with each of the two deciding at a desk of its
//! own, held against each other by what is carried out, what reaches the app
//! in front and the circle the workflow is in.

use std::collections::BTreeMap;

use super::super::by_rules::beside::Beside;
use super::workflow_states::{
    doing, edited, ending, everywhere, exit, exits, factory, known, staying, Desk, REST_, THREE,
    TWO, WORK,
};
use super::*;
use crate::append_text::KeyPlatform;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::AppSettings;
use crate::workflow::edit::Edit;
use crate::workflow::{stored, Action, Exit, On, OTHER_KEY, REST, TOGGLE};

/// One thing a hand does.
#[derive(Debug, Clone, PartialEq)]
enum Does {
    Press(String),
    Release(String),
    /// Nothing, past every hold time.
    Wait,
    Escape,
    /// The cross on the overlay.
    Cancel,
    Command(&'static str),
    /// The button of a field of DanyWhere's that dictates into itself.
    Field,
    /// The dictation at work is worked through.
    Worked,
    /// The application in front changes to one of the other profile, or back.
    Switch,
}

/// What the sequences may hold beside the keys.
#[derive(Clone, Copy, Default)]
struct With {
    escape: bool,
    command: bool,
    field: bool,
    /// Every dictation is worked on until it is said to be done.
    busy: bool,
    switch: bool,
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
            return Some(format!(
                "did: the coordinator {:?}, the rules {:?}",
                did.0, did.1
            ));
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
    go(
        &start,
        keys,
        longest,
        with,
        &mut done,
        &mut Vec::new(),
        found,
    );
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
        next.push(Does::Cancel);
    }
    if with.field {
        next.push(Does::Field);
    }
    if with.command {
        next.push(Does::Command(TOGGLE));
    }
    if with.switch {
        next.push(Does::Switch);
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
            Does::Cancel => desk.each(|desk| {
                desk.until(desk.now + 60);
                desk.command(Command::Cancel);
            }),
            Does::Field => desk.each(|desk| {
                desk.until(desk.now + 90);
                desk.toggled(TOGGLE);
            }),
            Does::Command(name) => desk.each(|desk| {
                desk.until(desk.now + 90);
                desk.commanded(name);
            }),
            Does::Switch => desk.each(|desk| {
                desk.until(desk.now + 60);
                let layer = desk.shared.app().layer.clone();
                desk.profile(layer.is_none().then_some(WORK));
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

/// Every sequence on the desk of each system with each library, whose
/// settings `made` makes; how many went apart.
fn compare(
    longest: usize,
    with: With,
    made: impl Fn(AppSettings, KeyPlatform) -> AppSettings,
) -> usize {
    let more = std::env::var("DANYWHERE_LONGER").ok();
    let longest = longest + more.and_then(|more| more.parse().ok()).unwrap_or(0);
    let desks = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        let settings = made(factory(platform, library), platform);
        let desk = Desk::new(&settings, platform, library);
        desks.borrow_mut().push((name.to_string(), desk));
    });
    let (mut played, mut differ) = (0, 0);
    for (name, desk) in desks.into_inner() {
        let mut found = Compared::default();
        every(&desk, &keys_of(&desk), longest, with, &mut found);
        println!("{name}: {}", found.told());
        played += found.sequences;
        differ += found.total();
    }
    println!("up to {longest} long: {played} sequences played, {differ} apart");
    differ
}

fn on_the_defaults(
    edits: impl Fn(&AppSettings, KeyPlatform) -> Vec<Edit>,
) -> impl Fn(AppSettings, KeyPlatform) -> AppSettings {
    move |settings, platform| {
        let edits = edits(&settings, platform);
        edited(&settings, DEFAULT_PROFILE_ID, edits, platform)
    }
}

const KEYS_ALONE: With = With {
    escape: false,
    command: false,
    field: false,
    busy: false,
    switch: false,
};

/// Step 1: a key that switches to a named state and back, and the others.
#[test]
fn step_1_a_key_that_only_switches() {
    let switching = on_the_defaults(|_, _| {
        const KEY: &str = "alt+f9";
        vec![
            exit(REST_, On::Press, KEY, TWO),
            exit(TWO, On::Press, KEY, REST_),
        ]
    });
    assert_eq!(compare(3, KEYS_ALONE, switching), 0);
}

/// Step 2: a dictation out of a state a key leads to, back in that state.
#[test]
fn step_2_a_dictation_out_of_another_state() {
    let staying = on_the_defaults(|settings, platform| {
        let known = known(settings, platform);
        staying(&known, "f8", "f8")
    });
    assert_eq!(compare(4, KEYS_ALONE, staying), 0);
}

/// Step 3: the factory's workflow, instruction and all.
#[test]
fn step_3_the_factory_s_workflow() {
    assert_eq!(compare(4, KEYS_ALONE, |settings, _| settings), 0);
}

/// The settings with `values` as the defaults.
fn with_values(values: ProfileValues, settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    let mut settings = AppSettings {
        default_values: None,
        profiles: Vec::new(),
        ..settings
    };
    values.apply_to(&mut settings);
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    crate::profiles::ensure_profiles(&mut settings);
    stored::settle(&mut settings, platform, None);
    settings
}

fn the_user_s(settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    let mut values = crate::workflow::tests::users_keys::users_keys();
    values.workflow = None;
    with_values(values, settings, platform)
}

/// Step 3: the user's keys.
#[test]
fn step_3_the_user_s_keys() {
    assert_eq!(compare(3, KEYS_ALONE, the_user_s), 0);
}

/// Step 4: the user's keys, cancelling and a command from outside.
#[test]
fn step_4_the_user_s_keys_and_cancelling() {
    let with = With {
        escape: true,
        command: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(3, with, the_user_s), 0);
}

/// Step 4: the user's keys while the last dictation is worked on.
#[test]
fn step_4_the_user_s_keys_while_a_dictation_is_worked_on() {
    let with = With {
        escape: true,
        busy: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(3, with, the_user_s), 0);
}

/// Step 4: the user's keys, and the other profile has the factory's.
#[test]
fn step_4_the_user_s_keys_and_another_profile() {
    let with = With {
        switch: true,
        ..KEYS_ALONE
    };
    let with_the_factory_s = |settings: AppSettings, platform: KeyPlatform| {
        let values = ProfileValues::from_settings(&settings);
        let mut settings = the_user_s(settings, platform);
        let other = |values_of: &mut ProfileValues| *values_of = values.clone();
        let work = crate::profiles::profile_for_test(&settings, WORK, "Work", other);
        settings.profiles.push(work);
        stored::settle(&mut settings, platform, None);
        settings
    };
    assert_eq!(compare(3, with, with_the_factory_s), 0);
}

const TAPPED: &str = "alt+space";

/// Step 1 and 2: the user's example, ⌥Space tapped and back, and there Space
/// alone dictates.
#[test]
fn step_2_the_user_s_example() {
    let example = on_the_defaults(|settings, platform| {
        let known = known(settings, platform);
        let mut edits = without_key(settings, platform, TAPPED);
        edits.extend(vec![
            exit(REST_, On::Press, TAPPED, TWO),
            exit(TWO, On::Press, TAPPED, REST_),
            doing(
                exit(TWO, On::Press, "space", THREE),
                &[Action::StartRecording],
            ),
            ending(THREE, "space", TWO, &known.end),
        ]);
        edits
    });
    assert_eq!(compare(4, KEYS_ALONE, example), 0);
}

/// The same key as a start that shows, ended by its next press.
#[test]
fn step_2_the_user_s_example_as_a_start() {
    let example = on_the_defaults(|settings, platform| {
        let known = known(settings, platform);
        let mut edits = without_key(settings, platform, TAPPED);
        edits.extend(vec![
            doing(
                exit(REST_, On::Press, TAPPED, TWO),
                &[Action::StartRecording],
            ),
            ending(TWO, TAPPED, REST_, &known.end),
        ]);
        edits
    });
    assert_eq!(compare(4, KEYS_ALONE, example), 0);
}

/// Step 4: a key that holds the dictation, and the application in front
/// changes to a profile that doesn't know the key: whatever the hand does
/// then, the recording ends with that profile's key and its text comes.
#[test]
fn step_4_a_held_dictation_ends_in_a_profile_without_its_key() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let mut edits = without_key(&settings, platform, &known.key);
        edits.push(doing(
            exit(REST_, On::Press, "f8", TWO),
            &[Action::StartRecording],
        ));
        edits.push(ending(TWO, "f8", REST_, &known.end));
        let settings = edited(&settings, WORK, edits, platform);
        let desk = Desk::new(&settings, platform, library);
        for waits in 0..4 {
            let mut both = Both::at(&desk, KEYS_ALONE);
            let wait = |both: &mut Both, does: bool| {
                if does {
                    both.each(|desk| desk.until(desk.now + 400));
                }
            };
            both.each(|desk| desk.press(&known.key));
            wait(&mut both, waits & 1 != 0);
            both.each(|desk| desk.profile(Some(WORK)));
            wait(&mut both, waits & 2 != 0);
            both.each(|desk| desk.release(&known.key));
            both.each(|desk| desk.tap("f8"));
            assert_eq!(both.differ(), None, "{name}, {waits}");
            let did = both.new.did();
            let ends = did.iter().filter(|did| did.starts_with("stop_recording"));
            assert_eq!(ends.count(), 1, "{name}, {waits}: {did:?}");
        }
    });
}

/// The edits that take every exit at rest away that `keys` presses.
fn without_key(settings: &AppSettings, platform: KeyPlatform, keys: &str) -> Vec<Edit> {
    let of_it = |exit: &Exit| {
        let named = exit.keys.as_deref();
        exit.from == REST && named.is_some_and(|named| crate::key_sides::same_press(named, keys))
    };
    let exits = exits(settings, platform).into_iter();
    exits
        .filter(of_it)
        .map(|exit| Edit::RemoveExit { exit: exit.id })
        .collect()
}

/// Step 4: the button of a field of DanyWhere's own.
#[test]
fn step_4_the_field_that_dictates_into_itself() {
    let with = With {
        field: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(3, with, |settings, _| settings), 0);
}

/// Step 4: Escape and a command from outside.
#[test]
fn step_4_cancelling_and_commands() {
    let with = With {
        escape: true,
        command: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(3, with, |settings, _| settings), 0);
}

/// Step 2 and 4: keys while the last dictation is worked on.
#[test]
fn step_4_while_a_dictation_is_worked_on() {
    let with = With {
        escape: true,
        busy: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(4, with, |settings, _| settings), 0);
}

/// Step 4: another profile's keys, the same ones and others.
#[test]
fn step_4_another_profile_in_front() {
    let with = With {
        switch: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(3, with, |settings, _| settings), 0);
    let other_keys = |settings: AppSettings, platform: KeyPlatform| {
        let known = known(&settings, platform);
        edited(&settings, WORK, staying(&known, "f8", "f8"), platform)
    };
    assert_eq!(compare(3, with, other_keys), 0);
}
