//! DanyWhere: the ChatGPT account in the settings and in the sign-in's file
//! (`vault`): a sign-in stored, the client id and the host id, a sign-in
//! ended, and signing out at OpenAI under the refresh's lock.

use super::chatgpt::{self, ChatGptSession};
use super::token_client::short_token_client;
use super::vault::Vault;
use danywhere_core::log_without_words::error_without_words;
use danywhere_core::post_process_setup::{SecretText, SetupChoice, CHATGPT_PROVIDER_ID};
use danywhere_core::settings::AppSettings;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::time::Duration;

/// How long each request of the revocation may take when signing out of
/// ChatGPT (the discovery document, then the revocation).
pub(super) const REVOKE_TIMEOUT: Duration = Duration::from_secs(4);

/// How signing out went (OpenAI's "Errors and recovery": the user learns
/// when the end of the session was not confirmed).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
pub(crate) struct DisconnectOutcome {
    /// ChatGPT: whether OpenAI confirmed the end of the renewable session;
    /// `None` when there was nothing to end (OpenRouter, or no session
    /// stored). `Some(false)`: ended here only, the user may disconnect
    /// DanyWhere in ChatGPT's settings.
    pub(super) revoke_confirmed: Option<bool>,
}

/// Signing out of ChatGPT: ends the stored session's renewable session at
/// OpenAI first ("Accounts and sessions", "End the renewable session"; best
/// effort, each request within `timeout`), through the `revocation_endpoint`
/// of the discovery document at `discovery_url`. Returns whether OpenAI
/// confirmed it; without a stored session nothing is sent. The caller then
/// forgets the tokens here ([`end_chatgpt_sign_in`]) either way.
async fn revoke_chatgpt_session(
    vault: &Vault,
    discovery_url: &str,
    timeout: Duration,
) -> Option<bool> {
    // Nothing stored: nothing to end.
    let session = vault.load().chatgpt()?;
    let client = match short_token_client(timeout) {
        Ok(client) => client,
        Err(error) => {
            log::warn!("Cannot end the ChatGPT sign-in at OpenAI: {error}");
            return Some(false);
        }
    };
    match chatgpt::revoke(&client, discovery_url, &session).await {
        Ok(()) => {
            log::info!("OpenAI ended the ChatGPT sign-in's renewable session");
            Some(true)
        }
        Err(error) => {
            // "Errors and recovery": clear the tokens here all the same; the
            // user can disconnect DanyWhere in ChatGPT's settings.
            log::warn!(
                "OpenAI did not confirm the end of the ChatGPT sign-in ({}); it ends here only",
                error_without_words(&error)
            );
            Some(false)
        }
    }
}

/// Signs out of ChatGPT: [`revoke_chatgpt_session`], then `end` forgets the
/// session here ([`end_chatgpt_sign_in`]). Both under the refresh's lock,
/// `refresh`, the session store's (review of 2026-11-27, N2): a refresh in progress ends first and its new
/// token is the one revoked, and none saves a session afterwards.
pub(super) async fn sign_out_chatgpt(
    refresh: &super::session::RefreshLock,
    vault: &Vault,
    discovery_url: &str,
    timeout: Duration,
    end: impl FnOnce() -> Result<(), String>,
) -> Result<DisconnectOutcome, String> {
    let _held = refresh.lock().await;
    sign_out_chatgpt_held(vault, discovery_url, timeout, end).await
}

/// [`sign_out_chatgpt`] for a caller that holds the refresh's lock.
pub(super) async fn sign_out_chatgpt_held(
    vault: &Vault,
    discovery_url: &str,
    timeout: Duration,
    end: impl FnOnce() -> Result<(), String>,
) -> Result<DisconnectOutcome, String> {
    let revoke_confirmed = revoke_chatgpt_session(vault, discovery_url, timeout).await;
    end()?;
    Ok(DisconnectOutcome { revoke_confirmed })
}

