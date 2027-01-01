//! DanyWhere: the keys typed during a dictation, for the step "Append
//! everything pressed so far" (`workflow::Action::AppendTyped`). In a workflow
//! that has it (`workflow::Kept::holds_typed`), what the user types while a
//! dictation records and is processed goes nowhere yet; it follows in the order
//! typed where the step stands in the end's list. In a workflow without it, it
//! goes to the application at once.
//!
//! The rule is the user's (question 280, restated on 2026-12-11): every key
//! comes after the text in the order pressed, whatever the key and the
//! system, ⌘, ⌃ and the arrows included, and the cancel shortcut (Escape)
//! once the recording has ended. Only DanyWhere's own keys (the cancel
//! shortcut while a recording shows), a mouse click and a switch of the
//! window in front act at once; at a window switch what was held so far goes
//! to the old window, and the text arrives in the new one. Which keys switch
//! the window is settled per system ([`switch_keys`]).
//!
//! Out of the box the step is the last of every end: everything typed comes
//! after all of DanyWhere's work (the user's words of 2026-12-18: "nach
//! alledem"), and what is typed after the end key always does. A key behind the
//! step waits until what was typed until the end is in ([`TypedKeys::let_out`]).
//! An end that lacks the step throws away what was typed in its recording since
//! the last exit that has it (`dictation_snapshot::DictationSnapshot::dropped_typed`).
//!
//! A hold shortcut's key tapped meanwhile (Space or Return, whose short
//! press passes through as its character, `transcription_coordinator::
//! tap_through`) is such a typed key too: the press is the shortcut's only
//! once held, and tapped it waits with the others (the user's 546 b).
//!
//! The keyboard library holds the keys (handy-keys' "sluice": macOS, and
//! Linux behind the grab of "Read the keyboard directly"; Windows' hook
//! holds them too, but DanyWhere doesn't use it there yet, [`ACTS_ON`]), a
//! tapped tap-through press among them (`Sluice::on_tapped`). Linux has no
//! Secure Input that keeps a password from a listener, so there a dictation
//! holds only while the focused field is known not to take a password
//! ([`FocusedField`], [`may_hold`]). This module decides when it holds and
//! when it lets go; it never sees a key, only how many wait:
//!
//! - [`Keeper`]: holds from the visible start of a recording, keeps holding
//!   while the dictation runs and lets everything out once it is over, or
//!   what was typed before the next one's start where that one runs already;
//! - [`Delivering`]: a paste thread's part, which lets go only once what it
//!   put in arrived ([`TypedKeys::wait_until_in`]);
//! - [`availability`]: where keys can be held at all;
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
pub trait TypedKeys: HeldEvents {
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
    /// Lets out what was typed until `until`; the rest waits on.
    fn release(&self, until: Instant);
    /// What was typed after `since` and until `until` goes nowhere.
    fn drop_typed(&self, since: Instant, until: Instant);
    /// Whether something let out is still on its way to the application.
    fn draining(&self) -> bool;
    /// Lets out what was typed until `until`, behind what went in so far, and
    /// returns once it is in: a key DanyWhere sends next comes after it.
    fn let_out(&self, until: Instant) {
        self.wait_until_in();
        self.release(until);
        self.wait_until_out(OUT_WITHIN);
    }
    /// Returns once nothing let out is on its way any more, or after `limit`;
    /// at once where nothing was. For every system, since on none it is in as
    /// soon as it was let out.
    fn wait_until_out(&self, limit: Duration) {
        let until = Instant::now() + limit;
        while self.draining() {
            if Instant::now() >= until {
                log::warn!("What was typed isn't in {limit:?} after it was let out; going on");
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// How long a key of DanyWhere's own waits at most for what was typed before
/// it: longer than the library waits for it (`drain_timeout`, a second).
const OUT_WITHIN: Duration = Duration::from_secs(2);

/// Whether the keys typed meanwhile can be held here, and why not.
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
/// Windows yet, so there the step says it doesn't work yet. Adding a
/// system here switches on what [`where_it_acts`] says of it.
pub const ACTS_ON: &[KeyPlatform] = &[KeyPlatform::Macos, KeyPlatform::Linux];

/// Where keys can be held: macOS with Accessibility and handy-keys,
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

/// Whether a dictation holds the keys typed meanwhile: its workflow does
/// (`holds_typed`, `workflow::Kept::holds_typed`), and with `settings` it can
/// on `platform`.
pub fn applies(holds_typed: bool, settings: &AppSettings, platform: KeyPlatform) -> bool {
    holds_typed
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
        // The app switcher, the next window of the app in front, the Spaces
        // of Mission Control and Force Quit. A click, the Dock or a gesture
        // switches too: a click sends what is held first as well, the others
        // are not seen (the text then goes in where the user went, the keys
        // after it).
        KeyPlatform::Macos => &[
            "Cmd+Tab",
            "Cmd+Shift+Tab",
            "Cmd+Grave",
            "Cmd+Shift+Grave",
            "Ctrl+Left",
            "Ctrl+Right",
            "Ctrl+Up",
            "Ctrl+Down",
            "Cmd+Alt+Escape",
        ],
        // The switcher (Ctrl+Alt+Tab keeps it open), the next window without
        // it, Start and the Task Manager by their keys with Escape, Task View,
        // the virtual desktops, the taskbar's programs by their place and the
        // desktop. Win alone (Start) is a modifier's tap, no combination: it
        // is held like any key, so Start opens after the text. A click
        // switches too and sends what is held first.
        KeyPlatform::Windows => &[
            "Alt+Tab",
            "Alt+Shift+Tab",
            "Ctrl+Alt+Tab",
            "Alt+Escape",
            "Alt+Shift+Escape",
            "Ctrl+Escape",
            "Ctrl+Shift+Escape",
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
            // The same at once (GNOME), closing a window by force (KDE until
            // Plasma 5.24; later with Super).
            "Ctrl+Alt+Escape",
            "Ctrl+Alt+Shift+Escape",
            // KDE until Plasma 5: what runs on the system (now with Super).
            "Ctrl+Escape",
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

/// What the app's side does to the keyboard library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeeperAction {
    Nothing,
    /// Start holding (the library does nothing where it holds already).
    Close,
    /// Still at work: keep holding.
    Refresh,
    /// Let out what was typed until then, and go on holding.
    ReleaseUntil(Instant),
    /// Let everything out and stop holding.
    ReleaseAll,
}

/// One dictation whose keys are held, by its recording session: from its
/// start until its text is in, it was cancelled, or its time ran out.
#[derive(Debug)]
struct Held {
    session: u64,
    /// When its start was asked for: what is typed from then on is typed for it.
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
/// the dictation in whose time it was typed, before the one of the next, and
/// never in the middle of one: once a later text is on its way already, after
/// that.
#[derive(Debug, Default)]
pub struct Keeper {
    /// The dictations held, oldest first.
    held: Vec<Held>,
    /// The clock stopped refreshing while a dictation stays held (its
    /// recording ran past [`MOST`], say): the library opens by itself after
    /// its hold time and stays open, so it is closed again once that
    /// dictation moves on (its sign or step, else [`Keeper::tick`]).
    lapsed: bool,
}

impl Keeper {
    /// The recording of session `session`, asked for at `now`, began to show
    /// (the coordinator's phase `Started`): its keys are held. The library is
    /// closed at every start, also where an earlier dictation is still held:
    /// its sluice may have opened by itself after a step that hung, and stays
    /// open until closed again.
    pub fn on_started(&mut self, now: Instant, session: u64) -> KeeperAction {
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
    pub fn on_sign(&mut self, now: Instant, recording: bool) -> KeeperAction {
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

    /// After a dictation moved on: the dictations that are done go, and what
    /// was typed before the oldest that remains goes out; where none that
    /// remains may still bring its text (none remains, or each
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
        let before = self.held.len();
        self.held.retain(|held| !held.done());
        if let Some(next) = self.held.iter().find(|held| held.moving(now)) {
            if self.held.len() < before && !next.delivering() {
                return KeeperAction::ReleaseUntil(next.started);
            }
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
        if held_any {
            KeeperAction::ReleaseAll
        } else {
            KeeperAction::Nothing
        }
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
    pub fn tick(&mut self, now: Instant) -> KeeperAction {
        if self.any_moving(now) {
            if std::mem::take(&mut self.lapsed) {
                return KeeperAction::Close;
            }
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
        let held_any = self.holding();
        self.held.clear();
        if !held_any {
            return KeeperAction::Nothing;
        }
        self.lapsed = false;
        KeeperAction::ReleaseAll
    }

    /// Whether the keyboard library holds now.
    pub fn holding(&self) -> bool {
        self.held.iter().any(|held| !held.given_up)
    }
}

#[cfg(test)]
mod ends_tests;
#[cfg(test)]
mod linux_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    // --- Where it can work ---

    #[test]
    fn macos_holds_keys_with_accessibility_and_handy_keys() {
        use Availability::*;
        use KeyboardImplementation::{HandyKeys, Tauri};
        assert_eq!(
            availability(KeyPlatform::Macos, HandyKeys, false),
            Available
        );
        assert_eq!(
            availability(KeyPlatform::Macos, HandyKeys, true),
            NeedsAccessibility
        );
        assert_eq!(
            availability(KeyPlatform::Macos, Tauri, false),
            NeedsKeyboardLibrary
        );
        assert_eq!(
            availability(KeyPlatform::Macos, KeyboardImplementation::None, false),
            NeedsKeyboardLibrary
        );
    }

    /// Windows' hook holds the keys, but nobody has seen it on a real
    /// Windows yet: there the step says it doesn't work yet, whatever
    /// the keyboard library, and no dictation holds a key.
    #[test]
    fn windows_holds_nothing_until_it_was_seen_on_a_real_windows() {
        use KeyboardImplementation::{HandyKeys, Tauri};
        for keyboard in [HandyKeys, Tauri, KeyboardImplementation::None] {
            for without_accessibility in [false, true] {
                assert_eq!(
                    availability(KeyPlatform::Windows, keyboard, without_accessibility),
                    Availability::NotYetOnThisSystem
                );
            }
        }
        assert!(!ACTS_ON.contains(&KeyPlatform::Windows));
        assert!(ACTS_ON.contains(&KeyPlatform::Linux));
    }

    /// What Windows needs once it acts there: handy-keys, and no
    /// permission, so the flag of macOS' Accessibility means nothing.
    #[test]
    fn windows_would_hold_keys_with_handy_keys() {
        use Availability::*;
        use KeyboardImplementation::{HandyKeys, Tauri};
        for without_accessibility in [false, true] {
            assert_eq!(
                where_it_acts(KeyPlatform::Windows, HandyKeys, without_accessibility),
                Available
            );
            assert_eq!(
                where_it_acts(KeyPlatform::Windows, Tauri, without_accessibility),
                NeedsKeyboardLibrary
            );
            assert_eq!(
                where_it_acts(
                    KeyPlatform::Windows,
                    KeyboardImplementation::None,
                    without_accessibility
                ),
                NeedsKeyboardLibrary
            );
        }
    }

    /// The keys that switch the window on Windows, each as handy-keys reads
    /// it: the switcher, the next window, Start, the Task Manager, Task View,
    /// the virtual desktops, the taskbar's programs by number, the desktop.
    #[test]
    fn the_window_switches_of_windows_are_named_and_read() {
        let keys = switch_keys(KeyPlatform::Windows);
        for key in [
            "Alt+Tab",
            "Alt+Shift+Tab",
            "Ctrl+Alt+Tab",
            "Alt+Escape",
            "Alt+Shift+Escape",
            "Ctrl+Escape",
            "Ctrl+Shift+Escape",
            "Super+Tab",
            "Super+Ctrl+Left",
            "Super+Ctrl+Right",
            "Super+1",
            "Super+9",
            "Super+0",
            "Super+D",
            "Super+M",
        ] {
            assert!(keys.contains(&key), "{key} missing from {keys:?}");
        }
        for key in keys {
            assert!(
                key.parse::<crate::key_combo::Hotkey>().is_ok(),
                "{key} doesn't read as a combination"
            );
        }
    }

    #[test]
    fn keys_are_held_only_where_the_workflow_does_and_the_system_can() {
        let mut settings = crate::settings::get_default_settings();
        settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
        settings.accessibility_skipped = false;
        assert!(applies(true, &settings, KeyPlatform::Macos));
        assert!(!applies(false, &settings, KeyPlatform::Macos));
        assert!(!applies(true, &settings, KeyPlatform::Windows));
        assert!(applies(true, &settings, KeyPlatform::Linux));
        settings.accessibility_skipped = true;
        assert!(!applies(true, &settings, KeyPlatform::Macos));
    }

    #[test]
    fn the_window_switches_of_macos_are_named() {
        let keys = switch_keys(KeyPlatform::Macos);
        for key in ["Cmd+Tab", "Cmd+Shift+Tab", "Cmd+Grave", "Cmd+Shift+Grave"] {
            assert!(keys.contains(&key), "{key} missing from {keys:?}");
        }
        // Mission Control's Spaces: the window in front changes.
        for key in ["Ctrl+Left", "Ctrl+Right", "Ctrl+Up", "Ctrl+Down"] {
            assert!(keys.contains(&key), "{key} missing from {keys:?}");
        }
        // Force Quit, whose window comes to the front.
        let force_quit = "Cmd+Alt+Escape";
        assert!(keys.contains(&force_quit), "missing from {keys:?}");
        for key in keys {
            assert!(
                key.parse::<crate::key_combo::Hotkey>().is_ok(),
                "{key} doesn't read as a combination"
            );
        }
    }

    // --- When it holds and lets go ---

    fn at(start: Instant, secs: u64) -> Instant {
        start + Duration::from_secs(secs)
    }

    #[test]
    fn a_dictation_holds_from_its_start_until_its_text_went_in() {
        let t = Instant::now();
        let mut k = Keeper::default();
        assert_eq!(k.tick(t), KeeperAction::Nothing, "nothing to hold yet");
        assert_eq!(k.on_started(t, 1), KeeperAction::Close);
        assert!(k.holding());
        assert_eq!(k.tick(at(t, 2)), KeeperAction::Refresh, "recording");
        // The recording's end splits nothing: everything waits on.
        assert_eq!(k.tick(at(t, 4)), KeeperAction::Refresh, "transcribing");
        k.on_delivery_begins(1);
        assert_eq!(
            k.on_finished(t, 1),
            KeeperAction::Nothing,
            "the paste still runs"
        );
        assert_eq!(k.tick(at(t, 6)), KeeperAction::Refresh, "pasting");
        assert_eq!(k.on_delivery_ends(t, 1), KeeperAction::ReleaseAll);
        assert!(!k.holding());
        assert_eq!(k.tick(at(t, 8)), KeeperAction::Nothing);
    }

    #[test]
    fn a_paste_thread_that_ends_before_the_pipeline_lets_go_at_its_end() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        k.on_delivery_begins(1);
        assert_eq!(k.on_delivery_ends(t, 1), KeeperAction::Nothing);
        assert_eq!(k.on_finished(t, 1), KeeperAction::ReleaseAll);
    }

    #[test]
    fn a_dictation_without_text_lets_go_when_it_finishes() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        assert_eq!(k.on_finished(t, 1), KeeperAction::ReleaseAll);
        assert!(!k.holding());
    }

    #[test]
    fn a_cancel_lets_everything_out_at_once() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        assert_eq!(k.on_cancelled(t), KeeperAction::ReleaseAll);
        assert!(!k.holding());
        assert_eq!(
            k.on_cancelled(t),
            KeeperAction::Nothing,
            "nothing held any more"
        );
    }

    /// A sign of progress at `now`, as the app gives it (`on_sign`).
    fn sign(k: &mut Keeper, now: Instant, recording: bool) {
        let _ = k.on_sign(now, recording);
    }

    fn secs(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    #[test]
    fn a_recording_never_holds_longer_than_the_most() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(1), true);
        assert_eq!(k.tick(t + MOST - secs(1)), KeeperAction::Refresh);
        // From then on the library's own hold time lets go.
        assert_eq!(k.tick(t + MOST), KeeperAction::Nothing);
    }

    #[test]
    fn a_recording_holds_as_long_as_it_runs_within_the_most() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(1), true);
        assert_eq!(
            k.tick(t + secs(600)),
            KeeperAction::Refresh,
            "somebody speaks for long: the recording is theirs to end"
        );
    }

    #[test]
    fn between_the_steps_only_the_reserve_holds() {
        // The recording ends; no step of its work says what it may take.
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        let end = t + secs(10);
        sign(&mut k, end, false);
        assert_eq!(k.tick(end + RESERVE - secs(1)), KeeperAction::Refresh);
        assert_eq!(
            k.tick(end + RESERVE),
            KeeperAction::Nothing,
            "nothing under way may take longer: the keys come out"
        );
    }

    #[test]
    fn a_step_that_hangs_lets_the_keys_out_after_its_own_limit() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        let end = t + secs(10);
        sign(&mut k, end, false);
        // A run on the GPU, 20 s at most for ten seconds of audio, hangs.
        let run = end + secs(1);
        k.on_step(run, Some(1), secs(20));
        assert_eq!(
            k.tick(run + secs(20) + RESERVE - secs(1)),
            KeeperAction::Refresh
        );
        assert_eq!(k.tick(run + secs(20) + RESERVE), KeeperAction::Nothing);
    }

    #[test]
    fn a_step_replaces_the_one_before_it() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        let end = t + secs(10);
        sign(&mut k, end, false);
        // A load that may take three minutes is done in two seconds; the
        // run after it may take 20 s, and hangs.
        k.on_step(end, Some(1), secs(180));
        let run = end + secs(2);
        k.on_step(run, Some(1), secs(20));
        assert_eq!(
            k.tick(run + secs(20) + RESERVE),
            KeeperAction::Nothing,
            "the hanging run's own limit counts, not the load's"
        );
    }

    #[test]
    fn a_sign_never_cuts_a_step_short() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        let end = t + secs(10);
        // The flow's step may be told before the coordinator's phase,
        // which comes on a thread of its own: both orders hold alike.
        k.on_step(end, Some(1), secs(300));
        sign(&mut k, end + secs(1), false);
        sign(&mut k, end + secs(2), false);
        assert_eq!(
            k.tick(end + secs(300) + RESERVE - secs(1)),
            KeeperAction::Refresh
        );
        assert_eq!(k.tick(end + secs(300) + RESERVE), KeeperAction::Nothing);
    }

