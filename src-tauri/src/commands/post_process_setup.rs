//! The commands of the post-processing setup and its browser sign-ins: the
//! setup's status and answers, applying a way, checking a key, a sample, and
//! signing in to ChatGPT or OpenRouter.

use crate::app_ports::AppSide;
use tauri::{AppHandle, State};

use crate::app_setup_probe::NetworkProbe;
use crate::post_process_signin::app_side as sign_in;
use crate::post_process_signin::chatgpt_account::DisconnectOutcome;
use crate::post_process_signin::sign_ins::{CallbackPage, SignInIntent, SignInStarted, SignIns};
use danywhere_core::events::{SignInFailure, SignInProvider};
use danywhere_core::post_process_setup::{
    apply_setup_choice, check_key, run_sample, status, FailureDto, KeyCheck, OpenRouterConnection,
    PostProcessSetupState, SampleResult, SetupAnswers, SetupChoice, SetupStatus,
};

/// What the setup's page and the onboarding screen show: the defaults'
/// readiness, provider, model and way, this computer's memory, the answers.
#[tauri::command]
#[specta::specta]
pub fn get_post_process_setup_status(app: AppHandle) -> SetupStatus {
    let account = crate::post_process_signin::vault::chatgpt_account(&app);
    status(
        &crate::settings_store::get_settings(&app),
        danywhere_platform::system_memory::system_memory_bytes(),
        account.as_ref(),
    )
}

/// Stores the setup's answers and whether it was finished or put off.
#[tauri::command]
#[specta::specta]
pub fn set_post_process_setup_answers(
    app: AppHandle,
    answers: Option<SetupAnswers>,
    finished: bool,
    skipped: bool,
) -> Result<(), String> {
    // One change at a time with the writers in the background (review of
    // 2026-11-27, N7).
    crate::settings_store::update_settings(&app, |settings| {
        settings.post_process_setup = PostProcessSetupState {
            answers,
            finished,
            skipped,
        };
        Ok(())
    })
    .map(|_| ())
}

/// Puts a way's provider, model, key and effort into the defaults and makes
/// them usable ([`apply_setup_choice`]).
#[tauri::command]
#[specta::specta]
pub fn apply_post_process_choice(app: AppHandle, choice: SetupChoice) -> Result<(), String> {
    let (before, after) = crate::settings_store::update_settings(&app, |settings| {
        apply_setup_choice(settings, &choice)
    })?;
    danywhere_core::profile_effects::apply(&AppSide::of(&app), &before, &after);
    // Review of 2026-11-27, N2: a ChatGPT session this way replaced is
    // ended at OpenAI and here.
    crate::post_process_signin::app_side::end_left_behind_chatgpt(&app);
    Ok(())
}

/// Checks a pasted key ([`check_key`]); stores nothing.
#[tauri::command]
#[specta::specta]
pub async fn check_post_process_key(
    app: AppHandle,
    provider_id: String,
    api_key: String,
) -> Result<KeyCheck, FailureDto> {
    let settings = crate::settings_store::get_settings(&app);
    let probe = NetworkProbe::new(
        crate::post_process_signin::app_side::plan_session(&app),
        settings.effort_memory.clone(),
    );
    check_key(&probe, &settings, &provider_id, &api_key).await
}

/// Post-processes a sample text with the defaults ([`run_sample`]).
#[tauri::command]
#[specta::specta]
pub async fn run_post_process_sample(
    app: AppHandle,
    text: String,
) -> Result<SampleResult, FailureDto> {
    let settings = crate::settings_store::get_settings(&app);
    let probe = NetworkProbe::new(
        crate::post_process_signin::app_side::plan_session(&app),
        settings.effort_memory.clone(),
    );
    run_sample(&probe, &settings, &text).await
}

/// Starts signing in through the browser: binds the loopback listener and
/// opens the provider's page in the browser. `page` holds the two short
/// texts the browser shows after the callback, in the app's language.
/// `intent`: what OpenRouter is signed in for (the free models, or credit
/// and never a free model); `null` as before, no effect on ChatGPT.
/// `post-process-sign-in-finished` says how it ended.
#[tauri::command]
#[specta::specta]
pub fn start_post_process_sign_in(
    app: AppHandle,
    sign_ins: State<'_, SignIns>,
    provider: SignInProvider,
    page: CallbackPage,
    intent: Option<SignInIntent>,
) -> Result<SignInStarted, SignInFailure> {
    sign_in::start_sign_in(app, sign_ins, provider, page, intent)
}

/// Opens the page of the sign-in in progress in the browser again.
#[tauri::command]
#[specta::specta]
pub fn reopen_post_process_sign_in(
    app: AppHandle,
    sign_ins: State<'_, SignIns>,
) -> Result<(), String> {
    sign_in::reopen_sign_in(app, sign_ins)
}

/// Forgets the sign-in: ChatGPT's session (its client id and the host id
/// stay for the next sign-in), or OpenRouter's key and connection. For
/// ChatGPT `revoke_confirmed` says whether OpenAI confirmed the end of the
/// session (`false`: ended here only).
// DanyWhere (2026-11-27): ChatGPT's renewable session is ended at OpenAI
// first, as far as it answers within a few seconds
// (`revoke_chatgpt_session`), while no refresh runs (`sign_out_chatgpt`).
#[tauri::command]
#[specta::specta]
pub async fn disconnect_post_process_sign_in(
    app: AppHandle,
    sign_ins: State<'_, SignIns>,
    provider: SignInProvider,
) -> Result<DisconnectOutcome, String> {
    sign_in::disconnect(app, sign_ins, provider).await
}

/// Reads OpenRouter's key info again (`/api/v1/key`), e.g. after topping
/// up, and lets the model follow the tier.
#[tauri::command]
#[specta::specta]
pub async fn refresh_openrouter_connection(
    app: AppHandle,
) -> Result<OpenRouterConnection, FailureDto> {
    sign_in::refresh_openrouter(app).await
}

/// Stops waiting for the sign-in in progress.
#[tauri::command]
#[specta::specta]
pub fn cancel_post_process_sign_in(sign_ins: State<'_, SignIns>) {
    sign_ins.cancel();
}
