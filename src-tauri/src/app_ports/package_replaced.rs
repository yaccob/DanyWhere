//! DanyWhere: the app's side of `danywhere_core::updates::replaced`: the
//! package on disk (`danywhere_platform::package_on_disk`: the bundle on
//! macOS, the deb's or rpm's program and its helpers' folders on Linux),
//! what runs beside a dictation, the notice while the new version waits,
//! the note against a second restart, and the restart itself once this
//! process ended: hidden, or with the window shown where the person asked
//! for it with the notice's "Restart Now" ([`restart_now`]). A thread of its own looks now and then
//! (`replaced::LOOK_EVERY`, more often while a version waits). Whether the
//! settings window is in use is the core's `WindowUse`, which the
//! window's own word of a key or click and the person's opening of it feed
//! ([`window_heard`]).
//!
//! Windows looks at nothing: its installer ends the running DanyWhere
//! before it replaces it. Neither does an AppImage, a build without a
//! package, or a development build, unless `DANYWHERE_PACKAGE_WATCH_TRY`
//! is set in a debug build (the try with Homebrew on a Mac).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use danywhere_core::app_paths::AppPaths;
use danywhere_core::app_windows::{self, AppWindow};
use danywhere_core::transcription_coordinator::StartsHolder;
use danywhere_core::transcription_coordinator::TranscriptionCoordinator;
use danywhere_core::updates::install::{AppWork, DictationGate};
use danywhere_core::updates::replaced::{
    self, AppEnd, Busy, CopyKind, Ending, Pressed, Replaced, ReplacedHost, RestartNote, RestartNow,
    WindowLook, WindowShut, WindowSignal, WindowUse,
};
use danywhere_platform::package_on_disk::DiskPackage;
use log::{info, warn};
use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

use super::AppSide;

/// The note a restart for a replaced package leaves, in the data folder.
const NOTE_FILE: &str = "package_restart.json";

/// The word to a starter to start nothing (the person quit while the
/// restart was under way, or it was given up), in the data folder: a line
/// per end that told it, which says what told it ([`stop_word`]), so that
/// Linux's starter can tell the end its own TERM brought about from any
/// other.
const STOP_FILE: &str = "package_restart_stop";

/// The word of an end by a signal: after Linux's starter asked the old
/// process to end (TERM), this one is that end's own.
const STOP_SIGNAL: &str = "signal";

/// The word of a restart given up.
const STOP_GIVEN_UP: &str = "given-up";

/// The word to stop an end of the app leaves (`Ending`).
fn stop_word(ending: Ending) -> &'static str {
    match ending {
        Ending::Person => "quit",
        Ending::Signal => STOP_SIGNAL,
        Ending::Other => "system-quit",
        // Never a word: the restart's own end.
        Ending::OwnRestart => "restart",
    }
}

/// How long the window has to answer (`replaced::WINDOW_ANSWERS_WITHIN`).
const WINDOW_ANSWERS_WITHIN: std::time::Duration = replaced::WINDOW_ANSWERS_WITHIN;

/// In a debug build: look all the same, for a try with real packages.
const TRY_SWITCH: &str = "DANYWHERE_PACKAGE_WATCH_TRY";

/// Kept in Tauri's state where this copy looks.
pub(crate) struct Watching(Arc<Replaced>);

/// Whether one of the app's own windows is in use, fed by their focus events
/// and their word of a key or a click, and which of them hold text typed and
/// not saved; kept in Tauri's state from the start on, wherever this copy looks
/// or not.
pub(crate) struct MainWindowUse {
    windows: WindowUse,
    /// The windows a restart took off the screen, until it gives them back.
    taken_off: std::sync::Mutex<Vec<TakenOff>>,
}

/// A window a restart took off the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TakenOff {
    label: String,
    had_focus: bool,
}

/// `signal` came from a window of the app's own: its focus, an input in it, or the
/// person opening it (`replaced::WindowSignal`).
pub(crate) fn window_heard(app: &AppHandle, signal: WindowSignal) {
    if let Some(window) = app.try_state::<MainWindowUse>() {
        window.windows.heard(signal, Instant::now());
    }
}

/// The window labelled `window` holds text typed and not saved, or no more,
/// and whether a restart the person asks for loses any of it (`lost`).
pub(crate) fn unsaved_input(app: &AppHandle, window: &str, unsaved: bool, lost: bool) {
    if let Some(window_use) = app.try_state::<MainWindowUse>() {
        window_use.windows.unsaved(window, unsaved);
        window_use.windows.loses(window, lost);
    }
    tell_restart_now(app);
}

/// The window hears what "Restart Now" offers, where that changed: what it
/// holds unsaved is named beside the button.
fn tell_restart_now(app: &AppHandle) {
    if let Some(watching) = app.try_state::<Watching>() {
        watching.0.tell_restart_now();
    }
}

/// What the notice's "Restart Now" offers now (`replaced::RestartNow`):
/// nothing where this copy doesn't look.
pub(crate) fn restart_now_state(app: &AppHandle) -> RestartNow {
    app.try_state::<Watching>()
        .map(|watching| watching.0.restart_now_state())
        .unwrap_or_default()
}

/// The person pressed "Restart Now": a look at once, on a thread of its
/// own, since a look asks the window, whose getters wait for the main
/// thread; it restarts where nothing runs.
pub(crate) fn restart_now(app: &AppHandle) {
    let Some(watching) = app.try_state::<Watching>() else {
        return;
    };
    if watching.0.restart_now() != Pressed::Asked {
        return;
    }
    let replaced = watching.0.clone();
    let spawned = std::thread::Builder::new()
        .name("package-restart-now".into())
        .spawn(move || {
            replaced.look(Instant::now());
        });
    if let Err(error) = spawned {
        // The looking thread's next look restarts all the same.
        warn!("Package: no thread for the restart asked for: {error}");
    }
}

/// The window labelled `window` answered the question `asked`
/// (`UnsavedInputAsked`): it holds text typed and not saved, or not.
pub(crate) fn unsaved_input_answered(app: &AppHandle, window: &str, asked: u32, unsaved: bool) {
    if let Some(window_use) = app.try_state::<MainWindowUse>() {
        window_use.windows.answered(window, asked, unsaved);
    }
    tell_restart_now(app);
}

/// The page of the window labelled `window` began to load anew (a reload, a
/// web process that ended and was loaded again), or the window is gone:
/// what was typed there went with it.
pub(crate) fn page_gone(app: &AppHandle, window: &str) {
    if let Some(window_use) = app.try_state::<MainWindowUse>() {
        window_use.windows.page_gone(window);
    }
    tell_restart_now(app);
}

/// The app ends, as `ending` says: a package replaced on disk restarts
/// nothing from now on. Where a restart had begun and this end isn't its
/// own, its starter is told to start nothing. Whether the app is to end:
/// not where it is the end a restart given up asked for (the caller keeps
/// it from happening, `ExitRequestApi::prevent_exit`).
pub(crate) fn app_ends<R: tauri::Runtime>(app: &AppHandle<R>, ending: Ending) -> bool {
    let Some(watching) = app.try_state::<Watching>() else {
        return true;
    };
    match watching.0.app_ends(ending) {
        AppEnd::NoRestart => true,
        AppEnd::Restarts => {
            info!("Package: the app ends for its restart");
            true
        }
        AppEnd::StopStarter => {
            info!("Package: the app is quit while its restart is under way; nothing starts again");
            write_stop(app, stop_word(ending));
            true
        }
        AppEnd::KeepRunning => {
            info!("Package: the end a restart given up asked for doesn't happen; the app runs on");
            false
        }
    }
}

/// `RunEvent::ExitRequested` with `code`: whether the app is to end; not
/// where it is the end a restart given up asked for (the caller keeps it
/// from happening, `ExitRequestApi::prevent_exit`).
pub(crate) fn exit_requested<R: tauri::Runtime>(app: &AppHandle<R>, code: Option<i32>) -> bool {
    app_ends(app, ending_of(code))
}

/// `RunEvent::ExitRequested` with `code` as the app's event loop hears it:
/// `prevent` (`ExitRequestApi::prevent_exit`) is called where the app is
/// not to end ([`exit_requested`]).
pub(crate) fn on_exit_requested<R: tauri::Runtime>(
    app: &AppHandle<R>,
    code: Option<i32>,
    prevent: impl FnOnce(),
) {
    if !exit_requested(app, code) {
        prevent();
    }
}

/// How the app's end with `code` came (`RunEvent::ExitRequested`): the
/// restart's own end has its exit code (`replaced::RESTART_EXIT_CODE`).
pub(crate) fn ending_of(code: Option<i32>) -> Ending {
    if code == Some(replaced::RESTART_EXIT_CODE) {
        Ending::OwnRestart
    } else {
        Ending::Other
    }
}

fn stop_path<R: tauri::Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.state::<AppPaths>()
        .data_dir()
        .ok()
        .map(|dir| dir.join(STOP_FILE))
}

