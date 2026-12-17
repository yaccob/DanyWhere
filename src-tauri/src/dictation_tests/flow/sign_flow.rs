//! DanyWhere: the overlay's ➤ at every request that carries a dictation's
//! text to somebody, through the dictation's real flow
//! (`danywhere_core::dictation_flow`), its ends told to the board of signs
//! as the app tells them (`server_sign::told`): the post-processing, the
//! check of the names and the way back from the server to the profile's
//! provider; a model here and one only the server has; a link that holds,
//! breaks before the transcript and breaks after it; a recording held and
//! one tapped, whose expectation is told while it records; alone and with a
//! redo of the last dictation for another profile beside it. Wherever a
//! request goes out, ➤ named whom it goes to: a missing sign is worse than
//! one too many. Once every run is over, no sign stays.

use std::sync::Arc;

use super::*;
use danywhere_core::post_process_place::testing::FakeServer;
use danywhere_core::post_process_place::{ServerFallback, ServerJobError, ServerPostProcess};
use danywhere_core::server_protocol::{OfferedLlm, PostProcessOffer};
use danywhere_core::server_sign::told::testing::SignBoard;
use danywhere_core::server_sign::{Holder, SignRun, SignTold, Signs};
use danywhere_core::speech_server::testing::{offered, SERVER_NAME};
use danywhere_core::speech_server::ServerDown;
use danywhere_core::words_go::{Recipient, SentText};

