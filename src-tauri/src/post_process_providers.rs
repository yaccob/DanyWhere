//! DanyWhere: changing the post-processing providers in the settings and
//! deciding how their model list is had. The commands that do this for the
//! settings window (`commands/post_process_settings.rs`) only read the
//! settings, call these and save (strand W4c of the backend rework).

use crate::settings::{
    AppSettings, PostProcessApiFormat, PostProcessProvider, APPLE_INTELLIGENCE_PROVIDER_ID,
};

/// The one provider whose address and API format the user may change.
const CUSTOM_PROVIDER_ID: &str = "custom";

/// Fails unless `settings` has a provider `provider_id`.
pub fn check_exists(settings: &AppSettings, provider_id: &str) -> Result<(), String> {
    if !settings
        .post_process_providers
        .iter()
        .any(|provider| provider.id == provider_id)
    {
        return Err(not_found(provider_id));
    }
    Ok(())
}

fn not_found(provider_id: &str) -> String {
    format!("Provider '{}' not found", provider_id)
}

/// Sets the custom provider's address; any other provider refuses.
pub fn set_base_url(
    settings: &mut AppSettings,
    provider_id: &str,
    base_url: String,
) -> Result<(), String> {
    let provider = settings
        .post_process_provider_mut(provider_id)
        .ok_or_else(|| not_found(provider_id))?;
    if provider.id != CUSTOM_PROVIDER_ID {
        return Err(format!(
            "Provider '{}' does not allow editing the base URL",
            provider.label
        ));
    }
    provider.base_url = base_url;
    Ok(())
}

/// Sets the custom provider's API format; any other provider refuses.
pub fn set_api_format(
    settings: &mut AppSettings,
    provider_id: &str,
    api_format: PostProcessApiFormat,
) -> Result<(), String> {
    let provider = settings
        .post_process_provider_mut(provider_id)
        .ok_or_else(|| not_found(provider_id))?;
    if provider.id != CUSTOM_PROVIDER_ID {
        return Err(format!(
            "Provider '{}' does not allow changing the API format",
            provider.label
        ));
    }
    provider.api_format = api_format;
    Ok(())
}

/// Stores `api_key` for the provider `provider_id`.
pub fn set_api_key(
    settings: &mut AppSettings,
    provider_id: &str,
    api_key: String,
) -> Result<(), String> {
    check_exists(settings, provider_id)?;
    settings
        .post_process_api_keys
        .insert(provider_id.to_string(), api_key);
    Ok(())
}

/// Stores `model` for the provider `provider_id`; an effort the new model
/// doesn't take shows "Model Default" (`post_process_effort`).
pub fn set_model(
    settings: &mut AppSettings,
    provider_id: &str,
    model: String,
) -> Result<(), String> {
    check_exists(settings, provider_id)?;
    settings
        .post_process_models
        .insert(provider_id.to_string(), model);
    crate::post_process_effort::drop_if_unsupported(settings, provider_id);
    Ok(())
}

/// Makes `provider_id` the provider post-processing uses.
pub fn select(settings: &mut AppSettings, provider_id: &str) -> Result<(), String> {
    check_exists(settings, provider_id)?;
    settings.post_process_provider_id = provider_id.to_string();
    Ok(())
}

/// Whether listing a provider's models needs its API key. A local server
/// (custom) may need none, and OpenRouter's list is public, so it can show
/// before a key is entered.
pub fn model_list_needs_api_key(provider_id: &str) -> bool {
    !matches!(provider_id, CUSTOM_PROVIDER_ID | "openrouter")
}

/// How a provider's models are had.
#[derive(Debug, Clone, PartialEq)]
pub enum ModelList {
    /// Known without asking anyone (Apple Intelligence's one model).
    Known(Vec<String>),
    /// Asked of the provider, with this key (empty: none).
    Fetch {
        provider: PostProcessProvider,
        api_key: String,
    },
}

