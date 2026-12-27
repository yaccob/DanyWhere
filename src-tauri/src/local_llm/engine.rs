//! DanyWhere: the engine that runs the local model (sidecar note
//! `qa/2026-12-01_0914_sharplight-einbinden.md`). Since the user's decision
//! of 2026-12-01 evening Sharplight is the only one, on every platform that
//! has a local model: it runs in DanyWhere's own helper `danywhere-llm-host`
//! (`src-llm-host/`, built from Sharplight's .NET packages), which speaks the
//! OpenAI API. Macs with Apple silicon run it on Metal, Windows and Linux on
//! Vulkan or the CPU. Intel Macs get none: only Sharplight's CPU path would
//! run there, unmeasured and likely too slow for a 12B model.

use danywhere_core::named_helper::NamedHelper;
use std::path::{Path, PathBuf};

// The Sharplight helper's file name (`.exe` on Windows): with the helper's
// start in `danywhere-llm`, which the program `danywhere-server` uses too.
pub use danywhere_llm::helper::SHARPLIGHT_HOST;

/// A full path to the Sharplight helper, for trying one in a debug or test
/// build ([`NamedHelper`] says which builds take it).
pub const SHARPLIGHT_HOST_ENV: &str = "DANYWHERE_LLM_HOST";

/// The helper's version DanyWhere looks for among its downloads
/// (`<app data>/engines/danywhere-llm-host/<version>/`). Whether the helper
/// comes in the installer or with the model is still open (question 2 of
/// the sidecar note); this has to match what a download puts there.
pub const SHARPLIGHT_HOST_VERSION: &str = "0.1.0";

/// Whether DanyWhere runs a local model on `os` and `arch` (as in
/// `std::env::consts`): Macs with Apple silicon, Windows and Linux.
pub fn offered_on(os: &str, arch: &str) -> bool {
    matches!((os, arch), ("macos", "aarch64") | ("windows" | "linux", _))
}

/// Whether DanyWhere runs a local model on this computer.
pub fn offered_here() -> bool {
    offered_on(std::env::consts::OS, std::env::consts::ARCH)
}

/// Whether the helper's code runs on a processor of `arch` that does
/// (`x86_64_v3`) or doesn't have the x86-64-v3 instructions: on x86_64,
/// Sharplight's CPU package builds every Native AOT program for x86-64-v3
/// (AVX2, FMA, BMI1/2, F16C, LZCNT, MOVBE; `IlcInstructionSet` in
/// `Sharplight.Cpu` since 0.5), and .NET ends such a program at its start on
/// a processor without them. Other architectures need nothing extra.
pub fn processor_runs_helper(arch: &str, x86_64_v3: bool) -> bool {
    arch != "x86_64" || x86_64_v3
}

/// [`processor_runs_helper`] for this computer's processor.
pub fn processor_runs_helper_here() -> bool {
    processor_runs_helper(std::env::consts::ARCH, has_x86_64_v3())
}

/// Whether DanyWhere runs a local model here and its helper runs on this
/// processor: what starts, prepares and offers it.
pub fn runs_here() -> bool {
    offered_here() && processor_runs_helper_here()
}

/// Whether speech models run on this computer, by the same facts as the
/// local model: the speech helper is a Native AOT program on Sharplight
/// too (`danywhere_core::speech_here`, the user's 172 a).
pub fn speech_here() -> danywhere_core::speech_here::SpeechHere {
    danywhere_core::speech_here::of(
        danywhere_core::recognition::Computer::this(),
        processor_runs_helper_here(),
    )
}

/// Whether this processor has the x86-64-v3 instructions .NET checks for a
/// Native AOT program built for them.
#[cfg(target_arch = "x86_64")]
fn has_x86_64_v3() -> bool {
    std::arch::is_x86_feature_detected!("avx")
        && std::arch::is_x86_feature_detected!("avx2")
        && std::arch::is_x86_feature_detected!("fma")
        && std::arch::is_x86_feature_detected!("bmi1")
        && std::arch::is_x86_feature_detected!("bmi2")
        && std::arch::is_x86_feature_detected!("f16c")
        && std::arch::is_x86_feature_detected!("lzcnt")
        && std::arch::is_x86_feature_detected!("movbe")
}

