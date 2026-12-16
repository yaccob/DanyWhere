//! The check over the language model of the server in use (user,
//! 2026-12-15, on 134): whom it asks ([`whom`]), the job it hands the
//! server ([`check_on_server`]), and what History keeps of it.

use super::*;
use crate::failed_request::{Reached, RequestKind};
use crate::post_process_job::{JobMisheard, JobModel};
use crate::post_process_place::testing::FakeServer;
use crate::post_process_place::{ServerFallback, ServerJobError, ServerPostProcessing};
use crate::server_protocol::{ErrorCode, OfferedLlm, PostProcessOffer};
use crate::settings::{PostProcessMode, Secret};
use crate::word_list_check::testing::{
    check_settings, pair, server_answer, service_offer, service_settings, FakeChecker,
    FakeProvider, FIRST_CONFIRMED, GEMMA, HEARD, SERVICE,
};
use std::time::{Duration, Instant};

fn heard_there(with_model: bool) -> ServerSide {
    ServerSide {
        offer: Some(service_offer(with_model)),
        heard_there: true,
    }
}

fn heard_here(with_model: bool) -> ServerSide {
    ServerSide {
        offer: Some(service_offer(with_model)),
        heard_there: false,
    }
}

fn service_model() -> Asker {
    Asker::Server {
        name: SERVICE.to_string(),
        model: JobModel::Own {
            id: GEMMA.to_string(),
        },
    }
}

/// The service's settings with a provider of the person's own set up.
fn service_with_provider() -> AppSettings {
    let mut settings = service_settings();
    let provider = settings.post_process_provider_id.clone();
    settings
        .post_process_api_keys
        .insert(provider, "test-key".to_string());
    settings
}

fn candidates() -> Vec<WordListMatch> {
    vec![pair("Deniware", "DanyWhere"), pair("Bild", "Build")]
}

// ---- Whom the check asks ---------------------------------------------------

#[test]
fn somebody_new_on_the_service_has_the_services_model_check_the_names() {
    let settings = service_settings();
    assert_eq!(
        whom(&settings, &heard_there(true)),
        Whom::Asks(service_model())
    );
    assert_eq!(
        asker(&settings, false, &heard_there(true)),
        Some(service_model())
    );
    // A post-processed dictation gets the hint, and the switch off asks
    // nobody.
    assert_eq!(asker(&settings, true, &heard_there(true)), None);
    let mut off = settings.clone();
    off.word_list_llm_check = false;
    assert_eq!(asker(&off, false, &heard_there(true)), None);
    // The page says so whether the switch is on or not.
    assert_eq!(
        CheckAsks::of(&off, &heard_there(true)),
        CheckAsks::Server {
            name: SERVICE.to_string(),
            own_service: true,
        }
    );
}

#[test]
fn a_dictation_transcribed_here_goes_to_the_server_only_where_the_person_chose_it() {
    // Only signed in: the app filled in the server's model by itself.
    let settings = service_settings();
    assert_eq!(whom(&settings, &heard_here(true)), Whom::Missing);
    assert_eq!(asker(&settings, false, &heard_here(true)), None);
    // Chosen by the person for post-processing.
    let mut chosen = settings.clone();
    chosen.server_post_processing_chosen = true;
    assert_eq!(
        asker(&chosen, false, &heard_here(true)),
        Some(service_model())
    );
    // Handing on to the profile's provider is always the person's choice.
    let mut forward = service_with_provider();
    forward.server_post_processing = ServerPostProcessing::Forward;
    let provider = forward.post_process_provider_id.clone();
    let mut offer = service_offer(false);
    offer.post_process.forwards = vec![provider.clone()];
    let side = ServerSide {
        offer: Some(offer),
        heard_there: false,
    };
    assert_eq!(
        asker(&forward, false, &side),
        Some(Asker::Server {
            name: SERVICE.to_string(),
            model: JobModel::Forwarded {
                provider,
                model: "model".to_string(),
                api_key: Secret::new("test-key"),
            },
        })
    );
}

#[test]
fn transcribed_here_with_a_provider_of_ones_own_asks_the_provider_as_before() {
    let settings = service_with_provider();
    assert_eq!(
        asker(&settings, false, &heard_here(true)),
        Some(Asker::Provider)
    );
    assert_eq!(
        CheckAsks::of(&settings, &heard_here(true)),
        CheckAsks::Provider {
            provider_id: settings.post_process_provider_id.clone()
        }
    );
}

