use super::*;
use std::sync::{Arc, Mutex};

// --- Where it can work ---

#[test]
fn macos_holds_keys_with_accessibility_and_handy_keys() {
    use Availability::*;
    use KeyboardImplementation::{HandyKeys, Tauri};
    assert_eq!(
        availability(KeyPlatform::Macos, HandyKeys, false),
        Available
    );
    assert_eq!(
        availability(KeyPlatform::Macos, HandyKeys, true),
        NeedsAccessibility
    );
    assert_eq!(
        availability(KeyPlatform::Macos, Tauri, false),
        NeedsKeyboardLibrary
    );
    assert_eq!(
        availability(KeyPlatform::Macos, KeyboardImplementation::None, false),
        NeedsKeyboardLibrary
    );
}

/// Windows' hook holds the keys, but nobody has seen it on a real
/// Windows yet: there the setting says it doesn't work yet, whatever
/// the keyboard library, and no dictation holds a key.
#[test]
fn windows_holds_nothing_until_it_was_seen_on_a_real_windows() {
    use KeyboardImplementation::{HandyKeys, Tauri};
    for keyboard in [HandyKeys, Tauri, KeyboardImplementation::None] {
        for without_accessibility in [false, true] {
            assert_eq!(
                availability(KeyPlatform::Windows, keyboard, without_accessibility),
                Availability::NotYetOnThisSystem
            );
        }
    }
    assert!(!ACTS_ON.contains(&KeyPlatform::Windows));
    assert!(ACTS_ON.contains(&KeyPlatform::Linux));
}

/// What Windows needs once it acts there: handy-keys, and no
/// permission, so the flag of macOS' Accessibility means nothing.
#[test]
fn windows_would_hold_keys_with_handy_keys() {
    use Availability::*;
    use KeyboardImplementation::{HandyKeys, Tauri};
    for without_accessibility in [false, true] {
        assert_eq!(
            where_it_acts(KeyPlatform::Windows, HandyKeys, without_accessibility),
            Available
        );
        assert_eq!(
            where_it_acts(KeyPlatform::Windows, Tauri, without_accessibility),
            NeedsKeyboardLibrary
        );
        assert_eq!(
            where_it_acts(
                KeyPlatform::Windows,
                KeyboardImplementation::None,
                without_accessibility
            ),
            NeedsKeyboardLibrary
        );
    }
}

/// The keys that switch the window on Windows, each as handy-keys reads
/// it: the switcher, the next window, Task View, the virtual desktops,
/// the taskbar's programs by number, the desktop.
#[test]
fn the_window_switches_of_windows_are_named_and_read() {
    let keys = switch_keys(KeyPlatform::Windows);
    for key in [
        "Alt+Tab",
        "Alt+Shift+Tab",
        "Ctrl+Alt+Tab",
        "Alt+Escape",
        "Alt+Shift+Escape",
        "Super+Tab",
        "Super+Ctrl+Left",
        "Super+Ctrl+Right",
        "Super+1",
        "Super+9",
        "Super+0",
        "Super+D",
        "Super+M",
    ] {
        assert!(keys.contains(&key), "{key} missing from {keys:?}");
    }
    for key in keys {
        assert!(
            key.parse::<crate::key_combo::Hotkey>().is_ok(),
            "{key} doesn't read as a combination"
        );
    }
}

#[test]
fn the_setting_applies_only_where_it_is_on_and_can_work() {
    let mut settings = crate::settings::get_default_settings();
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    settings.accessibility_skipped = false;
    assert!(settings.forward_typed_keys, "on out of the box");
    assert!(applies(&settings, KeyPlatform::Macos));
    settings.forward_typed_keys = false;
    assert!(!applies(&settings, KeyPlatform::Macos));
    settings.forward_typed_keys = true;
    assert!(!applies(&settings, KeyPlatform::Windows));
    assert!(applies(&settings, KeyPlatform::Linux));
    settings.accessibility_skipped = true;
    assert!(!applies(&settings, KeyPlatform::Macos));
}

#[test]
fn the_window_switches_of_macos_are_named() {
    let keys = switch_keys(KeyPlatform::Macos);
    for key in ["Cmd+Tab", "Cmd+Shift+Tab", "Cmd+Grave", "Cmd+Shift+Grave"] {
        assert!(keys.contains(&key), "{key} missing from {keys:?}");
    }
    // Mission Control's Spaces: the window in front changes.
    for key in ["Ctrl+Left", "Ctrl+Right", "Ctrl+Up", "Ctrl+Down"] {
        assert!(keys.contains(&key), "{key} missing from {keys:?}");
    }
}

// --- When it holds and lets go ---

fn at(start: Instant, secs: u64) -> Instant {
    start + Duration::from_secs(secs)
}

#[test]
fn a_dictation_holds_from_its_start_until_its_text_went_in() {
    let t = Instant::now();
    let mut k = Keeper::default();
    assert_eq!(k.tick(t), KeeperAction::Nothing, "nothing to hold yet");
    assert_eq!(k.on_started(t, 1), KeeperAction::Close);
    assert!(k.holding());
    assert_eq!(k.tick(at(t, 2)), KeeperAction::Refresh, "recording");
    // The recording's end splits nothing: everything waits on.
    assert_eq!(k.tick(at(t, 4)), KeeperAction::Refresh, "transcribing");
    k.on_delivery_begins(1);
    assert_eq!(
        k.on_finished(t, 1),
        KeeperAction::Nothing,
        "the paste still runs"
    );
    assert_eq!(k.tick(at(t, 6)), KeeperAction::Refresh, "pasting");
    assert_eq!(k.on_delivery_ends(t, 1), KeeperAction::ReleaseAll);
    assert!(!k.holding());
    assert_eq!(k.tick(at(t, 8)), KeeperAction::Nothing);
}

#[test]
fn a_paste_thread_that_ends_before_the_pipeline_lets_go_at_its_end() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    k.on_delivery_begins(1);
    assert_eq!(k.on_delivery_ends(t, 1), KeeperAction::Nothing);
    assert_eq!(k.on_finished(t, 1), KeeperAction::ReleaseAll);
}

#[test]
fn a_dictation_without_text_lets_go_when_it_finishes() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    assert_eq!(k.on_finished(t, 1), KeeperAction::ReleaseAll);
    assert!(!k.holding());
}

#[test]
fn a_cancel_lets_everything_out_at_once() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    assert_eq!(k.on_cancelled(t), KeeperAction::ReleaseAll);
    assert!(!k.holding());
    assert_eq!(
        k.on_cancelled(t),
        KeeperAction::Nothing,
        "nothing held any more"
    );
}

/// A sign of progress at `now`, as the app gives it (`on_sign`).
fn sign(k: &mut Keeper, now: Instant, recording: bool) {
    let _ = k.on_sign(now, recording);
}

fn secs(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

#[test]
fn a_recording_never_holds_longer_than_the_most() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(1), true);
    assert_eq!(k.tick(t + MOST - secs(1)), KeeperAction::Refresh);
    // From then on the library's own hold time lets go.
    assert_eq!(k.tick(t + MOST), KeeperAction::Nothing);
}

