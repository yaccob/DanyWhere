//! DanyWhere: where a dictation's words go, the one rule every line and
//! sentence about it asks (user, 2026-12-16, on the draft "Das Overlay zeigt
//! auch, wohin der Text geht"): whether its text leaves this computer, to
//! whom and for what.
//!
//! The audio's way is [`crate::dictation_place`] for a dictation as it would
//! start now and [`crate::server_sign`] for one that runs; this module adds
//! the text's, from what decides it today:
//!
//! - **Post-processing** ([`crate::post_process_place::place_for`]): the
//!   profile's provider asked from here, the server with a model of its
//!   own, or the server handing the job on to the profile's provider; a
//!   server that was to and can't leaves the text here, unless the user
//!   switched the way back on (`server_post_processing_fallback`), when the
//!   profile's provider takes it from here. Nothing goes where
//!   post-processing isn't set up (`post_process_setup::post_process_ready`,
//!   or a model of the server's own, `post_process_place::needs_no_provider`).
//! - **The check of the word lists' names** ([`crate::word_list_check::wanted`]):
//!   a dictation that isn't post-processed asks the profile's provider from
//!   here, never through a server.
//!
//! A provider that runs on this computer (DanyWhere's local model, Apple
//! Intelligence, an address of one's own at `localhost` or a loopback
//! address, [`crate::proxy_bypass::Reach::ThisComputer`]) keeps the text
//! here: nothing is said of it.
//!
//! Whether a dictation post-processes is known for one that runs
//! ([`Asked::Running`], from its start's plan or its end's snapshot); for one
//! as it would start now ([`Asked::Now`]) it may wherever the profile's mode
//! isn't "Never", since any end, an instruction shortcut or the command
//! line's `--toggle-post-process` may ask for it; and it may get the check
//! wherever the mode isn't "Always". The line never says "here" while text
//! may go out.
//!
//! Who gets the text is named by [`Recipient`]: a provider with the country
//! of its company's seat where that can be said ([`seat_of`], kept by hand
//! in `words_go/seats.rs`), DanyWhere's own service with the country its
//! server stands in ([`SERVICE_COUNTRY`]), any other server by its name.

mod seats;

pub use seats::{seat_of, Seat, SERVICE_COUNTRY};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::post_process_job::JobModel;
use crate::post_process_place::{
    place_for, stays_here, Place, ServerFallback, ServerOffer, ServerPostProcessing,
};
use crate::proxy_bypass::{reach_of, Host, Reach};
use crate::settings::{
    AppSettings, PostProcessMode, PostProcessProvider, APPLE_INTELLIGENCE_PROVIDER_ID,
    LOCAL_MODEL_PROVIDER_ID,
};
use crate::sharplight_server::Endpoint;

/// The provider whose address the user enters.
const CUSTOM_PROVIDER_ID: &str = "custom";

/// Who gets a dictation's text outside this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Recipient {
    /// A provider of the list, by its id and its shown name, with what is
    /// known of where its company sits.
    Provider {
        id: String,
        name: String,
        seat: Seat,
    },
    /// The provider "Custom" at an address of the user's own that isn't
    /// this computer: its host, since that is all DanyWhere knows of it.
    OwnAddress { host: String },
    /// DanyWhere's own service (`dictation_place::own_service`), with the
    /// country its server stands in where it is filled in.
    DanywhereService { country: Option<String> },
    /// Another server, by its name as its operator set it (a DanyWhere
    /// server's) or its host (a Sharplight server's); its country isn't
    /// known.
    Server { name: String },
}

/// Where a dictation's post-processing sends its text, where it leaves this
/// computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TextTo {
    /// The profile's provider, asked from this computer.
    Provider { provider: Recipient },
    /// The server, which post-processes with a model of its own.
    Server { server: Recipient },
    /// The server, which hands the job on to the profile's provider.
    ServerOnTo {
        server: Recipient,
        provider: Recipient,
    },
}

/// Where a dictation's text goes and for what; nothing in it: the text
/// stays on this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct TextGoes {
    /// For post-processing.
    pub post_processing: Option<TextTo>,
    /// For the check of the word lists' names, always from this computer.
    pub name_check: Option<Recipient>,
}

impl TextGoes {
    /// Whether any of the text leaves this computer.
    pub fn goes_out(&self) -> bool {
        self.post_processing.is_some() || self.name_check.is_some()
    }
}

/// Which dictation is asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// One as it would start now, however it will end.
    Now,
    /// One that runs or ended: whether it post-processes.
    Running { post_process: bool },
}

/// The provider `provider` as a recipient of the text; `None` where it
/// runs on this computer and the text stays here.
pub fn provider_recipient(provider: &PostProcessProvider) -> Option<Recipient> {
    if provider.id == LOCAL_MODEL_PROVIDER_ID || provider.id == APPLE_INTELLIGENCE_PROVIDER_ID {
        return None;
    }
    if provider.id == CUSTOM_PROVIDER_ID {
        // An address that can't be read is asked nowhere.
        let endpoint = Endpoint::parse(&provider.base_url).ok()?;
        let host = endpoint.host().trim_end_matches('.').to_ascii_lowercase();
        return (reach_of_host(&host) != Reach::ThisComputer)
            .then_some(Recipient::OwnAddress { host });
    }
    Some(Recipient::Provider {
        id: provider.id.clone(),
        name: provider.label.clone(),
        seat: seat_of(&provider.id),
    })
}

/// Where `host` lies, as the providers' client judges it
/// (`proxy_bypass::reach_of`).
fn reach_of_host(host: &str) -> Reach {
    match host.parse::<std::net::IpAddr>() {
        Ok(address) => reach_of(Host::Ip(address)),
        Err(_) => reach_of(Host::Name(host)),
    }
}

