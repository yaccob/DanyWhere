//! DanyWhere: the app's input method on macOS, [`AppInputMethod`]: the
//! bundled input method, its installed copy, its input source and the link,
//! put together behind [`InputMethod`] (semantics in its doc comments and
//! PROTOCOL.md).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use super::install::Host;
use super::link::{HeldAnswer, ImLink, InsertAnswer, LinkError, Listeners};
use super::paths::BundledInputMethod;
use super::sources::InputSources;
use crate::input_method::app_caches::{self, CacheState};
use danywhere_core::input_method_catch::CatchKey;
use danywhere_core::insertion::{
    HoldId, HoldKind, InputMethod, InputMethodStatus, InsertFailure, Inserted,
};

/// How long an insertion waits for each step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    /// For the input method to link up after its source was selected.
    pub link: Duration,
    /// How long of `link` passes before the source is selected once more
    /// (another source, then DanyWhere's).
    pub reselect_after: Duration,
    /// For a text field to have the input method.
    pub client: Duration,
    /// How long of `client` passes before the activation of the application
    /// in front goes round (`InputSources::reconnect_focused_field`).
    pub reconnect_after: Duration,
    /// For the answer to `insert`.
    pub answer: Duration,
    /// For the whole insertion.
    pub total: Duration,
    /// The answer gets at least this long, even past `total`.
    pub min_answer: Duration,
    /// For the input method to quit before its copy is replaced.
    pub quit: Duration,
    /// Stage 2, the test builds only: how long the text of a key the input
    /// method holds waits before its `release`
    /// (`input_method_catch::test_release_delay`); none elsewhere.
    pub release_delay: Duration,
    /// Stage 2, the test builds only: how long the input method holds a
    /// caught key, in place of the app's (`input_method_catch::test_hold_ms`);
    /// `None` elsewhere.
    pub hold_ms: Option<u64>,
}

impl Default for Timeouts {
    fn default() -> Self {
        Timeouts {
            link: Duration::from_millis(1500),
            reselect_after: Duration::from_millis(500),
            client: Duration::from_millis(1000),
            reconnect_after: Duration::from_millis(250),
            answer: Duration::from_millis(1500),
            total: Duration::from_millis(2500),
            min_answer: Duration::from_millis(500),
            quit: Duration::from_millis(1000),
            release_delay: Duration::ZERO,
            hold_ms: None,
        }
    }
}

/// The source and layout to go back to after a dictation.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Remembered {
    source: String,
    layout: Option<String>,
}

/// The operations that hold the DanyWhere source (`InputMethod::begin`), and
/// what to go back to when the last of them ends. Dictations and "Paste
/// Last" overlap: a recording starts while the previous dictation's text is
/// still being inserted.
#[derive(Debug, Default)]
struct Holds {
    /// Operations between their `begin` and their `end`.
    count: usize,
    remembered: Option<Remembered>,
}

/// Whose text a caught key goes out with (`InputMethod::insert`): the end
/// key of the recording that ran when it was caught, so the text of that
/// recording's hold ([`HoldKind::Recording`]), never another dictation's
/// still being post-processed or "Paste Last"'s. Moments are counted on one
/// clock: each hold's id is the moment it began.
#[derive(Debug, Default)]
struct CatchOwners {
    clock: u64,
    /// The id of the hold begun last.
    last_hold: u64,
    /// The moment an armed catch was last disarmed: a recording's end.
    disarmed_at: u64,
    /// The ids of the latest holds that recordings' starts took.
    recording_holds: std::collections::VecDeque<u64>,
    /// The latest caught keys, by catch id: the moment the catch was last
    /// disarmed before the key was caught, and the moment it was caught.
    caught: std::collections::VecDeque<(u64, u64, u64)>,
}

/// How many recordings' holds and caught keys [`CatchOwners`] keeps: one
/// recording runs at a time, so a few are plenty.
const OWNERS_KEPT: usize = 8;

