//! DanyWhere: the shortcut backends behind one trait (test redesign, strand
//! C1, 2026-11-22).
//!
//! handy-keys (`handy_keys`), Tauri's global-shortcut plugin (`tauri_impl`)
//! and "None" (no built-in shortcuts) each implement [`ShortcutBackend`];
//! [`for_implementation`] picks one by `KeyboardImplementation`, the only
//! place that does. Registering several shortcuts goes through
//! [`register_all`] and unregistering them through [`unregister_all`], so
//! the loops and the logic around them run in tests with a recording fake
//! ([`fake::RecordingBackend`]) instead of the app.

use tauri::AppHandle;

use danywhere_core::settings;
use danywhere_core::settings::{AppSettings, KeyboardImplementation, ShortcutBinding};
use danywhere_core::workflow::decide::said_id;
use danywhere_core::workflow::registration::by_state::How;

/// A way of registering global shortcuts. Each backend holds what it needs
/// to reach the system (the `AppHandle`), so callers need nothing else.
pub(crate) trait ShortcutBackend: Send + Sync {
    /// Which setting selects this backend.
    fn implementation(&self) -> KeyboardImplementation;
    /// Registers `binding.current_binding` for `binding.id`.
    fn register(&self, binding: &ShortcutBinding) -> Result<(), String>;
    /// [`ShortcutBackend::register`], held back from the app in front or not
    /// as `how` says. A backend that can hold no key back takes each at once
    /// (the default).
    fn register_as(&self, binding: &ShortcutBinding, _how: How) -> Result<(), String> {
        self.register(binding)
    }
    /// Unregisters `binding`. Where the system may still hold the key a
    /// moment after (X11), [`ShortcutBackend::let_go`] after the last of
    /// several makes it let go of them all.
    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String>;
    /// DanyWhere: [`ShortcutBackend::unregister`], saying whether `binding`
    /// is off now or only on its way, its backend having given up waiting
    /// for it (handy-keys' thread busy): until it is carried out, the
    /// backend may still report a press or a release of it. Off now where
    /// the backend can't tell (the default).
    fn unregister_noting(&self, binding: &ShortcutBinding) -> Result<Unregistered, String> {
        self.unregister(binding).map(|()| Unregistered::Off)
    }
    /// DanyWhere: makes the system let go of the keys of every shortcut
    /// unregistered before, `last` being the last of them, before it
    /// returns; nothing where unregistering already does (the default).
    fn let_go(&self, _last: &ShortcutBinding) {}
    /// Whether this backend can register the key combination `raw`; the
    /// backend's own rule (`validate_shortcut_for_implementation`).
    fn validate(&self, raw: &str) -> Result<(), String> {
        super::validate_shortcut_for_implementation(raw, self.implementation())
    }
}

/// DanyWhere: what an unregistration did ([`ShortcutBackend::unregister_noting`]).
pub(crate) enum Unregistered {
    /// The shortcut is off: its backend reports nothing of it any more.
    Off,
    /// The backend gave up waiting for it, and it is on its way: what this
    /// is handed runs once the backend carried it out, after everything
    /// it reported of the shortcut before.
    OnItsWay(danywhere_core::own_keys::WhenOff),
}

/// "None": no built-in shortcuts; DanyWhere is triggered by CLI flags or
/// signals. It registers nothing and accepts every key combination.
pub(crate) struct NoShortcuts;

impl ShortcutBackend for NoShortcuts {
    fn implementation(&self) -> KeyboardImplementation {
        KeyboardImplementation::None
    }

    fn register(&self, _binding: &ShortcutBinding) -> Result<(), String> {
        Ok(())
    }

    fn unregister(&self, _binding: &ShortcutBinding) -> Result<(), String> {
        Ok(())
    }
}

/// The backend `implementation` selects.
pub(crate) fn for_implementation(
    app: &AppHandle,
    implementation: KeyboardImplementation,
) -> Box<dyn ShortcutBackend> {
    let backend: Box<dyn ShortcutBackend> = match implementation {
        // DanyWhere: a debug build's door plays handy-keys in memory
        // (`door::memory`).
        #[cfg(debug_assertions)]
        KeyboardImplementation::HandyKeys if super::door::memory_open(app) => {
            Box::new(super::door::MemoryBackend::new(app))
        }
        KeyboardImplementation::Tauri => Box::new(super::tauri_impl::TauriBackend::new(app)),
        KeyboardImplementation::HandyKeys => {
            Box::new(super::handy_keys::HandyKeysBackend::new(app))
        }
        KeyboardImplementation::None => Box::new(NoShortcuts),
    };
    // DanyWhere: the keys handy-keys takes are only on loan (`lease`).
    let backend = super::lease::wrap(app, backend);
    // DanyWhere: a debug build's door follows what is registered
    // (`door`); without the door, the backend as it is.
    #[cfg(debug_assertions)]
    let backend = super::door::wrap(app, backend);
    backend
}

