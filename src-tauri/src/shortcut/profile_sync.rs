//! DanyWhere: the shortcuts follow the profile that applies now (idea 3;
//! user, 2026-11-19, T1 and F3).
//!
//! The shortcuts are profile values (`ProfileValues::bindings`, the start
//! and hold shortcuts `start_keys` and `hold_keys`), and only the profile
//! that applies now has its shortcuts registered: the profile of the
//! application in front while "Choose Profile by Application" is on, else
//! the active one (`app_profiles::profile_now`). Another profile's
//! shortcuts reach the application. Start and hold shortcuts are always
//! registered, each combination once (`start_keys::bindings_to_register`).
//! End shortcuts with a key combination are registered only while a
//! recording runs, like Escape, and so are the instruction shortcuts while
//! post-processing can run (`instruction_keys`; each also with each hold
//! shortcut's modifiers, held down with it during a held recording), again
//! those of the profile that applies now
//! (F3: after an application switch during the recording, the new
//! profile's), without those that have exactly a start or hold shortcut's
//! combination: that one's press during a recording is theirs. Where that
//! start or hold shortcut isn't registered itself
//! (`key_combo::registration`), they are, so the press still counts. Which
//! of them are registered during a recording is the workflow's of the
//! profile that applies now (`workflow::registration::recording_bindings`,
//! [`desired_with`]), worked out at each stored change of the settings
//! ([`work_out_workflows`]), never at a press; the lists name the bindings.
//! While
//! macOS Secure Input silences handy-keys, its fallback registers the same
//! shortcuts through the system's ([`shadows`]).
//!
//! DanyWhere keeps what it registered in one table and re-registers only
//! what differs from what should be registered now ([`desired`],
//! [`plan`]), on a profile switch, fixing or unfixing a profile, the
//! "profile by application" toggle, a changed shortcut, a recording's start
//! and end, and whenever another application comes to the front (the
//! observer, [`start_observer`]).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Manager};

use super::backend::{register_all, unregister_all, ShortcutBackend};
use super::work::{app_work, ShortcutWork, WAIT_LIMIT};
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::key_combo::registration::key_registration;
use danywhere_core::settings::{AppSettings, KeyboardImplementation, ShortcutBinding};
use danywhere_core::workflow::{Kept, KeptWorkflows};

/// What is registered, by binding id.
pub type Registered = BTreeMap<String, ShortcutBinding>;

/// The shortcuts to have registered now. `settings_now` hold the values of
/// the profile that applies now (`app_profiles::settings_now`); `recording`
/// adds its end shortcuts. The cancel shortcut keeps its own handling
/// (`register_cancel_shortcut`); `service_available` is
/// `delivery::INSERT_SERVICE_AVAILABLE` (see `backend::registers_binding`).
/// The workflow is the one `workflows` kept since the last change of the
/// settings ([`danywhere_core::workflow::KeptWorkflows`]).
pub fn desired(
    settings_now: &AppSettings,
    recording: bool,
    service_available: bool,
    workflows: &KeptWorkflows,
) -> Registered {
    let platform = KeyPlatform::current();
    let implementation = settings_now.keyboard_implementation;
    desired_with(
        settings_now,
        recording,
        service_available,
        platform,
        implementation,
        &workflows.of(settings_now, platform, implementation),
    )
}

/// What the Secure Input fallback registers through macOS's system
/// shortcuts (Carbon) while Secure Input silences handy-keys: the shortcuts
/// wanted now, of the profile that applies with `frontmost` in front, worked
/// out for that way ([`desired_with`]).
pub fn shadows(
    settings: &AppSettings,
    frontmost: Option<&str>,
    recording: bool,
    service_available: bool,
    workflows: &KeptWorkflows,
) -> Registered {
    let now = danywhere_core::app_profiles::settings_now(settings, frontmost);
    let (platform, implementation) = (KeyPlatform::Macos, KeyboardImplementation::Tauri);
    desired_with(
        &now,
        recording,
        service_available,
        platform,
        implementation,
        &workflows.of(&now, platform, implementation),
    )
}

/// The workflows the app keeps ([`work_out_workflows`]); a fresh, empty
/// keeping where the app keeps none (a run without its setup), which works
/// each one out when asked.
pub fn kept_workflows(app: &AppHandle) -> std::sync::Arc<KeptWorkflows> {
    app.try_state::<std::sync::Arc<KeptWorkflows>>()
        .map(|kept| std::sync::Arc::clone(kept.inner()))
        .unwrap_or_default()
}

/// Works out the workflows of the stored settings' defaults and profiles,
/// so that a press finds them: at the app's start and after each stored
/// change of the settings, never at a press. Logs how long it took.
pub fn work_out_workflows(app: &AppHandle) {
    let settings = crate::settings_store::get_settings(app);
    let took = kept_workflows(app).work_out(
        &settings,
        KeyPlatform::current(),
        &workflow_libraries(settings.keyboard_implementation),
    );
    log::debug!(
        "Worked out the workflows of {} profiles and the defaults in {:.1} ms",
        settings.profiles.len(),
        took.as_secs_f64() * 1000.0
    );
}

/// The ways of registering the app works out the workflows for, on this
/// system with `implementation`: that one, and on macOS Tauri's for the
/// Secure Input fallback ([`shadows`]).
pub fn workflow_libraries(implementation: KeyboardImplementation) -> Vec<KeyboardImplementation> {
    let mut libraries = vec![implementation];
    if KeyPlatform::current() == KeyPlatform::Macos
        && implementation != KeyboardImplementation::Tauri
    {
        libraries.push(KeyboardImplementation::Tauri);
    }
    libraries
}

/// [`desired_with`] with the workflow worked out now, for the tests.
#[cfg(test)]
pub fn desired_through(
    settings_now: &AppSettings,
    recording: bool,
    service_available: bool,
    platform: KeyPlatform,
    implementation: KeyboardImplementation,
) -> Registered {
    let kept = danywhere_core::workflow::make(
        &danywhere_core::profiles::ProfileValues::from_settings(settings_now),
        settings_now.hold_threshold_ms,
        platform,
        implementation,
    );
    desired_with(
        settings_now,
        recording,
        service_available,
        platform,
        implementation,
        &kept,
    )
}

/// [`desired`] on `platform` through `implementation` with the workflow
/// `kept` of the keys of `settings_now`: the start and hold shortcuts and the
/// whole app's shortcuts all along, and during a recording what the
/// workflow registers in its circles besides
/// (`workflow::registration::recording_bindings`: the ends and the
/// instruction keys, those also with each hold shortcut's modifiers, which
/// are still down when one is pressed during a held recording; none on
/// Linux, where an instruction shortcut works only through a start or hold
/// shortcut with its combination, registered all along, user, 2026-11-28),
/// each where no registered shortcut of the whole app or the cancel
/// shortcut has a combination one press fires with it: those go before
/// every key of a workflow. A workflow with an error doesn't run
/// ([`Kept::runs`]): then every end and instruction key of the lists is
/// registered during a recording, as before there was a workflow, so that
/// no key is dead.
pub fn desired_with(
    settings_now: &AppSettings,
    recording: bool,
    service_available: bool,
    platform: KeyPlatform,
    implementation: KeyboardImplementation,
    kept: &Kept,
) -> Registered {
    // The bindings the backends register at their start, as they do.
    let mut wanted: Registered = super::backend::start_bindings(settings_now, service_available)
        .into_iter()
        .map(|binding| (binding.id.clone(), binding))
        .collect();
    if !recording {
        return wanted;
    }
    // What takes its press before a key of the workflow: what is registered
    // on this way of the shortcuts above (a start or hold shortcut that
    // isn't, `key_combo::registration`, is the workflow's to place), and
    // the cancel shortcut.
    let mut taken: Vec<(String, String)> = wanted
        .values()
        .filter(|binding| {
            key_registration(
                &binding.id,
                &binding.current_binding,
                platform,
                implementation,
            )
            .registers()
        })
        .chain(settings_now.bindings.get(CANCEL))
        .map(|binding| (binding.id.clone(), keys_of(binding)))
        .collect();
    let values = danywhere_core::profiles::ProfileValues::from_settings(settings_now);
    let during = if kept.runs {
        danywhere_core::workflow::registration::recording_bindings(
            &values,
            &kept.made.workflow,
            platform,
            implementation,
        )
    } else {
        log::error!("The workflow of the keys has errors: the lists' keys are registered");
        danywhere_core::workflow::registration::list_bindings(&values, platform)
    };
    for binding in during {
        let keys = keys_of(&binding);
        if let Some((id, _)) = taken
            .iter()
            .find(|(_, other)| danywhere_core::key_sides::same_press(other, &keys))
        {
            if danywhere_core::instruction_keys::is_while_holding(&binding.id) {
                // Not one of the user's own: the other shortcut keeps
                // the combination, without a warning.
                log::debug!(
                    "{}: {} is {id}'s; left to it",
                    binding.id,
                    binding.current_binding
                );
            } else {
                log::warn!(
                    "{}: {} is {id}'s; not registered",
                    binding.id,
                    binding.current_binding
                );
            }
            continue;
        }
        taken.push((binding.id.clone(), keys));
        wanted.insert(binding.id.clone(), binding);
    }
    wanted
}

