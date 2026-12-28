//! DanyWhere: the state of a dictation as the coordinator publishes it.
//! The coordinator is the one place that knows it: whoever needs it reads
//! it here ([`PhaseBoard::now`]) or is told of each change, in order and
//! once, on the coordinator's thread (`EffectRunner::phase_changed`).

use crate::tray_state::TrayIconState;
use std::sync::{Arc, Mutex, PoisonError};

/// How far the dictation is, as far as anyone outside the coordinator
/// needs to know.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DictationPhase {
    /// No dictation: nothing records, nothing is worked on.
    #[default]
    Idle,
    /// A recording starts: the start runs, the microphone opens. Only a
    /// start that shows; a hold shortcut's secret start is a
    /// `Recording { shown: false }` from the start.
    Starting,
    /// The microphone records the dictation's text or its spoken
    /// instruction.
    Recording {
        /// The recording outlives its key: the next press of an end
        /// shortcut ends it, a release doesn't.
        locked: bool,
        /// The recording shows: false only while a hold shortcut's
        /// tap-through press runs secretly, nothing on screen yet.
        shown: bool,
    },
    /// The recording stopped; the dictation flow works on it until it
    /// reports its end, its step as it last reported it. A cancel in this
    /// phase cuts the flow short (`cancelled`); the phase lasts until the
    /// flow ends all the same, and a press meanwhile waits for that end.
    Processing { step: FlowStep, cancelled: bool },
    /// The flow ended and handed the text to its paste thread, which puts
    /// it in now. Unlike `Processing`, a press starts a new recording at
    /// once, as it did before the coordinator knew of the paste thread.
    Inserting,
}

/// DanyWhere: how far the dictation flow is with a stopped recording, as
/// it tells the coordinator (`TranscriptionCoordinator::flow_step`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FlowStep {
    /// The recording is turned into text: the phase begins with it.
    #[default]
    Transcribing,
    /// The text is post-processed.
    PostProcessing,
}

impl DictationPhase {
    /// A recording that shows runs: the dictation's own shortcuts (Escape,
    /// the end and instruction shortcuts) are registered meanwhile, and a
    /// hold shortcut's press is the shortcut's at once (tap-through paused).
    pub fn records_shown(self) -> bool {
        matches!(self, Self::Recording { shown: true, .. })
    }

    /// A locked recording runs (`dictation_key_inserts`).
    pub fn locked(self) -> bool {
        matches!(self, Self::Recording { locked: true, .. })
    }

    /// What the tray shows in this phase: recording from the start on,
    /// at work while the dictation is worked on and its text goes in, idle
    /// otherwise; also idle while a secret recording runs and once a
    /// dictation at work was cancelled, as the person sees no dictation
    /// then.
    pub fn tray(self) -> TrayIconState {
        match self {
            Self::Starting | Self::Recording { shown: true, .. } => TrayIconState::Recording,
            Self::Processing {
                cancelled: false, ..
            }
            | Self::Inserting => TrayIconState::Transcribing,
            Self::Idle
            | Self::Recording { shown: false, .. }
            | Self::Processing {
                cancelled: true, ..
            } => TrayIconState::Idle,
        }
    }

    /// Whether a dictation is in progress for those who wait for its end or
    /// keep out of its way (a profile's switch, History's jobs, "Paste
    /// Last Transcript"): whenever the tray shows one.
    pub fn in_progress(self) -> bool {
        self.tray().is_busy()
    }
}

/// What a change from one phase to another means to those that follow it:
/// `Some` where their part changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PhaseChange {
    /// Register (`true`) or unregister the dictation's own shortcuts, and
    /// pause or resume tap-through with them.
    pub recording_shown: Option<bool>,
    /// A locked recording began (`true`) or ended.
    pub locked: Option<bool>,
    /// The dictation ended, however: the dictation shortcuts released
    /// for a locked recording are given back.
    pub went_idle: bool,
    /// What the tray shows changed to this.
    pub tray: Option<TrayIconState>,
}