#[test]
fn the_model_that_would_post_process_comes_first_then_the_server_that_transcribed() {
    // The server post-processes: its model, also beside a provider.
    let settings = service_with_provider();
    assert_eq!(
        asker(&settings, false, &heard_there(true)),
        Some(service_model())
    );
    // Post-processing from here: the provider, though the server
    // transcribed.
    let mut here = service_with_provider();
    here.server_post_processing = ServerPostProcessing::Off;
    assert_eq!(
        asker(&here, false, &heard_there(true)),
        Some(Asker::Provider)
    );
    // Nobody here to post-process: the server that transcribed, with the
    // model it post-processes with as it comes.
    let mut nobody_here = service_settings();
    nobody_here.server_post_processing = ServerPostProcessing::Off;
    assert_eq!(
        asker(&nobody_here, false, &heard_there(true)),
        Some(service_model())
    );
    // ... and nobody where it transcribed only here.
    assert_eq!(asker(&nobody_here, false, &heard_here(true)), None);
}

#[test]
fn a_server_without_a_language_model_is_asked_nothing() {
    let settings = service_settings();
    assert_eq!(whom(&settings, &heard_there(false)), Whom::Missing);
    let mut off = service_settings();
    off.server_post_processing = ServerPostProcessing::Off;
    assert_eq!(whom(&off, &heard_there(false)), Whom::Missing);
    // No session open: no offer, nobody to ask there.
    let no_session = ServerSide {
        offer: None,
        heard_there: true,
    };
    assert_eq!(whom(&settings, &no_session), Whom::Missing);
}

#[test]
fn a_server_that_was_to_post_process_and_cant_lets_the_provider_in_only_with_the_way_back() {
    // The server doesn't offer the model the setting names; the person
    // keeps the text then, so nothing goes to the provider.
    let settings = service_with_provider();
    assert_eq!(whom(&settings, &heard_here(false)), Whom::Missing);
    let mut way_back = settings.clone();
    way_back.server_post_processing_fallback = ServerFallback::ProfileProvider;
    assert_eq!(
        whom(&way_back, &heard_here(false)),
        Whom::Asks(Asker::Provider)
    );
}

#[test]
fn a_profile_that_never_post_processes_asks_nobody_anywhere() {
    let mut settings = service_settings();
    settings.post_process_mode = PostProcessMode::Never;
    assert_eq!(whom(&settings, &heard_there(true)), Whom::Never);
    assert_eq!(
        CheckAsks::of(&settings, &heard_there(true)),
        CheckAsks::Never
    );
}

#[test]
fn a_danywhere_server_with_a_model_of_its_own_checks_what_it_transcribed() {
    let mut settings = check_settings("http://localhost", true);
    settings.post_process_api_keys.clear();
    settings.server_address = "wss://server.example:8443".to_string();
    settings.server_enabled = true;
    let side = ServerSide {
        offer: Some(ServerOffer {
            server: "Office".to_string(),
            post_process: PostProcessOffer {
                models: vec![OfferedLlm {
                    id: "qwen-3.5-9b".to_string(),
                }],
                ..PostProcessOffer::default()
            },
        }),
        heard_there: true,
    };
    assert_eq!(
        asker(&settings, false, &side),
        Some(Asker::Server {
            name: "Office".to_string(),
            model: JobModel::Own {
                id: "qwen-3.5-9b".to_string()
            },
        })
    );
}

#[test]
fn the_servers_part_in_a_transcription_says_whether_it_heard_it() {
    use crate::history_versions::{ServerPart, StepServer};
    assert!(ServerSide::of(None, Some(&StepServer::ran(None))).heard_there);
    assert!(
        ServerSide::of(
            None,
            Some(&StepServer::here(None, ServerPart::Failed, true))
        )
        .heard_there
    );
    assert!(
        !ServerSide::of(
            None,
            Some(&StepServer::here(None, ServerPart::Unreachable, false))
        )
        .heard_there
    );
    assert!(!ServerSide::of(None, None).heard_there);
}

#[test]
fn names_of_a_transcript_from_the_service_ask_its_model() {
    let settings = service_settings();
    let names = Names::of(&settings, HEARD, false, false, &heard_there(true));
    assert_eq!(names.asks, Some(service_model()));
    assert!(names.checks());
    let here = Names::of(&settings, HEARD, false, false, &heard_here(true));
    assert!(!here.checks());
    assert!(here.misheard());
}

#[test]
fn the_setup_switches_the_check_on_with_one_call() {
    let mut settings = crate::settings::get_default_settings();
    assert!(!settings.word_list_llm_check);
    switch_on(&mut settings);
    assert!(settings.word_list_llm_check);
}

