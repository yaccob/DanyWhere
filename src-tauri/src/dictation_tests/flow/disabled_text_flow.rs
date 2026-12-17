//! DanyWhere: his two tries of 2026-12-16 as one, and disabled text
//! (`context_collection::disabled`). A mail added to the text, an instruction
//! with nothing dictated, a result that went in (whether it arrived the app
//! can't tell); then the same instruction once more, without collecting
//! anything: it works on the whole mail again. The text stays, as already
//! disabled, until it is removed or new text is collected.

use super::pause_before_instruction_flow::{section_with_voice, INVENTED, PAUSE};
use super::*;

/// What he said after the instruction's key.
const TRANSLATE: &str = "übersetz das";

/// An instruction alone after a pause on `collection`: the model makes a
/// word up from the pause, the provider answers [`TRANSLATED`]. The ports
/// and the request.
fn try_once(collection: &Arc<ContextCollection>) -> (FakePorts, String) {
    let (ports, request) = instruction_on(
        collection.clone(),
        section_with_voice(PAUSE, 0),
        INVENTED,
        TRANSLATE,
        POLISHED,
        None,
    );
    (ports, request.expect("a request"))
}

/// Each text piece's text and whether it is disabled.
fn text_left(collection: &ContextCollection) -> Vec<(String, bool)> {
    collection
        .pieces()
        .into_iter()
        .filter(|piece| piece.role == Role::Text)
        .map(|piece| (piece.text, piece.disabled))
        .collect()
}

#[test]
fn his_two_tries_the_second_works_on_the_whole_piece_again() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(MAIL, Role::Text, BEGAN - 5_000)]);

    // The first try: the result went in, by all the app can tell.
    let (ports, first) = try_once(&collection);
    assert!(first.contains(MAIL), "{first}");
    assert!(
        !first.contains(INVENTED),
        "no word out of the pause: {first}"
    );
    assert_eq!(pasted(&ports.take_events()), [TRANSLATED]);
    assert_eq!(text_left(&collection), [(MAIL.to_string(), true)]);

    // The second, without collecting anything anew: the whole mail once
    // more, now as the text worked on last, which the instruction uses
    // only where it needs a text (`llm_request::names::LAST_TEXT`).
    let (ports, second) = try_once(&collection);
    assert!(first.contains("name=\"text\" role=\"text\""), "{first}");
    assert!(!first.contains("last_text"), "{first}");
    assert!(
        second.contains("name=\"last_text\" role=\"reference\""),
        "{second}"
    );
    assert!(!second.contains("name=\"text\""), "{second}");
    assert!(second.contains(MAIL), "{second}");
    assert_eq!(pasted(&ports.take_events()), [TRANSLATED]);
    assert_eq!(text_left(&collection), [(MAIL.to_string(), true)]);
    // History keeps the piece with the second entry too, as the text
    // worked on last, and counts no text piece used on its step.
    let entry = &ports.entries()[0];
    let kept = ports.history().entry_text_pieces(entry.id).unwrap();
    assert_eq!(kept.text_with(""), MAIL);
    assert!(kept.last_text);

    // After a restart it is still there, still disabled.
    let (again, _) = danywhere_storage::context_file::open(dir.path());
    assert_eq!(text_left(&again), [(MAIL.to_string(), true)]);
}

#[test]
fn a_dictation_or_an_instruction_with_a_dictation_leaves_the_disabled_text_out() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(MAIL, Role::Text, BEGAN - 5_000)]);
    try_once(&collection);

    // An instruction on something dictated: the dictation alone.
    let (_, request) = instruction_on(
        collection.clone(),
        tone(8_000),
        "Bis morgen.",
        TRANSLATE,
        POLISHED,
        None,
    );
    let request = request.expect("a request");
    assert!(request.contains("Bis morgen."), "{request}");
    assert!(!request.contains(MAIL), "{request}");

    // A dictation without an instruction: what was spoken alone.
    let (url, requests) = llm_server(vec![("200 OK", REPLY)]);
    let ports = FakePorts::new(Script {
        transcription: Ok("Bis morgen.".to_string()),
        ..Script::default()
    })
    .with_collection(collection.clone());
    finish(
        &ports,
        taking(
            at(&url, post_process_settings(&url)),
            post_processing(),
            collection.as_ref(),
        ),
    );
    let request = messages_of(&requests.recv_timeout(LONG).expect("a request"));
    assert!(!request.contains(MAIL), "{request}");
    assert_eq!(text_left(&collection), [(MAIL.to_string(), true)]);
}

#[test]
fn new_text_takes_the_place_of_the_disabled_text() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(MAIL, Role::Text, BEGAN - 5_000)]);
    try_once(&collection);
    collection
        .add_as(
            NewPiece {
                text: PARAGRAPH.to_string(),
                app_name: Some("Mail".to_string()),
                app_id: None,
                window_title: None,
            },
            Role::Text,
            BEGAN - 1_000,
        )
        .unwrap();
    assert_eq!(text_left(&collection), [(PARAGRAPH.to_string(), false)]);
    let (_, request) = try_once(&collection);
    assert!(request.contains(PARAGRAPH), "{request}");
    assert!(!request.contains(MAIL), "{request}");
}

