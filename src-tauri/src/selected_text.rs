//! DanyWhere: the text selected in the application in front when a
//! dictation starts, as context for its post-processing, or as the text a
//! spoken instruction alone reworks (user, 2026-11-29; ROADMAP
//! "Post-processing: the selected text as context", sidecar notes
//! `2026-11-29_2235_markierung-als-kontext` and
//! `2026-11-29_2350_markierung-als-kontext-umsetzung`).
//!
//! A recording starts reading the selection on a thread of its own
//! ([`begin_read`], only when [`wanted`]); its end takes what was read
//! ([`take`]). The selection goes along only with "Send Context" and
//! post-processing ([`selection_use`]), and is never replaced by a text
//! it only went along with ([`before_insert`]). This module holds the types
//! every part shares and the decisions without the app; the reading and the
//! cursor are the platforms' (`reader`, `macos`, `linux`), History's columns
//! are in `history`.

mod reader;
mod without_accessibility;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
mod linux;

pub(crate) mod history;

use std::any::Any;
use std::fmt;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;

use crate::settings::AppSettings;

/// At most this many characters of a selection go along; a longer one is
/// cut ([`SelectedText::truncated`]).
pub const CHAR_LIMIT: usize = 8000;

/// How long the end of a recording waits for a read still under way.
pub const TAKE_LIMIT: Duration = Duration::from_millis(1000);

/// Where a selection was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SelectionSource {
    /// The focused element's `AXSelectedText` (macOS).
    Accessibility,
    /// The text markers of the element or of the web area above it (macOS:
    /// Safari, Mail, Chromium).
    TextMarkers,
    /// A copy with ⌘C, the clipboard put back afterwards.
    CopyKeys,
    /// The primary selection (Linux).
    Primary,
    /// The focused field's selection through DanyWhere's input method,
    /// without Accessibility (`without_accessibility`).
    InputMethod,
    /// iTerm2's session variable `selection`, by Apple event, without
    /// Accessibility.
    AppleEvent,
}

/// A range of text in UTF-16 code units, as `AXSelectedTextRange` has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextRange {
    pub location: usize,
    pub length: usize,
}

/// What a platform keeps of the element a selection was read from, to find
/// it again when the text goes in (macOS: the retained `AXUIElementRef` and
/// its text markers). Opaque here: the platform puts a type of its own in
/// ([`AnchorHandle::new`]) and takes it out again ([`AnchorHandle::get`]);
/// that type releases what it holds when the last clone goes.
#[derive(Clone)]
pub(crate) struct AnchorHandle(Arc<dyn Any + Send + Sync>);

impl AnchorHandle {
    pub(crate) fn new<T: Any + Send + Sync>(handle: T) -> Self {
        Self(Arc::new(handle))
    }

    /// The platform's handle, if it is a `T`.
    pub(crate) fn get<T: Any>(&self) -> Option<&T> {
        self.0.downcast_ref()
    }
}

impl fmt::Debug for AnchorHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AnchorHandle(..)")
    }
}

/// Where a selection was, to tell at the end whether it is still selected.
#[derive(Debug, Clone)]
pub struct SelectionAnchor {
    /// The application's process.
    pub pid: i32,
    /// The selected range; `None` where the application gives none (Mail,
    /// a copy with ⌘C, Linux).
    pub range: Option<TextRange>,
    /// The platform's handle on the element; `None` in tests.
    pub(crate) handle: Option<AnchorHandle>,
}

/// A selection as read when a recording started.
#[derive(Debug, Clone)]
pub struct SelectedText {
    /// At most [`CHAR_LIMIT`] characters, cut at a character boundary.
    pub text: String,
    /// Its length in characters before it was cut (the overlay's count).
    pub chars: usize,
    /// It was longer than [`CHAR_LIMIT`].
    pub truncated: bool,
    // Read where selections are read (the read's log, the reader).
    #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
    pub source: SelectionSource,
    /// The application it was selected in.
    #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
    pub app_id: String,
    pub app_name: String,
    pub anchor: Option<SelectionAnchor>,
}

impl SelectedText {
    /// The selection `raw` read from `source` in application `app` (id,
    /// name), cut to [`CHAR_LIMIT`] characters; `None` when it is blank.
    pub fn new(
        raw: &str,
        source: SelectionSource,
        app: (&str, &str),
        anchor: Option<SelectionAnchor>,
    ) -> Option<Self> {
        if raw.trim().is_empty() {
            return None;
        }
        let chars = raw.chars().count();
        // Cut after CHAR_LIMIT characters, never inside one.
        let text = match raw.char_indices().nth(CHAR_LIMIT) {
            Some((cut, _)) => raw[..cut].to_string(),
            None => raw.to_string(),
        };
        Some(Self {
            text,
            chars,
            truncated: chars > CHAR_LIMIT,
            source,
            app_id: app.0.to_string(),
            app_name: app.1.to_string(),
            anchor,
        })
    }

