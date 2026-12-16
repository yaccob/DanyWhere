//! DanyWhere: "Mute While Recording" (the profile value
//! `mute_while_recording`): the computer's sound is muted while a
//! dictation records and given back when it ends, also when the app quits
//! in the middle of a recording, and after a crash at the next start.
//!
//! The mute is the system's, on the output device that was the default
//! when the recording began; none of the three systems ends it with the
//! process (Core Audio's device mute, the render endpoint's mute on
//! Windows, the sink's mute of PulseAudio or PipeWire, which WirePlumber
//! even keeps across a restart). So what DanyWhere muted is noted before it
//! mutes ([`MuteNote`], a small file in the app's data folder): the device
//! and whether it was muted before. The note is gone once the sound is
//! back; one that a crash left behind is given back at the next start.
//!
//! What the person did stays: an output muted before the recording stays
//! muted, one turned on meanwhile isn't touched, and a device that is away
//! (headphones unplugged) gets its sound back once it is there again, not
//! whichever device is the default by then.
//!
//! Here is the logic, with the devices behind the port [`OutputDevices`]
//! and the note behind [`MuteNote`], so that it is tested on every system.
//! The system's side is [`system`].

use std::path::PathBuf;
use std::sync::Arc;

use log::{info, warn};

use super::note_file::{self, NoteFile};

pub mod system;

/// The system's output devices by an id of DanyWhere's own (`system`
/// says which), as "Mute While Recording" uses them.
pub trait OutputDevices: Send + Sync {
    /// The default output device now; `None` where there is none.
    fn default_output(&self) -> Option<String>;
    /// Whether `device` is muted; `None` where that can't be told: the
    /// device is away, or its mute can't be read.
    fn read(&self, device: &str) -> Option<bool>;
    /// Mutes or unmutes `device`; whether it could.
    fn set(&self, device: &str, muted: bool) -> bool;
}

/// Where a mute of DanyWhere's is noted while it lasts ([`MuteNoteFile`]).
pub trait MuteNote: Send + Sync {
    fn load(&self) -> Vec<Muted>;
    /// Writes `all` in place of what was noted; nothing left removes the
    /// note.
    fn save(&self, all: &[Muted]);
}

/// What an output was before DanyWhere muted it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Before {
    /// Muted by the person: it stays muted.
    Muted,
    Unmuted,
    /// Its mute couldn't be read: it is unmuted at the end, as it always
    /// was, so the sound is never left muted by DanyWhere.
    Unknown,
}

impl Before {
    pub fn of(read: Option<bool>) -> Self {
        match read {
            Some(true) => Self::Muted,
            Some(false) => Self::Unmuted,
            None => Self::Unknown,
        }
    }

    /// As the recorder's `MuteState::prev_muted` holds it.
    pub fn as_read(self) -> Option<bool> {
        match self {
            Self::Muted => Some(true),
            Self::Unmuted => Some(false),
            Self::Unknown => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Muted => "muted",
            Self::Unmuted => "unmuted",
            Self::Unknown => "unknown",
        }
    }

    fn of_name(name: &str) -> Option<Self> {
        match name {
            "muted" => Some(Self::Muted),
            "unmuted" => Some(Self::Unmuted),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }
}

/// An output DanyWhere muted: the device and what it was before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Muted {
    pub device: String,
    pub before: Before,
}

impl Muted {
    /// The note's entry: the device's id and the state before, nothing
    /// else.
    pub fn to_text(&self) -> String {
        format!("device={}\nbefore={}\n", self.device, self.before.name())
    }

    /// A note's entry; `None` for one that doesn't read as a whole.
    pub fn from_text(text: &str) -> Option<Self> {
        let (mut device, mut before) = (None, None);
        for (name, value) in note_file::fields(text) {
            match name {
                "device" if !value.is_empty() => device = Some(value.to_string()),
                "before" => before = Before::of_name(value),
                _ => {}
            }
        }
        Some(Self {
            device: device?,
            before: before?,
        })
    }
}

/// The mute of one recording at a time, as plain steps on the ports. The
/// recorder decides when (`MuteState`: whether its mute is on, lifted for
/// a feedback sound, ended); this decides on which device and what is
/// noted.
pub struct MuteKeeper {
    devices: Arc<dyn OutputDevices>,
    note: Arc<dyn MuteNote>,
    /// What this run muted for the recording now.
    ours: Option<Muted>,
    /// Outputs still muted by DanyWhere whose device was away or refused
    /// the unmute, by this run or one before; noted beside `ours`.
    waiting: Vec<Muted>,
    /// Whether `waiting` holds the note a run before left.
    loaded: bool,
}

impl MuteKeeper {
    pub fn new(host: &OutputMute) -> Self {
        Self {
            devices: Arc::clone(&host.devices),
            note: Arc::clone(&host.note),
            ours: None,
            waiting: Vec::new(),
            loaded: false,
        }
    }

