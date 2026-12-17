//! DanyWhere: the app's own sounds from the loudspeaker (2026-12-17). He
//! started a dictation, pressed the instruction key at once and said
//! "Und jetzt auf Italienisch."; nothing was said before the key, but the
//! microphone heard the start sound, the detector took it for 600 ms of
//! voice, and Whisper made two words up from it, which went in instead of
//! the disabled text's translation. Here the detector's voice is that of
//! the sound (`section_with_voice`), and how much of it the sound accounts
//! for is the port's answer (`Script::own_sound_voice`).

use super::pause_before_instruction_flow::{section_with_voice, INVENTED, PAUSE};
use super::*;
use danywhere_core::sound_type::SoundType;

/// What he said after the instruction's key.
const TRANSLATE: &str = "und jetzt auf Italienisch";

/// 640 ms of "voice": the start sound as the detector heard it.
const SOUND_FRAMES: usize = 40;
const SOUND_MS: usize = 640;

/// The instruction after a section that held only the start sound, with
/// `left_ms` of voice left once it is taken out, on `collection`.
fn after_the_start_sound(
    collection: &Arc<ContextCollection>,
    left_ms: usize,
    dictated: &str,
) -> (FakePorts, String) {
    let (ports, request) = instruction_beside_own_sounds(
        collection.clone(),
        (section_with_voice(PAUSE, SOUND_FRAMES), tone(8_000)),
        vec![(SoundType::Start, SOUND_MS - left_ms)],
        dictated,
        TRANSLATE,
        POLISHED,
        None,
    );
    (ports, request.expect("a request"))
}

fn text_transcribed(events: &[Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Event::TranscribeTextSection { .. }))
}

/// His dictation: the text worked on before is disabled, the section
/// before the key holds only the start sound. It is a pause: nothing of
/// it is transcribed or goes in, and the instruction works on the
/// disabled text again.
#[test]
fn the_start_sound_alone_before_the_key_is_a_pause_and_the_disabled_text_goes_along() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(MAIL, Role::Text, BEGAN - 5_000)]);
    // The first instruction on the mail: it goes in and is disabled.
    let (ports, _) = after_the_start_sound(&collection, 0, INVENTED);
    assert_eq!(pasted(&ports.take_events()), [TRANSLATED]);

    let (ports, request) = after_the_start_sound(&collection, 0, INVENTED);
    assert!(
        request.contains(MAIL),
        "the disabled text goes along: {request}"
    );
    assert!(
        request.contains("name=\"last_text\""),
        "as the text worked on last: {request}"
    );
    assert!(!request.contains(INVENTED), "no made-up word: {request}");
    let events = ports.take_events();
    assert!(!text_transcribed(&events), "{events:?}");
    assert_eq!(pasted(&events), [TRANSLATED]);
    assert_eq!(ports.entries()[0].transcription_text, "");
}

/// A word said into the start sound ("Ja.", 208 ms of voice left once the
/// sound is out) is a dictation, as without the sound; so is a quiet one
/// the detector heard for 160 ms alone and of which 144 ms are left.
#[test]
fn a_word_said_into_the_start_sound_stays_a_dictation() {
    for (word, left_ms) in [("Ja.", 208), ("Danke.", 400), ("Ja.", 144), ("Ja.", 134)] {
        let dir = tempfile::tempdir().unwrap();
        let collection = collection_with(dir.path(), &[]);
        let (ports, request) = after_the_start_sound(&collection, left_ms, word);
        assert!(request.contains(word), "{word} {left_ms}: {request}");
        assert_eq!(ports.entries()[0].transcription_text, word);
    }
}

/// Just under the least voice of a word beside the sound once the sound is
/// out: a pause, as a click without the sound is. The start sound alone
/// left at most 128 ms with a strong echo.
#[test]
fn less_voice_than_a_word_left_beside_the_start_sound_is_a_pause() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[]);
    let (ports, request) = after_the_start_sound(&collection, 133, INVENTED);
    assert!(!request.contains(INVENTED), "{request}");
    assert!(!text_transcribed(&ports.take_events()));
}

/// Sounds off, a file that can't be read: nothing to take out (`None`),
/// and the detector's word stands, as before.
#[test]
fn without_an_own_sound_to_take_out_the_detectors_voice_stands() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[]);
    let (ports, request) = instruction_beside_own_sounds(
        collection.clone(),
        (section_with_voice(PAUSE, SOUND_FRAMES), tone(8_000)),
        vec![(SoundType::Instruction, SOUND_MS)],
        "Ja.",
        TRANSLATE,
        POLISHED,
        None,
    );
    assert!(request.expect("a request").contains("Ja."));
    assert!(text_transcribed(&ports.take_events()));
}

/// After the key only the instruction's own sound was heard, nothing said:
/// no instruction is transcribed, so none is made up, and the dictation
/// before it goes in as dictated.
#[test]
fn the_instruction_sound_alone_after_the_key_is_no_instruction() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[]);
    let (ports, request) = instruction_beside_own_sounds(
        collection.clone(),
        (
            section_with_voice(PAUSE, 60),
            section_with_voice(PAUSE, SOUND_FRAMES),
        ),
        vec![(SoundType::Instruction, SOUND_MS)],
        "Hallo Welt",
        INVENTED,
        POLISHED,
        None,
    );
    if let Some(request) = request {
        assert!(
            !request.contains(INVENTED),
            "no made-up instruction: {request}"
        );
    }
    let events = ports.take_events();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::TranscribeInstruction { .. })),
        "{events:?}"
    );
    assert!(
        !pasted(&events).iter().any(|text| text.contains(INVENTED)),
        "{events:?}"
    );
}

