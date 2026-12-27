//! DanyWhere: the way of somebody new, from the sign-in to the first
//! dictation, played as a whole against a service built for the test
//! ([`service`]), with the app's own code for every step: the sign-in
//! (`server_signin`) started, its page asked as the browser would and the
//! code taken on the loopback port, the session held, the link
//! (`sharplight_client`) reading the models and the map, the core's rule
//! choosing the model for the person's languages and the server's model to
//! post-process with, a dictation from the fake microphone through the
//! transcription manager and the dictation's flow (`dictation_tests`'
//! fakes, with real History and real post-processing), its text inserted
//! and its entry in History.
//!
//! The ways that go wrong most often are in [`way`] too: the person isn't
//! let in yet and is let in later without doing anything, the token runs
//! out in the middle of a dictation, its renewal is refused, and the
//! browser is closed and the sign-in started again.
//!
//! What the app's commands answered on the way is in `the_way.json`, which
//! the window's test of the onboarding reads as well
//! (`src/components/onboarding/firstDictation.test.tsx`), so the two can't
//! drift apart.
//!
//! No network beyond this computer, no browser, microphone or clipboard,
//! and no clock of the machine's: the sign-in reads the test's.

mod service;
mod way;

use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use danywhere_audio::recorder::fake_microphone;
use danywhere_core::app_paths::{AppPaths, SystemDirs};
use danywhere_core::decode_policy::VadPolicy;
use danywhere_core::dictation_flow::ports::Recording;
use danywhere_core::dictation_flow::{finish_dictation, stopped, Dictation};
use danywhere_core::dictation_snapshot::{build, DictationSnapshot, SnapshotInputs};
use danywhere_core::end_keys::{EndChoice, POST_PROCESS_ID};
use danywhere_core::recognition::RunEngine;
use danywhere_core::server_choice::ChosenServer;
use danywhere_core::server_dictation::ServerNeeded;
use danywhere_core::settings::testing::MemoryFile;
use danywhere_core::settings::AppSettings;
use danywhere_core::sharplight_server::ServerKind;
use danywhere_core::speech_server::ServerLink;
use danywhere_core::transcription_result::Transcription;
use danywhere_transcription::model::ModelManager;
use danywhere_transcription::sharplight_client::{Rhythm, SharplightClient};
use danywhere_transcription::transcription::{TranscriptionHost, TranscriptionManager};
use handy_recorder::testing::FakeMic;
use serde_json::Value;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use crate::dictation_tests::fakes::{Event, FakePorts, Script, Speech};
use crate::post_process_signin::sign_ins::CallbackPage;
use crate::server_signin::commands::{
    ServerSignInFinished, ServerSignInHost, ServerSignInState, ServerSignIns,
};
use crate::server_signin::session::tests::MemoryStore;
use service::Service;

/// How long a step may take before the test says which one hung. A step
/// that works takes milliseconds; nothing waits for this.
const STEP: Duration = Duration::from_secs(10);

/// The binding a dictation is started with: the factory's first start
/// shortcut, as registered.
const BINDING: &str = "start_key:start";

/// The link's rhythm, a hundred times the app's: the retries after the
/// server didn't let the person in come every 50 ms and more, not every
/// five seconds. A dictation's start asks the server as the app's does, only
/// where the last ask is older than 30 s, which in these tests it never is:
/// at a hundred times, 300 ms, a slow machine would have the start ask and a
/// fast one not.
fn rhythm() -> Rhythm {
    Rhythm {
        fresh_for_use: Rhythm::APP.fresh_for_use,
        ..Rhythm::APP.faster(100)
    }
}

