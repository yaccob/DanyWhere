//! DanyWhere: the text section before an instruction's key pressed while
//! the start sound played or shortly after it counts as empty, whatever it
//! sounds like (2026-12-17: a short noise right after the sound looked like
//! a word to the rule of the sound's bands, and Whisper wrote "The End").
//! Judged by time: when the sound was asked for and when it ended, and when
//! the key was pressed, all by the monotonic clock ([`StartSound`],
//! [`empty_by_time`]).

use std::time::{Duration, Instant};

/// DanyWhere: the longest time from the start sound's end to the press of
/// an instruction's key within which the section before the key counts as
/// empty ([`empty_by_time`]), the end being the moment the dictation's
/// `start_sound` returned. Measured 2026-12-17 on recordings of a Mac: of
/// 19 starts with nothing said before the key, 400 ms found 14, 600 ms 16,
/// 800 ms and 1000 ms 18 (in 4 the key came while the sound played); none
/// of 116 real sections before an instruction ended that early (the
/// earliest 1.4 s after the sound), while of about 2840 ordinary
/// dictations 2 had ended within 800 ms, 3 within 1000 ms, 9 within
/// 1200 ms. What it costs: a word said into the sound or right after it,
/// with the key within 800 ms, isn't transcribed; its audio stays in
/// History.
pub const EMPTY_WITHIN: Duration = Duration::from_millis(800);

/// DanyWhere: how much longer than its own length the start sound may take
/// from being asked for to its end for the rule by time to hold. One that
/// came later (an output device that woke up late, an earlier sound ahead
/// of it in the queue) left the person speaking meanwhile, since the
/// overlay was ready. A Mac took about 180 ms more than the length.
pub const LATE_BY_AT_MOST: Duration = Duration::from_millis(500);

/// DanyWhere: the start sound of the recording that runs, as the thread
/// that plays it noted it (`dictation_start`'s cues, the recorder's
/// `note_start_sound`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StartSound {
    /// None played whole: sounds off, its file missing, a device that
    /// failed or stopped taking it, or it hasn't been asked for yet (the
    /// microphone sent nothing so far).
    #[default]
    NotPlayed,
    /// It was asked for at `asked` and hasn't ended yet: it plays, waits
    /// for its device, or for an earlier sound in the queue.
    Playing { asked: Instant },
    /// It was asked for at `asked` and played whole; its player returned
    /// at `ended`.
    Ended { asked: Instant, ended: Instant },
}

/// DanyWhere: whether the section before an instruction's key pressed at
/// `pressed_at` counts as empty, with the start sound as `sound` noted it
/// and `length` its own length as the dictation plays it: the key came
/// while the sound played, or at most [`EMPTY_WITHIN`] after its end, and
/// the sound wasn't late (from being asked for to its end, or to the press
/// while it played, at most its length and [`LATE_BY_AT_MOST`]). Never
/// where no sound played whole or its length isn't known.
pub fn empty_by_time(sound: StartSound, pressed_at: Instant, length: Option<Duration>) -> bool {
    let Some(length) = length else {
        return false;
    };
    let in_time = |asked: Instant, at: Instant| {
        at.saturating_duration_since(asked) <= length + LATE_BY_AT_MOST
    };
    match sound {
        StartSound::NotPlayed => false,
        StartSound::Playing { asked } => in_time(asked, pressed_at),
        StartSound::Ended { asked, ended } if pressed_at < ended => in_time(asked, pressed_at),
        StartSound::Ended { asked, ended } => {
            in_time(asked, ended) && pressed_at.duration_since(ended) <= EMPTY_WITHIN
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// The marimba's start sound.
    const LENGTH: Option<Duration> = Some(Duration::from_millis(590));

    /// A sound asked for at `asked` that ended `took` ms later.
    fn ended(asked: Instant, took: u64) -> StartSound {
        StartSound::Ended {
            asked,
            ended: asked + ms(took),
        }
    }

    #[test]
    fn a_key_up_to_the_limit_after_the_sounds_end_finds_the_section_empty() {
        let asked = Instant::now();
        let end = asked + ms(770);
        for (after, empty) in [
            (0, true),
            (303, true),
            (800, true),
            (801, false),
            (1_978, false),
        ] {
            assert_eq!(
                empty_by_time(ended(asked, 770), end + ms(after), LENGTH),
                empty,
                "{after} ms"
            );
        }
    }

    #[test]
    fn a_key_while_the_sound_plays_finds_the_section_empty() {
        let asked = Instant::now();
        assert!(empty_by_time(
            StartSound::Playing { asked },
            asked + ms(300),
            LENGTH
        ));
        assert!(
            empty_by_time(ended(asked, 770), asked + ms(700), LENGTH),
            "it ended only after the press"
        );
    }

    #[test]
    fn a_late_sound_leaves_the_section_to_the_other_rules() {
        let asked = Instant::now();
        // Its length and 500 ms: 1090 ms.
        assert!(empty_by_time(
            ended(asked, 1_090),
            asked + ms(1_390),
            LENGTH
        ));
        assert!(!empty_by_time(
            ended(asked, 1_091),
            asked + ms(1_391),
            LENGTH
        ));
        assert!(empty_by_time(
            StartSound::Playing { asked },
            asked + ms(1_090),
            LENGTH
        ));
        // Three seconds late: during it, and 300 ms after its end.
        assert!(!empty_by_time(
            StartSound::Playing { asked },
            asked + ms(2_000),
            LENGTH
        ));
        assert!(!empty_by_time(
            ended(asked, 3_590),
            asked + ms(2_000),
            LENGTH
        ));
        assert!(!empty_by_time(
            ended(asked, 3_590),
            asked + ms(3_890),
            LENGTH
        ));
    }

    #[test]
    fn without_a_sound_or_its_length_nothing_is_empty_by_time() {
        let now = Instant::now();
        assert!(!empty_by_time(StartSound::NotPlayed, now, LENGTH));
        assert!(!empty_by_time(ended(now, 600), now + ms(700), None));
        assert!(!empty_by_time(
            StartSound::Playing { asked: now },
            now,
            None
        ));
    }

    #[test]
    fn a_longer_sound_counts_with_its_own_length() {
        let asked = Instant::now();
        let long = Some(ms(1_500));
        assert!(empty_by_time(ended(asked, 1_700), asked + ms(2_000), long));
        assert!(!empty_by_time(
            ended(asked, 1_700),
            asked + ms(2_000),
            LENGTH
        ));
    }
}
