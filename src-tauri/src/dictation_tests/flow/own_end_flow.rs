//! DanyWhere: a recording a person added on the page "Workflow" together with
//! how it ends, like no end there is (`workflow::edit::own_end`), as a whole:
//! the keys go to the real coordinator, which follows the workflow, and the
//! text goes in as the box says.

use std::sync::Arc;

use super::changed_workflow::{as_held, factory_keys};
use super::collected_context_flow::collection_in;
use super::*;
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::settings::PostProcessMode;
use danywhere_core::transcription_coordinator::{Cancelling, DictationPhase};
use danywhere_core::workflow::decide::{binding_in_state, binding_of_switch};
use danywhere_core::workflow::edit::Edit;
use danywhere_core::workflow::{stored, Kept, On, REST};
use serde_json::json;

const SOON: Duration = Duration::from_secs(10);
const HOLD: Duration = Duration::from_millis(200);
const INTO: &str = "option+f9";
const SPACE: &str = "space";

/// [`FlowRunner`] whose keys follow a workflow.
struct Following {
    flow: FlowRunner,
    kept: Arc<Kept>,
}

impl EffectRunner for Following {
    fn start(&mut self, binding_id: &str, hotkey: &str) -> bool {
        self.flow.start(binding_id, hotkey)
    }
    fn stop(&mut self, binding_id: &str, hotkey: &str, end: &EndChoice) {
        self.flow.stop(binding_id, hotkey, end);
    }
    fn phase(&mut self, phase: RecordingPhase) {
        self.flow.phase(phase);
    }
    fn phase_changed(&mut self, from: DictationPhase, to: DictationPhase) {
        self.flow.phase_changed(from, to);
    }
    fn cancel(&mut self, cancelling: &Cancelling) {
        self.flow.cancel(cancelling);
    }
    fn discard(&mut self, binding_id: &str) {
        self.flow.discard(binding_id);
    }
    fn roles(&mut self, binding_id: &str) -> danywhere_core::start_keys::Roles {
        self.flow.roles(binding_id)
    }
    fn recording_cancelled(&mut self) {
        self.flow.recording_cancelled();
    }
    fn workflow(&mut self) -> Option<Arc<Kept>> {
        Some(Arc::clone(&self.kept))
    }
}

/// The branch as the page hands it over: ⌥F9 down and up, then Space records
/// a text and ends it `on` itself with `ending`.
fn branch(on: &str, ending: serde_json::Value) -> Edit {
    let rest = json!({ "circle": 0 });
    let new = |nr: u32| json!({ "new": nr });
    let adds = |from, on, keys, to, steps| {
        json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
                "steps": steps, "like": null })
    };
    let start = json!([{ "do": "start_recording" }]);
    let mut edits = vec![
        adds(rest.clone(), "press", INTO, new(1), json!([])),
        adds(new(1), "release", INTO, new(2), json!([])),
        adds(new(2), "press", SPACE, new(3), start),
    ];
    match on {
        "press" => edits.extend([
            adds(new(3), "release", SPACE, new(4), json!([])),
            adds(new(4), "press", SPACE, new(5), ending),
            adds(new(5), "release", SPACE, rest, json!([])),
        ]),
        "release" => edits.push(adds(new(3), "release", SPACE, rest, ending)),
        _ => edits.extend([
            adds(new(3), "time", SPACE, new(5), ending),
            adds(new(5), "release", SPACE, rest.clone(), json!([])),
            adds(
                new(3),
                "release",
                SPACE,
                rest,
                json!([{ "do": "discard_recording" }]),
            ),
        ]),
    }
    serde_json::from_value(json!({ "op": "several", "edits": edits })).unwrap()
}

