use danywhere_core::profiles::ProfileValues;
use danywhere_core::transcription_coordinator::TranscriptionCoordinator;
use danywhere_core::workflow::Kept;
#[cfg(unix)]
use log::debug;
use log::warn;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

#[cfg(target_os = "macos")]
use signal_hook::consts::SIGUSR1;
#[cfg(unix)]
use signal_hook::consts::SIGUSR2;
#[cfg(unix)]
use signal_hook::iterator::Signals;
#[cfg(unix)]
use std::thread;

/// Send a command from outside to the coordinator.
/// Used by signal handlers and CLI flags.
/// DanyWhere: it does what the workflow of the profile that applies now has
/// for it in the circle the dictation is in, and nothing where that circle
/// has no box for it (`workflow::commands::command`, the workflow kept
/// since the last change of the settings): out of the lists, it toggles as
/// a tap of the first start shortcut, and with `post_process` as after an
/// instruction shortcut without an instruction.
pub fn send_transcription_input(app: &AppHandle, post_process: bool, source: &str) {
    let Some(c) = app.try_state::<TranscriptionCoordinator>() else {
        warn!("TranscriptionCoordinator not initialized");
        return;
    };
    let (kept, values) = workflow_now(app);
    c.send_command(
        danywhere_core::workflow::commands::command(&kept, &values, post_process),
        source,
    );
}

/// DanyWhere: the toggle of the settings window's own field that dictates
/// into itself (`commands::field_dictation`): as `--toggle-transcription`,
/// but its button ends what it started in any circle
/// (`workflow::commands::remote`).
pub fn toggle_for_field(app: &AppHandle) {
    const SOURCE: &str = "instruction field";
    let Some(c) = app.try_state::<TranscriptionCoordinator>() else {
        warn!("TranscriptionCoordinator not initialized");
        return;
    };
    let (kept, values) = workflow_now(app);
    match danywhere_core::workflow::commands::remote(&kept, &values, false) {
        Some(toggle) => c.send_external_input(&toggle.binding_id, SOURCE, toggle.end),
        None => warn!("{SOURCE}: no start or hold shortcut to toggle as"),
    }
}

/// The workflow of the profile that applies now, with that profile's values.
fn workflow_now(app: &AppHandle) -> (Arc<Kept>, ProfileValues) {
    let settings = crate::settings_store::get_settings(app);
    let frontmost = danywhere_core::app_profiles::frontmost_if_choosing(
        &settings,
        &crate::app_ports::AppSide::of(app),
    );
    let now = danywhere_core::app_profiles::settings_now(&settings, frontmost.as_deref());
    let kept = crate::shortcut::profile_sync::kept_workflows(app).of(
        &now,
        danywhere_core::append_text::KeyPlatform::current(),
        now.keyboard_implementation,
    );
    (kept, ProfileValues::from_settings(&now))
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
            // A restart for a replaced package under way hears that a
            // signal ends the app: its word tells Linux's starter that this
            // end may be the one its own TERM asked for.
            crate::app_ports::package_replaced::app_ends(
                &app_handle,
                danywhere_core::updates::replaced::Ending::Signal,
            );
            app_handle.exit(0);
        }
    });
}

/// What a second start of the program asks of the one that runs, by its
/// arguments (`tauri_plugin_single_instance`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SecondStart {
    /// `--toggle-transcription` (`false`) or `--toggle-post-process`.
    Toggle { post_process: bool },
    /// `--cancel`.
    Cancel,
    /// `--start-hidden`: the restart after a replaced package or an update
    /// that found this process still running hands its start over, and
    /// nobody asked for the window; it stays as it is.
    Hidden,
    /// Anything else: the person started it again, the window comes.
    ShowWindow,
}

/// What the second start with `args` asks for.
pub(crate) fn second_start(args: &[String]) -> SecondStart {
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    if has("--toggle-transcription") {
        SecondStart::Toggle {
            post_process: false,
        }
    } else if has("--toggle-post-process") {
        SecondStart::Toggle { post_process: true }
    } else if has("--cancel") {
        SecondStart::Cancel
    } else if has("--start-hidden") {
        SecondStart::Hidden
    } else {
        SecondStart::ShowWindow
    }
}

#[cfg(test)]
mod tests {
    use super::{second_start, SecondStart};

    fn of(args: &[&str]) -> SecondStart {
        let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        second_start(&args)
    }

    /// The restart's new process, handed over to the old one, shows no
    /// window; a start by the person does; remote control comes first.
    #[test]
    fn a_second_start_hidden_shows_no_window() {
        assert_eq!(of(&["danywhere", "--start-hidden"]), SecondStart::Hidden);
        assert_eq!(
            of(&["danywhere", "--start-hidden", "--debug"]),
            SecondStart::Hidden
        );
        assert_eq!(of(&["danywhere"]), SecondStart::ShowWindow);
        assert_eq!(of(&["danywhere", "--debug"]), SecondStart::ShowWindow);
        assert_eq!(
            of(&["danywhere", "--start-hidden", "--toggle-transcription"]),
            SecondStart::Toggle {
                post_process: false
            }
        );
        assert_eq!(
            of(&["danywhere", "--toggle-post-process"]),
            SecondStart::Toggle { post_process: true }
        );
        assert_eq!(
            of(&["danywhere", "--cancel", "--start-hidden"]),
            SecondStart::Cancel
        );
    }
}