    /// A selection `text` in TextEdit, read through Accessibility, at
    /// `range`.
    #[cfg(test)]
    pub fn for_test(text: &str, range: Option<TextRange>) -> Self {
        Self::new(
            text,
            SelectionSource::Accessibility,
            ("com.apple.TextEdit", "TextEdit"),
            Some(SelectionAnchor {
                pid: 4242,
                range,
                handle: None,
            }),
        )
        .expect("a test selection has text")
    }
}

/// What a post-processing does with the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SelectionUse {
    /// It goes along as context for the dictation.
    Context,
    /// It is the text to work on: the dictation is a spoken instruction
    /// alone, and the result replaces the selection.
    Rework,
}

/// What a dictation does with a selection read at its start: nothing
/// without "Send Context" (`sends`); with it, the selection is reworked when
/// `transcript` is blank and a `spoken_instruction` was heard, and goes
/// along as context otherwise.
pub fn selection_use(
    sends: bool,
    transcript: &str,
    spoken_instruction: Option<&str>,
) -> Option<SelectionUse> {
    if !sends {
        return None;
    }
    let instruction_alone = transcript.trim().is_empty()
        && crate::prompt_frame::spoken_instruction_text(spoken_instruction).is_some();
    Some(if instruction_alone {
        SelectionUse::Rework
    } else {
        SelectionUse::Context
    })
}

/// Where the cursor is when the text goes in, compared with the selection
/// read at the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorAtEnd {
    /// The selection of the start is still selected.
    SameSelection,
    /// Another text is selected.
    OtherSelection,
    /// Nothing is selected: a caret.
    Caret,
    /// Can't be told.
    #[default]
    Unknown,
}

/// What happens to the cursor before the text goes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeforeInsert {
    /// Nothing: the text goes where the cursor is, replacing a selection.
    Nothing,
    /// The selection collapses to its end, so the text goes after it.
    CollapseToEnd,
}

/// Whether the selection collapses before the text goes in, for a
/// selection `used` as it was (`None`: none went along), `truncated` or
/// not, with the cursor `at_end`. A selection that went along as context is
/// never replaced; a reworked one is, unless the model saw only part of it.
pub fn before_insert(
    used: Option<SelectionUse>,
    truncated: bool,
    at_end: CursorAtEnd,
) -> BeforeInsert {
    match used {
        // As before the selection went along: the text replaces it.
        None => BeforeInsert::Nothing,
        Some(SelectionUse::Context) => match at_end {
            CursorAtEnd::SameSelection | CursorAtEnd::OtherSelection => BeforeInsert::CollapseToEnd,
            CursorAtEnd::Caret | CursorAtEnd::Unknown => BeforeInsert::Nothing,
        },
        // The result replaces the selection; where the cursor moved, it
        // goes there and the original stays.
        Some(SelectionUse::Rework) if !truncated => BeforeInsert::Nothing,
        Some(SelectionUse::Rework) => BeforeInsert::CollapseToEnd,
    }
}

/// Whether the text may go in where the cursor is now, for a selection
/// `used` as it was, with the cursor `at_end`, in the application the
/// selection was read in or not (`same_app`), once collapsing gave
/// `collapsed` (`None`: none was tried). With context, the user's selection
/// is never replaced in its application (coordinator, 2026-11-30): unless
/// nothing is selected there or the selection was collapsed, the text waits
/// on the clipboard. Another application in front, and a rework, as before.
pub fn may_insert(
    used: SelectionUse,
    at_end: CursorAtEnd,
    same_app: bool,
    collapsed: Option<Collapsed>,
) -> bool {
    match used {
        SelectionUse::Rework => true,
        SelectionUse::Context if !same_app => true,
        SelectionUse::Context => match at_end {
            CursorAtEnd::Caret => true,
            CursorAtEnd::SameSelection | CursorAtEnd::OtherSelection => {
                collapsed.is_some_and(|collapsed| collapsed != Collapsed::NotPossible)
            }
            CursorAtEnd::Unknown => false,
        },
    }
}

/// How a selection was collapsed to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Collapsed {
    /// `AXSelectedTextRange` set to the range's end.
    #[default]
    ByRange,
    /// The text markers set to the range's end.
    ByTextMarkers,
    /// The → key.
    ByArrowKey,
    NotPossible,
}

/// What the text's insertion needs to know of the selection that went
/// along.
#[derive(Debug, Clone)]
pub struct Placement {
    pub used: SelectionUse,
    pub truncated: bool,
    pub anchor: Option<SelectionAnchor>,
    /// Where it was read from: without Accessibility
    /// ([`Placement::read_without_accessibility`]) the cursor can't be
    /// looked at, and the input method places the text.
    pub source: SelectionSource,
}