/// `settings` with every exit there is taken away and the branch added,
/// undone and added once more, saved and read again.
fn with_the_branch(settings: AppSettings, on: &str, ending: &serde_json::Value) -> AppSettings {
    let platform = KeyPlatform::current();
    let mut settings = as_held(settings);
    let make = |settings: &mut AppSettings, edit: &Edit| {
        let done = stored::edit_layer(settings, DEFAULT_PROFILE_ID, edit, platform);
        let done = done.unwrap_or_else(|refused| panic!("{on}, {edit:?}: {refused}"));
        stored::settle(settings, platform, None);
        done
    };
    loop {
        let made = kept(&settings).made.workflow;
        let Some(exit) = made.exits.last() else {
            break;
        };
        let exit = exit.id.clone();
        make(&mut settings, &Edit::RemoveExit { exit });
    }
    let done = make(&mut settings, &branch(on, ending.clone()));
    make(&mut settings, &done.undo.expect("undo"));
    make(&mut settings, &branch(on, ending.clone()));
    let mut read: AppSettings =
        serde_json::from_value(serde_json::to_value(&settings).unwrap()).unwrap();
    stored::settle(&mut read, platform, None);
    let held = read.default_values.clone().expect("the defaults");
    danywhere_core::app_profiles::with_values(&read, Some(&held))
}

fn kept(settings: &AppSettings) -> Kept {
    danywhere_core::workflow::make(
        settings.default_values.as_ref().expect("the defaults"),
        settings.hold_threshold_ms,
        KeyPlatform::current(),
        settings.keyboard_implementation,
    )
}

/// Dictates by the branch; what was pasted, and what went to the model.
fn dictated(on: &str, ending: serde_json::Value) -> (Vec<String>, usize) {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let settings = AppSettings {
        hold_threshold_ms: HOLD.as_millis() as u64,
        ..factory_keys(&url, PostProcessMode::WithInstructionKey)
    };
    let mut settings = with_the_branch(settings, on, &ending);
    ensure_profiles(&mut settings);
    let kept = kept(&settings);
    assert!(kept.runs, "{on}");
    let exits = kept.made.workflow.exits.clone();
    let pressed = |from_rest: bool, keys: &str| {
        let mut exits = exits.iter();
        let exit = exits.find(|exit| {
            (exit.from == REST) == from_rest
                && exit.on == On::Press
                && exit.keys.as_deref() == Some(keys)
        });
        exit.expect("its press").id.clone()
    };
    let into = binding_of_switch(&pressed(true, INTO));
    let space = binding_in_state(&pressed(false, SPACE));
    let dir = tempfile::tempdir().unwrap();
    let collection = Arc::new(collection_in(dir.path()));
    let ports = FakePorts::new(Script::default()).with_collection(collection.clone());
    let coordinator = TranscriptionCoordinator::with_runner(Following {
        flow: FlowRunner {
            ports: ports.clone(),
            settings,
            hold: None,
            collected: collection,
            way_out: false,
        },
        kept: Arc::new(kept),
    });
    let edge = |binding: &str, keys: &str, down: bool| {
        coordinator.send_input(binding, keys, down, HOLD, Instant::now());
    };
    let wait = || std::thread::sleep(Duration::from_millis(150));
    let tap = |binding: &str, keys: &str| {
        edge(binding, keys, true);
        edge(binding, keys, false);
        wait();
    };
    tap(&into, INTO);
    match on {
        "press" => {
            tap(&space, SPACE);
            assert!(coordinator.phase().records_shown(), "{on}: it records");
            tap(&space, SPACE);
        }
        _ => {
            edge(&space, SPACE, true);
            std::thread::sleep(HOLD * 2);
            edge(&space, SPACE, false);
        }
    }
    ports.expect_finished(SOON, on);
    let pasted = ports
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Paste { text, .. } => Some(text),
            _ => None,
        });
    (pasted.collect(), requests.try_iter().count())
}

#[test]
fn a_recording_ends_as_its_own_box_says_down_to_the_text() {
    let spoken = json!([{ "do": "stop_recording" }, { "do": "recognize" },
                        { "do": "history" }, { "do": "insert" }]);
    let reworked = json!([{ "do": "stop_recording" }, { "do": "recognize" },
                          { "do": "post_process" }, { "do": "history" }, { "do": "insert" }]);
    for on in ["press", "release", "time"] {
        let (pasted, asked) = dictated(on, spoken.clone());
        assert_eq!((pasted, asked), (vec!["hello".to_string()], 0), "{on}");
        let (pasted, asked) = dictated(on, reworked.clone());
        assert_eq!((pasted.len(), asked), (1, 1), "{on}, post-processed");
        assert_ne!(pasted[0], "hello", "{on}, post-processed");
    }
}
