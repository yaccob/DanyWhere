//! The dictation run by the workflow's rules alone: a thin shell around
//! four parts, each with one question of its own, which decides nothing
//! itself.
//!
//! ```text
//! what the system reports  -> key_reports         -> a key pressed, held, let go of
//! that, or a command       -> workflow::evaluator -> the state after it, and its actions
//! the actions              -> workflow::orders    -> what is carried out now, what waits
//! an order                 -> workflow::decide    -> the coordinator's Effect, by its name
//! ```
//!
//! It takes what the coordinator takes ([`Heard`]) and hands out the same
//! [`Effect`]s, so whoever carries them out ([`EffectRunner`]) needs to know
//! of no change. No clock runs here: the caller says when something happened
//! and asks again at [`ByRules::next_due`].
//!
//! For now it only reckons beside the coordinator ([`beside`]), which
//! decides: it hears the same events, is never asked by it and never asks
//! it, and where the two come to something else the log says so.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use log::{debug, info};

use super::*;
use crate::key_reports::{
    Again, Down, KeyEvent, KeyOn, KeyReports, LostRelease, Repeat, Report, What, GRACE_MS,
    TAKEN_EVERY_MS,
};
use crate::workflow::complete::as_it_runs;
use crate::workflow::decide::{of_exit, own_binding, Decision};
use crate::workflow::evaluator::{Act, Answer, Evaluator, Happening, NextHold, Place};
use crate::workflow::orders::{
    Actions, DictationNr, Meets, Order, Orders, Recorder, Recording, Source,
};
use crate::workflow::stored::what_runs;
use crate::workflow::{
    from_lists, phases_of, Action, Exit, Kept, Made, On, Phases, Step as WorkflowStep, Trigger,
    OTHER_KEY,
};

pub(super) mod beside;
pub(super) mod control;
pub(super) mod decided_by;
mod late;
mod lost;
mod next;
use super::clock::RunClock;
use late::Past;

mod outside;
use outside::Own;
mod switch;
use switch::{at_the_origin, Homes};
mod tells;

/// What it hears, beside the workflow whose keys apply
/// ([`ByRules::follows`]).
#[derive(Debug, Clone)]
pub(super) enum Heard {
    /// A key's edge, or what the keyboard library made of a key held back.
    Key {
        keys: String,
        what: What,
    },
    /// A command from outside, as the app read it in the profile in front.
    Command(crate::workflow::commands::Command),
    /// A toggle of DanyWhere's own field, or a service that starts a
    /// recording: it belongs to no workflow, and `ends` says how the toggle
    /// ends what runs; none where it only starts.
    Own {
        binding_id: String,
        ends: Option<EndChoice>,
    },
    /// A service ends what records, with this end where it has one.
    Finish(Option<EndChoice>),
    /// A person cancels.
    Cancel,
    /// A person asks for the way back to rest.
    ToRest,
    /// The dictation at work is worked through; where that is said, the one
    /// of this recording session.
    Worked(Option<u64>),
    /// The start carried out last didn't begin.
    Failed,
    /// The recording couldn't be cut to its instruction.
    NotCut,
    /// The text of the dictation at work is put in from now on, and one of
    /// those was.
    Inserting,
    Inserted,
    /// Only time passed.
    Nothing,
}

