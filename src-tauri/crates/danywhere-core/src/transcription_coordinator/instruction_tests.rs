//! DanyWhere: the spoken instruction through the real machine. In a file
//! of its own: `tests.rs` is long enough.

use super::*;

// ---------------------------------------------------------------------
// DanyWhere: the spoken instruction (variant b, user, 2026-11-26). An
// instruction key pressed during a recording switches it to the stage
// "Recording: instruction"; tapped it locks and an end shortcut sends
// it, held its release sends it with its own values. A second press
// does nothing, Escape drops everything, remote control ends it.
// ---------------------------------------------------------------------

const TAB: &str = "tab";

fn instruction(instruction_id: &str) -> EndChoice {
    EndChoice::Instruction(instruction_id.to_string())
}

/// The instruction key's edge at `at`.
fn instruction_key(state: &mut CoordinatorState, is_pressed: bool, at: Instant) -> Option<Effect> {
    state.on_instruction_key(TAB, TAB, is_pressed, at, THRESHOLD)
}

fn is_begin_instruction(effect: Option<Effect>, binding: &str) -> bool {
    matches!(
        effect,
        Some(Effect::BeginInstruction { binding_id, instruction_id, .. })
            if binding_id == binding && instruction_id == TAB
    )
}

/// A tapped recording of [`START`] that went on to the instruction at
/// `t0 + 1 s`, the cut made.
fn instructing(state: &mut CoordinatorState, t0: Instant) {
    tapped_start(state, t0);
    assert!(is_begin_instruction(
        instruction_key(state, true, t0 + ms(1000)),
        START
    ));
    state.on_instruction_result(true);
    assert_eq!(state.stage, Stage::Instruction(START.to_string()));
}

#[test]
fn an_instruction_key_during_a_recording_goes_on_to_the_instruction() {
    let mut state = CoordinatorState::new();
    instructing(&mut state, Instant::now());
    assert!(
        state.is_recording_locked(),
        "the tapped recording stays locked"
    );
}

#[test]
fn an_instruction_key_does_nothing_without_a_recording() {
    let t0 = Instant::now();
    let mut idle = CoordinatorState::new();
    assert!(instruction_key(&mut idle, true, t0).is_none());
    assert!(instruction_key(&mut idle, false, t0 + ms(800)).is_none());
    assert_eq!(idle.stage, Stage::Idle);
    let mut busy = CoordinatorState::new();
    processing(&mut busy, t0);
    assert!(instruction_key(&mut busy, true, t0 + ms(2000)).is_none());
    assert!(instruction_key(&mut busy, false, t0 + ms(2800)).is_none());
    assert_eq!(busy.stage, Stage::Processing);
}

#[test]
fn a_second_press_during_the_instruction_does_nothing() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    instructing(&mut state, t0);
    assert!(instruction_key(&mut state, true, t0 + ms(1050)).is_none());
    assert_eq!(state.stage, Stage::Instruction(START.to_string()));
}

#[test]
fn a_tapped_instruction_key_locks_and_an_end_shortcut_sends() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    instructing(&mut state, t0);
    assert!(instruction_key(&mut state, false, t0 + ms(1100)).is_none());
    assert_eq!(state.stage, Stage::Instruction(START.to_string()));
    // Pressed and released again much later: still locked.
    assert!(instruction_key(&mut state, true, t0 + ms(3000)).is_none());
    assert!(instruction_key(&mut state, false, t0 + ms(4000)).is_none());
    assert_end(state.on_end_key("send"), START, key("send"));
    assert_eq!(state.stage, Stage::Processing);
}

#[test]
fn releasing_a_held_instruction_key_sends_with_its_own_values() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    instructing(&mut state, t0);
    assert_end(
        instruction_key(&mut state, false, t0 + ms(1000) + THRESHOLD),
        START,
        instruction(TAB),
    );
    assert_eq!(state.stage, Stage::Processing);
}

#[test]
fn a_start_or_hold_key_during_the_instruction_ends_only_as_the_end_of_its_combination() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    instructing(&mut state, t0);
    assert!(state
        .on_input(press(HOLD, only_hold()), t0 + ms(2000))
        .is_none());
    assert_eq!(state.stage, Stage::Instruction(START.to_string()));
    assert_end(
        state.on_input(
            press(START, roles(Some("start"), None, Some("space"))),
            t0 + ms(3000),
        ),
        START,
        key("space"),
    );
}

