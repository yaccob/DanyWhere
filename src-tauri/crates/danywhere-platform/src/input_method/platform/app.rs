//! DanyWhere: the app's input method on macOS, [`AppInputMethod`]: the
//! bundled input method, its installed copy, its input source and the link,
//! put together behind [`InputMethod`] (semantics in its doc comments and
//! PROTOCOL.md).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use super::install::Host;
use super::link::{ImLink, InsertAnswer, LinkError, SelectionAnswer};
use super::paths::BundledInputMethod;
use super::sources::InputSources;
use crate::input_method::app_caches::{self, CacheState};
use danywhere_core::insertion::{
    FieldSelection, InputMethod, InputMethodStatus, InsertFailure, Inserted,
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
        AppInputMethod {
            bundled,
            installed,
            sources,
            link,
            host,
            timeouts,
            holds: Mutex::new(Holds::default()),
            app_caches: Mutex::new(AppCaches::default()),
        }
    }

    /// Everything an insertion or a selection read needs before its
    /// message: the source added and selected, the input method linked,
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

    fn begin(&self) {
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
    }

    fn insert(&self, text: &str, after_selection: bool) -> Result<Inserted, InsertFailure> {
        let started = Instant::now();
        self.reach_field(started)?;
        let left =
            |limit: Duration| limit.min(self.timeouts.total.saturating_sub(started.elapsed()));
        let answer_time = left(self.timeouts.answer).max(self.timeouts.min_answer);
        let result = match self.link.insert(text, after_selection, answer_time) {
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

    fn selection(&self) -> Result<FieldSelection, InsertFailure> {
        let started = Instant::now();
        // The first dictation after DanyWhere started: macOS launches the
        // input method at the selection of its source, and it linked up
        // only after about 2 s (NoAX, 2026-12-01), past one insertion's
        // wait. The read is off the start's path, so it waits once more.
        let reached = match self.reach_field(started) {
            Err(InsertFailure::NotConnected) => {
                log::info!("Input method: not linked up yet for the selection; waiting once more");
                let again = Instant::now();
                self.reach_field(again).map(|()| again)
            }
            other => other.map(|()| started),
        }?;
        let answer_time = self
            .timeouts
            .answer
            .min(self.timeouts.total.saturating_sub(reached.elapsed()))
            .max(self.timeouts.min_answer);
        let result = match self.link.read_selection(answer_time) {
            Ok(SelectionAnswer::Selected {
                client,
                range,
                text,
            }) => Ok(FieldSelection {
                client,
                range,
                text,
            }),
            Ok(SelectionAnswer::NoClient) => Err(InsertFailure::NoClient),
            Ok(SelectionAnswer::Error(reason)) => Err(InsertFailure::Failed(reason)),
            Err(LinkError::NotConnected) => Err(InsertFailure::NotConnected),
            Err(LinkError::Timeout | LinkError::Disconnected) => Err(InsertFailure::Unanswered),
            Err(LinkError::Io(e)) => Err(InsertFailure::Failed(format!("sending failed: {e}"))),
        };
        match &result {
            Ok(field) => log::info!(
                "Input method: the field in {} tells {} in {} ms",
                field.client.as_deref().unwrap_or("an unknown app"),
                match (field.range, field.text.as_deref()) {
                    (None, _) => "no selected range".to_string(),
                    (Some((_, 0)), _) => "a caret".to_string(),
                    (Some((_, length)), None) =>
                        format!("a selection of {length} without its text"),
                    (Some(_), Some(text)) =>
                        format!("a selection of {} characters", text.chars().count()),
                },
                started.elapsed().as_millis()
            ),
            Err(failure) => log::info!(
                "Input method: no selection read ({failure:?}) after {} ms",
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
mod tests {
    use super::*;
    use crate::input_method::app_caches::testing::{has_app_cache, write_app_cache};
    use crate::input_method::platform::install::testing::FakeHost;
    use crate::input_method::platform::paths::testing::fake_bundle;
    use crate::input_method::platform::paths::{self, find_bundled};
    use crate::input_method::platform::sources::testing::FakeSources;
    use std::fs;
    use std::time::SystemTime;

    const APP: &str = "com.yaccob.danywhere";
    const OURS: &str = "com.yaccob.danywhere.inputmethod.DanyWhere";
    const GERMAN: &str = "com.apple.keylayout.German";
    const FRENCH: &str = "com.apple.keylayout.French";
    const NAME: &str = "DanyWhere Input.app";

    /// The link, played by the test: logs what it was asked.
    struct FakeLink {
        state: Mutex<LinkState>,
    }

    struct LinkState {
        connected: bool,
        active: Option<String>,
        /// A text field gets the input method this long into `wait_active`.
        active_after: Option<Duration>,
        /// Another application's text field, which reports once a waiter
        /// has seen the one that reported first (`wait_active_other_than`):
        /// the order of the round, without a race against the clock.
        reports_next: Option<String>,
        /// The sum of the waits the input method asked this link for, so a
        /// test checks how long it meant to wait, not how long the machine
        /// took.
        asked: Duration,
        answer: Result<InsertAnswer, LinkError>,
        /// What `read_selection` answers.
        selection: Result<SelectionAnswer, LinkError>,
        /// As the real input method: an insert while no text field has it
        /// answers `no_client` (else `answer` comes regardless).
        no_client_without_field: bool,
        quit_disconnects: bool,
        log: Vec<String>,
    }

    impl FakeLink {
        fn new(connected: bool) -> Self {
            FakeLink {
                state: Mutex::new(LinkState {
                    connected,
                    active: connected.then(|| "com.apple.TextEdit".to_string()),
                    active_after: None,
                    reports_next: None,
                    asked: Duration::ZERO,
                    no_client_without_field: false,
                    answer: Ok(InsertAnswer::Inserted {
                        client: Some("com.apple.TextEdit".into()),
                    }),
                    selection: Ok(SelectionAnswer::Selected {
                        client: Some("com.apple.TextEdit".into()),
                        range: Some((4, 5)),
                        text: Some("Hallo".into()),
                    }),
                    quit_disconnects: true,
                    log: Vec::new(),
                }),
            }
        }

        fn log(&self) -> Vec<String> {
            self.state.lock().unwrap().log.clone()
        }

        fn asked(&self) -> Duration {
            self.state.lock().unwrap().asked
        }

        fn answer_with(&self, answer: Result<InsertAnswer, LinkError>) {
            self.state.lock().unwrap().answer = answer;
        }
    }

    fn shown(source: &Option<String>) -> String {
        source.clone().unwrap_or_else(|| "null".into())
    }

    impl ImLink for FakeLink {
        fn connected(&self) -> bool {
            self.state.lock().unwrap().connected
        }

        fn wait_connected(&self, timeout: Duration) -> bool {
            if self.connected() {
                return true;
            }
            self.state.lock().unwrap().asked += timeout;
            std::thread::sleep(timeout);
            false
        }

        fn wait_disconnected(&self, timeout: Duration) -> bool {
            if !self.connected() {
                return true;
            }
            std::thread::sleep(timeout);
            false
        }

        fn active_client(&self) -> Option<String> {
            self.state.lock().unwrap().active.clone()
        }

        fn wait_active(&self, timeout: Duration) -> bool {
            let after = {
                let mut state = self.state.lock().unwrap();
                state.log.push("wait for a text field".into());
                if state.active.is_some() {
                    return true;
                }
                state.active_after
            };
            match after {
                Some(after) if after <= timeout => {
                    std::thread::sleep(after);
                    self.state.lock().unwrap().active = Some("com.apple.Notes".into());
                    true
                }
                _ => {
                    self.state.lock().unwrap().asked += timeout;
                    std::thread::sleep(timeout);
                    false
                }
            }
        }

        fn wait_active_other_than(&self, own: &str, timeout: Duration) -> bool {
            let started = Instant::now();
            {
                let mut state = self.state.lock().unwrap();
                state.log.push("wait for a text field".into());
                state.asked += timeout;
            }
            loop {
                {
                    let mut state = self.state.lock().unwrap();
                    if state.active.is_none()
                        && state
                            .active_after
                            .is_some_and(|after| started.elapsed() >= after)
                    {
                        state.active = Some("com.apple.Notes".into());
                    }
                    if state.active.as_deref().is_some_and(|client| client != own) {
                        return true;
                    }
                    if let Some(next) = state.reports_next.take() {
                        state.active = Some(next);
                        continue;
                    }
                }
                if started.elapsed() >= timeout {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        fn set_layout(&self, source: Option<String>) {
            let mut state = self.state.lock().unwrap();
            state.log.push(format!("layout {}", shown(&source)));
        }

        fn set_restore(&self, source: Option<String>) {
            let mut state = self.state.lock().unwrap();
            state.log.push(format!("restore {}", shown(&source)));
        }

        fn insert(
            &self,
            text: &str,
            after_selection: bool,
            timeout: Duration,
        ) -> Result<InsertAnswer, LinkError> {
            let answer = {
                let mut state = self.state.lock().unwrap();
                state.log.push(if after_selection {
                    format!("insert after the selection {text}")
                } else {
                    format!("insert {text}")
                });
                if !state.connected {
                    return Err(LinkError::NotConnected);
                }
                if state.no_client_without_field && state.active.is_none() {
                    return Ok(InsertAnswer::NoClient);
                }
                state.answer.clone()
            };
            if answer == Err(LinkError::Timeout) {
                self.state.lock().unwrap().asked += timeout;
                std::thread::sleep(timeout);
            }
            answer
        }

        fn read_selection(&self, timeout: Duration) -> Result<SelectionAnswer, LinkError> {
            let answer = {
                let mut state = self.state.lock().unwrap();
                state.log.push("selection".into());
                if !state.connected {
                    return Err(LinkError::NotConnected);
                }
                if state.no_client_without_field && state.active.is_none() {
                    return Ok(SelectionAnswer::NoClient);
                }
                state.selection.clone()
            };
            if answer == Err(LinkError::Timeout) {
                std::thread::sleep(timeout);
            }
            answer
        }

        fn quit(&self) -> bool {
            let mut state = self.state.lock().unwrap();
            if !state.connected {
                return false;
            }
            state.log.push("quit".into());
            if state.quit_disconnects {
                state.connected = false;
            }
            true
        }
    }

    fn short() -> Timeouts {
        Timeouts {
            link: Duration::from_millis(200),
            reselect_after: Duration::from_millis(50),
            client: Duration::from_millis(150),
            reconnect_after: Duration::from_millis(50),
            answer: Duration::from_millis(300),
            total: Duration::from_millis(400),
            min_answer: Duration::from_millis(100),
            quit: Duration::from_millis(100),
        }
    }

    struct Setup {
        _dir: tempfile::TempDir,
        bundled: BundledInputMethod,
        installed: PathBuf,
        sources: Arc<FakeSources>,
        link: Arc<FakeLink>,
        host: Arc<FakeHost>,
        im: Arc<AppInputMethod>,
    }

    /// An app with a bundled input method; `installed` puts a copy (the
    /// same) in place, `added` adds its source, `connected` links it up.
    fn setup(installed: bool, added: bool, connected: bool) -> Setup {
        let dir = tempfile::tempdir().unwrap();
        let helpers = dir.path().join("DanyWhere.app/Contents/Helpers");
        fake_bundle(&helpers, NAME, OURS, Some(APP), "0.3.3", b"v1");
        let bundled = find_bundled(&helpers, APP).expect("bundled");
        let home = dir.path().join("home");
        let installed_path = paths::installed_path(&home, NAME);
        if installed {
            fake_bundle(
                &paths::input_methods_dir(&home),
                NAME,
                OURS,
                Some(APP),
                "0.3.3",
                b"v1",
            );
        }
        let added_ids: Vec<&str> = if added {
            vec![OURS, GERMAN, FRENCH]
        } else {
            vec![GERMAN, FRENCH]
        };
        let sources = Arc::new(FakeSources::new(&added_ids, GERMAN));
        let link = Arc::new(FakeLink::new(connected));
        let host = Arc::new(FakeHost::default());
        let im = Arc::new(AppInputMethod::new(
            Some(bundled.clone()),
            installed_path.clone(),
            sources.clone(),
            link.clone(),
            host.clone(),
            short(),
        ));
        Setup {
            _dir: dir,
            bundled,
            installed: installed_path,
            sources,
            link,
            host,
            im,
        }
    }

    fn ready() -> Setup {
        setup(true, true, true)
    }

    // --- added and status ---

    #[test]
    fn added_needs_the_bundle_the_copy_and_the_source() {
        assert!(ready().im.added());
        assert!(!setup(true, false, true).im.added(), "source not added");
        assert!(!setup(false, true, true).im.added(), "no copy installed");

        let s = ready();
        let without_bundle = AppInputMethod::new(
            None,
            s.installed.clone(),
            s.sources.clone(),
            s.link.clone(),
            s.host.clone(),
            short(),
        );
        assert!(!without_bundle.added(), "this build has no input method");
    }

    #[test]
    fn status_reports_each_part() {
        assert_eq!(
            ready().im.status(),
            InputMethodStatus {
                available: true,
                installed: true,
                added: true,
                connected: true
            }
        );
        assert_eq!(
            setup(true, false, false).im.status(),
            InputMethodStatus {
                available: true,
                installed: true,
                added: false,
                connected: false
            }
        );
        assert_eq!(
            setup(false, false, false).im.status(),
            InputMethodStatus {
                available: true,
                installed: false,
                added: false,
                connected: false
            }
        );
        let s = ready();
        let without_bundle = AppInputMethod::new(
            None,
            PathBuf::new(),
            s.sources.clone(),
            Arc::new(FakeLink::new(false)),
            s.host.clone(),
            short(),
        );
        assert_eq!(without_bundle.status(), InputMethodStatus::default());
    }

    // --- not added: rule 1 doesn't apply ---

    #[test]
    fn without_the_source_nothing_is_selected() {
        let s = setup(true, false, true);
        s.im.begin();
        assert_eq!(s.im.insert("Hallo", false), Err(InsertFailure::NotAdded));
        s.im.end();
        assert!(s.sources.selected().is_empty());
        assert!(
            !s.link.log().iter().any(|line| line.starts_with("insert")),
            "{:?}",
            s.link.log()
        );
    }

    // --- begin, insert, end ---

    #[test]
    fn begin_selects_ours_and_end_goes_back() {
        let s = ready();
        s.im.begin();
        assert_eq!(s.sources.current(), OURS);
        assert_eq!(
            s.link.log(),
            vec![format!("layout {GERMAN}"), format!("restore {GERMAN}")]
        );

        s.im.end();

        assert_eq!(s.sources.selected(), vec![OURS, GERMAN]);
        assert_eq!(s.sources.current(), GERMAN);
        assert_eq!(
            s.link.log()[2..],
            ["restore null".to_string(), "layout null".to_string()]
        );
    }

    #[test]
    fn the_layout_sent_is_the_one_in_use() {
        let s = ready();
        // An input method of another language is current; its layout is
        // the one typing used.
        s.sources
            .state
            .lock()
            .unwrap()
            .added
            .push("com.apple.inputmethod.Kotoeri".into());
        s.sources.user_selects("com.apple.inputmethod.Kotoeri");
        s.im.begin();
        assert_eq!(
            s.link.log(),
            vec![
                format!("layout {GERMAN}"),
                "restore com.apple.inputmethod.Kotoeri".to_string()
            ]
        );
        s.im.end();
        assert_eq!(s.sources.current(), "com.apple.inputmethod.Kotoeri");
    }

    #[test]
    fn begin_with_ours_already_current_remembers_nothing() {
        let s = ready();
        s.sources.user_selects(OURS);
        s.im.begin();
        s.im.end();
        assert!(
            s.sources.selected().is_empty(),
            "{:?}",
            s.sources.selected()
        );
        assert_eq!(s.sources.current(), OURS, "the user's choice stays");
    }

    #[test]
    fn a_source_the_user_chose_meanwhile_stays() {
        let s = ready();
        s.im.begin();
        s.sources.user_selects(FRENCH);
        s.im.end();
        assert_eq!(s.sources.selected(), vec![OURS]);
        assert_eq!(s.sources.current(), FRENCH);
    }

    #[test]
    fn insert_after_begin_goes_straight_through() {
        let s = ready();
        s.im.begin();
        assert_eq!(
            s.im.insert("Hallo Welt", false),
            Ok(Inserted {
                client: Some("com.apple.TextEdit".into())
            })
        );
        assert_eq!(s.sources.selected(), vec![OURS], "selected once");
        assert!(s.link.log().contains(&"insert Hallo Welt".to_string()));
        s.im.end();
        assert_eq!(s.sources.current(), GERMAN);
    }

    // --- a text field that doesn't report by itself (2026-11-24) ---

    /// Ready, but no text field has the input method, and an insert then
    /// answers `no_client`, as the real one does.
    fn without_a_text_field() -> Setup {
        let s = ready();
        {
            let mut state = s.link.state.lock().unwrap();
            state.active = None;
            state.no_client_without_field = true;
        }
        s
    }

    #[test]
    fn a_field_that_reports_only_after_the_activation_went_round_gets_the_text() {
        // The second dictation into the same field: macOS didn't connect
        // the field to the selected source, an activation of its app does.
        let s = without_a_text_field();
        let link = s.link.clone();
        s.sources.when_reconnected(move || {
            link.state.lock().unwrap().active = Some("com.apple.Safari".into());
        });
        s.im.begin();
        assert!(s.im.insert("Zweites Diktat", false).is_ok());
        assert_eq!(s.sources.reconnects(), 1);
        s.im.end();
    }

    #[test]
    fn danywhere_s_own_field_after_the_activation_went_round_gets_nothing() {
        // The app in front gives no field (its input source cache lacks the
        // source); while DanyWhere holds the activation for the round, its
        // own open window reports a focused field. The text must not go
        // there (2026-11-29, DanyWhere NoAX: four dictations landed in its
        // own window instead of TextEdit).
        let s = without_a_text_field();
        s.link.state.lock().unwrap().no_client_without_field = false;
        let link = s.link.clone();
        s.sources.when_reconnected(move || {
            link.state.lock().unwrap().active = Some(APP.into());
        });
        s.im.begin();
        assert_eq!(
            s.im.insert("Diktat für TextEdit", false),
            Err(InsertFailure::NoClient)
        );
        assert!(
            !s.link.log().iter().any(|line| line.starts_with("insert")),
            "nothing was sent: {:?}",
            s.link.log()
        );
        s.im.end();
    }

    #[test]
    fn the_field_in_front_that_reports_after_danywhere_s_own_window_gets_the_text() {
        // The round as it goes on macOS: while DanyWhere holds the
        // activation its own window reports first, the app in front reports
        // its field when the activation is back, about 130 ms later. Giving
        // up at the first report lost every such dictation (2026-12-01,
        // DanyWhere NoAX: 11 of 11 rounds once its window had been open).
        let s = without_a_text_field();
        let link = s.link.clone();
        s.sources.when_reconnected(move || {
            let mut state = link.state.lock().unwrap();
            state.active = Some(APP.into());
            state.reports_next = Some("com.apple.TextEdit".into());
        });
        s.im.begin();
        assert!(
            s.im.insert("Diktat für TextEdit", false).is_ok(),
            "log: {:?}",
            s.link.log()
        );
        assert_eq!(s.sources.reconnects(), 1);
        s.im.end();
    }

    #[test]
    fn danywhere_in_front_with_its_own_field_gets_the_text() {
        // Dictating into DanyWhere's own window on purpose: its field had
        // the input method before any round.
        let s = ready();
        s.link.state.lock().unwrap().active = Some(APP.into());
        s.im.begin();
        assert!(s.im.insert("Ein Prompt", false).is_ok());
        assert_eq!(s.sources.reconnects(), 0);
        s.im.end();
    }

    // --- the selection, without Accessibility ---

    #[test]
    fn the_selection_comes_from_the_field_that_has_the_input_method() {
        let s = ready();
        s.im.begin();
        assert_eq!(
            s.im.selection(),
            Ok(FieldSelection {
                client: Some("com.apple.TextEdit".into()),
                range: Some((4, 5)),
                text: Some("Hallo".into()),
            })
        );
        assert!(s.link.log().contains(&"selection".to_string()));
        s.im.end();
    }

    #[test]
    fn a_selection_read_waits_once_more_for_an_input_method_still_starting() {
        // The first dictation after DanyWhere started: macOS launched the
        // input method at the selection, and it linked up only after about
        // 2 s (NoAX, 2026-12-01), past one insertion's wait. The read is
        // off the start's path, so it waits once more.
        let s = setup(true, true, false);
        let link = s.link.clone();
        let ours_selected = Arc::new(Mutex::new(0usize));
        let counted = ours_selected.clone();
        s.sources.when_selected(move |id| {
            if id != OURS {
                return;
            }
            let mut count = counted.lock().unwrap();
            *count += 1;
            if *count == 3 {
                let mut state = link.state.lock().unwrap();
                state.connected = true;
                state.active = Some("com.apple.TextEdit".into());
            }
        });
        s.im.begin();
        assert!(s.im.selection().is_ok(), "{:?}", s.link.log());
        s.im.end();
    }

    #[test]
    fn without_the_source_no_selection_is_asked_for() {
        let s = setup(true, false, true);
        s.im.begin();
        assert_eq!(s.im.selection(), Err(InsertFailure::NotAdded));
        s.im.end();
        assert!(s.sources.selected().is_empty());
        assert!(!s.link.log().contains(&"selection".to_string()));
    }

    #[test]
    fn a_selection_read_takes_the_activation_round_like_an_insert() {
        let s = without_a_text_field();
        let link = s.link.clone();
        s.sources.when_reconnected(move || {
            link.state.lock().unwrap().active = Some("com.apple.Safari".into());
        });
        s.im.begin();
        assert!(s.im.selection().is_ok());
        assert_eq!(s.sources.reconnects(), 1);
        s.im.end();
    }

    #[test]
    fn a_selection_read_without_any_field_says_no_client() {
        let s = without_a_text_field();
        s.im.begin();
        assert_eq!(s.im.selection(), Err(InsertFailure::NoClient));
        s.im.end();
    }

    #[test]
    fn an_insert_after_the_selection_tells_the_input_method() {
        let s = ready();
        s.im.begin();
        assert!(s.im.insert("Antwort", true).is_ok());
        s.im.end();
        assert!(
            s.link
                .log()
                .contains(&"insert after the selection Antwort".to_string()),
            "{:?}",
            s.link.log()
        );
    }

    #[test]
    fn a_field_that_has_the_input_method_needs_no_round() {
        let s = ready();
        s.im.begin();
        assert!(s.im.insert("Erstes Diktat", false).is_ok());
        assert_eq!(s.sources.reconnects(), 0);
        s.im.end();
    }

    #[test]
    fn a_field_that_reports_soon_after_the_selection_needs_no_round() {
        let s = without_a_text_field();
        s.link.state.lock().unwrap().active_after = Some(Duration::from_millis(10));
        s.im.begin();
        assert!(s.im.insert("Erstes Diktat", false).is_ok());
        assert_eq!(s.sources.reconnects(), 0);
        s.im.end();
    }

    #[test]
    fn without_any_field_even_after_the_round_the_text_goes_as_without_it() {
        // The Finder, the desktop: the activation goes round once, then the
        // text waits as before.
        let s = without_a_text_field();
        s.im.begin();
        assert_eq!(s.im.insert("x", false), Err(InsertFailure::NoClient));
        assert_eq!(s.sources.reconnects(), 1);
        s.im.end();
    }

    // --- an input method that doesn't start (after its copy was replaced,
    // 2026-11-24) ---

    #[test]
    fn an_input_method_that_doesnt_start_at_the_first_selection_starts_at_the_next() {
        // macOS didn't start the replaced input method when its source was
        // selected; the next selection of it did.
        let s = setup(true, true, false);
        let link = s.link.clone();
        let ours_selected = Arc::new(Mutex::new(0usize));
        let counted = ours_selected.clone();
        s.sources.when_selected(move |id| {
            if id != OURS {
                return;
            }
            let mut count = counted.lock().unwrap();
            *count += 1;
            if *count == 2 {
                let mut state = link.state.lock().unwrap();
                state.connected = true;
                state.active = Some("com.apple.TextEdit".into());
            }
        });
        s.im.begin();
        assert!(s.im.insert("Nach dem Update", false).is_ok());
        assert_eq!(s.sources.selected(), vec![OURS, GERMAN, OURS]);
        s.im.end();
        assert_eq!(s.sources.current(), GERMAN);
    }

    #[test]
    fn an_input_method_that_never_starts_is_selected_once_more_then_given_up() {
        let s = setup(true, true, false);
        s.im.begin();
        assert_eq!(s.im.insert("x", false), Err(InsertFailure::NotConnected));
        assert_eq!(s.sources.selected(), vec![OURS, GERMAN, OURS]);
        s.im.end();
        assert_eq!(s.sources.current(), GERMAN);
    }

    #[test]
    fn insert_selects_ours_where_begin_could_not_and_end_goes_back() {
        let s = ready();
        s.sources.state.lock().unwrap().select_fails = true;
        s.im.begin();
        assert!(s.sources.selected().is_empty());
        s.sources.state.lock().unwrap().select_fails = false;
        assert!(s.im.insert("Paste Last", false).is_ok());
        assert_eq!(s.sources.selected(), vec![OURS]);
        assert_eq!(
            s.link.log()[..2],
            [format!("layout {GERMAN}"), format!("restore {GERMAN}")]
        );
        s.im.end();
        assert_eq!(s.sources.selected(), vec![OURS, GERMAN]);
    }

    #[test]
    fn insert_after_the_user_switched_returns_to_their_choice() {
        let s = ready();
        s.im.begin();
        s.sources.user_selects(FRENCH);
        assert!(s.im.insert("x", false).is_ok());
        s.im.end();
        assert_eq!(s.sources.selected(), vec![OURS, OURS, FRENCH]);
        assert_eq!(s.sources.current(), FRENCH);
    }

    #[test]
    fn an_end_without_its_begin_changes_nothing() {
        let s = ready();
        s.im.end();
        assert!(s.sources.selected().is_empty());
        assert!(s.link.log().is_empty(), "{:?}", s.link.log());
        s.im.begin();
        s.im.end();
        s.im.end();
        assert_eq!(
            s.sources.selected(),
            vec![OURS, GERMAN],
            "forgotten after the first end"
        );
        assert_eq!(
            s.link.log(),
            vec![
                format!("layout {GERMAN}"),
                format!("restore {GERMAN}"),
                "restore null".to_string(),
                "layout null".to_string()
            ]
        );
    }

    // --- holds: one per operation, the last one goes back ---

    #[test]
    fn overlapping_holds_go_back_only_when_the_last_ends() {
        let s = ready();
        // A dictation's recording, then the next one's while the first
        // one's text is still being inserted.
        s.im.begin();
        s.im.begin();
        assert_eq!(s.sources.selected(), vec![OURS], "selected once");
        s.im.end();
        assert_eq!(s.sources.current(), OURS, "the second recording keeps it");
        assert!(
            !s.link.log().contains(&"restore null".to_string()),
            "{:?}",
            s.link.log()
        );
        s.im.end();
        assert_eq!(s.sources.selected(), vec![OURS, GERMAN]);
        assert_eq!(s.sources.current(), GERMAN);
        assert_eq!(
            s.link.log()[2..],
            ["restore null".to_string(), "layout null".to_string()]
        );
    }

    #[test]
    fn three_overlapping_operations_go_back_once_at_the_end() {
        let s = ready();
        s.im.begin(); // dictation A
        s.im.begin(); // dictation B records while A's text goes in
        assert!(s.im.insert("A", false).is_ok());
        s.im.end(); // A is in
        s.im.begin(); // "Paste Last" during B's recording
        assert!(s.im.insert("Paste Last", false).is_ok());
        s.im.end();
        assert_eq!(s.sources.current(), OURS, "B still records");
        assert!(s.im.insert("B", false).is_ok());
        s.im.end(); // B is in
        assert_eq!(s.sources.current(), GERMAN);
        assert_eq!(
            s.sources.selected(),
            vec![OURS, GERMAN],
            "selected once, back once"
        );
    }

    #[test]
    fn inserting_changes_no_hold() {
        let s = ready();
        s.im.begin();
        assert!(s.im.insert("x", false).is_ok());
        assert!(s.im.insert("y", false).is_ok());
        s.im.end();
        assert_eq!(s.sources.current(), GERMAN, "one end for one begin");
    }

    // --- the current source can't be read (the main thread didn't answer) ---

    fn current_unknown(s: &Setup, unknown: bool) {
        s.sources.state.lock().unwrap().current_unknown = unknown;
    }

    #[test]
    fn begin_selects_nothing_while_the_current_source_is_unknown() {
        let s = ready();
        current_unknown(&s, true);
        s.im.begin();
        assert!(
            s.sources.selected().is_empty(),
            "{:?}",
            s.sources.selected()
        );
        assert!(s.link.log().is_empty(), "{:?}", s.link.log());
        s.im.end();
        assert!(s.sources.selected().is_empty());
        assert_eq!(s.sources.current(), GERMAN);
    }

    #[test]
    fn insert_falls_back_while_the_current_source_is_unknown() {
        let s = ready();
        current_unknown(&s, true);
        s.im.begin();
        assert_eq!(s.im.insert("x", false), Err(InsertFailure::NotSelected));
        assert!(
            s.sources.selected().is_empty(),
            "{:?}",
            s.sources.selected()
        );
        assert!(
            !s.link.log().iter().any(|l| l.starts_with("insert")),
            "{:?}",
            s.link.log()
        );
        s.im.end();
        assert_eq!(s.sources.current(), GERMAN);
    }

    #[test]
    fn a_hold_that_began_unknown_remembers_once_the_source_is_known() {
        let s = ready();
        current_unknown(&s, true);
        s.im.begin();
        current_unknown(&s, false);
        assert!(s.im.insert("x", false).is_ok());
        s.im.end();
        assert_eq!(s.sources.selected(), vec![OURS, GERMAN]);
    }

    #[test]
    fn the_last_end_goes_back_when_the_current_source_cant_be_read() {
        // Better back to the source from before than DanyWhere's left
        // selected.
        let s = ready();
        s.im.begin();
        current_unknown(&s, true);
        s.im.end();
        assert_eq!(s.sources.selected(), vec![OURS, GERMAN]);
    }

    #[test]
    fn a_source_that_cant_be_selected() {
        let s = ready();
        s.sources.state.lock().unwrap().select_fails = true;
        assert_eq!(s.im.insert("x", false), Err(InsertFailure::NotSelected));
        assert!(!s.link.log().iter().any(|l| l.starts_with("insert")));
    }

    #[test]
    fn no_link_in_time_is_not_connected() {
        let s = setup(true, true, false);
        let started = Instant::now();
        assert_eq!(s.im.insert("x", false), Err(InsertFailure::NotConnected));
        let took = started.elapsed();
        assert!(took >= short().link, "{took:?}");
        // Not how long the machine took: how long it meant to wait.
        let asked = s.link.asked();
        assert!(asked <= short().link, "asked to wait {asked:?}");
    }

    #[test]
    fn it_waits_for_a_text_field_before_sending() {
        let s = ready();
        {
            let mut state = s.link.state.lock().unwrap();
            state.active = None;
            state.active_after = Some(Duration::from_millis(50));
        }
        s.link.answer_with(Ok(InsertAnswer::Inserted {
            client: Some("com.apple.Notes".into()),
        }));
        assert_eq!(
            s.im.insert("x", false),
            Ok(Inserted {
                client: Some("com.apple.Notes".into())
            })
        );
        let log = s.link.log();
        let waited = log.iter().position(|l| l == "wait for a text field");
        let sent = log.iter().position(|l| l == "insert x");
        assert!(waited.is_some() && waited < sent, "{log:?}");
    }

    #[test]
    fn without_a_text_field_it_still_asks_the_input_method() {
        let s = ready();
        s.link.state.lock().unwrap().active = None;
        s.link.answer_with(Ok(InsertAnswer::NoClient));
        assert_eq!(s.im.insert("x", false), Err(InsertFailure::NoClient));
        assert!(s.link.log().contains(&"insert x".to_string()));
    }

    #[test]
    fn failures_of_the_input_method_are_failures() {
        let s = ready();
        s.link.answer_with(Ok(InsertAnswer::Error("error".into())));
        assert!(matches!(
            s.im.insert("x", false),
            Err(InsertFailure::Failed(_))
        ));
    }

    #[test]
    fn a_sent_insertion_without_an_answer_may_have_arrived() {
        let s = ready();
        s.link.answer_with(Err(LinkError::Disconnected));
        assert_eq!(s.im.insert("x", false), Err(InsertFailure::Unanswered));
        s.link.answer_with(Err(LinkError::Timeout));
        assert_eq!(s.im.insert("x", false), Err(InsertFailure::Unanswered));
    }

    #[test]
    fn an_insertion_takes_at_most_the_total_time() {
        let s = ready();
        {
            let mut state = s.link.state.lock().unwrap();
            state.active = None;
            state.answer = Err(LinkError::Timeout);
        }
        let started = Instant::now();
        assert!(s.im.insert("x", false).is_err());
        let took = started.elapsed();
        assert!(
            took >= short().total - Duration::from_millis(20),
            "{took:?}"
        );
        // Every wait is cut to what is left of `total`; the answer's least
        // time, `min_answer`, fits into it here.
        let asked = s.link.asked();
        assert!(asked <= short().total, "asked to wait {asked:?}");
    }

    // --- installing ---

    #[test]
    fn set_up_installs_registers_and_opens_settings() {
        let s = setup(false, false, false);
        s.im.set_up().expect("set up");
        assert!(s.installed.join("Contents/Info.plist").is_file());
        assert!(s.im.is_installed());
        assert_eq!(s.sources.registered(), vec![s.installed.clone()]);
        assert_eq!(s.host.settings_opened(), 1);
        assert!(s.host.terminated().is_empty(), "nothing to end");
    }

    #[test]
    fn set_up_forgets_system_settings_cache_before_opening_them() {
        // Else System Settings, already opened once, doesn't list the source
        // under "+" (found in the first real run, 2026-11-24).
        for (copied, same) in [(false, false), (true, true)] {
            let s = setup(copied, false, same);
            s.im.set_up().expect("set up");
            // A running System Settings keeps its list in memory: it quits
            // first, then the cache goes, then it opens anew.
            assert_eq!(
                s.host.settings_steps(),
                vec!["quit", "forget cache", "open"],
                "copied {copied}"
            );
        }
    }

    #[test]
    fn set_up_with_the_same_copy_only_registers_and_opens_settings() {
        let s = setup(true, false, true);
        s.im.set_up().expect("set up");
        assert_eq!(s.sources.registered(), vec![s.installed.clone()]);
        assert_eq!(s.host.settings_opened(), 1);
        assert!(!s.link.log().contains(&"quit".to_string()));
    }

    #[test]
    fn set_up_replaces_an_outdated_copy_after_asking_it_to_quit() {
        let s = setup(true, false, true);
        fs::write(s.installed.join("Contents/MacOS/DanyWhereInput"), b"old").unwrap();
        s.im.set_up().expect("set up");
        assert!(s.link.log().contains(&"quit".to_string()));
        assert!(s.host.terminated().is_empty(), "it quit by itself");
        assert_eq!(
            fs::read(s.installed.join("Contents/MacOS/DanyWhereInput")).unwrap(),
            b"v1"
        );
    }

    #[test]
    fn an_unlinked_old_copy_is_ended_by_its_bundle_id() {
        let s = setup(true, false, false);
        fs::write(s.installed.join("Contents/MacOS/DanyWhereInput"), b"old").unwrap();
        s.im.set_up().expect("set up");
        assert_eq!(s.host.terminated(), vec![OURS.to_string()]);
    }

    #[test]
    fn one_that_doesnt_quit_in_time_is_ended() {
        let s = setup(true, false, true);
        s.link.state.lock().unwrap().quit_disconnects = false;
        fs::write(s.installed.join("Contents/MacOS/DanyWhereInput"), b"old").unwrap();
        s.im.set_up().expect("set up");
        assert!(s.link.log().contains(&"quit".to_string()));
        assert_eq!(s.host.terminated(), vec![OURS.to_string()]);
    }

    #[test]
    fn set_up_without_a_bundled_input_method_fails() {
        let s = ready();
        let without_bundle = AppInputMethod::new(
            None,
            PathBuf::new(),
            s.sources.clone(),
            s.link.clone(),
            s.host.clone(),
            short(),
        );
        assert!(without_bundle.set_up().is_err());
        assert_eq!(s.host.settings_opened(), 0);
    }

    // --- startup ---

    #[test]
    fn at_start_an_outdated_copy_is_updated() {
        let s = setup(true, true, false);
        fs::write(s.installed.join("Contents/Info.plist"), b"old").unwrap();
        assert_eq!(s.im.update_installed_copy(), Ok(true));
        assert!(!crate::input_method::platform::install::differs(
            &s.bundled.path,
            &s.installed,
            &s.bundled.executable
        ));
        assert_eq!(s.sources.registered(), vec![s.installed.clone()]);
        assert_eq!(s.host.settings_opened(), 0, "no settings at start");
    }

    #[test]
    fn at_start_the_same_copy_stays() {
        let s = ready();
        assert_eq!(s.im.update_installed_copy(), Ok(false));
        assert!(s.sources.registered().is_empty());
    }

    #[test]
    fn at_start_nothing_is_installed_where_no_copy_is() {
        let s = setup(false, false, false);
        assert_eq!(s.im.update_installed_copy(), Ok(false));
        assert!(!s.installed.exists());
        assert!(s.sources.registered().is_empty());
    }

    #[test]
    fn a_selection_left_over_after_a_crash_is_undone() {
        let s = ready();
        s.sources.user_selects(OURS);
        s.sources
            .state
            .lock()
            .unwrap()
            .added
            .push("com.apple.keylayout.ABC".into());
        assert!(s.im.leave_leftover_selection());
        assert_eq!(s.sources.current(), "com.apple.keylayout.ABC");

        let s = ready();
        assert!(!s.im.leave_leftover_selection());
        assert!(s.sources.selected().is_empty());
    }

    /// Starts `s`'s input method as the app does at startup and waits for
    /// the work after installing it. Whether `install` had been called when
    /// it returned, and whether the copy was still outdated then.
    fn install_then_prepare(s: &Setup) -> Option<bool> {
        let seen: Arc<Mutex<Option<bool>>> = Arc::default();
        let prepared = {
            let seen = Arc::clone(&seen);
            let (bundled, installed) = (s.bundled.clone(), s.installed.clone());
            Arc::clone(&s.im).install_then_prepare(move |input_method| {
                assert!(input_method.status().available);
                *seen.lock().unwrap() = Some(crate::input_method::platform::install::differs(
                    &bundled.path,
                    &installed,
                    &bundled.executable,
                ));
            })
        };
        let installed_at_once = *seen.lock().unwrap();
        prepared.expect("a thread").join().expect("it finished");
        installed_at_once
    }

    #[test]
    fn at_start_it_is_installed_at_once_and_the_copy_updated_afterwards() {
        // An outdated copy whose input method doesn't quit in time: the
        // update waits for it, but the settings may ask right away.
        let s = setup(true, true, true);
        s.link.state.lock().unwrap().quit_disconnects = false;
        fs::write(s.installed.join("Contents/MacOS/DanyWhereInput"), b"old").unwrap();
        let installed_at_once = install_then_prepare(&s);
        assert_eq!(
            installed_at_once,
            Some(true),
            "installed before it returned, with the copy not yet updated"
        );
        assert!(!crate::input_method::platform::install::differs(
            &s.bundled.path,
            &s.installed,
            &s.bundled.executable
        ));
        assert_eq!(s.host.terminated(), vec![OURS.to_string()]);
    }

    #[test]
    fn at_start_a_leftover_selection_is_undone_after_installing() {
        let s = ready();
        s.sources.user_selects(OURS);
        s.sources
            .state
            .lock()
            .unwrap()
            .added
            .push("com.apple.keylayout.ABC".into());
        let installed_at_once = install_then_prepare(&s);
        assert!(installed_at_once.is_some());
        assert_eq!(s.sources.current(), "com.apple.keylayout.ABC");
    }

    // --- the applications' input source caches (2026-11-29) ---

    const TEXTEDIT: &str = "com.apple.TextEdit";
    const OUTLOOK: &str = "com.microsoft.Outlook";
    const SAFARI: &str = "com.apple.Safari";

    /// `s`'s host with a cache folder of its own, in which TextEdit's and
    /// Outlook's caches lack DanyWhere's source and Safari's lists it.
    fn with_caches(s: &Setup) -> tempfile::TempDir {
        let caches = tempfile::tempdir().unwrap();
        write_app_cache(caches.path(), TEXTEDIT, &[GERMAN]);
        write_app_cache(caches.path(), OUTLOOK, &[GERMAN, FRENCH]);
        write_app_cache(caches.path(), SAFARI, &[GERMAN, OURS]);
        s.host.set_cache_dir(Some(caches.path().to_path_buf()));
        caches
    }

    fn hours(n: u64) -> Duration {
        Duration::from_secs(n * 3600)
    }

    #[test]
    fn at_start_the_caches_that_lack_the_source_are_removed() {
        let s = ready();
        let caches = with_caches(&s);
        install_then_prepare(&s);
        assert!(!has_app_cache(caches.path(), TEXTEDIT));
        assert!(!has_app_cache(caches.path(), OUTLOOK));
        assert!(has_app_cache(caches.path(), SAFARI), "it knows the source");
    }

    #[test]
    fn no_cache_is_removed_while_the_source_isnt_added() {
        let s = setup(true, false, true);
        let caches = with_caches(&s);
        install_then_prepare(&s);
        s.im.begin();
        s.im.end();
        assert!(has_app_cache(caches.path(), TEXTEDIT));
        assert!(!s.im.restart_needed(TEXTEDIT));
        assert!(has_app_cache(caches.path(), TEXTEDIT));
    }

    #[test]
    fn the_first_begin_after_the_source_was_added_removes_the_caches_once() {
        // The user adds the source while DanyWhere runs.
        let s = setup(true, false, true);
        let caches = with_caches(&s);
        install_then_prepare(&s);
        assert!(has_app_cache(caches.path(), TEXTEDIT));
        s.sources.state.lock().unwrap().added.push(OURS.into());

        s.im.begin();
        s.im.end();
        assert!(!has_app_cache(caches.path(), TEXTEDIT));
        assert!(!has_app_cache(caches.path(), OUTLOOK));
        assert!(has_app_cache(caches.path(), SAFARI));

        // Once per run: a cache written since stays for the next start.
        write_app_cache(caches.path(), OUTLOOK, &[GERMAN]);
        s.im.begin();
        s.im.end();
        assert!(has_app_cache(caches.path(), OUTLOOK));
    }

    #[test]
    fn an_app_launched_before_its_cache_was_removed_needs_a_restart() {
        let s = ready();
        let _caches = with_caches(&s);
        s.host.launch(TEXTEDIT, SystemTime::now() - hours(2));
        install_then_prepare(&s);
        assert!(s.im.restart_needed(TEXTEDIT));
        // Asked again before the restart: still.
        assert!(s.im.restart_needed(TEXTEDIT));
    }

    #[test]
    fn an_app_launched_after_its_cache_was_removed_needs_no_restart() {
        let s = ready();
        let caches = with_caches(&s);
        s.host.launch(TEXTEDIT, SystemTime::now() - hours(2));
        install_then_prepare(&s);
        // The user restarted it: it built a new cache, with the source.
        s.host.launch(TEXTEDIT, SystemTime::now() + hours(1));
        write_app_cache(caches.path(), TEXTEDIT, &[GERMAN, OURS]);
        assert!(!s.im.restart_needed(TEXTEDIT));
        // Restarted, but without a cache yet: no restart either.
        s.host.launch(OUTLOOK, SystemTime::now() + hours(1));
        assert!(!s.im.restart_needed(OUTLOOK));
    }

    #[test]
    fn an_app_whose_cache_lacks_the_source_now_needs_a_restart_and_loses_the_cache() {
        // A cache written after the start's removal, by an app launched
        // before the source was added and its cache built then.
        let s = ready();
        let caches = with_caches(&s);
        assert!(s.im.restart_needed(OUTLOOK));
        assert!(!has_app_cache(caches.path(), OUTLOOK));
        assert!(
            has_app_cache(caches.path(), TEXTEDIT),
            "only the app asked about"
        );
        // Until it restarts, it still needs one.
        s.host.launch(OUTLOOK, SystemTime::now() - hours(1));
        assert!(s.im.restart_needed(OUTLOOK));
    }

    #[test]
    fn an_app_whose_cache_knows_the_source_or_was_never_removed_needs_no_restart() {
        let s = ready();
        let caches = with_caches(&s);
        s.host.launch(SAFARI, SystemTime::now() - hours(2));
        s.host
            .launch("com.apple.Terminal", SystemTime::now() - hours(2));
        assert!(!s.im.restart_needed(SAFARI));
        assert!(has_app_cache(caches.path(), SAFARI));
        // No cache, and DanyWhere removed none of it: not the reason.
        assert!(!s.im.restart_needed("com.apple.Terminal"));
    }

    #[test]
    fn without_a_launch_date_or_a_cache_folder_no_restart_is_asked_for() {
        let s = ready();
        let caches = with_caches(&s);
        install_then_prepare(&s);
        // TextEdit's cache went at the start, but its launch is unknown.
        assert!(!s.im.restart_needed(TEXTEDIT));

        let s = ready();
        assert!(!s.im.restart_needed(TEXTEDIT), "no cache folder");
        assert!(has_app_cache(caches.path(), SAFARI));
    }

    #[test]
    fn a_selection_a_running_dictation_holds_is_no_leftover() {
        // The app installs its input method before this runs, so a
        // dictation may already hold the source, even one the user had
        // selected by hand.
        for chosen_by_hand in [false, true] {
            let s = ready();
            s.sources
                .state
                .lock()
                .unwrap()
                .added
                .push("com.apple.keylayout.ABC".into());
            if chosen_by_hand {
                s.sources.user_selects(OURS);
            }
            s.im.begin();
            assert!(!s.im.leave_leftover_selection(), "by hand {chosen_by_hand}");
            assert_eq!(s.sources.current(), OURS, "by hand {chosen_by_hand}");
        }
    }
}
