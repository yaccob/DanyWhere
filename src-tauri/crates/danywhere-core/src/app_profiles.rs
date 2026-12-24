//! DanyWhere: profiles per application. A profile can be assigned
//! applications; while "choose the profile by application" is on, a dictation
//! into one of them uses that profile's values, without switching what is in
//! use. What is chosen in the sidebar and the tray (a profile, or the
//! defaults, which take no applications) applies to every other application.
//!
//! The profile of such a dictation is chosen when its recording starts
//! ([`choose_at_start`]), so its model loads and the pills name it, and
//! again when it ends ([`choose_at_end`]), by the application in front then,
//! which is where its text goes (user, 2026-11-16). Where the text is
//! inserted later, `profile_redo` looks once more. Whatever runs for the
//! dictation gets the settings with its profile's values passed: the start
//! hands them on, its end takes them into its snapshot
//! (`dictation_snapshot`). Only the app's edges of a dictation keep its
//! profile meanwhile, in [`CurrentDictation`] (step 1b of the backend
//! rework; until then a `static` and a thread-local held it).

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::machinery::Machinery;
use crate::profiles::{Profile, ProfileValues};
use crate::settings::AppSettings;
use crate::settings_access::{self, SettingsAccess};
use crate::surface::Surface;

mod at_end;
mod held_key;
pub use at_end::{settle_at_end, Settled};
pub use held_key::HeldKey;

/// The shortcut that turns choosing the profile by application on and off.
pub const TOGGLE_BINDING: &str = "toggle_profile_auto";

/// How long the overlay shows the switch's new state and profile.
const TOGGLE_NOTICE: std::time::Duration = std::time::Duration::from_millis(2000);

/// An application that can be assigned to a profile.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ApplicationInfo {
    /// Bundle id on macOS, executable name on Windows.
    pub id: String,
    pub name: String,
    pub running: bool,
}

/// The id of the profile a dictation into `frontmost_app` uses: the profile
/// the application is assigned to while `auto_by_app` is on, otherwise the
/// active one. An empty id stands for an application the system doesn't
/// name ([`FrontmostApp`]) and is assigned to none.
pub fn profile_for_dictation<'a>(
    profiles: &'a [Profile],
    active_id: &'a str,
    auto_by_app: bool,
    frontmost_app: Option<&str>,
) -> &'a str {
    if auto_by_app {
        if let Some(app) = frontmost_app.filter(|app| !app.is_empty()) {
            if let Some(profile) = profiles
                .iter()
                .find(|profile| profile.apps.iter().any(|assigned| assigned == app))
            {
                return &profile.id;
            }
        }
    }
    active_id
}

/// Whether any profile has applications assigned.
pub fn has_assignments(settings: &AppSettings) -> bool {
    settings
        .profiles
        .iter()
        .any(|profile| !profile.apps.is_empty())
}

/// Whether choosing by application is switched off while it would do
/// something: the tray marks its idle icon then.
pub fn manual_mode(settings: &AppSettings) -> bool {
    !settings.profile_auto_by_app && has_assignments(settings)
}

/// Whether some dictation can post-process: the active profile may (its
/// mode isn't "never", `settings::PostProcessMode`), or, while choosing by
/// application is on, a profile with applications may.
pub fn post_processing_reachable(settings: &AppSettings) -> bool {
    // The flat fields hold the active profile's latest values.
    settings.post_process_mode.allows()
        || (settings.profile_auto_by_app
            && settings.profiles.iter().any(|profile| {
                profile.id != settings.active_profile_id
                    && !profile.apps.is_empty()
                    && profile.values.post_process_mode.allows()
            }))
}

/// What the overlay shows about choosing the profile by application, as a
/// glyph before the profile's name: nothing while no application is assigned
/// (the switch does nothing then), a window while it is on, the tray's padlock
/// while it is off.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum ProfileMode {
    None,
    Auto,
    Lock,
}

/// A profile as the overlay shows it: its name and the state of the switch.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct OverlayProfile {
    pub name: String,
    pub mode: ProfileMode,
}

/// The state of the switch as the overlay shows it; the padlock under the
/// same condition as the tray's ([`manual_mode`]).
pub fn profile_mode(settings: &AppSettings) -> ProfileMode {
    if !has_assignments(settings) {
        ProfileMode::None
    } else if settings.profile_auto_by_app {
        ProfileMode::Auto
    } else {
        ProfileMode::Lock
    }
}

/// Whether a dictation's pills name the defaults while they apply. Open
/// question 2 of the build plan, recommendation a: they don't, the pill
/// stays short and names a profile only when one applies; the tray lists
/// the defaults first and a switch to them names them. One line to change.
pub const PILLS_NAME_THE_DEFAULTS: bool = false;

/// Profile `id` (or the defaults) as the overlay shows it; `default_name`
/// is the translated name of the defaults.
pub fn overlay_profile(
    settings: &AppSettings,
    id: &str,
    default_name: &str,
) -> Option<OverlayProfile> {
    Some(OverlayProfile {
        name: crate::profiles::name_of(settings, id, default_name)?,
        mode: profile_mode(settings),
    })
}

/// The profile a dictation's pills name: `id`, the one the dictation runs
/// with, whether an assignment chose it or not. `None` without profiles,
/// where the pills stay as they were, and while the defaults apply
/// ([`PILLS_NAME_THE_DEFAULTS`]).
pub fn dictation_overlay_profile(
    settings: &AppSettings,
    id: &str,
    default_name: &str,
) -> Option<OverlayProfile> {
    if settings.profiles.is_empty()
        || (id == crate::profiles::DEFAULT_PROFILE_ID && !PILLS_NAME_THE_DEFAULTS)
    {
        return None;
    }
    overlay_profile(settings, id, default_name)
}

/// What the overlay says after the switch was turned over (`settings` hold
/// its new state): the profile a dictation into `frontmost_app` gets now,
/// its own while the switch is on, otherwise the active one.
pub fn toggle_notice_profile(
    settings: &AppSettings,
    frontmost_app: Option<&str>,
    default_name: &str,
) -> Option<OverlayProfile> {
    let id = profile_for_dictation(
        &settings.profiles,
        &settings.active_profile_id,
        settings.profile_auto_by_app,
        frontmost_app,
    );
    overlay_profile(settings, id, default_name)
}

/// Assigns `apps` to profile `id`, each at most once and to no other profile.
pub fn set_apps(settings: &mut AppSettings, id: &str, apps: Vec<String>) -> Result<(), String> {
    let index = settings
        .profiles
        .iter()
        .position(|profile| profile.id == id)
        .ok_or_else(|| format!("Profile '{id}' not found"))?;
    let mut clean: Vec<String> = Vec::new();
    for app in apps {
        let app = app.trim();
        if !app.is_empty() && !clean.iter().any(|kept| kept == app) {
            clean.push(app.to_string());
        }
    }
    for (other, profile) in settings.profiles.iter_mut().enumerate() {
        if other != index {
            profile.apps.retain(|app| !clean.contains(app));
        }
    }
    settings.profiles[index].apps = clean;
    Ok(())
}

/// Turns choosing by application on or off; returns the new state.
pub fn toggle_auto(settings: &mut AppSettings) -> bool {
    settings.profile_auto_by_app = !settings.profile_auto_by_app;
    settings.profile_auto_by_app
}