impl CatchOwners {
    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    fn began(&mut self, kind: HoldKind) -> HoldId {
        let id = self.tick();
        self.last_hold = id;
        if kind == HoldKind::Recording {
            if self.recording_holds.len() == OWNERS_KEPT {
                self.recording_holds.pop_front();
            }
            self.recording_holds.push_back(id);
        }
        HoldId(id)
    }

    fn disarmed(&mut self) {
        self.disarmed_at = self.tick();
    }

    fn key_caught(&mut self, catch: u64) {
        let at = self.tick();
        if self.caught.len() == OWNERS_KEPT {
            self.caught.pop_front();
        }
        self.caught.push_back((catch, self.disarmed_at, at));
    }

    /// The hold whose text the key of `catch` goes out with: the newest
    /// recording's hold begun before its key was caught, and after the
    /// previous recording's catch was disarmed (that recording's hold is
    /// its own dictation's, which may still be post-processed). `None`
    /// where none is (a recording that took no hold): the key's hold runs
    /// out, it goes nowhere, and the text goes in without it.
    fn owner(&self, catch: u64) -> Option<HoldId> {
        let (_, disarmed_at, caught_at) = self.caught.iter().rev().find(|c| c.0 == catch)?;
        self.recording_holds
            .iter()
            .rev()
            .find(|&&id| id > *disarmed_at && id < *caught_at)
            .map(|&id| HoldId(id))
    }
}

/// What this run did to the applications' input source caches
/// (`app_caches`): an application whose cache lacks the DanyWhere source
/// ignores the source until it restarts with a new cache.
#[derive(Debug, Default)]
struct AppCaches {
    /// The caches that lack the source were removed, once per run, while it
    /// is added.
    renewed: bool,
    /// When this run removed each application's cache, by bundle id: one
    /// launched before then still ignores the source.
    removed: HashMap<String, SystemTime>,
}

/// Why the DanyWhere source isn't selected.
enum NotSelected {
    /// The current source can't be read (the main thread didn't answer in
    /// time): selecting its own then could leave it selected for good.
    CurrentUnknown,
    /// Selecting it failed.
    Failed,
}

/// The input method of this app on macOS.
pub struct AppInputMethod {
    bundled: Option<BundledInputMethod>,
    installed: PathBuf,
    sources: Arc<dyn InputSources>,
    link: Arc<dyn ImLink>,
    host: Arc<dyn Host>,
    timeouts: Timeouts,
    holds: Mutex<Holds>,
    app_caches: Mutex<AppCaches>,
    /// The armed catch whose lost field was brought back last
    /// (`InputMethod::keep_field`): once per catch.
    field_kept_for: Mutex<Option<u64>>,
    /// Whose text each caught key goes out with.
    owners: Arc<Mutex<CatchOwners>>,
}

impl AppInputMethod {
    /// `bundled` is the input method in the app (`None`: this build has
    /// none), `installed` where its copy goes.
    pub fn new(
        bundled: Option<BundledInputMethod>,
        installed: PathBuf,
        sources: Arc<dyn InputSources>,
        link: Arc<dyn ImLink>,
        host: Arc<dyn Host>,
        timeouts: Timeouts,
    ) -> Self {
        let im = AppInputMethod {
            bundled,
            installed,
            sources,
            link,
            host,
            timeouts,
            holds: Mutex::new(Holds::default()),
            app_caches: Mutex::new(AppCaches::default()),
            field_kept_for: Mutex::new(None),
            owners: Arc::new(Mutex::new(CatchOwners::default())),
        };
        // Caught keys are noted from the start, whoever listens later.
        im.hand_listeners(Box::new(|_| {}), Box::new(|| {}));
        im
    }