// ---- The job and its answer ------------------------------------------------

#[test]
fn the_services_model_corrects_what_it_confirms() {
    let server = FakeServer::default();
    server.connected(SERVICE, service_offer(true).post_process);
    server.answers(server_answer(FIRST_CONFIRMED));
    let found = candidates();
    let limit = Duration::from_secs(60);
    let confirmed = crate::runtime::block_on(check_on_server(
        &server,
        JobModel::Own {
            id: GEMMA.to_string(),
        },
        limit,
        HEARD,
        &found,
    ));
    assert_eq!(confirmed, Ok(vec![pair("Deniware", "DanyWhere")]));
    let ran = server.ran();
    assert_eq!(ran.len(), 1);
    let (model, job, given) = &ran[0];
    assert_eq!(
        model,
        &JobModel::Own {
            id: GEMMA.to_string()
        }
    );
    assert_eq!(*given, limit);
    // Criterion 5: what the check needs and no more.
    assert_eq!(
        job,
        &Job {
            text: HEARD.to_string(),
            name_check: Some(NameCheck {
                candidates: vec![
                    JobMisheard {
                        heard: "Deniware".to_string(),
                        term: "DanyWhere".to_string(),
                    },
                    JobMisheard {
                        heard: "Bild".to_string(),
                        term: "Build".to_string(),
                    },
                ],
            }),
            time_limit_ms: 60_000,
            ..Job::default()
        }
    );
    // An older server refuses the job rather than post-process the
    // transcript; this build runs it.
    let requires = crate::server_protocol::required_by(job);
    assert_eq!(
        requires,
        vec![crate::server_protocol::NAME_CHECK.to_string()]
    );
    assert_eq!(crate::server_protocol::unmet(&requires), None);
}

#[test]
fn a_dictations_check_over_the_server_has_post_processings_time_limit() {
    let settings = service_settings();
    let checker = FakeChecker::new(FakeProvider::answering(Vec::new()), FakeServer::default());
    checker
        .server
        .connected(SERVICE, service_offer(true).post_process);
    checker.server.answers(server_answer(FIRST_CONFIRMED));
    let found = candidates();
    let asker = service_model();
    let confirmed = crate::runtime::block_on(checker.ask(&settings, &asker, HEARD, &found));
    assert_eq!(confirmed, Ok(vec![pair("Deniware", "DanyWhere")]));
    assert!(checker.provider.asked().is_empty());
    let (_, job, limit) = checker.server.ran()[0].clone();
    assert_eq!(limit, time_limit(&settings, HEARD));
    assert!(limit >= Duration::from_secs(60), "{limit:?}");
    assert_eq!(job.time_limit_ms, limit.as_millis() as u64);
}

#[test]
fn no_candidate_hands_the_server_no_job() {
    let server = FakeServer::default();
    server.connected(SERVICE, service_offer(true).post_process);
    let confirmed = crate::runtime::block_on(check_on_server(
        &server,
        JobModel::Own {
            id: GEMMA.to_string(),
        },
        Duration::from_secs(60),
        "hello",
        &[],
    ));
    assert_eq!(confirmed, Ok(Vec::new()));
    assert!(server.ran().is_empty());
}

#[test]
fn whatever_the_server_does_wrong_leaves_the_text_and_says_how_far_it_got() {
    for (answer, reached) in [
        (
            Err(ServerJobError::NotSent(ErrorCode::Unknown)),
            Reached::No,
        ),
        (Err(ServerJobError::Lost { sent: false }), Reached::No),
        (Err(ServerJobError::Lost { sent: true }), Reached::Maybe),
        (
            Err(ServerJobError::Refused(ErrorCode::QueueFull)),
            Reached::Yes,
        ),
        (
            Err(ServerJobError::Failed(
                crate::post_process_failure::FailureReason::KeyRefused,
            )),
            Reached::Yes,
        ),
        (Err(ServerJobError::TimedOut), Reached::Maybe),
        (server_answer("Deniware is a name."), Reached::Yes),
        (server_answer(""), Reached::Yes),
    ] {
        let server = FakeServer::default();
        server.connected(SERVICE, service_offer(true).post_process);
        server.answers(answer.clone());
        let found = candidates();
        let checked = crate::runtime::block_on(check_on_server(
            &server,
            JobModel::Own {
                id: GEMMA.to_string(),
            },
            Duration::from_secs(60),
            HEARD,
            &found,
        ));
        let Err(failed) = &checked else {
            panic!("{answer:?} confirmed something: {checked:?}");
        };
        assert_eq!(failed.reached, reached, "{answer:?}");
        let settings = service_settings();
        assert_eq!(
            apply(&settings, HEARD, checked.clone()),
            (HEARD.to_string(), Vec::new()),
            "{answer:?}"
        );
    }
}

