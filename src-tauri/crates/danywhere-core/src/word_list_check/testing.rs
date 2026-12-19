//! An [`AskProvider`] for tests, the settings the tests check with, and
//! the table of cases every way to a transcript runs through.

use std::sync::{Mutex, PoisonError};

use super::{check_by, AskProvider, Asker, CheckAnswer, CheckNames, CheckRequest};
use crate::history_versions::StepServer;
use crate::post_process_failure::FailureReason;
use crate::post_process_job::JobDone;
use crate::post_process_place::testing::FakeServer;
use crate::post_process_place::{
    ServerJobError, ServerOffer, ServerPostProcess, ServerPostProcessing,
};
use crate::server_protocol::{ErrorCode, OfferedLlm, PostProcessOffer};
use crate::settings::{get_default_settings, AppSettings, PostProcessMode, PostProcessProvider};
use crate::transcript_text::WordListMatch;

pub fn pair(heard: &str, term: &str) -> WordListMatch {
    WordListMatch {
        heard: heard.to_string(),
        term: term.to_string(),
    }
}

pub fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| word.to_string()).collect()
}

/// Settings that check with the default provider at `base_url`, with
/// the model "model", structured output as `structured` says, the
/// switch on and "DanyWhere" and "Build" in the global word list, and the
/// ends that don't post-process of before 2026-12-16
/// (`end_keys::with_builtin_ends`).
pub fn check_settings(base_url: &str, structured: bool) -> AppSettings {
    let mut settings = crate::end_keys::with_builtin_ends(get_default_settings());
    settings.word_list_llm_check = true;
    settings.custom_words = words(&["DanyWhere", "Build"]);
    let provider = settings
        .post_process_providers
        .iter_mut()
        .find(|provider| provider.id == settings.post_process_provider_id)
        .expect("the default provider exists");
    provider.base_url = base_url.to_string();
    provider.supports_structured_output = structured;
    let provider_id = provider.id.clone();
    settings
        .post_process_models
        .insert(provider_id.clone(), "model".to_string());
    settings
        .post_process_api_keys
        .insert(provider_id, "test-key".to_string());
    settings
}

/// What a model without vocabulary heard for "DanyWhere zeigt das
/// Build.": "DanyWhere" as "Deniware", and the right word "Bild",
/// which sounds like "Build". With [`check_settings`]' lists the
/// candidates are these two, in this order.
pub const HEARD: &str = "Deniware zeigt das Bild.";

/// The provider confirms the first candidate and refuses the second.
pub const FIRST_CONFIRMED: &str = "{\"replace\": [1]}";

/// The server's name in the cases over a server: DanyWhere's service.
pub const SERVICE: &str = "api.danywhere.net";

/// The chat model the service post-processes with as it comes.
pub const GEMMA: &str = crate::server_post_process_choice::PREFERRED_MODEL;

/// Somebody new on DanyWhere's service (user, 2026-12-15): a
/// Sharplight server in use at the factory's address, the switch on,
/// "DanyWhere" and "Build" in the global word list, no provider of
/// their own set up (the factory's provider without a key), and the
/// server's model filled in by the app, not chosen by the person
/// (`server_post_process_choice`).
pub fn service_settings() -> AppSettings {
    let mut settings = check_settings("http://localhost", true);
    settings.post_process_api_keys.clear();
    settings.server_kind = crate::sharplight_server::ServerKind::Sharplight;
    settings.server_enabled = true;
    settings.server_post_processing = ServerPostProcessing::Model {
        id: GEMMA.to_string(),
    };
    settings.server_post_processing_chosen = false;
    settings
}

/// What the service offers for post-processing: [`GEMMA`], or no
/// model at all; as every Sharplight server's offer, it knows what a job
/// may require (`sharplight_server::post_process_offer_of`).
pub fn service_offer(with_model: bool) -> ServerOffer {
    ServerOffer {
        server: SERVICE.to_string(),
        post_process: PostProcessOffer {
            models: if with_model {
                vec![OfferedLlm {
                    id: GEMMA.to_string(),
                }]
            } else {
                Vec::new()
            },
            knows: PostProcessOffer::known_requirements(),
            ..PostProcessOffer::default()
        },
    }
}

