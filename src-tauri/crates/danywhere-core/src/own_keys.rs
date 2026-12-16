//! The key presses DanyWhere sends itself, after a dictation's text (an end
//! shortcut's "Then a key press", Handy's "Auto Submit"): how each reaches
//! the application in front, and which presses a shortcut hears are
//! DanyWhere's own. A key DanyWhere sends goes through the system like the
//! person's, so where a shortcut has its combination the system may hand
//! it to DanyWhere instead of the application: the next recording's end
//! shortcut on Enter would take the Enter of the dictation before it, and
//! the message would stay unsent.
//!
//! How a key gets past the shortcuts depends on the backend that holds
//! them ([`Reach::of`]):
//!
//! - handy-keys on macOS and Windows ([`Reach::Marked`]): its event tap and
//!   its keyboard hook let an event with their mark pass without judging it
//!   (`EventSourceUserData`, `dwExtraInfo`), so the key goes out with that
//!   mark and reaches the application while the recording goes on. Where
//!   the platform can't put the mark on ([`KeySender::can_mark`]), the key
//!   takes the way of [`Reach::Taken`]. So it does while macOS's Secure
//!   Input is on or handy-keys' fallback still holds the shortcuts as Carbon
//!   hot keys, which take a key whatever its mark
//!   ([`Reach::with_carbon_hot_keys`]);
//! - handy-keys on Linux ([`Reach::Unheard`]): it reads the keyboards'
//!   devices, and a key Enigo sends goes to the display server, never
//!   through them; no shortcut hears it. The same without built-in
//!   shortcuts;
//! - Tauri's global-shortcut plugin ([`Reach::Taken`]): the system hands
//!   every press of a registered combination to DanyWhere
//!   (`RegisterHotKey`, Carbon's hot keys, X11's grab), and no mark changes
//!   that. So the shortcuts on that very key step aside for the moment of
//!   the key ([`StepAside`]): taken off, the key pressed, [`Pace::settle`]
//!   waited, and put back as they are to be then, after an error too. A
//!   press of the person's in that moment goes to the application. Where
//!   they can't be taken off, the key isn't sent at all.
//!
//! Every key waits first until no modifier key is held
//! ([`Pace::modifiers_wait`]), so an Enter doesn't arrive as Shift+Enter; one
//! still held then keeps it from going out. The way a key takes is decided
//! after that wait, for each key ([`KeySender::reach`]): the shortcuts may
//! have changed meanwhile. Where nothing was waited for, neither a modifier
//! key nor a shortcut on the key's combination ([`StepAside::take_off`]),
//! the key goes out at once without a look at the window, as it did before
//! DanyWhere compared windows: the person had no time to switch, and the
//! paste may itself have opened a window in front, such as a list of
//! suggestions. After a wait the key goes out only where the text went in
//! ([`FrontWindow::still`]): the caller takes the place right before its
//! paste, typing or script and hands it over, and it must be the same right
//! before the key ([`KeySender::front_window`]): the same application or
//! window in front, and, where the system says, the same window with the
//! keyboard focus; where the system doesn't say which window is in front
//! (Wayland), the key isn't sent after a wait. A key that isn't sent ([`Unsent`]) is
//! never sent later, and the ones after it in the same "Append" value
//! aren't sent either: the caller tells the person.
//!
//! The ledger is the second line of defence on the way of [`Reach::Taken`]:
//! a key sent there that still comes back as the press of a shortcut, within
//! [`RETURN_WITHIN`] of the shortcuts' return, was taken from the
//! application ([`Heard::OwnTaken`]): it is dropped, so it ends, cancels or
//! instructs nothing, and the caller tells the person that it wasn't sent.
//! Each key sent lets exactly one press of a shortcut whose combination it
//! is pass as DanyWhere's, the oldest first; any other press, and any press
//! beyond those sent, is the person's. A key sent with the mark, or one no
//! shortcut hears, lets none pass.
//!
//! The release of a press that was DanyWhere's own is its own too, and so
//! is a held-down report in between; nothing else about a release.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::append_text::{AppendKey, KeyPlatform};
use crate::key_combo::{Hotkey, Key, Modifiers};
use crate::notices::{self, NoticeSource, NoticeStoreHost};
use crate::settings::KeyboardImplementation;

/// How long after the shortcuts came back a key DanyWhere sent may still
/// come back as a shortcut's press. The key went out before they came
/// back and [`Pace::settle`] was waited for it, so only a computer far
/// behind hands it on later; a press of the person's in this time counts
/// as DanyWhere's.
pub const RETURN_WITHIN: Duration = Duration::from_millis(100);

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

/// An edge of a shortcut as its backend reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// The combination went down.
    Down,
    /// It is still down: a tap-through press became a hold.
    Held,
    /// It went up.
    Up,
}

/// What the shortcut backend in use does with a key DanyWhere sends (see
/// the module).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// A key with DanyWhere's mark passes every shortcut.
    Marked,
    /// The backend never sees a key DanyWhere sends.
    Unheard,
    /// A shortcut with its combination takes it from the application.
    Taken,
}

impl Reach {
    /// The reach of the keys DanyWhere sends while `implementation` holds
    /// the shortcuts on `platform`.
    pub fn of(implementation: KeyboardImplementation, platform: KeyPlatform) -> Self {
        match (implementation, platform) {
            (KeyboardImplementation::HandyKeys, KeyPlatform::Macos | KeyPlatform::Windows) => {
                Reach::Marked
            }
            (KeyboardImplementation::HandyKeys, KeyPlatform::Linux)
            | (KeyboardImplementation::None, _) => Reach::Unheard,
            (KeyboardImplementation::Tauri, _) => Reach::Taken,
        }
    }

    /// This reach while Carbon hot keys may hold the shortcuts (`on`):
    /// macOS's Secure Input is on, or handy-keys' fallback hasn't let go of
    /// its Carbon registrations yet (`secure_input`). Those take a key
    /// whatever its mark.
    pub fn with_carbon_hot_keys(self, on: bool) -> Self {
        match self {
            Reach::Marked if on => Reach::Taken,
            reach => reach,
        }
    }
}

/// Where a text went in, as the platform names it, so that a key DanyWhere
/// sends after a wait goes only there ([`FrontWindow::still`]).
#[derive(Debug, Clone)]
pub struct FrontWindow {
    /// What the system names as in front: macOS the application's process,
    /// Windows the foreground window, X11 the active window.
    pub front: String,
    /// Inside it, the window with the keyboard focus, where the system says
    /// (macOS: the application's `AXFocusedWindow`, through Accessibility);
    /// `None` where it doesn't, or the application didn't answer in time.
    pub focused: Option<FocusedWindow>,
}

impl FrontWindow {
    /// `front` alone: the system says nothing of a window inside it.
    pub fn named(front: impl Into<String>) -> Self {
        Self {
            front: front.into(),
            focused: None,
        }
    }

    /// `front` with the window inside it that has the keyboard focus.
    pub fn with_focus(front: impl Into<String>, focused: FocusedWindow) -> Self {
        Self {
            front: front.into(),
            focused: Some(focused),
        }
    }

    /// Whether `now` is still this place: the same front, and the same
    /// focused window where it is known both times. Where the application
    /// didn't say either time, the front alone decides: the key then goes
    /// into the application the text went into, as before DanyWhere
    /// compared windows, rather than stay away from a window that never
    /// changed.
    pub fn still(&self, now: &FrontWindow) -> bool {
        self.front == now.front
            && match (&self.focused, &now.focused) {
                (Some(then), Some(now)) => then.same_as(now),
                _ => true,
            }
    }
}

