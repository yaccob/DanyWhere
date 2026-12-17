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
//! post-processing (`text_selection::selection_use`), and is never replaced
//! by a text it only went along with (`text_selection::before_insert`). The
//! types every part shares and the decisions without the app are the core's
//! (`text_selection`); the reading and the cursor are the platforms'
//! (`reader`, `macos`, `linux`), History's columns are in danywhere-storage's
//! `selection_history`.

// Only macOS reads on request through Accessibility (Linux takes the
// primary selection, `crate::primary_selection`); elsewhere its logic runs
// in tests alone.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod on_request;
mod reader;
mod without_accessibility;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::{focused_role_of, modifier_keys_held, FocusedAxWindow};

#[cfg(target_os = "linux")]
mod linux;

// Windows reads on request through UI Automation (`uia`), with the
// clipboard as its way out; the parts without the platform run in every
// system's tests.
#[cfg_attr(not(windows), allow(dead_code))]
mod clipboard_way;
#[cfg_attr(not(windows), allow(dead_code))]
mod edit_range;
#[cfg(windows)]
mod uia;
#[cfg_attr(not(windows), allow(dead_code))]
mod within;

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::platform_host::Host;

use danywhere_core::settings::AppSettings;

// DanyWhere: the values and decisions of a selection, in the core since
// the dictation ports were cleaned (`text_selection`).
use danywhere_core::text_selection::{
    Collapsed, CursorAtEnd, SelectedText, SelectionAnchor, TAKE_LIMIT,
};

/// Whether a recording with `settings` (the dictation's, its profile's
/// values over the stored ones) reads the selection at its start; never
/// now ([`wanted_on`]). Before, it did when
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

