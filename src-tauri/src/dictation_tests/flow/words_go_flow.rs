//! DanyWhere: what the app says of where a dictation's text goes
//! (`danywhere_core::words_go`, the tray's and the footer's line, the
//! sentences of the settings) against what a dictation then does: for each
//! way, the rule is asked before the dictation with its settings and the
//! server's offer, the dictation runs with fakes, and who got the text is
//! compared with what was said. The speech's way is `dictation_place`'s
//! and `server_sign`'s, whose tests run against the stub server
//! (`transcription/recognition/tests/service_states.rs`).

use super::*;
use danywhere_core::post_process_job::{JobDone, JobModel};
use danywhere_core::post_process_place::testing::FakeServer;
use danywhere_core::post_process_place::{ServerFallback, ServerPostProcess, ServerPostProcessing};
use danywhere_core::server_protocol::{OfferedLlm, PostProcessOffer};
use danywhere_core::words_go::{text_goes, Asked, Recipient, ServerSide, TextGoes, TextTo};

/// Whom the names' check went to.
#[derive(Debug, Default, PartialEq, Eq)]
enum Check {
    #[default]
    Nobody,
    /// The profile's provider, asked from this computer.
    Provider,
    /// The server, with a model of its own.
    ServerModel,
    /// The server, to hand on to this provider.
    ServerOnTo(String),
}

/// Who got a dictation's text.
#[derive(Debug, Default, PartialEq, Eq)]
struct Got {
    /// The profile's provider, asked from this computer, for
    /// post-processing.
    provider: bool,
    /// The server, for a model of its own.
    server_model: bool,
    /// The server, to hand on to this provider.
    server_hands_on_to: Option<String>,
    /// Whom the names' check went to.
    name_check: Check,
}

/// Who the rule's answer says gets the text.
fn said(goes: &TextGoes) -> Got {
    let provider_id = |recipient: &Recipient| match recipient {
        Recipient::Provider { id, .. } => id.clone(),
        other => panic!("not a provider: {other:?}"),
    };
    let mut got = Got::default();
    match &goes.post_processing {
        None => {}
        Some(TextTo::Provider { .. }) => got.provider = true,
        Some(TextTo::Server { .. }) => got.server_model = true,
        Some(TextTo::ServerOnTo { provider, .. }) => {
            got.server_hands_on_to = Some(provider_id(provider))
        }
    }
    got.name_check = match &goes.name_check {
        None => Check::Nobody,
        Some(TextTo::Provider { .. }) => Check::Provider,
        Some(TextTo::Server { .. }) => Check::ServerModel,
        Some(TextTo::ServerOnTo { provider, .. }) => Check::ServerOnTo(provider_id(provider)),
    };
    got
}

/// A server with a session named "trooper-frankfurt" that offers the
/// model [`SERVER_MODEL`] and hands on to OpenAI, and knows what a job of
/// this build may require, the word lists' check among it.
fn serving() -> FakeServer {
    let server = FakeServer::default();
    server.connected(
        "trooper-frankfurt",
        PostProcessOffer {
            models: vec![OfferedLlm {
                id: SERVER_MODEL.to_string(),
            }],
            forwards: vec!["openai".to_string()],
            knows: PostProcessOffer::known_requirements(),
            ..Default::default()
        },
    );
    server.answers(Ok(JobDone {
        text: "Server text.".to_string(),
        ..Default::default()
    }));
    server
}

/// Asks the rule for `snapshot`'s dictation with `server`'s offer now,
/// runs the dictation with `script` (and `server`), and gives what was
/// said and who got the text.
fn said_and_done(
    snapshot: DictationSnapshot,
    server: Option<FakeServer>,
    requests: &std::sync::mpsc::Receiver<serde_json::Value>,
    script: Script,
) -> (Got, Got) {
    let (goes, done) = rule_and_done(snapshot, server, requests, script);
    (said(&goes), done)
}

