//! DanyWhere: the app's side of `danywhere_core::updates::install`: Tauri's
//! updater plugin as the port `UpdatePackage`, the coordinator's board,
//! History's jobs and the work beside them as the gate, the windows as the
//! sink, and every Quit that installs what waits for it.
//!
//! The package loaded is kept in the cache folder (`update/`, in the data
//! folder of the portable copy) until it is installed or a newer version
//! takes its place. A version that waits for the Quit is kept there with
//! the wish and the update file's answer it was found with
//! (`danywhere-<version>.wish.json`), so a shutdown or a crash doesn't lose
//! it: the next start (`at_start`, before a window opens or a key is
//! registered) checks the kept package's signature again against that
//! answer (`Updater::restore_update`, `Update::verify`) and installs it
//! first where that asks for no password, once per version; else it waits
//! as loaded. Each start lets go of what isn't newer than the running
//! version and of what a cut-off write left (`PackageStore::tidy`), and,
//! on a thread of its own, of the installer's folders the updater left in
//! the system's temporary folder for this version or an earlier one
//! (`leftovers`, by the core's `updates::leftovers`).
//!
//! Which Quit installs: the tray's Quit everywhere, which the menu bar's Quit
//! on ⌘Q and the window's Ctrl+Q are too (`quit`, off the main thread); on
//! macOS also the Dock's Quit and a log-out, which end the app through
//! `terminate:` straight to `RunEvent::Exit` (`at_exit`):
//! macOS swaps the new bundle in with one rename once it is unpacked, so a
//! shutdown that ends the process meanwhile leaves the old one whole. On
//! Linux and Windows nothing but that Quit and a restart ends the app
//! through `RunEvent::Exit` except a signal, which installs nothing (an
//! AppImage half written wouldn't start); the next start installs it.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use danywhere_core::app_windows::{self, OwnWindow};
use danywhere_core::transcription_coordinator::TranscriptionCoordinator;
use danywhere_core::updates::install::{
    self as install, AppWork, AtStart, DictationGate, Failure, InstallFailure, LoadSink, QuitWish,
    UpdateInstaller, UpdateLoad, UpdatePackage,
};
use log::{info, warn};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};
use tauri_specta::Event;

/// The updater's own errors in the reasons a person can act on.
pub(crate) fn failure_of(error: &tauri_plugin_updater::Error) -> Failure {
    failure_on(error, cfg!(target_os = "macos"))
}

/// [`failure_of`] on macOS or elsewhere, for the tests of both.
pub(crate) fn failure_on(error: &tauri_plugin_updater::Error, macos: bool) -> Failure {
    use tauri_plugin_updater::Error as E;
    let reason = match error {
        // Nothing more came on an open connection for `SILENCE_LIMIT`. Its
        // error is wrapped as a decode error while the body is read, so
        // this comes first.
        E::Reqwest(error) if error.is_timeout() => InstallFailure::Stalled,
        // Something answered, but not with an update: a server's error, or
        // a sign-in page of a hotel's network, as a failed look says it.
        E::Reqwest(error) if error.is_decode() || error.is_status() => InstallFailure::Server,
        E::Reqwest(_) => InstallFailure::Offline,
        E::Network(_)
        | E::ReleaseNotFound
        | E::Serialization(_)
        | E::Semver(_)
        | E::UrlParse(_)
        | E::InvalidUpdaterFormat
        | E::BinaryNotFoundInArchive => InstallFailure::Server,
        E::TargetNotFound(_) | E::TargetsNotFound(_) | E::UnsupportedOs | E::UnsupportedArch => {
            InstallFailure::Platform
        }
        E::Minisign(_)
        | E::Base64(_)
        | E::SignatureUtf8(_)
        | E::SignedVersionMismatch { .. }
        | E::MissingSignedVersion => InstallFailure::Signature,
        // zenity's or kdialog's question closed without a password.
        E::AuthenticationFailed => InstallFailure::PasswordRefused,
        // pkexec, the graphical sudo and the terminal's all failed: the
        // password not given, or dpkg or rpm failed with it; the plugin
        // doesn't say which.
        E::DebInstallFailed | E::PackageInstallFailed => InstallFailure::PackageInstaller,
        // No temporary folder could be made in any place: a full disk.
        E::TempDirNotFound => InstallFailure::DiskFull,
        // On macOS the administrator's question was refused (osascript).
        E::Io(io) if macos && io.kind() == io::ErrorKind::PermissionDenied => {
            InstallFailure::PasswordRefused
        }
        E::Io(io) => return io_failure(io),
        _ => InstallFailure::Other,
    };
    Failure::new(reason, error.to_string())
}

