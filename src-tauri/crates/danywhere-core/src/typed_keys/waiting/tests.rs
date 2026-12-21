use super::*;
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;
use crate::surface::testing::{RecordingSurface, SurfaceCall};
use crate::typed_keys::applies;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// A keyboard library that answers from a script, one answer per question
/// (the last one again once the script is through), and counts them.
#[derive(Default)]
struct Library {
    script: Mutex<Vec<Option<usize>>>,
    asked: AtomicUsize,
}

impl Library {
    fn answering(script: &[Option<usize>]) -> Self {
        Self {
            script: Mutex::new(script.iter().rev().copied().collect()),
            asked: AtomicUsize::new(0),
        }
    }
    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl HeldEvents for Library {
    fn held_events(&self) -> Option<usize> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let mut script = self.script.lock().unwrap();
        if script.len() > 1 {
            script.pop().unwrap()
        } else {
            script.last().copied().flatten()
        }
    }
}

/// What the overlay was told of the waiting keys.
fn told(surface: &RecordingSurface) -> Vec<u32> {
    surface
        .take()
        .into_iter()
        .filter_map(|call| match call {
            SurfaceCall::WaitingKeys(keys) => Some(keys),
            _ => None,
        })
        .collect()
}

struct Run {
    forwarding: Mutex<Forwarding>,
    surface: RecordingSurface,
    start: Instant,
    ms: u64,
    /// The recording session of the newest dictation.
    session: u64,
}

impl Run {
    fn new() -> Self {
        Self {
            forwarding: Mutex::new(Forwarding::default()),
            surface: RecordingSurface::default(),
            start: Instant::now(),
            ms: 0,
            session: 0,
        }
    }
    fn now(&self) -> Instant {
        self.start + Duration::from_millis(self.ms)
    }
    fn phase(&mut self, phase: RecordingPhase, applies: bool) -> KeeperAction {
        let now = self.now();
        lock(&self.forwarding).on_phase(phase, self.session, || applies, now, &self.surface)
    }
    fn start_dictation(&mut self) -> KeeperAction {
        self.session += 1;
        self.phase(RecordingPhase::Started, true)
    }
    /// The clock's turns, `ASK_EVERY` apart, as the app's thread runs them.
    fn turns(&mut self, library: &Library, n: usize) -> Vec<KeeperAction> {
        (0..n)
            .map(|_| {
                self.ms += ASK_EVERY.as_millis() as u64;
                let now = self.now();
                Forwarding::poll(&self.forwarding, library, &self.surface, now)
            })
            .collect()
    }
    fn finish_and_deliver(&mut self) -> Vec<KeeperAction> {
        let now = self.now();
        let mut forwarding = lock(&self.forwarding);
        forwarding.on_delivery_begins(self.session);
        vec![
            forwarding.on_finished(self.session, now, &self.surface),
            forwarding.on_delivery_ends(self.session, now, &self.surface),
        ]
    }
}

// --- What a person calls a key ---

#[test]
fn a_press_and_its_release_are_one_key() {
    assert_eq!(keys_of(0), 0);
    // A key still down: its press alone waits.
    assert_eq!(keys_of(1), 1);
    assert_eq!(keys_of(2), 1);
    assert_eq!(keys_of(3), 2);
    assert_eq!(keys_of(6), 3);
    assert_eq!(keys_of(usize::MAX), u32::MAX);
}

// --- Acceptance 1: the number follows the library ---

#[test]
fn the_overlay_hears_each_change_of_the_number_once() {
    let mut run = Run::new();
    assert_eq!(run.start_dictation(), KeeperAction::Close);
    // 0, 1, 3, 0 keys: 0, 2, 6 and 0 events.
    let library = Library::answering(&[Some(0), Some(2), Some(6), Some(0)]);
    run.turns(&library, 4);
    assert_eq!(told(&run.surface), vec![1, 3, 0]);
    assert_eq!(library.asked(), 4);
}

#[test]
fn the_same_number_twice_is_told_once() {
    let mut run = Run::new();
    run.start_dictation();
    // 5 and 6 events are three keys both, the second time still down.
    let library = Library::answering(&[Some(2), Some(2), Some(5), Some(6), Some(6)]);
    run.turns(&library, 5);
    assert_eq!(told(&run.surface), vec![1, 3]);
}

#[test]
fn a_cancel_ends_at_zero_at_once() {
    let mut run = Run::new();
    run.start_dictation();
    run.turns(&Library::answering(&[Some(8)]), 2);
    assert_eq!(told(&run.surface), vec![4]);
    assert_eq!(
        run.phase(RecordingPhase::Cancelled, true),
        KeeperAction::ReleaseAll
    );
    assert_eq!(told(&run.surface), vec![0]);
    // Nothing is asked afterwards.
    let after = Library::answering(&[Some(8)]);
    run.turns(&after, 5);
    assert_eq!(after.asked(), 0);
    assert!(told(&run.surface).is_empty());
}