#[test]
fn a_recording_holds_as_long_as_it_runs_within_the_most() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(1), true);
    assert_eq!(
        k.tick(t + secs(600)),
        KeeperAction::Refresh,
        "somebody speaks for long: the recording is theirs to end"
    );
}

#[test]
fn between_the_steps_only_the_reserve_holds() {
    // The recording ends; no step of its work says what it may take.
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    let end = t + secs(10);
    sign(&mut k, end, false);
    assert_eq!(k.tick(end + RESERVE - secs(1)), KeeperAction::Refresh);
    assert_eq!(
        k.tick(end + RESERVE),
        KeeperAction::Nothing,
        "nothing under way may take longer: the keys come out"
    );
}

#[test]
fn a_step_that_hangs_lets_the_keys_out_after_its_own_limit() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    let end = t + secs(10);
    sign(&mut k, end, false);
    // A run on the GPU, 20 s at most for ten seconds of audio, hangs.
    let run = end + secs(1);
    k.on_step(run, Some(1), secs(20));
    assert_eq!(
        k.tick(run + secs(20) + RESERVE - secs(1)),
        KeeperAction::Refresh
    );
    assert_eq!(k.tick(run + secs(20) + RESERVE), KeeperAction::Nothing);
}

#[test]
fn a_step_replaces_the_one_before_it() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    let end = t + secs(10);
    sign(&mut k, end, false);
    // A load that may take three minutes is done in two seconds; the
    // run after it may take 20 s, and hangs.
    k.on_step(end, Some(1), secs(180));
    let run = end + secs(2);
    k.on_step(run, Some(1), secs(20));
    assert_eq!(
        k.tick(run + secs(20) + RESERVE),
        KeeperAction::Nothing,
        "the hanging run's own limit counts, not the load's"
    );
}

#[test]
fn a_sign_never_cuts_a_step_short() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    let end = t + secs(10);
    // The flow's step may be told before the coordinator's phase,
    // which comes on a thread of its own: both orders hold alike.
    k.on_step(end, Some(1), secs(300));
    sign(&mut k, end + secs(1), false);
    sign(&mut k, end + secs(2), false);
    assert_eq!(
        k.tick(end + secs(300) + RESERVE - secs(1)),
        KeeperAction::Refresh
    );
    assert_eq!(k.tick(end + secs(300) + RESERVE), KeeperAction::Nothing);
}

#[test]
fn a_post_processing_within_its_own_limit_holds_to_its_end() {
    // Found in review: a three-minute dictation, post-processed by the local
    // model, may take its step for 386 s (`llm_timeouts`, the test
    // `the_local_model_s_limit_grows_with_the_dictation`; 1892 words took
    // 152 s on an M1 Pro). The step makes no sign until it ends, and
    // what was typed must still come after the text.
    let mut local = crate::settings::get_default_settings();
    local.post_process_provider_id = crate::settings::LOCAL_MODEL_PROVIDER_ID.to_string();
    // As long as the dictation `llm_timeouts` measured, 920 bytes a minute.
    let text = "x".repeat(3 * 920);
    let limit = crate::llm_timeouts::post_process_step(&local, &text, None, 0, 0);
    assert!(limit >= secs(386), "{limit:?}");
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    let recorded = secs(180);
    sign(&mut k, t + recorded, false);
    // Transcribed in a minute; the post-processing begins.
    let post_processing = t + recorded + secs(60);
    k.on_step(post_processing, Some(1), limit);
    sign(&mut k, post_processing, false);
    assert_eq!(
        k.tick(post_processing + secs(385)),
        KeeperAction::Refresh,
        "the keys come out in the middle of the post-processing, before the text"
    );
    assert_eq!(
        k.tick(post_processing + limit + RESERVE),
        KeeperAction::Nothing,
        "past its own limit it hangs"
    );
}

#[test]
fn a_new_dictation_forgets_the_steps_of_the_last() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(5), false);
    k.on_step(t + secs(5), Some(1), secs(300));
    assert_eq!(k.on_finished(t + secs(6), 1), KeeperAction::ReleaseAll);
    let next = t + secs(10);
    k.on_started(next, 2);
    sign(&mut k, next + secs(5), false);
    assert_eq!(k.tick(next + secs(5) + RESERVE), KeeperAction::Nothing);
}

// Escape may reach the keeper once the flow handed its text to the
// paste thread and before it finished: the paste thread may still put
// the text in, so the keys wait for it, and come out once it ended.
#[test]
fn a_cancel_once_the_paste_thread_began_waits_for_its_end() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    assert_eq!(k.on_cancelled(t + secs(4)), KeeperAction::Nothing);
    assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
    assert_eq!(k.tick(t + secs(5)), KeeperAction::Refresh);
    assert_eq!(k.on_delivery_ends(t + secs(6), 1), KeeperAction::ReleaseAll);
}

/// The wait for the pastes' turn as `danywhere-platform`'s
/// `paste_turn` tells it at `now` for session `session`: how long it may
/// still last, the holder's limit `holder_until` and five seconds beyond
/// (`PASTE_WAITS`).
fn waits_for_the_turn(k: &mut Keeper, now: Instant, session: u64, holder_until: Instant) {
    let _ = k.on_step(now, Some(session), holder_until + secs(5) - now);
}

// The next dictation's insertion waits for the pastes' turn behind the
// last one's typing: it holds as long as that wait may last, then, once
// the turn is its own, by its own insertion's limit, and no longer. A
// typing that hangs past its limit lets the keys out after the wait
// gave up, and the dictation waiting behind it holds nothing more.
#[test]
fn a_dictation_waiting_behind_a_typing_holds_with_its_limit_and_no_longer() {
    let t = Instant::now();
    let typing_until = t + secs(5) + secs(280);
    let waiting = |hangs: bool| {
        let mut k = Keeper::default();
        k.on_started(t, 1);
        sign(&mut k, t + secs(3), false);
        k.on_delivery_begins(1);
        k.on_finished(t + secs(4), 1);
        k.on_step(t + secs(5), Some(1), secs(280));
        let next = t + secs(6);
        k.on_started(next, 2);
        sign(&mut k, next + secs(3), false);
        k.on_delivery_begins(2);
        k.on_finished(next + secs(5), 2);
        k.on_step(next + secs(5), Some(2), secs(31));
        waits_for_the_turn(&mut k, next + secs(15), 2, typing_until);
        // Its own 31 s ran out long ago; it waits for the last one's turn.
        assert_eq!(k.tick(t + secs(200)), KeeperAction::Refresh);
        if !hangs {
            // The last text is in; the turn is its own, 31 s at most.
            let turn = t + secs(165);
            assert_eq!(k.on_delivery_ends(turn, 1), KeeperAction::Nothing);
            let _ = k.on_step(turn, Some(2), secs(31));
            assert_eq!(
                k.tick(turn + secs(31) + RESERVE - secs(1)),
                KeeperAction::Refresh
            );
            // Its paste thread's steps only lengthen what it holds: the
            // wait it was told before the turn came early still counts,
            // and nothing beyond it.
            let longest = (turn + secs(31)).max(typing_until + secs(5)) + RESERVE;
            assert_eq!(k.tick(longest - secs(1)), KeeperAction::Refresh);
            assert_eq!(
                k.tick(longest),
                KeeperAction::Nothing,
                "held past the longest limit it was told"
            );
        }
        k
    };
    waiting(false);
    let mut k = waiting(true);
    // The last one's typing hangs past its limit; the wait gives up 5 s
    // later, and the reserve after it.
    let past = typing_until + secs(5) + RESERVE;
    assert_eq!(k.tick(past - secs(1)), KeeperAction::Refresh);
    assert_eq!(k.tick(past), KeeperAction::Nothing);
    assert!(
        !k.holding(),
        "the keys stay held behind a typing that hangs"
    );
}

