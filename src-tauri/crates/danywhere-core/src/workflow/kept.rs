//! The workflows the lists make, worked out at a change of the settings
//! and kept, so that a press never waits for one: `shortcut::profile_sync`
//! asks for the workflow of the profile that applies now at a recording's
//! start and end, and finds it here.
//!
//! A workflow is kept by what it is made from: the profile's values, the
//! hold time, the system and the keyboard library. [`KeptWorkflows::work_out`]
//! makes those of the defaults and of every profile after each stored change
//! of the settings (and at the app's start); [`KeptWorkflows::of`] gives the
//! one asked for, and makes it then only where nobody did before (the log
//! says so).
//!
//! A workflow with an error never runs ([`Kept::runs`]): whoever asks gets
//! it all the same, with that word, and goes the way it has for that case.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::checks::{check, errors, CheckContext};
use super::from_lists::Made;
use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, KeyboardImplementation};

/// At most this many workflows are kept; the oldest goes first.
const MOST: usize = 64;

/// A workflow worked out, and whether it may run.
#[derive(Debug)]
pub struct Kept {
    pub made: Made,
    /// No check finds an error in it.
    pub runs: bool,
    /// What a press of each start or hold binding it starts under is
    /// ([`super::roles::all`]), worked out with it, so that a press only
    /// looks it up.
    pub roles: std::collections::HashMap<String, crate::start_keys::Roles>,
    /// The values it was made from: what an end's id means in them
    /// (`end_keys::as_begun`).
    pub values: ProfileValues,
    /// The hold time, system and keyboard library it was made with, so
    /// that the end of a recording that kept it reads its exits' steps as
    /// they were (`stored::end_steps_in`).
    pub made_with: Option<(u64, KeyPlatform, KeyboardImplementation)>,
}

/// The workflow a recording follows while it runs, with the layer
/// (`default` or a profile's id) whose keys it is of: the coordinator says
/// it after every step ([`KeptWorkflows::follow`]), so that the shortcuts
/// registered during the recording, the run and the dictation's end mean
/// one workflow. A change of the same layer's workflow while the recording
/// runs waits for rest; a change of the profile whose keys apply is
/// followed (A239).
#[derive(Debug, Clone)]
pub struct Followed {
    pub layer: String,
    pub kept: Arc<Kept>,
}

impl PartialEq for Followed {
    fn eq(&self, other: &Self) -> bool {
        self.layer == other.layer && Arc::ptr_eq(&self.kept, &other.kept)
    }
}

/// The workflow the keys of `layer` follow while a recording runs:
/// `followed`'s where it is of that layer, else `fresh`, the one worked out
/// from the settings now (the profile whose keys apply changed, A239).
pub fn during_recording(followed: Option<&Followed>, layer: &str, fresh: Arc<Kept>) -> Arc<Kept> {
    match followed {
        Some(followed) if followed.layer == layer => Arc::clone(&followed.kept),
        _ => fresh,
    }
}

/// The workflows worked out so far, newest last.
#[derive(Debug, Default)]
pub struct KeptWorkflows {
    kept: Mutex<Vec<(u64, Arc<Kept>)>>,
    /// The workflow the recording that runs follows ([`Followed`]).
    followed: Mutex<Option<Followed>>,
}

/// What a workflow is made from, as one number.
fn key_of(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    serde_json::to_string(values)
        .unwrap_or_default()
        .hash(&mut hasher);
    hold_ms.hash(&mut hasher);
    format!("{platform:?} {library:?}").hash(&mut hasher);
    hasher.finish()
}

/// The workflow `values` make, with whether it may run.
pub fn make(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Kept {
    // The stored workflow where it is the lists' (`stored::runs`).
    let (made, _) = super::stored::runs(values, hold_ms, platform, library);
    let mut context = CheckContext::new(platform, library);
    context.never_post_processes =
        values.post_process_mode == crate::settings::PostProcessMode::Never;
    let problems = check(&made.workflow, &context);
    let found = errors(&problems);
    if !found.is_empty() {
        log::error!(
            "The workflow of the keys has errors and doesn't run: {:?}",
            found
                .iter()
                .map(|problem| problem.code())
                .collect::<Vec<_>>()
        );
    }
    let runs = found.is_empty();
    let roles = super::roles::all(&made);
    Kept {
        made,
        runs,
        roles,
        values: values.clone(),
        made_with: Some((hold_ms, platform, library)),
    }
}

impl KeptWorkflows {
    pub fn new() -> Self {
        Self::default()
    }

    /// The coordinator's word on the workflow the recording that runs
    /// follows, `None` at rest; whether it changed.
    pub fn follow(&self, followed: Option<Followed>) -> bool {
        let mut slot = self.followed.lock().unwrap_or_else(PoisonError::into_inner);
        let changed = *slot != followed;
        *slot = followed;
        changed
    }

    /// The workflow the recording that runs follows, `None` at rest.
    pub fn followed(&self) -> Option<Followed> {
        self.followed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn find(&self, key: u64) -> Option<Arc<Kept>> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.iter()
            .find(|(other, _)| *other == key)
            .map(|(_, kept)| Arc::clone(kept))
    }

    fn keep(&self, key: u64, workflow: Arc<Kept>) {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(other, _)| *other != key);
        kept.push((key, workflow));
        if kept.len() > MOST {
            let over = kept.len() - MOST;
            kept.drain(..over);
        }
    }

    /// The workflow of `settings_now` (the settings with the values of the
    /// profile that applies now) on `platform` with `library`: the one kept,
    /// else made now.
    pub fn of(
        &self,
        settings_now: &AppSettings,
        platform: KeyPlatform,
        library: KeyboardImplementation,
    ) -> Arc<Kept> {
        let values = ProfileValues::from_settings(settings_now);
        let key = key_of(&values, settings_now.hold_threshold_ms, platform, library);
        if let Some(kept) = self.find(key) {
            return kept;
        }
        let started = Instant::now();
        let kept = Arc::new(make(
            &values,
            settings_now.hold_threshold_ms,
            platform,
            library,
        ));
        log::debug!(
            "The workflow of the keys wasn't worked out yet; took {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
        self.keep(key, Arc::clone(&kept));
        kept
    }

    /// Works out the workflows of `settings`' defaults and of each of its
    /// profiles on `platform` with each of `libraries`, those not kept yet;
    /// returns how long it took.
    pub fn work_out(
        &self,
        settings: &AppSettings,
        platform: KeyPlatform,
        libraries: &[KeyboardImplementation],
    ) -> Duration {
        let started = Instant::now();
        let layers = std::iter::once(None).chain(settings.profiles.iter().map(Some));
        for profile in layers {
            let now =
                crate::app_profiles::with_values(settings, profile.map(|profile| &profile.values));
            let values = ProfileValues::from_settings(&now);
            for &library in libraries {
                let key = key_of(&values, now.hold_threshold_ms, platform, library);
                if self.find(key).is_none() {
                    let kept = make(&values, now.hold_threshold_ms, platform, library);
                    self.keep(key, Arc::new(kept));
                }
            }
        }
        started.elapsed()
    }
}