/// [`said_and_done`] with the rule's whole answer, the way back included.
fn rule_and_done(
    snapshot: DictationSnapshot,
    server: Option<FakeServer>,
    requests: &std::sync::mpsc::Receiver<serde_json::Value>,
    script: Script,
) -> (TextGoes, Got) {
    // The server as the dictation's check finds it
    // (`word_list_check::ServerSide::of`).
    let side = ServerSide::of(
        server.as_ref().and_then(|server| server.offer()),
        script.server.as_ref(),
    );
    let goes = text_goes(
        &snapshot.settings,
        &side,
        Asked::Running {
            post_process: snapshot.post_process,
            takes_vocabulary: script.takes_vocabulary,
        },
    );
    let ports = FakePorts::new(Script {
        server_session: server.clone(),
        ..script
    });
    finish(&ports, snapshot);
    let events = ports.take_events();
    let ran = server.map(|server| server.ran()).unwrap_or_default();
    // The server's jobs: a post-processing's, or the names' check's, which
    // carries the candidates (`post_process_job::Job::name_check`).
    let (checks, jobs): (Vec<_>, Vec<_>) = ran
        .into_iter()
        .partition(|(_, job, _)| job.name_check.is_some());
    let forwarded_to = |model: &JobModel| match model {
        JobModel::Forwarded { provider, .. } => Some(provider.clone()),
        JobModel::Own { .. } => None,
    };
    let done = Got {
        provider: requests.try_iter().count() > 0,
        server_model: jobs
            .iter()
            .any(|(model, _, _)| matches!(model, JobModel::Own { .. })),
        server_hands_on_to: jobs.iter().find_map(|(model, _, _)| forwarded_to(model)),
        name_check: match checks.first() {
            Some((model, _, _)) => match forwarded_to(model) {
                Some(provider) => Check::ServerOnTo(provider),
                None => Check::ServerModel,
            },
            None if checked(&events) => Check::Provider,
            None => Check::Nobody,
        },
    };
    (goes, done)
}

/// `settings` with a DanyWhere server in use that is to post-process as
/// `setting` says.
fn with_server(mut settings: AppSettings, setting: ServerPostProcessing) -> AppSettings {
    settings.server_address = "wss://server.example:8443".to_string();
    settings.server_post_processing = setting;
    settings
}

#[test]
fn words_go_speech_here_text_to_the_provider() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let snapshot = snapshot_of(post_process_settings(&url), None, post_processing());
    let (said, done) = said_and_done(snapshot, None, &requests, Script::default());
    assert!(said.provider, "{said:?}");
    assert_eq!(done, said);
}

#[test]
fn words_go_not_post_processed_nothing_goes() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let snapshot = snapshot_with(post_process_settings(&url));
    assert!(!snapshot.post_process);
    let (said, done) = said_and_done(snapshot, None, &requests, Script::default());
    assert_eq!(said, Got::default());
    assert_eq!(done, said);
}

#[test]
fn words_go_the_names_check_goes_to_the_provider() {
    let (url, requests) = llm_server(vec![]);
    let snapshot = snapshot_with(word_list_settings(&url, true));
    assert!(!snapshot.post_process);
    let (said, done) = said_and_done(
        snapshot,
        None,
        &requests,
        Script {
            transcription: Ok(danywhere_core::word_list_check::testing::HEARD.to_string()),
            ..Script::default()
        },
    );
    assert_eq!(said.name_check, Check::Provider, "{said:?}");
    assert_eq!(done, said);
}

#[test]
fn words_go_the_names_check_off_nothing_goes() {
    let (url, requests) = llm_server(vec![]);
    let snapshot = snapshot_with(word_list_settings(&url, false));
    let (said, done) = said_and_done(
        snapshot,
        None,
        &requests,
        Script {
            transcription: Ok(danywhere_core::word_list_check::testing::HEARD.to_string()),
            ..Script::default()
        },
    );
    assert_eq!(said, Got::default());
    assert_eq!(done, said);
}

