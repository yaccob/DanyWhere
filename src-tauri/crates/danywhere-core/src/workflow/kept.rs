//! The workflows the lists make, worked out at a change of the settings
//! and kept, so that a press never waits for one: `shortcut::profile_sync`
//! asks for the workflow of the profile that applies now at a recording's
//! start and end, and finds it here.
//!
//! A workflow is kept by what it is made from: the profile's values, the
//! hold time, the system and the keyboard library, compared as values
//! (`==`), never by their text or a hash of it: each read of the settings
//! builds maps of its own (`HashMap`), whose order, and so whose text,
//! differs from the last read's. [`KeptWorkflows::work_out`] makes those of
//! the defaults and of every profile after each stored change of the
//! settings (and at the app's start) and keeps them all, however many there
//! are, until the settings change again; [`KeptWorkflows::of`] gives the
//! one asked for, and makes it then only where nobody did before (the log
//! says so, and what was new).
//!
//! The boxes that don't run are left out (`stored::what_runs`), so that they are
//! there for nobody who runs it.

use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::from_lists::Made;
use super::keys::same_key;
use super::model::Exit;
use super::runnable::Runnable;
use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::transcription_coordinator::Standing;

/// Beside the workflows of the settings as worked out last, at most this
/// many others are kept (a profile's values before a change, which a held
/// key keeps, `app_profiles::HeldKey`, or ones asked for before they were
/// worked out); the one asked for longest ago goes first.
const MOST_OTHERS: usize = 16;

/// A workflow worked out, and whether it may run.
#[derive(Debug)]
pub struct Kept {
    /// Without the boxes that run nowhere.
    pub made: Made,
    /// Where the boxes of [`Self::made`] run.
    pub runnable: Arc<Runnable>,
    /// Whether it runs, or the lists' keys do ([`super::registration::list_bindings`]).
    /// Every one [`make`] gives does: what is wrong with a box stops that alone.
    pub runs: bool,
    /// What a press of each start or hold binding it starts under is
    /// ([`super::roles::all`]), worked out with it, so that a press only
    /// looks it up.
    pub roles: std::collections::HashMap<String, crate::start_keys::Roles>,
    /// What can be recorded in each circle, over every way there.
    pub(crate) phases: super::checks::Phases,
    /// [`Self::has_states`].
    pub states: bool,
    /// [`Self::only_waits`].
    pub waits: Vec<u32>,
    /// The exits whose press comes to DanyWhere (`registration::heard`): with
    /// which keys a recording can be ended here ([`super::without_end`]).
    pub heard: std::collections::HashSet<String>,
    /// [`Self::heard`] while the run by the rules decides, once asked.
    pub(crate) heard_by_state: std::sync::OnceLock<std::collections::HashSet<String>>,
    /// How the key of each start drives its recording that `roles` says
    /// nothing of (`super::states::starts`).
    pub starts: std::collections::HashMap<String, super::Drives>,
    /// The values it was made from: what an end's id means in them
    /// (`end_keys::as_begun`).
    pub values: ProfileValues,
    /// The hold time, system and keyboard library it was made with, so
    /// that the end of a recording that kept it reads its exits' steps as
    /// they were (`stored::end_steps_in`).
    pub made_with: Option<(u64, KeyPlatform, KeyboardImplementation)>,
    /// The library the settings had then, another than the one it was made with
    /// for the fallback (`stored::runs_while`).
    pub in_use: Option<KeyboardImplementation>,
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

impl Eq for Followed {}

/// The workflow the keys of `layer` follow while a recording runs:
/// `followed`'s where it is of that layer, else `fresh`, the one worked out
/// from the settings now (the profile whose keys apply changed, A239).
pub fn during_recording(followed: Option<&Followed>, layer: &str, fresh: Arc<Kept>) -> Arc<Kept> {
    match followed {
        Some(followed) if followed.layer == layer => Arc::clone(&followed.kept),
        _ => fresh,
    }
}

/// The workflows worked out so far, the one asked for last at the end.
#[derive(Debug, Default)]
pub struct KeptWorkflows {
    kept: Mutex<Vec<Entry>>,
    /// The workflow the recording that runs follows ([`Followed`]).
    followed: Mutex<Option<Followed>>,
    /// Which circle without a recording each workflow is in, as the
    /// coordinator said it last.
    standing: Mutex<Standing>,
}

/// A kept workflow.
#[derive(Debug)]
struct Entry {
    kept: Arc<Kept>,
    /// Of the settings as [`KeptWorkflows::work_out`] saw them last: stays.
    current: bool,
    parts: Parts,
}

/// The hash of each value a workflow was made from, by the value's name:
/// only for the log's word on what was new ([`New`]), never for finding a
/// workflow.
type Parts = BTreeMap<String, u64>;

/// What a workflow is made from.
#[derive(Clone, Copy)]
struct MadeFrom<'a> {
    values: &'a ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    in_use: KeyboardImplementation,
}