impl Heard {
    /// What `command` says, with the moment a key moved where it is one.
    fn of(command: &Command) -> (Self, Option<Instant>) {
        let key = |keys: &str, is_pressed: bool, held_back: bool| {
            let what = match is_pressed {
                true => What::Down(Down {
                    repeat: Repeat::Unknown,
                    held_back,
                    hold_reported: held_back,
                }),
                false => What::Up,
            };
            Self::Key {
                keys: keys.to_string(),
                what,
            }
        };
        let own = |binding_id: &String, ends: Option<&EndChoice>| Self::Own {
            binding_id: binding_id.clone(),
            ends: ends.cloned(),
        };
        match command {
            Command::Input(input) => {
                let heard = match &input.external {
                    Some(External::Command(command)) => Self::Command(command.clone()),
                    Some(External::Own(end)) => own(&input.binding_id, Some(end)),
                    None => key(&input.hotkey_string, input.is_pressed, false),
                };
                (heard, Some(input.received_at))
            }
            Command::TapThrough { input, phase } => {
                let keys = &input.hotkey_string;
                let heard = match phase {
                    TapThroughPhase::Pressed => key(keys, true, true),
                    TapThroughPhase::Held => Self::Key {
                        keys: keys.clone(),
                        what: What::Held,
                    },
                    TapThroughPhase::Released | TapThroughPhase::Tapped => key(keys, false, true),
                };
                (heard, Some(input.received_at))
            }
            Command::EndKey {
                key: keys,
                is_pressed,
                received_at,
                ..
            }
            | Command::InstructionKey {
                key: keys,
                is_pressed,
                received_at,
                ..
            } => (key(keys, *is_pressed, false), Some(*received_at)),
            Command::StartLocked { binding_id } => (own(binding_id, None), None),
            Command::Finish { end } => (Self::Finish(end.clone()), None),
            Command::InsertRecording { .. } => (Self::Finish(Some(EndChoice::AsSpoken)), None),
            Command::Cancel => (Self::Cancel, None),
            Command::ToRest => (Self::ToRest, None),
            Command::ProcessingFinished => (Self::Worked(None), None),
            Command::ProcessingFinishedOf(session) => (Self::Worked(Some(*session)), None),
            Command::Inserting => (Self::Inserting, None),
            Command::Inserted => (Self::Inserted, None),
            Command::FlowStep(_) | Command::WorkflowChanged => (Self::Nothing, None),
        }
    }
}

/// A workflow as it runs.
#[derive(Debug)]
struct Ready {
    kept: Arc<Kept>,
    /// It, complete: every key that goes down comes up before rest. Where it
    /// can't be read, the one the four lists of keys make.
    whole: Made,
    /// What happens in it.
    evaluator: Evaluator,
    /// What can be recorded in the states of [`Self::whole`].
    phases: Phases,
    /// Where a recording can be in it ([`switch`]), worked out once asked.
    places: OnceLock<Vec<Place>>,
}

impl Ready {
    /// None for one with an error of which nobody says what it was made with.
    fn of(kept: &Arc<Kept>) -> Option<Self> {
        let (made, runnable) = if kept.runs {
            (kept.made.clone(), kept.runnable.clone())
        } else {
            let (hold_ms, platform, library) = kept.made_with?;
            let lists = from_lists(&kept.values, hold_ms, platform, library);
            let (made, runnable) = what_runs(lists);
            (made, Arc::new(runnable))
        };
        let whole = Made {
            workflow: as_it_runs(&made.workflow),
            ..made
        };
        Some(Self {
            kept: kept.clone(),
            phases: phases_of(&whole.workflow),
            evaluator: Evaluator::of(&whole.workflow).where_they_run(runnable),
            whole,
            places: OnceLock::new(),
        })
    }

    /// The exit of the key `name` (`Trigger::name`), an exit's id for its first.
    fn exit(&self, name: &str) -> Option<Trigger<'_>> {
        self.whole.workflow.trigger(name)
    }

    /// The binding a recording `exit` starts runs under.
    fn starts(&self, exit: &Exit) -> Option<String> {
        let mut decided = self.decided(exit).into_iter();
        decided.find_map(|decision| match decision {
            Decision::Start { binding_id }
            | Decision::StartSecret { binding_id }
            | Decision::StartInstruction { binding_id } => Some(binding_id),
            _ => None,
        })
    }

    /// What `exit` is in the coordinator's terms.
    fn decided(&self, exit: &Exit) -> Vec<Decision> {
        of_exit(&self.whole, exit).unwrap_or_else(|unnamed| {
            info!("The workflow's exit {} stands for no entry", unnamed.exit);
            Vec::new()
        })
    }
}

/// The recording that runs.
#[derive(Debug, Clone)]
struct Runs {
    nr: DictationNr,
    binding_id: String,
    /// Nothing shows yet.
    hidden: bool,
    /// The workflow whose keys applied as it began, of the profile the
    /// dictation is of, though it waited in another one: an end is said in its
    /// ids, since the dictation's end looks it up there.
    began: Arc<Kept>,
    /// A key asked for it, no command.
    by_key: bool,
    /// Letting go of what was down as it began ends it; else it was locked
    /// from the start, whatever another key does.
    held: bool,
    /// It waited for the dictation before it.
    waited: bool,
}

