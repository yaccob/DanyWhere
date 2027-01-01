//! The queue of a workflow's actions: the state of a workflow changes at
//! once, and only the steps that start a recording wait, until the
//! dictation before it is worked through.
//!
//! Pure: in go the actions of the exits a run takes, and what the run hears
//! back from outside (a dictation is worked through, a recording broke off,
//! a person cancels); out come the [`Order`]s to carry out now. No clock, no
//! microphone, no settings. What can happen in a state, and which exit an
//! event takes, is the run's alone; it asks [`Orders::meets`] about an exit
//! before it takes it, and goes nowhere where that says so.
//!
//! The rules are those of `queue` in `workflow-rules.json`, and a test holds
//! the lists here to it:
//!
//! - Only a start waits ([`Action::StartRecording`], [`Action::StartSecret`],
//!   [`Action::StartInstruction`]). Everything else runs at once, a key
//!   passed on and a recording dropped too.
//! - A recording that is ended or dropped before it began never was: no
//!   microphone, no text, nothing in History, no sound. An instruction for
//!   it falls away with it.
//! - An exit that ends a recording and starts one is one cut
//!   ([`Order::Cut`]): the microphone stays open, nothing waits.
//! - A dictation is worked on from the exit that ends its recording until
//!   [`Orders::worked`] names its number, whatever came of it; putting its
//!   text in goes on beside the next start.
//! - A key an exit presses ([`Action::SendKey`]) goes out once the end it
//!   stands at is done with its text (`end_run`), and with no text not at
//!   all. At any other exit it goes with the text of the recording that runs
//!   or waits then, and at once where there is none ([`Order::Press`]).
//! - What is typed during a recording and held back is told by moments alone
//!   ([`KeptKeys`]): a key goes in behind what was typed before its exit, and
//!   an exit that appends what was typed ([`Action::AppendTyped`]) keeps it
//!   from an end that throws it away, and puts it before what comes after. In
//!   one exit the order of its steps counts.

use std::time::Instant;

use super::model::{Action, On, Step};
use crate::key_sides::same_press;
use crate::transcription_coordinator::Cancelling;

/// The steps that wait for the last dictation, and what they record.
const STARTS: [(Action, Recording); 3] = [
    (Action::StartRecording, Recording::Text),
    (Action::StartSecret, Recording::Secret),
    (Action::StartInstruction, Recording::Instruction),
];
/// The steps with which an exit is left out while a start waits.
const LEFT_OUT_WHILE_WAITING: [Action; 1] = [Action::StartInstruction];
/// All that an exit does which only drops a secret recording.
const DROPS_A_SECRET: [Action; 2] = [Action::DiscardRecording, Action::PassKey];

/// The number of a dictation, given when its recording begins and never
/// given twice, so that the late end of one is never taken for another's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DictationNr(u64);

/// Where actions come from: the exit, and what it was taken at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// The profile whose workflow the exit is of, `None` for the defaults':
    /// a start that waited may begin while another one's keys apply.
    pub layer: Option<String>,
    /// The exit's id.
    pub exit: String,
    pub on: On,
    /// The combination, or the command's name; `None` for an event that has
    /// neither.
    pub keys: Option<String>,
    /// The combination its key went down as, where it is let go of or held: the
    /// one that is pressed after a text, however that is drawn.
    pub pressed: Option<String>,
    /// The start that is asked for with it where nothing is recorded, by its
    /// name: a key and a command may ask for the same one.
    pub start: Option<String>,
}

impl Source {
    /// The key `step` presses, one it names or that of the exit; a command has
    /// none.
    fn key_of(&self, step: &Step) -> Option<String> {
        if step.presses_its_key() {
            let keys = self.pressed.clone().or(self.keys.clone());
            keys.filter(|_| self.on != On::Command)
        } else {
            step.key.clone()
        }
    }

    /// Whether it asks for the start that `start` asked for: with the same
    /// combination or command, or another one for the same.
    fn asks_as(&self, start: &Source) -> bool {
        if self.start.is_some() && self.start == start.start {
            return true;
        }
        let (Some(keys), Some(asked)) = (&self.keys, &start.keys) else {
            return false;
        };
        match (&self.on, &start.on) {
            (On::Command, On::Command) => keys == asked,
            (On::Command, _) | (_, On::Command) => false,
            _ => same_press(keys, asked),
        }
    }
}

/// The actions of one exit, in their order.
#[derive(Debug, Clone, PartialEq)]
pub struct Actions {
    pub from: Source,
    pub steps: Vec<Step>,
    /// When it was taken; `None` where it is only asked about.
    pub at: Option<Instant>,
}

