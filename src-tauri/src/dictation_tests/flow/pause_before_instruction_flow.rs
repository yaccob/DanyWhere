//! DanyWhere: a spoken instruction after a pause in which nothing was said
//! (2026-12-16): 1.3 s between the start and the instruction's key, out of
//! which Whisper made a word that the instruction then worked on, with the
//! text piece and alone. The fake model here makes a word up from whatever
//! it is given; the pause holds what the detector keeps around a noise, no
//! voice. And a spoken instruction with nothing at all to work on, which
//! asks the model as it always did (F5 i).

use super::*;

/// 16 ms of audio at 16 kHz: one frame of the voice activity detector
/// (Earshot's 256 samples).
const FRAME: usize = 256;

/// 1.3 s, the pause before his instruction's key.
pub(super) const PAUSE: usize = 20_800;

/// What the fake model makes up from a pause.
pub(super) const INVENTED: &str = "hello";

/// A letter the model writes for an instruction alone ("write a polite
/// no"), and what goes in then.
const LETTER: &str =
    r#"{"choices":[{"message":{"content":"Liebe Anna, leider kann ich am Freitag nicht."}}]}"#;
const LETTER_TEXT: &str = "Liebe Anna, leider kann ich am Freitag nicht.";

/// An answer without a text.
const NOTHING: &str = r#"{"choices":[{"message":{"content":""}}]}"#;

/// A text section of `len` samples in which the detector heard a voice in
/// `voiced` frames at its middle, and in none of the others.
pub(super) fn section_with_voice(len: usize, voiced: usize) -> Recording {
    section(len, voiced, false)
}

/// [`section_with_voice`], with `by_level`: no detector ran (voice activity
/// detection off), and only the frames' level was noted.
pub(super) fn section(len: usize, voiced: usize, by_level: bool) -> Recording {
    let mut timeline = danywhere_core::piece_cuts::Timeline::default();
    let voice_from = len / 2;
    let mut at = 0;
    while at < len {
        let end = (at + FRAME).min(len);
        let voiced_here = at >= voice_from && at < voice_from + voiced * FRAME;
        timeline.note(BEGAN + (at / 16) as i64, at);
        if by_level {
            timeline.note_kept_by_level(at..end, voiced_here);
        } else {
            timeline.note_kept(at..end, voiced_here);
        }
        at = end;
    }
    Recording {
        samples: vec![0.01; len],
        input_silent: false,
        speech: by_level || voiced > 0,
        timeline,
    }
}

/// The notice's reason, of the last notice raised.
fn reason_of(events: &[Event]) -> Option<String> {
    let notice = raised(events).pop()?;
    if notice.code != NoticeCode::InstructionGaveNoText {
        return None;
    }
    let detail: serde_json::Value = serde_json::from_str(notice.detail.as_deref()?).ok()?;
    detail["reason"].as_str().map(str::to_string)
}

// ---- b) a pause before the instruction is no dictation --------------------

#[test]
fn a_pause_before_the_instruction_adds_no_word_to_the_text_piece() {
    // No voice, and the four frames a click sets the detector off with.
    for voiced in [0, 4] {
        let (ports, _, request) = instruction_after(
            &[(MAIL, Role::Text, BEGAN - 5_000)],
            section_with_voice(PAUSE, voiced),
            INVENTED,
            "übersetz das",
            POLISHED,
            None,
        );
        let request = request.expect("a request");
        assert!(request.contains(MAIL), "{voiced}: {request}");
        assert!(
            !request.contains(INVENTED),
            "{voiced} voiced frames: no word out of the pause: {request}"
        );
        let entry = &ports.entries()[0];
        assert_eq!(entry.transcription_text, "", "{voiced}");
        assert_eq!(pasted(&ports.take_events()), [TRANSLATED], "{voiced}");
    }
}

#[test]
fn a_short_word_before_the_instruction_stays() {
    // "Ja." of 208 ms, "Danke." of 400 ms.
    for (word, voiced) in [("Ja.", 13), ("Danke.", 25)] {
        let (ports, _, request) = instruction_after(
            &[],
            section_with_voice(PAUSE, voiced),
            word,
            "übersetz das",
            POLISHED,
            None,
        );
        let request = request.expect("a request");
        assert!(request.contains(word), "{word}: {request}");
        assert_eq!(ports.entries()[0].transcription_text, word);
    }
}

/// The pause isn't transcribed, but its audio stays with the entry, as
/// every dictation's does, so that "Transcribe Again" can still hear it.
#[test]
fn the_audio_of_a_pause_stays_in_history() {
    let (ports, _, _) = instruction_after(
        &[(MAIL, Role::Text, BEGAN - 5_000)],
        section_with_voice(PAUSE, 4),
        INVENTED,
        "übersetz das",
        POLISHED,
        None,
    );
    let entry = &ports.entries()[0];
    let samples = danywhere_storage::recording::read_recording_samples(
        ports.history().recordings_dir().join(&entry.file_name),
    )
    .expect("its recording");
    assert!(
        samples.len() >= PAUSE,
        "{} samples kept of {PAUSE}",
        samples.len()
    );
}

