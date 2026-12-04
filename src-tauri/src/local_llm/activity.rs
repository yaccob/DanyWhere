//! DanyWhere: what the local model is doing, for the settings and the
//! recording overlay (sidecar note `qa/2026-12-04_0825_lokales-modell-zustand.md`).
//!
//! One server runs one model at a time, so the state names the model file
//! it is about ([`State::model`]); every other model is idle ([`of_model`]).
//!
//! The server ([`super::server::LocalServer`]) applies a [`Change`] to its
//! [`State`] at each of its transitions and keeps it in a
//! `tokio::sync::watch` channel; the app follows that channel ([`follow`])
//! and tells the frontend what the state shows ([`shown`]). The helper
//! unloads the model by itself after its idle time without telling
//! DanyWhere, so a `Ready` turns `Idle` by the clock ([`recheck_at`]).

use super::prewarm::{still_loaded, unloaded_at};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// What the local model is doing.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LocalModelActivity {
    /// Not in memory (never loaded, stopped, or unloaded by the helper after its idle time): the next request loads it.
    Idle,
    /// Being prepared for this computer after the download (the `--prepare` run).
    Preparing,
    /// The helper is starting and loading the model (between launch and a healthy answer).
    Loading,
    /// Loaded; answers right away.
    Ready,
    /// The last start or preparation failed; `reason` is the backend's error text (English, shown as a detail).
    Failed { reason: String },
}

/// Who asks for the local model's server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    /// A request whose answer someone waits for: a dictation's
    /// post-processing, the settings' sample.
    Request,
    /// A warm-up that loads the model ahead of a request (`model_warmup`):
    /// nobody waits for its answer.
    WarmUp,
}

/// A transition of the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A preparation of `model`'s file has started.
    PreparationBegins { model: PathBuf },
    /// A preparation of `model`'s file has ended, or didn't start:
    /// `failure` says why it failed.
    PreparationEnded {
        model: PathBuf,
        failure: Option<String>,
    },
    /// A server is about to start and load `model`'s file.
    LoadBegins { model: PathBuf },
    /// The server answers its health path.
    Loaded,
    /// The start failed, for this reason.
    LoadFailed(String),
    /// The running server took a request or a warm-up's answer.
    Used,
    /// The server was stopped.
    Stopped,
    /// `model`'s file is being deleted: what the state says about it ends
    /// (a failure of it, say).
    Deleted { model: PathBuf },
}

/// What the server keeps about its activity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub activity: LocalModelActivity,
    /// The model file the activity is about: the one being prepared,
    /// loaded or run, or whose start or preparation failed.
    pub model: Option<PathBuf>,
    /// When the running server was last used (while `Ready`): the helper
    /// unloads the model `server::IDLE_UNLOAD` after.
    pub last_used: Option<Instant>,
    /// Requests that wait for the server now ([`Asker::Request`]).
    pub waiting: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            activity: LocalModelActivity::Idle,
            model: None,
            last_used: None,
            waiting: 0,
        }
    }
}

impl State {
    /// Applies `change` at `now`; whether anything changed.
    pub fn apply(&mut self, change: Change, now: Instant) -> bool {
        use LocalModelActivity::{Failed, Idle, Loading, Preparing, Ready};
        let before = self.clone();
        match change {
            Change::PreparationBegins { model } => {
                self.activity = Preparing;
                self.model = Some(model);
            }
            // A preparation ends only its own activity: a load a request
            // began in the meantime, or a server, says more.
            Change::PreparationEnded { model, failure } => match (&self.activity, failure) {
                (Preparing, None) => {
                    self.activity = Idle;
                    self.model = None;
                }
                (Preparing | Idle | Failed { .. }, Some(reason)) => {
                    self.activity = Failed { reason };
                    self.model = Some(model);
                }
                _ => {}
            },
            Change::LoadBegins { model } => {
                self.activity = Loading;
                self.model = Some(model);
                self.last_used = None;
            }
            Change::Loaded | Change::Used => {
                self.activity = Ready;
                self.last_used = Some(now);
            }
            Change::LoadFailed(reason) => {
                self.activity = Failed { reason };
                self.last_used = None;
            }
            Change::Stopped => {
                self.activity = Idle;
                self.model = None;
                self.last_used = None;
            }
            Change::Deleted { model } => {
                if self.model.as_ref() == Some(&model) {
                    self.activity = Idle;
                    self.model = None;
                    self.last_used = None;
                }
            }
        }
        *self != before
    }
}

