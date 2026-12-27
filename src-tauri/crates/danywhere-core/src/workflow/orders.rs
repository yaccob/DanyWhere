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
}

/// The actions of one exit, in their order.
#[derive(Debug, Clone, PartialEq)]
pub struct Actions {
    pub from: Source,
    pub steps: Vec<Step>,
}

/// What a recording records, and whether it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recording {
    /// Only the microphone runs, nothing shows.
    Secret,
    Text,
    Instruction,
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
    /// is done beside it with what was recorded before the cut, from the
    /// step that ends it to the one that starts.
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
    },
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
}

/// A start that waits.
#[derive(Debug, Clone, PartialEq)]
struct Waiting {
    recording: Recording,
    from: Source,
    step: Step,
}

/// A dictation that is worked on.
#[derive(Debug, Clone, PartialEq)]
struct AtWork {
    nr: DictationNr,
    cancelled: bool,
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
    pub fn meets(&self, _actions: &Actions) -> Meets {
        Meets::Taken
    }

    /// The run took an exit with these actions.
    pub fn take(&mut self, _actions: Actions) -> Vec<Order> {
        Vec::new()
    }

    /// The dictation `nr` is worked through, whatever came of it: a failure
    /// and a cancel hold nothing up either. Not the end of putting its text
    /// in ([`Self::inserted`]). Another's number, or one named before,
    /// counts for nothing.
    pub fn worked(&mut self, _nr: DictationNr) -> Vec<Order> {
        Vec::new()
    }

    /// A person cancelled where no exit stands for it: a start that waits is
    /// gone, a recording is dropped, and a dictation at work or being put in
    /// is cut short; it stays at work until [`Self::worked`] says otherwise.
    pub fn cancel(&mut self) -> Vec<Order> {
        Vec::new()
    }

    /// The recording of `nr` is over by itself: its microphone never opened,
    /// or went away. Where the run takes an exit for that, a microphone that
    /// went away is told after [`Self::take`], so that the exit may still
    /// end the recording; one that never opened before it.
    pub fn broke_off(&mut self, _nr: DictationNr) {}

    /// The recording of `nr` could not be cut for its instruction: it
    /// records its text on.
    pub fn not_cut(&mut self, _nr: DictationNr) {}

    /// The start that waits, if any, is gone ([`Meets::BreaksOff`]).
    pub fn give_up_waiting(&mut self) {}

    /// The recording that no workflow made (a service's, DanyWhere's own
    /// field's) ended and is worked on: starts wait for it as for any other.
    pub fn at_work_from_outside(&mut self) -> DictationNr {
        self.new_nr()
    }

    /// The text of `nr` is being put in from now on.
    pub fn inserting(&mut self, _nr: DictationNr) {}

    /// The text of `nr` was put in, or wasn't.
    pub fn inserted(&mut self, _nr: DictationNr) {}

    /// Whoever carries out the orders starts over after a crash: what
    /// records is dropped, what waits or is at work forgotten. The numbers
    /// go on, so an end that still comes from before counts for nothing.
    pub fn start_over(&mut self) -> Vec<Order> {
        Vec::new()
    }

    pub fn recorder(&self) -> Recorder {
        Recorder::Nothing
    }

    /// Whether a dictation is worked on, so that a start would wait.
    pub fn at_work(&self) -> bool {
        !self.at_work.is_empty()
    }

    /// Whether nothing records, waits, is worked on or put in.
    pub fn is_quiet(&self) -> bool {
        self.recorder() == Recorder::Nothing && !self.at_work() && self.inserting.is_empty()
    }

    fn new_nr(&mut self) -> DictationNr {
        self.given += 1;
        DictationNr(self.given)
    }
}

#[cfg(test)]
pub(crate) mod tests;