#[test]
fn the_end_of_the_dictation_ends_at_zero_at_once() {
    let mut run = Run::new();
    run.start_dictation();
    let library = Library::answering(&[Some(4)]);
    run.turns(&library, 1);
    assert_eq!(
        run.phase(RecordingPhase::Stopped, true),
        KeeperAction::Nothing
    );
    // Transcribing and post-processing: the keys still wait.
    run.turns(&library, 3);
    assert_eq!(told(&run.surface), vec![2]);
    assert_eq!(
        run.finish_and_deliver(),
        vec![KeeperAction::Nothing, KeeperAction::ReleaseAll]
    );
    assert_eq!(told(&run.surface), vec![0]);
}

#[test]
fn a_library_that_stops_answering_ends_at_zero() {
    let mut run = Run::new();
    run.start_dictation();
    run.turns(&Library::answering(&[Some(6), None]), 2);
    assert_eq!(told(&run.surface), vec![3, 0]);
}

// --- Acceptance 2: nothing where the setting doesn't hold keys ---

#[test]
fn where_the_setting_holds_no_keys_the_library_is_never_asked() {
    let mut on = crate::settings::get_default_settings();
    on.forward_typed_keys = true;
    on.keyboard_implementation = KeyboardImplementation::HandyKeys;
    on.accessibility_skipped = false;
    let mut off = on.clone();
    off.forward_typed_keys = false;
    let mut without_accessibility = on.clone();
    without_accessibility.accessibility_skipped = true;
    let mut other_keyboard = on.clone();
    other_keyboard.keyboard_implementation = KeyboardImplementation::Tauri;
    let cases = [
        (&off, KeyPlatform::Macos),
        (&without_accessibility, KeyPlatform::Macos),
        (&other_keyboard, KeyPlatform::Macos),
        (&other_keyboard, KeyPlatform::Linux),
        // Windows holds nothing until it acts there (`ACTS_ON`), with
        // handy-keys too.
        (&on, KeyPlatform::Windows),
        (&off, KeyPlatform::Windows),
        (&other_keyboard, KeyPlatform::Windows),
    ];
    for (settings, platform) in cases {
        let mut run = Run::new();
        let library = Library::answering(&[Some(4)]);
        let holds = applies(settings, platform);
        assert!(!holds);
        assert_eq!(
            run.phase(RecordingPhase::Started, holds),
            KeeperAction::Nothing
        );
        run.turns(&library, 10);
        run.phase(RecordingPhase::Stopped, holds);
        run.turns(&library, 10);
        run.finish_and_deliver();
        run.phase(RecordingPhase::Cancelled, holds);
        assert_eq!(library.asked(), 0, "{platform:?}");
        assert!(run.surface.take().is_empty(), "{platform:?}");
        // Its clock sleeps as long as it always did.
        assert_eq!(lock(&run.forwarding).next_tick(), TICK);
    }
}

#[test]
fn the_clock_asks_often_only_while_keys_are_held() {
    let mut run = Run::new();
    assert_eq!(lock(&run.forwarding).next_tick(), TICK);
    run.start_dictation();
    assert_eq!(lock(&run.forwarding).next_tick(), ASK_EVERY);
    run.phase(RecordingPhase::Cancelled, true);
    assert_eq!(lock(&run.forwarding).next_tick(), TICK);
}

// --- Acceptance 3: a new dictation never starts with an old number ---

#[test]
fn a_dictation_after_a_cancelled_one_starts_without_a_number() {
    let mut run = Run::new();
    run.start_dictation();
    run.turns(&Library::answering(&[Some(10)]), 2);
    assert_eq!(told(&run.surface), vec![5]);
    run.phase(RecordingPhase::Cancelled, true);
    assert_eq!(told(&run.surface), vec![0]);

    assert_eq!(run.start_dictation(), KeeperAction::Close);
    assert!(told(&run.surface).is_empty(), "nothing waits yet");
    run.turns(&Library::answering(&[Some(0)]), 3);
    assert!(told(&run.surface).is_empty());
    run.turns(&Library::answering(&[Some(2)]), 1);
    assert_eq!(told(&run.surface), vec![1]);
}

#[test]
fn an_answer_from_the_dictation_before_is_never_shown() {
    let mut run = Run::new();
    run.start_dictation();
    let (_, ask) = lock(&run.forwarding).tick(run.now());
    let ask = ask.expect("asked while holding");
    run.phase(RecordingPhase::Cancelled, true);
    run.start_dictation();
    // The first dictation's answer comes late.
    lock(&run.forwarding).answer(ask, Some(10), &run.surface);
    assert!(told(&run.surface).is_empty());
}

// --- In time, and the library still held ---

#[test]
fn a_key_shows_within_a_quarter_second() {
    assert!(ASK_EVERY + ANSWER_WAIT <= Duration::from_millis(250));
}

#[test]
fn asking_often_still_refreshes_the_library_every_tick_only() {
    let mut run = Run::new();
    run.start_dictation();
    let library = Library::answering(&[Some(0)]);
    // Six seconds of turns.
    let actions = run.turns(&library, 60);
    let refreshes = actions
        .iter()
        .filter(|a| **a == KeeperAction::Refresh)
        .count();
    assert_eq!(refreshes, 3);
    assert_eq!(library.asked(), 60);
}