/// What goes in with a recording's text beside what its end does itself: the
/// keys its exits pressed, and how far an action stands for what was typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeptKeys {
    /// In their order, each with the moment until which what was typed goes
    /// in before it; none where an exit only appended that.
    pub keys: Vec<(Option<String>, Option<Instant>)>,
    /// Until when what was typed goes in whatever the end does: the start of
    /// the recording, or its last exit that appends it
    /// ([`Action::AppendTyped`]).
    pub since: Option<Instant>,
    /// When its end was pressed.
    pub until: Option<Instant>,
}

impl KeptKeys {
    /// What an end that doesn't append what was typed throws away: pressed
    /// after the first moment, and not after the second.
    pub fn unappended(&self) -> Option<(Instant, Instant)> {
        self.since.zip(self.until)
    }

    /// The keys alone, where nothing that was typed waits.
    pub fn untimed(&self) -> Self {
        let keys = self.keys.iter().map(|(key, _)| (key.clone(), None));
        Self {
            keys: keys.collect(),
            ..Self::default()
        }
    }
}

/// What a recording records, and whether it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recording {
    /// Only the microphone runs, nothing shows.
    Secret,
    Text,
    Instruction,
}

/// What the step that starts a recording records; `None` for any other step.
fn recording_of(action: &Action) -> Option<Recording> {
    let start = STARTS.iter().find(|(start, _)| start == action);
    start.map(|(_, recording)| *recording)
}

/// What is to be carried out now.
#[derive(Debug, Clone, PartialEq)]
pub enum Order {
    /// The microphone opens for a new dictation. `from` is the exit that
    /// asked for it, which may have been long ago.
    Start {
        nr: DictationNr,
        recording: Recording,
        from: Source,
        step: Step,
    },
    /// The secret recording shows and goes on as the text.
    Reveal { nr: DictationNr, from: Source },
    /// The recording is dropped.
    Discard { nr: DictationNr, was: Recording },
    /// The recording is cut: the microphone stays open and records
    /// `recording` from this moment on, for the dictation `goes_on_as`: the
    /// same one for its spoken instruction, else a new one. `steps` are what
    /// is done beside it with what was recorded before the cut: those of the
    /// exit from the step that ends it on, the start among them. Where it
    /// can't be cut, [`Orders::not_cut`] is told.
    Cut {
        nr: DictationNr,
        goes_on_as: DictationNr,
        recording: Recording,
        from: Source,
        steps: Vec<Step>,
    },
    /// The microphone closes and the dictation is worked on with `steps`,
    /// the one that ends the recording first. [`Orders::worked`] is told
    /// when that is over.
    End {
        nr: DictationNr,
        from: Source,
        steps: Vec<Step>,
        kept: KeptKeys,
    },
    /// These keys are pressed in the app in front.
    Press { keys: Vec<String> },
    /// A key goes on to the app in front.
    PassKey { from: Source, step: Step },
    /// A person cancelled: what it found, to be cut short and cleaned up.
    Cancel(Cancelling),
}

/// What the recorder does: what the overlay and the tray may show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recorder {
    Records(Recording),
    /// A start waits for the last dictation: nothing is recorded yet, and
    /// nothing may say so.
    Waits(Recording),
    Nothing,
}

/// What an exit is while a start may wait ([`Orders::meets`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meets {
    /// The run takes it.
    Taken,
    /// It is as if it weren't drawn: its key goes to the app in front, and
    /// the state stays.
    LeftOut,
    /// A release that can't be left out: the run goes where a recording that
    /// breaks off leads, and [`Orders::give_up_waiting`] is called for it.
    BreaksOff,
}

/// A dictation whose recording runs.
#[derive(Debug, Clone, PartialEq)]
struct Open {
    nr: DictationNr,
    recording: Recording,
    kept: KeptKeys,
    /// What a cut that failed leads back to ([`Orders::not_cut`]).
    before: Option<(DictationNr, Recording, KeptKeys)>,
}

/// A start that waits.
#[derive(Debug, Clone, PartialEq)]
struct Waiting {
    recording: Recording,
    from: Source,
    step: Step,
    kept: KeptKeys,
}

/// A dictation that is worked on.
#[derive(Debug, Clone, PartialEq)]
struct AtWork {
    nr: DictationNr,
    cancelled: bool,
}

