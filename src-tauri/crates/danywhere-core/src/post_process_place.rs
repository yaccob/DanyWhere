//! DanyWhere: where a dictation is post-processed.
//!
//! As it comes, each profile's provider is asked from this computer. With a
//! DanyWhere server in use (`speech_server::server_in_use`: its address is
//! entered and the switch "Use Server" is on), or a Sharplight server
//! (`sharplight_server::sharplight_in_use`), which offers its chat models as
//! its own and hands nothing on, the application's setting
//! `server_post_processing` can hand the post-processing to it instead:
//! with a model of the server's own, or with the profile's provider, which
//! the server then asks with the profile's key. [`place`] decides for one
//! dictation, from the setting, from what the server offers right now and
//! from the profile's provider.
//!
//! The way back goes one way only, as for the recognition: from the server
//! to this computer, never from this computer to a server. And it is the
//! user's to allow (`server_post_processing_fallback`, user, 2026-12-08):
//! as it comes, a server that doesn't post-process leaves the dictation's
//! text as it was dictated, with a notice, and nothing goes to another
//! provider; only when the user switched it on does the profile's provider
//! take over from this computer, with a warning.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::failed_request::Reached;
use crate::post_process_failure::FailureReason;
use crate::post_process_job::{Job, JobDone, JobModel};
use crate::server_protocol::{ErrorCode, PostProcessOffer};
use crate::settings::{
    AppSettings, PostProcessApiFormat, PostProcessProvider, Secret, APPLE_INTELLIGENCE_PROVIDER_ID,
    LOCAL_MODEL_PROVIDER_ID,
};

/// The provider whose address the user enters: only this computer knows
/// where it is.
const CUSTOM_PROVIDER_ID: &str = "custom";

/// Who post-processes when a DanyWhere server is set (the application's
/// setting `server_post_processing`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServerPostProcessing {
    /// Each profile's provider, asked from this computer, as without a
    /// server.
    #[default]
    Off,
    /// A model of the server's own, by its id in the server's offer, for
    /// every profile.
    Model { id: String },
    /// Each profile's provider and model, asked by the server with the
    /// profile's key, which goes to the server with the dictation.
    Forward,
}

impl ServerPostProcessing {
    /// The setting as it is stored: a model's id without the spaces around
    /// it, and a model without an id is no model: as it comes.
    pub fn cleaned(self) -> Self {
        match self {
            Self::Model { id } => match id.trim() {
                "" => Self::Off,
                id => Self::Model { id: id.to_string() },
            },
            other => other,
        }
    }
}

/// What follows when the server was to post-process a dictation and didn't
/// (the application's setting `server_post_processing_fallback`).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, Type)]
#[serde(rename_all = "snake_case")]
pub enum ServerFallback {
    /// The dictation's text goes out as it was dictated, with a notice;
    /// nothing goes to another provider.
    #[default]
    KeepText,
    /// The profile's provider post-processes from this computer, with a
    /// warning.
    ProfileProvider,
}

/// Why the server doesn't post-process a dictation it was to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotOnServer {
    /// No session with the server is open.
    NoSession,
    /// The server doesn't offer the model the setting names.
    NotOffered,
    /// The server hands no job on to the profile's provider.
    NotForwarded,
}

/// Where one dictation is post-processed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// On this computer's way: the profile's provider, asked from here.
    Here,
    /// On the server, with this model.
    Server(JobModel),
    /// The server was to, and can't: [`ServerFallback`] says what follows.
    NoServer(NotOnServer),
}

/// A provider that only this computer can ask: a model it holds itself, a
/// sign-in whose tokens change, an address the user entered. Its
/// post-processing never goes through a server, whatever the setting says.
pub fn stays_here(provider: &PostProcessProvider) -> bool {
    provider.id == LOCAL_MODEL_PROVIDER_ID
        || provider.id == APPLE_INTELLIGENCE_PROVIDER_ID
        || provider.id == CUSTOM_PROVIDER_ID
        || provider.api_format == PostProcessApiFormat::Responses
}

/// Where a dictation is post-processed whose profile asks `provider` for
/// `model` with `api_key`: by the `setting` and by what the server offers
/// now (`offer`; `None`: no session with it is open).
pub fn place(
    setting: &ServerPostProcessing,
    offer: Option<&PostProcessOffer>,
    provider: &PostProcessProvider,
    model: &str,
    api_key: &str,
) -> Place {
    let (wanted, not_taken) = match setting {
        ServerPostProcessing::Off => return Place::Here,
        ServerPostProcessing::Model { id } => {
            (JobModel::Own { id: id.clone() }, NotOnServer::NotOffered)
        }
        ServerPostProcessing::Forward => {
            if stays_here(provider) {
                return Place::Here;
            }
            (
                JobModel::Forwarded {
                    provider: provider.id.clone(),
                    model: model.to_string(),
                    api_key: Secret::new(api_key),
                },
                NotOnServer::NotForwarded,
            )
        }
    };
    on_server(wanted, not_taken, offer)
}

/// The server with the model `wanted`, if it offers it now (`offer`;
/// `None`: no session with it is open); `not_taken` says why not when a
/// session is open.
fn on_server(wanted: JobModel, not_taken: NotOnServer, offer: Option<&PostProcessOffer>) -> Place {
    match offer {
        None => Place::NoServer(NotOnServer::NoSession),
        Some(offer) if offer.takes(&wanted) => Place::Server(wanted),
        Some(_) => Place::NoServer(not_taken),
    }
}

