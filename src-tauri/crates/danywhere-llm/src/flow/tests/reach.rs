//! How far a post-processing's tries got, as [`Logged`] tells them.

use super::*;
use danywhere_core::failed_request::{ReachLog, Reached};

/// How far the tries of `request` with `model` got, as [`Logged`] tells
/// them, and how it ended.
fn logged(request: &Request<'_>, model: &Scripted) -> (Outcome, Option<Reached>) {
    let log = ReachLog::default();
    let outcome = block_on(run(request, &Logged { model, log: &log }));
    (outcome, log.reached())
}

#[test]
fn a_request_that_gave_no_text_says_whether_it_reached_the_model() {
    // Refused, limited, an error, an empty or unusable answer: it had
    // the request.
    for answer in [
        Err(AskError::Failed(FailureReason::KeyRefused)),
        Err(AskError::Failed(FailureReason::RateLimited)),
        Err(AskError::Failed(FailureReason::Status(503))),
        nothing(),
        text("   "),
    ] {
        let model = Scripted::new("anthropic", false, vec![answer.clone()]);
        let (outcome, reached) = logged(&dictation(SPOKEN), &model);
        assert!(matches!(outcome, Outcome::Failed(_)), "{answer:?}");
        assert_eq!(reached, Some(Reached::Yes), "{answer:?}");
    }
    // A connection that broke may have; one never made didn't.
    let model = Scripted::new(
        "anthropic",
        false,
        vec![Err(AskError::Failed(FailureReason::other(
            "HTTP request failed: connection reset by peer",
        )))],
    );
    assert_eq!(logged(&dictation(SPOKEN), &model).1, Some(Reached::Maybe));
    let model = Scripted::new(
        "anthropic",
        false,
        vec![Err(AskError::Failed(FailureReason::Unreachable))],
    );
    assert_eq!(logged(&dictation(SPOKEN), &model).1, Some(Reached::No));
    // Nothing to ask: nobody was.
    let model = Scripted::new("anthropic", false, vec![]);
    let none = Request {
        instructions: "",
        prompts: &[],
        ..dictation(SPOKEN)
    };
    assert_eq!(logged(&none, &model).1, None);
}

#[test]
fn a_first_try_that_reached_the_model_counts_when_the_second_does_not() {
    // The schema refused with 400, the one message without a
    // connection: the dictation had gone with the first.
    let model = Scripted::new(
        "custom",
        true,
        vec![
            Err(AskError::Failed(FailureReason::Status(400))),
            Err(AskError::Failed(FailureReason::Unreachable)),
        ],
    );
    let (outcome, reached) = logged(&dictation(SPOKEN), &model);
    assert_eq!(outcome, Outcome::Failed(FailureReason::Unreachable));
    assert_eq!(reached, Some(Reached::Yes));
    // A first try that failed and a second that gave the text.
    let model = Scripted::new(
        "custom",
        true,
        vec![
            Err(AskError::Failed(FailureReason::Status(400))),
            text(WRITTEN),
        ],
    );
    let (outcome, reached) = logged(&dictation(SPOKEN), &model);
    assert!(matches!(outcome, Outcome::Done(_)), "{outcome:?}");
    assert_eq!(reached, Some(Reached::Yes));
}

#[test]
fn a_request_under_way_when_the_time_ran_out_may_have_reached_the_model() {
    let mut model = Scripted::new("anthropic", false, vec![text(WRITTEN)]);
    model.takes = Duration::from_millis(500);
    let request = Request {
        time_limit: Some(Duration::from_millis(20)),
        ..dictation(SPOKEN)
    };
    let (outcome, reached) = logged(&request, &model);
    assert!(matches!(outcome, Outcome::TimedOut(_)), "{outcome:?}");
    assert_eq!(reached, Some(Reached::Maybe));
}
