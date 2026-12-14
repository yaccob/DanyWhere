use super::model_capabilities::{CapabilityProber, GgufHeaderProber};
use anyhow::Result;
use danywhere_core::app_paths::AppPaths;
use danywhere_core::events::{CoreEvent, DownloadEvent, EventSink};
use danywhere_core::model_spec::{CapabilityProbe, Compatibility};
use danywhere_core::settings::SettingsFile;
use hf_hub::api::tokio::{CancellationToken, Progress};
use hf_hub::{Cache, Repo, RepoType};
use log::{debug, error, info, warn};
use serde::Serialize;
use specta::Type;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub mod download;
mod hf_check;
mod identifier_files;

use download::{
    HttpDownloadOutcome, RateMeter, DOWNLOAD_STALL_TIMEOUT, PROGRESS_THROTTLE, PROGRESS_TICK,
};

// DanyWhere: the model's spec and the frontend's model entry are value types
// in the core (`model_spec`), which the catalog builds as well.
use danywhere_core::model_spec::canonical_language_code;
use danywhere_core::model_spec::{
    base_language, canonicalize_supported_languages, recognition_language,
};
use danywhere_core::model_spec::{DiskStatus, DownloadProgress, ModelInfo, ModelSource};

/// Resolve the user's persisted language *intent* (`"auto"` or a language code)
/// into the language a given model will actually use.
///
/// The canonical coercion used on every transcription path: computed at the
/// point of use and **never written back** to settings, so the user's last
/// explicit intent survives switching to an incompatible model and back.
///
/// Matching is base-aware ([`base_language`]) and returns the model's own
/// *concrete* code, so a bare intent (`en`) resolves to the exact string the
/// engine's prompt table expects (`en-US`) for models that advertise full
/// BCP-47 locales.
///
/// `preferred_languages` (`spoken_languages`) only matters when the model can't
/// detect and the intent isn't usable: a single spoken language beats English.
pub fn effective_language(
    intent: &str,
    preferred_languages: &[String],
    supported_languages: &[String],
    supports_language_detection: bool,
) -> String {
    if supported_languages.is_empty() {
        return intent.to_string();
    }

    if intent != "auto" {
        if let Some(code) = supported_code(intent, supported_languages) {
            return code.clone();
        }
    }

    if supports_language_detection {
        return "auto".to_string();
    }

    // Model can't auto-detect and the intent isn't usable: fall back to a
    // concrete language so we never hand the engine "auto". The one language
    // they speak, if the model hears it; else English; else the model's first.
    if let [only] = preferred_languages {
        if let Some(code) = supported_code(only, supported_languages) {
            return code.clone();
        }
    }
    if let Some(en) = supported_languages
        .iter()
        .find(|language| base_language(language) == "en")
    {
        return en.clone();
    }
    recognition_language(&supported_languages[0]).to_string()
}

/// The model's own code for `language`, if it hears it.
pub(crate) fn supported_code<'a>(
    language: &str,
    supported_languages: &'a [String],
) -> Option<&'a String> {
    // Exact base first, then aliases: with both `no` and `nb` listed, `nb` must pick `nb`.
    supported_languages
        .iter()
        .find(|code| base_language(code) == base_language(language))
        .or_else(|| {
            supported_languages
                .iter()
                .find(|code| canonical_language_code(code) == canonical_language_code(language))
        })
}

/// Return the active HF cache followed by the pre-v0.9.6 cache for portable
/// upgrades. Downloads still use `Cache::from_env()` and therefore only write
/// to the active portable cache.
fn hf_caches(paths: &AppPaths) -> Vec<Cache> {
    let current = Cache::from_env();
    let mut caches = vec![current.clone()];

    if paths.is_portable() {
        let legacy = paths
            .previous_hf_home()
            .map(|home| Cache::new(home.join("hub")))
            .unwrap_or_default();
        if legacy.path() != current.path() {
            caches.push(legacy);
        }
    }

    caches
}

fn hf_cached_path(
    paths: &AppPaths,
    repo_id: &str,
    revision: &str,
    filename: &str,
) -> Option<PathBuf> {
    hf_cached_path_in(&hf_caches(paths), repo_id, revision, filename)
}

/// Reuse an existing file regardless of which revision originally downloaded it.
/// Prefer the requested pin, then main, then other snapshots.
fn hf_cached_path_in(
    caches: &[Cache],
    repo_id: &str,
    revision: &str,
    filename: &str,
) -> Option<PathBuf> {
    hf_cached_paths_in(caches, repo_id, revision, filename)
        .into_iter()
        .find(|path| path.is_file())
}

/// Whether `name` can be a snapshot folder of the HF cache: one plain name of
/// ASCII letters, digits, `-` and `_` (a commit hash is 40 hex characters),
/// never a path.
fn is_snapshot_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Snapshot directories in lookup order, with the active cache winning ties.
/// Shared by lookup, discovery and deletion; no catalog revision history needed.
fn hf_snapshot_paths(caches: &[Cache], repo_id: &str, revision: &str) -> Vec<PathBuf> {
    let mut snapshots = Vec::new();
    for (cache_index, cache) in caches.iter().enumerate() {
        let repo_dir = cache
            .path()
            .join(Repo::new(repo_id.to_string(), RepoType::Model).folder_name());
        let root = repo_dir.join("snapshots");
        let refs = repo_dir.join("refs");
        // A ref names a commit; anything else (a path) is not followed.
        let read_ref = |name: &str| {
            fs::read_to_string(refs.join(name))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|commit| is_snapshot_name(commit))
        };
        let pin = read_ref(revision).unwrap_or_else(|| revision.to_string());
        let main = read_ref("main");
        // Known refs still work when directory listing is unavailable.
        let mut paths = vec![root.join(&pin), root.join(revision)];
        if let Some(main) = &main {
            paths.push(root.join(main));
        }
        match fs::read_dir(&root) {
            Ok(entries) => paths.extend(entries.flatten().map(|e| e.path())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => warn!("Couldn't list HF snapshots at {:?}: {}", root, e),
        }
        for path in paths.into_iter().filter(|path| path.is_dir()) {
            let Some(commit) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let rank = if commit == revision || commit == pin {
                0
            } else if main.as_deref() == Some(commit) {
                1
            } else {
                2
            };
            snapshots.push((rank, cache_index, path));
        }
    }
    snapshots.sort();
    snapshots.dedup();
    snapshots.into_iter().map(|(_, _, path)| path).collect()
}

/// Include dangling pointers so deleting a model cleans up all of its copies.
fn hf_cached_paths_in(
    caches: &[Cache],
    repo_id: &str,
    revision: &str,
    filename: &str,
) -> Vec<PathBuf> {
    hf_snapshot_paths(caches, repo_id, revision)
        .into_iter()
        .map(|snapshot| snapshot.join(filename))
        .filter(|path| path.is_file() || path.is_symlink())
        .collect()
}

/// The `models--org--name` dir a cached file lives in.
fn hf_repo_dir(cached_file: &Path) -> Option<PathBuf> {
    cached_file
        .ancestors()
        .find(|dir| {
            dir.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("models--"))
        })
        .map(Path::to_path_buf)
}

/// The blob a snapshot pointer owns, if it may be deleted along with it:
/// `None` for plain files (on Windows hf-hub's symlink fallback renames the
/// blob into the snapshot), dangling pointers (copies at other pins can share
/// a blob that's already gone), targets outside the repo's `blobs/`, and blobs
/// another filename still references.
fn unshared_blob(pointer: &Path, deleting: &HashSet<PathBuf>) -> std::io::Result<Option<PathBuf>> {
    let is_symlink = fs::symlink_metadata(pointer)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    let Some(repo_dir) = hf_repo_dir(pointer).filter(|_| is_symlink) else {
        return Ok(None);
    };
    let blob = match fs::canonicalize(pointer) {
        Ok(blob) => blob,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    // Only delete actual HF blobs, not arbitrary symlink targets.
    let blobs = fs::canonicalize(repo_dir.join("blobs"))?;
    if blob.parent() != Some(blobs.as_path())
        || blob_is_shared(&repo_dir.join("snapshots"), &blob, deleting)?
    {
        return Ok(None);
    }
    Ok(Some(blob))
}

/// Preserve blobs referenced by another filename, including files in subfolders.
/// Listing errors are returned rather than guessing that a blob is unshared.
fn blob_is_shared(dir: &Path, blob: &Path, deleting: &HashSet<PathBuf>) -> std::io::Result<bool> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if deleting.contains(&path) {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if blob_is_shared(&path, blob, deleting)? {
                return Ok(true);
            }
        } else if kind.is_symlink() {
            match fs::canonicalize(&path) {
                Ok(target) if target == blob => return Ok(true),
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(false)
}

/// `fs::remove_file`, where a file that's already gone counts as nothing
/// removed rather than an error, so deleting stays idempotent.
fn remove_file_if_present(path: &Path) -> std::io::Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        // Name the file: a delete can stop partway through several copies.
        Err(e) => Err(std::io::Error::new(
            e.kind(),
            format!("couldn't remove {}: {}", path.display(), e),
        )),
    }
}

/// Friendly name advertised by GGUF metadata, if present. Empty strings are not
/// useful display names, so callers can keep their filename/repo fallback.
fn probed_display_name(probe: &CapabilityProbe) -> Option<String> {
    probe
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

/// Capability fields for a locally-discovered on-disk model, derived from its
/// GGUF header probe. Anything without readable GGUF metadata — a legacy `.bin`
/// file, or a header that simply omits a key — collapses to "no advertised
/// capability"; transcribe-cpp still reconciles the real values at load time.
/// Shared by both local discovery paths (custom models dir + HF cache) so they
/// surface capabilities identically.
struct LocalCaps {
    supports_streaming: bool,
    supports_translation: bool,
    supports_language_selection: bool,
    supports_language_detection: bool,
    supported_languages: Vec<String>,
    supports_vocabulary: bool,
}

fn local_caps(probe: &CapabilityProbe) -> LocalCaps {
    let languages = canonicalize_supported_languages(probe.languages.clone().unwrap_or_default());
    LocalCaps {
        supports_streaming: probe.supports_streaming.unwrap_or(false),
        supports_translation: probe.supports_translation.unwrap_or(false),
        // Only offer a language picker when there's more than one to choose.
        supports_language_selection: languages.len() > 1,
        supports_language_detection: probe.supports_language_detect.unwrap_or(false),
        supported_languages: languages,
        supports_vocabulary: probe.supports_vocabulary.unwrap_or(false),
    }
}

/// Download id under which a standalone language detector download reports
/// progress, completion and cancellation, like a model's.
pub const LANGUAGE_DETECTOR_ID: &str = "language-detector";

/// Where one file's download progress is reported: under `model_id`, its bytes
/// counted from `offset`, out of `total` (default: `offset` + the file's own
/// size). Lets two files (the language detector, then a model) fill one bar.
#[derive(Clone)]
pub struct ProgressTarget {
    pub model_id: String,
    pub offset: u64,
    pub total: Option<u64>,
}

impl ProgressTarget {
    /// A file reporting on its own.
    pub fn own(model_id: &str) -> Self {
        Self {
            model_id: model_id.to_string(),
            offset: 0,
            total: None,
        }
    }

    /// The event for `downloaded` of this file's `total` bytes.
    pub fn progress(
        &self,
        downloaded: u64,
        total: u64,
        bytes_per_sec: Option<f64>,
    ) -> DownloadProgress {
        let downloaded = self.offset + downloaded;
        let total = self.total.unwrap_or(self.offset + total).max(downloaded);
        DownloadProgress {
            model_id: self.model_id.clone(),
            downloaded,
            total,
            percentage: if total > 0 {
                downloaded as f64 / total as f64 * 100.0
            } else {
                0.0
            },
            bytes_per_sec,
        }
    }
}

/// One file to fetch from Hugging Face, with mirror fallback.
struct FileTransfer<'a> {
    /// What the logs call it.
    label: &'a str,
    repo_id: &'a str,
    revision: &'a str,
    filename: &'a str,
    /// DanyWhere: the folder of the models dir a mirror's copy goes into;
    /// `None` for the models dir itself.
    folder: Option<&'a str>,
    mirrors: Vec<danywhere_core::catalog::MirrorFile>,
    /// The size and hash the catalog pins for the file; `None` for a file it
    /// doesn't list.
    pinned: Option<danywhere_core::catalog::PinnedFile>,
    progress: ProgressTarget,
}

impl<'a> FileTransfer<'a> {
    /// The file's path in the models dir, where a mirror's copy goes.
    fn local_name(&self) -> String {
        match self.folder {
            Some(folder) => format!("{folder}/{}", self.filename),
            None => self.filename.to_string(),
        }
    }

    /// A speech model's file, under its own bar from `offset` on.
    fn model(
        model_id: &'a str,
        repo_id: &'a str,
        revision: &'a str,
        filename: &'a str,
        offset: u64,
    ) -> Self {
        Self {
            label: model_id,
            repo_id,
            revision,
            filename,
            folder: None,
            mirrors: danywhere_core::catalog::mirror_fallbacks(model_id),
            pinned: danywhere_core::catalog::pinned_file(repo_id, revision, filename),
            progress: ProgressTarget {
                model_id: model_id.to_string(),
                offset,
                total: None,
            },
        }
    }

    /// The language detector's file, reported under `progress`.
    fn language_detector(
        detector: &'a danywhere_core::catalog::LanguageDetectorFile,
        progress: ProgressTarget,
    ) -> Self {
        Self {
            label: "the language detector",
            repo_id: &detector.repo_id,
            revision: &detector.revision,
            filename: &detector.filename,
            folder: None,
            mirrors: danywhere_core::catalog::language_detector_mirrors(),
            pinned: danywhere_core::catalog::pinned_file(
                &detector.repo_id,
                &detector.revision,
                &detector.filename,
            ),
            progress,
        }
    }
}

/// Bridges hf-hub's async download progress to the `model-download-progress`
/// event ([`DownloadEvent::Progress`]). hf-hub clones the reporter, so shared
/// state lives behind an `Arc`.
#[derive(Clone)]
struct HfDownloadProgress {
    events: Arc<dyn EventSink>,
    target: ProgressTarget,
    state: Arc<Mutex<HfProgressState>>,
}

/// `(downloaded, total, bytes_per_sec)` to emit.
type HfProgressSnapshot = (u64, u64, Option<f64>);

struct HfProgressState {
    total: u64,
    downloaded: u64,
    /// `None` until hf-hub reports the resume offset; see [`Self::on_update`].
    rate: Option<RateMeter>,
    last_emit: Instant,
    /// Every callback (even throttled-out ones) bumps this; the stall watchdog
    /// reads it. Starts at construction so a hang before the first byte —
    /// e.g. a wedged metadata/resolve request — also counts as a stall.
    last_activity: Instant,
}

impl HfProgressState {
    fn new(now: Instant) -> Self {
        Self {
            total: 0,
            downloaded: 0,
            rate: None,
            last_emit: now,
            last_activity: now,
        }
    }

    fn on_init(&mut self, size: u64, now: Instant) {
        self.total = size;
        self.downloaded = 0;
        self.rate = None;
        self.last_activity = now;
    }

    fn on_update(&mut self, size: u64, now: Instant) -> Option<HfProgressSnapshot> {
        self.last_activity = now;
        let Some(rate) = self.rate.as_mut() else {
            // hf-hub's first `update(start)` after `init` is the resume offset already
            // on disk, not transfer: use it as the rate baseline and emit it at once
            // so the bar doesn't flash 0%.
            self.downloaded = size;
            self.rate = Some(RateMeter::new(size));
            self.last_emit = now;
            return Some((self.downloaded, self.total, None));
        };
        self.downloaded = self.downloaded.saturating_add(size);
        // Throttle, but always emit the final byte.
        let done = self.total > 0 && self.downloaded >= self.total;
        if !done && now.duration_since(self.last_emit) < PROGRESS_THROTTLE {
            return None;
        }
        self.last_emit = now;
        Some((
            self.downloaded,
            self.total,
            rate.sample(self.downloaded, now),
        ))
    }

    /// Re-emit during a lull so the rate decays instead of freezing.
    fn on_tick(&mut self, now: Instant) -> Option<HfProgressSnapshot> {
        let rate = self.rate.as_mut()?;
        if now.duration_since(self.last_emit) < PROGRESS_TICK {
            return None;
        }
        self.last_emit = now;
        Some((
            self.downloaded,
            self.total,
            rate.sample(self.downloaded, now),
        ))
    }
}

impl HfDownloadProgress {
    fn new(events: Arc<dyn EventSink>, target: ProgressTarget) -> Self {
        Self {
            events,
            target,
            state: Arc::new(Mutex::new(HfProgressState::new(Instant::now()))),
        }
    }

