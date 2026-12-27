//! DanyWhere: the app's side of the word list check's port
//! (`word_list_check::AskProvider`, layer rework, strand W6): a request
//! goes out through `llm_client`, with the fields the provider's sign-in
//! adds (`post_process_signin::openrouter_account::openrouter_request_fields`);
//! the server the settings choose (`chosen_server::PostProcessServer`),
//! where the check asks it (`word_list_check::whom`); and the check as
//! "Transcribe Again" and the redo ask it.

use crate::chosen_server::PostProcessServer;
use crate::llm_client::{Completion, ReasoningRequest};
use danywhere_core::post_process_place::ServerOffer;
use danywhere_core::profile_layers::Scope;
use danywhere_core::settings::{AppSettings, PostProcessProvider};
use danywhere_core::transcript_text::WordListMatch;
use danywhere_core::word_list_check::{
    AskProvider, Asker, CheckAnswer, CheckAsks, CheckNames, CheckRequest, ServerSide,
};
use danywhere_core::word_list_recognition::RecognitionGets;
use danywhere_transcription::transcription::TranscriptionManager;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// The server the settings choose, where `asker` is it; `None` for the
/// provider, and in a run without a window, which has no link.
pub fn server_for(
    app: &AppHandle,
    settings: &AppSettings,
    asker: &Asker,
) -> Option<PostProcessServer> {
    match asker {
        Asker::Server { .. } => PostProcessServer::of(app, settings),
        Asker::Provider => None,
    }
}

/// What the server `settings` choose post-processes with now, for whom the
/// check asks; `None` without a session with it, or without a link.
pub fn server_offer(app: &AppHandle, settings: &AppSettings) -> Option<ServerOffer> {
    PostProcessServer::of(app, settings)?.port().offer()
}

/// Whom the check asks in `scope` now (`word_list_check::whom`): with the
/// scope's values over the stored settings, what the server they choose
/// offers now, and whether it transcribes the scope's speech model now
/// (`dictation_place`), as a dictation there would find it.
pub fn asks_in(app: &AppHandle, scope: &Scope) -> CheckAsks {
    let settings = settings_in(app, Some(scope));
    let heard_there = crate::dictation_place::place_now(app, &settings)
        .as_ref()
        .is_some_and(danywhere_core::words_go::speech_at_server);
    CheckAsks::of(
        &settings,
        &ServerSide {
            offer: server_offer(app, &settings),
            heard_there,
            shut_out: crate::chosen_server::shut_out(app, &settings),
        },
    )
}

/// Whether a dictation in `scope`, recognized with the speech model `model`
/// where its step names one of its own, has its model take the word lists
/// (`word_list_recognition`): the step "Check names" asks nobody then.
/// Not where nothing says so, or nothing transcribes a dictation now.
pub fn gets_word_lists_in(app: &AppHandle, scope: &Scope, model: Option<String>) -> bool {
    let mut settings = settings_in(app, Some(scope));
    if let Some(model) = model {
        settings.selected_model = model;
    }
    crate::app_ports::first_terms::word_list_recognition_with(app, &settings)
        .is_some_and(|recognition| recognition.gets == RecognitionGets::Yes)
}

/// The settings a dictation in `scope` has: the scope's values over the
/// stored settings; without a scope, the profile a dictation started now
/// gets (`dictation_place::settings_now`). Every sentence that says where
/// a dictation's text goes on a page with a scope asks with these.
pub fn settings_in(app: &AppHandle, scope: Option<&Scope>) -> AppSettings {
    let Some(scope) = scope else {
        return crate::dictation_place::settings_now(app);
    };
    let stored = crate::settings_store::get_settings(app);
    let values = danywhere_core::dictation_key_inserts::values_of_scope(&stored, Some(scope));
    danywhere_core::app_profiles::with_values(&stored, Some(&values))
}

/// The provider, asked with `llm_client`, with the app's ChatGPT session
/// for ChatGPT's plan (`None`: none).
#[derive(Default)]
pub struct LlmProvider {
    plan: Option<crate::post_process_signin::session::PlanSession>,
}

impl LlmProvider {
    /// Asks with `plan` for ChatGPT's plan.
    pub fn new(plan: Option<crate::post_process_signin::session::PlanSession>) -> Self {
        LlmProvider { plan }
    }
}

impl AskProvider for LlmProvider {
    /// DanyWhere's local model answers now only where it is loaded; else
    /// it is started for the next dictation, and the check doesn't wait.
    fn ready_now(&self, provider: &PostProcessProvider, model: &str) -> bool {
        if provider.id != crate::local_llm::PROVIDER_ID || crate::local_llm::loaded_now(model) {
            return true;
        }
        crate::local_llm::start_for_next(provider, model);
        false
    }

    fn ask(
        &self,
        settings: &AppSettings,
        request: CheckRequest<'_>,
    ) -> impl std::future::Future<Output = Result<Option<String>, String>> + Send {
        let reasoning = ReasoningRequest {
            disable_by_default: request.skip_reasoning,
            effort: None,
            extra_fields: crate::post_process_signin::openrouter_account::openrouter_request_fields(
                settings,
                &request.provider.id,
            ),
            // The answer is a handful of numbers: the endpoint's default.
            answer_limit: None,
            answer_bytes: 0,
            effort_memory: settings.effort_memory.clone(),
        };
        let plan = self.plan.clone();
        async move {
            let plan = plan.as_ref();
            let completion = match request.system {
                Some(system) => {
                    crate::llm_client::send_chat_completion_with_schema(
                        plan,
                        request.provider,
                        request.api_key.to_string(),
                        request.model,
                        request.user,
                        Some(system.to_string()),
                        request.schema,
                        &reasoning,
                    )
                    .await?
                }
                None => {
                    crate::llm_client::send_chat_completion(
                        plan,
                        request.provider,
                        request.api_key.to_string(),
                        request.model,
                        request.user,
                        &reasoning,
                    )
                    .await?
                }
            };
            let Completion { content, .. } = completion;
            Ok(content)
        }
    }
}

