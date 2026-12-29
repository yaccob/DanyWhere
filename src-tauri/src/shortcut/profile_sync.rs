//! DanyWhere: the shortcuts follow the profile that applies now (idea 3;
//! user, 2026-11-19, T1 and F3).
//!
//! The shortcuts are profile values (`ProfileValues::bindings`, the start
//! and hold shortcuts `start_keys` and `hold_keys`), and only the profile
//! that applies now has its shortcuts registered: the profile of the
//! application in front while "Choose Profile by Application" is on, else
//! the active one (`app_profiles::profile_now`). Another profile's
//! shortcuts reach the application. Start and hold shortcuts are always
//! registered, each combination once (`start_keys::bindings_to_register`),
//! as long as the workflow has an exit at rest for them.
//! End shortcuts with a key combination are registered only while a
//! recording runs, like Escape, and so are the instruction shortcuts while
//! post-processing can run (`instruction_keys`; each also with each hold
//! shortcut's modifiers, held down with it during a held recording), again
//! those of the profile that applies now
//! (F3: after an application switch during the recording, the new
//! profile's), without those that have exactly a start or hold shortcut's
//! combination: that one's press during a recording is theirs. Where that
//! start or hold shortcut isn't registered itself
//! (`key_combo::registration`), they are, so the press still counts. What
//! is registered at rest and during a recording is the workflow's of the
//! profile that applies now (`workflow::registration::registered_now`,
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

use super::backend::{register_all_as, unregister_all, ShortcutBackend, Unregistered};
use super::work::{app_work, ShortcutWork, WAIT_LIMIT};
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::key_lock::Does;
use danywhere_core::settings::{AppSettings, KeyboardImplementation, ShortcutBinding};
use danywhere_core::transcription_coordinator::Standing;
use danywhere_core::workflow::decide::{is_binding_of_other, said_id, said_keys};
use danywhere_core::workflow::keys_at::StatePhase;
use danywhere_core::workflow::registration::by_state::{self, How, KeysNow};
use danywhere_core::workflow::registration::At;
use danywhere_core::workflow::{Kept, KeptWorkflows};

/// What is registered, by binding id.
pub type Registered = BTreeMap<String, ShortcutBinding>;

/// The shortcuts to have registered now. `settings_now` hold the values of
/// the profile that applies now (`app_profiles::settings_now`); `recording`
/// adds its end shortcuts. The cancel shortcut keeps its own handling
/// (`register_cancel_shortcut`); `service_available` is
/// `delivery::INSERT_SERVICE_AVAILABLE` (see `backend::registers_binding`).
/// The workflow is the one `workflows` kept since the last change of the
/// settings ([`danywhere_core::workflow::KeptWorkflows`]); the app asks
/// [`desired_in`], which knows the layer the keys are of.
#[cfg(test)]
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

/// [`desired`] for the keys of `layer` (the profile whose keys apply now,
/// `app_ports::held_key::keys_and_layer`): during a recording, the
/// workflow the recording follows where it is of that layer
/// (`workflow::during_recording`), with the keys of the values it was made
/// from, so that the shortcuts registered and the run mean one workflow: a
/// change of the same layer's keys during the recording waits for rest,
/// as the run does, and a change of the profile whose keys apply is
/// followed at once (A239).
pub fn desired_in(
    settings_now: &AppSettings,
    layer: &str,
    recording: bool,
    service_available: bool,
    workflows: &KeptWorkflows,
) -> Registered {
    let platform = KeyPlatform::current();
    desired_following(
        settings_now,
        layer,
        recording,
        service_available,
        platform,
        workflows.of(settings_now, platform, settings_now.keyboard_implementation),
        workflows.followed().as_ref(),
        &workflows.standing(),
    )
}

/// [`desired_in`] on `platform`, with `fresh`, the workflow of the
/// settings now, `followed`, the one the recording follows, and
/// `standing`, which circle without a recording each workflow is in.
#[allow(clippy::too_many_arguments)]
pub fn desired_following(
    settings_now: &AppSettings,
    layer: &str,
    recording: bool,
    service_available: bool,
    platform: KeyPlatform,
    fresh: std::sync::Arc<Kept>,
    followed: Option<&danywhere_core::workflow::Followed>,
    standing: &Standing,
) -> Registered {
    let implementation = settings_now.keyboard_implementation;
    let (keys, kept) = meant(settings_now, layer, fresh, followed.filter(|_| recording));
    desired_at(
        &keys,
        recording,
        service_available,
        platform,
        implementation,
        &kept,
        standing.at(&kept),
    )
}