fn forget_stop_at(path: Option<PathBuf>) {
    if let Some(path) = path {
        match std::fs::remove_file(&path) {
            Ok(()) => info!("Package: a word to stop left by an earlier restart is gone"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => warn!("Package: a word to stop left behind stays ({error})"),
        }
    }
}

fn write_stop<R: tauri::Runtime>(app: &AppHandle<R>, word: &str) {
    let Some(path) = stop_path(app) else {
        warn!("Package: no data folder for the starter's word to stop");
        return;
    };
    if let Err(error) = write_stop_at(&path, word) {
        warn!("Package: the starter's word to stop isn't written: {error}");
    }
}

/// Adds `word` as a line of its own to the word to stop at `path`, in one
/// write: a word before it stays.
fn write_stop_at(path: &std::path::Path, word: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(format!("{word}\n").as_bytes())
}

/// Kept in Tauri's state before any window opens.
pub(crate) fn keep_window_use(app: &AppHandle) {
    app.manage(MainWindowUse {
        windows: WindowUse::default(),
        taken_off: std::sync::Mutex::default(),
    });
}

/// What kind of copy runs, and its package on disk where it has one.
fn this_copy(paths: &AppPaths) -> (CopyKind, Option<DiskPackage>) {
    let program = match std::env::current_exe() {
        Ok(program) => program,
        Err(_) => return (CopyKind::Other, None),
    };
    // The helpers' folders, whose files count for the package's state on
    // Linux; the bundle holds them on macOS.
    let folders = ["danywhere-live-host", "danywhere-llm-host"]
        .into_iter()
        .filter_map(|folder| paths.resource(folder).ok())
        .collect();
    copy_of(program, folders)
}

#[cfg(target_os = "macos")]
fn copy_of(program: PathBuf, _folders: Vec<PathBuf>) -> (CopyKind, Option<DiskPackage>) {
    let bundle = program
        .parent()
        .filter(|folder| folder.ends_with("Contents/MacOS"))
        .and_then(|folder| folder.parent())
        .and_then(|contents| contents.parent())
        .map(PathBuf::from);
    match bundle {
        Some(bundle) => (CopyKind::MacBundle, Some(DiskPackage::bundle(bundle))),
        None => (CopyKind::Other, None),
    }
}

#[cfg(target_os = "linux")]
fn copy_of(program: PathBuf, folders: Vec<PathBuf>) -> (CopyKind, Option<DiskPackage>) {
    use tauri::utils::config::BundleType;
    match tauri::utils::platform::bundle_type() {
        Some(BundleType::Deb | BundleType::Rpm) => (
            CopyKind::LinuxPackage,
            Some(DiskPackage::program(program, folders)),
        ),
        Some(BundleType::AppImage) => (CopyKind::AppImage, None),
        _ => (CopyKind::Other, None),
    }
}

#[cfg(target_os = "windows")]
fn copy_of(_program: PathBuf, _folders: Vec<PathBuf>) -> (CopyKind, Option<DiskPackage>) {
    (CopyKind::Windows, None)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn copy_of(_program: PathBuf, _folders: Vec<PathBuf>) -> (CopyKind, Option<DiskPackage>) {
    (CopyKind::Other, None)
}

fn note_path(app: &AppHandle) -> Option<PathBuf> {
    app.state::<AppPaths>()
        .data_dir()
        .ok()
        .map(|dir| dir.join(NOTE_FILE))
}

fn read_note(app: &AppHandle) -> Option<RestartNote> {
    let text = std::fs::read(note_path(app)?).ok()?;
    serde_json::from_slice(&text).ok()
}

/// Whether a notice waits for the overlay at `now` (`state`'s, against
/// the notices of `store` read now): only one that is still there, or may
/// not be raised yet; one the person dismissed in the window waits no
/// more (`DictationState::notice_owed`).
fn notice_owed(
    state: &danywhere_core::dictation_state::DictationState,
    store: &danywhere_core::notices::NoticeStore,
    now: Instant,
) -> bool {
    let active = danywhere_core::notices::active(store);
    state.notice_owed(
        |source, code| {
            active
                .iter()
                .any(|notice| notice.source == source && notice.code == code)
        },
        now,
    )
}

/// Asks the app's own `windows` (`ask`: sends the question with its number)
/// whether they hold text typed and not saved, and waits `within` for their
/// answers; whether those, or a missing one, keep the restart off
/// (`WindowUse::unsaved_by_answer`).
fn ask_windows(
    window_use: &WindowUse,
    windows: &[String],
    ask: impl FnOnce(u32) -> Result<(), String>,
    within: std::time::Duration,
) -> bool {
    let answer = answer_of(window_use, windows, ask, within);
    window_use.unsaved_by_answer(answer)
}

/// The question itself, with the wait for its answers: `None` where one is
/// missing.
fn answer_of(
    window_use: &WindowUse,
    windows: &[String],
    ask: impl FnOnce(u32) -> Result<(), String>,
    within: std::time::Duration,
) -> Option<bool> {
    let asked = window_use.ask(windows);
    let answer = match ask(asked) {
        Ok(()) => window_use.answer_within(asked, within),
        Err(error) => {
            warn!("Package: the windows aren't asked for text typed ({error})");
            None
        }
    };
    if answer.is_none() {
        warn!(
            "Package: not every window said within {}s whether it holds text typed",
            within.as_secs()
        );
    }
    answer
}

/// A window of the app's own as the restart takes it off the screen and
/// gives it back: Tauri's window, a test's fake.
trait RestartWindow {
    /// On the screen: shown and not minimized (a state the system doesn't
    /// tell counts as not).
    fn on_screen(&self) -> bool;
    /// It has the keyboard's focus.
    fn focused(&self) -> bool;
    /// Off the screen.
    fn hide(&self);
    /// Back on the screen without taking the focus and without coming in
    /// front of the application in front now ([`show_without_focus`]).
    fn show_without_focus(&self);
    /// Back on the screen, in front and with the focus, as DanyWhere shows
    /// it by itself.
    fn show_with_focus(&self);
}

impl RestartWindow for tauri::WebviewWindow {
    fn on_screen(&self) -> bool {
        self.is_visible().unwrap_or(false) && !self.is_minimized().unwrap_or(false)
    }
    fn focused(&self) -> bool {
        self.is_focused().unwrap_or(false)
    }
    fn hide(&self) {
        if let Err(error) = tauri::WebviewWindow::hide(self) {
            warn!("Package: the window isn't hidden for the restart ({error})");
        }
    }
    fn show_without_focus(&self) {
        show_without_focus(self);
    }
    fn show_with_focus(&self) {
        if let Some(window) = AppWindow::of(self.label()) {
            super::main_window::show(self.app_handle(), window);
        }
    }
}

/// Shows `window` again without the focus and without coming in front of
/// the application in front now. macOS: ordered in directly behind that
/// application's frontmost window (`orderWindow:relativeTo:` with
/// `NSWindowBelow`), never key, so it stays in front of the windows that
/// were behind; at the back of its level (`orderBack:`) where no other
/// application shows a window in front. The same where the
/// window found is gone by the time it runs (checked with `isVisible`
/// afterwards). With a full-screen application in front its window lies on
/// its own Space: DanyWhere's window is ordered in on the Space the person
/// left, and shows once they leave full screen. tao's `show` would be
/// `makeKeyAndOrderFront:`, which brings it in front of that application.
/// Linux: shown with GTK's focus on map off (X11's `_NET_WM_USER_TIME` 0),
/// which a window manager of the EWMH takes as a window that is not to
/// take the focus; whether it comes in front is the window manager's
/// choice. Wayland has no such hint: a compositor decides by its own rules
/// whether a new window gets the focus (GNOME's Mutter usually gives it to
/// a window shown without an activation token), so there the window may
/// take the focus from the application in front; nothing here can keep it
/// away. Windows never restarts for a
/// replaced package.
fn show_without_focus(window: &tauri::WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        // The window list is read here, off the main thread.
        let behind = danywhere_platform::window_capture::frontmost_window_number();
        let shown = window.clone();
        let ordered = window.run_on_main_thread(move || {
            let Ok(ptr) = shown.ns_window() else {
                return;
            };
            // SAFETY: `ns_window` is the live NSWindow behind `shown`, and
            // this runs on the main thread.
            let ns_window = unsafe { &*(ptr as *const objc2_app_kit::NSWindow) };
            match behind {
                Some(number) => ns_window.orderWindow_relativeTo(
                    objc2_app_kit::NSWindowOrderingMode::Below,
                    number as isize,
                ),
                None => ns_window.orderBack(None),
            }
            // The number came from a list read before this ran: the window
            // may be gone by now (closed, or its app switched to another
            // Space), and ordering relative to nothing shows nothing.
            // Then the window goes to the back of its level instead.
            if behind.is_some() && !ns_window.isVisible() {
                ns_window.orderBack(None);
            }
        });
        if let Err(error) = ordered {
            warn!("Package: the window doesn't come back ({error})");
        }
    }
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::{GtkWindowExt as _, WidgetExt as _};
        let shown = window.clone();
        let mapped = window.run_on_main_thread(move || match shown.gtk_window() {
            Ok(gtk_window) => {
                gtk_window.set_focus_on_map(false);
                // As tao shows a window; the map, and with it the hint,
                // happens in this call, so the next show takes the focus
                // again.
                gtk_window.show_all();
                gtk_window.set_focus_on_map(true);
                restore_user_time(&gtk_window);
            }
            Err(error) => {
                warn!("Package: no GTK window to show without the focus ({error})");
                if let Err(error) = shown.show() {
                    warn!("Package: the window doesn't come back ({error})");
                }
            }
        });
        if let Err(error) = mapped {
            warn!("Package: the window doesn't come back ({error})");
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    if let Err(error) = window.show() {
        warn!("Package: the window doesn't come back ({error})");
    }
}

/// X11: `set_focus_on_map(false)` sets the window's `_NET_WM_USER_TIME` to
/// 0, and turning it on again doesn't undo that, so a later show (from the
/// tray) would come without the focus until the next key or click in the
/// window. The window is mapped by now: its user time is set to the
/// server's time, which changes nothing about the map that happened. Not
/// on Wayland, which has no user time.
#[cfg(target_os = "linux")]
fn restore_user_time(gtk_window: &gtk::ApplicationWindow) {
    use gtk::prelude::{Cast as _, WidgetExt as _};
    if let Some(x11) = gtk_window
        .window()
        .and_then(|window| window.downcast::<gdkx11::X11Window>().ok())
    {
        x11.set_user_time(gdkx11::functions::x11_get_server_time(&x11));
    }
}

/// Takes the app's own `windows` (each with its label) off the screen where
/// they show, after reading which of them showed and had the focus, and asks
/// every one (`ask`, the windows' use) whether it holds text typed and not
/// saved, also one that was hidden already: what it told last may still be
/// on its way, and its answer comes after it. What came of it, and the
/// windows taken off.
fn shut(
    windows: &[(String, &dyn RestartWindow)],
    window_use: Option<&WindowUse>,
    ask: impl FnOnce(u32) -> Result<(), String>,
) -> (WindowShut, Vec<TakenOff>) {
    if windows.is_empty() {
        return (WindowShut::default(), Vec::new());
    }
    // All of them before the first one goes: macOS hands its focus to the
    // next window of the app.
    let taken: Vec<(TakenOff, &dyn RestartWindow)> = windows
        .iter()
        .filter(|(_, window)| window.on_screen())
        .map(|(label, window)| {
            let taken = TakenOff {
                label: label.clone(),
                had_focus: window.focused(),
            };
            (taken, *window)
        })
        .collect();
    for (_, window) in &taken {
        window.hide();
    }
    let labels: Vec<String> = windows.iter().map(|(label, _)| label.clone()).collect();
    let unsaved_or_unknown = window_use
        .is_some_and(|window_use| ask_windows(window_use, &labels, ask, WINDOW_ANSWERS_WITHIN));
    let taken: Vec<TakenOff> = taken.into_iter().map(|(taken, _)| taken).collect();
    (
        WindowShut {
            was_shown: !taken.is_empty(),
            had_focus: taken.iter().any(|taken| taken.had_focus),
            unsaved_or_unknown,
        },
        taken,
    )
}

/// Gives the windows [`shut`] took off back (`window` by its label), the
/// one that had the focus last, so that it lies in front of the others: with
/// the focus and in front (`focus`), as the others and without it where the
/// focus isn't theirs any more.
fn reopen<'a>(
    mut taken: Vec<TakenOff>,
    window: impl Fn(&str) -> Option<&'a dyn RestartWindow>,
    focus: bool,
) {
    info!("Package: the restart doesn't come; the windows come back");
    taken.sort_by_key(|taken| taken.had_focus);
    for TakenOff { label, had_focus } in taken {
        let Some(window) = window(&label) else {
            continue;
        };
        if focus && had_focus {
            window.show_with_focus();
        } else {
            window.show_without_focus();
        }
    }
}

/// The app's own windows there are now, shown or not.
fn own_windows(app: &AppHandle) -> Vec<tauri::WebviewWindow> {
    app.webview_windows()
        .into_values()
        .filter(|window| app_windows::is_own(window.label()))
        .collect()
}

/// The app as the restart asks it.
struct Host(AppHandle);

/// What runs or waits in `app` that its managers in Tauri's state say, on
/// any runtime, with the settings window `window` as it looks (`None`: no
/// window): collected context's keys, the window in use or holding text
/// typed, a download, a copy, a notice owed to the overlay, a clearing of
/// History. The rest
/// (typed keys, the clipboard, the update) needs the app itself
/// ([`Host::busy`]).
fn busy_in<R: tauri::Runtime>(
    app: &AppHandle<R>,
    window: Option<WindowLook>,
    now: Instant,
) -> Busy {
    let context_keys = app
        .try_state::<danywhere_core::context_keys::ContextKeys>()
        .is_some_and(|keys| keys.at_work());
    // Without a main window text typed in another one still counts.
    let window = app
        .try_state::<MainWindowUse>()
        .is_some_and(|window_use| window_use.windows.in_use(window.unwrap_or_default(), now));
    let download = app
        .try_state::<Arc<danywhere_transcription::model::ModelManager>>()
        .is_some_and(|models| {
            !models
                .download_tokens()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_empty()
        });
    let copy = app
        .try_state::<danywhere_platform::clipboard_copy::Copies>()
        .is_some_and(|copies| copies.at_work());
    let notice = match (
        app.try_state::<danywhere_core::dictation_state::DictationState>(),
        app.try_state::<danywhere_core::notices::NoticeStore>(),
    ) {
        (Some(state), Some(store)) => notice_owed(&state, &store, now),
        _ => false,
    };
    let history_clear = app
        .try_state::<Arc<danywhere_storage::history_clear::clearings::Clearings>>()
        .is_some_and(|clearings| clearings.at_work());
    Busy {
        context_keys,
        window,
        download,
        copy,
        notice,
        history_clear,
        ..Busy::default()
    }
}

impl ReplacedHost for Host {
    fn busy(&self) -> Busy {
        let app = &self.0;
        // Asked on this thread, which holds no lock the main thread takes:
        // the windows' getters wait for the main thread.
        let window = Some(WindowLook::of(&super::main_window::own_windows(app)));
        Busy {
            typed_keys: crate::shortcut::typed_keys::of(app).is_some_and(|keys| keys.holding()),
            clipboard: danywhere_platform::clipboard_restore::restore_pending(
                &*super::platform::host(app),
            ),
            update: super::update_install::installer(app)
                .is_some_and(|installer| installer.now().under_way()),
            ..busy_in(app, window, Instant::now())
        }
    }

    fn waiting(&self, version: Option<&str>) {
        replaced::tell_waiting(&AppSide::of(&self.0), version);
    }

    fn not_restarting(&self, version: &str) {
        replaced::tell_not_restarting(&AppSide::of(&self.0), version);
    }

    fn keep_note(&self, note: Option<&RestartNote>) {
        let Some(path) = note_path(&self.0) else {
            return;
        };
        let kept = match note {
            Some(note) => serde_json::to_vec(note)
                .map_err(std::io::Error::other)
                .and_then(|bytes| std::fs::write(&path, bytes)),
            None => match std::fs::remove_file(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                other => other,
            },
        };
        if let Err(error) = kept {
            warn!("Package: the restart's note isn't kept: {error}");
        }
    }

    // Asked on the looking thread: the window's getters wait for the main
    // thread, which holds no lock this thread does.
    fn shut_window(&self) -> WindowShut {
        let windows = own_windows(&self.0);
        let shown: Vec<(String, &dyn RestartWindow)> = windows
            .iter()
            .map(|window| (window.label().to_string(), window as &dyn RestartWindow))
            .collect();
        let window_use = self.0.try_state::<MainWindowUse>();
        let (shut, taken) = shut(
            &shown,
            window_use.as_ref().map(|window_use| &window_use.windows),
            |asked| {
                (crate::app_events::UnsavedInputAsked {
                    asked,
                    leave_field: false,
                })
                .emit(&self.0)
                .map_err(|error| error.to_string())
            },
        );
        if let Some(window_use) = window_use {
            *window_use
                .taken_off
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = taken;
        }
        shut
    }

    // The page's part of a Quit (`src/lib/fieldSaves.ts`), with an answer:
    // whatever comes of it, the restart goes on.
    fn save_fields(&self) {
        let Some(window_use) = self.0.try_state::<MainWindowUse>() else {
            return;
        };
        let _ = answer_of(
            &window_use.windows,
            &super::main_window::own_labels(&self.0),
            |asked| {
                (crate::app_events::UnsavedInputAsked {
                    asked,
                    leave_field: true,
                })
                .emit(&self.0)
                .map_err(|error| error.to_string())
            },
            WINDOW_ANSWERS_WITHIN,
        );
    }

    fn window_used_since(&self, since: Instant) -> bool {
        self.0
            .try_state::<MainWindowUse>()
            .is_some_and(|window| window.windows.used_since(since))
    }

    fn reopen_window(&self, focus: bool) {
        let Some(window_use) = self.0.try_state::<MainWindowUse>() else {
            return;
        };
        let taken = std::mem::take(
            &mut *window_use
                .taken_off
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        let windows = own_windows(&self.0);
        reopen(
            taken,
            |label| {
                windows
                    .iter()
                    .find(|window| window.label() == label)
                    .map(|window| window as &dyn RestartWindow)
            },
            focus,
        );
    }

    fn forget_stop(&self) {
        forget_stop_at(stop_path(&self.0));
    }

    fn start_restarter(&self, shown: bool) -> bool {
        start_after_this_process(&self.0, stop_path(&self.0), shown)
    }

    fn stop_starter(&self) {
        write_stop(&self.0, STOP_GIVEN_UP);
    }

    /// Ends DanyWhere through `RunEvent::Exit` (the settings' last change,
    /// the clipboard, the sound given back), with the restart's own exit
    /// code; the starter starts the package on disk once this process
    /// ended, hidden, or shown where the person asked for the restart.
    fn exit(&self) {
        self.0.exit(replaced::RESTART_EXIT_CODE);
    }

    fn holds_unsaved_text(&self) -> bool {
        self.0
            .try_state::<MainWindowUse>()
            .is_some_and(|window| window.windows.loses_typed())
    }

    fn restart_now_changed(&self, now: &RestartNow) {
        if let Err(error) = crate::app_events::RestartNowChanged(now.clone()).emit(&self.0) {
            warn!("Package: the window doesn't hear of \"Restart Now\": {error}");
        }
    }
}

#[cfg(target_os = "macos")]
fn start_after_this_process(app: &AppHandle, stop: Option<PathBuf>, shown: bool) -> bool {
    super::update_install::relaunch::after_this_process_with(
        app,
        |args| replaced::restart_args(args, shown),
        stop,
    )
}

/// The restarter on Linux, for `/bin/sh -c`: its arguments are the old
/// process's id, the tenths of a second it waits for it to end, the tenths
/// it waits after asking it to end (TERM) before it ends it (KILL), its
/// note, the word to stop (a file whose presence starts nothing and ends
/// nothing, whenever it comes while it waits: the person quit during the
/// restart, or it was given up, which happens before its wait is over,
/// `replaced::RESTART_GIVEN_UP_AFTER`; the old process may then take as
/// long as its Quit needs, an install that asks for a password, and is
/// never asked to end; once it asked the old process to end, that process
/// ends whatever comes, so only a Quit's word, the person's or the
/// system's ([`stop_word`]), still stops it: a word of a signal,
/// [`STOP_SIGNAL`], is that end's own, and a give-up, [`STOP_GIVEN_UP`],
/// can't take the TERM back), then the program and its arguments. It
/// starts the program only once the old process is gone: before, the single-instance check of the
/// new one would find the old one and hand its start over, and no
/// DanyWhere would run. A process that ended and wasn't reaped yet (a
/// zombie, which `kill -0` still finds) counts as gone. What it did goes
/// into the note in the log folder, as the relauncher's on macOS does,
/// which the next start writes into the log (`relaunch::tell_at_start`):
/// a restart that started nothing says why there. A note that can't be
/// written starts the program all the same.
#[cfg(any(target_os = "linux", all(test, unix)))]
const LINUX_RESTARTER: &str = r#"pid=$1; ends=$2; killed=$3; note=$4; stop=$5; shift 5
say() { printf '%s\n' "$*" >>"$note"; }
gone() {
  kill -0 "$pid" 2>/dev/null || return 0
  state=$(sed -n 's/^.*) \(.\).*$/\1/p' "/proc/$pid/stat" 2>/dev/null)
  [ "$state" = Z ] || [ "$state" = X ]
}
# Before its TERM any word stops it. After it the old process ends
# whatever comes, so only a Quit (the person's or the system's) stops it:
# a word of a signal is that TERM's own doing (the old process heard it as
# any signal), and a give-up can't take the TERM back, so the new process
# has to start, or no DanyWhere would run.
told() {
  [ -n "$stop" ] && [ -e "$stop" ] || return 1
  [ -z "$termed" ] || grep -qxE 'quit|system-quit' "$stop"
}
stopped() {
  told || return 1
  rm -f "$stop"
  if [ -n "$termed" ]; then
    say "the app was quit after it was asked to end; nothing started"
  else
    say "the app was quit, or its restart given up; nothing started, nothing ended"
  fi
}
termed=
wait_for() { n=0; while ! gone && ! told && [ "$n" -lt "$1" ]; do sleep 0.1; n=$((n + 1)); done; }
# A note that can't be kept is no reason to start nothing: `true`, never
# the special builtin `:`, whose failed redirection would end the shell.
true 2>/dev/null >"$note" || note=/dev/null
wait_for "$ends"
stopped && exit 0
if ! gone; then
  say "the old process $pid still runs after $ends tenths of a second; asked to end (TERM)"
  termed=1
  kill -TERM "$pid" 2>/dev/null
  wait_for "$killed"
fi
stopped && exit 0
if ! gone; then
  say "the old process $pid still runs after TERM; ended (KILL)"
  kill -KILL "$pid" 2>/dev/null
  wait_for 50
fi
stopped && exit 0
if gone; then
  say "the old process $pid ended; starting $1"
  # What is left of the word is its TERM's signal.
  [ -n "$stop" ] && rm -f "$stop"
  # `command`: a note that can't be opened now (its folder went meanwhile)
  # doesn't end the shell, as the special builtin `exec`'s failed
  # redirection would; the program starts without it then.
  command exec "$@" </dev/null >/dev/null 2>>"$note"
  exec "$@" </dev/null >/dev/null 2>/dev/null
fi
say "the old process $pid still runs; nothing started"
exit 1"#;

/// How long the restarter waits for this process to end by itself
/// (`replaced::STARTERS_WAIT`, which the restart's give-up comes well
/// before), and after asking it to, in tenths of a second.
#[cfg(target_os = "linux")]
const LINUX_ENDS_WITHIN_TENTHS: u32 = (replaced::STARTERS_WAIT.as_millis() / 100) as u32;
#[cfg(target_os = "linux")]
const LINUX_KILLED_AFTER_TENTHS: u32 = 100;

/// A program of the system's shell, in a process group of its own, waits
/// until this process ended ([`LINUX_RESTARTER`]) and starts the program
/// again.
#[cfg(target_os = "linux")]
fn start_after_this_process(app: &AppHandle, stop: Option<PathBuf>, shown: bool) -> bool {
    use std::os::unix::process::CommandExt as _;
    let env = app.env();
    let Ok(program) = tauri::process::current_binary(&env) else {
        return false;
    };
    let args = replaced::restart_args(env.args_os.iter().skip(1).cloned().collect(), shown);
    let note = match app.state::<AppPaths>().log_dir() {
        Ok(dir) => dir.join(super::update_install::relaunch::NOTE_FILE),
        Err(_) => std::env::temp_dir().join(super::update_install::relaunch::NOTE_FILE),
    };
    let spawned = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(LINUX_RESTARTER)
        .arg("danywhere-restart")
        .arg(std::process::id().to_string())
        .arg(LINUX_ENDS_WITHIN_TENTHS.to_string())
        .arg(LINUX_KILLED_AFTER_TENTHS.to_string())
        .arg(note)
        .arg(stop.unwrap_or_default())
        .arg(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn();
    match spawned {
        Ok(_) => {
            info!(
                "Package: DanyWhere starts again once this process ended (its note: {})",
                super::update_install::relaunch::NOTE_FILE
            );
            true
        }
        Err(error) => {
            warn!("Package: the restarter didn't start ({error})");
            false
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn start_after_this_process(_app: &AppHandle, _stop: Option<PathBuf>, _shown: bool) -> bool {
    false
}

/// Looks at the package where this copy is one that may be replaced;
/// after the installer, the coordinator and the collected context are in
/// Tauri's state.
pub(crate) fn start(app: &AppHandle) {
    // A word to stop that an earlier run left (its starter ended before it
    // read it) is for nobody now: this process's starter, if any, is done.
    forget_stop_at(stop_path(app));
    let (kind, disk) = this_copy(&app.state::<AppPaths>());
    let tried_out =
        cfg!(debug_assertions) && danywhere_core::env_vars::env_flag_enabled(TRY_SWITCH);
    let Some(disk) = disk.filter(|_| replaced::watched(kind, cfg!(debug_assertions), tried_out))
    else {
        info!("Package: {kind:?} isn't looked at for a replacement");
        return;
    };
    let board = app.state::<TranscriptionCoordinator>().phase_board();
    let work = app.state::<AppWork>().inner().clone();
    let jobs: Option<Arc<danywhere_transcription::transcription_jobs::TranscriptionJobManager>> =
        app.try_state::<Arc<danywhere_transcription::transcription_jobs::TranscriptionJobManager>>(
        )
        .map(|jobs| jobs.inner().clone());
    // Its own holds: letting go of them never lets go of the update's.
    let gate = DictationGate::new(board, work, move || {
        jobs.as_ref().is_some_and(|jobs| jobs.at_work())
    })
    .held_as(StartsHolder::Replaced);
    let running = app.package_info().version.to_string();
    let replaced = Arc::new(Replaced::new(
        running,
        read_note(app),
        disk,
        gate,
        Host(app.clone()),
    ));
    app.manage(Watching(replaced.clone()));
    let spawned = std::thread::Builder::new()
        .name("package-replaced".into())
        // Never ends: a restart that doesn't end the app is given up and
        // tried again (`replaced::RESTART_GIVEN_UP_AFTER`).
        .spawn(move || loop {
            let step = replaced.look(Instant::now());
            std::thread::sleep(step.next_look());
        });
    match spawned {
        Ok(_) => info!("Package: {kind:?} is looked at for a replacement"),
        Err(error) => warn!("Package: no thread to look at the package: {error}"),
    }
}

/// The update try-out's door (a debug build only): the settings window
/// taken off the screen and asked as a restart does, then given back as a
/// restart that doesn't come gives it back, with the focus only where it
/// had it; what shutting it came to.
#[cfg(debug_assertions)]
pub(crate) fn window_round(app: &AppHandle) -> WindowShut {
    let host = Host(app.clone());
    let shut = host.shut_window();
    if shut.was_shown {
        host.reopen_window(shut.had_focus);
    }
    shut
}

/// The version of the whole package on disk now, read now; `None` where
/// this copy doesn't look or it isn't whole.
pub(crate) fn version_on_disk(app: &AppHandle) -> Option<String> {
    app.try_state::<Watching>()?.0.version_on_disk()
}

/// The version installed now, for the update offer, without a look at the
/// disk (`replaced::installed_now`).
pub(crate) fn installed_now(app: &AppHandle) -> String {
    let running = app.package_info().version.to_string();
    let seen = app
        .try_state::<Watching>()
        .and_then(|watching| watching.0.last_seen_on_disk());
    replaced::installed_now(&running, seen.as_deref())
}

#[cfg(all(test, unix))]
mod tests {
    use super::LINUX_RESTARTER;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// A process that isn't the test's child (so it doesn't linger as a
    /// zombie once ended) and ignores TERM where `stubborn`; its id.
    fn old_process(stubborn: bool) -> u32 {
        let trap = if stubborn { "trap '' TERM; " } else { "" };
        let out = Command::new("/bin/sh")
            .arg("-c")
            .arg(format!("({trap}exec sleep 30) >/dev/null 2>&1 & echo $!"))
            .output()
            .unwrap();
        String::from_utf8(out.stdout)
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }

    fn restarters_note(note: &Path) -> std::path::PathBuf {
        note.with_file_name("restart-after-update.txt")
    }

    fn alive(pid: u32) -> bool {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    }

    /// Runs the restarter for `pid`, its note beside `note`; the program it
    /// starts notes whether the old process was still there.
    fn restart(pid: u32, ends: u32, killed: u32, note: &Path) -> std::process::ExitStatus {
        restart_unless(pid, ends, killed, note, Path::new(""))
    }

    /// [`restart`] with a word to stop at `stop`.
    fn restart_unless(
        pid: u32,
        ends: u32,
        killed: u32,
        note: &Path,
        stop: &Path,
    ) -> std::process::ExitStatus {
        Command::new("/bin/sh")
            .arg("-c")
            .arg(LINUX_RESTARTER)
            .arg("danywhere-restart")
            .arg(pid.to_string())
            .arg(ends.to_string())
            .arg(killed.to_string())
            .arg(restarters_note(note))
            .arg(stop)
            .arg("/bin/sh")
            .arg("-c")
            .arg(format!(
                // A zombie, ended and not reaped, counts as gone.
                "s=$(sed -n 's/^.*) \\(.\\).*$/\\1/p' /proc/{pid}/stat 2>/dev/null); \
                 if kill -0 {pid} 2>/dev/null && [ \"$s\" != Z ]; then echo old-still-there; \
                 else echo started; fi > '{}'",
                note.display()
            ))
            .status()
            .unwrap()
    }

    #[test]
    fn the_new_process_starts_once_the_old_one_ended_by_itself() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        let pid = old_process(false);
        let killer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            let _ = Command::new("kill").arg(pid.to_string()).status();
        });
        assert!(restart(pid, 50, 10, &note).success());
        killer.join().unwrap();
        assert_eq!(std::fs::read_to_string(&note).unwrap().trim(), "started");
    }

    /// dpkg and rpm put the new program in the old one's place while the old
    /// process runs: what starts is what lies at the path then.
    #[test]
    fn a_program_replaced_while_the_old_process_runs_starts_as_the_new_one() {
        let folder = tempfile::tempdir().unwrap();
        let said = folder.path().join("said");
        let program = folder.path().join("danywhere");
        let version = |path: &Path, name: &str| {
            let script = format!("#!/bin/sh\necho \"{name} $*\" > '{}'\n", said.display());
            danywhere_core::test_program::write(path, &script);
        };
        version(&program, "old");
        let pid = old_process(false);
        let unpacked = folder.path().join("danywhere.dpkg-new");
        version(&unpacked, "new");
        let place = program.clone();
        let installer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            std::fs::rename(unpacked, place).unwrap();
            let _ = Command::new("kill").arg(pid.to_string()).status();
        });
        let status = Command::new("/bin/sh")
            .args(["-c", LINUX_RESTARTER, "danywhere-restart"])
            .args([pid.to_string(), "50".into(), "10".into()])
            .arg(folder.path().join("note"))
            .arg("")
            .arg(&program)
            .arg(danywhere_core::updates::replaced::SHOW_WINDOW)
            .status()
            .unwrap();
        installer.join().unwrap();
        assert!(status.success());
        assert_eq!(
            std::fs::read_to_string(&said).unwrap().trim(),
            "new --show-window"
        );
    }

    /// An old process that doesn't end within the wait: asked, then ended,
    /// and only then the new one starts, never beside it.
    #[test]
    fn an_old_process_that_hangs_is_ended_before_the_new_one_starts() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        let pid = old_process(true);
        let started = Instant::now();
        assert!(restart(pid, 2, 2, &note).success());
        assert_eq!(std::fs::read_to_string(&note).unwrap().trim(), "started");
        assert!(!alive(pid));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    /// The old process ended, but its parent hasn't reaped it yet: it is a
    /// zombie, which `kill -0` still finds. It is gone all the same, and
    /// the new one starts at once, rather than after TERM and KILL, which
    /// a zombie ignores, with nothing started in the end.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_old_process_ended_and_not_reaped_yet_is_gone() {
        use std::io::BufRead as _;
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        // `sleep 0.1` ends at once; its parent, `exec`ed into a long sleep,
        // never reaps it.
        let mut parent = Command::new("/bin/sh")
            .arg("-c")
            .arg("sleep 0.1 & echo $!; exec sleep 30")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufReader::new(parent.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let zombie: u32 = line.trim().parse().unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(alive(zombie), "kill -0 still finds the zombie");
        let started = Instant::now();
        let status = restart(zombie, 20, 10, &note);
        let _ = parent.kill();
        let _ = parent.wait();
        assert!(status.success(), "{status:?}");
        assert_eq!(std::fs::read_to_string(&note).unwrap().trim(), "started");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
    }

    /// What the restarter did is in its note for the next start's log, and
    /// so is a restart that started nothing.
    #[test]
    fn the_restarter_says_what_it_did_in_its_note() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        let pid = old_process(true);
        assert!(restart(pid, 1, 1, &note).success());
        let said = std::fs::read_to_string(restarters_note(&note)).unwrap();
        assert!(said.contains("asked to end (TERM)"), "{said}");
        assert!(
            said.contains(&format!("the old process {pid} ended")),
            "{said}"
        );
        // A process the restarter can't end: our own test process.
        let ours = std::process::id();
        let status = Command::new("/bin/sh")
            .arg("-c")
            .arg(
                LINUX_RESTARTER
                    .replace("kill -TERM", ": ")
                    .replace("kill -KILL", ": "),
            )
            .arg("danywhere-restart")
            .arg(ours.to_string())
            .args(["1", "1"])
            .arg(restarters_note(&note))
            .arg("")
            .arg("/bin/true")
            .status()
            .unwrap();
        assert!(!status.success());
        let said = std::fs::read_to_string(restarters_note(&note)).unwrap();
        assert!(said.contains("nothing started"), "{said}");
    }

    /// The log folder is gone or can't be written (the app's own log
    /// drops its lines then and the app runs on): the restarter can't
    /// keep its note, and starts the new version all the same. The app
    /// counts it as started (`start_restarter` is true once the shell is
    /// spawned) and ends itself; nothing else would bring DanyWhere back.
    #[test]
    fn a_note_that_cant_be_kept_still_starts_the_new_process() {
        let folder = tempfile::tempdir().unwrap();
        let started = folder.path().join("started");
        let pid = old_process(false);
        let killer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            let _ = Command::new("kill").arg(pid.to_string()).status();
        });
        let status = Command::new("/bin/sh")
            .arg("-c")
            .arg(LINUX_RESTARTER)
            .arg("danywhere-restart")
            .arg(pid.to_string())
            .args(["50", "10"])
            .arg(folder.path().join("no-such-folder").join("note"))
            .arg("")
            .arg("/bin/sh")
            .arg("-c")
            .arg(format!("echo started > '{}'", started.display()))
            .stderr(Stdio::null())
            .status()
            .unwrap();
        killer.join().unwrap();
        assert!(started.exists(), "the new process started ({status:?})");
    }

    /// The log folder goes while the restarter waits (its note was
    /// made at first): `exec "$@" … 2>>"$note"` can't open the note then,
    /// and a failed redirection of the special builtin `exec` ends the
    /// shell. The new process has to start all the same.
    #[test]
    fn a_note_whose_folder_goes_while_it_waits_still_starts_the_new_process() {
        let folder = tempfile::tempdir().unwrap();
        let started = folder.path().join("started");
        let logs = folder.path().join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        let note = logs.join("note");
        let pid = old_process(false);
        let seen = note.clone();
        let gone = logs.clone();
        let killer = std::thread::spawn(move || {
            let begun = Instant::now();
            while !seen.exists() && begun.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(10));
            }
            std::fs::remove_dir_all(gone).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            let _ = Command::new("kill").arg(pid.to_string()).status();
        });
        let status = Command::new("/bin/sh")
            .arg("-c")
            .arg(LINUX_RESTARTER)
            .arg("danywhere-restart")
            .arg(pid.to_string())
            .args(["50", "10"])
            .arg(&note)
            .arg("")
            .arg("/bin/sh")
            .arg("-c")
            .arg(format!("echo started > '{}'", started.display()))
            .stderr(Stdio::null())
            .status()
            .unwrap();
        killer.join().unwrap();
        assert!(started.exists(), "the new process started ({status:?})");
    }

    /// The old process, asked to end (TERM) by the restarter after its
    /// wait, hears it as any signal and leaves a word to stop on its way
    /// out (`app_ends` with `Ending::Signal`): that word is the restarter's
    /// own doing, and the new process starts all the same, or no
    /// DanyWhere would run at all.
    #[test]
    fn the_word_its_own_term_brings_about_starts_the_new_process_all_the_same() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        let stop = folder.path().join("stop");
        let out = Command::new("/bin/sh")
            .arg("-c")
            .arg(format!(
                "(trap \"echo signal >> '{}'; exit 0\" TERM; while :; do sleep 0.05; done) \
                 >/dev/null 2>&1 & echo $!",
                stop.display()
            ))
            .output()
            .unwrap();
        let pid: u32 = String::from_utf8(out.stdout)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let status = restart_unless(pid, 3, 30, &note, &stop);
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
        assert!(status.success(), "{status:?}");
        assert_eq!(
            std::fs::read_to_string(&note).unwrap_or_default().trim(),
            "started",
            "{}",
            std::fs::read_to_string(restarters_note(&note)).unwrap_or_default()
        );
    }

    /// After the restarter's TERM the old process leaves the word of a
    /// signal, and the person quits too (or quit in the moment between
    /// the restarter's last look and its TERM): the Quit's word stops it,
    /// although the signal's is the TERM's own; nothing starts.
    #[test]
    fn a_quit_beside_the_word_its_own_term_brings_about_starts_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        let stop = folder.path().join("stop");
        let out = Command::new("/bin/sh")
            .arg("-c")
            .arg(format!(
                "(trap \"echo signal >> '{0}'; echo quit >> '{0}'; exit 0\" TERM; \
                 while :; do sleep 0.05; done) >/dev/null 2>&1 & echo $!",
                stop.display()
            ))
            .output()
            .unwrap();
        let pid: u32 = String::from_utf8(out.stdout)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let status = restart_unless(pid, 3, 30, &note, &stop);
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
        assert!(status.success(), "{status:?}");
        assert!(!note.exists(), "nothing started");
        assert!(!stop.exists(), "the word goes");
    }

    /// The look that gives the restart up comes late (after the
    /// restarter's wait), so its word arrives once the restarter asked the
    /// old process to end (TERM). The
    /// app can't take that TERM back: it ends (`end_on_signals`), leaving
    /// no word of its own, since for it the restart is over. With the old
    /// process ended by the restarter, the new one has to start, or no
    /// DanyWhere runs.
    #[test]
    fn a_give_up_after_its_own_term_still_starts_the_new_process() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        let stop = folder.path().join("stop");
        let out = Command::new("/bin/sh")
            .arg("-c")
            .arg(format!(
                "(trap \"echo given-up >> '{}'; exit 0\" TERM; while :; do sleep 0.05; done) \
                 >/dev/null 2>&1 & echo $!",
                stop.display()
            ))
            .output()
            .unwrap();
        let pid: u32 = String::from_utf8(out.stdout)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let status = restart_unless(pid, 3, 30, &note, &stop);
        let old_runs = alive(pid);
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
        assert!(status.success(), "{status:?}");
        assert!(
            old_runs || note.exists(),
            "the old process was ended and nothing started: {}",
            std::fs::read_to_string(restarters_note(&note)).unwrap_or_default()
        );
    }

    /// After its TERM the restarter stops only for the words of a Quit,
    /// the person's and the system's, as the app writes them.
    #[test]
    fn after_its_term_only_a_quits_words_stop_the_restarter() {
        use danywhere_core::updates::replaced::Ending;
        let quits = format!(
            "'{}|{}'",
            super::stop_word(Ending::Person),
            super::stop_word(Ending::Other)
        );
        assert!(LINUX_RESTARTER.contains(&quits), "{quits}");
    }

    /// The person quit while the restart was under way, or it was given
    /// up: its word to stop lies there once the old process is gone, and
    /// nothing starts; the word goes, and the note says why.
    #[test]
    fn a_word_to_stop_starts_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        let stop = folder.path().join("stop");
        std::fs::write(&stop, "").unwrap();
        let pid = old_process(false);
        let killer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            let _ = Command::new("kill").arg(pid.to_string()).status();
        });
        assert!(restart_unless(pid, 50, 10, &note, &stop).success());
        killer.join().unwrap();
        assert!(!note.exists(), "nothing started");
        assert!(!stop.exists(), "the word goes");
        let said = std::fs::read_to_string(restarters_note(&note)).unwrap();
        assert!(said.contains("nothing started"), "{said}");
    }

    /// The person quits while the restarter waits, with an install at the
    /// Quit that takes longer than the restarter's wait: its word to stop
    /// ends the wait at once, and the old process is never asked to end
    /// nor ended, and nothing starts.
    #[test]
    fn a_word_to_stop_while_it_waits_ends_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        let stop = folder.path().join("stop");
        let pid = old_process(false);
        let word = stop.clone();
        let quit = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            std::fs::write(word, "").unwrap();
        });
        let started = Instant::now();
        assert!(restart_unless(pid, 10, 10, &note, &stop).success());
        quit.join().unwrap();
        assert!(alive(pid), "neither asked to end nor ended");
        assert!(!note.exists(), "nothing started");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
        let said = std::fs::read_to_string(restarters_note(&note)).unwrap();
        assert!(!said.contains("TERM"), "{said}");
        let _ = Command::new("kill").arg(pid.to_string()).status();
    }
}

