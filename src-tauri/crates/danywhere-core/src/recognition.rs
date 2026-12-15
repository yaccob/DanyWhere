//! DanyWhere: which engine recognizes a recording's speech once it has
//! ended. Every model runs in the transcription worker (transcribe.cpp,
//! `danywhere_transcription::engine_supervisor`). With the setting
//! `recognition_through_sharplight` the helper `danywhere-live-host` on
//! Sharplight holds a dictation's model instead, where a row of
//! [`SHARPLIGHT_RECOGNIZES`] says it is at least as good there. Whisper has
//! a setting of its own, `whisper_through_sharplight`
//! ([`WHISPER_MODELS`]): Sharplight runs it with the same texts, its word
//! lists as the prompt included, but more slowly on the M1 Pro it was
//! measured on, and Whisper Large v3 Turbo left out part of a long
//! recording there. The first setting is on as DanyWhere comes where
//! Sharplight's recognition has run, Whisper's is off everywhere
//! ([`on_from_the_factory`]); both go when transcribe.cpp leaves the
//! package. A model file no table names, such as one of the person's own,
//! goes by its family with the same two settings ([`switch_of_file`]).
//!
//! This module decides ([`SharplightRecognition::engine_for`]), says why
//! Sharplight can't take a model now ([`Unavailable`]) and holds the port
//! for whole recordings ([`RunEngine`]), beside the port for streams
//! ([`crate::speech_engine`]): the transcription worker's `Load` and `Run`.
//! A model that streams its own text ([`OWN_STREAM_IN_HELPER`]) streams in
//! the same process while the helper holds it ([`RunEngine::begin_stream`]),
//! and the end of its stream is the recording's text.
//!
//! Only one engine holds a model at a time, so the memory a dictation needs
//! doesn't grow. The way back is silent: a model Sharplight can't take is
//! loaded by the worker as it always was, and a load or a run that fails there
//! is tried another way with the same audio, the worker last
//! ([`crate::helper_rescue`]; `danywhere_transcription::transcription`). A
//! cancel is no failure.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::helper_rescue::Failure;
use crate::speech_engine::{SpeechStream, StreamRequest, StreamSink};

mod own_files;
pub use own_files::{chosen_models, switch_of_file, FileFamily};

/// The engine that holds a dictation's model and runs its recordings. The
/// settings and a run without a window name it (`worker`, `sharplight`,
/// `server`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    /// The transcription worker (transcribe.cpp).
    Worker,
    /// The helper `danywhere-live-host` on Sharplight.
    Sharplight,
    /// A DanyWhere server the app holds a session with
    /// ([`crate::speech_server`]); this computer loads nothing meanwhile.
    Server,
}

/// The system and processor a build runs on, as `std::env::consts` names
/// them (`macos`, `aarch64`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Computer {
    pub os: &'static str,
    pub arch: &'static str,
}

impl Computer {
    /// The one this build is for.
    pub fn this() -> Self {
        Self {
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
        }
    }
}

/// One row of [`SHARPLIGHT_RECOGNIZES`]: a model of the catalog, by its
/// catalog id, on one kind of computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub model: &'static str,
    pub computer: Computer,
}

/// Where Sharplight recognizes a recording: only what was measured to be at
/// least as fast with the same texts (sidecar notes
/// `qa/2026-12-07_0138_auftrag-stufe-2-erkennung-ueber-sharplight.md` and
/// `qa/2026-12-10_2142_auftrag-sprach-helfer-auf-sharplight-1667.md`).
///
/// - Parakeet Ultra on Apple silicon: 35 to 44 % faster on Metal, 84 to
///   90 % of the worker's time on the CPU.
/// - Canary 1B v2 and Canary 180M Flash on Apple silicon (Sharplight
///   0.6.0-alpha.1667, three recordings of two minutes in English and
///   German, in DanyWhere's pieces of at most 30 s): no word lost against
///   the worker, 85 to 89 % (1B) and 75 to 80 % (180M) of its time on
///   Metal; the worker made up a name in the pauses four times with 180M.
/// - DanyWhere: Nemotron 3.5 on Apple silicon, its own stream in the helper
///   ([`OWN_STREAM_IN_HELPER`]), measured on `macrental-m6` (Apple M6,
///   Sharplight 0.6.0-alpha.1721) with 26 recordings in German and English
///   (sidecar note
///   `qa/2026-12-14_2305_auftrag-transcribe-cpp-ausbau-ergebnis-a2.md`): a
///   word error rate of 0.99 % against the worker's 1.65 %, 24 of 26 texts
///   the same and both others nearer the script, the text 30 ms after the
///   last frame against 75.5 ms (medians), no word lost at the end.
/// - DanyWhere: Parakeet Unified on Apple silicon, its own stream in the
///   helper at 1040 ms ([`OWN_STREAM_UPDATE_MS`]), measured on the same Mac
///   with the 13 English recordings against the worker (same note): a word
///   error rate of 1.83 % against 1.83 %, all 13 texts the same, no word
///   lost at the end, the preview's first word after 2.14 s of audio with
///   both (median; never later than the worker's for any recording), the
///   text 50.5 ms after the last frame against 100.5 ms (median).
/// - DanyWhere: the same five on Windows and Linux on x64, run there out of
///   a package as a person installs it (the NSIS installer on Windows Server
///   2025, the deb on Ubuntu 24.04), on the CPU of a rented machine with 16
///   vCPU (AMD EPYC), with `--transcribe-file … --engine sharplight` and
///   `--stream-file` on four recordings in German and English of 6 s to
///   2 min (sidecar note
///   `qa/2026-12-15_0140_auftrag-357c-sharplight-auf-windows-und-linux-pruefen.md`):
///   every run held by Sharplight on the CPU and right, at most 5.3 % of the
///   words wrong, a two-minute recording in 3.7 to 9.0 s on Windows and 2.8
///   to 6.6 s on Linux, Nemotron's stream ending 46 to 57 ms after the last
///   frame, and Canary's language found by the helper's identifier under
///   Auto. Measured against nothing: the user's 357 c wanted no comparison
///   with the worker, since Sharplight measured that itself.
/// - DanyWhere: the same five on Linux on ARM64, the AppImage of c6ccf91b
///   started without FUSE in the release build's Ubuntu 22.04 image, on 18
///   cores of a DGX Spark without its GPU, on the same recordings (same
///   note): 21 of 21 runs on Sharplight's CPU and right, a two-minute
///   recording in 2.1 to 4.8 s, Nemotron's stream ending 32 to 33 ms after
///   the last frame.
/// - DanyWhere: the same five on Windows on ARM64, out of the released
///   installer of 0.9.10 on GitHub's windows-11-arm (4 cores of a Cobalt
///   100, `.github/workflows/live-host-speech-check.yml` with the input
///   `app-release`, run 49452824165), here beside the worker (sidecar note
///   `qa/2026-12-15_0402_auftrag-windows-arm64-restliche-modelle-ueber-sharplight.md`):
///   an English recording of 11 s, and ten times the same one, right word
///   for word with both engines; Sharplight took 44 to 56 % of the worker's
///   time, with Canary 180M Flash 72 to 78 %. The text of their own streams
///   came 104 ms after the last frame with Nemotron 3.5 (the worker's 287
///   ms) and 824 ms with Parakeet Unified (2981 ms), one run each.
///
/// Not here, each for its reason: Whisper (slower on the M1 Pro it was
/// measured on and leaves out part of a long recording; it has a setting of
/// its own, [`WHISPER_MODELS`]), and Intel Macs, which have no helper.
pub const SHARPLIGHT_RECOGNIZES: [Row; 25] = [
    Row {
        model: "parakeet-ultra",
        computer: APPLE_SILICON,
    },
    Row {
        model: "canary-1b-v2",
        computer: APPLE_SILICON,
    },
    Row {
        model: "canary-180m-flash",
        computer: APPLE_SILICON,
    },
    Row {
        model: "nemotron-3.5-asr-streaming-0.6b",
        computer: APPLE_SILICON,
    },
    Row {
        model: "parakeet-unified-en-0.6b",
        computer: APPLE_SILICON,
    },
    Row {
        model: "parakeet-ultra",
        computer: WINDOWS_X64,
    },
    Row {
        model: "canary-1b-v2",
        computer: WINDOWS_X64,
    },
    Row {
        model: "canary-180m-flash",
        computer: WINDOWS_X64,
    },
    Row {
        model: "nemotron-3.5-asr-streaming-0.6b",
        computer: WINDOWS_X64,
    },
    Row {
        model: "parakeet-unified-en-0.6b",
        computer: WINDOWS_X64,
    },
    Row {
        model: "parakeet-ultra",
        computer: LINUX_X64,
    },
    Row {
        model: "canary-1b-v2",
        computer: LINUX_X64,
    },
    Row {
        model: "canary-180m-flash",
        computer: LINUX_X64,
    },
    Row {
        model: "nemotron-3.5-asr-streaming-0.6b",
        computer: LINUX_X64,
    },
    Row {
        model: "parakeet-unified-en-0.6b",
        computer: LINUX_X64,
    },
    Row {
        model: "parakeet-ultra",
        computer: LINUX_ARM64,
    },
    Row {
        model: "canary-1b-v2",
        computer: LINUX_ARM64,
    },
    Row {
        model: "canary-180m-flash",
        computer: LINUX_ARM64,
    },
    Row {
        model: "nemotron-3.5-asr-streaming-0.6b",
        computer: LINUX_ARM64,
    },
    Row {
        model: "parakeet-unified-en-0.6b",
        computer: LINUX_ARM64,
    },
    Row {
        model: "parakeet-ultra",
        computer: WINDOWS_ARM64,
    },
    Row {
        model: "canary-1b-v2",
        computer: WINDOWS_ARM64,
    },
    Row {
        model: "canary-180m-flash",
        computer: WINDOWS_ARM64,
    },
    Row {
        model: "nemotron-3.5-asr-streaming-0.6b",
        computer: WINDOWS_ARM64,
    },
    Row {
        model: "parakeet-unified-en-0.6b",
        computer: WINDOWS_ARM64,
    },
];

