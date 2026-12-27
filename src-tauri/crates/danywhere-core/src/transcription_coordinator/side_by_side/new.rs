//! The new flow's place. Until it is there, today's plays here a second
//! time, so that the comparison itself is held to something: alike with
//! nothing changed, and found out with a mistake built in on purpose
//! ([`Mistake`]).

use super::today::Today;
use super::{Flow, Recorded, Seen, Setup, Shown, Stands, What};

/// **Name the new flow here.**
pub(super) type New = Second;
/// Whether that is still today's, a second time.
pub(super) const IS_TODAYS: bool = true;

/// A mistake a flow could have, as a person would meet it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mistake {
    /// A key pressed while the last dictation is worked on is forgotten:
    /// the dictation begun with it is lost.
    ForgetsAtWork,
    /// Escape with the key held that records leaves that key counting as
    /// down: until it goes up, no other key does anything.
    DeafAfterEscape,
    /// Another app's keys apply only once the recording is over.
    KeepsTheProfile,
    /// A recording that goes on to its instruction shows nothing any more.
    HidesTheInstruction,
}

pub(super) const MISTAKES: [Mistake; 4] = [
    Mistake::ForgetsAtWork,
    Mistake::DeafAfterEscape,
    Mistake::KeepsTheProfile,
    Mistake::HidesTheInstruction,
];

#[derive(Clone)]
pub(super) struct Second {
    today: Today,
    mistake: Option<Mistake>,
    down: Vec<String>,
    deaf: bool,
    waiting: Option<What>,
}

impl Second {
    pub(super) fn with(setup: &Setup, mistake: Mistake) -> Self {
        Self {
            mistake: Some(mistake),
            ..Self::begin(setup)
        }
    }

    fn records(&mut self) -> Option<Recorded> {
        self.today.stands().records
    }
}

impl Flow for Second {
    fn begin(setup: &Setup) -> Self {
        Self {
            today: Today::begin(setup),
            mistake: None,
            down: Vec::new(),
            deaf: false,
            waiting: None,
        }
    }

    fn until(&mut self, ms: u64) {
        self.today.until(ms);
    }

    fn happens(&mut self, what: &What) {
        match what {
            What::Press(keys) => self.down.push(keys.clone()),
            What::Release(keys) => self.down.retain(|down| down != keys),
            _ => {}
        }
        let Some(mistake) = self.mistake else {
            return self.today.happens(what);
        };
        let at_work = self.today.stands().shown == Shown::Works;
        let swallowed = match (mistake, what) {
            (Mistake::ForgetsAtWork, What::Press(_)) => at_work,
            (Mistake::DeafAfterEscape, What::Press(_)) => self.deaf,
            (Mistake::KeepsTheProfile, What::Profile(_)) if self.records().is_some() => {
                self.waiting = Some(what.clone());
                true
            }
            _ => false,
        };
        let cancelled = *what == What::Escape && self.records().is_some();
        self.deaf = !self.down.is_empty() && (self.deaf || cancelled);
        if !swallowed {
            self.today.happens(what);
        }
        if self.records().is_none() {
            if let Some(late) = self.waiting.take() {
                self.today.happens(&late);
            }
        }
    }

    fn seen(&mut self) -> Vec<(u64, Seen)> {
        self.today.seen()
    }

    fn stands(&mut self) -> Stands {
        let mut stands = self.today.stands();
        let hides = self.mistake == Some(Mistake::HidesTheInstruction);
        if hides && stands.records == Some(Recorded::Instruction) {
            stands.shown = Shown::Nothing;
        }
        stands
    }
}
