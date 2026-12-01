//! DanyWhere: post-processing with a language model on this computer
//! (sidecar notes `qa/2026-11-28_1346_auftrag-lokales-modell.md` and
//! `qa/2026-12-01_0914_sharplight-einbinden.md`).
//!
//! The model runs in one of two engines ([`engine`]): llama.cpp's
//! llama-server, shipped in the Mac app's `Contents/Helpers`
//! (`src-tauri/macos/llama-server/build.sh`), or Sharplight in DanyWhere's
//! helper `danywhere-llm-host`; DanyWhere starts it ([`server`]). Its file
//! is downloaded like a speech model. The provider [`PROVIDER_ID`] stores no
//! address of its own: every request to it goes through [`resolve`], which
//! starts the server when needed and puts the server's address and key into
//! the request. The wait for that start doesn't count toward the
//! post-processing time limit (`llm_timeouts::within_limit_once_ready`).

pub mod catalog;
pub mod engine;
pub mod fit;
pub mod server;

use crate::settings::PostProcessProvider;
use catalog::LocalModel;
use engine::LocalEngine;
use fit::{FitPlanner, FitVerdict};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The post-processing provider of the local model.
pub const PROVIDER_ID: &str = "local";

/// What the provider stores as its base URL. It points at this computer
/// (so the settings say "On this Mac" and a recording warms it up) on port
/// 0, which nothing can reach: [`resolve`] puts the running server's
/// address in its place.
pub const BASE_URL: &str = "http://127.0.0.1:0/v1";

/// llama-server's file name in `Contents/Helpers`.
pub const HELPER_NAME: &str = "llama-server";

/// Sharplight's own storage in DanyWhere's data folder.
const SHARPLIGHT_HOME_SUBDIR: &str = "sharplight";

/// How long the Sharplight helper may take to plan whether the model fits.
const PLAN_FIT_TIME_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

/// Where DanyWhere keeps the model files, inside its models folder.
const MODELS_SUBDIR: &str = "llm";

/// `Contents/Helpers/llama-server` of the app whose executable is `exe`.
pub fn helper_path(exe: &Path) -> Option<PathBuf> {
    let contents = exe.parent()?.parent()?;
    Some(contents.join("Helpers").join(HELPER_NAME))
}

/// Where `model`'s file goes in `models_dir`.
pub fn model_path(models_dir: &Path, model: &LocalModel) -> PathBuf {
    models_dir.join(MODELS_SUBDIR).join(model.file)
}

/// Whether `model`'s file is complete in `models_dir` (a download in
/// progress is a `.partial` next to it).
pub fn is_downloaded(models_dir: &Path, model: &LocalModel) -> bool {
    std::fs::metadata(model_path(models_dir, model))
        .map(|metadata| metadata.is_file() && metadata.len() == model.size_bytes)
        .unwrap_or(false)
}

/// Why the local model can't run on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    /// No engine on this platform (Intel Macs), or one whose helper this
    /// platform's builds don't carry yet (Windows and Linux).
    NotThisPlatform,
    /// This Mac build has no helper (a development build without it).
    NoHelper,
    /// Less memory than the model needs.
    TooLittleMemory,
    /// The Sharplight helper planned that the model doesn't fit this
    /// computer's memory and graphics memory.
    DoesNotFit,
}

/// What [`availability`] looks at on this computer.
#[derive(Debug, Clone)]
pub struct Here<'a> {
    /// The system, as `std::env::consts::OS`.
    pub os: &'a str,
    /// The engines offered here, the default first ([`engine::offered_on`]).
    pub offered: &'a [LocalEngine],
    /// The engine a request runs on and its helper ([`engine::effective`]).
    pub engine: Option<(LocalEngine, PathBuf)>,
    pub memory_bytes: u64,
    /// The model's file once it is downloaded: the plan reads it.
    pub model_file: Option<PathBuf>,
}