/// A server's answer to a check's job: the model's words `text`.
pub fn server_answer(text: &str) -> Result<JobDone, ServerJobError> {
    Ok(JobDone {
        text: text.to_string(),
        ..JobDone::default()
    })
}

/// The provider and the server a test's check asks, through
/// `check_by`, as the app's port asks them.
pub struct FakeChecker {
    pub provider: FakeProvider,
    pub server: FakeServer,
}

impl FakeChecker {
    pub fn new(provider: FakeProvider, server: FakeServer) -> Self {
        Self { provider, server }
    }

    /// How many requests the provider got and jobs the server got.
    pub fn asked(&self) -> usize {
        self.provider.asked().len() + self.server.ran().len()
    }

    /// The check by `asker`, as the port asks it.
    pub fn ask<'a>(
        &'a self,
        settings: &'a AppSettings,
        asker: &'a Asker,
        text: &'a str,
        candidates: &'a [WordListMatch],
    ) -> CheckAnswer<'a> {
        Box::pin(check_by(
            &self.provider,
            Some(&self.server),
            settings,
            asker,
            text,
            candidates,
        ))
    }
}

impl CheckNames for FakeChecker {
    fn check_names<'a>(
        &'a self,
        settings: &'a AppSettings,
        asker: &'a Asker,
        text: &'a str,
        candidates: &'a [WordListMatch],
    ) -> CheckAnswer<'a> {
        self.ask(settings, asker, text, candidates)
    }

    fn server_offer(&self) -> Option<ServerOffer> {
        self.server.offer()
    }
}

/// The server of a case over a server ([`WayCase::server`]).
#[derive(Debug, Clone)]
pub struct WayServer {
    /// It offers a language model ([`GEMMA`]).
    pub offers_model: bool,
    /// It transcribed the recording.
    pub heard_there: bool,
    /// The person chose it for post-processing themselves.
    pub chosen: bool,
    /// Its answer to the check's job: the model's words, or why none.
    pub answer: Result<&'static str, ServerJobError>,
}

/// One case of the table every way to a transcript runs through: the
/// dictation, "Transcribe Again" and the redo for another
/// application's profile ([`way_cases`]).
#[derive(Debug, Clone)]
pub struct WayCase {
    pub name: &'static str,
    /// What the speech model wrote.
    pub heard: &'static str,
    /// The global word list.
    pub lists: &'static [&'static str],
    /// The switch for the check (`word_list_llm_check`).
    pub switch: bool,
    /// The profile's post-processing mode; only `Always`
    /// post-processes a dictation without an instruction key.
    pub mode: PostProcessMode,
    /// The speech model took the word lists as vocabulary (Whisper).
    pub takes_vocabulary: bool,
    /// The provider's one answer to the check; `None`: it fails.
    pub answer: Option<&'static str>,
    /// The service in use ([`service_settings`]), instead of the
    /// provider; `None`: no server.
    pub server: Option<WayServer>,
    /// The transcript every way has to give.
    pub text: &'static str,
    /// Whether the provider or the server is asked.
    pub asked: bool,
}

impl WayCase {
    /// Whether the transcript is post-processed.
    pub fn post_processed(&self) -> bool {
        self.mode == PostProcessMode::Always
    }

    /// The settings of the case, [`check_settings`] at `base_url`
    /// with structured output, or [`service_settings`] for a case over
    /// a server.
    pub fn settings(&self, base_url: &str) -> AppSettings {
        let mut settings = match &self.server {
            Some(server) => {
                let mut settings = service_settings();
                settings.server_post_processing_chosen = server.chosen;
                settings
            }
            None => check_settings(base_url, true),
        };
        settings.custom_words = words(self.lists);
        settings.word_list_llm_check = self.switch;
        settings.post_process_mode = self.mode;
        settings
    }

