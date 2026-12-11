//! DanyWhere: the link to the server of the kind the settings choose
//! (`server_kind`, `danywhere_core::sharplight_server::ServerKind`): the
//! app's link to a DanyWhere server or its link to a Sharplight server. What
//! says where the server stands (the page Server, the tray's line) asks this
//! one only. The settings set at most one of the two links a target
//! (`speech_server::server_in_use`, `sharplight_server::sharplight_in_use`),
//! so the other one says "off" anyway; with the switch "Use Server" off both
//! do, and the page then says it of the kind it shows.

use danywhere_core::post_process_place::ServerPostProcess;
use danywhere_core::settings::AppSettings;
use danywhere_core::sharplight_server::ServerKind;
use danywhere_core::speech_server::ServerLink;
use danywhere_transcription::server_client::{LinkState, ServerClient, ServerState};
use danywhere_transcription::sharplight_client::SharplightClient;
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

    /// Where the link stands now.
    pub fn state(&self) -> LinkState {
        match self {
            Self::Danywhere(link) => link.state(),
            Self::Sharplight(link) => link.state(),
        }
    }

    /// What the page Server says of the link now.
    pub fn settings_state(&self) -> ServerState {
        match self {
            Self::Danywhere(link) => link.settings_state(),
            Self::Sharplight(link) => link.settings_state(),
        }
    }

    /// The link as the core asks a server what it offers.
    pub fn link(&self) -> &dyn ServerLink {
        match self {
            Self::Danywhere(link) => link,
            Self::Sharplight(link) => link,
        }
    }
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
