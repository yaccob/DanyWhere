//! What the run says of itself to whoever publishes it: which circle each
//! workflow is in, whether a key holds the recording, whether one ends it.

use super::*;
use crate::append_text::KeyPlatform;
use crate::transcription_coordinator::standing::KeysOf;
use crate::workflow::registration::by_state::{with_more, KeysNow};
use crate::workflow::{Followed, REST};

impl ByRules {
    /// Whether a dictation is worked on.
    pub(super) fn at_work(&self) -> bool {
        self.at_work.is_some()
    }

    /// The binding the recording runs under; empty without one.
    pub(super) fn binding_id(&self) -> String {
        let own = self.own.as_ref().and_then(Own::binding_id);
        let runs = self.runs.as_ref().map(|runs| runs.binding_id.clone());
        own.or(runs).unwrap_or_default()
    }

    /// The binding of a recording of the text that a key began and none
    /// holds.
    pub(super) fn tapped_binding(&self) -> Option<String> {
        let runs = self.runs.as_ref().filter(|runs| runs.by_key)?;
        let text = self.orders.recorder() == Recorder::Records(Recording::Text);
        (text && self.is_locked()).then(|| runs.binding_id.clone())
    }

    /// The key that went down last and still is.
    pub(super) fn last_down(&self) -> Option<String> {
        self.place.down.last().map(|down| down.keys.clone())
    }

    pub(super) fn is_down(&self, keys: &str) -> bool {
        let same = |down: &str| crate::workflow::keys::same_key(down, keys);
        self.place.down.iter().any(|down| same(&down.keys))
    }

    /// Whether letting go of a key now would drop the recording.
    pub(super) fn would_drop(&self) -> bool {
        self.after_letting_go().any(|answer| {
            let mut acts = answer.acts.iter();
            acts.any(|act| act.step.action == Action::DiscardRecording)
        })
    }

