use super::*;
use danywhere_core::accessibility_choice::testing::{with_choice, with_system_trusted};
use std::cell::Cell;

/// The app in front as `capture_front` gets it: it records whether its
/// title was asked for, as an Apple event or Accessibility query would be.
fn front_app<'a>(
    id: &'a str,
    name: &'a str,
    asked: &'a Cell<bool>,
) -> impl FnOnce(WantsTitle) -> Option<(String, String, Option<String>)> + 'a {
    move |wants_title| {
        let title = wants_title(id, name).then(|| {
            asked.set(true);
            "Notes about the trip".to_string()
        });
        Some((id.to_string(), name.to_string(), title))
    }
}

/// [`title_source`] for the user's choice `skipped` and macOS answering
/// `trusted`.
fn source_for(skipped: bool, trusted: bool) -> TitleSource {
    let settings = with_choice(danywhere_core::settings::get_default_settings(), skipped);
    with_system_trusted(trusted, || {
        title_source(&crate::accessibility::state(&settings))
    })
}

#[test]
fn titles_come_through_accessibility_where_macos_grants_it() {
    assert_eq!(source_for(false, true), TitleSource::Accessibility);
}

#[test]
fn titles_come_by_apple_event_where_macos_refuses() {
    assert_eq!(source_for(false, false), TitleSource::AppleEvents);
    assert_eq!(source_for(true, false), TitleSource::AppleEvents);
}

#[test]
fn titles_come_by_apple_event_when_the_user_chose_to_go_without() {
    // Also once macOS grants Accessibility after onboarding: the mode
    // stays the mode, as Enigo stays off (analysis 2026-11-22, example
    // 2).
    assert_eq!(source_for(true, true), TitleSource::AppleEvents);
}

/// The app `capture` captured.
fn app_of(capture: FrontCapture) -> CapturedApp {
    match capture {
        FrontCapture::App(app) => app,
        other => panic!("no app was captured: {other:?}"),
    }
}

#[test]
fn an_excluded_app_is_never_asked_for_its_title() {
    let excluded = vec!["com.example.vault".to_string(), "Mail".to_string()];
    for (id, name) in [("com.example.vault", "Vault"), ("com.apple.mail", "Mail")] {
        let asked = Cell::new(false);
        // It is told apart from no app at all: History says why a
        // dictation there took no context along.
        assert_eq!(
            capture_front(front_app(id, name, &asked), &excluded),
            FrontCapture::Excluded
        );
        assert!(!asked.get(), "{name} was asked for its title");
    }
}

// DanyWhere: what a capture gave reaches the end of the recording as
// one of three: the app, that it is excluded, or nothing.

/// What the end of a recording takes when its capture gave `capture`.
fn through_the_slot(capture: FrontCapture) -> FrontCapture {
    let slot = CaptureSlot::new();
    slot.begin(4);
    slot.finish(4, capture);
    slot.take(4, Duration::ZERO)
}

#[test]
fn an_excluded_app_reaches_the_end_of_the_recording_as_excluded() {
    let excluded = vec!["com.example.vault".to_string()];
    let asked = Cell::new(false);
    let capture = capture_front(front_app("com.example.vault", "Vault", &asked), &excluded);
    assert_eq!(through_the_slot(capture), FrontCapture::Excluded);
}

#[test]
fn an_app_that_is_not_excluded_reaches_the_end_of_the_recording_as_captured() {
    let excluded = vec!["com.example.vault".to_string()];
    let asked = Cell::new(false);
    let capture = capture_front(front_app("com.apple.Notes", "Notes", &asked), &excluded);
    let app = app_of(through_the_slot(capture));
    assert_eq!(app.app_id, "com.apple.Notes");
    assert_eq!(app.title.as_deref(), Some("Notes about the trip"));
}

#[test]
fn no_app_in_front_is_nothing_captured() {
    // DanyWhere itself in front, or a system that names no app (Linux).
    let excluded = vec!["com.example.vault".to_string()];
    let capture = capture_front(|_| None, &excluded);
    assert_eq!(capture, FrontCapture::Nothing);
    assert_eq!(through_the_slot(capture), FrontCapture::Nothing);
    // Taken once: a second take finds nothing, whatever it gave.
    let slot = CaptureSlot::new();
    slot.begin(4);
    slot.finish(4, FrontCapture::Excluded);
    assert_eq!(slot.take(4, Duration::ZERO), FrontCapture::Excluded);
    assert_eq!(slot.take(4, Duration::ZERO), FrontCapture::Nothing);
}

