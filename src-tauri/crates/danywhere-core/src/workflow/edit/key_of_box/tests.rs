//! Another key for one box, on the factory's workflow and on the templates of
//! every system: chosen boxes first, then boxes, keys and sequences of keys at
//! random with a fixed seed. What the changed workflow does is held against
//! the one before, played with the box's old key in place of its new one.

use std::collections::BTreeSet;
use std::time::Instant;

use super::super::{apply, bare, Edit, EditContext, Edited, Refused, Target};
use super::change;
use crate::append_text::KeyPlatform;
use crate::key_combo::Modifiers;
use crate::key_sides::{identical_press, same_press};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::testing::MemoryFile;
use crate::settings::KeyboardImplementation;
use crate::workflow::complete::{testing, whole};
use crate::workflow::evaluator::{Evaluator, Happening, Place};
use crate::workflow::impossible::{impossible, REST_WITH_KEY};
use crate::workflow::keys::{same_key, Keys};
use crate::workflow::keys_at::walks;
use crate::workflow::numbers::drawn::testing::moved;
use crate::workflow::registration::holding_modifiers;
use crate::workflow::run::{next_due, step, Event, Position};
use crate::workflow::templates::{tests::values_of, Template};
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::tests::users_keys::users_keys;
use crate::workflow::{
    check, errors, from_lists, Action, CheckContext, Exit, Made, On, Workflow, OTHER_KEY, REST,
};

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];

/// The keys boxes are put on: free ones, some with the main key of another,
/// and those the workflows have.
const KEYS: [&str; 12] = [
    "f9",
    "shift+f9",
    "ctrl+alt+s",
    "f13",
    "ctrl+f8",
    "tab",
    "ctrl+space",
    "ctrl+shift+space",
    "ctrl+alt+space",
    "ctrl+alt+shift+space",
    "ctrl+shift+i",
    "shift+tab",
];

/// A workflow and what its changes are checked with.
struct Bench {
    name: String,
    checks: CheckContext,
    lists: Made,
    workflow: Workflow,
}

impl Bench {
    /// The lists' workflow of `template` on `platform`, the factory's among
    /// them, and with `extra` what the template adds.
    fn of(template: Template, platform: KeyPlatform, extra: bool) -> Self {
        let library = KeyboardImplementation::HandyKeys;
        let lists = from_lists(&values_of(template, platform), 300, platform, library);
        let mut bench = Self {
            name: format!("{template:?} on {platform:?}, extra: {extra}"),
            checks: CheckContext::new(platform, library),
            workflow: whole(&lists.workflow),
            lists,
        };
        if let Some(edit) = template.extra(&bench.lists).filter(|_| extra) {
            bench.workflow = bench.make(&edit).unwrap().workflow;
        }
        bench
    }

    fn all() -> Vec<Self> {
        Self::every(1)
    }

    /// Every `step`th of all.
    fn every(step: usize) -> Vec<Self> {
        let of = |platform| {
            Template::ALL
                .iter()
                .map(move |template| (platform, *template))
        };
        let all = SYSTEMS.into_iter().flat_map(of);
        let all = all.flat_map(|(platform, template)| {
            [false, true].map(|extra| (template, platform, extra))
        });
        let some = all.step_by(step);
        some.map(|(template, platform, extra)| Self::of(template, platform, extra))
            .collect()
    }

    fn make(&self, edit: &Edit) -> Result<Edited, Refused> {
        let context = EditContext {
            checks: self.checks.clone(),
            lists: &self.lists,
        };
        apply(&self.workflow, edit, &context)
    }

    fn put(&self, exit: &Exit, keys: &str) -> Result<Edited, Refused> {
        self.make(&Edit::ChangeKey {
            exits: vec![exit.id.clone()],
            keys: keys.to_string(),
        })
    }

    /// The exit out of `from` on `on` of `keys`.
    fn exit(&self, from: u32, on: On, keys: &str) -> &Exit {
        exit_of(&self.workflow, from, on, keys)
    }

    /// The first exit out of rest on `keys`.
    fn start(&self, keys: &str) -> &Exit {
        self.exit(REST, On::Press, keys)
    }
}

fn exit_of<'w>(workflow: &'w Workflow, from: u32, on: On, keys: &str) -> &'w Exit {
    let mut out = workflow.exits_from(from);
    let found = out.find(|exit| {
        let named = exit.keys.as_deref().unwrap_or_default();
        exit.on == on && identical_press(named, keys)
    });
    found.unwrap_or_else(|| panic!("no {on:?} of {keys} out of {from}"))
}

/// Runs `check` with the workflows complete, as they are stored: a key is
/// changed at one box where it stands, so each release is there already.
fn both(check: impl Fn()) {
    testing::switched_on(&check);
}

/// Whether `pressed` is `named` with modifiers added.
fn is_with_more(named: &str, pressed: &str) -> bool {
    let (Some(named), Some(pressed)) = (Keys::of(named), Keys::of(pressed)) else {
        return false;
    };
    let more = pressed.modifiers() & !named.modifiers();
    more != 0 && named.is_with_all(&pressed, more)
}

/// The keys that go on to the instruction, and the modifiers of those that
/// hold a recording: with them added each counts, too
/// (`registration::BesideHeld`).
fn with_modifiers_added(workflow: &Workflow) -> (BTreeSet<&str>, Vec<Modifiers>) {
    let cuts = workflow.exits.iter().filter(|exit| {
        let mut steps = exit.steps.iter();
        exit.on == On::Press && steps.any(|step| step.action == Action::StartInstruction)
    });
    let cuts = cuts.filter_map(|exit| exit.keys.as_deref());
    (cuts.collect(), holding_modifiers(workflow))
}

