//! DanyWhere: where a dictation's words go, the one rule every line and
//! sentence about it asks, so that the tray, the footer and every page say
//! the same and none of them says "here" while text goes out: whether its
//! text leaves this computer, to whom and for what.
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
//!   profile's provider takes it from here. A server with no session open
//!   right now still gets the text where a session comes within the
//!   dictation's wait for it (`post_process_place::waits_for_session`,
//!   `SESSION_WAIT`), so it is named, unless the server lets nobody in
//!   until the person signs in or is let in ([`ServerSide::shut_out`]):
//!   then nothing goes to it, unlike a server away for a moment. Wherever
//!   the server is to post-process, the provider of the way back is kept
//!   beside it ([`TextGoes::post_processing_fallback`]), since the server
//!   may fail or refuse the job; the line leaves it to the sentence one
//!   sees when pointing at it ([`line_fallback`]), since that provider gets
//!   the text only where the server can't. Nothing goes where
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
//! here: nothing is said of it. An address in the local network leaves
//! this computer, and is said as such; one that can't be read is never
//! taken for this computer.
//!
//! Whether a dictation post-processes is known for one that runs
//! ([`Asked::Running`], from its start's plan or its end's snapshot); for one
//! as it would start now ([`Asked::Now`]) it may wherever the profile's mode
//! isn't "Never", since any end, an instruction shortcut or the command
//! line's `--toggle-post-process` may ask for it; and it may get the check
//! wherever the mode isn't "Always", or, in a workflow a person changed,
//! wherever an end of it has the step "Check names": "on request" where the
//! end of an ordinary press hasn't ([`TextGoes::name_check_on_request`]).
//! The line never says "here" while text
//! may go out. With "On Request", where the end an ordinary press of the
//! first start shortcut takes (`end_keys::expected_end`) doesn't
//! post-process, the text goes only when asked
//! ([`TextGoes::post_processing_on_request`]), and the line says so.
//!
//! Who gets the text is named by [`Recipient`]: a provider with the country
//! of its company's seat where that can be said ([`seat_of`], kept by hand
//! in `words_go/seats.rs`), DanyWhere's own service with the country its
//! server stands in ([`SERVICE_COUNTRY`]), any other server by its name.

mod seats;
pub mod sign;

pub use seats::{seat_of, Seat, SERVICE_COUNTRY};
pub use sign::{text_sign, Purpose, Receiver, SentText, TextSign};

use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::dictation_place::DictationPlace;
use crate::post_process_job::JobModel;
use crate::post_process_place::{
    place_for, stays_here, NotOnServer, Place, ServerFallback, ServerPostProcessing,
};
use crate::proxy_bypass::Reach;
use crate::settings::{
    AppSettings, PostProcessMode, PostProcessProvider, APPLE_INTELLIGENCE_PROVIDER_ID,
    LOCAL_MODEL_PROVIDER_ID,
};
use crate::word_list_check::Asker;
pub use crate::word_list_check::ServerSide;
use crate::workflow::stored::check_names::End;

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
    /// this computer: its host, since that is all DanyWhere knows of it,
    /// and whether it lies in the local network
    /// (`proxy_bypass::Reach::LocalNetwork`).
    OwnAddress { host: String, local_network: bool },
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
    /// For post-processing where the server `post_processing` names fails
    /// or refuses the job, or no session with it comes in time: the
    /// profile's provider, asked from here, only with the way back
    /// switched on (`ServerFallback::ProfileProvider`).
    pub post_processing_fallback: Option<TextTo>,
    /// For a dictation as it would start now: whether it post-processes
    /// only when asked ("On Request", and an ordinary end doesn't), so the
    /// text goes for post-processing only then.
    pub post_processing_on_request: bool,
    /// For the check of the word lists' names: the profile's provider from
    /// here, or the server, which may hand it on as its post-processing
    /// does.
    pub name_check: Option<TextTo>,
    /// For a dictation as it would start now: whether the end an ordinary
    /// press takes doesn't check the names and another one does (the step
    /// "Check names" of a workflow a person changed), so the text goes for
    /// the check only when that end is taken.
    pub name_check_on_request: bool,
}