/// The profile a dictation into `frontmost_app` uses when it is not the
/// active one; `None`: the active profile's values (the flat fields) apply.
pub fn dictation_profile<'a>(
    settings: &'a AppSettings,
    frontmost_app: Option<&str>,
) -> Option<&'a Profile> {
    let id = profile_for_dictation(
        &settings.profiles,
        &settings.active_profile_id,
        settings.profile_auto_by_app,
        frontmost_app,
    );
    if id == settings.active_profile_id {
        return None;
    }
    settings.profiles.iter().find(|profile| profile.id == id)
}

/// The profile that applies now, with its values: the one a dictation into
/// `frontmost_app` (as [`frontmost_if_choosing`] looks it up) would start
/// with. The shortcuts follow it (`shortcut::profile_sync`). Kept in one
/// small function so anything else that follows "the profile now" (the
/// overlay during a recording) can share it.
pub fn profile_now(settings: &AppSettings, frontmost_app: Option<&str>) -> (String, ProfileValues) {
    match dictation_profile(settings, frontmost_app) {
        Some(profile) => (profile.id.clone(), profile.values.clone()),
        None => (
            settings.active_profile_id.clone(),
            ProfileValues::from_settings(settings),
        ),
    }
}

/// `settings` with the values of the profile that applies now
/// ([`profile_now`]) in its profile fields. Never store these.
pub fn settings_now(settings: &AppSettings, frontmost_app: Option<&str>) -> AppSettings {
    with_values(
        settings,
        dictation_profile(settings, frontmost_app).map(|profile| &profile.values),
    )
}

/// The application whose profile the line about a dictation as it would
/// start now follows (the tray's and the footer's, `words_go`): the last
/// application in front other than DanyWhere. Opening DanyWhere's own
/// window, or nothing in front, leaves it as it was, so that looking at the
/// line doesn't change what it says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LastFront {
    /// DanyWhere's own id among the applications (`own_app::OwnApp::id`).
    own_id: String,
    last: Option<String>,
}

impl LastFront {
    pub fn new(own_id: impl Into<String>) -> Self {
        Self {
            own_id: own_id.into(),
            last: None,
        }
    }

    /// The application `front` came to the front (`None`: none); returns whether the profile a dictation would
    /// start with changed, so the line is to be asked again only then.
    pub fn seen(&mut self, settings: &AppSettings, front: Option<String>) -> bool {
        let Some(front) = front.filter(|front| *front != self.own_id) else {
            return false;
        };
        let before = self.profile_id(settings).to_string();
        self.last = Some(front);
        before != self.profile_id(settings)
    }

    /// The id of the profile a dictation started now gets.
    fn profile_id<'a>(&'a self, settings: &'a AppSettings) -> &'a str {
        profile_for_dictation(
            &settings.profiles,
            &settings.active_profile_id,
            chooses_by_app(settings),
            self.last.as_deref(),
        )
    }

    /// `settings` with the values of the profile a dictation started now
    /// gets ([`settings_now`]). Never store these.
    pub fn settings_now(&self, settings: &AppSettings) -> AppSettings {
        let front = self.last.as_deref().filter(|_| chooses_by_app(settings));
        settings_now(settings, front)
    }

    /// `settings` with the values of the profile a dictation started now
    /// gets, as `seen_from` tells it. Never store these.
    pub fn settings_seen_from(&self, settings: &AppSettings, seen_from: SeenFrom) -> AppSettings {
        match seen_from {
            SeenFrom::Tray => self.settings_now(settings),
            // A dictation into DanyWhere's own window.
            SeenFrom::OwnWindow => {
                let own = chooses_by_app(settings).then_some(self.own_id.as_str());
                settings_now(settings, own)
            }
        }
    }
}

/// Where the line about a dictation as it would start now is read, which
/// decides the application it answers for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeenFrom {
    /// The tray's menu (the menu bar on macOS): it opens over the
    /// application one works in, so it answers for the last application in
    /// front other than DanyWhere ([`LastFront`]).
    Tray,
    /// DanyWhere's own window (the footer): a dictation started there goes
    /// into that window, so it answers for the profile DanyWhere is
    /// assigned to, else for the one in use.
    OwnWindow,
}

/// `settings` with `values` in its profile fields, if any.
pub fn with_values(settings: &AppSettings, values: Option<&ProfileValues>) -> AppSettings {
    let mut settings = settings.clone();
    if let Some(values) = values {
        crate::workflow::stored::followed(&settings, values.clone()).apply_to(&mut settings);
    }
    settings
}

