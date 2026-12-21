//! DanyWhere: "Forward typed keys" (application setting `forward_typed_keys`,
//! on out of the box and switched on once at the update to it, schema 5 in
//! `settings::migrations`; ROADMAP section 6, point 25). While a dictation
//! records and is processed, the keys the user types go nowhere yet; once
//! DanyWhere is done with it, its text and what the end or hold key appends
//! in, they follow in the order typed.
//!
//! The rule is the user's (question 280, restated on 2026-12-11): every key
//! comes after the text in the order pressed, whatever the key and the
//! system, ⌘, ⌃ and the arrows included. Only DanyWhere's own keys (Escape
//! among them), a mouse click and a switch of the window in front act at
//! once; at a window switch what was held so far goes to the old window, and
//! the text arrives in the new one. Which keys switch the window is settled
//! per system ([`switch_keys`]).
//!
//! Since 2026-12-18 (the user's words: "nach alledem") everything typed
//! comes after all of DanyWhere's work, whether typed before the end key or
//! after it, and whatever the end appends: characters, keys or both; so
//! however a dictation ends (an end key, a hold key let go, a start key's
//! second press, a command from outside), nothing splits the keys held.
//!
//! A hold shortcut's key tapped meanwhile (Space or Return, whose short
//! press passes through as its character, `transcription_coordinator::
//! tap_through`) is such a typed key too: the press is the shortcut's only
//! once held, and tapped it waits with the others (the user's 546 b).
//!
//! The keyboard library holds the keys (handy-keys' "sluice": macOS, and
//! Linux behind the grab of "Read the keyboard directly"; Windows' hook
//! holds them too, but the setting doesn't act there yet, [`ACTS_ON`]), a
//! tapped tap-through press among them (`Sluice::on_tapped`). Linux has no
//! Secure Input that keeps a password from a listener, so there a dictation
//! holds only while the focused field is known not to take a password
//! ([`FocusedField`], [`may_hold`]). This module decides when it holds and
//! when it lets go; it never sees a key, only how many wait:
//!
//! - [`Keeper`]: holds from the visible start of a recording, keeps holding
//!   while the dictation runs and lets everything out once it is over;
//! - [`Delivering`]: a paste thread's part, which lets go only once what it
//!   put in arrived ([`TypedKeys::wait_until_in`]);
//! - [`availability`]: where the setting can work at all;
//! - [`Forwarding`]: the [`Keeper`] with how many keys wait, which the
//!   overlay shows (`waiting`).

mod beyond_ui;
mod gate;
mod secret_field;
mod waiting;

pub use beyond_ui::keys_go_beyond;
pub use gate::{
    asks_automation, automation_says, change_for, field_of, open_until, FocusedRole, GateChange,
    Look, LOOK_EVERY, LOOK_WITHIN, OPEN_FOR,
};
pub use secret_field::{may_hold, FieldLook, FocusedField};
pub use waiting::{keys_of, Ask, Forwarding, HeldEvents, ANSWER_WAIT, ASK_EVERY};

use std::time::{Duration, Instant};

use crate::append_text::KeyPlatform;
use crate::settings::{AppSettings, KeyboardImplementation};

/// The keyboard library as this module needs it, for one dictation's text:
/// the app's side implements it on handy-keys' sluice.
pub trait TypedKeys: Send + Sync {
    /// The text of the dictation of recording session `session` begins to
    /// go in (its paste thread starts).
    fn delivery_begins(&self, session: u64);
    /// The paste thread is done: returns once what it put in reached the
    /// application in front, the text and what the end appends, its keys
    /// included, so the keys held come after them. A paste returns once its
    /// keys are posted, except a receipt-sequenced one, which sends the
    /// appended keys later, once the application read the text; that is
    /// what this waits for, within a limit. Called before
    /// [`TypedKeys::delivery_ends`], on the paste thread.
    fn wait_until_in(&self);
    /// That text went in, or couldn't: what still waits goes out, once no
    /// other dictation's work holds it.
    fn delivery_ends(&self, session: u64);
}

