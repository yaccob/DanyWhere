//! DanyWhere: what becomes of the collected pieces after a dictation, by
//! the rule of the exit it takes (`workflow::Pieces`): the workflow's
//! defaults with the exit's own deviation laid over them, for the text
//! pieces and the context apart, each with whether they go along and what
//! becomes of them afterwards. Every combination of the four values under
//! each way a dictation ends: what the request carries, what goes in and
//! what the collection holds afterwards. Fakes as in the other flow tests,
//! real History, a real collection in a folder of its own and real
//! post-processing against a local server.

use super::*;
use danywhere_core::context_collection::{CollectedPieces, NoCollection};
use danywhere_core::dictation_snapshot::build_with;
use danywhere_core::end_steps::ExitSteps;
use danywhere_core::workflow::{After, PiecesOverride, RuleOverride};

/// What was spoken in these dictations.
const SPOKEN: &str = "und noch zwei Sätze.";

/// What becomes of one kind of pieces afterwards, as a value to loop over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    Disabled,
    Removed,
    Kept,
}

const THEN: [Then; 3] = [Then::Disabled, Then::Removed, Then::Kept];

impl Then {
    fn after(self) -> After {
        match self {
            Then::Disabled => After::Disabled,
            Then::Removed => After::Removed,
            Then::Kept => After::Kept,
        }
    }
}

/// One exit's rule for the pieces, all four values written.
#[derive(Clone, Copy, Debug)]
struct Rule {
    text_along: bool,
    text_after: Then,
    context_along: bool,
    context_after: Then,
}

impl Rule {
    /// Every combination: 2 × 3 × 2 × 3.
    fn all() -> Vec<Rule> {
        let mut all = Vec::new();
        for text_along in [true, false] {
            for text_after in THEN {
                for context_along in [true, false] {
                    for context_after in THEN {
                        all.push(Rule {
                            text_along,
                            text_after,
                            context_along,
                            context_after,
                        });
                    }
                }
            }
        }
        all
    }

    /// The factory's rule (`workflow::Pieces::factory`).
    fn factory() -> Rule {
        Rule {
            text_along: true,
            text_after: Then::Disabled,
            context_along: true,
            context_after: Then::Kept,
        }
    }

    fn deviation(self) -> PiecesOverride {
        let rule = |along: bool, then: Then| RuleOverride {
            along: Some(along),
            after: Some(then.after()),
            ..RuleOverride::default()
        };
        PiecesOverride {
            text: Some(rule(self.text_along, self.text_after)),
            context: Some(rule(self.context_along, self.context_after)),
            ..PiecesOverride::default()
        }
    }
}

/// How a dictation ends, as the flow tells the collection
/// (`context_collection::Outcome`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// Its result went into the application.
    Inserted,
    /// "End Without Inserting": its result went onto the clipboard.
    Copied,
    /// Without Accessibility its result waits in History.
    Kept,
    /// The paste failed.
    Failed,
    /// The person cancelled it while it was transcribed.
    Cancelled,
    /// Its post-processing gave no result.
    NoResult,
}

const WAYS: [Way; 6] = [
    Way::Inserted,
    Way::Copied,
    Way::Kept,
    Way::Failed,
    Way::Cancelled,
    Way::NoResult,
];

impl Way {
    fn outcome(self) -> Outcome {
        match self {
            Way::Inserted => Outcome::Inserted,
            Way::Copied => Outcome::Copied,
            Way::Kept => Outcome::Kept,
            Way::Failed => Outcome::Failed,
            // A cancel before the text went in ends as without a result.
            Way::Cancelled => Outcome::Failed,
            Way::NoResult => Outcome::PostProcessingWithoutResult,
        }
    }

    /// Whether a result with the pieces went in (`Outcome::disables`).
    fn result_in(self) -> bool {
        matches!(self, Way::Inserted | Way::Copied | Way::Kept)
    }

    /// Whether the request went out and came back with a result.
    fn answered(self) -> bool {
        !matches!(self, Way::Cancelled | Way::NoResult)
    }

    fn script(self) -> Script {
        let mut script = Script {
            transcription: Ok(SPOKEN.to_string()),
            ..Script::default()
        };
        match self {
            Way::Copied => {
                script.copy_requested = true;
                script.clipboard_reason = Some(ClipboardReason::CopyLast);
            }
            Way::Failed => script.paste = Err("the paste failed".into()),
            Way::Cancelled => script.cancel_at = Some(CancelAt::Transcribing),
            _ => {}
        }
        script
    }

