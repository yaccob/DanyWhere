//! DanyWhere: the instruction's key pressed shortly after the start sound
//! (2026-12-17). Text collected, a dictation started, the start sound
//! heard, the key about 300 ms after the sound's end, nothing said; a short
//! noise beside the sound left 176 ms of voice outside its bands, which the
//! rule of the sound's bands took for a word, and Whisper wrote "The End".
//! By time the section is empty (`after_start_sound`), whatever it sounds
//! like. Here the sound's rule counts the section as said
//! ([`SAID_BY_THE_BANDS`]), and the fake model makes [`INVENTED`] up of it.

use super::pause_before_instruction_flow::{section, section_with_voice, INVENTED};
use super::*;
use danywhere_core::dictation_flow::after_start_sound::StartSound;
use danywhere_core::sound_type::SoundType;

/// What was said after the key.
const TRANSLATE: &str = "und jetzt auf Italienisch";

/// The section before the key: 1073 ms, of which the detector heard
/// 480 ms (30 frames) as voice.
fn the_section() -> Recording {
    section_with_voice(17_168, 30)
}

/// Of the section's 480 ms of voice, the start sound accounts for 304:
/// 176 ms are left, more than a short word's 134, so the rule of the
/// sound's bands counts it as said.
const SAID_BY_THE_BANDS: usize = 304;

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// An instruction after `split`, with the start sound as `sound`, `length`
/// ms long, and the key pressed at `pressed_at`, on `collection`.
fn instruction_after(
    collection: &Arc<ContextCollection>,
    split: Recording,
    (sound, length): (StartSound, usize),
    pressed_at: Instant,
) -> (FakePorts, String) {
    let (ports, request) = instruction_with(
        collection.clone(),
        Script {
            split: Some(split),
            recording: Some(section_with_voice(AFTER_KEY, 120)),
            transcription: Ok(INVENTED.to_string()),
            instruction: Ok(TRANSLATE.to_string()),
            own_sound_voice: vec![(SoundType::Start, SAID_BY_THE_BANDS)],
            own_sound_ms: Some(length),
            start_sound: sound,
            ..Script::default()
        },
        pressed_at,
        POLISHED,
        None,
    );
    (ports, request.expect("a request"))
}

/// 4 s after the key, with more voice than any sound can account for, so
/// that the sound is looked for only before the key.
const AFTER_KEY: usize = 64_000;

/// The marimba's start sound, and how long it took from being asked for
/// to its end on the Mac it was measured on.
const LENGTH_MS: usize = 590;
const TOOK_MS: u64 = 770;

/// The sound asked for `took` ms before it ended at `ended`.
fn ended_at(ended: Instant, took: u64) -> StartSound {
    StartSound::Ended {
        asked: ended - ms(took),
        ended,
    }
}

/// [`the_section`] with the key `after` the start sound's end.
fn key_after_the_sound(
    collection: &Arc<ContextCollection>,
    after: Duration,
) -> (FakePorts, String) {
    let ended = Instant::now();
    instruction_after(
        collection,
        the_section(),
        (ended_at(ended, TOOK_MS), LENGTH_MS),
        ended + after,
    )
}

fn text_transcribed(events: &[Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Event::TranscribeTextSection { .. }))
}

/// Whether the section before the key was a pause: not transcribed, no
/// word made up of it in the request, nothing of it in History's text,
/// its entry kept.
fn was_a_pause(ports: &FakePorts, request: &str) -> bool {
    let events = ports.take_events();
    let entries = ports.entries();
    !text_transcribed(&events)
        && !request.contains(INVENTED)
        && entries.len() == 1
        && entries[0].transcription_text.is_empty()
}

/// The case seen: the key about 300 ms after the sound's end, a text piece
/// collected. The section is a pause without a look at it, and the
/// collected text goes along with the instruction.
#[test]
fn the_key_shortly_after_the_start_sound_finds_the_section_empty() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(MAIL, Role::Text, BEGAN - 5_000)]);
    let (ports, request) = key_after_the_sound(&collection, ms(303));
    assert_eq!(ports.own_sound_asked(), 0, "the sound isn't looked for");
    assert!(
        request.contains(MAIL),
        "the collected text goes along: {request}"
    );
    assert!(request.contains(TRANSLATE), "{request}");
    assert!(was_a_pause(&ports, &request), "{request}");
}

/// Up to and including the limit the section is empty; a millisecond
/// after it, the rule of the sound's bands decides, which counts it as
/// said here (as at the late start of 1978 ms).
#[test]
fn the_limit_is_eight_hundred_milliseconds_after_the_sounds_end() {
    for (after, empty) in [(799, true), (800, true), (801, false), (1_978, false)] {
        let dir = tempfile::tempdir().unwrap();
        let collection = collection_with(dir.path(), &[]);
        let (ports, request) = key_after_the_sound(&collection, ms(after));
        assert_eq!(
            ports.own_sound_asked(),
            usize::from(!empty),
            "{after} ms: the sound is looked for only after the limit"
        );
        assert_eq!(
            was_a_pause(&ports, &request),
            empty,
            "{after} ms: {request}"
        );
    }
}