/// What an exit ended so far, while its actions are taken.
#[derive(Clone, Copy)]
enum Ended {
    Nothing,
    /// A recording that waited, or none.
    NeverBegan,
    /// The one of the order at this place, which recorded this.
    By(usize, Recording),
    /// The same, and the next one began in it.
    Cut(usize),
}

/// The queue.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Orders {
    /// How many numbers were given.
    given: u64,
    open: Option<Open>,
    waiting: Option<Waiting>,
    at_work: Vec<AtWork>,
    /// The dictations whose text is put in now; one may outlast its work.
    inserting: Vec<DictationNr>,
    /// A cancel cut them short.
    inserting_cancelled: bool,
}

impl Orders {
    /// What the exit with these actions is now. The run asks before it
    /// takes it.
    pub fn meets(&self, actions: &Actions) -> Meets {
        let Some(waiting) = &self.waiting else {
            return Meets::Taken;
        };
        let from = &actions.from;
        let starts_instruction = actions
            .steps
            .iter()
            .any(|step| LEFT_OUT_WHILE_WAITING.contains(&step.action));
        if starts_instruction {
            return match from.on {
                On::Release => Meets::BreaksOff,
                _ => Meets::LeftOut,
            };
        }
        // Else keys typed fast would reach the app in front in another order.
        let drops = |step: &Step| step.action == Action::DiscardRecording;
        let only_drops = waiting.recording == Recording::Secret
            && actions.steps.iter().any(drops)
            && actions
                .steps
                .iter()
                .all(|step| DROPS_A_SECRET.contains(&step.action));
        match from.on {
            On::Press | On::Command if !only_drops && !from.asks_as(&waiting.from) => {
                Meets::LeftOut
            }
            _ => Meets::Taken,
        }
    }

    /// The run took an exit with these actions.
    pub fn take(&mut self, actions: Actions) -> Vec<Order> {
        let Actions { from, steps, at } = actions;
        // Each key it presses, and whether it appends what was typed after it;
        // and where it does, without a key.
        let appends = steps
            .iter()
            .position(|step| step.action == Action::AppendTyped);
        let sent = steps.iter().enumerate();
        let sent = sent.filter_map(|(nth, step)| match step.action {
            Action::SendKey => Some((Some(from.key_of(step)?), appends > Some(nth))),
            Action::AppendTyped => Some((None, false)),
            _ => None,
        });
        let keys: Vec<(Option<String>, bool)> = sent.collect();
        let mut orders: Vec<Order> = Vec::new();
        let mut ended = Ended::Nothing;
        for step in steps {
            match &step.action {
                Action::StopRecording => {
                    self.waiting = None;
                    if let Some(open) = self.open.take() {
                        self.works_on(open.nr);
                        ended = Ended::By(orders.len(), open.recording);
                        orders.push(Order::End {
                            nr: open.nr,
                            from: from.clone(),
                            steps: vec![step],
                            kept: KeptKeys {
                                until: at,
                                ..open.kept
                            },
                        });
                    } else if !matches!(ended, Ended::By(..)) {
                        ended = Ended::NeverBegan;
                    }
                }
                Action::DiscardRecording => {
                    self.waiting = None;
                    orders.extend(self.drop_open());
                }
                Action::RevealRecording => orders.extend(self.reveal(&from)),
                Action::PassKey => orders.push(Order::PassKey {
                    from: from.clone(),
                    step,
                }),
                action => match (recording_of(action), ended) {
                    (Some(recording), Ended::By(at, was)) => {
                        self.cut(&mut orders[at], was, recording, step);
                        ended = Ended::Cut(at);
                    }
                    // For a recording that never began.
                    (Some(Recording::Instruction), Ended::NeverBegan) => ended = Ended::Nothing,
                    (Some(recording), _) => {
                        orders.extend(self.start(recording, &from, step, at));
                        ended = Ended::Nothing;
                    }
                    (None, Ended::By(at, _) | Ended::Cut(at)) => {
                        if let Order::End { steps, .. } | Order::Cut { steps, .. } = &mut orders[at]
                        {
                            steps.push(step);
                        }
                    }
                    // What would be done with a text there is none of.
                    (None, _) => {}
                },
            }
        }
        if matches!(ended, Ended::By(..)) {
            self.newer_text();
        }
        if matches!(ended, Ended::By(..) | Ended::NeverBegan) {
            return orders;
        }
        let open = self.open.as_mut().map(|open| &mut open.kept);
        let waiting = self.waiting.as_mut().map(|start| &mut start.kept);
        match open.or(waiting) {
            Some(kept) => {
                let since = kept.since;
                let after = |first| if first { since } else { at };
                let keys = keys.into_iter().map(|(key, first)| (key, after(first)));
                kept.keys.extend(keys);
                if appends.is_some() {
                    kept.since = at;
                }
            }
            None => {
                let keys: Vec<String> = keys.into_iter().filter_map(|(key, _)| key).collect();
                orders.extend((!keys.is_empty()).then_some(Order::Press { keys }));
            }
        }
        orders
    }