/// `prime_front` with TextEdit in front as process `pid`, counting the
/// questions and answering with `answers`.
fn prime_textedit(
    pid: i32,
    excluded: bool,
    answered: &Mutex<AnsweredApps>,
    asked: &Cell<u32>,
    answers: bool,
) -> Option<bool> {
    let wants = move |_: &str, _: &str| !excluded;
    prime_front(
        || {
            Some((
                "com.apple.TextEdit".to_string(),
                "TextEdit".to_string(),
                pid,
            ))
        },
        &wants,
        answered,
        |_, _| {
            asked.set(asked.get() + 1);
            answers
        },
    )
}

#[test]
fn a_new_app_is_asked_ahead_until_it_has_answered() {
    let answered = Mutex::new(AnsweredApps::default());
    let asked = Cell::new(0);
    assert_eq!(
        prime_textedit(42, false, &answered, &asked, true),
        Some(true)
    );
    assert_eq!(prime_textedit(42, false, &answered, &asked, true), None);
    assert_eq!(asked.get(), 1, "an app that answered was asked again");
}

#[test]
fn an_app_that_did_not_answer_is_asked_ahead_again() {
    let answered = Mutex::new(AnsweredApps::default());
    let asked = Cell::new(0);
    assert_eq!(
        prime_textedit(42, false, &answered, &asked, false),
        Some(false)
    );
    assert_eq!(
        prime_textedit(42, false, &answered, &asked, true),
        Some(true)
    );
    assert_eq!(asked.get(), 2);
}

#[test]
fn an_excluded_app_is_not_asked_ahead() {
    let answered = Mutex::new(AnsweredApps::default());
    let asked = Cell::new(0);
    assert_eq!(prime_textedit(42, true, &answered, &asked, true), None);
    assert_eq!(asked.get(), 0);
}

#[test]
fn a_new_process_of_the_app_is_asked_ahead_again() {
    let answered = Mutex::new(AnsweredApps::default());
    let asked = Cell::new(0);
    assert_eq!(
        prime_textedit(42, false, &answered, &asked, true),
        Some(true)
    );
    assert_eq!(
        prime_textedit(43, false, &answered, &asked, true),
        Some(true)
    );
    assert_eq!(asked.get(), 2);
}

#[test]
fn the_answered_apps_stay_few() {
    let mut answered = AnsweredApps::default();
    for pid in 0..=(AnsweredApps::LIMIT as i32) {
        answered.mark("com.example.app", pid);
    }
    assert!(answered.apps.len() <= AnsweredApps::LIMIT);
    let newest = AnsweredApps::LIMIT as i32;
    assert!(!answered.needs_priming("com.example.app", newest));
    assert!(answered.needs_priming("com.example.app", newest + 1));
}

#[test]
fn an_app_that_is_not_excluded_is_asked_for_its_title() {
    let excluded = vec!["com.example.vault".to_string()];
    let asked = Cell::new(false);
    let captured = capture_front(front_app("com.apple.Notes", "Notes", &asked), &excluded);
    assert!(asked.get());
    let captured = app_of(captured);
    assert_eq!(captured.app_id, "com.apple.Notes");
    assert_eq!(captured.title.as_deref(), Some("Notes about the trip"));
}

/// The app in front whose window says `title`, asked or not.
fn front_with_title<'a>(
    id: &'a str,
    name: &'a str,
    title: Option<&'a str>,
) -> impl FnOnce(WantsTitle) -> Option<(String, String, Option<String>)> + 'a {
    move |wants_title| {
        let title = if wants_title(id, name) {
            title.map(str::to_string)
        } else {
            None
        };
        Some((id.to_string(), name.to_string(), title))
    }
}

/// Signal and WhatsApp call their window just "Signal" and "WhatsApp",
/// whichever chat is open (read through Accessibility on 2026-11-29):
/// History shows the app, context gets no window.
#[test]
fn an_app_whose_title_is_its_name_is_captured_without_a_title() {
    for (id, name, title) in [
        ("org.whispersystems.signal-desktop", "Signal", "Signal"),
        (
            "net.whatsapp.WhatsApp",
            "\u{200e}WhatsApp",
            "\u{200e}WhatsApp",
        ),
        ("org.whispersystems.signal-desktop", "Signal", "Signal (3)"),
    ] {
        let captured = app_of(capture_front(front_with_title(id, name, Some(title)), &[]));
        assert_eq!(captured.app_id, id);
        assert_eq!(captured.app_name, name.trim_start_matches('\u{200e}'));
        assert_eq!(captured.title, None, "{title:?} tells no window apart");
        assert_eq!(captured.window(), None);
    }
}

