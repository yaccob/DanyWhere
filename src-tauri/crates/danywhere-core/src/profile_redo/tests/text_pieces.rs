//! DanyWhere: a dictation redone for the profile of the application it goes
//! into, whose dictation put text pieces in with what was spoken
//! (`context_collection::text`): the redo puts them in again, in the
//! dictation's order, on every way; where its post-processing fails, what
//! was spoken goes in alone. Without text pieces nothing changes.

use super::*;
use crate::history_entry::{EntryTextPiece, EntryTextPieces};
use crate::profile_redo::testing::{FakeRedo, RedoCall};

const PARAGRAPH: &str = "Der Vertrag läuft bis März.";

/// A paragraph collected before the recording, which began at 1000.
fn paragraph_before() -> EntryTextPieces {
    EntryTextPieces {
        spoken_parts: Vec::new(),
        pieces: vec![EntryTextPiece {
            text: PARAGRAPH.to_string(),
            app: Some("Mail".to_string()),
            taken_at_ms: 500,
            ..Default::default()
        }],
        spoken_from_ms: 1000,
    }
}

fn ports_for(settings: &AppSettings, e: &HistoryEntry) -> FakeRedo {
    let made = made_in_defaults(settings, e.id, end_with(false), true);
    let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    ports.entry_text_pieces = paragraph_before();
    ports
}

fn post_processed_texts(ports: &FakeRedo) -> Vec<String> {
    ports
        .take()
        .into_iter()
        .filter_map(|call| match call {
            RedoCall::PostProcess { transcription, .. } => Some(transcription),
            _ => None,
        })
        .collect()
}

#[test]
fn post_processed_again_the_pieces_go_in_with_what_was_spoken() {
    let settings = choosing_mail(formal);
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let ports = ports_for(&settings, &e);
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert_eq!(insert.text.as_deref(), Some("POLISHED"));
    assert_eq!(
        post_processed_texts(&ports),
        [format!("{PARAGRAPH}\n\nhallo")]
    );
}

#[test]
fn a_redo_that_fails_puts_in_what_was_spoken_alone() {
    let settings = choosing_mail(formal);
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let mut ports = ports_for(&settings, &e);
    ports.post_processed = Err(PostProcessFailure::unknown());
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert_eq!(insert.text.as_deref(), Some("hallo"));
    assert!(insert.post_process_failure.is_some());
}

#[test]
fn without_post_processing_the_redo_puts_in_the_one_text() {
    // The profile in front never post-processes: the redo takes the
    // transcript, with the pieces as its dictation had them.
    let settings = choosing_mail(|mail| {
        mail.post_process_mode = crate::settings::PostProcessMode::Never;
    });
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let ports = ports_for(&settings, &e);
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert_eq!(
        insert.text.as_deref(),
        Some(format!("{PARAGRAPH}\n\nhallo").as_str())
    );
}

#[test]
fn transcribed_again_the_pieces_go_in_with_the_new_transcript() {
    let settings = choosing_mail(|mail| {
        mail.selected_model = "whisper".to_string();
    });
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let mut ports = ports_for(&settings, &e);
    ports.heard = "neu gehört".to_string();
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    let calls = ports.take();
    let sent: Vec<&String> = calls
        .iter()
        .filter_map(|call| match call {
            RedoCall::PostProcess { transcription, .. } => Some(transcription),
            _ => None,
        })
        .collect();
    assert_eq!(sent, [&format!("{PARAGRAPH}\n\nneu gehört")]);
}

#[test]
fn without_text_pieces_the_redo_sends_the_transcript_exactly() {
    let settings = choosing_mail(formal);
    let e = entry(vec![
        transcription("  hallo  "),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    assert_eq!(post_processed_texts(&ports), ["  hallo  ".to_string()]);
}

#[test]
fn transcribed_again_and_nothing_heard_never_puts_the_pieces_in_over_what_was_spoken() {
    let settings = choosing_mail(|mail| {
        mail.selected_model = "whisper".to_string();
    });
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let mut ports = ports_for(&settings, &e);
    ports.heard = String::new();
    let insert = for_insert(&ports, &e, &settings, &|_| {});
    let calls = ports.take();
    // The entry keeps "hallo": nothing overwrites its transcript, and
    // nothing goes out.
    assert!(
        !calls
            .iter()
            .any(|call| matches!(call, RedoCall::UpdateTranscription { .. })),
        "{calls:?}"
    );
    assert!(
        !calls
            .iter()
            .any(|call| matches!(call, RedoCall::PostProcess { .. })),
        "{calls:?}"
    );
    assert_ne!(
        insert.and_then(|insert| insert.text).as_deref(),
        Some(PARAGRAPH)
    );
}

#[test]
fn an_instruction_alone_redone_for_a_profile_that_never_post_processes_puts_in_no_piece() {
    // "Translate that" on a mail added to the text: nothing spoken, the
    // translation is the entry's text.
    let settings = choosing_mail(|mail| {
        mail.post_process_mode = crate::settings::PostProcessMode::Never;
    });
    let e = entry(vec![
        transcription(""),
        test_version("Can we move it?", VersionAuthor::Ai),
    ]);
    let ports = ports_for(&settings, &e);
    let text = for_insert(&ports, &e, &settings, &|_| {}).and_then(|insert| insert.text);
    // The dictation's own result goes in, never the untranslated mail.
    assert_ne!(text.as_deref(), Some(PARAGRAPH));
    assert!(text.is_none(), "{text:?}");
}

/// The parts of the paragraph before and `spoken`, as a query carries them.
fn paragraph_and(spoken: &str) -> Vec<crate::context_collection::TextPart> {
    use crate::context_collection::{PartKind, TextPart};
    vec![
        TextPart {
            kind: PartKind::Piece {
                app: Some("Mail".to_string()),
            },
            text: PARAGRAPH.to_string(),
        },
        TextPart {
            kind: PartKind::Spoken,
            text: spoken.to_string(),
        },
    ]
}

#[test]
fn post_processed_again_each_part_goes_by_itself() {
    let settings = choosing_mail(formal);
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let ports = ports_for(&settings, &e);
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    assert_eq!(ports.text_parts(), [paragraph_and("hallo")]);
}

#[test]
fn transcribed_again_each_part_goes_by_itself_with_the_new_transcript() {
    let settings = choosing_mail(|mail| {
        mail.selected_model = "whisper".to_string();
    });
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let mut ports = ports_for(&settings, &e);
    ports.heard = "neu gehört".to_string();
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    assert_eq!(ports.text_parts(), [paragraph_and("neu gehört")]);
}

#[test]
fn without_text_pieces_a_redo_sends_no_parts() {
    let settings = choosing_mail(formal);
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    assert_eq!(ports.text_parts(), [Vec::new()]);
}
