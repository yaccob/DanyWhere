//! DanyWhere: a model whose tries are told to a log, so whoever runs a
//! post-processing knows whether a request that gave no text reached it.

use danywhere_core::failed_request::{ReachLog, Reached};

use super::{Answer, AskError, Model};

/// DanyWhere: `model`, its tries told to `log` as they begin and end
/// (`danywhere_core::failed_request::ReachLog`): whoever runs a
/// post-processing learns from it whether a request that gave no text
/// reached the model, for History's line "Sent". A try ends as far as its
/// result says ([`reached_by`]); one still under way when its caller stops
/// waiting may have reached it.
pub struct Logged<'a, M> {
    pub model: &'a M,
    pub log: &'a ReachLog,
}

/// How far a try that ended with `result` got: an answer came from whoever
/// got the request; a failure as its reason says
/// (`FailureReason::reached`).
pub fn reached_by(result: &Result<Answer, AskError>) -> Reached {
    match result {
        Ok(_) => Reached::Yes,
        Err(AskError::Failed(reason) | AskError::Final(reason)) => reason.reached(),
    }
}

impl<M: Model> Model for Logged<'_, M> {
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
        self.log.begin();
        let result = self
            .model
            .ask_structured(system, user, schema, answer_limit)
            .await;
        self.log.end(reached_by(&result));
        result
    }

    async fn ask(&self, message: String, answer_limit: Option<u64>) -> Result<Answer, AskError> {
        self.log.begin();
        let result = self.model.ask(message, answer_limit).await;
        self.log.end(reached_by(&result));
        result
    }

    fn answer_unusable(&self, answer: &str) {
        self.log.answer_unusable(answer);
        self.model.answer_unusable(answer);
    }
}