#[test]
fn an_app_whose_window_gives_no_title_is_captured_without_one() {
    // No window, an empty title, or (without Accessibility) an app that
    // can't be asked: the app is still known.
    for title in [None, Some(""), Some("  ")] {
        let captured = app_of(capture_front(
            front_with_title("com.apple.finder", "Finder", title),
            &[],
        ));
        assert_eq!(captured.app_name, "Finder");
        assert_eq!(captured.title, None);
    }
}

#[test]
fn an_excluded_app_is_not_captured_even_by_its_name_with_a_direction_mark() {
    let excluded = vec!["WhatsApp".to_string()];
    let captured = capture_front(
        front_with_title(
            "net.whatsapp.WhatsApp",
            "\u{200e}WhatsApp",
            Some("\u{200e}WhatsApp"),
        ),
        &excluded,
    );
    assert_eq!(captured, FrontCapture::Excluded);
}

fn window(title: &str) -> CapturedApp {
    CapturedApp {
        app_id: "com.googlecode.iterm2".to_string(),
        app_name: "iTerm2".to_string(),
        title: Some(title.to_string()),
    }
}

#[test]
fn the_os_status_tells_whether_danywhere_may_ask() {
    assert_eq!(status_from_os(0), AutomationStatus::Allowed);
    assert_eq!(status_from_os(-1744), AutomationStatus::NotAsked);
    assert_eq!(status_from_os(-1743), AutomationStatus::Denied);
    assert_eq!(status_from_os(-600), AutomationStatus::NotRunning);
    assert_eq!(status_from_os(-50), AutomationStatus::Unknown);
}

/// A capture that gave the window titled `title`.
fn captured(title: &str) -> FrontCapture {
    FrontCapture::App(window(title))
}

#[test]
fn a_finished_capture_is_taken_once() {
    let slot = CaptureSlot::new();
    slot.begin(7);
    slot.finish(7, captured("Release"));
    assert_eq!(slot.take(7, Duration::ZERO), captured("Release"));
    assert_eq!(slot.take(7, Duration::ZERO), FrontCapture::Nothing);
}

#[test]
fn taking_waits_for_a_capture_under_way() {
    let slot = std::sync::Arc::new(CaptureSlot::new());
    slot.begin(3);
    let writer = std::sync::Arc::clone(&slot);
    let handle = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        writer.finish(3, captured("Later"));
    });
    assert_eq!(slot.take(3, Duration::from_secs(2)), captured("Later"));
    handle.join().unwrap();
}

#[test]
fn an_older_sessions_capture_doesnt_count() {
    let slot = CaptureSlot::new();
    slot.begin(1);
    slot.begin(2);
    slot.finish(1, captured("Old"));
    assert_eq!(slot.take(2, Duration::ZERO), FrontCapture::Nothing);
    slot.finish(2, captured("New"));
    assert_eq!(slot.take(1, Duration::ZERO), FrontCapture::Nothing);
}

fn listed(owner_pid: i32, layer: i32, x: f64, width: f64) -> ListedWindow {
    ListedWindow {
        number: (owner_pid as u32) * 1000 + x as u32,
        owner_pid,
        layer,
        alpha: 1.0,
        bounds: ScreenRect {
            x,
            y: 40.0,
            width,
            height: 600.0,
        },
    }
}

/// The list runs front to back: the first normal window of the app wins,
/// past other apps' windows and the app's own menus and status items.
#[test]
fn the_frontmost_normal_window_of_the_app_gives_the_frame() {
    let windows = [
        listed(400, 25, 0.0, 30.0),    // a status item of another app
        listed(77, 101, 10.0, 200.0),  // the app's open menu
        listed(500, 0, 20.0, 900.0),   // another app's window in front
        listed(77, 0, 1600.0, 1000.0), // the app's frontmost window
        listed(77, 0, 30.0, 800.0),    // the app's window behind it
    ];
    assert_eq!(
        frontmost_window_of(&windows, 77),
        Some(windows[3].bounds),
        "the app's first window, past menus and status items"
    );
    assert_eq!(frontmost_window_of(&windows, 500), Some(windows[2].bounds));
}

