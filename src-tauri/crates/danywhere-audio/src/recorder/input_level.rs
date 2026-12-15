//! DanyWhere: "Raise Microphone Level" (the setting `raise_microphone_level`,
//! off out of the box): while a dictation records, the input level of the
//! microphone it records from is at least [`RAISED_LEVEL`], and afterwards
//! it is what it was, unless somebody changed it meanwhile.
//!
//! The level is the system's, shared by every program: in a call, the
//! other side hears the change too, which is why the switch is off out of
//! the box.
//!
//! Here is the logic, with the device behind the port [`InputLevel`] and
//! the note of a raised level that a crash would leave behind behind the
//! port [`RaiseNote`], so that it is tested on every system. The system's
//! side is [`system`]. The recorder hands the jobs to a thread of their
//! own ([`LevelWorker`]), so that a slow device (a process on Linux) never
//! delays the start or the end of a recording, and the jobs run one after
//! the other in the order they were asked for: the put-back of one
//! recording always comes before the raise of the next, which so never
//! takes the raised level for the one before.

use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::time::Duration;

use log::{info, warn};

pub mod system;

/// The level a dictation's microphone is raised to: 75 % of its range, as
/// the system's own settings show it. A channel at or above it is left as
/// it is.
pub const RAISED_LEVEL: f32 = 0.75;

/// The highest level a note may hold: PulseAudio's sources go past 100 %.
const MOST_LEVEL: f32 = 16.0;

/// Two levels closer than this are the same: what a device reads back
/// after a set may be rounded to its steps.
const SAME_LEVEL: f32 = 0.01;

/// A microphone's input level, by the recorder's id of the device
/// (`handy_recorder::InputDevice::id`, such as `coreaudio:<UID>`,
/// `wasapi:<endpoint id>`, `pulseaudio:<source name>`, `alsa:<PCM>`).
/// Levels are fractions of the device's range, 0.0 to 1.0 (a PulseAudio
/// source boosted past 100 % reads more): one value for a device with one
/// level for all its channels, or one per channel.
pub trait InputLevel: Send + Sync {
    /// The device's levels; `None` where it has none that can be set, or
    /// isn't there.
    fn read(&self, device: &str) -> Option<Vec<f32>>;
    /// Sets the device's levels, as many as [`read`](Self::read) gave;
    /// whether it could.
    fn set(&self, device: &str, levels: &[f32]) -> bool;
}

/// Where a raised level is noted while it lasts, so that the next start
/// puts it back after a crash: a small file in the app's data folder
/// ([`NoteFile`]).
pub trait RaiseNote: Send + Sync {
    fn load(&self) -> Option<Raised>;
    fn save(&self, raised: &Raised);
    fn clear(&self);
}

/// A level DanyWhere raised: the device, its levels before and the levels
/// DanyWhere set, as the device read them back.
#[derive(Debug, Clone, PartialEq)]
pub struct Raised {
    pub device: String,
    pub before: Vec<f32>,
    pub set: Vec<f32>,
}

impl Raised {
    /// The note's text: one `name=value` line each, levels separated by
    /// spaces.
    pub fn to_text(&self) -> String {
        format!(
            "device={}\nbefore={}\nset={}\n",
            self.device,
            levels_text(&self.before),
            levels_text(&self.set)
        )
    }

    /// A note's text; `None` for one that doesn't read as a whole.
    pub fn from_text(text: &str) -> Option<Self> {
        let (mut device, mut before, mut set) = (None, None, None);
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            match name {
                "device" => device = Some(value.to_string()),
                "before" => before = parse_levels(value),
                "set" => set = parse_levels(value),
                _ => {}
            }
        }
        let raised = Self {
            device: device.filter(|device| !device.is_empty())?,
            before: before?,
            set: set?,
        };
        (!raised.before.is_empty() && raised.before.len() == raised.set.len()).then_some(raised)
    }
}

