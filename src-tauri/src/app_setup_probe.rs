//! DanyWhere: the app's side of the post-processing setup's probe
//! (`post_process_setup::SetupProbe`; strand W4c, 2026-12-02): the
//! providers over the network through `llm_client`, the sample through a
//! dictation's post-processing (`actions`). The setup's decisions stay in
//! the core (`post_process_setup::check_key`, `run_sample`); this answers
//! their questions.

use std::time::Duration;

use danywhere_core::post_process_failure::PostProcessFailure;
use danywhere_core::post_process_setup::SetupProbe;
use danywhere_core::settings::{AppSettings, PostProcessProvider};

/// How the core learns whether a model of DanyWhere's own is on this
/// computer (`post_process_setup::set_local_model_check`): the engine's
/// answer.
pub fn local_model_check() -> fn(&str) -> bool {
    crate::local_llm::model_on_disk
}

/// Asks the providers over the network and post-processes as a dictation
/// does.
pub struct NetworkProbe;

impl SetupProbe for NetworkProbe {
    async fn fetch_models(
        &self,
        provider: &PostProcessProvider,
        api_key: &str,
        limit: Duration,
    ) -> Result<Vec<String>, String> {
        crate::llm_client::fetch_models(provider, api_key.to_string(), limit).await
    }