    /// Instant of the most recent sign of life from the transfer.
    fn last_activity(&self) -> Instant {
        self.state.lock().unwrap().last_activity
    }

    /// Called periodically by the stall watchdog.
    fn tick(&self) {
        let snapshot = self.state.lock().unwrap().on_tick(Instant::now());
        if let Some(snapshot) = snapshot {
            self.emit(snapshot);
        }
    }

    fn emit(&self, (downloaded, total, bytes_per_sec): HfProgressSnapshot) {
        self.events
            .send(CoreEvent::Download(DownloadEvent::Progress(
                self.target.progress(downloaded, total, bytes_per_sec),
            )));
    }
}

impl Progress for HfDownloadProgress {
    async fn init(&mut self, size: usize, _filename: &str) {
        // No emit: the resume offset follows immediately (see `on_update`).
        self.state
            .lock()
            .unwrap()
            .on_init(size as u64, Instant::now());
    }

    async fn update(&mut self, size: usize) {
        let snapshot = self
            .state
            .lock()
            .unwrap()
            .on_update(size as u64, Instant::now());
        if let Some(snapshot) = snapshot {
            self.emit(snapshot);
        }
    }

    async fn finish(&mut self) {
        let total = {
            let st = self.state.lock().unwrap();
            st.total.max(st.downloaded)
        };
        self.emit((total, total, None));
    }
}

/// RAII guard that clears the `is_rescanning` single-flight flag on drop, so the
/// slot is released on every exit path (including early returns and `?`).
struct RescanGuard {
    flag: Arc<AtomicBool>,
}

impl Drop for RescanGuard {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

/// RAII guard that cleans up download state (`is_downloading` flag and cancel flag)
/// when dropped, unless explicitly disarmed. This ensures consistent cleanup on
/// every error path without requiring manual cleanup at each `?` or `return Err`.
struct DownloadCleanup<'a> {
    available_models: &'a Mutex<HashMap<String, ModelInfo>>,
    cancel_flags: &'a Arc<Mutex<HashMap<String, CancellationToken>>>,
    model_id: String,
    disarmed: bool,
}

impl<'a> Drop for DownloadCleanup<'a> {
    fn drop(&mut self) {
        if self.disarmed {
            return;
        }
        {
            let mut models = self.available_models.lock().unwrap();
            if let Some(model) = models.get_mut(self.model_id.as_str()) {
                model.is_downloading = false;
            }
        }
        self.cancel_flags.lock().unwrap().remove(&self.model_id);
    }
}

/// A retired ONNX model: nothing can load it anymore, but it may still be on
/// disk. The update screen offers its GGUF replacement and then deletes it.
/// This table is the single source of truth for retired models; the frontend
/// only renders what `get_retired_models` reports.
struct RetiredOnnxModel {
    id: &'static str,
    name: &'static str,
    /// Every name the model was stored under in the models dir: a directory,
    /// or for GigaAM before #1088, a single `.onnx` file.
    disk_names: &'static [&'static str],
    size_mb: u64,
    /// Hugging Face repo of the catalog model that replaces it.
    replacement_repo: &'static str,
}

const RETIRED_ONNX_MODELS: &[RetiredOnnxModel] = &[
    RetiredOnnxModel {
        id: "parakeet-tdt-0.6b-v2",
        name: "Parakeet V2",
        disk_names: &["parakeet-tdt-0.6b-v2-int8"],
        size_mb: 451,
        replacement_repo: "handy-computer/parakeet-tdt-0.6b-v2-gguf",
    },
    RetiredOnnxModel {
        id: "parakeet-tdt-0.6b-v3",
        name: "Parakeet V3",
        disk_names: &["parakeet-tdt-0.6b-v3-int8"],
        size_mb: 456,
        replacement_repo: "handy-computer/parakeet-tdt-0.6b-v3-gguf",
    },
    RetiredOnnxModel {
        id: "moonshine-base",
        name: "Moonshine Base",
        disk_names: &["moonshine-base"],
        size_mb: 55,
        replacement_repo: "handy-computer/moonshine-base-gguf",
    },
    RetiredOnnxModel {
        id: "moonshine-tiny-streaming-en",
        name: "Moonshine V2 Tiny",
        disk_names: &["moonshine-tiny-streaming-en"],
        size_mb: 31,
        replacement_repo: "handy-computer/moonshine-streaming-tiny-gguf",
    },
    RetiredOnnxModel {
        id: "moonshine-small-streaming-en",
        name: "Moonshine V2 Small",
        disk_names: &["moonshine-small-streaming-en"],
        size_mb: 99,
        replacement_repo: "handy-computer/moonshine-streaming-small-gguf",
    },
    RetiredOnnxModel {
        id: "moonshine-medium-streaming-en",
        name: "Moonshine V2 Medium",
        disk_names: &["moonshine-medium-streaming-en"],
        size_mb: 192,
        replacement_repo: "handy-computer/moonshine-streaming-medium-gguf",
    },
    RetiredOnnxModel {
        id: "sense-voice-int8",
        name: "SenseVoice",
        disk_names: &["sense-voice-int8"],
        size_mb: 152,
        replacement_repo: "handy-computer/SenseVoiceSmall-gguf",
    },
    RetiredOnnxModel {
        id: "gigaam-v3-e2e-ctc",
        name: "GigaAM v3",
        disk_names: &["giga-am-v3-int8", "giga-am-v3.int8.onnx"],
        size_mb: 151,
        replacement_repo: "handy-computer/gigaam-v3-e2e-ctc-gguf",
    },
    RetiredOnnxModel {
        id: "canary-180m-flash",
        name: "Canary 180M Flash",
        disk_names: &["canary-180m-flash"],
        size_mb: 146,
        replacement_repo: "handy-computer/canary-180m-flash-gguf",
    },
    RetiredOnnxModel {
        id: "canary-1b-v2",
        name: "Canary 1B v2",
        disk_names: &["canary-1b-v2"],
        size_mb: 691,
        replacement_repo: "handy-computer/canary-1b-v2-gguf",
    },
    RetiredOnnxModel {
        id: "cohere-int8",
        name: "Cohere",
        disk_names: &["cohere-int8"],
        size_mb: 1708,
        replacement_repo: "handy-computer/cohere-transcribe-03-2026-gguf",
    },
];

/// A retired ONNX model found on disk.
#[derive(Serialize, Clone, Debug, Type)]
pub struct RetiredModel {
    pub id: String,
    pub name: String,
    pub size_mb: u64,
    pub replacement_repo: String,
}

pub struct ModelManager {
    /// The settings: the selected model is cleared when its files are gone,
    /// and set to the first downloaded one when none is.
    settings: Arc<dyn SettingsFile + Send + Sync>,
    /// Where the models' state and downloads are told.
    events: Arc<dyn EventSink>,
    /// The app's folders: the models dir's parent, the bundled models and
    /// the Hugging Face caches of a portable install.
    paths: AppPaths,
    models_dir: PathBuf,
    available_models: Mutex<HashMap<String, ModelInfo>>,
    cancel_flags: Arc<Mutex<HashMap<String, CancellationToken>>>,
    /// Single-flight guard for [`Self::rescan_local_models`] so concurrent
    /// refresh requests coalesce instead of scanning the disk in parallel.
    is_rescanning: Arc<AtomicBool>,
    /// One language detector transfer at a time, however many downloads
    /// want it.
    detector_download: tokio::sync::Mutex<()>,
    /// The speech helper identifies spoken languages on this computer, so
    /// its identifier is the detector kept here (`identifier_files`).
    identify_through_helper: AtomicBool,
    /// Where Hugging Face downloads come from and go to.
    hf_origin: hf_check::HfOrigin,
}

