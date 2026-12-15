//! DanyWhere: the coordinator as the one place that knows the state of a
//! dictation. Each test shows where another place disagreed with it.

use super::*;

/// The clean-ups a cancel ran, with the drops of a recording it didn't
/// see (`Did::Discard`, which the app runs as a cancel of its own).
fn clean_ups(run: &Running, did: &[Did]) -> usize {
    run.cleanups().len()
        + did
            .iter()
            .filter(|did| matches!(did, Did::Discard(_)))
            .count()
}

/// Disagreement 1: a cancel asked the recorder whether a recording ran,
/// on its caller's thread, while the coordinator was still starting one.
/// The recorder said no, the cancel cleaned up, and the coordinator then
/// dropped the recording that began after all, cleaning up a second time:
/// the cancel sound, then possibly the start sound of a recording that
/// shows again until the second clean-up hides it.
#[test]
fn a_cancel_while_the_microphone_opens_cleans_up_once() {
    let run = running_gated(&[(TRANSCRIBE, "send")]);
    run.toggle_press();
    assert_eq!(run.next(1), vec![Did::Start(TRANSCRIBE.into())]);
    run.cancel();
    run.open_microphone();
    let did = run.next(3);
    assert_eq!(clean_ups(&run, &did), 1, "{did:?}");
}

/// Whether the dictation's own shortcuts are registered after `phases`,
/// registered and unregistered as the app does from each change.
fn shortcuts_registered(phases: &[DictationPhase]) -> bool {
    let mut registered = false;
    let mut from = DictationPhase::Idle;
    for &to in phases {
        if let Some(shown) = PhaseChange::between(from, to).recording_shown {
            registered = shown;
        }
        from = to;
    }
    registered
}

/// Every way a dictation ends leaves the coordinator idle, told so last,
/// and its shortcuts gone; the next press starts afresh.
#[test]
fn after_every_end_the_dictation_is_idle_and_its_shortcuts_are_gone() {
    type End = fn(&Running);
    let stop_and_finish: End = |run| {
        run.toggle_press();
        run.next(4);
        run.coordinator.finish_with_end_key("send");
        run.next(3);
        run.flow_finished();
    };
    let ends: [(&str, End); 9] = [
        ("stopped and delivered", stop_and_finish),
        ("cancelled while recording", |run| {
            run.toggle_press();
            run.next(4);
            run.cancel();
        }),
        ("cancelled while worked on", |run| {
            run.toggle_press();
            run.next(4);
            run.coordinator.finish_with_end_key("send");
            run.next(3);
            run.cancel();
            run.next(1);
            run.flow_finished();
        }),
        ("a hold shortcut's short press", |run| {
            let long = Duration::from_secs(5);
            run.key(ShortcutActivation::PushToTalk, true, long);
            run.key(ShortcutActivation::PushToTalk, false, long);
            run.next(4);
        }),
        ("a tap-through press tapped", |run| {
            *run.mode
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                ShortcutActivation::PushToTalk;
            run.coordinator
                .send_tap_through(TRANSCRIBE, "ctrl+space", TapThroughPhase::Pressed);
            run.next(1);
            run.coordinator
                .send_tap_through(TRANSCRIBE, "ctrl+space", TapThroughPhase::Tapped);
            run.next(1);
        }),
        ("remote control's two toggles", |run| {
            let end = EndChoice::Start(TRANSCRIBE.into());
            run.coordinator
                .send_external_input(TRANSCRIBE, "SIGUSR2", end.clone());
            run.next(4);
            run.coordinator
                .send_external_input(TRANSCRIBE, "SIGUSR2", end);
            run.next(3);
            run.flow_finished();
        }),
        ("the service ends it", |run| {
            run.toggle_press();
            run.next(4);
            run.coordinator.finish_recording();
            run.next(3);
            run.flow_finished();
        }),
        ("a cancel while the microphone opens", |run| {
            run.toggle_press();
            run.next(1);
            run.cancel();
            run.open_microphone();
            run.next(3);
        }),
        ("a stop that panics", |run| {
            run.toggle_press();
            run.next(4);
            run.coordinator.finish_with_end_key("send");
            run.next(3);
        }),
    ];
    for (name, end) in ends {
        let run = match name {
            "a cancel while the microphone opens" => running_gated(&[(TRANSCRIBE, "send")]),
            "a stop that panics" => running_panicking(0, 1),
            _ => running(&[(TRANSCRIBE, "send")], &[]),
        };
        end(&run);
        // Whatever is left to do.
        run.next(0);
        assert_eq!(run.coordinator.phase(), DictationPhase::Idle, "{name}");
        let phases = run.phases();
        assert_eq!(
            phases.last(),
            Some(&DictationPhase::Idle),
            "{name}: {phases:?}"
        );
        assert!(!shortcuts_registered(&phases), "{name}: {phases:?}");
        run.open_microphone();
        std::thread::sleep(AFTER_DEBOUNCE);
        run.toggle_press();
        assert_eq!(run.next(4), locked_start(), "{name}: the next press starts");
    }
}

/// A start that fails never leaves idle: nothing is published, nothing
/// registered.
#[test]
fn a_start_that_fails_publishes_nothing() {
    let run = running(&[(TRANSCRIBE, "send")], &[false]);
    run.toggle_press();
    assert_eq!(run.next(1), vec![Did::Start(TRANSCRIBE.into())]);
    assert_eq!(run.coordinator.phase(), DictationPhase::Idle);
    assert_eq!(run.phases(), vec![]);
}

/// Each change is published once and in order, the board read from
/// another thread agreeing with the last one told.
#[test]
fn each_change_is_published_once_in_order() {
    let run = running(&[(TRANSCRIBE, "send")], &[]);
    run.toggle_press();
    run.next(4);
    assert_eq!(
        run.coordinator.phase(),
        DictationPhase::Recording {
            locked: true,
            shown: true
        }
    );
    run.coordinator.finish_with_end_key("send");
    run.next(3);
    assert_eq!(run.coordinator.phase(), DictationPhase::Processing);
    run.flow_finished();
    run.next(0);
    assert_eq!(
        run.phases(),
        vec![
            DictationPhase::Recording {
                locked: true,
                shown: true
            },
            DictationPhase::Processing,
            DictationPhase::Idle,
        ]
    );
}

/// A second cancel of a dictation already cancelled while it is worked on
/// ends nothing the person still sees: no sound, as before, when the first
/// cancel had set the tray idle.
#[test]
fn a_second_cancel_while_worked_on_ends_no_running_dictation() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    let press = key_input(
        TRANSCRIBE,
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
