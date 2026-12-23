//! Restarts given up: tried again, given up for good for a version, the
//! word to quit and open DanyWhere, and the looks at their real pace.

use super::*;

/// A restart given up `RESTART_TRIES_AT_MOST` times in a row (here a
/// starter that never starts) isn't tried again for that version: the
/// window isn't taken off the screen any more, and the person is told to
/// quit and open DanyWhere. A newer version is tried anew.
#[test]
fn a_restart_given_up_too_often_is_not_tried_again() {
    let world = world();
    world.host.starter_fails.store(true, Ordering::SeqCst);
    world.replaced_and_settled();
    let mut at = 20;
    for _ in 0..RESTART_TRIES_AT_MOST {
        while !matches!(world.at(at), Step::Nothing | Step::Refused(_)) {
            at += 5;
        }
        at += 5;
    }
    let shut = |world: &World| {
        world
            .calls()
            .iter()
            .filter(|call| **call == "shut_window")
            .count()
    };
    assert_eq!(shut(&world), RESTART_TRIES_AT_MOST as usize);
    assert_eq!(
        world.host.seen.lock().unwrap().not_restarting,
        vec![NEW.to_string()]
    );
    for later in [at, at + 600, at + 3600] {
        assert_eq!(world.at(later), Step::Refused(NEW.into()));
    }
    assert_eq!(shut(&world), RESTART_TRIES_AT_MOST as usize);
    world.host.starter_fails.store(false, Ordering::SeqCst);
    world.on_disk(OnDisk::whole("0.13.0"));
    assert_eq!(world.at(at + 4000), Step::Settling("0.13.0".into()));
    assert_eq!(world.at(at + 4020), Step::Restarts("0.13.0".into()));
}

/// Restarts whose app didn't end count alike, and an end of the app by a
/// signal while one is under way tells its starter, as any end does.
#[test]
fn restarts_whose_app_didnt_end_count_too_and_a_signal_stops_the_starter() {
    let world = world();
    world.replaced_and_settled();
    let mut at = 20;
    for _ in 0..RESTART_TRIES_AT_MOST {
        assert_eq!(world.at(at), Step::Restarts(NEW.into()));
        at += RESTART_GIVEN_UP_AFTER.as_secs();
        world.at(at);
        at += SETTLED_AFTER.as_secs();
        world.at(at);
    }
    assert_eq!(
        world.host.seen.lock().unwrap().not_restarting,
        vec![NEW.to_string()]
    );
    let world = world_with(None);
    world.replaced_and_settled();
    assert_eq!(world.at(20), Step::Restarts(NEW.into()));
    assert_eq!(world.replaced.app_ends(Ending::Signal), AppEnd::StopStarter);
    assert_eq!(world.replaced.app_ends(Ending::Other), AppEnd::NoRestart);
    assert_eq!(world.replaced.app_ends(Ending::Person), AppEnd::StopStarter);
}

// ---- round 8: the notice of a version refused, and the count in a row ----

/// Gives the restart as `NEW` up `RESTART_TRIES_AT_MOST` times (a starter
/// that never starts); the second of the last look.
fn given_up_for_good(world: &World) -> u64 {
    world.host.starter_fails.store(true, Ordering::SeqCst);
    world.replaced_and_settled();
    let mut at = 20;
    for _ in 0..RESTART_TRIES_AT_MOST {
        while !matches!(world.at(at), Step::Nothing | Step::Refused(_)) {
            at += 5;
        }
        at += 5;
    }
    assert_eq!(
        world.host.seen.lock().unwrap().not_restarting,
        vec![NEW.to_string()]
    );
    at
}

/// The person was told to quit and open DanyWhere for `NEW`. The package
/// is written once more (the same version installed again: a look finds it
/// in the middle) and lies there whole again: nothing restarts by itself,
/// so the person still has to be told.
#[test]
fn the_word_to_reopen_outlives_a_look_in_the_middle_of_a_reinstall() {
    let world = world();
    let at = given_up_for_good(&world);
    world.on_disk(OnDisk::NotWhole);
    world.at(at + 30);
    world.on_disk(OnDisk::whole(NEW));
    for later in [at + 60, at + 90, at + 600] {
        assert_eq!(world.at(later), Step::Refused(NEW.into()));
    }
    let seen = world.host.seen.lock().unwrap();
    let cleared_last = seen.told.last() == Some(&None);
    assert!(
        !cleared_last || seen.not_restarting.len() > 1,
        "the notice was taken away ({:?}) and never said again ({:?}), while nothing restarts",
        seen.told,
        seen.not_restarting
    );
}

