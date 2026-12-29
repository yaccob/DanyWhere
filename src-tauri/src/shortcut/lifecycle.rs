//! DanyWhere: starting and switching the shortcut backend, and registering
//! the cancel shortcut (test redesign, strand C1, 2026-11-22).
//!
//! The steps run against a [`ShortcutHost`]: the app in production
//! ([`AppHost`]), a recording fake in the tests. So the fallback to Tauri
//! when handy-keys can't start, the rollback of a failed switch and what
//! "None" does are tested without the app.

use log::{debug, error, info, warn};
use tauri::{AppHandle, Manager};

use super::backend::{self, ShortcutBackend};
use super::{handy_keys, profile_sync, ImplementationChangeResult};
use danywhere_core::settings::{AppSettings, KeyboardImplementation, ShortcutBinding};

/// What starting and switching the backend need from the app.
pub(crate) trait ShortcutHost {
    /// The stored settings (`crate::settings_store::get_settings`).
    fn settings(&self) -> AppSettings;
    /// The same, as a backend's start reads them
    /// (`crate::settings_store::load_or_create_app_settings`, which logs them).
    fn load_settings(&self) -> AppSettings;
    /// Changes the stored settings under their lock
    /// (`crate::settings_store::update_settings`).
    fn update_settings(&self, change: &mut dyn FnMut(&mut AppSettings));
    fn backend(&self, implementation: KeyboardImplementation) -> Box<dyn ShortcutBackend>;
    /// Whether handy-keys' manager runs (the app keeps its state).
    fn handy_keys_running(&self) -> bool;
    /// Starts handy-keys' manager; `register` registers with it before the
    /// app keeps it. Fails without Accessibility, for one.
    fn start_handy_keys(
        &self,
        register: &mut dyn FnMut(&dyn ShortcutBackend),
    ) -> Result<(), danywhere_core::notices::ShortcutsFailure>;
    /// Re-plans the Carbon shadows of the Secure Input fallback
    /// (`secure_input::reconcile_fallback`).
    fn reconcile_fallback(&self);
    /// Records a registration in the table of the shortcuts that follow the
    /// profile (`profile_sync`).
    fn note_registered(&self, binding: &ShortcutBinding);
    /// Empties that table; returns what was in it.
    fn take_registered(&self) -> Vec<ShortcutBinding>;
    /// Registers what the profile that applies now wants
    /// (`profile_sync::sync_now`).
    fn follow_profile(&self);
    /// Whether the shortcuts were initialized (the app keeps
    /// `ShortcutsInitialized`).
    fn initialized(&self) -> bool;
    /// Keeps that they were.
    fn mark_initialized(&self);
    /// Follows the application in front from here on
    /// (`profile_sync::start_observer`).
    fn observe_front_app(&self);
    /// Sets up the simulated key presses (Enigo), which the main window's
    /// page asks for together with the shortcuts; nothing when they are set
    /// up already (`app_ports::shortcut_startup::initialize_enigo`).
    fn prepare_input(&self) -> Result<(), String>;
}

/// The app as the [`ShortcutHost`].
pub(crate) struct AppHost<'a>(pub &'a AppHandle);

impl ShortcutHost for AppHost<'_> {
    fn settings(&self) -> AppSettings {
        crate::settings_store::get_settings(self.0)
    }

    fn load_settings(&self) -> AppSettings {
        crate::settings_store::load_or_create_app_settings(self.0)
    }

    fn update_settings(&self, change: &mut dyn FnMut(&mut AppSettings)) {
        let _ = crate::settings_store::update_settings(self.0, |settings| {
            change(settings);
            Ok(())
        });
    }

    fn backend(&self, implementation: KeyboardImplementation) -> Box<dyn ShortcutBackend> {
        backend::for_implementation(self.0, implementation)
    }

    fn handy_keys_running(&self) -> bool {
        // DanyWhere: a debug build's door's keys in handy-keys' place count.
        #[cfg(debug_assertions)]
        if super::door::handy_keys_started(self.0) {
            return true;
        }
        self.0.try_state::<handy_keys::HandyKeysState>().is_some()
    }

    fn start_handy_keys(
        &self,
        register: &mut dyn FnMut(&dyn ShortcutBackend),
    ) -> Result<(), danywhere_core::notices::ShortcutsFailure> {
        handy_keys::start(self.0, register)
    }

    fn reconcile_fallback(&self) {
        crate::app_ports::secure_input::reconcile_fallback(self.0);
    }

    fn note_registered(&self, binding: &ShortcutBinding) {
        profile_sync::note_registered(self.0, binding);
    }

    fn take_registered(&self) -> Vec<ShortcutBinding> {
        profile_sync::take_all(self.0)
    }

    fn follow_profile(&self) {
        profile_sync::sync_now(self.0);
    }

    fn initialized(&self) -> bool {
        self.0.try_state::<super::ShortcutsInitialized>().is_some()
    }

    fn mark_initialized(&self) {
        self.0.manage(super::ShortcutsInitialized);
    }

    fn observe_front_app(&self) {
        profile_sync::start_observer(self.0);
    }

    fn prepare_input(&self) -> Result<(), String> {
        crate::app_ports::shortcut_startup::initialize_enigo(self.0)
    }
}

