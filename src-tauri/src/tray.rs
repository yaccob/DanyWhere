//! System tray icon and menu.
//!
//! The tray is driven by a single *desired state* snapshot ([`TrayDesired`])
//! that callers update through [`refresh_tray_icon`] and
//! [`update_tray_menu`]; the recording state it shows is the transcription
//! coordinator's phase (`DictationPhase::tray`), read at each sync, and the
//! coordinator's executor syncs at each change of it
//! (`coordinator_effects`). Every such call just records intent and schedules a
//! single applier on the main thread, which diffs the desired snapshot against
//! what is currently displayed and touches the native tray only for the parts
//! that actually changed. Requests that arrive while an apply is pending are
//! coalesced into it, so bursts of state changes never queue up native work.
//!
//! Why: native tray updates are the lever we control for the macOS tray
//! disappearance bug (tauri-apps/tauri#12060, Handy #1948). Before this, every
//! recording cycle rebuilt the full menu 3-6 times from several threads, and
//! concurrent rebuilds could interleave and leave a stale menu behind.
//!
//! Exception: [`set_tray_visibility`] and [`recreate_tray_icon`] call the tray
//! directly. Visibility is a separate attribute that never participates in the
//! icon/menu diff, both are rare and user-initiated, and Tauri marshals them
//! onto the main thread so they serialize with the applier anyway. Re-showing
//! a hidden tray relies on tray-icon recreating it from the last applied
//! icon/menu/tooltip, so those must only ever be set through the applier.

use crate::app_surface::SurfaceExt;
use danywhere_core::app_paths::AppPaths;
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::context_collection::ContextCollection;
use danywhere_core::context_keys::tray::{tray_count, TrayCount};
use danywhere_core::context_keys::{ContextKey, ContextKeys};
use danywhere_core::dictation_place::DictationPlace;
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::model_spec::ModelInfo;
use danywhere_core::notices;
use danywhere_core::notices::NoticeCode;
use danywhere_core::server_dictation::ServerNeeded;
use danywhere_core::settings;
use danywhere_core::tray_i18n::get_tray_translations;
use danywhere_storage::history::HistoryManager;
use danywhere_transcription::model::ModelManager;
use danywhere_transcription::transcription::TranscriptionManager;
use log::{debug, error, info, trace, warn};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIcon;
use tauri::{AppHandle, Manager, Theme};
use tauri_plugin_clipboard_manager::ClipboardExt;

// DanyWhere: a value type in the core (`tray_state`), since the core and
// the adapters ask through the `Surface` port whether a dictation runs.
use danywhere_core::tray_state::TrayIconState;

/// Everything the tray *menu* (and tooltip) depends on. When two snapshots
/// compare equal the menu is not rebuilt.
#[derive(Clone, Debug, PartialEq, Eq)]
struct MenuInputs {
    busy: bool,
    /// A background transcription holds the model, so it can't be switched
    /// or unloaded.
    models_locked: bool,
    /// macOS Secure Input is blocking keyboard shortcuts.
    secure_input: bool,
    /// The notice to show as a menu line.
    notice: Option<NoticeCode>,
    model_loaded: bool,
    selected_model: String,
    /// `(id, name)` of downloaded models, sorted by name.
    downloaded_models: Vec<(String, String)>,
    locale: String,
    update_checks_enabled: bool,
    /// The language submenu, when the selected model has languages to pick.
    language: Option<LanguageMenu>,
    /// The word list submenu, when there are additional lists to switch on.
    word_lists: Option<WordListMenu>,
    /// DanyWhere: the profile submenu, when there are profiles to switch to.
    profiles: Option<ProfileMenu>,
    /// DanyWhere: the line that says where a dictation with the selected
    /// model is transcribed (`danywhere_core::dictation_place`), while there
    /// is something to say.
    place: Option<DictationPlace>,
    /// DanyWhere: the collected context's number beside the icon or in the
    /// tooltip, its menu line and whether it can be removed
    /// (`danywhere_core::context_keys::tray`).
    collected: TrayCount,
}

/// The text of the line that says where a dictation is transcribed, in
/// the menu's language; where a locale lacks it, in English rather than as
/// an empty item. A click on it opens the page Server, where the reason and
/// the settings are.
fn place_label(locale: &str, place: &DictationPlace) -> String {
    let own = get_tray_translations(Some(locale.to_string()));
    let english = get_tray_translations(Some("en".to_string()));
    let text = |own: &str, english: &str| {
        if own.is_empty() {
            english.to_string()
        } else {
            own.to_string()
        }
    };
    let with_model =
        |own: &str, english: &str, model: &str| text(own, english).replace("{{model}}", model);
    match place {
        DictationPlace::DanywhereServer => text(
            &own.dictation_on_danywhere_server,
            &english.dictation_on_danywhere_server,
        ),
        // Another server, named as the line named it before.
        DictationPlace::Server { name } => {
            text(&own.server_transcribes, &english.server_transcribes).replace("{{server}}", name)
        }
        DictationPlace::Local { model } => {
            with_model(&own.dictation_local, &english.dictation_local, model)
        }
        DictationPlace::LocalServerDown { model, reason } => {
            with_model(&own.local_server_down, &english.local_server_down, model)
                .replace("{{reason}}", &reason_label(&own, &english, *reason))
        }
        DictationPlace::ServerDoesNotOfferNoFiles { model } => with_model(
            &own.server_does_not_offer_no_files,
            &english.server_does_not_offer_no_files,
            model,
        ),
        DictationPlace::WaitsInHistory { reason } => {
            text(&own.waits_in_history, &english.waits_in_history)
                .replace("{{reason}}", &reason_label(&own, &english, *reason))
        }
        DictationPlace::NoServerNoFiles { model } => {
            with_model(&own.no_server_no_files, &english.no_server_no_files, model)
        }
    }
}

/// Why no dictation goes to the server, in the few words the footer's line
/// says too (`tray.reason…`, `src/lib/serverNeeded.ts`): the reason a
/// dictation's notice names (`server_dictation::ServerNeeded`).
fn reason_label(
    own: &danywhere_core::tray_i18n::TrayStrings,
    english: &danywhere_core::tray_i18n::TrayStrings,
    reason: ServerNeeded,
) -> String {
    let pick = |strings: &danywhere_core::tray_i18n::TrayStrings| -> String {
        match reason {
            ServerNeeded::NoServer => &strings.reason_no_server,
            ServerNeeded::NotSignedIn => &strings.reason_not_signed_in,
            ServerNeeded::NotUnlocked => &strings.reason_not_unlocked,
            ServerNeeded::SignInExpired => &strings.reason_sign_in_expired,
            ServerNeeded::SignInMisconfigured => &strings.reason_sign_in_misconfigured,
            ServerNeeded::KeyRefused => &strings.reason_key_refused,
            ServerNeeded::Unreachable => &strings.reason_unreachable,
            ServerNeeded::Busy => &strings.reason_busy,
            ServerNeeded::NotOffered => &strings.reason_not_offered,
            ServerNeeded::NoModelForLanguages => &strings.reason_no_model_for_languages,
            ServerNeeded::Unknown => &strings.reason_unknown,
        }
        .clone()
    };
    let said = pick(own);
    if said.is_empty() {
        pick(english)
    } else {
        said
    }
}

/// What the profile submenu shows: each profile by its shown name, the
/// active one checked.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ProfileMenu {
    active: String,
    /// `(id, shown name)` of the profiles, in their settings order.
    profiles: Vec<(String, String)>,
    /// The check item "Choose Profile by Application" and its state, while
    /// some profile has applications assigned.
    auto_by_app: Option<bool>,
}

/// What the word list submenu shows: "only the global list" plus each
/// additional list, the active one checked.
#[derive(Clone, Debug, PartialEq, Eq)]
struct WordListMenu {
    /// The checked list's id; `None`: only the global list.
    active: Option<String>,
    /// `(id, name)` of the additional lists, in their settings order.
    lists: Vec<(String, String)>,
}

/// What the language submenu shows: `(code, name)` entries, with codes as
/// language identities, the spelling `selected_language` is saved in.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LanguageMenu {
    /// The checked entry: `auto` or a code.
    active: String,
    /// Auto works for this model and these languages. When it doesn't, or
    /// needs the detector download, it's shown greyed out, as in settings.
    auto_enabled: bool,
    /// The person's spoken languages the model hears, in their order, plus
    /// the active language when it isn't one of them.
    main: Vec<(String, String)>,
    /// The model's other languages, by name, in an "Other Languages" submenu.
    others: Vec<(String, String)>,
}

/// Complete description of what the tray should look like.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TrayDesired {
    icon_path: &'static str,
    menu: MenuInputs,
}

