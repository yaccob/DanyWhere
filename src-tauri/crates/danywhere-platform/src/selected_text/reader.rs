//! DanyWhere: reading a selection, without the platform: the order of the
//! ways to read it and the rules that stop a read, over a [`SelectionPlatform`]
//! that tests replace (the platform package, WP-A). No `cfg` here, so every
//! system's tests run it (Linux CI too).
//!
//! The order, from the measurement of 2026-11-29 (sidecar note
//! `2026-11-29_2235_markierung-als-kontext`, "Ergebnis der Messung"):
//!
//! 1. The application in front, unless it is DanyWhere, excluded, or Secure
//!    Input is on.
//! 2. Its focused element; without one (Chromium, Electron), the
//!    application is asked once for its accessibility tree, then again.
//! 3. `AXSelectedText`; empty: the text markers of the element, else of the
//!    web area above it (Safari pages, Mail).
//! 4. Only when none of these answers, and only while
//!    [`COPY_FALLBACK_ENABLED`] is on (off in 0.7.0): a copy with ⌘C, the clipboard saved
//!    and put back. VS Code goes there at once (Monaco gives Accessibility
//!    nothing), iTerm2 never (it copies a selection when it is made, so ⌘C
//!    changes nothing). The copy comes at the start only when the end the
//!    recording is expected to take sends the selection, else when an
//!    instruction shortcut cuts the recording (decision 2 of the plan). It
//!    never comes while a modifier key is held, and waits for them to go up
//!    as long as the recording waits for the read (a hold shortcut's stay
//!    down the whole recording; review of 2026-11-30).

// Only macOS reads selections for now (`super::wanted`); Linux's primary
// selection (`PrimaryMemory`) is switched off, Windows reads nothing yet:
// there, most of this serves the tests alone.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::sync::Mutex;
use std::time::Duration;

use super::{ReadId, SelectionSlot};
use danywhere_core::settings::AppSettings;
use danywhere_core::text_selection::{
    Collapsed, CursorAtEnd, SelectedText, SelectionAnchor, SelectionSource, TextRange,
};

/// Whether DanyWhere copies a selection with ⌘C at all: as the last way to
/// read it at the start, and to look at it again at the end. Off for 0.7.0
/// (coordinator, 2026-11-30, after the Dev check: in VS Code the second ⌘C
/// at the end copied nothing, so the selection counted as gone and nothing
/// was inserted). With it off, an application that gives its selection
/// neither through Accessibility nor its text markers, such as VS Code,
/// sends none, as without the feature; the code stays for a later release.
pub const COPY_FALLBACK_ENABLED: bool = false;

/// How long the look at the cursor when the text goes in (its ⌘C) and its
/// → wait for the modifiers to go up: held, ⌘C would arrive as e.g. ⌃⌘C,
/// → as ⇧→ (Dev, 2026-11-30: 400 ms weren't enough). A read's copy waits as
/// long as the recording waits for it ([`ModifierWait::WhileWanted`]).
pub const MODIFIER_WAIT: Duration = Duration::from_millis(1000);
/// How often the waits below look again.
pub const POLL: Duration = Duration::from_millis(20);
/// How long a copy waits for the clipboard to change.
pub const COPY_WAIT: Duration = Duration::from_millis(500);
/// After the clipboard changed, how long the application may go on writing
/// its copy before it counts as done.
pub const COPY_SETTLE: Duration = Duration::from_millis(40);
/// How long a copy waits for a paste under way (`clipboard::paste_lock`).
pub const PASTE_LOCK_WAIT: Duration = Duration::from_millis(200);
/// After asking an application for its accessibility tree, how long its
/// focused element is waited for, while the recording waits for the read,
/// and how long apart it is asked for again: Chrome needed 1.5 to 2 s after
/// `AXEnhancedUserInterface` in the measurement, and the 400 ms before sent
/// it to ⌘C in Dev (2026-11-30). The read is off the start's path.
pub const TREE_WAIT: Duration = Duration::from_millis(2000);
pub const TREE_PAUSE: Duration = Duration::from_millis(100);

/// The application in front.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontApp {
    pub id: String,
    pub name: String,
    pub pid: i32,
}

/// What a platform does for reading a selection and for the cursor at the
/// end (macOS: Accessibility, Core Graphics events, NSPasteboard). Every
/// call is answered at once or within the platform's own short time limit.
pub trait SelectionPlatform {
    /// An element of an application's accessibility tree.
    type Element: Clone + Send + Sync + 'static;
    /// The clipboard's contents, as saved before a copy.
    type Saved;

    /// The application in front.
    fn front_app(&self) -> Option<FrontApp>;
    /// Secure Input is on (a password field anywhere has the keyboard).
    fn secure_input(&self) -> bool;
    /// The focused element of the application with process `pid`.
    fn focused_element(&self, pid: i32) -> Option<Self::Element>;
    /// Asks the application `pid` to build its accessibility tree
    /// (`AXManualAccessibility`; `enhanced`: also `AXEnhancedUserInterface`,
    /// which Chromium browsers need).
    fn ask_for_tree(&self, pid: i32, enhanced: bool);
    /// Sets `AXEnhancedUserInterface` of the application `pid` back to
    /// false.
    fn reset_enhanced(&self, pid: i32);
    fn role(&self, element: &Self::Element) -> Option<String>;
    fn subrole(&self, element: &Self::Element) -> Option<String>;
    fn parent(&self, element: &Self::Element) -> Option<Self::Element>;
    /// `AXSelectedText`; `None` when the element doesn't answer.
    fn selected_text(&self, element: &Self::Element) -> Option<String>;
    /// The text of the element's selected text-marker range; `None` when it
    /// has none.
    fn marker_text(&self, element: &Self::Element) -> Option<String>;
    /// `AXSelectedTextRange`; `None` when the element doesn't answer.
    fn selected_range(&self, element: &Self::Element) -> Option<TextRange>;
    fn same_element(&self, a: &Self::Element, b: &Self::Element) -> bool;
    /// The element takes typed text (a text field, an editable web area).
    fn is_editable(&self, element: &Self::Element) -> bool;
    /// Sets `AXSelectedTextRange`; whether the element took it.
    fn set_range(&self, element: &Self::Element, range: TextRange) -> bool;
    /// Collapses the element's selected text-marker range to its end;
    /// whether the element took it.
    fn collapse_markers(&self, element: &Self::Element) -> bool;
    /// Some modifier key (⇧, ⌃, ⌥, ⌘, fn) is held now.
    fn modifiers_held(&self) -> bool;
    /// Runs `run` while no paste of DanyWhere's is under way, waiting up to
    /// [`PASTE_LOCK_WAIT`]; whether it ran.
    fn with_paste_lock(&self, run: &mut dyn FnMut()) -> bool;
    /// The clipboard's change count.
    fn clipboard_count(&self) -> i64;
    /// Every item and type on the clipboard; `None` when it holds too much
    /// to keep, or a password manager's concealed copy.
    fn save_clipboard(&self) -> Option<Self::Saved>;
    /// Puts back what [`save_clipboard`](Self::save_clipboard) kept.
    fn restore_clipboard(&self, saved: Self::Saved);
    /// The clipboard's plain text.
    fn clipboard_text(&self) -> Option<String>;
    /// Whether the copy with ⌘C may be used ([`COPY_FALLBACK_ENABLED`]).
    fn copy_fallback(&self) -> bool;
    /// Presses ⌘C (the key that types "c" with ⌘ in the current layout).
    fn press_copy(&self) -> bool;
    /// Presses →.
    fn press_right_arrow(&self) -> bool;
    fn pause(&self, duration: Duration);
    /// The title of the application's focused window, as it is known
    /// without waiting for more than one call; `None` when it isn't. Only
    /// the reading on request asks it (`on_request`).
    fn window_title(&self, _pid: i32) -> Option<String> {
        None
    }
}

/// What a read at the start of a recording follows.
pub struct ReadRules<'a> {
    /// DanyWhere's own process: never read.
    pub own_pid: i32,
    /// The dictation's excluded applications
    /// (`dictation_context::is_excluded_app`).
    pub excluded: &'a [String],
    /// The end the recording is expected to take sends the selection, so a
    /// copy with ⌘C may come at the start; else it waits for an instruction
    /// shortcut ([`Memory::cut_came`]).
    pub copy_at_start: bool,
    /// The recording's read is still waited for (`SelectionSlot::waiting`):
    /// asked before every ⌘C.
    pub still_wanted: &'a dyn Fn() -> bool,
}

/// A copy with ⌘C that was put off, or is to come now: in this application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyPlan {
    pub app: FrontApp,
}

/// What the platform keeps in a selection's [`danywhere_core::text_selection::AnchorHandle`]: the
/// element it was read from, how, and its text, to tell at the end whether
/// it is still selected. Its last look ([`look_with`]) tells the collapse
/// whether the arrow key may be pressed.
pub struct Anchored<E> {
    pub source: SelectionSource,
    /// The element the selection was read from; `None` for a copy with ⌘C.
    pub element: Option<E>,
    /// A hash of the whole selection as read (before it was cut).
    pub text_hash: u64,
    pub last_look: Mutex<Option<CursorAtEnd>>,
}

/// What the reads remember between recordings: which applications were
/// asked for their tree (once each), the Chromium browsers whose
/// `AXEnhancedUserInterface` is on for a recording, and a copy put off for
/// an instruction shortcut.
pub struct Memory {
    asked_for_tree: Mutex<Vec<i32>>,
    /// The recording that uses the flag, and the browser's process.
    enhanced: Mutex<Vec<(u64, i32)>>,
    put_off: Mutex<Option<(u64, PutOff)>>,
}

#[derive(Debug)]
enum PutOff {
    /// The instruction shortcut cut the recording before its read needed a
    /// copy: the copy comes at once.
    CutCame,
    /// The copy waits for the instruction shortcut.
    Copy(CopyPlan),
}

impl Memory {
    pub const fn new() -> Self {
        Self {
            asked_for_tree: Mutex::new(Vec::new()),
            enhanced: Mutex::new(Vec::new()),
            put_off: Mutex::new(None),
        }
    }

    fn enhanced_state(&self) -> std::sync::MutexGuard<'_, Vec<(u64, i32)>> {
        self.enhanced.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The recording `session` switched `AXEnhancedUserInterface` on in the
    /// browser `pid`.
    fn note_enhanced(&self, session: u64, pid: i32) {
        let mut enhanced = self.enhanced_state();
        enhanced.retain(|(_, noted)| *noted != pid);
        enhanced.push((session, pid));
    }

    /// The recording `session` reads the browser `pid`, whose flag an older
    /// recording switched on: it is this one's to switch off now.
    fn claim_enhanced(&self, session: u64, pid: i32) {
        for (owner, noted) in self.enhanced_state().iter_mut() {
            if *noted == pid {
                *owner = session;
            }
        }
    }

    /// Whether `AXEnhancedUserInterface` is on for the recording `session`
    /// (`None`: for any).
    pub fn has_enhanced(&self, session: Option<u64>) -> bool {
        self.enhanced_state()
            .iter()
            .any(|(owner, _)| session.is_none_or(|session| *owner == session))
    }

