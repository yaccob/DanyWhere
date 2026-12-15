use super::*;
use handy_recorder::testing::FakeMic;

/// A device at the rate and channels a recording delivers, so its
/// samples come through unchanged.
pub fn mic() -> FakeMic {
    FakeMic::new(WHISPER_SAMPLE_RATE as u32, 1)
}

/// Settings with nothing that reaches past the fake microphone: the
/// default device, opened on demand and closed at once, the system's
/// sound left alone, Earshot as the VAD (no model file).
pub fn settings() -> AppSettings {
    let mut settings = danywhere_core::settings::get_default_settings();
    settings.selected_microphone = None;
    settings.clamshell_microphone = None;
    settings.always_on_microphone = false;
    settings.lazy_stream_close = false;
    settings.mute_while_recording = false;
    settings.extra_recording_buffer_ms = 0;
    settings
}

/// A manager recording from `mic`, with `settings`.
pub fn manager(mic: &FakeMic, settings: AppSettings) -> AudioRecordingManager {
    AudioRecordingManager::with_host(host(mic, settings), Arc::new(|_| {}))
        .expect("a manager over the fake microphone")
}

/// DanyWhere: [`manager`] whose microphone's input level is `level`'s.
pub fn manager_with_level(
    mic: &FakeMic,
    settings: AppSettings,
    level: &FakeLevel,
) -> AudioRecordingManager {
    let host = AudioHost {
        input_level: level.host(),
        ..host(mic, settings)
    };
    AudioRecordingManager::with_host(host, Arc::new(|_| {}))
        .expect("a manager over the fake microphone")
}

/// The host of [`manager`]: `mic` is the system default and the only
/// device opened; no microphone is listed, and the lid is open.
pub fn host(mic: &FakeMic, settings: AppSettings) -> AudioHost {
    let mic = mic.clone();
    AudioHost {
        settings: Arc::new(move || settings.clone()),
        forget_microphone: Arc::new(|_| {}),
        create_vad: Arc::new(create_capture_vad),
        open_recorder: Arc::new(move |config, handler| {
            mic.open(config, Some(handler), Duration::from_secs(2))
        }),
        list_microphones: Arc::new(|| Ok(Vec::new())),
        is_clamshell: Arc::new(|| false),
        on_levels: Arc::new(|_| {}),
        output_mute: FakeOutput::default().port(),
        input_level: FakeLevel::default().host(),
    }
}

/// DanyWhere: one call to a device's input level.
#[derive(Debug, Clone, PartialEq)]
pub enum LevelCall {
    Read(String),
    Set(String, Vec<f32>),
}

/// DanyWhere: the microphones' input levels of a test, by device id, and
/// the note of a raised level in memory, written as the note's text.
/// Every read and set by the recorder is written down; what the test does
/// as somebody else isn't. A device it doesn't know has no level. Clones
/// share everything.
#[derive(Clone, Default)]
pub struct FakeLevel {
    levels: Arc<Mutex<std::collections::HashMap<String, Vec<f32>>>>,
    calls: Arc<Mutex<Vec<LevelCall>>>,
    note: Arc<Mutex<Option<String>>>,
    sets_fail: Arc<AtomicBool>,
    /// How long each read and set takes, as a process on Linux may.
    delay: Arc<Mutex<Duration>>,
    /// The steps a set is rounded to, `k / steps`, as a device with a
    /// coarse volume control rounds; `None` keeps what is set.
    steps: Arc<Mutex<Option<u32>>>,
}

impl FakeLevel {
    /// One device, `device`, at `levels`.
    pub fn with(device: &str, levels: &[f32]) -> Self {
        let level = Self::default();
        level.change(device, levels);
        level
    }

    /// The recorder's ports to it.
    pub fn host(&self) -> input_level::InputLevelHost {
        input_level::InputLevelHost {
            level: Arc::new(self.clone()),
            note: Arc::new(self.clone()),
        }
    }

    /// Somebody else sets `device`'s levels (or a device is plugged in).
    pub fn change(&self, device: &str, levels: &[f32]) {
        self.levels
            .lock()
            .unwrap()
            .insert(device.to_string(), levels.to_vec());
    }

