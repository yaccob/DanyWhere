//! DanyWhere: the app's side of `danywhere_core::updates::announce`: the
//! announcer kept in Tauri's state with a thread of its own, which runs its
//! looks one after the other (a version found, the end of a dictation, the
//! quiet minute over), so neither the window's command nor the
//! coordinator's thread waits for the settings or the system; the system's
//! notification through tauri-plugin-notification, as the sign-in to a
//! server uses it (Notification Center on macOS, a toast on Windows, the
//! desktop's notification server over D-Bus on Linux), and what a click on
//! it does: the main window opens with what is new (`UpdateNewsAsked`).
//! The plugin reports the click on all three (on Windows only while the
//! toast is on screen); where none comes, the next opening of the app does
//! the same, once (`app_opened`: the Dock or Spotlight on macOS, a second
//! start, the tray's icon on Windows).

use crate::app_events::{UpdateAnnounced, UpdateNewsAsked};
use crate::app_ports::AppSide;
use danywhere_core::settings::{AppSettings, SettingsFile};
use danywhere_core::settings_access::SettingsAccess;
use danywhere_core::transcription_coordinator::DictationPhase;
use danywhere_core::updates::announce::{AnnounceHost, Announcer, SystemNotice};
use danywhere_transcription::transcription::TranscriptionManager;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use tauri_specta::Event as _;

/// The key of the notification's extra payload that names its version.
const VERSION_KEY: &str = "danywhere_update_version";

/// The announcer and its thread, kept in Tauri's state.
pub struct Announcing {
    announcer: Announcer,
    poke: Mutex<Poke>,
    wake: Condvar,
}

/// What the thread is to do next.
#[derive(Default)]
struct Poke {
    /// The answer of the newest look for an update, not handed on yet.
    found: Option<Option<String>>,
    /// Look whether the version found is due now.
    look: bool,
}

/// Now, in milliseconds of the wall clock.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// The app as the announcer reaches it.
struct Host<'a> {
    app: &'a AppHandle,
    side: AppSide,
}

impl SettingsAccess for Host<'_> {
    fn settings_file(&self) -> Box<dyn SettingsFile + '_> {
        self.side.settings_file()
    }
}

impl AnnounceHost for Host<'_> {
    fn now(&self) -> u64 {
        now()
    }

    fn phase(&self) -> DictationPhase {
        crate::app_surface::phase_now(self.app)
    }

    fn other_work(&self) -> bool {
        self.app
            .try_state::<Arc<TranscriptionManager>>()
            .is_some_and(|manager| manager.job_active())
    }

    fn installed(&self) -> String {
        // A version Homebrew or apt put on disk meanwhile is no update.
        crate::app_ports::package_replaced::installed_now(self.app)
    }

    fn window_in_front(&self) -> bool {
        self.app.get_webview_window("main").is_some_and(|window| {
            window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false)
        })
    }

    fn notify(&self, notice: &SystemNotice) -> Result<(), String> {
        self.app
            .notification()
            .builder()
            .title(&notice.title)
            .body(&notice.body)
            .extra(VERSION_KEY, &notice.version)
            .show()
            .map_err(|error| error.to_string())
    }

    fn announced(&self, version: &str) {
        let event = UpdateAnnounced {
            version: version.to_string(),
        };
        if let Err(error) = event.emit(self.app) {
            log::warn!("Cannot tell the window that update {version} was announced: {error}");
        }
        crate::tray::update_tray_menu(self.app);
    }
}

/// The tray's and the menu bar's "Check for Updates…": the window comes
/// forward and looks. Looking by hand always works, also with the setting
/// `never` (A232); only a copy whose updates are locked has no such line.
pub(crate) fn look_by_hand(app: &AppHandle) {
    if crate::update_checks::looking_locked() {
        return;
    }
    crate::app_ports::main_window::show_main_window(app);
    let _ = tauri_specta::Event::emit(&crate::app_events::CheckForUpdates, app);
}

/// Keeps the announcer in Tauri's state, starts its thread and hears the
/// clicks on its notifications.
pub(crate) fn start(app: &AppHandle) {
    let announcing = Arc::new(Announcing {
        announcer: Announcer::default(),
        poke: Mutex::new(Poke::default()),
        wake: Condvar::new(),
    });
    app.manage(Arc::clone(&announcing));
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("update-announce".to_string())
        .spawn(move || run(&handle, &announcing));
    if let Err(error) = spawned {
        log::error!("No thread to announce updates: {error}");
    }
    let handle = app.clone();
    let heard = app.notification().on_action(move |performed| {
        let version = performed
            .notification()
            .and_then(|notification| notification.extra().get(VERSION_KEY))
            .and_then(|version| version.as_str())
            .map(str::to_string);
        if let (Some(version), "tap") = (version, performed.action_id()) {
            open_news(&handle, &version);
        }
    });
    if let Err(error) = heard {
        log::warn!("Clicks on the notification of an update aren't heard: {error}");
    }
}