impl Placement {
    /// It was read without Accessibility (the input method, an Apple event).
    pub fn read_without_accessibility(&self) -> bool {
        matches!(
            self.source,
            SelectionSource::InputMethod | SelectionSource::AppleEvent
        )
    }

    /// Whether the input method puts the text right after the field's
    /// selection rather than over it: for context, which is never replaced,
    /// and for a rework the model saw only part of (`before_insert`).
    pub fn insert_after_selection(&self) -> bool {
        match self.used {
            SelectionUse::Context => true,
            SelectionUse::Rework => self.truncated,
        }
    }
}

/// Whether a recording with `settings` (the dictation's,
/// `app_profiles::dictation_settings`) reads the selection at its start:
/// some end, hold or instruction shortcut sends context, some dictation can
/// post-process (`app_profiles::post_processing_reachable`), and DanyWhere
/// may read other applications (`AccessibilityState::can_read_windows`) or
/// runs without Accessibility as the user chose, where its input method and
/// an Apple event to iTerm2 read the selection (`without_accessibility`).
/// For now only on macOS: Linux's primary selection would go out without
/// the checks for excluded applications and password fields macOS has (it
/// tells no application in front), so it is switched off there for 0.7.0
/// and its code stays (review of 2026-11-30); Windows reads nothing yet.
pub fn wanted(settings: &AppSettings) -> bool {
    wanted_on(std::env::consts::OS, settings)
}

/// [`wanted`] on the system `os` (`std::env::consts::OS`).
fn wanted_on(os: &str, settings: &AppSettings) -> bool {
    if os != "macos" {
        return false;
    }
    let some_end_sends_context = settings
        .end_keys
        .iter()
        .chain(&settings.hold_keys)
        .chain(&settings.instruction_keys)
        .any(|end| end.send_context);
    // macOS is asked last, and only when the rest says yes. Without
    // Accessibility, as the user chose it, the input method and iTerm2's
    // Apple event read it (`without_accessibility`).
    let access = crate::accessibility::state(settings);
    some_end_sends_context
        && crate::app_profiles::post_processing_reachable(settings)
        && (access.runs_without_accessibility() || access.can_read_windows())
}

/// What the slot knows of a recording's read.
#[derive(Debug)]
enum Read {
    /// Under way.
    Reading,
    /// Done: the selection, if there was one.
    Done(Option<SelectedText>),
    /// The end of the recording took it, or gave up waiting for it.
    Taken,
}

/// One read of a recording's selection: its `session`, and the read's
/// number, since a recording may read twice (at its start, and the copy
/// put off for an instruction shortcut, [`cut_came`]): an older read that
/// ends late can't end the newer one (review of 2026-11-30).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadId {
    pub session: u64,
    read: u64,
}

/// The slot's state: how many reads began, and the newest one.
#[derive(Debug)]
struct SlotState {
    reads: u64,
    current: Option<(ReadId, Read)>,
}

/// One read per recording, handed from the reading thread to the end of the
/// recording (`window_capture::CaptureSlot`). Once taken, or given up on, a
/// read is no longer waited for ([`waiting`](Self::waiting)), so a late
/// read sends no ⌘C and its result is dropped. A newer read of the same
/// recording replaces an older one ([`ReadId`]).
pub struct SelectionSlot {
    state: Mutex<SlotState>,
    ready: Condvar,
}

