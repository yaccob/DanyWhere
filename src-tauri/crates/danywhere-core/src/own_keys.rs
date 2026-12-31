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
//! What goes out waits for a key the person holds, with no limit, and one
//! place says for which ([`StepAside::held`], [`held_down`]). With Tauri's
//! shortcuts under X11 it is any shortcut's: from its press until it is up,
//! the X server hands every key to the program that registered it, so a key
//! of ours, the paste's and a typed text would go nowhere, and nobody would
//! know. A text waits for the modifier keys there, too: the person lets go of
//! Ctrl+Alt+Space one key after the other, and the paste's Shift+Insert would
//! arrive as Ctrl+Alt+Shift+Insert. Elsewhere only a key of ours waits, for
//! that very key: F9 ends a recording, and the workflow presses F9 after the
//! text; its repeats would reach the application once its shortcut stepped
//! aside, and nobody would report its release. Whether a key is down the
//! system is asked, so nothing waits for a release that never comes; where
//! the system can't say, nothing waits. For a key of ours it counts as a wait
//! for the window; a text goes into the window in front then.
//!
//! Which key of the keyboard a combination means is the shortcut library's to
//! say ([`KeysHere`]): Tauri's goes by what a key says on Windows and Linux,
//! so DanyWhere presses the key that says "z" there, and a shortcut hears it
//! where it lies on that very key, by whatever name ([`heard_by`]).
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
//! A key's modifiers go out with it, and where the shortcuts hear them
//! alone ([`Reach::modifiers_heard`]: dotool and ydotool under handy-keys
//! on Linux, which keeps one state of the modifiers for every keyboard), a
//! shortcut on them hears them as the person's: the Ctrl of a Ctrl+Enter
//! would start a recording on Ctrl alone, and its release end a hold the
//! person began for the next dictation. Tauri's shortcuts need a key
//! besides their modifiers and never hear ours alone. So the shortcuts on
//! those modifiers alone step aside for the moment of the key, the paste
//! and a typed text ([`StepAside::take_off_modifiers`],
//! [`with_modifiers_aside`], [`set_off_by_modifiers`]): handy-keys would
//! otherwise also keep the modifier from the application (dotool's Ctrl+V
//! would arrive as "v"). Not one the person holds, nor any where the
//! keyboard can't be read ([`ModifiersAside::takes_off`]): handy-keys
//! would never report its release once it came back. The keyboard is read
//! and the shortcuts taken off on the shortcuts' own thread, whenever that
//! comes to it ([`modifiers_step_aside`]), and a press of the person's that
//! comes between the keyboard's reading and the taking off gets its release
//! from the ledger once the keyboard lets go ([`OwnKeys::stepped_aside`]),
//! also where the taking off came after the caller stopped waiting for it,
//! or broke off after some of the shortcuts. Our modifiers count as ours
//! until handy-keys' thread handed on what it heard until [`RETURN_WITHIN`]
//! after they went out ([`OwnKeys::all_heard_until`]), so a thread that
//! hung reports them as ours however late. And while the way that hears them sends them
//! ([`OwnKeys::key_modifiers_going`], [`OwnKeys::modifiers_going`]: never
//! wtype, xdotool or Enigo, which handy-keys doesn't hear, even where
//! dotool is further down the list), until [`RETURN_WITHIN`] after it, a
//! press of a shortcut that needs one of them is DanyWhere's where the
//! person's keyboard doesn't hold the combination ([`Keyboards`], read at
//! the press), and so is its release; where the keyboard holds it the
//! press is the person's, so an end shortcut pressed while the paste's
//! Ctrl is out ends the recording; where it can't be read, the press is
//! the person's unless our modifiers alone set it off (the paste's Ctrl
//! starts no recording on Ctrl alone). The release of any
//! other shortcut with a modifier goes on at once, at its own time, where
//! the keyboard no longer holds it, and is held back otherwise until the
//! person's keyboard no longer holds it, since handy-keys forgets a
//! shortcut it reported released and reports nothing when the person
//! really lets go ([`OwnKeys::heard_then`], [`held_back`]). A combination
//! counts as held where its own keys are down, whatever else is
//! ([`HeldKeys::hold`]). Where the keyboard can't be read, the hold ends
//! once the keys are out: a hold the person still holds ends early rather
//! than a recording going on that they believe over. The shortcut on the
//! key itself follows the ledger as above.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::append_text::{AppendKey, KeyPlatform};
use crate::key_combo::keys_here::KeysHere;
use crate::key_combo::{Hotkey, Key, Modifiers};
use crate::main_key::MainKeyReleases;
use crate::notices::{self, NoticeCode, NoticeSource, NoticeStoreHost};
use crate::settings::KeyboardImplementation;