/// Whether "Forward typed keys" can work here, and why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Available,
    /// macOS without Accessibility: DanyWhere sees no key it doesn't own.
    NeedsAccessibility,
    /// Another keyboard implementation than handy-keys (Tauri's, or none).
    NeedsKeyboardLibrary,
    /// Not acting on this system yet (Windows, [`ACTS_ON`]).
    NotYetOnThisSystem,
    /// Linux: handy-keys didn't start, for want of read access to
    /// `/dev/input` or write access to `/dev/uinput`.
    NeedsInputDevices,
    /// Linux: the desktop's accessibility service (AT-SPI) doesn't answer,
    /// so a password field can't be told and nothing would be held.
    NeedsFocusReading,
}

/// What only the running app knows on Linux, for [`availability_here`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinuxFacts {
    /// handy-keys runs (it grabs the keyboards and can hold their keys).
    pub library_runs: bool,
    /// The accessibility service answers, so the focused field can be told.
    pub focus_readable: bool,
}

/// [`availability`] with what the running app knows.
pub fn availability_here(
    platform: KeyPlatform,
    keyboard: KeyboardImplementation,
    runs_without_accessibility: bool,
    linux: LinuxFacts,
) -> Availability {
    let found = availability(platform, keyboard, runs_without_accessibility);
    if platform != KeyPlatform::Linux || found != Availability::Available {
        return found;
    }
    if !linux.library_runs {
        Availability::NeedsInputDevices
    } else if !linux.focus_readable {
        Availability::NeedsFocusReading
    } else {
        Availability::Available
    }
}

/// The systems on which the sluice acts, the one place that says so.
/// Windows' hook holds keys (handy-keys), but nobody has seen it on a real
/// Windows yet, so there the setting says it doesn't work yet. Adding a
/// system here switches on what [`where_it_acts`] says of it.
pub const ACTS_ON: &[KeyPlatform] = &[KeyPlatform::Macos, KeyPlatform::Linux];

/// Where the setting can work: macOS with Accessibility and handy-keys,
/// Linux with handy-keys ("Read the keyboard directly"), whose grab of the
/// keyboards holds the keys on X11 and Wayland alike; elsewhere not yet
/// ([`ACTS_ON`]). What only the running app knows on Linux is
/// [`availability_here`]'s.
pub fn availability(
    platform: KeyPlatform,
    keyboard: KeyboardImplementation,
    runs_without_accessibility: bool,
) -> Availability {
    if !ACTS_ON.contains(&platform) {
        return Availability::NotYetOnThisSystem;
    }
    where_it_acts(platform, keyboard, runs_without_accessibility)
}

/// What a system the sluice acts on needs: macOS Accessibility and
/// handy-keys, Linux and Windows handy-keys.
fn where_it_acts(
    platform: KeyPlatform,
    keyboard: KeyboardImplementation,
    runs_without_accessibility: bool,
) -> Availability {
    match platform {
        // Windows' low-level hook holds them; it asks for no permission. It
        // never holds in a password field, a window of higher rights or on
        // another desktop (`gate`, handy-keys' hook).
        KeyPlatform::Windows if keyboard != KeyboardImplementation::HandyKeys => {
            Availability::NeedsKeyboardLibrary
        }
        KeyPlatform::Windows => Availability::Available,
        KeyPlatform::Linux if keyboard != KeyboardImplementation::HandyKeys => {
            Availability::NeedsKeyboardLibrary
        }
        KeyPlatform::Linux => Availability::Available,
        KeyPlatform::Macos if runs_without_accessibility => Availability::NeedsAccessibility,
        KeyPlatform::Macos if keyboard != KeyboardImplementation::HandyKeys => {
            Availability::NeedsKeyboardLibrary
        }
        KeyPlatform::Macos => Availability::Available,
    }
}

