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
//!   devices, and a key Enigo, wtype or xdotool sends goes to the display
//!   server, never through them; no shortcut hears it. The same without
//!   built-in shortcuts. On Linux a key leaves by the paste keys' ways
//!   ([`KeyWay`], the first that takes it), and dotool and ydotool send
//!   through a uinput device, which handy-keys reads like any keyboard:
//!   where one of them is among the ways, the key takes the way of
//!   [`Reach::Taken`] ([`Reach::of_ways`]);
//! - Tauri's global-shortcut plugin ([`Reach::Taken`]): the system hands
//!   every press of a registered combination to DanyWhere
//!   (`RegisterHotKey`, Carbon's hot keys, X11's grab), and no mark changes
//!   that. So the shortcuts on that very key step aside for the moment of
//!   the key ([`StepAside`]): taken off, the key pressed, [`Pace::settle`]
//!   waited, and put back as they are to be then, after an error too. A
//!   press of the person's in that moment goes to the application. Where
//!   they can't be taken off, the key isn't sent at all; where nothing can
//!   be taken off (the main thread, [`StayPut`]), a key no shortcut lies on
//!   goes out all the same.
//!
//! Every key waits first until no modifier key is held
//! ([`Pace::modifiers_wait`]), so an Enter doesn't arrive as Shift+Enter; one
//! still held then keeps it from going out. Not where each of the key's
//! events carries the modifiers it is sent with and no others
//! ([`KeySender::held_modifiers_join`]: macOS, where Enigo sets every
//! event's flags), so that a modifier the person holds for the next
//! dictation keeps nothing there. On Windows and X11 a held modifier joins
//! the key, and letting it go and pressing it again around the key isn't
//! safe: a real release in that moment would be lost, and the press put
//! back would leave the modifier down although the person let go. The way
//! a key takes is decided after that wait, for each key
//! ([`KeySender::reach`]): the shortcuts may have changed meanwhile. Where
//! no modifier key was waited for, the key goes out at once without a look
//! at the window, as it did before DanyWhere compared windows: the person
//! had no time to switch, and the paste may itself have opened a window in
//! front, such as a list of suggestions. Taking a shortcut off for the key
//! ([`StepAside::take_off`]) takes a few milliseconds and counts as no
//! wait. A pause of the text's way counts as a wait ([`Place::paused`]):
//! the receipt-sequenced paste's wait for the application to read the text
//! and for its reads to go quiet, the keys "Forward Typed Keys" pastes
//! after the text, the input method's wait for its answer. After a wait the
//! key goes out only where the text went in ([`FrontWindow::still`]): the
//! caller takes the place before the text goes in, right before its paste,
//! typing, script or insertion, and hands it over ([`Place`]), and it must
//! be the same right before the key ([`KeySender::front_window`]): the same
//! application or window in front, and, where the system says, the same
//! window with the keyboard focus; where the system doesn't say which window
//! is in front (Wayland), the key isn't sent after a wait. A key that isn't
//! sent ([`Unsent`]) is never sent later, and the ones after it in the same
//! "Append" value aren't sent either: the caller tells the person, as a
//! failed paste where the paste's own keys couldn't be sent
//! ([`Why::PasteFailed`]), since the text isn't in either.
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
//! is a held-down report in between.
//!
//! A key's modifiers go out with it, and where the shortcuts hear the way
//! they take (dotool and ydotool under handy-keys on Linux, X11's grab), a
//! shortcut on them hears them as the person's: the Ctrl of a Ctrl+Enter
//! would start a recording on Ctrl alone, and its release end a hold the
//! person began for the next dictation. So while a key is out
//! ([`OwnKeys::sending`]), or the paste's keys ([`OwnKeys::modifiers_going`]),
//! until [`RETURN_WITHIN`] after it, a press of a shortcut that needs one of
//! its modifiers and the release of any shortcut with a modifier are
//! DanyWhere's ([`OwnKeys::heard`]); the shortcut on the key itself follows
//! the ledger as above.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::append_text::{AppendKey, KeyPlatform};
use crate::key_combo::{Hotkey, Key, Modifiers};
use crate::notices::{self, NoticeSource, NoticeStoreHost};
use crate::settings::KeyboardImplementation;

mod send;
mod way;
mod window;

pub use send::{
    CannotStepAside, KeySender, Pace, ShortcutsOnKey, StayPut, StepAside, Unsent, Why,
    MODIFIER_POLL,
};
pub use way::KeyWay;
pub use window::{FocusedWindow, FrontWindow, Place, SameWindow};

/// How long after the shortcuts came back a key DanyWhere sent may still
/// come back as a shortcut's press. The key went out before they came
/// back and [`Pace::settle`] was waited for it, so only a computer far
/// behind hands it on later; a press of the person's in this time counts
/// as DanyWhere's.
pub const RETURN_WITHIN: Duration = Duration::from_millis(100);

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
    /// The modifiers of the keys on their way out, the paste's too, until
    /// [`RETURN_WITHIN`] after they went out (see [`OwnKeys::heard`]).
    modifiers_out: Vec<ModifiersOut>,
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

