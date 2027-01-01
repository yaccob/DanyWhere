use std::sync::Mutex;

use super::{plan, transcribe, Spoken};
use crate::context_collection::{CollectedPiece, Role, SpokenPart, TextPieces};
use crate::dictation_flow::ports::{Recording, Transcribe};
use crate::piece_cuts::{PiecePlace, Timeline};
use crate::settings::AppSettings;
use crate::transcription_result::Transcription;

const BEGAN: i64 = 1_800_000_000_000;

/// What a run got: the whole recording, or the parts.
#[derive(Debug, PartialEq)]
enum Run {
    Whole(Vec<f32>),
    Parts(Vec<Vec<f32>>),
}

/// Hears each run as the words its loud stretches stand for: a word per
/// stretch of 0.3, named by the stretch's first sample.
#[derive(Default)]
struct Ear {
    runs: Mutex<Vec<Run>>,
    fails: bool,
    /// What else the model was asked: a batch run of the whole recording
    /// (`transcribe_instruction`), its release.
    asked: Mutex<Vec<&'static str>>,
}

fn words_in(samples: &[f32]) -> String {
    let mut words = Vec::new();
    let mut in_word = false;
    for sample in samples {
        let loud = sample.abs() > 0.1;
        if loud && !in_word {
            words.push(format!("w{}", (sample * 100.0).round()));
        }
        in_word = loud;
    }
    words.join(" ")
}

fn heard(text: String) -> Transcription {
    Transcription {
        text,
        language: None,
        word_replacements: Vec::new(),
        model_id: Some("model".to_string()),
        takes_vocabulary: true,
        server: None,
    }
}

impl Transcribe for Ear {
    fn stop_recording(&self, _: &str) -> Option<Recording> {
        None
    }
    fn cancel_stream(&self) {}
    fn may_end_here(&self) -> bool {
        false
    }
    fn transcribe(
        &self,
        samples: Vec<f32>,
        _: &AppSettings,
        _: bool,
    ) -> anyhow::Result<Transcription> {
        let text = words_in(&samples);
        self.runs.lock().unwrap().push(Run::Whole(samples));
        Ok(heard(text))
    }
    fn split_recording(&self, _: &str) -> Option<Recording> {
        None
    }
    fn transcribe_text_section(
        &self,
        _: Vec<f32>,
        _: &AppSettings,
    ) -> anyhow::Result<Transcription> {
        unreachable!()
    }
    fn transcribe_instruction(
        &self,
        samples: Vec<f32>,
        _: &AppSettings,
        _: bool,
    ) -> anyhow::Result<Transcription> {
        self.asked.lock().unwrap().push("whole");
        let text = words_in(&samples);
        self.runs.lock().unwrap().push(Run::Whole(samples));
        Ok(heard(text))
    }
    fn transcribe_parts(
        &self,
        parts: Vec<Vec<f32>>,
        _: &AppSettings,
        _: bool,
    ) -> anyhow::Result<Vec<Transcription>> {
        let texts = parts.iter().map(|part| heard(words_in(part))).collect();
        self.runs.lock().unwrap().push(Run::Parts(parts));
        if self.fails {
            anyhow::bail!("the model failed");
        }
        Ok(texts)
    }
    fn release_model(&self) {
        self.asked.lock().unwrap().push("release");
    }
}

/// `part` without the silence a short part was padded with.
fn unpadded(part: &[f32]) -> &[f32] {
    let end = part
        .iter()
        .rposition(|sample| *sample != 0.0)
        .map_or(0, |last| last + 1);
    &part[..end]
}

/// Words of 400 ms and pauses of 300 ms, as `(word, ms)`: a word is a
/// loud noise whose first sample names it, a pause a soft one. The
/// timeline notes each 100 ms of it, as the sink notes each frame.
fn recording(stretches: &[(Option<u8>, usize)]) -> (Vec<f32>, Timeline) {
    let mut samples = Vec::new();
    let mut seed: u32 = 7;
    for (word, ms) in stretches {
        for index in 0..ms * 16 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f32::from((seed >> 16) as u16) / f32::from(u16::MAX) - 0.5;
            samples.push(match word {
                Some(word) if index == 0 => f32::from(*word) / 100.0,
                Some(_) => 0.3 + noise * 0.1,
                None => noise * 0.004,
            });
        }
    }
    let mut timeline = Timeline::default();
    for step in 0..=samples.len() / 1_600 {
        timeline.note(BEGAN + step as i64 * 100, step * 1_600);
    }
    (samples, timeline)
}