/// What the frontend is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub activity: LocalModelActivity,
    /// A request waits for the load or preparation that runs now.
    pub request_waits: bool,
    /// The model file `activity` is about; `None` while idle.
    pub model: Option<PathBuf>,
}

impl Shown {
    /// Nothing loaded, nothing waiting.
    pub fn idle() -> Self {
        Self {
            activity: LocalModelActivity::Idle,
            request_waits: false,
            model: None,
        }
    }
}

/// What `model`'s file is doing when the server shows `shown`: its activity
/// when that is about this file, else idle.
pub fn of_model(shown: &Shown, model: &Path) -> LocalModelActivity {
    if shown.model.as_deref() == Some(model) {
        shown.activity.clone()
    } else {
        LocalModelActivity::Idle
    }
}

/// What `state` shows at `now`.
pub fn shown(state: &State, now: Instant) -> Shown {
    let activity = match (&state.activity, state.last_used) {
        (LocalModelActivity::Ready, Some(used)) if !still_loaded(used, now) => {
            LocalModelActivity::Idle
        }
        (activity, _) => activity.clone(),
    };
    let request_waits = state.waiting > 0
        && matches!(
            activity,
            LocalModelActivity::Preparing | LocalModelActivity::Loading
        );
    let model = (activity != LocalModelActivity::Idle)
        .then(|| state.model.clone())
        .flatten();
    Shown {
        activity,
        request_waits,
        model,
    }
}

/// When [`shown`] changes by the clock alone: when the helper unloads a
/// `Ready` model.
pub fn recheck_at(state: &State) -> Option<Instant> {
    match (&state.activity, state.last_used) {
        (LocalModelActivity::Ready, Some(used)) => Some(unloaded_at(used)),
        _ => None,
    }
}

