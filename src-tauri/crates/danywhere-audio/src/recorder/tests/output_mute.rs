//! DanyWhere: "Mute While Recording" never leaves the sound muted: the
//! mute is noted before it is set, given back at the recording's end and
//! at the app's end, and after a crash at the next start; what the person
//! did stays (`output_mute`).

use super::*;
use crate::recorder::output_mute::{Before, MuteNoteFile, Muted};
use fake_microphone::{FakeOutput, OutputCall, SPEAKERS};

const HEADPHONES: &str = "fake:headphones";

/// A manager over `mic` whose output devices and note are `output`'s;
/// muting while recording switched on.
fn manager_over(mic: &FakeMic, output: OutputMute) -> AudioRecordingManager {
    let mut settings = fake_microphone::settings();
    settings.mute_while_recording = true;
    let host = AudioHost {
        output_mute: output,
        ..fake_microphone::host(mic, settings)
    };
    let rm = AudioRecordingManager::with_host(host, Arc::new(|_| {})).expect("a manager");
    // What the start's own thread does, done by the time it returns.
    rm.settle_output_mute();
    rm
}

fn manager(mic: &FakeMic, output: &FakeOutput) -> AudioRecordingManager {
    manager_over(mic, output.port())
}

/// A dictation's start as `dictation_start` makes it: the mute, then the
/// microphone.
fn start(rm: &AudioRecordingManager) {
    rm.mute_for_recording();
    rm.try_start_recording("transcribe", VadPolicy::Disabled, None)
        .expect("the recording starts");
}

/// The app ends as it does after a crash or a power loss: nothing of it
/// runs any more.
fn crash(rm: AudioRecordingManager) {
    std::mem::forget(rm);
}

fn noted(device: &str, before: Before) -> Muted {
    Muted {
        device: device.to_string(),
        before,
    }
}

fn sets_on(output: &FakeOutput, device: &str) -> Vec<bool> {
    output
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            OutputCall::Set(on, muted) if on == device => Some(muted),
            _ => None,
        })
        .collect()
}

#[test]
fn the_mute_is_noted_set_recorded_given_back_and_its_note_removed_in_that_order() {
    let mic = fake_microphone::mic();
    let output = FakeOutput::default();
    let journal = output.clone();
    let mut settings = fake_microphone::settings();
    settings.mute_while_recording = true;
    let host = fake_microphone::host(&mic, settings);
    let open = Arc::clone(&host.open_recorder);
    let host = AudioHost {
        output_mute: output.port(),
        open_recorder: Arc::new(move |config, handler| {
            journal.mark("microphone opened");
            open(config, handler)
        }),
        ..host
    };
    let rm = AudioRecordingManager::with_host(host, Arc::new(|_| {})).expect("a manager");
    rm.settle_output_mute();

    start(&rm);
    let speech = fake_microphone::speech(24_000);
    fake_microphone::play(&mic, &speech);
    output.mark("recorded");
    assert_eq!(fake_microphone::stop(&rm, &mic, "transcribe"), Some(speech));

    assert_eq!(
        output.calls(),
        vec![
            OutputCall::Noted(vec![noted(SPEAKERS, Before::Unmuted)]),
            OutputCall::Set(SPEAKERS.to_string(), true),
            OutputCall::Mark("microphone opened"),
            OutputCall::Mark("recorded"),
            OutputCall::Set(SPEAKERS.to_string(), false),
            OutputCall::Noted(vec![]),
        ]
    );
    assert_eq!(output.note_text(), None);
    assert!(!output.is_muted());
}

#[test]
fn quitting_during_a_recording_gives_the_sound_back_and_removes_the_note() {
    let mic = fake_microphone::mic();
    let output = FakeOutput::default();
    let rm = manager(&mic, &output);
    start(&rm);
    fake_microphone::play(&mic, &fake_microphone::speech(12_000));
    assert!(output.is_muted());

    // `RunEvent::Exit`, the cleanup before the updater's or a restart's
    // end, and a signal all end here.
    rm.put_back_at_exit();

    assert!(
        !output.is_muted(),
        "the sound is back before the process ends"
    );
    assert_eq!(output.note_text(), None, "nothing left for the next start");
    assert_eq!(output.changes(), vec![true, false]);
    // A second way out after the first (the cleanup after `Exit`) finds
    // nothing to do.
    rm.put_back_at_exit();
    assert_eq!(output.changes(), vec![true, false]);
}