struct TrayInner {
    /// Latest computed snapshot, waiting to be (or just) applied.
    desired: Option<TrayDesired>,
    /// Icon the native tray currently shows. Only updated when `set_icon`
    /// succeeds, so a failed update is retried on the next sync.
    applied_icon: Option<&'static str>,
    /// Inputs the native menu was last successfully built from. The tooltip
    /// is derived from the same inputs and set best-effort alongside the menu;
    /// it is not tracked separately.
    applied_menu: Option<MenuInputs>,
    /// An apply is scheduled on the main thread.
    pending: bool,
    /// Decoded icons by resource path so the main thread never touches disk.
    icons: HashMap<&'static str, Image<'static>>,
    /// Handed out to each sync request in trigger order, so a slow request
    /// can't overwrite the snapshot of one that was triggered after it.
    next_seq: u64,
    /// Sequence number of the request that produced `desired`.
    desired_seq: u64,
}

/// Tauri managed state owning the tray's desired/applied snapshots.
pub struct TrayState(Mutex<TrayInner>);

impl TrayState {
    pub fn new() -> Self {
        Self(Mutex::new(TrayInner {
            desired: None,
            applied_icon: None,
            applied_menu: None,
            pending: false,
            icons: HashMap::new(),
            next_seq: 0,
            desired_seq: 0,
        }))
    }

    fn lock(&self) -> MutexGuard<'_, TrayInner> {
        self.0.lock().unwrap_or_else(|poisoned| {
            warn!("Tray state mutex was poisoned, recovering");
            poisoned.into_inner()
        })
    }
}

impl Default for TrayState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AppTheme {
    Dark,
    Light,
    Colored, // Pink/colored theme for Linux
}

/// Gets the current app theme, with Linux defaulting to Colored theme
pub fn get_current_theme(app: &AppHandle) -> AppTheme {
    if cfg!(target_os = "linux") {
        // On Linux, always use the colored theme
        AppTheme::Colored
    } else {
        // On Windows the tray icon sits on the taskbar, which follows the
        // *system* theme (SystemUsesLightTheme), not the app theme. With the
        // "Custom" personalization mode the two can differ (e.g. dark taskbar
        // + light apps), and the window theme would pick an icon that is
        // invisible against the taskbar.
        #[cfg(target_os = "windows")]
        if let Some(theme) = windows_taskbar_theme() {
            return theme;
        }

        // On other platforms, map system theme to our app theme
        if let Some(main_window) = app.get_webview_window("main") {
            match main_window.theme().unwrap_or(Theme::Dark) {
                Theme::Light => AppTheme::Light,
                Theme::Dark => AppTheme::Dark,
                _ => AppTheme::Dark, // Default fallback
            }
        } else {
            AppTheme::Dark
        }
    }
}

/// Reads the Windows taskbar theme from the registry.
///
/// Returns None if the value is missing (older Windows 10 builds default to a
/// dark taskbar there, but falling back to the window theme is safer than
/// guessing).
#[cfg(target_os = "windows")]
fn windows_taskbar_theme() -> Option<AppTheme> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let personalize = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
        .ok()?;
    let system_uses_light: u32 = personalize.get_value("SystemUsesLightTheme").ok()?;
    Some(if system_uses_light == 1 {
        AppTheme::Light
    } else {
        AppTheme::Dark
    })
}

/// Gets the appropriate icon path for the given theme and state.
///
/// `badge` marks the idle icon while something needs attention (a notice, or
/// macOS Secure Input). Busy states keep their normal icons. The menu line says
/// what's wrong, so the badge doesn't vary by level.
///
/// DanyWhere: `manual` marks the idle icon while choosing the profile by
/// application is off although applications are assigned
/// (`app_profiles::manual_mode`): a padlock at the bottom left, in every
/// theme.
pub fn get_icon_path(
    theme: AppTheme,
    state: TrayIconState,
    badge: bool,
    manual: bool,
) -> &'static str {
    if manual && state == TrayIconState::Idle {
        match (&theme, badge) {
            (AppTheme::Dark, false) => return "resources/tray_idle_manual.png",
            (AppTheme::Dark, true) => return "resources/tray_idle_manual_warning.png",
            (AppTheme::Light, false) => return "resources/tray_idle_manual_dark.png",
            (AppTheme::Light, true) => return "resources/tray_idle_manual_warning_dark.png",
            (AppTheme::Colored, false) => return "resources/danywhere_manual.png",
            (AppTheme::Colored, true) => return "resources/danywhere_manual_warning.png",
        }
    }
    if badge && state == TrayIconState::Idle {
        return match theme {
            AppTheme::Dark => "resources/tray_idle_warning.png",
            AppTheme::Light => "resources/tray_idle_warning_dark.png",
            AppTheme::Colored => "resources/danywhere_warning.png",
        };
    }
    match (theme, state) {
        // Dark theme uses light icons
        (AppTheme::Dark, TrayIconState::Idle) => "resources/tray_idle.png",
        (AppTheme::Dark, TrayIconState::Recording) => "resources/tray_recording.png",
        (AppTheme::Dark, TrayIconState::Transcribing) => "resources/tray_transcribing.png",
        // Light theme uses dark icons
        (AppTheme::Light, TrayIconState::Idle) => "resources/tray_idle_dark.png",
        (AppTheme::Light, TrayIconState::Recording) => "resources/tray_recording_dark.png",
        (AppTheme::Light, TrayIconState::Transcribing) => "resources/tray_transcribing_dark.png",
        // Colored theme uses pink icons (for Linux)
        (AppTheme::Colored, TrayIconState::Idle) => "resources/danywhere.png",
        (AppTheme::Colored, TrayIconState::Recording) => "resources/recording.png",
        (AppTheme::Colored, TrayIconState::Transcribing) => "resources/transcribing.png",
    }
}

/// Re-syncs the tray after something other than the recording state changed
/// (theme, Secure Input warning, notices). The recording state itself is
/// preserved.
pub fn refresh_tray_icon(app: &AppHandle) {
    sync_tray(app);
}

/// Re-syncs the tray after something the menu depends on changed (model
/// list/selection/loaded state, language, settings).
pub fn update_tray_menu(app: &AppHandle) {
    sync_tray(app);
}

/// Rebuild the menu even if nothing it shows changed: clicking a check item
/// toggles it natively, so re-picking the active one would leave it unchecked.
pub fn rebuild_tray_menu(app: &AppHandle) {
    sync_tray_with(app, |inner| inner.applied_menu = None);
}

/// Records the current desired tray state and schedules one apply on the main
/// thread (or lets an already-pending apply pick it up). Never blocks on the
/// main thread.
///
/// The snapshot (settings, model list, loaded state) is computed on the
/// *calling* thread on purpose: the main-thread applier must not take manager
/// locks that a worker may hold across slow work (see #1716).
pub fn sync_tray(app: &AppHandle) {
    sync_tray_with(app, |_| {});
}

fn sync_tray_with(app: &AppHandle, update: impl FnOnce(&mut TrayInner)) {
    let Some(state) = app.try_state::<TrayState>() else {
        return;
    };

    // Record intent and claim a sequence number in one critical section, so
    // sequence order == the order in which state changes were requested.
    // DanyWhere: the coordinator's phase, read in the same critical
    // section: it publishes a change before it syncs, so a later sequence
    // number never carries an older phase.
    let (seq, icon_state) = {
        let mut inner = state.lock();
        update(&mut inner);
        inner.next_seq += 1;
        (inner.next_seq, app.dictation_phase())
    };

    // Tray not built yet (early secure-input monitor callbacks). The intent
    // is kept and picked up by the first sync after the tray exists.
    if app.try_state::<TrayIcon>().is_none() {
        return;
    }

    let (desired, place) = compute_desired(app, icon_state);

    // Decode the icon off the main thread, once per path, outside the lock.
    let needs_icon = !state.lock().icons.contains_key(desired.icon_path);
    let loaded_icon = if needs_icon {
        match load_tray_icon(
            app.state::<AppPaths>()
                .resource(desired.icon_path)
                .map_err(|_| tauri::Error::UnknownPath),
        ) {
            Ok(image) => Some(image),
            Err(err) => {
                error!("Failed to load tray icon '{}': {err}", desired.icon_path);
                None
            }
        }
    } else {
        None
    };

    let schedule = {
        let mut inner = state.lock();
        if let Some(image) = loaded_icon {
            inner.icons.insert(desired.icon_path, image);
        }
        if seq < inner.desired_seq {
            // A request triggered after this one already stored its snapshot
            // (and scheduled an apply). Ours is stale; drop it.
            trace!(
                "tray sync: request {seq} superseded by {}",
                inner.desired_seq
            );
            return;
        }
        inner.desired = Some(desired);
        inner.desired_seq = seq;
        // If an apply is already pending it will read the snapshot we just
        // stored; otherwise schedule one.
        !std::mem::replace(&mut inner.pending, true)
    };
    // DanyWhere: the main window's footer says the same as the tray's line,
    // and hears of each change on the tray's looks, in their order.
    crate::dictation_place::announce(app, seq, &place);
    // DanyWhere: and the overlay's sign of a server, on the same looks.
    crate::dictation_place::look_at_sign(app);

    if schedule {
        post_apply(app);
    } else {
        trace!("tray sync: apply already pending");
    }
}

