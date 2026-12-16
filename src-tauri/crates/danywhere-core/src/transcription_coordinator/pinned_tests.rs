//! The orders of events a dictation goes through, run on the real
//! coordinator thread with the fake executor of `tests.rs`, as they behave
//! today: what is started, stopped, dropped and told, and that the next
//! press starts afresh after every end. A cancel goes through
//! [`Running::cancel`], the way the app hands one in.

use super::*;

const SEND: &str = "send";

fn send() -> EndChoice {
    EndChoice::Key(SEND.into())
}

/// The keys' ends of the factory: a start shortcut's second press is the
/// end shortcut with its combination.
fn with_send() -> Running {
    running(&[(TRANSCRIBE, SEND)], &[])
}

/// Idle again: the next press starts a recording.
fn starts_afresh(run: &Running) {
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start(), "the next press starts afresh");
}

/// Waits until the fake start was entered (`Did::Start`) and holds there.
fn microphone_opening(run: &Running) {
    assert_eq!(run.next(1), vec![Did::Start(TRANSCRIBE.into())]);
}

fn did_cancelled(did: &[Did]) -> bool {
    did.contains(&Did::Phase(RecordingPhase::Cancelled))
}

fn did_stop(did: &[Did]) -> bool {
    did.iter().any(|did| matches!(did, Did::Stop { .. }))
}

#[test]
fn press_and_release_of_a_hold_shortcut_records_and_stops() {
    let run = with_send();
    run.key(ShortcutActivation::PushToTalk, true, Duration::ZERO);
    std::thread::sleep(AFTER_DEBOUNCE);
    run.key(ShortcutActivation::PushToTalk, false, Duration::ZERO);
    assert_eq!(
        run.next(4),
        vec![
            Did::Start(TRANSCRIBE.into()),
            Did::Phase(RecordingPhase::Started),
            Did::Stop {
                binding: TRANSCRIBE.into(),
                end: EndChoice::Held(TRANSCRIBE.into()),
            },
            Did::Phase(RecordingPhase::Stopped),
        ]
    );
    assert!(!run.recorder.load(std::sync::atomic::Ordering::SeqCst));
    run.flow_finished();
    starts_afresh(&run);
}

#[test]
fn tap_and_tap_again_records_locked_and_stops_with_the_end_of_its_combination() {
    let run = with_send();
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(3), stopped(send(), true));
    run.flow_finished();
    starts_afresh(&run);
}

#[test]
fn a_cancel_while_the_microphone_opens_drops_the_recording_without_a_stop() {
    let run = running_gated(&[(TRANSCRIBE, SEND)]);
    run.toggle_press();
    microphone_opening(&run);
    run.cancel();
    run.open_microphone();
    let did = run.next(3);
    assert!(did_cancelled(&did), "{did:?}");
    assert!(!did_stop(&did), "{did:?}");
    assert_eq!(did.last(), Some(&Did::LockedChanged(false)), "{did:?}");
    assert!(!run.recorder.load(std::sync::atomic::Ordering::SeqCst));
    run.open_microphone();
    starts_afresh(&run);
}

#[test]
fn a_cancel_while_recording_drops_it_and_tells_the_windows() {
    let run = with_send();
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.cancel();
    assert_eq!(
        run.next(2),
        vec![
            Did::Phase(RecordingPhase::Cancelled),
            Did::LockedChanged(false)
        ]
    );
    assert_eq!(run.cleanups(), vec!["cancel"]);
    starts_afresh(&run);
}

/// Stops a locked recording with the end shortcut; the flow works on it.
fn stopped_and_worked_on(run: &Running) {
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.coordinator.finish_with_end_key(SEND);
    assert_eq!(run.next(3), stopped(send(), true));
}

/// A cancel while the flow works on the recording cuts it short, and the
/// coordinator waits for the flow's end: a press meanwhile is remembered
/// and starts once the flow ended.
fn a_cancel_waits_for_the_flow(run: &Running) {
    run.cancel();
    assert_eq!(run.next(1), vec![Did::Phase(RecordingPhase::Cancelled)]);
    let found = run.cancellings();
    assert!(
        found[0].processing && found[0].ends_a_running_dictation(),
        "{found:?}"
    );
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(0), vec![], "remembered while busy");
    run.flow_finished();
    assert_eq!(run.next(4), locked_start());
}

#[test]
fn a_cancel_while_transcribing_waits_for_the_flow_to_end() {
    let run = with_send();
    stopped_and_worked_on(&run);
    a_cancel_waits_for_the_flow(&run);
}

