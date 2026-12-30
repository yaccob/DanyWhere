//! A second description of the queue's rules, written apart from the first
//! and in another form: no state that goes from event to event, but a
//! history read as a whole. Every recording asked for in it is a [`Take`]
//! with the moment it was asked for, the one it begins at (once every
//! earlier one is worked through) and the one it is over at; one that is
//! over before it begins never was. What happens at a moment is read from
//! the takes.

use super::*;

/// One thing that happens to the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Happens {
    /// Its own key starts a recording.
    Starts(Recording),
    Reveals,
    /// The start's own key ends it.
    Ends,
    /// Another key would end it.
    OtherEnds,
    /// A key cuts for the instruction.
    Cuts,
    /// A release cuts for the instruction.
    ReleaseCuts,
    /// Ends and starts the next text in one exit.
    EndsAndStarts,
    Discards,
    DiscardsAndPasses,
    DiscardsAndStarts,
    Cancels,
    /// The dictation that began as this one, counted from 0, is worked
    /// through.
    Worked(usize),
    BreaksOff,
    Crashes,
}
use Happens::*;

pub(super) const ALL: [Happens; 19] = [
    Starts(Text),
    Starts(Secret),
    Starts(Instruction),
    Reveals,
    Ends,
    OtherEnds,
    Cuts,
    ReleaseCuts,
    EndsAndStarts,
    Discards,
    DiscardsAndPasses,
    DiscardsAndStarts,
    Cancels,
    Worked(0),
    Worked(1),
    Worked(2),
    Worked(3),
    BreaksOff,
    Crashes,
];

/// What a person does all day.
pub(super) const FEW: [Happens; 7] = [
    Starts(Text),
    Ends,
    Cuts,
    Cancels,
    Discards,
    Worked(0),
    Worked(1),
];

/// What came of it, dictations by when they began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Came {
    Start(usize, Recording),
    Reveal(usize),
    Discard(usize),
    /// Cut to go on as the second.
    Cut(usize, usize, Recording),
    End(usize),
    Pass,
    /// Recording, processing, again.
    Cancel(bool, bool, bool),
}

/// What came of one happening, and what the recorder does then.
type Seen = (Vec<Came>, Recorder);

// ---- What the queue did ------------------------------------------------------

pub(super) struct Did {
    pub seen: Vec<Seen>,
    began: Vec<DictationNr>,
    orders: Orders,
}

impl Did {
    pub(super) fn of(log: &[Happens]) -> Self {
        let mut did = Did {
            seen: Vec::new(),
            began: Vec::new(),
            orders: Orders::default(),
        };
        for one in log {
            let orders = did.does(*one);
            let came = orders.into_iter().map(|order| did.came(order)).collect();
            did.seen.push((came, did.orders.recorder()));
        }
        did
    }

    fn does(&mut self, one: Happens) -> Vec<Order> {
        let with = |first: &[Action], then: Action| {
            let mut does = first.to_vec();
            does.push(then);
            press("a", &does)
        };
        let actions = match one {
            Starts(Text) => press("a", &[Action::StartRecording]),
            Starts(Secret) => press("a", &[Action::StartSecret]),
            Starts(Instruction) => press("a", &[Action::StartInstruction]),
            Reveals => at(On::Time, Some("a"), &[Action::RevealRecording]),
            Ends => press("a", &END),
            OtherEnds => press("b", &END),
            Cuts => press("a", &CUT),
            ReleaseCuts => at(On::Release, Some("a"), &CUT),
            EndsAndStarts => with(&END, Action::StartRecording),
            Discards => press("a", &[Action::DiscardRecording]),
            DiscardsAndPasses => with(&[Action::DiscardRecording], Action::PassKey),
            DiscardsAndStarts => with(&[Action::DiscardRecording], Action::StartRecording),
            Cancels => return self.orders.cancel(),
            Worked(which) => {
                let nr = self.began.get(which).copied();
                return nr.map_or_else(Vec::new, |nr| self.orders.worked(nr));
            }
            BreaksOff => {
                if let Some(nr) = self.began.last() {
                    self.orders.broke_off(*nr);
                }
                return Vec::new();
            }
            Crashes => return self.orders.start_over(),
        };
        match self.orders.meets(&actions) {
            Meets::Taken => self.orders.take(actions),
            Meets::LeftOut => Vec::new(),
            Meets::BreaksOff => {
                self.orders.give_up_waiting();
                Vec::new()
            }
        }
    }

    fn which(&self, nr: DictationNr) -> usize {
        let at = self.began.iter().position(|one| *one == nr);
        at.unwrap_or_else(|| panic!("{nr:?} never began"))
    }