/// The tray's desired state, and where a dictation is transcribed now
/// (`crate::dictation_place`), which the menu shows only while idle and the
/// main window always.
fn compute_desired(
    app: &AppHandle,
    icon_state: TrayIconState,
) -> (TrayDesired, Option<DictationPlace>) {
    let settings = crate::settings_store::get_settings(app);
    let theme = get_current_theme(app);
    let secure_input = crate::app_ports::secure_input::tray_warning_active(app);
    let notice = notices::tray_headline(&app.state::<notices::NoticeStore>());
    let badge = secure_input || notice.is_some();
    let tm = app.state::<Arc<TranscriptionManager>>();
    let model_loaded = tm.is_model_loaded();
    let models_locked = tm.job_active();

    let mut downloaded_models: Vec<(String, String)> = app
        .state::<Arc<ModelManager>>()
        .get_available_models()
        .into_iter()
        .filter(|m| m.is_downloaded)
        .map(|m| (m.id, m.name))
        .collect();
    downloaded_models.sort_by(|a, b| a.1.cmp(&b.1));
    // The busy menu has no language submenu, so skip the detector lookup (a
    // disk probe) on the dictation path. Going idle rebuilds it fresh.
    let model_manager = app.state::<Arc<ModelManager>>();
    let language = if icon_state.is_busy() {
        None
    } else {
        model_manager
            .get_model_info(&settings.selected_model)
            .and_then(|model| {
                language_menu(&settings, &model, model_manager.language_detector_ready())
            })
    };

    // Like the language submenu, only in the idle menu.
    let word_lists = if icon_state.is_busy() {
        None
    } else {
        word_list_menu(&settings)
    };
    // Switching is refused during a dictation, so only in the idle menu too.
    let profiles = if icon_state.is_busy() {
        None
    } else {
        profile_menu(
            &settings,
            &danywhere_core::profiles::default_profile_name(&settings),
        )
    };
    // DanyWhere: where a dictation with the model in use is transcribed,
    // on the server of the kind the settings choose or here; like the
    // model's rows, only in the idle menu.
    let place = crate::dictation_place::now(app, &settings);
    let place_line = if icon_state.is_busy() {
        None
    } else {
        place.clone()
    };
    // DanyWhere: read at every look, so the number is right from the
    // tray's first look after a start on.
    let collected = tray_count(
        app.try_state::<Arc<ContextCollection>>()
            .map(|collection| collection.tally())
            .unwrap_or_default(),
        KeyPlatform::current(),
        &get_tray_translations(Some(settings.app_language.clone())),
    );
    let desired = TrayDesired {
        icon_path: icon_path_for(theme, icon_state, badge, &settings),
        menu: MenuInputs {
            busy: icon_state.is_busy(),
            models_locked,
            secure_input,
            notice: notice.map(|notice| notice.code),
            model_loaded,
            selected_model: settings.selected_model,
            downloaded_models,
            locale: settings.app_language,
            update_checks_enabled: settings.update_checks_enabled,
            language,
            word_lists,
            profiles,
            place: place_line,
            collected,
        },
    };
    (desired, place)
}

/// The language submenu for `model`, mirroring the settings window's picker:
/// what's checked is what transcription will use. `None` when there's
/// nothing to choose between.
fn language_menu(
    settings: &settings::AppSettings,
    model: &ModelInfo,
    detector_ready: bool,
) -> Option<LanguageMenu> {
    use danywhere_core::catalog::language_identity;
    use danywhere_transcription::language_detection::LanguageStatus;

    if !model.supports_language_selection {
        return None;
    }

    let (active, auto_enabled) = match danywhere_transcription::language_detection::status_for(
        settings,
        Some(model),
        detector_ready,
    ) {
        LanguageStatus::Auto => ("auto".to_string(), true),
        LanguageStatus::Selected { language } => (language_identity(&language), true),
        LanguageStatus::DetectorMissing { fallback: language }
        | LanguageStatus::AutoUnavailable { language, .. } => (language_identity(&language), false),
    };

    let mut codes: Vec<String> = Vec::new();
    for code in model
        .supported_languages
        .iter()
        .map(|c| language_identity(c))
    {
        if !codes.contains(&code) {
            codes.push(code);
        }
    }

    let mut main: Vec<String> = Vec::new();
    let spoken = settings
        .spoken_languages
        .iter()
        .map(|c| language_identity(c));
    for code in spoken.chain((active != "auto").then(|| active.clone())) {
        if codes.contains(&code) && !main.contains(&code) {
            main.push(code);
        }
    }

    // Named and ordered in the app's language, as the settings window does.
    let locale = settings.app_language.as_str();
    let named = |code: &String| {
        (
            code.clone(),
            danywhere_core::languages::language_name_in(code, locale),
        )
    };
    let mut others: Vec<(String, String)> = codes
        .iter()
        .filter(|code| !main.contains(code))
        .map(named)
        .collect();
    danywhere_core::languages::sort_by_name(locale, &mut others);

    if usize::from(auto_enabled) + main.len() + others.len() < 2 {
        return None;
    }
    Some(LanguageMenu {
        active,
        auto_enabled,
        main: main.iter().map(named).collect(),
        others,
    })
}

/// The word list submenu for `settings`; `None` while there are no
/// additional lists to switch on.
fn word_list_menu(settings: &settings::AppSettings) -> Option<WordListMenu> {
    if settings.word_lists.is_empty() {
        return None;
    }
    Some(WordListMenu {
        active: danywhere_core::word_lists::active_list(settings).map(|list| list.id.clone()),
        lists: settings
            .word_lists
            .iter()
            .map(|list| (list.id.clone(), list.name.clone()))
            .collect(),
    })
}

/// The icon for `state` with the marks `settings` call for.
fn icon_path_for(
    theme: AppTheme,
    state: TrayIconState,
    badge: bool,
    settings: &settings::AppSettings,
) -> &'static str {
    get_icon_path(
        theme,
        state,
        badge,
        danywhere_core::app_profiles::manual_mode(settings),
    )
}

/// The profile submenu for `settings`: the defaults first, then the
/// profiles (P2, open question 2); `None` while there are no profiles.
/// `default_name` is the translated name of the defaults.
fn profile_menu(settings: &settings::AppSettings, default_name: &str) -> Option<ProfileMenu> {
    if settings.profiles.is_empty() {
        return None;
    }
    let defaults = (
        danywhere_core::profiles::DEFAULT_PROFILE_ID.to_string(),
        default_name.to_string(),
    );
    Some(ProfileMenu {
        auto_by_app: danywhere_core::app_profiles::has_assignments(settings)
            .then_some(settings.profile_auto_by_app),
        active: settings.active_profile_id.clone(),
        profiles: std::iter::once(defaults)
            .chain(settings.profiles.iter().map(|profile| {
                (
                    profile.id.clone(),
                    danywhere_core::profiles::display_name(profile, default_name),
                )
            }))
            .collect(),
    })
}

/// Menu item ids of the profile submenu, followed by the profile's id.
pub const PROFILE_SELECT_PREFIX: &str = "profile_select:";

/// DanyWhere: the profile submenu's check item "Choose Profile by
/// Application" (`app_profiles`).
pub const PROFILE_AUTO_ID: &str = "profile_auto_by_app";

fn profile_submenu(
    app: &AppHandle,
    strings: &danywhere_core::tray_i18n::TrayStrings,
    menu: &ProfileMenu,
) -> tauri::Result<Submenu<tauri::Wry>> {
    let active_label = menu
        .profiles
        .iter()
        .find(|(id, _)| *id == menu.active)
        .map(|(_, name)| name.clone())
        .unwrap_or_default();
    let submenu = Submenu::with_id(
        app,
        "profile_submenu",
        format!("{} ({})", strings.profile, active_label),
        true,
    )?;
    for (id, name) in &menu.profiles {
        submenu.append(&CheckMenuItem::with_id(
            app,
            format!("{PROFILE_SELECT_PREFIX}{id}"),
            name,
            true,
            *id == menu.active,
            None::<&str>,
        )?)?;
    }
    if let Some(auto_by_app) = menu.auto_by_app {
        submenu.append(&PredefinedMenuItem::separator(app)?)?;
        submenu.append(&CheckMenuItem::with_id(
            app,
            PROFILE_AUTO_ID,
            &strings.profile_auto_by_app,
            true,
            auto_by_app,
            None::<&str>,
        )?)?;
    }
    Ok(submenu)
}

/// Menu item ids of the word list submenu: `word_list_select:` alone means
/// only the global list.
pub const WORD_LIST_SELECT_PREFIX: &str = "word_list_select:";