#[test]
fn quitting_while_the_mute_is_lifted_for_a_sound_leaves_the_sound_on() {
    let mic = fake_microphone::mic();
    let output = FakeOutput::default();
    let rm = manager(&mic, &output);
    start(&rm);
    rm.lift_mute();
    assert!(!output.is_muted());
    rm.put_back_at_exit();
    rm.put_mute_back();
    assert!(!output.is_muted(), "the sound's put-back comes too late");
    assert_eq!(output.changes(), vec![true, false]);
    assert_eq!(output.note_text(), None);
}

#[test]
fn quitting_without_a_recording_touches_nothing() {
    let mic = fake_microphone::mic();
    let output = FakeOutput::default();
    let rm = manager(&mic, &output);
    rm.put_back_at_exit();
    assert_eq!(output.calls(), vec![]);
}

#[test]
fn a_crash_during_a_recording_is_given_back_at_the_next_start() {
    let mic = fake_microphone::mic();
    let output = FakeOutput::default();
    let rm = manager(&mic, &output);
    start(&rm);
    fake_microphone::play(&mic, &fake_microphone::speech(12_000));
    crash(rm);
    assert!(output.is_muted(), "the crash left the sound muted");
    assert!(output.note_text().is_some(), "and the note");

    let _next = manager(&fake_microphone::mic(), &output);

    assert!(!output.is_muted(), "the next start gave the sound back");
    assert_eq!(output.note_text(), None);
    assert_eq!(output.changes(), vec![true, false]);
}

#[test]
fn the_note_is_a_file_with_the_device_and_its_state_until_the_sound_is_back() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("muted_output.txt");
    let output = FakeOutput::default();
    let ports = || OutputMute {
        devices: Arc::new(output.clone()),
        note: Arc::new(MuteNoteFile::new(file.clone())),
    };
    let mic = fake_microphone::mic();
    let rm = manager_over(&mic, ports());
    start(&rm);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "device=fake:speakers\nbefore=unmuted\n",
        "the device and the state before, nothing else"
    );
    crash(rm);

    let _next = manager_over(&fake_microphone::mic(), ports());

    assert!(!output.is_muted());
    assert!(!file.exists(), "gone once the sound is back");
}

#[test]
fn an_unreadable_note_is_dropped_and_nothing_is_touched() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("muted_output.txt");
    std::fs::write(&file, "\u{0}\u{1}not a note at all").unwrap();
    let output = FakeOutput::muted_before();
    let ports = OutputMute {
        devices: Arc::new(output.clone()),
        note: Arc::new(MuteNoteFile::new(file.clone())),
    };

    let _rm = manager_over(&fake_microphone::mic(), ports);

    assert!(!file.exists(), "the note is dropped");
    assert_eq!(output.calls(), vec![], "nobody knows what it held");
    assert!(output.is_muted(), "the sound stays as it is");
}

#[test]
fn an_output_the_person_muted_before_stays_muted_after_a_crash() {
    let mic = fake_microphone::mic();
    let output = FakeOutput::muted_before();
    let rm = manager(&mic, &output);
    start(&rm);
    assert_eq!(
        output.note_text().as_deref(),
        Some("device=fake:speakers\nbefore=muted\n")
    );
    crash(rm);

    let _next = manager(&fake_microphone::mic(), &output);

    assert!(output.is_muted(), "the person's own mute stays");
    assert_eq!(output.changes(), vec![true], "nothing unmuted it");
    assert_eq!(output.note_text(), None);
}

#[test]
fn an_output_the_person_turned_on_during_the_recording_is_not_touched_at_its_end() {
    let mic = fake_microphone::mic();
    let output = FakeOutput::default();
    let rm = manager(&mic, &output);
    start(&rm);
    fake_microphone::play(&mic, &fake_microphone::speech(12_000));
    output.person_sets(SPEAKERS, false);
    let _ = fake_microphone::stop(&rm, &mic, "transcribe");
    assert_eq!(output.changes(), vec![true], "no unmute over the person's");
    assert!(!output.is_muted());
    assert_eq!(output.note_text(), None);
}