/// The app's side of an end of the app, on Tauri's mock runtime: what a
/// Quit leaves on disk for the starter, and what the restart's own end
/// does once the restart was given up.
#[cfg(test)]
mod app_end_tests {
    use super::*;
    use danywhere_core::app_paths::SystemDirs;
    use danywhere_core::app_windows::{MAIN, SETTINGS};
    use danywhere_core::updates::install::StartsGate;
    use danywhere_core::updates::replaced::{OnDisk, PackageOnDisk, Step, SETTLED_AFTER};

    struct Disk;
    impl PackageOnDisk for Disk {
        fn look(&self) -> OnDisk {
            OnDisk::whole("99.0.0")
        }
    }

    struct Gate;
    impl StartsGate for Gate {
        fn idle(&self) -> bool {
            true
        }
        fn hold_if_idle(&self) -> bool {
            true
        }
        fn hold(&self) {}
        fn release(&self) {}
    }

    struct Quiet;
    impl ReplacedHost for Quiet {
        fn busy(&self) -> Busy {
            Busy::default()
        }
        fn waiting(&self, _version: Option<&str>) {}
        fn not_restarting(&self, _version: &str) {}
        fn keep_note(&self, _note: Option<&RestartNote>) {}
        fn shut_window(&self) -> WindowShut {
            WindowShut::default()
        }
        fn window_used_since(&self, _since: Instant) -> bool {
            false
        }
        fn reopen_window(&self, _focus: bool) {}
        fn forget_stop(&self) {}
        fn start_restarter(&self, _shown: bool) -> bool {
            true
        }
        fn stop_starter(&self) {}
        fn exit(&self) {}
        fn save_fields(&self) {}
        fn holds_unsaved_text(&self) -> bool {
            false
        }
        fn restart_now_changed(&self, _now: &RestartNow) {}
    }