/// The run.
#[derive(Debug, Clone)]
pub(super) struct ByRules {
    ready: Option<Arc<Ready>>,
    /// The layer (`default` or a profile's id) it is of.
    layer: Option<String>,
    place: Place,
    /// Where the other workflows are, and which one's keys apply.
    homes: Homes,
    /// The workflow the start that waits was asked for in.
    asked_in: Option<Arc<Ready>>,
    /// The recording waited, and its key is down since: the workflow it was
    /// asked for in decides until that is up.
    held_since_it_waited: bool,
    /// The recording that belongs to no workflow.
    own: Option<Own>,
    /// What this press may do where it has no exit: end a recording whose
    /// end keys another app holds back (`key_lock`).
    way_out: bool,
    reports: KeyReports,
    orders: Orders,
    runs: Option<Runs>,
    /// Where the run was before the exit that cut the recording to its
    /// instruction: back there where the cut fails.
    before_cut: Option<Place>,
    /// Where the run was before the last hold time that only led on, and where
    /// that led: back there where the key is pressed anew ([`lost`]).
    before_hold: Option<(Place, Place)>,
    /// The dictation that is worked on.
    at_work: Option<DictationNr>,
    /// Its recording session, where whoever stopped it said so.
    session: Option<u64>,
    /// Those whose text is put in now.
    inserting: Vec<DictationNr>,
    /// The keys down that the keyboard library holds back from the app in
    /// front, and measures itself.
    held_back: Vec<String>,
    /// The library reported the hold of a key whose recording is secret still.
    held_unseen: bool,
    clock: RunClock,
    now_ms: u64,
    /// How often the net caught something ([`outside`]).
    pub(super) torn: u32,
    /// What was heard since a key that is down went down ([`late`]).
    past: Option<Arc<Past>>,
}

impl Default for ByRules {
    fn default() -> Self {
        Self {
            ready: None,
            layer: None,
            place: Place::rest(),
            homes: Homes::default(),
            asked_in: None,
            held_since_it_waited: false,
            own: None,
            way_out: false,
            reports: KeyReports::new(LostRelease::ReleaseFirst),
            orders: Orders::default(),
            runs: None,
            before_cut: None,
            before_hold: None,
            at_work: None,
            session: None,
            inserting: Vec::new(),
            held_back: Vec::new(),
            held_unseen: false,
            clock: RunClock::default(),
            now_ms: 0,
            torn: 0,
            past: None,
        }
    }
}

impl ByRules {
    /// [`Self::hears`] of what came in time.
    fn hear(&mut self, heard: Heard, at: Instant) -> Vec<Effect> {
        let at_ms = self.ms(at);
        self.now_ms = at_ms.max(self.now_ms);
        // A cut that fails says so at once.
        if !matches!(heard, Heard::NotCut) {
            self.before_cut = None;
        }
        let mut effects = Vec::new();
        match heard {
            Heard::Key { keys, mut what } => {
                if let What::Down(down) = &mut what {
                    // The library holds nothing back while a recording shows,
                    // and measures nothing: it reports the hold with the press.
                    if self.phase().records_shown() {
                        (down.held_back, down.hold_reported) = (false, false);
                    }
                    self.reports.heard_until(at_ms);
                    self.follows_the_end(&keys, &mut effects);
                    // Also as part of another combination, which the library
                    // may not hold back.
                    let is_it = |held: &String| crate::workflow::keys::same_key(held, &keys);
                    self.held_back.retain(|held| !is_it(held));
                    if down.hold_reported {
                        self.held_back.push(keys.clone());
                    }
                }
                self.held_unseen =
                    what == What::Held || (self.held_unseen && !matches!(what, What::Down(_)));
                let again = match what {
                    What::Down(_) => self.pressed_again(&keys, &mut effects),
                    _ => Again::HeldOn,
                };
                let report = Report {
                    keys,
                    at_ms,
                    what,
                    own: false,
                };
                self.reports.press(report, again);
                self.keys(&mut effects);
            }
            heard => {
                self.keys(&mut effects);
                self.other(heard, &mut effects);
            }
        }
        self.way_out = false;
        self.applies(None);
        effects
    }