    /// Whether a recording holds `AXEnhancedUserInterface` of the browser
    /// `pid` on now.
    pub fn holds_enhanced_of(&self, pid: i32) -> bool {
        self.enhanced_state().iter().any(|(_, noted)| *noted == pid)
    }

    /// The browsers whose flag is on for the recording `session` (`None`:
    /// for any), forgotten here; each is asked for its tree again next time.
    fn take_enhanced(&self, session: Option<u64>) -> Vec<i32> {
        let mut enhanced = self.enhanced_state();
        let (taken, kept): (Vec<_>, Vec<_>) = enhanced
            .drain(..)
            .partition(|(owner, _)| session.is_none_or(|session| *owner == session));
        *enhanced = kept;
        drop(enhanced);
        let pids: Vec<i32> = taken.into_iter().map(|(_, pid)| pid).collect();
        self.asked_for_tree
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|pid| !pids.contains(pid));
        pids
    }

    fn put_off_state(&self) -> std::sync::MutexGuard<'_, Option<(u64, PutOff)>> {
        self.put_off.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The read of recording `session` begins: an older recording's put-off
    /// copy is forgotten.
    pub fn begin(&self, session: u64) {
        let mut state = self.put_off_state();
        if state
            .as_ref()
            .is_some_and(|(current, _)| *current != session)
        {
            *state = None;
        }
    }

    /// An instruction shortcut cut the recording `session`: the copy put off
    /// for it, to come now; `None` when there is none (yet). Comes once: a
    /// later cut finds nothing.
    pub fn cut_came(&self, session: u64) -> Option<CopyPlan> {
        let mut state = self.put_off_state();
        match state.take() {
            Some((current, PutOff::Copy(plan))) if current == session => {
                *state = Some((session, PutOff::CutCame));
                Some(plan)
            }
            _ => {
                *state = Some((session, PutOff::CutCame));
                None
            }
        }
    }

    /// Escape, or a start that failed: no put-off copy comes.
    pub fn discard(&self) {
        *self.put_off_state() = None;
    }

    /// The recording `session` is done: its put-off copy no longer comes;
    /// a newer recording's stays.
    pub fn discard_session(&self, session: u64) {
        let mut state = self.put_off_state();
        if state
            .as_ref()
            .is_some_and(|(current, _)| *current == session)
        {
            *state = None;
        }
    }

    /// The read of `session` needs a copy, but the end it expects doesn't
    /// send the selection: `plan` back when an instruction shortcut cut the
    /// recording already (the copy comes now), else it waits.
    fn put_off(&self, session: u64, plan: CopyPlan) -> Option<CopyPlan> {
        let mut state = self.put_off_state();
        if matches!(&*state, Some((current, PutOff::CutCame)) if *current == session) {
            return Some(plan);
        }
        *state = Some((session, PutOff::Copy(plan)));
        None
    }

    /// Whether the application `pid` is to be asked for its tree now: only
    /// the first time.
    fn ask_once(&self, pid: i32) -> bool {
        let mut asked = self
            .asked_for_tree
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if asked.contains(&pid) {
            return false;
        }
        asked.push(pid);
        true
    }
}

impl Default for Memory {
    fn default() -> Self {
        Self::new()
    }
}

/// Linux: the primary selection is taken only when it changed since the
/// last dictation; it can hold a highlight made long ago, in another
/// window. Here, without `cfg`, so every system's tests run it.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct PrimaryMemory(Mutex<Option<u64>>);

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl PrimaryMemory {
    pub const fn new() -> Self {
        Self(Mutex::new(None))
    }

    /// Whether `text` differs from the primary selection the last
    /// dictation saw; remembers it either way.
    pub fn is_new(&self, text: &str) -> bool {
        let hash = text_hash(text);
        let mut last = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let new = *last != Some(hash);
        *last = Some(hash);
        new
    }
}

impl Default for PrimaryMemory {
    fn default() -> Self {
        Self::new()
    }
}

/// Chromium browsers: they build their accessibility tree only after
/// `AXEnhancedUserInterface` (measured with Chrome, 2026-11-29). Other apps
/// without a focused element (Electron) get `AXManualAccessibility` only:
/// the enhanced flag slows window managers and animations down.
pub(super) const CHROMIUM_BROWSERS: &[&str] = &[
    "com.google.Chrome",
    "com.google.Chrome.beta",
    "com.google.Chrome.dev",
    "com.google.Chrome.canary",
    "org.chromium.Chromium",
    "com.microsoft.edgemac",
    "com.microsoft.edgemac.Beta",
    "com.microsoft.edgemac.Dev",
    "com.microsoft.edgemac.Canary",
    "com.brave.Browser",
    "com.brave.Browser.beta",
    "com.brave.Browser.nightly",
    "company.thebrowser.Browser",
    "com.vivaldi.Vivaldi",
    "com.operasoftware.Opera",
];

/// VS Code and its forks: Monaco gives Accessibility nothing, even with its
/// tree (measured 2026-11-29), and `AXManualAccessibility` can switch it to
/// screen reader mode. A copy with ⌘C at once.
const COPY_FIRST_APPS: &[&str] = &[
    "com.microsoft.VSCode",
    "com.microsoft.VSCodeInsiders",
    "com.vscodium",
    "com.todesktop.230313mzl4w4u92", // Cursor
    "com.exafunction.windsurf",
];

/// No copy with ⌘C: iTerm2 copies a selection the moment it is made, so ⌘C
/// changes nothing (measured 2026-11-29); the Finder copies files.
const NO_COPY_APPS: &[&str] = &["com.googlecode.iterm2", "com.apple.finder"];

/// Terminals: → there sends an escape sequence to the program running, so
/// it never collapses a selection.
const TERMINALS: &[&str] = &[
    "com.googlecode.iterm2",
    "com.apple.Terminal",
    "com.mitchellh.ghostty",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "com.github.wez.wezterm",
    "dev.warp.Warp-Stable",
    "co.zeit.hyper",
    "org.tabby",
];

/// How far up from the focused element its web area is looked for.
const WEB_AREA_DEPTH: usize = 12;

fn listed(list: &[&str], app_id: &str) -> bool {
    list.iter().any(|id| id.eq_ignore_ascii_case(app_id))
}

fn text_hash(text: &str) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// Whether a recording with `settings` reads the selection on this system
/// (`super::wanted`: macOS only for now): begins its read in `slot` for
/// `session` if so.
pub fn begins(slot: &SelectionSlot, settings: &AppSettings, session: u64) -> Option<ReadId> {
    super::wanted(settings).then(|| slot.begin(session))
}

/// An instruction shortcut cut the recording `session`: the copy put off
/// for it ([`Memory::cut_came`]), as a new read of `slot` that the start's
/// read, should it end late, can't end; `None` when nothing was put off.
pub fn copy_after_cut(
    slot: &SelectionSlot,
    memory: &Memory,
    session: u64,
) -> Option<(ReadId, CopyPlan)> {
    let plan = memory.cut_came(session)?;
    Some((slot.begin(session), plan))
}

/// A selection an element has, or why it has none.
pub(super) enum Lookup<E> {
    Found {
        /// Where it was read: the focused element, or the web area above.
        element: E,
        source: SelectionSource,
        text: String,
        /// Its range, when the element gives one with a length.
        range: Option<TextRange>,
    },
    /// The element answered: nothing is selected.
    Empty,
    /// The element doesn't tell.
    NoAnswer,
}

fn is_blank(text: &Option<String>) -> bool {
    text.as_deref().is_none_or(|t| t.trim().is_empty())
}

pub(super) fn is_secure<P: SelectionPlatform>(platform: &P, element: &P::Element) -> bool {
    const SECURE: &str = "AXSecureTextField";
    platform.role(element).as_deref() == Some(SECURE)
        || platform.subrole(element).as_deref() == Some(SECURE)
}

/// The web area above `element`, if there is one.
fn web_area_above<P: SelectionPlatform>(platform: &P, element: &P::Element) -> Option<P::Element> {
    let mut current = platform.parent(element);
    for _ in 0..WEB_AREA_DEPTH {
        let candidate = current?;
        if platform.role(&candidate).as_deref() == Some("AXWebArea") {
            return Some(candidate);
        }
        current = platform.parent(&candidate);
    }
    None
}

/// The selection of the focused `element`: `AXSelectedText`, else its text
/// markers, else those of the web area above it.
pub(super) fn look_up<P: SelectionPlatform>(
    platform: &P,
    element: &P::Element,
) -> Lookup<P::Element> {
    let with_length =
        |element: &P::Element| platform.selected_range(element).filter(|r| r.length > 0);
    let selected = platform.selected_text(element);
    if !is_blank(&selected) {
        return Lookup::Found {
            element: element.clone(),
            source: SelectionSource::Accessibility,
            text: selected.unwrap_or_default(),
            range: with_length(element),
        };
    }
    let markers = platform.marker_text(element);
    if !is_blank(&markers) {
        return Lookup::Found {
            element: element.clone(),
            source: SelectionSource::TextMarkers,
            text: markers.unwrap_or_default(),
            range: with_length(element),
        };
    }
    let mut answered = selected.is_some() || markers.is_some();
    if let Some(web_area) = web_area_above(platform, element) {
        let markers = platform.marker_text(&web_area);
        if !is_blank(&markers) {
            return Lookup::Found {
                element: web_area,
                source: SelectionSource::TextMarkers,
                text: markers.unwrap_or_default(),
                range: None,
            };
        }
        answered |= markers.is_some();
    }
    answered |= platform.selected_range(element).is_some();
    if answered {
        Lookup::Empty
    } else {
        Lookup::NoAnswer
    }
}

fn anchor_for<E: Clone + Send + Sync + 'static>(
    pid: i32,
    range: Option<TextRange>,
    source: SelectionSource,
    element: Option<E>,
    text: &str,
) -> SelectionAnchor {
    SelectionAnchor {
        pid,
        range,
        handle: Some(danywhere_core::text_selection::AnchorHandle::new(
            Anchored {
                source,
                element,
                text_hash: text_hash(text),
                last_look: Mutex::new(None),
            },
        )),
    }
}

/// The focused element of `front`; without one, the application is asked
/// for its tree (once per process) and then asked again. A Chromium
/// browser's `AXEnhancedUserInterface` is the recording `session`'s to
/// switch off when it is done ([`restore_with`]).
fn focused<P: SelectionPlatform>(
    platform: &P,
    front: &FrontApp,
    memory: &Memory,
    session: u64,
    still_wanted: &dyn Fn() -> bool,
) -> Option<P::Element> {
    if let Some(element) = platform.focused_element(front.pid) {
        memory.claim_enhanced(session, front.pid);
        return Some(element);
    }
    if !memory.ask_once(front.pid) {
        return None;
    }
    let enhanced = listed(CHROMIUM_BROWSERS, &front.id);
    log::debug!(
        "Selection: {} has no focused element; asking it for its accessibility tree{}",
        front.id,
        if enhanced { " (enhanced)" } else { "" }
    );
    platform.ask_for_tree(front.pid, enhanced);
    if enhanced {
        memory.note_enhanced(session, front.pid);
    }
    let polls = (TREE_WAIT.as_millis() / TREE_PAUSE.as_millis()) as usize;
    for _ in 0..polls {
        if !still_wanted() {
            log::debug!(
                "Selection: the recording no longer waits for {}'s tree",
                front.id
            );
            return None;
        }
        platform.pause(TREE_PAUSE);
        if let Some(element) = platform.focused_element(front.pid) {
            return Some(element);
        }
    }
    log::debug!("Selection: {} gave no focused element in time", front.id);
    None
}

