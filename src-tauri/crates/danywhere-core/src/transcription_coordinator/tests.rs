use super::*;
use std::sync::{mpsc, Arc};

/// The three activation modes Handy had, as the tests below were
/// written: since 2026-11-26 the lists the pressed combination is in
/// (`start_keys::Roles`) say how a press drives a recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShortcutActivation {
    /// Only start shortcuts have the combination.
    Toggle,
    /// Only hold shortcuts have it.
    PushToTalk,
    /// Start and hold shortcuts have it.
    HoldOrToggle,
}

impl ShortcutActivation {
    fn mode(self) -> PressMode {
        match self {
            Self::Toggle => PressMode::Tap,
            Self::PushToTalk => PressMode::Hold,
            Self::HoldOrToggle => PressMode::Auto,
        }
    }
}

/// The roles of `binding_id`'s combination in `mode`, with end shortcut
/// `end`; its start and hold shortcuts have the binding's id.
fn roles_in(
    binding_id: &str,
    mode: ShortcutActivation,
    end: Option<String>,
) -> crate::start_keys::Roles {
    crate::start_keys::Roles {
        start: (mode != ShortcutActivation::PushToTalk).then(|| binding_id.to_string()),
        hold: (mode != ShortcutActivation::Toggle).then(|| binding_id.to_string()),
        end,
        instruction: None,
        way_out: false,
    }
}

/// A key's edge of `binding_id` in `mode`.
fn key_input(
    binding_id: &str,
    mode: ShortcutActivation,
    is_pressed: bool,
    hold_threshold: Duration,
    end: Option<String>,
) -> InputEvent {
    InputEvent {
        binding_id: binding_id.to_string(),
        hotkey_string: binding_id.to_string(),
        is_pressed,
        hold_threshold,
        external: None,
        received_at: Instant::now(),
        roles: roles_in(binding_id, mode, end),
    }
}

/// Remote control's toggle as `binding_id`, ending as a press of it
/// would.
fn remote_input(binding_id: &str) -> InputEvent {
    InputEvent {
        binding_id: binding_id.to_string(),
        hotkey_string: binding_id.to_string(),
        is_pressed: true,
        hold_threshold: Duration::ZERO,
        external: Some(EndChoice::Start(binding_id.to_string()).into()),
        received_at: Instant::now(),
        roles: crate::start_keys::Roles::default(),
    }
}

#[test]
fn push_to_talk_release_while_recording_defers_release() {
    assert_eq!(
        classify_ptt_event(None, false, true, "transcribe", Some("transcribe")),
        PttAction::DeferRelease
    );
}

#[test]
fn push_to_talk_press_matching_pending_release_cancels_release() {
    assert_eq!(
        classify_ptt_event(
            Some("transcribe"),
            true,
            true,
            "transcribe",
            Some("transcribe")
        ),
        PttAction::CancelRelease
    );
}

#[test]
fn toggle_mode_press_and_release_pass_through() {
    assert_eq!(
        classify_ptt_event(
            Some("transcribe"),
            true,
            false,
            "transcribe",
            Some("transcribe")
        ),
        PttAction::Passthrough
    );
    assert_eq!(
        classify_ptt_event(None, false, false, "transcribe", Some("transcribe")),
        PttAction::Passthrough
    );
}

#[test]
fn press_for_different_binding_than_pending_release_passes_through() {
    assert_eq!(
        classify_ptt_event(
            Some("transcribe"),
            true,
            true,
            "transcribe_with_post_process",
            Some("transcribe")
        ),
        PttAction::Passthrough
    );
}

#[test]
fn press_matching_pending_release_cancels_without_recording_state() {
    assert_eq!(
        classify_ptt_event(Some("transcribe"), true, true, "transcribe", None),
        PttAction::CancelRelease
    );
}

// ---------------------------------------------------------------------
// Busy-pipeline input classification.
//
// Toggle-style triggers (SIGUSR2, CLI flags, pedals that signal on both
// edges) flip state on every edge. Dropping a press that arrives while
// the previous pipeline is still processing desyncs the parity: the next
// edge then starts a recording no one will stop, leaving the overlay
// waiting for input with the button long released.
// ---------------------------------------------------------------------