#[test]
fn words_go_the_names_check_after_a_model_that_takes_the_word_lists() {
    let (url, requests) = llm_server(vec![]);
    let snapshot = snapshot_with(word_list_settings(&url, true));
    let (said, done) = said_and_done(
        snapshot,
        None,
        &requests,
        Script {
            transcription: Ok(danywhere_core::word_list_check::testing::HEARD.to_string()),
            takes_vocabulary: true,
            ..Script::default()
        },
    );
    assert_eq!(said, Got::default());
    assert_eq!(done, said);
}

#[test]
fn words_go_the_names_check_without_a_term() {
    let (url, requests) = llm_server(vec![]);
    let mut settings = word_list_settings(&url, true);
    settings.custom_words.clear();
    settings.profile_words.clear();
    settings.word_lists.clear();
    let snapshot = snapshot_with(settings);
    let (said, done) = said_and_done(
        snapshot,
        None,
        &requests,
        Script {
            transcription: Ok(danywhere_core::word_list_check::testing::HEARD.to_string()),
            ..Script::default()
        },
    );
    assert_eq!(said, Got::default());
    assert_eq!(done, said);
}

#[test]
fn words_go_the_server_s_own_model() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let snapshot = snapshot_of(server_model_settings(&url), None, post_processing());
    let (said, done) = said_and_done(snapshot, Some(serving()), &requests, Script::default());
    assert!(said.server_model, "{said:?}");
    assert_eq!(done, said);
}

#[test]
fn words_go_the_server_hands_on_to_the_provider() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let settings = with_server(post_process_settings(&url), ServerPostProcessing::Forward);
    let snapshot = snapshot_of(settings, None, post_processing());
    let (said, done) = said_and_done(snapshot, Some(serving()), &requests, Script::default());
    assert_eq!(
        said.server_hands_on_to.as_deref(),
        Some("openai"),
        "{said:?}"
    );
    assert_eq!(done, said);
}

/// The server's own model, the session coming while the dictation waits
/// for it (`actions::on_server::attempt`, `SESSION_WAIT`).
fn coming() -> FakeServer {
    let server = serving();
    let offer = server.offer().expect("an offer");
    server.gone();
    server.comes(&offer.server, offer.post_process);
    server
}

#[test]
fn words_go_no_session_the_server_is_named_since_it_may_come() {
    // Said before the dictation: the server, though no session is open,
    // since the dictation waits for one.
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let snapshot = snapshot_of(server_model_settings(&url), None, post_processing());
    let (said, done) = said_and_done(snapshot, Some(coming()), &requests, Script::default());
    assert!(said.server_model, "{said:?}");
    // The session came within the wait: the text went to the server.
    assert_eq!(done, said);
}

#[test]
fn words_go_no_session_and_the_way_back_off_nothing_else_goes() {
    // The session never comes: nothing goes, and nothing but the server
    // was named.
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let snapshot = snapshot_of(server_model_settings(&url), None, post_processing());
    let (goes, done) = rule_and_done(
        snapshot,
        Some(FakeServer::default()),
        &requests,
        Script::default(),
    );
    assert!(said(&goes).server_model, "{goes:?}");
    assert_eq!(goes.post_processing_fallback, None);
    assert_eq!(done, Got::default());
}

#[test]
fn words_go_no_session_and_the_way_back_on_the_provider_is_named_beside_it() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let mut settings = server_model_settings(&url);
    settings.server_post_processing_fallback = ServerFallback::ProfileProvider;
    let snapshot = snapshot_of(settings, None, post_processing());
    let (goes, done) = rule_and_done(
        snapshot,
        Some(FakeServer::default()),
        &requests,
        Script::default(),
    );
    assert!(said(&goes).server_model, "{goes:?}");
    assert!(
        matches!(goes.post_processing_fallback, Some(TextTo::Provider { .. })),
        "{goes:?}"
    );
    // The session never came: the way back, which the rule named.
    assert_eq!(
        done,
        Got {
            provider: true,
            ..Got::default()
        }
    );
}