/// How the models of `provider_id` are had. `apple_intelligence_model` is
/// Apple Intelligence's model where this build has it (macOS on Apple
/// silicon), `None` elsewhere.
pub fn model_list(
    settings: &AppSettings,
    provider_id: &str,
    apple_intelligence_model: Option<&str>,
) -> Result<ModelList, String> {
    let provider = settings
        .post_process_provider(provider_id)
        .ok_or_else(|| not_found(provider_id))?;

    if provider.id == APPLE_INTELLIGENCE_PROVIDER_ID {
        return match apple_intelligence_model {
            Some(model) => Ok(ModelList::Known(vec![model.to_string()])),
            None => Err("Apple Intelligence is only available on Apple silicon Macs running macOS 15 or later.".to_string()),
        };
    }

    let api_key = settings
        .post_process_api_keys
        .get(provider_id)
        .cloned()
        .unwrap_or_default();
    // Skip fetching if no API key for providers that typically need one.
    if api_key.trim().is_empty() && model_list_needs_api_key(&provider.id) {
        return Err(format!(
            "API key is required for {}. Please add an API key to list available models.",
            provider.label
        ));
    }
    Ok(ModelList::Fetch {
        provider: provider.clone(),
        api_key,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    fn apple_intelligence() -> PostProcessProvider {
        PostProcessProvider {
            id: APPLE_INTELLIGENCE_PROVIDER_ID.to_string(),
            label: "Apple Intelligence".to_string(),
            base_url: "apple-intelligence://local".to_string(),
            allow_base_url_edit: false,
            models_endpoint: None,
            supports_structured_output: true,
            api_format: PostProcessApiFormat::default(),
        }
    }

    /// The factory settings with Apple Intelligence among the providers,
    /// whatever this build offers.
    fn settings() -> AppSettings {
        let mut settings = get_default_settings();
        if settings
            .post_process_provider(APPLE_INTELLIGENCE_PROVIDER_ID)
            .is_none()
        {
            settings.post_process_providers.push(apple_intelligence());
        }
        settings
    }

    #[test]
    fn an_unknown_provider_does_not_exist() {
        let settings = settings();
        assert!(check_exists(&settings, "openrouter").is_ok());
        assert_eq!(
            check_exists(&settings, "nowhere"),
            Err("Provider 'nowhere' not found".to_string())
        );
    }

    #[test]
    fn only_the_custom_provider_takes_an_address_and_a_format() {
        let mut settings = settings();
        set_base_url(&mut settings, "custom", "http://localhost:8080/v1".into()).unwrap();
        assert_eq!(
            settings.post_process_provider("custom").unwrap().base_url,
            "http://localhost:8080/v1"
        );

        let openrouter_url = settings
            .post_process_provider("openrouter")
            .unwrap()
            .base_url
            .clone();
        let refused = set_base_url(&mut settings, "openrouter", "http://evil".into());
        assert!(
            refused
                .unwrap_err()
                .contains("does not allow editing the base URL"),
            "the refusal names what is refused"
        );
        assert_eq!(
            settings
                .post_process_provider("openrouter")
                .unwrap()
                .base_url,
            openrouter_url
        );
        assert_eq!(
            set_base_url(&mut settings, "nowhere", "x".into()),
            Err("Provider 'nowhere' not found".to_string())
        );

        let format = PostProcessApiFormat::default();
        set_api_format(&mut settings, "custom", format).unwrap();
        assert!(set_api_format(&mut settings, "openrouter", format)
            .unwrap_err()
            .contains("does not allow changing the API format"));
        assert_eq!(
            set_api_format(&mut settings, "nowhere", format),
            Err("Provider 'nowhere' not found".to_string())
        );
    }

    #[test]
    fn keys_models_and_the_choice_go_only_to_providers_that_exist() {
        let mut settings = settings();
        set_api_key(&mut settings, "openrouter", "sk-or-test".into()).unwrap();
        assert_eq!(
            settings
                .post_process_api_keys
                .get("openrouter")
                .map(String::as_str),
            Some("sk-or-test")
        );
        set_model(&mut settings, "openrouter", "some/model".into()).unwrap();
        assert_eq!(
            settings
                .post_process_models
                .get("openrouter")
                .map(String::as_str),
            Some("some/model")
        );
        select(&mut settings, "openrouter").unwrap();
        assert_eq!(settings.post_process_provider_id, "openrouter");

        for refused in [
            set_api_key(&mut settings, "nowhere", "k".into()),
            set_model(&mut settings, "nowhere", "m".into()),
            select(&mut settings, "nowhere"),
        ] {
            assert_eq!(refused, Err("Provider 'nowhere' not found".to_string()));
        }
        assert!(!settings.post_process_api_keys.contains_key("nowhere"));
        assert!(!settings.post_process_models.contains_key("nowhere"));
        assert_eq!(settings.post_process_provider_id, "openrouter");
    }

    // DanyWhere: OpenRouter's model list is public, so the list can load
    // before a key is entered; every other provider answers 401 without one.
    #[test]
    fn openrouter_lists_its_models_without_a_key_the_others_need_one() {
        assert!(!model_list_needs_api_key("custom"));
        assert!(!model_list_needs_api_key("openrouter"));
        for id in [
            "openai",
            "anthropic",
            "groq",
            "cerebras",
            "zai",
            "bedrock_mantle",
        ] {
            assert!(model_list_needs_api_key(id), "{id}");
        }
    }

    #[test]
    fn apple_intelligence_has_its_one_model_where_the_build_has_it() {
        let settings = settings();
        assert_eq!(
            model_list(
                &settings,
                APPLE_INTELLIGENCE_PROVIDER_ID,
                Some("Apple Intelligence")
            ),
            Ok(ModelList::Known(vec!["Apple Intelligence".to_string()]))
        );
        assert!(model_list(&settings, APPLE_INTELLIGENCE_PROVIDER_ID, None)
            .unwrap_err()
            .contains("only available on Apple silicon"));
    }

    #[test]
    fn a_list_that_needs_a_key_is_not_asked_for_without_one() {
        let mut settings = settings();
        let anthropic = settings
            .post_process_provider("anthropic")
            .expect("the factory providers have Anthropic")
            .clone();
        settings.post_process_api_keys.remove("anthropic");
        let refused = model_list(&settings, "anthropic", None).unwrap_err();
        assert!(
            refused.contains(&format!("API key is required for {}", anthropic.label)),
            "{refused}"
        );

        settings
            .post_process_api_keys
            .insert("anthropic".into(), "sk-ant-test".into());
        assert_eq!(
            model_list(&settings, "anthropic", None),
            Ok(ModelList::Fetch {
                provider: anthropic,
                api_key: "sk-ant-test".into(),
            })
        );
    }

    #[test]
    fn openrouter_is_asked_even_without_a_key() {
        let mut settings = settings();
        settings.post_process_api_keys.remove("openrouter");
        let openrouter = settings
            .post_process_provider("openrouter")
            .unwrap()
            .clone();
        assert_eq!(
            model_list(&settings, "openrouter", None),
            Ok(ModelList::Fetch {
                provider: openrouter,
                api_key: String::new(),
            })
        );
        assert_eq!(
            model_list(&settings, "nowhere", None),
            Err("Provider 'nowhere' not found".to_string())
        );
    }
}