/// A dialog in front is a modal panel (layer 8, as a real run with a
/// Finder dialog showed on 2026-11-16), a palette a floating window
/// (layer 3): either is the window in front. The overlay itself (status
/// level, 25) and the Dock (20) are not.
#[test]
fn a_dialog_or_floating_window_in_front_gives_the_frame() {
    let windows = [
        listed(77, 25, 0.0, 400.0),    // DanyWhere's overlay, status level
        listed(77, 8, 546.0, 420.0),   // the app's dialog
        listed(77, 0, 1600.0, 1000.0), // the app's window behind it
    ];
    assert_eq!(frontmost_window_of(&windows, 77), Some(windows[1].bounds));
    let floating = [listed(77, 3, 1600.0, 300.0), listed(77, 0, 0.0, 1000.0)];
    assert_eq!(frontmost_window_of(&floating, 77), Some(floating[0].bounds));
    let dock = [listed(77, 20, 0.0, 1512.0), listed(77, 0, 1600.0, 1000.0)];
    assert_eq!(frontmost_window_of(&dock, 77), Some(dock[1].bounds));
}

/// Invisible and tiny windows some apps keep on screen don't count.
#[test]
fn invisible_and_tiny_windows_dont_count() {
    let mut invisible = listed(77, 0, 0.0, 1000.0);
    invisible.alpha = 0.0;
    let mut tiny = listed(77, 0, 0.0, 1.0);
    tiny.bounds.height = 1.0;
    let window = listed(77, 0, 1600.0, 900.0);
    assert_eq!(
        frontmost_window_of(&[invisible, tiny, window], 77),
        Some(window.bounds)
    );
}

/// The window DanyWhere's is ordered behind, without the focus, is
/// the same one whose frame the overlay takes: the application's
/// frontmost, past menus, status items and other applications'.
#[test]
fn the_window_to_order_behind_is_the_apps_frontmost() {
    let windows = [
        listed(400, 25, 0.0, 30.0),
        listed(77, 101, 10.0, 200.0),
        listed(500, 0, 20.0, 900.0),
        listed(77, 0, 1600.0, 1000.0),
        listed(77, 0, 30.0, 800.0),
    ];
    assert_eq!(
        frontmost_listed_of(&windows, 77).map(|window| window.number),
        Some(windows[3].number)
    );
    assert_eq!(
        frontmost_listed_of(&windows[..3], 77).map(|w| w.number),
        None
    );
}

/// Read against round 8. An application in front with a floating
/// panel (an inspector, the Fonts or Colours panel: layer 3) lists
/// that panel before its document window. DanyWhere's window, on
/// layer 0, is to come back behind the window the person works in:
/// ordered "below" a window of a higher layer it stays in its own
/// layer, in front of that document window.
#[test]
fn the_window_to_order_behind_is_on_the_layer_danywheres_window_is_on() {
    let panel = ListedWindow {
        number: 9001,
        ..listed(77, 3, 1200.0, 260.0)
    };
    let document = ListedWindow {
        number: 9002,
        ..listed(77, 0, 30.0, 1000.0)
    };
    let windows = [listed(400, 25, 0.0, 30.0), panel, document];
    assert_eq!(
        frontmost_listed_of(&windows, 77).map(|window| (window.number, window.layer)),
        Some((9002, 0)),
        "DanyWhere's window would be ordered relative to the panel"
    );
}

/// DanyWhere's own windows are put back below the nearest window of another
/// application on their layer (0): never relative to the overlay (25), a
/// floating panel (3) or an invisible window, and from the back to the
/// front; an own window nothing lies in front of stays where it is.
#[test]
fn own_windows_are_put_back_below_the_nearest_visible_window_on_their_layer() {
    let mut invisible = ListedWindow {
        number: 9003,
        ..listed(500, 0, 0.0, 900.0)
    };
    invisible.alpha = 0.0;
    let windows = [
        listed(77, 25, 0.0, 400.0),    // DanyWhere's overlay
        listed(500, 0, 20.0, 900.0),   // the app in front's window
        listed(500, 3, 1200.0, 260.0), // its floating panel
        invisible,                     // an invisible window
        listed(77, 0, 30.0, 720.0),    // DanyWhere's settings window
        listed(600, 0, 40.0, 800.0),   // a third application's window
        listed(77, 0, 50.0, 300.0),    // another window of DanyWhere's
    ];
    assert_eq!(
        own_places_in(&windows, 77),
        vec![
            OwnPlace {
                own: windows[6].number,
                below: windows[5].number
            },
            OwnPlace {
                own: windows[4].number,
                below: windows[1].number
            },
        ]
    );
    let in_front = [listed(77, 0, 30.0, 720.0), listed(500, 0, 20.0, 900.0)];
    assert_eq!(own_places_in(&in_front, 77), Vec::new());
}