fn word_list_submenu(
    app: &AppHandle,
    strings: &danywhere_core::tray_i18n::TrayStrings,
    menu: &WordListMenu,
) -> tauri::Result<Submenu<tauri::Wry>> {
    let active_label = menu
        .active
        .as_ref()
        .and_then(|id| menu.lists.iter().find(|(list_id, _)| list_id == id))
        .map(|(_, name)| name.clone())
        .unwrap_or_else(|| strings.only_global_word_list.clone());
    let submenu = Submenu::with_id(
        app,
        "word_list_submenu",
        format!("{} ({})", strings.word_list, active_label),
        true,
    )?;
    submenu.append(&CheckMenuItem::with_id(
        app,
        WORD_LIST_SELECT_PREFIX,
        &strings.only_global_word_list,
        true,
        menu.active.is_none(),
        None::<&str>,
    )?)?;
    submenu.append(&PredefinedMenuItem::separator(app)?)?;
    for (id, name) in &menu.lists {
        submenu.append(&CheckMenuItem::with_id(
            app,
            format!("{WORD_LIST_SELECT_PREFIX}{id}"),
            name,
            true,
            menu.active.as_deref() == Some(id.as_str()),
            None::<&str>,
        )?)?;
    }
    Ok(submenu)
}

/// The language submenu's title's part in brackets: the language in use,
/// or "Auto".
fn active_language_label(
    strings: &danywhere_core::tray_i18n::TrayStrings,
    menu: &LanguageMenu,
    locale: &str,
) -> String {
    if menu.active == "auto" {
        strings.auto_language.clone()
    } else {
        danywhere_core::languages::language_name_in(&menu.active, locale)
    }
}

fn language_submenu(
    app: &AppHandle,
    strings: &danywhere_core::tray_i18n::TrayStrings,
    menu: &LanguageMenu,
    locale: &str,
) -> tauri::Result<Submenu<tauri::Wry>> {
    let active_label = active_language_label(strings, menu, locale);
    let submenu = Submenu::with_id(
        app,
        "language_submenu",
        format!("{} ({})", strings.language, active_label),
        true,
    )?;
    let item = |code: &str, label: &str, enabled: bool| {
        CheckMenuItem::with_id(
            app,
            format!("language_select:{code}"),
            label,
            enabled,
            menu.active == code,
            None::<&str>,
        )
    };

    submenu.append(&item("auto", &strings.auto_language, menu.auto_enabled)?)?;
    if !menu.main.is_empty() {
        submenu.append(&PredefinedMenuItem::separator(app)?)?;
        for (code, name) in &menu.main {
            submenu.append(&item(code, name, true)?)?;
        }
    }
    if !menu.others.is_empty() {
        submenu.append(&PredefinedMenuItem::separator(app)?)?;
        let others = Submenu::with_id(app, "language_others", &strings.other_languages, true)?;
        for (code, name) in &menu.others {
            others.append(&item(code, name, true)?)?;
        }
        submenu.append(&others)?;
    }
    Ok(submenu)
}

fn post_apply(app: &AppHandle) {
    let handle = app.clone();
    if let Err(err) = app.run_on_main_thread(move || apply_on_main(&handle)) {
        // Event loop is gone (shutdown). Clear `pending` so a later call, if
        // any, doesn't wait forever for an apply that will never run.
        error!("Failed to dispatch tray update to the main thread: {err}");
        if let Some(state) = app.try_state::<TrayState>() {
            state.lock().pending = false;
        }
    }
}

/// The single writer to the native tray. Runs on the main thread.
fn apply_on_main(app: &AppHandle) {
    let Some(state) = app.try_state::<TrayState>() else {
        return;
    };
    let Some(tray) = app.try_state::<TrayIcon>() else {
        return;
    };

    let started = Instant::now();
    let (desired, icon, icon_changed, menu_changed) = {
        let mut inner = state.lock();
        inner.pending = false;
        let Some(desired) = inner.desired.clone() else {
            return;
        };
        let icon_changed = inner.applied_icon != Some(desired.icon_path);
        let menu_changed = inner.applied_menu.as_ref() != Some(&desired.menu);
        if !icon_changed && !menu_changed {
            trace!("tray apply: nothing changed");
            return;
        }
        let icon = inner.icons.get(desired.icon_path).cloned();
        (desired, icon, icon_changed, menu_changed)
    };

    // Each part is recorded as applied only if its native call succeeded, so a
    // transient failure is retried on the next sync instead of being
    // remembered as displayed.
    let mut icon_ok = false;
    if icon_changed {
        match icon {
            Some(image) => match tray.set_icon_with_as_template(Some(image), true) {
                Ok(()) => icon_ok = true,
                Err(err) => error!("Failed to update tray icon '{}': {err}", desired.icon_path),
            },
            None => error!("Tray icon '{}' is not loaded", desired.icon_path),
        }
    }

    let mut menu_ok = false;
    if menu_changed {
        match build_menu(app, &desired.menu) {
            Ok((menu, tooltip)) => match tray.set_menu(Some(menu)) {
                Ok(()) => {
                    menu_ok = true;
                    // Best-effort: logged, not retried. The tooltip is cosmetic
                    // and can only fail on Windows, where a failing
                    // Shell_NotifyIcon call means the icon is failing too.
                    // Gating `menu_ok` on it would re-run the full menu
                    // rebuild on every sync for the cheapest mutation.
                    if let Err(err) = tray.set_tooltip(Some(tooltip)) {
                        error!("Failed to set tray tooltip: {err}");
                    }
                    // DanyWhere: the collected context's number beside the
                    // icon, where the system shows text there (macOS, and
                    // Linux's indicator label); Windows has it in the
                    // tooltip. Best-effort, like the tooltip.
                    if let Err(err) = tray.set_title(desired.menu.collected.title.as_deref()) {
                        error!("Failed to set tray title: {err}");
                    }
                }
                Err(err) => error!("Failed to set tray menu: {err}"),
            },
            Err(err) => error!("Failed to build tray menu: {err}"),
        }
    }

    {
        let mut inner = state.lock();
        if icon_ok {
            inner.applied_icon = Some(desired.icon_path);
        }
        if menu_ok {
            inner.applied_menu = Some(desired.menu.clone());
        }
    }

    debug!(
        "tray apply: icon={} menu={} busy={} took={:?}",
        if icon_changed {
            desired.icon_path
        } else {
            "unchanged"
        },
        if menu_changed { "rebuilt" } else { "unchanged" },
        desired.menu.busy,
        started.elapsed()
    );
}

fn load_tray_icon(resolved_icon_path: tauri::Result<PathBuf>) -> tauri::Result<Image<'static>> {
    let resolved_icon_path = resolved_icon_path?;
    Image::from_path(&resolved_icon_path).map(Image::to_owned)
}

pub fn tray_tooltip() -> String {
    version_label()
}

fn version_label() -> String {
    if cfg!(debug_assertions) {
        format!("DanyWhere v{} (Dev)", env!("CARGO_PKG_VERSION"))
    } else {
        format!("DanyWhere v{}", env!("CARGO_PKG_VERSION"))
    }
}