/// The keys of `layer` and the workflow they run: `settings_now` with
/// `fresh`, the workflow of the settings now, unless `followed`, the one a
/// running recording follows, is of that layer
/// (`workflow::during_recording`); then that one, with the keys of the
/// values it was made from.
fn meant<'a>(
    settings_now: &'a AppSettings,
    layer: &str,
    fresh: std::sync::Arc<Kept>,
    followed: Option<&danywhere_core::workflow::Followed>,
) -> (std::borrow::Cow<'a, AppSettings>, std::sync::Arc<Kept>) {
    let kept =
        danywhere_core::workflow::during_recording(followed, layer, std::sync::Arc::clone(&fresh));
    if std::sync::Arc::ptr_eq(&kept, &fresh) {
        return (std::borrow::Cow::Borrowed(settings_now), fresh);
    }
    let mut keys = settings_now.clone();
    kept.values.apply_to(&mut keys);
    (std::borrow::Cow::Owned(keys), kept)
}

/// The keys a press means now and the workflow they run, for the
/// coordinator's roles of a press (`coordinator_effects`): `settings_now`,
/// the keys of `layer` (`app_ports::held_key::keys_and_layer`), and while a
/// recording runs the workflow it follows where it is of that layer, with
/// the keys it was made from, as the shortcuts registered then
/// ([`desired_following`]) and the run mean.
pub fn keys_meant(
    settings_now: &AppSettings,
    layer: &str,
    platform: KeyPlatform,
    workflows: &KeptWorkflows,
) -> (AppSettings, std::sync::Arc<Kept>) {
    let fresh = workflows.of(settings_now, platform, settings_now.keyboard_implementation);
    let followed = workflows.followed();
    let (keys, kept) = meant(settings_now, layer, fresh, followed.as_ref());
    (keys.into_owned(), kept)
}

/// What the Secure Input fallback registers through macOS's system
/// shortcuts (Carbon) while Secure Input silences handy-keys: the shortcuts
/// wanted now, of the profile that applies with `frontmost` in front, worked
/// out for that way ([`desired_with`]).
#[cfg(test)]
pub fn shadows(
    settings: &AppSettings,
    frontmost: Option<&str>,
    recording: bool,
    service_available: bool,
    workflows: &KeptWorkflows,
) -> Registered {
    let now = danywhere_core::app_profiles::settings_now(settings, frontmost);
    let layer = danywhere_core::app_profiles::dictation_profile(settings, frontmost)
        .map(|profile| profile.id.clone())
        .unwrap_or_else(|| settings.active_profile_id.clone());
    shadows_in(&now, &layer, recording, service_available, workflows)
}

/// [`shadows`] for `settings_now`, the keys of `layer`
/// (`app_ports::held_key::keys_and_layer`): during a recording the
/// workflow it follows where it is of that layer, as the shortcuts
/// registered otherwise ([`desired_following`]).
pub fn shadows_in(
    settings_now: &AppSettings,
    layer: &str,
    recording: bool,
    service_available: bool,
    workflows: &KeptWorkflows,
) -> Registered {
    shadows_beside(
        &[],
        settings_now,
        layer,
        recording,
        service_available,
        workflows,
    )
}

