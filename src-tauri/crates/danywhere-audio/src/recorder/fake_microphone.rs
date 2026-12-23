use super::*;
/// DanyWhere: the fake microphone's type, for the tests of other crates,
/// which don't name handy-recorder.
pub use handy_recorder::testing::FakeMic;
use std::sync::Condvar;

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
    /// Whether every read and set waits until the test lets them go.
    gate: Arc<(Mutex<Gate>, Condvar)>,
}

/// DanyWhere: the answers a [`FakeLevel`] holds back.
#[derive(Default)]
struct Gate {
    /// Every read and set waits while this is on.
    held: bool,
    /// When the hold ends by itself, so that a test whose code under test
    /// waits for the device ends rather than hangs.
    until: Option<Instant>,
    /// The reads and sets waiting now.
    waiting: usize,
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

    /// Every read and set from now on waits until
    /// [`let_answers_go`](Self::let_answers_go), or `limit` from now, after
    /// which [`holds_answers`](Self::holds_answers) says no: a device that
    /// doesn't answer, as long as a test likes, without a clock in the
    /// test's verdict.
    pub fn hold_answers(&self, limit: Duration) {
        let mut gate = self.gate.0.lock().unwrap();
        gate.held = true;
        gate.until = Some(Instant::now() + limit);
    }

    /// The reads and sets waiting go on, and every later one answers at once.
    pub fn let_answers_go(&self) {
        let (gate, changed) = &*self.gate;
        let mut gate = gate.lock().unwrap();
        gate.held = false;
        gate.until = None;
        changed.notify_all();
    }

    /// Whether the device still holds its answers: neither the test let them
    /// go nor the hold's limit passed.
    pub fn holds_answers(&self) -> bool {
        let gate = self.gate.0.lock().unwrap();
        gate.held && gate.until.is_some_and(|until| Instant::now() < until)
    }

    /// Waits up to `limit` for a read or set to wait at the held device:
    /// whether one does.
    pub fn wait_for_a_held_call(&self, limit: Duration) -> bool {
        let (gate, changed) = &*self.gate;
        let gate = gate.lock().unwrap();
        let (gate, _) = changed
            .wait_timeout_while(gate, limit, |gate| gate.waiting == 0)
            .unwrap();
        gate.waiting > 0
    }