    async fn ollama_tags(
        &self,
        provider: &PostProcessProvider,
        api_key: &str,
        limit: Duration,
    ) -> Result<Vec<String>, String> {
        let base = provider.base_url.trim_end_matches('/');
        let url = format!("{}/api/tags", base.strip_suffix("/v1").unwrap_or(base));
        let client = crate::http_route::builder_for(&url)
            .timeout(limit)
            .build()
            .map_err(|e| format!("Failed to fetch models (kind: builder): {e}"))?;
        let mut request = client.get(&url).header(
            reqwest::header::USER_AGENT,
            crate::llm_client::DANYWHERE_USER_AGENT,
        );
        if !api_key.is_empty() {
            request = request.bearer_auth(api_key);
        }
        let response = request.send().await.map_err(|e| {
            let kind = if e.is_connect() {
                "connect"
            } else if e.is_timeout() {
                "timeout"
            } else {
                "request"
            };
            format!("Failed to fetch models (kind: {kind})")
        })?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!("Model list request failed ({status}): {text}"));
        }
        let parsed: serde_json::Value = serde_json::from_str(&text)
            .map_err(|_| "Failed to parse model list response (kind: decode)".to_string())?;
        Ok(parsed["models"]
            .as_array()
            .map(|models| {
                models
                    .iter()
                    .filter_map(|model| model["name"].as_str().or_else(|| model["model"].as_str()))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn send_one_token(
        &self,
        provider: &PostProcessProvider,
        api_key: &str,
        model: &str,
        limit: Duration,
    ) -> Result<(), String> {
        crate::llm_client::send_warmup(provider, api_key, model, None, limit).await
    }

    async fn post_process(
        &self,
        layer: &AppSettings,
        text: &str,
    ) -> (Option<String>, Option<PostProcessFailure>) {
        // The sample text is in the app's language (the setup's
        // `sample.text`), as a dictation would be in its own: the local
        // model gets the factory prompt as it would for a dictation.
        let processed = crate::actions::process_transcription_with_settings(
            layer,
            text,
            None,
            true,
            &[],
            Some(&layer.app_language),
            |_| None,
        )
        .await;
        (
            processed.post_processed_text,
            processed.post_process_failure,
        )
    }
}

/// The setup's key check and sample against a server of the test's own:
/// what goes over the network and what comes back.
#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::post_process_setup::{check_key, run_sample, FailureDto, KeyCheck};
    use danywhere_core::settings::{get_default_settings, PostProcessMode};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    #[test]
    fn the_setup_asks_the_engine_whether_the_local_model_is_on_disk() {
        let check = local_model_check();
        crate::local_llm::pretend_on_disk(true);
        assert!(check("gemma-4-12b"));
        crate::local_llm::pretend_on_disk(false);
        assert!(!check("gemma-4-12b"));
    }

    fn names(models: &[&str]) -> Vec<String> {
        models.iter().map(|model| model.to_string()).collect()
    }

    /// The default settings, post-processing with `provider_id` and `model`.
    fn with_provider(provider_id: &str, model: &str) -> AppSettings {
        let mut settings = get_default_settings();
        settings.post_process_provider_id = provider_id.to_string();
        settings
            .post_process_models
            .insert(provider_id.to_string(), model.to_string());
        settings
    }

    // ---- Checking a key against a server -------------------------------------------

    /// Answers one request per entry of `responses`, in turn, and hands over
    /// each request's first line and body.
    fn serve_in_turn(
        responses: Vec<(&'static str, &'static str)>,
    ) -> (String, mpsc::Receiver<(String, String)>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for (status, body) in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut request = Vec::new();
                let mut buffer = [0_u8; 8192];
                loop {
                    let n = stream.read(&mut buffer).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&request).to_string();
                    if let Some(end) = text.find("\r\n\r\n") {
                        let length = text[..end]
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if request.len() >= end + 4 + length {
                            let first = text.lines().next().unwrap_or_default().to_string();
                            let _ = tx.send((first, text[end + 4..].to_string()));
                            break;
                        }
                    }
                }
                let response = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        (format!("http://{address}"), rx)
    }

    const LONG: Duration = Duration::from_secs(10);

    /// The default settings with provider `id` at `base_url`.
    fn at(id: &str, base_url: &str) -> AppSettings {
        let mut settings = get_default_settings();
        let provider = settings
            .post_process_provider_mut(id)
            .unwrap_or_else(|| panic!("{id}"));
        provider.base_url = base_url.to_string();
        settings
    }

    fn check(settings: &AppSettings, id: &str, key: &str) -> Result<KeyCheck, FailureDto> {
        danywhere_core::runtime::block_on(check_key(&NetworkProbe, settings, id, key))
    }

    #[test]
    fn a_key_is_checked_with_the_providers_model_list() {
        let (url, requests) = serve_in_turn(vec![(
            "200 OK",
            r#"{"data":[{"id":"llama-3.1-8b-instant"},{"id":"openai/gpt-oss-120b"}]}"#,
        )]);
        let result = check(&at("groq", &url), "groq", "gsk-test");
        assert_eq!(
            result,
            Ok(KeyCheck {
                models: names(&["llama-3.1-8b-instant", "openai/gpt-oss-120b"]),
                recommended: Some("openai/gpt-oss-120b".to_string()),
            })
        );
        let (first, _) = requests.recv_timeout(LONG).expect("the model list");
        assert!(first.starts_with("GET /models"), "{first}");
    }

    #[test]
    fn a_refused_key_says_so() {
        let (url, _requests) = serve_in_turn(vec![(
            "401 Unauthorized",
            r#"{"error":{"message":"Invalid API Key","type":"invalid_request_error","code":"invalid_api_key"}}"#,
        )]);
        let result = check(&at("groq", &url), "groq", "gsk-wrong");
        let failure = result.expect_err("refused");
        assert_eq!(failure.reason, "key-refused");
        let detail: serde_json::Value =
            serde_json::from_str(failure.detail.as_deref().expect("a detail")).unwrap();
        assert_eq!(detail["reason"], "key-refused");
        assert_eq!(detail["providerId"], "groq");
        assert_eq!(detail["provider"], "Groq");
    }

    #[test]
    fn a_key_whose_model_list_is_open_to_all_is_tried_with_one_token() {
        // Hugging Face's router lists its models to anyone: a request for
        // one token with the recommended model checks the key.
        let (url, requests) = serve_in_turn(vec![
            ("200 OK", r#"{"data":[{"id":"openai/gpt-oss-120b"}]}"#),
            (
                "401 Unauthorized",
                r#"{"error":"Invalid credentials in Authorization header"}"#,
            ),
        ]);
        let result = check(&at("huggingface", &url), "huggingface", "hf_wrong");
        assert_eq!(result.expect_err("refused").reason, "key-refused");
        let _ = requests.recv_timeout(LONG).expect("the model list");
        let (first, body) = requests.recv_timeout(LONG).expect("the one-token request");
        assert!(first.starts_with("POST /chat/completions"), "{first}");
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["model"], "openai/gpt-oss-120b");
        assert_eq!(body["max_tokens"], 1);
    }

    #[test]
    fn ollama_cloud_lists_its_models_by_their_tags_when_v1_has_none() {
        let (url, requests) = serve_in_turn(vec![
            ("404 Not Found", "404 page not found"),
            (
                "200 OK",
                r#"{"models":[{"name":"qwen3:480b","model":"qwen3:480b"},{"name":"gemma4:31b","model":"gemma4:31b"}]}"#,
            ),
        ]);
        let base = format!("{url}/v1");
        let result = check(&at("ollama_cloud", &base), "ollama_cloud", "ollama-test");
        assert_eq!(
            result,
            Ok(KeyCheck {
                models: names(&["qwen3:480b", "gemma4:31b"]),
                recommended: Some("gemma4:31b".to_string()),
            })
        );
        let (first, _) = requests.recv_timeout(LONG).unwrap();
        assert!(first.starts_with("GET /v1/models"), "{first}");
        let (second, _) = requests.recv_timeout(LONG).unwrap();
        assert!(second.starts_with("GET /api/tags"), "{second}");
    }

    #[test]
    fn an_empty_key_is_refused_without_a_request() {
        let (url, requests) = serve_in_turn(vec![("200 OK", r#"{"data":[]}"#)]);
        let result = check(&at("groq", &url), "groq", "  ");
        assert_eq!(result.expect_err("no key").reason, "no-api-key");
        assert!(requests.recv_timeout(Duration::from_millis(300)).is_err());
        let unknown = check(&get_default_settings(), "nowhere", "key");
        assert_eq!(unknown.expect_err("no provider").reason, "no-provider");
    }

    // ---- The sample -------------------------------------------------------------

    const POLISHED: &str =
        r#"{"choices":[{"message":{"content":"polished"},"finish_reason":"stop"}]}"#;

    /// Defaults (in use) that post-process with the custom server at
    /// `base_url` and model "model", set to never post-process, no prompt
    /// active.
    fn sample_settings(base_url: &str) -> AppSettings {
        let mut settings = at("custom", base_url);
        settings.post_process_provider_id = "custom".to_string();
        settings
            .post_process_models
            .insert("custom".to_string(), "model".to_string());
        settings.post_process_mode = PostProcessMode::Never;
        danywhere_core::profiles::ensure_profiles(&mut settings);
        settings
    }

    #[test]
    fn the_sample_runs_with_the_defaults_even_when_they_never_post_process() {
        let (url, requests) = serve_in_turn(vec![("200 OK", POLISHED)]);
        let result = danywhere_core::runtime::block_on(run_sample(
            &NetworkProbe,
            &sample_settings(&url),
            "hello there",
        ));
        let sample = result.expect("a result");
        assert_eq!(sample.output, "polished");
        assert_eq!(sample.model, "model");
        let (first, body) = requests.recv_timeout(LONG).expect("the request");
        assert!(first.starts_with("POST /chat/completions"), "{first}");
        // No prompt was active: the factory prompt asks.
        assert!(body.contains("hello there"), "{body}");
        assert!(body.contains("Clean up the transcript"), "{body}");
    }

    #[test]
    fn a_failed_sample_names_its_reason() {
        let (url, _requests) = serve_in_turn(vec![(
            "404 Not Found",
            r#"{"error":{"message":"model 'model' not found","type":"not_found_error","param":null,"code":null}}"#,
        )]);
        let result = danywhere_core::runtime::block_on(run_sample(
            &NetworkProbe,
            &sample_settings(&url),
            "hello",
        ));
        let failure = result.expect_err("fails");
        assert_eq!(failure.reason, "model-not-found");
        let detail: serde_json::Value =
            serde_json::from_str(failure.detail.as_deref().expect("a detail")).unwrap();
        assert_eq!(detail["model"], "model");
        // Not set up: no request.
        let not_set_up = with_provider("groq", "model");
        let result =
            danywhere_core::runtime::block_on(run_sample(&NetworkProbe, &not_set_up, "hello"));
        assert_eq!(result.expect_err("not set up").reason, "no-api-key");
    }
}
