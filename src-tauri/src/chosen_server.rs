//! DanyWhere: the link to the server of the kind the settings choose
//! (`server_kind`, `danywhere_core::sharplight_server::ServerKind`): the
//! app's link to a DanyWhere server or its link to a Sharplight server. What
//! says where the server stands (the page Server, the tray's line) asks this
//! one only. The settings set at most one of the two links a target
//! (`speech_server::server_in_use`, `sharplight_server::sharplight_in_use`),
//! so the other one says "off" anyway; with the switch "Use Server" off both
//! do, and the page then says it of the kind it shows.

use danywhere_core::post_process_place::ServerPostProcess;
use danywhere_core::server_dictation::{ServerCredential, ServerNeeded};
use danywhere_core::settings::AppSettings;
use danywhere_core::sharplight_server::ServerKind;
use danywhere_core::speech_server::ServerLink;
use danywhere_transcription::server_client::{ServerClient, ServerState};
use danywhere_transcription::sharplight_client::SharplightClient;
use danywhere_transcription::transcription::TranscriptionManager;
use tauri::{AppHandle, Manager};

/// The link of one kind of server.
pub enum ChosenLink {
    Danywhere(ServerClient),
    Sharplight(SharplightClient),
}

impl ChosenLink {
    /// The link to the server of `kind`; `None` in a run without a window,
    /// which has no link.
    pub fn of(app: &AppHandle, kind: ServerKind) -> Option<Self> {
        Some(match kind {
            ServerKind::Danywhere => {
                Self::Danywhere(app.try_state::<ServerClient>()?.inner().clone())
            }
            ServerKind::Sharplight => {
                Self::Sharplight(app.try_state::<SharplightClient>()?.inner().clone())
            }
        })
    }

    /// Somebody looks at what the server offers, with the window `in_front`
    /// or not: a Sharplight server's link asks when a look begins, and again
    /// only while the server isn't reached (`SharplightClient::look`); a
    /// DanyWhere server's session tells its offer by itself.
    pub fn looked_at(&self, in_front: bool) {
        match self {
            Self::Danywhere(_) => {}
            Self::Sharplight(link) => link.look(in_front),
        }
    }

    /// What the page Server says of the link now, with why no dictation
    /// goes to the server where none does (`ServerState::reason`): the
    /// reason a dictation's notice and the tray's line name, by the link
    /// and what the app asks the server with (`credential`).
    pub fn settings_state(&self, credential: ServerCredential) -> ServerState {
        let mut state = match self {
            Self::Danywhere(link) => link.settings_state(),
            Self::Sharplight(link) => link.settings_state(),
        };
        state.reason = self.link().last_down().map(|down| {
            danywhere_core::server_dictation::why(
                danywhere_core::server_dictation::Blocked::Down(down),
                credential,
            )
        });
        state
    }

    /// The link as the core asks a server what it offers.
    pub fn link(&self) -> &dyn ServerLink {
        match self {
            Self::Danywhere(link) => link,
            Self::Sharplight(link) => link,
        }
    }
}

/// DanyWhere: what the app asks the server `settings` choose with, as the
/// rules of a dictation without the model's files weigh it
/// (`danywhere_core::server_dictation::ServerCredential`): a DanyWhere
/// server's access key, or for a Sharplight server what the sign-in file
/// holds for its address (`server_signin`).
pub fn credential(app: &AppHandle, settings: &AppSettings) -> ServerCredential {
    match settings.server_kind {
        ServerKind::Danywhere => ServerCredential::AccessKey,
        ServerKind::Sharplight => {
            let Some(address) = danywhere_core::sharplight_server::sharplight_in_use(settings)
            else {
                return ServerCredential::Nothing;
            };
            app.try_state::<crate::server_signin::commands::ServerSignIns>()
                .map_or(ServerCredential::Nothing, |sign_ins| {
                    sign_ins.credential_for(address)
                })
        }
    }
}

/// DanyWhere: whether the server `settings` choose lets nobody in until the
/// person signs in or is let in (`danywhere_core::server_dictation::shut_out`),
/// by what the app asks it with and what its link last found; `false` in a
/// run without a window, which has no link and no sign-in. Without a server
/// in use it says nothing: the rules that ask it look at it only where a
/// server was to take the text.
pub fn shut_out(app: &AppHandle, settings: &AppSettings) -> bool {
    let Some(chosen) = ChosenLink::of(app, settings.server_kind) else {
        return false;
    };
    danywhere_core::server_dictation::shut_out(chosen.link().last_down(), credential(app, settings))
}

/// DanyWhere: [`credential`] with the settings as they are now, for the
/// recognition, which says with it why the server didn't let a dictation
/// in (`danywhere_core::speech_server::ServerRecognition::reason`).
pub fn credential_now(app: &AppHandle) -> ServerCredential {
    credential(app, &crate::settings_store::get_settings(app))
}

/// DanyWhere: whether the server in use takes a dictation with `model`,
/// whose files aren't on this computer, and why not, as the link and the
/// sign-in tell it now (`danywhere_core::server_dictation::without_files`);
/// `None` for a model no server knows.
pub fn without_files(
    app: &AppHandle,
    tm: &TranscriptionManager,
    model: &str,
) -> Option<Result<(), ServerNeeded>> {
    let settings = crate::settings_store::get_settings(app);
    danywhere_core::server_dictation::without_files(
        tm.server_link(),
        credential(app, &settings),
        model,
    )
}

/// DanyWhere: why the server in use wrote nothing for a dictation with
/// `model`, whose files aren't on this computer, said at the dictation's
/// end: also why it refused that dictation's last piece
/// (`danywhere_core::server_dictation::why_not_written`).
pub fn why_not_written(app: &AppHandle, tm: &TranscriptionManager, model: &str) -> ServerNeeded {
    let settings = crate::settings_store::get_settings(app);
    danywhere_core::server_dictation::why_not_written(
        tm.server_link(),
        credential(app, &settings),
        model,
    )
}

/// The server of the kind `settings` choose, as a dictation's
/// post-processing asks it (`danywhere_core::post_process_place`): the
/// app's session with a DanyWhere server, or its link to a Sharplight
/// server, whose chat models post-process as a DanyWhere server's own
/// models do (user, 2026-12-11, 225 b). Whether one is in use at all is the
/// core's rule to say; with none, the rule post-processes here.
pub enum PostProcessServer {
    Danywhere(ServerClient),
    Sharplight(crate::sharplight_post_process::SharplightPostProcess),
}

impl PostProcessServer {
    /// The server `settings` choose; `None` in a run without a window,
    /// which has no link.
    pub fn of(app: &AppHandle, settings: &AppSettings) -> Option<Self> {
        Some(match ChosenLink::of(app, settings.server_kind)? {
            ChosenLink::Danywhere(client) => Self::Danywhere(client),
            ChosenLink::Sharplight(link) => {
                Self::Sharplight(crate::sharplight_post_process::SharplightPostProcess(link))
            }
        })
    }

    /// The server as the core's post-processing asks it.
    pub fn port(&self) -> &dyn ServerPostProcess {
        match self {
            Self::Danywhere(client) => client,
            Self::Sharplight(link) => link,
        }
    }
}

/// DanyWhere: something the person started is about to use the server
/// ("Transcribe Again", post-processing again in History, a file to
/// transcribe): a Sharplight server's link asks first where its last ask is
/// old (`SharplightClient::before_use`). Nothing in a run without a link.
pub fn about_to_use(app: &AppHandle) {
    if let Some(link) = app.try_state::<SharplightClient>() {
        link.before_use();
    }
}