/// The backend the stored settings select now.
pub(crate) fn active(app: &AppHandle) -> Box<dyn ShortcutBackend> {
    for_implementation(
        app,
        crate::settings_store::get_settings(app).keyboard_implementation,
    )
}

/// What [`register_all`] did: the bindings the backend took, and those it
/// refused, with its error.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct RegisterReport {
    pub registered: Vec<ShortcutBinding>,
    pub failed: Vec<(ShortcutBinding, String)>,
}

/// The one registration loop: registers each of `bindings` with `backend`,
/// in order, and goes on after a refusal; `on_failure` logs a refusal right
/// when it happens (each caller has its own line). The "None" backend
/// registers nothing, so nothing counts as registered with it.
pub(crate) fn register_all(
    backend: &dyn ShortcutBackend,
    bindings: &[ShortcutBinding],
    on_failure: impl FnMut(&ShortcutBinding, &str),
) -> RegisterReport {
    register_all_as(backend, bindings, |_| How::ByName, on_failure)
}

/// [`register_all`], each binding as `how` says.
pub(crate) fn register_all_as(
    backend: &dyn ShortcutBackend,
    bindings: &[ShortcutBinding],
    how: impl Fn(&ShortcutBinding) -> How,
    mut on_failure: impl FnMut(&ShortcutBinding, &str),
) -> RegisterReport {
    let mut report = RegisterReport::default();
    if backend.implementation() == KeyboardImplementation::None {
        return report;
    }
    for binding in bindings {
        match register_once_more_if_given_up(backend, binding, how(binding)) {
            Ok(()) => report.registered.push(binding.clone()),
            Err(err) => {
                on_failure(binding, &err);
                report.failed.push((binding.clone(), err));
            }
        }
    }
    report
}

/// DanyWhere: registers `binding` with `backend`, and once more at once
/// where the first was given up on (handy-keys' thread didn't answer in
/// time, `handy_keys::gave_up`), so the shortcut isn't missing until the
/// next pass, which may come only with another application in front. A
/// refusal isn't tried again.
pub(crate) fn register_once_more_if_given_up(
    backend: &dyn ShortcutBackend,
    binding: &ShortcutBinding,
    how: How,
) -> Result<(), String> {
    match backend.register_as(binding, how) {
        Err(e) if super::handy_keys::gave_up(&e) => {
            log::warn!("{}: {e}; trying once more", said_id(&binding.id));
            backend.register_as(binding, how)
        }
        result => result,
    }
}

/// Unregisters each of `bindings` with `backend`, in order, and goes on
/// after a refusal; `on_failure` logs it. Then has the system let go of
/// them all at once ([`ShortcutBackend::let_go`]).
pub(crate) fn unregister_all(
    backend: &dyn ShortcutBackend,
    bindings: &[ShortcutBinding],
    mut on_failure: impl FnMut(&ShortcutBinding, &str),
) {
    for binding in bindings {
        if let Err(err) = backend.unregister(binding) {
            on_failure(binding, &err);
        }
    }
    if let Some(last) = bindings.last() {
        backend.let_go(last);
    }
}

/// DanyWhere: whether DanyWhere registers the shortcut `id` as its own.
/// Not the profile toggle while no application is assigned, and not
/// "Paste Last Transcript" while it is the shortcut of the "Insert Last
/// Dictation" service (`insert_service::paste_last_is_service_shortcut`).
/// `service_available` is `delivery::INSERT_SERVICE_AVAILABLE`, passed in
/// so tests cover every platform. Nothing without a combination. The cancel shortcut is registered only
/// while recording, by its callers' own rule; the start and hold shortcuts
/// by theirs (`start_keys::bindings_to_register`).
pub(crate) fn registers_binding(id: &str, settings: &AppSettings, service_available: bool) -> bool {
    // DanyWhere: a shortcut without a combination ("Remove All Pieces" and
    // "End Without Inserting" out of the box) registers nothing.
    let stored = settings
        .bindings
        .get(id)
        .map(|b| b.current_binding.clone())
        .or_else(|| {
            settings::get_default_settings()
                .bindings
                .get(id)
                .map(|b| b.current_binding.clone())
        })
        .unwrap_or_default();
    if stored.trim().is_empty() && id != "cancel" {
        return false;
    }
    if id == danywhere_core::app_profiles::TOGGLE_BINDING
        && !danywhere_core::app_profiles::has_assignments(settings)
    {
        return false;
    }
    if id == danywhere_platform::insert_service::PASTE_LAST_BINDING {
        return !danywhere_platform::insert_service::paste_last_is_service_shortcut(
            danywhere_platform::accessibility::state(settings).runs_without_accessibility(),
            &stored,
            service_available,
        );
    }
    true
}

