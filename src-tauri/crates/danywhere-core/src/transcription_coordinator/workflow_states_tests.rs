//! Circles without a recording beside rest, the whole way the app goes: a
//! person adds boxes on the page "Workflow" (`stored::edit_layer`), the
//! settings are stored and read again, the shortcuts are registered as
//! `shortcut::profile_sync` does (`registration::registered_now`,
//! `registration::keep_held`), keys go down and up on a keyboard that knows
//! only what is registered, and the coordinator's own thread steps
//! ([`handle_step`]) say what happens. On every system with every keyboard
//! library, or with the rules of one where the others differ.

use std::collections::BTreeMap;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

use super::today::HOLD_MS;
use super::workflow_proof::{facts, library_name, system_name, LIBRARIES, SYSTEMS};
use super::*;
use crate::append_text::KeyPlatform;
use crate::key_combo::registration::{key_registration, KeyRegistration};
use crate::key_sides::identical_press;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, KeyboardImplementation, ShortcutBinding};
use crate::workflow::edit::{Edit, Target};
use crate::workflow::{
    stored, Action, CircleChange, Exit, Followed, Kept, KeptWorkflows, On, Step as WorkflowStep,
    REST,
};

#[path = "workflow_states_app_tests.rs"]
pub(super) mod app;
pub(super) use app::App;

pub(super) const WORK: &str = "profile_1795300000001";

/// What follows a start whose microphone didn't open.
const REFUSED: &str = "didn't open";

/// [`App`] behind the lock the test reads it through.
pub(super) struct Shared(Arc<Mutex<App>>);

impl Shared {
    pub(super) fn of(app: App) -> Self {
        Self(Arc::new(Mutex::new(app)))
    }
    /// The same app, for whoever carries out the steps.
    pub(super) fn handle(&self) -> Self {
        Self(self.0.clone())
    }
    pub(super) fn app(&self) -> std::sync::MutexGuard<'_, App> {
        self.0.lock().unwrap()
    }
    pub(super) fn did(&self, what: String) {
        self.app().does(&what);
        self.app().did.push(what.clone());
        self.breaks_at(&what);
    }
    /// Panics where a test says so, once.
    pub(super) fn breaks_at(&self, what: &str) {
        let breaks = self.app().breaks.take_if(|at| what.starts_with(*at));
        assert!(breaks.is_none(), "as the test asked: {what}");
    }
    /// A start: whether the microphone opens.
    pub(super) fn opens(&self, what: &str) -> bool {
        self.did(what.to_string());
        let opens = self.app().opens;
        if !opens {
            self.did(REFUSED.to_string());
        }
        opens
    }
}

/// A copy goes on by itself.
impl Clone for Shared {
    fn clone(&self) -> Self {
        Self(Arc::new(Mutex::new(self.app().clone())))
    }
}

/// A key down: its combination, since when, and the binding its press came
/// under, none where nothing of DanyWhere's heard it.
#[derive(Clone)]
struct Down {
    combo: String,
    since: u64,
    binding: Option<ShortcutBinding>,
    /// The hold time of a key the library holds back from the app in front.
    held_back_for: Option<u64>,
    /// Held back, and handed to the app in front as another key went down: the
    /// library is done with it.
    handed_on: bool,
    /// The profile it was pressed in, where its workflow has no circles
    /// between recordings: its release means nothing in another one.
    only_in: Option<String>,
}

/// The keyboard, the coordinator's thread and the app, on a clock of their
/// own; cloned, it goes on from where it is.
#[derive(Clone)]
pub(super) struct Desk {
    pub shared: Shared,
    /// The coordinator, where it decides ([`Desk::by_the_older_way`]).
    pub older: CoordinatorState,
    pub reported: Reported,
    /// The board of whichever decides, for whoever asks from outside.
    pub board: PhaseBoard,
    /// The run by the rules, where it decides.
    pub control: Option<Box<super::super::by_rules::control::Control<Shared>>>,
    t0: Instant,
    pub now: u64,
    down: Vec<Down>,
    held_back: Option<String>,
    /// Whether a stopped recording is worked on until [`Desk::finish`].
    pub busy: bool,
    /// The keys that reached the app in front.
    pub reached: Vec<String>,
    /// A key down may be taken off: its release isn't reported then.
    pub may_be_taken_off: bool,
    /// How long ago the edge handed in was ([`Self::release_heard_late`]).
    late_ms: u64,
    /// Keys follow each other as they are told, no time between that isn't
    /// said (`by_rules/tests.rs`).
    pub fast: bool,
    /// A key handed to the app in front stands among what happened, too, as
    /// the picture's boxes say it.
    pub tells_passes: bool,
}

impl Desk {
    /// Decided by whoever decides in the app ([`DecidedBy::chosen`]): the
    /// rules, with the waiting states the app keeps. A test of the way back
    /// asks for [`Self::by_the_older_way`].
    pub(super) fn new(
        settings: &AppSettings,
        platform: KeyPlatform,
        library: KeyboardImplementation,
    ) -> Self {
        let mut app = App::new(settings, platform, library);
        assert!(app.kept().runs, "the workflow runs");
        let by_rules = app.by_rules;
        let shared = Shared::of(app);
        let board = PhaseBoard::default();
        let desk = Self {
            shared,
            older: CoordinatorState::new(),
            reported: Reported::on(board.clone()),
            board,
            control: None,
            // Behind the real clock, which some steps still read.
            t0: Instant::now() - Duration::from_secs(1800),
            now: 0,
            down: Vec::new(),
            held_back: None,
            busy: false,
            reached: Vec::new(),
            may_be_taken_off: false,
            late_ms: 0,
            fast: false,
            tells_passes: false,
        };
        match by_rules {
            true => desk.by_rules(),
            false => desk,
        }
    }

    /// The same desk, still at rest, where the coordinator decides, as with
    /// `DANYWHERE_BY_RULES=0`: for the tests of the way back and those that
    /// hold the two against each other.
    pub(super) fn by_the_older_way(mut self) -> Self {
        let app = self.shared.app().clone().by_the_older_way();
        self.shared = Shared::of(app);
        self.board = PhaseBoard::default();
        self.reported = Reported::on(self.board.clone());
        self.older = CoordinatorState::new();
        self.control = None;
        self
    }

    /// The coordinator, for a test that looks into it.
    pub(super) fn coordinator(&mut self) -> &mut CoordinatorState {
        assert!(self.control.is_none(), "the rules decide at this desk");
        &mut self.older
    }

    /// How often whoever decides came apart: the run beside the coordinator
    /// from it, or the run by the rules from what is recorded.
    pub(super) fn differed(&self) -> u32 {
        match &self.control {
            Some(control) => control.rules.torn,
            None => self.older.follow.differed,
        }
    }

    /// The circle the run is in, one with a recording too, while it is in
    /// step.
    pub(super) fn in_circle(&self) -> Option<u32> {
        match &self.control {
            Some(control) => Some(control.rules.state()),
            None => self.older.follow.circle(),
        }
    }

    /// The shortcut registered now that `combo` is.
    pub(super) fn hears(&self, combo: &str) -> Option<ShortcutBinding> {
        let app = self.shared.app();
        let comes_as = app.comes_as(combo);
        let mut all = app.registered.values();
        let found = all.find(|one| identical_press(&one.current_binding, &comes_as));
        found.cloned()
    }

    /// The offer of "Insert" that stands, where the rules decide.
    pub(super) fn offer(&self) -> Option<u32> {
        self.control.as_ref().and_then(|control| control.offers())
    }

    /// The keys whoever decides holds for down.
    pub(super) fn held(&self) -> Vec<String> {
        match &self.control {
            Some(_) => self.shared.app().standing.held.clone(),
            None => self.older.follow.standing().held,
        }
    }

    /// Whether a stopped recording is worked on.
    pub(super) fn is_at_work(&self) -> bool {
        matches!(self.phase(), DictationPhase::Processing { .. })
    }

    /// [`Self::new`] on macOS while another app holds the keys.
    pub(super) fn locked(settings: &AppSettings) -> Self {
        let library = KeyboardImplementation::HandyKeys;
        let desk = Self::new(settings, KeyPlatform::Macos, library);
        {
            let mut app = desk.shared.app();
            app.locks(true);
        }
        desk
    }

    pub(super) fn is_down(&self, combo: &str) -> bool {
        self.down.iter().any(|down| down.combo == combo)
    }

    /// The system repeats `combo`, which is down: another press, to whoever
    /// has it registered now.
    pub(super) fn comes_again(&mut self, combo: &str) {
        match self.hears(combo) {
            Some(binding) => self.edge(&binding, combo, true),
            None => self.reached.push(combo.to_string()),
        }
    }