/// Whether a dictation holds the keys typed meanwhile, by `settings` on
/// `platform`.
pub fn applies(settings: &AppSettings, platform: KeyPlatform) -> bool {
    settings.forward_typed_keys
        && availability(
            platform,
            settings.keyboard_implementation,
            crate::accessibility_choice::AccessibilityChoice::of(settings)
                .runs_without_accessibility(),
        ) == Availability::Available
}

/// The keys that switch the window in front on `platform`, as handy-keys
/// parses them: their press sends what is held to the window it was typed
/// in, then acts.
pub fn switch_keys(platform: KeyPlatform) -> &'static [&'static str] {
    match platform {
        // The app switcher, the next window of the app in front, and the
        // Spaces of Mission Control. A click, the Dock or a gesture switches
        // too: a click sends what is held first as well, the others are not
        // seen (the text then goes in where the user went, the keys after it).
        KeyPlatform::Macos => &[
            "Cmd+Tab",
            "Cmd+Shift+Tab",
            "Cmd+Grave",
            "Cmd+Shift+Grave",
            "Ctrl+Left",
            "Ctrl+Right",
            "Ctrl+Up",
            "Ctrl+Down",
        ],
        // The switcher (Ctrl+Alt+Tab keeps it open), the next window without
        // it, Task View, the virtual desktops, the taskbar's programs by
        // their place and the desktop. Win alone (Start) is a modifier's tap,
        // no combination: it is held like any key, so Start opens after the
        // text. A click switches too and sends what is held first.
        KeyPlatform::Windows => &[
            "Alt+Tab",
            "Alt+Shift+Tab",
            "Ctrl+Alt+Tab",
            "Alt+Escape",
            "Alt+Shift+Escape",
            "Super+Tab",
            "Super+Ctrl+Left",
            "Super+Ctrl+Right",
            "Super+1",
            "Super+2",
            "Super+3",
            "Super+4",
            "Super+5",
            "Super+6",
            "Super+7",
            "Super+8",
            "Super+9",
            "Super+0",
            "Super+D",
            "Super+M",
        ],
        // What GNOME and KDE Plasma bind out of the box to another window,
        // workspace, overview, launcher, lock or console. Super alone covers
        // every Super combination (GNOME's overview at its tap, workspaces,
        // Super+L, KDE's Meta shortcuts): the held keys go out at its press.
        // A key here that an application uses only sends the held keys a
        // little early.
        KeyPlatform::Linux => &[
            "Super",
            // Windows and applications (both), windows of one application.
            "Alt+Tab",
            "Alt+Shift+Tab",
            "Alt+Grave",
            "Alt+Shift+Grave",
            // GNOME: switch windows at once, the system's controls.
            "Alt+Escape",
            "Alt+Shift+Escape",
            "Ctrl+Alt+Tab",
            "Ctrl+Alt+Shift+Tab",
            // Workspaces: GNOME's older keys, KDE's desktops.
            "Ctrl+Alt+Left",
            "Ctrl+Alt+Right",
            "Ctrl+Alt+Up",
            "Ctrl+Alt+Down",
            "Ctrl+F1",
            "Ctrl+F2",
            "Ctrl+F3",
            "Ctrl+F4",
            // KDE: the overview and the grid of desktops.
            "Ctrl+F8",
            "Ctrl+F9",
            "Ctrl+F10",
            // Locking (KDE), logging out, the launchers (KRunner, GNOME's
            // command, the window menu).
            "Ctrl+Alt+L",
            "Ctrl+Alt+Delete",
            "Alt+F1",
            "Alt+F2",
            "Alt+Space",
            // The consoles.
            "Ctrl+Alt+F1",
            "Ctrl+Alt+F2",
            "Ctrl+Alt+F3",
            "Ctrl+Alt+F4",
            "Ctrl+Alt+F5",
            "Ctrl+Alt+F6",
            "Ctrl+Alt+F7",
            "Ctrl+Alt+F8",
            "Ctrl+Alt+F9",
            "Ctrl+Alt+F10",
            "Ctrl+Alt+F11",
            "Ctrl+Alt+F12",
        ],
    }
}