/// The check as "Transcribe Again" and the redo for another application's
/// profile ask it (`word_list_check::CheckNames`): with the same provider
/// as a dictation's check (`AppPorts`' `CheckWordList`).
impl CheckNames for crate::app_ports::AppSide {
    fn check_names<'a>(
        &'a self,
        settings: &'a AppSettings,
        asker: &'a Asker,
        text: &'a str,
        candidates: &'a [WordListMatch],
    ) -> CheckAnswer<'a> {
        let server = server_for(&self.0, settings, asker);
        // DanyWhere: the app's ChatGPT session, for ChatGPT's plan.
        let provider =
            LlmProvider::new(crate::post_process_signin::app_side::plan_session(&self.0));
        // DanyWhere: "Forward typed keys" holds as long as it may take
        // where a dictation waits for it (the redo for the application in
        // front at its end); "Transcribe Again" asks it too, and holds
        // nothing (`TranscriptionManager::work_step`).
        self.0.state::<Arc<TranscriptionManager>>().work_step(
            danywhere_core::word_list_check::step_limit(settings, asker, text),
        );
        Box::pin(async move {
            danywhere_core::word_list_check::check_by(
                &provider,
                server.as_ref().map(PostProcessServer::port),
                settings,
                asker,
                text,
                candidates,
            )
            .await
        })
    }

    fn server_offer(&self) -> Option<ServerOffer> {
        server_offer(&self.0, &crate::settings_store::get_settings(&self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::LlmProvider;
    use danywhere_core::llm_test_server::{llm_server, no_server};
    use danywhere_core::word_list_check::testing::{check_settings, pair};
    use danywhere_core::word_list_check::{answer_schema, check, user_content, SYSTEM_PROMPT};
    use std::time::Duration;

    /// The messages of a request body, as (role, content).
    fn messages(request: &serde_json::Value) -> Vec<(String, String)> {
        request["messages"]
            .as_array()
            .expect("messages")
            .iter()
            .map(|message| {
                (
                    message["role"].as_str().unwrap_or_default().to_string(),
                    message["content"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect()
    }

    #[test]
    fn with_structured_output_the_schema_goes_along_and_a_confirmed_pair_comes_back() {
        let (url, requests) = llm_server(vec![(
            "200 OK",
            r#"{"choices":[{"message":{"content":"{\"replace\":[1]}"}}]}"#,
        )]);
        let settings = check_settings(&url, true);
        let found = vec![pair("Deniware", "DanyWhere"), pair("Bild", "Build")];
        let text = "Ich teste Deniware und das Bild.";
        let confirmed = danywhere_core::runtime::block_on(check(
            &LlmProvider::default(),
            &settings,
            text,
            &found,
        ));
        assert_eq!(confirmed, Ok(vec![pair("Deniware", "DanyWhere")]));

        let request = requests.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(request["model"], "model");
        assert_eq!(
            request["response_format"]["json_schema"]["schema"],
            answer_schema()
        );
        assert_eq!(
            messages(&request),
            vec![
                ("system".to_string(), SYSTEM_PROMPT.to_string()),
                ("user".to_string(), user_content(text, &found)),
            ]
        );
    }

    #[test]
    fn without_structured_output_one_message_asks_and_prose_around_the_answer_is_read() {
        let (url, requests) = llm_server(vec![(
            "200 OK",
            r#"{"choices":[{"message":{"content":"Sure: {\"replace\":[2]}"}}]}"#,
        )]);
        let settings = check_settings(&url, false);
        let found = vec![pair("Deniware", "DanyWhere"), pair("Bild", "Build")];
        let text = "Ich teste Deniware und das Bild.";
        let confirmed = danywhere_core::runtime::block_on(check(
            &LlmProvider::default(),
            &settings,
            text,
            &found,
        ));
        assert_eq!(confirmed, Ok(vec![pair("Bild", "Build")]));

        let request = requests.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(request.get("response_format").is_none(), "{request}");
        assert_eq!(
            messages(&request),
            vec![(
                "user".to_string(),
                format!("{SYSTEM_PROMPT}\n\n{}", user_content(text, &found))
            )]
        );
    }

    #[test]
    fn a_provider_that_cannot_be_reached_or_answers_nonsense_is_an_error() {
        let found = vec![pair("Deniware", "DanyWhere")];
        let unreachable = check_settings(&no_server(), true);
        assert!(danywhere_core::runtime::block_on(check(
            &LlmProvider::default(),
            &unreachable,
            "Deniware",
            &found
        ))
        .is_err());
        let (url, _requests) = llm_server(vec![(
            "200 OK",
            r#"{"choices":[{"message":{"content":"I can't tell."}}]}"#,
        )]);
        let nonsense = check_settings(&url, false);
        assert!(danywhere_core::runtime::block_on(check(
            &LlmProvider::default(),
            &nonsense,
            "Deniware",
            &found
        ))
        .is_err());
    }
}
