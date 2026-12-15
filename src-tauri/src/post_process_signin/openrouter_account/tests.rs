use super::*;
use crate::post_process_signin::sign_ins::SignIns;
use crate::post_process_signin::test_support::*;
use danywhere_core::events::SignInProvider;
use danywhere_core::post_process_setup::{post_process_ready, with_defaults, Readiness};
use danywhere_core::settings::PostProcessMode;
use serde_json::json;

fn signed_in_openrouter(free_tier: bool) -> OpenRouterSignedIn {
    signed_in_openrouter_for(None, free_tier)
}

fn signed_in_openrouter_for(intent: Option<SignInIntent>, free_tier: bool) -> OpenRouterSignedIn {
    let free_models = vec![
        "nvidia/nemotron-3.5-super-vl:free".to_string(),
        "inclusionai/ling-3.2-flash:free".to_string(),
    ];
    OpenRouterSignedIn {
        key: NEW_KEY.to_string(),
        state: OpenRouterState {
            info: KeyInfo {
                free_tier,
                limit_usd: Some(10.0),
                usage_usd: 0.0,
                label: None,
                limit_remaining_usd: Some(10.0),
                free_requests_remaining: Some(50),
            },
            model: openrouter_model(intent, free_tier, &free_models),
            free_models,
            intent,
        },
    }
}

fn defaults_key(settings: &AppSettings, id: &str) -> Option<String> {
    with_defaults(settings)
        .post_process_api_keys
        .get(id)
        .cloned()
}

#[test]
fn an_openrouter_sign_in_puts_key_model_and_connection_into_the_settings() {
    let mut settings = new_install();
    let signed_in = signed_in_openrouter(true);
    apply_openrouter_sign_in(&mut settings, &signed_in, 1_795_300_000).expect("applies");
    let layer = with_defaults(&settings);
    assert_eq!(layer.post_process_provider_id, "openrouter");
    assert_eq!(
        defaults_key(&settings, "openrouter").as_deref(),
        Some(NEW_KEY)
    );
    assert_eq!(
        defaults_entry(&settings, "models", "openrouter").as_deref(),
        Some("nvidia/nemotron-3.5-super-vl:free")
    );
    assert_eq!(
        settings.openrouter_connection,
        Some(OpenRouterConnection {
            free_tier: true,
            limit_usd: Some(10.0),
            free_models: signed_in.state.free_models.clone(),
            checked_at: 1_795_300_000,
            paid_only: false,
            free_only: false,
        })
    );
    assert_eq!(post_process_ready(&layer), Readiness::Ready);
    assert_eq!(layer.post_process_mode, PostProcessMode::WithInstructionKey);
}

#[test]
fn after_topping_up_the_model_follows_the_tier_unless_chosen_by_hand() {
    let mut settings = new_install();
    apply_openrouter_sign_in(&mut settings, &signed_in_openrouter(true), 1).unwrap();
    let paid = signed_in_openrouter(false).state;
    let connection = apply_openrouter_refresh(&mut settings, &paid, 2).expect("refreshes");
    assert!(!connection.free_tier);
    assert_eq!(connection.checked_at, 2);
    assert_eq!(settings.openrouter_connection, Some(connection));
    assert_eq!(
        defaults_entry(&settings, "models", "openrouter").as_deref(),
        Some(openrouter::PAID_MODEL)
    );
    // A model chosen by hand stays.
    profile_layers::set_entry(
        &mut settings,
        &Scope::Defaults,
        "post_process_models",
        "openrouter",
        serde_json::json!("mistralai/some-model"),
    )
    .unwrap();
    apply_openrouter_refresh(&mut settings, &signed_in_openrouter(true).state, 3).unwrap();
    assert_eq!(
        defaults_entry(&settings, "models", "openrouter").as_deref(),
        Some("mistralai/some-model")
    );
}

#[test]
fn an_ended_openrouter_sign_in_forgets_key_and_connection() {
    let mut settings = new_install();
    apply_openrouter_sign_in(&mut settings, &signed_in_openrouter(true), 1).unwrap();
    end_openrouter_sign_in(&mut settings).expect("ends");
    assert_eq!(defaults_key(&settings, "openrouter").as_deref(), Some(""));
    assert_eq!(settings.openrouter_connection, None);
    assert_eq!(
        post_process_ready(&with_defaults(&settings)),
        Readiness::Key
    );
}

