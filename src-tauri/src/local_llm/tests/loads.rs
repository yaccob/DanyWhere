//! How often the local model is loaded at the app's start and at changes
//! of profile: the background work (`prewarm`) on a port that takes the
//! app's own ways, the preparation (`prepare_with`) and the warm-up's
//! start of the server (`resolve_with` with `Asker::WarmUp`), against a
//! server whose helpers and preparations are stand-ins and counted. A
//! helper launched and a preparation started each load the model once.

use super::*;
use crate::local_llm::prepare::testing::{success, Behaviour as Prep, Record};
use crate::local_llm::prewarm::{self, Background, Event, Timing};
use crate::model_warmup::Warmup;
use futures_util::future::BoxFuture;
use std::sync::Arc;

const SYSTEM: &str = "macos 27.0 26A428";

const TIMING: Timing = Timing {
    start_delay: Duration::from_millis(100),
    settle: Duration::from_millis(100),
    busy_retry: Duration::from_millis(100),
};

/// The app's port (`AppPort`) on a server and paths of the test's own,
/// with `models` as the catalog.
struct Port {
    server: Arc<server::LocalServer>,
    paths: Paths,
    models: &'static [LocalModel],
}

impl prewarm::Port for Port {
    fn busy(&self) -> bool {
        false
    }

    fn prepare(&self, model: String) -> BoxFuture<'static, PrepareEnd> {
        let (server, paths, models) = (self.server.clone(), self.paths.clone(), self.models);
        Box::pin(async move {
            prepare_with(
                Some(&server),
                Some(&paths),
                true,
                models,
                &model,
                SYSTEM,
                Duration::from_secs(1),
            )
            .await
        })
    }

    fn warm_up(&self, warmup: Warmup) -> BoxFuture<'static, ()> {
        let (server, paths, models) = (self.server.clone(), self.paths.clone(), self.models);
        Box::pin(async move {
            let key = prewarm::prompt_key(&warmup);
            let file = model_path(
                &paths.models_dir,
                catalog::chosen(models, Some(&warmup.model)),
            );
            if server.warmed_recently(&file, key) {
                return;
            }
            let started = resolve_with(
                Some(&server),
                Some(&paths),
                true,
                models,
                &warmup.provider,
                "",
                &warmup.model,
                Asker::WarmUp,
            )
            .await;
            if started.is_ok() {
                server.note_warmed(&file, key).await;
            }
        })
    }

    fn has_model(&self, _warmup: &Warmup) -> bool {
        true
    }
}

/// The local warm-up of a profile on `model` whose prompts make `system`.
fn warmup(model: &str, system: &str) -> Warmup {
    Warmup {
        provider: provider(PROVIDER_ID, BASE_URL),
        model: model.to_string(),
        api_key: String::new(),
        system: Some(system.to_string()),
        json_schema: None,
    }
}

/// A computer with `models` downloaded and a helper, whose preparations
/// succeed.
struct Computer {
    _dir: tempfile::TempDir,
    paths: Paths,
    server: Arc<server::LocalServer>,
    launches: Arc<std::sync::atomic::AtomicUsize>,
    preparations: Record,
    models: &'static [LocalModel],
}

impl Computer {
    fn with(models: &'static [LocalModel]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded_models(dir.path(), models);
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let launches = launcher.launches.clone();
        let (server, preparations) =
            server::testing::preparing_server(launcher, Prep::EndsAfter(1, success()));
        Self {
            _dir: dir,
            paths,
            server,
            launches,
            preparations,
            models,
        }
    }

    /// How often the model was loaded so far: by a helper launched and by
    /// a preparation.
    fn loads(&self) -> (usize, usize) {
        (
            self.launches.load(Ordering::SeqCst),
            self.preparations.starts.load(Ordering::SeqCst),
        )
    }

    /// Writes the preparation's marker for `model` as an earlier start did.
    async fn prepared_before(&self, model: &str) {
        let end = prepare_with(
            Some(&self.server),
            Some(&self.paths),
            true,
            self.models,
            model,
            SYSTEM,
            Duration::from_secs(1),
        )
        .await;
        assert_eq!(end, PrepareEnd::Prepared);
        self.preparations.starts.store(0, Ordering::SeqCst);
    }

