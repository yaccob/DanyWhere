//! DanyWhere: the microphone's input level raised while recording and put
//! back after it (`recorder::input_level`), on a made-up device
//! (`fake_microphone::FakeLevel`), never this computer's.

use super::*;
use crate::recorder::fake_microphone::{FakeLevel, LevelCall};
use crate::recorder::input_level::{
    notes_from_text, notes_text, raised_levels, still_ours, LevelKeeper, Raised, RAISED_LEVEL,
};

/// The id of the fake microphone as its recorder reports it, the system
/// default's.
const MIC: &str = "fake:mic";

fn manager(mic: &FakeMic, level: &FakeLevel) -> AudioRecordingManager {
    fake_microphone::manager_with_level(mic, fake_microphone::settings(), level)
}

/// Starts a recording and raises its level, as a dictation's start does
/// with the switch on, and waits for the raise.
fn start_raised(rm: &AudioRecordingManager) {
    let readiness = rm
        .try_start_recording("transcribe", VadPolicy::Disabled, None)
        .expect("the recording starts");
    rm.raise_input_level(readiness.generation());
    rm.settle_input_level();
}

/// Plays speech, stops the recording and waits for the level's jobs.
fn stop(rm: &AudioRecordingManager, mic: &FakeMic) {
    fake_microphone::play(mic, &fake_microphone::speech(24_000));
    assert!(fake_microphone::stop(rm, mic, "transcribe").is_some());
    rm.settle_input_level();
}

fn set(device: &str, levels: &[f32]) -> LevelCall {
    LevelCall::Set(device.to_string(), levels.to_vec())
}

fn read(device: &str) -> LevelCall {
    LevelCall::Read(device.to_string())
}

// The rules as values.

#[test]
fn only_channels_below_the_level_are_raised() {
    assert_eq!(RAISED_LEVEL, 0.75);
    assert_eq!(raised_levels(&[0.27]), Some(vec![0.75]));
    assert_eq!(raised_levels(&[0.27, 0.9]), Some(vec![0.75, 0.9]));
    assert_eq!(raised_levels(&[0.75]), None, "at the level: nothing");
    assert_eq!(raised_levels(&[0.9, 1.0]), None);
    assert_eq!(raised_levels(&[0.0]), Some(vec![0.75]));
}

#[test]
fn a_level_is_ours_while_every_channel_is_what_was_set() {
    assert!(still_ours(&[0.75], &[0.75]));
    assert!(
        still_ours(&[0.745], &[0.75]),
        "rounded to the device's steps"
    );
    assert!(!still_ours(&[0.5], &[0.75]));
    assert!(!still_ours(&[0.75, 0.5], &[0.75, 0.75]));
    assert!(!still_ours(&[0.75], &[0.75, 0.75]), "another device");
}

#[test]
fn a_note_reads_back_as_it_was_written() {
    let raised = Raised {
        device: "coreaudio:AppleUSBAudioEngine:Example:1=2".to_string(),
        before: vec![0.27, 0.3],
        set: vec![0.75, 0.75],
    };
    assert_eq!(Raised::from_text(&raised.to_text()), Some(raised));
    for broken in [
        "",
        "device=x\nbefore=0.2\n",
        "device=\nbefore=0.2\nset=0.75\n",
        "device=x\nbefore=0.2 0.3\nset=0.75\n",
        "device=x\nbefore=-0.5\nset=0.75\n",
        "device=x\nbefore=20\nset=0.75\n",
        "device=x\nbefore=low\nset=0.75\n",
    ] {
        assert_eq!(Raised::from_text(broken), None, "{broken:?}");
    }
}

#[test]
fn a_note_of_several_devices_reads_back_as_it_was_written() {
    let notes = vec![
        Raised {
            device: "usb-7".to_string(),
            before: vec![0.27],
            set: vec![0.75],
        },
        Raised {
            device: "built-in".to_string(),
            before: vec![0.1, 0.2],
            set: vec![0.75, 0.75],
        },
    ];
    assert_eq!(notes_from_text(&notes_text(&notes)), notes);
    assert_eq!(notes_from_text(&notes[0].to_text()), vec![notes[0].clone()]);
    assert_eq!(notes_text(&[]), "");
    assert_eq!(notes_from_text(""), vec![]);
    let one_broken = format!("device=x\nbefore=low\nset=0.75\n\n{}", notes[1].to_text());
    assert_eq!(notes_from_text(&one_broken), vec![notes[1].clone()]);
}

