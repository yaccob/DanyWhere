use danywhere_core::transcription_coordinator::TranscriptionCoordinator;
#[cfg(unix)]
use log::debug;
use log::warn;
use tauri::{AppHandle, Manager};

#[cfg(target_os = "macos")]
use signal_hook::consts::SIGUSR1;
#[cfg(unix)]
use signal_hook::consts::SIGUSR2;
#[cfg(unix)]
use signal_hook::iterator::Signals;
#[cfg(unix)]
use std::thread;

/// Send a transcription input to the coordinator.
/// Used by signal handlers, CLI flags, and any other external trigger.
/// DanyWhere: it toggles as the workflow of the profile that applies now
/// says (`workflow::commands::remote`, the workflow kept since the last
/// change of the settings): out of the lists, as a tap of the first start
/// shortcut, and with `post_process` as after an instruction shortcut
/// without an instruction.
pub fn send_transcription_input(app: &AppHandle, post_process: bool, source: &str) {
    let Some(c) = app.try_state::<TranscriptionCoordinator>() else {
        warn!("TranscriptionCoordinator not initialized");
        return;
    };
    let settings = crate::settings_store::get_settings(app);
    let frontmost = danywhere_core::app_profiles::frontmost_if_choosing(
        &settings,
        &danywhere_platform::window_capture::SystemFrontmost,
    );
    let now = danywhere_core::app_profiles::settings_now(&settings, frontmost.as_deref());
    let kept = crate::shortcut::profile_sync::kept_workflows(app).of(
        &now,
        danywhere_core::append_text::KeyPlatform::current(),
        now.keyboard_implementation,
    );
    let values = danywhere_core::profiles::ProfileValues::from_settings(&now);
    match danywhere_core::workflow::commands::remote(&kept, &values, post_process) {
        Some(toggle) => c.send_external_input(&toggle.binding_id, source, toggle.end),
        None => warn!("{source}: no start or hold shortcut to toggle as"),
    }
}

/// Listen for Unix signals that remotely toggle transcription.
///
/// SIGUSR2 toggles plain transcription on all Unix platforms. SIGUSR1
/// (transcription with post-processing) is only handled on macOS: on Linux,
/// WebKitGTK's JavaScriptCore garbage collector sends SIGUSR1 to its own
/// threads to suspend them, so handling it caused phantom recordings on every
/// GC cycle (#1660). Linux users should use `handy --toggle-post-process`
/// instead.
#[cfg(unix)]
pub fn setup_signal_handler(app_handle: AppHandle) {
    #[cfg(target_os = "macos")]
    let mut signals =
        Signals::new([SIGUSR1, SIGUSR2]).expect("failed to register transcription signal handlers");
    #[cfg(not(target_os = "macos"))]
    let mut signals =
        Signals::new([SIGUSR2]).expect("failed to register transcription signal handlers");
    #[cfg(target_os = "macos")]
    debug!("Signal handlers registered (SIGUSR1, SIGUSR2)");
    #[cfg(not(target_os = "macos"))]
    debug!("Signal handler registered (SIGUSR2; SIGUSR1 is left to WebKitGTK)");
    thread::spawn(move || {
        for sig in signals.forever() {
            let (post_process, signal_name) = match sig {
                #[cfg(target_os = "macos")]
                SIGUSR1 => (true, "SIGUSR1"),
                SIGUSR2 => (false, "SIGUSR2"),
                _ => continue,
            };
            debug!("Received {signal_name}");
            send_transcription_input(&app_handle, post_process, signal_name);
        }
    });
}

/// DanyWhere: how long the app's end after a signal may take before the
/// process ends without it.
#[cfg(unix)]
const END_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

/// DanyWhere: SIGTERM (a log-out, a shutdown, `kill`), SIGINT (Ctrl+C in a
/// terminal) and SIGHUP (its terminal closed) end the app as its own Quit
/// does, instead of the process at once: first what the recorder changed
/// in the system goes back (a muted output, a raised microphone level),
/// then the app exits through `RunEvent::Exit`. An end that takes longer
/// than [`END_WITHIN`], or a second signal, ends the process at once.
#[cfg(unix)]
pub fn end_on_signals(app_handle: AppHandle) {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    let mut signals = match Signals::new([SIGTERM, SIGINT, SIGHUP]) {
        Ok(signals) => signals,
        Err(error) => {
            warn!("Can't handle the signals that end the app ({error}); they end it at once");
            return;
        }
    };
    thread::spawn(move || {
        let mut ending = false;
        for signal in signals.forever() {
            if ending {
                std::process::exit(128 + signal);
            }
            ending = true;
            log::info!("Signal {signal}: the app ends");
            thread::spawn(move || {
                thread::sleep(END_WITHIN);
                warn!("The app's end took too long; the process ends now");
                std::process::exit(128 + signal);
            });
            if let Some(recorder) = app_handle
                .try_state::<std::sync::Arc<danywhere_audio::recorder::AudioRecordingManager>>()
            {
                recorder.put_back_at_exit();
            }
            app_handle.exit(0);
        }
    });
}
