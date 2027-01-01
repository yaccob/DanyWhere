//! What ends or starts a recording beside the workflow: DanyWhere's own
//! field and the services of the system (`own_recording` under `outside` in
//! `workflow-rules.json`), the way out while another app holds the keys
//! (`way_out` under `guards`), and the net under it all: what the microphone
//! does and what the state says never part for good.

use log::error;

use super::*;
use crate::append_text::KeyPlatform;
use crate::workflow::commands::toggle;
use crate::workflow::{TOGGLE, TOGGLE_POST_PROCESS};

/// A recording that belongs to no workflow.
#[derive(Debug, Clone)]
pub(super) struct Own {
    binding_id: String,
    /// Its dictation, once it began; else it waits for the one at work.
    began: Option<DictationNr>,
    /// It records the spoken instruction.
    instructs: bool,
    /// The key that cut it to its instruction, as long as it is down and no
    /// tap: its id, the key, since when, and the workflow it was read in.
    cut_by: Option<(String, String, u64, Option<Followed>)>,
}

impl Own {
    /// Its binding, once it runs.
    pub(super) fn binding_id(&self) -> Option<String> {
        self.began.map(|_| self.binding_id.clone())
    }

    /// The key that cut it, as long as it is down and no tap, and since when.
    pub(super) fn cut_since(&self) -> Option<(&str, u64)> {
        let (_, keys, since_ms, _) = self.cut_by.as_ref()?;
        Some((keys, *since_ms))
    }

    pub(super) fn cut_since_mut(&mut self) -> Option<(&str, &mut u64)> {
        let (_, keys, since_ms, _) = self.cut_by.as_mut()?;
        Some((keys, since_ms))
    }

    /// It has begun nothing yet, or letting go of a key that is down ends it.
    pub(super) fn waits_or_is_held(&self) -> bool {
        self.began.is_none() || self.cut_by.is_some()
    }

    /// The microphone couldn't be cut: it records the text on, and its key
    /// may cut it again.
    pub(super) fn not_cut(&mut self) -> Option<DictationNr> {
        self.instructs = false;
        self.cut_by = None;
        self.began
    }
}

impl ByRules {
    /// A person cancels.
    pub(super) fn cancel(&mut self, effects: &mut Vec<Effect>) {
        self.own = None;
        self.happens(&Happening::Cancel, self.now_ms, effects);
    }

