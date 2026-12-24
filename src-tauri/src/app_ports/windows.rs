//! DanyWhere: the app's windows as the tray's menu, macOS's menu bar, the
//! Dock, a second start and the windows themselves open them: the app side
//! of `danywhere_core::places` and of what `app_windows` and `start_page`
//! say about more than one window. How a window is made and shown is
//! `app_ports::main_window`'s.
//!
//! The main window is made at the start. The settings window, the manual's and
//! the editor's are each made the first time somebody asks for it, on a thread of its own
//! on every system: Windows hangs where a window is made inside an event's
//! handler, such as a click in the tray (`tauri::WebviewWindowBuilder`).
//! Closing only hides any of them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use danywhere_core::app_windows::{self, AppWindow, OwnWindow, WindowInFront};
use danywhere_core::editor_sheet::EditorSheet;
use danywhere_core::places::{
    self, AskedPage, AskedPlace, AskedPlaces, Place, SetupScreens, Windows,
};
use danywhere_core::start_page::{self, StartPage, WindowsOpen};
use danywhere_core::tray_menu::{self, AppWindows, Opens};
use log::{error, warn};
use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

use super::{main_window, AppSide};

/// Kept in Tauri's state from before the first window.
#[derive(Default)]
struct Kept {
    places: AskedPlaces,
    setup: SetupScreens,
    in_front: WindowInFront,
    open: WindowsOpen,
    /// The window asked forward last.
    asked: Mutex<Option<AppWindow>>,
    /// Held while a window is made, so that two asks at once make one.
    making: Mutex<()>,
    /// Held while the windows get the size they are to have
    /// (`window_zoom::follow`).
    zooming: Mutex<()>,
    /// The start showed a window: others may be due with it.
    start_shows: AtomicBool,
}

pub(crate) fn keep(app: &AppHandle) {
    app.manage(Kept::default());
}

fn kept(app: &AppHandle) -> &Kept {
    app.state::<Kept>().inner()
}

/// The app's windows as whoever opens one asks them.
pub(crate) struct OpenWindows<'a>(pub(crate) &'a AppHandle);

impl Windows for OpenWindows<'_> {
    fn setup_shows(&self) -> bool {
        setup_shows(self.0)
    }

    fn shows(&self, window: AppWindow) -> bool {
        main_window::on_screen(self.0, window)
    }

    fn bring_forward(&self, window: AppWindow) {
        opened_by_person(self.0);
        *asked(self.0) = Some(window);
        let was_shown = self.shows(window);
        match window {
            AppWindow::Main => main_window::show_main_window_by_app(self.0),
            AppWindow::Settings | AppWindow::Manual | AppWindow::Editor => {
                show_or_make(self.0, vec![window])
            }
        }
        if was_shown {
            come_in_front(self.0, window);
        }
    }

    fn tell(&self, window: AppWindow) {
        let event = crate::app_events::PlaceAsked {
            window: window.label().to_string(),
        };
        if let Err(error) = event.emit(self.0) {
            warn!(
                "The window {} isn't told of its place: {error}",
                window.label()
            );
        }
    }

    fn places(&self) -> &AskedPlaces {
        places(self.0)
    }
}

impl AppWindows for OpenWindows<'_> {
    fn bring_back(&self) {
        show_again(self.0, &main_window::own_windows(self.0));
    }
}

fn asked(app: &AppHandle) -> std::sync::MutexGuard<'_, Option<AppWindow>> {
    kept(app)
        .asked
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// How long a Wayland desktop has to bring a window in front that asked.
#[cfg(target_os = "linux")]
const IN_FRONT_WITHIN: std::time::Duration = std::time::Duration::from_millis(300);