    /// When to ask again where nothing is heard before. A hold time that only
    /// leads on is asked for a release's grace later: the release that came
    /// before it may still be on its way here, and it counts at its own time.
    pub(super) fn next_due(&self) -> Option<Instant> {
        let released = self.reports.next_due(|_| None);
        let held = self.next_hold().map(|next| {
            let does = self
                .answer_at(next.at_ms)
                .is_some_and(|answer| !answer.acts.is_empty());
            next.at_ms + if does { 0 } else { GRACE_MS }
        });
        let due = released.into_iter().chain(held).min()?;
        self.clock.at(due)
    }

    /// What only time does by `at_ms`.
    fn answer_at(&self, at_ms: u64) -> Option<Answer> {
        let ready = self.ready.as_ref()?;
        let time = Happening::TimePassed;
        Some(ready.evaluator.step(&self.place, &time, at_ms))
    }

    /// Whether a recording runs or waits, by the state.
    fn records(&self) -> bool {
        self.ready.is_some() && self.place.records()
    }

    /// The dictation's phase as it is published; the step of its processing
    /// and the texts put in aren't told here.
    pub(super) fn phase(&self) -> DictationPhase {
        match self.orders.recorder() {
            Recorder::Records(_) => DictationPhase::Recording {
                locked: self.is_locked(),
                shown: !self.runs.as_ref().is_some_and(|runs| runs.hidden),
            },
            Recorder::Waits(_) | Recorder::Nothing if self.orders.at_work() => {
                DictationPhase::Processing {
                    step: FlowStep::Transcribing,
                    cancelled: false,
                }
            }
            Recorder::Waits(_) | Recorder::Nothing => DictationPhase::Idle,
        }
    }

    /// Whether the recording outlives the key that began it, whatever another
    /// one does (an instruction key that holds it on).
    fn is_locked(&self) -> bool {
        let held = self.runs.as_ref().is_some_and(|runs| runs.held);
        let is_down = self.place.down.iter().any(|down| down.began);
        !(held && is_down)
    }

    /// Whether a key holds the recording: letting go of the keys down, now
    /// or once their hold times passed, ends it.
    fn is_held(&self) -> bool {
        let ready = self.ready.as_ref();
        ready.is_some_and(|ready| ready.is_held(&self.place, false))
    }

    /// The state it is in, one that only waits for a release too.
    #[cfg(test)]
    pub(super) fn state(&self) -> u32 {
        self.place.state
    }

    /// Where it is, in words without a key's name.
    pub(super) fn whereabouts(&self) -> String {
        format!(
            "state {}, {} key(s) down, {:?}",
            self.place.state,
            self.place.down.len(),
            self.orders.recorder()
        )
    }

    fn ms(&mut self, at: Instant) -> u64 {
        self.clock.ms(at)
    }

    fn next_hold(&self) -> Option<NextHold> {
        let evaluator = &self.ready.as_ref()?.evaluator;
        let left_out = |exit: Trigger| self.leaves_out(exit);
        let now = evaluator.step_without(&self.place, &Happening::TimePassed, 0, left_out);
        now.next_hold
    }

    /// Whether `exit` is as if it weren't drawn while a start waits.
    fn leaves_out(&self, exit: Trigger) -> bool {
        self.orders.meets(&self.actions(exit)) == Meets::LeftOut
    }

    /// The hold time the state waits for with `keys`, from their press.
    fn hold_ms(&self, keys: &str) -> Option<u64> {
        let next = self.next_hold()?;
        let same = |a: &str| crate::workflow::keys::same_key(a, keys);
        let down = self.place.down.iter().find(|down| same(&down.keys))?;
        same(&next.keys).then(|| next.at_ms.saturating_sub(down.since_ms))
    }

