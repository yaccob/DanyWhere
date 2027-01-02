//! DanyWhere: a dictation begun in the profile A, whose instruction shortcut goes on
//! to a spoken instruction, and ended in an application whose profile B doesn't have
//! that shortcut, as a whole: the keys go to the real coordinator, which follows the
//! workflow of the profile whose keys apply, as the app does (`coordinator_effects`),
//! and the text goes to the provider and into the application through the real flow.
//! Letting go of that key counts as letting go of B's first hold shortcut (A578), which
//! asks no language model by itself: the instruction goes to one all the same.

use std::sync::{Arc, Mutex};

use super::changed_workflow::{as_held, edited, factory_keys};
use super::instruction_flow::{script, slot, tone};
use super::*;
use danywhere_core::app_profiles::{
    dictation_profile, settings_now, settle_at_end, CurrentDictation, DictationProfile, HeldKey,
};
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::dictation_flow::instruction::{at_the_end, begin, Cut, InstructionSlot};
use danywhere_core::settings::PostProcessMode;
use danywhere_core::surface::testing::RecordingSurface;
use danywhere_core::transcription_coordinator::{Cancelling, DictationPhase, PhaseChange};
use danywhere_core::workflow::edit::Edit;
use danywhere_core::workflow::{stored, Exit, Followed, Kept, KeptWorkflows, On, Workflow};

mod dictation_key_down_flow;
mod every_end_elsewhere_flow;

const HOLD: Duration = Duration::from_millis(120);
const A: &str = "a";
const A_APP: &str = "org.example.a";
const B_APP: &str = "org.example.b";
/// Each profile's dictation and its instruction shortcut.
const KEYS_OF_A: [&str; 2] = ["ctrl+f1", "ctrl+f11"];
const KEYS_OF_B: [&str; 2] = ["ctrl+f2", "ctrl+f12"];
const SAID: &str = "translate it into Polish";

/// What a person changed in B's workflow.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drawn {
    /// Nothing: it is the lists' own.
    Lists,
    /// Only the hold time.
    HoldTime,
    /// Letting go of the hold shortcut asks no language model, after an instruction
    /// neither.
    HoldNeverAsks,
}

/// What B says about a language model.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Model {
    Ready,
    /// "Never".
    Never,
    /// A provider without its key.
    NoKey,
    /// It asks as in `Ready`, but has no instruction shortcut.
    NoInstruction,
}

/// What may end a recording in B.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Out {
    /// B's end shortcut on Return.
    Return,
    /// B's dictation key held and let go of.
    HoldKey,
    /// The command from outside.
    Command,
    /// "Copy Last Transcript".
    Copy,
    /// ✕ or Escape.
    Cancel,
    /// Back to A, and its dictation key.
    BackToA,
}

/// How the instruction shortcut is used and the recording ends.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    /// Held, and let go of with B in front.
    Held,
    /// The same while A's dictation key is down as well.
    BothHeld,
    /// Tapped with A in front; then B's dictation key is pressed.
    Tapped,
    /// Pressed with A in front and let go of at once with B in front; then the same.
    TappedInto,
    /// Tapped with A in front; then this is done with B in front.
    TappedThen(Out),
    /// All of it in B, with B's own keys: its instruction shortcut held.
    HeldInB,
    /// All of it in B: its dictation key held, its instruction shortcut tapped, and the
    /// dictation key let go of.
    DictationHeldInB,
}

