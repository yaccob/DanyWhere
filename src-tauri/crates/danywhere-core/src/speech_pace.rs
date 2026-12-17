//! DanyWhere: a transcript longer than anybody can say in its recording's
//! time is made up, and counts as nothing said.
//!
//! Whisper sometimes answers a second without speech with a long sentence
//! nobody said (2026-12-17: 143 characters from 1.03 s that held only the
//! app's start sound). Real speech stays far below the limit, measured by
//! the length of the recording rather than of the voice heard in it, since
//! the voice activity detector sometimes hears little voice in a real
//! recording:
//!
//! - one person's 3058 real dictations and instructions: at most 19.2
//!   characters a second from 2 s on, 11.0 below 2 s;
//! - FLEURS (CC BY 4.0), 200 recordings each of German, English, Finnish,
//!   Japanese and Chinese: at most 24.2 a second of the whole file (Finnish),
//!   35.3 from the first to the last sound (English; German 25.0, Finnish
//!   31.9, Chinese 12.0, Japanese 10.2).
//!
//! [`CHARS_PER_SECOND`] stands 1.7 times above the fastest of them, and a
//! recording shorter than [`SHORTEST_SECONDS`] counts as that long, so a
//! short word in a short recording is never close. The rule takes a text
//! whole or not at all, never a part of it, and only where the model's text
//! and the finished one both are beyond speech ([`made_up`]). A real word
//! lost is worse than a made-up one: a short made-up text ("Thank you.")
//! stays.

/// The most characters a second of recording can hold.
pub const CHARS_PER_SECOND: f64 = 60.0;

/// A recording shorter than this counts as this long.
pub const SHORTEST_SECONDS: f64 = 1.0;

/// The rate of the samples a recording is counted in.
const SAMPLE_RATE: f64 = 16_000.0;

/// Whether `text` is more than anybody can say in `samples` (16 kHz) of
/// recording.
pub fn beyond_speech(text: &str, samples: usize) -> bool {
    let seconds = (samples as f64 / SAMPLE_RATE).max(SHORTEST_SECONDS);
    text.trim().chars().count() as f64 > CHARS_PER_SECOND * seconds
}

/// Whether a transcription is made up: both the text the model gave
/// (`given`) and the text as it is finished (`finished`, after the word
/// lists and the clean-up) are [`beyond_speech`]. A short spoken word that
/// a finished text writes long stays.
pub fn made_up(given: &str, finished: &str, samples: usize) -> bool {
    beyond_speech(given, samples) && beyond_speech(finished, samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: usize = 16_000;

    /// The made-up text of 2026-12-17, as long as it was: 143 characters.
    fn made_up_text() -> String {
        let text = "Vielen Dank für's Zuschauen. Untertitel im Auftrag des ZDF für funk, 2017. \
                    Wir sehen uns beim nächsten Mal wieder, bis dann, und tschüss, ciao!";
        assert_eq!(text.chars().count(), 143);
        text.to_string()
    }

    #[test]
    fn the_made_up_text_of_a_second_is_beyond_speech() {
        assert!(beyond_speech(&made_up_text(), SECOND * 103 / 100));
        // So it is from less than a second.
        assert!(beyond_speech(&made_up_text(), SECOND / 4));
        // And from two seconds.
        assert!(beyond_speech(&made_up_text(), 2 * SECOND));
    }

    /// The fastest real speech that was measured, and short real answers.
    #[test]
    fn the_fastest_real_speech_stays() {
        let cases: [(&str, f64); 8] = [
            // FLEURS fi_fi, 132 characters from its first to its last sound
            // in 4.14 s: 31.9 a second.
            (
                "Se myös hyökkäsi kaiken veteen tulevan kimppuun. Edes Tyrannosaurus \
                 rexin kaltainen jättimäinen dinosaurus ei olisi pärjännyt sille.",
                4.14,
            ),
            // FLEURS en_us, 137 characters in 3.88 s from its first to its
            // last sound: 35.3 a second, the fastest measured.
            (
                "If you have watched the movie National Treasure, you may think a \
                 treasure map was written on the back of the Declaration of Independence.",
                3.88,
            ),
            // One person's fastest real dictation, 19.2 a second.
            (
                "Das ist der schnellste echte Satz von allen, den ich diktiert habe, \
                 mit neunzehn Zeichen in der Sekunde",
                5.5,
            ),
            ("Ja.", 0.3),
            ("1984", 0.9),
            ("Hauptstraße 12, 80331 München", 1.2),
            ("erika.mustermann@example.com", 1.1),
            ("ご視聴ありがとうございました", 1.0),
        ];
        for (text, seconds) in cases {
            let samples = (seconds * SECOND as f64) as usize;
            assert!(!beyond_speech(text, samples), "{text} in {seconds} s");
        }
    }

    /// A short word the model gave that the finished text writes long (an
    /// address for a word, say) is no made-up text; a long text the model
    /// gave that the clean-up shortened under the limit isn't either.
    #[test]
    fn a_text_is_made_up_only_where_both_its_forms_are_beyond_speech() {
        let long =
            "Erika Mustermann, Heidestraße 17, 51147 Köln, Deutschland, Telefon 0221 1234567";
        assert!(long.chars().count() > 60);
        assert!(!made_up("Adresse", long, SECOND));
        assert!(!made_up(long, "Adresse", SECOND));
        assert!(made_up(&made_up_text(), &made_up_text(), SECOND));
    }

    #[test]
    fn the_limit_holds_at_its_edge() {
        let at_most = "a".repeat(60);
        assert!(!beyond_speech(&at_most, SECOND));
        assert!(beyond_speech(&format!("{at_most}b"), SECOND));
        // White space around the text doesn't count.
        assert!(!beyond_speech(&format!("  {at_most}\n"), SECOND));
        // Less than a second counts as one.
        assert!(!beyond_speech(&at_most, SECOND / 10));
        // Ten seconds hold 600.
        assert!(!beyond_speech(&"a".repeat(600), 10 * SECOND));
        assert!(beyond_speech(&"a".repeat(601), 10 * SECOND));
        // No recording at all counts as a second too.
        assert!(!beyond_speech("Ja.", 0));
        assert!(!beyond_speech("", 0));
    }
}