#[test]
fn an_openrouter_request_gets_the_fields_of_its_connection() {
    let mut settings = new_install();
    assert!(openrouter_request_fields(&settings, "openrouter").is_empty());
    apply_openrouter_sign_in(&mut settings, &signed_in_openrouter(true), 1).unwrap();
    let free = openrouter_request_fields(&settings, "openrouter");
    assert_eq!(
        Value::Object(free),
        serde_json::json!({"models": [
            "nvidia/nemotron-3.5-super-vl:free", "inclusionai/ling-3.2-flash:free"
        ]})
    );
    assert!(openrouter_request_fields(&settings, "groq").is_empty());
    apply_openrouter_refresh(&mut settings, &signed_in_openrouter(false).state, 2).unwrap();
    let paid = openrouter_request_fields(&settings, "openrouter");
    assert_eq!(
        Value::Object(paid),
        serde_json::json!({"provider": {"data_collection": "deny"}})
    );
}

// --- what the sign-in was for (review of 2026-11-27, H1 and M1) ----------

/// Signs in to OpenRouter for `intent` on an account on the free tier or
/// with credit; returns what the host stored.
async fn sign_in_for(intent: SignInIntent, free_tier: bool) -> OpenRouterSignedIn {
    let (base, _seen) = serve(openrouter_handler(free_tier, "200 OK")).await;
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let auth_url = sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            Some(intent),
            host.clone(),
            endpoints(&base, &base),
            WAIT,
        )
        .unwrap();
    play_browser(&auth_url, "callback_url", &[("code", "c")])
        .await
        .unwrap();
    let event = next_event(&mut events).await;
    assert!(event.ok, "{event:?}");
    let stored = host.openrouter.lock().unwrap().take();
    stored.expect("stored")
}

/// The free models the stored model list gives.
fn listed_free_models() -> Vec<String> {
    openrouter::choose_free_models(
        &serde_json::from_str(STORED_MODELS).unwrap(),
        true,
        openrouter::MAX_FALLBACK_MODELS,
    )
}

#[tokio::test]
async fn the_credit_way_on_the_free_tier_never_sends_a_free_model() {
    let signed_in = sign_in_for(SignInIntent::Credit, true).await;
    assert_eq!(signed_in.state.model, openrouter::PAID_MODEL);
    let mut settings = new_install();
    apply_openrouter_sign_in(&mut settings, &signed_in, 1).unwrap();
    let connection = settings.openrouter_connection.clone().expect("connected");
    assert!(connection.paid_only);
    assert!(!connection.free_only);
    assert!(connection.free_tier, "not topped up yet");
    assert_eq!(
        Value::Object(openrouter_request_fields(&settings, "openrouter")),
        json!({"provider": {"data_collection": "deny"}})
    );
    // The dictation's request: the app's tests (`app_ports::sign_in`).
}

#[tokio::test]
async fn the_free_way_on_an_account_with_credit_keeps_the_free_models() {
    let signed_in = sign_in_for(SignInIntent::Free, false).await;
    let free = listed_free_models();
    assert_eq!(signed_in.state.model, free[0]);
    let mut settings = new_install();
    apply_openrouter_sign_in(&mut settings, &signed_in, 1).unwrap();
    let connection = settings.openrouter_connection.clone().expect("connected");
    assert!(connection.free_only);
    assert!(!connection.paid_only);
    assert_eq!(
        Value::Object(openrouter_request_fields(&settings, "openrouter")),
        json!({ "models": free })
    );
    // The dictation's request: the app's tests (`app_ports::sign_in`).
}