    pub(super) fn at(&self) -> Instant {
        self.t0 + Duration::from_millis(self.now)
    }

    fn take(&mut self, step: Step) {
        let at = self.at();
        self.shared.app().told.now = self.now;
        let layer = self.shared.app().layer.clone();
        let breaks = self.shared.app().breaks.is_some();
        let steps = catch_unwind(AssertUnwindSafe(|| self.steps(step, at)));
        match steps {
            Err(panic) if !breaks => resume_unwind(panic),
            Err(_) => self.recovers(),
            Ok(()) => {}
        }
        // A pass of the shortcuts that finds another workflow's keys to apply
        // than the run's says so (`profile_sync::tell_the_rules`), as once the
        // held key went; a run that stays in its own for now asks for no other.
        // The coordinator hears of it too (`workflow_circle::tell`).
        if self.control.is_none() && self.shared.app().layer != layer {
            self.steps(Step::Command(Command::WorkflowChanged), at);
        }
        while self.control.is_some() {
            let kept = self.shared.app().kept();
            let before = self.shared.app().standing.clone();
            if before.keys_are_of(&kept) {
                break;
            }
            self.steps(Step::Command(Command::WorkflowChanged), at);
            if self.shared.app().standing == before {
                break;
            }
        }
        if !self.busy && self.is_at_work() {
            self.finish();
        }
    }

    fn steps(&mut self, step: Step, at: Instant) {
        let mut runner = self.shared.handle();
        if let Some(control) = &mut self.control {
            control.runner = runner;
            let command = match step {
                Step::Command(command) => Some(command),
                _ => None,
            };
            control.take(command, at);
        } else {
            self.reported.beside.clock = Some(at);
            handle_step(&mut runner, &mut self.older, &mut self.reported, step);
        }
    }

    /// As the thread does after a step that panicked.
    fn recovers(&mut self) {
        let mut runner = self.shared.handle();
        match &mut self.control {
            Some(control) => control.recover(),
            None => recover_after_panic(&mut runner, &mut self.older, &mut self.reported),
        }
    }

    pub(super) fn command(&mut self, command: Command) {
        self.take(Step::Command(command));
    }

    /// The dictation at work is done.
    pub(super) fn finish(&mut self) {
        let was = std::mem::replace(&mut self.busy, true);
        self.command(Command::ProcessingFinished);
        self.busy = was;
    }

    /// Time passes until `ms`, the coordinator's deadlines and the held-back
    /// press's hold time on the way.
    pub(super) fn until(&mut self, ms: u64) {
        loop {
            let held = self.held_back.as_ref().map(|combo| {
                let down = self.down.iter().find(|down| down.combo == *combo);
                let down = down.expect("held back is down");
                down.since + down.held_back_for.unwrap_or(HOLD_MS)
            });
            let due = self.next_deadline().map(|(at, step)| {
                let at = at.saturating_duration_since(self.t0).as_millis() as u64;
                (at.max(self.now), step)
            });
            match (held, due) {
                (Some(at), due) if at <= ms && due.as_ref().is_none_or(|due| at <= due.0) => {
                    self.now = self.now.max(at);
                    let combo = self.held_back.take().expect("held back");
                    self.tap_through(&combo, TapThroughPhase::Held);
                }
                (_, Some((at, step))) if at <= ms => {
                    self.now = at;
                    self.take(step);
                }
                _ => break,
            }
        }
        self.now = self.now.max(ms);
    }

    pub(super) fn binding_of(&self, combo: &str) -> Option<ShortcutBinding> {
        let down = self.down.iter().find(|down| down.combo == combo)?;
        down.binding.clone()
    }

    fn tap_through(&mut self, combo: &str, phase: TapThroughPhase) {
        let binding = self.binding_of(combo).expect("heard");
        self.command(Command::TapThrough {
            input: InputEvent {
                binding_id: binding.id,
                hotkey_string: combo.to_string(),
                is_pressed: phase == TapThroughPhase::Pressed,
                hold_threshold: Duration::ZERO,
                external: None,
                received_at: self.at(),
                roles: Roles::default(),
            },
            phase,
        });
        if phase == TapThroughPhase::Tapped {
            if self.tells_passes {
                self.shared.app().did.push("pass_key".to_string());
            }
            self.reached.push(combo.to_string());
        }
    }

    /// The edge of `binding`'s key, as `shortcut::handler` hands it on.
    fn edge(&mut self, binding: &ShortcutBinding, combo: &str, is_pressed: bool) {
        let received_at = self.at() - Duration::from_millis(self.late_ms);
        let hold_ms = self.shared.app().settings.hold_threshold_ms;
        let hold_threshold = Duration::from_millis(hold_ms);
        let key = self.shared.app().comes_as(combo);
        let command = if let Some(id) = crate::end_keys::end_id_of(&binding.id) {
            Command::EndKey {
                end_id: id.to_string(),
                key,
                is_pressed,
                hold_threshold,
                received_at,
            }
        } else if let Some(id) = crate::instruction_keys::instruction_id_of(&binding.id) {
            Command::InstructionKey {
                instruction_id: id.to_string(),
                key,
                is_pressed,
                hold_threshold,
                received_at,
            }
        } else {
            Command::Input(InputEvent {
                binding_id: binding.id.clone(),
                hotkey_string: key,
                is_pressed,
                hold_threshold,
                external: None,
                received_at,
                roles: Roles::default(),
            })
        };
        self.command(command);
    }

    pub(super) fn press(&mut self, combo: &str) {
        self.press_after(if self.fast { 0 } else { 40 }, combo);
    }

    pub(super) fn press_after(&mut self, ms: u64, combo: &str) {
        self.until(self.now + ms);
        // Another key hands a held-back press to the app in front.
        if let Some(back) = self.held_back.take() {
            self.tap_through(&back, TapThroughPhase::Tapped);
            let mut down = self.down.iter_mut();
            if let Some(down) = down.find(|down| down.combo == back) {
                down.handed_on = true;
            }
        }
        let only_in = {
            let mut app = self.shared.app();
            (!app.kept().has_states()).then(|| app.layer_name())
        };
        let binding = self.hears(combo);
        let held_back_for = binding.as_ref();
        let held_back_for = held_back_for.and_then(|one| self.shared.app().holds_back(one));
        self.down.push(Down {
            held_back_for,
            handed_on: false,
            combo: combo.to_string(),
            since: self.now,
            binding: binding.clone(),
            only_in,
        });
        let Some(binding) = binding else {
            self.reached.push(combo.to_string());
            return;
        };
        if held_back_for.is_some() && !self.phase().records_shown() {
            self.held_back = Some(combo.to_string());
            self.tap_through(combo, TapThroughPhase::Pressed);
        } else {
            self.edge(&binding, combo, true);
        }
    }

    pub(super) fn release(&mut self, combo: &str) {
        self.release_after(if self.fast { 0 } else { 5 }, combo);
        self.settles();
    }

    /// `combo` goes up; what waits for its release's grace is still to come.
    pub(super) fn release_after(&mut self, ms: u64, combo: &str) {
        self.until(self.now + ms);
        let at = self
            .down
            .iter()
            .rposition(|down| down.combo == combo)
            .unwrap_or_else(|| panic!("{combo} isn't down"));
        let binding = self.binding_of(combo);
        if let Some(binding) = binding {
            // The library reports a release only of what is still registered.
            let only_in = self.down[at].only_in.clone();
            let elsewhere = only_in.is_some_and(|layer| layer != self.shared.app().layer_name());
            let (there, has_states) = {
                let mut app = self.shared.app();
                let has_states = app.kept().has_states();
                let now = app.registered.get(&binding.id);
                let is = |now: &ShortcutBinding| now.current_binding == binding.current_binding;
                (now.is_some_and(is), has_states)
            };
            // An end shortcut's press takes it off with the recording, as
            // ever where no key means anything between recordings.
            let ended = elsewhere || !has_states && !self.records();
            let done = self.down[at].handed_on;
            let fine = there || ended || done || self.may_be_taken_off;
            assert!(fine, "{combo} was taken off while down");
            if !there {
                self.down.remove(at);
                // Nor does it judge a press of one that is gone any more.
                self.held_back.take_if(|back| back == combo);
                return;
            }
            let down = &self.down[at];
            let is_held = |ms| down.since + ms <= self.now;
            let is_a_hold = down.held_back_for.is_some_and(is_held);
            if self.held_back.as_deref() == Some(combo) {
                self.held_back = None;
                self.tap_through(combo, TapThroughPhase::Tapped);
            } else if is_a_hold {
                self.tap_through(combo, TapThroughPhase::Released);
            } else {
                self.edge(&binding, combo, false);
            }
        }
        self.down.remove(at);
    }

