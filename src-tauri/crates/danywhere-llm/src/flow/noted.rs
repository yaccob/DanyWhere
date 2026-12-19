//! DanyWhere: a model whose requests are noted as they go out, so whoever
//! runs a post-processing that gave no text still has the request it sent
//! and how long it took, for History's failed step
//! (`danywhere_core::failed_step`). A request asked twice (with the schema,
//! then as one message) is noted as the last one that went out, as a
//! post-processing that gave a text keeps it ([`super::Done::request`]).
//! The note lives outside the request's future, so it outlasts a time
//! limit that drops it, and a cancel.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use danywhere_core::dictation_context::ContextBlock;
use danywhere_core::history_versions::SentRequest;

use super::{Answer, AskError, Model};

/// What went out to a model, as [`Noted`] tells it.
#[derive(Debug, Default)]
pub struct SentLog {
    noted: Mutex<Noting>,
}

#[derive(Debug, Default)]
struct Noting {
    /// The last request that went out: its system message, if it had one,
    /// and its user message or the one message.
    request: Option<(Option<String>, String)>,
    /// When the first try began.
    began: Option<Instant>,
    /// When the last try ended; `None` while one is under way.
    ended: Option<Instant>,
}

impl SentLog {
    fn noting(&self) -> std::sync::MutexGuard<'_, Noting> {
        self.noted
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The last request that went out, with the earlier entries `context`
    /// carried, as History's step keeps one; `None`: nothing went out.
    pub fn request(&self, context: Option<&ContextBlock>) -> Option<SentRequest> {
        let noting = self.noting();
        let (system, user) = noting.request.as_ref()?;
        Some(super::sent_request(system.as_deref(), user, context))
    }

    /// How long the tries took, from the first one's start to the last
    /// one's end, or to now while one is under way; `None`: none began.
    pub fn took(&self) -> Option<Duration> {
        let noting = self.noting();
        let began = noting.began?;
        Some(noting.ended.unwrap_or_else(Instant::now) - began)
    }

    /// A try with `request` goes out now.
    fn begin(&self, request: (Option<String>, String)) {
        let mut noting = self.noting();
        noting.request = Some(request);
        noting.began.get_or_insert_with(Instant::now);
        noting.ended = None;
    }

    /// The try under way ended.
    fn end(&self) {
        self.noting().ended = Some(Instant::now());
    }
}

/// `model`, its requests noted in `log` as they go out and its tries timed.
pub struct Noted<'a, M> {
    pub model: &'a M,
    pub log: &'a SentLog,
}

impl<M: Model> Model for Noted<'_, M> {
    fn provider_id(&self) -> &str {
        self.model.provider_id()
    }

    fn structured(&self) -> bool {
        self.model.structured()
    }

    async fn ask_structured(
        &self,
        system: String,
        user: String,
        schema: serde_json::Value,
        answer_limit: Option<u64>,
    ) -> Result<Answer, AskError> {
        self.log.begin((Some(system.clone()), user.clone()));
        let result = self
            .model
            .ask_structured(system, user, schema, answer_limit)
            .await;
        self.log.end();
        result
    }

    async fn ask(&self, message: String, answer_limit: Option<u64>) -> Result<Answer, AskError> {
        self.log.begin((None, message.clone()));
        let result = self.model.ask(message, answer_limit).await;
        self.log.end();
        result
    }

    fn answer_unusable(&self, answer: &str) {
        self.model.answer_unusable(answer);
    }
}