/// Whether `exit` is on one key: no command, and not on any other key.
fn is_on_a_key(exit: &Exit) -> bool {
    exit.on != On::Command && exit.keys.as_deref() != Some(OTHER_KEY)
}

/// How many boxes press, hold or let go of `keys`.
fn on_key(workflow: &Workflow, keys: &str) -> usize {
    let exits = workflow.exits.iter().filter(|exit| exit.on != On::Command);
    let named = exits.filter_map(|exit| exit.keys.as_deref());
    named.filter(|named| identical_press(named, keys)).count()
}

/// The exits a walk through `workflow` takes, by their ids.
fn that_come(workflow: &Workflow) -> BTreeSet<String> {
    let mut come: BTreeSet<String> = BTreeSet::new();
    for (_, walk) in walks(workflow) {
        let taken = walk.by.iter().flatten().flatten();
        come.extend(taken.map(|at| workflow.exits[*at].id.clone()));
    }
    come
}

/// Nothing in `after`, made of `before`, is on a way nobody can go that
/// wasn't, and no check finds an error.
fn nothing_impossible(before: &Workflow, after: &Workflow, checks: &CheckContext, name: &str) {
    let problems = check(after, checks);
    assert_eq!(errors(&problems), Vec::<&_>::new(), "{name}");
    let of = |workflow: &Workflow| -> Vec<(String, &str)> {
        let found = impossible(workflow).into_iter();
        let found = found.filter(|one| one.code != REST_WITH_KEY);
        found.map(|one| (one.exit, one.code)).collect()
    };
    let had = of(before);
    let new: Vec<_> = of(after)
        .into_iter()
        .filter(|one| !had.contains(one))
        .collect();
    assert_eq!(new, [], "{name}");
    let (came, come) = (that_come(before), that_come(after));
    let there = |id: &String| before.exits.iter().any(|exit| exit.id == *id);
    for exit in after.exits.iter().filter(|exit| !come.contains(&exit.id)) {
        let never_did = there(&exit.id) && !came.contains(&exit.id);
        assert!(never_did, "{name}: {exit:?} can't come");
    }
}

// ---- Two hands at two workflows ----------------------------------------------

/// A workflow being played, as whichever decides takes it.
#[derive(Clone)]
enum Played<'w> {
    Run(&'w Workflow, Position),
    Rules(&'w Workflow, std::rc::Rc<Evaluator>, Place),
}

/// One thing that happens.
#[derive(Debug, Clone, PartialEq)]
enum Does {
    Press(String),
    Release(String),
    Command(String),
    Waits,
}

impl<'w> Played<'w> {
    fn new(workflow: &'w Workflow) -> Self {
        if crate::workflow::complete::switched_on() {
            let evaluator = std::rc::Rc::new(Evaluator::of(workflow));
            Self::Rules(workflow, evaluator, Place::rest())
        } else {
            Self::Run(workflow, Position::rest())
        }
    }

    /// The exits taken as `does` happens at `now`.
    fn takes(&mut self, does: &Does, now: u64) -> Vec<&'w Exit> {
        match self {
            Self::Run(workflow, position) => {
                let event = match does {
                    Does::Press(keys) => Event::Press(keys),
                    Does::Release(keys) => Event::Release(keys),
                    Does::Command(name) => Event::Command(name),
                    Does::Waits => Event::Tick,
                };
                let ran = step(workflow, position, event, now);
                *position = ran.position;
                ran.taken
            }
            Self::Rules(workflow, evaluator, place) => {
                let event = match does {
                    Does::Press(keys) => Happening::Press(keys.clone()),
                    Does::Release(keys) => Happening::Release(keys.clone()),
                    Does::Command(name) => Happening::Command(name.clone()),
                    Does::Waits => Happening::TimePassed,
                };
                let answer = evaluator.step(place, &event, now);
                *place = answer.place;
                let by_id = |id: &String| {
                    let mut exits = workflow.exits.iter();
                    exits.find(|exit| exit.id == *id).unwrap()
                };
                answer.taken.iter().map(by_id).collect()
            }
        }
    }

    fn circle(&self) -> u32 {
        match self {
            Self::Run(_, position) => position.circle,
            Self::Rules(_, _, place) => place.state,
        }
    }

    /// Where it stands, and what leads out of there.
    fn stands(&self) -> String {
        let place = match self {
            Self::Run(_, position) => format!("{position:?}"),
            Self::Rules(_, _, place) => format!("{place:?}"),
        };
        let out = self.workflow().exits_from(self.circle());
        let out =
            out.map(|exit| format!("{} {:?} {:?} -> {}", exit.id, exit.on, exit.keys, exit.to));
        format!("{place}, {:#?}", out.collect::<Vec<_>>())
    }

    fn workflow(&self) -> &'w Workflow {
        match self {
            Self::Run(workflow, _) | Self::Rules(workflow, ..) => workflow,
        }
    }

    /// Whether a hold time is still to pass.
    fn times(&self) -> bool {
        match self {
            Self::Run(workflow, position) => next_due(workflow, position).is_some(),
            Self::Rules(_, evaluator, place) => evaluator.next_hold(place).is_some(),
        }
    }
}

/// What is to be seen of `taken`: the steps, with the first of `olds` for any
/// of them and for `new` where a key is handed on.
fn seen(taken: &[&Exit], olds: &[String], new: &str) -> Vec<String> {
    let steps = taken.iter().flat_map(|exit| &exit.steps);
    steps
        .map(|step| {
            let mut step = step.clone();
            let key = step
                .key
                .as_deref()
                .filter(|_| step.action == Action::PassKey);
            let mut names = olds.iter().map(String::as_str).chain([new]);
            if key.is_some_and(|key| names.any(|one| identical_press(key, one))) {
                step.key = olds.first().cloned();
            }
            format!("{step:?}")
        })
        .collect()
}