/// The cancel shortcut's binding id.
const CANCEL: &str = "cancel";

/// A binding's key combination, for comparing.
fn keys_of(binding: &ShortcutBinding) -> String {
    binding.current_binding.trim().to_lowercase()
}

/// What to change to get from `registered` to `desired`: first unregister,
/// then register. Bindings in `frozen` are left as they are (the dictation
/// shortcuts released during a locked recording without Accessibility,
/// `dictation_key_inserts`).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub unregister: Vec<ShortcutBinding>,
    pub register: Vec<ShortcutBinding>,
}

/// See [`Plan`]. A binding counts as unchanged while its key combination is.
pub fn plan(registered: &Registered, desired: &Registered, frozen: &[String]) -> Plan {
    let same = |a: &ShortcutBinding, b: Option<&ShortcutBinding>| {
        b.is_some_and(|b| keys_of(a) == keys_of(b))
    };
    let free = |id: &String| !frozen.contains(id);
    Plan {
        unregister: registered
            .iter()
            .filter(|(id, binding)| free(id) && !same(binding, desired.get(*id)))
            .map(|(_, binding)| binding.clone())
            .collect(),
        register: desired
            .iter()
            .filter(|(id, binding)| free(id) && !same(binding, registered.get(*id)))
            .map(|(_, binding)| binding.clone())
            .collect(),
    }
}

/// What DanyWhere registered of the shortcuts it manages here, and whether
/// a shortcut is being recorded in the settings (nothing registered then).
/// The app keeps one ([`FOLLOWING`]); the tests their own.
#[derive(Debug, Default)]
pub(crate) struct Following {
    registered: Registered,
    suspended: bool,
    /// The ids taken off for the moment of a key of DanyWhere's
    /// ([`Following::take_off`]): no pass registers them until
    /// [`Following::put_back`].
    aside: Vec<String>,
}

/// Where a pass of [`Following::sync`] is to arrive.
pub(crate) struct Target {
    /// The shortcuts to have registered ([`desired`]).
    pub wanted: Registered,
    /// Those to leave as they are ([`plan`]).
    pub frozen: Vec<String>,
    /// For whom, in the log: the application in front or the active profile.
    pub label: String,
}

impl Following {
    pub const fn new() -> Self {
        Self {
            registered: BTreeMap::new(),
            suspended: false,
            aside: Vec::new(),
        }
    }

    /// Records a registration made outside (the backends' start).
    pub fn note_registered(&mut self, binding: &ShortcutBinding) {
        self.registered.insert(binding.id.clone(), binding.clone());
    }

    /// Forgets every registration (the backend is being switched); returns
    /// them.
    pub fn take_all(&mut self) -> Vec<ShortcutBinding> {
        std::mem::take(&mut self.registered).into_values().collect()
    }

    /// One pass: nothing while suspended or with the "None" backend; else
    /// registers and unregisters what differs from `target()`, which is
    /// asked only then (it may ask the system which application is in
    /// front). `None` when nothing changed; else the bindings that could
    /// not be registered, with the error.
    pub fn sync(
        &mut self,
        backend: &dyn ShortcutBackend,
        target: impl FnOnce() -> Target,
    ) -> Option<Vec<(String, String)>> {
        if self.suspended || backend.implementation() == KeyboardImplementation::None {
            return None;
        }
        let mut target = target();
        target.frozen.extend(self.aside.iter().cloned());
        let plan = plan(&self.registered, &target.wanted, &target.frozen);
        if plan == Plan::default() {
            return None;
        }
        log::debug!(
            "Shortcuts for {}: unregistering {:?}, registering {:?}",
            target.label,
            plan.unregister.iter().map(|b| &b.id).collect::<Vec<_>>(),
            plan.register.iter().map(|b| &b.id).collect::<Vec<_>>()
        );
        // One that is gone already (a backend switch) fails harmlessly.
        unregister_all(backend, &plan.unregister, |binding, err| {
            log::debug!("Unregistering {}: {err}", binding.id)
        });
        for binding in &plan.unregister {
            self.registered.remove(&binding.id);
        }
        let report = register_all(backend, &plan.register, |binding, err| {
            log::warn!(
                "Couldn't register {} ({}): {err}",
                binding.id,
                binding.current_binding
            )
        });
        for binding in report.registered {
            self.registered.insert(binding.id.clone(), binding);
        }
        Some(
            report
                .failed
                .into_iter()
                .map(|(binding, err)| (binding.id, err))
                .collect(),
        )
    }

    /// DanyWhere: takes off every registered shortcut whose combination
    /// `hears` a key of DanyWhere's (`own_keys::StepAside`), and keeps
    /// every pass from registering it again until [`Following::put_back`].
    /// Whether one was there to take off; an error names the first the
    /// backend refused to take off, and those before it are off.
    pub fn take_off(
        &mut self,
        backend: &dyn ShortcutBackend,
        hears: impl Fn(&ShortcutBinding) -> bool,
    ) -> Result<bool, String> {
        let off: Vec<ShortcutBinding> = self
            .registered
            .values()
            .filter(|binding| hears(binding))
            .cloned()
            .collect();
        let mut last = None;
        let taken = off.into_iter().try_for_each(|binding| {
            backend
                .unregister(&binding)
                .map_err(|err| format!("{}: {err}", binding.id))?;
            self.registered.remove(&binding.id);
            self.aside.push(binding.id.clone());
            last = Some(binding);
            Ok(())
        });
        // Those taken off are off before the key goes, once for them all.
        let any = last.is_some();
        if let Some(last) = last {
            backend.let_go(&last);
        }
        taken.map(|()| any)
    }

    /// DanyWhere: whether a shortcut registered now `hears` a key of
    /// DanyWhere's, without taking it off.
    pub fn lies_on(&self, hears: impl Fn(&ShortcutBinding) -> bool) -> bool {
        self.registered.values().any(hears)
    }

    /// DanyWhere: the next pass registers what [`Following::take_off`]
    /// took off, where it is still wanted.
    pub fn put_back(&mut self) {
        self.aside.clear();
    }

    /// A shortcut is being recorded in the settings: unregisters everything
    /// and registers nothing until [`Following::resume`].
    pub fn suspend(&mut self, backend: &dyn ShortcutBackend) {
        self.suspended = true;
        let suspended = self.take_all();
        unregister_all(backend, &suspended, |binding, err| {
            log::debug!("Suspending {}: {err}", binding.id)
        });
    }

    /// The recording of a shortcut ended; the next pass registers again.
    pub fn resume(&mut self) {
        self.suspended = false;
    }
}

/// The shortcuts DanyWhere follows the profile with. Locked only on the
/// shortcuts' thread (`super::work`), and tried without waiting by
/// [`lies_on`].
static FOLLOWING: Mutex<Following> = Mutex::new(Following::new());
/// Whether a recording runs (its end shortcuts are wanted).
pub(super) static RECORDING: AtomicBool = AtomicBool::new(false);

