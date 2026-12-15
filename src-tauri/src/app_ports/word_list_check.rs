//! DanyWhere: the app's side of the word list check's port
//! (`word_list_check::AskProvider`, layer rework, strand W6): a request
//! goes out through `llm_client`, with the fields the provider's sign-in
//! adds (`post_process_signin::openrouter_account::openrouter_request_fields`);
//! and the check as "Transcribe Again" and the redo ask it.

use crate::llm_client::{Completion, ReasoningRequest};
use danywhere_core::settings::AppSettings;
use danywhere_core::transcript_text::WordListMatch;
use danywhere_core::word_list_check::{AskProvider, CheckAnswer, CheckNames, CheckRequest};

/// The provider, asked with `llm_client`.
pub struct LlmProvider;

impl AskProvider for LlmProvider {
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
        };
        async move {
            let completion = match request.system {
                Some(system) => {
                    crate::llm_client::send_chat_completion_with_schema(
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
        text: &'a str,
        candidates: &'a [WordListMatch],
    ) -> CheckAnswer<'a> {
        Box::pin(danywhere_core::word_list_check::check(
            &LlmProvider,
            settings,
            text,
            candidates,
        ))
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
        let confirmed =
            danywhere_core::runtime::block_on(check(&LlmProvider, &settings, text, &found));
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
        let confirmed =
            danywhere_core::runtime::block_on(check(&LlmProvider, &settings, text, &found));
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
            &LlmProvider,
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
            &LlmProvider,
            &nonsense,
            "Deniware",
            &found
        ))
        .is_err());
    }
}
