//! "Restart Now" in the notice "New version installed": the person asks
//! for the restart in the window, which then holds it up no more, while
//! everything else a restart would cut off is waited for and named.

use super::*;

impl World {
    /// What the window was told of the button, in order.
    fn buttons(&self) -> Vec<RestartNow> {
        self.host.seen.lock().unwrap().buttons.clone()
    }
    fn restarter_shown(&self) -> Vec<bool> {
        self.host.seen.lock().unwrap().restarter_shown.clone()
    }
    /// The new version waits at second 20 while somebody works in the
    /// window: the notice and its button are there.
    fn waiting_in_the_window(&self) {
        self.replaced_and_settled();
        self.busy(Busy {
            window: true,
            ..Busy::default()
        });
        assert!(matches!(self.at(20), Step::Waits { .. }));
        assert_eq!(self.told(), vec![Some(NEW.to_string())]);
    }
}

fn offered(unsaved_text: bool) -> RestartNow {
    RestartNow::Offered {
        version: NEW.into(),
        unsaved_text,
    }
}

fn waiting(waits_for: Vec<WaitsFor>) -> RestartNow {
    RestartNow::Waiting {
        version: NEW.into(),
        waits_for,
        unsaved_text: false,
    }
}

fn restarting() -> RestartNow {
    RestartNow::Restarting {
        version: NEW.into(),
    }
}

#[test]
fn the_button_restarts_into_the_new_version_with_the_window_open() {
    let world = world();
    world.waiting_in_the_window();
    assert_eq!(world.replaced.restart_now_state(), offered(false));
    assert_eq!(world.replaced.restart_now(), Pressed::Asked);
    assert_eq!(world.at(21), Step::Restarts(NEW.into()));
    assert_eq!(world.restarts(), 1);
    assert_eq!(
        world.restarter_shown(),
        vec![true],
        "the new version opens the window again"
    );
    assert!(
        !world.calls().contains(&"shut_window"),
        "the window the person pressed in isn't asked or taken away first: {:?}",
        world.calls()
    );
    assert!(world.board.starts_held(), "a press from now on is told");
    assert_eq!(world.notes(), vec![Some(note(RUNNING, NEW))]);
    assert_eq!(world.replaced.restart_now_state(), restarting());
}

/// A field that saves as it is left hears nothing of a restart, so it is
/// left first, as before a Quit; a restart by itself waits for such a field
/// and saves nothing on its own.
#[test]
fn the_field_with_the_cursor_is_saved_before_the_restart_the_person_asked_for() {
    let world = world();
    world.waiting_in_the_window();
    assert!(!world.calls().contains(&"save_fields"));
    world.replaced.restart_now();
    // What runs is waited for first: the field is left right before.
    world.busy(Busy {
        window: true,
        download: true,
        ..Busy::default()
    });
    assert!(matches!(world.at(21), Step::Waits { .. }));
    assert!(!world.calls().contains(&"save_fields"));
    world.busy(Busy::default());
    assert_eq!(world.at(22), Step::Restarts(NEW.into()));
    let calls = world.calls();
    let at = |call| calls.iter().position(|made| *made == call);
    assert!(at("save_fields").is_some(), "never saved: {calls:?}");
    assert!(at("save_fields") < at("exit"), "{calls:?}");

    let by_itself = super::world();
    by_itself.replaced_and_settled();
    assert_eq!(by_itself.at(20), Step::Restarts(NEW.into()));
    assert!(!by_itself.calls().contains(&"save_fields"));
}

/// Text in a field that saves as it is left keeps a restart by itself off,
/// but the button doesn't say it is lost.
#[test]
fn text_its_field_saves_as_it_is_left_is_not_named_as_lost() {
    let world = world();
    world.waiting_in_the_window();
    let window = &world.host.window;
    window.unsaved(MAIN, true);
    window.loses(MAIN, false);
    assert!(window.in_use(WindowLook::default(), Instant::now()));
    assert_eq!(world.replaced.restart_now_state(), offered(false));
    window.loses(MAIN, true);
    assert_eq!(world.replaced.restart_now_state(), offered(true));
    window.page_gone(MAIN);
    assert_eq!(world.replaced.restart_now_state(), offered(false));
}