/// Builds the tray menu and tooltip for the given inputs. Pure with respect
/// to app state: everything it depends on is in `inputs`, plus the
/// process-constant `DANYWHERE_DISABLE_UPDATER` env flag behind
/// `update_checks::forced_disabled()`, which cannot change during a run.
fn build_menu(app: &AppHandle, inputs: &MenuInputs) -> tauri::Result<(Menu<tauri::Wry>, String)> {
    let strings = get_tray_translations(Some(inputs.locale.clone()));

    // Secure Input warning entry (macOS): clicking opens the settings window
    // where the full warning banner explains the situation. Locales that
    // haven't translated the key yet get the English string rather than a
    // blank menu item (build.rs emits "" for missing keys).
    let secure_input_warning = if inputs.secure_input {
        let label = if strings.secure_input_warning.is_empty() {
            get_tray_translations(Some("en".to_string())).secure_input_warning
        } else {
            strings.secure_input_warning.clone()
        };
        Some(MenuItem::with_id(
            app,
            "secure_input_warning",
            &label,
            true,
            None::<&str>,
        )?)
    } else {
        None
    };

    // Clicking opens the window, where the footer has the details.
    let notice_line = inputs
        .notice
        .map(|code| {
            let label = code.tray_title(&strings);
            MenuItem::with_id(app, "notice", label, true, None::<&str>)
        })
        .transpose()?;

    // Platform-specific accelerators
    #[cfg(target_os = "macos")]
    let (settings_accelerator, quit_accelerator) = (Some("Cmd+,"), Some("Cmd+Q"));
    #[cfg(not(target_os = "macos"))]
    let (settings_accelerator, quit_accelerator) = (Some("Ctrl+,"), Some("Ctrl+Q"));

    // Create common menu items
    let version_label = version_label();
    let version_i = MenuItem::with_id(app, "version", &version_label, false, None::<&str>)?;
    let settings_i = MenuItem::with_id(
        app,
        "settings",
        &strings.settings,
        true,
        settings_accelerator,
    )?;
    let check_updates_i = MenuItem::with_id(
        app,
        "check_updates",
        &strings.check_updates,
        inputs.update_checks_enabled,
        None::<&str>,
    )?;
    let copy_last_transcript_i = MenuItem::with_id(
        app,
        "copy_last_transcript",
        &strings.copy_last_transcript,
        true,
        None::<&str>,
    )?;
    let quit_i = MenuItem::with_id(app, "quit", &strings.quit, true, quit_accelerator)?;
    let separator = || PredefinedMenuItem::separator(app);
    // DanyWhere: the collected context: its number of pieces and
    // characters, which opens the settings, and its two removals, greyed
    // out while it is empty.
    let collected_line_i = MenuItem::with_id(
        app,
        "collected_context",
        &inputs.collected.line,
        true,
        None::<&str>,
    )?;
    let remove_newest_i = MenuItem::with_id(
        app,
        "remove_newest_collected",
        &strings.remove_newest_piece,
        inputs.collected.can_remove,
        None::<&str>,
    )?;
    let remove_all_i = MenuItem::with_id(
        app,
        "remove_all_collected",
        &strings.remove_all_pieces,
        inputs.collected.can_remove,
        None::<&str>,
    )?;

    let menu = if inputs.busy {
        let cancel_i = MenuItem::with_id(app, "cancel", &strings.cancel, true, None::<&str>)?;
        Menu::with_items(
            app,
            &[
                &version_i,
                &separator()?,
                &cancel_i,
                &separator()?,
                &copy_last_transcript_i,
                &separator()?,
                &collected_line_i,
                &remove_newest_i,
                &remove_all_i,
                &separator()?,
                &settings_i,
                &check_updates_i,
                &separator()?,
                &quit_i,
            ],
        )?
    } else {
        // Build model submenu — label is the active model name
        let submenu_label = inputs
            .downloaded_models
            .iter()
            .find(|(id, _)| *id == inputs.selected_model)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| strings.model.clone());

        let model_submenu =
            Submenu::with_id(app, "model_submenu", &submenu_label, !inputs.models_locked)?;
        for (id, name) in &inputs.downloaded_models {
            let is_active = *id == inputs.selected_model;
            let item_id = format!("model_select:{}", id);
            let item = CheckMenuItem::with_id(app, &item_id, name, true, is_active, None::<&str>)?;
            model_submenu.append(&item)?;
        }

        let unload_model_i = MenuItem::with_id(
            app,
            "unload_model",
            &strings.unload_model,
            inputs.model_loaded && !inputs.models_locked,
            None::<&str>,
        )?;

        let menu = Menu::with_items(
            app,
            &[
                &version_i,
                &separator()?,
                &copy_last_transcript_i,
                &separator()?,
                &collected_line_i,
                &remove_newest_i,
                &remove_all_i,
                &separator()?,
                &model_submenu,
                &unload_model_i,
                &separator()?,
                &settings_i,
                &check_updates_i,
                &separator()?,
                &quit_i,
            ],
        )?;
        // Right below the model submenu: version, separator, copy,
        // separator, the collected context's three lines, separator, model.
        let mut position = 9;
        // DanyWhere: the profile right above the model, since it decides the
        // model, the language and the word lists.
        if let Some(profiles) = &inputs.profiles {
            menu.insert(&profile_submenu(app, &strings, profiles)?, 8)?;
            position += 1;
        }
        if let Some(language) = &inputs.language {
            menu.insert(
                &language_submenu(app, &strings, language, &inputs.locale)?,
                position,
            )?;
            position += 1;
        }
        // Below the model and language: the words the model is given.
        if let Some(word_lists) = &inputs.word_lists {
            menu.insert(&word_list_submenu(app, &strings, word_lists)?, position)?;
            position += 1;
        }
        // DanyWhere: where a dictation is transcribed, as the last but one
        // of this group: after the language (and the word lists), right
        // above "Unload Model", where the user asked for it (sidecar qa
        // 2026-12-08_1220).
        if let Some(place) = &inputs.place {
            let label = place_label(&inputs.locale, place);
            let item = MenuItem::with_id(app, "server", &label, true, None::<&str>)?;
            menu.insert(&item, position)?;
        }
        menu
    };

    // When update checks are forced off (e.g. DANYWHERE_DISABLE_UPDATER, set by
    // the Nix package), the item is dropped from the menu rather than shown
    // disabled — it can never do anything in that case, and a disabled item
    // still shifts every entry below it by one position. A manually-disabled
    // toggle in Debug Settings keeps the old greyed-out behavior via the
    // enabled flag.
    if crate::update_checks::forced_disabled() {
        menu.remove(&check_updates_i)?;
    }

    // Both layouts start with [version, separator, ...]; slot the warnings in
    // right below the version line so they're the first actionable thing seen.
    let mut tooltip = version_label;
    let mut position = 2;
    if let Some(warning_item) = secure_input_warning {
        menu.insert(&warning_item, position)?;
        position += 1;
        tooltip = format!("{} — {}", tooltip, warning_item.text().unwrap_or_default());
    }
    if let Some(notice_item) = notice_line {
        menu.insert(&notice_item, position)?;
        position += 1;
    }
    if position > 2 {
        menu.insert(&separator()?, position)?;
    }
    if let Some(count) = &inputs.collected.tooltip {
        tooltip = format!("{tooltip}\n{count}");
    }

    Ok((menu, tooltip))
}

pub(crate) fn last_transcript_text(entry: &HistoryEntry) -> &str {
    // DanyWhere: the entry's top version, which the user may have edited in
    // History (`history_versions`).
    danywhere_core::history_versions::entry_text(entry)
}

pub fn set_tray_visibility(app: &AppHandle, visible: bool) {
    let tray = app.state::<TrayIcon>();
    if let Err(e) = tray.set_visible(visible) {
        error!("Failed to set tray visibility: {}", e);
    } else {
        info!("Tray visibility set to: {}", visible);
    }
}

/// Recovery for the macOS tray-disappearance bug (#1948, tauri-apps/tauri#12060):
/// the `NSStatusItem` can silently vanish with no error surfaced to the app.
/// Hiding and re-showing the tray recreates it with its current icon, menu and
/// tooltip. Called when the user "relaunches" Handy while it is already running
/// (`RunEvent::Reopen` for Spotlight/Finder/Dock, the single-instance callback
/// for a second process) — the natural "where did my icon go?" moment — so a
/// relaunch brings the icon back without a full quit.
#[cfg(target_os = "macos")]
pub fn recreate_tray_icon(app: &AppHandle) {
    let no_tray = app
        .try_state::<crate::cli::CliArgs>()
        .map(|args| args.no_tray)
        .unwrap_or(false);
    if no_tray || !crate::settings_store::get_settings(app).show_tray_icon {
        return;
    }
    let Some(tray) = app.try_state::<TrayIcon>() else {
        return;
    };
    info!("Recreating tray icon on relaunch");
    if let Err(e) = tray.set_visible(false).and_then(|_| tray.set_visible(true)) {
        error!("Failed to recreate tray icon: {}", e);
    }
}

/// DanyWhere: a removal from the tray's menu, as its shortcut does it, on
/// the thread the shortcuts' presses run on, with the same notice.
pub fn press_collected(app: &AppHandle, key: ContextKey) {
    match app.try_state::<ContextKeys>() {
        Some(keys) => keys.press(key),
        None => warn!("Collected context: the shortcuts aren't started; {key:?} not run"),
    }
}

pub fn copy_last_transcript(app: &AppHandle) {
    let history_manager = app.state::<Arc<HistoryManager>>();
    let entry = match history_manager.get_latest_completed_entry() {
        Ok(Some(entry)) => entry,
        Ok(None) => {
            warn!("No completed transcription history entries available for tray copy.");
            return;
        }
        Err(err) => {
            error!(
                "Failed to fetch last completed transcription entry: {}",
                err
            );
            return;
        }
    };

    let text = last_transcript_text(&entry);
    if text.trim().is_empty() {
        warn!("Last completed transcription is empty; skipping tray copy.");
        return;
    }

    if let Err(err) = app.clipboard().write_text(text) {
        error!("Failed to copy last transcript to clipboard: {}", err);
        return;
    }

    info!("Copied last transcript to clipboard via tray.");
}

#[cfg(test)]
mod tests {
    use super::{
        active_language_label, get_icon_path, icon_path_for, language_menu, last_transcript_text,
        load_tray_icon, place_label, profile_menu, word_list_menu, AppTheme, MenuInputs,
        ProfileMenu, TrayDesired, WordListMenu,
    };
    use danywhere_core::append_text::KeyPlatform;
    use danywhere_core::context_keys::tray::{tray_count, TrayCount};
    use danywhere_core::dictation_place::DictationPlace;
    use danywhere_core::history_entry::HistoryEntry;
    use danywhere_core::model_spec::{ModelInfo, ModelSource};
    use danywhere_core::settings::{get_default_settings, AppSettings};
    use danywhere_core::tray_i18n::get_tray_translations;
    use danywhere_core::tray_state::TrayIconState;

