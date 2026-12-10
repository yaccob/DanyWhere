//! DanyWhere: the local model's background work (user, 2026-12-01,
//! question 6 of `qa/2026-12-01_0914_sharplight-einbinden.md`): its
//! preparation (`super::prepare`) when due, and an earlier warm-up (W2).
//!
//! The warm-up at a recording's start (W1, `model_warmup::start`) stays. W2
//! warms the local model up as well:
//! - at the app's start, [`Timing::start_delay`] later so the start doesn't
//!   suffer, and after a preparation that was due;
//! - when the profile that applies now becomes one that post-processes with
//!   the local model (by hand or by the application in front,
//!   `shortcut::profile_sync`), once it has stayed [`Timing::settle`].
//!
//! Not for a profile whose post-processing mode is "never". A prompt the
//! running server has read recently isn't warmed up again: the port asks
//! `server::LocalServer::warmed_recently`, which knows the prompt the
//! server's one slot holds ([`Warmed`]) and its unloading after 30 minutes
//! ([`still_loaded`]).
//!
//! A preparation runs after the start delay and after a local model's
//! download, for the local models some profile uses
//! ([`models_in_use`]), and before the first warm-up of a model the profile
//! chose later; one at a time, never while a recording runs
//! ([`Port::busy`]) and never next to a server (`LocalServer::prepare`: a
//! server that runs another model loads the new one itself).
//!
//! [`Background`] runs the worker: it takes [`Event`]s from the app and acts
//! through a [`Port`]; the app's is `super::AppPort`. Its state lives in the
//! worker task, not in a global.

use super::catalog::{self, LocalModel};
use super::{PrepareEnd, PROVIDER_ID};
use crate::model_warmup::Warmup;
use danywhere_core::settings::AppSettings;
use futures_util::future::BoxFuture;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// The local model's warm-up for the profile that applies now
/// (`settings_now`, `app_profiles::settings_now`): when it post-processes
/// with the local model, or may (not "never").
pub fn local_warmup(settings_now: &AppSettings) -> Option<Warmup> {
    // As a dictation that post-processes would warm it up: not "never".
    let warmup = crate::model_warmup::warmup_for(settings_now, true)?;
    (warmup.provider.id == PROVIDER_ID).then_some(warmup)
}

/// The local models that the defaults, the values in use or any profile
/// post-process with (not "never"), each once.
pub fn models_in_use(settings: &AppSettings) -> Vec<String> {
    models_in_use_among(settings, catalog::models())
}

/// [`models_in_use`] among `models`: a blank id, none or one none of them
/// has stands for the suggested one ([`catalog::chosen`]).
pub fn models_in_use_among(settings: &AppSettings, models: &[LocalModel]) -> Vec<String> {
    let defaults = danywhere_core::profiles::default_values(settings);
    let mut layers = vec![
        settings.clone(),
        danywhere_core::app_profiles::with_values(settings, Some(&defaults)),
    ];
    for profile in &settings.profiles {
        layers.push(danywhere_core::app_profiles::with_values(
            settings,
            Some(&profile.values),
        ));
    }
    let mut in_use: Vec<String> = Vec::new();
    for model in layers
        .iter()
        .filter_map(|layer| local_model_of(layer, models))
    {
        if !in_use.contains(&model) {
            in_use.push(model);
        }
    }
    in_use
}

/// The local model among `models` that `settings` post-process with, if
/// they do and may: the one their stored id stands for.
fn local_model_of(settings: &AppSettings, models: &[LocalModel]) -> Option<String> {
    if !settings.post_process_mode.allows() || settings.post_process_provider_id != PROVIDER_ID {
        return None;
    }
    let stored = settings.post_process_models.get(PROVIDER_ID);
    Some(
        catalog::chosen(models, stored.map(String::as_str))
            .id
            .to_string(),
    )
}

/// What tells two warm-ups' fixed prompts apart: the model, the start of
/// the system prompt and the schema. Within one run of the app.
pub fn prompt_key(warmup: &Warmup) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    warmup.model.hash(&mut hasher);
    warmup.system.hash(&mut hasher);
    warmup
        .json_schema
        .as_ref()
        .map(|schema| schema.to_string())
        .hash(&mut hasher);
    hasher.finish()
}

