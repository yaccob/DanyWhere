use super::{
    padded, parts_at, quiet_cut, samples_of, settle, PiecePlace, PlannedPart, Timeline,
    PADDED_SAMPLES, SEARCH_MS,
};

/// The parts of `samples` for `pieces`, with a timeline that noted no
/// voice (`Timeline::voice_in` listens itself).
fn plan(samples: &[f32], began_ms: i64, pieces: &[PiecePlace]) -> Vec<PlannedPart> {
    super::plan(samples, began_ms, pieces, &Timeline::default()).parts
}

const BEGAN: i64 = 1_800_000_000_000;

/// A recording of stretches, each `(milliseconds, loud)`: speech is a
/// loud noise, a pause a very soft one (the sink keeps the pause's
/// shortened rest, never digital silence).
fn recording(stretches: &[(usize, bool)]) -> Vec<f32> {
    let mut seed: u32 = 0x1234_5678;
    let mut samples = Vec::new();
    for (ms, loud) in stretches {
        let amplitude = if *loud { 0.3 } else { 0.002 };
        for _ in 0..samples_of(*ms) {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let unit = f32::from((seed >> 16) as u16) / f32::from(u16::MAX) * 2.0 - 1.0;
            samples.push(unit * amplitude);
        }
    }
    samples
}

/// A recording of stretches, each `(milliseconds, amplitude)`.
fn stretches(parts: &[(usize, f32)]) -> Vec<f32> {
    let mut seed: u32 = 0x8765_4321;
    let mut samples = Vec::new();
    for (ms, amplitude) in parts {
        for _ in 0..samples_of(*ms) {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let unit = f32::from((seed >> 16) as u16) / f32::from(u16::MAX) * 2.0 - 1.0;
            samples.push(unit * amplitude);
        }
    }
    samples
}

fn at(ms: usize) -> usize {
    samples_of(ms)
}

fn covers_every_sample_once(parts: &[PlannedPart], len: usize) {
    let mut next = 0;
    for part in parts {
        assert_eq!(part.samples.start, next, "{parts:?}");
        assert!(part.samples.end >= part.samples.start, "{parts:?}");
        next = part.samples.end;
    }
    assert_eq!(next, len, "{parts:?}");
}

// ---- the timeline -----------------------------------------------------------

#[test]
fn a_press_is_placed_at_the_samples_kept_by_then_not_at_the_time_since_the_start() {
    let mut timeline = Timeline::default();
    // One second of speech, three seconds of silence the sink left out,
    // then speech again.
    timeline.note(BEGAN + 500, 8_000);
    timeline.note(BEGAN + 1_000, 16_000);
    timeline.note(BEGAN + 2_500, 16_000);
    timeline.note(BEGAN + 4_000, 16_000);
    timeline.note(BEGAN + 4_500, 24_000);
    assert_eq!(timeline.place_at(BEGAN), 0);
    assert_eq!(timeline.place_at(BEGAN + 600), 8_000);
    // Pressed after the long pause: one second into the recording, not four.
    assert_eq!(timeline.place_at(BEGAN + 4_100), 16_000);
    assert_eq!(timeline.place_at(BEGAN + 9_000), 24_000);
    assert!(Timeline::default().is_empty());
    assert_eq!(Timeline::default().place_at(BEGAN), 0);
}

// ---- where the cut lies -----------------------------------------------------

#[test]
fn a_press_in_a_pause_is_cut_in_that_pause() {
    let samples = recording(&[(2_000, true), (400, false), (2_000, true)]);
    let cut = quiet_cut(&samples, at(2_200), 0..samples.len());
    assert!((at(2_000)..at(2_400)).contains(&cut), "{cut}");
}

#[test]
fn a_press_in_the_middle_of_a_word_is_cut_in_the_nearest_pause_around_it() {
    // The press comes 0.7 s into a word; the pause before it is nearer
    // than the one after.
    let samples = recording(&[
        (3_000, true),
        (300, false),
        (1_500, true),
        (300, false),
        (3_000, true),
    ]);
    let cut = quiet_cut(&samples, at(3_300 + 700), 0..samples.len());
    assert!((at(3_000)..at(3_300)).contains(&cut), "{cut}");
    // Pressed later in the word, the pause after it is the one.
    let cut = quiet_cut(&samples, at(3_300 + 1_300), 0..samples.len());
    assert!((at(4_800)..at(5_100)).contains(&cut), "{cut}");
}