/// Initializes the shortcuts once: starts the stored backend with its start
/// shortcuts ([`start`]), registers those of the profile that applies now and
/// follows the application in front from here on (`profile_sync`). Whoever
/// asks first does it, the app's start ([`AtStart`]) or the main window's
/// page (the command `initialize_shortcuts`); every later call does nothing.
/// Returns whether this call did it.
pub(crate) fn initialize(host: &dyn ShortcutHost) -> bool {
    if host.initialized() {
        debug!("Shortcuts already initialized");
        return false;
    }

    start(host);
    host.follow_profile();
    host.observe_front_app();

    // Mark as initialized before reconciling the macOS Secure Input fallback.
    host.mark_initialized();
    host.reconcile_fallback();

    info!("Shortcuts initialized successfully");
    true
}

/// What the app's start registers (`danywhere_core::shortcut_startup`), on a
/// [`ShortcutHost`]: the same two steps the main window's page asks for with
/// its commands.
pub(crate) struct AtStart<'a>(pub &'a dyn ShortcutHost);

impl danywhere_core::shortcut_startup::ShortcutStartup for AtStart<'_> {
    fn prepare_input(&self) -> Result<(), String> {
        self.0.prepare_input()
    }

    fn register_shortcuts(&self) -> Result<(), String> {
        initialize(self.0);
        Ok(())
    }
}

/// Starts the stored backend and registers its start shortcuts. When
/// handy-keys can't start, falls back to Tauri and stores that, so the next
/// launch doesn't try handy-keys again.
pub(crate) fn start(host: &dyn ShortcutHost) {
    // Check which implementation to use
    match host.load_settings().keyboard_implementation {
        KeyboardImplementation::Tauri => start_tauri(host),
        KeyboardImplementation::HandyKeys => {
            if let Err(e) = start_handy_keys(host) {
                error!("Failed to initialize handy-keys shortcuts: {}", e);
                // Fall back to Tauri implementation and persist this fallback
                warn!("Falling back to Tauri global shortcut implementation and saving fallback to settings");

                // Update settings to persist the fallback so we don't retry HandyKeys on next launch
                host.update_settings(&mut |settings| {
                    settings.keyboard_implementation = KeyboardImplementation::Tauri
                });

                start_tauri(host);
            }
        }
        KeyboardImplementation::None => {
            info!("Built-in keyboard shortcuts disabled; use CLI flags or signals");
        }
    }
}

/// Registers the start shortcuts with Tauri's global-shortcut plugin.
fn start_tauri(host: &dyn ShortcutHost) {
    let user_settings = host.load_settings();
    // Register all default shortcuts, applying user customizations
    let bindings = backend::start_bindings(
        &user_settings,
        danywhere_core::delivery::INSERT_SERVICE_AVAILABLE,
    );
    let tauri = host.backend(KeyboardImplementation::Tauri);
    let report = backend::register_all(tauri.as_ref(), &bindings, |binding, e| {
        error!(
            "Failed to register shortcut {} during init: {}",
            binding.id, e
        )
    });
    // DanyWhere: known to the shortcuts that follow the profile.
    for binding in &report.registered {
        host.note_registered(binding);
    }
}

/// Starts handy-keys' manager and registers the start shortcuts with it.
fn start_handy_keys(
    host: &dyn ShortcutHost,
) -> Result<(), danywhere_core::notices::ShortcutsFailure> {
    host.start_handy_keys(&mut |manager| {
        let user_settings = host.load_settings();
        // Register all bindings except cancel (which is dynamic)
        let bindings = backend::start_bindings(
            &user_settings,
            danywhere_core::delivery::INSERT_SERVICE_AVAILABLE,
        );
        let report = backend::register_all(manager, &bindings, |binding, e| {
            error!(
                "Failed to register handy-keys shortcut {} during init: {}",
                binding.id, e
            )
        });
        // DanyWhere: known to the shortcuts that follow the profile.
        for binding in &report.registered {
            host.note_registered(binding);
        }
    })
}

/// Switches to the backend named `implementation` at runtime: unregisters
/// everything from the old one, stores the new one, and registers the start
/// shortcuts with it, each one it can't register reset to its default.
/// When handy-keys can't start, goes back to Tauri and fails.
pub(crate) fn switch(
    host: &dyn ShortcutHost,
    implementation: &str,
) -> Result<ImplementationChangeResult, danywhere_core::notices::ShortcutsFailure> {
    let current_impl = host.settings().keyboard_implementation;
    let new_impl = danywhere_core::setting_choices::keyboard_implementation(implementation);

    // If same implementation, nothing to do
    if current_impl == new_impl {
        return Ok(ImplementationChangeResult {
            success: true,
            reset_bindings: vec![],
            keys_lost: vec![],
        });
    }

    info!(
        "Switching keyboard implementation from {:?} to {:?}",
        current_impl, new_impl
    );

    // Unregister all shortcuts from the current implementation. DanyWhere:
    // what is registered is known (`profile_sync`); the cancel shortcut is
    // not among it, as it is registered dynamically.
    let old = host.backend(current_impl);
    backend::unregister_all(old.as_ref(), &host.take_registered(), |binding, e| {
        warn!(
            "Failed to unregister shortcut '{}' during switch: {}",
            binding.id, e
        )
    });

    // Update the setting
    host.update_settings(&mut |settings| settings.keyboard_implementation = new_impl);

    // Carbon fallback registrations use the Tauri plugin. Remove them before
    // registering the full Tauri implementation to avoid duplicate conflicts.
    if new_impl == KeyboardImplementation::Tauri {
        host.reconcile_fallback();
    }

    // Initialize new implementation if needed (HandyKeys needs state)
    if new_impl == KeyboardImplementation::HandyKeys && start_handy_keys_with_rollback(host)? {
        // Shortcuts already registered during init.
        host.follow_profile();
        host.reconcile_fallback();
        return Ok(ImplementationChangeResult {
            success: true,
            reset_bindings: vec![],
            keys_lost: keys_lost(host, current_impl),
        });
    }

    // Register all shortcuts with new implementation, resetting invalid ones
    let reset_bindings = register_start_bindings_with(host, new_impl);
    // DanyWhere: then those of the profile that applies now.
    host.follow_profile();
    host.reconcile_fallback();

    info!("Keyboard implementation switched to {:?}", new_impl);

    Ok(ImplementationChangeResult {
        success: true,
        reset_bindings,
        keys_lost: keys_lost(host, current_impl),
    })
}