impl MadeFrom<'_> {
    /// Whether `kept` was made from exactly this.
    fn made(&self, kept: &Kept) -> bool {
        kept.made_with == Some((self.hold_ms, self.platform, self.library))
            && kept.in_use == Some(self.in_use)
            && kept.values == *self.values
    }

    fn make(&self) -> Kept {
        let (platform, library) = (self.platform, self.library);
        let runs = super::stored::runs_while;
        // The stored workflow where it is the lists'.
        let (made, _) = runs(self.values, self.hold_ms, platform, library, self.in_use);
        let made_with = Some((self.hold_ms, platform, library));
        Kept {
            in_use: Some(self.in_use),
            ..Kept::of(made, true, self.values.clone(), made_with)
        }
    }

    fn parts(&self) -> Parts {
        let hash = |text: String| {
            let mut hasher = DefaultHasher::new();
            text.hash(&mut hasher);
            hasher.finish()
        };
        // A JSON value has its maps in their names' order.
        let mut parts: Parts = match serde_json::to_value(self.values) {
            Ok(serde_json::Value::Object(fields)) => fields
                .into_iter()
                .map(|(name, value)| (name, hash(value.to_string())))
                .collect(),
            _ => Parts::new(),
        };
        parts.insert("hold time".to_string(), self.hold_ms);
        parts.insert("system".to_string(), hash(format!("{:?}", self.platform)));
        parts.insert(
            "keyboard library".to_string(),
            hash(format!("{:?}", self.library)),
        );
        parts
    }
}

/// Why a workflow was made when it was asked for: how many were kept, and
/// the names of the values the nearest of them was made with others of.
/// Names of settings only, never what they hold: no key, no name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct New {
    kept: usize,
    parts: Vec<String>,
}

impl New {
    fn of(parts: &Parts, kept: &[Entry]) -> Self {
        let nearest = kept
            .iter()
            .map(|entry| {
                parts
                    .iter()
                    .filter(|(name, hash)| entry.parts.get(*name) != Some(hash))
                    .map(|(name, _)| name.clone())
                    .collect::<Vec<_>>()
            })
            .min_by_key(Vec::len);
        Self {
            kept: kept.len(),
            parts: nearest.unwrap_or_default(),
        }
    }
}

impl std::fmt::Display for New {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.kept == 0 {
            return f.write_str("none was kept yet");
        }
        write!(f, "new against the nearest of {} kept: ", self.kept)?;
        if self.parts.is_empty() {
            // It came in between, or two values that read alike differ.
            return f.write_str("nothing");
        }
        f.write_str(&self.parts.join(", "))
    }
}