    fn began(&mut self, nr: DictationNr) -> usize {
        assert!(!self.began.contains(&nr), "{nr:?} began before");
        self.began.push(nr);
        self.began.len() - 1
    }

    fn came(&mut self, order: Order) -> Came {
        match order {
            Order::Start { nr, recording, .. } => Came::Start(self.began(nr), recording),
            Order::Reveal { nr, .. } => Came::Reveal(self.which(nr)),
            Order::Discard { nr, .. } => Came::Discard(self.which(nr)),
            Order::Cut {
                nr,
                goes_on_as,
                recording,
                ..
            } => {
                let of = self.which(nr);
                let on = if nr == goes_on_as {
                    of
                } else {
                    self.began(goes_on_as)
                };
                Came::Cut(of, on, recording)
            }
            Order::End { nr, .. } => Came::End(self.which(nr)),
            Order::PassKey { .. } => Came::Pass,
            Order::Press { .. } => unreachable!("no exit presses a key here"),
            Order::Cancel(found) => {
                assert!(!found.inserting, "nothing is put in here");
                Came::Cancel(found.recording, found.processing, found.again)
            }
        }
    }

    /// What must hold whatever is told: never two recordings at a time, an
    /// end only of the one that runs and one for each, no text without a
    /// recording that began, none that began gone but by an end, a discard,
    /// a cancel, a crash or by itself; the recorder says that it records
    /// exactly while one runs; and with everything over the queue is empty.
    pub(super) fn assert_sound(mut self, log: &[Happens]) {
        let mut runs: Option<usize> = None;
        let mut ended: Vec<usize> = Vec::new();
        for (one, (came, recorder)) in log.iter().zip(&self.seen) {
            for what in came {
                match *what {
                    Came::Start(which, _) => {
                        assert_eq!(runs, None, "{log:?}: two recordings");
                        runs = Some(which);
                    }
                    Came::Reveal(which) => assert_eq!(runs, Some(which), "{log:?}"),
                    Came::Discard(which) | Came::End(which) => {
                        assert_eq!(runs.take(), Some(which), "{log:?}: it doesn't run");
                        if matches!(what, Came::End(_)) {
                            assert!(!ended.contains(&which), "{log:?}: ended twice");
                            ended.push(which);
                        }
                    }
                    Came::Cut(which, on, _) => {
                        assert_eq!(runs, Some(which), "{log:?}: it doesn't run");
                        if on != which {
                            ended.push(which);
                        }
                        runs = Some(on);
                    }
                    Came::Cancel(recording, ..) => {
                        assert_eq!(runs.take().is_some(), recording, "{log:?}");
                    }
                    Came::Pass => {}
                }
            }
            if *one == BreaksOff {
                runs = None;
            }
            let says = matches!(recorder, Recorder::Records(_));
            assert_eq!(says, runs.is_some(), "{log:?}: what the recorder says");
        }
        self.orders.take(press("a", &[Action::DiscardRecording]));
        self.orders.give_up_waiting();
        for nr in self.began {
            assert_eq!(self.orders.worked(nr), [], "{log:?}: nothing waits");
        }
        assert!(self.orders.is_quiet(), "{log:?}: {:?}", self.orders);
    }
}

// ---- What the rules tell -----------------------------------------------------

/// A recording asked for.
struct Take {
    asked: usize,
    /// As asked for.
    kind: Recording,
    /// It goes on from the one before without a gap.
    cut: bool,
    /// `None` where it is over before.
    begins: Option<usize>,
    /// When it is over, and by what.
    over: Option<usize>,
}

const NEVER: usize = usize::MAX;

/// Whether `one` leaves the recording it meets over, for one that began or
/// one that waits.
fn is_over_by(one: Happens, began: bool) -> bool {
    match one {
        Ends | EndsAndStarts | Discards | DiscardsAndPasses | DiscardsAndStarts | Cancels
        | Crashes => true,
        OtherEnds | BreaksOff => began,
        ReleaseCuts => !began,
        // Cut, the same take goes on as the instruction.
        Cuts | Starts(_) | Reveals | Worked(_) => false,
    }
}

/// The recording `take` is at `at`, by the cuts and the reveals until then.
fn kind_at(log: &[Happens], take: &Take, at: usize) -> Recording {
    let mut kind = take.kind;
    for (moment, one) in log.iter().enumerate().take(at + 1).skip(take.asked + 1) {
        let began = take.begins.is_some_and(|begins| begins <= moment);
        match one {
            Cuts | ReleaseCuts if began => kind = Instruction,
            Reveals if kind == Secret => kind = Text,
            _ => {}
        }
    }
    kind
}