#[test]
fn the_cut_looks_no_further_than_its_reach_on_either_side() {
    // Speech without a pause for 4 s on both sides of the press.
    let samples = recording(&[(1_000, false), (8_000, true), (1_000, false)]);
    let press = at(5_000);
    let cut = quiet_cut(&samples, press, 0..samples.len());
    assert!(cut.abs_diff(press) <= samples_of(SEARCH_MS), "{cut}");
}

#[test]
fn the_cut_stays_within_what_it_may_cut() {
    let samples = recording(&[(500, false), (3_000, true)]);
    // The quiet start lies before the cut before it.
    let cut = quiet_cut(&samples, at(1_000), at(900)..samples.len());
    assert!(cut >= at(900), "{cut}");
}

// ---- the parts --------------------------------------------------------------

#[test]
fn without_a_piece_inside_the_recording_is_one_part_from_its_beginning() {
    let samples = recording(&[(3_000, true)]);
    let whole = vec![PlannedPart {
        samples: 0..samples.len(),
        from_ms: BEGAN,
    }];
    assert_eq!(plan(&samples, BEGAN, &[]), whole);
    // Collected before the recording, or after the last sound.
    let pieces = [
        PiecePlace {
            taken_at_ms: BEGAN - 5_000,
            place: None,
        },
        PiecePlace {
            taken_at_ms: BEGAN + 9_000,
            place: Some(samples.len()),
        },
    ];
    assert_eq!(plan(&samples, BEGAN, &pieces), whole);
}

#[test]
fn a_press_before_anything_was_heard_goes_before_what_was_spoken() {
    let samples = recording(&[(3_000, true)]);
    let piece = PiecePlace {
        taken_at_ms: BEGAN + 2_000,
        place: Some(0),
    };
    assert_eq!(
        plan(&samples, BEGAN, &[piece]),
        vec![PlannedPart {
            samples: 0..samples.len(),
            from_ms: BEGAN + 2_000,
        }]
    );
}

#[test]
fn a_piece_in_the_middle_cuts_the_recording_in_two_at_the_pause() {
    let samples = recording(&[(2_000, true), (400, false), (2_000, true)]);
    let piece = PiecePlace {
        taken_at_ms: BEGAN + 2_300,
        place: Some(at(2_200)),
    };
    let parts = plan(&samples, BEGAN, &[piece]);
    assert_eq!(parts.len(), 2, "{parts:?}");
    covers_every_sample_once(&parts, samples.len());
    assert_eq!(parts[0].from_ms, BEGAN);
    assert_eq!(parts[1].from_ms, BEGAN + 2_300);
    assert!((at(2_000)..at(2_400)).contains(&parts[1].samples.start));
}

#[test]
fn two_pieces_in_a_row_cut_at_the_same_pause_and_leave_nothing_between() {
    let samples = recording(&[(2_000, true), (400, false), (2_000, true)]);
    let pieces = [
        PiecePlace {
            taken_at_ms: BEGAN + 2_300,
            place: Some(at(2_200)),
        },
        PiecePlace {
            taken_at_ms: BEGAN + 2_900,
            place: Some(at(2_220)),
        },
    ];
    let parts = plan(&samples, BEGAN, &pieces);
    // One cut for both: no part between them.
    assert_eq!(parts.len(), 2, "{parts:?}");
    covers_every_sample_once(&parts, samples.len());
    assert_eq!(parts[1].from_ms, BEGAN + 2_900);
}

#[test]
fn two_pieces_at_two_places_give_three_parts_in_order() {
    let samples = recording(&[
        (5_000, true),
        (300, false),
        (5_000, true),
        (300, false),
        (5_000, true),
    ]);
    // Given in another order than their presses: the presses count.
    let pieces = [
        PiecePlace {
            taken_at_ms: BEGAN + 20_000,
            place: Some(at(10_450)),
        },
        PiecePlace {
            taken_at_ms: BEGAN + 6_000,
            place: Some(at(5_100)),
        },
    ];
    let parts = plan(&samples, BEGAN, &pieces);
    covers_every_sample_once(&parts, samples.len());
    let starts: Vec<bool> = vec![
        (at(5_000)..at(5_300)).contains(&parts[1].samples.start),
        (at(10_300)..at(10_600)).contains(&parts[2].samples.start),
    ];
    assert_eq!(starts, vec![true, true], "{parts:?}");
    let from: Vec<i64> = parts.iter().map(|part| part.from_ms).collect();
    assert_eq!(from, vec![BEGAN, BEGAN + 6_000, BEGAN + 20_000]);
}

