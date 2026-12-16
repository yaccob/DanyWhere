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
//! - **The check of the word lists' names** ([`crate::word_list_check::asker`],
//!   by [`crate::word_list_check::whom`], the rule the check itself follows):
//!   a dictation that isn't post-processed asks the profile's provider from
//!   here, or the server, with a model of its own or handing it on, where
//!   the server would post-process the dictation and got its audio or the
//!   person chose it for post-processing, and the server that got the audio
//!   where no provider is set up; never another provider where the server
//!   was to and the text is kept then (`ServerFallback::KeepText`). Only
//!   where a word list has a term and the speech model doesn't take them as
//!   vocabulary (Whisper does; [`crate::word_list_check::candidates`] finds
//!   nothing then).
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
pub mod sign;

pub use seats::{seat_of, Seat, SERVICE_COUNTRY};
pub use sign::{text_sign, Purpose, Receiver, SentText, TextSign};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::dictation_place::DictationPlace;
use crate::post_process_job::JobModel;
use crate::post_process_place::{
    place_for, stays_here, Place, ServerFallback, ServerPostProcessing,
};
use crate::proxy_bypass::{reach_of, Host, Reach};
use crate::settings::{
    AppSettings, PostProcessMode, PostProcessProvider, APPLE_INTELLIGENCE_PROVIDER_ID,
    LOCAL_MODEL_PROVIDER_ID,
};
use crate::sharplight_server::Endpoint;
use crate::word_list_check::Asker;
pub use crate::word_list_check::ServerSide;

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
    /// For the check of the word lists' names: the profile's provider from
    /// here, or the server, which may hand it on as its post-processing
    /// does.
    pub name_check: Option<TextTo>,
}

impl TextGoes {
    /// Whether any of the text leaves this computer.
    pub fn goes_out(&self) -> bool {
        self.post_processing.is_some() || self.name_check.is_some()
    }

    /// The way of the names' check where it goes through a server, which
    /// the sentences beside the choice of the provider and on the page
    /// Server name; `None` where it goes to the provider from here, or
    /// nowhere.
    pub fn name_check_through_server(&self) -> Option<&TextTo> {
        self.name_check
            .as_ref()
            .filter(|to| !matches!(to, TextTo::Provider { .. }))
    }
}

/// Which dictation is asked about, and whether its speech model takes the
/// word lists as vocabulary when it decodes (`takes_vocabulary`: Whisper;
/// `recognition::Loaded::takes_vocabulary`, for one as it would start now
/// the selected model's word, `ModelInfo::supports_vocabulary`): such a
/// model's text gets no check of the names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// One as it would start now, however it will end.
    Now { takes_vocabulary: bool },
    /// One that runs or ended: whether it post-processes.
    Running {
        post_process: bool,
        takes_vocabulary: bool,
    },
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
/// with the server in use as the dictation finds it (`server`: what it
/// offers for post-processing now, `None` without a server or a session
/// with it; whether it got the dictation's audio, for one as it would start
/// now whether its speech goes there, [`speech_at_server`]).
pub fn text_goes(settings: &AppSettings, server: &ServerSide, asked: Asked) -> TextGoes {
    // Whether it post-processes, and whether it may go without (the check
    // asks only then).
    let (post_processes, may_go_without, takes_vocabulary) = match asked {
        Asked::Running {
            post_process,
            takes_vocabulary,
        } => (post_process, !post_process, takes_vocabulary),
        Asked::Now { takes_vocabulary } => (
            settings.post_process_mode.allows(),
            settings.post_process_mode != PostProcessMode::Always,
            takes_vocabulary,
        ),
    };
    let offer = server.offer.as_ref();
    let post_processing = post_processes
        .then(|| post_processing_to(settings, offer))
        .flatten();
    // Whom the check asks is the check's own rule (`word_list_check::asker`);
    // it has something to ask only where a word list has a term and the
    // model didn't take them (`word_list_check::candidates`).
    let name_check = (may_go_without
        && !takes_vocabulary
        && !crate::word_lists::merged_vocabulary(settings).is_empty())
    .then(|| crate::word_list_check::asker(settings, false, server))
    .flatten()
    .and_then(|asker| match asker {
        Asker::Provider => set_up_provider(settings).map(|provider| TextTo::Provider { provider }),
        Asker::Server { name, model } => server_to(settings, &name, model),
    });
    TextGoes {
        post_processing,
        name_check,
    }
}

