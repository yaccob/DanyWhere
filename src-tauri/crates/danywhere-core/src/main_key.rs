//! A combination ends when its main key goes up, on every system alike
//! (the user, 2026-12-16, question 519 a): lifting only a modifier changes
//! nothing, ⌃↩ counts as held until ↩ goes up.
//!
//! handy-keys keeps the rule itself on every system (DanyWhere's fork: its
//! manager ends a combination with its main key's key-up, and blocks a
//! press with all its repeats and its key-up). So do X11's grabs and
//! Tauri's shortcuts on Windows, whose global-hotkey asks for the main
//! key's state and reports the release once it is up. macOS's system
//! shortcuts (Carbon: Tauri's shortcuts without Accessibility and the
//! Secure Input fallback) report a combination released as soon as one of
//! its keys goes up, so with ⌃↩ and ⇥ held a lifted ⌃ ended both at once.
//! [`MainKeyReleases`] holds such a report back ([`Reported`]) while the
//! system says the main key is still down ([`KeyState`]: macOS
//! `CGEventSourceKeyState`, read where no event tap stands between), and
//! hands it on at the moment it sees the key go up, which is also where the
//! press's time is measured to. The shortcut handler sends only Tauri's
//! shortcuts through it, by the combination as DanyWhere stores it
//! (`src-tauri/src/shortcut/handler.rs`).
//!
//! A main key belongs to one combination at a time, on every system: the
//! first one pressed on it. A press of another combination on that key while
//! it is held (X11's grabs: ⌃⌥⇧ Space held, ⇧ lifted, Space's repeat comes
//! as ⌃⌥ Space), or of the same one again while its release is held back
//! (macOS: ⌃ lifted and pressed again), is that key held on, not a new
//! press: it goes nowhere. Its release is the main key's: it ends the
//! combination the key belongs to where the key is up, and nothing where it
//! still reads as down. The next press that goes on forgets such presses.
//!
//! A main key that is down as a shortcut on it comes or goes stays the press
//! it is until it goes up. Registered while the key is down
//! ([`MainKeyReleases::registers`]), the shortcut counts from the next press:
//! X11 hands the grab the key's next repeat as a press, and what Carbon and
//! `RegisterHotKey` do with it no documentation says. Unregistered while the
//! key is down ([`MainKeyReleases::ends_with_its_key`]), no library reports
//! the release any more, so it is handed on once the key reads as up. What
//! DanyWhere sends itself waits as long as the person holds that very key
//! ([`MainKeyReleases::holds`]) or, under X11, any shortcut's
//! ([`MainKeyReleases::holds_any`]; which, `own_keys` says).
//!
//! Where the system can't say (a key it has no code for, a mouse button, no
//! X server), a release counts at once and a press as it is reported. A
//! combination of modifiers only has no main key: its release counts at
//! once too. Nothing hangs: the key is read, never waited for as an event,
//! so a release the system never reports (the screen locked, Secure Input,
//! a keyboard unplugged, sleep) is seen as soon as the key reads as up or
//! can't be read. There is no time limit beyond that: a person may hold
//! the main key and talk as long as they like.

#[cfg(test)]
mod tests;

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::key_combo::{Hotkey, Key};

/// Whether a key is down now, as the system holds it.
pub trait KeyState: Send + Sync {
    /// Whether `key` is down now; `None` where this system can't say.
    fn down(&self, key: Key) -> Option<bool>;
}

/// When the library that registers the shortcuts reports a combination
/// released.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reported {
    /// As soon as one of its keys goes up: macOS's system shortcuts.
    WithItsFirstKey,
    /// Once its main key is up: X11's grabs, Tauri's shortcuts on Windows.
    WithItsMainKey,
}

/// What hands a release on, with the moment it counts as happened.
pub type Release = Box<dyn FnOnce(Instant) + Send>;

/// How often a release held back looks at its main key: each look asks
/// the window server, so not more often than a release can wait unnoticed
/// (a press's time is measured up to the look that saw its key up).
pub const LOOK_EVERY: Duration = Duration::from_millis(50);