#[test]
fn a_piece_placed_in_the_padding_of_a_short_piece_cuts_nothing() {
    // Half a second of speech padded with zeros, as a short recording is.
    let mut samples = recording(&[(500, true)]);
    samples.resize(20_000, 0.0);
    let piece = PiecePlace {
        taken_at_ms: BEGAN + 700,
        place: Some(at(500)),
    };
    assert_eq!(
        plan(&samples, BEGAN, &[piece]),
        vec![PlannedPart {
            samples: 0..20_000,
            from_ms: BEGAN,
        }]
    );
}

#[test]
fn of_two_pauses_the_one_pressed_in_wins_over_a_slightly_quieter_one_further_away() {
    // Pressed in a pause; 0.8 s on lies another, 3 dB quieter.
    let samples = stretches(&[
        (2_000, 0.3),
        (400, 0.002),
        (600, 0.3),
        (400, 0.0014),
        (2_000, 0.3),
    ]);
    let cut = quiet_cut(&samples, at(2_200), 0..samples.len());
    assert!((at(2_000)..at(2_400)).contains(&cut), "{cut}");
}

#[test]
fn the_click_of_the_keys_in_the_pause_after_the_last_word_keeps_the_cut_there() {
    // "word, pause, last word, press": the keys click in the pause the
    // press lies in, which is noisier than the pause before the last word.
    let mut samples = stretches(&[(1_000, 0.3), (400, 0.001), (1_000, 0.3), (400, 0.002)]);
    for sample in &mut samples[at(2_590)..at(2_610)] {
        *sample *= 25.0;
    }
    samples.extend(stretches(&[(1_000, 0.3)]));
    let cut = quiet_cut(&samples, at(2_600), 0..samples.len());
    assert!((at(2_400)..at(2_800)).contains(&cut), "{cut}");
}

#[test]
fn a_second_press_in_the_same_pause_shares_the_first_ones_cut() {
    // Both pressed in the first pause; a quieter pause lies 0.6 s on.
    let samples = stretches(&[
        (2_000, 0.3),
        (400, 0.002),
        (600, 0.3),
        (400, 0.0005),
        (2_000, 0.3),
    ]);
    let pieces = [
        PiecePlace {
            taken_at_ms: BEGAN + 2_100,
            place: Some(at(2_100)),
        },
        PiecePlace {
            taken_at_ms: BEGAN + 2_300,
            place: Some(at(2_300)),
        },
    ];
    let settled = settle(&samples, &pieces, &Timeline::default());
    assert_eq!(settled[0].place, settled[1].place, "{settled:?}");
    assert!((at(2_000)..at(2_400)).contains(&settled[0].place.unwrap()));
    let parts = plan(&samples, BEGAN, &pieces);
    assert_eq!(parts.len(), 2, "no part between the two: {parts:?}");
    covers_every_sample_once(&parts, samples.len());
    assert_eq!(parts[1].from_ms, BEGAN + 2_300);
}

#[test]
fn a_piece_stands_first_or_behind_where_no_voice_was_heard_before_or_after_its_press() {
    // A soft start the sink kept before the first word, and its rest
    // after the last one.
    let samples = stretches(&[(300, 0.002), (2_000, 0.3), (300, 0.002)]);
    let pieces = [
        PiecePlace {
            taken_at_ms: BEGAN + 100,
            place: Some(at(200)),
        },
        PiecePlace {
            taken_at_ms: BEGAN + 9_000,
            place: Some(at(2_400)),
        },
    ];
    let settled = settle(&samples, &pieces, &Timeline::default());
    let places: Vec<Option<usize>> = settled.iter().map(|piece| piece.place).collect();
    assert_eq!(places, [Some(0), Some(samples.len())]);
    assert_eq!(
        plan(&samples, BEGAN, &pieces),
        vec![PlannedPart {
            samples: 0..samples.len(),
            from_ms: BEGAN + 100,
        }]
    );
}

