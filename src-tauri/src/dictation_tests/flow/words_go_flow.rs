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
use danywhere_core::words_go::{text_goes, Asked, Recipient, TextGoes, TextTo};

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
    /// The profile's provider, for the names' check.
    name_check: bool,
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
    got.name_check = goes.name_check.is_some();
    got
}

/// A server with a session named "trooper-frankfurt" that offers the
/// model [`SERVER_MODEL`] and hands on to OpenAI.
fn serving() -> FakeServer {
    let server = FakeServer::default();
    server.connected(
        "trooper-frankfurt",
        PostProcessOffer {
            models: vec![OfferedLlm {
                id: SERVER_MODEL.to_string(),
            }],
            forwards: vec!["openai".to_string()],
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
    let offer = server.as_ref().and_then(|server| server.offer());
    let goes = text_goes(
        &snapshot.settings,
        offer.as_ref(),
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
    let done = Got {
        provider: requests.try_iter().count() > 0,
        server_model: ran
            .iter()
            .any(|(model, _, _)| matches!(model, JobModel::Own { .. })),
        server_hands_on_to: ran.iter().find_map(|(model, _, _)| match model {
            JobModel::Forwarded { provider, .. } => Some(provider.clone()),
            JobModel::Own { .. } => None,
        }),
        name_check: checked(&events),
    };
    (said(&goes), done)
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
    assert!(said.name_check, "{said:?}");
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

#[test]
fn words_go_no_session_and_the_way_back_off_nothing_goes() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let snapshot = snapshot_of(server_model_settings(&url), None, post_processing());
    let (said, done) = said_and_done(
        snapshot,
        Some(FakeServer::default()),
        &requests,
        Script::default(),
    );
    assert_eq!(said, Got::default());
    assert_eq!(done, said);
}

#[test]
fn words_go_no_session_and_the_way_back_on_the_provider_from_here() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let mut settings = server_model_settings(&url);
    settings.server_post_processing_fallback = ServerFallback::ProfileProvider;
    let snapshot = snapshot_of(settings, None, post_processing());
    let (said, done) = said_and_done(
        snapshot,
        Some(FakeServer::default()),
        &requests,
        Script::default(),
    );
    assert!(said.provider, "{said:?}");
    assert_eq!(done, said);
}