/// The workflow `values` make, with whether it may run.
pub fn make(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Kept {
    let from = MadeFrom {
        values,
        hold_ms,
        platform,
        library,
        in_use: library,
    };
    from.make()
}

impl Kept {
    /// `made` with what a press looks up in it.
    pub fn of(
        made: Made,
        runs: bool,
        values: ProfileValues,
        made_with: Option<(u64, KeyPlatform, KeyboardImplementation)>,
    ) -> Self {
        let (made, runnable) = super::stored::what_runs(made);
        let roles = super::roles::all(&made);
        let phases = super::checks::phases_of(&made.workflow);
        let starts = super::states::starts(&made, &phases, &roles);
        let heard = match made_with {
            Some((_, platform, library)) => {
                super::registration::heard(&values, &made, platform, library)
            }
            None => {
                let presses = made.workflow.exits.iter();
                let presses = presses.filter(|exit| exit.on == super::On::Press);
                presses.map(|exit| exit.id.clone()).collect()
            }
        };
        Self {
            states: super::states::has_states(&made.workflow),
            waits: super::complete::changing::waits(&made.workflow),
            made,
            runnable: Arc::new(runnable),
            runs,
            roles,
            phases,
            heard,
            heard_by_state: std::sync::OnceLock::new(),
            starts,
            values,
            made_with,
            in_use: made_with.map(|(_, _, library)| library),
        }
    }

    /// The exits whose press comes to DanyWhere while the run by the rules
    /// decides (`registration::by_state::heard`).
    pub fn heard_by_state(&self) -> &std::collections::HashSet<String> {
        self.heard_by_state.get_or_init(|| match self.made_with {
            Some((_, platform, library)) => {
                super::registration::by_state::heard(&self.values, &self.made, platform, library)
            }
            None => self.heard.clone(),
        })
    }

    /// Whether a person is as good as at rest in `circle`: it was made to
    /// complete the workflow and only waits for the release of the keys an end
    /// left down. Nobody names it, on the overlay, in the tray or in a window.
    pub fn only_waits(&self, circle: u32) -> bool {
        self.waits.contains(&circle)
    }

    /// Whether `circle` is over as soon as a key goes up: the release of one
    /// of the keys `held`, which are down, leads out of it, as a person drew it
    /// or where it [`Self::only_waits`]. The overlay and the tray say nothing
    /// of it.
    pub fn passes(&self, circle: u32, held: &[String]) -> bool {
        let is_down = |keys: &str| held.iter().any(|down| same_key(down, keys));
        let mut out = self.made.workflow.exits_from(circle);
        out.any(|exit| {
            exit.on == super::On::Release
                && exit.to != circle
                && exit.keys.as_deref().is_some_and(is_down)
        })
    }

    /// Whether a dictation in it holds back what is typed (`typed_keys`): an
    /// exit that runs appends it. Else nothing would ever let it out.
    pub fn holds_typed(&self) -> bool {
        self.made.workflow.exits.iter().any(Exit::appends_typed)
    }

    /// Whether what was typed before the exit `id` ended the recording goes
    /// nowhere: the workflow holds it back, and this end doesn't append it. An
    /// end that no exit stands for (a service, the overlay's button) appends it.
    pub fn drops_typed(&self, id: &str) -> bool {
        let mut exits = self.made.workflow.exits.iter();
        let ended = exits.find(|exit| exit.id == id);
        self.holds_typed() && ended.is_some_and(|exit| !exit.appends_typed())
    }

    /// Whether it has another circle without a recording than rest: a key
    /// may only switch there ([`super::states::has_states`]). Never in a
    /// workflow the lists make.
    pub fn has_states(&self) -> bool {
        self.states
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

    /// The coordinator's word on the circle each workflow is in and the keys
    /// down ([`crate::transcription_coordinator::EffectRunner::stands`]).
    pub fn stand(&self, standing: Standing) {
        *self.standing.lock().unwrap_or_else(PoisonError::into_inner) = standing;
    }

    /// Which circle each workflow is in and the keys down.
    pub fn standing(&self) -> Standing {
        self.standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn entries(&self) -> std::sync::MutexGuard<'_, Vec<Entry>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The one made from `from`, which is then the one asked for last, and
    /// one of the settings now where `current`.
    fn find(&self, from: MadeFrom, current: bool) -> Option<Arc<Kept>> {
        let mut entries = self.entries();
        let at = entries.iter().position(|entry| from.made(&entry.kept))?;
        let mut entry = entries.remove(at);
        entry.current |= current;
        let kept = Arc::clone(&entry.kept);
        entries.push(entry);
        Some(kept)
    }

    /// Makes the workflow of `from` and keeps it, as one of the settings
    /// now where `current`; gives the one kept where another thread was
    /// quicker, and what was new.
    fn make_and_keep(&self, from: MadeFrom, current: bool) -> (Arc<Kept>, New) {
        // Outside the lock: a press may ask for another one meanwhile.
        let kept = Arc::new(from.make());
        let parts = from.parts();
        let mut entries = self.entries();
        let new = New::of(&parts, &entries);
        if let Some(entry) = entries.iter_mut().find(|entry| from.made(&entry.kept)) {
            entry.current |= current;
            return (Arc::clone(&entry.kept), new);
        }
        entries.push(Entry {
            kept: Arc::clone(&kept),
            current,
            parts,
        });
        drop_oldest_others(&mut entries);
        (kept, new)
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
        self.find_or_make(settings_now, platform, library).0
    }

    /// [`Self::of`], and what was new where it had to be made.
    pub(crate) fn find_or_make(
        &self,
        settings_now: &AppSettings,
        platform: KeyPlatform,
        library: KeyboardImplementation,
    ) -> (Arc<Kept>, Option<New>) {
        let values = ProfileValues::from_settings(settings_now);
        let from = MadeFrom {
            values: &values,
            hold_ms: settings_now.hold_threshold_ms,
            platform,
            library,
            in_use: settings_now.keyboard_implementation,
        };
        if let Some(kept) = self.find(from, false) {
            return (kept, None);
        }
        let started = Instant::now();
        let (kept, new) = self.make_and_keep(from, false);
        log::debug!(
            "The workflow of the keys wasn't worked out yet ({new}); took {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
        (kept, Some(new))
    }

    /// Whether the defaults or a profile of `settings` have the workflow of
    /// `before` on `platform` with `library`.
    pub fn is_followed(
        &self,
        settings: &AppSettings,
        platform: KeyPlatform,
        library: KeyboardImplementation,
        before: &Kept,
    ) -> bool {
        layers(settings).any(|now| {
            let kept = self.of(&now, platform, library);
            kept.made.workflow == before.made.workflow
        })
    }

    /// Whether the workflow [`Self::of`] would give is kept.
    #[cfg(test)]
    pub(crate) fn is_kept(
        &self,
        settings_now: &AppSettings,
        platform: KeyPlatform,
        library: KeyboardImplementation,
    ) -> bool {
        let from = MadeFrom {
            values: &ProfileValues::from_settings(settings_now),
            hold_ms: settings_now.hold_threshold_ms,
            platform,
            library,
            in_use: settings_now.keyboard_implementation,
        };
        self.find(from, false).is_some()
    }

    /// Works out the workflows of `settings`' defaults and of each of its
    /// profiles on `platform` with each of `libraries`, those not kept yet,
    /// and keeps them all until the next call; returns how long it took.
    pub fn work_out(
        &self,
        settings: &AppSettings,
        platform: KeyPlatform,
        libraries: &[KeyboardImplementation],
    ) -> Duration {
        let started = Instant::now();
        let mut now_kept = Vec::new();
        for now in layers(settings) {
            let values = ProfileValues::from_settings(&now);
            for &library in libraries {
                let from = MadeFrom {
                    values: &values,
                    hold_ms: now.hold_threshold_ms,
                    platform,
                    library,
                    in_use: settings.keyboard_implementation,
                };
                now_kept.push(
                    self.find(from, true)
                        .unwrap_or_else(|| self.make_and_keep(from, true).0),
                );
            }
        }
        let mut entries = self.entries();
        for entry in entries.iter_mut() {
            entry.current = now_kept.iter().any(|kept| Arc::ptr_eq(kept, &entry.kept));
        }
        drop_oldest_others(&mut entries);
        drop(entries);
        started.elapsed()
    }
}

/// `settings` as the defaults have them, and with the values of each profile.
fn layers(settings: &AppSettings) -> impl Iterator<Item = AppSettings> + '_ {
    let layers = std::iter::once(None).chain(settings.profiles.iter().map(Some));
    layers.map(|profile| {
        crate::app_profiles::with_values(settings, profile.map(|profile| &profile.values))
    })
}

/// Lets go of the workflows that aren't of the settings now beyond
/// [`MOST_OTHERS`], the one asked for longest ago first.
fn drop_oldest_others(entries: &mut Vec<Entry>) {
    let others = entries.iter().filter(|entry| !entry.current).count();
    let mut over = others.saturating_sub(MOST_OTHERS);
    entries.retain(|entry| {
        let goes = !entry.current && over > 0;
        over -= usize::from(goes);
        !goes
    });
}
