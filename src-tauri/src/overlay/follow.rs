//! The poll that has the recording overlay follow the screen with the
//! focus while it shows a dictation, and has its pill name the profile the
//! dictation would end with while its recording runs. What follows, when
//! it moves and what it names the core decides
//! (`danywhere_core::overlay_follow`); this wires it: a thread that wakes
//! every `LOOK_EVERY` while the poll runs, asks for the profile itself and
//! sends the look at the screen to the main thread, where every show of
//! the overlay runs and the screens are asked.

use danywhere_core::app_profiles::{shown_of, CurrentDictation};
use danywhere_core::overlay_follow::{self, ProfileAsk, Screen, System, LOOK_EVERY};
use danywhere_core::settings::AppSettings;
use danywhere_core::transcription_coordinator::DictationPhase;
use danywhere_platform::window_capture::SystemFrontmost;
use tauri::{AppHandle, Manager};

use super::screen::{overlay_monitor_quietly, screen_of};

/// The system and session the app runs in, as far as following goes.
fn this_system() -> System {
    #[cfg(target_os = "macos")]
    {
        System::MacOs
    }
    #[cfg(target_os = "windows")]
    {
        System::Windows
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        if danywhere_platform::utils::is_wayland() {
            System::Wayland
        } else {
            System::X11
        }
    }
}

/// The overlay was placed on `screen` to show `state`, on the main thread:
/// a dictation's look begins the poll where none runs, anything else ends
/// it.
pub(super) fn placed(app: &AppHandle, state: &str, screen: Option<Screen>) {
    let follows_here = overlay_follow::runs_on(this_system());
    let Some(poll) = crate::app_ports::dictation_state(app)
        .overlay_follow()
        .placed(state, screen, follows_here)
    else {
        return;
    };
    let handle = app.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("overlay-follow".to_string())
        .spawn(move || run(handle, poll))
    {
        log::warn!("The overlay can't follow the screen with the focus: {error}");
        crate::app_ports::dictation_state(app)
            .overlay_follow()
            .stop();
    }
}

/// The overlay was placed on `screen` as it shows, on the main thread, by
/// neither a show nor a look of the poll: its place was changed in the
/// settings, or it took the room for what it says of a key lock.
pub(super) fn placed_again(app: &AppHandle, screen: Option<Screen>) {
    crate::app_ports::dictation_state(app)
        .overlay_follow()
        .placed_again(screen);
}

/// The overlay hid: the poll ends.
pub(super) fn stop(app: &AppHandle) {
    crate::app_ports::dictation_state(app)
        .overlay_follow()
        .stop();
}

/// A look that takes longer than this is named in the log.
const SLOW_LOOK: std::time::Duration = std::time::Duration::from_millis(20);

/// The poll's thread: every `LOOK_EVERY`, until the poll is over, a look at
/// the screen on the main thread and one at the profile here; a look at
/// the screen is sent only once the last is back
/// (`OverlayFollow::begin_look`), so a main thread that is busy gets no
/// pile of them.
fn run(app: AppHandle, poll: u64) {
    loop {
        std::thread::sleep(LOOK_EVERY);
        let follow = crate::app_ports::dictation_state(&app);
        if !follow.overlay_follow().polling(poll) {
            return;
        }
        if follow.overlay_follow().begin_look(poll) {
            let on_main = app.clone();
            if app
                .run_on_main_thread(move || look_on_main(&on_main, poll))
                .is_err()
            {
                return;
            }
        }
        name_profile(&app, poll);
    }
}

/// One look of `poll` at the screen, on the main thread: the overlay moves
/// to another one where the core says so.
fn look_on_main(app: &AppHandle, poll: u64) {
    let began = std::time::Instant::now();
    let dictation = crate::app_ports::dictation_state(app);
    let monitor = overlay_monitor_quietly(app);
    // Placed under the follower's lock: a hide or a show from another
    // thread comes before the look or after the placement.
    dictation
        .overlay_follow()
        .look(poll, monitor.as_ref().map(screen_of), |_, state| {
            if let Some(monitor) = &monitor {
                super::move_overlay_on_main(app, state, monitor);
            }
        });
    let took = began.elapsed();
    if took > SLOW_LOOK {
        log::debug!("A look of the overlay's poll took {took:?}");
    }
}

/// While the recording shows, the pill names the profile its dictation
/// would end with if it ended now, asked at every look: by the end the key
/// that holds it would make by its release, which the coordinator's own
/// steps say (`PhaseBoard::end_if_let_go`), followed as the real end is. On
/// the poll's thread: it plays a step of the coordinator, which the main
/// thread needn't wait for, and telling the overlay waits for nobody.
fn name_profile(app: &AppHandle, poll: u64) {
    let board = crate::app_surface::phase_board(app);
    if !matches!(board.now(), DictationPhase::Recording { shown: true, .. }) {
        return;
    }
    let dictation = crate::app_ports::dictation_state(app);
    let follow = dictation.overlay_follow();
    let session = dictation.sessions().current();
    let stored = crate::settings_store::get_settings(app);
    let front = danywhere_core::app_profiles::frontmost_if_choosing(&stored, &SystemFrontmost);
    let start = app.state::<CurrentDictation>().own();
    let held = || {
        board.end_if_let_go(
            || crate::coordinator_effects::keys_now(app),
            std::time::Instant::now(),
        )
    };
    follow.look_at_profile(
        poll,
        session,
        &ProfileAsk {
            stored: &stored,
            start: start.as_ref(),
            front: front.as_deref(),
            held: &held,
        },
        |profile| super::set_dictation_profile(app, &stored, profile.clone(), None),
    );
}

/// The end of the recording of session `session`
/// (`OverlayFollow::at_the_end`): the poll names no profile for it from
/// here on, `settle` chooses the dictation's profile
/// (`app_profiles::settle_at_end`) with `stored`, and where the poll left
/// another on the pill, the pill names the one the dictation ends with.
pub fn at_the_end<T>(
    app: &AppHandle,
    session: u64,
    stored: &AppSettings,
    settle: impl FnOnce() -> T,
) -> T {
    crate::app_ports::dictation_state(app)
        .overlay_follow()
        .at_the_end(
            session,
            || {
                let settled = settle();
                let own = app.state::<CurrentDictation>().own();
                (settled, shown_of(stored, own.as_ref()))
            },
            |profile| super::set_dictation_profile(app, stored, profile, None),
        )
}