/// Whether `settings` post-process through ChatGPT's plan anywhere: the
/// values in use, the defaults or a profile.
fn chatgpt_in_use(settings: &AppSettings) -> bool {
    settings.post_process_provider_id == CHATGPT_PROVIDER_ID
        || danywhere_core::profiles::default_values(settings).post_process_provider_id
            == CHATGPT_PROVIDER_ID
        || settings
            .profiles
            .iter()
            .any(|profile| profile.values.post_process_provider_id == CHATGPT_PROVIDER_ID)
}

/// Whether a ChatGPT session (`has_session`) is left behind by `settings`:
/// neither the defaults nor a profile post-process through ChatGPT's plan
/// any more, after another way replaced it (review of 2026-11-27, N2).
pub(super) fn leaves_chatgpt_behind(settings: &AppSettings, has_session: bool) -> bool {
    has_session && !chatgpt_in_use(settings)
}

/// After a ChatGPT sign-in: signed in, and ChatGPT's plan in the defaults
/// with its model and effort `low`, usable at once
/// (`post_process_setup::make_usable`).
fn apply_chatgpt_sign_in(settings: &mut AppSettings) -> Result<(), String> {
    let mut next = settings.clone();
    next.chatgpt_signed_in = true;
    danywhere_core::post_process_setup::apply_setup_choice(
        &mut next,
        &SetupChoice {
            provider_id: CHATGPT_PROVIDER_ID.to_string(),
            model: Some(chatgpt::DEFAULT_MODEL.to_string()),
            api_key: None,
            effort: Some(chatgpt::DEFAULT_EFFORT.to_string()),
        },
    )?;
    *settings = next;
    Ok(())
}

/// Stores a ChatGPT sign-in: the session and its client id in `vault`, the
/// rest in `settings` ([`apply_chatgpt_sign_in`]); no token in the settings.
pub(super) fn store_chatgpt_sign_in(
    vault: &Vault,
    settings: &mut AppSettings,
    session: &ChatGptSession,
) -> Result<(), String> {
    vault.update(|secrets| {
        secrets.chatgpt_client_id = Some(session.client_id.clone());
        secrets.chatgpt_session = Some(session.into());
    })?;
    apply_chatgpt_sign_in(settings)
}

/// ChatGPT's saved client id (from `vault`) and this installation's host
/// id, made once and kept in `settings`; the flag says whether it was made
/// now (the settings need saving).
pub(super) fn chatgpt_identity_from(
    vault: &Vault,
    settings: &mut AppSettings,
) -> Result<(Option<String>, String, bool), String> {
    let client_id = vault
        .load()
        .chatgpt_client_id
        .filter(|id| !id.is_empty() && id != chatgpt::DYNAMIC_CLIENT);
    if let Some(host_id) = settings
        .chatgpt_host_id
        .as_ref()
        .filter(|host_id| !host_id.0.is_empty())
    {
        return Ok((client_id, host_id.0.clone(), false));
    }
    let host_id = chatgpt::new_host_id()?;
    settings.chatgpt_host_id = Some(SecretText(host_id.clone()));
    Ok((client_id, host_id, true))
}

/// OpenAI no longer knows the saved client id (`invalid_client`): it goes,
/// so the next sign-in registers anew (review of 2026-11-27, M3).
pub(super) fn forget_chatgpt_client(vault: &Vault) -> Result<(), String> {
    vault.update(|secrets| secrets.chatgpt_client_id = None)
}

/// The ChatGPT sign-in ended (dead refresh token, or signed out): the
/// tokens go, the client id and the host id stay.
pub(super) fn end_chatgpt_sign_in(vault: &Vault, settings: &mut AppSettings) -> Result<(), String> {
    vault.update(|secrets| secrets.chatgpt_session = None)?;
    settings.chatgpt_signed_in = false;
    Ok(())
}

#[cfg(test)]
mod tests;