/// "In a row": two restarts given up, then the package is back at the
/// running version for a while (nothing to restart for), then `NEW` lies
/// there anew. Its first restart given up is one, not the third.
#[test]
fn give_ups_before_the_package_went_back_dont_count_in_a_row() {
    let world = world();
    world.host.starter_fails.store(true, Ordering::SeqCst);
    world.replaced_and_settled();
    let mut at = 20;
    for _ in 0..RESTART_TRIES_AT_MOST - 1 {
        while !matches!(world.at(at), Step::Nothing) {
            at += 5;
        }
        at += 5;
    }
    world.on_disk(OnDisk::whole(RUNNING));
    assert_eq!(world.at(at + 3600), Step::Nothing);
    world.on_disk(OnDisk::whole(NEW));
    at += 7200;
    while !matches!(world.at(at), Step::Nothing | Step::Refused(_)) {
        at += 5;
    }
    assert_eq!(
        world.host.seen.lock().unwrap().not_restarting,
        Vec::<String>::new(),
        "one restart given up since the package came anew"
    );
}

/// A version whose restart brought the running one back (the note) is
/// never tried again; that holds after another version was given up too.
#[test]
fn a_version_refused_by_its_note_stays_refused_after_another_was_given_up() {
    let world = world_with(Some(note(RUNNING, NEW)));
    world.host.starter_fails.store(true, Ordering::SeqCst);
    world.on_disk(OnDisk::whole(NEW));
    assert_eq!(world.at(0), Step::Refused(NEW.into()));
    world.on_disk(OnDisk::whole("0.13.0"));
    let mut at = 0;
    for _ in 0..RESTART_TRIES_AT_MOST {
        while !matches!(world.at(at), Step::Nothing | Step::Refused(_)) {
            at += 5;
        }
        at += 5;
    }
    assert_eq!(world.at(at), Step::Refused("0.13.0".into()));
    world.on_disk(OnDisk::whole(NEW));
    assert_eq!(world.at(at + 30), Step::Refused(NEW.into()));
}

/// The person is told for `NEW`; a newer version lies there and its
/// restart is under way: the word that `NEW` doesn't restart is over.
#[test]
fn the_word_to_reopen_goes_once_a_newer_version_restarts() {
    let world = world();
    let at = given_up_for_good(&world);
    world.host.starter_fails.store(false, Ordering::SeqCst);
    world.on_disk(OnDisk::whole("0.13.0"));
    assert_eq!(world.at(at + 30), Step::Settling("0.13.0".into()));
    assert_eq!(world.at(at + 50), Step::Restarts("0.13.0".into()));
    // Given up once: tried again later, and nothing says of 0.12.0 any more.
    world.at(at + 50 + RESTART_GIVEN_UP_AFTER.as_secs());
    let seen = world.host.seen.lock().unwrap();
    assert!(
        seen.told.iter().skip_while(|told| told.is_some()).count() > 0
            || seen
                .told
                .last()
                .is_some_and(|told| told.as_deref() == Some("0.13.0")),
        "the notice still names {NEW}: told {:?}",
        seen.told
    );
}

/// Work beside a dictation that began while the window was asked (a
/// History job, "Paste Last") keeps the restart off, as a dictation does,
/// but takes no application's place in front: a window that had the focus
/// comes back with it.
#[test]
fn a_window_given_back_for_work_beside_a_dictation_keeps_its_focus() {
    let world = world();
    world.replaced_and_settled();
    let jobs = world.jobs.clone();
    *world.host.on_shut_do.lock().unwrap() =
        Some(Box::new(move || jobs.store(true, Ordering::SeqCst)));
    assert!(matches!(
        world.at(20),
        Step::Waits {
            busy: Busy {
                dictation: true,
                ..
            },
            ..
        }
    ));
    assert_eq!(
        world.host.seen.lock().unwrap().reopened_with_focus,
        vec![true]
    );
}

/// "Paste Last Transcript" inserts into the application in front, so a
/// window given back while it runs takes no focus from it.
#[test]
fn a_window_given_back_while_paste_last_inserts_takes_no_focus() {
    let world = world();
    world.replaced_and_settled();
    let work = world.work.clone();
    let guard = Mutex::new(None);
    let guard = Arc::new(guard);
    let kept = guard.clone();
    *world.host.on_shut_do.lock().unwrap() =
        Some(Box::new(move || *kept.lock().unwrap() = work.begin()));
    assert!(matches!(world.at(20), Step::Waits { .. }));
    assert_eq!(
        world.host.seen.lock().unwrap().reopened_with_focus,
        vec![false]
    );
}

/// Runs the looks as the app's thread does (`app_ports::package_replaced::
/// start`): a look at the clock's moment, which itself takes `look_takes`
/// and, where it shuts the window, what that takes; then
/// `Step::next_look` of sleep after it. Until the starter is told to stop,
/// or `for_at_most`.
fn run_looks(world: &World, look_takes: Duration, for_at_most: Duration) {
    let end = world.t0 + for_at_most;
    *world.host.clock.lock().unwrap() = Some(world.t0);
    loop {
        let now = world.host.clock.lock().unwrap().unwrap();
        if now > end || world.host.starter_stopped_at.lock().unwrap().is_some() {
            return;
        }
        *world.host.look_at.lock().unwrap() = Some(now);
        let step = world.replaced.look(now);
        let mut clock = world.host.clock.lock().unwrap();
        *clock = Some(clock.unwrap() + look_takes + step.next_look());
    }
}

