//! DanyWhere: the coordinator is the one place that knows how far a
//! dictation is (`transcription_coordinator::DictationPhase`); the flow
//! tells it, from the stopped recording to the text that went in.

use super::*;
use crate::dictation_tests::fakes::Gate;
use danywhere_core::transcription_coordinator::DictationPhase;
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