/// A Mac with Apple silicon, where the table's models were measured.
const APPLE_SILICON: Computer = Computer {
    os: "macos",
    arch: "aarch64",
};

/// Windows on x64, where the table's models ran on the CPU.
const WINDOWS_X64: Computer = Computer {
    os: "windows",
    arch: "x86_64",
};

/// Linux on x64, where the table's models ran on the CPU.
const LINUX_X64: Computer = Computer {
    os: "linux",
    arch: "x86_64",
};

/// Linux on ARM64, where the table's models ran on the CPU.
const LINUX_ARM64: Computer = Computer {
    os: "linux",
    arch: "aarch64",
};

/// Windows on ARM64, where the table's models ran on the CPU.
const WINDOWS_ARM64: Computer = Computer {
    os: "windows",
    arch: "aarch64",
};

/// Whether [`SHARPLIGHT_RECOGNIZES`] has a row for the catalog's model
/// `catalog_id` on `computer`. A model that isn't the catalog's (`None`: a
/// file the user put into the models folder) has none.
pub fn has_row(catalog_id: Option<&str>, computer: Computer) -> bool {
    catalog_id.is_some_and(|id| {
        SHARPLIGHT_RECOGNIZES
            .iter()
            .any(|row| row.model == id && row.computer == computer)
    })
}

/// The catalog's models whose own stream writes a dictation's text
/// (`danywhere_core::decode_policy::LiveDecode::Stream`), and which stream
/// in the helper too while it holds them, each by its catalog id: the
/// helper confirms the rest of a stream when it ends (`E`), as the worker's
/// `Finalize` does. Who holds them follows [`SHARPLIGHT_RECOGNIZES`] alone:
/// without a row there they stay with the worker, stream and all, unless one
/// run without a window names Sharplight for measuring (`--engine`).
/// Nemotron 3.5 and Parakeet Unified each have a row on Apple silicon and on
/// Windows and Linux, on x64 and ARM64.
pub const OWN_STREAM_IN_HELPER: [&str; 2] = [
    "parakeet-unified-en-0.6b",
    "nemotron-3.5-asr-streaming-0.6b",
];

/// Whether the catalog's model `catalog_id` streams in the helper while the
/// helper holds it ([`OWN_STREAM_IN_HELPER`]): it is loaded there with its
/// live path warm ([`LoadRequest::live`]) and prepared with it. A model
/// that isn't the catalog's (`None`) doesn't.
pub fn streams_in_helper(catalog_id: Option<&str>) -> bool {
    catalog_id.is_some_and(|id| OWN_STREAM_IN_HELPER.contains(&id))
}

/// DanyWhere: the update interval, in ms, of a model's own stream in the
/// helper where it isn't the one the helper was started with (its
/// `--update-ms`, 320 ms): each a model of [`OWN_STREAM_IN_HELPER`], by its
/// catalog id. How much new audio makes Sharplight decode, and which of a
/// streaming model's trained chunks it takes. The load of the model for
/// whole recordings asks for it (`"update_ms"`), and its preparation warms
/// the live path up at it; the live preview's process keeps its own.
///
/// - Parakeet Unified: 1040 ms. Sharplight takes the trained chunk nearest
///   the interval. Measured on `macrental-m6` (Apple M6, Sharplight
///   0.6.0-alpha.1721) with the 13 English recordings against the worker's
///   word error rate of 1.83 % (sidecar note
///   `qa/2026-12-14_2305_auftrag-transcribe-cpp-ausbau-ergebnis-a2.md`): at
///   320 ms 3.40 %, words lost at the seams of its pieces; at 480, 640 and
///   800 ms the same texts as each other, 2.09 %, one word lost in 13
///   recordings, the first word shown after 1.15 s of audio; at 960 and
///   1040 ms the worker's texts, the first word after 2.14 s as with the
///   worker.
pub const OWN_STREAM_UPDATE_MS: [(&str, u32); 1] = [("parakeet-unified-en-0.6b", 1040)];

/// The update interval of the catalog's model `catalog_id`'s own stream in
/// the helper ([`OWN_STREAM_UPDATE_MS`]); `None`: the one the helper was
/// started with. A model that isn't the catalog's (`None`) has none.
pub fn own_stream_update_ms(catalog_id: Option<&str>) -> Option<u32> {
    let id = catalog_id?;
    OWN_STREAM_UPDATE_MS
        .iter()
        .find(|(model, _)| *model == id)
        .map(|(_, ms)| *ms)
}

/// The setting that hands a model to Sharplight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    /// `recognition_through_sharplight`: the rows of
    /// [`SHARPLIGHT_RECOGNIZES`], measured to be at least as good there.
    Measured,
    /// `whisper_through_sharplight`: [`WHISPER_MODELS`], which Sharplight
    /// runs with the same texts and, measured on an M1 Pro, more slowly.
    Whisper,
}

/// Which of the two settings are on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Switches {
    /// `recognition_through_sharplight`.
    pub measured: bool,
    /// `whisper_through_sharplight`.
    pub whisper: bool,
}

impl Switches {
    /// The two settings as `settings` has them.
    pub fn stored(settings: &crate::settings::AppSettings) -> Self {
        Self {
            measured: settings.recognition_through_sharplight,
            whisper: settings.whisper_through_sharplight,
        }
    }

    /// `switch` alone.
    pub fn only(switch: Switch) -> Self {
        Self {
            measured: switch == Switch::Measured,
            whisper: switch == Switch::Whisper,
        }
    }

    /// Whether `switch` is on.
    pub fn has(self, switch: Switch) -> bool {
        match switch {
            Switch::Measured => self.measured,
            Switch::Whisper => self.whisper,
        }
    }
}

/// The Whisper models Sharplight recognizes a recording with on a switch of
/// their own, `whisper_through_sharplight` (sidecar note
/// `qa/2026-12-07_2016_auftrag-whisper-ueber-sharplight.md`): the catalog's
/// two, each by its catalog id.
///
/// Not rows of [`SHARPLIGHT_RECOGNIZES`]: on the GPU of an M1 Pro, the one
/// computer it was measured on, Sharplight takes 14 to 22 % longer for them
/// than the worker, and that table holds only what is at least as good. Who
/// switches this on takes that, to be rid of transcribe.cpp for Whisper too,
/// and with Whisper Large v3 Turbo the risk that a long dictation loses a
/// passage ([`on_from_the_factory`]).
pub const WHISPER_MODELS: [&str; 2] = ["whisper-large-v3-turbo", "whisper-small"];

/// The one kind of computer [`WHISPER_MODELS`] go to Sharplight on, or
/// `None`: every computer the helper runs on.
///
/// Whisper through Sharplight was run on Apple silicon only; on Windows and
/// Linux nobody has tried it yet, and the switch's row says so.
/// `Some(Computer { os: "macos", arch: "aarch64" })` takes the switch back to
/// where it was run.
pub const WHISPER_ONLY_ON: Option<Computer> = None;

/// The switch that hands the catalog's model `catalog_id` to Sharplight on
/// `computer`: [`Switch::Measured`] for a row of [`SHARPLIGHT_RECOGNIZES`],
/// [`Switch::Whisper`] for one of [`WHISPER_MODELS`]. `None`: the tables
/// hand it over on no switch; a file they don't name goes by its family
/// ([`switch_of_file`]).
pub fn switch_of(catalog_id: Option<&str>, computer: Computer) -> Option<Switch> {
    if has_row(catalog_id, computer) {
        return Some(Switch::Measured);
    }
    let whisper = catalog_id.is_some_and(|id| WHISPER_MODELS.contains(&id));
    let here = WHISPER_ONLY_ON.is_none_or(|only| only == computer);
    (whisper && here).then_some(Switch::Whisper)
}

/// The kinds of computer Sharplight's recognition of whole recordings has
/// run on, as a dictation in the app. A new entry needs its run on a real
/// computer of that kind; until then both settings stay off there as
/// DanyWhere comes ([`on_from_the_factory`]) and can be switched on, and
/// their rows say that nobody has tried it there.
///
/// DanyWhere: Windows and Linux, on x64 and ARM64, since the runs of the
/// user's 357 c, out of a package on the CPU (sidecar note
/// `qa/2026-12-15_0140_auftrag-357c-sharplight-auf-windows-und-linux-pruefen.md`).
pub const TRIED_ON: [Computer; 5] = [
    APPLE_SILICON,
    WINDOWS_X64,
    LINUX_X64,
    LINUX_ARM64,
    WINDOWS_ARM64,
];

/// Whether Sharplight's recognition has run on `computer` ([`TRIED_ON`]).
pub fn tried_on(computer: Computer) -> bool {
    TRIED_ON.contains(&computer)
}

/// DanyWhere: the kinds of computer of [`TRIED_ON`] that came with stage C
/// of removing transcribe.cpp (357 c). An installation there kept the old
/// factory value of `recognition_through_sharplight`, off, which is no
/// choice, so the settings switch it on once (`settings::migrations`, the
/// coordinator's A158): they are to run a week through Sharplight before
/// transcribe.cpp leaves the package, with transcribe.cpp as the fallback.
/// Not Apple silicon, where the setting was on as it came, so that "off"
/// there is a choice.
pub const TRIED_ON_SINCE_STAGE_C: [Computer; 4] =
    [WINDOWS_X64, LINUX_X64, LINUX_ARM64, WINDOWS_ARM64];

/// Whether stage C switches a stored `recognition_through_sharplight` on
/// once on `computer` ([`TRIED_ON_SINCE_STAGE_C`]).
pub fn switched_on_by_stage_c(computer: Computer) -> bool {
    TRIED_ON_SINCE_STAGE_C.contains(&computer)
}