// Criterion 1: off, and on above the level.

#[test]
fn a_recording_without_a_raise_never_touches_the_level() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27]);
    let rm = manager(&mic, &level);
    rm.try_start_recording("transcribe", VadPolicy::Disabled, None)
        .expect("the recording starts");
    stop(&rm, &mic);
    assert_eq!(level.calls(), vec![], "not a single call");
}

#[test]
fn a_level_at_or_above_the_raised_one_is_read_and_never_set() {
    for before in [0.9, RAISED_LEVEL] {
        let mic = fake_microphone::mic();
        let level = FakeLevel::with(MIC, &[before]);
        let rm = manager(&mic, &level);
        start_raised(&rm);
        stop(&rm, &mic);
        assert_eq!(level.calls(), vec![read(MIC)], "at {before}");
        assert_eq!(level.levels(MIC), Some(vec![before]));
        assert_eq!(level.note(), None);
    }
}

// Criterion 2: raised to 75 % and back after each ending.

#[test]
fn a_level_of_27_is_raised_and_back_after_a_stop() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27]);
    let rm = manager(&mic, &level);
    start_raised(&rm);
    assert_eq!(
        level.levels(MIC),
        Some(vec![0.75]),
        "raised while recording"
    );
    assert!(level.note().is_some(), "noted while raised");
    stop(&rm, &mic);
    assert_eq!(level.levels(MIC), Some(vec![0.27]));
    assert_eq!(level.sets(), vec![set(MIC, &[0.75]), set(MIC, &[0.27])]);
    assert_eq!(level.note(), None, "the note goes with the raise");
}

#[test]
fn a_level_of_27_is_back_after_a_cancel() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27]);
    let rm = manager(&mic, &level);
    start_raised(&rm);
    assert_eq!(level.levels(MIC), Some(vec![0.75]), "raised before");
    rm.cancel_recording();
    rm.settle_input_level();
    assert_eq!(level.levels(MIC), Some(vec![0.27]));
    assert_eq!(level.note(), None);
}

#[test]
fn a_recording_that_fails_at_its_start_leaves_the_level_alone() {
    let mic = fake_microphone::mic();
    mic.fail_next_open(FakeError::PermissionDenied);
    let level = FakeLevel::with(MIC, &[0.27]);
    let rm = manager(&mic, &level);
    assert!(rm
        .try_start_recording("transcribe", VadPolicy::Disabled, None)
        .is_err());
    rm.settle_input_level();
    assert_eq!(level.calls(), vec![]);
    assert_eq!(level.levels(MIC), Some(vec![0.27]));
}

#[test]
fn a_raise_asked_for_once_the_recording_ended_does_nothing() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27]);
    let rm = manager(&mic, &level);
    let readiness = rm
        .try_start_recording("transcribe", VadPolicy::Disabled, None)
        .expect("the recording starts");
    // The recording stopped while its start went on.
    stop(&rm, &mic);
    rm.raise_input_level(readiness.generation());
    rm.settle_input_level();
    assert_eq!(level.calls(), vec![]);
}

#[test]
fn a_level_of_27_is_back_after_the_microphone_was_unplugged() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27]);
    let rm = manager(&mic, &level);
    let readiness = rm
        .try_start_recording("transcribe", VadPolicy::Disabled, None)
        .expect("the recording starts");
    rm.raise_input_level(readiness.generation());
    fake_microphone::play(&mic, &fake_microphone::speech(24_000));
    assert!(readiness.wait());
    rm.settle_input_level();
    assert_eq!(level.levels(MIC), Some(vec![0.75]));
    assert!(mic.report_error(FakeError::DeviceNotAvailable));
    wait_until("the failed stream is released", || !mic.is_streaming());
    assert!(fake_microphone::stop(&rm, &mic, "transcribe").is_some());
    rm.settle_input_level();
    assert_eq!(level.levels(MIC), Some(vec![0.27]));
    assert_eq!(level.note(), None);
}