/// An instruction said into the instruction's sound stays one.
#[test]
fn an_instruction_said_into_its_sound_stays_one() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[]);
    let (_, request) = instruction_beside_own_sounds(
        collection.clone(),
        (
            section_with_voice(PAUSE, 60),
            section_with_voice(PAUSE, SOUND_FRAMES),
        ),
        // 340 ms of voice left once the sound is out.
        vec![(SoundType::Instruction, 300)],
        "Hallo Welt",
        TRANSLATE,
        POLISHED,
        None,
    );
    assert!(request.expect("a request").contains(TRANSLATE));
}

/// A dictation without an instruction, `recording` its whole recording,
/// with `of_sound` ms of its voice the start sound accounts for, where the
/// model makes [`INVENTED`] up of whatever it gets. Its events.
fn dictation_alone(recording: Recording, of_sound: Option<usize>) -> (FakePorts, Vec<Event>) {
    let ports = FakePorts::new(Script {
        recording: Some(recording),
        transcription: Ok(INVENTED.to_string()),
        own_sound_voice: of_sound
            .map(|of_sound| vec![(SoundType::Start, of_sound)])
            .unwrap_or_default(),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    let events = ports.take_events();
    (ports, events)
}

fn transcribed(events: &[Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Event::Transcribe { .. }))
}

/// A dictation without an instruction's key is as it was: the start
/// sound isn't looked for in it, whatever the detector heard (a word, only
/// the sound, a long dictation), and it is transcribed.
#[test]
fn a_dictation_without_an_instruction_is_transcribed_as_before() {
    for recording in [
        section_with_voice(PAUSE, SOUND_FRAMES),
        section_with_voice(10 * 16_000, 375),
    ] {
        let (ports, events) = dictation_alone(recording, Some(SOUND_MS));
        assert!(transcribed(&events), "{events:?}");
        assert_eq!(ports.own_sound_asked(), 0);
    }
}

/// A section in which the detector heard nothing.
fn silent() -> Recording {
    Recording {
        samples: vec![0.0; 8_000],
        input_silent: false,
        speech: false,
        timeline: Default::default(),
    }
}

/// Started, the instruction's key pressed at once, nothing said, ended:
/// before the key only the start sound, after it only the instruction's
/// sound or nothing at all. Both sections are a pause: nothing is
/// transcribed, no model makes a word up, nothing goes in.
#[test]
fn the_start_sound_then_nothing_after_the_key_puts_nothing_in() {
    for (after_key, of_instruction) in [
        (section_with_voice(PAUSE, SOUND_FRAMES), Some(SOUND_MS)),
        (silent(), None),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let collection = collection_with(dir.path(), &[]);
        let mut own_sound_voice = vec![(SoundType::Start, SOUND_MS)];
        own_sound_voice.extend(of_instruction.map(|ms| (SoundType::Instruction, ms)));
        let (ports, request) = instruction_beside_own_sounds(
            collection,
            (section_with_voice(PAUSE, SOUND_FRAMES), after_key),
            own_sound_voice,
            INVENTED,
            INVENTED,
            POLISHED,
            None,
        );
        assert!(request.is_none(), "no request: {request:?}");
        let events = ports.take_events();
        assert!(!text_transcribed(&events), "{events:?}");
        assert!(!transcribed(&events), "{events:?}");
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::TranscribeInstruction { .. })),
            "{events:?}"
        );
        assert!(pasted(&events).is_empty(), "{events:?}");
        assert!(
            ports
                .entries()
                .iter()
                .all(|entry| !entry.transcription_text.contains(INVENTED)),
            "no made-up word in History"
        );
    }
}

/// The detector heard more voice than any sound with its echo can account
/// for (`ports::could_be_only_own_sound`): the section holds speech
/// whatever the sound did, and it isn't looked for, neither before nor
/// after an instruction's key.
#[test]
fn a_section_with_more_voice_than_the_sound_can_hold_isnt_looked_at() {
    // Six seconds of voice in ten.
    let long = || section_with_voice(10 * 16_000, 375);
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[]);
    let (ports, request) = instruction_beside_own_sounds(
        collection,
        (long(), long()),
        vec![
            (SoundType::Start, SOUND_MS),
            (SoundType::Instruction, SOUND_MS),
        ],
        "Hallo Welt",
        TRANSLATE,
        POLISHED,
        None,
    );
    assert!(request.expect("a request").contains(TRANSLATE));
    assert_eq!(
        ports.own_sound_asked(),
        0,
        "both sections of an instruction"
    );
}

/// A short word right before the key that the detector heard for less
/// than [`LEAST_VOICE_MS`](danywhere_core::dictation_flow::ports::LEAST_VOICE_MS),
/// no sound in it, and nothing after the key: the section is the
/// dictation, transcribed as before.
#[test]
fn a_short_word_without_the_sound_and_nothing_after_the_key_is_still_the_dictation() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[]);
    let (ports, _) = instruction_beside_own_sounds(
        collection,
        (section_with_voice(PAUSE, 4), silent()),
        vec![(SoundType::Start, 0)],
        "leise gesagt",
        "",
        POLISHED,
        None,
    );
    let entries = ports.entries();
    assert_eq!(entries.len(), 1, "an entry");
    assert_eq!(entries[0].transcription_text, "leise gesagt");
}