/// Without voice activity detection only a level judged the section: a
/// whisper or a quiet microphone stays under it. Nobody can tell a pause
/// there, so it is transcribed as before, however little "voice" its level
/// showed.
#[test]
fn without_a_detector_the_section_before_the_instruction_is_transcribed_as_before() {
    for voiced in [0, 4] {
        let (ports, _, request) = instruction_after(
            &[],
            section(PAUSE, voiced, true),
            "leise gesagt",
            "übersetz das",
            POLISHED,
            None,
        );
        let request = request.expect("a request");
        assert!(request.contains("leise gesagt"), "{voiced}: {request}");
        assert_eq!(ports.entries()[0].transcription_text, "leise gesagt");
    }
}

/// A section with a voice too short for a dictation beside an instruction
/// (a few frames) and an instruction in which the detector heard nothing:
/// there is no instruction, so the section is the dictation and is
/// transcribed as it always was, its entry and audio kept.
#[test]
fn without_an_instruction_heard_a_short_voice_before_the_key_is_the_dictation() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[]);
    let silent = Recording {
        samples: vec![0.0; 8_000],
        input_silent: false,
        speech: false,
        timeline: Default::default(),
    };
    let (ports, _) = instruction_said(
        collection,
        section_with_voice(PAUSE, 4),
        silent,
        "leise gesagt",
        "",
        POLISHED,
        None,
    );
    let entries = ports.entries();
    assert_eq!(entries.len(), 1, "an entry");
    assert_eq!(entries[0].transcription_text, "leise gesagt");
    let samples = danywhere_storage::recording::read_recording_samples(
        ports.history().recordings_dir().join(&entries[0].file_name),
    )
    .expect("its recording");
    assert!(samples.len() >= PAUSE, "{} samples", samples.len());
}

// ---- c) an instruction without a text and without a dictation ------------

/// Nothing dictated and nothing collected: the instruction asks the model
/// alone, as it always did ("write a polite no", F5 i), and its answer goes
/// in; after a pause too, which adds no word to it.
#[test]
fn an_instruction_alone_with_nothing_collected_asks_the_model_and_inserts_its_letter() {
    for split in [tone(0), section_with_voice(PAUSE, 0)] {
        let (ports, _, request) = instruction_after(
            &[],
            split,
            INVENTED,
            "schreib eine höfliche Absage",
            LETTER,
            None,
        );
        let request = request.expect("a request");
        assert!(
            request.contains("schreib eine höfliche Absage"),
            "{request}"
        );
        assert!(
            !request.contains(INVENTED),
            "no word out of the pause: {request}"
        );
        let events = ports.take_events();
        assert_eq!(pasted(&events), [LETTER_TEXT], "{events:?}");
        assert_eq!(reason_of(&events), None, "{events:?}");
    }
}

/// The same with an empty answer: nothing goes in, and the notice says
/// there was nothing to work on.
#[test]
fn an_instruction_alone_whose_answer_is_empty_inserts_nothing_and_says_so() {
    let (ports, _, request) = instruction_after(
        &[],
        section_with_voice(PAUSE, 0),
        INVENTED,
        "schreib eine höfliche Absage",
        NOTHING,
        None,
    );
    assert!(request.is_some(), "the model was asked");
    let events = ports.take_events();
    assert!(pasted(&events).is_empty(), "{events:?}");
    assert_eq!(
        reason_of(&events).as_deref(),
        Some("nothing-to-work-on"),
        "{events:?}"
    );
}

/// Context pieces go along with an instruction alone, as before.
#[test]
fn an_instruction_alone_on_context_pieces_asks_the_model_as_before() {
    let (ports, collection, request) = instruction(
        &[(CONTEXT_MAIL, Role::Context, BEGAN - 5_000)],
        "",
        POLISHED,
    );
    let request = request.expect("a request");
    assert!(request.contains(CONTEXT_MAIL), "{request}");
    assert_eq!(pasted(&ports.take_events()), [TRANSLATED]);
    assert_eq!(left(&collection, Role::Context), [CONTEXT_MAIL]);
}

/// An instruction on a text piece works as before.
#[test]
fn an_instruction_alone_on_a_text_piece_works_as_before() {
    let (ports, _, request) = instruction(&[(MAIL, Role::Text, BEGAN - 5_000)], "", POLISHED);
    assert!(request.expect("a request").contains(MAIL));
    assert_eq!(pasted(&ports.take_events()), [TRANSLATED]);
}