#[test]
fn a_level_of_27_is_back_when_the_app_quits_while_recording() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27]);
    let rm = manager(&mic, &level);
    start_raised(&rm);
    rm.put_input_level_back_now();
    assert_eq!(
        level.levels(MIC),
        Some(vec![0.27]),
        "back before it returns"
    );
    assert_eq!(level.note(), None);
    // The recording's own end finds nothing more to put back.
    stop(&rm, &mic);
    assert_eq!(level.sets(), vec![set(MIC, &[0.75]), set(MIC, &[0.27])]);
}

// Criterion 3: somebody else's change wins.

#[test]
fn a_level_changed_by_somebody_else_while_recording_stays() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27]);
    let rm = manager(&mic, &level);
    start_raised(&rm);
    level.change(MIC, &[0.5]);
    stop(&rm, &mic);
    assert_eq!(level.levels(MIC), Some(vec![0.5]));
    assert_eq!(level.sets(), vec![set(MIC, &[0.75])]);
    assert_eq!(level.note(), None);
}

// Criterion 4: the app died while recording.

fn left_raised() -> Raised {
    Raised {
        device: MIC.to_string(),
        before: vec![0.27],
        set: vec![0.75],
    }
}

#[test]
fn a_level_a_dead_run_raised_goes_back_at_the_next_start_once() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.75]);
    level.leave_note(&left_raised());
    let rm = manager(&mic, &level);
    rm.settle_input_level();
    assert_eq!(level.levels(MIC), Some(vec![0.27]));
    assert_eq!(level.note(), None);
    drop(rm);

    level.change(MIC, &[0.75]);
    let again = manager(&mic, &level);
    again.settle_input_level();
    assert_eq!(level.sets(), vec![set(MIC, &[0.27])], "once");
    assert_eq!(level.levels(MIC), Some(vec![0.75]));
}

#[test]
fn a_level_a_dead_run_raised_and_somebody_changed_stays_at_the_next_start() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.6]);
    level.leave_note(&left_raised());
    let rm = manager(&mic, &level);
    rm.settle_input_level();
    assert_eq!(level.levels(MIC), Some(vec![0.6]));
    assert_eq!(level.sets(), vec![]);
    assert_eq!(level.note(), None, "nothing left to put back");
}

#[test]
fn a_note_whose_device_is_away_at_the_start_waits_for_it() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::default();
    level.leave_note(&left_raised());
    let rm = manager(&mic, &level);
    rm.settle_input_level();
    assert_eq!(level.note(), Some(left_raised().to_text()), "kept");
    // Plugged in again, still raised: the next recording's raise puts it
    // back first and raises from what it was before.
    level.change(MIC, &[0.75]);
    start_raised(&rm);
    stop(&rm, &mic);
    assert_eq!(level.levels(MIC), Some(vec![0.27]));
    assert_eq!(level.note(), None);
}

#[test]
fn a_device_unplugged_while_raised_keeps_its_note_through_another_devices_raise() {
    let level = FakeLevel::with("usb-7", &[0.27]);
    level.change("built-in", &[0.3]);
    let mut keeper = LevelKeeper::new(&level.host());
    keeper.recover();
    keeper.raise("usb-7");
    assert_eq!(level.levels("usb-7"), Some(vec![0.75]));
    // The headset goes while the dictation runs; it ends without it.
    level.unplug("usb-7");
    keeper.put_back();
    // The next dictations record from the built-in microphone.
    keeper.raise("built-in");
    assert_eq!(level.levels("built-in"), Some(vec![0.75]));
    keeper.put_back();
    assert_eq!(level.levels("built-in"), Some(vec![0.3]));
    drop(keeper);

    // The headset is back, as raised as it went, and the app starts again.
    level.change("usb-7", &[0.75]);
    let mut again = LevelKeeper::new(&level.host());
    again.recover();
    assert_eq!(level.levels("usb-7"), Some(vec![0.27]));
    assert_eq!(level.levels("built-in"), Some(vec![0.3]));
    assert_eq!(level.note(), None);
}