    /// What letting go of each key that is down would do, the last one first.
    fn after_letting_go(&self) -> impl Iterator<Item = Answer> + '_ {
        let down = self.place.down.iter().rev();
        down.filter_map(|down| {
            let ready = self.ready.as_ref()?;
            let release = Happening::Release(down.keys.clone());
            Some(ready.evaluator.step(&self.place, &release, down.since_ms))
        })
    }

    /// The workflow the recording follows.
    pub(super) fn followed(&self) -> Option<Followed> {
        let ready = self.ready.as_ref()?;
        self.runs.as_ref()?;
        Some(Followed {
            layer: self.layer.clone()?,
            kept: ready.kept.clone(),
        })
    }

    /// The circle without a recording each workflow is in that isn't at rest,
    /// or came from, and the keys down.
    pub(super) fn stands(&self) -> (Vec<(Arc<Kept>, u32)>, Vec<String>) {
        let own = self.ready.iter().map(|ready| (ready, &self.place));
        let all = own.chain(self.homes.all());
        let circles = all.filter_map(|(ready, place)| {
            let idle = ready.idle.contains(&place.state);
            let state = match idle {
                true => place.state,
                false => place.origin.state,
            };
            // One made to complete the workflow only waits for releases, on
            // the way to rest, and nobody registers keys for it.
            let kept = &ready.kept;
            let drawn = kept.made.workflow.circle_numbers().contains(&state);
            let drawn = drawn && !kept.only_waits(state);
            (state != REST && drawn).then(|| (ready.kept.clone(), state))
        });
        let held = self.reports.down();
        let held = held.into_iter().map(str::to_string).collect();
        (circles.collect(), held)
    }

    /// What the state the run is in needs registered.
    pub(super) fn needs(&self) -> Option<KeysOf> {
        let held = self.reports.down();
        let held: Vec<String> = held.into_iter().map(str::to_string).collect();
        // While a start waits nothing is recorded yet: whoever types is where
        // it was asked for, or in the workflow in front since.
        if let Some((ready, place)) = self.typed_in() {
            let platform = platform_of(&ready);
            return Some(KeysOf {
                kept: ready.kept.clone(),
                now: KeysNow::at(&ready.evaluator, &place, &held, platform),
            });
        }
        self.ready.as_ref().map(|ready| KeysOf {
            kept: ready.kept.clone(),
            now: self.keys_now(ready, &held),
        })
    }

    /// Whether a press of `keys` would change nothing now: what the tests hold
    /// the keys registered against.
    #[cfg(test)]
    pub(in super::super) fn means_nothing(&self, keys: &str) -> bool {
        let (mut run, mut effects) = (self.clone(), Vec::new());
        run.happens(
            &Happening::Press(keys.to_string()),
            self.now_ms,
            &mut effects,
        );
        effects.is_empty() && run.place.state == self.place.state
    }

    /// Whether a start waits for the dictation at work.
    pub(in super::super) fn waits(&self) -> bool {
        matches!(self.orders.recorder(), Recorder::Waits(_))
    }

    /// Whether the main key of `keys` is down, as it was reported.
    #[cfg(test)]
    pub(in super::super) fn has_down(&self, keys: &str) -> bool {
        let mut down = self.reports.down().into_iter();
        down.any(|down| crate::workflow::keys::same_key(down, keys))
    }

    /// Whether `keys` is an end key here with nothing more than the modifiers of
    /// combinations that are down: the press ends the recording, and no exit of
    /// this state names it so.
    #[cfg(test)]
    pub(in super::super) fn ends_with_modifiers_down(&self, keys: &str) -> bool {
        let Some(ready) = &self.ready else {
            return false;
        };
        let exit = ready
            .evaluator
            .pressed_exit(&self.place, keys, |_| false)
            .filter(|exit| {
                exit.steps
                    .iter()
                    .any(|step| step.action == Action::StopRecording)
            });
        let Some(named) = exit.and_then(|exit| exit.keys.as_deref()) else {
            return false;
        };
        let of =
            |keys: &str| crate::workflow::keys::Keys::of(keys).map_or(0, |keys| keys.modifiers());
        let down = self.reports.down().into_iter().map(of);
        let more = of(keys) & !of(named);
        more != 0 && more & !down.fold(0, |all, one| all | one) == 0
    }

    fn keys_now(&self, ready: &Ready, held: &[String]) -> KeysNow {
        let evaluator = &ready.evaluator;
        let platform = platform_of(ready);
        if self
            .own
            .as_ref()
            .is_some_and(|own| own.binding_id().is_some())
        {
            let ends = |keys: &String| {
                let (mut run, mut effects) = (self.clone(), Vec::new());
                let press = Happening::Press(keys.to_string());
                run.key_in_own(&press, self.now_ms, &mut effects);
                !effects.is_empty()
            };
            let names = ready
                .presses_with_more(platform)
                .into_iter()
                .map(|(name, _)| name);
            let names = names.filter(ends);
            // Those of rest stay, though they do nothing now, as today.
            let rests = KeysNow::at(evaluator, &Place::rest(), &[], platform);
            return KeysNow::ending(names, held, &rests);
        }
        KeysNow::at(evaluator, &self.place, held, platform)
    }

    /// Whether a person knows of the recording that runs: it shows, or its
    /// key is held past its hold time, though no exit shows it then.
    pub(super) fn is_on_purpose(&self) -> bool {
        match self.phase() {
            DictationPhase::Recording { shown: true, .. } => true,
            DictationPhase::Recording { shown: false, .. } => self.held_unseen,
            _ => false,
        }
    }

    /// Whether a key ends the recording with its text from where it is,
    /// whatever comes before it; where no key is heard on this computer, a
    /// command from outside.
    pub(super) fn ends_by_a_key(&self, keys_heard: bool) -> bool {
        let Some(ready) = &self.ready else {
            return true;
        };
        if let Some(own) = &self.own {
            return own.waits_or_is_held()
                || !keys_heard
                || !ready.kept.runs
                || self.a_key_ends_own(ready);
        }
        let evaluator = &ready.evaluator;
        let heard = |exit: &Exit| match exit.on {
            On::Command => !keys_heard,
            On::Press => {
                keys_heard && (!ready.kept.runs || ready.kept.heard_by_state().contains(&exit.id))
            }
            _ => true,
        };
        let mut seen: Vec<(u32, Vec<(String, bool)>)> = Vec::new();
        let mut open = vec![self.place.clone()];
        while let Some(place) = open.pop() {
            let down = place.down.iter().map(|down| (down.keys.clone(), down.held));
            let here = (place.state, down.collect());
            if ready.idle.contains(&place.state) || seen.contains(&here) {
                continue;
            }
            seen.push(here);
            let stops = |step: &crate::workflow::Step| step.action == Action::StopRecording;
            for event in ready.events_at(&place, heard) {
                let at_ms = place.down.iter().map(|down| down.since_ms).min();
                let answer = evaluator.step(&place, &event, at_ms.unwrap_or_default());
                let ends = answer.acts.iter().any(|act| stops(&act.step));
                if ends && ready.idle.contains(&answer.place.state) {
                    return true;
                }
                open.push(answer.place);
            }
        }
        false
    }

    /// Whether a key that comes to DanyWhere ends the recording that belongs
    /// to no workflow: one that ends a recording in any state.
    fn a_key_ends_own(&self, ready: &Ready) -> bool {
        let heard = ready.kept.heard_by_state();
        let mut exits = ready.whole.workflow.exits.iter();
        exits.any(|exit| {
            let stops = |step: &crate::workflow::Step| step.action == Action::StopRecording;
            let ends = exit.steps.iter().any(stops)
                && !exit
                    .steps
                    .iter()
                    .any(|step| step.action == Action::StartInstruction);
            exit.on == On::Press && ends && heard.contains(&exit.id)
        })
    }

    /// The end letting go of the key that holds the recording at `at` would
    /// make, where the keys of `kept` apply; none where it ends nothing.
    pub(in super::super) fn end_if_let_go(
        &self,
        kept: Option<&Arc<Kept>>,
        layer: Option<&str>,
        at: Instant,
    ) -> Option<EndChoice> {
        let mut run = self.clone();
        run.follows(kept, layer, at);
        let down: Vec<String> = run
            .place
            .down
            .iter()
            .map(|down| down.keys.clone())
            .collect();
        down.into_iter().rev().find_map(|keys| {
            let mut run = run.clone();
            let now = run.ms(at);
            let mut effects = Vec::new();
            run.happens(&Happening::Release(keys), now, &mut effects);
            effects.into_iter().find_map(|effect| match effect {
                Effect::Stop { end, .. } => Some(end),
                _ => None,
            })
        })
    }

    /// Whether a key holds a recording that shows.
    pub(in super::super) fn key_holds(&self) -> bool {
        self.phase().records_shown() && self.is_held()
    }
}