/// One paste thread's part in [`Keeper`]: begun when the thread is about to
/// start, ended when it is dropped, however the thread ends (or if it never
/// starts), once what the thread put in arrived ([`TypedKeys::wait_until_in`]).
pub struct Delivering(Option<std::sync::Arc<dyn TypedKeys>>, u64);

impl Delivering {
    /// The paste thread of the dictation of recording session `session`.
    pub fn begin(typed: Option<std::sync::Arc<dyn TypedKeys>>, session: u64) -> Self {
        if let Some(typed) = &typed {
            typed.delivery_begins(session);
        }
        Self(typed, session)
    }
}

impl Drop for Delivering {
    fn drop(&mut self) {
        if let Some(typed) = &self.0 {
            typed.wait_until_in();
            typed.delivery_ends(self.1);
        }
    }
}

/// How long the keyboard library holds without hearing from DanyWhere: the
/// sluice's own hold time, which [`Keeper`] refreshes more often.
pub const HOLD_WITHOUT_WORD: Duration = Duration::from_secs(10);

/// How often [`Keeper::tick`] runs.
pub const TICK: Duration = Duration::from_secs(2);

/// How long a recording may hold at most, however long it runs: while it
/// runs it is the person's to end, Escape included. What is typed past it
/// goes out at once; the work after such a recording holds again.
pub const MOST: Duration = Duration::from_secs(15 * 60);

/// How long the keys stay held beyond the limit of the step under way of a
/// dictation ([`Keeper::on_step`]), and after any sign of its progress
/// ([`Keeper::on_sign`]): for what runs between the steps and around them
/// and tells no limit of its own (the flow's own work, History, a wait of
/// three seconds at most for a server's session, the keys an end sends
/// after its text, five seconds each at most on Linux). A step that hangs
/// lets the keys out this long after its own limit, and the keys never wait
/// longer than the step under way may take.
pub const RESERVE: Duration = Duration::from_secs(30);

/// How long a press closed in the tap ([`Keeper::on_trigger_closed`]) holds
/// at most while nothing settled it and no start of it runs: a press the
/// app dropped before the coordinator, or one in a recording that changes
/// nothing.
pub const UNSETTLED_MOST: Duration = Duration::from_secs(2);

/// How long a press closed in the tap holds at most once its start runs
/// (the coordinator's phase `Starting`, [`Keeper::on_sign`]) and hasn't
/// shown yet: a microphone that opens slowly.
pub const STARTING_MOST: Duration = Duration::from_secs(30);

/// Whether a start or hold key's press closes the library right where it
/// hears the key on `platform`, before the coordinator decided anything:
/// macOS. Linux holds a fresh key only once a look at the focused field
/// found no password field, which a key's press can't wait for, so there
/// the keys are held from the recording's visible start as before; Windows
/// holds nothing yet ([`ACTS_ON`]).
pub fn closes_in_tap(platform: KeyPlatform) -> bool {
    platform == KeyPlatform::Macos
}

/// What the app's side does to the keyboard library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeeperAction {
    Nothing,
    /// Start holding (the library does nothing where it holds already).
    Close,
    /// Still at work: keep holding.
    Refresh,
    /// Let everything out and stop holding.
    ReleaseAll,
}

/// A start or hold key's press that closed the library in the tap and that
/// nothing settled yet ([`Keeper::on_trigger_closed`]).
#[derive(Debug, Clone, Copy)]
struct Press {
    /// When the library closed.
    closed: Instant,
    /// Since when its start runs (the coordinator's phase `Starting`),
    /// where it does: it holds for [`STARTING_MOST`] from then, else for
    /// [`UNSETTLED_MOST`] from `closed`.
    starting: Option<Instant>,
}