/// The shortcuts a backend registers when it starts or is switched to, by
/// id: every default binding but the cancel shortcut (registered only while
/// recording, `register_cancel_shortcut`) and those `registers_binding`
/// leaves out, with the value stored in `settings`, else the default; then
/// the start and hold shortcuts of `settings`, each combination once
/// (`start_keys::bindings_to_register`). `service_available` is
/// `delivery::INSERT_SERVICE_AVAILABLE`.
pub(crate) fn start_bindings(
    settings: &AppSettings,
    service_available: bool,
) -> Vec<ShortcutBinding> {
    let mut defaults: Vec<(String, ShortcutBinding)> = settings::get_default_settings()
        .bindings
        .into_iter()
        .collect();
    defaults.sort_by(|(a, _), (b, _)| a.cmp(b));
    let mut bindings: Vec<ShortcutBinding> = defaults
        .into_iter()
        .filter(|(id, _)| id != "cancel" && registers_binding(id, settings, service_available))
        .map(|(id, default)| settings.bindings.get(&id).cloned().unwrap_or(default))
        .collect();
    bindings.extend(danywhere_core::start_keys::bindings_to_register(
        &settings.start_keys,
        &settings.hold_keys,
    ));
    bindings
}

/// Resets each of `bindings` that `backend` can't register to its default
/// key combination, in `bindings` and in `settings` (one of the whole
/// app's shortcuts only where those keys are free in every layer, else to
/// none, `app_keys::factory_where_free`); a start or hold
/// shortcut to the factory one with its id, where there is one the backend
/// takes (`start_keys::reset_to_factory`, which leaves the lists beside a
/// workflow the person changed alone). Returns the ids reset.
pub(crate) fn reset_invalid(
    backend: &dyn ShortcutBackend,
    bindings: &mut [ShortcutBinding],
    settings: &mut AppSettings,
) -> Vec<String> {
    let defaults = settings::get_default_settings().bindings;
    let mut reset = Vec::new();
    for binding in bindings.iter_mut() {
        if danywhere_core::start_keys::is_dictation_binding(&binding.id) {
            if backend.validate(&binding.current_binding).is_err() {
                if let Some(keys) =
                    danywhere_core::start_keys::reset_to_factory(settings, &binding.id, |keys| {
                        backend.validate(keys).is_ok()
                    })
                {
                    log::info!(
                        "Shortcut '{}' ({}) is invalid for {:?}; back to {keys}.",
                        binding.id,
                        binding.current_binding,
                        backend.implementation()
                    );
                    binding.current_binding = keys.clone();
                    binding.default_binding = keys;
                    reset.push(binding.id.clone());
                }
            }
            continue;
        }
        let Some(default) = defaults.get(&binding.id) else {
            continue;
        };
        // DanyWhere: none is valid everywhere, and registers nothing.
        if binding.current_binding.trim().is_empty() {
            continue;
        }
        if let Err(e) = backend.validate(&binding.current_binding) {
            log::info!(
                "Shortcut '{}' ({}) is invalid for {:?}: {}. Resetting to default.",
                binding.id,
                binding.current_binding,
                backend.implementation(),
                e
            );
            // DanyWhere: one of the whole app's shortcuts takes its factory
            // keys only where no layer's shortcut has them (`app_keys`).
            binding.current_binding = if danywhere_core::app_keys::is_app_binding(&binding.id) {
                danywhere_core::app_keys::factory_where_free(settings, &binding.id)
            } else {
                default.current_binding.clone()
            };
            settings
                .bindings
                .insert(binding.id.clone(), binding.clone());
            reset.push(binding.id.clone());
        }
    }
    reset
}

/// A backend for tests that records every call in a shared log.
#[cfg(test)]
pub(crate) mod fake {
    use std::sync::{Arc, Mutex};

    use super::{How, ShortcutBackend};
    use danywhere_core::settings::{KeyboardImplementation, ShortcutBinding};

    /// The calls, as lines like `tauri: register transcribe ctrl+space`.
    #[derive(Clone, Default)]
    pub(crate) struct CallLog(Arc<Mutex<Vec<String>>>);

    impl CallLog {
        pub fn push(&self, line: impl Into<String>) {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(line.into());
        }

