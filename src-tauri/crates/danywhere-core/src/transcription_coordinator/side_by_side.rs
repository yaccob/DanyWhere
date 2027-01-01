//! Two flows of a dictation side by side: the same keys, commands and
//! mishaps go into both, and what a person sees of each is held against the
//! other's. One is today's, the coordinator itself ([`today`]); the other is
//! the one that is to take its place ([`new`]), for which today's stands in
//! until it is there.
//!
//! What is noted is only what is to be seen from outside ([`Seen`],
//! [`Stands`]): that a recording begins, secretly or not, goes on to its
//! instruction, ends and how, or is dropped; what is shown; whether the
//! microphone is open; which keys are registered, and which reach the app
//! in front. No stage, no counter, no circle's number.
//!
//! - [`sequences`]: what is played, in groups, and on which workflows
//!   ([`setups`]).
//! - [`told`]: what today's flow does with it, as text files beside this
//!   one (`side_by_side/*.txt`), a paragraph per sequence.
//! - [`reached`]: sequences that lead to the lines of today's flow no other
//!   reaches, found with `scripts/flow-coverage.ts`.
//! - [`fast`], [`lost`]: the new flow alone, held to rules with the cases at
//!   their edges, each saying what comes of a dictation ([`came`]).
//! - [`always`]: what holds at the end of every step of every sequence,
//!   whichever flow plays it.
//! - [`meant`]: where the new flow is meant to differ, each with its reason
//!   and where it may; a difference anywhere else is a failure.
//! - [`exact`]: those of them that change nothing about a dictation, told by
//!   their cause and by exactly what differs.
//! - [`ignored`]: a press that does nothing and stays in its state, with it and
//!   without it.
//! - [`faults`]: known faults of the new flow, each a test that fails until it
//!   is put right.
//! - [`open_end`]: a recording begun as its key goes up, and one with another
//!   profile's keys in the middle, end by a key.
//! - [`places`]: every line of the rules that is about a dictation, and every
//!   rule of today's flow that has none, with what was played there
//!   (`side_by_side/places.tsv`).
//! - [`renamed`]: a key renamed everywhere changes no dictation.
//! - [`way_back`]: today's flow with a workflow stored while the new one
//!   decided does what it does with the same one stored by itself.
//! - [`Part`]: from which of the four parts of the work on the new flow a
//!   sequence has to come out alike.
//!
//! **To put the new flow in:** implement [`Flow`] for it and name it as
//! [`new::New`]. `DANYWHERE_FLOW_PART=2` then compares only what a flow has
//! to do after the second part.

use std::sync::Arc;

use super::today::Outcome;
use super::workflow_states::App;
use crate::append_text::KeyPlatform;
use crate::settings::{AppSettings, KeyboardImplementation};

#[path = "side_by_side/always.rs"]
mod always;
#[path = "side_by_side/came.rs"]
mod came;
#[path = "side_by_side/dictations.rs"]
mod dictations;
#[path = "side_by_side/exact.rs"]
mod exact;
#[path = "side_by_side/exact_tests.rs"]
mod exact_tests;
#[path = "side_by_side/fast.rs"]
mod fast;
#[path = "side_by_side/faults.rs"]
mod faults;
#[path = "side_by_side/files.rs"]
mod files;
#[path = "side_by_side/ignored.rs"]
mod ignored;
#[path = "side_by_side/lost.rs"]
mod lost;
#[path = "side_by_side/meant.rs"]
mod meant;
#[path = "side_by_side/new.rs"]
mod new;
#[path = "side_by_side/open_end.rs"]
mod open_end;
#[path = "side_by_side/places.rs"]
mod places;
#[path = "side_by_side/play.rs"]
mod play;
#[path = "side_by_side/proof.rs"]
mod proof;
#[path = "side_by_side/reached.rs"]
mod reached;
#[path = "side_by_side/renamed.rs"]
mod renamed;
#[path = "side_by_side/sequences.rs"]
mod sequences;
#[path = "side_by_side/setups.rs"]
mod setups;
#[path = "side_by_side/today.rs"]
pub(super) mod today;
#[path = "side_by_side/told.rs"]
mod told;
#[path = "side_by_side/way_back.rs"]
mod way_back;

/// The hold time of every setup.
const HOLD_MS: u64 = super::today::HOLD_MS;