/// How long a press waits for the releases a look is handing on right then
/// on another thread, so that it never comes before them: a release is
/// handed on at once, so this is a bound only, for a release whose hand-on
/// itself waits for the thread the press comes on.
pub const RELEASES_HANDED_WITHIN: Duration = Duration::from_millis(200);

/// The releases held back until their main key goes up.
#[derive(Clone)]
pub struct MainKeyReleases {
    keys: Option<Arc<dyn KeyState>>,
    reported: Reported,
    waiting: Arc<(Mutex<Waiting>, Condvar)>,
    /// Tests look themselves ([`MainKeyReleases::look`]); no thread does.
    by_hand: bool,
    /// How long a press waits for the releases being handed on:
    /// [`RELEASES_HANDED_WITHIN`], longer only in a test that must not
    /// depend on a busy machine's clock.
    handed_within: Duration,
}

#[derive(Default)]
struct Waiting {
    /// The combinations registered now.
    registered: Vec<Hotkey>,
    /// The combination each main key belongs to, as long as it does.
    owners: Vec<Owner>,
    /// Presses that went nowhere: their releases are their main key's.
    swallowed: Vec<Swallowed>,
    /// How many releases a look took out and hands on right now.
    in_flight: usize,
    /// How many presses wait for them, told on the condition variable, so
    /// a test hands a release on only once a press waits for it.
    pressing: usize,
    watching: bool,
}

/// The combination a main key belongs to.
struct Owner {
    combination: Hotkey,
    main: Key,
    /// What hands its release on: the one its press left, until its own
    /// release is reported. None where nobody was told of the press: the key
    /// was down before its shortcut was registered.
    release: Option<Release>,
    /// The main key is looked at until it goes up: its release was reported
    /// before, or nobody will report it.
    held_back: bool,
}

/// A press that went nowhere.
struct Swallowed {
    combination: Hotkey,
    main: Key,
}

impl MainKeyReleases {
    /// Reads the keys with `keys` (`None`: this system can't say, and every
    /// release counts at once); a thread looks after what is held back.
    pub fn new(keys: Option<Arc<dyn KeyState>>) -> Self {
        Self {
            keys,
            reported: Reported::WithItsFirstKey,
            waiting: Arc::default(),
            by_hand: false,
            handed_within: RELEASES_HANDED_WITHIN,
        }
    }

    /// The same for a library that reports a release as `reported` says;
    /// else with the first key that goes up.
    pub fn reported(self, reported: Reported) -> Self {
        Self { reported, ..self }
    }

    /// [`MainKeyReleases::new`] without a thread: the caller looks.
    #[cfg(any(test, feature = "test-support"))]
    pub fn by_hand(keys: Option<Arc<dyn KeyState>>) -> Self {
        Self {
            by_hand: true,
            ..Self::new(keys)
        }
    }

    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        self.waiting
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `key` is down now; `None` where that can't be read.
    fn down(&self, key: Key) -> Option<bool> {
        self.keys.as_ref().and_then(|keys| keys.down(key))
    }

