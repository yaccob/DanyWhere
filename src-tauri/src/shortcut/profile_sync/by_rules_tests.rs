//! What another app's hold of the keys is told by while the workflow's rules
//! decide the dictations: what a real run by them says is needed, key by key,
//! is what the fallback registers, what the lock names and what leads out.

use super::circle_tests::with_dictations;
use super::*;
use danywhere_core::key_lock::way_out;
use danywhere_core::start_keys::{roles_of, Roles};
use danywhere_core::transcription_coordinator::{
    Cancelling, DecidedBy, DictationPhase, EffectRunner, RecordingPhase, TranscriptionCoordinator,
};
use danywhere_core::workflow::Followed;
use std::sync::Arc;
use std::time::Instant;

const PLATFORM: KeyPlatform = KeyPlatform::Macos;

/// The app's executor as far as the shortcuts go (`AppEffects`).
struct Keys {
    settings: Arc<AppSettings>,
    workflows: Arc<KeptWorkflows>,
}

impl EffectRunner for Keys {
    fn start(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        true
    }
    fn stop(
        &mut self,
        _binding_id: &str,
        _hotkey: &str,
        _end: &danywhere_core::end_keys::EndChoice,
    ) {
    }
    fn discard(&mut self, _binding_id: &str) {}
    fn phase(&mut self, _phase: RecordingPhase) {}
    fn phase_changed(&mut self, _from: DictationPhase, _to: DictationPhase) {}
    fn cancel(&mut self, _cancelling: &Cancelling) {}
    fn roles(&mut self, binding_id: &str) -> Roles {
        let values = danywhere_core::profiles::ProfileValues::from_settings(&self.settings);
        roles_of(&values, binding_id, true)
    }
    fn workflow(&mut self) -> Option<Arc<Kept>> {
        let library = self.settings.keyboard_implementation;
        Some(self.workflows.of(&self.settings, PLATFORM, library))
    }
    fn workflow_layer(&mut self) -> Option<String> {
        Some("default".to_string())
    }
    fn workflow_followed(&mut self, followed: Option<Followed>) {
        self.workflows.follow(followed);
    }
    fn stands(&mut self, standing: &Standing) {
        self.workflows.stand(standing.clone());
    }
}

/// The run by the rules with `settings`, its keys pressed by the test.
struct Run {
    settings: Arc<AppSettings>,
    workflows: Arc<KeptWorkflows>,
    coordinator: TranscriptionCoordinator,
}

impl Run {
    fn of(settings: AppSettings) -> Self {
        let settings = Arc::new(settings);
        let workflows = Arc::new(KeptWorkflows::new());
        let keys = Keys {
            settings: Arc::clone(&settings),
            workflows: Arc::clone(&workflows),
        };
        Self {
            settings,
            workflows,
            coordinator: TranscriptionCoordinator::decided_by(DecidedBy::Rules, keys),
        }
    }

