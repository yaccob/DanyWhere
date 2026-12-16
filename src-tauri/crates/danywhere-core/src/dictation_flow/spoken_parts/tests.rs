use std::sync::Mutex;

use super::{plan, transcribe, Spoken};
use crate::context_collection::{CollectedPiece, Role, SpokenPart, TextPieces};
use crate::dictation_flow::ports::{Recording, Transcribe};
use crate::recording_cuts::{PiecePlace, Timeline};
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
        _: Vec<f32>,
        _: &AppSettings,
        _: bool,
    ) -> anyhow::Result<Transcription> {
        unreachable!()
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
    fn release_model(&self) {}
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
        false,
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
    assert_eq!(parts.concat(), samples, "nothing lost, nothing twice");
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
    assert_eq!(
        spoken.places,
        vec![PiecePlace {
            taken_at_ms: BEGAN + 1_000,
            place: Some(16_000)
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
    // Three parts, the one between the pieces only the pause's rest: run
    // are the two with words.
    assert_eq!(spoken.parts.len(), 3);
    assert_eq!(parts.len(), 2);
    let texts: Vec<&str> = spoken.parts.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts, ["w31", "", "w32 w33"]);
}

#[test]
fn a_failure_of_one_part_fails_the_transcription() {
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
        false,
    );
    assert!(transcribed.is_err());
    assert!(!spoken.is_cut());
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
    };
    two.checked("ignored", |part| part.to_uppercase());
    let texts: Vec<&str> = two.parts.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts, ["A", "B"]);
}