impl SelectionSlot {
    pub const fn new() -> Self {
        Self {
            state: Mutex::new(SlotState {
                reads: 0,
                current: None,
            }),
            ready: Condvar::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SlotState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A read for `session` has started; replaces any older one, of this
    /// recording too.
    pub fn begin(&self, session: u64) -> ReadId {
        let mut state = self.lock();
        state.reads += 1;
        let id = ReadId {
            session,
            read: state.reads,
        };
        state.current = Some((id, Read::Reading));
        self.ready.notify_all();
        id
    }

    /// The read `id` is done; ignored when a newer one began or it was
    /// taken already. Only where selections are read.
    #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
    pub fn finish(&self, id: ReadId, selection: Option<SelectedText>) {
        let mut state = self.lock();
        if let Some((current, read @ Read::Reading)) = state.current.as_mut() {
            if *current == id {
                *read = Read::Done(selection);
                self.ready.notify_all();
            }
        }
    }

    /// The selection read for `session`, waiting up to `wait` for a read
    /// still under way. `None` when there was none, it took too long, or it
    /// was taken already. Either way the read is taken: no longer waited
    /// for.
    pub fn take(&self, session: u64, wait: Duration) -> Option<SelectedText> {
        let deadline = Instant::now() + wait;
        let mut state = self.lock();
        loop {
            match state.current.as_mut() {
                Some((current, _)) if current.session != session => return None,
                None | Some((_, Read::Taken)) => return None,
                Some((_, read @ Read::Done(_))) => {
                    return match std::mem::replace(read, Read::Taken) {
                        Read::Done(selection) => selection,
                        _ => None,
                    };
                }
                Some((_, read @ Read::Reading)) => {
                    let now = Instant::now();
                    if now >= deadline {
                        *read = Read::Taken;
                        return None;
                    }
                    state = self
                        .ready
                        .wait_timeout(state, deadline - now)
                        .unwrap_or_else(|e| e.into_inner())
                        .0;
                }
            }
        }
    }

    /// Whether a read for `session` is still waited for.
    #[cfg(test)]
    pub fn waiting(&self, session: u64) -> bool {
        matches!(&self.lock().current, Some((current, Read::Reading)) if current.session == session)
    }

    /// Whether the read `id` is still waited for: checked before every ⌘C,
    /// and before the overlay shows it. Only where selections are read.
    #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
    pub fn waiting_for(&self, id: ReadId) -> bool {
        matches!(&self.lock().current, Some((current, Read::Reading)) if *current == id)
    }

    /// Forgets any read: Escape, or a start that failed.
    pub fn discard(&self) {
        self.lock().current = None;
        self.ready.notify_all();
    }

    /// Forgets the read of `session`, if the slot holds it: no longer
    /// waited for, so no late ⌘C comes, and its result is dropped. A newer
    /// recording's read stays.
    pub fn discard_session(&self, session: u64) {
        let mut state = self.lock();
        if let Some((current, read)) = state.current.as_mut() {
            if current.session == session {
                *read = Read::Taken;
                self.ready.notify_all();
            }
        }
    }
}

static SLOT: SelectionSlot = SelectionSlot::new();

/// macOS: the applications asked for their tree, and a copy put off for an
/// instruction shortcut (`reader::Memory`).
#[cfg(target_os = "macos")]
static MEMORY: reader::Memory = reader::Memory::new();

// The app's side: the platforms do the reading (`reader` over `macos`,
// `linux`); Windows reads nothing yet.

/// Starts reading the selection for the recording `session` with its
/// `settings`, unless it isn't [`wanted`]; `sends`: the end the recording is
/// expected to take sends context (`StartPlan::sends_context`), so a copy
/// with ⌘C may come at once.
pub fn begin_read(app: &AppHandle, settings: &AppSettings, session: u64, sends: bool) {
    let Some(id) = reader::begins(&SLOT, settings, session) else {
        return;
    };
    #[cfg(target_os = "macos")]
    if !crate::accessibility::state(settings).can_read_windows() {
        // Without Accessibility (`wanted`): the input method and iTerm2's
        // Apple event.
        let excluded = settings.dictation_context.excluded_apps.clone();
        let platform = macos::FieldMac {
            field_reads: crate::delivery::inserts_through_input_method(
                settings,
                crate::input_method::current().added(),
            ),
        };
        let _ = sends;
        spawn_read(app, id, move || {
            without_accessibility::read(&platform, std::process::id() as i32, &excluded)
        });
        return;
    }
    #[cfg(target_os = "macos")]
    {
        macos::remember_app(app);
        MEMORY.begin(session);
        let excluded = settings.dictation_context.excluded_apps.clone();
        spawn_read(app, id, move || {
            let rules = reader::ReadRules {
                own_pid: std::process::id() as i32,
                excluded: &excluded,
                copy_at_start: sends,
                still_wanted: &|| SLOT.waiting_for(id),
            };
            reader::read_selection(&macos::MacPlatform::new(), &rules, &MEMORY, session)
        });
    }
    #[cfg(target_os = "linux")]
    {
        let _ = sends;
        spawn_read(app, id, linux::read);
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = (app, sends, id);
}

/// Runs `read` on a thread of its own and hands its selection to the end of
/// the recording as the read `id`, and to the overlay while the recording
/// still waits for it.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn spawn_read(
    app: &AppHandle,
    id: ReadId,
    read: impl FnOnce() -> Option<SelectedText> + Send + 'static,
) {
    let app = app.clone();
    std::thread::Builder::new()
        .name("selection-read".into())
        .spawn(move || {
            let started = Instant::now();
            let selection = read();
            log::debug!(
                "Selection read in {:?}: {}",
                started.elapsed(),
                match &selection {
                    Some(s) => format!(
                        "{} characters{} from {} by {:?}",
                        s.chars,
                        if s.truncated { " (cut)" } else { "" },
                        s.app_id,
                        s.source
                    ),
                    None => "none".to_string(),
                }
            );
            deliver(&app, id, selection);
        })
        .map_err(|e| {
            log::warn!("Could not start the selection read: {e}");
            SLOT.finish(id, None);
        })
        .ok();
}

/// Hands `selection` to its recording as the read `id`; the overlay shows
/// it while that recording is in progress and still waits for this read.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn deliver(app: &AppHandle, id: ReadId, selection: Option<SelectedText>) {
    let shown = selection
        .as_ref()
        .map(|s| crate::overlay::DictationSelection {
            chars: s.chars,
            truncated: s.truncated,
        });
    let waited_for = SLOT.waiting_for(id);
    SLOT.finish(id, selection);
    if waited_for && shown.is_some() && crate::actions::current_recording_session() == id.session {
        crate::overlay::set_dictation_selection(app, shown);
    }
}

/// An instruction shortcut cut the recording `session`: a copy with ⌘C put
/// off at the start comes now, while the same application is in front, as
/// a read of its own that the start's read, should it end late, can't end
/// (`reader::copy_after_cut`).
pub fn cut_came(session: u64) {
    #[cfg(target_os = "macos")]
    {
        let Some(app) = macos::app() else {
            return;
        };
        let Some((id, plan)) = reader::copy_after_cut(&SLOT, &MEMORY, session) else {
            return;
        };
        spawn_read(&app, id, move || {
            reader::copy_with(&macos::MacPlatform::new(), &plan, &|| SLOT.waiting_for(id))
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = session;
}

/// Forgets the read of the recording in progress: Escape, or a start that
/// failed, so no late ⌘C comes.
pub fn discard() {
    SLOT.discard();
    #[cfg(target_os = "macos")]
    {
        MEMORY.discard();
        restore_apps(None);
    }
}

/// The recording `session` is done with its selection
/// (`dictation_flow::ports::Session::discard_selection`): a read nobody took
/// is no longer waited for, so no late ⌘C comes, and a copy put off for an
/// instruction shortcut is forgotten. A newer recording's read stays.
pub fn done_with(session: u64) {
    SLOT.discard_session(session);
    #[cfg(target_os = "macos")]
    {
        MEMORY.discard_session(session);
        restore_apps(Some(session));
    }
}

/// macOS: the Chromium browsers whose `AXEnhancedUserInterface` DanyWhere
/// switched on for the recording `session` (`None`: any) get it back off
/// (`reader::restore_with`), on a thread of its own: an AX call may wait
/// for its app.
#[cfg(target_os = "macos")]
fn restore_apps(session: Option<u64>) {
    if !MEMORY.has_enhanced(session) {
        return;
    }
    std::thread::Builder::new()
        .name("selection-restore".into())
        .spawn(move || reader::restore_with(&macos::MacPlatform::new(), &MEMORY, session))
        .map_err(|e| log::warn!("Could not switch the browser's accessibility flag back off: {e}"))
        .ok();
}

/// The selection read for the recording `session`, once read; waits up to
/// [`TAKE_LIMIT`].
pub fn take(session: u64) -> Option<SelectedText> {
    SLOT.take(session, TAKE_LIMIT)
}

/// Where the cursor is now, compared with the selection at `anchor`. A
/// selection copied with ⌘C is copied again to tell (decision 4 of the
/// plan), so ask only when the answer matters (`before_insert`: a selection
/// that went along as context). Linux and Windows: [`CursorAtEnd::Unknown`].
pub fn cursor_at_end(anchor: Option<&SelectionAnchor>) -> CursorAtEnd {
    #[cfg(target_os = "macos")]
    {
        let at_end = reader::look_with(
            &macos::MacPlatform::new(),
            anchor,
            std::process::id() as i32,
        );
        log::debug!("Selection: the cursor at the end: {at_end:?}");
        at_end
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = anchor;
        CursorAtEnd::Unknown
    }
}

/// Collapses the selection where the cursor is now to its end, so the text
/// goes after it; after [`cursor_at_end`], whose answer says whether → may
/// be pressed. Linux and Windows: [`Collapsed::NotPossible`].
pub fn collapse_to_end(app: &AppHandle, anchor: Option<&SelectionAnchor>) -> Collapsed {
    #[cfg(target_os = "macos")]
    {
        macos::remember_app(app);
        let collapsed = reader::collapse_with(
            &macos::MacPlatform::new(),
            anchor,
            std::process::id() as i32,
        );
        log::debug!("Selection: collapsed to its end: {collapsed:?}");
        collapsed
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, anchor);
        Collapsed::NotPossible
    }
}

/// Whether the application the selection at `anchor` was read in is in
/// front now; `false` without an anchor, and off macOS.
pub fn read_app_in_front(anchor: Option<&SelectionAnchor>) -> bool {
    #[cfg(target_os = "macos")]
    {
        reader::same_app_with(&macos::MacPlatform::new(), anchor)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = anchor;
        false
    }
}

/// A selection as History keeps it with its entry, when it went along.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct EntrySelection {
    /// The text as sent, at most [`CHAR_LIMIT`] characters.
    pub text: String,
    /// Its length in characters before it was cut.
    pub chars: u32,
    pub truncated: bool,
    /// The application it was selected in.
    pub app_name: Option<String>,
    /// When it left the computer (Unix seconds); `None` while it hasn't.
    pub sent_at: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::testing::with_system_trusted;
    use crate::end_keys::EndKey;
    use crate::settings::{get_default_settings, PostProcessMode};

    fn read(raw: &str) -> Option<SelectedText> {
        SelectedText::new(
            raw,
            SelectionSource::Accessibility,
            ("com.apple.TextEdit", "TextEdit"),
            None,
        )
    }

    // --- SelectedText::new ---

    #[test]
    fn a_selection_longer_than_the_limit_is_cut_at_a_character_boundary_and_says_so() {
        // Two bytes a character: a cut by bytes would split one.
        let long = "ä".repeat(CHAR_LIMIT + 1);
        let selection = read(&long).expect("a selection");
        assert_eq!(selection.text.chars().count(), CHAR_LIMIT);
        assert_eq!(selection.text, "ä".repeat(CHAR_LIMIT));
        assert_eq!(selection.chars, CHAR_LIMIT + 1);
        assert!(selection.truncated);
        // Exactly the limit isn't cut.
        let exact = read(&"ä".repeat(CHAR_LIMIT)).expect("a selection");
        assert_eq!(exact.chars, CHAR_LIMIT);
        assert!(!exact.truncated);
        // A short one goes as it is, with its spaces.
        let short = read(" Hallo Welt\n").expect("a selection");
        assert_eq!(short.text, " Hallo Welt\n");
        assert_eq!(short.chars, 12);
        assert!(!short.truncated);
    }

    #[test]
    fn a_blank_selection_is_none() {
        for blank in ["", " ", "\n\t "] {
            assert!(read(blank).is_none(), "{blank:?}");
        }
    }

    // --- selection_use ---

    #[test]
    fn without_send_context_the_selection_takes_no_part() {
        assert_eq!(selection_use(false, "a dictation", None), None);
        assert_eq!(selection_use(false, "", Some("translate it")), None);
        assert_eq!(selection_use(false, "", None), None);
    }

    #[test]
    fn a_dictation_with_text_uses_the_selection_as_context() {
        assert_eq!(
            selection_use(true, "a dictation", None),
            Some(SelectionUse::Context)
        );
        assert_eq!(
            selection_use(true, "a dictation", Some("make it formal")),
            Some(SelectionUse::Context)
        );
        // Without text and without an instruction there is nothing to
        // rework.
        assert_eq!(selection_use(true, "", None), Some(SelectionUse::Context));
        assert_eq!(
            selection_use(true, "", Some("  ")),
            Some(SelectionUse::Context)
        );
    }

    #[test]
    fn an_instruction_alone_reworks_the_selection() {
        assert_eq!(
            selection_use(true, "", Some("translate it into Polish")),
            Some(SelectionUse::Rework)
        );
        assert_eq!(
            selection_use(true, " \n", Some("translate it into Polish")),
            Some(SelectionUse::Rework)
        );
    }

    // --- before_insert ---

    const CURSORS: [CursorAtEnd; 4] = [
        CursorAtEnd::SameSelection,
        CursorAtEnd::OtherSelection,
        CursorAtEnd::Caret,
        CursorAtEnd::Unknown,
    ];

    #[test]
    fn before_insert_never_replaces_a_selection_sent_as_context() {
        for truncated in [false, true] {
            for (at_end, expected) in [
                (CursorAtEnd::SameSelection, BeforeInsert::CollapseToEnd),
                (CursorAtEnd::OtherSelection, BeforeInsert::CollapseToEnd),
                (CursorAtEnd::Caret, BeforeInsert::Nothing),
                (CursorAtEnd::Unknown, BeforeInsert::Nothing),
            ] {
                assert_eq!(
                    before_insert(Some(SelectionUse::Context), truncated, at_end),
                    expected,
                    "{at_end:?}, truncated {truncated}"
                );
            }
        }
    }

    #[test]
    fn a_reworked_selection_is_replaced_unless_it_was_cut() {
        for at_end in CURSORS {
            assert_eq!(
                before_insert(Some(SelectionUse::Rework), false, at_end),
                BeforeInsert::Nothing,
                "{at_end:?}"
            );
            // The model saw only part of it.
            assert_eq!(
                before_insert(Some(SelectionUse::Rework), true, at_end),
                BeforeInsert::CollapseToEnd,
                "{at_end:?}, cut"
            );
        }
    }

    #[test]
    fn an_end_without_context_leaves_the_cursor_alone() {
        for truncated in [false, true] {
            for at_end in CURSORS {
                assert_eq!(
                    before_insert(None, truncated, at_end),
                    BeforeInsert::Nothing,
                    "{at_end:?}, truncated {truncated}"
                );
            }
        }
    }

    #[test]
    fn with_context_the_selection_is_never_replaced_in_its_application() {
        use CursorAtEnd::*;
        use SelectionUse::*;
        let collapsed = [
            Collapsed::ByRange,
            Collapsed::ByTextMarkers,
            Collapsed::ByArrowKey,
        ];
        // In its application: only once collapsed, or with nothing selected.
        for done in collapsed {
            assert!(may_insert(Context, SameSelection, true, Some(done)));
            assert!(may_insert(Context, OtherSelection, true, Some(done)));
        }
        for at_end in [SameSelection, OtherSelection] {
            assert!(
                !may_insert(Context, at_end, true, Some(Collapsed::NotPossible)),
                "{at_end:?}"
            );
        }
        assert!(!may_insert(Context, Unknown, true, None), "can't be told");
        assert!(may_insert(Context, Caret, true, None));
        // Another application in front: as before.
        for at_end in CURSORS {
            assert!(may_insert(Context, at_end, false, None), "{at_end:?}");
            assert!(
                may_insert(Context, at_end, false, Some(Collapsed::NotPossible)),
                "{at_end:?}"
            );
        }
        // A rework replaces on purpose.
        for at_end in CURSORS {
            for done in [None, Some(Collapsed::NotPossible)] {
                assert!(may_insert(Rework, at_end, true, done), "{at_end:?}");
            }
        }
    }

    // --- SelectionSlot ---

    fn text_of(selection: Option<SelectedText>) -> Option<String> {
        selection.map(|selection| selection.text)
    }

    #[test]
    fn the_slot_hands_a_read_to_its_own_session_only() {
        let slot = SelectionSlot::new();
        let one = slot.begin(1);
        let two = slot.begin(2);
        // The older session's read comes late: it doesn't count.
        slot.finish(one, read("old"));
        assert!(!slot.waiting(1));
        assert!(slot.waiting(2));
        slot.finish(two, read("new"));
        assert_eq!(text_of(slot.take(1, Duration::ZERO)), None);
        assert_eq!(text_of(slot.take(2, Duration::ZERO)), Some("new".into()));
        // Taken once.
        assert_eq!(text_of(slot.take(2, Duration::ZERO)), None);
    }

    #[test]
    fn taking_waits_for_a_read_under_way() {
        let slot = Arc::new(SelectionSlot::new());
        let id = slot.begin(3);
        let writer = Arc::clone(&slot);
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            writer.finish(id, read("later"));
        });
        assert_eq!(
            text_of(slot.take(3, Duration::from_secs(2))),
            Some("later".into())
        );
        handle.join().unwrap();
    }