    fn edge(&self, keys: &str, pressed: bool) {
        let of_keys = |one: &ShortcutBinding| one.current_binding == keys;
        let binding = self.fallback(&[]).into_values().find(of_keys);
        let id = binding.map(|one| one.id).unwrap_or_default();
        let hold = Duration::from_millis(self.settings.hold_threshold_ms);
        self.coordinator
            .send_input(&id, keys, pressed, hold, Instant::now());
        // Told once the run is through with it.
        let ends = Instant::now() + Duration::from_secs(10);
        let told = |standing: &Standing| {
            standing.keys().is_some() && standing.held.iter().any(|held| held == keys) == pressed
        };
        while !told(&self.workflows.standing()) {
            assert!(Instant::now() < ends, "{keys} {pressed}: nothing told");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn tap(&self, keys: &str) {
        self.edge(keys, true);
        self.edge(keys, false);
    }

    /// A recording runs, or the test fails: told right after the keys.
    fn expect_recording(&self) {
        let ends = Instant::now() + Duration::from_secs(10);
        while !self.records() {
            assert!(Instant::now() < ends, "no recording runs");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn records(&self) -> bool {
        self.workflows.followed().is_some()
    }

    /// What the fallback registers now, `registered` before it.
    fn fallback(&self, registered: &[ShortcutBinding]) -> Registered {
        let (settings, records) = (&self.settings, self.records());
        shadows_beside(
            registered,
            settings,
            "default",
            records,
            true,
            &self.workflows,
        )
    }

    /// The ids `keys` is registered under now.
    fn ids_of(&self, keys: &str) -> Vec<String> {
        let on_it = self.fallback(&[]).into_values();
        let on_it = on_it.filter(|one| one.current_binding == keys);
        on_it.map(|one| one.id).collect()
    }
}

/// The dictations' combinations of `registered`.
fn combos(registered: &Registered) -> Vec<String> {
    let of_a_dictation = |id: &&String| {
        let kinds = [
            "start_key:",
            "hold_key:",
            "end_key:",
            "instruction_key:",
            "workflow",
        ];
        kinds.iter().any(|kind| id.starts_with(kind))
    };
    let mut combos: Vec<String> = registered
        .keys()
        .filter(of_a_dictation)
        .map(|id| registered[id].current_binding.clone())
        .collect();
    combos.sort();
    combos.dedup();
    combos
}

/// ⌃F9 leads to a circle where F7 dictates and J ends it; ⌃F10 to one where
/// F8 dictates, ⌃F1 ends it and J goes on to a spoken instruction.
fn two_circles() -> Run {
    let dictations = [("f7", "j", None), ("f8", "ctrl+f1", Some("j"))];
    Run::of(with_dictations(PLATFORM, &dictations).0)
}

#[test]
fn the_fallback_registers_what_the_state_waits_for_and_what_is_down() {
    let run = two_circles();
    run.edge("ctrl+f9", true);
    let circle = run.fallback(&[]);
    // ⌃F7 with the ⌃ that is still down is another combination, as today.
    let down = ["ctrl+f9", "f7"];
    assert_eq!(combos(&circle), down, "⌃F9 is down");
    run.edge("ctrl+f9", false);
    assert_eq!(combos(&run.fallback(&[])), ["ctrl+f9", "f7"]);

    run.edge("f7", true);
    run.expect_recording();
    let before: Vec<ShortcutBinding> = circle.into_values().collect();
    let down = run.fallback(&before);
    assert!(combos(&down).contains(&"f7".to_string()), "{down:?}");
    let was = before.iter().find(|one| one.current_binding == "f7");
    assert_eq!(down.values().find(|one| one.current_binding == "f7"), was);
    run.edge("f7", false);
    // J ends it; ⇥ goes on to an instruction only in a dictation begun at
    // rest, which the lists' keys would register here too.
    let recording = combos(&run.fallback(&[]));
    assert!(recording.contains(&"j".to_string()), "{recording:?}");
    for other in ["tab", "f8", "ctrl+f1"] {
        assert!(!recording.contains(&other.to_string()), "{recording:?}");
    }
}

/// The fallback takes the side off a key itself
/// (`secure_input::plan_fallback_binding`), so it is told of one that has one.
#[test]
fn the_fallback_hears_of_a_key_with_its_side() {
    let dictations = [("ctrl_left+f7", "ctrl_right+f1", None)];
    let run = Run::of(with_dictations(PLATFORM, &dictations).0);
    run.tap("ctrl+f9");
    let circle = combos(&run.fallback(&[]));
    assert!(circle.contains(&"ctrl_left+f7".to_string()), "{circle:?}");
    run.tap("ctrl_left+f7");
    run.expect_recording();
    let recording = combos(&run.fallback(&[]));
    let end = "ctrl_right+f1".to_string();
    assert!(recording.contains(&end), "{recording:?}");
}

/// What the lock names of J, which doesn't get through, in the dictation of
/// the circle `switch` leads to, begun by `start`: as ends, and as keys of an
/// instruction. And whether a start shortcut is the way out of it.
fn told_of_j(switch: &str, start: &str) -> ([usize; 2], bool) {
    let run = two_circles();
    run.tap(switch);
    run.tap(start);
    run.expect_recording();
    let stopped = run.ids_of("j");
    assert_eq!(stopped.len(), 1);
    let lock = locked_keys(&run.settings, "default", true, &run.workflows).lock(&stopped, None);
    let library = run.settings.keyboard_implementation;
    let kept = run.workflows.of(&run.settings, PLATFORM, library);
    let does = done_in_recording(&stopped, &run.settings, &kept, true, &run.workflows);
    let is_way_out = way_out(&stopped, &does, "start_key:any");
    ([lock.ends.len(), lock.instructions.len()], is_way_out)
}

#[test]
fn the_lock_names_a_key_by_what_it_does_in_the_state() {
    assert_eq!(told_of_j("ctrl+f9", "f7").0, [1, 0], "it ends");
    assert_eq!(told_of_j("ctrl+f10", "f8").0, [0, 1], "it cuts");
}

#[test]
fn a_start_shortcut_leads_out_only_where_a_stopped_key_ends_in_the_state() {
    assert!(told_of_j("ctrl+f9", "f7").1, "it ends");
    assert!(!told_of_j("ctrl+f10", "f8").1, "it cuts");
}