/// [`shadows_in`] while the fallback has `registered` registered: one of
/// them whose key is down stays as it is until the key goes up, though the
/// circle that applies now names the key with a side or without. The
/// system knows no side, and it reports the release to nobody once the
/// registration that got the press is gone.
pub fn shadows_beside(
    registered: &[ShortcutBinding],
    settings_now: &AppSettings,
    layer: &str,
    recording: bool,
    service_available: bool,
    workflows: &KeptWorkflows,
) -> Registered {
    let (platform, implementation) = (KeyPlatform::Macos, KeyboardImplementation::Tauri);
    let fresh = workflows.of(settings_now, platform, implementation);
    // The run's workflow is made with the settings' library; the fallback
    // registers with Tauri's, so it takes the workflow of the keys the run
    // kept as Tauri's shortcuts make it: with nothing changed, the one it
    // takes at rest. A workflow a person changed is the same one with
    // every library (`workflow::stored::runs`).
    let followed = workflows
        .followed()
        .filter(|_| recording)
        .map(|followed| in_library(followed, settings_now, platform, implementation, workflows));
    let (keys, kept) = meant(settings_now, layer, fresh, followed.as_ref());
    // A workflow with other circles is a person's, the same one with every
    // library, so its circle holds here too. A key that is down stays until
    // it goes up, as `Following::sync` keeps it.
    let standing = workflows.standing();
    let wanted = desired_at(
        &keys,
        recording,
        service_available,
        platform,
        implementation,
        &kept,
        standing.at(&kept),
    );
    let registered = registered.iter().map(|one| (one.id.clone(), one.clone()));
    if standing.keys().is_some() {
        // The list has the keys down and only what the state waits for.
        let wanted = match recording {
            true => by_state::with_way_out(wanted, &kept.values, &kept, platform, implementation),
            false => wanted,
        };
        return danywhere_core::workflow::registration::keep_held(
            &registered.collect(),
            wanted,
            &standing.held,
        );
    }
    let wanted = danywhere_core::workflow::registration::with_held(
        &kept.values,
        &kept.made,
        wanted,
        &standing.held,
        platform,
        implementation,
    );
    let mut wanted = danywhere_core::workflow::registration::keep_held(
        &registered.collect(),
        wanted,
        &standing.held,
    );
    // Every recording's keys are wanted during one, whichever circle it
    // began in. One a password field keeps to itself is told as stopped, so
    // it is left out where this recording doesn't wait for it.
    let runs_here =
        |run: &danywhere_core::workflow::Followed| std::sync::Arc::ptr_eq(&run.kept, &kept);
    if recording && followed.as_ref().is_none_or(runs_here) {
        let circle = standing.circle_of(&kept);
        let kept_to_itself = |one: &ShortcutBinding| {
            !danywhere_core::key_combo::rules::heard_under_secure_input(&one.current_binding)
        };
        let means_nothing: Vec<String> = wanted
            .values()
            .filter(|one| danywhere_core::key_lock::only_in_another_recording(&kept, circle, one))
            .map(|one| one.id.clone())
            .collect();
        // An instruction shortcut goes with its hold shortcuts' modifiers.
        wanted.retain(|id, one| {
            let own = danywhere_core::instruction_keys::held_along_with(id).unwrap_or(id);
            !(kept_to_itself(one) && means_nothing.iter().any(|gone| gone == own))
        });
    }
    wanted
}

/// The shortcuts a lock of the keys is told by (`key_lock::KeyLock::of`),
/// for `settings_now`, the keys of `layer`: those the Secure Input fallback
/// registers during a recording ([`shadows_in`]) and the cancel shortcut,
/// those it registers only while nothing records (the keys of the circle
/// that applies), the start and hold shortcuts the same workflow has at
/// rest, in their order, and what the keys do in the recording that runs
/// (`key_lock::Does`).
pub fn locked_keys(
    settings_now: &AppSettings,
    layer: &str,
    service_available: bool,
    workflows: &KeptWorkflows,
) -> LockedKeys {
    let mut wanted = shadows_in(settings_now, layer, true, service_available, workflows);
    let cancel = settings_now.bindings.get("cancel").cloned();
    wanted.extend(cancel.map(|cancel| (cancel.id.clone(), cancel)));
    let (keys, kept) = keys_meant(settings_now, layer, KeyPlatform::current(), workflows);
    let values = danywhere_core::profiles::ProfileValues::from_settings(&keys);
    let starts = danywhere_core::workflow::registration::starts_of(&values, &kept);
    let does = match workflows.standing().keys() {
        Some(now) => Does::by_state(&wanted, now),
        None => Does::of(&wanted, &kept, recorded_in(&kept, workflows)),
    };
    // Named too, but no end: none of them is registered while one could end.
    let idle = shadows_in(settings_now, layer, false, service_available, workflows);
    for (id, binding) in idle {
        wanted.entry(id).or_insert(binding);
    }
    LockedKeys {
        wanted,
        starts,
        does,
    }
}

