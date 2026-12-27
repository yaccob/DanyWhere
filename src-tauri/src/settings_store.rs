//! The app's settings file and the access to the settings through the app's
//! handle: the app-layer part of the settings (layer rework, step S1). The
//! settings' model, defaults, migrations and the rules of reading and
//! changing them are in the core module `settings`, which knows neither
//! Tauri nor the OS; the file itself is `danywhere_storage::settings_disk`
//! (atomic writes, an unreadable file set aside, backups); this module
//! opens it in the app's data folder, tells the user what it found and
//! gives the core the [`SystemFacts`] of this system.

use std::sync::{Arc, Mutex, OnceLock};

use log::debug;
use tauri::{AppHandle, Manager};

use danywhere_core::app_paths::AppPaths;
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::notices::{self, NoticeSource};
use danywhere_core::post_process_effort::EffortMemory;
use danywhere_core::profile_layers::taken_back::TakenValues;
use danywhere_core::profiles::{DeletedProfile, Profile};
use danywhere_core::settings;
use danywhere_core::settings::secrets::{self, WindowMarks};
use danywhere_core::settings::{
    AppSettings, Generation, SettingsFile, SystemFacts, SETTINGS_STORE_PATH,
};
use danywhere_storage::settings_disk::{self, Options, SettingsDisk};
use danywhere_storage::workflows_file::WorkflowsFile;

use crate::app_ports::AppSide;

/// Whether `a` and `b` are the same text, at compile time.
const fn same_text(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

// The settings keep their own copies of these, so that they know no engine
// and no sign-in; the build fails when a copy and its module part.
const _: () = assert!(same_text(
    settings::LOCAL_MODEL_PROVIDER_ID,
    crate::local_llm::PROVIDER_ID
));
const _: () = assert!(same_text(
    settings::LOCAL_MODEL_BASE_URL,
    crate::local_llm::BASE_URL
));
const _: () = assert!(same_text(
    settings::CHATGPT_API_BASE,
    crate::post_process_signin::chatgpt::API_BASE
));

/// The app's settings file, `settings_store.json` in its data folder (the
/// portable `Data/` folder in portable mode), kept in the app's state and
/// opened at its first use: after the app's folders are known, and never in
/// a second instance that only hands its arguments to the running app.
pub struct SettingsFileSlot {
    /// A one-shot run from the command line (`--transcribe-file`,
    /// `--list-devices`, `--list-models`), which may run next to the app:
    /// it reads the file and changes nothing on disk.
    passive: bool,
    disk: OnceLock<Arc<SettingsDisk>>,
    /// The workflows kept beside it, read from the disk once.
    workflows: OnceLock<WorkflowsFile>,
    /// The generation the last read found settled
    /// (`SettingsFile::settled_at`).
    settled_at: Mutex<Option<Generation>>,
    /// What the window got in place of the secrets, for this run.
    marks: WindowMarks,
    /// What the providers refused and their model lists said about effort
    /// in this run, which every value read carries
    /// (`SettingsFile::effort_memory`, `post_process_effort`).
    effort_memory: EffortMemory,
}

impl SettingsFileSlot {
    pub fn new(passive: bool) -> Self {
        Self {
            passive,
            disk: OnceLock::new(),
            workflows: OnceLock::new(),
            settled_at: Mutex::new(None),
            marks: WindowMarks::new(),
            effort_memory: EffortMemory::new(),
        }
    }
}

/// The app's settings file, opened at the first call.
fn disk(app: &AppHandle) -> Arc<SettingsDisk> {
    let slot = app.state::<SettingsFileSlot>();
    slot.disk.get_or_init(|| open(app, slot.passive)).clone()
}

/// The workflows kept beside the settings file (`workflows.json`), never
/// written by a passive run; read from the disk once.
fn workflows_file(app: &AppHandle) -> &WorkflowsFile {
    let slot = app.state::<SettingsFileSlot>().inner();
    slot.workflows
        .get_or_init(|| WorkflowsFile::beside(disk(app).path(), slot.passive))
}

/// Opens the file. Nothing here may read the settings or raise a notice:
/// both would ask for the file being opened.
fn open(app: &AppHandle, passive: bool) -> Arc<SettingsDisk> {
    let path = app
        .state::<AppPaths>()
        .data_file(SETTINGS_STORE_PATH)
        .expect("The app's data folder is unknown, so its settings can't be kept");
    let disk = Arc::new(SettingsDisk::open_with(
        path,
        Options {
            passive,
            ..Options::default()
        },
    ));
    if !passive {
        let handle = app.clone();
        disk.on_save(move |outcome| report_save(&handle, outcome));
    }
    disk
}

/// A notice while writing the settings fails; it ends when a write works.
fn report_save(app: &AppHandle, outcome: &Result<(), String>) {
    let side = AppSide::of(app);
    match settings_disk::save_notice(outcome) {
        Some(notice) => notices::raise_without_overlay(&side, notice),
        None => notices::clear(&side, NoticeSource::SettingsSave),
    }
}

/// Tells the user what opening the settings file found, if they must hear
/// of it (a file set aside, settings from a backup or the factory), and
/// writes a restored file that couldn't be written when it was opened.
/// Called once the app is set up.
pub fn report_opened(app: &AppHandle) {
    let disk = disk(app);
    if let Some(notice) = settings_disk::opened_notice(disk.opened()) {
        notices::raise_without_overlay(&AppSide::of(app), notice);
    }
    let _ = disk.flush();
}

/// DanyWhere: whether opening the settings file found none at all, nor
/// anything of an earlier run beside it: one sign of a new installation
/// (`danywhere_storage::history_clear::at_start`); an empty, unreadable or
/// restored file is no such sign.
pub fn settings_file_new(app: &AppHandle) -> bool {
    disk(app).new_installation()
}

/// Writes what is not on disk yet and keeps a backup of what the run leaves;
/// at the app's end.
pub fn finish(app: &AppHandle) {
    let Some(slot) = app.try_state::<SettingsFileSlot>() else {
        return;
    };
    if let Some(disk) = slot.disk.get() {
        if let Err(error) = disk.finish() {
            log::error!("The settings could not be saved at the end: {error}");
        }
    }
}

/// The generation the last read found settled.
fn settled_at(app: &AppHandle) -> std::sync::MutexGuard<'_, Option<Generation>> {
    app.state::<SettingsFileSlot>()
        .inner()
        .settled_at
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The app's settings file as the core's [`SettingsFile`].
pub struct AppSettingsFile<'a>(pub &'a AppHandle);

