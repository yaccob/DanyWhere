//! How DanyWhere's keys go out: the wait for the modifier keys, the way
//! each key takes, the shortcuts that step aside for it and the window it
//! may go into (see the module `own_keys`).

use std::time::{Duration, Instant};

use super::{FrontWindow, HeldKeys, OwnKeys, Place, Reach};
use crate::append_text::AppendKey;
use crate::key_combo::{Hotkey, Modifiers};

/// How often a key looks whether the modifier keys are up.
pub const MODIFIER_POLL: Duration = Duration::from_millis(20);

/// The waits around the keys DanyWhere sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    /// Between two keys, so the application handles each one.
    pub gap: Duration,
    /// After a key, before the shortcuts that stepped aside for it come
    /// back: the system hands the key on in this time.
    pub settle: Duration,
    /// How long a key waits for every modifier key to be up.
    pub modifiers_wait: Duration,
}

impl Pace {
    /// From a thread that may wait.
    pub const WORKER: Pace = Pace {
        gap: Duration::from_millis(30),
        settle: Duration::from_millis(30),
        modifiers_wait: Duration::from_secs(1),
    };

    /// From the main thread, which mustn't wait for the person: a modifier
    /// held now keeps the key from going out.
    pub const MAIN_THREAD: Pace = Pace {
        gap: Duration::from_millis(30),
        settle: Duration::from_millis(30),
        modifiers_wait: Duration::ZERO,
    };
}

/// The system as a key DanyWhere sends meets it: the platform's side.
pub trait KeySender {
    /// How a key DanyWhere sends reaches the application now
    /// ([`Reach::of`], with the Carbon hot keys held now).
    fn reach(&mut self) -> Reach;
    /// The window in front now; `None` where the system doesn't say.
    fn front_window(&mut self) -> Option<FrontWindow>;
    /// Whether a key can go out with the mark ([`Reach::Marked`]).
    fn can_mark(&mut self) -> bool;
    /// Whether the shortcuts may hear the modifiers of a key that goes out
    /// now as the person's ([`Reach::modifiers_heard`]: a way among those
    /// tried does): the shortcuts on them alone step aside for it. Which
    /// way takes it is known only once those before it failed, so the way
    /// itself notes them as DanyWhere's ([`OwnKeys::key_modifiers_going`]).
    fn modifiers_heard(&mut self) -> bool {
        false
    }
    /// Presses and releases `key`; `marked`, with the mark a backend of
    /// [`Reach::Marked`] lets pass.
    fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String>;
    /// Whether a modifier key is held now.
    fn modifiers_held(&mut self) -> bool;
    /// Whether a modifier key the person holds joins a key sent now, so
    /// that the key waits for it to go up ([`Pace::modifiers_wait`]):
    /// Windows' `SendInput` and X11's XTest send into the keyboard's state
    /// as it is, held keys included. Not where each event carries the
    /// modifiers it is sent with and no others (macOS, where Enigo sets
    /// every event's flags itself): there no key waits for the modifiers,
    /// and so none looks at the window.
    fn held_modifiers_join(&mut self) -> bool;
    /// Waits `time`.
    fn pause(&mut self, time: Duration);
}

/// The shortcuts registered now, as a key of DanyWhere's meets them on the
/// way of [`Reach::Taken`].
pub trait StepAside {
    /// Takes off every shortcut registered now that would hear `key`, for
    /// the moment of the key: whether one did (it stood in the key's way);
    /// an error where that can't be done now.
    fn take_off(&mut self, key: AppendKey) -> Result<bool, String>;
    /// Takes off every shortcut registered now that `aside` names
    /// ([`ModifiersAside::takes_off`]: on modifiers alone that DanyWhere's
    /// modifiers set off by themselves, and that the person doesn't hold),
    /// for the moment they are out: whether one did; an error where that
    /// can't be done now. Only where the shortcuts hear DanyWhere's
    /// modifiers alone ([`Reach::modifiers_heard`]).
    fn take_off_modifiers(&mut self, aside: &ModifiersAside) -> Result<bool, String> {
        let _ = aside;
        Err("no shortcuts on modifiers alone to step aside".to_string())
    }
    /// Registers what is to be registered now: the shortcuts taken off come
    /// back, unless the recording whose they were ended meanwhile or the
    /// settings changed them.
    fn put_back(&mut self);
}