impl TextGoes {
    /// Whether any of the text leaves this computer.
    pub fn goes_out(&self) -> bool {
        self.post_processing.is_some()
            || self.post_processing_fallback.is_some()
            || self.name_check.is_some()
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
        // Read as the request reads it (`proxy_bypass::with_url_host`). An
        // address that can't be read is never taken for this computer: it
        // is named as the provider, without a host.
        return match crate::proxy_bypass::host_and_reach_of_url(&provider.base_url) {
            Some((_, Reach::ThisComputer)) => None,
            Some((host, reach)) => Some(Recipient::OwnAddress {
                host,
                local_network: reach == Reach::LocalNetwork,
            }),
            None => Some(Recipient::Provider {
                id: provider.id.clone(),
                name: provider.label.clone(),
                seat: Seat::Unknown,
            }),
        };
    }
    Some(Recipient::Provider {
        id: provider.id.clone(),
        name: provider.label.clone(),
        seat: seat_of(&provider.id),
    })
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
    let (post_processing, post_processing_fallback) = if post_processes {
        let way = post_processing_to(settings, offer, server.shut_out, || {
            set_up_provider(settings)
        });
        (way.to, way.fallback)
    } else {
        (None, None)
    };
    let post_processing_on_request = matches!(asked, Asked::Now { .. })
        && post_processing.is_some()
        && settings.post_process_mode == PostProcessMode::WithInstructionKey
        && !ordinary_end_post_processes(settings);
    // Whom the check asks is the check's own rule (`word_list_check::asker`);
    // it has something to ask only where a word list has a term and the
    // model didn't take them (`word_list_check::candidates`).
    let checks = names_checked(settings, asked, may_go_without);
    let name_check = (checks != NamesChecked::No
        && !takes_vocabulary
        && !crate::word_lists::merged_vocabulary(settings).is_empty())
    .then(|| crate::word_list_check::asker_where_checked(settings, server))
    .flatten()
    .and_then(|asker| match asker {
        Asker::Provider => set_up_provider(settings).map(|provider| TextTo::Provider { provider }),
        Asker::Server { name, model } => server_to(settings, &name, model),
    });
    TextGoes {
        post_processing,
        post_processing_fallback,
        post_processing_on_request,
        name_check_on_request: name_check.is_some() && checks == NamesChecked::AtAnotherEnd,
        name_check,
    }
}

/// Whether the names of a dictation [`text_goes`] is asked about are
/// checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NamesChecked {
    No,
    Yes,
    /// Not where it ends as an ordinary press ends it, but at another end.
    AtAnotherEnd,
}

/// Whether the names of a dictation with `settings` are checked, by the one
/// rule (`word_list_check::names_checked`): one that runs as its settings
/// say, which carry its end's answer ([`with_end_s_check`]); one as it
/// would start now by the switch, where it may go without post-processing
/// (`may_go_without`), or by the ends of a workflow a person changed.
fn names_checked(settings: &AppSettings, asked: Asked, may_go_without: bool) -> NamesChecked {
    use crate::workflow::stored::check_names::{at_any_end, MadeBy};
    let by_switch = if may_go_without && settings.word_list_llm_check {
        NamesChecked::Yes
    } else {
        NamesChecked::No
    };
    if matches!(asked, Asked::Running { .. }) {
        return by_switch;
    }
    let values = crate::profiles::ProfileValues::from_settings(settings);
    match at_any_end(&values, &MadeBy::of(settings)) {
        None => by_switch,
        Some(false) => NamesChecked::No,
        Some(true) => {
            let end = crate::end_keys::expected_end(&values, &ordinary_start(&values));
            if with_end_s_check(settings, End::Id(&end.id)).word_list_llm_check {
                NamesChecked::Yes
            } else {
                NamesChecked::AtAnotherEnd
            }
        }
    }
}

/// `settings`, a dictation's, saying whether the end `end` it is expected
/// to take checks the names of the word lists (`word_list_llm_check`), as
/// its snapshot says it once it ended (`dictation_snapshot::build`): what
/// the overlay's sign asks about ([`sign::text_of_run`]).
pub fn with_end_s_check<'a>(settings: &'a AppSettings, end: End<'_>) -> Cow<'a, AppSettings> {
    // A dictation's start asks before its microphone opens: nothing is
    // worked out where the lists' workflow shows the switch.
    if !crate::workflow::stored::check_names::is_changed(settings.workflow.as_ref()) {
        return Cow::Borrowed(settings);
    }
    let values = crate::profiles::ProfileValues::from_settings(settings);
    let step = crate::dictation_snapshot::names_step(settings, &values, end, false, None);
    let checks = crate::word_list_check::names_checked(step, settings.word_list_llm_check);
    if checks == settings.word_list_llm_check {
        return Cow::Borrowed(settings);
    }
    let mut settings = settings.clone();
    settings.word_list_llm_check = checks;
    Cow::Owned(settings)
}

