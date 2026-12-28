//! What the run says of itself to whoever publishes it: which circle each
//! workflow is in, whether a key holds the recording, whether one ends it.

use super::*;
use crate::transcription_coordinator::standing::KeysOf;
use crate::workflow::registration::by_state::KeysNow;
use crate::workflow::{Followed, REST};

impl ByRules {
    /// Whether a dictation is worked on.
    pub(super) fn at_work(&self) -> bool {
        self.at_work.is_some()
    }

    /// The dictation that is worked on is of this recording session.
    pub(super) fn is_of(&mut self, session: Option<u64>) {
        self.session = session;
    }

    /// This press may end the recording although no exit says so (`key_lock`).
    pub(super) fn may_leave(&mut self, may: bool) {
        self.way_out = may;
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
        self.ready.as_ref().map(|ready| KeysOf {
            kept: ready.kept.clone(),
            now: self.keys_now(ready, &held),
        })
    }

    fn keys_now(&self, ready: &Ready, held: &[String]) -> KeysNow {
        let evaluator = &ready.evaluator;
        if self.own.is_some() {
            let ends = |keys: &&str| {
                let (mut run, mut effects) = (self.clone(), Vec::new());
                let press = Happening::Press(keys.to_string());
                run.key_in_own(&press, self.now_ms, &mut effects);
                !effects.is_empty()
            };
            let names = evaluator.press_names().into_iter().filter(ends);
            return KeysNow::ending(names.map(str::to_string), held);
        }
        let made_with = ready.kept.made_with;
        let platform =
            made_with.map_or_else(crate::append_text::KeyPlatform::current, |with| with.1);
        // While a start waits nothing is recorded yet: whoever types is where
        // it was asked for.
        let there = matches!(self.orders.recorder(), Recorder::Waits(_));
        let there = there.then(|| at_the_origin(&self.place));
        KeysNow::at(
            evaluator,
            there.as_ref().unwrap_or(&self.place),
            held,
            platform,
        )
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
        if self.own.is_some() {
            return true;
        }
        let Some(ready) = &self.ready else {
            return true;
        };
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

impl Ready {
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