mod held_back;
mod send;
mod way;
mod window;

pub use held_back::{HeldKeys, Keyboards, Release};

pub use send::{
    modifiers_step_aside, with_modifiers_aside, CannotStepAside, Going, KeySender, ModifiersAside,
    OnItsWay, Pace, ShortcutsOnKey, StayPut, StepAside, TakenOff, Unsent, WhenOff, Why,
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
    /// What the keys sent last go after.
    after: After,
    /// Since when the restart's looks found that notice not among the
    /// active ones ([`OwnKeys::notice_owed_while`]).
    owed_missing_since: Option<Instant>,
    /// The releases of the person's shortcuts our modifiers hid, until
    /// the person let go ([`held_back`]).
    held_back: Vec<held_back::HeldBack>,
    /// The person's presses not released yet, each combination as its
    /// backend names it with what hands its release on, should its
    /// shortcut step aside before the release comes
    /// ([`OwnKeys::stepped_aside`]).
    persons_down: Vec<(String, Hotkey, Release)>,
    /// The person's keyboards, read for those releases.
    keyboards: Option<Arc<dyn Keyboards>>,
    /// Whether the keyboards were read since they were last let go of:
    /// what the reads keep open may close once nothing waits.
    keyboards_read: bool,
    /// Whether a thread looks after the releases held back.
    watching: bool,
    /// Tests hand on the releases held back themselves.
    by_hand: bool,
    /// Up to when the shortcuts' backend has handed every edge it heard
    /// to the shortcut handler, where it reports them from a queue that a
    /// busy thread works through (handy-keys,
    /// [`OwnKeys::all_heard_until`]); `None` where nothing says so.
    heard_until: Option<Instant>,
}

/// What went in before keys of DanyWhere's, as far as the notice of one that
/// wasn't sent goes ([`OwnKeys::go_after`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum After {
    /// The dictation's text.
    #[default]
    Text,
    /// Nothing in the application in front: a key before the text, during the
    /// recording, or at an end that inserts none.
    Nothing,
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
    /// The keyboard it was pressed on.
    here: KeysHere,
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
        // Our modifiers go only once the backend handed on what it heard
        // until RETURN_WITHIN after them: a thread that reports late
        // reports them as they were sent, whatever the clock says then.
        let heard = self.heard_until.map_or(at, |until| until.min(at));
        let heard_back = |since: Instant| heard.saturating_duration_since(since) > RETURN_WITHIN;
        self.modifiers_out
            .retain(|out| !out.went_out.is_some_and(heard_back));
        // A press dropped for our modifiers is ours until they are all out,
        // however long a tool takes: its release is ours too.
        if self.modifiers_out.is_empty() {
            self.down
                .retain(|(_, since)| at.saturating_duration_since(*since) <= HELD_DOWN_AT_MOST);
        }
    }
}