#[test]
fn releasing_the_hold_key_that_holds_the_recording_sends_as_its_end() {
    // The instruction key was tapped (locked, up again): the release of
    // the key that holds the recording sends it as that key's end.
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    assert!(is_start(state.on_input(press(HOLD, only_hold()), t0)));
    assert!(is_begin_instruction(
        instruction_key(&mut state, true, t0 + ms(500)),
        HOLD
    ));
    state.on_instruction_result(true);
    assert!(instruction_key(&mut state, false, t0 + ms(600)).is_none());
    assert!(state.on_input(release(HOLD), t0 + ms(900)).is_none());
    assert_end(state.on_grace_expired(), HOLD, held("hold_post"));
    assert_eq!(state.stage, Stage::Processing);
    // The instruction key afterwards belongs to nothing.
    assert!(instruction_key(&mut state, true, t0 + ms(1500)).is_none());
    assert!(instruction_key(&mut state, false, t0 + ms(2500)).is_none());
}

// DanyWhere: while an instruction key is down, the end is its own
// (review finding 3, 2026-11-26): the release of the start or hold
// shortcut that holds the recording does nothing then; the instruction
// key's release decides, held from the threshold on it sends with its
// values, tapped it locks and an end shortcut sends.

/// A recording held with [`HOLD`] alone since `t0`, gone on to the
/// instruction with ⇥ pressed at `t0 + 500 ms`, the cut made.
fn holding_and_instructing(state: &mut CoordinatorState, t0: Instant) {
    assert!(is_start(state.on_input(press(HOLD, only_hold()), t0)));
    assert!(is_begin_instruction(
        instruction_key(state, true, t0 + ms(500)),
        HOLD
    ));
    state.on_instruction_result(true);
}

#[test]
fn the_hold_keys_release_while_the_instruction_key_is_down_does_nothing() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    holding_and_instructing(&mut state, t0);
    assert!(state.on_input(release(HOLD), t0 + ms(900)).is_none());
    assert!(state.on_grace_expired().is_none(), "the end is ⇥'s");
    assert_eq!(state.stage, Stage::Instruction(HOLD.to_string()));
    // ⇥ held long: its release sends with its own values.
    assert_end(
        instruction_key(&mut state, false, t0 + ms(1500)),
        HOLD,
        instruction(TAB),
    );
    assert_eq!(state.stage, Stage::Processing);
}

#[test]
fn the_hold_keys_modifiers_up_while_the_instruction_key_is_held_send_with_its_values() {
    // ⌃⌥D held, ⇥ held with it (registered as ⇥ with the hold key's
    // modifiers, `instruction_keys::bindings_while_holding`): handy-keys
    // reports that binding released as soon as the modifiers go up, just
    // before or after the hold key's release; ⇥, still down, then
    // repeats as its own binding and comes up later.
    let t0 = Instant::now();
    let mut instruction_first = CoordinatorState::new();
    holding_and_instructing(&mut instruction_first, t0);
    assert_end(
        instruction_key(&mut instruction_first, false, t0 + ms(1500)),
        HOLD,
        instruction(TAB),
    );
    assert!(instruction_first
        .on_input(release(HOLD), t0 + ms(1500))
        .is_none());
    assert!(instruction_first.on_grace_expired().is_none());
    assert!(instruction_key(&mut instruction_first, true, t0 + ms(1600)).is_none());
    assert!(instruction_key(&mut instruction_first, false, t0 + ms(1700)).is_none());
    assert_eq!(instruction_first.stage, Stage::Processing);

    let mut hold_first = CoordinatorState::new();
    holding_and_instructing(&mut hold_first, t0);
    assert!(hold_first.on_input(release(HOLD), t0 + ms(1500)).is_none());
    assert_end(
        instruction_key(&mut hold_first, false, t0 + ms(1500)),
        HOLD,
        instruction(TAB),
    );
    assert!(hold_first.on_grace_expired().is_none());
    assert_eq!(hold_first.stage, Stage::Processing);
}