// Three dictations: the first types a long text; the second and the
// third each gave up the deliveries' turn and wait for the pastes' turn
// at the same time, the second first. The turn goes to them in that
// order, each told how long its wait may last as the holder changes
// and its own limit once it types. The keys come out only once none of
// them may still bring a text, never in the middle of one.
#[test]
fn three_dictations_hold_until_the_last_text_may_come() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    k.on_finished(t + secs(4), 1);
    let first_until = t + secs(5) + secs(280);
    k.on_step(t + secs(5), Some(1), secs(280));
    for (session, begun) in [(2, 6), (3, 12)] {
        k.on_started(t + secs(begun), session);
        sign(&mut k, t + secs(begun + 3), false);
        k.on_delivery_begins(session);
        k.on_finished(t + secs(begun + 5), session);
        k.on_step(t + secs(begun + 5), Some(session), secs(31));
        waits_for_the_turn(&mut k, t + secs(begun + 15), session, first_until);
    }
    // Both wait, at once, while the first one types.
    assert_eq!(k.tick(t + secs(150)), KeeperAction::Refresh);
    // The first text is in: the second types a short text, 31 s at
    // most; the third waits behind it.
    let second = t + secs(165);
    assert_eq!(k.on_delivery_ends(second, 1), KeeperAction::Nothing);
    let _ = k.on_step(second, Some(2), secs(31));
    waits_for_the_turn(&mut k, second, 3, second + secs(31));
    // The second is in; the third types 2500 characters.
    let third = second + secs(10);
    assert_eq!(k.on_delivery_ends(third, 2), KeeperAction::Nothing);
    let long = crate::delivery::insert_limit(&"x".repeat(2500), "");
    let _ = k.on_step(third, Some(3), long);
    assert_eq!(
        k.tick(third + secs(80)),
        KeeperAction::Refresh,
        "the keys come out in the middle of the third text"
    );
    // A fourth records meanwhile and is cancelled: the third still types.
    k.on_started(third + secs(81), 4);
    assert_eq!(k.on_cancelled(third + secs(82)), KeeperAction::Nothing);
    assert_eq!(
        k.on_delivery_ends(third + secs(85), 3),
        KeeperAction::ReleaseAll
    );
}

// A new dictation forgets the steps of the last only once the last one
// is over: while its paste thread still types its text, its own step
// holds; once it is in, only the new dictation's steps count.
#[test]
fn the_last_dictation_s_step_holds_only_until_its_text_is_in() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
    k.on_step(t + secs(4), Some(1), secs(300));
    let next = t + secs(10);
    k.on_started(next, 2);
    sign(&mut k, next + secs(5), false);
    assert_eq!(
        k.tick(next + secs(5) + RESERVE),
        KeeperAction::Refresh,
        "the last text is still typed"
    );
    assert_eq!(
        k.on_delivery_ends(next + secs(6), 1),
        KeeperAction::Nothing,
        "the next dictation still works"
    );
    assert_eq!(
        k.tick(next + secs(5) + RESERVE),
        KeeperAction::Nothing,
        "the last one's step is over with its text: only the next one's reserve counted"
    );
}

// --- Two dictations that overlap (second reading) ---
//
// The flow's `finished` comes before its paste thread ends, and the
// coordinator starts the next recording from then on (a remembered
// press at once). The paste thread of the last dictation and the next
// dictation then run side by side, and both tell their steps.

// The last dictation's long text is still typed (a typing tool on
// Linux, 5000 characters: `delivery::insert_limit` is 280 s) when the
// next dictation records, ends, and tells its short run.
#[test]
fn the_next_dictation_s_step_never_cuts_the_last_one_s_insertion_short() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
    let insertion = crate::delivery::insert_limit(&"x".repeat(5000), "");
    assert!(insertion >= secs(270), "{insertion:?}");
    k.on_step(t + secs(5), Some(1), insertion);
    // The next dictation: three seconds of recording, a run of 20 s at
    // most, nothing heard, finished.
    let next = t + secs(6);
    k.on_started(next, 2);
    sign(&mut k, next + secs(3), false);
    k.on_step(next + secs(3), Some(2), secs(20));
    assert_eq!(
        k.on_finished(next + secs(4), 2),
        KeeperAction::Nothing,
        "the paste runs"
    );
    sign(&mut k, next + secs(4), false);
    // The typing tool is still within its limit: the keys must wait.
    assert_eq!(
        k.tick(t + secs(100)),
        KeeperAction::Refresh,
        "the keys come out in the middle of the text being typed"
    );
    assert_eq!(
        k.on_delivery_ends(t + secs(160), 1),
        KeeperAction::ReleaseAll
    );
}

// The other way round: the last dictation's paste thread (after a redo
// for the application in front, whose hook took ten seconds) tells its
// hook and insertion while the next dictation already post-processes.
#[test]
fn the_last_dictation_s_paste_thread_never_cuts_the_next_one_s_step_short() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
    // Its paste thread redoes for the application in front and runs
    // the user's hook, 30 s at most.
    k.on_step(t + secs(4), Some(1), secs(30));
    // The next dictation meanwhile: recorded, transcribed, and its
    // post-processing by the local model may take 386 s.
    let next = t + secs(5);
    k.on_started(next, 2);
    sign(&mut k, next + secs(3), false);
    let post_processing = next + secs(4);
    k.on_step(post_processing, Some(2), secs(386));
    // The last one's hook is done; its short text goes in and its paste
    // thread ends.
    k.on_step(
        t + secs(14),
        Some(1),
        crate::delivery::insert_limit("a short text", ""),
    );
    assert_eq!(k.on_delivery_ends(t + secs(15), 1), KeeperAction::Nothing);
    assert_eq!(
        k.tick(post_processing + secs(300)),
        KeeperAction::Refresh,
        "the keys come out in the middle of the next dictation's post-processing"
    );
}