#[test]
fn the_restart_by_itself_still_starts_hidden() {
    let world = world();
    world.replaced_and_settled();
    assert_eq!(world.at(20), Step::Restarts(NEW.into()));
    assert_eq!(world.restarter_shown(), vec![false]);
}

#[test]
fn the_button_waits_for_each_kind_of_work_and_says_which() {
    let busy = |busy: Busy| move |world: &World| world.busy(busy);
    #[allow(clippy::type_complexity)]
    let kinds: Vec<(WaitsFor, Box<dyn Fn(&World)>, Box<dyn Fn(&World)>)> = vec![
        (
            WaitsFor::Dictation,
            Box::new(|world| {
                world.board.publish(DictationPhase::Processing {
                    step: FlowStep::Transcribing,
                    cancelled: false,
                })
            }),
            Box::new(|world| world.board.publish(DictationPhase::Idle)),
        ),
        (
            WaitsFor::Work,
            Box::new(|world| world.jobs.store(true, Ordering::SeqCst)),
            Box::new(|world| world.jobs.store(false, Ordering::SeqCst)),
        ),
        (
            WaitsFor::ContextKeys,
            Box::new(busy(Busy {
                context_keys: true,
                window: true,
                ..Busy::default()
            })),
            Box::new(busy(Busy::default())),
        ),
        (
            WaitsFor::TypedKeys,
            Box::new(busy(Busy {
                typed_keys: true,
                ..Busy::default()
            })),
            Box::new(busy(Busy::default())),
        ),
        (
            WaitsFor::Clipboard,
            Box::new(busy(Busy {
                clipboard: true,
                window: true,
                ..Busy::default()
            })),
            Box::new(busy(Busy::default())),
        ),
        (
            WaitsFor::Download,
            Box::new(busy(Busy {
                download: true,
                ..Busy::default()
            })),
            Box::new(busy(Busy::default())),
        ),
        (
            WaitsFor::Copy,
            Box::new(busy(Busy {
                copy: true,
                ..Busy::default()
            })),
            Box::new(busy(Busy::default())),
        ),
        (
            WaitsFor::Notice,
            Box::new(busy(Busy {
                notice: true,
                ..Busy::default()
            })),
            Box::new(busy(Busy::default())),
        ),
        (
            WaitsFor::Update,
            Box::new(busy(Busy {
                update: true,
                ..Busy::default()
            })),
            Box::new(busy(Busy::default())),
        ),
        (
            WaitsFor::HistoryClear,
            Box::new(busy(Busy {
                history_clear: true,
                window: true,
                ..Busy::default()
            })),
            Box::new(busy(Busy::default())),
        ),
    ];
    for (kind, begin, end) in kinds {
        let world = world();
        world.waiting_in_the_window();
        begin(&world);
        assert_eq!(world.replaced.restart_now(), Pressed::Asked, "{kind:?}");
        for second in [21, 26, 300] {
            assert!(
                matches!(world.at(second), Step::Waits { .. }),
                "{kind:?} at {second}"
            );
        }
        assert_eq!(world.restarts(), 0, "{kind:?}");
        assert!(!world.board.starts_held(), "{kind:?}: starts go on");
        assert_eq!(
            world.replaced.restart_now_state(),
            waiting(vec![kind]),
            "{kind:?}"
        );
        end(&world);
        assert_eq!(world.at(305), Step::Restarts(NEW.into()), "{kind:?}");
        assert_eq!(world.restarter_shown(), vec![true], "{kind:?}");
    }
}

