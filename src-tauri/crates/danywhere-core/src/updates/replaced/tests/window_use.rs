//! Whether the app's own windows hold the restart up.

use super::*;

fn shown() -> WindowLook {
    WindowLook {
        shown: true,
        minimized: false,
    }
}

/// Either window on the screen counts: the settings may be open while the
/// main window is closed. The recording overlay is none of them.
#[test]
fn the_windows_look_as_one_that_shows_where_any_of_them_does() {
    use crate::app_windows::{OwnWindow, MAIN, OVERLAY, SETTINGS};
    let window = |label: &str, visible, minimized| OwnWindow {
        label: label.to_string(),
        visible,
        minimized,
        focused: false,
    };
    let closed = WindowLook::default();
    for (windows, look) in [
        (vec![], closed),
        (vec![window(MAIN, true, false)], shown()),
        (
            vec![window(MAIN, false, false), window(SETTINGS, true, false)],
            shown(),
        ),
        (
            vec![window(MAIN, true, true), window(SETTINGS, false, true)],
            closed,
        ),
        (
            vec![window(MAIN, false, false), window(OVERLAY, true, false)],
            closed,
        ),
    ] {
        assert_eq!(WindowLook::of(&windows), look, "{windows:?}");
    }
}

#[test]
fn a_window_counts_as_in_use_only_while_somebody_works_in_it() {
    let t0 = Instant::now();
    let window = WindowUse::default();
    assert!(
        !window.in_use(shown(), t0),
        "shown and never used: DanyWhere opened it, nobody worked in it"
    );
    window.used(t0);
    assert!(window.in_use(shown(), t0), "a key or a click in it");
    assert!(
        !window.in_use(WindowLook::default(), t0),
        "closed to the tray"
    );
    assert!(
        !window.in_use(
            WindowLook {
                shown: true,
                minimized: true
            },
            t0
        ),
        "minimized, where the system says so (not Linux on Wayland)"
    );
    let minute = Duration::from_secs(60);
    assert!(
        window.in_use(shown(), t0 + WINDOW_LEFT_AFTER - minute),
        "left for a while: somebody may come back to what they typed"
    );
    assert!(
        !window.in_use(shown(), t0 + WINDOW_LEFT_AFTER),
        "left alone for ten minutes, focused or not"
    );
    window.used(t0 + WINDOW_LEFT_AFTER + minute);
    assert!(window.in_use(shown(), t0 + 2 * WINDOW_LEFT_AFTER));
    // A use told late, for an earlier moment, doesn't take a later back.
    window.used(t0);
    assert!(window.in_use(shown(), t0 + 2 * WINDOW_LEFT_AFTER));
    assert!(WINDOW_USE_TOLD_EVERY < WINDOW_LEFT_AFTER);
}

/// Text typed in the settings window and not saved lives only in the
/// window: a restart would take it. It holds the restart up however the
/// window shows, closed to the tray, minimized or left for hours, until it
/// is saved, cancelled or typed back.
#[test]
fn unsaved_input_holds_the_restart_however_the_window_shows() {
    let t0 = Instant::now();
    let window = WindowUse::default();
    window.unsaved(MAIN, true);
    let looks = [
        shown(),
        WindowLook::default(),
        WindowLook {
            shown: true,
            minimized: true,
        },
    ];
    for look in looks {
        for later in [Duration::ZERO, WINDOW_LEFT_AFTER, 10 * WINDOW_LEFT_AFTER] {
            assert!(window.in_use(look, t0 + later), "{look:?} after {later:?}");
        }
    }
    window.unsaved(MAIN, false);
    for look in looks {
        assert!(!window.in_use(look, t0), "{look:?}: saved");
    }
}