/// The key while the sound still played: noted as playing at the cut, or
/// ended only after the press (the cut came later than the press).
#[test]
fn the_key_while_the_start_sound_plays_finds_the_section_empty() {
    let now = Instant::now();
    for sound in [
        StartSound::Playing {
            asked: now - ms(300),
        },
        ended_at(now + ms(40), TOOK_MS),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let collection = collection_with(dir.path(), &[]);
        let (ports, request) =
            instruction_after(&collection, the_section(), (sound, LENGTH_MS), now);
        assert!(was_a_pause(&ports, &request), "{sound:?}: {request}");
    }
}

/// An output device three seconds late: the person was speaking while it
/// woke up. A key while it played and one 300 ms after its end leave the
/// section to the rule of the sound's bands, which counts it as said.
#[test]
fn a_start_sound_three_seconds_late_leaves_a_dictation() {
    let asked = Instant::now();
    let ended = asked + ms(3_590);
    for (sound, pressed_at) in [
        (StartSound::Playing { asked }, asked + ms(2_000)),
        (StartSound::Ended { asked, ended }, asked + ms(2_000)),
        (StartSound::Ended { asked, ended }, ended + ms(300)),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let collection = collection_with(dir.path(), &[]);
        let (ports, request) =
            instruction_after(&collection, the_section(), (sound, LENGTH_MS), pressed_at);
        assert!(request.contains(INVENTED), "{sound:?}: {request}");
        assert!(!was_a_pause(&ports, &request), "{sound:?}");
    }
}

/// No start sound played (audio feedback off, no file, a device that
/// failed): nothing changes, the rule of the sound's bands decides.
#[test]
fn without_a_start_sound_the_time_decides_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[]);
    let (ports, request) = instruction_after(
        &collection,
        the_section(),
        (StartSound::NotPlayed, LENGTH_MS),
        Instant::now(),
    );
    assert!(request.contains(INVENTED), "said, as before: {request}");
    assert!(!was_a_pause(&ports, &request));
}

/// A longer sound of one's own counts with its own length: 1.5 s, asked
/// for 1.7 s before its end, the key 300 ms after it, is in time; the
/// same times with the marimba's length are a sound that came late.
#[test]
fn a_longer_own_sound_counts_with_its_own_length() {
    let ended = Instant::now();
    for (length, empty) in [(1_500, true), (LENGTH_MS, false)] {
        let dir = tempfile::tempdir().unwrap();
        let collection = collection_with(dir.path(), &[]);
        let (ports, request) = instruction_after(
            &collection,
            the_section(),
            (ended_at(ended, 1_700), length),
            ended + ms(300),
        );
        assert_eq!(
            was_a_pause(&ports, &request),
            empty,
            "{length} ms: {request}"
        );
    }
}

/// Without voice activity detection in the profile no detector judged the
/// section, and every pause went to the model: by time it is empty too.
#[test]
fn without_voice_activity_detection_the_time_decides_too() {
    let ended = Instant::now();
    for (after, empty) in [(300, true), (900, false)] {
        let dir = tempfile::tempdir().unwrap();
        let collection = collection_with(dir.path(), &[]);
        let (ports, request) = instruction_after(
            &collection,
            section(17_168, 30, true),
            (ended_at(ended, TOOK_MS), LENGTH_MS),
            ended + ms(after),
        );
        assert_eq!(
            was_a_pause(&ports, &request),
            empty,
            "{after} ms: {request}"
        );
    }
}

/// The instruction's own section keeps its rules: what was said after the
/// key is transcribed and worked with, however soon the key came.
#[test]
fn the_instructions_own_section_is_heard_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[]);
    let (ports, request) = key_after_the_sound(&collection, ms(100));
    assert!(request.contains(TRANSLATE), "{request}");
    let events = ports.take_events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::TranscribeInstruction { .. })),
        "{events:?}"
    );
}

/// An ordinary dictation, without an instruction's key, isn't judged by
/// time: a word in it goes in, however soon after the sound it ended.
#[test]
fn a_dictation_without_an_instruction_is_not_judged_by_time() {
    let ended = Instant::now();
    let ports = FakePorts::new(Script {
        recording: Some(section_with_voice(17_168, 60)),
        transcription: Ok("Hallo Welt".to_string()),
        start_sound: ended_at(ended, TOOK_MS),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    assert_eq!(pasted(&ports.take_events()), ["Hallo Welt"]);
}