#[test]
fn an_app_without_a_window_on_screen_has_no_frame() {
    let windows = [listed(500, 0, 0.0, 900.0), listed(77, 25, 0.0, 30.0)];
    assert_eq!(frontmost_window_of(&windows, 77), None);
    assert_eq!(frontmost_window_of(&[], 77), None);
}

#[test]
fn a_point_on_the_line_between_two_screens_belongs_to_one() {
    let left = ScreenRect {
        x: -2560.0,
        y: -200.0,
        width: 2560.0,
        height: 1440.0,
    };
    assert!(left.contains((-2560.0, -200.0)));
    assert!(left.contains((-0.5, 1239.5)));
    assert!(!left.contains((0.0, 0.0)));
    assert!(!left.contains((-1.0, 1240.0)));
}

#[test]
fn a_capture_that_never_began_is_none_at_once() {
    let slot = CaptureSlot::new();
    let started = Instant::now();
    assert_eq!(slot.take(5, Duration::from_secs(5)), FrontCapture::Nothing);
    assert!(started.elapsed() < Duration::from_secs(1));
}

// --- macOS's dialog once the text is in (user's choice "A", 2026-11-24) ---

#[test]
fn an_app_not_asked_yet_is_asked_once_its_text_is_in() {
    let mut asks = ConsentAsks::default();
    asks.note_not_asked("com.apple.Terminal");
    assert_eq!(
        asks.take_after_insertion(),
        Some("com.apple.Terminal".to_string())
    );
    assert_eq!(asks.take_after_insertion(), None);
}

#[test]
fn an_app_is_asked_at_most_once_per_run() {
    let mut asks = ConsentAsks::default();
    asks.note_not_asked("com.microsoft.Outlook");
    assert!(asks.take_after_insertion().is_some());
    // The user closed the dialog or macOS didn't show it: no second one.
    asks.note_not_asked("com.microsoft.Outlook");
    assert_eq!(asks.take_after_insertion(), None);
}

#[test]
fn the_app_noted_last_before_the_insertion_is_the_one_asked() {
    // Asked ahead at the start in one app, the text went into another.
    let mut asks = ConsentAsks::default();
    asks.note_not_asked("com.apple.Safari");
    asks.note_not_asked("com.apple.Terminal");
    assert_eq!(
        asks.take_after_insertion(),
        Some("com.apple.Terminal".to_string())
    );
    assert_eq!(asks.take_after_insertion(), None);
}

#[test]
fn nothing_is_asked_without_an_app_not_asked_yet() {
    let mut asks = ConsentAsks::default();
    assert_eq!(asks.take_after_insertion(), None);
}

/// Asking for a title by Apple event, which exists on macOS only.
#[cfg(target_os = "macos")]
mod asking_for_titles {
    use super::*;

    /// A Mac as [`ask_for_title`] sees it, counting the permission checks
    /// and the scripts it runs.
    struct FakeMac {
        bundle: Option<PathBuf>,
        query: Option<TitleQuery>,
        permission: i32,
        run: ScriptRun,
        permission_checks: Cell<u32>,
        scripts: Cell<u32>,
    }

    impl FakeMac {
        /// TextEdit, allowed, answering with `run`.
        fn answering(run: ScriptRun) -> Self {
            FakeMac {
                bundle: Some(PathBuf::from("/System/Applications/TextEdit.app")),
                query: Some(TitleQuery::FrontWindow),
                permission: 0,
                run,
                permission_checks: Cell::new(0),
                scripts: Cell::new(0),
            }
        }

        fn ask(&self) -> TitleOutcome {
            ask_for_title(self, "com.apple.TextEdit", 42, Duration::from_millis(700))
        }
    }

    impl TitlePort for FakeMac {
        fn bundle_path(&self, _pid: i32) -> Option<PathBuf> {
            self.bundle.clone()
        }

        fn title_query(&self, _bundle_id: &str, _bundle: &Path) -> Option<TitleQuery> {
            self.query
        }

