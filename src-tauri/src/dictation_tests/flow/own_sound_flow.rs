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
/// model makes [`INVENTED`] up of whatever it gets, ended with `end`, the
/// transcription through `server` where one is named. Its ports.
fn ordinary_script(
    recording: Recording,
    of_sound: Option<usize>,
    said: &str,
    server: Option<danywhere_core::history_versions::StepServer>,
) -> Script {
    Script {
        recording: Some(recording),
        transcription: Ok(said.to_string()),
        own_sound_voice: of_sound
            .map(|of_sound| vec![(SoundType::Start, of_sound)])
            .unwrap_or_default(),
        server,
        ..Script::default()
    }
}

/// [`ordinary_script`] ended by tapping the start shortcut again, with the
/// model here. Its ports and events.
fn dictation_alone(recording: Recording, of_sound: Option<usize>) -> (FakePorts, Vec<Event>) {
    let ports = FakePorts::new(ordinary_script(recording, of_sound, INVENTED, None));
    finish(&ports, snapshot_with(get_default_settings()));
    let events = ports.take_events();
    (ports, events)
}

fn transcribed(events: &[Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Event::Transcribe { .. }))
}

/// How an ordinary dictation ends: tapped (the start shortcut again) and
/// held (its hold shortcut released).
fn ends(settings: &AppSettings) -> [(&'static str, EndChoice); 2] {
    [
        ("tapped", EndChoice::Start(FACTORY_START_ID.to_string())),
        ("held", EndChoice::Held(settings.hold_keys[0].id.clone())),
    ]
}

/// The ways it is transcribed: here, and through a server.
fn ways() -> [(
    &'static str,
    Option<danywhere_core::history_versions::StepServer>,
); 2] {
    [
        ("here", None),
        (
            "server",
            Some(danywhere_core::history_versions::StepServer::ran(Some(
                "Büro".to_string(),
            ))),
        ),
    ]
}

/// An ordinary dictation in which nothing but the start sound was heard,
/// held and tapped, here and through a server: nothing is transcribed and
/// nothing goes in, as after a dictation in which nothing was said; what
/// was sent ahead while it ran is dropped, and the recording stays in
/// History with no text. It is asked as an ordinary dictation.
#[test]
fn the_start_sound_alone_in_a_dictation_puts_nothing_in() {
    let settings = get_default_settings();
    for (end_name, end) in ends(&settings) {
        for (way, server) in ways() {
            let case = format!("{end_name}, {way}");
            let ports = FakePorts::new(ordinary_script(
                section_with_voice(PAUSE, SOUND_FRAMES),
                Some(SOUND_MS),
                INVENTED,
                server,
            ));
            finish(&ports, snapshot_of(settings.clone(), None, end.clone()));
            let events = ports.take_events();
            assert!(!transcribed(&events), "{case}: {events:?}");
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event, Event::CancelStream)),
                "{case}: what went ahead is dropped: {events:?}"
            );
            assert!(pasted(&events).is_empty(), "{case}: {events:?}");
            assert_eq!(
                ports.own_sound_places(),
                [danywhere_core::dictation_flow::ports::OwnSoundPlace::Dictation],
                "{case}"
            );
            let entries = ports.entries();
            assert_eq!(entries.len(), 1, "{case}: the recording stays");
            assert_eq!(entries[0].transcription_text, "", "{case}");
            assert!(
                entries[0]
                    .dictation
                    .as_ref()
                    .is_some_and(|record| record.not_transcribed),
                "{case}: History says that nothing was transcribed"
            );
        }
    }
}

/// What a server got of such a dictation while it ran (its preview, a
/// piece sent while it was spoken) stays said in History, although
/// nothing was transcribed.
#[test]
fn what_went_ahead_to_a_server_stays_said_in_history() {
    let ports = FakePorts::new(Script {
        sent_ahead: Some(danywhere_core::history_versions::StepServer::ran(Some(
            "Büro".to_string(),
        ))),
        ..ordinary_script(
            section_with_voice(PAUSE, SOUND_FRAMES),
            Some(SOUND_MS),
            INVENTED,
            None,
        )
    });
    finish(&ports, snapshot_with(get_default_settings()));
    let events = ports.take_events();
    assert!(!transcribed(&events), "{events:?}");
    let entry = &ports.entries()[0];
    let named: Vec<_> = entry
        .versions
        .iter()
        .flat_map(|version| version.steps.iter())
        .filter_map(|step| step.server.as_ref())
        .filter(|server| server.sent)
        .map(|server| server.name.clone())
        .chain(
            entry
                .recording_servers
                .iter()
                .map(|server| server.name.clone()),
        )
        .collect();
    assert_eq!(named, [Some("Büro".to_string())], "{entry:?}");
}

