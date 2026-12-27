//! Stand-ins for the two parts built beside this one, by their form only as
//! far as the shell needs them: `key_reports::KeyReports` and
//! `workflow::orders::Orders`, whose own are still empty. Each goes with the
//! push that fills its own.

use std::collections::VecDeque;

use crate::key_reports::{Down, KeyEvent, KeyOn, Repeat, Report, What, GRACE_MS};
use crate::workflow::keys::same_key;
use crate::workflow::orders::{Actions, DictationNr, Meets, Order, Recorder, Recording, Source};
use crate::workflow::{Action, On, Step};
use crate::transcription_coordinator::Cancelling;

/// A key that is down as far as it was reported.
#[derive(Debug, Clone)]
struct Pressed {
    keys: String,
    since_ms: u64,
    held: bool,
    down: Down,
    /// When it went up, while that waits for a press that takes it back.
    up_ms: Option<u64>,
}

/// `key_reports::KeyReports`.
#[derive(Debug, Clone, Default)]
pub(crate) struct KeyReports {
    waiting: VecDeque<Report>,
    down: Vec<Pressed>,
    at_ms: u64,
}

impl KeyReports {
    pub(crate) fn report(&mut self, report: Report) {
        if !report.own {
            self.waiting.push_back(report);
        }
    }

    /// The release that has waited long enough by `now_ms`.
    fn settled(&mut self, now_ms: u64) -> Option<KeyEvent> {
        let is_due = |key: &Pressed| key.up_ms.is_some_and(|up| up + GRACE_MS <= now_ms);
        let at = self.down.iter().position(is_due)?;
        Some(self.up(at, false))
    }

    fn up(&mut self, at: usize, lost: bool) -> KeyEvent {
        let key = self.down.remove(at);
        KeyEvent {
            on: KeyOn::Release,
            keys: key.keys,
            at_ms: key.up_ms.unwrap_or(self.at_ms),
            lost,
        }
    }

    pub(crate) fn next(
        &mut self,
        now_ms: u64,
        hold_ms: impl Fn(&str) -> Option<u64>,
    ) -> Option<KeyEvent> {
        let until = self.waiting.front().map_or(now_ms, |next| next.at_ms);
        // A hold time that passes before what follows it, the earliest first.
        let due = |key: &Pressed| {
            let counts = !key.held && !key.down.hold_reported;
            let due = key.since_ms + hold_ms(&key.keys).filter(|_| counts)?;
            (due <= until && key.up_ms.is_none_or(|up| due <= up)).then_some(due)
        };
        let holds = self.down.iter().enumerate();
        let holds = holds.filter_map(|(at, key)| Some((due(key)?, at)));
        if let Some((due, at)) = holds.min() {
            let key = &mut self.down[at];
            key.held = true;
            self.at_ms = self.at_ms.max(due);
            return Some(KeyEvent {
                on: KeyOn::Hold,
                keys: key.keys.clone(),
                at_ms: self.at_ms,
                lost: false,
            });
        }
        if let Some(event) = self.settled(until) {
            return Some(event);
        }
        while let Some(report) = self.waiting.pop_front() {
            self.at_ms = self.at_ms.max(report.at_ms);
            let known = |key: &Pressed| same_key(&key.keys, &report.keys);
            let at = self.down.iter().position(known);
            match report.what {
                What::Down(_) if at.is_some_and(|at| self.down[at].up_ms.is_some()) => {
                    // A repeat reported as a release and a press.
                    self.down[at.unwrap_or_default()].up_ms = None;
                }
                What::Down(down) => {
                    // Another key's press settles a release that waits, and
                    // one that is no repeat makes up for a release nobody heard.
                    let waits = self.down.iter().position(|key| key.up_ms.is_some());
                    let lost = at.filter(|_| down.repeat == Repeat::No);
                    if let Some(first) = waits.or(lost) {
                        self.waiting.push_front(report);
                        return Some(self.up(first, waits.is_none()));
                    }
                    if at.is_some() || down.repeat == Repeat::Yes {
                        continue;
                    }
                    self.down.push(Pressed {
                        keys: report.keys.clone(),
                        since_ms: self.at_ms,
                        held: false,
                        down,
                        up_ms: None,
                    });
                    return Some(KeyEvent {
                        on: KeyOn::Press,
                        keys: report.keys,
                        at_ms: self.at_ms,
                        lost: false,
                    });
                }
                What::Held => {
                    let Some(key) = at.map(|at| &mut self.down[at]).filter(|key| !key.held) else {
                        continue;
                    };
                    key.held = true;
                    return Some(KeyEvent {
                        on: KeyOn::Hold,
                        keys: key.keys.clone(),
                        at_ms: self.at_ms,
                        lost: false,
                    });
                }
                What::Up => {
                    let Some(at) = at else { continue };
                    self.down[at].up_ms.get_or_insert(self.at_ms);
                    if self.down[at].down.held_back {
                        return Some(self.up(at, false));
                    }
                }
                What::Unheard => {}
            }
            let until = self.waiting.front().map_or(now_ms, |next| next.at_ms);
            if let Some(event) = self.settled(until) {
                return Some(event);
            }
        }
        None
    }