/// The keys of workflows the person changed that came with `before` and
/// don't with the implementation stored now (`workflow::view::keys_lost`).
fn keys_lost(host: &dyn ShortcutHost, before: KeyboardImplementation) -> Vec<String> {
    let platform = danywhere_core::append_text::KeyPlatform::current();
    let lost = danywhere_core::workflow::view::keys_lost(&host.settings(), before, platform);
    if !lost.is_empty() {
        warn!("Keys of a changed workflow that aren't registered now: {lost:?}");
    }
    lost
}

/// Starts handy-keys unless it runs already, with rollback to Tauri on
/// failure. `Ok(true)`: started, and the start shortcuts registered with it.
fn start_handy_keys_with_rollback(
    host: &dyn ShortcutHost,
) -> Result<bool, danywhere_core::notices::ShortcutsFailure> {
    if host.handy_keys_running() {
        return Ok(false); // Already initialized, caller should continue
    }

    if let Err(e) = start_handy_keys(host) {
        error!("Failed to initialize HandyKeys: {}", e);
        // Rollback to Tauri
        host.update_settings(&mut |settings| {
            settings.keyboard_implementation = KeyboardImplementation::Tauri
        });
        host.reconcile_fallback();
        start_tauri(host);
        // DanyWhere: of the kind the start failed with, so the window
        // tells a keyboard the system keeps from it from a fault of ours.
        return Err(danywhere_core::notices::ShortcutsFailure::new(
            e.kind,
            format!("Failed to initialize HandyKeys: {}. Reverted to Tauri.", e),
        ));
    }

    // The start already registered shortcuts
    Ok(true)
}

/// Registers the start shortcuts with the backend `implementation` selects,
/// each one it can't register reset to its default first (and stored).
/// Returns the ids reset and stored.
fn register_start_bindings_with(
    host: &dyn ShortcutHost,
    implementation: KeyboardImplementation,
) -> Vec<String> {
    let read = host.settings();
    let mut planned = read.clone();
    let target = host.backend(implementation);
    // Skip cancel shortcut as it's dynamically registered, and those
    // `registers_binding` leaves out.
    let mut bindings =
        backend::start_bindings(&planned, danywhere_core::delivery::INSERT_SERVICE_AVAILABLE);
    // Validate the shortcuts for the target implementation
    let reset_bindings = backend::reset_invalid(target.as_ref(), &mut bindings, &mut planned);
    // DanyWhere: a start or hold shortcut reset may now have another one's
    // combination, which is taken once (`start_keys::bindings_to_register`).
    if !reset_bindings.is_empty() {
        bindings =
            backend::start_bindings(&planned, danywhere_core::delivery::INSERT_SERVICE_AVAILABLE);
    }
    // Nothing counts as registered with "None".
    let report = backend::register_all(target.as_ref(), &bindings, |binding, e| {
        error!(
            "Failed to register shortcut '{}' for {:?}: {}",
            binding.id, implementation, e
        )
    });
    for binding in &report.registered {
        host.note_registered(binding);
    }

    // Store the resets. They were planned on the settings read above, and
    // writers in the background (a sign-in, the model manager) may have
    // changed the settings since (review of 2026-12-05, no. 33): so only the
    // reset shortcuts change, each only while it still has the combination
    // read, and everything else stays as it is stored now.
    if reset_bindings.is_empty() {
        return reset_bindings;
    }
    let mut stored_resets = Vec::new();
    host.update_settings(&mut |settings| {
        stored_resets = danywhere_core::start_keys::keep_planned_resets(
            settings,
            &read,
            &planned,
            &reset_bindings,
        );
    });
    stored_resets
}

/// The cancel shortcut isn't `registered` any more where it is among the keys
/// `given_back` to the app in front (`lease`).
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) fn forget_cancel(given_back: &[ShortcutBinding], registered: &mut bool) {
    *registered &= !given_back.iter().any(|one| one.id == "cancel");
}

