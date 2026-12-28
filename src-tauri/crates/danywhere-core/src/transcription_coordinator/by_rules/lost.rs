//! What a press means of a key that counts as down, where nobody heard it go
//! up: sleep, the lock screen, or a library that missed it. Whoever reports
//! the keys says no more than that it is pressed ([`Again`]); what follows
//! hangs on where the run is, and is what the coordinator does there
//! (`follow`, `workflow::run::forget_unheard_release`): a dictation that a
//! person ends is over, none begins that nobody asked for, and none is lost.

use super::*;
use crate::key_reports::{Waits, LONG_QUIET_MS, QUIET_MS};
use crate::key_sides::identical_press;
use crate::workflow::evaluator::Down;
use crate::workflow::keys::same_key;

impl ByRules {
    /// What a press of `keys` means now if their main key counts as down,
    /// after what was due before it, which `effects` takes.
    pub(super) fn pressed_again(&mut self, keys: &str, effects: &mut Vec<Effect>) -> Again {
        let is_down = |run: &Self| run.reports.down().iter().any(|down| same_key(down, keys));
        if !is_down(self) || self.own.is_some() {
            return Again::HeldOn;
        }
        self.keys(effects);
        if !is_down(self) {
            return Again::HeldOn;
        }
        self.means(keys).unwrap_or(Again::HeldOn)
    }

    fn means(&self, keys: &str) -> Option<Again> {
        let ready = self.ready.as_ref()?;
        let reported = self.reports.down();
        let reported = reported.into_iter().find(|down| same_key(down, keys))?;
        let same = identical_press(reported, keys);
        // The very key held on is repeated as such, and where a press of it
        // begins a dictation, that must not be one.
        let after_ms = if same { LONG_QUIET_MS } else { QUIET_MS };
        let mut down = self.place.down.iter();
        let down = down.find(|down| same_key(&down.reported, keys));
        let (Some(down), true) = (down, self.records()) else {
            // While a dictation is worked on, each press asks for the next one
            // or takes it back: one more or less would turn that round. In a
            // workflow with states between recordings the coordinator leaves
            // the first one out, in one without none.
            return Some(match same && self.at_work() {
                true if ready.kept.has_states() => Again::HeldOn,
                true => Again::ReleaseFirst { after_ms: QUIET_MS },
                false => Again::ReleaseFirst { after_ms },
            });
        };
        let waits = ready.evaluator.release_waits(&self.place).into_iter();
        let mut waits = waits.filter(|(of, _)| *of == down.reported);
        let waiting = matches!(self.orders.recorder(), Recorder::Waits(_));
        let (_, release) = waits.next()?;
        Some(match release {
            // The instruction key, with whichever modifiers.
            Waits::No if same || !ready.ends_somewhere(keys) => Again::Anew,
            // Its release would change nothing of the recording, but the press
            // ends it. An end key does so once it is up again, since whatever
            // is said meanwhile belongs to it; a key that starts one as well
            // may be held to speak, and only its next press counts.
            Waits::Short if !same && !waiting && ready.ends_after(&self.place, down, keys) => {
                match ready.only_in_a_recording(keys) {
                    true => Again::AtItsRelease,
                    // It may also be a modifier tapped while its key is held.
                    false => Again::OnlyTheRelease {
                        after_ms: LONG_QUIET_MS,
                    },
                }
            }
            // Another key holds it too, which nobody heard go up either.
            Waits::Short if !same && !waiting && ready.ends_once_all_are_up(&self.place, keys) => {
                Again::EveryMissingRelease {
                    after_ms: ready.quiet_for(keys),
                }
            }
            Waits::Short if !same => Again::ReleaseFirst { after_ms },
            Waits::Short => {
                let counts = match waiting {
                    // Each press asks for the start or takes it back.
                    true => !ready.waits_for_hold(&self.place, down),
                    false => ready.only_in_a_recording(keys),
                };
                match counts {
                    true => Again::ReleaseFirst { after_ms: QUIET_MS },
                    false => Again::HeldOn,
                }
            }
            Waits::Long if same => Again::HeldOn,
            Waits::No | Waits::Long => self.another_on_it(ready, keys, waiting),
        })
    }

