//! DanyWhere: a spoken instruction after a pause in which nothing was said
//! (user, 2026-12-16): 1.3 s between the start and the instruction's key,
//! out of which Whisper made a word that the instruction then worked on,
//! with the text piece and alone. The fake model here makes "hello" up from
//! whatever it is given; the pause holds what the detector keeps around a
//! noise, no voice. And an instruction with nothing at all to work on.

use super::*;

/// 32 ms of audio at 16 kHz: one frame of the voice activity detector.
const FRAME: usize = 512;

/// 1.3 s, the pause before his instruction's key.
pub(super) const PAUSE: usize = 20_800;

/// What the fake model makes up from a pause.
pub(super) const INVENTED: &str = "hello";

/// A text section of `len` samples in which the detector heard a voice in
/// `voiced` frames at its middle, and in none of the others.
pub(super) fn section_with_voice(len: usize, voiced: usize) -> Recording {
    let mut timeline = danywhere_core::piece_cuts::Timeline::default();
    let voice_from = len / 2;
    let mut at = 0;
    while at < len {
        let end = (at + FRAME).min(len);
        let voiced_here = at >= voice_from && at < voice_from + voiced * FRAME;
        timeline.note(BEGAN + (at / 16) as i64, at);
        timeline.note_kept(at..end, voiced_here);
        at = end;
    }
    Recording {
        samples: vec![0.01; len],
        input_silent: false,
        speech: voiced > 0,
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
    for voiced in [0, 2] {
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
    for (word, voiced) in [("Ja.", 7), ("Danke.", 14)] {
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

// ---- c) an instruction without a text and without a dictation ------------

/// His second try had no text piece left: out of the pause came a word,
/// which "translate that" worked on. Without it there is nothing to work
/// on: no request, nothing inserted, and the notice says so.
#[test]
fn an_instruction_after_a_pause_with_nothing_to_work_on_sends_and_inserts_nothing() {
    for split in [section_with_voice(PAUSE, 0), section_with_voice(PAUSE, 2)] {
        let (ports, _, request) =
            instruction_after(&[], split, INVENTED, "übersetz das", POLISHED, None);
        assert!(request.is_none(), "nothing goes out: {request:?}");
        let events = ports.take_events();
        assert!(pasted(&events).is_empty(), "{events:?}");
        assert_eq!(
            reason_of(&events).as_deref(),
            Some("nothing-to-work-on"),
            "{events:?}"
        );
    }
}

/// The instruction key right after the start: nothing before it at all.
#[test]
fn an_instruction_alone_with_nothing_to_work_on_sends_and_inserts_nothing() {
    let (ports, _, request) = instruction(&[], "", POLISHED);
    assert!(request.is_none(), "nothing goes out: {request:?}");
    let events = ports.take_events();
    assert!(pasted(&events).is_empty(), "{events:?}");
    assert_eq!(reason_of(&events).as_deref(), Some("nothing-to-work-on"));
    assert!(events.contains(&Event::Complete(TranscriptionOutcome::Empty, 8_000)));
}

/// Context pieces are something to work on ("answer the mail"): the model
/// is asked as before.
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