/// The selection in the application in front, as `rules` allow; a copy
/// with ⌘C waits in `memory` for an instruction shortcut unless
/// `rules.copy_at_start`.
pub fn read_selection<P: SelectionPlatform>(
    platform: &P,
    rules: &ReadRules,
    memory: &Memory,
    session: u64,
) -> Option<SelectedText> {
    let front = platform.front_app()?;
    if front.pid == rules.own_pid {
        return None;
    }
    if danywhere_core::dictation_context::is_excluded_app(&front.id, &front.name, rules.excluded) {
        log::debug!("Selection: the app in front is excluded; not read");
        return None;
    }
    if platform.secure_input() {
        log::debug!("Selection: Secure Input is on; not read");
        return None;
    }
    if !listed(COPY_FIRST_APPS, &front.id) {
        if let Some(element) = focused(platform, &front, memory, session, rules.still_wanted) {
            if is_secure(platform, &element) {
                log::debug!("Selection: a password field has the focus; not read");
                return None;
            }
            match look_up(platform, &element) {
                Lookup::Found {
                    element,
                    source,
                    text,
                    range,
                } => {
                    let anchor = anchor_for(front.pid, range, source, Some(element), &text);
                    return SelectedText::new(
                        &text,
                        source,
                        (
                            &front.id,
                            &danywhere_core::dictation_context::clean_app_name(&front.name),
                        ),
                        Some(anchor),
                    );
                }
                Lookup::Empty => return None,
                Lookup::NoAnswer => {}
            }
        }
    }
    if !platform.copy_fallback() {
        log::debug!(
            "Selection: {} tells nothing through Accessibility; no ⌘C in this release",
            front.id
        );
        return None;
    }
    if listed(NO_COPY_APPS, &front.id) {
        log::debug!("Selection: {} tells nothing and gets no ⌘C", front.id);
        return None;
    }
    let plan = CopyPlan { app: front };
    let plan = if rules.copy_at_start {
        plan
    } else {
        match memory.put_off(session, plan) {
            Some(plan) => plan,
            None => {
                log::debug!("Selection: ⌘C put off until an instruction shortcut");
                return None;
            }
        }
    };
    copy_with(platform, &plan, rules.still_wanted)
}

/// How a copy with ⌘C, or →, waits for the modifier keys to go up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModifierWait {
    /// As long as the recording waits for the read (`still_wanted`): a hold
    /// shortcut keeps its modifiers down the whole recording, an instruction
    /// shortcut for a moment (review of 2026-11-30, decision 3 of the night).
    WhileWanted,
    /// Up to [`MODIFIER_WAIT`]: the look at the cursor and → when the text
    /// goes in, which mustn't hold the text up for long.
    Briefly,
}

/// The recording `session` is done (`None`: any, at Escape): the Chromium
/// browsers whose `AXEnhancedUserInterface` DanyWhere switched on for it
/// get it back off, since it slows window managers and animations down and
/// keeps the browser's tree alive (review of 2026-11-30). Electron apps keep
/// `AXManualAccessibility`.
pub fn restore_with<P: SelectionPlatform>(platform: &P, memory: &Memory, session: Option<u64>) {
    for pid in memory.take_enhanced(session) {
        log::debug!("Selection: AXEnhancedUserInterface of process {pid} back off");
        platform.reset_enhanced(pid);
    }
}

/// Waits as `wait` says until every modifier key is up; whether they are.
/// Never true while one is held, so no ⌘C or → ever comes with one.
fn modifiers_up<P: SelectionPlatform>(
    platform: &P,
    wait: ModifierWait,
    still_wanted: &dyn Fn() -> bool,
) -> bool {
    match wait {
        ModifierWait::WhileWanted => {
            let mut logged = false;
            loop {
                if !platform.modifiers_held() {
                    return true;
                }
                if !still_wanted() {
                    return false;
                }
                if !logged {
                    log::debug!("Selection: a modifier key is held; ⌘C waits until it's up");
                    logged = true;
                }
                platform.pause(POLL);
            }
        }
        ModifierWait::Briefly => {
            let polls = (MODIFIER_WAIT.as_millis() / POLL.as_millis()) as usize;
            for _ in 0..polls {
                if !platform.modifiers_held() {
                    return true;
                }
                platform.pause(POLL);
            }
            !platform.modifiers_held()
        }
    }
}

/// What a copy with ⌘C found.
enum Copied {
    Text(String),
    /// The clipboard didn't change: nothing is selected.
    Nothing,
    /// No copy came (a modifier held, a paste under way, no longer wanted,
    /// too much on the clipboard).
    NotDone,
}

/// Copies with ⌘C in `front`, once the modifiers are up as `wait` says, the
/// clipboard saved before and put back after, unless the user changed it
/// meanwhile.
fn copy_text<P: SelectionPlatform>(
    platform: &P,
    front: &FrontApp,
    still_wanted: &dyn Fn() -> bool,
    wait: ModifierWait,
) -> Copied {
    if !modifiers_up(platform, wait, still_wanted) {
        log::info!(
            "Selection: a modifier key is still held; no ⌘C in {}",
            front.id
        );
        return Copied::NotDone;
    }
    let mut copied = Copied::NotDone;
    let locked = platform.with_paste_lock(&mut || {
        copied = copy_locked(platform, front, still_wanted);
    });
    if !locked {
        log::debug!("Selection: a paste is under way; no ⌘C");
    }
    copied
}

fn copy_locked<P: SelectionPlatform>(
    platform: &P,
    front: &FrontApp,
    still_wanted: &dyn Fn() -> bool,
) -> Copied {
    let Some(saved) = platform.save_clipboard() else {
        log::debug!(
            "Selection: the clipboard can't be kept to put back (too much, or a password); no ⌘C"
        );
        return Copied::NotDone;
    };
    if !still_wanted() {
        log::debug!("Selection: the recording no longer waits for it; no ⌘C");
        return Copied::NotDone;
    }
    // Another app may have come to the front meanwhile.
    if platform.front_app().map(|app| app.pid) != Some(front.pid) {
        return Copied::NotDone;
    }
    // One may have gone down again since the wait: never ⌘C with one.
    if platform.modifiers_held() {
        log::info!("Selection: a modifier key went down again; no ⌘C");
        return Copied::NotDone;
    }
    let before = platform.clipboard_count();
    if !platform.press_copy() {
        return Copied::NotDone;
    }
    let polls = (COPY_WAIT.as_millis() / POLL.as_millis()) as usize;
    let mut changed = false;
    for _ in 0..polls {
        if platform.clipboard_count() != before {
            changed = true;
            break;
        }
        platform.pause(POLL);
    }
    if !changed && platform.clipboard_count() == before {
        log::debug!("Selection: ⌘C in {} copied nothing", front.id);
        return Copied::Nothing;
    }
    platform.pause(COPY_SETTLE);
    let copy_count = platform.clipboard_count();
    let text = platform.clipboard_text();
    if platform.clipboard_count() == copy_count {
        platform.restore_clipboard(saved);
    } else {
        log::info!("Selection: the clipboard changed again after ⌘C; left as it is");
    }
    match text {
        Some(text) if !text.trim().is_empty() => Copied::Text(text),
        _ => Copied::Nothing,
    }
}

/// The selection copied with ⌘C in the application of `plan`, the clipboard
/// put back; nothing when another application is in front, a modifier stays
/// held, a paste is under way, or the read is no longer `still_wanted`.
pub fn copy_with<P: SelectionPlatform>(
    platform: &P,
    plan: &CopyPlan,
    still_wanted: &dyn Fn() -> bool,
) -> Option<SelectedText> {
    if !platform.copy_fallback() {
        return None;
    }
    if platform.front_app().map(|app| app.pid) != Some(plan.app.pid) {
        log::debug!("Selection: {} is no longer in front; no ⌘C", plan.app.id);
        return None;
    }
    match copy_text::<P>(platform, &plan.app, still_wanted, ModifierWait::WhileWanted) {
        Copied::Text(text) => {
            let anchor = anchor_for::<P::Element>(
                plan.app.pid,
                None,
                SelectionSource::CopyKeys,
                None,
                &text,
            );
            SelectedText::new(
                &text,
                SelectionSource::CopyKeys,
                (
                    &plan.app.id,
                    &danywhere_core::dictation_context::clean_app_name(&plan.app.name),
                ),
                Some(anchor),
            )
        }
        Copied::Nothing | Copied::NotDone => None,
    }
}

/// Whether the application the selection at `anchor` was read in is in
/// front now; `false` without an anchor.
pub fn same_app_with<P: SelectionPlatform>(platform: &P, anchor: Option<&SelectionAnchor>) -> bool {
    anchor.is_some_and(|anchor| {
        platform
            .front_app()
            .is_some_and(|front| front.pid == anchor.pid)
    })
}

fn anchored<P: SelectionPlatform>(
    anchor: Option<&SelectionAnchor>,
) -> Option<&Anchored<P::Element>> {
    anchor?.handle.as_ref()?.get::<Anchored<P::Element>>()
}

/// Where the cursor is now, compared with the selection at `anchor`.
pub fn look_with<P: SelectionPlatform>(
    platform: &P,
    anchor: Option<&SelectionAnchor>,
    own_pid: i32,
) -> CursorAtEnd {
    let (Some(anchor), Some(anchored)) = (anchor, anchored::<P>(anchor)) else {
        return CursorAtEnd::Unknown;
    };
    let look = look_now(platform, anchor, anchored, own_pid);
    *anchored.last_look.lock().unwrap_or_else(|e| e.into_inner()) = Some(look);
    look
}

fn look_now<P: SelectionPlatform>(
    platform: &P,
    anchor: &SelectionAnchor,
    anchored: &Anchored<P::Element>,
    own_pid: i32,
) -> CursorAtEnd {
    let Some(front) = platform.front_app() else {
        return CursorAtEnd::Unknown;
    };
    if front.pid == own_pid || platform.secure_input() {
        return CursorAtEnd::Unknown;
    }
    if anchored.source == SelectionSource::CopyKeys {
        // Decision 4: a second ⌘C tells whether the copied text is still
        // selected; only in the application it was copied in, and only
        // while the copy with ⌘C is on.
        if !platform.copy_fallback() || front.pid != anchor.pid || listed(NO_COPY_APPS, &front.id) {
            return CursorAtEnd::Unknown;
        }
        return match copy_text(platform, &front, &|| true, ModifierWait::Briefly) {
            Copied::Text(text) if text_hash(&text) == anchored.text_hash => {
                CursorAtEnd::SameSelection
            }
            Copied::Text(_) => CursorAtEnd::OtherSelection,
            Copied::Nothing => CursorAtEnd::Caret,
            Copied::NotDone => CursorAtEnd::Unknown,
        };
    }
    let Some(element) = platform.focused_element(front.pid) else {
        return CursorAtEnd::Unknown;
    };
    if is_secure(platform, &element) {
        return CursorAtEnd::Unknown;
    }
    match look_up(platform, &element) {
        Lookup::Found {
            element,
            text,
            range,
            ..
        } => {
            let same = front.pid == anchor.pid
                && anchored
                    .element
                    .as_ref()
                    .is_some_and(|start| platform.same_element(start, &element))
                && text_hash(&text) == anchored.text_hash
                && (anchor.range.is_none() || range == anchor.range);
            if same {
                CursorAtEnd::SameSelection
            } else {
                CursorAtEnd::OtherSelection
            }
        }
        Lookup::Empty => CursorAtEnd::Caret,
        Lookup::NoAnswer => CursorAtEnd::Unknown,
    }
}