#[test]
fn an_output_turned_on_and_off_again_by_the_person_after_a_crash_is_given_back() {
    // What the person did after the crash can't be told from DanyWhere's
    // mute: the device is muted as DanyWhere left it, and its sound comes
    // back.
    let output = FakeOutput::default();
    let rm = manager(&fake_microphone::mic(), &output);
    start(&rm);
    crash(rm);
    output.person_sets(SPEAKERS, false);
    output.person_sets(SPEAKERS, true);
    let _next = manager(&fake_microphone::mic(), &output);
    assert!(!output.is_muted());
}

#[test]
fn an_output_the_person_turned_on_before_a_crash_is_not_touched_at_the_next_start() {
    let output = FakeOutput::default();
    let rm = manager(&fake_microphone::mic(), &output);
    start(&rm);
    output.person_sets(SPEAKERS, false);
    crash(rm);

    let _next = manager(&fake_microphone::mic(), &output);

    assert_eq!(output.changes(), vec![true], "no set at the start");
    assert_eq!(output.note_text(), None);
}

#[test]
fn the_device_that_was_muted_gets_its_sound_back_not_the_new_default() {
    let mic = fake_microphone::mic();
    let output = FakeOutput::default();
    output.plug(HEADPHONES, false, true);
    let rm = manager(&mic, &output);
    start(&rm);
    assert_eq!(output.muted(HEADPHONES), Some(true));
    // The headphones are unplugged; the speakers are the default now.
    output.unplug(HEADPHONES, Some(SPEAKERS));
    let _ = fake_microphone::stop(&rm, &mic, "transcribe");

    assert_eq!(
        sets_on(&output, SPEAKERS),
        Vec::<bool>::new(),
        "the speakers stay alone"
    );
    assert_eq!(
        output.note_text().as_deref(),
        Some("device=fake:headphones\nbefore=unmuted\n"),
        "the headphones' sound is still due"
    );

    // Plugged in again, muted as they were left; the next recording mutes
    // the speakers and gives the headphones their sound back first.
    output.plug(HEADPHONES, true, false);
    start(&rm);
    assert_eq!(output.muted(HEADPHONES), Some(false));
    assert_eq!(output.muted(SPEAKERS), Some(true));
    let _ = fake_microphone::stop(&rm, &mic, "transcribe");
    assert_eq!(output.muted(SPEAKERS), Some(false));
    assert_eq!(output.note_text(), None);
}

#[test]
fn a_device_away_when_the_app_quits_gets_its_sound_back_at_the_next_start() {
    let mic = fake_microphone::mic();
    let output = FakeOutput::default();
    output.plug(HEADPHONES, false, true);
    let rm = manager(&mic, &output);
    start(&rm);
    output.unplug(HEADPHONES, Some(SPEAKERS));
    rm.put_back_at_exit();
    assert_eq!(
        output.note_text().as_deref(),
        Some("device=fake:headphones\nbefore=unmuted\n")
    );
    drop(rm);

    // Started again while the headphones are still away: nothing yet.
    let away = manager(&fake_microphone::mic(), &output);
    assert!(output.note_text().is_some());
    away.put_back_at_exit();
    drop(away);

    output.plug(HEADPHONES, true, true);
    let _back = manager(&fake_microphone::mic(), &output);
    assert_eq!(output.muted(HEADPHONES), Some(false));
    assert_eq!(sets_on(&output, SPEAKERS), Vec::<bool>::new());
    assert_eq!(output.note_text(), None);
}

#[test]
fn a_device_that_refuses_the_unmute_keeps_its_note_and_is_tried_again() {
    let mic = fake_microphone::mic();
    let output = FakeOutput::default();
    let rm = manager(&mic, &output);
    start(&rm);
    output.refuse(SPEAKERS, true);
    let _ = fake_microphone::stop(&rm, &mic, "transcribe");
    assert!(output.is_muted());
    assert!(output.note_text().is_some());

    output.refuse(SPEAKERS, false);
    // The next recording's start gives it back first, then mutes for
    // itself; its end gives the sound back.
    start(&rm);
    let _ = fake_microphone::stop(&rm, &mic, "transcribe");
    assert!(!output.is_muted());
    assert_eq!(output.note_text(), None);
}

#[test]
fn without_an_output_nothing_is_muted_or_noted() {
    let mic = fake_microphone::mic();
    let output = FakeOutput::default();
    output.unplug(SPEAKERS, None);
    let rm = manager(&mic, &output);
    start(&rm);
    let _ = fake_microphone::stop(&rm, &mic, "transcribe");
    assert_eq!(output.calls(), vec![]);
}
