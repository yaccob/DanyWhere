use super::*;
use crate::post_process_failure::PostProcessFailure;

/// Every reason, so a new one has to be placed (`FailureReason::name`
/// has no wildcard either).
fn every_reason() -> Vec<FailureReason> {
    vec![
        FailureReason::NotSetUp,
        FailureReason::NoProvider,
        FailureReason::NoModel,
        FailureReason::NoPrompt,
        FailureReason::NoApiKey,
        FailureReason::NoSignIn,
        FailureReason::KeyRefused,
        FailureReason::NoCredit,
        FailureReason::FreeDailyLimit,
        FailureReason::KeyLimit,
        FailureReason::FreeBusy,
        FailureReason::PlanLimit,
        FailureReason::PlanNotEligible,
        FailureReason::SignInExpired,
        FailureReason::RateLimited,
        FailureReason::ModelNotFound,
        FailureReason::Unreachable,
        FailureReason::Timeout,
        FailureReason::Status(503),
        FailureReason::EmptyReply,
        FailureReason::Truncated,
        FailureReason::ImplausibleReply,
        FailureReason::TooLongForLocalModel,
        FailureReason::Unavailable,
        FailureReason::LocalModelMissing,
        FailureReason::TooLittleMemory,
        FailureReason::ServerDidNotPostProcess,
        FailureReason::ProfileGone,
        FailureReason::Other("connection reset by peer".to_string()),
        FailureReason::Unknown,
    ]
}

#[test]
fn an_answer_of_any_kind_came_from_whoever_got_the_request() {
    // Refused (401, 403), limited (429), an error (5xx), an answer that
    // couldn't be used or was empty: the provider had the request. A
    // missing key counts here only as an answer (a 401 to a request
    // without one); the setup's own check comes before any request and
    // keeps nothing sent, and one kept before says neither
    // (`a_missing_key_kept_before_may_have_sent_nothing`).
    for reason in [
        FailureReason::KeyRefused,
        FailureReason::NoApiKey,
        FailureReason::RateLimited,
        FailureReason::FreeBusy,
        FailureReason::NoCredit,
        FailureReason::Status(500),
        FailureReason::Status(503),
        FailureReason::ModelNotFound,
        FailureReason::EmptyReply,
        FailureReason::ImplausibleReply,
        FailureReason::Truncated,
    ] {
        assert_eq!(reason.reached(), Reached::Yes, "{reason:?}");
    }
}

#[test]
fn a_request_without_an_answer_may_have_reached_them() {
    // A time limit, a connection that broke (a raw error), a reason not
    // known: nobody can tell.
    for reason in [
        FailureReason::Timeout,
        FailureReason::Other("error sending request: connection reset".to_string()),
        FailureReason::Unknown,
        FailureReason::SignInExpired,
        FailureReason::ServerDidNotPostProcess,
        FailureReason::TooLittleMemory,
    ] {
        assert_eq!(reason.reached(), Reached::Maybe, "{reason:?}");
    }
}

#[test]
fn a_request_never_begun_or_never_connected_sent_nothing() {
    for reason in [
        FailureReason::NotSetUp,
        FailureReason::NoProvider,
        FailureReason::NoModel,
        FailureReason::NoPrompt,
        FailureReason::NoSignIn,
        FailureReason::Unreachable,
        FailureReason::Unavailable,
        FailureReason::LocalModelMissing,
        FailureReason::ProfileGone,
    ] {
        assert_eq!(reason.reached(), Reached::No, "{reason:?}");
    }
}

#[test]
fn every_reason_reads_back_by_its_name() {
    for reason in every_reason() {
        let Some(name) = reason.name() else {
            continue;
        };
        let read = FailureReason::named(name).expect(name);
        // The fields beside the name (a status, an error) aren't in it,
        // and don't change how far the request got.
        assert_eq!(read.name(), Some(name));
        assert_eq!(read.reached(), reason.reached(), "{name}");
    }
    assert_eq!(FailureReason::named("a-reason-of-a-later-build"), None);
}

#[test]
fn tries_reach_them_as_far_as_the_furthest() {
    let log = ReachLog::default();
    assert_eq!(log.reached(), None, "nothing begun");
    // The request with the schema is refused with 400, the one message
    // after it finds no connection: the first had reached them.
    log.begin();
    log.end(FailureReason::Status(400).reached());
    log.begin();
    log.end(FailureReason::Unreachable.reached());
    assert_eq!(log.reached(), Some(Reached::Yes));

    // A try still under way when the time ran out may have.
    let waiting = ReachLog::default();
    waiting.begin();
    assert_eq!(waiting.reached(), Some(Reached::Maybe));
    // One that found no connection, then one still under way.
    let second = ReachLog::default();
    second.begin();
    second.end(Reached::No);
    assert_eq!(second.reached(), Some(Reached::No));
    second.begin();
    assert_eq!(second.reached(), Some(Reached::Maybe));
}