impl ModelManager {
    /// The Whisper GGML files from before the catalog (`.bin`, by fixed id).
    /// They still run from the models dir; the UI shows one only while its
    /// file is there.
    fn legacy_whisper_models() -> HashMap<String, ModelInfo> {
        let mut available_models = HashMap::new();

        // Whisper supported languages (99 languages from tokenizer)
        let whisper_languages: Vec<String> = vec![
            "en", "zh", "de", "es", "ru", "ko", "fr", "ja", "pt", "tr", "pl", "ca", "nl", "ar",
            "sv", "it", "id", "hi", "fi", "vi", "he", "uk", "el", "ms", "cs", "ro", "da", "hu",
            "ta", "no", "th", "ur", "hr", "bg", "lt", "la", "mi", "ml", "cy", "sk", "te", "fa",
            "lv", "bn", "sr", "az", "sl", "kn", "et", "mk", "br", "eu", "is", "hy", "ne", "mn",
            "bs", "kk", "sq", "sw", "gl", "mr", "pa", "si", "km", "sn", "yo", "so", "af", "oc",
            "ka", "be", "tg", "sd", "gu", "am", "yi", "lo", "uz", "fo", "ht", "ps", "tk", "nn",
            "mt", "sa", "lb", "my", "bo", "tl", "mg", "as", "tt", "haw", "ln", "ha", "ba", "jw",
            "su", "yue",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        available_models.insert(
            "small".to_string(),
            ModelInfo {
                id: "small".to_string(),
                name: "Whisper Small".to_string(),
                description: "Fast and fairly accurate.".to_string(),
                filename: "ggml-small.bin".to_string(),
                source: ModelSource::Legacy,
                size_mb: 465,
                is_downloaded: false,
                is_downloading: false,
                partial_size: 0,
                accuracy_score: 0.60,
                speed_score: 0.85,
                supports_translation: true,
                is_recommended: false,
                supported_languages: whisper_languages.clone(),
                supports_language_selection: true,
                is_custom: false,
                supports_streaming: false,
                supports_language_detection: true,
                supports_vocabulary: true,
            },
        );

        // Add downloadable models
        available_models.insert(
            "medium".to_string(),
            ModelInfo {
                id: "medium".to_string(),
                name: "Whisper Medium".to_string(),
                description: "Good accuracy, medium speed".to_string(),
                filename: "whisper-medium-q4_1.bin".to_string(),
                source: ModelSource::Legacy,
                size_mb: 469,
                is_downloaded: false,
                is_downloading: false,
                partial_size: 0,
                accuracy_score: 0.75,
                speed_score: 0.60,
                supports_translation: true,
                is_recommended: false,
                supported_languages: whisper_languages.clone(),
                supports_language_selection: true,
                is_custom: false,
                supports_streaming: false,
                supports_language_detection: true,
                supports_vocabulary: true,
            },
        );

        available_models.insert(
            "turbo".to_string(),
            ModelInfo {
                id: "turbo".to_string(),
                name: "Whisper Turbo".to_string(),
                description: "Balanced accuracy and speed.".to_string(),
                filename: "ggml-large-v3-turbo.bin".to_string(),
                source: ModelSource::Legacy,
                size_mb: 1549,
                is_downloaded: false,
                is_downloading: false,
                partial_size: 0,
                accuracy_score: 0.80,
                speed_score: 0.40,
                supports_translation: false, // Turbo doesn't support translation
                is_recommended: false,
                supported_languages: whisper_languages.clone(),
                supports_language_selection: true,
                is_custom: false,
                supports_streaming: false,
                supports_language_detection: true,
                supports_vocabulary: true,
            },
        );

        available_models.insert(
            "large".to_string(),
            ModelInfo {
                id: "large".to_string(),
                name: "Whisper Large".to_string(),
                description: "Good accuracy, but slow.".to_string(),
                filename: "ggml-large-v3-q5_0.bin".to_string(),
                source: ModelSource::Legacy,
                size_mb: 1031,
                is_downloaded: false,
                is_downloading: false,
                partial_size: 0,
                accuracy_score: 0.85,
                speed_score: 0.30,
                supports_translation: true,
                is_recommended: false,
                supported_languages: whisper_languages.clone(),
                supports_language_selection: true,
                is_custom: false,
                supports_streaming: false,
                supports_language_detection: true,
                supports_vocabulary: true,
            },
        );

        available_models.insert(
            "breeze-asr".to_string(),
            ModelInfo {
                id: "breeze-asr".to_string(),
                name: "Breeze ASR".to_string(),
                description: "Optimized for Taiwanese Mandarin. Code-switching support."
                    .to_string(),
                filename: "breeze-asr-q5_k.bin".to_string(),
                source: ModelSource::Legacy,
                size_mb: 1030,
                is_downloaded: false,
                is_downloading: false,
                partial_size: 0,
                accuracy_score: 0.85,
                speed_score: 0.35,
                supports_translation: false,
                is_recommended: false,
                supported_languages: whisper_languages,
                supports_language_selection: true,
                is_custom: false,
                supports_streaming: false,
                supports_language_detection: true,
                supports_vocabulary: true,
            },
        );

        available_models
    }

    /// The models in the app's folders (`paths`): their state and downloads
    /// go to `events`, the selected model is read from and written to
    /// `settings`. Needs no app (layer rework, step 1e-a).
    pub fn new(
        paths: &AppPaths,
        events: Arc<dyn EventSink>,
        settings: Arc<dyn SettingsFile + Send + Sync>,
    ) -> Result<Self> {
        // Create models directory in app data
        let models_dir = paths
            .models_dir()
            .map_err(|e| anyhow::anyhow!("Failed to get app data dir: {}", e))?;

        if !models_dir.exists() {
            fs::create_dir_all(&models_dir)?;
        }

        let mut available_models = Self::legacy_whisper_models();

        // Seed the bundled offline catalog before the on-disk scans, so a model
        // already in the HF cache dedups onto its richer catalog entry (the scans
        // only insert ids not already present) instead of showing as a bare cache
        // find. Additive — see `seed_catalog_models`.
        Self::seed_catalog_models(&mut available_models);

        // Auto-discover custom transcribe-cpp models (.bin / .gguf) in the models directory
        if let Err(e) = Self::discover_custom_transcribe_models(&models_dir, &mut available_models)
        {
            warn!("Failed to discover custom models: {}", e);
        }

        // Auto-discover transcribe-cpp GGUF models already in the shared HF cache.
        Self::discover_hf_cache_models(paths, &mut available_models);

        let manager = Self {
            settings,
            events,
            paths: paths.clone(),
            models_dir,
            available_models: Mutex::new(available_models),
            cancel_flags: Arc::new(Mutex::new(HashMap::new())),
            is_rescanning: Arc::new(AtomicBool::new(false)),
            detector_download: tokio::sync::Mutex::new(()),
            identify_through_helper: AtomicBool::new(false),
            hf_origin: hf_check::HfOrigin::default(),
        };

        // Migrate any bundled models to user directory
        manager.migrate_bundled_models()?;

        // Check which models are already downloaded
        manager.update_download_status()?;

        // Auto-select a model if none is currently selected
        manager.auto_select_model_if_needed()?;

        Ok(manager)
    }

    pub fn get_available_models(&self) -> Vec<ModelInfo> {
        let mut list: Vec<ModelInfo> = {
            let models = self.available_models.lock().unwrap();
            models.values().cloned().collect()
        };
        // Stable, reasonable order: catalog editorial rank first (lower = higher
        // priority), then any other recommended model, then by accuracy, speed,
        // and name. `ModelInfo` doesn't carry rank, so resolve it by id from the
        // catalog here.
        list.sort_by(|a, b| {
            danywhere_core::catalog::rank_of(&a.id)
                .cmp(&danywhere_core::catalog::rank_of(&b.id))
                .then((!a.is_recommended).cmp(&(!b.is_recommended)))
                .then(b.accuracy_score.total_cmp(&a.accuracy_score))
                .then(b.speed_score.total_cmp(&a.speed_score))
                .then_with(|| a.name.cmp(&b.name))
        });
        list
    }

    /// Seed every bundled catalog default into the registry (additive).
    /// Alternate quants are discovered from disk instead.
    ///
    /// Catalog (`.gguf`, `HuggingFace`) and legacy (`.bin`, `Legacy`) entries
    /// stay SEPARATE — different files, ids, and runtimes. Nothing is merged or
    /// removed; the UI just hides not-on-disk `Legacy` entries, which can't be
    /// downloaded, while files already on disk stay runnable. Runs before the
    /// on-disk scans so a cached model dedups onto its catalog entry.
    fn seed_catalog_models(available_models: &mut HashMap<String, ModelInfo>) {
        use std::collections::hash_map::Entry;
        let mut added = 0usize;
        for desc in danywhere_core::catalog::CATALOG.iter() {
            if let Entry::Vacant(slot) = available_models.entry(desc.id.clone()) {
                slot.insert(desc.to_model_info(&DiskStatus::default()));
                added += 1;
            }
        }
        info!("Seeded {} catalog model(s) into the registry", added);
    }

    /// Claim the single rescan slot. Returns a guard that releases it on drop,
    /// or `None` if a rescan is already running (callers should just skip).
    fn try_start_rescan(&self) -> Option<RescanGuard> {
        if self.is_rescanning.swap(true, Ordering::SeqCst) {
            None
        } else {
            Some(RescanGuard {
                flag: self.is_rescanning.clone(),
            })
        }
    }

    /// Re-run the local discovery scans (custom models dir + shared HF cache) so
    /// models dropped in or downloaded outside Handy show up without a restart.
    /// The merge is additive: only new ids are inserted, so existing entries keep
    /// their values — including runtime-probed capabilities from
    /// [`Self::set_runtime_capabilities`]. It then runs [`Self::update_download_status`],
    /// which recomputes disk-derived flags for *every* entry; a rescan racing an
    /// in-flight download can briefly clear its `is_downloading`, but the download
    /// continues and the event-driven UI self-corrects.
    ///
    /// The disk walk and 64 KiB header probes run against a cloned snapshot
    /// *off-lock* so readers never block on I/O; only the brief merge takes the
    /// registry lock. Concurrent calls coalesce via [`Self::try_start_rescan`].
    pub fn rescan_local_models(&self) -> Result<()> {
        let _guard = match self.try_start_rescan() {
            Some(g) => g,
            None => {
                debug!("Model rescan already in progress; skipping");
                return Ok(());
            }
        };

        // Snapshot the current registry and discover against the copy off-lock.
        // The discover_* helpers are purely additive (they skip ids already in
        // the map), so the snapshot ends up as {current} ∪ {newly-found}.
        let mut snapshot = self.available_models.lock().unwrap().clone();
        if let Err(e) = Self::discover_custom_transcribe_models(&self.models_dir, &mut snapshot) {
            warn!("Rescan: failed to discover custom models: {}", e);
        }
        Self::discover_hf_cache_models(&self.paths, &mut snapshot);

        // Merge only the genuinely-new ids back into the live registry. `or_insert`
        // leaves every existing entry exactly as it was.
        let mut added = 0usize;
        {
            let mut live = self.available_models.lock().unwrap();
            for (id, info) in snapshot {
                if let std::collections::hash_map::Entry::Vacant(entry) = live.entry(id) {
                    entry.insert(info);
                    added += 1;
                }
            }
        }

        self.update_download_status()?;
        self.auto_select_model_if_needed()?;
        if added > 0 {
            info!("Model rescan discovered {} new model(s)", added);
        }
        self.events.send(CoreEvent::ModelsUpdated);
        Ok(())
    }

    pub fn get_model_info(&self, model_id: &str) -> Option<ModelInfo> {
        let models = self.available_models.lock().unwrap();
        models.get(model_id).cloned()
    }

    /// DanyWhere: the model `model_id` as the server in use may hold it: the
    /// listed one, or a model of the catalog the app doesn't offer for
    /// download (`model_selection.toml`), listed from now on without files,
    /// as a server writes with it (Qwen3-ASR for Japanese). `None` for an id
    /// that is no model of the catalog.
    pub fn know_for_server(&self, model_id: &str) -> Option<ModelInfo> {
        let mut models = self.available_models.lock().unwrap();
        if let Some(listed) = models.get(model_id) {
            return Some(listed.clone());
        }
        let info =
            danywhere_core::catalog::descriptor_of(model_id)?.to_model_info(&DiskStatus::default());
        info!(
            "The catalog's model '{model_id}' is listed for the server in use, without files here"
        );
        models.insert(model_id.to_string(), info.clone());
        Some(info)
    }

    /// Reconcile a model's advertised capabilities with the ground truth from the
    /// loaded model (transcribe-cpp's GGUF-derived capabilities), overwriting the
    /// pre-download view (catalog metadata or a header probe — see
    /// [`super::model_capabilities`]).
    ///
    /// This corrects the header probe's gaps. It matters most for **streaming**
    /// (transcribe-cpp infers it at load for parakeet/streaming families, where
    /// the flat GGUF key can be absent, and it gates whether streaming is even
    /// attempted — see `actions.rs`) and for **language detection** / the
    /// **supported-language set**, which feed [`effective_language`]; a mislabeled
    /// header would otherwise coerce an "auto" intent to a forced language for good.
    /// Translate is reconciled too for badge accuracy, though run paths re-read it
    /// live regardless.
    pub fn set_runtime_capabilities(
        &self,
        model_id: &str,
        supports_streaming: bool,
        supports_translation: bool,
        supports_language_detection: bool,
        supported_languages: Vec<String>,
        supports_vocabulary: bool,
    ) {
        let supported_languages = canonicalize_supported_languages(supported_languages);
        let mut models = self.available_models.lock().unwrap();
        if let Some(model) = models.get_mut(model_id) {
            model.supports_streaming = supports_streaming;
            model.supports_translation = supports_translation;
            model.supports_language_detection = supports_language_detection;
            // DanyWhere: whether it takes the word lists, as loaded.
            model.supports_vocabulary = supports_vocabulary;
            // An empty set means the model is language-agnostic — but it is also
            // what a failed capability read leaves behind, so keep the probed /
            // catalog list rather than blanking a known one to nothing.
            if !supported_languages.is_empty() {
                model.supports_language_selection = supported_languages.len() > 1;
                model.supported_languages = supported_languages;
            }
        }
    }

    fn migrate_bundled_models(&self) -> Result<()> {
        // Check for bundled models and copy them to user directory
        let bundled_models = ["ggml-small.bin"]; // Add other bundled models here if any

        for filename in &bundled_models {
            let bundled_path = self
                .paths
                .resource(format!("resources/models/{}", filename));

            if let Ok(bundled_path) = bundled_path {
                if bundled_path.exists() {
                    let user_path = self.models_dir.join(filename);

                    // Only copy if user doesn't already have the model
                    if !user_path.exists() {
                        info!("Migrating bundled model {} to user directory", filename);
                        fs::copy(&bundled_path, &user_path)?;
                        info!("Successfully migrated {}", filename);
                    }
                }
            }
        }

        Ok(())
    }

    fn is_retired_on_disk(&self, model: &RetiredOnnxModel) -> bool {
        model
            .disk_names
            .iter()
            .any(|name| self.models_dir.join(name).exists())
    }

    /// Retired ONNX models still on disk, in any layout they were stored in.
    pub fn get_retired_models(&self) -> Vec<RetiredModel> {
        RETIRED_ONNX_MODELS
            .iter()
            .filter(|model| self.is_retired_on_disk(model))
            .map(|model| RetiredModel {
                id: model.id.to_string(),
                name: model.name.to_string(),
                size_mb: model.size_mb,
                replacement_repo: model.replacement_repo.to_string(),
            })
            .collect()
    }

    /// Delete everything a retired ONNX model left on disk, in any layout,
    /// including interrupted downloads (`.partial`) and extractions
    /// (`.extracting`).
    pub fn delete_retired_model(&self, model_id: &str) -> Result<()> {
        let model = RETIRED_ONNX_MODELS
            .iter()
            .find(|model| model.id == model_id)
            .ok_or_else(|| anyhow::anyhow!("Not a retired model: {}", model_id))?;
        for name in model.disk_names {
            for suffix in ["", ".partial", ".extracting"] {
                let path = self.models_dir.join(format!("{name}{suffix}"));
                if path.is_dir() {
                    fs::remove_dir_all(&path)?;
                } else if path.exists() {
                    fs::remove_file(&path)?;
                } else {
                    continue;
                }
                info!("Deleted retired model files at {:?}", path);
            }
        }
        Ok(())
    }

    fn update_download_status(&self) -> Result<()> {
        // Snapshot in-flight download ids before taking the registry lock (the
        // two locks are never nested) so a mid-download entry is never dropped.
        let downloading_ids: HashSet<String> =
            self.cancel_flags.lock().unwrap().keys().cloned().collect();
        let mut models = self.available_models.lock().unwrap();
        Self::refresh_download_status(&self.paths, &self.models_dir, &mut models, &downloading_ids);
        Ok(())
    }

    /// The disk-derived flags of every entry, from `models_dir` and the HF
    /// caches; entries that exist only because of a file go with it, unless
    /// they are downloading (`downloading_ids`).
    fn refresh_download_status(
        paths: &AppPaths,
        models_dir: &Path,
        models: &mut HashMap<String, ModelInfo>,
        downloading_ids: &HashSet<String>,
    ) {
        let mut vanished_models: Vec<String> = Vec::new();

        for model in models.values_mut() {
            if let ModelSource::HuggingFace { repo_id, revision } = &model.source {
                // A models-dir copy counts too: mirror-fallback downloads land
                // there, and it makes manual drop-ins of catalog files work.
                let local_path = models_dir.join(&model.filename);
                let partial_path = models_dir.join(format!("{}.partial", model.filename));
                model.is_downloaded = hf_cached_path(paths, repo_id, revision, &model.filename)
                    .is_some()
                    || local_path.exists();
                model.is_downloading = false;
                model.partial_size = partial_path.metadata().map(|m| m.len()).unwrap_or(0);
                // Alternate-quant entries exist only because their file was
                // discovered on disk — the catalog offers just the default
                // quant, so they are never presented for download. When the
                // file is gone, the entry goes with it.
                if !model.is_downloaded
                    && !downloading_ids.contains(&model.id)
                    && Self::disappears_when_missing(model)
                {
                    vanished_models.push(model.id.clone());
                }
                continue;
            }
            let model_path = models_dir.join(&model.filename);
            let partial_path = models_dir.join(format!("{}.partial", model.filename));

            model.is_downloaded = model_path.exists();
            model.is_downloading = false;

            // Get partial file size if it exists
            if partial_path.exists() {
                model.partial_size = partial_path.metadata().map(|m| m.len()).unwrap_or(0);
            } else {
                model.partial_size = 0;
            }

            // Custom entries are discovered from files and have no download
            // source. Once their file is gone, keeping the entry would offer a
            // Download action that can never succeed.
            if !model.is_downloaded
                && !downloading_ids.contains(&model.id)
                && Self::disappears_when_missing(model)
            {
                vanished_models.push(model.id.clone());
            }
        }

        for id in vanished_models {
            models.remove(&id);
        }
    }

    /// Whether `filename` is a catalog-listed quant of `repo_id` other than
    /// the default — the only quant the catalog seeds and offers for download.
    fn is_catalog_alternate_quant(repo_id: &str, filename: &str) -> bool {
        danywhere_core::catalog::file_in_catalog(filename, Some(repo_id)).is_some_and(
            |(desc, file)| {
                desc.default_file()
                    .is_some_and(|d| d.filename != file.filename)
            },
        )
    }

    /// Entries discovered exclusively from disk should disappear with their
    /// files. Catalog defaults remain so the UI can offer them for download.
    fn disappears_when_missing(model: &ModelInfo) -> bool {
        model.is_custom
            || match &model.source {
                ModelSource::HuggingFace { repo_id, .. } => {
                    Self::is_catalog_alternate_quant(repo_id, &model.filename)
                }
                _ => false,
            }
    }

    fn selected_model_is_available(models: &HashMap<String, ModelInfo>, model_id: &str) -> bool {
        models
            .get(model_id)
            .is_some_and(|model| model.is_downloaded)
    }

    /// Remove a filename's snapshot pointers and unshared blobs from the HF
    /// cache. Everything else in the repo (other quants, refs) is left
    /// untouched. Returns whether anything was removed, or the error that kept
    /// the model's file on disk.
    fn delete_hf_cache_file(
        paths: &AppPaths,
        repo_id: &str,
        revision: &str,
        filename: &str,
    ) -> std::io::Result<bool> {
        Self::delete_hf_cache_file_in(&hf_caches(paths), repo_id, revision, filename)
    }

    /// Remove every cached copy of this filename and its unshared blobs.
    /// Leave the repo's other files and empty directories alone.
    fn delete_hf_cache_file_in(
        caches: &[Cache],
        repo_id: &str,
        revision: &str,
        filename: &str,
    ) -> std::io::Result<bool> {
        let pointers = hf_cached_paths_in(caches, repo_id, revision, filename);
        let deleting: HashSet<PathBuf> = pointers.iter().cloned().collect();

        let mut deleted = false;
        for pointer in pointers {
            // The blob goes first: if it can't be removed, the pointer still
            // marks the model as downloaded, which stays true.
            match unshared_blob(&pointer, &deleting) {
                Ok(Some(blob)) => {
                    info!("Deleting HF cache blob at: {:?}", blob);
                    deleted |= remove_file_if_present(&blob)?;
                }
                Ok(None) => {}
                // Can't tell which blob it is or whether it's shared (e.g.
                // canonicalize is unsupported on some Windows volumes): keep
                // the blob rather than fail the delete or guess. At worst
                // its space stays used.
                Err(e) => warn!("Keeping HF cache blob for {:?}: {}", pointer, e),
            }
            info!("Deleting HF cache file at: {:?}", pointer);
            deleted |= remove_file_if_present(&pointer)?;
        }

        Ok(deleted)
    }

    /// The catalog model that now owns the file a model named `id` stood
    /// for. A file put into the models folder is a model named after the
    /// file (its name without the extension) until the catalog offers that
    /// very file; then the registry holds it under the catalog's id only.
    fn catalog_model_of_file(models: &HashMap<String, ModelInfo>, id: &str) -> Option<String> {
        if id.is_empty() || models.contains_key(id) {
            return None;
        }
        let mut owners = models.values().filter(|model| {
            !model.is_custom
                && model.is_downloaded
                && matches!(model.source, ModelSource::HuggingFace { .. })
                && [".gguf", ".bin"]
                    .iter()
                    .any(|extension| model.filename.strip_suffix(extension) == Some(id))
        });
        let owner = owners.next()?;
        owners.next().is_none().then(|| owner.id.clone())
    }

    /// A choice saved under a file's name follows the file to the catalog's
    /// id, in the values in use, the defaults and every profile. Without
    /// this the choice would count as a model whose files are gone.
    fn follow_files_into_the_catalog(&self) {
        let settings = danywhere_core::settings::load(&*self.settings);
        let renames: Vec<(String, String)> = {
            let models = self.available_models.lock().unwrap();
            danywhere_core::selected_model::ids(&settings)
                .into_iter()
                .filter_map(|id| Self::catalog_model_of_file(&models, &id).map(|to| (id, to)))
                .collect()
        };
        if renames.is_empty() {
            return;
        }
        for (from, to) in &renames {
            info!("The chosen model '{from}' is the catalog's '{to}' now; the choice follows its file");
        }
        let _ = danywhere_core::settings::update(&*self.settings, |stored| {
            for (from, to) in &renames {
                danywhere_core::selected_model::rename(stored, from, to);
            }
            Ok(())
        });
    }

    fn auto_select_model_if_needed(&self) -> Result<()> {
        self.follow_files_into_the_catalog();
        let mut settings = danywhere_core::settings::load(&*self.settings);

        // A model cannot remain selected after its files disappear. Catalog
        // entries stay in the registry so they can be downloaded again, so
        // checking only whether the id exists is not sufficient.
        if !settings.selected_model.is_empty() {
            let is_available = {
                let models = self.available_models.lock().unwrap();
                Self::selected_model_is_available(&models, &settings.selected_model)
            };

            // A retired model on disk stays selected so the frontend can
            // offer its replacement. It can't load: it isn't in the registry.
            let is_retired = RETIRED_ONNX_MODELS
                .iter()
                .any(|model| model.id == settings.selected_model && self.is_retired_on_disk(model));

            // DanyWhere: while the settings use a server, the server alone
            // may hold a model of the catalog, without its files here
            // (`server_dictation`).
            let kept_for_server = danywhere_core::server_dictation::keeps_selection_without_files(
                &settings,
                &settings.selected_model,
            );
            if !is_available && kept_for_server {
                info!(
                    "Selected model '{}' has no files here; it stays selected for the server in use",
                    settings.selected_model
                );
                // One the app doesn't offer is listed for the server, so
                // that it loads there (Qwen3-ASR for Japanese).
                self.know_for_server(&settings.selected_model);
            } else if !is_available && !is_retired {
                info!(
                    "Selected model '{}' is not available on disk; clearing selection",
                    settings.selected_model
                );
                let gone = std::mem::take(&mut settings.selected_model);
                let _ = danywhere_core::settings::update(&*self.settings, |stored| {
                    if stored.selected_model == gone {
                        stored.selected_model = String::new();
                    }
                    Ok(())
                });
            }
        }

        // If onboarding is still pending, do not auto-select just because a
        // compatible model exists on disk or in the shared HF cache. The
        // onboarding model step should present that choice explicitly.
        if !settings.onboarding_completed {
            debug!("Skipping model auto-selection until onboarding is complete");
            return Ok(());
        }

        // If no model is selected, pick the first downloaded one using the same
        // ranked order the UI receives.
        if settings.selected_model.is_empty() {
            if let Some(available_model) = self
                .get_available_models()
                .into_iter()
                .find(|model| model.is_downloaded)
            {
                info!(
                    "Auto-selecting model: {} ({})",
                    available_model.id, available_model.name
                );

                // Update settings with the selected model
                let _ = danywhere_core::settings::update(&*self.settings, |stored| {
                    stored.selected_model = available_model.id.clone();
                    Ok(())
                });

                info!("Successfully auto-selected model: {}", available_model.id);
            }
        }

        Ok(())
    }

    /// Discover custom Whisper-family models in the models directory: legacy
    /// GGML `.bin` files and `.gguf` files (both load through transcribe-cpp).
    /// Skips files that match predefined model filenames.
    fn discover_custom_transcribe_models(
        models_dir: &Path,
        available_models: &mut HashMap<String, ModelInfo>,
    ) -> Result<()> {
        if !models_dir.exists() {
            return Ok(());
        }

        // Collect filenames of predefined models to skip
        let predefined_filenames: HashSet<String> = available_models
            .values()
            .map(|m| m.filename.clone())
            .collect();

        // Scan models directory for .bin / .gguf files
        for entry in fs::read_dir(models_dir)? {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    warn!("Failed to read directory entry: {}", e);
                    continue;
                }
            };

            let path = entry.path();

            // Skip directories; the .bin / .gguf extension filter is below.
            if !path.is_file() {
                continue;
            }

            let filename = match path.file_name().and_then(|s| s.to_str()) {
                Some(name) => name.to_string(),
                None => continue,
            };

            // Skip hidden files
            if filename.starts_with('.') {
                continue;
            }

            // Only process Whisper-family model files: legacy GGML `.bin` or
            // GGUF `.gguf` (both load through transcribe-cpp). Anything else —
            // including `.partial` downloads like "model.bin.partial" — is
            // skipped, since it ends in neither extension. The model ID is the
            // filename with its extension removed.
            let (model_id, is_gguf) = if let Some(stem) = filename.strip_suffix(".bin") {
                (stem.to_string(), false)
            } else if let Some(stem) = filename.strip_suffix(".gguf") {
                (stem.to_string(), true)
            } else {
                continue;
            };

            // Skip predefined model files, and the language detector (a mirror
            // download lands here), which isn't a transcription model.
            if predefined_filenames.contains(&filename)
                || danywhere_core::catalog::LANGUAGE_DETECTOR
                    .as_ref()
                    .is_some_and(|detector| detector.filename == filename)
            {
                continue;
            }

            // A file matching ANY catalog-listed quant surfaces as that catalog
            // model — full name/description/scores, quant-suffixed name for
            // non-defaults — instead of as an anonymous custom entry. (Default
            // quants never reach here: they're in `predefined_filenames`.)
            if let Some((desc, quant_file)) =
                danywhere_core::catalog::file_in_catalog(&filename, None)
            {
                let info = desc.to_model_info_for_file(
                    quant_file,
                    &DiskStatus {
                        is_downloaded: true,
                        ..Default::default()
                    },
                );
                if !available_models.contains_key(&info.id) {
                    info!(
                        "Discovered catalog quant in models dir: {} ({})",
                        info.id, filename
                    );
                    available_models.insert(info.id.clone(), info);
                }
                continue;
            }

            // Skip if model ID already exists (shouldn't happen, but be safe)
            if available_models.contains_key(&model_id) {
                continue;
            }

            // Generate display name: replace - and _ with space, capitalize words
            let fallback_display_name = model_id
                .replace(['-', '_'], " ")
                .split_whitespace()
                .map(|word| {
                    let mut chars = word.chars();
                    match chars.next() {
                        None => String::new(),
                        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");

            // Get file size in MB
            let size_mb = match path.metadata() {
                Ok(meta) => meta.len() / (1024 * 1024),
                Err(e) => {
                    warn!("Failed to get metadata for {}: {}", filename, e);
                    0
                }
            };

            // Probe GGUF headers for advertised capabilities so a dropped-in
            // model surfaces streaming / translation / languages just like a
            // Handy-downloaded one. Legacy `.bin` files have no GGUF header, so
            // they stay "unknown" until transcribe-cpp reconciles them at load.
            let probe = if is_gguf {
                GgufHeaderProber.probe_file(&path)
            } else {
                CapabilityProbe::default()
            };
            let caps = local_caps(&probe);
            let display_name = probed_display_name(&probe).unwrap_or(fallback_display_name);

            info!(
                "Discovered custom transcribe-cpp model: {} ({}, {} MB, streaming={})",
                model_id, filename, size_mb, caps.supports_streaming
            );

            available_models.insert(
                model_id.clone(),
                ModelInfo {
                    id: model_id,
                    name: display_name,
                    description: "Not officially supported".to_string(),
                    filename,
                    source: ModelSource::Local, // already on disk; nothing to download
                    size_mb,
                    is_downloaded: true, // Already present on disk
                    is_downloading: false,
                    partial_size: 0,
                    accuracy_score: 0.0, // Sentinel: UI hides score bars when both are 0
                    speed_score: 0.0,
                    supports_translation: caps.supports_translation,
                    is_recommended: false,
                    supported_languages: caps.supported_languages,
                    supports_language_selection: caps.supports_language_selection,
                    is_custom: true,
                    supports_streaming: caps.supports_streaming,
                    supports_language_detection: caps.supports_language_detection,
                    supports_vocabulary: caps.supports_vocabulary,
                },
            );
        }

        Ok(())
    }

    /// Discover transcribe-cpp-compatible GGUF models already present in the
    /// shared Hugging Face cache, so models downloaded by Handy (or any other
    /// tool) appear in "Your Models" without re-downloading. Only architectures
    /// transcribe-cpp recognises are surfaced; arbitrary (e.g. LLM) GGUFs that
    /// share the cache are ignored.
    fn discover_hf_cache_models(
        paths: &AppPaths,
        available_models: &mut HashMap<String, ModelInfo>,
    ) {
        for cache in hf_caches(paths) {
            Self::discover_hf_cache_models_in(cache.path(), available_models);
        }
    }

    /// Scan a Hugging Face cache root (`<cache>/models--*`) for GGUF snapshots.
    /// Split from [`Self::discover_hf_cache_models`] so it can be tested against
    /// a synthetic cache directory.
    fn discover_hf_cache_models_in(
        cache_root: &Path,
        available_models: &mut HashMap<String, ModelInfo>,
    ) {
        if !cache_root.is_dir() {
            return;
        }

        // Repo+file pairs already represented (e.g. recommended/added models) so
        // the same file is not listed twice.
        let known_hf: HashSet<(String, String)> = available_models
            .values()
            .filter_map(|m| match &m.source {
                ModelSource::HuggingFace { repo_id, .. } => {
                    Some((repo_id.clone(), m.filename.clone()))
                }
                _ => None,
            })
            .collect();

        let prober = GgufHeaderProber;

        let entries = match fs::read_dir(cache_root) {
            Ok(entries) => entries,
            Err(_) => return,
        };

        for entry in entries.flatten() {
            let folder = entry.file_name();
            let folder = folder.to_string_lossy();
            let Some(rest) = folder.strip_prefix("models--") else {
                continue;
            };
            // Reverse hf-hub's `org/name` -> `models--org--name` folder naming.
            let repo_id = rest.replace("--", "/");

            let caches = [Cache::new(cache_root.to_path_buf())];
            for snapshot in hf_snapshot_paths(&caches, &repo_id, "main") {
                let Some(revision) = snapshot.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let Ok(files) = fs::read_dir(&snapshot) else {
                    continue;
                };

                for file in files.flatten() {
                    let fname = file.file_name().to_string_lossy().to_string();
                    if !fname.ends_with(".gguf") || !file.path().is_file() {
                        continue;
                    }
                    if known_hf.contains(&(repo_id.clone(), fname.clone())) {
                        continue;
                    }
                    let model_id = format!("{}/{}", repo_id, fname);
                    if available_models.contains_key(&model_id) {
                        continue;
                    }

                    // Catalog-listed quants (same repo) surface with full catalog
                    // metadata — quant-suffixed name for non-defaults — and skip
                    // the header probe (the catalog is authoritative for its own
                    // models). Everything else keeps the generic probed path.
                    if let Some((desc, quant_file)) =
                        danywhere_core::catalog::file_in_catalog(&fname, Some(&repo_id))
                    {
                        let info = desc.to_model_info_for_file(
                            quant_file,
                            &DiskStatus {
                                is_downloaded: true,
                                ..Default::default()
                            },
                        );
                        info!(
                            "Discovered catalog quant in HF cache: {} ({})",
                            info.id, repo_id
                        );
                        available_models.insert(info.id.clone(), info);
                        continue;
                    }

                    let path = snapshot.join(&fname);
                    let probe = prober.probe_file(&path);
                    // Only surface models transcribe-cpp recognises.
                    if probe.verdict != Compatibility::Compatible {
                        continue;
                    }
                    let caps = local_caps(&probe);

                    let size_mb = path
                        .metadata()
                        .map(|m| m.len() / (1024 * 1024))
                        .unwrap_or(0);
                    let display = probed_display_name(&probe)
                        .unwrap_or_else(|| fname.trim_end_matches(".gguf").to_string());

                    info!("Discovered HF cache model: {} ({})", model_id, repo_id);
                    available_models.insert(
                        model_id.clone(),
                        ModelInfo {
                            id: model_id,
                            name: display,
                            description: format!("From Hugging Face cache: {}", repo_id),
                            filename: fname,
                            source: ModelSource::HuggingFace {
                                repo_id: repo_id.clone(),
                                revision: revision.to_string(),
                            },
                            size_mb,
                            is_downloaded: true,
                            is_downloading: false,
                            partial_size: 0,
                            accuracy_score: 0.0,
                            speed_score: 0.0,
                            supports_translation: caps.supports_translation,
                            is_recommended: false,
                            supported_languages: caps.supported_languages,
                            supports_language_selection: caps.supports_language_selection,
                            is_custom: false,
                            supports_streaming: caps.supports_streaming,
                            supports_language_detection: caps.supports_language_detection,
                            supports_vocabulary: caps.supports_vocabulary,
                        },
                    );
                }
            }
        }
    }

    /// Download a Hugging Face-sourced model into the shared HF cache via
    /// hf-hub, reporting progress through the same `model-download-progress`
    /// event the URL path uses. Uses hf-hub's stock cache, but deliberately
    /// disables authentication because every catalog repository is public.
    /// A model that needs the language detector gets it first, in one bar.
    async fn download_hf_model(
        &self,
        model_info: &ModelInfo,
        repo_id: String,
        revision: String,
    ) -> Result<()> {
        let model_id = model_info.id.clone();
        let filename = model_info.filename.clone();

        // Already in the shared cache (possibly from another tool), or dropped
        // into the models dir (mirror fallback / manual install)?
        let model_present = hf_cached_path(&self.paths, &repo_id, &revision, &filename).is_some()
            || self.models_dir.join(&filename).exists();
        let detector = self.missing_detector_for(model_info);
        if model_present && detector.is_none() {
            self.update_download_status()?;
            self.events
                .send(CoreEvent::Download(DownloadEvent::Complete { model_id }));
            return Ok(());
        }

        // Mark downloading; the guard resets the flag on any error path.
        {
            let mut models = self.available_models.lock().unwrap();
            if let Some(model) = models.get_mut(&model_id) {
                model.is_downloading = true;
            }
        }

        // Register a cancellation token so `cancel_download` can abort this
        // transfer promptly. The guard removes it on every exit path.
        let cancel_token = CancellationToken::new();
        {
            let mut flags = self.cancel_flags.lock().unwrap();
            flags.insert(model_id.clone(), cancel_token.clone());
        }

        let mut cleanup = DownloadCleanup {
            available_models: &self.available_models,
            cancel_flags: &self.cancel_flags,
            model_id: model_id.clone(),
            disarmed: false,
        };

        // The detector, then the model, as one bar: the detector's bytes come
        // first, out of both files' total.
        let mut offset = 0;
        if let Some(detector) = detector {
            let model_bytes = if model_present {
                0
            } else {
                danywhere_core::catalog::file_in_catalog(&filename, Some(&repo_id))
                    .map(|(_, file)| file.size_bytes)
                    .unwrap_or(model_info.size_mb * 1024 * 1024)
            };
            let progress = ProgressTarget {
                model_id: model_id.clone(),
                offset: 0,
                total: Some(detector.size_bytes() + model_bytes),
            };
            match self.fetch_language_detector(progress, &cancel_token).await {
                Ok(true) => offset = detector.size_bytes(),
                Ok(false) => {
                    info!("HF download cancelled for: {}", model_id);
                    return Ok(());
                }
                // The model works without it: Auto falls back to the first
                // preferred language and the language picker offers the
                // download, so it doesn't cost them the model.
                Err(e) => warn!(
                    "Language detector download failed; continuing with {}: {:#}",
                    model_id, e
                ),
            }
        }

        if !model_present {
            let transfer = FileTransfer::model(&model_id, &repo_id, &revision, &filename, offset);
            if !self.fetch_hf_file(&transfer, &cancel_token).await? {
                return Ok(());
            }
        }

        cleanup.disarmed = true;
        self.update_download_status()?;
        self.cancel_flags.lock().unwrap().remove(&model_id);
        self.events
            .send(CoreEvent::Download(DownloadEvent::Complete {
                model_id: model_id.clone(),
            }));
        info!("HF model {} downloaded", model_id);
        Ok(())
    }

    /// The language detector this computer keeps (`identifier_files`), when
    /// `model` needs it for Auto and it isn't on disk.
    fn missing_detector_for(&self, model: &ModelInfo) -> Option<identifier_files::DetectorFiles> {
        let languages = crate::language_detection::policy::ModelLanguages {
            languages: &model.supported_languages,
            detects: model.supports_language_detection,
            streaming: model.supports_streaming,
            needs_language: false,
        };
        if !crate::language_detection::policy::requires_language_detector(&languages) {
            return None;
        }
        self.detector_for_this_computer()
            .filter(|detector| !self.detector_on_disk(*detector))
    }

    /// Download the language detector on its own, tracked and cancelled under
    /// [`LANGUAGE_DETECTOR_ID`] like a model.
    pub async fn download_language_detector(&self) -> Result<()> {
        let cancel_token = CancellationToken::new();
        self.cancel_flags
            .lock()
            .unwrap()
            .insert(LANGUAGE_DETECTOR_ID.to_string(), cancel_token.clone());
        let fetched = self
            .fetch_language_detector(ProgressTarget::own(LANGUAGE_DETECTOR_ID), &cancel_token)
            .await;
        self.cancel_flags
            .lock()
            .unwrap()
            .remove(LANGUAGE_DETECTOR_ID);
        if fetched? {
            self.events
                .send(CoreEvent::Download(DownloadEvent::Complete {
                    model_id: LANGUAGE_DETECTOR_ID.to_string(),
                }));
        }
        Ok(())
    }

    /// Fetch the language detector this computer keeps (`identifier_files`)
    /// unless it's on disk. One transfer at a time: a second caller waits,
    /// then finds the files there. `Ok(false)` if cancelled.
    async fn fetch_language_detector(
        &self,
        progress: ProgressTarget,
        cancel_token: &CancellationToken,
    ) -> Result<bool> {
        let detector = self
            .detector_for_this_computer()
            .ok_or_else(|| anyhow::anyhow!("The catalog names no language detector"))?;
        let _single = tokio::select! {
            guard = self.detector_download.lock() => guard,
            _ = cancel_token.cancelled() => return Ok(false),
        };
        if self.detector_on_disk(detector) {
            return Ok(true);
        }
        match detector {
            identifier_files::DetectorFiles::Gguf(file) => {
                let transfer = FileTransfer::language_detector(file, progress);
                self.fetch_hf_file(&transfer, cancel_token).await
            }
            identifier_files::DetectorFiles::Folder(identifier) => {
                self.fetch_identifier_folder(identifier, progress, cancel_token)
                    .await
            }
        }
    }

    /// Fetch one file: DanyWhere tries its mirrors first (into the models
    /// dir), then Hugging Face (into the shared cache, retrying). Either way
    /// the file must match the size and hash the catalog pins for it, or it
    /// is deleted and the fetch fails. `Ok(false)` if cancelled (partial kept
    /// for resume).
    async fn fetch_hf_file(
        &self,
        transfer: &FileTransfer<'_>,
        cancel_token: &CancellationToken,
    ) -> Result<bool> {
        let model_id = transfer.label;
        let repo_id = transfer.repo_id.to_string();
        let revision = transfer.revision.to_string();
        let filename = transfer.filename;
        let cancel_token = cancel_token.clone();

        // DanyWhere: its own server (for the models marked so) and its mirror
        // come first, in that order — they also work on networks that block
        // Hugging Face — and Hugging Face is the fallback.
        for mirror in &transfer.mirrors {
            info!("Downloading {} from mirror {}", model_id, mirror.url);
            match self
                .download_from_mirror(
                    &transfer.progress,
                    &transfer.local_name(),
                    mirror,
                    cancel_token.clone(),
                )
                .await
            {
                Ok(true) => {
                    info!("{} downloaded from mirror", model_id);
                    return Ok(true);
                }
                Ok(false) => {
                    info!("Mirror download cancelled for: {}", model_id);
                    return Ok(false);
                }
                Err(e) => warn!(
                    "Mirror download failed for {} from {}: {:?}; trying the next source",
                    model_id, mirror.url, e
                ),
            }
        }

        info!(
            "Downloading {} from {}@{} ({})",
            model_id, repo_id, revision, filename
        );

        // hf-hub has no working internal retry (its retry knobs are hardcoded
        // to zero), so a single transient fault — dropped connection, a 429
        // from the resolve endpoint, a CDN blip — would otherwise fail the
        // whole download. Each attempt resumes from the `.sync.part`
        // committed-offset marker, so a retry only re-fetches what the failed
        // attempt hadn't finished.
        // Start moderately parallel for normal-network throughput, then stay
        // sequential after the first failure. Eight simultaneous connections
        // were all reset on an affected network in #1579, while one stream
        // succeeded; four is a less aggressive fast path, and every retry uses
        // the known-compatible request pattern.
        const ATTEMPT_STREAMS: [usize; 4] = [4, 1, 1, 1];
        let mut attempt: usize = 1;
        let hf_outcome = loop {
            let stream_count = ATTEMPT_STREAMS[attempt - 1];
            info!(
                "HF download attempt {}/{} for {} using {} concurrent stream(s)",
                attempt,
                ATTEMPT_STREAMS.len(),
                model_id,
                stream_count
            );

            // Fresh client per attempt so a wedged connection from the previous
            // try can't poison the retry.
            let api = self
                .hf_origin
                .api_builder()
                // Ignore cached and environment-provided credentials. A stale token
                // can make otherwise-public downloads fail authentication.
                .with_token(None)
                .with_progress(false)
                .with_max_files(stream_count)
                .build()
                .map_err(|e| anyhow::anyhow!("Failed to init Hugging Face API: {}", e))?;
            let repo = api.repo(Repo::with_revision(
                repo_id.clone(),
                RepoType::Model,
                revision.clone(),
            ));
            let progress = HfDownloadProgress::new(self.events.clone(), transfer.progress.clone());

            // hf-hub has no internal timeouts, so a wedged connection would
            // otherwise hang this attempt forever and neither the retry loop
            // nor the mirror fallback would ever fire. The watchdog cancels a
            // per-attempt child token when progress goes stale; a user cancel
            // on the parent propagates through the same child. Each wake also
            // re-emits progress, so the reported rate decays through a lull.
            let attempt_token = cancel_token.child_token();
            let watchdog = tokio::spawn({
                let probe = progress.clone();
                let attempt_token = attempt_token.clone();
                async move {
                    loop {
                        tokio::time::sleep(PROGRESS_TICK).await;
                        if attempt_token.is_cancelled() {
                            break;
                        }
                        probe.tick();
                        if probe.last_activity().elapsed() > DOWNLOAD_STALL_TIMEOUT {
                            attempt_token.cancel();
                            break;
                        }
                    }
                }
            });
            // hf-hub only observes its token inside the chunk loop — the
            // metadata/resolve request and cache lock run before it, so a hang
            // there would ignore the cancel entirely. Race the whole future
            // against the token: on cancel, grant a short grace so an attempt
            // that IS in the chunk loop can unwind gracefully (committing the
            // `.sync.part` resume offset), then drop the future outright,
            // which aborts whatever request it was wedged in.
            let mut download = std::pin::pin!(repo.download_with_progress_cancellable(
                filename,
                progress,
                attempt_token.clone()
            ));
            let result = tokio::select! {
                r = &mut download => r,
                _ = attempt_token.cancelled() => {
                    match tokio::time::timeout(Duration::from_secs(5), &mut download).await {
                        Ok(r) => r,
                        Err(_) => Err(hf_hub::api::tokio::ApiError::Cancelled),
                    }
                }
            };
            watchdog.abort();

            match result {
                Ok(path) => break Ok(path),
                Err(hf_hub::api::tokio::ApiError::Cancelled) if cancel_token.is_cancelled() => {
                    // User cancelled. hf-hub leaves the partially downloaded
                    // `.sync.part` in the shared cache, so a later attempt resumes
                    // instead of restarting. The guard resets is_downloading and
                    // drops the token; `cancel_download` already emitted
                    // `model-download-cancelled`.
                    info!("HF download cancelled for: {}", model_id);
                    return Ok(false);
                }
                Err(hf_hub::api::tokio::ApiError::Cancelled) => {
                    let err = anyhow::anyhow!(
                        "transfer stalled: no progress for {}s",
                        DOWNLOAD_STALL_TIMEOUT.as_secs()
                    );
                    // A parallel attempt may be what wedged the network. Give
                    // the connection pool a brief pause, then retry once using
                    // the known-compatible single-stream path. A sequential
                    // stall already cost DOWNLOAD_STALL_TIMEOUT, so further
                    // retries would likely just repeat it — use the mirror.
                    if stream_count == 1 || attempt >= ATTEMPT_STREAMS.len() {
                        break Err(err);
                    }
                    let delay = Duration::from_secs(1_u64 << attempt);
                    warn!(
                        "HF download attempt {}/{} stalled for {} using {} concurrent stream(s); retrying with {} stream(s) in {}s",
                        attempt,
                        ATTEMPT_STREAMS.len(),
                        model_id,
                        stream_count,
                        ATTEMPT_STREAMS[attempt],
                        delay.as_secs()
                    );
                    tokio::select! {
                        _ = tokio::time::sleep(delay) => {}
                        _ = cancel_token.cancelled() => {
                            info!("HF download cancelled for: {}", model_id);
                            return Ok(false);
                        }
                    }
                    attempt += 1;
                }
                Err(e) => {
                    // {:?} keeps the error source chain (reset vs TLS vs timeout);
                    // Display truncates it to "error sending request".
                    let err = anyhow::anyhow!("{:?}", e);
                    if attempt >= ATTEMPT_STREAMS.len() {
                        break Err(err);
                    }
                    let delay = Duration::from_secs(1_u64 << attempt);
                    warn!(
                        "HF download attempt {}/{} failed for {} using {} concurrent stream(s): {}; retrying with {} stream(s) in {}s",
                        attempt,
                        ATTEMPT_STREAMS.len(),
                        model_id,
                        stream_count,
                        err,
                        ATTEMPT_STREAMS[attempt],
                        delay.as_secs()
                    );
                    tokio::select! {
                        _ = tokio::time::sleep(delay) => {}
                        _ = cancel_token.cancelled() => {
                            info!("HF download cancelled for: {}", model_id);
                            return Ok(false);
                        }
                    }
                    attempt += 1;
                }
            }
        };

        let path = match hf_outcome {
            Ok(path) => path,
            Err(hf_error) => {
                // `attempt`, not the schedule length: a sequential stall breaks out early.
                error!(
                    "HF download failed for {} after {} attempt(s): {:?}",
                    model_id, attempt, hf_error
                );
                // The mirrors were already tried first (see above).
                return Err(anyhow::anyhow!(
                    "Download failed from {} mirror(s) and from Hugging Face after {} attempt(s): {}",
                    transfer.mirrors.len(),
                    attempt,
                    hf_error
                ));
            }
        };
        // A mirror checks its file itself (`download_from_mirror`).
        self.check_hf_download(transfer, &path).await?;
        Ok(true)
    }

    /// Direct-HTTP download of a catalog model's file from a mirror into the
    /// models dir (HF-model resolution accepts that location too). Returns
    /// `Ok(true)` on completion, `Ok(false)` if cancelled (partial kept).
    async fn download_from_mirror(
        &self,
        progress: &ProgressTarget,
        filename: &str,
        mirror: &danywhere_core::catalog::MirrorFile,
        cancel_token: CancellationToken,
    ) -> Result<bool> {
        let model_path = self.models_dir.join(filename);
        let partial_path = self.models_dir.join(format!("{}.partial", filename));
        // DanyWhere: a file of a folder (the language identifier's) goes
        // into its folder of the models dir.
        fs::create_dir_all(model_path.parent().unwrap_or(&self.models_dir))?;

        if model_path.exists() {
            return Ok(true);
        }

        match self
            .download_http_resumable(
                progress,
                &mirror.url,
                &partial_path,
                Some(mirror.size_bytes),
                Some(&mirror.sha256),
                &cancel_token,
            )
            .await?
        {
            HttpDownloadOutcome::Cancelled => Ok(false),
            HttpDownloadOutcome::Completed => {
                fs::rename(&partial_path, &model_path)?;
                info!(
                    "Mirror download of {} completed and verified ({:?})",
                    filename, model_path
                );
                Ok(true)
            }
        }
    }

    pub async fn download_model(&self, model_id: &str) -> Result<()> {
        let model_info = {
            let models = self.available_models.lock().unwrap();
            models.get(model_id).cloned()
        };

        let model_info =
            model_info.ok_or_else(|| anyhow::anyhow!("Model not found: {}", model_id))?;

        match &model_info.source {
            ModelSource::HuggingFace { repo_id, revision } => {
                self.download_hf_model(&model_info, repo_id.clone(), revision.clone())
                    .await
            }
            // A legacy file is only ever used where it already is: nothing to
            // fetch when it's there, and nowhere to fetch it from when not.
            ModelSource::Legacy => {
                if self.models_dir.join(&model_info.filename).exists() {
                    self.update_download_status()
                } else {
                    Err(anyhow::anyhow!(
                        "Legacy model files are no longer downloaded: {}",
                        model_id
                    ))
                }
            }
            ModelSource::Local => Err(anyhow::anyhow!("No download source for model")),
        }
    }

    pub fn delete_model(&self, model_id: &str) -> Result<()> {
        debug!("ModelManager: delete_model called for: {}", model_id);

        let model_info = {
            let models = self.available_models.lock().unwrap();
            models.get(model_id).cloned()
        };

        let model_info =
            model_info.ok_or_else(|| anyhow::anyhow!("Model not found: {}", model_id))?;

        debug!("ModelManager: Found model info: {:?}", model_info);

        if let ModelSource::HuggingFace { repo_id, revision } = &model_info.source {
            // Only this entry's own file, every cached copy of it. Other
            // quants of the repo are separate entries: deleting the Q8_0
            // default must not take a user's Q5_K_M with it. Per product
            // decision this hard-removes from every HF cache, including one
            // shared with other apps. A file that can't be removed (in use on
            // Windows, permissions) fails the delete so the UI says so; copies
            // removed before it stay removed, and the entry keeps reading as
            // downloaded while any copy remains.
            let mut deleted =
                Self::delete_hf_cache_file(&self.paths, repo_id, revision, &model_info.filename)?;
            // Also remove a models-dir copy (mirror fallback / manual drop-in)
            // and any resumable partial next to it.
            for path in [
                self.models_dir.join(&model_info.filename),
                self.models_dir
                    .join(format!("{}.partial", model_info.filename)),
            ] {
                if path.exists() {
                    info!("Deleting model file at: {:?}", path);
                    fs::remove_file(&path)?;
                    deleted = true;
                }
            }
            // Files already missing (e.g. removed outside Handy) is not a failure —
            // deleting is idempotent, so this still needs to fall through and clear
            // the stale "Downloaded" entry rather than erroring out and leaving it stuck.
            if !deleted {
                debug!(
                    "ModelManager: no HF cache/model files found on disk for {}; clearing stale entry",
                    model_id
                );
            }
            // Alternate quants exist only while their files are on disk.
            if Self::is_catalog_alternate_quant(repo_id, &model_info.filename) {
                self.available_models.lock().unwrap().remove(model_id);
            }
            self.update_download_status()?;
            self.events.send(CoreEvent::ModelDeleted {
                model_id: model_id.to_string(),
            });
            return Ok(());
        }

        let model_path = self.models_dir.join(&model_info.filename);
        let partial_path = self
            .models_dir
            .join(format!("{}.partial", model_info.filename));
        debug!("ModelManager: Model path: {:?}", model_path);
        debug!("ModelManager: Partial path: {:?}", partial_path);

        let mut deleted_something = false;

        // Delete complete model file if it exists
        if model_path.exists() {
            info!("Deleting model file at: {:?}", model_path);
            fs::remove_file(&model_path)?;
            info!("Model file deleted successfully");
            deleted_something = true;
        }

        // Delete partial file if it exists
        if partial_path.exists() {
            info!("Deleting partial file at: {:?}", partial_path);
            fs::remove_file(&partial_path)?;
            info!("Partial file deleted successfully");
            deleted_something = true;
        }

        // Files already missing (e.g. removed outside Handy) is not a failure —
        // deleting is idempotent, so this still needs to fall through and clear
        // the stale "Downloaded" entry rather than erroring out and leaving it stuck.
        if !deleted_something {
            debug!(
                "ModelManager: no files found on disk for {}; clearing stale entry",
                model_id
            );
        }

        // Custom models should be removed from the list entirely since they
        // have no download URL and can't be re-downloaded
        if model_info.is_custom {
            let mut models = self.available_models.lock().unwrap();
            models.remove(model_id);
            debug!("ModelManager: removed custom model from available models");
        } else {
            // Update download status (marks predefined models as not downloaded)
            self.update_download_status()?;
            debug!("ModelManager: download status updated");
        }

        // Emit event to notify UI
        self.events.send(CoreEvent::ModelDeleted {
            model_id: model_id.to_string(),
        });

        Ok(())
    }

    /// Reconcile a model that was advertised as downloaded but whose path has
    /// since disappeared. This is deliberately narrower than a full rescan: it
    /// only runs after a definitive missing-path check and cannot disturb an
    /// unrelated in-flight download.
    fn mark_model_unavailable(&self, model_id: &str) {
        let removed = {
            let mut models = self.available_models.lock().unwrap();
            let should_remove = models
                .get(model_id)
                .is_some_and(Self::disappears_when_missing);
            if should_remove {
                models.remove(model_id);
                true
            } else if let Some(model) = models.get_mut(model_id) {
                model.is_downloaded = false;
                false
            } else {
                return;
            }
        };

        if removed {
            info!("Removing vanished discovered model '{}'", model_id);
        } else {
            info!("Marking model '{}' as unavailable on disk", model_id);
        }
        // Keep the persisted preference here: an already-loaded engine may
        // still be usable, and re-downloading this model should restore it.
        // Startup and explicit Rescan perform the broader selection cleanup.
        self.events.send(CoreEvent::ModelsUpdated);
    }

    pub fn get_model_path(&self, model_id: &str) -> Result<PathBuf> {
        let model_info = self
            .get_model_info(model_id)
            .ok_or_else(|| anyhow::anyhow!("Model not found: {}", model_id))?;

        if !model_info.is_downloaded {
            return Err(anyhow::anyhow!("Model not available: {}", model_id));
        }

        // Ensure we don't return partial files/directories
        if model_info.is_downloading {
            return Err(anyhow::anyhow!(
                "Model is currently downloading: {}",
                model_id
            ));
        }

        if let ModelSource::HuggingFace { repo_id, revision } = &model_info.source {
            if let Some(path) = hf_cached_path(&self.paths, repo_id, revision, &model_info.filename)
            {
                return Ok(path);
            }
            // Mirror-fallback download or manual drop-in in the models dir.
            // The complete file only ever appears after verification, so a
            // stale `.partial` alongside it is leftover noise, not a veto —
            // clear it rather than declaring the model missing.
            let local_path = self.models_dir.join(&model_info.filename);
            if local_path.exists() {
                let partial_path = self
                    .models_dir
                    .join(format!("{}.partial", model_info.filename));
                if partial_path.exists() {
                    let _ = fs::remove_file(&partial_path);
                }
                return Ok(local_path);
            }
            self.mark_model_unavailable(model_id);
            return Err(anyhow::anyhow!(
                "Complete model file not found in HF cache or models dir: {}",
                model_id
            ));
        }

        let model_path = self.models_dir.join(&model_info.filename);
        let partial_path = self
            .models_dir
            .join(format!("{}.partial", model_info.filename));

        if !model_path.exists() {
            self.mark_model_unavailable(model_id);
            return Err(anyhow::anyhow!(
                "Complete model file not found: {}",
                model_id
            ));
        }
        if partial_path.exists() {
            return Err(anyhow::anyhow!("Model file is incomplete: {}", model_id));
        }
        Ok(model_path)
    }

    /// The spoken-language detector's file, when it is fully on disk: in the
    /// HF cache, or in the models dir (mirror fallback / manual drop-in).
    pub fn language_detector_path(&self) -> Option<PathBuf> {
        let detector = danywhere_core::catalog::LANGUAGE_DETECTOR.as_ref()?;
        hf_cached_path(
            &self.paths,
            &detector.repo_id,
            &detector.revision,
            &detector.filename,
        )
        .or_else(|| {
            let local = self.models_dir.join(&detector.filename);
            local.is_file().then_some(local)
        })
    }

    /// Where the models are; the local post-processing model's folder is
    /// inside it.
    pub fn models_dir(&self) -> &Path {
        &self.models_dir
    }

    /// The cancel tokens of the running downloads, by download id. A
    /// download of the app's own (the local post-processing model, which
    /// stays in the app) registers its token here, so
    /// [`Self::cancel_download`] stops it like a speech model's.
    pub fn download_tokens(&self) -> &Mutex<HashMap<String, CancellationToken>> {
        &self.cancel_flags
    }

    /// Where the models' state and downloads are told; the app's own
    /// download reports there too.
    pub fn event_sink(&self) -> Arc<dyn EventSink> {
        self.events.clone()
    }

    pub fn cancel_download(&self, model_id: &str) -> Result<()> {
        debug!("ModelManager: cancel_download called for: {}", model_id);

        // Trigger the cancellation token to stop the download. The HF path
        // aborts its in-flight chunk tasks and unwinds promptly; the URL path
        // observes it on the next chunk of its stream loop.
        {
            let flags = self.cancel_flags.lock().unwrap();
            if let Some(token) = flags.get(model_id) {
                token.cancel();
                info!("Cancellation token triggered for: {}", model_id);
            } else {
                warn!("No active download found for: {}", model_id);
            }
        }

        // Update state immediately for UI responsiveness
        {
            let mut models = self.available_models.lock().unwrap();
            if let Some(model) = models.get_mut(model_id) {
                model.is_downloading = false;
            }
        }

        // Update download status to reflect current state
        self.update_download_status()?;

        // Emit cancellation event so all UI components can clear their state
        self.events
            .send(CoreEvent::Download(DownloadEvent::Cancelled {
                model_id: model_id.to_string(),
            }));

        info!("Download cancellation initiated for: {}", model_id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::events::testing::RecordingSink;
    use danywhere_core::model_spec::{default_quant_file, ModelDescriptor, QuantFile};

    // hf-hub's progress goes to the sink under the transfer's target: the
    // resume offset at once, the end with every byte.
    #[tokio::test]
    async fn hf_progress_reaches_the_sink_under_its_target() {
        let sink = Arc::new(RecordingSink::default());
        let mut progress = HfDownloadProgress::new(
            sink.clone(),
            ProgressTarget {
                model_id: "parakeet".into(),
                offset: 45,
                total: Some(745),
            },
        );
        progress.init(700, "model.gguf").await;
        progress.update(100).await;
        progress.finish().await;
        let reported = |downloaded, bytes_per_sec| {
            CoreEvent::Download(DownloadEvent::Progress(DownloadProgress {
                model_id: "parakeet".into(),
                downloaded,
                total: 745,
                percentage: downloaded as f64 / 745.0 * 100.0,
                bytes_per_sec,
            }))
        };
        assert_eq!(sink.take(), [reported(145, None), reported(745, None)]);
    }

    #[test]
    fn detector_then_model_report_as_one_bar() {
        // 45 MB detector, then a 700 MB model: one bar from 0 to 745 MB.
        let detector = ProgressTarget {
            model_id: "m".into(),
            offset: 0,
            total: Some(745),
        };
        let p = detector.progress(45, 45, None);
        assert_eq!((p.model_id.as_str(), p.downloaded, p.total), ("m", 45, 745));

        let model = ProgressTarget {
            model_id: "m".into(),
            offset: 45,
            total: None,
        };
        let p = model.progress(350, 700, Some(1.0));
        assert_eq!((p.downloaded, p.total), (395, 745));
    }

    /// The seam to the local post-processing model (strand A3): the app's
    /// own download registers its token in `download_tokens`, and
    /// `cancel_download` with its id stops it like a speech model's.
    #[test]
    fn cancel_download_stops_a_download_the_app_registered() {
        use danywhere_core::app_paths::SystemDirs;
        use danywhere_core::settings::testing::MemoryFile;

        let data = TempDir::new().unwrap();
        let paths = AppPaths::new(
            SystemDirs {
                app_data: Some(data.path().to_path_buf()),
                ..SystemDirs::default()
            },
            None,
            None,
        );
        let manager = ModelManager::new(
            &paths,
            Arc::new(RecordingSink::default()),
            Arc::new(MemoryFile::default()),
        )
        .unwrap();
        let token = CancellationToken::new();
        manager
            .download_tokens()
            .lock()
            .unwrap()
            .insert("local-llm:a-model".to_string(), token.clone());

        manager.cancel_download("local-llm:a-model").unwrap();

        assert!(token.is_cancelled());
    }

    /// DanyWhere (layer rework, step 1e-a): the manager is built without the
    /// app, from its folders, an event sink and a settings file; a selected
    /// model whose files are gone is cleared in that file.
    #[test]
    fn a_manager_without_the_app_clears_a_selection_whose_files_are_gone() {
        use danywhere_core::app_paths::SystemDirs;
        use danywhere_core::settings::testing::MemoryFile;

        let data = TempDir::new().unwrap();
        let paths = AppPaths::new(
            SystemDirs {
                app_data: Some(data.path().to_path_buf()),
                ..SystemDirs::default()
            },
            None,
            None,
        );
        let mut stored = danywhere_core::settings::get_default_settings();
        stored.selected_model = "a-model-never-downloaded".to_string();
        let file = Arc::new(MemoryFile::holding(serde_json::to_value(&stored).unwrap()));

        let manager =
            ModelManager::new(&paths, Arc::new(RecordingSink::default()), file.clone()).unwrap();

        let after: danywhere_core::settings::AppSettings =
            serde_json::from_value(file.stored().unwrap()).unwrap();
        assert_eq!(after.selected_model, "");
        assert_eq!(manager.models_dir(), data.path().join("models").as_path());
        assert!(manager.models_dir().is_dir());
    }

    /// DanyWhere: a tester dictates through the server in use without any
    /// file of the model (`danywhere_core::server_dictation`), so a chosen
    /// model of the catalog stays chosen while the settings use a server, of
    /// either kind; without one it is cleared as before.
    #[test]
    fn a_selection_without_files_stays_while_the_settings_use_a_server() {
        use danywhere_core::app_paths::SystemDirs;
        use danywhere_core::settings::testing::MemoryFile;
        use danywhere_core::sharplight_server::ServerKind;

        let ultra = catalog_model("handy-computer/parakeet-ultra-gguf/")
            .id
            .clone();
        let selection_after = |set: &dyn Fn(&mut danywhere_core::settings::AppSettings)| {
            let data = TempDir::new().unwrap();
            let paths = AppPaths::new(
                SystemDirs {
                    app_data: Some(data.path().to_path_buf()),
                    ..SystemDirs::default()
                },
                None,
                None,
            );
            let mut stored = danywhere_core::settings::get_default_settings();
            stored.selected_model = ultra.clone();
            set(&mut stored);
            let file = Arc::new(MemoryFile::holding(serde_json::to_value(&stored).unwrap()));
            let _manager =
                ModelManager::new(&paths, Arc::new(RecordingSink::default()), file.clone())
                    .unwrap();
            let after: danywhere_core::settings::AppSettings =
                serde_json::from_value(file.stored().unwrap()).unwrap();
            after.selected_model
        };

        // A DanyWhere server with an address.
        assert_eq!(
            selection_after(&|settings| {
                settings.server_address = "wss://studio.example:8443".to_string();
            }),
            ultra
        );
        // A Sharplight server, at its address as the settings come.
        assert_eq!(
            selection_after(&|settings| settings.server_kind = ServerKind::Sharplight),
            ultra
        );
        // No server in use: cleared, as before.
        assert_eq!(selection_after(&|_| {}), "");
        assert_eq!(
            selection_after(&|settings| {
                settings.server_kind = ServerKind::Sharplight;
                settings.server_enabled = false;
            }),
            ""
        );
    }

    /// DanyWhere: a model the server writes a language with need not be one
    /// the app offers for download: Qwen3-ASR writes Japanese on DanyWhere's
    /// server (sidecar qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md,
    /// finding 2). The manager knows such a model of the catalog for the
    /// server, without files, and lists it from then on, also after a
    /// restart with it chosen; a file of the user's it doesn't.
    #[test]
    fn a_catalog_model_not_offered_is_known_for_the_server() {
        use danywhere_core::app_paths::SystemDirs;
        use danywhere_core::settings::testing::MemoryFile;
        use danywhere_core::sharplight_server::ServerKind;

        let qwen = danywhere_core::catalog::app_model_id("Qwen3-ASR-1.7B")
            .expect("Qwen3-ASR in the catalog")
            .to_string();
        let manager_with = |set: &dyn Fn(&mut danywhere_core::settings::AppSettings)| {
            let data = TempDir::new().unwrap();
            let paths = AppPaths::new(
                SystemDirs {
                    app_data: Some(data.path().to_path_buf()),
                    ..SystemDirs::default()
                },
                None,
                None,
            );
            let mut stored = danywhere_core::settings::get_default_settings();
            set(&mut stored);
            let file = Arc::new(MemoryFile::holding(serde_json::to_value(&stored).unwrap()));
            let manager =
                ModelManager::new(&paths, Arc::new(RecordingSink::default()), file.clone())
                    .unwrap();
            let after: danywhere_core::settings::AppSettings =
                serde_json::from_value(file.stored().unwrap()).unwrap();
            (manager, after.selected_model, data)
        };

        let (manager, _, _data) = manager_with(&|_| {});
        assert!(
            manager.get_model_info(&qwen).is_none(),
            "not offered, so not listed before"
        );
        let info = manager
            .know_for_server(&qwen)
            .expect("known for the server");
        assert_eq!(info.id, qwen);
        assert!(!info.is_downloaded);
        assert!(manager.get_model_info(&qwen).is_some());
        assert!(manager.get_available_models().iter().any(|m| m.id == qwen));
        assert!(manager.know_for_server("my-finetune.gguf").is_none());

        // Chosen for the server and started again: still chosen and known.
        let (manager, selected, _data) = manager_with(&|settings| {
            settings.server_kind = ServerKind::Sharplight;
            settings.selected_model = qwen.clone();
        });
        assert_eq!(selected, qwen);
        assert!(manager.get_model_info(&qwen).is_some());
    }
    /// A file put into the models folder is a model named after the file.
    /// Once the catalog offers that very file, it is the catalog's model
    /// under the catalog's id. A choice saved under the file's name follows
    /// the file, in the defaults and in the profiles that follow them,
    /// instead of being cleared as a model whose files are gone and replaced
    /// by the first model on disk.
    #[test]
    fn a_choice_follows_its_file_from_the_models_folder_into_the_catalog() {
        use danywhere_core::app_paths::SystemDirs;
        use danywhere_core::profiles::{Profile, ProfileValues};
        use danywhere_core::settings::testing::MemoryFile;

        const FILE_ID: &str = "nemotron-3.5-asr-streaming-0.6b-Q8_0";
        const GONE: &str = "a-model-never-downloaded";
        let nemotron = catalog_model("handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/")
            .id
            .clone();
        let parakeet = catalog_model("handy-computer/parakeet-ultra-gguf/");

        let data = TempDir::new().unwrap();
        let models = data.path().join("models");
        fs::create_dir_all(&models).unwrap();
        fs::write(models.join(format!("{FILE_ID}.gguf")), b"a model file").unwrap();
        // The offer's first model is on disk too: what an emptied choice
        // would be replaced by.
        let parakeet_file = &parakeet.default_file().unwrap().filename;
        fs::write(models.join(parakeet_file), b"a model file").unwrap();
        let paths = AppPaths::new(
            SystemDirs {
                app_data: Some(data.path().to_path_buf()),
                ..SystemDirs::default()
            },
            None,
            None,
        );

        let mut stored = danywhere_core::settings::get_default_settings();
        stored.onboarding_completed = true;
        stored.selected_model = FILE_ID.to_string();
        let defaults = ProfileValues::from_settings(&stored);
        stored.profiles.push(Profile::new(
            "profile_1795300000001",
            "Private",
            defaults.clone(),
        ));
        let mut work = Profile::new("profile_1795300000002", "Work", defaults.clone());
        work.values.selected_model = GONE.to_string();
        work.own.insert("selected_model".to_string());
        stored.profiles.push(work);
        stored.default_values = Some(defaults);
        let file = Arc::new(MemoryFile::holding(serde_json::to_value(&stored).unwrap()));

        let manager =
            ModelManager::new(&paths, Arc::new(RecordingSink::default()), file.clone()).unwrap();

        // One entry for the file, the catalog's; none under the file's name.
        let listed = manager.get_available_models();
        assert!(listed.iter().any(|m| m.id == nemotron && m.is_downloaded));
        assert!(listed.iter().all(|m| m.id != FILE_ID));

        let after: danywhere_core::settings::AppSettings =
            serde_json::from_value(file.stored().unwrap()).unwrap();
        assert_eq!(after.selected_model, nemotron, "the values in use");
        assert_eq!(
            after.default_values.as_ref().unwrap().selected_model,
            nemotron,
            "the defaults"
        );
        assert_eq!(
            after.profiles[0].values.selected_model, nemotron,
            "a profile that follows the defaults"
        );
        assert!(after.profiles[0].own.is_empty());
        // A profile's own choice of another model is left alone.
        assert_eq!(after.profiles[1].values.selected_model, GONE);
        assert!(after.profiles[1].own.contains("selected_model"));
    }
    use std::fs::File;
    use std::io::Write;
    use tempfile::TempDir;

    fn add_cached_model(cache: &Path, repo_id: &str, revision: &str, filename: &str) -> PathBuf {
        let repo_dir = cache.join(format!("models--{}", repo_id.replace('/', "--")));
        let snapshot = repo_dir.join("snapshots").join(revision).join(filename);
        fs::create_dir_all(snapshot.parent().unwrap()).unwrap();
        fs::create_dir_all(repo_dir.join("refs")).unwrap();
        fs::write(repo_dir.join("refs").join(revision), revision).unwrap();
        fs::write(&snapshot, b"model").unwrap();
        snapshot
    }

    #[test]
    fn test_hf_cached_path_falls_back_to_legacy_cache() {
        let active = TempDir::new().unwrap();
        let legacy = TempDir::new().unwrap();
        let expected = add_cached_model(
            legacy.path(),
            "handy-computer/test-model",
            "old-revision",
            "model.gguf",
        );
        let caches = vec![
            Cache::new(active.path().to_path_buf()),
            Cache::new(legacy.path().to_path_buf()),
        ];

        assert_eq!(
            hf_cached_path_in(
                &caches,
                "handy-computer/test-model",
                "old-revision",
                "model.gguf"
            ),
            Some(expected)
        );
    }

    #[test]
    fn test_hf_cached_path_prefers_active_cache() {
        let active = TempDir::new().unwrap();
        let legacy = TempDir::new().unwrap();
        let expected = add_cached_model(
            active.path(),
            "handy-computer/test-model",
            "revision",
            "model.gguf",
        );
        add_cached_model(
            legacy.path(),
            "handy-computer/test-model",
            "revision",
            "model.gguf",
        );
        let caches = vec![
            Cache::new(active.path().to_path_buf()),
            Cache::new(legacy.path().to_path_buf()),
        ];

        assert_eq!(
            hf_cached_path_in(
                &caches,
                "handy-computer/test-model",
                "revision",
                "model.gguf"
            ),
            Some(expected)
        );
    }

    /// A file in snapshot `commit` with no ref pointing at it — how
    /// huggingface_hub leaves a download made at a commit revision, and how an
    /// earlier pin looks once the catalog moves on.
    fn add_unreferenced_snapshot_file(
        cache: &Path,
        repo_id: &str,
        commit: &str,
        filename: &str,
    ) -> PathBuf {
        let path = cache
            .join(format!("models--{}", repo_id.replace('/', "--")))
            .join("snapshots")
            .join(commit)
            .join(filename);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"model").unwrap();
        path
    }

    fn catalog_model(id_prefix: &str) -> &'static ModelDescriptor {
        danywhere_core::catalog::CATALOG
            .iter()
            .find(|d| d.id.starts_with(id_prefix))
            .unwrap_or_else(|| panic!("catalog has {id_prefix}"))
    }

    fn hf_source(desc: &ModelDescriptor) -> (&str, &str) {
        match &desc.source {
            ModelSource::HuggingFace { repo_id, revision } => (repo_id, revision),
            _ => panic!("catalog descriptors are HF-sourced"),
        }
    }

    #[test]
    fn test_every_retired_model_has_a_downloadable_replacement() {
        // A missing replacement would silently hide a row in the migration UI.
        // DanyWhere offers a smaller selection and keeps its data in its own
        // directory, where Handy's ONNX models never were; only retired models
        // whose replacement it offers need a migration row.
        let mut registry = HashMap::new();
        ModelManager::seed_catalog_models(&mut registry);
        let offered_repo = |repo: &str| {
            danywhere_core::catalog::CATALOG.iter().any(|d| {
                matches!(&d.source, ModelSource::HuggingFace { repo_id, .. } if repo_id == repo)
            })
        };
        for retired in RETIRED_ONNX_MODELS
            .iter()
            .filter(|r| offered_repo(r.replacement_repo))
        {
            let replacement = registry
                .values()
                .find(|info| {
                    matches!(&info.source, ModelSource::HuggingFace { repo_id, .. }
                        if repo_id == retired.replacement_repo)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "{}: replacement {} is not offered",
                        retired.id, retired.replacement_repo
                    )
                });
            assert!(
                !danywhere_core::catalog::mirror_fallbacks(&replacement.id).is_empty(),
                "{}: replacement {} has no mirror fallback",
                retired.id,
                replacement.id
            );
        }
    }

    #[test]
    fn test_cache_lookup_prefers_pin_then_main_then_any_snapshot() {
        let cache = TempDir::new().unwrap();
        let repo = "someone/model";
        let revision = "a".repeat(40);
        let old = add_unreferenced_snapshot_file(cache.path(), repo, "unknown", "model.gguf");
        let main = add_cached_model(cache.path(), repo, "main", "model.gguf");
        let pin = add_unreferenced_snapshot_file(cache.path(), repo, &revision, "model.gguf");
        let caches = vec![Cache::new(cache.path().to_path_buf())];

        assert_eq!(
            hf_cached_paths_in(&caches, repo, &revision, "model.gguf"),
            vec![pin.clone(), main.clone(), old.clone()]
        );
        for expected in [pin, main, old] {
            assert_eq!(
                hf_cached_path_in(&caches, repo, &revision, "model.gguf"),
                Some(expected.clone())
            );
            fs::remove_file(expected).unwrap();
        }
        assert!(hf_cached_path_in(&caches, repo, &revision, "model.gguf").is_none());
    }

    /// A ref file names a commit; one that holds a path (absolute or with
    /// `..`) leads neither the lookup nor a delete out of the cache.
    #[test]
    fn test_cache_lookup_follows_only_refs_that_name_a_commit() {
        let root = TempDir::new().unwrap();
        let cache = root.path().join("cache");
        let repo = "someone/model";
        let repo_dir = cache.join(Repo::new(repo.to_string(), RepoType::Model).folder_name());
        fs::create_dir_all(repo_dir.join("snapshots")).unwrap();
        fs::create_dir_all(repo_dir.join("refs")).unwrap();
        let outside = root.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        let caches = vec![Cache::new(cache.clone())];

        let mut followed = Vec::new();
        for target in [
            outside.to_string_lossy().into_owned(),
            "../../../outside".to_string(),
        ] {
            fs::write(outside.join("model.gguf"), b"not from the cache").unwrap();
            fs::write(repo_dir.join("refs").join("main"), &target).unwrap();
            let found = hf_cached_paths_in(&caches, repo, "main", "model.gguf");
            ModelManager::delete_hf_cache_file_in(&caches, repo, "main", "model.gguf").unwrap();
            if !found.is_empty() || !outside.join("model.gguf").exists() {
                followed.push(target);
            }
        }
        assert!(
            followed.is_empty(),
            "{} of 2 refs led out of the cache: {followed:?}",
            followed.len()
        );
    }

    #[test]
    fn test_old_q5_is_discovered_and_survives_deleting_all_q8_copies() {
        let desc = catalog_model("handy-computer/whisper-large-v3-turbo-gguf/");
        let (repo, revision) = hf_source(desc);
        let q5 = desc.files.iter().find(|f| f.quant == "Q5_K_M").unwrap();
        let q8 = desc.default_file().unwrap();
        assert_eq!(q8.quant, "Q8_0");

        let cache = TempDir::new().unwrap();
        let legacy = TempDir::new().unwrap();
        let old = add_unreferenced_snapshot_file(cache.path(), repo, "unknown", &q5.filename);
        let caches = vec![
            Cache::new(cache.path().to_path_buf()),
            Cache::new(legacy.path().to_path_buf()),
        ];
        for cache in &caches {
            for rev in [revision, "main", "unknown"] {
                add_unreferenced_snapshot_file(cache.path(), repo, rev, &q8.filename);
            }
        }
        let readme = old.parent().unwrap().join("README.md");
        fs::write(&readme, "unrelated file").unwrap();

        let mut models = HashMap::new();
        ModelManager::seed_catalog_models(&mut models);
        ModelManager::discover_hf_cache_models_in(cache.path(), &mut models);
        let info = &models[&format!("{repo}/{}", q5.filename)];
        assert!(info.is_downloaded);
        assert_eq!(info.name, format!("{} (Q5_K_M)", desc.name));
        assert!(models.contains_key(&desc.id));

        assert!(
            ModelManager::delete_hf_cache_file_in(&caches, repo, revision, &q8.filename).unwrap()
        );
        assert!(hf_cached_paths_in(&caches, repo, revision, &q8.filename).is_empty());
        assert_eq!(
            hf_cached_path_in(&caches, repo, revision, &q5.filename),
            Some(old)
        );
        assert!(readme.exists());
    }

    /// An HF-style cached file: a snapshot symlink to a blob named after its
    /// content, so copies at several revisions can share one blob.
    #[cfg(unix)]
    fn add_cached_blob(cache: &Path, repo_id: &str, commit: &str, filename: &str) -> PathBuf {
        let repo_dir = cache.join(format!("models--{}", repo_id.replace('/', "--")));
        let blob = repo_dir.join("blobs").join("b".repeat(64));
        fs::create_dir_all(blob.parent().unwrap()).unwrap();
        fs::write(&blob, b"model").unwrap();
        let pointer = repo_dir.join("snapshots").join(commit).join(filename);
        fs::create_dir_all(pointer.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&blob, &pointer).unwrap();
        pointer
    }

    #[cfg(unix)]
    #[test]
    fn test_delete_preserves_other_filenames_sharing_a_blob() {
        let cache = TempDir::new().unwrap();
        let repo = "someone/model";
        let first = add_cached_blob(cache.path(), repo, "first", "model.gguf");
        let second = add_cached_blob(cache.path(), repo, "second", "model.gguf");
        let other = add_cached_blob(cache.path(), repo, "second", "other.gguf");
        let blob = fs::canonicalize(&other).unwrap();
        let caches = vec![Cache::new(cache.path().to_path_buf())];

        assert!(
            ModelManager::delete_hf_cache_file_in(&caches, repo, "main", "model.gguf").unwrap()
        );
        assert!(fs::symlink_metadata(first).is_err());
        assert!(fs::symlink_metadata(second).is_err());
        assert!(other.is_file());
        assert!(
            ModelManager::delete_hf_cache_file_in(&caches, repo, "main", "other.gguf").unwrap()
        );
        assert!(!blob.exists());
    }

    #[cfg(unix)]
    #[test]
    fn test_delete_reports_a_file_it_cant_remove() {
        // A file that can't be removed (in use on Windows, permissions) must
        // fail the delete, not report success while the model stays on disk.
        use std::os::unix::fs::PermissionsExt;

        let desc = catalog_model("handy-computer/canary-180m-flash-gguf/");
        let (repo_id, revision) = hf_source(desc);
        let filename = &desc.default_file().unwrap().filename;
        let caches_in = |cache: &TempDir| vec![Cache::new(cache.path().to_path_buf())];
        let lock =
            |dir: &Path, mode| fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();

        // Plain file (hf-hub's no-symlink layout) in a read-only snapshot.
        let cache = TempDir::new().unwrap();
        let file = add_cached_model(cache.path(), repo_id, revision, filename);
        lock(file.parent().unwrap(), 0o555);
        let result =
            ModelManager::delete_hf_cache_file_in(&caches_in(&cache), repo_id, revision, filename);
        lock(file.parent().unwrap(), 0o755);
        assert!(result.is_err(), "undeletable file read as {result:?}");
        assert!(file.exists());

        // Symlinked blob in a read-only blobs dir: the pointer stays, so the
        // entry still (correctly) reads as downloaded.
        let cache = TempDir::new().unwrap();
        let pointer = add_cached_blob(cache.path(), repo_id, revision, filename);
        let blobs = hf_repo_dir(&pointer).unwrap().join("blobs");
        lock(&blobs, 0o555);
        let result =
            ModelManager::delete_hf_cache_file_in(&caches_in(&cache), repo_id, revision, filename);
        lock(&blobs, 0o755);
        assert!(result.is_err(), "undeletable blob read as {result:?}");
        assert!(pointer.exists(), "pointer removed while its blob stayed");
    }

    #[test]
    fn test_effective_language_falls_back_to_canonical_chinese() {
        let languages = vec!["zh-Hant".to_string()];

        assert_eq!(effective_language("auto", &[], &languages, false), "zh");
    }

    #[test]
    fn test_effective_language_falls_back_to_the_one_preferred_language() {
        let languages = vec!["en".to_string(), "es-ES".to_string(), "de".to_string()];
        let spanish = vec!["es".to_string()];
        let several = vec!["es".to_string(), "de".to_string()];
        let unheard = vec!["ja".to_string()];

        // A model that must be told: the one language they speak.
        assert_eq!(
            effective_language("auto", &spanish, &languages, false),
            "es-ES"
        );
        // Several, or one the model doesn't hear: the English fallback.
        assert_eq!(
            effective_language("auto", &several, &languages, false),
            "en"
        );
        assert_eq!(
            effective_language("auto", &unheard, &languages, false),
            "en"
        );
        // A model that detects stays on auto; a usable intent still wins.
        assert_eq!(
            effective_language("auto", &spanish, &languages, true),
            "auto"
        );
        assert_eq!(effective_language("de", &spanish, &languages, false), "de");
    }

    #[test]
    fn test_effective_language_resolves_bare_intent_to_concrete_locale() {
        // A model advertising full BCP-47 locales (e.g. Nemotron Streaming):
        // a bare intent must resolve to the exact code the engine expects, not
        // be handed back as the bare form the prompt table may not contain.
        let languages = vec![
            "en-US".to_string(),
            "en-GB".to_string(),
            "es-ES".to_string(),
            "zh-CN".to_string(),
            "ja-JP".to_string(),
        ];

        assert_eq!(effective_language("en", &[], &languages, true), "en-US");
        assert_eq!(effective_language("es", &[], &languages, true), "es-ES");
        // `zh`/`ja` have no bare entry in this model's table; resolve to locale.
        assert_eq!(effective_language("zh", &[], &languages, true), "zh-CN");
        assert_eq!(effective_language("ja", &[], &languages, true), "ja-JP");
        // An unsupported intent still auto-detects when the model can.
        assert_eq!(effective_language("fr", &[], &languages, true), "auto");
    }

    #[test]
    fn nemotron_streaming_resolves_a_language_to_its_own_variant() {
        // The offered model whose languages carry a region. The picker saves
        // a bare language and the engine wants the model's exact code; of two
        // variants of one language the catalog's first is taken.
        let info = catalog_model("handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/")
            .to_model_info(&DiskStatus::default());
        let languages = &info.supported_languages;
        assert_eq!(languages.len(), 32);
        assert!(info.supports_language_selection);
        assert!(info.supports_language_detection);
        for (intent, code) in [
            ("de", "de-DE"),
            ("en", "en-US"),
            ("es", "es-US"),
            ("fr", "fr-FR"),
            ("pt", "pt-BR"),
            ("zh", "zh-CN"),
            ("zh-Hant", "zh-CN"),
            ("no", "nb-NO"),
            ("hu", "hu-HU"),
        ] {
            assert_eq!(
                effective_language(intent, &[], languages, true),
                code,
                "{intent}"
            );
        }
        // A language it doesn't hear, such as Slovenian or Hebrew, is left to
        // its own detection, like Auto.
        for intent in ["auto", "sl", "he"] {
            assert_eq!(
                effective_language(intent, &[], languages, true),
                "auto",
                "{intent}"
            );
        }
    }

    #[test]
    fn test_effective_language_preserves_intent_across_model_code_variants() {
        assert_eq!(
            effective_language("no", &[], &["nb".to_string()], true),
            "nb"
        );
        assert_eq!(
            effective_language("nb", &[], &["no".to_string()], true),
            "no"
        );
        assert_eq!(
            effective_language("tl", &[], &["fil".to_string()], true),
            "fil"
        );
        assert_eq!(
            effective_language("fil", &[], &["tl".to_string()], true),
            "tl"
        );
        assert_eq!(
            effective_language("jv", &[], &["jw".to_string()], true),
            "jw"
        );
        assert_eq!(
            effective_language("he", &[], &["iw".to_string()], true),
            "iw"
        );
    }

    #[test]
    fn test_effective_language_prefers_exact_norwegian_code() {
        let languages = vec!["no".to_string(), "nb".to_string()];

        assert_eq!(effective_language("nb", &[], &languages, true), "nb");
        assert_eq!(effective_language("no", &[], &languages, true), "no");
    }

    #[test]
    fn test_canonicalize_supported_languages_collapses_chinese_scripts() {
        let languages = canonicalize_supported_languages(
            vec!["en", "zh", "zh-Hans", "zh-Hant", "yue"]
                .into_iter()
                .map(String::from)
                .collect(),
        );

        assert_eq!(languages, vec!["en", "zh", "yue"]);
    }

    fn build_test_gguf_string_metadata(kvs: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(&(kvs.len() as u64).to_le_bytes());
        for (key, value) in kvs {
            push_gguf_str(&mut out, key);
            out.extend_from_slice(&8u32.to_le_bytes()); // GGUF string value type.
            push_gguf_str(&mut out, value);
        }
        out
    }

    #[test]
    fn test_discover_custom_transcribe_models() {
        let temp_dir = TempDir::new().unwrap();
        let models_dir = temp_dir.path().to_path_buf();

        // Create test .bin files
        let mut custom_file = File::create(models_dir.join("my-custom-model.bin")).unwrap();
        custom_file.write_all(b"fake model data").unwrap();

        let mut another_file = File::create(models_dir.join("whisper_medical_v2.bin")).unwrap();
        another_file.write_all(b"another fake model").unwrap();

        // Custom GGUF model (also supported by transcribe-cpp)
        let mut gguf_file = File::create(models_dir.join("my-gguf-model.gguf")).unwrap();
        gguf_file
            .write_all(&build_test_gguf_string_metadata(&[(
                "general.name",
                "Friendly GGUF Name",
            )]))
            .unwrap();

        // Create files that should be ignored
        File::create(models_dir.join(".hidden-model.bin")).unwrap(); // Hidden file
        File::create(models_dir.join("readme.txt")).unwrap(); // Non-model file
        File::create(models_dir.join("ggml-small.bin")).unwrap(); // Predefined filename
        File::create(models_dir.join("download.bin.partial")).unwrap(); // Partial download
        fs::create_dir(models_dir.join("some-directory.bin")).unwrap(); // Directory

        // Set up available_models with a predefined Whisper model
        let mut models = HashMap::new();
        models.insert(
            "small".to_string(),
            ModelInfo {
                id: "small".to_string(),
                name: "Whisper Small".to_string(),
                description: "Test".to_string(),
                filename: "ggml-small.bin".to_string(),
                source: ModelSource::Legacy,
                size_mb: 100,
                is_downloaded: false,
                is_downloading: false,
                partial_size: 0,
                accuracy_score: 0.5,
                speed_score: 0.5,
                supports_translation: true,
                is_recommended: false,
                supported_languages: vec!["en".to_string()],
                supports_language_selection: true,
                is_custom: false,
                supports_streaming: false,
                // Legacy entry: preserve the historical "Auto offered" behavior.
                // (Catalog GGUFs and on-disk probes derive this from metadata.)
                supports_language_detection: true,
                supports_vocabulary: true,
            },
        );

        // Discover custom models
        ModelManager::discover_custom_transcribe_models(&models_dir, &mut models).unwrap();

        // Should have discovered 2 custom models (my-custom-model and whisper_medical_v2)
        assert!(models.contains_key("my-custom-model"));
        assert!(models.contains_key("whisper_medical_v2"));

        // Verify custom model properties
        let custom = models.get("my-custom-model").unwrap();
        assert_eq!(custom.name, "My Custom Model");
        assert_eq!(custom.filename, "my-custom-model.bin");
        assert!(matches!(custom.source, ModelSource::Local)); // Custom models have no remote source
        assert!(custom.is_downloaded);
        assert!(custom.is_custom);
        assert!(ModelManager::disappears_when_missing(custom));
        assert_eq!(custom.accuracy_score, 0.0);
        assert_eq!(custom.speed_score, 0.0);
        assert!(custom.supported_languages.is_empty());

        // Verify underscore handling
        let medical = models.get("whisper_medical_v2").unwrap();
        assert_eq!(medical.name, "Whisper Medical V2");

        // Verify .gguf models are discovered too (extension stripped for the id)
        assert!(models.contains_key("my-gguf-model"));
        let gguf = models.get("my-gguf-model").unwrap();
        assert_eq!(gguf.filename, "my-gguf-model.gguf");
        assert_eq!(gguf.name, "Friendly GGUF Name");
        assert!(gguf.is_custom);

        // Should NOT have discovered hidden, non-model, predefined, partial, or directories
        assert!(!models.contains_key(".hidden-model"));
        assert!(!models.contains_key("readme"));
        assert!(!models.contains_key("download.bin"));
        assert!(!models.contains_key("some-directory"));
    }

    #[test]
    fn test_discover_custom_models_empty_dir() {
        let temp_dir = TempDir::new().unwrap();
        let models_dir = temp_dir.path().to_path_buf();

        let mut models = HashMap::new();
        let count_before = models.len();

        ModelManager::discover_custom_transcribe_models(&models_dir, &mut models).unwrap();

        // No new models should be added
        assert_eq!(models.len(), count_before);
    }

    #[test]
    fn a_mirrored_language_detector_is_not_a_custom_model() {
        let temp_dir = TempDir::new().unwrap();
        let detector = danywhere_core::catalog::LANGUAGE_DETECTOR.as_ref().unwrap();
        fs::write(temp_dir.path().join(&detector.filename), b"gguf").unwrap();

        let mut models = HashMap::new();
        ModelManager::discover_custom_transcribe_models(temp_dir.path(), &mut models).unwrap();
        assert!(models.is_empty());
    }

    #[test]
    fn test_discover_custom_models_nonexistent_dir() {
        let models_dir = PathBuf::from("/nonexistent/path/that/does/not/exist");

        let mut models = HashMap::new();
        let count_before = models.len();

        // Should not error, just return Ok
        let result = ModelManager::discover_custom_transcribe_models(&models_dir, &mut models);
        assert!(result.is_ok());
        assert_eq!(models.len(), count_before);
    }

    #[test]
    fn test_catalog_quant_rendering() {
        let desc = ModelDescriptor {
            id: "org/repo/model-Q8_0.gguf".to_string(),
            source: ModelSource::HuggingFace {
                repo_id: "org/repo".to_string(),
                revision: "main".to_string(),
            },
            name: "Model".to_string(),
            description: "desc".to_string(),
            caps: CapabilityProbe::default(),
            files: vec![
                QuantFile {
                    filename: "model-Q4_K_M.gguf".to_string(),
                    quant: "Q4_K_M".to_string(),
                    size_bytes: 1,
                },
                QuantFile {
                    filename: "model-Q8_0.gguf".to_string(),
                    quant: "Q8_0".to_string(),
                    size_bytes: 2,
                },
            ],
            default_quant: Some("Q8_0".to_string()),
            speed_score: 0.5,
            accuracy_score: 0.5,
            recommended_rank: None,
            recommended: true,
        };
        let status = DiskStatus::default();

        // Default quant: plain name, badge intact.
        let default_info = desc.to_model_info(&status);
        assert_eq!(default_info.name, "Model");
        assert!(default_info.is_recommended);

        // Alternate quant: suffixed name, own id, no badge.
        let alt_info = desc.to_model_info_for_file(&desc.files[0], &status);
        assert_eq!(alt_info.id, "org/repo/model-Q4_K_M.gguf");
        assert_eq!(alt_info.name, "Model (Q4_K_M)");
        assert_eq!(alt_info.filename, "model-Q4_K_M.gguf");
        assert!(!alt_info.is_recommended);
        assert!(!alt_info.is_custom);

        // Catalog defaults stay visible for re-download when their file is gone.
        assert!(!ModelManager::disappears_when_missing(&default_info));

        let mut selection_models = HashMap::new();
        selection_models.insert(default_info.id.clone(), default_info.clone());
        assert!(!ModelManager::selected_model_is_available(
            &selection_models,
            &default_info.id
        ));
        selection_models
            .get_mut(&default_info.id)
            .unwrap()
            .is_downloaded = true;
        assert!(ModelManager::selected_model_is_available(
            &selection_models,
            &default_info.id
        ));

        // The default rendered through the per-file path matches to_model_info,
        // so seeded entries and discovered defaults can never diverge.
        let same = desc.to_model_info_for_file(&desc.files[1], &status);
        assert_eq!(same.id, default_info.id);
        assert_eq!(same.name, default_info.name);
        assert_eq!(same.is_recommended, default_info.is_recommended);
    }

    #[test]
    fn test_discover_catalog_alternate_quant_in_models_dir() {
        // A real catalog model with more than one quant.
        let desc = danywhere_core::catalog::CATALOG
            .iter()
            .find(|d| d.files.len() > 1)
            .expect("catalog offers multi-quant models");
        let default_filename = default_quant_file(&desc.files, desc.default_quant.as_deref())
            .unwrap()
            .filename
            .clone();
        let alt = desc
            .files
            .iter()
            .find(|f| f.filename != default_filename)
            .unwrap();

        let temp_dir = TempDir::new().unwrap();
        // Content is never probed for catalog-matched files, so empty files do.
        fs::write(temp_dir.path().join(&alt.filename), b"").unwrap();
        fs::write(temp_dir.path().join(&default_filename), b"").unwrap();

        let mut models = HashMap::new();
        ModelManager::seed_catalog_models(&mut models);
        let seeded = models.len();
        ModelManager::discover_custom_transcribe_models(temp_dir.path(), &mut models).unwrap();

        // The alternate quant surfaces as a catalog-grade HF entry…
        let ModelSource::HuggingFace { repo_id, .. } = &desc.source else {
            panic!("catalog descriptors are HF-sourced");
        };
        let alt_id = format!("{}/{}", repo_id, alt.filename);
        let info = models.get(&alt_id).expect("alternate quant discovered");
        assert_eq!(info.name, format!("{} ({})", desc.name, alt.quant));
        assert_eq!(info.description, desc.description);
        assert!(info.is_downloaded);
        assert!(!info.is_custom);
        assert!(matches!(info.source, ModelSource::HuggingFace { .. }));
        assert!(ModelManager::disappears_when_missing(info));

        // …while the default-quant file dedups onto its seeded entry: exactly
        // one new id, and no filename-stem custom entries for either file.
        assert_eq!(models.len(), seeded + 1);
        assert!(!models.contains_key(alt.filename.trim_end_matches(".gguf")));
        assert!(!models.contains_key(default_filename.trim_end_matches(".gguf")));
    }

    fn push_gguf_str(out: &mut Vec<u8>, val: &str) {
        out.extend_from_slice(&(val.len() as u64).to_le_bytes());
        out.extend_from_slice(val.as_bytes());
    }

    fn write_synthetic_gguf(path: &Path, arch: &str, languages: &[&str]) {
        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(&0x4655_4747u32.to_le_bytes()); // magic "GGUF"
        out.extend_from_slice(&3u32.to_le_bytes()); // version
        out.extend_from_slice(&0u64.to_le_bytes()); // tensor_count
        out.extend_from_slice(&2u64.to_le_bytes()); // kv_count
                                                    // general.architecture : string
        push_gguf_str(&mut out, "general.architecture");
        out.extend_from_slice(&8u32.to_le_bytes()); // STRING
        push_gguf_str(&mut out, arch);
        // general.languages : array<string>
        push_gguf_str(&mut out, "general.languages");
        out.extend_from_slice(&9u32.to_le_bytes()); // ARRAY
        out.extend_from_slice(&8u32.to_le_bytes()); // elem STRING
        out.extend_from_slice(&(languages.len() as u64).to_le_bytes());
        for l in languages {
            push_gguf_str(&mut out, l);
        }
        fs::write(path, out).unwrap();
    }

    #[test]
    fn test_discover_hf_cache_keeps_the_cache_folder_casing() {
        // HF repo ids are case-insensitive, so another tool can cache a catalog
        // repo under other casing. On a case-sensitive filesystem only that
        // casing finds the file again, so it must not take the catalog's.
        // (DanyWhere offers no catalog repo with capitals, so the cache folder
        // carries them instead; the property under test is the same.)
        let filename = "whisper-large-v3-turbo-Q8_0.gguf";
        let folder_repo = "handy-computer/Whisper-Large-V3-Turbo-gguf";
        assert!(danywhere_core::catalog::file_in_catalog(
            filename,
            Some("handy-computer/whisper-large-v3-turbo-gguf")
        )
        .is_some());

        let cache = TempDir::new().unwrap();
        let path = add_cached_model(cache.path(), folder_repo, "main", filename);
        write_synthetic_gguf(&path, "whisper", &["en", "de"]);

        let mut models = HashMap::new();
        ModelManager::discover_hf_cache_models_in(cache.path(), &mut models);

        let info = models
            .values()
            .find(|m| m.filename == filename)
            .expect("cached file is listed");
        assert!(
            matches!(&info.source, ModelSource::HuggingFace { repo_id, .. } if repo_id == folder_repo),
            "listed under {:?}, not the cache folder's casing",
            info.source
        );
    }

    #[test]
    fn test_discover_hf_cache_models_filters_by_arch() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        // ASR repo: a whisper gguf -> should be discovered.
        let repo = root.join("models--handy-computer--whisper-test");
        fs::create_dir_all(repo.join("snapshots").join("abc123")).unwrap();
        fs::create_dir_all(repo.join("refs")).unwrap();
        fs::write(repo.join("refs").join("main"), "abc123").unwrap();
        write_synthetic_gguf(
            &repo
                .join("snapshots")
                .join("abc123")
                .join("whisper-q8.gguf"),
            "whisper",
            &["en", "de"],
        );

        // Non-ASR (llama) gguf -> must be ignored.
        let repo2 = root.join("models--someone--llama-7b");
        fs::create_dir_all(repo2.join("snapshots").join("def456")).unwrap();
        fs::create_dir_all(repo2.join("refs")).unwrap();
        fs::write(repo2.join("refs").join("main"), "def456").unwrap();
        write_synthetic_gguf(
            &repo2.join("snapshots").join("def456").join("llama-q8.gguf"),
            "llama",
            &[],
        );

        let mut models = HashMap::new();
        ModelManager::discover_hf_cache_models_in(root, &mut models);

        let id = "handy-computer/whisper-test/whisper-q8.gguf";
        let m = models.get(id).expect("whisper gguf should be discovered");
        assert!(m.is_downloaded);
        assert!(
            matches!(&m.source, ModelSource::HuggingFace { repo_id, revision }
            if repo_id == "handy-computer/whisper-test" && revision == "abc123")
        );
        assert_eq!(
            m.supported_languages,
            vec!["en".to_string(), "de".to_string()]
        );
        assert!(
            !models.contains_key("someone/llama-7b/llama-q8.gguf"),
            "non-ASR gguf must be ignored"
        );
    }