    /// The release of `combination` reported at `at`: handed on now with
    /// `at`, or held back until its main key goes up. One reported again
    /// while it is held back goes once. The release of a press that went
    /// nowhere is its main key's: it hands on the release of the
    /// combination the key belongs to, now where the key is up, else once
    /// it goes up.
    pub fn released(&self, combination: &str, at: Instant, release: Release) {
        let Ok(bound) = combination.parse::<Hotkey>() else {
            return release(at);
        };
        let Some(main) = bound.key else {
            // Modifiers only: no main key to wait for.
            return release(at);
        };
        let mut waiting = self.waiting();
        let swallowed = match waiting
            .swallowed
            .iter()
            .position(|swallowed| swallowed.combination == bound)
        {
            Some(index) => {
                waiting.swallowed.remove(index);
                true
            }
            None => false,
        };
        let owner = waiting.owners.iter().position(|owner| owner.main == main);
        let (index, release) = match owner {
            // Reported again while it waits, or a swallowed press's release
            // while the release of the key's combination waits: once, now
            // where the report says that the main key went up.
            Some(index) if waiting.owners[index].held_back => {
                if self.reported == Reported::WithItsFirstKey {
                    return;
                }
                let owner = waiting.owners.remove(index);
                drop(waiting);
                if let Some(release) = owner.release {
                    release(at);
                }
                return;
            }
            // A swallowed press's release ends the key's combination, whose
            // own release, should it still come, goes nowhere then.
            Some(index) if swallowed => match waiting.owners[index].release.take() {
                Some(owners) => {
                    let ended = waiting.owners[index].combination;
                    waiting.swallowed.push(Swallowed {
                        combination: ended,
                        main,
                    });
                    (index, owners)
                }
                None => return,
            },
            Some(index) if waiting.owners[index].combination == bound => (index, release),
            // A release of a press nothing saw, or of one that went nowhere
            // with nothing pressed on its key any more.
            _ if swallowed => return,
            _ => {
                drop(waiting);
                return self.hold_or_hand_on(bound, main, at, release);
            }
        };
        waiting.owners.remove(index);
        drop(waiting);
        self.hold_or_hand_on(bound, main, at, release);
    }

    /// The release of `combination` on `main`, which no longer belongs to
    /// it: handed on now where `main` isn't read as down, else held back.
    fn hold_or_hand_on(&self, combination: Hotkey, main: Key, at: Instant, release: Release) {
        if self.reported == Reported::WithItsMainKey || self.down(main) != Some(true) {
            return release(at);
        }
        log::debug!("The release of {combination} waits for its main key to go up");
        let start = {
            let mut waiting = self.waiting();
            waiting.owners.push(Owner {
                combination,
                main,
                release: Some(release),
                held_back: true,
            });
            self.starts_watching(&mut waiting)
        };
        if start {
            self.watch();
        }
    }

    /// A press of `combination` reported at `at`: whether it goes on.
    /// `release` hands its release on where a press that went nowhere
    /// reports the main key up in its place. First hands on every release
    /// held back whose main key went up meanwhile, and waits for those a
    /// look hands on right then, so the press never comes before them. A
    /// press on a main key that belongs to another combination, or to this
    /// one with its release held back, goes nowhere. A release handed on
    /// here counts at the press's moment: where its key went up only just
    /// before (two quick presses), that is a little later than the key went
    /// up, which no look saw earlier; where it went up between the press and
    /// this look's read (a few milliseconds at most), a little earlier.
    /// Left so, since a release never counts later than the press it comes
    /// before.
    pub fn pressed(&self, combination: &str, at: Instant, release: Release) -> bool {
        let Ok(bound) = combination.parse::<Hotkey>() else {
            return true;
        };
        self.look(at);
        let Some(main) = bound.key else {
            return true;
        };
        let mut waiting = self.handed_on(self.waiting());
        match waiting.owners.iter_mut().find(|owner| owner.main == main) {
            // The same press reported again: as before.
            Some(owner) if owner.combination == bound && !owner.held_back => {
                owner.release = Some(release);
                true
            }
            Some(owner) => {
                if owner.release.is_some() {
                    log::debug!(
                        "A press of {combination} while {} holds its main key goes nowhere",
                        owner.combination
                    );
                }
                if !waiting
                    .swallowed
                    .iter()
                    .any(|swallowed| swallowed.combination == bound)
                {
                    waiting.swallowed.push(Swallowed {
                        combination: bound,
                        main,
                    });
                }
                false
            }
            None => {
                // Presses that went nowhere on this key belong to its last
                // press, whose release came: the person's next release of
                // them is theirs again.
                waiting.swallowed.retain(|swallowed| swallowed.main != main);
                waiting.owners.push(Owner {
                    combination: bound,
                    main,
                    release: Some(release),
                    held_back: false,
                });
                true
            }
        }
    }