    /// A mock app whose data folder is `folder`, with a restart for a
    /// replaced package under way since `t0`.
    fn app_restarting(folder: &std::path::Path) -> (tauri::App<tauri::test::MockRuntime>, Instant) {
        let app = tauri::test::mock_builder()
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("the mock app");
        app.manage(AppPaths::new(
            SystemDirs::default(),
            Some(folder.to_path_buf()),
            None,
        ));
        let replaced = Replaced::new("0.11.0", None, Disk, Gate, Quiet);
        let t0 = Instant::now();
        replaced.look(t0);
        assert_eq!(
            replaced.look(t0 + SETTLED_AFTER),
            Step::Restarts("99.0.0".into())
        );
        app.manage(Watching(Arc::new(replaced)));
        (app, t0)
    }

    /// The tray's Quit, or ⌘Q or a signal before the restart's own end,
    /// after the restart began: the word to stop lies in the data folder
    /// for the starter, and the app ends.
    #[test]
    fn a_quit_after_the_restart_began_leaves_the_word_to_stop() {
        for (ending, word) in [
            (Ending::Person, "quit\n"),
            (Ending::Other, "system-quit\n"),
            (Ending::Signal, "signal\n"),
        ] {
            let folder = tempfile::tempdir().unwrap();
            let (app, _) = app_restarting(folder.path());
            assert!(app_ends(app.handle(), ending), "{ending:?}");
            assert_eq!(
                std::fs::read_to_string(folder.path().join(STOP_FILE)).unwrap(),
                word,
                "{ending:?}"
            );
        }
        // A signal (the starter's own TERM), then the person's Quit: both
        // words stay, so the starter sees the Quit.
        let folder = tempfile::tempdir().unwrap();
        let (app, _) = app_restarting(folder.path());
        app_ends(app.handle(), Ending::Signal);
        app_ends(app.handle(), Ending::Person);
        assert_eq!(
            std::fs::read_to_string(folder.path().join(STOP_FILE)).unwrap(),
            "signal\nquit\n"
        );
    }