/// The starters stop waiting for the old process `STARTERS_WAIT` after
/// they started: at the looks' real rhythm, with the window's answer
/// waited for up to its limit (`WINDOW_ANSWERS_WITHIN`) and beyond, and a
/// look's own time, a restart is given up, and its starter told, well before that,
/// whatever moment the looks fall on.
#[test]
fn at_the_looks_real_pace_a_restart_is_given_up_well_before_a_starter_stops_waiting() {
    const MARGIN: Duration = Duration::from_secs(10);
    let window = WINDOW_ANSWERS_WITHIN.as_millis() as u64;
    for shut_takes_ms in [0, 400, window - 100, window, window + 300] {
        for look_takes_ms in [0, 7, 250] {
            let world = world();
            world.on_disk(OnDisk::whole(NEW));
            *world.host.shut_takes.lock().unwrap() = Duration::from_millis(shut_takes_ms);
            run_looks(
                &world,
                Duration::from_millis(look_takes_ms),
                Duration::from_secs(600),
            );
            let started = world
                .host
                .starter_started_at
                .lock()
                .unwrap()
                .expect("started");
            let stopped = world
                .host
                .starter_stopped_at
                .lock()
                .unwrap()
                .expect("given up");
            let after = stopped - started;
            assert!(
                after + MARGIN <= STARTERS_WAIT,
                "window {shut_takes_ms} ms, look {look_takes_ms} ms: given up {after:?} \
                 after its starter started"
            );
        }
    }
}

// ---- read against round 8 ----

/// A host whose starter never starts and whose `waiting` reads what the
/// last look found from another thread, as the window's command on the
/// main thread does (`get_update_offer`) while the notice is told.
/// Per `waiting` call: the version told, and whether the read came back
/// while the look was telling.
type ToldReads = Arc<Mutex<Vec<(Option<String>, bool)>>>;

struct ReadsWhileTold {
    replaced: Arc<std::sync::OnceLock<Arc<Replaced>>>,
    told: ToldReads,
}

impl ReplacedHost for ReadsWhileTold {
    fn busy(&self) -> Busy {
        Busy::default()
    }
    fn waiting(&self, version: Option<&str>) {
        let replaced = self.replaced.get().unwrap().clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(replaced.last_seen_on_disk());
        });
        let read = receiver.recv_timeout(Duration::from_secs(2)).is_ok();
        self.told
            .lock()
            .unwrap()
            .push((version.map(str::to_owned), read));
    }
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
        false
    }
    fn stop_starter(&self) {}
    fn exit(&self) {}
    fn save_fields(&self) {}
    fn holds_unsaved_text(&self) -> bool {
        false
    }
    fn restart_now_changed(&self, _now: &RestartNow) {}
}

/// The person was told to quit and open DanyWhere for `NEW`; a newer
/// version lies there, and the look takes that word away. It tells the
/// app so without the lock `last_seen_on_disk` and `app_ends` take, as
/// every other telling of the look does: a listener of the notice that
/// asks the main thread, which reads what the last look found or quits in
/// that moment, would wait for ever.
#[test]
fn the_word_to_reopen_is_taken_away_without_a_lock_the_main_thread_takes() {
    let cell = Arc::new(std::sync::OnceLock::new());
    let told = Arc::new(Mutex::new(Vec::new()));
    let disk = Disk(Arc::new(Mutex::new(OnDisk::whole(NEW))));
    let replaced = Arc::new(Replaced::new(
        RUNNING,
        None,
        disk.clone(),
        DictationGate::new(PhaseBoard::default(), AppWork::default(), || false),
        ReadsWhileTold {
            replaced: cell.clone(),
            told: told.clone(),
        },
    ));
    cell.set(replaced.clone()).ok().unwrap();
    let t0 = Instant::now();
    let mut at = 0;
    let mut refused = false;
    while !refused {
        assert!(at < 3600, "never given up for good");
        refused = replaced.look(t0 + Duration::from_secs(at)) == Step::Refused(NEW.into());
        at += 5;
    }
    assert_eq!(*told.lock().unwrap(), vec![], "nothing waited so far");
    *disk.0.lock().unwrap() = OnDisk::whole("0.13.0");
    let step = replaced.look(t0 + Duration::from_secs(at));
    assert_eq!(step, Step::Settling("0.13.0".into()));
    assert_eq!(
        *told.lock().unwrap(),
        vec![(None, true)],
        "the word was taken away while the look held the lock the main thread reads under"
    );
}