    fn codes(list: &str) -> Vec<String> {
        list.split_whitespace().map(String::from).collect()
    }

    fn model(languages: &str, detects: bool) -> ModelInfo {
        let supported_languages = codes(languages);
        ModelInfo {
            id: "test".to_string(),
            name: "Test".to_string(),
            description: String::new(),
            filename: String::new(),
            source: ModelSource::Local,
            size_mb: 0,
            is_downloaded: true,
            is_downloading: false,
            partial_size: 0,
            accuracy_score: 0.0,
            speed_score: 0.0,
            supports_translation: false,
            is_recommended: false,
            supports_language_selection: supported_languages.len() > 1,
            supported_languages,
            is_custom: false,
            supports_streaming: false,
            supports_language_detection: detects,
            supports_vocabulary: false,
        }
    }

    fn settings(intent: &str, spoken: &str) -> AppSettings {
        let mut settings = get_default_settings();
        settings.selected_language = intent.to_string();
        settings.spoken_languages = codes(spoken);
        settings
    }

    fn entries(list: &[(String, String)]) -> Vec<&str> {
        list.iter().map(|(code, _)| code.as_str()).collect()
    }

    #[test]
    fn language_menu_leads_with_spoken_languages() {
        let menu = language_menu(
            &settings("auto", "fr en"),
            &model("en de fr ja", true),
            true,
        )
        .expect("menu");
        assert_eq!(menu.active, "auto");
        assert!(menu.auto_enabled);
        assert_eq!(entries(&menu.main), ["fr", "en"]);
        // Others by English name: German, Japanese.
        assert_eq!(entries(&menu.others), ["de", "ja"]);
    }

    #[test]
    fn language_menu_shows_the_active_language_outside_spoken_ones() {
        let menu =
            language_menu(&settings("ja", "en"), &model("en de ja", true), true).expect("menu");
        assert_eq!(menu.active, "ja");
        assert_eq!(entries(&menu.main), ["en", "ja"]);
        assert_eq!(entries(&menu.others), ["de"]);
    }

    #[test]
    fn language_menu_collapses_spellings() {
        let menu = language_menu(&settings("auto", "no"), &model("en-US nb no", true), true)
            .expect("menu");
        assert_eq!(entries(&menu.main), ["nb"]);
        assert_eq!(entries(&menu.others), ["en"]);
    }

    #[test]
    fn language_menu_checks_the_fallback_without_the_detector() {
        let menu = language_menu(&settings("auto", "en fr"), &model("en fr de", false), false)
            .expect("menu");
        assert_eq!(menu.active, "en");
        assert!(!menu.auto_enabled);
    }

    fn in_app_language(settings: AppSettings, locale: &str) -> AppSettings {
        AppSettings {
            app_language: locale.to_string(),
            ..settings
        }
    }

    fn names(list: &[(String, String)]) -> Vec<&str> {
        list.iter().map(|(_, name)| name.as_str()).collect()
    }

    #[test]
    fn language_menu_names_languages_in_the_app_language() {
        let menu = language_menu(
            &in_app_language(settings("auto", "fr en"), "de"),
            &model("en de fr ja hu", true),
            true,
        )
        .expect("menu");
        assert_eq!(names(&menu.main), ["Französisch", "Englisch"]);
        // By the German names: Deutsch, Japanisch, Ungarisch.
        assert_eq!(names(&menu.others), ["Deutsch", "Japanisch", "Ungarisch"]);
        assert_eq!(entries(&menu.others), ["de", "ja", "hu"]);
    }

    #[test]
    fn language_menu_in_traditional_chinese() {
        let menu = language_menu(
            &in_app_language(settings("ja", "yue"), "zh-TW"),
            &model("en ja yue", true),
            true,
        )
        .expect("menu");
        assert_eq!(names(&menu.main), ["粵語", "日文"]);
        assert_eq!(names(&menu.others), ["英文"]);
    }

    #[test]
    fn the_language_line_names_the_active_language_in_the_app_language() {
        let menu = language_menu(
            &in_app_language(settings("fr", "fr en"), "de"),
            &model("en fr", true),
            true,
        )
        .expect("menu");
        let strings = get_tray_translations(Some("de".to_string()));
        assert_eq!(active_language_label(&strings, &menu, "de"), "Französisch");
        let auto = language_menu(
            &in_app_language(settings("auto", "fr en"), "de"),
            &model("en fr", true),
            true,
        )
        .expect("menu");
        assert_eq!(
            active_language_label(&strings, &auto, "de"),
            strings.auto_language
        );
    }

    #[test]
    fn language_menu_hidden_without_a_choice() {
        assert_eq!(
            language_menu(&settings("auto", "en"), &model("en", false), true),
            None
        );
    }

    fn build_entry(transcription: &str, post_processed: Option<&str>) -> HistoryEntry {
        HistoryEntry {
            id: 1,
            file_name: "handy-1.wav".to_string(),
            timestamp: 0,
            saved: false,
            title: "Recording".to_string(),
            transcription_text: transcription.to_string(),
            post_processed_text: post_processed.map(|text| text.to_string()),
            post_process_prompt: None,
            post_process_requested: false,
            source_name: None,
            language: None,
            language_source: None,
            transcription_model: None,
            recording_removed: false,
            recording_not_saved: false,
            versions: danywhere_core::history_versions::versions_of_new_entry(
                transcription,
                post_processed,
                None,
                None,
            ),
            window_context: Default::default(),
            spoken_instruction: None,
            spoken_instruction_file: None,
            selection: None,
            dictation: None,
        }
    }

    fn inputs(busy: bool) -> MenuInputs {
        MenuInputs {
            busy,
            models_locked: false,
            secure_input: false,
            notice: None,
            model_loaded: true,
            selected_model: "small".to_string(),
            downloaded_models: vec![("small".to_string(), "Small".to_string())],
            locale: "en".to_string(),
            update_checks_enabled: true,
            language: None,
            word_lists: None,
            profiles: None,
            place: None,
            collected: TrayCount::default(),
        }
    }

    // DanyWhere: the line that says where a dictation is transcribed, right
    // above "Unload Model" (sidecar qa 2026-12-08_1220); what it says is the
    // core's (`danywhere_core::dictation_place`).
    use danywhere_core::server_dictation::ServerNeeded;
    const MODEL: &str = "Parakeet Ultra";

    /// Every place, each with its names filled in.
    fn every_place() -> Vec<DictationPlace> {
        let model = || MODEL.to_string();
        vec![
            DictationPlace::DanywhereServer,
            DictationPlace::Server {
                name: "Studio".to_string(),
            },
            DictationPlace::Local { model: model() },
            DictationPlace::LocalServerDown {
                model: model(),
                reason: ServerNeeded::Unreachable,
            },
            DictationPlace::ServerDoesNotOfferNoFiles { model: model() },
            DictationPlace::WaitsInHistory {
                reason: ServerNeeded::Unreachable,
            },
            DictationPlace::WaitsInHistory {
                reason: ServerNeeded::NotSignedIn,
            },
            DictationPlace::WaitsInHistory {
                reason: ServerNeeded::NotUnlocked,
            },
            DictationPlace::WaitsInHistory {
                reason: ServerNeeded::Busy,
            },
            DictationPlace::WaitsInHistory {
                reason: ServerNeeded::NoModelForLanguages,
            },
            DictationPlace::NoServerNoFiles { model: model() },
        ]
    }

    #[test]
    fn the_dictation_place_line_reads_in_english_with_its_names_filled_in() {
        let said: Vec<String> = every_place()
            .iter()
            .map(|place| place_label("en", place))
            .collect();
        assert_eq!(
            said,
            [
                "Dictation via DanyWhere's server",
                "Server Studio transcribes",
                "Local dictation (model Parakeet Ultra)",
                "⚠ Server can't be reached: local dictation (model Parakeet Ultra)",
                "⚠ Server doesn't offer Parakeet Ultra: dictations wait in History",
                "⚠ Server can't be reached: dictations wait in History",
                "⚠ Signed out of the server: dictations wait in History",
                "⚠ Not let in by the server: dictations wait in History",
                "⚠ Server busy: dictations wait in History",
                "⚠ No model for your languages: dictations wait in History",
                "⚠ Parakeet Ultra isn't on this computer: dictations wait in History",
            ]
        );
    }

