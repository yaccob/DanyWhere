//! DanyWhere: the text selected in the application in front, read on
//! request for the collected context ([`RequestedSelection`],
//! `danywhere_core::selection_request`): macOS through Accessibility
//! (`on_request`, `reader`, `macos`), Windows through UI Automation (`uia`)
//! with the clipboard as its way out, Linux from the primary selection
//! (`crate::primary_selection`). A dictation never reads what is selected.

// Only macOS reads on request through Accessibility (Linux takes the
// primary selection, `crate::primary_selection`); elsewhere its logic runs
// in tests alone.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod on_request;
mod reader;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::{focused_role_of, modifier_keys_held, FocusedAxWindow};

// Windows reads on request through UI Automation (`uia`), with the
// clipboard as its way out; the parts without the platform run in every
// system's tests.
#[cfg_attr(not(windows), allow(dead_code))]
mod clipboard_way;
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) mod edit_range;
#[cfg_attr(not(windows), allow(dead_code))]
mod once_more;
#[cfg(windows)]
pub(crate) mod uia;
#[cfg_attr(not(windows), allow(dead_code))]
mod within;

use std::sync::Mutex;

use crate::platform_host::Host;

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
/// selection ([`crate::primary_selection::PrimarySelection::on_request`]).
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
    /// What DanyWhere wrote on the primary selection, the paste's note
    /// once the host shares it (Linux).
    #[cfg(target_os = "linux")]
    primary: std::sync::Arc<crate::primary_selection::PrimarySelection>,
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
        Self {
            state: std::sync::Arc::new(on_request::RequestState::new(on_request::SwitchedOn::new(
                note,
            ))),
            own_window: OwnWindowSelection::default(),
            asked: Default::default(),
            clipboard: None,
            readers: Default::default(),
            #[cfg(target_os = "linux")]
            primary: Default::default(),
        }
    }

    /// Takes the clipboard as the way out where the system's reader does
    /// (Windows), watched through `host` from now on; elsewhere nothing
    /// changes, and DanyWhere's writes to the clipboard aren't counted. On
    /// Linux it reads the primary selection with the note of what the
    /// paste wrote there that `host` keeps
    /// (`PlatformHost::primary_selection`).
    pub fn watching_clipboard(self, host: Host) -> Self {
        #[cfg(windows)]
        {
            let way = std::sync::Arc::new(clipboard_way::ClipboardWay::start(host.as_ref()));
            Self {
                clipboard: Some((host, way)),
                ..self
            }
        }
        #[cfg(target_os = "linux")]
        {
            match host.primary_selection() {
                Some(primary) => Self { primary, ..self },
                None => self,
            }
        }
        #[cfg(not(any(windows, target_os = "linux")))]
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
                self.primary.on_request(excluded, &self.own_window)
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
                self.piece_taken();
            }
            answer
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
        {
            let _ = (excluded, accessibility_granted, &self.state);
            danywhere_core::selection_request::NoSelectionReading.read_now(&[], false, waiting)
        }
    }

    /// Windows: the clipboard as it is now counts as seen.
    fn piece_taken(&self) {
        #[cfg(windows)]
        if let Some((host, way)) = &self.clipboard {
            way.taken(host.as_ref());
        }
    }

    /// Linux's primary selection stays after a click elsewhere.
    fn keeps_old_selections(&self) -> bool {
        cfg!(target_os = "linux")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
