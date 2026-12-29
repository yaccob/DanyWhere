//! Which keys were down before any other key is listened to: held on, they are
//! repeated, and to whoever hears them for the first time a repeat looks like
//! a press. The system is asked which are down as the listening begins
//! ([`EffectRunner::keys_down`](super::EffectRunner::keys_down)), and each of
//! those counts once it was up, which is read too, since nobody reports the
//! release of a key whose press nobody heard.

use super::*;
use crate::key_combo::rules::may_be_any_other;
use crate::key_combo::{Hotkey, Key};
use crate::key_reports::READ_EVERY_MS;

/// Any other key is listened to where the run is.
#[derive(Debug, Clone)]
pub(super) struct Others {
    /// Since when.
    from_ms: u64,
    held: Held,
}

/// Those that were down before.
#[derive(Debug, Clone)]
enum Held {
    /// The system is still to be asked.
    ToAsk,
    /// It can't say. A press within [`QUIET_MS`] is taken for a repeat then: a
    /// key held on is repeated by then where Linux's kernel does it (after
    /// 250 ms unless somebody set it otherwise), and nobody has said anything
    /// yet.
    NobodySays,
    /// Those not read as up since, at this moment last.
    Read { keys: Vec<Key>, at_ms: u64 },
}

impl Others {
    fn since(from_ms: u64) -> Self {
        Self {
            from_ms,
            held: Held::ToAsk,
        }
    }
}

impl ByRules {
    /// Notes whether any other key is listened to where the run is now.
    pub(super) fn listens_to_others(&mut self) {
        let exit = self.ready.as_ref().map(|ready| &ready.evaluator);
        let listens = exit.is_some_and(|evaluator| evaluator.other_exit(&self.place).is_some());
        let since = self.others.take();
        let now_ms = self.now_ms;
        self.others = listens.then(|| since.unwrap_or_else(|| Others::since(now_ms)));
    }

    /// The other keys went unheard for a while and are listened to again: which
    /// of them are down is asked anew.
    pub(super) fn listens_anew(&mut self, at: Instant) {
        let now_ms = self.ms(at).max(self.now_ms);
        if self.others.is_some() {
            self.others = Some(Others::since(now_ms));
        }
    }

    /// The keys to ask the system about at `at`: which are down now.
    pub(super) fn keys_to_read(&mut self, at: Instant) -> Option<Vec<Key>> {
        let now_ms = self.ms(at);
        match &self.others.as_ref()?.held {
            Held::ToAsk => {
                let all = Key::ALL.iter().copied();
                Some(all.filter(|key| may_be_any_other(*key)).collect())
            }
            Held::Read { keys, at_ms } if !keys.is_empty() => {
                (now_ms >= at_ms + READ_EVERY_MS).then(|| keys.clone())
            }
            Held::Read { .. } | Held::NobodySays => None,
        }
    }

    /// Those of [`Self::keys_to_read`] that are down at `at`.
    pub(super) fn read_as_down(&mut self, down: Option<Vec<Key>>, at: Instant) {
        let at_ms = self.ms(at);
        if let Some(others) = &mut self.others {
            others.held = match down {
                Some(keys) => Held::Read { keys, at_ms },
                None => Held::NobodySays,
            };
        }
    }

    /// When they are to be read again.
    pub(super) fn next_read(&self) -> Option<u64> {
        match &self.others.as_ref()?.held {
            Held::Read { keys, at_ms } if !keys.is_empty() => Some(at_ms + READ_EVERY_MS),
            _ => None,
        }
    }

    /// Whether a press of `keys`, taken as any other key, is the repeat of one
    /// that was down before those were listened to.
    pub(super) fn is_held_before(&self, keys: &str) -> bool {
        let (Some(others), Some(ready)) = (&self.others, &self.ready) else {
            return false;
        };
        let main = || keys.parse::<Hotkey>().ok().and_then(|keys| keys.key);
        let was_down = match &others.held {
            Held::Read { keys, .. } => main().is_some_and(|main| keys.contains(&main)),
            Held::ToAsk | Held::NobodySays => self.now_ms < others.from_ms + QUIET_MS,
        };
        was_down && ready.evaluator.is_other_at(&self.place, keys)
    }
}