#[test]
fn a_failure_kept_before_says_what_its_reason_tells() {
    let settings = crate::settings::get_default_settings();
    let provider = |reason: FailureReason| {
        let detail = PostProcessFailure::new(&settings, reason)
            .notice_detail()
            .unwrap();
        FailedRequest::inferred(&detail, 1_795_300_000, false)
    };
    let refused = provider(FailureReason::KeyRefused);
    assert!(refused.inferred);
    assert_eq!(refused.at, 1_795_300_000);
    let to = refused.provider.as_ref().expect("names the provider");
    assert_eq!(to.reached, Reached::Yes);
    assert_eq!(
        Some(to.id.as_str()),
        settings
            .active_post_process_provider()
            .map(|provider| provider.id.as_str())
    );
    assert!(refused.left_this_computer());

    let timeout = provider(FailureReason::Timeout);
    assert_eq!(timeout.provider.unwrap().reached, Reached::Maybe);

    let unreachable = provider(FailureReason::Unreachable);
    assert_eq!(unreachable.provider.as_ref().unwrap().reached, Reached::No);
    assert!(!unreachable.left_this_computer());

    // A reason not known, a detail that isn't JSON, a reason of a later
    // build: it may have gone.
    for detail in [
        "{}",
        "not json",
        r#"{"reason":"a-reason-of-a-later-build"}"#,
    ] {
        let read = FailedRequest::inferred(detail, 1, false);
        assert_eq!(read.provider.unwrap().reached, Reached::Maybe, "{detail}");
    }

    // A server that didn't post-process: its part isn't kept, so it may
    // have got it, and no provider was asked.
    let server = FailedRequest::inferred(
        &PostProcessFailure::server_did_not()
            .notice_detail()
            .unwrap(),
        1,
        false,
    );
    assert_eq!(server.server.unwrap().reached, Reached::Maybe);
    assert_eq!(server.provider, None);
}

#[test]
fn a_missing_key_kept_before_may_have_sent_nothing() {
    // 0.9.2 to 0.10.1 kept "no-api-key" mostly for a provider whose key
    // wasn't set, found before any request (`post_process_setup`), and
    // also for a 401 to a provider that asks for none: it can't tell.
    let read = FailedRequest::inferred(
        r#"{"reason":"no-api-key","providerId":"openai","model":"gpt-x"}"#,
        1_795_300_000,
        false,
    );
    let to = read.provider.expect("names the provider");
    assert_eq!(to.id, "openai");
    assert_eq!(to.reached, Reached::Maybe);
    // As it happens, the app finds a missing key before the request and
    // keeps nothing sent; one that comes back is an answer.
    assert_eq!(FailureReason::NoApiKey.reached(), Reached::Yes);
}

