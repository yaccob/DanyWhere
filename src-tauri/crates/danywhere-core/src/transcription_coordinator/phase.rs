//! DanyWhere: the state of a dictation as the coordinator publishes it.
//! The coordinator is the one place that knows it: whoever needs it reads
//! it here ([`PhaseBoard::now`]) or is told of each change, in order and
//! once, on the coordinator's thread (`EffectRunner::phase_changed`).

use std::sync::{Arc, Mutex, PoisonError};

/// How far the dictation is, as far as anyone outside the coordinator
/// needs to know.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DictationPhase {
    /// No dictation: nothing records, nothing is worked on.
    #[default]
    Idle,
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
    /// The recording stopped; the dictation flow transcribes,
    /// post-processes and delivers it until it reports its end. A cancel
    /// in this phase cuts the flow short; the phase lasts until the flow
    /// ends all the same.
    Processing,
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
    /// The dictation ended, however: the tray shows idle, the dictation
    /// shortcuts released for a locked recording are given back.
    pub went_idle: bool,
}

impl PhaseChange {
    /// What changes from `from` to `to`.
    pub fn between(from: DictationPhase, to: DictationPhase) -> Self {
        let changed = |of: fn(DictationPhase) -> bool| (of(from) != of(to)).then_some(of(to));
        Self {
            recording_shown: changed(DictationPhase::records_shown),
            locked: changed(DictationPhase::locked),
            went_idle: from != to && to == DictationPhase::Idle,
        }
    }
}

/// The phase the coordinator published last, for anyone to read on any
/// thread. Owned by its coordinator; a clone reads the same phase.
#[derive(Debug, Clone, Default)]
pub struct PhaseBoard(Arc<Mutex<DictationPhase>>);

impl PhaseBoard {
    /// The phase now.
    pub fn now(&self) -> DictationPhase {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Only the coordinator's thread writes it.
    pub(super) fn set(&self, phase: DictationPhase) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = phase;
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

    #[test]
    fn a_recording_that_shows_registers_its_shortcuts_and_its_end_takes_them_back() {
        let start = PhaseChange::between(DictationPhase::Idle, SHOWN);
        assert_eq!(start.recording_shown, Some(true));
        assert!(!start.went_idle);
        let stop = PhaseChange::between(SHOWN, DictationPhase::Processing);
        assert_eq!(stop.recording_shown, Some(false));
        assert!(!stop.went_idle);
        let end = PhaseChange::between(DictationPhase::Processing, DictationPhase::Idle);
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
    fn a_clone_of_the_board_reads_what_the_coordinator_set() {
        let board = PhaseBoard::default();
        let reader = board.clone();
        assert_eq!(reader.now(), DictationPhase::Idle);
        board.set(LOCKED);
        assert_eq!(reader.now(), LOCKED);
    }
}
