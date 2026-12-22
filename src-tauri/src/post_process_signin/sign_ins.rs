//! DanyWhere: the browser sign-in as the app runs it (sidecar note
//! `2026-11-26_2250_nachbearbeitung-einstieg-umsetzung`, sections 2, 4.1, 4.2
//! and 4.5): one sign-in at a time, waiting for the provider's callback in a
//! thread of its own for at most [`SIGN_IN_TIMEOUT`], then exchanging the
//! code at once (OpenRouter's codes last ten minutes) and storing what it
//! gives (`completion`).
//!
//! [`SignIns`] holds the sign-in in progress. What it needs of the app, the
//! browser, the settings and the event, comes through [`SignInHost`], so a
//! whole sign-in runs in tests against fake servers, with the test playing
//! the browser.

use super::chatgpt::{self, ChatGptFlow, ChatGptSession};
use super::completion::{complete, failure_code, OpenRouterSignedIn};
use super::loopback::{self, KeptPorts, OldTabTexts, PendingSignIn, SignInError, TryEnded};
use super::openrouter::{self, OpenRouterFlow};
use super::SignInFlow;
use danywhere_core::events::{SignInFailure, SignInFinished, SignInProvider};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How long a sign-in waits for the callback (the newcomer in the trial of
/// 2026-11-26 needed 17 minutes).
pub(super) const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// What the user signs in to OpenRouter for, from the setup's answers
/// (review of 2026-11-27, H1 and M1); no effect on ChatGPT.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "lowercase")]
pub(crate) enum SignInIntent {
    /// "Also to free services": the free models, also on an account with
    /// credit; never the paid model by itself.
    Free,
    /// "Only to a service that doesn't keep them" and "top up once": never
    /// a free model, always the paid one with `data_collection: "deny"`,
    /// also before topping up (OpenRouter then answers 402, `no-credit`).
    Credit,
}

/// The short texts the browser shows after the callback, and on a tab of a
/// try that is over (`loopback::KeptPorts`), in the app's language.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub(crate) struct CallbackPage {
    pub(crate) success: String,
    pub(crate) failure: String,
    /// A tab of a try a newer one replaced.
    pub(crate) replaced: String,
    /// A tab of a try that signed the person in: that it is done.
    pub(crate) signed_in: String,
    /// A tab of a try that was cancelled, ran out of time or failed.
    pub(crate) ended: String,
    /// The app's language (`de`, `zh-TW`).
    pub(crate) language: String,
    /// Whether it is written right to left.
    pub(crate) rtl: bool,
}

impl CallbackPage {
    /// The page for the browser's callback.
    pub(crate) fn callback(&self) -> loopback::CallbackPage {
        loopback::CallbackPage {
            success: self.success.clone(),
            failure: self.failure.clone(),
        }
    }

    /// The texts for a tab of a try that is over.
    pub(crate) fn old_tabs(&self) -> OldTabTexts {
        OldTabTexts {
            replaced: self.replaced.clone(),
            signed_in: self.signed_in.clone(),
            ended: self.ended.clone(),
            language: self.language.clone(),
            rtl: self.rtl,
        }
    }
}

/// A started sign-in: the page the browser was sent to.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub(crate) struct SignInStarted {
    pub(super) auth_url: String,
}

/// Where the sign-in's requests go: the real services in the app, fake ones
/// in tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Endpoints {
    /// OpenRouter's site ([`openrouter::DEFAULT_BASE`]): the code exchange,
    /// the key info and the model list.
    pub(super) openrouter_base: String,
    /// ChatGPT's token endpoint ([`chatgpt::TOKEN`]).
    pub(super) chatgpt_token_url: String,
}

impl Endpoints {
    /// The real services.
    pub(super) fn real() -> Self {
        Endpoints {
            openrouter_base: openrouter::DEFAULT_BASE.to_string(),
            chatgpt_token_url: chatgpt::TOKEN.to_string(),
        }
    }
}