        fn permission(&self, _bundle_id: &str) -> i32 {
            self.permission_checks.set(self.permission_checks.get() + 1);
            self.permission
        }

        fn run_script(&self, _script: &str, _limit: Duration) -> ScriptRun {
            self.scripts.set(self.scripts.get() + 1);
            self.run.clone()
        }
    }

    fn done(success: bool, stdout: &str, stderr: &str) -> ScriptRun {
        ScriptRun::Done {
            success,
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
        }
    }

    #[test]
    fn an_allowed_app_tells_its_title_trimmed() {
        let mac = FakeMac::answering(done(true, "Notes about the trip\n", ""));
        assert_eq!(
            mac.ask(),
            TitleOutcome::Title("Notes about the trip".to_string())
        );
        assert_eq!(mac.scripts.get(), 1);
    }

    #[test]
    fn an_app_not_asked_yet_gets_no_script() {
        let mut mac = FakeMac::answering(done(true, "Notes", ""));
        mac.permission = -1744;
        assert_eq!(mac.ask(), TitleOutcome::NotAllowed(-1744));
        assert_eq!(mac.scripts.get(), 0, "a script ran without permission");
    }

    #[test]
    fn a_denied_or_quit_app_gets_no_script() {
        for code in [-1743, -600, -50] {
            let mut mac = FakeMac::answering(done(true, "Notes", ""));
            mac.permission = code;
            assert_eq!(mac.ask(), TitleOutcome::NotAllowed(code));
            assert_eq!(mac.scripts.get(), 0);
        }
    }

    #[test]
    fn an_app_without_a_title_query_is_not_checked_for_permission() {
        let mut mac = FakeMac::answering(done(true, "Notes", ""));
        mac.query = None;
        assert_eq!(mac.ask(), TitleOutcome::NoQuery);
        assert_eq!(mac.permission_checks.get(), 0);
        assert_eq!(mac.scripts.get(), 0);
    }

    #[test]
    fn an_app_whose_bundle_is_gone_is_not_asked() {
        let mut mac = FakeMac::answering(done(true, "Notes", ""));
        mac.bundle = None;
        assert_eq!(mac.ask(), TitleOutcome::NoBundle);
        assert_eq!(mac.permission_checks.get(), 0);
        assert_eq!(mac.scripts.get(), 0);
    }

    #[test]
    fn a_failing_script_tells_its_error_number() {
        let mac = FakeMac::answering(done(
            false,
            "",
            "0:72: execution error: Can’t get window 1 of application \"TextEdit\". (-1728)\n",
        ));
        assert_eq!(mac.ask(), TitleOutcome::Failed(Some(-1728)));
        let mac = FakeMac::answering(done(false, "", ""));
        assert_eq!(mac.ask(), TitleOutcome::Failed(None));
    }

    #[test]
    fn a_script_out_of_time_has_timed_out() {
        let mac = FakeMac::answering(ScriptRun::TimedOut);
        assert_eq!(mac.ask(), TitleOutcome::TimedOut);
    }

    #[test]
    fn a_script_that_could_not_run_says_why() {
        let mac = FakeMac::answering(ScriptRun::CouldNotRun("No such file".to_string()));
        assert_eq!(
            mac.ask(),
            TitleOutcome::CouldNotRun("No such file".to_string())
        );
    }

    #[test]
    fn an_empty_answer_is_empty() {
        let mac = FakeMac::answering(done(true, "  \n", ""));
        assert_eq!(mac.ask(), TitleOutcome::Empty);
    }

    #[test]
    fn the_error_number_is_read_from_osascripts_message() {
        assert_eq!(
            error_number("0:72: execution error: Can’t get window 1. (-1728)\n"),
            Some(-1728)
        );
        assert_eq!(
        error_number("0:31: execution error: Microsoft Outlook got an error: AppleEvent handler failed. (-10000)"),
        Some(-10000)
    );
        // A script's own error number can be positive; the last line counts.
        assert_eq!(
            error_number("warning: something\n0:9: execution error: Oops (5)\n"),
            Some(5)
        );
        assert_eq!(error_number(""), None);
        assert_eq!(error_number("execution error: no number"), None);
        assert_eq!(error_number("execution error: (see above)"), None);
    }

    fn reason(outcome: TitleOutcome) -> String {
        outcome.log_reason(Duration::from_millis(700)).1
    }