    /// `combo` went up `late_ms` ago, and only now anybody says so.
    pub(super) fn release_heard_late(&mut self, combo: &str, late_ms: u64) {
        self.late_ms = late_ms;
        self.release_after(0, combo);
        self.late_ms = 0;
        self.settles();
    }

    pub(super) fn tap(&mut self, combo: &str) {
        self.press(combo);
        self.release(combo);
    }

    /// Escape, which the app takes only during a recording.
    pub(super) fn escape(&mut self) {
        self.until(self.now + 40);
        if self.phase().records_shown() {
            self.command(Command::Cancel);
        } else {
            self.reached.push("escape".to_string());
        }
    }

    pub(super) fn profile(&mut self, layer: Option<&str>) {
        {
            let mut app = self.shared.app();
            app.front = layer.map(str::to_string);
            app.follow_keys();
        }
        self.command(Command::WorkflowChanged);
        self.until(self.now);
    }

    /// The settings are changed and stored.
    pub(super) fn change(&mut self, settings: AppSettings) {
        let mut app = self.shared.app();
        app.settings = settings;
        app.forget_workflows();
        app.sync();
        drop(app);
        self.command(Command::WorkflowChanged);
        self.until(self.now);
    }

    /// What happened since asked last.
    pub(super) fn did(&mut self) -> Vec<String> {
        std::mem::take(&mut self.shared.app().did)
    }

    /// The keys that reached the app in front since asked last.
    pub(super) fn reached(&mut self) -> Vec<String> {
        std::mem::take(&mut self.reached)
    }

    /// The circle without a recording the workflow whose keys apply is in,
    /// as the app reads it.
    pub(super) fn circle(&self) -> u32 {
        let mut app = self.shared.app();
        let kept = app.kept();
        app.standing.circle_of(&kept)
    }

    pub(super) fn records(&self) -> bool {
        matches!(
            self.phase(),
            DictationPhase::Recording { .. } | DictationPhase::Starting
        )
    }

    /// Whether every key that is down and was heard is registered still.
    pub(super) fn hears_every_release(&self) -> bool {
        let app = self.shared.app();
        let down = self.down.iter().filter(|down| !down.handed_on);
        let mut heard = down.filter_map(|down| down.binding.as_ref());
        heard.all(|was| {
            let now = app.registered.get(&was.id);
            now.is_some_and(|now| now.current_binding == was.current_binding)
        })
    }

    /// The combinations registered now.
    pub(super) fn keys(&self) -> Vec<String> {
        let app = self.shared.app();
        let mut keys: Vec<String> = app
            .registered
            .values()
            .map(|binding| binding.current_binding.clone())
            .collect();
        keys.sort();
        keys
    }

    pub(super) fn why(&self) -> Option<CircleChange> {
        self.shared.app().standing.why
    }
}

// ---- The workflows, built on the page ----------------------------------------

/// The factory's settings on `platform`, stored, with a second profile.
pub(super) fn factory(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    let mut settings = crate::settings::get_default_settings_for(&facts(platform));
    settings.keyboard_implementation = library;
    settings.hold_threshold_ms = HOLD_MS;
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    crate::profiles::ensure_profiles(&mut settings);
    stored::settle(&mut settings, platform, None);
    let work = crate::profiles::profile_for_test(&settings, WORK, "Work", |_| {});
    settings.profiles.push(work);
    stored::settle(&mut settings, platform, None);
    settings
}

/// `settings` with `edits` made on the page in `layer`, stored and read
/// again.
pub(super) fn edited(
    settings: &AppSettings,
    layer: &str,
    edits: Vec<Edit>,
    platform: KeyPlatform,
) -> AppSettings {
    edited_by(stored::edit_layer, settings, layer, edits, platform)
}

/// [`edited`], with nothing but the boxes that are drawn.
pub(super) fn drawn_on_the_page(
    settings: &AppSettings,
    layer: &str,
    edits: Vec<Edit>,
    platform: KeyPlatform,
) -> AppSettings {
    edited_by(stored::change_layer, settings, layer, edits, platform)
}

type Changes = fn(
    &mut AppSettings,
    &str,
    &Edit,
    KeyPlatform,
) -> Result<stored::Done, crate::workflow::edit::Refused>;

fn edited_by(
    changes: Changes,
    settings: &AppSettings,
    layer: &str,
    edits: Vec<Edit>,
    platform: KeyPlatform,
) -> AppSettings {
    let mut settings = settings.clone();
    changes(&mut settings, layer, &Edit::Several { edits }, platform)
        .unwrap_or_else(|refused| panic!("the page takes the boxes: {refused}"));
    stored::settle(&mut settings, platform, None);
    let file = serde_json::to_string(&settings).unwrap();
    let mut read: AppSettings = serde_json::from_str(&file).unwrap();
    stored::settle(&mut read, platform, None);
    read
}

pub(super) fn exits(settings: &AppSettings, platform: KeyPlatform) -> Vec<Exit> {
    let library = settings.keyboard_implementation;
    let kept = app::workflow_for(false, settings, platform, library);
    kept.made.workflow.exits.clone()
}

/// The first key of rest whose tap leaves the recording running, and the
/// circle that tap leads to.
pub(super) struct Factory {
    pub key: String,
    /// The recording of a text that runs on.
    pub free: u32,
    /// The press that ends it.
    pub end: Exit,
}

pub(super) fn known(settings: &AppSettings, platform: KeyPlatform) -> Factory {
    use crate::workflow::run::{step, Event, Position};
    let library = settings.keyboard_implementation;
    let kept = app::workflow_for(false, settings, platform, library);
    let workflow = &kept.made.workflow;
    let tapped = |key: &str| {
        let down = step(workflow, &Position::rest(), Event::Press(key), 0).position;
        step(workflow, &down, Event::Release(key), 1)
            .position
            .circle
    };
    let (key, free) = workflow
        .exits_from(REST)
        .filter(|exit| exit.on == On::Press && kept.made.origins.contains_key(&exit.id))
        .filter_map(|exit| exit.keys.clone())
        .map(|key| (key.clone(), tapped(&key)))
        .find(|(_, circle)| *circle != REST)
        .expect("a start that runs on");
    let end = workflow
        .exits_from(free)
        .find(|exit| {
            exit.on == On::Press
                && exit.keys.as_ref() == Some(&key)
                && crate::workflow::complete::testing::rests(&workflow.exits, exit.to)
        })
        .expect("a press ends it")
        .clone();
    Factory { key, free, end }
}

pub(super) fn exit(from: Target, on: On, keys: &str, to: Target) -> Edit {
    Edit::AddExit {
        from,
        on,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        steps: Vec::new(),
        like: None,
    }
}

pub(super) fn doing(edit: Edit, does: &[Action]) -> Edit {
    let Edit::AddExit {
        from,
        on,
        keys,
        ms,
        to,
        like,
        ..
    } = edit
    else {
        unreachable!()
    };
    Edit::AddExit {
        from,
        on,
        keys,
        ms,
        to,
        steps: does.iter().cloned().map(WorkflowStep::of).collect(),
        like,
    }
}

/// A box that ends a recording as `end` does.
pub(super) fn ending(from: Target, keys: &str, to: Target, end: &Exit) -> Edit {
    Edit::AddExit {
        from,
        on: On::Press,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        steps: end.steps.clone(),
        like: Some(end.id.clone()),
    }
}

/// A box that ends a recording as `end` does once `keys` go up.
pub(super) fn letting_go(from: Target, keys: &str, to: Target, end: &Exit) -> Edit {
    let mut edit = ending(from, keys, to, end);
    if let Edit::AddExit { on, .. } = &mut edit {
        *on = On::Release;
    }
    edit
}

pub(super) const REST_: Target = Target::Circle(REST);
/// The circle a key switches to, and its recording.
pub(super) const TWO: Target = Target::New(1);
pub(super) const THREE: Target = Target::New(2);
pub(super) const SWITCH: &str = "ctrl+f9";

/// ⌃F9 leads to a circle and back; there `start` begins a dictation which
/// `end` ends, back in that circle.
pub(super) fn staying(known: &Factory, start: &str, end: &str) -> Vec<Edit> {
    vec![
        exit(REST_, On::Press, SWITCH, TWO),
        exit(TWO, On::Press, SWITCH, REST_),
        doing(
            exit(TWO, On::Press, start, THREE),
            &[Action::StartRecording],
        ),
        ending(THREE, end, TWO, &known.end),
    ]
}