    /// The dictation `nr` is worked through, whatever came of it: a failure
    /// and a cancel hold nothing up either. Not the end of putting its text
    /// in ([`Self::inserted`]). Another's number, or one named before,
    /// counts for nothing.
    pub fn worked(&mut self, nr: DictationNr) -> Vec<Order> {
        self.at_work.retain(|one| one.nr != nr);
        if self.at_work() {
            return Vec::new();
        }
        let waited = self.waiting.take();
        waited
            .map(|start| self.begin(start.recording, start.from, start.step, start.kept))
            .into_iter()
            .collect()
    }

    /// A person cancelled where no exit stands for it: a start that waits is
    /// gone, a recording is dropped, and a dictation at work or being put in
    /// is cut short; it stays at work until [`Self::worked`] says otherwise.
    pub fn cancel(&mut self) -> Vec<Order> {
        self.waiting = None;
        let processing = self.at_work();
        let again = processing && self.at_work.iter().all(|one| one.cancelled);
        // While something newer shows, the person means that.
        let open = self.open.as_ref();
        let newer_shows =
            open.is_some_and(|open| open.recording != Recording::Secret) || (processing && !again);
        let inserting = !self.inserting.is_empty() && !self.inserting_cancelled && !newer_shows;
        self.inserting_cancelled |= inserting;
        for one in &mut self.at_work {
            one.cancelled = true;
        }
        vec![Order::Cancel(Cancelling {
            recording: self.open.take().is_some(),
            processing,
            again,
            inserting,
        })]
    }

    /// The recording of `nr` is over by itself: its microphone never opened,
    /// or went away. Where the run takes an exit for that, a microphone that
    /// went away is told after [`Self::take`], so that the exit may still
    /// end the recording; one that never opened before it.
    pub fn broke_off(&mut self, nr: DictationNr) {
        if self.open.as_ref().is_some_and(|open| open.nr == nr) {
            self.open = None;
        }
    }

    /// The recording of `nr` could not be cut ([`Order::Cut`]): it goes on
    /// as what it was, nothing of it is worked on, and the run is back in the
    /// state before the exit.
    pub fn not_cut(&mut self, nr: DictationNr) {
        let Some(open) = &mut self.open else {
            return;
        };
        let was = open.before.take_if(|(before, ..)| *before == nr);
        if let Some((_, recording, kept)) = was {
            self.at_work.retain(|one| one.nr != nr);
            open.nr = nr;
            open.recording = recording;
            open.kept = kept;
        }
    }

    /// The start that waits, if any, is gone ([`Meets::BreaksOff`]).
    pub fn give_up_waiting(&mut self) {
        self.waiting = None;
    }

    /// A recording that no workflow makes (a service's, DanyWhere's own
    /// field's) begins: no other does beside it, and an exit's end or a cancel
    /// ends it as any other. None where something records, waits or is worked
    /// on already.
    pub fn begins_outside(&mut self, at: Option<Instant>) -> Option<DictationNr> {
        if self.open.is_some() || self.waiting.is_some() || self.at_work() {
            return None;
        }
        let nr = self.new_nr();
        self.open = Some(Open {
            nr,
            recording: Recording::Text,
            kept: KeptKeys {
                since: at,
                ..KeptKeys::default()
            },
            before: None,
        });
        Some(nr)
    }

    /// The recording that no workflow made (a service's, DanyWhere's own
    /// field's) ended and is worked on: starts wait for it as for any other.
    pub fn at_work_from_outside(&mut self) -> DictationNr {
        let nr = self.new_nr();
        self.works_on(nr);
        self.newer_text();
        nr
    }

    /// The text of `nr` is being put in from now on.
    pub fn inserting(&mut self, nr: DictationNr) {
        self.inserting.push(nr);
    }

    /// Whether a text is being put in that nobody cancelled.
    pub fn puts_in(&self) -> bool {
        !self.inserting.is_empty() && !self.inserting_cancelled
    }

