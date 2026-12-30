//! DanyWhere: the sentence Whisper makes up for the quiet moment at a
//! recording's end falls away (`danywhere_core::made_up_ending`), on every
//! way a recording is transcribed and with this computer's model and a
//! server's alike; the same sentence really said stays, once.

use super::beyond_speech::{every_way, server_that_writes};
use super::*;
use danywhere_core::recognition::LastPiece;

/// What Whisper wrote for a real "Vielen Dank." after a pause (measured on
/// 2026-12-29 with a spoken recording of 60 s): the sentence, and a second
/// one for the quiet after it.
pub(super) const TWICE: &str = "Die Bank darf aus Holz sein. Vielen Dank. Vielen Dank.";
pub(super) const ONCE: &str = "Die Bank darf aus Holz sein. Vielen Dank.";

/// 3 s of speech, a pause of 0.9 s, the sentence in 0.62 s, and the 0.464 s
/// the recorder keeps after a voice.
pub(super) fn said_after_a_pause() -> Vec<f32> {
    [
        (48_000, 0.03),
        (14_400, 0.0003),
        (9_920, 0.03),
        (7_424, 0.0003),
    ]
    .iter()
    .flat_map(|(samples, level)| vec![*level; *samples])
    .collect()
}

/// `text`, whose last piece is the sentence and begins at `start_ms`.
pub(super) fn ending_at(text: &str, start_ms: u64) -> Result<RunText, RunError> {
    Ok(RunText {
        text: text.to_string(),
        language: None,
        last: Some(LastPiece {
            text: " Vielen Dank.".to_string(),
            start_ms,
        }),
    })
}

/// The made-up sentence begins 0.4 s after the real one ended.
pub(super) const IN_THE_QUIET: u64 = 4_920;
/// The real one, after the pause.
const IN_THE_SPEECH: u64 = 3_880;

#[test]
fn this_computer_s_made_up_ending_falls_away_and_the_real_one_stays() {
    let test = setup();
    test.manager.load_model(&id(ULTRA)).unwrap();
    for (written, start, stays) in [(TWICE, IN_THE_QUIET, ONCE), (ONCE, IN_THE_SPEECH, ONCE)] {
        for _ in 0..4 {
            test.runs.answer_run(ending_at(written, start));
        }
        assert_eq!(
            every_way(&test.manager, &test.settings, said_after_a_pause()),
            [stays; 4].map(String::from)
        );
    }
}

#[test]
fn a_server_s_made_up_ending_falls_away_and_the_real_one_stays() {
    let with = server_that_writes();
    for (written, start, stays) in [(TWICE, IN_THE_QUIET, ONCE), (ONCE, IN_THE_SPEECH, ONCE)] {
        for _ in 0..4 {
            with.remote.answer_run(ending_at(written, start));
        }
        assert_eq!(
            every_way(
                &with.test.manager,
                &with.test.settings,
                said_after_a_pause()
            ),
            [stays; 4].map(String::from)
        );
    }
}
