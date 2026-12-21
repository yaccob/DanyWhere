//! How many typed keys wait for a dictation's text, as the overlay shows it
//! beside its other marks: when the keyboard library is asked and when the
//! overlay is told ([`Forwarding`], which drives the [`Keeper`] as well).
//!
//! The library counts events, not keys: a key's press, each of its
//! autorepeats and its release are one each, and a modifier on its own is
//! never held (a held press carries its modifiers). It says nothing about
//! which event is which, so a press and its release count as one key
//! ([`keys_of`]). A held key that repeats counts as about half its repeats;
//! the library would have to count presses itself to say more.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::{Keeper, KeeperAction, TICK};
use crate::surface::Surface;
use crate::transcription_coordinator::RecordingPhase;

/// The keyboard library's count, as the overlay's number needs it: how many
/// events it holds now; `None` when it doesn't answer.
pub trait HeldEvents: Send + Sync {
    fn held_events(&self) -> Option<usize>;
}

/// How often the library is asked while a dictation holds: a key shows
/// within this and the time an answer takes.
pub const ASK_EVERY: Duration = Duration::from_millis(100);

/// How long the app waits for the library's answer before it counts as none.
pub const ANSWER_WAIT: Duration = Duration::from_millis(100);

/// The keys a person typed, by the library's `events`.
pub fn keys_of(events: usize) -> u32 {
    u32::try_from(events.div_ceil(2)).unwrap_or(u32::MAX)
}

/// One question to the library, good for the holding it was asked in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ask(u64);

/// "Forward typed keys" for one app: the [`Keeper`], and the number of
/// waiting keys the overlay shows. Logic only; the app's side runs the
/// actions on the library and asks it when [`Forwarding::tick`] says so.
#[derive(Debug, Default)]
pub struct Forwarding {
    keeper: Keeper,
    /// The number the overlay was told last.
    shown: u32,
    /// Counts each start and end of holding, so an answer from an earlier
    /// holding is never shown.
    holding_no: u64,
    last_refresh: Option<Instant>,
}

impl Forwarding {
    /// The coordinator reported `phase` of recording session `session`
    /// (the newest); `applies` says whether the setting holds this
    /// dictation's keys (asked at its start only).
    pub fn on_phase(
        &mut self,
        phase: RecordingPhase,
        session: u64,
        applies: impl FnOnce() -> bool,
        now: Instant,
        surface: &dyn Surface,
    ) -> KeeperAction {
        let action = match phase {
            RecordingPhase::Started if applies() => {
                // The overlay starts every recording without a number; one
                // that starts while keys still wait hears it again.
                self.shown = 0;
                self.keeper.on_started(now, session)
            }
            // Nothing was held for a start that didn't begin.
            // The end of the recording splits nothing: every key held comes
            // after all of the dictation's work (`typed_keys`).
            // A press closed in the tap whose start failed lets go.
            RecordingPhase::StartFailed => self.keeper.on_start_failed(),
            RecordingPhase::Started | RecordingPhase::Locked | RecordingPhase::Stopped => {
                KeeperAction::Nothing
            }
            RecordingPhase::Cancelled => self.keeper.on_cancelled(now),
        };
        self.after(action, surface)
    }

    /// A sign of the dictation's progress: the coordinator's phase changed
    /// (a flow step too); `recording` while its recording runs
    /// (`Keeper::on_sign`).
    pub fn on_sign(
        &mut self,
        now: Instant,
        recording: bool,
        surface: &dyn Surface,
    ) -> KeeperAction {
        let action = self.keeper.on_sign(now, recording);
        self.after(action, surface)
    }

    /// A step of the work of the dictation of recording session `session`
    /// began that may take `limit` (`Keeper::on_step`).
    pub fn on_step(
        &mut self,
        now: Instant,
        session: Option<u64>,
        limit: Duration,
        surface: &dyn Surface,
    ) -> KeeperAction {
        let action = self.keeper.on_step(now, session, limit);
        self.after(action, surface)
    }

    /// A start or hold key's press closed the library in the tap
    /// (`Keeper::on_trigger_closed`).
    pub fn on_trigger_closed(&mut self, now: Instant) -> KeeperAction {
        self.keeper.on_trigger_closed(now)
    }

    /// The coordinator handled a key's edge (`Keeper::on_key_settled`).
    pub fn on_key_settled(
        &mut self,
        received_at: Instant,
        recording: bool,
        surface: &dyn Surface,
    ) -> KeeperAction {
        let action = self.keeper.on_key_settled(received_at, recording);
        self.after(action, surface)
    }

    /// The pipeline of the dictation of recording session `session`
    /// finished.
    pub fn on_finished(
        &mut self,
        session: u64,
        now: Instant,
        surface: &dyn Surface,
    ) -> KeeperAction {
        let action = self.keeper.on_finished(now, session);
        self.after(action, surface)
    }