    /// The command of the workflow the toggle of one's own that starts under
    /// `binding_id` and ends with `end` stands for, where it starts a
    /// recording from here.
    fn as_command(&self, binding_id: &str, end: Option<&EndChoice>) -> Option<&'static str> {
        let ready = self.ready.as_ref()?;
        let starts = |name: &str| {
            let mut exits = ready.evaluator.possible(&self.place).into_iter();
            exits.any(|exit| {
                exit.on == On::Command
                    && exit.keys.as_deref() == Some(name)
                    && ready.starts(exit).is_some()
            })
        };
        let names = [TOGGLE, TOGGLE_POST_PROCESS].into_iter();
        names.filter(|name| starts(name)).find(|name| {
            toggle(&ready.kept.made, name)
                .is_some_and(|toggle| toggle.binding_id == binding_id && Some(&toggle.end) == end)
        })
    }

    /// A command from outside. Where the profile in front, in which the app
    /// read it, says otherwise than the workflow the recording is in how it
    /// ends one, that profile's end counts.
    pub(super) fn command(
        &mut self,
        command: &crate::workflow::commands::Command,
        effects: &mut Vec<Effect>,
    ) {
        let here = self.ready.as_ref().map(|ready| &ready.kept.made);
        let read_here = here.map(|made| crate::workflow::commands::read(made, command.name));
        let end = command
            .end
            .clone()
            .filter(|_| read_here.as_ref() != Some(command));
        let at = effects.len();
        let happens = Happening::Command(command.name.to_string());
        self.happens(&happens, self.now_ms, effects);
        for effect in &mut effects[at..] {
            if let (Effect::Stop { end: of, .. }, Some(end)) = (effect, &end) {
                *of = end.clone();
            }
        }
    }

    /// A press of the field that dictates into itself, or a service's start:
    /// it ends the recording that runs, or starts one of its own. The field's
    /// goes through the workflow where that has a box for what it is, so its
    /// keys mean there what they mean in the state that leads to.
    pub(super) fn own(
        &mut self,
        binding_id: String,
        ends: Option<EndChoice>,
        effects: &mut Vec<Effect>,
    ) {
        let waits = self.own.as_ref().is_some_and(|own| own.began.is_none());
        let records = self.own.is_some() || self.orders.recorder() != Recorder::Nothing;
        let command = self.as_command(&binding_id, ends.as_ref());
        if let Some(name) = command.filter(|_| !records) {
            let command = Happening::Command(name.to_string());
            self.happens(&command, self.now_ms, effects);
            return;
        }
        match (ends, records) {
            (Some(_), true) if waits => self.own = None,
            (Some(end), true) => self.end_from_outside(end, None, effects),
            (None, true) => {}
            // Only what a person asks for again is waited for.
            (None, false) if self.orders.at_work() => {}
            (_, false) => {
                self.begun_in = self.read_in();
                self.own = Some(Own {
                    binding_id,
                    began: None,
                    instructs: false,
                    cut_by: None,
                });
                self.begin_own(effects);
            }
        }
    }

    /// The recording of one's own that waits begins, once nothing is at work.
    pub(super) fn begin_own(&mut self, effects: &mut Vec<Effect>) {
        let Some(own) = self.own.as_mut().filter(|own| own.began.is_none()) else {
            return;
        };
        if let Some(nr) = self.orders.begins_outside(self.clock.end_of(self.now_ms)) {
            own.began = Some(nr);
            effects.push(Effect::Start {
                binding_id: own.binding_id.clone(),
                hotkey_string: String::new(),
            });
        }
    }

    /// `event` of a key during a recording of one's own, whether it is that
    /// recording's: a key that ends a recording ends it, with that key's end;
    /// one that begins the instruction in a recording of the text begins it
    /// here, and its release ends it once it was held. What the same key
    /// means in several states counts by the first exit that has it.
    pub(super) fn key_in_own(
        &mut self,
        event: &Happening,
        at_ms: u64,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let (Some(ready), Some(own)) = (self.ready.clone(), self.own.clone()) else {
            return false;
        };
        if let (Happening::Release(keys), Some((id, cut_by, since, ran))) = (event, &own.cut_by) {
            if crate::key_sides::same_press(cut_by, keys) {
                if let Some(own) = &mut self.own {
                    own.cut_by = None;
                }
                if at_ms - since >= ready.whole.workflow.hold_ms {
                    let by = Some((ran.clone(), cut_by.clone()));
                    self.end_from_outside(EndChoice::Instruction(id.clone()), by, effects);
                }
                return true;
            }
        }
        // The workflow rests meanwhile, but knows what goes up.
        let Some(keys) = pressed(event) else {
            return false;
        };
        if own.began.is_none() {
            // While it waits, the key that asks for the same start takes it
            // back, and no other one does anything.
            let exit = ready.evaluator.pressed_exit(&self.place, keys, |_| false);
            if exit.and_then(|exit| ready.starts(exit)) == Some(own.binding_id) {
                self.own = None;
            }
            return true;
        }
        let made_with = ready.kept.made_with;
        let platform = made_with.map_or_else(KeyPlatform::current, |with| with.1);
        let named = ready.presses_with_more(platform);
        let is_it = |(name, _): &&(String, &Exit)| crate::key_sides::same_press(name, keys);
        // What is drawn for that very combination, else what it counts as.
        let first = named.iter().find(is_it).map(|(_, exit)| exit.keys.clone());
        let exits = || {
            let all = named.iter().filter(is_it).map(|(_, exit)| *exit);
            all.filter(|exit| Some(&exit.keys) == first.as_ref())
        };
        let cuts = exits().find_map(|exit| match ready.decided(exit).first() {
            Some(Decision::Instruction { id }) => Some(id.clone()),
            _ => None,
        });
        let read_in = self.read_in();
        if let Some(id) = cuts {
            if let Some(running) = self.own.as_mut().filter(|own| !own.instructs) {
                running.instructs = true;
                running.cut_by = Some((id.clone(), keys.to_string(), at_ms, read_in));
                let steps = [
                    Action::StopRecording,
                    Action::Recognize,
                    Action::StartInstruction,
                ];
                self.takes_outside(&steps);
                effects.push(Effect::BeginInstruction {
                    binding_id: own.binding_id,
                    instruction_id: id,
                    pressed_at: self.clock.at(at_ms).unwrap_or_else(Instant::now),
                });
            }
            return true;
        }
        let end = exits().find_map(|exit| {
            let mut decided = ready.decided(exit).into_iter();
            decided.find_map(|decision| match decision {
                Decision::Stop(end) => Some((end, exit.keys.clone())),
                _ => None,
            })
        });
        // One that starts but ends nothing leaves it alone, as in a recording.
        if let Some((end, by)) = end {
            self.end_from_outside(end, by.map(|by| (read_in, by)), effects);
        }
        true
    }

    /// A service ends what records, or "Copy Last Transcript", which says no end:
    /// it is that of the key the recording began with, read where that was.
    pub(super) fn finish(&mut self, end: Option<EndChoice>, effects: &mut Vec<Effect>) {
        let own = self.own.as_ref().and_then(Own::binding_id);
        let binding_id = own.or(self.runs.as_ref().map(|runs| runs.binding_id.clone()));
        let Some(binding_id) = binding_id else {
            return;
        };
        let by = end
            .is_none()
            .then(|| (self.begun_in.clone(), String::new()));
        let end = end
            .or_else(|| crate::start_keys::end_as_press(&binding_id))
            .unwrap_or(EndChoice::Start(binding_id));
        self.end_from_outside(end.by_no_key(), by, effects);
    }

    /// The microphone and the run are apart: the recording of `binding_id`
    /// ends with what it holds, also one the run knows nothing of.
    pub(super) fn ends_by_itself(&mut self, binding_id: String, effects: &mut Vec<Effect>) {
        self.past = None;
        self.end_from_outside(EndChoice::AsSpoken, None, effects);
        if effects.is_empty() {
            self.at_work = Some(self.orders.at_work_from_outside());
            effects.push(Effect::Stop {
                binding_id,
                hotkey_string: String::new(),
                kept: crate::workflow::orders::KeptKeys::default(),
                end: EndChoice::AsSpoken,
                exit: None,
            });
        }
    }

    /// Whether this press is the way out of the recording that runs: another
    /// app holds its end keys, and no key holds it.
    pub(super) fn leaves_by_way_out(&self) -> bool {
        let records = Recorder::Records(Recording::Text);
        let instructs = Recorder::Records(Recording::Instruction);
        self.way_out && [records, instructs].contains(&self.orders.recorder()) && !self.is_held()
    }

    /// The recording that runs ends with `end`, which no exit stands for; where a
    /// key says it, `by` is the workflow that was read in and the key, if it was
    /// pressed for that. Whoever settles the end follows it from there
    /// (`app_profiles::settle_at_end`). The workflow is where a recording that
    /// breaks off leads.
    pub(super) fn end_from_outside(
        &mut self,
        end: EndChoice,
        by: Option<(Option<Followed>, String)>,
        effects: &mut Vec<Effect>,
    ) {
        let (read_in, keys) = by.unwrap_or_default();
        let exit = read_in.zip(Some(String::new()));
        if let Some(own) = self.own.take() {
            let orders = self.takes_outside(&[Action::StopRecording]);
            let ended = orders.into_iter().find_map(|order| match order {
                Order::End { nr, kept, .. } => Some((nr, kept)),
                _ => None,
            });
            if let Some((nr, kept)) = ended {
                self.at_work = Some(nr);
                effects.push(Effect::Stop {
                    binding_id: own.binding_id,
                    hotkey_string: keys,
                    kept,
                    end,
                    exit,
                });
            }
            return;
        }
        let orders = self.takes_outside(&[Action::StopRecording]);
        let (mut ended, said) = (Vec::new(), (end, exit));
        self.carry_out(orders, &mut ended);
        for effect in &mut ended {
            if let Effect::Stop { end, exit, .. } = effect {
                (*end, *exit) = said.clone();
            }
        }
        effects.extend(ended);
        self.leaves();
    }

    /// The queue's orders for `actions`, which stand at no exit.
    fn takes_outside(&mut self, actions: &[Action]) -> Vec<Order> {
        let steps = actions.iter().cloned();
        self.orders.take(Actions {
            from: Source {
                layer: self.layer.clone(),
                exit: String::new(),
                on: On::Command,
                keys: None,
                pressed: None,
                start: None,
            },
            steps: steps.map(crate::workflow::Step::of).collect(),
            at: self.clock.end_of(self.now_ms),
        })
    }

    /// The state goes where a recording that breaks off leads.
    fn leaves(&mut self) {
        if let Some(ready) = &self.ready {
            let fails = Happening::Fail;
            let answer = ready.evaluator.step(&self.place, &fails, self.now_ms);
            self.stands_after(answer);
        }
    }

    /// The net. The microphone runs, but the state records nothing: what was
    /// spoken is worked on and goes in. The state records, but nothing runs
    /// or waits: back where a recording that breaks off leads. Neither can
    /// happen while the parts do what their rules say, so a test fails on it.
    pub(super) fn hold_together(&mut self, effects: &mut Vec<Effect>) {
        if self.own.is_some() {
            return;
        }
        let runs = matches!(self.orders.recorder(), Recorder::Records(_));
        let waits = matches!(self.orders.recorder(), Recorder::Waits(_));
        if self.records() == (runs || waits) {
            return;
        }
        error!("The run by the rules came apart: {}", self.whereabouts());
        self.torn += 1;
        if runs {
            let place = self.place.clone();
            self.end_from_outside(EndChoice::AsSpoken, None, effects);
            self.stands_at(place);
        } else {
            self.orders.give_up_waiting();
            self.leaves();
        }
    }
}