/// Runs `check` on every system this one can change workflows of, with
/// every library; on Linux on all three with `DANYWHERE_EVERY_SYSTEM` set.
pub(super) fn everywhere(check: impl Fn(KeyPlatform, KeyboardImplementation, &str)) {
    let systems = match crate::settings::system_platform() {
        KeyPlatform::Linux if std::env::var_os("DANYWHERE_EVERY_SYSTEM").is_none() => {
            vec![KeyPlatform::Linux]
        }
        _ => SYSTEMS.to_vec(),
    };
    for platform in systems {
        for library in LIBRARIES {
            let name = format!("{} with {}", system_name(platform), library_name(library));
            check(platform, library, &name);
        }
    }
}

fn stopped(known: &Factory, settings: &AppSettings, platform: KeyPlatform) -> String {
    let library = settings.keyboard_implementation;
    let kept = app::workflow_for(false, settings, platform, library);
    let Some(crate::workflow::Origin::Ends(end)) = kept.made.origins.get(&known.end.id) else {
        panic!("the end stands for an end");
    };
    format!("stop_recording as {end:?}")
}

const STARTS: &str = "start_recording";

// ---- What the card asks for --------------------------------------------------

#[test]
fn a_key_switches_and_switches_back_and_records_nothing() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, &known.key, &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        let at_rest = desk.keys();
        assert!(at_rest.contains(&SWITCH.to_string()), "{name}: {at_rest:?}");
        desk.tap(SWITCH);
        let two = desk.circle();
        assert_ne!(two, REST, "{name}");
        assert_eq!(desk.why(), Some(CircleChange::Switched));
        // Exactly the keys of its boxes.
        let mut boxes = vec![SWITCH.to_string(), known.key.clone()];
        boxes.sort();
        assert_eq!(desk.keys(), boxes, "{name}");
        // It stays however long, and a key without a box is the app's.
        desk.until(desk.now + 3_600_000);
        desk.tap("ctrl+f7");
        assert_eq!(desk.reached(), ["ctrl+f7"], "{name}");
        assert_eq!(desk.circle(), two, "{name}");
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}");
        assert_eq!(desk.keys(), at_rest, "{name}");
        assert_eq!(desk.did(), Vec::<String>::new(), "{name}");
        assert_eq!(desk.differed(), 0, "{name}");
    });
}

#[test]
fn two_dictations_one_after_the_other_and_the_circle_stays() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, &known.key, &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        let two = desk.circle();
        for round in 0..3 {
            desk.tap(&known.key);
            assert!(desk.records(), "{name}, {round}");
            assert_eq!(desk.circle(), two, "{name}, {round}");
            desk.tap(&known.key);
            assert!(!desk.records(), "{name}, {round}");
            assert_eq!(desk.circle(), two, "{name}, {round}");
            let expected = [STARTS.to_string(), stopped(&known, &settings, platform)];
            assert_eq!(desk.did(), expected, "{name}, {round}");
        }
        assert_eq!(desk.differed(), 0, "{name}");
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}");
    });
}

/// The existing end box at rest led into another circle: the press ends the
/// recording there too.
#[test]
fn an_end_box_led_into_another_circle_still_ends_the_recording() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = vec![
            Edit::SetTarget {
                exit: known.end.id.clone(),
                to: TWO,
            },
            exit(TWO, On::Press, SWITCH, REST_),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(&known.key);
        desk.tap(&known.key);
        assert!(!desk.records(), "{name}");
        let expected = [STARTS.to_string(), stopped(&known, &settings, platform)];
        assert_eq!(desk.did(), expected, "{name}");
        assert_ne!(desk.circle(), REST, "{name}");
        assert_eq!(desk.why(), Some(CircleChange::Dictation), "{name}");
        assert_eq!(desk.keys(), [SWITCH], "{name}");
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}");
        assert_eq!(desk.differed(), 0, "{name}");
    });
}

/// ⌃F9, then a letter: a dictation in the branch there is, back at rest
/// after it. At rest the letter is the app's.
#[test]
fn a_letter_after_the_prefix_starts_and_at_rest_it_is_typed() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Press, SWITCH, REST_),
            doing(
                exit(TWO, On::Press, "t", Target::Circle(known.free)),
                &[Action::StartRecording],
            ),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap("t");
        assert_eq!(desk.reached(), ["t"], "{name}");
        desk.tap(SWITCH);
        desk.tap("t");
        assert!(desk.records(), "{name}");
        assert_eq!(desk.reached(), Vec::<String>::new(), "{name}");
        desk.tap(&known.key);
        let expected = [STARTS.to_string(), stopped(&known, &settings, platform)];
        assert_eq!(desk.did(), expected, "{name}");
        assert_eq!(desk.circle(), REST, "{name}");
        desk.tap("t");
        assert_eq!(desk.reached(), ["t"], "{name}");
        assert_eq!(desk.differed(), 0, "{name}");
    });
}

/// The same key starts a dictation at rest and a spoken instruction in the
/// other circle, twice.
#[test]
fn the_same_key_starts_an_instruction_in_another_circle() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let Some(spoken_end) = spoken_end(&settings, platform) else {
            panic!("{name}: no end of a spoken instruction");
        };
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Press, SWITCH, REST_),
            doing(
                exit(TWO, On::Press, &known.key, THREE),
                &[Action::StartInstruction],
            ),
            ending(THREE, &known.key, TWO, &spoken_end),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(&known.key);
        desk.tap(&known.key);
        assert_eq!(desk.did()[0], STARTS, "{name}");
        desk.tap(SWITCH);
        let two = desk.circle();
        for _ in 0..2 {
            desk.tap(&known.key);
            assert!(desk.records(), "{name}");
            desk.tap(&known.key);
            let did = desk.did();
            assert_eq!(did[0], "start_instruction", "{name}");
            assert!(did[1].starts_with("stop_recording"), "{name}: {did:?}");
            assert_eq!(did.len(), 2, "{name}: {did:?}");
            assert_eq!(desk.circle(), two, "{name}");
        }
        assert_eq!(desk.differed(), 0, "{name}");
    });
}

/// A press that ends a recording of a spoken instruction in the factory's
/// workflow.
pub(super) fn spoken_end(settings: &AppSettings, platform: KeyPlatform) -> Option<Exit> {
    let library = settings.keyboard_implementation;
    let kept = app::workflow_for(false, settings, platform, library);
    let phases = crate::workflow::phases_of(&kept.made.workflow);
    let exits = &kept.made.workflow.exits;
    exits
        .iter()
        .find(|exit| {
            phases.get(&exit.from) == Some(&crate::workflow::Phase::Instruction)
                && exit.on == On::Press
                && crate::workflow::complete::testing::rests(exits, exit.to)
        })
        .cloned()
}

/// Down it switches, up it switches back; what is dictated meanwhile starts
/// from the circle.
#[test]
fn a_circle_only_while_the_key_is_held() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Release, SWITCH, REST_),
            doing(
                exit(TWO, On::Press, "ctrl+f8", Target::Circle(known.free)),
                &[Action::StartRecording],
            ),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.press(SWITCH);
        assert_ne!(desk.circle(), REST, "{name}");
        desk.until(desk.now + 5_000);
        desk.release(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}");
        assert_eq!(desk.did(), Vec::<String>::new(), "{name}");
        desk.press(SWITCH);
        desk.tap("ctrl+f8");
        assert!(desk.records(), "{name}");
        // Let go of while it records, then cancelled: the circle it came
        // from lasts only while the key is down.
        desk.release(SWITCH);
        desk.escape();
        assert!(!desk.records(), "{name}");
        assert_eq!(desk.circle(), REST, "{name}");
        assert_eq!(desk.differed(), 0, "{name}");
    });
}

/// Escape leads back to the circle the recording came from; without a
/// recording it is the app's. A microphone that doesn't open does the same.
#[test]
fn escape_and_a_microphone_that_doesnt_open_lead_back_to_the_circle() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, "ctrl+f8", &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        let two = desk.circle();
        desk.escape();
        assert_eq!(desk.reached(), ["escape"], "{name}");
        assert_eq!(desk.circle(), two, "{name}");
        desk.tap("ctrl+f8");
        desk.escape();
        assert_eq!(desk.did(), [STARTS, "cancel the recording"], "{name}");
        assert_eq!(desk.circle(), two, "{name}");
        desk.shared.app().opens = false;
        desk.tap("ctrl+f8");
        assert_eq!(desk.did(), [STARTS, REFUSED], "{name}");
        assert!(!desk.records(), "{name}");
        assert_eq!(desk.circle(), two, "{name}");
        desk.shared.app().opens = true;
        desk.tap("ctrl+f8");
        assert!(desk.records(), "{name}");
        desk.tap(&known.key);
        assert_eq!(desk.circle(), two, "{name}");
    });
}