/// The profile's provider as a recipient, where post-processing with it is
/// set up (`post_process_setup::post_process_ready`): before, nothing is
/// sent. `None` too where it runs on this computer.
fn set_up_provider(settings: &AppSettings) -> Option<Recipient> {
    if crate::post_process_setup::post_process_ready(settings)
        != crate::post_process_setup::Readiness::Ready
    {
        return None;
    }
    provider_recipient(settings.active_post_process_provider()?)
}

/// The server in use as a recipient: DanyWhere's own service, or another
/// server by the name its offer gives.
fn server_recipient(settings: &AppSettings, name: &str) -> Recipient {
    if crate::dictation_place::own_service(settings) {
        Recipient::DanywhereService {
            country: SERVICE_COUNTRY.map(str::to_string),
        }
    } else {
        Recipient::Server {
            name: name.to_string(),
        }
    }
}

/// Where the text of a dictation with `settings` (its profile's values over
/// the application's) goes, `asked` as it would start now or as it runs,
/// with what the server in use offers for post-processing now (`offer`;
/// `None`: no server, or no session with it open).
pub fn text_goes(settings: &AppSettings, offer: Option<&ServerOffer>, asked: Asked) -> TextGoes {
    // Whether it post-processes, and whether it may go without (the check
    // asks only then).
    let (post_processes, may_go_without) = match asked {
        Asked::Running { post_process } => (post_process, !post_process),
        Asked::Now => (
            settings.post_process_mode.allows(),
            settings.post_process_mode != PostProcessMode::Always,
        ),
    };
    let post_processing = post_processes
        .then(|| post_processing_to(settings, offer))
        .flatten();
    // The check goes from here to the profile's provider, never through a
    // server (`word_list_check::check`).
    let name_check = (may_go_without && crate::word_list_check::wanted(settings, false))
        .then(|| set_up_provider(settings))
        .flatten();
    TextGoes {
        post_processing,
        name_check,
    }
}

/// Where a dictation's post-processing sends its text, as the dictation's
/// post-processing decides it (`actions::post_process_dictation`,
/// `actions::on_server::attempt`).
fn post_processing_to(settings: &AppSettings, offer: Option<&ServerOffer>) -> Option<TextTo> {
    let from_here = || set_up_provider(settings).map(|provider| TextTo::Provider { provider });
    match place_for(settings, offer.map(|offer| &offer.post_process)) {
        Place::Here => from_here(),
        // The way back, only where the user switched it on.
        Place::NoServer(_) => match settings.server_post_processing_fallback {
            ServerFallback::KeepText => None,
            ServerFallback::ProfileProvider => from_here(),
        },
        Place::Server(model) => {
            // The rule names the server only with its offer.
            let server = server_recipient(settings, &offer?.server);
            Some(match model {
                JobModel::Own { .. } => TextTo::Server { server },
                JobModel::Forwarded { .. } => {
                    let provider = settings
                        .active_post_process_provider()
                        .and_then(provider_recipient)?;
                    TextTo::ServerOnTo { server, provider }
                }
            })
        }
    }
}

/// Where the server in use sends a dictation's text for post-processing,
/// by the setting alone, as the page Server says it: `None` where it
/// post-processes nothing (no server in use, or the setting off).
pub fn server_post_processing(settings: &AppSettings) -> Option<ServerHands> {
    if !crate::post_process_place::server_set(settings) {
        return None;
    }
    let to = match &settings.server_post_processing {
        ServerPostProcessing::Off => return None,
        ServerPostProcessing::Model { .. } => ServerTextTo::OwnModel,
        ServerPostProcessing::Forward => {
            // Handed on only where all of it is there
            // (`post_process_place::place_for`).
            let handed_on = settings.active_post_process_provider().filter(|provider| {
                !stays_here(provider)
                    && crate::post_process_setup::post_process_ready(settings)
                        == crate::post_process_setup::Readiness::Ready
            });
            match handed_on.and_then(provider_recipient) {
                Some(provider) => ServerTextTo::Provider { provider },
                None => ServerTextTo::NotHandedOn {
                    provider: set_up_provider(settings),
                },
            }
        }
    };
    // The way back runs where the server was to post-process and didn't;
    // a provider asked from here in any case has none.
    let fallback = match (&to, settings.server_post_processing_fallback) {
        (ServerTextTo::NotHandedOn { .. }, _) | (_, ServerFallback::KeepText) => None,
        (_, ServerFallback::ProfileProvider) => set_up_provider(settings),
    };
    Some(ServerHands { to, fallback })
}

/// What the server does with a dictation's text for post-processing, by
/// the setting (`server_post_processing`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ServerHands {
    /// Whom the text goes to.
    pub to: ServerTextTo,
    /// Whom this computer asks when the server didn't post-process: the
    /// profile's provider, only with the way back switched on and where it
    /// is set up; `None`: the text stays as dictated (or the provider runs
    /// here).
    pub fallback: Option<Recipient>,
}

/// Whom the server gives a dictation's text to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServerTextTo {
    /// Nobody: a model of its own post-processes it.
    OwnModel,
    /// The profile's provider, with the profile's key.
    Provider { provider: Recipient },
    /// The server hands nothing on: the profile's provider is one only this
    /// computer can ask (`post_process_place::stays_here`), or isn't set up;
    /// `provider`: the provider asked from here instead, `None` where it
    /// runs on this computer or nothing is asked.
    NotHandedOn { provider: Option<Recipient> },
}

#[cfg(test)]
mod tests;