// Once the clock stopped refreshing, the library lets the keys out by
// itself and stays open (`Sluice::refresh` does nothing to an open
// sluice). While a paste thread of that dictation still runs (or
// hangs), the next dictation must close the library again.
#[test]
fn a_dictation_after_the_keys_went_out_by_themselves_holds_again() {
    let t = Instant::now();
    let mut k = Keeper::default();
    assert_eq!(k.on_started(t, 1), KeeperAction::Close);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
    k.on_step(t + secs(4), Some(1), secs(20));
    // The paste hangs past its limit: no refresh any more, and the
    // library opens after its own hold time.
    let gone = t + secs(4) + secs(20) + RESERVE;
    assert_eq!(k.tick(gone), KeeperAction::Nothing);
    assert_eq!(k.tick(gone + HOLD_WITHOUT_WORD), KeeperAction::Nothing);
    // The next dictation starts: its keys are to be held.
    assert_eq!(
        k.on_started(gone + secs(60), 2),
        KeeperAction::Close,
        "nothing closes the library again: this dictation holds no key"
    );
    assert_eq!(k.tick(gone + secs(62)), KeeperAction::Refresh);
}

// And the paste thread that hangs for good holds nothing of a later
// dictation: once that one is over, the keys go out at once, not only
// after the library's own hold time.
#[test]
fn a_paste_thread_that_hangs_for_good_keeps_no_later_dictation_s_keys() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    k.on_finished(t + secs(4), 1);
    k.on_step(t + secs(4), Some(1), secs(20));
    let later = t + secs(300);
    assert_eq!(k.on_started(later, 2), KeeperAction::Close);
    sign(&mut k, later + secs(3), false);
    assert_eq!(k.on_finished(later + secs(4), 2), KeeperAction::ReleaseAll);
    assert!(!k.holding());
    // Its delivery ends at last: nothing more to do.
    assert_eq!(
        k.on_delivery_ends(later + secs(900), 1),
        KeeperAction::Nothing
    );
}

// The next recording is cancelled (Escape) while the last dictation's
// text is still typed: what was typed during the last dictation's work
// must still come after its text.
#[test]
fn a_cancel_of_the_next_recording_keeps_the_keys_until_the_last_text_is_in() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    k.on_delivery_begins(1);
    assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
    k.on_step(t + secs(5), Some(1), secs(280));
    k.on_started(t + secs(6), 2);
    assert_eq!(
        k.on_cancelled(t + secs(7)),
        KeeperAction::Nothing,
        "the held keys go out in the middle of the text being typed"
    );
    assert_eq!(
        k.on_delivery_ends(t + secs(100), 1),
        KeeperAction::ReleaseAll
    );
}

// A step a thread tells without naming its dictation (one begun and not
// named yet) is the newest dictation's, never the last one's whose
// text still goes in.
#[test]
fn a_step_of_no_named_dictation_is_the_newest_one_s() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    k.on_delivery_begins(1);
    k.on_finished(t + secs(4), 1);
    k.on_step(t + secs(4), Some(1), secs(20));
    let next = t + secs(5);
    k.on_started(next, 2);
    sign(&mut k, next + secs(3), false);
    k.on_step(next + secs(3), None, secs(200));
    assert_eq!(
        k.tick(next + secs(150)),
        KeeperAction::Refresh,
        "the newest dictation's step"
    );
    assert_eq!(
        k.on_delivery_ends(next + secs(20), 1),
        KeeperAction::Nothing
    );
    assert_eq!(k.tick(next + secs(203) + RESERVE), KeeperAction::Nothing);
}

// Switched off, or the app ends: every dictation's keys go out, also
// those of a paste thread that still runs, and nothing it tells later
// holds them again.
#[test]
fn letting_go_lets_out_the_keys_of_every_dictation() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    k.on_finished(t + secs(4), 1);
    k.on_started(t + secs(5), 2);
    assert_eq!(k.let_go(), KeeperAction::ReleaseAll);
    assert!(!k.holding());
    assert_eq!(k.on_delivery_ends(t + secs(6), 1), KeeperAction::Nothing);
    k.on_step(t + secs(6), Some(2), secs(20));
    assert_eq!(k.tick(t + secs(7)), KeeperAction::Nothing);
    assert_eq!(k.let_go(), KeeperAction::Nothing);
}

#[test]
fn finishing_without_holding_does_nothing() {
    let mut k = Keeper::default();
    let t = Instant::now();
    assert_eq!(k.on_finished(t, 1), KeeperAction::Nothing);
    assert_eq!(k.on_delivery_ends(t, 1), KeeperAction::Nothing);
}

// The next dictation's paste thread tells its insertion
// (`delivery::insert_limit`: the turn's 10 s and the typing of its own
// text) and then waits: 10 s for the delivery's turn, and after that for
// `PASTE_LOCK` (`danywhere-platform`'s `clipboard::paste_into`), which
// the last dictation's paste holds for as long as its typing tool types.
// Its told limit runs out while it waits; when the last text is in, its
// own is still to come, and the keys must wait for it.
#[test]
fn a_dictation_waiting_for_the_last_one_s_typing_still_brings_its_text() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
    // 5000 characters through a typing tool: 280 s at most, 160 s here.
    k.on_step(
        t + secs(5),
        Some(1),
        crate::delivery::insert_limit(&"x".repeat(5000), ""),
    );
    // The next dictation: three seconds of recording, a short text.
    let next = t + secs(6);
    k.on_started(next, 2);
    sign(&mut k, next + secs(3), false);
    k.on_step(next + secs(3), Some(2), secs(20));
    k.on_delivery_begins(2);
    assert_eq!(k.on_finished(next + secs(5), 2), KeeperAction::Nothing);
    let its_insertion = crate::delivery::insert_limit("a short text", "");
    assert!(its_insertion <= secs(31), "{its_insertion:?}");
    k.on_step(next + secs(5), Some(2), its_insertion);
    // It waits for the pastes' turn, which the last one's paste holds
    // as long as its typing tool may type.
    waits_for_the_turn(
        &mut k,
        next + secs(15),
        2,
        t + secs(5) + crate::delivery::insert_limit(&"x".repeat(5000), ""),
    );
    // The last text is in after 160 s; the next one's paste thread gets
    // the paste lock only now and types its text.
    assert_eq!(
        k.on_delivery_ends(t + secs(165), 1),
        KeeperAction::Nothing,
        "the keys go out before the text of the dictation that waited for its turn"
    );
    let _ = k.on_step(t + secs(165), Some(2), its_insertion);
    assert_eq!(k.tick(t + secs(165) + its_insertion), KeeperAction::Refresh);
    assert_eq!(
        k.on_delivery_ends(t + secs(166), 2),
        KeeperAction::ReleaseAll
    );
}

// A recording past `MOST` is no longer refreshed, and the library opens
// by itself and stays open (`Sluice::refresh` does nothing to an open
// sluice, and nothing closes it again before the next start). The work
// after such a recording, and the typing of its long text, must hold
// again: what is typed then comes after the text, as after any dictation.
#[test]
fn the_work_after_a_recording_past_the_most_holds_again() {
    let t = Instant::now();
    let mut k = Keeper::default();
    assert_eq!(k.on_started(t, 1), KeeperAction::Close);
    sign(&mut k, t + secs(1), true);
    assert_eq!(k.tick(t + MOST), KeeperAction::Nothing);
    assert_eq!(k.tick(t + MOST + HOLD_WITHOUT_WORD), KeeperAction::Nothing);
    // The library is open now. The recording ends a minute later.
    let end = t + MOST + secs(60);
    assert_eq!(
        k.on_sign(end, false),
        KeeperAction::Close,
        "only a refresh, which an open library ignores: nothing typed during the \
         transcription and the typing of the text is held"
    );
    k.on_step(end, Some(1), secs(60));
    assert_eq!(k.tick(end + secs(1)), KeeperAction::Refresh);
}

