//! DanyWhere: the coordinator as the one place that knows the state of a
//! dictation. Each test shows where another place disagreed with it.

use super::*;
use crate::tray_state::TrayIconState;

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

/// What the tray shows after `phases`, told as the app is told
/// (`PhaseChange::tray`); idle until a change says otherwise.
fn tray_shows(phases: &[DictationPhase]) -> TrayIconState {
    let mut tray = TrayIconState::Idle;
    let mut from = DictationPhase::Idle;
    for &to in phases {
        if let Some(shows) = PhaseChange::between(from, to).tray {
            tray = shows;
        }
        from = to;
    }
    tray
}

/// Every way a dictation ends leaves the coordinator idle, told so last,
/// its shortcuts gone and the tray idle; the next press starts afresh.
/// (The overlay after each end of the flow: `dictation_tests`'
/// `one_state_flow`.)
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
    let ends: [(&str, End); 13] = [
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
        ("cancelled while post-processing", |run| {
            run.toggle_press();
            run.next(4);
            run.coordinator.finish_with_end_key("send");
            run.next(3);
            run.coordinator.flow_step(FlowStep::PostProcessing);
            run.cancel();
            run.next(1);
            run.flow_finished();
        }),
        ("inserted after the flow's end", |run| {
            run.toggle_press();
            run.next(4);
            run.coordinator.finish_with_end_key("send");
            run.next(3);
            run.coordinator.inserting();
            run.flow_finished();
            run.coordinator.inserted();
        }),
        ("cancelled while inserting", |run| {
            run.toggle_press();
            run.next(4);
            run.coordinator.finish_with_end_key("send");
            run.next(3);
            run.coordinator.inserting();
            run.flow_finished();
            run.cancel();
            run.coordinator.inserted();
        }),
        ("a start that fails", |run| {
            run.toggle_press();
            run.next(1);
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
            "a start that fails" => running(&[(TRANSCRIBE, "send")], &[false]),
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
        assert_eq!(
            tray_shows(&phases),
            TrayIconState::Idle,
            "{name}: {phases:?}"
        );
        assert!(!run.coordinator.phase().in_progress(), "{name}");
        run.open_microphone();
        std::thread::sleep(AFTER_DEBOUNCE);
        run.toggle_press();
        assert_eq!(run.next(4), locked_start(), "{name}: the next press starts");
    }
}

/// A start that fails shows only while it runs: `Starting` (the tray
/// shows the recording from the start on, as it did when the start set
/// it), then idle; nothing registered.
#[test]
fn a_start_that_fails_shows_only_while_it_runs() {
    let run = running(&[(TRANSCRIBE, "send")], &[false]);
    run.toggle_press();
    assert_eq!(
        run.next(2),
        vec![
            Did::Start(TRANSCRIBE.into()),
            Did::Phase(RecordingPhase::StartFailed)
        ]
    );
    assert_eq!(run.coordinator.phase(), DictationPhase::Idle);
    let phases = run.phases();
    assert_eq!(phases, vec![DictationPhase::Starting, DictationPhase::Idle]);
    assert!(!shortcuts_registered(&phases));
}

/// While the microphone opens, the phase says so: the tray shows the
/// recording, the shortcuts aren't registered yet.
#[test]
fn the_phase_is_starting_while_the_microphone_opens() {
    let run = running_gated(&[(TRANSCRIBE, "send")]);
    run.toggle_press();
    assert_eq!(run.next(1), vec![Did::Start(TRANSCRIBE.into())]);
    assert_eq!(run.coordinator.phase(), DictationPhase::Starting);
    assert_eq!(run.coordinator.phase().tray(), TrayIconState::Recording);
    assert!(!shortcuts_registered(&run.phases()));
    run.open_microphone();
    run.next(3);
    assert!(shortcuts_registered(&run.phases()));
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
    assert_eq!(run.coordinator.phase(), WORKING);
    run.coordinator.flow_step(FlowStep::PostProcessing);
    run.coordinator.flow_step(FlowStep::PostProcessing);
    run.coordinator.inserting();
    run.flow_finished();
    run.coordinator.inserted();
    run.next(0);
    assert_eq!(
        run.phases(),
        vec![
            DictationPhase::Starting,
            DictationPhase::Recording {
                locked: true,
                shown: true
            },
            WORKING,
            POST_PROCESSING,
            DictationPhase::Inserting,
            DictationPhase::Idle,
        ]
    );
}

const WORKING: DictationPhase = DictationPhase::Processing {
    step: FlowStep::Transcribing,
    cancelled: false,
};

const POST_PROCESSING: DictationPhase = DictationPhase::Processing {
    step: FlowStep::PostProcessing,
    cancelled: false,
};

/// Disagreement 3: the flow's task ended and the coordinator went idle,
/// while its paste thread still put the text in and the tray still showed
/// the dictation at work, until that thread set it idle; whoever asked the
/// tray whether a dictation runs heard yes, the coordinator no. Now the
/// phase is `Inserting` until the paste thread ended, and the tray shows
/// it. A press meanwhile starts at once, as before.
#[test]
fn the_dictation_is_inserting_until_its_paste_thread_ends() {
    let run = running(&[(TRANSCRIBE, "send")], &[]);
    run.toggle_press();
    run.next(4);
    run.coordinator.finish_with_end_key("send");
    run.next(3);
    run.coordinator.inserting();
    run.flow_finished();
    let phase = run.settled_phase();
    assert_eq!(phase, DictationPhase::Inserting);
    assert!(phase.in_progress());
    assert_eq!(phase.tray(), TrayIconState::Transcribing);
    // A new recording starts at once and owns the phase; the old paste
    // thread's end changes nothing of it.
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.coordinator.inserted();
    assert_eq!(
        run.settled_phase(),
        DictationPhase::Recording {
            locked: true,
            shown: true
        }
    );
}

/// Disagreement 4: a cancel while the flow worked on the recording set the
/// tray idle, while the coordinator stayed busy until the flow's end and
/// kept a press meanwhile for then; nothing said why. Now the one phase
/// says both: a dictation at work that was cancelled, which the tray shows
/// idle and nobody waits for, while a press waits for the flow's end, as
/// before.
#[test]
fn a_cancelled_dictation_at_work_shows_idle_until_its_flow_ends() {
    let run = running(&[(TRANSCRIBE, "send")], &[]);
    run.toggle_press();
    run.next(4);
    run.coordinator.finish_with_end_key("send");
    run.next(3);
    run.coordinator.flow_step(FlowStep::PostProcessing);
    run.cancel();
    run.next(1);
    let phase = run.coordinator.phase();
    assert_eq!(
        phase,
        DictationPhase::Processing {
            step: FlowStep::PostProcessing,
            cancelled: true
        }
    );
    assert_eq!(phase.tray(), TrayIconState::Idle);
    assert!(!phase.in_progress());
    assert_eq!(
        tray_shows(&run.phases()),
        TrayIconState::Idle,
        "the tray was told"
    );
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(0), vec![], "a press waits for the flow");
    run.flow_finished();
    assert_eq!(run.next(4), locked_start());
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
