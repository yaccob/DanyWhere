//! The releases of the person's shortcuts that DanyWhere's own modifiers
//! hid, handed on once it is known that the person let go (see the module
//! `own_keys`).
//!
//! handy-keys on Linux keeps one state of the modifiers for every keyboard,
//! the uinput devices of dotool and ydotool among them, and drops a
//! shortcut from its pressed ones once it reports its release. So the
//! release of our Ctrl ends a hold on Ctrl the person began for the next
//! dictation, and their own release later reports nothing. Such a release
//! is held back, and the keyboards themselves say when the person let go:
//! the kernel's key state of each device ([`Keyboards`]), which our keys
//! don't change, read at the release (one the keyboard no longer holds
//! goes on at once, at its own time) and then every [`LOOK_EVERY`] with
//! the devices kept open, until nothing waits any more
//! ([`Keyboards::let_go`]). Where that can't be read, the hold ends once our keys are
//! out and [`RETURN_WITHIN`](super::RETURN_WITHIN) over: of the two errors
//! (a hold that ends early, a recording that goes on after the person let
//! go), the one that ends it.

use std::time::{Duration, Instant};

use super::{Ledger, OwnKeys};
use crate::key_combo::{Hotkey, Key, Modifiers};

/// What reaches the coordinator for a release held back, once it is due:
/// the shortcut handler's own call, as it would have made it.
pub type Release = Box<dyn FnOnce() + Send>;

/// The keys held down on the keyboards now, as the kernel holds each
/// device's keys: not the state a shortcut backend keeps, which our own
/// keys change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldKeys {
    /// The modifier keys, each side apart.
    pub modifiers: Modifiers,
    /// The other keys.
    pub keys: Vec<Key>,
}

impl Default for HeldKeys {
    fn default() -> Self {
        Self {
            modifiers: Modifiers::empty(),
            keys: Vec::new(),
        }
    }
}

impl HeldKeys {
    /// Whether these keys hold `combination` down: its modifiers
    /// (`Modifiers::all_in`) and its key, whatever else is down. A remapper
    /// such as keyd is read with the keyboard it reads (the real Alt
    /// beside the virtual Ctrl it made of it), and an extra Shift is no
    /// release of the person's.
    pub fn hold(&self, combination: &Hotkey) -> bool {
        combination.modifiers.all_in(self.modifiers)
            && combination.key.is_none_or(|key| self.keys.contains(&key))
    }
}

/// The keyboards the person types on, read as the kernel holds their keys
/// (Linux: `EVIOCGKEY` of each input device, the devices DanyWhere's own
/// keys go through left out).
pub trait Keyboards: Send + Sync {
    /// The keys held now; `None` where they can't be read.
    fn held(&self) -> Option<HeldKeys>;
    /// Nothing waits for the keyboards any more: whatever was kept open
    /// for the reads may close.
    fn let_go(&self) {}
}

/// A release held back while DanyWhere's modifiers were out.
pub(super) struct HeldBack {
    pub(super) combination: Hotkey,
    pub(super) release: Option<Release>,
}

/// How often a release held back looks whether the person let go.
pub(super) const LOOK_EVERY: Duration = Duration::from_millis(20);

impl OwnKeys {
    /// Reads the person's keyboards with `keyboards` from now on, for the
    /// releases held back.
    pub fn read_keyboards_with(&self, keyboards: std::sync::Arc<dyn Keyboards>) {
        self.ledger().keyboards = Some(keyboards);
    }

    /// The keys held now, where the keyboards can be read.
    pub(super) fn keys_held(&self) -> Option<HeldKeys> {
        let keyboards = {
            let mut ledger = self.ledger();
            ledger.keyboards_read |= ledger.keyboards.is_some();
            ledger.keyboards.clone()
        };
        keyboards.and_then(|keyboards| keyboards.held())
    }

    /// Lets go of what the reads keep open ([`Keyboards::let_go`]) once
    /// nothing waits for the keyboards: no release held back, no modifier
    /// of ours out. Until then they stay open between the looks.
    pub(super) fn let_go_of_keyboards_if_idle(&self) {
        let keyboards = {
            let mut ledger = self.ledger();
            let idle = ledger.keyboards_read
                && ledger.held_back.is_empty()
                && ledger.modifiers_out.is_empty();
            if !idle {
                return;
            }
            ledger.keyboards_read = false;
            ledger.keyboards.clone()
        };
        if let Some(keyboards) = keyboards {
            keyboards.let_go();
        }
    }