#[test]
fn a_tap_of_the_instruction_key_after_the_hold_keys_release_locks_and_an_end_key_sends() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    assert!(is_start(state.on_input(press(HOLD, only_hold()), t0)));
    assert!(is_begin_instruction(
        instruction_key(&mut state, true, t0 + ms(700)),
        HOLD
    ));
    state.on_instruction_result(true);
    assert!(state.on_input(release(HOLD), t0 + ms(800)).is_none());
    assert!(state.on_grace_expired().is_none(), "the end is ⇥'s");
    // ⇥ up after 200 ms, below the threshold: the instruction locks.
    assert!(instruction_key(&mut state, false, t0 + ms(900)).is_none());
    assert_eq!(state.stage, Stage::Instruction(HOLD.to_string()));
    assert_end(state.on_end_key("send"), HOLD, key("send"));
    assert_eq!(state.stage, Stage::Processing);
}

#[test]
fn after_the_hold_keys_release_its_next_press_is_the_end_of_its_combination() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    holding_and_instructing(&mut state, t0);
    assert!(state.on_input(release(HOLD), t0 + ms(600)).is_none());
    assert!(state.on_grace_expired().is_none());
    // ⇥ tapped: up 200 ms after its press.
    assert!(instruction_key(&mut state, false, t0 + ms(700)).is_none());
    // ⌃⇧Space again, not held any more: the end with its combination.
    assert_end(
        state.on_input(
            press(HOLD, roles(None, Some("hold_post"), Some("no_space"))),
            t0 + ms(2000),
        ),
        HOLD,
        key("no_space"),
    );
}

#[test]
fn a_hold_keys_release_in_its_grace_window_still_leaves_the_end_to_the_instruction_key() {
    // ⌃⇧Space up while ⇥ is down, ⇥ tapped up within the grace window:
    // the release came while ⇥ was down, so the end stays ⇥'s.
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    assert!(is_start(state.on_input(press(HOLD, only_hold()), t0)));
    assert!(is_begin_instruction(
        instruction_key(&mut state, true, t0 + ms(800)),
        HOLD
    ));
    state.on_instruction_result(true);
    assert!(state.on_input(release(HOLD), t0 + ms(900)).is_none());
    assert!(instruction_key(&mut state, false, t0 + ms(920)).is_none());
    assert!(state.on_grace_expired().is_none());
    assert_eq!(state.stage, Stage::Instruction(HOLD.to_string()));
    assert_end(state.on_end_key("send"), HOLD, key("send"));
}

#[test]
fn a_long_held_start_and_hold_key_leaves_the_end_to_the_instruction_key_too() {
    let t0 = Instant::now();
    let both = || roles(Some("start"), Some("hold_post"), None);
    // ⇥ held long after ⌃Space's release: sent with ⇥'s values.
    let mut long = CoordinatorState::new();
    assert!(is_start(long.on_input(press(START, both()), t0)));
    assert!(is_begin_instruction(
        instruction_key(&mut long, true, t0 + ms(1000)),
        START
    ));
    long.on_instruction_result(true);
    assert!(long.on_input(release(START), t0 + ms(1200)).is_none());
    assert!(long.on_grace_expired().is_none(), "the end is ⇥'s");
    assert_eq!(long.stage, Stage::Instruction(START.to_string()));
    assert_end(
        instruction_key(&mut long, false, t0 + ms(2000)),
        START,
        instruction(TAB),
    );
    // ⇥ tapped after ⌃Space's release: locked, an end shortcut sends.
    let mut tapped = CoordinatorState::new();
    assert!(is_start(tapped.on_input(press(START, both()), t0)));
    assert!(is_begin_instruction(
        instruction_key(&mut tapped, true, t0 + ms(1000)),
        START
    ));
    tapped.on_instruction_result(true);
    assert!(tapped.on_input(release(START), t0 + ms(1100)).is_none());
    assert!(tapped.on_grace_expired().is_none(), "the end is ⇥'s");
    assert!(instruction_key(&mut tapped, false, t0 + ms(1200)).is_none());
    assert_eq!(tapped.stage, Stage::Instruction(START.to_string()));
    assert_end(tapped.on_end_key("send"), START, key("send"));
}