#[test]
fn toggle_press_during_processing_remembers_start() {
    assert_eq!(
        classify_busy_input(true, ShortcutActivation::Toggle.mode(), None),
        BusyAction::Remember
    );
}

#[test]
fn second_toggle_press_during_processing_forgets_press() {
    assert_eq!(
        classify_busy_input(
            true,
            ShortcutActivation::Toggle.mode(),
            Some(Remembered::Locked)
        ),
        BusyAction::Forget
    );
}

#[test]
fn toggle_release_during_processing_is_ignored() {
    assert_eq!(
        classify_busy_input(false, ShortcutActivation::Toggle.mode(), None),
        BusyAction::Ignore
    );
    assert_eq!(
        classify_busy_input(
            false,
            ShortcutActivation::Toggle.mode(),
            Some(Remembered::Locked)
        ),
        BusyAction::Ignore
    );
}

#[test]
fn hold_modes_classify_busy_inputs_by_pending_state() {
    let cases = [
        (true, None, BusyAction::Remember),
        (true, Some(Remembered::Held), BusyAction::Ignore),
        (true, Some(Remembered::Locked), BusyAction::Forget),
        (false, None, BusyAction::Ignore),
        (false, Some(Remembered::Held), BusyAction::Ignore),
        (false, Some(Remembered::Locked), BusyAction::Ignore),
    ];

    for mode in [
        ShortcutActivation::PushToTalk,
        ShortcutActivation::HoldOrToggle,
    ] {
        for (is_pressed, remembered, expected) in cases {
            assert_eq!(
                classify_busy_input(is_pressed, mode.mode(), remembered),
                expected
            );
        }
    }
}

/// Toggle parity across a busy window: an odd number of presses remembers
/// one start, each further press flips the remembered press off/on again.
#[test]
fn toggle_presses_alternate_remember_and_forget_while_busy() {
    let mut remembered = None;
    for expected in [
        BusyAction::Remember,
        BusyAction::Forget,
        BusyAction::Remember,
    ] {
        let action = classify_busy_input(true, ShortcutActivation::Toggle.mode(), remembered);
        assert_eq!(action, expected);
        remembered = (action == BusyAction::Remember).then_some(Remembered::Locked);
    }
    assert!(remembered.is_some());
}

// ---- helpers the sequences in `busy_sequence_tests.rs`, `service_tests.rs`
// and `modes_tests.rs` share ---------------------------------------------

const BINDING: &str = "transcribe";

/// The end with a start shortcut's combination out of the box: every
/// start shortcut has one (`end_keys::builtin`).
fn factory_end(binding_id: &str) -> Option<String> {
    Some(
        match binding_id {
            "transcribe_with_post_process" => "post_process",
            _ => "plain",
        }
        .to_string(),
    )
}

/// A hold shortcut alone, every release ending it (no threshold).
fn ptt_input(is_pressed: bool) -> InputEvent {
    key_input(
        BINDING,
        ShortcutActivation::PushToTalk,
        is_pressed,
        Duration::ZERO,
        factory_end(BINDING),
    )
}

fn toggle_input(external: bool) -> InputEvent {
    toggle_input_for(BINDING, external)
}

fn toggle_input_for(binding_id: &str, external: bool) -> InputEvent {
    if external {
        return remote_input(binding_id);
    }
    key_input(
        binding_id,
        ShortcutActivation::Toggle,
        true,
        Duration::ZERO,
        factory_end(binding_id),
    )
}

/// Start and stop one toggle recording so the machine sits in `Processing`.
fn drive_into_processing(state: &mut CoordinatorState, now: Instant) {
    let effect = state.on_input(toggle_input(true), now);
    assert!(matches!(effect, Some(Effect::Start { .. })));
    let effect = state.on_input(toggle_input(true), now + Duration::from_millis(100));
    assert!(matches!(effect, Some(Effect::Stop { .. })));
    assert_eq!(state.stage, Stage::Processing);
}

const OTHER_BINDING: &str = "transcribe_with_post_process";

// ---------------------------------------------------------------------
// DanyWhere: start and end shortcuts are apart (user, 2026-11-22). A
// start shortcut's press during a recording ends it only when an end
// shortcut has exactly its combination, and then as that end; releasing
// a held hold shortcut ends with its own values. Services and remote
// control end as the end they name (a press of their start shortcut).
// ---------------------------------------------------------------------