/// Whether `model` can run here, and on which engine: an engine offered on
/// this platform with its helper, enough memory, and on Windows and Linux a
/// plan by the Sharplight helper (`planner`) that doesn't say it won't fit.
/// The plan needs the model's file, so before the download only the memory
/// decides; a plan that fails doesn't stop the model either.
pub fn availability(
    here: &Here,
    model: &LocalModel,
    planner: &dyn FitPlanner,
) -> Result<LocalEngine, Unavailable> {
    if here.offered.is_empty() {
        return Err(Unavailable::NotThisPlatform);
    }
    let Some((engine, helper)) = &here.engine else {
        // A Mac build without its helpers is a development build. Windows
        // and Linux builds don't carry the Sharplight helper yet (whether it
        // comes in the installer or with the model is still open), so there
        // the model still comes with a later version.
        return Err(if here.offered.contains(&LocalEngine::LlamaServer) {
            Unavailable::NoHelper
        } else {
            Unavailable::NotThisPlatform
        });
    };
    if here.memory_bytes < model.min_memory_bytes {
        return Err(Unavailable::TooLittleMemory);
    }
    // On a Mac the memory alone decides, as before Sharplight came; on
    // Windows and Linux the graphics memory does too.
    if *engine == LocalEngine::Sharplight && here.os != "macos" {
        if let Some(file) = &here.model_file {
            match planner.plan_fit(helper, file) {
                Ok(plan) if plan.verdict == FitVerdict::DoesNotFit => {
                    log::info!(
                        "The local model doesn't fit this computer: {} needs {} bytes, {} has {} free",
                        file.display(),
                        plan.required_bytes,
                        plan.device,
                        plan.free_bytes
                    );
                    return Err(Unavailable::DoesNotFit);
                }
                Ok(_) => {}
                Err(error) => log::warn!("No plan for the local model, trying it: {error}"),
            }
        }
    }
    Ok(*engine)
}

/// The engines the user can choose between here: those offered whose
/// helper is in this build.
pub fn choosable_engines(
    offered: &[LocalEngine],
    has_helper: impl Fn(LocalEngine) -> bool,
) -> Vec<LocalEngine> {
    offered
        .iter()
        .copied()
        .filter(|engine| has_helper(*engine))
        .collect()
}

/// Whether the file of the local model stored as `model_id` is complete on
/// this computer (in the models folder [`init`] was given).
pub fn model_on_disk(model_id: &str) -> bool {
    #[cfg(test)]
    if let Some(on_disk) = ON_DISK_IN_TEST.with(|cell| cell.get()) {
        return on_disk;
    }
    let Some(paths) = PATHS.get() else {
        return false;
    };
    catalog::by_id(model_id).is_some_and(|model| is_downloaded(&paths.models_dir, model))
}