#[test]
fn asking_openrouter_again_keeps_what_the_sign_in_was_for() {
    // The credit way stays paid-only, whatever the tier says.
    let mut settings = new_install();
    let credit = signed_in_openrouter_for(Some(SignInIntent::Credit), true);
    apply_openrouter_sign_in(&mut settings, &credit, 1).unwrap();
    let free_again = signed_in_openrouter(true).state;
    let connection = apply_openrouter_refresh(&mut settings, &free_again, 2).unwrap();
    assert!(connection.paid_only);
    assert_eq!(
        defaults_entry(&settings, "models", "openrouter").as_deref(),
        Some(openrouter::PAID_MODEL)
    );
    // The free way keeps its free model after topping up.
    let mut settings = new_install();
    let gratis = signed_in_openrouter_for(Some(SignInIntent::Free), true);
    apply_openrouter_sign_in(&mut settings, &gratis, 1).unwrap();
    let paid = signed_in_openrouter(false).state;
    let connection = apply_openrouter_refresh(&mut settings, &paid, 2).unwrap();
    assert!(connection.free_only);
    assert_eq!(
        defaults_entry(&settings, "models", "openrouter").as_deref(),
        Some("nvidia/nemotron-3.5-super-vl:free")
    );
}

// --- ERNIE 5.5 Flash is no longer asked (the user, 2026-12-07) -------------
//
// OpenRouter stopped offering it for free: a request for it alone is
// answered 404 "This model is unavailable for free", and with it first
// in the list every request waits for the next model. Sidecar note
// `qa/2026-12-07_1915_auftrag-ernie-aus-der-gratis-liste.md`.

const ERNIE: &str = "baidu/ernie-5.5-flash-preview:free";

/// When the sign-in before ERNIE left asked OpenRouter.
const SIGNED_IN_AT: i64 = 1_795_300_000;

/// An installation that signed in to OpenRouter for `intent` while
/// ERNIE 5.5 Flash was the first free model (0.6.0 to 0.9.4): ERNIE
/// chosen on the free way, and ERNIE, Particle and Nemotron to try.
fn signed_in_before_ernie_left(intent: Option<SignInIntent>, free_tier: bool) -> AppSettings {
    let free_models: Vec<String> = [ERNIE, PARTICLE, NEMOTRON]
        .iter()
        .map(|model| model.to_string())
        .collect();
    let signed_in = OpenRouterSignedIn {
        key: NEW_KEY.to_string(),
        state: OpenRouterState {
            info: KeyInfo {
                free_tier,
                limit_usd: Some(10.0),
                usage_usd: 0.0,
                label: None,
                limit_remaining_usd: Some(10.0),
                free_requests_remaining: Some(50),
            },
            model: openrouter_model(intent, free_tier, &free_models),
            free_models,
            intent,
        },
    };
    let mut settings = new_install();
    apply_openrouter_sign_in(&mut settings, &signed_in, SIGNED_IN_AT).unwrap();
    settings
}

fn as_stored(settings: &AppSettings) -> Value {
    serde_json::to_value(settings).unwrap()
}

#[test]
fn a_connection_stored_with_ernie_loses_it_and_the_next_free_model_is_asked() {
    // Signed in before the setup asked what for, and for the free models.
    for intent in [None, Some(SignInIntent::Free)] {
        let mut settings = signed_in_before_ernie_left(intent, true);
        assert_eq!(
            defaults_entry(&settings, "models", "openrouter").as_deref(),
            Some(ERNIE),
            "the stored state this is about ({intent:?})"
        );
        let before = settings.openrouter_connection.clone().expect("connected");

        assert_eq!(
            drop_retired_free_models(&mut settings),
            Ok(true),
            "{intent:?}"
        );

        let connection = settings.openrouter_connection.clone().expect("connected");
        assert_eq!(connection.free_models, vec![PARTICLE, NEMOTRON]);
        // Nobody was asked: the rest of the connection is as it was.
        assert_eq!(
            connection,
            OpenRouterConnection {
                free_models: connection.free_models.clone(),
                ..before
            }
        );
        assert_eq!(connection.checked_at, SIGNED_IN_AT);
        // The defaults, the values in use and the profile that follows.
        assert_eq!(
            defaults_entry(&settings, "models", "openrouter").as_deref(),
            Some(PARTICLE)
        );
        assert_eq!(
            settings
                .post_process_models
                .get("openrouter")
                .map(String::as_str),
            Some(PARTICLE)
        );
        assert_eq!(
            settings.profiles[0]
                .values
                .post_process_models
                .get("openrouter")
                .map(String::as_str),
            Some(PARTICLE)
        );
        assert_eq!(
            Value::Object(openrouter_request_fields(&settings, "openrouter")),
            json!({"models": [PARTICLE, NEMOTRON]})
        );
        assert!(
            !as_stored(&settings).to_string().contains("ernie-5.5"),
            "ERNIE is still stored ({intent:?})"
        );
        assert_eq!(
            post_process_ready(&with_defaults(&settings)),
            Readiness::Ready
        );
        // Once is enough.
        let cleaned = as_stored(&settings);
        assert_eq!(drop_retired_free_models(&mut settings), Ok(false));
        assert_eq!(as_stored(&settings), cleaned);
    }
}

