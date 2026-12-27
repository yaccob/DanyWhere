//! DanyWhere: the app's side of the shortcuts of the collected context
//! (`danywhere_core::context_keys`): the host a press runs with, and the
//! three shortcut actions, which hand a press to the thread that runs them
//! one after the other and return at once, so the thread that hears the keys
//! never waits for a selection to be read. The reader of the selection
//! (`RequestedSelection`) lives in the app's state: it remembers which
//! applications it asked, and a browser's accessibility flag it switched on
//! goes off again at the app's end ([`put_back_at_exit`]) and, after a
//! crash, at the next start.

use std::sync::Arc;
use std::time::Duration;

use danywhere_core::context_collection::ContextCollection;
use danywhere_core::context_keys::{CollectedNotice, ContextKey, ContextKeyHost, ContextKeys};
use danywhere_core::events::EventSink;
use danywhere_core::selection_request::own_window::{
    self, AskedSelections, OwnWindows, WindowSelection,
};
use danywhere_core::selection_request::{SelectionAnswer, SelectionOnRequest};
use danywhere_platform::selected_text::{RequestedSelection, SWITCHED_ON_FILE};
use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

use crate::actions::ShortcutAction;
use crate::app_ports::AppSide;
use crate::app_surface::SurfaceExt;
use danywhere_core::app_paths::AppPaths;
use danywhere_core::append_text::KeyPlatform;

impl ContextKeyHost for AppSide {
    fn collection(&self) -> Option<Arc<ContextCollection>> {
        self.0
            .try_state::<Arc<ContextCollection>>()
            .map(|state| state.inner().clone())
    }

    fn read_selection(&self, pressed_in: Option<&str>, waiting: &dyn Fn()) -> SelectionAnswer {
        // The profile in use names the excluded applications; macOS says
        // whether DanyWhere may read other applications.
        let settings = crate::settings_store::get_settings(&self.0);
        let granted = danywhere_platform::accessibility::state(&settings).trusted();
        let Some(reader) = self.0.try_state::<Arc<RequestedSelection>>() else {
            log::warn!("Collected context: the selection's reader isn't started");
            return SelectionAnswer::None(
                danywhere_core::selection_request::NoSelection::NotGivenAway,
            );
        };
        // DanyWhere's own window in front answers for itself.
        own_window::read_now(
            self,
            self,
            pressed_in,
            reader.inner().as_ref(),
            &settings.dictation_context.excluded_apps,
            granted,
            waiting,
        )
    }

    fn own_window(&self) -> Option<String> {
        own_window::worked_in(self, self)
    }

    fn keeps_old_selections(&self) -> bool {
        self.0
            .try_state::<Arc<RequestedSelection>>()
            .is_some_and(|reader| reader.keeps_old_selections())
    }

    fn overlay_takes_the_keyboard(&self) -> bool {
        overlay_takes_the_keyboard()
    }

    fn now_ms(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
            .unwrap_or_default()
    }

    fn events(&self) -> &dyn EventSink {
        self
    }

    fn overlay_busy(&self) -> bool {
        crate::overlay::is_session_showing() || self.0.dictation_in_progress()
    }

    fn show_collected_notice(&self, notice: &CollectedNotice, duration: Duration) {
        crate::overlay::show_collected_notice(&self.0, notice, None, duration);
    }

    fn show_removal(&self, notice: &CollectedNotice, removal: u32, duration: Duration) {
        crate::overlay::show_collected_notice(&self.0, notice, Some(removal), duration);
    }
}

/// How long a window's title may take: the main thread tells it, and a piece
/// goes without one where it is busy.
const TITLE_WITHIN: Duration = Duration::from_millis(500);

/// Every wait here has a limit, and none is on the main thread: a press runs
/// on the thread of its own.
impl OwnWindows for AppSide {
    /// None while the system says that another application is in front: a
    /// window's lost focus is told on the main thread, which may be late, and
    /// that window's text must not stand in for the application's. X11 tells
    /// the window of a focus lost while the shortcut's own key is held down:
    /// it is the one the person works in all the same.
    fn in_front(&self) -> Option<String> {
        // The system only once a window of ours says so: with another
        // application in front it costs that one nothing.
        let window = crate::app_ports::windows::worked_in(&self.0)?;
        danywhere_platform::window_capture::other_frontmost_app()
            .is_none()
            .then_some(window)
    }

    fn selection(&self, window: &str) -> Option<WindowSelection> {
        let selection = self.0.try_state::<AskedSelections>()?.ask(
            |asked| {
                crate::app_events::OwnSelectionAsked {
                    asked,
                    window: window.to_string(),
                }
                .emit(&self.0)
                .map_err(|error| error.to_string())
            },
            own_window::ANSWER_WITHIN,
        );
        if selection.is_none() {
            log::warn!("Collected context: the window {window} doesn't say what it has selected");
        }
        selection
    }

