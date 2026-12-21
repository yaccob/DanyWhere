//! DanyWhere: one post-processing as a job of resolved values.
//!
//! What it takes to post-process one dictation, with nothing of the settings
//! model in it: the text, the spoken instruction, the prompts as they go
//! out, the word lists' terms, the earlier dictations and the collected
//! pieces as texts, and how long it may take. Whoever resolves a profile builds a
//! [`Job`]; whoever holds a model runs it: this computer, or a DanyWhere
//! server, which gets it over the wire (`server_protocol`). So the types
//! here are the wire's, and they follow its rule: fields are only added, a
//! reader skips the ones it doesn't know, and a code it doesn't know reads
//! as unknown.
//!
//! No profile, no id of a prompt and no id of a History entry is in a job:
//! they mean something on the computer that made it only. The fixed frame
//! around the prompts is not in it either: whoever runs the job builds the
//! request with its own (`prompt_frame`), and says what it sent
//! ([`JobDone::request`]).
//!
//! One thing only the computer that made a job knows goes with it as a
//! value: the way a request takes at OpenRouter, by what the key's sign-in
//! was for ([`Job::openrouter_way`]). Whoever hands the job on builds the
//! request's fields from it; no field of a request is ever a job's to say.

use serde::{Deserialize, Serialize};

use crate::collected_context::ContextPiece;
use crate::dictation_context::{context_from_parts, ContextBlock, WordReplacement};
use crate::openrouter_way::OpenRouterWay;
use crate::post_process_failure::FailureReason;
use crate::settings::Secret;
use crate::transcript_text::WordListMatch;

/// For `skip_serializing_if`: a count or a time that is none.
fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// For `skip_serializing_if`: a flag that isn't set.
fn is_false(value: &bool) -> bool {
    !*value
}

/// One post-processing, as values.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    /// The dictation's text.
    pub text: String,
    /// What the speaker said with the instruction key, for this dictation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruction: Option<String>,
    /// The prompts the request carries, in their order, each with its text
    /// as it goes out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prompts: Vec<JobPrompt>,
    /// The word lists' terms in effect, written as they should appear.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_terms: Vec<String>,
    // DanyWhere: a job of an app before 2026-12-16 also carries `misheard`,
    // the dictation's words that resemble one of the terms; they go into no
    // request any more (`llm_request::TERMS_RULE`), so a reader skips them,
    // and a server of that time reads a job without them as one without
    // such words.
    /// What goes along as context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<JobContext>,
    /// The effort asked of the model, as its provider names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// The way the job's request takes at OpenRouter, by what is known of
    /// the key on the computer that made the job (`openrouter_way`): the
    /// free models with their fallback list, credit, where a request goes
    /// only to providers that don't collect data, or a key entered by
    /// hand. Whoever hands the job on to OpenRouter builds the request's
    /// fields from it. Every job for OpenRouter says it, and no other job
    /// does; a job that says it requires a server that knows it
    /// (`server_protocol::required_by`), so that none hands it on without.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openrouter_way: Option<OpenRouterWay>,
    /// How long the post-processing may take, in milliseconds; 0: whatever
    /// its runner allows.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub time_limit_ms: u64,
    /// The job checks the word lists' names in [`Job::text`] instead of
    /// post-processing it (`word_list_check`): its model is asked which of
    /// these candidates the sentence means, and the job's text is the
    /// model's answer as it came. Such a job carries the transcript and the
    /// candidates only: no instruction, prompt, context or terms. It
    /// requires a server that knows it (`server_protocol::required_by`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_check: Option<NameCheck>,
    /// The id of the computer the job comes from, for its request
    /// (`llm_request`); a job of an app of an older build has none, and its
    /// request carries `llm_request::FALLBACK_ID`. A server of an older
    /// build skips it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}

/// What a job that checks the word lists' names asks about
/// ([`Job::name_check`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameCheck {
    /// The transcript's words that resemble a term, each with its term,
    /// numbered from 1 in this order in the question.
    pub candidates: Vec<JobMisheard>,
}

impl Job {
    /// The way this job's request takes when it is handed on to the
    /// provider `provider_id`: the way the job says for OpenRouter, and
    /// none for any other provider, whatever the job says.
    pub fn way_at(&self, provider_id: &str) -> Option<&OpenRouterWay> {
        self.openrouter_way
            .as_ref()
            .filter(|_| provider_id == crate::post_process_setup::OPENROUTER_PROVIDER_ID)
    }