/// The applications to offer: the running ones first, then the installed
/// ones, each once, by name. DanyWhere itself (its id and name) is one of
/// the running ones whatever the system lists, since a dictation can go into
/// its own windows (user, 2026-12-23). Without hidden helpers, whose name starts with "." (such as the copy an
/// app runs to replace itself).
pub fn merge_applications(
    running: Vec<(String, String)>,
    installed: Vec<(String, String)>,
    (own_id, own_name): (&str, &str),
) -> Vec<ApplicationInfo> {
    let mut apps: Vec<ApplicationInfo> = Vec::new();
    let mut add = |(id, name): (String, String), running: bool| {
        if id.is_empty() || name.starts_with('.') || apps.iter().any(|app| app.id == id) {
            return;
        }
        apps.push(ApplicationInfo { id, name, running });
    };
    add((own_id.to_string(), own_name.to_string()), true);
    for app in running {
        add(app, true);
    }
    for app in installed {
        add(app, false);
    }
    apps.sort_by(|a, b| {
        b.running
            .cmp(&a.running)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    apps
}

/// The profile a dictation runs with when it isn't the active one: its id
/// and its values.
#[derive(Debug, Clone, PartialEq)]
pub struct DictationProfile {
    pub id: String,
    pub values: ProfileValues,
}

/// The application in front, DanyWhere among them (layer rework, strand
/// W6): the app's `app_ports::own_app` answers with what the system names
/// (`window_capture::frontmost_id`), tests give one of their own
/// ([`testing::FixedFrontmost`]).
pub trait FrontmostApp: Send + Sync {
    /// The id of the application in front; `None` where the system doesn't
    /// say. Empty for another application than DanyWhere on a system that
    /// names none (Linux): one no profile is assigned to.
    fn frontmost_app(&self) -> Option<String>;
}

/// Whether the application in front chooses a dictation's profile: choosing
/// by application is on and does something (an application is assigned).
pub fn chooses_by_app(settings: &AppSettings) -> bool {
    settings.profile_auto_by_app && has_assignments(settings)
}

/// The application `app` as the log names it: by its id, "?" where the
/// system doesn't name it (no id, or Linux's empty one).
pub(crate) fn logged_app(app: Option<&str>) -> &str {
    app.filter(|id| !id.is_empty()).unwrap_or("?")
}

/// The application in front, asked of `front` only while it can choose the
/// profile ([`chooses_by_app`]). A dictation's start and end and the
/// shortcuts that follow the profile (`shortcut::profile_sync`) all look it
/// up here, so the registered shortcuts are those of the profile the next
/// dictation gets.
pub fn frontmost_if_choosing(settings: &AppSettings, front: &dyn FrontmostApp) -> Option<String> {
    if chooses_by_app(settings) {
        front.frontmost_app()
    } else {
        None
    }
}

/// A dictation's profile as its start chooses it ([`choose_at_start`]).
#[derive(Debug, Clone, PartialEq)]
pub struct StartChoice {
    /// Its own profile, when the application in front has one that isn't
    /// the active one; `None`: the active profile applies.
    pub own: Option<DictationProfile>,
    /// What its pills show of it (from two profiles on).
    pub shown: Option<OverlayProfile>,
}

/// Chooses the profile of a dictation that starts now into `frontmost`
/// (as [`frontmost_if_choosing`] looks it up), from the stored `settings`:
/// the profile the application is assigned to, so its model loads and its
/// pills name it.
pub fn choose_at_start(settings: &AppSettings, frontmost: Option<&str>) -> StartChoice {
    let chosen = dictation_profile(settings, frontmost);
    let shown = dictation_overlay_profile(
        settings,
        chosen.map_or(settings.active_profile_id.as_str(), |profile| {
            profile.id.as_str()
        }),
        &crate::profiles::default_profile_name(settings),
    );
    if let Some(profile) = chosen {
        log::info!(
            "Dictation into {} uses profile {}",
            logged_app(frontmost),
            profile.id
        );
    }
    StartChoice {
        own: chosen.map(|profile| DictationProfile {
            id: profile.id.clone(),
            values: profile.values.clone(),
        }),
        shown,
    }
}

/// The profile a dictation that started with profile `start_id` ends with,
/// chosen by the application in front when its recording ends
/// (`frontmost_at_end`), as the user decided on 2026-11-16: that is where
/// its text goes. `None` when it stays with `start_id`: choosing by
/// application is off or does nothing, the application is unknown, or it
/// gets the same profile.
pub fn profile_at_end(
    settings: &AppSettings,
    start_id: &str,
    frontmost_at_end: Option<&str>,
) -> Option<String> {
    if !(settings.profile_auto_by_app && has_assignments(settings)) {
        return None;
    }
    let end_id = profile_for_dictation(
        &settings.profiles,
        &settings.active_profile_id,
        true,
        Some(frontmost_at_end?),
    );
    (end_id != start_id).then(|| end_id.to_string())
}

/// What changed when the recording ended in an application with another
/// profile than the one it started in.
#[derive(Debug, Clone, PartialEq)]
pub struct EndChange {
    /// The dictation's own profile from now on; `None`: the active one.
    pub own: Option<DictationProfile>,
    /// What the dictation's pills show of its profile from now on.
    pub shown: Option<OverlayProfile>,
    /// The transcription runs with other values (model, languages, word
    /// lists, filler words): a live decode of the recording no longer fits.
    pub transcription_differs: bool,
}

/// Chooses the profile of a dictation again when its recording ends, from
/// the stored `settings` and the application in front then
/// (`frontmost_at_end`, the one a service call came from without
/// Accessibility); `start`: its own profile until now. The start's profile
/// had its model preloaded and its pills shown; from here on the end's
/// profile applies. `None` when it stays.
pub fn choose_at_end(
    settings: &AppSettings,
    start: Option<&DictationProfile>,
    frontmost_at_end: Option<&str>,
) -> Option<EndChange> {
    let (end_id, change) = end_change(settings, start, frontmost_at_end)?;
    let start_id = start.map_or(settings.active_profile_id.as_str(), |profile| {
        profile.id.as_str()
    });
    log::info!(
        "The recording ends in {}: profile {end_id} instead of {start_id}{}",
        logged_app(frontmost_at_end),
        if change.transcription_differs {
            ", transcribed with its values"
        } else {
            ""
        }
    );
    Some(change)
}

/// [`choose_at_end`] without its log line, with the id of the end's
/// profile.
fn end_change(
    settings: &AppSettings,
    start: Option<&DictationProfile>,
    frontmost_at_end: Option<&str>,
) -> Option<(String, EndChange)> {
    let start_id = start.map_or(settings.active_profile_id.as_str(), |profile| {
        profile.id.as_str()
    });
    let end_id = profile_at_end(settings, start_id, frontmost_at_end)?;
    let end_values = crate::profile_redo::values_of(settings, &end_id)?;
    let start_values = start.map_or_else(
        || ProfileValues::from_settings(settings),
        |profile| profile.values.clone(),
    );
    let transcription_differs =
        crate::profile_redo::transcription_differs(settings, &start_values, &end_values);
    let change = EndChange {
        shown: dictation_overlay_profile(
            settings,
            &end_id,
            &crate::profiles::default_profile_name(settings),
        ),
        own: (end_id != settings.active_profile_id).then_some(DictationProfile {
            id: end_id.clone(),
            values: end_values,
        }),
        transcription_differs,
    };
    Some((end_id, change))
}

/// What the pills of a dictation that runs with `start` (`None`: the
/// active profile) name: its profile, as [`dictation_overlay_profile`]
/// says.
pub fn shown_of(
    settings: &AppSettings,
    start: Option<&DictationProfile>,
) -> Option<OverlayProfile> {
    dictation_overlay_profile(
        settings,
        start.map_or(settings.active_profile_id.as_str(), |profile| {
            profile.id.as_str()
        }),
        &crate::profiles::default_profile_name(settings),
    )
}

/// What the pills of a dictation that runs with `start` name while its
/// recording runs, the application in front being `frontmost` (as
/// [`frontmost_if_choosing`] looks it up): the profile it would end with
/// if it ended now, by the end's own rule ([`choose_at_end`]'s choice,
/// without its log line), else its own ([`shown_of`]). `held` is the end
/// the key that holds the recording would make by its release now, as the
/// coordinator says it (`PhaseBoard::end_if_let_go`), followed into the
/// end's profile as the end follows it (`at_end::key_followed`): where it
/// means nothing there the pill keeps the profile the dictation began in.
/// It is asked only where the application in front gives another profile,
/// since it plays a step of the coordinator. The overlay asks at every look
/// of its poll (`overlay_follow`).
pub fn shown_if_it_ended_now(
    settings: &AppSettings,
    start: Option<&DictationProfile>,
    frontmost: Option<&str>,
    held: impl FnOnce() -> Option<crate::end_keys::EndChoice>,
) -> Option<OverlayProfile> {
    let Some((_, change)) = end_change(settings, start, frontmost) else {
        return shown_of(settings, start);
    };
    match held().map(|end| at_end::key_followed(settings, start, change.own.as_ref(), &end)) {
        Some(crate::end_keys::Followed::Began(_)) => shown_of(settings, start),
        _ => change.shown,
    }
}

/// The dictation in progress, as far as its profile goes: its own profile
/// from the start of its recording until it finishes or is cancelled
/// (`None`: the active profile applies). The app holds one in its state;
/// only the edges of a dictation in the app touch it: its start and end,
/// the cut for a spoken instruction, a cancel, "Paste Last Transcript"
/// during a dictation, and the end of its processing. Everything else gets
/// its values passed.
#[derive(Debug, Default)]
pub struct CurrentDictation(Mutex<Option<DictationProfile>>);

impl CurrentDictation {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<DictationProfile>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The dictation runs with `own` from now on: its start's choice, or
    /// its end's.
    pub fn set(&self, own: Option<DictationProfile>) {
        *self.lock() = own;
    }

    /// The dictation finished or was cancelled: the active profile applies
    /// again.
    pub fn end(&self) {
        *self.lock() = None;
    }

    /// Its own profile, when it isn't the active one.
    pub fn own(&self) -> Option<DictationProfile> {
        self.lock().clone()
    }

    /// The values of its own profile, when it isn't the active one.
    pub fn values(&self) -> Option<ProfileValues> {
        self.lock().as_ref().map(|profile| profile.values.clone())
    }

    /// The settings it runs with: `stored` with its own profile's values
    /// over them. Never store these.
    pub fn settings(&self, stored: &AppSettings) -> AppSettings {
        with_values(stored, self.values().as_ref())
    }
}

/// Everything that follows a change of the assignments or of the switch:
/// shortcuts (those of the profile that applies now), the tray menu and
/// icon. The windows hear of it as of every stored change.
fn after_change<A: Machinery + Surface>(app: &A, settings: &AppSettings) {
    app.sync_post_process_shortcuts(settings);
    app.rebuild_tray_menu();
}

/// The ports a change of choosing the profile by application goes through.
pub trait AutoPorts: SettingsAccess + Machinery + Surface {}

impl<A: SettingsAccess + Machinery + Surface> AutoPorts for A {}

/// Switches choosing by application with `change` (which says whether it
/// is on now) in the stored settings, with everything that follows; whether
/// it is on.
pub fn set_auto<A: AutoPorts>(app: &A, change: impl FnOnce(&mut AppSettings) -> bool) -> bool {
    let mut on = false;
    let Ok((_, settings)) = settings_access::update(app, |settings| {
        on = change(settings);
        Ok(())
    }) else {
        return false;
    };
    log::info!(
        "Choosing the profile by application is {}",
        if on { "on" } else { "off" }
    );
    after_change(app, &settings);
    on
}

/// The shortcut's action: switch choosing by application over and show in
/// the overlay the new state and the profile a dictation into the
/// application in front gets now. Runs off the shortcut thread (see
/// `ToggleProfileAutoAction`), and the application in front is looked up
/// outside the settings store.
/// `front` names the application in front.
pub fn toggle_from_shortcut<A: AutoPorts>(app: &A, front: &dyn FrontmostApp) {
    set_auto(app, toggle_auto);
    if app.overlay_session_showing() {
        return;
    }
    let settings = settings_access::read(app);
    let frontmost = frontmost_if_choosing(&settings, front);
    if let Some(shown) = toggle_notice_profile(
        &settings,
        frontmost.as_deref(),
        &crate::profiles::default_profile_name(&settings),
    ) {
        app.show_profile_notice(shown, TOGGLE_NOTICE);
    }
}

/// The tray's check item.
pub fn toggle_from_tray<A: AutoPorts>(app: &A) {
    set_auto(app, toggle_auto);
}

/// Assigns `apps` to profile `id` in the stored settings ([`set_apps`]),
/// with everything that follows.
pub fn set_apps_stored<A: AutoPorts>(app: &A, id: &str, apps: Vec<String>) -> Result<(), String> {
    let (_, settings) = settings_access::update(app, |settings| set_apps(settings, id, apps))?;
    after_change(app, &settings);
    Ok(())
}

/// A [`FrontmostApp`] for tests.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::FrontmostApp;

    /// Names one application, or none, and counts how often it was asked.
    #[derive(Default)]
    pub struct FixedFrontmost {
        app: Option<String>,
        asked: AtomicUsize,
    }

    impl FixedFrontmost {
        /// `app` in front (its id).
        pub fn new(app: Option<&str>) -> Self {
            Self {
                app: app.map(str::to_string),
                asked: AtomicUsize::new(0),
            }
        }

        /// How often the application in front was asked for.
        pub fn asked(&self) -> usize {
            self.asked.load(Ordering::SeqCst)
        }
    }

    impl FrontmostApp for FixedFrontmost {
        fn frontmost_app(&self) -> Option<String> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            self.app.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::own_app::testing::ID as OWN_ID;
    use crate::profiles::{ensure_profiles, DEFAULT_PROFILE_ID};

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    // DanyWhere: the switch goes through the ports (strand W4b): it stores
    // the state, registers the post-processing shortcuts of the profile that
    // applies now and tells the windows and the tray.
    #[test]
    fn choosing_by_application_is_stored_with_its_shortcuts_window_and_tray() {
        use crate::machinery::testing::MachineryCall;
        use crate::surface::testing::SurfaceCall;
        let mut settings = AppSettings::default();
        crate::profiles::ensure_profiles(&mut settings);
        settings.profile_auto_by_app = false;
        let app = crate::fake_app::FakeApp::with(&settings);
        assert!(set_auto(&app, |settings| {
            settings.profile_auto_by_app = true;
            true
        }));
        let stored = app.settings();
        assert!(stored.profile_auto_by_app);
        assert_eq!(
            app.machinery.take(),
            vec![MachineryCall::SyncPostProcessShortcuts(
                stored.active_profile_id.clone()
            )]
        );
        assert_eq!(app.file.told(), 1);
        assert_eq!(app.surface.take(), vec![SurfaceCall::RebuildTrayMenu]);
    }

    /// The defaults (in use, Parakeet, no post-processing) and "mail"
    /// (Whisper, post-processing on) assigned to Mail.
    fn with_mail_profile() -> AppSettings {
        let mut settings = AppSettings {
            selected_model: "parakeet".to_string(),
            post_process_mode: crate::settings::PostProcessMode::Never,
            custom_words: strings(&["Sayuri"]),
            ..Default::default()
        };
        ensure_profiles(&mut settings);
        let mut mail = crate::profiles::profile_for_test(&settings, "mail", "Mail", |values| {
            values.selected_model = "whisper".to_string();
            values.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
            values.profile_words = strings(&["Grüezi"]);
        });
        mail.apps = strings(&["com.apple.mail"]);
        settings.profiles.push(mail);
        settings
    }

    /// The line about a dictation as it would start now follows the
    /// application in front, past DanyWhere's own window, and is asked
    /// again only where the profile changes.
    #[test]
    fn the_line_follows_the_application_in_front_past_danywheres_window() {
        let mut settings = with_mail_profile();
        settings.profile_auto_by_app = true;
        let mut front = LastFront::new(OWN_ID);
        assert_eq!(front.settings_now(&settings).selected_model, "parakeet");
        // Mail comes to the front: its profile.
        assert!(front.seen(&settings, Some("com.apple.mail".to_string())));
        assert_eq!(front.settings_now(&settings).selected_model, "whisper");
        // DanyWhere's own window, or nothing in front: no change.
        for own in [Some(OWN_ID.to_string()), None] {
            assert!(!front.seen(&settings, own));
            assert_eq!(front.settings_now(&settings).selected_model, "whisper");
        }
        // Mail again, or another application with the same profile: no
        // new look.
        assert!(!front.seen(&settings, Some("com.apple.mail".to_string())));
        // Another application: the defaults again.
        assert!(front.seen(&settings, Some("com.apple.TextEdit".to_string())));
        assert_eq!(front.settings_now(&settings).selected_model, "parakeet");
        assert!(!front.seen(&settings, Some("com.apple.Notes".to_string())));
        // Choosing by application off: the profile in use, whoever is in
        // front.
        assert!(front.seen(&settings, Some("com.apple.mail".to_string())));
        settings.profile_auto_by_app = false;
        assert_eq!(front.settings_now(&settings).selected_model, "parakeet");
    }

    /// "Report a problem" is opened in DanyWhere's own window, but names
    /// the model of the profile the application one dictated into before
    /// gets, not the profile in use.
    #[test]
    fn the_problem_report_answers_for_the_application_one_worked_in() {
        let mut settings = with_mail_profile();
        settings.profile_auto_by_app = true;
        let mut front = LastFront::new(OWN_ID);
        front.seen(&settings, Some("com.apple.mail".to_string()));
        front.seen(&settings, Some(OWN_ID.to_string()));
        assert_eq!(
            front
                .settings_seen_from(&settings, crate::problem_report::SEEN_FROM)
                .selected_model,
            "whisper"
        );
    }

    /// A dictation started in DanyWhere's own window goes into that
    /// window: with no profile assigned to DanyWhere the footer there
    /// answers for the profile in use, the tray's menu for the application
    /// one worked in before.
    #[test]
    fn the_footer_answers_for_danywheres_window_the_tray_for_the_application_before() {
        let mut settings = with_mail_profile();
        settings.profile_auto_by_app = true;
        let mut front = LastFront::new(OWN_ID);
        front.seen(&settings, Some("com.apple.mail".to_string()));
        // DanyWhere's window comes to the front.
        front.seen(&settings, Some(OWN_ID.to_string()));
        let tray = front.settings_seen_from(&settings, SeenFrom::Tray);
        let footer = front.settings_seen_from(&settings, SeenFrom::OwnWindow);
        assert_eq!(
            (tray.selected_model.as_str(), footer.selected_model.as_str()),
            ("whisper", "parakeet"),
            "the tray answers for Mail's profile, the footer for the profile in use"
        );
        // A dictation into DanyWhere's window starts with the same profile
        // the footer names.
        assert_eq!(
            profile_now(&settings, Some(OWN_ID)).1.selected_model,
            footer.selected_model
        );
    }

    /// With a profile assigned to DanyWhere the footer names it, as the
    /// dictation into its window gets it; the tray's line stays with the
    /// application before.
    #[test]
    fn the_footer_names_the_profile_assigned_to_danywhere() {
        let mut settings = with_mail_profile();
        settings.profile_auto_by_app = true;
        settings.profiles.last_mut().expect("the profile Mail").apps = strings(&[OWN_ID]);
        let mut front = LastFront::new(OWN_ID);
        front.seen(&settings, Some("com.apple.TextEdit".to_string()));
        assert!(!front.seen(&settings, Some(OWN_ID.to_string())));
        let tray = front.settings_seen_from(&settings, SeenFrom::Tray);
        let footer = front.settings_seen_from(&settings, SeenFrom::OwnWindow);
        assert_eq!(
            (tray.selected_model.as_str(), footer.selected_model.as_str()),
            ("parakeet", "whisper")
        );
        assert_eq!(
            profile_now(&settings, Some(OWN_ID)).1.selected_model,
            "whisper"
        );
        // Not where nobody chose that applications choose.
        settings.profile_auto_by_app = false;
        assert_eq!(
            front
                .settings_seen_from(&settings, SeenFrom::OwnWindow)
                .selected_model,
            "parakeet"
        );
    }

    #[test]
    fn the_log_names_an_application_the_system_does_not_name_with_a_question_mark() {
        assert_eq!(logged_app(Some("com.apple.mail")), "com.apple.mail");
        assert_eq!(logged_app(Some("")), "?");
        assert_eq!(logged_app(None), "?");
    }

    /// An application the system doesn't name (Linux: an empty id) has no
    /// profile, also where a list of applications holds an empty entry, as
    /// an imported file's can.
    #[test]
    fn an_application_without_a_name_has_no_profile() {
        let mut settings = with_mail_profile();
        settings.profile_auto_by_app = true;
        settings.profiles.last_mut().expect("the profile Mail").apps = strings(&["", "Mail"]);
        assert_eq!(profile_now(&settings, Some("")).0, DEFAULT_PROFILE_ID);
        assert_eq!(
            profile_at_end(&settings, DEFAULT_PROFILE_ID, Some("")),
            None
        );
    }

    // DanyWhere (strand W6): the application in front comes through the
    // port `FrontmostApp`, and is asked for only while it chooses.
    #[test]
    fn the_application_in_front_is_asked_only_while_it_chooses() {
        use testing::FixedFrontmost;
        let mut settings = with_mail_profile();
        settings.profile_auto_by_app = true;
        let front = FixedFrontmost::new(Some("com.apple.mail"));
        assert!(chooses_by_app(&settings));
        assert_eq!(
            frontmost_if_choosing(&settings, &front).as_deref(),
            Some("com.apple.mail")
        );
        assert_eq!(front.asked(), 1);
        // Switched off: not asked.
        settings.profile_auto_by_app = false;
        assert!(!chooses_by_app(&settings));
        assert_eq!(frontmost_if_choosing(&settings, &front), None);
        // On, but no application assigned: not asked either.
        settings.profile_auto_by_app = true;
        for profile in &mut settings.profiles {
            profile.apps.clear();
        }
        assert!(!chooses_by_app(&settings));
        assert_eq!(frontmost_if_choosing(&settings, &front), None);
        assert_eq!(front.asked(), 1);
    }

    #[test]
    fn the_shortcut_shows_the_profile_of_the_application_in_front() {
        use crate::surface::testing::SurfaceCall;
        use testing::FixedFrontmost;
        let mut settings = with_mail_profile();
        settings.profile_auto_by_app = false;
        let app = crate::fake_app::FakeApp::with(&settings);
        let front = FixedFrontmost::new(Some("com.apple.mail"));
        toggle_from_shortcut(&app, &front);
        assert!(app.settings().profile_auto_by_app);
        assert_eq!(front.asked(), 1);
        let shown: Vec<_> = app
            .surface
            .take()
            .into_iter()
            .filter_map(|call| match call {
                SurfaceCall::ProfileNotice(profile, duration) => Some((profile, duration)),
                _ => None,
            })
            .collect();
        assert_eq!(shown.len(), 1, "one notice of the profile: {shown:?}");
        assert_eq!(shown[0].1, TOGGLE_NOTICE);
        // While a dictation's overlay shows, no notice and no question.
        app.surface.set_session_showing(true);
        toggle_from_shortcut(&app, &front);
        assert_eq!(front.asked(), 1);
        assert!(!app
            .surface
            .take()
            .iter()
            .any(|call| matches!(call, SurfaceCall::ProfileNotice(..))));
    }

    #[test]
    fn an_assigned_app_picks_its_profile_while_choosing_by_app_is_on() {
        let settings = with_mail_profile();
        assert_eq!(
            profile_for_dictation(
                &settings.profiles,
                DEFAULT_PROFILE_ID,
                true,
                Some("com.apple.mail")
            ),
            "mail"
        );
    }

    #[test]
    fn the_active_profile_applies_elsewhere_and_while_off() {
        let settings = with_mail_profile();
        let profiles = &settings.profiles;
        assert_eq!(
            profile_for_dictation(
                profiles,
                DEFAULT_PROFILE_ID,
                true,
                Some("com.apple.TextEdit")
            ),
            DEFAULT_PROFILE_ID
        );
        assert_eq!(
            profile_for_dictation(profiles, DEFAULT_PROFILE_ID, true, None),
            DEFAULT_PROFILE_ID
        );
        assert_eq!(
            profile_for_dictation(profiles, DEFAULT_PROFILE_ID, false, Some("com.apple.mail")),
            DEFAULT_PROFILE_ID
        );
    }

    #[test]
    fn assigning_moves_an_app_away_from_its_other_profile() {
        let mut settings = with_mail_profile();
        let notes = crate::profiles::profile_for_test(&settings, "notes", "Notes", |_| {});
        settings.profiles.push(notes);
        set_apps(
            &mut settings,
            "notes",
            strings(&[" com.apple.mail ", "com.apple.Notes", "com.apple.Notes", ""]),
        )
        .unwrap();
        assert_eq!(
            settings.profiles[1].apps,
            strings(&["com.apple.mail", "com.apple.Notes"])
        );
        assert!(settings.profiles[0].apps.is_empty());
        assert!(set_apps(&mut settings, "nope", Vec::new()).is_err());
        // The defaults are no profile: no application can be assigned to them.
        assert!(set_apps(&mut settings, DEFAULT_PROFILE_ID, strings(&["x"])).is_err());
    }

    #[test]
    fn manual_mode_needs_the_switch_off_and_an_assignment() {
        let mut settings = with_mail_profile();
        assert!(has_assignments(&settings));
        assert!(settings.profile_auto_by_app);
        assert!(!manual_mode(&settings));
        assert!(!toggle_auto(&mut settings));
        assert!(manual_mode(&settings));
        set_apps(&mut settings, "mail", Vec::new()).unwrap();
        assert!(!has_assignments(&settings));
        assert!(!manual_mode(&settings));
        assert!(toggle_auto(&mut settings));
    }

    #[test]
    fn post_processing_is_reachable_through_an_app_profile() {
        let mut settings = with_mail_profile();
        assert!(!settings.post_process_mode.allows());
        assert!(post_processing_reachable(&settings));
        toggle_auto(&mut settings);
        assert!(!post_processing_reachable(&settings));
        toggle_auto(&mut settings);
        set_apps(&mut settings, "mail", Vec::new()).unwrap();
        assert!(!post_processing_reachable(&settings));
    }

    #[test]
    fn a_dictation_into_an_assigned_app_reads_that_profiles_values() {
        let settings = with_mail_profile();
        let profile = dictation_profile(&settings, Some("com.apple.mail")).expect("mail");
        assert_eq!(profile.id, "mail");
        let effective = with_values(&settings, Some(&profile.values));
        assert_eq!(effective.selected_model, "whisper");
        assert_eq!(
            effective.post_process_mode,
            crate::settings::PostProcessMode::WithInstructionKey
        );
        assert_eq!(effective.profile_words, strings(&["Grüezi"]));
        // Global values stay, and the active profile isn't switched.
        assert_eq!(effective.custom_words, strings(&["Sayuri"]));
        assert_eq!(effective.active_profile_id, DEFAULT_PROFILE_ID);
        assert!(dictation_profile(&settings, Some("com.apple.TextEdit")).is_none());
    }

    #[test]
    fn the_profile_now_is_the_one_of_the_app_in_front() {
        let settings = with_mail_profile();
        let (id, values) = profile_now(&settings, Some("com.apple.mail"));
        assert_eq!(id, "mail");
        assert_eq!(values.selected_model, "whisper");
        let (id, values) = profile_now(&settings, Some("com.apple.TextEdit"));
        assert_eq!(id, DEFAULT_PROFILE_ID);
        assert_eq!(values.selected_model, "parakeet");
        let now = settings_now(&settings, Some("com.apple.mail"));
        assert_eq!(now.selected_model, "whisper");
        assert_eq!(now.active_profile_id, DEFAULT_PROFILE_ID);
        assert_eq!(settings_now(&settings, None).selected_model, "parakeet");
    }

    #[test]
    fn a_dictation_into_an_assigned_app_gets_all_it_needs_from_that_profile() {
        let mut settings = with_mail_profile();
        let extra = serde_json::json!({
            "selected_microphone": "AirPods",
            "audio_feedback": true,
            "sound_theme": "pop",
            "overlay_position": "top",
            "overlay_style": "minimal",
            "paste_method": "direct",
            "clipboard_handling": "copy_to_clipboard",
            "custom_words": ["Grüezi mitenand"],
            "context_excluded_apps": ["Slack"],
            "post_process_api_keys": { "anthropic": "sk-mail" },
            "post_process_timeout_secs": 12,
            "vad_enabled": false,
            "long_form_chunking": false,
        });
        settings.profiles[0].values =
            crate::profiles::testing::values_with(&settings.profiles[0].values, extra.clone());
        let profile = dictation_profile(&settings, Some("com.apple.mail")).expect("mail");
        let effective = serde_json::to_value(with_values(&settings, Some(&profile.values)))
            .expect("serializes");
        for (name, value) in extra.as_object().unwrap() {
            let got = match name.as_str() {
                "context_excluded_apps" => &effective["dictation_context"]["excluded_apps"],
                "post_process_api_keys" => &effective[name]["anthropic"],
                _ => &effective[name],
            };
            let want = match name.as_str() {
                "post_process_api_keys" => &value["anthropic"],
                _ => value,
            };
            assert_eq!(got, want, "{name}");
        }
        // The stored settings and the active profile stay as they were.
        assert_eq!(settings.selected_microphone, None);
        assert_eq!(effective["active_profile_id"], DEFAULT_PROFILE_ID);
    }

    /// Variant b (user, 2026-11-26): the mode of a dictation's profile and
    /// whether an instruction key was pressed decide; no end does.
    #[test]
    fn the_mode_says_when_a_dictation_post_processes() {
        use crate::settings::PostProcessMode::*;
        for (mode, without, with, allows) in [
            (Never, false, false, false),
            (WithInstructionKey, false, true, true),
            (Always, true, true, true),
        ] {
            assert_eq!(mode.post_processes(false), without, "{mode:?}");
            assert_eq!(mode.post_processes(true), with, "{mode:?}");
            assert_eq!(mode.allows(), allows, "{mode:?}");
        }
        assert_eq!(
            crate::settings::PostProcessMode::default(),
            WithInstructionKey
        );
        assert_eq!(
            serde_json::to_value([Never, WithInstructionKey, Always]).unwrap(),
            serde_json::json!(["never", "with_instruction_key", "always"])
        );
    }

    fn shown(name: &str, mode: ProfileMode) -> Option<OverlayProfile> {
        Some(OverlayProfile {
            name: name.to_string(),
            mode,
        })
    }

    #[test]
    fn the_overlay_shows_no_glyph_without_assignments_a_window_while_on_a_padlock_while_off() {
        let mut settings = with_mail_profile();
        assert_eq!(profile_mode(&settings), ProfileMode::Auto);
        toggle_auto(&mut settings);
        assert_eq!(profile_mode(&settings), ProfileMode::Lock);
        set_apps(&mut settings, "mail", Vec::new()).unwrap();
        assert_eq!(profile_mode(&settings), ProfileMode::None);
        toggle_auto(&mut settings);
        assert_eq!(profile_mode(&settings), ProfileMode::None);
    }

    #[test]
    fn a_switch_names_the_new_profile_with_the_state_of_the_switch() {
        let mut settings = with_mail_profile();
        assert_eq!(
            overlay_profile(&settings, DEFAULT_PROFILE_ID, "Standard"),
            shown("Standard", ProfileMode::Auto)
        );
        toggle_auto(&mut settings);
        assert_eq!(
            overlay_profile(&settings, "mail", "Standard"),
            shown("Mail", ProfileMode::Lock)
        );
        set_apps(&mut settings, "mail", Vec::new()).unwrap();
        assert_eq!(
            overlay_profile(&settings, "mail", "Standard"),
            shown("Mail", ProfileMode::None)
        );
        assert_eq!(overlay_profile(&settings, "nope", "Standard"), None);
    }

    #[test]
    fn a_dictation_names_its_profile_even_the_one_in_use_but_not_the_defaults() {
        let mut settings = with_mail_profile();
        assert_eq!(
            dictation_overlay_profile(&settings, "mail", "Grundeinstellungen"),
            shown("Mail", ProfileMode::Auto)
        );
        // The defaults apply: the pills name no profile (open question 2,
        // recommendation a).
        assert_eq!(
            dictation_overlay_profile(&settings, DEFAULT_PROFILE_ID, "Grundeinstellungen"),
            None
        );
        // A profile in use, the app in front without one of its own: the
        // glyph still shows the switch, not whether an assignment applied.
        let mut work = crate::profiles::profile_for_test(&settings, "work", "Work", |_| {});
        work.apps.clear();
        settings.profiles.push(work);
        settings.active_profile_id = "work".to_string();
        assert_eq!(
            dictation_overlay_profile(&settings, "work", "Grundeinstellungen"),
            shown("Work", ProfileMode::Auto)
        );
        toggle_auto(&mut settings);
        assert_eq!(
            dictation_overlay_profile(&settings, "work", "Grundeinstellungen"),
            shown("Work", ProfileMode::Lock)
        );
        // Without profiles the pills stay as they were.
        settings.profiles.clear();
        assert_eq!(
            dictation_overlay_profile(&settings, DEFAULT_PROFILE_ID, "Grundeinstellungen"),
            None
        );
    }

    #[test]
    fn switching_on_names_the_profile_a_dictation_into_the_app_in_front_gets() {
        let mut settings = with_mail_profile();
        toggle_auto(&mut settings);
        assert!(toggle_auto(&mut settings));
        assert_eq!(
            toggle_notice_profile(&settings, Some("com.apple.mail"), "Standard"),
            shown("Mail", ProfileMode::Auto)
        );
        assert_eq!(
            toggle_notice_profile(&settings, Some("com.apple.TextEdit"), "Standard"),
            shown("Standard", ProfileMode::Auto)
        );
        assert_eq!(
            toggle_notice_profile(&settings, None, "Standard"),
            shown("Standard", ProfileMode::Auto)
        );
    }

    #[test]
    fn switching_off_names_the_active_profile() {
        let mut settings = with_mail_profile();
        assert!(!toggle_auto(&mut settings));
        assert_eq!(
            toggle_notice_profile(&settings, Some("com.apple.mail"), "Standard"),
            shown("Standard", ProfileMode::Lock)
        );
    }

    #[test]
    fn the_overlay_reads_the_mode_in_snake_case() {
        assert_eq!(
            serde_json::to_value(shown("Mail", ProfileMode::Lock)).unwrap(),
            serde_json::json!({ "name": "Mail", "mode": "lock" })
        );
        assert_eq!(
            serde_json::to_value(ProfileMode::Auto).unwrap(),
            serde_json::json!("auto")
        );
        assert_eq!(
            serde_json::to_value(ProfileMode::None).unwrap(),
            serde_json::json!("none")
        );
        assert_eq!(
            serde_json::to_value(None::<OverlayProfile>).unwrap(),
            serde_json::Value::Null
        );
    }

    #[test]
    fn the_app_in_front_at_the_end_chooses_the_profile() {
        let settings = with_mail_profile();
        assert_eq!(
            profile_at_end(&settings, DEFAULT_PROFILE_ID, Some("com.apple.mail")),
            Some("mail".to_string())
        );
        assert_eq!(
            profile_at_end(&settings, "mail", Some("com.apple.TextEdit")),
            Some(DEFAULT_PROFILE_ID.to_string())
        );
    }

    #[test]
    fn the_profile_stays_when_the_end_gives_the_same_or_nothing_to_go_by() {
        let mut settings = with_mail_profile();
        assert_eq!(
            profile_at_end(&settings, "mail", Some("com.apple.mail")),
            None
        );
        assert_eq!(profile_at_end(&settings, "mail", None), None);
        toggle_auto(&mut settings);
        assert_eq!(
            profile_at_end(&settings, DEFAULT_PROFILE_ID, Some("com.apple.mail")),
            None
        );
        toggle_auto(&mut settings);
        set_apps(&mut settings, "mail", Vec::new()).unwrap();
        assert_eq!(
            profile_at_end(&settings, "mail", Some("com.apple.TextEdit")),
            None
        );
    }

    fn mail_profile(settings: &AppSettings) -> DictationProfile {
        DictationProfile {
            id: "mail".to_string(),
            values: settings.profiles[0].values.clone(),
        }
    }

    #[test]
    fn a_start_in_an_assigned_app_chooses_its_profile_and_names_it() {
        let settings = with_mail_profile();
        assert_eq!(
            choose_at_start(&settings, Some("com.apple.mail")),
            StartChoice {
                own: Some(mail_profile(&settings)),
                shown: shown("Mail", ProfileMode::Auto),
            }
        );
    }

    #[test]
    fn a_start_elsewhere_keeps_the_active_profile() {
        let mut settings = with_mail_profile();
        let elsewhere = StartChoice {
            own: None,
            shown: None,
        };
        assert_eq!(
            choose_at_start(&settings, Some("com.apple.TextEdit")),
            elsewhere
        );
        assert_eq!(choose_at_start(&settings, None), elsewhere);
        // Mail's profile in use: a start into Mail has no profile of its own,
        // and its pills name the one in use.
        settings.active_profile_id = "mail".to_string();
        assert_eq!(
            choose_at_start(&settings, Some("com.apple.mail")),
            StartChoice {
                own: None,
                shown: shown("Mail", ProfileMode::Auto),
            }
        );
    }

    #[test]
    fn an_end_in_an_assigned_app_takes_its_profile_and_transcribes_with_it() {
        let settings = with_mail_profile();
        assert_eq!(
            choose_at_end(&settings, None, Some("com.apple.mail")),
            Some(EndChange {
                own: Some(mail_profile(&settings)),
                shown: shown("Mail", ProfileMode::Auto),
                transcription_differs: true,
            })
        );
    }

    #[test]
    fn an_end_elsewhere_goes_back_to_the_active_profile() {
        let settings = with_mail_profile();
        let mail = mail_profile(&settings);
        assert_eq!(
            choose_at_end(&settings, Some(&mail), Some("com.apple.TextEdit")),
            Some(EndChange {
                own: None,
                shown: None,
                transcription_differs: true,
            })
        );
    }

    #[test]
    fn an_end_with_the_same_profile_or_choosing_off_changes_nothing() {
        let mut settings = with_mail_profile();
        let mail = mail_profile(&settings);
        assert_eq!(
            choose_at_end(&settings, Some(&mail), Some("com.apple.mail")),
            None
        );
        assert_eq!(choose_at_end(&settings, Some(&mail), None), None);
        assert_eq!(
            choose_at_end(&settings, None, Some("com.apple.TextEdit")),
            None
        );
        toggle_auto(&mut settings);
        assert_eq!(choose_at_end(&settings, None, Some("com.apple.mail")), None);
    }

    #[test]
    fn while_recording_the_pills_name_the_profile_the_end_would_choose() {
        let mut settings = with_mail_profile();
        let mail = mail_profile(&settings);
        // Started elsewhere, now in Mail: Mail's.
        assert_eq!(
            shown_if_it_ended_now(&settings, None, Some("com.apple.mail"), || None),
            shown("Mail", ProfileMode::Auto)
        );
        // Started in Mail, now elsewhere: the active one, the defaults,
        // which the pills don't name.
        assert_eq!(
            shown_if_it_ended_now(&settings, Some(&mail), Some("com.apple.TextEdit"), || None),
            None
        );
        // Nothing to go by: its own.
        assert_eq!(
            shown_if_it_ended_now(&settings, Some(&mail), None, || None),
            shown("Mail", ProfileMode::Auto)
        );
        assert_eq!(
            shown_of(&settings, Some(&mail)),
            shown("Mail", ProfileMode::Auto)
        );
        assert_eq!(shown_of(&settings, None), None);
        // The profile fixed by hand: it stays, padlock and all.
        toggle_auto(&mut settings);
        assert_eq!(
            shown_if_it_ended_now(&settings, Some(&mail), Some("com.apple.TextEdit"), || None),
            shown("Mail", ProfileMode::Lock)
        );
        assert_eq!(
            shown_if_it_ended_now(&settings, None, Some("com.apple.mail"), || None),
            None
        );
        // Choosing by application again: started in Mail and still there,
        // Mail's; started elsewhere with nothing to go by, the defaults.
        settings.profile_auto_by_app = true;
        assert_eq!(
            shown_if_it_ended_now(&settings, Some(&mail), Some("com.apple.mail"), || None),
            shown("Mail", ProfileMode::Auto)
        );
        assert_eq!(shown_if_it_ended_now(&settings, None, None, || None), None);
    }

    #[test]
    fn the_current_dictation_runs_with_its_own_profile_until_it_ends() {
        let stored = with_mail_profile();
        let mail = mail_profile(&stored);
        let current = CurrentDictation::default();
        assert_eq!(current.own(), None);
        assert_eq!(current.settings(&stored).selected_model, "parakeet");

        current.set(Some(mail.clone()));
        assert_eq!(current.own(), Some(mail.clone()));
        assert_eq!(current.values(), Some(mail.values.clone()));
        let settings = current.settings(&stored);
        assert_eq!(settings.selected_model, "whisper");
        assert_eq!(settings.profile_words, strings(&["Grüezi"]));
        // Global values stay, and the active profile isn't switched.
        assert_eq!(settings.custom_words, strings(&["Sayuri"]));
        assert_eq!(settings.active_profile_id, DEFAULT_PROFILE_ID);

        // The end chooses the active profile again.
        current.set(None);
        assert_eq!(current.settings(&stored).selected_model, "parakeet");
        current.set(Some(mail));
        current.end();
        assert_eq!(current.own(), None);
        assert_eq!(current.values(), None);
        assert_eq!(current.settings(&stored).selected_model, "parakeet");
    }

    #[test]
    fn each_current_dictation_holds_its_own_profile() {
        let stored = with_mail_profile();
        let one = CurrentDictation::default();
        let other = CurrentDictation::default();
        one.set(Some(mail_profile(&stored)));
        assert_eq!(one.settings(&stored).selected_model, "whisper");
        assert_eq!(other.own(), None);
        assert_eq!(other.settings(&stored).selected_model, "parakeet");
    }

    #[test]
    fn applications_running_first_each_once_danywhere_among_them() {
        let running = vec![
            ("com.apple.mail".to_string(), "Mail".to_string()),
            ("com.yaccob.danywhere".to_string(), "DanyWhere".to_string()),
        ];
        let installed = vec![
            ("com.apple.TextEdit".to_string(), "TextEdit".to_string()),
            ("com.apple.mail".to_string(), "Mail".to_string()),
            ("com.apple.Notes".to_string(), "Notes".to_string()),
        ];
        let apps = merge_applications(running, installed, (OWN_ID, "DanyWhere"));
        let ids: Vec<(&str, bool)> = apps.iter().map(|a| (a.id.as_str(), a.running)).collect();
        assert_eq!(
            ids,
            vec![
                (OWN_ID, true),
                ("com.apple.mail", true),
                ("com.apple.Notes", false),
                ("com.apple.TextEdit", false),
            ]
        );
    }

    /// Where the system lists no applications (Windows, Linux), and where it
    /// leaves DanyWhere out (without an icon in the Dock) or lists it as
    /// installed only.
    #[test]
    fn danywhere_is_offered_whatever_the_system_lists() {
        let itself = (OWN_ID.to_string(), "DanyWhere".to_string());
        let another_name = (OWN_ID.to_string(), "DanyWhere 2".to_string());
        for (running, installed) in [
            (vec![], vec![]),
            (vec![], vec![itself.clone()]),
            (vec![another_name], vec![itself]),
        ] {
            let apps = merge_applications(running, installed, (OWN_ID, "DanyWhere"));
            let named: Vec<(&str, &str, bool)> = apps
                .iter()
                .map(|app| (app.id.as_str(), app.name.as_str(), app.running))
                .collect();
            assert_eq!(named, vec![(OWN_ID, "DanyWhere", true)]);
        }
    }

    /// A name that starts with "." is a hidden helper, such as one an app
    /// installs to replace itself; nobody assigns a profile to it.
    #[test]
    fn hidden_helpers_are_not_offered() {
        let helper = (
            "com.openai.chat.helper".to_string(),
            ".ChatGPT Classic-codex-replacement-BB39E166-58FC-4AB6-BAEB-3B07B58098F1".to_string(),
        );
        let running = vec![
            ("com.apple.mail".to_string(), "Mail".to_string()),
            helper.clone(),
        ];
        let installed = vec![
            ("com.example.hidden".to_string(), ".Hidden".to_string()),
            ("com.apple.Notes".to_string(), "Notes".to_string()),
        ];
        let apps = merge_applications(running, installed, (OWN_ID, "DanyWhere"));
        let ids: Vec<&str> = apps.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec![OWN_ID, "com.apple.mail", "com.apple.Notes"]);
    }
}
