//! DanyWhere: from a sign-in's code to what is stored. The code is
//! exchanged as soon as the callback brought it (OpenRouter's codes last ten
//! minutes); OpenRouter's key is asked what it reaches and which model to
//! ask, ChatGPT's session is checked, and the host stores the result
//! ([`super::sign_ins::SignInHost`]). A failure is a code for the event and
//! an error for the log.

use super::chatgpt::{self, ChatGptError, ChatGptFlow};
use super::openrouter::{self, KeyInfo};
use super::sign_ins::{failed, forget_dead_client, Endpoints, Flow, SignInHost, SignInIntent};
use super::token_client::token_client;
use super::SignInCode;
use danywhere_core::events::{SignInFailure, SignInFinished, SignInProvider};
use danywhere_core::log_without_words::error_without_words;
use danywhere_core::post_process_failure::FailureReason;

/// What OpenRouter says about a key, and the models to ask with it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OpenRouterState {
    pub(crate) info: KeyInfo,
    /// The free models to try, in order (at most
    /// [`openrouter::MAX_FALLBACK_MODELS`]).
    pub(crate) free_models: Vec<String>,
    /// The model to ask ([`openrouter_model`]).
    pub(crate) model: String,
    /// What the sign-in was for; `None` for a connection from before the
    /// setup asked.
    pub(crate) intent: Option<SignInIntent>,
}

/// A finished OpenRouter sign-in: the new key and what it reaches. Its
/// `Debug` hides the key.
pub(crate) struct OpenRouterSignedIn {
    pub(crate) key: String,
    pub(crate) state: OpenRouterState,
}

impl std::fmt::Debug for OpenRouterSignedIn {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OpenRouterSignedIn")
            .field("key", &"<hidden>")
            .field("state", &self.state)
            .finish()
    }
}

/// A failed exchange or store: the code for the event and the error for the
/// log.
#[derive(Debug)]
struct Failed {
    code: SignInFailure,
    error: String,
}

impl Failed {
    /// A failure known by its code.
    fn code(code: SignInFailure) -> Self {
        Failed {
            code,
            error: format!("{code:?}"),
        }
    }
}

/// Classifies a sign-in's error string (in `llm_client`'s forms, or a
/// local failure of starting or storing) into the code sent to the
/// frontend: an error answer is `Refused`, no connection or no answer in
/// time is `Unreachable`, the rest `Failed`.
pub(super) fn failure_code(error: &str) -> SignInFailure {
    if danywhere_core::post_process_failure::error_status(error).is_some() {
        SignInFailure::Refused
    } else {
        match danywhere_core::post_process_failure::classify_llm_error(error, true) {
            FailureReason::Unreachable | FailureReason::Timeout => SignInFailure::Unreachable,
            _ => SignInFailure::Failed,
        }
    }
}

impl From<String> for Failed {
    /// An error of a request (in `llm_client`'s forms) or of storing: an
    /// error answer is `Refused`, no connection or no answer in time is
    /// `Unreachable`, the rest `Failed`.
    fn from(error: String) -> Self {
        let code = failure_code(&error);
        Failed { code, error }
    }
}

/// Exchanges the code and stores what it gives, while `still_current` says
/// the try is still the one in progress: it is asked before the exchange
/// and again before storing. `None` when a newer try replaced it by then:
/// nothing is stored, and the newer try reports for itself.
pub(super) async fn complete(
    flow: Flow,
    code: SignInCode,
    host: &dyn SignInHost,
    endpoints: &Endpoints,
    still_current: &dyn Fn() -> bool,
) -> Option<SignInFinished> {
    if !still_current() {
        return None;
    }
    let (provider, outcome) = match flow {
        Flow::OpenRouter(_, intent) => (
            SignInProvider::Openrouter,
            complete_openrouter(&code, intent, host, endpoints, still_current)
                .await
                .map(|done| done.map(Some)),
        ),
        Flow::ChatGpt(flow) => (
            SignInProvider::Chatgpt,
            complete_chatgpt(&flow, &code, host, endpoints, still_current)
                .await
                .map(|done| done.map(|()| None)),
        ),
    };
    Some(match outcome {
        Ok(None) => return None,
        Ok(Some(free_tier)) => {
            log::info!("The {provider:?} sign-in is done");
            SignInFinished {
                provider,
                ok: true,
                error: None,
                free_tier,
            }
        }
        Err(failure) => {
            log::warn!(
                "The {provider:?} sign-in failed ({:?}): {}",
                failure.code,
                error_without_words(&failure.error)
            );
            failed(provider, failure.code)
        }
    })
}

