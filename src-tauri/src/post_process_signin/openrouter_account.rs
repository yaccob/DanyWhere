//! DanyWhere: the OpenRouter connection in the settings: what a sign-in
//! stores, what asking OpenRouter again changes, the free models that are no
//! longer asked, signing out, and the fields a request gets from the
//! connection.

use super::completion::{openrouter_model, OpenRouterSignedIn, OpenRouterState};
use super::openrouter::{self, KeyInfo};
use super::sign_ins::SignInIntent;
use danywhere_core::openrouter_way::OpenRouterWay;
use danywhere_core::post_process_setup::{
    OpenRouterConnection, SetupChoice, OPENROUTER_PROVIDER_ID,
};
use danywhere_core::profile_layers;
use danywhere_core::profile_layers::Scope;
use danywhere_core::settings::AppSettings;
use serde_json::{Map, Value};

/// What `connection`'s sign-in was for; `None` for one stored before the
/// setup asked.
pub(super) fn connection_intent(connection: &OpenRouterConnection) -> Option<SignInIntent> {
    if connection.paid_only {
        Some(SignInIntent::Credit)
    } else if connection.free_only {
        Some(SignInIntent::Free)
    } else {
        None
    }
}

/// The connection for `state` at `now`, for `intent`: with credit no free
/// models to fall back on.
fn connection_of(
    state: &OpenRouterState,
    intent: Option<SignInIntent>,
    now: i64,
) -> OpenRouterConnection {
    let paid_only = intent == Some(SignInIntent::Credit);
    OpenRouterConnection {
        free_tier: state.info.free_tier,
        limit_usd: state.info.limit_usd,
        free_models: if paid_only {
            Vec::new()
        } else {
            state.free_models.clone()
        },
        checked_at: now,
        paid_only,
        free_only: intent == Some(SignInIntent::Free),
    }
}

/// After an OpenRouter sign-in at `now` (Unix seconds): the key, the model
/// and OpenRouter in the defaults, what the key reaches in
/// `openrouter_connection`, usable at once.
pub(crate) fn apply_openrouter_sign_in(
    settings: &mut AppSettings,
    signed_in: &OpenRouterSignedIn,
    now: i64,
) -> Result<(), String> {
    let mut next = settings.clone();
    next.openrouter_connection = Some(connection_of(&signed_in.state, signed_in.state.intent, now));
    danywhere_core::post_process_setup::apply_setup_choice(
        &mut next,
        &SetupChoice {
            provider_id: OPENROUTER_PROVIDER_ID.to_string(),
            model: Some(signed_in.state.model.clone()).filter(|model| !model.is_empty()),
            api_key: Some(signed_in.key.clone()),
            effort: None,
        },
    )?;
    *settings = next;
    Ok(())
}

/// After OpenRouter was asked again at `now`: the connection anew, for what
/// its sign-in was for, and the defaults' OpenRouter model follows
/// [`openrouter_model`] (without an intent the tier: the first free model,
/// or the paid one after topping up) unless the user chose another one.
pub(super) fn apply_openrouter_refresh(
    settings: &mut AppSettings,
    state: &OpenRouterState,
    now: i64,
) -> Result<OpenRouterConnection, String> {
    let mut next = settings.clone();
    // What the sign-in was for stays, whatever `state` was asked for.
    let intent = next
        .openrouter_connection
        .as_ref()
        .and_then(connection_intent);
    let connection = connection_of(state, intent, now);
    let model = openrouter_model(intent, state.info.free_tier, &connection.free_models);
    let before = next.openrouter_connection.replace(connection.clone());
    let current = danywhere_core::post_process_setup::with_defaults(&next)
        .post_process_models
        .get(OPENROUTER_PROVIDER_ID)
        .map(|model| model.trim().to_string())
        .unwrap_or_default();
    // Ours: none yet, the paid one, or one of the free ones the sign-in chose.
    let ours = current.is_empty()
        || current == openrouter::PAID_MODEL
        || before.is_some_and(|before| before.free_models.contains(&current))
        || state.free_models.contains(&current);
    if ours && !model.is_empty() && current != model {
        profile_layers::set_entry(
            &mut next,
            &Scope::Defaults,
            "post_process_models",
            OPENROUTER_PROVIDER_ID,
            Value::String(model),
        )?;
    }
    *settings = next;
    Ok(connection)
}

/// Takes the free models DanyWhere no longer asks
/// ([`openrouter::RETIRED_FREE_MODELS`]) out of the connection a sign-in
/// stored before: its models to try lose them, and the defaults' OpenRouter
/// model follows as after asking OpenRouter again
/// ([`apply_openrouter_refresh`]: the first free model that is left, unless
/// the user chose another one). It asks no one, and `checked_at` stays.
/// Returns whether the connection held one.
pub(crate) fn drop_retired_free_models(settings: &mut AppSettings) -> Result<bool, String> {
    let Some(connection) = settings.openrouter_connection.clone() else {
        return Ok(false);
    };
    let free_models: Vec<String> = connection
        .free_models
        .iter()
        .filter(|model| !openrouter::RETIRED_FREE_MODELS.contains(&model.as_str()))
        .cloned()
        .collect();
    if free_models.len() == connection.free_models.len() {
        return Ok(false);
    }
    let intent = connection_intent(&connection);
    let state = OpenRouterState {
        info: KeyInfo {
            free_tier: connection.free_tier,
            limit_usd: connection.limit_usd,
            usage_usd: 0.0,
            label: None,
            limit_remaining_usd: None,
            free_requests_remaining: None,
        },
        model: openrouter_model(intent, connection.free_tier, &free_models),
        free_models,
        intent,
    };
    apply_openrouter_refresh(settings, &state, connection.checked_at)?;
    Ok(true)
}

/// Forgets OpenRouter's sign-in: the defaults' key and the connection.
pub(super) fn end_openrouter_sign_in(settings: &mut AppSettings) -> Result<(), String> {
    let mut next = settings.clone();
    next.openrouter_connection = None;
    profile_layers::set_entry(
        &mut next,
        &Scope::Defaults,
        "post_process_api_keys",
        OPENROUTER_PROVIDER_ID,
        Value::String(String::new()),
    )?;
    *settings = next;
    Ok(())
}

/// The fields an OpenRouter request gets from the sign-in's connection: the
/// free models to fall back on, or the data policy with credit. Signed in
/// for credit, never the free models and always the policy, also before
/// topping up; signed in for the free models, always them, also with
/// credit. Nothing for another provider or a key pasted in by hand.
///
/// The way and its fields are the core's (`OpenRouterWay`), so that a
/// DanyWhere server that hands a dictation on to OpenRouter builds the same
/// fields from the way that came with the job.
pub(crate) fn openrouter_request_fields(
    settings: &AppSettings,
    provider_id: &str,
) -> Map<String, Value> {
    OpenRouterWay::for_provider(settings, provider_id)
        .map(|way| way.request_fields())
        .unwrap_or_default()
}

pub(super) fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests;