/// Calls `send` with what `receiver`'s state shows now, then each time that
/// changes, also by the clock ([`recheck_at`]); ends when the server is
/// gone.
pub async fn follow(
    mut receiver: tokio::sync::watch::Receiver<State>,
    mut send: impl FnMut(Shown) + Send,
) {
    let mut last: Option<Shown> = None;
    loop {
        let state = receiver.borrow_and_update().clone();
        let now = Instant::now();
        let current = shown(&state, now);
        if last.as_ref() != Some(&current) {
            send(current.clone());
            last = Some(current);
        }
        let changed = match recheck_at(&state).filter(|at| *at > now) {
            Some(at) => tokio::select! {
                changed = receiver.changed() => changed,
                () = tokio::time::sleep_until(tokio::time::Instant::from_std(at)) => Ok(()),
            },
            None => receiver.changed().await,
        };
        if changed.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const A: &str = "/m/llm/a.gguf";
    const B: &str = "/m/llm/b.gguf";

    fn load() -> Change {
        load_of(A)
    }

    fn load_of(model: &str) -> Change {
        Change::LoadBegins {
            model: PathBuf::from(model),
        }
    }

    fn prep() -> Change {
        Change::PreparationBegins {
            model: PathBuf::from(A),
        }
    }

    fn prep_ended(failure: Option<&str>) -> Change {
        Change::PreparationEnded {
            model: PathBuf::from(A),
            failure: failure.map(str::to_string),
        }
    }

    fn failed(reason: &str) -> LocalModelActivity {
        LocalModelActivity::Failed {
            reason: reason.to_string(),
        }
    }

    fn after(changes: &[Change]) -> State {
        let mut state = State::default();
        let now = Instant::now();
        for change in changes {
            state.apply(change.clone(), now);
        }
        state
    }

    // The frontend reads `state` and, for a failure, `reason`.
    #[test]
    fn the_activity_goes_to_the_frontend_by_its_state() {
        for (activity, json) in [
            (LocalModelActivity::Idle, r#"{"state":"idle"}"#),
            (LocalModelActivity::Preparing, r#"{"state":"preparing"}"#),
            (LocalModelActivity::Loading, r#"{"state":"loading"}"#),
            (LocalModelActivity::Ready, r#"{"state":"ready"}"#),
            (
                failed("The local model's server ended while it was loading"),
                r#"{"state":"failed","reason":"The local model's server ended while it was loading"}"#,
            ),
        ] {
            assert_eq!(serde_json::to_string(&activity).unwrap(), json);
            assert_eq!(
                serde_json::from_str::<LocalModelActivity>(json).unwrap(),
                activity
            );
        }
    }

    #[test]
    fn a_start_goes_from_idle_through_loading_to_ready() {
        let now = Instant::now();
        let mut state = State::default();
        assert_eq!(shown(&state, now).activity, LocalModelActivity::Idle);
        assert!(state.apply(load(), now));
        assert_eq!(shown(&state, now).activity, LocalModelActivity::Loading);
        assert!(state.apply(Change::Loaded, now));
        assert_eq!(shown(&state, now).activity, LocalModelActivity::Ready);
        assert_eq!(state.last_used, Some(now));
    }

    #[test]
    fn a_start_that_fails_says_why() {
        let state = after(&[load(), Change::LoadFailed("no port".into())]);
        assert_eq!(state.activity, failed("no port"));
        assert_eq!(state.last_used, None);
    }

    #[test]
    fn a_stopped_server_is_idle() {
        let state = after(&[load(), Change::Loaded, Change::Stopped]);
        assert_eq!(state.activity, LocalModelActivity::Idle);
        assert_eq!(state.last_used, None);
    }

    #[test]
    fn a_preparation_shows_preparing_until_it_ends() {
        let state = after(&[prep()]);
        assert_eq!(state.activity, LocalModelActivity::Preparing);
        let state = after(&[prep(), prep_ended(None)]);
        assert_eq!(state.activity, LocalModelActivity::Idle);
        let state = after(&[prep(), prep_ended(Some("does_not_fit: needs 9 GB"))]);
        assert_eq!(state.activity, failed("does_not_fit: needs 9 GB"));
    }

    // A request ends the preparation to start its server: the load that
    // follows wins over the preparation's end, with no idle in between.
    #[test]
    fn a_preparation_a_load_ended_leaves_it_loading() {
        let state = after(&[prep(), load(), prep_ended(None)]);
        assert_eq!(state.activity, LocalModelActivity::Loading);
        let state = after(&[load(), Change::Loaded, prep_ended(Some("x"))]);
        assert_eq!(state.activity, LocalModelActivity::Ready);
    }

    #[test]
    fn a_preparation_that_did_not_start_has_failed() {
        let state = after(&[prep_ended(Some("No such file"))]);
        assert_eq!(state.activity, failed("No such file"));
        let state = after(&[prep_ended(None)]);
        assert_eq!(state.activity, LocalModelActivity::Idle);
    }

    #[test]
    fn a_used_server_is_ready_from_then_on() {
        let start = Instant::now();
        let later = start + Duration::from_secs(600);
        let mut state = State::default();
        state.apply(load(), start);
        state.apply(Change::Loaded, start);
        state.apply(Change::Used, later);
        assert_eq!(state.activity, LocalModelActivity::Ready);
        assert_eq!(state.last_used, Some(later));
    }

    #[test]
    fn a_request_waits_only_while_a_load_or_preparation_runs() {
        let now = Instant::now();
        for (changes, waits) in [
            (vec![], false),
            (vec![prep()], true),
            (vec![load()], true),
            (vec![load(), Change::Loaded], false),
            (vec![Change::LoadFailed("x".into())], false),
        ] {
            let mut state = after(&changes);
            assert!(
                !shown(&state, now).request_waits,
                "{changes:?}: nobody asks"
            );
            state.waiting = 1;
            assert_eq!(shown(&state, now).request_waits, waits, "{changes:?}");
        }
    }

    // The helper unloads the model after 30 minutes without a request
    // (`server::IDLE_UNLOAD`), as `prewarm::still_loaded` counts it.
    #[test]
    fn a_ready_model_is_idle_once_the_helper_has_unloaded_it() {
        let used = Instant::now();
        let mut state = State::default();
        state.apply(Change::Loaded, used);
        assert_eq!(
            shown(&state, used + Duration::from_secs(25 * 60)).activity,
            LocalModelActivity::Ready
        );
        assert_eq!(
            shown(&state, used + Duration::from_secs(31 * 60)).activity,
            LocalModelActivity::Idle
        );
        let at = recheck_at(&state).expect("a ready model turns idle by the clock");
        assert!(super::super::prewarm::still_loaded(
            used,
            at - Duration::from_millis(1)
        ));
        assert!(!super::super::prewarm::still_loaded(used, at));
        assert_eq!(recheck_at(&after(&[load()])), None);
    }

    // The app tells the frontend what it shows when it starts following,
    // then each change, never the same twice in a row.
    #[tokio::test]
    async fn follow_sends_what_it_shows_at_first_and_each_change_once() {
        let (sender, receiver) = tokio::sync::watch::channel(State::default());
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let following = tokio::spawn({
            let sent = sent.clone();
            follow(receiver, move |shown| sent.lock().unwrap().push(shown))
        });
        let step = |change: Change| {
            sender.send_if_modified(|state| state.apply(change, Instant::now()));
        };
        tokio::time::sleep(Duration::from_millis(20)).await;
        step(load());
        tokio::time::sleep(Duration::from_millis(20)).await;
        sender.send_modify(|state| state.waiting += 1);
        tokio::time::sleep(Duration::from_millis(20)).await;
        step(Change::Loaded);
        tokio::time::sleep(Duration::from_millis(20)).await;
        // Nothing new to show: waiting ends while ready, used again.
        sender.send_modify(|state| state.waiting -= 1);
        tokio::time::sleep(Duration::from_millis(20)).await;
        step(Change::Used);
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(sender);
        tokio::time::timeout(Duration::from_secs(2), following)
            .await
            .expect("follow ends with the server")
            .unwrap();
        let shown = |activity, request_waits| Shown {
            model: (activity != LocalModelActivity::Idle).then(|| PathBuf::from(A)),
            activity,
            request_waits,
        };
        assert_eq!(
            *sent.lock().unwrap(),
            vec![
                shown(LocalModelActivity::Idle, false),
                shown(LocalModelActivity::Loading, false),
                shown(LocalModelActivity::Loading, true),
                shown(LocalModelActivity::Ready, false),
            ]
        );
    }

    // Several models (user, 2026-12-04): the state names the file it is
    // about, so each model's status shows only its own activity.
    #[test]
    fn the_activity_names_the_model_it_is_about() {
        let now = Instant::now();
        let mut state = State::default();
        assert_eq!(shown(&state, now).model, None);
        state.apply(load(), now);
        assert_eq!(shown(&state, now).model, Some(PathBuf::from(A)));
        state.apply(Change::Loaded, now);
        assert_eq!(shown(&state, now).activity, LocalModelActivity::Ready);
        assert_eq!(shown(&state, now).model, Some(PathBuf::from(A)));
        state.apply(load_of(B), now);
        assert_eq!(shown(&state, now).activity, LocalModelActivity::Loading);
        assert_eq!(
            shown(&state, now).model,
            Some(PathBuf::from(B)),
            "the new one"
        );
        state.apply(Change::LoadFailed("no port".into()), now);
        assert_eq!(shown(&state, now).model, Some(PathBuf::from(B)), "B failed");
        state.apply(Change::Stopped, now);
        assert_eq!(shown(&state, now), Shown::idle());
    }

    #[test]
    fn a_preparation_names_its_model_also_when_it_did_not_start() {
        let now = Instant::now();
        let state = after(&[prep()]);
        assert_eq!(shown(&state, now).model, Some(PathBuf::from(A)));
        let state = after(&[prep(), prep_ended(None)]);
        assert_eq!(shown(&state, now), Shown::idle());
        let state = after(&[Change::PreparationEnded {
            model: PathBuf::from(B),
            failure: Some("No such file".into()),
        }]);
        assert_eq!(shown(&state, now).activity, failed("No such file"));
        assert_eq!(shown(&state, now).model, Some(PathBuf::from(B)));
    }

    #[test]
    fn a_model_the_helper_unloaded_is_idle_without_a_model() {
        let used = Instant::now();
        let state = after(&[load(), Change::Loaded]);
        let later = shown(&state, used + Duration::from_secs(31 * 60));
        assert_eq!(later.activity, LocalModelActivity::Idle);
        assert_eq!(later.model, None);
    }

    #[test]
    fn each_model_shows_only_its_own_activity() {
        let now = Instant::now();
        let loading_b = shown(&after(&[load_of(B)]), now);
        assert_eq!(
            of_model(&loading_b, Path::new(B)),
            LocalModelActivity::Loading
        );
        assert_eq!(of_model(&loading_b, Path::new(A)), LocalModelActivity::Idle);
        assert_eq!(
            of_model(&Shown::idle(), Path::new(A)),
            LocalModelActivity::Idle
        );
    }

    // Deleting a model's file ends what the state says about it, and only
    // that.
    #[test]
    fn a_deleted_model_s_failure_ends_with_it() {
        let now = Instant::now();
        let mut state = after(&[load(), Change::LoadFailed("does not fit".into())]);
        assert!(!state.apply(
            Change::Deleted {
                model: PathBuf::from(B)
            },
            now
        ));
        assert_eq!(state.activity, failed("does not fit"));
        assert!(state.apply(
            Change::Deleted {
                model: PathBuf::from(A)
            },
            now
        ));
        assert_eq!(shown(&state, now), Shown::idle());
    }
}
