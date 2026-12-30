//! "Insert" as the coordinator's own thread offers it (`insert_offer`): what
//! the app is told and in which order, a profile changed in the middle of the
//! recording though no key moves, a hold time that passes by itself, clicks
//! that come twice or late, a cancel at the same moment, a press remembered
//! while the text before is worked on, there also with another profile, a
//! spoken instruction, and a start that breaks or fails. Each with either run
//! deciding ([`WHO`]).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, MutexGuard};

use super::*;

/// What the app was told.
#[derive(Debug, Clone, PartialEq)]
enum Told {
    Start,
    Reveal,
    Stop(EndChoice),
    Dropped,
    Instruction,
    /// An offer, and whether it came before what it belongs to.
    Offer(Option<u32>, bool),
}

/// The keys that apply: the settings, their workflow and its layer.
type Applies = (AppSettings, Arc<Kept>, String);

struct App {
    applies: Arc<Mutex<Applies>>,
    told: Sender<Told>,
    /// The next start panics, or the microphone doesn't open.
    breaks: Arc<AtomicBool>,
    fails: Arc<AtomicBool>,
}

impl App {
    fn applies(&self) -> MutexGuard<'_, Applies> {
        self.applies.lock().unwrap()
    }

    fn tell(&self, told: Told) {
        let _ = self.told.send(told);
    }
}

impl EffectRunner for App {
    fn start(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        assert!(!self.breaks.swap(false, Ordering::SeqCst), "breaks");
        self.tell(Told::Start);
        !self.fails.swap(false, Ordering::SeqCst)
    }
    fn stop(&mut self, _binding_id: &str, _hotkey: &str, end: &EndChoice) {
        self.tell(Told::Stop(end.clone()));
    }
    fn discard(&mut self, _binding_id: &str) {
        self.tell(Told::Dropped);
    }
    fn reveal(&mut self, _binding_id: &str) -> bool {
        self.tell(Told::Reveal);
        true
    }
    fn begin_instruction(&mut self, _binding: &str, _id: &str, _at: Instant) -> bool {
        self.tell(Told::Instruction);
        true
    }
    fn phase(&mut self, _phase: RecordingPhase) {}
    fn phase_changed(&mut self, _from: DictationPhase, _to: DictationPhase) {}
    fn cancel(&mut self, _cancelling: &Cancelling) {
        self.tell(Told::Dropped);
    }
    fn roles(&mut self, binding_id: &str) -> Roles {
        let (settings, kept, _) = &*self.applies();
        crate::workflow::roles::roles(kept, settings, binding_id)
    }
    fn workflow(&mut self) -> Option<Arc<Kept>> {
        Some(Arc::clone(&self.applies().1))
    }
    fn workflow_layer(&mut self) -> Option<String> {
        Some(self.applies().2.clone())
    }
    fn insert_offered(&mut self, offer: Option<u32>, _binding_id: &str, before: bool) {
        self.tell(Told::Offer(offer, before));
    }
}

struct Running {
    coordinator: TranscriptionCoordinator,
    applies: Arc<Mutex<Applies>>,
    told: Receiver<Told>,
    breaks: Arc<AtomicBool>,
    fails: Arc<AtomicBool>,
}

const SOON: Duration = Duration::from_secs(10);

/// Longer than the debounce and a release's grace.
const APART: Duration = Duration::from_millis(100);

/// The library whose hold shortcuts the coordinator times itself.
const PLAIN: KeyboardImplementation = KeyboardImplementation::Tauri;

fn applying(settings: &AppSettings, platform: KeyPlatform, layer: &str) -> Applies {
    let kept = WHO.while_it_decides(|| KeptWorkflows::default().of(settings, platform, PLAIN));
    (settings.clone(), kept, layer.to_string())
}