    fn owners(&self) -> std::sync::MutexGuard<'_, CatchOwners> {
        self.owners
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Hands the link `caught` and `field`, noting first, for each caught
    /// key, when it was caught ([`CatchOwners::key_caught`]): before the
    /// listener ends the recording with it.
    fn hand_listeners(
        &self,
        caught: Box<dyn Fn(CatchKey) + Send + Sync>,
        field: Box<dyn Fn() + Send + Sync>,
    ) {
        let link = Arc::downgrade(&self.link);
        let owners = Arc::clone(&self.owners);
        self.link.when_keys_come(Listeners {
            caught: Box::new(move |key| {
                if let Some(catch) = link.upgrade().and_then(|link| link.caught()) {
                    owners
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .key_caught(catch);
                }
                caught(key)
            }),
            field,
        });
    }

    /// The caught key whose text `hold` is, if one is caught now.
    fn caught_for(&self, hold: HoldId) -> Option<u64> {
        let catch = self.link.caught()?;
        let owner = self.owners().owner(catch);
        if owner == Some(hold) {
            return Some(catch);
        }
        log::info!(
            "Input method: the key it holds is another dictation's end key ({}); this text goes in without it",
            match owner {
                Some(owner) => format!("hold #{}", owner.0),
                None => "no hold of a recording".into(),
            }
        );
        None
    }

    /// Only for tests: the hold begun last.
    #[cfg(test)]
    fn newest_hold(&self) -> HoldId {
        HoldId(self.owners().last_hold)
    }

    /// Whether the recording [`InputMethod::keep_field`] brings a field
    /// back for still runs: a hold is on the source and `armed` is still
    /// the catch armed. Asked again before each step that changes
    /// something, since each of them waits.
    fn still_keeping(&self, armed: u64, holds: &Holds) -> bool {
        let running = holds.count > 0 && self.link.armed() == Some(armed);
        if !running {
            log::info!(
                "Input method: the recording of catch #{armed} ended while its field was being brought back; nothing more is done"
            );
        }
        running
    }

    /// Everything an insertion needs before its message: the source added and selected, the input method linked,
    /// and a text field reported (with the activation round when none
    /// reports by itself). `started` is when the operation began; it counts
    /// against `Timeouts::total`.
    fn reach_field(&self, started: Instant) -> Result<(), InsertFailure> {
        let Some(id) = self.id() else {
            return Err(InsertFailure::NotAdded);
        };
        if !self.added() {
            return Err(InsertFailure::NotAdded);
        }
        // The user may have chosen another source since `begin`.
        if self.select_ours(&mut self.holds(), id).is_err() {
            return Err(InsertFailure::NotSelected);
        }
        let left =
            |limit: Duration| limit.min(self.timeouts.total.saturating_sub(started.elapsed()));
        // A replaced copy (an update) wasn't started by the first selection
        // of its source, but by the next one (2026-11-24).
        if !self
            .link
            .wait_connected(left(self.timeouts.link.min(self.timeouts.reselect_after)))
        {
            log::info!(
                "Input method: it didn't link up in {} ms; selecting its source once more",
                started.elapsed().as_millis()
            );
            self.select_ours_once_more(id);
        }
        if !self
            .link
            .wait_connected(left(self.timeouts.link.saturating_sub(started.elapsed())))
        {
            log::info!("Input method: it didn't link up in time");
            return Err(InsertFailure::NotConnected);
        }
        if self.link.active_client().is_none() {
            let waiting = Instant::now();
            let wait = left(self.timeouts.client).min(
                self.timeouts
                    .total
                    .saturating_sub(started.elapsed())
                    .saturating_sub(self.timeouts.min_answer),
            );
            // macOS doesn't always hand the focused field to a source a
            // program selected (the second dictation into the same field,
            // 2026-11-24); an activation of its application does.
            if !self
                .link
                .wait_active(wait.min(self.timeouts.reconnect_after))
            {
                log::info!(
                    "Input method: no text field reported in {} ms; taking the activation round",
                    waiting.elapsed().as_millis()
                );
                let went_back = self.sources.reconnect_focused_field();
                let own = self.bundled.as_ref().map(|bundled| bundled.app_id.as_str());
                let rest = wait.saturating_sub(waiting.elapsed());
                // While DanyWhere holds the activation, its own window reports
                // its field first, even a hidden one; the app in front reports
                // when the activation is back, about 130 ms later. Wait for
                // that one (2026-12-01: giving up at the first report lost
                // every such dictation), and never insert into DanyWhere's
                // own window here (2026-11-29, four dictations landed in
                // NoAX's window instead of TextEdit).
                let reported = match own {
                    Some(own) => self.link.wait_active_other_than(own, rest),
                    None => self.link.wait_active(rest),
                };
                if !reported && own.is_some() && self.link.active_client().as_deref() == own {
                    log::info!(
                        "Input method: only DanyWhere's own window reported a text field during the activation round; not inserting there"
                    );
                    return Err(InsertFailure::NoClient);
                } else if reported {
                    log::info!(
                        "Input method: {} reported its text field after the activation went round ({} ms)",
                        self.link
                            .active_client()
                            .unwrap_or_else(|| "an app".into()),
                        waiting.elapsed().as_millis()
                    );
                } else {
                    log::info!(
                        "Input method: still no text field reported{}; asking anyway",
                        if went_back {
                            ""
                        } else {
                            " (the activation didn't go back)"
                        }
                    );
                }
            }
        }
        Ok(())
    }