/// What a lock of the keys is told by ([`locked_keys`]).
pub struct LockedKeys {
    wanted: Registered,
    starts: Vec<ShortcutBinding>,
    does: Does,
}

impl LockedKeys {
    /// The lock, `stopped` being the binding ids that don't get through and
    /// `holder` who probably holds the keys.
    pub fn lock(
        &self,
        stopped: &[String],
        holder: Option<&str>,
    ) -> danywhere_core::key_lock::KeyLock {
        danywhere_core::key_lock::KeyLock::of(
            &self.wanted,
            &self.starts,
            &self.does,
            stopped,
            holder,
        )
    }
}

/// The circle the recording that runs began in, where it is one of the
/// workflow `kept`; the one that applies while none runs.
fn recorded_in(kept: &Kept, workflows: &KeptWorkflows) -> Option<u32> {
    let followed = workflows.followed();
    followed
        .is_none_or(|run| run.kept.made.workflow == kept.made.workflow)
        .then(|| workflows.standing().circle_of(kept))
}

/// What the keys do in the recording that runs while the Secure Input
/// fallback registers those of `keys` and the workflow `kept` they run
/// ([`keys_meant`]), for the way out of a recording whose end is stopped
/// (`key_lock::way_out`): asked only while `uncovered` has any.
pub fn done_in_recording(
    uncovered: &[String],
    keys: &AppSettings,
    kept: &Kept,
    service_available: bool,
    workflows: &KeptWorkflows,
) -> Does {
    if uncovered.is_empty() {
        return Does::default();
    }
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::Tauri);
    let standing = workflows.standing();
    if let (at, Some(now)) = (standing.at(kept), standing.keys()) {
        let wanted = desired_at(keys, true, service_available, platform, library, kept, at);
        return Does::by_state(&wanted, now);
    }
    // Which keys are registered during a recording doesn't depend on the
    // circle it came from, only what they do.
    let rest = danywhere_core::workflow::REST;
    let wanted = desired_at(keys, true, service_available, platform, library, kept, rest);
    Does::of(&wanted, kept, recorded_in(kept, workflows))
}

/// `followed` as `library` makes it on `platform`: the same where it was
/// made so, else the workflow of the keys and hold time it was made from.
fn in_library(
    followed: danywhere_core::workflow::Followed,
    settings_now: &AppSettings,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    workflows: &KeptWorkflows,
) -> danywhere_core::workflow::Followed {
    let made_with = followed.kept.made_with;
    if made_with.is_some_and(|(_, p, l)| p == platform && l == library) {
        return followed;
    }
    let mut keys = settings_now.clone();
    followed.kept.values.apply_to(&mut keys);
    if let Some((hold_ms, _, _)) = made_with {
        keys.hold_threshold_ms = hold_ms;
    }
    danywhere_core::workflow::Followed {
        layer: followed.layer,
        kept: workflows.of(&keys, platform, library),
    }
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

/// [`desired_at`] rest, for the tests.
#[cfg(test)]
pub fn desired_with(
    settings_now: &AppSettings,
    recording: bool,
    service_available: bool,
    platform: KeyPlatform,
    implementation: KeyboardImplementation,
    kept: &Kept,
) -> Registered {
    desired_at(
        settings_now,
        recording,
        service_available,
        platform,
        implementation,
        kept,
        danywhere_core::workflow::REST,
    )
}

/// [`desired`] on `platform` through `implementation` with the workflow
/// `kept` of the keys of `settings_now`: what
/// `workflow::registration::registered_now` makes of the bindings the
/// backends register at their start, in `circle`, the one without a
/// recording the workflow is in, or by the state the run by the rules is in.
pub fn desired_at<'a>(
    settings_now: &AppSettings,
    recording: bool,
    service_available: bool,
    platform: KeyPlatform,
    implementation: KeyboardImplementation,
    kept: &Kept,
    at: impl Into<At<'a>>,
) -> Registered {
    danywhere_core::workflow::registration::registered_now(
        super::backend::start_bindings(settings_now, service_available),
        settings_now,
        recording,
        at,
        platform,
        implementation,
        kept,
    )
}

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
#[cfg(test)]
pub fn plan(registered: &Registered, desired: &Registered, frozen: &[String]) -> Plan {
    plan_as(registered, desired, frozen, |_| true)
}