// A dictation whose time ran out (its paste thread hangs for good) and
// that no other dictation follows: the library let its keys out by
// itself long ago, yet the keeper says it holds for ever, so the app's
// clock asks the library every 100 ms and its guard reads the focused
// field for as long as the app runs.
#[test]
fn a_dictation_whose_time_ran_out_is_no_longer_held() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    k.on_finished(t + secs(4), 1);
    k.on_step(t + secs(4), Some(1), secs(20));
    let gone = t + secs(4) + secs(20) + RESERVE + HOLD_WITHOUT_WORD;
    assert_eq!(k.tick(gone), KeeperAction::Nothing);
    assert_eq!(k.tick(gone + secs(3600)), KeeperAction::Nothing);
    assert!(
        !k.holding(),
        "an hour after the library opened by itself the keeper still holds"
    );
}

// "Paste Last Transcript" in an application with another profile redoes
// the newest entry on a thread it tags with that entry's recording
// session (`app_delivery`: `runs_of_redone(session_of_entry(..))`), so
// the redo's run and check are told as steps of the dictation that made
// the entry. While that dictation's paste thread still types its text,
// such a step replaces its insertion's limit.
#[test]
fn a_redo_outside_the_dictation_never_cuts_its_insertion_short() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    assert_eq!(k.on_finished(t + secs(4), 1), KeeperAction::Nothing);
    k.on_step(
        t + secs(5),
        Some(1),
        crate::delivery::insert_limit(&"x".repeat(5000), ""),
    );
    // "Paste Last Transcript" ten seconds into the typing: the redo's
    // run of the recording, 20 s at most, told for session 1.
    k.on_step(t + secs(15), Some(1), secs(20));
    assert_eq!(
        k.tick(t + secs(100)),
        KeeperAction::Refresh,
        "the keys come out in the middle of the text being typed"
    );
}

// Three dictations queue behind a long typing (a reading of the fourth
// round): the second and the third each gave up the deliveries' turn
// after its 10 s and wait for the pastes' turn. Once the first text is
// in, the third types first (the turn went to them in no order before
// it was handed out in the order of the waiting); its own limit, told
// as it took the turn, counts whatever the second does, so the keys
// never come out while it still types.
#[test]
fn a_later_dictation_that_types_first_keeps_its_own_limit() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    k.on_finished(t + secs(4), 1);
    k.on_step(t + secs(5), Some(1), secs(280));
    // The second: a short text, told once its wait for the turn gave up.
    k.on_started(t + secs(6), 2);
    sign(&mut k, t + secs(9), false);
    k.on_delivery_begins(2);
    k.on_finished(t + secs(11), 2);
    let short = crate::delivery::insert_limit("a short text", "");
    k.on_step(t + secs(21), Some(2), short);
    // The third: 2500 characters, 80 s of typing, 155 s at most.
    k.on_started(t + secs(12), 3);
    sign(&mut k, t + secs(15), false);
    k.on_delivery_begins(3);
    k.on_finished(t + secs(17), 3);
    let long = crate::delivery::insert_limit(&"x".repeat(2500), "");
    assert!(long >= secs(150), "{long:?}");
    k.on_step(t + secs(27), Some(3), long);
    // The first text is in; the third takes the pastes' turn and says
    // so with its limit.
    let first_in = t + secs(165);
    assert_eq!(k.on_delivery_ends(first_in, 1), KeeperAction::Nothing);
    let _ = k.on_step(first_in, Some(3), long);
    // 62 s later the third still types (80 s), well within its limit.
    assert_eq!(
        k.tick(first_in + short + RESERVE + secs(1)),
        KeeperAction::Refresh,
        "the keys come out in the middle of the third dictation's text"
    );
    assert!(k.holding());
}

// A step told while an earlier paste thread still runs counts by its
// own limit, whatever that thread does: here the earlier one's text is
// in long ago and its time ran out, but its thread still hangs after
// its paste (it holds neither turn). The next dictation gets the turn
// at once and types a long text: the keys wait for it.
#[test]
fn a_dictation_behind_a_thread_whose_time_ran_out_holds_by_its_own_limit() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    k.on_finished(t + secs(4), 1);
    k.on_step(t + secs(5), Some(1), secs(31));
    // The next one records for a minute and a half meanwhile.
    k.on_started(t + secs(6), 2);
    sign(&mut k, t + secs(7), true);
    assert_eq!(k.tick(t + secs(90)), KeeperAction::Refresh);
    sign(&mut k, t + secs(100), false);
    k.on_delivery_begins(2);
    k.on_finished(t + secs(102), 2);
    // Nobody holds a turn: it types its 5000 characters from now.
    k.on_step(t + secs(103), Some(2), secs(280));
    assert_eq!(
        k.tick(t + secs(103) + secs(60)),
        KeeperAction::Refresh,
        "the keys come out in the middle of the text being typed"
    );
    assert!(k.holding());
    assert_eq!(
        k.tick(t + secs(103) + secs(280) + RESERVE),
        KeeperAction::Nothing,
        "held past its own limit"
    );
}

// After a recording past `MOST` the library opened by itself. The
// recording's end closes it again at once: what is typed in the two
// seconds until the clock's next turn would pass the open library.
#[test]
fn the_end_of_a_recording_past_the_most_closes_the_library_at_once() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(1), true);
    assert_eq!(k.tick(t + MOST), KeeperAction::Nothing);
    // Still recording past `MOST`: nothing to close yet.
    assert_eq!(k.on_sign(t + MOST + secs(30), true), KeeperAction::Nothing);
    let end = t + MOST + secs(60);
    assert_eq!(k.on_sign(end, false), KeeperAction::Close, "at its end");
    assert_eq!(k.on_step(end, Some(1), secs(60)), KeeperAction::Nothing);
    assert_eq!(k.tick(end + TICK), KeeperAction::Refresh, "closed once");
}

// A step that ran past its limit let the library open by itself while
// the flow still runs; the flow's next step closes it at once.
#[test]
fn the_next_step_after_one_that_ran_out_closes_the_library_at_once() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_step(t + secs(3), Some(1), secs(20));
    let out = t + secs(3) + secs(20) + RESERVE;
    assert_eq!(k.tick(out), KeeperAction::Nothing);
    assert!(k.holding(), "its flow still runs");
    let next = out + secs(15);
    assert_eq!(
        k.on_step(next, Some(1), secs(60)),
        KeeperAction::Close,
        "at its next step"
    );
    assert_eq!(k.on_sign(next, false), KeeperAction::Nothing, "closed once");
    assert_eq!(k.tick(next + TICK), KeeperAction::Refresh);
}