    #[test]
    fn the_dictation_place_line_reads_in_german_with_its_names_filled_in() {
        let said: Vec<String> = every_place()
            .iter()
            .map(|place| place_label("de", place))
            .collect();
        assert_eq!(
            said,
            [
                "Diktat über den Server von DanyWhere",
                "Server Studio transkribiert",
                "Diktat lokal (Modell Parakeet Ultra)",
                "⚠ Server nicht erreichbar: Diktat lokal (Modell Parakeet Ultra)",
                "⚠ Server bietet Parakeet Ultra nicht an: Diktate warten im Verlauf",
                "⚠ Server nicht erreichbar: Diktate warten im Verlauf",
                "⚠ Vom Server abgemeldet: Diktate warten im Verlauf",
                "⚠ Am Server nicht freigeschaltet: Diktate warten im Verlauf",
                "⚠ Server ausgelastet: Diktate warten im Verlauf",
                "⚠ Kein Modell für deine Sprachen: Diktate warten im Verlauf",
                "⚠ Parakeet Ultra ist nicht auf diesem Computer: Diktate warten im Verlauf",
            ]
        );
    }

    #[test]
    fn the_dictation_place_line_is_never_empty_and_keeps_no_placeholder_in_any_language() {
        // A language the menu has no texts in reads in English.
        let mut locales: Vec<&str> = vec!["xx"];
        locales.extend(danywhere_core::tray_i18n::TRANSLATIONS.keys().copied());
        assert!(locales.len() > 20, "every locale of the app: {locales:?}");
        for locale in locales {
            for place in every_place() {
                let label = place_label(locale, &place);
                assert!(!label.is_empty(), "{locale}, {place:?}");
                assert!(!label.contains("{{"), "{locale}: {label}");
                // Every line names what it is about.
                match &place {
                    DictationPlace::Server { name } => {
                        assert!(label.contains(name.as_str()), "{locale}: {label}")
                    }
                    DictationPlace::Local { model }
                    | DictationPlace::LocalServerDown { model, .. }
                    | DictationPlace::ServerDoesNotOfferNoFiles { model }
                    | DictationPlace::NoServerNoFiles { model } => {
                        assert!(label.contains(model.as_str()), "{locale}: {label}")
                    }
                    DictationPlace::DanywhereServer => {
                        assert!(label.contains("DanyWhere"), "{locale}: {label}")
                    }
                    DictationPlace::WaitsInHistory { .. } => {}
                }
                // A warning reads as one, and only a warning does.
                assert_eq!(label.starts_with('⚠'), place.warns(), "{locale}: {label}");
            }
        }
    }

    #[test]
    fn the_menu_is_built_again_when_the_dictation_place_changes() {
        let mut on_server = inputs(false);
        on_server.place = Some(DictationPlace::DanywhereServer);
        assert_ne!(on_server, inputs(false));
        let mut local = inputs(false);
        local.place = Some(DictationPlace::Local {
            model: MODEL.to_string(),
        });
        assert_ne!(on_server, local);
    }

    // DanyWhere: the collected context's number and line are part of the
    // menu's inputs, so the menu, its title and its tooltip follow each
    // change; the texts read in every language, with their numbers in.
    #[test]
    fn the_menu_is_built_again_when_the_collected_context_changes() {
        use danywhere_core::context_collection::Tally;
        let count = |pieces, chars| {
            let mut inputs = inputs(false);
            inputs.collected = tray_count(
                Tally { pieces, chars },
                KeyPlatform::Macos,
                &get_tray_translations(Some("en".to_string())),
            );
            inputs
        };
        assert_ne!(count(0, 0), count(1, 7));
        assert_ne!(count(1, 7), count(1, 8));
        assert_ne!(count(12, 400), count(100, 400));
        assert_eq!(count(12, 400).collected.title.as_deref(), Some("12"));
        assert_eq!(count(0, 0).collected.title, None);
        let mut locales: Vec<&str> = vec!["xx"];
        locales.extend(danywhere_core::tray_i18n::TRANSLATIONS.keys().copied());
        for locale in locales {
            let strings = get_tray_translations(Some(locale.to_string()));
            for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
                for (pieces, chars) in [(0, 0), (1, 7), (12, 1234), (100, 250_000)] {
                    let shown = tray_count(Tally { pieces, chars }, platform, &strings);
                    let texts = [Some(shown.line.clone()), shown.tooltip.clone()];
                    for text in texts.iter().flatten() {
                        assert!(!text.is_empty() && !text.contains("{{"), "{locale}: {text}");
                    }
                    if pieces > 0 {
                        assert!(
                            shown.line.contains(&pieces.to_string()),
                            "{locale}: {}",
                            shown.line
                        );
                        assert!(
                            shown.line.contains(&chars.to_string()),
                            "{locale}: {}",
                            shown.line
                        );
                    }
                }
            }
            for label in [&strings.remove_newest_piece, &strings.remove_all_pieces] {
                assert!(!label.is_empty(), "{locale}");
            }
        }
    }

    fn with_word_lists(active: Option<&str>) -> AppSettings {
        let mut settings = get_default_settings();
        settings.word_lists = ["work", "code"]
            .iter()
            .map(|id| danywhere_core::word_lists::WordList {
                id: id.to_string(),
                name: id.to_uppercase(),
                words: vec![],
            })
            .collect();
        settings.active_word_list_id = active.map(str::to_string);
        settings
    }

    #[test]
    fn word_list_menu_hidden_without_additional_lists() {
        assert_eq!(word_list_menu(&get_default_settings()), None);
    }

    #[test]
    fn word_list_menu_lists_them_in_order_with_the_active_one() {
        let lists = vec![
            ("work".to_string(), "WORK".to_string()),
            ("code".to_string(), "CODE".to_string()),
        ];
        assert_eq!(
            word_list_menu(&with_word_lists(Some("code"))),
            Some(WordListMenu {
                active: Some("code".to_string()),
                lists: lists.clone(),
            })
        );
        assert_eq!(
            word_list_menu(&with_word_lists(None)),
            Some(WordListMenu {
                active: None,
                lists: lists.clone(),
            })
        );
        // A list that no longer exists isn't shown as active.
        assert_eq!(
            word_list_menu(&with_word_lists(Some("gone"))),
            Some(WordListMenu {
                active: None,
                lists,
            })
        );
    }

    // DanyWhere: the profile submenu.
    #[test]
    fn profile_menu_hidden_with_only_the_defaults() {
        let mut settings = get_default_settings();
        danywhere_core::profiles::ensure_profiles(&mut settings);
        assert!(settings.profiles.is_empty());
        assert_eq!(profile_menu(&settings, "Grundeinstellungen"), None);
    }

    #[test]
    fn profile_menu_lists_the_defaults_first_then_the_profiles_with_the_one_in_use() {
        let mut settings = get_default_settings();
        danywhere_core::profiles::ensure_profiles(&mut settings);
        let work = danywhere_core::profiles::profile_for_test(&settings, "work", "Work", |_| {});
        settings.profiles.push(work);
        let expected = vec![
            ("default".to_string(), "Grundeinstellungen".to_string()),
            ("work".to_string(), "Work".to_string()),
        ];
        assert_eq!(
            profile_menu(&settings, "Grundeinstellungen"),
            Some(ProfileMenu {
                active: "default".to_string(),
                profiles: expected,
                auto_by_app: None,
            })
        );
    }

    /// The defaults and "mail", assigned to Mail.
    fn with_mail_profile() -> AppSettings {
        let mut settings = get_default_settings();
        danywhere_core::profiles::ensure_profiles(&mut settings);
        let mut mail =
            danywhere_core::profiles::profile_for_test(&settings, "mail", "Mail", |_| {});
        mail.apps = vec!["com.apple.mail".to_string()];
        settings.profiles.push(mail);
        settings
    }

    // DanyWhere: the check item "Choose Profile by Application".
    #[test]
    fn profile_menu_has_the_auto_check_item_while_apps_are_assigned() {
        let mut settings = with_mail_profile();
        let menu = profile_menu(&settings, "Standard").unwrap();
        assert_eq!(menu.auto_by_app, Some(true));
        danywhere_core::app_profiles::toggle_auto(&mut settings);
        let menu = profile_menu(&settings, "Standard").unwrap();
        assert_eq!(menu.auto_by_app, Some(false));
        danywhere_core::app_profiles::set_apps(&mut settings, "mail", Vec::new()).unwrap();
        let menu = profile_menu(&settings, "Standard").unwrap();
        assert_eq!(menu.auto_by_app, None);
    }

    // DanyWhere: the idle icon is marked while choosing by application is
    // off although applications are assigned.
    #[test]
    fn the_manual_mark_shows_at_idle_only_and_exists() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for theme in [AppTheme::Dark, AppTheme::Light, AppTheme::Colored] {
            let plain = get_icon_path(theme.clone(), TrayIconState::Idle, false, false);
            let manual = get_icon_path(theme.clone(), TrayIconState::Idle, false, true);
            let badged = get_icon_path(theme.clone(), TrayIconState::Idle, true, false);
            let both = get_icon_path(theme.clone(), TrayIconState::Idle, true, true);
            assert_ne!(manual, plain);
            assert_ne!(both, badged);
            assert_ne!(both, manual);
            for path in [manual, both] {
                assert!(root.join(path).is_file(), "{path} is missing");
            }
            for state in [TrayIconState::Recording, TrayIconState::Transcribing] {
                assert_eq!(
                    get_icon_path(theme.clone(), state, false, true),
                    get_icon_path(theme.clone(), state, false, false)
                );
            }
        }
        assert_eq!(
            get_icon_path(AppTheme::Dark, TrayIconState::Idle, false, true),
            "resources/tray_idle_manual.png"
        );
        assert_eq!(
            get_icon_path(AppTheme::Light, TrayIconState::Idle, true, true),
            "resources/tray_idle_manual_warning_dark.png"
        );
        // The colored theme (Linux) has its own, petrol ones.
        assert_eq!(
            get_icon_path(AppTheme::Colored, TrayIconState::Idle, false, true),
            "resources/danywhere_manual.png"
        );
        assert_eq!(
            get_icon_path(AppTheme::Colored, TrayIconState::Idle, true, true),
            "resources/danywhere_manual_warning.png"
        );
    }

    /// The colored theme's idle icons carry DanyWhere's name, not Handy's.
    #[test]
    fn the_colored_idle_icons_are_named_after_danywhere() {
        assert_eq!(
            get_icon_path(AppTheme::Colored, TrayIconState::Idle, false, false),
            "resources/danywhere.png"
        );
        assert_eq!(
            get_icon_path(AppTheme::Colored, TrayIconState::Idle, true, false),
            "resources/danywhere_warning.png"
        );
    }

    #[test]
    fn toggling_and_assigning_change_the_idle_icon() {
        let mut settings = with_mail_profile();
        let idle = |s: &AppSettings| icon_path_for(AppTheme::Dark, TrayIconState::Idle, false, s);
        assert_eq!(idle(&settings), "resources/tray_idle.png");
        danywhere_core::app_profiles::toggle_auto(&mut settings);
        assert_eq!(idle(&settings), "resources/tray_idle_manual.png");
        danywhere_core::app_profiles::set_apps(&mut settings, "mail", Vec::new()).unwrap();
        assert_eq!(idle(&settings), "resources/tray_idle.png");
        danywhere_core::app_profiles::set_apps(
            &mut settings,
            "mail",
            vec!["com.apple.mail".into()],
        )
        .unwrap();
        assert_eq!(idle(&settings), "resources/tray_idle_manual.png");
        danywhere_core::app_profiles::toggle_auto(&mut settings);
        assert_eq!(idle(&settings), "resources/tray_idle.png");
    }

    #[test]
    fn uses_post_processed_text_when_available() {
        let entry = build_entry("raw", Some("processed"));
        assert_eq!(last_transcript_text(&entry), "processed");
    }

    #[test]
    fn falls_back_to_raw_transcription() {
        let entry = build_entry("raw", None);
        assert_eq!(last_transcript_text(&entry), "raw");
    }

    // DanyWhere: the top version, which the user may have edited in History,
    // is what gets pasted again.
    #[test]
    fn uses_the_top_version() {
        use danywhere_core::history_versions::{test_version, VersionAuthor};
        let mut entry = build_entry("raw", Some("processed"));
        entry
            .versions
            .push(test_version("processed, corrected", VersionAuthor::User));
        assert_eq!(last_transcript_text(&entry), "processed, corrected");
    }

    #[test]
    fn uses_the_users_version_of_the_transcription() {
        use danywhere_core::history_versions::{test_version, VersionAuthor};
        let mut entry = build_entry("raw", None);
        entry
            .versions
            .push(test_version("raw, corrected", VersionAuthor::User));
        assert_eq!(last_transcript_text(&entry), "raw, corrected");
    }

    #[test]
    fn tray_icon_resolution_failure_is_returned_instead_of_panicking() {
        assert!(load_tray_icon(Err(tauri::Error::UnknownPath)).is_err());
    }

    #[test]
    fn tray_icon_returns_err_when_file_does_not_exist() {
        let dir = tempfile::tempdir().expect("failed to create tempdir");
        let missing = dir.path().join("does_not_exist.png");
        assert!(load_tray_icon(Ok(missing)).is_err());
    }

    #[test]
    fn recording_and_transcribing_share_a_menu() {
        // The icon differs but the menu inputs are identical, so a
        // Recording -> Transcribing transition must not rebuild the menu.
        let recording = TrayDesired {
            icon_path: "resources/tray_recording.png",
            menu: inputs(TrayIconState::Recording.is_busy()),
        };
        let transcribing = TrayDesired {
            icon_path: "resources/tray_transcribing.png",
            menu: inputs(TrayIconState::Transcribing.is_busy()),
        };
        assert_ne!(recording.icon_path, transcribing.icon_path);
        assert_eq!(recording.menu, transcribing.menu);
    }

    #[test]
    fn the_badge_shows_at_idle_only_and_exists() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for theme in [AppTheme::Dark, AppTheme::Light, AppTheme::Colored] {
            let badged = get_icon_path(theme.clone(), TrayIconState::Idle, true, false);
            assert_ne!(
                badged,
                get_icon_path(theme.clone(), TrayIconState::Idle, false, false)
            );
            assert!(root.join(badged).is_file(), "{badged} is missing");
            assert_eq!(
                get_icon_path(theme.clone(), TrayIconState::Recording, true, false),
                get_icon_path(theme, TrayIconState::Recording, false, false)
            );
        }
    }

    #[test]
    fn idle_and_busy_menus_differ() {
        assert_ne!(inputs(false), inputs(true));
    }
}