fn input_for(binding_id: &str, mode: ShortcutActivation, is_pressed: bool) -> InputEvent {
    key_input(
        binding_id,
        mode,
        is_pressed,
        Duration::from_millis(300),
        factory_end(binding_id),
    )
}

/// [`input_for`] where the profile has no end with the binding's
/// combination.
fn input_without_end(binding_id: &str, mode: ShortcutActivation, is_pressed: bool) -> InputEvent {
    key_input(
        binding_id,
        mode,
        is_pressed,
        Duration::from_millis(300),
        None,
    )
}

/// A stop of `expected_binding`'s recording as a press of start shortcut
/// `as_start` would end it (services, remote control).
fn assert_stop(effect: Option<Effect>, expected_binding: &str, as_start: &str) {
    assert_end(
        effect,
        expected_binding,
        EndChoice::Start(as_start.to_string()),
    );
}

/// [`assert_stop`] where no key ended it (`EndChoice::by_no_key`).
fn assert_stop_by_no_key(effect: Option<Effect>, expected_binding: &str, as_start: &str) {
    assert_end(
        effect,
        expected_binding,
        EndChoice::Start(as_start.to_string()).by_no_key(),
    );
}

fn key(id: &str) -> EndChoice {
    EndChoice::Key(id.to_string())
}

#[test]
fn the_second_press_ends_with_the_end_of_its_combination() {
    let mode = ShortcutActivation::Toggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    state.on_input(input_for(OTHER_BINDING, mode, true), t0);
    assert_end(
        state.on_input(input_for(OTHER_BINDING, mode, true), t0 + ms(500)),
        OTHER_BINDING,
        key("post_process"),
    );
}

#[test]
fn a_second_press_without_an_end_of_its_combination_does_nothing() {
    let t0 = Instant::now();
    for mode in [ShortcutActivation::Toggle, ShortcutActivation::HoldOrToggle] {
        let mut state = CoordinatorState::new();
        state.on_input(input_without_end(BINDING, mode, true), t0);
        // A tap locks the automatic mode.
        state.on_input(input_without_end(BINDING, mode, false), t0 + ms(100));
        assert!(state.on_grace_expired().is_none());
        assert!(state
            .on_input(input_without_end(BINDING, mode, true), t0 + ms(2000))
            .is_none());
        assert_eq!(
            state.stage,
            Stage::Recording(BINDING.to_string()),
            "{mode:?}"
        );
        // An end shortcut still ends it.
        assert_end(state.on_end_key("send"), BINDING, key("send"));
    }
}

#[test]
fn another_start_shortcut_ends_with_the_end_of_its_combination() {
    let mode = ShortcutActivation::Toggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    state.on_input(input_for(BINDING, mode, true), t0);
    assert_end(
        state.on_input(input_for(OTHER_BINDING, mode, true), t0 + ms(1000)),
        BINDING,
        key("post_process"),
    );
}

/// The old rule, by which another start shortcut ended a recording only
/// when its default end post-processed and the recording's didn't, is
/// gone: it is an ordinary press of that end.
#[test]
fn a_start_shortcut_without_post_processing_ends_a_post_processing_recording() {
    let mode = ShortcutActivation::Toggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    state.on_input(input_for(OTHER_BINDING, mode, true), t0);
    assert_end(
        state.on_input(input_for(BINDING, mode, true), t0 + ms(1000)),
        OTHER_BINDING,
        key("plain"),
    );
}

#[test]
fn another_start_shortcut_ends_a_held_recording_too() {
    for mode in [
        ShortcutActivation::HoldOrToggle,
        ShortcutActivation::PushToTalk,
    ] {
        let mut state = CoordinatorState::new();
        let t0 = Instant::now();
        state.on_input(input_for(BINDING, mode, true), t0);
        assert_end(
            state.on_input(input_for(OTHER_BINDING, mode, true), t0 + ms(500)),
            BINDING,
            key("post_process"),
        );
        // The held key comes up afterwards: nothing more.
        assert!(state
            .on_input(input_for(BINDING, mode, false), t0 + ms(900))
            .is_none());
        assert!(state.on_grace_expired().is_none());
        assert_eq!(state.stage, Stage::Processing, "{mode:?}");
    }
}