/// Whether the setting `switch` is on as DanyWhere comes on `computer`.
///
/// - `recognition_through_sharplight`: where Sharplight's recognition has
///   run ([`TRIED_ON`]). Its table holds what is at least as good there, and
///   Parakeet Ultra kept every word of a two-minute recording.
/// - `whisper_through_sharplight`: nowhere, not where it was tried either.
///   Through Sharplight, Whisper Large v3 Turbo left out a passage of 42
///   words of that recording: of a piece DanyWhere had cut at a pause it
///   wrote the end alone (sidecar note
///   `qa/2026-12-08_0135_auftrag-whisper-ueber-sharplight-abschluss.md`,
///   run 10). It comes on once a long dictation keeps all its words.
///
/// Whoever switches one off or on has chosen; the settings keep that.
pub fn on_from_the_factory(switch: Switch, computer: Computer) -> bool {
    match switch {
        Switch::Measured => tried_on(computer),
        Switch::Whisper => false,
    }
}

/// A model the helper is prepared for ahead of any dictation: a row's, on
/// the computer it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedModel {
    /// Names the preparation's marker among the helper's.
    pub key: String,
    /// The model's id in the app (the catalog's default file of it).
    pub model_id: &'static str,
}

/// The marker's name of the catalog's model `catalog_id` among the helper's
/// preparations.
pub fn prepared_key(catalog_id: &str) -> String {
    format!("recognition-{catalog_id}")
}

/// The models of [`SHARPLIGHT_RECOGNIZES`] on `computer`, for the helper's
/// preparation in the background: Sharplight takes a model only once the
/// helper has run with it here ([`Unavailable::NotPrepared`]).
pub fn models_to_prepare(computer: Computer) -> Vec<PreparedModel> {
    SHARPLIGHT_RECOGNIZES
        .iter()
        .filter(|row| row.computer == computer)
        .filter_map(|row| {
            Some(PreparedModel {
                key: prepared_key(row.model),
                model_id: crate::catalog::app_model_id(row.model)?,
            })
        })
        .collect()
}

/// [`WHISPER_MODELS`] on `computer`, for the helper's preparation in the
/// background while the setting `whisper_through_sharplight` is on; apart
/// from [`models_to_prepare`], which waits for the other setting.
pub fn whisper_to_prepare(computer: Computer) -> Vec<PreparedModel> {
    WHISPER_MODELS
        .iter()
        .filter(|model| switch_of(Some(model), computer) == Some(Switch::Whisper))
        .filter_map(|model| {
            Some(PreparedModel {
                key: prepared_key(model),
                model_id: crate::catalog::app_model_id(model)?,
            })
        })
        .collect()
}

/// What decides the engine of one load.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    /// The settings `recognition_through_sharplight` and
    /// `whisper_through_sharplight`: each hands over the models that wait
    /// for it ([`switch_of`]).
    Settings(Switches),
    /// One run without a window names its engine (`--engine`), for
    /// measuring: neither the setting nor the table counts, nor whether
    /// Sharplight is prepared for the model.
    Forced(Engine),
}

/// Why Sharplight doesn't take a model now. The settings say so under the
/// switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Unavailable {
    /// This computer doesn't run the helper: an Intel Mac, or a processor
    /// without the instructions the helper is built for.
    NotThisComputer,
    /// This build has no helper.
    NoHelper,
    /// The model has no row for this computer ([`SHARPLIGHT_RECOGNIZES`]),
    /// and no switch that is on hands its file over by its family
    /// ([`switch_of_file`]).
    OtherModel,
    /// DanyWhere: the helper refused the model's file, on the GPU and on the
    /// CPU: one that is damaged, or laid out for another program. The worker
    /// runs it, and the app remembers that instead of asking the helper
    /// again, until the file, the helper or the system is another one.
    FileRefused,
    /// The helper hasn't run with this model on this system yet: its first
    /// start compiles for a quarter of a minute, which no dictation should
    /// wait for. A preparation in the background does it.
    NotPrepared,
    /// The helper keeps failing to start, to load or to run.
    Failing,
}

/// What Sharplight's recognition needs of the computer and the app.
pub trait RecognitionHost: Send + Sync {
    /// The computer this build runs on, for the table.
    fn computer(&self) -> Computer;
    /// Whether this computer runs the helper (not an Intel Mac, a processor
    /// with the instructions it is built for).
    fn runs_here(&self) -> bool;
    /// Whether this build has the helper.
    fn has_helper(&self) -> bool;
    /// Whether the helper has run with `model` on this system before, so
    /// that loading it takes a second and not a quarter of a minute.
    fn prepared(&self, model: &Path) -> bool;
    /// DanyWhere: what the header of the file `model` says of its family,
    /// for a file no table names ([`switch_of_file`]); `None` where it can't
    /// be read.
    fn family(&self, model: &Path) -> Option<FileFamily> {
        let _ = model;
        None
    }
    /// DanyWhere: whether the helper refused the file `model` as it is now,
    /// so that asking it again would give the same answer.
    fn refuses(&self, model: &Path) -> bool {
        let _ = model;
        false
    }
    /// DanyWhere: the helper refused the file `model` for `reason`, on the
    /// CPU too: to be remembered for this file ([`Self::refuses`]). Not for a
    /// load that took too long or a process that ended, which say nothing of
    /// the file.
    fn refused(&self, model: &Path, reason: &str) {
        let _ = (model, reason);
    }
}

/// What a model is loaded with (the worker's `Load`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadRequest {
    pub model: PathBuf,
    /// The user chose the CPU for speech recognition; else the engine takes
    /// its system's GPU, and the CPU where that has no device.
    pub cpu_only: bool,
    /// Warm the model's live path up as well: its own stream writes the
    /// text ([`streams_in_helper`], [`RunEngine::begin_stream`]). Without
    /// it the engine leaves the live path out, which only a stream needs.
    pub live: bool,
}

/// What an engine loaded a model on (the worker's `Loaded`), and what it
/// says it does with a run's wishes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Loaded {
    /// The compute backend, as the engine names it (`metal`, `cpu`).
    pub provider: String,
    /// The device's label.
    pub device: String,
    /// The engine passes a run's word lists on to the model
    /// ([`RunRequest::vocabulary`]). An engine that doesn't say so gets
    /// none: an older helper would drop them without a word.
    pub takes_vocabulary: bool,
    /// The model translates into English ([`RunRequest::translate`]), and
    /// the engine passes that wish on.
    pub translates: bool,
    /// DanyWhere: the model is to be told the language of a run
    /// ([`RunRequest::language`]) wherever the app can tell it, although the
    /// catalog says it finds the language itself: its own finding gets
    /// languages wrong (Qwen3-ASR on a Sharplight server took Chinese for
    /// English). Said by a server's map of its models
    /// (`crate::speech_model_map`); an engine that says nothing leaves the
    /// catalog's word.
    pub needs_language: bool,
}

/// What a whole recording is run with (the worker's `Run`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunRequest {
    /// The language spoken, as the model names it; `None` leaves it to the
    /// model.
    pub language: Option<String>,
    /// The word lists' terms, the most important first, for a model that
    /// takes them when it decodes (Whisper, as its prompt); empty for every
    /// other, and for an engine that doesn't take them
    /// ([`Loaded::takes_vocabulary`]).
    pub vocabulary: Vec<String>,
    /// Translate the speech into English instead of transcribing it; only
    /// for a model that does ([`Loaded::translates`]).
    pub translate: bool,
    /// Decode again what looks failed (repetitive or unlikely text), as
    /// whisper.cpp does out of the box: for Whisper, which answers audio
    /// without speech with a loop of one word otherwise.
    pub retry_failed: bool,
}

/// A whole recording's text (the worker's `Transcript`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunText {
    pub text: String,
    /// The language the model detected, when it reports one.
    pub language: Option<String>,
}

/// Why an engine didn't load a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError {
    /// How the load ended, which decides what is tried next
    /// (`crate::helper_rescue::next`).
    pub how: Failure,
    /// Why, as a sentence for the log.
    pub reason: String,
}

impl LoadError {
    /// A load that ended as `how`, for `reason`.
    pub fn new(how: Failure, reason: impl Into<String>) -> Self {
        Self {
            how,
            reason: reason.into(),
        }
    }
}

/// The engine doesn't take this model, as it says itself.
impl From<String> for LoadError {
    fn from(reason: String) -> Self {
        Self::new(Failure::Refused, reason)
    }
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

/// How a run ended without a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// [`RunEngine::cancel`] stopped it. No failure: nothing runs it again.
    Cancelled,
    /// The engine failed it or ended. The same audio is run another way
    /// (`crate::helper_rescue`).
    Failed(String),
    /// The engine didn't answer in time. The same audio is run another way,
    /// not in this engine as it was.
    TimedOut(String),
    /// The engine wasn't reached, or not any more: no session with it
    /// opened in time, or its connection went before it answered. `sent`:
    /// the audio had gone out to it by then. The worker runs the same
    /// audio. Only an engine behind a connection says this.
    Unreachable { reason: String, sent: bool },
}

/// A run whose audio is handed over while it is still being spoken
/// ([`RunEngine::begin_run`]). Dropping it before its finish drops the run:
/// the engine then runs nothing of it.
pub trait RunAhead: Send {
    /// Takes the next samples (16 kHz mono). Never waits.
    fn feed(&mut self, pcm: &[f32]);

    /// The audio is whole: waits for its text as [`RunEngine::run`] does,
    /// `limit` at most. Whoever began it still has the audio and runs it
    /// whole when this gives no text.
    fn finish(self: Box<Self>, request: &RunRequest, limit: Duration) -> Result<RunText, RunError>;
}