    /// The keys' events that are due.
    fn keys(&mut self, effects: &mut Vec<Effect>) {
        loop {
            let mut reports = self.reports.clone();
            let event = reports.next(self.now_ms, |keys| self.hold_ms(keys));
            self.reports = reports;
            let Some(KeyEvent {
                on, keys, at_ms, ..
            }) = event
            else {
                break;
            };
            let happened = match on {
                KeyOn::Press if self.is_held_back(&keys) => Happening::PressHeldBack(keys),
                KeyOn::Press => Happening::Press(keys),
                KeyOn::Hold => Happening::Hold(keys),
                KeyOn::Release => Happening::Release(keys),
                KeyOn::Again => {
                    self.counts_anew(&keys, at_ms);
                    continue;
                }
            };
            if self.own.is_some() && self.key_in_own(&happened, at_ms, effects) {
                continue;
            }
            self.happens(&happened, at_ms, effects);
        }
        // A hold time that passed while its exit was left out counts once it
        // isn't, though the key says nothing more; not before a release that
        // may have come first.
        let settled = self.reports.next_due(|_| None).is_none();
        let due = |next: NextHold| next.at_ms <= self.now_ms;
        if settled && self.next_hold().is_some_and(due) {
            self.happens(&Happening::TimePassed, self.now_ms, effects);
        }
    }

    fn other(&mut self, heard: Heard, effects: &mut Vec<Effect>) {
        let now = self.now_ms;
        match heard {
            Heard::Command(_) if self.own.is_some() => {}
            Heard::Command(command) => self.command(&command, effects),
            Heard::Own { binding_id, ends } => self.own(binding_id, ends, effects),
            Heard::Finish(end) => self.finish(end, effects),
            Heard::Cancel => self.cancel(effects),
            Heard::ToRest => {
                // A start that waits is taken back with it.
                if matches!(self.orders.recorder(), Recorder::Waits(_)) {
                    self.orders.give_up_waiting();
                    self.happens(&Happening::Fail, now, effects);
                }
                self.own.take_if(|own| own.binding_id().is_none());
                self.happens(&Happening::Reset, now, effects);
            }
            // One that comes while nothing is worked on is of a dictation from
            // before a crash, and ends nothing.
            Heard::Worked(of) if of.is_some_and(|of| self.session.is_some_and(|at| at != of)) => {
                debug!("The end of an older dictation ends nothing");
            }
            Heard::Worked(_) => {
                self.session = None;
                if let Some(nr) = self.at_work.take() {
                    let orders = self.orders.worked(nr);
                    self.held_since_it_waited = !orders.is_empty();
                    self.carry_out(orders, now, effects);
                    // Nothing was recorded until now.
                    if let Some(runs) = &mut self.runs {
                        runs.waited = true;
                    }
                }
                self.begin_own(effects);
            }
            Heard::Failed => {
                if self.own.take().is_some() {
                    self.runs = None;
                    self.orders.cancel();
                } else if let Some(runs) = self.runs.take() {
                    self.orders.broke_off(runs.nr);
                    self.happens(&Happening::Fail, now, effects);
                }
            }
            Heard::NotCut if self.own.is_some() => {
                let nr = self.own.as_mut().and_then(Own::not_cut);
                nr.into_iter().for_each(|nr| self.orders.not_cut(nr));
            }
            Heard::NotCut => {
                if let Some(runs) = &self.runs {
                    self.orders.not_cut(runs.nr);
                    if let Some(place) = self.before_cut.take() {
                        self.stands_at(place);
                    }
                }
            }
            Heard::Inserting => {
                if let Some(nr) = self.at_work {
                    self.orders.inserting(nr);
                    self.inserting.push(nr);
                }
            }
            Heard::Inserted => {
                if !self.inserting.is_empty() {
                    self.orders.inserted(self.inserting.remove(0));
                }
            }
            Heard::Key { .. } | Heard::Nothing => {}
        }
    }