#[test]
fn a_quiet_voice_after_a_loud_one_or_a_cough_is_a_voice_of_its_own() {
    // Loud speech, then quiet speech; a cough, normal speech, quiet speech:
    // each part keeps its own cut, none goes behind.
    for recording in [
        stretches(&[(3_000, 0.6), (400, 0.002), (2_000, 0.05)]),
        stretches(&[(100, 0.95), (3_000, 0.15), (400, 0.002), (2_000, 0.08)]),
    ] {
        let press = recording.len() - at(2_200);
        let piece = PiecePlace {
            taken_at_ms: BEGAN + 3_000,
            place: Some(press),
        };
        let settled = settle(&recording, &[piece], &Timeline::default());
        let cut = settled[0].place.unwrap();
        assert!(cut > 0 && cut < recording.len(), "{cut}");
        assert_eq!(plan(&recording, BEGAN, &[piece]).len(), 2);
    }
}

#[test]
fn the_voice_the_sink_noted_decides_not_the_loudness() {
    let samples = stretches(&[(1_000, 0.3), (1_000, 0.3), (1_000, 0.3)]);
    let mut timeline = Timeline::default();
    // The detector heard a voice in the first and the third second, the
    // second was kept as the hangover after it.
    timeline.note_kept(0..at(500), true);
    timeline.note_kept(at(500)..at(1_000), true);
    timeline.note_kept(at(1_000)..at(2_000), false);
    timeline.note_kept(at(2_000)..at(2_000), true);
    timeline.note_kept(at(2_000)..at(3_000), true);
    assert!(timeline.voice_in(&samples, 0..at(1_000)));
    assert!(!timeline.voice_in(&samples, at(1_000)..at(2_000)));
    assert!(timeline.voice_in(&samples, at(1_900)..at(2_100)));
    assert!(!timeline.voice_in(&samples, at(2_000)..at(2_000)));
    // Noted without a voice at all: nothing is.
    let mut silent = Timeline::default();
    silent.note_kept(0..at(3_000), false);
    assert!(!silent.voice_in(&samples, 0..samples.len()));
    // Not noted: a stretch as loud as quiet speech is one.
    assert!(Timeline::default().voice_in(&samples, 0..at(100)));
    assert!(!Timeline::default().voice_in(&[0.002; 4_000], 0..4_000));
}

#[test]
fn history_s_places_cut_at_the_very_samples() {
    let places = [
        PiecePlace {
            taken_at_ms: BEGAN - 1_000,
            place: None,
        },
        PiecePlace {
            taken_at_ms: BEGAN + 500,
            place: Some(0),
        },
        PiecePlace {
            taken_at_ms: BEGAN + 4_000,
            place: Some(30_000),
        },
        PiecePlace {
            taken_at_ms: BEGAN + 4_100,
            place: Some(30_000),
        },
        PiecePlace {
            taken_at_ms: BEGAN + 9_000,
            place: Some(64_000),
        },
    ];
    assert_eq!(
        parts_at(64_000, BEGAN, &places),
        vec![
            PlannedPart {
                samples: 0..30_000,
                from_ms: BEGAN + 500,
            },
            PlannedPart {
                samples: 30_000..64_000,
                from_ms: BEGAN + 4_100,
            },
        ]
    );
}

#[test]
fn a_short_part_is_padded_as_a_short_recording_is() {
    assert_eq!(padded(vec![0.5; 8_000]).len(), PADDED_SAMPLES);
    assert_eq!(padded(vec![0.5; 16_000]).len(), 16_000);
    assert!(padded(Vec::new()).is_empty());
}

#[test]
fn a_press_after_the_last_word_stands_behind_it_whatever_the_keys_clicked() {
    // "word, pause, last word", the press 40 ms after it, the keys' click
    // in the short rest before the end: no pause of 100 ms after the press.
    let samples = stretches(&[
        (1_000, 0.3),
        (400, 0.002),
        (600, 0.3),
        (80, 0.002),
        (30, 0.3),
        (40, 0.002),
    ]);
    let mut timeline = Timeline::default();
    timeline.note_kept(0..at(1_000), true);
    timeline.note_kept(at(1_000)..at(1_400), false);
    timeline.note_kept(at(1_400)..at(2_000), true);
    timeline.note_kept(at(2_000)..samples.len(), false);
    let piece = PiecePlace {
        taken_at_ms: BEGAN + 2_040,
        place: Some(at(2_040)),
    };
    let settled = settle(&samples, &[piece], &timeline);
    assert_eq!(settled[0].place, Some(samples.len()));
}