    /// The app's start with the profile that applies on `start`, as
    /// `commands::local_llm::start_background` tells the background work.
    fn start(&self, start: Warmup) -> Background {
        let background = Background::start(
            Arc::new(Port {
                server: self.server.clone(),
                paths: self.paths.clone(),
                models: self.models,
            }),
            TIMING,
        );
        background.tell(Event::Started {
            models: vec![start.model.clone()],
        });
        background.tell(Event::ProfileNow(Some(start)));
        background
    }

    /// A dictation's post-processing with `model`.
    async fn dictation(&self, model: &str) {
        resolve_with(
            Some(&self.server),
            Some(&self.paths),
            true,
            self.models,
            &provider(PROVIDER_ID, BASE_URL),
            "",
            model,
            Asker::Request,
        )
        .await
        .expect("the server");
    }
}

async fn after(millis: u64) {
    tokio::time::sleep(Duration::from_millis(millis)).await;
}

const GEMMA: &str = "gemma-4-12b";

// A start with the preparation done at an earlier one, two changes of
// profile on the same model with other prompts (by hand or by the
// application in front) and a dictation: the model is loaded once.
#[tokio::test]
async fn a_start_and_two_changes_of_profile_on_the_same_model_load_it_once() {
    let computer = Computer::with(std::slice::from_ref(catalog::testing::gemma_4_12b()));
    computer.prepared_before(GEMMA).await;
    let background = computer.start(warmup(GEMMA, "Work"));
    after(600).await;
    assert_eq!(
        computer.loads(),
        (1, 0),
        "(helpers, preparations) at the start"
    );
    background.tell(Event::ProfileNow(Some(warmup(GEMMA, "Mail"))));
    after(400).await;
    background.tell(Event::ProfileNow(Some(warmup(GEMMA, "Work"))));
    after(400).await;
    computer.dictation(GEMMA).await;
    assert_eq!(
        computer.loads(),
        (1, 0),
        "(helpers, preparations) after two changes of profile and a dictation"
    );
}

// The first start after the helper, the model or the system changed (an
// update; in a development build every new build of the helper): the
// preparation loads the model in a process of its own, and the server
// loads it once more. Once per change, never at the next start.
#[tokio::test]
async fn a_due_preparation_loads_the_model_once_more_at_that_start_only() {
    let computer = Computer::with(std::slice::from_ref(catalog::testing::gemma_4_12b()));
    let first = computer.start(warmup(GEMMA, "Work"));
    after(800).await;
    assert_eq!(
        computer.loads(),
        (1, 1),
        "(helpers, preparations) at the first start"
    );
    drop(first);
    computer.server.stop().await;
    let _second = computer.start(warmup(GEMMA, "Work"));
    after(800).await;
    assert_eq!(
        computer.loads(),
        (2, 1),
        "(helpers, preparations) after the next start"
    );
}

// A change to a profile on another local model loads that model, and the
// change back loads the first again: the helper holds one model.
#[tokio::test]
async fn a_change_to_another_local_model_loads_it() {
    use catalog::testing::{MODEL_A, MODEL_B, TWO};
    let computer = Computer::with(TWO);
    computer.prepared_before(MODEL_A.id).await;
    computer.prepared_before(MODEL_B.id).await;
    let background = computer.start(warmup(MODEL_A.id, "Work"));
    after(600).await;
    assert_eq!(
        computer.loads(),
        (1, 0),
        "(helpers, preparations) at the start"
    );
    background.tell(Event::ProfileNow(Some(warmup(MODEL_B.id, "Mail"))));
    after(400).await;
    assert_eq!(computer.loads(), (2, 0), "the other model");
    background.tell(Event::ProfileNow(Some(warmup(MODEL_A.id, "Work"))));
    after(400).await;
    computer.dictation(MODEL_A.id).await;
    assert_eq!(
        computer.loads(),
        (3, 0),
        "back to the first, and its dictation"
    );
}