    #[test]
    fn catalog_models_say_whether_they_take_word_lists() {
        let takes = |prefix: &str| {
            catalog_model(prefix)
                .to_model_info(&DiskStatus::default())
                .supports_vocabulary
        };
        assert!(takes("handy-computer/whisper-large-v3-turbo-gguf/"));
        assert!(takes("handy-computer/whisper-small-gguf/"));
        assert!(!takes("handy-computer/canary-1b-v2-gguf/"));
        assert!(!takes("handy-computer/canary-180m-flash-gguf/"));
        assert!(!takes("handy-computer/parakeet-ultra-gguf/"));
    }

    #[test]
    fn models_found_on_disk_say_whether_they_take_word_lists() {
        let dir = TempDir::new().unwrap();
        write_synthetic_gguf(&dir.path().join("my-whisper.gguf"), "whisper", &["de"]);
        write_synthetic_gguf(&dir.path().join("my-parakeet.gguf"), "parakeet", &["de"]);
        let mut models = HashMap::new();
        ModelManager::discover_custom_transcribe_models(dir.path(), &mut models).unwrap();
        assert!(models["my-whisper"].supports_vocabulary);
        assert!(!models["my-parakeet"].supports_vocabulary);

        let cache = TempDir::new().unwrap();
        let path = add_cached_model(
            cache.path(),
            "someone/whisper-x-gguf",
            "main",
            "whisper-x.gguf",
        );
        write_synthetic_gguf(&path, "whisper", &["en"]);
        let mut cached = HashMap::new();
        ModelManager::discover_hf_cache_models_in(cache.path(), &mut cached);
        let info = cached
            .values()
            .find(|m| m.filename == "whisper-x.gguf")
            .expect("cached file is listed");
        assert!(info.supports_vocabulary);
    }