impl SettingsFile for AppSettingsFile<'_> {
    fn read(&self) -> Option<serde_json::Value> {
        disk(self.0).read()
    }

    fn write(&self, value: serde_json::Value) {
        disk(self.0).write(value);
    }

    fn was_unreadable(&self) -> bool {
        disk(self.0).was_unreadable()
    }

    fn window_marks(&self) -> Option<&WindowMarks> {
        Some(&self.0.state::<SettingsFileSlot>().inner().marks)
    }

    fn kept_workflows(&self) -> Option<serde_json::Value> {
        workflows_file(self.0).read()
    }

    fn keep_workflows(&self, value: serde_json::Value) {
        workflows_file(self.0).write(&value);
    }

    /// Whether a model of DanyWhere's own is on this computer, for the
    /// post-processing's readiness (the core names no engine; strand W4c).
    fn local_models(&self) -> danywhere_core::post_process_setup::LocalModels {
        crate::app_setup_probe::local_models()
    }

    /// The one of this run, kept beside the file.
    fn effort_memory(&self) -> EffortMemory {
        self.0
            .state::<SettingsFileSlot>()
            .inner()
            .effort_memory
            .clone()
    }

    fn generation(&self) -> Option<Generation> {
        Some((
            disk(self.0).generation(),
            workflows_file(self.0).generation(),
        ))
    }

    fn settled_at(&self) -> Option<Generation> {
        *settled_at(self.0)
    }

    fn note_settled(&self, generation: Generation) {
        *settled_at(self.0) = Some(generation);
    }

    /// The windows read the settings again, the tray and the footer look
    /// again, and the workflows of the keys are worked out before a press
    /// asks for them (`shortcut::profile_sync::work_out_workflows`), all on
    /// a thread of its own (`tray::AfterChange`).
    fn changed(&self) {
        if let Some(after) = self.0.try_state::<Arc<crate::tray::AfterChange>>() {
            after.poke();
        }
    }
}