    /// The shortcut on `combination` is let go of while it may be held, and
    /// the library reports no release of it from then on: a press of it that
    /// still waits for its release ends when its main key goes up, as the key
    /// is read. Where it can't be read, nothing changes.
    pub fn ends_with_its_key(&self, combination: &str) {
        let Ok(bound) = combination.parse::<Hotkey>() else {
            return;
        };
        if bound.key.and_then(|main| self.down(main)).is_none() {
            return;
        }
        let start = {
            let mut waiting = self.waiting();
            let Some(owner) = waiting
                .owners
                .iter_mut()
                .find(|owner| owner.combination == bound && owner.release.is_some())
            else {
                return;
            };
            owner.held_back = true;
            self.starts_watching(&mut waiting)
        };
        if start {
            self.watch();
        }
    }

    /// The shortcut on `combination` is about to be registered. A main key
    /// that is down already belongs to the press it went down with, whoever
    /// got that: until it goes up, what the library makes of its repeats is
    /// no press.
    pub fn registers(&self, combination: &str) {
        let Ok(bound) = combination.parse::<Hotkey>() else {
            return;
        };
        {
            let mut waiting = self.waiting();
            if !waiting.registered.contains(&bound) {
                waiting.registered.push(bound);
            }
        }
        let Some(main) = bound.key.filter(|main| self.down(*main) == Some(true)) else {
            return;
        };
        let start = {
            let mut waiting = self.waiting();
            if waiting.owners.iter().any(|owner| owner.main == main) {
                return;
            }
            waiting.owners.push(Owner {
                combination: bound,
                main,
                release: None,
                held_back: true,
            });
            self.starts_watching(&mut waiting)
        };
        if start {
            self.watch();
        }
    }

    /// Whether the person holds a main key that `is_it` names, pressed as a
    /// shortcut's or down since before that was registered. Not where the
    /// key can't be read, or reads as up though its release isn't reported
    /// yet.
    pub fn holds(&self, is_it: impl Fn(Key) -> bool) -> bool {
        let mains: Vec<Key> = {
            let waiting = self.waiting();
            waiting.owners.iter().map(|owner| owner.main).collect()
        };
        let mut mains = mains.into_iter().filter(|main| is_it(*main));
        mains.any(|main| self.down(main) == Some(true))
    }

    /// Whether the main key of any shortcut is down: held as
    /// [`MainKeyReleases::holds`] knows it, or down on the keyboard with its
    /// shortcut registered. Its press may not be reported yet (global-hotkey
    /// looks for one every 50 ms), and nothing says before that whether it was
    /// one.
    pub fn holds_any(&self) -> bool {
        self.holds(|_| true) || {
            let registered = self.waiting().registered.clone();
            let mut mains: Vec<Key> = Vec::new();
            for main in registered.iter().filter_map(|bound| bound.key) {
                if !mains.contains(&main) {
                    mains.push(main);
                }
            }
            mains.into_iter().any(|main| self.down(main) == Some(true))
        }
    }

    /// The shortcut on `combination` was let go of, or never registered after
    /// all: the backend reports nothing more of a press of it, so its main key
    /// no longer belongs to it. A release it held back still goes once the key
    /// is up.
    pub fn let_go(&self, combination: &str) {
        let Ok(bound) = combination.parse::<Hotkey>() else {
            return;
        };
        let mut waiting = self.waiting();
        waiting.registered.retain(|registered| *registered != bound);
        waiting
            .owners
            .retain(|owner| owner.held_back || owner.combination != bound);
        waiting
            .swallowed
            .retain(|swallowed| swallowed.combination != bound);
    }

    /// `waiting` once no look hands releases on any more, or
    /// `handed_within` ([`RELEASES_HANDED_WITHIN`]) passed.
    fn handed_on<'a>(&'a self, mut waiting: MutexGuard<'a, Waiting>) -> MutexGuard<'a, Waiting> {
        if waiting.in_flight == 0 {
            return waiting;
        }
        waiting.pressing += 1;
        self.waiting.1.notify_all();
        let (mut waiting, timeout) = self
            .waiting
            .1
            .wait_timeout_while(waiting, self.handed_within, |waiting| waiting.in_flight > 0)
            .unwrap_or_else(PoisonError::into_inner);
        waiting.pressing -= 1;
        if timeout.timed_out() {
            log::warn!(
                "A press didn't wait any longer for {} release(s) being handed on",
                waiting.in_flight
            );
        }
        waiting
    }

