//! DanyWhere: the app's side of `danywhere_core::problem_report`: what the
//! app knows when the person opens "Report a Problem" on the page About,
//! gathered raw. The core decides what of it goes into the report; nothing
//! here leaves the app.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use danywhere_core::notices::{self, NoticeAsked, NoticeStore};
use danywhere_core::problem_report::{
    self, Accessibility, Facts, Installed, Os, SelectedModel, Session,
};
use danywhere_transcription::model::ModelManager;
use danywhere_transcription::speech_devices;
use danywhere_transcription::transcription::TranscriptionManager;
use tauri::{AppHandle, Manager};

/// How long the report waits for the speech helper to name its devices the
/// first time (`--info` may take up to a minute): past it the GPU's line is
/// left out, and the read goes on for the next time.
const DEVICES_WAIT: Duration = Duration::from_secs(2);

/// What the app knows now, gathered once when the person opens the report,
/// about the notice `asked` where its panel asked for it. Nothing here waits
/// longer than [`DEVICES_WAIT`]; runs off the main thread.
pub fn facts(app: &AppHandle, asked: Option<NoticeAsked>) -> Facts {
    let settings = crate::dictation_place::settings_seen_from(app, problem_report::SEEN_FROM);
    let os = os_of(std::env::consts::OS);
    let speech = app.try_state::<crate::app_managers::SpeechHelper>();
    let gpus: Vec<String> = speech
        .as_ref()
        .and_then(|speech| {
            let devices = Arc::clone(speech.devices());
            match devices.known() {
                Some(known) => Some(known),
                None => app
                    .try_state::<DevicesRead>()?
                    .0
                    .within(DEVICES_WAIT, move || devices.get().ok())
                    .flatten(),
            }
        })
        .unwrap_or_default()
        .into_iter()
        .filter(speech_devices::SpeechDevice::is_gpu)
        .map(|device| device.name)
        .collect();
    // What the model ran on, not whether there is a GPU: the helper falls
    // back to the CPU after a GPU that failed and while it prepares it. Once
    // the model was let go, what the helper held it on last.
    let ran_on = app
        .try_state::<Arc<TranscriptionManager>>()
        .and_then(|transcription| {
            problem_report::ran_on_of(
                transcription.current_backend().as_deref(),
                transcription.last_helper_backend().as_deref(),
            )
        });
    Facts {
        version: env!("CARGO_PKG_VERSION").to_string(),
        commit: crate::build_info::COMMIT.to_string(),
        os,
        os_version: tauri_plugin_os::version().to_string(),
        distribution: (os == Os::Linux).then(linux_distribution).flatten(),
        arch: std::env::consts::ARCH.to_string(),
        installed: installed(),
        model: selected_model(app, &settings.selected_model, speech.as_deref()),
        place: crate::dictation_place::place_now(app, &settings),
        ran_on,
        gpu_name: gpus.into_iter().next(),
        last_notice: app
            .try_state::<NoticeStore>()
            .and_then(|store| notices::for_report_asked(&store, asked)),
        window_fault: notices::window_fault_asked(asked),
        accessibility: (os == Os::MacOs).then(|| {
            let state = danywhere_platform::accessibility::state(&settings);
            if state.runs_without_accessibility() {
                Accessibility::ContinuedWithout
            } else if state.trusted() {
                Accessibility::Granted
            } else {
                Accessibility::NotGranted
            }
        }),
        display: (os == Os::Linux).then(|| {
            let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
            (
                session_of(
                    var("XDG_SESSION_TYPE").as_deref(),
                    var("WAYLAND_DISPLAY").is_some(),
                    var("DISPLAY").is_some(),
                ),
                var("XDG_CURRENT_DESKTOP"),
            )
        }),
    }
}

/// A read that runs on one thread at a time, kept in the app's state: an
/// opening of the report waits up to its limit for the read under way and
/// starts none of its own, so a helper whose `--info` hangs leaves one
/// thread waiting however often the report opens.
pub struct OneRead<T> {
    under_way: Mutex<Option<Arc<Slot<T>>>>,
}