    /// What a press of `keys` means, another combination on the main key of a
    /// key that holds the recording. It does nothing. If the workflow knows it,
    /// its release does what the lost one would have done, once the key was quiet
    /// for long enough that it is no modifier tapped while that is held. Of a
    /// recording that waited for the one before the coordinator only remembers
    /// the key, and there only one that ends a recording does so.
    fn another_on_it(&self, ready: &Ready, keys: &str, waiting: bool) -> Again {
        let its_release = Again::TheMissingRelease {
            after_ms: ready.quiet_for(keys),
        };
        match (waiting, self.held_since_it_waited) {
            (true, _) => Again::PassedOver,
            (_, true) if !ready.ends_somewhere(keys) => Again::PassedOver,
            _ if ready.knows(keys) => its_release,
            _ => Again::HeldOn,
        }
    }

    /// The hold time of `keys`, still down, counts from `at_ms`: where it
    /// passed and only led on, the run is where it was before that.
    pub(super) fn counts_anew(&mut self, keys: &str, at_ms: u64) {
        let led_on = self
            .before_hold
            .take_if(|(_, after)| *after == self.place)
            .map(|(before, _)| before);
        let mut place = led_on.unwrap_or_else(|| self.place.clone());
        let mut down = place.down.iter_mut();
        if let Some(down) = down.find(|down| same_key(&down.reported, keys) && !down.held) {
            down.since_ms = at_ms;
        }
        self.stands_at(place);
    }

    /// `answer` comes of the place the run is at: noted, where it is only a
    /// hold time that passed.
    pub(super) fn note_hold(&mut self, answer: &Answer) {
        let before = |down: &Down| {
            let mut before = self.place.down.iter();
            before.any(|one| one.reported == down.reported && !one.held)
        };
        let mut down = answer.place.down.iter();
        if answer.acts.is_empty() && down.any(|down| down.held && before(down)) {
            self.before_hold = Some((self.place.clone(), answer.place.clone()));
        }
    }
}

impl Ready {
    /// Whether the hold time of `down` still leads on at `place`.
    fn waits_for_hold(&self, place: &Place, down: &Down) -> bool {
        let mut exits = self.whole.workflow.exits_from(place.state);
        let named = |keys: &str| same_key(keys, &down.keys);
        !down.held
            && exits.any(|exit| exit.on == On::Time && exit.keys.as_deref().is_some_and(named))
    }

    /// Whether a press of `keys` does nothing in any state without a
    /// recording: the system has them only while one runs, and tells of no
    /// repeat.
    fn only_in_a_recording(&self, keys: &str) -> bool {
        let mut exits = self.whole.workflow.exits.iter();
        !exits.any(|exit| {
            let named = |named: &str| crate::key_sides::same_press(named, keys);
            exit.on == On::Press
                && self.idle.contains(&exit.from)
                && exit.keys.as_deref().is_some_and(named)
        })
    }

    /// Whether some press names `keys`.
    fn knows(&self, keys: &str) -> bool {
        let names = self.evaluator.press_names();
        let mut names = names.into_iter();
        names.any(|named| crate::key_sides::same_press(named, keys))
    }

    /// For how long a key was quiet when a press of `keys` on it says that it
    /// went up: a combination that starts a recording as well is as often a
    /// modifier tapped while its key is held.
    fn quiet_for(&self, keys: &str) -> u64 {
        match self.only_in_a_recording(keys) {
            true => QUIET_MS,
            false => LONG_QUIET_MS,
        }
    }

    /// Whether `keys` end a recording, and this one is over once every key down
    /// at `place` is up.
    fn ends_once_all_are_up(&self, place: &Place, keys: &str) -> bool {
        let last_first = place.down.iter().rev();
        let after = last_first.fold(place.clone(), |after, down| {
            self.evaluator.let_go(&after, &down.reported)
        });
        self.ends_somewhere(keys) && self.idle.contains(&after.state)
    }

    /// Whether a press of `keys` ends a recording in some state.
    fn ends_somewhere(&self, keys: &str) -> bool {
        let mut exits = self.whole.workflow.exits.iter();
        exits.any(|exit| {
            let named = |named: &str| crate::key_sides::same_press(named, keys);
            let mut steps = exit.steps.iter();
            exit.on == On::Press
                && exit.keys.as_deref().is_some_and(named)
                && steps.any(|step| step.action == Action::StopRecording)
        })
    }

    /// Whether a press of `keys` ends the recording once `down` is up.
    fn ends_after(&self, place: &Place, down: &Down, keys: &str) -> bool {
        let after = self.evaluator.let_go(place, &down.reported);
        let exit = self.evaluator.pressed_exit(&after, keys, |_| false);
        exit.is_some_and(|exit| {
            let mut steps = exit.steps.iter();
            steps.any(|step| step.action == Action::StopRecording)
        })
    }
}
