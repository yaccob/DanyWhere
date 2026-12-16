//! A model on this computer that had too little memory, since another
//! program holds the graphics memory: asked once more after a pause, within
//! the time limit, and never past it.

use super::*;
use danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID;

fn no_memory() -> Result<Answer, AskError> {
    Err(AskError::Failed(FailureReason::TooLittleMemory))
}

/// A dictation of [`SPOKEN`] under `limit`.
fn limited(limit: Option<Duration>) -> Request<'static> {
    Request {
        time_limit: limit,
        ..dictation(SPOKEN)
    }
}

#[tokio::test(start_paused = true)]
async fn too_little_memory_is_asked_once_more_after_a_pause() {
    let model = Scripted::new(
        LOCAL_MODEL_PROVIDER_ID,
        true,
        vec![no_memory(), json(WRITTEN)],
    );
    let began = tokio::time::Instant::now();
    let done = done(run(&limited(Some(Duration::from_secs(60))), &model).await);
    assert_eq!(done.text, WRITTEN);
    assert_eq!(began.elapsed(), MEMORY_PAUSE);
    let asked = model.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    // The same request both times, with its schema.
    assert_eq!(structured(&asked, 0), structured(&asked, 1));
}

#[tokio::test(start_paused = true)]
async fn too_little_memory_twice_ends_with_its_reason() {
    let model = Scripted::new(
        LOCAL_MODEL_PROVIDER_ID,
        true,
        vec![no_memory(), no_memory()],
    );
    let began = tokio::time::Instant::now();
    let outcome = run(&limited(Some(Duration::from_secs(60))), &model).await;
    assert_eq!(outcome, Outcome::Failed(FailureReason::TooLittleMemory));
    assert_eq!(began.elapsed(), MEMORY_PAUSE);
    assert_eq!(model.asked().len(), 2, "not a third time");
}

#[tokio::test(start_paused = true)]
async fn without_a_limit_it_is_asked_once_more_too() {
    let model = Scripted::new(
        LOCAL_MODEL_PROVIDER_ID,
        false,
        vec![no_memory(), text(WRITTEN)],
    );
    let done = done(run(&limited(None), &model).await);
    assert_eq!(done.text, WRITTEN);
    assert_eq!(model.asked().len(), 2);
}

// A cancel drops the post-processing: the pause ends with it, and nothing
// is asked again.
#[tokio::test(start_paused = true)]
async fn a_cancel_during_the_pause_ends_it_at_once() {
    let model = Scripted::new(
        LOCAL_MODEL_PROVIDER_ID,
        true,
        vec![no_memory(), json(WRITTEN)],
    );
    let request = limited(Some(Duration::from_secs(60)));
    let (cancel, cancelled) = tokio::sync::oneshot::channel::<()>();
    let began = tokio::time::Instant::now();
    let canceller = async {
        tokio::time::sleep(MEMORY_PAUSE / 4).await;
        let _ = cancel.send(());
        std::future::pending::<()>().await;
    };
    tokio::select! {
        outcome = run(&request, &model) => panic!("it ended by itself: {outcome:?}"),
        _ = cancelled => {}
        () = canceller => {}
    }
    assert_eq!(began.elapsed(), MEMORY_PAUSE / 4);
    // Long after the pause would have ended, still one request.
    tokio::time::sleep(MEMORY_PAUSE * 4).await;
    assert_eq!(model.asked().len(), 1);
}

// Where less of the limit is left than the pause, nobody waits for it: the
// reason comes at once.
#[tokio::test(start_paused = true)]
async fn a_limit_nearly_used_up_is_not_waited_for() {
    let limit = Duration::from_secs(10);
    let mut model = Scripted::new(LOCAL_MODEL_PROVIDER_ID, true, vec![no_memory()]);
    model.takes = limit - MEMORY_PAUSE / 2;
    let began = tokio::time::Instant::now();
    let outcome = run(&limited(Some(limit)), &model).await;
    assert_eq!(outcome, Outcome::Failed(FailureReason::TooLittleMemory));
    assert_eq!(began.elapsed(), model.takes);
    assert_eq!(model.asked().len(), 1);
}

// The second try ends with the limit, and says why the first failed rather
// than that the time ran out.
#[tokio::test(start_paused = true)]
async fn the_second_try_ends_with_the_limit() {
    let limit = Duration::from_secs(10);
    let mut model = Scripted::new(
        LOCAL_MODEL_PROVIDER_ID,
        true,
        vec![no_memory(), json(WRITTEN)],
    );
    model.takes = Duration::from_secs(5);
    let began = tokio::time::Instant::now();
    let outcome = run(&limited(Some(limit)), &model).await;
    assert_eq!(outcome, Outcome::Failed(FailureReason::TooLittleMemory));
    assert_eq!(began.elapsed(), limit);
    assert_eq!(model.asked().len(), 2);
}

// The app keeps the limit itself, around [`ask`]: the same bounds hold.
#[tokio::test(start_paused = true)]
async fn under_the_caller_s_limit_the_second_try_ends_with_it() {
    let limit = Duration::from_secs(10);
    let mut model = Scripted::new(
        LOCAL_MODEL_PROVIDER_ID,
        true,
        vec![no_memory(), json(WRITTEN)],
    );
    model.takes = Duration::from_secs(5);
    let began = tokio::time::Instant::now();
    let answered = llm_timeouts::within_limit_once_ready(limit, ask(&limited(None), &model)).await;
    assert_eq!(answered, Ok(Err(FailureReason::TooLittleMemory)));
    assert_eq!(began.elapsed(), limit);
}

// Any other failure of the model on this computer is not asked again.
#[tokio::test(start_paused = true)]
async fn another_failure_is_not_waited_for() {
    for reason in [
        FailureReason::Status(500),
        FailureReason::Other("The model's tensor 'a' can't be read".to_string()),
        FailureReason::TooLongForLocalModel,
        FailureReason::Unreachable,
    ] {
        let model = Scripted::new(
            LOCAL_MODEL_PROVIDER_ID,
            true,
            vec![Err(AskError::Failed(reason.clone())), json(WRITTEN)],
        );
        let began = tokio::time::Instant::now();
        let outcome = run(&limited(Some(Duration::from_secs(60))), &model).await;
        assert_eq!(outcome, Outcome::Failed(reason.clone()));
        assert_eq!(began.elapsed(), Duration::ZERO, "{reason:?}");
        assert_eq!(model.asked().len(), 1, "{reason:?}");
    }
}

// The log says that it waits and asks again, and nothing of the dictation.
#[tokio::test(start_paused = true)]
async fn the_log_holds_nothing_of_the_text() {
    danywhere_core::log_capture::start();
    let before = danywhere_core::log_capture::mine().len();
    let model = Scripted::new(
        LOCAL_MODEL_PROVIDER_ID,
        true,
        vec![no_memory(), no_memory()],
    );
    let outcome = run(&dictation(SPOKEN), &model).await;
    assert_eq!(outcome, Outcome::Failed(FailureReason::TooLittleMemory));
    let lines = danywhere_core::log_capture::mine().split_off(before);
    assert!(
        lines.iter().any(|line| line.contains("too little memory")),
        "{lines:?}"
    );
    for line in &lines {
        assert!(!line.contains("schöner"), "{line}");
    }
}
