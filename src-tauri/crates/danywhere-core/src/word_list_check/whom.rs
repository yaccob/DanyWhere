//! DanyWhere: whom the word list check of a transcript asks ([`whom`]), by
//! one rule for every way to a transcript and the page Word Lists.

use std::sync::atomic::{AtomicBool, Ordering};

use log::{debug, info};
use serde::Serialize;
use specta::Type;

use crate::history_versions::StepServer;
use crate::post_process_job::JobModel;
use crate::post_process_place::{Place, ServerFallback, ServerOffer, ServerPostProcessing};
use crate::settings::{AppSettings, APPLE_INTELLIGENCE_PROVIDER_ID};

/// Logged once per run of the app: the check doesn't run with Apple
/// Intelligence.
static APPLE_INTELLIGENCE_LOGGED: AtomicBool = AtomicBool::new(false);

/// Whom the check of a transcript asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asker {
    /// The profile's post-processing provider, asked from this computer
    /// (`check`).
    Provider,
    /// The server in use, over the way its post-processing takes there
    /// (`check_on_server`), with `model`; `name` as its operator set it.
    Server { name: String, model: JobModel },
}

/// What the check knows of the server in use, for one transcript.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerSide {
    /// What the server post-processes with now; `None` while no session
    /// with it is open, or without a server.
    pub offer: Option<ServerOffer>,
    /// The server wrote the whole transcript. A server that got only a
    /// part of the audio (a piece of a long dictation this computer wrote
    /// the rest of, or the live preview alone) never had the text, and
    /// doesn't count.
    pub heard_there: bool,
    /// The server lets nobody in until the person signs in or is let in
    /// (`server_dictation::shut_out`): nothing goes to it then, and no
    /// session comes within a dictation's wait for one.
    pub shut_out: bool,
}

impl ServerSide {
    /// The server as it offers `offer` now, for a transcript whose
    /// transcription says `server` of it: it heard the transcript only
    /// where it wrote every piece of it (`ServerPart::Ran`, which
    /// `StepServer::of_runs` gives only then).
    pub fn of(offer: Option<ServerOffer>, server: Option<&StepServer>) -> Self {
        Self {
            offer,
            heard_there: server
                .is_some_and(|server| server.part == crate::history_versions::ServerPart::Ran),
            shut_out: false,
        }
    }

    /// What the server offers now, where it says it knows the check
    /// (`server_protocol::NAME_CHECK`): a DanyWhere server of an older
    /// build doesn't, and would refuse the job only after it got the text.
    fn checking_offer(&self) -> Option<&ServerOffer> {
        self.offer
            .as_ref()
            .filter(|offer| offer.post_process.knows(crate::server_protocol::NAME_CHECK))
    }
}

/// Whom the check of a transcript with `settings` asks, or why nobody
/// ([`whom`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Whom {
    Asks(Asker),
    /// The profile never post-processes: nothing of its dictations goes to
    /// a model (variant b, 2026-11-26).
    Never,
    /// The profile's provider can't take the request (Apple Intelligence),
    /// and no server can.
    Unsupported {
        provider_id: String,
    },
    /// Nobody is set up: no provider ready, and no server that may be asked.
    Missing,
    /// The server that was to post-process the dictation is of an older
    /// build that doesn't know the check, and the person keeps the text
    /// where the server can't, so the provider ready beside it isn't
    /// asked either: updating the server, or allowing the way back
    /// (`ServerFallback::ProfileProvider`), lets the check run.
    ServerCantCheck {
        name: String,
    },
}

/// [`Whom`] as the page Word Lists shows it: never a key, and a server by
/// its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CheckAsks {
    /// The profile's provider, by its id in the settings.
    Provider { provider_id: String },
    /// The server in use, by its name; `own_service`: DanyWhere's own
    /// (`dictation_place::own_service`), which the page names as such;
    /// `provider_id`: the profile's provider the server hands the
    /// dictation on to, with the profile's key, by its id in the settings;
    /// `None` for a model of the server's own.
    Server {
        name: String,
        own_service: bool,
        provider_id: Option<String>,
    },
    /// The scope never post-processes: nothing goes to a model.
    Never,
    /// The scope's provider can't take the request (Apple Intelligence),
    /// and no server may be asked.
    Unsupported { provider_id: String },
    /// Nobody is set up who may be asked.
    Missing,
    /// The server `name` can't take the check (an older build), and the
    /// person keeps the text where it can't: the profile's provider
    /// `provider_id`, ready, would be asked once they allow the way back.
    ServerCantCheck { name: String, provider_id: String },
}

