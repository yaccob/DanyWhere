//! DanyWhere: what ties the browser sign-in to the app, and the only module
//! of it that names Tauri. What the sign-in needs of the app beyond its
//! `AppHandle` comes through the port [`SignInAppPorts`], which the app
//! implements on its side (`app_ports::sign_in`) and keeps in Tauri's state
//! as [`SignInApp`] from the start, so the sign-in names none of the app's
//! modules. Here are the app as the sign-in's host ([`super::sign_ins::SignInHost`]),
//! the ChatGPT session of the requests through the plan, and the work of the
//! commands in `commands::post_process_setup`.

use super::chatgpt::{self, ChatGptSession};
use super::chatgpt_account::{
    chatgpt_identity_from, end_chatgpt_sign_in, forget_chatgpt_client, leaves_chatgpt_behind,
    sign_out_chatgpt, sign_out_chatgpt_held, store_chatgpt_sign_in, DisconnectOutcome,
    REVOKE_TIMEOUT,
};
use super::completion::{openrouter_state, OpenRouterSignedIn};
use super::openrouter;
use super::openrouter_account::{
    apply_openrouter_refresh, apply_openrouter_sign_in, connection_intent,
    drop_retired_free_models, end_openrouter_sign_in, unix_now,
};
use super::session::{PlanSession, RefreshLock, SessionStore};
use super::sign_ins::{
    CallbackPage, Endpoints, SignInHost, SignInIntent, SignInStarted, SignIns, SIGN_IN_TIMEOUT,
};
use super::token_client::token_client;
use super::vault;
use danywhere_core::events::{SignInFailure, SignInFinished, SignInProvider};
use danywhere_core::post_process_failure::{FailureReason, PostProcessFailure};
use danywhere_core::post_process_setup::{FailureDto, OpenRouterConnection};
use danywhere_core::settings::AppSettings;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

/// A change of the stored settings, as [`SignInAppPorts::update_settings`]
/// takes it.
pub(crate) type SettingsChange<'a> = Box<dyn FnOnce(&mut AppSettings) -> Result<(), String> + 'a>;

/// What the app's sign-in host asks of the app beyond its `AppHandle`: the
/// stored settings, the effects changed settings have, the sign-in's event and the window in
/// front. The app implements it on its side (`app_ports::sign_in`,
/// decision N11 of the backend rework) and keeps it in Tauri's state as
/// [`SignInApp`] from the start, so the sign-in names none of the app's
/// modules.
pub(crate) trait SignInAppPorts: Send + Sync + 'static {
    /// The stored settings (the app's settings file).
    fn settings(&self) -> AppSettings;
    /// Changes the stored settings with `change` and saves them, one change
    /// at a time (the app's `update_settings`): the settings before and
    /// after; nothing is stored when `change` fails.
    fn update_settings(
        &self,
        change: SettingsChange<'_>,
    ) -> Result<(AppSettings, AppSettings), String>;
    /// The effects a change of the settings from `before` to `after` has
    /// (`profile_effects::apply`).
    fn settings_changed(&self, before: &AppSettings, after: &AppSettings);
    /// Tells the frontend how a sign-in ended.
    fn sign_in_finished(&self, event: SignInFinished);
    /// Brings DanyWhere's window to the front, as the tray's "Settings"
    /// does.
    fn show_main_window(&self);
}

/// The app's [`SignInAppPorts`], kept in Tauri's state.
#[derive(Clone)]
pub(crate) struct SignInApp(pub(crate) Arc<dyn SignInAppPorts>);

/// The app's [`SignInAppPorts`], kept in Tauri's state from the start.
pub(crate) fn app_ports(app: &AppHandle) -> Arc<dyn SignInAppPorts> {
    Arc::clone(&app.state::<SignInApp>().0)
}

