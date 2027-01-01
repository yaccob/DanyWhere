//! The workflow as the app will run it (W5), for the comparison with
//! today's coordinator (`workflow_today_tests.rs`): `workflow::run::step`
//! for each event, at each hold time that passes in between a tick, and
//! around it what the workflow leaves to whoever runs it
//! (`workflow.rs`, "Outside the workflow"), as this file decides it:
//!
//! - a press reaches the workflow only where the system registers its
//!   combination in the circle the run is in
//!   (`workflow::registration::registered_in`), or where the circle takes
//!   any other key (a secret recording, whose key handy-keys holds back
//!   and so sees every key); a release only where its press did;
//! - Escape is the cancel shortcut while a recording shows (a circle of the
//!   text or of the instruction, `workflow::meaning_of`): the run is at
//!   rest, the keys stay down; in a secret recording it is any other key,
//!   elsewhere nothing;
//! - at a change of the application in front, heard at the next key's
//!   edge as the coordinator hears it, the run goes on in the same
//!   state of the other profile's workflow (`workflow::same_state`); where
//!   that has none (a key down that means nothing there), it goes on in the
//!   workflow it is in, and takes the other one once it is at rest (A239,
//!   4: the recording ends with the end of the profile it began in).
//!
//! What the exits taken start, cut and end is what the app's
//! `workflow::decide` says of them, by the entry of the lists each stands
//! for; what an end does is read from the exit's steps and its rules for
//! the pieces alone ([`super::today::Outcome`]), so that a rule of the
//! workflow that is wrong can't be right through the lists it came from.

use super::today::{key_name, Did, Key, Outcome, Post, HOLD_MS, OTHER};
use crate::append_text::KeyPlatform;
use crate::end_keys::EndChoice;
use crate::profiles::ProfileValues;
use crate::settings::KeyboardImplementation;
use crate::workflow::decide::{decisions, Decision};
use crate::workflow::run::{next_due, step, Event, Position, Ran};
use crate::workflow::{
    phases_of, Action, Exit, Made, On, Origin, Phase, Workflow, OTHER_KEY, REST,
};

/// The key a tap of another key presses: one no list of the cases names,
/// nor shares a main key with (a settings file holds ⌃⌥⇧X, and a press of
/// X while it is down would be its repeat).
const ANOTHER_KEY: &str = "f20";
/// Escape, as a key that isn't the cancel shortcut.
const ESCAPE: &str = "escape";

/// What `exit` in `made` did, as `workflow::decide` has the app carry it
/// out; every exit of a workflow of lists names what it starts, cuts and
/// ends.
pub(super) fn did_of(made: &Made, exit: &Exit) -> Vec<Did> {
    let decided = decisions(made, &[exit])
        .unwrap_or_else(|unnamed| panic!("exit {} stands for no entry", unnamed.exit));
    decided
        .into_iter()
        .map(|decision| match decision {
            Decision::Discard => Did::Discard,
            Decision::StartSecret { .. } => Did::StartSecret,
            Decision::Reveal => Did::Reveal,
            Decision::Start { .. } => Did::Start,
            Decision::Instruction { .. } => Did::Instruction,
            Decision::PassKey(key) => Did::Pass(if key == OTHER_KEY {
                OTHER.to_string()
            } else {
                key_name(&key)
            }),
            Decision::Stop(_) => Did::End(outcome_of(&made.workflow, exit)),
            Decision::StartInstruction { .. } => {
                panic!(
                    "a workflow of lists starts no instruction at rest: {}",
                    exit.id
                )
            }
        })
        .collect()
}

/// What a recording comes to that `exit` ended in the workflow of `read` while the
/// profile of `front` was in front, which has no circle that means the same: what
/// the same event of the same key ends one as there; a release without one as that
/// of the first hold shortcut there, and without a hold shortcut, like a press, as
/// the press of the first start shortcut (A526, A569, A578). `hold`: the id of that
/// first hold shortcut, which a workflow doesn't say.
fn in_front(read: &Made, exit: &Exit, front: &Made, hold: Option<&str>) -> Outcome {
    let spoken = |made: &Made, one: &Exit| phases_of(&made.workflow).spoken(one.from);
    let here = spoken(read, exit);
    let ends = |one: &Exit| match front.origins.get(&one.id) {
        Some(Origin::Ends(end)) if spoken(front, one) == here => Some(end),
        _ => None,
    };
    let first = |is: &dyn Fn(&Exit, &EndChoice) -> bool| {
        let mut exits = front.workflow.exits.iter();
        exits.find(|one| ends(one).is_some_and(|end| is(one, end)))
    };
    let keys = exit.keys.as_deref().unwrap_or_default();
    let same_key = |one: &Exit| {
        let its = one.keys.as_deref().unwrap_or_default();
        its == keys || (exit.on != On::Command && crate::key_sides::same_press(its, keys))
    };
    let let_go = exit.on == On::Release;
    let first_hold = || first(&|_, end| matches!(end, EndChoice::Held(id) if Some(&**id) == hold));
    let first_start = || first(&|_, end| matches!(end, EndChoice::Start(_)));
    let there = first(&|one, _| one.on == exit.on && same_key(one))
        .or_else(|| first_hold().filter(|_| let_go))
        .or_else(first_start)
        .or_else(first_hold);
    outcome_of(
        &front.workflow,
        there.expect("a profile with a key that ends"),
    )
}