fn levels_text(levels: &[f32]) -> String {
    levels
        .iter()
        .map(f32::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_levels(text: &str) -> Option<Vec<f32>> {
    text.split_whitespace()
        .map(|level| {
            level
                .parse::<f32>()
                .ok()
                .filter(|level| (0.0..=MOST_LEVEL).contains(level))
        })
        .collect()
}

/// The levels a recording raises `before` to: each channel below
/// [`RAISED_LEVEL`] to it, the others as they are; `None` when none is
/// below it, and nothing is to be set.
pub fn raised_levels(before: &[f32]) -> Option<Vec<f32>> {
    before.iter().any(|&level| level < RAISED_LEVEL).then(|| {
        before
            .iter()
            .map(|&level| level.max(RAISED_LEVEL))
            .collect()
    })
}

/// Whether the levels `now` are still those DanyWhere set: then they go
/// back; anything else is somebody else's choice and stays.
pub fn still_ours(now: &[f32], set: &[f32]) -> bool {
    now.len() == set.len()
        && now
            .iter()
            .zip(set)
            .all(|(now, set)| (now - set).abs() < SAME_LEVEL)
}

/// The raise of one recording at a time, as plain steps on the ports.
pub struct LevelKeeper {
    level: Arc<dyn InputLevel>,
    note: Arc<dyn RaiseNote>,
    /// What this run raised and hasn't put back yet.
    raised: Option<Raised>,
}

impl LevelKeeper {
    pub fn new(host: &InputLevelHost) -> Self {
        Self {
            level: Arc::clone(&host.level),
            note: Arc::clone(&host.note),
            raised: None,
        }
    }

    /// A recording from `device` began: raises its level where it is
    /// below [`RAISED_LEVEL`]. Nothing while this run's raise of the same
    /// device lasts, which it keeps: its levels now are DanyWhere's own.
    pub fn raise(&mut self, device: &str) {
        if let Some(raised) = &self.raised {
            if raised.device == device {
                return;
            }
            self.put_back();
        } else {
            // A note a run before left: its device was away at the start.
            self.recover();
        }
        let Some(before) = self.level.read(device) else {
            info!("The microphone {device} has no input level that can be set; it is left alone");
            return;
        };
        let Some(wanted) = raised_levels(&before) else {
            return;
        };
        let mut raised = Raised {
            device: device.to_string(),
            before,
            set: wanted,
        };
        // Noted before it is set, so a crash right after the set leaves
        // the note.
        self.note.save(&raised);
        if !self.level.set(device, &raised.set) {
            warn!("The input level of the microphone {device} can't be set; it is left alone");
            self.note.clear();
            return;
        }
        // What the device made of it, rounded to its steps.
        if let Some(now) = self.level.read(device) {
            if now != raised.set && still_ours(&now, &raised.set) {
                raised.set = now;
                self.note.save(&raised);
            }
        }
        info!(
            "Raised the input level of the microphone {device} from {:?} to {:?}",
            raised.before, raised.set
        );
        self.raised = Some(raised);
    }

    /// The recording ended, however: puts back what [`raise`](Self::raise)
    /// set, if the device still has it.
    pub fn put_back(&mut self) {
        if let Some(raised) = self.raised.take() {
            self.give_back(&raised);
        }
    }

    /// At the start: puts back what a run that ended without its put-back
    /// had raised, by its note, if the device still has it.
    pub fn recover(&mut self) {
        if let Some(raised) = self.note.load() {
            info!("A microphone level raised by an earlier run is due back");
            self.give_back(&raised);
        }
    }

    /// Puts `raised` back where the device still has what was set, and
    /// drops its note; a device that isn't there keeps the note for the
    /// next start or raise.
    fn give_back(&self, raised: &Raised) {
        let device = &raised.device;
        match self.level.read(device) {
            None => {
                info!("The microphone {device} is away; its level goes back once it is there again");
                return;
            }
            Some(now) if still_ours(&now, &raised.set) => {
                if self.level.set(device, &raised.before) {
                    info!(
                        "Put the input level of the microphone {device} back to {:?}",
                        raised.before
                    );
                } else {
                    warn!("The input level of the microphone {device} couldn't be put back");
                }
            }
            Some(now) => info!(
                "The input level of the microphone {device} was changed to {now:?} meanwhile; it stays"
            ),
        }
        self.note.clear();
    }
}

/// The ports of a recorder's level: the system's ([`InputLevelHost::system`])
/// or a test's fakes.
#[derive(Clone)]
pub struct InputLevelHost {
    pub level: Arc<dyn InputLevel>,
    pub note: Arc<dyn RaiseNote>,
}

impl InputLevelHost {
    /// This computer's microphones, the note in `note_file`.
    pub fn system(note_file: PathBuf) -> Self {
        Self {
            level: Arc::new(system::SystemLevel),
            note: Arc::new(NoteFile(note_file)),
        }
    }
}

/// The note as a file of its own, written whole or not at all, and removed
/// once the level is back.
pub struct NoteFile(pub PathBuf);

impl RaiseNote for NoteFile {
    fn load(&self) -> Option<Raised> {
        let text = std::fs::read_to_string(&self.0).ok()?;
        let raised = Raised::from_text(&text);
        if raised.is_none() {
            warn!("The note of a raised microphone level doesn't read; it is dropped");
            self.clear();
        }
        raised
    }

    fn save(&self, raised: &Raised) {
        let temporary = self.0.with_extension("partial");
        let written = std::fs::write(&temporary, raised.to_text())
            .and_then(|()| std::fs::rename(&temporary, &self.0));
        if let Err(error) = written {
            warn!(
                "Can't note the raised microphone level ({error}); a crash would leave it raised"
            );
        }
    }

    fn clear(&self) {
        match std::fs::remove_file(&self.0) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => warn!("Can't remove the note of a raised microphone level: {error}"),
        }
    }
}

enum Job {
    Raise(String),
    PutBack,
    Recover,
    /// Answers once every job before it is done.
    Done(mpsc::Sender<()>),
}

/// The thread a recorder's level jobs run on, one after the other, in the
/// order they were asked for. The thread ends with the last handle.
#[derive(Clone)]
pub struct LevelWorker {
    jobs: mpsc::Sender<Job>,
}

impl LevelWorker {
    /// Starts the thread; its first job is [`LevelKeeper::recover`].
    pub fn start(host: &InputLevelHost) -> Self {
        let (jobs, received) = mpsc::channel();
        let mut keeper = LevelKeeper::new(host);
        let spawned = std::thread::Builder::new()
            .name("input-level".into())
            .spawn(move || {
                for job in received {
                    match job {
                        Job::Raise(device) => keeper.raise(&device),
                        Job::PutBack => keeper.put_back(),
                        Job::Recover => keeper.recover(),
                        Job::Done(answer) => {
                            let _ = answer.send(());
                        }
                    }
                }
            });
        if let Err(error) = spawned {
            warn!("No thread for the microphone's level ({error}); it is left alone");
        }
        let worker = Self { jobs };
        worker.send(Job::Recover);
        worker
    }

    fn send(&self, job: Job) {
        if self.jobs.send(job).is_err() {
            info!("The microphone level's thread is gone; the job is dropped");
        }
    }

    /// Raises `device`'s level (`LevelKeeper::raise`).
    pub fn raise(&self, device: &str) {
        self.send(Job::Raise(device.to_string()));
    }

    /// Puts the raised level back (`LevelKeeper::put_back`).
    pub fn put_back(&self) {
        self.send(Job::PutBack);
    }

    /// Waits until every job asked for so far is done, `limit` at most;
    /// whether they are.
    pub fn settle(&self, limit: Duration) -> bool {
        let (answer, done) = mpsc::channel();
        self.send(Job::Done(answer));
        done.recv_timeout(limit).is_ok()
    }
}