    /// A copy is in `~/Library/Input Methods`.
    pub fn is_installed(&self) -> bool {
        self.bundled.is_some() && self.installed.join("Contents/Info.plist").is_file()
    }

    /// The input source id of the DanyWhere source.
    fn id(&self) -> Option<&str> {
        self.bundled.as_ref().map(|bundled| bundled.id.as_str())
    }

    /// Whether the DanyWhere source is the current one.
    fn ours_is_current(&self, id: &str) -> bool {
        self.sources.current_source().as_deref() == Some(id)
    }

    /// The holds, locked: `begin`, `insert`'s selecting, `end` and undoing a
    /// leftover selection each run as one step.
    fn holds(&self) -> std::sync::MutexGuard<'_, Holds> {
        self.holds
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// What this run did to the applications' input source caches, locked:
    /// removing them and asking about one application run one at a time.
    fn app_caches(&self) -> std::sync::MutexGuard<'_, AppCaches> {
        self.app_caches
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Once per run, with the DanyWhere source `id` added: removes the input
    /// source caches of the applications that lack it
    /// (`app_caches::remove_stale`), so each builds a new one, with the
    /// source, at its next start. At startup and at the first `begin` after
    /// the user added the source.
    fn renew_app_caches(&self, id: &str) {
        let mut caches = self.app_caches();
        if caches.renewed {
            return;
        }
        caches.renewed = true;
        let Some(root) = self.host.user_cache_dir() else {
            log::warn!(
                "Input method: no per-user cache folder; the apps keep their input source caches"
            );
            return;
        };
        let removed = app_caches::remove_stale(&root, id);
        if removed.is_empty() {
            log::info!("Input method: every app's input source cache knows its source");
            return;
        }
        log::info!(
            "Input method: removed the input source caches that lacked its source: {}",
            removed.join(", ")
        );
        let now = SystemTime::now();
        for bundle_id in removed {
            caches.removed.insert(bundle_id, now);
        }
    }

    /// Makes the DanyWhere source the current one. When another is current,
    /// remembers it and its keyboard layout to go back to (the user's choice
    /// made meanwhile replaces what was remembered) and tells the input
    /// method. Selects nothing while the current source can't be read.
    fn select_ours(&self, holds: &mut Holds, id: &str) -> Result<(), NotSelected> {
        let Some(current) = self.sources.current_source() else {
            log::warn!("Input method: the current input source is unknown; not selecting its own");
            return Err(NotSelected::CurrentUnknown);
        };
        if current == id {
            return Ok(());
        }
        let layout = self.sources.current_layout();
        log::debug!("Input method: remembering {current} (layout {layout:?})");
        self.link.set_layout(layout.clone());
        self.link.set_restore(Some(current.clone()));
        holds.remembered = Some(Remembered {
            source: current,
            layout,
        });
        self.sources.select(id).map_err(|e| {
            log::warn!("Input method: selecting its source failed: {e}");
            NotSelected::Failed
        })
    }