/// ⌃Space starts, and only ↩ ends: Linux hears no such key during a recording,
/// so "Insert" is offered from the start on.
fn unheard_end() -> AppSettings {
    with_lists(KeyPlatform::Linux, PLAIN, |settings| {
        settings.start_keys = vec![start("start", "ctrl+space")];
        settings.hold_keys = Vec::new();
        settings.end_keys = vec![end("enter", "return")];
    })
}

/// The same, with ⌃Space as an end too.
fn heard_end() -> AppSettings {
    with_lists(KeyPlatform::Linux, PLAIN, |settings| {
        settings.start_keys = vec![start("start", "ctrl+space")];
        settings.hold_keys = Vec::new();
        settings.end_keys = vec![end("press", "ctrl+space"), end("enter", "return")];
    })
}

impl Running {
    fn with(applies: Applies) -> Self {
        let applies = Arc::new(Mutex::new(applies));
        let (tell, told) = channel();
        let [breaks, fails] = [(); 2].map(|()| Arc::<AtomicBool>::default());
        let app = App {
            applies: Arc::clone(&applies),
            told: tell,
            breaks: Arc::clone(&breaks),
            fails: Arc::clone(&fails),
        };
        let coordinator = TranscriptionCoordinator::decided_by(WHO, app);
        Self {
            coordinator,
            applies,
            told,
            breaks,
            fails,
        }
    }

    /// `keys`, a start or hold shortcut, goes down or up, under the binding
    /// the app registers it with.
    fn key(&self, keys: &str, pressed: bool) {
        let binding = {
            let (settings, kept, _) = &*self.applies.lock().unwrap();
            let (_, platform, library) = kept.made_with.expect("made of lists");
            let at_rest = registered(settings, kept, platform, library, false);
            let key = at_rest.into_iter().find(|b| b.current_binding == keys);
            key.expect("registered").id
        };
        self.coordinator.send_input(
            &binding,
            keys,
            pressed,
            Duration::from_millis(HOLD_MS),
            Instant::now(),
        );
    }

    fn tap(&self, keys: &str) {
        self.key(keys, true);
        self.key(keys, false);
        std::thread::sleep(APART);
    }

    /// A click on "Insert" of the offer `turn`, which ends its recording.
    #[track_caller]
    fn inserts(&self, turn: u32, name: &str) {
        self.coordinator.insert_recording(turn);
        assert_eq!(self.next(), Told::Offer(None, true), "{name}");
        assert_eq!(self.next(), Told::Stop(EndChoice::AsSpoken), "{name}");
    }

    /// The keys of `applies` do from now on; no key moves.
    fn turn_into(&self, applies: &Applies) {
        *self.applies.lock().unwrap() = applies.clone();
        self.coordinator.workflow_changed();
    }

    #[track_caller]
    fn next(&self) -> Told {
        self.told.recv_timeout(SOON).expect("told")
    }

    /// Nothing more is told once what was sent is done with.
    #[track_caller]
    fn nothing_more(&self) {
        let quiet = self.told.recv_timeout(Duration::from_millis(200));
        assert!(quiet.is_err(), "{quiet:?}");
    }
}

/// The offer comes before the start is carried out, and goes before the end is:
/// whoever shows the recording knows it by then. Each click ends its own.
#[test]
fn each_recording_is_offered_before_it_starts_and_inserted_once() {
    for platform in [KeyPlatform::Linux] {
        let settings = unheard_end();
        let running = Running::with(applying(&settings, platform, "default"));
        for turn in 1..=2 {
            running.tap("ctrl+space");
            assert_eq!(running.next(), Told::Offer(Some(turn), true));
            assert_eq!(running.next(), Told::Start);
            // One of the recording before, then twice.
            for turn in [turn - 1, turn, turn] {
                running.coordinator.insert_recording(turn);
            }
            assert_eq!(running.next(), Told::Offer(None, true));
            assert_eq!(running.next(), Told::Stop(EndChoice::AsSpoken));
            running.coordinator.notify_processing_finished();
            running.nothing_more();
        }
    }
}