/// The window's page loaded anew or the window gone: what was typed there
/// went with it, and the restart isn't held up by it for ever.
#[test]
fn a_page_loaded_anew_or_a_window_gone_holds_nothing_typed() {
    let window = WindowUse::default();
    let t0 = Instant::now();
    let hidden = WindowLook::default();
    window.unsaved(MAIN, true);
    assert!(window.in_use(hidden, t0));
    window.page_gone(MAIN);
    assert!(!window.in_use(hidden, t0));
}

/// A start hidden, as on the Mac with Homebrew (`--start-hidden`, launched
/// as Accessory) where the page, finding Accessibility not granted, shows
/// and focuses the window itself (`show_main_window_command`), and nobody
/// touches it: the restart comes once the package settled, not ten minutes
/// after the start.
#[test]
fn a_window_the_app_showed_itself_at_a_hidden_start_holds_nothing_up() {
    let t0 = Instant::now();
    let window = WindowUse::default();
    // The page shows the window: tao tells its focus gained, and lost
    // again where another application takes the front.
    window.heard(WindowSignal::Focused, t0);
    window.heard(WindowSignal::Focused, t0 + Duration::from_secs(1));
    // The package is replaced 40 s later and settles 20 s after that.
    assert!(
        !window.in_use(shown(), t0 + Duration::from_secs(60)),
        "shown and focused by DanyWhere, never used"
    );
    // The person's own opening, or a key in it, is a use.
    window.heard(WindowSignal::OpenedByPerson, t0 + Duration::from_secs(61));
    assert!(window.in_use(shown(), t0 + Duration::from_secs(62)));
    let other = WindowUse::default();
    other.heard(WindowSignal::Input, t0);
    assert!(other.in_use(shown(), t0 + Duration::from_secs(1)));
}

/// Another window of the app's own beside the main one.
const SETTINGS: &str = "settings";

/// Each window tells of its own text: one that says it holds none says
/// nothing of the text typed in another, which a restart would take.
#[test]
fn a_window_with_nothing_typed_doesnt_speak_for_another() {
    let t0 = Instant::now();
    let hidden = WindowLook::default();
    let window = WindowUse::default();
    window.unsaved(SETTINGS, true);
    window.unsaved(MAIN, false);
    assert!(window.in_use(hidden, t0), "typed in the settings");
    window.page_gone(MAIN);
    assert!(window.in_use(hidden, t0), "the other window's page is gone");
    window.unsaved(SETTINGS, false);
    assert!(!window.in_use(hidden, t0), "saved");
    window.unsaved(SETTINGS, true);
    window.page_gone(SETTINGS);
    assert!(!window.in_use(hidden, t0), "gone with its page");
}

/// The question goes to every window: the first answer isn't the answer
/// while another window hasn't said anything, and text typed in any of them
/// keeps the restart off, whichever answers last.
#[test]
fn every_window_answers_the_question() {
    let both = [MAIN.to_string(), SETTINGS.to_string()];
    let soon = Duration::from_millis(50);
    let window = WindowUse::default();

    let asked = window.ask(&both);
    window.answered(MAIN, asked, false);
    assert_eq!(
        window.answer_within(asked, soon),
        None,
        "the settings haven't answered"
    );
    window.answered(SETTINGS, asked, false);
    assert_eq!(window.answer_within(asked, soon), Some(false));

    for (typed, empty) in [(MAIN, SETTINGS), (SETTINGS, MAIN)] {
        let asked = window.ask(&both);
        window.answered(typed, asked, true);
        window.answered(empty, asked, false);
        assert_eq!(
            window.answer_within(asked, soon),
            Some(true),
            "typed in {typed}"
        );
        window.unsaved(typed, false);
    }
}

/// Text typed in one window is answer enough: nobody waits for the others.
#[test]
fn typed_text_is_answer_enough() {
    let window = WindowUse::default();
    let asked = window.ask(&[MAIN.to_string(), SETTINGS.to_string()]);
    window.answered(SETTINGS, asked, true);
    assert_eq!(
        window.answer_within(asked, Duration::from_millis(50)),
        Some(true)
    );
}