/// Collapses the selection where the cursor is now to its end, so the text
/// goes after it: by its range, else by its text markers, else by → (only
/// for the selection of the start, in an editable element, never in a
/// terminal; after ⌘C also for another selection the second copy found).
/// Uses the last [`look_with`] to tell whether that selection is still
/// there, and looks itself when there was none.
pub fn collapse_with<P: SelectionPlatform>(
    platform: &P,
    anchor: Option<&SelectionAnchor>,
    own_pid: i32,
) -> Collapsed {
    let (Some(anchor), Some(anchored)) = (anchor, anchored::<P>(anchor)) else {
        return not_possible("the selection left no anchor");
    };
    let looked = *anchored.last_look.lock().unwrap_or_else(|e| e.into_inner());
    let last_look = match looked {
        Some(look) => look,
        None => look_with(platform, Some(anchor), own_pid),
    };
    let same_selection = last_look == CursorAtEnd::SameSelection;
    let Some(front) = platform.front_app() else {
        return not_possible("no application is in front");
    };
    if front.pid == own_pid || platform.secure_input() {
        return not_possible("DanyWhere or Secure Input is in front");
    }
    let arrow = |platform: &P| {
        if !modifiers_up(platform, ModifierWait::Briefly, &|| true) {
            log::info!("Selection: a modifier key is still held; no →");
            return false;
        }
        platform.press_right_arrow()
    };
    if anchored.source == SelectionSource::CopyKeys {
        // Accessibility tells nothing there: → for the copied text still
        // selected (decision 4), and for another text the second ⌘C found
        // selected, so a dictation sent with context never replaces a
        // selection (decision 1; main session, 2026-11-30).
        let selected = same_selection || last_look == CursorAtEnd::OtherSelection;
        if !selected {
            return not_possible(&format!("the second ⌘C found no selection ({last_look:?})"));
        }
        if front.pid != anchor.pid {
            return not_possible("another application is in front");
        }
        if listed(TERMINALS, &front.id) {
            return not_possible("→ never goes to a terminal");
        }
        return if arrow(platform) {
            Collapsed::ByArrowKey
        } else {
            not_possible("→ couldn't be pressed: a modifier key stayed held")
        };
    }
    let Some(element) = platform.focused_element(front.pid) else {
        return not_possible("the application gives no focused element");
    };
    if is_secure(platform, &element) {
        return not_possible("a password field has the focus");
    }
    if let Some(range) = platform.selected_range(&element).filter(|r| r.length > 0) {
        let end = TextRange {
            location: range.location + range.length,
            length: 0,
        };
        if platform.set_range(&element, end) && platform.selected_range(&element) == Some(end) {
            return Collapsed::ByRange;
        }
    }
    let web_area = web_area_above(platform, &element);
    for target in std::iter::once(&element).chain(web_area.as_ref()) {
        if is_blank(&platform.marker_text(target)) {
            continue;
        }
        if platform.collapse_markers(target) && is_blank(&platform.marker_text(target)) {
            return Collapsed::ByTextMarkers;
        }
        break;
    }
    if !same_selection {
        return not_possible(&format!(
            "neither its range nor its text markers could be set, and → is only for the start's selection ({last_look:?})"
        ));
    }
    if !platform.is_editable(&element) {
        return not_possible(
            "neither its range nor its text markers could be set, and the element isn't editable",
        );
    }
    if listed(TERMINALS, &front.id) {
        return not_possible("→ never goes to a terminal");
    }
    if arrow(platform) {
        Collapsed::ByArrowKey
    } else {
        not_possible("→ couldn't be pressed: a modifier key stayed held")
    }
}