    /// `event` happens in the workflow at `at_ms`.
    fn happens(&mut self, event: &Happening, at_ms: u64, effects: &mut Vec<Effect>) {
        // While a start waits nothing is recorded yet, and the keys are those of
        // where it was asked for (`needs`): one that another key's press makes a
        // tap, as the library says next (`made_it_a_tap`), is up before that press.
        if let Some(keys) = pressed(event).and_then(|keys| self.made_a_tap(keys)) {
            self.happens(&Happening::Release(keys), at_ms, effects);
        }
        self.waits_no_more_for(event);
        let Some(ready) = self.ready.clone() else {
            // Whoever cancels is heard before any key was, too.
            if *event == Happening::Cancel {
                let orders = self.orders.cancel();
                self.carry_out(orders, at_ms, effects);
            }
            return;
        };
        self.homes.hears(event, at_ms);
        let evaluator = &ready.evaluator;
        let left_out = |exit: Trigger| self.leaves_out(exit);
        let mut answer = evaluator.step_without(&self.place, event, at_ms, left_out);
        let breaks_off = |id: &String| {
            let exit = ready.exit(id);
            exit.is_some_and(|exit| self.orders.meets(&self.actions(exit)) == Meets::BreaksOff)
        };
        if answer.taken.iter().any(breaks_off)
            || (answer.does_nothing_at(&self.place)
                && pressed(event).is_some_and(|keys| self.takes_back(&ready, keys)))
        {
            self.orders.give_up_waiting();
            answer = evaluator.step(&self.place, &Happening::Fail, at_ms);
        }
        if let Some(refused) = &answer.refused {
            info!("The workflow's exit {refused} has a step unknown here");
        }
        let nothing = answer.does_nothing_at(&self.place);
        if pressed(event).is_some() && (nothing || answer.to_app) && self.leaves_by_way_out() {
            self.end_from_outside(EndChoice::InsertOnly, None, effects);
            return;
        }
        let orders = match event {
            // It drops more than the recording.
            Happening::Cancel if answer.taken.is_empty() => self.orders.cancel(),
            _ => self.orders_for(&ready, event, at_ms, &answer.acts),
        };
        let cuts = |order: &Order| matches!(order, Order::Cut { .. });
        if orders.iter().any(cuts) {
            self.before_cut = Some(self.place.clone());
        }
        self.note_hold(&answer);
        self.stands_after(answer);
        self.homes.moved();
        let at = effects.len();
        self.carry_out(orders, at_ms, effects);
        // An end shows what it ends itself (`EffectRunner::stop`), not before:
        // a recording that was secret until then would flash up.
        if let [Effect::Reveal { .. }, Effect::Stop { .. }, ..] = &effects[at..] {
            effects.remove(at);
        }
        self.hold_together(effects);
    }

    /// The key held back that a start waits with, where a press of `keys` makes
    /// it a tap.
    fn made_a_tap(&self, keys: &str) -> Option<String> {
        let waits = matches!(self.orders.recorder(), Recorder::Waits(_));
        let mut down = self.place.down.iter().filter(|_| waits);
        let first = down.find(|down| down.began && down.held_back && !down.held)?;
        let another = !crate::workflow::keys::same_key(&first.keys, keys);
        another.then(|| first.reported.clone())
    }

    /// Whether the keyboard library holds the key of `keys` back from the app
    /// in front, and measures its hold time.
    fn is_held_back(&self, keys: &str) -> bool {
        // An exit names the key without a modifier that is down from before.
        let is_it = |held: &String| crate::workflow::keys::same_key(held, keys);
        self.held_back.iter().any(is_it)
    }

    /// The start that is asked for with the key or the command of `exit` where
    /// nothing is recorded: the binding its recording runs under.
    fn start_of(&self, exit: Trigger) -> Option<String> {
        let ready = self.ready.as_ref()?;
        // Further on than the run is, by the ways that lead there.
        let records = match exit.from == self.place.state {
            true => self.place.records(),
            false => !ready.phases.idle(exit.from),
        };
        if !records {
            return ready.starts(&exit);
        }
        // During a recording the same key means what it does where that came
        // from, which is asked only while one waits.
        if !matches!(self.orders.recorder(), Recorder::Waits(_)) {
            return None;
        }
        let mut exits = ready.whole.workflow.triggers_from(self.place.origin.state);
        let same = |of: &Trigger| {
            of.on == exit.on
                && match (of.keys, exit.keys) {
                    (Some(a), Some(b)) if exit.on == On::Command => a == b,
                    (Some(a), Some(b)) => crate::key_sides::same_press(a, b),
                    _ => false,
                }
        };
        exits.find(same).and_then(|exit| ready.starts(&exit))
    }

