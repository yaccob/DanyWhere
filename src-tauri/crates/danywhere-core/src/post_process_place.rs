//! DanyWhere: where a dictation is post-processed.
//!
//! As it comes, each profile's provider is asked from this computer. With a
//! DanyWhere server set (`speech_server`), the application's setting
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

use crate::post_process_failure::FailureReason;
use crate::post_process_job::{Job, JobDone, JobModel};
use crate::server_protocol::{ErrorCode, PostProcessOffer};
use crate::settings::{
    PostProcessApiFormat, PostProcessProvider, Secret, APPLE_INTELLIGENCE_PROVIDER_ID,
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
    match offer {
        None => Place::NoServer(NotOnServer::NoSession),
        Some(offer) if offer.takes(&wanted) => Place::Server(wanted),
        Some(_) => Place::NoServer(not_taken),
    }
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

/// Why a server gave a job no text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerJobError {
    /// The server didn't take the job, or couldn't run it.
    Refused(ErrorCode),
    /// No session with the server, or it ended before the answer.
    Lost,
    /// The job ran on the server and its post-processing failed: the
    /// model's or its provider's doing, as it would be from this computer.
    Failed(FailureReason),
    /// No answer within the job's time.
    TimedOut,
}

impl ServerJobError {
    /// The server's own doing, not the post-processing's: only then does
    /// [`ServerFallback`] say what follows. A post-processing that ran and
    /// failed has failed, and one that ran out of time has used up the
    /// dictation's time, wherever it ran.
    pub fn is_the_servers(&self) -> bool {
        matches!(self, Self::Refused(_) | Self::Lost)
    }
}

/// A DanyWhere server as the app post-processes with it: the port the
/// session's client implements.
pub trait ServerPostProcess: Send + Sync {
    /// What the server post-processes with now; `None` while no session
    /// with it is open. Cheap: every post-processing asks.
    fn offer(&self) -> Option<ServerOffer>;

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
        answers: VecDeque<Result<JobDone, ServerJobError>>,
        ran: Vec<(JobModel, Job, Duration)>,
        warmed: Vec<(JobModel, Job)>,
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
    }

    impl ServerPostProcess for FakeServer {
        fn offer(&self) -> Option<ServerOffer> {
            self.known().offer.clone()
        }

        fn run(
            &self,
            model: JobModel,
            job: Job,
            limit: Duration,
        ) -> Pin<Box<dyn Future<Output = Result<JobDone, ServerJobError>> + Send + '_>> {
            let answer = {
                let mut known = self.known();
                known.ran.push((model, job, limit));
                // A job nobody scripted an answer for meets no session.
                known
                    .answers
                    .pop_front()
                    .unwrap_or(Err(ServerJobError::Lost))
            };
            Box::pin(async move { answer })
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
        assert!(ServerJobError::Lost.is_the_servers());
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
        // Nothing scripted: no session answers.
        assert_eq!(
            block_on(server.run(model.clone(), job.clone(), limit)),
            Err(ServerJobError::Lost)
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
        }
    }

    fn own(id: &str) -> ServerPostProcessing {
        ServerPostProcessing::Model { id: id.to_string() }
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