    /// The word a given-up restart leaves is added to what is there.
    #[test]
    fn a_word_is_added_to_the_words_before_it() {
        let folder = tempfile::tempdir().unwrap();
        let stop = folder.path().join(STOP_FILE);
        write_stop_at(&stop, STOP_SIGNAL).unwrap();
        write_stop_at(&stop, STOP_GIVEN_UP).unwrap();
        assert_eq!(std::fs::read_to_string(stop).unwrap(), "signal\ngiven-up\n");
    }

    /// `RunEvent::ExitRequested` as the event loop hears it: kept from
    /// happening (`prevent_exit`) only where it is the end of a restart
    /// given up.
    #[test]
    fn the_event_loop_keeps_only_a_given_up_restarts_end_from_happening() {
        let folder = tempfile::tempdir().unwrap();
        let (app, _) = app_restarting(folder.path());
        let prevented = std::cell::Cell::new(0);
        on_exit_requested(app.handle(), Some(0), || prevented.set(prevented.get() + 1));
        assert_eq!(prevented.get(), 0, "a Quit");
        let folder = tempfile::tempdir().unwrap();
        let (app, t0) = app_restarting(folder.path());
        app.state::<Watching>()
            .0
            .look(t0 + SETTLED_AFTER + replaced::RESTART_GIVEN_UP_AFTER);
        on_exit_requested(app.handle(), Some(replaced::RESTART_EXIT_CODE), || {
            prevented.set(prevented.get() + 1)
        });
        assert_eq!(prevented.get(), 1, "the given-up restart's own end");
    }