    fn title(&self, window: &str) -> Option<String> {
        let window = self.0.get_webview_window(window)?;
        let (told, title) = std::sync::mpsc::channel();
        let asked = window.clone();
        window
            .run_on_main_thread(move || {
                let _ = told.send(asked.title().ok());
            })
            .ok()?;
        match title.recv_timeout(TITLE_WITHIN) {
            Ok(title) => title,
            Err(_) => {
                log::warn!("Collected context: a window's title didn't come in time");
                None
            }
        }
    }
}

/// "Undo" of the overlay and the tray for the removal `removal` of the
/// collected pieces, on the presses' thread.
pub fn bring_back(app: &AppHandle, removal: u32) {
    match app.try_state::<ContextKeys>() {
        Some(keys) => keys.bring_back(removal),
        None => log::warn!("Collected context: the shortcuts aren't started; nothing brought back"),
    }
}

/// Starts the thread the presses run on and keeps it, and the selection's
/// reader, in the app's state; a browser flag a crashed run left on is
/// switched off on a thread of its own, since it waits for the browser.
pub fn start(app: &AppHandle) {
    let note = app.try_state::<AppPaths>().and_then(|paths| {
        paths
            .data_file(SWITCHED_ON_FILE)
            .map_err(|error| log::warn!("No data folder for the browser flags' note: {error}"))
            .ok()
    });
    // Windows takes the clipboard as a way out, watched from now on.
    let reader = Arc::new(
        RequestedSelection::new(note).watching_clipboard(crate::app_ports::platform::host(app)),
    );
    let at_start = reader.clone();
    let _ = std::thread::Builder::new()
        .name("selection-put-back".into())
        .spawn(move || at_start.put_back(false));
    app.manage(reader);
    app.manage(AskedSelections::default());
    app.manage(ContextKeys::start(Arc::new(AppSide::of(app))));
}

/// The app ends: a browser flag a press still holds goes off, and none goes
/// on after this. Bounded, so a browser that doesn't answer can't hold the
/// end up.
pub fn put_back_at_exit(app: &AppHandle) {
    let Some(reader) = app.try_state::<Arc<RequestedSelection>>() else {
        return;
    };
    let reader = reader.inner().clone();
    if !reader.holds_any() {
        reader.put_back(true);
        return;
    }
    let (done, finished) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("selection-put-back".into())
        .spawn(move || {
            reader.put_back(true);
            let _ = done.send(());
        });
    if finished.recv_timeout(Duration::from_millis(1500)).is_err() {
        log::warn!("Selection: a browser's flag couldn't be switched off in time");
    }
}

/// A shortcut of the collected context: it acts on its release, so a held
/// key or its repeat counts once, as "Switch Profile" does.
struct ContextKeyAction(ContextKey);

impl ShortcutAction for ContextKeyAction {
    fn start(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {}

    fn stop(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        match app.try_state::<ContextKeys>() {
            Some(keys) => {
                // DanyWhere starts again (an update, a package replaced on
                // disk) or quits: the press would go down with it.
                let board = app
                    .try_state::<danywhere_core::transcription_coordinator::TranscriptionCoordinator>()
                    .map(|coordinator| coordinator.phase_board());
                let held = || board.as_ref().is_some_and(|board| board.starts_held());
                if !keys.press_unless_held(self.0, held) {
                    danywhere_core::notices::raise(
                        &AppSide::of(app),
                        danywhere_core::notices::Notice::new(
                            danywhere_core::notices::NoticeCode::RestartingForUpdate,
                            danywhere_core::notices::NoticeSource::Dictation,
                        ),
                    );
                }
            }
            None => log::warn!(
                "Collected context: the shortcuts aren't started; {:?} not run",
                self.0
            ),
        }
    }
}

/// The four actions by their binding ids, for `actions::ACTION_MAP`.
pub fn actions() -> Vec<(String, Arc<dyn ShortcutAction>)> {
    [
        ContextKey::Add,
        ContextKey::AddToText,
        ContextKey::RemoveNewest,
        ContextKey::ClearText,
        ContextKey::ClearContext,
        ContextKey::RemoveAll,
    ]
    .into_iter()
    .map(|key| {
        (
            key.binding().to_string(),
            Arc::new(ContextKeyAction(key)) as Arc<dyn ShortcutAction>,
        )
    })
    .collect()
}

/// Whether the overlay takes the keyboard from the application in front here
/// (`danywhere_core::overlay_look::takes_the_keyboard`).
pub(crate) fn overlay_takes_the_keyboard() -> bool {
    #[cfg(target_os = "linux")]
    let wayland = danywhere_platform::utils::is_wayland();
    #[cfg(not(target_os = "linux"))]
    let wayland = false;
    danywhere_core::overlay_look::takes_the_keyboard(
        KeyPlatform::current(),
        wayland,
        crate::overlay::layer_shell_active(),
    )
}
