//! What the post-processing setup stores in the settings: the answers to
//! its questions and whether it was finished ([`PostProcessSetupState`]),
//! the sign-in with ChatGPT ([`ChatGptSessionStored`]) and this
//! installation's id there ([`SecretText`]), and what OpenRouter said about
//! the key of its sign-in ([`OpenRouterConnection`]). Their secrets stay out
//! of the debug output.
//!
//! The setup itself (its ways, the readiness check, its commands) is the
//! app's `post_process_setup`, which re-exports these types at its path.

use std::fmt;

use serde::{Deserialize, Serialize};
use specta::Type;

/// Question 1: where the texts may go.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum TextsMayGo {
    /// Also to free services, which may keep or learn from them.
    FreeServices,
    /// Only to a service that doesn't keep them.
    NotKept,
    /// Nowhere: only this computer.
    Nowhere,
}

/// Question 2: the subscription the user already has.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum Subscription {
    Chatgpt,
    Claude,
    Google,
    Huggingface,
    Ollama,
    None,
}

/// Question 3, without a subscription: what to do next.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum NextStep {
    /// Top up OpenRouter once.
    Credit,
    /// Groq's free plan with a key.
    Groq,
    /// A language model on this computer.
    ThisComputer,
}

/// The answers so far, in the names of `questions.ts` (snake_case there too).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, Type)]
#[serde(default)]
pub struct SetupAnswers {
    pub texts_may_go: Option<TextsMayGo>,
    pub subscription: Option<Subscription>,
    pub next_step: Option<NextStep>,
}

/// The setup's state: the answers, whether it was finished, whether the
/// user put it off ("Later").
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, Type)]
#[serde(default)]
pub struct PostProcessSetupState {
    pub answers: Option<SetupAnswers>,
    pub finished: bool,
    pub skipped: bool,
}

/// The sign-in with ChatGPT, as stored: the fields of strand C's
/// `ChatGptSession`, one to one, each with a default so a store from before
/// one of them loads.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Default, Type)]
#[serde(default)]
pub struct ChatGptSessionStored {
    pub client_id: String,
    pub access_token: String,
    pub refresh_token: String,
    /// When the access token expires, in seconds since the Unix epoch.
    pub expires_at: i64,
    /// Not refreshed before this, in seconds since the Unix epoch.
    pub earliest_refresh_at: Option<i64>,
    /// The account's id (`sub` of the ID token).
    pub subject: Option<String>,
    pub email: Option<String>,
    pub plan: Option<String>,
}

/// What the debug output shows of a secret.
pub const REDACTED: &str = "[REDACTED]";

/// `text` for the debug output: empty stays empty, anything else is redacted.
fn redacted(text: &str) -> &'static str {
    if text.is_empty() {
        ""
    } else {
        REDACTED
    }
}

impl fmt::Debug for ChatGptSessionStored {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChatGptSessionStored")
            .field("client_id", &self.client_id)
            .field("access_token", &redacted(&self.access_token))
            .field("refresh_token", &redacted(&self.refresh_token))
            .field("expires_at", &self.expires_at)
            .field("earliest_refresh_at", &self.earliest_refresh_at)
            .field("subject", &self.subject.as_deref().map(redacted))
            .field("email", &self.email.as_deref().map(redacted))
            .field("plan", &self.plan)
            .finish()
    }
}

/// A text that stays out of the debug output (this installation's id at
/// ChatGPT's sign-in). Stored as a plain string.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Type)]
#[serde(transparent)]
pub struct SecretText(pub String);

impl fmt::Debug for SecretText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(redacted(&self.0))
    }
}

/// What OpenRouter said about the key of its sign-in (`GET /api/v1/key`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct OpenRouterConnection {
    /// No credit was ever bought: only the free models.
    pub free_tier: bool,
    /// The key's credit limit in US dollars; `None`: unlimited.
    #[serde(default)]
    pub limit_usd: Option<f64>,
    /// The free models to try, in order (the request's `models`).
    #[serde(default)]
    pub free_models: Vec<String>,
    /// When it was asked, in seconds since the Unix epoch.
    pub checked_at: i64,
    /// Signed in for credit (`SignInIntent::Credit`): never a free model,
    /// always the paid one with `data_collection: "deny"`. False in a
    /// connection stored before the setup asked.
    #[serde(default)]
    pub paid_only: bool,
    /// Signed in for the free models (`SignInIntent::Free`): never the paid
    /// model by itself, also with credit. False in a connection stored
    /// before the setup asked; with both false the model follows the tier.
    #[serde(default)]
    pub free_only: bool,
}