    /// Whether a press of `keys`, which does nothing where the run is, takes
    /// the start back that waits: where that was asked for, the press asks for
    /// the same one (`heard_while_waiting`). None does while the key that asked
    /// for it is down and holds it.
    fn takes_back(&self, ready: &Ready, keys: &str) -> bool {
        let mut down = self.place.down.iter();
        let is_held = down.any(|down| ready.evaluator.holds(&self.place, down));
        if !matches!(self.orders.recorder(), Recorder::Waits(_)) || is_held {
            return false;
        }
        let there = at_the_origin(&self.place);
        let exit = ready.evaluator.pressed_exit(&there, keys, |_| false);
        exit.is_some_and(|exit| {
            ready.starts(&exit).is_some() && self.orders.meets(&self.actions(exit)) == Meets::Taken
        })
    }

    /// `exit` with its steps, as the queue takes it.
    fn actions(&self, exit: Trigger) -> Actions {
        let named = exit
            .keys
            .filter(|_| matches!(exit.on, On::Release | On::Time));
        let is_it =
            |keys: &str| named.is_some_and(|one| crate::workflow::keys::same_key(keys, one));
        let down = self.place.down.iter().find(|down| is_it(&down.keys));
        // One that can't be sent leaves it to the exit's.
        let sent = down.filter(|down| crate::end_run::key_of(&down.keys).is_some());
        Actions {
            from: Source {
                layer: self.layer.clone(),
                exit: exit.id.clone(),
                on: exit.on.clone(),
                keys: exit.keys.map(str::to_string),
                pressed: sent.map(|down| down.keys.clone()),
                start: self.start_of(exit),
            },
            steps: exit.steps.clone(),
            at: None,
        }
    }

    /// The orders for `acts`, exit by exit; what stands at no exit is
    /// `event`'s own, which came at `at_ms`.
    fn orders_for(
        &mut self,
        ready: &Ready,
        event: &Happening,
        at_ms: u64,
        acts: &[Act],
    ) -> Vec<Order> {
        let mut orders = Vec::new();
        for acts in acts.chunk_by(|a, b| a.exit == b.exit) {
            let exit = acts[0].exit.as_ref().and_then(|id| ready.exit(id));
            let mut actions = match exit {
                Some(exit) => self.actions(exit),
                None => Actions {
                    from: Source {
                        layer: self.layer.clone(),
                        exit: String::new(),
                        on: On::Unknown("none".to_string()),
                        keys: pressed(event).map(str::to_string),
                        pressed: None,
                        start: None,
                    },
                    steps: Vec::new(),
                    at: None,
                },
            };
            actions.steps = acts.iter().map(|act| act.step.clone()).collect();
            // Whichever key that was, where it can be sent.
            let from = &mut actions.from;
            if from.keys.as_deref() == Some(OTHER_KEY)
                && actions.steps.iter().any(WorkflowStep::presses_its_key)
            {
                let sent = pressed(event).filter(|keys| crate::end_run::key_of(keys).is_some());
                from.keys = sent.map(str::to_string);
            }
            actions.at = self.clock.end_of(at_ms);
            self.asked_in = self.ready.clone();
            orders.extend(self.orders.take(actions));
        }
        orders
    }

    /// `orders` in the coordinator's terms, for what happened at `at_ms`.
    fn carry_out(&mut self, orders: Vec<Order>, at_ms: u64, effects: &mut Vec<Effect>) {
        for order in orders {
            debug!("By the rules: {}", name_of(&order));
            effects.extend(self.effect_of(order, at_ms));
        }
    }

    /// The recording of `binding_id` is cut to the instruction `instruction_id`
    /// where its key was pressed, at `at_ms`, however late that is heard.
    fn cut(&self, binding_id: String, instruction_id: String, at_ms: u64) -> Effect {
        Effect::BeginInstruction {
            binding_id,
            instruction_id,
            pressed_at: self.clock.at(at_ms).unwrap_or_else(Instant::now),
        }
    }