#[test]
fn a_server_that_never_answers_ends_the_check_at_its_limit() {
    let server = FakeServer::default();
    server.connected(SERVICE, service_offer(true).post_process);
    server.silent();
    let found = candidates();
    let started = Instant::now();
    let checked = crate::runtime::block_on(check_on_server(
        &server,
        JobModel::Own {
            id: GEMMA.to_string(),
        },
        Duration::from_millis(300),
        HEARD,
        &found,
    ));
    let took = started.elapsed();
    assert!(took >= Duration::from_millis(300), "{took:?}");
    assert!(took < Duration::from_secs(3), "{took:?}");
    assert_eq!(
        checked.map_err(|failed| failed.reached),
        Err(Reached::Maybe)
    );
    assert_eq!(server.ran().len(), 1);
}

#[test]
fn without_a_link_to_the_server_nothing_goes_out() {
    let settings = service_settings();
    let provider = FakeProvider::answering(Vec::new());
    let found = candidates();
    let asker = service_model();
    let checked =
        crate::runtime::block_on(check_by(&provider, None, &settings, &asker, HEARD, &found));
    assert_eq!(checked.map_err(|failed| failed.reached), Err(Reached::No));
    assert!(provider.asked().is_empty());
}

// ---- History and the log ---------------------------------------------------

#[test]
fn history_keeps_the_server_the_check_asked() {
    let settings = service_settings();
    let names = Names::of(&settings, HEARD, false, false, &heard_there(true));
    for reached in [Reached::Yes, Reached::Maybe, Reached::No] {
        let kept = names
            .request_kept(&settings, reached, 7)
            .expect("the check is kept");
        assert_eq!(kept.kind, RequestKind::WordCheck);
        let server = kept.server.clone().expect("the server");
        assert_eq!(server.name.as_deref(), Some(SERVICE));
        assert_eq!(server.reached, reached);
        assert!(!server.with_key);
        assert_eq!(kept.provider, None);
        assert_eq!(kept.left_this_computer(), reached != Reached::No);
    }
    // Handed on to the profile's provider: the key went along.
    let forwarded = Asker::Server {
        name: SERVICE.to_string(),
        model: JobModel::Forwarded {
            provider: "openrouter".to_string(),
            model: "m".to_string(),
            api_key: Secret::new("k"),
        },
    };
    let kept = request_kept(&settings, &forwarded, &candidates(), Reached::Yes, 7)
        .expect("the check is kept");
    assert!(kept.server.expect("the server").with_key);
    let provider = kept.provider.expect("the provider");
    assert_eq!(provider.id, "openrouter");
    assert!(provider.through_server);
}

/// Criterion: no term and no text in a log line, whatever the server does.
#[test]
fn no_line_of_the_log_holds_a_word_of_the_text_or_the_lists_over_a_server() {
    crate::log_capture::start();
    let settings = service_settings();
    let names = Names::of(&settings, HEARD, false, false, &heard_there(true));
    for answer in [
        server_answer(FIRST_CONFIRMED),
        server_answer("Deniware means DanyWhere"),
        server_answer("{\"replace\": [Deniware]}"),
        Err(ServerJobError::Failed(
            crate::post_process_failure::FailureReason::Other("Deniware Build".to_string()),
        )),
        Err(ServerJobError::NotSent(ErrorCode::Unknown)),
    ] {
        let checker = FakeChecker::new(FakeProvider::answering(Vec::new()), FakeServer::default());
        checker
            .server
            .connected(SERVICE, service_offer(true).post_process);
        checker.server.answers(answer);
        let text = settle_waiting(
            &checker,
            &settings,
            &names,
            HEARD.to_string(),
            &mut Vec::new(),
            &|| false,
            &mut None,
        );
        assert!(text.is_some());
    }
    let lines = crate::log_capture::mine();
    assert!(
        lines.iter().any(|line| line.contains("word list check")),
        "the check logged: {lines:?}"
    );
    for word in ["Deniware", "DanyWhere", "Bild", "Build", "zeigt"] {
        let leaking: Vec<&String> = lines.iter().filter(|line| line.contains(word)).collect();
        assert!(leaking.is_empty(), "lines with {word:?}: {leaking:?}");
    }
}