/// A cancel or a failed post-processing leaves new text new, as before.
#[test]
fn a_failed_instruction_leaves_the_text_new() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(MAIL, Role::Text, BEGAN - 5_000)]);
    let (ports, _) = instruction_on(
        collection.clone(),
        section_with_voice(PAUSE, 0),
        INVENTED,
        TRANSLATE,
        r#"{"error":"down"}"#,
        None,
    );
    assert!(pasted(&ports.take_events()).is_empty());
    assert_eq!(text_left(&collection), [(MAIL.to_string(), false)]);
}

/// Speech the detector heard before the key whose transcript came back
/// empty (a noise beside the start sound, a made-up text dropped by
/// `speech_pace`) leaves the instruction alone, as a pause does: it works on
/// the disabled text once more, as the text worked on last (A226). Seen
/// three times in a row on a Mac on 2026-12-17, where nothing came out.
#[test]
fn speech_before_the_key_that_gave_no_word_takes_the_disabled_text_again() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(MAIL, Role::Text, BEGAN - 5_000)]);
    try_once(&collection);
    // 400 ms of voice, which the model made nothing of.
    let (ports, request) = instruction_on(
        collection.clone(),
        section_with_voice(PAUSE, 25),
        "",
        TRANSLATE,
        POLISHED,
        None,
    );
    let request = request.expect("a request");
    assert!(request.contains(MAIL), "{request}");
    assert!(
        request.contains("name=\"last_text\" role=\"reference\""),
        "{request}"
    );
    let events = ports.take_events();
    assert_eq!(pasted(&events), [TRANSLATED]);
    assert!(raised(&events).is_empty(), "{events:?}");
    assert_eq!(text_left(&collection), [(MAIL.to_string(), true)]);
    // White space only is no word either.
    let (_, request) = instruction_on(
        collection.clone(),
        section_with_voice(PAUSE, 25),
        " \n",
        TRANSLATE,
        POLISHED,
        None,
    );
    assert!(request.expect("a request").contains(MAIL));
    // No audio before the key at all: it takes it again, as before.
    let (_, request) = instruction_on(collection.clone(), tone(0), "", TRANSLATE, POLISHED, None);
    assert!(request.expect("a request").contains(MAIL));
}

/// The same with text that is still new: it went along before already, as
/// the text to work on, and is disabled once the result went in.
#[test]
fn speech_before_the_key_that_gave_no_word_works_on_new_text() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(MAIL, Role::Text, BEGAN - 5_000)]);
    let (ports, request) = instruction_on(
        collection.clone(),
        section_with_voice(PAUSE, 25),
        "",
        TRANSLATE,
        POLISHED,
        None,
    );
    let request = request.expect("a request");
    assert!(request.contains(MAIL), "{request}");
    assert!(request.contains("name=\"text\" role=\"text\""), "{request}");
    assert_eq!(pasted(&ports.take_events()), [TRANSLATED]);
    assert_eq!(text_left(&collection), [(MAIL.to_string(), true)]);
}

/// Speech before the key that the model wrote a text of is a dictation: the
/// instruction works on it, and the disabled text stays out.
#[test]
fn speech_before_the_key_with_a_word_leaves_the_disabled_text_out() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(MAIL, Role::Text, BEGAN - 5_000)]);
    try_once(&collection);
    let (_, request) = instruction_on(
        collection.clone(),
        section_with_voice(PAUSE, 25),
        "Bis morgen.",
        TRANSLATE,
        POLISHED,
        None,
    );
    let request = request.expect("a request");
    assert!(request.contains("Bis morgen."), "{request}");
    assert!(!request.contains(MAIL), "{request}");
    assert_eq!(text_left(&collection), [(MAIL.to_string(), true)]);
}

/// An instruction alone on the disabled text whose post-processing failed:
/// nothing goes in, the text stays disabled, and the notice says that the
/// same instruction takes it again, not that the next dictation does.
#[test]
fn a_failed_instruction_on_the_disabled_text_says_it_stays_disabled() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(MAIL, Role::Text, BEGAN - 5_000)]);
    try_once(&collection);
    let (ports, _) = instruction_on(
        collection.clone(),
        section_with_voice(PAUSE, 0),
        INVENTED,
        TRANSLATE,
        r#"{"error":"down"}"#,
        None,
    );
    let events = ports.take_events();
    assert!(pasted(&events).is_empty(), "{events:?}");
    let notice = raised(&events).pop().expect("a notice");
    assert_eq!(notice.code, NoticeCode::PostProcessFailed);
    let detail: serde_json::Value =
        serde_json::from_str(notice.detail.as_deref().expect("a detail")).unwrap();
    assert_eq!(detail["pieces_kept"], "stay_disabled", "{detail}");
    assert_eq!(text_left(&collection), [(MAIL.to_string(), true)]);
}