impl Press {
    /// Whether nothing settled it in its time.
    fn due(&self, now: Instant) -> bool {
        match self.starting {
            Some(since) => now >= since + STARTING_MOST,
            None => now >= self.closed + UNSETTLED_MOST,
        }
    }
}

/// One dictation whose keys are held, by its recording session: from its
/// start until its text is in, it was cancelled, or its time ran out.
#[derive(Debug)]
struct Held {
    session: u64,
    started: Instant,
    /// Whether its recording ran at the last sign ([`Keeper::on_sign`]).
    recording: bool,
    /// Its flow finished (`finished`); its paste thread may still run.
    finished: bool,
    /// Its paste threads that run.
    deliveries: usize,
    /// Until when its work after the recording may run: the limit of its
    /// step under way and [`RESERVE`], or [`RESERVE`] after the last sign,
    /// whichever is later.
    work_until: Instant,
    /// Given up: its time ran out while its paste thread still runs (it
    /// waits for the pastes' turn, say), found by the clock
    /// ([`Keeper::tick`], once its flow is over) or when the keys went out
    /// because no other dictation held may bring its text either
    /// ([`Keeper::settle`]), whichever came first. It holds nothing, and
    /// holds again once that thread tells a step (its turn came, and its
    /// text is typed now).
    given_up: bool,
}

impl Held {
    /// Whether its text may still come at `now`: its recording runs within
    /// [`MOST`], or its work within its step's limit.
    fn moving(&self, now: Instant) -> bool {
        if self.given_up {
            false
        } else if self.recording {
            now < self.started + MOST
        } else {
            now < self.work_until
        }
    }

    fn done(&self) -> bool {
        self.finished && self.deliveries == 0
    }

    fn delivering(&self) -> bool {
        self.deliveries > 0
    }
}

/// When the keys are held and let go, from what the coordinator and the
/// flow report of each dictation. Logic only; the app's side runs its
/// actions.
///
/// Dictations may overlap: the flow finishes before its paste thread ends,
/// and the next recording may start then. Each dictation keeps its own
/// limit (its steps are told with its recording session), so neither cuts
/// the other's short or stretches it, and the keys are held while any of
/// them may still bring its text: what was typed comes after the text of
/// the dictation in whose time it was typed, and after any text still
/// going in, never in the middle of one.
#[derive(Debug, Default)]
pub struct Keeper {
    /// The dictations held, oldest first.
    held: Vec<Held>,
    /// The clock stopped refreshing while a dictation stays held (its
    /// recording ran past [`MOST`], say): the library opens by itself after
    /// its hold time and stays open, so it is closed again once that
    /// dictation moves on (its sign or step, else [`Keeper::tick`]).
    lapsed: bool,
    /// A start or hold key's press closed the library in the tap, and
    /// nothing settled it yet ([`Keeper::on_trigger_closed`]): while it
    /// waits, no dictation that ends lets out what was typed.
    pressed: Option<Press>,
}

impl Keeper {
    /// The recording of session `session` began to show (the coordinator's
    /// phase `Started`): its keys are held. The library is closed at every
    /// start, also where an earlier dictation is still held: its sluice
    /// may have opened by itself after a step that hung, and stays open
    /// until closed again.
    pub fn on_started(&mut self, now: Instant, session: u64) -> KeeperAction {
        self.pressed = None;
        self.held.retain(|held| held.session != session);
        self.held.push(Held {
            session,
            started: now,
            recording: true,
            finished: false,
            deliveries: 0,
            work_until: now + RESERVE,
            given_up: false,
        });
        self.lapsed = false;
        KeeperAction::Close
    }