/// A window with the keyboard focus as the platform holds it (macOS: an
/// `AXUIElement`), which only the platform can compare ([`SameWindow`]).
#[derive(Clone)]
pub struct FocusedWindow(Arc<dyn SameWindow>);

/// How the platform tells whether two focused windows are one
/// ([`FocusedWindow`]).
pub trait SameWindow: Send + Sync + 'static {
    /// Whether `other` is the same window; `other` may be of another kind.
    fn same_as(&self, other: &dyn SameWindow) -> bool;
    /// For the platform to find its own kind in `other`.
    fn as_any(&self) -> &dyn std::any::Any;
}

impl FocusedWindow {
    pub fn new(window: impl SameWindow) -> Self {
        Self(Arc::new(window))
    }

    /// A window the platform names by a string: equal names, one window.
    pub fn named(name: impl Into<String>) -> Self {
        Self::new(Named(name.into()))
    }

    pub fn same_as(&self, other: &FocusedWindow) -> bool {
        self.0.same_as(other.0.as_ref())
    }
}

impl std::fmt::Debug for FocusedWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FocusedWindow")
    }
}

/// A focused window named by a string ([`FocusedWindow::named`]).
struct Named(String);

impl SameWindow for Named {
    fn same_as(&self, other: &dyn SameWindow) -> bool {
        other
            .as_any()
            .downcast_ref::<Named>()
            .is_some_and(|other| other.0 == self.0)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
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
    /// Presses and releases `key`; `marked`, with the mark a backend of
    /// [`Reach::Marked`] lets pass.
    fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String>;
    /// Whether a modifier key is held now.
    fn modifiers_held(&mut self) -> bool;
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
    /// Registers what is to be registered now: the shortcuts taken off come
    /// back, unless the recording whose they were ended meanwhile or the
    /// settings changed them.
    fn put_back(&mut self);
}

/// A [`StepAside`] that can't take anything off, with why.
pub struct CannotStepAside(pub &'static str);

impl StepAside for CannotStepAside {
    fn take_off(&mut self, _key: AppendKey) -> Result<bool, String> {
        Err(self.0.to_string())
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
    /// key was waited for: the person may have switched meanwhile.
    WindowUnknown,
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
                "{keys:?} not sent: a modifier key was waited for, and the system \
                 doesn't say whether the same window is still in front"
            ),
            Why::Failed(error) => write!(f, "{keys:?} not sent: {error}"),
        }
    }
}

/// What a shortcut heard, as far as DanyWhere's own keys go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// The person's press or release.
    Persons,
    /// A release, or a held-down report, of a press that was DanyWhere's.
    Own,
    /// DanyWhere's `key`, which a shortcut took from the application.
    OwnTaken(AppendKey),
}

/// The keys DanyWhere sent and has not seen come back (see the module).
/// One per app; a clone is the same ledger.
#[derive(Clone, Default)]
pub struct OwnKeys(Arc<Mutex<Ledger>>);

#[derive(Default)]
struct Ledger {
    /// Numbers the keys sent, so an [`Outgoing`] finds its own.
    next: u64,
    /// The keys sent and not come back, the oldest first.
    waiting: Vec<Waiting>,
    /// The combinations whose press came back as DanyWhere's own and
    /// whose release hasn't yet, with when the press came.
    down: Vec<(Hotkey, Instant)>,
    /// A notice of a key that wasn't sent waits for the overlay, which a
    /// recording had when it was raised.
    owed: bool,
}

/// Where the notice of a key that wasn't sent shows now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tell {
    /// On the overlay, as a dictation's notice does.
    OnOverlay,
    /// In the window, the tray and the footer only: a recording has the
    /// overlay; the notice shows there once it is free
    /// ([`OwnKeys::overlay_free`]).
    WithoutOverlay,
}

struct Waiting {
    id: u64,
    key: AppendKey,
    /// When the shortcuts were back; `None` while it is still being sent.
    went_out: Option<Instant>,
}

impl Ledger {
    /// Forgets the keys that can't come back anymore at `at`.
    fn forget_before(&mut self, at: Instant) {
        let gone = |since: Instant| at.saturating_duration_since(since) > RETURN_WITHIN;
        self.waiting
            .retain(|waiting| !waiting.went_out.is_some_and(gone));
        self.down
            .retain(|(_, since)| at.saturating_duration_since(*since) <= HELD_DOWN_AT_MOST);
    }
}

/// How long the release of a press that was DanyWhere's may take: a key
/// DanyWhere presses goes up at once.
const HELD_DOWN_AT_MOST: Duration = Duration::from_secs(1);

/// A key on its way out: it waits from [`OwnKeys::sending`] on, before it
/// goes out, so it can't come back before it is known. Dropped, it went
/// out then.
pub struct Outgoing {
    keys: OwnKeys,
    id: u64,
    settled: bool,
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
    pub fn new() -> Self {
        Self::default()
    }

