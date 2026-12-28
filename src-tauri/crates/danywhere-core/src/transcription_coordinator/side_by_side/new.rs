//! The new flow: the run by the workflow's rules
//! ([`super::super::super::by_rules`]) deciding, in the same app and at the
//! same keyboard as today's. And today's a second time ([`Second`]), so that
//! the comparison itself is held to something: alike with nothing changed,
//! and found out with a mistake built in on purpose ([`Mistake`]).

use super::today::Today;
use super::{Flow, Recorded, Seen, Setup, Shown, Stands, What};

/// The run by the workflow's rules.
#[derive(Clone)]
pub(super) struct New(Today);

impl Flow for New {
    fn begin(setup: &Setup) -> Self {
        let today = Today::begin(setup);
        Self(if today_alone() {
            today
        } else {
            today.by_rules(setup)
        })
    }
    fn until(&mut self, ms: u64) {
        self.0.until(ms);
    }
    fn happens(&mut self, what: &What) {
        self.0.happens(what);
    }
    fn seen(&mut self) -> Vec<(u64, Seen)> {
        self.0.seen()
    }
    fn stands(&mut self) -> Stands {
        self.0.stands()
    }
    fn circle(&mut self) -> u32 {
        self.0.circle()
    }
}

/// Whether today's flow plays the new one's part too, so that a measurement
/// of what ran counts nothing the new one ran (`scripts/flow-coverage.ts`).
pub(super) fn today_alone() -> bool {
    std::env::var_os("DANYWHERE_TODAY_ALONE").is_some_and(|value| value == "1")
}

/// Whether that is still today's, a second time.
pub(super) const IS_TODAYS: bool = false;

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

    fn circle(&mut self) -> u32 {
        self.today.circle()
    }
}