#[test]
fn a_device_with_coarse_steps_gets_its_level_back() {
    let mic = fake_microphone::mic();
    // Seven steps, as an ALSA control of 0 to 7 or a USB microphone has:
    // 75 % lands on 5/7, more than 1 % below it.
    let level = FakeLevel::with(MIC, &[2.0 / 7.0]);
    level.round_to_steps(7);
    let rm = manager(&mic, &level);
    start_raised(&rm);
    assert_eq!(level.levels(MIC), Some(vec![5.0 / 7.0]));
    stop(&rm, &mic);
    assert_eq!(level.levels(MIC), Some(vec![2.0 / 7.0]));
    assert_eq!(level.note(), None);
}

#[test]
fn a_coarse_device_that_lands_no_higher_is_not_noted_as_raised() {
    // Three steps: 75 % lands on 2/3, below the 0.7 it had, so nothing
    // counts as raised and nothing is put back.
    let level = FakeLevel::with("coarse", &[0.7]);
    level.round_to_steps(3);
    let mut keeper = LevelKeeper::new(&level.host());
    keeper.raise("coarse");
    assert_eq!(level.note(), None);
    let sets = level.sets().len();
    keeper.put_back();
    assert_eq!(level.sets().len(), sets);
    assert_eq!(level.note(), None);
}

#[test]
fn a_device_back_before_the_next_raise_gets_its_level_back_then() {
    let level = FakeLevel::with("usb-7", &[0.27]);
    level.change("built-in", &[0.3]);
    let mut keeper = LevelKeeper::new(&level.host());
    keeper.raise("usb-7");
    level.unplug("usb-7");
    keeper.put_back();
    level.change("usb-7", &[0.75]);
    keeper.raise("built-in");
    assert_eq!(level.levels("usb-7"), Some(vec![0.27]));
    keeper.put_back();
    assert_eq!(level.levels("built-in"), Some(vec![0.3]));
    assert_eq!(level.note(), None);
}

#[test]
fn a_put_back_that_fails_keeps_the_note_for_the_next_start() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27]);
    let rm = manager(&mic, &level);
    start_raised(&rm);
    level.fail_sets();
    stop(&rm, &mic);
    assert_eq!(level.levels(MIC), Some(vec![0.75]));
    assert_eq!(level.note(), Some(left_raised().to_text()), "kept");
    drop(rm);

    level.let_sets_through();
    let again = manager(&mic, &level);
    again.settle_input_level();
    assert_eq!(level.levels(MIC), Some(vec![0.27]));
    assert_eq!(level.note(), None);
}

// Criterion 5: recordings in a row.

#[test]
fn two_recordings_in_a_row_end_at_27() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27]);
    let rm = manager(&mic, &level);
    for _ in 0..2 {
        // No waiting for the level in between.
        let readiness = rm
            .try_start_recording("transcribe", VadPolicy::Disabled, None)
            .expect("the recording starts");
        rm.raise_input_level(readiness.generation());
        fake_microphone::play(&mic, &fake_microphone::speech(24_000));
        assert!(fake_microphone::stop(&rm, &mic, "transcribe").is_some());
    }
    rm.settle_input_level();
    assert_eq!(level.levels(MIC), Some(vec![0.27]));
    assert_eq!(
        level.sets(),
        vec![
            set(MIC, &[0.75]),
            set(MIC, &[0.27]),
            set(MIC, &[0.75]),
            set(MIC, &[0.27]),
        ]
    );
}

#[test]
fn a_second_raise_of_the_same_recording_keeps_the_level_before() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27]);
    let rm = manager(&mic, &level);
    let readiness = rm
        .try_start_recording("transcribe", VadPolicy::Disabled, None)
        .expect("the recording starts");
    rm.raise_input_level(readiness.generation());
    rm.raise_input_level(readiness.generation());
    stop(&rm, &mic);
    assert_eq!(level.levels(MIC), Some(vec![0.27]));
}