    fn ledger(&self) -> std::sync::MutexGuard<'_, Ledger> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Sends `keys` in their order, each as the reach the platform gives
    /// after the wait for the modifier keys lets it reach the application
    /// (see the module), paced by `pace`, and only into `window`, the one
    /// that was in front when the text went in (`None` where the system
    /// doesn't say). Stops at the first key that can't go out, and says
    /// which weren't sent.
    pub fn send(
        &self,
        keys: &[AppendKey],
        window: Option<FrontWindow>,
        sender: &mut dyn KeySender,
        aside: &mut dyn StepAside,
        pace: Pace,
    ) -> Result<(), Unsent> {
        let mut front = Front {
            window,
            waited: false,
        };
        for (index, key) in keys.iter().enumerate() {
            if index > 0 {
                sender.pause(pace.gap);
            }
            let unsent = |why: Why| Unsent {
                keys: keys[index..].to_vec(),
                why,
            };
            match modifiers_up(sender, pace.modifiers_wait) {
                Some(waited) => front.waited |= waited,
                None => return Err(unsent(Why::ModifiersHeld)),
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
        front.waited |= back.0.take_off(key).map_err(Why::ShortcutsStay)?;
        front.after_a_wait(sender)?;
        let outgoing = self.sending(key);
        let marked = sender.can_mark();
        let pressed = sender.press(key, marked);
        sender.pause(pace.settle);
        drop(back);
        outgoing.went_out(Instant::now());
        pressed.map_err(Why::Failed)
    }

    /// DanyWhere is about to send `key`, which a shortcut may take.
    pub fn sending(&self, key: AppendKey) -> Outgoing {
        let mut ledger = self.ledger();
        ledger.next += 1;
        let id = ledger.next;
        ledger.waiting.push(Waiting {
            id,
            key,
            went_out: None,
        });
        Outgoing {
            keys: self.clone(),
            id,
            settled: false,
        }
    }

    /// What `edge` of a shortcut with `combination` (as its backend names
    /// it) at `at` is: the person's, or a key DanyWhere sent itself, which
    /// was taken from the application and is dropped.
    pub fn heard(&self, combination: &str, edge: Edge, at: Instant) -> Heard {
        let Ok(bound) = combination.parse::<Hotkey>() else {
            return Heard::Persons;
        };
        let mut ledger = self.ledger();
        ledger.forget_before(at);
        match edge {
            Edge::Down => {
                let Some(index) = ledger
                    .waiting
                    .iter()
                    .position(|waiting| heard_as(&bound, &combination_of(waiting.key)))
                else {
                    return Heard::Persons;
                };
                let waiting = ledger.waiting.remove(index);
                ledger.down.push((bound, at));
                Heard::OwnTaken(waiting.key)
            }
            Edge::Held if ledger.down.iter().any(|(down, _)| *down == bound) => Heard::Own,
            Edge::Held => Heard::Persons,
            Edge::Up => match ledger.down.iter().position(|(down, _)| *down == bound) {
                Some(index) => {
                    ledger.down.remove(index);
                    Heard::Own
                }
                None => Heard::Persons,
            },
        }
    }

    /// A key wasn't sent, or a shortcut took it: where its notice shows
    /// now, while a recording runs (`recording`) or not.
    pub fn not_sent(&self, recording: bool) -> Tell {
        self.ledger().owed = recording;
        if recording {
            Tell::WithoutOverlay
        } else {
            Tell::OnOverlay
        }
    }

    /// Keys went out: whether the notice of keys not sent before may end
    /// now. Not while it waits for the overlay: the person hasn't seen it,
    /// and the keys that weren't sent are still missing where they were to
    /// go. Once shown ([`OwnKeys::overlay_free`]), or dismissed (the app
    /// shows only a notice still active), keys that go out end it.
    pub fn went_out(&self) -> bool {
        !self.ledger().owed
    }

    /// Keys went out: ends the notice of keys not sent before (`KeyNotSent`,
    /// source `Keys`) where [`OwnKeys::went_out`] lets it end.
    pub fn keys_went_out<A: NoticeStoreHost>(&self, app: &A) {
        if self.went_out() {
            notices::clear(app, NoticeSource::Keys);
        }
    }

    /// The overlay was hidden, while a recording runs (`recording`) or
    /// not: whether the notice that waited for it shows there now. Once.
    pub fn overlay_free(&self, recording: bool) -> bool {
        if recording {
            return false;
        }
        std::mem::take(&mut self.ledger().owed)
    }

    /// Whether `edge` of a shortcut with `combination` at `at` is a key
    /// DanyWhere sent itself ([`OwnKeys::heard`]).
    pub fn is_own(&self, combination: &str, edge: Edge, at: Instant) -> bool {
        self.heard(combination, edge, at) != Heard::Persons
    }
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

/// The window the text went into, and whether a key waited since: for the
/// modifier keys, or for a shortcut on its combination to step aside.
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

impl Outgoing {
    /// The key went out at `at`.
    pub fn went_out(mut self, at: Instant) {
        self.settle(at);
    }

    fn settle(&mut self, at: Instant) {
        self.settled = true;
        let mut ledger = self.keys.ledger();
        // Not there when it came back while being sent.
        if let Some(waiting) = ledger
            .waiting
            .iter_mut()
            .find(|waiting| waiting.id == self.id)
        {
            waiting.went_out = Some(at);
        }
    }
}

impl Drop for Outgoing {
    fn drop(&mut self) {
        if !self.settled {
            self.settle(Instant::now());
        }
    }
}

/// Whether a shortcut on `combination` hears DanyWhere's `key`.
pub fn heard_by(combination: &str, key: AppendKey) -> bool {
    combination
        .parse::<Hotkey>()
        .is_ok_and(|bound| heard_as(&bound, &combination_of(key)))
}

/// Whether a shortcut whose combination is `bound` hears the key press
/// `sent`: the same key, and the modifiers the shortcut asks for, no
/// others (handy-keys' rule, `Modifiers::matches`).
fn heard_as(bound: &Hotkey, sent: &Hotkey) -> bool {
    bound.key == sent.key && bound.modifiers.matches(sent.modifiers)
}

/// The combination DanyWhere's key press `key` is: Enigo presses the left
/// modifier.
pub fn combination_of(key: AppendKey) -> Hotkey {
    let modifiers = match key {
        AppendKey::Enter | AppendKey::Tab => Modifiers::empty(),
        AppendKey::ShiftEnter => Modifiers::SHIFT_LEFT,
        AppendKey::CmdEnter => Modifiers::CMD_LEFT,
        AppendKey::CtrlEnter => Modifiers::CTRL_LEFT,
    };
    let key = match key {
        AppendKey::Tab => Key::Tab,
        _ => Key::Return,
    };
    Hotkey {
        modifiers,
        key: Some(key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWN: Edge = Edge::Down;
    const UP: Edge = Edge::Up;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// A ledger in which `key` went out at `at`.
    fn sent(key: AppendKey, at: Instant) -> OwnKeys {
        let own = OwnKeys::new();
        own.sending(key).went_out(at);
        own
    }

    #[test]
    fn a_key_sent_comes_back_once_and_its_next_press_is_the_persons() {
        let t0 = Instant::now();
        let own = sent(AppendKey::Enter, t0);
        assert!(own.is_own("enter", DOWN, t0 + ms(5)), "DanyWhere's Enter");
        assert!(own.is_own("enter", UP, t0 + ms(6)), "and its release");
        assert!(
            !own.is_own("enter", DOWN, t0 + ms(40)),
            "the person's Enter"
        );
        assert!(!own.is_own("enter", UP, t0 + ms(120)), "and its release");
    }

    #[test]
    fn two_keys_sent_let_two_presses_pass_and_no_third() {
        let t0 = Instant::now();
        let own = OwnKeys::new();
        own.sending(AppendKey::Enter).went_out(t0);
        own.sending(AppendKey::Enter).went_out(t0 + ms(30));
        assert!(own.is_own("enter", DOWN, t0 + ms(31)));
        assert!(own.is_own("enter", UP, t0 + ms(31)));
        assert!(own.is_own("enter", DOWN, t0 + ms(32)));
        assert!(own.is_own("enter", UP, t0 + ms(32)));
        assert!(!own.is_own("enter", DOWN, t0 + ms(33)));
    }

    #[test]
    fn nothing_sent_nothing_is_own() {
        let own = OwnKeys::new();
        let now = Instant::now();
        assert!(!own.is_own("enter", DOWN, now));
        assert!(!own.is_own("enter", Edge::Held, now));
        assert!(!own.is_own("enter", UP, now));
    }

    #[test]
    fn each_key_comes_back_by_the_names_both_backends_give_it() {
        // handy-keys reports the stored combination, Tauri's plugin its
        // own accelerator ("shift+control+alt+super+<Code>").
        let names: [(AppendKey, &[&str]); 5] = [
            (AppendKey::Enter, &["enter", "return", "Enter"]),
            (AppendKey::Tab, &["tab", "Tab"]),
            (AppendKey::ShiftEnter, &["shift+enter", "shift+Enter"]),
            (
                AppendKey::CtrlEnter,
                &["ctrl+enter", "control+Enter", "ctrl_left+enter"],
            ),
            (
                AppendKey::CmdEnter,
                &["command+enter", "super+enter", "super+Enter", "cmd+return"],
            ),
        ];
        for (key, combinations) in names {
            for combination in combinations {
                let t0 = Instant::now();
                let own = sent(key, t0);
                assert!(
                    own.is_own(combination, DOWN, t0 + ms(2)),
                    "{key:?} as {combination}"
                );
            }
        }
    }

    #[test]
    fn a_key_sent_is_not_another_combination() {
        let t0 = Instant::now();
        let own = sent(AppendKey::Enter, t0);
        for other in [
            "shift+enter",
            "ctrl+enter",
            "command+enter",
            "tab",
            "ctrl+space",
        ] {
            assert!(!own.is_own(other, DOWN, t0 + ms(2)), "{other}");
        }
        assert!(own.is_own("enter", DOWN, t0 + ms(3)), "still waiting");

        let own = sent(AppendKey::CtrlEnter, t0);
        assert!(!own.is_own("enter", DOWN, t0 + ms(2)));
        assert!(
            !own.is_own("ctrl_right+enter", DOWN, t0 + ms(2)),
            "Enigo's Control is the left one"
        );
        assert!(own.is_own("ctrl+enter", DOWN, t0 + ms(3)));
    }

    #[test]
    fn a_key_that_never_came_back_waits_no_longer_than_return_within() {
        let t0 = Instant::now();
        let own = sent(AppendKey::Enter, t0);
        assert!(!own.is_own("enter", DOWN, t0 + RETURN_WITHIN + ms(1)));
        assert!(!own.is_own("enter", DOWN, t0 + RETURN_WITHIN + ms(2)));

        let own = sent(AppendKey::Enter, t0);
        assert!(own.is_own("enter", DOWN, t0 + RETURN_WITHIN));
    }

    #[test]
    fn a_key_still_going_out_waits_however_long_it_takes() {
        let t0 = Instant::now();
        let own = OwnKeys::new();
        let outgoing = own.sending(AppendKey::Tab);
        assert!(own.is_own("tab", DOWN, t0 + RETURN_WITHIN * 5));
        outgoing.went_out(t0 + RETURN_WITHIN * 5);
        assert!(!own.is_own("tab", DOWN, t0 + RETURN_WITHIN * 5));
    }

    #[test]
    fn a_key_dropped_on_its_way_out_went_out_then() {
        let own = OwnKeys::new();
        drop(own.sending(AppendKey::Enter));
        let now = Instant::now();
        assert!(own.is_own("enter", DOWN, now));
        let own = OwnKeys::new();
        drop(own.sending(AppendKey::Enter));
        assert!(!own.is_own("enter", DOWN, now + RETURN_WITHIN + ms(50)));
    }

    #[test]
    fn a_tap_through_report_of_an_own_press_is_own_to_its_release() {
        let t0 = Instant::now();
        let own = sent(AppendKey::ShiftEnter, t0);
        assert!(own.is_own("shift+enter", DOWN, t0 + ms(1)));
        assert!(own.is_own("shift+enter", Edge::Held, t0 + ms(2)));
        assert!(own.is_own("shift+enter", UP, t0 + ms(3)));
        assert!(!own.is_own("shift+enter", Edge::Held, t0 + ms(4)));
        assert!(!own.is_own("shift+enter", UP, t0 + ms(5)));
    }

    #[test]
    fn a_combination_no_backend_names_is_the_persons() {
        let t0 = Instant::now();
        let own = sent(AppendKey::Enter, t0);
        assert!(!own.is_own("", DOWN, t0));
        assert!(!own.is_own("enter+tab", DOWN, t0));
        assert!(own.is_own("enter", DOWN, t0));
    }

    #[test]
    fn clones_share_the_ledger() {
        let t0 = Instant::now();
        let own = OwnKeys::new();
        own.clone().sending(AppendKey::Enter).went_out(t0);
        assert!(own.clone().is_own("enter", DOWN, t0));
        assert!(!own.is_own("enter", DOWN, t0));
    }

    // How a key goes out: the calls in their order, not the clock.

    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Call {
        Window,
        Modifiers,
        AskReach,
        Pause(Duration),
        TakeOff(AppendKey),
        Press(AppendKey, bool),
        PutBack,
    }
    use Call::*;

    /// Answers in turn: each call takes the first, the last stays.
    #[derive(Clone)]
    struct Turns<T: Clone>(Rc<RefCell<Vec<T>>>);

    impl<T: Clone> Turns<T> {
        fn of(answers: &[T]) -> Self {
            Self(Rc::new(RefCell::new(answers.to_vec())))
        }
        fn next(&self) -> T {
            let mut answers = self.0.borrow_mut();
            if answers.len() > 1 {
                answers.remove(0)
            } else {
                answers[0].clone()
            }
        }
    }

    fn chat() -> Option<FrontWindow> {
        Some(FrontWindow::named("chat"))
    }

    fn mail() -> Option<FrontWindow> {
        Some(FrontWindow::named("mail"))
    }

    /// The browser, its window `focused` with the keyboard focus (`None`:
    /// the browser didn't answer).
    fn browser(focused: Option<&str>) -> Option<FrontWindow> {
        Some(FrontWindow {
            front: "browser".into(),
            focused: focused.map(FocusedWindow::named),
        })
    }

    /// The system, answering as a test sets it up, writing each call down.
    #[derive(Clone)]
    struct Script {
        calls: Rc<RefCell<Vec<Call>>>,
        /// `modifiers_held` says yes this many times.
        held: Rc<RefCell<usize>>,
        reaches: Turns<Reach>,
        windows: Turns<Option<FrontWindow>>,
        no_mark: bool,
        press_fails: bool,
        take_off_fails: bool,
        /// Whether a shortcut is on the key, to be taken off.
        in_the_way: bool,
    }

    impl Default for Script {
        fn default() -> Self {
            Self {
                calls: Rc::default(),
                held: Rc::default(),
                reaches: Turns::of(&[Reach::Taken]),
                windows: Turns::of(&[chat()]),
                no_mark: false,
                press_fails: false,
                take_off_fails: false,
                in_the_way: true,
            }
        }
    }

    impl Script {
        fn calls(&self) -> Vec<Call> {
            self.calls.borrow().clone()
        }
        fn note(&self, call: Call) {
            self.calls.borrow_mut().push(call);
        }
        fn held_for(self, times: usize) -> Self {
            *self.held.borrow_mut() = times;
            self
        }
        fn windows(mut self, windows: &[Option<FrontWindow>]) -> Self {
            self.windows = Turns::of(windows);
            self
        }
        fn reaches(mut self, reaches: &[Reach]) -> Self {
            self.reaches = Turns::of(reaches);
            self
        }
    }

    impl KeySender for Script {
        fn reach(&mut self) -> Reach {
            self.note(AskReach);
            self.reaches.next()
        }
        fn front_window(&mut self) -> Option<FrontWindow> {
            self.note(Window);
            self.windows.next()
        }
        fn can_mark(&mut self) -> bool {
            !self.no_mark
        }
        fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String> {
            self.note(Press(key, marked));
            if self.press_fails {
                Err("refused".into())
            } else {
                Ok(())
            }
        }
        fn modifiers_held(&mut self) -> bool {
            self.note(Modifiers);
            let mut held = self.held.borrow_mut();
            let now = *held > 0;
            *held = held.saturating_sub(1);
            now
        }
        fn pause(&mut self, time: Duration) {
            self.note(Pause(time));
        }
    }

    /// The step aside of the same script.
    struct Aside(Script);

    impl StepAside for Aside {
        fn take_off(&mut self, key: AppendKey) -> Result<bool, String> {
            self.0.note(TakeOff(key));
            if self.0.take_off_fails {
                Err("busy".into())
            } else {
                Ok(self.0.in_the_way)
            }
        }
        fn put_back(&mut self) {
            self.0.note(PutBack);
        }
    }

    const PACE: Pace = Pace::WORKER;

    fn send_with(
        script: &Script,
        own: &OwnKeys,
        keys: &[AppendKey],
        reach: Reach,
    ) -> Result<(), Unsent> {
        let mut sender = script.clone().reaches(&[reach]);
        let mut aside = Aside(script.clone());
        // The window when the text went in, asked of the same system.
        let window = sender.front_window();
        own.send(keys, window, &mut sender, &mut aside, PACE)
    }

    #[test]
    fn a_taken_key_has_its_shortcuts_step_aside_for_the_moment_of_the_key() {
        let script = Script::default();
        let own = OwnKeys::new();
        assert_eq!(
            send_with(&script, &own, &[AppendKey::Enter], Reach::Taken),
            Ok(())
        );
        assert_eq!(
            script.calls(),
            vec![
                Window,
                Modifiers,
                AskReach,
                TakeOff(AppendKey::Enter),
                Window,
                Press(AppendKey::Enter, true),
                Pause(PACE.settle),
                PutBack,
            ]
        );
    }

    #[test]
    fn each_taken_key_has_a_moment_of_its_own() {
        let script = Script::default();
        let own = OwnKeys::new();
        send_with(
            &script,
            &own,
            &[AppendKey::Tab, AppendKey::Enter],
            Reach::Taken,
        )
        .unwrap();
        assert_eq!(
            script.calls(),
            vec![
                Window,
                Modifiers,
                AskReach,
                TakeOff(AppendKey::Tab),
                Window,
                Press(AppendKey::Tab, true),
                Pause(PACE.settle),
                PutBack,
                Pause(PACE.gap),
                Modifiers,
                AskReach,
                TakeOff(AppendKey::Enter),
                Window,
                Press(AppendKey::Enter, true),
                Pause(PACE.settle),
                PutBack,
            ],
            "the gap lies outside the moments"
        );
    }

    #[test]
    fn the_shortcuts_come_back_after_a_failed_press() {
        let script = Script {
            press_fails: true,
            ..Script::default()
        };
        let own = OwnKeys::new();
        assert_eq!(
            send_with(
                &script,
                &own,
                &[AppendKey::Enter, AppendKey::Tab],
                Reach::Taken
            ),
            Err(Unsent {
                keys: vec![AppendKey::Enter, AppendKey::Tab],
                why: Why::Failed("refused".into()),
            })
        );
        assert_eq!(
            script.calls(),
            vec![
                Window,
                Modifiers,
                AskReach,
                TakeOff(AppendKey::Enter),
                Window,
                Press(AppendKey::Enter, true),
                Pause(PACE.settle),
                PutBack,
            ],
            "and nothing after it goes out"
        );
    }

    #[test]
    fn a_key_whose_shortcuts_cant_step_aside_is_not_sent_at_all() {
        let script = Script {
            take_off_fails: true,
            ..Script::default()
        };
        let own = OwnKeys::new();
        assert_eq!(
            send_with(&script, &own, &[AppendKey::Enter], Reach::Taken),
            Err(Unsent {
                keys: vec![AppendKey::Enter],
                why: Why::ShortcutsStay("busy".into()),
            })
        );
        assert_eq!(
            script.calls(),
            vec![
                Window,
                Modifiers,
                AskReach,
                TakeOff(AppendKey::Enter),
                PutBack
            ],
            "what was taken off before the error comes back; no key"
        );
        assert!(
            !own.is_own("enter", DOWN, Instant::now()),
            "nothing waits for a key that didn't go out"
        );
    }

    #[test]
    fn the_shortcuts_come_back_after_a_panic_too() {
        struct Panics;
        impl KeySender for Panics {
            fn reach(&mut self) -> Reach {
                Reach::Taken
            }
            fn front_window(&mut self) -> Option<FrontWindow> {
                chat()
            }
            fn can_mark(&mut self) -> bool {
                false
            }
            fn press(&mut self, _: AppendKey, _: bool) -> Result<(), String> {
                panic!("the platform panicked");
            }
            fn modifiers_held(&mut self) -> bool {
                false
            }
            fn pause(&mut self, _: Duration) {}
        }
        let script = Script::default();
        let own = OwnKeys::new();
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut sender = Panics;
            let mut aside = Aside(script.clone());
            own.send(
                &[AppendKey::Enter],
                sender.front_window(),
                &mut sender,
                &mut aside,
                PACE,
            )
        }));
        assert!(caught.is_err());
        assert_eq!(script.calls(), vec![TakeOff(AppendKey::Enter), PutBack]);
    }

    #[test]
    fn a_marked_key_goes_out_marked_and_nothing_steps_aside() {
        let script = Script::default();
        let own = OwnKeys::new();
        send_with(&script, &own, &[AppendKey::Enter], Reach::Marked).unwrap();
        assert_eq!(
            script.calls(),
            vec![Window, Modifiers, AskReach, Press(AppendKey::Enter, true)]
        );
        assert!(
            !own.is_own("enter", DOWN, Instant::now()),
            "the person's Enter right after is the person's"
        );
    }

    #[test]
    fn a_key_that_cant_carry_the_mark_never_goes_out_plainly_past_the_shortcuts() {
        let script = Script {
            no_mark: true,
            ..Script::default()
        };
        let own = OwnKeys::new();
        send_with(&script, &own, &[AppendKey::Enter], Reach::Marked).unwrap();
        assert_eq!(
            script.calls(),
            vec![
                Window,
                Modifiers,
                AskReach,
                TakeOff(AppendKey::Enter),
                Window,
                Press(AppendKey::Enter, false),
                Pause(PACE.settle),
                PutBack,
            ],
            "its shortcuts step aside, as for Tauri's"
        );
        assert!(
            own.is_own("enter", DOWN, Instant::now()),
            "and the ledger knows it, in case it still comes back"
        );
    }

    #[test]
    fn an_unheard_key_goes_out_plainly_and_nothing_waits_for_it() {
        let script = Script::default();
        let own = OwnKeys::new();
        send_with(&script, &own, &[AppendKey::Enter], Reach::Unheard).unwrap();
        assert_eq!(
            script.calls(),
            vec![Window, Modifiers, AskReach, Press(AppendKey::Enter, false)]
        );
        assert!(!own.is_own("enter", DOWN, Instant::now()));
    }

    #[test]
    fn a_key_waits_for_the_modifiers_to_go_up() {
        for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
            let script = Script::default().held_for(2);
            let own = OwnKeys::new();
            send_with(&script, &own, &[AppendKey::Enter], reach).unwrap();
            let calls = script.calls();
            assert_eq!(
                calls[..7],
                [
                    Window,
                    Modifiers,
                    Pause(MODIFIER_POLL),
                    Modifiers,
                    Pause(MODIFIER_POLL),
                    Modifiers,
                    AskReach,
                ],
                "{reach:?}: the window before the wait, the way after it"
            );
            assert!(
                matches!(calls[7], TakeOff(_) | Window),
                "{reach:?}: then the key"
            );
        }
    }

    #[test]
    fn a_modifier_still_held_keeps_the_key_and_those_after_it_from_going_out() {
        for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
            let script = Script::default().held_for(usize::MAX);
            let own = OwnKeys::new();
            assert_eq!(
                send_with(&script, &own, &[AppendKey::Enter, AppendKey::Tab], reach),
                Err(Unsent {
                    keys: vec![AppendKey::Enter, AppendKey::Tab],
                    why: Why::ModifiersHeld
                }),
                "{reach:?}"
            );
            let calls = script.calls();
            let polls = (PACE.modifiers_wait.as_millis() / MODIFIER_POLL.as_millis()) as usize;
            assert_eq!(
                calls
                    .iter()
                    .filter(|call| **call == Pause(MODIFIER_POLL))
                    .count(),
                polls,
                "{reach:?}: it waited modifiers_wait"
            );
            assert!(
                calls
                    .iter()
                    .all(|call| matches!(call, Window | Modifiers | Pause(_))),
                "{reach:?}: nothing taken off, nothing pressed: {calls:?}"
            );
        }
    }

