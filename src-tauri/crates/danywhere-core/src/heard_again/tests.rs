use super::hear;
use crate::history_entry::{EntryTextPiece, EntryTextPieces};
use crate::transcription_result::Transcription;

const BEGAN: i64 = 1_800_000_000_000;

fn heard(text: String) -> Transcription {
    Transcription {
        text,
        language: None,
        word_replacements: Vec::new(),
        model_id: None,
        takes_vocabulary: true,
        server: None,
    }
}

/// An entry whose one piece stands at `place` in its recording.
fn with_piece(place: i64) -> EntryTextPieces {
    EntryTextPieces {
        pieces: vec![EntryTextPiece {
            text: "Einschub".to_string(),
            taken_at_ms: BEGAN + 2_000,
            recording_place: Some(place),
            ..Default::default()
        }],
        spoken_from_ms: BEGAN,
    }
}

#[test]
fn each_part_is_heard_by_itself_and_padded_where_short() {
    let samples = vec![0.5; 40_000];
    let mut runs = Vec::new();
    let again = hear(
        samples,
        &with_piece(32_000),
        &mut |part| {
            runs.push(part.len());
            Ok(Some(heard(format!("{} samples", part.len()))))
        },
        &|| false,
    )
    .unwrap()
    .unwrap();
    assert_eq!(runs, [32_000, 20_000]);
    assert_eq!(again.parts.len(), 2);
    assert_eq!(again.parts[1].from_ms, BEGAN + 2_000);
    assert_eq!(again.places[0].place, Some(32_000));
}

#[test]
fn a_part_that_fails_has_the_whole_recording_heard_and_the_piece_behind() {
    let mut runs = Vec::new();
    let again = hear(
        vec![0.5; 40_000],
        &with_piece(32_000),
        &mut |part| {
            runs.push(part.len());
            if part.len() == 20_000 {
                anyhow::bail!("the model failed")
            }
            Ok(Some(heard("Alles gut.".to_string())))
        },
        &|| false,
    )
    .unwrap()
    .unwrap();
    assert_eq!(runs, [32_000, 20_000, 40_000]);
    assert_eq!(again.transcription.text, "Alles gut.");
    assert_eq!(again.places[0].place, Some(40_000));
    assert_eq!(
        with_piece(40_000).text_with_parts(&again.parts),
        "Alles gut.\n\nEinschub"
    );
}

#[test]
fn a_cancel_runs_nothing_more() {
    let mut runs = 0;
    let again = hear(
        vec![0.5; 40_000],
        &with_piece(32_000),
        &mut |_| {
            runs += 1;
            anyhow::bail!("cancelled")
        },
        &|| true,
    );
    assert!(again.is_err());
    assert_eq!(runs, 1);
}

#[test]
fn without_a_piece_inside_the_recording_is_one_run_of_every_sample() {
    let samples: Vec<f32> = (0..8_000).map(|i| i as f32 / 8_000.0).collect();
    let mut got = Vec::new();
    let again = hear(
        samples.clone(),
        &with_piece(8_000),
        &mut |part| {
            got = part;
            Ok(Some(heard("x".to_string())))
        },
        &|| false,
    )
    .unwrap()
    .unwrap();
    assert_eq!(got, samples, "the same audio, unpadded, as before");
    assert_eq!(again.parts.len(), 1);
}
