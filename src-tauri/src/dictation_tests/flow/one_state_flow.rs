//! DanyWhere: the coordinator is the one place that knows how far a
//! dictation is (`transcription_coordinator::DictationPhase`); the flow
//! tells it, from the stopped recording to the text that went in.

use super::*;
use crate::dictation_tests::fakes::{Gate, Told};
use danywhere_core::transcription_coordinator::{DictationPhase, FlowStep};
use danywhere_core::tray_state::TrayIconState;
use std::sync::Arc;

/// Long enough for the coordinator's thread to act on what it was told.
const SETTLES_WITHIN: Duration = Duration::from_secs(5);

/// The coordinator's phase once it is `wanted`, or the last one seen
/// within [`SETTLES_WITHIN`].
fn phase_once(coordinator: &TranscriptionCoordinator, wanted: DictationPhase) -> DictationPhase {
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let phase = coordinator.phase();
        if phase == wanted || Instant::now() >= deadline {
            return phase;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A dictation started and stopped with two presses, its flow telling
/// `coordinator`.
fn dictate(ports: &FakePorts) -> Arc<TranscriptionCoordinator> {
    let coordinator = Arc::new(coordinator_with(ports, get_default_settings()));
    ports.tell(&coordinator);
    toggle_press(&coordinator);
    // Longer than the coordinator's debounce, so the second press counts.
    std::thread::sleep(Duration::from_millis(60));
    toggle_press(&coordinator);
    coordinator
}

/// D3 of the table in the summary of the change: the dictation's task ended
/// while its paste thread still put the text in, and the coordinator said
/// idle, while the tray still showed the dictation at work until the paste
/// thread set it idle. Now the dictation is in progress until its text is
/// in, and idle then.
#[test]
fn a_dictation_is_in_progress_until_its_text_is_in() {
    let paste = Gate::default();
    let ports = FakePorts::new(Script {
        hold_paste: Some(paste.clone()),
        ..Script::default()
    });
    let coordinator = dictate(&ports);
    assert!(ports.wait_finished(Duration::from_secs(10)));
    // The task told the coordinator its end; the text didn't go in yet.
    std::thread::sleep(Duration::from_millis(100));
    assert_ne!(
        coordinator.phase(),
        DictationPhase::Idle,
        "the text is still being inserted"
    );
    paste.open();
    ports.join_paste();
    assert_eq!(
        phase_once(&coordinator, DictationPhase::Idle),
        DictationPhase::Idle
    );
}

/// Whether the overlay's last word is an end: hidden, what follows a
/// dictation, the clipboard's notice or a notice in its place; not the
/// dictation at work.
fn overlay_done(events: &[Event]) -> bool {
    let last = events.iter().rev().find(|event| {
        matches!(
            event,
            Event::Overlay(_) | Event::Raise(_) | Event::RaiseWithoutOverlay(_)
        )
    });
    !matches!(
        last,
        Some(Event::Overlay(
            Overlay::Working { .. } | Overlay::Instruction { .. }
        ))
    )
}

/// A dictation ended with the end shortcut that post-processes, with
/// post-processing set up.
fn dictate_post_processing(ports: &FakePorts) -> Arc<TranscriptionCoordinator> {
    let mut settings = post_process_settings(&no_server());
    let end = settings
        .end_keys
        .iter_mut()
        .find(|end| end.id == POST_PROCESS_ID)
        .expect("a default end shortcut");
    end.post_processes = true;
    let coordinator = Arc::new(coordinator_with(ports, settings));
    ports.tell(&coordinator);
    toggle_press(&coordinator);
    coordinator.finish_with_end_key(POST_PROCESS_ID);
    coordinator
}

/// Criterion 3 of the change, for the ends the flow knows: after each, the
/// coordinator's phase is idle, the tray shows it, and the overlay's last
/// word is an end. (The ends of the recording itself, and the shortcuts:
/// `transcription_coordinator`'s `one_state_tests`.)
#[test]
fn after_every_end_of_the_flow_the_dictation_is_idle_and_the_overlay_done() {
    let failure = PostProcessFailure::new(
        &post_process_settings(&no_server()),
        FailureReason::NoCredit,
    );
    let ends: Vec<(&str, Script, bool)> = vec![
        ("delivered", Script::default(), false),
        (
            "nothing heard",
            Script {
                transcription: Ok(String::new()),
                ..Script::default()
            },
            false,
        ),
        (
            "the recognition failed",
            Script {
                transcription: Err("the model failed".to_string()),
                ..Script::default()
            },
            false,
        ),
        (
            "the post-processing failed",
            Script {
                post_process_fails: Some(failure),
                ..Script::default()
            },
            true,
        ),
        (
            "cancelled while transcribing",
            Script {
                cancel_at: Some(CancelAt::Transcribing),
                ..Script::default()
            },
            false,
        ),
        (
            "cancelled when the paste thread starts",
            Script {
                cancel_at: Some(CancelAt::PasteThread),
                ..Script::default()
            },
            false,
        ),
        (
            "the paste failed",
            Script {
                paste: Err("no paste".to_string()),
                ..Script::default()
            },
            false,
        ),
        (
            "no paste thread",
            Script {
                spawn_fails: true,
                ..Script::default()
            },
            false,
        ),
    ];
    for (name, script, post_processes) in ends {
        let ports = FakePorts::new(script);
        let coordinator = if post_processes {
            dictate_post_processing(&ports)
        } else {
            dictate(&ports)
        };
        assert!(ports.wait_finished(Duration::from_secs(10)), "{name}");
        let phase = phase_once(&coordinator, DictationPhase::Idle);
        assert_eq!(phase, DictationPhase::Idle, "{name}");
        assert_eq!(phase.tray(), TrayIconState::Idle, "{name}");
        let events = ports.take_events();
        assert!(overlay_done(&events), "{name}: {events:?}");
        let told = ports.flow_told();
        assert_eq!(
            told.iter().filter(|t| **t == Told::Inserting).count(),
            told.iter().filter(|t| **t == Told::Inserted).count(),
            "{name}: {told:?}"
        );
    }
}

/// The flow tells the coordinator its steps, in order: post-processing,
/// the text handed to the paste thread, the paste thread's end.
#[test]
fn the_flow_tells_its_steps_in_order() {
    let ports = FakePorts::new(Script::default());
    let coordinator = dictate_post_processing(&ports);
    assert!(ports.wait_finished(Duration::from_secs(10)));
    assert_eq!(
        ports.flow_told(),
        vec![
            Told::Step(FlowStep::PostProcessing),
            Told::Inserting,
            Told::Inserted
        ]
    );
    assert_eq!(
        phase_once(&coordinator, DictationPhase::Idle),
        DictationPhase::Idle
    );
}
