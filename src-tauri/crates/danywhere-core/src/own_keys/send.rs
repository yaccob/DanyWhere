//! How DanyWhere's keys go out: the wait for the modifier keys, the way
//! each key takes, the shortcuts that step aside for it and the window it
//! may go into (see the module `own_keys`).

use std::time::{Duration, Instant};

use super::{FrontWindow, HeldKeys, OwnKeys, Place, Reach};
use crate::append_text::AppendKey;
use crate::key_combo::keys_here::KeysHere;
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

/// What DanyWhere is about to send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Going {
    /// A key of its own.
    Key(AppendKey),
    /// A text: the paste's keys, or the text typed.
    Text,
}

/// The system as a key DanyWhere sends meets it: the platform's side.
pub trait KeySender {
    /// How a key DanyWhere sends reaches the application now
    /// ([`Reach::of`], with the Carbon hot keys held now).
    fn reach(&mut self) -> Reach;
    /// Which key of the keyboard a combination means now, for the shortcuts
    /// as for the keys pressed.
    fn keys_here(&mut self) -> KeysHere;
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
    /// Waits as long as `held` says that the person holds a key, however
    /// long; the error where nothing is to be sent any more after it.
    fn wait_while(&mut self, held: &mut dyn FnMut() -> bool) -> Result<(), Why> {
        while held() {
            self.pause(MODIFIER_POLL);
        }
        Ok(())
    }
}