/// [`Collapsed::NotPossible`], with why in the log (WARN, for the Dev
/// check: the text then replaces the selection, or waits on the clipboard
/// where it went along as context).
fn not_possible(why: &str) -> Collapsed {
    log::warn!("Selection: can't collapse it to its end: {why}");
    Collapsed::NotPossible
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::accessibility_choice::testing::with_system_trusted;
    use danywhere_core::end_keys::EndKey;
    use danywhere_core::settings::{get_default_settings, PostProcessMode};
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    const OWN: i32 = 1;
    const TEXTEDIT: &str = "com.apple.TextEdit";
    const SAFARI: &str = "com.apple.Safari";
    const MAIL: &str = "com.apple.mail";
    const CHROME: &str = "com.google.Chrome";
    const SIGNAL: &str = "org.whispersystems.signal-desktop";
    const VSCODE: &str = "com.microsoft.VSCode";
    const ITERM: &str = "com.googlecode.iterm2";
    const USERS_CLIPBOARD: &str = "the user's clipboard";

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct El(u32);

    #[derive(Debug, Clone, Default)]
    struct Node {
        role: Option<&'static str>,
        subrole: Option<&'static str>,
        parent: Option<u32>,
        selected_text: Option<String>,
        marker_text: Option<String>,
        range: Option<TextRange>,
        editable: bool,
        range_settable: bool,
        markers_settable: bool,
    }

    #[derive(Debug, Clone, PartialEq)]
    enum Ev {
        Focused(i32),
        AskedForTree { pid: i32, enhanced: bool },
        ResetEnhanced(i32),
        ReadSelectedText(u32),
        ReadMarkers(u32),
        SavedClipboard,
        PressedCopy,
        RestoredClipboard,
        SetRange(u32, TextRange),
        CollapsedMarkers(u32),
        PressedArrow,
        Paused,
    }

    /// A Mac with apps, their focused elements and a clipboard.
    struct Fake {
        front: RefCell<Option<FrontApp>>,
        secure_input: Cell<bool>,
        nodes: RefCell<HashMap<u32, Node>>,
        focus: RefCell<HashMap<i32, u32>>,
        /// Focused elements that show only once the app is asked for its
        /// tree.
        focus_after_asking: RefCell<HashMap<i32, u32>>,
        /// After asking for the tree, the focused element shows only after
        /// this many more `focused_element` calls (0: at once).
        focus_delay: Cell<usize>,
        pending_focus: RefCell<Option<(i32, u32)>>,
        /// `modifiers_held` says yes this many more times (`usize::MAX`:
        /// always).
        held_checks: Cell<usize>,
        paste_busy: Cell<bool>,
        clipboard: RefCell<(i64, Option<String>)>,
        /// What ⌘C copies; `None`: nothing is selected, the clipboard stays.
        copy_gives: RefCell<Option<String>>,
        /// The user copies this right after DanyWhere read its copy.
        user_copies_meanwhile: RefCell<Option<String>>,
        /// ⌘C came while `modifiers_held` would still have said yes.
        copied_while_held: Cell<bool>,
        /// The copy with ⌘C may be used; off by default, as in the release.
        copy_fallback: Cell<bool>,
        events: RefCell<Vec<Ev>>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                front: RefCell::new(None),
                secure_input: Cell::new(false),
                nodes: RefCell::new(HashMap::new()),
                focus: RefCell::new(HashMap::new()),
                focus_after_asking: RefCell::new(HashMap::new()),
                focus_delay: Cell::new(0),
                pending_focus: RefCell::new(None),
                held_checks: Cell::new(0),
                paste_busy: Cell::new(false),
                clipboard: RefCell::new((100, Some(USERS_CLIPBOARD.to_string()))),
                copy_gives: RefCell::new(None),
                user_copies_meanwhile: RefCell::new(None),
                copied_while_held: Cell::new(false),
                copy_fallback: Cell::new(false),
                events: RefCell::new(Vec::new()),
            }
        }

        fn in_front(self, id: &str, pid: i32) -> Self {
            self.set_front(id, pid);
            self
        }

        fn node(self, id: u32, node: Node) -> Self {
            self.set_node(id, node);
            self
        }

        fn focus(self, pid: i32, id: u32) -> Self {
            self.set_focus(pid, id);
            self
        }

        fn focus_after_asking(self, pid: i32, id: u32) -> Self {
            self.focus_after_asking.borrow_mut().insert(pid, id);
            self
        }

        fn copying(self, text: Option<&str>) -> Self {
            self.set_copying(text);
            self
        }

        /// With the copy with ⌘C ([`COPY_FALLBACK_ENABLED`] on).
        fn with_copy_fallback(self) -> Self {
            self.copy_fallback.set(true);
            self
        }

        fn set_front(&self, id: &str, pid: i32) {
            *self.front.borrow_mut() = Some(FrontApp {
                id: id.to_string(),
                name: id.rsplit('.').next().unwrap_or(id).to_string(),
                pid,
            });
        }

        fn set_node(&self, id: u32, node: Node) {
            self.nodes.borrow_mut().insert(id, node);
        }

        fn set_focus(&self, pid: i32, id: u32) {
            self.focus.borrow_mut().insert(pid, id);
        }

        fn set_copying(&self, text: Option<&str>) {
            *self.copy_gives.borrow_mut() = text.map(str::to_string);
        }

        fn with_node<T>(&self, element: &El, f: impl FnOnce(&mut Node) -> T) -> Option<T> {
            self.nodes.borrow_mut().get_mut(&element.0).map(f)
        }

        fn record(&self, event: Ev) {
            self.events.borrow_mut().push(event);
        }

        fn events(&self) -> Vec<Ev> {
            self.events.borrow().clone()
        }

        fn count(&self, event: &Ev) -> usize {
            self.events.borrow().iter().filter(|e| *e == event).count()
        }

        fn pressed_copy(&self) -> bool {
            self.count(&Ev::PressedCopy) > 0
        }

        fn clipboard_now(&self) -> Option<String> {
            self.clipboard.borrow().1.clone()
        }
    }

    impl SelectionPlatform for Fake {
        type Element = El;
        type Saved = Option<String>;

        fn front_app(&self) -> Option<FrontApp> {
            self.front.borrow().clone()
        }

        fn secure_input(&self) -> bool {
            self.secure_input.get()
        }

        fn focused_element(&self, pid: i32) -> Option<El> {
            self.record(Ev::Focused(pid));
            let pending = *self.pending_focus.borrow();
            if let Some((waiting, id)) = pending.filter(|(waiting, _)| *waiting == pid) {
                match self.focus_delay.get() {
                    0 => {
                        self.set_focus(waiting, id);
                        *self.pending_focus.borrow_mut() = None;
                    }
                    left => self.focus_delay.set(left - 1),
                }
            }
            self.focus.borrow().get(&pid).map(|id| El(*id))
        }

        fn ask_for_tree(&self, pid: i32, enhanced: bool) {
            self.record(Ev::AskedForTree { pid, enhanced });
            if let Some(id) = self.focus_after_asking.borrow_mut().remove(&pid) {
                if self.focus_delay.get() == 0 {
                    self.set_focus(pid, id);
                } else {
                    *self.pending_focus.borrow_mut() = Some((pid, id));
                }
            }
        }

        fn reset_enhanced(&self, pid: i32) {
            self.record(Ev::ResetEnhanced(pid));
        }

        fn role(&self, element: &El) -> Option<String> {
            self.with_node(element, |n| n.role.map(str::to_string))
                .flatten()
        }

        fn subrole(&self, element: &El) -> Option<String> {
            self.with_node(element, |n| n.subrole.map(str::to_string))
                .flatten()
        }

        fn parent(&self, element: &El) -> Option<El> {
            self.with_node(element, |n| n.parent.map(El)).flatten()
        }

        fn selected_text(&self, element: &El) -> Option<String> {
            self.record(Ev::ReadSelectedText(element.0));
            self.with_node(element, |n| n.selected_text.clone())
                .flatten()
        }

        fn marker_text(&self, element: &El) -> Option<String> {
            self.record(Ev::ReadMarkers(element.0));
            self.with_node(element, |n| n.marker_text.clone()).flatten()
        }

        fn selected_range(&self, element: &El) -> Option<TextRange> {
            self.with_node(element, |n| n.range).flatten()
        }

        fn same_element(&self, a: &El, b: &El) -> bool {
            a == b
        }

        fn is_editable(&self, element: &El) -> bool {
            self.with_node(element, |n| n.editable).unwrap_or(false)
        }

        fn set_range(&self, element: &El, range: TextRange) -> bool {
            self.record(Ev::SetRange(element.0, range));
            self.with_node(element, |n| {
                if n.range_settable {
                    n.range = Some(range);
                    if range.length == 0 {
                        n.selected_text = Some(String::new());
                    }
                }
                n.range_settable
            })
            .unwrap_or(false)
        }

        fn collapse_markers(&self, element: &El) -> bool {
            self.record(Ev::CollapsedMarkers(element.0));
            self.with_node(element, |n| {
                if n.markers_settable {
                    n.marker_text = Some(String::new());
                }
                n.markers_settable
            })
            .unwrap_or(false)
        }

        fn modifiers_held(&self) -> bool {
            match self.held_checks.get() {
                0 => false,
                usize::MAX => true,
                left => {
                    self.held_checks.set(left - 1);
                    true
                }
            }
        }

        fn with_paste_lock(&self, run: &mut dyn FnMut()) -> bool {
            if self.paste_busy.get() {
                return false;
            }
            run();
            true
        }

        fn clipboard_count(&self) -> i64 {
            self.clipboard.borrow().0
        }

        fn save_clipboard(&self) -> Option<Option<String>> {
            self.record(Ev::SavedClipboard);
            Some(self.clipboard_now())
        }

        fn restore_clipboard(&self, saved: Option<String>) {
            self.record(Ev::RestoredClipboard);
            let mut clipboard = self.clipboard.borrow_mut();
            clipboard.0 += 1;
            clipboard.1 = saved;
        }

        fn clipboard_text(&self) -> Option<String> {
            let text = self.clipboard_now();
            if let Some(users) = self.user_copies_meanwhile.borrow_mut().take() {
                let mut clipboard = self.clipboard.borrow_mut();
                clipboard.0 += 1;
                clipboard.1 = Some(users);
            }
            text
        }

        fn copy_fallback(&self) -> bool {
            self.copy_fallback.get()
        }

        fn press_copy(&self) -> bool {
            self.record(Ev::PressedCopy);
            if self.held_checks.get() > 0 {
                self.copied_while_held.set(true);
            }
            if let Some(text) = self.copy_gives.borrow().clone() {
                let mut clipboard = self.clipboard.borrow_mut();
                clipboard.0 += 1;
                clipboard.1 = Some(text);
            }
            true
        }

        fn press_right_arrow(&self) -> bool {
            self.record(Ev::PressedArrow);
            true
        }

        fn pause(&self, _duration: Duration) {
            self.record(Ev::Paused);
        }
    }

    fn range(location: usize, length: usize) -> TextRange {
        TextRange { location, length }
    }

    /// A text field with `text` selected at 30, as TextEdit has it.
    fn selected(text: &str) -> Node {
        Node {
            role: Some("AXTextArea"),
            selected_text: Some(text.to_string()),
            range: Some(range(30, text.encode_utf16().count())),
            editable: true,
            range_settable: true,
            ..Node::default()
        }
    }

    fn textedit_with(text: &str) -> Fake {
        Fake::new()
            .in_front(TEXTEDIT, 10)
            .focus(10, 1)
            .node(1, selected(text))
    }

    /// VS Code: Accessibility says nothing is selected, whatever is. With
    /// the copy with ⌘C, which only reads it there.
    fn vscode() -> Fake {
        Fake::new()
            .with_copy_fallback()
            .in_front(VSCODE, 30)
            .focus(30, 1)
            .node(
                1,
                Node {
                    role: Some("AXTextArea"),
                    selected_text: Some(String::new()),
                    range: Some(range(0, 0)),
                    ..Node::default()
                },
            )
    }

    fn read_in(
        fake: &Fake,
        memory: &Memory,
        session: u64,
        copy_at_start: bool,
    ) -> Option<SelectedText> {
        memory.begin(session);
        read_selection(
            fake,
            &ReadRules {
                own_pid: OWN,
                excluded: &[],
                copy_at_start,
                still_wanted: &|| true,
            },
            memory,
            session,
        )
    }

    fn read(fake: &Fake) -> Option<SelectedText> {
        read_in(fake, &Memory::new(), 1, true)
    }

    fn anchored_element(selection: &SelectedText) -> Option<El> {
        selection
            .anchor
            .as_ref()?
            .handle
            .as_ref()?
            .get::<Anchored<El>>()?
            .element
    }

    fn look(fake: &Fake, selection: &SelectedText) -> CursorAtEnd {
        look_with(fake, selection.anchor.as_ref(), OWN)
    }

    fn collapse(fake: &Fake, selection: &SelectedText) -> Collapsed {
        collapse_with(fake, selection.anchor.as_ref(), OWN)
    }

    // --- Reading ---

    #[test]
    fn accessibility_gives_the_selected_text_first() {
        let fake = Fake::new().in_front(TEXTEDIT, 10).focus(10, 1).node(
            1,
            Node {
                marker_text: Some("something else".into()),
                ..selected("Zielwort")
            },
        );
        let selection = read(&fake).expect("a selection");
        assert_eq!(selection.text, "Zielwort");
        assert_eq!(selection.source, SelectionSource::Accessibility);
        assert_eq!(selection.app_id, TEXTEDIT);
        let anchor = selection.anchor.as_ref().expect("an anchor");
        assert_eq!(anchor.pid, 10);
        assert_eq!(anchor.range, Some(range(30, 8)));
        assert_eq!(anchored_element(&selection), Some(El(1)));
        assert_eq!(fake.count(&Ev::ReadMarkers(1)), 0, "{:?}", fake.events());
        assert!(!fake.pressed_copy());
    }

    #[test]
    fn an_empty_selected_text_falls_back_to_text_markers_on_the_element() {
        // Mail's draft: an empty AXSelectedText and no range; the markers
        // have it.
        let fake = Fake::new().in_front(MAIL, 11).focus(11, 1).node(
            1,
            Node {
                role: Some("AXWebArea"),
                selected_text: Some(String::new()),
                marker_text: Some("Zielwort".into()),
                ..Node::default()
            },
        );
        let selection = read(&fake).expect("a selection");
        assert_eq!(selection.text, "Zielwort");
        assert_eq!(selection.source, SelectionSource::TextMarkers);
        assert_eq!(selection.anchor.as_ref().and_then(|a| a.range), None);
        assert_eq!(anchored_element(&selection), Some(El(1)));
        assert!(!fake.pressed_copy());
    }

    #[test]
    fn text_markers_are_looked_for_on_the_web_area_above_the_element() {
        // A paragraph of a page in Safari: the focused element knows
        // nothing, its web area has the selection.
        let fake = Fake::new()
            .in_front(SAFARI, 12)
            .focus(12, 1)
            .node(
                1,
                Node {
                    role: Some("AXStaticText"),
                    parent: Some(2),
                    ..Node::default()
                },
            )
            .node(
                2,
                Node {
                    role: Some("AXGroup"),
                    parent: Some(3),
                    ..Node::default()
                },
            )
            .node(
                3,
                Node {
                    role: Some("AXWebArea"),
                    parent: Some(4),
                    selected_text: Some(String::new()),
                    marker_text: Some("ein Absatz".into()),
                    ..Node::default()
                },
            )
            .node(
                4,
                Node {
                    role: Some("AXScrollArea"),
                    ..Node::default()
                },
            );
        let selection = read(&fake).expect("a selection");
        assert_eq!(selection.text, "ein Absatz");
        assert_eq!(selection.source, SelectionSource::TextMarkers);
        assert_eq!(anchored_element(&selection), Some(El(3)));
        assert!(!fake.pressed_copy());
    }

    #[test]
    fn a_chromium_app_is_asked_for_its_tree_once_and_read_again() {
        let fake = Fake::new()
            .in_front(CHROME, 20)
            .focus_after_asking(20, 1)
            .node(1, selected("Zielwort"));
        let memory = Memory::new();
        let selection = read_in(&fake, &memory, 1, true).expect("a selection");
        assert_eq!(selection.text, "Zielwort");
        assert_eq!(selection.source, SelectionSource::Accessibility);
        assert_eq!(
            fake.count(&Ev::AskedForTree {
                pid: 20,
                enhanced: true
            }),
            1
        );
        // The tree went again: Chrome is not asked a second time.
        fake.focus.borrow_mut().clear();
        let _ = read_in(&fake, &memory, 2, true);
        let asked = fake
            .events()
            .iter()
            .filter(|e| matches!(e, Ev::AskedForTree { .. }))
            .count();
        assert_eq!(asked, 1, "{:?}", fake.events());
        // An Electron app is asked without the browsers' flag.
        let signal = Fake::new()
            .in_front(SIGNAL, 21)
            .focus_after_asking(21, 1)
            .node(1, selected("Hallo"));
        let selection = read_in(&signal, &memory, 3, true).expect("a selection");
        assert_eq!(selection.text, "Hallo");
        assert_eq!(
            signal.count(&Ev::AskedForTree {
                pid: 21,
                enhanced: false
            }),
            1
        );
    }

    #[test]
    fn vs_code_gets_no_tree_request_and_goes_straight_to_the_copy_keys() {
        let fake = vscode().copying(Some("fn main() {}"));
        let selection = read(&fake).expect("a selection");
        assert_eq!(selection.text, "fn main() {}");
        assert_eq!(selection.source, SelectionSource::CopyKeys);
        assert_eq!(selection.app_id, VSCODE);
        let anchor = selection.anchor.as_ref().expect("an anchor");
        assert_eq!(anchor.pid, 30);
        assert_eq!(anchor.range, None);
        let events = fake.events();
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, Ev::Focused(_) | Ev::AskedForTree { .. })),
            "{events:?}"
        );
        assert!(fake.pressed_copy());
    }

    #[test]
    fn the_copy_keys_come_only_when_accessibility_and_markers_give_nothing() {
        // Accessibility has it.
        let with_text = textedit_with("Zielwort").copying(Some("copied"));
        assert_eq!(read(&with_text).map(|s| s.text), Some("Zielwort".into()));
        assert!(!with_text.pressed_copy());
        // It says nothing is selected: the clipboard stays untouched.
        let caret = Fake::new()
            .in_front(TEXTEDIT, 10)
            .focus(10, 1)
            .node(
                1,
                Node {
                    role: Some("AXTextArea"),
                    selected_text: Some(String::new()),
                    range: Some(range(12, 0)),
                    ..Node::default()
                },
            )
            .copying(Some("copied"));
        assert!(read(&caret).is_none());
        assert_eq!(caret.count(&Ev::SavedClipboard), 0, "{:?}", caret.events());
        assert!(!caret.pressed_copy());
        // Neither answers: the copy keys.
        let silent = Fake::new()
            .with_copy_fallback()
            .in_front("com.example.notes", 13)
            .focus(13, 1)
            .node(
                1,
                Node {
                    role: Some("AXGroup"),
                    ..Node::default()
                },
            )
            .copying(Some("copied"));
        let selection = read(&silent).expect("a copied selection");
        assert_eq!(selection.text, "copied");
        assert_eq!(selection.source, SelectionSource::CopyKeys);
        // No element at all, even after asking for the tree: the copy keys.
        let without = Fake::new()
            .with_copy_fallback()
            .in_front("com.example.notes", 14)
            .copying(Some("copied"));
        assert_eq!(read(&without).map(|s| s.text), Some("copied".into()));
    }

    #[test]
    fn a_copy_that_left_the_change_count_alone_found_no_selection() {
        let fake = vscode().copying(None);
        assert!(read(&fake).is_none());
        assert!(fake.pressed_copy());
        assert_eq!(fake.count(&Ev::RestoredClipboard), 0);
        assert_eq!(
            *fake.clipboard.borrow(),
            (100, Some(USERS_CLIPBOARD.to_string()))
        );
    }

    #[test]
    fn the_clipboard_is_put_back_after_the_copy() {
        let fake = vscode().copying(Some("selected"));
        assert_eq!(read(&fake).map(|s| s.text), Some("selected".into()));
        assert_eq!(fake.clipboard_now(), Some(USERS_CLIPBOARD.to_string()));
        let events = fake.events();
        let at = |event: Ev| events.iter().position(|e| *e == event);
        let (saved, copied, restored) = (
            at(Ev::SavedClipboard),
            at(Ev::PressedCopy),
            at(Ev::RestoredClipboard),
        );
        assert!(
            saved.is_some() && saved < copied && copied < restored,
            "{events:?}"
        );
        assert_eq!(fake.count(&Ev::RestoredClipboard), 1);
    }

    #[test]
    fn a_clipboard_the_user_changed_meanwhile_is_left_alone() {
        let fake = vscode().copying(Some("selected"));
        *fake.user_copies_meanwhile.borrow_mut() = Some("the user's new copy".into());
        assert_eq!(read(&fake).map(|s| s.text), Some("selected".into()));
        assert_eq!(fake.count(&Ev::RestoredClipboard), 0);
        assert_eq!(fake.clipboard_now(), Some("the user's new copy".into()));
    }

    #[test]
    fn the_copy_keys_wait_until_the_start_keys_modifiers_are_up() {
        let fake = vscode().copying(Some("selected"));
        fake.held_checks.set(5);
        assert_eq!(read(&fake).map(|s| s.text), Some("selected".into()));
        let events = fake.events();
        let copied = events
            .iter()
            .position(|e| *e == Ev::PressedCopy)
            .expect("⌘C");
        let waited = events[..copied]
            .iter()
            .filter(|e| **e == Ev::Paused)
            .count();
        assert!(waited >= 5, "{events:?}");
    }

    /// A read in VS Code for recording 1 with `rules`' `still_wanted`.
    fn read_while(fake: &Fake, still_wanted: &dyn Fn() -> bool) -> Option<SelectedText> {
        let memory = Memory::new();
        memory.begin(1);
        read_selection(
            fake,
            &ReadRules {
                own_pid: OWN,
                excluded: &[],
                copy_at_start: true,
                still_wanted,
            },
            &memory,
            1,
        )
    }

    #[test]
    fn a_hold_shortcut_copies_once_its_keys_are_up() {
        // The review of 2026-11-30: a hold shortcut's modifiers stay down
        // the whole recording, far longer than the 400 ms the copy used to
        // wait (decision 3 of the night: wait while the recording waits).
        let fake = vscode().copying(Some("selected"));
        fake.held_checks.set(200);
        assert_eq!(
            read_while(&fake, &|| true).map(|s| s.text),
            Some("selected".into())
        );
        assert!(fake.pressed_copy());
        assert!(!fake.copied_while_held.get(), "never with a modifier down");
        assert_eq!(fake.clipboard_now(), Some(USERS_CLIPBOARD.to_string()));
    }

    #[test]
    fn held_modifiers_wait_as_long_as_the_recording_waits_and_never_copy() {
        // Held until the end of the recording took the read, or gave up.
        let fake = vscode().copying(Some("selected"));
        fake.held_checks.set(usize::MAX);
        let asked = Cell::new(0usize);
        let wanted = || {
            asked.set(asked.get() + 1);
            asked.get() < 300
        };
        assert!(read_while(&fake, &wanted).is_none());
        assert!(
            asked.get() >= 300,
            "it waited for the recording: {}",
            asked.get()
        );
        assert!(!fake.pressed_copy());
        assert_eq!(fake.count(&Ev::SavedClipboard), 0);
        assert_eq!(fake.clipboard_now(), Some(USERS_CLIPBOARD.to_string()));
    }

    #[test]
    fn the_copy_at_the_instruction_key_waits_for_its_modifiers() {
        let fake = vscode().copying(Some("selected"));
        let memory = Memory::new();
        assert!(read_in(&fake, &memory, 7, false).is_none());
        let plan = memory.cut_came(7).expect("the copy put off");
        // The instruction shortcut's modifiers, held a while.
        fake.held_checks.set(100);
        let selection = copy_with(&fake, &plan, &|| true).expect("a selection");
        assert_eq!(selection.text, "selected");
        assert!(!fake.copied_while_held.get());
        // A read no longer waited for gives up and copies nothing.
        let later = vscode().copying(Some("selected"));
        later.held_checks.set(usize::MAX);
        assert!(copy_with(&later, &plan, &|| false).is_none());
        assert!(!later.pressed_copy());
    }

    #[test]
    fn a_start_read_that_ends_late_leaves_the_copy_at_the_instruction_key_alone() {
        // The review of 2026-11-30: the start's read put the copy off, the
        // instruction key began it as a read of its own, and only then did
        // the start's read hand in its nothing.
        let fake = vscode().copying(Some("selected"));
        let slot = SelectionSlot::new();
        let memory = Memory::new();
        let start = slot.begin(5);
        memory.begin(5);
        let rules = ReadRules {
            own_pid: OWN,
            excluded: &[],
            copy_at_start: false,
            still_wanted: &|| slot.waiting_for(start),
        };
        assert!(read_selection(&fake, &rules, &memory, 5).is_none());
        let (copy, plan) = copy_after_cut(&slot, &memory, 5).expect("the copy put off");
        slot.finish(start, None);
        let selection = copy_with(&fake, &plan, &|| slot.waiting_for(copy));
        assert!(fake.pressed_copy(), "{:?}", fake.events());
        slot.finish(copy, selection);
        assert_eq!(
            slot.take(5, Duration::ZERO).map(|s| s.text),
            Some("selected".into())
        );
        // Nothing put off: no read begins.
        assert!(copy_after_cut(&slot, &memory, 5).is_none());
    }

    #[test]
    fn a_paste_under_way_skips_the_copy_keys() {
        let fake = vscode().copying(Some("selected"));
        fake.paste_busy.set(true);
        assert!(read(&fake).is_none());
        assert!(!fake.pressed_copy());
        assert_eq!(fake.clipboard_now(), Some(USERS_CLIPBOARD.to_string()));
    }

    #[test]
    fn no_copy_keys_once_the_recording_ended() {
        let fake = vscode().copying(Some("selected"));
        let memory = Memory::new();
        memory.begin(1);
        let rules = ReadRules {
            own_pid: OWN,
            excluded: &[],
            copy_at_start: true,
            still_wanted: &|| false,
        };
        assert!(read_selection(&fake, &rules, &memory, 1).is_none());
        assert!(!fake.pressed_copy());
        assert_eq!(fake.count(&Ev::RestoredClipboard), 0);
        assert_eq!(fake.clipboard_now(), Some(USERS_CLIPBOARD.to_string()));
    }

    #[test]
    fn an_excluded_app_is_not_read() {
        let fake = Fake::new()
            .in_front("com.1password.1password", 40)
            .focus(40, 1)
            .node(1, selected("hunter2"))
            .copying(Some("hunter2"));
        let excluded = danywhere_core::dictation_context::default_excluded_apps();
        let memory = Memory::new();
        let rules = ReadRules {
            own_pid: OWN,
            excluded: &excluded,
            copy_at_start: true,
            still_wanted: &|| true,
        };
        assert!(read_selection(&fake, &rules, &memory, 1).is_none());
        assert_eq!(fake.events(), vec![]);
    }

    #[test]
    fn secure_input_is_not_read() {
        let fake = textedit_with("Zielwort").copying(Some("Zielwort"));
        fake.secure_input.set(true);
        assert!(read(&fake).is_none());
        assert_eq!(fake.events(), vec![]);
    }

    #[test]
    fn a_secure_text_field_is_not_read() {
        for (role, subrole) in [
            ("AXTextField", Some("AXSecureTextField")),
            ("AXSecureTextField", None),
        ] {
            let fake = Fake::new()
                .in_front("com.example.bank", 41)
                .focus(41, 1)
                .node(
                    1,
                    Node {
                        role: Some(role),
                        subrole,
                        ..selected("hunter2")
                    },
                )
                .copying(Some("hunter2"));
            assert!(read(&fake).is_none(), "{role}");
            assert_eq!(fake.count(&Ev::ReadSelectedText(1)), 0, "{role}");
            assert!(!fake.pressed_copy(), "{role}");
        }
    }

    fn end(id: &str, send_context: bool) -> EndKey {
        EndKey {
            id: id.to_string(),
            name: String::new(),
            shortcut: "f13".to_string(),
            append_text: String::new(),
            send_context,
            post_processes: false,
            prompt_id: String::new(),
            send_collected_context: true,
        }
    }

    #[test]
    fn without_accessibility_only_the_mode_the_user_chose_reads() {
        let mut settings = get_default_settings();
        settings.post_process_mode = PostProcessMode::WithInstructionKey;
        settings.accessibility_skipped = false;
        settings.instruction_keys = vec![end("instruction", true)];
        let slot = SelectionSlot::new();
        // macOS doesn't grant it, and the user didn't choose to go without:
        // nothing reads.
        with_system_trusted(false, || assert!(begins(&slot, &settings, 1).is_none()));
        assert!(!slot.waiting(1));
        // The user went on without it: the input method and iTerm2's Apple
        // event read on macOS (`without_accessibility`), whatever macOS says.
        settings.accessibility_skipped = true;
        let on_mac = cfg!(target_os = "macos");
        with_system_trusted(false, || {
            assert_eq!(begins(&slot, &settings, 2).is_some(), on_mac)
        });
        assert_eq!(slot.waiting(2), on_mac);
    }

    #[test]
    fn danywhere_in_front_is_not_read() {
        let fake = Fake::new()
            .in_front("com.yaccob.danywhere", OWN)
            .focus(OWN, 1)
            .node(1, selected("a prompt"))
            .copying(Some("a prompt"));
        assert!(read(&fake).is_none());
        assert_eq!(fake.events(), vec![]);
    }

    #[test]
    fn iterm_gets_no_copy_keys() {
        // iTerm2 copies a selection when it is made; ⌘C there changes
        // nothing.
        let fake = Fake::new()
            .in_front(ITERM, 50)
            .focus(50, 1)
            .node(
                1,
                Node {
                    role: Some("AXTextArea"),
                    ..Node::default()
                },
            )
            .copying(Some("copied"));
        assert!(read(&fake).is_none());
        assert!(!fake.pressed_copy());
        assert_eq!(fake.count(&Ev::SavedClipboard), 0);
        // Its selection through Accessibility is read.
        let with_text = Fake::new()
            .in_front(ITERM, 50)
            .focus(50, 1)
            .node(1, selected("make: *** [all] Error 1"));
        assert_eq!(
            read(&with_text).map(|s| s.text),
            Some("make: *** [all] Error 1".into())
        );
    }

    // --- The cursor at the end ---

    #[test]
    fn the_start_selection_still_selected_is_the_same_selection() {
        let fake = textedit_with("Zielwort");
        let selection = read(&fake).expect("a selection");
        assert_eq!(look(&fake, &selection), CursorAtEnd::SameSelection);
        // Another text selected in the same field.
        fake.set_node(
            1,
            Node {
                range: Some(range(0, 6)),
                ..selected("Erstes")
            },
        );
        assert_eq!(look(&fake, &selection), CursorAtEnd::OtherSelection);
        // Another field focused, with a selection.
        fake.set_node(2, selected("Antwort"));
        fake.set_focus(10, 2);
        assert_eq!(look(&fake, &selection), CursorAtEnd::OtherSelection);
        // Another app in front, with a selection.
        fake.set_front(SAFARI, 12);
        fake.set_node(3, selected("Frage"));
        fake.set_focus(12, 3);
        assert_eq!(look(&fake, &selection), CursorAtEnd::OtherSelection);
    }

    #[test]
    fn a_moved_caret_is_elsewhere() {
        let fake = textedit_with("Zielwort");
        let selection = read(&fake).expect("a selection");
        fake.set_node(
            1,
            Node {
                selected_text: Some(String::new()),
                range: Some(range(12, 0)),
                ..selected("Zielwort")
            },
        );
        assert_eq!(look(&fake, &selection), CursorAtEnd::Caret);
        // An element that tells nothing: can't be told.
        fake.set_node(
            2,
            Node {
                role: Some("AXGroup"),
                ..Node::default()
            },
        );
        fake.set_focus(10, 2);
        assert_eq!(look(&fake, &selection), CursorAtEnd::Unknown);
        // No anchor: can't be told either.
        assert_eq!(look_with(&fake, None, OWN), CursorAtEnd::Unknown);
    }

    #[test]
    fn collapsing_sets_the_range_to_its_end() {
        let fake = textedit_with("Zielwort");
        let selection = read(&fake).expect("a selection");
        assert_eq!(look(&fake, &selection), CursorAtEnd::SameSelection);
        assert_eq!(collapse(&fake, &selection), Collapsed::ByRange);
        assert_eq!(
            fake.count(&Ev::SetRange(1, range(38, 0))),
            1,
            "{:?}",
            fake.events()
        );
        assert_eq!(fake.count(&Ev::PressedArrow), 0);
        // A selection made during the recording collapses too.
        fake.set_node(
            1,
            Node {
                range: Some(range(0, 6)),
                ..selected("Erstes")
            },
        );
        assert_eq!(look(&fake, &selection), CursorAtEnd::OtherSelection);
        assert_eq!(collapse(&fake, &selection), Collapsed::ByRange);
        assert_eq!(fake.count(&Ev::SetRange(1, range(6, 0))), 1);
        assert_eq!(fake.count(&Ev::PressedArrow), 0);
    }

    #[test]
    fn without_a_settable_range_text_markers_collapse_it() {
        // Mail's draft has no range.
        let fake = Fake::new().in_front(MAIL, 11).focus(11, 1).node(
            1,
            Node {
                role: Some("AXWebArea"),
                marker_text: Some("Zielwort".into()),
                markers_settable: true,
                editable: true,
                ..Node::default()
            },
        );
        let selection = read(&fake).expect("a selection");
        assert_eq!(look(&fake, &selection), CursorAtEnd::SameSelection);
        assert_eq!(collapse(&fake, &selection), Collapsed::ByTextMarkers);
        assert_eq!(fake.count(&Ev::CollapsedMarkers(1)), 1);
        assert_eq!(fake.count(&Ev::PressedArrow), 0);
    }

    #[test]
    fn the_arrow_key_only_in_an_editable_element_never_in_a_terminal() {
        let field = Node {
            range_settable: false,
            ..selected("Zielwort")
        };
        let in_app = |id: &str, pid: i32, node: Node| {
            Fake::new().in_front(id, pid).focus(pid, 1).node(1, node)
        };
        // Editable, but neither its range nor markers can be set: →.
        let fake = in_app(TEXTEDIT, 10, field.clone());
        let selection = read(&fake).expect("a selection");
        assert_eq!(look(&fake, &selection), CursorAtEnd::SameSelection);
        assert_eq!(collapse(&fake, &selection), Collapsed::ByArrowKey);
        assert_eq!(fake.count(&Ev::PressedArrow), 1);
        // Not editable (a page's text): no key.
        let page = in_app(
            TEXTEDIT,
            10,
            Node {
                editable: false,
                ..field.clone()
            },
        );
        let selection = read(&page).expect("a selection");
        assert_eq!(look(&page, &selection), CursorAtEnd::SameSelection);
        assert_eq!(collapse(&page, &selection), Collapsed::NotPossible);
        assert_eq!(page.count(&Ev::PressedArrow), 0);
        // A terminal: never.
        let terminal = in_app(ITERM, 50, field.clone());
        let selection = read(&terminal).expect("a selection");
        assert_eq!(look(&terminal, &selection), CursorAtEnd::SameSelection);
        assert_eq!(collapse(&terminal, &selection), Collapsed::NotPossible);
        assert_eq!(terminal.count(&Ev::PressedArrow), 0);
        // Another selection: only by its range, never the key.
        let other = in_app(TEXTEDIT, 10, field.clone());
        let selection = read(&other).expect("a selection");
        other.set_node(
            1,
            Node {
                range: Some(range(0, 6)),
                ..Node {
                    range_settable: false,
                    ..selected("Erstes")
                }
            },
        );
        assert_eq!(look(&other, &selection), CursorAtEnd::OtherSelection);
        assert_eq!(collapse(&other, &selection), Collapsed::NotPossible);
        assert_eq!(other.count(&Ev::PressedArrow), 0);
        // A modifier still held (⇧→ would extend it, ⌥→ jump a word).
        let held = in_app(TEXTEDIT, 10, field);
        let selection = read(&held).expect("a selection");
        assert_eq!(look(&held, &selection), CursorAtEnd::SameSelection);
        held.held_checks.set(usize::MAX);
        assert_eq!(collapse(&held, &selection), Collapsed::NotPossible);
        assert_eq!(held.count(&Ev::PressedArrow), 0);
    }

    #[test]
    fn a_copied_selection_still_there_is_collapsed_by_the_arrow_key() {
        let fake = vscode().copying(Some("let x = 1;"));
        let selection = read(&fake).expect("a selection");
        assert_eq!(selection.source, SelectionSource::CopyKeys);
        // At the end ⌘C copies the same text: it is still selected.
        assert_eq!(look(&fake, &selection), CursorAtEnd::SameSelection);
        assert_eq!(fake.count(&Ev::PressedCopy), 2);
        assert_eq!(fake.count(&Ev::RestoredClipboard), 2);
        assert_eq!(fake.clipboard_now(), Some(USERS_CLIPBOARD.to_string()));
        assert_eq!(collapse(&fake, &selection), Collapsed::ByArrowKey);
        assert_eq!(fake.count(&Ev::PressedArrow), 1);
    }

    #[test]
    fn a_copied_selection_gone_is_left_alone() {
        let fake = vscode().copying(Some("let x = 1;"));
        let selection = read(&fake).expect("a selection");
        // Nothing is selected any more: ⌘C copies nothing.
        fake.set_copying(None);
        assert_eq!(look(&fake, &selection), CursorAtEnd::Caret);
        assert_eq!(collapse(&fake, &selection), Collapsed::NotPossible);
        assert_eq!(fake.count(&Ev::PressedArrow), 0);
        // Another app in front: nothing is copied there.
        let copies = fake.count(&Ev::PressedCopy);
        fake.set_front(TEXTEDIT, 10);
        assert_eq!(look(&fake, &selection), CursorAtEnd::Unknown);
        assert_eq!(fake.count(&Ev::PressedCopy), copies);
        assert_eq!(fake.clipboard_now(), Some(USERS_CLIPBOARD.to_string()));
    }

    #[test]
    fn another_copied_selection_is_collapsed_by_the_arrow_key_too_but_never_in_a_terminal() {
        // Decision 1: a dictation sent with context never replaces a
        // selection, also one made during the recording.
        let fake = vscode().copying(Some("let x = 1;"));
        let selection = read(&fake).expect("a selection");
        fake.set_copying(Some("let y = 2;"));
        assert_eq!(look(&fake, &selection), CursorAtEnd::OtherSelection);
        assert_eq!(collapse(&fake, &selection), Collapsed::ByArrowKey);
        assert_eq!(fake.count(&Ev::PressedArrow), 1);
        assert_eq!(fake.clipboard_now(), Some(USERS_CLIPBOARD.to_string()));
        // A terminal whose selection only ⌘C gave: never →.
        let terminal = Fake::new()
            .with_copy_fallback()
            .in_front("com.apple.Terminal", 51)
            .focus(51, 1)
            .node(
                1,
                Node {
                    role: Some("AXTextArea"),
                    ..Node::default()
                },
            )
            .copying(Some("make: *** [all] Error 1"));
        let selection = read(&terminal).expect("a copied selection");
        assert_eq!(selection.source, SelectionSource::CopyKeys);
        terminal.set_copying(Some("make: Nothing to be done"));
        assert_eq!(look(&terminal, &selection), CursorAtEnd::OtherSelection);
        assert_eq!(collapse(&terminal, &selection), Collapsed::NotPossible);
        assert_eq!(terminal.count(&Ev::PressedArrow), 0);
    }

    #[test]
    fn a_collapse_without_a_look_first_looks_itself() {
        // A collapse nobody looked before (the flow looks first since
        // 2026-12-05, also for a cut rework; `before_insert`); → still needs
        // to know that the selection of the start is there.
        let fake = vscode().copying(Some("let x = 1;"));
        let selection = read(&fake).expect("a selection");
        assert_eq!(collapse(&fake, &selection), Collapsed::ByArrowKey);
        assert_eq!(fake.count(&Ev::PressedCopy), 2);
        let field = Fake::new().in_front(TEXTEDIT, 10).focus(10, 1).node(
            1,
            Node {
                range_settable: false,
                ..selected("Zielwort")
            },
        );
        let selection = read(&field).expect("a selection");
        assert_eq!(collapse(&field, &selection), Collapsed::ByArrowKey);
    }

    // --- Without the copy with ⌘C (0.7.0) ---

    #[test]
    fn without_the_copy_fallback_no_copy_keys_come_at_the_start() {
        // VS Code, an app that tells nothing, and one without an element.
        let without = |fake: Fake| {
            fake.copy_fallback.set(false);
            fake
        };
        for fake in [
            without(vscode().copying(Some("selected"))),
            Fake::new()
                .in_front("com.example.notes", 13)
                .focus(13, 1)
                .node(
                    1,
                    Node {
                        role: Some("AXGroup"),
                        ..Node::default()
                    },
                )
                .copying(Some("copied")),
            Fake::new()
                .in_front("com.example.notes", 14)
                .copying(Some("copied")),
        ] {
            assert!(read(&fake).is_none(), "{:?}", fake.events());
            assert!(!fake.pressed_copy());
            assert_eq!(fake.count(&Ev::SavedClipboard), 0);
            assert_eq!(fake.clipboard_now(), Some(USERS_CLIPBOARD.to_string()));
        }
        // Nothing is put off for an instruction shortcut either.
        let fake = without(vscode().copying(Some("selected")));
        let memory = Memory::new();
        assert!(read_in(&fake, &memory, 7, false).is_none());
        assert!(memory.cut_came(7).is_none(), "nothing put off");
        // A plan from before copies nothing.
        let plan = CopyPlan {
            app: fake.front_app().expect("VS Code"),
        };
        assert!(copy_with(&fake, &plan, &|| true).is_none());
        assert!(!fake.pressed_copy());
        // Accessibility still reads.
        assert_eq!(
            read(&textedit_with("Zielwort")).map(|s| s.text),
            Some("Zielwort".into())
        );
    }

    #[test]
    fn without_the_copy_fallback_the_end_copies_nothing_again() {
        let fake = vscode().copying(Some("let x = 1;"));
        let selection = read(&fake).expect("a copied selection");
        assert_eq!(fake.count(&Ev::PressedCopy), 1);
        fake.copy_fallback.set(false);
        assert_eq!(look(&fake, &selection), CursorAtEnd::Unknown);
        assert_eq!(collapse(&fake, &selection), Collapsed::NotPossible);
        assert_eq!(fake.count(&Ev::PressedCopy), 1, "{:?}", fake.events());
        assert_eq!(fake.count(&Ev::PressedArrow), 0);
    }

    // --- Chrome in Dev, 2026-11-30 ---

    #[test]
    fn a_chromium_browser_gets_two_seconds_to_build_its_tree_before_the_copy_keys() {
        // Dev's log: asked for its tree, then ⌘C 522 ms later; the
        // measurement needed 1.5 to 2 s after AXEnhancedUserInterface.
        let fake = chrome_asked_for_its_tree().copying(Some("copied"));
        fake.focus_delay.set(15);
        let selection = read(&fake).expect("a selection");
        assert_eq!(selection.text, "Zielwort");
        assert_eq!(selection.source, SelectionSource::Accessibility);
        assert!(!fake.pressed_copy(), "{:?}", fake.events());
    }

    #[test]
    fn the_wait_for_a_browsers_tree_ends_when_the_recording_no_longer_waits() {
        let fake = chrome_asked_for_its_tree().copying(Some("copied"));
        fake.focus_delay.set(usize::MAX);
        let asked = Cell::new(0usize);
        let wanted = || {
            asked.set(asked.get() + 1);
            asked.get() < 3
        };
        assert!(read_while(&fake, &wanted).is_none());
        assert!(!fake.pressed_copy(), "{:?}", fake.events());
        assert!(fake.count(&Ev::Paused) <= 3, "{:?}", fake.events());
    }

    #[test]
    fn the_arrow_waits_up_to_a_second_for_a_modifier_to_go_up() {
        // Dev's log: "a modifier key is still held; no →" at the end.
        let fake = Fake::new().in_front(TEXTEDIT, 10).focus(10, 1).node(
            1,
            Node {
                range_settable: false,
                ..selected("Zielwort")
            },
        );
        let selection = read(&fake).expect("a selection");
        assert_eq!(look(&fake, &selection), CursorAtEnd::SameSelection);
        fake.held_checks.set(30);
        assert_eq!(collapse(&fake, &selection), Collapsed::ByArrowKey);
    }

    #[test]
    fn the_app_of_the_selection_is_told_by_its_process() {
        let fake = textedit_with("Zielwort");
        let selection = read(&fake).expect("a selection");
        assert!(same_app_with(&fake, selection.anchor.as_ref()));
        fake.set_front(SAFARI, 12);
        assert!(!same_app_with(&fake, selection.anchor.as_ref()));
        assert!(!same_app_with(&fake, None));
    }

    // --- A browser's enhanced flag back off (review of 2026-11-30) ---

    fn chrome_asked_for_its_tree() -> Fake {
        Fake::new()
            .in_front(CHROME, 20)
            .focus_after_asking(20, 1)
            .node(1, selected("Zielwort"))
    }

    #[test]
    fn a_chromium_browser_gets_its_enhanced_flag_back_once_the_dictation_is_done() {
        let fake = chrome_asked_for_its_tree();
        let memory = Memory::new();
        assert!(read_in(&fake, &memory, 1, true).is_some());
        assert!(memory.has_enhanced(Some(1)));
        restore_with(&fake, &memory, Some(1));
        assert_eq!(fake.count(&Ev::ResetEnhanced(20)), 1, "{:?}", fake.events());
        assert!(!memory.has_enhanced(None));
        // Once.
        restore_with(&fake, &memory, Some(1));
        assert_eq!(fake.count(&Ev::ResetEnhanced(20)), 1);
        // Its tree may go with it: the next dictation asks again.
        fake.focus.borrow_mut().clear();
        fake.focus_after_asking.borrow_mut().insert(20, 1);
        assert!(read_in(&fake, &memory, 2, true).is_some());
        let enhanced = Ev::AskedForTree {
            pid: 20,
            enhanced: true,
        };
        assert_eq!(fake.count(&enhanced), 2, "{:?}", fake.events());
    }

    #[test]
    fn an_electron_app_keeps_its_manual_flag() {
        let fake = Fake::new()
            .in_front(SIGNAL, 21)
            .focus_after_asking(21, 1)
            .node(1, selected("Hallo"));
        let memory = Memory::new();
        assert!(read_in(&fake, &memory, 3, true).is_some());
        assert!(!memory.has_enhanced(None));
        restore_with(&fake, &memory, Some(3));
        restore_with(&fake, &memory, None);
        assert_eq!(fake.count(&Ev::ResetEnhanced(21)), 0);
        // Asked once, as before.
        fake.focus.borrow_mut().clear();
        let _ = read_in(&fake, &memory, 4, true);
        let asked = fake
            .events()
            .iter()
            .filter(|e| matches!(e, Ev::AskedForTree { .. }))
            .count();
        assert_eq!(asked, 1);
    }

    #[test]
    fn a_newer_dictation_in_the_same_browser_takes_its_flag_over() {
        // The older dictation's text goes in while the newer one reads the
        // browser: switched off only when the newer one is done.
        let fake = chrome_asked_for_its_tree();
        let memory = Memory::new();
        assert!(read_in(&fake, &memory, 5, true).is_some());
        assert!(read_in(&fake, &memory, 6, true).is_some());
        restore_with(&fake, &memory, Some(5));
        assert_eq!(fake.count(&Ev::ResetEnhanced(20)), 0);
        assert!(memory.has_enhanced(Some(6)));
        // Escape: every one goes back off.
        restore_with(&fake, &memory, None);
        assert_eq!(fake.count(&Ev::ResetEnhanced(20)), 1);
    }

    // --- The copy put off for an instruction shortcut (decision 2) ---

    #[test]
    fn without_an_end_that_sends_it_the_copy_waits_for_the_instruction_key() {
        let fake = vscode().copying(Some("selected"));
        let memory = Memory::new();
        assert!(read_in(&fake, &memory, 7, false).is_none());
        assert!(!fake.pressed_copy(), "the clipboard only when needed");
        let plan = memory.cut_came(7).expect("the copy put off");
        let selection = copy_with(&fake, &plan, &|| true).expect("a selection");
        assert_eq!(selection.text, "selected");
        assert_eq!(selection.source, SelectionSource::CopyKeys);
        // Once.
        assert!(memory.cut_came(7).is_none());
    }

    #[test]
    fn an_instruction_key_during_the_read_lets_the_copy_come_at_once() {
        let memory = Memory::new();
        memory.begin(8);
        assert!(memory.cut_came(8).is_none(), "nothing put off yet");
        let fake = vscode().copying(Some("selected"));
        let rules = ReadRules {
            own_pid: OWN,
            excluded: &[],
            copy_at_start: false,
            still_wanted: &|| true,
        };
        let selection = read_selection(&fake, &rules, &memory, 8).expect("a selection");
        assert_eq!(selection.text, "selected");
        assert!(fake.pressed_copy());
    }

    #[test]
    fn a_recording_done_with_its_selection_gets_no_put_off_copy() {
        let fake = vscode().copying(Some("selected"));
        let memory = Memory::new();
        assert!(read_in(&fake, &memory, 13, false).is_none());
        memory.discard_session(13);
        assert!(memory.cut_came(13).is_none(), "the copy is forgotten");
        // Another recording's copy stays.
        assert!(read_in(&fake, &memory, 14, false).is_none());
        memory.discard_session(13);
        assert!(memory.cut_came(14).is_some());
        assert!(!fake.pressed_copy());
    }

    #[test]
    fn a_put_off_copy_comes_only_for_its_recording_and_while_its_app_is_in_front() {
        let fake = vscode().copying(Some("selected"));
        let memory = Memory::new();
        // A newer recording began.
        assert!(read_in(&fake, &memory, 9, false).is_none());
        memory.begin(10);
        assert!(memory.cut_came(9).is_none());
        // Escape.
        assert!(read_in(&fake, &memory, 11, false).is_none());
        memory.discard();
        assert!(memory.cut_came(11).is_none());
        // Another app in front by the time the instruction key comes.
        assert!(read_in(&fake, &memory, 12, false).is_none());
        let plan = memory.cut_came(12).expect("the copy put off");
        fake.set_front(TEXTEDIT, 10);
        assert!(copy_with(&fake, &plan, &|| true).is_none());
        assert!(!fake.pressed_copy());
    }

    // --- Linux ---

    #[test]
    fn an_unchanged_primary_since_the_last_dictation_is_not_taken_again() {
        let memory = PrimaryMemory::new();
        assert!(memory.is_new("a highlight"));
        assert!(!memory.is_new("a highlight"), "the same as last time");
        assert!(memory.is_new("another one"));
        assert!(memory.is_new("a highlight"), "changed since");
    }
}
