//! The providers' client against a real Sharplight server through the
//! provider "Custom", as the app asks it with the server's base address and
//! key: the model list, a warm-up and a post-processing with and without a
//! schema. Step 0 of moving the app onto Sharplight's protocol: nothing in
//! the app changes for it. Run by hand with `DANYWHERE_SHARPLIGHT_TEST_BASE`,
//! `DANYWHERE_SHARPLIGHT_TEST_KEY`, `DANYWHERE_SHARPLIGHT_TEST_CHAT_MODEL`
//! and `--ignored`.

use std::time::{Duration, Instant};

use danywhere_core::settings::get_default_settings;
use danywhere_llm::client::{
    fetch_models, send_chat_completion_with_schema, send_warmup, ReasoningRequest,
};

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

#[tokio::test]
#[ignore = "needs a Sharplight server and its key"]
async fn custom_post_processes_through_a_sharplight_server() {
    let mut provider = get_default_settings()
        .post_process_providers
        .into_iter()
        .find(|provider| provider.id == "custom")
        .expect("the provider Custom");
    provider.base_url = var("DANYWHERE_SHARPLIGHT_TEST_BASE");
    let key = var("DANYWHERE_SHARPLIGHT_TEST_KEY");
    let model = var("DANYWHERE_SHARPLIGHT_TEST_CHAT_MODEL");

    let efforts = danywhere_core::post_process_effort::EffortMemory::new();
    let models = fetch_models(&provider, key.clone(), Duration::from_secs(10), &efforts)
        .await
        .expect("the model list");
    println!("models: {models:?}");
    assert!(models.contains(&model), "{models:?}");

    let system = "Korrigiere Rechtschreibung und Zeichensetzung des Diktats. Antworte nur mit dem korrigierten Text.";
    let started = Instant::now();
    send_warmup(
        &provider,
        &key,
        &model,
        Some(system),
        Duration::from_secs(30),
    )
    .await
    .expect("the warm-up");
    println!("warm-up: {} ms", started.elapsed().as_millis());

    let dictation =
        "das ist ein test der nachbearbeitung über den sharplight server komma bitte korrigieren";
    for round in 1..=2 {
        let started = Instant::now();
        let completion = send_chat_completion_with_schema(
            &provider,
            key.clone(),
            &model,
            dictation.to_string(),
            Some(system.to_string()),
            None,
            &ReasoningRequest::default(),
        )
        .await
        .expect("a post-processing");
        let text = completion.content.unwrap_or_default();
        println!(
            "plain {round}: {} ms: {text}",
            started.elapsed().as_millis()
        );
        assert!(!text.trim().is_empty());
    }

    // The structured request the app sends where a provider supports it.
    let schema = serde_json::json!({
        "type": "object",
        "properties": { "transcription": { "type": "string" } },
        "required": ["transcription"],
        "additionalProperties": false
    });
    let started = Instant::now();
    let completion = send_chat_completion_with_schema(
        &provider,
        key.clone(),
        &model,
        dictation.to_string(),
        Some(system.to_string()),
        Some(schema),
        &ReasoningRequest::default(),
    )
    .await
    .expect("a structured post-processing");
    let text = completion.content.unwrap_or_default();
    println!("schema: {} ms: {text}", started.elapsed().as_millis());
    let answer: serde_json::Value = serde_json::from_str(&text).expect("JSON by the schema");
    assert!(answer["transcription"].is_string(), "{answer}");

    // A wrong key is refused.
    let refused = fetch_models(
        &provider,
        "sl_wrong".to_string(),
        Duration::from_secs(10),
        &efforts,
    )
    .await;
    println!("wrong key: {refused:?}");
    assert!(refused.is_err());
}