/// The workflow before a change and after it, played side by side: a hand
/// that presses the new key where the changed boxes take it does in the one
/// before what the old key did, and everything else is the same in both.
struct Both<'w> {
    before: Played<'w>,
    after: Played<'w>,
    /// The combinations the changed boxes were on: those a release belongs to
    /// may be several of one main key.
    olds: Vec<String>,
    new: String,
    /// The presses that were changed.
    changed: BTreeSet<String>,
    /// Whether other keys count with other modifiers added
    /// ([`with_modifiers_added`]): then what does is the workflow's, however
    /// one came there, and no box's.
    other_modifiers: bool,
    /// The keys down, and of the new key by a changed box the one before.
    down: Vec<(String, Option<String>)>,
    now: u64,
}

impl<'w> Both<'w> {
    /// Whether a changed box of `played` takes `keys` now.
    fn is_the_way(&self, played: &Played, keys: &str) -> bool {
        let press = Does::Press(keys.to_string());
        let taken = played.clone().takes(&press, self.now);
        taken.iter().any(|exit| self.changed.contains(&exit.id))
    }

    /// The one before once `keys`, no key of its own there, has left the state
    /// as any other key and is up again, with what it took. By the rules a key
    /// that leaves a state so does what it does where that leads, too
    /// (`Evaluator::behind`), and the new key does it for a changed box there.
    fn left_as_any_other(&self, keys: &str) -> Option<(Played<'w>, Vec<&'w Exit>)> {
        let mut left = self.before.clone();
        if matches!(left, Played::Run(..)) {
            return None;
        }
        let taken = left.takes(&Does::Press(keys.to_string()), self.now);
        let last = taken.last()?;
        if last.keys.as_deref() != Some(OTHER_KEY) || last.to == last.from {
            return None;
        }
        left.takes(&Does::Release(keys.to_string()), self.now);
        Some((left, taken))
    }

    /// Whether `played` takes `keys` as a key with modifiers added.
    fn adds(&self, played: &Played, keys: &str) -> bool {
        let taken = played
            .clone()
            .takes(&Does::Press(keys.to_string()), self.now);
        let mut names = taken.iter().filter_map(|exit| exit.keys.as_deref());
        names.any(|named| named != OTHER_KEY && is_with_more(named, keys))
    }

    /// Whether `keys` would go down where the new key holds a secret recording in
    /// a state other keys lead to as well, by a box that hands on the old key
    /// alone: then the new one stays down for the run
    /// (`a_second_key_led_by_hand_to_a_secret_recording_stays_down_behind_it`).
    /// No hand gets there: whoever holds a key back reports it up before the next
    /// one goes down (`key_reports`).
    fn leaves_the_new_one_down(&self, keys: &str) -> bool {
        let Some(old) = self.down.iter().find_map(|(_, by)| by.as_deref()) else {
            return false;
        };
        let hands_on = |played: &Played, key: &str| {
            let taken = played
                .clone()
                .takes(&Does::Press(keys.to_string()), self.now);
            let mut steps = taken.iter().flat_map(|exit| &exit.steps);
            steps.any(|step| {
                let named = step.key.as_deref();
                step.action == Action::PassKey && named.is_some_and(|named| same_key(named, key))
            })
        };
        hands_on(&self.before, old) && !hands_on(&self.after, &self.new)
    }

    /// Presses `keys` where a hand can; whether it did.
    fn press(&mut self, keys: &str, at: &str) -> bool {
        let on_an_old = |keys: &str| self.olds.iter().any(|old| same_key(keys, old));
        let same = |(down, _): &(String, Option<String>)| same_key(down, keys);
        let by_the_way = self.down.iter().any(|(_, by)| by.is_some());
        if self.down.iter().any(same) || by_the_way && on_an_old(keys) {
            return false;
        }
        let is_old = self.olds.iter().any(|old| same_press(keys, old));
        let is_new = same_press(keys, &self.new);
        if is_new && self.down.iter().any(|(down, _)| on_an_old(down)) {
            // A second finger, which the one key couldn't be under.
            return false;
        }
        if self.leaves_the_new_one_down(keys) {
            return false;
        }
        let press = Does::Press(keys.to_string());
        if self.other_modifiers && (self.adds(&self.before, keys) || self.adds(&self.after, keys)) {
            return false;
        }
        let mut olds = self.olds.iter().filter(|_| is_new);
        let old = olds.find(|old| self.is_the_way(&self.before, old));
        let behind = self.left_as_any_other(keys).filter(|_| is_new);
        let old_behind = behind.and_then(|(left, taken)| {
            let mut olds = self.olds.iter();
            let old = olds.find(|old| self.is_the_way(&left, old))?;
            Some((left.clone(), taken, old.clone()))
        });
        if let Some(old) = old.cloned() {
            self.down.push((keys.to_string(), Some(old.clone())));
            self.both(&Does::Press(old), &press, at);
        } else if let Some((left, taken, old)) = old_behind {
            self.down.push((keys.to_string(), Some(old.clone())));
            self.before = left;
            self.both_after(taken, &Does::Press(old), &press, at);
        } else if !is_new && self.is_the_way(&self.before, keys) {
            // The box is off this key, which does nothing here now but what
            // any other key does.
            let mut taken = self.after.clone().takes(&press, self.now);
            // Nor what the new one is with a held key's modifiers added, as
            // whatever goes on to the instruction is heard with them
            // (`registration::holding_modifiers`).
            taken.retain(|exit| {
                let named = exit.keys.as_deref().unwrap_or_default();
                named != OTHER_KEY && !is_with_more(named, keys)
            });
            let does: Vec<_> = seen(&taken, &[], "");
            assert_eq!(does, [""; 0], "{at}: {keys} is still the box's");
            return false;
        } else if !is_new && self.is_the_way(&self.after, keys) {
            // The new key with modifiers added.
            assert!(self.adds(&self.after, keys), "{at}: {keys}");
            return false;
        } else {
            let nothing = self.after.clone().takes(&press, self.now).is_empty();
            self.both(&press, &press, at);
            self.down.push((keys.to_string(), None));
            if nothing && (is_old || is_new) {
                // What does nothing isn't held on to.
                self.release(self.down.len() - 1, at);
            }
        }
        true
    }