/// A speech engine in a process of its own that runs whole recordings.
pub trait RunEngine: Send + Sync {
    /// `Load`: starts the engine's process unless it runs, has it load the
    /// model unless it holds it, and waits until it is loaded, `limit` at
    /// most. `Err` says why it isn't: the process didn't start or ended,
    /// refused the model or didn't answer in time.
    fn load(&self, request: &LoadRequest, limit: Duration) -> Result<Loaded, LoadError>;

    /// `Run`: transcribes `pcm` (16 kHz mono) with the loaded model and
    /// waits for its text, `limit` at most. A process that ended since the
    /// load (a cancel) is started again first.
    fn run(&self, pcm: &[f32], request: &RunRequest, limit: Duration) -> Result<RunText, RunError>;

    /// Stops the run in progress by ending the process, as a cancel ends
    /// the worker; the run reports [`RunError::Cancelled`]. Nothing to stop
    /// is nothing done.
    fn cancel(&self);

    /// Lets the model go and ends the process.
    fn unload(&self);

    /// Whether the engine keeps failing wherever it runs and rests for a
    /// while: asking it now would only make a dictation wait for nothing
    /// (`crate::helper_rescue::Rest`).
    fn failing(&self) -> bool;

    /// Whether the engine rests on one device: on the CPU (`on_cpu`), or on
    /// the one it takes by itself, its system's GPU where there is one. As
    /// [`Self::failing`] for an engine that tells no devices apart.
    fn rests(&self, on_cpu: bool) -> bool {
        let _ = on_cpu;
        self.failing()
    }

    /// Forgets its failures, and a rest with them: the person changed what
    /// the engine runs on, and the next load is to try that. Nothing to
    /// forget, the default, for an engine that keeps no count.
    fn forget_failures(&self) {}

    /// A run on the model the engine holds whose audio isn't all spoken yet,
    /// `longest` samples at most: for an engine behind a connection, which
    /// then has the audio when it ends instead of getting it only then.
    /// Never waits. `None`, the default, where the engine takes a run's
    /// audio only whole.
    fn begin_run(&self, longest: usize) -> Option<Box<dyn RunAhead>> {
        let _ = longest;
        None
    }

    /// `StreamBegin` on the model the engine holds, for a model whose own
    /// stream writes the text ([`OWN_STREAM_IN_HELPER`]): `updates` gets
    /// every change of its text, and its end
    /// ([`SpeechStream::finish`](crate::speech_engine::SpeechStream::finish))
    /// gives the recording's text. Never waits: its audio is queued while
    /// the model loads. `None` when the engine holds no model or begins no
    /// stream; the default, for an engine that only runs whole recordings.
    fn begin_stream(
        &self,
        request: &StreamRequest,
        updates: StreamSink,
    ) -> Option<Box<dyn SpeechStream>> {
        let _ = (request, updates);
        None
    }
}

/// Sharplight's recognition of whole recordings: its engine, and what says
/// whether it takes a model.
pub struct SharplightRecognition {
    engine: Arc<dyn RunEngine>,
    host: Arc<dyn RecognitionHost>,
}

impl SharplightRecognition {
    /// The recognition that holds its model in `engine`, on what `host`
    /// says of the computer and the app. Nothing starts before the first
    /// model it takes.
    pub fn new(engine: Arc<dyn RunEngine>, host: Arc<dyn RecognitionHost>) -> Self {
        Self { engine, host }
    }

    /// The engine itself, for the transcription to load and run with.
    pub fn engine(&self) -> &dyn RunEngine {
        self.engine.as_ref()
    }

    /// Whether Sharplight's recognition has run on this kind of computer
    /// ([`TRIED_ON`]). Where it hasn't, the settings' rows say so: there the
    /// settings are off as they come, and who switches one on is the first
    /// to try.
    pub fn tried_here(&self) -> bool {
        tried_on(self.host.computer())
    }

    /// DanyWhere: the helper refused the model's file, on the CPU too: the
    /// worker runs it from now on ([`Unavailable::FileRefused`]), until the
    /// file, the helper or the system is another one
    /// ([`RecognitionHost::refused`]).
    pub fn file_refused(&self, model: &Path, reason: &str) {
        self.host.refused(model, reason);
    }

    /// DanyWhere: whether the helper is prepared for the file `model`
    /// ([`RecognitionHost::prepared`]), so that its load takes a second. One
    /// only Sharplight reads is loaded before that too, and may compile
    /// first.
    pub fn prepared(&self, model: &Path) -> bool {
        self.host.prepared(model)
    }

    /// Whether the transcription worker can hold the model at `model` until
    /// the helper is prepared for it. Not a file of a family only Sharplight
    /// reads ([`FileFamily::worker_runs`]); one whose header says nothing is
    /// left to the worker.
    pub fn worker_runs(&self, model: &Path) -> bool {
        self.host
            .family(model)
            .is_none_or(|family| !family.stays() || family.worker_runs())
    }

    /// Whether Sharplight takes the model at `model`, the catalog's
    /// `catalog_id`, now, were the setting `recognition_through_sharplight`
    /// on ([`Self::ready_on`] with [`Switch::Measured`]); else why not.
    ///
    /// `forced` (one run names its engine) leaves out the switches' models
    /// and the preparation: the run is there to measure what they don't
    /// admit yet.
    pub fn ready(
        &self,
        catalog_id: Option<&str>,
        model: &Path,
        forced: bool,
    ) -> Result<(), Unavailable> {
        let switches = (!forced).then_some(Switches::only(Switch::Measured));
        self.ready_with(catalog_id, model, switches)
    }

    /// Whether Sharplight takes the model at `model`, the catalog's
    /// `catalog_id`, now, were the setting `switch` on and no other; else
    /// why not. For the row of that setting: a model that waits for the
    /// other switch is another model here.
    pub fn ready_on(
        &self,
        switch: Switch,
        catalog_id: Option<&str>,
        model: &Path,
    ) -> Result<(), Unavailable> {
        self.ready_with(catalog_id, model, Some(Switches::only(switch)))
    }

    /// Whether Sharplight takes the model now with the settings `switches`
    /// on, or, without any (`None`), for a run that names its engine; else
    /// why not. Cheap, and it starts nothing: every load asks. In the order
    /// a user can do something about it: nothing on another computer or
    /// build, another model, waiting for the preparation.
    fn ready_with(
        &self,
        catalog_id: Option<&str>,
        model: &Path,
        switches: Option<Switches>,
    ) -> Result<(), Unavailable> {
        if !self.host.runs_here() {
            return Err(Unavailable::NotThisComputer);
        }
        if !self.host.has_helper() {
            return Err(Unavailable::NoHelper);
        }
        if let Some(switches) = switches {
            let waits_for = self.switch_for(catalog_id, model);
            if !waits_for.is_some_and(|switch| switches.has(switch)) {
                return Err(Unavailable::OtherModel);
            }
            if self.host.refuses(model) {
                return Err(Unavailable::FileRefused);
            }
            if !self.host.prepared(model) && self.worker_runs(model) {
                return Err(Unavailable::NotPrepared);
            }
        }
        if self.engine.failing() {
            return Err(Unavailable::Failing);
        }
        Ok(())
    }

    /// The switch that hands the model at `model` over: the tables' for a
    /// model they name ([`switch_of`]), else by what its file's header says
    /// of its family ([`switch_of_file`]).
    fn switch_for(&self, catalog_id: Option<&str>, model: &Path) -> Option<Switch> {
        let computer = self.host.computer();
        switch_of(catalog_id, computer).or_else(|| {
            let family = self.host.family(model)?;
            switch_of_file(catalog_id, &family, computer)
        })
    }

    /// Whether Sharplight would take the model now ([`Self::engine_for`])
    /// were its engine not resting after failures.
    pub fn only_rests(
        &self,
        wish: Wish,
        catalog_id: Option<&str>,
        model: &Path,
        pinned_device: bool,
    ) -> bool {
        let switches = match wish {
            Wish::Forced(Engine::Worker | Engine::Server) => return false,
            Wish::Forced(Engine::Sharplight) => None,
            Wish::Settings(switches) => Some(switches),
        };
        !pinned_device && self.ready_with(catalog_id, model, switches) == Err(Unavailable::Failing)
    }

    /// The engine that loads the model at `model`, the catalog's
    /// `catalog_id`. `pinned_device`: the load names its compute device
    /// (`--device-index`), which only the worker knows.
    ///
    /// Sharplight only where everything holds; whatever is missing leaves
    /// the load as it was without the settings.
    pub fn engine_for(
        &self,
        wish: Wish,
        catalog_id: Option<&str>,
        model: &Path,
        pinned_device: bool,
    ) -> Engine {
        let switches = match wish {
            // A run that names the server and doesn't get it is the
            // worker's: it measures the server, not Sharplight.
            Wish::Forced(Engine::Worker | Engine::Server) => return Engine::Worker,
            Wish::Forced(Engine::Sharplight) => None,
            Wish::Settings(switches) if switches == Switches::default() => return Engine::Worker,
            Wish::Settings(switches) => Some(switches),
        };
        if pinned_device {
            return Engine::Worker;
        }
        match self.ready_with(catalog_id, model, switches) {
            Ok(()) => Engine::Sharplight,
            Err(_) => Engine::Worker,
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{
        Computer, FileFamily, LoadError, LoadRequest, Loaded, RecognitionHost, RunAhead, RunEngine,
        RunError, RunRequest, RunText,
    };
    use crate::speech_engine::testing::RecordingEngine;
    use crate::speech_engine::{SpeechEngine, SpeechStream, StreamRequest, StreamSink};
    use std::collections::VecDeque;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::time::Duration;

    #[derive(Default)]
    struct Seen {
        loads: Vec<LoadRequest>,
        /// The samples and the request of every run, in order.
        runs: Vec<(usize, RunRequest)>,
        cancels: usize,
        unloads: usize,
        /// What the next loads and runs answer; without one a load
        /// succeeds and a run gives [`RecordingRuns::TEXT`].
        load_answers: VecDeque<Result<Loaded, LoadError>>,
        run_answers: VecDeque<Result<RunText, RunError>>,
        failing: bool,
        /// The devices it rests on, beside `failing`: the GPU's, the CPU's.
        rests: [bool; 2],
        /// How often its failures were to be forgotten.
        forgotten: usize,
        /// Whether it takes a run's audio while it is spoken, what it was
        /// handed so, and what the next of them answer at their finish.
        takes_runs_ahead: bool,
        ahead: Vec<AheadSeen>,
        ahead_answers: VecDeque<Result<RunText, RunError>>,
    }

    /// What became of a run whose audio came while it was spoken.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum AheadEnd {
        /// Nothing yet.
        Open,
        /// It was finished with this request.
        Finished(RunRequest),
        /// It was dropped without a finish.
        Dropped,
    }

    /// A run whose audio came while it was spoken.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct AheadSeen {
        /// The samples it was begun for at most.
        pub longest: usize,
        /// The samples it got.
        pub samples: usize,
        pub end: AheadEnd,
    }