struct Slot<T> {
    value: Mutex<Option<T>>,
    ready: Condvar,
}

impl<T> Default for OneRead<T> {
    fn default() -> Self {
        Self {
            under_way: Mutex::new(None),
        }
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<T: Clone + Send + 'static> OneRead<T> {
    /// What the read under way gives within `limit`, where none is under
    /// way what `read` gives, on a thread of its own; `None` past `limit`,
    /// while that thread goes on and ends by itself.
    pub fn within(&self, limit: Duration, read: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let slot = {
            let mut under_way = locked(&self.under_way);
            match under_way.as_ref() {
                Some(slot) if locked(&slot.value).is_none() => Arc::clone(slot),
                _ => {
                    let slot = Arc::new(Slot {
                        value: Mutex::new(None),
                        ready: Condvar::new(),
                    });
                    let filled = Arc::clone(&slot);
                    std::thread::Builder::new()
                        .name("danywhere-report-facts".to_string())
                        .spawn(move || {
                            let value = read();
                            *locked(&filled.value) = Some(value);
                            filled.ready.notify_all();
                        })
                        .ok()?;
                    *under_way = Some(Arc::clone(&slot));
                    slot
                }
            }
        };
        let value = locked(&slot.value);
        let (value, _) = slot
            .ready
            .wait_timeout_while(value, limit, |value| value.is_none())
            .unwrap_or_else(PoisonError::into_inner);
        value.clone()
    }
}

/// The read of the speech helper's devices for the report, one at a time.
#[derive(Default)]
pub struct DevicesRead(OneRead<Option<Vec<speech_devices::SpeechDevice>>>);

fn os_of(name: &str) -> Os {
    match name {
        "macos" => Os::MacOs,
        "windows" => Os::Windows,
        "linux" => Os::Linux,
        _ => Os::Other,
    }
}

/// The session's display server: what `XDG_SESSION_TYPE` says, else a
/// Wayland display, else an X display.
fn session_of(session_type: Option<&str>, wayland_display: bool, x_display: bool) -> Session {
    match session_type.map(str::to_ascii_lowercase).as_deref() {
        Some("wayland") => Session::Wayland,
        Some("x11") => Session::X11,
        _ if wayland_display => Session::Wayland,
        _ if x_display => Session::X11,
        _ => Session::Unknown,
    }
}

/// The distribution's `ID` in os-release (`ubuntu`).
fn linux_distribution() -> Option<String> {
    ["/etc/os-release", "/usr/lib/os-release"]
        .iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| distribution_of(&text))
}

fn distribution_of(os_release: &str) -> Option<String> {
    os_release.lines().find_map(|line| {
        let id = line.trim().strip_prefix("ID=")?;
        let id = id.trim_matches(|c| c == '"' || c == '\'');
        (!id.is_empty()).then(|| id.to_string())
    })
}

/// How the app was installed: the portable version and the Nix package by
/// their marks, else the package Tauri's bundler stamped into the program.
fn installed() -> Installed {
    use tauri::utils::config::BundleType;
    if crate::portable::is_portable() {
        return Installed::Portable;
    }
    if danywhere_core::env_vars::env_flag_enabled("DANYWHERE_DISABLE_UPDATER") {
        return Installed::Nix;
    }
    match tauri::utils::platform::bundle_type() {
        Some(BundleType::App | BundleType::Dmg) => Installed::MacApp,
        Some(BundleType::Msi) => Installed::Msi,
        Some(BundleType::Nsis) => Installed::Nsis,
        Some(BundleType::AppImage) => Installed::AppImage,
        Some(BundleType::Deb) => Installed::Deb,
        Some(BundleType::Rpm) => Installed::Rpm,
        _ => Installed::Unknown,
    }
}