    fn settings(self, url: &str) -> AppSettings {
        let mut settings = if self == Way::NoResult {
            post_process_settings(&no_server())
        } else {
            at(url, post_process_settings(url))
        };
        if self == Way::Kept {
            danywhere_core::accessibility_choice::apply_no_accessibility_mode(&mut settings);
        }
        settings
    }
}

/// The snapshot of a dictation with `settings` that ends as `end`, taking
/// from `collection` when its recording ends, with the exit its end takes
/// deviating from the workflow's defaults by `rule`.
fn taking_by(
    settings: AppSettings,
    end: EndChoice,
    collection: &dyn CollectedPieces,
    rule: Rule,
) -> DictationSnapshot {
    let mut stored = settings;
    ensure_profiles(&mut stored);
    fn inputs<'a>(
        stored: &'a AppSettings,
        end: &'a EndChoice,
        collected: &'a dyn CollectedPieces,
    ) -> SnapshotInputs<'a> {
        SnapshotInputs {
            recording_began_ms: BEGAN,
            stored,
            own_profile: None,
            end,
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected,
        }
    }
    // The exit as its end makes it today, with the rule laid over it.
    let plain = build(inputs(&stored, &end, &NoCollection));
    let mut exit = ExitSteps::of_end(&plain.end, plain.values.post_process_mode);
    exit.pieces = Some(rule.deviation());
    build_with(inputs(&stored, &end, collection), Some(exit))
}

/// Where a piece is afterwards: gone, new or disabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Left {
    Gone,
    New,
    Disabled,
}

/// Where the piece `text` of `role` is in `collection`.
pub(super) fn where_is(collection: &ContextCollection, text: &str, role: Role) -> Left {
    match collection
        .pieces()
        .into_iter()
        .find(|piece| piece.text == text && piece.role == role)
    {
        None => Left::Gone,
        Some(piece) if piece.disabled => Left::Disabled,
        Some(_) => Left::New,
    }
}

/// Where a piece of a kind that went along (`along`) by `then` is after a
/// dictation whose result went in (`applies`) or not.
fn expected(along: bool, then: Then, applies: bool) -> Left {
    if !along || !applies {
        return Left::New;
    }
    match then {
        Then::Disabled => Left::Disabled,
        Then::Removed => Left::Gone,
        Then::Kept => Left::New,
    }
}

/// Runs a dictation with one text piece ([`PARAGRAPH`]) and one context
/// piece ([`CONTEXT_MAIL`]) that ends `way` by `rule`, and checks what the
/// request carried, what went in and what the collection holds afterwards.
/// Returns what differed, one line each.
fn check(rule: Rule, way: Way) -> Vec<String> {
    let mut wrong = Vec::new();
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(
        dir.path(),
        &[
            (PARAGRAPH, Role::Text, BEGAN - 5_000),
            (CONTEXT_MAIL, Role::Context, BEGAN - 4_000),
        ],
    );
    let (url, requests) = llm_server(vec![("200 OK", REPLY)]);
    let ports = FakePorts::new(way.script()).with_collection(collection.clone());
    finish(
        &ports,
        taking_by(
            way.settings(&url),
            post_processing(),
            collection.as_ref(),
            rule,
        ),
    );
    let request = requests
        .recv_timeout(Duration::from_millis(500))
        .ok()
        .map(|request| messages_of(&request));
    let mut say = |what: String| wrong.push(format!("{rule:?} {way:?}: {what}"));

    // What the request carried.
    if way.answered() {
        match &request {
            None => say("no request".to_string()),
            Some(request) => {
                let text = request.contains(&format!(
                    "<part number=\"1\" kind=\"selected\" from=\"Mail\">\n{PARAGRAPH}\n</part>\n<part number=\"2\" kind=\"spoken\">\n{SPOKEN}\n</part>"
                ));
                let any_text = request.contains(PARAGRAPH) || request.contains("kind=\"selected\"");
                if rule.text_along && !text {
                    say("the text piece didn't go before what was spoken".to_string());
                }
                if !rule.text_along && any_text {
                    say("a text piece went along".to_string());
                }
                if request.contains(CONTEXT_MAIL) != rule.context_along {
                    say(format!(
                        "the context went along: {}",
                        request.contains(CONTEXT_MAIL)
                    ));
                }
            }
        }
    }

    // What went in.
    let events = ports.take_events();
    let went_in = pasted(&events);
    match way {
        Way::Inserted if went_in != [ANSWERED] => say(format!("pasted {went_in:?}")),
        // Only what was spoken goes in; the pieces stay.
        Way::NoResult if went_in != [SPOKEN] => say(format!("pasted {went_in:?}")),
        Way::Cancelled if !went_in.is_empty() => say(format!("pasted {went_in:?}")),
        _ => {}
    }
    // The pill shows the text pieces crossed out where they stay behind.
    let pill = ports.text_goes_told();
    if pill.last() != Some(&rule.text_along) {
        say(format!("the pill was told the text goes: {pill:?}"));
    }
    let told = ports.pieces_over();
    if rule.text_along && told != [way.outcome()] {
        say(format!("the text pieces were told {told:?}"));
    }

    // What the collection holds afterwards.
    let text = where_is(&collection, PARAGRAPH, Role::Text);
    let want = expected(rule.text_along, rule.text_after, way.result_in());
    if text != want {
        say(format!("the text piece is {text:?}, not {want:?}"));
    }
    let context = where_is(&collection, CONTEXT_MAIL, Role::Context);
    let want = expected(
        rule.context_along,
        rule.context_after,
        way.result_in() && way.answered(),
    );
    if context != want {
        say(format!("the context piece is {context:?}, not {want:?}"));
    }
    // After a restart it reads the same.
    let (again, _) = danywhere_storage::context_file::open(dir.path());
    if where_is(&again, PARAGRAPH, Role::Text) != text
        || where_is(&again, CONTEXT_MAIL, Role::Context) != context
    {
        say("the file holds another state".to_string());
    }
    // What a next dictation takes: the pieces that are new, by the factory's
    // rule.
    let next = taking_by(
        post_process_settings(&no_server()),
        post_processing(),
        collection.as_ref(),
        Rule::factory(),
    );
    let next_text = !next.text_pieces.is_empty();
    if next_text != (text == Left::New) {
        say(format!(
            "the next dictation takes the text piece: {next_text}"
        ));
    }
    let next_context = next
        .collected
        .iter()
        .any(|piece| piece.text == CONTEXT_MAIL);
    if next_context != (context == Left::New) {
        say(format!(
            "the next dictation takes the context: {next_context}"
        ));
    }
    drop(dir);
    wrong
}

