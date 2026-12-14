//! DanyWhere: whether this computer turns speech into text itself, or only
//! on a server. Sharplight, which replaces transcribe.cpp, runs in helpers
//! built with .NET's Native AOT: there is no build for Intel Macs, and on an
//! x86_64 processor without the x86-64-v3 instructions (AVX2 and the others
//! `IlcInstructionSet` names) .NET ends them at their start. Such a computer
//! is offered no speech model to download, its onboarding goes the server's
//! way, and it dictates on a server (the user, 2026-12-07, on Intel Macs:
//! "dass immer ein DanyWhere-Server verwendet werden muss, wo auch immer der
//! dann läuft", and his 172 a of 2026-12-10 for processors without AVX2).
//! Speech models already on such a computer keep working for as long as
//! transcribe.cpp is in the package.

use serde::{Deserialize, Serialize};

use crate::recognition::Computer;

/// Whether speech models run on this computer, and if not, why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum SpeechHere {
    /// The helpers run here: speech models are offered as before.
    Yes,
    /// A Mac with an Intel processor: there is no Sharplight for it.
    IntelMac,
    /// An x86_64 processor without the x86-64-v3 instructions (AVX2) the
    /// helpers are built for. Named by hand: specta would spell the digit
    /// apart (`without_avx_2`), serde doesn't.
    #[serde(rename = "without_avx2")]
    WithoutAvx2,
}

impl SpeechHere {
    /// Whether speech models are offered on this computer.
    pub fn runs_here(self) -> bool {
        self == SpeechHere::Yes
    }
}

/// Whether speech models run on `computer`, whose processor does or doesn't
/// run the helpers (`processor_runs_helpers`: on x86_64 whether it has the
/// x86-64-v3 instructions, elsewhere always; the app's
/// `local_llm::engine::processor_runs_helper_here`).
pub fn of(computer: Computer, processor_runs_helpers: bool) -> SpeechHere {
    if computer.os == "macos" && computer.arch == "x86_64" {
        SpeechHere::IntelMac
    } else if !processor_runs_helpers {
        SpeechHere::WithoutAvx2
    } else {
        SpeechHere::Yes
    }
}

/// Why a speech model may not be downloaded here, as the download's error;
/// `None`: it may.
pub fn download_refused(here: SpeechHere) -> Option<&'static str> {
    (!here.runs_here())
        .then_some("This computer runs no speech models: it turns speech into text on a server.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn computer(os: &'static str, arch: &'static str) -> Computer {
        Computer { os, arch }
    }

    #[test]
    fn macs_with_apple_silicon_windows_and_linux_run_speech_models() {
        for (os, arch) in [
            ("macos", "aarch64"),
            ("windows", "x86_64"),
            ("windows", "aarch64"),
            ("linux", "x86_64"),
            ("linux", "aarch64"),
        ] {
            assert_eq!(of(computer(os, arch), true), SpeechHere::Yes, "{os} {arch}");
            assert!(of(computer(os, arch), true).runs_here());
        }
    }

    #[test]
    fn an_intel_mac_dictates_on_a_server_whatever_its_processor_has() {
        for v3 in [true, false] {
            let here = of(computer("macos", "x86_64"), v3);
            assert_eq!(here, SpeechHere::IntelMac, "x86-64-v3: {v3}");
            assert!(!here.runs_here());
        }
    }

    #[test]
    fn an_x86_64_processor_without_avx2_dictates_on_a_server() {
        for os in ["windows", "linux"] {
            let here = of(computer(os, "x86_64"), false);
            assert_eq!(here, SpeechHere::WithoutAvx2, "{os}");
            assert!(!here.runs_here());
        }
    }

    #[test]
    fn a_speech_model_downloads_only_where_speech_models_run() {
        assert_eq!(download_refused(SpeechHere::Yes), None);
        for here in [SpeechHere::IntelMac, SpeechHere::WithoutAvx2] {
            let refusal = download_refused(here).expect("refused");
            assert!(refusal.contains("server"), "{refusal}");
        }
    }

    #[test]
    fn the_frontend_reads_the_reasons_by_these_names() {
        let names: Vec<String> = [
            SpeechHere::Yes,
            SpeechHere::IntelMac,
            SpeechHere::WithoutAvx2,
        ]
        .iter()
        .map(|here| serde_json::to_string(here).unwrap())
        .collect();
        assert_eq!(names, ["\"yes\"", "\"intel_mac\"", "\"without_avx2\""]);
    }
}
