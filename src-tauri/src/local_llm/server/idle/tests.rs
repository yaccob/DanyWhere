//! The idle time with a clock the test sets (`unload_if_idle` is handed the
//! moment it looks) and a helper that is faked (`super::super::testing`).

use super::super::testing::*;
use super::*;
use crate::local_llm::activity::follow;
use std::sync::atomic::Ordering;

const MODEL: &str = "/m/a.gguf";

fn model() -> &'static Path {
    Path::new(MODEL)
}

/// A server whose helper loads at once, and its launcher's handles.
struct Test {
    server: std::sync::Arc<LocalServer>,
    launches: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    alive: std::sync::Arc<std::sync::Mutex<Vec<std::sync::Arc<std::sync::atomic::AtomicBool>>>>,
    stop_gate: Gate,
    load_gate: Gate,
}

fn test() -> Test {
    test_of(Behaviour::LoadsAfter(0))
}

fn test_of(behaviour: Behaviour) -> Test {
    let launcher = FakeLauncher::new(behaviour);
    Test {
        launches: launcher.launches.clone(),
        alive: launcher.alive.clone(),
        stop_gate: launcher.stop_gate.clone(),
        load_gate: launcher.load_gate.clone(),
        server: std::sync::Arc::new(server(launcher, Duration::from_secs(10))),
    }
}

impl Test {
    async fn ask(&self, asker: Asker) -> Result<Endpoint, String> {
        self.server.ensure(Path::new(HOST), model(), asker).await
    }

    /// A request that loads the model; the moment its idle time ends.
    async fn loaded(&self) -> Instant {
        self.ask(Asker::Request).await.unwrap();
        Instant::now() + IDLE_UNLOAD
    }

    fn launches(&self) -> usize {
        self.launches.load(Ordering::SeqCst)
    }

    fn helper_runs(&self, launch: usize) -> bool {
        self.alive.lock().unwrap()[launch].load(Ordering::SeqCst)
    }

    fn activity(&self) -> LocalModelActivity {
        self.server.activity_at(Instant::now()).activity
    }

    /// The activities the app tells from now on, each change once.
    async fn told(&self) -> std::sync::Arc<std::sync::Mutex<Vec<LocalModelActivity>>> {
        let told = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        tokio::spawn({
            let told = told.clone();
            follow(self.server.subscribe(), move |shown| {
                told.lock().unwrap().push(shown.activity)
            })
        });
        settle().await;
        told
    }

    /// Waits until the activity is `activity`, at most 2 s.
    async fn until(&self, activity: LocalModelActivity) {
        let waited = Instant::now();
        while self.activity() != activity && waited.elapsed() < Duration::from_secs(2) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(self.activity(), activity);
    }
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(50)).await;
}

fn so_far(record: &std::sync::Mutex<Vec<LocalModelActivity>>) -> Vec<LocalModelActivity> {
    record.lock().unwrap().clone()
}

// The idle time ends: the app ends the helper and says so, unloading and
// then not loaded; one step before, nothing happens.
#[tokio::test]
async fn once_the_idle_time_ends_the_model_is_not_loaded() {
    let test = test();
    let ends = test.loaded().await;
    let told = test.told().await;

    test.server
        .unload_if_idle(ends - IDLE_UNLOAD + Duration::from_secs(60), false)
        .await;
    assert!(test.helper_runs(0), "a minute after its use");
    assert_eq!(test.activity(), LocalModelActivity::Ready);

    test.server.unload_if_idle(ends, false).await;
    settle().await;
    assert!(!test.helper_runs(0), "the helper has ended");
    assert_eq!(test.activity(), LocalModelActivity::Idle);
    assert_eq!(
        so_far(&told),
        vec![
            LocalModelActivity::Ready,
            LocalModelActivity::Unloading,
            LocalModelActivity::Idle
        ]
    );
}

// The state no longer guesses by the clock: the model is ready until the
// app has ended its helper, not some minutes before.
#[tokio::test]
async fn the_model_is_ready_until_it_is_unloaded() {
    let test = test();
    let ends = test.loaded().await;
    assert_eq!(
        test.server
            .activity_at(ends - Duration::from_millis(1))
            .activity,
        LocalModelActivity::Ready
    );
}

// Loading again says "loading" until the helper is ready, and a request
// waits meanwhile, which the overlay shows.
#[tokio::test]
async fn loading_again_says_loading_until_it_is_ready() {
    let test = test();
    let ends = test.loaded().await;
    test.server.unload_if_idle(ends, false).await;
    assert_eq!(test.activity(), LocalModelActivity::Idle);

    test.load_gate.close();
    let request = tokio::spawn({
        let server = test.server.clone();
        async move {
            server
                .ensure(Path::new(HOST), model(), Asker::Request)
                .await
        }
    });
    test.until(LocalModelActivity::Loading).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let shown = test.server.activity_at(Instant::now());
    assert_eq!(shown.activity, LocalModelActivity::Loading, "still loading");
    assert!(shown.request_waits);

    test.load_gate.open();
    request.await.unwrap().unwrap();
    assert_eq!(test.activity(), LocalModelActivity::Ready);
    assert_eq!(test.launches(), 2);
}

// A dictation that starts one step before the idle time ends (its warm-up
// at the recording's start) counts as use: the decided unloading is called
// off, and its post-processing finds the model loaded.
#[tokio::test]
async fn a_dictation_one_step_before_the_unloading_keeps_the_model() {
    let test = test();
    let ends = test.loaded().await;
    tokio::time::sleep(Duration::from_millis(5)).await;

    test.ask(Asker::WarmUp).await.unwrap();
    test.server.unload_if_idle(ends, false).await;

    assert!(test.helper_runs(0));
    assert_eq!(test.activity(), LocalModelActivity::Ready);
    test.ask(Asker::Request).await.unwrap();
    assert_eq!(test.launches(), 1, "nothing loaded again");
}