/// A start begins at rest; a changed workflow does, too.
#[test]
fn a_restart_and_a_changed_workflow_begin_at_rest() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, &known.key, &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        assert_ne!(desk.circle(), REST, "{name}");
        let again = Desk::new(&settings, platform, library);
        assert_eq!(again.circle(), REST, "{name}");
        let more = vec![Edit::SetHoldMs { ms: 700 }];
        desk.change(edited(&settings, DEFAULT_PROFILE_ID, more, platform));
        assert_eq!(desk.circle(), REST, "{name}");
        assert_eq!(desk.keys(), again.keys(), "{name}");
        desk.tap(&known.key);
        assert_eq!(desk.did(), [STARTS], "{name}");
    });
}

/// A profile with a workflow of its own keeps its circle while another's
/// keys apply; one that follows the same workflow shares it.
#[test]
fn each_workflow_keeps_its_circle_while_another_profile_applies() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, &known.key, &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        // It follows the defaults' workflow.
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        let two = desk.circle();
        desk.profile(Some(WORK));
        assert_eq!(desk.circle(), two, "{name}: shared");
        // One of its own begins at rest, and each stays where it is.
        desk.profile(None);
        let own = vec![Edit::SetHoldMs { ms: 700 }];
        desk.change(edited(&settings, WORK, own, platform));
        assert_eq!(desk.circle(), two, "{name}: not the one changed");
        desk.profile(Some(WORK));
        assert_eq!(desk.circle(), REST, "{name}: its own");
        desk.tap(&known.key);
        desk.tap(&known.key);
        assert_eq!(desk.circle(), REST, "{name}: its own after a dictation");
        desk.profile(None);
        assert_eq!(desk.circle(), two, "{name}: back");
        desk.did();
        desk.tap(&known.key);
        desk.tap(&known.key);
        assert_eq!(desk.did().len(), 2, "{name}");
        assert_eq!(desk.circle(), two, "{name}: back after a dictation");
        desk.tap(SWITCH);
        desk.profile(Some(WORK));
        desk.tap(SWITCH);
        desk.profile(None);
        assert_eq!(desk.circle(), REST, "{name}");
        desk.profile(Some(WORK));
        assert_ne!(desk.circle(), REST, "{name}");
    });
}

/// A command from outside does in the circle what is drawn there: nothing
/// where no box waits for it, in a recording as between them, and where one
/// ends the recording, back in the circle that one came from.
#[test]
fn a_command_from_outside_does_what_is_drawn_in_the_circle() {
    everywhere(|platform, library, name| {
        let toggle = crate::workflow::TOGGLE;
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, "ctrl+f8", &known.key);
        let without = edited(&settings, DEFAULT_PROFILE_ID, edits.clone(), platform);
        let mut desk = Desk::new(&without, platform, library);
        desk.tap(SWITCH);
        let two = desk.circle();
        desk.commanded(toggle);
        assert_eq!(desk.did(), Vec::<String>::new(), "{name}: not drawn there");
        assert_eq!(desk.circle(), two, "{name}");
        desk.tap("ctrl+f8");
        assert_eq!(desk.did().len(), 1, "{name}");
        desk.commanded(toggle);
        assert!(desk.records(), "{name}: not drawn in its recording");
        assert_eq!(desk.did(), Vec::<String>::new(), "{name}");
        desk.tap(&known.key);
        assert!(!desk.records(), "{name}: its key ends it");
        assert_eq!(desk.did().len(), 1, "{name}");
        assert_eq!(desk.circle(), two, "{name}");
        // Drawn there it starts, drawn in its recording it ends that, and at
        // rest it does as ever.
        let mut edits = edits;
        edits.push(Edit::AddExit {
            from: THREE,
            on: On::Command,
            keys: Some(toggle.to_string()),
            ms: None,
            to: TWO,
            steps: known.end.steps.clone(),
            like: Some(known.end.id.clone()),
        });
        edits.push(Edit::AddExit {
            from: TWO,
            on: On::Command,
            keys: Some(toggle.to_string()),
            ms: None,
            to: THREE,
            steps: vec![WorkflowStep::of(Action::StartRecording)],
            like: None,
        });
        let with = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&with, platform, library);
        desk.commanded(toggle);
        desk.commanded(toggle);
        assert_eq!(desk.did().len(), 2, "{name}: at rest");
        assert_eq!(desk.circle(), REST, "{name}");
        desk.tap(SWITCH);
        for _ in 0..2 {
            desk.commanded(toggle);
            assert!(desk.records(), "{name}");
            desk.commanded(toggle);
            assert!(!desk.records(), "{name}");
            assert_eq!(desk.did().len(), 2, "{name}");
            assert_eq!(desk.circle(), two, "{name}");
        }
    });
}

/// "Back to rest" from the tray or the window: at once, not while a
/// recording runs.
#[test]
fn back_to_rest_from_the_window() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, "ctrl+f8", &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        let at_rest = desk.keys();
        desk.tap(SWITCH);
        let two = desk.circle();
        desk.tap("ctrl+f8");
        desk.command(Command::ToRest);
        assert!(desk.records(), "{name}");
        desk.tap(&known.key);
        assert_eq!(desk.circle(), two, "{name}");
        desk.command(Command::ToRest);
        assert_eq!(desk.circle(), REST, "{name}");
        assert_eq!(desk.why(), Some(CircleChange::ToRest), "{name}");
        assert_eq!(desk.keys(), at_rest, "{name}");
    });
}

/// An end on a key only the new branch has: it ends there on every system,
/// on Linux too, and nowhere else.
#[test]
fn an_end_on_a_key_of_its_own_ends_where_it_is_drawn() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, "ctrl+f8", "ctrl+f7");
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        desk.tap("ctrl+f8");
        desk.did();
        desk.tap("ctrl+f7");
        assert!(!desk.records(), "{name}");
        assert_eq!(desk.reached(), Vec::<String>::new(), "{name}");
        assert_eq!(desk.did(), [stopped(&known, &settings, platform)], "{name}");
        // In a dictation from rest the key ends nothing.
        desk.tap(SWITCH);
        desk.tap(&known.key);
        desk.tap("ctrl+f7");
        assert!(desk.records(), "{name}");
    });
}

/// The keyboards of `settings`: free, and on macOS with handy-keys also
/// while another app holds the keys.
fn keyboards(
    settings: &AppSettings,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<(&'static str, Desk)> {
    let mut desks = vec![("free", Desk::new(settings, platform, library))];
    if (platform, library) == (KeyPlatform::Macos, KeyboardImplementation::HandyKeys) {
        desks.push(("locked", Desk::locked(settings)));
    }
    desks
}

/// The page's way to a new branch from rest, "a new box into a new circle"
/// whose recording another key ends as an end there is does: the new key
/// ends it, and the end it is like keeps its own key. On Linux, which
/// registers no key only for a recording in a workflow without other
/// circles, the new key is the app's and its box grey.
#[test]
fn a_new_circle_ends_by_a_key_of_its_own() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        for (start, by) in [
            ("ctrl+f11", "ctrl+f11"),
            ("ctrl+f11", "ctrl+f12"),
            ("f9", "f10"),
        ] {
            let edits = vec![
                doing(
                    exit(REST_, On::Press, start, TWO),
                    &[Action::StartRecording],
                ),
                ending(TWO, by, REST_, &known.end),
            ];
            let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
            let stop = stopped(&known, &settings, platform);
            for (keys, mut desk) in keyboards(&settings, platform, library) {
                let what = format!("{name}, {keys}: {start}, {by}");
                desk.tap(start);
                if !desk.records() {
                    // Where rest asks for a modifier, F9 alone is no key.
                    let (platform, library) = desk.shared.app().machine();
                    let id = crate::workflow::decide::binding_of_exit("x");
                    let how = key_registration(&id, start, platform, library);
                    assert!(!how.registers(), "{what}");
                    assert_eq!(desk.reached(), [start], "{what}");
                    continue;
                }
                desk.tap(by);
                if platform == KeyPlatform::Linux && by != start {
                    assert!(desk.records(), "{what}");
                    assert_eq!(desk.reached(), [by], "{what}");
                    continue;
                }
                assert_eq!(desk.did(), [STARTS.to_string(), stop.clone()], "{what}");
                assert_eq!(desk.reached(), Vec::<String>::new(), "{what}");
                // The end it is like, in its own branch, and the new key
                // does nothing there.
                desk.tap(&known.key);
                if by != start {
                    desk.tap(by);
                    assert!(desk.records(), "{what}");
                }
                desk.tap(&known.key);
                assert_eq!(desk.did(), [STARTS.to_string(), stop.clone()], "{what}");
                assert_eq!(desk.differed(), 0, "{what}");
            }
        }
    });
}

