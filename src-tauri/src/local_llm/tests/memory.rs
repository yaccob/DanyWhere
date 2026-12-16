//! The local model's helper without memory: a game or another model holds
//! the graphics memory while it loads (`danywhere_core::memory_shortage`).

use super::*;

/// A dictation of the local model, as `a_helper_that_does_not_start_is_started_once`
/// asks it.
fn local_dictation() -> danywhere_llm::flow::Request<'static> {
    danywhere_llm::flow::Request {
        text: "heute ist ein schöner tag",
        instruction: None,
        instructions: "Correct the punctuation.",
        known_terms: &[],
        misheard: &[],
        context: None,
        time_limit: Some(Duration::from_secs(60)),
    }
}

// A game holds the graphics memory while the warm-up at a recording's
// start loads the model: the warm-up fails, and the dictation that
// needs the model starts it again and gets its text.
#[tokio::test]
async fn a_warm_up_without_memory_does_not_spoil_the_next_dictation() {
    let dir = tempfile::tempdir().unwrap();
    let paths = downloaded(dir.path());
    let launcher = FakeLauncher::new(Behaviour::ExitsOutOfMemory);
    let (launches, behaviour) = (launcher.launches.clone(), launcher.behaviour.clone());
    let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(5));
    let local = provider(PROVIDER_ID, BASE_URL);
    let error = resolve_with(
        Some(&server),
        Some(&paths),
        true,
        catalog::models(),
        &local,
        "",
        "gemma-4-12b",
        Asker::WarmUp,
    )
    .await
    .unwrap_err();
    assert_eq!(
        danywhere_core::post_process_failure::classify_provider_error(PROVIDER_ID, &error, false),
        danywhere_core::post_process_failure::FailureReason::TooLittleMemory,
        "{error}"
    );
    // The game has ended.
    *behaviour.lock().unwrap() = Behaviour::LoadsAfter(0);
    let model = AskedLocally {
        server: &server,
        paths: &paths,
        provider: local,
    };
    let outcome = danywhere_llm::flow::run(&local_dictation(), &model).await;
    let danywhere_llm::flow::Outcome::Done(done) = outcome else {
        panic!("no text: {outcome:?}");
    };
    assert_eq!(done.text, server::testing::CHAT_TEXT);
    assert_eq!(launches.load(Ordering::SeqCst), 2);
}

// A dictation whose load finds the graphics memory held starts the
// helper once more after the pause: with the memory free by then it
// gets its text, without it the notice names the memory.
#[tokio::test]
async fn a_dictation_whose_load_had_no_memory_starts_the_helper_once_more() {
    for freed in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded(dir.path());
        let launcher = FakeLauncher::new(Behaviour::ExitsOutOfMemory);
        let (launches, behaviour) = (launcher.launches.clone(), launcher.behaviour.clone());
        let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(5));
        let model = AskedLocally {
            server: &server,
            paths: &paths,
            provider: provider(PROVIDER_ID, BASE_URL),
        };
        let frees = async {
            while launches.load(Ordering::SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            if freed {
                *behaviour.lock().unwrap() = Behaviour::LoadsAfter(0);
            }
            std::future::pending::<()>().await
        };
        let request = local_dictation();
        let began = std::time::Instant::now();
        let outcome = tokio::select! {
            outcome = danywhere_llm::flow::run(&request, &model) => outcome,
            () = frees => unreachable!(),
        };
        let took = began.elapsed();
        assert_eq!(launches.load(Ordering::SeqCst), 2, "freed: {freed}");
        assert!(took >= danywhere_llm::flow::MEMORY_PAUSE, "{took:?}");
        match outcome {
            danywhere_llm::flow::Outcome::Done(done) if freed => {
                assert_eq!(done.text, server::testing::CHAT_TEXT);
            }
            danywhere_llm::flow::Outcome::Failed(
                danywhere_core::post_process_failure::FailureReason::TooLittleMemory,
            ) if !freed => {}
            other => panic!("freed: {freed}: {other:?}"),
        }
    }
}