    /// What the app's managers say runs: nothing in an app without them;
    /// the window by its look and its use; a notice owed to the overlay.
    #[test]
    fn what_runs_is_read_from_the_apps_managers() {
        use danywhere_core::dictation_state::DictationState;
        let app = tauri::test::mock_builder()
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("the mock app");
        let now = Instant::now();
        assert_eq!(busy_in(app.handle(), None, now), Busy::default());
        app.manage(MainWindowUse {
            windows: WindowUse::default(),
            taken_off: std::sync::Mutex::default(),
        });
        let shown = WindowLook {
            shown: true,
            minimized: false,
        };
        assert!(
            !busy_in(app.handle(), Some(shown), now).window,
            "never used"
        );
        app.state::<MainWindowUse>().windows.used(now);
        assert!(busy_in(app.handle(), Some(shown), now).window, "used");
        assert!(
            !busy_in(app.handle(), Some(WindowLook::default()), now).window,
            "hidden"
        );
        assert!(!busy_in(app.handle(), None, now).window, "no window");
        app.state::<MainWindowUse>().windows.unsaved(MAIN, true);
        assert!(
            busy_in(app.handle(), Some(WindowLook::default()), now).window,
            "text typed, hidden"
        );
        app.manage(DictationState::default());
        app.manage(danywhere_core::notices::NoticeStore::default());
        assert!(!busy_in(app.handle(), None, now).notice);
        app.state::<DictationState>().own_keys().not_sent(true);
        assert!(busy_in(app.handle(), None, now).notice, "owed");
    }