/// Where a dictation with `settings` (its profile's values over the
/// application's) is post-processed, by what the server offers now
/// (`offer`; `None`: no session with it is open): [`place`] for the
/// profile's provider, its model and its key.
///
/// A model of the server's own asks for none of the three: it takes the
/// post-processing of a profile that has no provider set up as well.
/// Handing on needs all three, and a profile that lacks one is
/// post-processed on this computer's way, which says what is missing.
/// Without a server in use (none entered, or the switch "Use Server" off),
/// every dictation is post-processed here.
pub fn place_for(settings: &AppSettings, offer: Option<&PostProcessOffer>) -> Place {
    if !server_set(settings) {
        return Place::Here;
    }
    match &settings.server_post_processing {
        ServerPostProcessing::Off => Place::Here,
        ServerPostProcessing::Model { id } => on_server(
            JobModel::Own { id: id.clone() },
            NotOnServer::NotOffered,
            offer,
        ),
        ServerPostProcessing::Forward => {
            let Some(provider) = settings.active_post_process_provider() else {
                return Place::Here;
            };
            let model = settings
                .post_process_models
                .get(&provider.id)
                .map_or("", |model| model.trim());
            let api_key = settings
                .post_process_api_keys
                .get(&provider.id)
                .map_or("", String::as_str);
            if model.is_empty() || api_key.trim().is_empty() {
                return Place::Here;
            }
            place(
                &ServerPostProcessing::Forward,
                offer,
                provider,
                model,
                api_key,
            )
        }
    }
}

/// Whether a dictation with `settings` is post-processed without any
/// provider of its profile: the application's setting names a model of the
/// server's own. Such a dictation has work for a post-processing, and a
/// context to build, also where its profile has no provider set up.
pub fn needs_no_provider(settings: &AppSettings) -> bool {
    server_set(settings)
        && matches!(
            settings.server_post_processing,
            ServerPostProcessing::Model { .. }
        )
}

/// One of DanyWhere's own models, the one that computes a dictation's
/// post-processing: what was measured of a model, and what it needs, goes
/// with the model that computes, not with the way the request takes there
/// (user, 2026-12-12, on 303: "dass das, was wir getestet haben, dann über
/// jeden Weg auch zur Verfügung steht").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnModel {
    /// The local model on this computer: the one the settings store for
    /// the local provider.
    Local,
    /// A model of a server's own, a DanyWhere server's or a Sharplight
    /// server's, by its id there.
    Server { id: String },
}

/// Which of DanyWhere's own models post-processes a dictation with
/// `settings` (its profile's values over the application's); `None` for a
/// provider's model: a cloud provider, Apple Intelligence, an address the
/// user entered, or a provider a server hands the job on to.
///
/// It goes by what the settings name, as [`place_for`] does without asking
/// the offer: a server in use that is to post-process with a model of its
/// own computes with that model, whatever the profile's provider is (a
/// tester signed in to DanyWhere's server keeps the factory's provider,
/// `openai`, and is post-processed by Gemma on the server). When the server
/// doesn't run it after all, the text stays as dictated as it comes
/// (`ServerFallback::KeepText`), so nothing computes with what was chosen
/// for the server's model; only with the way back switched on does the
/// profile's provider take it, with what was chosen for the server's model.
pub fn own_model(settings: &AppSettings) -> Option<OwnModel> {
    if server_set(settings) {
        if let ServerPostProcessing::Model { id } = &settings.server_post_processing {
            return Some(OwnModel::Server { id: id.clone() });
        }
    }
    // Handed on or asked from here, it is the profile's provider; this
    // computer's own model is never handed on (`stays_here`).
    (settings.post_process_provider_id == LOCAL_MODEL_PROVIDER_ID).then_some(OwnModel::Local)
}

/// Whether a dictation's post-processing with `settings` may start the
/// local model, whose start no time limit counts
/// (`llm_timeouts::LOCAL_START_LIMIT`): where it computes it
/// ([`own_model`]), and where the server's own model is chosen and the way
/// back from it (`ServerFallback::ProfileProvider`) goes to the profile's
/// provider, the local model.
pub fn may_start_local_model(settings: &AppSettings) -> bool {
    match own_model(settings) {
        Some(OwnModel::Local) => true,
        Some(OwnModel::Server { .. }) => {
            settings.server_post_processing_fallback == ServerFallback::ProfileProvider
                && settings.post_process_provider_id == LOCAL_MODEL_PROVIDER_ID
        }
        None => false,
    }
}

/// Whether a request to the provider `provider_id` goes to one of
/// DanyWhere's own models: the local model's helper (on this computer, and
/// at a DanyWhere server, which asks its own models as the local provider)
/// or a Sharplight server's chat model
/// (`sharplight_server::POST_PROCESS_PROVIDER_ID`). Such a model gets the
/// answer limit that grows with the dictation (`flow::answer_limit`): a
/// Sharplight server, asked for none, ends every answer at 1024 tokens
/// (measured 2026-12-12).
pub fn asks_own_model(provider_id: &str) -> bool {
    provider_id == LOCAL_MODEL_PROVIDER_ID
        || provider_id == crate::sharplight_server::POST_PROCESS_PROVIDER_ID
}

/// How long a dictation's post-processing waits for a session with a server
/// that is to post-process it and has none open: as long as a run of a
/// whole recording waits for one (user, 2026-12-08).
pub const SESSION_WAIT: Duration = Duration::from_secs(3);

/// Whether a dictation with `settings` waits for a session with the server
/// while none is open (the app just started, or the connection went): only
/// where the server is to post-process it, whatever it will offer then. A
/// dictation that is post-processed here in any case waits for nothing.
pub fn waits_for_session(settings: &AppSettings) -> bool {
    place_for(settings, None) == Place::NoServer(NotOnServer::NoSession)
}

/// Whether a server is in use at all, as the recognition asks it: a
/// DanyWhere server (`speech_server::server_in_use`: an address is entered
/// and the switch "Use Server" is on) or a Sharplight server
/// (`sharplight_server::sharplight_in_use`: that kind is chosen, its address
/// is set and the switch is on; user, 2026-12-11, 225 b). Without one the
/// setting `server_post_processing`, left from a server that was set once
/// or is switched off now, changes nothing: every dictation is
/// post-processed as without a server, and none fails for a server that
/// isn't there or isn't to be used.
pub(crate) fn server_set(settings: &AppSettings) -> bool {
    crate::speech_server::server_in_use(settings).is_some()
        || crate::sharplight_server::sharplight_in_use(settings).is_some()
}

/// What a server offers for post-processing while a session with it is
/// open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerOffer {
    /// The server's name, as its operator set it: what History says ran a
    /// post-processing.
    pub server: String,
    pub post_process: PostProcessOffer,
}

