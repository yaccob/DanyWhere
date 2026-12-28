//! The evaluator of the rules (`workflow::evaluator`) beside the run the app
//! has today (`workflow::run`), over the sequences of keys of
//! `workflow_proof_tests.rs`: every one a hand can make up to a length, for
//! the factory's keys of each system, the user's, every settings file's and
//! lists made at random. Around both stands what the workflow leaves to
//! whoever runs it, decided alike (`workflow_runner_tests.rs`): which keys
//! the system registers, and Escape.
//!
//! A sequence both come to the same with counts as alike; one they differ in
//! is meant to, or fails the test: other keys than the instruction's the run
//! takes with the modifiers of an earlier combination still down for other
//! combinations, by the rules they are the same (↩ pressed while ⇧Space is
//! down is ↩, whatever its exit does). That is left out of the evaluator on
//! request, so that a sequence counts as meant to differ only where leaving it
//! out makes both alike.

use super::super::runner::did_of;
use super::*;
use crate::workflow::evaluator::{Evaluator, Happening, Place};
use crate::workflow::keys_at::StatePhase;
use crate::workflow::{Action, Exit, Made, On, OTHER_KEY};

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
    /// Without what is meant to differ.
    as_today: bool,
}

impl ByRules<'_> {
    fn happens(&mut self, event: Happening, ms: u64) {
        let only_an_instruction = |exit: &Exit| {
            let named = exit.keys.as_deref().unwrap_or_default();
            let Happening::Press(combo) = &event else {
                return false;
            };
            let mut steps = exit.steps.iter();
            self.as_today
                && named != OTHER_KEY
                && !crate::key_sides::same_press(named, combo)
                && !steps.any(|step| step.action == Action::StartInstruction)
        };
        let place = &self.place;
        let evaluator = self.evaluator;
        let answer = evaluator.step_without(place, &event, ms, only_an_instruction);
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

/// At most this many sequences per case, as [`ALWAYS`]; that many with
/// `DANYWHERE_RULES_SEQUENCES` set, which takes minutes.
const USUALLY: [usize; 2] = [2_000, 200];

#[test]
fn the_evaluator_comes_to_what_the_run_comes_to_or_is_meant_not_to() {
    let long = std::env::var_os("DANYWHERE_RULES_SEQUENCES").is_some();
    let mut sequences = 0;
    let mut meant = 0;
    let mut differ: Vec<String> = Vec::new();
    for case in cases() {
        let values = std::slice::from_ref(&case.values);
        let workflows = workflows_of(values, case.platform, case.library);
        let made = &workflows[0];
        let combos = combinations(&case.values, case.platform);
        let most = if long { ALWAYS } else { USUALLY };
        let length = length_within(&combos, most[usize::from(!case.main)]);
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
                as_today: false,
            },
        )];
        each_sequence(&combos, length, &mut |keys| {
            sequences += 1;
            runs.truncate(keys.len());
            let (mut run, mut rules) = runs.last().unwrap().clone();
            run.feed(*keys.last().unwrap());
            rules.feed(*keys.last().unwrap());
            let (by_run, by_rules) = (run.finished(), rules.finished());
            runs.push((run, rules));
            if by_run == by_rules {
                return;
            }
            let mut as_today = ByRules {
                as_today: true,
                ..runs[0].1.clone()
            };
            keys.iter().for_each(|key| as_today.feed(*key));
            if as_today.finished() == by_run {
                meant += 1;
                return;
            }
            let text = |did: &[Did]| did.iter().map(did_text).collect::<Vec<_>>().join(", ");
            let keys: Vec<String> = keys.iter().map(key_text).collect();
            differ.push(format!(
                "{}: {}\n    run:   {}\n    rules: {}",
                case.name,
                keys.join(", "),
                text(&by_run),
                text(&by_rules)
            ));
        });
    }
    eprintln!(
        "{sequences} sequences, {meant} meant to differ, {} not",
        differ.len()
    );
    differ.sort_by_key(String::len);
    let shown = &differ[..differ.len().min(40)];
    assert!(differ.is_empty(), "{}", shown.join("\n"));
}