#[cfg(test)]
thread_local! {
    static ON_DISK_IN_TEST: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// For tests on this thread: whether [`model_on_disk`] says the file is there.
#[cfg(test)]
pub fn pretend_on_disk(on_disk: bool) {
    ON_DISK_IN_TEST.with(|cell| cell.set(Some(on_disk)));
}

/// What this app was started with: its helpers, its models folder.
#[derive(Debug, Clone)]
pub struct Paths {
    /// llama-server in the app ([`helper_path`]), whether or not it is there.
    pub helper: Option<PathBuf>,
    /// Where the Sharplight helper may be, in the order DanyWhere looks
    /// ([`engine::sharplight_locations`]).
    pub sharplight: Vec<PathBuf>,
    pub models_dir: PathBuf,
    /// Sharplight's own storage ([`sharplight_home`]).
    pub sharplight_home: PathBuf,
}

impl Paths {
    /// The helper of `engine` that is here now: the first of its places
    /// that holds a file (a download may add one while the app runs).
    pub fn helper_of(&self, engine: LocalEngine) -> Option<PathBuf> {
        match engine {
            LocalEngine::LlamaServer => self.helper.clone().filter(|helper| helper.is_file()),
            LocalEngine::Sharplight => self
                .sharplight
                .iter()
                .find(|helper| helper.is_file())
                .cloned(),
        }
    }
}

/// Sharplight's storage in DanyWhere's data folder `app_data`, never an
/// installed Sharplight Studio's.
pub fn sharplight_home(app_data: &Path) -> PathBuf {
    app_data.join(SHARPLIGHT_HOME_SUBDIR)
}

static PATHS: OnceLock<Paths> = OnceLock::new();
static SERVER: OnceLock<server::LocalServer> = OnceLock::new();
static PLANNER: OnceLock<fit::CachedFitPlanner<fit::ProcessFitPlanner>> = OnceLock::new();
/// The engine the user chose (the setting `local_model_engine`); `None`:
/// this platform's default.
static CHOSEN_ENGINE: Mutex<Option<LocalEngine>> = Mutex::new(None);

/// Sets up the local model at the start of the app: where its helpers and
/// files are, the engine the user chose (`chosen`), the servers' logs and
/// process ids in `log_dir`, and ends a server a crashed DanyWhere left
/// running.
pub fn init(paths: Paths, log_dir: &Path, chosen: Option<LocalEngine>) {
    let launcher = server::ProcessLauncher {
        log_dir: log_dir.to_path_buf(),
        sharplight_home: paths.sharplight_home.clone(),
    };
    for engine in [LocalEngine::LlamaServer, LocalEngine::Sharplight] {
        server::end_stale(&launcher.pid_file(engine));
    }
    choose_engine(chosen);
    let _ = PLANNER.set(fit::CachedFitPlanner::new(fit::ProcessFitPlanner {
        sharplight_home: paths.sharplight_home.clone(),
        time_limit: PLAN_FIT_TIME_LIMIT,
    }));
    let _ = SERVER.set(server::LocalServer::new(
        Box::new(launcher),
        server::HEALTH_TIMEOUT,
    ));
    let _ = PATHS.set(paths);
}

/// Sets the engine the user chose; `None`: this platform's default.
pub fn choose_engine(engine: Option<LocalEngine>) {
    if let Ok(mut chosen) = CHOSEN_ENGINE.lock() {
        *chosen = engine;
    }
}

/// The engine the user chose, if any.
pub fn chosen_engine() -> Option<LocalEngine> {
    CHOSEN_ENGINE.lock().ok().and_then(|chosen| *chosen)
}

/// Whether the helper of `engine` is here (in the paths [`init`] was given).
pub fn has_helper(engine: LocalEngine) -> bool {
    PATHS
        .get()
        .is_some_and(|paths| paths.helper_of(engine).is_some())
}

/// The engine a request runs on now, and its helper.
pub fn current_engine() -> Option<(LocalEngine, PathBuf)> {
    let paths = PATHS.get()?;
    let engine = engine::effective(chosen_engine(), engine::offered_here(), |engine| {
        paths.helper_of(engine).is_some()
    })?;
    paths.helper_of(engine).map(|helper| (engine, helper))
}

/// The Sharplight helper's plan as [`init`] set it up, asked once per
/// helper and model.
pub struct AppPlanner;

impl FitPlanner for AppPlanner {
    fn plan_fit(&self, helper: &Path, model: &Path) -> Result<fit::FitPlan, String> {
        PLANNER
            .get()
            .ok_or_else(|| "The local model is not set up in this process".to_string())?
            .plan_fit(helper, model)
    }
}

/// The engine of the server running now, if one runs.
pub async fn running_engine() -> Option<LocalEngine> {
    SERVER.get()?.running_engine().await
}

/// Stops the server and waits for it (before its file is deleted).
pub async fn stop() {
    if let Some(server) = SERVER.get() {
        server.stop().await;
    }
}

/// Free space on the volume of `path`, in bytes, when the system says.
pub fn free_disk_bytes(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let mut existing = path;
        while !existing.exists() {
            existing = existing.parent()?;
        }
        let c_path = std::ffi::CString::new(existing.as_os_str().as_bytes()).ok()?;
        // SAFETY: statvfs(3) fills `stats` for a NUL-terminated path.
        let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c_path.as_ptr(), &mut stats) } != 0 {
            return None;
        }
        #[allow(clippy::unnecessary_cast)]
        Some(stats.f_bavail as u64 * stats.f_frsize as u64)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// Stops the server when DanyWhere quits.
pub fn shutdown() {
    if let Some(server) = SERVER.get() {
        server.stop_now();
    }
}

/// The provider and key a request uses. Any provider but the local one
/// comes back as it is; for the local one the server runs `model_id`'s file
/// (started now if needed), and its address and key replace the stored ones.
pub async fn resolve(
    provider: &PostProcessProvider,
    api_key: &str,
    model_id: &str,
) -> Result<(PostProcessProvider, String), String> {
    let engines = Engines {
        chosen: chosen_engine(),
        offered: engine::offered_here(),
    };
    resolve_with(
        SERVER.get(),
        PATHS.get(),
        engines,
        provider,
        api_key,
        model_id,
    )
    .await
}