/// The fixed prompts a running server has read, the latest last: as many
/// as it has slots (`server::SHARPLIGHT_SLOTS`), each holding one.
#[derive(Debug, Clone, Default)]
pub struct Warmed {
    prompts: VecDeque<u64>,
}

impl Warmed {
    /// The server has read `key`'s prompt now.
    pub fn note(&mut self, key: u64) {
        self.prompts.retain(|held| *held != key);
        self.prompts.push_back(key);
        while self.prompts.len() > super::server::SHARPLIGHT_SLOTS as usize {
            self.prompts.pop_front();
        }
    }

    /// Whether the server holds `key`'s prompt.
    pub fn holds(&self, key: u64) -> bool {
        self.prompts.contains(&key)
    }
}

/// Some leeway before the server's unloading: it counts from a request's
/// end, DanyWhere from its start.
const UNLOAD_MARGIN: Duration = Duration::from_secs(120);

/// Whether a server last asked for at `last_used` still holds its model and
/// prompts at `now`: it unloads them `server::IDLE_UNLOAD` after a request.
pub fn still_loaded(last_used: Instant, now: Instant) -> bool {
    now.saturating_duration_since(last_used) + UNLOAD_MARGIN < super::server::IDLE_UNLOAD
}

/// From when [`still_loaded`] says no for a server last asked for at
/// `last_used`.
pub fn unloaded_at(last_used: Instant) -> Instant {
    last_used + (super::server::IDLE_UNLOAD - UNLOAD_MARGIN)
}

/// What the app tells the worker.
pub enum Event {
    /// The app has started; `models` are the local models in use
    /// ([`models_in_use`]).
    Started { models: Vec<String> },
    /// The local model's download has completed; `models` as at the start.
    Downloaded { models: Vec<String> },
    /// The profile that applies now is this one, or may have changed: its
    /// local warm-up ([`local_warmup`]), `None` when it has none.
    ProfileNow(Option<Warmup>),
}

/// What the worker acts through.
pub trait Port: Send + Sync + 'static {
    /// Whether a recording runs now: no preparation starts then.
    fn busy(&self) -> bool;
    /// Prepares `model` when its preparation is due.
    fn prepare(&self, model: String) -> BoxFuture<'static, PrepareEnd>;
    /// Warms the local model up with `warmup`, unless the server has read
    /// its prompt recently.
    fn warm_up(&self, warmup: Warmup) -> BoxFuture<'static, ()>;
    /// Whether the model `warmup` names is downloaded: without it a warm-up
    /// only fails.
    fn has_model(&self, warmup: &Warmup) -> bool;
}

/// The worker's waits.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// From the app's start to its first preparation or warm-up.
    pub start_delay: Duration,
    /// How long a profile must stay before it is warmed up.
    pub settle: Duration,
    /// How long a preparation waits when a recording runs.
    pub busy_retry: Duration,
}

impl Timing {
    /// The app's.
    pub const APP: Timing = Timing {
        start_delay: Duration::from_secs(15),
        settle: Duration::from_secs(5),
        busy_retry: Duration::from_secs(30),
    };
}

enum Message {
    Event(Event),
    /// A preparation the worker started has ended.
    Prepared(String, PrepareEnd),
}

/// The running worker, as the app keeps it (Tauri state).
pub struct Background {
    messages: mpsc::UnboundedSender<Message>,
}

impl Background {
    /// Starts the worker on the app's runtime.
    pub fn start(port: Arc<dyn Port>, timing: Timing) -> Self {
        let (messages, received) = mpsc::unbounded_channel();
        danywhere_core::runtime::spawn(run(received, messages.clone(), port, timing));
        Self { messages }
    }

    /// Tells the worker `event`.
    pub fn tell(&self, event: Event) {
        let _ = self.messages.send(Message::Event(event));
    }
}

/// The worker: takes each message, then does what is due, and waits for
/// the next message or the next moment something becomes due.
async fn run(
    mut received: mpsc::UnboundedReceiver<Message>,
    own: mpsc::UnboundedSender<Message>,
    port: Arc<dyn Port>,
    timing: Timing,
) {
    let mut work = Work::default();
    loop {
        let message = match work.next_wake(timing) {
            Some(at) => {
                let at = tokio::time::Instant::from_std(at);
                match tokio::time::timeout_at(at, received.recv()).await {
                    Ok(message) => message,
                    Err(_) => {
                        work.act(Instant::now(), &port, &own, timing);
                        continue;
                    }
                }
            }
            None => received.recv().await,
        };
        let Some(message) = message else {
            return;
        };
        work.take(message, Instant::now(), timing);
        work.act(Instant::now(), &port, &own, timing);
    }
}