/// Every rule under `way`, with every difference named.
fn every_rule(way: Way) {
    let wrong: Vec<String> = Rule::all()
        .into_iter()
        .flat_map(|rule| check(rule, way))
        .collect();
    assert!(
        wrong.is_empty(),
        "{} differences over the 36 rules:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn every_rule_once_the_result_went_in() {
    every_rule(Way::Inserted);
}

#[test]
fn every_rule_once_the_result_was_copied() {
    every_rule(Way::Copied);
}

#[test]
fn every_rule_once_the_result_waits_in_history() {
    every_rule(Way::Kept);
}

#[test]
fn every_rule_after_a_paste_that_failed() {
    every_rule(Way::Failed);
}

#[test]
fn every_rule_after_a_cancel() {
    every_rule(Way::Cancelled);
}

#[test]
fn every_rule_after_a_post_processing_without_a_result() {
    every_rule(Way::NoResult);
}

#[test]
fn the_ways_end_as_the_rule_expects_them_to() {
    // The ways above are the outcomes they name, by the factory's rule.
    for way in WAYS {
        let dir = tempfile::tempdir().unwrap();
        let collection = collection_with(dir.path(), &[(PARAGRAPH, Role::Text, BEGAN - 5_000)]);
        let (url, _requests) = llm_server(vec![("200 OK", REPLY)]);
        let ports = FakePorts::new(way.script()).with_collection(collection.clone());
        finish(
            &ports,
            taking_by(
                way.settings(&url),
                post_processing(),
                collection.as_ref(),
                Rule::factory(),
            ),
        );
        assert_eq!(ports.pieces_over(), [way.outcome()], "{way:?}");
    }
}

// ---- The whole text ---------------------------------------------------------

/// A second text piece, collected after [`PARAGRAPH`].
const SECOND: &str = "Bitte bring den Schlüssel mit.";

/// An answer with a paragraph for each of three parts, and what goes in.
const THREE_PARAGRAPHS: &str =
    r#"{"choices":[{"message":{"content":"Erstens.\n\nZweitens.\n\nDrittens."}}]}"#;
const THREE_TEXT: &str = "Erstens.\n\nZweitens.\n\nDrittens.";

#[test]
fn for_every_text_rule_the_inserted_text_is_every_piece_that_goes_along_and_the_dictation_in_order()
{
    for text_along in [true, false] {
        for text_after in THEN {
            let rule = Rule {
                text_along,
                text_after,
                ..Rule::factory()
            };
            let dir = tempfile::tempdir().unwrap();
            let collection = collection_with(
                dir.path(),
                &[
                    (PARAGRAPH, Role::Text, BEGAN - 5_000),
                    (SECOND, Role::Text, BEGAN - 4_000),
                ],
            );
            let ports = FakePorts::new(Way::Inserted.script()).with_collection(collection.clone());
            finish(
                &ports,
                taking_by(
                    post_process_settings(&no_server()),
                    EndChoice::Start(FACTORY_START_ID.to_string()),
                    collection.as_ref(),
                    rule,
                ),
            );
            let expected = if text_along {
                format!("{PARAGRAPH}\n\n{SECOND}\n\n{SPOKEN}")
            } else {
                SPOKEN.to_string()
            };
            assert_eq!(pasted(&ports.take_events()), [expected], "{rule:?}");
        }
    }
}

#[test]
fn for_every_text_rule_the_request_carries_every_piece_that_goes_along_and_the_dictation_in_order()
{
    for text_along in [true, false] {
        for text_after in THEN {
            let rule = Rule {
                text_along,
                text_after,
                ..Rule::factory()
            };
            let dir = tempfile::tempdir().unwrap();
            let collection = collection_with(
                dir.path(),
                &[
                    (PARAGRAPH, Role::Text, BEGAN - 5_000),
                    (SECOND, Role::Text, BEGAN - 4_000),
                ],
            );
            let (url, requests) = llm_server(vec![("200 OK", THREE_PARAGRAPHS)]);
            let ports = FakePorts::new(Way::Inserted.script()).with_collection(collection.clone());
            finish(
                &ports,
                taking_by(
                    at(&url, post_process_settings(&url)),
                    post_processing(),
                    collection.as_ref(),
                    rule,
                ),
            );
            let request = messages_of(
                &requests
                    .recv_timeout(Duration::from_millis(500))
                    .expect("a request"),
            );
            let parts = format!(
                "<part number=\"1\" kind=\"selected\" from=\"Mail\">\n{PARAGRAPH}\n</part>\n<part number=\"2\" kind=\"selected\" from=\"Mail\">\n{SECOND}\n</part>\n<part number=\"3\" kind=\"spoken\">\n{SPOKEN}\n</part>"
            );
            if text_along {
                assert!(request.contains(&parts), "{rule:?}: {request}");
            } else {
                assert!(!request.contains(PARAGRAPH), "{rule:?}: {request}");
                assert!(!request.contains(SECOND), "{rule:?}: {request}");
                assert!(
                    !request.contains("kind=\"selected\""),
                    "{rule:?}: {request}"
                );
                assert!(request.contains(SPOKEN), "{rule:?}: {request}");
            }
            assert_eq!(pasted(&ports.take_events()), [THREE_TEXT], "{rule:?}");
        }
    }
}

// ---- Text that goes in later ------------------------------------------------

#[test]
fn pieces_given_back_follow_their_exit_s_rule_once_their_entry_s_text_goes_in_later() {
    for (then, left) in [
        (Then::Disabled, Left::Disabled),
        (Then::Removed, Left::Gone),
        (Then::Kept, Left::New),
    ] {
        let rule = Rule {
            text_after: then,
            ..Rule::factory()
        };
        let dir = tempfile::tempdir().unwrap();
        let collection = collection_with(dir.path(), &[(PARAGRAPH, Role::Text, BEGAN - 5_000)]);
        // The paste fails: the entry keeps the text, the pieces come back.
        let ports = FakePorts::new(Way::Failed.script()).with_collection(collection.clone());
        finish(
            &ports,
            taking_by(
                post_process_settings(&no_server()),
                EndChoice::Start(FACTORY_START_ID.to_string()),
                collection.as_ref(),
                rule,
            ),
        );
        assert_eq!(where_is(&collection, PARAGRAPH, Role::Text), Left::New);
        // "Paste Last Transcript" puts it in: History kept the exit's rule.
        let (entry, _) =
            danywhere_storage::latest_dictation::latest_entry_and_text_in(ports.history())
                .expect("the last dictation");
        let kept = ports.history().entry_text_pieces(entry.id).unwrap();
        assert_eq!(kept.after_use(), then.after(), "{then:?}");
        collection
            .disable_after_use_by(&kept.piece_ids(), &kept.after_use())
            .unwrap();
        assert_eq!(
            where_is(&collection, PARAGRAPH, Role::Text),
            left,
            "{then:?}"
        );
    }
}