/// The shortcuts registered now, as a key of DanyWhere's meets them on the
/// way of [`Reach::Taken`].
pub trait StepAside {
    /// Whether the person holds a key now that `going` has to wait for
    /// ([`held_down`](super::held_down)): the one place a key of
    /// DanyWhere's ([`OwnKeys::send`]), the paste and a typed text ask. Not
    /// known by default.
    fn held(&mut self, going: Going) -> bool {
        let _ = going;
        false
    }
    /// Takes off every shortcut registered now that would hear `key`, for
    /// the moment of the key: whether one did (it stood in the key's way);
    /// an error where that can't be done now.
    fn take_off(&mut self, key: AppendKey) -> Result<bool, String>;
    /// Takes off every shortcut registered now on modifiers alone that
    /// DanyWhere's `modifiers` set off by themselves and the person doesn't
    /// hold ([`ModifiersAside::takes_off`]), for the moment they are out:
    /// whether one did; an error where that can't be done now, or not in
    /// time. Only where the shortcuts hear DanyWhere's modifiers alone
    /// ([`Reach::modifiers_heard`]).
    ///
    /// Where it takes them off, it does so through [`modifiers_step_aside`]
    /// with `own`, on the thread that holds the shortcuts, right where they
    /// go: the person's keyboard is read right before, and the ledger hears
    /// of every shortcut that went, also where that came after the caller
    /// stopped waiting or broke off after some of them. Only so a press of
    /// the person's in that moment gets its release
    /// ([`OwnKeys::stepped_aside`]).
    fn take_off_modifiers(
        &mut self,
        own: Option<&OwnKeys>,
        modifiers: Modifiers,
    ) -> Result<bool, String> {
        let _ = (own, modifiers);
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

/// What a taking off of the shortcuts for DanyWhere's modifiers did
/// ([`modifiers_step_aside`]).
#[derive(Default)]
pub struct TakenOff {
    /// The combinations of the shortcuts taken off, as their backend names
    /// them, those before a refusal too.
    pub combinations: Vec<String>,
    /// The shortcuts whose taking off the backend gave up waiting for and
    /// that are still on their way (handy-keys' thread busy): off for the
    /// table, but the backend may still report a press or a release of
    /// them until it carried the taking off out.
    pub on_their_way: Vec<OnItsWay>,
    /// Why it broke off, where it did: the shortcuts not in `combinations`
    /// or `on_their_way` stay.
    pub refused: Option<String>,
}

impl std::fmt::Debug for TakenOff {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TakenOff")
            .field("combinations", &self.combinations)
            .field(
                "on_their_way",
                &self
                    .on_their_way
                    .iter()
                    .map(|late| &late.combination)
                    .collect::<Vec<_>>(),
            )
            .field("refused", &self.refused)
            .finish()
    }
}

/// Hands what is to run once a taking off is really done to whoever carries
/// it out: run there right after it, or at once where it is done already.
/// Never waits.
pub type WhenOff = Box<dyn FnOnce(Box<dyn FnOnce() + Send>) + Send>;

/// A shortcut whose taking off is on its way ([`TakenOff::on_their_way`]).
pub struct OnItsWay {
    /// Its combination, as its backend names it.
    pub combination: String,
    /// What tells when it is off.
    pub when_off: WhenOff,
}

/// Takes off the shortcuts on modifiers alone that DanyWhere's `modifiers`
/// set off by themselves ([`StepAside::take_off_modifiers`]), with
/// `take_off`, which takes off those the [`ModifiersAside`] it is handed
/// names and says which went: run on the thread that holds the shortcuts,
/// whenever that comes to it. The person's keyboard is read right before
/// (`own`'s [`Keyboards`](super::Keyboards); where there is none, or it
/// can't be read, nothing goes), so a shortcut they hold now stays, however
/// long ago the caller asked; and the ledger hears of each shortcut that
/// went right after, also where `take_off` broke off after some
/// ([`OwnKeys::stepped_aside`]): a press of the person's between the read
/// and the taking off gets its release once their keyboard lets go. A
/// shortcut whose taking off is still on its way counts as gone only once
/// it is done ([`TakenOff::on_their_way`]): its backend still reports what
/// the person did before, a press it keeps for the ledger and a release
/// that ends that press itself, so the ledger hears of it then, from
/// wherever the backend carries it out. Whether one went or is on its way;
/// the refusal where it broke off.
pub fn modifiers_step_aside(
    own: Option<&OwnKeys>,
    modifiers: Modifiers,
    take_off: impl FnOnce(&ModifiersAside) -> TakenOff,
) -> Result<bool, String> {
    let aside = ModifiersAside {
        modifiers,
        held: own.and_then(OwnKeys::keys_held),
    };
    let taken = take_off(&aside);
    let any = !taken.combinations.is_empty() || !taken.on_their_way.is_empty();
    if let Some(own) = own {
        if !taken.combinations.is_empty() {
            own.stepped_aside(|combination| {
                taken
                    .combinations
                    .iter()
                    .any(|off| same_combination(off, combination))
            });
        }
        for late in taken.on_their_way {
            let (own, combination) = (own.clone(), late.combination);
            (late.when_off)(Box::new(move || {
                own.stepped_aside(|down| same_combination(&combination, down));
                own.let_go_of_keyboards_if_idle();
            }));
        }
        // Where this came late, nothing else lets go of what the read keeps
        // open; where it came in time, the keys' own way reads again.
        own.let_go_of_keyboards_if_idle();
    }
    match taken.refused {
        Some(refused) => Err(refused),
        None => Ok(any),
    }
}

/// Whether two names of combinations name the same one: as keys, else as
/// written.
fn same_combination(a: &str, b: &str) -> bool {
    match (a.parse::<Hotkey>(), b.parse::<Hotkey>()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// A [`StepAside`] that can't take anything off, with why.
pub struct CannotStepAside(pub &'static str);

impl StepAside for CannotStepAside {
    fn take_off(&mut self, _key: AppendKey) -> Result<bool, String> {
        Err(self.0.to_string())
    }

    fn take_off_modifiers(
        &mut self,
        _own: Option<&OwnKeys>,
        _modifiers: Modifiers,
    ) -> Result<bool, String> {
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
    /// The dictation was cancelled while they waited for a key of the
    /// person's: nobody is told.
    Cancelled,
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

/// For the log, which says how many and why, never which: what a person presses
/// isn't written down there.
impl std::fmt::Display for Unsent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.keys.len();
        write!(
            f,
            "{count} key{} not sent: ",
            if count == 1 { "" } else { "s" }
        )?;
        match &self.why {
            Why::ModifiersHeld => write!(f, "a modifier key was held"),
            Why::ShortcutsStay(error) => {
                write!(f, "the shortcuts on it couldn't step aside ({error})")
            }
            Why::WindowChanged => write!(f, "another window came to the front meanwhile"),
            Why::WindowUnknown => write!(
                f,
                "a modifier key was waited for or the paste paused, and the system doesn't \
                 say whether the same window is still in front"
            ),
            Why::PasteFailed(_) => write!(
                f,
                "the paste keys before them couldn't be sent, so the text isn't in"
            ),
            Why::Cancelled => write!(f, "the dictation was cancelled"),
            Why::Failed(error) => write!(f, "{error}"),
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
    /// ([`Place::paused`]). It waits as long as the person holds a key it has
    /// to wait for ([`StepAside::held`]). Stops at the first key
    /// that can't go out, and says which weren't sent.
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
            if crate::end_run::cant_send_here(*key) {
                return Err(unsent(Why::Failed("it can't be sent here".into())));
            }
            let going = Going::Key(*key);
            loop {
                let mut held = || {
                    let held = aside.held(going);
                    front.waited |= held;
                    held
                };
                sender.wait_while(&mut held).map_err(unsent)?;
                if sender.held_modifiers_join() {
                    match modifiers_up(sender, pace.modifiers_wait) {
                        Some(waited) => front.waited |= waited,
                        None => return Err(unsent(Why::ModifiersHeld)),
                    }
                }
                if !aside.held(going) {
                    break;
                }
            }
            let reach = match sender.reach() {
                Reach::Marked if !sender.can_mark() => {
                    log::warn!("A key can't carry the mark; its shortcuts step aside for it");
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
        // The ledger hears of those that went from the taking off itself
        // ([`modifiers_step_aside`]).
        let modifiers = super::combination_of(key).modifiers;
        if !modifiers.is_empty() && sender.modifiers_heard() {
            back.0
                .take_off_modifiers(Some(self), modifiers)
                .map_err(Why::ShortcutsStay)?;
        }
        front.after_a_wait(sender)?;
        let outgoing = self.sending_on(key, sender.keys_here());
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
/// holds as read from `own`'s keyboards right before, nor any where they
/// can't be read ([`ModifiersAside::takes_off`]); the ledger hears of
/// those that went from the taking off itself, however late it comes
/// ([`modifiers_step_aside`]). [`Pace::settle`]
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
    let taken_off = match back.0.take_off_modifiers(own, modifiers) {
        Ok(taken_off) => taken_off,
        Err(error) => {
            log::warn!(
                "The shortcuts on {modifiers:?} alone couldn't step aside ({error}); the keys go \
                 all the same"
            );
            false
        }
    };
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