    fn release(&mut self, index: usize, at: &str) {
        let (keys, before) = self.down.remove(index);
        let before = before.unwrap_or_else(|| keys.clone());
        self.both(&Does::Release(before), &Does::Release(keys), at);
    }

    fn both(&mut self, before: &Does, after: &Does, at: &str) {
        self.both_after(Vec::new(), before, after, at);
    }

    /// As [`Self::both`], where the one before has taken `left` already.
    fn both_after(&mut self, left: Vec<&'w Exit>, before: &Does, after: &Does, at: &str) {
        self.now += 1;
        let stood = [self.before.stands(), self.after.stands()];
        let mut was = left;
        was.extend(self.before.takes(before, self.now));
        let is = self.after.takes(after, self.now);
        let what = || format!("{at}: {before:?}, {after:?}\n{}\n{}", stood[0], stood[1]);
        assert_eq!(
            seen(&was, &self.olds, &self.new),
            seen(&is, &self.olds, &self.new),
            "{}",
            what()
        );
        assert_eq!(was.len(), is.len(), "{}", what());
        let (was, is) = (self.before.circle(), self.after.circle());
        assert_eq!(was == REST, is == REST, "{}", what());
        let name = |played: &Played, circle| {
            let name = played.workflow().circle_name(circle);
            name.map(str::to_string)
        };
        assert_eq!(name(&self.before, was), name(&self.after, is), "{at}");
        assert_eq!(self.before.times(), self.after.times(), "{at}: {before:?}");
    }

    /// One thing at random; what it was.
    fn any(&mut self, numbers: &mut Numbers, keys: &[String], at: &str) -> String {
        match numbers.below(10) {
            0..=4 => {
                let keys = &keys[numbers.below(keys.len())];
                let did = self.press(keys, at);
                format!("{}{keys}", if did { "+" } else { "(+)" })
            }
            5..=7 if !self.down.is_empty() => {
                let index = numbers.below(self.down.len());
                let keys = self.down[index].0.clone();
                self.release(index, at);
                format!("-{keys}")
            }
            8 => {
                let command = ["toggle", "toggle_post_process"][numbers.below(2)];
                let command = Does::Command(command.to_string());
                self.both(&command, &command, at);
                format!("{command:?}")
            }
            _ => {
                self.now += 400;
                self.both(&Does::Waits, &Does::Waits, at);
                "waits".to_string()
            }
        }
    }
}

/// Plays `rounds` rows of `long` things at random through `before` and
/// `after`, whose boxes `changed` went to `new`.
fn alike(
    (before, after): (&Workflow, &Workflow),
    new: &str,
    changed: &BTreeSet<String>,
    (rounds, long): (usize, usize),
    numbers: &mut Numbers,
    name: &str,
) {
    let mut olds: Vec<String> = Vec::new();
    let mut keys = vec![new.to_string()];
    for exit in before.exits.iter().filter(|exit| exit.on == On::Press) {
        let named = exit.keys.clone().unwrap_or_default();
        if changed.contains(&exit.id) && !olds.contains(&named) {
            olds.push(named.clone());
        }
        if named != OTHER_KEY && !keys.contains(&named) {
            keys.push(named);
        }
    }
    let name = format!("{name}, {changed:?} on {olds:?}");
    let mut both = Both {
        before: Played::new(before),
        after: Played::new(after),
        olds,
        new: new.to_string(),
        changed: changed.clone(),
        other_modifiers: with_modifiers_added(before) != with_modifiers_added(after),
        down: Vec::new(),
        now: 0,
    };
    let (begins, ends) = (both.before.clone(), both.after.clone());
    for _ in 0..rounds {
        both.before = begins.clone();
        both.after = ends.clone();
        both.down.clear();
        let mut row = String::new();
        for _ in 0..long {
            let did = both.any(numbers, &keys, &format!("{name}:{row}"));
            row = format!("{row} {did}");
        }
    }
}

/// The presses of `before` that are on another key in `after`.
fn pressed_otherwise(before: &Workflow, after: &Workflow) -> BTreeSet<String> {
    let changed = after.exits.iter().filter(|exit| {
        let was = before.exits.iter().find(|was| was.id == exit.id);
        exit.on == On::Press && was.is_some_and(|was| was.keys != exit.keys)
    });
    changed.map(|exit| exit.id.clone()).collect()
}

// ---- Chosen boxes ------------------------------------------------------------

/// ⌃Space tapped, then once more: the recording that runs on and its end. A
/// key that is only tapped has no release of its own.
fn end_of_a_tap(bench: &Bench, keys: &str) -> Exit {
    let down = bench.start(keys).to;
    let mut out = bench.workflow.exits_from(down);
    let up = out.find(|exit| exit.on == On::Release);
    bench
        .exit(up.map_or(down, |up| up.to), On::Press, keys)
        .clone()
}