#[derive(Default)]
struct Counted(Mutex<Vec<&'static str>>);

impl TypedKeys for Counted {
    fn delivery_begins(&self, _session: u64) {
        self.0.lock().unwrap().push("begins");
    }
    fn wait_until_in(&self) {
        self.0.lock().unwrap().push("in");
    }
    fn delivery_ends(&self, _session: u64) {
        self.0.lock().unwrap().push("ends");
    }
}

#[test]
fn a_paste_thread_ends_its_delivery_however_it_ends() {
    let typed = Arc::new(Counted::default());
    let delivering = Delivering::begin(Some(typed.clone() as Arc<dyn TypedKeys>), 1);
    assert_eq!(*typed.0.lock().unwrap(), vec!["begins"]);
    let thread = std::thread::spawn(move || {
        let _delivering = delivering;
        panic!("a paste that failed badly");
    });
    assert!(thread.join().is_err());
    // It waits for what went in before it lets the keys go.
    assert_eq!(*typed.0.lock().unwrap(), vec!["begins", "in", "ends"]);
    // Without the library nothing happens.
    drop(Delivering::begin(None, 1));
}

#[test]
fn the_library_refreshes_well_within_its_own_hold_time() {
    assert!(TICK * 3 <= HOLD_WITHOUT_WORD);
}

// --- Probe of the reading after the fifth round ---

// A dictation's paste waits for the pastes' turn and was told only the
// first holder's limit (10 s): the holder after that one, "Paste Last
// Transcript" with a long text, took the turn before it and it never
// heard of it (`paste_turn` wakes nobody when the first in line takes
// the turn). The clock gave the dictation up meanwhile. Once the turn
// is its own it says so with its own limit, 2500 characters to type:
// the keys typed from then on wait for that text, they don't go into
// the middle of it.
#[test]
fn probe_a_paste_given_up_while_it_waited_holds_again_once_it_types() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    k.on_finished(t + secs(4), 1);
    let _ = k.on_step(t + secs(4), Some(1), secs(31));
    // The wait behind the first holder, as the pastes' turn tells it.
    let _ = k.on_step(t + secs(5), Some(1), secs(10));
    // The holder it never heard of types for two minutes; its own
    // limits ran out, and the library opened by itself.
    assert_eq!(
        k.tick(t + secs(4) + secs(31) + RESERVE),
        KeeperAction::Nothing
    );
    // The turn is its own: 2500 characters, 155 s at most.
    let turn = t + secs(125);
    let long = crate::delivery::insert_limit(&"x".repeat(2500), "");
    assert_eq!(
        k.on_step(turn, Some(1), long),
        KeeperAction::Close,
        "its text is typed with the library open"
    );
    assert!(k.holding());
    assert_eq!(k.tick(turn + secs(60)), KeeperAction::Refresh);
}

// A paste thread whose dictation the clock gave up stays known while a
// later dictation comes and goes: once that thread takes the pastes'
// turn and tells its limit, the keys are held again for its text.
#[test]
fn a_paste_given_up_beside_a_later_dictation_holds_again_once_it_types() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    k.on_finished(t + secs(4), 1);
    let _ = k.on_step(t + secs(4), Some(1), secs(10));
    let gone = t + secs(4) + secs(10) + RESERVE;
    assert_eq!(k.tick(gone), KeeperAction::Nothing);
    assert!(!k.holding());
    // A later dictation, whole, while the first one's thread waits.
    assert_eq!(k.on_started(gone + secs(1), 2), KeeperAction::Close);
    sign(&mut k, gone + secs(2), false);
    k.on_delivery_begins(2);
    k.on_finished(gone + secs(3), 2);
    assert_eq!(
        k.on_delivery_ends(gone + secs(4), 2),
        KeeperAction::ReleaseAll
    );
    assert!(!k.holding());
    // The first one's turn comes.
    assert_eq!(
        k.on_step(gone + secs(5), Some(1), secs(20)),
        KeeperAction::Close
    );
    assert!(k.holding());
    assert_eq!(
        k.on_delivery_ends(gone + secs(8), 1),
        KeeperAction::ReleaseAll
    );
    assert!(!k.holding());
}

// Once such a thread ended, nothing of its dictation is held again.
#[test]
fn a_paste_given_up_that_ended_holds_nothing_after() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    k.on_finished(t + secs(4), 1);
    let _ = k.on_step(t + secs(4), Some(1), secs(10));
    let gone = t + secs(4) + secs(10) + RESERVE;
    assert_eq!(k.tick(gone), KeeperAction::Nothing);
    assert_eq!(k.on_delivery_ends(gone + secs(1), 1), KeeperAction::Nothing);
    assert_eq!(
        k.on_step(gone + secs(2), Some(1), secs(20)),
        KeeperAction::Nothing
    );
    assert!(!k.holding());
}

// A paste thread whose time ran out while a later dictation was still
// recording (so the clock moved nobody to "given up") is dropped when
// that later dictation ends: its turn comes afterwards and its text is
// typed with nothing held.
#[test]
fn probe_a_paste_that_ran_out_beside_a_recording_holds_again_once_it_types() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    k.on_finished(t + secs(4), 1);
    let _ = k.on_step(t + secs(4), Some(1), secs(10));
    let gone = t + secs(4) + secs(10) + RESERVE;
    k.on_started(gone - secs(20), 2);
    // The clock ticks while session 2 records: nothing is given up.
    assert_eq!(k.tick(gone + secs(1)), KeeperAction::Refresh);
    // Session 2 is cancelled.
    let _ = k.on_cancelled(gone + secs(2));
    // The first one's turn comes at last.
    assert_eq!(
        k.on_step(gone + secs(5), Some(1), secs(20)),
        KeeperAction::Close,
        "its text is typed with the library open"
    );
    assert!(k.holding());
}

// The same, where the later dictation ends with its text rather than a
// cancel: the first one's paste thread still waits and is kept.
#[test]
fn a_paste_that_ran_out_beside_a_later_dictation_that_ended_holds_again_once_it_types() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    k.on_finished(t + secs(4), 1);
    let _ = k.on_step(t + secs(4), Some(1), secs(10));
    let gone = t + secs(4) + secs(10) + RESERVE;
    k.on_started(gone - secs(20), 2);
    assert_eq!(k.tick(gone + secs(1)), KeeperAction::Refresh);
    sign(&mut k, gone + secs(2), false);
    k.on_delivery_begins(2);
    k.on_finished(gone + secs(3), 2);
    assert_eq!(
        k.on_delivery_ends(gone + secs(4), 2),
        KeeperAction::ReleaseAll,
        "nothing of either may come now"
    );
    assert!(!k.holding());
    assert_eq!(
        k.on_step(gone + secs(5), Some(1), secs(20)),
        KeeperAction::Close,
        "its text is typed with the library open"
    );
    assert!(k.holding());
    assert_eq!(
        k.on_delivery_ends(gone + secs(8), 1),
        KeeperAction::ReleaseAll
    );
}
// --- Probes of the reading after the seventh round ---