    /// The device goes, and its level with it.
    pub fn unplug(&self, device: &str) {
        self.levels.lock().unwrap().remove(device);
    }

    /// Each read and set takes `delay` from now on.
    pub fn answer_after(&self, delay: Duration) {
        *self.delay.lock().unwrap() = delay;
    }

    /// Every set from now on lands on the nearest of `steps` even steps.
    pub fn round_to_steps(&self, steps: u32) {
        *self.steps.lock().unwrap() = Some(steps);
    }

    /// Every set fails from now on.
    pub fn fail_sets(&self) {
        self.sets_fail.store(true, Ordering::Release);
    }

    /// Sets work again.
    pub fn let_sets_through(&self) {
        self.sets_fail.store(false, Ordering::Release);
    }

    pub fn levels(&self, device: &str) -> Option<Vec<f32>> {
        self.levels.lock().unwrap().get(device).cloned()
    }

    pub fn calls(&self) -> Vec<LevelCall> {
        self.calls.lock().unwrap().clone()
    }

    /// Every set, in order.
    pub fn sets(&self) -> Vec<LevelCall> {
        self.calls()
            .into_iter()
            .filter(|call| matches!(call, LevelCall::Set(..)))
            .collect()
    }

    /// The note's text, as a run left it.
    pub fn note(&self) -> Option<String> {
        self.note.lock().unwrap().clone()
    }

    /// A note left by a run that ended without its put-back.
    pub fn leave_note(&self, raised: &input_level::Raised) {
        *self.note.lock().unwrap() = Some(raised.to_text());
    }
}

impl input_level::InputLevel for FakeLevel {
    fn read(&self, device: &str) -> Option<Vec<f32>> {
        std::thread::sleep(*self.delay.lock().unwrap());
        self.calls
            .lock()
            .unwrap()
            .push(LevelCall::Read(device.to_string()));
        self.levels(device)
    }

    fn set(&self, device: &str, levels: &[f32]) -> bool {
        std::thread::sleep(*self.delay.lock().unwrap());
        self.calls
            .lock()
            .unwrap()
            .push(LevelCall::Set(device.to_string(), levels.to_vec()));
        let mut known = self.levels.lock().unwrap();
        match known.get_mut(device) {
            Some(now) if !self.sets_fail.load(Ordering::Acquire) && now.len() == levels.len() => {
                let steps = *self.steps.lock().unwrap();
                *now = levels
                    .iter()
                    .map(|&level| match steps {
                        Some(steps) => (level * steps as f32).round() / steps as f32,
                        None => level,
                    })
                    .collect();
                true
            }
            _ => false,
        }
    }
}

impl input_level::RaiseNote for FakeLevel {
    fn load(&self) -> Vec<input_level::Raised> {
        self.note()
            .map(|text| input_level::notes_from_text(&text))
            .unwrap_or_default()
    }

    fn save(&self, all: &[input_level::Raised]) {
        *self.note.lock().unwrap() = (!all.is_empty()).then(|| input_level::notes_text(all));
    }
}

/// DanyWhere: the system's output mute of a test: unmuted unless built
/// [`muted_before`](Self::muted_before), and every change written down.
/// Clones share it.
#[derive(Clone, Default)]
pub struct FakeOutput {
    muted: Arc<Mutex<bool>>,
    changes: Arc<Mutex<Vec<bool>>>,
}

impl FakeOutput {
    /// An output the user had muted already.
    pub fn muted_before() -> Self {
        let output = Self::default();
        *output.muted.lock().unwrap() = true;
        output
    }

    /// The manager's port to it.
    pub fn port(&self) -> OutputMute {
        let read = self.clone();
        let set = self.clone();
        OutputMute {
            read: Arc::new(move || Some(*read.muted.lock().unwrap())),
            set: Arc::new(move |muted| {
                *set.muted.lock().unwrap() = muted;
                set.changes.lock().unwrap().push(muted);
            }),
        }
    }

    pub fn is_muted(&self) -> bool {
        *self.muted.lock().unwrap()
    }