/// What a sign-in needs of the app.
pub(super) trait SignInHost: Send + Sync + 'static {
    /// Opens `url` in the browser.
    fn open_url(&self, url: &str) -> Result<(), String>;
    /// ChatGPT: the client id issued at an earlier registration, if any,
    /// and this installation's host id, made and saved on first use.
    fn chatgpt_identity(&self) -> Result<(Option<String>, String), String>;
    /// ChatGPT: saves the client id a first registration was issued, before
    /// the code is exchanged (the registration stands even if the exchange
    /// fails).
    fn save_chatgpt_client_id(&self, client_id: &str) -> Result<(), String>;
    /// ChatGPT: forgets the saved client id once OpenAI no longer knows it
    /// (`invalid_client`), so the next sign-in registers anew.
    fn forget_chatgpt_client_id(&self) -> Result<(), String>;
    /// ChatGPT: stores the session and sets the plan up for post-processing.
    fn store_chatgpt(&self, session: ChatGptSession) -> Result<(), String>;
    /// OpenRouter: stores the key and what it reaches and sets OpenRouter up
    /// for post-processing.
    fn store_openrouter(&self, signed_in: OpenRouterSignedIn) -> Result<(), String>;
    /// Tells the frontend how the sign-in ended.
    fn finished(&self, event: SignInFinished);
    /// Brings DanyWhere's window to the front, so the user sees the result
    /// without looking for the app (sidecar qa
    /// 2026-11-29_2005_auftrag-openrouter-registrierung, D).
    fn bring_to_front(&self);
}

/// The sign-in in progress, at most one, kept in Tauri's state.
#[derive(Default, Clone)]
pub(crate) struct SignIns {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    current: Mutex<Option<Attempt>>,
    next_id: AtomicU64,
    /// The ports of tries that are over, still answering their tabs.
    kept: KeptPorts,
}

struct Attempt {
    id: u64,
    provider: SignInProvider,
    auth_url: String,
    cancel: Arc<AtomicBool>,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Option<Attempt>> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_current(&self, id: u64) -> bool {
        self.lock().as_ref().is_some_and(|attempt| attempt.id == id)
    }

    /// Ends attempt `id` if it is still the current one; returns whether it
    /// was.
    fn finish(&self, id: u64) -> bool {
        let mut current = self.lock();
        if current.as_ref().is_some_and(|attempt| attempt.id == id) {
            *current = None;
            true
        } else {
            false
        }
    }
}

/// The provider's side of one attempt, kept for the exchange; OpenRouter's
/// with what the sign-in is for.
pub(super) enum Flow {
    OpenRouter(OpenRouterFlow, Option<SignInIntent>),
    ChatGpt(ChatGptFlow),
}

impl Flow {
    fn sign_in_flow(&self) -> &dyn SignInFlow {
        match self {
            Flow::OpenRouter(flow, _) => flow,
            Flow::ChatGpt(flow) => flow,
        }
    }
}

impl SignIns {
    /// Starts signing in with `provider`, for `intent` (OpenRouter; `None`
    /// as before the setup asked): binds the loopback listener, opens the
    /// provider's page in the browser and waits for the callback in a
    /// thread of its own for at most `timeout`. A sign-in already in
    /// progress ends without an event. Returns the page's URL, or a
    /// [`SignInFailure`] code while logging the reason without secrets.
    pub(super) fn start(
        &self,
        provider: SignInProvider,
        page: CallbackPage,
        intent: Option<SignInIntent>,
        host: Arc<dyn SignInHost>,
        endpoints: Endpoints,
        timeout: Duration,
    ) -> Result<String, SignInFailure> {
        self.start_inner(provider, page, intent, host, endpoints, timeout)
            .map_err(|error| start_failure(provider, &error))
    }