/// What the worker knows and has to do.
#[derive(Default)]
struct Work {
    /// The app's start: nothing happens before then.
    start_at: Option<Instant>,
    /// The local models to prepare, in order.
    to_prepare: Vec<String>,
    /// Every local model a preparation was asked for in this run.
    asked: Vec<String>,
    /// A preparation runs.
    preparing: bool,
    /// A recording ran: no preparation before then.
    not_before: Option<Instant>,
    /// The local warm-up of the profile that applies now, with its key.
    profile: Option<(Warmup, u64)>,
    /// Since when that profile applies.
    profile_since: Option<Instant>,
    /// The key the profile was warmed up for since it applies.
    warmed: Option<u64>,
    /// The profile's model wasn't downloaded when its warm-up was due: it
    /// waits for a download or another profile.
    model_missing: bool,
}

impl Work {
    fn take(&mut self, message: Message, now: Instant, timing: Timing) {
        match message {
            Message::Event(Event::Started { models }) => {
                self.start_at = Some(now + timing.start_delay);
                self.queue(models);
            }
            Message::Event(Event::Downloaded { models }) => {
                self.model_missing = false;
                self.queue(models);
            }
            Message::Event(Event::ProfileNow(warmup)) => {
                let keyed = warmup.map(|warmup| {
                    let key = prompt_key(&warmup);
                    (warmup, key)
                });
                let key = keyed.as_ref().map(|(_, key)| *key);
                if key != self.profile.as_ref().map(|(_, key)| *key) {
                    self.profile = keyed;
                    self.profile_since = Some(now);
                    self.warmed = None;
                    self.model_missing = false;
                }
            }
            Message::Prepared(model, end) => {
                self.preparing = false;
                log::info!("The local model {model}'s preparation: {end:?}");
            }
        }
    }

    fn queue(&mut self, models: Vec<String>) {
        for model in models {
            if !self.asked.contains(&model) {
                self.asked.push(model.clone());
            }
            if !self.to_prepare.contains(&model) {
                self.to_prepare.push(model);
            }
        }
    }

    /// Queues the preparation of the profile's model once its warm-up is
    /// due, when none was asked for in this run: a model chosen after the
    /// start that no profile used when it was downloaded. Prepared first,
    /// as the models in use at the start are; it costs a look at its marker
    /// when it is prepared already.
    fn queue_profile_model(&mut self, now: Instant, port: &Arc<dyn Port>, timing: Timing) {
        let (Some((warmup, key)), Some(since)) = (&self.profile, self.profile_since) else {
            return;
        };
        if self.warmed == Some(*key)
            || self.model_missing
            || now < since + timing.settle
            || self.asked.contains(&warmup.model)
            || !port.has_model(warmup)
        {
            return;
        }
        let model = warmup.model.clone();
        self.queue(vec![model]);
    }

    /// Starts what is due at `now`: first a preparation, then the warm-up.
    fn act(
        &mut self,
        now: Instant,
        port: &Arc<dyn Port>,
        own: &mpsc::UnboundedSender<Message>,
        timing: Timing,
    ) {
        if let Some(at) = self.start_at {
            if now < at {
                return;
            }
            self.start_at = None;
        }
        if self.preparing {
            return;
        }
        self.queue_profile_model(now, port, timing);
        if !self.to_prepare.is_empty() {
            if self.not_before.is_some_and(|at| now < at) {
                return;
            }
            if port.busy() {
                self.not_before = Some(now + timing.busy_retry);
                return;
            }
            self.not_before = None;
            let model = self.to_prepare.remove(0);
            self.preparing = true;
            let prepare = port.prepare(model.clone());
            let own = own.clone();
            tokio::spawn(async move {
                let end = prepare.await;
                let _ = own.send(Message::Prepared(model, end));
            });
            return;
        }
        if let (Some((warmup, key)), Some(since)) = (&self.profile, self.profile_since) {
            if self.warmed != Some(*key) && !self.model_missing && now >= since + timing.settle {
                if !port.has_model(warmup) {
                    self.model_missing = true;
                    return;
                }
                self.warmed = Some(*key);
                tokio::spawn(port.warm_up(warmup.clone()));
            }
        }
    }