/// The thread: each poke, and each wait the last look asked for, runs a
/// look.
fn run(app: &AppHandle, announcing: &Announcing) {
    let mut next: Option<u64> = None;
    loop {
        let poke = {
            let mut poke = announcing
                .poke
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            while poke.found.is_none() && !poke.look {
                match next {
                    Some(wait) => {
                        let (woken, timeout) = announcing
                            .wake
                            .wait_timeout(poke, Duration::from_millis(wait))
                            .unwrap_or_else(PoisonError::into_inner);
                        poke = woken;
                        if timeout.timed_out() {
                            poke.look = true;
                        }
                    }
                    None => {
                        poke = announcing
                            .wake
                            .wait(poke)
                            .unwrap_or_else(PoisonError::into_inner)
                    }
                }
            }
            std::mem::take(&mut *poke)
        };
        let host = Host {
            app,
            side: AppSide::of(app),
        };
        next = match poke.found {
            Some(found) => {
                let next = announcing.announcer.found(&host, found.as_deref());
                // The dot and the menu's line follow what was found.
                crate::tray::update_tray_menu(app);
                next
            }
            None => announcing.announcer.look(&host),
        };
    }
}

fn announcing(app: &AppHandle) -> Option<tauri::State<'_, Arc<Announcing>>> {
    app.try_state::<Arc<Announcing>>()
}

impl Announcing {
    fn poke(&self, change: impl FnOnce(&mut Poke)) {
        change(&mut self.poke.lock().unwrap_or_else(PoisonError::into_inner));
        self.wake.notify_one();
    }
}

/// What the window's look for an update answered: the newest version, or
/// none. The window's footer lists it as a notice while it shows (not
/// skipped); the tray shows it with its dot and top line instead of that
/// notice's mark and line; the announcer announces it once it may.
pub(crate) fn report(app: &AppHandle, version: Option<String>) {
    let settings = crate::settings_store::get_settings(app);
    let installed = app.package_info().version.to_string();
    let shows = version.as_deref().and_then(|found| {
        danywhere_core::updates::announce::shows(&settings, &installed, found, now())
    });
    danywhere_core::notices::report_update(&AppSide::of(app), shows);
    found(app, version);
}

/// The answer of a look, handed to the announcer's thread.
fn found(app: &AppHandle, version: Option<String>) {
    if let Some(announcing) = announcing(app) {
        announcing.poke(|poke| poke.found = Some(version));
    }
}

/// The dictation's phase changed; its end wakes a look.
pub(crate) fn phase_changed(app: &AppHandle, from: DictationPhase, to: DictationPhase) {
    if let Some(announcing) = announcing(app) {
        if announcing.announcer.phase_changed(from, to, now()) {
            announcing.poke(|poke| poke.look = true);
        }
    }
}

/// A hold shortcut alone was released too soon: no dictation ended.
pub(crate) fn held_too_short(app: &AppHandle) {
    if let Some(announcing) = announcing(app) {
        announcing.announcer.held_too_short();
    }
}

/// The version the tray's dot and its top line show, with `settings`.
pub(crate) fn shown(app: &AppHandle, settings: &AppSettings) -> Option<String> {
    let installed = app.package_info().version.to_string();
    announcing(app)?
        .announcer
        .shown(settings, &installed, now())
}

/// The person asked for the news of `version`: the notification's click or
/// the menu's top line. The window opens with them.
pub(crate) fn open_news(app: &AppHandle, version: &str) {
    if let Some(announcing) = announcing(app) {
        announcing.announcer.clicked();
    }
    crate::app_ports::main_window::show_main_window(app);
    ask_window(app, version);
}

/// The menu's top line: the news of the version it names.
pub(crate) fn open_shown_news(app: &AppHandle) {
    let settings = crate::settings_store::get_settings(app);
    match shown(app, &settings) {
        Some(version) => open_news(app, &version),
        None => crate::app_ports::main_window::show_main_window(app),
    }
}

/// The person opened the app, whose windows came back: where the click on
/// an announcement's notification didn't come, the news open in the main
/// window, once.
pub(crate) fn app_opened(app: &AppHandle) {
    let Some(version) = announcing(app).and_then(|announcing| announcing.announcer.app_opened())
    else {
        return;
    };
    let settings = crate::settings_store::get_settings(app);
    // Only while it still waits: not once installed or skipped.
    if shown(app, &settings).as_deref() == Some(version.as_str()) {
        crate::app_ports::main_window::show_main_window(app);
        ask_window(app, &version);
    }
}

fn ask_window(app: &AppHandle, version: &str) {
    if let Err(error) = (UpdateNewsAsked {
        version: version.to_string(),
    })
    .emit(app)
    {
        log::warn!("Cannot open the news of update {version} in the window: {error}");
    }
}
