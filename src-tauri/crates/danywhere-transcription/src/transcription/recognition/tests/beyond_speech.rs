//! DanyWhere: a text nobody can have said in its recording's time counts as
//! nothing said (`danywhere_core::speech_pace`), on every way a recording
//! is transcribed and with this computer's model and a server's alike; a
//! fast real text stays whole.

use super::*;

/// What Whisper wrote on 2026-12-17 for 1.03 s that held only the start
/// sound: 143 characters.
const MADE_UP: &str = "Vielen Dank für's Zuschauen. Untertitel im Auftrag des ZDF für funk, 2017. \
                       Wir sehen uns beim nächsten Mal wieder, bis dann, und tschüss, ciao!";

/// The section of that dictation: 1.03 s.
fn section() -> Vec<f32> {
    vec![0.25; SECOND * 103 / 100]
}

/// The four ways a dictation's audio is transcribed, each giving its text:
/// the recording, the section before an instruction, the instruction, and a
/// part of a recording cut for a text piece.
pub(super) fn every_way(
    manager: &TranscriptionManager,
    settings: &AppSettings,
    audio: Vec<f32>,
) -> [String; 4] {
    [
        manager
            .transcribe_recording(audio.clone(), settings)
            .expect("a text")
            .text,
        manager
            .transcribe_text_section(audio.clone(), settings)
            .expect("a text")
            .text,
        manager
            .transcribe_batch(audio.clone(), settings)
            .expect("a text")
            .text,
        manager
            .transcribe_parts(vec![audio], settings)
            .expect("a text")
            .remove(0)
            .text,
    ]
}

fn answer(text: &str) -> Result<RunText, RunError> {
    Ok(RunText {
        text: text.to_string(),
        language: None,
        last: None,
    })
}

#[test]
fn a_made_up_text_from_this_computer_counts_as_nothing_said() {
    assert_eq!(MADE_UP.chars().count(), 143);
    let test = setup();
    test.manager.load_model(&id(ULTRA)).unwrap();
    for _ in 0..4 {
        test.runs.answer_run(answer(MADE_UP));
    }
    assert_eq!(
        every_way(&test.manager, &test.settings, section()),
        [""; 4].map(String::from)
    );
}

#[test]
fn a_made_up_text_from_a_server_counts_as_nothing_said() {
    let with = server_that_writes();
    for _ in 0..4 {
        with.remote.answer_run(answer(MADE_UP));
    }
    assert_eq!(
        every_way(&with.test.manager, &with.test.settings, section()),
        [""; 4].map(String::from)
    );
}

/// The fastest real speech measured (FLEURS): 137 characters of English in
/// 3.88 s from the first to the last sound, and a short answer in a short
/// recording.
#[test]
fn the_fastest_real_speech_stays_whole() {
    let fast = "If you have watched the movie National Treasure, you may think a treasure \
                map was written on the back of the Declaration of Independence.";
    for (text, audio) in [
        (fast, vec![0.25; SECOND * 388 / 100]),
        ("Ja.", vec![0.25; SECOND * 3 / 10]),
    ] {
        let test = setup();
        test.manager.load_model(&id(ULTRA)).unwrap();
        for _ in 0..4 {
            test.runs.answer_run(answer(text));
        }
        assert_eq!(
            every_way(&test.manager, &test.settings, audio.clone()),
            [text; 4].map(String::from)
        );

        let with = server_that_writes();
        for _ in 0..4 {
            with.remote.answer_run(answer(text));
        }
        assert_eq!(
            every_way(&with.test.manager, &with.test.settings, audio),
            [text; 4].map(String::from)
        );
    }
}

/// A server holds the dictation's model.
pub(super) fn server_that_writes() -> WithServer {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    with
}
