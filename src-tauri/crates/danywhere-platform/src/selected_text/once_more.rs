//! DanyWhere: a call into another application asked once more where it
//! ran out of time, for Windows' UI Automation, whose calls end with
//! `UIA_E_TIMEOUT` when the application's thread doesn't answer within the
//! port's limit. On a busy computer that happens to a call now and then,
//! and the same call asked at once answers (measured on GitHub's Windows
//! runner under load: every call asked again answered). Any other error is
//! believed, and a call is asked at most twice. No `cfg` here.

/// `call`, and once more where its first answer is an error `timed_out`
/// says ran out of time.
pub fn once_more_after_timeout<T, E>(
    timed_out: impl Fn(&E) -> bool,
    mut call: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    match call() {
        Err(error) if timed_out(&error) => call(),
        answer => answer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const TIMEOUT: i32 = 1;
    const GONE: i32 = 2;

    type Answer = Result<&'static str, i32>;

    /// A call that answers `answers` one after the other: its answer and
    /// how often it was asked.
    fn ask(answers: &[Answer]) -> (Answer, usize) {
        let left = RefCell::new(answers.iter().rev().cloned().collect::<Vec<_>>());
        let asked = RefCell::new(0);
        let answer = once_more_after_timeout(
            |code| *code == TIMEOUT,
            || {
                *asked.borrow_mut() += 1;
                left.borrow_mut()
                    .pop()
                    .expect("asked more often than it answers")
            },
        );
        (answer, asked.into_inner())
    }

    #[test]
    fn an_answer_is_taken_at_once() {
        assert_eq!(ask(&[Ok("parent")]), (Ok("parent"), 1));
    }

    #[test]
    fn a_call_that_ran_out_of_time_is_asked_once_more() {
        assert_eq!(ask(&[Err(TIMEOUT), Ok("parent")]), (Ok("parent"), 2));
    }

    #[test]
    fn a_second_timeout_is_the_answer() {
        assert_eq!(ask(&[Err(TIMEOUT), Err(TIMEOUT)]), (Err(TIMEOUT), 2));
    }

    #[test]
    fn another_error_is_believed() {
        assert_eq!(ask(&[Err(GONE)]), (Err(GONE), 1));
        assert_eq!(ask(&[Err(TIMEOUT), Err(GONE)]), (Err(GONE), 2));
    }
}