/// Wayland: a desktop may leave a window that is on the screen where it is,
/// behind others, however it asks to come in front (seen in sway; GNOME may
/// only say that it is ready). One that shows anew it brings in front, so a
/// window that isn't there within [`IN_FRONT_WITHIN`] is taken off and shown
/// again; the desktop chooses its place anew then. Nothing elsewhere.
#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
fn come_in_front(app: &AppHandle, window: AppWindow) {
    #[cfg(target_os = "linux")]
    {
        if !danywhere_platform::utils::is_wayland() {
            return;
        }
        let app = app.clone();
        let spawned = std::thread::Builder::new()
            .name("window-in-front".into())
            .spawn(move || {
                std::thread::sleep(IN_FRONT_WITHIN);
                // Another window was asked for since, or it was closed.
                if kept(&app).in_front.is(window.label())
                    || *asked(&app) != Some(window)
                    || !OpenWindows(&app).shows(window)
                {
                    return;
                }
                log::info!(
                    "The desktop leaves the window {} behind; it shows anew",
                    window.label()
                );
                if let Some(shown) = app.get_webview_window(window.label()) {
                    let _ = shown.hide();
                    let _ = shown.show();
                    let _ = shown.set_focus();
                }
            });
        if let Err(error) = spawned {
            warn!("No thread to bring a window in front: {error}");
        }
    }
}

/// Brings those of `windows` forward that were open as the system told of
/// them, else the main one (`app_windows::brought_back`).
pub(crate) fn show_again(app: &AppHandle, windows: &[OwnWindow]) {
    for window in app_windows::brought_back(windows, &kept(app).in_front.last()) {
        OpenWindows(app).bring_forward(window);
    }
}

/// The places asked for that wait for their window.
pub(crate) fn places(app: &AppHandle) -> &AskedPlaces {
    &kept(app).places
}

/// Brings DanyWhere forward as it was (the Dock, a second start): the
/// windows that are open, else the main one.
pub(crate) fn bring_back(app: &AppHandle) {
    tray_menu::open(&OpenWindows(app), Opens::AsItWas);
}

/// Opens the window of `page` at it.
pub(crate) fn open_page(app: &AppHandle, page: AskedPage) {
    open_place(app, Place::Page(page));
}

/// Opens the window of `place` at it.
pub(crate) fn open_place(app: &AppHandle, place: Place) {
    places::open(&OpenWindows(app), place);
}

/// Brings the window a sign-in began in back once the browser is done.
pub(crate) fn show_signing_in(app: &AppHandle) {
    OpenWindows(app).bring_forward(places::signs_in(setup_shows(app)));
}

/// The place the window `label` was asked for, once.
pub(crate) fn take_place(app: &AppHandle, label: &str) -> Option<AskedPlace> {
    kept(app).places.take(AppWindow::of(label)?)
}

fn setup_shows(app: &AppHandle) -> bool {
    kept(app)
        .setup
        .show(crate::settings_store::get_settings(app).onboarding_completed)
}

/// The start of the app shows its window.
pub(crate) fn start_shows(app: &AppHandle) {
    kept(app).start_shows.store(true, Ordering::SeqCst);
}

/// The main window says that a screen of the setup shows, or none. With the
/// first none after a start that showed a window, those come too that were
/// open last (`start_page`).
pub(crate) fn setup_screens(app: &AppHandle, show: bool) {
    let kept = kept(app);
    kept.setup.tell(show);
    if !show && kept.start_shows.swap(false, Ordering::SeqCst) {
        show_or_make(
            app,
            start_page::opens(&crate::settings_store::get_settings(app)),
        );
    }
}

/// The page of the window `label` is loaded anew, or the window is gone.
pub(crate) fn page_gone(app: &AppHandle, label: &str) {
    if label == app_windows::MAIN {
        if let Some(kept) = app.try_state::<Kept>() {
            kept.setup.page_gone();
        }
    }
}

/// Somebody opened a window: a use of it, which holds a restart for a
/// package replaced on disk off for a while.
pub(crate) fn opened_by_person(app: &AppHandle) {
    super::package_replaced::window_heard(
        app,
        danywhere_core::updates::replaced::WindowSignal::OpenedByPerson,
    );
}

/// The window `label` got the focus or lost it.
pub(crate) fn focused(app: &AppHandle, label: &str, focused: bool) {
    kept(app).in_front.focused(label, focused);
    #[cfg(target_os = "macos")]
    if focused {
        super::window_space::look_again(app);
    }
    crate::shortcut::profile_sync::own_window_changed(app);
    if !focused && danywhere_platform::own_focus::may_be_kept() {
        look_until_the_focus_is_known(app);
    }
}