    /// Selects another source and then DanyWhere's again, leaving the holds
    /// and what they go back to as they are: the source from before, else
    /// macOS's ASCII-capable layout.
    fn select_ours_once_more(&self, id: &str) {
        let holds = self.holds();
        let other = holds
            .remembered
            .as_ref()
            .map(|remembered| remembered.source.clone())
            .or_else(|| self.sources.ascii_capable_layout());
        let Some(other) = other.filter(|other| other != id) else {
            log::debug!("Input method: no other source to select in between");
            return;
        };
        if let Err(e) = self.sources.select(&other) {
            log::warn!("Input method: selecting {other} in between failed: {e}");
            return;
        }
        if let Err(e) = self.sources.select(id) {
            log::warn!("Input method: selecting its source again failed: {e}");
        }
    }

    /// Replaces the installed copy with the bundled one and registers it.
    /// A running input method is asked to quit first, else ended.
    fn install_copy(&self, bundled: &BundledInputMethod) -> Result<(), String> {
        if self.is_installed() {
            self.stop_running(bundled);
        }
        super::install::copy_into_place(&bundled.path, &self.installed)
            .map_err(|e| format!("Couldn't copy the input method: {e}"))?;
        log::info!(
            "Input method: copied version {} to {}",
            bundled.version,
            self.installed.display()
        );
        self.sources.register(&self.installed)
    }

    fn stop_running(&self, bundled: &BundledInputMethod) {
        if self.link.quit() {
            log::info!("Input method: asked the running input method to quit");
            if self.link.wait_disconnected(self.timeouts.quit) {
                return;
            }
            log::info!("Input method: it didn't quit in time");
        }
        self.host.terminate(&bundled.id);
    }

    /// At startup: replaces an installed copy that differs from the bundled
    /// one and registers it again. `Ok(true)` if it did; nothing is
    /// installed where no copy is.
    pub fn update_installed_copy(&self) -> Result<bool, String> {
        let Some(bundled) = &self.bundled else {
            return Ok(false);
        };
        if !self.is_installed()
            || !super::install::differs(&bundled.path, &self.installed, &bundled.executable)
        {
            return Ok(false);
        }
        log::info!("Input method: the installed copy is outdated; updating it");
        self.install_copy(bundled)?;
        Ok(true)
    }

    /// At startup: installs this input method with `install`
    /// (`input_method::install`) at once, asking macOS nothing, so whoever
    /// asks next gets it; then, on a thread of its own, updates an installed
    /// copy that differs ([`Self::update_installed_copy`]), undoes a
    /// selection left over after a crash ([`Self::leave_leftover_selection`],
    /// which leaves a selection alone that a dictation begun meanwhile
    /// holds) and, with the source added, removes the applications' input
    /// source caches that lack it ([`Self::renew_app_caches`]). The thread,
    /// for tests.
    pub fn install_then_prepare(
        self: Arc<Self>,
        install: impl FnOnce(Arc<dyn InputMethod>),
    ) -> Option<std::thread::JoinHandle<()>> {
        install(Arc::clone(&self) as Arc<dyn InputMethod>);
        let spawned = std::thread::Builder::new()
            .name("input-method-start".into())
            .spawn(move || {
                match self.update_installed_copy() {
                    Ok(true) => log::info!("Input method: the installed copy was updated"),
                    Ok(false) => {}
                    Err(e) => log::warn!("Input method: updating the installed copy failed: {e}"),
                }
                self.leave_leftover_selection();
                if let Some(id) = self.id() {
                    if self.added() {
                        self.renew_app_caches(id);
                    }
                }
                log::info!("Input method: ready ({:?})", self.status());
            });
        match spawned {
            Ok(handle) => Some(handle),
            Err(e) => {
                log::error!("Input method: no thread to start on: {e}");
                None
            }
        }
    }