impl PhaseChange {
    /// What changes from `from` to `to`.
    pub fn between(from: DictationPhase, to: DictationPhase) -> Self {
        let changed = |of: fn(DictationPhase) -> bool| (of(from) != of(to)).then_some(of(to));
        Self {
            recording_shown: changed(DictationPhase::records_shown),
            locked: changed(DictationPhase::locked),
            went_idle: from != to && to == DictationPhase::Idle,
            tray: (from.tray() != to.tray()).then_some(to.tray()),
        }
    }
}

/// The phase the coordinator published last, for anyone to read on any
/// thread, with the start it belongs to. Owned by its coordinator; a clone
/// reads the same phase.
#[derive(Debug, Clone, Default)]
pub struct PhaseBoard(Arc<Mutex<Published>>);

#[derive(Debug, Clone, Default)]
pub(super) struct Published {
    phase: DictationPhase,
    /// Counts the starts: each `Starting` published after another phase.
    start: u64,
    /// New starts are held off: an update is installed and DanyWhere
    /// starts again ([`PhaseBoard::hold_starts_if_idle`]), or it starts
    /// again into a package replaced on disk; each holder apart, so one
    /// letting go never lets go of the other's hold.
    starts_held: StartsHolders,
    /// The coordinator's state while a key holds the recording
    /// ([`PhaseBoard::end_if_let_go`]).
    pub(super) held: super::if_let_go::HeldState,
}

/// DanyWhere: who holds new starts off (or new work, `AppWork`): each holds
/// and lets go of its own hold only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StartsHolder {
    /// DanyWhere's own update: its install, its restart, the Quit's install.
    Update,
    /// The restart into a package replaced on disk (`updates::replaced`).
    Replaced,
    /// "Reset All Settings" or their restore, and the restart after it
    /// (`settings::reset`).
    Reset,
}

/// DanyWhere: the holders that hold now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StartsHolders {
    update: bool,
    replaced: bool,
    reset: bool,
}

impl StartsHolders {
    fn slot(&mut self, holder: StartsHolder) -> &mut bool {
        match holder {
            StartsHolder::Update => &mut self.update,
            StartsHolder::Replaced => &mut self.replaced,
            StartsHolder::Reset => &mut self.reset,
        }
    }

    /// `holder` holds from now on.
    pub fn hold(&mut self, holder: StartsHolder) {
        *self.slot(holder) = true;
    }

    /// `holder` lets go of its own hold.
    pub fn release(&mut self, holder: StartsHolder) {
        *self.slot(holder) = false;
    }

    /// Anybody holds.
    pub fn any(&self) -> bool {
        self.update || self.replaced || self.reset
    }

    /// Whether `holder` may join the holds there are: a reset never
    /// joins an update's install or a restart into a replaced package, and
    /// neither joins a reset, so that no restart falls into another's work.
    pub fn may_join(&self, holder: StartsHolder) -> bool {
        match holder {
            StartsHolder::Reset => !self.update && !self.replaced,
            StartsHolder::Update | StartsHolder::Replaced => !self.reset,
        }
    }
}

#[cfg(test)]
impl PhaseBoard {
    /// Another board with the same on it.
    pub(super) fn copy(&self) -> Self {
        Self(Arc::new(Mutex::new(self.published().clone())))
    }
}

impl PhaseBoard {
    pub(super) fn published(&self) -> std::sync::MutexGuard<'_, Published> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The phase now.
    pub fn now(&self) -> DictationPhase {
        self.published().phase
    }

    /// The latest start's number: each start the coordinator published
    /// (`Starting`, also a secret recording's reveal) counts one; 0 before
    /// the first. A recording session begun by that start carries it
    /// (`RecordingSessions::begin_for`).
    pub fn start(&self) -> u64 {
        self.published().start
    }

    /// The phase now and the start it belongs to, read together.
    pub fn now_in_start(&self) -> (DictationPhase, u64) {
        let published = self.published();
        (published.phase, published.start)
    }