/// [`plan`], where a binding on the same combination counts as unchanged
/// only if `alike` says that it is registered as it is to be, too: held back
/// from the app in front, or not.
pub fn plan_as(
    registered: &Registered,
    desired: &Registered,
    frozen: &[String],
    alike: impl Fn(&ShortcutBinding) -> bool,
) -> Plan {
    let same = |a: &ShortcutBinding, b: Option<&ShortcutBinding>| {
        b.is_some_and(|b| keys_of(a) == keys_of(b)) && alike(a)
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
    /// How each of them is registered, where it doesn't go by its name.
    how: Hows,
    /// The last pass came while the run by the rules recorded secretly
    /// ([`quiet_while_typed`]).
    secret: bool,
    suspended: bool,
    /// The ids taken off for the moment of a key of DanyWhere's
    /// ([`Following::take_off`]): no pass registers them until
    /// [`Following::put_back`].
    aside: Vec<String>,
}

/// How bindings are registered, by their ids (`by_state::how`).
pub type Hows = BTreeMap<String, How>;

/// Where a pass of [`Following::sync`] is to arrive.
pub(crate) struct Target {
    /// The shortcuts to have registered ([`desired`]).
    pub wanted: Registered,
    /// How, while the run by the rules decides; else nothing.
    pub how: Hows,
    /// Those to leave as they are ([`plan`]).
    pub frozen: Vec<String>,
    /// The combinations down that stay registered until they go up
    /// (`workflow::registration::keep_held`).
    pub held: Vec<String>,
    /// For whom, in the log: the application in front or the active profile.
    pub label: String,
}

impl Following {
    pub const fn new() -> Self {
        Self {
            registered: BTreeMap::new(),
            how: BTreeMap::new(),
            secret: false,
            suspended: false,
            aside: Vec::new(),
        }
    }

    /// Records a registration made outside (the backends' start).
    pub fn note_registered(&mut self, binding: &ShortcutBinding) {
        self.how.remove(&binding.id);
        self.registered.insert(binding.id.clone(), binding.clone());
    }

    /// Forgets every registration (the backend is being switched); returns
    /// them.
    pub fn take_all(&mut self) -> Vec<ShortcutBinding> {
        self.how.clear();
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
        target.wanted = danywhere_core::workflow::registration::keep_held(
            &self.registered,
            target.wanted,
            &target.held,
        );
        by_state::keep_how(&self.registered, &self.how, &target.held, &mut target.how);
        let (platform, library) = (KeyPlatform::current(), backend.implementation());
        let how_in = |hows: &Hows, id: &String| hows.get(id).copied().unwrap_or_default();
        let how = target.how;
        let plan = plan_as(&self.registered, &target.wanted, &target.frozen, |one| {
            let (was, is) = (how_in(&self.how, &one.id), how_in(&how, &one.id));
            by_state::alike(one, was, is, platform, library)
        });
        if plan == Plan::default() {
            return None;
        }
        log::debug!(
            "Shortcuts for {}: unregistering {:?}, registering {:?}",
            target.label,
            danywhere_core::workflow::decide::for_the_log(&plan.unregister),
            danywhere_core::workflow::decide::for_the_log(&plan.register)
        );
        // By the rules a key pressed right after another may already mean
        // something: what stands in nobody's way is registered first.
        let in_the_way = |new: &ShortcutBinding| {
            how.is_empty()
                || plan.unregister.iter().any(|old| {
                    let (old_keys, keys) = (&old.current_binding, &new.current_binding);
                    old.id == new.id || danywhere_core::key_sides::same_press(old_keys, keys)
                })
        };
        let (after, first): (Vec<_>, Vec<_>) = plan.register.iter().cloned().partition(in_the_way);
        let mut failed = self.register(backend, &first, &how);
        // One that is gone already (a backend switch) fails harmlessly.
        unregister_all(backend, &plan.unregister, |binding, err| {
            log::debug!("Unregistering {}: {err}", said_id(&binding.id))
        });
        for binding in &plan.unregister {
            self.registered.remove(&binding.id);
            self.how.remove(&binding.id);
        }
        failed.extend(self.register(backend, &after, &how));
        Some(failed)
    }

    /// Registers `bindings`, each as `how` says; those refused, with the
    /// error.
    fn register(
        &mut self,
        backend: &dyn ShortcutBackend,
        bindings: &[ShortcutBinding],
        how: &Hows,
    ) -> Vec<(String, String)> {
        let how = |id: &String| how.get(id).copied().unwrap_or_default();
        let as_said = |binding: &ShortcutBinding| how(&binding.id);
        let report = register_all_as(backend, bindings, as_said, |binding, err| {
            // One key fewer that counts as any other; the system keeps some, and
            // no line says which.
            if is_binding_of_other(&binding.id) {
                return;
            }
            log::warn!(
                "Couldn't register {} ({}): {err}",
                said_id(&binding.id),
                said_keys(binding)
            )
        });
        for binding in report.registered {
            self.how.insert(binding.id.clone(), how(&binding.id));
            self.registered.insert(binding.id.clone(), binding);
        }
        // Nor is one of those worth another pass at once.
        let failed = report.failed.into_iter();
        let failed = failed.filter(|(binding, _)| !is_binding_of_other(&binding.id));
        failed.map(|(binding, err)| (binding.id, err)).collect()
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
        let taken = self.take_off_noting(backend, hears);
        match taken.refused {
            Some(refused) => Err(refused),
            None => Ok(!taken.combinations.is_empty() || !taken.on_their_way.is_empty()),
        }
    }

    /// DanyWhere: [`Following::take_off`], saying the combinations of those
    /// it took off, those before a refusal too, which of them are only on
    /// their way (the backend gave up waiting for it,
    /// [`ShortcutBackend::unregister_noting`]), and the refusal.
    pub fn take_off_noting(
        &mut self,
        backend: &dyn ShortcutBackend,
        hears: impl Fn(&ShortcutBinding) -> bool,
    ) -> danywhere_core::own_keys::TakenOff {
        let off: Vec<ShortcutBinding> = self
            .registered
            .values()
            .filter(|binding| hears(binding))
            .cloned()
            .collect();
        let mut taken = danywhere_core::own_keys::TakenOff::default();
        let mut last = None;
        for binding in off {
            match backend.unregister_noting(&binding) {
                Ok(Unregistered::Off) => taken.combinations.push(binding.current_binding.clone()),
                Ok(Unregistered::OnItsWay(when_off)) => {
                    taken.on_their_way.push(danywhere_core::own_keys::OnItsWay {
                        combination: binding.current_binding.clone(),
                        when_off,
                    })
                }
                Err(err) => {
                    taken.refused = Some(format!("{}: {err}", said_id(&binding.id)));
                    break;
                }
            }
            self.registered.remove(&binding.id);
            self.how.remove(&binding.id);
            self.aside.push(binding.id.clone());
            last = Some(binding);
        }
        // Those taken off are off before the key goes, once for them all.
        if let Some(last) = last {
            backend.let_go(&last);
        }
        taken
    }

    /// DanyWhere: whether a shortcut registered now `hears` a key of
    /// DanyWhere's, without taking it off.
    pub fn lies_on(&self, hears: impl Fn(&ShortcutBinding) -> bool) -> bool {
        self.registered.values().any(hears)
    }

    /// Those registered as any other key that are among `held`, the
    /// combinations down.
    fn others_held(&self, held: &[String]) -> Vec<ShortcutBinding> {
        let others = self
            .registered
            .values()
            .filter(|one| is_binding_of_other(&one.id));
        heard_down(others, held).into_iter().cloned().collect()
    }

    /// Forgets `given_back`, which are off without a pass (`lease`): the next
    /// one registers those still wanted.
    fn forget(&mut self, given_back: &[ShortcutBinding]) {
        for binding in given_back {
            self.registered.remove(&binding.id);
            self.how.remove(&binding.id);
        }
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
            log::debug!("Suspending {}: {err}", said_id(&binding.id))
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

/// macOS's Secure Input began or ended, and what handy-keys missed meanwhile it
/// never tells: a key taken as any other key that counts as down and is read as
/// up is let go of, so that none stays taken from the app in front.
pub fn let_go_of_others_missed(app: &AppHandle) {
    let work = app_work(app);
    let app = app.clone();
    in_order(
        &work,
        &FOLLOWING,
        "let go of missed keys",
        move |following| {
            let held = kept_workflows(&app).standing().held;
            let Some(keys) = app.try_state::<danywhere_core::main_key::MainKeyReleases>() else {
                return;
            };
            for one in lock(following).others_held(&held) {
                if keys.is_up(&one.current_binding) {
                    super::handler::released_unheard(&app, &one);
                }
            }
        },
    );
}

/// The keys `given_back` to the app in front while somebody hung (`lease`) are
/// taken anew, those still wanted. One whose press was heard and that went up
/// meanwhile, which nobody could hear, is let go of first.
pub fn taken_anew(app: &AppHandle, given_back: Vec<ShortcutBinding>) {
    let work = app_work(app);
    let app = app.clone();
    in_order(&work, &FOLLOWING, "take the keys anew", move |following| {
        let held = kept_workflows(&app).standing().held;
        for one in heard_down(&given_back, &held) {
            if !danywhere_platform::keys_down::is_down(&one.current_binding) {
                super::handler::released_unheard(&app, one);
            }
        }
        if let Some(coordinator) =
            app.try_state::<danywhere_core::transcription_coordinator::TranscriptionCoordinator>()
        {
            coordinator.keys_back();
        }
        lock(following).forget(&given_back);
        super::cancel_after_giving_back(&app, &given_back);
        pass(&app, following);
    });
}

/// Those of `bindings` that are among `held`, the combinations down.
fn heard_down<'a>(
    bindings: impl IntoIterator<Item = &'a ShortcutBinding>,
    held: &[String],
) -> Vec<&'a ShortcutBinding> {
    let is_held = |one: &&ShortcutBinding| {
        let mut held = held.iter();
        held.any(|keys| danywhere_core::key_sides::same_press(keys, &one.current_binding))
    };
    bindings.into_iter().filter(is_held).collect()
}

/// Runs `pass`, without a line in the log below Warn where a key may have
/// been typed as such (`danywhere_core::tapped_key_log`): by the rules other
/// keys are registered from a secret recording's press on, and again after
/// its tap, so each typed space would leave its moment there. `phase` says
/// what is recorded now.
fn quiet_while_typed<R>(
    following: &Mutex<Following>,
    phase: impl Fn() -> StatePhase,
    pass: impl FnOnce() -> R,
) -> R {
    let secret = || phase() == StatePhase::Secret;
    let begins = secret();
    let went = lock(following).secret && phase() == StatePhase::Idle;
    let done = match begins || went {
        true => danywhere_core::tapped_key_log::without_lines(pass),
        false => pass(),
    };
    // One that began meanwhile may be typed too.
    lock(following).secret = begins || secret();
    done
}

/// One pass of [`sync_now`] on the shortcuts' thread, [`carry_out`].
fn pass(app: &AppHandle, following: &Mutex<Following>) -> Vec<(String, String)> {
    let phase = || {
        let standing = kept_workflows(app).standing();
        standing.keys().map_or(StatePhase::Idle, KeysNow::phase)
    };
    quiet_while_typed(following, phase, || carry_out(app, following))
}

/// Registers and unregisters what differs. Returns the bindings
/// that could not be registered, with the error. The table is locked only
/// while the backend registers; what is told is told once it is let go.
fn carry_out(app: &AppHandle, following: &Mutex<Following>) -> Vec<(String, String)> {
    let mut table = lock(following);
    // Before reading the settings, as ever (`sync` checks it too).
    if table.suspended {
        return Vec::new();
    }
    let settings = crate::settings_store::get_settings(app);
    let (now, layer, frontmost) = crate::app_ports::held_key::keys_and_layer(app, &settings);
    // DanyWhere: the line about a dictation as it would start now follows
    // the same application, past DanyWhere's own window
    // (`dictation_place::FrontFollowed`); told once the lock is let go.
    let front = frontmost.clone();
    let backend = super::backend::for_implementation(app, settings.keyboard_implementation);
    let failures = table.sync(backend.as_ref(), || {
        let wanted = super::input_method_keys::wanted(app, &now, &layer, |recording| {
            desired_in(
                &now,
                &layer,
                recording,
                danywhere_core::delivery::INSERT_SERVICE_AVAILABLE,
                &kept_workflows(app),
            )
        });
        let standing = kept_workflows(app).standing();
        let (platform, library) = (KeyPlatform::current(), settings.keyboard_implementation);
        Target {
            how: by_state::how(&wanted, standing.keys(), platform, library),
            wanted,
            frozen: crate::app_dictation_keys::released_bindings(),
            held: standing.held,
            label: frontmost
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| "the active profile".to_string()),
        }
    });
    drop(table);
    tell_the_rules(app, &now, &layer);
    // DanyWhere: which circle applies may be another one with the profile.
    crate::app_ports::workflow_circle::tell(app, &now, &layer);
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

/// Where the run by the rules decides, what is registered follows the
/// workflow it runs in, so it has to hear of another one before the next key:
/// at the app's start, and after a change of the settings or of the
/// application in front. A run that stays in its own one for now changes
/// nothing, and so asks for no other pass.
fn tell_the_rules(app: &AppHandle, now: &AppSettings, layer: &str) {
    let coordinator =
        app.try_state::<danywhere_core::transcription_coordinator::TranscriptionCoordinator>();
    let Some(coordinator) = coordinator.filter(|one| one.goes_by_rules()) else {
        return;
    };
    let workflows = kept_workflows(app);
    let (_, kept) = keys_meant(now, layer, KeyPlatform::current(), &workflows);
    if !workflows.standing().keys_are_of(&kept) {
        coordinator.workflow_changed();
    }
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

mod step_aside;
#[cfg(test)]
use step_aside::once_more_if_failed;
pub use step_aside::{lies_on, put_back, take_off, take_off_modifiers};

/// A recording began or ended: its end shortcuts are registered or
/// unregistered on the shortcuts' thread (the coordinator's must not wait
/// for a registration); every pass applies the latest state.
pub fn set_recording(app: &AppHandle, recording: bool) {
    RECORDING.store(recording, Ordering::SeqCst);
    sync_now(app);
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
/// they still hold `tried` (a newer choice stays), and the shortcuts follow
/// it again.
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
                let id = said_id(&id);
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
/// application, looked at every `FRONT_APP_POLL`. Linux names no other
/// application. On every system the focus of DanyWhere's own windows wakes
/// it too ([`own_window_changed`]): DanyWhere is in front only with one.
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
    app.manage(OwnWindowWake(wake.clone()));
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
fn observe(app: &AppHandle, wake: std::sync::mpsc::Sender<()>) {
    let side = crate::app_ports::AppSide::of(app);
    let spawned = std::thread::Builder::new()
        .name("front-app-poll".into())
        .spawn(move || {
            let mut last = danywhere_platform::window_capture::frontmost_id(&side);
            loop {
                std::thread::sleep(FRONT_APP_POLL);
                let front = danywhere_platform::window_capture::frontmost_id(&side);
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

/// Wakes the observer's worker for DanyWhere's own windows; kept in Tauri's
/// state.
struct OwnWindowWake(std::sync::mpsc::Sender<()>);

/// A window of DanyWhere's own got the focus or lost it: from here the
/// shortcuts follow the profile DanyWhere is assigned to, also where the
/// system tells of the application before the window has the focus, or not
/// at all (a window that opens while DanyWhere is active, Linux). Waits for
/// nothing.
pub fn own_window_changed(app: &AppHandle) {
    if let Some(wake) = app.try_state::<OwnWindowWake>() {
        let _ = wake.0.send(());
    }
}

#[cfg(test)]
mod by_rules_tests;
#[cfg(test)]
mod circle_tests;
#[cfg(test)]
mod password_field_tests;
#[cfg(test)]
mod tests;