/// What an ending exit does, read from its steps and its pieces.
pub(super) fn outcome_of(workflow: &Workflow, exit: &Exit) -> Outcome {
    let pieces = workflow.pieces_of(exit);
    let post = exit
        .steps
        .iter()
        .find(|step| {
            matches!(
                step.action,
                Action::PostProcess | Action::PostProcessWithInstruction
            )
        })
        .map(|step| Post {
            instruction: step.action == Action::PostProcessWithInstruction,
            prompt: step.prompt_id.clone(),
            earlier: step
                .earlier_dictations
                .unwrap_or(workflow.defaults.earlier_dictations),
            context: pieces.context.along,
        });
    let has = |action: Action| exit.steps.iter().any(|step| step.action == action);
    Outcome {
        post,
        insert: has(Action::Insert) && !has(Action::Clipboard),
        text: exit
            .steps
            .iter()
            .filter(|step| step.action == Action::TypeText)
            .filter_map(|step| step.text.clone())
            .collect(),
        keys: exit
            .steps
            .iter()
            .filter(|step| step.action == Action::SendKey)
            .filter_map(|step| step.key.clone())
            .collect(),
        text_pieces: pieces.text.along,
        text_after: pieces.text.after.name().to_string(),
        context_after: pieces.context.after.name().to_string(),
    }
}

/// A run of workflows with the system's registration around it; cloned, it
/// goes on from where it is.
#[derive(Clone)]
pub(super) struct Runner<'w> {
    workflows: &'w [Made],
    platform: KeyPlatform,
    library: KeyboardImplementation,
    /// The first hold shortcut of each workflow's profile, where they change.
    first_holds: Vec<Option<String>>,
    at: usize,
    /// The workflow to take once the run is at rest: the application in
    /// front changed while a key down meant nothing in its workflow.
    then: Option<usize>,
    /// The application in front changed to the profile of this workflow
    /// since the last key: the app's run hears of it at the next key's
    /// edge (`follow::Follow::offer_at`).
    switched: Option<usize>,
    position: Position,
    did: Vec<Did>,
}