#[test]
fn a_short_release_of_the_starting_key_during_the_instruction_follows_its_rule() {
    // The instruction key was tapped before (locked, up again).
    let t0 = Instant::now();
    // Start and hold shortcut: a short press locks, the instruction goes on.
    let mut auto = CoordinatorState::new();
    let both = roles(Some("start"), Some("hold_post"), None);
    assert!(is_start(auto.on_input(press(START, both), t0)));
    assert!(is_begin_instruction(
        instruction_key(&mut auto, true, t0 + ms(50)),
        START
    ));
    auto.on_instruction_result(true);
    assert!(instruction_key(&mut auto, false, t0 + ms(80)).is_none());
    assert!(auto.on_input(release(START), t0 + ms(100)).is_none());
    assert!(auto.on_grace_expired().is_none());
    assert_eq!(auto.stage, Stage::Instruction(START.to_string()));
    assert!(auto.is_recording_locked());
    // A hold shortcut alone: a short press discards everything.
    let mut hold = CoordinatorState::new();
    assert!(is_start(hold.on_input(press(HOLD, only_hold()), t0)));
    assert!(is_begin_instruction(
        instruction_key(&mut hold, true, t0 + ms(50)),
        HOLD
    ));
    hold.on_instruction_result(true);
    assert!(instruction_key(&mut hold, false, t0 + ms(80)).is_none());
    assert!(hold.on_input(release(HOLD), t0 + ms(100)).is_none());
    assert_eq!(
        hold.on_grace_expired(),
        Some(Effect::Discard {
            binding_id: HOLD.to_string()
        })
    );
    assert_eq!(hold.stage, Stage::Idle);
    assert!(instruction_key(&mut hold, false, t0 + ms(900)).is_none());
}

#[test]
fn escape_drops_the_text_and_the_instruction() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    instructing(&mut state, t0);
    state.on_cancel();
    assert_eq!(state.stage, Stage::Idle);
    assert!(!state.is_recording_locked());
    assert!(instruction_key(&mut state, false, t0 + ms(2000)).is_none());
    assert!(state.on_end_key("send").is_none());
}

#[test]
fn remote_control_and_the_services_end_the_instruction() {
    let t0 = Instant::now();
    let start = EndChoice::Start("start".to_string());
    let mut remote_state = CoordinatorState::new();
    instructing(&mut remote_state, t0);
    assert_end(
        remote_state.on_input(remote(START, start.clone()), t0 + ms(2000)),
        START,
        start,
    );
    let mut service = CoordinatorState::new();
    instructing(&mut service, t0);
    assert_stop_by_no_key(service.on_finish_as(None), START, "start");
}

#[test]
fn a_cut_that_was_not_made_leaves_the_recording_as_it_was() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    tapped_start(&mut state, t0);
    assert!(is_begin_instruction(
        instruction_key(&mut state, true, t0 + ms(1000)),
        START
    ));
    state.on_instruction_result(false);
    assert_eq!(state.stage, Stage::Recording(START.to_string()));
    assert!(instruction_key(&mut state, false, t0 + ms(2000)).is_none());
    assert_end(state.on_end_key("send"), START, key("send"));
}

#[test]
fn an_instruction_key_on_a_start_shortcuts_combination_goes_on_to_the_instruction() {
    // ⇧⌃Space is a hold shortcut and the instruction key: idle it holds,
    // during the recording of ⌃Space it instructs.
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    tapped_start(&mut state, t0);
    let instructs = Roles {
        instruction: Some(TAB.to_string()),
        ..only_hold()
    };
    assert!(is_begin_instruction(
        state.on_input(press(HOLD, instructs.clone()), t0 + ms(1000)),
        START
    ));
    state.on_instruction_result(true);
    assert_eq!(state.stage, Stage::Instruction(START.to_string()));
    // Its own release, held, sends with the instruction key's values
    // once the release's grace window passed without a repeat's press.
    assert!(state
        .on_input(release(HOLD), t0 + ms(1000) + THRESHOLD)
        .is_none());
    assert_end(state.on_grace_expired(), START, instruction(TAB));
    // Idle, the same combination starts a recording as before.
    let mut idle = CoordinatorState::new();
    assert!(is_start(idle.on_input(press(HOLD, instructs), t0)));
    assert_eq!(idle.stage, Stage::Recording(HOLD.to_string()));
}

