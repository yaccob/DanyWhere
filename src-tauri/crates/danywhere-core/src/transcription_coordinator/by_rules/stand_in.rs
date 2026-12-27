//! A stand-in for `workflow::orders::Orders`, built beside this and still
//! empty, by its form as far as the shell needs it. It goes with the push that
//! fills its own.

use crate::workflow::keys::same_key;
use crate::workflow::orders::{Actions, DictationNr, Meets, Order, Recorder, Recording, Source};
use crate::workflow::{Action, On, Step};
use crate::transcription_coordinator::Cancelling;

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