/// A file's error: a full disk says so, anything else is told as it is.
pub(crate) fn io_failure(error: &io::Error) -> Failure {
    let reason = match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => InstallFailure::DiskFull,
        _ => InstallFailure::Other,
    };
    Failure::new(reason, error.to_string())
}

/// How long a request of the updater may go without a single byte
/// arriving before it fails as stalled ([`InstallFailure::Stalled`]). It
/// limits the silence, never the whole download: a slow line that still
/// moves goes on as long as it needs. A working line is never silent this
/// long: even at 56 kbit/s a segment of 1.4 kB comes every quarter of a
/// second, and the longest pause a working TCP connection makes, its
/// retransmissions after losses doubling from one second (1 + 2 + 4 + 8 +
/// 16 = 31 s for the same segment lost five times running), and a change
/// of Wi-Fi or mobile cell (seconds) stay well below it. What gets past it
/// is a server or a proxy that holds the connection open and sends
/// nothing more; reqwest's TCP keepalive only ends a connection whose
/// other end is gone.
pub(crate) const SILENCE_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

/// The updater's requests, the look at the update file and the package's
/// loading, with `limit` for the time without a byte (reqwest's
/// `read_timeout`, which starts again with each read).
pub(crate) fn within_silence(
    builder: tauri_plugin_updater::UpdaterBuilder,
    limit: std::time::Duration,
) -> tauri_plugin_updater::UpdaterBuilder {
    builder.configure_client(move |client| client.read_timeout(limit))
}

/// What is kept beside a package that waits for the Quit: the wish, and
/// the update file's answer it was found with, from which the next start
/// makes the update again without the net.
#[derive(Serialize, Deserialize)]
pub(crate) struct KeptWish {
    pub(crate) wish: QuitWish,
    pub(crate) release: serde_json::Value,
}

/// Where a loaded package waits: one file, named after its version, and
/// beside it the wish while it waits for the Quit.
pub(crate) struct PackageStore {
    dir: PathBuf,
}

const PACKAGE: &str = "update";
const WISH: &str = "wish.json";

impl PackageStore {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn named(&self, version: &str, kind: &str) -> PathBuf {
        // A version is digits, dots, letters and hyphens; anything else
        // isn't part of a file's name.
        let name: String = version
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
            .collect();
        self.dir.join(format!("danywhere-{name}.{kind}"))
    }

    fn file(&self, version: &str) -> PathBuf {
        self.named(version, PACKAGE)
    }

    /// The package kept for `version`, if any.
    pub(crate) fn kept(&self, version: &str) -> Option<Vec<u8>> {
        std::fs::read(self.file(version)).ok()
    }

    /// Writes `bytes` to `file`, aside first and then renamed, so a write
    /// cut off never leaves a whole-looking file.
    fn write_whole(file: &Path, bytes: &[u8]) -> io::Result<()> {
        let partial = file.with_extension("partial");
        let written =
            std::fs::write(&partial, bytes).and_then(|()| std::fs::rename(&partial, file));
        if written.is_err() {
            let _ = std::fs::remove_file(&partial);
        }
        written
    }

    /// Keeps `bytes` as `version`'s package and lets every other file go.
    pub(crate) fn keep(&self, version: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        std::fs::create_dir_all(&self.dir)?;
        let file = self.file(version);
        Self::write_whole(&file, bytes)?;
        self.forget_all_but(Some(&file));
        Ok(file)
    }

    /// Keeps the wish for the package of its version, or lets every wish go.
    pub(crate) fn keep_wish(&self, kept: Option<&KeptWish>) -> io::Result<()> {
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let is_wish = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(&format!(".{WISH}")));
                let ours = kept.is_some_and(|kept| path == self.named(&kept.wish.version, WISH));
                if is_wish && !ours {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
        let Some(kept) = kept else {
            return Ok(());
        };
        std::fs::create_dir_all(&self.dir)?;
        let bytes = serde_json::to_vec(kept).map_err(io::Error::other)?;
        Self::write_whole(&self.named(&kept.wish.version, WISH), &bytes)
    }