// DanyWhere: Linux (user, 2026-11-28; sidecar note
// `2026-11-28_1405_auftrag-anweisungstaste-linux`) reaches the spoken
// instruction only through a start or hold shortcut with the instruction
// key's combination, out of the box Ctrl+Alt+Shift+Space. X11 repeats a
// held key as release/press pairs (#1539), so that key's release waits
// out the grace window too: a repeat's press within it takes it back.

/// Roles of [`HOLD`] as the instruction key's combination.
fn hold_instructs() -> Roles {
    Roles {
        instruction: Some(TAB.to_string()),
        ..only_hold()
    }
}

#[test]
fn an_instruction_through_a_hold_key_outlasts_x11_auto_repeat() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    tapped_start(&mut state, t0);
    assert!(is_begin_instruction(
        state.on_input(press(HOLD, hold_instructs()), t0 + ms(1000)),
        START
    ));
    state.on_instruction_result(true);
    // X11 repeats from 660 ms on, every 40 ms: each release is followed
    // by a press 2 ms later.
    for n in 0..5 {
        let at = t0 + ms(1660 + 40 * n);
        assert!(
            state.on_input(release(HOLD), at).is_none(),
            "a repeat's release ({n}) sends nothing"
        );
        assert!(state
            .on_input(press(HOLD, hold_instructs()), at + ms(2))
            .is_none());
        assert!(state.on_grace_expired().is_none());
        assert_eq!(state.stage, Stage::Instruction(START.to_string()));
    }
    // The real release, long after: sent with the instruction key's
    // values.
    assert!(state.on_input(release(HOLD), t0 + ms(4000)).is_none());
    assert_end(state.on_grace_expired(), START, instruction(TAB));
    assert_eq!(state.stage, Stage::Processing);
}

#[test]
fn a_tapped_hold_key_as_instruction_key_locks_after_its_grace_window() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    tapped_start(&mut state, t0);
    assert!(is_begin_instruction(
        state.on_input(press(HOLD, hold_instructs()), t0 + ms(1000)),
        START
    ));
    state.on_instruction_result(true);
    assert!(state.on_input(release(HOLD), t0 + ms(1100)).is_none());
    assert!(state.on_grace_expired().is_none());
    assert_eq!(state.stage, Stage::Instruction(START.to_string()));
    // The start shortcut again, the end with its combination: sent.
    assert_end(
        state.on_input(
            press(START, roles(Some("start"), None, Some("plain"))),
            t0 + ms(3000),
        ),
        START,
        key("plain"),
    );
}

#[test]
fn the_hold_keys_release_waiting_out_its_grace_and_the_recordings_own_both_resolve() {
    // ⌃Space held (both lists), ⌃⇧Space pressed for the instruction, both
    // let go within the same grace window: the instruction key's release
    // decides, held long it sends with its values.
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    let both = || roles(Some("start"), Some("hold_post"), None);
    assert!(is_start(state.on_input(press(START, both()), t0)));
    assert!(is_begin_instruction(
        state.on_input(press(HOLD, hold_instructs()), t0 + ms(1000)),
        START
    ));
    state.on_instruction_result(true);
    assert!(state.on_input(release(HOLD), t0 + ms(2000)).is_none());
    assert!(state.on_input(release(START), t0 + ms(2010)).is_none());
    assert_end(state.on_grace_expired(), START, instruction(TAB));
    assert!(state.on_grace_expired().is_none());
    assert_eq!(state.stage, Stage::Processing);
}

#[test]
fn a_held_instruction_key_let_go_after_the_profile_changed_sends() {
    // A239, 4: the key counts, not its id. The instruction key cut the
    // recording as `tab`; the application in front changed, and the same
    // key is `tab_there` in the profile that applies now, so its release
    // comes under that id. Held past the threshold, it sends, with the
    // end of the key that cut (`end_keys::followed` takes it on into the
    // profile switched to at the end).
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    instructing(&mut state, t0);
    assert_end(
        state.on_instruction_key(
            "tab_there",
            TAB,
            false,
            t0 + ms(1000) + THRESHOLD,
            THRESHOLD,
        ),
        START,
        instruction(TAB),
    );
    assert_eq!(state.stage, Stage::Processing);
}