impl<'w> Runner<'w> {
    fn workflow(&self) -> &'w Workflow {
        &self.workflows[self.at].workflow
    }

    fn took(&mut self, ran: Ran<'w>) {
        assert_eq!(ran.refused, None, "an exit with a step unknown here");
        let made = &self.workflows[self.at];
        let front = self
            .then
            .map(|to| (&self.workflows[to], self.first_holds[to].as_deref()));
        for exit in &ran.taken {
            let did = did_of(made, exit).into_iter();
            self.did.extend(did.map(|did| match (did, front) {
                (Did::End(_), Some((front, hold))) => Did::End(in_front(made, exit, front, hold)),
                (did, _) => did,
            }));
        }
        self.position = ran.position;
        if self.position.circle == REST {
            if let Some(to) = self.then.take() {
                self.at = to;
            }
        }
    }

    /// The run goes on in the same state of the workflow of `to`, or, where
    /// that has none, in the one it is in until it is at rest.
    fn switch_to(&mut self, to: usize) {
        let next = &self.workflows[to].workflow;
        match crate::workflow::same_state(self.workflow(), &self.position, next) {
            Some(position) => {
                self.position = position;
                self.at = to;
                self.then = None;
            }
            None => self.then = Some(to),
        }
    }

    fn event(&mut self, event: Event, ms: u64) {
        let ran = step(self.workflow(), &self.position, event, ms);
        self.took(ran);
    }

    /// The hold times that pass by `ms`: one due at `ms` itself comes
    /// before the event at `ms`, as `run::step` plays it for the events it
    /// gets, so Escape, another key and a change of the application in
    /// front, which this file handles, meet the same order.
    fn ticks_by(&mut self, ms: u64) {
        while let Some(due) = next_due(self.workflow(), &self.position).filter(|due| *due <= ms) {
            self.event(Event::Tick, due);
        }
    }

    /// Whether the circle takes any key no other press names.
    fn takes_any_key(&self) -> bool {
        self.workflow()
            .exits_from(self.position.circle)
            .any(|exit| exit.on == On::Press && exit.keys.as_deref() == Some(OTHER_KEY))
    }

    /// Whether a press of `combo` reaches the workflow now.
    fn reported(&self, combo: &str) -> bool {
        self.takes_any_key()
            || crate::workflow::registration::registered_in(
                self.workflow(),
                self.position.circle,
                self.platform,
                self.library,
            )
            .iter()
            .any(|registered| crate::key_sides::identical_press(&registered.combo, combo))
    }

    /// A key no list names pressed and let go of at once.
    fn tap(&mut self, ms: u64, key: &str) {
        if self.takes_any_key() {
            self.event(Event::Press(key), ms);
            self.event(Event::Release(key), ms);
        }
    }

    fn escape(&mut self, ms: u64) {
        let phase = crate::workflow::meaning_of(self.workflow(), &self.position).phase;
        match phase {
            Phase::Text | Phase::Instruction => {
                self.did.push(Did::Cancel);
                self.position.circle = REST;
                if let Some(to) = self.then.take() {
                    self.at = to;
                }
            }
            Phase::Secret => self.tap(ms, ESCAPE),
            Phase::Idle => {}
        }
    }

    /// A change of the application in front since the last edge, heard.
    fn hear_switch(&mut self) {
        if let Some(to) = self.switched.take() {
            self.switch_to(to);
        }
    }

    /// `key` happens; Escape and another key reach the coordinator as no
    /// key's edge, so a change of the application in front isn't heard at
    /// them.
    pub(super) fn feed(&mut self, key: Key) {
        self.ticks_by(key.at());
        match key {
            Key::Down(ms, combo) => {
                // The app's run hears of a change at the next edge that
                // reaches the coordinator: a press registered in the
                // profile switched to.
                if let Some(to) = self.switched {
                    let mut after = self.clone();
                    after.switched = None;
                    after.switch_to(to);
                    if after.reported(combo) {
                        *self = after;
                        self.event(Event::Press(combo), ms);
                    }
                    return;
                }
                if self.reported(combo) {
                    self.event(Event::Press(combo), ms);
                }
            }
            Key::Up(ms, combo) => {
                let down = |runner: &Self| {
                    runner
                        .position
                        .held
                        .iter()
                        .any(|held| crate::key_sides::identical_press(&held.keys, combo))
                };
                // The release of a key no shortcut has is no edge either.
                if down(self) {
                    self.hear_switch();
                }
                if down(self) {
                    self.event(Event::Release(combo), ms);
                }
            }
            Key::Command(ms, name) => {
                self.hear_switch();
                self.event(Event::Command(name), ms);
            }
            // The app's run hears of it at the next key's edge.
            Key::Switch(_, to) => self.switched = Some(to),
            Key::Escape(ms) => self.escape(ms),
            Key::Other(ms) => self.tap(ms, ANOTHER_KEY),
        }
    }
}

impl<'w> Runner<'w> {
    /// A run of `workflows` at rest, the first one's in use.
    pub(super) fn starting(
        workflows: &'w [Made],
        platform: KeyPlatform,
        library: KeyboardImplementation,
    ) -> Self {
        Self {
            workflows,
            platform,
            library,
            first_holds: vec![None; workflows.len()],
            at: 0,
            then: None,
            switched: None,
            position: Position::rest(),
            did: Vec::new(),
        }
    }

    /// What happened, with every hold time that passes after the last key.
    pub(super) fn finished(&self) -> Vec<Did> {
        let mut runner = self.clone();
        runner.ticks_by(u64::MAX);
        runner.did
    }
}

/// What the workflows do with `keys` on `platform` with `library`, the
/// first one's from the start: what happened, with every hold time that
/// passed after the last key.
pub(super) fn run_workflows(
    workflows: &[Made],
    platform: KeyPlatform,
    library: KeyboardImplementation,
    keys: &[Key],
) -> Vec<Did> {
    let mut runner = Runner::starting(workflows, platform, library);
    for key in keys {
        runner.feed(*key);
    }
    runner.finished()
}

/// As [`run_workflows`], with the workflows the lists of `values` make.
pub(super) fn run_profiles(
    values: &[ProfileValues],
    platform: KeyPlatform,
    library: KeyboardImplementation,
    keys: &[Key],
) -> Vec<Did> {
    let workflows = workflows_of(values, platform, library);
    let mut runner = Runner::starting(&workflows, platform, library);
    let first = |one: &ProfileValues| Some(one.hold_keys.first()?.id.clone());
    runner.first_holds = values.iter().map(first).collect();
    for key in keys {
        runner.feed(*key);
    }
    runner.finished()
}

/// The workflows `values`' lists make on `platform` with `library`.
pub(super) fn workflows_of(
    values: &[ProfileValues],
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<Made> {
    values
        .iter()
        .map(|values| crate::workflow::from_lists(values, HOLD_MS, platform, library))
        .collect()
}