    /// Every mute (`true`) and unmute (`false`) set, in order.
    pub fn changes(&self) -> Vec<bool> {
        self.changes.lock().unwrap().clone()
    }
}

/// A microphone plugged in: how the list shows it, and the fake behind it.
type Plugged = (MicrophoneDevice, FakeMic);

/// An open asked for: the device (`None`: the default) and channels.
type Opened = (Option<String>, Channels);

/// Several fake microphones behind one host, as on a Mac with its own
/// microphone and others plugged in: each with an id and a name, one of
/// them the system default. Opening an id opens that fake microphone;
/// an id that isn't plugged in fails as a missing device does. Writes
/// down every open, every listing, every question about the lid and
/// every microphone forgotten. Clones share everything.
#[derive(Clone)]
pub struct Microphones {
    default: FakeMic,
    plugged: Arc<Mutex<Vec<Plugged>>>,
    list_fails: Arc<AtomicBool>,
    lid_closed: Arc<AtomicBool>,
    opened: Arc<Mutex<Vec<Opened>>>,
    forgotten: Arc<Mutex<Vec<String>>>,
    listed: Arc<AtomicU64>,
    lid_asked: Arc<AtomicU64>,
}

impl Microphones {
    /// The system default microphone, listed with `id` and `name`.
    pub fn with_default(id: &str, name: &str) -> Self {
        let default = mic();
        let microphones = Self {
            default: default.clone(),
            plugged: Arc::new(Mutex::new(Vec::new())),
            list_fails: Arc::new(AtomicBool::new(false)),
            lid_closed: Arc::new(AtomicBool::new(false)),
            opened: Arc::new(Mutex::new(Vec::new())),
            forgotten: Arc::new(Mutex::new(Vec::new())),
            listed: Arc::new(AtomicU64::new(0)),
            lid_asked: Arc::new(AtomicU64::new(0)),
        };
        microphones
            .plugged
            .lock()
            .unwrap()
            .push((listed(id, name, true, 1), default));
        microphones
    }

    pub fn default_mic(&self) -> FakeMic {
        self.default.clone()
    }

    /// Plugs in a microphone with one channel, which the list says has
    /// `listed_channels`.
    pub fn plug(&self, id: &str, name: &str, listed_channels: u16) -> FakeMic {
        let plugged = mic();
        self.plugged
            .lock()
            .unwrap()
            .push((listed(id, name, false, listed_channels), plugged.clone()));
        plugged
    }

    /// Unplugs the microphone named `name`: it leaves the list, and its
    /// id no longer opens.
    pub fn unplug(&self, name: &str) {
        self.plugged
            .lock()
            .unwrap()
            .retain(|(device, _)| device.name != name);
    }

    pub fn fail_listing(&self) {
        self.list_fails.store(true, Ordering::Release);
    }

    pub fn close_lid(&self) {
        self.lid_closed.store(true, Ordering::Release);
    }

    /// The device id every open asked for (`None`: the default).
    pub fn opened(&self) -> Vec<Option<String>> {
        let opened = self.opened.lock().unwrap();
        opened.iter().map(|(device, _)| device.clone()).collect()
    }

    /// The channels every open asked for.
    pub fn channels_asked(&self) -> Vec<Channels> {
        let opened = self.opened.lock().unwrap();
        opened.iter().map(|(_, channels)| *channels).collect()
    }

    /// The selected microphones the default stood in for.
    pub fn forgotten(&self) -> Vec<String> {
        self.forgotten.lock().unwrap().clone()
    }

    pub fn times_listed(&self) -> u64 {
        self.listed.load(Ordering::Acquire)
    }

    pub fn times_lid_asked(&self) -> u64 {
        self.lid_asked.load(Ordering::Acquire)
    }

    /// A manager over these microphones, with `settings`.
    pub fn manager(&self, settings: AppSettings) -> AudioRecordingManager {
        self.manager_with(Arc::new(Mutex::new(settings)))
    }

    /// [`manager`](Self::manager) with settings a test changes as it
    /// goes, as the settings page writes them while the app runs.
    pub fn manager_with(&self, settings: Arc<Mutex<AppSettings>>) -> AudioRecordingManager {
        self.manager_over(settings, &FakeLevel::default())
    }