    /// When something may become due without a message.
    fn next_wake(&self, timing: Timing) -> Option<Instant> {
        if let Some(at) = self.start_at {
            return Some(at);
        }
        if self.preparing {
            return None;
        }
        if !self.to_prepare.is_empty() {
            return Some(self.not_before.unwrap_or_else(Instant::now));
        }
        match (&self.profile, self.profile_since) {
            (Some((_, key)), Some(since)) if self.warmed != Some(*key) && !self.model_missing => {
                Some(since + timing.settle)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::settings::{
        get_default_settings, PostProcessApiFormat, PostProcessMode, PostProcessProvider,
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    /// `settings` post-processing with the local model in `mode`.
    fn with_local(settings: AppSettings, mode: PostProcessMode) -> AppSettings {
        with_local_model(settings, mode, catalog::testing::gemma_4_12b().id)
    }

    /// `settings` post-processing with the local model `model` in `mode`.
    fn with_local_model(
        mut settings: AppSettings,
        mode: PostProcessMode,
        model: &str,
    ) -> AppSettings {
        if settings.post_process_provider(PROVIDER_ID).is_none() {
            settings.post_process_providers.push(PostProcessProvider {
                id: PROVIDER_ID.to_string(),
                label: "On this computer".to_string(),
                base_url: super::super::BASE_URL.to_string(),
                allow_base_url_edit: false,
                models_endpoint: None,
                supports_structured_output: true,
                api_format: PostProcessApiFormat::OpenAi,
            });
        }
        settings.post_process_mode = mode;
        settings.post_process_provider_id = PROVIDER_ID.to_string();
        settings
            .post_process_models
            .insert(PROVIDER_ID.to_string(), model.to_string());
        settings
    }

    #[test]
    fn a_profile_with_the_local_model_gets_its_warm_up() {
        let settings = with_local(get_default_settings(), PostProcessMode::WithInstructionKey);
        let warmup = local_warmup(&settings).expect("a warm-up");
        assert_eq!(warmup.provider.id, PROVIDER_ID);
        assert_eq!(warmup.model, "gemma-4-12b");
        assert!(
            warmup.system.is_some(),
            "with the fixed start of its prompt"
        );
        assert!(warmup.json_schema.is_some(), "and the schema");
    }

    #[test]
    fn a_profile_that_never_post_processes_is_not_warmed_up() {
        let settings = with_local(get_default_settings(), PostProcessMode::Never);
        assert!(local_warmup(&settings).is_none());
    }

    #[test]
    fn only_the_local_model_is_warmed_up_early() {
        // Another model on this computer (Ollama) keeps W1 only.
        let mut settings = get_default_settings();
        settings.post_process_mode = PostProcessMode::Always;
        settings.post_process_provider_id = "custom".to_string();
        settings
            .post_process_provider_mut("custom")
            .expect("the custom provider")
            .base_url = "http://localhost:11434/v1".to_string();
        settings
            .post_process_models
            .insert("custom".to_string(), "gemma4:12b".to_string());
        assert!(crate::model_warmup::warmup_for(&settings, true).is_some());
        assert!(local_warmup(&settings).is_none());
    }

    #[test]
    fn the_models_in_use_come_from_the_defaults_and_every_profile() {
        let plain = get_default_settings();
        assert!(models_in_use(&plain).is_empty(), "nothing local");

        // Only a profile that isn't in use post-processes locally.
        let mut settings = plain.clone();
        let local = with_local(plain.clone(), PostProcessMode::Always);
        let profile = danywhere_core::profiles::profile_for_test(
            &settings,
            "profile_1795300000001",
            "Arbeit",
            |values| *values = danywhere_core::profiles::ProfileValues::from_settings(&local),
        );
        settings.profiles.push(profile);
        assert_eq!(models_in_use(&settings), vec!["gemma-4-12b".to_string()]);

        // The values in use, and the model only once.
        let in_use = with_local(settings.clone(), PostProcessMode::WithInstructionKey);
        assert_eq!(models_in_use(&in_use), vec!["gemma-4-12b".to_string()]);

        // "Never" everywhere: none.
        let never = with_local(plain, PostProcessMode::Never);
        assert!(models_in_use(&never).is_empty());
    }

    fn warmup(system: &str) -> Warmup {
        let settings = with_local(get_default_settings(), PostProcessMode::Always);
        let mut warmup = local_warmup(&settings).unwrap_or_else(|| Warmup {
            provider: settings
                .post_process_provider(PROVIDER_ID)
                .cloned()
                .expect("the local provider"),
            model: "gemma-4-12b".to_string(),
            api_key: String::new(),
            system: None,
            json_schema: None,
        });
        warmup.system = Some(system.to_string());
        warmup
    }

    #[test]
    fn the_same_fixed_prompt_has_the_same_key() {
        assert_eq!(prompt_key(&warmup("A")), prompt_key(&warmup("A")));
        assert_ne!(prompt_key(&warmup("A")), prompt_key(&warmup("B")));
        let mut other_model = warmup("A");
        other_model.model = "another".to_string();
        assert_ne!(prompt_key(&warmup("A")), prompt_key(&other_model));
        let mut no_schema = warmup("A");
        no_schema.json_schema = None;
        let mut schema = warmup("A");
        schema.json_schema = Some(serde_json::json!({"type": "object"}));
        assert_ne!(prompt_key(&no_schema), prompt_key(&schema));
        let mut other_key = warmup("A");
        other_key.api_key = "another key".to_string();
        assert_eq!(
            prompt_key(&warmup("A")),
            prompt_key(&other_key),
            "the key of a start is no part of the prompt"
        );
    }

    /// Since Sharplight 0.6.0-alpha.1579 each slot keeps the context it read
    /// itself, and the app's helper has one: two prompts in turn got no more
    /// than 5 to 6 tokens from the cache (sidecar note
    /// `2026-12-09_0148_versuch-sharplight-alpha-1579`, "Zusatzfälle").
    #[test]
    fn one_slot_holds_only_the_latest_prompt() {
        let mut warmed = Warmed::default();
        assert!(!warmed.holds(1));
        warmed.note(1);
        assert!(warmed.holds(1));
        warmed.note(2);
        assert!(!warmed.holds(1), "the other prompt replaced it");
        assert!(warmed.holds(2));
        warmed.note(2);
        assert!(warmed.holds(2), "read again, still held");
    }

    #[test]
    fn the_server_holds_its_prompts_until_it_unloads() {
        let used = Instant::now();
        assert!(still_loaded(used, used));
        assert!(still_loaded(used, used + Duration::from_secs(25 * 60)));
        assert!(
            !still_loaded(used, used + Duration::from_secs(29 * 60)),
            "too close to the 30 minutes"
        );
        assert!(!still_loaded(used, used + Duration::from_secs(31 * 60)));
    }

    /// A port that writes what it is asked into `calls`.
    struct FakePort {
        busy: AtomicBool,
        prepare_time: Duration,
        calls: Arc<Mutex<Vec<String>>>,
        /// Whether the model is downloaded.
        present: AtomicBool,
    }

    impl Port for FakePort {
        fn busy(&self) -> bool {
            self.busy.load(Ordering::SeqCst)
        }
        fn prepare(&self, model: String) -> BoxFuture<'static, PrepareEnd> {
            let calls = self.calls.clone();
            let time = self.prepare_time;
            Box::pin(async move {
                calls.lock().unwrap().push(format!("prepare {model}"));
                tokio::time::sleep(time).await;
                calls.lock().unwrap().push(format!("prepared {model}"));
                PrepareEnd::Prepared
            })
        }
        fn warm_up(&self, warmup: Warmup) -> BoxFuture<'static, ()> {
            let calls = self.calls.clone();
            Box::pin(async move {
                calls
                    .lock()
                    .unwrap()
                    .push(format!("warm {}", warmup.system.unwrap_or_default()));
            })
        }
        fn has_model(&self, _warmup: &Warmup) -> bool {
            self.present.load(Ordering::SeqCst)
        }
    }

    const TIMING: Timing = Timing {
        start_delay: Duration::from_millis(300),
        settle: Duration::from_millis(150),
        busy_retry: Duration::from_millis(100),
    };

    fn worker(busy: bool, prepare_time: Duration) -> (Background, Arc<FakePort>) {
        let port = Arc::new(FakePort {
            busy: AtomicBool::new(busy),
            prepare_time,
            calls: Arc::new(Mutex::new(Vec::new())),
            present: AtomicBool::new(true),
        });
        (Background::start(port.clone(), TIMING), port)
    }

    fn calls(port: &FakePort) -> Vec<String> {
        port.calls.lock().unwrap().clone()
    }

    async fn after(millis: u64) {
        tokio::time::sleep(Duration::from_millis(millis)).await;
    }

    const MODEL: &str = "gemma-4-12b";

    #[tokio::test]
    async fn at_the_start_a_due_preparation_comes_first_then_the_warm_up() {
        let (background, port) = worker(false, Duration::from_millis(200));
        background.tell(Event::Started {
            models: vec![MODEL.to_string()],
        });
        background.tell(Event::ProfileNow(Some(warmup("A"))));
        after(150).await;
        assert!(
            calls(&port).is_empty(),
            "the start waits: {:?}",
            calls(&port)
        );
        after(900).await;
        assert_eq!(
            calls(&port),
            vec!["prepare gemma-4-12b", "prepared gemma-4-12b", "warm A"]
        );
    }

    #[tokio::test]
    async fn a_profile_is_warmed_up_once_it_has_stayed() {
        let (background, port) = worker(false, Duration::ZERO);
        background.tell(Event::ProfileNow(Some(warmup("A"))));
        after(50).await;
        background.tell(Event::ProfileNow(None));
        after(400).await;
        assert!(calls(&port).is_empty(), "A didn't stay: {:?}", calls(&port));

        // Its model was never asked to be prepared (no start in this test):
        // it is, once, before the first warm-up.
        background.tell(Event::ProfileNow(Some(warmup("B"))));
        after(400).await;
        assert_eq!(
            calls(&port),
            vec!["prepare gemma-4-12b", "prepared gemma-4-12b", "warm B"]
        );

        // The same profile again (another app with it in front): nothing.
        background.tell(Event::ProfileNow(Some(warmup("B"))));
        after(100).await;
        background.tell(Event::ProfileNow(Some(warmup("B"))));
        after(400).await;
        assert_eq!(calls(&port)[2..], ["warm B"]);

        // Another, and back: the port asks the server whether it holds B.
        background.tell(Event::ProfileNow(Some(warmup("A"))));
        after(400).await;
        background.tell(Event::ProfileNow(Some(warmup("B"))));
        after(400).await;
        assert_eq!(calls(&port)[2..], ["warm B", "warm A", "warm B"]);
    }

    #[tokio::test]
    async fn no_preparation_starts_while_a_recording_runs() {
        let (background, port) = worker(true, Duration::ZERO);
        background.tell(Event::Downloaded {
            models: vec![MODEL.to_string()],
        });
        after(350).await;
        assert!(calls(&port).is_empty(), "{:?}", calls(&port));
        port.busy.store(false, Ordering::SeqCst);
        after(400).await;
        assert_eq!(
            calls(&port),
            vec!["prepare gemma-4-12b", "prepared gemma-4-12b"]
        );
    }

    #[tokio::test]
    async fn no_warm_up_while_a_preparation_runs() {
        let (background, port) = worker(false, Duration::from_millis(500));
        background.tell(Event::Downloaded {
            models: vec![MODEL.to_string()],
        });
        background.tell(Event::ProfileNow(Some(warmup("A"))));
        after(300).await;
        assert_eq!(
            calls(&port),
            vec!["prepare gemma-4-12b"],
            "settled, but preparing"
        );
        after(600).await;
        assert_eq!(
            calls(&port),
            vec!["prepare gemma-4-12b", "prepared gemma-4-12b", "warm A"]
        );
    }

    // Found in the Dev check of 2026-12-02 (sidecar report
    // dev-pruefung-0.5.md): without the model file every start tried a
    // warm-up, logged a warning and took the profile for warmed, so after
    // the download it got none until the profile changed.
    #[tokio::test]
    async fn a_profile_whose_model_is_missing_is_warmed_up_after_its_download() {
        let (background, port) = worker(false, Duration::ZERO);
        port.present.store(false, Ordering::SeqCst);
        background.tell(Event::ProfileNow(Some(warmup("A"))));
        after(400).await;
        assert!(
            calls(&port).is_empty(),
            "no model, no warm-up: {:?}",
            calls(&port)
        );

        port.present.store(true, Ordering::SeqCst);
        background.tell(Event::Downloaded {
            models: vec![MODEL.to_string()],
        });
        after(400).await;
        assert_eq!(
            calls(&port),
            vec!["prepare gemma-4-12b", "prepared gemma-4-12b", "warm A"]
        );
    }

    #[tokio::test]
    async fn a_download_that_no_profile_uses_prepares_nothing() {
        let (background, port) = worker(false, Duration::ZERO);
        background.tell(Event::Downloaded { models: Vec::new() });
        background.tell(Event::ProfileNow(None));
        after(400).await;
        assert!(calls(&port).is_empty(), "{:?}", calls(&port));
    }

    // Several models (user, 2026-12-04): every local model some profile uses
    // is prepared, each once.
    #[test]
    fn the_models_in_use_are_every_model_a_profile_uses() {
        use catalog::testing::TWO;
        let plain = get_default_settings();
        let mut settings = with_local_model(plain.clone(), PostProcessMode::Always, "test-a");
        for (id, name, model) in [
            ("profile_1795300000001", "Arbeit", "test-b"),
            ("profile_1795300000002", "Privat", "test-a"),
            ("profile_1795300000003", "Alt", "llama-9"),
        ] {
            let local = with_local_model(plain.clone(), PostProcessMode::Always, model);
            let profile =
                danywhere_core::profiles::profile_for_test(&settings, id, name, |values| {
                    *values = danywhere_core::profiles::ProfileValues::from_settings(&local)
                });
            settings.profiles.push(profile);
        }
        assert_eq!(
            models_in_use_among(&settings, TWO),
            vec!["test-a".to_string(), "test-b".to_string()],
            "each once, an unknown one as the suggested"
        );
    }

    // Review of feat/more-local-models, finding 1: an id the catalog lacks, a
    // blank one or none stands for the suggested model, as a request runs
    // it, so the background work prepares that one.
    #[test]
    fn an_unknown_blank_or_missing_model_in_use_is_the_suggested_one() {
        use catalog::testing::TWO;
        let plain = get_default_settings();
        for stored in ["llama-9", "", "  "] {
            let settings = with_local_model(plain.clone(), PostProcessMode::Always, stored);
            assert_eq!(
                models_in_use_among(&settings, TWO),
                vec!["test-a".to_string()],
                "{stored:?}"
            );
        }
        let mut nothing = with_local_model(plain, PostProcessMode::Always, "test-b");
        nothing.post_process_models.remove(PROVIDER_ID);
        assert_eq!(
            models_in_use_among(&nothing, TWO),
            vec!["test-a".to_string()],
            "nothing stored"
        );
    }

    fn warmup_of(model: &str, system: &str) -> Warmup {
        let mut warmup = warmup(system);
        warmup.model = model.to_string();
        warmup
    }

    // The profile's model changes after the start to one no preparation was
    // asked for (downloaded while no profile used it): it is prepared, when
    // due, before its warm-up, as the models in use at the start are.
    #[tokio::test]
    async fn a_model_chosen_after_the_start_is_prepared_before_its_warm_up() {
        let (background, port) = worker(false, Duration::from_millis(50));
        background.tell(Event::Started {
            models: vec!["test-a".to_string()],
        });
        background.tell(Event::ProfileNow(Some(warmup_of("test-a", "A"))));
        after(700).await;
        assert_eq!(
            calls(&port),
            vec!["prepare test-a", "prepared test-a", "warm A"]
        );

        background.tell(Event::ProfileNow(Some(warmup_of("test-b", "B"))));
        after(500).await;
        assert_eq!(
            calls(&port)[3..],
            ["prepare test-b", "prepared test-b", "warm B"]
        );

        // Back to A, and to B again: each was prepared in this run.
        background.tell(Event::ProfileNow(Some(warmup_of("test-a", "A"))));
        after(300).await;
        background.tell(Event::ProfileNow(Some(warmup_of("test-b", "B"))));
        after(300).await;
        assert_eq!(calls(&port)[6..], ["warm A", "warm B"]);
    }
}