// A dictation that starts while the helper ends: the ending is finished,
// then the model loads at once, while the person speaks, and the
// post-processing gets it.
#[tokio::test]
async fn a_dictation_in_the_middle_of_the_unloading_gets_its_post_processing() {
    let test = test();
    let ends = test.loaded().await;
    test.stop_gate.close();
    let unloading = tokio::spawn({
        let server = test.server.clone();
        async move { server.unload_if_idle(ends, false).await }
    });
    test.until(LocalModelActivity::Unloading).await;

    let warm_up = tokio::spawn({
        let server = test.server.clone();
        async move { server.ensure(Path::new(HOST), model(), Asker::WarmUp).await }
    });
    settle().await;
    assert_eq!(test.launches(), 1, "the ending runs first");
    assert_eq!(test.activity(), LocalModelActivity::Unloading);

    test.stop_gate.open();
    unloading.await.unwrap();
    let loaded = warm_up.await.unwrap().unwrap();
    assert!(!test.helper_runs(0));
    assert_eq!(test.launches(), 2, "loaded again at the start");
    assert_eq!(test.activity(), LocalModelActivity::Ready);
    let request = test.ask(Asker::Request).await.unwrap();
    assert_eq!(request, loaded, "the post-processing finds it loaded");
    assert_eq!(test.launches(), 2);
}

// One step after the unloading: the dictation's start loads the model
// again, and its post-processing gets it.
#[tokio::test]
async fn a_dictation_one_step_after_the_unloading_gets_its_post_processing() {
    let test = test();
    let ends = test.loaded().await;
    test.server.unload_if_idle(ends, false).await;
    assert_eq!(test.activity(), LocalModelActivity::Idle);

    let warmed = test.ask(Asker::WarmUp).await.unwrap();
    let request = test.ask(Asker::Request).await.unwrap();
    assert_eq!(request, warmed);
    assert_eq!(test.launches(), 2);
    assert!(test.helper_runs(1));
    assert_eq!(test.activity(), LocalModelActivity::Ready);
}

// Two dictations in a row after the unloading (each a warm-up at its
// start and a request at its end, the second start while the first load
// runs) cause one loading only.
#[tokio::test]
async fn two_dictations_in_a_row_load_once() {
    let test = test();
    let ends = test.loaded().await;
    test.server.unload_if_idle(ends, false).await;

    test.load_gate.close();
    let asks: Vec<_> = [Asker::WarmUp, Asker::Request, Asker::WarmUp, Asker::Request]
        .into_iter()
        .map(|asker| {
            let server = test.server.clone();
            tokio::spawn(async move { server.ensure(Path::new(HOST), model(), asker).await })
        })
        .collect();
    test.until(LocalModelActivity::Loading).await;
    test.load_gate.open();
    let mut endpoints = Vec::new();
    for ask in asks {
        endpoints.push(ask.await.unwrap().unwrap());
    }
    assert!(endpoints.windows(2).all(|pair| pair[0] == pair[1]));
    assert_eq!(test.launches(), 2, "one load after the first");
}

// A helper that ends while it loads is never ready: the state says why.
#[tokio::test]
async fn a_helper_that_crashes_while_loading_is_not_ready() {
    let test = test_of(Behaviour::Exits);
    let told = test.told().await;
    assert!(test.ask(Asker::Request).await.is_err());
    settle().await;
    assert!(matches!(test.activity(), LocalModelActivity::Failed { .. }));
    assert!(!so_far(&told).contains(&LocalModelActivity::Ready));
}

// A helper that ends while it holds the model is told as soon as the app
// looks, without a request, and is not ready from then on.
#[tokio::test]
async fn a_helper_that_ends_while_ready_is_told_without_a_request() {
    let test = test();
    test.loaded().await;
    let told = test.told().await;
    test.alive.lock().unwrap()[0].store(false, Ordering::SeqCst);

    test.server.unload_if_idle(Instant::now(), false).await;
    settle().await;
    assert!(matches!(
        so_far(&told).last(),
        Some(LocalModelActivity::Failed { .. })
    ));
    test.ask(Asker::Request).await.unwrap();
    assert_eq!(test.launches(), 2);
}

// Nothing runs: looking changes nothing.
#[tokio::test]
async fn without_a_helper_there_is_nothing_to_unload() {
    let test = test();
    test.server
        .unload_if_idle(Instant::now() + IDLE_UNLOAD, false)
        .await;
    assert_eq!(test.activity(), LocalModelActivity::Idle);
    assert_eq!(test.launches(), 0);
}

// A recording that runs longer than the idle time is a use: its
// post-processing still finds the model.
#[tokio::test]
async fn a_recording_that_runs_keeps_the_model() {
    let test = test();
    let ends = test.loaded().await;
    test.server.unload_if_idle(ends, true).await;
    assert!(test.helper_runs(0));
    assert_eq!(test.activity(), LocalModelActivity::Ready);
    // Its idle time begins anew from the recording.
    test.server
        .unload_if_idle(ends + IDLE_UNLOAD - Duration::from_secs(1), false)
        .await;
    assert!(test.helper_runs(0));
    test.server.unload_if_idle(ends + IDLE_UNLOAD, false).await;
    assert!(!test.helper_runs(0));
}