fn pieces_at(times: &[i64]) -> TextPieces {
    TextPieces::of(
        times
            .iter()
            .map(|at| CollectedPiece {
                id: format!("{at}"),
                text: format!("piece {at}"),
                app_name: None,
                app_id: None,
                window_title: None,
                taken_at_ms: *at,
                role: Role::Text,
                disabled: false,
                other: Default::default(),
            })
            .collect(),
    )
}

fn run(ear: &Ear, samples: &[f32], timeline: &Timeline, pieces: &TextPieces) -> (String, Spoken) {
    let planned = plan(pieces, BEGAN, samples, timeline);
    let (transcribed, spoken) = transcribe(
        ear,
        samples.to_vec(),
        &planned,
        BEGAN,
        &AppSettings::default(),
        (false, true),
        &|| false,
    );
    (transcribed.expect("transcribed").text, spoken)
}

/// Three words: 31 from 0 to 400 ms, 32 from 700 ms, 33 from 1400 ms.
fn three_words() -> (Vec<f32>, Timeline) {
    recording(&[
        (Some(31), 400),
        (None, 300),
        (Some(32), 400),
        (None, 300),
        (Some(33), 400),
    ])
}

#[test]
fn without_a_piece_inside_it_the_recording_is_one_run_sample_for_sample() {
    let (samples, timeline) = three_words();
    for pieces in [
        pieces_at(&[]),
        pieces_at(&[BEGAN - 10_000]),
        pieces_at(&[BEGAN + 60_000]),
    ] {
        let ear = Ear::default();
        let (text, spoken) = run(&ear, &samples, &timeline, &pieces);
        assert_eq!(text, "w31 w32 w33");
        assert_eq!(*ear.runs.lock().unwrap(), [Run::Whole(samples.clone())]);
        assert!(!spoken.is_cut());
    }
}

#[test]
fn a_piece_in_the_middle_runs_the_two_parts_and_every_sample_once() {
    let (samples, timeline) = three_words();
    let ear = Ear::default();
    // Pressed at 1.0 s, in the middle of the second word.
    let (text, spoken) = run(&ear, &samples, &timeline, &pieces_at(&[BEGAN + 1_000]));
    let runs = ear.runs.lock().unwrap();
    let Run::Parts(parts) = &runs[0] else {
        panic!("{runs:?}")
    };
    assert_eq!(parts.len(), 2);
    let heard: Vec<f32> = parts
        .iter()
        .flat_map(|part| unpadded(part).to_vec())
        .collect();
    assert_eq!(heard, samples, "nothing lost, nothing twice");
    // Each part shorter than a second is padded, as a short recording.
    assert!(parts.iter().all(|part| part.len() >= 16_000), "padded");
    assert_eq!(parts[1].len(), 20_000, "the short one");
    assert_eq!(*ear.asked.lock().unwrap(), ["release"]);
    // The cut lies in the pause after the word, not in the word.
    assert_eq!(
        spoken.parts,
        vec![
            SpokenPart {
                text: "w31 w32".to_string(),
                from_ms: BEGAN
            },
            SpokenPart {
                text: "w33".to_string(),
                from_ms: BEGAN + 1_000
            },
        ]
    );
    assert_eq!(text, "w31 w32 w33");
    // History keeps the cut, in the pause, not the press at 16 000.
    let cut = unpadded(&parts[0]).len();
    assert!((17_600..22_400).contains(&cut), "{cut}");
    assert_eq!(
        spoken.places,
        vec![PiecePlace {
            taken_at_ms: BEGAN + 1_000,
            place: Some(cut)
        }]
    );
}

#[test]
fn two_pieces_in_one_pause_run_no_part_between_them() {
    let (samples, timeline) = three_words();
    let ear = Ear::default();
    let (_, spoken) = run(
        &ear,
        &samples,
        &timeline,
        &pieces_at(&[BEGAN + 500, BEGAN + 600]),
    );
    let runs = ear.runs.lock().unwrap();
    let Run::Parts(parts) = &runs[0] else {
        panic!("{runs:?}")
    };
    // Two parts, both with words: the pieces share one cut.
    assert_eq!(parts.len(), 2);
    let texts: Vec<&str> = spoken.parts.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts, ["w31", "w32 w33"]);
    assert_eq!(spoken.places[0].place, spoken.places[1].place);
}