/// Where the text of a dictation with `settings` goes once the server was to
/// post-process it and didn't, and the profile's provider takes it from this
/// computer (`actions::on_server`'s `falls_back`): to that provider where it
/// is set up and doesn't run here, else nowhere.
pub fn fallen_back(settings: &AppSettings) -> TextGoes {
    TextGoes {
        post_processing: set_up_provider(settings).map(|provider| TextTo::Provider { provider }),
        name_check: None,
        ..TextGoes::default()
    }
}

/// Whether a dictation started by an ordinary press of the first start
/// shortcut, or else held with the first hold shortcut, post-processes by
/// the end it is expected to take (`end_keys::expected_end`, as its start
/// plans it, `dictation_start`).
fn ordinary_end_post_processes(settings: &AppSettings) -> bool {
    let values = crate::profiles::ProfileValues::from_settings(settings);
    crate::end_keys::expected_end(&values, &ordinary_start(&values)).post_processes
}

/// The binding an ordinary dictation with `values` starts under: the first
/// start shortcut's, else the first hold shortcut's.
fn ordinary_start(values: &crate::profiles::ProfileValues) -> String {
    match (values.start_keys.first(), values.hold_keys.first()) {
        (Some(start), _) => crate::start_keys::start_binding_id(&start.id),
        (None, Some(hold)) => crate::start_keys::hold_binding_id(&hold.id),
        (None, None) => String::new(),
    }
}

/// What the sentence below the choice of the provider says (the page Post
/// Process and the setup) of a dictation that post-processes with
/// `settings` (the page's scope's values, with the provider the page
/// shows), with what the server in use offers now (`offer`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PostProcessGoes {
    /// Who gets the text: the provider from here, or the server instead of
    /// it, with a model of its own or handing it on; `None`: it stays on
    /// this computer.
    pub to: Option<TextTo>,
    /// Where `to` is the server: the provider this computer asks when the
    /// server can't, only with the way back switched on and where that
    /// provider leaves this computer.
    pub fallback: Option<TextTo>,
    /// Where `to` is `None` because the server was to post-process and
    /// can't now, and nobody takes its place: that the dictation isn't
    /// post-processed now, and why; `None` where `to` names somebody, or
    /// the text stays because a provider on this computer post-processes it.
    pub not_now: Option<NotPostProcessed>,
}

/// Why a dictation the server was to post-process isn't post-processed
/// now: the server can't take it, and the way back is off or has no
/// provider set up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NotPostProcessed {
    /// The server doesn't offer the model the setting names
    /// (`NotOnServer::NotOffered`).
    NotOffered { server: Recipient },
    /// The server hands no job on to the profile's provider
    /// (`NotOnServer::NotForwarded`).
    NotHandedOn { server: Recipient },
    /// The server lets nobody in until the person signs in or is let in
    /// (`ServerSide::shut_out`).
    ShutOut { server: Recipient },
}