#[test]
fn a_cancel_while_post_processing_waits_for_the_flow_to_end() {
    let run = with_send();
    stopped_and_worked_on(&run);
    run.coordinator.flow_step(FlowStep::PostProcessing);
    a_cancel_waits_for_the_flow(&run);
}

/// The flow ended and its paste thread puts the text in: a cancel cuts it
/// short where it still can and sounds, as the person sees the dictation at
/// work, but no window hears `Cancelled` (the recording's take had ended),
/// and the coordinator takes the next press at once.
#[test]
fn a_cancel_while_inserting_sounds_and_the_next_press_starts_at_once() {
    let run = with_send();
    stopped_and_worked_on(&run);
    run.coordinator.inserting();
    run.flow_finished();
    run.cancel();
    assert_eq!(run.next(0), vec![], "nothing told");
    let found = run.cancellings();
    assert!(
        found[0].inserting && found[0].ends_a_running_dictation(),
        "{found:?}"
    );
    assert!(!found[0].processing && !found[0].recording, "{found:?}");
    starts_afresh(&run);
    run.coordinator.inserted();
}

#[test]
fn a_cancel_while_idle_tells_nothing_and_the_next_press_starts() {
    let run = with_send();
    run.cancel();
    assert_eq!(run.next(0), vec![]);
    starts_afresh(&run);
}

#[test]
fn a_second_start_while_the_microphone_opens_ends_the_recording_once_it_began() {
    let run = running_gated(&[(TRANSCRIBE, SEND)]);
    run.toggle_press();
    microphone_opening(&run);
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    run.open_microphone();
    let mut did = vec![Did::Start(TRANSCRIBE.into())];
    did.extend(run.next(5));
    let mut expected = locked_start();
    expected.extend(stopped(send(), true));
    assert_eq!(did, expected);
}

#[test]
fn a_second_start_while_recording_is_the_end_of_its_combination() {
    let run = with_send();
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(3), stopped(send(), true));
}

#[test]
fn a_second_start_while_the_dictation_is_worked_on_starts_when_it_ends() {
    let run = with_send();
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.coordinator.finish_with_end_key(SEND);
    assert_eq!(run.next(3), stopped(send(), true));
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(0), vec![]);
    run.flow_finished();
    assert_eq!(run.next(4), locked_start());
}

#[test]
fn a_start_that_fails_leaves_the_coordinator_idle() {
    let run = running(&[(TRANSCRIBE, SEND)], &[false]);
    run.toggle_press();
    assert_eq!(
        run.next(2),
        vec![
            Did::Start(TRANSCRIBE.into()),
            Did::Phase(RecordingPhase::StartFailed)
        ]
    );
    starts_afresh(&run);
}

/// A recognition that fails ends the dictation flow as any other end does
/// (its `Finished` guard), in the step it failed in; the coordinator is
/// idle then.
#[test]
fn a_failed_recognition_ends_as_the_flow_ends() {
    let run = with_send();
    stopped_and_worked_on(&run);
    run.flow_finished();
    assert_eq!(run.next(0), vec![], "nothing more is done");
    assert_eq!(
        run.phases()[2..],
        [
            DictationPhase::Processing {
                step: FlowStep::Transcribing,
                cancelled: false
            },
            DictationPhase::Idle
        ]
    );
    starts_afresh(&run);
}

/// A post-processing that fails ends the flow without a text to insert:
/// from its step, idle.
#[test]
fn a_failed_post_processing_ends_as_the_flow_ends() {
    let run = with_send();
    stopped_and_worked_on(&run);
    run.coordinator.flow_step(FlowStep::PostProcessing);
    run.flow_finished();
    assert_eq!(run.next(0), vec![], "nothing more is done");
    assert_eq!(
        run.phases()[3..],
        [
            DictationPhase::Processing {
                step: FlowStep::PostProcessing,
                cancelled: false
            },
            DictationPhase::Idle
        ]
    );
    starts_afresh(&run);
}

/// Shutting down hands in no cancel: the coordinator's thread ends with
/// its channel, and nothing more is done to the recording.
#[test]
fn shutting_down_while_recording_does_nothing_more() {
    let run = with_send();
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    let Running {
        coordinator, did, ..
    } = run;
    drop(coordinator);
    let after: Vec<Did> = std::iter::from_fn(|| did.recv_timeout(ACTS_WITHIN).ok()).collect();
    assert_eq!(after, vec![]);
}