#[test]
fn a_cancel_and_insert_at_once_end_it_once() {
    let platform = KeyPlatform::Linux;
    let settings = unheard_end();
    for cancel_first in [true, false] {
        let running = Running::with(applying(&settings, platform, "default"));
        running.tap("ctrl+space");
        assert_eq!(running.next(), Told::Offer(Some(1), true));
        assert_eq!(running.next(), Told::Start);
        if cancel_first {
            running.coordinator.cancel();
            running.coordinator.insert_recording(1);
        } else {
            running.coordinator.insert_recording(1);
            running.coordinator.cancel();
        }
        assert_eq!(running.next(), Told::Offer(None, true));
        if !cancel_first {
            assert_eq!(running.next(), Told::Stop(EndChoice::AsSpoken));
        }
        // Of the recording, or of the work on it.
        assert_eq!(running.next(), Told::Dropped);
        running.nothing_more();
    }
}

/// Another profile's keys apply in the middle of the recording: the offer is
/// that one's circle's, at once, there and back; a change of the same
/// profile's workflow waits for rest and changes nothing.
#[test]
fn the_offer_follows_the_profile_though_no_key_moves() {
    for platform in [KeyPlatform::Linux] {
        let whole = heard_end();
        let gone = unheard_end();
        let ends = applying(&whole, platform, "default");
        let runs_on = applying(&gone, platform, "work");
        let running = Running::with(ends.clone());
        running.tap("ctrl+space");
        assert_eq!(running.next(), Told::Start, "{platform:?}: no offer");
        running.turn_into(&runs_on);
        assert_eq!(running.next(), Told::Offer(Some(1), false));
        running.turn_into(&runs_on);
        running.nothing_more();
        running.turn_into(&ends);
        assert_eq!(running.next(), Told::Offer(None, false));
        // A late click ends nothing.
        running.coordinator.insert_recording(1);
        running.nothing_more();
        running.turn_into(&applying(&gone, platform, "default"));
        running.nothing_more();
        running.turn_into(&runs_on);
        assert_eq!(running.next(), Told::Offer(Some(2), false));
        running.coordinator.insert_recording(2);
        assert_eq!(running.next(), Told::Offer(None, true));
        assert_eq!(running.next(), Told::Stop(EndChoice::AsSpoken));
    }
}

/// The coordinator starts over after a panic in the middle of a start that
/// was offered: the microphone is closed, the offer goes, and the next
/// recording's number is a new one, so that a late click on the old one does
/// nothing to it.
#[test]
fn a_start_that_breaks_takes_its_offer_along() {
    let settings = unheard_end();
    let running = Running::with(applying(&settings, KeyPlatform::Linux, "default"));
    running.breaks.store(true, Ordering::SeqCst);
    running.tap("ctrl+space");
    assert_eq!(running.next(), Told::Offer(Some(1), true));
    assert_eq!(running.next(), Told::Dropped);
    assert_eq!(running.next(), Told::Offer(None, false));
    running.nothing_more();
    running.tap("ctrl+space");
    assert_eq!(running.next(), Told::Offer(Some(2), true));
    assert_eq!(running.next(), Told::Start);
    running.coordinator.insert_recording(1);
    running.nothing_more();
    running.inserts(2, "after it");
}

/// A microphone that doesn't open leaves neither a recording nor an offer.
#[test]
fn a_start_that_fails_takes_its_offer_along() {
    let settings = unheard_end();
    let running = Running::with(applying(&settings, KeyPlatform::Linux, "default"));
    running.fails.store(true, Ordering::SeqCst);
    running.tap("ctrl+space");
    assert_eq!(running.next(), Told::Offer(Some(1), true));
    assert_eq!(running.next(), Told::Start);
    assert_eq!(running.next(), Told::Offer(None, false));
    running.coordinator.insert_recording(1);
    running.nothing_more();
}