/// Changes the stored settings through the app's ports
/// ([`SignInAppPorts::update_settings`]).
fn update_settings(
    ports: &dyn SignInAppPorts,
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<(AppSettings, AppSettings), String> {
    ports.update_settings(Box::new(change))
}

/// After another way of the setup replaced ChatGPT's plan: signs out of a
/// session left behind ([`leaves_chatgpt_behind`]), in the background, so
/// it does not stay unrevoked for up to 30 days.
pub(crate) fn end_left_behind_chatgpt(app: &AppHandle) {
    let Ok(vault) = vault::for_app(app) else {
        return;
    };
    let settings = app_ports(app).settings();
    if !leaves_chatgpt_behind(&settings, vault.load().chatgpt().is_some()) {
        return;
    }
    let app = app.clone();
    let plan = plan_session(&app);
    danywhere_core::runtime::spawn(async move {
        let unshared = RefreshLock::default();
        let _held = refresh_lock_of(plan.as_ref(), &unshared).lock().await;
        // Unless ChatGPT came back meanwhile (a new sign-in's session).
        let settings = app_ports(&app).settings();
        if !leaves_chatgpt_behind(&settings, vault.load().chatgpt().is_some()) {
            return;
        }
        let host = TauriHost { app: app.clone() };
        let signed_out = sign_out_chatgpt_held(vault, chatgpt::DISCOVERY, REVOKE_TIMEOUT, || {
            host.change_settings(|settings| end_chatgpt_sign_in(vault, settings))
        })
        .await;
        match signed_out {
            Ok(outcome) => log::info!(
                "Another way replaced ChatGPT's plan; its sign-in ended (confirmed by OpenAI: {:?})",
                outcome.revoke_confirmed
            ),
            Err(error) => log::warn!("Cannot end the ChatGPT sign-in left behind: {error}"),
        }
    });
}

// ---- The app's side: the settings and the sign-in's file ----------------------

/// The app as the sign-in's host: the browser through the opener, the
/// settings and the sign-in's file, the event to the frontend.
struct TauriHost {
    app: AppHandle,
}

impl TauriHost {
    /// The app's ports ([`SignInApp`]), kept from the start.
    fn ports(&self) -> Arc<dyn SignInAppPorts> {
        app_ports(&self.app)
    }

    /// Changes the settings with `change` and saves them, one change at a
    /// time ([`SignInAppPorts::update_settings`]), with the effects a changed
    /// provider has (`profile_effects`).
    fn change_settings(
        &self,
        change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
    ) -> Result<(), String> {
        let (before, after) = update_settings(&*self.ports(), change)?;
        self.ports().settings_changed(&before, &after);
        Ok(())
    }
}

impl SignInHost for TauriHost {
    fn open_url(&self, url: &str) -> Result<(), String> {
        self.app
            .opener()
            .open_url(url, None::<String>)
            .map_err(|error| error.to_string())
    }

    fn chatgpt_identity(&self) -> Result<(Option<String>, String), String> {
        let vault = vault::for_app(&self.app)?;
        let mut identity = None;
        update_settings(&*self.ports(), |settings| {
            let (client_id, host_id, _made) = chatgpt_identity_from(vault, settings)?;
            identity = Some((client_id, host_id));
            Ok(())
        })?;
        identity.ok_or_else(|| "No ChatGPT identity".to_string())
    }

    fn save_chatgpt_client_id(&self, client_id: &str) -> Result<(), String> {
        vault::for_app(&self.app)?
            .update(|secrets| secrets.chatgpt_client_id = Some(client_id.to_string()))
    }

    fn forget_chatgpt_client_id(&self) -> Result<(), String> {
        forget_chatgpt_client(vault::for_app(&self.app)?)
    }

    fn store_chatgpt(&self, session: ChatGptSession) -> Result<(), String> {
        let vault = vault::for_app(&self.app)?;
        self.change_settings(|settings| store_chatgpt_sign_in(vault, settings, &session))
    }

    fn store_openrouter(&self, signed_in: OpenRouterSignedIn) -> Result<(), String> {
        self.change_settings(|settings| {
            apply_openrouter_sign_in(settings, &signed_in, unix_now())
        })?;
        end_left_behind_chatgpt(&self.app);
        Ok(())
    }

    fn finished(&self, event: SignInFinished) {
        self.ports().sign_in_finished(event);
    }

    /// As the tray's "Settings" does. macOS may leave the browser in front
    /// all the same; the browser's page then says to go back to DanyWhere.
    fn bring_to_front(&self) {
        self.ports().show_main_window();
    }
}

/// The app's ChatGPT session for the requests through the plan (a
/// [`PlanSession`] in Tauri's state, [`plan_session`]): the sign-in's file,
/// and on a dead refresh token the settings too.
pub(crate) struct AppSessionStore {
    app: AppHandle,
    refresh: RefreshLock,
}

impl AppSessionStore {
    pub(crate) fn new(app: AppHandle) -> Self {
        AppSessionStore {
            app,
            refresh: RefreshLock::default(),
        }
    }
}

/// The app's ChatGPT session store with its token URL, kept in Tauri's
/// state from the start (`lib.rs`); `None` before that.
pub(crate) fn plan_session(app: &AppHandle) -> Option<PlanSession> {
    app.try_state::<PlanSession>()
        .map(|plan| plan.inner().clone())
}

/// The refresh lock of `plan`'s store; without one, `unshared`: then no
/// request through the plan refreshes a session either (`session::current`).
fn refresh_lock_of<'a>(
    plan: Option<&'a PlanSession>,
    unshared: &'a RefreshLock,
) -> &'a RefreshLock {
    plan.map_or(unshared, |plan| plan.store().refresh_lock())
}