/// DanyWhere's modifiers about to go out by a way the shortcuts hear them
/// alone, with the keys the person's keyboards hold as they go
/// ([`Keyboards`](super::Keyboards), `None` where they can't be read):
/// which shortcuts on modifiers alone step aside for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModifiersAside {
    pub modifiers: Modifiers,
    pub held: Option<HeldKeys>,
}

impl ModifiersAside {
    /// Whether a shortcut on `combination` steps aside: one DanyWhere's
    /// modifiers set off by themselves ([`super::set_off_by_modifiers`]),
    /// unless the person holds it now, or whether they do can't be told.
    /// handy-keys gives a shortcut taken off and registered again a new
    /// id and never reports the release of one pressed before, so a hold
    /// the person began would never end; it stays, and the ledger holds
    /// its release back until the keyboard lets go
    /// ([`OwnKeys::heard_then`]). The paste's Ctrl+V may then arrive as
    /// "v", as before shortcuts stepped aside.
    pub fn takes_off(&self, combination: &str) -> bool {
        super::set_off_by_modifiers(combination, self.modifiers)
            && combination
                .parse::<Hotkey>()
                .is_ok_and(|bound| self.held.as_ref().is_some_and(|held| !held.hold(&bound)))
    }
}

/// A [`StepAside`] that can't take anything off, with why.
pub struct CannotStepAside(pub &'static str);

impl StepAside for CannotStepAside {
    fn take_off(&mut self, _key: AppendKey) -> Result<bool, String> {
        Err(self.0.to_string())
    }

    fn take_off_modifiers(&mut self, _aside: &ModifiersAside) -> Result<bool, String> {
        Err(self.0.to_string())
    }

    fn put_back(&mut self) {}
}

/// Whether a shortcut registered now lies on a key, asked where nothing can
/// be taken off (the main thread, [`StayPut`]).
pub trait ShortcutsOnKey {
    /// Whether a shortcut registered now would hear `key`; `None` where
    /// that can't be told now without waiting.
    fn on_key(&mut self, key: AppendKey) -> Option<bool>;
}

/// A [`StepAside`] that takes nothing off, with why (`why`): a key no
/// shortcut lies on needs nothing taken off and goes out; one a shortcut
/// lies on, or of which that can't be told now, doesn't.
pub struct StayPut<S> {
    pub why: &'static str,
    pub shortcuts: S,
}

impl<S: ShortcutsOnKey> StepAside for StayPut<S> {
    fn take_off(&mut self, key: AppendKey) -> Result<bool, String> {
        match self.shortcuts.on_key(key) {
            Some(false) => Ok(false),
            Some(true) => Err(format!("{}, and a shortcut lies on it", self.why)),
            None => Err(format!(
                "{}, and whether a shortcut lies on it can't be told now",
                self.why
            )),
        }
    }

    fn put_back(&mut self) {}
}

/// Why a key DanyWhere was to send wasn't sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// A modifier key was still held after [`Pace::modifiers_wait`].
    ModifiersHeld,
    /// The shortcuts on its combination couldn't step aside.
    ShortcutsStay(String),
    /// Another window came to the front after the text went in.
    WindowChanged,
    /// The system doesn't say which window is in front, and a modifier
    /// key was waited for or the text's way paused ([`Place::paused`]):
    /// the person may have switched meanwhile.
    WindowUnknown,
    /// The paste keys before them couldn't be sent: the text isn't in
    /// either, so the person is told the paste failed, not that the text
    /// is in; where that came from as the dictation's own paste says it
    /// (`InsertError::origin`), so the same failure is sorted alike on
    /// both ways (`NoticeCode::cause`).
    PasteFailed(Option<crate::notices::NoticeOrigin>),
    /// The system refused it.
    Failed(String),
}

/// The keys of an "Append" value that weren't sent: the first with why,
/// and those after it, which didn't go out either.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsent {
    pub keys: Vec<AppendKey>,
    pub why: Why,
}