    /// The newest recording was cancelled (`Cancelled`): no text of it will
    /// come, and what was typed goes where it was meant to go, now, unless
    /// an earlier dictation's text still goes in, after which it comes.
    /// Where its flow already handed the text to its paste thread, the
    /// thread may still put it in: the keys wait for it as for any paste
    /// thread, and come out once it ended.
    pub fn on_cancelled(&mut self, now: Instant) -> KeeperAction {
        if self.pressed.take().is_some() && !self.holding() {
            return KeeperAction::ReleaseAll;
        }
        let Some(newest) = self.held.iter().rposition(|held| !held.finished) else {
            return KeeperAction::Nothing;
        };
        if self.held[newest].delivering() {
            return KeeperAction::Nothing;
        }
        let held_any = self.holding();
        self.held.remove(newest);
        self.settle_after(now, held_any)
    }

    /// The pipeline of session `session` finished (the flow's `finished`),
    /// which may be before its paste thread is done.
    pub fn on_finished(&mut self, now: Instant, session: u64) -> KeeperAction {
        let Some(held) = self.of(session) else {
            return KeeperAction::Nothing;
        };
        held.finished = true;
        self.settle(now)
    }

    /// A paste thread of session `session` started.
    pub fn on_delivery_begins(&mut self, session: u64) {
        if let Some(held) = self.of(session) {
            held.deliveries += 1;
        }
    }

    /// A paste thread of session `session` ended.
    pub fn on_delivery_ends(&mut self, now: Instant, session: u64) -> KeeperAction {
        let Some(held) = self.of(session) else {
            return KeeperAction::Nothing;
        };
        held.deliveries = held.deliveries.saturating_sub(1);
        self.settle(now)
    }

    /// A sign of the newest dictation's progress at `now`: the
    /// coordinator's phase changed; `recording` while its recording runs.
    /// It holds [`RESERVE`] from now at least and never cuts the step under
    /// way short: the coordinator tells it on a thread of its own, before
    /// or after the step began. A dictation whose flow finished hears no
    /// sign: the phase is the newest one's, and a paste thread tells its
    /// own steps.
    ///
    /// Where the library opened by itself meanwhile (a recording past
    /// [`MOST`]) and the dictation moves on, it is closed at once
    /// ([`KeeperAction::Close`]), not at the clock's next turn.
    ///
    /// A press closed in the tap whose start runs now holds for
    /// [`STARTING_MOST`] from here, however slowly the microphone opens.
    pub fn on_sign(&mut self, now: Instant, recording: bool) -> KeeperAction {
        if recording {
            if let Some(press) = &mut self.pressed {
                press.starting.get_or_insert(now);
            }
        }
        if let Some(held) = self.held.iter_mut().rev().find(|held| !held.finished) {
            held.recording = recording;
            held.work_until = held.work_until.max(now + RESERVE);
        }
        self.close_if_lapsed(now)
    }

    /// A step of the work of session `session` began at `now` that may take
    /// `limit` by its own limits (a model's load or what is left of one it
    /// waits for, a run, a try of the rescue, the word lists' check, the
    /// post-processing, the user's hook, the insertion): its keys stay held
    /// until it is over and [`RESERVE`] after, and no longer, since its step
    /// before is over. Another dictation's limit stays its own. `None`: a
    /// dictation begun and not named yet, the newest that runs. A step of
    /// no dictation held is nobody's to wait for and holds nothing.
    ///
    /// While the dictation's paste thread runs, its steps (the hook, the
    /// insertion, the redo for the application in front, the wait for the
    /// pastes' turn) only lengthen what it holds, so that two threads of one
    /// dictation never cut each other short. A wait for an earlier paste is
    /// told by the pastes' turn itself, for every holder before it
    /// (`danywhere-platform`'s `paste_turn`), so no dictation's limit
    /// depends on the order of the others.
    ///
    /// Closes the library at once where it opened by itself meanwhile, as
    /// [`Keeper::on_sign`] does.
    pub fn on_step(&mut self, now: Instant, session: Option<u64>, limit: Duration) -> KeeperAction {
        let index = match session {
            Some(session) => self.held.iter().position(|held| held.session == session),
            None => self.held.iter().rposition(|held| !held.finished),
        };
        let Some(index) = index else {
            return KeeperAction::Nothing;
        };
        let held = &mut self.held[index];
        if held.given_up {
            // Its paste thread goes on after all: hold for it again, the
            // library having opened by itself or let go meanwhile.
            held.given_up = false;
            held.work_until = now + limit + RESERVE;
            self.lapsed = false;
            return KeeperAction::Close;
        }
        if !held.delivering() {
            held.work_until = now + limit + RESERVE;
        } else {
            held.work_until = held.work_until.max(now + limit + RESERVE);
        }
        self.close_if_lapsed(now)
    }