fn lock(following: &Mutex<Following>) -> std::sync::MutexGuard<'_, Following> {
    following
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Runs `job` with `following` on the thread `work`, after the work asked
/// for before it, and doesn't wait for it: every change of the table goes
/// this way, so no caller ever waits for a registration that waits for the
/// main thread or for handy-keys' thread.
pub(crate) fn in_order(
    work: &ShortcutWork,
    following: &'static Mutex<Following>,
    what: &'static str,
    job: impl FnOnce(&'static Mutex<Following>) + Send + 'static,
) {
    work.send(what, move || job(following));
}

/// [`in_order`] for work whose answer the caller needs: waits at most
/// `limit`, never on the main thread (`ShortcutWork::ask`).
pub(crate) fn asked<T: Send + 'static>(
    work: &ShortcutWork,
    following: &'static Mutex<Following>,
    what: &'static str,
    limit: Duration,
    job: impl FnOnce(&'static Mutex<Following>) -> T + Send + 'static,
) -> Option<T> {
    work.ask(what, limit, move || job(following))
}

/// Records a registration made outside this module (the backends' start).
pub fn note_registered(app: &AppHandle, binding: &ShortcutBinding) {
    let binding = binding.clone();
    in_order(
        &app_work(app),
        &FOLLOWING,
        "note a registration",
        move |following| lock(following).note_registered(&binding),
    );
}

/// Forgets every registration (the backend is being switched); returns them.
/// Asked on the shortcuts' thread (`shortcut::switch_keyboard_implementation`).
pub fn take_all(app: &AppHandle) -> Vec<ShortcutBinding> {
    asked(
        &app_work(app),
        &FOLLOWING,
        "take every registration",
        WAIT_LIMIT,
        |following| lock(following).take_all(),
    )
    .unwrap_or_default()
}

/// Registers and unregisters what differs from what should be registered
/// now, on the shortcuts' thread after what was asked before; doesn't wait.
pub fn sync_now(app: &AppHandle) {
    let work = app_work(app);
    let app = app.clone();
    in_order(&work, &FOLLOWING, "follow the profile", move |following| {
        pass(&app, following);
    });
}

/// One pass of [`sync_now`] on the shortcuts' thread. Returns the bindings
/// that could not be registered, with the error. The table is locked only
/// while the backend registers; what is told is told once it is let go.
fn pass(app: &AppHandle, following: &Mutex<Following>) -> Vec<(String, String)> {
    let mut table = lock(following);
    // Before reading the settings, as ever (`sync` checks it too).
    if table.suspended {
        return Vec::new();
    }
    let settings = crate::settings_store::get_settings(app);
    let frontmost = danywhere_core::app_profiles::frontmost_if_choosing(
        &settings,
        &danywhere_platform::window_capture::SystemFrontmost,
    );
    let now = crate::app_ports::held_key::keys_settings(
        app,
        &settings,
        danywhere_core::app_profiles::settings_now(&settings, frontmost.as_deref()),
    );
    // DanyWhere: the line about a dictation as it would start now follows
    // the same application, past DanyWhere's own window
    // (`dictation_place::FrontFollowed`); told once the lock is let go.
    let front = frontmost.clone();
    let backend = super::backend::for_implementation(app, settings.keyboard_implementation);
    let failures = table.sync(backend.as_ref(), || Target {
        wanted: super::input_method_keys::wanted(app, &now, |recording| {
            let service = danywhere_core::delivery::INSERT_SERVICE_AVAILABLE;
            desired(&now, recording, service, &kept_workflows(app))
        }),
        frozen: crate::app_dictation_keys::released_bindings(),
        label: frontmost.unwrap_or_else(|| "the active profile".to_string()),
    });
    drop(table);
    // DanyWhere: the local model is warmed up for the profile that applies
    // now (`local_llm::prewarm`).
    crate::commands::local_llm::tell_profile_now(app, &now);
    crate::dictation_place::front_seen(app, &settings, front);
    let Some(failures) = failures else {
        return Vec::new();
    };
    crate::app_ports::secure_input::reconcile_fallback(app);
    failures
}

/// The re-registration after a change of the settings in effect (contract
/// V4 of the build plan, called after a profile switch and by whoever
/// changes coupled values): `after` are the stored settings now. What is
/// registered is known here, so `before` only goes into the log.
pub fn sync_profile_shortcuts(app: &AppHandle, before: &AppSettings, after: &AppSettings) {
    if before.active_profile_id != after.active_profile_id {
        log::debug!(
            "Shortcuts follow profile {} (was {})",
            after.active_profile_id,
            before.active_profile_id
        );
    }
    sync_now(app);
}

/// A recording began or ended: its end shortcuts are registered or
/// unregistered on the shortcuts' thread (the coordinator's must not wait
/// for a registration); every pass applies the latest state.
pub fn set_recording(app: &AppHandle, recording: bool) {
    RECORDING.store(recording, Ordering::SeqCst);
    sync_now(app);
}

/// DanyWhere: takes off the shortcuts registered now that would hear `key`,
/// for the moment of a key of DanyWhere's (`shortcut::step_aside`); waits
/// for the shortcuts' thread at most [`WAIT_LIMIT`], and fails after it.
pub fn take_off(
    app: &AppHandle,
    key: danywhere_core::append_text::AppendKey,
) -> Result<bool, String> {
    let work = app_work(app);
    let app = app.clone();
    asked(
        &work,
        &FOLLOWING,
        "take shortcuts off for a key of DanyWhere's",
        WAIT_LIMIT,
        move |following| {
            let backend = super::backend::active(&app);
            lock(following).take_off(backend.as_ref(), |binding| {
                danywhere_core::own_keys::heard_by(&binding.current_binding, key)
            })
        },
    )
    .unwrap_or_else(|| Err("the shortcuts' thread didn't answer in time".to_string()))
}

/// DanyWhere: whether a shortcut registered now would hear `key`, asked
/// where nothing can be taken off (the main thread): never waiting for the
/// lock, which a pass holds while a registration may wait for the main
/// thread; `None` while a pass holds it.
pub fn lies_on(key: danywhere_core::append_text::AppendKey) -> Option<bool> {
    let following = match FOLLOWING.try_lock() {
        Ok(following) => following,
        Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return None,
    };
    Some(
        following
            .lies_on(|binding| danywhere_core::own_keys::heard_by(&binding.current_binding, key)),
    )
}

/// DanyWhere: registers what [`take_off`] took off, where it is still
/// wanted now: not an end shortcut whose recording ended meanwhile, and as
/// the settings are now; on the shortcuts' thread, then `after`. Waits for
/// it at most [`WAIT_LIMIT`].
pub fn put_back(app: &AppHandle, after: impl FnOnce() + Send + 'static) {
    let work = app_work(app);
    let app = app.clone();
    asked(
        &work,
        &FOLLOWING,
        "put shortcuts back",
        WAIT_LIMIT,
        move |following| {
            lock(following).put_back();
            once_more_if_failed(|| pass(&app, following));
            after();
        },
    );
}

/// DanyWhere: runs `sync` once more at once when it left a shortcut
/// unregistered, so a registration that failed in the moment of a key of
/// DanyWhere's doesn't stay off until the next pass. What still failed.
fn once_more_if_failed(mut sync: impl FnMut() -> Vec<(String, String)>) -> Vec<(String, String)> {
    let failed = sync();
    if failed.is_empty() {
        return failed;
    }
    log::warn!("Shortcuts not back after a key of DanyWhere's, trying again: {failed:?}");
    let still = sync();
    if !still.is_empty() {
        log::error!("Shortcuts still not back after a key of DanyWhere's: {still:?}");
    }
    still
}

/// While a shortcut is recorded in the settings, nothing is registered.
/// Whether everything is off: waits for the shortcuts' thread at most
/// [`WAIT_LIMIT`], so the keys the field records next reach no shortcut.
pub fn suspend(app: &AppHandle) -> bool {
    let work = app_work(app);
    let app = app.clone();
    asked(
        &work,
        &FOLLOWING,
        "suspend the shortcuts",
        WAIT_LIMIT,
        move |following| {
            let backend = super::backend::active(&app);
            lock(following).suspend(backend.as_ref());
        },
    )
    .is_some()
}

/// What became of a changed shortcut's registration
/// ([`changed_in_order`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeOutcome {
    /// Registered where it applies, or not wanted now.
    Registered,
    /// Refused with this error; the shortcut was put back as it was.
    Failed(String),
    /// The shortcuts' thread didn't answer within the limit: the change
    /// stands unless registering fails, which then puts it back as it was
    /// all the same and tells the window.
    NotKnownYet,
}