    #[test]
    fn a_read_that_never_began_is_none_at_once() {
        let slot = SelectionSlot::new();
        let started = Instant::now();
        assert!(slot.take(5, Duration::from_secs(5)).is_none());
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(!slot.waiting(5));
    }

    #[test]
    fn a_taken_read_is_no_longer_waiting() {
        // Given up on: the end didn't wait longer.
        let slot = SelectionSlot::new();
        let four = slot.begin(4);
        assert!(slot.waiting(4));
        assert!(slot.waiting_for(four));
        assert!(slot.take(4, Duration::ZERO).is_none());
        assert!(!slot.waiting(4), "no ⌘C after the end gave up");
        assert!(!slot.waiting_for(four));
        // Its late result is dropped.
        slot.finish(four, read("too late"));
        assert!(slot.take(4, Duration::ZERO).is_none());
        // Taken: done.
        let six = slot.begin(6);
        slot.finish(six, read("in time"));
        assert!(!slot.waiting(6), "done is not waiting");
        assert_eq!(
            text_of(slot.take(6, Duration::ZERO)),
            Some("in time".into())
        );
        assert!(!slot.waiting(6));
        // Discarded.
        let seven = slot.begin(7);
        slot.discard();
        assert!(!slot.waiting(7));
        slot.finish(seven, read("cancelled"));
        assert!(slot.take(7, Duration::ZERO).is_none());
    }

