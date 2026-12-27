//! The evaluator of the rules (`workflow::evaluator`) beside the run the app
//! has today (`workflow::run`), over the sequences of keys of
//! `workflow_proof_tests.rs`: every one a hand can make up to a length, for
//! the factory's keys of each system, the user's, every settings file's and
//! lists made at random. Around both stands what the workflow leaves to
//! whoever runs it, decided alike (`workflow_runner_tests.rs`): which keys
//! the system registers, and Escape.
//!
//! A sequence both come to the same with counts as alike; one they differ in
//! is meant to, by one of the reasons of [`MEANT`], or fails the test.

use super::super::runner::did_of;
use super::*;
use crate::workflow::evaluator::{Evaluator, Happening, Place};
use crate::workflow::keys_at::StatePhase;
use crate::workflow::{Made, On, OTHER_KEY};

/// What a dictation does otherwise once the evaluator runs it, each with how
/// to tell it from the keys.
const MEANT: [(&str, fn(&Seen) -> bool); 1] = [(
    "a modifier pressed for the new combination makes it another one",
    fresh_modifier,
)];

/// The run takes a key that goes on to the instruction with the modifiers of
/// any key that holds a recording, whether a finger is still on them or not.
/// The rules take it so only with modifiers down since an earlier
/// combination: ⌃⇥ pressed anew is the app's in front.
fn fresh_modifier(seen: &Seen) -> bool {
    let modifiers = |combo: &'static str| -> Vec<&'static str> {
        let mut parts: Vec<&str> = combo.split('+').collect();
        parts.pop();
        parts
    };
    let mut down: Vec<&str> = Vec::new();
    seen.keys.iter().any(|key| {
        let Key::Down(_, combo) = key else {
            return false;
        };
        let now = modifiers(combo);
        let fresh = now.iter().any(|one| !down.contains(one));
        down = now;
        fresh
    })
}

/// A sequence with what both came to.
struct Seen<'k> {
    keys: &'k [Key],
    run: Vec<Did>,
    rules: Vec<Did>,
}

/// The evaluator with the system's registration around it, as [`Runner`] has
/// the run; cloned, it goes on from where it is.
#[derive(Clone)]
struct ByRules<'w> {
    made: &'w Made,
    evaluator: &'w Evaluator,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    place: Place,
    did: Vec<Did>,
}

impl ByRules<'_> {
    fn happens(&mut self, event: Happening, ms: u64) {
        let answer = self.evaluator.step(&self.place, &event, ms);
        assert_eq!(answer.refused, None);
        for id in &answer.taken {
            let mut exits = self.made.workflow.exits.iter();
            let exit = exits.find(|exit| exit.id == *id).unwrap();
            self.did.extend(did_of(self.made, exit));
        }
        self.place = answer.place;
    }

    fn takes_any_key(&self) -> bool {
        let mut exits = self.made.workflow.exits_from(self.place.state);
        exits.any(|exit| exit.on == On::Press && exit.keys.as_deref() == Some(OTHER_KEY))
    }

    fn reported(&self, combo: &str) -> bool {
        self.takes_any_key()
            || crate::workflow::registration::registered_in(
                &self.made.workflow,
                self.place.state,
                self.platform,
                self.library,
            )
            .iter()
            .any(|registered| crate::key_sides::identical_press(&registered.combo, combo))
    }

    fn tap(&mut self, key: &str, ms: u64) {
        if self.takes_any_key() {
            self.happens(Happening::Press(key.to_string()), ms);
            self.happens(Happening::Release(key.to_string()), ms);
        }
    }

    fn feed(&mut self, key: Key) {
        self.happens(Happening::TimePassed, key.at());
        match key {
            Key::Down(ms, combo) if self.reported(combo) => {
                self.happens(Happening::Press(combo.to_string()), ms);
            }
            Key::Down(..) => {}
            Key::Up(ms, combo) => self.happens(Happening::Release(combo.to_string()), ms),
            Key::Command(ms, name) => self.happens(Happening::Command(name.to_string()), ms),
            Key::Escape(ms) => match self.evaluator.records(self.place.state) {
                StatePhase::Text | StatePhase::Instruction => {
                    self.did.push(Did::Cancel);
                    self.happens(Happening::Cancel, ms);
                }
                StatePhase::Secret => self.tap("escape", ms),
                StatePhase::Idle => {}
            },
            Key::Other(ms) => self.tap("f20", ms),
            Key::Switch(..) => unreachable!("one profile"),
        }
    }

    fn finished(&self) -> Vec<Did> {
        let mut run = self.clone();
        run.happens(Happening::TimePassed, u64::MAX);
        run.did
    }
}

#[test]
fn the_evaluator_comes_to_what_the_run_comes_to_or_is_meant_not_to() {
    let mut sequences = 0;
    let mut meant = [0usize; MEANT.len()];
    let mut differ: Vec<String> = Vec::new();
    for case in cases() {
        let values = std::slice::from_ref(&case.values);
        let workflows = workflows_of(values, case.platform, case.library);
        let made = &workflows[0];
        let combos = combinations(&case.values, case.platform);
        let length = length_within(&combos, ALWAYS[usize::from(!case.main)]);
        let evaluator = Evaluator::of(&made.workflow);
        // How far both are after each key of the sequence made just now.
        let mut runs = vec![(
            Runner::starting(&workflows, case.platform, case.library),
            ByRules {
                made,
                evaluator: &evaluator,
                platform: case.platform,
                library: case.library,
                place: Place::rest(),
                did: Vec::new(),
            },
        )];
        each_sequence(&combos, length, &mut |keys| {
            sequences += 1;
            runs.truncate(keys.len());
            let (mut run, mut rules) = runs.last().unwrap().clone();
            run.feed(*keys.last().unwrap());
            rules.feed(*keys.last().unwrap());
            let seen = Seen {
                keys,
                run: run.finished(),
                rules: rules.finished(),
            };
            runs.push((run, rules));
            if seen.run == seen.rules {
                return;
            }
            if let Some(why) = MEANT.iter().position(|(_, is)| is(&seen)) {
                meant[why] += 1;
            } else {
                let text = |did: &[Did]| did.iter().map(did_text).collect::<Vec<_>>().join(", ");
                let keys: Vec<String> = seen.keys.iter().map(key_text).collect();
                differ.push(format!(
                    "{}: {}\n    run:   {}\n    rules: {}",
                    case.name,
                    keys.join(", "),
                    text(&seen.run),
                    text(&seen.rules)
                ));
            }
        });
    }
    eprintln!("{sequences} sequences, {} differ unmeant", differ.len());
    for ((name, _), count) in MEANT.iter().zip(meant) {
        eprintln!("meant: {name}: {count}");
    }
    differ.sort_by_key(String::len);
    let shown = &differ[..differ.len().min(40)];
    assert!(differ.is_empty(), "{}", shown.join("\n"));
    assert!(meant.iter().all(|count| *count > 0), "{meant:?}");
}