    /// Whether this job may be handed on to the provider `provider_id` as
    /// far as its way goes: a job for OpenRouter that says no way may not.
    /// Whoever made it didn't know that a request to OpenRouter may need
    /// its data policy, and may have left out a sign-in for credit; handed
    /// on without, a dictation could reach a provider that keeps it.
    pub fn says_its_way_to(&self, provider_id: &str) -> bool {
        provider_id != crate::post_process_setup::OPENROUTER_PROVIDER_ID
            || self.openrouter_way.is_some()
    }
}

/// The way a job for `model` with `settings` says it takes at OpenRouter
/// (`Job::openrouter_way`): by what the profile's sign-in was for
/// (`OpenRouterWay::for_provider`) where the job is handed on to OpenRouter,
/// and none for a model of the server's own or another provider. Every job
/// that is handed on sets it by this one function, a post-processing's and
/// the word lists' check's alike: a server refuses a job for OpenRouter that
/// says none.
pub fn openrouter_way_of(
    settings: &crate::settings::AppSettings,
    model: &JobModel,
) -> Option<OpenRouterWay> {
    match model {
        JobModel::Own { .. } => None,
        JobModel::Forwarded { provider, .. } => OpenRouterWay::for_provider(settings, provider),
    }
}

/// A prompt of a job, as it was when the job was made.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobPrompt {
    pub name: String,
    pub text: String,
}

/// A word of the dictation that resembles a word list's term: `heard` as
/// the transcription has it, `term` as the list writes it; a candidate of
/// the check of the names ([`NameCheck`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobMisheard {
    pub heard: String,
    pub term: String,
}

/// The context of a job, as texts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobContext {
    /// Earlier dictations from the same window, in the order their block
    /// lists them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<String>,
    /// What the word list replaced in the dictation, for the block's hint.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub word_replacements: Vec<WordReplacement>,
    /// The collected context, in its order (`collected_context`). A job
    /// that carries any requires a server that knows them
    /// (`server_protocol::required_by`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pieces: Vec<ContextPiece>,
    /// The parts of the job's text, each by itself, where it has text
    /// pieces (`ContextBlock::text_parts`); [`Job::text`] is them joined. A
    /// job that carries any requires a server that knows them
    /// (`server_protocol::required_by`); empty: the text is one part.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<crate::context_collection::TextPart>,
    /// The text an app of a build before sends as selected at the
    /// dictation's start (`selection`, 0.10.1 and before): read as the last
    /// of the [`pieces`](Self::pieces) ([`JobContext::block_for`]), so the
    /// job works on it as that app meant; never written, as no app of
    /// today sends a selection.
    #[serde(default, rename = "selection", skip_serializing)]
    pub older_selection: Option<OlderSelection>,
}

/// A selection as an app of a build before sends it with a job.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct OlderSelection {
    pub text: String,
    /// Context for the dictation, or the text a spoken instruction reworks.
    pub used: crate::text_selection::SelectionUse,
    /// The application it was read in, where that app knew it.
    #[serde(default)]
    pub app: Option<String>,
}

impl std::fmt::Debug for OlderSelection {
    /// Its length, never its text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OlderSelection")
            .field("text_chars", &self.text.chars().count())
            .field("used", &self.used)
            .field("app", &self.app)
            .finish()
    }
}

impl JobContext {
    /// This context without the parts of the text, for a server that
    /// doesn't know them (`server_protocol::TEXT_PARTS`): the job's text
    /// goes as the one text it was before; `None` where nothing else is
    /// left.
    pub fn without_parts(self) -> Option<Self> {
        let left = Self {
            parts: Vec::new(),
            ..self
        };
        (left != Self::default()).then_some(left)
    }

    /// This context with the text worked on last as ordinary text pieces
    /// (`TextPart::as_piece`), for a server that doesn't know it
    /// (`server_protocol::LAST_TEXT`): it gets them as before.
    pub fn without_last_text(self) -> Self {
        Self {
            parts: self
                .parts
                .into_iter()
                .map(crate::context_collection::TextPart::as_piece)
                .collect(),
            ..self
        }
    }

    /// The parts of `block`, as a job carries them: its earlier dictations,
    /// what the word list replaced, the collected pieces and
    /// the parts of the text. `None` for a block that carries no part.
    pub fn of(block: &ContextBlock) -> Option<Self> {
        if block.earlier.is_empty() && block.pieces.is_empty() && block.text_parts.is_empty() {
            return None;
        }
        Some(Self {
            parts: block.text_parts.clone(),
            earlier: block.earlier.clone(),
            word_replacements: block.word_replacements.clone(),
            pieces: block.pieces.clone(),
            older_selection: None,
        })
    }