/// The selected speech model with what the core needs to name it without
/// its file's name.
fn selected_model(
    app: &AppHandle,
    id: &str,
    speech: Option<&crate::app_managers::SpeechHelper>,
) -> Option<SelectedModel> {
    if id.is_empty() {
        return None;
    }
    // The report's line of the place says where it runs.
    let id = danywhere_core::model_choice::model_of(id);
    let models = app.try_state::<Arc<ModelManager>>();
    let info = models.as_ref().and_then(|models| models.get_model_info(id));
    let own_file = info.as_ref().is_some_and(|info| info.is_custom);
    let files_here = info.as_ref().is_some_and(|info| info.is_downloaded);
    let own_path = (files_here
        && (own_file || danywhere_core::catalog::descriptor_of(id).is_none()))
    .then(|| models.as_ref()?.get_model_path(id).ok())
    .flatten();
    let architecture = own_path
        .as_deref()
        .and_then(|path| speech?.family_of(path)?.architecture);
    let quantization_of = own_path
        .as_deref()
        .and_then(danywhere_transcription::speech_prepare::own_files::model_of)
        .map(str::to_string);
    Some(SelectedModel {
        id: id.to_string(),
        own_file,
        files_here,
        architecture,
        quantization_of,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn the_session_is_what_the_session_type_says_else_the_display_there_is() {
        assert_eq!(session_of(Some("wayland"), false, true), Session::Wayland);
        assert_eq!(session_of(Some("X11"), true, true), Session::X11);
        assert_eq!(session_of(Some("tty"), true, true), Session::Wayland);
        assert_eq!(session_of(None, false, true), Session::X11);
        assert_eq!(session_of(None, false, false), Session::Unknown);
    }

    #[test]
    fn the_distribution_is_the_id_of_os_release() {
        assert_eq!(
            distribution_of("NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\n").as_deref(),
            Some("ubuntu")
        );
        assert_eq!(
            distribution_of("ID_LIKE=arch\nID=\"endeavouros\"\n").as_deref(),
            Some("endeavouros")
        );
        assert_eq!(distribution_of("NAME=Linux\n"), None);
    }

    #[test]
    fn a_read_that_takes_too_long_is_given_up_and_one_in_time_is_taken() {
        let reads = OneRead::default();
        assert_eq!(reads.within(Duration::from_secs(5), || 7), Some(7));
        // A read that never ends (the helper's `--info` hanging) leaves the
        // report without it rather than the window waiting for it.
        let (_keep, never) = mpsc::channel::<()>();
        let hanging = reads.within(Duration::from_millis(20), move || {
            never.recv().ok();
            8
        });
        assert_eq!(hanging, None);
    }

    /// Opening the report again and again while the helper's `--info`
    /// hangs starts no second thread: each opening waits for the one read
    /// under way, and only once it ended does a new one start.
    #[test]
    fn at_most_one_read_waits_however_often_the_report_opens() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let reads = OneRead::default();
        let started = Arc::new(AtomicUsize::new(0));
        let (release, released) = mpsc::channel::<()>();
        let released = Arc::new(std::sync::Mutex::new(released));
        let read = |value: u32| {
            let started = Arc::clone(&started);
            let released = Arc::clone(&released);
            move || {
                started.fetch_add(1, Ordering::SeqCst);
                let _ = released
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .recv();
                value
            }
        };
        for value in 0..5 {
            assert_eq!(reads.within(Duration::from_millis(20), read(value)), None);
        }
        assert_eq!(started.load(Ordering::SeqCst), 1, "one thread reads");

        // The read under way ends while an opening waits for it: that
        // opening gets its answer.
        let release_later = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            release.send(()).expect("the read waits");
            release
        });
        assert_eq!(reads.within(Duration::from_secs(5), read(9)), Some(0));
        assert_eq!(started.load(Ordering::SeqCst), 1);
        let release = release_later.join().expect("released");

        // Once it ended, the next opening reads again.
        release.send(()).expect("the next read waits");
        assert_eq!(reads.within(Duration::from_secs(5), read(3)), Some(3));
        assert_eq!(started.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn each_system_is_known_by_its_name() {
        assert_eq!(os_of("macos"), Os::MacOs);
        assert_eq!(os_of("windows"), Os::Windows);
        assert_eq!(os_of("linux"), Os::Linux);
        assert_eq!(os_of("freebsd"), Os::Other);
    }
}