/// After the shortcut `id` changed: `resume` registers what applies now on
/// the thread `work`, after what was asked before, and where it couldn't
/// register `id`, `put_back` puts the shortcut back as it was, there and in
/// the same job, so nothing asked after it comes between. Waits for the
/// outcome at most `limit`.
pub(crate) fn changed_in_order(
    work: &ShortcutWork,
    following: &'static Mutex<Following>,
    limit: Duration,
    id: String,
    resume: impl FnOnce(&'static Mutex<Following>) -> Vec<(String, String)> + Send + 'static,
    put_back: impl FnOnce(&'static Mutex<Following>, &str) + Send + 'static,
) -> ChangeOutcome {
    work.ask("register a changed shortcut", limit, move || {
        let failures = resume(following);
        match failures.into_iter().find(|(failed, _)| *failed == id) {
            Some((_, e)) => {
                put_back(following, &e);
                ChangeOutcome::Failed(e)
            }
            None => ChangeOutcome::Registered,
        }
    })
    .unwrap_or(ChangeOutcome::NotKnownYet)
}

/// [`changed_in_order`] for the app: after the shortcut `id` changed from
/// `previous` to `tried`, everything that applies now is registered, and
/// where `id` couldn't be, `previous` goes back into the settings while
/// they still hold `tried` (a newer choice stays), the window is told
/// (`SettingsChanged`) and the shortcuts follow it again.
pub fn changed(
    app: &AppHandle,
    id: String,
    tried: String,
    previous: Option<ShortcutBinding>,
) -> ChangeOutcome {
    let (resumed, putting_back) = (app.clone(), app.clone());
    changed_in_order(
        &app_work(app),
        &FOLLOWING,
        WAIT_LIMIT,
        id.clone(),
        move |following| {
            lock(following).resume();
            pass(&resumed, following)
        },
        move |following, e| {
            let mut put_back = false;
            let put = crate::settings_store::update_settings(&putting_back, |settings| {
                put_back = put_back_change(settings, &id, &tried, previous);
                Ok(())
            });
            match put {
                Err(err) => log::error!(
                    "change_binding: {id} couldn't be registered ({e}) nor put back: {err}"
                ),
                Ok(_) if put_back => log::error!(
                    "change_binding: {id} couldn't be registered, put back as it was: {e}"
                ),
                Ok(_) => {
                    log::error!(
                        "change_binding: {id} couldn't be registered ({e}); a newer choice stays"
                    );
                    return;
                }
            }
            use crate::app_events::EventSinkExt as _;
            putting_back.send(danywhere_core::events::CoreEvent::SettingsChanged {
                setting: "bindings",
            });
            pass(&putting_back, following);
        },
    )
}

/// Puts `previous` back as the shortcut `id` in `settings`, after its
/// change to `tried` couldn't be registered, but only while the stored
/// keys are still those tried: a newer choice stays, and its own change
/// registers it. Whether it put it back.
fn put_back_change(
    settings: &mut AppSettings,
    id: &str,
    tried: &str,
    previous: Option<ShortcutBinding>,
) -> bool {
    let still_tried = settings
        .bindings
        .get(id)
        .is_some_and(|stored| keys_of(stored) == tried.trim().to_lowercase());
    if !still_tried {
        return false;
    }
    match previous {
        Some(old) => settings.bindings.insert(id.to_string(), old),
        None => settings.bindings.remove(id),
    };
    true
}

/// After recording a shortcut: everything that should be registered is,
/// on the shortcuts' thread, without waiting for it.
pub fn resume_in_order(app: &AppHandle) {
    let work = app_work(app);
    let app = app.clone();
    in_order(
        &work,
        &FOLLOWING,
        "resume the shortcuts",
        move |following| {
            lock(following).resume();
            for (id, e) in pass(&app, following) {
                log::debug!("Resuming the shortcuts: could not register '{id}': {e}");
            }
        },
    );
}

/// Watches which application comes to the front and re-registers then,
/// and on Windows looks once whether it runs as administrator
/// (`app_ports::key_hints::front_changed`).
/// macOS: `NSWorkspaceDidActivateApplicationNotification`, delivered on
/// the main thread, which only wakes a worker. Windows: the foreground
/// application, looked at every `FRONT_APP_POLL`. Elsewhere none: the
/// shortcuts follow the active profile only.
pub fn start_observer(app: &AppHandle) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let (wake, woken) = std::sync::mpsc::channel::<()>();
    let worker_app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("profile-shortcuts".into())
        .spawn(move || {
            while woken.recv().is_ok() {
                // Several activations in a row need one pass.
                while woken.try_recv().is_ok() {}
                sync_now(&worker_app);
                // DanyWhere: on Windows, a program run as administrator in
                // front is told of once (`key_hints`); asked only here, once
                // per change of the application in front.
                crate::app_ports::key_hints::front_changed(&worker_app);
            }
        });
    if let Err(err) = spawned {
        log::error!("Couldn't start following the application in front: {err}");
        return;
    }
    observe(app, wake);
}

#[cfg(target_os = "macos")]
fn observe(_app: &AppHandle, wake: std::sync::mpsc::Sender<()>) {
    use block2::RcBlock;
    use objc2_app_kit::{NSWorkspace, NSWorkspaceDidActivateApplicationNotification};
    use objc2_foundation::NSNotification;

    let block = RcBlock::new(move |_: std::ptr::NonNull<NSNotification>| {
        let _ = wake.send(());
    });
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: the name is AppKit's constant; no object filter and no queue
    // (delivered on the posting thread, AppKit's main thread); the block
    // only sends on a channel, which is thread-safe.
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSWorkspaceDidActivateApplicationNotification),
            None,
            None,
            &block,
        )
    };
    // Observed for the app's whole life.
    std::mem::forget(token);
    log::info!("Shortcuts follow the application in front");
}

/// How often Windows looks which application is in front.
#[cfg(target_os = "windows")]
const FRONT_APP_POLL: std::time::Duration = std::time::Duration::from_millis(300);