/// Where post-processing with `settings` sends a dictation's text, by the
/// same rule as the line ([`text_goes`]), for the provider the page shows
/// whether or not it is set up yet: the sentence says where the text will
/// go once it is.
pub fn post_process_goes(
    settings: &AppSettings,
    offer: Option<&crate::post_process_place::ServerOffer>,
    shut_out: bool,
) -> PostProcessGoes {
    let way = post_processing_to(settings, offer, shut_out, || {
        provider_recipient(settings.active_post_process_provider()?)
    });
    PostProcessGoes {
        not_now: way.not_now.filter(|_| way.to.is_none()),
        to: way.to,
        fallback: way.fallback,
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
    server_gets(settings, name, matches!(model, JobModel::Own { .. }))
}

/// [`server_to`] by whether the server post-processes with a model of its
/// own (`own_model`) or hands the job on.
fn server_gets(settings: &AppSettings, name: &str, own_model: bool) -> Option<TextTo> {
    let server = server_recipient(settings, name);
    if own_model {
        return Some(TextTo::Server { server });
    }
    let provider = settings
        .active_post_process_provider()
        .and_then(provider_recipient)?;
    Some(TextTo::ServerOnTo { server, provider })
}

/// Where a dictation's post-processing sends its text ([`post_processing_to`]).
struct PostProcessingWay {
    /// Who gets it.
    to: Option<TextTo>,
    /// Whom this computer asks where the server named in `to` can't.
    fallback: Option<TextTo>,
    /// Why the server, which was to post-process, can't now; `to` names
    /// the way back then, where there is one.
    not_now: Option<NotPostProcessed>,
}

/// Where a dictation's post-processing sends its text, as the dictation's
/// post-processing decides it (`actions::post_process_dictation`,
/// `actions::on_server::attempt`), and whom this computer asks where the
/// server doesn't (the way back); `provider` is the profile's provider as
/// a recipient where it is asked from here. A server that lets nobody in
/// until the person signs in or is let in (`shut_out`) gets nothing, also
/// where an offer of it is still known: no session comes within the
/// dictation's wait, and the way back is all that may run.
fn post_processing_to(
    settings: &AppSettings,
    offer: Option<&crate::post_process_place::ServerOffer>,
    shut_out: bool,
    provider: impl Fn() -> Option<Recipient>,
) -> PostProcessingWay {
    let from_here = || provider().map(|provider| TextTo::Provider { provider });
    let way_back = || match settings.server_post_processing_fallback {
        ServerFallback::KeepText => None,
        ServerFallback::ProfileProvider => from_here(),
    };
    let way = |to, fallback, not_now| PostProcessingWay {
        to,
        fallback,
        not_now,
    };
    let server_named = |offer: Option<&crate::post_process_place::ServerOffer>| {
        let name = offer.map_or_else(
            || server_name_without_offer(settings),
            |offer| offer.server.clone(),
        );
        server_recipient(settings, &name)
    };
    let place = place_for(settings, offer.map(|offer| &offer.post_process));
    if shut_out && place != Place::Here {
        return way(
            way_back(),
            None,
            Some(NotPostProcessed::ShutOut {
                server: server_named(offer),
            }),
        );
    }
    match place {
        Place::Here => way(from_here(), None, None),
        // No session open now: the dictation waits for one
        // (`actions::on_server::attempt`, `SESSION_WAIT`), and the text goes
        // to the server once it comes; the way back where it doesn't.
        Place::NoServer(NotOnServer::NoSession) => {
            let own_model = match &settings.server_post_processing {
                ServerPostProcessing::Model { .. } => true,
                ServerPostProcessing::Forward => false,
                ServerPostProcessing::Off => return way(from_here(), None, None),
            };
            let name = server_name_without_offer(settings);
            way(server_gets(settings, &name, own_model), way_back(), None)
        }
        // A session is open and the server doesn't take the job: nothing
        // goes to it, and the way back is all that may run.
        Place::NoServer(why) => {
            let server = server_named(offer);
            let not_now = match why {
                NotOnServer::NotForwarded => NotPostProcessed::NotHandedOn { server },
                _ => NotPostProcessed::NotOffered { server },
            };
            way(way_back(), None, Some(not_now))
        }
        // The server may fail or refuse the job: the way back beside it.
        Place::Server(model) => match offer {
            Some(offer) => way(server_to(settings, &offer.server, model), way_back(), None),
            // The rule names the server only with its offer.
            None => way(None, None, None),
        },
    }
}

/// The server in use by what the settings say of it, where no session
/// tells its name: the host of its address.
fn server_name_without_offer(settings: &AppSettings) -> String {
    let address = crate::sharplight_server::sharplight_in_use(settings)
        .or_else(|| crate::speech_server::server_in_use(settings).map(|(address, _)| address))
        .unwrap_or_default();
    url::Url::parse(address.trim())
        .ok()
        .and_then(|url| {
            url.host_str()
                .map(|host| host.trim_end_matches('.').to_string())
        })
        .unwrap_or_default()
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
    /// A post-processing provider by its shown name, which a sentence puts
    /// in the quotation marks of its language.
    Provider { name: String },
    /// By this name: the host of an address of one's own, another server's
    /// name.
    Named { name: String },
    /// DanyWhere's own service.
    DanywhereService,
    /// The provider of this name, to whom DanyWhere's own service hands the
    /// text on.
    ViaDanywhereService { provider: String },
    /// The provider of this name, to whom the server `server` hands the
    /// text on.
    ViaServer { provider: String, server: String },
    /// `to`, only for a dictation that asks for post-processing ("On
    /// Request", [`TextGoes::post_processing_on_request`]).
    OnRequest { to: Box<LineRecipient> },
}

/// Whom the one line about a dictation names as getting its text, after
/// where its speech goes (`place`): nobody where the text stays here, so
/// the line is what it was; the server once where speech and text go to it,
/// since naming it twice would read as two servers, and a provider it hands
/// the text on to by the provider's name alone; the provider of the way
/// back, which gets the text only where the server can't, only while the
/// server is out of reach (else [`line_fallback`]); each recipient once, and "on request" only where it
/// gets nothing otherwise.
pub fn line_recipients(place: &DictationPlace, text: &TextGoes) -> Vec<LineRecipient> {
    // Only one server is in use at a time: where the speech goes to a
    // server, a text for "the server" goes to that same one.
    let speech_at_server = speech_at_server(place);
    let on_request = text.post_processing_on_request;
    let mut once: Vec<(LineRecipient, bool)> = Vec::new();
    // The way back is no recipient the line names while the server is there:
    // it gets the text only where the server can't, which the sentence one
    // sees when pointing at the line adds ([`line_fallback`]). With no
    // session open it most likely gets it, so the line names both.
    let server_away = matches!(
        place,
        DictationPlace::LocalServerDown { .. } | DictationPlace::WaitsInHistory { .. }
    );
    let way_back = text
        .post_processing_fallback
        .clone()
        .filter(|_| server_away);
    for (to, on_request) in [
        (&text.post_processing, on_request),
        (&way_back, on_request),
        (&text.name_check, text.name_check_on_request),
    ] {
        let Some(recipient) = to
            .as_ref()
            .and_then(|to| line_recipient(to, speech_at_server))
        else {
            continue;
        };
        match once.iter_mut().find(|(named, _)| *named == recipient) {
            Some((_, only_on_request)) => *only_on_request &= on_request,
            None => once.push((recipient, on_request)),
        }
    }
    once.into_iter()
        .map(|(recipient, on_request)| {
            if on_request {
                LineRecipient::OnRequest {
                    to: Box::new(recipient),
                }
            } else {
                recipient
            }
        })
        .collect()
}

/// Whom the sentence one sees when pointing at the line adds as getting
/// the text where the server can't (the way back), which the line itself
/// doesn't name; `None` where there is none or the line names it already.
pub fn line_fallback(place: &DictationPlace, text: &TextGoes) -> Option<LineRecipient> {
    let back = line_recipient(
        text.post_processing_fallback.as_ref()?,
        speech_at_server(place),
    )?;
    let named = line_recipients(place, text);
    let already = |recipient: &LineRecipient| {
        named.iter().any(|named| {
            named == recipient
                || matches!(named, LineRecipient::OnRequest { to } if **to == *recipient)
        })
    };
    if already(&back) {
        return None;
    }
    Some(if text.post_processing_on_request {
        LineRecipient::OnRequest { to: Box::new(back) }
    } else {
        back
    })
}

/// How the line names whom `to` gives the text; `None` for the server that
/// is named for the speech already (`speech_at_server`).
fn line_recipient(to: &TextTo, speech_at_server: bool) -> Option<LineRecipient> {
    let name_of = |recipient: &Recipient| match line_name(recipient) {
        LineRecipient::Provider { name } | LineRecipient::Named { name } => name,
        // Only DanyWhere's own service has no name of its own here.
        _ => String::new(),
    };
    match to {
        TextTo::Provider { provider } => Some(line_name(provider)),
        TextTo::Server { server } => (!speech_at_server).then(|| line_name(server)),
        TextTo::ServerOnTo { server, provider } => {
            let provider = name_of(provider);
            Some(match (speech_at_server, server) {
                (true, _) => LineRecipient::Provider { name: provider },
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
        Recipient::Provider { name, .. } => LineRecipient::Provider { name: name.clone() },
        Recipient::Server { name } => LineRecipient::Named { name: name.clone() },
        Recipient::OwnAddress { host, .. } => LineRecipient::Named { name: host.clone() },
        Recipient::DanywhereService { .. } => LineRecipient::DanywhereService,
    }
}