#[test]
fn another_start_shortcut_without_an_end_of_its_combination_is_ignored() {
    let mode = ShortcutActivation::Toggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    state.on_input(input_for(BINDING, mode, true), t0);
    assert!(state
        .on_input(input_without_end(OTHER_BINDING, mode, true), t0 + ms(1000))
        .is_none());
    assert_eq!(state.stage, Stage::Recording(BINDING.to_string()));
}

#[test]
fn releasing_a_held_start_shortcut_ends_with_its_hold_end() {
    let held = |binding: &str| EndChoice::Held(binding.to_string());
    // Automatic: held past the threshold.
    let mode = ShortcutActivation::HoldOrToggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    state.on_input(input_for(OTHER_BINDING, mode, true), t0);
    assert!(state
        .on_input(input_for(OTHER_BINDING, mode, false), t0 + ms(800))
        .is_none());
    assert_end(state.on_grace_expired(), OTHER_BINDING, held(OTHER_BINDING));
    // Hold: a release from the threshold on, also without an end of its
    // combination.
    let mode = ShortcutActivation::PushToTalk;
    let mut state = CoordinatorState::new();
    state.on_input(input_without_end(BINDING, mode, true), t0);
    assert!(state
        .on_input(input_without_end(BINDING, mode, false), t0 + ms(400))
        .is_none());
    assert_end(state.on_grace_expired(), BINDING, held(BINDING));
}

#[test]
fn remote_control_always_ends_so_its_toggles_stay_paired() {
    let t0 = Instant::now();
    let mut state = CoordinatorState::new();
    assert!(matches!(
        state.on_input(remote_input(BINDING), t0),
        Some(Effect::Start { .. })
    ));
    assert_stop(
        state.on_input(remote_input(BINDING), t0 + ms(5)),
        BINDING,
        BINDING,
    );
    // With the end it names, also where an end shortcut has the
    // combination (`start_keys::remote_toggle` names it).
    let mut state = CoordinatorState::new();
    state.on_input(remote_input(BINDING), t0);
    let mut with_end = remote_input(OTHER_BINDING);
    with_end.roles.end = Some("post_process".to_string());
    assert_stop(
        state.on_input(with_end, t0 + ms(500)),
        BINDING,
        OTHER_BINDING,
    );
}

/// External triggers fire on every edge by design (e.g. SIGUSR2 sent on
/// both key press and release). Two edges inside the debounce window must
/// both be honoured, or the parity desyncs and recording wedges on.
#[test]
fn external_edges_inside_debounce_window_are_not_dropped() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();

    let effect = state.on_input(toggle_input(true), now);
    assert!(matches!(effect, Some(Effect::Start { .. })));

    let effect = state.on_input(toggle_input(true), now + Duration::from_millis(5));
    assert!(
        matches!(effect, Some(Effect::Stop { .. })),
        "second external edge inside DEBOUNCE must stop the recording"
    );
    assert_eq!(state.stage, Stage::Processing);
}

/// Physical keyboard presses keep the debounce: a repeat inside the window
/// is still dropped and recording stays active.
#[test]
fn keyboard_press_inside_debounce_window_is_still_dropped() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();

    let effect = state.on_input(toggle_input(false), now);
    assert!(matches!(effect, Some(Effect::Start { .. })));

    let effect = state.on_input(toggle_input(false), now + Duration::from_millis(5));
    assert!(
        effect.is_none(),
        "keyboard repeat inside DEBOUNCE must be debounced"
    );
    assert_eq!(state.stage, Stage::Recording(BINDING.to_string()));
}

/// If the start effect fails to begin recording (e.g. microphone access
/// denied), the optimistic transition rolls back to idle.
#[test]
fn failed_start_rolls_back_to_idle() {
    let mut state = CoordinatorState::new();

    let effect = state.on_input(ptt_input(true), Instant::now());
    assert!(matches!(effect, Some(Effect::Start { .. })));

    state.on_start_result(BINDING, false);
    assert_eq!(state.stage, Stage::Idle);
}