    #[test]
    fn a_post_processing_within_its_own_limit_holds_to_its_end() {
        // Found in review: a three-minute dictation, post-processed by the local
        // model, may take its step for 386 s (`llm_timeouts`, the test
        // `the_local_model_s_limit_grows_with_the_dictation`; 1892 words took
        // 152 s on an M1 Pro). The step makes no sign until it ends, and
        // what was typed must still come after the text.
        let mut local = crate::settings::get_default_settings();
        local.post_process_provider_id = crate::settings::LOCAL_MODEL_PROVIDER_ID.to_string();
        // As long as the dictation `llm_timeouts` measured, 920 bytes a minute.
        let text = "x".repeat(3 * 920);
        let limit = crate::llm_timeouts::post_process_step(&local, &text, None, 0, 0);
        assert!(limit >= secs(386), "{limit:?}");
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        let recorded = secs(180);
        sign(&mut k, t + recorded, false);
        // Transcribed in a minute; the post-processing begins.
        let post_processing = t + recorded + secs(60);
        k.on_step(post_processing, Some(1), limit);
        sign(&mut k, post_processing, false);
        assert_eq!(
            k.tick(post_processing + secs(385)),
            KeeperAction::Refresh,
            "the keys come out in the middle of the post-processing, before the text"
        );
        assert_eq!(
            k.tick(post_processing + limit + RESERVE),
            KeeperAction::Nothing,
            "past its own limit it hangs"
        );
    }