/// [`wanted`] on the system `os` (`std::env::consts::OS`). Never now: a
/// dictation and a spoken instruction no longer look at what is selected
/// (`danywhere_core::text_selection::LOOKED_AT_BY_DICTATION`); every read
/// for a recording begins here ([`reader::begins`]), without Accessibility
/// too, and the copy after an instruction's cut ([`cut_came`]) only follows
/// a read that began. What it leaves unused goes with the old way.
fn wanted_on(os: &str, settings: &AppSettings) -> bool {
    if !danywhere_core::text_selection::LOOKED_AT_BY_DICTATION || os != "macos" {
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
        && danywhere_core::app_profiles::post_processing_reachable(settings)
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

impl Default for SelectionSlot {
    fn default() -> Self {
        Self::new()
    }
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
pub fn begin_read(host: &Host, settings: &AppSettings, session: u64, sends: bool) {
    let Some(id) = reader::begins(&SLOT, settings, session) else {
        return;
    };
    #[cfg(target_os = "macos")]
    if !crate::accessibility::state(settings).can_read_windows() {
        // Without Accessibility (`wanted`): the input method and iTerm2's
        // Apple event.
        let excluded = settings.dictation_context.excluded_apps.clone();
        let platform = macos::FieldMac {
            field_reads: danywhere_core::delivery::inserts_through_input_method(
                settings,
                crate::input_method::current().added(),
            ),
        };
        let _ = sends;
        spawn_read(host, id, move || {
            without_accessibility::read(&platform, std::process::id() as i32, &excluded)
        });
        return;
    }
    #[cfg(target_os = "macos")]
    {
        macos::remember_host(host);
        MEMORY.begin(session);
        let excluded = settings.dictation_context.excluded_apps.clone();
        spawn_read(host, id, move || {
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
        spawn_read(host, id, linux::read);
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = (host, sends, id);
}

/// Runs `read` on a thread of its own and hands its selection to the end of
/// the recording as the read `id`, and to the overlay while the recording
/// still waits for it.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn spawn_read(
    host: &Host,
    id: ReadId,
    read: impl FnOnce() -> Option<SelectedText> + Send + 'static,
) {
    let host = host.clone();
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
            deliver(&*host, id, selection);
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
fn deliver(
    host: &dyn crate::platform_host::PlatformHost,
    id: ReadId,
    selection: Option<SelectedText>,
) {
    let shown = selection
        .as_ref()
        .map(|s| danywhere_core::overlay_look::DictationSelection {
            chars: s.chars,
            truncated: s.truncated,
        });
    let waited_for = SLOT.waiting_for(id);
    SLOT.finish(id, selection);
    if waited_for && shown.is_some() {
        host.show_read_selection(id.session, shown);
    }
}

/// An instruction shortcut cut the recording `session`: a copy with ⌘C put
/// off at the start comes now, while the same application is in front, as
/// a read of its own that the start's read, should it end late, can't end
/// (`reader::copy_after_cut`).
pub fn cut_came(session: u64) {
    #[cfg(target_os = "macos")]
    {
        let Some(host) = macos::host() else {
            return;
        };
        let Some((id, plan)) = reader::copy_after_cut(&SLOT, &MEMORY, session) else {
            return;
        };
        spawn_read(&host, id, move || {
            reader::copy_with(&macos::MacPlatform::new(), &plan, &|| SLOT.waiting_for(id))
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = session;
}

/// The selection of the application in front, read now on request for the
/// collected context (`danywhere_core::selection_request`): through
/// Accessibility only, never with a key press or the clipboard. Blocks the
/// calling thread for up to [`on_request::ANSWER_LIMIT`] (6.3 s) when the
/// application doesn't answer or builds its tree late, so it belongs on a
/// thread of its own, never the main thread. It remembers which
/// applications it asked (`selection_request::patience`) and notes a
/// browser's flag it switched on in a file ([`on_request::SwitchedOn`]),
/// so that [`RequestedSelection::put_back`] switches it off at the app's end
/// and at the next start after a crash. macOS reads through Accessibility;
/// Windows reads through UI Automation
/// (`danywhere_core::selection_request::automation`, `uia`) on a thread of
/// its own given up after [`on_request::ANSWER_LIMIT`], and takes the
/// clipboard where the application gives nothing and another program put
/// the text there since the last piece
/// ([`RequestedSelection::watching_clipboard`]); Linux takes the primary
/// selection ([`crate::primary_selection::on_request`]).
pub struct RequestedSelection {
    state: std::sync::Arc<on_request::RequestState>,
    /// What DanyWhere's own window said it has selected last.
    own_window: OwnWindowSelection,
    /// What earlier requests learnt of the applications (Windows; macOS
    /// keeps its own in `state`).
    #[cfg_attr(not(windows), allow(dead_code))]
    asked: std::sync::Arc<Mutex<danywhere_core::selection_request::patience::AskedApps>>,
    /// The clipboard as the way out, with the host it is read through
    /// (Windows only).
    #[cfg_attr(not(windows), allow(dead_code))]
    clipboard: Option<(Host, std::sync::Arc<clipboard_way::ClipboardWay>)>,
    /// The reading threads, and how many hang (Windows).
    #[cfg_attr(not(windows), allow(dead_code))]
    readers: within::Readers,
}

/// The program that holds the clipboard now: the process of its owner
/// window (`PlatformHost::clipboard_owner`).
#[cfg(windows)]
pub fn clipboard_owner() -> danywhere_core::selection_request::automation::ClipboardOwner {
    uia::clipboard_owner()
}

/// The text DanyWhere's own window has selected last, as the window tells
/// (the command `note_own_selection`), kept as a hash: on Wayland, which
/// names no selection's owner, it tells a selection in DanyWhere's own
/// window from another program's
/// (`danywhere_core::selection_request::primary::PrimaryPort::own_window_selected`).
/// The window tells only a selection that isn't empty, since the system's
/// selection stays when the window's is gone.
#[derive(Default)]
pub struct OwnWindowSelection(std::sync::Mutex<Option<u64>>);

impl OwnWindowSelection {
    /// The window has `text` selected now; white space alone is no
    /// selection and changes nothing.
    pub fn note(&self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(hash_of(text));
    }

    /// A read of the system's selection brought `text`: where it isn't what
    /// the window said, the person selected elsewhere since, and the
    /// window's word is forgotten, so the same text selected later in
    /// another program is theirs. The window tells its selection again when
    /// it changes there.
    pub fn seen(&self, text: &str) {
        let mut noted = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if noted.is_some_and(|hash| hash != hash_of(text)) {
            *noted = None;
        }
    }

    /// Whether `text` is what the window said it has selected last.
    pub fn holds(&self, text: &str) -> bool {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) == Some(hash_of(text))
    }
}

fn hash_of(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// The file in the app's data folder that notes a browser's
/// `AXEnhancedUserInterface` a request switched on, until it is off again.
pub const SWITCHED_ON_FILE: &str = "browser_accessibility.txt";

impl RequestedSelection {
    /// Noting a browser's flag in `note` (none: in memory only).
    pub fn new(note: Option<std::path::PathBuf>) -> Self {
        #[cfg(target_os = "macos")]
        let held: Box<dyn Fn(i32) -> bool + Send + Sync> =
            Box::new(|pid| MEMORY.holds_enhanced_of(pid));
        #[cfg(not(target_os = "macos"))]
        let held: Box<dyn Fn(i32) -> bool + Send + Sync> = Box::new(|_| false);
        Self {
            state: std::sync::Arc::new(on_request::RequestState::new(
                on_request::SwitchedOn::new(note),
                held,
            )),
            own_window: OwnWindowSelection::default(),
            asked: Default::default(),
            clipboard: None,
            readers: Default::default(),
        }
    }

    /// Takes the clipboard as the way out where the system's reader does
    /// (Windows), watched through `host` from now on; elsewhere nothing
    /// changes, and DanyWhere's writes to the clipboard aren't counted.
    pub fn watching_clipboard(self, host: Host) -> Self {
        #[cfg(windows)]
        {
            let way = std::sync::Arc::new(clipboard_way::ClipboardWay::start(host.as_ref()));
            Self {
                clipboard: Some((host, way)),
                ..self
            }
        }
        #[cfg(not(windows))]
        {
            let _ = host;
            self
        }
    }

    /// DanyWhere's own window has `text` selected now
    /// ([`OwnWindowSelection`]).
    pub fn note_own_window_selection(&self, text: &str) {
        self.own_window.note(text);
    }

    /// Switches off every browser flag a request holds now or a run before
    /// left noted, in each process still running as that browser; at the
    /// start (after a crash) and at the end (`closing`: none goes on after
    /// it). Waits for the applications, so not on the main thread at the
    /// start; at the end it is the last thing done.
    pub fn put_back(&self, closing: bool) {
        if !self.holds_any() {
            // Nothing to switch off; at the end, none may go on after it.
            self.state.switched.put_back(&|_| None, &|_| {}, closing);
            return;
        }
        #[cfg(target_os = "macos")]
        {
            use reader::SelectionPlatform;
            let platform = macos::MacPlatform::new();
            self.state.switched.put_back(
                &macos::app_id_of,
                &|pid| platform.reset_enhanced(pid),
                closing,
            );
        }
        #[cfg(not(target_os = "macos"))]
        self.state.switched.put_back(&|_| None, &|_| {}, closing);
    }
}

impl RequestedSelection {
    /// Whether a browser's flag is noted as on, by this run or one before.
    pub fn holds_any(&self) -> bool {
        self.state.switched.any()
    }
}

impl danywhere_core::selection_request::SelectionOnRequest for RequestedSelection {
    fn read_now(
        &self,
        excluded: &[String],
        accessibility_granted: bool,
        waiting: &dyn Fn(),
    ) -> danywhere_core::selection_request::SelectionAnswer {
        #[cfg(target_os = "macos")]
        {
            on_request::read_within(
                macos::MacPlatform::new,
                self.state.clone(),
                (
                    std::process::id() as i32,
                    excluded.to_vec(),
                    accessibility_granted,
                ),
                on_request::ANSWER_LIMIT,
                waiting,
            )
        }
        // Linux: the primary selection, which needs no permission and
        // whose read never waits long enough to say so; asked as long as
        // the core says that Linux reads one.
        #[cfg(target_os = "linux")]
        {
            use danywhere_core::selection_request::{reads_on_request, NoSelectionReading};
            let _ = (accessibility_granted, &self.state);
            if reads_on_request(danywhere_core::append_text::KeyPlatform::Linux) {
                crate::primary_selection::on_request(excluded, &self.own_window)
            } else {
                NoSelectionReading.read_now(&[], false, waiting)
            }
        }
        // Windows: UI Automation, which needs no permission, on a thread
        // of its own that the call gives up after its limit.
        #[cfg(windows)]
        {
            use danywhere_core::selection_request::automation::{Clipboard, ClipboardOwner};
            use danywhere_core::selection_request::primary::ClipboardSince;
            use danywhere_core::selection_request::SelectionAnswer;
            let _ = (accessibility_granted, &self.state);
            let excluded = excluded.to_vec();
            let asked = self.asked.clone();
            let clipboard = self.clipboard.clone();
            let answer = self.readers.read_within(
                move |waiting| {
                    let since = || match &clipboard {
                        Some((host, way)) => way.since_last_piece(host.as_ref()),
                        None => Clipboard {
                            since: ClipboardSince::Unknown,
                            owner: ClipboardOwner::Unknown,
                        },
                    };
                    uia::read(&excluded, &asked, &since, waiting)
                },
                on_request::ANSWER_LIMIT,
                waiting,
            );
            // A piece came of it: the clipboard as it is now is seen.
            if matches!(
                answer,
                SelectionAnswer::Text(_) | SelectionAnswer::FromClipboard(_)
            ) {
                if let Some((host, way)) = &self.clipboard {
                    way.taken(host.as_ref());
                }
            }
            answer
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
        {
            let _ = (excluded, accessibility_granted, &self.state);
            danywhere_core::selection_request::NoSelectionReading.read_now(&[], false, waiting)
        }
    }

    /// Linux's primary selection stays after a click elsewhere.
    fn keeps_old_selections(&self) -> bool {
        cfg!(target_os = "linux")
    }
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
pub fn collapse_to_end(host: &Host, anchor: Option<&SelectionAnchor>) -> Collapsed {
    #[cfg(target_os = "macos")]
    {
        macos::remember_host(host);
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
        let _ = (host, anchor);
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

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::accessibility_choice::testing::with_system_trusted;
    use danywhere_core::end_keys::EndKey;
    use danywhere_core::settings::{get_default_settings, PostProcessMode};
    use danywhere_core::text_selection::SelectionSource;
    use std::sync::Arc;

    fn read(raw: &str) -> Option<SelectedText> {
        SelectedText::new(
            raw,
            SelectionSource::Accessibility,
            ("com.apple.TextEdit", "TextEdit"),
            None,
        )
    }

    // --- Reading on request ---

    /// The core's one answer (`selection_request::reads_on_request`), which
    /// decides where "Add to Context"'s combination goes, is what this
    /// system's reading does: a system that reads nothing says
    /// `Unavailable` to every request.
    #[test]
    fn the_core_knows_whether_this_system_reads_a_selection() {
        use danywhere_core::append_text::KeyPlatform;
        use danywhere_core::selection_request::{
            reads_on_request, NoSelection, SelectionAnswer, SelectionOnRequest,
        };
        let reads = reads_on_request(KeyPlatform::current());
        assert_eq!(
            reads,
            cfg!(any(target_os = "macos", target_os = "linux", windows))
        );
        if !reads {
            assert_eq!(
                RequestedSelection::new(None).read_now(&[], true, &|| {}),
                SelectionAnswer::None(NoSelection::Unavailable)
            );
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
            post_processes: false,
            prompt_id: String::new(),
            send_collected_context: true,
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

    /// The settings under which a recording read the selection before
    /// (user, 2026-12-16): every end, hold and instruction shortcut sends
    /// context, and every dictation post-processes.
    fn sending_everywhere() -> AppSettings {
        let mut settings = without_context();
        settings.end_keys = vec![end("end", true)];
        settings.hold_keys = vec![end("hold", true)];
        settings.instruction_keys = vec![end("instruction", true)];
        settings.post_process_mode = PostProcessMode::Always;
        settings
    }

    #[test]
    fn no_system_reads_a_selection_for_a_dictation_whatever_the_settings_say() {
        // A dictation and a spoken instruction no longer look at what is
        // selected; with Accessibility or without it, as the user chose it
        // (the input method and iTerm2's Apple event).
        for trusted in [true, false] {
            with_system_trusted(trusted, || {
                for skipped in [false, true] {
                    let mut settings = sending_everywhere();
                    settings.accessibility_skipped = skipped;
                    for os in ["macos", "linux", "windows", "freebsd"] {
                        assert!(
                            !wanted_on(os, &settings),
                            "{os}, trusted {trusted}, skipped {skipped}"
                        );
                    }
                    assert!(!wanted(&settings), "this system");
                }
            });
        }
    }

    #[test]
    fn no_read_begins_and_a_cut_copies_nothing() {
        with_system_trusted(true, || {
            let slot = SelectionSlot::new();
            assert!(reader::begins(&slot, &sending_everywhere(), 7).is_none());
            // Nothing waits for a read, so the end takes nothing at once.
            let started = Instant::now();
            assert!(slot.take(7, TAKE_LIMIT).is_none());
            assert!(started.elapsed() < TAKE_LIMIT);
        });
    }
}

/// By hand, on a Mac where DanyWhere's test binary has Accessibility
/// (grant it to the terminal that runs this): reads the selection of the
/// application in front, five seconds after the start, and prints the
/// answer without the text:
/// `cargo test -p danywhere-platform --lib read_front_app_by_hand -- --ignored --nocapture`
#[cfg(all(test, target_os = "macos"))]
mod by_hand {
    use danywhere_core::selection_request::{SelectionAnswer, SelectionOnRequest};

    #[test]
    #[ignore = "reads the application in front; needs Accessibility"]
    fn read_front_app_by_hand() {
        eprintln!("Select text in another application now; reading in 5 s.");
        std::thread::sleep(std::time::Duration::from_secs(5));
        let started = std::time::Instant::now();
        let answer = super::RequestedSelection::new(None).read_now(&[], true, &|| {
            eprintln!("waiting for the application ({:?})", started.elapsed())
        });
        eprintln!("answered after {:?}", started.elapsed());
        match answer {
            SelectionAnswer::Text(piece) => eprintln!(
                "text: {} characters from {:?} ({:?}), window title of {:?} characters",
                piece.text.chars().count(),
                piece.app_name,
                piece.app_id,
                piece.window_title.as_deref().map(|t| t.chars().count())
            ),
            SelectionAnswer::FromClipboard(piece) => eprintln!(
                "text from the clipboard: {} characters",
                piece.text.chars().count()
            ),
            SelectionAnswer::None(reason) => eprintln!("no text: {reason:?}"),
        }
    }

    /// `scripts/selection-probe.sh`: which way gave which answer after how
    /// many milliseconds, for the application in front; lengths only.
    #[test]
    #[ignore = "probes the application in front; needs Accessibility"]
    fn probe_front_app_by_hand() {
        let delay = std::env::var("DANYWHERE_PROBE_DELAY_S")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(5);
        eprintln!("Bring the application to the front and select text; probing in {delay} s.");
        std::thread::sleep(std::time::Duration::from_secs(delay));
        for line in super::on_request::probe::probe(&super::macos::MacPlatform::new()) {
            println!("{line}");
        }
    }
}