/// When the dictation that began as `which` and ended at `ended` is worked
/// through.
fn worked_at(log: &[Happens], which: usize, ended: usize) -> usize {
    let after = log.iter().enumerate().skip(ended + 1);
    after
        .filter(|(_, one)| **one == Worked(which) || **one == Crashes)
        .map(|(at, _)| at)
        .next()
        .unwrap_or(NEVER)
}

/// Whether the one that is over at `at` is worked on then.
fn has_work(log: &[Happens], at: usize) -> bool {
    matches!(log[at], Ends | OtherEnds | EndsAndStarts)
}

fn takes_of(log: &[Happens]) -> Vec<Take> {
    let mut takes: Vec<Take> = Vec::new();
    // When everything that ended so far is worked through.
    let mut free = 0;
    let mut began = 0;
    let mut from = 0;
    // The start in the exit that ended the last one.
    let mut chained: Option<(usize, bool)> = None;
    loop {
        let (asked, kind, cut) = match chained.take() {
            Some((at, cut)) => (at, Text, cut),
            None => {
                let next = log
                    .iter()
                    .enumerate()
                    .skip(from)
                    .find_map(|(at, one)| match one {
                        Starts(kind) => Some((at, *kind)),
                        EndsAndStarts | DiscardsAndStarts => Some((at, Text)),
                        _ => None,
                    });
                let Some((at, kind)) = next else {
                    return takes;
                };
                (at, kind, false)
            }
        };
        let would = if cut { asked } else { asked.max(free) };
        let mut take = Take {
            asked,
            kind,
            cut,
            begins: (would < log.len()).then_some(would),
            over: None,
        };
        take.over = (asked + 1..log.len()).find(|at| is_over_by(log[*at], *at >= would));
        // A crash is the end of the work it waits for and of itself.
        if take.over.is_some_and(|over| over <= would) {
            take.begins = None;
        }
        let over = take.over;
        let really = take.begins.is_some();
        takes.push(take);
        let Some(over) = over else {
            return takes;
        };
        if really {
            if has_work(log, over) {
                free = free.max(worked_at(log, began, over));
            }
            began += 1;
        }
        // Nothing before a crash is waited for.
        chained = match log[over] {
            EndsAndStarts => Some((over, really)),
            DiscardsAndStarts => Some((over, false)),
            _ => None,
        };
        from = over + 1;
    }
}

/// What comes of `log` by the rules, moment by moment.
pub(super) fn told(log: &[Happens]) -> Vec<Seen> {
    let takes = takes_of(log);
    let began: Vec<&Take> = takes.iter().filter(|take| take.begins.is_some()).collect();
    (0..log.len())
        .map(|at| {
            let mut came = Vec::new();
            let runs_into = |take: &&Take| {
                let begins = take.begins.unwrap_or(NEVER);
                begins < at && take.over.is_none_or(|over| over >= at)
            };
            // What the moment does to the one that runs.
            let running = began.iter().position(runs_into);
            let next = began.iter().position(|take| take.begins == Some(at));
            if log[at] == Cancels {
                let work: Vec<usize> = began
                    .iter()
                    .enumerate()
                    .filter_map(|(which, take)| {
                        let over = take.over.filter(|over| *over < at)?;
                        let works = has_work(log, over) && worked_at(log, which, over) > at;
                        works.then_some(over)
                    })
                    .collect();
                let cancelled = |over: &usize| log[*over..at].contains(&Cancels);
                let again = !work.is_empty() && work.iter().all(cancelled);
                came.push(Came::Cancel(running.is_some(), !work.is_empty(), again));
            } else if let Some(which) = running {
                let was = kind_at(log, began[which], at - 1);
                match log[at] {
                    Reveals if was == Secret => came.push(Came::Reveal(which)),
                    Cuts | ReleaseCuts => came.push(Came::Cut(which, which, Instruction)),
                    EndsAndStarts => came.push(Came::Cut(which, which + 1, Text)),
                    Ends | OtherEnds => came.push(Came::End(which)),
                    Discards | DiscardsAndPasses | DiscardsAndStarts | Crashes => {
                        came.push(Came::Discard(which));
                    }
                    _ => {}
                }
            }
            if log[at] == DiscardsAndPasses {
                came.push(Came::Pass);
            }
            if let Some(which) = next.filter(|which| !began[*which].cut) {
                came.push(Came::Start(which, kind_at(log, began[which], at)));
            }
            let now = takes
                .iter()
                .find(|take| take.asked <= at && take.over.is_none_or(|over| over > at));
            let recorder = now.map_or(Recorder::Nothing, |take| {
                let kind = kind_at(log, take, at);
                match take.begins {
                    Some(begins) if begins <= at => Recorder::Records(kind),
                    _ => Recorder::Waits(kind),
                }
            });
            (came, recorder)
        })
        .collect()
}