/// One pass of the cancel shortcut's reconciliation
/// (`reconcile_cancel_shortcut`): registers `cancel` while `requested` and
/// not `registered`, unregisters it in the opposite case; `registered`
/// follows only what the backend did, so a failed pass is tried again.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) fn reconcile_cancel(
    backend: &dyn ShortcutBackend,
    cancel: &ShortcutBinding,
    requested: bool,
    registered: &mut bool,
) {
    if requested == *registered {
        return;
    }
    if requested {
        match super::backend::register_once_more_if_given_up(
            backend,
            cancel,
            danywhere_core::workflow::registration::by_state::How::ByName,
        ) {
            Ok(()) => *registered = true,
            Err(e) => error!("Failed to register cancel shortcut: {}", e),
        }
    } else {
        match backend.unregister(cancel) {
            Ok(()) => *registered = false,
            Err(e) => error!("Failed to unregister cancel shortcut: {}", e),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::shortcut::backend::fake::{binding, name, CallLog, RecordingBackend};
    use crate::shortcut::backend::{start_bindings, NoShortcuts};
    use crate::shortcut::profile_sync::Registered;
    use danywhere_core::append_text::KeyPlatform;
    use danywhere_core::settings::get_default_settings;
    use danywhere_core::shortcut_startup::{
        register_at_start, Missing, PermissionProbe, StartDecision,
    };

    const AVAILABLE: bool = danywhere_core::delivery::INSERT_SERVICE_AVAILABLE;

    /// The app, recorded: every effect is a line in `log`, as are the
    /// backends' calls.
    struct FakeHost {
        log: CallLog,
        settings: Mutex<AppSettings>,
        registered: Mutex<Registered>,
        handy_keys_running: Mutex<bool>,
        handy_keys_fails: Option<danywhere_core::notices::ShortcutsFailure>,
        initialized: Mutex<bool>,
        refuse: Vec<(KeyboardImplementation, String)>,
        /// Another writer's change of the stored settings, made while the
        /// first shortcut is noted as registered: between the switch's read
        /// of the settings and its write.
        while_registering: Mutex<Option<Change>>,
    }

    /// Another writer's change of the stored settings.
    type Change = Box<dyn FnOnce(&mut AppSettings) + Send>;

    impl FakeHost {
        fn new(implementation: KeyboardImplementation) -> Self {
            let mut settings = get_default_settings();
            settings.keyboard_implementation = implementation;
            Self {
                log: CallLog::default(),
                settings: Mutex::new(settings),
                registered: Mutex::new(Registered::new()),
                handy_keys_running: Mutex::new(false),
                handy_keys_fails: None,
                initialized: Mutex::new(false),
                refuse: Vec::new(),
                while_registering: Mutex::new(None),
            }
        }

        /// `change` lands on the stored settings while the new backend
        /// registers.
        fn changed_while_registering(
            self,
            change: impl FnOnce(&mut AppSettings) + Send + 'static,
        ) -> Self {
            *self.while_registering.lock().unwrap() = Some(Box::new(change));
            self
        }

        /// The first start shortcut on `keys`.
        fn with_start_key(self, keys: &str) -> Self {
            self.settings.lock().unwrap().start_keys[0].shortcut = keys.to_string();
            self
        }

        /// What the old backend has registered.
        fn having_registered(self, bindings: &[ShortcutBinding]) -> Self {
            for b in bindings {
                self.registered
                    .lock()
                    .unwrap()
                    .insert(b.id.clone(), b.clone());
            }
            self
        }

        fn lines(&self) -> Vec<String> {
            self.log.lines()
        }

        fn stored(&self) -> AppSettings {
            self.settings.lock().unwrap().clone()
        }

        fn registered_ids(&self) -> Vec<String> {
            self.registered.lock().unwrap().keys().cloned().collect()
        }

        /// The ids of the start shortcuts the stored settings have.
        fn start_ids(&self) -> Vec<String> {
            let mut ids: Vec<String> = start_bindings(&self.stored(), AVAILABLE)
                .into_iter()
                .map(|b| b.id)
                .collect();
            ids.sort();
            ids
        }
    }

    impl ShortcutHost for FakeHost {
        fn settings(&self) -> AppSettings {
            self.stored()
        }

        fn load_settings(&self) -> AppSettings {
            self.stored()
        }

        fn update_settings(&self, change: &mut dyn FnMut(&mut AppSettings)) {
            let mut settings = self.stored();
            change(&mut settings);
            self.log
                .push(format!("write {}", name(settings.keyboard_implementation)));
            *self.settings.lock().unwrap() = settings;
        }

        fn backend(&self, implementation: KeyboardImplementation) -> Box<dyn ShortcutBackend> {
            let mut backend = RecordingBackend::new(implementation, &self.log);
            for (refusing, id) in &self.refuse {
                if *refusing == implementation {
                    backend = backend.refusing_register(id);
                }
            }
            Box::new(backend)
        }

        fn handy_keys_running(&self) -> bool {
            *self.handy_keys_running.lock().unwrap()
        }

        fn start_handy_keys(
            &self,
            register: &mut dyn FnMut(&dyn ShortcutBackend),
        ) -> Result<(), danywhere_core::notices::ShortcutsFailure> {
            if let Some(err) = &self.handy_keys_fails {
                self.log.push("handy_keys: start failed");
                return Err(err.clone());
            }
            self.log.push("handy_keys: start");
            let manager = self.backend(KeyboardImplementation::HandyKeys);
            register(manager.as_ref());
            *self.handy_keys_running.lock().unwrap() = true;
            self.log.push("handy_keys: kept");
            Ok(())
        }

        fn reconcile_fallback(&self) {
            self.log.push("reconcile fallback");
        }

        fn note_registered(&self, binding: &ShortcutBinding) {
            self.log.push(format!("note {}", binding.id));
            self.registered
                .lock()
                .unwrap()
                .insert(binding.id.clone(), binding.clone());
            let change = self.while_registering.lock().unwrap().take();
            if let Some(change) = change {
                change(&mut self.settings.lock().unwrap());
            }
        }

        fn take_registered(&self) -> Vec<ShortcutBinding> {
            self.log.push("take registered");
            std::mem::take(&mut *self.registered.lock().unwrap())
                .into_values()
                .collect()
        }

        fn follow_profile(&self) {
            self.log.push("follow profile");
        }

        fn initialized(&self) -> bool {
            *self.initialized.lock().unwrap()
        }

        fn mark_initialized(&self) {
            self.log.push("mark initialized");
            *self.initialized.lock().unwrap() = true;
        }

        fn observe_front_app(&self) {
            self.log.push("observe front app");
        }

        fn prepare_input(&self) -> Result<(), String> {
            self.log.push("prepare input");
            Ok(())
        }
    }

    /// Where `line` is in `lines`; fails the test when it isn't.
    fn at(lines: &[String], line: &str) -> usize {
        lines
            .iter()
            .position(|l| l == line)
            .unwrap_or_else(|| panic!("no line {line:?} in {lines:#?}"))
    }

    fn last_at(lines: &[String], line: &str) -> usize {
        lines
            .iter()
            .rposition(|l| l == line)
            .unwrap_or_else(|| panic!("no line {line:?} in {lines:#?}"))
    }

    fn starting_with<'a>(lines: &'a [String], prefix: &str) -> Vec<&'a String> {
        lines.iter().filter(|l| l.starts_with(prefix)).collect()
    }

    /// A new installation's first start shortcut.
    fn factory_start() -> String {
        get_default_settings().start_keys[0].shortcut.clone()
    }

    // ---- the start ----

    #[test]
    fn the_stored_backend_registers_its_start_shortcuts_and_notes_them() {
        let host = FakeHost::new(KeyboardImplementation::Tauri);
        start(&host);
        let lines = host.lines();
        assert_eq!(
            starting_with(&lines, "tauri: register").len(),
            host.start_ids().len(),
            "{lines:#?}"
        );
        assert!(!lines.iter().any(|l| l.contains("cancel")), "{lines:#?}");
        assert_eq!(host.registered_ids(), host.start_ids());
        assert!(starting_with(&lines, "write").is_empty(), "nothing stored");
    }

    #[test]
    fn handy_keys_registers_its_start_shortcuts_before_the_app_keeps_it() {
        let host = FakeHost::new(KeyboardImplementation::HandyKeys);
        start(&host);
        let lines = host.lines();
        let first = at(&lines, "handy_keys: start");
        let kept = at(&lines, "handy_keys: kept");
        let registers: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.starts_with("handy_keys: register"))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(registers.len(), host.start_ids().len(), "{lines:#?}");
        assert!(
            registers.iter().all(|i| first < *i && *i < kept),
            "{lines:#?}"
        );
        assert_eq!(host.registered_ids(), host.start_ids());
    }

    #[test]
    fn when_handy_keys_cannot_start_the_app_falls_back_to_tauri_for_good() {
        let mut host = FakeHost::new(KeyboardImplementation::HandyKeys);
        host.handy_keys_fails = Some("no event tap".into());
        start(&host);
        let lines = host.lines();
        let failed = at(&lines, "handy_keys: start failed");
        let stored = at(&lines, "write tauri");
        assert!(failed < stored, "{lines:#?}");
        assert_eq!(
            host.stored().keyboard_implementation,
            KeyboardImplementation::Tauri
        );
        let registers = starting_with(&lines, "tauri: register");
        assert_eq!(registers.len(), host.start_ids().len(), "{lines:#?}");
        assert!(at(&lines, registers[0]) > stored);
        assert_eq!(host.registered_ids(), host.start_ids());
    }

    #[test]
    fn with_none_nothing_is_registered_at_the_start() {
        let host = FakeHost::new(KeyboardImplementation::None);
        start(&host);
        assert!(host.lines().is_empty(), "{:#?}", host.lines());
        assert!(host.registered_ids().is_empty());
    }

    // ---- initializing once ----

    #[test]
    fn initializing_starts_the_backend_then_follows_the_profile_and_marks_it() {
        let host = FakeHost::new(KeyboardImplementation::Tauri);
        assert!(initialize(&host));
        let lines = host.lines();
        assert_eq!(
            starting_with(&lines, "tauri: register").len(),
            host.start_ids().len(),
            "{lines:#?}"
        );
        let n = lines.len();
        assert_eq!(
            lines[n - 4..],
            [
                "follow profile".to_string(),
                "observe front app".to_string(),
                "mark initialized".to_string(),
                "reconcile fallback".to_string()
            ]
        );
        assert!(host.initialized());
    }

    #[test]
    fn a_second_initialization_does_nothing() {
        let host = FakeHost::new(KeyboardImplementation::Tauri);
        assert!(initialize(&host));
        let after_first = host.lines();
        assert!(!initialize(&host));
        assert_eq!(host.lines(), after_first);
    }

    // ---- the app's start (`danywhere_core::shortcut_startup`) ----

    /// What the system grants, as the app's start reads it.
    struct Grants {
        accessibility: bool,
        microphone: bool,
    }

    const EVERYTHING: Grants = Grants {
        accessibility: true,
        microphone: true,
    };

    impl PermissionProbe for Grants {
        fn accessibility_granted(&self) -> bool {
            self.accessibility
        }

        fn microphone_granted(&self) -> bool {
            self.microphone
        }
    }

    /// `host` after onboarding.
    fn set_up(host: FakeHost) -> FakeHost {
        host.settings.lock().unwrap().onboarding_completed = true;
        host
    }

    /// What `lib.rs` runs at the end of the app's setup
    /// (`shortcut::register_at_start`), on `system`.
    fn start_the_app(host: &FakeHost, system: KeyPlatform, grants: &Grants) -> StartDecision {
        register_at_start(&host.stored(), system, grants, &AtStart(host))
    }

    #[test]
    fn a_set_up_app_registers_its_shortcuts_at_the_start_without_the_page() {
        for system in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
            let host = set_up(FakeHost::new(KeyboardImplementation::Tauri));
            // No command of the frontend runs in this test.
            start_the_app(&host, system, &EVERYTHING);
            let lines = host.lines();
            assert_eq!(
                lines.first().map(String::as_str),
                Some("prepare input"),
                "{system:?}: {lines:#?}"
            );
            assert_eq!(
                starting_with(&lines, "tauri: register").len(),
                host.start_ids().len(),
                "{system:?}: {lines:#?}"
            );
            assert_eq!(host.registered_ids(), host.start_ids(), "{system:?}");
            assert!(host.initialized(), "{system:?}");
        }
    }

    #[test]
    fn the_pages_calls_after_the_apps_start_change_nothing_and_report_no_error() {
        let host = set_up(FakeHost::new(KeyboardImplementation::HandyKeys));
        start_the_app(&host, KeyPlatform::Macos, &EVERYTHING);
        let after_start = host.lines();
        assert_eq!(
            starting_with(&after_start, "handy_keys: register").len(),
            host.start_ids().len(),
            "{after_start:#?}"
        );
        // What the commands `initialize_enigo` and `initialize_shortcuts`
        // run when the page calls them.
        assert_eq!(host.prepare_input(), Ok(()));
        assert!(!initialize(&host));
        // Only the page's question about the key presses reached the app,
        // which answers it by itself (`initialize_enigo`).
        assert_eq!(
            host.lines()[after_start.len()..],
            ["prepare input".to_string()]
        );
    }

    #[test]
    fn before_onboarding_the_start_registers_nothing_and_the_pages_call_does_as_before() {
        let host = FakeHost::new(KeyboardImplementation::Tauri);
        let decision = start_the_app(&host, KeyPlatform::Macos, &EVERYTHING);
        assert_eq!(decision, StartDecision::LeaveToThePage(Missing::Onboarding));
        assert!(host.lines().is_empty(), "{:#?}", host.lines());
        assert!(!host.initialized());
        // Onboarding's call, once the user got to the permissions.
        assert!(initialize(&host));
        assert_eq!(host.registered_ids(), host.start_ids());
    }

    #[test]
    fn without_the_microphone_the_start_registers_nothing_and_the_page_still_can() {
        for system in [KeyPlatform::Macos, KeyPlatform::Windows] {
            let host = set_up(FakeHost::new(KeyboardImplementation::Tauri));
            let grants = Grants {
                accessibility: true,
                microphone: false,
            };
            let decision = start_the_app(&host, system, &grants);
            assert_eq!(
                decision,
                StartDecision::LeaveToThePage(Missing::Microphone),
                "{system:?}"
            );
            assert!(host.lines().is_empty(), "{system:?}: {:#?}", host.lines());
            assert!(initialize(&host), "{system:?}");
            assert_eq!(host.registered_ids(), host.start_ids(), "{system:?}");
        }
    }

    /// Started without Accessibility, handy-keys fails and the app stores
    /// Tauri as its backend for good ([`start`]); the app's start must not
    /// get there by itself.
    #[test]
    fn without_accessibility_the_start_leaves_handy_keys_alone() {
        let mut host = set_up(FakeHost::new(KeyboardImplementation::HandyKeys));
        host.handy_keys_fails = Some("no event tap".into());
        let grants = Grants {
            accessibility: false,
            microphone: true,
        };
        let decision = start_the_app(&host, KeyPlatform::Macos, &grants);
        assert_eq!(
            decision,
            StartDecision::LeaveToThePage(Missing::Accessibility)
        );
        assert!(host.lines().is_empty(), "{:#?}", host.lines());
        assert_eq!(
            host.stored().keyboard_implementation,
            KeyboardImplementation::HandyKeys
        );
    }

    // ---- switching ----

    #[test]
    fn switching_to_the_backend_in_use_changes_nothing() {
        let host = FakeHost::new(KeyboardImplementation::Tauri);
        let result = switch(&host, "tauri").expect("switched");
        assert!(result.success);
        assert!(result.reset_bindings.is_empty());
        assert!(host.lines().is_empty(), "{:#?}", host.lines());
    }

    #[test]
    fn switching_to_tauri_moves_the_shortcuts_and_resets_what_tauri_cannot_register() {
        let host = FakeHost::new(KeyboardImplementation::HandyKeys)
            .with_start_key("fn+space")
            .having_registered(&[
                binding("start_key:start", "fn+space"),
                binding("cycle_profile", "ctrl+shift+l"),
            ]);
        let result = switch(&host, "tauri").expect("switched");
        let lines = host.lines();

        // The old backend gives up what it had registered.
        let unregistered = at(&lines, "handy_keys: unregister start_key:start fn+space");
        at(&lines, "handy_keys: unregister cycle_profile ctrl+shift+l");
        // Then the new one is stored, the Carbon shadows go, and it registers.
        let stored = at(&lines, "write tauri");
        let fallback = at(&lines, "reconcile fallback");
        let transcribe = at(
            &lines,
            &format!("tauri: register start_key:start {}", factory_start()),
        );
        assert!(unregistered < stored && stored < fallback && fallback < transcribe);
        assert_eq!(
            starting_with(&lines, "tauri: register").len(),
            host.start_ids().len()
        );
        // The reset is stored after registering.
        let last_register = lines
            .iter()
            .rposition(|l| l.starts_with("tauri: register"))
            .unwrap();
        assert!(last_at(&lines, "write tauri") > last_register, "{lines:#?}");
        assert_eq!(host.stored().start_keys[0].shortcut, factory_start());
        assert_eq!(result.reset_bindings, ["start_key:start"]);
        assert!(result.success);
        assert_eq!(host.registered_ids(), host.start_ids());
        // Then the profile's shortcuts and the fallback again.
        let n = lines.len();
        assert_eq!(
            lines[n - 2..],
            [
                "follow profile".to_string(),
                "reconcile fallback".to_string()
            ]
        );
    }

    /// A workflow the person changed keeps its keys: none goes back to the
    /// factory's, and the switch says which one does nothing now.
    #[test]
    fn switching_says_which_keys_of_a_changed_workflow_the_new_backend_cannot_register() {
        use danywhere_core::workflow::{edit::Edit, stored};
        let host = FakeHost::new(KeyboardImplementation::HandyKeys).with_start_key("ctrl_left+f11");
        let platform = KeyPlatform::current();
        host.update_settings(&mut |settings| {
            settings.default_values = Some(danywhere_core::profiles::ProfileValues::from_settings(
                settings,
            ));
            danywhere_core::profiles::ensure_profiles(settings);
            stored::settle(settings, platform, None);
            let edit = Edit::SetHoldMs { ms: 700 };
            stored::edit_layer(settings, "default", &edit, platform).expect("changed");
        });
        let result = switch(&host, "tauri").expect("switched");
        assert_eq!(result.reset_bindings, Vec::<String>::new());
        assert_eq!(result.keys_lost, ["ctrl_left+f11"]);
        assert_eq!(host.stored().start_keys[0].shortcut, "ctrl_left+f11");
        let back = switch(&host, "handy_keys").expect("switched back");
        assert_eq!(back.keys_lost, Vec::<String>::new());
    }

    #[test]
    fn a_shortcut_the_new_backend_refuses_is_not_noted_and_the_switch_succeeds() {
        let mut host = FakeHost::new(KeyboardImplementation::HandyKeys);
        host.refuse
            .push((KeyboardImplementation::Tauri, "cycle_profile".to_string()));
        let result = switch(&host, "tauri").expect("switched");
        assert!(result.success);
        assert!(host
            .lines()
            .iter()
            .any(|l| l.starts_with("tauri: register cycle_profile")));
        assert!(!host.registered_ids().contains(&"cycle_profile".to_string()));
        assert!(host
            .registered_ids()
            .contains(&"start_key:start".to_string()));
    }

    /// Review of 2026-12-05, no. 33: the reset of a shortcut the new backend
    /// can't register stores only that shortcut; what another writer stored
    /// meanwhile (here the model manager's choice of a model) stays.
    #[test]
    fn a_switch_that_resets_a_shortcut_keeps_what_another_writer_stored_meanwhile() {
        let host = FakeHost::new(KeyboardImplementation::HandyKeys)
            .with_start_key("fn+space")
            .changed_while_registering(|settings| {
                settings.selected_model = "parakeet-tdt-0.6b-v3".to_string()
            });
        let result = switch(&host, "tauri").expect("switched");
        assert_eq!(result.reset_bindings, ["start_key:start"]);
        let stored = host.stored();
        assert_eq!(
            stored.selected_model, "parakeet-tdt-0.6b-v3",
            "the other writer's change is gone"
        );
        assert_eq!(stored.start_keys[0].shortcut, factory_start(), "reset");
        assert_eq!(
            stored.keyboard_implementation,
            KeyboardImplementation::Tauri
        );
    }

    /// The reset is planned on the settings read before registering: a
    /// shortcut changed meanwhile keeps its new combination and is not
    /// reported as reset.
    #[test]
    fn a_switch_keeps_a_shortcut_changed_while_it_registered() {
        let host = FakeHost::new(KeyboardImplementation::HandyKeys)
            .with_start_key("fn+space")
            .changed_while_registering(|settings| {
                settings.start_keys[0].shortcut = "ctrl+alt+space".to_string()
            });
        let result = switch(&host, "tauri").expect("switched");
        assert_eq!(host.stored().start_keys[0].shortcut, "ctrl+alt+space");
        assert!(
            result.reset_bindings.is_empty(),
            "{:?}",
            result.reset_bindings
        );
    }

    #[test]
    fn switching_to_handy_keys_starts_it_and_it_registers_the_start_shortcuts() {
        let host = FakeHost::new(KeyboardImplementation::Tauri)
            .having_registered(&[binding("transcribe", "ctrl+space")]);
        let result = switch(&host, "handy_keys").expect("switched");
        let lines = host.lines();
        let stored = at(&lines, "write handy_keys");
        let started = at(&lines, "handy_keys: start");
        assert!(at(&lines, "tauri: unregister transcribe ctrl+space") < stored);
        assert!(stored < started);
        // No fallback pass before the start: that one is for Tauri.
        assert!(!lines[..started].contains(&"reconcile fallback".to_string()));
        assert_eq!(
            starting_with(&lines, "handy_keys: register").len(),
            host.start_ids().len()
        );
        assert_eq!(host.registered_ids(), host.start_ids());
        // Registered during the start: the profile's, the fallback.
        let n = lines.len();
        assert_eq!(
            lines[n - 2..],
            [
                "follow profile".to_string(),
                "reconcile fallback".to_string()
            ]
        );
        assert!(result.success);
        assert!(result.reset_bindings.is_empty());
    }

    #[test]
    fn when_handy_keys_cannot_start_the_switch_goes_back_to_tauri_and_fails() {
        let mut host = FakeHost::new(KeyboardImplementation::Tauri)
            .having_registered(&[binding("transcribe", "ctrl+space")]);
        host.handy_keys_fails = Some("no event tap".into());
        let result = switch(&host, "handy_keys");
        assert_eq!(
            result.err().map(|failure| failure.message),
            Some("Failed to initialize HandyKeys: no event tap. Reverted to Tauri.".to_string())
        );
        let lines = host.lines();
        let failed = at(&lines, "handy_keys: start failed");
        let back = at(&lines, "write tauri");
        let fallback = at(&lines, "reconcile fallback");
        assert!(at(&lines, "write handy_keys") < failed);
        assert!(failed < back && back < fallback);
        let registers = starting_with(&lines, "tauri: register");
        assert_eq!(registers.len(), host.start_ids().len(), "{lines:#?}");
        assert!(at(&lines, registers[0]) > fallback);
        assert_eq!(
            host.stored().keyboard_implementation,
            KeyboardImplementation::Tauri
        );
        assert_eq!(host.registered_ids(), host.start_ids());
        assert!(!lines.contains(&"follow profile".to_string()), "{lines:#?}");
    }

    #[test]
    fn switching_to_handy_keys_while_it_runs_registers_like_any_backend() {
        let host = FakeHost::new(KeyboardImplementation::Tauri);
        *host.handy_keys_running.lock().unwrap() = true;
        let result = switch(&host, "handy_keys").expect("switched");
        let lines = host.lines();
        assert!(
            !lines.contains(&"handy_keys: start".to_string()),
            "{lines:#?}"
        );
        assert_eq!(
            starting_with(&lines, "handy_keys: register").len(),
            host.start_ids().len()
        );
        assert!(result.reset_bindings.is_empty());
    }

    #[test]
    fn switching_to_none_unregisters_everything_and_registers_nothing() {
        let host = FakeHost::new(KeyboardImplementation::Tauri).having_registered(&[
            binding("transcribe", "ctrl+space"),
            binding("cycle_profile", "ctrl+shift+l"),
        ]);
        let result = switch(&host, "none").expect("switched");
        let lines = host.lines();
        at(&lines, "tauri: unregister transcribe ctrl+space");
        at(&lines, "tauri: unregister cycle_profile ctrl+shift+l");
        at(&lines, "write none");
        assert!(starting_with(&lines, "none:").is_empty(), "{lines:#?}");
        assert!(starting_with(&lines, "note").is_empty(), "{lines:#?}");
        assert!(host.registered_ids().is_empty());
        assert_eq!(
            host.stored().keyboard_implementation,
            KeyboardImplementation::None
        );
        assert!(result.success);
        assert!(result.reset_bindings.is_empty());
    }

    #[test]
    fn an_unknown_name_switches_to_tauri() {
        let host = FakeHost::new(KeyboardImplementation::HandyKeys);
        switch(&host, "qwerty").expect("switched");
        assert_eq!(
            host.stored().keyboard_implementation,
            KeyboardImplementation::Tauri
        );
    }

    // ---- the cancel shortcut ----

    fn cancel() -> ShortcutBinding {
        binding("cancel", "escape")
    }

    #[test]
    fn the_cancel_shortcut_is_registered_when_a_recording_wants_it() {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::HandyKeys, &log);
        let mut registered = false;
        reconcile_cancel(&backend, &cancel(), true, &mut registered);
        assert!(registered);
        assert_eq!(log.lines(), ["handy_keys: register cancel escape"]);
    }

    /// DanyWhere: Escape given up on (handy-keys' thread didn't answer in
    /// time) is tried once more at once, so the recording has it.
    #[test]
    fn a_cancel_registration_given_up_on_is_tried_once_more() {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::HandyKeys, &log)
            .giving_up_once_on("cancel");
        let mut registered = false;
        reconcile_cancel(&backend, &cancel(), true, &mut registered);
        assert!(registered);
        assert_eq!(
            log.lines(),
            [
                "handy_keys: register cancel escape",
                "handy_keys: register cancel escape"
            ]
        );
    }

    #[test]
    fn a_refused_cancel_registration_is_tried_again_on_the_next_pass() {
        let log = CallLog::default();
        let refusing =
            RecordingBackend::new(KeyboardImplementation::Tauri, &log).refusing_register("cancel");
        let mut registered = false;
        reconcile_cancel(&refusing, &cancel(), true, &mut registered);
        assert!(!registered);
        let taking = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
        reconcile_cancel(&taking, &cancel(), true, &mut registered);
        assert!(registered);
        assert_eq!(
            log.lines(),
            [
                "tauri: register cancel escape",
                "tauri: register cancel escape"
            ]
        );
    }

    #[test]
    fn the_cancel_shortcut_is_unregistered_when_no_longer_wanted_and_kept_if_that_fails() {
        let log = CallLog::default();
        let refusing = RecordingBackend::new(KeyboardImplementation::Tauri, &log)
            .refusing_unregister("cancel");
        let mut registered = true;
        reconcile_cancel(&refusing, &cancel(), false, &mut registered);
        assert!(registered, "still registered after a refusal");
        let taking = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
        reconcile_cancel(&taking, &cancel(), false, &mut registered);
        assert!(!registered);
        assert_eq!(
            log.lines(),
            [
                "tauri: unregister cancel escape",
                "tauri: unregister cancel escape"
            ]
        );
    }

    #[test]
    fn nothing_happens_while_the_cancel_shortcut_is_as_wanted() {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
        for state in [false, true] {
            let mut registered = state;
            reconcile_cancel(&backend, &cancel(), state, &mut registered);
            assert_eq!(registered, state);
        }
        assert!(log.lines().is_empty());
    }

    #[test]
    fn with_no_backend_the_cancel_shortcut_counts_as_registered() {
        let mut registered = false;
        reconcile_cancel(&NoShortcuts, &cancel(), true, &mut registered);
        assert!(registered);
        reconcile_cancel(&NoShortcuts, &cancel(), false, &mut registered);
        assert!(!registered);
    }
}