// ---------------------------------------------------------------------
// Hold-or-toggle (the combined mode from #147) and the two legacy modes,
// driven through the real machine on a synthetic clock. Recording starts
// on key-down in every mode; the tests pin how each mode ends it.
// ---------------------------------------------------------------------

const HOLD_THRESHOLD: Duration = Duration::from_millis(300);

fn input(mode: ShortcutActivation, is_pressed: bool) -> InputEvent {
    key_input(
        BINDING,
        mode,
        is_pressed,
        HOLD_THRESHOLD,
        factory_end(BINDING),
    )
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

// ---------------------------------------------------------------------
// DanyWhere: end shortcuts (`end_keys`, idea 3). An end shortcut ends
// the recording with its own end, however it was started.
// ---------------------------------------------------------------------

fn assert_end(effect: Option<Effect>, expected_binding: &str, expected_end: EndChoice) {
    match effect {
        Some(Effect::Stop {
            binding_id, end, ..
        }) => {
            assert_eq!(
                binding_id, expected_binding,
                "stop must target the recording binding"
            );
            assert_eq!(end, expected_end, "wrong end");
        }
        other => panic!("expected Stop, got {other:?}"),
    }
}

#[test]
fn an_end_shortcut_ends_a_locked_recording_with_its_end() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    let mode = ShortcutActivation::HoldOrToggle;
    state.on_input(input_for(BINDING, mode, true), t0);
    state.on_input(
        input_for(BINDING, mode, false),
        t0 + Duration::from_millis(100),
    );
    assert!(
        state.on_grace_expired().is_none(),
        "a tap locks the recording"
    );
    assert_end(
        state.on_end_key("send"),
        BINDING,
        EndChoice::Key("send".to_string()),
    );
    assert_eq!(state.stage, Stage::Processing);
}

#[test]
fn an_end_shortcut_ends_a_held_recording_and_its_release_is_dropped() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    state.on_input(ptt_input(true), t0);
    assert!(state
        .on_input(ptt_input(false), t0 + Duration::from_millis(400))
        .is_none());
    assert_end(
        state.on_end_key("line"),
        BINDING,
        EndChoice::Key("line".to_string()),
    );
    assert!(state.grace_deadline().is_none());
    assert!(state.on_grace_expired().is_none());
}

#[test]
fn an_end_shortcut_does_nothing_without_a_recording() {
    let mut state = CoordinatorState::new();
    assert!(state.on_end_key("send").is_none());
    assert_eq!(state.stage, Stage::Idle);
    drive_into_processing(&mut state, Instant::now());
    assert!(state.on_end_key("send").is_none());
    assert_eq!(state.stage, Stage::Processing);
}

// ---------------------------------------------------------------------
// DanyWhere: start, hold and end shortcuts of one's own (user,
// 2026-11-26). What a press does follows from the lists its combination
// is in, resolved per press (`start_keys::Roles`): only start shortcuts
// lock, only hold shortcuts hold (and a short press discards), both
// decide by the threshold. During a recording a press ends it only as
// the end shortcut with exactly its combination.
// ---------------------------------------------------------------------

use crate::start_keys::Roles;

const START: &str = "start_key:start";
const HOLD: &str = "hold_key:hold_post";
const HOLD_DIRECT: &str = "hold_key:hold_direct";
const THRESHOLD: Duration = Duration::from_millis(300);

fn roles(start: Option<&str>, hold: Option<&str>, end: Option<&str>) -> Roles {
    Roles {
        start: start.map(str::to_string),
        hold: hold.map(str::to_string),
        end: end.map(str::to_string),
        instruction: None,
        way_out: false,
    }
}

/// A start shortcut alone.
fn only_start() -> Roles {
    roles(Some("start"), None, None)
}

/// The second factory hold shortcut alone (its id from before variant
/// b).
fn only_hold() -> Roles {
    roles(None, Some("hold_post"), None)
}

/// A key-down of `binding_id`, whose combination has `roles`.
fn press(binding_id: &str, roles: Roles) -> InputEvent {
    InputEvent {
        binding_id: binding_id.to_string(),
        hotkey_string: binding_id.to_string(),
        is_pressed: true,
        hold_threshold: THRESHOLD,
        external: None,
        received_at: Instant::now(),
        roles,
    }
}

