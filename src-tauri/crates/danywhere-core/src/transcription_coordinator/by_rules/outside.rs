//! What ends or starts a recording beside the workflow: DanyWhere's own
//! field and the services of the system (`own_recording` under `outside` in
//! `workflow-rules.json`), the way out while another app holds the keys
//! (`way_out` under `guards`), and the net under it all: what the microphone
//! does and what the state says never part for good.

use log::error;

use super::*;

/// A recording that belongs to no workflow.
#[derive(Debug, Clone)]
pub(super) struct Own {
    binding_id: String,
    /// How its own end ends it, where whoever started it said so.
    end: Option<EndChoice>,
    /// Else it waits for the dictation at work.
    began: bool,
}

impl Own {
    pub(super) fn runs(&self) -> bool {
        self.began
    }

    /// Its binding, once it runs.
    pub(super) fn binding_id(&self) -> Option<String> {
        self.began.then(|| self.binding_id.clone())
    }
}

impl ByRules {
    /// A press of the field that dictates into itself, or a service's start:
    /// it ends the recording that runs, or starts one of its own.
    pub(super) fn own(
        &mut self,
        binding_id: String,
        ends: Option<EndChoice>,
        effects: &mut Vec<Effect>,
    ) {
        let waits = self.own.as_ref().is_some_and(|own| !own.began);
        let records = self.own.is_some() || self.orders.recorder() != Recorder::Nothing;
        match (ends, records) {
            (Some(_), true) if waits => self.own = None,
            (Some(end), true) => self.end_from_outside(end, effects),
            (None, true) => {}
            // Only what a person asks for again is waited for.
            (None, false) if self.orders.at_work() => {}
            (end, false) => {
                self.own = Some(Own {
                    binding_id,
                    end,
                    began: false,
                });
                self.begin_own(effects);
            }
        }
    }

    /// The recording of one's own that waits begins, once nothing is at work.
    pub(super) fn begin_own(&mut self, effects: &mut Vec<Effect>) {
        let at_work = self.at_work.is_some();
        if let Some(own) = self.own.as_mut().filter(|own| !own.began && !at_work) {
            own.began = true;
            effects.push(Effect::Start {
                binding_id: own.binding_id.clone(),
                hotkey_string: String::new(),
            });
        }
    }

    /// `press` during a recording of one's own: a dictation key ends it, as
    /// that key ends a recording, and does nothing else.
    pub(super) fn press_in_own(&mut self, press: &Happening, effects: &mut Vec<Effect>) {
        let (Happening::Press(keys), Some(ready)) = (press, self.ready.clone()) else {
            return;
        };
        let exits = ready.whole.workflow.exits.iter();
        let mut pressed = exits.filter(|exit| {
            let named = exit.keys.as_deref();
            exit.on == On::Press
                && named.is_some_and(|named| crate::key_sides::same_press(named, keys))
        });
        let end = pressed.clone().find_map(|exit| {
            let mut decided = ready.decided(exit).into_iter();
            decided.find_map(|decision| match decision {
                Decision::Stop(end) => Some(end),
                _ => None,
            })
        });
        let starts = pressed.any(|exit| ready.idle.contains(&exit.from));
        let own = self.own.as_ref().and_then(|own| own.end.clone());
        if let Some(end) = end.or(own.filter(|_| starts)) {
            self.end_from_outside(end, effects);
        }
    }

    /// A service ends what records.
    pub(super) fn finish(&mut self, end: Option<EndChoice>, effects: &mut Vec<Effect>) {
        let own = self.own.as_ref().and_then(Own::binding_id);
        let binding_id = own.or(self.runs.as_ref().map(|runs| runs.binding_id.clone()));
        let Some(binding_id) = binding_id else {
            return;
        };
        let end = end
            .or_else(|| crate::start_keys::end_as_press(&binding_id))
            .unwrap_or(EndChoice::Start(binding_id));
        self.end_from_outside(end.by_no_key(), effects);
    }

    /// Whether this press is the way out of the recording that runs: another
    /// app holds its end keys, and no key holds it.
    pub(super) fn leaves_by_way_out(&self) -> bool {
        let records = Recorder::Records(Recording::Text);
        let instructs = Recorder::Records(Recording::Instruction);
        self.way_out && [records, instructs].contains(&self.orders.recorder()) && !self.is_held()
    }

    /// The recording that runs ends with `end`, which no exit stands for;
    /// the workflow is where a recording that breaks off leads.
    pub(super) fn end_from_outside(&mut self, end: EndChoice, effects: &mut Vec<Effect>) {
        if let Some(own) = self.own.take().filter(|own| own.began) {
            self.at_work = Some(self.orders.at_work_from_outside());
            effects.push(Effect::Stop {
                binding_id: own.binding_id,
                hotkey_string: String::new(),
                end,
            });
            return;
        }
        let actions = Actions {
            from: Source {
                layer: self.layer.clone(),
                exit: String::new(),
                on: On::Command,
                keys: None,
            },
            steps: vec![crate::workflow::Step::of(Action::StopRecording)],
        };
        let orders = self.orders.take(actions);
        let mut ended = Vec::new();
        self.carry_out(orders, &mut ended);
        for effect in &mut ended {
            if let Effect::Stop { end: of, .. } = effect {
                *of = end.clone();
            }
        }
        effects.extend(ended);
        self.leaves();
    }

    /// The state goes where a recording that breaks off leads.
    fn leaves(&mut self) {
        if let Some(ready) = &self.ready {
            let evaluator = Evaluator::of(&ready.whole.workflow);
            let answer = evaluator.step(&self.place, &Happening::Fail, self.now_ms);
            self.place = answer.place;
            self.next_hold = answer.next_hold;
        }
    }

    /// The net. The microphone runs, but the state records nothing: what was
    /// spoken is worked on and goes in. The state records, but nothing runs
    /// or waits: back where a recording that breaks off leads. Neither can
    /// happen while the parts do what their rules say, so a test fails on it.
    pub(super) fn hold_together(&mut self, effects: &mut Vec<Effect>) {
        let runs = matches!(self.orders.recorder(), Recorder::Records(_));
        let waits = matches!(self.orders.recorder(), Recorder::Waits(_));
        if self.records() == (runs || waits) {
            return;
        }
        error!(
            "The run by the rules came apart: {}",
            self.whereabouts()
        );
        self.torn += 1;
        if runs {
            let place = self.place.clone();
            self.end_from_outside(EndChoice::InsertOnly, effects);
            self.place = place;
        } else {
            self.orders.give_up_waiting();
            self.leaves();
        }
    }
}