impl std::fmt::Display for Unsent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let keys = &self.keys;
        match &self.why {
            Why::ModifiersHeld => write!(f, "{keys:?} not sent: a modifier key was held"),
            Why::ShortcutsStay(error) => write!(
                f,
                "{keys:?} not sent: the shortcuts on it couldn't step aside ({error})"
            ),
            Why::WindowChanged => write!(
                f,
                "{keys:?} not sent: another window came to the front after the text"
            ),
            Why::WindowUnknown => write!(
                f,
                "{keys:?} not sent: a modifier key was waited for or the paste paused, \
                 and the system doesn't say whether the same window is still in front"
            ),
            Why::PasteFailed(_) => write!(
                f,
                "{keys:?} not sent: the paste keys before them couldn't be sent, so the \
                 text isn't in"
            ),
            Why::Failed(error) => write!(f, "{keys:?} not sent: {error}"),
        }
    }
}

/// Puts the shortcuts back when dropped: after the key, after an error,
/// after a panic.
struct Back<'a>(&'a mut dyn StepAside);

impl Drop for Back<'_> {
    fn drop(&mut self) {
        self.0.put_back();
    }
}

impl OwnKeys {
    /// Sends `keys` in their order, each as the reach the platform gives
    /// after the wait for the modifier keys lets it reach the application
    /// (see the module), paced by `pace`, and only into `place`'s window,
    /// the one that was in front when the text went in (`None` where the
    /// system doesn't say), after a wait or a pause of the text's way
    /// ([`Place::paused`]). Stops at the first key that can't go out, and
    /// says which weren't sent.
    pub fn send(
        &self,
        keys: &[AppendKey],
        place: impl Into<Place>,
        sender: &mut dyn KeySender,
        aside: &mut dyn StepAside,
        pace: Pace,
    ) -> Result<(), Unsent> {
        let place = place.into();
        let mut front = Front {
            window: place.window,
            waited: place.paused,
        };
        for (index, key) in keys.iter().enumerate() {
            if index > 0 {
                sender.pause(pace.gap);
            }
            let unsent = |why: Why| Unsent {
                keys: keys[index..].to_vec(),
                why,
            };
            if sender.held_modifiers_join() {
                match modifiers_up(sender, pace.modifiers_wait) {
                    Some(waited) => front.waited |= waited,
                    None => return Err(unsent(Why::ModifiersHeld)),
                }
            }
            let reach = match sender.reach() {
                Reach::Marked if !sender.can_mark() => {
                    log::warn!("{key:?} can't carry the mark; its shortcuts step aside for it");
                    Reach::Taken
                }
                reach => reach,
            };
            match reach {
                Reach::Marked | Reach::Unheard => {
                    front.after_a_wait(sender).map_err(unsent)?;
                    sender
                        .press(*key, reach == Reach::Marked)
                        .map_err(|e| unsent(Why::Failed(e)))?;
                }
                Reach::Taken => self
                    .send_aside(*key, sender, aside, pace, &mut front)
                    .map_err(unsent)?,
            }
        }
        Ok(())
    }

    /// One key on the way of [`Reach::Taken`]: its shortcuts taken off,
    /// the window checked, the key pressed (with the mark where it can
    /// carry one, for a handy-keys that hears again), [`Pace::settle`]
    /// waited, and the shortcuts put back, whatever happened.
    fn send_aside(
        &self,
        key: AppendKey,
        sender: &mut dyn KeySender,
        aside: &mut dyn StepAside,
        pace: Pace,
        front: &mut Front,
    ) -> Result<(), Why> {
        let back = Back(aside);
        // A few milliseconds, no time to switch windows: no wait.
        back.0.take_off(key).map_err(Why::ShortcutsStay)?;
        // Where the shortcuts hear the key's modifiers alone, those on
        // them alone step aside too. The modifiers count as ours only on
        // the way that sends them, which notes them itself
        // ([`OwnKeys::key_modifiers_going`]).
        let modifiers = super::combination_of(key).modifiers;
        if !modifiers.is_empty() && sender.modifiers_heard() {
            let aside = ModifiersAside {
                modifiers,
                held: self.keys_held(),
            };
            if back
                .0
                .take_off_modifiers(&aside)
                .map_err(Why::ShortcutsStay)?
            {
                self.stepped_aside(|combination| aside.takes_off(combination));
            }
        }
        front.after_a_wait(sender)?;
        let outgoing = self.sending(key);
        let marked = sender.can_mark();
        let pressed = sender.press(key, marked);
        sender.pause(pace.settle);
        drop(back);
        outgoing.went_out(Instant::now());
        self.let_go_of_keyboards_if_idle();
        pressed.map_err(Why::Failed)
    }
}