/// Another app holds the keys: the circle, its keys and the way back work
/// through the system's shortcuts too.
#[test]
fn a_circle_works_while_another_app_holds_the_keys() {
    if crate::settings::system_platform() == KeyPlatform::Linux {
        return;
    }
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let settings = factory(platform, library);
    let known = known(&settings, platform);
    let edits = staying(&known, "ctrl+f8", "ctrl+f7");
    let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
    let mut desk = Desk::locked(&settings);
    desk.tap(SWITCH);
    let two = desk.circle();
    assert_ne!(two, REST);
    assert_eq!(desk.keys(), ["ctrl+f8", SWITCH]);
    for _ in 0..2 {
        desk.tap("ctrl+f8");
        desk.tap("ctrl+f7");
        let stop = stopped(&known, &settings, platform);
        assert_eq!(desk.did(), [STARTS.to_string(), stop]);
        assert_eq!(desk.circle(), two);
    }
    desk.tap(SWITCH);
    assert_eq!(desk.circle(), REST);
}

/// The same with a key named with its side, which the system's shortcuts
/// report without: down while the shortcuts change, it stays until it goes
/// up, and it leads there and back.
#[test]
fn a_key_with_its_side_switches_while_another_app_holds_the_keys() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    if crate::settings::system_platform() == KeyPlatform::Linux {
        return;
    }
    const LEFT: &str = "ctrl_left+f9";
    let settings = factory(platform, library);
    let known = known(&settings, platform);
    let edits = vec![
        exit(REST_, On::Press, LEFT, TWO),
        exit(TWO, On::Press, "ctrl_right+f8", REST_),
        doing(exit(TWO, On::Press, LEFT, THREE), &[Action::StartRecording]),
        ending(THREE, "ctrl_left+f7", TWO, &known.end),
    ];
    let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
    for mut desk in [
        Desk::locked(&settings),
        Desk::new(&settings, platform, library),
    ] {
        let as_registered = |desk: &Desk, keys: &str| desk.shared.app().comes_as(keys);
        desk.press(LEFT);
        let mut both = [LEFT, "ctrl_right+f8"].map(|keys| as_registered(&desk, keys));
        both.sort();
        assert_eq!(desk.keys(), both);
        desk.release(LEFT);
        let two = desk.circle();
        assert_ne!(two, REST);
        for _ in 0..2 {
            desk.tap(LEFT);
            assert!(desk.records());
            desk.tap("ctrl_left+f7");
            assert!(!desk.records());
            assert_eq!(desk.circle(), two);
        }
        assert_eq!(desk.did().len(), 4);
        // No box at rest waits for this one: it stays until it is up.
        let back = as_registered(&desk, "ctrl_right+f8");
        desk.press("ctrl_right+f8");
        assert_eq!(desk.circle(), REST);
        assert!(desk.keys().contains(&back));
        desk.release("ctrl_right+f8");
        assert!(!desk.keys().contains(&back));
    }
}

/// A key drawn for either side in one circle and for one side in another:
/// for the system's shortcuts it is one key, and each tap leads on once.
#[test]
fn a_key_of_either_side_and_of_one_side_is_one_key_while_another_app_holds_the_keys() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    if crate::settings::system_platform() == KeyPlatform::Linux {
        return;
    }
    let names = ["ctrl+f9", "ctrl_left+f9", "ctrl_right+f9"];
    let settings = factory(platform, library);
    for first in names {
        for second in names {
            for third in names {
                let edits = vec![
                    exit(REST_, On::Press, first, TWO),
                    exit(TWO, On::Press, second, THREE),
                    exit(THREE, On::Press, third, REST_),
                ];
                let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
                let what = format!("{first}, {second}, {third}");
                let mut desk = Desk::locked(&settings);
                let mut been = Vec::new();
                for _ in 0..6 {
                    desk.tap("ctrl_left+f9");
                    been.push(desk.circle());
                }
                assert_eq!(been[2], REST, "{what}: {been:?}");
                assert_eq!(been[..3], been[3..], "{what}");
                assert!(been[0] != REST && been[1] != REST, "{what}: {been:?}");
                assert_ne!(been[0], been[1], "{what}");
                assert_eq!(desk.reached(), Vec::<String>::new(), "{what}");
            }
        }
    }
    // The same with a recording between two taps.
    let known = known(&settings, platform);
    for first in names {
        for second in names {
            for third in names {
                let edits = vec![
                    exit(REST_, On::Press, first, TWO),
                    doing(
                        exit(TWO, On::Press, second, THREE),
                        &[Action::StartRecording],
                    ),
                    ending(THREE, third, TWO, &known.end),
                    exit(TWO, On::Press, "ctrl+f6", REST_),
                ];
                let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
                let what = format!("{first}, {second}, recording, {third}");
                let mut desk = Desk::locked(&settings);
                desk.tap("ctrl_left+f9");
                let two = desk.circle();
                assert_ne!(two, REST, "{what}");
                for round in 0..2 {
                    desk.tap("ctrl_left+f9");
                    assert!(desk.records(), "{what}, {round}");
                    desk.tap("ctrl_left+f9");
                    assert!(!desk.records(), "{what}, {round}");
                    assert_eq!(desk.circle(), two, "{what}, {round}");
                }
                assert_eq!(desk.did().len(), 4, "{what}");
                assert_eq!(desk.reached(), Vec::<String>::new(), "{what}");
            }
        }
    }
}

/// Named with a side or without, at its press as at its release, a key begins
/// a dictation and one ends it, also while another app holds the keys: whoever
/// presses them has no other way out of that recording.
#[test]
fn a_dictation_ends_by_a_key_with_its_side_whoever_holds_the_keys() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    if crate::settings::system_platform() == KeyPlatform::Linux {
        return;
    }
    let factory = factory(platform, library);
    let known = known(&factory, platform);
    let sides = ["ctrl", "ctrl_left", "ctrl_right"];
    let last = Target::New(3);
    for (at, start) in sides.into_iter().enumerate() {
        for end in sides {
            let up = sides[(at + 1) % sides.len()];
            let (down, ends) = (format!("{start}+f9"), format!("{end}+f8"));
            let edits = vec![
                doing(
                    exit(REST_, On::Press, &down, TWO),
                    &[Action::StartRecording],
                ),
                exit(TWO, On::Release, &format!("{up}+f9"), THREE),
                ending(THREE, &ends, last, &known.end),
                exit(last, On::Release, &format!("{up}+f8"), REST_),
            ];
            let settings = drawn_on_the_page(&factory, DEFAULT_PROFILE_ID, edits, platform);
            for (is, mut desk) in [
                ("locked", Desk::locked(&settings)),
                ("free", Desk::new(&settings, platform, library)),
            ] {
                let what = format!("{is}: {down}, {up}, {ends}");
                for _ in 0..2 {
                    desk.tap(&down);
                    assert!(desk.records(), "{what}");
                    desk.tap(&ends);
                    assert!(!desk.records(), "{what}");
                    assert_eq!(desk.circle(), REST, "{what}");
                    desk.finish();
                }
                assert_eq!(desk.did().len(), 4, "{what}");
                assert_eq!(desk.reached(), Vec::<String>::new(), "{what}");
            }
        }
    }
}

/// A hold time in a circle without a recording passes by itself, a release's
/// grace later: the release that came before it may still be on its way.
#[test]
fn a_hold_time_leads_on_from_a_circle_without_a_recording() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Release, SWITCH, REST_),
            exit(TWO, On::Time, SWITCH, THREE),
            exit(THREE, On::Press, SWITCH, REST_),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}: a tap");
        desk.press(SWITCH);
        let two = desk.circle();
        desk.until(desk.now + HOLD_MS + crate::key_reports::GRACE_MS);
        let three = desk.circle();
        assert!(three != two && three != REST, "{name}: {two} {three}");
        desk.release(SWITCH);
        assert_eq!(desk.circle(), three, "{name}");
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}");
    });
}