#[test]
fn a_failure_kept_before_over_a_server_may_have_reached_it() {
    // An entry from before requests were kept, made while a server was set
    // (its steps name one): a job the server got and whose provider it
    // couldn't reach, or whose own model it couldn't start, was kept as
    // the same reason as a connection this computer never made. Over a
    // server, the text may have gone.
    for reason in ["unreachable", "local-model-missing"] {
        let detail = format!(r#"{{"reason":"{reason}","providerId":"openai","model":"gpt-x"}}"#);
        let over_server = FailedRequest::inferred(&detail, 1, true);
        assert_eq!(
            over_server.provider.as_ref().map(|to| to.reached),
            Some(Reached::Maybe),
            "{reason}"
        );
        assert!(over_server.left_this_computer(), "{reason}");
        // Without a server set, nothing left this computer.
        let here = FailedRequest::inferred(&detail, 1, false);
        assert_eq!(
            here.provider.as_ref().map(|to| to.reached),
            Some(Reached::No),
            "{reason}"
        );
    }
    // What the app checks before any server is asked stays unsent, and an
    // answer stays an answer.
    for (reason, reached) in [
        ("not-set-up", Reached::No),
        ("no-provider", Reached::No),
        ("no-prompt", Reached::No),
        ("profile-gone", Reached::No),
        ("key-refused", Reached::Yes),
        ("timeout", Reached::Maybe),
    ] {
        let detail = format!(r#"{{"reason":"{reason}","providerId":"openai"}}"#);
        assert_eq!(
            FailedRequest::inferred(&detail, 1, true)
                .provider
                .map(|to| to.reached),
            Some(reached),
            "{reason}"
        );
    }
}

#[test]
fn what_is_kept_holds_no_key_no_address_and_no_text() {
    let request = FailedRequest {
        at: 1_795_300_000,
        kind: RequestKind::PostProcess,
        from_history: true,
        server: Some(ServerReached {
            name: Some("Büro".to_string()),
            reached: Reached::Yes,
            with_key: true,
        }),
        provider: Some(ProviderReached {
            id: "openrouter".to_string(),
            model: Some("google/gemma-4".to_string()),
            reached: Reached::Maybe,
            through_server: true,
        }),
        inferred: false,
        answer: None,
    };
    let json = serde_json::to_string(&request).unwrap();
    assert_eq!(
        json,
        r#"{"at":1795300000,"from_history":true,"server":{"name":"Büro","reached":"yes","with_key":true},"provider":{"id":"openrouter","model":"google/gemma-4","reached":"maybe","through_server":true}}"#
    );
    assert_eq!(
        serde_json::from_str::<FailedRequest>(&json).unwrap(),
        request
    );
    // The fields left out read as off.
    let bare: FailedRequest = serde_json::from_str(r#"{"at":1}"#).unwrap();
    assert_eq!(bare, FailedRequest::new(1));
    assert!(!bare.left_this_computer());
    assert!(!bare.reached_anybody());
}

#[test]
fn a_provider_on_this_computer_keeps_what_it_got_here() {
    // The local model answered, and timed out: nothing left this computer,
    // so the context a request took along didn't either.
    for (id, reached) in [
        ("local", Reached::Yes),
        ("local", Reached::Maybe),
        ("apple_intelligence", Reached::Yes),
    ] {
        let request = FailedRequest {
            provider: Some(ProviderReached {
                id: id.to_string(),
                model: None,
                reached,
                through_server: false,
            }),
            ..FailedRequest::new(1)
        };
        assert_eq!(request.left(), Reached::No, "{id} {reached:?}");
        assert!(!request.left_this_computer(), "{id} {reached:?}");
        // It got there all the same: the model read what it carried.
        assert!(request.reached_anybody(), "{id} {reached:?}");
    }
    // A provider elsewhere, and a server, as far as they got.
    let elsewhere = FailedRequest {
        provider: Some(ProviderReached {
            id: "openai".to_string(),
            model: None,
            reached: Reached::Maybe,
            through_server: false,
        }),
        ..FailedRequest::new(1)
    };
    assert_eq!(elsewhere.left(), Reached::Maybe);
    let both = FailedRequest {
        server: Some(ServerReached {
            name: None,
            reached: Reached::Yes,
            with_key: false,
        }),
        ..elsewhere
    };
    assert_eq!(both.left(), Reached::Yes);
}

#[test]
fn a_kind_other_than_post_processing_is_kept_and_an_older_record_reads_as_one() {
    for kind in [RequestKind::Recording, RequestKind::WordCheck] {
        let request = FailedRequest {
            kind,
            ..FailedRequest::new(7)
        };
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(
            serde_json::from_str::<FailedRequest>(&json).unwrap(),
            request
        );
    }
    assert_eq!(
        serde_json::to_string(&FailedRequest::new(7)).unwrap(),
        r#"{"at":7}"#,
        "a post-processing's request is written as before"
    );
}

// An answer that came and couldn't be used without losing text
// (`llm_request::read_answer`) is kept for History, and for nothing else:
// no `Debug` output, and so no log line, holds it.
#[test]
fn an_unusable_answer_is_kept_for_history_and_never_shown_in_debug() {
    const CAME: &str = r#"{"parts":["Sehr geehrte Frau Berger"]}"#;
    let log = ReachLog::default();
    assert_eq!(log.came_back(), None);
    log.begin();
    log.end(Reached::Yes);
    log.answer_unusable(CAME);
    assert_eq!(log.came_back().as_deref(), Some(CAME));
    assert!(!format!("{log:?}").contains("Berger"), "{log:?}");

    let request = FailedRequest {
        answer: Some(CAME.to_string()),
        ..FailedRequest::new(1_795_300_000)
    };
    let json = serde_json::to_string(&request).unwrap();
    assert_eq!(
        serde_json::from_str::<FailedRequest>(&json).ok(),
        Some(request.clone())
    );
    assert!(json.contains("\"answer\""), "{json}");
    assert!(!format!("{request:?}").contains("Berger"), "{request:?}");
    // Without one the record is what it was.
    assert_eq!(
        serde_json::to_string(&FailedRequest::new(1_795_300_000)).unwrap(),
        r#"{"at":1795300000}"#
    );
}