#[test]
fn an_end_on_another_key_leaves_every_other_box_on_the_old_one() {
    both(|| {
        let bench = Bench::of(Template::OneKeyTapPostProcesses, KeyPlatform::Macos, false);
        let end = end_of_a_tap(&bench, "ctrl+space");
        let had = on_key(&bench.workflow, "ctrl+space");
        let edited = bench.put(&end, "ctrl+alt+s").unwrap();
        assert_eq!(edited.told, super::super::Told::Changed);
        let presses = edited.workflow.exits.iter().filter(|e| e.on == On::Press);
        let new = presses.filter(|exit| exit.keys.as_deref() == Some("ctrl+alt+s"));
        assert_eq!(new.map(|exit| &exit.id).collect::<Vec<_>>(), [&end.id]);
        let left = on_key(&edited.workflow, "ctrl+space");
        assert_eq!(left, had - 1, "the end alone went");
        nothing_impossible(&bench.workflow, &edited.workflow, &bench.checks, "the end");
    });
}

#[test]
fn a_start_takes_its_hold_time_and_its_releases_along_and_no_end() {
    both(|| {
        let platform = KeyPlatform::Macos;
        let bench = Bench::of(Template::OneKeyTapPostProcesses, platform, false);
        let start = bench.start("ctrl+space").clone();
        let end = end_of_a_tap(&bench, "ctrl+space");
        let edited = bench.put(&start, "f9").unwrap().workflow;
        let held = exit_of(&edited, start.to, On::Time, "f9").to;
        exit_of(&edited, held, On::Release, "f9");
        let free = exit_of(&edited, start.to, On::Release, "f9").to;
        assert_eq!(exit_of(&edited, free, On::Press, "ctrl+space").id, end.id);
        if !crate::workflow::complete::switched_on() {
            // No state is needed twice; complete, only those that wait for
            // the one key and for the other are more.
            let circles = [&bench.workflow, &edited].map(|workflow| workflow.circle_numbers());
            assert_eq!(circles[0], circles[1]);
        }
        nothing_impossible(&bench.workflow, &edited, &bench.checks, "the start");
    });
}

/// ⇥ goes on to the instruction out of the recording that runs on and out of
/// the one ⌃Space holds: both ways lead to one state.
#[test]
fn a_key_that_leads_into_a_state_of_others_is_let_go_of_beside_theirs() {
    both(|| {
        let platform = KeyPlatform::Macos;
        let bench = Bench::of(Template::OneKeyTapPostProcesses, platform, false);
        let free = end_of_a_tap(&bench, "ctrl+space").from;
        let cut = bench.exit(free, On::Press, "tab").clone();
        let edited = bench.put(&cut, "f9").unwrap().workflow;
        let press = exit_of(&edited, free, On::Press, "f9");
        assert_eq!((&press.id, press.to), (&cut.id, cut.to));
        for on in [On::Release, On::Time] {
            let theirs = bench.exit(cut.to, on.clone(), "tab");
            assert_eq!(exit_of(&edited, cut.to, on.clone(), "tab"), theirs);
            let own = exit_of(&edited, cut.to, on, "f9");
            assert_eq!((own.to, &own.steps), (theirs.to, &theirs.steps));
            assert_eq!(own.extra.get("like"), None);
        }
        nothing_impossible(&bench.workflow, &edited, &bench.checks, "the cut");
    });
}

#[test]
fn a_hold_time_or_a_release_changes_the_press_it_belongs_to() {
    both(|| {
        let platform = KeyPlatform::Macos;
        let bench = Bench::of(Template::OneKeyTapPostProcesses, platform, false);
        let start = bench.start("ctrl+space").clone();
        let by_the_press = bench.put(&start, "f9").unwrap();
        for on in [On::Time, On::Release] {
            let belongs = bench.exit(start.to, on, "ctrl+space");
            assert_eq!(bench.put(belongs, "f9").unwrap(), by_the_press);
        }
    });
}

#[test]
fn a_key_a_box_of_the_state_is_on_is_refused_with_that_box() {
    both(|| {
        for bench in Bench::all() {
            let exits = &bench.workflow.exits;
            let presses = || exits.iter().filter(|exit| exit.on == On::Press);
            for a in presses() {
                for b in presses().filter(|b| b.from == a.from && b.id != a.id) {
                    let keys = b.keys.as_deref().unwrap();
                    let refused = bench.put(a, keys).unwrap_err().code;
                    assert_eq!(refused, format!("key-in-state:{}", b.id), "{}", bench.name);
                }
            }
        }
    });
}

/// The box for any other key, while a key that is held back is down. A
/// complete workflow waits for the release of the one key then.
#[test]
fn any_other_key_becomes_the_one_key_it_is_put_on() {
    both(|| {
        let bench = Bench::of(Template::SeparateKeys, KeyPlatform::Macos, false);
        let mut exits = bench.workflow.exits.iter();
        let other = exits.find(|exit| exit.keys.as_deref() == Some(OTHER_KEY));
        let other = other.expect("a secret recording hears any other key");
        let after = bench.put(other, "f9").unwrap().workflow;
        let after = bare(&after).exits;
        let was = bench.workflow.exits.iter();
        for was in was.filter(|was| was.id != other.id) {
            assert!(after.contains(was), "{was:?}");
        }
        let is = after.iter().find(|exit| exit.id == other.id).unwrap();
        let mut as_it_was = is.clone();
        as_it_was.keys = other.keys.clone();
        as_it_was.to = other.to;
        assert_eq!(&as_it_was, other);
        assert_eq!(is.keys.as_deref(), Some("f9"));
        let known = |exit: &&Exit| bench.workflow.exits.iter().any(|was| was.id == exit.id);
        let added: Vec<&Exit> = after.iter().filter(|exit| !known(exit)).collect();
        if crate::workflow::complete::switched_on() {
            let [up] = added[..] else {
                panic!("the release alone: {added:?}");
            };
            let leads = (up.from, &up.on, up.keys.as_deref(), up.to);
            assert_eq!(leads, (is.to, &On::Release, Some("f9"), other.to));
        } else {
            assert_eq!((is.to, added), (other.to, Vec::new()));
        }
    });
}