    #[test]
    fn a_recording_done_with_its_selection_leaves_no_read_waiting() {
        // The review of 2026-11-30: a read nobody took stayed waited for,
        // so its ⌘C could still come after the dictation ended.
        let slot = SelectionSlot::new();
        let read_one = slot.begin(1);
        slot.discard_session(1);
        assert!(!slot.waiting(1));
        assert!(!slot.waiting_for(read_one), "no ⌘C any more");
        slot.finish(read_one, read("too late"));
        assert!(slot.take(1, Duration::ZERO).is_none(), "its result dropped");
        // Done after a newer recording began: that one's read stays.
        let _old = slot.begin(2);
        let newer = slot.begin(3);
        slot.discard_session(2);
        assert!(slot.waiting_for(newer));
        slot.finish(newer, read("newer"));
        assert_eq!(text_of(slot.take(3, Duration::ZERO)), Some("newer".into()));
        // Done after the take: nothing changes.
        let taken = slot.begin(4);
        slot.finish(taken, read("taken"));
        assert_eq!(text_of(slot.take(4, Duration::ZERO)), Some("taken".into()));
        slot.discard_session(4);
        assert!(slot.take(4, Duration::ZERO).is_none());
    }

    #[test]
    fn a_newer_read_of_the_same_recording_is_not_ended_by_the_older_one() {
        // The review of 2026-11-30: the start's read hands in its nothing
        // after the instruction key began the copy put off for it.
        let slot = SelectionSlot::new();
        let start = slot.begin(8);
        let copy = slot.begin(8);
        assert_ne!(start, copy);
        slot.finish(start, None);
        assert!(slot.waiting(8), "the copy is still waited for");
        assert!(slot.waiting_for(copy));
        assert!(!slot.waiting_for(start), "the start's read is done with");
        slot.finish(copy, read("copied"));
        assert_eq!(text_of(slot.take(8, Duration::ZERO)), Some("copied".into()));
        // Also when the start's read found something, late: the copy wins.
        let start = slot.begin(9);
        let copy = slot.begin(9);
        slot.finish(start, read("stale"));
        slot.finish(copy, read("copied"));
        assert_eq!(text_of(slot.take(9, Duration::ZERO)), Some("copied".into()));
    }