/// A key-up of `binding_id`; roles are resolved for presses only.
fn release(binding_id: &str) -> InputEvent {
    InputEvent {
        is_pressed: false,
        ..press(binding_id, Roles::default())
    }
}

/// Remote control toggling as `binding_id`, ending with `end`.
fn remote(binding_id: &str, end: EndChoice) -> InputEvent {
    InputEvent {
        hold_threshold: Duration::ZERO,
        external: Some(end.into()),
        ..press(binding_id, Roles::default())
    }
}

fn held(id: &str) -> EndChoice {
    EndChoice::Held(id.to_string())
}

fn is_start(effect: Option<Effect>) -> bool {
    matches!(effect, Some(Effect::Start { .. }))
}

/// A recording of [`START`] tapped and locked at `t0`.
fn tapped_start(state: &mut CoordinatorState, t0: Instant) {
    assert!(is_start(state.on_input(press(START, only_start()), t0)));
    assert!(state.on_input(release(START), t0 + ms(100)).is_none());
    assert!(state.on_grace_expired().is_none());
    assert!(state.is_recording_locked());
}

#[test]
fn a_tap_of_a_start_shortcut_alone_locks_the_recording() {
    let mut state = CoordinatorState::new();
    tapped_start(&mut state, Instant::now());
    assert_eq!(state.stage, Stage::Recording(START.to_string()));
}

#[test]
fn a_start_shortcut_alone_held_long_still_locks_the_recording() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    assert!(is_start(state.on_input(press(START, only_start()), t0)));
    assert!(state.on_input(release(START), t0 + ms(800)).is_none());
    assert!(state.on_grace_expired().is_none());
    assert_eq!(state.stage, Stage::Recording(START.to_string()));
    assert!(state.is_recording_locked());
}

#[test]
fn a_hold_shortcut_alone_held_ends_with_its_own_values() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    assert!(is_start(state.on_input(press(HOLD, only_hold()), t0)));
    assert!(state.on_input(release(HOLD), t0 + ms(800)).is_none());
    assert_end(state.on_grace_expired(), HOLD, held("hold_post"));
}

#[test]
fn a_short_press_of_a_hold_shortcut_alone_discards_the_recording() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    assert!(is_start(state.on_input(press(HOLD, only_hold()), t0)));
    assert!(state.on_input(release(HOLD), t0 + ms(100)).is_none());
    assert_eq!(
        state.on_grace_expired(),
        Some(Effect::Discard {
            binding_id: HOLD.to_string()
        })
    );
    assert_eq!(state.stage, Stage::Idle);
    // The next press starts afresh.
    assert!(is_start(
        state.on_input(press(HOLD, only_hold()), t0 + ms(2000))
    ));
}

#[test]
fn a_combination_in_both_lists_locks_when_tapped_and_holds_when_held() {
    let both = || roles(Some("start"), Some("hold_direct"), None);
    let t0 = Instant::now();
    let mut tapped = CoordinatorState::new();
    assert!(is_start(tapped.on_input(press(START, both()), t0)));
    assert!(tapped.on_input(release(START), t0 + ms(100)).is_none());
    assert!(tapped.on_grace_expired().is_none());
    assert!(tapped.is_recording_locked());
    let mut held_long = CoordinatorState::new();
    assert!(is_start(held_long.on_input(press(START, both()), t0)));
    assert!(held_long.on_input(release(START), t0 + ms(800)).is_none());
    assert_end(held_long.on_grace_expired(), START, held("hold_direct"));
}

#[test]
fn a_start_shortcut_during_a_recording_ends_only_as_the_end_with_its_combination() {
    let t0 = Instant::now();
    let mut with_end = CoordinatorState::new();
    tapped_start(&mut with_end, t0);
    assert_end(
        with_end.on_input(
            press(START, roles(Some("start"), None, Some("direct_space"))),
            t0 + ms(2000),
        ),
        START,
        key("direct_space"),
    );
    let mut without = CoordinatorState::new();
    tapped_start(&mut without, t0);
    assert!(without
        .on_input(press(START, only_start()), t0 + ms(2000))
        .is_none());
    assert_eq!(without.stage, Stage::Recording(START.to_string()));
}

