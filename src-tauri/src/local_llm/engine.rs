//! DanyWhere: the engines that run the local model (sidecar note
//! `qa/2026-12-01_0914_sharplight-einbinden.md`, the user's option (c) of
//! 2026-12-01). On Macs with Apple silicon llama.cpp's llama-server stays
//! the default and Sharplight can be chosen; on Windows and Linux Sharplight
//! is the only one; Intel Macs get none. Sharplight runs in DanyWhere's own
//! helper `danywhere-llm-host` (built from Sharplight's .NET packages), which
//! speaks the same OpenAI API as llama-server, so requests don't change.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};

/// A program that runs the local model behind an OpenAI API on this computer.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, Type)]
#[serde(rename_all = "snake_case")]
pub enum LocalEngine {
    /// llama.cpp's llama-server in the app's `Contents/Helpers` (macOS).
    LlamaServer,
    /// Sharplight in DanyWhere's helper [`SHARPLIGHT_HOST`].
    Sharplight,
}

/// The Sharplight helper's file name (`.exe` on Windows).
pub const SHARPLIGHT_HOST: &str = "danywhere-llm-host";

/// A full path to the Sharplight helper, for trying one in Dev.
pub const SHARPLIGHT_HOST_ENV: &str = "DANYWHERE_LLM_HOST";

/// The helper's version DanyWhere looks for among its downloads
/// (`<app data>/engines/danywhere-llm-host/<version>/`). Whether the helper
/// comes in the installer or with the model is still open (question 2 of
/// the sidecar note); this has to match what a download puts there.
pub const SHARPLIGHT_HOST_VERSION: &str = "0.1.0";

impl LocalEngine {
    /// The helper's file name without `.exe`; a process of that name left
    /// from a crashed DanyWhere is ended at the next start.
    pub const fn helper_name(self) -> &'static str {
        match self {
            Self::LlamaServer => "llama-server",
            Self::Sharplight => SHARPLIGHT_HOST,
        }
    }

    /// The path that answers 200 once the model is loaded: llama-server's
    /// `/health` says 503 while it loads; Sharplight's helper loads the
    /// model before it listens, so its `/health/live` answering means ready
    /// (its `/health/ready` says 200 for an unloaded model too).
    pub const fn health_path(self) -> &'static str {
        match self {
            Self::LlamaServer => "/health",
            Self::Sharplight => "/health/live",
        }
    }

    /// Whether the helper ends when its standard input closes, so the
    /// process keeps it open: when DanyWhere crashes, the system closes it
    /// and the helper ends with it.
    pub const fn ends_with_stdin(self) -> bool {
        matches!(self, Self::Sharplight)
    }
}

/// The engines DanyWhere offers on `os` and `arch` (as in
/// `std::env::consts`), its default first.
pub fn offered_on(os: &str, arch: &str) -> &'static [LocalEngine] {
    match (os, arch) {
        ("macos", "aarch64") => &[LocalEngine::LlamaServer, LocalEngine::Sharplight],
        ("windows" | "linux", _) => &[LocalEngine::Sharplight],
        _ => &[],
    }
}

/// The engines DanyWhere offers on this computer, its default first; empty
/// where it has no local model (Intel Macs).
pub fn offered_here() -> &'static [LocalEngine] {
    offered_on(std::env::consts::OS, std::env::consts::ARCH)
}

/// The engine a request runs on: the one the user chose, when this
/// platform offers it (`offered`) and its helper is here, else the first
/// offered one whose helper is here. `None`: no helper of an offered engine.
pub fn effective(
    chosen: Option<LocalEngine>,
    offered: &[LocalEngine],
    has_helper: impl Fn(LocalEngine) -> bool,
) -> Option<LocalEngine> {
    chosen
        .filter(|engine| offered.contains(engine) && has_helper(*engine))
        .or_else(|| offered.iter().copied().find(|engine| has_helper(*engine)))
}