    /// Mutes the default output for a recording that starts, noted
    /// before; what it was before. `None`: there is no output to mute.
    /// A mute of this run that lasts is kept as it is.
    pub fn mute(&mut self) -> Option<Before> {
        if let Some(ours) = &self.ours {
            return Some(ours.before);
        }
        // Outputs left muted by a run before or a device that was away:
        // back first, where they can go now.
        self.recover();
        let device = self.devices.default_output()?;
        let ours = match self.waiting.iter().position(|w| w.device == device) {
            // Still DanyWhere's mute from before: what it was before that
            // is what counts.
            Some(index) => self.waiting.remove(index),
            None => Muted {
                before: Before::of(self.devices.read(&device)),
                device,
            },
        };
        let before = ours.before;
        self.ours = Some(ours);
        // Noted before the mute, so a crash right after it leaves the note.
        self.save_note();
        if let Some(ours) = &self.ours {
            if !self.devices.set(&ours.device, true) {
                info!("The output {} couldn't be muted", ours.device);
            }
        }
        Some(before)
    }

    /// Gives the sound back for a feedback sound in the middle of the
    /// recording; the note stays, since [`put_back`](Self::put_back) mutes
    /// again.
    pub fn lift(&self) {
        if let Some(ours) = &self.ours {
            if ours.before != Before::Muted {
                self.devices.set(&ours.device, false);
            }
        }
    }

    /// Mutes again after [`lift`](Self::lift).
    pub fn put_back(&self) {
        if let Some(ours) = &self.ours {
            self.devices.set(&ours.device, true);
        }
    }

    /// The recording's mute ended. `give_back`: the sound is given back
    /// now; else it is back already (lifted for a sound). A device that is
    /// away keeps its entry in the note until it is there again.
    pub fn end(&mut self, give_back: bool) {
        let Some(ours) = self.ours.take() else {
            return;
        };
        if give_back && !self.give_back(&ours) {
            self.waiting.push(ours);
        }
        self.save_note();
    }

    /// At the start, before each mute and at the app's end: gives back
    /// what was left muted, by a run that ended without giving it back or
    /// on a device that was away, where it can go now.
    pub fn recover(&mut self) {
        if !self.loaded {
            self.loaded = true;
            let noted = self.note.load();
            if !noted.is_empty() {
                info!("An output muted by an earlier run is due back");
            }
            for muted in noted {
                if !self.waiting.contains(&muted) && self.ours.as_ref() != Some(&muted) {
                    self.waiting.push(muted);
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
            .filter(|muted| !self.give_back(muted))
            .collect();
        if self.waiting.len() != count {
            self.save_note();
        }
    }

    /// Writes what is still DanyWhere's into the note.
    fn save_note(&self) {
        let mut all = self.waiting.clone();
        all.extend(self.ours.clone());
        self.note.save(&all);
    }

    /// Gives `muted`'s sound back where the device is still muted; whether
    /// it is done with: back, muted by the person before, or turned on
    /// meanwhile. A device that is away, or refuses, isn't done with.
    fn give_back(&self, muted: &Muted) -> bool {
        let device = &muted.device;
        if muted.before == Before::Muted {
            info!("The output {device} was muted before; it stays muted");
            return true;
        }
        match self.devices.read(device) {
            Some(false) => {
                info!("The output {device} was turned on meanwhile; it stays");
                true
            }
            Some(true) => {
                if self.devices.set(device, false) {
                    info!("Gave the output {device} its sound back");
                    true
                } else {
                    warn!("The output {device} couldn't be unmuted; it is tried again later");
                    false
                }
            }
            // Its mute was never readable: unmuted blindly, as always.
            None if muted.before == Before::Unknown => {
                self.devices.set(device, false);
                true
            }
            None => {
                info!("The output {device} is away; its sound comes back once it is there again");
                false
            }
        }
    }
}

/// The ports of a recorder's output mute: the system's
/// ([`OutputMute::system`]) or a test's fakes.
#[derive(Clone)]
pub struct OutputMute {
    pub devices: Arc<dyn OutputDevices>,
    pub note: Arc<dyn MuteNote>,
}

impl OutputMute {
    /// This computer's output devices, the note in `note_file`.
    pub fn system(note_file: PathBuf) -> Self {
        Self {
            devices: Arc::new(system::SystemOutput),
            note: Arc::new(MuteNoteFile::new(note_file)),
        }
    }
}

/// The note as a file of its own (`note_file`).
pub struct MuteNoteFile(NoteFile);

impl MuteNoteFile {
    pub fn new(path: PathBuf) -> Self {
        Self(NoteFile::new(path, "a muted output"))
    }
}

impl MuteNote for MuteNoteFile {
    fn load(&self) -> Vec<Muted> {
        self.0.load(Muted::from_text)
    }

    fn save(&self, all: &[Muted]) {
        self.0
            .write(&all.iter().map(Muted::to_text).collect::<Vec<_>>());
    }
}

#[cfg(test)]
mod tests;