/// OpenRouter: the key for the code, what it reaches for `intent`; returns
/// whether the account is on the free tier (`None`: replaced, nothing
/// stored). Without a model to ask (no usable free model) nothing is
/// stored.
async fn complete_openrouter(
    code: &SignInCode,
    intent: Option<SignInIntent>,
    host: &dyn SignInHost,
    endpoints: &Endpoints,
    still_current: &dyn Fn() -> bool,
) -> Result<Option<bool>, Failed> {
    let client = token_client()?;
    let key = openrouter::exchange_code(&client, &endpoints.openrouter_base, code).await?;
    let state = openrouter_state(&client, &endpoints.openrouter_base, &key, intent).await?;
    if state.model.is_empty() {
        return Err(Failed::code(SignInFailure::NoFreeModel));
    }
    let free_tier = state.info.free_tier;
    if !still_current() {
        return Ok(None);
    }
    host.store_openrouter(OpenRouterSignedIn { key, state })?;
    Ok(Some(free_tier))
}

/// ChatGPT: saves a newly issued client id first (a first registration, or
/// a new one for a saved client OpenAI no longer knows), then the session
/// for the code (`None`: replaced, nothing stored). A client the exchange
/// refuses as unknown is forgotten.
async fn complete_chatgpt(
    flow: &ChatGptFlow,
    code: &SignInCode,
    host: &dyn SignInHost,
    endpoints: &Endpoints,
    still_current: &dyn Fn() -> bool,
) -> Result<Option<()>, Failed> {
    let usable = |id: &&str| !id.is_empty() && *id != chatgpt::DYNAMIC_CLIENT;
    let saved = flow.client_id.as_deref().filter(usable);
    if let Some(issued) = code.client_id.as_deref().filter(usable) {
        if saved != Some(issued) {
            if let Err(error) = host.save_chatgpt_client_id(issued) {
                log::error!("Cannot save ChatGPT's issued client id: {error}");
            }
        }
    }
    let client = token_client()?;
    let session = chatgpt::exchange_code(&client, &endpoints.chatgpt_token_url, flow, code)
        .await
        .map_err(|error| {
            if chatgpt::names_dead_client(&error) {
                forget_dead_client(host);
            }
            match error {
                ChatGptError::NotEligible => Failed::code(SignInFailure::NotEligible),
                ChatGptError::Http(text) => Failed::from(text),
                other => Failed {
                    code: SignInFailure::Failed,
                    error: other.to_string(),
                },
            }
        })?;
    if !still_current() {
        return Ok(None);
    }
    host.store_chatgpt(session)?;
    Ok(Some(()))
}

/// The model to ask OpenRouter (review of 2026-11-27, H1 and M1): for
/// credit always [`openrouter::PAID_MODEL`], for the free models always the
/// first free one (empty without one), and without an intent (a connection
/// from before the setup asked) the first free one on the free tier, else
/// the paid one.
pub(crate) fn openrouter_model(
    intent: Option<SignInIntent>,
    free_tier: bool,
    free_models: &[String],
) -> String {
    let free = match intent {
        Some(SignInIntent::Credit) => false,
        Some(SignInIntent::Free) => true,
        None => free_tier,
    };
    if free {
        free_models.first().cloned().unwrap_or_default()
    } else {
        openrouter::PAID_MODEL.to_string()
    }
}

/// What OpenRouter says about `key` and the free models to try for
/// `intent`: from the model list, or OpenRouter's preferred free models
/// when the list can't be read; none for credit, which never asks one.
pub(super) async fn openrouter_state(
    client: &reqwest::Client,
    base: &str,
    key: &str,
    intent: Option<SignInIntent>,
) -> Result<OpenRouterState, String> {
    let info = openrouter::key_info(client, base, key).await?;
    if intent == Some(SignInIntent::Credit) {
        return Ok(OpenRouterState {
            model: openrouter_model(intent, info.free_tier, &[]),
            info,
            free_models: Vec::new(),
            intent,
        });
    }
    let free_models = match openrouter::list_models(client, base).await {
        Ok(models) => {
            openrouter::choose_free_models(&models, true, openrouter::MAX_FALLBACK_MODELS)
        }
        Err(error) => {
            log::warn!(
                "OpenRouter's model list is unavailable ({}); trying the preferred free models",
                danywhere_core::log_without_words::error_without_words(&error)
            );
            openrouter::free_models_without_the_list()
        }
    };
    let model = openrouter_model(intent, info.free_tier, &free_models);
    Ok(OpenRouterState {
        info,
        free_models,
        model,
        intent,
    })
}

#[cfg(test)]
mod tests;
