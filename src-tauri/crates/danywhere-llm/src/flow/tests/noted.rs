//! What a post-processing sent and how long it took, as [`Noted`] keeps it
//! for History's failed step, however the post-processing ended.

use super::*;

/// `request` run with `model`, its requests noted: how it ended, and the
/// log.
fn noted(request: &Request<'_>, model: &Scripted) -> (Outcome, SentLog) {
    let log = SentLog::default();
    let outcome = block_on(run(request, &Noted { model, log: &log }));
    (outcome, log)
}

#[test]
fn a_request_refused_with_the_schema_is_kept_as_it_went_out() {
    // A rate limit: the one message would meet it as well, so only the
    // request with the schema went out.
    let model = Scripted::new(
        "openai",
        true,
        vec![Err(AskError::Failed(FailureReason::RateLimited))],
    );
    let (outcome, log) = noted(&dictation(SPOKEN), &model);
    assert_eq!(outcome, Outcome::Failed(FailureReason::RateLimited));
    let (system, user) = structured(&model.asked(), 0);
    assert_eq!(
        log.request(None),
        Some(SentRequest {
            system: Some(system),
            user,
            context_entry_ids: Vec::new(),
        })
    );
    assert!(log.took().is_some());
}

#[test]
fn of_two_tries_the_one_message_that_went_out_last_is_kept() {
    let model = Scripted::new(
        "custom",
        true,
        vec![
            Err(AskError::Failed(FailureReason::Status(400))),
            Err(AskError::Failed(FailureReason::Status(500))),
        ],
    );
    let (outcome, log) = noted(&dictation(SPOKEN), &model);
    assert_eq!(outcome, Outcome::Failed(FailureReason::Status(500)));
    assert_eq!(model.asked().len(), 2);
    let message = single(&model.asked(), 1);
    assert_eq!(
        log.request(None),
        Some(SentRequest {
            system: None,
            user: message,
            context_entry_ids: Vec::new(),
        })
    );
}

#[test]
fn a_request_still_out_when_the_time_ran_out_is_kept_with_the_time() {
    let mut model = Scripted::new("anthropic", false, vec![text(WRITTEN)]);
    model.takes = Duration::from_millis(400);
    let request = Request {
        time_limit: Some(Duration::from_millis(60)),
        ..dictation(SPOKEN)
    };
    let (outcome, log) = noted(&request, &model);
    assert_eq!(outcome, Outcome::TimedOut(Duration::from_millis(60)));
    let message = single(&model.asked(), 0);
    assert_eq!(log.request(None).map(|sent| sent.user), Some(message));
    let took = log.took().expect("a try began");
    assert!(took >= Duration::from_millis(60), "{took:?}");
}

#[test]
fn an_answer_without_a_text_and_a_connection_never_made_keep_their_request() {
    for answer in [
        nothing(),
        text("   "),
        Err(AskError::Failed(FailureReason::Unreachable)),
        Err(AskError::Final(FailureReason::Unavailable)),
    ] {
        let model = Scripted::new("anthropic", false, vec![answer.clone()]);
        let (outcome, log) = noted(&dictation(SPOKEN), &model);
        assert!(matches!(outcome, Outcome::Failed(_)), "{answer:?}");
        let request = log.request(None).expect("the request that was to go");
        assert!(request.user.contains(SPOKEN), "{answer:?}: {request:?}");
        assert!(log.took().is_some(), "{answer:?}");
    }
}

#[test]
fn nothing_noted_where_nothing_was_asked() {
    let model = Scripted::new("anthropic", false, vec![]);
    let none = Request {
        instructions: "",
        prompts: &[],
        ..dictation(SPOKEN)
    };
    let (outcome, log) = noted(&none, &model);
    assert_eq!(outcome, Outcome::Failed(FailureReason::NoPrompt));
    assert_eq!(log.request(None), None);
    assert_eq!(log.took(), None);
}

#[test]
fn the_request_names_the_earlier_entries_its_context_carried() {
    let earlier = vec!["Gestern war es kalt.".to_string()];
    let mut block = context_from_parts(&earlier, &[], CLEAN).expect("a block");
    block.entry_ids = vec![1_795_300_000_001];
    let model = Scripted::new(
        "anthropic",
        false,
        vec![Err(AskError::Failed(FailureReason::KeyRefused))],
    );
    let request = Request {
        context: Some(&block),
        ..dictation(SPOKEN)
    };
    let (_, log) = noted(&request, &model);
    assert_eq!(
        log.request(Some(&block)).map(|sent| sent.context_entry_ids),
        Some(vec![1_795_300_000_001])
    );
}

#[test]
fn a_text_that_came_is_timed_as_well() {
    let mut model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    model.takes = Duration::from_millis(30);
    let (outcome, log) = noted(&dictation(SPOKEN), &model);
    let done = done(outcome);
    assert_eq!(log.request(None), Some(done.request));
    let took = log.took().expect("a try began");
    assert!(took >= Duration::from_millis(30), "{took:?}");
}
