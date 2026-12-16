//! DanyWhere: audio the platform lost before the recorder got it. The fake
//! microphone plays a device: 10 ms blocks at their moments, measured from
//! the start, so a block held up comes as soon as it can and the ones after
//! it catch up, as a device's buffer does. Lost audio is time that passes
//! without its samples, as Core Audio skips time after an overload.

use super::*;
use std::time::Instant;

const BINDING: &str = "transcribe";
/// 10 ms at 16 kHz.
const BLOCK: usize = 160;

/// Plays `before` ms, loses `lost` ms (their time passes, their samples
/// never come), plays `after` ms, and stops. What the stop gave back.
fn record_losing(
    rm: &AudioRecordingManager,
    mic: &FakeMic,
    before: u64,
    lost: u64,
    after: u64,
) -> Vec<f32> {
    rm.try_start_recording(BINDING, VadPolicy::Disabled, None)
        .expect("the recording starts");
    let started = Instant::now();
    let mut played = 0;
    for block in 0..(before + lost + after) / 10 {
        let at_ms = block * 10;
        if (before..before + lost).contains(&at_ms) {
            continue;
        }
        let due = started + Duration::from_millis(at_ms + 10);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        assert!(mic.push(&[0.25; BLOCK]), "the fake microphone is streaming");
        played += BLOCK;
    }
    let samples = fake_microphone::stop(rm, mic, BINDING).expect("the recording");
    assert_eq!(samples.len(), played, "every sample played was kept");
    samples
}

#[test]
fn audio_lost_in_the_middle_is_told_where_and_how_long() {
    let mic = fake_microphone::mic();
    let rm = fake_microphone::manager(&mic, fake_microphone::settings());

    record_losing(&rm, &mic, 1500, 300, 1000);

    let gaps = rm.last_arrival_gaps();
    assert_eq!(gaps.len(), 1, "one place: {gaps:?}");
    let (after, missing) = (gaps[0].after.as_millis(), gaps[0].missing.as_millis());
    assert!(
        (1440..=1520).contains(&after),
        "after 1.5 s of audio: {after} ms"
    );
    assert!(
        (270..=330).contains(&missing),
        "300 ms missing: {missing} ms"
    );
}

#[test]
fn a_recording_that_lost_nothing_tells_nothing() {
    let mic = fake_microphone::mic();
    let rm = fake_microphone::manager(&mic, fake_microphone::settings());

    record_losing(&rm, &mic, 1500, 0, 1000);

    assert_eq!(rm.last_arrival_gaps(), vec![]);
}

#[test]
fn audio_held_up_and_handed_over_late_is_not_lost() {
    // The delivery side waits for 400 ms, then all of it comes at once:
    // late, but nothing is missing.
    let mic = fake_microphone::mic();
    let rm = fake_microphone::manager(&mic, fake_microphone::settings());
    rm.try_start_recording(BINDING, VadPolicy::Disabled, None)
        .expect("the recording starts");
    let started = Instant::now();
    for block in 0..250u64 {
        if block == 100 {
            std::thread::sleep(Duration::from_millis(400));
        }
        let due = started + Duration::from_millis(block * 10 + 10);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        assert!(mic.push(&[0.25; BLOCK]));
    }
    fake_microphone::stop(&rm, &mic, BINDING).expect("the recording");

    assert_eq!(rm.last_arrival_gaps(), vec![]);
}
