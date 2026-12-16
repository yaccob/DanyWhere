//! DanyWhere: whether the app runs in the package built for this computer's
//! processor. The package for Intel Macs runs on a Mac with Apple silicon
//! (translated by the system), and the x64 package on Windows on ARM
//! (emulated). Both start, but the Mac turns no speech into text itself
//! (the speech helper has no build for Intel Macs), and Windows runs the
//! helper emulated on the processor only
//! (`danywhere_transcription::transcription::emulation`), much slower; and
//! nothing else would say why. The system tells a program what it runs on
//! apart from what the program was built for: macOS through
//! `sysctl.proc_translated` (1 in a translated process, 0 in a native one,
//! no such name on an Intel Mac), Windows through `IsWow64Process2`'s
//! native machine. The platform crate reads that
//! (`danywhere_platform::processor`); this module says what follows from
//! it.
//!
//! Linux is left out: there is no translation of this kind in everyday
//! use. A program run under an emulator such as qemu-user is told the
//! emulated processor (`uname -m` gives the emulated machine, and what
//! `/proc/cpuinfo` shows depends on the emulator), and no interface says
//! that it is emulated, so there is nothing reliable to read.
//!
//! Both packages of a system use the same folders (the bundle identifier
//! `com.yaccob.danywhere` of `src-tauri/tauri.conf.json`, the same for
//! every processor), so settings, models and History stay when the right
//! one replaces the wrong one.

use serde::{Deserialize, Serialize};

use crate::notices::{Notice, NoticeCode, NoticeSource};
use crate::recognition::Computer;

/// What the system said about the processor, apart from what the app was
/// built for. Each field is the system's raw answer, `None` where it gave
/// none.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SystemAnswer {
    /// Nothing was asked (Linux) or nothing could be read.
    #[default]
    Nothing,
    /// macOS: `sysctl.proc_translated` and `machdep.cpu.brand_string`.
    Mac {
        translated: Option<i64>,
        brand: Option<String>,
    },
    /// Windows: the native machine `IsWow64Process2` gives
    /// (`IMAGE_FILE_MACHINE_*`).
    Windows { native_machine: Option<u16> },
}

/// `IMAGE_FILE_MACHINE_AMD64`.
pub const MACHINE_AMD64: u16 = 0x8664;
/// `IMAGE_FILE_MACHINE_ARM64`.
pub const MACHINE_ARM64: u16 = 0xAA64;

/// The package this computer should run, where it runs another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum RightPackage {
    /// DanyWhere for Macs with Apple silicon, running here as the Intel one.
    MacAppleSilicon,
    /// DanyWhere for Windows on ARM64, running here as the x64 one. Named
    /// here, since the generated bindings would split the digits off
    /// (`windows_arm_64`), which nothing sends.
    #[serde(rename = "windows_arm64")]
    WindowsArm64,
}

impl RightPackage {
    /// The id the frontend and a notice's detail name it by.
    pub fn id(self) -> &'static str {
        match self {
            RightPackage::MacAppleSilicon => "mac_apple_silicon",
            RightPackage::WindowsArm64 => "windows_arm64",
        }
    }
}

/// The right package where `built` (what this build is for) runs on a
/// processor of another kind, as `answer` says; `None` where it fits, and
/// wherever the answer is missing or makes no sense.
pub fn of(built: Computer, answer: &SystemAnswer) -> Option<RightPackage> {
    match (built.os, built.arch, answer) {
        // A process is translated only where macOS runs it on another
        // processor than it was built for; a brand that names Intel
        // contradicts that, so nothing is said then.
        ("macos", "x86_64", SystemAnswer::Mac { translated, brand }) => {
            let intel = brand
                .as_deref()
                .is_some_and(|brand| brand.to_ascii_lowercase().contains("intel"));
            (*translated == Some(1) && !intel).then_some(RightPackage::MacAppleSilicon)
        }
        ("windows", "x86_64", SystemAnswer::Windows { native_machine }) => {
            (*native_machine == Some(MACHINE_ARM64)).then_some(RightPackage::WindowsArm64)
        }
        // A build for Apple silicon or ARM64 doesn't start on an Intel
        // processor, Linux has nothing to read, and an answer of another
        // system makes no sense.
        _ => None,
    }
}

/// The notice that says so, with the right package's id as its detail.
pub fn notice(right: RightPackage) -> Notice {
    Notice::new(NoticeCode::WrongPackage, NoticeSource::Package).with_detail(right.id().to_string())
}

/// Whether the start says so in a notice now: a wrong package, not yet
/// told in this version (`told`: the version it was told in last).
pub fn notice_due(right: Option<RightPackage>, told: Option<&str>, version: &str) -> bool {
    right.is_some() && told != Some(version)
}

/// Where the version the notice was told in last is kept, so it comes
/// once per version.
pub trait ToldVersion {
    /// The version it was told in last, if any.
    fn told(&self) -> Option<String>;
    /// Notes that it was told in `version`.
    fn mark_told(&self, version: &str) -> Result<(), String>;
}

/// The start's part: the package that is right, if the notice is due now,
/// with the version noted, so the next start of the same version says
/// nothing. A note that can't be written leaves the notice due again at
/// the next start rather than never told.
pub fn tell_at_start(
    right: Option<RightPackage>,
    file: &dyn ToldVersion,
    version: &str,
) -> Option<RightPackage> {
    if !notice_due(right, file.told().as_deref(), version) {
        return None;
    }
    if let Err(error) = file.mark_told(version) {
        log::warn!("Can't note that the package was told about: {error}");
    }
    right
}

#[cfg(test)]
mod tests;
