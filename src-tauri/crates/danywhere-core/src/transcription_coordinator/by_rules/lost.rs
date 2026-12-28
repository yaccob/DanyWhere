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
            // or takes it back: one more would turn that round.
            return Some(match same && self.at_work() {
                true => Again::HeldOn,
                false => Again::ReleaseFirst { after_ms },
            });
        };
        let waits = ready.evaluator.release_waits(&self.place).into_iter();
        let mut waits = waits.filter(|(of, _)| *of == down.reported);
        let waiting = matches!(self.orders.recorder(), Recorder::Waits(_));
        let (_, release) = waits.next()?;
        Some(match release {
            Waits::No if same => Again::Anew,
            // Its release would change nothing of the recording.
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
            Waits::No | Waits::Long => self.another_on_it(ready, down, keys, waiting),
        })
    }

    /// What a press of `keys` means, another combination on the main key of
    /// `down`, which holds the recording. The coordinator takes it one way in a
    /// workflow with states between recordings, where every key goes through
    /// the run, and another in one without; and one way in a dictation that
    /// waited for the one before, whose key it only remembered.
    fn another_on_it(&self, ready: &Ready, down: &Down, keys: &str, waiting: bool) -> Again {
        let states = ready.kept.has_states();
        if waiting {
            return Again::PassedOver;
        }
        let drawn = ready.ends_without(&self.place, down, keys);
        if self.held_since_it_waited {
            return match states && !self.reports.was_passed_over(keys) {
                true => Again::PassedOverIfTapped {
                    hold_ms: ready.whole.workflow.hold_ms,
                },
                false if drawn => Again::Instead,
                false if ready.ends_somewhere(keys) => Again::HeldOn,
                false => Again::PassedOver,
            };
        }
        // An end shortcut that starts nothing has its own way there.
        match drawn && !states && ready.only_in_a_recording(keys) {
            true => Again::Instead,
            false => Again::HeldOn,
        }
    }

    /// The key of `keys` is up, whatever its release would have done.
    pub(super) fn is_gone(&mut self, keys: &str) {
        let mut place = self.place.clone();
        place.down.retain(|down| !same_key(&down.reported, keys));
        self.stands_at(place);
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

    /// Whether a press of `keys` ends the recording at `place` if `down` isn't
    /// down.
    fn ends_without(&self, place: &Place, down: &Down, keys: &str) -> bool {
        let mut place = place.clone();
        place.down.retain(|one| one.reported != down.reported);
        let exit = self.evaluator.pressed_exit(&place, keys, |_| false);
        exit.is_some_and(|exit| {
            let mut steps = exit.steps.iter();
            steps.any(|step| step.action == Action::StopRecording)
        })
    }
}