    /// Only the coordinator's thread writes it.
    pub(super) fn set(&self, phase: DictationPhase) {
        let mut published = self.published();
        if phase == DictationPhase::Starting && published.phase != DictationPhase::Starting {
            published.start += 1;
        }
        published.phase = phase;
    }

    /// DanyWhere: holds every new start off where no dictation is at work,
    /// looked at and held in one step against a start
    /// ([`PhaseBoard::claim_start`]); whether starts are held now. An
    /// update's install and restart take it, so that no dictation begins
    /// in the moment the process ends.
    pub fn hold_starts_if_idle(&self) -> bool {
        self.hold_starts_if_idle_as(StartsHolder::Update)
    }

    /// DanyWhere: the same for `holder`: it holds where no dictation is at
    /// work, or where another holder holds already that it may join
    /// ([`StartsHolders::may_join`]); whether it holds now.
    pub fn hold_starts_if_idle_as(&self, holder: StartsHolder) -> bool {
        let mut published = self.published();
        if !published.starts_held.may_join(holder) {
            return false;
        }
        if published.phase == DictationPhase::Idle || published.starts_held.any() {
            published.starts_held.hold(holder);
            return true;
        }
        false
    }

    /// DanyWhere: holds every new start off, whatever runs now: the person
    /// quits and an update is installed on the way out.
    pub fn hold_starts(&self) {
        self.hold_starts_as(StartsHolder::Update);
    }

    /// DanyWhere: the same for `holder`.
    pub fn hold_starts_as(&self, holder: StartsHolder) {
        self.published().starts_held.hold(holder);
    }

    /// DanyWhere: lets starts begin again (an install that failed), as far
    /// as the update held them.
    pub fn release_starts(&self) {
        self.release_starts_as(StartsHolder::Update);
    }

    /// DanyWhere: `holder` lets go of its hold; another's stays.
    pub fn release_starts_as(&self, holder: StartsHolder) {
        self.published().starts_held.release(holder);
    }

    /// DanyWhere: whether new starts are held off now, by anybody.
    pub fn starts_held(&self) -> bool {
        self.published().starts_held.any()
    }

    /// DanyWhere: publishes `phase`, the first of a start, unless starts
    /// are held; whether it was published. Only the coordinator's thread
    /// calls it.
    pub(super) fn claim_start(&self, phase: DictationPhase) -> bool {
        let mut published = self.published();
        if published.starts_held.any() {
            return false;
        }
        if phase == DictationPhase::Starting && published.phase != DictationPhase::Starting {
            published.start += 1;
        }
        published.phase = phase;
        true
    }