    /// At startup: if the DanyWhere source is the current one (left over
    /// after a crash), selects an ASCII-capable keyboard layout. Whether it
    /// did. Nothing while an operation holds the source: the app installs
    /// its input method first, so a dictation may already have begun.
    pub fn leave_leftover_selection(&self) -> bool {
        let Some(id) = self.id() else {
            return false;
        };
        let holds = self.holds();
        if holds.count > 0 || !self.ours_is_current(id) {
            return false;
        }
        let Some(layout) = self.sources.ascii_capable_layout() else {
            log::warn!("Input method: left selected, but no keyboard layout to go back to");
            return false;
        };
        match self.sources.select(&layout) {
            Ok(()) => {
                log::info!("Input method: was left selected; selected {layout} again");
                true
            }
            Err(e) => {
                log::warn!("Input method: was left selected; selecting {layout} failed: {e}");
                false
            }
        }
    }
}

impl InputMethod for AppInputMethod {
    fn added(&self) -> bool {
        match self.id() {
            Some(id) => self.is_installed() && self.sources.is_added(id),
            None => false,
        }
    }

    fn status(&self) -> InputMethodStatus {
        if self.bundled.is_none() {
            return InputMethodStatus::default();
        }
        InputMethodStatus {
            available: true,
            installed: self.is_installed(),
            added: self.added(),
            connected: self.link.connected(),
        }
    }

    fn begin(&self, kind: HoldKind) -> HoldId {
        let hold = self.owners().began(kind);
        let added = {
            // Counted whatever happens below: its `end` comes all the same.
            let mut holds = self.holds();
            holds.count += 1;
            log::debug!("Input method: {} operation(s) hold its source", holds.count);
            match self.id() {
                Some(id) if self.added() => {
                    // Errors are logged; inserting tries again and falls back.
                    let _ = self.select_ours(&mut holds, id);
                    Some(id)
                }
                _ => None,
            }
        };
        // The user may have added the source while DanyWhere runs.
        if let Some(id) = added {
            self.renew_app_caches(id);
        }
        hold
    }

    fn insert(&self, text: &str, hold: HoldId) -> Result<Inserted, InsertFailure> {
        let started = Instant::now();
        // Stage 2: only the recording's own text releases its end key.
        let caught = self.caught_for(hold);
        // The test stand's switch: what an application does with a key
        // held that long.
        if !self.timeouts.release_delay.is_zero() && caught.is_some() {
            log::info!(
                "Input method: holding back the text of the key it holds for {} ms (test build switch)",
                self.timeouts.release_delay.as_millis()
            );
            std::thread::sleep(self.timeouts.release_delay);
        }
        // Stage 2: the key the input method caught for this text goes
        // through right after it.
        if let Some(released) =
            caught.and_then(|catch| self.link.release(catch, text, self.timeouts.answer))
        {
            match released {
                Ok(HeldAnswer::Released { client }) => {
                    log::info!(
                        "Input method: inserted into {} with the key it held, which went through, in {} ms",
                        client.as_deref().unwrap_or("an unknown app"),
                        started.elapsed().as_millis()
                    );
                    return Ok(Inserted { client });
                }
                Ok(HeldAnswer::InsertFailed(reason)) => {
                    log::info!(
                        "Input method: the text didn't go in with the key it held ({reason}); the key went nowhere"
                    );
                    return Err(InsertFailure::Failed(reason));
                }
                Ok(HeldAnswer::TimedOut | HeldAnswer::NotHeld) => log::info!(
                    "Input method: the key it held went nowhere, its hold ran out before the text came; inserting the text alone"
                ),
                // A link that came back: the text goes in as without the key.
                Err(LinkError::NotConnected) => log::info!(
                    "Input method: the key it held went nowhere, the link is gone; inserting the text alone"
                ),
                // Sent: the text may have arrived all the same.
                Err(LinkError::Timeout | LinkError::Disconnected) => {
                    return Err(InsertFailure::Unanswered)
                }
                Err(LinkError::Io(e)) => {
                    return Err(InsertFailure::Failed(format!("sending failed: {e}")))
                }
            }
        }
        self.reach_field(started)?;
        let left =
            |limit: Duration| limit.min(self.timeouts.total.saturating_sub(started.elapsed()));
        let answer_time = left(self.timeouts.answer).max(self.timeouts.min_answer);
        let result = match self.link.insert(text, answer_time) {
            Ok(InsertAnswer::Inserted { client }) => Ok(Inserted { client }),
            Ok(InsertAnswer::NoClient) => Err(InsertFailure::NoClient),
            Ok(InsertAnswer::Error(reason)) => Err(InsertFailure::Failed(reason)),
            Err(LinkError::NotConnected) => Err(InsertFailure::NotConnected),
            // Sent: the text may have arrived all the same.
            Err(LinkError::Timeout | LinkError::Disconnected) => Err(InsertFailure::Unanswered),
            Err(LinkError::Io(e)) => Err(InsertFailure::Failed(format!("sending failed: {e}"))),
        };
        match &result {
            Ok(inserted) => log::info!(
                "Input method: inserted into {} in {} ms",
                inserted.client.as_deref().unwrap_or("an unknown app"),
                started.elapsed().as_millis()
            ),
            Err(failure) => log::info!(
                "Input method: not inserted ({failure:?}) after {} ms",
                started.elapsed().as_millis()
            ),
        }
        result
    }