#[test]
fn a_hold_shortcut_during_another_keys_recording_ends_only_as_its_end() {
    let t0 = Instant::now();
    let mut state = CoordinatorState::new();
    tapped_start(&mut state, t0);
    assert!(state
        .on_input(press(HOLD, only_hold()), t0 + ms(2000))
        .is_none());
    // Its release ends nothing: it didn't start this recording.
    assert!(state.on_input(release(HOLD), t0 + ms(2900)).is_none());
    assert!(state.on_grace_expired().is_none());
    assert_eq!(state.stage, Stage::Recording(START.to_string()));
    assert_end(
        state.on_input(
            press(HOLD, roles(None, Some("hold_post"), Some("post_no_space"))),
            t0 + ms(4000),
        ),
        START,
        key("post_no_space"),
    );
}

#[test]
fn releasing_a_foreign_hold_shortcut_leaves_the_recording_to_its_own() {
    let t0 = Instant::now();
    let mut state = CoordinatorState::new();
    let direct = || roles(None, Some("hold_direct"), None);
    assert!(is_start(state.on_input(press(HOLD_DIRECT, direct()), t0)));
    assert!(state
        .on_input(press(HOLD, only_hold()), t0 + ms(300))
        .is_none());
    assert!(state.on_input(release(HOLD), t0 + ms(600)).is_none());
    assert!(state.on_grace_expired().is_none());
    assert_eq!(state.stage, Stage::Recording(HOLD_DIRECT.to_string()));
    assert!(state
        .on_input(release(HOLD_DIRECT), t0 + ms(1200))
        .is_none());
    assert_end(state.on_grace_expired(), HOLD_DIRECT, held("hold_direct"));
}

#[test]
fn remote_control_toggles_in_pairs_with_the_end_it_names() {
    let t0 = Instant::now();
    let start = EndChoice::Start("start".to_string());
    let mut plain = CoordinatorState::new();
    assert!(is_start(plain.on_input(remote(START, start.clone()), t0)));
    assert!(plain.is_recording_locked());
    assert_end(
        plain.on_input(remote(START, start.clone()), t0 + ms(5)),
        START,
        start,
    );
    let mut post = CoordinatorState::new();
    assert!(is_start(post.on_input(remote(HOLD, held("hold_post")), t0)));
    assert!(post.is_recording_locked(), "a remote hold toggles, locked");
    assert_end(
        post.on_input(remote(HOLD, held("hold_post")), t0 + ms(5)),
        HOLD,
        held("hold_post"),
    );
}

/// A recording of [`START`] ended by an end shortcut, so the machine
/// sits in `Processing`.
fn processing(state: &mut CoordinatorState, t0: Instant) {
    tapped_start(state, t0);
    assert!(state.on_end_key("send").is_some());
    assert_eq!(state.stage, Stage::Processing);
}

#[test]
fn a_hold_shortcuts_press_while_processing_is_forgotten_when_released_before_the_drain() {
    let t0 = Instant::now();
    for released_after in [ms(100), ms(800)] {
        let mut state = CoordinatorState::new();
        processing(&mut state, t0);
        assert!(state
            .on_input(press(HOLD, only_hold()), t0 + ms(1000))
            .is_none());
        assert!(state
            .on_input(release(HOLD), t0 + ms(1000) + released_after)
            .is_none());
        assert!(state.on_grace_expired().is_none());
        assert!(
            state.on_processing_finished().is_none(),
            "released after {released_after:?}"
        );
        assert_eq!(state.stage, Stage::Idle);
    }
}

#[test]
fn a_start_shortcuts_press_while_processing_starts_locked_once_it_drained() {
    let t0 = Instant::now();
    let mut state = CoordinatorState::new();
    processing(&mut state, t0);
    assert!(state
        .on_input(press(START, only_start()), t0 + ms(1000))
        .is_none());
    assert!(state.on_input(release(START), t0 + ms(1800)).is_none());
    assert!(state.on_grace_expired().is_none());
    assert!(is_start(state.on_processing_finished()));
    assert!(state.is_recording_locked());
}