    /// The wish kept, with its package, where both are there and read.
    pub(crate) fn kept_wish(&self) -> Option<(KeptWish, Vec<u8>)> {
        let entries = std::fs::read_dir(&self.dir).ok()?;
        entries.flatten().find_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            if !name.ends_with(&format!(".{WISH}")) {
                return None;
            }
            let kept: KeptWish = match std::fs::read(&path)
                .map_err(|error| error.to_string())
                .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()))
            {
                Ok(kept) => kept,
                Err(error) => {
                    warn!("Updates: a kept wish can't be read ({error}); let go");
                    return None;
                }
            };
            if path != self.named(&kept.wish.version, WISH) {
                return None;
            }
            let package = self.kept(&kept.wish.version)?;
            Some((kept, package))
        })
    }

    /// At a start: lets go of every file that isn't of a version newer
    /// than `running` and of what a cut-off write left.
    pub(crate) fn tidy(&self, running: &str) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            let version = name.strip_prefix("danywhere-").and_then(|rest| {
                rest.strip_suffix(&format!(".{PACKAGE}"))
                    .or_else(|| rest.strip_suffix(&format!(".{WISH}")))
            });
            let keep = version
                .is_some_and(|version| danywhere_core::updates::version::newer(version, running));
            if !keep {
                match std::fs::remove_file(&path) {
                    Ok(()) => info!("Updates: let go of {name}, no update newer than {running}"),
                    Err(error) => warn!("Updates: couldn't remove {name}: {error}"),
                }
            }
        }
    }

    /// Lets every package go but `keep`; a wish for another version goes
    /// with its package.
    pub(crate) fn forget_all_but(&self, keep: Option<&Path>) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let wish_of_kept = keep.map(|keep| keep.with_extension(WISH));
        for entry in entries.flatten() {
            let path = entry.path();
            if Some(path.as_path()) != keep && Some(&path) != wish_of_kept.as_ref() {
                if let Err(error) = std::fs::remove_file(&path) {
                    warn!("Updates: couldn't remove an old package: {error}");
                }
            }
        }
    }
}

/// The updater plugin as the installer's port.
pub(crate) struct PluginPackage {
    app: AppHandle,
    store: PackageStore,
    /// The update the last look found.
    found: Mutex<Option<Update>>,
    /// The update whose package is in the store, checked.
    loaded: Mutex<Option<Update>>,
    /// Windows: the plugin ran our step before its installer
    /// (`before_installer`), and which windows were open then.
    before_installer: Arc<BeforeInstaller>,
}

#[derive(Default)]
struct BeforeInstaller {
    ran: AtomicBool,
    windows: Mutex<Vec<OwnWindow>>,
}

impl PluginPackage {
    pub(crate) fn new(app: AppHandle, store: PackageStore) -> Self {
        Self {
            app,
            store,
            found: Mutex::new(None),
            loaded: Mutex::new(None),
            before_installer: Arc::default(),
        }
    }

    fn updater(&self) -> Result<tauri_plugin_updater::Updater, tauri_plugin_updater::Error> {
        let app = self.app.clone();
        let before = self.before_installer.clone();
        // Windows: the installer is started and the process ends without
        // `RunEvent::Exit`; what that does runs right before, only once the
        // package is unpacked and the installer about to start, in the
        // place of the plugin's own step (`cleanup_before_exit`), which it
        // runs too. Elsewhere the plugin never calls it.
        let builder = self.app.updater_builder().on_before_exit(move || {
            *before
                .windows
                .lock()
                .unwrap_or_else(PoisonError::into_inner) =
                crate::app_ports::main_window::own_windows(&app);
            before.ran.store(true, Ordering::SeqCst);
            crate::end_of_app(&app);
            app.cleanup_before_exit();
        });
        let builder = within_silence(builder, SILENCE_LIMIT);
        #[cfg(debug_assertions)]
        let builder = try_out::builder(&self.app, builder)?;
        builder.build()
    }