    fn start_inner(
        &self,
        provider: SignInProvider,
        page: CallbackPage,
        intent: Option<SignInIntent>,
        host: Arc<dyn SignInHost>,
        endpoints: Endpoints,
        timeout: Duration,
    ) -> Result<String, String> {
        let flow = match provider {
            SignInProvider::Openrouter => Flow::OpenRouter(OpenRouterFlow::danywhere(), intent),
            SignInProvider::Chatgpt => {
                let (client_id, host_id) = host.chatgpt_identity()?;
                Flow::ChatGpt(ChatGptFlow::new(client_id, host_id)?)
            }
        };
        let pending = PendingSignIn::start(flow.sign_in_flow(), page.callback())?
            .in_language(&page.language, page.rtl);
        let old_tabs = page.old_tabs();
        let auth_url = pending.auth_url().to_string();
        host.open_url(&auth_url)
            .map_err(|error| format!("Cannot open the sign-in page in the browser: {error}"))?;

        let cancel = Arc::new(AtomicBool::new(false));
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        let replaced = self.inner.lock().replace(Attempt {
            id,
            provider,
            auth_url: auth_url.clone(),
            cancel: cancel.clone(),
        });
        if let Some(old) = replaced {
            log::info!(
                "A new {provider:?} sign-in replaces the {:?} one in progress",
                old.provider
            );
            old.cancel.store(true, Ordering::SeqCst);
        }
        log::info!("Waiting for the {provider:?} sign-in in the browser");

        let inner = self.inner.clone();
        let spawned = std::thread::Builder::new()
            .name("post-process-sign-in".to_string())
            .spawn(move || {
                let (waited, leftover) = pending.wait_keeping(timeout, &cancel);
                // The browser called back: the user just acted there and
                // wants to see the result. Not after a cancel (the user is
                // in DanyWhere) or a timeout (the user is elsewhere).
                let came_back = matches!(waited, Ok(_) | Err(SignInError::Denied(_)));
                let event = match waited {
                    // Replaced by a newer sign-in, which reports for itself.
                    Err(SignInError::Cancelled) if !inner.is_current(id) => None,
                    Err(error) => {
                        if provider == SignInProvider::Chatgpt && refuses_the_client(&error) {
                            forget_dead_client(host.as_ref());
                        }
                        Some(failed(provider, wait_failure(provider, &error)))
                    }
                    Ok(code) => danywhere_core::runtime::block_on(complete(
                        flow,
                        code,
                        host.as_ref(),
                        &endpoints,
                        &|| inner.is_current(id),
                    )),
                };
                // The port is kept only once the result is handed on.
                let Some(event) = event else {
                    log::info!("A replaced {provider:?} sign-in ended");
                    inner.kept.keep(leftover, TryEnded::Replaced, &old_tabs);
                    return;
                };
                let outcome = if event.ok {
                    TryEnded::SignedIn
                } else {
                    TryEnded::Ended
                };
                let current = inner.finish(id);
                if current {
                    if came_back {
                        host.bring_to_front();
                    }
                    host.finished(event);
                } else {
                    log::info!("A replaced {provider:?} sign-in ended: {:?}", event.error);
                }
                let ended = TryEnded::once_finished(current, outcome);
                inner.kept.keep(leftover, ended, &old_tabs);
            });
        if let Err(error) = spawned {
            self.inner.finish(id);
            return Err(format!("Cannot wait for the sign-in: {error}"));
        }
        Ok(auth_url)
    }

    /// Opens the page of the sign-in in progress again; returns its URL.
    pub(super) fn reopen(&self, host: &dyn SignInHost) -> Result<String, String> {
        let auth_url = self
            .inner
            .lock()
            .as_ref()
            .map(|attempt| attempt.auth_url.clone())
            .ok_or_else(|| "No sign-in is in progress".to_string())?;
        host.open_url(&auth_url)
            .map_err(|error| format!("Cannot open the sign-in page in the browser: {error}"))?;
        Ok(auth_url)
    }

