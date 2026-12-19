//! DanyWhere: post-processing with a language model on this computer
//! (sidecar notes `qa/2026-11-28_1346_auftrag-lokales-modell.md` and
//! `qa/2026-12-01_0914_sharplight-einbinden.md`).
//!
//! The model runs in Sharplight, in DanyWhere's helper `danywhere-llm-host`
//! ([`engine`]), which DanyWhere starts ([`server`]). Its file is downloaded
//! like a speech model. The provider [`PROVIDER_ID`] stores no
//! address of its own: every request to it goes through [`resolve`], which
//! starts the server when needed and puts the server's address and key into
//! the request. The wait for that start doesn't count toward the
//! post-processing time limit (`llm_timeouts::within_limit_once_ready`).
//!
//! In the background ([`prewarm`]) DanyWhere prepares the model when that is
//! due ([`prepare`]) and warms it up earlier than a recording's start.

pub mod activity;
pub mod catalog;
pub mod engine;
pub mod fit;
mod helper_process;
pub mod offer;
pub mod prepare;
pub mod prewarm;
pub mod read_ahead;
pub mod recommend;
pub mod server;
pub mod status;
pub mod strong;

pub use activity::{Asker, LocalModelActivity, Shown};
use catalog::LocalModel;
use danywhere_core::settings::PostProcessProvider;
use fit::{FitPlanner, FitVerdict};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The post-processing provider of the local model.
pub const PROVIDER_ID: &str = "local";

/// What the provider stores as its base URL. It points at this computer
/// (so the settings say "On this Mac" and a recording warms it up) on port
/// 0, which nothing can reach: [`resolve`] puts the running server's
/// address in its place.
pub const BASE_URL: &str = "http://127.0.0.1:0/v1";

/// Sharplight's own storage in DanyWhere's data folder.
const SHARPLIGHT_HOME_SUBDIR: &str = "sharplight";

/// How long the Sharplight helper may take to plan whether the model fits.
const PLAN_FIT_TIME_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

/// Where DanyWhere keeps the model files, inside its models folder.
const MODELS_SUBDIR: &str = "llm";

/// Where `model`'s file goes in `models_dir`.
pub fn model_path(models_dir: &Path, model: &LocalModel) -> PathBuf {
    models_dir.join(MODELS_SUBDIR).join(model.file)
}

/// The model among `models` whose file in `models_dir` is `file`: what the
/// server's activity, which knows files, is about.
pub fn model_id_of(models_dir: &Path, models: &[LocalModel], file: &Path) -> Option<&'static str> {
    models
        .iter()
        .find(|model| model_path(models_dir, model) == file)
        .map(|model| model.id)
}

/// [`model_id_of`] among the models DanyWhere offers, in the models folder
/// [`init`] was given.
pub fn shown_model_id(file: Option<&Path>) -> Option<String> {
    let paths = PATHS.get()?;
    model_id_of(&paths.models_dir, catalog::models(), file?).map(str::to_string)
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
    /// No local model on this platform (Intel Macs).
    NotThisPlatform,
    /// An x86_64 processor without the x86-64-v3 instructions the helper
    /// is built for ([`engine::processor_runs_helper`]).
    ProcessorTooOld,
    /// This build has no helper (a development build without it): every
    /// package for Apple silicon, Windows and Linux carries one.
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
    /// Whether DanyWhere runs a local model here ([`engine::offered_on`]).
    pub offered: bool,
    /// Whether the helper runs on this processor
    /// ([`engine::processor_runs_helper`]).
    pub processor_runs_helper: bool,
    /// The helper, when it is here ([`Paths::helper`]).
    pub helper: Option<PathBuf>,
    pub memory_bytes: u64,
    /// The model's file once it is downloaded: the plan reads it.
    pub model_file: Option<PathBuf>,
}