    fn loaded(&self) -> Option<Update> {
        self.loaded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The installer didn't start after the plugin's step before it
    /// (Windows: a virus scanner blocked it, say): the tray and the windows
    /// come back, so the failure shows and the app runs on in sight.
    fn back_after_failed_installer(&self) {
        if !self.before_installer.ran.swap(false, Ordering::SeqCst) {
            return;
        }
        warn!("Updates: the installer didn't start; the tray and the windows come back");
        crate::tray::recreate_tray_icon(&self.app);
        let windows = std::mem::take(
            &mut *self
                .before_installer
                .windows
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        if app_windows::any_open(&windows) {
            crate::app_ports::windows::show_again(&self.app, &windows);
        }
    }

    /// The update of a kept wish, its package checked against it: made
    /// again from the kept answer without the net where the package's
    /// signature names its version (`Updater::restore_update` requires
    /// that); else, as for packages signed by a Tauri CLI that doesn't
    /// write the version, from a look at the update file, `within` at
    /// most, which has to name the same version. The package isn't loaded
    /// again either way.
    fn update_for_kept(
        &self,
        kept: &KeptWish,
        package: &[u8],
        within: Option<std::time::Duration>,
    ) -> Result<Update, Failure> {
        let version = &kept.wish.version;
        let offline = self
            .updater()
            .and_then(|updater| updater.restore_update(kept.release.clone()))
            .and_then(|update| {
                let update = update.ok_or(tauri_plugin_updater::Error::ReleaseNotFound)?;
                update.verify(package)?;
                Ok(update)
            });
        let error = match offline {
            Ok(update) if update.version == *version => return Ok(update),
            Ok(update) => {
                return Err(Failure::new(
                    InstallFailure::Signature,
                    format!("the kept answer names {}", update.version),
                ))
            }
            Err(error) => error,
        };
        info!("Updates: the kept {version} needs a look to be checked ({error})");
        let mut builder = within_silence(self.app.updater_builder(), SILENCE_LIMIT);
        #[cfg(debug_assertions)]
        {
            builder = try_out::builder(&self.app, builder).map_err(|error| failure_of(&error))?;
        }
        if let Some(within) = within {
            builder = builder.timeout(within);
        }
        let updater = builder.build().map_err(|error| failure_of(&error))?;
        let found = tauri::async_runtime::block_on(updater.check())
            .map_err(|error| failure_of(&error))?
            .filter(|update| update.version == *version)
            .ok_or_else(|| {
                Failure::new(
                    InstallFailure::Server,
                    format!("the update file no longer names {version}"),
                )
            })?;
        found.verify(package).map_err(|error| failure_of(&error))?;
        Ok(found)
    }

    /// Takes the update of a kept wish as the one loaded.
    fn load_kept(
        &self,
        kept: &KeptWish,
        package: &[u8],
        within: Option<std::time::Duration>,
    ) -> Result<(), Failure> {
        let update = self.update_for_kept(kept, package, within)?;
        *self.loaded.lock().unwrap_or_else(PoisonError::into_inner) = Some(update);
        Ok(())
    }
}

impl UpdatePackage for PluginPackage {
    fn find(&self) -> Result<Option<String>, Failure> {
        let updater = self.updater().map_err(|error| failure_of(&error))?;
        let update =
            tauri::async_runtime::block_on(updater.check()).map_err(|error| failure_of(&error))?;
        let version = update.as_ref().map(|update| update.version.clone());
        *self.found.lock().unwrap_or_else(PoisonError::into_inner) = update;
        Ok(version)
    }

    fn load(
        &self,
        version: &str,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), Failure> {
        let update = self
            .found
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .filter(|update| update.version == version)
            .ok_or_else(|| Failure::new(InstallFailure::Other, "no update found to load"))?;
        if let Some(bytes) = self.store.kept(version) {
            match update.verify(&bytes) {
                Ok(()) => {
                    info!(
                        "Updates: the package of {version} was kept from before; not loaded again"
                    );
                    let size = bytes.len() as u64;
                    progress(size, Some(size));
                    *self.loaded.lock().unwrap_or_else(PoisonError::into_inner) = Some(update);
                    return Ok(());
                }
                Err(error) => {
                    warn!("Updates: the kept package of {version} didn't pass the check ({error}); loaded again");
                }
            }
        }
        let mut received = 0u64;
        let bytes = tauri::async_runtime::block_on(update.download(
            |chunk, total| {
                received += chunk as u64;
                progress(received, total);
            },
            || {},
        ))
        .map_err(|error| failure_of(&error))?;
        self.store
            .keep(version, &bytes)
            .map_err(|error| io_failure(&error))?;
        *self.loaded.lock().unwrap_or_else(PoisonError::into_inner) = Some(update);
        Ok(())
    }

    fn install(&self, restart_after: bool) -> Result<(), Failure> {
        if self.loaded().is_none() {
            // A version that waited from before this start, not checked
            // yet: checked now, from what is kept beside its package.
            let (kept, package) = self
                .store
                .kept_wish()
                .ok_or_else(|| Failure::new(InstallFailure::Other, "no update loaded"))?;
            self.load_kept(&kept, &package, None)?;
        }
        let update = self
            .loaded()
            .ok_or_else(|| Failure::new(InstallFailure::Other, "no update loaded"))?;
        let bytes = self
            .store
            .kept(&update.version)
            .ok_or_else(|| Failure::new(InstallFailure::Other, "the loaded package is gone"))?;
        let installed = update
            .restart_after_install(restart_after)
            .install(&bytes)
            .map_err(|error| failure_of(&error));
        match &installed {
            Ok(()) => {
                *self.loaded.lock().unwrap_or_else(PoisonError::into_inner) = None;
                self.store.forget_all_but(None);
            }
            Err(_) => self.back_after_failed_installer(),
        }
        installed
    }

    fn install_ends_process(&self) -> bool {
        cfg!(windows)
    }

    fn save_fields(&self) {
        super::package_replaced::save_fields(&self.app);
    }

    fn restart(&self) {
        restart_app(&self.app);
    }

    fn version_on_disk(&self) -> Option<String> {
        super::package_replaced::version_on_disk(&self.app)
    }

    fn remember(&self, wish: Option<&QuitWish>) {
        let kept = wish.and_then(|wish| {
            // The answer of the update loaded, or the one kept from before
            // this start for the same version.
            let release = self
                .loaded()
                .filter(|update| update.version == wish.version)
                .map(|update| update.raw_json)
                .or_else(|| {
                    self.store
                        .kept_wish()
                        .filter(|(kept, _)| kept.wish.version == wish.version)
                        .map(|(kept, _)| kept.release)
                });
            if release.is_none() {
                warn!(
                    "Updates: {} isn't loaded; its wish isn't kept",
                    wish.version
                );
            }
            release.map(|release| KeptWish {
                wish: wish.clone(),
                release,
            })
        });
        if let Err(error) = self.store.keep_wish(kept.as_ref()) {
            warn!("Updates: the wish for the next start couldn't be kept: {error}");
        }
    }
}

/// The windows and the tray hear of each change.
struct WindowsHear(AppHandle);

impl LoadSink for WindowsHear {
    fn changed(&self, load: &UpdateLoad) {
        #[cfg(debug_assertions)]
        drive::told(load);
        if let Err(error) = crate::app_events::UpdateLoadChanged(load.clone()).emit(&self.0) {
            warn!("Updates: couldn't tell the windows: {error}");
        }
    }
}

/// The app's installer, in Tauri's state.
pub(crate) struct Installer(pub(crate) UpdateInstaller);

/// What the start found and hands on to `manage`: the package, and the
/// version that waits as loaded.
struct FoundAtStart(Mutex<Option<(PluginPackage, Option<QuitWish>)>>);

fn store_dir(app: &AppHandle) -> PathBuf {
    let paths = app.state::<danywhere_core::app_paths::AppPaths>();
    let dir = if paths.is_portable() {
        paths.data_dir()
    } else {
        paths.app_cache_dir()
    };
    dir.unwrap_or_else(|_| std::env::temp_dir().join("danywhere"))
        .join("update")
}

/// How long a start waits for the update file where a kept package's
/// signature doesn't name its version and only a look can check it.
const LOOK_AT_START_WITHIN: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether this copy installs updates itself, and whether the system asks
/// for the password then (`UpdateWay`).
pub(crate) fn way() -> danywhere_core::updates::UpdateWay {
    danywhere_core::updates::UpdateWay::of(crate::update_checks::packaging())
}

/// At the start, before a window opens or a key is registered: tidies the
/// store and does what a version kept for the start after a Quit asks
/// (`install::at_start`). Where it installs, DanyWhere starts again as the
/// new version and this never returns.
pub(crate) fn at_start(app: &AppHandle) {
    // The relauncher's note on macOS, the restarter's after a package
    // replaced on disk on Linux (`app_ports::package_replaced`).
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    relaunch::tell_at_start(app);
    let running = app.package_info().version.to_string();
    leftovers::remove_in_background(app.package_info().name.clone(), running.clone());
    let store = PackageStore::new(store_dir(app));
    store.tidy(&running);
    let package = PluginPackage::new(app.clone(), PackageStore::new(store_dir(app)));
    let found = store.kept_wish();
    let way = way();
    let step = if way.installs() {
        install::at_start(
            found.as_ref().map(|(kept, _)| kept.wish.clone()),
            &running,
            way == danywhere_core::updates::UpdateWay::InstallsWithPassword,
        )
    } else {
        AtStart::Forget
    };
    let waits = match (step, found) {
        (AtStart::Nothing, _) => None,
        (AtStart::Forget, found) => {
            if found.is_some() {
                info!("Updates: the version kept for this start isn't installed here; let go");
            }
            store.forget_all_but(None);
            None
        }
        (AtStart::InstallNow(wish), Some((kept, bytes))) => {
            match package.load_kept(&kept, &bytes, Some(LOOK_AT_START_WITHIN)) {
                Ok(()) => match install::install_at_start(&package, wish) {
                    Ok(()) => {
                        info!(
                            "Updates: {} is installed; DanyWhere starts again",
                            kept.wish.version
                        );
                        restart_at_start(app);
                    }
                    Err(waits) => Some(waits),
                },
                // A package that doesn't pass the check is never installed.
                Err(failure) if failure.reason == InstallFailure::Signature => {
                    warn!(
                        "Updates: the kept {} didn't pass the check; let go",
                        kept.wish.version
                    );
                    store.forget_all_but(None);
                    None
                }
                // Not checked now (no connection, say): it waits as
                // loaded, and the Quit or a click checks it again.
                Err(failure) => {
                    warn!(
                        "Updates: the kept {} couldn't be checked at the start ({:?}); it waits",
                        kept.wish.version, failure.reason
                    );
                    let waits = QuitWish {
                        failed: Some(failure.reason),
                        ..wish
                    };
                    package.remember(Some(&waits));
                    Some(waits)
                }
            }
        }
        (AtStart::WaitAsLoaded(wish), Some(_)) => Some(wish),
        (AtStart::InstallNow(_) | AtStart::WaitAsLoaded(_), None) => None,
    };
    app.manage(FoundAtStart(Mutex::new(Some((package, waits)))));
}

/// Ends DanyWhere and starts it again: after an update's install, and
/// after every setting was reset or restored (`settings_reset`).
pub(crate) fn restart_app(app: &AppHandle) {
    // Through `RunEvent::Exit`, which writes the settings' last change
    // and gives back the clipboard, then the new process starts. On
    // macOS our relauncher starts it once this process ended, in place
    // of Tauri's restart (`relaunch`).
    #[cfg(target_os = "macos")]
    if relaunch::after_this_process(app) {
        app.exit(0);
        return;
    }
    app.request_restart();
}

/// Starts DanyWhere again from `setup`, on the main thread, before
/// anything of the app runs, as Tauri's `restart` there does: without
/// `RunEvent::Exit`. On macOS our relauncher starts the new version once
/// this process ended, since the single-instance socket still listens until
/// then (`relaunch`).
fn restart_at_start(app: &AppHandle) -> ! {
    #[cfg(target_os = "macos")]
    if relaunch::after_this_process(app) {
        app.cleanup_before_exit();
        std::process::exit(0);
    }
    app.restart()
}

/// Builds the installer and keeps it in the app's state; after the
/// coordinator and History's jobs are there.
pub(crate) fn manage(app: &AppHandle) {
    let (package, waits) = app
        .try_state::<FoundAtStart>()
        .and_then(|found| {
            found
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
        })
        .unwrap_or_else(|| {
            (
                PluginPackage::new(app.clone(), PackageStore::new(store_dir(app))),
                None,
            )
        });
    let board = app.state::<TranscriptionCoordinator>().phase_board();
    let work = app.state::<AppWork>().inner().clone();
    let jobs: Option<Arc<danywhere_transcription::transcription_jobs::TranscriptionJobManager>> =
        app.try_state::<Arc<danywhere_transcription::transcription_jobs::TranscriptionJobManager>>(
        )
        .map(|jobs| jobs.inner().clone());
    let gate = DictationGate::new(board, work, move || {
        jobs.as_ref().is_some_and(|jobs| jobs.at_work())
    });
    let installer = UpdateInstaller::new(package, gate, WindowsHear(app.clone()));
    if let Some(wish) = waits {
        info!("Updates: {} waits for the Quit, from before", wish.version);
        installer.restore(&wish);
    }
    app.manage(Installer(installer));
    #[cfg(debug_assertions)]
    drive::open(app, &store_dir(app));
}

/// The installer, once `manage` ran.
pub(crate) fn installer(app: &AppHandle) -> Option<UpdateInstaller> {
    app.try_state::<Installer>().map(|kept| kept.0.clone())
}

/// A dictation ended: a wait for it looks again.
pub(crate) fn dictation_ended(app: &AppHandle) {
    if let Some(installer) = installer(app) {
        installer.dictation_ended();
    }
}

/// The tray's Quit is under way: a second one does nothing more.
#[derive(Default)]
pub(crate) struct Quitting(AtomicBool);

/// Whether DanyWhere quits: the tray's Quit, or any Quit that installs a
/// loaded update first (`UpdateInstaller::at_quit`, also the Dock's on
/// macOS); starts are held then until the app ends, and it doesn't
/// start again.
pub(crate) fn quitting(app: &AppHandle) -> bool {
    app.try_state::<Quitting>()
        .is_some_and(|quitting| quitting.0.load(Ordering::SeqCst))
        || installer(app).is_some_and(|installer| installer.quitting())
}

/// DanyWhere's own Quit, the tray's, the menu bar's (⌘Q) and the window's
/// (Ctrl+Q), once the window saved or its time is over
/// (`danywhere_core::quit`): a package waiting for it is installed first,
/// off the main thread (installing may ask on it for a password), an install
/// under way is waited for, then the app ends. macOS's own end (the Dock's
/// Quit, a log-out) comes here too (`super::quit::hear_the_system`); another
/// system's shutdown or a signal never does.
pub(crate) fn quit(app: &AppHandle) {
    if app
        .try_state::<Quitting>()
        .is_some_and(|quitting| quitting.0.swap(true, Ordering::SeqCst))
    {
        info!("Updates: Quit asked again while it quits; nothing more");
        return;
    }
    // A package replaced on disk restarts nothing once the person quits.
    super::package_replaced::app_ends(app, danywhere_core::updates::replaced::Ending::Person);
    let app = app.clone();
    std::thread::spawn(move || {
        if let Some(installer) = installer(&app) {
            if installer.at_quit() {
                info!("Updates: installed as DanyWhere quits; the next start is the new version");
            }
        }
        super::quit::end(&app);
    });
}

/// `RunEvent::Exit`, however the app ends: on macOS an end of the system's
/// that nobody put off (`super::quit::hear_the_system`) comes here without
/// DanyWhere's own Quit, so what waits for the
/// Quit is installed here too (a bundle swapped in with one rename once it
/// is unpacked). Elsewhere only the tray's Quit installs, which came first;
/// a signal installs nothing, and the next start does.
pub(crate) fn at_exit(app: &AppHandle) {
    if !cfg!(target_os = "macos") {
        return;
    }
    if let Some(installer) = installer(app) {
        if installer.at_quit() {
            info!("Updates: installed as DanyWhere quits; the next start is the new version");
        }
    }
}

/// Trying an update out without a release (`scripts/update-try/`): in a
/// debug build only, `DANYWHERE_UPDATE_TRY_ENDPOINT` and
/// `DANYWHERE_UPDATE_TRY_PUBKEY` name a local update file and the
/// throwaway key its package is signed with. A release build never reads
/// them, so its key is always the one in `tauri.conf.json`.
#[cfg(debug_assertions)]
mod drive;

#[cfg(debug_assertions)]
mod try_out {
    use tauri::AppHandle;
    use tauri_plugin_updater::UpdaterBuilder;

    /// The variables, else what a start with the try-out's door kept for
    /// the version the system starts after the update (`drive`).
    pub(super) fn builder(
        app: &AppHandle,
        builder: UpdaterBuilder,
    ) -> Result<UpdaterBuilder, tauri_plugin_updater::Error> {
        match super::drive::update_file(app) {
            (Some(endpoint), Some(pubkey)) => {
                log::warn!("Updates: trying out a local update file, signed by a throwaway key");
                let url = endpoint
                    .parse()
                    .map_err(tauri_plugin_updater::Error::UrlParse)?;
                Ok(builder.endpoints(vec![url])?.pubkey(pubkey))
            }
            _ => Ok(builder),
        }
    }
}

mod leftovers;
#[cfg(any(target_os = "macos", target_os = "linux", all(test, unix)))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) mod relaunch;

#[cfg(test)]
mod tests;