impl From<&Whom> for CheckAsks {
    fn from(whom: &Whom) -> Self {
        match whom {
            Whom::Asks(Asker::Provider) => Self::Provider {
                provider_id: String::new(),
            },
            Whom::Asks(Asker::Server { name, model }) => Self::Server {
                name: name.clone(),
                own_service: false,
                provider_id: match model {
                    JobModel::Own { .. } => None,
                    JobModel::Forwarded { provider, .. } => Some(provider.clone()),
                },
            },
            Whom::Never => Self::Never,
            Whom::Unsupported { provider_id } => Self::Unsupported {
                provider_id: provider_id.clone(),
            },
            Whom::Missing => Self::Missing,
            Whom::ServerCantCheck { name } => Self::ServerCantCheck {
                name: name.clone(),
                provider_id: String::new(),
            },
        }
    }
}

impl CheckAsks {
    /// Whom the check of a transcript with `settings` asks, said for the
    /// page: [`whom`] with the provider's id filled in.
    pub fn of(settings: &AppSettings, server: &ServerSide) -> Self {
        match CheckAsks::from(&whom(settings, server)) {
            Self::Provider { .. } => Self::Provider {
                provider_id: settings.post_process_provider_id.clone(),
            },
            Self::Server {
                name, provider_id, ..
            } => Self::Server {
                name,
                own_service: crate::dictation_place::own_service(settings),
                provider_id,
            },
            Self::ServerCantCheck { name, .. } => Self::ServerCantCheck {
                name,
                provider_id: settings.post_process_provider_id.clone(),
            },
            other => other,
        }
    }
}

/// Whom the check of a transcript with `settings` asks, whether the
/// switch is on or not, by one rule for every way there and the page Word
/// Lists (user, 2026-12-15: somebody new on DanyWhere's service has no
/// provider of their own, and the service's language model checks the
/// names):
///
/// 1. Nobody where the profile never post-processes.
/// 2. The server that would post-process the dictation
///    (`post_process_place::place_for`), where it wrote the whole
///    transcript already or the person chose it for post-processing
///    (`server_post_process_choice::chosen_by_person`, or handing on to the
///    profile's provider, which only the person sets): a dictation
///    transcribed here, all or in part, goes to a server the app chose by
///    itself for nothing that wasn't post-processed. Only a server that
///    says it knows the check (`ServerSide::checking_offer`); an older
///    one leaves it to the provider by 3, where the person allows the way
///    back, else to nobody ([`Whom::ServerCantCheck`] where the provider
///    is ready, so the page Word Lists says why and what helps).
/// 3. The profile's provider, asked from here, where it is ready
///    (`post_process_setup::post_process_ready`) and isn't Apple
///    Intelligence; not where the server was to post-process the
///    dictation (by 2.) and can't, or can't take the check (an older
///    build), and the person keeps the text then
///    (`ServerFallback::KeepText`), which lets nothing go to another
///    provider. A server the app chose by itself that is out of reach
///    leaves the check where it would go with the server there: to the
///    provider.
/// 4. The server that wrote the transcript, with the model it
///    post-processes with as it comes
///    (`server_post_process_choice::preferred_model`).
pub fn whom(settings: &AppSettings, server: &ServerSide) -> Whom {
    if !settings.post_process_mode.allows() {
        return Whom::Never;
    }
    let offer = server.offer.as_ref();
    let checking = server.checking_offer();
    let place =
        crate::post_process_place::place_for(settings, offer.map(|offer| &offer.post_process));
    let chosen = crate::server_post_process_choice::chosen_by_person(settings)
        || settings.server_post_processing == ServerPostProcessing::Forward;
    let server_was_to = server.heard_there || chosen;
    let mut provider_allowed = true;
    // The server was to post-process and is there, but of a build that
    // doesn't know the check.
    let too_old =
        server_was_to && matches!(place, Place::Server(_)) && offer.is_some() && checking.is_none();
    match place {
        Place::Server(model) if server_was_to && checking.is_some() => {
            return Whom::Asks(Asker::Server {
                name: offer.map(|offer| offer.server.clone()).unwrap_or_default(),
                model,
            });
        }
        // A server that was to post-process and can't take the check (an
        // older build) is as one out of reach: the person's fallback says
        // whether the provider may have the text.
        Place::Server(_) | Place::NoServer(_) if server_was_to => {
            provider_allowed =
                settings.server_post_processing_fallback == ServerFallback::ProfileProvider;
        }
        Place::Server(_) | Place::NoServer(_) | Place::Here => {}
    }
    let provider = provider_state(settings);
    if provider_allowed && provider.is_none() {
        return Whom::Asks(Asker::Provider);
    }
    // The provider is ready and kept out by the person's fallback alone:
    // the page says so, and what helps.
    if too_old && provider.is_none() {
        return Whom::ServerCantCheck {
            name: offer.map(|offer| offer.server.clone()).unwrap_or_default(),
        };
    }
    if server.heard_there {
        if let Some(offer) = checking {
            if let Some(id) =
                crate::server_post_process_choice::preferred_model(&offer.post_process)
            {
                return Whom::Asks(Asker::Server {
                    name: offer.server.clone(),
                    model: JobModel::Own { id: id.to_string() },
                });
            }
        }
    }
    match provider {
        Some(why) if provider_allowed => why,
        _ => Whom::Missing,
    }
}