impl SessionStore for AppSessionStore {
    fn refresh_lock(&self) -> &RefreshLock {
        &self.refresh
    }

    fn load(&self) -> Option<ChatGptSession> {
        vault::for_app(&self.app).ok()?.load().chatgpt()
    }

    fn save(&self, session: &ChatGptSession) -> Result<(), String> {
        vault::for_app(&self.app)?.update(|secrets| secrets.chatgpt_session = Some(session.into()))
    }

    fn expire(&self) {
        let ended = vault::for_app(&self.app).and_then(|vault| {
            update_settings(&*app_ports(&self.app), |settings| {
                end_chatgpt_sign_in(vault, settings)
            })
            .map(|_| ())
        });
        if let Err(error) = ended {
            log::error!("Cannot end the expired ChatGPT sign-in: {error}");
        }
    }

    fn forget_client(&self) {
        let forgotten = vault::for_app(&self.app).and_then(forget_chatgpt_client);
        if let Err(error) = forgotten {
            log::error!("Cannot forget ChatGPT's dead client id: {error}");
        }
    }
}

fn host(app: &AppHandle) -> Arc<dyn SignInHost> {
    Arc::new(TauriHost { app: app.clone() })
}

/// Changes the app's settings with `change` and saves them, with the
/// effects a changed provider or model has (for `openrouter_tier`).
pub(super) fn change_app_settings(
    app: &AppHandle,
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<(), String> {
    TauriHost { app: app.clone() }.change_settings(change)
}

/// At the app's start: a stored OpenRouter connection loses the free models
/// DanyWhere no longer asks ([`drop_retired_free_models`]), before anything
/// reads it. Nothing is written when it holds none; a failure is only
/// logged. Without the effects of a changed setting (`profile_effects`):
/// nothing is registered yet, and none of them follows this model.
pub(crate) fn drop_retired_free_models_at_start(app: &AppHandle) {
    let ports = app_ports(app);
    let mut stored = ports.settings();
    if !matches!(drop_retired_free_models(&mut stored), Ok(true)) {
        return;
    }
    match update_settings(&*ports, |settings| {
        drop_retired_free_models(settings).map(|_| ())
    }) {
        Ok(_) => log::info!(
            "OpenRouter: the free models that are no longer asked left the stored connection"
        ),
        Err(error) => log::warn!(
            "Cannot take the free models that are no longer asked out of OpenRouter's connection: {error}"
        ),
    }
}

/// Starts signing in through the browser; the work of the command `start_post_process_sign_in`
/// (`commands::post_process_setup`).
pub(crate) fn start_sign_in(
    app: AppHandle,
    sign_ins: State<'_, SignIns>,
    provider: SignInProvider,
    page: CallbackPage,
    intent: Option<SignInIntent>,
) -> Result<SignInStarted, SignInFailure> {
    let auth_url = sign_ins.start(
        provider,
        page,
        intent,
        host(&app),
        Endpoints::real(),
        SIGN_IN_TIMEOUT,
    )?;
    Ok(SignInStarted { auth_url })
}

/// Opens the sign-in's page again; the work of the command `reopen_post_process_sign_in`
/// (`commands::post_process_setup`).
pub(crate) fn reopen_sign_in(app: AppHandle, sign_ins: State<'_, SignIns>) -> Result<(), String> {
    sign_ins.reopen(host(&app).as_ref()).map(|_| ())
}

/// Forgets the sign-in; the work of the command `disconnect_post_process_sign_in`
/// (`commands::post_process_setup`).
pub(crate) async fn disconnect(
    app: AppHandle,
    sign_ins: State<'_, SignIns>,
    provider: SignInProvider,
) -> Result<DisconnectOutcome, String> {
    // A sign-in with the same provider still waiting would bring it back.
    if sign_ins.in_progress() == Some(provider) {
        sign_ins.cancel();
    }
    let host = TauriHost { app: app.clone() };
    match provider {
        SignInProvider::Chatgpt => {
            let vault = vault::for_app(&app)?;
            let plan = plan_session(&app);
            let unshared = RefreshLock::default();
            sign_out_chatgpt(
                refresh_lock_of(plan.as_ref(), &unshared),
                vault,
                chatgpt::DISCOVERY,
                REVOKE_TIMEOUT,
                || host.change_settings(|settings| end_chatgpt_sign_in(vault, settings)),
            )
            .await
        }
        SignInProvider::Openrouter => {
            host.change_settings(end_openrouter_sign_in)?;
            Ok(DisconnectOutcome {
                revoke_confirmed: None,
            })
        }
    }
}

/// Reads OpenRouter's key info again; the work of the command `refresh_openrouter_connection`
/// (`commands::post_process_setup`).
pub(crate) async fn refresh_openrouter(app: AppHandle) -> Result<OpenRouterConnection, FailureDto> {
    let settings = app_ports(&app).settings();
    let layer = danywhere_core::post_process_setup::with_defaults(&settings);
    let provider = layer
        .post_process_provider(danywhere_core::post_process_setup::OPENROUTER_PROVIDER_ID)
        .cloned();
    let failure = |reason: FailureReason| {
        FailureDto::from_failure(&PostProcessFailure {
            reason,
            provider: provider
                .as_ref()
                .map(|provider| (provider.id.clone(), provider.label.clone())),
            model: None,
            seconds: None,
        })
    };
    let key = layer
        .post_process_api_keys
        .get(danywhere_core::post_process_setup::OPENROUTER_PROVIDER_ID)
        .map(|key| key.trim().to_string())
        .unwrap_or_default();
    if key.is_empty() {
        return Err(failure(FailureReason::NoApiKey));
    }
    let client = token_client().map_err(|error| failure(FailureReason::other(&error)))?;
    let intent = settings
        .openrouter_connection
        .as_ref()
        .and_then(connection_intent);
    let state = openrouter_state(&client, openrouter::DEFAULT_BASE, &key, intent)
        .await
        .map_err(|error| {
            failure(danywhere_core::post_process_failure::classify_llm_error(
                &error, true,
            ))
        })?;
    let mut connection = None;
    TauriHost { app: app.clone() }
        .change_settings(|settings| {
            connection = Some(apply_openrouter_refresh(settings, &state, unix_now())?);
            Ok(())
        })
        .map_err(|error| failure(FailureReason::other(&error)))?;
    connection.ok_or_else(|| failure(FailureReason::Unknown))
}