impl danywhere_core::settings_access::SettingsAccess for crate::app_ports::AppSide {
    fn settings_file(&self) -> Box<dyn SettingsFile + '_> {
        Box::new(AppSettingsFile(&self.0))
    }
}

/// The backup before "Reset All Settings", beside the settings file
/// (`danywhere_storage::reset_backup`).
pub fn reset_backup(app: &AppHandle) -> danywhere_storage::reset_backup::ResetBackupFile {
    danywhere_storage::reset_backup::ResetBackupFile::beside(disk(app).path())
}

/// The app's settings ([`settings::load`] from its [`AppSettingsFile`]).
pub fn get_settings(app: &AppHandle) -> AppSettings {
    settings::load(&AppSettingsFile(app))
}

/// The settings as the window may see them: a mark in place of every
/// stored secret (`danywhere_core::settings::secrets`).
///
/// Without the workflow, which the window knows only through the page
/// "Workflow" (`danywhere_core::workflow::stored::for_window`).
pub fn settings_for_window(app: &AppHandle) -> AppSettings {
    let mut settings = secrets::hidden(get_settings(app), &app.state::<SettingsFileSlot>().marks);
    danywhere_core::workflow::stored::for_window(&mut settings);
    settings
}

/// A profile as the window may see it.
pub fn profile_for_window(app: &AppHandle, mut profile: Profile) -> Profile {
    secrets::hide_in_profile(&mut profile, &app.state::<SettingsFileSlot>().marks);
    danywhere_core::workflow::stored::profile_for_window(&mut profile);
    profile
}

/// A deleted profile as the window keeps it for "Undo": without its keys, but
/// with its workflow and all it held as its own, which come back with it.
pub fn deleted_for_window(app: &AppHandle, mut deleted: DeletedProfile) -> DeletedProfile {
    let marks = &app.state::<SettingsFileSlot>().inner().marks;
    secrets::hide_in_profile(&mut deleted.profile, marks);
    deleted
}

/// What a change took as the window may see it, for "Undo".
pub fn taken_for_window(app: &AppHandle, taken: TakenValues) -> TakenValues {
    taken.hidden(&app.state::<SettingsFileSlot>().marks)
}

/// What the window hands back of [`taken_for_window`], with the stored keys.
pub fn taken_from_window(app: &AppHandle, taken: Vec<TakenValues>) -> Vec<TakenValues> {
    let marks = &app.state::<SettingsFileSlot>().inner().marks;
    let revealed = taken.into_iter().map(|taken| taken.revealed(marks));
    revealed.collect()
}

/// The access key of the DanyWhere server, for the page Server's eye only.
pub fn server_access_key(app: &AppHandle) -> String {
    get_settings(app).server_access_key.expose().to_string()
}

/// Startup entry point. Same load-or-create/salvage/migrate behavior as
/// [`get_settings`]; kept as a named alias for call-site clarity, plus one
/// line about the loaded settings that holds none of the user's texts
/// ([`settings::log_line`]).
pub fn load_or_create_app_settings(app: &AppHandle) -> AppSettings {
    let settings = get_settings(app);
    debug!("{}", settings::log_line(&settings));
    settings
}