    #[test]
    fn the_reason_names_the_permission_state() {
        let not_asked = reason(TitleOutcome::NotAllowed(-1744));
        assert!(not_asked.contains("not asked yet"), "{not_asked}");
        assert!(not_asked.contains("-1744"), "{not_asked}");
        assert!(
            not_asked.contains(
                "Defaults › Post Process › Context from Earlier Dictations › Window Titles"
            ),
            "{not_asked}"
        );
        let denied = reason(TitleOutcome::NotAllowed(-1743));
        assert!(denied.contains("denied"), "{denied}");
        assert!(
            denied.contains("Privacy & Security › Automation"),
            "{denied}"
        );
        assert!(reason(TitleOutcome::NotAllowed(-600)).contains("not running"));
        let other = reason(TitleOutcome::NotAllowed(-50));
        assert!(other.contains("other") && other.contains("-50"), "{other}");
    }

    #[test]
    fn the_reason_tells_what_went_wrong() {
        let failed = reason(TitleOutcome::Failed(Some(-1728)));
        assert!(failed.contains("-1728") && failed.contains("errAENoSuchObject"));
        assert!(reason(TitleOutcome::Failed(None)).contains("without an error number"));
        assert!(reason(TitleOutcome::TimedOut).contains("700ms"));
        assert!(reason(TitleOutcome::NoQuery).contains("scripting definition"));
        assert!(reason(TitleOutcome::NoBundle).contains("bundle"));
        assert!(reason(TitleOutcome::Empty).contains("empty"));
        assert!(reason(TitleOutcome::CouldNotRun("No such file".into())).contains("No such file"));
    }

    #[test]
    fn a_reason_goes_to_info_once_per_app() {
        let logged = Mutex::new(LoggedReasons::default());
        let limit = Duration::from_millis(700);
        let not_asked = TitleOutcome::NotAllowed(-1744);
        let log = |id: &str, outcome: &TitleOutcome| title_log(&logged, id, outcome, limit);

        let (level, line) = log("com.apple.Terminal", &not_asked);
        assert_eq!(level, log::Level::Info);
        assert!(
            line.starts_with("Window title of com.apple.Terminal: "),
            "{line}"
        );
        assert!(line.contains("not asked yet"), "{line}");
        assert_eq!(log("com.apple.Terminal", &not_asked).0, log::Level::Debug);
        // Another reason of the same app, the same reason of another app.
        assert_eq!(
            log("com.apple.Terminal", &TitleOutcome::Failed(Some(-1728))).0,
            log::Level::Info
        );
        assert_eq!(log("com.microsoft.Outlook", &not_asked).0, log::Level::Info);
        // Another error number is another reason; the same one isn't.
        assert_eq!(
            log("com.apple.Terminal", &TitleOutcome::Failed(Some(-1708))).0,
            log::Level::Info
        );
        assert_eq!(
            log("com.apple.Terminal", &TitleOutcome::Failed(Some(-1728))).0,
            log::Level::Debug
        );
    }

    #[test]
    fn a_title_goes_to_the_log_by_its_length_only() {
        let logged = Mutex::new(LoggedReasons::default());
        let limit = Duration::from_millis(700);
        let title = TitleOutcome::Title("Plan for Anna's party".to_string());
        let (level, line) = title_log(&logged, "com.apple.TextEdit", &title, limit);
        assert_eq!(level, log::Level::Info);
        assert!(!line.contains("Anna"), "{line}");
        assert!(line.contains("21 characters"), "{line}");
        // Another title of the same app is no new reason.
        let other = TitleOutcome::Title("Shopping".to_string());
        assert_eq!(
            title_log(&logged, "com.apple.TextEdit", &other, limit).0,
            log::Level::Debug
        );
    }

    #[test]
    fn the_logged_reasons_stay_few() {
        let logged = Mutex::new(LoggedReasons::default());
        let limit = Duration::from_millis(700);
        for app in 0..=LoggedReasons::LIMIT {
            title_log(
                &logged,
                &format!("com.example.app{app}"),
                &TitleOutcome::Empty,
                limit,
            );
        }
        assert!(logged.lock().unwrap().seen.len() <= LoggedReasons::LIMIT);
    }
}

// --- DanyWhere itself in front ---

use danywhere_core::own_app::testing::{FixedOwnApp, ID as OWN_ID};

/// DanyWhere captured with this window title.
fn own_window(title: Option<&str>) -> FrontCapture {
    FrontCapture::App(CapturedApp {
        app_id: OWN_ID.to_string(),
        app_name: "DanyWhere".to_string(),
        title: title.map(str::to_string),
    })
}