/// Whether the profile's provider can take the check: `None` where it can,
/// else why not (Apple Intelligence, or nothing set up: no provider, no
/// model, no access; review of 2026-11-27, N6: before post-processing is
/// set up nothing leaves the computer).
fn provider_state(settings: &AppSettings) -> Option<Whom> {
    let Some(provider) = settings.active_post_process_provider() else {
        debug!("The word list check has no provider");
        return Some(Whom::Missing);
    };
    if provider.id == APPLE_INTELLIGENCE_PROVIDER_ID {
        if !APPLE_INTELLIGENCE_LOGGED.swap(true, Ordering::Relaxed) {
            info!(
                "No word list check with Apple Intelligence for now: it is asked through its own \
                 interface, not a chat request"
            );
        }
        return Some(Whom::Unsupported {
            provider_id: provider.id.clone(),
        });
    }
    // A blank id for DanyWhere's own model stands for the suggested one
    // (`post_process_setup::lacks_model`).
    let model = settings
        .post_process_models
        .get(&provider.id)
        .map(String::as_str)
        .unwrap_or_default();
    if crate::post_process_setup::lacks_model(&provider.id, model) {
        debug!(
            "The word list check's provider '{}' has no model",
            provider.id
        );
        return Some(Whom::Missing);
    }
    let readiness = crate::post_process_setup::post_process_ready(settings);
    if readiness != crate::post_process_setup::Readiness::Ready {
        debug!(
            "The word list check's provider '{}' is not set up ({readiness:?})",
            provider.id
        );
        return Some(Whom::Missing);
    }
    None
}

/// Whom a transcript with `settings` has checked: nobody unless the switch
/// is on and the transcript is not post-processed (`post_process`;
/// post-processing gets the terms, never the candidates), else [`whom`].
pub fn asker(settings: &AppSettings, post_process: bool, server: &ServerSide) -> Option<Asker> {
    if !settings.word_list_llm_check || post_process {
        return None;
    }
    asker_where_checked(settings, server)
}

/// [`asker`] of a transcript whose names are checked.
pub fn asker_where_checked(settings: &AppSettings, server: &ServerSide) -> Option<Asker> {
    match whom(settings, server) {
        Whom::Asks(asker) => Some(asker),
        Whom::ServerCantCheck { .. } => {
            info!(
                "No word list check: the server is of an older build that doesn't know it, and \
                 the text is kept where the server can't take a job"
            );
            None
        }
        _ => None,
    }
}