    pub(crate) fn next_due(&self, hold_ms: impl Fn(&str) -> Option<u64>) -> Option<u64> {
        let due = |key: &Pressed| match key.up_ms {
            Some(up) => Some(up + GRACE_MS),
            None if key.held || key.down.hold_reported => None,
            None => Some(key.since_ms + hold_ms(&key.keys)?),
        };
        self.down.iter().filter_map(due).min()
    }

    pub(crate) fn down(&self) -> Vec<&str> {
        self.down.iter().map(|key| key.keys.as_str()).collect()
    }
}

/// The recording there is, or the start that waits.
#[derive(Debug, Clone)]
struct Open {
    nr: DictationNr,
    recording: Recording,
    from: Source,
    step: Step,
    began: bool,
}

/// `workflow::orders::Orders`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Orders {
    /// Gives the numbers.
    numbers: crate::workflow::orders::Orders,
    open: Option<Open>,
    at_work: Option<(DictationNr, bool)>,
    inserting: Vec<DictationNr>,
    inserting_cancelled: bool,
}

fn starts(step: &Step) -> Option<Recording> {
    match step.action {
        Action::StartRecording => Some(Recording::Text),
        Action::StartSecret => Some(Recording::Secret),
        Action::StartInstruction => Some(Recording::Instruction),
        _ => None,
    }
}

impl Orders {
    fn waits(&self) -> Option<&Open> {
        self.open.as_ref().filter(|open| !open.began)
    }

    pub(crate) fn meets(&self, actions: &Actions) -> Meets {
        let Some(waiting) = self.waits() else {
            return Meets::Taken;
        };
        let from = &actions.from;
        let instructs = |step: &Step| step.action == Action::StartInstruction;
        if actions.steps.iter().any(instructs) {
            return match from.on {
                On::Release => Meets::BreaksOff,
                _ => Meets::LeftOut,
            };
        }
        let same = match (&from.keys, &waiting.from.keys) {
            (Some(a), Some(b)) if from.on == On::Command => a == b,
            (Some(a), Some(b)) => same_key(a, b),
            _ => false,
        };
        match from.on {
            On::Press | On::Command if !same => Meets::LeftOut,
            _ => Meets::Taken,
        }
    }