    /// The block of these parts for `prompt`, with the pieces for a
    /// request with `transcript` and `spoken_instruction` and the parts of
    /// the text, as the app builds it (`collected_context::with_pieces`,
    /// `collected_context::with_text_parts`), an older app's selection the
    /// last of the pieces, as the app of today sends an old entry's
    /// (`collected_context::context_found_with_pieces`); `None` without a
    /// part.
    pub fn block_for(
        &self,
        prompt: &str,
        transcript: &str,
        spoken_instruction: Option<&str>,
    ) -> Option<ContextBlock> {
        // A blank selection is none: it was nothing to work on.
        let older = self
            .older_selection
            .as_ref()
            .filter(|selection| !selection.text.trim().is_empty());
        let pieces = self
            .pieces
            .iter()
            .cloned()
            .chain(older.map(|selection| ContextPiece {
                text: selection.text.clone(),
                app: selection.app.clone().filter(|app| !app.trim().is_empty()),
            }))
            .collect();
        let block = crate::collected_context::with_pieces(
            self.block(prompt),
            pieces,
            transcript,
            spoken_instruction,
        );
        crate::collected_context::with_text_parts(block, self.parts.clone()).map(|block| {
            crate::collected_context::with_kept_selection(
                block,
                older.map(|selection| crate::dictation_context::KeptSelection {
                    text: selection.text.clone(),
                    used: selection.used,
                }),
            )
        })
    }

    /// The block of these parts for `prompt`, as whoever runs the job
    /// builds it with its own frame (`dictation_context::context_from_parts`),
    /// without the pieces ([`JobContext::block_for`] has them); `None`
    /// without a part.
    pub fn block(&self, prompt: &str) -> Option<ContextBlock> {
        context_from_parts(&self.earlier, &self.word_replacements, prompt)
    }
}

/// The model a job is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobModel {
    /// One of the runner's own models, by its id in its offer.
    Own { id: String },
    /// A provider's model, reached with the key that comes along. The
    /// provider is named by its id; where it is reached is the runner's to
    /// know, never the job's to say.
    Forwarded {
        provider: String,
        model: String,
        api_key: Secret,
    },
}

/// The request a job sent, as it went out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobRequest {
    /// The system message; `None` when everything went in one message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    /// The user's message, or the one message.
    pub user: String,
}

/// What a job that ran well gives back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobDone {
    /// The post-processed text, checked: not blank, and a text.
    pub text: String,
    /// The request that produced it.
    pub request: JobRequest,
    /// The instructions the request carried, the spoken instruction's block
    /// included, for History's step.
    pub prompt: String,
    /// The model refused the effort asked for and answered at its default.
    #[serde(default, skip_serializing_if = "is_false")]
    pub effort_refused: bool,
    /// How long the job waited for its turn, in milliseconds, as the server
    /// that ran it reports; 0 where it reports none (a Sharplight server).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub waited_ms: u64,
    /// How long it ran, in milliseconds, as the server that ran it reports;
    /// 0 where it reports none (a Sharplight server).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ms: u64,
}

/// Why a job's post-processing failed, as a code: a
/// [`FailureReason`] without anything of the dictation or of a provider's
/// answer in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobFailure {
    NotSetUp,
    NoProvider,
    NoModel,
    NoPrompt,
    NoApiKey,
    NoSignIn,
    KeyRefused,
    NoCredit,
    FreeDailyLimit,
    KeyLimit,
    FreeBusy,
    PlanLimit,
    PlanNotEligible,
    SignInExpired,
    RateLimited,
    ModelNotFound,
    Unreachable,
    Timeout,
    /// The provider answered with a status that says nothing more; the
    /// status goes beside the code.
    Status,
    EmptyReply,
    Truncated,
    ImplausibleReply,
    TooLongForLocalModel,
    Unavailable,
    LocalModelMissing,
    /// The server's own model had too little memory (`memory_shortage`).
    TooLittleMemory,
    ServerDidNotPostProcess,
    /// An error with a text of its own, which stays where it happened.
    Other,
    /// No detail, or a code this build doesn't know.
    #[serde(other)]
    Unknown,
}