    fn end(&self) {
        let mut holds = self.holds();
        if holds.count == 0 {
            log::warn!("Input method: an end without its begin; ignored");
            return;
        }
        holds.count -= 1;
        if holds.count > 0 {
            log::debug!(
                "Input method: {} operation(s) still hold its source",
                holds.count
            );
            return;
        }
        let Some(id) = self.id() else {
            return;
        };
        if let Some(remembered) = holds.remembered.take() {
            match self.sources.current_source() {
                Some(current) if current != id => {
                    log::debug!("Input method: another source was chosen meanwhile; it stays");
                }
                // DanyWhere's, or unknown (the main thread didn't answer):
                // back to the one from before rather than leaving its own
                // selected.
                _ => match self.sources.select(&remembered.source) {
                    Ok(()) => log::debug!("Input method: selected {} again", remembered.source),
                    Err(e) => log::warn!(
                        "Input method: selecting {} again failed: {e}",
                        remembered.source
                    ),
                },
            }
        }
        self.link.set_restore(None);
        self.link.set_layout(None);
    }

    fn catch_keys(&self, keys: &[CatchKey], hold_ms: u64) -> bool {
        if keys.is_empty() && self.link.armed().is_some() {
            self.owners().disarmed();
        }
        self.link
            .catch(keys, self.timeouts.hold_ms.unwrap_or(hold_ms));
        // A field that went before the catch was armed told nobody to keep
        // it (the test stand, 2026-12-19: `inactive` 2 ms before the catch).
        let bring_back = !keys.is_empty() && !self.has_field();
        if bring_back {
            log::debug!(
                "Input method: armed while no text field has it; one is to be brought back"
            );
        }
        bring_back
    }