#[test]
fn a_hold_shortcut_still_held_at_the_drain_ends_with_its_values() {
    let t0 = Instant::now();
    let mut state = CoordinatorState::new();
    processing(&mut state, t0);
    assert!(state
        .on_input(press(HOLD, only_hold()), t0 + ms(1000))
        .is_none());
    assert!(is_start(state.on_processing_finished()));
    // 500 ms since the real key-down: a hold.
    assert!(state.on_input(release(HOLD), t0 + ms(1500)).is_none());
    assert_end(state.on_grace_expired(), HOLD, held("hold_post"));
}

#[test]
fn a_press_whose_combination_is_in_no_list_any_more_does_nothing() {
    let mut state = CoordinatorState::new();
    assert!(state
        .on_input(press(START, Roles::default()), Instant::now())
        .is_none());
    assert_eq!(state.stage, Stage::Idle);
}

/// A second cancel of a dictation already cancelled while it is worked on
/// ends nothing the person still sees: no sound, as before, when the first
/// cancel had set the tray idle.
#[test]
fn a_second_cancel_while_worked_on_ends_no_running_dictation() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    let press = key_input(
        BINDING,
        ShortcutActivation::Toggle,
        true,
        Duration::ZERO,
        Some("send".into()),
    );
    assert!(state.on_input(press, t0).is_some());
    assert!(state.on_end_key("send").is_some());
    let Effect::Cancel(first) = state.on_cancel() else {
        panic!("a cancel");
    };
    assert!(first.ends_a_running_dictation());
    let Effect::Cancel(second) = state.on_cancel() else {
        panic!("a cancel");
    };
    assert!(!second.ends_a_running_dictation());
    assert!(second.processing);
}

#[path = "key_lock_tests.rs"]
mod key_lock;

#[path = "modes_tests.rs"]
mod modes;

#[path = "instruction_tests.rs"]
mod instruction;

#[path = "practice_tests.rs"]
mod practice;

#[path = "short_hold_tests.rs"]
mod short_hold;

#[path = "workflow_today_tests.rs"]
mod today;

#[path = "workflow_runner_tests.rs"]
mod runner;

#[path = "workflow_tests.rs"]
mod workflow;

#[path = "workflow_proof_tests.rs"]
mod workflow_proof;

#[path = "workflow_moved_tests.rs"]
mod workflow_moved;

#[path = "workflow_sha256.rs"]
mod sha;

#[path = "workflow_taken_down_tests.rs"]
mod workflow_taken_down;

#[path = "workflow_desk_tests.rs"]
mod workflow_desk;
#[path = "workflow_states_tests.rs"]
mod workflow_states;
#[path = "workflow_waiting_tests.rs"]
mod workflow_waiting;

#[path = "by_rules/tests.rs"]
mod beside_the_rules;

#[path = "by_state_tests.rs"]
mod by_state;

#[path = "by_rules/late_tests.rs"]
mod late;

#[path = "by_rules/start_time_tests.rs"]
mod start_time;

#[path = "workflow_built_up_tests.rs"]
mod workflow_built_up;

#[path = "workflow_page_tests.rs"]
mod workflow_page;

#[path = "workflow_action_added_tests.rs"]
mod workflow_action_added;

#[path = "workflow_key_of_box_tests.rs"]
mod workflow_key_of_box;

#[path = "workflow_pressed_key_tests.rs"]
mod workflow_pressed_key;

#[path = "workflow_unsendable_key_tests.rs"]
mod workflow_unsendable_key;

#[path = "workflow_several_keys_tests.rs"]
mod workflow_several_keys;

#[path = "workflow_by_way_tests.rs"]
mod workflow_by_way;

#[path = "workflow_dead_end_tests.rs"]
mod workflow_dead_end;

#[path = "workflow_events_tests.rs"]
mod workflow_events;

#[path = "workflow_decide_tests.rs"]
mod workflow_decide;

#[path = "main_key_tests.rs"]
mod main_key;

#[path = "busy_keys_tests.rs"]
mod busy_keys;

#[path = "busy_sequence_tests.rs"]
mod busy_sequence;

#[path = "service_tests.rs"]
mod service;

/// The coordinator's real thread, once with each of the two runs deciding.
#[path = "coordinator_decides_tests.rs"]
mod coordinator_decides;
#[path = "rules_decide_tests.rs"]
mod rules_decide;

#[path = "side_by_side.rs"]
mod side_by_side;