    /// The provider and the server the case's check asks: the
    /// provider with [`WayCase::answers`], and the server connected as
    /// the case says, with its answer.
    pub fn checker(&self) -> FakeChecker {
        let server = FakeServer::default();
        if let Some(case) = &self.server {
            server.connected(SERVICE, service_offer(case.offers_model).post_process);
            server.answers(case.answer.clone().and_then(server_answer));
        }
        FakeChecker::new(FakeProvider::answering(self.answers()), server)
    }

    /// What the transcription says of the server: it transcribed the
    /// recording, or no server had a part.
    pub fn heard_by(&self) -> Option<StepServer> {
        self.server
            .as_ref()
            .filter(|server| server.heard_there)
            .map(|_| StepServer::ran(Some(SERVICE.to_string())))
    }

    /// The provider's answers, as a [`FakeProvider`] gives them.
    pub fn answers(&self) -> Vec<Result<Option<String>, String>> {
        vec![self
            .answer
            .map(|answer| Some(answer.to_string()))
            .ok_or_else(|| "the provider can't be reached".to_string())]
    }
}

/// The table of cases (text, lists, switch, mode, model) every way to
/// a transcript has to treat alike.
pub fn way_cases() -> Vec<WayCase> {
    let base = WayCase {
        name: "one confirmed, one refused",
        heard: HEARD,
        lists: &["DanyWhere", "Build"],
        switch: true,
        mode: PostProcessMode::WithInstructionKey,
        takes_vocabulary: false,
        answer: Some(FIRST_CONFIRMED),
        server: None,
        text: "DanyWhere zeigt das Bild.",
        asked: true,
    };
    // User, 2026-12-15: the service writes the text with
    // Parakeet, and its language model checks the names.
    let service = WayCase {
        name: "the service checks a name",
        answer: None,
        server: Some(WayServer {
            offers_model: true,
            heard_there: true,
            chosen: false,
            answer: Ok(FIRST_CONFIRMED),
        }),
        ..base.clone()
    };
    let service_fails = |name: &'static str, error: ServerJobError| WayCase {
        name,
        server: Some(WayServer {
            answer: Err(error),
            ..service.server.clone().expect("the service")
        }),
        text: HEARD,
        ..service.clone()
    };
    vec![
        base.clone(),
        WayCase {
            name: "both confirmed",
            answer: Some("{\"replace\": [2, 1]}"),
            text: "DanyWhere zeigt das Build.",
            ..base.clone()
        },
        WayCase {
            name: "none confirmed",
            answer: Some("{\"replace\": []}"),
            text: HEARD,
            ..base.clone()
        },
        WayCase {
            name: "the switch off",
            switch: false,
            text: HEARD,
            asked: false,
            ..base.clone()
        },
        WayCase {
            name: "post-processing never",
            mode: PostProcessMode::Never,
            text: HEARD,
            asked: false,
            ..base.clone()
        },
        WayCase {
            name: "post-processed",
            mode: PostProcessMode::Always,
            text: HEARD,
            asked: false,
            ..base.clone()
        },
        WayCase {
            name: "a model with vocabulary",
            takes_vocabulary: true,
            text: HEARD,
            asked: false,
            ..base.clone()
        },
        WayCase {
            name: "no word list",
            lists: &[],
            text: HEARD,
            asked: false,
            ..base.clone()
        },
        WayCase {
            name: "no candidate",
            heard: "Das zeigt ein Foto.",
            text: "Das zeigt ein Foto.",
            asked: false,
            ..base.clone()
        },
        WayCase {
            name: "the provider fails",
            answer: None,
            text: HEARD,
            ..base
        },
        service.clone(),
        WayCase {
            name: "the service, no word like a term",
            heard: "Das zeigt ein Foto.",
            text: "Das zeigt ein Foto.",
            asked: false,
            ..service.clone()
        },
        WayCase {
            name: "the service, the switch off",
            switch: false,
            text: HEARD,
            asked: false,
            ..service.clone()
        },
        WayCase {
            name: "the service without a language model",
            server: Some(WayServer {
                offers_model: false,
                ..service.server.clone().expect("the service")
            }),
            text: HEARD,
            asked: false,
            ..service.clone()
        },
        service_fails(
            "the service, signed out in the middle",
            ServerJobError::NotSent(ErrorCode::Unknown),
        ),
        service_fails(
            "the service refuses the key",
            ServerJobError::Failed(FailureReason::KeyRefused),
        ),
        service_fails(
            "the service, the time limit reached",
            ServerJobError::TimedOut,
        ),
        WayCase {
            name: "the service answers nonsense",
            server: Some(WayServer {
                answer: Ok("Deniware is a name."),
                ..service.server.clone().expect("the service")
            }),
            text: HEARD,
            ..service.clone()
        },
        WayCase {
            name: "transcribed here, the service only signed in",
            server: Some(WayServer {
                heard_there: false,
                ..service.server.clone().expect("the service")
            }),
            text: HEARD,
            asked: false,
            ..service.clone()
        },
        WayCase {
            name: "transcribed here, the service chosen for post-processing",
            server: Some(WayServer {
                heard_there: false,
                chosen: true,
                ..service.server.clone().expect("the service")
            }),
            ..service
        },
    ]
}