#[test]
fn a_second_recording_while_one_runs_is_refused_and_the_level_ends_at_27() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27]);
    let rm = manager(&mic, &level);
    start_raised(&rm);
    assert!(rm
        .try_start_recording("transcribe", VadPolicy::Disabled, None)
        .is_err());
    stop(&rm, &mic);
    assert_eq!(level.levels(MIC), Some(vec![0.27]));
}

#[test]
fn a_spoken_instruction_keeps_the_raised_level_until_the_recording_ends() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27]);
    let rm = manager(&mic, &level);
    start_raised(&rm);
    fake_microphone::play(&mic, &fake_microphone::speech(24_000));
    assert!(rm.split_recording("transcribe").is_some());
    rm.settle_input_level();
    assert_eq!(level.levels(MIC), Some(vec![0.75]), "the instruction too");
    stop(&rm, &mic);
    assert_eq!(level.levels(MIC), Some(vec![0.27]));
}

// Criterion 6: a level per channel.

#[test]
fn each_channel_gets_its_own_level_back() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27, 0.9, 0.5]);
    let rm = manager(&mic, &level);
    start_raised(&rm);
    assert_eq!(level.levels(MIC), Some(vec![0.75, 0.9, 0.75]));
    stop(&rm, &mic);
    assert_eq!(level.levels(MIC), Some(vec![0.27, 0.9, 0.5]));
}

// The microphone recorded from, and one without a level.

#[test]
fn the_level_raised_is_the_recorded_microphones_not_the_defaults() {
    let (microphones, _, usb) = built_in_and_usb();
    let level = FakeLevel::with("built-in", &[0.27]);
    level.change("usb-7", &[0.3]);
    let rm = microphones.manager_with_level(selecting(Some(USB)), &level);
    start_raised(&rm);
    stop(&rm, &usb);
    assert_eq!(
        level.sets(),
        vec![set("usb-7", &[0.75]), set("usb-7", &[0.3])]
    );
    assert_eq!(level.levels("built-in"), Some(vec![0.27]));
}

#[test]
fn a_microphone_without_a_level_is_left_alone() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::default();
    let rm = manager(&mic, &level);
    start_raised(&rm);
    stop(&rm, &mic);
    assert_eq!(level.calls(), vec![read(MIC)]);
    assert_eq!(level.note(), None);
}

#[test]
fn a_level_that_cannot_be_set_leaves_no_note() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27]);
    level.fail_sets();
    let rm = manager(&mic, &level);
    start_raised(&rm);
    assert_eq!(level.note(), None);
    stop(&rm, &mic);
    assert_eq!(level.sets(), vec![set(MIC, &[0.75])], "nothing to put back");
    assert_eq!(level.levels(MIC), Some(vec![0.27]));
}

// Point 6: the first words don't wait for the level.

#[test]
fn a_slow_device_delays_neither_the_start_nor_the_end_of_a_recording() {
    let mic = fake_microphone::mic();
    let level = FakeLevel::with(MIC, &[0.27]);
    // A raise reads, sets and reads again: 900 ms on this device.
    level.answer_after(Duration::from_millis(300));
    let rm = manager(&mic, &level);
    let started = Instant::now();
    let readiness = rm
        .try_start_recording("transcribe", VadPolicy::Disabled, None)
        .expect("the recording starts");
    rm.raise_input_level(readiness.generation());
    let speech = fake_microphone::speech(24_000);
    fake_microphone::play(&mic, &speech);
    assert!(readiness.wait(), "the first audio comes");
    let start = started.elapsed();
    assert!(
        start < Duration::from_millis(250),
        "the start took {start:?}"
    );

    let stopping = Instant::now();
    // Every sample before and after the raise is in the recording, as sent.
    assert_eq!(fake_microphone::stop(&rm, &mic, "transcribe"), Some(speech));
    let stop = stopping.elapsed();
    assert!(stop < Duration::from_millis(250), "the stop took {stop:?}");
    rm.settle_input_level();
    assert_eq!(level.levels(MIC), Some(vec![0.27]));
}