/// The transcript the check has candidates in.
fn heard_script() -> Script {
    Script {
        transcription: Ok(danywhere_core::word_list_check::testing::HEARD.to_string()),
        ..Script::default()
    }
}

#[test]
fn words_go_the_names_check_goes_to_the_server_the_person_chose() {
    let (url, requests) = llm_server(vec![]);
    let mut settings = with_server(
        word_list_settings(&url, true),
        ServerPostProcessing::Model {
            id: SERVER_MODEL.to_string(),
        },
    );
    settings.server_post_processing_chosen = true;
    let snapshot = snapshot_with(settings);
    assert!(!snapshot.post_process);
    let (said, done) = said_and_done(snapshot, Some(serving()), &requests, heard_script());
    assert_eq!(said.name_check, Check::ServerModel, "{said:?}");
    assert_eq!(done, said);
}

#[test]
fn words_go_the_names_check_goes_to_the_server_that_had_the_audio() {
    let (url, requests) = llm_server(vec![]);
    let settings = with_server(
        word_list_settings(&url, true),
        ServerPostProcessing::Model {
            id: SERVER_MODEL.to_string(),
        },
    );
    let snapshot = snapshot_with(settings);
    let (said, done) = said_and_done(
        snapshot,
        Some(serving()),
        &requests,
        Script {
            server: Some(danywhere_core::history_versions::StepServer::ran(None)),
            ..heard_script()
        },
    );
    assert_eq!(said.name_check, Check::ServerModel, "{said:?}");
    assert_eq!(done, said);
}

#[test]
fn words_go_the_names_check_the_server_hands_on() {
    let (url, requests) = llm_server(vec![]);
    let settings = with_server(
        word_list_settings(&url, true),
        ServerPostProcessing::Forward,
    );
    let snapshot = snapshot_with(settings);
    let (said, done) = said_and_done(snapshot, Some(serving()), &requests, heard_script());
    assert_eq!(
        said.name_check,
        Check::ServerOnTo("openai".to_string()),
        "{said:?}"
    );
    assert_eq!(done, said);
}

#[test]
fn words_go_the_names_check_the_server_away_and_the_text_kept() {
    let (url, requests) = llm_server(vec![]);
    let mut settings = with_server(
        word_list_settings(&url, true),
        ServerPostProcessing::Model {
            id: SERVER_MODEL.to_string(),
        },
    );
    settings.server_post_processing_chosen = true;
    let snapshot = snapshot_with(settings);
    let (said, done) = said_and_done(
        snapshot,
        Some(FakeServer::default()),
        &requests,
        heard_script(),
    );
    assert_eq!(said, Got::default());
    assert_eq!(done, said);
}

/// The names' check is told to the overlay's ➤ once the transcript shows
/// whether it asks somebody: nobody where no word resembles a term, so ➤
/// for the check goes; the provider where one does.
#[test]
fn words_go_the_names_check_tells_the_overlay_whether_it_asks() {
    for (heard, asks) in [
        ("Hallo, wie geht es dir?", false),
        (danywhere_core::word_list_check::testing::HEARD, true),
    ] {
        let (url, _requests) = llm_server(vec![]);
        let snapshot = snapshot_with(word_list_settings(&url, true));
        let session = snapshot.session;
        let ports = FakePorts::new(Script {
            transcription: Ok(heard.to_string()),
            ..Script::default()
        });
        finish(&ports, snapshot);
        let events = ports.take_events();
        assert_eq!(checked(&events), asks, "{heard}");
        assert_eq!(ports.name_check_told(), vec![(session, asks)], "{heard}");
    }
}