    /// A read or set waits here while the answers are held.
    fn pass_gate(&self) {
        let (gate, changed) = &*self.gate;
        let mut gate = gate.lock().unwrap();
        gate.waiting += 1;
        changed.notify_all();
        while let (true, Some(until)) = (gate.held, gate.until) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            gate = changed.wait_timeout(gate, left).unwrap().0;
        }
        gate.waiting -= 1;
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
        self.pass_gate();
        std::thread::sleep(*self.delay.lock().unwrap());
        self.calls
            .lock()
            .unwrap()
            .push(LevelCall::Read(device.to_string()));
        self.levels(device)
    }

    fn set(&self, device: &str, levels: &[f32]) -> bool {
        self.pass_gate();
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

/// DanyWhere: the default output device of a [`FakeOutput`].
pub const SPEAKERS: &str = "fake:speakers";

/// DanyWhere: one thing that happened to a [`FakeOutput`], in order.
#[derive(Debug, Clone, PartialEq)]
pub enum OutputCall {
    /// The note written with these entries; none: removed.
    Noted(Vec<output_mute::Muted>),
    /// The device muted (`true`) or unmuted by the recorder.
    Set(String, bool),
    /// Something else a test writes down between them, such as the
    /// microphone's open.
    Mark(&'static str),
}

#[derive(Default)]
struct Outputs {
    /// Each device there is, with its mute.
    muted: std::collections::HashMap<String, bool>,
    default: Option<String>,
    note: Option<String>,
    calls: Vec<OutputCall>,
    /// Devices whose sets fail.
    refusing: std::collections::HashSet<String>,
}

/// DanyWhere: the system's output devices of a test: one, [`SPEAKERS`],
/// the default and unmuted unless built [`muted_before`](Self::muted_before),
/// and the note of a mute in memory, as the note's text. Every set and
/// every note written by the recorder is written down
/// ([`calls`](Self::calls)); what the test does as the person or the
/// system isn't. Clones share everything.
#[derive(Clone)]
pub struct FakeOutput(Arc<Mutex<Outputs>>);

impl Default for FakeOutput {
    fn default() -> Self {
        let mut outputs = Outputs::default();
        outputs.muted.insert(SPEAKERS.to_string(), false);
        outputs.default = Some(SPEAKERS.to_string());
        Self(Arc::new(Mutex::new(outputs)))
    }
}

impl FakeOutput {
    /// An output the user had muted already.
    pub fn muted_before() -> Self {
        let output = Self::default();
        output.person_sets(SPEAKERS, true);
        output
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Outputs> {
        self.0.lock().unwrap()
    }

    /// The manager's ports to it.
    pub fn port(&self) -> OutputMute {
        OutputMute {
            devices: Arc::new(self.clone()),
            note: Arc::new(self.clone()),
        }
    }

    /// Whether the default output is muted.
    pub fn is_muted(&self) -> bool {
        let outputs = self.lock();
        outputs
            .default
            .as_ref()
            .and_then(|device| outputs.muted.get(device).copied())
            .unwrap_or(false)
    }

    /// Whether `device` is muted; `None`: it isn't there.
    pub fn muted(&self, device: &str) -> Option<bool> {
        self.lock().muted.get(device).copied()
    }

    /// Every mute (`true`) and unmute (`false`) set, on any device, in
    /// order.
    pub fn changes(&self) -> Vec<bool> {
        self.lock()
            .calls
            .iter()
            .filter_map(|call| match call {
                OutputCall::Set(_, muted) => Some(*muted),
                _ => None,
            })
            .collect()
    }

    /// Everything written down, in order.
    pub fn calls(&self) -> Vec<OutputCall> {
        self.lock().calls.clone()
    }

    /// Writes `mark` down between the recorder's calls.
    pub fn mark(&self, mark: &'static str) {
        self.lock().calls.push(OutputCall::Mark(mark));
    }

    /// The person mutes or unmutes `device` (plugged in if it wasn't).
    pub fn person_sets(&self, device: &str, muted: bool) {
        self.lock().muted.insert(device.to_string(), muted);
    }

    /// `device` is unplugged: it can't be read or set; the default is
    /// `then_default` (`None`: no output).
    pub fn unplug(&self, device: &str, then_default: Option<&str>) {
        let mut outputs = self.lock();
        outputs.muted.remove(device);
        outputs.default = then_default.map(str::to_string);
    }

    /// `device` is plugged in, its mute as it is in `muted`; `default`:
    /// it becomes the default output.
    pub fn plug(&self, device: &str, muted: bool, default: bool) {
        let mut outputs = self.lock();
        outputs.muted.insert(device.to_string(), muted);
        if default {
            outputs.default = Some(device.to_string());
        }
    }

    /// `device`'s sets fail from now on (`false`: no longer).
    pub fn refuse(&self, device: &str, refusing: bool) {
        let mut outputs = self.lock();
        if refusing {
            outputs.refusing.insert(device.to_string());
        } else {
            outputs.refusing.remove(device);
        }
    }

    /// The note's text; `None`: there is no note.
    pub fn note_text(&self) -> Option<String> {
        self.lock().note.clone()
    }

    /// A note as an earlier run (or a damaged file) left it.
    pub fn leave_note(&self, text: &str) {
        self.lock().note = Some(text.to_string());
    }
}

impl output_mute::OutputDevices for FakeOutput {
    fn default_output(&self) -> Option<String> {
        self.lock().default.clone()
    }

    fn read(&self, device: &str) -> Option<bool> {
        self.muted(device)
    }

    fn set(&self, device: &str, muted: bool) -> bool {
        let mut outputs = self.lock();
        outputs
            .calls
            .push(OutputCall::Set(device.to_string(), muted));
        if outputs.refusing.contains(device) {
            return false;
        }
        match outputs.muted.get_mut(device) {
            Some(state) => {
                *state = muted;
                true
            }
            None => false,
        }
    }
}

impl output_mute::MuteNote for FakeOutput {
    fn load(&self) -> Vec<output_mute::Muted> {
        self.note_text()
            .map(|text| {
                note_file::entries(&text)
                    .filter_map(output_mute::Muted::from_text)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn save(&self, all: &[output_mute::Muted]) {
        let mut outputs = self.lock();
        outputs.note = (!all.is_empty()).then(|| {
            all.iter()
                .map(output_mute::Muted::to_text)
                .collect::<Vec<_>>()
                .join("\n")
        });
        outputs.calls.push(OutputCall::Noted(all.to_vec()));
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

/// Stops `binding`'s recording on `rm` while the microphone streams
/// ([`while_streaming`]). Returns what `stop_recording` gives back.
pub fn stop(rm: &AudioRecordingManager, mic: &FakeMic, binding: &str) -> Option<Vec<f32>> {
    while_streaming(mic, || rm.stop_recording(binding, rm.cancel_generation()))
}

/// Runs `stop`, playing the audio thread's part: a stop asks the stream to
/// pause and waits for the next callback, which belongs to the recording.
/// An empty block is one that adds no audio.
pub fn while_streaming<T>(mic: &FakeMic, stop: impl FnOnce() -> T) -> T {
    let stopped = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stopped.load(Ordering::Acquire) {
                mic.push(&[]);
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        let given = stop();
        stopped.store(true, Ordering::Release);
        given
    })
}