    fn keep_field(&self) {
        let Some(id) = self.id() else {
            return;
        };
        let Some(armed) = self.link.armed() else {
            log::debug!("Input method: no catch is armed; no field to keep");
            return;
        };
        if !self.added() || self.holds().count == 0 {
            log::debug!(
                "Input method: its source isn't added or no recording holds it; no field to keep"
            );
            return;
        }
        {
            let mut kept = self
                .field_kept_for
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if *kept == Some(armed) {
                log::debug!(
                    "Input method: the field was brought back once for catch #{armed}; not again"
                );
                return;
            }
            *kept = Some(armed);
        }
        let started = Instant::now();
        // IMK may deactivate one field before it activates the next.
        if self.link.wait_active(self.timeouts.reconnect_after) {
            log::info!(
                "Input method: a text field had it again by itself during the recording ({} ms)",
                started.elapsed().as_millis()
            );
            return;
        }
        let Some(current) = self.sources.current_source() else {
            log::info!("Input method: no text field has it during the recording, and the current input source is unknown; left as it is");
            return;
        };
        if current != id {
            // Under the holds' lock, which `end` takes too: once the
            // recording ended, its source is put back and stays.
            let mut holds = self.holds();
            if !self.still_keeping(armed, &holds) {
                return;
            }
            log::info!("Input method: no text field has it during the recording, and {current} became the current input source; selecting its own again");
            let selected = self.select_ours(&mut holds, id);
            drop(holds);
            if selected.is_err() {
                return;
            }
            if self.link.wait_active(self.timeouts.client) {
                log::info!(
                    "Input method: a text field had it again after its source was selected again ({} ms)",
                    started.elapsed().as_millis()
                );
                return;
            }
        } else {
            log::info!("Input method: no text field has it during the recording, while its source is still the current one; taking the activation round");
        }
        if !self.still_keeping(armed, &self.holds()) {
            return;
        }
        let went_back = self.sources.reconnect_focused_field();
        let reported = match self.bundled.as_ref() {
            Some(bundled) => self
                .link
                .wait_active_other_than(&bundled.app_id, self.timeouts.client),
            None => self.link.wait_active(self.timeouts.client),
        };
        log::info!(
            "Input method: {} after the activation went round{} ({} ms)",
            if reported {
                "a text field had it again"
            } else {
                "still no text field had it"
            },
            if went_back {
                ""
            } else {
                " (the activation didn't go back)"
            },
            started.elapsed().as_millis()
        );
    }

    fn has_field(&self) -> bool {
        self.link.connected() && self.link.active_client().is_some()
    }

    fn when_keys_come(
        &self,
        caught: Box<dyn Fn(CatchKey) + Send + Sync>,
        field: Box<dyn Fn() + Send + Sync>,
    ) {
        self.hand_listeners(caught, field);
    }

    fn set_up(&self) -> Result<(), String> {
        let Some(bundled) = &self.bundled else {
            return Err("This build has no input method".into());
        };
        if !self.is_installed()
            || super::install::differs(&bundled.path, &self.installed, &bundled.executable)
        {
            self.install_copy(bundled)?;
        } else {
            self.sources.register(&self.installed)?;
        }
        // System Settings doesn't renew its own cache of input sources when
        // one is registered, and a running one keeps its list in memory;
        // without this the source may be missing under "+".
        self.host.quit_settings();
        self.host.forget_settings_cache();
        self.host.open_settings()
    }

    fn restart_needed(&self, bundle_id: &str) -> bool {
        let Some(id) = self.id() else {
            return false;
        };
        if !self.added() {
            return false;
        }
        let Some(root) = self.host.user_cache_dir() else {
            return false;
        };
        let mut caches = self.app_caches();
        if app_caches::state(&root, bundle_id, id) == CacheState::Lacks {
            // Written before the source was added, and still there: gone
            // now, so the restart builds a new one.
            if !app_caches::remove_stale_of(&root, bundle_id, id) {
                log::warn!("Input method: {bundle_id}'s input source cache lacks its source and wasn't removed");
                return false;
            }
            log::info!(
                "Input method: removed {bundle_id}'s input source cache, which lacked its source"
            );
            caches
                .removed
                .insert(bundle_id.to_string(), SystemTime::now());
            return true;
        }
        let Some(removed_at) = caches.removed.get(bundle_id).copied() else {
            return false;
        };
        match self.host.launched_at(bundle_id) {
            Some(launched) if launched < removed_at => {
                log::info!("Input method: {bundle_id} was launched before its input source cache was removed; it needs a restart");
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests;