impl JobFailure {
    /// The code of `reason`, and the status for [`JobFailure::Status`].
    pub fn of(reason: &FailureReason) -> (Self, Option<u16>) {
        let code = match reason {
            FailureReason::NotSetUp => Self::NotSetUp,
            FailureReason::NoProvider => Self::NoProvider,
            FailureReason::NoModel => Self::NoModel,
            FailureReason::NoPrompt => Self::NoPrompt,
            FailureReason::NoApiKey => Self::NoApiKey,
            FailureReason::NoSignIn => Self::NoSignIn,
            FailureReason::KeyRefused => Self::KeyRefused,
            FailureReason::NoCredit => Self::NoCredit,
            FailureReason::FreeDailyLimit => Self::FreeDailyLimit,
            FailureReason::KeyLimit => Self::KeyLimit,
            FailureReason::FreeBusy => Self::FreeBusy,
            FailureReason::PlanLimit => Self::PlanLimit,
            FailureReason::PlanNotEligible => Self::PlanNotEligible,
            FailureReason::SignInExpired => Self::SignInExpired,
            FailureReason::RateLimited => Self::RateLimited,
            FailureReason::ModelNotFound => Self::ModelNotFound,
            FailureReason::Unreachable => Self::Unreachable,
            FailureReason::Timeout => Self::Timeout,
            FailureReason::EmptyReply => Self::EmptyReply,
            FailureReason::Truncated => Self::Truncated,
            FailureReason::ImplausibleReply => Self::ImplausibleReply,
            FailureReason::TooLongForLocalModel => Self::TooLongForLocalModel,
            FailureReason::Unavailable => Self::Unavailable,
            FailureReason::LocalModelMissing => Self::LocalModelMissing,
            FailureReason::TooLittleMemory => Self::TooLittleMemory,
            FailureReason::ServerDidNotPostProcess => Self::ServerDidNotPostProcess,
            FailureReason::Status(status) => return (Self::Status, Some(*status)),
            FailureReason::Other(_) => Self::Other,
            // History's alone: it never goes to a server, nor comes back.
            FailureReason::ProfileGone => Self::Unknown,
            FailureReason::Unknown => Self::Unknown,
        };
        (code, None)
    }

    /// The reason this code stands for; `status` for
    /// [`JobFailure::Status`].
    pub fn reason(self, status: Option<u16>) -> FailureReason {
        match self {
            Self::NotSetUp => FailureReason::NotSetUp,
            Self::NoProvider => FailureReason::NoProvider,
            Self::NoModel => FailureReason::NoModel,
            Self::NoPrompt => FailureReason::NoPrompt,
            Self::NoApiKey => FailureReason::NoApiKey,
            Self::NoSignIn => FailureReason::NoSignIn,
            Self::KeyRefused => FailureReason::KeyRefused,
            Self::NoCredit => FailureReason::NoCredit,
            Self::FreeDailyLimit => FailureReason::FreeDailyLimit,
            Self::KeyLimit => FailureReason::KeyLimit,
            Self::FreeBusy => FailureReason::FreeBusy,
            Self::PlanLimit => FailureReason::PlanLimit,
            Self::PlanNotEligible => FailureReason::PlanNotEligible,
            Self::SignInExpired => FailureReason::SignInExpired,
            Self::RateLimited => FailureReason::RateLimited,
            Self::ModelNotFound => FailureReason::ModelNotFound,
            Self::Unreachable => FailureReason::Unreachable,
            Self::Timeout => FailureReason::Timeout,
            Self::EmptyReply => FailureReason::EmptyReply,
            Self::Truncated => FailureReason::Truncated,
            Self::ImplausibleReply => FailureReason::ImplausibleReply,
            Self::TooLongForLocalModel => FailureReason::TooLongForLocalModel,
            Self::Unavailable => FailureReason::Unavailable,
            Self::LocalModelMissing => FailureReason::LocalModelMissing,
            Self::TooLittleMemory => FailureReason::TooLittleMemory,
            Self::ServerDidNotPostProcess => FailureReason::ServerDidNotPostProcess,
            Self::Status => status.map_or(FailureReason::Unknown, FailureReason::Status),
            // An error's own text stayed where it happened.
            Self::Other | Self::Unknown => FailureReason::Unknown,
        }
    }
}

impl From<&WordListMatch> for JobMisheard {
    fn from(candidate: &WordListMatch) -> Self {
        Self {
            heard: candidate.heard.clone(),
            term: candidate.term.clone(),
        }
    }
}

impl From<&JobMisheard> for WordListMatch {
    fn from(candidate: &JobMisheard) -> Self {
        Self {
            heard: candidate.heard.clone(),
            term: candidate.term.clone(),
        }
    }
}