    /// A run engine that keeps what it was asked and answers what a test
    /// told it to. Its streams are a [`RecordingEngine`]'s
    /// ([`Self::streams`]), begun on the model it holds.
    #[derive(Clone, Default)]
    pub struct RecordingRuns(Arc<Mutex<Seen>>, RecordingEngine);

    impl RecordingRuns {
        /// What a run answers unless a test said otherwise.
        pub const TEXT: &'static str = "from Sharplight";
        /// What a run answers whose audio came while it was spoken, unless a
        /// test said otherwise.
        pub const AHEAD_TEXT: &'static str = "sent while spoken";

        fn seen(&self) -> MutexGuard<'_, Seen> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// The engine of its streams: what they were begun with, what a
        /// test reports into them and what their finish gives.
        pub fn streams(&self) -> &RecordingEngine {
            &self.1
        }

        /// Every load, in order.
        pub fn loads(&self) -> Vec<LoadRequest> {
            self.seen().loads.clone()
        }

        /// The samples and the request of every run, in order.
        pub fn runs(&self) -> Vec<(usize, RunRequest)> {
            self.seen().runs.clone()
        }

        /// How often a run was cancelled.
        pub fn cancels(&self) -> usize {
            self.seen().cancels
        }

        /// How often the model was let go.
        pub fn unloads(&self) -> usize {
            self.seen().unloads
        }

        /// The next load not answered yet answers `answer`.
        pub fn answer_load(&self, answer: Result<Loaded, LoadError>) {
            self.seen().load_answers.push_back(answer);
        }

        /// The next run not answered yet answers `answer`.
        pub fn answer_run(&self, answer: Result<RunText, RunError>) {
            self.seen().run_answers.push_back(answer);
        }

        /// From now on the engine says it keeps failing.
        pub fn fail(&self) {
            self.seen().failing = true;
        }

        /// From now on the engine says it rests on the CPU (`on_cpu`) or on
        /// the GPU; or, with `rests` false, no longer.
        pub fn rest(&self, on_cpu: bool, rests: bool) {
            self.seen().rests[usize::from(on_cpu)] = rests;
        }

        /// How often the engine was told to forget its failures.
        pub fn forgotten(&self) -> usize {
            self.seen().forgotten
        }

        /// From now on the engine takes a run's audio while it is spoken.
        pub fn take_runs_ahead(&self) {
            self.seen().takes_runs_ahead = true;
        }

        /// Every run whose audio came while it was spoken, in order.
        pub fn ahead(&self) -> Vec<AheadSeen> {
            self.seen().ahead.clone()
        }

        /// The next finish of such a run not answered yet answers `answer`.
        pub fn answer_ahead(&self, answer: Result<RunText, RunError>) {
            self.seen().ahead_answers.push_back(answer);
        }
    }

    /// One of a [`RecordingRuns`]' runs whose audio comes while it is
    /// spoken, by its place among them.
    struct RecordingAhead(RecordingRuns, usize);

    impl RunAhead for RecordingAhead {
        fn feed(&mut self, pcm: &[f32]) {
            self.0.seen().ahead[self.1].samples += pcm.len();
        }

        fn finish(
            self: Box<Self>,
            request: &RunRequest,
            _limit: Duration,
        ) -> Result<RunText, RunError> {
            let mut seen = self.0.seen();
            seen.ahead[self.1].end = AheadEnd::Finished(request.clone());
            seen.ahead_answers.pop_front().unwrap_or_else(|| {
                Ok(RunText {
                    text: RecordingRuns::AHEAD_TEXT.to_string(),
                    language: None,
                })
            })
        }
    }

    impl Drop for RecordingAhead {
        fn drop(&mut self) {
            let mut seen = self.0.seen();
            if seen.ahead[self.1].end == AheadEnd::Open {
                seen.ahead[self.1].end = AheadEnd::Dropped;
            }
        }
    }

    impl RunEngine for RecordingRuns {
        fn load(&self, request: &LoadRequest, _limit: Duration) -> Result<Loaded, LoadError> {
            let mut seen = self.seen();
            seen.loads.push(request.clone());
            seen.load_answers.pop_front().unwrap_or_else(|| {
                // As an older helper answers: it says nothing of word lists
                // or translating.
                Ok(Loaded {
                    provider: "fake".to_string(),
                    device: "a test".to_string(),
                    ..Default::default()
                })
            })
        }

        fn run(
            &self,
            pcm: &[f32],
            request: &RunRequest,
            _limit: Duration,
        ) -> Result<RunText, RunError> {
            let mut seen = self.seen();
            seen.runs.push((pcm.len(), request.clone()));
            seen.run_answers.pop_front().unwrap_or_else(|| {
                Ok(RunText {
                    text: Self::TEXT.to_string(),
                    language: None,
                })
            })
        }

        fn cancel(&self) {
            self.seen().cancels += 1;
        }

        fn unload(&self) {
            self.seen().unloads += 1;
        }

        fn failing(&self) -> bool {
            let seen = self.seen();
            seen.failing || seen.rests == [true, true]
        }

        fn rests(&self, on_cpu: bool) -> bool {
            let seen = self.seen();
            seen.failing || seen.rests[usize::from(on_cpu)]
        }

        fn forget_failures(&self) {
            let mut seen = self.seen();
            seen.forgotten += 1;
            seen.failing = false;
            seen.rests = [false, false];
        }

        fn begin_run(&self, longest: usize) -> Option<Box<dyn RunAhead>> {
            let mut seen = self.seen();
            if !seen.takes_runs_ahead {
                return None;
            }
            seen.ahead.push(AheadSeen {
                longest,
                samples: 0,
                end: AheadEnd::Open,
            });
            Some(Box::new(RecordingAhead(self.clone(), seen.ahead.len() - 1)))
        }

        fn begin_stream(
            &self,
            request: &StreamRequest,
            updates: StreamSink,
        ) -> Option<Box<dyn SpeechStream>> {
            self.1.begin_stream(request, updates)
        }
    }

    struct Facts {
        computer: Computer,
        runs_here: bool,
        has_helper: bool,
        prepared: bool,
        family: Option<FileFamily>,
        refused: Vec<(PathBuf, String)>,
    }

    /// A computer and an app with everything Sharplight's recognition
    /// needs, an Apple silicon Mac, until a test takes something away.
    #[derive(Clone)]
    pub struct FakeHost(Arc<Mutex<Facts>>);

    impl Default for FakeHost {
        fn default() -> Self {
            Self(Arc::new(Mutex::new(Facts {
                computer: Computer {
                    os: "macos",
                    arch: "aarch64",
                },
                runs_here: true,
                has_helper: true,
                prepared: true,
                family: None,
                refused: Vec::new(),
            })))
        }
    }

    impl FakeHost {
        fn facts(&self) -> MutexGuard<'_, Facts> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// The build is for `os` on `arch`.
        pub fn on(&self, os: &'static str, arch: &'static str) {
            self.facts().computer = Computer { os, arch };
        }

        /// This computer doesn't run the helper.
        pub fn on_another_computer(&self) {
            self.facts().runs_here = false;
        }

        /// This build has no helper.
        pub fn without_helper(&self) {
            self.facts().has_helper = false;
        }

        /// The helper hasn't run with the model here yet.
        pub fn not_prepared(&self) {
            self.facts().prepared = false;
        }

        /// The preparation has run.
        pub fn prepared_now(&self) {
            self.facts().prepared = true;
        }

        /// Every model file's header says this of its family.
        pub fn of_family(&self, family: FileFamily) {
            self.facts().family = Some(family);
        }

        /// The files the helper refused, each with the reason, in order.
        pub fn refusals(&self) -> Vec<(PathBuf, String)> {
            self.facts().refused.clone()
        }
    }

    impl RecognitionHost for FakeHost {
        fn computer(&self) -> Computer {
            self.facts().computer
        }

        fn runs_here(&self) -> bool {
            self.facts().runs_here
        }

        fn has_helper(&self) -> bool {
            self.facts().has_helper
        }

        fn prepared(&self, _model: &Path) -> bool {
            self.facts().prepared
        }

        fn family(&self, _model: &Path) -> Option<FileFamily> {
            self.facts().family.clone()
        }

        fn refuses(&self, model: &Path) -> bool {
            self.facts().refused.iter().any(|(file, _)| file == model)
        }