    /// DanyWhere: [`manager`](Self::manager) whose microphones' input
    /// levels are `level`'s.
    pub fn manager_with_level(
        &self,
        settings: AppSettings,
        level: &FakeLevel,
    ) -> AudioRecordingManager {
        self.manager_over(Arc::new(Mutex::new(settings)), level)
    }

    fn manager_over(
        &self,
        settings: Arc<Mutex<AppSettings>>,
        level: &FakeLevel,
    ) -> AudioRecordingManager {
        let mut host = host(&self.default, settings.lock().unwrap().clone());
        host.input_level = level.host();
        host.settings = Arc::new(move || settings.lock().unwrap().clone());
        let this = self.clone();
        host.open_recorder = Arc::new(move |config, handler| this.open(config, handler));
        let this = self.clone();
        host.list_microphones = Arc::new(move || this.list());
        let this = self.clone();
        host.is_clamshell = Arc::new(move || {
            this.lid_asked.fetch_add(1, Ordering::AcqRel);
            this.lid_closed.load(Ordering::Acquire)
        });
        let this = self.clone();
        host.forget_microphone =
            Arc::new(move |name| this.forgotten.lock().unwrap().push(name.to_string()));
        AudioRecordingManager::with_host(host, Arc::new(|_| {}))
            .expect("a manager over the fake microphones")
    }

    fn open(
        &self,
        config: RecorderConfig,
        handler: RecorderFailureHandler,
    ) -> Result<Recorder<CaptureSink>, handy_recorder::Error> {
        self.opened
            .lock()
            .unwrap()
            .push((config.device.clone(), config.channels));
        let plugged = match &config.device {
            None => Some(self.default.clone()),
            Some(id) => self
                .plugged
                .lock()
                .unwrap()
                .iter()
                .find(|(device, _)| device.id == *id)
                .map(|(_, plugged)| plugged.clone()),
        };
        match plugged {
            Some(plugged) => plugged.open(
                RecorderConfig {
                    device: None,
                    ..config
                },
                Some(handler),
                Duration::from_secs(2),
            ),
            // A fake microphone knows only its own id, so any other
            // fails as a device that isn't there.
            None => mic().open(config, Some(handler), Duration::from_secs(2)),
        }
    }

    fn list(&self) -> Result<Vec<MicrophoneDevice>, anyhow::Error> {
        self.listed.fetch_add(1, Ordering::AcqRel);
        if self.list_fails.load(Ordering::Acquire) {
            return Err(anyhow::anyhow!("the fake microphones can't be listed"));
        }
        let plugged = self.plugged.lock().unwrap();
        Ok(plugged.iter().map(|(device, _)| device.clone()).collect())
    }
}

fn listed(id: &str, name: &str, is_default: bool, channels: u16) -> MicrophoneDevice {
    MicrophoneDevice {
        id: id.to_string(),
        name: name.to_string(),
        is_default,
        channels: Some(channels),
        is_monitor: false,
    }
}

/// `len` samples that are neither silence nor all alike.
pub fn speech(len: usize) -> Vec<f32> {
    (0..len)
        .map(|i| (i % 1000) as f32 / 1000.0 - 0.4995)
        .collect()
}

/// Delivers `samples` in blocks of 10 ms, as the device's audio thread
/// would.
pub fn play(mic: &FakeMic, samples: &[f32]) {
    for block in samples.chunks(160) {
        assert!(mic.push(block), "the fake microphone is streaming");
    }
}

/// Stops `binding`'s recording on `rm`, playing the audio thread's part:
/// a stop asks the stream to pause and waits for the next callback,
/// which belongs to the recording. An empty block is one that adds no
/// audio. Returns what `stop_recording` gives back.
pub fn stop(rm: &AudioRecordingManager, mic: &FakeMic, binding: &str) -> Option<Vec<f32>> {
    let stopped = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stopped.load(Ordering::Acquire) {
                mic.push(&[]);
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        let samples = rm.stop_recording(binding, rm.cancel_generation());
        stopped.store(true, Ordering::Release);
        samples
    })
}