/// ⌃F9 leads a running recording on to where a command alone ends it: that
/// box is there for a dictation a command began, and for one a key began it
/// isn't, so that its key still ends it.
#[test]
fn a_way_on_to_where_a_command_alone_ends_is_a_command_s_alone() {
    everywhere(|platform, library, name| {
        if platform == KeyPlatform::Linux {
            return; // It hears no such key during a recording.
        }
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let mut ends = ending(TWO, crate::workflow::TOGGLE, REST_, &known.end);
        if let Edit::AddExit { on, .. } = &mut ends {
            *on = On::Command;
        }
        let edits = vec![
            exit(Target::Circle(known.free), On::Press, SWITCH, TWO),
            ends,
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let stops = |desk: &mut Desk| {
            let did = desk.did();
            did.last()
                .is_some_and(|did| did.starts_with("stop_recording"))
        };
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(&known.key);
        let free = desk.in_circle();
        desk.tap(SWITCH);
        assert_eq!(desk.in_circle(), free, "{name}: not for a key's");
        assert_eq!(desk.reached(), [SWITCH], "{name}: the app gets it");
        desk.tap(&known.key);
        assert!(
            stops(&mut desk) && !desk.records(),
            "{name}: its key ends it"
        );
        let mut desk = Desk::new(&settings, platform, library);
        desk.commanded(crate::workflow::TOGGLE);
        let free = desk.in_circle();
        desk.tap(SWITCH);
        assert_ne!(desk.in_circle(), free, "{name}: for a command's");
        assert!(desk.records(), "{name}: it goes on");
        desk.commanded(crate::workflow::TOGGLE);
        assert!(
            stops(&mut desk) && !desk.records(),
            "{name}: the command ends it"
        );
    });
}

// ---- The whole picture --------------------------------------------------------

/// Plays every box of the picture of `settings` in every state it draws, as
/// `workflow_taken_down::played` does for a workflow without such circles:
/// it does what it says and leads where it leads, a grey one does nothing
/// and its key reaches the app in front. The boxes played, the grey ones
/// among them, and each difference.
fn played(
    settings: &AppSettings,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> (usize, usize, Vec<String>) {
    use super::workflow_taken_down::{leads_to, named, says, ANOTHER_KEY};
    use crate::workflow::diagram::{WorkflowMoves, WorkflowTransition};
    let view = app::worked_out(false, || {
        crate::workflow::view::view(
            settings,
            &crate::profile_layers::Scope::Defaults,
            platform,
            false,
        )
        .expect("the page shows it")
    });
    let diagram = &view.diagram;
    let grey = |one: &WorkflowTransition| {
        one.on == WorkflowMoves::Press
            && one
                .exit
                .as_ref()
                .is_some_and(|exit| view.unregistered.contains(exit))
    };
    let start = Desk::new(settings, platform, library);
    let kept = start.shared.app().kept();
    let (mut boxes, mut greys, mut wrong) = (0, 0, Vec::new());
    let mut reached: BTreeMap<u32, Desk> = BTreeMap::from([(0, start)]);
    let mut queue = std::collections::VecDeque::from([0u32]);
    while let Some(state) = queue.pop_front() {
        let mut here = reached[&state].clone();
        // A key still down that a circle without a recording doesn't wait
        // for isn't drawn; let go of, it changes nothing.
        let drawn = &diagram.states[state as usize].held;
        let down: Vec<String> = here.down.iter().map(|down| down.combo.clone()).collect();
        for combo in down.iter().filter(|combo| !drawn.contains(combo)) {
            let (circle, records) = (here.circle(), here.records());
            here.release(combo);
            if (here.circle(), here.records()) != (circle, records) || !here.did().is_empty() {
                wrong.push(format!(
                    "letting go of {combo} in circle {circle} isn't drawn"
                ));
            }
        }
        let (records, shown) = (here.records(), here.phase().records_shown());
        for one in diagram.transitions.iter().filter(|one| one.from == state) {
            let name = named(diagram, one);
            let mut desk = here.clone();
            desk.did();
            desk.reached();
            match one.on {
                WorkflowMoves::Press if one.keys == crate::workflow::OTHER_KEY => {
                    desk.press(ANOTHER_KEY)
                }
                WorkflowMoves::Press => desk.press(&one.keys),
                WorkflowMoves::Release => desk.release(&one.keys),
                WorkflowMoves::Time => {
                    let down = desk.down.iter().find(|down| down.combo == one.keys);
                    let since = down.unwrap_or_else(|| panic!("{name}: not down")).since;
                    desk.until(since + HOLD_MS);
                }
            }
            boxes += 1;
            let did = desk.did();
            if grey(one) {
                greys += 1;
                if !did.is_empty() || !desk.reached().contains(&one.keys) {
                    wrong.push(format!("{name} is grey, but did {did:?}"));
                }
                continue;
            }
            let mut says = says(one, &kept);
            says.retain(|what| what != "pass_key");
            let leads = leads_to(one, (records, shown));
            let is = (desk.records(), desk.phase().records_shown());
            let to = one.to.unwrap_or(0);
            let circle = diagram.states[to as usize].circle;
            let stands = desk.circle();
            if did != says || is != leads || !leads.0 && stands != circle {
                wrong.push(format!(
                    "{name} says {says:?} and leads to circle {circle}, a recording {leads:?}, \
                     but did {did:?}, in circle {stands}, {is:?}"
                ));
                continue;
            }
            if let std::collections::btree_map::Entry::Vacant(entry) = reached.entry(to) {
                entry.insert(desk);
                queue.push_back(to);
            }
        }
    }
    (boxes, greys, wrong)
}

/// Workflows with circles beside rest, each by its name.
fn pictures(platform: KeyPlatform, library: KeyboardImplementation) -> Vec<(String, AppSettings)> {
    let settings = factory(platform, library);
    let known = known(&settings, platform);
    let free = Target::Circle(known.free);
    let spoken = spoken_end(&settings, platform).expect("an end of an instruction");
    let there = |back: On| {
        vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, back, SWITCH, REST_),
        ]
    };
    let with = |mut edits: Vec<Edit>, more: Vec<Edit>| {
        edits.extend(more);
        edits
    };
    let start =
        |keys: &str, to: Target| doing(exit(TWO, On::Press, keys, to), &[Action::StartRecording]);
    let instruct = doing(
        exit(TWO, On::Press, &known.key, THREE),
        &[Action::StartInstruction],
    );
    let held_only = vec![
        doing(
            exit(TWO, On::Press, "ctrl+f8", THREE),
            &[Action::StartRecording],
        ),
        Edit::AddExit {
            from: THREE,
            on: On::Release,
            keys: Some("ctrl+f8".to_string()),
            ms: None,
            to: TWO,
            steps: known.end.steps.clone(),
            like: Some(known.end.id.clone()),
        },
    ];
    let mut all = vec![
        ("switches only".to_string(), there(On::Press)),
        ("stays".to_string(), staying(&known, &known.key, &known.key)),
        (
            "stays, an instruction".to_string(),
            with(
                there(On::Press),
                vec![instruct, ending(THREE, &known.key, TWO, &spoken)],
            ),
        ),
        (
            "an end led into another circle".to_string(),
            vec![
                Edit::SetTarget {
                    exit: known.end.id.clone(),
                    to: TWO,
                },
                exit(TWO, On::Press, SWITCH, REST_),
            ],
        ),
        (
            "a new circle with an end of its own key".to_string(),
            vec![
                doing(
                    exit(REST_, On::Press, "ctrl+f11", TWO),
                    &[Action::StartRecording],
                ),
                ending(TWO, "ctrl+f12", REST_, &known.end),
            ],
        ),
        (
            "every end let go of led into another circle".to_string(),
            exits(&settings, platform)
                .iter()
                .filter(|exit| {
                    exit.on == On::Release
                        && crate::workflow::complete::testing::rests(
                            &exits(&settings, platform),
                            exit.to,
                        )
                        && exit
                            .steps
                            .iter()
                            .any(|step| step.action == Action::StopRecording)
                })
                .map(|exit| Edit::SetTarget {
                    exit: exit.id.clone(),
                    to: TWO,
                })
                .chain([exit(TWO, On::Press, SWITCH, REST_)])
                .collect(),
        ),
        (
            "a prefix".to_string(),
            with(there(On::Press), vec![start("t", free)]),
        ),
        (
            "a prefix, and no start at rest".to_string(),
            with(
                there(On::Press),
                exits(&settings, platform)
                    .iter()
                    .filter(|exit| exit.from == REST && exit.on == On::Press)
                    .map(|exit| Edit::RemoveExit {
                        exit: exit.id.clone(),
                    })
                    .chain([
                        start("t", THREE),
                        ending(THREE, &known.key, REST_, &known.end),
                    ])
                    .collect(),
            ),
        ),
        (
            "a prefix into the branch there is, without its key at rest".to_string(),
            with(
                there(On::Press),
                exits(&settings, platform)
                    .iter()
                    .filter(|exit| {
                        exit.from == REST
                            && exit.on == On::Press
                            && exit.keys.as_ref() == Some(&known.key)
                    })
                    .map(|exit| Edit::RemoveExit {
                        exit: exit.id.clone(),
                    })
                    .chain([start("t", free)])
                    .collect(),
            ),
        ),
        (
            "while held".to_string(),
            with(there(On::Release), vec![start("ctrl+f8", free)]),
        ),
        (
            "an end of its own key".to_string(),
            staying(&known, "ctrl+f8", "ctrl+f7"),
        ),
        (
            "a dictation while held".to_string(),
            with(there(On::Press), held_only),
        ),
        (
            "an end let go of, on a key pressed in the recording".to_string(),
            with(
                staying(&known, "ctrl+f8", "e"),
                vec![
                    exit(THREE, On::Press, "ctrl+f7", Target::New(3)),
                    letting_go(Target::New(3), "ctrl+f7", TWO, &known.end),
                ],
            ),
        ),
        (
            "two circles, one key".to_string(),
            vec![
                exit(REST_, On::Press, SWITCH, TWO),
                exit(TWO, On::Press, SWITCH, THREE),
                exit(THREE, On::Press, SWITCH, REST_),
                doing(exit(THREE, On::Press, "e", free), &[Action::StartRecording]),
            ],
        ),
    ];
    all.drain(..)
        .map(|(name, edits)| (name, edited(&settings, DEFAULT_PROFILE_ID, edits, platform)))
        .collect()
}