    /// [`KeeperAction::Close`] where the library opened by itself and a
    /// dictation held may bring its text again; it holds from now on.
    fn close_if_lapsed(&mut self, now: Instant) -> KeeperAction {
        if self.lapsed && self.any_moving(now) {
            self.lapsed = false;
            return KeeperAction::Close;
        }
        KeeperAction::Nothing
    }

    /// Whether any dictation held may still bring its text at `now`, each
    /// by its own recording or step.
    fn any_moving(&self, now: Instant) -> bool {
        self.held.iter().any(|held| held.moving(now))
    }

    fn of(&mut self, session: u64) -> Option<&mut Held> {
        self.held.iter_mut().find(|held| held.session == session)
    }

    /// After a dictation moved on: the dictations that are done go; where
    /// none that remains may still bring its text (none remains, or each
    /// ran past its time, a paste thread that hangs, say), everything goes
    /// out; a dictation whose flow still runs stays held and holds again
    /// once it moves on, as after [`Keeper::tick`].
    fn settle(&mut self, now: Instant) -> KeeperAction {
        let held_any = self.holding();
        self.settle_after(now, held_any)
    }

    /// [`Keeper::settle`], where `held_any` says whether the library held
    /// before the change that led to it.
    fn settle_after(&mut self, now: Instant, held_any: bool) -> KeeperAction {
        self.held.retain(|held| !held.done());
        if self.any_moving(now) {
            return KeeperAction::Nothing;
        }
        // A dictation whose paste thread still runs stays known, given up,
        // whether the clock gave it up first or this: once that thread
        // tells a step (its turn came), its text is held for again. Its
        // entry goes once that thread ends, which it tells however it ends
        // ([`Delivering`]'s drop, on a panic too); only a thread that hangs
        // for good keeps one, which holds nothing.
        for held in &mut self.held {
            held.given_up |= held.delivering();
        }
        // One whose flow still runs past its time (a step past its limit, a
        // recording past [`MOST`]) stays held, as the clock keeps it: its
        // text may still come, and its next sign or step closes the library
        // again, which opens now.
        self.held.retain(|held| held.given_up || !held.finished);
        self.lapsed = self.holding();
        // A press closed in the tap holds on: what was typed since may be
        // the next dictation's (its start is slow), and its settling lets
        // it out where it isn't.
        if held_any && self.pressed.is_none() {
            KeeperAction::ReleaseAll
        } else {
            KeeperAction::Nothing
        }
    }

    /// A press closed in the tap was settled as beginning nothing at
    /// `now`: what it held goes out unless a dictation may still bring
    /// its text. A dictation held that can't (a recording past [`MOST`])
    /// closes the library again once it moves on.
    fn let_out_press(&mut self, now: Instant) -> KeeperAction {
        if self.any_moving(now) {
            return KeeperAction::Nothing;
        }
        self.lapsed = self.holding();
        KeeperAction::ReleaseAll
    }