/// How often DanyWhere looks where the focus is while a grab may hide it.
const LOOK_EVERY: std::time::Duration = std::time::Duration::from_millis(250);

/// X11: a window of DanyWhere's own was told of a focus lost, which a grab of
/// the keyboard does too (`danywhere_platform::own_focus`). Where the focus
/// really goes under that grab, as a window switcher moves it, nobody tells
/// the window a second time: DanyWhere looks until one of its windows has the
/// focus again or it is gone, and has the shortcuts follow then.
fn look_until_the_focus_is_known(app: &AppHandle) {
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("focus-under-a-grab".into())
        .spawn(move || loop {
            std::thread::sleep(LOOK_EVERY);
            let in_front = &kept(&app).in_front;
            if in_front.worked_in(|| false).is_some() {
                return;
            }
            if in_front
                .worked_in(danywhere_platform::own_focus::kept)
                .is_none()
            {
                crate::shortcut::profile_sync::own_window_changed(&app);
                return;
            }
        });
    if let Err(error) = spawned {
        warn!("No thread to look where the focus went: {error}");
    }
}

/// The label of DanyWhere's own window the person works in now, if one is
/// in front, also while a shortcut's key is held down there (X11,
/// `danywhere_platform::own_focus`). Waits for no window.
pub(crate) fn worked_in(app: &AppHandle) -> Option<String> {
    app.try_state::<Kept>()?
        .in_front
        .worked_in(danywhere_platform::own_focus::kept)
}

/// The label of the one window that says what every window hears of and the
/// person is to read once. Waits for no window.
pub(crate) fn telling(app: &AppHandle) -> String {
    app.try_state::<Kept>()
        .map_or(app_windows::MAIN.to_string(), |kept| {
            kept.in_front.telling()
        })
}

/// The turn to give the windows their size.
pub(crate) fn zooming(app: &AppHandle) -> std::sync::MutexGuard<'_, ()> {
    kept(app)
        .zooming
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// The label of the window of the app's own that is in front now, if any.
/// Waits for no window.
pub(crate) fn in_front(app: &AppHandle) -> Option<String> {
    app.try_state::<Kept>()?.in_front.now()
}

/// `window` shows now.
pub(crate) fn shown(app: &AppHandle, window: AppWindow) {
    kept(app).in_front.shown(window.label());
    if kept(app).open.opened(window, true) {
        keep_for_next_start(app);
    }
}

/// The window `label` was taken off the screen: closed by the person.
pub(crate) fn closed(app: &AppHandle, label: &str) {
    let kept = kept(app);
    kept.in_front.hidden(label);
    crate::shortcut::profile_sync::own_window_changed(app);
    if AppWindow::of(label).is_some_and(|window| kept.open.opened(window, false)) {
        keep_for_next_start(app);
    }
}

/// The settings window shows `page` now, by its own name for it.
pub(crate) fn settings_page(app: &AppHandle, page: &str) {
    kept(app).open.page(page);
    keep_for_next_start(app);
}

/// Has the settings keep which windows are open, on a thread of its own,
/// where the next start asks for it.
pub(crate) fn keep_for_next_start(app: &AppHandle) {
    if crate::settings_store::get_settings(app).start_page != StartPage::LastShown {
        return;
    }
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("windows-kept".into())
        .spawn(move || {
            if let Err(error) = kept(&handle).open.keep(&AppSide::of(&handle)) {
                warn!("The windows open now aren't kept for the next start: {error}");
            }
        });
    if let Err(error) = spawned {
        warn!("No thread to keep the windows open now for the next start: {error}");
    }
}

/// Shows `windows` one after the other, the last one in front; each is made
/// first where there is none yet. Waits for nothing then: a window comes once
/// it is there.
fn show_or_make(app: &AppHandle, windows: Vec<AppWindow>) {
    let mut missing = windows.into_iter().peekable();
    while missing
        .peek()
        .is_some_and(|window| main_window::show(app, *window))
    {
        missing.next();
    }
    if missing.peek().is_none() {
        return;
    }
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("window-made".into())
        .spawn(move || {
            let kept = kept(&handle);
            let _making = kept.making.lock().unwrap_or_else(PoisonError::into_inner);
            for window in missing {
                // Asked for twice before it was there: one is made.
                if main_window::show(&handle, window) {
                    continue;
                }
                match make(&handle, window) {
                    Ok(()) => {
                        main_window::show(&handle, window);
                    }
                    Err(error) => {
                        error!("Failed to make the window {}: {error}", window.label());
                    }
                }
            }
        });
    if let Err(error) = spawned {
        error!("No thread to make a window: {error}");
    }
}