    /// Stops waiting for the sign-in in progress; it ends as
    /// [`SignInFailure::Cancelled`].
    pub(crate) fn cancel(&self) {
        if let Some(attempt) = self.inner.lock().as_ref() {
            log::info!("Cancelling the {:?} sign-in", attempt.provider);
            attempt.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// The provider of the sign-in in progress.
    pub(super) fn in_progress(&self) -> Option<SignInProvider> {
        self.inner.lock().as_ref().map(|attempt| attempt.provider)
    }
}

pub(super) fn failed(provider: SignInProvider, error: SignInFailure) -> SignInFinished {
    SignInFinished {
        provider,
        ok: false,
        error: Some(error),
        free_tier: None,
    }
}

/// Logs why starting `provider`'s sign-in failed, without keys, tokens,
/// URL query parameters or answer words, and returns the code for the
/// frontend.
fn start_failure(provider: SignInProvider, error: &str) -> SignInFailure {
    let code = failure_code(error);
    log::warn!(
        "Cannot start the {provider:?} sign-in ({code:?}): {}",
        start_error_for_the_log(error)
    );
    code
}

/// A start failure's reason as a log line may hold it: an HTTP error
/// answer keeps its status without the body's words; any other reason
/// drops URL queries and fragments (redirect port, state, nonce, PKCE
/// challenge) as well as keys and tokens.
fn start_error_for_the_log(error: &str) -> String {
    let trimmed = error.trim();
    if danywhere_core::post_process_failure::error_status(trimmed).is_some() {
        return danywhere_core::log_without_words::error_without_words(trimmed);
    }
    let without_queries = strip_url_queries(trimmed);
    danywhere_core::failed_step::without_keys(
        &danywhere_core::post_process_failure::redact_secrets(&without_queries),
    )
}

/// Removes `?query` and `#fragment` from every `http://` or `https://`
/// URL in `text`, keeping the scheme, host, port and path.
fn strip_url_queries(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = find_http_scheme(rest) {
        out.push_str(&rest[..pos]);
        let after_scheme = &rest[pos..];
        let end = after_scheme
            .find(|c: char| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')' | ']' | ',' | ';')
            })
            .unwrap_or(after_scheme.len());
        let url = &after_scheme[..end];
        let cut = url.find(['?', '#']).unwrap_or(url.len());
        out.push_str(&url[..cut]);
        rest = &after_scheme[end..];
    }
    out.push_str(rest);
    out
}

fn find_http_scheme(text: &str) -> Option<usize> {
    text.char_indices().find_map(|(i, _)| {
        let tail = &text[i..];
        (starts_with_ascii_ignore_case(tail, "http://")
            || starts_with_ascii_ignore_case(tail, "https://"))
        .then_some(i)
    })
}

fn starts_with_ascii_ignore_case(text: &str, prefix: &str) -> bool {
    text.as_bytes()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

/// The event's `error` for a wait that brought no code; what the provider
/// or the listener said goes to the log only, without secrets.
fn wait_failure(provider: SignInProvider, error: &SignInError) -> SignInFailure {
    match error {
        SignInError::Cancelled => SignInFailure::Cancelled,
        SignInError::TimedOut => SignInFailure::TimedOut,
        SignInError::Denied(reason) => {
            log::info!(
                "The {provider:?} sign-in was refused in the browser: {}",
                loopback::denial_for_the_log(reason)
            );
            SignInFailure::Denied
        }
        other => {
            log::warn!("The {provider:?} sign-in failed: {}", other.for_the_log());
            SignInFailure::Failed
        }
    }
}

/// Whether the browser's refusal says the client itself is unknown
/// (`error=invalid_client`; review of 2026-11-27, M3).
fn refuses_the_client(error: &SignInError) -> bool {
    matches!(error, SignInError::Denied(reason)
        if reason.split(':').next().map(str::trim) == Some("invalid_client"))
}

/// ChatGPT no longer knows the saved client: the next sign-in registers
/// anew.
pub(super) fn forget_dead_client(host: &dyn SignInHost) {
    log::warn!("ChatGPT no longer knows DanyWhere's client id; the next sign-in registers anew");
    if let Err(error) = host.forget_chatgpt_client_id() {
        log::error!("Cannot forget ChatGPT's dead client id: {error}");
    }
}

#[cfg(test)]
mod tests;