    /// Entries cleared from History that "Undo" can still bring back hold
    /// the restart up, and no more once they are back.
    #[test]
    fn a_clearing_of_history_that_can_be_undone_runs() {
        use danywhere_core::events::testing::RecordingSink;
        use danywhere_core::history_clear::{ClearRequest, ClearScope};
        use danywhere_core::settings::RecordingStorageLimit;
        use danywhere_storage::history::HistoryManager;
        use danywhere_storage::history_clear::clearings::Clearings;
        let folder = tempfile::tempdir().unwrap();
        let history = Arc::new(
            HistoryManager::open(
                folder.path(),
                Arc::new(RecordingSink::default()),
                Arc::new(|| RecordingStorageLimit::Unlimited),
            )
            .unwrap(),
        );
        history
            .save_file_entry("a.wav".into(), "a.wav".into())
            .unwrap();
        let app = tauri::test::mock_builder()
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("the mock app");
        let clearings = Arc::new(Clearings::new(
            history,
            Arc::new(|| true),
            Arc::new(|_: &[i64]| {}),
        ));
        app.manage(clearings.clone());
        let now = Instant::now();
        assert!(!busy_in(app.handle(), None, now).history_clear);
        let batch = clearings
            .clear(&ClearRequest {
                scope: ClearScope::All,
                include_saved: true,
                recordings_only: false,
                counted_up_to: None,
            })
            .unwrap()
            .expect("one entry");
        assert!(busy_in(app.handle(), None, now).history_clear, "Undo");
        clearings.undo(batch.batch).unwrap();
        assert!(!busy_in(app.handle(), None, now).history_clear, "back");
    }

    /// The restart's own end, told by its exit code, leaves no word, and
    /// the `RunEvent::Exit` after it none either.
    #[test]
    fn the_restarts_own_end_leaves_no_word_to_stop() {
        assert_eq!(
            ending_of(Some(replaced::RESTART_EXIT_CODE)),
            Ending::OwnRestart
        );
        assert_eq!(ending_of(Some(0)), Ending::Other);
        assert_eq!(ending_of(None), Ending::Other);
        let folder = tempfile::tempdir().unwrap();
        let (app, _) = app_restarting(folder.path());
        assert!(app_ends(app.handle(), Ending::OwnRestart));
        assert!(app_ends(app.handle(), Ending::Other));
        assert!(!folder.path().join(STOP_FILE).exists());
    }

