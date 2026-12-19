//! Anthropic's models through OpenRouter are asked as Anthropic itself is
//! asked: one message with everything in it, no system message, no schema
//! for the answer, and nothing said about thinking unless the person chose
//! an effort, so the model thinks as its provider's default has it.
//!
//! Over OpenRouter, Claude Haiku asked with a system message, the schema
//! and thinking switched off carried out commands that were only dictated
//! ("write that in capital letters") far more often than asked as at
//! Anthropic: 769 and 785 of 888 made-up requests came out right that
//! way, against 1250 and 1283 of 1332 asked directly (88 against 96 of
//! 100); with thinking left on, the same form got 823 of 888.
//!
//! Every other model at OpenRouter, and Anthropic's models at any other
//! provider (a proxy of the person's own, say), are asked as before.

use crate::settings::PostProcessProvider;

/// OpenRouter's provider id.
const OPENROUTER: &str = "openrouter";

/// How OpenRouter's ids of Anthropic's models begin.
const ANTHROPIC: &str = "anthropic/";

/// How OpenRouter's aliases of a family's newest model begin
/// (`~anthropic/claude-haiku-latest`).
const LATEST_ALIAS: &str = "~";

/// Whether `model` at the provider `provider_id` is one of Anthropic's
/// models asked through OpenRouter: an id `anthropic/…`, whatever variant
/// follows it (`:beta`, `:thinking`, …), or OpenRouter's alias of a
/// family's newest model, `~anthropic/claude-haiku-latest` and the like.
pub fn is_claude_at_openrouter(provider_id: &str, model: &str) -> bool {
    let model = model.trim().to_ascii_lowercase();
    let model = model.strip_prefix(LATEST_ALIAS).unwrap_or(&model);
    provider_id == OPENROUTER
        && model
            .strip_prefix(ANTHROPIC)
            .is_some_and(|name| !name.is_empty())
}

/// Whether a post-processing request to `model` of `provider` goes with a
/// system message and the answer's schema: where the provider takes them,
/// unless it is Claude through OpenRouter.
pub fn takes_schema(provider: &PostProcessProvider, model: &str) -> bool {
    provider.supports_structured_output && !is_claude_at_openrouter(&provider.id, model)
}

/// Whether a post-processing request to `model` at `provider_id` asks the
/// model to skip its thinking when the person chose no effort: at a
/// provider of the person's own and at OpenRouter, where thinking adds
/// seconds and post-processing rarely gains from it, but never for Claude
/// through OpenRouter, which thinks as its default has it. An effort the
/// person chose goes out as before, for every model.
pub fn skips_thinking_by_default(provider_id: &str, model: &str) -> bool {
    provider_skips_thinking(provider_id) && !is_claude_at_openrouter(provider_id, model)
}

/// Whether a request to the provider `provider_id` asks any model to skip
/// its thinking when the person chose no effort: at a provider of the
/// person's own and at OpenRouter. The word lists' check, which is no
/// post-processing, goes by this alone and by the provider's schema, for
/// Claude through OpenRouter too, in the app (`word_list_check`) and on a
/// server.
pub fn provider_skips_thinking(provider_id: &str) -> bool {
    matches!(provider_id, "custom" | OPENROUTER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    fn factory(id: &str) -> PostProcessProvider {
        get_default_settings()
            .post_process_providers
            .into_iter()
            .find(|provider| provider.id == id)
            .unwrap_or_else(|| panic!("the factory has no provider {id}"))
    }

    #[test]
    fn anthropic_s_models_at_openrouter_are_known_by_their_id_with_any_variant() {
        for model in [
            "anthropic/claude-haiku-5.5",
            "anthropic/claude-haiku-4.5",
            "anthropic/claude-sonnet-4.5:beta",
            "anthropic/claude-3.7-sonnet:thinking",
            " Anthropic/Claude-Haiku-5.5 ",
            // OpenRouter's aliases of a family's newest model.
            "~anthropic/claude-haiku-latest",
            "~anthropic/claude-sonnet-latest",
        ] {
            assert!(is_claude_at_openrouter("openrouter", model), "{model}");
        }
    }

    #[test]
    fn no_other_model_and_no_other_provider_counts() {
        for model in [
            "openai/gpt-5-mini",
            "google/gemini-3-flash:free",
            "nvidia/nemotron-3.5-super-vl:free",
            "someone/anthropic-style-model",
            "anthropic",
            "anthropic/",
            "~anthropic/",
            "~openai/gpt-latest",
            "~~anthropic/claude-haiku-latest",
            "claude-haiku-5-5",
            "",
        ] {
            assert!(!is_claude_at_openrouter("openrouter", model), "{model}");
        }
        for provider in ["anthropic", "custom", "openai", "bedrock_mantle"] {
            assert!(
                !is_claude_at_openrouter(provider, "anthropic/claude-haiku-5.5"),
                "{provider}"
            );
        }
    }

    #[test]
    fn claude_at_openrouter_gets_no_schema_and_keeps_its_thinking() {
        let openrouter = factory("openrouter");
        assert!(openrouter.supports_structured_output);
        for model in [
            "anthropic/claude-haiku-5.5",
            "anthropic/claude-haiku-5.5:beta",
        ] {
            assert!(!takes_schema(&openrouter, model), "{model}");
            assert!(!skips_thinking_by_default("openrouter", model), "{model}");
        }
    }

    // The word lists' check is no post-processing: Claude through
    // OpenRouter is asked to skip its thinking there as every model is.
    #[test]
    fn the_word_list_check_skips_thinking_at_openrouter_and_a_provider_of_one_s_own() {
        assert!(provider_skips_thinking("openrouter"));
        assert!(provider_skips_thinking("custom"));
        for provider in ["anthropic", "openai", "bedrock_mantle"] {
            assert!(!provider_skips_thinking(provider), "{provider}");
        }
    }

    #[test]
    fn every_other_model_is_asked_as_before() {
        let openrouter = factory("openrouter");
        assert!(takes_schema(&openrouter, "openai/gpt-5-mini"));
        assert!(skips_thinking_by_default("openrouter", "openai/gpt-5-mini"));
        // A proxy of the person's own keeps its own rule, whatever its
        // model is called.
        let mut custom = factory("custom");
        custom.supports_structured_output = true;
        assert!(takes_schema(&custom, "anthropic/claude-haiku-5.5"));
        assert!(skips_thinking_by_default(
            "custom",
            "anthropic/claude-haiku-5.5"
        ));
        assert!(!takes_schema(&factory("anthropic"), "claude-haiku-5-5"));
        assert!(!skips_thinking_by_default("anthropic", "claude-haiku-5-5"));
        assert!(!skips_thinking_by_default("openai", "gpt-5-mini"));
    }
}