#[test]
fn a_key_put_back_takes_no_other_box_along() {
    both(|| {
        let platform = KeyPlatform::Macos;
        let mut bench = Bench::of(Template::SeparateKeys, platform, true);
        let before = bench.workflow.clone();
        let end = end_of_a_tap(&bench, "ctrl+space");
        // On boxes of other states already.
        let taken = "ctrl+shift+i";
        assert!(on_key(&before, taken) > 0);
        let had = on_key(&before, taken);
        bench.workflow = bench.put(&end, taken).unwrap().workflow;
        // Its press, and its release where the other keys' are.
        assert_eq!(on_key(&bench.workflow, taken), had + 2);
        let back = bench.put(&end, "ctrl+space").unwrap().workflow;
        assert_eq!(
            bare(&back),
            bare(&super::super::with_origins(&before, &bench.lists))
        );
    });
}

/// The hold time of its own that a key got beside the others' lasts longer by
/// now: put back on their key it would be gone, so it is refused.
#[test]
fn a_hold_time_that_lasts_otherwise_is_not_lost_as_the_key_is_put_back() {
    both(|| {
        let platform = KeyPlatform::Macos;
        let mut bench = Bench::of(Template::OneKeyTapPostProcesses, platform, false);
        let free = end_of_a_tap(&bench, "ctrl+space").from;
        let cut = bench.exit(free, On::Press, "tab").clone();
        let theirs = bench.exit(cut.to, On::Time, "tab").id.clone();
        bench.workflow = bench.put(&cut, "f9").unwrap().workflow;
        let own = bench.exit(cut.to, On::Time, "f9").id.clone();
        let longer = Edit::SetExitMs {
            exit: own,
            ms: Some(700),
        };
        bench.workflow = bench.make(&longer).unwrap().workflow;
        let refused = bench.put(&cut, "tab").unwrap_err().code;
        assert_eq!(refused, format!("key-in-state:{theirs}"));
    });
}

/// One release several presses lead to: their keys are changed there, each at
/// its own box.
#[test]
fn a_release_several_presses_lead_to_is_refused_with_how_many() {
    both(|| {
        let bench = Bench::of(Template::SeparateKeys, KeyPlatform::Macos, false);
        // The end of the recording that runs on, and the commands' while it is
        // down; the start and the end of ⌃Space lead there.
        let end = end_of_a_tap(&bench, "ctrl+space");
        let up = bench.exit(end.to, On::Release, "ctrl+space");
        let refused = bench.put(up, "f9").unwrap_err().code;
        assert_eq!(refused, "several-presses:4");
        assert_eq!(super::several_presses(&refused), Some(4));
        assert_eq!(super::several_presses("key-in-state:x2"), None);
    });
}

/// Many keys that each hold a secret recording, 24 ends among them.
fn large() -> Bench {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let lists = from_lists(&users_keys(), 300, platform, library);
    Bench {
        name: "the user's keys".to_string(),
        checks: CheckContext::new(platform, library),
        workflow: whole(&lists.workflow),
        lists,
    }
}

/// The state `workflow` is in once `first` went down, ␣ after it and `first`
/// up again, reported in this order.
fn state_after_a_second_key(workflow: &Workflow, first: &str) -> u32 {
    let evaluator = Evaluator::of(workflow);
    let mut place = Place::rest();
    let row = [
        Happening::Press(first.to_string()),
        Happening::Press("space".to_string()),
        Happening::Release(first.to_string()),
    ];
    for (now, event) in row.iter().enumerate() {
        place = evaluator.step(&place, event, now as u64).place;
    }
    place.state
}

/// A second key led by hand, by boxes of its own, into the state in which
/// another one holds a secret recording: the boxes of further keys there hand
/// on the first key by its name, so for the run the second one is still down
/// after them, and its release drops the recording the next key began.
#[test]
fn a_second_key_led_by_hand_to_a_secret_recording_stays_down_behind_it() {
    testing::switched_on(|| {
        let bench = large();
        let press = bench.start("ctrl+return").clone();
        let of_it = |on: On| bench.exit(press.to, on, "ctrl+return").clone();
        let boxes = [press.clone(), of_it(On::Release), of_it(On::Time)];
        let old = Keys::of("ctrl+return").unwrap();
        let edits = boxes.map(|exit| {
            let own = super::renamed(&exit, true, &old, "f13");
            Edit::AddExit {
                from: Target::Circle(own.from),
                on: own.on,
                keys: own.keys,
                ms: own.ms,
                to: Target::Circle(own.to),
                steps: own.steps,
                like: None,
            }
        });
        let edits = edits.to_vec();
        let after = bench.make(&Edit::Several { edits }).unwrap().workflow;
        let goes_on = state_after_a_second_key(&bench.workflow, "ctrl+return");
        assert_ne!(goes_on, REST);
        assert_eq!(state_after_a_second_key(&after, "ctrl+return"), goes_on);
        assert_eq!(state_after_a_second_key(&after, "f13"), REST);
    });
}