/// Text and context pieces that wait while such a dictation ends: the same
/// as after a dictation in which the detector heard nothing at all: no
/// piece goes in or out, and every one stays enabled in the collection.
#[test]
fn the_start_sound_alone_leaves_the_pieces_as_a_dictation_without_sound_does() {
    let settings = get_default_settings();
    let outcome = |recording: Recording, end: EndChoice| {
        let dir = tempfile::tempdir().unwrap();
        let collection = collection_with(
            dir.path(),
            &[
                (MAIL, Role::Text, BEGAN - 5_000),
                (CONTEXT_MAIL, Role::Context, BEGAN - 4_000),
            ],
        );
        let (url, requests) = llm_server(vec![("200 OK", REPLY)]);
        let ports = FakePorts::new(ordinary_script(recording, Some(SOUND_MS), INVENTED, None))
            .with_collection(collection.clone());
        finish(
            &ports,
            taking(at(&url, settings.clone()), end, collection.as_ref()),
        );
        let request = requests.recv_timeout(Duration::from_millis(300)).is_ok();
        let events = ports.take_events();
        (
            request,
            pasted(&events),
            left(&collection, Role::Text),
            left(&collection, Role::Context),
            ports.pieces_over().iter().any(|outcome| outcome.disables()),
        )
    };
    for (end_name, end) in ends(&settings) {
        let nothing_heard = outcome(
            Recording {
                samples: Vec::new(),
                ..silent()
            },
            end.clone(),
        );
        assert_eq!(
            nothing_heard,
            (
                false,
                vec![],
                vec![MAIL.to_string()],
                vec![CONTEXT_MAIL.to_string()],
                false
            ),
            "{end_name}: today, nothing heard"
        );
        let only_sound = outcome(section_with_voice(PAUSE, SOUND_FRAMES), end);
        assert_eq!(only_sound, nothing_heard, "{end_name}");
    }
}

/// A word said before, into or after the start sound leaves voice of its
/// own beside it ("Ja.": 134 ms and more once the sound is out): it is
/// transcribed and goes in, held and tapped, here and through a server.
#[test]
fn a_word_beside_the_start_sound_in_a_dictation_goes_in() {
    let settings = get_default_settings();
    for left_ms in [134, 144, 208] {
        for (end_name, end) in ends(&settings) {
            for (way, server) in ways() {
                let case = format!("{left_ms} ms left, {end_name}, {way}");
                let ports = FakePorts::new(ordinary_script(
                    section_with_voice(PAUSE, SOUND_FRAMES),
                    Some(SOUND_MS - left_ms),
                    "Ja.",
                    server,
                ));
                finish(&ports, snapshot_of(settings.clone(), None, end.clone()));
                let events = ports.take_events();
                assert!(transcribed(&events), "{case}: {events:?}");
                assert_eq!(pasted(&events), ["Ja."], "{case}");
            }
        }
    }
}

/// Where the sound can't be taken out the detector's word stands, as
/// before: sounds switched off (its length unknown), a sound of the
/// person's own or "Pop" that wasn't found in the section (`None`), or one
/// that accounts for none of the voice (a short word with the sound
/// elsewhere).
#[test]
fn without_the_start_sound_to_take_out_a_dictation_is_transcribed() {
    for (case, of_sound, sound_ms) in [
        ("sounds off", Some(SOUND_MS), None),
        ("not found", None, Some(520)),
        ("accounts for none", Some(0), Some(520)),
    ] {
        let ports = FakePorts::new(Script {
            own_sound_ms: sound_ms,
            ..ordinary_script(section_with_voice(PAUSE, 9), of_sound, "Ja.", None)
        });
        finish(&ports, snapshot_with(get_default_settings()));
        let events = ports.take_events();
        assert!(transcribed(&events), "{case}: {events:?}");
        assert_eq!(pasted(&events), ["Ja."], "{case}");
    }
}

/// A dictation with more voice than the sound, its echo and a word can
/// hold isn't looked at, and one without voice activity detection
/// (`NotJudged`) neither: both are transcribed as before.
#[test]
fn a_long_dictation_and_one_without_the_detector_arent_looked_at() {
    for recording in [
        section_with_voice(10 * 16_000, 375),
        super::pause_before_instruction_flow::section(PAUSE, SOUND_FRAMES, true),
    ] {
        let (ports, events) = dictation_alone(recording, Some(SOUND_MS));
        assert!(transcribed(&events), "{events:?}");
        assert_eq!(pasted(&events), [INVENTED]);
        assert_eq!(ports.own_sound_asked(), 0);
    }
}

/// Dictations one after the other: none inherits the answer of the one
/// before. The sound alone, then "Ja." with voice of its own, then the
/// sound alone again, then "Ja." again.
#[test]
fn dictations_one_after_the_other_each_have_their_own_answer() {
    let ports = FakePorts::new(Script::default());
    for (only_sound, of_sound) in [
        (true, SOUND_MS),
        (false, SOUND_MS - 208),
        (true, SOUND_MS),
        (false, SOUND_MS - 208),
    ] {
        ports.set_script(ordinary_script(
            section_with_voice(PAUSE, SOUND_FRAMES),
            Some(of_sound),
            "Ja.",
            None,
        ));
        finish(&ports, snapshot_with(get_default_settings()));
        let events = ports.take_events();
        assert_eq!(transcribed(&events), !only_sound, "{events:?}");
        let expected: &[&str] = if only_sound { &[] } else { &["Ja."] };
        assert_eq!(pasted(&events), expected);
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