/// The system `ready` was made for.
fn platform_of(ready: &Ready) -> KeyPlatform {
    let made_with = ready.kept.made_with;
    made_with.map_or_else(KeyPlatform::current, |with| with.1)
}

impl Ready {
    /// The combinations its press exits name, each with its exit, and those
    /// with the modifiers more with which one goes on to the instruction.
    pub(super) fn presses_with_more(&self, platform: KeyPlatform) -> Vec<(String, &Exit)> {
        let exits = self.whole.workflow.exits.iter();
        let presses = exits.filter(|exit| exit.on == On::Press);
        let named = presses.filter_map(|exit| Some((exit.keys.clone()?, exit)));
        let (mut all, mut more): (Vec<_>, Vec<_>) = (named.collect(), Vec::new());
        for (name, exit) in &all {
            let added = self.evaluator.holding_more(exit).unwrap_or_default();
            let combos = with_more(name, &added, platform);
            more.extend(combos.into_iter().map(|combo| (combo, *exit)));
        }
        // One drawn by that very name goes first.
        all.extend(more);
        all
    }

    /// What can happen at `place`: the exits there that `comes` takes, and
    /// each key that is down goes up, also where nothing is drawn for it.
    pub(super) fn events_at(&self, place: &Place, comes: impl Fn(&Exit) -> bool) -> Vec<Happening> {
        let exits = self.evaluator.possible(place).into_iter();
        let mut events: Vec<Happening> = exits
            .filter(|exit| comes(exit))
            .filter_map(|exit| {
                let keys = exit.keys.clone().unwrap_or_default();
                Some(match exit.on {
                    On::Press => Happening::Press(keys),
                    On::Time => Happening::Hold(keys),
                    On::Command => Happening::Command(keys),
                    On::Release | On::Unknown(_) => return None,
                })
            })
            .collect();
        let down = place.down.iter();
        events.extend(down.map(|down| Happening::Release(down.keys.clone())));
        events
    }
}