    fn effect_of(&mut self, order: Order, at_ms: u64) -> Option<Effect> {
        if let Order::Cancel(cancelling) = order {
            self.runs = None;
            return Some(Effect::Cancel(cancelling));
        }
        let ready = self.asked_in.clone().or(self.ready.clone())?;
        let decided = |from: &Source| {
            let exit = ready.exit(&from.exit);
            exit.map(|exit| ready.decided(&exit)).unwrap_or_default()
        };
        let binding_id = self.runs.as_ref().map(|runs| runs.binding_id.clone());
        let binding_id = binding_id.unwrap_or_default();
        match order {
            Order::Start {
                nr,
                recording,
                from,
                ..
            } => {
                let started = ready.exit(&from.exit).and_then(|exit| ready.starts(&exit));
                // One that stands for none of the lists' runs by its own name.
                let own = || {
                    ready
                        .exit(&from.exit)
                        .map(|exit| own_binding(&exit))
                        .unwrap_or_default()
                };
                let binding_id = started.unwrap_or_else(own);
                let hotkey_string = from.keys.clone().unwrap_or_default();
                let hidden = recording == Recording::Secret && self.is_held_back(&hotkey_string);
                self.runs = Some(Runs {
                    nr,
                    binding_id: binding_id.clone(),
                    hidden,
                    began: self.homes.applying().unwrap_or(&ready.kept).clone(),
                    by_key: from.on != On::Command,
                    held: self.is_held(),
                    waited: false,
                });
                if recording == Recording::Secret && !hidden {
                    self.place.shows_at_once();
                }
                Some(match recording {
                    Recording::Instruction => Effect::StartInstruction {
                        binding_id,
                        hotkey_string,
                    },
                    Recording::Secret if hidden => Effect::StartSecret {
                        binding_id,
                        hotkey_string,
                    },
                    Recording::Secret | Recording::Text => Effect::Start {
                        binding_id,
                        hotkey_string,
                    },
                })
            }
            Order::Reveal { .. } => {
                let runs = self.runs.as_mut()?;
                std::mem::take(&mut runs.hidden).then_some(Effect::Reveal { binding_id })
            }
            Order::Discard { .. } => {
                let runs = self.runs.take()?;
                Some(if runs.hidden {
                    Effect::DiscardSecret { binding_id }
                } else {
                    Effect::Discard { binding_id }
                })
            }
            Order::Cut { from, .. } => {
                let cut = decided(&from)
                    .into_iter()
                    .find_map(|decision| match decision {
                        Decision::Instruction { id } => Some(id),
                        _ => None,
                    });
                Some(self.cut(binding_id, cut.unwrap_or_default(), at_ms))
            }
            Order::End { nr, from, kept, .. } => {
                let exit = self.followed().zip(Some(from.exit.clone()));
                let began = self.runs.take().map(|runs| runs.began);
                self.at_work = Some(nr);
                let end = decided(&from)
                    .into_iter()
                    .find_map(|decision| match decision {
                        Decision::Stop(end) => Some(end),
                        _ => None,
                    });
                let pressed = from.pressed.or(from.keys).unwrap_or_default();
                let end = end.and_then(|end| match began {
                    Some(began) if !Arc::ptr_eq(&began, &ready.kept) => {
                        crate::end_keys::as_begun(&began.values, &ready.kept.values, &end, &pressed)
                    }
                    _ => Some(end),
                });
                Some(Effect::Stop {
                    binding_id,
                    hotkey_string: pressed,
                    kept,
                    // Whatever is unclear, what was spoken goes in.
                    end: end.unwrap_or(EndChoice::InsertOnly),
                    exit,
                })
            }
            Order::Press { keys } => Some(Effect::PressKeys { keys }),
            // Whoever held the key back hands it on.
            Order::PassKey { .. } | Order::Cancel(_) => None,
        }
    }
}

/// The combination `event` presses.
fn pressed(event: &Happening) -> Option<&str> {
    match event {
        Happening::Press(keys) | Happening::PressAnew(keys) | Happening::PressHeldBack(keys) => {
            Some(keys)
        }
        _ => None,
    }
}

/// `order` for the log, without a key.
fn name_of(order: &Order) -> &'static str {
    match order {
        Order::Start { .. } => "start",
        Order::Reveal { .. } => "reveal",
        Order::Discard { .. } => "discard",
        Order::Cut { .. } => "cut",
        Order::End { .. } => "end",
        Order::PassKey { .. } => "pass the key on",
        Order::Press { .. } => "press a key",
        Order::Cancel(_) => "cancel",
    }
}