/// What goes into a flow.
#[derive(Debug, Clone, PartialEq, Eq)]
enum What {
    /// A combination goes down, as the system reports it. A second one
    /// without a release between is a press whose release was lost.
    Press(String),
    /// A combination goes up: its main key does.
    Release(String),
    /// It goes up, and nobody reports it.
    ReleaseLost(String),
    /// A command from outside, by its name in a workflow.
    Command(&'static str),
    Escape,
    /// The cross on the overlay, or the command that cancels.
    Cancel,
    /// The microphone's button of a field of DanyWhere's own window.
    Field,
    /// "Insert", which the overlay offers where no key ends the recording:
    /// a click on the offer that stands; nothing where none does.
    Insert,
    /// A click on the last offer that stands no more: it comes late.
    InsertLate,
    /// The last dictation is worked through, and its text is in.
    Finished,
    /// Working on the last dictation failed.
    Failed,
    /// An app with this profile comes to the front; none: the defaults.
    Profile(Option<&'static str>),
    /// Whether the microphone opens from now on.
    Microphone(bool),
    /// Whether a recording can be cut for its instruction from now on.
    Cut(bool),
    /// "Back to Rest" in the tray's menu.
    ToRest,
    /// The workflow is changed on its page: its hold time only.
    Changed,
    /// The computer sleeps or locks.
    Away,
    /// Something in the flow itself breaks (a panic), and it starts anew.
    Breaks,
    /// Nothing, for this time.
    Waits,
    /// "Insert Last Dictation" ends the recording, as the first key that
    /// starts would, or nothing where none runs.
    ServiceEnds,
    /// The same service, called while nothing is recorded, begins one.
    ServiceStarts,
    /// "Copy Last Transcript" ends the recording, as its own key would.
    CopyLast,
    /// The button on the overlay that ends the recording while its end key
    /// doesn't get through.
    Button,
    /// The dictation at work goes on to its post-processing.
    PostProcesses,
    /// A text goes in from now on, whatever becomes of its dictation.
    Inserting,
    /// It is in.
    Inserted,
    /// Whether an update holds every new start off from now on.
    StartsHeld(bool),
    /// Whether another app holds the keys from now on (macOS Secure Input):
    /// they come through the system's shortcuts then.
    Locked(bool),
    /// The overlay asks which end the key that holds the recording would
    /// make if it went up now: its pill names the profile of that one.
    Looks,
}

/// Something that goes in, and when, in ms since the beginning.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Event {
    at: u64,
    what: What,
}

/// What a recording takes up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recorded {
    /// Only the microphone runs; nothing shows.
    Secret,
    Text,
    Instruction,
}

/// Something that is to be seen, or heard, from outside.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Seen {
    Begins(Recorded),
    /// The microphone doesn't open.
    NotOpened,
    /// A secret recording shows, and goes on as the text.
    Shows,
    /// The recording of the text goes on to its instruction.
    GoesOn,
    /// The recording ends, and its dictation is worked on.
    Ends(Outcome),
    /// The recording is dropped, and nothing more is heard of it.
    Dropped,
    /// A cancel drops the recording, a dictation being worked on, or both.
    Cancelled {
        recording: bool,
        work: bool,
    },
    /// The person is told that the dictation broke off.
    BrokeOff,
    /// The app in front gets the combination.
    ToApp(String),
    /// The person is told that an update holds the start off.
    StartHeld,
    /// How the recording would end if the key that holds it went up now;
    /// none: it wouldn't.
    WouldEnd(Option<Outcome>),
}

/// What the overlay and the tray show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    Nothing,
    Records,
    Works,
}

/// How things stand after a step.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stands {
    /// What the flow takes to be recorded.
    records: Option<Recorded>,
    /// Whether the microphone is open.
    microphone: bool,
    shown: Shown,
    /// Whether a key holds the recording, so that its release ends it.
    held: bool,
    /// Whether "Insert" is offered, since no key ends the recording.
    offers: bool,
    /// The name of the state without a recording the workflow is in, one
    /// without a name as "a state"; none at rest. During a recording: the
    /// one it began in, or that applies again once it is over.
    state: Option<String>,
    /// The keys DanyWhere takes from the app in front, sorted.
    keys: Vec<String>,
}

/// A flow of dictations, from keys to what comes of them.
trait Flow: Clone {
    /// At rest, with the defaults' keys, the microphone opening, and no key
    /// down.
    fn begin(setup: &Setup) -> Self;
    /// Time passes until `ms`: hold times, and whatever waits.
    fn until(&mut self, ms: u64);
    /// `what` happens now, at the moment [`Self::until`] was given last.
    fn happens(&mut self, what: &What);
    /// What was to be seen since asked last, each with its moment.
    fn seen(&mut self) -> Vec<(u64, Seen)>;
    fn stands(&mut self) -> Stands;
    /// The number of the state the workflow is in.
    fn circle(&mut self) -> u32;
}

/// The part of the work on the new flow from which on a sequence has to
/// come out alike in both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    /// Keys and states, nothing recorded.
    Keys = 1,
    /// A text is recorded, and goes in.
    Text = 2,
    /// An instruction, and post-processing.
    Instruction = 3,
    /// The rest: secret recordings, cancelling, another profile, a press
    /// that comes too early, commands from outside, mishaps.
    Rest = 4,
}

/// A computer with its settings.
struct Setup {
    name: String,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    settings: AppSettings,
    /// Today's app with these settings, at rest: working out a workflow
    /// takes longer than many a sequence.
    app: App,
    /// The same where the run by the rules decides.
    app_by_rules: App,
    /// The ends worked out already ([`today`]).
    outcomes: today::Outcomes,
}

/// Something to play.
#[derive(Clone)]
struct Sequence {
    name: String,
    setup: Arc<Setup>,
    events: Vec<Event>,
    /// Each dictation is worked through as soon as it ends, without an
    /// event that says so.
    at_once: bool,
}