// A dictation whose flow still runs past its step's time (a step that
// outlasts its limit and the reserve) stays held by the clock's rule
// (`tick`: "one whose flow still runs stays held ... it closes the
// library again once it moves on"). Where an earlier dictation's paste
// thread ends in that time, `settle_after` drops it instead: its next
// step holds nothing, and its text is typed with the library open.
#[test]
fn probe_a_dictation_still_at_work_past_its_time_holds_again_after_an_earlier_paste_ended() {
    let t = Instant::now();
    let mut k = Keeper::default();
    // The first dictation: its flow is over, its paste thread types.
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    k.on_finished(t + secs(4), 1);
    let _ = k.on_step(t + secs(4), Some(1), secs(60));
    // The second: recorded, then a step of 10 s that takes far longer.
    k.on_started(t + secs(5), 2);
    sign(&mut k, t + secs(8), false);
    let _ = k.on_step(t + secs(8), Some(2), secs(10));
    // The first one's paste thread ends after both ran past their time.
    let late = t + secs(4) + secs(60) + RESERVE + secs(1);
    assert_eq!(k.on_delivery_ends(late, 1), KeeperAction::ReleaseAll);
    // The second one's step is over at last and its next begins.
    assert_eq!(
        k.on_step(late + secs(5), Some(2), secs(20)),
        KeeperAction::Close,
        "its work goes on: the library holds again, as after the clock alone"
    );
    k.on_delivery_begins(2);
    k.on_finished(late + secs(6), 2);
    let _ = k.on_step(late + secs(6), Some(2), secs(20));
    assert!(k.holding(), "its text is typed with the library open");
}

// The same sequence without the first dictation, for comparison: the
// clock alone keeps the dictation and its next step closes the library.
#[test]
fn probe_the_clock_alone_keeps_a_dictation_still_at_work_past_its_time() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t + secs(5), 2);
    sign(&mut k, t + secs(8), false);
    let _ = k.on_step(t + secs(8), Some(2), secs(10));
    let late = t + secs(4) + secs(60) + RESERVE + secs(1);
    assert_eq!(k.tick(late), KeeperAction::Nothing);
    assert_eq!(
        k.on_step(late + secs(5), Some(2), secs(20)),
        KeeperAction::Close
    );
    assert!(k.holding());
}

// A recording past `MOST` beside an earlier dictation whose paste
// thread ends only then: the recording is dropped, and nothing of its
// work holds the keys afterwards.
#[test]
fn probe_a_recording_past_most_holds_again_for_its_work_after_an_earlier_paste_ended() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + secs(3), false);
    k.on_delivery_begins(1);
    k.on_finished(t + secs(4), 1);
    k.on_started(t + secs(5), 2);
    let late = t + secs(5) + MOST + secs(1);
    // The first one's paste thread got its turn late, types and ends.
    assert_eq!(k.tick(late), KeeperAction::Nothing);
    assert_eq!(k.on_step(late, Some(1), secs(10)), KeeperAction::Close);
    let _ = k.on_delivery_ends(late + secs(50), 1);
    // The recording ends; its work begins.
    let _ = k.on_sign(late + secs(60), false);
    let _ = k.on_step(late + secs(60), Some(2), secs(20));
    assert!(k.holding(), "the work after the recording holds again");
}

// --- Closed in the tap at a start or hold key's press ---

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn a_press_closed_in_the_tap_holds_on_into_its_dictation() {
    let t = Instant::now();
    let mut k = Keeper::default();
    assert_eq!(
        k.on_trigger_closed(t),
        KeeperAction::Nothing,
        "the library closed itself already"
    );
    assert!(k.unsettled());
    assert_eq!(
        k.on_started(t + ms(5), 1),
        KeeperAction::Close,
        "the dictation's holding begins"
    );
    assert!(!k.unsettled());
    assert_eq!(k.on_key_settled(t, true), KeeperAction::Nothing);
    assert!(k.holding());
    assert_eq!(k.on_finished(t + ms(50), 1), KeeperAction::ReleaseAll);
}

#[test]
fn a_press_that_begins_nothing_lets_everything_out_at_once() {
    // DanyWhere busy with an update's restart, a key the workflow starts
    // nothing with: the coordinator's step ends without a recording.
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_trigger_closed(t);
    assert_eq!(k.on_key_settled(t, false), KeeperAction::ReleaseAll);
    assert!(!k.unsettled());
    assert!(!k.holding());
    assert_eq!(k.on_key_settled(t, false), KeeperAction::Nothing, "once");
}

#[test]
fn an_earlier_edge_settled_late_leaves_the_press_closed() {
    // The release of the key before, handled by the coordinator only
    // after the trigger closed: it says nothing of this press.
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_trigger_closed(t + ms(10));
    assert_eq!(k.on_key_settled(t, false), KeeperAction::Nothing);
    assert!(k.unsettled());
    assert_eq!(
        k.on_key_settled(t + ms(10), false),
        KeeperAction::ReleaseAll
    );
}

#[test]
fn a_start_that_fails_lets_everything_out() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_trigger_closed(t);
    assert_eq!(k.on_start_failed(), KeeperAction::ReleaseAll);
    assert!(!k.unsettled());
    assert_eq!(k.on_key_settled(t, true), KeeperAction::Nothing);
}

#[test]
fn a_hold_key_released_too_soon_lets_out_what_waited() {
    // A hold shortcut alone: its recording begins, and a release before
    // the hold time discards it, as a cancel.
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_trigger_closed(t);
    k.on_started(t, 1);
    k.on_key_settled(t, true);
    assert_eq!(k.on_cancelled(t + ms(100)), KeeperAction::ReleaseAll);
    assert_eq!(k.on_key_settled(t + ms(100), false), KeeperAction::Nothing);
}

#[test]
fn a_cancel_before_the_start_showed_lets_out_what_waited() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_trigger_closed(t);
    assert_eq!(k.on_cancelled(t), KeeperAction::ReleaseAll);
    assert!(!k.unsettled());
}

#[test]
fn a_press_while_a_dictation_holds_changes_nothing() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + ms(10), false);
    assert_eq!(k.on_trigger_closed(t + ms(20)), KeeperAction::Nothing);
    assert_eq!(
        k.on_key_settled(t + ms(20), false),
        KeeperAction::Nothing,
        "the dictation's keys still wait for its text"
    );
    assert!(k.holding());
}

#[test]
fn a_press_nothing_settles_lets_go_after_its_time() {
    // A press the app dropped before the coordinator: the clock lets
    // the keys out, long before the library's own hold time.
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_trigger_closed(t);
    assert_eq!(k.tick(t + UNSETTLED_MOST - ms(1)), KeeperAction::Nothing);
    assert!(k.unsettled());
    assert_eq!(k.tick(t + UNSETTLED_MOST), KeeperAction::ReleaseAll);
    assert!(!k.unsettled());
    assert_eq!(k.tick(t + UNSETTLED_MOST + ms(1)), KeeperAction::Nothing);
    assert!(UNSETTLED_MOST < HOLD_WITHOUT_WORD);
}

#[test]
fn a_press_settled_as_recording_that_never_shows_lets_go_after_its_time() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_trigger_closed(t);
    assert_eq!(k.on_key_settled(t, true), KeeperAction::Nothing);
    assert!(k.unsettled());
    assert_eq!(k.tick(t + UNSETTLED_MOST), KeeperAction::ReleaseAll);
}

