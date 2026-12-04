//! DanyWhere: deleting a local model's file while the server or a
//! preparation may use it (review of feat/more-local-models, findings 5
//! and 6).

use super::{apply, lock, Change, LocalServer};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Why a request for a model file that is being deleted, or was deleted
/// since it looked at the file, is refused.
pub(super) const DELETED: &str = "The local model is being deleted or was deleted";

/// What a request or a preparation saw of a model file's deletions before
/// it looked at the file ([`LocalServer::seen`]). A deletion of the file
/// that ran then, runs now or began since wins over it: it is refused
/// instead of starting a server or a preparation on a file that goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Seen {
    /// How many deletions of the file had begun.
    begun: u64,
    /// Whether one ran.
    during: bool,
}

/// The model files being deleted, and the file the server's place is for.
#[derive(Debug, Default)]
pub(super) struct Deletions {
    /// How many deletions of each file have begun.
    begun: HashMap<PathBuf, u64>,
    /// How many deletions of each file run now.
    running: HashMap<PathBuf, u32>,
    /// The model file the server's place is for: the one its server runs
    /// or a start loads. Whoever holds the place sets it, only after it
    /// stopped the server before; `None` while nothing is said.
    pub(super) place: Option<PathBuf>,
}

impl Deletions {
    /// What one that looks at `file` now sees of its deletions.
    pub(super) fn seen(&self, file: &Path) -> Seen {
        Seen {
            begun: self.begun.get(file).copied().unwrap_or(0),
            during: self.running.contains_key(file),
        }
    }

    /// Whether one that saw `seen` may start or prepare `file`: no deletion
    /// of it ran then, runs now or began since.
    pub(super) fn allows(&self, file: &Path, seen: Seen) -> bool {
        !seen.during && self.seen(file) == seen
    }

    fn begin(&mut self, file: &Path) {
        *self.begun.entry(file.to_path_buf()).or_default() += 1;
        *self.running.entry(file.to_path_buf()).or_default() += 1;
    }

    fn end(&mut self, file: &Path) {
        if let Some(count) = self.running.get_mut(file) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.running.remove(file);
            }
        }
    }

    /// Whether a deletion of `file` waits for whoever holds the server's
    /// place now: unless the place is for another file. Then that holder
    /// is a start loading the other model, `file` isn't loaded, and no
    /// start of it can come before the deletion ends.
    fn waits_for_place(&self, file: &Path) -> bool {
        self.place.as_deref().is_none_or(|place| place == file)
    }
}

/// Ends a deletion when dropped, also when the deleting future is.
struct Ends<'a> {
    deletions: &'a std::sync::Mutex<Deletions>,
    file: &'a Path,
}

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        lock(self.deletions).end(self.file);
    }
}

impl LocalServer {
    /// What a request or a preparation sees of `model`'s deletions now,
    /// taken before it looks at the file ([`Self::ensure_seen`],
    /// [`Self::prepare_seen`]).
    pub fn seen(&self, model: &Path) -> Seen {
        lock(&self.deletions).seen(model)
    }