use crate::dictation_tests::fakes::SignWatch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Post-processed by the profile's provider from this computer.
    PostProcess,
    /// Not post-processed; the check of the names asks the provider.
    NamesCheck,
    /// The server's own model is to post-process, and the server loses the
    /// job; the profile's provider takes over from this computer.
    Fallback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Model {
    Here,
    ServerOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    Holds,
    BreaksBeforeTranscript,
    BreaksAfterTranscript,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    Held,
    /// Tapped: its expected end is told while it records, the other way
    /// than its real end then takes.
    Tapped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Beside {
    Alone,
    /// "Paste Last Transcript" for another profile runs meanwhile,
    /// post-processing with Anthropic.
    Redo,
}

const HERE_MODEL: &str = "a-model-only-this-computer-runs";
const SPEECH_ON_SERVER: &str = "parakeet-ultra";

fn on_server() -> String {
    danywhere_core::catalog::app_model_id(SPEECH_ON_SERVER)
        .expect("a model of the catalog")
        .to_string()
}

/// The server's offer for post-processing: its own model.
fn server_offer() -> PostProcessOffer {
    PostProcessOffer {
        models: vec![OfferedLlm {
            id: SERVER_MODEL.to_string(),
        }],
        knows: PostProcessOffer::known_requirements(),
        ..Default::default()
    }
}

/// The settings and the end of a dictation that goes `way` with `model`,
/// against the provider at `url`.
fn settings_for(way: Way, model: Model, url: &str) -> (AppSettings, EndChoice) {
    let (mut settings, end) = match way {
        Way::PostProcess => (post_process_settings(url), post_processing()),
        Way::NamesCheck => (
            word_list_settings(url, true),
            EndChoice::Start(FACTORY_START_ID.to_string()),
        ),
        Way::Fallback => {
            let mut settings = server_model_settings(url);
            settings.server_post_processing_fallback = ServerFallback::ProfileProvider;
            (settings, post_processing())
        }
    };
    // A DanyWhere server is set for the speech, which runs it where the
    // model is only there.
    settings.server_address = "wss://server.example:8443".to_string();
    settings.selected_model = match model {
        Model::Here => HERE_MODEL.to_string(),
        Model::ServerOnly => on_server(),
    };
    (settings, end)
}

/// The receivers ➤ named in `signs`.
fn named(signs: &Option<Signs>) -> Vec<SentText> {
    signs
        .as_ref()
        .map(|signs| {
            signs
                .text
                .sent
                .iter()
                .chain(signs.text.others.iter())
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

fn is_provider(sent: &SentText, provider: &str) -> bool {
    matches!(&sent.receiver.to, Recipient::Provider { id, .. } if id == provider)
}

/// What a case gave: the signs at each request, and those told once the
/// dictation, and then the redo beside it, were over.
struct Ran {
    requests: Vec<(&'static str, Option<Signs>)>,
    after_dictation: Option<Signs>,
    after_all: Option<Signs>,
    provider: String,
}

fn run_case(way: Way, model: Model, link: Link, start: Start, beside: Beside) -> Ran {
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED), ("200 OK", POLISHED)]);
    let (settings, end) = settings_for(way, model, &url);
    let provider = settings.post_process_provider_id.clone();
    let snapshot = snapshot_of(settings, None, end);
    let settings = snapshot.settings.clone();

    let board = Arc::new(SignBoard::default());
    board.files_here(HERE_MODEL);
    board
        .link
        .connected(vec![offered(SPEECH_ON_SERVER, false, true)]);
    if model == Model::ServerOnly {
        board.held_by(Holder::Server {
            model_id: on_server(),
            name: Some(SERVER_NAME.to_string()),
            runs_here: false,
        });
    }
    // The server that is to post-process: there, and it fails the job.
    let server = (way == Way::Fallback).then(|| {
        let server = FakeServer::default();
        server.connected(SERVER_NAME, server_offer());
        server.answers(Err(ServerJobError::Lost { sent: true }));
        board.offers(server.offer());
        server
    });
    let told = Arc::new(SignTold::default());
    let watch = SignWatch {
        told: Arc::clone(&told),
        board: Arc::clone(&board),
        session: snapshot.session,
        after_transcript: Arc::default(),
        at_requests: Arc::default(),
    };

    // A redo for another profile, which post-processes with Anthropic.
    let mut redo_settings = settings.clone();
    redo_settings.post_process_provider_id = "anthropic".to_string();
    redo_settings
        .post_process_api_keys
        .insert("anthropic".to_string(), "sk-test".to_string());
    redo_settings
        .post_process_models
        .insert("anthropic".to_string(), "claude-haiku-5-5".to_string());
    redo_settings.server_post_processing =
        danywhere_core::post_process_place::ServerPostProcessing::Off;
    let redo = (beside == Beside::Redo).then(|| {
        told.redo(
            SignRun {
                audio: None,
                text: &redo_settings,
                post_process: Some(true),
                transcribed: true,
            },
            None,
            &*board,
        )
    });

    // The dictation's start, as `StartReport::profile` tells it.
    let expected = match start {
        Start::Held => snapshot.post_process,
        Start::Tapped => !snapshot.post_process,
    };
    told.begin(
        snapshot.session,
        SignRun::dictation(&settings, Some(expected)),
        true,
        None,
        &*board,
    );
    if start == Start::Tapped {
        // `coordinator_effects::tapped`, while it records.
        told.decide_text(snapshot.session, expected, &*board);
    }

    let mut script = Script {
        server_session: server,
        ..Script::default()
    };
    if way == Way::NamesCheck {
        script.transcription = Ok(danywhere_core::word_list_check::testing::HEARD.to_string());
    }
    if model == Model::ServerOnly {
        script.server = Some(danywhere_core::history_versions::StepServer::ran(Some(
            SERVER_NAME.to_string(),
        )));
    }
    match link {
        Link::Holds => {}
        Link::BreaksBeforeTranscript => {
            board.link.down_for(ServerDown::Unreachable);
            told.look(&*board);
            if model == Model::ServerOnly {
                // Nobody writes it: the recording waits in History.
                script.transcription = Err("the server can't be reached".to_string());
                script.server = None;
            }
        }
        Link::BreaksAfterTranscript => {
            let (board, told) = (Arc::clone(&board), Arc::clone(&told));
            *watch.after_transcript.lock().unwrap() = Some(Box::new(move || {
                board.link.down_for(ServerDown::Unreachable);
                told.look(&*board);
            }));
        }
    }
    let ports = FakePorts::new(script);
    ports.watch_signs(watch.clone());
    finish(&ports, snapshot);
    let after_dictation = board.signs().last().cloned();
    if let Some(redo) = redo {
        told.over(redo, &*board);
    }
    let requests = watch.at_requests.lock().unwrap().clone();
    Ran {
        requests,
        after_dictation,
        after_all: board.signs().last().cloned(),
        provider,
    }
}

#[test]
fn sign_flow_every_request_has_its_arrow() {
    let mut cases = 0;
    for way in [Way::PostProcess, Way::NamesCheck, Way::Fallback] {
        for model in [Model::Here, Model::ServerOnly] {
            for link in [
                Link::Holds,
                Link::BreaksBeforeTranscript,
                Link::BreaksAfterTranscript,
            ] {
                for start in [Start::Held, Start::Tapped] {
                    for beside in [Beside::Alone, Beside::Redo] {
                        cases += 1;
                        let case = format!("{way:?}, {model:?}, {link:?}, {start:?}, {beside:?}");
                        let ran = run_case(way, model, link, start, beside);
                        let lost =
                            model == Model::ServerOnly && link == Link::BreaksBeforeTranscript;
                        assert_eq!(ran.requests.is_empty(), lost, "{case}: {:?}", ran.requests);
                        let whats: Vec<_> = ran.requests.iter().map(|(what, _)| *what).collect();
                        if !lost {
                            assert_eq!(
                                whats,
                                match way {
                                    Way::PostProcess => vec!["post-processing"],
                                    Way::NamesCheck => vec!["names check"],
                                    Way::Fallback => vec!["post-processing", "way back"],
                                },
                                "{case}"
                            );
                        }
                        for (what, signs) in &ran.requests {
                            let named = named(signs);
                            match *what {
                                // Its own model on the server, whose job
                                // the server gets: the cloud or ➤ say so.
                                "post-processing" if way == Way::Fallback => assert!(
                                    signs.as_ref().is_some_and(|signs| signs.text.goes_out()),
                                    "{case}: {what} went out under {signs:?}"
                                ),
                                "way back" => {
                                    assert!(
                                        named.iter().any(|sent| sent.fallback
                                            && is_provider(sent, &ran.provider)),
                                        "{case}: {what} went out under {signs:?}"
                                    )
                                }
                                _ => assert!(
                                    named.iter().any(|sent| is_provider(sent, &ran.provider)),
                                    "{case}: {what} went out under {signs:?}"
                                ),
                            }
                            if beside == Beside::Redo {
                                assert!(
                                    named.iter().any(|sent| is_provider(sent, "anthropic")),
                                    "{case}: the redo's ➤ went at {what}: {signs:?}"
                                );
                            }
                        }
                        match beside {
                            Beside::Alone => assert_eq!(
                                ran.after_dictation,
                                Some(Signs::default()),
                                "{case}: a sign stayed"
                            ),
                            Beside::Redo => {
                                let named = named(&ran.after_dictation);
                                assert!(
                                    named.len() == 1 && is_provider(&named[0], "anthropic"),
                                    "{case}: once the dictation is over: {:?}",
                                    ran.after_dictation
                                );
                                assert_eq!(
                                    ran.after_all,
                                    Some(Signs::default()),
                                    "{case}: a sign stayed"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 72);
}

/// The ways of the case test answer as the flow ran them: the way back
/// went to the provider, and the server got the job first.
#[test]
fn sign_flow_the_way_back_reaches_the_provider() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let (settings, end) = settings_for(Way::Fallback, Model::Here, &url);
    let snapshot = snapshot_of(settings, None, end);
    let server = FakeServer::default();
    server.connected(SERVER_NAME, server_offer());
    server.answers(Err(ServerJobError::Lost { sent: true }));
    let ports = FakePorts::new(Script {
        server_session: Some(server.clone()),
        ..Script::default()
    });
    finish(&ports, snapshot);
    assert_eq!(ports.ways_back(), 1);
    assert_eq!(server.ran().len(), 1);
    assert_eq!(requests.try_iter().count(), 1);
}