    // DanyWhere downloads no model from Handy's server: the legacy Whisper
    // entries keep their ids and files but carry no address to fetch from.
    #[test]
    fn legacy_whisper_models_carry_no_download_address() {
        let models = ModelManager::legacy_whisper_models();
        assert_eq!(models.len(), 5);
        let mut with_address: Vec<String> = models
            .values()
            .filter_map(|m| {
                let source = serde_json::to_string(&m.source).unwrap();
                source
                    .contains("://")
                    .then(|| format!("{}: {}", m.id, source))
            })
            .collect();
        with_address.sort();
        assert!(
            with_address.is_empty(),
            "{} of {} legacy entries name a download address:\n{}",
            with_address.len(),
            models.len(),
            with_address.join("\n")
        );
    }

    // A legacy file already in the models dir keeps working: it is found
    // under its old id (not as a custom model of its own) and reads as
    // downloaded; the legacy entries without a file stay known but absent.
    #[test]
    fn legacy_whisper_file_on_disk_is_still_found_and_used() {
        let dir = TempDir::new().unwrap();
        File::create(dir.path().join("ggml-small.bin"))
            .unwrap()
            .write_all(b"ggml")
            .unwrap();
        let mut models = ModelManager::legacy_whisper_models();
        ModelManager::discover_custom_transcribe_models(dir.path(), &mut models).unwrap();
        ModelManager::refresh_download_status(
            &AppPaths::new(Default::default(), None, None),
            dir.path(),
            &mut models,
            &HashSet::new(),
        );

        let small = &models["small"];
        assert!(small.is_downloaded);
        assert!(!small.is_custom);
        assert_eq!(small.filename, "ggml-small.bin");
        assert!(!ModelManager::disappears_when_missing(small));
        assert!(
            !models.contains_key("ggml-small"),
            "no second, custom entry"
        );
        for id in ["medium", "turbo", "large", "breeze-asr"] {
            assert!(!models[id].is_downloaded, "{id}");
        }
        assert_eq!(models.len(), 5);
    }