    /// The end the restart asks for, told by its exit code, as
    /// `RunEvent::ExitRequested` hears it: the app ends; once the restart
    /// was given up it doesn't, and a Quit's end (code 0) still does.
    #[test]
    fn the_exit_requested_follows_whose_end_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let (app, t0) = app_restarting(folder.path());
        app.state::<Watching>()
            .0
            .look(t0 + SETTLED_AFTER + replaced::RESTART_GIVEN_UP_AFTER);
        assert!(!exit_requested(
            app.handle(),
            Some(replaced::RESTART_EXIT_CODE)
        ));
        assert!(exit_requested(app.handle(), Some(0)));
        let folder = tempfile::tempdir().unwrap();
        let (app, _) = app_restarting(folder.path());
        assert!(exit_requested(
            app.handle(),
            Some(replaced::RESTART_EXIT_CODE)
        ));
        assert!(!folder.path().join(STOP_FILE).exists());
        assert!(exit_requested(app.handle(), None));
        assert!(
            !folder.path().join(STOP_FILE).exists(),
            "Exit after its own end"
        );
    }

    /// The question to the window: an answer that comes counts, one that
    /// doesn't come keeps the restart off a few times, then the window's
    /// last word counts; a question that can't be sent is no answer.
    #[test]
    fn the_window_is_asked_and_its_answer_waited_for() {
        let window = Arc::new(WindowUse::default());
        let answering = window.clone();
        let within = std::time::Duration::from_millis(300);
        let main = [MAIN.to_string()];
        assert!(ask_windows(
            &window,
            &main,
            move |asked| {
                std::thread::spawn(move || answering.answered(MAIN, asked, true));
                Ok(())
            },
            std::time::Duration::from_secs(5)
        ));
        let answering = window.clone();
        assert!(!ask_windows(
            &window,
            &main,
            move |asked| {
                std::thread::spawn(move || answering.answered(MAIN, asked, false));
                Ok(())
            },
            std::time::Duration::from_secs(5)
        ));
        for _ in 1..replaced::UNANSWERED_AT_MOST {
            assert!(ask_windows(&window, &main, |_| Ok(()), within), "not known");
        }
        assert!(
            !ask_windows(&window, &main, |_| Err("no window".into()), within),
            "the last word: nothing typed"
        );
    }

    /// A notice owed to the overlay holds the restart while it is raised,
    /// and in the moment before (owed, not raised yet); dismissed, it holds
    /// it no more once it was missing for a moment.
    #[test]
    fn a_notice_owed_holds_the_restart_while_it_may_still_show() {
        use danywhere_core::dictation_state::{DictationState, NOTICE_RAISED_WITHIN};
        use danywhere_core::notices::{self, Notice, NoticeCode, NoticeSource};
        let app = danywhere_core::fake_app::FakeApp::default();
        let state = DictationState::default();
        let t0 = Instant::now();
        assert!(!notice_owed(&state, &app.notices, t0));
        state.own_keys().not_sent(true);
        assert!(notice_owed(&state, &app.notices, t0), "not raised yet");
        notices::raise_without_overlay(
            &app,
            Notice::new(NoticeCode::KeyNotSent, NoticeSource::Keys),
        );
        let later = t0 + NOTICE_RAISED_WITHIN * 3;
        assert!(notice_owed(&state, &app.notices, later), "raised");
        notices::clear(&app, NoticeSource::Keys);
        assert!(notice_owed(&state, &app.notices, later), "a moment");
        assert!(
            !notice_owed(&state, &app.notices, later + NOTICE_RAISED_WITHIN),
            "dismissed"
        );
    }

    /// A window as the restart sees it: what it shows, and what is done
    /// to it, in order.
    #[derive(Default)]
    struct FakeWindow {
        shown: std::cell::Cell<bool>,
        focused: std::cell::Cell<bool>,
        done: std::cell::RefCell<Vec<&'static str>>,
    }

    impl RestartWindow for FakeWindow {
        fn on_screen(&self) -> bool {
            self.done.borrow_mut().push("on_screen");
            self.shown.get()
        }
        fn focused(&self) -> bool {
            self.done.borrow_mut().push("focused");
            self.focused.get()
        }
        fn hide(&self) {
            self.done.borrow_mut().push("hide");
            self.shown.set(false);
            self.focused.set(false);
        }
        fn show_without_focus(&self) {
            self.done.borrow_mut().push("show_without_focus");
        }
        fn show_with_focus(&self) {
            self.done.borrow_mut().push("show_with_focus");
        }
    }

    /// [`shut`] of `windows`, each answering whether it holds text typed
    /// and not saved; which of them were asked.
    fn shut_answering(
        windows: &[(&str, &FakeWindow, bool)],
    ) -> (WindowShut, Vec<TakenOff>, Vec<String>) {
        let window_use = WindowUse::default();
        let shown: Vec<(String, &dyn RestartWindow)> = windows
            .iter()
            .map(|(label, window, _)| (label.to_string(), *window as &dyn RestartWindow))
            .collect();
        let mut asked = Vec::new();
        let (shut, taken) = shut(&shown, Some(&window_use), |question| {
            for (label, window, unsaved) in windows {
                assert!(!window.shown.get(), "asked once every window is off");
                window_use.answered(label, question, *unsaved);
                asked.push(label.to_string());
            }
            Ok(())
        });
        (shut, taken, asked)
    }

    fn showing(focused: bool) -> FakeWindow {
        let window = FakeWindow::default();
        window.shown.set(true);
        window.focused.set(focused);
        window
    }

    fn taken(label: &str, had_focus: bool) -> TakenOff {
        TakenOff {
            label: label.to_string(),
            had_focus,
        }
    }

    /// The window shown with the focus: both are read before it is hidden
    /// (hidden, it shows nothing and has no focus), then it is asked.
    /// A window off the screen isn't hidden again, its focus isn't asked,
    /// and it is asked all the same; with no window there is nothing.
    #[test]
    fn the_window_is_read_then_hidden_then_asked() {
        let window = showing(true);
        let (shut_now, off, asked) = shut_answering(&[(MAIN, &window, false)]);
        assert_eq!(
            shut_now,
            WindowShut {
                was_shown: true,
                had_focus: true,
                unsaved_or_unknown: false,
            }
        );
        assert_eq!(*window.done.borrow(), ["on_screen", "focused", "hide"]);
        assert_eq!(off, [taken(MAIN, true)]);
        assert_eq!(asked, [MAIN]);

        let hidden = FakeWindow::default();
        let (shut_now, off, asked) = shut_answering(&[(MAIN, &hidden, true)]);
        assert_eq!(
            shut_now,
            WindowShut {
                was_shown: false,
                had_focus: false,
                unsaved_or_unknown: true,
            }
        );
        assert_eq!(*hidden.done.borrow(), ["on_screen"]);
        assert!(off.is_empty());
        assert_eq!(asked, [MAIN], "asked although hidden");

        let (shut_now, off) = shut(&[], Some(&WindowUse::default()), |_| panic!("asked"));
        assert_eq!(shut_now, WindowShut::default());
        assert!(off.is_empty());
    }

    /// The settings window counts as the main one does: a restart takes both
    /// off the screen, and text typed in either keeps it off, whichever is
    /// closed.
    #[test]
    fn both_windows_are_taken_off_and_text_in_either_keeps_the_restart_off() {
        for (main_typed, settings_typed) in [(true, false), (false, true), (false, false)] {
            for settings_shown in [true, false] {
                let main = showing(!settings_shown);
                let settings = FakeWindow::default();
                settings.shown.set(settings_shown);
                settings.focused.set(settings_shown);
                let (shut_now, off, asked) = shut_answering(&[
                    (MAIN, &main, main_typed),
                    (SETTINGS, &settings, settings_typed),
                ]);
                assert_eq!(
                    shut_now,
                    WindowShut {
                        was_shown: true,
                        had_focus: true,
                        unsaved_or_unknown: main_typed || settings_typed,
                    }
                );
                assert_eq!(asked, [MAIN, SETTINGS]);
                let mut expected = vec![taken(MAIN, !settings_shown)];
                if settings_shown {
                    expected.push(taken(SETTINGS, true));
                }
                assert_eq!(off, expected);
            }
        }
    }

    /// What a restart that doesn't come does to the windows it took off.
    fn given_back(off: Vec<TakenOff>, focus: bool) -> Vec<(String, &'static str)> {
        struct Noting<'a>(&'a str, &'a std::cell::RefCell<Vec<(String, &'static str)>>);
        impl RestartWindow for Noting<'_> {
            fn on_screen(&self) -> bool {
                false
            }
            fn focused(&self) -> bool {
                false
            }
            fn hide(&self) {}
            fn show_without_focus(&self) {
                self.1.borrow_mut().push((self.0.into(), "without"));
            }
            fn show_with_focus(&self) {
                self.1.borrow_mut().push((self.0.into(), "with"));
            }
        }
        let done = std::cell::RefCell::default();
        let (main, settings) = (Noting(MAIN, &done), Noting(SETTINGS, &done));
        reopen(
            off,
            |label| match label {
                MAIN => Some(&main as &dyn RestartWindow),
                SETTINGS => Some(&settings),
                _ => None,
            },
            focus,
        );
        done.into_inner()
    }

    /// Given back with the focus, the window that had it is shown as
    /// DanyWhere shows it by itself; without it, and the others always,
    /// without the focus and behind the application in front. The one that
    /// had it comes last, in front of the other; one that didn't show stays
    /// away.
    #[test]
    fn the_windows_come_back_each_by_its_way() {
        for (off, focus, back) in [
            (vec![taken(MAIN, true)], true, vec![(MAIN, "with")]),
            (vec![taken(MAIN, true)], false, vec![(MAIN, "without")]),
            (
                vec![taken(MAIN, true), taken(SETTINGS, false)],
                true,
                vec![(SETTINGS, "without"), (MAIN, "with")],
            ),
            (
                vec![taken(MAIN, false), taken(SETTINGS, true)],
                false,
                vec![(MAIN, "without"), (SETTINGS, "without")],
            ),
            (vec![taken("gone", true)], true, vec![]),
        ] {
            let back: Vec<(String, &str)> = back
                .into_iter()
                .map(|(label, way)| (label.to_string(), way))
                .collect();
            assert_eq!(given_back(off, focus), back);
        }
    }

    /// A restart given up (no end heard within its limit): the end it
    /// asked for, heard afterwards, is kept from happening.
    #[test]
    fn the_end_a_given_up_restart_asked_for_is_kept_from_happening() {
        let folder = tempfile::tempdir().unwrap();
        let (app, t0) = app_restarting(folder.path());
        let watching = app.state::<Watching>();
        watching
            .0
            .look(t0 + SETTLED_AFTER + replaced::RESTART_GIVEN_UP_AFTER);
        assert!(!app_ends(app.handle(), Ending::OwnRestart), "runs on");
        assert!(
            app_ends(app.handle(), Ending::Person),
            "a Quit still ends it"
        );
    }
}