/// How far a job that ended as `answer` got: to the server, and to the
/// provider it was to hand the job on to (`None`: not known until the
/// server's run ends, a job lost after a session took it). A job the
/// server ran reached it, and one it handed on reached the provider as its
/// reason says; one it refused reached it and no provider; one not sent
/// reached nobody; one only this computer's time ran out for may have
/// reached both. A post-processing and the word lists' check read it alike.
pub fn reached_through_server(
    answer: &Result<crate::post_process_job::JobDone, ServerJobError>,
) -> (Reached, Option<Reached>) {
    match answer {
        Ok(_) => (Reached::Yes, Some(Reached::Yes)),
        Err(ServerJobError::Failed(reason) | ServerJobError::Unusable { reason, .. }) => {
            (Reached::Yes, Some(reason.reached()))
        }
        Err(ServerJobError::TimedOut) => (Reached::Maybe, Some(Reached::Maybe)),
        Err(ServerJobError::Refused(_)) => (Reached::Yes, Some(Reached::No)),
        Err(ServerJobError::NotSent(_)) => (Reached::No, Some(Reached::No)),
        Err(ServerJobError::Lost { sent: true }) => (Reached::Maybe, None),
        Err(ServerJobError::Lost { sent: false }) => (Reached::No, Some(Reached::No)),
    }
}

/// Why a server gave a job no text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerJobError {
    /// The server didn't take the job, or couldn't run it.
    Refused(ErrorCode),
    /// The app didn't send the job, because the server would refuse it with
    /// this code (too large for what the server takes): nothing left this
    /// computer. History keeps the difference.
    NotSent(ErrorCode),
    /// No session with the server took the job, or the session ended before
    /// the answer. `sent`: a session was handed the job, so it may have
    /// left this computer, and run and cost at the server; `false` only
    /// where nothing went out for certain. History keeps it.
    Lost { sent: bool },
    /// The job ran on the server and its post-processing failed: the
    /// model's or its provider's doing, as it would be from this computer.
    Failed(FailureReason),
    /// No answer within the job's time.
    TimedOut,
    /// The job ran and its model answered with what couldn't be used
    /// without losing text (`llm_request::read_answer`): a failed
    /// post-processing as [`Self::Failed`] is, and what came back, for
    /// History (`FailedRequest::answer`). Only where the answer comes back
    /// to this computer: a Sharplight server's chat model, which the app
    /// asks through the flow; a DanyWhere server's protocol carries no
    /// answer of a job that failed.
    Unusable {
        reason: FailureReason,
        answer: UnusableAnswer,
    },
}

/// An answer that couldn't be used ([`ServerJobError::Unusable`]). Its
/// `Debug` gives its length only, so no log line holds the model's words.
#[derive(Clone, PartialEq, Eq)]
pub struct UnusableAnswer(String);

impl UnusableAnswer {
    pub fn new(answer: &str) -> Self {
        Self(answer.to_string())
    }

    /// What came back, whole.
    pub fn text(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for UnusableAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "UnusableAnswer({} chars)", self.0.chars().count())
    }
}

impl ServerJobError {
    /// The server's own doing, not the post-processing's: only then does
    /// [`ServerFallback`] say what follows. A post-processing that ran and
    /// failed has failed, and one that ran out of time has used up the
    /// dictation's time, wherever it ran.
    pub fn is_the_servers(&self) -> bool {
        matches!(
            self,
            Self::Refused(_) | Self::NotSent(_) | Self::Lost { .. }
        )
    }
}

/// A DanyWhere server as the app post-processes with it: the port the
/// session's client implements.
pub trait ServerPostProcess: Send + Sync {
    /// What the server post-processes with now; `None` while no session
    /// with it is open. Cheap: every post-processing asks.
    fn offer(&self) -> Option<ServerOffer>;

    /// [`offer`](Self::offer), once a session is open. Where a server is
    /// set and no session with it is open, waits for one, `wait` at most,
    /// and has the server dialled meanwhile, as a run of a whole recording
    /// does; `None` when none came in that time, and at once where no
    /// server is set: none will come.
    fn offer_within(
        &self,
        wait: Duration,
    ) -> Pin<Box<dyn Future<Output = Option<ServerOffer>> + Send + '_>>;

    /// Hands `job` for `model` to the server and waits for its answer, at
    /// most `limit`. A caller that stops waiting (drops the future) drops
    /// the job at the server too. A job whose session is lost is not sent
    /// again: it would run, and with a provider cost, twice.
    fn run(
        &self,
        model: JobModel,
        job: Job,
        limit: Duration,
    ) -> Pin<Box<dyn Future<Output = Result<JobDone, ServerJobError>> + Send + '_>>;

    /// Lets `model` read ahead what `job` begins with, before its dictation
    /// has ended. Nobody waits for it, and nothing comes back.
    fn warm(&self, model: JobModel, job: Job);
}