    /// The clock, every [`TICK`]: refreshes while a dictation held may
    /// still bring its text: its recording runs, up to [`MOST`], or its
    /// work within its step's limit. Else nothing, and the library's own
    /// hold time lets the keys out; a dictation whose flow is over and
    /// whose time ran out (a paste thread that hangs, or that waits for the
    /// pastes' turn longer than it was told) is no longer held, but stays
    /// known until that thread ends, so a step it tells later (the turn
    /// came) holds its keys again; one whose flow still runs stays held
    /// (its recording past [`MOST`]): it
    /// closes the library again once it moves on, since the library stays
    /// open after it opened by itself.
    ///
    /// A press closed in the tap that nothing settled is let go of after
    /// [`UNSETTLED_MOST`], or [`STARTING_MOST`] once its start runs, and
    /// meanwhile refreshed while its start runs.
    pub fn tick(&mut self, now: Instant) -> KeeperAction {
        if let Some(press) = self.pressed {
            if press.due(now) {
                self.pressed = None;
                let action = self.let_out_press(now);
                if action != KeeperAction::Nothing {
                    return action;
                }
            }
        }
        if self.any_moving(now) {
            if std::mem::take(&mut self.lapsed) {
                return KeeperAction::Close;
            }
            return KeeperAction::Refresh;
        }
        if self.pressed.is_some_and(|press| press.starting.is_some()) {
            return KeeperAction::Refresh;
        }
        for held in &mut self.held {
            held.given_up |= held.finished;
        }
        self.lapsed = self.holding();
        KeeperAction::Nothing
    }

    /// Everything held goes out now, and no dictation holds any more (the
    /// app ends).
    pub fn let_go(&mut self) -> KeeperAction {
        let held_any = self.holding() || self.pressed.take().is_some();
        self.held.clear();
        if !held_any {
            return KeeperAction::Nothing;
        }
        self.lapsed = false;
        KeeperAction::ReleaseAll
    }

    /// A start or hold key's press closed the library's sluice right where
    /// it heard the key (handy-keys' trigger), before the coordinator
    /// decided anything; what is typed from now on waits until
    /// [`Keeper::on_key_settled`] says whether a dictation begins.
    ///
    /// Where a dictation holds already, the keys wait for its text as
    /// before, and the press keeps them held should that text go in before
    /// the press settled: they may be the next dictation's, whose
    /// microphone opens slowly.
    pub fn on_trigger_closed(&mut self, now: Instant) -> KeeperAction {
        self.pressed = Some(Press {
            closed: now,
            starting: None,
        });
        KeeperAction::Nothing
    }

    /// The coordinator handled a key's edge received at `received_at`;
    /// `recording` says whether a recording starts or runs now.
    /// An edge received before the press closed in the tap (handled late)
    /// says nothing of that press. Where nothing records, what the press
    /// held goes out at once, unless a dictation may still bring its text;
    /// where a recording starts, its start holds on ([`Keeper::on_started`]),
    /// and one that never shows is let go of by the clock
    /// ([`Keeper::tick`]).
    pub fn on_key_settled(&mut self, received_at: Instant, recording: bool) -> KeeperAction {
        match self.pressed {
            Some(press) if !recording && received_at >= press.closed => {
                self.pressed = None;
                self.let_out_press(received_at)
            }
            _ => KeeperAction::Nothing,
        }
    }

    /// A press was heard, but its recording didn't begin (`StartFailed`).
    pub fn on_start_failed(&mut self) -> KeeperAction {
        if self.pressed.take().is_some() && !self.holding() {
            KeeperAction::ReleaseAll
        } else {
            KeeperAction::Nothing
        }
    }

    /// Whether a press closed the library in the tap and nothing settled
    /// it yet.
    pub fn unsettled(&self) -> bool {
        self.pressed.is_some()
    }

    /// Whether keys typed are held back now, by a dictation or by a press
    /// closed in the tap that nothing settled yet.
    pub fn keeps_keys(&self) -> bool {
        self.holding() || self.pressed.is_some()
    }

    /// Whether the keyboard library holds now.
    pub fn holding(&self) -> bool {
        self.held.iter().any(|held| !held.given_up)
    }
}

#[cfg(test)]
mod linux_tests;

#[cfg(test)]
mod tests;