/// Waits until `done`, [`STEP`] at most; whether it came.
fn wait_until(mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + STEP;
    while Instant::now() < end {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    done()
}

/// The sign-in's host as the app's (`server_signin::app::TauriHost`), with
/// the test in the browser's and the window's place: an address to open is
/// kept for the test to follow, the end of a sign-in goes to the test, and
/// a changed credential sets the link's target as
/// `apply_server_settings` does.
struct Host {
    opened: Mutex<Vec<String>>,
    finished: UnboundedSender<ServerSignInFinished>,
    app: Arc<OnceLock<std::sync::Weak<Inner>>>,
}

impl ServerSignInHost for Host {
    fn open_url(&self, url: &str) -> Result<(), String> {
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(url.to_string());
        Ok(())
    }

    fn signed_in(&self, server: &str) {
        // As the app's host: the switch to the server's model is due
        // (`server_model_choice::signed_in`).
        if let Some(app) = self.app.get().and_then(std::sync::Weak::upgrade) {
            // No speech model has files here.
            app.change(|settings| {
                danywhere_core::server_model_choice::signed_in(settings, server, &[])
            });
        }
    }

    fn finished(&self, event: ServerSignInFinished) {
        let _ = self.finished.send(event);
    }

    fn bring_to_front(&self) {}

    fn credentials_changed(&self) {
        if let Some(app) = self.app.get().and_then(std::sync::Weak::upgrade) {
            app.target_the_link();
        }
    }
}

/// The app, as far as the way goes, put together as `lib.rs` does without
/// a window.
pub struct App {
    inner: Arc<Inner>,
    finished: Mutex<UnboundedReceiver<ServerSignInFinished>>,
    host: Arc<Host>,
}

pub struct Inner {
    service: Service,
    sign_ins: ServerSignIns,
    store: Arc<MemoryStore>,
    link: SharplightClient,
    /// The settings file, read and changed as the app does
    /// (`settings::load`, `settings::update`), which the transcription
    /// manager reads too.
    settings: Arc<MemoryFile>,
    data: tempfile::TempDir,
    manager: OnceLock<Arc<TranscriptionManager>>,
    told_let_in: Arc<Mutex<u32>>,
    /// How far (seconds) the computer's clock is ahead of the service's.
    clock_off: Arc<std::sync::atomic::AtomicI64>,
    /// How long (seconds) the computer slept: time the monotonic clock
    /// didn't count, as on macOS and Linux.
    slept: Arc<std::sync::atomic::AtomicI64>,
}

impl Inner {
    /// The settings as `get_settings` reads them.
    fn settings(&self) -> AppSettings {
        danywhere_core::settings::load(self.settings.as_ref())
    }

    /// `update_settings`: one change of the settings file.
    fn change(&self, change: impl FnOnce(&mut AppSettings)) {
        danywhere_core::settings::update(self.settings.as_ref(), |settings| {
            change(settings);
            Ok(())
        })
        .expect("the settings change");
    }

    /// The link asks with what holds now (`apply_server_settings`).
    fn target_the_link(&self) {
        let settings = self.settings();
        self.link.set_target(crate::app_managers::sharplight_target(
            &settings,
            Some(&self.sign_ins),
        ));
    }
}

impl App {
    /// A new installation after the onboarding's choice "On DanyWhere's
    /// server", in the person's languages, with `service` as the server.
    pub fn new(service: &Service) -> App {
        Self::with_keys(
            service,
            danywhere_core::end_keys::with_builtin_ends(fake_microphone::settings()),
        )
    }

    /// [`App::new`] with a new installation's own end and hold shortcuts:
    /// one combination, tapped twice it post-processes, held it inserts at
    /// once (`end_keys::factory_end_keys_on`).
    pub fn with_factory_keys(service: &Service) -> App {
        Self::with_keys(service, fake_microphone::settings())
    }

    /// [`App::new`] on a computer whose clock is `off` seconds ahead of the
    /// service's (behind where negative).
    pub fn with_clock_off(service: &Service, off: i64) -> App {
        Self::with_keys_and_clock(
            service,
            danywhere_core::end_keys::with_builtin_ends(fake_microphone::settings()),
            off,
        )
    }

    fn with_keys(service: &Service, settings: AppSettings) -> App {
        Self::with_keys_and_clock(service, settings, 0)
    }

    fn with_keys_and_clock(service: &Service, mut settings: AppSettings, off: i64) -> App {
        let way = service::the_way();
        let store = Arc::new(MemoryStore::default());
        let service_clock = service.clock();
        let clock_off = Arc::new(std::sync::atomic::AtomicI64::new(off));
        let ahead = clock_off.clone();
        let clock: crate::server_signin::Clock =
            Arc::new(move || service_clock() + ahead.load(std::sync::atomic::Ordering::SeqCst));
        // Time goes by as the service's clock says, whatever the computer's
        // clock is set to, less the time it slept.
        let slept = Arc::new(std::sync::atomic::AtomicI64::new(0));
        let (service_clock, asleep) = (service.clock(), slept.clone());
        let elapsed: crate::server_signin::Clock =
            Arc::new(move || service_clock() - asleep.load(std::sync::atomic::Ordering::SeqCst));
        let sign_ins = ServerSignIns::with_clocks(store.clone(), clock, elapsed);
        let told_let_in = Arc::new(Mutex::new(0));
        let told = told_let_in.clone();
        sign_ins.when_let_in(move || *told.lock().unwrap_or_else(PoisonError::into_inner) += 1);

        danywhere_core::profiles::ensure_profiles(&mut settings);
        let settings = Arc::new(MemoryFile::holding(
            serde_json::to_value(settings).expect("settings as JSON"),
        ));

        let (finished, received) = unbounded_channel();
        let app_cell = Arc::new(OnceLock::new());
        let host = Arc::new(Host {
            opened: Mutex::new(Vec::new()),
            finished,
            app: app_cell.clone(),
        });
        let inner = Arc::new(Inner {
            service: service.clone(),
            sign_ins,
            store,
            link: SharplightClient::start_with(rhythm()),
            settings,
            data: tempfile::tempdir().expect("a data folder"),
            manager: OnceLock::new(),
            told_let_in,
            clock_off,
            slept,
        });
        let _ = app_cell.set(Arc::downgrade(&inner));
        // The languages the onboarding's first screen asked for, and what
        // its screen "Where" sets (`chooseWay`), one command each; each
        // sets the link's target anew, as `apply_server_settings` does.
        inner.change(|settings| {
            settings.spoken_languages = strings(&way["person"]["languages"]);
            settings.sharplight_address = service.address();
        });
        inner.change(|settings| settings.server_kind = ServerKind::Sharplight);
        inner.change(|settings| settings.server_enabled = true);
        inner.target_the_link();
        App {
            inner,
            finished: Mutex::new(received),
            host,
        }
    }

    pub fn settings(&self) -> AppSettings {
        self.inner.settings()
    }

    /// How often a stored change of the settings was told
    /// (`SettingsFile::changed`), of which every window hears.
    pub fn settings_told(&self) -> usize {
        self.inner.settings.told()
    }

    /// The person sets the computer's clock to `off` seconds ahead of the
    /// service's (behind where negative), while the app runs.
    pub fn set_clock_off(&self, off: i64) {
        self.inner
            .clock_off
            .store(off, std::sync::atomic::Ordering::SeqCst);
    }

    /// The computer sleeps for `seconds`: the service's clock and the
    /// computer's go on, the monotonic clock doesn't.
    pub fn sleep(&self, seconds: i64) {
        self.inner
            .slept
            .fetch_add(seconds, std::sync::atomic::Ordering::SeqCst);
        self.inner.service.advance(seconds);
    }

    pub fn store(&self) -> &MemoryStore {
        &self.inner.store
    }

    /// How often the person heard that the server lets them in.
    pub fn told_let_in(&self) -> u32 {
        *self
            .inner
            .told_let_in
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The addresses the sign-in had the browser open.
    pub fn opened(&self) -> Vec<String> {
        self.host
            .opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// What `get_server_sign_in` answers now.
    pub fn sign_in_state(&self) -> ServerSignInState {
        let address = self.settings().sharplight_address;
        danywhere_core::runtime::block_on(self.inner.sign_ins.state(&address))
    }

    /// The person presses "Sign in with …" for the server's first provider:
    /// `start_server_sign_in` as the command runs it. Returns the address
    /// the browser was to open.
    pub fn start_sign_in(&self) -> String {
        let way = service::the_way();
        let provider = way["person"]["provider"].as_str().unwrap().to_string();
        let address = self.settings().sharplight_address;
        let page = CallbackPage {
            success: "Signed in.".to_string(),
            failure: "That did not work.".to_string(),
            replaced: "Go on in the newer tab.".to_string(),
            signed_in: "This sign-in is done.".to_string(),
            ended: "This sign-in has ended.".to_string(),
            language: "en".to_string(),
            rtl: false,
        };
        let opened = danywhere_core::runtime::block_on(self.inner.sign_ins.start(
            &address,
            &provider,
            page,
            self.host.clone(),
            crate::server_signin::commands::SIGN_IN_TIMEOUT,
        ))
        .expect("the sign-in starts");
        assert_eq!(self.opened().last(), Some(&opened), "the browser opens it");
        opened
    }

    /// Plays the browser: asks the page at `address`, which sends it back
    /// to the app's loopback port, and follows; gives the loopback page's
    /// status.
    pub fn browse(&self, address: &str) -> u16 {
        danywhere_core::runtime::block_on(async {
            reqwest::Client::new()
                .get(address)
                .send()
                .await
                .expect("the browser reaches the page and the app's port")
                .status()
                .as_u16()
        })
    }

    /// How the sign-in ended, as `server-sign-in-finished` says it.
    pub fn sign_in_finished(&self) -> ServerSignInFinished {
        let mut received = self.finished.lock().unwrap_or_else(PoisonError::into_inner);
        danywhere_core::runtime::block_on(async {
            tokio::time::timeout(STEP, received.recv())
                .await
                .expect("the sign-in ends in time")
                .expect("an end")
        })
    }

    /// Waits until the link is connected; whether it came.
    pub fn connected(&self) -> bool {
        wait_until(|| {
            self.inner.link.settings_state().status
                == danywhere_transcription::server_client::ServerStatus::Connected
        })
    }

    /// What `get_server_state` answers now (`ChosenLink::settings_state`).
    pub fn server_state(&self) -> Value {
        let credential = self.credential();
        let mut state = self.inner.link.settings_state();
        state.reason = self.inner.link.last_down().map(|down| {
            danywhere_core::server_dictation::why(
                danywhere_core::server_dictation::Blocked::Down(down),
                credential,
            )
        });
        let mut value = serde_json::to_value(state).expect("the state as JSON");
        if value["server"] == Value::String(self.inner.service.host_name()) {
            value["server"] = Value::String("{server}".to_string());
        }
        value
    }

    /// [`server_state`](Self::server_state) once the link's ask has an
    /// answer: the first state that isn't "connecting".
    pub fn answered_state(&self) -> Value {
        let mut state = self.server_state();
        wait_until(|| {
            state = self.server_state();
            state["status"] != "connecting"
        });
        state
    }

    fn credential(&self) -> danywhere_core::server_dictation::ServerCredential {
        let address = self.settings().sharplight_address;
        self.inner.sign_ins.credential_for(&address)
    }

    /// What `server_model_choice::choose_now` and
    /// `server_post_process_choice` do whenever the link changes: the
    /// model the server writes the person's languages with, and the model
    /// it post-processes with, chosen by the core's rules. Returns the
    /// speech model chosen.
    pub fn choose_the_servers_models(&self) -> Option<String> {
        let map = self.inner.link.settings_state().speech_models;
        self.inner.change(|settings| {
            danywhere_core::server_model_choice::switch_others(settings, map.as_ref());
        });
        let offer = self.inner.link.post_process_offer();
        // No speech model has files here: nothing was downloaded.
        let chosen = danywhere_core::server_model_choice::model_to_choose(
            &self.settings(),
            map.as_ref(),
            false,
        );
        if let Some(model) = &chosen {
            // `switch_active_model`.
            self.inner
                .change(|settings| settings.selected_model = model.clone());
        }
        self.inner.change(|settings| {
            if danywhere_core::server_model_choice::switch_settled(settings, map.as_ref()) {
                settings.server_model_switch_due = false;
            }
        });
        danywhere_core::settings::update(self.inner.settings.as_ref(), |settings| {
            danywhere_core::server_post_process_choice::apply(
                settings,
                offer.as_ref().map(|offer| &offer.post_process),
            )
            .map(|_| ())
        })
        .expect("the server's post-processing is chosen");
        chosen
    }

    /// The transcription manager, made the first time a dictation needs it,
    /// as `lib.rs` makes it: no speech helper here, the server's
    /// recognition with the Sharplight server's link and the sign-in's
    /// credential.
    fn manager(&self) -> Arc<TranscriptionManager> {
        self.inner
            .manager
            .get_or_init(|| {
                let paths = AppPaths::new(
                    SystemDirs {
                        app_data: Some(self.inner.data.path().to_path_buf()),
                        ..SystemDirs::default()
                    },
                    None,
                    None,
                );
                let settings = self.inner.settings.clone();
                let events = Arc::new(danywhere_core::events::testing::RecordingSink::default());
                let models = Arc::new(
                    ModelManager::new(&paths, events.clone(), settings.clone())
                        .expect("models in a folder of their own"),
                );
                let chosen = ChosenServer::new(vec![(
                    Arc::new(self.inner.link.runs()) as Arc<dyn RunEngine>,
                    Arc::new(self.inner.link.clone()) as Arc<dyn ServerLink>,
                )]);
                let inner = Arc::downgrade(&self.inner);
                let recognition = chosen.recognition().with_credential(Arc::new(move || {
                    inner.upgrade().map_or(
                        danywhere_core::server_dictation::ServerCredential::Nothing,
                        |inner| {
                            let address = inner.settings().sharplight_address;
                            inner.sign_ins.credential_for(&address)
                        },
                    )
                }));
                Arc::new(
                    TranscriptionManager::new(
                        models,
                        events,
                        TranscriptionHost {
                            settings,
                            surface: Arc::new(
                                danywhere_core::surface::testing::RecordingSurface::default(),
                            ),
                            notices: Arc::new(
                                danywhere_core::notice_board::testing::RecordingNotices::default(),
                            ),
                            is_recording: Arc::new(|| false),
                            preview: None,
                            recognition: None,
                            server: Some(Arc::new(recognition)),
                            language: None,
                        },
                    )
                    .expect("a transcription manager without the app"),
                )
            })
            .clone()
    }

    /// A dictation's start as the app's (`StartModel`): the link asks where
    /// its last ask is old, and the model is loaded; then the recording
    /// from the fake microphone begins. `meanwhile` runs while the person
    /// speaks.
    pub fn dictate(&self, meanwhile: impl FnOnce()) -> Dictated {
        self.dictate_ending(
            EndChoice::Key(POST_PROCESS_ID.to_string()).with_instruction_key(),
            meanwhile,
        )
    }

    /// [`App::dictate`], the recording ended with `end`.
    pub fn dictate_ending(&self, end: EndChoice, meanwhile: impl FnOnce()) -> Dictated {
        let manager = self.manager();
        let settings = self.settings();
        self.inner.link.before_use();
        manager.initiate_model_load(&settings.selected_model, true);

        let mic: FakeMic = fake_microphone::mic();
        let recorder = fake_microphone::manager(&mic, settings.clone());
        let ready = recorder
            .try_start_recording(BINDING, VadPolicy::Disabled, None)
            .expect("the recording starts");
        let speech = fake_microphone::speech(24_000);
        fake_microphone::play(&mic, &speech);
        assert!(ready.wait(), "the microphone delivers");
        // No request of the link is on its way when the person's time
        // passes: moved on meanwhile, the test's clock would have the
        // server refuse a token that held when the request went out.
        assert!(
            wait_until(|| self.inner.link.quiet()),
            "no request of the link is on its way"
        );
        meanwhile();
        let samples =
            fake_microphone::stop(&recorder, &mic, BINDING).expect("the recording's samples");
        assert_eq!(samples, speech, "the microphone's samples, unchanged");

        let ports = FakePorts::new(Script {
            recording: Some(Recording {
                samples,
                input_silent: false,
                speech: true,
                timeline: Default::default(),
            }),
            speech: Some(Arc::new(AppSpeech {
                manager: manager.clone(),
                inner: self.inner.clone(),
            })),
            server_port: Some(Arc::new(
                crate::sharplight_post_process::SharplightPostProcess(self.inner.link.clone()),
            )),
            ..Script::default()
        });
        let snapshot = snapshot_of(&self.settings(), &end);
        stopped(&snapshot, &ports);
        danywhere_core::runtime::block_on(finish_dictation(
            Dictation {
                snapshot,
                binding_id: BINDING.to_string(),
                stop_time: Instant::now(),
                input_source: None,
                instruction: None,
            },
            ports.clone(),
        ));
        ports.join_paste();
        Dictated {
            events: ports.take_events(),
            ports,
        }
    }

    /// The live words of a recording, as the overlay shows them while the
    /// person speaks: the server's stream of the live model the map names
    /// (`SharplightStreams`), fed the fake microphone's speech.
    pub fn live_words(&self) -> Vec<String> {
        use danywhere_core::speech_engine::{SpeechEngine, StreamRequest, StreamUpdate};
        let map = self
            .inner
            .link
            .settings_state()
            .speech_models
            .expect("the map");
        let live = map
            .models
            .iter()
            .find(|model| model.live)
            .expect("a live model")
            .catalog_id
            .clone();
        let streams = self.inner.link.streams(&live);
        let (sink, words) = std::sync::mpsc::channel();
        let mut stream = streams
            .begin_stream(
                &StreamRequest {
                    language: Some("de".to_string()),
                },
                Box::new(move |update| {
                    if let StreamUpdate::Final(text) = update {
                        let _ = sink.send(text);
                    }
                }),
            )
            .expect("a live stream");
        stream.feed(&fake_microphone::speech(16_000));
        let word = words.recv_timeout(STEP).expect("live words");
        drop(stream);
        vec![word]
    }
}

/// A dictation that ended.
pub struct Dictated {
    /// What the person saw and heard of it, in order.
    pub events: Vec<Event>,
    /// Its app, for History.
    pub ports: FakePorts,
}

impl Dictated {
    /// The texts that went into the application in front.
    pub fn inserted(&self) -> Vec<String> {
        self.events
            .iter()
            .filter_map(|event| match event {
                Event::Paste { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    /// The notices it raised.
    pub fn notices(&self) -> Vec<danywhere_core::notices::Notice> {
        self.events
            .iter()
            .filter_map(|event| match event {
                Event::Raise(notice) => Some(notice.clone()),
                _ => None,
            })
            .collect()
    }

    /// History's entries.
    pub fn entries(&self) -> Vec<danywhere_core::history_entry::HistoryEntry> {
        self.ports.entries()
    }
}

/// The app's `Transcribe::transcribe` and `why_server_needed`
/// (`app_ports::dictation_flow`), over the test's manager and sign-in.
struct AppSpeech {
    manager: Arc<TranscriptionManager>,
    inner: Arc<Inner>,
}

impl Speech for AppSpeech {
    fn transcribe(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Transcription> {
        if load_end_model {
            self.manager
                .load_wanted_model_after_current(&settings.selected_model, true);
        }
        self.manager.transcribe_recording(samples, settings)
    }

    fn why_server_needed(&self, model: &str) -> ServerNeeded {
        let address = self.inner.settings().sharplight_address;
        danywhere_core::server_dictation::why_not_written(
            self.manager.server_link(),
            self.inner.sign_ins.credential_for(&address),
            model,
        )
    }
}

/// The snapshot of a dictation with `settings`, started with the factory's
/// first start shortcut and ended with `end` ([`App::dictate`]: the end
/// shortcut that post-processes after the instruction key: as a setup
/// leaves post-processing, `post_process_setup::make_usable`, "With the
/// instruction key", that is the dictation that comes out post-processed).
fn snapshot_of(settings: &AppSettings, end: &EndChoice) -> DictationSnapshot {
    build(SnapshotInputs {
        recording_began_ms: 0,
        stored: settings,
        own_profile: None,
        end,
        binding_id: BINDING,
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &danywhere_core::context_collection::NoCollection,
    })
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}