    /// Everything held goes out now and nothing is held any more, whatever
    /// the dictations do next (the app ends).
    pub fn let_go(&mut self, surface: &dyn Surface) -> KeeperAction {
        let action = self.keeper.let_go();
        self.after(action, surface)
    }

    /// A paste thread of the dictation of `session` started.
    pub fn on_delivery_begins(&mut self, session: u64) {
        self.keeper.on_delivery_begins(session);
    }

    /// A paste thread of the dictation of `session` ended.
    pub fn on_delivery_ends(
        &mut self,
        session: u64,
        now: Instant,
        surface: &dyn Surface,
    ) -> KeeperAction {
        let action = self.keeper.on_delivery_ends(now, session);
        self.after(action, surface)
    }

    /// The clock: what to do to the library now, and whether to ask it.
    /// While holding it asks every turn and refreshes every [`TICK`]; else
    /// it does what the [`Keeper`]'s clock did. A close it runs (a
    /// dictation held again after the library opened by itself) begins a
    /// new count, and so does the end of holding.
    pub fn tick(&mut self, now: Instant) -> (KeeperAction, Option<Ask>) {
        if !self.holding() {
            return (self.keeper.tick(now), None);
        }
        let refresh_due = self
            .last_refresh
            .is_none_or(|last| now.saturating_duration_since(last) >= TICK);
        let action = if refresh_due {
            self.last_refresh = Some(now);
            self.keeper.tick(now)
        } else {
            KeeperAction::Nothing
        };
        if action == KeeperAction::Close {
            self.holding_no += 1;
            self.last_refresh = None;
        }
        if !self.holding() {
            self.holding_no += 1;
            self.last_refresh = None;
            return (action, None);
        }
        (action, Some(Ask(self.holding_no)))
    }

    /// The library answered `ask` with `events` held (`None`: no answer).
    /// An answer to an earlier holding, or after the end, is dropped.
    pub fn answer(&mut self, ask: Ask, events: Option<usize>, surface: &dyn Surface) {
        if ask.0 != self.holding_no || !self.holding() {
            return;
        }
        self.show(events.map_or(0, keys_of), surface);
    }

    /// How long the clock may sleep now.
    pub fn next_tick(&self) -> Duration {
        if self.holding() {
            ASK_EVERY
        } else if self.keeper.unsettled() {
            // A press closed in the tap is let go of in time.
            super::UNSETTLED_MOST / 4
        } else {
            TICK
        }
    }

    /// Whether keys typed are held back now, a press closed in the tap
    /// included (`Keeper::keeps_keys`): what the app's end lets out.
    pub fn keeps_keys(&self) -> bool {
        self.keeper.keeps_keys()
    }

    /// Whether the library holds keys now.
    pub fn holding(&self) -> bool {
        self.keeper.holding()
    }

    /// A start or an end of holding begins a new count, from none.
    fn after(&mut self, action: KeeperAction, surface: &dyn Surface) -> KeeperAction {
        match action {
            // A library that holds already takes a close as nothing and
            // goes on counting its hold time from its last refresh: the
            // next turn of the clock refreshes it.
            KeeperAction::Close => {
                self.holding_no += 1;
                self.last_refresh = None;
                self.show(0, surface);
            }
            KeeperAction::ReleaseAll => {
                self.holding_no += 1;
                self.last_refresh = None;
                self.show(0, surface);
            }
            KeeperAction::Nothing | KeeperAction::Refresh => {}
        }
        action
    }

    /// Tells the overlay `keys` when that isn't what it shows.
    fn show(&mut self, keys: u32, surface: &dyn Surface) {
        if keys != self.shown {
            self.shown = keys;
            surface.set_waiting_keys(keys);
        }
    }

    /// One turn of the clock on `forwarding`: its action, and the library
    /// asked outside the lock (it may take a while to answer), with what it
    /// said told to `surface`. Returns the action for the app to run.
    pub fn poll(
        forwarding: &Mutex<Self>,
        library: &dyn HeldEvents,
        surface: &dyn Surface,
        now: Instant,
    ) -> KeeperAction {
        let (action, ask) = {
            let mut forwarding = lock(forwarding);
            let ticked = forwarding.tick(now);
            if !forwarding.holding() {
                forwarding.show(0, surface);
            }
            ticked
        };
        if let Some(ask) = ask {
            let events = library.held_events();
            lock(forwarding).answer(ask, events, surface);
        }
        action
    }
}

fn lock(forwarding: &Mutex<Forwarding>) -> std::sync::MutexGuard<'_, Forwarding> {
    forwarding.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