#[cfg(target_os = "windows")]
fn observe(_app: &AppHandle, wake: std::sync::mpsc::Sender<()>) {
    let spawned = std::thread::Builder::new()
        .name("front-app-poll".into())
        .spawn(move || {
            let mut last = danywhere_platform::window_capture::frontmost_app().map(|(id, _)| id);
            loop {
                std::thread::sleep(FRONT_APP_POLL);
                let front = danywhere_platform::window_capture::frontmost_app().map(|(id, _)| id);
                if front != last {
                    last = front;
                    if wake.send(()).is_err() {
                        return;
                    }
                }
            }
        });
    if let Err(err) = spawned {
        log::error!("Couldn't watch the application in front: {err}");
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn observe(_app: &AppHandle, wake: std::sync::mpsc::Sender<()>) {
    drop(wake);
}

#[cfg(test)]
mod tests {
    /// DanyWhere: a change whose keys couldn't be registered goes back
    /// only while the stored keys are still those tried: a newer choice
    /// made meanwhile stays.
    #[test]
    fn putting_a_change_back_never_overwrites_a_newer_choice() {
        let with = |keys: &str| {
            let mut settings = danywhere_core::settings::get_default_settings();
            let mut binding = settings.bindings["cancel"].clone();
            binding.current_binding = keys.to_string();
            settings.bindings.insert("cancel".to_string(), binding);
            settings
        };
        let previous = with("escape").bindings["cancel"].clone();

        let mut tried_still = with("f13");
        assert!(super::put_back_change(
            &mut tried_still,
            "cancel",
            "f13",
            Some(previous.clone())
        ));
        assert_eq!(tried_still.bindings["cancel"], previous);

        let mut newer = with("f14");
        assert!(!super::put_back_change(
            &mut newer,
            "cancel",
            "f13",
            Some(previous.clone())
        ));
        assert_eq!(newer.bindings["cancel"].current_binding, "f14");

        // One that had no binding before goes only while it is the tried.
        let mut gone = with("f14");
        assert!(!super::put_back_change(&mut gone, "cancel", "f13", None));
        assert!(gone.bindings.contains_key("cancel"));
        let mut tried = with("F13 ");
        assert!(super::put_back_change(&mut tried, "cancel", "f13", None));
        assert!(!tried.bindings.contains_key("cancel"));
    }

    use super::*;
    use danywhere_core::end_keys::EndKey;
    use danywhere_core::profiles::ensure_profiles;

    /// Whether end shortcuts are registered during a recording here.
    const END_KEYS_WHILE_RECORDING: bool = !cfg!(target_os = "linux");

    /// [`desired_through`] on Linux through the system shortcuts or on
    /// macOS through handy-keys, the factory choices.
    fn desired_on(s: &AppSettings, recording: bool, service: bool, linux: bool) -> Registered {
        let platform = if linux {
            KeyPlatform::Linux
        } else {
            KeyPlatform::Macos
        };
        let implementation = KeyboardImplementation::factory_on(platform);
        desired_through(s, recording, service, platform, implementation)
    }

    /// A workflow with an error doesn't run: during a recording the lists'
    /// ends and instruction keys are registered all the same, here as the
    /// workflow of the same lists would have them, so that no key is dead.
    #[test]
    fn a_workflow_with_an_error_leaves_no_key_dead() {
        let s = get_default_settings();
        for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
            for implementation in [
                KeyboardImplementation::HandyKeys,
                KeyboardImplementation::Tauri,
            ] {
                let mut kept = danywhere_core::workflow::make(
                    &danywhere_core::profiles::ProfileValues::from_settings(&s),
                    s.hold_threshold_ms,
                    platform,
                    implementation,
                );
                assert!(kept.runs);
                let running = desired_with(&s, true, true, platform, implementation, &kept);
                // Broken: no exit leads anywhere any more.
                kept.made.workflow.exits.clear();
                kept.runs = false;
                let broken = desired_with(&s, true, true, platform, implementation, &kept);
                assert_eq!(
                    broken.keys().collect::<Vec<_>>(),
                    running.keys().collect::<Vec<_>>(),
                    "{platform:?} {implementation:?}"
                );
            }
        }
    }

    /// A new installation's settings with the two built-in ends these tests
    /// are written against (`end_keys::with_builtin_ends`): macOS has other
    /// factory ends since 2026-11-24.
    fn get_default_settings() -> danywhere_core::settings::AppSettings {
        danywhere_core::end_keys::with_builtin_ends(danywhere_core::settings::get_default_settings())
    }

    /// `settings` with its first start shortcut on `keys`.
    fn with_start_key(mut settings: AppSettings, keys: &str) -> AppSettings {
        settings.start_keys[0].shortcut = keys.to_string();
        settings
    }

    fn send_key(shortcut: &str) -> EndKey {
        EndKey {
            id: "send".to_string(),
            name: "Send".to_string(),
            shortcut: shortcut.to_string(),
            append_text: "{Enter}".to_string(),
            send_context: false,
            post_processes: false,
            prompt_id: String::new(),
            send_collected_context: true,
        }
    }

    /// The defaults (in use, ⌃Space) and "work" (⌥Space, an end shortcut
    /// ⌃↩, its own values) assigned to VS Code.
    fn two_profiles() -> AppSettings {
        let mut s = get_default_settings();
        s = with_start_key(s, "ctrl+space");
        ensure_profiles(&mut s);
        let mut work = danywhere_core::profiles::profile_for_test(&s, "work", "Work", |values| {
            values.start_keys[0].shortcut = "option+space".to_string();
            values.end_keys.push(send_key("ctrl+enter"));
        });
        work.apps = vec!["com.microsoft.VSCode".to_string()];
        s.profiles.push(work);
        s
    }

    fn keys(set: &Registered, id: &str) -> Option<String> {
        set.get(id).map(|binding| binding.current_binding.clone())
    }

    #[test]
    fn only_the_start_shortcuts_of_the_profile_that_applies_now_are_wanted() {
        let s = two_profiles();
        let here = danywhere_core::app_profiles::settings_now(&s, Some("com.apple.TextEdit"));
        let wanted = desired(&here, false, true, &KeptWorkflows::new());
        assert_eq!(
            keys(&wanted, "start_key:start").as_deref(),
            Some("ctrl+space")
        );
        let there = danywhere_core::app_profiles::settings_now(&s, Some("com.microsoft.VSCode"));
        let wanted = desired(&there, false, true, &KeptWorkflows::new());
        assert_eq!(
            keys(&wanted, "start_key:start").as_deref(),
            Some("option+space")
        );
        assert!(wanted.contains_key("paste_last_transcript"));
    }

    #[test]
    fn the_cancel_shortcut_keeps_its_own_handling() {
        let s = two_profiles();
        assert!(!desired(&s, true, true, &KeptWorkflows::new()).contains_key("cancel"));
    }

    #[test]
    fn end_shortcuts_only_while_a_recording_runs() {
        let s = two_profiles();
        let there = danywhere_core::app_profiles::settings_now(&s, Some("com.microsoft.VSCode"));
        assert!(!desired(&there, false, true, &KeptWorkflows::new()).contains_key("end_key:send"));
        let recording = desired(&there, true, true, &KeptWorkflows::new());
        if cfg!(target_os = "linux") {
            // Like Escape: no shortcuts registered only while recording.
            assert!(!recording.contains_key("end_key:send"));
        } else {
            assert_eq!(
                keys(&recording, "end_key:send").as_deref(),
                Some("ctrl+enter")
            );
        }
        // The other profile has none.
        let here = danywhere_core::app_profiles::settings_now(&s, Some("com.apple.TextEdit"));
        assert!(!desired(&here, true, true, &KeptWorkflows::new()).contains_key("end_key:send"));
    }

    #[test]
    fn an_end_shortcut_on_a_start_shortcuts_keys_is_left_out() {
        let mut s = two_profiles();
        s.profiles[0].values.end_keys = vec![send_key("option+space")];
        let there = danywhere_core::app_profiles::settings_now(&s, Some("com.microsoft.VSCode"));
        let wanted = desired(&there, true, true, &KeptWorkflows::new());
        assert!(!wanted.contains_key("end_key:send"));
        assert_eq!(
            keys(&wanted, "start_key:start").as_deref(),
            Some("option+space")
        );
    }

    fn binding(id: &str, keys: &str) -> ShortcutBinding {
        ShortcutBinding {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            default_binding: keys.to_string(),
            current_binding: keys.to_string(),
        }
    }

    fn set(bindings: &[(&str, &str)]) -> Registered {
        bindings
            .iter()
            .map(|(id, keys)| (id.to_string(), binding(id, keys)))
            .collect()
    }

    #[test]
    fn the_plan_changes_only_what_differs() {
        let registered = set(&[
            ("transcribe", "ctrl+space"),
            ("cycle_profile", "ctrl+shift+l"),
            ("end_key:send", "ctrl+enter"),
        ]);
        let wanted = set(&[
            ("transcribe", "option+space"),
            ("cycle_profile", "ctrl+shift+l"),
            ("paste_last_transcript", "ctrl+shift+v"),
        ]);
        let plan = plan(&registered, &wanted, &[]);
        let ids = |list: &[ShortcutBinding]| -> Vec<(String, String)> {
            list.iter()
                .map(|b| (b.id.clone(), b.current_binding.clone()))
                .collect()
        };
        assert_eq!(
            ids(&plan.unregister),
            vec![
                ("end_key:send".to_string(), "ctrl+enter".to_string()),
                ("transcribe".to_string(), "ctrl+space".to_string()),
            ]
        );
        assert_eq!(
            ids(&plan.register),
            vec![
                (
                    "paste_last_transcript".to_string(),
                    "ctrl+shift+v".to_string()
                ),
                ("transcribe".to_string(), "option+space".to_string()),
            ]
        );
    }

    #[test]
    fn the_same_set_needs_nothing() {
        let registered = set(&[("transcribe", "ctrl+space")]);
        assert_eq!(plan(&registered, &registered.clone(), &[]), Plan::default());
    }

    #[test]
    fn released_dictation_shortcuts_are_left_alone() {
        let registered = set(&[("transcribe", "ctrl+space")]);
        let wanted = set(&[("transcribe", "option+space")]);
        let frozen = ["transcribe".to_string()];
        assert_eq!(plan(&registered, &wanted, &frozen), Plan::default());
        assert_eq!(plan(&Registered::new(), &wanted, &frozen), Plan::default());
    }

    // ---- passes, and suspending while a shortcut is recorded ----

    use crate::shortcut::backend::fake::{CallLog, RecordingBackend};
    use crate::shortcut::backend::NoShortcuts;

    /// Settings as a build before the whole app's shortcuts stored them,
    /// read as at the start: Work for Terminal and Home for Mail, each with
    /// a start shortcut of its own and keys of its own for every one of the
    /// whole app's shortcuts (`app_keys`), and the profile follows the
    /// application.
    fn two_profiles_from_before() -> AppSettings {
        use danywhere_core::app_keys::{APP_BINDINGS, CYCLE_PROFILE_BINDING};
        let mut s = get_default_settings();
        ensure_profiles(&mut s);
        for (id, app, start) in [
            ("profile_1795300000001", "Terminal", "f13"),
            ("profile_1795300000002", "Mail", "f14"),
        ] {
            let mut profile = danywhere_core::profiles::profile_for_test(&s, id, id, |values| {
                values.start_keys[0].shortcut = start.to_string();
            });
            profile.apps = vec![app.to_string()];
            s.profiles.push(profile);
        }
        s.profile_auto_by_app = true;
        let mut stored = serde_json::to_value(&s).unwrap();
        for (index, base) in [(0, 15), (1, 25)] {
            let profile = &mut stored["profiles"][index];
            let mut own = Vec::new();
            for (n, id) in APP_BINDINGS.iter().enumerate() {
                let id = if *id == CYCLE_PROFILE_BINDING {
                    "cycle_word_list"
                } else {
                    id
                };
                let mut binding = s
                    .bindings
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| s.bindings[CYCLE_PROFILE_BINDING].clone());
                binding.id = id.to_string();
                binding.current_binding = format!("ctrl+alt+f{}", base + n);
                profile["values"]["bindings"][id] = serde_json::to_value(binding).unwrap();
                own.push(id);
            }
            profile["own_entries"]["bindings"] = serde_json::json!({ "own": own, "off": [] });
        }
        danywhere_core::settings::load(&danywhere_core::settings::testing::MemoryFile::holding(
            stored,
        ))
    }

    /// AC 2 of the whole app's shortcuts: with each engine, the application
    /// in front changing back and forth takes none of them off, not for a
    /// moment, while the profiles' own start shortcuts change.
    #[test]
    fn a_change_of_the_application_in_front_takes_none_of_the_whole_apps_shortcuts_off() {
        use danywhere_core::app_keys::is_app_binding;
        let s = two_profiles_from_before();
        for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
            for implementation in [
                KeyboardImplementation::HandyKeys,
                KeyboardImplementation::Tauri,
            ] {
                let log = CallLog::default();
                let backend = RecordingBackend::new(implementation, &log);
                let mut following = Following::new();
                let wanted = |front: Option<&str>| Target {
                    wanted: desired_through(
                        &danywhere_core::app_profiles::settings_now(&s, front),
                        false,
                        true,
                        platform,
                        implementation,
                    ),
                    frozen: Vec::new(),
                    label: format!("{front:?}"),
                };
                following.sync(&backend, || wanted(Some("Terminal")));
                let first = log.lines();
                let registered_first = first
                    .iter()
                    .filter(|line| {
                        line.contains(": register ")
                            && line.split_whitespace().nth(2).is_some_and(is_app_binding)
                    })
                    .count();
                assert!(registered_first > 0, "{platform:?} {implementation:?}");
                for front in [Some("Mail"), None, Some("Terminal"), Some("Mail")] {
                    following.sync(&backend, || wanted(front));
                }
                let later = &log.lines()[first.len()..];
                let of_the_app: Vec<&String> = later
                    .iter()
                    .filter(|line| line.split_whitespace().nth(2).is_some_and(is_app_binding))
                    .collect();
                assert_eq!(
                    of_the_app,
                    Vec::<&String>::new(),
                    "{platform:?} {implementation:?}"
                );
                // The profiles' own start shortcuts did change.
                assert!(
                    later
                        .iter()
                        .any(|line| line.contains("unregister start_key")),
                    "{platform:?} {implementation:?}: {later:?}"
                );
            }
        }
    }

    /// The same for the Secure Input fallback on macOS (Carbon): what it
    /// registers with either application in front holds the whole app's
    /// shortcuts with the same keys.
    #[test]
    fn the_carbon_fallback_keeps_the_whole_apps_shortcuts_with_either_application_in_front() {
        use danywhere_core::app_keys::is_app_binding;
        let s = two_profiles_from_before();
        let of_the_app = |front: Option<&str>| -> Vec<(String, String)> {
            shadows(&s, front, false, true, &KeptWorkflows::new())
                .into_values()
                .filter(|binding| is_app_binding(&binding.id))
                .map(|binding| (binding.id, binding.current_binding))
                .collect()
        };
        let terminal = of_the_app(Some("Terminal"));
        assert!(!terminal.is_empty());
        assert_eq!(of_the_app(Some("Mail")), terminal);
        assert_eq!(of_the_app(None), terminal);
    }

    fn target(bindings: &[(&str, &str)]) -> Target {
        Target {
            wanted: set(bindings),
            frozen: Vec::new(),
            label: "the active profile".to_string(),
        }
    }

    fn following(bindings: &[(&str, &str)]) -> Following {
        let mut following = Following::new();
        for (id, keys) in bindings {
            following.note_registered(&binding(id, keys));
        }
        following
    }

    fn registered_keys(following: &mut Following) -> Vec<(String, String)> {
        let all = following.take_all();
        for binding in &all {
            following.note_registered(binding);
        }
        all.into_iter().map(|b| (b.id, b.current_binding)).collect()
    }

    #[test]
    fn a_pass_registers_and_unregisters_what_differs_and_remembers_it() {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::HandyKeys, &log);
        let mut following =
            following(&[("transcribe", "ctrl+space"), ("end_key:send", "ctrl+enter")]);
        let failures = following.sync(&backend, || {
            target(&[
                ("transcribe", "option+space"),
                ("cycle_profile", "ctrl+shift+l"),
            ])
        });
        assert_eq!(failures, Some(Vec::new()));
        assert_eq!(
            log.lines(),
            [
                "handy_keys: unregister end_key:send ctrl+enter",
                "handy_keys: unregister transcribe ctrl+space",
                "handy_keys: register cycle_profile ctrl+shift+l",
                "handy_keys: register transcribe option+space",
            ]
        );
        assert_eq!(
            registered_keys(&mut following),
            [
                ("cycle_profile".to_string(), "ctrl+shift+l".to_string()),
                ("transcribe".to_string(), "option+space".to_string()),
            ]
        );
    }

    #[test]
    fn a_refused_registration_is_reported_and_a_refused_unregistration_forgotten() {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log)
            .refusing_register("cycle_profile")
            .refusing_unregister("end_key:send");
        let mut following = following(&[("end_key:send", "ctrl+enter")]);
        let failures = following.sync(&backend, || {
            target(&[
                ("transcribe", "ctrl+space"),
                ("cycle_profile", "ctrl+shift+l"),
            ])
        });
        assert_eq!(
            failures,
            Some(vec![(
                "cycle_profile".to_string(),
                "cycle_profile refused".to_string()
            )])
        );
        // Gone already after a backend switch, say: forgotten all the same.
        assert_eq!(
            registered_keys(&mut following),
            [("transcribe".to_string(), "ctrl+space".to_string())]
        );
        // The refused one is tried again on the next pass.
        let again = following.sync(&backend, || {
            target(&[
                ("transcribe", "ctrl+space"),
                ("cycle_profile", "ctrl+shift+l"),
            ])
        });
        assert!(again.is_some());
        assert_eq!(
            log.lines().last().map(String::as_str),
            Some("tauri: register cycle_profile ctrl+shift+l")
        );
    }

    #[test]
    fn while_a_shortcut_is_recorded_nothing_is_registered_until_resumed() {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::HandyKeys, &log);
        let mut following = following(&[
            ("transcribe", "ctrl+space"),
            ("cycle_profile", "ctrl+shift+l"),
        ]);
        following.suspend(&backend);
        assert_eq!(
            log.lines(),
            [
                "handy_keys: unregister cycle_profile ctrl+shift+l",
                "handy_keys: unregister transcribe ctrl+space",
            ]
        );
        assert!(registered_keys(&mut following).is_empty());

        let mut asked = false;
        let suspended = following.sync(&backend, || {
            asked = true;
            target(&[("transcribe", "ctrl+space")])
        });
        assert_eq!(suspended, None);
        assert!(!asked, "while suspended, the target isn't even asked");
        assert_eq!(log.lines().len(), 2, "{:?}", log.lines());

        following.resume();
        let resumed = following.sync(&backend, || target(&[("transcribe", "ctrl+space")]));
        assert_eq!(resumed, Some(Vec::new()));
        assert_eq!(
            log.lines().last().map(String::as_str),
            Some("handy_keys: register transcribe ctrl+space")
        );
        assert_eq!(
            registered_keys(&mut following),
            [("transcribe".to_string(), "ctrl+space".to_string())]
        );
    }

    #[test]
    fn with_no_backend_a_pass_changes_nothing() {
        let mut following = Following::new();
        let mut asked = false;
        let result = following.sync(&NoShortcuts, || {
            asked = true;
            target(&[("transcribe", "ctrl+space")])
        });
        assert_eq!(result, None);
        assert!(!asked);
        assert!(registered_keys(&mut following).is_empty());
    }

    #[test]
    fn a_pass_without_differences_changes_nothing() {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
        let mut following = following(&[("transcribe", "ctrl+space")]);
        let result = following.sync(&backend, || target(&[("transcribe", "ctrl+space")]));
        assert_eq!(result, None);
        assert!(log.lines().is_empty());
    }

    // ---- Start and hold shortcuts of one's own (2026-11-26) ----

    /// A new installation's settings.
    fn factory() -> AppSettings {
        let mut s = danywhere_core::settings::get_default_settings();
        ensure_profiles(&mut s);
        s
    }

    /// [`factory`] with the end and hold shortcuts of variant b, as an
    /// installation from before 2026-12-16 holds them.
    fn variant_b() -> AppSettings {
        let mut s = danywhere_core::end_keys::with_variant_b_keys(
            danywhere_core::settings::get_default_settings(),
        );
        ensure_profiles(&mut s);
        s
    }

    fn factory_keys() -> (&'static str, &'static str) {
        danywhere_core::start_keys::factory_combinations_on(
            danywhere_core::append_text::KeyPlatform::current(),
        )
    }

    #[test]
    fn start_and_hold_shortcuts_are_taken_also_without_a_recording() {
        let (start, post) = factory_keys();
        let wanted = desired(&variant_b(), false, true, &KeptWorkflows::new());
        assert_eq!(keys(&wanted, "start_key:start").as_deref(), Some(start));
        assert_eq!(
            keys(&wanted, "hold_key:hold_no_space").as_deref(),
            Some(post)
        );
        // ⌃Space is taken once, as the start shortcut.
        assert!(!wanted.contains_key("hold_key:hold_space"));
        for legacy in danywhere_core::start_keys::LEGACY_START_BINDINGS {
            assert!(!wanted.contains_key(legacy), "{legacy}");
        }
    }

    #[test]
    fn end_shortcuts_with_a_taken_start_or_hold_combination_are_not_taken_apart() {
        let (start, post) = factory_keys();
        let end = |id: &str, keys: &str| EndKey {
            id: id.to_string(),
            shortcut: keys.to_string(),
            ..send_key(keys)
        };
        let mut s = variant_b();
        s.end_keys = vec![
            end("on_start", start),
            end("on_post", post),
            end("send", "ctrl+enter"),
        ];
        let recording = desired(&s, true, true, &KeptWorkflows::new());
        assert!(!recording.contains_key("end_key:on_start"));
        assert!(!recording.contains_key("end_key:on_post"));
        assert_eq!(
            recording.contains_key("end_key:send"),
            END_KEYS_WHILE_RECORDING
        );
    }

    // ---- Where a start or hold shortcut isn't registered (2026-12-15) ----
    //
    // A browser held macOS Secure Input, and none of the user's end
    // shortcuts ended the recording: three of the four are hold shortcuts
    // too, which the system shortcuts don't take.

    /// The user's lists: each end but one is a hold shortcut as well, and
    /// none has Ctrl, Alt or ⌘.
    fn ends_that_are_holds_too() -> AppSettings {
        let key = |id: &str, shortcut: &str| EndKey {
            id: id.to_string(),
            shortcut: shortcut.to_string(),
            ..Default::default()
        };
        let mut s = with_start_key(factory(), "ctrl+space");
        s.hold_keys = vec![
            key("with_ctrl", "ctrl+space"),
            key("space", "space"),
            key("shift_space", "shift+space"),
            key("return", "return"),
        ];
        s.end_keys = vec![
            key("space", "space"),
            key("shift_space", "shift+space"),
            key("return", "return"),
            key("shift_return", "shift+return"),
        ];
        s.instruction_keys.clear();
        s
    }

    /// The end shortcuts `wanted` registers themselves, by combination.
    fn own_ends(wanted: &Registered) -> Vec<&str> {
        let mut found: Vec<&str> = wanted
            .values()
            .filter(|b| danywhere_core::end_keys::end_id_of(&b.id).is_some())
            .map(|b| b.current_binding.as_str())
            .collect();
        found.sort();
        found
    }

    const ALL_FOUR: [&str; 4] = ["return", "shift+return", "shift+space", "space"];

    #[test]
    fn under_secure_input_every_end_shortcut_is_taken_during_a_recording_only() {
        let s = ends_that_are_holds_too();
        assert_eq!(
            own_ends(&shadows(&s, None, true, true, &KeptWorkflows::new())),
            ALL_FOUR
        );
        assert!(own_ends(&shadows(&s, None, false, true, &KeptWorkflows::new())).is_empty());
    }

    #[test]
    fn an_end_on_a_registered_hold_shortcut_stays_that_ones_press() {
        // handy-keys takes the hold shortcuts, so their press is the end's.
        let mut s = ends_that_are_holds_too();
        assert_eq!(
            own_ends(&desired_on(&s, true, true, false)),
            ["shift+return"]
        );
        // The system shortcuts take ⌃Space.
        s.end_keys.push(send_key("ctrl+space"));
        let wanted = shadows(&s, None, true, true, &KeptWorkflows::new());
        assert_eq!(own_ends(&wanted), ALL_FOUR);
        assert!(wanted.contains_key("start_key:start"));
    }

    #[test]
    fn on_windows_an_end_on_a_hold_shortcut_left_unregistered_is_taken_itself() {
        // Windows leaves a hold shortcut without Ctrl, Alt or Win alone.
        let wanted = desired_through(
            &ends_that_are_holds_too(),
            true,
            true,
            KeyPlatform::Windows,
            KeyboardImplementation::HandyKeys,
        );
        assert_eq!(own_ends(&wanted), ALL_FOUR);
    }

    #[test]
    fn under_secure_input_the_shortcuts_of_the_profile_in_front_are_taken() {
        let s = two_profiles();
        let there = shadows(
            &s,
            Some("com.microsoft.VSCode"),
            true,
            true,
            &KeptWorkflows::new(),
        );
        assert_eq!(
            keys(&there, "start_key:start").as_deref(),
            Some("option+space")
        );
        assert_eq!(keys(&there, "end_key:send").as_deref(), Some("ctrl+enter"));
        let here = shadows(
            &s,
            Some("com.apple.TextEdit"),
            true,
            true,
            &KeptWorkflows::new(),
        );
        assert_eq!(
            keys(&here, "start_key:start").as_deref(),
            Some("ctrl+space")
        );
        assert!(!here.contains_key("end_key:send"));
    }

    #[test]
    fn under_secure_input_the_instruction_shortcut_is_taken_too() {
        let s = with_instruction_key(danywhere_core::settings::PostProcessMode::WithInstructionKey);
        let wanted = shadows(&s, None, true, true, &KeptWorkflows::new());
        assert_eq!(keys(&wanted, "instruction_key:tab").as_deref(), Some("tab"));
        assert!(!shadows(&s, None, false, true, &KeptWorkflows::new())
            .contains_key("instruction_key:tab"));
    }

    // ---- Instruction shortcuts (variant b, 2026-11-26) ----

    /// A new installation's settings in `mode`, with a provider and its
    /// model, ⇥ as the instruction key.
    fn with_instruction_key(mode: danywhere_core::settings::PostProcessMode) -> AppSettings {
        let mut s = danywhere_core::end_keys::with_variant_b_keys(
            danywhere_core::settings::get_default_settings(),
        );
        s.post_process_mode = mode;
        s.post_process_provider_id = "anthropic".to_string();
        s.post_process_models
            .insert("anthropic".to_string(), "claude".to_string());
        s.instruction_keys = vec![EndKey {
            id: "tab".to_string(),
            shortcut: "tab".to_string(),
            ..Default::default()
        }];
        ensure_profiles(&mut s);
        s
    }

    #[test]
    fn instruction_keys_only_during_a_recording_while_post_processing_can_run() {
        use danywhere_core::settings::PostProcessMode::*;
        for mode in [WithInstructionKey, Always] {
            let s = with_instruction_key(mode);
            assert_eq!(
                keys(&desired_on(&s, true, true, false), "instruction_key:tab").as_deref(),
                Some("tab"),
                "{mode:?}"
            );
            assert!(
                !desired_on(&s, false, true, false).contains_key("instruction_key:tab"),
                "{mode:?}: not without a recording"
            );
        }
        let never = with_instruction_key(Never);
        assert!(!desired_on(&never, true, true, false).contains_key("instruction_key:tab"));
        // DanyWhere: also before post-processing is set up (the setup,
        // `instruction_keys::taken`): its notice then offers the setup.
        let mut no_model = with_instruction_key(WithInstructionKey);
        no_model.post_process_models.clear();
        assert!(desired_on(&no_model, true, true, false).contains_key("instruction_key:tab"));
    }

    #[test]
    fn never_an_instruction_key_on_linux() {
        let s = with_instruction_key(danywhere_core::settings::PostProcessMode::Always);
        assert!(!desired_on(&s, true, true, true).contains_key("instruction_key:tab"));
    }

    /// Linux (user, 2026-11-28): its instruction shortcut is the second
    /// factory combination, a hold shortcut registered all along; a
    /// recording registers nothing more there, so nothing is registered or
    /// unregistered while one runs.
    #[test]
    fn on_linux_a_recording_registers_nothing_more_with_the_factory_instruction_key() {
        let linux = danywhere_core::append_text::KeyPlatform::Linux;
        let mut s =
            with_instruction_key(danywhere_core::settings::PostProcessMode::WithInstructionKey);
        s.start_keys = danywhere_core::start_keys::factory_start_keys_on(linux);
        s.hold_keys = danywhere_core::start_keys::factory_hold_keys_on(linux);
        s.instruction_keys = danywhere_core::instruction_keys::factory_instruction_keys_on(linux);
        assert!(!s.instruction_keys.is_empty());
        assert_eq!(
            desired_on(&s, true, true, true),
            desired_on(&s, false, true, true)
        );
    }

    #[test]
    fn an_instruction_key_on_a_start_shortcuts_combination_is_not_taken_apart() {
        let (start, _) = factory_keys();
        let mut s =
            with_instruction_key(danywhere_core::settings::PostProcessMode::WithInstructionKey);
        s.instruction_keys[0].shortcut = start.to_string();
        let recording = desired_on(&s, true, true, false);
        assert!(!recording.contains_key("instruction_key:tab"));
        assert_eq!(keys(&recording, "start_key:start").as_deref(), Some(start));
    }

    // ---- An instruction shortcut while a hold shortcut is held ----------------
    //
    // Found in Dev (2026-11-26): ⌃⌥D held, ⇥ pressed: the press is ⌃⌥⇥, which
    // `tab` alone doesn't match, so the ⇥ reached the application and the
    // instruction was dictated as text.

    /// [`with_instruction_key`] with the hold shortcuts `holds`.
    fn holding(holds: &[&str]) -> AppSettings {
        let mut s =
            with_instruction_key(danywhere_core::settings::PostProcessMode::WithInstructionKey);
        s.hold_keys = holds
            .iter()
            .enumerate()
            .map(|(n, keys)| EndKey {
                id: format!("hold_{n}"),
                shortcut: keys.to_string(),
                ..Default::default()
            })
            .collect();
        s
    }

    /// The combinations registered for instruction shortcut `id` in
    /// `wanted`, its own binding's included.
    fn instruction_combinations(wanted: &Registered, id: &str) -> Vec<String> {
        wanted
            .values()
            .filter(|b| danywhere_core::instruction_keys::instruction_id_of(&b.id) == Some(id))
            .map(|b| b.current_binding.clone())
            .collect()
    }

    fn has_combination(found: &[String], keys: &str) -> bool {
        found
            .iter()
            .any(|combination| danywhere_core::key_sides::identical_press(combination, keys))
    }

    #[test]
    fn while_a_hold_key_is_held_the_instruction_key_is_taken_with_its_modifiers_too() {
        let s = holding(&["ctrl+space", "ctrl+shift+space", "ctrl+option+d"]);
        let found = instruction_combinations(&desired_on(&s, true, true, false), "tab");
        assert_eq!(found.len(), 4, "{found:?}");
        for keys in ["tab", "ctrl+tab", "ctrl+shift+tab", "ctrl+option+tab"] {
            assert!(has_combination(&found, keys), "{keys}: {found:?}");
        }
    }

    #[test]
    fn the_instruction_key_with_a_hold_keys_modifiers_only_while_its_own_is_taken() {
        let s = holding(&["ctrl+space", "ctrl+option+d"]);
        assert!(instruction_combinations(&desired_on(&s, false, true, false), "tab").is_empty());
        assert!(instruction_combinations(&desired_on(&s, true, true, true), "tab").is_empty());
        let mut never = s.clone();
        never.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
        assert!(instruction_combinations(&desired_on(&never, true, true, false), "tab").is_empty());
    }

    #[test]
    fn the_instruction_key_with_a_hold_keys_modifiers_leaves_another_shortcuts_combination_alone() {
        // An end shortcut on ⌃⇥: ⇥ held with ⌃Space stays that end.
        let mut s = holding(&["ctrl+space", "ctrl+shift+space"]);
        s.end_keys.push(send_key("ctrl+tab"));
        let wanted = desired_on(&s, true, true, false);
        assert_eq!(keys(&wanted, "end_key:send").as_deref(), Some("ctrl+tab"));
        let found = instruction_combinations(&wanted, "tab");
        assert!(!has_combination(&found, "ctrl+tab"), "{found:?}");
        assert!(has_combination(&found, "ctrl+shift+tab"), "{found:?}");
        assert!(has_combination(&found, "tab"), "{found:?}");
    }

    #[test]
    fn every_hold_shortcut_is_taken_whatever_the_mode() {
        let s = with_instruction_key(danywhere_core::settings::PostProcessMode::Never);
        let wanted = desired_on(&s, false, true, false);
        let (_, second) = factory_keys();
        assert_eq!(
            keys(&wanted, "hold_key:hold_no_space").as_deref(),
            Some(second)
        );
    }

    #[test]
    fn the_table_holds_what_was_noted_until_it_is_taken() {
        let mut following = following(&[("transcribe", "ctrl+space")]);
        let taken = following.take_all();
        assert_eq!(taken, vec![binding("transcribe", "ctrl+space")]);
        assert!(following.take_all().is_empty());
    }

    // ---- stepping aside for a key of DanyWhere's (`own_keys`) ----

    fn hears_enter(binding: &ShortcutBinding) -> bool {
        danywhere_core::own_keys::heard_by(
            &binding.current_binding,
            danywhere_core::append_text::AppendKey::Enter,
        )
    }

    /// B records: its end shortcut on Enter, a start shortcut on ⌃Space.
    fn b_records() -> (CallLog, Following) {
        let log = CallLog::default();
        let following = following(&[("transcribe", "ctrl+space"), ("end_key:send", "enter")]);
        (log, following)
    }

    const B: [(&str, &str); 2] = [("transcribe", "ctrl+space"), ("end_key:send", "enter")];

    #[test]
    fn a_shortcut_that_didnt_come_back_is_registered_again_at_once() {
        let mut passes = 0;
        let still = once_more_if_failed(|| {
            passes += 1;
            if passes == 1 {
                vec![("end_key:send".to_string(), "busy".to_string())]
            } else {
                Vec::new()
            }
        });
        assert_eq!((passes, still), (2, Vec::new()));

        let mut passes = 0;
        once_more_if_failed(|| {
            passes += 1;
            Vec::new()
        });
        assert_eq!(passes, 1, "nothing failed, nothing again");

        let mut passes = 0;
        let still = once_more_if_failed(|| {
            passes += 1;
            vec![("end_key:send".to_string(), "busy".to_string())]
        });
        assert_eq!(passes, 2, "once more, not forever");
        assert_eq!(still.len(), 1);
    }

    #[test]
    fn only_the_shortcuts_on_the_key_step_aside_and_no_pass_brings_them_back_meanwhile() {
        let (log, mut following) = b_records();
        let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
        assert_eq!(
            following.take_off(&backend, hears_enter),
            Ok(true),
            "a shortcut was in the way"
        );
        assert_eq!(
            log.all(),
            [
                "tauri: unregister end_key:send enter",
                "let go (tauri): after end_key:send",
            ],
            "let go of before the key goes"
        );
        // The observer's pass in the moment, say: Enter stays off.
        assert_eq!(following.sync(&backend, || target(&B)), None);
        assert_eq!(log.lines(), ["tauri: unregister end_key:send enter"]);

        following.put_back();
        assert_eq!(following.sync(&backend, || target(&B)), Some(Vec::new()));
        assert_eq!(
            log.lines(),
            [
                "tauri: unregister end_key:send enter",
                "tauri: register end_key:send enter",
            ]
        );
        assert_eq!(
            registered_keys(&mut following),
            [
                ("end_key:send".to_string(), "enter".to_string()),
                ("transcribe".to_string(), "ctrl+space".to_string()),
            ]
        );
    }

    #[test]
    fn a_shortcut_whose_recording_ended_in_the_moment_stays_off() {
        let (log, mut following) = b_records();
        let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
        following.take_off(&backend, hears_enter).unwrap();
        following.put_back();
        // The recording ended: only the start shortcut is wanted.
        following.sync(&backend, || target(&B[..1]));
        assert_eq!(log.lines(), ["tauri: unregister end_key:send enter"]);
        assert_eq!(
            registered_keys(&mut following),
            [("transcribe".to_string(), "ctrl+space".to_string())]
        );
    }

    #[test]
    fn a_shortcut_changed_in_the_moment_comes_back_as_it_is_now() {
        let (log, mut following) = b_records();
        let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
        following.take_off(&backend, hears_enter).unwrap();
        following.put_back();
        following.sync(&backend, || {
            target(&[("transcribe", "ctrl+space"), ("end_key:send", "ctrl+enter")])
        });
        assert_eq!(
            log.lines(),
            [
                "tauri: unregister end_key:send enter",
                "tauri: register end_key:send ctrl+enter",
            ]
        );
    }

    #[test]
    fn whether_a_shortcut_lies_on_the_key_is_told_without_taking_it_off() {
        let (log, following) = b_records();
        assert!(following.lies_on(hears_enter), "B's end shortcut on Enter");
        assert!(
            log.all().is_empty(),
            "nothing unregistered: {:?}",
            log.all()
        );
        let nothing = self::following(&[("transcribe", "ctrl+space")]);
        assert!(!nothing.lies_on(hears_enter));
    }

    #[test]
    fn while_a_pass_holds_the_shortcuts_whether_one_lies_on_a_key_isnt_told() {
        let pass = lock(&FOLLOWING);
        let on_another_thread =
            std::thread::spawn(|| lies_on(danywhere_core::append_text::AppendKey::Enter))
                .join()
                .expect("no panic");
        drop(pass);
        assert_eq!(on_another_thread, None, "without waiting for the pass");
    }

    #[test]
    fn nothing_on_the_key_is_nothing_in_its_way() {
        let log = CallLog::default();
        let mut following = following(&[("transcribe", "ctrl+space")]);
        let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
        assert_eq!(following.take_off(&backend, hears_enter), Ok(false));
        assert!(
            log.all().is_empty(),
            "nothing unregistered: {:?}",
            log.all()
        );
    }

    #[test]
    fn a_shortcut_that_cant_be_taken_off_is_an_error_and_the_others_come_back() {
        let log = CallLog::default();
        let mut following = following(&[("end_key:send", "enter"), ("transcribe", "enter")]);
        let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log)
            .refusing_unregister("transcribe");
        assert_eq!(
            following.take_off(&backend, hears_enter),
            Err("transcribe: transcribe refused".to_string())
        );
        following.put_back();
        following.sync(&backend, || {
            target(&[("end_key:send", "enter"), ("transcribe", "enter")])
        });
        assert_eq!(
            log.lines(),
            [
                "tauri: unregister end_key:send enter",
                "tauri: unregister transcribe enter",
                "tauri: register end_key:send enter",
            ]
        );
    }
}
