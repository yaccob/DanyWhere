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

/// Where raised levels are noted while they last, so that the next start
/// puts them back after a crash: a small file in the app's data folder
/// ([`NoteFile`]). It holds one entry per device whose level is still
/// DanyWhere's: the one a recording raised now, and those of devices that
/// were away or refused the put-back, until they are back.
pub trait RaiseNote: Send + Sync {
    fn load(&self) -> Vec<Raised>;
    /// Writes `all` in place of what was noted; nothing left removes the
    /// note.
    fn save(&self, all: &[Raised]);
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

/// The note's text of several raised levels: each entry's
/// [`Raised::to_text`], an empty line between them.
pub fn notes_text(notes: &[Raised]) -> String {
    notes
        .iter()
        .map(Raised::to_text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The raised levels of a note's text, those that read as a whole; an
/// entry that doesn't is left out.
pub fn notes_from_text(text: &str) -> Vec<Raised> {
    text.split("\n\n")
        .filter(|entry| !entry.trim().is_empty())
        .filter_map(Raised::from_text)
        .collect()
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
    /// What this run raised for the recording now and hasn't put back yet.
    raised: Option<Raised>,
    /// Levels still DanyWhere's whose device was away or refused the
    /// put-back, by this run or one before; noted beside `raised`.
    waiting: Vec<Raised>,
    /// Whether `waiting` holds the note a run before left.
    loaded: bool,
}

impl LevelKeeper {
    pub fn new(host: &InputLevelHost) -> Self {
        Self {
            level: Arc::clone(&host.level),
            note: Arc::clone(&host.note),
            raised: None,
            waiting: Vec::new(),
            loaded: false,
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
        }
        // Levels left raised on devices that were away or refused: back
        // first, where they can go now.
        self.recover();
        if self.waiting.iter().any(|waiting| waiting.device == device) {
            info!("The input level of the microphone {device} is still due back from before; it isn't raised again");
            return;
        }
        let Some(before) = self.level.read(device) else {
            info!("The microphone {device} has no input level that can be set; it is left alone");
            return;
        };
        let Some(wanted) = raised_levels(&before) else {
            return;
        };
        self.raised = Some(Raised {
            device: device.to_string(),
            before,
            set: wanted,
        });
        // Noted before it is set, so a crash right after the set leaves
        // the note.
        self.save_note();
        let Some(mut raised) = self.raised.take() else {
            return;
        };
        if !self.level.set(device, &raised.set) {
            warn!("The input level of the microphone {device} can't be set; it is left alone");
            self.save_note();
            return;
        }
        // What the device made of it, rounded to its steps however coarse
        // they are: that is what the put-back finds unless somebody else
        // changed it. A device away right after the set keeps what was
        // asked for, so its note waits for it as any other.
        match self.level.read(device) {
            Some(now)
                if !now
                    .iter()
                    .zip(&raised.before)
                    .any(|(now, before)| now > before) =>
            {
                info!(
                    "The microphone {device} rounded its raised input level to {now:?}, no higher than {:?}; nothing is put back",
                    raised.before
                );
                self.save_note();
            }
            Some(now) => {
                info!(
                    "Raised the input level of the microphone {device} from {:?} to {now:?}",
                    raised.before
                );
                if now != raised.set {
                    raised.set = now;
                    self.raised = Some(raised);
                    self.save_note();
                } else {
                    self.raised = Some(raised);
                }
            }
            None => {
                info!(
                    "Raised the input level of the microphone {device} from {:?} to {:?}",
                    raised.before, raised.set
                );
                self.raised = Some(raised);
            }
        }
    }

    /// The recording ended, however: puts back what [`raise`](Self::raise)
    /// set, if the device still has it. A device that is away, or refuses,
    /// keeps its entry in the note until it is back.
    pub fn put_back(&mut self) {
        if let Some(raised) = self.raised.take() {
            if !self.give_back(&raised) {
                self.waiting.push(raised);
            }
            self.save_note();
        }
    }

    /// At the start, and before each raise: puts back what was left raised,
    /// by a run that ended without its put-back or on a device that was
    /// away, where the device is there and still has what was set.
    pub fn recover(&mut self) {
        if !self.loaded {
            self.loaded = true;
            let noted = self.note.load();
            if !noted.is_empty() {
                info!("A microphone level raised by an earlier run is due back");
            }
            for raised in noted {
                if !self.waiting.contains(&raised) {
                    self.waiting.push(raised);
                }
            }
        }
        if self.waiting.is_empty() {
            return;
        }
        let waiting = std::mem::take(&mut self.waiting);
        let count = waiting.len();
        self.waiting = waiting
            .into_iter()
            .filter(|raised| !self.give_back(raised))
            .collect();
        if self.waiting.len() != count {
            self.save_note();
        }
    }

    /// Writes what is still DanyWhere's into the note.
    fn save_note(&self) {
        let mut all = self.waiting.clone();
        all.extend(self.raised.clone());
        self.note.save(&all);
    }

    /// Puts `raised` back where the device still has what was set; whether
    /// it is done with: back, or changed by somebody else. A device that
    /// isn't there, or refuses the set, isn't done with.
    fn give_back(&self, raised: &Raised) -> bool {
        let device = &raised.device;
        match self.level.read(device) {
            None => {
                info!(
                    "The microphone {device} is away; its level goes back once it is there again"
                );
                false
            }
            Some(now) if still_ours(&now, &raised.set) => {
                if self.level.set(device, &raised.before) {
                    info!(
                        "Put the input level of the microphone {device} back to {:?}",
                        raised.before
                    );
                    true
                } else {
                    warn!("The input level of the microphone {device} couldn't be put back; it is tried again later");
                    false
                }
            }
            Some(now) => {
                info!(
                    "The input level of the microphone {device} was changed to {now:?} meanwhile; it stays"
                );
                true
            }
        }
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

impl NoteFile {
    fn remove(&self) {
        match std::fs::remove_file(&self.0) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => warn!("Can't remove the note of a raised microphone level: {error}"),
        }
    }
}

impl RaiseNote for NoteFile {
    fn load(&self) -> Vec<Raised> {
        let Ok(text) = std::fs::read_to_string(&self.0) else {
            return Vec::new();
        };
        let noted = notes_from_text(&text);
        if noted.is_empty() && !text.trim().is_empty() {
            warn!("The note of a raised microphone level doesn't read; it is dropped");
            self.remove();
        }
        noted
    }

    fn save(&self, all: &[Raised]) {
        if all.is_empty() {
            self.remove();
            return;
        }
        let temporary = self.0.with_extension("partial");
        let written = std::fs::write(&temporary, notes_text(all))
            .and_then(|()| std::fs::rename(&temporary, &self.0));
        if let Err(error) = written {
            warn!(
                "Can't note the raised microphone level ({error}); a crash would leave it raised"
            );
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
