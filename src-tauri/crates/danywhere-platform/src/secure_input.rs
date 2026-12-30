//! macOS Secure Event Input detection, monitoring, and fallback.
//!
//! When any process enables secure event input (password fields, Terminal's
//! "Secure Keyboard Entry", a stuck `loginwindow`), CGEventTaps stop receiving
//! KeyDown/KeyUp events while FlagsChanged still flows. The handy-keys
//! implementation is tap-based, so keyed shortcuts (e.g. Option+Space) die
//! silently while modifier-only shortcuts keep working. See issue #1578.
//!
//! This module:
//! - polls `IsSecureEventInputEnabled()` and tracks state transitions
//! - looks up the holding process (best effort — Apple documents no reliable
//!   API; the IORegistry PID is frequently wrong or absent)
//! - while secure input is sustained, shadow-registers vulnerable *keyed*
//!   bindings through the Carbon-backed Tauri global-shortcut path, which is
//!   not affected by secure input (modifier-only bindings need no fallback)
//! - DanyWhere: registers no key that types a character without ⌃ or ⌘ (⌥
//!   isn't enough), which macOS reports to nobody meanwhile, and counts it as
//!   uncovered
//! - dynamically shadows the Cancel binding while recording, so Escape and
//!   other keyed cancellation shortcuts remain available under secure input
//! - DanyWhere: shadows the end and instruction shortcuts while recording too
//!   ([`SecureInputHost::shadows`]), so a recording ends as it always does
//! - exposes a count-only keyboard diagnostic for the debug window. Only
//!   event *kinds* are counted — key identity is never logged or returned.

use serde::Serialize;
use specta::Type;
use std::sync::Arc;

use danywhere_core::events::SecureInputStatus;
use danywhere_core::settings::{KeyboardImplementation, ShortcutBinding};

/// What the monitor needs of the app (rest R2 of strand W4b, strand W4c):
/// whether the shortcuts are set up yet, the Carbon-backed registration of
/// the Tauri plugin that the shadows go through, whatever backend is
/// active, and telling the windows and the tray. The app hands it over at
/// the start ([`init`]), so this adapter names neither the commands, nor the
/// shortcut module, nor the app's events and tray. Only macOS has a monitor.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub trait SecureInputHost: danywhere_core::settings_access::SettingsAccess + Send + Sync {
    /// Whether the app has set up its shortcuts (`initialize_shortcuts`).
    fn shortcuts_initialized(&self) -> bool;
    /// The shortcuts to have registered through Carbon now, those of the
    /// profile that applies, with the end and instruction shortcuts while
    /// `recording`; without the cancel shortcut. One of `registered`, those
    /// registered through Carbon now, whose key is down stays as it is.
    fn shadows(&self, recording: bool, registered: &[ShortcutBinding]) -> Vec<ShortcutBinding>;
    /// Registers `binding` through Carbon.
    fn register(&self, binding: &ShortcutBinding) -> Result<(), String>;
    /// Unregisters `binding` from Carbon.
    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String>;
    /// `binding`, a hot key about to be unregistered because the keys are
    /// free again, may still be held: Carbon reports its release to nobody
    /// then, and handy-keys knows nothing of its press, so it ends when its
    /// main key goes up (`main_key::MainKeyReleases::ends_with_its_key`).
    fn ends_with_its_key(&self, binding: &ShortcutBinding);
    /// Tells the windows the status ([`status`]), and whether the end
    /// shortcuts in it are a recording's that runs.
    fn publish(&self, status: SecureInputStatus, recording: bool);
    /// Has the tray show the warning as it stands now; nothing before the
    /// tray is built.
    fn refresh_tray(&self);
}