    #[test]
    fn on_the_main_thread_a_held_modifier_keeps_the_key_at_once() {
        let script = Script::default().held_for(1).reaches(&[Reach::Marked]);
        let own = OwnKeys::new();
        let mut sender = script.clone();
        let mut aside = CannotStepAside("on the main thread");
        assert_eq!(
            own.send(
                &[AppendKey::Enter],
                sender.front_window(),
                &mut sender,
                &mut aside,
                Pace::MAIN_THREAD
            ),
            Err(Unsent {
                keys: vec![AppendKey::Enter],
                why: Why::ModifiersHeld
            })
        );
        assert_eq!(script.calls(), vec![Window, Modifiers]);
    }

    #[test]
    fn where_nothing_can_step_aside_no_key_goes_out() {
        let script = Script::default();
        let own = OwnKeys::new();
        let mut sender = script.clone();
        let mut aside = CannotStepAside("on the main thread");
        assert_eq!(
            own.send(
                &[AppendKey::Tab, AppendKey::Enter],
                sender.front_window(),
                &mut sender,
                &mut aside,
                PACE
            ),
            Err(Unsent {
                keys: vec![AppendKey::Tab, AppendKey::Enter],
                why: Why::ShortcutsStay("on the main thread".into())
            })
        );
        assert_eq!(script.calls(), vec![Window, Modifiers, AskReach]);
    }