/// On a large workflow the walk goes on to the end of its ways, too. How long
/// the page waits is printed, beside the time any other change of the box
/// takes.
#[test]
fn on_a_large_workflow_too_one_box_alone_changes() {
    both(|| {
        let bench = large();
        let mut numbers = Numbers(0x5eed_0797);
        let exits = bench.workflow.exits.iter().filter(|e| is_on_a_key(e));
        let exits: Vec<&Exit> = exits.collect();
        let mut made = 0;
        for exit in exits.iter().step_by(exits.len() / 12) {
            let old = exit.keys.clone().unwrap();
            let name = format!("{}, {} {old}", bench.name, exit.id);
            let began = Instant::now();
            let after = match bench.put(exit, "f13") {
                Ok(after) => after.workflow,
                // Changed at one of its presses.
                Err(refused) => {
                    let several = super::several_presses(&refused.code);
                    assert!(
                        several.is_some() && exit.on != On::Press,
                        "{name}: {refused:?}"
                    );
                    continue;
                }
            };
            let took = began.elapsed();
            let began = Instant::now();
            let event = Edit::SetEvent {
                exit: exit.id.clone(),
                on: exit.on.clone(),
                keys: Some("f13".to_string()),
            };
            let _ = bench.make(&event);
            eprintln!("{name}: {took:?}, its event {:?}", began.elapsed());
            nothing_impossible(&bench.workflow, &after, &bench.checks, &name);
            let changed = pressed_otherwise(&bench.workflow, &after);
            alike(
                (&bench.workflow, &after),
                "f13",
                &changed,
                (20, 12),
                &mut numbers,
                &name,
            );
            made += 1;
        }
        assert!(made >= 6, "{made}");
    });
}

/// A person's own file, `{"settings": …, "kept": …}`, where the environment
/// names one: never one of the repository.
fn own_file() -> Option<Bench> {
    let path = std::env::var_os("DANYWHERE_OWN_WORKFLOW")?;
    let held: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let file = MemoryFile::holding(held["settings"].clone()).with_kept(held["kept"].clone());
    let settings = crate::settings::load(&file);
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let values = crate::profiles::values_of(&settings, DEFAULT_PROFILE_ID).unwrap();
    let stored = held["kept"]["layers"][DEFAULT_PROFILE_ID]["workflow"].clone();
    Some(Bench {
        name: "the file's".to_string(),
        checks: CheckContext::new(platform, library),
        lists: from_lists(&values, 300, platform, library),
        workflow: whole(&serde_json::from_value(stored).unwrap()),
    })
}

/// What another key for one box did beside it.
#[derive(Default, Debug)]
struct Beside {
    changed: usize,
    /// The releases and hold times more than one press leads to, by how many:
    /// their key is changed at those.
    several_presses: Vec<u32>,
    /// Those that share a state with other keys, and what was added there.
    shared: usize,
    releases: usize,
    hold_times: usize,
    /// Boxes of other keys in a state only the changed one leads to that name
    /// it, since they hand it on to the app in front.
    handing_on: usize,
    refused: Vec<String>,
    wrong: Vec<String>,
}

/// Holds every exit of `before` against `after`, in which `exit` went from
/// `old` to `new`. The press, the hold times and the releases of the one key
/// may name the other. New are only a release or a hold time of the new key,
/// beside the one of the old key it does the same as, and like no other.
fn others_stay(
    all: &mut Beside,
    before: &Workflow,
    after: &Workflow,
    (old, new): (&str, &str),
    at: &str,
) {
    for was in &before.exits {
        let Some(now) = after.exits.iter().find(|now| now.id == was.id) else {
            all.wrong
                .push(format!("{at}: {} out of {} is gone", was.id, was.from));
            continue;
        };
        let mut back = now.clone();
        let mut hands_on = false;
        for (step, had) in back.steps.iter_mut().zip(&was.steps) {
            if step.action == Action::PassKey && step.key.as_deref() == Some(new) {
                hands_on |= step.key != had.key;
                step.key = had.key.clone();
            }
        }
        let is_its = was.keys.as_deref().is_some_and(|keys| same_key(keys, old));
        if is_its && now.keys.as_deref() == Some(new) {
            back.keys = was.keys.clone();
        } else if hands_on {
            all.handing_on += 1;
        }
        if &back != was {
            all.wrong
                .push(format!("{at}: {} out of {} is otherwise", was.id, was.from));
        }
    }
    let had = |id: &String| before.exits.iter().any(|was| was.id == *id);
    let mut added = 0;
    for more in after.exits.iter().filter(|exit| !had(&exit.id)) {
        let mut there = before.exits_from(more.from);
        let does_the_same = there.any(|was| {
            let steps = |exit: &Exit| -> Vec<_> {
                exit.steps.iter().map(|step| step.action.clone()).collect()
            };
            let its = was.keys.as_deref().is_some_and(|keys| same_key(keys, old));
            its && was.on == more.on
                && (was.to, was.ms, steps(was)) == (more.to, more.ms, steps(more))
        });
        let on_it = more.keys.as_deref() == Some(new) && !more.extra.contains_key("like");
        match more.on {
            On::Release if does_the_same && on_it => all.releases += 1,
            On::Time if does_the_same && on_it => all.hold_times += 1,
            _ => all
                .wrong
                .push(format!("{at}: {} out of {} is new", more.id, more.from)),
        }
        added += 1;
    }
    all.changed += 1;
    if pressed_otherwise(before, after).len() != 1 {
        all.wrong.push(format!("{at}: more presses than one"));
    }
    all.shared += usize::from(added > 0);
    if before.circle_names != after.circle_names
        || before.circle_numbers() != after.circle_numbers()
    {
        all.wrong.push(format!("{at}: the states"));
    }
}

