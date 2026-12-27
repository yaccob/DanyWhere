//! DanyWhere: "Insert" while a recording runs that no key ends with its text
//! where it is (`danywhere_core::offered_recording`), as a whole: the real
//! coordinator follows a workflow whose end boxes a person took away, offers
//! the recording, and the text goes in as it was spoken, once, whatever the
//! profile asks of a language model.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use super::changed_workflow::{changed, factory_keys, in_mode};
use super::collected_context_flow::collection_in;
use super::*;
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::end_keys::AS_SPOKEN_ID;
use danywhere_core::settings::PostProcessMode;
use danywhere_core::transcription_coordinator::{Cancelling, DictationPhase};
use danywhere_core::workflow::edit::Edit;
use danywhere_core::workflow::{Exit, Kept, On};

const SOON: Duration = Duration::from_secs(10);

/// [`FlowRunner`] whose keys follow a workflow, and that hears of the offers.
struct Offering {
    flow: FlowRunner,
    kept: Arc<Kept>,
    offers: Sender<Option<u32>>,
}

impl EffectRunner for Offering {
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
    fn insert_offered(&mut self, offer: Option<u32>, _binding_id: &str, _before: bool) {
        let _ = self.offers.send(offer);
    }
}

/// No box of a key ends a recording any more; the commands from outside stay.
fn without_an_end(exit: &Exit) -> Option<Edit> {
    matches!(exit.on, On::Press | On::Release).then(|| Edit::RemoveExit {
        exit: exit.id.clone(),
    })
}

struct Run {
    ports: FakePorts,
    coordinator: Arc<TranscriptionCoordinator>,
    offers: Receiver<Option<u32>>,
    /// What went to the language model.
    requests: Receiver<serde_json::Value>,
    /// The start shortcut: its binding and its combination here.
    start: (String, String),
    _dir: tempfile::TempDir,
}

/// The coordinator with a workflow without an end box, made of the keys
/// `settings` gives for the test's language model.
fn run(script: Script, settings: impl Fn(&str) -> AppSettings) -> Run {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let mut settings = changed(settings(&url), without_an_end);
    ensure_profiles(&mut settings);
    let kept = danywhere_core::workflow::make(
        &ProfileValues::from_settings(&settings),
        settings.hold_threshold_ms,
        KeyPlatform::current(),
        settings.keyboard_implementation,
    );
    assert!(kept.runs);
    let start =
        danywhere_core::start_keys::bindings_to_register(&settings.start_keys, &[]).remove(0);
    let dir = tempfile::tempdir().unwrap();
    let collection = Arc::new(collection_in(dir.path()));
    let ports = FakePorts::new(script).with_collection(collection.clone());
    let (offers, heard) = channel();
    let coordinator = Arc::new(TranscriptionCoordinator::with_runner(Offering {
        flow: FlowRunner {
            ports: ports.clone(),
            settings,
            hold: None,
            collected: collection,
            way_out: false,
        },
        kept: Arc::new(kept),
        offers,
    }));
    // As in the app: the end of the work on a text frees the coordinator for
    // the next recording.
    ports.tell(&coordinator);
    Run {
        ports,
        coordinator,
        offers: heard,
        requests,
        start: (start.id, start.current_binding),
        _dir: dir,
    }
}

impl Run {
    /// Taps the start shortcut.
    fn tap(&self) {
        let (binding_id, keys) = &self.start;
        for pressed in [true, false] {
            self.coordinator.send_input(
                binding_id,
                keys,
                pressed,
                Duration::from_millis(400),
                Instant::now(),
            );
        }
        // Longer than the coordinator's debounce and a release's grace, so
        // each tap is one of its own.
        std::thread::sleep(Duration::from_millis(150));
    }

    /// Taps the start shortcut; the offer of the recording
    /// that runs then.
    fn starts(&self) -> u32 {
        self.tap();
        self.offered()
    }

    fn offered(&self) -> u32 {
        loop {
            if let Some(turn) = self.offers.recv_timeout(SOON).expect("an offer") {
                return turn;
            }
        }
    }

    fn pasted(&self) -> Vec<(String, String)> {
        let events = self.ports.take_events();
        let pasted = events.into_iter().filter_map(|event| match event {
            Event::Paste {
                text, append_text, ..
            } => Some((text, append_text)),
            _ => None,
        });
        pasted.collect()
    }
}

