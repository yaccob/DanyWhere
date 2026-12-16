//! DanyWhere: a job that checks the word lists' names
//! (`post_process_job::Job::name_check`), as a server runs it with its
//! model: the check's own question (`word_list_check::SYSTEM_PROMPT`,
//! `user_content`, `answer_schema`), asked as the app asks a provider for
//! it, with the schema first and as one message where that failed. The
//! job's answer is the model's words as they came; the computer that made
//! the job reads the numbers out of them (`word_list_check`), so a model
//! that answers nonsense changes nothing there.
//!
//! The question carries the transcript and the candidates only, whatever
//! else a job could carry: no prompt, instruction, context or terms.

use std::time::Duration;

use danywhere_core::history_versions::SentRequest;
use danywhere_core::llm_timeouts;
use danywhere_core::post_process_failure::FailureReason;
use danywhere_core::post_process_job::{Job, NameCheck};
use danywhere_core::transcript_text::WordListMatch;
use danywhere_core::word_list_check::{answer_schema, user_content, SYSTEM_PROMPT};
use log::warn;

use super::{asks_again, Answer, AskError, Done, Model, Outcome};

/// Asks `model` the check of `check` about `job`'s text, within the job's
/// time limit. `Skipped` without a candidate or a text: nobody is asked.
pub(super) async fn run<M: Model>(job: &Job, check: &NameCheck, model: &M) -> Outcome {
    let candidates: Vec<WordListMatch> = check
        .candidates
        .iter()
        .map(|candidate| WordListMatch {
            heard: candidate.heard.clone(),
            term: candidate.term.clone(),
        })
        .collect();
    if candidates.is_empty() || job.text.trim().is_empty() {
        return Outcome::Skipped;
    }
    let asked = ask(model, user_content(&job.text, &candidates));
    let answered = if job.time_limit_ms > 0 {
        let limit = Duration::from_millis(job.time_limit_ms);
        match llm_timeouts::within_limit_once_ready(limit, asked).await {
            Ok(answered) => answered,
            Err(_) => {
                warn!("The word list check timed out after {limit:?}");
                return Outcome::TimedOut(limit);
            }
        }
    } else {
        asked.await
    };
    match answered {
        Ok((text, request)) => Outcome::Done(Done {
            text,
            request,
            prompt: SYSTEM_PROMPT.to_string(),
            effort_refused: false,
        }),
        Err(reason) => Outcome::Failed(reason),
    }
}

/// The question with the schema where the model takes one, and as one
/// message where it doesn't or where that failed for a reason the message
/// may not meet (`asks_again`). The answer's words, and the request as it
/// went out.
async fn ask<M: Model>(model: &M, user: String) -> Result<(String, SentRequest), FailureReason> {
    if model.structured() {
        let answer = model
            .ask_structured(
                SYSTEM_PROMPT.to_string(),
                user.clone(),
                answer_schema(),
                None,
            )
            .await;
        match answer {
            Ok(answer) => {
                let request = SentRequest {
                    system: Some(SYSTEM_PROMPT.to_string()),
                    user,
                    context_entry_ids: Vec::new(),
                };
                return content(answer).map(|text| (text, request));
            }
            Err(AskError::Failed(reason)) if asks_again(model.provider_id(), &reason) => {
                warn!("The word list check with the schema failed ({reason:?}); asking in one message");
            }
            Err(AskError::Failed(reason) | AskError::Final(reason)) => return Err(reason),
        }
    }
    let message = format!("{SYSTEM_PROMPT}\n\n{user}");
    let answer = model.ask(message.clone(), None).await;
    let request = SentRequest {
        system: None,
        user: message,
        context_entry_ids: Vec::new(),
    };
    match answer {
        Ok(answer) => content(answer).map(|text| (text, request)),
        Err(AskError::Failed(reason) | AskError::Final(reason)) => Err(reason),
    }
}

