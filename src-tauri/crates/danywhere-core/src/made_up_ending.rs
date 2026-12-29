//! DanyWhere: the sentence a model makes up for the quiet moment at a
//! recording's end.
//!
//! Whisper decodes a recording in windows of 30 s, and each begins where the
//! text of the one before ended. Where a moment of quiet is left after the
//! last word, it gets a window of its own, and Whisper writes what
//! recordings often end with: "Vielen Dank.", "Thank you.". Such a sentence
//! is a piece of its own, the last one, and begins after the last word.
//!
//! So the rule of [`speech_pace`](crate::speech_pace) holds for the last
//! piece by itself, by the time in which something is to be heard: a piece
//! of more characters than anybody says in the audible time from its
//! beginning to the recording's end falls away. "Vielen Dank." goes with
//! less than 0.2 s of it.
//!
//! Measured on 2026-12-29 with Whisper Large v3 Turbo (sidecar,
//! qa/2026-12-29_2316): of 86 real endings, short words said fast with the
//! end key right after them among them, none falls away, and the fastest
//! comes to 37.5 characters a second; made-up ones mostly have no audible
//! time at all. A real sentence lost is worse than a made-up one: only the
//! last piece can fall, only where another stands before it, and whatever
//! sounds long enough at the end, a knock too, keeps it.

use crate::recognition::LastPiece;
use crate::speech_pace::CHARS_PER_SECOND;

/// The rate of the samples a recording is counted in.
const SAMPLE_RATE: usize = 16_000;

/// The recording's loudness is looked at in steps of 20 ms.
const STEP: usize = SAMPLE_RATE / 50;

/// How much earlier than the model says the last piece may begin, in
/// milliseconds.
const EARLIER_MS: u64 = 100;

/// How much louder than the recording's floor something to be heard is, in
/// decibels. The floor is as loud as its quietest twentieth.
const ABOVE_FLOOR: f32 = 12.0;

/// The deepest floor under the recording's speech, in decibels, for a
/// microphone that mutes the quiet: what is far under any speech is quiet
/// beside silence too.
const DEEPEST_FLOOR: f32 = 60.0;

/// `text` without its made-up last piece, `last`, heard in `samples`
/// (16 kHz); `None` where the text stays as it is.
pub fn text_before<'a>(text: &'a str, last: &LastPiece, samples: &[f32]) -> Option<&'a str> {
    let ending = last.text.trim();
    if ending.is_empty() {
        return None;
    }
    let before = text.trim_end().strip_suffix(ending)?.trim_end();
    let said_in = audible_seconds(samples, last.start_ms.saturating_sub(EARLIER_MS));
    let made_up = ending.chars().count() as f64 > CHARS_PER_SECOND * said_in;
    (made_up && !before.trim_start().is_empty()).then_some(before)
}

/// How many seconds of `samples` from `from_ms` on are to be heard.
fn audible_seconds(samples: &[f32], from_ms: u64) -> f64 {
    let levels: Vec<f32> = samples.chunks(STEP).map(level).collect();
    let mut sorted = levels.clone();
    sorted.sort_unstable_by(f32::total_cmp);
    let Some(top) = sorted.len().checked_sub(1) else {
        return 0.0;
    };
    let (quietest, speech) = (sorted[top / 20], sorted[top * 9 / 10]);
    let audible = quietest.max(speech - DEEPEST_FLOOR) + ABOVE_FLOOR;
    let from = usize::try_from(from_ms / 20).unwrap_or(usize::MAX);
    let steps = levels.iter().skip(from).filter(|level| **level > audible);
    steps.count() as f64 * STEP as f64 / SAMPLE_RATE as f64
}

