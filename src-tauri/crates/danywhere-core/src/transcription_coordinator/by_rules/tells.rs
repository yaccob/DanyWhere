//! What the run says of itself to whoever publishes it: which circle each
//! workflow is in, whether a key holds the recording, whether one ends it.

use super::*;
use crate::append_text::KeyPlatform;
use crate::transcription_coordinator::standing::KeysOf;
use crate::workflow::registration::by_state::{with_more, KeysNow};
use crate::workflow::REST;

impl ByRules {
    /// Whether a dictation is worked on.
    pub(super) fn at_work(&self) -> bool {
        self.at_work.is_some()
    }

    /// Whether a start waits for the dictation that is worked on.
    pub(super) fn waits(&self) -> bool {
        matches!(self.orders.recorder(), Recorder::Waits(_))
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

    /// Whether letting go of a key now would drop the recording.
    pub(super) fn would_drop(&self) -> bool {
        self.after_letting_go().any(|answer| {
            let mut acts = answer.acts.iter();
            acts.any(|act| act.step.action == Action::DiscardRecording)
        })
    }

    /// What letting go of each key that is down would do, the last one first, in
    /// the workflow that decides it ([`Self::is_let_go_of`]). Where a key was pressed
    /// in another one its hold time has passed by the clock alone, once no release
    /// from before it can still come.
    fn after_letting_go(&self) -> impl Iterator<Item = Answer> + '_ {
        let by_clock = self.homes.held.is_some() && !self.reports.is_going_up();
        let passed_ms = by_clock.then(|| self.now_ms.saturating_sub(GRACE_MS));
        let places = self.held_at().map(|(_, place)| place);
        let down = places.flat_map(|place| place.down.iter().rev());
        down.filter_map(move |down| {
            let at_ms = down.since_ms.max(passed_ms.unwrap_or_default());
            let (mut run, release) = (self.clone(), Happening::Release(down.keys.clone()));
            run.is_let_go_of(&release, at_ms);
            let evaluator = &run.ready.as_ref()?.evaluator;
            Some(evaluator.step(&run.place, &release, at_ms))
        })
    }

    /// The workflow the recording follows.
    pub(super) fn followed(&self) -> Option<Followed> {
        self.runs.as_ref().and(self.read_in())
    }

    /// The workflow in which is read what happens now.
    pub(super) fn read_in(&self) -> Option<Followed> {
        let ready = self.ready.as_ref()?;
        Some(Followed {
            layer: self.layer.clone()?,
            kept: ready.kept.clone(),
        })
    }

    /// Whether the recording holds back what is typed: as the workflow it
    /// follows says, and where none began it, the one whose keys apply.
    pub(super) fn holds_typed(&self) -> bool {
        let ready = self.ready.as_ref();
        ready.is_some_and(|ready| ready.kept.holds_typed())
    }

    /// The circle without a recording each workflow is in that isn't at rest,
    /// or came from, and the keys down.
    pub(super) fn stands(&self) -> (Vec<(Arc<Kept>, u32)>, Vec<String>) {
        let own = self.ready.iter().map(|ready| (ready, &self.place));
        let all = own.chain(self.homes.all());
        let circles = all.filter_map(|(ready, place)| {
            let state = match place.records() {
                false => place.state,
                true => place.origin.state,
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
        // The release that ends the recording is there and only waits for a
        // bounce: whoever types now types after it.
        let next = self.once_they_went_up();
        let next = next.and_then(|(after, _)| Some(after.needs()?.now));
        self.ready.as_ref().map(|ready| KeysOf {
            kept: ready.kept.clone(),
            now: (self.keys_now(ready, &held)).and_typed(next, ready.kept.made_with),
        })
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
        let now = KeysNow::at(evaluator, &self.place, held, platform);
        // Letting go of a key of another workflow leads to rest in this one.
        match self.homes.held.is_some() && self.is_held() {
            true => now.and_after(evaluator, &at_the_origin(&self.place), platform),
            false => now,
        }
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
        if self.is_held() {
            return true;
        }
        let evaluator = &ready.evaluator;
        let heard = |exit: &Exit| match exit.on {
            On::Command => !keys_heard,
            On::Press => {
                keys_heard && (!ready.kept.runs || ready.kept.heard_by_state().contains(&exit.id))
            }
            _ => true,
        };
        let mut seen: Vec<(_, _, Vec<(String, bool)>)> = Vec::new();
        let mut open = vec![self.place.clone()];
        while let Some(place) = open.pop() {
            let down = place.down.iter().map(|down| (down.keys.clone(), down.held));
            let here = (place.state, place.recording, down.collect());
            if !place.records() || seen.contains(&here) {
                continue;
            }
            seen.push(here);
            let stops = |step: &crate::workflow::Step| step.action == Action::StopRecording;
            for event in ready.events_at(&place, heard) {
                let at_ms = place.down.iter().map(|down| down.since_ms).min();
                let answer = evaluator.step(&place, &event, at_ms.unwrap_or_default());
                let ends = answer.acts.iter().any(|act| stops(&act.step));
                if ends && !answer.place.records() {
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
    ) -> Option<(EndChoice, Option<(Followed, String)>)> {
        let mut run = self.clone();
        run.follows(kept, layer, false, at);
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
                Effect::Stop { end, exit, .. } => Some((end, exit)),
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