    /// Deletes `model`'s file with `delete` and returns what it returned.
    ///
    /// From the start until `delete` has run, no request or preparation
    /// that looked at the file before or meanwhile starts it ([`Seen`]).
    /// Before `delete` runs, a preparation of `model` ends and a server
    /// running it stops; another model's go on. Whoever holds the server's
    /// place is waited for only when it is, or may be, for `model`: a start
    /// that loads `model` is waited for and then stopped, one that loads
    /// another model isn't (it may take [`super::HEALTH_TIMEOUT`]).
    pub async fn delete_model<T>(&self, model: &Path, delete: impl FnOnce() -> T) -> T {
        lock(&self.deletions).begin(model);
        let _ends = Ends {
            deletions: &self.deletions,
            file: model,
        };
        let preparing = {
            let mut slot = lock(&self.preparing);
            if slot
                .as_ref()
                .is_some_and(|preparing| preparing.model == model)
            {
                slot.take()
            } else {
                None
            }
        };
        if let Some(preparing) = preparing {
            log::info!(
                "Ending the local model's preparation to delete {}",
                model.display()
            );
            Self::end(preparing).await;
        }
        let mut place = match self.running.try_lock() {
            Ok(place) => Some(place),
            Err(_) if !lock(&self.deletions).waits_for_place(model) => None,
            Err(_) => Some(self.running.lock().await),
        };
        if let Some(place) = place.as_mut() {
            if place.as_ref().is_some_and(|running| running.model == model) {
                if let Some(mut running) = place.take() {
                    running.process.stop();
                }
                lock(&self.deletions).place = None;
                apply(&self.activity, Change::Stopped);
                log::info!(
                    "Stopped the local model's server to delete {}",
                    model.display()
                );
            }
        }
        // While the place is held, if it is: no start runs as the file goes.
        let deleted = delete();
        // A failed start or preparation of it ends with its file.
        apply(
            &self.activity,
            Change::Deleted {
                model: model.to_path_buf(),
            },
        );
        drop(place);
        deleted
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::super::{Asker, LocalModelActivity, PrepareRun, RunEnd, Shown};
    use super::*;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    const A: &str = "/m/a.gguf";
    const B: &str = "/m/b.gguf";

    // Review of feat/more-local-models, finding 5: one that looked at a
    // file before or while it is deleted never starts or prepares it.
    #[test]
    fn a_look_before_or_during_a_deletion_allows_no_start() {
        let (a, b) = (Path::new(A), Path::new(B));
        let mut deletions = Deletions::default();
        let before = deletions.seen(a);
        let other = deletions.seen(b);
        assert!(deletions.allows(a, before), "nothing deleted yet");
        deletions.begin(a);
        let during = deletions.seen(a);
        assert!(!deletions.allows(a, before), "a deletion runs");
        assert!(!deletions.allows(a, during), "looked while it runs");
        assert!(deletions.allows(b, other), "another file");
        deletions.end(a);
        assert!(!deletions.allows(a, before), "one began since");
        assert!(!deletions.allows(a, during), "looked while it ran");
        assert!(
            deletions.allows(a, deletions.seen(a)),
            "looked after it ended"
        );
        assert!(deletions.allows(b, other));
    }

    #[test]
    fn two_deletions_of_one_file_end_one_after_the_other() {
        let a = Path::new(A);
        let mut deletions = Deletions::default();
        deletions.begin(a);
        deletions.begin(a);
        deletions.end(a);
        assert!(!deletions.allows(a, deletions.seen(a)), "one still runs");
        deletions.end(a);
        assert!(deletions.allows(a, deletions.seen(a)));
    }

    // Finding 6: a deletion waits for whoever holds the server's place only
    // when that place is, or may be, for its file.
    #[test]
    fn a_deletion_waits_for_the_server_s_place_only_when_it_may_be_its_file_s() {
        let (a, b) = (Path::new(A), Path::new(B));
        let mut deletions = Deletions::default();
        assert!(
            deletions.waits_for_place(a),
            "a holder that hasn't said what for"
        );
        deletions.place = Some(a.to_path_buf());
        assert!(deletions.waits_for_place(a));
        assert!(!deletions.waits_for_place(b));
    }

    /// Waits until `server` loads `model`, at most 2 s.
    async fn until_loading(server: &LocalServer, model: &str) {
        let waited = Instant::now();
        while waited.elapsed() < Duration::from_secs(2) {
            let now = server.activity_at(Instant::now());
            if now.activity == LocalModelActivity::Loading
                && now.model.as_deref() == Some(Path::new(model))
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    // Several models (user, 2026-12-04): deleting one stops the server only
    // when it runs that one, and always before its file goes.
    #[tokio::test]
    async fn deleting_another_model_leaves_the_running_server_alone() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let alive = launcher.alive.clone();
        let server = server(launcher, Duration::from_secs(10));
        server
            .ensure(Path::new(HOST), Path::new(A), Asker::Request)
            .await
            .unwrap();
        let mut deleted = false;
        server.delete_model(Path::new(B), || deleted = true).await;
        assert!(deleted);
        assert!(alive.lock().unwrap()[0].load(Ordering::SeqCst));
        assert!(server.is_running().await);
        let now = server.activity_at(Instant::now());
        assert_eq!(now.activity, LocalModelActivity::Ready);
        assert_eq!(now.model, Some(PathBuf::from(A)));
    }

    #[tokio::test]
    async fn deleting_the_running_model_stops_its_server_before_the_file_goes() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let alive = launcher.alive.clone();
        let server = server(launcher, Duration::from_secs(10));
        server
            .ensure(Path::new(HOST), Path::new(A), Asker::Request)
            .await
            .unwrap();
        let process = alive.lock().unwrap()[0].clone();
        let ran_while_deleted = server
            .delete_model(Path::new(A), || process.load(Ordering::SeqCst))
            .await;
        assert!(!ran_while_deleted);
        assert!(!server.is_running().await);
        assert_eq!(server.activity_at(Instant::now()), Shown::idle());
    }

    #[tokio::test]
    async fn deleting_a_model_ends_only_its_own_preparation() {
        use crate::local_llm::prepare::testing::Behaviour as Prep;
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let (server, record) = preparing_server(launcher, Prep::RunsUntilAsked);
        let preparing = tokio::spawn({
            let server = server.clone();
            async move {
                server
                    .prepare(&prepare_spec(), Duration::from_secs(5))
                    .await
            }
        });
        until_started(&record).await;
        server.delete_model(Path::new(B), || ()).await;
        assert_eq!(record.terminates.load(Ordering::SeqCst), 0, "A goes on");
        assert!(!preparing.is_finished());
        let ended_first = server
            .delete_model(Path::new(A), || record.terminates.load(Ordering::SeqCst))
            .await;
        assert_eq!(ended_first, 1, "ended before its file goes");
        assert_eq!(
            preparing.await.unwrap(),
            PrepareRun::Ran(RunEnd::Cancelled { forced: false })
        );
    }

    // A start that loads holds the server's place: deleting its model waits
    // for it and stops it.
    #[tokio::test]
    async fn deleting_the_model_a_start_loads_stops_it_once_loaded() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(3));
        let alive = launcher.alive.clone();
        let server = Arc::new(server(launcher, Duration::from_secs(10)));
        let starting = tokio::spawn({
            let server = server.clone();
            async move {
                server
                    .ensure(Path::new(HOST), Path::new(A), Asker::WarmUp)
                    .await
            }
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        let ran_while_deleted = server
            .delete_model(Path::new(A), || {
                alive.lock().unwrap()[0].load(Ordering::SeqCst)
            })
            .await;
        assert!(!ran_while_deleted);
        assert!(starting.await.unwrap().is_ok());
        assert!(!server.is_running().await);
    }

    // Finding 6: deleting B while A loads (up to `HEALTH_TIMEOUT`, 180 s)
    // doesn't wait for that load.
    #[tokio::test]
    async fn deleting_a_model_does_not_wait_for_another_model_s_load() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(10));
        let alive = launcher.alive.clone();
        let server = Arc::new(server(launcher, Duration::from_secs(10)));
        let starting = tokio::spawn({
            let server = server.clone();
            async move {
                server
                    .ensure(Path::new(HOST), Path::new(A), Asker::WarmUp)
                    .await
            }
        });
        until_loading(&server, A).await;
        let mut deleted = false;
        let waited = tokio::time::timeout(
            Duration::from_millis(500),
            server.delete_model(Path::new(B), || deleted = true),
        )
        .await;
        assert!(waited.is_ok(), "deleting B waited for A's load");
        assert!(deleted);
        assert!(starting.await.unwrap().is_ok(), "A goes on loading");
        assert!(alive.lock().unwrap()[0].load(Ordering::SeqCst));
        let now = server.activity_at(Instant::now());
        assert_eq!(now.activity, LocalModelActivity::Ready);
        assert_eq!(now.model, Some(PathBuf::from(A)));
    }

    // Finding 5: a request that looked at the file before its deletion
    // asks once it is gone: refused, nothing starts, nothing shows loading.
    #[tokio::test]
    async fn a_request_that_looked_before_a_deletion_is_refused() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let launches = launcher.launches.clone();
        let server = server(launcher, Duration::from_secs(10));
        let seen = server.seen(Path::new(A));
        server.delete_model(Path::new(A), || ()).await;
        let refused = server
            .ensure_seen(Path::new(HOST), Path::new(A), Asker::Request, seen)
            .await;
        assert!(
            refused
                .as_ref()
                .is_err_and(|error| error.contains("deleted")),
            "{refused:?}"
        );
        assert_eq!(launches.load(Ordering::SeqCst), 0);
        assert_eq!(server.activity_at(Instant::now()), Shown::idle());
    }

    // One that looks right before the file goes, after its server stopped.
    #[tokio::test]
    async fn a_request_that_looked_while_the_file_went_is_refused() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let launches = launcher.launches.clone();
        let server = server(launcher, Duration::from_secs(10));
        server
            .ensure(Path::new(HOST), Path::new(A), Asker::Request)
            .await
            .unwrap();
        let seen = server
            .delete_model(Path::new(A), || server.seen(Path::new(A)))
            .await;
        let refused = server
            .ensure_seen(Path::new(HOST), Path::new(A), Asker::Request, seen)
            .await;
        assert!(refused.is_err(), "{refused:?}");
        assert_eq!(launches.load(Ordering::SeqCst), 1, "no second start");
        assert!(!server.is_running().await);
        assert_eq!(server.activity_at(Instant::now()), Shown::idle());
    }

    // A request for A waits behind B's load while A is deleted: it is
    // refused once it has the server's place, and A never starts; one that
    // asks after the deletion with an older look is refused at once.
    #[tokio::test]
    async fn a_request_waiting_behind_another_load_is_refused_once_its_model_is_deleted() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(10));
        let launches = launcher.launches.clone();
        let specs = launcher.specs.clone();
        let server = Arc::new(server(launcher, Duration::from_secs(10)));
        let loading_b = tokio::spawn({
            let server = server.clone();
            async move {
                server
                    .ensure(Path::new(HOST), Path::new(B), Asker::WarmUp)
                    .await
            }
        });
        until_loading(&server, B).await;
        let older = server.seen(Path::new(A));
        let asking_a = tokio::spawn({
            let server = server.clone();
            async move {
                server
                    .ensure(Path::new(HOST), Path::new(A), Asker::Request)
                    .await
            }
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        let deleted = tokio::time::timeout(
            Duration::from_millis(500),
            server.delete_model(Path::new(A), || ()),
        )
        .await;
        assert!(deleted.is_ok(), "deleting A waited for B's load");
        let at_once = tokio::time::timeout(
            Duration::from_millis(500),
            server.ensure_seen(Path::new(HOST), Path::new(A), Asker::Request, older),
        )
        .await;
        assert!(
            matches!(at_once, Ok(Err(_))),
            "an older look is refused at once: {at_once:?}"
        );
        let refused = asking_a.await.unwrap();
        assert!(refused.is_err(), "{refused:?}");
        assert!(loading_b.await.unwrap().is_ok());
        assert_eq!(launches.load(Ordering::SeqCst), 1, "A never started");
        assert_eq!(specs.lock().unwrap()[0].model, PathBuf::from(B));
        assert_eq!(
            server.activity_at(Instant::now()).model,
            Some(PathBuf::from(B))
        );
    }

    // A preparation that looked at the file before or while it went
    // doesn't start; one that looks afterwards (the model downloaded
    // again) does.
    #[tokio::test]
    async fn a_preparation_that_looked_before_or_while_its_model_was_deleted_does_not_start() {
        use crate::local_llm::prepare::testing::{success, Behaviour as Prep};
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let (server, record) = preparing_server(launcher, Prep::EndsAfter(1, success()));
        let before = server.seen(Path::new(A));
        let during = server
            .delete_model(Path::new(A), || server.seen(Path::new(A)))
            .await;
        for (seen, when) in [(before, "before"), (during, "while")] {
            assert_eq!(
                server
                    .prepare_seen(&prepare_spec(), Duration::from_secs(1), seen)
                    .await,
                PrepareRun::Deleted,
                "{when}"
            );
        }
        assert_eq!(record.starts.load(Ordering::SeqCst), 0);
        assert_eq!(
            server
                .prepare(&prepare_spec(), Duration::from_secs(1))
                .await,
            PrepareRun::Ran(RunEnd::Ended(success())),
            "looked afterwards"
        );
    }

    // The model downloaded again after its deletion runs again.
    #[tokio::test]
    async fn a_request_that_looks_after_the_deletion_starts_the_model() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let launches = launcher.launches.clone();
        let server = server(launcher, Duration::from_secs(10));
        server.delete_model(Path::new(A), || ()).await;
        server
            .ensure(Path::new(HOST), Path::new(A), Asker::Request)
            .await
            .unwrap();
        assert_eq!(launches.load(Ordering::SeqCst), 1);
    }
}