/// A server for the tests of whoever post-processes through one.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex, PoisonError};

    #[derive(Default)]
    struct Known {
        offer: Option<ServerOffer>,
        /// The session that opens as soon as someone waits for one.
        coming: Option<ServerOffer>,
        /// How long each wait for a session was given.
        waits: Vec<Duration>,
        answers: VecDeque<Result<JobDone, ServerJobError>>,
        ran: Vec<(JobModel, Job, Duration)>,
        warmed: Vec<(JobModel, Job)>,
        /// It takes every job and never answers.
        silent: bool,
    }

    /// A server that a test opens and loses, and that answers what the test
    /// scripted, in turn. As it comes, no session with it is open.
    #[derive(Clone, Default)]
    pub struct FakeServer(Arc<Mutex<Known>>);

    impl FakeServer {
        fn known(&self) -> std::sync::MutexGuard<'_, Known> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// A session is open with the server named `server`; it offers
        /// `post_process`.
        pub fn connected(&self, server: &str, post_process: PostProcessOffer) {
            self.known().offer = Some(ServerOffer {
                server: server.to_string(),
                post_process,
            });
        }

        /// No session is open (any more).
        pub fn gone(&self) {
            self.known().offer = None;
        }

        /// No session is open yet; one opens as soon as someone waits for
        /// it, with the server named `server`, which offers `post_process`.
        pub fn comes(&self, server: &str, post_process: PostProcessOffer) {
            self.known().coming = Some(ServerOffer {
                server: server.to_string(),
                post_process,
            });
        }

        /// How long each wait for a session was given, in order. Asking
        /// while a session is open is no wait.
        pub fn waits(&self) -> Vec<Duration> {
            self.known().waits.clone()
        }

        /// The next job gets `answer`.
        pub fn answers(&self, answer: Result<JobDone, ServerJobError>) {
            self.known().answers.push_back(answer);
        }

        /// Every job handed over, with its model and its limit, in order.
        pub fn ran(&self) -> Vec<(JobModel, Job, Duration)> {
            self.known().ran.clone()
        }

        /// Every warm-up, in order.
        pub fn warmed(&self) -> Vec<(JobModel, Job)> {
            self.known().warmed.clone()
        }

        /// From now on it takes every job and never answers.
        pub fn silent(&self) {
            self.known().silent = true;
        }
    }

    impl ServerPostProcess for FakeServer {
        fn offer(&self) -> Option<ServerOffer> {
            self.known().offer.clone()
        }

        fn offer_within(
            &self,
            wait: Duration,
        ) -> Pin<Box<dyn Future<Output = Option<ServerOffer>> + Send + '_>> {
            let offer = {
                let mut known = self.known();
                if known.offer.is_none() {
                    known.waits.push(wait);
                    known.offer = known.coming.take();
                }
                known.offer.clone()
            };
            Box::pin(async move { offer })
        }

        fn run(
            &self,
            model: JobModel,
            job: Job,
            limit: Duration,
        ) -> Pin<Box<dyn Future<Output = Result<JobDone, ServerJobError>> + Send + '_>> {
            let (answer, silent) = {
                let mut known = self.known();
                known.ran.push((model, job, limit));
                let silent = known.silent;
                // A job nobody scripted an answer for is handed over, and
                // its session ends before the answer.
                let answer = known
                    .answers
                    .pop_front()
                    .unwrap_or(Err(ServerJobError::Lost { sent: true }));
                (answer, silent)
            };
            Box::pin(async move {
                if silent {
                    std::future::pending::<()>().await;
                }
                answer
            })
        }

        fn warm(&self, model: JobModel, job: Job) {
            self.known().warmed.push((model, job));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_protocol::OfferedLlm;
    use crate::settings::get_default_settings;

    #[test]
    fn only_what_the_server_did_itself_asks_for_the_way_back() {
        // Whether or not the job went out.
        assert!(ServerJobError::Lost { sent: true }.is_the_servers());
        assert!(ServerJobError::Lost { sent: false }.is_the_servers());
        // The server's limit kept the job here: its doing as well.
        assert!(ServerJobError::NotSent(ErrorCode::RequestTooLarge).is_the_servers());
        for code in [
            ErrorCode::UnknownModel,
            ErrorCode::NotForwarded,
            ErrorCode::QueueFull,
            ErrorCode::UnmetRequirement,
            ErrorCode::RequestTooLarge,
            ErrorCode::EngineFailed,
            ErrorCode::TooManyOperations,
            ErrorCode::Unknown,
        ] {
            assert!(ServerJobError::Refused(code).is_the_servers(), "{code:?}");
        }
        // A post-processing that ran has failed like any other, and one out
        // of time has no time left for another.
        for reason in [
            FailureReason::KeyRefused,
            FailureReason::NoCredit,
            FailureReason::EmptyReply,
            FailureReason::ImplausibleReply,
            FailureReason::Timeout,
        ] {
            assert!(!ServerJobError::Failed(reason).is_the_servers());
        }
        assert!(!ServerJobError::TimedOut.is_the_servers());
    }

    #[test]
    fn the_fake_server_answers_in_turn_and_keeps_what_it_was_handed() {
        use crate::runtime::block_on;
        let server = testing::FakeServer::default();
        assert_eq!(server.offer(), None);
        server.connected("trooper-frankfurt", offer());
        assert_eq!(
            server.offer(),
            Some(ServerOffer {
                server: "trooper-frankfurt".to_string(),
                post_process: offer()
            })
        );
        let model = JobModel::Own {
            id: "gemma-4-12b".to_string(),
        };
        let job = Job {
            text: "heute ist ein schöner tag".to_string(),
            ..Job::default()
        };
        let done = JobDone {
            text: "Heute ist ein schöner Tag.".to_string(),
            ..JobDone::default()
        };
        server.answers(Ok(done.clone()));
        let limit = Duration::from_secs(60);
        assert_eq!(
            block_on(server.run(model.clone(), job.clone(), limit)),
            Ok(done)
        );
        // Nothing scripted: the job is handed over, and no session answers.
        assert_eq!(
            block_on(server.run(model.clone(), job.clone(), limit)),
            Err(ServerJobError::Lost { sent: true })
        );
        assert_eq!(server.ran().len(), 2);
        assert_eq!(server.ran()[0], (model.clone(), job.clone(), limit));
        server.warm(model.clone(), job.clone());
        assert_eq!(server.warmed(), vec![(model, job)]);
        server.gone();
        assert_eq!(server.offer(), None);
    }

    /// The factory's provider with `id`. The two that only some computers
    /// have (this computer's own model, Apple Intelligence) are made here
    /// where the factory of the computer the tests run on leaves them out.
    fn provider(id: &str) -> PostProcessProvider {
        get_default_settings()
            .post_process_providers
            .into_iter()
            .find(|provider| provider.id == id)
            .unwrap_or_else(|| {
                assert!(
                    [LOCAL_MODEL_PROVIDER_ID, APPLE_INTELLIGENCE_PROVIDER_ID].contains(&id),
                    "the factory has no provider {id}"
                );
                PostProcessProvider {
                    id: id.to_string(),
                    label: id.to_string(),
                    base_url: "http://127.0.0.1:0/v1".to_string(),
                    allow_base_url_edit: false,
                    models_endpoint: None,
                    supports_structured_output: true,
                    api_format: PostProcessApiFormat::OpenAi,
                }
            })
    }

    fn offer() -> PostProcessOffer {
        PostProcessOffer {
            models: vec![OfferedLlm {
                id: "gemma-4-12b".to_string(),
            }],
            forwards: vec!["anthropic".to_string(), "openai".to_string()],
            queue: 8,
            request_bytes: 262_144,
            knows: PostProcessOffer::known_requirements(),
        }
    }

    fn own(id: &str) -> ServerPostProcessing {
        ServerPostProcessing::Model { id: id.to_string() }
    }

    /// The factory's settings with a DanyWhere server's address entered.
    fn with_a_server_set() -> AppSettings {
        let mut settings = get_default_settings();
        settings.server_address = "wss://server.example:8443".to_string();
        settings
    }

    #[test]
    fn without_a_server_set_the_setting_changes_nothing() {
        // The setting is left from a server that was set once: no server,
        // so every dictation is post-processed as without one, and none
        // fails for a server that isn't there.
        let offer = offer();
        for setting in [own("gemma-4-12b"), ServerPostProcessing::Forward] {
            let mut settings = dictation(setting, "anthropic", "claude", "sk-key");
            for address in ["", "   "] {
                settings.server_address = address.to_string();
                assert_eq!(place_for(&settings, None), Place::Here, "{address:?}");
                // Nor with an offer left from a session that is about to end.
                assert_eq!(
                    place_for(&settings, Some(&offer)),
                    Place::Here,
                    "{address:?}"
                );
                assert!(!needs_no_provider(&settings), "{address:?}");
            }
        }
    }

    // The switch "Use Server" of the page Server
    // (`speech_server::server_in_use`).
    #[test]
    fn with_the_server_switched_off_the_setting_changes_nothing() {
        // The address, the key and the setting stay stored; no server is
        // in use, so every dictation is post-processed as without one, and
        // none fails for a server the user switched off.
        let offer = offer();
        for setting in [own("gemma-4-12b"), ServerPostProcessing::Forward] {
            let mut settings = dictation(setting.clone(), "anthropic", "claude", "sk-key");
            settings.server_enabled = false;
            // The link has no target then, so no session is open.
            assert_eq!(place_for(&settings, None), Place::Here, "{setting:?}");
            // Nor with an offer left from a session that is about to end.
            assert_eq!(
                place_for(&settings, Some(&offer)),
                Place::Here,
                "{setting:?}"
            );
            assert!(!needs_no_provider(&settings), "{setting:?}");

            // Switched on again, the setting counts as it did.
            settings.server_enabled = true;
            assert!(
                matches!(place_for(&settings, Some(&offer)), Place::Server(_)),
                "{setting:?}"
            );
            assert_eq!(
                place_for(&settings, None),
                Place::NoServer(NotOnServer::NoSession),
                "{setting:?}"
            );
        }
    }

    /// The factory's settings with the Sharplight server chosen: its
    /// factory address, the switch "Use Server" on as it comes.
    fn with_a_sharplight_server() -> AppSettings {
        let mut settings = get_default_settings();
        settings.server_kind = crate::sharplight_server::ServerKind::Sharplight;
        settings
    }

    /// What a Sharplight server offers: its chat model, nothing handed on.
    fn sharplight_offer() -> PostProcessOffer {
        PostProcessOffer {
            models: vec![OfferedLlm {
                id: "gemma-4-12b".to_string(),
            }],
            ..PostProcessOffer::default()
        }
    }

    // User, 2026-12-11, 225 b: post-processing through the signed-in
    // Sharplight server, as through a DanyWhere server.
    #[test]
    fn a_sharplight_server_post_processes_with_its_own_model_as_a_danywhere_server_does() {
        let mut settings = with_a_sharplight_server();
        settings.server_post_processing = own("gemma-4-12b");
        assert!(crate::sharplight_server::sharplight_in_use(&settings).is_some());
        assert_eq!(
            place_for(&settings, Some(&sharplight_offer())),
            Place::Server(JobModel::Own {
                id: "gemma-4-12b".to_string()
            })
        );
        // Not reached, or not signed in: no offer, as without a session.
        assert_eq!(
            place_for(&settings, None),
            Place::NoServer(NotOnServer::NoSession)
        );
        assert!(waits_for_session(&settings));
        // The server's model asks for no provider of the profile's.
        assert!(needs_no_provider(&settings));
        // A model it doesn't list is none it runs.
        settings.server_post_processing = own("qwen-3.5-9b");
        assert_eq!(
            place_for(&settings, Some(&sharplight_offer())),
            Place::NoServer(NotOnServer::NotOffered)
        );
    }

    #[test]
    fn a_sharplight_server_hands_nothing_on() {
        let mut settings = dictation(
            ServerPostProcessing::Forward,
            "anthropic",
            "claude",
            "sk-key",
        );
        settings.server_kind = crate::sharplight_server::ServerKind::Sharplight;
        assert_eq!(
            place_for(&settings, Some(&sharplight_offer())),
            Place::NoServer(NotOnServer::NotForwarded)
        );
    }

    #[test]
    fn a_sharplight_server_switched_off_or_without_an_address_changes_nothing() {
        let offer = sharplight_offer();
        let mut settings = with_a_sharplight_server();
        settings.server_post_processing = own("gemma-4-12b");
        settings.server_enabled = false;
        assert_eq!(place_for(&settings, Some(&offer)), Place::Here);
        assert!(!needs_no_provider(&settings));
        assert!(!waits_for_session(&settings));
        settings.server_enabled = true;
        settings.sharplight_address = "  ".to_string();
        assert_eq!(place_for(&settings, Some(&offer)), Place::Here);
        assert!(!needs_no_provider(&settings));
        // The DanyWhere server's address left from before counts for
        // nothing while the kind is Sharplight's.
        settings.server_address = "wss://server.example:8443".to_string();
        assert_eq!(place_for(&settings, Some(&offer)), Place::Here);
    }

    #[test]
    fn a_setting_is_stored_without_the_spaces_around_its_model_and_never_without_one() {
        assert_eq!(
            ServerPostProcessing::Model {
                id: "  gemma-4-12b ".to_string()
            }
            .cleaned(),
            own("gemma-4-12b")
        );
        // No model named: as it comes.
        for id in ["", "   "] {
            assert_eq!(
                ServerPostProcessing::Model { id: id.to_string() }.cleaned(),
                ServerPostProcessing::Off
            );
        }
        assert_eq!(
            ServerPostProcessing::Off.cleaned(),
            ServerPostProcessing::Off
        );
        assert_eq!(
            ServerPostProcessing::Forward.cleaned(),
            ServerPostProcessing::Forward
        );
    }

    /// A dictation's settings: its profile asks the provider `id` for
    /// `model` with `api_key`, and the application's setting is `setting`.
    fn dictation(
        setting: ServerPostProcessing,
        id: &str,
        model: &str,
        api_key: &str,
    ) -> AppSettings {
        let mut settings = with_a_server_set();
        if settings.post_process_provider(id).is_none() {
            settings.post_process_providers.push(provider(id));
        }
        settings.post_process_provider_id = id.to_string();
        settings
            .post_process_models
            .insert(id.to_string(), model.to_string());
        settings
            .post_process_api_keys
            .insert(id.to_string(), api_key.to_string());
        settings.server_post_processing = setting;
        settings
    }

    // User, 2026-12-12, on 303: what was measured goes with the model
    // that computes, on every way to it.
    #[test]
    fn the_model_that_computes_is_the_server_s_own_whatever_the_profile_s_provider() {
        let server_model = || {
            Some(OwnModel::Server {
                id: "gemma-4-26b-a4b".to_string(),
            })
        };
        // A tester signed in to the Sharplight server keeps the factory's
        // provider and is post-processed by the server's model.
        let mut sharplight = with_a_sharplight_server();
        assert_ne!(sharplight.post_process_provider_id, LOCAL_MODEL_PROVIDER_ID);
        sharplight.server_post_processing = own("gemma-4-26b-a4b");
        assert_eq!(own_model(&sharplight), server_model());
        // A DanyWhere server's own model, with any provider of the
        // profile's, this computer's own model included.
        for provider in ["openai", "anthropic", LOCAL_MODEL_PROVIDER_ID] {
            let settings = dictation(own("gemma-4-26b-a4b"), provider, "m", "sk-key");
            assert_eq!(own_model(&settings), server_model(), "{provider}");
        }
        // With the server switched off, the profile's provider computes.
        let mut off = dictation(own("gemma-4-26b-a4b"), LOCAL_MODEL_PROVIDER_ID, "m", "");
        off.server_enabled = false;
        assert_eq!(own_model(&off), Some(OwnModel::Local));
        off.post_process_provider_id = "openai".to_string();
        assert_eq!(own_model(&off), None);
        sharplight.server_enabled = false;
        assert_eq!(own_model(&sharplight), None);
    }

    #[test]
    fn a_provider_s_model_is_none_of_danywhere_s_own() {
        // Handed on by the server, or asked from here.
        for setting in [ServerPostProcessing::Forward, ServerPostProcessing::Off] {
            for provider in [
                "openai",
                "anthropic",
                "openrouter",
                APPLE_INTELLIGENCE_PROVIDER_ID,
            ] {
                let settings = dictation(setting.clone(), provider, "m", "sk-key");
                assert_eq!(own_model(&settings), None, "{setting:?} {provider}");
            }
            // This computer's own model is never handed on.
            let settings = dictation(setting.clone(), LOCAL_MODEL_PROVIDER_ID, "m", "");
            assert_eq!(own_model(&settings), Some(OwnModel::Local), "{setting:?}");
        }
        // Without a server, as before: only the local provider.
        let mut settings = get_default_settings();
        settings.post_process_provider_id = LOCAL_MODEL_PROVIDER_ID.to_string();
        assert_eq!(own_model(&settings), Some(OwnModel::Local));
        settings.post_process_provider_id = "openai".to_string();
        assert_eq!(own_model(&settings), None);
    }

    #[test]
    fn a_dictation_s_settings_say_where_it_is_post_processed() {
        let offer = offer();
        // As it comes: here, whatever the server offers.
        let off = dictation(ServerPostProcessing::Off, "anthropic", "claude", "sk-key");
        assert_eq!(place_for(&off, Some(&offer)), Place::Here);
        assert_eq!(place_for(&off, None), Place::Here);

        // The server's own model, by the setting alone.
        let gemma = dictation(own("gemma-4-12b"), "anthropic", "claude", "sk-key");
        assert_eq!(
            place_for(&gemma, Some(&offer)),
            Place::Server(JobModel::Own {
                id: "gemma-4-12b".to_string()
            })
        );
        assert_eq!(
            place_for(&gemma, None),
            Place::NoServer(NotOnServer::NoSession)
        );
        let other = dictation(own("qwen-3.5-9b"), "anthropic", "claude", "sk-key");
        assert_eq!(
            place_for(&other, Some(&offer)),
            Place::NoServer(NotOnServer::NotOffered)
        );

        // The profile's provider, handed on with its model and its key.
        let forward = dictation(
            ServerPostProcessing::Forward,
            "anthropic",
            "claude",
            "sk-key",
        );
        assert_eq!(
            place_for(&forward, Some(&offer)),
            Place::Server(JobModel::Forwarded {
                provider: "anthropic".to_string(),
                model: "claude".to_string(),
                api_key: Secret::new("sk-key"),
            })
        );
        assert_eq!(
            place_for(&forward, None),
            Place::NoServer(NotOnServer::NoSession)
        );
        // A provider the server hands nothing on to.
        let groq = dictation(ServerPostProcessing::Forward, "groq", "llama", "gsk-key");
        assert_eq!(
            place_for(&groq, Some(&offer)),
            Place::NoServer(NotOnServer::NotForwarded)
        );
        // A provider only this computer can ask stays here.
        let custom = dictation(ServerPostProcessing::Forward, "custom", "a-model", "");
        assert_eq!(place_for(&custom, Some(&offer)), Place::Here);
    }

    #[test]
    fn the_servers_own_model_takes_a_profile_that_has_no_provider_set_up() {
        let offer = offer();
        // A new installation: a provider without a model and without a key.
        let mut fresh = with_a_server_set();
        fresh.server_post_processing = own("gemma-4-12b");
        assert_eq!(
            place_for(&fresh, Some(&offer)),
            Place::Server(JobModel::Own {
                id: "gemma-4-12b".to_string()
            })
        );
        // No provider chosen at all.
        fresh.post_process_provider_id = "no-such-provider".to_string();
        assert_eq!(
            place_for(&fresh, Some(&offer)),
            Place::Server(JobModel::Own {
                id: "gemma-4-12b".to_string()
            })
        );
    }

    #[test]
    fn only_a_model_of_the_servers_own_needs_no_provider() {
        let mut settings = with_a_server_set();
        assert!(!needs_no_provider(&settings));
        settings.server_post_processing = ServerPostProcessing::Forward;
        assert!(!needs_no_provider(&settings));
        settings.server_post_processing = own("gemma-4-12b");
        assert!(needs_no_provider(&settings));
    }

    // Waiting for a session (user, 2026-12-08: as the recognition does).
    #[test]
    fn a_dictation_waits_for_a_session_only_where_the_server_is_to_post_process_it() {
        // As long as a run of a whole recording waits for one.
        assert_eq!(SESSION_WAIT, Duration::from_secs(3));

        // The server's own model, or the profile's provider handed on: the
        // server is to post-process, so a session is worth the wait.
        let gemma = dictation(own("gemma-4-12b"), "anthropic", "claude", "sk-key");
        assert!(waits_for_session(&gemma));
        let forward = dictation(
            ServerPostProcessing::Forward,
            "anthropic",
            "claude",
            "sk-key",
        );
        assert!(waits_for_session(&forward));
        // Also for a profile that has no provider set up: the server's own
        // model asks for none.
        let mut fresh = with_a_server_set();
        fresh.server_post_processing = own("gemma-4-12b");
        assert!(waits_for_session(&fresh));

        // Post-processed here in any case: nobody waits.
        let off = dictation(ServerPostProcessing::Off, "anthropic", "claude", "sk-key");
        assert!(!waits_for_session(&off));
        let custom = dictation(ServerPostProcessing::Forward, "custom", "a-model", "");
        assert!(!waits_for_session(&custom));
        let no_key = dictation(ServerPostProcessing::Forward, "anthropic", "claude", "  ");
        assert!(!waits_for_session(&no_key));
        // No server in use: none entered, or the switch "Use Server" off.
        for setting in [own("gemma-4-12b"), ServerPostProcessing::Forward] {
            let mut unset = dictation(setting.clone(), "anthropic", "claude", "sk-key");
            unset.server_address = String::new();
            assert!(!waits_for_session(&unset), "{setting:?}");
            let mut switched_off = dictation(setting.clone(), "anthropic", "claude", "sk-key");
            switched_off.server_enabled = false;
            assert!(!waits_for_session(&switched_off), "{setting:?}");
        }
    }

    #[test]
    fn the_fake_server_opens_the_session_that_is_coming_for_whoever_waits() {
        use crate::runtime::block_on;
        let wait = Duration::from_secs(3);
        // Nothing is coming: the wait is in vain, and counted.
        let server = testing::FakeServer::default();
        assert_eq!(block_on(server.offer_within(wait)), None);
        assert_eq!(server.waits(), vec![wait]);
        // A session is coming: it opens for whoever waits, and stays open.
        server.comes("trooper-frankfurt", offer());
        assert_eq!(server.offer(), None);
        let opened = Some(ServerOffer {
            server: "trooper-frankfurt".to_string(),
            post_process: offer(),
        });
        assert_eq!(block_on(server.offer_within(wait)), opened);
        assert_eq!(server.offer(), opened);
        assert_eq!(server.waits(), vec![wait, wait]);
        // With a session open nobody waits.
        assert_eq!(block_on(server.offer_within(wait)), opened);
        assert_eq!(server.waits(), vec![wait, wait]);
    }

    #[test]
    fn handing_on_a_profile_that_lacks_its_provider_model_or_key_stays_here() {
        let offer = offer();
        // This computer's way says what is missing; nothing is handed on.
        let no_key = dictation(ServerPostProcessing::Forward, "anthropic", "claude", "  ");
        assert_eq!(place_for(&no_key, Some(&offer)), Place::Here);
        let no_model = dictation(ServerPostProcessing::Forward, "anthropic", " ", "sk-key");
        assert_eq!(place_for(&no_model, Some(&offer)), Place::Here);
        let mut no_provider = dictation(
            ServerPostProcessing::Forward,
            "anthropic",
            "claude",
            "sk-key",
        );
        no_provider.post_process_provider_id = "no-such-provider".to_string();
        assert_eq!(place_for(&no_provider, Some(&offer)), Place::Here);
        // Nor without a session: the profile's own way fails as it would.
        assert_eq!(place_for(&no_key, None), Place::Here);
    }

    #[test]
    fn as_it_comes_every_dictation_is_post_processed_from_this_computer() {
        assert_eq!(ServerPostProcessing::default(), ServerPostProcessing::Off);
        assert_eq!(ServerFallback::default(), ServerFallback::KeepText);
        let settings = get_default_settings();
        assert_eq!(settings.server_post_processing, ServerPostProcessing::Off);
        assert_eq!(
            settings.server_post_processing_fallback,
            ServerFallback::KeepText
        );
        for offer in [None, Some(&offer())] {
            for id in ["anthropic", "openai", LOCAL_MODEL_PROVIDER_ID, "custom"] {
                assert_eq!(
                    place(
                        &ServerPostProcessing::Off,
                        offer,
                        &provider(id),
                        "a-model",
                        "sk-key"
                    ),
                    Place::Here,
                    "{id}"
                );
            }
        }
    }

    #[test]
    fn a_model_of_the_servers_own_takes_every_profile_s_post_processing() {
        // Whatever the profile's provider is: the setting names the model.
        for id in [
            "anthropic",
            "openai",
            LOCAL_MODEL_PROVIDER_ID,
            APPLE_INTELLIGENCE_PROVIDER_ID,
            "custom",
        ] {
            assert_eq!(
                place(
                    &own("gemma-4-12b"),
                    Some(&offer()),
                    &provider(id),
                    "a-model",
                    "sk-key"
                ),
                Place::Server(JobModel::Own {
                    id: "gemma-4-12b".to_string()
                }),
                "{id}"
            );
        }
    }

    #[test]
    fn a_model_the_server_does_not_offer_now_is_no_place_and_never_another_model() {
        assert_eq!(
            place(
                &own("gemma-4-e4b"),
                Some(&offer()),
                &provider("anthropic"),
                "a-model",
                "sk-key"
            ),
            Place::NoServer(NotOnServer::NotOffered)
        );
        // A provider's id is no model of the server's own.
        assert_eq!(
            place(
                &own("anthropic"),
                Some(&offer()),
                &provider("anthropic"),
                "a-model",
                "sk-key"
            ),
            Place::NoServer(NotOnServer::NotOffered)
        );
        assert_eq!(
            place(
                &own("gemma-4-12b"),
                Some(&PostProcessOffer::default()),
                &provider("anthropic"),
                "a-model",
                "sk-key"
            ),
            Place::NoServer(NotOnServer::NotOffered)
        );
    }

    #[test]
    fn without_a_session_the_server_is_no_place() {
        for setting in [own("gemma-4-12b"), ServerPostProcessing::Forward] {
            assert_eq!(
                place(&setting, None, &provider("anthropic"), "a-model", "sk-key"),
                Place::NoServer(NotOnServer::NoSession),
                "{setting:?}"
            );
        }
    }

    #[test]
    fn the_profile_s_provider_goes_through_the_server_with_its_model_and_key() {
        assert_eq!(
            place(
                &ServerPostProcessing::Forward,
                Some(&offer()),
                &provider("anthropic"),
                "claude-haiku-5-5",
                "sk-ant-secret"
            ),
            Place::Server(JobModel::Forwarded {
                provider: "anthropic".to_string(),
                model: "claude-haiku-5-5".to_string(),
                api_key: Secret::new("sk-ant-secret"),
            })
        );
        // A provider the server doesn't forward to, and a server that
        // forwards none.
        assert_eq!(
            place(
                &ServerPostProcessing::Forward,
                Some(&offer()),
                &provider("groq"),
                "a-model",
                "gsk-key"
            ),
            Place::NoServer(NotOnServer::NotForwarded)
        );
        let none = PostProcessOffer {
            forwards: Vec::new(),
            ..offer()
        };
        assert_eq!(
            place(
                &ServerPostProcessing::Forward,
                Some(&none),
                &provider("anthropic"),
                "a-model",
                "sk-key"
            ),
            Place::NoServer(NotOnServer::NotForwarded)
        );
    }

    #[test]
    fn what_only_this_computer_can_ask_is_never_forwarded() {
        // A model this computer holds, a sign-in whose tokens change, an
        // address the user entered: with or without a session, and even
        // when a server claims to forward to it.
        let stays = [
            provider(LOCAL_MODEL_PROVIDER_ID),
            provider(APPLE_INTELLIGENCE_PROVIDER_ID),
            provider("custom"),
            provider("chatgpt"),
        ];
        assert_eq!(stays[3].api_format, PostProcessApiFormat::Responses);
        let claims_all = PostProcessOffer {
            forwards: stays.iter().map(|provider| provider.id.clone()).collect(),
            ..offer()
        };
        // And nothing else of the factory's stays: every other provider has
        // an address the server knows and a key of its own.
        let others: Vec<String> = get_default_settings()
            .post_process_providers
            .into_iter()
            .filter(stays_here)
            .map(|provider| provider.id)
            .filter(|id| !stays.iter().any(|provider| &provider.id == id))
            .collect();
        assert_eq!(others, Vec::<String>::new());
        for provider in &stays {
            assert!(stays_here(provider), "{}", provider.id);
            for offer in [None, Some(&claims_all)] {
                assert_eq!(
                    place(
                        &ServerPostProcessing::Forward,
                        offer,
                        provider,
                        "a-model",
                        "sk-key"
                    ),
                    Place::Here,
                    "{}",
                    provider.id
                );
            }
        }
        // A provider with a key of its own is not one of them.
        for id in ["anthropic", "openai", "openrouter", "groq"] {
            assert!(!stays_here(&provider(id)), "{id}");
        }
    }

    #[test]
    fn the_settings_are_stored_by_their_names() {
        let stored = |setting: &ServerPostProcessing| serde_json::to_value(setting).unwrap();
        assert_eq!(
            stored(&ServerPostProcessing::Off),
            serde_json::json!({"kind": "off"})
        );
        assert_eq!(
            stored(&own("gemma-4-12b")),
            serde_json::json!({"kind": "model", "id": "gemma-4-12b"})
        );
        assert_eq!(
            stored(&ServerPostProcessing::Forward),
            serde_json::json!({"kind": "forward"})
        );
        assert_eq!(
            serde_json::to_value(ServerFallback::KeepText).unwrap(),
            "keep_text"
        );
        assert_eq!(
            serde_json::to_value(ServerFallback::ProfileProvider).unwrap(),
            "profile_provider"
        );
        // Settings stored before these two existed read as they come.
        let mut older = serde_json::to_value(get_default_settings()).unwrap();
        let fields = older.as_object_mut().unwrap();
        assert!(fields.remove("server_post_processing").is_some());
        assert!(fields.remove("server_post_processing_fallback").is_some());
        let read: crate::settings::AppSettings = serde_json::from_value(older).unwrap();
        assert_eq!(read.server_post_processing, ServerPostProcessing::Off);
        assert_eq!(
            read.server_post_processing_fallback,
            ServerFallback::KeepText
        );
    }
}