/// Every box of the templates, and of the file named in the environment, on a
/// free key: all that was there stays, and the page says before what is added.
#[test]
fn whichever_box_gets_another_key_every_other_one_stays_as_it_was() {
    testing::switched_on(|| {
        let mut wrong = 0;
        for bench in Bench::all().into_iter().chain(own_file()) {
            let began = Instant::now();
            let exits = &bench.workflow.exits;
            let is_on = |key: &str| exits.iter().any(|exit| exit.keys.as_deref() == Some(key));
            let free = ["f13", "f14", "f15", "f16"];
            let new = free.into_iter().find(|key| !is_on(key)).unwrap();
            let mut all = Beside::default();
            for exit in exits.iter().filter(|exit| is_on_a_key(exit)) {
                let old = exit.keys.as_deref().unwrap();
                let at = format!("{} out of {}", exit.id, exit.from);
                match bench.put(exit, new) {
                    Err(refused) => match super::several_presses(&refused.code) {
                        Some(count) if exit.on != On::Press && count > 1 => {
                            all.several_presses.push(count)
                        }
                        _ => all.refused.push(format!("{at}: {refused:?}")),
                    },
                    Ok(edited) => {
                        let (shared, handing_on) = (all.shared, all.handing_on);
                        others_stay(&mut all, &bench.workflow, &edited.workflow, (old, new), &at);
                        let ids = std::slice::from_ref(&exit.id);
                        let said = change(&mut bench.workflow.clone(), ids, new).unwrap();
                        assert_eq!(
                            said.shared.is_empty(),
                            all.shared == shared,
                            "{at}: {said:?}"
                        );
                        assert!(
                            said.shared.iter().all(|one| one.others > 0),
                            "{at}: {said:?}"
                        );
                        assert_eq!(
                            said.handing_on.len(),
                            all.handing_on - handing_on,
                            "{at}: {said:?}"
                        );
                    }
                }
            }
            eprintln!("EVERY {}: {all:?} in {:?}", bench.name, began.elapsed());
            assert!(all.changed > 0, "{}", bench.name);
            wrong += all.wrong.len();
            // In a person's own file a key may stay down at rest: that is turned
            // down and counted, never in a template.
            let at_rest =
                |refused: &&String| bench.name == "the file's" && refused.contains(REST_WITH_KEY);
            wrong += all.refused.len() - all.refused.iter().filter(at_rest).count();
        }
        assert_eq!(wrong, 0);
    });
}

#[test]
fn there_too_does_what_renaming_it_everywhere_does() {
    both(|| {
        for bench in Bench::all() {
            let presses = bench.workflow.exits.iter().filter(|e| e.on == On::Press);
            for exit in presses.step_by(4) {
                let from = exit.keys.clone().unwrap();
                let Ok(one) = bench.put(exit, "f9") else {
                    continue;
                };
                let everywhere = bench.make(&Edit::RenameKey {
                    from: from.clone(),
                    to: "f9".to_string(),
                });
                let undo = Edit::Replace {
                    workflow: super::super::with_origins(&bench.workflow, &bench.lists).to_json(),
                    entries: Vec::new(),
                    follows: false,
                    noted: Default::default(),
                };
                let there_too = Edit::RenameInstead {
                    undo: Box::new(undo),
                    from,
                    to: "f9".to_string(),
                };
                let context = EditContext {
                    checks: bench.checks.clone(),
                    lists: &bench.lists,
                };
                let instead = apply(&one.workflow, &there_too, &context);
                let workflow = |made: Result<Edited, Refused>| made.map(|made| made.workflow);
                assert_eq!(workflow(instead), workflow(everywhere), "{}", bench.name);
            }
        }
    });
}

// ---- At random ---------------------------------------------------------------

/// Some box of some workflow on some key, and each way played: at every
/// `step`th workflow `turns` times. How long it took is printed: seven seconds
/// of work for the short one, however long they are beside a build.
fn whatever_box_gets_whatever_key(step: usize, turns: usize) {
    both(|| {
        let began = Instant::now();
        let mut numbers = Numbers(0x5eed_0797);
        let (mut made, mut refused) = (0, 0);
        for mut bench in Bench::every(step) {
            let first = bench.workflow.clone();
            for turn in 0..turns {
                // Up to three changes, one after the other.
                if turn % 3 == 0 {
                    bench.workflow = first.clone();
                }
                let of_keys: Vec<Exit> = {
                    let exits = bench.workflow.exits.iter();
                    exits.filter(|e| is_on_a_key(e)).cloned().collect()
                };
                let exit = &of_keys[numbers.below(of_keys.len())];
                let old = exit.keys.clone().unwrap();
                let new = KEYS[numbers.below(KEYS.len())];
                if identical_press(&old, new) {
                    continue;
                }
                let name = format!("{}, {} ({:?} {old}) on {new}", bench.name, exit.id, exit.on);
                let after = match bench.put(exit, new) {
                    Ok(after) => after.workflow,
                    Err(why) => {
                        let known = [
                            "key-in-state:",
                            "key-still-down:",
                            "breaks:",
                            "several-presses:",
                        ];
                        let is = known.iter().any(|code| why.code.starts_with(code));
                        assert!(is, "{name}: {}", why.code);
                        refused += 1;
                        continue;
                    }
                };
                made += 1;
                nothing_impossible(&bench.workflow, &after, &bench.checks, &name);
                let moved = moved(&bench.workflow, &after);
                assert!(moved.is_empty(), "{name}: {moved:?}");
                let changed = pressed_otherwise(&bench.workflow, &after);
                assert!(!changed.is_empty(), "{name}");
                let workflows = (&bench.workflow, &after);
                alike(workflows, new, &changed, (30, 14), &mut numbers, &name);
                bench.workflow = after;
            }
        }
        let took = began.elapsed();
        eprintln!("{made} changes made, {refused} refused, in {took:?}");
        assert!(made > refused, "{made} made, {refused} refused");
    });
}

#[test]
fn whatever_box_gets_whatever_key_only_its_way_answers_otherwise() {
    whatever_box_gets_whatever_key(5, 4);
}

/// The same at every workflow.
#[test]
#[ignore = "takes minutes"]
fn whatever_box_gets_whatever_key_at_length() {
    whatever_box_gets_whatever_key(1, 40);
}