/// Loud speech, a pause, then speech `quiet` as loud: 31 from 0 to 3 s,
/// the other from 3.4 s to 5.4 s; with a cough in the loud one.
fn loud_then(quiet: f32, cough: bool) -> (Vec<f32>, Timeline) {
    let mut samples = Vec::new();
    let mut seed: u32 = 11;
    let mut noise = |amplitude: f32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (f32::from((seed >> 16) as u16) / f32::from(u16::MAX) - 0.5) * 2.0 * amplitude
    };
    for index in 0..48_000 {
        samples.push(if index == 0 { 0.31 } else { noise(0.6) });
    }
    if cough {
        for sample in &mut samples[1_000..2_600] {
            *sample = 0.95;
        }
    }
    for _ in 0..6_400 {
        samples.push(noise(0.002));
    }
    for _ in 0..32_000 {
        samples.push(noise(quiet));
    }
    let mut timeline = Timeline::default();
    for step in 0..=samples.len() / 1_600 {
        timeline.note(BEGAN + step as i64 * 100, step * 1_600);
    }
    (samples, timeline)
}

#[test]
fn a_quiet_part_after_a_loud_one_or_a_cough_is_transcribed_too() {
    for (quiet, cough) in [(0.05, false), (0.08, true)] {
        let (samples, timeline) = loud_then(quiet, cough);
        let ear = Ear::default();
        // Pressed in the pause at 3.2 s.
        let _ = run(&ear, &samples, &timeline, &pieces_at(&[BEGAN + 3_200]));
        let runs = ear.runs.lock().unwrap();
        let Run::Parts(parts) = &runs[0] else {
            panic!("{runs:?}")
        };
        let lengths: Vec<usize> = parts.iter().map(Vec::len).collect();
        assert_eq!(lengths.len(), 2, "{quiet}: {lengths:?}");
        assert_eq!(
            lengths.iter().sum::<usize>(),
            samples.len(),
            "{quiet}: every sample reached the model"
        );
    }
}

#[test]
fn where_the_parts_fail_the_whole_recording_is_run_and_the_piece_goes_behind() {
    let (samples, timeline) = three_words();
    let ear = Ear {
        fails: true,
        ..Ear::default()
    };
    let planned = plan(&pieces_at(&[BEGAN + 1_000]), BEGAN, &samples, &timeline);
    let (transcribed, spoken) = transcribe(
        &ear,
        samples.clone(),
        &planned,
        BEGAN,
        &AppSettings::default(),
        (false, true),
        &|| false,
    );
    assert_eq!(
        transcribed.expect("the whole recording").text,
        "w31 w32 w33"
    );
    assert!(!spoken.is_cut());
    // The cut stays for "Transcribe Again"; in the text the piece is
    // behind.
    assert_eq!(spoken.places, planned.places);
    assert_eq!(*ear.asked.lock().unwrap(), ["whole", "release"]);
    assert_eq!(
        pieces_at(&[BEGAN + 1_000]).text_with(&spoken.parts),
        "w31 w32 w33 piece 1800000001000"
    );
}

#[test]
fn a_cancel_while_the_parts_run_fails_without_another_run() {
    let (samples, timeline) = three_words();
    let ear = Ear {
        fails: true,
        ..Ear::default()
    };
    let planned = plan(&pieces_at(&[BEGAN + 1_000]), BEGAN, &samples, &timeline);
    let (transcribed, spoken) = transcribe(
        &ear,
        samples,
        &planned,
        BEGAN,
        &AppSettings::default(),
        (false, true),
        &|| true,
    );
    assert!(transcribed.is_err());
    assert!(!spoken.is_cut());
    assert_eq!(*ear.asked.lock().unwrap(), ["release"]);
}

#[test]
fn with_a_spoken_instruction_after_it_the_model_stays_for_the_instruction() {
    let (samples, timeline) = three_words();
    let ear = Ear::default();
    let planned = plan(&pieces_at(&[BEGAN + 1_000]), BEGAN, &samples, &timeline);
    let _ = transcribe(
        &ear,
        samples,
        &planned,
        BEGAN,
        &AppSettings::default(),
        (false, false),
        &|| false,
    );
    assert!(ear.asked.lock().unwrap().is_empty(), "not released");
}

#[test]
fn the_word_lists_check_changes_each_part_or_the_one() {
    let mut one = Spoken::whole("heard", BEGAN, Vec::new());
    one.checked("checked", |_| unreachable!());
    assert_eq!(one.parts[0].text, "checked");
    let mut two = Spoken {
        parts: vec![
            SpokenPart {
                text: "a".to_string(),
                from_ms: BEGAN,
            },
            SpokenPart {
                text: "b".to_string(),
                from_ms: BEGAN + 1,
            },
        ],
        places: Vec::new(),
        pause: false,
    };
    two.checked("ignored", |part| part.to_uppercase());
    let texts: Vec<&str> = two.parts.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts, ["A", "B"]);
}
