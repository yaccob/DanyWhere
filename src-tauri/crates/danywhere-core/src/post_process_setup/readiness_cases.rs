//! The cases the window's copy of the readiness is checked against too
//! (`src/lib/postProcessSetup/readiness.test.ts`): `backend` is what
//! [`post_process_ready`] says.

use super::*;
use crate::settings::get_default_settings;

/// The default settings with the case's providers, provider, model, key,
/// sign-in and local model.
fn settings_of(case: &serde_json::Value) -> AppSettings {
    let text = |field: &str| case[field].as_str().map(str::to_string);
    let mut settings = get_default_settings();
    let template = settings.post_process_providers[0].clone();
    settings.post_process_providers = case["providers"]
        .as_array()
        .expect("providers")
        .iter()
        .map(|id| PostProcessProvider {
            id: id.as_str().expect("a provider id").to_string(),
            ..template.clone()
        })
        .collect();
    let provider = text("provider").expect("provider");
    settings.post_process_models.clear();
    settings.post_process_api_keys.clear();
    if let Some(model) = text("model") {
        settings.post_process_models.insert(provider.clone(), model);
    }
    if let Some(key) = text("key") {
        settings.post_process_api_keys.insert(provider.clone(), key);
    }
    settings.post_process_provider_id = provider;
    settings.chatgpt_signed_in = case["chatgpt_signed_in"].as_bool().expect("signed in");
    settings.local_models =
        LocalModels::fixed(case["local_model_on_disk"].as_bool().expect("on disk"));
    settings
}

#[test]
fn every_shared_case_is_as_ready_as_the_table_says() {
    let table: serde_json::Value =
        serde_json::from_str(include_str!("readiness_cases.json")).expect("the table");
    let cases = table["cases"].as_array().expect("its cases");
    assert!(cases.len() > 20, "too few cases: {}", cases.len());
    for case in cases {
        let expected: Readiness =
            serde_json::from_value(case["backend"].clone()).expect("a readiness");
        assert_eq!(post_process_ready(&settings_of(case)), expected, "{case}");
    }
}