    // The window: the key goes only where the text went.

    #[test]
    fn a_key_goes_out_only_into_the_window_the_text_went_into() {
        for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
            // The person switches windows (⌘Tab) while holding the
            // modifier the key waits for.
            let script = Script::default().held_for(1).windows(&[chat(), mail()]);
            let own = OwnKeys::new();
            assert_eq!(
                send_with(&script, &own, &[AppendKey::Enter, AppendKey::Tab], reach),
                Err(Unsent {
                    keys: vec![AppendKey::Enter, AppendKey::Tab],
                    why: Why::WindowChanged
                }),
                "{reach:?}"
            );
            let calls = script.calls();
            assert!(
                !calls.iter().any(|call| matches!(call, Press(..))),
                "{reach:?}: nothing pressed: {calls:?}"
            );
            assert_eq!(
                calls
                    .iter()
                    .filter(|call| **call == TakeOff(AppendKey::Enter))
                    .count(),
                calls.iter().filter(|call| **call == PutBack).count(),
                "{reach:?}: whatever stepped aside came back"
            );
            assert!(
                !own.is_own("enter", DOWN, Instant::now()),
                "{reach:?}: nothing waits for a key that didn't go out"
            );
        }
    }

    #[test]
    fn a_window_switch_between_two_keys_keeps_the_second() {
        // Chat at the start and for Tab, mail for Enter; a modifier held
        // before Tab, so each key looks at the window.
        let script = Script::default()
            .held_for(1)
            .windows(&[chat(), chat(), mail()]);
        let own = OwnKeys::new();
        assert_eq!(
            send_with(
                &script,
                &own,
                &[AppendKey::Tab, AppendKey::Enter],
                Reach::Unheard
            ),
            Err(Unsent {
                keys: vec![AppendKey::Enter],
                why: Why::WindowChanged
            })
        );
        assert_eq!(
            script
                .calls()
                .iter()
                .filter(|call| matches!(call, Press(..)))
                .count(),
            1,
            "Tab went out"
        );
    }

    #[test]
    fn a_window_no_longer_known_is_another_window() {
        let script = Script::default().held_for(1).windows(&[chat(), None]);
        let own = OwnKeys::new();
        assert_eq!(
            send_with(&script, &own, &[AppendKey::Enter], Reach::Marked),
            Err(Unsent {
                keys: vec![AppendKey::Enter],
                why: Why::WindowChanged
            })
        );
    }

    #[test]
    fn where_the_system_doesnt_say_the_window_a_key_goes_out_if_nothing_waited() {
        for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
            let script = Script {
                in_the_way: false,
                ..Script::default()
            }
            .windows(&[None]);
            let own = OwnKeys::new();
            assert_eq!(
                send_with(&script, &own, &[AppendKey::Tab, AppendKey::Enter], reach),
                Ok(()),
                "{reach:?}"
            );
            assert_eq!(
                script
                    .calls()
                    .iter()
                    .filter(|call| matches!(call, Press(..)))
                    .count(),
                2,
                "{reach:?}"
            );
        }
    }

    #[test]
    fn where_the_system_doesnt_say_the_window_a_key_that_waited_isnt_sent() {
        for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
            let script = Script::default().windows(&[None]).held_for(1);
            let own = OwnKeys::new();
            assert_eq!(
                send_with(&script, &own, &[AppendKey::Enter], reach),
                Err(Unsent {
                    keys: vec![AppendKey::Enter],
                    why: Why::WindowUnknown
                }),
                "{reach:?}"
            );
            assert!(
                !script.calls().iter().any(|call| matches!(call, Press(..))),
                "{reach:?}"
            );
        }
    }

    #[test]
    fn a_later_key_that_waited_isnt_sent_where_the_window_is_unknown() {
        // The modifier comes down between Tab and Enter.
        let script = Script::default().windows(&[None]);
        let own = OwnKeys::new();
        let sender = script.clone().reaches(&[Reach::Unheard]);
        struct HeldLater(Script, usize);
        impl KeySender for HeldLater {
            fn reach(&mut self) -> Reach {
                self.0.reach()
            }
            fn front_window(&mut self) -> Option<FrontWindow> {
                self.0.front_window()
            }
            fn can_mark(&mut self) -> bool {
                self.0.can_mark()
            }
            fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String> {
                self.0.press(key, marked)
            }
            fn modifiers_held(&mut self) -> bool {
                self.1 += 1;
                self.0.note(Modifiers);
                self.1 == 2
            }
            fn pause(&mut self, time: Duration) {
                self.0.pause(time)
            }
        }
        let mut held_later = HeldLater(sender, 0);
        let mut aside = Aside(script.clone());
        assert_eq!(
            own.send(
                &[AppendKey::Tab, AppendKey::Enter],
                held_later.front_window(),
                &mut held_later,
                &mut aside,
                PACE
            ),
            Err(Unsent {
                keys: vec![AppendKey::Enter],
                why: Why::WindowUnknown
            })
        );
    }

    // The way: decided for each key once its wait is over.

    #[test]
    fn the_way_is_decided_after_the_wait_for_the_modifiers() {
        // Carbon's hot keys still held when the keys were handed over, let
        // go of while the person held Shift: the key goes out marked.
        let script = Script::default().held_for(1);
        let own = OwnKeys::new();
        let mut sender = script.clone().reaches(&[Reach::Marked]);
        let mut aside = Aside(script.clone());
        own.send(
            &[AppendKey::Enter],
            sender.front_window(),
            &mut sender,
            &mut aside,
            PACE,
        )
        .unwrap();
        let calls = script.calls();
        let asked = calls.iter().position(|call| *call == AskReach).unwrap();
        let last_wait = calls.iter().rposition(|call| *call == Modifiers).unwrap();
        assert!(last_wait < asked, "asked after the wait: {calls:?}");
        assert_eq!(calls.last(), Some(&Press(AppendKey::Enter, true)));
    }

    #[test]
    fn each_key_takes_the_way_of_its_own_moment() {
        // The Carbon hot keys come (Secure Input on) between Tab and Enter.
        let script = Script::default().reaches(&[Reach::Marked, Reach::Taken]);
        let own = OwnKeys::new();
        let mut sender = script.clone();
        let mut aside = Aside(script.clone());
        own.send(
            &[AppendKey::Tab, AppendKey::Enter],
            sender.front_window(),
            &mut sender,
            &mut aside,
            PACE,
        )
        .unwrap();
        let calls = script.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|call| matches!(call, TakeOff(_)))
                .collect::<Vec<_>>(),
            vec![&TakeOff(AppendKey::Enter)],
            "only Enter's shortcuts stepped aside: {calls:?}"
        );
        assert!(own.is_own("enter", DOWN, Instant::now()));
        assert!(!own.is_own("tab", DOWN, Instant::now()));
    }

    #[test]
    fn a_taken_key_that_comes_back_all_the_same_is_said_to_be_taken() {
        let own = OwnKeys::new();
        let script = Script::default();
        send_with(&script, &own, &[AppendKey::Enter], Reach::Taken).unwrap();
        let now = Instant::now();
        assert_eq!(
            own.heard("enter", DOWN, now),
            Heard::OwnTaken(AppendKey::Enter)
        );
        assert_eq!(own.heard("enter", UP, now), Heard::Own);
        assert_eq!(own.heard("enter", DOWN, now), Heard::Persons, "once");
    }

    #[test]
    fn the_persons_press_after_return_within_is_the_persons() {
        let own = OwnKeys::new();
        let script = Script::default();
        send_with(&script, &own, &[AppendKey::Enter], Reach::Taken).unwrap();
        let later = Instant::now() + RETURN_WITHIN + ms(1);
        assert_eq!(own.heard("enter", DOWN, later), Heard::Persons);
    }

    // The window is the one the text went into, handed over as a value.

    #[test]
    fn the_window_is_the_one_the_text_went_into_not_the_one_when_the_keys_go() {
        // The person switched to the mail between the paste and the keys,
        // holding the modifier the key waited for.
        for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
            let script = Script::default().held_for(1).windows(&[mail()]);
            let own = OwnKeys::new();
            let mut sender = script.clone().reaches(&[reach]);
            let mut aside = Aside(script.clone());
            assert_eq!(
                own.send(&[AppendKey::Enter], chat(), &mut sender, &mut aside, PACE),
                Err(Unsent {
                    keys: vec![AppendKey::Enter],
                    why: Why::WindowChanged
                }),
                "{reach:?}"
            );
            assert!(
                !script.calls().iter().any(|call| matches!(call, Press(..))),
                "{reach:?}: {:?}",
                script.calls()
            );
        }
    }

    #[test]
    fn a_window_unknown_when_the_text_went_in_lets_no_key_out_after_a_wait() {
        let script = Script::default().held_for(1).reaches(&[Reach::Marked]);
        let own = OwnKeys::new();
        let mut sender = script.clone();
        let mut aside = Aside(script.clone());
        assert_eq!(
            own.send(&[AppendKey::Enter], None, &mut sender, &mut aside, PACE),
            Err(Unsent {
                keys: vec![AppendKey::Enter],
                why: Why::WindowUnknown
            })
        );
    }

    #[test]
    fn after_a_wait_the_same_window_as_when_the_text_went_in_gets_the_key() {
        let script = Script::default().held_for(1).reaches(&[Reach::Marked]);
        let own = OwnKeys::new();
        let mut sender = script.clone();
        let mut aside = Aside(script.clone());
        assert_eq!(
            own.send(&[AppendKey::Enter], chat(), &mut sender, &mut aside, PACE),
            Ok(())
        );
        assert_eq!(
            script.calls(),
            vec![
                Modifiers,
                Pause(MODIFIER_POLL),
                Modifiers,
                AskReach,
                Window,
                Press(AppendKey::Enter, true)
            ],
            "the window isn't asked before the keys, only after the wait"
        );
    }

    // Where nothing was waited for, a key goes out as it did before
    // DanyWhere compared windows; after a wait, the window with the
    // keyboard focus decides.

    #[test]
    fn where_nothing_was_waited_for_a_key_goes_out_without_a_look_at_the_window() {
        // Chrome's address bar: the paste opened the list of suggestions, a
        // window of its own in front, and the window list says another
        // window. Nothing waited: no modifier held, no shortcut on the key.
        for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
            let script = Script {
                in_the_way: false,
                ..Script::default()
            }
            .windows(&[mail()]);
            let own = OwnKeys::new();
            let mut sender = script.clone().reaches(&[reach]);
            let mut aside = Aside(script.clone());
            assert_eq!(
                own.send(
                    &[AppendKey::Tab, AppendKey::Enter],
                    chat(),
                    &mut sender,
                    &mut aside,
                    PACE
                ),
                Ok(()),
                "{reach:?}"
            );
            let calls = script.calls();
            assert!(
                !calls.contains(&Window),
                "{reach:?}: the window isn't asked: {calls:?}"
            );
            assert_eq!(
                calls
                    .iter()
                    .filter(|call| matches!(call, Press(..)))
                    .count(),
                2,
                "{reach:?}: {calls:?}"
            );
        }
    }

    #[test]
    fn a_shortcut_in_the_keys_way_counts_as_a_wait() {
        let script = Script::default().windows(&[mail()]);
        let own = OwnKeys::new();
        let mut sender = script.clone().reaches(&[Reach::Taken]);
        let mut aside = Aside(script.clone());
        assert_eq!(
            own.send(&[AppendKey::Enter], chat(), &mut sender, &mut aside, PACE),
            Err(Unsent {
                keys: vec![AppendKey::Enter],
                why: Why::WindowChanged
            })
        );
        assert_eq!(
            script.calls(),
            vec![
                Modifiers,
                AskReach,
                TakeOff(AppendKey::Enter),
                Window,
                PutBack
            ],
            "the window is asked once the shortcut is off"
        );
    }

    #[test]
    fn after_a_wait_a_list_of_suggestions_leaves_the_focused_window_and_the_key_goes() {
        // The list, a tooltip or a palette doesn't take the keyboard focus.
        for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
            let script = Script::default()
                .held_for(1)
                .windows(&[browser(Some("search"))]);
            let own = OwnKeys::new();
            let mut sender = script.clone().reaches(&[reach]);
            let mut aside = Aside(script.clone());
            assert_eq!(
                own.send(
                    &[AppendKey::Enter],
                    browser(Some("search")),
                    &mut sender,
                    &mut aside,
                    PACE
                ),
                Ok(()),
                "{reach:?}"
            );
        }
    }

    #[test]
    fn after_a_wait_another_window_of_the_same_application_keeps_the_key() {
        // ⌘` to the browser's other window while a modifier was held.
        for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
            let script = Script::default()
                .held_for(1)
                .windows(&[browser(Some("other"))]);
            let own = OwnKeys::new();
            let mut sender = script.clone().reaches(&[reach]);
            let mut aside = Aside(script.clone());
            assert_eq!(
                own.send(
                    &[AppendKey::Enter],
                    browser(Some("search")),
                    &mut sender,
                    &mut aside,
                    PACE
                ),
                Err(Unsent {
                    keys: vec![AppendKey::Enter],
                    why: Why::WindowChanged
                }),
                "{reach:?}"
            );
            assert!(
                !script.calls().iter().any(|call| matches!(call, Press(..))),
                "{reach:?}"
            );
        }
    }

    #[test]
    fn after_a_wait_an_application_that_doesnt_answer_is_compared_by_its_process() {
        let cases = [
            (browser(Some("search")), browser(None), Ok(())),
            (browser(None), browser(Some("search")), Ok(())),
            (browser(None), browser(None), Ok(())),
            (
                browser(None),
                mail(),
                Err(Unsent {
                    keys: vec![AppendKey::Enter],
                    why: Why::WindowChanged,
                }),
            ),
        ];
        for (then, now, sent) in cases {
            let script = Script::default()
                .held_for(1)
                .windows(std::slice::from_ref(&now))
                .reaches(&[Reach::Marked]);
            let own = OwnKeys::new();
            let mut sender = script.clone();
            let mut aside = Aside(script.clone());
            assert_eq!(
                own.send(
                    &[AppendKey::Enter],
                    then.clone(),
                    &mut sender,
                    &mut aside,
                    PACE
                ),
                sent,
                "{then:?} then, {now:?} now"
            );
        }
    }

    #[test]
    fn the_same_place_is_the_same_front_and_the_same_focused_window_where_known() {
        let place = |front: &str, focused: Option<&str>| FrontWindow {
            front: front.into(),
            focused: focused.map(FocusedWindow::named),
        };
        let table = [
            (place("a", Some("1")), place("a", Some("1")), true),
            (place("a", Some("1")), place("a", Some("2")), false),
            (place("a", Some("1")), place("b", Some("1")), false),
            (place("a", Some("1")), place("a", None), true),
            (place("a", None), place("a", Some("1")), true),
            (place("a", None), place("a", None), true),
            (place("a", None), place("b", None), false),
        ];
        for (then, now, same) in table {
            assert_eq!(then.still(&now), same, "{then:?} then, {now:?} now");
        }
    }

    #[test]
    fn a_focused_window_of_another_kind_is_another_window() {
        struct Other;
        impl SameWindow for Other {
            fn same_as(&self, _: &dyn SameWindow) -> bool {
                true
            }
            fn as_any(&self) -> &dyn std::any::Any {
                self
            }
        }
        assert!(!FocusedWindow::named("1").same_as(&FocusedWindow::new(Other)));
    }

    // The notice of a key that wasn't sent, while a recording has the
    // overlay.

    #[test]
    fn a_notice_raised_while_a_recording_runs_is_owed_to_the_overlay() {
        let own = OwnKeys::new();
        assert_eq!(own.not_sent(true), Tell::WithoutOverlay);
        assert!(!own.overlay_free(true), "not while a recording has it");
        assert!(own.overlay_free(false), "once the overlay is free");
        assert!(!own.overlay_free(false), "once");
    }

    #[test]
    fn a_notice_raised_without_a_recording_takes_the_overlay_at_once() {
        let own = OwnKeys::new();
        assert_eq!(own.not_sent(false), Tell::OnOverlay);
        assert!(!own.overlay_free(false), "nothing owed");
    }

    #[test]
    fn keys_that_go_out_later_leave_a_notice_never_shown_owed() {
        // Dictation 1's Enter isn't sent while dictation 2 records; dictation
        // 2's Enter goes out before the overlay is free.
        let own = OwnKeys::new();
        own.not_sent(true);
        assert!(!own.went_out(), "the notice stays");
        assert!(
            own.overlay_free(false),
            "and shows once the overlay is free"
        );
        assert!(own.went_out(), "keys after that end it");
    }

    fn key_notice(app: &crate::fake_app::FakeApp) -> bool {
        notices::active(&app.notices)
            .iter()
            .any(|notice| notice.source == NoticeSource::Keys)
    }

    #[test]
    fn keys_that_go_out_leave_the_notice_still_owed_to_the_overlay() {
        use crate::notices::{Notice, NoticeCode};
        let app = crate::fake_app::FakeApp::default();
        let own = OwnKeys::new();
        notices::raise_without_overlay(
            &app,
            Notice::new(NoticeCode::KeyNotSent, NoticeSource::Keys),
        );
        own.not_sent(true);
        own.keys_went_out(&app);
        assert!(key_notice(&app), "never shown: it stays");
        assert!(own.overlay_free(false));
        own.keys_went_out(&app);
        assert!(!key_notice(&app), "shown: keys that go out end it");
    }

    #[test]
    fn keys_that_go_out_end_a_notice_already_shown() {
        let own = OwnKeys::new();
        own.not_sent(false);
        assert!(own.went_out());
        assert!(own.went_out(), "and with nothing raised");
    }

    #[test]
    fn each_backend_has_its_reach_on_each_system() {
        use KeyPlatform::{Linux, Macos, Windows};
        use KeyboardImplementation::{HandyKeys, None as NoShortcuts, Tauri};
        let table = [
            (HandyKeys, Macos, Reach::Marked),
            (HandyKeys, Windows, Reach::Marked),
            (HandyKeys, Linux, Reach::Unheard),
            (Tauri, Macos, Reach::Taken),
            (Tauri, Windows, Reach::Taken),
            (Tauri, Linux, Reach::Taken),
            (NoShortcuts, Macos, Reach::Unheard),
            (NoShortcuts, Windows, Reach::Unheard),
            (NoShortcuts, Linux, Reach::Unheard),
        ];
        for (implementation, platform, reach) in table {
            assert_eq!(
                Reach::of(implementation, platform),
                reach,
                "{implementation:?} on {platform:?}"
            );
        }
    }

    #[test]
    fn while_carbon_hot_keys_may_hold_the_shortcuts_a_marked_key_is_taken() {
        assert_eq!(Reach::Marked.with_carbon_hot_keys(true), Reach::Taken);
        assert_eq!(Reach::Marked.with_carbon_hot_keys(false), Reach::Marked);
        for reach in [Reach::Unheard, Reach::Taken] {
            assert_eq!(reach.with_carbon_hot_keys(true), reach);
            assert_eq!(reach.with_carbon_hot_keys(false), reach);
        }
    }

    #[test]
    fn heard_by_follows_the_shortcuts_rule() {
        assert!(heard_by("enter", AppendKey::Enter));
        assert!(heard_by("Enter", AppendKey::Enter));
        assert!(!heard_by("shift+enter", AppendKey::Enter));
        assert!(heard_by("shift+enter", AppendKey::ShiftEnter));
        assert!(!heard_by("ctrl+space", AppendKey::Enter));
        assert!(!heard_by("", AppendKey::Enter));
    }
}