/// The profiles A and B, B as the defaults.
fn profiles(url: &str, drawn: Drawn, model: Model, enters: bool, own_ids: bool) -> AppSettings {
    let mut settings = AppSettings {
        hold_threshold_ms: HOLD.as_millis() as u64,
        profile_auto_by_app: true,
        ..factory_keys(url, PostProcessMode::WithInstructionKey)
    };
    let keys = |values: &mut ProfileValues, [dictates, instructs]: [&str; 2], enters: bool| {
        values.start_keys.truncate(1);
        values.hold_keys.truncate(1);
        values.end_keys.truncate(1);
        values.instruction_keys.truncate(1);
        values.start_keys[0].shortcut = dictates.to_string();
        for end in values.hold_keys.iter_mut().chain(&mut values.end_keys) {
            end.shortcut = dictates.to_string();
            end.append_text = String::new();
        }
        values.hold_keys[0].post_processes = false;
        if enters {
            values.hold_keys[0].append_text = "{Enter}".to_string();
        }
        values.instruction_keys[0].shortcut = instructs.to_string();
        values.instruction_keys[0].append_text = String::new();
    };
    let provider = settings.post_process_provider_id.clone();
    let instructs = settings.instruction_keys.clone();
    let mut b = ProfileValues::from_settings(&settings);
    keys(&mut b, KEYS_OF_B, enters);
    let mut on_return = b.end_keys[0].clone();
    (on_return.id, on_return.shortcut) = ("return".to_string(), "return".to_string());
    on_return.post_processes = false;
    b.end_keys.push(on_return);
    match model {
        Model::Ready => {}
        Model::Never => b.post_process_mode = PostProcessMode::Never,
        Model::NoKey => b.post_process_provider_id = "anthropic".to_string(),
        Model::NoInstruction => b.instruction_keys.clear(),
    }
    b.workflow = None;
    b.apply_to(&mut settings);
    let mut settings = as_held(settings);
    let mut a = danywhere_core::profiles::profile_for_test(&settings, A, "A", |values| {
        values.instruction_keys = instructs;
        keys(values, KEYS_OF_A, false);
        values.post_process_mode = PostProcessMode::WithInstructionKey;
        values.post_process_provider_id = provider;
        let ends = values.hold_keys.iter_mut().chain(&mut values.end_keys);
        let ids = ends.chain(&mut values.instruction_keys);
        let ids = ids.map(|key| &mut key.id);
        for id in ids.chain(values.start_keys.iter_mut().map(|key| &mut key.id)) {
            if own_ids {
                id.push_str("_a");
            }
        }
    });
    a.apps = vec![A_APP.to_string()];
    settings.profiles.push(a);
    stored::settle(&mut settings, KeyPlatform::current(), None);
    let edits = changes(&settings, drawn);
    if edits.is_empty() {
        return settings;
    }
    edited(settings, DEFAULT_PROFILE_ID, Edit::Several { edits })
}

/// The changes that make `drawn` of B's workflow.
fn changes(settings: &AppSettings, drawn: Drawn) -> Vec<Edit> {
    let held = settings.default_values.as_ref().expect("the defaults");
    let workflow = Workflow::from_json(held.workflow.as_ref().unwrap()).unwrap();
    let asks = |exit: &Exit| {
        exit.steps
            .iter()
            .any(super::changed_workflow::post_processes)
    };
    let exits = workflow.exits.iter();
    match drawn {
        Drawn::Lists => Vec::new(),
        Drawn::HoldTime => vec![Edit::SetHoldMs {
            ms: HOLD.as_millis() as u64 + 10,
        }],
        Drawn::HoldNeverAsks => exits
            .filter(|exit| exit.on == On::Release && asks(exit))
            .filter(|exit| exit.keys.as_deref() == Some(KEYS_OF_B[0]))
            .map(|exit| Edit::SetStepsOfEnd {
                exit: exit.id.clone(),
                steps: exit
                    .steps
                    .iter()
                    .filter(|step| !super::changed_workflow::post_processes(step))
                    .cloned()
                    .collect(),
            })
            .collect(),
    }
}

/// What the app holds beside the coordinator.
struct Side {
    settings: AppSettings,
    front: Mutex<&'static str>,
    held: HeldKey,
    workflows: KeptWorkflows,
    current: CurrentDictation,
    /// The offer "Insert" the overlay shows.
    offered: Mutex<Option<u32>>,
    /// The application last in front as the coordinator asked for the workflow, and how
    /// often in a row it was that one.
    looks: Mutex<(&'static str, usize)>,
}

impl Side {
    fn front(&self) -> &'static str {
        *self.front.lock().unwrap()
    }

    /// The keys that apply now, as `app_ports::held_key::keys_and_layer` and
    /// `profile_sync::keys_meant` say them.
    fn keys(&self) -> (AppSettings, Arc<Kept>, String) {
        let front = Some(self.front());
        let applies = settings_now(&self.settings, front);
        let layer = dictation_profile(&self.settings, front)
            .map(|profile| profile.id.clone())
            .unwrap_or_else(|| self.settings.active_profile_id.clone());
        let layer = self.held.keys_layer(&applies, layer);
        let now = self.held.keys_settings(&self.settings, applies);
        let platform = KeyPlatform::current();
        let (now, kept) =
            crate::shortcut::profile_sync::keys_meant(&now, &layer, platform, &self.workflows);
        (now, kept, layer)
    }
}