/// Modifiers DanyWhere presses and releases with a key of its own or the
/// paste's keys.
struct ModifiersOut {
    id: u64,
    modifiers: Modifiers,
    /// The key they go with; `None` for the paste's.
    key: Option<AppendKey>,
    /// When the key was out; `None` while it is still being sent.
    went_out: Option<Instant>,
}

impl Ledger {
    /// Forgets the keys that can't come back anymore at `at`.
    fn forget_before(&mut self, at: Instant) {
        let gone = |since: Instant| at.saturating_duration_since(since) > RETURN_WITHIN;
        self.waiting
            .retain(|waiting| !waiting.went_out.is_some_and(gone));
        self.modifiers_out
            .retain(|out| !out.went_out.is_some_and(gone));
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

impl OwnKeys {
    pub fn new() -> Self {
        Self::default()
    }

    fn ledger(&self) -> std::sync::MutexGuard<'_, Ledger> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// DanyWhere is about to send `key`, which a shortcut may take; its
    /// modifiers count as DanyWhere's while it is out
    /// ([`OwnKeys::modifiers_going`]).
    pub fn sending(&self, key: AppendKey) -> Outgoing {
        let mut ledger = self.ledger();
        ledger.next += 1;
        let id = ledger.next;
        ledger.waiting.push(Waiting {
            id,
            key,
            went_out: None,
        });
        push_modifiers(&mut ledger, id, combination_of(key).modifiers, Some(key));
        Outgoing {
            keys: self.clone(),
            id,
            settled: false,
        }
    }

    /// DanyWhere is about to press and release `modifiers` around a key
    /// that no shortcut is to take, such as the paste's Ctrl+V: a shortcut
    /// that hears them may hear them as the person's where they go through
    /// an input device that the shortcuts' backend reads (dotool and
    /// ydotool under handy-keys on Linux). Until [`RETURN_WITHIN`] after
    /// the returned [`Outgoing`] went out, what they can set off counts as
    /// DanyWhere's ([`OwnKeys::heard`]).
    pub fn modifiers_going(&self, modifiers: Modifiers) -> Outgoing {
        let mut ledger = self.ledger();
        ledger.next += 1;
        let id = ledger.next;
        push_modifiers(&mut ledger, id, modifiers, None);
        Outgoing {
            keys: self.clone(),
            id,
            settled: false,
        }
    }

    /// What `edge` of a shortcut with `combination` (as its backend names
    /// it) at `at` is: the person's, or a key DanyWhere sent itself, which
    /// was taken from the application and is dropped.
    ///
    /// While modifiers of DanyWhere's are out ([`OwnKeys::sending`],
    /// [`OwnKeys::modifiers_going`]), they count as DanyWhere's for every
    /// shortcut but the one on the key itself, which the rest of the
    /// ledger answers: a press or a held-down report of a shortcut that
    /// needs one of them (a start shortcut on Ctrl alone hearing the Ctrl
    /// of a Ctrl+Enter), and the release of any shortcut with a modifier,
    /// since pressing or releasing ours changes what such a shortcut
    /// matches (a hold the person began on Ctrl for the next dictation,
    /// whose Ctrl the backend sees go up with ours). A press of the
    /// person's in that moment counts as DanyWhere's.
    pub fn heard(&self, combination: &str, edge: Edge, at: Instant) -> Heard {
        let Ok(bound) = combination.parse::<Hotkey>() else {
            return Heard::Persons;
        };
        let mut ledger = self.ledger();
        ledger.forget_before(at);
        let ours = ledger
            .modifiers_out
            .iter()
            .fold(Modifiers::empty(), |all, out| all | out.modifiers);
        let on_a_key_out = ledger.modifiers_out.iter().any(|out| {
            out.key
                .is_some_and(|key| heard_as(&bound, &combination_of(key)))
        });
        if !ours.is_empty() && !on_a_key_out {
            let set_off = match edge {
                Edge::Down | Edge::Held => bound.modifiers.intersects(ours),
                Edge::Up => !bound.modifiers.is_empty(),
            };
            if set_off {
                return Heard::Own;
            }
        }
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
        if let Some(out) = ledger
            .modifiers_out
            .iter_mut()
            .find(|out| out.id == self.id)
        {
            out.went_out = Some(at);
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

/// Notes `modifiers` as out under `id`, where there are any.
fn push_modifiers(ledger: &mut Ledger, id: u64, modifiers: Modifiers, key: Option<AppendKey>) {
    if !modifiers.is_empty() {
        ledger.modifiers_out.push(ModifiersOut {
            id,
            modifiers,
            key,
            went_out: None,
        });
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
mod tests;