    /// Hands on each release held back that is due at `at`: its main key
    /// was read up or can't be read any more. Whether a release still waits
    /// for its main key; only then is a key read at all.
    pub fn look(&self, at: Instant) -> bool {
        self.look_then(|| at)
    }

    /// [`MainKeyReleases::look`] at the moment `now` gives once the keys
    /// were read: a key read up went up before that moment, never after it,
    /// however long the read was held up (a busy machine), so a hold never
    /// counts shorter than it was.
    fn look_then(&self, now: impl FnOnce() -> Instant) -> bool {
        let mut mains: Vec<Key> = self
            .waiting()
            .owners
            .iter()
            .filter(|owner| owner.held_back)
            .map(|owner| owner.main)
            .collect();
        if mains.is_empty() {
            return false;
        }
        mains.dedup();
        // Read without the lock: a press or a release may come meanwhile,
        // and only the keys read here decide.
        let up: Vec<Key> = mains
            .into_iter()
            .filter(|&key| self.down(key) != Some(true))
            .collect();
        let at = now();
        let (due, waits) = {
            let mut waiting = self.waiting();
            let (due, kept): (Vec<Owner>, Vec<Owner>) = std::mem::take(&mut waiting.owners)
                .into_iter()
                .partition(|owner| owner.held_back && up.contains(&owner.main));
            waiting.owners = kept;
            waiting.in_flight += due.len();
            let waits = waiting.owners.iter().any(|owner| owner.held_back);
            (due, waits)
        };
        for owner in due {
            // Counted out however the hand-on ends, a panic in it too, so no
            // press waits for it.
            let _handed = InFlight(self);
            if let Some(release) = owner.release {
                release(at);
            }
        }
        waits
    }

    /// Whether a thread has to look after what waits now; marks it as
    /// looked after.
    fn starts_watching(&self, waiting: &mut Waiting) -> bool {
        let start = !waiting.watching && !self.by_hand;
        if start {
            waiting.watching = true;
        }
        start
    }

    /// Looks after the releases held back on a thread of its own, until
    /// none waits for its main key any more.
    fn watch(&self) {
        let gate = self.clone();
        let started = std::thread::Builder::new()
            .name("main-key-releases".into())
            .spawn(move || {
                // However the thread ends, a panic in a hand-on too, the
                // next release held back starts another.
                let watching = Watching(&gate);
                loop {
                    std::thread::sleep(LOOK_EVERY);
                    if gate.look_then(Instant::now) {
                        continue;
                    }
                    let mut waiting = gate.waiting();
                    if !waiting.owners.iter().any(|owner| owner.held_back) {
                        waiting.watching = false;
                        std::mem::forget(watching);
                        return;
                    }
                }
            });
        if let Err(error) = started {
            // Nothing would hand them on: they go now, so no hold stays on.
            log::warn!("No thread for the releases held back ({error}); they go on at once");
            let due: Vec<Owner> = {
                let mut waiting = self.waiting();
                waiting.watching = false;
                let (due, kept) = std::mem::take(&mut waiting.owners)
                    .into_iter()
                    .partition(|owner| owner.held_back);
                waiting.owners = kept;
                due
            };
            let now = Instant::now();
            for owner in due.into_iter().filter_map(|owner| owner.release) {
                owner(now);
            }
        }
    }
}

/// A release a look hands on: counted out of `in_flight` when it is done, or
/// breaks off.
struct InFlight<'a>(&'a MainKeyReleases);

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.0.waiting().in_flight -= 1;
        self.0.waiting.1.notify_all();
    }
}

/// The thread that looks after the releases held back: one that ends by a
/// panic no longer counts as looking. One that ends as it should says so
/// under the lock and forgets this.
struct Watching<'a>(&'a MainKeyReleases);

impl Drop for Watching<'_> {
    fn drop(&mut self) {
        self.0.waiting().watching = false;
    }
}
