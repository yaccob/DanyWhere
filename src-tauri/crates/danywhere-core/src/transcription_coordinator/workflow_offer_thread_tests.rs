//! "Insert" as the coordinator's own thread offers it (`insert_offer`): what
//! the app is told and in which order, a profile changed in the middle of the
//! recording though no key moves, a hold time that passes by itself, clicks
//! that come twice or late, and a cancel at the same moment.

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
    /// An offer, and whether it came before what it belongs to.
    Offer(Option<u32>, bool),
}

/// The keys that apply: the settings, their workflow and its layer.
type Applies = (AppSettings, Arc<Kept>, String);

struct App {
    applies: Arc<Mutex<Applies>>,
    told: Sender<Told>,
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
        self.tell(Told::Start);
        true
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
}

const SOON: Duration = Duration::from_secs(10);

/// The library whose hold shortcuts the coordinator times itself.
const PLAIN: KeyboardImplementation = KeyboardImplementation::Tauri;

fn applying(settings: &AppSettings, platform: KeyPlatform, layer: &str) -> Applies {
    let kept = KeptWorkflows::default().of(settings, platform, PLAIN);
    (settings.clone(), kept, layer.to_string())
}

impl Running {
    fn with(applies: Applies) -> Self {
        let applies = Arc::new(Mutex::new(applies));
        let (tell, told) = channel();
        let coordinator = TranscriptionCoordinator::with_runner(App {
            applies: Arc::clone(&applies),
            told: tell,
        });
        Self {
            coordinator,
            applies,
            told,
        }
    }

    /// ⌃X, the hold shortcut, goes down or up, under the binding the app
    /// registers it with.
    fn x(&self, pressed: bool) {
        let binding = {
            let (settings, kept, _) = &*self.applies.lock().unwrap();
            let (_, platform, library) = kept.made_with.expect("made of lists");
            let at_rest = registered(settings, kept, platform, library, false);
            let x = at_rest.into_iter().find(|b| b.current_binding == "ctrl+x");
            x.expect("registered").id
        };
        self.coordinator.send_input(
            &binding,
            "ctrl+x",
            pressed,
            Duration::from_millis(HOLD_MS),
            Instant::now(),
        );
    }

    /// The keys of `applies` do from now on; no key moves.
    fn turn_into(&self, applies: &Applies) {
        *self.applies.lock().unwrap() = applies.clone();
        self.coordinator.workflow_changed();
    }

    fn next(&self) -> Told {
        self.told.recv_timeout(SOON).expect("told")
    }

    /// Nothing more is told once what was sent is done with.
    fn nothing_more(&self) {
        let quiet = self.told.recv_timeout(Duration::from_millis(200));
        assert!(quiet.is_err(), "{quiet:?}");
    }
}

/// The offer comes before the start is carried out, and goes before the end is:
/// whoever shows the recording knows it by then. Each click ends its own.
#[test]
fn each_recording_is_offered_before_it_starts_and_inserted_once() {
    for platform in SYSTEMS {
        let settings = without_its_end(platform, PLAIN);
        let running = Running::with(applying(&settings, platform, "default"));
        for turn in 1..=2 {
            running.x(true);
            assert_eq!(running.next(), Told::Offer(Some(turn), true));
            assert_eq!(running.next(), Told::Start);
            std::thread::sleep(Duration::from_millis(HOLD_MS + 50));
            running.x(false);
            std::thread::sleep(RELEASE_GRACE + Duration::from_millis(50));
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
    let settings = without_its_end(platform, PLAIN);
    for cancel_first in [true, false] {
        let running = Running::with(applying(&settings, platform, "default"));
        running.x(true);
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
    for platform in SYSTEMS {
        let whole = a_hold_alone(platform, PLAIN);
        let gone = without_its_end(platform, PLAIN);
        let ends = applying(&whole, platform, "default");
        let runs_on = applying(&gone, platform, "work");
        let running = Running::with(ends.clone());
        running.x(true);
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
        // Its key moves there, and the offer stays.
        std::thread::sleep(Duration::from_millis(HOLD_MS + 50));
        running.x(false);
        running.nothing_more();
        running.coordinator.insert_recording(2);
        assert_eq!(running.next(), Told::Offer(None, true));
        assert_eq!(running.next(), Told::Stop(EndChoice::AsSpoken));
    }
}

/// ⌃X starts and holds. Tapped, its next press ends the recording; held past
/// its hold time, nothing does, and that comes by the clock alone.
#[test]
fn a_hold_time_that_passes_brings_the_offer_by_itself() {
    for platform in SYSTEMS {
        let whole = with_lists(platform, PLAIN, |settings| {
            settings.start_keys = vec![start("x", "ctrl+x")];
            settings.hold_keys = vec![end("x", "ctrl+x")];
            settings.end_keys = vec![end("x", "ctrl+x")];
        });
        let exits = exits_of(&whole, platform);
        let time = exits.iter().find(|exit| exit.on == On::Time).unwrap();
        // No box leads out of the circle after the hold time.
        let mut settings = whole.clone();
        for exit in exits.iter().filter(|exit| exit.from == time.to) {
            if exit.on != On::Command {
                settings = without(&settings, std::slice::from_ref(&exit.id), platform)
                    .expect("the page takes it");
            }
        }
        let running = Running::with(applying(&settings, platform, "default"));
        let pressed = Instant::now();
        running.x(true);
        assert_eq!(running.next(), Told::Start, "{platform:?}");
        assert_eq!(running.next(), Told::Offer(Some(1), false), "{platform:?}");
        assert!(pressed.elapsed() >= Duration::from_millis(HOLD_MS));
        running.coordinator.insert_recording(1);
        assert_eq!(running.next(), Told::Offer(None, true));
        assert_eq!(running.next(), Told::Stop(EndChoice::AsSpoken));
    }
}