#[test]
fn another_instruction_key_let_go_during_the_instruction_does_nothing() {
    // Pressed during the instruction, a second instruction key means
    // nothing, and so does its release: only the key that cut sends.
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    instructing(&mut state, t0);
    assert!(state
        .on_instruction_key("other", "f19", true, t0 + ms(1100), THRESHOLD)
        .is_none());
    assert!(state
        .on_instruction_key(
            "other",
            "f19",
            false,
            t0 + ms(1000) + THRESHOLD * 2,
            THRESHOLD
        )
        .is_none());
    assert_eq!(state.stage, Stage::Instruction(START.to_string()));
    assert_end(
        instruction_key(&mut state, false, t0 + ms(1000) + THRESHOLD * 3),
        START,
        instruction(TAB),
    );
}

#[test]
fn two_held_instruction_keys_are_told_apart_by_their_key_when_the_profile_changes() {
    // A239, 4: the key counts, not its id. `tab` cut the recording and
    // F19, another instruction key, went down beside it; the application
    // in front changes the profile, where F19 is `other_there` and Tab is
    // `tab_there`. F19's release means nothing, Tab's sends.
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    instructing(&mut state, t0);
    assert!(state
        .on_instruction_key("other", "f19", true, t0 + ms(1100), THRESHOLD)
        .is_none());
    assert!(state
        .on_instruction_key(
            "other_there",
            "f19",
            false,
            t0 + ms(1000) + THRESHOLD * 2,
            THRESHOLD
        )
        .is_none());
    assert_eq!(state.stage, Stage::Instruction(START.to_string()));
    assert_end(
        state.on_instruction_key(
            "tab_there",
            TAB,
            false,
            t0 + ms(1000) + THRESHOLD * 3,
            THRESHOLD,
        ),
        START,
        instruction(TAB),
    );
}

#[test]
fn a_release_of_a_key_never_seen_going_down_means_nothing_during_the_instruction() {
    // A key-up whose press the coordinator never saw (one let go of twice,
    // or a key the profile switched to has as an instruction key) is not
    // the key that cut, whatever its id.
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    instructing(&mut state, t0);
    assert!(state
        .on_instruction_key("stray", "f18", false, t0 + ms(1000) + THRESHOLD, THRESHOLD)
        .is_none());
    assert!(state
        .on_instruction_key("other", "f19", true, t0 + ms(1100), THRESHOLD)
        .is_none());
    for _ in 0..2 {
        assert!(state
            .on_instruction_key(
                "other",
                "f19",
                false,
                t0 + ms(1000) + THRESHOLD * 2,
                THRESHOLD
            )
            .is_none());
    }
    assert_eq!(state.stage, Stage::Instruction(START.to_string()));
    assert_end(
        instruction_key(&mut state, false, t0 + ms(1000) + THRESHOLD * 3),
        START,
        instruction(TAB),
    );
}

#[test]
fn a_held_instruction_key_the_profile_switched_to_writes_with_its_side_sends() {
    // A239, 4: the key counts. ⌃Tab cut the recording; the application in
    // front changes the profile, whose layer wrote the same key with its
    // side (`key_sides::migrate_on` settles each layer by itself). The
    // release comes as `control_left+tab` under another id, and it is the
    // key that cut, as `end_keys::followed` takes it: the instruction
    // sends, it never hangs.
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    tapped_start(&mut state, t0);
    assert!(is_begin_instruction(
        state.on_instruction_key(TAB, "ctrl+tab", true, t0 + ms(1000), THRESHOLD),
        START
    ));
    state.on_instruction_result(true);
    // The other side of Ctrl is another key, and its release means nothing.
    assert!(state
        .on_instruction_key(
            "right_there",
            "control_right+f19",
            false,
            t0 + ms(1000) + THRESHOLD,
            THRESHOLD
        )
        .is_none());
    assert_eq!(state.stage, Stage::Instruction(START.to_string()));
    assert_end(
        state.on_instruction_key(
            "tab_there",
            "control_left+tab",
            false,
            t0 + ms(1000) + THRESHOLD * 2,
            THRESHOLD,
        ),
        START,
        instruction(TAB),
    );
}