#[test]
fn a_dictation_and_a_download_at_once_are_both_named() {
    let world = world();
    world.waiting_in_the_window();
    world.board.publish(DictationPhase::Inserting);
    world.busy(Busy {
        download: true,
        window: true,
        ..Busy::default()
    });
    world.replaced.restart_now();
    assert!(matches!(world.at(21), Step::Waits { .. }));
    assert_eq!(
        world.replaced.restart_now_state(),
        waiting(vec![WaitsFor::Dictation, WaitsFor::Download])
    );
    // One is over: the other is still named.
    world.board.publish(DictationPhase::Idle);
    assert!(matches!(world.at(26), Step::Waits { .. }));
    assert_eq!(
        world.replaced.restart_now_state(),
        waiting(vec![WaitsFor::Download])
    );
}

#[test]
fn text_typed_and_not_saved_is_named_before_and_the_press_goes_all_the_same() {
    let world = world();
    world.host.window.unsaved(MAIN, true);
    world.host.window.loses(MAIN, true);
    world.waiting_in_the_window();
    assert_eq!(world.replaced.restart_now_state(), offered(true));
    world.host.window.unsaved(MAIN, false);
    world.replaced.tell_restart_now();
    assert_eq!(world.replaced.restart_now_state(), offered(false));
    world.host.window.unsaved(MAIN, true);
    world.host.window.loses(MAIN, true);
    world.replaced.tell_restart_now();
    assert_eq!(
        world.buttons(),
        vec![offered(true), offered(false), offered(true)],
        "told at each change only"
    );
    world.replaced.restart_now();
    assert_eq!(world.at(21), Step::Restarts(NEW.into()));
    assert_eq!(world.restarter_shown(), vec![true]);
}

#[test]
fn a_second_press_restarts_nothing_twice() {
    let world = world();
    world.waiting_in_the_window();
    world.board.publish(DictationPhase::Inserting);
    assert_eq!(world.replaced.restart_now(), Pressed::Asked);
    assert_eq!(world.replaced.restart_now(), Pressed::AlreadyAsked);
    assert!(matches!(world.at(21), Step::Waits { .. }));
    world.board.publish(DictationPhase::Idle);
    assert_eq!(world.at(26), Step::Restarts(NEW.into()));
    assert_eq!(world.replaced.restart_now(), Pressed::AlreadyAsked);
    assert_eq!(world.at(27), Step::Restarts(NEW.into()));
    assert_eq!(world.restarts(), 1);
    assert_eq!(world.restarter_shown(), vec![true]);
}

#[test]
fn presses_and_looks_from_several_threads_restart_once() {
    let world = Arc::new(world());
    world.waiting_in_the_window();
    let at = world.t0 + Duration::from_secs(21);
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let world = world.clone();
            std::thread::spawn(move || {
                world.replaced.restart_now();
                world.replaced.look(at)
            })
        })
        .collect();
    for thread in threads {
        assert_eq!(thread.join().unwrap(), Step::Restarts(NEW.into()));
    }
    assert_eq!(world.restarts(), 1);
    assert_eq!(world.restarter_shown(), vec![true]);
}

#[test]
fn no_button_without_the_notice_that_the_version_waits() {
    let world = world();
    assert_eq!(world.replaced.restart_now_state(), RestartNow::NotOffered);
    assert_eq!(world.replaced.restart_now(), Pressed::NotOffered);
    // Another version lies there, not settled yet: no notice, no button.
    world.on_disk(OnDisk::whole(NEW));
    world.busy(Busy {
        window: true,
        ..Busy::default()
    });
    assert_eq!(world.at(0), Step::Settling(NEW.into()));
    assert_eq!(world.replaced.restart_now(), Pressed::NotOffered);
    assert_eq!(world.replaced.restart_now_state(), RestartNow::NotOffered);
    assert!(matches!(world.at(20), Step::Waits { .. }));
    assert_eq!(world.replaced.restart_now_state(), offered(false));
    // Put back: the notice ends, and so does the button.
    world.on_disk(OnDisk::whole(RUNNING));
    assert_eq!(world.at(25), Step::Nothing);
    assert_eq!(world.replaced.restart_now_state(), RestartNow::NotOffered);
    assert_eq!(world.replaced.restart_now(), Pressed::NotOffered);
    assert_eq!(world.at(30), Step::Nothing);
    assert_eq!(world.restarts(), 0);
    assert_eq!(
        world.buttons(),
        vec![offered(false), RestartNow::NotOffered]
    );
}