    /// The text of `nr` was put in, or wasn't.
    pub fn inserted(&mut self, nr: DictationNr) {
        self.inserting.retain(|one| *one != nr);
        if self.inserting.is_empty() {
            self.inserting_cancelled = false;
        }
    }

    /// Whoever carries out the orders starts over after a crash: what
    /// records is dropped, what waits or is at work forgotten. The numbers
    /// go on, so an end that still comes from before counts for nothing.
    pub fn start_over(&mut self) -> Vec<Order> {
        self.waiting = None;
        self.at_work.clear();
        self.inserting_cancelled = false;
        self.drop_open().into_iter().collect()
    }

    pub fn recorder(&self) -> Recorder {
        match (&self.open, &self.waiting) {
            (Some(open), _) => Recorder::Records(open.recording),
            (None, Some(waiting)) => Recorder::Waits(waiting.recording),
            (None, None) => Recorder::Nothing,
        }
    }

    /// Since when what is typed is typed for the recording that runs.
    pub fn typed_since(&self) -> Option<Instant> {
        self.open.as_ref()?.kept.since
    }

    /// Whether a dictation is worked on, so that a start would wait.
    pub fn at_work(&self) -> bool {
        !self.at_work.is_empty()
    }

    /// Whether nothing records, waits, is worked on or put in.
    pub fn is_quiet(&self) -> bool {
        self.recorder() == Recorder::Nothing && !self.at_work() && self.inserting.is_empty()
    }

    /// A start: at once, or once nothing is worked on. Where something
    /// records or waits already, the workflow breaks its own rules, and
    /// there is never a second recording beside the first.
    fn start(
        &mut self,
        recording: Recording,
        from: &Source,
        step: Step,
        at: Option<Instant>,
    ) -> Option<Order> {
        if self.open.is_some() || self.waiting.is_some() {
            return None;
        }
        let kept = KeptKeys {
            since: at,
            ..KeptKeys::default()
        };
        if self.at_work() {
            self.waiting = Some(Waiting {
                recording,
                from: from.clone(),
                step,
                kept,
            });
            return None;
        }
        Some(self.begin(recording, from.clone(), step, kept))
    }

    fn begin(&mut self, recording: Recording, from: Source, step: Step, kept: KeptKeys) -> Order {
        let nr = self.new_nr();
        self.open = Some(Open {
            nr,
            recording,
            kept,
            before: None,
        });
        Order::Start {
            nr,
            recording,
            from,
            step,
        }
    }

    /// The exit whose `order` ends a recording starts one with `step`.
    fn cut(&mut self, order: &mut Order, was: Recording, recording: Recording, step: Step) {
        let Order::End {
            nr,
            from,
            steps,
            kept,
        } = order
        else {
            return;
        };
        let goes_on_as = if recording == Recording::Instruction {
            // One dictation, worked on once its instruction is spoken.
            self.at_work.retain(|one| one.nr != *nr);
            *nr
        } else {
            self.newer_text();
            self.new_nr()
        };
        self.open = Some(Open {
            nr: goes_on_as,
            recording,
            before: Some((*nr, was, kept.clone())),
            kept: std::mem::take(kept),
        });
        let mut steps = std::mem::take(steps);
        steps.push(step);
        *order = Order::Cut {
            nr: *nr,
            goes_on_as,
            recording,
            from: from.clone(),
            steps,
        };
    }

    /// The secret recording shows, or the secret start that waits will.
    fn reveal(&mut self, from: &Source) -> Option<Order> {
        if let Some(waiting) = &mut self.waiting {
            if waiting.recording == Recording::Secret {
                waiting.recording = Recording::Text;
            }
        }
        let open = self.open.as_mut()?;
        if open.recording != Recording::Secret {
            return None;
        }
        open.recording = Recording::Text;
        Some(Order::Reveal {
            nr: open.nr,
            from: from.clone(),
        })
    }

    fn drop_open(&mut self) -> Option<Order> {
        self.open.take().map(|open| Order::Discard {
            nr: open.nr,
            was: open.recording,
        })
    }

    /// The recording of `nr` is over and worked on from now on.
    fn works_on(&mut self, nr: DictationNr) {
        self.at_work.push(AtWork {
            nr,
            cancelled: false,
        });
    }

    /// Another text will go in: a cancel of one that still does was about the
    /// ones before, and the next cancel is a new one.
    fn newer_text(&mut self) {
        self.inserting_cancelled = false;
    }

    fn new_nr(&mut self) -> DictationNr {
        self.given += 1;
        DictationNr(self.given)
    }
}

#[cfg(test)]
pub(crate) mod tests;