    // --- wanted ---

    fn end(id: &str, send_context: bool) -> EndKey {
        EndKey {
            id: id.to_string(),
            name: String::new(),
            shortcut: "f13".to_string(),
            append_text: String::new(),
            send_context,
        }
    }

    /// Default settings that post-process with an instruction shortcut,
    /// with Accessibility, where no end sends context.
    fn without_context() -> AppSettings {
        let mut settings = get_default_settings();
        settings.post_process_mode = PostProcessMode::WithInstructionKey;
        settings.accessibility_skipped = false;
        settings.end_keys = vec![end("end", false)];
        settings.hold_keys = vec![end("hold", false)];
        settings.instruction_keys = vec![end("instruction", false)];
        settings
    }

    /// On a Mac.
    fn on_mac(settings: &AppSettings) -> bool {
        wanted_on("macos", settings)
    }

    #[test]
    fn the_selection_is_read_only_with_accessibility_post_processing_and_an_end_that_sends_context()
    {
        with_system_trusted(true, || {
            assert!(!on_mac(&without_context()), "no end sends context");
            // Any of the three lists' entries.
            let lists: [fn(&mut AppSettings) -> &mut Vec<EndKey>; 3] = [
                |settings| &mut settings.end_keys,
                |settings| &mut settings.hold_keys,
                |settings| &mut settings.instruction_keys,
            ];
            for (index, list) in lists.into_iter().enumerate() {
                let mut settings = without_context();
                list(&mut settings).push(end("talking", true));
                assert!(on_mac(&settings), "list {index}");
            }
            let mut sending = without_context();
            sending.instruction_keys = vec![end("instruction", true)];
            // Without post-processing.
            let mut never = sending.clone();
            never.post_process_mode = PostProcessMode::Never;
            assert!(!on_mac(&never), "never post-processes");
            // Without Accessibility, as the user chose it: the input method
            // and iTerm2's Apple event read it (`without_accessibility`).
            let mut skipped = sending.clone();
            skipped.accessibility_skipped = true;
            assert!(on_mac(&skipped), "continued without Accessibility");
        });
        // macOS doesn't grant it.
        with_system_trusted(false, || {
            let mut sending = without_context();
            sending.instruction_keys = vec![end("instruction", true)];
            assert!(!on_mac(&sending), "not trusted");
        });
    }

    #[test]
    fn the_selection_is_read_on_macos_only_for_now() {
        // The review of 2026-11-30: Linux's primary selection would go out
        // without the checks for excluded apps and password fields that
        // macOS has; switched off for this release (decision 7 of the
        // night), its code stays.
        with_system_trusted(true, || {
            let mut sending = without_context();
            sending.instruction_keys = vec![end("instruction", true)];
            assert!(on_mac(&sending));
            for os in ["linux", "windows", "freebsd"] {
                assert!(!wanted_on(os, &sending), "{os}");
            }
            // This system: as its name says.
            assert_eq!(wanted(&sending), cfg!(target_os = "macos"));
        });
    }
}