    /// Publishes `phase` as the coordinator would, for tests that play a
    /// dictation without one.
    #[cfg(any(test, feature = "test-support"))]
    pub fn publish(&self, phase: DictationPhase) {
        self.set(phase);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOWN: DictationPhase = DictationPhase::Recording {
        locked: false,
        shown: true,
    };
    const LOCKED: DictationPhase = DictationPhase::Recording {
        locked: true,
        shown: true,
    };
    const SECRET: DictationPhase = DictationPhase::Recording {
        locked: false,
        shown: false,
    };
    const WORKING: DictationPhase = DictationPhase::Processing {
        step: FlowStep::Transcribing,
        cancelled: false,
    };
    const CANCELLED: DictationPhase = DictationPhase::Processing {
        step: FlowStep::PostProcessing,
        cancelled: true,
    };

    #[test]
    fn a_recording_that_shows_registers_its_shortcuts_and_its_end_takes_them_back() {
        let start = PhaseChange::between(DictationPhase::Idle, SHOWN);
        assert_eq!(start.recording_shown, Some(true));
        assert!(!start.went_idle);
        let stop = PhaseChange::between(SHOWN, WORKING);
        assert_eq!(stop.recording_shown, Some(false));
        assert!(!stop.went_idle);
        let end = PhaseChange::between(WORKING, DictationPhase::Idle);
        assert_eq!(end.recording_shown, None);
        assert!(end.went_idle);
    }

    #[test]
    fn a_secret_recording_registers_nothing_until_it_shows() {
        assert_eq!(
            PhaseChange::between(DictationPhase::Idle, SECRET),
            PhaseChange::default()
        );
        assert_eq!(
            PhaseChange::between(SECRET, SHOWN).recording_shown,
            Some(true)
        );
        let dropped = PhaseChange::between(SECRET, DictationPhase::Idle);
        assert_eq!(dropped.recording_shown, None);
        assert!(dropped.went_idle);
    }

    #[test]
    fn locking_changes_only_the_lock() {
        assert_eq!(
            PhaseChange::between(SHOWN, LOCKED),
            PhaseChange {
                locked: Some(true),
                ..PhaseChange::default()
            }
        );
        let cancelled = PhaseChange::between(LOCKED, DictationPhase::Idle);
        assert_eq!(cancelled.locked, Some(false));
        assert_eq!(cancelled.recording_shown, Some(false));
        assert!(cancelled.went_idle);
    }

    #[test]
    fn the_tray_shows_the_phase_as_the_person_sees_the_dictation() {
        let shown = [
            (DictationPhase::Idle, TrayIconState::Idle),
            (DictationPhase::Starting, TrayIconState::Recording),
            (SHOWN, TrayIconState::Recording),
            (LOCKED, TrayIconState::Recording),
            (SECRET, TrayIconState::Idle),
            (WORKING, TrayIconState::Transcribing),
            (
                DictationPhase::Processing {
                    step: FlowStep::PostProcessing,
                    cancelled: false,
                },
                TrayIconState::Transcribing,
            ),
            (CANCELLED, TrayIconState::Idle),
            (DictationPhase::Inserting, TrayIconState::Transcribing),
        ];
        for (phase, tray) in shown {
            assert_eq!(phase.tray(), tray, "{phase:?}");
            assert_eq!(
                phase.in_progress(),
                tray != TrayIconState::Idle,
                "{phase:?}"
            );
        }
    }

    #[test]
    fn a_change_tells_the_tray_only_when_what_it_shows_changes() {
        assert_eq!(
            PhaseChange::between(DictationPhase::Idle, DictationPhase::Starting).tray,
            Some(TrayIconState::Recording)
        );
        assert_eq!(
            PhaseChange::between(DictationPhase::Starting, SHOWN).tray,
            None
        );
        assert_eq!(
            PhaseChange::between(WORKING, CANCELLED).tray,
            Some(TrayIconState::Idle)
        );
        assert_eq!(
            PhaseChange::between(WORKING, DictationPhase::Inserting).tray,
            None
        );
        let inserted = PhaseChange::between(DictationPhase::Inserting, DictationPhase::Idle);
        assert_eq!(inserted.tray, Some(TrayIconState::Idle));
        assert!(inserted.went_idle);
    }

    #[test]
    fn a_clone_of_the_board_reads_what_the_coordinator_set() {
        let board = PhaseBoard::default();
        let reader = board.clone();
        assert_eq!(reader.now(), DictationPhase::Idle);
        board.set(LOCKED);
        assert_eq!(reader.now(), LOCKED);
    }

    #[test]
    fn the_board_counts_each_start_it_publishes() {
        let board = PhaseBoard::default();
        assert_eq!(board.now_in_start(), (DictationPhase::Idle, 0));
        board.publish(DictationPhase::Starting);
        assert_eq!(board.start(), 1);
        board.publish(SHOWN);
        board.publish(WORKING);
        assert_eq!(board.now_in_start(), (WORKING, 1), "its dictation's phases");
        board.publish(DictationPhase::Idle);
        board.publish(SECRET);
        assert_eq!(board.start(), 1, "a secret recording isn't shown yet");
        board.publish(DictationPhase::Starting);
        assert_eq!(board.now_in_start(), (DictationPhase::Starting, 2));
        board.publish(DictationPhase::Starting);
        assert_eq!(board.start(), 2, "the same start published again");
    }
}