/// An answer a model gave that couldn't be used without losing text
/// (`llm_request::read_answer`, `reply_check`): History keeps it
/// (`FailedRequest::answer`), and a DanyWhere server hands it back with
/// the job's failure (`server_protocol::ServerMessage::PostProcessFailed`),
/// the only text of a job that goes back where it failed. On the wire it
/// is the text itself; its `Debug` gives its length only, so no log line
/// holds the model's words.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn as_value<T: Serialize>(value: &T) -> serde_json::Value {
        serde_json::to_value(value).expect("it serializes")
    }

    fn full_job() -> Job {
        Job {
            text: "heute ist ein schöner tag".to_string(),
            instruction: Some("mach daraus eine Liste".to_string()),
            prompts: vec![
                JobPrompt {
                    name: "Clean Up".to_string(),
                    text: "Correct the punctuation.".to_string(),
                },
                JobPrompt {
                    name: "Formal".to_string(),
                    text: "Write formally.".to_string(),
                },
            ],
            known_terms: vec!["DanyWhere".to_string(), "Sharplight".to_string()],
            context: Some(JobContext {
                parts: Vec::new(),
                earlier: vec!["Gestern war es kalt.".to_string()],
                word_replacements: vec![WordReplacement {
                    original: "scharplight".to_string(),
                    replacement: "Sharplight".to_string(),
                }],
                pieces: Vec::new(),
                older_selection: None,
            }),
            effort: Some("low".to_string()),
            // Not a job for OpenRouter: it says nothing of a way there, and
            // is on the wire what it was before a job could.
            openrouter_way: None,
            time_limit_ms: 60_000,
            // A post-processing, not a check of the names.
            name_check: None,
            request_id: Some("7kq4xw".to_string()),
        }
    }

    #[test]
    fn a_job_survives_the_wire() {
        let job = full_job();
        let json = serde_json::to_string(&job).expect("it serializes");
        assert_eq!(serde_json::from_str::<Job>(&json).ok(), Some(job));
    }

    #[test]
    fn a_job_for_openrouter_says_the_way_its_request_takes() {
        let free = OpenRouterWay::Free {
            models: vec!["a:free".to_string(), "b:free".to_string()],
        };
        for (way, named) in [
            (OpenRouterWay::Credit, json!({"kind": "credit"})),
            (OpenRouterWay::ByHand, json!({"kind": "by_hand"})),
            (
                free,
                json!({"kind": "free", "models": ["a:free", "b:free"]}),
            ),
        ] {
            let job = Job {
                text: "nur der Text".to_string(),
                openrouter_way: Some(way),
                ..Job::default()
            };
            assert_eq!(
                as_value(&job),
                json!({"text": "nur der Text", "openrouter_way": named})
            );
            let json = serde_json::to_string(&job).expect("it serializes");
            assert_eq!(serde_json::from_str::<Job>(&json).ok(), Some(job));
        }
        // A way of a later build is not read as none: the job is no job of
        // this build, and nobody runs it without what the way asks for.
        assert!(serde_json::from_str::<Job>(
            r#"{"text":"t","openrouter_way":{"kind":"zero_retention"}}"#
        )
        .is_err());
    }

    #[test]
    fn a_jobs_way_is_for_openrouter_and_for_no_other_provider() {
        let on_credit = Job {
            openrouter_way: Some(OpenRouterWay::Credit),
            ..Job::default()
        };
        assert_eq!(on_credit.way_at("openrouter"), Some(&OpenRouterWay::Credit));
        for other in ["openai", "anthropic", "groq", ""] {
            assert_eq!(on_credit.way_at(other), None, "{other}");
        }
        assert_eq!(Job::default().way_at("openrouter"), None);
    }

    #[test]
    fn only_a_job_for_openrouter_has_to_say_its_way() {
        let silent = Job::default();
        assert!(!silent.says_its_way_to("openrouter"));
        for other in ["openai", "anthropic", "groq", ""] {
            assert!(silent.says_its_way_to(other), "{other}");
        }
        // Any way is said, also the one that adds nothing.
        for way in [
            OpenRouterWay::ByHand,
            OpenRouterWay::Credit,
            OpenRouterWay::Free { models: Vec::new() },
        ] {
            let job = Job {
                openrouter_way: Some(way),
                ..Job::default()
            };
            assert!(job.says_its_way_to("openrouter"));
            assert!(job.says_its_way_to("openai"));
        }
    }

    #[test]
    fn a_job_names_its_fields_as_the_wire_names_them() {
        assert_eq!(
            as_value(&full_job()),
            json!({
                "text": "heute ist ein schöner tag",
                "instruction": "mach daraus eine Liste",
                "prompts": [
                    {"name": "Clean Up", "text": "Correct the punctuation."},
                    {"name": "Formal", "text": "Write formally."}
                ],
                "known_terms": ["DanyWhere", "Sharplight"],
                "context": {
                    "earlier": ["Gestern war es kalt."],
                    "word_replacements": [
                        {"original": "scharplight", "replacement": "Sharplight"}
                    ]
                },
                "effort": "low",
                "time_limit_ms": 60_000,
                "request_id": "7kq4xw"
            })
        );
    }

    #[test]
    fn what_a_job_has_not_is_left_out() {
        let job = Job {
            text: "nur der Text".to_string(),
            ..Job::default()
        };
        assert_eq!(as_value(&job), json!({"text": "nur der Text"}));
        let context = JobContext {
            earlier: vec!["früher".to_string()],
            ..JobContext::default()
        };
        assert_eq!(as_value(&context), json!({"earlier": ["früher"]}));
        let done = JobDone {
            text: "Nur der Text.".to_string(),
            request: JobRequest {
                system: None,
                user: "eine Nachricht".to_string(),
            },
            prompt: "Correct the punctuation.".to_string(),
            ..JobDone::default()
        };
        assert_eq!(
            as_value(&done),
            json!({
                "text": "Nur der Text.",
                "request": {"user": "eine Nachricht"},
                "prompt": "Correct the punctuation."
            })
        );
    }

    #[test]
    fn a_job_with_only_its_text_reads() {
        assert_eq!(
            serde_json::from_str::<Job>(r#"{"text":"nur der Text"}"#).ok(),
            Some(Job {
                text: "nur der Text".to_string(),
                ..Job::default()
            })
        );
        assert_eq!(
            serde_json::from_str::<JobContext>("{}").ok(),
            Some(JobContext::default())
        );
        assert_eq!(
            serde_json::from_str::<JobDone>(r#"{"text":"t","request":{"user":"u"},"prompt":"p"}"#)
                .ok(),
            Some(JobDone {
                text: "t".to_string(),
                request: JobRequest {
                    system: None,
                    user: "u".to_string()
                },
                prompt: "p".to_string(),
                ..JobDone::default()
            })
        );
    }

    #[test]
    fn a_job_without_its_text_is_none() {
        assert!(serde_json::from_str::<Job>(r#"{"instruction":"mach was"}"#).is_err());
    }

    #[test]
    fn fields_a_reader_does_not_know_are_skipped() {
        assert_eq!(
            serde_json::from_str::<Job>(
                r#"{"text":"t","later":{"a":[1,2]},"prompts":[{"name":"n","text":"p","id":7}]}"#
            )
            .ok(),
            Some(Job {
                text: "t".to_string(),
                prompts: vec![JobPrompt {
                    name: "n".to_string(),
                    text: "p".to_string()
                }],
                ..Job::default()
            })
        );
    }

    #[test]
    fn a_model_is_the_runners_own_or_a_providers() {
        let own = JobModel::Own {
            id: "gemma-4-12b".to_string(),
        };
        assert_eq!(as_value(&own), json!({"kind": "own", "id": "gemma-4-12b"}));
        let forwarded = JobModel::Forwarded {
            provider: "anthropic".to_string(),
            model: "claude-haiku-5-5".to_string(),
            api_key: Secret::new("sk-ant-secret"),
        };
        assert_eq!(
            as_value(&forwarded),
            json!({
                "kind": "forwarded", "provider": "anthropic", "model": "claude-haiku-5-5",
                "api_key": "sk-ant-secret"
            })
        );
        for model in [own, forwarded] {
            let json = serde_json::to_string(&model).expect("it serializes");
            assert_eq!(serde_json::from_str::<JobModel>(&json).ok(), Some(model));
        }
        // A kind of a later build is no model of this one.
        assert!(serde_json::from_str::<JobModel>(r#"{"kind":"pooled","id":"x"}"#).is_err());
    }

    #[test]
    fn a_forwarded_models_key_never_shows_when_it_is_printed() {
        let forwarded = JobModel::Forwarded {
            provider: "anthropic".to_string(),
            model: "claude-haiku-5-5".to_string(),
            api_key: Secret::new("sk-ant-secret"),
        };
        let printed = format!("{forwarded:?}");
        assert!(!printed.contains("sk-ant-secret"), "{printed}");
        assert!(printed.contains("anthropic"), "{printed}");
    }

    /// Every reason there is, with a status and a text of its own where it
    /// carries one.
    fn every_reason() -> Vec<FailureReason> {
        vec![
            FailureReason::NotSetUp,
            FailureReason::NoProvider,
            FailureReason::NoModel,
            FailureReason::NoPrompt,
            FailureReason::NoApiKey,
            FailureReason::NoSignIn,
            FailureReason::KeyRefused,
            FailureReason::NoCredit,
            FailureReason::FreeDailyLimit,
            FailureReason::KeyLimit,
            FailureReason::FreeBusy,
            FailureReason::PlanLimit,
            FailureReason::PlanNotEligible,
            FailureReason::SignInExpired,
            FailureReason::RateLimited,
            FailureReason::ModelNotFound,
            FailureReason::Unreachable,
            FailureReason::Timeout,
            FailureReason::Status(503),
            FailureReason::EmptyReply,
            FailureReason::Truncated,
            FailureReason::ImplausibleReply,
            FailureReason::TooLongForLocalModel,
            FailureReason::Unavailable,
            FailureReason::LocalModelMissing,
            FailureReason::TooLittleMemory,
            FailureReason::ServerDidNotPostProcess,
            FailureReason::Other("the provider's own words, with a dictation in them".to_string()),
            FailureReason::Unknown,
        ]
    }

    #[test]
    fn every_reason_has_its_code_and_comes_back_from_it() {
        let mut codes = std::collections::HashSet::new();
        for reason in every_reason() {
            let (code, status) = JobFailure::of(&reason);
            let back = code.reason(status);
            match &reason {
                // An error's own text stays where it happened.
                FailureReason::Other(_) => {
                    assert_eq!(code, JobFailure::Other);
                    assert_eq!(back, FailureReason::Unknown);
                }
                _ => assert_eq!(back, reason, "{code:?}"),
            }
            assert!(codes.insert(code), "{code:?} stands for two reasons");
        }
        assert_eq!(codes.len(), 29);
    }

    #[test]
    fn only_a_status_carries_a_number() {
        for reason in every_reason() {
            let (code, status) = JobFailure::of(&reason);
            assert_eq!(status.is_some(), code == JobFailure::Status, "{code:?}");
        }
        assert_eq!(
            JobFailure::of(&FailureReason::Status(503)),
            (JobFailure::Status, Some(503))
        );
        // A status without its number says nothing.
        assert_eq!(JobFailure::Status.reason(None), FailureReason::Unknown);
        assert_eq!(
            JobFailure::Timeout.reason(Some(503)),
            FailureReason::Timeout
        );
    }

    #[test]
    fn the_codes_are_named_in_snake_case() {
        let named = |code: JobFailure| as_value(&code);
        assert_eq!(named(JobFailure::NotSetUp), "not_set_up");
        assert_eq!(named(JobFailure::NoApiKey), "no_api_key");
        assert_eq!(named(JobFailure::KeyRefused), "key_refused");
        assert_eq!(named(JobFailure::FreeDailyLimit), "free_daily_limit");
        assert_eq!(named(JobFailure::PlanNotEligible), "plan_not_eligible");
        assert_eq!(named(JobFailure::ModelNotFound), "model_not_found");
        assert_eq!(named(JobFailure::Status), "status");
        assert_eq!(named(JobFailure::ImplausibleReply), "implausible_reply");
        assert_eq!(
            named(JobFailure::TooLongForLocalModel),
            "too_long_for_local_model"
        );
        assert_eq!(named(JobFailure::LocalModelMissing), "local_model_missing");
        assert_eq!(named(JobFailure::TooLittleMemory), "too_little_memory");
        assert_eq!(
            named(JobFailure::ServerDidNotPostProcess),
            "server_did_not_post_process"
        );
        assert_eq!(named(JobFailure::Other), "other");
        assert_eq!(named(JobFailure::Unknown), "unknown");
    }

    #[test]
    fn a_code_a_reader_does_not_know_reads_as_unknown() {
        assert_eq!(
            serde_json::from_str::<JobFailure>(r#""from_a_later_build""#).ok(),
            Some(JobFailure::Unknown)
        );
    }

    #[test]
    fn a_jobs_context_is_its_blocks_parts_and_gives_the_block_again() {
        use crate::dictation_context::context_from_parts;
        let earlier = vec!["Gestern war es kalt.".to_string(), "Und nass.".to_string()];
        let replaced = vec![WordReplacement {
            original: "scharplight".to_string(),
            replacement: "Sharplight".to_string(),
        }];
        for prompt in ["Clean it up.", "Clean this up: ${output}"] {
            let block = context_from_parts(&earlier, &replaced, prompt).expect("a block");
            let context = JobContext::of(&block).expect("its parts");
            assert_eq!(
                context,
                JobContext {
                    parts: Vec::new(),
                    earlier: earlier.clone(),
                    word_replacements: replaced.clone(),
                    pieces: Vec::new(),
                    older_selection: None,
                }
            );
            assert_eq!(context.block(prompt), Some(block), "{prompt}");
        }
    }

    // An app before the selection went (0.10.1, say) sends the text
    // selected at a dictation's start as `selection`, with an empty text
    // where its spoken instruction reworks it: a server of today reads it
    // as the last piece of the context, with its application, so the
    // instruction works on it as that app meant, never on nothing.
    #[test]
    fn a_selection_an_older_app_sends_is_the_last_piece() {
        let context: JobContext = serde_json::from_value(json!({
            "pieces": [{"text": "ein Baustein", "app": "Notes"}],
            "selection": {"text": "der markierte Satz", "used": "rework", "app": "Mail"}
        }))
        .expect("it reads");
        let block = context
            .block_for("Clean it up.", "", Some("schreib eine Absage darauf"))
            .expect("a block");
        assert_eq!(
            block.pieces,
            vec![
                ContextPiece {
                    text: "ein Baustein".to_string(),
                    app: Some("Notes".to_string()),
                },
                ContextPiece {
                    text: "der markierte Satz".to_string(),
                    app: Some("Mail".to_string()),
                },
            ]
        );
        // Alone, and as context beside earlier dictations.
        let context: JobContext = serde_json::from_value(json!({
            "earlier": ["früher"],
            "selection": {"text": "der markierte Satz", "used": "context"}
        }))
        .expect("it reads");
        let block = context
            .block_for("Clean it up.", "ja passt", None)
            .expect("a block");
        assert_eq!(block.earlier, vec!["früher".to_string()]);
        assert_eq!(
            block.pieces,
            vec![ContextPiece {
                text: "der markierte Satz".to_string(),
                app: None,
            }]
        );
        // A job of today names no such field.
        let written = serde_json::to_value(&context).expect("it writes");
        assert_eq!(written.get("selection"), None, "{written}");
    }

    #[test]
    fn an_older_app_s_blank_selection_is_no_piece() {
        for text in ["", "  \n "] {
            let context: JobContext = serde_json::from_value(json!({
                "pieces": [{"text": "ein Baustein", "app": "Notes"}],
                "selection": {"text": text, "used": "rework", "app": "Mail"}
            }))
            .expect("it reads");
            let block = context
                .block_for("Clean it up.", "", Some("schreib eine Absage darauf"))
                .expect("a block");
            assert_eq!(
                block.pieces,
                vec![ContextPiece {
                    text: "ein Baustein".to_string(),
                    app: Some("Notes".to_string()),
                }],
                "{text:?}"
            );
            assert!(block.kept_selection.is_none(), "{text:?}");
            // Alone it makes no block.
            let alone: JobContext = serde_json::from_value(json!({
                "selection": {"text": text, "used": "rework"}
            }))
            .expect("it reads");
            assert!(
                alone.block_for("Clean it up.", "", Some("x")).is_none(),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_block_without_parts_is_no_context_of_a_job() {
        // A block made by hand, as tests make them: a text and nothing it
        // was built from.
        let block = ContextBlock {
            text_parts: Vec::new(),
            system: "EARLIER".to_string(),
            legacy: "EARLIER".to_string(),
            entry_ids: vec![7],
            earlier: Vec::new(),
            word_replacements: Vec::new(),
            pieces: Vec::new(),
            kept_selection: None,
        };
        assert_eq!(JobContext::of(&block), None);
        assert_eq!(JobContext::default().block("Clean it up."), None);
    }

    // An app before 2026-12-16 sends the words that resemble a term with a
    // post-processing's job: a server reads its job as one without them,
    // and a job of today names no such field, which a server of that time
    // reads as no words (`#[serde(default)]` there).
    #[test]
    fn the_misheard_words_of_an_older_app_s_job_are_skipped() {
        let mut older = as_value(&full_job());
        older["misheard"] = json!([{"heard": "dany wer", "term": "DanyWhere"}]);
        let read: Job = serde_json::from_value(older).expect("an older job reads");
        assert_eq!(read, full_job());
        assert!(as_value(&read).get("misheard").is_none());
    }

    #[test]
    fn a_misheard_word_goes_to_the_job_and_back() {
        let candidate = WordListMatch {
            heard: "dany wer".to_string(),
            term: "DanyWhere".to_string(),
        };
        let carried = JobMisheard::from(&candidate);
        assert_eq!(
            carried,
            JobMisheard {
                heard: "dany wer".to_string(),
                term: "DanyWhere".to_string()
            }
        );
        assert_eq!(WordListMatch::from(&carried), candidate);
    }
}