/// DanyWhere: the tray must not show Handy's artwork. Handy's name, logo and
/// icons are not covered by its open-source license.
#[cfg(test)]
mod artwork_tests {
    use super::{get_icon_path, AppTheme};
    use danywhere_core::tray_state::TrayIconState;
    use sha2::{Digest, Sha256};
    use std::path::Path;

    /// SHA-256 of Handy's tray PNGs (cjpais/Handy, src-tauri/resources/*.png,
    /// as of 2026-11-04).
    const HANDY_TRAY_ARTWORK: &[&str] = &[
        "e160aca4bde798d741a304e325bb9cb50a6ad1a56dde4fc18c6482a4afbce4b8", // handy.png
        "44cc11e4ab3550ad05022f1b96efe1b6a0b3da6f708daaa6778e0c2e1ad86895", // handy_warning.png
        "aa723ebda2520622911abb0468754e264ab64ee4b967c8413e68fd165d9b64dd", // recording.png
        "29822fa1a77e79af9a01790e2baf317a8e47c6be581bec6067bbbd62d7ff3976", // transcribing.png
        "b554fd1013bd2f8312eab255c47278ed76ce2808aabecbd8648f961d45afbe9d", // tray_idle.png
        "c0e672564f498316ad5b7a9f78bd703aec8722eca25f3e2fe19d23beaf114cd6", // tray_idle_dark.png
        "4fad013a4a2ce5e7a88d8df2271c221c6524b5e2cb316b7b3d4abc4efa7ce687", // tray_idle_warning.png
        "8030ee0dea7666a2fd32a7045a7dee3e062a3d2b39438898d8fe1e8777806ea4", // tray_idle_warning_dark.png
        "51596aa529120696e46309f9b135ac4f199158849810373e9c88f85daf59e395", // tray_recording.png
        "ce2cb47c930b73d59a0d30f26aa1c6d369a106f64a4afe5571d60a29ae63ec56", // tray_recording_dark.png
        "7b03376131c570d2a67eeac29410c983c6b5483ec188f8d520ff09d28202d0e9", // tray_transcribing.png
        "af81a67d3df7226b48247271fd309394e46a5fcf17aaa6d2d9da11b917d8bf64", // tray_transcribing_dark.png
    ];

    #[test]
    fn tray_shows_none_of_handys_artwork() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut still_handys = Vec::new();
        for theme in [AppTheme::Dark, AppTheme::Light, AppTheme::Colored] {
            for state in [
                TrayIconState::Idle,
                TrayIconState::Recording,
                TrayIconState::Transcribing,
            ] {
                for warning in [false, true] {
                    // DanyWhere: the icons marked for choosing the profile by
                    // hand too.
                    for manual in [false, true] {
                        let path = get_icon_path(theme.clone(), state, warning, manual);
                        let bytes = std::fs::read(manifest_dir.join(path))
                            .unwrap_or_else(|e| panic!("{path}: {e}"));
                        let hash = format!("{:x}", Sha256::digest(&bytes));
                        if HANDY_TRAY_ARTWORK.contains(&hash.as_str()) {
                            still_handys.push(path);
                        }
                    }
                }
            }
        }
        still_handys.sort();
        still_handys.dedup();
        assert!(
            still_handys.is_empty(),
            "tray icons still show Handy's artwork: {still_handys:?}"
        );
    }
}
