//! "Insert" while the redo at a dictation's end waits for a language model
//! (`crate::insert_now`): the last finished text goes in, with the values
//! of the application's profile.

use super::super::testing::{FakeRedo, RedoCall};
use super::*;
use crate::insert_now::{unless_asked, AskedFor, InsertNow, Offer, Offers, Waiting};
use std::sync::Arc;
use std::time::Duration;

struct Newest;

impl Offers for Newest {
    fn newest(&self) -> u64 {
        1
    }
    fn busy(&self) -> bool {
        false
    }
    fn told(&self, _offer: Offer) {}
}

/// Clicks "Insert" while a request is out, as [`FakeRedo`] runs it.
fn click(board: &InsertNow) {
    let clicks = std::thread::spawn({
        let board = board.clone();
        move || {
            while !board.ask(board.offer().turn) {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    });
    let ended = crate::runtime::block_on(unless_asked(std::future::pending::<()>()));
    assert_eq!(ended, Err(AskedFor));
    clicks.join().unwrap();
}

fn board() -> (InsertNow, Arc<Waiting>) {
    let board = InsertNow::offering_after(Duration::ZERO);
    let waiting = board.waiting(1, Newest);
    (board, waiting)
}

fn polished_entry() -> HistoryEntry {
    entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ])
}

#[test]
fn asked_for_while_it_post_processes_again_the_dictations_own_text_goes_in() {
    let settings = choosing_mail(formal);
    let e = polished_entry();
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let (board, waiting) = board();
    *ports.before_post_process.lock().unwrap() = Some(Box::new(move |_| click(&board)));
    let _section = waiting.section(true);
    let insert = waiting
        .scope_blocking(|| for_insert(&ports, &e, &settings, &|_| {}))
        .expect("choosing");
    assert_eq!(insert.text, None, "the text as the dictation made it");
    assert_eq!(insert.post_process_failure, None);
    assert!(insert.other_profile, "with the application's values");
    let calls = ports.take();
    assert!(
        matches!(calls.as_slice(), [RedoCall::PostProcess { .. }]),
        "nothing stored in place of its text: {calls:?}"
    );
}

#[test]
fn asked_for_after_it_was_transcribed_again_the_new_transcript_goes_in() {
    let settings = choosing_mail(|mail| {
        formal(mail);
        mail.selected_model = "whisper".to_string();
    });
    let e = polished_entry();
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    ports.heard = "hallo noch einmal".to_string();
    let (board, waiting) = board();
    *ports.before_post_process.lock().unwrap() = Some(Box::new(move |_| click(&board)));
    let _section = waiting.section(true);
    let insert = waiting
        .scope_blocking(|| for_insert(&ports, &e, &settings, &|_| {}))
        .expect("choosing");
    assert_eq!(insert.text.as_deref(), Some("hallo noch einmal"));
    assert_eq!(insert.post_process_failure, None);
    let calls = ports.take();
    assert!(
        calls.iter().any(|call| matches!(
            call,
            RedoCall::UpdateTranscription { transcription, post_processed: None, post_process_requested: false, .. }
                if transcription == "hallo noch einmal"
        )),
        "{calls:?}"
    );
}

/// One asked for its text before begins no redo that takes its time, and
/// still goes in with the values of the application's profile.
#[test]
fn a_dictation_asked_for_before_is_neither_transcribed_nor_sent_again() {
    for transcribes in [false, true] {
        let settings = choosing_mail(|mail| {
            formal(mail);
            if transcribes {
                mail.selected_model = "whisper".to_string();
            }
        });
        let e = polished_entry();
        let made = made_in_defaults(&settings, e.id, end_with(false), true);
        let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        let (board, waiting) = board();
        let _section = waiting.section(true);
        let insert = waiting
            .scope_blocking(|| {
                click(&board);
                for_insert(&ports, &e, &settings, &|_| panic!("nothing runs"))
            })
            .expect("choosing");
        assert_eq!(insert.text, None);
        assert!(insert.other_profile);
        assert!(ports.take().is_empty());
    }
}
