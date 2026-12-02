//! DanyWhere: post-processing with a language model on this computer
//! (sidecar note `qa/2026-11-28_1346_auftrag-lokales-modell.md`).
//!
//! The model runs in llama.cpp's llama-server, shipped in the app's
//! `Contents/Helpers` (`src-tauri/macos/llama-server/build.sh`) and started
//! by DanyWhere ([`server`]). Its file is downloaded like a speech model.
//! The provider [`PROVIDER_ID`] stores no address of its own: every request
//! to it goes through [`resolve`], which starts the server when needed and
//! puts the server's address and key into the request.

pub mod catalog;
pub mod server;

use catalog::LocalModel;
use danywhere_core::settings::PostProcessProvider;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The post-processing provider of the local model.
pub const PROVIDER_ID: &str = "local";

/// What the provider stores as its base URL. It points at this computer
/// (so the settings say "On this Mac" and a recording warms it up) on port
/// 0, which nothing can reach: [`resolve`] puts the running server's
/// address in its place.
pub const BASE_URL: &str = "http://127.0.0.1:0/v1";

/// The helper's file name in `Contents/Helpers`.
pub const HELPER_NAME: &str = "llama-server";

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
    /// Stage 1 runs on Macs with Apple silicon only.
    NotThisPlatform,
    /// This build has no llama-server (a development build without it).
    NoHelper,
    /// Less memory than the model needs.
    TooLittleMemory,
}

/// Whether `model` can run here: on a Mac with Apple silicon
/// (`apple_silicon`), with the helper in this build, with enough memory.
pub fn availability(
    apple_silicon: bool,
    helper_present: bool,
    memory_bytes: u64,
    model: &LocalModel,
) -> Result<(), Unavailable> {
    if !apple_silicon {
        return Err(Unavailable::NotThisPlatform);
    }
    if !helper_present {
        return Err(Unavailable::NoHelper);
    }
    if memory_bytes < model.min_memory_bytes {
        return Err(Unavailable::TooLittleMemory);
    }
    Ok(())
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

/// Whether this build runs on a Mac with Apple silicon.
pub const fn on_apple_silicon() -> bool {
    cfg!(all(target_os = "macos", target_arch = "aarch64"))
}

/// What this app was started with: its helper, its models folder.
#[derive(Debug, Clone)]
pub struct Paths {
    pub helper: Option<PathBuf>,
    pub models_dir: PathBuf,
}

static PATHS: OnceLock<Paths> = OnceLock::new();
static SERVER: OnceLock<server::LocalServer> = OnceLock::new();

/// Sets up the local model at the start of the app: where its helper and
/// files are, the server's log and process id in `log_dir`, and ends a
/// server a crashed DanyWhere left running.
pub fn init(paths: Paths, log_dir: &Path) {
    let pid_file = log_dir.join("llama-server.pid");
    server::end_stale(&pid_file);
    let launcher = server::ProcessLauncher {
        log: log_dir.join("llama-server.log"),
        pid_file,
    };
    let _ = SERVER.set(server::LocalServer::new(
        Box::new(launcher),
        server::HEALTH_TIMEOUT,
    ));
    let _ = PATHS.set(paths);
}

/// The paths given to [`init`], if the app set them.
pub fn paths() -> Option<&'static Paths> {
    PATHS.get()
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
    resolve_with(SERVER.get(), PATHS.get(), provider, api_key, model_id).await
}

async fn resolve_with(
    server: Option<&server::LocalServer>,
    paths: Option<&Paths>,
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
    let helper = paths
        .helper
        .as_deref()
        .filter(|helper| helper.is_file())
        .ok_or_else(|| "The local model's server is not part of this build".to_string())?;
    if !is_downloaded(&paths.models_dir, model) {
        return Err(format!("The local model {} is not downloaded", model.name));
    }
    let endpoint = server
        .ensure(helper, &model_path(&paths.models_dir, model))
        .await?;
    let mut resolved = provider.clone();
    resolved.base_url = endpoint.base_url;
    Ok((resolved, endpoint.api_key))
}

#[cfg(test)]
mod tests {
    use super::server::testing::{Behaviour, FakeLauncher};
    use super::*;
    use danywhere_core::settings::PostProcessApiFormat;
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

    #[test]
    fn the_model_runs_on_apple_silicon_with_the_helper_and_enough_memory() {
        let model = &catalog::GEMMA_4_12B;
        assert_eq!(availability(true, true, 16 * GIB, model), Ok(()));
        assert_eq!(
            availability(false, true, 64 * GIB, model),
            Err(Unavailable::NotThisPlatform)
        );
        assert_eq!(
            availability(true, false, 64 * GIB, model),
            Err(Unavailable::NoHelper)
        );
        assert_eq!(
            availability(true, true, 8 * GIB, model),
            Err(Unavailable::TooLittleMemory)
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
        let (resolved, key) = resolve_with(None, None, &openai, "sk-1", "gpt")
            .await
            .unwrap();
        assert_eq!(resolved, openai);
        assert_eq!(key, "sk-1");
    }

    fn downloaded(dir: &Path) -> Paths {
        let path = model_path(dir, &catalog::GEMMA_4_12B);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(catalog::GEMMA_4_12B.size_bytes).unwrap();
        let helper = dir.join(HELPER_NAME);
        std::fs::write(&helper, b"").unwrap();
        Paths {
            helper: Some(helper),
            models_dir: dir.to_path_buf(),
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
        let (resolved, key) = resolve_with(Some(&server), Some(&paths), &local, "", "gemma-4-12b")
            .await
            .unwrap();
        let spec = specs.lock().unwrap()[0].clone();
        assert_eq!(
            resolved.base_url,
            format!("http://127.0.0.1:{}/v1", spec.port)
        );
        assert_eq!(key, spec.api_key);
        assert_eq!(spec.model, model_path(dir.path(), &catalog::GEMMA_4_12B));
        assert_eq!(resolved.id, PROVIDER_ID);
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
            models_dir: dir.path().to_path_buf(),
        };
        let error = resolve_with(Some(&server), Some(&empty), &local, "", "gemma-4-12b")
            .await
            .unwrap_err();
        assert!(error.contains("not downloaded"), "{error}");

        let paths = downloaded(dir.path());
        let unknown = resolve_with(Some(&server), Some(&paths), &local, "", "llama-9")
            .await
            .unwrap_err();
        assert!(unknown.contains("llama-9"), "{unknown}");

        let no_helper = Paths {
            helper: None,
            ..paths.clone()
        };
        let error = resolve_with(Some(&server), Some(&no_helper), &local, "", "gemma-4-12b")
            .await
            .unwrap_err();
        assert!(error.contains("not part of this build"), "{error}");

        let error = resolve_with(None, None, &local, "", "gemma-4-12b")
            .await
            .unwrap_err();
        assert!(error.contains("not set up"), "{error}");
    }
}