        /// The registrations and unregistrations, in order.
        pub fn lines(&self) -> Vec<String> {
            self.all()
                .into_iter()
                .filter(|line| !line.starts_with(LET_GO))
                .collect()
        }

        /// Every call, [`ShortcutBackend::let_go`] too.
        pub fn all(&self) -> Vec<String> {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        }
    }

    /// How a [`ShortcutBackend::let_go`] begins in the log.
    const LET_GO: &str = "let go";

    pub(crate) fn name(implementation: KeyboardImplementation) -> &'static str {
        match implementation {
            KeyboardImplementation::Tauri => "tauri",
            KeyboardImplementation::HandyKeys => "handy_keys",
            KeyboardImplementation::None => "none",
        }
    }

    /// Takes every binding unless told to refuse it, and checks key
    /// combinations by the rule of the backend it stands for unless told to
    /// reject one.
    #[derive(Clone)]
    pub(crate) struct RecordingBackend {
        pub implementation: KeyboardImplementation,
        pub log: CallLog,
        pub refuse_register: Vec<String>,
        pub refuse_unregister: Vec<String>,
        pub reject: Vec<String>,
        /// Ids whose next registration handy-keys' thread doesn't answer
        /// in time, once each.
        pub give_up_once: Arc<Mutex<Vec<String>>>,
    }

    impl RecordingBackend {
        pub fn new(implementation: KeyboardImplementation, log: &CallLog) -> Self {
            Self {
                implementation,
                log: log.clone(),
                refuse_register: Vec::new(),
                refuse_unregister: Vec::new(),
                reject: Vec::new(),
                give_up_once: Arc::default(),
            }
        }

        /// The next registration of `id` is given up on, as one whose
        /// answer handy-keys' thread doesn't give in time.
        pub fn giving_up_once_on(self, id: &str) -> Self {
            self.give_up_once
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(id.to_string());
            self
        }

        pub fn refusing_register(mut self, id: &str) -> Self {
            self.refuse_register.push(id.to_string());
            self
        }

        pub fn refusing_unregister(mut self, id: &str) -> Self {
            self.refuse_unregister.push(id.to_string());
            self
        }
    }

    impl ShortcutBackend for RecordingBackend {
        fn implementation(&self) -> KeyboardImplementation {
            self.implementation
        }

        fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
            self.register_as(binding, How::ByName)
        }

        fn register_as(&self, binding: &ShortcutBinding, how: How) -> Result<(), String> {
            let how = match how {
                How::HeldBack(ms) => format!(", held back for {ms} ms"),
                How::ByName | How::AtOnce => String::new(),
            };
            self.log.push(format!(
                "{}: register {} {}{how}",
                name(self.implementation),
                binding.id,
                binding.current_binding
            ));
            if self.refuse_register.contains(&binding.id) {
                return Err(format!("{} refused", binding.id));
            }
            let mut give_up = self
                .give_up_once
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(at) = give_up.iter().position(|id| *id == binding.id) {
                give_up.remove(at);
                return Err(format!(
                    "{}register {}",
                    super::super::handy_keys::NO_ANSWER,
                    binding.id
                ));
            }
            Ok(())
        }

        fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
            self.log.push(format!(
                "{}: unregister {} {}",
                name(self.implementation),
                binding.id,
                binding.current_binding
            ));
            if self.refuse_unregister.contains(&binding.id) {
                return Err(format!("{} refused", binding.id));
            }
            Ok(())
        }

        fn let_go(&self, last: &ShortcutBinding) {
            self.log.push(format!(
                "{LET_GO} ({}): after {}",
                name(self.implementation),
                last.id
            ));
        }

        fn validate(&self, raw: &str) -> Result<(), String> {
            if self.reject.iter().any(|keys| keys == raw) {
                return Err(format!("{raw} rejected"));
            }
            super::super::validate_shortcut_for_implementation(raw, self.implementation)
        }
    }

    pub(crate) fn binding(id: &str, keys: &str) -> ShortcutBinding {
        ShortcutBinding {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            default_binding: keys.to_string(),
            current_binding: keys.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::{binding, CallLog, RecordingBackend};
    use super::*;
    use danywhere_core::accessibility_choice::testing::{
        settings_without_accessibility, with_choice, with_system_trusted, STATES,
    };
    use danywhere_core::settings::{get_default_settings, PostProcessMode};

    fn ids(bindings: &[ShortcutBinding]) -> Vec<&str> {
        bindings.iter().map(|b| b.id.as_str()).collect()
    }

    #[test]
    fn the_loop_registers_every_binding_in_order_and_reports_them() {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
        let bindings = [
            binding("transcribe", "ctrl+space"),
            binding("cycle_profile", "ctrl+shift+l"),
        ];
        let mut failures = 0;
        let report = register_all(&backend, &bindings, |_, _| failures += 1);
        assert_eq!(
            log.lines(),
            [
                "tauri: register transcribe ctrl+space",
                "tauri: register cycle_profile ctrl+shift+l"
            ]
        );
        assert_eq!(ids(&report.registered), ["transcribe", "cycle_profile"]);
        assert!(report.failed.is_empty());
        assert_eq!(failures, 0);
    }

    #[test]
    fn a_refused_binding_is_reported_and_logged_and_the_rest_still_registered() {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::HandyKeys, &log)
            .refusing_register("transcribe");
        let bindings = [
            binding("transcribe", "ctrl+space"),
            binding("paste_last_transcript", "ctrl+shift+v"),
        ];
        let mut logged = Vec::new();
        let report = register_all(&backend, &bindings, |b, err| {
            logged.push(format!("{}: {err}", b.id))
        });
        assert_eq!(log.lines().len(), 2, "both were tried: {:?}", log.lines());
        assert_eq!(ids(&report.registered), ["paste_last_transcript"]);
        assert_eq!(
            report.failed,
            vec![(bindings[0].clone(), "transcribe refused".to_string())]
        );
        assert_eq!(logged, ["transcribe: transcribe refused"]);
    }

    /// DanyWhere: a registration given up on (handy-keys' thread didn't
    /// answer in time) is tried once more at once, so a start shortcut of
    /// the profile just taken isn't missing until the next pass.
    #[test]
    fn a_registration_given_up_on_is_tried_once_more() {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::HandyKeys, &log)
            .giving_up_once_on("transcribe");
        let bindings = [binding("transcribe", "ctrl+space")];
        let report = register_all(&backend, &bindings, |_, _| {});
        assert_eq!(ids(&report.registered), ["transcribe"]);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(
            log.lines(),
            [
                "handy_keys: register transcribe ctrl+space",
                "handy_keys: register transcribe ctrl+space"
            ]
        );
    }

    /// DanyWhere: once more only: a second given up on is a failure, and a
    /// refusal for another reason isn't tried again.
    #[test]
    fn a_registration_is_tried_once_more_only_when_given_up_on() {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::HandyKeys, &log)
            .refusing_register("paste_last_transcript")
            .giving_up_once_on("transcribe")
            .giving_up_once_on("transcribe");
        let bindings = [
            binding("transcribe", "ctrl+space"),
            binding("paste_last_transcript", "ctrl+shift+v"),
        ];
        let report = register_all(&backend, &bindings, |_, _| {});
        assert_eq!(
            report
                .failed
                .iter()
                .map(|(binding, _)| binding.id.as_str())
                .collect::<Vec<_>>(),
            ["transcribe", "paste_last_transcript"]
        );
        assert_eq!(log.lines().len(), 3, "{:?}", log.lines());
    }

    #[test]
    fn several_unregistered_together_are_let_go_of_once_after_the_last() {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
        let bindings = [
            binding("end_key:send", "enter"),
            binding("end_key:insert", "tab"),
            binding("end_key:copy", "ctrl+enter"),
            binding("cancel", "escape"),
        ];
        unregister_all(&backend, &bindings, |_, _| {});
        assert_eq!(
            log.all(),
            [
                "tauri: unregister end_key:send enter",
                "tauri: unregister end_key:insert tab",
                "tauri: unregister end_key:copy ctrl+enter",
                "tauri: unregister cancel escape",
                "let go (tauri): after cancel",
            ]
        );
        unregister_all(&backend, &[], |_, _| {});
        assert_eq!(log.all().len(), 5, "nothing to let go of");
    }

    #[test]
    fn unregistering_goes_on_after_a_refusal_and_logs_it() {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log)
            .refusing_unregister("transcribe");
        let bindings = [
            binding("transcribe", "ctrl+space"),
            binding("cycle_profile", "ctrl+shift+l"),
        ];
        let mut logged = Vec::new();
        unregister_all(&backend, &bindings, |b, err| {
            logged.push(format!("{}: {err}", b.id))
        });
        assert_eq!(
            log.lines(),
            [
                "tauri: unregister transcribe ctrl+space",
                "tauri: unregister cycle_profile ctrl+shift+l"
            ]
        );
        assert_eq!(logged, ["transcribe: transcribe refused"]);
    }

    #[test]
    fn with_no_backend_nothing_counts_as_registered() {
        let bindings = [binding("transcribe", "ctrl+space")];
        let mut failures = 0;
        let report = register_all(&NoShortcuts, &bindings, |_, _| failures += 1);
        assert_eq!(report, RegisterReport::default());
        assert_eq!(failures, 0);
        assert_eq!(NoShortcuts.validate("fn"), Ok(()));
    }

    #[test]
    fn the_start_bindings_leave_out_cancel_and_take_the_stored_value() {
        let mut settings = get_default_settings();
        settings
            .bindings
            .get_mut("copy_last_transcript")
            .unwrap()
            .current_binding = "f13".to_string();
        settings.start_keys[0].shortcut = "f14".to_string();
        settings.bindings.remove("cycle_profile");
        let start = start_bindings(&settings, true);
        let found = |id: &str| start.iter().find(|b| b.id == id).cloned();
        assert!(found("cancel").is_none());
        assert_eq!(
            found("copy_last_transcript").unwrap().current_binding,
            "f13"
        );
        // DanyWhere: the start shortcuts too (`start_keys`).
        assert_eq!(found("start_key:start").unwrap().current_binding, "f14");
        // Missing from the store: the default.
        assert_eq!(
            found("cycle_profile").unwrap().current_binding,
            get_default_settings().bindings["cycle_profile"].current_binding
        );
        // The same order on every start.
        assert_eq!(ids(&start), ids(&start_bindings(&settings, true)));
    }

    #[test]
    fn the_start_bindings_leave_out_what_registers_binding_leaves_out() {
        // No profile with applications post-processes either; the hold
        // shortcuts of variant b.
        let mut settings = danywhere_core::end_keys::with_variant_b_keys(get_default_settings());
        settings.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
        assert!(!danywhere_core::app_profiles::post_processing_reachable(
            &settings
        ));
        let start = start_bindings(&settings, true);
        for id in settings.bindings.keys() {
            let expected = id != "cancel" && registers_binding(id, &settings, true);
            assert_eq!(
                start.iter().any(|b| &b.id == id),
                expected,
                "{id} in the start bindings"
            );
        }
        // Every hold shortcut is taken, whatever the mode (variant b).
        assert!(start.iter().any(|b| b.id == "hold_key:hold_no_space"));
        assert!(start.iter().any(|b| b.id == "start_key:start"));
    }

    #[test]
    fn what_the_backend_cannot_register_is_reset_to_its_default() {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
        let mut settings = get_default_settings();
        settings
            .bindings
            .get_mut("copy_last_transcript")
            .unwrap()
            .current_binding = "fn+c".to_string();
        settings.start_keys[0].shortcut = "fn+space".to_string();
        settings
            .bindings
            .get_mut("cycle_profile")
            .unwrap()
            .current_binding = "ctrl+shift+k".to_string();
        let start = danywhere_core::start_keys::bindings_to_register(
            &settings.start_keys,
            &settings.hold_keys,
        );
        let mut bindings = vec![
            settings.bindings["cycle_profile"].clone(),
            settings.bindings["copy_last_transcript"].clone(),
            start[0].clone(),
        ];
        let reset = reset_invalid(&backend, &mut bindings, &mut settings);
        let defaults = get_default_settings();
        let default = defaults.bindings["copy_last_transcript"]
            .current_binding
            .clone();
        assert_eq!(reset, ["copy_last_transcript", "start_key:start"]);
        assert_eq!(bindings[1].current_binding, default);
        assert_eq!(
            settings.bindings["copy_last_transcript"].current_binding,
            default
        );
        // A start shortcut goes back to the factory one with its id.
        let factory = defaults.start_keys[0].shortcut.clone();
        assert_eq!(bindings[2].current_binding, factory);
        assert_eq!(settings.start_keys[0].shortcut, factory);
        // Valid ones stay as they are.
        assert_eq!(bindings[0].current_binding, "ctrl+shift+k");
        assert_eq!(
            settings.bindings["cycle_profile"].current_binding,
            "ctrl+shift+k"
        );
        assert!(log.lines().is_empty(), "validating registers nothing");
    }

    #[test]
    fn a_whole_apps_shortcut_goes_back_to_its_factory_keys_only_where_they_are_free() {
        use danywhere_core::app_keys::CYCLE_PROFILE_BINDING;
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
        let factory = get_default_settings().bindings[CYCLE_PROFILE_BINDING]
            .current_binding
            .clone();
        // "Switch Profile" on keys the system can't register; "Work" starts
        // with its factory keys.
        let mut settings = get_default_settings();
        danywhere_core::profiles::ensure_profiles(&mut settings);
        settings
            .bindings
            .get_mut(CYCLE_PROFILE_BINDING)
            .unwrap()
            .current_binding = "fn+l".to_string();
        settings
            .profiles
            .push(danywhere_core::profiles::profile_for_test(
                &settings,
                "profile_1795300000001",
                "Work",
                |values| {
                    values.start_keys[0].id = "start_1795307930035".to_string();
                    values.start_keys[0].shortcut = factory.clone();
                },
            ));
        let mut bindings = vec![settings.bindings[CYCLE_PROFILE_BINDING].clone()];
        let reset = reset_invalid(&backend, &mut bindings, &mut settings);
        assert_eq!(reset, [CYCLE_PROFILE_BINDING]);
        assert_eq!(bindings[0].current_binding, "");
        assert_eq!(settings.bindings[CYCLE_PROFILE_BINDING].current_binding, "");
        // Free of every layer's keys: the factory's.
        settings.profiles.clear();
        settings
            .bindings
            .get_mut(CYCLE_PROFILE_BINDING)
            .unwrap()
            .current_binding = "fn+l".to_string();
        let mut bindings = vec![settings.bindings[CYCLE_PROFILE_BINDING].clone()];
        reset_invalid(&backend, &mut bindings, &mut settings);
        assert_eq!(bindings[0].current_binding, factory);
    }

    /// The start and hold shortcuts registered with `settings`.
    fn registered_keys(settings: &AppSettings) -> Vec<String> {
        start_bindings(settings, true)
            .into_iter()
            .map(|binding| binding.id)
            .filter(|id| danywhere_core::start_keys::is_dictation_binding(id))
            .collect()
    }

    fn with_paste_last(mut settings: AppSettings, keys: &str) -> AppSettings {
        settings
            .bindings
            .get_mut("paste_last_transcript")
            .unwrap()
            .current_binding = keys.to_string();
        settings
    }

    #[test]
    fn without_accessibility_danywhere_leaves_paste_last_to_the_service() {
        let settings = with_paste_last(settings_without_accessibility(), "ctrl+shift+v");
        assert!(!registers_binding("paste_last_transcript", &settings, true));
        // The others stay DanyWhere's, the copy shortcut included once it
        // has a combination; without one it registers nothing.
        let mut settings = settings;
        settings
            .bindings
            .get_mut("copy_last_transcript")
            .unwrap()
            .current_binding = String::new();
        assert!(!registers_binding("copy_last_transcript", &settings, true));
        settings
            .bindings
            .get_mut("copy_last_transcript")
            .unwrap()
            .current_binding = "ctrl+shift+x".to_string();
        assert!(registers_binding("copy_last_transcript", &settings, true));
        assert!(registers_binding("cycle_profile", &settings, true));
    }

    #[test]
    fn paste_last_stays_registered_where_the_service_cant_take_it() {
        let settings = with_paste_last(get_default_settings(), "ctrl+shift+v");
        assert!(registers_binding("paste_last_transcript", &settings, true));
        let settings = with_paste_last(settings_without_accessibility(), "ctrl+shift+v");
        assert!(registers_binding("paste_last_transcript", &settings, false));
        let settings = with_paste_last(settings_without_accessibility(), "option+shift+v");
        assert!(registers_binding("paste_last_transcript", &settings, true));
    }

    #[test]
    fn paste_last_goes_to_the_service_when_the_user_chose_to_go_without() {
        for (skipped, trusted) in STATES {
            let settings =
                with_paste_last(with_choice(get_default_settings(), skipped), "ctrl+shift+v");
            assert_eq!(
                with_system_trusted(trusted, || registers_binding(
                    "paste_last_transcript",
                    &settings,
                    true
                )),
                !skipped,
                "skipped {skipped}, trusted {trusted}"
            );
        }
    }

    /// DanyWhere: the defaults (in use, never post-processing) and "mail"
    /// (post-processing with an instruction key) assigned to Mail, with the
    /// start and hold shortcuts of variant b.
    fn with_mail_profile() -> AppSettings {
        let mut settings = danywhere_core::end_keys::with_variant_b_keys(get_default_settings());
        settings.post_process_mode = PostProcessMode::Never;
        danywhere_core::profiles::ensure_profiles(&mut settings);
        let mut mail =
            danywhere_core::profiles::profile_for_test(&settings, "mail", "Mail", |values| {
                values.post_process_mode = PostProcessMode::WithInstructionKey;
            });
        mail.apps = vec!["com.apple.mail".to_string()];
        settings.profiles.push(mail);
        settings
    }

    #[test]
    fn the_profile_toggle_is_registered_only_while_apps_are_assigned() {
        let toggle = danywhere_core::app_profiles::TOGGLE_BINDING;
        let mut settings = with_mail_profile();
        assert!(registers_binding(toggle, &settings, true));
        danywhere_core::app_profiles::set_apps(&mut settings, "mail", Vec::new()).unwrap();
        assert!(!registers_binding(toggle, &settings, true));
    }

    /// Variant b (user, 2026-11-26): no hold shortcut post-processes of its
    /// own, so both are taken whatever the mode.
    #[test]
    fn the_start_and_hold_shortcuts_are_registered_whatever_the_mode() {
        let mut settings = danywhere_core::end_keys::with_variant_b_keys(get_default_settings());
        for mode in [
            PostProcessMode::Never,
            PostProcessMode::WithInstructionKey,
            PostProcessMode::Always,
        ] {
            settings.post_process_mode = mode;
            assert_eq!(
                registered_keys(&settings),
                ["start_key:start", "hold_key:hold_no_space"],
                "{mode:?}"
            );
        }
        let mut with_mail = with_mail_profile();
        danywhere_core::app_profiles::toggle_auto(&mut with_mail);
        assert!(registered_keys(&with_mail).contains(&"hold_key:hold_no_space".to_string()));
    }

    // DanyWhere: the shortcuts of the collected context
    // (`danywhere_core::context_keys`) register through handy-keys and
    // through Tauri's shortcuts alike, also during a recording; one
    // without a combination registers nothing and is never "reset".
    #[test]
    fn the_collected_context_shortcuts_register_through_either_implementation() {
        use danywhere_core::append_text::KeyPlatform;
        use danywhere_core::context_keys::{
            factory_add_keys, factory_remove_newest_keys, ADD_BINDING, COPY_LAST_BINDING,
            REMOVE_ALL_BINDING, REMOVE_NEWEST_BINDING,
        };
        // As on a system that reads a selection, where the three have their
        // factory combinations (`context_keys`).
        let settings = danywhere_core::settings::get_default_settings_for(
            &danywhere_core::settings::SystemFacts {
                selection_on_request: Some(true),
                ..Default::default()
            },
        );
        let platform = KeyPlatform::current();
        for implementation in [
            KeyboardImplementation::HandyKeys,
            KeyboardImplementation::Tauri,
        ] {
            let log = CallLog::default();
            let backend = RecordingBackend::new(implementation, &log);
            let mut bindings = start_bindings(&settings, true);
            let mut changed = settings.clone();
            let reset = reset_invalid(&backend, &mut bindings, &mut changed);
            for id in [
                ADD_BINDING,
                REMOVE_NEWEST_BINDING,
                REMOVE_ALL_BINDING,
                COPY_LAST_BINDING,
            ] {
                assert!(
                    !reset.iter().any(|r| r == id),
                    "{implementation:?}: {id} reset"
                );
            }
            register_all(&backend, &bindings, |_, _| {});
            let lines = log.lines();
            let name = fake::name(implementation);
            for (id, keys) in [
                (ADD_BINDING, factory_add_keys(platform)),
                (REMOVE_NEWEST_BINDING, factory_remove_newest_keys(platform)),
            ] {
                let line = format!("{name}: register {id} {keys}");
                assert!(
                    lines.contains(&line),
                    "{implementation:?}: {line} in {lines:?}"
                );
            }
            for id in [REMOVE_ALL_BINDING, COPY_LAST_BINDING] {
                assert!(
                    !lines.iter().any(|line| line.contains(&format!(" {id} "))
                        || line.ends_with(&format!(" {id}"))),
                    "{implementation:?}: {id} registered: {lines:?}"
                );
            }
            for recording in [false, true] {
                let wanted = super::super::profile_sync::desired_through(
                    &settings,
                    recording,
                    true,
                    platform,
                    implementation,
                );
                assert!(
                    wanted.contains_key(ADD_BINDING),
                    "{implementation:?} {recording}"
                );
                assert!(wanted.contains_key(REMOVE_NEWEST_BINDING));
                assert!(!wanted.contains_key(REMOVE_ALL_BINDING));
                assert!(!wanted.contains_key(COPY_LAST_BINDING));
            }
        }
        // Every shortcut of the whole app has an action: a key registered
        // without one would be taken from the application in front and do
        // nothing.
        for id in danywhere_core::app_keys::APP_BINDINGS {
            assert!(
                crate::actions::ACTION_MAP.contains_key(id),
                "{id} has an action"
            );
        }
        // Only a shortcut whose factory has no combination may be left
        // without one.
        assert!(super::super::may_have_none(REMOVE_ALL_BINDING));
        assert!(super::super::may_have_none(COPY_LAST_BINDING));
        // "Add to Context" may be without one only where it has none out
        // of the box: where no selection can be read.
        assert_eq!(
            super::super::may_have_none(ADD_BINDING),
            !danywhere_core::selection_request::reads_on_request(platform)
        );
        assert!(!super::super::may_have_none("cycle_profile"));
    }
}