/// A request as a [`FakeProvider`] keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub provider_id: String,
    pub model: String,
    pub api_key: String,
    pub system: Option<String>,
    pub schema: bool,
    pub user: String,
    pub skip_reasoning: bool,
}

/// A provider that gives its answers in order (then an error) and keeps
/// every request.
pub struct FakeProvider {
    answers: Mutex<Vec<Result<Option<String>, String>>>,
    asked: Mutex<Vec<Asked>>,
    /// It never answers.
    silent: bool,
    /// It stands for DanyWhere's local model, not loaded: it needs a start
    /// before it answers (`AskProvider::ready_now`).
    unloaded: bool,
    /// How often it was asked to start for the next dictation.
    starts: Mutex<usize>,
}

impl FakeProvider {
    pub fn answering(answers: Vec<Result<Option<String>, String>>) -> Self {
        Self {
            answers: Mutex::new(answers),
            asked: Mutex::new(Vec::new()),
            silent: false,
            unloaded: false,
            starts: Mutex::new(0),
        }
    }

    /// The local model before it is loaded: it would answer only after its
    /// start.
    pub fn unloaded(answers: Vec<Result<Option<String>, String>>) -> Self {
        Self {
            unloaded: true,
            ..Self::answering(answers)
        }
    }

    /// How often the check asked for a start for the next dictation.
    pub fn starts(&self) -> usize {
        *self.starts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A provider that takes every request and never answers.
    pub fn silent() -> Self {
        Self {
            silent: true,
            ..Self::answering(Vec::new())
        }
    }

    /// The requests, in order.
    pub fn asked(&self) -> Vec<Asked> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl AskProvider for FakeProvider {
    fn ready_now(&self, _provider: &PostProcessProvider, _model: &str) -> bool {
        if self.unloaded {
            *self.starts.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        }
        !self.unloaded
    }

    fn ask(
        &self,
        _settings: &AppSettings,
        request: CheckRequest<'_>,
    ) -> impl std::future::Future<Output = Result<Option<String>, String>> + Send {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Asked {
                provider_id: request.provider.id.clone(),
                model: request.model.to_string(),
                api_key: request.api_key.to_string(),
                system: request.system.map(str::to_string),
                schema: request.schema.is_some(),
                user: request.user,
                skip_reasoning: request.skip_reasoning,
            });
        let mut answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
        let answer = if answers.is_empty() {
            Err("no answer left".to_string())
        } else {
            answers.remove(0)
        };
        let silent = self.silent;
        async move {
            if silent {
                std::future::pending::<()>().await;
            }
            answer
        }
    }
}
