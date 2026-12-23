//! A redo at a dictation's end whose entry isn't in History yet
//! (`profile_redo::on_its_way`): it asks and shows what a redo of a saved
//! entry does and gives the same text, and stores the same with the entry,
//! in the same order, once that is saved.

use std::sync::Arc;

use super::super::on_its_way::{for_insert_on_its_way, OnItsWay};
use super::super::testing::{FakeRedo, RedoCall};
use super::*;
use crate::dictation_flow::saving::Saving;
use crate::history_entry::{EntryTextPiece, EntryTextPieces};
use crate::post_process_failure::FailureReason;

/// The entry's number once it is saved.
const ID: i64 = 7;

/// How many jobs History had been handed before the entry's.
const EARLIER_JOBS: u64 = 3;

/// Whether `call` changes History, or what is remembered under an entry's
/// number.
fn stores(call: &RedoCall) -> bool {
    !matches!(call, RedoCall::PostProcess { .. } | RedoCall::Transcribe(_))
}

/// Everything `ports` were told to keep with an entry, beside the calls.
fn kept(ports: &FakeRedo) -> impl PartialEq + std::fmt::Debug {
    // A failed request says when it was made.
    let requests: Vec<_> = ports
        .failed_requests_kept()
        .into_iter()
        .map(|(id, request)| (id, request.kind, request.server, request.provider))
        .collect();
    (
        ports.outcomes_kept(),
        ports.replacements_kept(),
        ports.kept_text_pieces(),
        ports.servers_kept(),
        ports.failed_steps_kept(),
        requests,
    )
}

fn text_pieces() -> EntryTextPieces {
    EntryTextPieces {
        pieces: vec![EntryTextPiece {
            text: "a piece".to_string(),
            taken_at_ms: 1,
            ..Default::default()
        }],
        spoken_from_ms: 2,
        ..Default::default()
    }
}

/// Runs the redo with `ports` twice, once for a saved entry and once for
/// one on its way.
fn compare(case: &str, change: fn(&mut ProfileValues), ports: impl Fn(&mut FakeRedo)) {
    let settings = choosing_mail(change);
    let mut saved = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    saved.id = ID;
    let ports_for = |made: Option<MadeWith>| {
        let mut fake = FakeRedo::new(settings.clone(), Some("com.apple.mail"), made);
        fake.entry_text_pieces = text_pieces();
        ports(&mut fake);
        fake
    };
    let made = |id| made_in_defaults(&settings, id, end_with(false), true);

    let as_ever = ports_for(Some(made(ID)));
    let mut expected = None;
    let shown_as_ever = shown_while(|show| {
        expected = for_insert(&as_ever, &saved, &settings, show);
    });
    let (writes, asks): (Vec<_>, Vec<_>) = as_ever.take().into_iter().partition(stores);

    // Nobody remembers it yet, and what History keeps of it isn't read.
    let mut unsaved = ports_for(None);
    let pieces = std::mem::take(&mut unsaved.entry_pieces);
    let text_pieces = std::mem::take(&mut unsaved.entry_text_pieces);
    let dictation = OnItsWay {
        entry: HistoryEntry { id: 0, ..saved },
        made: made(0),
        pieces,
        text_pieces,
        saving: Arc::new(Saving::begun(
            "handy-1.opus".to_string(),
            Default::default(),
            EARLIER_JOBS,
        )),
    };
    let mut result = None;
    let shown = shown_while(|show| {
        result = Some(for_insert_on_its_way(&unsaved, &dictation, &settings, show));
    });
    let (insert, to_store) = result.expect("ran");
    assert_eq!(insert, expected, "{case}");
    assert_eq!(shown, shown_as_ever, "{case}");
    assert_eq!(unsaved.pieces_sent(), as_ever.pieces_sent(), "{case}");
    // Its context waits for the entries before its own alone.
    let waits = |ports: &FakeRedo| ports.waits_for();
    let requests = waits(&unsaved).len();
    assert_eq!(
        waits(&unsaved),
        vec![Some(EARLIER_JOBS); requests],
        "{case}"
    );
    assert_eq!(waits(&as_ever), vec![None; requests], "{case}");
    assert_eq!(unsaved.take(), asks, "{case}: nothing is stored yet");
    let nothing = ports_for(None);
    assert!(kept(&unsaved) == kept(&nothing), "{case}: nor kept");

    dictation.saving.over(Some(ID), None);
    if let Some(to_store) = to_store {
        to_store.store(&unsaved);
    }
    assert_eq!(unsaved.take(), writes, "{case}");
    let (left, right) = (kept(&unsaved), kept(&as_ever));
    assert!(left == right, "{case}: {left:?} instead of {right:?}");
}

#[test]
fn a_redo_before_the_entry_is_saved_does_what_one_after_does() {
    compare("the same profile's values", |_| {}, |_| {});
    compare("post-processed again", formal, |_| {});
    compare("post-processing fails", formal, |ports| {
        ports.post_processed = Err(PostProcessFailure::new(
            &AppSettings::default(),
            FailureReason::Unreachable,
        ));
    });
    compare("with pieces of the context", formal, |ports| {
        ports.entry_pieces = vec![crate::collected_context::ContextPiece {
            text: "context".to_string(),
            app: None,
        }];
    });
    let never: fn(&mut ProfileValues) =
        |mail| mail.post_process_mode = crate::settings::PostProcessMode::Never;
    compare("not post-processed there", never, |_| {});
    let whisper: fn(&mut ProfileValues) = |mail| mail.selected_model = "whisper".to_string();
    compare("transcribed again", whisper, |ports| {
        ports.heard_by = Some(crate::history_versions::StepServer::here(
            Some("trooper-frankfurt".to_string()),
            crate::history_versions::ServerPart::Failed,
            true,
        ));
    });
    compare("transcribing fails", whisper, |ports| {
        ports.transcription_fails = true;
        ports.heard_by = Some(crate::history_versions::StepServer::here(
            Some("trooper-frankfurt".to_string()),
            crate::history_versions::ServerPart::Failed,
            true,
        ));
    });
}

/// An entry that couldn't be saved gets nothing of its redo stored, and
/// the text it went in with stays as it was.
#[test]
fn nothing_is_stored_for_an_entry_that_could_not_be_saved() {
    let settings = choosing_mail(formal);
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), None);
    let dictation = OnItsWay {
        entry: e,
        made: made_in_defaults(&settings, 0, end_with(false), true),
        pieces: Vec::new(),
        text_pieces: Default::default(),
        saving: Arc::new(Saving::begun(
            "handy-1.opus".to_string(),
            Default::default(),
            EARLIER_JOBS,
        )),
    };
    let (insert, to_store) = for_insert_on_its_way(&ports, &dictation, &settings, &|_| {});
    assert_eq!(
        insert.and_then(|insert| insert.text).as_deref(),
        Some("POLISHED")
    );
    ports.take();
    dictation.saving.over(None, None);
    to_store.expect("something to store").store(&ports);
    assert_eq!(ports.take(), []);
}