#[test]
fn a_version_its_note_refuses_offers_no_button() {
    let world = world_with(Some(note(RUNNING, NEW)));
    world.on_disk(OnDisk::whole(NEW));
    for second in [0, 20, 60] {
        assert_eq!(world.at(second), Step::Refused(NEW.into()));
    }
    assert_eq!(world.replaced.restart_now(), Pressed::NotOffered);
    assert_eq!(world.replaced.restart_now_state(), RestartNow::NotOffered);
    assert_eq!(world.restarts(), 0);
}

#[test]
fn a_press_ends_with_its_version_gone_from_disk() {
    let world = world();
    world.waiting_in_the_window();
    world.board.publish(DictationPhase::Inserting);
    world.replaced.restart_now();
    assert!(matches!(world.at(21), Step::Waits { .. }));
    world.on_disk(OnDisk::NotWhole);
    assert_eq!(world.at(26), Step::Nothing);
    assert_eq!(world.replaced.restart_now_state(), RestartNow::NotOffered);
    // It lies there again and settles anew: the window in use holds the
    // restart up again, as nobody asked for this one.
    world.board.publish(DictationPhase::Idle);
    world.on_disk(OnDisk::whole(NEW));
    assert_eq!(world.at(30), Step::Settling(NEW.into()));
    assert!(matches!(world.at(50), Step::Waits { .. }));
    assert_eq!(world.restarts(), 0);
    assert_eq!(world.replaced.restart_now_state(), offered(false));
}

#[test]
fn the_window_hears_of_the_press_the_wait_and_the_restart() {
    let world = world();
    world.waiting_in_the_window();
    world.busy(Busy {
        download: true,
        ..Busy::default()
    });
    world.replaced.restart_now();
    assert!(matches!(world.at(21), Step::Waits { .. }));
    world.busy(Busy::default());
    assert_eq!(world.at(26), Step::Restarts(NEW.into()));
    assert_eq!(
        world.buttons(),
        vec![
            offered(false),
            waiting(Vec::new()),
            waiting(vec![WaitsFor::Download]),
            restarting(),
        ]
    );
}

#[test]
fn a_press_given_up_with_its_restart_offers_the_button_again() {
    let world = world();
    world.waiting_in_the_window();
    world.replaced.restart_now();
    assert_eq!(world.at(21), Step::Restarts(NEW.into()));
    // The app didn't end: given up, and the window in use holds the next
    // try up again until the person presses once more.
    world.busy(Busy {
        window: true,
        ..Busy::default()
    });
    world.at(21 + RESTART_GIVEN_UP_AFTER.as_secs());
    assert_eq!(world.replaced.restart_now_state(), offered(false));
    assert!(matches!(world.at(100), Step::Waits { .. }));
    assert_eq!(world.restarts(), 1);
    assert_eq!(world.replaced.restart_now(), Pressed::Asked);
    assert_eq!(world.at(105), Step::Restarts(NEW.into()));
    assert_eq!(world.restarts(), 2);
}

#[test]
fn the_new_version_starts_shown_only_where_the_person_asked() {
    let os = |args: &[&str]| -> Vec<std::ffi::OsString> {
        args.iter().map(std::ffi::OsString::from).collect()
    };
    assert_eq!(restart_args(os(&[]), true), os(&["--show-window"]));
    assert_eq!(restart_args(os(&[]), false), os(&["--start-hidden"]));
    // Started hidden at login, restarted by the person: shown.
    assert_eq!(
        restart_args(os(&["--start-hidden", "--no-tray"]), true),
        os(&["--no-tray", "--show-window"])
    );
    // Restarted by the person before, then by itself: hidden again.
    assert_eq!(
        restart_args(os(&["--debug", "--show-window"]), false),
        os(&["--debug", "--start-hidden"])
    );
    assert_eq!(
        restart_args(os(&["--show-window", "--start-hidden"]), true),
        os(&["--show-window"])
    );
}