/// The loudness of `samples` in decibels under full scale.
fn level(samples: &[f32]) -> f32 {
    let power = samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32;
    10.0 * (power + 1e-10).log10()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One person's dictations: speech at -30 dBFS, the room at -70.
    const SPEECH: f32 = 0.0316;
    const ROOM: f32 = 0.000_316;

    /// A recording of `parts`, each so many milliseconds of one loudness.
    fn recording(parts: &[(u64, f32)]) -> Vec<f32> {
        parts
            .iter()
            .flat_map(|(ms, level)| vec![*level; (ms * 16) as usize])
            .collect()
    }

    /// 9 s of a dictation with pauses, before what a case is about.
    const BEFORE: [(u64, f32); 4] = [(4_000, SPEECH), (900, ROOM), (3_600, SPEECH), (500, ROOM)];
    const BEFORE_MS: u64 = 9_000;

    /// What stays of "Die Bank ist aus Holz. <ending>", whose last piece
    /// begins `begins` ms after [`BEFORE`], where `end` follows.
    fn heard(ending: &str, begins: i64, end: &[(u64, f32)]) -> String {
        let text = format!("Die Bank ist aus Holz. {ending}");
        let last = LastPiece {
            text: format!(" {ending}"),
            start_ms: BEFORE_MS.checked_add_signed(begins).unwrap(),
        };
        let samples = recording(&[&BEFORE, end].concat());
        text_before(&text, &last, &samples)
            .unwrap_or(&text)
            .to_string()
    }

    #[test]
    fn a_sentence_that_begins_in_the_quiet_at_the_end_falls_away() {
        for (why, ending, end) in [
            (
                "a rest as short as they come",
                "Vielen Dank.",
                vec![(60, ROOM)],
            ),
            (
                "the usual rest of the recorder",
                "Vielen Dank.",
                vec![(464, ROOM)],
            ),
            ("a long quiet end", "Vielen Dank.", vec![(1_380, ROOM)]),
            ("no end at all after its beginning", "Vielen Dank.", vec![]),
            (
                "the end key's click",
                "Vielen Dank.",
                vec![(200, ROOM), (40, 0.056), (120, ROOM)],
            ),
            (
                "a microphone that mutes the quiet",
                "Vielen Dank.",
                vec![(464, 0.0)],
            ),
            ("English", "Thank you.", vec![(464, ROOM)]),
            (
                "Japanese",
                "ご視聴ありがとうございました",
                vec![(464, ROOM)],
            ),
            ("a single word", "Ja.", vec![(464, ROOM)]),
        ] {
            assert_eq!(heard(ending, 0, &end), "Die Bank ist aus Holz.", "{why}");
        }
    }

    /// A fan at -50 dBFS under everything: the quiet moments are as loud as
    /// it is.
    #[test]
    fn a_noise_that_never_stops_is_as_good_as_quiet() {
        let fan = 0.003_16;
        let samples = recording(&[(4_000, SPEECH), (900, fan), (3_600, SPEECH), (964, fan)]);
        let last = LastPiece {
            text: " Vielen Dank.".to_string(),
            start_ms: BEFORE_MS,
        };
        assert_eq!(
            text_before("Das war es. Vielen Dank.", &last, &samples),
            Some("Das war es.")
        );
    }

    /// After a pause Whisper writes a real "Vielen Dank." and a second one
    /// for the quiet after it: the real one stays, once.
    #[test]
    fn a_sentence_really_said_stays_once() {
        let samples = recording(&[&BEFORE[..], &[(620, SPEECH), (464, ROOM)]].concat());
        let last = LastPiece {
            text: " Vielen Dank.".to_string(),
            start_ms: BEFORE_MS + 620 + 400,
        };
        assert_eq!(
            text_before(
                "Die Bank ist aus Holz. Vielen Dank. Vielen Dank.",
                &last,
                &samples
            ),
            Some("Die Bank ist aus Holz. Vielen Dank.")
        );
    }

    /// The real endings that come closest, each with why it is one.
    #[test]
    fn a_real_ending_stays() {
        let soft = SPEECH / 10.0;
        for (why, ending, begins, end) in [
            (
                "the close of a mail",
                "Vielen Dank.",
                0,
                vec![(620, SPEECH), (464, ROOM)],
            ),
            (
                "20 dB softer than the rest",
                "Vielen Dank.",
                0,
                vec![(620, soft), (464, ROOM)],
            ),
            (
                "said fast, the end key right after",
                "Vielen Dank.",
                0,
                vec![(360, SPEECH)],
            ),
            (
                "cut in the middle by the end key",
                "Vielen Dank.",
                0,
                vec![(370, SPEECH)],
            ),
            (
                "the model says it begins later than it does",
                "Vielen Dank.",
                100,
                vec![(360, SPEECH), (464, ROOM)],
            ),
            ("Ja, the shortest", "Ja.", 0, vec![(170, SPEECH)]),
            ("Danke", "Danke.", 0, vec![(250, SPEECH)]),
            ("Okay", "Okay.", 0, vec![(240, SPEECH)]),
            ("Nein", "Nein.", 0, vec![(220, SPEECH)]),
            ("Punkt", "Punkt.", 0, vec![(200, SPEECH)]),
            (
                "Ja, begun 0.1 s late",
                "Ja.",
                100,
                vec![(170, SPEECH), (464, ROOM)],
            ),
            (
                "Thank you",
                "Thank you.",
                0,
                vec![(350, SPEECH), (464, ROOM)],
            ),
            // Nobody spoke; but it can't be told from a short word.
            (
                "a knock as long as a word",
                "Vielen Dank.",
                0,
                vec![(240, SPEECH / 4.0), (460, ROOM)],
            ),
        ] {
            assert_eq!(
                heard(ending, begins, &end),
                format!("Die Bank ist aus Holz. {ending}"),
                "{why}"
            );
        }
    }

    /// The limit itself: 12 characters are said in 0.2 s at the fastest.
    #[test]
    fn as_many_characters_as_the_audible_time_holds_stay() {
        assert_eq!("Vielen Dank.".chars().count(), 12);
        let fits = heard("Vielen Dank.", 0, &[(200, SPEECH), (464, ROOM)]);
        assert_eq!(fits, "Die Bank ist aus Holz. Vielen Dank.");
        let beyond = heard("Vielen Dank.", 0, &[(180, SPEECH), (464, ROOM)]);
        assert_eq!(beyond, "Die Bank ist aus Holz.");
    }

    #[test]
    fn a_text_of_nothing_else_stays() {
        let last = LastPiece {
            text: "Vielen Dank.".to_string(),
            start_ms: 0,
        };
        assert_eq!(text_before(" Vielen Dank.", &last, &[ROOM; 16_000]), None);
    }

    /// A piece that isn't the text's end says nothing of it.
    #[test]
    fn a_text_that_ends_otherwise_stays() {
        for piece in ["Danke.", "", "  "] {
            let last = LastPiece {
                text: piece.to_string(),
                start_ms: 900,
            };
            assert_eq!(
                text_before("Bis morgen. Vielen Dank!", &last, &[ROOM; 16_000]),
                None,
                "{piece:?}"
            );
        }
    }

    #[test]
    fn a_beginning_beyond_the_recording_and_no_recording_at_all_are_quiet() {
        let last = LastPiece {
            text: "Vielen Dank.".to_string(),
            start_ms: 60_000,
        };
        for samples in [vec![SPEECH; 16_000], Vec::new()] {
            assert_eq!(
                text_before("Bis morgen. Vielen Dank.", &last, &samples),
                Some("Bis morgen.")
            );
        }
    }
}