#[test]
fn a_model_chosen_by_hand_stays_when_ernie_leaves_the_connection() {
    let mut settings = signed_in_before_ernie_left(Some(SignInIntent::Free), true);
    profile_layers::set_entry(
        &mut settings,
        &Scope::Defaults,
        "post_process_models",
        "openrouter",
        serde_json::json!("mistralai/some-model"),
    )
    .unwrap();
    assert_eq!(drop_retired_free_models(&mut settings), Ok(true));
    assert_eq!(
        defaults_entry(&settings, "models", "openrouter").as_deref(),
        Some("mistralai/some-model")
    );
    let connection = settings.openrouter_connection.clone().expect("connected");
    assert_eq!(connection.free_models, vec![PARTICLE, NEMOTRON]);
}

// Signed in before the setup asked what for, topped up since: the paid
// model is asked, and the free models only wait in the connection.
#[test]
fn after_topping_up_only_the_connection_loses_ernie() {
    let mut settings = signed_in_before_ernie_left(None, false);
    assert_eq!(
        defaults_entry(&settings, "models", "openrouter").as_deref(),
        Some(openrouter::PAID_MODEL)
    );
    assert_eq!(drop_retired_free_models(&mut settings), Ok(true));
    assert_eq!(
        defaults_entry(&settings, "models", "openrouter").as_deref(),
        Some(openrouter::PAID_MODEL)
    );
    let connection = settings.openrouter_connection.clone().expect("connected");
    assert_eq!(connection.free_models, vec![PARTICLE, NEMOTRON]);
    assert!(!connection.free_tier);
    assert_eq!(
        Value::Object(openrouter_request_fields(&settings, "openrouter")),
        json!({"provider": {"data_collection": "deny"}})
    );
}

#[test]
fn settings_without_ernie_in_a_connection_stay_as_they_are() {
    let untouched = [
        // Never signed in.
        new_install(),
        // Signed in for credit: no free model is stored.
        signed_in_before_ernie_left(Some(SignInIntent::Credit), true),
        // Signed in when other free models were found.
        {
            let mut settings = new_install();
            apply_openrouter_sign_in(&mut settings, &signed_in_openrouter(true), 1).unwrap();
            settings
        },
        // A key pasted in by hand, with ERNIE typed in as the model: no
        // connection, so nothing says which model to ask instead.
        {
            let mut settings = new_install();
            danywhere_core::post_process_setup::apply_setup_choice(
                &mut settings,
                &SetupChoice {
                    provider_id: OPENROUTER_PROVIDER_ID.to_string(),
                    model: Some(ERNIE.to_string()),
                    api_key: Some(NEW_KEY.to_string()),
                    effort: None,
                },
            )
            .unwrap();
            settings
        },
    ];
    for mut settings in untouched {
        let before = as_stored(&settings);
        assert_eq!(drop_retired_free_models(&mut settings), Ok(false));
        assert_eq!(as_stored(&settings), before);
    }
}

// The fake OpenRouter's model list (2026-11-26) still has ERNIE 5.5
// Flash as a free model that takes a schema.
#[tokio::test]
async fn a_new_sign_in_for_the_free_models_never_gets_ernie() {
    let signed_in = sign_in_for(SignInIntent::Free, true).await;
    assert_eq!(signed_in.state.model, PARTICLE);
    assert_eq!(signed_in.state.free_models[..2], [PARTICLE, NEMOTRON]);
    assert!(
        !signed_in.state.free_models.iter().any(|id| id == ERNIE),
        "{:?}",
        signed_in.state.free_models
    );
    let mut settings = new_install();
    apply_openrouter_sign_in(&mut settings, &signed_in, 1).unwrap();
    assert_eq!(
        defaults_entry(&settings, "models", "openrouter").as_deref(),
        Some(PARTICLE)
    );
    // Nothing for the start to take out.
    assert_eq!(drop_retired_free_models(&mut settings), Ok(false));
}