#[test]
fn a_dictation_that_starts_while_keys_still_wait_shows_them_again() {
    let mut run = Run::new();
    run.start_dictation();
    let library = Library::answering(&[Some(4)]);
    run.turns(&library, 1);
    assert_eq!(told(&run.surface), vec![2]);
    run.phase(RecordingPhase::Stopped, true);
    lock(&run.forwarding).on_delivery_begins(run.session);
    // The next recording starts while the text still goes in: the library
    // is closed again (which does nothing to a closed sluice), and the
    // overlay, which starts it without a number, hears the number once more.
    assert_eq!(run.start_dictation(), KeeperAction::Close);
    run.turns(&library, 2);
    assert_eq!(told(&run.surface), vec![2]);
}

// `Keeper::on_started` closes the library at every start, for a library
// that opened by itself. One that hasn't opened yet takes the `Close` as
// nothing (`Sluice::close`: "no-op when closed") and goes on counting its
// own hold time from the last refresh, while `Forwarding::after` takes the
// `Close` for a refresh and puts the next one off by `TICK`. A start in the
// last two seconds before the library opens by itself (an earlier
// dictation's time ran out, its paste thread still runs) is refreshed too
// late: the library opens under the new recording, and no refresh closes it.
#[test]
fn a_start_just_before_the_library_opens_by_itself_refreshes_at_once() {
    use crate::typed_keys::{HOLD_WITHOUT_WORD, RESERVE};
    let mut run = Run::new();
    run.start_dictation();
    {
        let mut forwarding = lock(&run.forwarding);
        forwarding.on_sign(run.start, false, &run.surface);
        forwarding.on_delivery_begins(1);
        assert_eq!(
            forwarding.on_finished(1, run.start, &run.surface),
            KeeperAction::Nothing
        );
        // Its insertion, 20 s at most, hangs.
        forwarding.on_step(run.start, Some(1), Duration::from_secs(20), &run.surface);
    }
    let limit = Duration::from_secs(20) + RESERVE;
    // The clock, every `ASK_EVERY`, until the dictation's time ran out.
    let mut last_refresh = None;
    let mut at = Duration::ZERO;
    while at < limit + TICK {
        at += ASK_EVERY;
        if lock(&run.forwarding).tick(run.start + at).0 == KeeperAction::Refresh {
            last_refresh = Some(at);
        }
    }
    let last_refresh = last_refresh.expect("refreshed while its step ran");
    let opens = last_refresh + HOLD_WITHOUT_WORD;
    // The next dictation starts a second before the library opens.
    let start = opens - Duration::from_secs(1);
    run.session = 2;
    let action = lock(&run.forwarding).on_phase(
        RecordingPhase::Started,
        2,
        || true,
        run.start + start,
        &run.surface,
    );
    assert_eq!(action, KeeperAction::Close, "a no-op on a closed library");
    let mut refreshed = false;
    let mut at = start;
    while at + ASK_EVERY < opens {
        at += ASK_EVERY;
        refreshed |= lock(&run.forwarding).tick(run.start + at).0 == KeeperAction::Refresh;
    }
    assert!(
        refreshed,
        "no refresh between the start at {start:?} and {opens:?}, when the library opens by \
         itself under the new recording"
    );
}

// --- Closed in the tap at a start or hold key's press ---

#[test]
fn a_start_that_fails_after_a_press_closed_in_the_tap_lets_the_keys_out() {
    let mut run = Run::new();
    let now = run.now();
    assert_eq!(
        lock(&run.forwarding).on_trigger_closed(now),
        KeeperAction::Nothing
    );
    run.session += 1;
    assert_eq!(
        run.phase(RecordingPhase::StartFailed, true),
        KeeperAction::ReleaseAll
    );
}

#[test]
fn a_press_that_begins_nothing_lets_the_keys_out_and_asks_nothing() {
    let mut run = Run::new();
    let now = run.now();
    lock(&run.forwarding).on_trigger_closed(now);
    let library = Library::answering(&[Some(2)]);
    run.turns(&library, 1);
    assert_eq!(library.asked(), 0, "no dictation holds: no number shows");
    assert_eq!(
        lock(&run.forwarding).on_key_settled(now, false, &run.surface),
        KeeperAction::ReleaseAll
    );
    assert!(told(&run.surface).is_empty());
}

#[test]
fn the_clock_looks_soon_at_a_press_closed_in_the_tap() {
    let mut run = Run::new();
    assert_eq!(lock(&run.forwarding).next_tick(), TICK);
    let now = run.now();
    lock(&run.forwarding).on_trigger_closed(now);
    assert!(lock(&run.forwarding).next_tick() < crate::typed_keys::UNSETTLED_MOST);
    // Nothing settles it: the clock lets the keys out in time.
    let library = Library::answering(&[None]);
    let actions = run.turns(&library, 25);
    assert!(actions.contains(&KeeperAction::ReleaseAll));
}