/// Where the text of a dictation with `settings` goes once the server was to
/// post-process it and didn't, and the profile's provider takes it from this
/// computer (`actions::on_server`'s `falls_back`): to that provider where it
/// is set up and doesn't run here, else nowhere.
pub fn fallen_back(settings: &AppSettings) -> TextGoes {
    TextGoes {
        post_processing: set_up_provider(settings).map(|provider| TextTo::Provider { provider }),
        name_check: None,
    }
}

/// Whether a dictation whose speech goes to `place` hands its audio to the
/// server in use.
pub fn speech_at_server(place: &DictationPlace) -> bool {
    matches!(
        place,
        DictationPlace::DanywhereServer | DictationPlace::Server { .. }
    )
}

/// The server named `name` as it gets a text for `model`: with a model of
/// its own, or to hand on to the profile's provider (`None` where that
/// provider runs on this computer, which no server is handed).
fn server_to(settings: &AppSettings, name: &str, model: JobModel) -> Option<TextTo> {
    let server = server_recipient(settings, name);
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

/// Where a dictation's post-processing sends its text, as the dictation's
/// post-processing decides it (`actions::post_process_dictation`,
/// `actions::on_server::attempt`).
fn post_processing_to(
    settings: &AppSettings,
    offer: Option<&crate::post_process_place::ServerOffer>,
) -> Option<TextTo> {
    let from_here = || set_up_provider(settings).map(|provider| TextTo::Provider { provider });
    match place_for(settings, offer.map(|offer| &offer.post_process)) {
        Place::Here => from_here(),
        // The way back, only where the user switched it on.
        Place::NoServer(_) => match settings.server_post_processing_fallback {
            ServerFallback::KeepText => None,
            ServerFallback::ProfileProvider => from_here(),
        },
        // The rule names the server only with its offer.
        Place::Server(model) => server_to(settings, &offer?.server, model),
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

/// Whom the line of the tray and the footer names as getting the text,
/// beside where the speech goes (`dictation_place`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LineRecipient {
    /// By this name: a provider's shown name, the host of an address of
    /// one's own, another server's name.
    Named { name: String },
    /// DanyWhere's own service.
    DanywhereService,
    /// The provider of this name, to whom DanyWhere's own service hands the
    /// text on.
    ViaDanywhereService { provider: String },
    /// The provider of this name, to whom the server `server` hands the
    /// text on.
    ViaServer { provider: String, server: String },
}

/// Whom the one line about a dictation names as getting its text, after
/// where its speech goes (`place`): nobody where the text stays here, so
/// the line is what it was; the server once where speech and text go to
/// it ("Both to the same server: one name"), and a provider it hands the
/// text on to by the provider's name alone; each recipient once.
pub fn line_recipients(place: &DictationPlace, text: &TextGoes) -> Vec<LineRecipient> {
    // Only one server is in use at a time: where the speech goes to a
    // server, a text for "the server" goes to that same one.
    let speech_at_server = speech_at_server(place);
    let mut once = Vec::new();
    for to in [&text.post_processing, &text.name_check]
        .into_iter()
        .flatten()
    {
        if let Some(recipient) = line_recipient(to, speech_at_server) {
            if !once.contains(&recipient) {
                once.push(recipient);
            }
        }
    }
    once
}

/// How the line names whom `to` gives the text; `None` for the server that
/// is named for the speech already (`speech_at_server`).
fn line_recipient(to: &TextTo, speech_at_server: bool) -> Option<LineRecipient> {
    let name_of = |recipient: &Recipient| match line_name(recipient) {
        LineRecipient::Named { name } => name,
        // Only DanyWhere's own service has no name of its own here.
        _ => String::new(),
    };
    match to {
        TextTo::Provider { provider } => Some(line_name(provider)),
        TextTo::Server { server } => (!speech_at_server).then(|| line_name(server)),
        TextTo::ServerOnTo { server, provider } => {
            let provider = name_of(provider);
            Some(match (speech_at_server, server) {
                (true, _) => LineRecipient::Named { name: provider },
                (false, Recipient::DanywhereService { .. }) => {
                    LineRecipient::ViaDanywhereService { provider }
                }
                (false, server) => LineRecipient::ViaServer {
                    provider,
                    server: name_of(server),
                },
            })
        }
    }
}

/// How the line names `recipient`.
fn line_name(recipient: &Recipient) -> LineRecipient {
    match recipient {
        Recipient::Provider { name, .. } | Recipient::Server { name } => {
            LineRecipient::Named { name: name.clone() }
        }
        Recipient::OwnAddress { host } => LineRecipient::Named { name: host.clone() },
        Recipient::DanywhereService { .. } => LineRecipient::DanywhereService,
    }
}