/// [`settings::update`] of the app's settings.
pub fn update_settings(
    app: &AppHandle,
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<(AppSettings, AppSettings), String> {
    settings::update(&AppSettingsFile(app), change)
}

/// [`update_settings`] by a change of a workflow that makes its lists anew,
/// takes a change back or brings an earlier state back (`settings::update_made`).
pub fn update_settings_made(
    app: &AppHandle,
    made: danywhere_core::workflow::stored::MadeBy,
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<(AppSettings, AppSettings), String> {
    settings::update_made(&AppSettingsFile(app), made, change)
}

/// The workflows kept beside the settings (`workflows.json`).
pub fn kept_workflows(app: &AppHandle) -> Option<danywhere_core::workflow::stored::Kept> {
    settings::kept_workflows(&AppSettingsFile(app))
}

/// What the settings' defaults take from this system and this build: its
/// locale and preferred languages (read from the OS), whether the recording
/// overlay shows through the compositor's layer shell (`overlay_layer_shell`,
/// which only Linux can find, `overlay::layer_shell_found`) and
/// [`build_facts`]. Handed to the settings once at the start
/// ([`settings::set_system_facts`]).
pub fn system_facts_here(overlay_layer_shell: bool) -> SystemFacts {
    SystemFacts {
        locale: tauri_plugin_os::locale(),
        languages: danywhere_platform::system_languages::system_languages().to_vec(),
        overlay_layer_shell,
        ..build_facts()
    }
}

/// The facts this build knows by itself: its platform, whether it offers
/// Apple Intelligence and DanyWhere's own model (and which model the setup
/// suggests), and its version. The own model is offered wherever an engine
/// runs it (`local_llm::engine::runs_here`): Macs with Apple silicon,
/// Windows and Linux; not Intel Macs, nor an x86_64 processor without
/// x86-64-v3 (AVX2).
pub fn build_facts() -> SystemFacts {
    SystemFacts {
        platform: Some(KeyPlatform::current()),
        apple_intelligence: cfg!(all(target_os = "macos", target_arch = "aarch64")),
        local_model: crate::local_llm::engine::runs_here()
            .then(|| crate::local_llm::catalog::suggested().id.to_string()),
        app_version: Some(env!("CARGO_PKG_VERSION").to_string()),
        ..SystemFacts::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::settings::{
        get_default_settings_for, PasteMethod, PostProcessApiFormat,
        APPLE_INTELLIGENCE_PROVIDER_ID, CHATGPT_API_BASE, LOCAL_MODEL_BASE_URL,
        LOCAL_MODEL_PROVIDER_ID,
    };

    /// The settings keep their own copies of these, so that they know no
    /// engine; they must stay the engine's (also checked when building).
    #[test]
    fn the_settings_name_the_local_model_and_chatgpt_as_their_modules_do() {
        assert_eq!(LOCAL_MODEL_PROVIDER_ID, crate::local_llm::PROVIDER_ID);
        assert_eq!(LOCAL_MODEL_BASE_URL, crate::local_llm::BASE_URL);
        assert!(crate::model_warmup::is_local_base_url(LOCAL_MODEL_BASE_URL));
        assert_eq!(
            CHATGPT_API_BASE,
            crate::post_process_signin::chatgpt::API_BASE
        );
        assert!(same_text("abc", "abc"));
        assert!(!same_text("abc", "abd"));
        assert!(!same_text("abc", "ab"));
    }

    /// Moved from `settings` (it was `the_local_model_is_a_provider_where_
    /// an_engine_runs_it`): the facts of this build offer the local model
    /// where `local_llm` runs it.
    #[test]
    fn the_local_model_is_a_provider_where_this_build_offers_it() {
        let settings = get_default_settings_for(&build_facts());
        let local = settings.post_process_provider(LOCAL_MODEL_PROVIDER_ID);
        if !crate::local_llm::engine::runs_here() {
            assert!(local.is_none());
            return;
        }
        let local = local.expect("the local model's provider");
        assert_eq!(local.base_url, crate::local_llm::BASE_URL);
        assert!(!local.allow_base_url_edit);
        assert!(local.supports_structured_output);
        assert_eq!(local.api_format, PostProcessApiFormat::OpenAi);
        assert_eq!(
            settings.post_process_models[LOCAL_MODEL_PROVIDER_ID],
            crate::local_llm::catalog::suggested().id
        );
        assert!(crate::model_warmup::is_local_base_url(&local.base_url));
    }

    /// The defaults with this build's facts are what they were before the
    /// facts came from here (`cfg` in the settings).
    #[test]
    fn this_build_states_its_platform_apple_intelligence_and_version() {
        let facts = build_facts();
        assert_eq!(facts.platform(), KeyPlatform::current());
        assert_eq!(
            facts.app_version.as_deref(),
            Some(env!("CARGO_PKG_VERSION"))
        );
        let settings = get_default_settings_for(&facts);
        assert_eq!(
            settings
                .post_process_provider(APPLE_INTELLIGENCE_PROVIDER_ID)
                .is_some(),
            cfg!(all(target_os = "macos", target_arch = "aarch64"))
        );
        assert_eq!(
            settings.paste_method,
            if cfg!(target_os = "linux") {
                PasteMethod::ShiftInsert
            } else {
                PasteMethod::CtrlV
            }
        );
    }
}