    pub(crate) fn take(&mut self, actions: Actions) -> Vec<Order> {
        let mut orders = Vec::new();
        let Actions { from, steps } = actions;
        let mut rest = steps.iter().enumerate();
        while let Some((at, step)) = rest.next() {
            if let Some(recording) = starts(step) {
                let open = Open {
                    nr: self.numbers.at_work_from_outside(),
                    recording,
                    from: from.clone(),
                    step: step.clone(),
                    began: false,
                };
                self.open = Some(open);
                orders.extend(self.begin());
                continue;
            }
            match step.action {
                Action::PassKey => orders.push(Order::PassKey {
                    from: from.clone(),
                    step: step.clone(),
                }),
                Action::RevealRecording => {
                    if let Some(open) = &mut self.open {
                        open.recording = Recording::Text;
                        if open.began {
                            orders.push(Order::Reveal {
                                nr: open.nr,
                                from: from.clone(),
                            });
                        }
                    }
                }
                Action::DiscardRecording => {
                    if let Some(open) = self.open.take().filter(|open| open.began) {
                        orders.push(Order::Discard {
                            nr: open.nr,
                            was: open.recording,
                        });
                    }
                }
                Action::StopRecording => {
                    let cut = steps[at..].iter().position(|step| starts(step).is_some());
                    let last = cut.map_or(steps.len(), |cut| at + cut + 1);
                    let done = steps[at..last].to_vec();
                    rest = steps.iter().enumerate();
                    rest.nth(last - 1);
                    let Some(open) = self.open.as_mut().filter(|open| open.began) else {
                        self.open = None;
                        continue;
                    };
                    let nr = open.nr;
                    if cut.is_some() {
                        open.recording = Recording::Instruction;
                        orders.push(Order::Cut {
                            nr,
                            goes_on_as: nr,
                            recording: Recording::Instruction,
                            from: from.clone(),
                            steps: done,
                        });
                    } else {
                        self.open = None;
                        self.at_work = Some((nr, false));
                        self.inserting_cancelled = false;
                        orders.push(Order::End {
                            nr,
                            from: from.clone(),
                            steps: done,
                        });
                    }
                }
                _ => {}
            }
        }
        orders
    }

    fn begin(&mut self) -> Option<Order> {
        if self.at_work.is_some() {
            return None;
        }
        let open = self.open.as_mut().filter(|open| !open.began)?;
        open.began = true;
        Some(Order::Start {
            nr: open.nr,
            recording: open.recording,
            from: open.from.clone(),
            step: open.step.clone(),
        })
    }

    pub(crate) fn worked(&mut self, nr: DictationNr) -> Vec<Order> {
        if self.at_work.is_none_or(|(at_work, _)| at_work != nr) {
            return Vec::new();
        }
        self.at_work = None;
        self.begin().into_iter().collect()
    }

    pub(crate) fn cancel(&mut self) -> Vec<Order> {
        let open = self.open.take().filter(|open| open.began);
        let newer_shows = match (&open, self.at_work) {
            (Some(open), _) => open.recording != Recording::Secret,
            (None, Some((_, cancelled))) => !cancelled,
            (None, None) => false,
        };
        let inserting = !self.inserting.is_empty() && !self.inserting_cancelled && !newer_shows;
        self.inserting_cancelled |= inserting;
        let again = self.at_work.is_some_and(|(_, cancelled)| cancelled);
        if let Some((_, cancelled)) = &mut self.at_work {
            *cancelled = true;
        }
        vec![Order::Cancel(Cancelling {
            recording: open.is_some(),
            processing: self.at_work.is_some(),
            again,
            inserting,
        })]
    }

    pub(crate) fn broke_off(&mut self, nr: DictationNr) {
        self.open.take_if(|open| open.nr == nr);
    }

    pub(crate) fn not_cut(&mut self, nr: DictationNr) {
        if let Some(open) = self.open.as_mut().filter(|open| open.nr == nr) {
            open.recording = Recording::Text;
        }
    }

    pub(crate) fn give_up_waiting(&mut self) {
        self.open.take_if(|open| !open.began);
    }

    pub(crate) fn inserting(&mut self, nr: DictationNr) {
        self.inserting.push(nr);
    }

    pub(crate) fn inserted(&mut self, nr: DictationNr) {
        self.inserting.retain(|one| *one != nr);
        if self.inserting.is_empty() {
            self.inserting_cancelled = false;
        }
    }

    pub(crate) fn at_work_from_outside(&mut self) -> DictationNr {
        let nr = self.numbers.at_work_from_outside();
        self.at_work = Some((nr, false));
        nr
    }

    pub(crate) fn recorder(&self) -> Recorder {
        match &self.open {
            Some(open) if open.began => Recorder::Records(open.recording),
            Some(open) => Recorder::Waits(open.recording),
            None => Recorder::Nothing,
        }
    }

    pub(crate) fn at_work(&self) -> bool {
        self.at_work.is_some()
    }
}