#[test]
fn the_text_goes_in_once_as_it_was_spoken_whatever_the_profile_asks_a_model() {
    for mode in [
        PostProcessMode::Never,
        PostProcessMode::WithInstructionKey,
        PostProcessMode::Always,
    ] {
        for keys in [factory_keys, in_mode] {
            let run = run(Script::default(), |url| AppSettings {
                word_list_llm_check: true,
                ..keys(url, mode)
            });
            let turn = run.starts();
            // Twice, as fast as it goes.
            run.coordinator.insert_recording(turn);
            run.coordinator.insert_recording(turn);
            run.ports.expect_finished(SOON, &format!("{mode:?}"));
            let events = run.ports.take_events();
            let pasted: Vec<_> = events
                .iter()
                .filter(|event| matches!(event, Event::Paste { .. }))
                .collect();
            assert_eq!(pasted.len(), 1, "{mode:?}: {events:?}");
            assert!(
                matches!(pasted[0], Event::Paste { text, append_text, .. }
                    if text == "hello" && append_text.is_empty()),
                "{mode:?}: {pasted:?}"
            );
            assert!(
                events.iter().any(
                    |event| matches!(event, Event::Remember { end_id, .. } if end_id == AS_SPOKEN_ID)
                ),
                "{mode:?}: {events:?}"
            );
            assert_eq!(run.requests.try_iter().count(), 0, "{mode:?}: a request");
            let entries = run.ports.entries();
            assert_eq!(entries.len(), 1, "{mode:?}");
            assert_eq!(entries[0].transcription_text, "hello");
            assert_eq!(entries[0].post_processed_text, None);
        }
    }
}

#[test]
fn a_cancel_at_the_same_moment_leaves_one_text_or_none_and_no_recording() {
    for insert_first in [true, false] {
        let run = run(Script::default(), |url| {
            in_mode(url, PostProcessMode::Always)
        });
        let turn = run.starts();
        if insert_first {
            run.coordinator.insert_recording(turn);
            run.coordinator.cancel();
            run.ports.expect_finished(SOON, "inserted, then cancelled");
            assert!(run.pasted().len() <= 1);
        } else {
            run.coordinator.cancel();
            run.coordinator.insert_recording(turn);
        }
        // The next one is a recording of its own, with an offer of its own.
        let next = run.starts();
        assert_ne!(next, turn);
        // A late click on the first one's offer ends neither this one nor its
        // offer.
        run.coordinator.insert_recording(turn);
        let told = run.offers.recv_timeout(Duration::from_millis(200));
        assert!(told.is_err(), "{told:?}");
        assert!(run.coordinator.phase().records_shown());
        run.coordinator.insert_recording(next);
        run.ports.expect_finished(SOON, "the next one");
        assert_eq!(run.pasted(), [("hello".to_string(), String::new())]);
        assert_eq!(run.requests.try_iter().count(), 0);
    }
}

#[test]
fn a_second_dictation_during_the_work_on_the_first_has_its_own_offer() {
    let gate = Gate::default();
    let run = run(
        Script {
            hold_transcription: Some(gate.clone()),
            ..Script::default()
        },
        |url| in_mode(url, PostProcessMode::Always),
    );
    let first = run.starts();
    run.coordinator.insert_recording(first);
    run.tap();
    // A late click, while the first one is worked on.
    run.coordinator.insert_recording(first);
    gate.open();
    run.ports.expect_finished(SOON, "the first");
    let second = run.offered();
    assert_ne!(first, second);
    run.coordinator.insert_recording(second);
    run.ports.expect_finished(SOON, "the second");
    let hello = || ("hello".to_string(), String::new());
    assert_eq!(run.pasted(), [hello(), hello()]);
    assert_eq!(run.requests.try_iter().count(), 0);
}

/// The server that recognizes it fails afterwards: as after every end, the
/// recording stays in History and the person is told.
#[test]
fn a_recognition_that_fails_afterwards_keeps_the_recording() {
    let run = run(
        Script {
            transcription: Err("the server is gone".to_string()),
            ..Script::default()
        },
        |url| in_mode(url, PostProcessMode::Always),
    );
    let turn = run.starts();
    run.coordinator.insert_recording(turn);
    run.ports.expect_finished(SOON, "a failure");
    let events = run.ports.take_events();
    assert!(
        events.contains(&Event::Raise(
            notice(NoticeCode::TranscriptionFailed).with_detail("the server is gone".to_string())
        )),
        "{events:?}"
    );
    assert_eq!(run.ports.entries().len(), 1);
    assert_eq!(run.requests.try_iter().count(), 0);
    // And the next one goes as ever.
    assert_ne!(run.starts(), turn);
}