/// Where the Sharplight helper may be on `os`, in the order DanyWhere looks:
/// [`SHARPLIGHT_HOST_ENV`] (`env`), inside the app (macOS:
/// `Contents/Helpers/danywhere-llm-host/`, found from the app's executable
/// `exe`; Windows and Linux: a folder `danywhere-llm-host` in the app's
/// resources `resource_dir`), and a download in
/// `<app_data>/engines/danywhere-llm-host/<version>/`.
pub fn sharplight_locations(
    os: &str,
    env: Option<PathBuf>,
    exe: Option<&Path>,
    resource_dir: Option<&Path>,
    app_data: &Path,
) -> Vec<PathBuf> {
    let file = if os == "windows" {
        format!("{SHARPLIGHT_HOST}.exe")
    } else {
        SHARPLIGHT_HOST.to_string()
    };
    let mut places: Vec<PathBuf> = env
        .filter(|path| !path.as_os_str().is_empty())
        .into_iter()
        .collect();
    if os == "macos" {
        // `Contents/MacOS/<exe>` → `Contents/Helpers/danywhere-llm-host/`.
        if let Some(contents) = exe.and_then(|exe| exe.parent()?.parent()) {
            places.push(contents.join("Helpers").join(SHARPLIGHT_HOST).join(&file));
        }
    } else if let Some(resources) = resource_dir {
        places.push(resources.join(SHARPLIGHT_HOST).join(&file));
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
    use LocalEngine::{LlamaServer, Sharplight};

    #[test]
    fn each_platform_offers_its_engines_with_the_default_first() {
        assert_eq!(offered_on("macos", "aarch64"), &[LlamaServer, Sharplight]);
        assert_eq!(offered_on("macos", "x86_64"), &[] as &[LocalEngine]);
        assert_eq!(offered_on("windows", "x86_64"), &[Sharplight]);
        assert_eq!(offered_on("windows", "aarch64"), &[Sharplight]);
        assert_eq!(offered_on("linux", "x86_64"), &[Sharplight]);
        assert_eq!(offered_on("freebsd", "x86_64"), &[] as &[LocalEngine]);
    }

    #[test]
    fn the_chosen_engine_runs_when_its_helper_is_here() {
        let mac = &[LlamaServer, Sharplight];
        let both = |_: LocalEngine| true;
        assert_eq!(effective(None, mac, both), Some(LlamaServer));
        assert_eq!(effective(Some(Sharplight), mac, both), Some(Sharplight));
        assert_eq!(effective(Some(LlamaServer), mac, both), Some(LlamaServer));
        // The chosen helper isn't in this build: the default instead.
        let only_llama = |engine: LocalEngine| engine == LlamaServer;
        assert_eq!(
            effective(Some(Sharplight), mac, only_llama),
            Some(LlamaServer)
        );
        // A build without llama-server but with Sharplight runs Sharplight.
        let only_sharplight = |engine: LocalEngine| engine == Sharplight;
        assert_eq!(effective(None, mac, only_sharplight), Some(Sharplight));
        assert_eq!(effective(None, mac, |_| false), None);
        // A choice made on a Mac doesn't count where it isn't offered.
        let windows = &[Sharplight];
        assert_eq!(
            effective(Some(LlamaServer), windows, both),
            Some(Sharplight)
        );
        assert_eq!(effective(None, &[], both), None);
    }

    #[test]
    fn each_engine_has_its_own_helper_and_readiness() {
        assert_eq!(LlamaServer.helper_name(), "llama-server");
        assert_eq!(Sharplight.helper_name(), "danywhere-llm-host");
        assert_eq!(LlamaServer.health_path(), "/health");
        assert_eq!(Sharplight.health_path(), "/health/live");
        assert!(!LlamaServer.ends_with_stdin());
        assert!(Sharplight.ends_with_stdin());
    }

    #[test]
    fn the_engine_is_stored_by_its_name() {
        assert_eq!(serde_json::to_value(Sharplight).unwrap(), "sharplight");
        assert_eq!(serde_json::to_value(LlamaServer).unwrap(), "llama_server");
        let read: LocalEngine = serde_json::from_value("sharplight".into()).unwrap();
        assert_eq!(read, Sharplight);
    }

    #[test]
    fn the_sharplight_helper_is_looked_for_in_the_order_of_its_contract() {
        let data = Path::new("/data/com.yaccob.danywhere");
        let mac = sharplight_locations(
            "macos",
            Some(PathBuf::from("/tmp/host/danywhere-llm-host")),
            Some(Path::new(
                "/Applications/DanyWhere.app/Contents/MacOS/danywhere",
            )),
            Some(Path::new("/Applications/DanyWhere.app/Contents/Resources")),
            data,
        );
        assert_eq!(
            mac,
            vec![
                PathBuf::from("/tmp/host/danywhere-llm-host"),
                PathBuf::from(
                    "/Applications/DanyWhere.app/Contents/Helpers/danywhere-llm-host/danywhere-llm-host"
                ),
                data.join("engines/danywhere-llm-host")
                    .join(SHARPLIGHT_HOST_VERSION)
                    .join("danywhere-llm-host"),
            ]
        );

        let windows = sharplight_locations(
            "windows",
            None,
            Some(Path::new("C:/Program Files/DanyWhere/danywhere.exe")),
            Some(Path::new("C:/Program Files/DanyWhere")),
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
            Some(PathBuf::new()),
            Some(Path::new("/usr/bin/danywhere")),
            Some(Path::new("/usr/lib/DanyWhere")),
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
}