/// Waits until the coordinator says that it records, or that it no longer does, as long as
/// a busy machine may take, and says whether it came to that.
fn comes_to(coordinator: &TranscriptionCoordinator, records: bool) -> bool {
    let waited = Instant::now();
    while coordinator.phase().records_shown() != records {
        if waited.elapsed() > HOLD * 50 {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

/// The app as the coordinator's executor, as far as this goes (`AppEffects`).
struct App {
    side: Arc<Side>,
    ports: FakePorts,
    slot: &'static InstructionSlot,
    ended: Option<(Followed, String)>,
    /// The profile of the workflow last asked for: both are of one moment, as in
    /// `coordinator_effects`, though the application in front changes in between.
    layer_now: Option<String>,
}

impl EffectRunner for App {
    fn start(&mut self, _binding_id: &str, hotkey: &str) -> bool {
        let (now, _, layer) = self.side.keys();
        let values = ProfileValues::from_settings(&now);
        let own = (layer != DEFAULT_PROFILE_ID).then(|| DictationProfile {
            id: layer.clone(),
            values: values.clone(),
        });
        self.side.current.set(own);
        if self.side.held.holds(hotkey, values) {
            self.side.held.began_in(&layer);
        }
        true
    }

    fn begin_instruction(&mut self, binding_id: &str, id: &str, pressed_at: Instant) -> bool {
        let (stored, front) = (&self.side.settings, Some(self.side.front()));
        let began = self.side.current.settings(stored).instruction_keys;
        if !danywhere_core::instruction_keys::is_taken_now(stored, front, &began, id) {
            return false;
        }
        let cut = Cut {
            session: 1,
            binding_id,
            key_id: id,
            pressed_at,
            settings: self.side.current.settings(stored),
            use_streaming_overlay: false,
            sends_context: false,
            sends_collected: false,
        };
        begin(&self.ports, self.slot, cut)
    }

    fn instruction_key_holds(&mut self, id: &str) {
        let fresh = !self.side.held.is_held();
        let (now, _, layer) = self.side.keys();
        let values = ProfileValues::from_settings(&now);
        if self.side.held.instruction_holds(id, values) && fresh {
            self.side.held.began_in(&layer);
        }
    }

    fn instruction_key_let_go(&mut self) {
        self.side.held.instruction_let_go();
    }

    fn ended_through(&mut self, followed: Followed, exit: String) {
        self.ended = Some((followed, exit));
    }

    /// As `actions::stop_transcription`.
    fn stop(&mut self, binding_id: &str, _hotkey: &str, end: &EndChoice) {
        self.side.held.let_go();
        let (stored, current) = (&self.side.settings, &self.side.current);
        let ended = self.ended.take();
        let pending = self.slot.take(1, binding_id);
        let settled = settle_at_end(
            stored,
            current,
            Some(self.side.front()),
            &RecordingSurface::default(),
            &|_| {},
            end,
            ended.as_ref(),
        );
        let inputs = SnapshotInputs {
            recording_began_ms: 0,
            stored,
            own_profile: current.own(),
            end: &settled.end,
            binding_id,
            transcribed_with_end_values: settled.transcription_differs,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &danywhere_core::context_collection::NoCollection,
        };
        let still = self.side.workflows.followed();
        let snapshot = danywhere_core::dictation_snapshot::build_at_end(
            inputs,
            ended,
            still,
            pending.is_some(),
        );
        let (snapshot, pending) = at_the_end(snapshot, pending);
        stopped(&snapshot, &self.ports);
        danywhere_core::runtime::spawn(finish_dictation(
            Dictation {
                snapshot,
                binding_id: binding_id.to_string(),
                stop_time: Instant::now(),
                input_source: None,
                instruction: pending.map(|pending| pending.into_part()),
            },
            self.ports.clone(),
        ));
    }

    fn phase(&mut self, _phase: RecordingPhase) {}

    fn phase_changed(&mut self, from: DictationPhase, to: DictationPhase) {
        let change = PhaseChange::between(from, to);
        if change.locked == Some(true) {
            self.side.held.locked();
        }
        if change.went_idle {
            self.side.held.let_go();
        }
    }

    fn cancel(&mut self, _cancelling: &Cancelling) {}

    fn discard(&mut self, _binding_id: &str) {}

    fn roles(&mut self, binding_id: &str) -> danywhere_core::start_keys::Roles {
        let (now, kept, _) = self.side.keys();
        danywhere_core::workflow::roles::roles(&kept, &now, binding_id)
    }

    fn workflow(&mut self) -> Option<Arc<Kept>> {
        let (front, mut looks) = (self.side.front(), self.side.looks.lock().unwrap());
        *looks = (front, if looks.0 == front { looks.1 + 1 } else { 1 });
        drop(looks);
        let (_, kept, layer) = self.side.keys();
        self.layer_now = Some(layer);
        Some(kept)
    }

    fn workflow_layer(&mut self) -> Option<String> {
        self.layer_now.take()
    }

    fn is_followed(&mut self, before: &Kept) -> bool {
        let stored = &self.side.settings;
        let library = stored.keyboard_implementation;
        let workflows = &self.side.workflows;
        workflows.is_followed(stored, KeyPlatform::current(), library, before)
    }

    fn insert_offered(&mut self, offer: Option<u32>, _binding_id: &str, _before: bool) {
        *self.side.offered.lock().unwrap() = offer;
    }

    fn stands(&mut self, standing: &danywhere_core::transcription_coordinator::Standing) {
        self.side.workflows.stand(standing.clone());
    }

    fn workflow_followed(&mut self, followed: Option<Followed>) {
        self.side.workflows.follow(followed);
    }
}

/// A dictation so; what became of it: what the provider got, what went into the
/// application with which keys after it, in which profile, and what the person is told.
fn dictated(settings: AppSettings, requests: impl Fn() -> Vec<String>, way: Way) -> String {
    let ports = FakePorts::new(script(tone(SAMPLES), tone(8_000), SAID));
    let in_b = matches!(way, Way::HeldInB | Way::DictationHeldInB);
    let side = Arc::new(Side {
        front: Mutex::new(if in_b { B_APP } else { A_APP }),
        held: HeldKey::default(),
        workflows: KeptWorkflows::new(),
        current: CurrentDictation::default(),
        offered: Mutex::new(None),
        looks: Mutex::new(("", 0)),
        settings,
    });
    let of = |layer: &str| {
        let values = danywhere_core::profiles::values_of(&side.settings, layer);
        values.expect("a profile")
    };
    let (a, b) = (of(A), of(DEFAULT_PROFILE_ID));
    let coordinator = TranscriptionCoordinator::with_runner(App {
        side: Arc::clone(&side),
        ports: ports.clone(),
        slot: slot(),
        ended: None,
        layer_now: None,
    });
    let wait = || std::thread::sleep(HOLD / 2);
    let long = || std::thread::sleep(HOLD * 2);
    let dictates = |values: &ProfileValues, down: bool| {
        let key = &values.start_keys[0];
        let binding = format!("start_key:{}", key.id);
        coordinator.send_input(&binding, &key.shortcut, down, HOLD, Instant::now());
    };
    let instructs = |values: &ProfileValues, down: bool| {
        let key = &values.instruction_keys[0];
        coordinator.send_instruction_key(&key.id, &key.shortcut, down, HOLD, Instant::now());
    };
    let begins = |values: &ProfileValues, holds: bool| {
        dictates(values, true);
        if !holds {
            dictates(values, false);
        }
        long();
        assert!(comes_to(&coordinator, true), "{way:?}: it records");
    };
    let to_b = || *side.front.lock().unwrap() = B_APP;
    match way {
        Way::Held | Way::BothHeld => {
            begins(&a, way == Way::BothHeld);
            instructs(&a, true);
            long();
            to_b();
            instructs(&a, false);
        }
        Way::Tapped | Way::TappedInto => {
            begins(&a, false);
            instructs(&a, true);
            if way == Way::TappedInto {
                wait();
                to_b();
            }
            instructs(&a, false);
            long();
            to_b();
            dictates(&b, true);
            dictates(&b, false);
        }
        Way::TappedThen(out) => {
            begins(&a, false);
            instructs(&a, true);
            instructs(&a, false);
            long();
            to_b();
            match out {
                Out::Return => {
                    let now = Instant::now;
                    coordinator.send_end_key("return", "return", true, HOLD, now());
                    coordinator.send_end_key("return", "return", false, HOLD, now());
                }
                Out::HoldKey => {
                    dictates(&b, true);
                    long();
                    dictates(&b, false);
                }
                Out::Command => {
                    let (now, kept, _) = side.keys();
                    let values = ProfileValues::from_settings(&now);
                    let toggle = danywhere_core::workflow::commands::command(&kept, &values, false);
                    coordinator.send_command(toggle, "test");
                }
                Out::Copy => coordinator.finish_recording(),
                Out::Cancel => coordinator.cancel(),
                Out::BackToA => {
                    *side.front.lock().unwrap() = A_APP;
                    dictates(&a, true);
                    dictates(&a, false);
                }
            }
            if !comes_to(&coordinator, false) {
                let there = crate::shortcut::profile_sync::shadows(
                    &side.settings,
                    Some(B_APP),
                    true,
                    true,
                    &side.workflows,
                );
                let mut there = there.into_values();
                let of_a = there.any(|key| KEYS_OF_A.contains(&key.current_binding.as_str()));
                let heard = if of_a { "heard" } else { "not heard" };
                let offers = side.offered.lock().unwrap().is_some();
                let offers = if offers { "offered" } else { "not offered" };
                return format!("runs on, A's keys {heard}, Insert {offers}");
            }
            if out == Out::Cancel {
                // Nothing tells that no entry comes any more.
                long();
                return format!("dropped, {} entries", ports.entries().len());
            }
        }
        Way::HeldInB => {
            begins(&b, false);
            instructs(&b, true);
            long();
            instructs(&b, false);
        }
        Way::DictationHeldInB => {
            begins(&b, true);
            instructs(&b, true);
            instructs(&b, false);
            long();
            dictates(&b, false);
        }
    }
    let mut told = Vec::new();
    if !comes_to(&coordinator, false) {
        told.push("B's key ends nothing, A's does".to_string());
        dictates(&a, true);
        dictates(&a, false);
    }
    ports.expect_finished(Duration::from_secs(10), &format!("{way:?}"));
    let asked: Vec<String> = requests();
    let asked = match asked.as_slice() {
        [] => "asked nobody".to_string(),
        [one] if one.contains(SAID) => "asked with it".to_string(),
        all => format!("asked {} times, the instruction not in it", all.len()),
    };
    told.push(asked);
    for event in ports.take_events() {
        match event {
            Event::Paste {
                text, append_text, ..
            } => told.push(format!("put in {text:?}{append_text}")),
            Event::PutOnClipboard(text) => told.push(format!("copied {text:?}")),
            Event::PressKeys(keys) => told.push(format!("pressed {keys:?}")),
            Event::Remember { profile_id, .. } => told.push(format!("in {profile_id}")),
            Event::Raise(notice) | Event::RaiseWithoutOverlay(notice) => {
                told.push(format!("told {:?}", notice.code));
            }
            _ => {}
        }
    }
    let heard = ports.entries()[0].spoken_instruction.clone();
    if heard.as_deref() != Some(SAID) {
        told.push(format!("History has {heard:?}"));
    }
    told.join(", ")
}

type Row = (Drawn, Model, Way, &'static str);

/// Plays `rows`, each with and without an Enter after B's hold shortcut, and with A's ids
/// those of B and its own; `<e>` stands for that Enter.
fn check(rows: &[Row]) {
    if KeyPlatform::current() == KeyPlatform::Linux {
        // No instruction shortcut is registered there during a recording.
        return;
    }
    let mut wrong = Vec::new();
    for (drawn, model, way, expected) in rows {
        for (enters, own_ids) in [(false, false), (true, false), (true, true)] {
            let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
            let settings = profiles(&url, *drawn, *model, enters, own_ids);
            let asked = || requests.try_iter().map(|body| body.to_string()).collect();
            let found = dictated(settings, asked, *way);
            let expected = expected.replace("<e>", if enters { "{Enter}" } else { "" });
            if found != expected {
                wrong.push(format!(
                    "{drawn:?}, {model:?}, {way:?}, Enter {enters}, own ids {own_ids}:\n    \
                     {found}\n    not {expected}"
                ));
            }
        }
    }
    let of = rows.len() * 3;
    let wrong_ones = wrong.join("\n");
    assert!(
        wrong.is_empty(),
        "{} of {of} go otherwise:\n{wrong_ones}",
        wrong.len()
    );
}

const DONE: &str = "asked with it, in default, put in \"polished\"";
const DONE_E: &str = "asked with it, in default, put in \"polished\"<e>";

#[test]
fn an_instruction_let_go_of_where_its_key_is_none_goes_to_the_language_model() {
    use {Drawn::*, Model::*, Way::*};
    check(&[
        (Lists, Ready, Held, DONE_E),
        (Lists, Ready, BothHeld, DONE_E),
        (Lists, Ready, Tapped, DONE),
        (Lists, Ready, TappedInto, DONE),
        (Lists, Ready, HeldInB, DONE),
        (Lists, Ready, DictationHeldInB, DONE_E),
        (HoldTime, Ready, Held, DONE_E),
        (HoldTime, Ready, BothHeld, DONE_E),
        (HoldTime, Ready, Tapped, DONE),
        (HoldTime, Ready, TappedInto, DONE),
        (HoldTime, Ready, HeldInB, DONE),
        (HoldTime, Ready, DictationHeldInB, DONE_E),
    ]);
}

/// Letting go of A's instruction shortcut asks all the same. Only B's own hold shortcut, let
/// go of after an instruction, does what the person drew for it: the text as it was spoken.
#[test]
fn a_hold_shortcut_drawn_without_a_language_model_keeps_no_instruction_of_another_profile() {
    use {Drawn::*, Model::*, Way::*};
    check(&[
        (HoldNeverAsks, Ready, Held, DONE_E),
        (HoldNeverAsks, Ready, BothHeld, DONE_E),
        (HoldNeverAsks, Ready, Tapped, DONE),
        (HoldNeverAsks, Ready, HeldInB, DONE),
        (HoldNeverAsks, Ready, DictationHeldInB, SPOKEN),
    ]);
}

const PLAIN: &str = "asked nobody, in default, put in \"hello\"";
const SPOKEN: &str = "asked nobody, in default, put in \"hello\"<e>";

#[test]
fn the_person_is_told_where_no_language_model_is_set_up_for_the_instruction() {
    use {Drawn::*, Model::*, Way::*};
    const TOLD: &str = "asked nobody, in default, put in \"hello\"<e>, told PostProcessFailed";
    check(&[(Lists, NoKey, Held, TOLD), (HoldTime, NoKey, Held, TOLD)]);
}

/// B's mode "Never" sends no text to a language model, whatever came before: the text goes
/// in as it was spoken, the instruction is kept in History alone, and nobody is told. Once
/// the instruction was tapped, B's key ends the recording, though B's workflow has no
/// state that records one.
#[test]
fn a_profile_that_never_asks_a_language_model_leaves_the_instruction_in_history() {
    use {Drawn::*, Model::*, Way::*};
    check(&[
        (Lists, Never, Held, SPOKEN),
        (HoldTime, Never, Held, SPOKEN),
        (Lists, Never, BothHeld, SPOKEN),
        (Lists, Never, Tapped, PLAIN),
        (HoldTime, Never, Tapped, PLAIN),
    ]);
}

/// What ends it with B in front, whose workflow has no state that records an instruction:
/// every key that ends a recording there. What was said is lost by a cancel alone.
#[test]
fn an_instruction_tapped_before_a_profile_without_one_ends_by_its_keys() {
    use {Drawn::*, Model::*, Way::*};
    let rows = [Lists, HoldTime].into_iter().flat_map(|drawn| {
        [
            (drawn, Never, TappedThen(Out::Return), PLAIN),
            (drawn, Never, TappedThen(Out::HoldKey), PLAIN),
            (drawn, Never, TappedThen(Out::Command), SPOKEN),
            (drawn, NoInstruction, Held, DONE_E),
            (drawn, NoInstruction, TappedThen(Out::Return), DONE),
            (drawn, NoInstruction, TappedThen(Out::HoldKey), DONE),
            (drawn, Never, TappedThen(Out::Copy), PLAIN),
            (drawn, Never, TappedThen(Out::Cancel), "dropped, 0 entries"),
            (
                drawn,
                Never,
                TappedThen(Out::BackToA),
                "asked with it, in a, put in \"polished\"",
            ),
        ]
    });
    check(&rows.collect::<Vec<_>>());
}