    fn rust_files_under(dir: &Path, files: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rust_files_under(&path, files);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }

    // No Rust file and no line of the bindings names an address on Handy's
    // servers (a host under its domain, a link to it, a mail address there).
    // The link to Handy's donation page is the one address allowed.
    #[test]
    fn no_address_on_handys_servers_in_rust_code_or_bindings() {
        // src-tauri: the app's crate, with every crate of the workspace.
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = vec![
            manifest.join("build.rs"),
            manifest.join("../src/bindings.ts"),
        ];
        rust_files_under(&manifest.join("src"), &mut files);
        rust_files_under(&manifest.join("crates"), &mut files);
        // Spelled in parts so that this test doesn't find itself.
        let domain = ["handy", "computer"].join(".");
        let donation = format!("{domain}/donate");
        let mut found = Vec::new();
        for file in &files {
            let text = fs::read_to_string(file).unwrap();
            for (number, line) in text.lines().enumerate() {
                for (at, _) in line.match_indices(domain.as_str()) {
                    let is_address = matches!(line[..at].chars().last(), Some('/' | '.' | '@'));
                    if is_address && !line[at..].starts_with(donation.as_str()) {
                        found.push(format!(
                            "{}:{}: {}",
                            file.display(),
                            number + 1,
                            line.trim()
                        ));
                    }
                }
            }
        }
        assert!(
            found.is_empty(),
            "{} address(es) on Handy's servers:\n{}",
            found.len(),
            found.join("\n")
        );
    }
}