/// Runs `send`, which sends DanyWhere's `modifiers` by a way on which the
/// shortcuts hear them alone (the paste's keys or a typed text through
/// dotool or ydotool under handy-keys on Linux, [`Reach::modifiers_heard`]).
/// The shortcuts on those modifiers alone step aside while it runs
/// ([`StepAside::take_off_modifiers`]): handy-keys would otherwise keep a
/// modifier that sets one off from the application (the paste's Ctrl+V
/// would arrive as "v"), and start a recording with it; not one the person
/// holds as read from `own`'s keyboards, nor any where they can't be read
/// ([`ModifiersAside::takes_off`]). [`Pace::settle`]
/// is waited (`pause`) after it where one was taken off, so the system
/// hands the keys on before they come back, and they come back however it
/// went. Where they can't be taken off, `send` runs all the same: a paste
/// or a text not sent is worse than a letter without its modifier.
pub fn with_modifiers_aside<T>(
    own: Option<&OwnKeys>,
    aside: &mut dyn StepAside,
    modifiers: Modifiers,
    pause: impl FnOnce(Duration),
    send: impl FnOnce() -> T,
) -> T {
    let back = Back(aside);
    let going = ModifiersAside {
        modifiers,
        held: own.and_then(OwnKeys::keys_held),
    };
    let taken_off = match back.0.take_off_modifiers(&going) {
        Ok(taken_off) => taken_off,
        Err(error) => {
            log::warn!(
                "The shortcuts on {modifiers:?} alone couldn't step aside ({error}); the keys go \
                 all the same"
            );
            false
        }
    };
    if taken_off {
        if let Some(own) = own {
            own.stepped_aside(|combination| going.takes_off(combination));
        }
    }
    let sent = send();
    if taken_off {
        pause(Pace::WORKER.settle);
    }
    drop(back);
    if let Some(own) = own {
        own.let_go_of_keyboards_if_idle();
    }
    sent
}

/// Waits up to `wait` until no modifier key is held: whether it waited at
/// all once none is, `None` while one still is.
fn modifiers_up(sender: &mut dyn KeySender, wait: Duration) -> Option<bool> {
    let mut waited = Duration::ZERO;
    while sender.modifiers_held() {
        if waited >= wait {
            return None;
        }
        sender.pause(MODIFIER_POLL);
        waited += MODIFIER_POLL;
    }
    Some(waited > Duration::ZERO)
}

/// The window the text went into, and whether a key waited since for the
/// modifier keys or the text's way paused ([`Place::paused`]). Taking a
/// shortcut off for a key isn't a wait: it takes a few milliseconds, no
/// time to switch windows.
struct Front {
    window: Option<FrontWindow>,
    waited: bool,
}

impl Front {
    /// Whether a key may go out now: at once where nothing was waited for,
    /// as before DanyWhere compared windows, since the person had no time
    /// to switch and a paste may itself open a window in front (a list of
    /// suggestions); after a wait only into the same place
    /// ([`FrontWindow::still`]), and where the system doesn't say, not at
    /// all.
    fn after_a_wait(&self, sender: &mut dyn KeySender) -> Result<(), Why> {
        if !self.waited {
            return Ok(());
        }
        match &self.window {
            Some(window) => match sender.front_window() {
                Some(now) if window.still(&now) => Ok(()),
                _ => Err(Why::WindowChanged),
            },
            None => Err(Why::WindowUnknown),
        }
    }
}

#[cfg(test)]
mod tests;