#[test]
fn the_app_s_end_lets_out_a_press_closed_in_the_tap() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_trigger_closed(t);
    assert_eq!(k.let_go(), KeeperAction::ReleaseAll);
    assert!(!k.unsettled());
}

#[test]
fn only_macos_closes_in_the_tap() {
    // Linux holds a fresh key only once a look found no password
    // field, which no tap can wait for; Windows holds nothing yet.
    assert!(closes_in_tap(KeyPlatform::Macos));
    assert!(!closes_in_tap(KeyPlatform::Linux));
    assert!(!closes_in_tap(KeyPlatform::Windows));
}

/// The gap known since 0.9.10: a dictation that starts while the last
/// one's text still goes in holds on, so what was typed between the
/// two comes only after the new text. Closing in the tap doesn't change
/// it: the start key finds the keys held already for the last text.
#[test]
fn known_gap_keys_typed_while_the_last_text_goes_in_wait_for_the_next_text() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + ms(10), false);
    k.on_delivery_begins(1);
    assert_eq!(k.on_finished(t + ms(20), 1), KeeperAction::Nothing);
    // Typed now: held for the first text. The next start key:
    assert_eq!(k.on_trigger_closed(t + ms(30)), KeeperAction::Nothing);
    assert_eq!(k.on_started(t + ms(40), 2), KeeperAction::Close);
    assert_eq!(k.on_key_settled(t + ms(30), true), KeeperAction::Nothing);
    assert_eq!(
        k.on_delivery_ends(t + ms(50), 1),
        KeeperAction::Nothing,
        "the first text is in, and what was typed meanwhile still waits"
    );
    assert!(k.holding());
    assert_eq!(
        k.on_cancelled(t + ms(60)),
        KeeperAction::ReleaseAll,
        "only once the second dictation is over"
    );
}

// --- A press closed in the tap and what else happens meanwhile ---

/// What the app's end and a restart for a replaced package look at: a
/// press closed in the tap keeps keys before any dictation holds them, and
/// they must go out before the process ends.
#[test]
fn a_press_closed_in_the_tap_keeps_keys_the_app_s_end_lets_out() {
    let t = Instant::now();
    let mut k = Keeper::default();
    assert!(!k.keeps_keys());
    k.on_trigger_closed(t);
    assert!(k.keeps_keys(), "what was typed since the press is held");
    assert_eq!(k.let_go(), KeeperAction::ReleaseAll);
    assert!(!k.keeps_keys());
}

/// A start that runs (the coordinator's phase `Starting`) but is slow,
/// a Bluetooth microphone opened for the first time, say: the press's
/// own short time doesn't let the keys out before the text.
#[test]
fn a_slow_start_keeps_the_keys_past_the_press_s_time() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_trigger_closed(t);
    sign(&mut k, t + ms(5), true);
    let late = t + UNSETTLED_MOST + secs(1);
    assert_ne!(k.tick(late), KeeperAction::ReleaseAll);
    assert_eq!(
        k.tick(late),
        KeeperAction::Refresh,
        "the library's own hold time doesn't run out either"
    );
    assert!(k.keeps_keys());
    assert_eq!(k.on_started(late + ms(10), 1), KeeperAction::Close);
    assert_eq!(k.on_key_settled(t, true), KeeperAction::Nothing);
    assert!(k.holding());
    assert_eq!(k.on_finished(late + ms(50), 1), KeeperAction::ReleaseAll);
}

/// A start that never comes back is let go of after its own time.
#[test]
fn a_start_that_never_ends_lets_go_after_its_time() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_trigger_closed(t);
    sign(&mut k, t, true);
    assert!(STARTING_MOST > UNSETTLED_MOST);
    assert_eq!(k.tick(t + STARTING_MOST - ms(1)), KeeperAction::Refresh);
    assert_eq!(k.tick(t + STARTING_MOST), KeeperAction::ReleaseAll);
    assert!(!k.keeps_keys());
    assert_eq!(k.tick(t + STARTING_MOST + ms(1)), KeeperAction::Nothing);
}

/// A start that ends up recording nothing after its phase `Starting` (the
/// key's step ends without a recording) lets go at once.
#[test]
fn a_start_that_records_nothing_lets_go_at_once() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_trigger_closed(t);
    sign(&mut k, t + ms(5), true);
    assert_eq!(k.on_start_failed(), KeeperAction::ReleaseAll);
    assert!(!k.keeps_keys());
}

/// The last dictation's text goes in while the next start key's press
/// waits for a slow microphone: the last text's end lets out nothing the
/// new press holds, which waits for the new text.
#[test]
fn the_last_text_in_lets_out_nothing_a_new_press_holds() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + ms(10), false);
    k.on_delivery_begins(1);
    assert_eq!(k.on_finished(t + ms(20), 1), KeeperAction::Nothing);
    k.on_trigger_closed(t + ms(30));
    sign(&mut k, t + ms(31), true);
    assert_eq!(
        k.on_delivery_ends(t + ms(50), 1),
        KeeperAction::Nothing,
        "the new press still holds"
    );
    assert!(k.keeps_keys());
    assert_eq!(k.tick(t + ms(500)), KeeperAction::Refresh);
    assert_eq!(k.on_started(t + ms(900), 2), KeeperAction::Close);
    assert_eq!(k.on_key_settled(t + ms(30), true), KeeperAction::Nothing);
    assert_eq!(k.on_finished(t + ms(1000), 2), KeeperAction::ReleaseAll);
}

/// The same, where the new press begins nothing after all: everything
/// goes out once that is known.
#[test]
fn the_last_text_in_then_a_press_that_begins_nothing_lets_everything_out() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    sign(&mut k, t + ms(10), false);
    k.on_delivery_begins(1);
    k.on_finished(t + ms(20), 1);
    k.on_trigger_closed(t + ms(30));
    assert_eq!(k.on_delivery_ends(t + ms(50), 1), KeeperAction::Nothing);
    assert_eq!(
        k.on_key_settled(t + ms(30), false),
        KeeperAction::ReleaseAll
    );
    assert!(!k.keeps_keys());
}

/// A recording shown past [`MOST`] holds no more (the library opened by
/// itself); a start or hold key's press then closes the library in the
/// tap (a paused tap-through key at its key-down): where it changes
/// nothing, the keys go out within the press's own time, not the
/// library's.
#[test]
fn a_press_in_a_recording_past_its_time_lets_go_within_the_press_s_time() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    let past = t + MOST + secs(1);
    assert_eq!(k.tick(past), KeeperAction::Nothing);
    k.on_trigger_closed(past);
    assert_eq!(k.on_key_settled(past, true), KeeperAction::Nothing);
    assert_eq!(
        k.tick(past + UNSETTLED_MOST),
        KeeperAction::ReleaseAll,
        "nothing holds for the recording any more"
    );
    // Its work after the recording holds again.
    assert_eq!(k.on_sign(past + secs(3), false), KeeperAction::Close);
}