fn notes() -> Front<FrontWindow> {
    Front::Other((
        "com.apple.Notes".to_string(),
        "Notes".to_string(),
        Some("Shopping".to_string()),
    ))
}

#[test]
fn danywhere_in_front_is_captured_with_its_windows_title() {
    let own = FixedOwnApp::in_front("Trip (2026)");
    // macOS and Windows name DanyWhere's process, Linux names nobody.
    for (system, names_apps) in [(Some(Front::Own), true), (None, false)] {
        assert_eq!(
            capture_front_or_own(|_| system, names_apps, &[], &own),
            own_window(Some("Trip (2026)")),
            "names_apps: {names_apps}"
        );
    }
}

#[test]
fn the_main_window_is_captured_as_the_app_without_a_title() {
    let own = FixedOwnApp::in_front("DanyWhere");
    assert_eq!(
        capture_front_or_own(|_| Some(Front::Own), true, &[], &own),
        own_window(None)
    );
}

/// DanyWhere's process is in front without a window of its own: the tray's
/// open menu on Windows, every window closed on macOS. No text goes into
/// DanyWhere there, so no application is named and no profile chosen: a
/// dictation keeps the one it began in, and a finished text isn't redone.
#[test]
fn danywheres_process_without_a_window_of_its_own_is_no_application() {
    let own = FixedOwnApp::default();
    assert_eq!(
        capture_front_or_own(|_| Some(Front::Own), true, &[], &own),
        FrontCapture::Nothing
    );
    let front = named(in_front(Some(Front::Own), true, &own), &own);
    assert_eq!(id_for_profile(front, true), None);
}

#[test]
fn danywhere_can_be_excluded_like_any_app() {
    let own = FixedOwnApp::in_front("Settings – DanyWhere");
    for entry in [OWN_ID, "danywhere"] {
        for (system, names_apps) in [(Some(Front::Own), true), (None, false)] {
            assert_eq!(
                capture_front_or_own(|_| system, names_apps, &[entry.to_string()], &own),
                FrontCapture::Excluded
            );
        }
    }
}

#[test]
fn a_system_that_names_another_app_or_none_is_believed() {
    // A window of DanyWhere's own was told of its focus last, but the
    // system names another application by now.
    let own = FixedOwnApp::in_front("Settings – DanyWhere");
    assert_eq!(
        app_of(capture_front_or_own(|_| Some(notes()), true, &[], &own)).app_name,
        "Notes"
    );
    assert_eq!(
        capture_front_or_own(|_| None, true, &[], &own),
        FrontCapture::Nothing
    );
    // Linux with another application in front: not named.
    assert_eq!(
        capture_front_or_own(|_| None, false, &[], &FixedOwnApp::default()),
        FrontCapture::Nothing
    );
}

#[test]
fn danywhere_in_front_chooses_the_profile_by_its_own_id() {
    let own = FixedOwnApp::in_front("DanyWhere");
    let itself = Some((OWN_ID.to_string(), "DanyWhere".to_string()));
    assert_eq!(named(in_front(Some(Front::Own), true, &own), &own), itself);
    assert_eq!(named(in_front(None, false, &own), &own), itself);
    assert_eq!(named(in_front(None, true, &own), &own), None);
    let other = ("com.apple.Notes".to_string(), "Notes".to_string());
    assert_eq!(
        named(
            in_front(Some(Front::Other(other.clone())), true, &own),
            &own
        ),
        Some(other)
    );
}

#[test]
fn danywhere_goes_by_one_id_per_system() {
    let own = own_app_id("com.yaccob.danywhere");
    #[cfg(not(target_os = "windows"))]
    assert_eq!(own, "com.yaccob.danywhere");
    // Windows names an application by its program file.
    #[cfg(target_os = "windows")]
    assert!(own.ends_with(".exe"), "{own}");
}

#[test]
fn an_app_the_system_never_names_is_one_without_a_profile() {
    let notes = Some(("com.apple.Notes".to_string(), "Notes".to_string()));
    assert_eq!(
        id_for_profile(notes.clone(), true).as_deref(),
        Some("com.apple.Notes")
    );
    // macOS and Windows: nothing in front says nothing.
    assert_eq!(id_for_profile(None, true), None);
    // Linux: some other application than DanyWhere.
    assert_eq!(id_for_profile(None, false).as_deref(), Some(""));
}
