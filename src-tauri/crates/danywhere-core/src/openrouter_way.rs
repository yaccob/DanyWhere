//! DanyWhere: the way a request to OpenRouter takes.
//!
//! What a key at OpenRouter may be used for is the user's choice when
//! signing in (`post_process_stored::OpenRouterConnection`): the free
//! models, whose providers may keep what they are sent, or credit, where a
//! request goes only to providers that don't. A key entered by hand comes
//! with no such choice. [`OpenRouterWay`] is that choice as one value, and
//! [`OpenRouterWay::request_fields`] is what it adds to a request.
//!
//! Whoever sends the request builds the fields from the way, with this one
//! function: the app from its settings, and a DanyWhere server from the way
//! that came with the job (`post_process_job::Job::openrouter_way`). Only
//! the computer that signed in knows the way, so it says it; where the
//! request goes and what it looks like is never a job's to say.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::post_process_setup::OPENROUTER_PROVIDER_ID;
use crate::post_process_stored::OpenRouterConnection;
use crate::settings::AppSettings;

/// OpenRouter refuses a longer `models` list: "'models' array must have 3
/// items or fewer." (HTTP 400, tried 2026-11-26).
pub const MAX_FALLBACK_MODELS: usize = 3;

/// The way a request to OpenRouter takes, by what is known of its key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OpenRouterWay {
    /// The key was entered by hand: no sign-in says anything of it, and a
    /// request gets nothing added.
    ByHand,
    /// The free models: a request falls back through `models`, in their
    /// order (at most [`MAX_FALLBACK_MODELS`] are sent), and a 429 may be
    /// the free models' daily limit.
    Free {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        models: Vec<String>,
    },
    /// Credit: a request goes only to providers that don't collect data
    /// (`provider.data_collection = "deny"`), also before the account was
    /// topped up.
    Credit,
}

impl OpenRouterWay {
    /// The way of the key whose sign-in left `connection`; a key without
    /// one was entered by hand. Signed in for credit it is never the free
    /// models; signed in for the free models it is always them, also with
    /// credit; a connection stored before the setup asked follows the tier
    /// (review of 2026-11-27, H1 and M1).
    pub fn of(connection: Option<&OpenRouterConnection>) -> Self {
        let Some(connection) = connection else {
            return Self::ByHand;
        };
        let free = !connection.paid_only && (connection.free_only || connection.free_tier);
        if free {
            Self::Free {
                models: connection
                    .free_models
                    .iter()
                    .take(MAX_FALLBACK_MODELS)
                    .cloned()
                    .collect(),
            }
        } else {
            Self::Credit
        }
    }

    /// The way of a request with `settings` to the provider `provider_id`;
    /// `None` for any provider but OpenRouter.
    pub fn for_provider(settings: &AppSettings, provider_id: &str) -> Option<Self> {
        (provider_id == OPENROUTER_PROVIDER_ID)
            .then(|| Self::of(settings.openrouter_connection.as_ref()))
    }

    /// The fields a chat completion request gets on this way: `models` (the
    /// free models to fall back on, at most [`MAX_FALLBACK_MODELS`]) on the
    /// free way, `provider.data_collection = "deny"` with credit, nothing
    /// for a key entered by hand. The request's `model` should be the
    /// list's first: a request with `model` and three `models` is accepted
    /// (tried 2026-11-26), and whether OpenRouter tries `model` first or
    /// only `models`, the list's first then comes first.
    pub fn request_fields(&self) -> Map<String, Value> {
        let mut fields = Map::new();
        match self {
            Self::ByHand => {}
            Self::Free { models } => {
                if !models.is_empty() {
                    let models: Vec<Value> = models
                        .iter()
                        .take(MAX_FALLBACK_MODELS)
                        .map(|model| Value::String(model.clone()))
                        .collect();
                    fields.insert("models".to_string(), Value::Array(models));
                }
            }
            Self::Credit => {
                fields.insert("provider".to_string(), json!({ "data_collection": "deny" }));
            }
        }
        fields
    }