        fn refused(&self, model: &Path, reason: &str) {
            self.facts()
                .refused
                .push((model.to_path_buf(), reason.to_string()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{FakeHost, RecordingRuns};
    use super::*;

    const ULTRA: Option<&str> = Some("parakeet-ultra");
    const MODEL: &str = "/models/parakeet-ultra-Q8_0.gguf";
    const CANARY: Option<&str> = Some("canary-1b-v2");
    const CANARY_FLASH: Option<&str> = Some("canary-180m-flash");
    const TURBO: Option<&str> = Some("whisper-large-v3-turbo");
    const SMALL: Option<&str> = Some("whisper-small");

    /// The settings, by the switches that are on.
    const NEITHER: Wish = Wish::Settings(Switches {
        measured: false,
        whisper: false,
    });
    const MEASURED: Wish = Wish::Settings(Switches {
        measured: true,
        whisper: false,
    });
    const WHISPER: Wish = Wish::Settings(Switches {
        measured: false,
        whisper: true,
    });
    const BOTH: Wish = Wish::Settings(Switches {
        measured: true,
        whisper: true,
    });

    /// The kinds of computer Sharplight's recognition has run on, as
    /// [`TRIED_ON`] is to say: Apple silicon, then Windows and Linux on x64
    /// and ARM64 (sidecar notes
    /// `qa/2026-12-15_0140_auftrag-357c-sharplight-auf-windows-und-linux-pruefen.md`
    /// and, for the whole table on Windows on ARM64,
    /// `qa/2026-12-15_0402_auftrag-windows-arm64-restliche-modelle-ueber-sharplight.md`).
    const TRIED: [(&str, &str); 5] = [
        ("macos", "aarch64"),
        ("windows", "x86_64"),
        ("linux", "x86_64"),
        ("linux", "aarch64"),
        ("windows", "aarch64"),
    ];

    /// The models of the table's rows on each kind of computer of [`TRIED`].
    const TABLES_MODELS: [&str; 5] = [
        "parakeet-ultra",
        "canary-1b-v2",
        "canary-180m-flash",
        "nemotron-3.5-asr-streaming-0.6b",
        "parakeet-unified-en-0.6b",
    ];

    /// Every kind of computer DanyWhere is built for.
    const COMPUTERS: [(&str, &str); 6] = [
        ("macos", "aarch64"),
        ("macos", "x86_64"),
        ("windows", "x86_64"),
        ("windows", "aarch64"),
        ("linux", "x86_64"),
        ("linux", "aarch64"),
    ];

    fn recognition() -> (SharplightRecognition, RecordingRuns, FakeHost) {
        let engine = RecordingRuns::default();
        let host = FakeHost::default();
        let recognition =
            SharplightRecognition::new(Arc::new(engine.clone()), Arc::new(host.clone()));
        (recognition, engine, host)
    }

    fn engine_for(recognition: &SharplightRecognition, wish: Wish, model: Option<&str>) -> Engine {
        recognition.engine_for(wish, model, Path::new(MODEL), false)
    }

    #[test]
    fn the_table_holds_only_what_was_measured() {
        // A new row needs its measurement: this test is the place that
        // asks for it.
        let apple = Computer {
            os: "macos",
            arch: "aarch64",
        };
        assert_eq!(
            SHARPLIGHT_RECOGNIZES.to_vec(),
            vec![
                Row {
                    model: "parakeet-ultra",
                    computer: apple,
                },
                Row {
                    model: "canary-1b-v2",
                    computer: apple,
                },
                Row {
                    model: "canary-180m-flash",
                    computer: apple,
                },
                // DanyWhere: its own stream through the helper, measured on
                // an Apple M6 (sidecar note
                // `qa/2026-12-14_2305_auftrag-transcribe-cpp-ausbau-ergebnis-a2.md`).
                Row {
                    model: "nemotron-3.5-asr-streaming-0.6b",
                    computer: apple,
                },
                // DanyWhere: its own stream through the helper at its own
                // update interval, 1040 ms, measured on the same Mac.
                Row {
                    model: "parakeet-unified-en-0.6b",
                    computer: apple,
                },
            ]
            .into_iter()
            // DanyWhere: the same five on Windows and Linux on x64, run there
            // out of a package on the CPU, each with a sensible text (sidecar
            // note
            // `qa/2026-12-15_0140_auftrag-357c-sharplight-auf-windows-und-linux-pruefen.md`).
            .chain(
                [
                    ("windows", "x86_64"),
                    ("linux", "x86_64"),
                    ("linux", "aarch64"),
                    // DanyWhere: out of the released 0.9.10 on GitHub's
                    // windows-11-arm, beside the worker (sidecar note
                    // `qa/2026-12-15_0402_auftrag-windows-arm64-restliche-modelle-ueber-sharplight.md`).
                    ("windows", "aarch64"),
                ]
                .into_iter()
                .flat_map(|(os, arch)| {
                    TABLES_MODELS.into_iter().map(move |model| Row {
                        model,
                        computer: Computer { os, arch },
                    })
                })
            )
            .collect::<Vec<_>>()
        );
    }

    #[test]
    fn with_the_setting_sharplight_takes_the_own_streams_where_they_ran_and_nowhere_else() {
        for model in [
            Some("nemotron-3.5-asr-streaming-0.6b"),
            Some("parakeet-unified-en-0.6b"),
        ] {
            for (os, arch) in COMPUTERS {
                let (recognition, engine, host) = recognition();
                host.on(os, arch);
                let tried = TRIED.contains(&(os, arch));
                assert_eq!(
                    engine_for(&recognition, MEASURED, model),
                    if tried {
                        Engine::Sharplight
                    } else {
                        Engine::Worker
                    },
                    "{model:?} {os} {arch}"
                );
                assert_eq!(
                    switch_of(model, Computer { os, arch }),
                    tried.then_some(Switch::Measured),
                    "{model:?} {os} {arch}"
                );
                // Without the setting it stays with the worker everywhere.
                assert_eq!(
                    engine_for(&recognition, NEITHER, model),
                    Engine::Worker,
                    "{model:?} {os} {arch}"
                );
                assert!(engine.loads().is_empty());
            }
        }
    }

    #[test]
    fn with_the_setting_sharplight_takes_canary_on_its_computer() {
        let (recognition, engine, _host) = recognition();
        for model in [CANARY, CANARY_FLASH] {
            assert_eq!(
                engine_for(&recognition, MEASURED, model),
                Engine::Sharplight,
                "{model:?}"
            );
            assert_eq!(
                recognition.ready(model, Path::new(MODEL), false),
                Ok(()),
                "{model:?}"
            );
            assert_eq!(
                engine_for(&recognition, NEITHER, model),
                Engine::Worker,
                "{model:?}"
            );
        }
        assert!(engine.loads().is_empty());
    }

    #[test]
    fn with_the_setting_sharplight_takes_a_model_of_the_table_on_its_computer() {
        let (recognition, engine, _host) = recognition();
        assert_eq!(
            engine_for(&recognition, MEASURED, ULTRA),
            Engine::Sharplight
        );
        assert_eq!(recognition.ready(ULTRA, Path::new(MODEL), false), Ok(()));
        // Asking starts nothing.
        assert!(engine.loads().is_empty());
    }

    #[test]
    fn without_the_setting_every_model_stays_with_the_worker() {
        let (recognition, engine, _host) = recognition();
        assert_eq!(engine_for(&recognition, NEITHER, ULTRA), Engine::Worker);
        assert!(engine.loads().is_empty());
    }

    #[test]
    fn a_model_without_a_row_stays_with_the_worker() {
        // A model of the catalog's that isn't Whisper and has no row: every
        // model DanyWhere offers for download has one on Apple silicon, or
        // Whisper's switch.
        const OTHER: &str = "parakeet-tdt-0.6b-v3";
        assert!(
            crate::catalog::app_model_id(OTHER).is_some(),
            "{OTHER} is the catalog's"
        );
        let (recognition, _engine, _host) = recognition();
        for model in [
            Some(OTHER),
            Some("whisper-large-v3-turbo"),
            Some("whisper-small"),
            // A file of the user's own, which the catalog doesn't know.
            None,
        ] {
            assert_eq!(
                engine_for(&recognition, MEASURED, model),
                Engine::Worker,
                "{model:?}"
            );
            assert_eq!(
                recognition.ready(model, Path::new(MODEL), false),
                Err(Unavailable::OtherModel),
                "{model:?}"
            );
        }
    }

    #[test]
    fn on_another_system_the_tables_model_stays_with_the_worker() {
        // An Intel Mac: every other kind of computer has the table's rows.
        for model in TABLES_MODELS {
            let (recognition, _engine, host) = recognition();
            host.on("macos", "x86_64");
            assert_eq!(
                engine_for(&recognition, MEASURED, Some(model)),
                Engine::Worker,
                "{model}"
            );
        }
    }

    #[test]
    fn on_windows_and_linux_the_setting_hands_the_tables_models_to_sharplight() {
        for (os, arch) in TRIED.into_iter().filter(|(os, _)| *os != "macos") {
            for model in TABLES_MODELS {
                let (recognition, engine, host) = recognition();
                host.on(os, arch);
                assert_eq!(
                    engine_for(&recognition, MEASURED, Some(model)),
                    Engine::Sharplight,
                    "{model} {os} {arch}"
                );
                assert_eq!(
                    engine_for(&recognition, NEITHER, Some(model)),
                    Engine::Worker,
                    "{model} {os} {arch}"
                );
                assert!(engine.loads().is_empty());
            }
            // Whisper stays with its own switch, off as it comes.
            for whisper in [TURBO, SMALL] {
                let (recognition, _engine, host) = recognition();
                host.on(os, arch);
                assert_eq!(
                    engine_for(&recognition, MEASURED, whisper),
                    Engine::Worker,
                    "{whisper:?} {os} {arch}"
                );
            }
        }
    }

    #[test]
    fn what_is_missing_is_said_first_what_the_user_cannot_change() {
        let (recognition, engine, host) = recognition();
        let ready = |model: Option<&str>| recognition.ready(model, Path::new(MODEL), false);

        engine.fail();
        assert_eq!(ready(ULTRA), Err(Unavailable::Failing));
        host.not_prepared();
        assert_eq!(ready(ULTRA), Err(Unavailable::NotPrepared));
        assert_eq!(ready(Some("whisper-small")), Err(Unavailable::OtherModel));
        host.without_helper();
        assert_eq!(ready(Some("whisper-small")), Err(Unavailable::NoHelper));
        host.on_another_computer();
        assert_eq!(ready(ULTRA), Err(Unavailable::NotThisComputer));
        // Whatever is missing, the model is loaded as without the setting.
        assert_eq!(engine_for(&recognition, MEASURED, ULTRA), Engine::Worker);
    }

    #[test]
    fn once_prepared_sharplight_takes_the_model() {
        let (recognition, _engine, host) = recognition();
        host.not_prepared();
        assert_eq!(engine_for(&recognition, MEASURED, ULTRA), Engine::Worker);
        host.prepared_now();
        assert_eq!(
            engine_for(&recognition, MEASURED, ULTRA),
            Engine::Sharplight
        );
    }

    #[test]
    fn a_load_that_names_its_device_stays_with_the_worker() {
        let (recognition, _engine, _host) = recognition();
        assert_eq!(
            recognition.engine_for(MEASURED, ULTRA, Path::new(MODEL), true),
            Engine::Worker
        );
        assert_eq!(
            recognition.engine_for(
                Wish::Forced(Engine::Sharplight),
                ULTRA,
                Path::new(MODEL),
                true
            ),
            Engine::Worker
        );
    }

    #[test]
    fn a_run_that_names_sharplight_gets_it_for_any_model_prepared_or_not() {
        let (recognition, _engine, host) = recognition();
        host.not_prepared();
        for model in [Some("canary-1b-v2"), ULTRA, None] {
            assert_eq!(
                engine_for(&recognition, Wish::Forced(Engine::Sharplight), model),
                Engine::Sharplight,
                "{model:?}"
            );
        }
    }

    #[test]
    fn a_run_that_names_sharplight_still_needs_a_helper_that_runs_here() {
        let (recognition, engine, host) = recognition();
        engine.fail();
        assert_eq!(
            engine_for(&recognition, Wish::Forced(Engine::Sharplight), ULTRA),
            Engine::Worker
        );
        let (recognition, _engine, host_without) = self::recognition();
        host_without.without_helper();
        assert_eq!(
            engine_for(&recognition, Wish::Forced(Engine::Sharplight), ULTRA),
            Engine::Worker
        );
        drop(host);
    }

    #[test]
    fn a_run_that_names_the_worker_gets_it_whatever_the_table_says() {
        let (recognition, _engine, _host) = recognition();
        assert_eq!(
            engine_for(&recognition, Wish::Forced(Engine::Worker), ULTRA),
            Engine::Worker
        );
    }

    #[test]
    fn a_run_that_names_the_server_is_none_of_sharplights() {
        let (recognition, engine, _host) = recognition();
        assert_eq!(
            engine_for(&recognition, Wish::Forced(Engine::Server), ULTRA),
            Engine::Worker
        );
        assert!(engine.loads().is_empty());
    }

    #[test]
    fn whisper_goes_to_sharplight_on_a_switch_of_its_own() {
        let (recognition, engine, _host) = recognition();
        let ready_on = |switch, model| recognition.ready_on(switch, model, Path::new(MODEL));
        for whisper in [TURBO, SMALL] {
            assert_eq!(
                engine_for(&recognition, WHISPER, whisper),
                Engine::Sharplight,
                "{whisper:?}"
            );
            assert_eq!(ready_on(Switch::Whisper, whisper), Ok(()), "{whisper:?}");
            // The other switch alone leaves Whisper where it was.
            assert_eq!(
                engine_for(&recognition, MEASURED, whisper),
                Engine::Worker,
                "{whisper:?}"
            );
            assert_eq!(
                ready_on(Switch::Measured, whisper),
                Err(Unavailable::OtherModel),
                "{whisper:?}"
            );
        }
        // Whisper's switch alone leaves the table's model where it was.
        assert_eq!(engine_for(&recognition, WHISPER, ULTRA), Engine::Worker);
        assert_eq!(
            ready_on(Switch::Whisper, ULTRA),
            Err(Unavailable::OtherModel)
        );
        assert_eq!(ready_on(Switch::Measured, ULTRA), Ok(()));
        // With both on each model goes by its own.
        for model in [ULTRA, TURBO, SMALL] {
            assert_eq!(
                engine_for(&recognition, BOTH, model),
                Engine::Sharplight,
                "{model:?}"
            );
        }
        // Asking starts nothing.
        assert!(engine.loads().is_empty());
    }

    #[test]
    fn only_the_catalogs_two_whisper_models_wait_for_whispers_switch() {
        assert_eq!(WHISPER_MODELS, ["whisper-large-v3-turbo", "whisper-small"]);
        let (recognition, _engine, _host) = recognition();
        for model in [
            Some("parakeet-unified-en-0.6b"),
            Some("canary-1b-v2"),
            Some("canary-180m-flash"),
            Some("nemotron-3.5-asr-streaming-0.6b"),
            // A Whisper file of the user's own, or an old one from before
            // the catalog: no model of the catalog's.
            None,
        ] {
            // Whisper's switch alone: the other switch has a table, which
            // names Canary.
            assert_eq!(
                engine_for(&recognition, WHISPER, model),
                Engine::Worker,
                "{model:?}"
            );
            assert_eq!(
                recognition.ready_on(Switch::Whisper, model, Path::new(MODEL)),
                Err(Unavailable::OtherModel),
                "{model:?}"
            );
        }
    }

    #[test]
    fn whisper_goes_to_sharplight_wherever_the_helper_runs() {
        // Run on Apple silicon only; on Windows and Linux nobody has tried
        // it. Naming a computer here takes the switch back to where it was
        // run, and this test is the place that asks why.
        assert_eq!(WHISPER_ONLY_ON, None);
        for (os, arch) in COMPUTERS {
            let (recognition, _engine, host) = recognition();
            host.on(os, arch);
            assert_eq!(
                engine_for(&recognition, WHISPER, TURBO),
                Engine::Sharplight,
                "{os} {arch}"
            );
            assert_eq!(
                switch_of(SMALL, Computer { os, arch }),
                Some(Switch::Whisper),
                "{os} {arch}"
            );
            // The table's model stays where the table says.
            assert_eq!(
                switch_of(ULTRA, Computer { os, arch }),
                TRIED.contains(&(os, arch)).then_some(Switch::Measured),
                "{os} {arch}"
            );
        }
        // Not on a computer that doesn't run the helper (an Intel Mac).
        let (recognition, _engine, host) = recognition();
        host.on("macos", "x86_64");
        host.on_another_computer();
        assert_eq!(engine_for(&recognition, WHISPER, TURBO), Engine::Worker);
    }

    #[test]
    fn what_whisper_is_missing_is_said_in_the_same_order() {
        let (recognition, engine, host) = recognition();
        let ready = || recognition.ready_on(Switch::Whisper, TURBO, Path::new(MODEL));

        engine.fail();
        assert_eq!(ready(), Err(Unavailable::Failing));
        host.not_prepared();
        assert_eq!(ready(), Err(Unavailable::NotPrepared));
        host.without_helper();
        assert_eq!(ready(), Err(Unavailable::NoHelper));
        host.on_another_computer();
        assert_eq!(ready(), Err(Unavailable::NotThisComputer));
        // Whatever is missing, the model is loaded as without the setting.
        assert_eq!(engine_for(&recognition, WHISPER, TURBO), Engine::Worker);
    }

    #[test]
    fn whisper_waits_for_its_preparation_and_a_named_device_keeps_it_with_the_worker() {
        let (recognition, _engine, host) = recognition();
        host.not_prepared();
        assert_eq!(engine_for(&recognition, WHISPER, TURBO), Engine::Worker);
        host.prepared_now();
        assert_eq!(engine_for(&recognition, WHISPER, TURBO), Engine::Sharplight);
        assert_eq!(
            recognition.engine_for(WHISPER, TURBO, Path::new(MODEL), true),
            Engine::Worker
        );
    }

    #[test]
    fn whispers_models_are_prepared_wherever_the_helper_runs_apart_from_the_tables() {
        let whisper = vec![
            PreparedModel {
                key: "recognition-whisper-large-v3-turbo".to_string(),
                model_id:
                    "handy-computer/whisper-large-v3-turbo-gguf/whisper-large-v3-turbo-Q8_0.gguf",
            },
            PreparedModel {
                key: "recognition-whisper-small".to_string(),
                model_id: "handy-computer/whisper-small-gguf/whisper-small-Q8_0.gguf",
            },
        ];
        for (os, arch) in COMPUTERS {
            assert_eq!(
                whisper_to_prepare(Computer { os, arch }),
                whisper,
                "{os} {arch}"
            );
        }
        // The table's models wait for the other setting, and stay apart.
        let apple = Computer {
            os: "macos",
            arch: "aarch64",
        };
        assert!(models_to_prepare(apple)
            .iter()
            .all(|model| !whisper.contains(model)));
    }

    #[test]
    fn the_tables_setting_is_on_as_it_comes_where_sharplight_has_run_and_whispers_nowhere() {
        // A new entry needs its run on a real computer of that kind: this
        // test is the place that asks for it.
        assert_eq!(
            TRIED_ON.to_vec(),
            TRIED.map(|(os, arch)| Computer { os, arch }).to_vec()
        );
        for (os, arch) in COMPUTERS {
            let computer = Computer { os, arch };
            let tried = TRIED.contains(&(os, arch));
            assert_eq!(tried_on(computer), tried, "{os} {arch}");
            assert_eq!(
                on_from_the_factory(Switch::Measured, computer),
                tried,
                "{os} {arch}"
            );
            // Not where it was tried either: there Whisper Large v3 Turbo
            // left out a passage of a two-minute recording through
            // Sharplight. Whisper's setting comes on only once a long
            // dictation keeps all its words.
            assert!(
                !on_from_the_factory(Switch::Whisper, computer),
                "{os} {arch}"
            );
        }
    }

    #[test]
    fn the_recognition_says_whether_it_has_run_on_its_kind_of_computer() {
        for (os, arch) in COMPUTERS {
            let (recognition, _engine, host) = recognition();
            host.on(os, arch);
            assert_eq!(
                recognition.tried_here(),
                TRIED.contains(&(os, arch)),
                "{os} {arch}"
            );
        }
    }

    #[test]
    fn the_switches_are_the_two_settings_each_by_itself() {
        // Whatever this computer's factory values are.
        let mut settings = crate::settings::get_default_settings();
        settings.recognition_through_sharplight = false;
        settings.whisper_through_sharplight = false;
        assert_eq!(Switches::stored(&settings), Switches::default());
        settings.whisper_through_sharplight = true;
        assert_eq!(Switches::stored(&settings), Switches::only(Switch::Whisper));
        settings.recognition_through_sharplight = true;
        assert_eq!(
            Switches::stored(&settings),
            Switches {
                measured: true,
                whisper: true
            }
        );
        settings.whisper_through_sharplight = false;
        assert_eq!(
            Switches::stored(&settings),
            Switches::only(Switch::Measured)
        );
    }

    #[test]
    fn a_switch_is_on_alone_or_among_the_two() {
        let whisper = Switches::only(Switch::Whisper);
        assert!(whisper.has(Switch::Whisper));
        assert!(!whisper.has(Switch::Measured));
        let measured = Switches::only(Switch::Measured);
        assert!(measured.has(Switch::Measured));
        assert!(!measured.has(Switch::Whisper));
        let neither = Switches::default();
        assert!(!neither.has(Switch::Measured) && !neither.has(Switch::Whisper));
    }

    #[test]
    fn the_engine_is_named_in_snake_case() {
        let named = |engine: Engine| serde_json::to_value(engine).unwrap();
        assert_eq!(named(Engine::Worker), "worker");
        assert_eq!(named(Engine::Sharplight), "sharplight");
        assert_eq!(named(Engine::Server), "server");
        assert_eq!(
            serde_json::from_str::<Engine>("\"sharplight\"").ok(),
            Some(Engine::Sharplight)
        );
    }

    #[test]
    fn the_tables_models_are_prepared_on_their_computer_only() {
        let prepared = vec![
            PreparedModel {
                key: "recognition-parakeet-ultra".to_string(),
                model_id: "handy-computer/parakeet-ultra-gguf/parakeet-ultra-Q8_0.gguf",
            },
            PreparedModel {
                key: "recognition-canary-1b-v2".to_string(),
                model_id: "handy-computer/canary-1b-v2-gguf/canary-1b-v2-Q8_0.gguf",
            },
            PreparedModel {
                key: "recognition-canary-180m-flash".to_string(),
                model_id: "handy-computer/canary-180m-flash-gguf/canary-180m-flash-Q8_0.gguf",
            },
            // DanyWhere: prepared with its live path, which the app
            // knows by `streams_in_helper`.
            PreparedModel {
                key: "recognition-nemotron-3.5-asr-streaming-0.6b".to_string(),
                model_id: "handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf",
            },
            // DanyWhere: prepared with its live path at its own update
            // interval (`own_stream_update_ms`).
            PreparedModel {
                key: "recognition-parakeet-unified-en-0.6b".to_string(),
                model_id: "handy-computer/parakeet-unified-en-0.6b-gguf/parakeet-unified-en-0.6b-Q8_0.gguf",
            },
        ];
        // The same five wherever the table has its rows.
        for (os, arch) in TRIED {
            assert_eq!(
                models_to_prepare(Computer { os, arch }),
                prepared,
                "{os} {arch}"
            );
        }
        // Nothing on an Intel Mac.
        assert_eq!(
            models_to_prepare(Computer {
                os: "macos",
                arch: "x86_64"
            }),
            Vec::new()
        );
        // One marker per model: the key names it.
        assert_eq!(prepared_key("parakeet-ultra"), "recognition-parakeet-ultra");
    }

    #[test]
    fn the_reason_goes_to_the_frontend_in_snake_case() {
        let named = |reason: Unavailable| serde_json::to_value(reason).unwrap();
        assert_eq!(named(Unavailable::NotThisComputer), "not_this_computer");
        assert_eq!(named(Unavailable::NoHelper), "no_helper");
        assert_eq!(named(Unavailable::OtherModel), "other_model");
        assert_eq!(named(Unavailable::NotPrepared), "not_prepared");
        assert_eq!(named(Unavailable::Failing), "failing");
    }

    #[test]
    fn the_recording_engine_keeps_what_it_was_asked_and_answers_as_told() {
        let engine = RecordingRuns::default();
        let load = LoadRequest {
            model: PathBuf::from(MODEL),
            cpu_only: false,
            live: false,
        };
        let limit = Duration::from_secs(1);
        let refused = LoadError::from("no device".to_string());
        engine.answer_load(Err(refused.clone()));
        assert_eq!(engine.load(&load, limit), Err(refused));
        assert!(engine.load(&load, limit).is_ok());

        let german = RunRequest {
            language: Some("de".to_string()),
            vocabulary: vec!["Okonkwo".to_string(), "Brehmer".to_string()],
            translate: true,
            retry_failed: true,
        };
        engine.answer_run(Err(RunError::Failed("it ended".to_string())));
        assert_eq!(
            engine.run(&[0.0; 320], &german, limit),
            Err(RunError::Failed("it ended".to_string()))
        );
        assert_eq!(
            engine.run(&[0.0; 160], &RunRequest::default(), limit),
            Ok(RunText {
                text: RecordingRuns::TEXT.to_string(),
                language: None
            })
        );
        engine.cancel();
        engine.unload();

        assert_eq!(engine.loads(), vec![load.clone(), load]);
        assert_eq!(
            engine.runs(),
            vec![(320, german), (160, RunRequest::default())]
        );
        assert_eq!(engine.cancels(), 1);
        assert_eq!(engine.unloads(), 1);
    }

    #[test]
    fn the_two_models_whose_own_stream_writes_the_text_stream_in_the_helper_too() {
        for model in [
            "parakeet-unified-en-0.6b",
            "nemotron-3.5-asr-streaming-0.6b",
        ] {
            assert!(streams_in_helper(Some(model)), "{model}");
            assert!(
                crate::catalog::app_model_id(model).is_some(),
                "{model} is the catalog's"
            );
        }
        // Models that don't stream, and a file that isn't the catalog's.
        for model in [ULTRA, CANARY, TURBO, None] {
            assert!(!streams_in_helper(model), "{model:?}");
        }
        // Who holds them is the table's to say: both streams there were
        // measured to be at least as good as the worker's on Apple silicon,
        // Parakeet Unified's at its own update interval, and both streamed
        // their text through the helper on Windows and Linux.
        for (os, arch) in TRIED {
            for model in OWN_STREAM_IN_HELPER {
                assert!(
                    has_row(Some(model), Computer { os, arch }),
                    "{model} {os} {arch}"
                );
            }
        }
    }

    #[test]
    fn a_models_own_stream_in_the_helper_has_an_update_interval_of_its_own_where_one_was_measured()
    {
        // A new entry needs its measurement: this test is the place that
        // asks for it.
        assert_eq!(
            OWN_STREAM_UPDATE_MS.to_vec(),
            vec![("parakeet-unified-en-0.6b", 1040)]
        );
        assert_eq!(
            own_stream_update_ms(Some("parakeet-unified-en-0.6b")),
            Some(1040)
        );
        // The interval the helper was started with: Nemotron, every other
        // model, and a file that isn't the catalog's.
        for model in [
            Some("nemotron-3.5-asr-streaming-0.6b"),
            ULTRA,
            CANARY,
            TURBO,
            None,
        ] {
            assert_eq!(own_stream_update_ms(model), None, "{model:?}");
        }
        // Only a model whose own stream runs in the helper has one.
        for (model, _) in OWN_STREAM_UPDATE_MS {
            assert!(streams_in_helper(Some(model)), "{model}");
        }
    }

    #[test]
    fn an_engine_that_only_runs_whole_recordings_begins_no_stream() {
        /// Runs whole recordings and says nothing of streams.
        struct WholeOnly;
        impl RunEngine for WholeOnly {
            fn load(&self, _: &LoadRequest, _: Duration) -> Result<Loaded, LoadError> {
                Ok(Loaded::default())
            }
            fn run(&self, _: &[f32], _: &RunRequest, _: Duration) -> Result<RunText, RunError> {
                Err(RunError::Failed("not here".to_string()))
            }
            fn cancel(&self) {}
            fn unload(&self) {}
            fn failing(&self) -> bool {
                false
            }
        }
        let request = StreamRequest::default();
        assert!(WholeOnly.begin_stream(&request, Box::new(|_| {})).is_none());
    }

    #[test]
    fn the_recording_runs_begin_streams_on_their_model_whose_finish_a_test_sets() {
        let (_, engine, _) = recognition();
        let english = StreamRequest {
            language: Some("en".to_string()),
        };
        engine.streams().answer_finish(Some(" Heute"));
        let mut stream = engine
            .begin_stream(&english, Box::new(|_| {}))
            .expect("the fake begins");
        stream.feed(&[0.0; 512]);
        assert_eq!(
            stream.finish(Duration::from_secs(3)).as_deref(),
            Some(" Heute")
        );
        assert_eq!(engine.streams().requests(), vec![english]);
        assert_eq!(engine.streams().samples(), 512);
        assert!(engine.runs().is_empty(), "a stream is no run");
    }
}