/// Whether the Carbon fallback shadows the shortcuts: Secure Input is held
/// (`sustained`), the app has set its shortcuts up, and they run through
/// handy-keys' event tap, which Secure Input silences.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn fallback_eligible(
    sustained: bool,
    shortcuts_initialized: bool,
    implementation: KeyboardImplementation,
) -> bool {
    sustained && shortcuts_initialized && implementation == KeyboardImplementation::HandyKeys
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct KeyboardDiagnosticReport {
    pub secure_input_enabled: bool,
    pub culprit_pid: Option<i32>,
    pub culprit_name: Option<String>,
    /// Counts only — key identity is deliberately never captured.
    pub key_down: u32,
    pub key_up: u32,
    pub flags_changed: u32,
    pub mouse: u32,
    pub duration_ms: u32,
}

/// The monitor's state with the app it reports to (strand A4): made once at
/// the start ([`init`]), kept by the app and handed to every call, instead
/// of being looked up in the `AppHandle`.
#[derive(Clone)]
pub struct SecureInput(Arc<imp::SecureInputState>);

/// Whether secure input is on, who holds it and whether DanyWhere warns of
/// it (always off outside macOS).
pub fn status(monitor: &SecureInput) -> SecureInputStatus {
    imp::status(&monitor.0)
}

/// Counts the key and mouse events macOS lets through for `duration_secs`
/// seconds (3 to 30, 10 when not given).
pub async fn run_diagnostic(
    duration_secs: Option<u32>,
) -> Result<KeyboardDiagnosticReport, String> {
    imp::run_diagnostic(duration_secs.unwrap_or(10).clamp(3, 30)).await
}

/// True if secure input is enabled right now (live check, macOS only).
pub fn is_enabled_now() -> bool {
    imp::is_enabled()
}

/// Record that a shortcut-recording attempt was refused because secure input
/// is active. Flips the warning state so the banner/tray explain the refusal
/// even when every registered binding is covered by the fallback.
pub fn note_recorder_blocked(monitor: &SecureInput) {
    imp::note_recorder_blocked(&monitor.0)
}

/// Register/unregister the dynamic Cancel binding through the Carbon fallback
/// while a recording and sustained Secure Input overlap.
pub fn register_cancel_fallback(monitor: &SecureInput) {
    imp::register_cancel_fallback(&monitor.0)
}

pub fn unregister_cancel_fallback(monitor: &SecureInput) {
    imp::unregister_cancel_fallback(&monitor.0)
}

/// Synchronize Carbon fallback registrations with current settings and
/// lifecycle state while preserving unchanged registrations.
pub fn reconcile_fallback(monitor: &SecureInput) {
    imp::reconcile_fallback(&monitor.0)
}

/// DanyWhere: whether the fallback holds shortcuts as Carbon hot keys now,
/// which take a key whatever its mark (`own_keys`). They stay registered
/// after Secure Input ends until the monitor's next look, up to a second.
pub fn holds_hot_keys(monitor: &SecureInput) -> bool {
    imp::holds_hot_keys(&monitor.0)
}

/// DanyWhere: takes off the Carbon hot keys whose combination `hears`, for
/// the moment of a key of DanyWhere's (`own_keys::StepAside`);
/// [`reconcile_fallback`] puts back what is wanted then. Whether one was
/// there to take off; an error names the first that couldn't be taken off,
/// and those before it are off.
pub fn take_off_hot_keys(
    monitor: &SecureInput,
    hears: &dyn Fn(&str) -> bool,
) -> Result<bool, String> {
    imp::take_off_hot_keys(&monitor.0, hears)
}

/// DanyWhere: whether a Carbon hot key held now `hears` a key of
/// DanyWhere's, without taking it off, asked where nothing can be taken
/// off (the main thread): never waiting for a lock; `None` while the
/// fallback is being changed.
pub fn hot_keys_lie_on(monitor: &SecureInput, hears: &dyn Fn(&str) -> bool) -> Option<bool> {
    imp::hot_keys_lie_on(&monitor.0, hears)
}

/// The monitor's state, its monitor started. On non-macOS platforms the
/// state exists but the monitor never runs and everything reports disabled.
/// `host` is the app as the monitor needs it; the app keeps the result.
pub fn init(host: Box<dyn SecureInputHost>) -> SecureInput {
    let monitor = SecureInput(Arc::new(imp::SecureInputState::new(host)));
    imp::start_monitor(&monitor.0);
    monitor
}

/// Whether the tray should show the warning badge / menu entry.
///
/// Only when the user is actually impacted: a binding is degraded or dead.
/// When every affected binding is covered transparently by the fallback (or
/// none are affected), the experience is seamless and nothing is shown.
pub fn tray_warning_active(monitor: &SecureInput) -> bool {
    monitor.0.warning_active()
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use danywhere_core::settings::ShortcutBinding;
    use log::{debug, info, warn};
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    /// How often the monitor thread polls.
    const POLL_INTERVAL: Duration = Duration::from_secs(1);
    /// Secure input must be held this long before we treat it as stuck.
    /// Momentary activation (a password field gaining focus) is normal.
    const SUSTAIN_THRESHOLD: Duration = Duration::from_secs(3);

    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        // Carbon HIToolbox; Boolean is an unsigned char
        fn IsSecureEventInputEnabled() -> u8;
    }

    pub fn is_enabled() -> bool {
        unsafe { IsSecureEventInputEnabled() != 0 }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Culprit {
        pub pid: i32,
        pub name: String,
    }

    #[derive(Default)]
    struct FallbackState {
        /// Bindings shadow-registered through the Tauri/Carbon path (possibly
        /// with widened modifiers), kept so deactivation unregisters the
        /// exact strings we registered.
        registered: Vec<ShortcutBinding>,
        /// Shadowed with identical semantics
        covered: Vec<String>,
        /// Shadowed, but side-specific modifiers widened to either side
        degraded: Vec<String>,
        /// Cannot fire at all while secure input is held
        uncovered: Vec<String>,
    }

    pub struct SecureInputState {
        enabled: AtomicBool,
        sustained: AtomicBool,
        enabled_since: Mutex<Option<Instant>>,
        culprit: Mutex<Option<Culprit>>,
        fallback: Mutex<FallbackState>,
        /// Serializes fallback registration changes without requiring the
        /// fallback state lock to be held across global-shortcut plugin calls.
        fallback_operation: Mutex<()>,
        /// DanyWhere: a reconciliation was asked for while another held
        /// [`Self::fallback_operation`]; whoever holds it runs one more
        /// before it lets go ([`reconcile_fallback`]), so nobody waits for
        /// a holder whose plugin calls may wait for the main thread.
        reconcile_again: AtomicBool,
        recorder_blocked: AtomicBool,
        cancel_requested: AtomicBool,
        monitor_started: AtomicBool,
        /// Who holds Secure Input ([`lookup_culprit`], a test's answer).
        lookup: fn() -> Option<Culprit>,
        /// The app, as the monitor needs it.
        host: Box<dyn SecureInputHost>,
    }

    impl SecureInputState {
        pub fn new(host: Box<dyn SecureInputHost>) -> Self {
            Self {
                host,
                lookup: lookup_culprit,
                enabled: AtomicBool::new(false),
                sustained: AtomicBool::new(false),
                enabled_since: Mutex::new(None),
                culprit: Mutex::new(None),
                fallback: Mutex::new(FallbackState::default()),
                fallback_operation: Mutex::new(()),
                reconcile_again: AtomicBool::new(false),
                recorder_blocked: AtomicBool::new(false),
                cancel_requested: AtomicBool::new(false),
                monitor_started: AtomicBool::new(false),
            }
        }

        /// Another app holds Secure Input, for longer than a moment.
        #[cfg(test)]
        pub fn hold_for_test(&self) {
            self.sustained.store(true, Ordering::SeqCst);
        }

        /// `lookup` says who holds Secure Input.
        #[cfg(test)]
        pub fn held_by_for_test(&mut self, lookup: fn() -> Option<Culprit>) {
            self.lookup = lookup;
        }

        /// Secure Input ended, and the monitor hasn't looked yet.
        #[cfg(test)]
        pub fn release_for_test(&self) {
            self.sustained.store(false, Ordering::SeqCst);
        }

        /// A recording runs, or no longer does.
        #[cfg(test)]
        pub fn record_for_test(&self, recording: bool) {
            self.cancel_requested.store(recording, Ordering::SeqCst);
        }

        pub fn is_sustained(&self) -> bool {
            self.sustained.load(Ordering::SeqCst)
        }

        /// User-visible impact exists: some binding is degraded or dead, or
        /// the user ran into the blocked shortcut recorder.
        pub fn warning_active(&self) -> bool {
            if self.recorder_blocked.load(Ordering::SeqCst) {
                return true;
            }
            if !self.is_sustained() {
                return false;
            }
            let fallback = self.fallback.lock().unwrap();
            !fallback.degraded.is_empty() || !fallback.uncovered.is_empty()
        }
    }

    /// Best-effort culprit lookup via the IORegistry session property.
    /// Apple documents no reliable API for this; the PID may be missing
    /// (an app quit while holding secure input) or point at the wrong
    /// process (often the responsible parent, or `loginwindow`).
    fn lookup_culprit() -> Option<Culprit> {
        let out = Command::new("ioreg")
            .args(["-l", "-w", "0"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let pid: i32 = text
            .lines()
            .find_map(|l| l.split("\"kCGSSessionSecureInputPID\"=").nth(1))?
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse()
            .ok()?;

        // `ps -o comm=` returns the full executable path; show just the
        // binary name ("Terminal", not ".../Terminal.app/Contents/MacOS/Terminal")
        let name = Command::new("ps")
            .args(["-o", "comm=", "-p", &pid.to_string()])
            .output()
            .ok()
            .and_then(|o| {
                let raw = String::from_utf8_lossy(&o.stdout);
                let trimmed = raw.trim();
                (!trimmed.is_empty())
                    .then(|| trimmed.rsplit('/').next().unwrap_or(trimmed).to_string())
            })
            .unwrap_or_else(|| danywhere_core::key_lock::GONE_HOLDER.to_string());

        Some(Culprit { pid, name })
    }

    pub fn status(state: &Arc<SecureInputState>) -> SecureInputStatus {
        let enabled = is_enabled();

        // Culprit discovery shells out to ioreg and is intentionally performed
        // only by the monitor (or the blocking diagnostic), never by this
        // synchronous Tauri command.
        let culprit = state.culprit.lock().unwrap().clone();
        let fallback = state.fallback.lock().unwrap();
        SecureInputStatus {
            enabled,
            sustained: state.sustained.load(Ordering::SeqCst),
            culprit_pid: culprit.as_ref().map(|c| c.pid),
            culprit_name: culprit.map(|c| c.name),
            fallback_active: !fallback.registered.is_empty(),
            covered_bindings: fallback.covered.clone(),
            degraded_bindings: fallback.degraded.clone(),
            uncovered_bindings: fallback.uncovered.clone(),
            recorder_blocked: state.recorder_blocked.load(Ordering::SeqCst),
        }
    }

    pub fn note_recorder_blocked(state: &Arc<SecureInputState>) {
        if !state.recorder_blocked.swap(true, Ordering::SeqCst) {
            warn!("SecureInput: shortcut recording attempt blocked — surfacing warning");
            refresh_tray(state);
            emit_status(state);
        }
    }

    fn emit_status(state: &Arc<SecureInputState>) {
        let recording = state.cancel_requested.load(Ordering::SeqCst);
        state.host.publish(status(state), recording);
    }

    /// Asks again who holds Secure Input, at the start of a recording, and
    /// tells the windows when it is another app than at the lock's start.
    pub fn refresh_culprit(state: &Arc<SecureInputState>) {
        if !state.is_sustained() {
            return;
        }
        let culprit = (state.lookup)();
        {
            let mut known = state.culprit.lock().unwrap();
            if *known == culprit {
                return;
            }
            known.clone_from(&culprit);
        }
        debug!("SecureInput is held by {culprit:?} now");
        // DanyWhere: told by a reconciliation, which tells the status once
        // it let go of the operation mutex, not amid one, whose lists are
        // empty for a moment; one under way runs it for us, so nothing
        // waits for a holder that may wait for the main thread.
        reconcile_fallback(state);
    }

    fn refresh_tray(state: &Arc<SecureInputState>) {
        // No-op before the tray is built; otherwise a diffed, coalesced,
        // main-thread apply that never blocks this thread.
        state.host.refresh_tray();
    }

    pub fn start_monitor(state: &Arc<SecureInputState>) {
        if state.monitor_started.swap(true, Ordering::SeqCst) {
            return;
        }

        let state = state.clone();
        std::thread::spawn(move || {
            info!("secure-input monitor started");
            loop {
                std::thread::sleep(POLL_INTERVAL);
                let now_enabled = is_enabled();
                let was_enabled = state.enabled.swap(now_enabled, Ordering::SeqCst);

                if now_enabled && !was_enabled {
                    let culprit = (state.lookup)();
                    match &culprit {
                        Some(c) => {
                            info!("SecureInput ENABLED (held by pid {} '{}')", c.pid, c.name)
                        }
                        None => info!("SecureInput ENABLED (no visible holder)"),
                    }
                    *state.enabled_since.lock().unwrap() = Some(Instant::now());
                    *state.culprit.lock().unwrap() = culprit;
                }

                if !now_enabled {
                    // Clear recorder impact on every disabled sample. A short
                    // Secure Input episode can otherwise occur entirely
                    // between polls and leave this flag latched indefinitely.
                    let was_blocked = state.recorder_blocked.swap(false, Ordering::SeqCst);
                    if was_enabled {
                        info!("SecureInput DISABLED");
                        *state.enabled_since.lock().unwrap() = None;
                        *state.culprit.lock().unwrap() = None;
                    }

                    if state.sustained.swap(false, Ordering::SeqCst) {
                        reconcile_fallback(&state);
                    } else if was_enabled || was_blocked {
                        refresh_tray(&state);
                        emit_status(&state);
                    }
                    continue;
                }

                // Promote to "sustained" after the threshold.
                if !state.sustained.load(Ordering::SeqCst) {
                    let held_long_enough = state
                        .enabled_since
                        .lock()
                        .unwrap()
                        .map(|t| t.elapsed() >= SUSTAIN_THRESHOLD)
                        .unwrap_or(false);
                    if held_long_enough {
                        warn!(
                            "SecureInput held for {}s — keyed shortcuts are blocked; activating fallback",
                            SUSTAIN_THRESHOLD.as_secs()
                        );
                        state.sustained.store(true, Ordering::SeqCst);
                        reconcile_fallback(&state);
                    }
                }
            }
        });
    }

    fn is_mouse_key(key: &handy_keys::Key) -> bool {
        key.to_string().to_lowercase().starts_with("mouse")
    }

    /// Build the Carbon-registrable equivalent of a keyed hotkey.
    ///
    /// Carbon has no concept of left/right modifiers, so side-specific
    /// modifiers widen to the whole group — returned as `degraded: true` so
    /// the UI can call out the changed matching. The fn key cannot be
    /// expressed at all (`None`).
    fn carbon_equivalent(hotkey: &handy_keys::Hotkey) -> Option<(String, bool)> {
        use handy_keys::Modifiers as M;

        if hotkey.modifiers.contains(M::FN) {
            return None;
        }

        let mut widened = M::empty();
        let mut degraded = false;
        for group in [M::CTRL, M::OPT, M::SHIFT, M::CMD] {
            if hotkey.modifiers.intersects(group) {
                widened |= group;
                if !hotkey.modifiers.contains(group) {
                    // Only one side was specified — matching gets wider
                    degraded = true;
                }
            }
        }

        let carbon_hotkey = handy_keys::Hotkey::new(widened, hotkey.key).ok()?;
        Some((carbon_hotkey.to_handy_string(), degraded))
    }

    /// Desired fallback for one binding, computed without plugin calls.
    enum ShadowPlan {
        /// Modifier-only or mouse-based; unaffected by secure input.
        Immune,
        /// Cannot be represented through Carbon, or is never reported by it
        /// while Secure Input is on.
        Uncovered,
        /// Register this shadow through Carbon.
        Shadow {
            shadow: ShortcutBinding,
            degraded: bool,
        },
    }

    fn plan_fallback_binding(id: &str, binding: &ShortcutBinding) -> ShadowPlan {
        let Ok(hotkey) = binding.current_binding.parse::<handy_keys::Hotkey>() else {
            warn!(
                "SecureInput fallback: '{}' has unparseable binding '{}', skipping",
                id, binding.current_binding
            );
            return ShadowPlan::Uncovered;
        };

        match &hotkey.key {
            None => {
                debug!(
                    "SecureInput fallback: '{}' ('{}') is modifier-only — immune, no shadow needed",
                    id, binding.current_binding
                );
                return ShadowPlan::Immune;
            }
            Some(k) if is_mouse_key(k) => {
                debug!(
                    "SecureInput fallback: '{}' ('{}') is mouse-based — immune, no shadow needed",
                    id, binding.current_binding
                );
                return ShadowPlan::Immune;
            }
            Some(_) => {}
        }

        let Some((carbon_binding, degraded)) = carbon_equivalent(&hotkey) else {
            warn!(
                "SecureInput fallback: '{}' ('{}') cannot be expressed via Carbon",
                id, binding.current_binding
            );
            return ShadowPlan::Uncovered;
        };

        // DanyWhere: registered, it would never be reported, and nobody told.
        if !danywhere_core::key_combo::rules::heard_under_secure_input(&binding.current_binding) {
            warn!(
                "SecureInput fallback: '{}' ('{}') types a character, which Carbon keeps to itself",
                id, binding.current_binding
            );
            return ShadowPlan::Uncovered;
        }

        let mut shadow = binding.clone();
        shadow.current_binding = carbon_binding;
        ShadowPlan::Shadow { shadow, degraded }
    }

    /// What is handed to Carbon for `keys`, if anything.
    #[cfg(test)]
    pub fn shadow_for_test(keys: &str) -> Option<String> {
        let hotkey: handy_keys::Hotkey = keys.parse().ok()?;
        carbon_equivalent(&hotkey).map(|(shadow, _)| shadow)
    }

    /// Registrations match only when the callback id and Carbon string match.
    fn same_shadow(a: &ShortcutBinding, b: &ShortcutBinding) -> bool {
        a.id == b.id && a.current_binding == b.current_binding
    }

    /// Reconcile fallback registrations without replacing unchanged shadows.
    /// The operation mutex serializes reconciliations; fallback state is
    /// unlocked around plugin calls to avoid lock-order inversion.
    ///
    /// Carbon sends a release only to the registration that received the press.
    /// Replacing a held push-to-talk registration loses its release. See #1999.
    ///
    /// DanyWhere: never waits for the operation mutex. Its holder may be
    /// waiting for the main thread (the plugin registers there), and the
    /// main thread asks for a reconciliation too (a changed shortcut); one
    /// asked for while another thread holds it is run by that thread before
    /// it lets go (`reconcile_again`). Each reconciliation reads the state
    /// as it is then, so one run stands for every ask before it.
    pub fn reconcile_fallback(state: &Arc<SecureInputState>) {
        loop {
            state.reconcile_again.store(true, Ordering::SeqCst);
            let operation = match state.fallback_operation.try_lock() {
                Ok(operation) => operation,
                Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => return,
            };
            while state.reconcile_again.swap(false, Ordering::SeqCst) {
                reconcile_held(state);
            }
            drop(operation);

            // The tray sync diffs against what is displayed, so this is free
            // when the warning state did not change. Lock is released first:
            // the sync reads app state and must not nest under the operation
            // mutex.
            refresh_tray(state);
            emit_status(state);
            // An ask between the last run and the unlock found it held.
            if !state.reconcile_again.load(Ordering::SeqCst) {
                return;
            }
        }
    }

    /// Runs a reconciliation asked for while the caller held the operation
    /// mutex, which it has let go of now.
    fn reconcile_if_asked(state: &Arc<SecureInputState>) {
        if state.reconcile_again.load(Ordering::SeqCst) {
            reconcile_fallback(state);
        }
    }

    /// One reconciliation, under the operation mutex.
    fn reconcile_held(state: &Arc<SecureInputState>) {
        // DanyWhere: what is registered stays in the list until Carbon let go
        // of it, so `holds_hot_keys` never says "free" while a hot key may
        // still take a key of DanyWhere's (`own_keys`).
        let previous_registered = state.fallback.lock().unwrap().registered.clone();

        let settings = danywhere_core::settings_access::read(&*state.host);
        let initialized = state.host.shortcuts_initialized();
        let eligible = fallback_eligible(
            state.is_sustained(),
            initialized,
            settings.keyboard_implementation,
        );

        let mut next = FallbackState::default();
        let mut immune = 0usize;
        let mut wanted: Vec<(String, ShortcutBinding, bool)> = Vec::new();
        if eligible {
            // DanyWhere: what the app has registered now, of the profile that
            // applies, and while recording the end and instruction shortcuts
            // too, without which only a cancel could end it (2026-12-15).
            let recording = state.cancel_requested.load(Ordering::SeqCst);
            let cancel = settings.bindings.get("cancel").filter(|_| recording);
            let all = state
                .host
                .shadows(recording, &previous_registered)
                .into_iter()
                .chain(cancel.cloned());
            for binding in all {
                let id = binding.id.clone();
                match plan_fallback_binding(&id, &binding) {
                    ShadowPlan::Immune => immune += 1,
                    ShadowPlan::Uncovered => next.uncovered.push(id),
                    ShadowPlan::Shadow { shadow, degraded } => wanted.push((id, shadow, degraded)),
                }
            }
        }

        // Preserve unchanged registrations; unregister only stale shadows.
        let (kept, stale): (Vec<ShortcutBinding>, Vec<ShortcutBinding>) =
            previous_registered.into_iter().partition(|prev| {
                wanted
                    .iter()
                    .any(|(_, shadow, _)| same_shadow(shadow, prev))
            });

        if !stale.is_empty() {
            info!(
                "SecureInput fallback reconciling: removing {} Carbon shadow(s), keeping {}",
                stale.len(),
                kept.len()
            );
        }
        // DanyWhere: and a hot key about to be registered counts from now on.
        {
            let mut fallback = state.fallback.lock().unwrap();
            for (_, shadow, _) in &wanted {
                if !fallback.registered.iter().any(|r| same_shadow(r, shadow)) {
                    fallback.registered.push(shadow.clone());
                }
            }
        }
        // The shadows are Tauri registrations (Carbon), whatever the backend.
        let carbon = &state.host;
        for binding in stale {
            if !eligible {
                carbon.ends_with_its_key(&binding);
            }
            if let Err(e) = carbon.unregister(&binding) {
                warn!(
                    "SecureInput fallback: failed to unregister '{}': {}",
                    binding.current_binding, e
                );
            }
        }

        for (id, shadow, degraded) in wanted {
            if kept.iter().any(|k| same_shadow(k, &shadow)) {
                debug!(
                    "SecureInput fallback: '{}' still registered via Carbon as '{}', left untouched",
                    id, shadow.current_binding
                );
                next.registered.push(shadow);
                if degraded {
                    next.degraded.push(id);
                } else {
                    next.covered.push(id);
                }
                continue;
            }

            match carbon.register(&shadow) {
                Ok(()) => {
                    info!(
                        "SecureInput fallback: '{}' registered via Carbon as '{}'{}",
                        id,
                        shadow.current_binding,
                        if degraded {
                            " (widened to either side)"
                        } else {
                            ""
                        }
                    );
                    next.registered.push(shadow);
                    if degraded {
                        next.degraded.push(id);
                    } else {
                        next.covered.push(id);
                    }
                }
                Err(e) => {
                    warn!(
                        "SecureInput fallback: could not cover '{}' ('{}'): {}",
                        id, shadow.current_binding, e
                    );
                    next.uncovered.push(id);
                }
            }
        }

        if eligible {
            info!(
                "SecureInput fallback active: {} covered, {} degraded, {} uncovered, {} immune (user impact: {})",
                next.covered.len(),
                next.degraded.len(),
                next.uncovered.len(),
                immune,
                !next.degraded.is_empty() || !next.uncovered.is_empty()
            );
        } else if state.is_sustained() && !initialized {
            debug!("SecureInput fallback deferred until shortcuts are initialized");
        }

        *state.fallback.lock().unwrap() = next;
    }

    pub fn holds_hot_keys(state: &Arc<SecureInputState>) -> bool {
        !state.fallback.lock().unwrap().registered.is_empty()
    }

    /// See `super::hot_keys_lie_on`. A change of the fallback holds the
    /// operation mutex and unlocks the state around the plugin's calls, so
    /// the list is only read while neither is held.
    pub fn hot_keys_lie_on(
        state: &Arc<SecureInputState>,
        hears: &dyn Fn(&str) -> bool,
    ) -> Option<bool> {
        let _operation = state.fallback_operation.try_lock().ok()?;
        let fallback = state.fallback.try_lock().ok()?;
        Some(
            fallback
                .registered
                .iter()
                .any(|binding| hears(&binding.current_binding)),
        )
    }

    /// See `super::take_off_hot_keys`. Under the operation mutex, the
    /// fallback state unlocked around the plugin's calls as in
    /// [`reconcile_fallback`]; each hot key leaves the list only once
    /// Carbon let go of it, and one that couldn't be taken off stays known.
    pub fn take_off_hot_keys(
        state: &Arc<SecureInputState>,
        hears: &dyn Fn(&str) -> bool,
    ) -> Result<bool, String> {
        let Some(operation) = operation_within(state, OPERATION_WAIT) else {
            log::error!(
                "SecureInput fallback: gave up waiting {OPERATION_WAIT:?} for a change of the \
                 hot keys to take them off for a key of DanyWhere's"
            );
            return Err("the fallback's hot keys are being changed".to_string());
        };
        let taken = take_off_held(state, hears);
        drop(operation);
        reconcile_if_asked(state);
        taken
    }

    /// DanyWhere: how long a key of DanyWhere's waits for a change of the
    /// hot keys under way, whose plugin calls may wait for the main thread.
    const OPERATION_WAIT: Duration = Duration::from_secs(1);

    /// DanyWhere: the operation mutex, waited for at most `limit`.
    fn operation_within(
        state: &SecureInputState,
        limit: Duration,
    ) -> Option<std::sync::MutexGuard<'_, ()>> {
        let until = Instant::now() + limit;
        loop {
            match state.fallback_operation.try_lock() {
                Ok(operation) => return Some(operation),
                Err(std::sync::TryLockError::Poisoned(poisoned)) => {
                    return Some(poisoned.into_inner())
                }
                Err(std::sync::TryLockError::WouldBlock) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(std::sync::TryLockError::WouldBlock) => return None,
            }
        }
    }

    fn take_off_held(
        state: &Arc<SecureInputState>,
        hears: &dyn Fn(&str) -> bool,
    ) -> Result<bool, String> {
        let off: Vec<ShortcutBinding> = state
            .fallback
            .lock()
            .unwrap()
            .registered
            .iter()
            .filter(|binding| hears(&binding.current_binding))
            .cloned()
            .collect();
        let any = !off.is_empty();
        for binding in off {
            match state.host.unregister(&binding) {
                Ok(()) => {
                    state
                        .fallback
                        .lock()
                        .unwrap()
                        .registered
                        .retain(|kept| !same_shadow(kept, &binding));
                    debug!(
                        "SecureInput fallback: '{}' off for a key of DanyWhere's",
                        binding.id
                    );
                }
                Err(e) => return Err(format!("'{}': {e}", binding.current_binding)),
            }
        }
        Ok(any)
    }

    fn schedule_reconcile(state: &Arc<SecureInputState>) {
        let state = state.clone();
        danywhere_core::runtime::spawn(async move {
            reconcile_fallback(&state);
        });
    }

    pub fn register_cancel_fallback(state: &Arc<SecureInputState>) {
        state.cancel_requested.store(true, Ordering::SeqCst);
        // Without sustained Secure Input there are no Carbon shadows to
        // update. The monitor performs reconciliation when sustained mode is
        // entered or left, so spawning here would only race the normal tray
        // state transition for every recording start.
        if state.is_sustained() {
            schedule_reconcile(state);
            // DanyWhere: the overlay names who holds it; the app that did at
            // the lock's start may have passed it on. After the shortcuts,
            // since asking macOS takes a moment.
            let state = state.clone();
            danywhere_core::runtime::spawn_blocking(move || refresh_culprit(&state));
        }
    }

    pub fn unregister_cancel_fallback(state: &Arc<SecureInputState>) {
        state.cancel_requested.store(false, Ordering::SeqCst);
        if state.is_sustained() {
            schedule_reconcile(state);
        }
    }

    /// Count-only capture test for the debug window. Opens a short-lived
    /// keyboard listener and tallies event kinds; key identity is never
    /// inspected beyond the mouse/keyboard distinction, and nothing about
    /// individual events is logged or returned.
    pub async fn run_diagnostic(duration_secs: u32) -> Result<KeyboardDiagnosticReport, String> {
        danywhere_core::runtime::spawn_blocking(move || {
            let listener = handy_keys::KeyboardListener::new()
                .map_err(|e| format!("Failed to create keyboard listener: {e}"))?;

            let enabled_at_start = is_enabled();
            let start = Instant::now();
            let deadline = start + Duration::from_secs(duration_secs as u64);
            let (mut key_down, mut key_up, mut flags_changed, mut mouse) = (0u32, 0u32, 0u32, 0u32);

            while Instant::now() < deadline {
                match listener.try_recv() {
                    Some(event) => match &event.key {
                        Some(k) if is_mouse_key(k) => mouse += 1,
                        Some(_) if event.is_key_down => key_down += 1,
                        Some(_) => key_up += 1,
                        None => flags_changed += 1,
                    },
                    None => std::thread::sleep(Duration::from_millis(10)),
                }
            }

            let enabled = enabled_at_start || is_enabled();
            let culprit = if enabled { lookup_culprit() } else { None };
            info!(
                "keyboard diagnostic: secure_input={} key_down={} key_up={} flags_changed={} mouse={}",
                enabled, key_down, key_up, flags_changed, mouse
            );

            Ok(KeyboardDiagnosticReport {
                secure_input_enabled: enabled,
                culprit_pid: culprit.as_ref().map(|c| c.pid),
                culprit_name: culprit.map(|c| c.name),
                key_down,
                key_up,
                flags_changed,
                mouse,
                duration_ms: start.elapsed().as_millis() as u32,
            })
        })
        .await
        .map_err(|e| format!("Diagnostic task failed: {e}"))?
    }
}

#[cfg(all(test, target_os = "macos"))]
mod fallback_tests {
    use super::imp::SecureInputState;
    use super::*;
    use crate::platform_host::testing::FakeHost;
    use danywhere_core::append_text::AppendKey;
    use danywhere_core::settings::{get_default_settings, SettingsFile};
    use danywhere_core::settings_access::SettingsAccess;
    use std::sync::Mutex;

    fn binding(id: &str, keys: &str) -> ShortcutBinding {
        ShortcutBinding {
            id: id.to_string(),
            name: String::new(),
            description: String::new(),
            default_binding: keys.to_string(),
            current_binding: keys.to_string(),
        }
    }

    /// What the windows were told: who holds Secure Input, and whether a
    /// recording runs.
    type Told = (Option<String>, bool);

    /// The app: a start and a hold shortcut always, two end shortcuts while
    /// recording; Carbon refuses the binding `refused`.
    struct App {
        settings: FakeHost,
        refused: &'static str,
        /// Wanted instead of those shortcuts.
        wanted: Option<Vec<ShortcutBinding>>,
        calls: Arc<Mutex<Vec<String>>>,
        told: Arc<Mutex<Vec<Told>>>,
        /// The monitor, asked during each unregister whether it holds hot
        /// keys; what it said goes into `calls` as "holds" or "free".
        asks: Arc<Mutex<Option<std::sync::Weak<SecureInputState>>>>,
    }

    impl SettingsAccess for App {
        fn settings_file(&self) -> Box<dyn SettingsFile + '_> {
            self.settings.settings_file()
        }
    }

    impl SecureInputHost for App {
        fn shortcuts_initialized(&self) -> bool {
            true
        }
        fn shadows(&self, recording: bool, _: &[ShortcutBinding]) -> Vec<ShortcutBinding> {
            if let Some(wanted) = &self.wanted {
                return wanted.clone();
            }
            let mut wanted = vec![
                binding("start_key:front", "ctrl+space"),
                binding("hold_key:space", "space"),
            ];
            if recording {
                wanted.push(binding("end_key:return", "return"));
                wanted.push(binding("end_key:space", "space"));
            }
            wanted
        }
        fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
            if binding.id == self.refused {
                return Err("refused".to_string());
            }
            let call = format!("+{} {}", binding.id, binding.current_binding);
            self.calls.lock().unwrap().push(call);
            Ok(())
        }
        fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
            let asked = self.asks.lock().unwrap().as_ref().and_then(|s| s.upgrade());
            if let Some(state) = asked {
                // Carbon hasn't let go yet: the key is still taken.
                let holds = if imp::holds_hot_keys(&state) {
                    "holds"
                } else {
                    "free"
                };
                self.calls.lock().unwrap().push(holds.to_string());
            }
            self.calls.lock().unwrap().push(format!("-{}", binding.id));
            Ok(())
        }
        fn ends_with_its_key(&self, binding: &ShortcutBinding) {
            let call = format!("{} ends with its key", binding.id);
            self.calls.lock().unwrap().push(call);
        }
        fn publish(&self, status: SecureInputStatus, recording: bool) {
            let told = (status.culprit_name, recording);
            self.told.lock().unwrap().push(told);
        }
        fn refresh_tray(&self) {}
    }

    /// The monitor's state while another app holds Secure Input, and what it
    /// registers.
    fn held(refused: &'static str) -> (Arc<SecureInputState>, Arc<Mutex<Vec<String>>>) {
        held_by_app(refused, None)
    }

    /// [`held`], with `wanted` as the shortcuts, recording or not.
    fn held_with(wanted: Vec<ShortcutBinding>) -> (Arc<SecureInputState>, Arc<Mutex<Vec<String>>>) {
        held_by_app("", Some(wanted))
    }

    fn held_by_app(
        refused: &'static str,
        wanted: Option<Vec<ShortcutBinding>>,
    ) -> (Arc<SecureInputState>, Arc<Mutex<Vec<String>>>) {
        let mut settings = get_default_settings();
        settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
        let calls = Arc::new(Mutex::new(Vec::new()));
        let state = Arc::new(SecureInputState::new(Box::new(App {
            settings: FakeHost::with_settings(&settings),
            refused,
            wanted,
            calls: calls.clone(),
            told: Arc::default(),
            asks: Arc::default(),
        })));
        state.hold_for_test();
        (state, calls)
    }

    /// [`held`], with the monitor asked during each unregister whether it
    /// holds hot keys.
    fn held_and_asked() -> (Arc<SecureInputState>, Arc<Mutex<Vec<String>>>) {
        let mut settings = get_default_settings();
        settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
        let calls = Arc::new(Mutex::new(Vec::new()));
        let asks = Arc::new(Mutex::new(None));
        let state = Arc::new(SecureInputState::new(Box::new(App {
            settings: FakeHost::with_settings(&settings),
            refused: "",
            wanted: None,
            calls: calls.clone(),
            told: Arc::default(),
            asks: asks.clone(),
        })));
        state.hold_for_test();
        *asks.lock().unwrap() = Some(Arc::downgrade(&state));
        (state, calls)
    }

    fn taken(calls: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
        std::mem::take(&mut *calls.lock().unwrap())
    }

    #[test]
    fn the_end_shortcuts_come_through_carbon_while_recording_and_go_with_it() {
        let (state, calls) = held("hold_key:space");
        imp::reconcile_fallback(&state);
        assert_eq!(taken(&calls), ["+start_key:front ctrl+space"]);

        state.record_for_test(true);
        imp::reconcile_fallback(&state);
        let mut during = taken(&calls);
        during.sort();
        assert_eq!(
            during,
            [
                "+cancel escape",
                "+end_key:return return",
                "+end_key:space space",
            ],
            "the start shortcut stays registered, untouched"
        );

        // Return and Space type again at once.
        state.record_for_test(false);
        imp::reconcile_fallback(&state);
        let mut after = taken(&calls);
        after.sort();
        assert_eq!(after, ["-cancel", "-end_key:return", "-end_key:space"]);
    }

    /// The plugin calls ⌦ "delete" and handy-keys ⌫, so ⌃⌥⌫ was registered
    /// as ⌃⌥⌦: what is registered is the key the person chose.
    #[test]
    fn a_shortcut_with_backspace_is_registered_as_backspace() {
        use danywhere_core::key_combo::accelerator::accelerator;
        for (stored, registered) in [
            ("ctrl+option+delete", "ctrl+option+backspace"),
            ("ctrl+shift+backspace", "ctrl+shift+backspace"),
            ("ctrl+option+forwarddelete", "ctrl+option+delete"),
            ("ctrl_left+option+delete", "ctrl+option+backspace"),
            ("ctrl+option+return", "ctrl+option+enter"),
            ("ctrl+option+s", "ctrl+option+s"),
            ("ctrl+keypadenter", "ctrl+numpadenter"),
        ] {
            let shadow = imp::shadow_for_test(stored).expect(stored);
            assert_eq!(accelerator(&shadow), registered, "{stored}");
        }
    }

    /// Carbon never reports a letter without Control or Command while Secure
    /// Input is on: it types into the password field, "†" with Option. So it
    /// isn't asked for, and it is told.
    #[test]
    fn a_key_that_types_a_character_is_not_registered_and_counts_as_uncovered() {
        let (state, calls) = held_with(vec![
            binding("workflow_state:letter", "t"),
            binding("workflow_state:shifted", "shift+t"),
            binding("start_key:option", "option+t"),
            binding("start_key:right_option", "option_right+shift+1"),
            binding("start_key:option_space", "option+space"),
            binding("workflow_state:combined", "ctrl+option+j"),
            binding("workflow_state:function", "f9"),
            binding("end_key:return", "return"),
        ]);
        imp::reconcile_fallback(&state);
        assert_eq!(
            taken(&calls),
            [
                "+start_key:option_space option+space",
                "+workflow_state:combined ctrl+option+j",
                "+workflow_state:function f9",
                "+end_key:return return",
            ]
        );
        assert_eq!(
            imp::status(&state).uncovered_bindings,
            [
                "workflow_state:letter",
                "workflow_state:shifted",
                "start_key:option",
                "start_key:right_option",
            ]
        );
        assert!(state.warning_active());
    }

    #[test]
    fn the_windows_hear_whether_a_recording_runs_and_who_holds_it_now() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let mut settings = get_default_settings();
        settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
        let mut state = SecureInputState::new(Box::new(App {
            settings: FakeHost::with_settings(&settings),
            refused: "",
            wanted: None,
            calls: Arc::default(),
            told: told.clone(),
            asks: Arc::default(),
        }));
        state.held_by_for_test(|| {
            Some(imp::Culprit {
                pid: 7,
                name: "Google Chrome".to_string(),
            })
        });
        state.hold_for_test();
        let state = Arc::new(state);
        let chrome = || Some("Google Chrome".to_string());

        imp::reconcile_fallback(&state);
        state.record_for_test(true);
        imp::reconcile_fallback(&state);
        assert_eq!(
            std::mem::take(&mut *told.lock().unwrap()),
            [(None, false), (None, true)]
        );
        imp::refresh_culprit(&state);
        imp::refresh_culprit(&state);
        assert_eq!(*told.lock().unwrap(), [(chrome(), true)], "told once");
    }

    #[test]
    fn a_hot_key_held_as_the_lock_ends_ends_with_its_key() {
        let (state, calls) = held("hold_key:space");
        imp::reconcile_fallback(&state);
        state.record_for_test(true);
        imp::reconcile_fallback(&state);
        taken(&calls);
        // The end shortcuts go with the recording: nothing waits for them.
        state.record_for_test(false);
        imp::reconcile_fallback(&state);
        let after = taken(&calls);
        assert!(after.iter().all(|call| call.starts_with('-')), "{after:?}");
        // The keys are free again: the start shortcut may be held.
        state.release_for_test();
        imp::reconcile_fallback(&state);
        assert_eq!(
            taken(&calls),
            ["start_key:front ends with its key", "-start_key:front"]
        );
    }

    #[test]
    fn the_hot_keys_count_until_the_monitor_lets_go_of_them() {
        let (state, _) = held("");
        assert!(!imp::holds_hot_keys(&state), "nothing registered yet");
        imp::reconcile_fallback(&state);
        assert!(imp::holds_hot_keys(&state));
        // Secure Input ended; the Carbon hot keys are still there until the
        // monitor's next look, and still take a key.
        state.release_for_test();
        assert!(imp::holds_hot_keys(&state), "until the monitor looks");
        imp::reconcile_fallback(&state);
        assert!(!imp::holds_hot_keys(&state));
    }

    #[test]
    fn the_hot_keys_count_until_carbon_let_go_of_them() {
        // Secure Input ended: while the monitor's look unregisters the hot
        // keys, they still take a key, and count as held.
        let (state, calls) = held_and_asked();
        imp::reconcile_fallback(&state);
        taken(&calls);
        state.release_for_test();
        imp::reconcile_fallback(&state);
        let during = taken(&calls);
        assert!(
            during.iter().all(|call| call != "free"),
            "held until unregistered: {during:?}"
        );
        assert!(during.contains(&"holds".to_string()), "{during:?}");
        assert!(!imp::holds_hot_keys(&state), "free once they are off");
    }

    #[test]
    fn a_hot_key_stepping_aside_counts_until_carbon_let_go_of_it() {
        // Every hot key hears the key: the last one counts until it is off.
        let (state, calls) = held_and_asked();
        imp::reconcile_fallback(&state);
        taken(&calls);
        assert_eq!(imp::take_off_hot_keys(&state, &|_| true), Ok(true));
        let during = taken(&calls);
        assert!(
            during.iter().all(|call| call != "free"),
            "held until unregistered: {during:?}"
        );
        assert!(during.contains(&"holds".to_string()), "{during:?}");
        assert!(!imp::holds_hot_keys(&state), "free once they are off");
    }

    #[test]
    fn the_hot_keys_on_a_key_step_aside_and_come_back() {
        use danywhere_core::append_text::KeyPlatform;
        use danywhere_core::key_combo::keys_here::KeysHere;
        use danywhere_core::own_keys::heard_by;
        let by_place = KeysHere::by_place(KeyPlatform::Macos);
        let (state, calls) = held("");
        state.record_for_test(true);
        imp::reconcile_fallback(&state);
        taken(&calls);
        let hears_return = |combination: &str| heard_by(combination, AppendKey::Enter, &by_place);
        assert_eq!(
            imp::take_off_hot_keys(&state, &hears_return),
            Ok(true),
            "Return's was in the way"
        );
        imp::reconcile_fallback(&state);
        taken(&calls);
        let hears_tab = |combination: &str| heard_by(combination, AppendKey::Tab, &by_place);
        assert_eq!(
            imp::take_off_hot_keys(&state, &hears_tab),
            Ok(false),
            "none on Tab"
        );
        assert_eq!(taken(&calls), Vec::<String>::new());
        assert_eq!(imp::take_off_hot_keys(&state, &hears_return), Ok(true));
        assert_eq!(taken(&calls), ["-end_key:return"], "only Return's");
        imp::reconcile_fallback(&state);
        assert_eq!(taken(&calls), ["+end_key:return return"], "back");

        // The recording ended in the moment: it stays off.
        assert_eq!(imp::take_off_hot_keys(&state, &hears_return), Ok(true));
        assert_eq!(taken(&calls), ["-end_key:return"]);
        state.record_for_test(false);
        imp::reconcile_fallback(&state);
        let mut after = taken(&calls);
        after.sort();
        assert_eq!(after, ["-cancel", "-end_key:space"], "Return stays off");
    }

    #[test]
    fn an_end_shortcut_carbon_refuses_counts_as_uncovered() {
        let (state, _) = held("end_key:return");
        state.record_for_test(true);
        imp::reconcile_fallback(&state);
        let status = imp::status(&state);
        assert_eq!(status.uncovered_bindings, ["end_key:return"]);
        assert!(status
            .covered_bindings
            .contains(&"end_key:space".to_string()));
        assert!(state.warning_active());
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::*;

    pub struct SecureInputState;

    impl SecureInputState {
        pub fn new(_host: Box<dyn SecureInputHost>) -> Self {
            Self
        }
        pub fn warning_active(&self) -> bool {
            false
        }
    }

    pub fn is_enabled() -> bool {
        false
    }

    pub fn start_monitor(_state: &Arc<SecureInputState>) {}

    pub fn status(_state: &Arc<SecureInputState>) -> SecureInputStatus {
        SecureInputStatus {
            enabled: false,
            sustained: false,
            culprit_pid: None,
            culprit_name: None,
            fallback_active: false,
            covered_bindings: Vec::new(),
            degraded_bindings: Vec::new(),
            uncovered_bindings: Vec::new(),
            recorder_blocked: false,
        }
    }

    pub fn note_recorder_blocked(_state: &Arc<SecureInputState>) {}

    pub fn register_cancel_fallback(_state: &Arc<SecureInputState>) {}

    pub fn unregister_cancel_fallback(_state: &Arc<SecureInputState>) {}

    pub fn reconcile_fallback(_state: &Arc<SecureInputState>) {}

    pub fn holds_hot_keys(_state: &Arc<SecureInputState>) -> bool {
        false
    }

    pub fn take_off_hot_keys(
        _state: &Arc<SecureInputState>,
        _hears: &dyn Fn(&str) -> bool,
    ) -> Result<bool, String> {
        Ok(false)
    }

    pub fn hot_keys_lie_on(
        _state: &Arc<SecureInputState>,
        _hears: &dyn Fn(&str) -> bool,
    ) -> Option<bool> {
        Some(false)
    }

    pub async fn run_diagnostic(_duration_secs: u32) -> Result<KeyboardDiagnosticReport, String> {
        Err("The keyboard diagnostic is only supported on macOS".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fallback_shadows_only_handy_keys_shortcuts_set_up_under_held_secure_input() {
        assert!(fallback_eligible(
            true,
            true,
            KeyboardImplementation::HandyKeys
        ));
        for (sustained, initialized) in [(false, true), (true, false), (false, false)] {
            assert!(
                !fallback_eligible(sustained, initialized, KeyboardImplementation::HandyKeys),
                "{sustained} {initialized}"
            );
        }
        for implementation in [KeyboardImplementation::Tauri, KeyboardImplementation::None] {
            assert!(
                !fallback_eligible(true, true, implementation),
                "{implementation:?}"
            );
        }
    }
}

/// DanyWhere: the fallback's reconciliation against the main thread, which
/// Tauri's plugin waits for at each registration: a thread that registers
/// holds the fallback's lock meanwhile, and the main thread asks for a
/// reconciliation itself (a changed shortcut).
#[cfg(all(test, target_os = "macos"))]
#[path = "secure_input/main_thread_tests.rs"]
mod main_thread_tests;