/// The words of `answer`; an answer without any gave nothing.
fn content(answer: Answer) -> Result<String, FailureReason> {
    answer
        .content
        .filter(|content| !content.trim().is_empty())
        .ok_or(FailureReason::EmptyReply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::{run_job, AnswerForm};
    use danywhere_core::post_process_job::{JobContext, JobMisheard, JobPrompt};
    use danywhere_core::runtime::block_on;
    use std::sync::Mutex;

    /// What the fake model was asked: the system message (`None` for one
    /// message), the user's message and whether a schema came along.
    type Asked = (Option<String>, String, bool);

    /// A model that answers in turn and keeps what it was asked.
    struct Scripted {
        structured: bool,
        answers: Mutex<Vec<Result<Option<String>, AskError>>>,
        asked: Mutex<Vec<Asked>>,
    }

    impl Scripted {
        fn new(structured: bool, answers: Vec<Result<Option<String>, AskError>>) -> Self {
            Self {
                structured,
                answers: Mutex::new(answers),
                asked: Mutex::default(),
            }
        }

        fn next(&self) -> Result<Answer, AskError> {
            let mut answers = self.answers.lock().unwrap();
            let answer = if answers.is_empty() {
                Err(AskError::Final(FailureReason::EmptyReply))
            } else {
                answers.remove(0)
            };
            answer.map(|content| Answer {
                content,
                effort_ignored: false,
                form: AnswerForm::Json,
            })
        }

        fn asked(&self) -> Vec<Asked> {
            self.asked.lock().unwrap().clone()
        }
    }

    impl Model for Scripted {
        fn provider_id(&self) -> &str {
            "sharplight"
        }

        fn structured(&self) -> bool {
            self.structured
        }

        async fn ask_structured(
            &self,
            system: String,
            user: String,
            _schema: serde_json::Value,
            _answer_limit: Option<u64>,
        ) -> Result<Answer, AskError> {
            self.asked.lock().unwrap().push((Some(system), user, true));
            self.next()
        }

        async fn ask(
            &self,
            message: String,
            _answer_limit: Option<u64>,
        ) -> Result<Answer, AskError> {
            self.asked.lock().unwrap().push((None, message, false));
            self.next()
        }
    }

    const HEARD: &str = "Deniware zeigt das Bild.";

    fn misheard(heard: &str, term: &str) -> JobMisheard {
        JobMisheard {
            heard: heard.to_string(),
            term: term.to_string(),
        }
    }

    fn check_job() -> Job {
        Job {
            text: HEARD.to_string(),
            name_check: Some(NameCheck {
                candidates: vec![misheard("Deniware", "DanyWhere"), misheard("Bild", "Build")],
            }),
            ..Job::default()
        }
    }

    fn the_question() -> String {
        user_content(
            HEARD,
            &[
                WordListMatch {
                    heard: "Deniware".to_string(),
                    term: "DanyWhere".to_string(),
                },
                WordListMatch {
                    heard: "Bild".to_string(),
                    term: "Build".to_string(),
                },
            ],
        )
    }

    #[test]
    fn a_name_check_job_asks_the_checks_question_and_answers_with_the_models_words() {
        let model = Scripted::new(true, vec![Ok(Some("{\"replace\": [1]}".to_string()))]);
        let Outcome::Done(done) = block_on(run_job(&check_job(), &model)) else {
            panic!("no answer");
        };
        assert_eq!(done.text, "{\"replace\": [1]}");
        assert_eq!(
            model.asked(),
            vec![(Some(SYSTEM_PROMPT.to_string()), the_question(), true)]
        );
        assert_eq!(done.request.system.as_deref(), Some(SYSTEM_PROMPT));
        assert_eq!(done.request.user, the_question());
    }

    /// Criterion 5 of the check over a server: the request holds what the
    /// check needs and no more, whatever else the job carries.
    #[test]
    fn the_question_carries_no_prompt_instruction_context_or_terms() {
        let mut job = check_job();
        job.instruction = Some("SPOKEN-INSTRUCTION".to_string());
        job.prompts = vec![JobPrompt {
            name: "P".to_string(),
            text: "PROMPT-TEXT".to_string(),
        }];
        job.known_terms = vec!["KNOWN-TERM".to_string()];
        job.context = Some(JobContext {
            earlier: vec!["EARLIER-DICTATION".to_string()],
            ..JobContext::default()
        });
        let model = Scripted::new(true, vec![Ok(Some("{\"replace\": []}".to_string()))]);
        let _ = block_on(run_job(&job, &model));
        let asked = model.asked();
        assert_eq!(asked.len(), 1);
        for word in [
            "SPOKEN-INSTRUCTION",
            "PROMPT-TEXT",
            "KNOWN-TERM",
            "EARLIER-DICTATION",
        ] {
            assert!(
                !asked[0].0.clone().unwrap_or_default().contains(word),
                "{word}"
            );
            assert!(!asked[0].1.contains(word), "{word}");
        }
    }

    #[test]
    fn a_failed_question_with_the_schema_is_asked_once_more_as_one_message() {
        let model = Scripted::new(
            true,
            vec![
                Err(AskError::Failed(FailureReason::Status(400))),
                Ok(Some("Sure: {\"replace\": [2]}".to_string())),
            ],
        );
        let Outcome::Done(done) = block_on(run_job(&check_job(), &model)) else {
            panic!("no answer");
        };
        assert_eq!(done.text, "Sure: {\"replace\": [2]}");
        let asked = model.asked();
        assert_eq!(asked.len(), 2);
        assert_eq!(
            asked[1],
            (
                None,
                format!("{SYSTEM_PROMPT}\n\n{}", the_question()),
                false
            )
        );
        // A model without a schema is asked in one message at once.
        let model = Scripted::new(false, vec![Ok(Some("{\"replace\": []}".to_string()))]);
        let _ = block_on(run_job(&check_job(), &model));
        assert_eq!(model.asked().len(), 1);
        assert!(!model.asked()[0].2);
    }

    #[test]
    fn a_failure_an_empty_answer_or_nothing_to_check_gives_no_text() {
        let model = Scripted::new(true, vec![Err(AskError::Final(FailureReason::Status(401)))]);
        assert_eq!(
            block_on(run_job(&check_job(), &model)),
            Outcome::Failed(FailureReason::Status(401))
        );
        let model = Scripted::new(true, vec![Ok(None)]);
        assert_eq!(
            block_on(run_job(&check_job(), &model)),
            Outcome::Failed(FailureReason::EmptyReply)
        );
        let model = Scripted::new(true, Vec::new());
        let mut nothing = check_job();
        nothing.name_check = Some(NameCheck::default());
        assert_eq!(block_on(run_job(&nothing, &model)), Outcome::Skipped);
        assert!(model.asked().is_empty());
    }
}