    /// The shortcuts `taken_off` names (by their combination, as their
    /// backend names it) stepped aside for modifiers of ours: handy-keys
    /// registers each again under a new id and never reports the release
    /// of a press it reported before, so the person's press of one that
    /// isn't released yet would leave its recording running. Such a
    /// release is held back as one our modifiers hid, and handed on once
    /// the person's keyboard no longer holds the combination (where it
    /// can't be read, once our modifiers are out). The person's keyboard
    /// was read before, but a press may come between that read and the
    /// shortcut's taking off. Told by the taking off itself, of the
    /// shortcuts that really went ([`super::modifiers_step_aside`]).
    pub fn stepped_aside(&self, taken_off: impl Fn(&str) -> bool) {
        let watch = {
            let mut ledger = self.ledger();
            let (lost, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut ledger.persons_down)
                .into_iter()
                .partition(|(combination, _, _)| taken_off(combination));
            ledger.persons_down = kept;
            let mut watch = false;
            for (_, bound, release) in lost {
                log::debug!(
                    "A press held through its shortcut's stepping aside; its release waits"
                );
                watch |= ledger.hold_back(bound, Some(release));
            }
            watch
        };
        if watch {
            self.watch();
        }
    }

    /// The releases held back that are due at `at`, taken off the ledger:
    /// each whose combination the keyboards no longer hold, and, where they
    /// can't be read, every one once no modifier of ours is out any more.
    pub(super) fn releases_due(&self, at: Instant) -> Vec<Release> {
        if self.ledger().held_back.is_empty() {
            return Vec::new();
        }
        let held = self.keys_held();
        let mut ledger = self.ledger();
        ledger.forget_before(at);
        let ours_out = !ledger.modifiers_out.is_empty();
        let (due, kept): (Vec<HeldBack>, Vec<HeldBack>) = std::mem::take(&mut ledger.held_back)
            .into_iter()
            .partition(|back| match &held {
                Some(held) => !held.hold(&back.combination),
                None => !ours_out,
            });
        ledger.held_back = kept;
        drop(ledger);
        self.let_go_of_keyboards_if_idle();
        due.into_iter().filter_map(|back| back.release).collect()
    }

    /// Looks after the releases held back on a thread of its own, unless
    /// one already does: hands each on once it is due, and ends with the
    /// last.
    pub(super) fn watch(&self) {
        let keys = self.clone();
        let started = std::thread::Builder::new()
            .name("own-key-releases".into())
            .spawn(move || loop {
                std::thread::sleep(LOOK_EVERY);
                for release in keys.releases_due(Instant::now()) {
                    release();
                }
                let mut ledger = keys.ledger();
                if ledger.held_back.is_empty() {
                    ledger.watching = false;
                    return;
                }
            });
        if let Err(error) = started {
            // Nothing would hand them on: they go now, so no hold stays on.
            log::warn!("No thread for the releases held back ({error}); they go on at once");
            let due: Vec<Release> = {
                let mut ledger = self.ledger();
                ledger.watching = false;
                std::mem::take(&mut ledger.held_back)
                    .into_iter()
                    .filter_map(|back| back.release)
                    .collect()
            };
            for release in due {
                release();
            }
        }
    }
}

impl Ledger {
    /// Holds back the release of `combination`, with what hands it on:
    /// whether a thread has to look after it now.
    pub(super) fn hold_back(&mut self, combination: Hotkey, release: Option<Release>) -> bool {
        let start = release.is_some() && !self.watching && !self.by_hand;
        self.held_back.push(HeldBack {
            combination,
            release,
        });
        if start {
            self.watching = true;
        }
        start
    }

    /// A press of `combination` the person made while its release is held
    /// back, with the keys `held` now (`None`: not read): `true` where it
    /// is handy-keys matching a press the person never let go of again
    /// (their keyboard still holds it; handy-keys reports its release
    /// itself from now on, and the press keeps it for a stepping aside
    /// before that, [`OwnKeys::stepped_aside`]), which goes nowhere.
    /// Otherwise the release held back is due before the press, into
    /// `due`.
    pub(super) fn press_after_held_back(
        &mut self,
        combination: &Hotkey,
        held: Option<&HeldKeys>,
        due: &mut Vec<Release>,
    ) -> bool {
        let Some(index) = self
            .held_back
            .iter()
            .position(|back| back.combination == *combination)
        else {
            return false;
        };
        let back = self.held_back.remove(index);
        if held.is_some_and(|held| held.hold(combination)) {
            return true;
        }
        due.extend(back.release);
        false
    }
}
