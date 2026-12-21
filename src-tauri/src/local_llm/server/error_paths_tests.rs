//! Two ways the local model failed a dictation: a helper that still loaded
//! was ended once a request had waited for it as long as it may, and a
//! request for another model (a profile that came to the front) ended the
//! helper under a request that still waited for its answer.

use super::testing::*;
use super::*;
use std::sync::atomic::Ordering;
use std::sync::Arc;

const A: &str = "/m/a.gguf";
const B: &str = "/m/b.gguf";

/// Waits until `done` holds, at most 5 s.
async fn until(done: impl Fn() -> bool) {
    let waited = Instant::now();
    while !done() && waited.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

// Case A: a large model on a slow disk loads longer than a dictation may
// wait. The dictation gives up and goes the way of a failed
// post-processing; the helper loads on, and the next dictation finds it.
#[tokio::test]
async fn a_helper_that_loads_longer_than_a_request_waits_goes_on_loading() {
    let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
    let launches = launcher.launches.clone();
    let alive = launcher.alive.clone();
    let loading = launcher.load_gate.clone();
    loading.close();
    let server = server(launcher, Duration::from_millis(600));
    let first = server
        .ensure(Path::new(HOST), Path::new(A), Asker::Request)
        .await;
    let error = first.expect_err("the request waits no longer than its limit");
    assert!(error.contains("still loading"), "{error}");
    assert!(
        alive.lock().unwrap()[0].load(Ordering::SeqCst),
        "the helper that loads is not ended"
    );
    loading.open();
    let second = server
        .ensure(Path::new(HOST), Path::new(A), Asker::Request)
        .await;
    assert!(second.is_ok(), "{second:?}");
    assert_eq!(launches.load(Ordering::SeqCst), 1, "the same helper");
}

// A request that comes while a load runs waits no longer than its limit
// either: it doesn't queue behind the load's own, longer limit.
#[tokio::test]
async fn a_second_request_during_a_long_load_waits_no_longer_than_its_limit() {
    let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
    let loading = launcher.load_gate.clone();
    loading.close();
    let server = Arc::new(server(launcher, Duration::from_millis(600)));
    let first = tokio::spawn({
        let server = server.clone();
        async move {
            server
                .ensure(Path::new(HOST), Path::new(A), Asker::WarmUp)
                .await
        }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let asked = Instant::now();
    let second = tokio::time::timeout(
        Duration::from_secs(5),
        server.ensure(Path::new(HOST), Path::new(A), Asker::Request),
    )
    .await
    .expect("the second request gives up by its own limit");
    assert!(second.is_err(), "{second:?}");
    assert!(
        asked.elapsed() < Duration::from_millis(1500),
        "{:?}",
        asked.elapsed()
    );
    loading.open();
    let _ = first.await;
}

// Case B: dictation 1 (profile A, local model A) still waits for its
// answer when dictation 2, in a profile with local model B, asks. The
// helper for A isn't ended under the first request; the second waits for
// it and then loads B.
#[tokio::test]
async fn a_request_for_another_model_waits_for_the_running_answer() {
    let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
    let launches = launcher.launches.clone();
    let alive = launcher.alive.clone();
    let server = Arc::new(server(launcher, Duration::from_secs(10)));
    let answering = server.request_runs(Path::new(A));
    server
        .ensure(Path::new(HOST), Path::new(A), Asker::Request)
        .await
        .unwrap();
    let other = tokio::spawn({
        let server = server.clone();
        async move {
            let _runs = server.request_runs(Path::new(B));
            server
                .ensure(Path::new(HOST), Path::new(B), Asker::Request)
                .await
        }
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        alive.lock().unwrap()[0].load(Ordering::SeqCst),
        "the helper answering the first request runs on"
    );
    assert_eq!(launches.load(Ordering::SeqCst), 1);
    drop(answering);
    let endpoint = tokio::time::timeout(Duration::from_secs(5), other)
        .await
        .expect("the second request goes on once the answer is in")
        .unwrap();
    assert!(endpoint.is_ok(), "{endpoint:?}");
    assert_eq!(launches.load(Ordering::SeqCst), 2);
    until(|| !alive.lock().unwrap()[0].load(Ordering::SeqCst)).await;
    assert!(!alive.lock().unwrap()[0].load(Ordering::SeqCst));
    let (_, model) = server.endpoint_and_model().await.unwrap();
    assert_eq!(model, PathBuf::from(B));
}

// The wait has a limit: an answer that doesn't come keeps its helper, and
// the request for the other model fails with its reason.
#[tokio::test]
async fn a_request_for_another_model_gives_up_rather_than_end_an_answer() {
    let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
    let launches = launcher.launches.clone();
    let alive = launcher.alive.clone();
    let server = server(launcher, Duration::from_millis(600));
    let _answering = server.request_runs(Path::new(A));
    server
        .ensure(Path::new(HOST), Path::new(A), Asker::Request)
        .await
        .unwrap();
    let _runs = server.request_runs(Path::new(B));
    let other = tokio::time::timeout(
        Duration::from_secs(5),
        server.ensure(Path::new(HOST), Path::new(B), Asker::Request),
    )
    .await
    .expect("the request gives up by its own limit");
    let error = other.expect_err("the first answer is not ended");
    assert!(error.contains("answers"), "{error}");
    assert!(alive.lock().unwrap()[0].load(Ordering::SeqCst));
    assert_eq!(launches.load(Ordering::SeqCst), 1);
}

// Two requests for the same other model don't wait for each other: only a
// request on the model that runs holds its helper.
#[tokio::test]
async fn requests_for_the_model_to_come_hold_nothing() {
    let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
    let launches = launcher.launches.clone();
    let server = Arc::new(server(launcher, Duration::from_millis(600)));
    server
        .ensure(Path::new(HOST), Path::new(A), Asker::Request)
        .await
        .unwrap();
    let _waiting_for_b = server.request_runs(Path::new(B));
    let _runs = server.request_runs(Path::new(B));
    let endpoint = server
        .ensure(Path::new(HOST), Path::new(B), Asker::Request)
        .await;
    assert!(endpoint.is_ok(), "{endpoint:?}");
    assert_eq!(launches.load(Ordering::SeqCst), 2);
}