impl Ledger {
    /// What [`OwnKeys::heard_with`] decides, under the ledger's lock: what
    /// `edge` is, whether a thread has to look after a release held back
    /// now, and whether the edge is a press of the person's that handy-keys
    /// matched again ([`Ledger::press_after_held_back`]), which goes
    /// nowhere but whose release is the person's. Releases due before it
    /// go into `due`.
    fn hear(
        &mut self,
        bound: Hotkey,
        edge: Edge,
        at: Instant,
        release: Option<Release>,
        held: Option<&HeldKeys>,
        due: &mut Vec<Release>,
    ) -> (Heard, bool, bool) {
        self.forget_before(at);
        let ours = self
            .modifiers_out
            .iter()
            .fold(Modifiers::empty(), |all, out| all | out.modifiers);
        let on_a_key_out = self.modifiers_out.iter().any(|out| {
            out.key
                .is_some_and(|key| heard_as(&bound, &combination_of(key), &handy_keys()))
        });
        if !ours.is_empty() && !on_a_key_out {
            match edge {
                // The person's where their keyboard holds the whole
                // combination, and where it can't be read: in doubt a
                // press that may end a recording goes on.
                Edge::Down | Edge::Held
                    if bound.modifiers.intersects(ours)
                        && match held {
                            Some(held) => !held.hold(&bound),
                            // Unread: a press ours set off by themselves
                            // (a shortcut on Ctrl alone hearing the paste's
                            // Ctrl) starts nothing; any other may be the
                            // person's, and in doubt goes on.
                            None => set_off_by(&bound, ours),
                        } =>
                {
                    if edge == Edge::Down {
                        self.down.push((bound, at));
                    }
                    return (Heard::Own, false, false);
                }
                Edge::Up if !bound.modifiers.is_empty() => {
                    if let Some(index) = self.down.iter().position(|(down, _)| *down == bound) {
                        self.down.remove(index);
                        return (Heard::Own, false, false);
                    }
                    // Let go of already: it goes on at once, at its own
                    // time.
                    if held.is_some_and(|held| !held.hold(&bound)) {
                        return (Heard::Persons, false, false);
                    }
                    let watch = self.hold_back(bound, release);
                    return (Heard::Own, watch, false);
                }
                _ => {}
            }
        }
        if edge == Edge::Down && self.press_after_held_back(&bound, held, due) {
            return (Heard::Own, false, true);
        }
        let heard = match edge {
            Edge::Down => {
                let Some(index) = self.waiting.iter().position(|waiting| {
                    heard_as(&bound, &combination_of(waiting.key), &waiting.here)
                }) else {
                    return (Heard::Persons, false, false);
                };
                let waiting = self.waiting.remove(index);
                self.down.push((bound, at));
                Heard::OwnTaken(waiting.key)
            }
            Edge::Held if self.down.iter().any(|(down, _)| *down == bound) => Heard::Own,
            Edge::Held => Heard::Persons,
            Edge::Up => match self.down.iter().position(|(down, _)| *down == bound) {
                Some(index) => {
                    self.down.remove(index);
                    Heard::Own
                }
                None => Heard::Persons,
            },
        };
        (heard, false, false)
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

    /// A ledger whose releases held back a test hands on itself
    /// ([`OwnKeys::releases_due`]), with no thread of its own.
    #[cfg(test)]
    fn by_hand() -> Self {
        let keys = Self::default();
        keys.ledger().by_hand = true;
        keys
    }

    fn ledger(&self) -> std::sync::MutexGuard<'_, Ledger> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// DanyWhere is about to send `key`, which a shortcut may take, by a
    /// way on which no shortcut hears its modifiers alone (see
    /// [`Reach::modifiers_heard`]), each key found by its place.
    pub fn sending(&self, key: AppendKey) -> Outgoing {
        self.sending_on(key, handy_keys())
    }

    /// [`OwnKeys::sending`] on the keyboard `here`: a press of any shortcut
    /// on the very key that goes out is DanyWhere's, whatever it is called.
    pub fn sending_on(&self, key: AppendKey, here: KeysHere) -> Outgoing {
        self.outgoing(key, here, false)
    }

    /// DanyWhere is about to send `key`, which a shortcut may take, by a
    /// way known to be one on which the shortcuts hear its modifiers as
    /// the person's ([`Reach::modifiers_heard`]): [`OwnKeys::sending`] and
    /// [`OwnKeys::key_modifiers_going`] in one. [`OwnKeys::send`] notes
    /// the modifiers by the way that sends them instead, since that is
    /// known only once the ways before it failed.
    pub fn sending_heard(&self, key: AppendKey) -> Outgoing {
        self.outgoing(key, handy_keys(), true)
    }

    fn outgoing(&self, key: AppendKey, here: KeysHere, modifiers_heard: bool) -> Outgoing {
        let mut ledger = self.ledger();
        ledger.next += 1;
        let id = ledger.next;
        ledger.waiting.push(Waiting {
            id,
            key,
            here,
            went_out: None,
        });
        if modifiers_heard {
            push_modifiers(&mut ledger, id, combination_of(key).modifiers, Some(key));
        }
        Outgoing {
            keys: self.clone(),
            id,
            settled: false,
        }
    }

    /// DanyWhere is about to press and release `modifiers` around a key
    /// that no shortcut is to take, such as the paste's Ctrl+V, by a way on
    /// which the shortcuts hear them as the person's (dotool and ydotool
    /// under handy-keys on Linux, [`Reach::modifiers_heard`]). Until
    /// [`RETURN_WITHIN`] after the returned [`Outgoing`] went out, what
    /// they can set off counts as DanyWhere's ([`OwnKeys::heard`]).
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

    /// DanyWhere's `key` goes out by a way on which the shortcuts hear its
    /// modifiers alone (dotool or ydotool under handy-keys on Linux,
    /// [`Reach::modifiers_heard`]): until [`RETURN_WITHIN`] after the
    /// returned [`Outgoing`] went out, they count as DanyWhere's
    /// ([`OwnKeys::heard`]), for every shortcut but the one on `key`
    /// itself. Noted by the way that sends them, while it does, so a way
    /// the shortcuts never hear (wtype, xdotool) notes nothing.
    pub fn key_modifiers_going(&self, key: AppendKey) -> Outgoing {
        let mut ledger = self.ledger();
        ledger.next += 1;
        let id = ledger.next;
        push_modifiers(&mut ledger, id, combination_of(key).modifiers, Some(key));
        Outgoing {
            keys: self.clone(),
            id,
            settled: false,
        }
    }

    /// What `edge` of a shortcut with `combination` (as its backend names
    /// it) at `at` is: the person's, or a key DanyWhere sent itself, which
    /// was taken from the application and is dropped. A release held back
    /// ([`OwnKeys::heard_then`]) is dropped for good here.
    pub fn heard(&self, combination: &str, edge: Edge, at: Instant) -> Heard {
        self.heard_with(combination, edge, at, None)
    }

    /// [`OwnKeys::heard`], with `release` to hand on a release of the
    /// person's that DanyWhere's modifiers hid, once the person let go.
    ///
    /// While modifiers of DanyWhere's are out by a way the shortcuts hear
    /// ([`OwnKeys::key_modifiers_going`], [`OwnKeys::modifiers_going`]),
    /// they count as DanyWhere's for every shortcut but the one on the key
    /// itself, which the rest of the ledger answers: a press or a held-down
    /// report of a shortcut that needs one of them (a start shortcut on
    /// Ctrl alone hearing the Ctrl of a Ctrl+Enter) is dropped where the
    /// person's keyboard doesn't hold its combination ([`HeldKeys::hold`],
    /// read at the press), and so is its release, whenever it comes; where
    /// the keyboard holds it it is the person's, and where it can't be
    /// read, unless ours set it off by themselves. The
    /// release of any other shortcut with a modifier is the person's at
    /// once where their keyboard no longer holds it, and held back
    /// otherwise ([`held_back`]): pressing or releasing ours changes what
    /// handy-keys' one state of the modifiers matches (a hold the person
    /// began on Ctrl for the next dictation, whose Ctrl it sees go up with
    /// ours). It is handed on with `release` once the person's keyboard no
    /// longer holds the combination, or, where it can't be read, once our
    /// modifiers are out and [`RETURN_WITHIN`] over; until then it counts
    /// as DanyWhere's. A press of the same
    /// shortcut meanwhile hands it on first, unless the keyboard still
    /// holds the combination: then handy-keys matched the person's hold
    /// again, and the press goes nowhere. A press of the person's, and one
    /// matched again so, keeps `release` until its own release comes, for
    /// the moment its shortcut steps aside before that
    /// ([`OwnKeys::stepped_aside`]).
    pub fn heard_then(
        &self,
        combination: &str,
        edge: Edge,
        at: Instant,
        release: Release,
    ) -> Heard {
        self.heard_with(combination, edge, at, Some(release))
    }

    fn heard_with(
        &self,
        combination: &str,
        edge: Edge,
        at: Instant,
        release: Option<Release>,
    ) -> Heard {
        let Ok(bound) = combination.parse::<Hotkey>() else {
            return Heard::Persons;
        };
        // The person's keyboards are read only where the answer counts:
        // while modifiers of ours are out, for a combination with a
        // modifier, and for a press after a release held back.
        let read = {
            let mut ledger = self.ledger();
            ledger.forget_before(at);
            let pressed_after_held_back = edge == Edge::Down
                && ledger
                    .held_back
                    .iter()
                    .any(|back| back.combination == bound);
            pressed_after_held_back
                || !ledger.modifiers_out.is_empty() && !bound.modifiers.is_empty()
        };
        let held = read.then(|| self.keys_held()).flatten();
        let mut due = Vec::new();
        // A press's release hand-on is kept beside it, a release's goes
        // to the rule.
        let (release, kept) = match edge {
            Edge::Down => (None, release),
            Edge::Up | Edge::Held => (release, None),
        };
        let (heard, watch) = {
            let mut ledger = self.ledger();
            if edge == Edge::Up {
                ledger.persons_down.retain(|(_, down, _)| *down != bound);
            }
            let (heard, watch, matched_again) =
                ledger.hear(bound, edge, at, release, held.as_ref(), &mut due);
            // A press matched again keeps its release too: the shortcut
            // may step aside once more before the person lets go.
            if let (Edge::Down, true, Some(kept)) =
                (edge, heard == Heard::Persons || matched_again, kept)
            {
                ledger.persons_down.retain(|(_, down, _)| *down != bound);
                ledger
                    .persons_down
                    .push((combination.to_string(), bound, kept));
            }
            (heard, watch)
        };
        if watch {
            self.watch();
        } else {
            self.let_go_of_keyboards_if_idle();
        }
        // Before the press that follows: the person let go first.
        for release in due {
            release();
        }
        heard
    }

    /// The shortcuts' backend handed every edge it heard before `at` to the
    /// shortcut handler: handy-keys' thread found its queue of reports
    /// empty then. It reports from that queue in order, but only when it
    /// comes to it, and while it runs a shortcut's action that waits, what
    /// comes meanwhile waits behind it; the handler hears it later than it
    /// happened. Our modifiers out by a way it hears
    /// ([`OwnKeys::modifiers_going`], [`OwnKeys::key_modifiers_going`])
    /// count as ours until it handed on what it heard until
    /// [`RETURN_WITHIN`] after they went out, not until the clock is past
    /// that: a press or a release of a shortcut that they set off and that
    /// handy-keys reports after it hung is still recognized as ours.
    pub fn all_heard_until(&self, at: Instant) {
        let mut ledger = self.ledger();
        ledger.heard_until = Some(ledger.heard_until.map_or(at, |until| until.max(at)));
    }

    /// The thread that told [`OwnKeys::all_heard_until`] ended (handy-keys
    /// gave way to another backend): our modifiers count as ours by the
    /// clock again.
    pub fn heard_without_queue(&self) {
        self.ledger().heard_until = None;
    }

    /// The keys sent from now on go `after` a text or none.
    pub fn go_after(&self, after: After) {
        self.ledger().after = after;
    }

    /// The code of the notice that a key wasn't sent, or that a shortcut took
    /// it: only after a text it says that one is in.
    pub fn code_not_sent(&self) -> NoticeCode {
        match self.ledger().after {
            After::Text => NoticeCode::KeyNotSent,
            After::Nothing => NoticeCode::KeyNotSentWithoutText,
        }
    }

    /// A key wasn't sent, or a shortcut took it: where its notice shows
    /// now, while a recording runs (`recording`) or not.
    pub fn not_sent(&self, recording: bool) -> Tell {
        let mut ledger = self.ledger();
        ledger.owed = recording;
        ledger.owed_missing_since = None;
        drop(ledger);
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

    /// Whether the notice of keys not sent waits for the overlay: a
    /// restart now would never show it.
    pub fn notice_owed(&self) -> bool {
        self.ledger().owed
    }

    /// [`OwnKeys::notice_owed`] at `now` while its notice (`KeyNotSent`,
    /// source `Keys`) is still `active`; one the person dismissed or a newer
    /// one replaced is forgotten once it was missing for
    /// [`NOTICE_RAISED_WITHIN`](crate::dictation_state::NOTICE_RAISED_WITHIN):
    /// it is owed first and raised after ([`OwnKeys::not_sent`]), and a
    /// question in between finds it owed and not raised yet.
    pub fn notice_owed_while(
        &self,
        active: impl Fn(NoticeSource, NoticeCode) -> bool,
        now: Instant,
    ) -> bool {
        let mut ledger = self.ledger();
        if !ledger.owed {
            return false;
        }
        let codes = [NoticeCode::KeyNotSent, NoticeCode::KeyNotSentWithoutText];
        if codes
            .map(|code| active(NoticeSource::Keys, code))
            .contains(&true)
        {
            ledger.owed_missing_since = None;
            return true;
        }
        let since = *ledger.owed_missing_since.get_or_insert(now);
        if now.saturating_duration_since(since) < crate::dictation_state::NOTICE_RAISED_WITHIN {
            return true;
        }
        ledger.owed = false;
        ledger.owed_missing_since = None;
        false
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

/// Whether a shortcut on `combination` is set off by DanyWhere's
/// `modifiers` alone, where the shortcuts hear them
/// ([`Reach::modifiers_heard`]).
/// handy-keys reports such a shortcut as pressed once the one state of
/// the modifiers it keeps for every keyboard matches it: on its way there
/// our modifiers alone match every shortcut made of some of them (Ctrl,
/// then Ctrl+Shift for a Ctrl+Shift+V).
pub fn set_off_by_modifiers(combination: &str, modifiers: Modifiers) -> bool {
    combination
        .parse::<Hotkey>()
        .is_ok_and(|bound| set_off_by(&bound, modifiers))
}

/// [`set_off_by_modifiers`] for a combination read already.
fn set_off_by(bound: &Hotkey, modifiers: Modifiers) -> bool {
    bound.key.is_none()
        && !bound.modifiers.is_empty()
        && !modifiers.is_empty()
        && bound.modifiers.all_in(modifiers)
}

/// Whether a shortcut on `combination` hears DanyWhere's `key` on the
/// keyboard `here`.
pub fn heard_by(combination: &str, key: AppendKey, here: &KeysHere) -> bool {
    combination
        .parse::<Hotkey>()
        .is_ok_and(|bound| heard_as(&bound, &combination_of(key), here))
}

/// Whether the person holds a key that `going` waits for on the keyboard
/// `here`, as far as `held` knows ([`StepAside::held`], the module). Whether a
/// modifier key is down is asked (`modifier_held`) only where it matters.
pub fn held_down(
    held: &MainKeyReleases,
    going: Going,
    here: &KeysHere,
    modifier_held: impl FnOnce() -> bool,
) -> bool {
    if here.held_key_takes_every_key() {
        return held.holds_any() || going == Going::Text && modifier_held();
    }
    let ours = match going {
        Going::Key(key) => combination_of(key).key,
        Going::Text => None,
    };
    ours.is_some_and(|ours| held.holds(|theirs| here.same_key(theirs, ours)))
}

/// Whether a shortcut whose combination is `bound` hears the key press
/// `sent`: the same key on the keyboard `here`, whatever each is called
/// ([`KeysHere::same_key`]), and the modifiers the shortcut asks for, no
/// others (handy-keys' rule, `Modifiers::matches`).
fn heard_as(bound: &Hotkey, sent: &Hotkey, here: &KeysHere) -> bool {
    let same_key = match (bound.key, sent.key) {
        (Some(bound), Some(sent)) => here.same_key(bound, sent),
        (bound, sent) => bound == sent,
    };
    same_key && bound.modifiers.matches(sent.modifiers)
}

/// The keyboard as handy-keys finds its keys.
fn handy_keys() -> KeysHere {
    KeysHere::by_place(KeyPlatform::current())
}

/// The combination DanyWhere's key press `key` is: Enigo presses the left
/// modifier.
pub fn combination_of(key: AppendKey) -> Hotkey {
    let modifiers = match key {
        AppendKey::Enter | AppendKey::Tab => Modifiers::empty(),
        AppendKey::ShiftEnter => Modifiers::SHIFT_LEFT,
        AppendKey::CmdEnter => Modifiers::CMD_LEFT,
        AppendKey::CtrlEnter => Modifiers::CTRL_LEFT,
        AppendKey::Other(keys) => return keys,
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
mod hold_tests;
#[cfg(test)]
mod tests;
