//! DanyWhere (user, 2026-12-12, 284 a): one line in the log for each
//! post-processing, with how long it took from the request to the answer
//! and, where the server that ran it says so, how long it waited and
//! computed there; so the user's own log says where a dictation's time
//! went. A line never holds a text: not the dictation's, not the answer's,
//! not a provider's words.

use std::time::Duration;

use danywhere_core::post_process_failure::FailureReason;
use danywhere_core::post_process_job::{JobDone, JobModel};
use danywhere_core::post_process_place::ServerJobError;

/// The line for a post-processing the server `server` (its name, where it
/// gave one) was handed for `model`, `took` from handing it the job to its
/// answer `answer`.
pub(super) fn at_server(
    server: Option<&str>,
    model: &JobModel,
    took: Duration,
    answer: &Result<JobDone, ServerJobError>,
) -> String {
    let at = match server {
        Some(name) => format!("at the server {name}"),
        None => "at the server".to_string(),
    };
    let with = super::on_server::named(model);
    let took = took.as_millis();
    match answer {
        Ok(done) => {
            let times = if done.waited_ms == 0 && done.ms == 0 {
                "the server reports no times of its own".to_string()
            } else {
                format!(
                    "the server reports {} ms waiting for its model and {} ms computing",
                    done.waited_ms, done.ms
                )
            };
            format!("Post-processing answered after {took} ms from the request {at}, with {with}; {times}")
        }
        // The error's codes only: nothing of the dictation or the server's
        // words.
        Err(error) => format!(
            "Post-processing gave no text after {took} ms from the request {at}, with {with}: {error:?}"
        ),
    }
}

/// The line for a post-processing this computer asked of `provider`'s
/// `model`, `took` from the request to the answer `answer`: a text
/// (`Some`), nothing to ask for (`None`), or why it failed.
pub(super) fn from_here<T>(
    provider: &str,
    model: &str,
    took: Duration,
    answer: &Result<Option<T>, FailureReason>,
) -> String {
    let with = format!("with the provider {provider} and the model {model}");
    let took = took.as_millis();
    match answer {
        Ok(Some(_)) => {
            format!("Post-processing answered after {took} ms from the request from this computer, {with}")
        }
        Ok(None) => format!("Post-processing asked for nothing after {took} ms from this computer, {with}"),
        Err(reason) => format!(
            "Post-processing gave no text after {took} ms from the request from this computer, {with}: {reason:?}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::post_process_job::JobRequest;
    use danywhere_core::server_protocol::ErrorCode;

    const DICTATED: &str = "Zitronenfalter am See";

    fn gemma() -> JobModel {
        JobModel::Own {
            id: "gemma-4-26b-a4b".to_string(),
        }
    }

    fn done(waited_ms: u64, ms: u64) -> JobDone {
        JobDone {
            text: format!("{DICTATED}."),
            request: JobRequest {
                system: Some("Fix the punctuation.".to_string()),
                user: DICTATED.to_string(),
            },
            prompt: "Fix the punctuation.".to_string(),
            effort_refused: false,
            waited_ms,
            ms,
        }
    }

    #[test]
    fn a_sharplight_server_s_answer_says_how_long_the_request_took_and_that_it_reports_no_times() {
        let line = at_server(
            Some("api.danywhere.net"),
            &gemma(),
            Duration::from_millis(5676),
            &Ok(done(0, 0)),
        );
        assert_eq!(
            line,
            "Post-processing answered after 5676 ms from the request at the server \
             api.danywhere.net, with the server's own model gemma-4-26b-a4b; the server \
             reports no times of its own"
        );
    }

    #[test]
    fn a_danywhere_server_s_answer_says_what_it_reports_of_its_own_times() {
        let line = at_server(
            Some("trooper"),
            &gemma(),
            Duration::from_millis(2_350),
            &Ok(done(12, 2_242)),
        );
        assert_eq!(
            line,
            "Post-processing answered after 2350 ms from the request at the server trooper, \
             with the server's own model gemma-4-26b-a4b; the server reports 12 ms waiting \
             for its model and 2242 ms computing"
        );
    }

    #[test]
    fn a_server_that_gave_no_text_says_after_how_long_and_why() {
        let line = at_server(
            None,
            &gemma(),
            Duration::from_millis(30_001),
            &Err(ServerJobError::Refused(ErrorCode::QueueFull)),
        );
        assert_eq!(
            line,
            "Post-processing gave no text after 30001 ms from the request at the server, \
             with the server's own model gemma-4-26b-a4b: Refused(QueueFull)"
        );
    }

    #[test]
    fn a_job_handed_on_names_the_provider_and_never_its_key() {
        let forwarded = JobModel::Forwarded {
            provider: "anthropic".to_string(),
            model: "claude-haiku".to_string(),
            api_key: danywhere_core::settings::Secret::new("sk-ant-SECRET"),
        };
        let line = at_server(
            Some("trooper"),
            &forwarded,
            Duration::from_millis(900),
            &Ok(done(0, 850)),
        );
        assert!(
            line.contains("the provider anthropic with the model claude-haiku"),
            "{line}"
        );
        assert!(!line.contains("SECRET"), "{line}");
    }

    #[test]
    fn this_computer_s_request_says_how_long_it_took_and_with_whom() {
        assert_eq!(
            from_here(
                "anthropic",
                "claude-haiku",
                Duration::from_millis(2_050),
                &Ok(Some(()))
            ),
            "Post-processing answered after 2050 ms from the request from this computer, \
             with the provider anthropic and the model claude-haiku"
        );
        assert_eq!(
            from_here::<()>(
                "anthropic",
                "claude-haiku",
                Duration::from_millis(15_000),
                &Err(FailureReason::Timeout)
            ),
            "Post-processing gave no text after 15000 ms from the request from this computer, \
             with the provider anthropic and the model claude-haiku: Timeout"
        );
        assert_eq!(
            from_here::<()>(
                "anthropic",
                "claude-haiku",
                Duration::from_millis(3),
                &Ok(None)
            ),
            "Post-processing asked for nothing after 3 ms from this computer, \
             with the provider anthropic and the model claude-haiku"
        );
    }

    #[test]
    fn no_line_holds_a_text() {
        for line in [
            at_server(
                Some("trooper"),
                &gemma(),
                Duration::from_millis(1),
                &Ok(done(1, 1)),
            ),
            from_here(
                "openai",
                "gpt",
                Duration::from_millis(1),
                &Ok(Some(DICTATED.to_string())),
            ),
        ] {
            assert!(!line.is_empty());
            assert!(!line.contains("Zitronenfalter"), "{line}");
            assert!(!line.contains("Fix the punctuation"), "{line}");
        }
    }
}