    #[test]
    fn a_new_dictation_forgets_the_steps_of_the_last() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(5), false);
        k.on_step(t + secs(5), Some(1), secs(300));
        assert_eq!(k.on_finished(t + secs(6), 1), KeeperAction::ReleaseAll);
        let next = t + secs(10);
        k.on_started(next, 2);
        sign(&mut k, next + secs(5), false);
        assert_eq!(k.tick(next + secs(5) + RESERVE), KeeperAction::Nothing);
    }

    // Escape may reach the keeper once the flow handed its text to the
    // paste thread and before it finished: the paste thread may still put
    // the text in, so the keys wait for it, and come out once it ended.
    #[test]
    fn a_cancel_once_the_paste_thread_began_waits_for_its_end() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        assert_eq!(k.on_cancelled(t + secs(4)), KeeperAction::Nothing);
        assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
        assert_eq!(k.tick(t + secs(5)), KeeperAction::Refresh);
        assert_eq!(k.on_delivery_ends(t + secs(6), 1), KeeperAction::ReleaseAll);
    }

    /// The wait for the pastes' turn as `danywhere-platform`'s
    /// `paste_turn` tells it at `now` for session `session`: how long it may
    /// still last, the holder's limit `holder_until` and five seconds beyond
    /// (`PASTE_WAITS`).
    fn waits_for_the_turn(k: &mut Keeper, now: Instant, session: u64, holder_until: Instant) {
        let _ = k.on_step(now, Some(session), holder_until + secs(5) - now);
    }

    // The next dictation's insertion waits for the pastes' turn behind the
    // last one's typing: it holds as long as that wait may last, then, once
    // the turn is its own, by its own insertion's limit, and no longer. A
    // typing that hangs past its limit lets the keys out after the wait
    // gave up, and the dictation waiting behind it holds nothing more.
    #[test]
    fn a_dictation_waiting_behind_a_typing_holds_with_its_limit_and_no_longer() {
        let t = Instant::now();
        let typing_until = t + secs(5) + secs(280);
        let waiting = |hangs: bool| {
            let mut k = Keeper::default();
            k.on_started(t, 1);
            sign(&mut k, t + secs(3), false);
            k.on_delivery_begins(1);
            k.on_finished(t + secs(4), 1);
            k.on_step(t + secs(5), Some(1), secs(280));
            let next = t + secs(6);
            k.on_started(next, 2);
            sign(&mut k, next + secs(3), false);
            k.on_delivery_begins(2);
            k.on_finished(next + secs(5), 2);
            k.on_step(next + secs(5), Some(2), secs(31));
            waits_for_the_turn(&mut k, next + secs(15), 2, typing_until);
            // Its own 31 s ran out long ago; it waits for the last one's turn.
            assert_eq!(k.tick(t + secs(200)), KeeperAction::Refresh);
            if !hangs {
                // The last text is in; the turn is its own, 31 s at most.
                let turn = t + secs(165);
                assert_eq!(k.on_delivery_ends(turn, 1), KeeperAction::Nothing);
                let _ = k.on_step(turn, Some(2), secs(31));
                assert_eq!(
                    k.tick(turn + secs(31) + RESERVE - secs(1)),
                    KeeperAction::Refresh
                );
                // Its paste thread's steps only lengthen what it holds: the
                // wait it was told before the turn came early still counts,
                // and nothing beyond it.
                let longest = (turn + secs(31)).max(typing_until + secs(5)) + RESERVE;
                assert_eq!(k.tick(longest - secs(1)), KeeperAction::Refresh);
                assert_eq!(
                    k.tick(longest),
                    KeeperAction::Nothing,
                    "held past the longest limit it was told"
                );
            }
            k
        };
        waiting(false);
        let mut k = waiting(true);
        // The last one's typing hangs past its limit; the wait gives up 5 s
        // later, and the reserve after it.
        let past = typing_until + secs(5) + RESERVE;
        assert_eq!(k.tick(past - secs(1)), KeeperAction::Refresh);
        assert_eq!(k.tick(past), KeeperAction::Nothing);
        assert!(
            !k.holding(),
            "the keys stay held behind a typing that hangs"
        );
    }

    // Three dictations: the first types a long text; the second and the
    // third each gave up the deliveries' turn and wait for the pastes' turn
    // at the same time, the second first. The turn goes to them in that
    // order, each told how long its wait may last as the holder changes
    // and its own limit once it types. The keys come out only once none of
    // them may still bring a text, never in the middle of one.
    #[test]
    fn three_dictations_hold_until_the_last_text_may_come() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        let first_until = t + secs(5) + secs(280);
        k.on_step(t + secs(5), Some(1), secs(280));
        for (session, begun) in [(2, 6), (3, 12)] {
            k.on_started(t + secs(begun), session);
            sign(&mut k, t + secs(begun + 3), false);
            k.on_delivery_begins(session);
            k.on_finished(t + secs(begun + 5), session);
            k.on_step(t + secs(begun + 5), Some(session), secs(31));
            waits_for_the_turn(&mut k, t + secs(begun + 15), session, first_until);
        }
        // Both wait, at once, while the first one types.
        assert_eq!(k.tick(t + secs(150)), KeeperAction::Refresh);
        // The first text is in: the second types a short text, 31 s at
        // most; the third waits behind it.
        let second = t + secs(165);
        assert_eq!(k.on_delivery_ends(second, 1), KeeperAction::Nothing);
        let _ = k.on_step(second, Some(2), secs(31));
        waits_for_the_turn(&mut k, second, 3, second + secs(31));
        // The second is in; the third types 2500 characters.
        let third = second + secs(10);
        assert_eq!(k.on_delivery_ends(third, 2), KeeperAction::Nothing);
        let long = crate::delivery::insert_limit(&"x".repeat(2500), "");
        let _ = k.on_step(third, Some(3), long);
        assert_eq!(
            k.tick(third + secs(80)),
            KeeperAction::Refresh,
            "the keys come out in the middle of the third text"
        );
        // A fourth records meanwhile and is cancelled: the third still types.
        k.on_started(third + secs(81), 4);
        assert_eq!(k.on_cancelled(third + secs(82)), KeeperAction::Nothing);
        assert_eq!(
            k.on_delivery_ends(third + secs(85), 3),
            KeeperAction::ReleaseAll
        );
    }

    // A new dictation forgets the steps of the last only once the last one
    // is over: while its paste thread still types its text, its own step
    // holds; once it is in, only the new dictation's steps count.
    #[test]
    fn the_last_dictation_s_step_holds_only_until_its_text_is_in() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
        k.on_step(t + secs(4), Some(1), secs(300));
        let next = t + secs(10);
        k.on_started(next, 2);
        sign(&mut k, next + secs(5), false);
        assert_eq!(
            k.tick(next + secs(5) + RESERVE),
            KeeperAction::Refresh,
            "the last text is still typed"
        );
        assert_eq!(
            k.on_delivery_ends(next + secs(6), 1),
            KeeperAction::ReleaseUntil(next),
            "the next dictation still works"
        );
        assert_eq!(
            k.tick(next + secs(5) + RESERVE),
            KeeperAction::Nothing,
            "the last one's step is over with its text: only the next one's reserve counted"
        );
    }

    // --- Two dictations that overlap (second reading) ---
    //
    // The flow's `finished` comes before its paste thread ends, and the
    // coordinator starts the next recording from then on (a remembered
    // press at once). The paste thread of the last dictation and the next
    // dictation then run side by side, and both tell their steps.

    // The last dictation's long text is still typed (a typing tool on
    // Linux, 5000 characters: `delivery::insert_limit` is 280 s) when the
    // next dictation records, ends, and tells its short run.
    #[test]
    fn the_next_dictation_s_step_never_cuts_the_last_one_s_insertion_short() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
        let insertion = crate::delivery::insert_limit(&"x".repeat(5000), "");
        assert!(insertion >= secs(270), "{insertion:?}");
        k.on_step(t + secs(5), Some(1), insertion);
        // The next dictation: three seconds of recording, a run of 20 s at
        // most, nothing heard, finished.
        let next = t + secs(6);
        k.on_started(next, 2);
        sign(&mut k, next + secs(3), false);
        k.on_step(next + secs(3), Some(2), secs(20));
        assert_eq!(
            k.on_finished(next + secs(4), 2),
            KeeperAction::Nothing,
            "the paste runs"
        );
        sign(&mut k, next + secs(4), false);
        // The typing tool is still within its limit: the keys must wait.
        assert_eq!(
            k.tick(t + secs(100)),
            KeeperAction::Refresh,
            "the keys come out in the middle of the text being typed"
        );
        assert_eq!(
            k.on_delivery_ends(t + secs(160), 1),
            KeeperAction::ReleaseAll
        );
    }

    // The other way round: the last dictation's paste thread (after a redo
    // for the application in front, whose hook took ten seconds) tells its
    // hook and insertion while the next dictation already post-processes.
    #[test]
    fn the_last_dictation_s_paste_thread_never_cuts_the_next_one_s_step_short() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
        // Its paste thread redoes for the application in front and runs
        // the user's hook, 30 s at most.
        k.on_step(t + secs(4), Some(1), secs(30));
        // The next dictation meanwhile: recorded, transcribed, and its
        // post-processing by the local model may take 386 s.
        let next = t + secs(5);
        k.on_started(next, 2);
        sign(&mut k, next + secs(3), false);
        let post_processing = next + secs(4);
        k.on_step(post_processing, Some(2), secs(386));
        // The last one's hook is done; its short text goes in and its paste
        // thread ends.
        k.on_step(
            t + secs(14),
            Some(1),
            crate::delivery::insert_limit("a short text", ""),
        );
        assert_eq!(
            k.on_delivery_ends(t + secs(15), 1),
            KeeperAction::ReleaseUntil(next)
        );
        assert_eq!(
            k.tick(post_processing + secs(300)),
            KeeperAction::Refresh,
            "the keys come out in the middle of the next dictation's post-processing"
        );
    }

    // Once the clock stopped refreshing, the library lets the keys out by
    // itself and stays open (`Sluice::refresh` does nothing to an open
    // sluice). While a paste thread of that dictation still runs (or
    // hangs), the next dictation must close the library again.
    #[test]
    fn a_dictation_after_the_keys_went_out_by_themselves_holds_again() {
        let t = Instant::now();
        let mut k = Keeper::default();
        assert_eq!(k.on_started(t, 1), KeeperAction::Close);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
        k.on_step(t + secs(4), Some(1), secs(20));
        // The paste hangs past its limit: no refresh any more, and the
        // library opens after its own hold time.
        let gone = t + secs(4) + secs(20) + RESERVE;
        assert_eq!(k.tick(gone), KeeperAction::Nothing);
        assert_eq!(k.tick(gone + HOLD_WITHOUT_WORD), KeeperAction::Nothing);
        // The next dictation starts: its keys are to be held.
        assert_eq!(
            k.on_started(gone + secs(60), 2),
            KeeperAction::Close,
            "nothing closes the library again: this dictation holds no key"
        );
        assert_eq!(k.tick(gone + secs(62)), KeeperAction::Refresh);
    }

    // And the paste thread that hangs for good holds nothing of a later
    // dictation: once that one is over, the keys go out at once, not only
    // after the library's own hold time.
    #[test]
    fn a_paste_thread_that_hangs_for_good_keeps_no_later_dictation_s_keys() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        k.on_step(t + secs(4), Some(1), secs(20));
        let later = t + secs(300);
        assert_eq!(k.on_started(later, 2), KeeperAction::Close);
        sign(&mut k, later + secs(3), false);
        assert_eq!(k.on_finished(later + secs(4), 2), KeeperAction::ReleaseAll);
        assert!(!k.holding());
        // Its delivery ends at last: nothing more to do.
        assert_eq!(
            k.on_delivery_ends(later + secs(900), 1),
            KeeperAction::Nothing
        );
    }

    // The next recording is cancelled (Escape) while the last dictation's
    // text is still typed: what was typed during the last dictation's work
    // must still come after its text.
    #[test]
    fn a_cancel_of_the_next_recording_keeps_the_keys_until_the_last_text_is_in() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        k.on_delivery_begins(1);
        assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
        k.on_step(t + secs(5), Some(1), secs(280));
        k.on_started(t + secs(6), 2);
        assert_eq!(
            k.on_cancelled(t + secs(7)),
            KeeperAction::Nothing,
            "the held keys go out in the middle of the text being typed"
        );
        assert_eq!(
            k.on_delivery_ends(t + secs(100), 1),
            KeeperAction::ReleaseAll
        );
    }

    // A step a thread tells without naming its dictation (one begun and not
    // named yet) is the newest dictation's, never the last one's whose
    // text still goes in.
    #[test]
    fn a_step_of_no_named_dictation_is_the_newest_one_s() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        k.on_step(t + secs(4), Some(1), secs(20));
        let next = t + secs(5);
        k.on_started(next, 2);
        sign(&mut k, next + secs(3), false);
        k.on_step(next + secs(3), None, secs(200));
        assert_eq!(
            k.tick(next + secs(150)),
            KeeperAction::Refresh,
            "the newest dictation's step"
        );
        assert_eq!(
            k.on_delivery_ends(next + secs(20), 1),
            KeeperAction::ReleaseUntil(next)
        );
        assert_eq!(k.tick(next + secs(203) + RESERVE), KeeperAction::Nothing);
    }

    // Switched off, or the app ends: every dictation's keys go out, also
    // those of a paste thread that still runs, and nothing it tells later
    // holds them again.
    #[test]
    fn letting_go_lets_out_the_keys_of_every_dictation() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        k.on_started(t + secs(5), 2);
        assert_eq!(k.let_go(), KeeperAction::ReleaseAll);
        assert!(!k.holding());
        assert_eq!(k.on_delivery_ends(t + secs(6), 1), KeeperAction::Nothing);
        k.on_step(t + secs(6), Some(2), secs(20));
        assert_eq!(k.tick(t + secs(7)), KeeperAction::Nothing);
        assert_eq!(k.let_go(), KeeperAction::Nothing);
    }

    #[test]
    fn finishing_without_holding_does_nothing() {
        let mut k = Keeper::default();
        let t = Instant::now();
        assert_eq!(k.on_finished(t, 1), KeeperAction::Nothing);
        assert_eq!(k.on_delivery_ends(t, 1), KeeperAction::Nothing);
    }

    // The next dictation's paste thread tells its insertion
    // (`delivery::insert_limit`: the turn's 10 s and the typing of its own
    // text) and then waits: 10 s for the delivery's turn, and after that for
    // `PASTE_LOCK` (`danywhere-platform`'s `clipboard::paste_into`), which
    // the last dictation's paste holds for as long as its typing tool types.
    // Its told limit runs out while it waits; when the last text is in, its
    // own is still to come, and the keys must wait for it.
    #[test]
    fn a_dictation_waiting_for_the_last_one_s_typing_still_brings_its_text() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
        // 5000 characters through a typing tool: 280 s at most, 160 s here.
        k.on_step(
            t + secs(5),
            Some(1),
            crate::delivery::insert_limit(&"x".repeat(5000), ""),
        );
        // The next dictation: three seconds of recording, a short text.
        let next = t + secs(6);
        k.on_started(next, 2);
        sign(&mut k, next + secs(3), false);
        k.on_step(next + secs(3), Some(2), secs(20));
        k.on_delivery_begins(2);
        assert_eq!(k.on_finished(next + secs(5), 2), KeeperAction::Nothing);
        let its_insertion = crate::delivery::insert_limit("a short text", "");
        assert!(its_insertion <= secs(31), "{its_insertion:?}");
        k.on_step(next + secs(5), Some(2), its_insertion);
        // It waits for the pastes' turn, which the last one's paste holds
        // as long as its typing tool may type.
        waits_for_the_turn(
            &mut k,
            next + secs(15),
            2,
            t + secs(5) + crate::delivery::insert_limit(&"x".repeat(5000), ""),
        );
        // The last text is in after 160 s; the next one's paste thread gets
        // the paste lock only now and types its text.
        assert_eq!(
            k.on_delivery_ends(t + secs(165), 1),
            KeeperAction::Nothing,
            "the keys go out before the text of the dictation that waited for its turn"
        );
        let _ = k.on_step(t + secs(165), Some(2), its_insertion);
        assert_eq!(k.tick(t + secs(165) + its_insertion), KeeperAction::Refresh);
        assert_eq!(
            k.on_delivery_ends(t + secs(166), 2),
            KeeperAction::ReleaseAll
        );
    }

    // A recording past `MOST` is no longer refreshed, and the library opens
    // by itself and stays open (`Sluice::refresh` does nothing to an open
    // sluice, and nothing closes it again before the next start). The work
    // after such a recording, and the typing of its long text, must hold
    // again: what is typed then comes after the text, as after any dictation.
    #[test]
    fn the_work_after_a_recording_past_the_most_holds_again() {
        let t = Instant::now();
        let mut k = Keeper::default();
        assert_eq!(k.on_started(t, 1), KeeperAction::Close);
        sign(&mut k, t + secs(1), true);
        assert_eq!(k.tick(t + MOST), KeeperAction::Nothing);
        assert_eq!(k.tick(t + MOST + HOLD_WITHOUT_WORD), KeeperAction::Nothing);
        // The library is open now. The recording ends a minute later.
        let end = t + MOST + secs(60);
        assert_eq!(
            k.on_sign(end, false),
            KeeperAction::Close,
            "only a refresh, which an open library ignores: nothing typed during the \
             transcription and the typing of the text is held"
        );
        k.on_step(end, Some(1), secs(60));
        assert_eq!(k.tick(end + secs(1)), KeeperAction::Refresh);
    }

    // A dictation whose time ran out (its paste thread hangs for good) and
    // that no other dictation follows: the library let its keys out by
    // itself long ago, yet the keeper says it holds for ever, so the app's
    // clock asks the library every 100 ms and its guard reads the focused
    // field for as long as the app runs.
    #[test]
    fn a_dictation_whose_time_ran_out_is_no_longer_held() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        k.on_step(t + secs(4), Some(1), secs(20));
        let gone = t + secs(4) + secs(20) + RESERVE + HOLD_WITHOUT_WORD;
        assert_eq!(k.tick(gone), KeeperAction::Nothing);
        assert_eq!(k.tick(gone + secs(3600)), KeeperAction::Nothing);
        assert!(
            !k.holding(),
            "an hour after the library opened by itself the keeper still holds"
        );
    }

    // "Paste Last Transcript" in an application with another profile redoes
    // the newest entry on a thread it tags with that entry's recording
    // session (`app_delivery`: `runs_of_redone(session_of_entry(..))`), so
    // the redo's run and check are told as steps of the dictation that made
    // the entry. While that dictation's paste thread still types its text,
    // such a step replaces its insertion's limit.
    #[test]
    fn a_redo_outside_the_dictation_never_cuts_its_insertion_short() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
        k.on_step(
            t + secs(5),
            Some(1),
            crate::delivery::insert_limit(&"x".repeat(5000), ""),
        );
        // "Paste Last Transcript" ten seconds into the typing: the redo's
        // run of the recording, 20 s at most, told for session 1.
        k.on_step(t + secs(15), Some(1), secs(20));
        assert_eq!(
            k.tick(t + secs(100)),
            KeeperAction::Refresh,
            "the keys come out in the middle of the text being typed"
        );
    }

    // Three dictations queue behind a long typing (a reading of the fourth
    // round): the second and the third each gave up the deliveries' turn
    // after its 10 s and wait for the pastes' turn. Once the first text is
    // in, the third types first (the turn went to them in no order before
    // it was handed out in the order of the waiting); its own limit, told
    // as it took the turn, counts whatever the second does, so the keys
    // never come out while it still types.
    #[test]
    fn a_later_dictation_that_types_first_keeps_its_own_limit() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        k.on_step(t + secs(5), Some(1), secs(280));
        // The second: a short text, told once its wait for the turn gave up.
        k.on_started(t + secs(6), 2);
        sign(&mut k, t + secs(9), false);
        k.on_delivery_begins(2);
        k.on_finished(t + secs(11), 2);
        let short = crate::delivery::insert_limit("a short text", "");
        k.on_step(t + secs(21), Some(2), short);
        // The third: 2500 characters, 80 s of typing, 155 s at most.
        k.on_started(t + secs(12), 3);
        sign(&mut k, t + secs(15), false);
        k.on_delivery_begins(3);
        k.on_finished(t + secs(17), 3);
        let long = crate::delivery::insert_limit(&"x".repeat(2500), "");
        assert!(long >= secs(150), "{long:?}");
        k.on_step(t + secs(27), Some(3), long);
        // The first text is in; the third takes the pastes' turn and says
        // so with its limit.
        let first_in = t + secs(165);
        assert_eq!(k.on_delivery_ends(first_in, 1), KeeperAction::Nothing);
        let _ = k.on_step(first_in, Some(3), long);
        // 62 s later the third still types (80 s), well within its limit.
        assert_eq!(
            k.tick(first_in + short + RESERVE + secs(1)),
            KeeperAction::Refresh,
            "the keys come out in the middle of the third dictation's text"
        );
        assert!(k.holding());
    }

    // A step told while an earlier paste thread still runs counts by its
    // own limit, whatever that thread does: here the earlier one's text is
    // in long ago and its time ran out, but its thread still hangs after
    // its paste (it holds neither turn). The next dictation gets the turn
    // at once and types a long text: the keys wait for it.
    #[test]
    fn a_dictation_behind_a_thread_whose_time_ran_out_holds_by_its_own_limit() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        k.on_step(t + secs(5), Some(1), secs(31));
        // The next one records for a minute and a half meanwhile.
        k.on_started(t + secs(6), 2);
        sign(&mut k, t + secs(7), true);
        assert_eq!(k.tick(t + secs(90)), KeeperAction::Refresh);
        sign(&mut k, t + secs(100), false);
        k.on_delivery_begins(2);
        k.on_finished(t + secs(102), 2);
        // Nobody holds a turn: it types its 5000 characters from now.
        k.on_step(t + secs(103), Some(2), secs(280));
        assert_eq!(
            k.tick(t + secs(103) + secs(60)),
            KeeperAction::Refresh,
            "the keys come out in the middle of the text being typed"
        );
        assert!(k.holding());
        assert_eq!(
            k.tick(t + secs(103) + secs(280) + RESERVE),
            KeeperAction::Nothing,
            "held past its own limit"
        );
    }

    // After a recording past `MOST` the library opened by itself. The
    // recording's end closes it again at once: what is typed in the two
    // seconds until the clock's next turn would pass the open library.
    #[test]
    fn the_end_of_a_recording_past_the_most_closes_the_library_at_once() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(1), true);
        assert_eq!(k.tick(t + MOST), KeeperAction::Nothing);
        // Still recording past `MOST`: nothing to close yet.
        assert_eq!(k.on_sign(t + MOST + secs(30), true), KeeperAction::Nothing);
        let end = t + MOST + secs(60);
        assert_eq!(k.on_sign(end, false), KeeperAction::Close, "at its end");
        assert_eq!(k.on_step(end, Some(1), secs(60)), KeeperAction::Nothing);
        assert_eq!(k.tick(end + TICK), KeeperAction::Refresh, "closed once");
    }

    // A step that ran past its limit let the library open by itself while
    // the flow still runs; the flow's next step closes it at once.
    #[test]
    fn the_next_step_after_one_that_ran_out_closes_the_library_at_once() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_step(t + secs(3), Some(1), secs(20));
        let out = t + secs(3) + secs(20) + RESERVE;
        assert_eq!(k.tick(out), KeeperAction::Nothing);
        assert!(k.holding(), "its flow still runs");
        let next = out + secs(15);
        assert_eq!(
            k.on_step(next, Some(1), secs(60)),
            KeeperAction::Close,
            "at its next step"
        );
        assert_eq!(k.on_sign(next, false), KeeperAction::Nothing, "closed once");
        assert_eq!(k.tick(next + TICK), KeeperAction::Refresh);
    }

    #[derive(Default)]
    struct Counted(Mutex<Vec<&'static str>>);

    impl HeldEvents for Counted {
        fn held_events(&self) -> Option<usize> {
            None
        }
    }

    impl TypedKeys for Counted {
        fn release(&self, _until: Instant) {}
        fn drop_typed(&self, _since: Instant, _until: Instant) {}
        fn draining(&self) -> bool {
            false
        }
        fn delivery_begins(&self, _session: u64) {
            self.0.lock().unwrap().push("begins");
        }
        fn wait_until_in(&self) {
            self.0.lock().unwrap().push("in");
        }
        fn delivery_ends(&self, _session: u64) {
            self.0.lock().unwrap().push("ends");
        }
    }

    #[test]
    fn a_paste_thread_ends_its_delivery_however_it_ends() {
        let typed = Arc::new(Counted::default());
        let delivering = Delivering::begin(Some(typed.clone() as Arc<dyn TypedKeys>), 1);
        assert_eq!(*typed.0.lock().unwrap(), vec!["begins"]);
        let thread = std::thread::spawn(move || {
            let _delivering = delivering;
            panic!("a paste that failed badly");
        });
        assert!(thread.join().is_err());
        // It waits for what went in before it lets the keys go.
        assert_eq!(*typed.0.lock().unwrap(), vec!["begins", "in", "ends"]);
        // Without the library nothing happens.
        drop(Delivering::begin(None, 1));
    }

    #[test]
    fn the_library_refreshes_well_within_its_own_hold_time() {
        assert!(TICK * 3 <= HOLD_WITHOUT_WORD);
    }

    // --- Probe of the reading after the fifth round ---

    // A dictation's paste waits for the pastes' turn and was told only the
    // first holder's limit (10 s): the holder after that one, "Paste Last
    // Transcript" with a long text, took the turn before it and it never
    // heard of it (`paste_turn` wakes nobody when the first in line takes
    // the turn). The clock gave the dictation up meanwhile. Once the turn
    // is its own it says so with its own limit, 2500 characters to type:
    // the keys typed from then on wait for that text, they don't go into
    // the middle of it.
    #[test]
    fn probe_a_paste_given_up_while_it_waited_holds_again_once_it_types() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        let _ = k.on_step(t + secs(4), Some(1), secs(31));
        // The wait behind the first holder, as the pastes' turn tells it.
        let _ = k.on_step(t + secs(5), Some(1), secs(10));
        // The holder it never heard of types for two minutes; its own
        // limits ran out, and the library opened by itself.
        assert_eq!(
            k.tick(t + secs(4) + secs(31) + RESERVE),
            KeeperAction::Nothing
        );
        // The turn is its own: 2500 characters, 155 s at most.
        let turn = t + secs(125);
        let long = crate::delivery::insert_limit(&"x".repeat(2500), "");
        assert_eq!(
            k.on_step(turn, Some(1), long),
            KeeperAction::Close,
            "its text is typed with the library open"
        );
        assert!(k.holding());
        assert_eq!(k.tick(turn + secs(60)), KeeperAction::Refresh);
    }

    // A paste thread whose dictation the clock gave up stays known while a
    // later dictation comes and goes: once that thread takes the pastes'
    // turn and tells its limit, the keys are held again for its text.
    #[test]
    fn a_paste_given_up_beside_a_later_dictation_holds_again_once_it_types() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        let _ = k.on_step(t + secs(4), Some(1), secs(10));
        let gone = t + secs(4) + secs(10) + RESERVE;
        assert_eq!(k.tick(gone), KeeperAction::Nothing);
        assert!(!k.holding());
        // A later dictation, whole, while the first one's thread waits.
        assert_eq!(k.on_started(gone + secs(1), 2), KeeperAction::Close);
        sign(&mut k, gone + secs(2), false);
        k.on_delivery_begins(2);
        k.on_finished(gone + secs(3), 2);
        assert_eq!(
            k.on_delivery_ends(gone + secs(4), 2),
            KeeperAction::ReleaseAll
        );
        assert!(!k.holding());
        // The first one's turn comes.
        assert_eq!(
            k.on_step(gone + secs(5), Some(1), secs(20)),
            KeeperAction::Close
        );
        assert!(k.holding());
        assert_eq!(
            k.on_delivery_ends(gone + secs(8), 1),
            KeeperAction::ReleaseAll
        );
        assert!(!k.holding());
    }

    // Once such a thread ended, nothing of its dictation is held again.
    #[test]
    fn a_paste_given_up_that_ended_holds_nothing_after() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        let _ = k.on_step(t + secs(4), Some(1), secs(10));
        let gone = t + secs(4) + secs(10) + RESERVE;
        assert_eq!(k.tick(gone), KeeperAction::Nothing);
        assert_eq!(k.on_delivery_ends(gone + secs(1), 1), KeeperAction::Nothing);
        assert_eq!(
            k.on_step(gone + secs(2), Some(1), secs(20)),
            KeeperAction::Nothing
        );
        assert!(!k.holding());
    }

    // A paste thread whose time ran out while a later dictation was still
    // recording (so the clock moved nobody to "given up") is dropped when
    // that later dictation ends: its turn comes afterwards and its text is
    // typed with nothing held.
    #[test]
    fn probe_a_paste_that_ran_out_beside_a_recording_holds_again_once_it_types() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        let _ = k.on_step(t + secs(4), Some(1), secs(10));
        let gone = t + secs(4) + secs(10) + RESERVE;
        k.on_started(gone - secs(20), 2);
        // The clock ticks while session 2 records: nothing is given up.
        assert_eq!(k.tick(gone + secs(1)), KeeperAction::Refresh);
        // Session 2 is cancelled.
        let _ = k.on_cancelled(gone + secs(2));
        // The first one's turn comes at last.
        assert_eq!(
            k.on_step(gone + secs(5), Some(1), secs(20)),
            KeeperAction::Close,
            "its text is typed with the library open"
        );
        assert!(k.holding());
    }

    // The same, where the later dictation ends with its text rather than a
    // cancel: the first one's paste thread still waits and is kept.
    #[test]
    fn a_paste_that_ran_out_beside_a_later_dictation_that_ended_holds_again_once_it_types() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        let _ = k.on_step(t + secs(4), Some(1), secs(10));
        let gone = t + secs(4) + secs(10) + RESERVE;
        k.on_started(gone - secs(20), 2);
        assert_eq!(k.tick(gone + secs(1)), KeeperAction::Refresh);
        sign(&mut k, gone + secs(2), false);
        k.on_delivery_begins(2);
        k.on_finished(gone + secs(3), 2);
        assert_eq!(
            k.on_delivery_ends(gone + secs(4), 2),
            KeeperAction::ReleaseAll,
            "nothing of either may come now"
        );
        assert!(!k.holding());
        assert_eq!(
            k.on_step(gone + secs(5), Some(1), secs(20)),
            KeeperAction::Close,
            "its text is typed with the library open"
        );
        assert!(k.holding());
        assert_eq!(
            k.on_delivery_ends(gone + secs(8), 1),
            KeeperAction::ReleaseAll
        );
    }
    // --- Probes of the reading after the seventh round ---

    // A dictation whose flow still runs past its step's time (a step that
    // outlasts its limit and the reserve) stays held by the clock's rule
    // (`tick`: "one whose flow still runs stays held ... it closes the
    // library again once it moves on"). Where an earlier dictation's paste
    // thread ends in that time, `settle_after` drops it instead: its next
    // step holds nothing, and its text is typed with the library open.
    #[test]
    fn probe_a_dictation_still_at_work_past_its_time_holds_again_after_an_earlier_paste_ended() {
        let t = Instant::now();
        let mut k = Keeper::default();
        // The first dictation: its flow is over, its paste thread types.
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        let _ = k.on_step(t + secs(4), Some(1), secs(60));
        // The second: recorded, then a step of 10 s that takes far longer.
        k.on_started(t + secs(5), 2);
        sign(&mut k, t + secs(8), false);
        let _ = k.on_step(t + secs(8), Some(2), secs(10));
        // The first one's paste thread ends after both ran past their time.
        let late = t + secs(4) + secs(60) + RESERVE + secs(1);
        assert_eq!(k.on_delivery_ends(late, 1), KeeperAction::ReleaseAll);
        // The second one's step is over at last and its next begins.
        assert_eq!(
            k.on_step(late + secs(5), Some(2), secs(20)),
            KeeperAction::Close,
            "its work goes on: the library holds again, as after the clock alone"
        );
        k.on_delivery_begins(2);
        k.on_finished(late + secs(6), 2);
        let _ = k.on_step(late + secs(6), Some(2), secs(20));
        assert!(k.holding(), "its text is typed with the library open");
    }

    // The same sequence without the first dictation, for comparison: the
    // clock alone keeps the dictation and its next step closes the library.
    #[test]
    fn probe_the_clock_alone_keeps_a_dictation_still_at_work_past_its_time() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t + secs(5), 2);
        sign(&mut k, t + secs(8), false);
        let _ = k.on_step(t + secs(8), Some(2), secs(10));
        let late = t + secs(4) + secs(60) + RESERVE + secs(1);
        assert_eq!(k.tick(late), KeeperAction::Nothing);
        assert_eq!(
            k.on_step(late + secs(5), Some(2), secs(20)),
            KeeperAction::Close
        );
        assert!(k.holding());
    }

    // A recording past `MOST` beside an earlier dictation whose paste
    // thread ends only then: the recording is dropped, and nothing of its
    // work holds the keys afterwards.
    #[test]
    fn probe_a_recording_past_most_holds_again_for_its_work_after_an_earlier_paste_ended() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        k.on_started(t + secs(5), 2);
        let late = t + secs(5) + MOST + secs(1);
        // The first one's paste thread got its turn late, types and ends.
        assert_eq!(k.tick(late), KeeperAction::Nothing);
        assert_eq!(k.on_step(late, Some(1), secs(10)), KeeperAction::Close);
        let _ = k.on_delivery_ends(late + secs(50), 1);
        // The recording ends; its work begins.
        let _ = k.on_sign(late + secs(60), false);
        let _ = k.on_step(late + secs(60), Some(2), secs(20));
        assert!(k.holding(), "the work after the recording holds again");
    }
}