/// Which engine [`resolve_with`] starts: the user's choice among those
/// offered here.
#[derive(Debug, Clone, Copy)]
struct Engines {
    chosen: Option<LocalEngine>,
    offered: &'static [LocalEngine],
}

async fn resolve_with(
    server: Option<&server::LocalServer>,
    paths: Option<&Paths>,
    engines: Engines,
    provider: &PostProcessProvider,
    api_key: &str,
    model_id: &str,
) -> Result<(PostProcessProvider, String), String> {
    if provider.id != PROVIDER_ID {
        return Ok((provider.clone(), api_key.to_string()));
    }
    let (Some(server), Some(paths)) = (server, paths) else {
        return Err("The local model is not set up in this process".to_string());
    };
    let model = catalog::by_id(model_id)
        .ok_or_else(|| format!("DanyWhere has no local model '{model_id}'"))?;
    let (engine, helper) = engine::effective(engines.chosen, engines.offered, |engine| {
        paths.helper_of(engine).is_some()
    })
    .and_then(|engine| paths.helper_of(engine).map(|helper| (engine, helper)))
    .ok_or_else(|| "The local model's server is not part of this build".to_string())?;
    if !is_downloaded(&paths.models_dir, model) {
        return Err(format!("The local model {} is not downloaded", model.name));
    }
    // The post-processing limit counts from here on (user, 2026-12-01,
    // option a); the start has its own limit (`server::HEALTH_TIMEOUT`).
    let endpoint = {
        let _waiting = crate::llm_timeouts::waiting_for_local_server();
        server
            .ensure(engine, &helper, &model_path(&paths.models_dir, model))
            .await?
    };
    let mut resolved = provider.clone();
    resolved.base_url = endpoint.base_url;
    Ok((resolved, endpoint.api_key))
}

#[cfg(test)]
mod tests {
    use super::fit::testing::FakePlanner;
    use super::server::testing::{Behaviour, FakeLauncher};
    use super::*;
    use crate::settings::PostProcessApiFormat;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    const GIB: u64 = 1024 * 1024 * 1024;

    fn provider(id: &str, base_url: &str) -> PostProcessProvider {
        PostProcessProvider {
            id: id.to_string(),
            label: id.to_string(),
            base_url: base_url.to_string(),
            allow_base_url_edit: false,
            models_endpoint: None,
            supports_structured_output: true,
            api_format: PostProcessApiFormat::OpenAi,
        }
    }

    #[test]
    fn the_helper_sits_in_the_app_s_helpers() {
        assert_eq!(
            helper_path(Path::new(
                "/Applications/DanyWhere.app/Contents/MacOS/danywhere"
            )),
            Some(PathBuf::from(
                "/Applications/DanyWhere.app/Contents/Helpers/llama-server"
            ))
        );
    }

    #[test]
    fn a_model_file_lives_in_the_models_folder() {
        assert_eq!(
            model_path(Path::new("/data/models"), &catalog::GEMMA_4_12B),
            PathBuf::from("/data/models/llm/gemma-4-12b-it-qat-q4_0.gguf")
        );
    }