    /// Whether requests on this way go to the free models, so that a 429
    /// may be their daily limit (`post_process_failure::may_be_free_daily_limit`).
    pub fn uses_free_models(&self) -> bool {
        matches!(self, Self::Free { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    const FREE: [&str; 4] = ["a:free", "b:free", "c:free", "d:free"];

    fn models(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    /// A connection on the free tier or with credit, signed in for the free
    /// models, for credit, or before the setup asked.
    fn connection(free_tier: bool, paid_only: bool, free_only: bool) -> OpenRouterConnection {
        OpenRouterConnection {
            free_tier,
            limit_usd: Some(10.0),
            // Signed in for credit, a connection keeps no free models.
            free_models: if paid_only {
                Vec::new()
            } else {
                models(&FREE[..2])
            },
            checked_at: 1_795_300_000,
            paid_only,
            free_only,
        }
    }

    fn free(ids: &[&str]) -> OpenRouterWay {
        OpenRouterWay::Free {
            models: models(ids),
        }
    }

    #[test]
    fn a_key_without_a_sign_in_was_entered_by_hand() {
        assert_eq!(OpenRouterWay::of(None), OpenRouterWay::ByHand);
    }

    #[test]
    fn a_sign_in_for_credit_is_the_credit_way_also_before_topping_up() {
        for free_tier in [true, false] {
            assert_eq!(
                OpenRouterWay::of(Some(&connection(free_tier, true, false))),
                OpenRouterWay::Credit,
                "free tier: {free_tier}"
            );
        }
    }

    #[test]
    fn a_sign_in_for_the_free_models_is_the_free_way_also_with_credit() {
        for free_tier in [true, false] {
            assert_eq!(
                OpenRouterWay::of(Some(&connection(free_tier, false, true))),
                free(&FREE[..2]),
                "free tier: {free_tier}"
            );
        }
    }

    // Stored before the setup asked what the sign-in was for.
    #[test]
    fn a_sign_in_without_an_intent_follows_the_tier() {
        assert_eq!(
            OpenRouterWay::of(Some(&connection(true, false, false))),
            free(&FREE[..2])
        );
        assert_eq!(
            OpenRouterWay::of(Some(&connection(false, false, false))),
            OpenRouterWay::Credit
        );
    }

    // Both marks at once is no state a sign-in leaves; read all the same,
    // it is the one that never reaches a provider that keeps data.
    #[test]
    fn a_connection_marked_for_both_is_the_credit_way() {
        let both = OpenRouterConnection {
            free_only: true,
            ..connection(true, true, false)
        };
        assert_eq!(OpenRouterWay::of(Some(&both)), OpenRouterWay::Credit);
    }

    #[test]
    fn the_free_way_carries_at_most_three_models_in_their_order() {
        let many = OpenRouterConnection {
            free_models: models(&FREE),
            ..connection(true, false, true)
        };
        assert_eq!(OpenRouterWay::of(Some(&many)), free(&FREE[..3]));
        // Without a model to fall back on it is the free way all the same.
        let none = OpenRouterConnection {
            free_models: Vec::new(),
            ..connection(true, false, true)
        };
        assert_eq!(OpenRouterWay::of(Some(&none)), free(&[]));
    }

    #[test]
    fn only_a_request_to_openrouter_has_a_way() {
        let mut settings = get_default_settings();
        assert_eq!(
            OpenRouterWay::for_provider(&settings, "openrouter"),
            Some(OpenRouterWay::ByHand)
        );
        settings.openrouter_connection = Some(connection(false, true, false));
        assert_eq!(
            OpenRouterWay::for_provider(&settings, "openrouter"),
            Some(OpenRouterWay::Credit)
        );
        for other in ["openai", "anthropic", "groq", "custom", ""] {
            assert_eq!(
                OpenRouterWay::for_provider(&settings, other),
                None,
                "{other}"
            );
        }
    }

    #[test]
    fn free_requests_fall_back_through_at_most_three_models() {
        // Whatever a way holds: a job off the wire may name more.
        assert_eq!(
            Value::Object(free(&FREE).request_fields()),
            json!({"models": ["a:free", "b:free", "c:free"]})
        );
    }

    #[test]
    fn free_requests_without_a_list_add_nothing() {
        assert!(free(&[]).request_fields().is_empty());
    }

    #[test]
    fn paid_requests_only_go_to_providers_that_do_not_collect_data() {
        assert_eq!(
            Value::Object(OpenRouterWay::Credit.request_fields()),
            json!({"provider": {"data_collection": "deny"}})
        );
    }

    #[test]
    fn a_key_entered_by_hand_adds_nothing() {
        assert!(OpenRouterWay::ByHand.request_fields().is_empty());
    }

    #[test]
    fn only_the_free_way_may_meet_the_free_models_daily_limit() {
        assert!(free(&FREE[..1]).uses_free_models());
        assert!(free(&[]).uses_free_models());
        assert!(!OpenRouterWay::Credit.uses_free_models());
        assert!(!OpenRouterWay::ByHand.uses_free_models());
    }

    #[test]
    fn a_way_is_named_by_its_kind_on_the_wire() {
        let as_value = |way: &OpenRouterWay| serde_json::to_value(way).expect("it serializes");
        assert_eq!(as_value(&OpenRouterWay::ByHand), json!({"kind": "by_hand"}));
        assert_eq!(as_value(&OpenRouterWay::Credit), json!({"kind": "credit"}));
        assert_eq!(
            as_value(&free(&FREE[..2])),
            json!({"kind": "free", "models": ["a:free", "b:free"]})
        );
        assert_eq!(as_value(&free(&[])), json!({"kind": "free"}));
        for way in [
            OpenRouterWay::ByHand,
            OpenRouterWay::Credit,
            free(&FREE[..2]),
            free(&[]),
        ] {
            let json = serde_json::to_string(&way).expect("it serializes");
            assert_eq!(serde_json::from_str::<OpenRouterWay>(&json).ok(), Some(way));
        }
    }

    // A way of a later build is no way of this one: whoever reads it must
    // not take it for "nothing to add".
    #[test]
    fn a_kind_a_reader_does_not_know_is_no_way() {
        assert!(serde_json::from_str::<OpenRouterWay>(r#"{"kind":"zero_retention"}"#).is_err());
        assert!(serde_json::from_str::<OpenRouterWay>("{}").is_err());
        assert!(serde_json::from_str::<OpenRouterWay>(r#""credit""#).is_err());
    }
}
