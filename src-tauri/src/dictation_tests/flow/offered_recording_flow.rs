//! DanyWhere: "Insert" while a recording runs that no key ends with its text
//! where it is (`danywhere_core::offered_recording`), as a whole: the real
//! coordinator follows a workflow whose end Linux doesn't hear, offers the
//! recording, and the text goes in as it was spoken, once, whatever the
//! profile asks of a language model.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use super::changed_workflow::in_mode;
use super::collected_context_flow::collection_in;
use super::*;
use danywhere_core::end_keys::AS_SPOKEN_ID;
use danywhere_core::settings::PostProcessMode;
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::transcription_coordinator::{Cancelling, DictationPhase};
use danywhere_core::workflow::Kept;

const SOON: Duration = Duration::from_secs(10);

/// [`FlowRunner`] whose keys follow a workflow, and that hears of the offers.
struct Offering {
    flow: FlowRunner,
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
        self.flow.workflow()
    }
    fn insert_offered(&mut self, offer: Option<u32>, _binding_id: &str, _before: bool) {
        let _ = self.offers.send(offer);
    }
}

/// Only Ctrl+F9 ends a recording, which Linux registers for none.
fn with_an_unheard_end(mut settings: AppSettings) -> AppSettings {
    settings.hold_keys = Vec::new();
    settings.instruction_keys = Vec::new();
    settings.end_keys.truncate(1);
    settings.end_keys[0].shortcut = "ctrl+f9".to_string();
    settings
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

/// The coordinator with the workflow of [`with_an_unheard_end`] on Linux, made
/// of the keys `settings` gives for the test's language model.
fn run(script: Script, settings: impl Fn(&str) -> AppSettings) -> Run {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let mut settings = with_an_unheard_end(settings(&url));
    ensure_profiles(&mut settings);
    let kept = danywhere_core::workflow::make(
        &ProfileValues::from_settings(&settings),
        settings.hold_threshold_ms,
        KeyPlatform::Linux,
        settings.keyboard_implementation,
    );
    let start =
        danywhere_core::start_keys::bindings_to_register(&settings.start_keys, &[]).remove(0);
    let dir = tempfile::tempdir().unwrap();
    let collection = Arc::new(collection_in(dir.path()));
    let ports = FakePorts::new(script).with_collection(collection.clone());
    let (offers, heard) = channel();
    let coordinator = Arc::new(TranscriptionCoordinator::with_runner(Offering {
        flow: FlowRunner {
            ports: ports.clone(),
            kept: Arc::new(kept),
            settings,
            hold: None,
            collected: collection,
            way_out: false,
        },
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

}

#[test]
fn the_text_goes_in_once_as_it_was_spoken_whatever_the_profile_asks_a_model() {
    for mode in [
        PostProcessMode::Never,
        PostProcessMode::WithInstructionKey,
        PostProcessMode::Always,
    ] {
        let run = run(Script::default(), |url| AppSettings {
            word_list_llm_check: true,
            ..in_mode(url, mode)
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