    #[test]
    fn only_a_complete_file_counts_as_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        let model = LocalModel {
            size_bytes: 5,
            ..catalog::GEMMA_4_12B
        };
        assert!(!is_downloaded(dir.path(), &model));
        let path = model_path(dir.path(), &model);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path.with_extension("gguf.partial"), b"12345").unwrap();
        assert!(!is_downloaded(dir.path(), &model), "a partial is no file");
        std::fs::write(&path, b"123").unwrap();
        assert!(!is_downloaded(dir.path(), &model), "too short");
        std::fs::write(&path, b"12345").unwrap();
        assert!(is_downloaded(dir.path(), &model));
    }

    const MAC: &[LocalEngine] = &[LocalEngine::LlamaServer, LocalEngine::Sharplight];
    const WINDOWS: &[LocalEngine] = &[LocalEngine::Sharplight];

    fn here<'a>(
        os: &'a str,
        offered: &'a [LocalEngine],
        engine: Option<LocalEngine>,
        memory_bytes: u64,
        downloaded: bool,
    ) -> Here<'a> {
        Here {
            os,
            offered,
            engine: engine.map(|engine| (engine, PathBuf::from("/h").join(engine.helper_name()))),
            memory_bytes,
            model_file: downloaded.then(|| PathBuf::from("/m/llm/model.gguf")),
        }
    }

    #[test]
    fn a_mac_with_apple_silicon_runs_either_engine_without_a_plan() {
        let model = &catalog::GEMMA_4_12B;
        let planner = FakePlanner::new(Ok(FitVerdict::DoesNotFit));
        let plans = planner.plans.clone();
        for engine in [LocalEngine::LlamaServer, LocalEngine::Sharplight] {
            assert_eq!(
                availability(
                    &here("macos", MAC, Some(engine), 16 * GIB, true),
                    model,
                    &planner
                ),
                Ok(engine)
            );
        }
        assert_eq!(
            plans.load(Ordering::SeqCst),
            0,
            "the Mac keeps today's check"
        );
        assert_eq!(
            availability(&here("macos", MAC, None, 64 * GIB, true), model, &planner),
            Err(Unavailable::NoHelper)
        );
        assert_eq!(
            availability(
                &here("macos", MAC, Some(LocalEngine::LlamaServer), 8 * GIB, true),
                model,
                &planner
            ),
            Err(Unavailable::TooLittleMemory)
        );
    }

    #[test]
    fn an_intel_mac_has_no_local_model() {
        let planner = FakePlanner::new(Ok(FitVerdict::Fits));
        assert_eq!(
            availability(
                &here("macos", &[], None, 64 * GIB, true),
                &catalog::GEMMA_4_12B,
                &planner
            ),
            Err(Unavailable::NotThisPlatform)
        );
    }

    #[test]
    fn windows_and_linux_run_sharplight_when_the_helper_plans_it_fits() {
        let model = &catalog::GEMMA_4_12B;
        for os in ["windows", "linux"] {
            for (verdict, expected) in [
                (FitVerdict::Fits, Ok(LocalEngine::Sharplight)),
                (FitVerdict::FitsAfterUnloading, Ok(LocalEngine::Sharplight)),
                (FitVerdict::NeedsOffload, Ok(LocalEngine::Sharplight)),
                (FitVerdict::DoesNotFit, Err(Unavailable::DoesNotFit)),
            ] {
                let planner = FakePlanner::new(Ok(verdict));
                let plans = planner.plans.clone();
                let here = here(os, WINDOWS, Some(LocalEngine::Sharplight), 32 * GIB, true);
                assert_eq!(
                    availability(&here, model, &planner),
                    expected,
                    "{os} {verdict:?}"
                );
                assert_eq!(plans.load(Ordering::SeqCst), 1);
            }
            // A plan that fails doesn't stop it.
            let broken = FakePlanner::new(Err("no plan".to_string()));
            assert_eq!(
                availability(
                    &here(os, WINDOWS, Some(LocalEngine::Sharplight), 32 * GIB, true),
                    model,
                    &broken
                ),
                Ok(LocalEngine::Sharplight)
            );
        }
    }

    #[test]
    fn windows_and_linux_plan_only_with_the_model_and_enough_memory() {
        let model = &catalog::GEMMA_4_12B;
        let planner = FakePlanner::new(Ok(FitVerdict::DoesNotFit));
        let plans = planner.plans.clone();
        assert_eq!(
            availability(
                &here(
                    "linux",
                    WINDOWS,
                    Some(LocalEngine::Sharplight),
                    32 * GIB,
                    false
                ),
                model,
                &planner
            ),
            Ok(LocalEngine::Sharplight),
            "before the download only the memory decides"
        );
        assert_eq!(
            availability(
                &here(
                    "windows",
                    WINDOWS,
                    Some(LocalEngine::Sharplight),
                    8 * GIB,
                    true
                ),
                model,
                &planner
            ),
            Err(Unavailable::TooLittleMemory)
        );
        assert_eq!(plans.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn windows_and_linux_without_the_helper_still_get_it_with_a_later_version() {
        let planner = FakePlanner::new(Ok(FitVerdict::Fits));
        for os in ["windows", "linux"] {
            assert_eq!(
                availability(
                    &here(os, WINDOWS, None, 32 * GIB, true),
                    &catalog::GEMMA_4_12B,
                    &planner
                ),
                Err(Unavailable::NotThisPlatform),
                "{os}"
            );
        }
    }

    #[test]
    fn only_engines_with_their_helper_can_be_chosen() {
        assert_eq!(
            choosable_engines(MAC, |_| true),
            vec![LocalEngine::LlamaServer, LocalEngine::Sharplight]
        );
        assert_eq!(
            choosable_engines(MAC, |engine| engine == LocalEngine::LlamaServer),
            vec![LocalEngine::LlamaServer]
        );
        assert!(choosable_engines(&[], |_| true).is_empty());
    }

    #[test]
    fn the_sharplight_helper_is_the_first_of_its_places_that_holds_one() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("env/danywhere-llm-host");
        let second = dir.path().join("app/danywhere-llm-host");
        let paths = Paths {
            helper: Some(dir.path().join("llama-server")),
            sharplight: vec![first.clone(), second.clone()],
            models_dir: dir.path().to_path_buf(),
            sharplight_home: sharplight_home(dir.path()),
        };
        assert_eq!(paths.helper_of(LocalEngine::Sharplight), None);
        assert_eq!(paths.helper_of(LocalEngine::LlamaServer), None);
        std::fs::create_dir_all(second.parent().unwrap()).unwrap();
        std::fs::write(&second, b"").unwrap();
        assert_eq!(paths.helper_of(LocalEngine::Sharplight), Some(second));
        std::fs::create_dir_all(first.parent().unwrap()).unwrap();
        std::fs::write(&first, b"").unwrap();
        assert_eq!(paths.helper_of(LocalEngine::Sharplight), Some(first));
        assert_eq!(
            paths.sharplight_home,
            dir.path().join("sharplight"),
            "its own storage in DanyWhere's data folder"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_free_space_of_a_folder_is_known() {
        let dir = tempfile::tempdir().unwrap();
        let free = free_disk_bytes(&dir.path().join("models/llm")).expect("free space");
        assert!(free > 0);
    }

    #[tokio::test]
    async fn another_provider_is_left_as_it_is() {
        let openai = provider("openai", "https://api.openai.com/v1");
        let (resolved, key) = resolve_with(None, None, ON_MAC, &openai, "sk-1", "gpt")
            .await
            .unwrap();
        assert_eq!(resolved, openai);
        assert_eq!(key, "sk-1");
    }

    /// A Mac with Apple silicon where the user chose nothing.
    const ON_MAC: Engines = Engines {
        chosen: None,
        offered: MAC,
    };

    /// The model downloaded into `dir`, with both helpers there.
    fn downloaded(dir: &Path) -> Paths {
        let path = model_path(dir, &catalog::GEMMA_4_12B);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(catalog::GEMMA_4_12B.size_bytes).unwrap();
        let helper = dir.join(HELPER_NAME);
        std::fs::write(&helper, b"").unwrap();
        let host = dir.join("host").join(engine::SHARPLIGHT_HOST);
        std::fs::create_dir_all(host.parent().unwrap()).unwrap();
        std::fs::write(&host, b"").unwrap();
        Paths {
            helper: Some(helper),
            sharplight: vec![host],
            models_dir: dir.to_path_buf(),
            sharplight_home: sharplight_home(dir),
        }
    }

    #[tokio::test]
    async fn the_local_provider_gets_the_running_server_s_address_and_key() {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded(dir.path());
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let specs = launcher.specs.clone();
        let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(10));
        let local = provider(PROVIDER_ID, BASE_URL);
        let (resolved, key) = resolve_with(
            Some(&server),
            Some(&paths),
            ON_MAC,
            &local,
            "",
            "gemma-4-12b",
        )
        .await
        .unwrap();
        let spec = specs.lock().unwrap()[0].clone();
        assert_eq!(
            resolved.base_url,
            format!("http://127.0.0.1:{}/v1", spec.port)
        );
        assert_eq!(key, spec.api_key);
        assert_eq!(spec.model, model_path(dir.path(), &catalog::GEMMA_4_12B));
        assert_eq!(spec.engine, LocalEngine::LlamaServer, "the Mac's default");
        assert_eq!(resolved.id, PROVIDER_ID);
    }

    #[tokio::test]
    async fn the_local_provider_runs_the_chosen_engine_where_it_can() {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded(dir.path());
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let specs = launcher.specs.clone();
        let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(10));
        let local = provider(PROVIDER_ID, BASE_URL);
        let sharplight_on_mac = Engines {
            chosen: Some(LocalEngine::Sharplight),
            offered: MAC,
        };
        resolve_with(
            Some(&server),
            Some(&paths),
            sharplight_on_mac,
            &local,
            "",
            "gemma-4-12b",
        )
        .await
        .unwrap();
        let spec = specs.lock().unwrap().last().unwrap().clone();
        assert_eq!(spec.engine, LocalEngine::Sharplight);
        assert_eq!(spec.binary, paths.sharplight[0]);

        // Windows and Linux: Sharplight, whatever a Mac's settings said.
        let windows = Engines {
            chosen: Some(LocalEngine::LlamaServer),
            offered: WINDOWS,
        };
        resolve_with(
            Some(&server),
            Some(&paths),
            windows,
            &local,
            "",
            "gemma-4-12b",
        )
        .await
        .unwrap();
        assert_eq!(
            specs.lock().unwrap().last().unwrap().engine,
            LocalEngine::Sharplight
        );

        // Without the Sharplight helper the Mac runs llama-server.
        let without_host = Paths {
            sharplight: vec![dir.path().join("nowhere").join(engine::SHARPLIGHT_HOST)],
            ..paths.clone()
        };
        resolve_with(
            Some(&server),
            Some(&without_host),
            sharplight_on_mac,
            &local,
            "",
            "gemma-4-12b",
        )
        .await
        .unwrap();
        let spec = specs.lock().unwrap().last().unwrap().clone();
        assert_eq!(spec.engine, LocalEngine::LlamaServer);
        assert_eq!(spec.binary, dir.path().join(HELPER_NAME));
    }

    // The post-processing limit counts once the server is ready (user,
    // 2026-12-01, option a): a start longer than the limit still answers.
    #[tokio::test]
    async fn the_server_s_start_does_not_count_toward_the_post_processing_limit() {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded(dir.path());
        // Ready after five health checks 200 ms apart: about 1 s.
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(5));
        let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(10));
        let local = provider(PROVIDER_ID, BASE_URL);
        let started = std::time::Instant::now();
        let resolved = crate::llm_timeouts::within_limit_once_ready(
            Duration::from_millis(300),
            resolve_with(
                Some(&server),
                Some(&paths),
                ON_MAC,
                &local,
                "",
                "gemma-4-12b",
            ),
        )
        .await;
        assert!(
            matches!(resolved, Ok(Ok(_))),
            "{:?} after {:?}",
            resolved.map(|resolved| resolved.map(|(provider, _)| provider.base_url)),
            started.elapsed()
        );
        assert!(started.elapsed() >= Duration::from_millis(900));
    }

    #[tokio::test]
    async fn the_local_provider_fails_without_its_file_helper_or_model() {
        let dir = tempfile::tempdir().unwrap();
        let server = server::LocalServer::new(
            Box::new(FakeLauncher::new(Behaviour::LoadsAfter(0))),
            Duration::from_secs(10),
        );
        let local = provider(PROVIDER_ID, BASE_URL);
        std::fs::write(dir.path().join(HELPER_NAME), b"").unwrap();
        let empty = Paths {
            helper: Some(dir.path().join(HELPER_NAME)),
            sharplight: Vec::new(),
            models_dir: dir.path().to_path_buf(),
            sharplight_home: sharplight_home(dir.path()),
        };
        let error = resolve_with(
            Some(&server),
            Some(&empty),
            ON_MAC,
            &local,
            "",
            "gemma-4-12b",
        )
        .await
        .unwrap_err();
        assert!(error.contains("not downloaded"), "{error}");

        let paths = downloaded(dir.path());
        let unknown = resolve_with(Some(&server), Some(&paths), ON_MAC, &local, "", "llama-9")
            .await
            .unwrap_err();
        assert!(unknown.contains("llama-9"), "{unknown}");

        let no_helper = Paths {
            helper: None,
            sharplight: Vec::new(),
            ..paths.clone()
        };
        let error = resolve_with(
            Some(&server),
            Some(&no_helper),
            ON_MAC,
            &local,
            "",
            "gemma-4-12b",
        )
        .await
        .unwrap_err();
        assert!(error.contains("not part of this build"), "{error}");

        let error = resolve_with(None, None, ON_MAC, &local, "", "gemma-4-12b")
            .await
            .unwrap_err();
        assert!(error.contains("not set up"), "{error}");
    }

    /// With the real Sharplight helper and the model's file: the plan, the
    /// start through `resolve`, the warm-up with the request's schema and a
    /// structured request, then the stop. Not run by default; run with
    ///   DANYWHERE_LLM_HOST=<helper> DANYWHERE_TEST_GGUF=<gemma-4-12b gguf>
    ///   cargo test --lib real_sharplight -- --ignored --nocapture
    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "starts the real Sharplight helper with a 7 GB model"]
    async fn real_sharplight_runs_the_model_through_danywhere_s_seam() {
        use std::time::Instant;
        let host =
            PathBuf::from(std::env::var_os("DANYWHERE_LLM_HOST").expect("DANYWHERE_LLM_HOST"));
        let gguf =
            PathBuf::from(std::env::var_os("DANYWHERE_TEST_GGUF").expect("DANYWHERE_TEST_GGUF"));
        let dir = tempfile::tempdir().unwrap();
        let model = model_path(dir.path(), &catalog::GEMMA_4_12B);
        std::fs::create_dir_all(model.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&gguf, &model).unwrap();
        let paths = Paths {
            helper: None,
            sharplight: vec![host.clone()],
            models_dir: dir.path().to_path_buf(),
            sharplight_home: sharplight_home(dir.path()),
        };

        let started = Instant::now();
        let plan = fit::ProcessFitPlanner {
            sharplight_home: paths.sharplight_home.clone(),
            time_limit: PLAN_FIT_TIME_LIMIT,
        }
        .plan_fit(&host, &model)
        .expect("a plan");
        println!("plan after {:?}: {plan:?}", started.elapsed());

        let launcher = server::ProcessLauncher {
            log_dir: dir.path().join("logs"),
            sharplight_home: paths.sharplight_home.clone(),
        };
        let log = launcher.log_file(LocalEngine::Sharplight);
        let server = server::LocalServer::new(Box::new(launcher), server::HEALTH_TIMEOUT);
        let engines = Engines {
            chosen: Some(LocalEngine::Sharplight),
            offered: MAC,
        };
        let local = provider(PROVIDER_ID, BASE_URL);
        let started = Instant::now();
        let resolved = resolve_with(
            Some(&server),
            Some(&paths),
            engines,
            &local,
            "",
            "gemma-4-12b",
        )
        .await;
        let (resolved, key) = match resolved {
            Ok(resolved) => resolved,
            Err(error) => panic!(
                "{error}\n{}",
                std::fs::read_to_string(&log).unwrap_or_default()
            ),
        };
        println!(
            "ready after {:?} at {}",
            started.elapsed(),
            resolved.base_url
        );
        assert_eq!(server.running_engine().await, Some(LocalEngine::Sharplight));
        // The same request code as for any provider on this computer.
        let endpoint = PostProcessProvider {
            id: "custom".to_string(),
            ..resolved
        };
        let schema = crate::actions::transcription_output_schema();
        let system = "You process the output of a speech recognition system. \
                      Remove filler words, fix punctuation, add nothing.";
        let started = Instant::now();
        crate::llm_client::send_warmup_with_schema(
            &endpoint,
            &key,
            "gemma-4-12b",
            Some(system),
            Some(&schema),
            Duration::from_secs(180),
        )
        .await
        .expect("the warm-up");
        println!("warm-up with the schema after {:?}", started.elapsed());
        let started = Instant::now();
        let answer = crate::llm_client::send_chat_completion_with_schema(
            &endpoint,
            key.clone(),
            "gemma-4-12b",
            "<transcript>\nÄhm also das Treffen ist halt morgen um zehn.\n</transcript>"
                .to_string(),
            Some(system.to_string()),
            Some(schema),
            &crate::llm_client::ReasoningRequest::default(),
        )
        .await
        .expect("an answer");
        let content = answer.content.expect("a text");
        println!("answer after {:?}: {content}", started.elapsed());
        let json: serde_json::Value = serde_json::from_str(&content).expect("JSON by the schema");
        assert!(json["transcription"]
            .as_str()
            .is_some_and(|text| !text.is_empty()));

        // Another key is refused.
        let refused = crate::llm_client::send_warmup(
            &endpoint,
            "wrong",
            "gemma-4-12b",
            None,
            Duration::from_secs(30),
        )
        .await;
        assert!(refused.is_err(), "{refused:?}");

        server.stop().await;
        assert!(!server.is_running().await);
    }
}