/// Not an x86_64 processor: [`processor_runs_helper`] doesn't ask.
#[cfg(not(target_arch = "x86_64"))]
fn has_x86_64_v3() -> bool {
    false
}

/// Where the Sharplight helper may be on `os`, in the order DanyWhere looks:
/// the program [`SHARPLIGHT_HOST_ENV`] names where this build takes one
/// (`named`), inside the app (the folder
/// `danywhere-llm-host` among the app's resources, `bundled`, as
/// `AppPaths::resource` resolves it: macOS `Contents/Resources/`, Windows the
/// program's folder, Linux `/usr/lib/DanyWhere/`), and a download in
/// `<app_data>/engines/danywhere-llm-host/<version>/`.
///
/// On macOS not in `Contents/Helpers/`: codesign takes every file there for
/// nested code, and the JIT build's .NET assemblies are no Mach-O files, so
/// the app could not be signed with them there.
pub fn sharplight_locations(
    os: &str,
    named: &NamedHelper,
    bundled: Option<&Path>,
    app_data: &Path,
) -> Vec<PathBuf> {
    let file = if os == "windows" {
        format!("{SHARPLIGHT_HOST}.exe")
    } else {
        SHARPLIGHT_HOST.to_string()
    };
    let mut places: Vec<PathBuf> = named.program().map(Path::to_path_buf).into_iter().collect();
    if let Some(bundled) = bundled {
        places.push(bundled.join(&file));
    }
    places.push(
        app_data
            .join("engines")
            .join(SHARPLIGHT_HOST)
            .join(SHARPLIGHT_HOST_VERSION)
            .join(&file),
    );
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    // Phase 1 of removing llama-server (user, 2026-12-01 evening).
    #[test]
    fn only_sharplight_runs_the_local_model() {
        assert!(offered_on("macos", "aarch64"));
        assert!(offered_on("windows", "x86_64"));
        assert!(offered_on("windows", "aarch64"));
        assert!(offered_on("linux", "x86_64"));
        assert!(offered_on("linux", "aarch64"));
        assert!(!offered_on("macos", "x86_64"), "no Intel Macs");
        assert!(!offered_on("freebsd", "x86_64"));
    }

    // Found 2026-12-02 by the session reviewing Sharplight's new commits:
    // the AOT helper needs x86-64-v3 on x86_64 and ends at start without it.
    #[test]
    fn the_helper_needs_x86_64_v3_on_x86_64_only() {
        assert!(processor_runs_helper("x86_64", true));
        assert!(
            !processor_runs_helper("x86_64", false),
            "no AVX2: the helper would end at its start"
        );
        assert!(processor_runs_helper("aarch64", false));
    }

    /// 172 a: speech models run on the computers the local model runs on,
    /// by the same facts, since both helpers are Native AOT on Sharplight.
    #[test]
    fn speech_models_run_where_the_local_model_runs() {
        use danywhere_core::recognition::Computer;
        use danywhere_core::speech_here;
        for os in ["macos", "windows", "linux"] {
            for arch in ["x86_64", "aarch64"] {
                for v3 in [true, false] {
                    let helper = processor_runs_helper(arch, v3);
                    let here = speech_here::of(Computer { os, arch }, helper);
                    assert_eq!(
                        here.runs_here(),
                        offered_on(os, arch) && helper,
                        "{os} {arch}, x86-64-v3: {v3}: {here:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_sharplight_helper_is_looked_for_in_the_order_of_its_contract() {
        let data = Path::new("/data/com.yaccob.danywhere");
        let mac = sharplight_locations(
            "macos",
            &NamedHelper::Program(PathBuf::from("/tmp/host/danywhere-llm-host")),
            Some(Path::new(
                "/Applications/DanyWhere.app/Contents/Resources/danywhere-llm-host",
            )),
            data,
        );
        assert_eq!(
            mac,
            vec![
                PathBuf::from("/tmp/host/danywhere-llm-host"),
                PathBuf::from(
                    "/Applications/DanyWhere.app/Contents/Resources/danywhere-llm-host/danywhere-llm-host"
                ),
                data.join("engines/danywhere-llm-host")
                    .join(SHARPLIGHT_HOST_VERSION)
                    .join("danywhere-llm-host"),
            ]
        );

        let windows = sharplight_locations(
            "windows",
            &NamedHelper::NotSet,
            Some(Path::new("C:/Program Files/DanyWhere/danywhere-llm-host")),
            data,
        );
        assert_eq!(
            windows,
            vec![
                PathBuf::from(
                    "C:/Program Files/DanyWhere/danywhere-llm-host/danywhere-llm-host.exe"
                ),
                data.join("engines/danywhere-llm-host")
                    .join(SHARPLIGHT_HOST_VERSION)
                    .join("danywhere-llm-host.exe"),
            ]
        );

        let linux = sharplight_locations(
            "linux",
            &NamedHelper::choose("com.pais.handy.dev", true, Some("".into())),
            Some(Path::new("/usr/lib/DanyWhere/danywhere-llm-host")),
            data,
        );
        assert_eq!(
            linux,
            vec![
                PathBuf::from("/usr/lib/DanyWhere/danywhere-llm-host/danywhere-llm-host"),
                data.join("engines/danywhere-llm-host")
                    .join(SHARPLIGHT_HOST_VERSION)
                    .join("danywhere-llm-host"),
            ],
            "an empty variable counts as not set"
        );
    }

    #[test]
    fn a_release_runs_its_own_helper_whatever_the_variable_names() {
        let bundled = Path::new("/usr/lib/DanyWhere/danywhere-llm-host");
        let data = Path::new("/data/com.yaccob.danywhere");
        let places = |os: &str, debug: bool, value: Option<&str>| {
            let named = NamedHelper::choose("com.yaccob.danywhere", debug, value.map(Into::into));
            sharplight_locations(os, &named, Some(bundled), data)
        };
        for os in ["macos", "windows", "linux"] {
            let own = places(os, false, None);
            assert_eq!(places(os, false, Some("/tmp/try/helper")), own, "{os}");
            // The same app as a debug build tries it first.
            let tried = places(os, true, Some("/tmp/try/helper"));
            assert_eq!(tried[0], PathBuf::from("/tmp/try/helper"), "{os}");
            assert_eq!(tried[1..], own, "{os}");
        }
    }

    /// Where the build stages the helper for the Windows and Linux packages:
    /// `build.rs` creates `src-tauri/llm-host/` (empty when no helper was
    /// published into it), and the CI publishes the helper there.
    const STAGED_HELPER: &str = "llm-host";

    #[test]
    fn windows_and_linux_bundle_the_helper_where_danywhere_looks_for_it() {
        for file in ["tauri.windows.conf.json", "tauri.linux.conf.json"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
            let text =
                std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{file}: {error}"));
            let config: serde_json::Value = serde_json::from_str(&text).expect(file);
            let resources = &config["bundle"]["resources"];
            assert_eq!(
                resources[STAGED_HELPER], SHARPLIGHT_HOST,
                "{file} must put the staged helper at <resources>/{SHARPLIGHT_HOST}, where \
                 sharplight_locations looks: {resources}"
            );
            assert_eq!(
                resources["resources"], "resources",
                "{file} keeps the app's own resources where they were: {resources}"
            );
        }
    }

    /// The live preview's helper is staged the same way, in a folder of its
    /// own: `build.rs` creates `src-tauri/live-host/`, and the CI builds the
    /// helper into it (`scripts/ci/build-live-host.sh`).
    const STAGED_LIVE_HELPER: &str = "live-host";

    #[test]
    fn windows_and_linux_bundle_the_live_previews_helper_in_a_folder_of_its_own() {
        use danywhere_core::live_preview::LIVE_HOST;
        for file in ["tauri.windows.conf.json", "tauri.linux.conf.json"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
            let text =
                std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{file}: {error}"));
            let config: serde_json::Value = serde_json::from_str(&text).expect(file);
            let resources = &config["bundle"]["resources"];
            assert_eq!(
                resources[STAGED_LIVE_HELPER], LIVE_HOST,
                "{file} must put the staged helper at <resources>/{LIVE_HOST}, where \
                 app_managers::live_host_locations looks: {resources}"
            );
            // Each helper carries its own Sharplight, with a shader compiler
            // library of the same name: one folder would mix them.
            assert_ne!(
                resources[STAGED_LIVE_HELPER], resources[STAGED_HELPER],
                "{file} must keep the two helpers in separate folders: {resources}"
            );
        }
    }
}