/// Makes `window`, one beside the main window, hidden. Never on the main
/// thread (Windows).
fn make(app: &AppHandle, window: AppWindow) -> tauri::Result<()> {
    let began = std::time::Instant::now();
    let made = main_window::builder(app, window, &title(app, window)).build()?;
    let bar = app
        .try_state::<main_window::TitleBar>()
        .map_or(0.0, |bar| bar.0);
    main_window::finish(app, &made, window, bar);
    // The manual's place is chosen as it shows, beside what is open then
    // (`main_window::show`).
    if window == AppWindow::Settings {
        beside_the_main_window(app, &made);
    }
    log::info!(
        "The window {} is made, in {:?}",
        window.label(),
        began.elapsed()
    );
    Ok(())
}

/// macOS: `window` begins a step below and beside the main window, whose
/// place DanyWhere itself chose, so far that the main window's list still
/// shows beside it. The other systems choose where a new window goes.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
fn beside_the_main_window(app: &AppHandle, window: &tauri::WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        /// To the right and down, in points; a screen too small for it gets
        /// the window as far as it goes (`main_window::fit`).
        const STEP: (f64, f64) = (160.0, 56.0);
        let Some(main) = app.get_webview_window(app_windows::MAIN) else {
            return;
        };
        let (Ok(place), Ok(scale)) = (main.outer_position(), main.scale_factor()) else {
            return;
        };
        let place = place.to_logical::<f64>(scale);
        if let Err(error) = window.set_position(tauri::LogicalPosition::new(
            place.x + STEP.0,
            place.y + STEP.1,
        )) {
            warn!("The settings window isn't placed beside the main one: {error}");
        }
    }
}

/// The editor's sheet; none where the app's data folder was unknown at the
/// start (`lib.rs`).
pub(crate) fn editor_sheet(app: &AppHandle) -> Option<Arc<EditorSheet>> {
    app.try_state::<Arc<EditorSheet>>()
        .map(|sheet| sheet.inner().clone())
}

/// Titles the editor's window as its sheet is titled now. Waits for nothing:
/// the title it has now is not asked for, which the main thread answers.
pub(crate) fn retitle_editor(app: &AppHandle) {
    let Some(made) = app.get_webview_window(app_windows::EDITOR) else {
        return;
    };
    if let Err(error) = made.set_title(&title(app, AppWindow::Editor)) {
        warn!("The editor's window keeps its title: {error}");
    }
}

/// The title of `window`, one beside the main window, in the app's language.
/// The editor's is the person's own, to the letter, since History names a
/// dictation's window by it.
fn title(app: &AppHandle, window: AppWindow) -> String {
    let locale = crate::settings_store::get_settings(app).app_language;
    let strings = danywhere_core::tray_i18n::get_tray_translations(Some(locale));
    if window == AppWindow::Editor {
        return editor_sheet(app)
            .and_then(|sheet| sheet.title())
            .unwrap_or(strings.menu_bar_editor);
    }
    danywhere_core::variant::titled_after(
        &app.package_info().name,
        match window {
            AppWindow::Manual => &strings.menu_bar_manual,
            AppWindow::Main | AppWindow::Settings | AppWindow::Editor => &strings.menu_bar_settings,
        },
        cfg!(target_os = "macos"),
    )
}

/// The app's language changed: the titles of the windows beside the main one
/// follow.
pub(crate) fn follow_language(app: &AppHandle) {
    for window in [AppWindow::Settings, AppWindow::Manual, AppWindow::Editor] {
        let Some(made) = app.get_webview_window(window.label()) else {
            continue;
        };
        if let Err(error) = made.set_title(&title(app, window)) {
            warn!(
                "The title of the window {} doesn't follow the language: {error}",
                window.label()
            );
        }
    }
}
