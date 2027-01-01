//! The app around the coordinator at a [`super::Desk`]: the settings, the
//! workflows and the shortcuts registered, by the functions the app's own
//! passes ask (`shortcut::profile_sync`).

use super::*;
use crate::workflow::during_recording;
use crate::workflow::registration::by_state::{
    alike, beside_held, how, keep_how, with_way_out, How,
};
use crate::workflow::registration::{keep_held, library_takes, registered_now, with_held};

/// Works a workflow out for the run by the rules, or for the coordinator, as
/// the app where that one decides: completed for the rules alone, whichever
/// decides by default (`DecidedBy::BY_DEFAULT`). Every test that plays the
/// coordinator, or holds the two against each other, asks here.
pub fn worked_out<T>(by_rules: bool, work_out: impl FnOnce() -> T) -> T {
    use crate::workflow::complete::testing::{switched_off, switched_on};
    match by_rules {
        true => switched_on(work_out),
        false => switched_off(work_out),
    }
}

/// Whether the run by the rules decides in the app: it does, unless a test
/// says otherwise (`DecidedBy::while_it_decides`).
pub fn rules_decide() -> bool {
    DecidedBy::chosen() == DecidedBy::Rules
}

/// The workflow of `keys` for the one of the two that decides ([`worked_out`]).
pub fn workflow_for(
    by_rules: bool,
    keys: &AppSettings,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Arc<Kept> {
    worked_out(by_rules, || {
        KeptWorkflows::default().of(keys, platform, library)
    })
}

/// The app around the coordinator, as `coordinator_effects` and
/// `shortcut::profile_sync` are: it keeps the settings, the workflows and
/// what is registered.
#[derive(Clone)]
pub struct App {
    pub settings: AppSettings,
    /// The profile whose keys apply, none for the defaults.
    pub layer: Option<String>,
    /// The one in front, and the key that may keep the other's keys.
    pub front: Option<String>,
    pub holds: super::super::side_by_side::today::Holds,
    pub platform: KeyPlatform,
    pub library: KeyboardImplementation,
    /// Another app holds the keys (macOS Secure Input): the shortcuts come
    /// through the system's (`profile_sync::shadows_in`).
    pub locked: bool,
    /// No end key gets through then: a start shortcut is the way out
    /// (`key_lock::way_out`).
    pub way_out: bool,
    /// The workflow of each layer asked for, until the settings change.
    pub fresh: BTreeMap<String, Arc<Kept>>,
    /// What each of them is with the system's shortcuts, kept as long.
    pub through_system: Vec<(Arc<Kept>, Arc<Kept>)>,
    pub followed: Option<Followed>,
    pub standing: Standing,
    pub registered: BTreeMap<String, ShortcutBinding>,
    /// How each of them is, where the run by the rules says it.
    pub how: BTreeMap<String, How>,
    /// How often each of them was registered: a key down since before isn't
    /// heard to go up any more.
    pub anew: BTreeMap<String, u32>,
    /// How long a pass takes until the system hears by it, on the desk's
    /// clock, and the one under way: when it is done, and with what. A key is
    /// heard only by what is registered as it goes down.
    pub pass_takes_ms: u64,
    under_way: Option<(u64, Wanted)>,
    /// How long the thread that hears the keys closes a microphone.
    pub discard_takes_ms: u64,
    /// Asked for while that one was under way.
    once_more: bool,
    pub recording: bool,
    /// The run by the rules decides.
    pub by_rules: bool,
    /// The shortcuts follow the lists though the run by the rules decides, as
    /// before it said what it needs.
    pub by_lists: bool,
    /// Whether the microphone opens.
    pub opens: bool,
    /// Whether it is open, where a test says so.
    pub microphone: Option<bool>,
    pub did: Vec<String>,
    /// The key each recording was stopped with, as the app is told it.
    pub ended_with: Vec<String>,
    /// How each of them ended, as the app is told it: with the exit it ended
    /// through, else the workflow it follows (`actions::stop_transcription`).
    pub ended: Vec<Ended>,
    /// The exit told for the next one.
    pub through: Option<(Followed, String)>,
    /// What each of them takes along.
    pub kept: Vec<crate::workflow::orders::KeptKeys>,
    /// The bindings each pass took off and registered.
    pub passes: Vec<(Vec<String>, Vec<String>)>,
    /// The thread's next question or deed of this name panics.
    pub breaks: Option<&'static str>,
    /// Everything it was told, each at its moment (`by_rules/told_tests.rs`).
    pub told: super::super::beside_the_rules::told::Told,
}

/// The end of a recording, the exit it ended through in its workflow, and the
/// workflow it still followed.
pub type Ended = (EndChoice, Option<(Followed, String)>, Option<Followed>);

/// What a pass of the shortcuts is to arrive at, and how each is registered.
type Wanted = (BTreeMap<String, ShortcutBinding>, BTreeMap<String, How>);

impl App {
    /// At rest, the defaults' keys registered, with the workflows of whoever
    /// decides in the app ([`rules_decide`]).
    pub fn new(
        settings: &AppSettings,
        platform: KeyPlatform,
        library: KeyboardImplementation,
    ) -> Self {
        Self::decided(rules_decide(), settings, platform, library)
    }

    fn decided(
        by_rules: bool,
        settings: &AppSettings,
        platform: KeyPlatform,
        library: KeyboardImplementation,
    ) -> Self {
        let mut app = Self {
            settings: settings.clone(),
            layer: None,
            front: None,
            holds: Default::default(),
            platform,
            library,
            locked: false,
            way_out: false,
            fresh: BTreeMap::new(),
            through_system: Vec::new(),
            followed: None,
            standing: Standing::default(),
            registered: BTreeMap::new(),
            how: BTreeMap::new(),
            anew: BTreeMap::new(),
            pass_takes_ms: 0,
            under_way: None,
            discard_takes_ms: 0,
            once_more: false,
            recording: false,
            by_rules,
            by_lists: false,
            opens: true,
            microphone: None,
            did: Vec::new(),
            ended_with: Vec::new(),
            ended: Vec::new(),
            through: None,
            kept: Vec::new(),
            passes: Vec::new(),
            breaks: None,
            told: Default::default(),
        };
        app.sync();
        app
    }

    /// The same app where the run by the rules decides: with its workflows.
    pub fn by_rules(mut self) -> Self {
        if !self.by_rules {
            self.by_rules = true;
            self.forget_workflows();
            self.sync();
        }
        self
    }

    /// The same app at rest where the coordinator decides, as with
    /// `DANYWHERE_BY_RULES=0`.
    pub fn by_the_older_way(self) -> Self {
        let mut app = Self::decided(false, &self.settings, self.platform, self.library);
        app.layer = self.layer;
        app.front = self.front;
        app.locked = self.locked;
        app.way_out = self.way_out;
        app.opens = self.opens;
        app.registered.clear();
        app.passes.clear();
        app.sync();
        app
    }

    /// The settings changed: the workflows are worked out anew.
    pub fn forget_workflows(&mut self) {
        self.fresh.clear();
        self.through_system.clear();
    }

    pub fn keys(&self) -> AppSettings {
        let profile = self.layer.as_ref().map(|id| {
            self.settings
                .profiles
                .iter()
                .find(|one| one.id == *id)
                .unwrap()
        });
        crate::app_profiles::with_values(&self.settings, profile.map(|one| &one.values))
    }

    /// The system and the library the shortcuts come through.
    pub fn machine(&self) -> (KeyPlatform, KeyboardImplementation) {
        let through = if self.locked {
            KeyboardImplementation::Tauri
        } else {
            self.library
        };
        (self.platform, through)
    }

    /// Whether another app holds the keys from now on.
    pub fn locks(&mut self, locked: bool) {
        self.locked = locked;
        self.registered.clear();
        self.sync();
    }

    /// For how long the library holds a press of `binding` back from the app
    /// in front, where it does.
    pub fn holds_back(&self, binding: &ShortcutBinding) -> Option<u64> {
        let (platform, library) = self.machine();
        match self.how.get(&binding.id).copied().unwrap_or_default() {
            How::HeldBack(ms) => Some(ms),
            How::AtOnce => None,
            How::ByName => {
                let keys = &binding.current_binding;
                let how = key_registration(&binding.id, keys, platform, library);
                (how == KeyRegistration::TapThrough).then_some(HOLD_MS)
            }
        }
    }

    /// `combo` as it is reported: the system's shortcuts know no side.
    pub fn comes_as(&self, combo: &str) -> String {
        if self.locked {
            widened(combo)
        } else {
            combo.to_string()
        }
    }

    pub fn layer_name(&self) -> String {
        let default = || DEFAULT_PROFILE_ID.to_string();
        self.layer.clone().unwrap_or_else(default)
    }

    /// The workflow whose keys apply (`profile_sync::keys_meant`).
    pub fn kept(&mut self) -> Arc<Kept> {
        let (layer, fresh) = (self.layer_name(), self.as_stored());
        during_recording(self.followed.as_ref(), &layer, fresh)
    }

    /// The workflow the settings hold for the keys that apply.
    fn as_stored(&mut self) -> Arc<Kept> {
        let layer = self.layer_name();
        if !self.fresh.contains_key(&layer) {
            let of = workflow_for(self.by_rules, &self.keys(), self.platform, self.library);
            self.fresh.insert(layer.clone(), of);
        }
        self.fresh[&layer].clone()
    }

    /// The workflow and the settings of the profile in front, in which the app reads a
    /// command from outside (`signal_handle::workflow_now`), also while a key that is down
    /// keeps the keys of another one.
    pub fn in_front(&mut self) -> (Arc<Kept>, AppSettings) {
        let front = self.front.clone().filter(|id| id != DEFAULT_PROFILE_ID);
        let layer = std::mem::replace(&mut self.layer, front);
        let read = (self.as_stored(), self.keys());
        self.layer = layer;
        read
    }

    /// Whether some layer still has the workflow of `before`
    /// (`KeptWorkflows::is_followed`).
    pub fn is_followed(&self, before: &Kept) -> bool {
        worked_out(self.by_rules, || {
            let (settings, platform) = (&self.settings, self.platform);
            KeptWorkflows::default().is_followed(settings, platform, self.library, before)
        })
    }

    /// One pass of the shortcuts, or one more after the one under way
    /// (`profile_sync::sync_now`).
    pub fn sync(&mut self) {
        if self.under_way.is_some() {
            self.once_more = true;
            return;
        }
        let wanted = self.wanted();
        if self.pass_takes_ms == 0 {
            self.registers(wanted);
        } else if wanted != (self.registered.clone(), self.how.clone()) {
            self.under_way = Some((self.told.now + self.pass_takes_ms, wanted));
        }
    }

    /// The passes that are done by `now`.
    pub fn passes_until(&mut self, now: u64) {
        while let Some((at, wanted)) = self.under_way.take_if(|(at, _)| *at <= now) {
            self.registers(wanted);
            if std::mem::take(&mut self.once_more) {
                self.told.now = at;
                self.sync();
            }
        }
    }

    /// Where a pass that begins now is to arrive (`profile_sync::pass`).
    fn wanted(&mut self) -> Wanted {
        let kept = self.kept();
        let mut keys = self.keys();
        kept.values.apply_to(&mut keys);
        let standing = match self.by_lists {
            true => self.standing.clone().without_keys(),
            false => self.standing.clone(),
        };
        let standing = match self.locked {
            true => standing.in_fallback(),
            false => standing,
        };
        let starting = crate::start_keys::bindings_to_register(&keys.start_keys, &keys.hold_keys);
        let (platform, library) = self.machine();
        let kept = if self.locked {
            let mut known = self.through_system.iter();
            let made = known.find(|(of, _)| Arc::ptr_eq(of, &kept));
            let made = made.map(|(_, made)| made.clone());
            made.unwrap_or_else(|| {
                let made = workflow_for(self.by_rules, &keys, platform, library);
                self.through_system.push((kept, made.clone()));
                made
            })
        } else {
            kept
        };
        let wanted = registered_now(
            starting,
            &keys,
            self.recording,
            standing.at(&kept),
            platform,
            library,
            &kept,
        );
        let by_state = standing.keys();
        let mut wanted = if self.locked && by_state.is_some() {
            match self.recording {
                true => with_way_out(wanted, &kept.values, &kept, platform, library),
                false => wanted,
            }
        } else if self.locked {
            with_held(
                &kept.values,
                &kept.made,
                wanted,
                &standing.held,
                platform,
                library,
            )
        } else {
            wanted
        };
        let mut now = how(&wanted, by_state, platform, library);
        if by_state.is_some() {
            beside_held(&self.registered, &standing.held, &mut wanted, &mut now);
        }
        let wanted = keep_held(&self.registered, wanted, &standing.held);
        keep_how(&self.registered, &self.how, &standing.held, &mut now);
        let mut taken: Vec<String> = Vec::new();
        let wanted: BTreeMap<_, _> = wanted
            .into_iter()
            .map(|(id, mut binding)| {
                if self.locked {
                    binding.current_binding = widened(&binding.current_binding);
                }
                (id, binding)
            })
            .filter(|(id, binding)| {
                let keys = &binding.current_binding;
                // A second one on the same keys is refused as already in use.
                let free = !self.locked || !taken.contains(keys);
                taken.push(keys.clone());
                free && key_registration(id, keys, platform, library).registers()
                    && library_takes(keys, library)
            })
            .collect();
        (wanted, now)
    }

    fn registers(&mut self, (wanted, now): Wanted) {
        let (platform, library) = self.machine();
        let keys_of = |of: &BTreeMap<String, ShortcutBinding>, id: &String| {
            of.get(id).map(|one| one.current_binding.clone())
        };
        let same_how = |id: &String| {
            let how = |of: &BTreeMap<String, How>| of.get(id).copied().unwrap_or_default();
            let binding = wanted.get(id);
            binding.is_none_or(|one| alike(one, how(&self.how), how(&now), platform, library))
        };
        let differs =
            |id: &&String| keys_of(&self.registered, id) != keys_of(&wanted, id) || !same_how(id);
        let off: Vec<String> = self.registered.keys().filter(differs).cloned().collect();
        let on: Vec<String> = wanted.keys().filter(differs).cloned().collect();
        for id in &on {
            *self.anew.entry(id.clone()).or_default() += 1;
        }
        if !off.is_empty() || !on.is_empty() {
            self.passes.push((off, on));
        }
        self.registered = wanted;
        self.how = now;
        for one in self.registered.values() {
            let twice = self
                .registered
                .values()
                .filter(|other| identical_press(&other.current_binding, &one.current_binding))
                .count();
            assert_eq!(twice, 1, "{} is registered twice", one.current_binding);
        }
    }
}

/// `keys` as the fallback asks the system for them while another app holds
/// the keys, and as they come then: either side
/// (`secure_input::plan_fallback_binding`).
fn widened(keys: &str) -> String {
    keys.replace("_left", "").replace("_right", "")
}