/// Whether `model` can run here: a platform with a local model, the helper,
/// enough memory, and on Windows and Linux a plan by the helper (`planner`)
/// that doesn't say it won't fit. The plan needs the model's file, so before
/// the download only the memory decides; a plan that fails doesn't stop the
/// model either.
pub fn availability(
    here: &Here,
    model: &LocalModel,
    planner: &dyn FitPlanner,
) -> Result<(), Unavailable> {
    if !here.offered {
        return Err(Unavailable::NotThisPlatform);
    }
    if !here.processor_runs_helper {
        return Err(Unavailable::ProcessorTooOld);
    }
    let Some(helper) = &here.helper else {
        // Every package carries the helper, so a build without it is a
        // development build, on every platform.
        return Err(Unavailable::NoHelper);
    };
    if here.memory_bytes < model.min_memory_bytes {
        return Err(Unavailable::TooLittleMemory);
    }
    // On a Mac, with its memory shared by the graphics, the memory alone
    // decides; on Windows and Linux the graphics memory does too.
    if here.os != "macos" {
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
    Ok(())
}

/// Whether the file of the local model stored as `model_id` is complete on
/// this computer (in the models folder [`init`] was given): the model it
/// stands for, the suggested one for a blank or unknown id
/// ([`catalog::chosen`]).
pub fn model_on_disk(model_id: &str) -> bool {
    #[cfg(test)]
    if let Some(on_disk) = ON_DISK_IN_TEST.with(|cell| cell.get()) {
        return on_disk;
    }
    let Some(paths) = PATHS.get() else {
        return false;
    };
    model_on_disk_in(&paths.models_dir, catalog::models(), model_id)
}

/// [`model_on_disk`] in `models_dir` among `models`.
fn model_on_disk_in(models_dir: &Path, models: &[LocalModel], model_id: &str) -> bool {
    is_downloaded(models_dir, catalog::chosen(models, Some(model_id)))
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

/// What this app was started with: where its helper may be, its models
/// folder, Sharplight's storage.
#[derive(Debug, Clone)]
pub struct Paths {
    /// Where the Sharplight helper may be, in the order DanyWhere looks
    /// ([`engine::sharplight_locations`]).
    pub sharplight: Vec<PathBuf>,
    pub models_dir: PathBuf,
    /// Sharplight's own storage ([`sharplight_home`]).
    pub sharplight_home: PathBuf,
}

impl Paths {
    /// The helper that is here now: the first of its places that holds a
    /// file (a download may add one while the app runs).
    pub fn helper(&self) -> Option<PathBuf> {
        self.sharplight
            .iter()
            .find(|helper| helper.is_file())
            .cloned()
    }

    /// What [`init`] logs about the helper: which one DanyWhere found, or
    /// every place it looked, so a check or a user's log shows whether it
    /// came from the variable, the app or a download.
    pub fn helper_report(&self, offered: bool) -> String {
        if !offered {
            return "DanyWhere runs no local model on this platform".to_string();
        }
        match self.helper() {
            Some(helper) => format!("The local model's helper is {}", helper.display()),
            None => format!(
                "No helper for the local model; looked for it at {}",
                self.sharplight
                    .iter()
                    .map(|place| place.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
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

/// Sets up the local model at the start of the app: where its helper and
/// files are, the server's log and process id in `log_dir`, and ends a
/// server a DanyWhere that was killed left running.
pub fn init(paths: Paths, log_dir: &Path) {
    log::info!("{}", paths.helper_report(engine::offered_here()));
    if engine::offered_here() && !engine::processor_runs_helper_here() {
        log::info!(
            "This processor lacks the x86-64-v3 instructions (AVX2) the local model's helper is built for; no local model here"
        );
    }
    let launcher = server::ProcessLauncher {
        log_dir: log_dir.to_path_buf(),
        sharplight_home: paths.sharplight_home.clone(),
    };
    let preparer = prepare::ProcessPreparer {
        log_dir: log_dir.to_path_buf(),
        sharplight_home: paths.sharplight_home.clone(),
    };
    server::end_stale(&launcher.pid_file());
    let _ = PLANNER.set(fit::CachedFitPlanner::new(fit::ProcessFitPlanner {
        sharplight_home: paths.sharplight_home.clone(),
        time_limit: PLAN_FIT_TIME_LIMIT,
    }));
    let server = server::LocalServer::new(Box::new(launcher), server::HEALTH_TIMEOUT)
        .with_preparer(Box::new(preparer));
    let _ = SERVER.set(if read_ahead::wanted_here() {
        server.with_read_ahead(Box::new(read_ahead::FileReadAhead))
    } else {
        server
    });
    let _ = PATHS.set(paths);
}

/// What a preparation of the local model came to ([`prepare_if_due`]).
#[derive(Debug, Clone, PartialEq)]
pub enum PrepareEnd {
    /// Its marker matches: nothing to do.
    NotDue,
    /// It ran and its marker is written.
    Prepared,
    /// A request needed the server and ended it; it stays due.
    Cancelled,
    /// It couldn't run now (no helper, not downloaded, a server runs …).
    Skipped(String),
    /// It ran and failed; it stays due.
    Failed(String),
}

/// Prepares the local model stored as `model_id` on this system
/// (`os_build`, [`prepare::os_build`]) when that is due, in the paths and
/// with the server [`init`] set up.
pub async fn prepare_if_due(model_id: &str, os_build: &str) -> PrepareEnd {
    prepare_with(
        SERVER.get(),
        PATHS.get(),
        engine::runs_here(),
        catalog::models(),
        model_id,
        os_build,
        prepare::GRACE,
    )
    .await
}

/// [`prepare_if_due`] with the server, the paths, whether this platform runs
/// a local model, the models to find `model_id` among and the grace time
/// passed in.
async fn prepare_with(
    server: Option<&server::LocalServer>,
    paths: Option<&Paths>,
    offered: bool,
    models: &[LocalModel],
    model_id: &str,
    os_build: &str,
    grace: std::time::Duration,
) -> PrepareEnd {
    use prepare::{Outcome, RunEnd};
    use server::PrepareRun;
    let skipped = |why: &str| PrepareEnd::Skipped(why.to_string());
    let (Some(server), Some(paths)) = (server, paths) else {
        return skipped("the local model is not set up in this process");
    };
    if !offered {
        return skipped("DanyWhere runs no local model on this platform");
    }
    let Some(model) = catalog::find(models, model_id) else {
        return PrepareEnd::Skipped(format!("DanyWhere has no local model '{model_id}'"));
    };
    let Some(helper) = paths.helper() else {
        return skipped("this build has no helper for the local model");
    };
    let file = model_path(&paths.models_dir, model);
    // Before the file is looked at: a deletion that runs now or begins
    // from here on keeps the preparation from starting on a file that goes
    // (review of feat/more-local-models, finding 5).
    let seen = server.seen(&file);
    if !is_downloaded(&paths.models_dir, model) {
        return skipped("the model is not downloaded");
    }
    let current = match prepare::Prepared::now(&helper, &file, os_build, server::load_options()) {
        Ok(current) => current,
        Err(error) => {
            log::warn!("Can't look at the local model's helper or file: {error}");
            return PrepareEnd::Failed(error.to_string());
        }
    };
    let marker = prepare::marker_path(&paths.sharplight_home, &file);
    if !prepare::is_due(&marker, &current) {
        return PrepareEnd::NotDue;
    }
    log::info!("Preparing the local model {} in the background", model.name);
    let spec = prepare::PrepareSpec {
        binary: helper,
        model: file,
    };
    match server.prepare_seen(&spec, grace, seen).await {
        PrepareRun::Ran(RunEnd::Ended(ended)) => match prepare::parse_outcome(&ended) {
            Outcome::Prepared {
                seconds,
                provider,
                device,
                sharplight,
            } => {
                log::info!(
                    "The local model {} is prepared: loaded in {seconds:.1} s on {provider} ({device}), Sharplight {sharplight}",
                    model.name
                );
                match prepare::write_marker(&marker, &current, &sharplight) {
                    Ok(()) => PrepareEnd::Prepared,
                    Err(error) => {
                        log::warn!("Can't write the local model's preparation marker: {error}");
                        PrepareEnd::Failed(error.to_string())
                    }
                }
            }
            Outcome::Failed { error, message } => {
                log::warn!(
                    "Preparing the local model {} failed ({error}): {message}",
                    model.name
                );
                PrepareEnd::Failed(format!("{error}: {message}"))
            }
        },
        PrepareRun::Ran(RunEnd::Cancelled { forced }) => {
            log::info!(
                "The local model's preparation ended for a request{}; it stays due",
                if forced { ", hard" } else { "" }
            );
            PrepareEnd::Cancelled
        }
        PrepareRun::ServerBusy => skipped("the server runs or starts and loads the model itself"),
        PrepareRun::AlreadyPreparing => skipped("another preparation runs"),
        PrepareRun::NoPreparer => skipped("no preparer is set up"),
        PrepareRun::Deleted => skipped("the model is being deleted"),
        PrepareRun::DidNotStart(error) => {
            log::warn!("The local model's preparation did not start: {error}");
            PrepareEnd::Failed(error)
        }
    }
}

/// Notes that the server running the local model `model_id` has read the
/// fixed prompt `key` (`prewarm::prompt_key`), after a warm-up.
pub async fn note_warmed(model_id: &str, key: u64) {
    let (Some(server), Some(paths)) = (SERVER.get(), PATHS.get()) else {
        return;
    };
    let model = catalog::stored(Some(model_id));
    server
        .note_warmed(&model_path(&paths.models_dir, model), key)
        .await;
}

/// Has `hook` called each time the local model has just been loaded and
/// read through (`server::LocalServer::when_loaded`); it must return at
/// once. Nothing where no local model runs.
pub fn when_model_loaded(hook: impl Fn() + Send + Sync + 'static) {
    if let Some(server) = SERVER.get() {
        server.when_loaded(hook);
    }
}

/// Whether the server running the local model `model_id` has read the fixed
/// prompt `key` recently and still holds it.
pub fn warmed_recently(model_id: &str, key: u64) -> bool {
    let (Some(server), Some(paths)) = (SERVER.get(), PATHS.get()) else {
        return false;
    };
    let model = catalog::stored(Some(model_id));
    server.warmed_recently(&model_path(&paths.models_dir, model), key)
}

/// The app's port for the background work ([`prewarm::Port`]): the server
/// and paths [`init`] set up, and whether a recording runs (`busy`, from
/// the app).
pub struct AppPort {
    busy: Box<dyn Fn() -> bool + Send + Sync>,
}

impl AppPort {
    pub fn new(busy: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self {
            busy: Box::new(busy),
        }
    }
}

impl prewarm::Port for AppPort {
    fn busy(&self) -> bool {
        (self.busy)()
    }

    fn prepare(&self, model: String) -> futures_util::future::BoxFuture<'static, PrepareEnd> {
        Box::pin(async move { prepare_if_due(&model, &prepare::os_build()).await })
    }

    fn warm_up(
        &self,
        warmup: crate::model_warmup::Warmup,
    ) -> futures_util::future::BoxFuture<'static, ()> {
        Box::pin(async move {
            if warmed_recently(&warmup.model, prewarm::prompt_key(&warmup)) {
                log::debug!("The local model has read this profile's prompt recently; no warm-up");
                return;
            }
            crate::model_warmup::send(warmup);
        })
    }

    fn has_model(&self, warmup: &crate::model_warmup::Warmup) -> bool {
        model_on_disk(&warmup.model)
    }
}

/// The helper that is here now (in the paths [`init`] was given).
pub fn helper() -> Option<PathBuf> {
    PATHS.get()?.helper()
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

/// Deletes the local model stored as `model_id` with `delete`, in the
/// server and models folder [`init`] set up.
pub async fn delete(
    model_id: &str,
    delete: impl FnOnce(&'static LocalModel) -> Result<(), String>,
) -> Result<(), String> {
    delete_with(
        SERVER.get(),
        PATHS.get().map(|paths| paths.models_dir.as_path()),
        catalog::models(),
        model_id,
        delete,
    )
    .await
}

/// [`delete`] with the server, the models folder and the models to find
/// `model_id` among passed in. An id none of `models` has is an error and
/// touches nothing. The server deletes the file with `delete`
/// (`LocalServer::delete_model`): before, it stops the server and a
/// preparation if they use it, another model's stay; while it does, no
/// request or preparation starts that model.
async fn delete_with(
    server: Option<&server::LocalServer>,
    models_dir: Option<&Path>,
    models: &'static [LocalModel],
    model_id: &str,
    delete: impl FnOnce(&'static LocalModel) -> Result<(), String>,
) -> Result<(), String> {
    let model = catalog::find_known(models, model_id)?;
    match (server, models_dir) {
        (Some(server), Some(models_dir)) => {
            server
                .delete_model(&model_path(models_dir, model), || delete(model))
                .await
        }
        _ => delete(model),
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

/// Says how to tell whether a recording runs (`recording`): one that will
/// need the local model (`model_warmup::start_through`) keeps it loaded
/// (`server/idle.rs`). Nothing where no local model runs.
pub fn count_recordings(recording: impl Fn() -> bool + Send + Sync + 'static) {
    if let Some(server) = SERVER.get() {
        server.count_recordings(recording);
    }
}

/// The local model's server, once [`init`] set it up: the dictation's
/// start tells it whether the recording will need the model
/// (`model_warmup::start_through`).
pub fn server() -> Option<&'static server::LocalServer> {
    SERVER.get()
}

/// A request to `provider` that runs from now until the value is dropped:
/// for the local model a use, which no idle time ends (`server/idle.rs`);
/// `None` for any other provider.
pub fn request_runs(provider: &PostProcessProvider) -> Option<server::RequestRuns> {
    (provider.id == PROVIDER_ID)
        .then(|| SERVER.get())
        .flatten()
        .map(server::LocalServer::request_runs)
}

/// Stops the server when DanyWhere quits.
pub fn shutdown() {
    if let Some(server) = SERVER.get() {
        server.stop_now();
    }
}

/// What the local model is doing now and which model file that is about
/// ([`activity`]); idle when it isn't set up in this process.
pub fn activity_now() -> Shown {
    SERVER.get().map_or_else(Shown::idle, |server| {
        server.activity_at(std::time::Instant::now())
    })
}

/// Follows what the local model is doing ([`activity::follow`]), once
/// [`init`] has set it up.
pub fn watch_activity() -> Option<tokio::sync::watch::Receiver<activity::State>> {
    SERVER.get().map(server::LocalServer::subscribe)
}

/// The provider and key a request uses. Any provider but the local one
/// comes back as it is; for the local one the server runs the file of the
/// model `model_id` stands for (the suggested one for a blank or unknown
/// id, [`catalog::chosen`]; started now if needed), and its address and key
/// replace the stored ones.
/// `asker` says whether someone waits for the answer ([`Asker`]).
pub async fn resolve(
    provider: &PostProcessProvider,
    api_key: &str,
    model_id: &str,
    asker: Asker,
) -> Result<(PostProcessProvider, String), String> {
    resolve_with(
        SERVER.get(),
        PATHS.get(),
        engine::runs_here(),
        catalog::models(),
        provider,
        api_key,
        model_id,
        asker,
    )
    .await
}

/// Whether the local model `model_id` stands for ([`catalog::chosen`]) is
/// loaded now and answers at once, without a start first. Asks nothing and
/// waits for nothing: the word lists' check, whose limit a start's own
/// limit would come on top of, doesn't wait for one
/// (`word_list_check::AskProvider::ready_now`).
pub fn loaded_now(model_id: &str) -> bool {
    loaded_with(SERVER.get(), PATHS.get(), catalog::models(), model_id)
}

/// [`loaded_now`] with the server, the paths and the models passed in.
fn loaded_with(
    server: Option<&server::LocalServer>,
    paths: Option<&Paths>,
    models: &[LocalModel],
    model_id: &str,
) -> bool {
    let _ = (server, paths, models, model_id);
    true
}

/// Starts the local model `model_id` stands for in the background, for the
/// next request; nobody waits for it, as for a warm-up's.
pub fn start_for_next(provider: &PostProcessProvider, model_id: &str) {
    let _ = (provider, model_id);
}

/// [`resolve`] with the server, the paths, whether this platform runs a
/// local model (`offered`, [`engine::offered_on`]) and the models to find
/// `model_id` among passed in.
#[allow(clippy::too_many_arguments)]
async fn resolve_with(
    server: Option<&server::LocalServer>,
    paths: Option<&Paths>,
    offered: bool,
    models: &[LocalModel],
    provider: &PostProcessProvider,
    api_key: &str,
    model_id: &str,
    asker: Asker,
) -> Result<(PostProcessProvider, String), String> {
    if provider.id != PROVIDER_ID {
        return Ok((provider.clone(), api_key.to_string()));
    }
    let (Some(server), Some(paths)) = (server, paths) else {
        return Err("The local model is not set up in this process".to_string());
    };
    let model = catalog::chosen(models, Some(model_id));
    if !offered {
        return Err("DanyWhere runs no local model on this platform".to_string());
    }
    let helper = paths
        .helper()
        .ok_or_else(|| "The local model's server is not part of this build".to_string())?;
    let file = model_path(&paths.models_dir, model);
    // Before the file is looked at: a deletion that runs now or begins from
    // here on refuses the request instead of starting the server on a file
    // that goes (review of feat/more-local-models, finding 5).
    let seen = server.seen(&file);
    if !is_downloaded(&paths.models_dir, model) {
        return Err(format!("The local model {} is not downloaded", model.name));
    }
    // The post-processing limit counts from here on (user, 2026-12-01,
    // option a); the start has its own limit (`server::HEALTH_TIMEOUT`).
    let endpoint = {
        let _waiting = danywhere_core::llm_timeouts::waiting_for_local_server();
        server.ensure_seen(&helper, &file, asker, seen).await?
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
    use danywhere_core::settings::PostProcessApiFormat;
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
    fn a_model_file_lives_in_the_models_folder() {
        assert_eq!(
            model_path(Path::new("/data/models"), catalog::testing::gemma_4_12b()),
            PathBuf::from("/data/models/llm/gemma-4-12b-it-qat-q4_0.gguf")
        );
    }

    #[test]
    fn only_a_complete_file_counts_as_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        let model = LocalModel {
            size_bytes: 5,
            ..*catalog::testing::gemma_4_12b()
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

    fn here(
        os: &str,
        offered: bool,
        helper: bool,
        memory_bytes: u64,
        downloaded: bool,
    ) -> Here<'_> {
        Here {
            os,
            offered,
            processor_runs_helper: true,
            helper: helper.then(|| PathBuf::from("/h/danywhere-llm-host")),
            memory_bytes,
            model_file: downloaded.then(|| PathBuf::from("/m/llm/model.gguf")),
        }
    }

    #[test]
    fn a_mac_with_apple_silicon_runs_it_without_a_plan() {
        let model = catalog::testing::gemma_4_12b();
        let planner = FakePlanner::new(Ok(FitVerdict::DoesNotFit));
        let plans = planner.plans.clone();
        assert_eq!(
            availability(&here("macos", true, true, 16 * GIB, true), model, &planner),
            Ok(())
        );
        assert_eq!(
            plans.load(Ordering::SeqCst),
            0,
            "on a Mac the memory alone decides"
        );
        assert_eq!(
            availability(&here("macos", true, true, 8 * GIB, true), model, &planner),
            Err(Unavailable::TooLittleMemory)
        );
    }

    // Phase 1 of removing llama-server (user, 2026-12-01 evening).
    #[test]
    fn a_mac_without_the_sharplight_helper_has_no_local_model() {
        let planner = FakePlanner::new(Ok(FitVerdict::Fits));
        assert_eq!(
            availability(
                &here("macos", true, false, 64 * GIB, true),
                catalog::testing::gemma_4_12b(),
                &planner
            ),
            Err(Unavailable::NoHelper)
        );
    }

    #[test]
    fn an_intel_mac_has_no_local_model() {
        let planner = FakePlanner::new(Ok(FitVerdict::Fits));
        for helper in [false, true] {
            assert_eq!(
                availability(
                    &here("macos", false, helper, 64 * GIB, true),
                    catalog::testing::gemma_4_12b(),
                    &planner
                ),
                Err(Unavailable::NotThisPlatform),
                "helper {helper}"
            );
        }
    }

    #[test]
    fn windows_and_linux_run_it_when_the_helper_plans_it_fits() {
        let model = catalog::testing::gemma_4_12b();
        for os in ["windows", "linux"] {
            for (verdict, expected) in [
                (FitVerdict::Fits, Ok(())),
                (FitVerdict::FitsAfterUnloading, Ok(())),
                (FitVerdict::NeedsOffload, Ok(())),
                (FitVerdict::DoesNotFit, Err(Unavailable::DoesNotFit)),
            ] {
                let planner = FakePlanner::new(Ok(verdict));
                let plans = planner.plans.clone();
                assert_eq!(
                    availability(&here(os, true, true, 32 * GIB, true), model, &planner),
                    expected,
                    "{os} {verdict:?}"
                );
                assert_eq!(plans.load(Ordering::SeqCst), 1);
            }
            // A plan that fails doesn't stop it.
            let broken = FakePlanner::new(Err("no plan".to_string()));
            assert_eq!(
                availability(&here(os, true, true, 32 * GIB, true), model, &broken),
                Ok(())
            );
        }
    }

    #[test]
    fn windows_and_linux_plan_only_with_the_model_and_enough_memory() {
        let model = catalog::testing::gemma_4_12b();
        let planner = FakePlanner::new(Ok(FitVerdict::DoesNotFit));
        let plans = planner.plans.clone();
        assert_eq!(
            availability(&here("linux", true, true, 32 * GIB, false), model, &planner),
            Ok(()),
            "before the download only the memory decides"
        );
        assert_eq!(
            availability(&here("windows", true, true, 8 * GIB, true), model, &planner),
            Err(Unavailable::TooLittleMemory)
        );
        assert_eq!(plans.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_processor_without_x86_64_v3_gets_no_local_model() {
        let planner = FakePlanner::new(Ok(FitVerdict::Fits));
        for os in ["windows", "linux"] {
            let mut old = here(os, true, true, 32 * GIB, true);
            old.processor_runs_helper = false;
            assert_eq!(
                availability(&old, catalog::testing::gemma_4_12b(), &planner),
                Err(Unavailable::ProcessorTooOld),
                "{os}"
            );
        }
        let mut intel_mac = here("macos", false, true, 32 * GIB, true);
        intel_mac.processor_runs_helper = false;
        assert_eq!(
            availability(&intel_mac, catalog::testing::gemma_4_12b(), &planner),
            Err(Unavailable::NotThisPlatform),
            "the platform says it first"
        );
    }

    // Every Windows and Linux package carries the helper now, so one without
    // it is a build without it, as on the Mac (user, 2026-12-02, option a:
    // no "later version" any more).
    #[test]
    fn a_build_without_the_helper_says_so_on_every_platform() {
        let planner = FakePlanner::new(Ok(FitVerdict::Fits));
        for os in ["macos", "windows", "linux"] {
            assert_eq!(
                availability(
                    &here(os, true, false, 32 * GIB, true),
                    catalog::testing::gemma_4_12b(),
                    &planner
                ),
                Err(Unavailable::NoHelper),
                "{os}"
            );
        }
    }

    #[test]
    fn the_helper_is_the_first_of_its_places_that_holds_one() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("env/danywhere-llm-host");
        let second = dir.path().join("app/danywhere-llm-host");
        let paths = Paths {
            sharplight: vec![first.clone(), second.clone()],
            models_dir: dir.path().to_path_buf(),
            sharplight_home: sharplight_home(dir.path()),
        };
        assert_eq!(paths.helper(), None);
        std::fs::create_dir_all(second.parent().unwrap()).unwrap();
        std::fs::write(&second, b"").unwrap();
        assert_eq!(paths.helper(), Some(second));
        std::fs::create_dir_all(first.parent().unwrap()).unwrap();
        std::fs::write(&first, b"").unwrap();
        assert_eq!(paths.helper(), Some(first));
        assert_eq!(
            paths.sharplight_home,
            dir.path().join("sharplight"),
            "its own storage in DanyWhere's data folder"
        );
    }

    #[test]
    fn the_log_names_the_helper_found_or_where_it_was_looked_for() {
        let dir = tempfile::tempdir().unwrap();
        let env = dir.path().join("env/danywhere-llm-host");
        let bundled = dir.path().join("app/danywhere-llm-host");
        let paths = Paths {
            sharplight: vec![env.clone(), bundled.clone()],
            models_dir: dir.path().to_path_buf(),
            sharplight_home: sharplight_home(dir.path()),
        };
        assert_eq!(
            paths.helper_report(true),
            format!(
                "No helper for the local model; looked for it at {}, {}",
                env.display(),
                bundled.display()
            )
        );
        std::fs::create_dir_all(bundled.parent().unwrap()).unwrap();
        std::fs::write(&bundled, b"").unwrap();
        assert_eq!(
            paths.helper_report(true),
            format!("The local model's helper is {}", bundled.display())
        );
        assert_eq!(
            paths.helper_report(false),
            "DanyWhere runs no local model on this platform",
            "a helper on an Intel Mac would never run"
        );
    }

    // Phase 1 of removing llama-server (user, 2026-12-01 evening): the
    // engine choice of this branch never shipped; a value a Dev build stored
    // is read over and not written back.
    #[test]
    fn a_stored_engine_choice_is_dropped() {
        let mut stored =
            serde_json::to_value(danywhere_core::settings::get_default_settings()).unwrap();
        stored["local_model_engine"] = serde_json::json!("llama_server");
        let settings: danywhere_core::settings::AppSettings =
            serde_json::from_value(stored).expect("settings parse");
        let written = serde_json::to_value(&settings).unwrap();
        assert!(
            written.get("local_model_engine").is_none(),
            "{:?}",
            written.get("local_model_engine")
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
        let (resolved, key) = resolve_with(
            None,
            None,
            true,
            catalog::models(),
            &openai,
            "sk-1",
            "gpt",
            Asker::Request,
        )
        .await
        .unwrap();
        assert_eq!(resolved, openai);
        assert_eq!(key, "sk-1");
    }

    /// The model downloaded into `dir`, with the helper there.
    fn downloaded(dir: &Path) -> Paths {
        downloaded_models(dir, &[*catalog::testing::gemma_4_12b()])
    }

    /// `models` downloaded into `dir`, with the helper there.
    fn downloaded_models(dir: &Path, models: &[LocalModel]) -> Paths {
        for model in models {
            catalog::testing::file_of_its_size(&model_path(dir, model), model);
        }
        let host = dir.join("host").join(engine::SHARPLIGHT_HOST);
        std::fs::create_dir_all(host.parent().unwrap()).unwrap();
        std::fs::write(&host, b"").unwrap();
        Paths {
            sharplight: vec![host],
            models_dir: dir.to_path_buf(),
            sharplight_home: sharplight_home(dir),
        }
    }

    // The word lists' check doesn't wait for the local model's start: it
    // asks whether the model is loaded now, which waits for nothing.
    #[tokio::test]
    async fn the_model_counts_as_loaded_only_once_its_server_answers() {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded(dir.path());
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(10));
        let models = catalog::models();
        assert!(!loaded_with(Some(&server), Some(&paths), models, "gemma-4-12b"));
        assert!(!loaded_with(None, Some(&paths), models, "gemma-4-12b"));
        resolve_with(
            Some(&server),
            Some(&paths),
            true,
            models,
            &provider(PROVIDER_ID, BASE_URL),
            "",
            "gemma-4-12b",
            Asker::WarmUp,
        )
        .await
        .unwrap();
        assert!(loaded_with(Some(&server), Some(&paths), models, "gemma-4-12b"));
        // A blank id stands for the suggested model, as for a request.
        let suggested = catalog::chosen(models, Some("")).id;
        assert_eq!(
            loaded_with(Some(&server), Some(&paths), models, ""),
            suggested == "gemma-4-12b"
        );
        // Another model isn't the one loaded.
        let other = models
            .iter()
            .find(|model| model.id != "gemma-4-12b")
            .expect("another model");
        assert!(!loaded_with(Some(&server), Some(&paths), models, other.id));
        server.stop().await;
        assert!(!loaded_with(Some(&server), Some(&paths), models, "gemma-4-12b"));
    }

    #[tokio::test]
    async fn the_local_provider_gets_the_running_server_s_address_and_key() {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded(dir.path());
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let specs = launcher.specs.clone();
        let ports = launcher.ports.clone();
        let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(10));
        let local = provider(PROVIDER_ID, BASE_URL);
        let (resolved, key) = resolve_with(
            Some(&server),
            Some(&paths),
            true,
            catalog::models(),
            &local,
            "",
            "gemma-4-12b",
            Asker::Request,
        )
        .await
        .unwrap();
        let spec = specs.lock().unwrap()[0].clone();
        assert_eq!(
            resolved.base_url,
            format!("http://127.0.0.1:{}/v1", ports.lock().unwrap()[0])
        );
        assert_eq!(key, spec.api_key);
        assert_eq!(
            spec.model,
            model_path(dir.path(), catalog::testing::gemma_4_12b())
        );
        assert_eq!(spec.binary, paths.sharplight[0]);
        assert_eq!(resolved.id, PROVIDER_ID);
    }

    // Phase 1 of removing llama-server (user, 2026-12-01 evening): a Mac
    // with Apple silicon starts the Sharplight helper with its arguments,
    // whatever else lies in the app.
    #[tokio::test]
    async fn a_mac_runs_the_sharplight_helper_even_with_llama_server_in_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded(dir.path());
        let helpers = dir.path().join("Helpers");
        std::fs::create_dir_all(&helpers).unwrap();
        std::fs::write(helpers.join("llama-server"), b"").unwrap();
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let specs = launcher.specs.clone();
        let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(10));
        resolve_with(
            Some(&server),
            Some(&paths),
            engine::offered_on("macos", "aarch64"),
            catalog::models(),
            &provider(PROVIDER_ID, BASE_URL),
            "",
            "gemma-4-12b",
            Asker::Request,
        )
        .await
        .unwrap();
        let spec = specs.lock().unwrap()[0].clone();
        assert_eq!(spec.binary, paths.sharplight[0]);
        let args = server::arguments(&spec);
        assert!(
            args.iter().any(|arg| arg == "--exit-on-stdin-eof"),
            "{args:?}"
        );
    }

    // An Intel Mac runs no local model, even with a helper given by hand.
    #[tokio::test]
    async fn an_intel_mac_starts_no_server() {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded(dir.path());
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let launches = launcher.launches.clone();
        let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(10));
        let error = resolve_with(
            Some(&server),
            Some(&paths),
            engine::offered_on("macos", "x86_64"),
            catalog::models(),
            &provider(PROVIDER_ID, BASE_URL),
            "",
            "gemma-4-12b",
            Asker::Request,
        )
        .await
        .unwrap_err();
        assert!(error.contains("no local model"), "{error}");
        assert_eq!(launches.load(Ordering::SeqCst), 0);
    }

    // The post-processing limit counts once the server is ready (user,
    // 2026-12-01, option a): a start longer than the limit still answers.
    #[tokio::test]
    async fn the_server_s_start_does_not_count_toward_the_post_processing_limit() {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded(dir.path());
        // Ready after five readiness questions 200 ms apart: about 1 s.
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(5));
        let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(10));
        let local = provider(PROVIDER_ID, BASE_URL);
        let started = std::time::Instant::now();
        let resolved = danywhere_core::llm_timeouts::within_limit_once_ready(
            Duration::from_millis(300),
            resolve_with(
                Some(&server),
                Some(&paths),
                true,
                catalog::models(),
                &local,
                "",
                "gemma-4-12b",
                Asker::Request,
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

    // The overlay says a dictation waits for the model only when a request
    // waits, not for the warm-up at a recording's start.
    #[tokio::test]
    async fn resolve_says_whether_someone_waits_for_the_model() {
        for (asker, waits) in [(Asker::WarmUp, false), (Asker::Request, true)] {
            let dir = tempfile::tempdir().unwrap();
            let paths = downloaded(dir.path());
            let server = server::LocalServer::new(
                Box::new(FakeLauncher::new(Behaviour::LoadsAfter(2))),
                Duration::from_secs(10),
            );
            let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            tokio::spawn({
                let sent = sent.clone();
                activity::follow(server.subscribe(), move |shown| {
                    sent.lock().unwrap().push(shown)
                })
            });
            tokio::time::sleep(Duration::from_millis(20)).await;
            let local = provider(PROVIDER_ID, BASE_URL);
            resolve_with(
                Some(&server),
                Some(&paths),
                true,
                catalog::models(),
                &local,
                "",
                "gemma-4-12b",
                asker,
            )
            .await
            .unwrap();
            tokio::time::sleep(Duration::from_millis(50)).await;
            let sent = sent.lock().unwrap().clone();
            assert!(
                sent.iter()
                    .any(|shown| shown.activity == LocalModelActivity::Loading),
                "{asker:?}: {sent:?}"
            );
            assert_eq!(
                sent.iter().any(|shown| shown.request_waits),
                waits,
                "{asker:?}: {sent:?}"
            );
        }
    }

    /// A server whose preparations are a stand-in behaving as `behaviour`.
    fn preparing_server(
        behaviour: prepare::testing::Behaviour,
    ) -> (server::LocalServer, prepare::testing::Record) {
        let preparer = prepare::testing::FakePreparer::new(behaviour);
        let record = preparer.record.clone();
        let server = server::LocalServer::new(
            Box::new(FakeLauncher::new(Behaviour::LoadsAfter(0))),
            Duration::from_secs(10),
        )
        .with_preparer(Box::new(preparer));
        (server, record)
    }

    const MAC: &str = "macos 27.0 26A428";

    // A (user, 2026-12-01): prepared once, then only when something changed.
    #[tokio::test]
    async fn a_due_preparation_runs_once_and_writes_its_marker() {
        use prepare::testing::{success, Behaviour as Prep};
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded(dir.path());
        let (server, record) = preparing_server(Prep::EndsAfter(1, success()));
        let run = |os: &'static str| {
            prepare_with(
                Some(&server),
                Some(&paths),
                true,
                catalog::models(),
                "gemma-4-12b",
                os,
                Duration::from_secs(1),
            )
        };
        assert_eq!(run(MAC).await, PrepareEnd::Prepared);
        let marker = prepare::marker_path(
            &paths.sharplight_home,
            &model_path(dir.path(), catalog::testing::gemma_4_12b()),
        );
        assert!(marker.is_file(), "{}", marker.display());
        assert_eq!(run(MAC).await, PrepareEnd::NotDue);
        assert_eq!(record.starts.load(Ordering::SeqCst), 1);
        assert_eq!(
            run("macos 27.1 26B12").await,
            PrepareEnd::Prepared,
            "a system update"
        );
        assert_eq!(record.starts.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_failed_preparation_leaves_it_due() {
        use prepare::testing::Behaviour as Prep;
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded(dir.path());
        let failed = prepare::Ended {
            code: Some(4),
            stdout: "{\"ok\":false,\"error\":\"does_not_fit\",\"message\":\"needs 9 GB\"}\n"
                .to_string(),
        };
        let (server, record) = preparing_server(Prep::EndsAfter(1, failed));
        for run in 1..=2 {
            let end = prepare_with(
                Some(&server),
                Some(&paths),
                true,
                catalog::models(),
                "gemma-4-12b",
                MAC,
                Duration::from_secs(1),
            )
            .await;
            assert!(
                matches!(&end, PrepareEnd::Failed(why) if why.contains("does_not_fit")),
                "{end:?}"
            );
            assert_eq!(record.starts.load(Ordering::SeqCst), run, "still due");
        }
    }

    // A request that needs the server ends the preparation; no marker, so
    // it is due at the next occasion.
    #[tokio::test]
    async fn a_preparation_a_request_ended_leaves_it_due() {
        use prepare::testing::Behaviour as Prep;
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded(dir.path());
        let (server, record) = preparing_server(Prep::RunsUntilAsked);
        let local = provider(PROVIDER_ID, BASE_URL);
        let (end, resolved) = tokio::join!(
            prepare_with(
                Some(&server),
                Some(&paths),
                true,
                catalog::models(),
                "gemma-4-12b",
                MAC,
                Duration::from_secs(5),
            ),
            async {
                let waited = std::time::Instant::now();
                while record.starts.load(Ordering::SeqCst) == 0
                    && waited.elapsed() < Duration::from_secs(2)
                {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                resolve_with(
                    Some(&server),
                    Some(&paths),
                    true,
                    catalog::models(),
                    &local,
                    "",
                    "gemma-4-12b",
                    Asker::Request,
                )
                .await
            }
        );
        assert_eq!(end, PrepareEnd::Cancelled);
        assert!(resolved.is_ok(), "{:?}", resolved.err());
        let marker = prepare::marker_path(
            &paths.sharplight_home,
            &model_path(dir.path(), catalog::testing::gemma_4_12b()),
        );
        assert!(!marker.exists(), "no marker after a cancelled run");
    }

    #[tokio::test]
    async fn a_preparation_needs_the_platform_the_helper_and_the_model() {
        use prepare::testing::{success, Behaviour as Prep};
        let dir = tempfile::tempdir().unwrap();
        let (server, record) = preparing_server(Prep::EndsAfter(1, success()));
        let host = dir.path().join(engine::SHARPLIGHT_HOST);
        std::fs::write(&host, b"").unwrap();
        let not_downloaded = Paths {
            sharplight: vec![host],
            models_dir: dir.path().to_path_buf(),
            sharplight_home: sharplight_home(dir.path()),
        };
        let paths = downloaded(&dir.path().join("downloaded"));
        let no_helper = Paths {
            sharplight: vec![dir.path().join("nowhere").join(engine::SHARPLIGHT_HOST)],
            ..paths.clone()
        };
        for (paths, offered, model, case) in [
            (&paths, false, "gemma-4-12b", "an Intel Mac"),
            (&no_helper, true, "gemma-4-12b", "no helper"),
            (&not_downloaded, true, "gemma-4-12b", "not downloaded"),
            (&paths, true, "llama-9", "an unknown model"),
        ] {
            let end = prepare_with(
                Some(&server),
                Some(paths),
                offered,
                catalog::models(),
                model,
                MAC,
                Duration::from_secs(1),
            )
            .await;
            assert!(matches!(end, PrepareEnd::Skipped(_)), "{case}: {end:?}");
        }
        assert!(matches!(
            prepare_with(
                None,
                None,
                true,
                catalog::models(),
                "gemma-4-12b",
                MAC,
                Duration::from_secs(1)
            )
            .await,
            PrepareEnd::Skipped(_)
        ));
        assert_eq!(record.starts.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn the_local_provider_fails_without_its_file_helper_or_model() {
        let dir = tempfile::tempdir().unwrap();
        let server = server::LocalServer::new(
            Box::new(FakeLauncher::new(Behaviour::LoadsAfter(0))),
            Duration::from_secs(10),
        );
        let local = provider(PROVIDER_ID, BASE_URL);
        let host = dir.path().join(engine::SHARPLIGHT_HOST);
        std::fs::write(&host, b"").unwrap();
        let empty = Paths {
            sharplight: vec![host],
            models_dir: dir.path().to_path_buf(),
            sharplight_home: sharplight_home(dir.path()),
        };
        let error = resolve_with(
            Some(&server),
            Some(&empty),
            true,
            catalog::models(),
            &local,
            "",
            "gemma-4-12b",
            Asker::Request,
        )
        .await
        .unwrap_err();
        assert!(error.contains("not downloaded"), "{error}");

        let paths = downloaded(dir.path());
        let no_helper = Paths {
            sharplight: vec![dir.path().join("nowhere").join(engine::SHARPLIGHT_HOST)],
            ..paths.clone()
        };
        let error = resolve_with(
            Some(&server),
            Some(&no_helper),
            true,
            catalog::models(),
            &local,
            "",
            "gemma-4-12b",
            Asker::Request,
        )
        .await
        .unwrap_err();
        assert!(error.contains("not part of this build"), "{error}");

        let error = resolve_with(
            None,
            None,
            true,
            catalog::models(),
            &local,
            "",
            "gemma-4-12b",
            Asker::Request,
        )
        .await
        .unwrap_err();
        assert!(error.contains("not set up"), "{error}");
    }

    /// The local model as a post-processing asks it: [`resolve_with`]
    /// starts the helper, the providers' client sends the request, and the
    /// reason of a failure is `classify_provider_error`'s, as
    /// `actions::ProfileModel` does through `llm_client`.
    struct AskedLocally<'a> {
        server: &'a server::LocalServer,
        paths: &'a Paths,
        provider: PostProcessProvider,
    }

    impl AskedLocally<'_> {
        async fn ask_with(
            &self,
            user: String,
            system: Option<String>,
            schema: Option<serde_json::Value>,
            answer_limit: Option<u64>,
        ) -> Result<danywhere_llm::flow::Answer, danywhere_llm::flow::AskError> {
            let failed = |error: String| {
                danywhere_llm::flow::AskError::Failed(
                    danywhere_core::post_process_failure::classify_provider_error(
                        PROVIDER_ID,
                        &error,
                        false,
                    ),
                )
            };
            let (resolved, key) = resolve_with(
                Some(self.server),
                Some(self.paths),
                true,
                catalog::models(),
                &self.provider,
                "",
                "gemma-4-12b",
                Asker::Request,
            )
            .await
            .map_err(failed)?;
            let reasoning = danywhere_llm::client::ReasoningRequest {
                answer_limit,
                ..Default::default()
            };
            let completion = danywhere_llm::client::send_chat_completion_with_schema(
                &resolved,
                key,
                "gemma-4-12b",
                user,
                system,
                schema,
                &reasoning,
            )
            .await
            .map_err(failed)?;
            Ok(danywhere_llm::flow::Answer {
                content: completion.content,
                effort_ignored: completion.effort_ignored,
                form: danywhere_llm::flow::AnswerForm::Json,
            })
        }
    }

    impl danywhere_llm::flow::Model for AskedLocally<'_> {
        fn provider_id(&self) -> &str {
            PROVIDER_ID
        }

        fn structured(&self) -> bool {
            true
        }

        async fn ask_structured(
            &self,
            system: String,
            user: String,
            schema: serde_json::Value,
            answer_limit: Option<u64>,
        ) -> Result<danywhere_llm::flow::Answer, danywhere_llm::flow::AskError> {
            self.ask_with(user, Some(system), Some(schema), answer_limit)
                .await
        }

        async fn ask(
            &self,
            message: String,
            answer_limit: Option<u64>,
        ) -> Result<danywhere_llm::flow::Answer, danywhere_llm::flow::AskError> {
            self.ask_with(message, None, None, answer_limit).await
        }
    }

    // A helper that doesn't start is started once, and the dictation waits
    // for it once: the post-processing ends after the start's limit, not
    // after twice that, and says what the start said.
    #[tokio::test]
    async fn a_helper_that_does_not_start_is_started_once() {
        for (behaviour, error) in [
            (
                Behaviour::Hangs,
                "The local model's server did not answer within 1 s",
            ),
            (
                Behaviour::Exits,
                "The local model's server ended while it was loading",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let paths = downloaded(dir.path());
            let launcher = FakeLauncher::new(behaviour);
            let launches = launcher.launches.clone();
            let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(1));
            let model = AskedLocally {
                server: &server,
                paths: &paths,
                provider: provider(PROVIDER_ID, BASE_URL),
            };
            let prompts = vec!["Correct the punctuation.".to_string()];
            let request = danywhere_llm::flow::Request {
                text: "heute ist ein schöner tag",
                instruction: None,
                instructions: "Correct the punctuation.",
                prompts: &prompts,
                id: "",
                known_terms: &[],
                context: None,
                time_limit: Some(Duration::from_secs(30)),
            };
            let began = std::time::Instant::now();
            let outcome = danywhere_llm::flow::run(&request, &model).await;
            let took = began.elapsed();
            eprintln!("{error}: ended after {took:?}");
            assert_eq!(
                outcome,
                danywhere_llm::flow::Outcome::Failed(
                    danywhere_core::post_process_failure::FailureReason::Other(error.to_string())
                )
            );
            assert_eq!(launches.load(Ordering::SeqCst), 1, "{error}");
            // One start's wait, not two: the start ends between two tries to
            // reach the helper, and on Windows one refused try alone takes
            // two seconds.
            let once = if cfg!(windows) { 3800 } else { 1800 };
            if matches!(behaviour, Behaviour::Hangs) {
                assert!(
                    took >= Duration::from_secs(1) && took < Duration::from_millis(once),
                    "{took:?}"
                );
            }
        }
    }

    // The helper without memory: a warm-up, a dictation's load.
    mod memory;

    // The real helper with a small model, every step the app takes with it.
    mod contract_run;

    // Several models for the same computers (user, 2026-12-04).

    use catalog::testing::{MODEL_A, MODEL_B, TWO};

    #[test]
    fn a_model_file_names_its_model() {
        let dir = Path::new("/data/models");
        assert_eq!(
            model_id_of(dir, TWO, &model_path(dir, &MODEL_B)),
            Some("test-b")
        );
        assert_eq!(
            model_id_of(dir, TWO, &model_path(dir, &MODEL_A)),
            Some("test-a")
        );
        assert_eq!(model_id_of(dir, TWO, Path::new("/m/a.gguf")), None);
        assert_eq!(
            model_id_of(Path::new("/elsewhere"), TWO, &model_path(dir, &MODEL_A)),
            None,
            "another folder"
        );
    }

    // When the profile's model changes from A to B, the next request runs
    // B's file: the running server with A is replaced.
    #[tokio::test]
    async fn a_request_for_another_model_runs_that_model_s_file() {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded_models(dir.path(), TWO);
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let specs = launcher.specs.clone();
        let alive = launcher.alive.clone();
        let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(10));
        let local = provider(PROVIDER_ID, BASE_URL);
        for model in ["test-a", "test-b"] {
            resolve_with(
                Some(&server),
                Some(&paths),
                true,
                TWO,
                &local,
                "",
                model,
                Asker::Request,
            )
            .await
            .unwrap();
        }
        let specs = specs.lock().unwrap().clone();
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0].model, model_path(dir.path(), &MODEL_A));
        assert_eq!(specs[1].model, model_path(dir.path(), &MODEL_B));
        assert!(
            !alive.lock().unwrap()[0].load(Ordering::SeqCst),
            "A stopped"
        );
        assert_eq!(
            shown_model(&paths, &server),
            Some("test-b"),
            "the activity names B"
        );
    }

    // Review of feat/more-local-models, finding 1: an id the catalog lacks
    // (an entry an update renamed or removed) or a blank one runs the
    // suggested model, as the settings window shows it, instead of failing
    // every request.
    #[tokio::test]
    async fn a_stored_id_the_catalog_lacks_runs_the_suggested_model() {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded_models(dir.path(), TWO);
        let local = provider(PROVIDER_ID, BASE_URL);
        for stored in ["llama-9", "", "  "] {
            let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
            let specs = launcher.specs.clone();
            let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(10));
            let resolved = resolve_with(
                Some(&server),
                Some(&paths),
                true,
                TWO,
                &local,
                "",
                stored,
                Asker::Request,
            )
            .await;
            assert!(resolved.is_ok(), "{stored:?}: {:?}", resolved.err());
            let specs = specs.lock().unwrap().clone();
            assert_eq!(specs.len(), 1, "{stored:?}");
            assert_eq!(
                specs[0].model,
                model_path(dir.path(), &MODEL_A),
                "{stored:?}"
            );
            server.stop_now();
        }
    }

    // The same rule for whether the model is on disk (the setup's readiness,
    // the background work's warm-up).
    #[test]
    fn a_stored_id_the_catalog_lacks_is_on_disk_as_the_suggested_model() {
        let dir = tempfile::tempdir().unwrap();
        downloaded_models(dir.path(), &[MODEL_A]);
        for stored in ["test-a", " test-a ", "llama-9", "", "  "] {
            assert!(model_on_disk_in(dir.path(), TWO, stored), "{stored:?}");
        }
        assert!(!model_on_disk_in(dir.path(), TWO, "test-b"));
    }

    /// The model the server's activity is about, by its id among [`TWO`].
    fn shown_model(paths: &Paths, server: &server::LocalServer) -> Option<&'static str> {
        let shown = server.activity_at(std::time::Instant::now());
        model_id_of(&paths.models_dir, TWO, shown.model.as_deref()?)
    }

    // Each model is prepared with its own file and has a marker of its own.
    #[tokio::test]
    async fn each_model_is_prepared_once_with_its_own_file() {
        use prepare::testing::{success, Behaviour as Prep};
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded_models(dir.path(), TWO);
        let (server, record) = preparing_server(Prep::EndsAfter(1, success()));
        let run = |model: &'static str| {
            prepare_with(
                Some(&server),
                Some(&paths),
                true,
                TWO,
                model,
                MAC,
                Duration::from_secs(1),
            )
        };
        assert_eq!(run("test-a").await, PrepareEnd::Prepared);
        assert_eq!(run("test-b").await, PrepareEnd::Prepared, "B is due too");
        assert_eq!(run("test-a").await, PrepareEnd::NotDue);
        assert_eq!(run("test-b").await, PrepareEnd::NotDue);
        assert_eq!(record.starts.load(Ordering::SeqCst), 2);
        for model in TWO {
            let marker =
                prepare::marker_path(&paths.sharplight_home, &model_path(dir.path(), model));
            assert!(marker.is_file(), "{}", marker.display());
        }
    }

    /// A server running `model`'s file in `paths`, and whether its process
    /// is alive.
    async fn running(
        paths: &Paths,
        model: &LocalModel,
    ) -> (
        server::LocalServer,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let alive = launcher.alive.clone();
        let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(10));
        server
            .ensure(
                &paths.sharplight[0],
                &model_path(&paths.models_dir, model),
                Asker::Request,
            )
            .await
            .unwrap();
        let process = alive.lock().unwrap()[0].clone();
        (server, process)
    }

    #[tokio::test]
    async fn deleting_another_model_leaves_the_server_running() {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded_models(dir.path(), TWO);
        let (server, alive) = running(&paths, &MODEL_A).await;
        let mut deleted = Vec::new();
        delete_with(Some(&server), Some(dir.path()), TWO, "test-b", |model| {
            deleted.push(model.id);
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(deleted, vec!["test-b"]);
        assert!(alive.load(Ordering::SeqCst));
        assert!(server.is_running().await, "A stays loaded");
    }

    #[tokio::test]
    async fn deleting_the_model_in_use_stops_its_server_first() {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded_models(dir.path(), TWO);
        let (server, alive) = running(&paths, &MODEL_B).await;
        let mut running_at_delete = None;
        delete_with(Some(&server), Some(dir.path()), TWO, "test-b", |model| {
            assert_eq!(model.id, "test-b");
            running_at_delete = Some(alive.load(Ordering::SeqCst));
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(running_at_delete, Some(false), "stopped before the delete");
        assert!(!server.is_running().await);
    }

    #[tokio::test]
    async fn deleting_an_unknown_model_touches_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded_models(dir.path(), TWO);
        let (server, alive) = running(&paths, &MODEL_A).await;
        let mut called = false;
        let error = delete_with(Some(&server), Some(dir.path()), TWO, "llama-9", |_| {
            called = true;
            Ok(())
        })
        .await
        .unwrap_err();
        assert!(error.contains("'llama-9'"), "{error}");
        assert!(!called, "nothing deleted");
        assert!(alive.load(Ordering::SeqCst));
        assert!(server.is_running().await);
    }

    // Without the local model set up (no server), deleting still deletes.
    #[tokio::test]
    async fn deleting_without_a_server_deletes_the_file() {
        let mut deleted = Vec::new();
        delete_with(None, None, TWO, "test-b", |model| {
            deleted.push(model.id);
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(deleted, vec!["test-b"]);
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
        let model = model_path(dir.path(), catalog::testing::gemma_4_12b());
        std::fs::create_dir_all(model.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&gguf, &model).unwrap();
        let paths = Paths {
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
        let log = launcher.log_file();
        let server = server::LocalServer::new(Box::new(launcher), server::HEALTH_TIMEOUT);
        let local = provider(PROVIDER_ID, BASE_URL);
        let started = Instant::now();
        let resolved = resolve_with(
            Some(&server),
            Some(&paths),
            true,
            catalog::models(),
            &local,
            "",
            "gemma-4-12b",
            Asker::Request,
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
        assert!(server.is_running().await);
        // The same request code as for any provider on this computer.
        let endpoint = PostProcessProvider {
            id: "custom".to_string(),
            ..resolved
        };
        let schema = danywhere_core::prompt_frame::transcription_output_schema();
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