#[test]
fn every_box_of_the_picture_does_what_it_says_in_every_circle() {
    let count = std::cell::Cell::new((0, 0));
    let wrong = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        for (case, settings) in pictures(platform, library) {
            let (boxes, grey, differs) = played(&settings, platform, library);
            count.set((count.get().0 + boxes, count.get().1 + grey));
            wrong.borrow_mut().extend(
                differs
                    .into_iter()
                    .map(|one| format!("{case} on {name}: {one}")),
            );
        }
    });
    eprintln!("{:?} boxes and grey ones", count.get());
    super::workflow_taken_down::none_wrong("the picture", count.get().0, &wrong.borrow());
}

// ---- Any order of keys ---------------------------------------------------------

/// Whether a press and a release of one of the registered keys ends the
/// recording that runs, or of one after another: no recording is left that
/// no key ends.
pub(super) fn a_key_ends_it(desk: &Desk) -> bool {
    let mut desk = desk.clone();
    desk.busy = false;
    let down: Vec<String> = desk.down.iter().map(|down| down.combo.clone()).collect();
    for combo in down {
        desk.release(&combo);
    }
    desk.until(desk.now + 2 * HOLD_MS);
    let mut open = vec![desk];
    for _ in 0..2 {
        let mut next = Vec::new();
        for desk in open {
            if !desk.records() {
                return true;
            }
            for combo in desk.keys() {
                let mut desk = desk.clone();
                desk.tap(&combo);
                if !desk.records() {
                    return true;
                }
                next.push(desk);
            }
        }
        open = next;
    }
    false
}

/// Whether each recording that opened ended once, before the next.
fn begins_and_ends(did: &[String], what: &str) {
    let mut open = false;
    for (at, one) in did.iter().enumerate() {
        match one.as_str() {
            // The cut of a recording to its instruction.
            "start_instruction" if open => {}
            "start_recording" | "start_instruction" | "start_secret" => {
                assert!(!open, "{what}: {did:?}, {at}");
                open = did.get(at + 1).map(String::as_str) != Some(REFUSED);
            }
            "cancel the recording" | "discard_recording" => {
                assert!(open, "{what}: {did:?}, {at}");
                open = false;
            }
            stop if stop.starts_with("stop_recording") => {
                assert!(open, "{what}: {did:?}, {at}");
                open = false;
            }
            _ => {}
        }
    }
    assert!(!open, "{what}: {did:?}");
}

/// Keys pressed, held and let go of in any order, with changes of the
/// profile, Escape, a microphone that doesn't open and dictations still
/// worked on between: every recording that began ends once, some key ends
/// each at any moment, no key is taken off while it is down or there twice
/// ([`App::sync`], [`Desk::release`]), and once every key is up exactly the
/// keys of the circle are registered.
#[test]
fn no_order_of_the_keys_leaves_a_recording_without_an_end() {
    any_order_of_the_keys(2);
}

/// The same, many more of them.
#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn no_order_of_the_keys_leaves_a_recording_without_an_end_at_length() {
    any_order_of_the_keys(60);
}

/// `rounds` orders of forty steps for each workflow, system and library.
fn any_order_of_the_keys(rounds: usize) {
    use crate::workflow::tests::random_lists::Numbers;
    everywhere(|platform, library, name| {
        let mut numbers = Numbers(0x5eed_2026_1224 ^ platform as u64);
        for (case, settings) in pictures(platform, library) {
            // The other profile runs the factory's workflow as its own.
            let own = vec![Edit::SetHoldMs { ms: 700 }];
            let settings = edited(&settings, WORK, own, platform);
            let known = known(&factory(platform, library), platform);
            let keys = [SWITCH, "ctrl+f8", "ctrl+f7", "t", "e", known.key.as_str()];
            for round in 0..rounds {
                let mut desk = Desk::new(&settings, platform, library);
                let mut said = Vec::new();
                for _ in 0..40 {
                    let what = numbers.below(20);
                    let key = keys[numbers.below(keys.len())];
                    let is_down = desk.down.iter().any(|down| down.combo == key);
                    match what {
                        0..=7 if !is_down => {
                            said.push(format!("{key} down"));
                            desk.press(key);
                        }
                        0..=12 if is_down => {
                            said.push(format!("{key} up"));
                            desk.release(key);
                        }
                        13 => {
                            said.push("time".into());
                            desk.until(desk.now + HOLD_MS + 10);
                        }
                        14 => {
                            let to = desk.shared.app().front.is_none().then_some(WORK);
                            said.push(format!("profile {to:?}"));
                            desk.profile(to);
                        }
                        15 => {
                            said.push("escape".into());
                            desk.escape();
                        }
                        16 => {
                            let opens = !desk.shared.app().opens;
                            desk.shared.app().opens = opens;
                            said.push(format!("the microphone opens: {opens}"));
                        }
                        17 => {
                            desk.busy = !desk.busy;
                            said.push(format!("busy {}", desk.busy));
                            if desk.is_at_work() && !desk.busy {
                                desk.finish();
                            }
                        }
                        18 if desk.is_at_work() => {
                            said.push("finished".into());
                            desk.finish();
                        }
                        _ => continue,
                    }
                    let what = format!("{case} on {name}, {round}: {said:?}");
                    if desk.records() {
                        let opens = desk.clone();
                        opens.shared.app().opens = true;
                        assert!(a_key_ends_it(&opens), "{what}: nothing ends it");
                    }
                }
                let what = format!("{case} on {name}, {round}: {said:?}");
                let down: Vec<String> = desk.down.iter().map(|one| one.combo.clone()).collect();
                for combo in down {
                    desk.release(&combo);
                }
                while desk.is_at_work() {
                    desk.finish();
                    desk.busy = false;
                }
                if desk.records() {
                    desk.command(Command::Cancel);
                }
                begins_and_ends(&desk.did(), &what);
                let expected = {
                    let mut app = desk.shared.app();
                    let mut anew = app.clone();
                    anew.standing.held.clear();
                    anew.registered.clear();
                    anew.sync();
                    let anew: Vec<String> = anew.registered.keys().cloned().collect();
                    app.sync();
                    (anew, app.registered.keys().cloned().collect::<Vec<_>>())
                };
                assert_eq!(expected.0, expected.1, "{what}");
            }
        }
    });
}

#[path = "workflow_commands_tests.rs"]
mod commands;

#[path = "workflow_states_changed_tests.rs"]
mod changed;
#[path = "workflow_states_drawn_tests.rs"]
mod drawn;
#[path = "workflow_states_held_tests.rs"]
mod held;
#[path = "workflow_states_remembered_kept_tests.rs"]
mod kept;
#[path = "workflow_states_remembered_tests.rs"]
mod remembered;
