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

/// Longer than a hold shortcut's hold time.
const PAST_HOLD: Duration = Duration::from_millis(HOLD_MS + 50);

/// Longer than the debounce and a release's grace.
const APART: Duration = Duration::from_millis(100);

/// The library whose hold shortcuts the coordinator times itself.
const PLAIN: KeyboardImplementation = KeyboardImplementation::Tauri;

fn applying(settings: &AppSettings, platform: KeyPlatform, layer: &str) -> Applies {
    let kept = WHO.while_it_decides(|| KeptWorkflows::default().of(settings, platform, PLAIN));
    (settings.clone(), kept, layer.to_string())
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

    /// ⌃X, the hold shortcut, goes down or up.
    fn x(&self, pressed: bool) {
        self.key("ctrl+x", pressed);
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

    /// A first recording of ⌃X was inserted, and its text is worked on.
    #[track_caller]
    fn at_work_after_x(&self) {
        self.x(true);
        assert_eq!(self.next(), Told::Offer(Some(1), true));
        assert_eq!(self.next(), Told::Start);
        std::thread::sleep(PAST_HOLD);
        self.x(false);
        std::thread::sleep(APART);
        self.inserts(1, "the first");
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

/// ⌃Space starts, ⌃X holds and cuts to a spoken instruction, and no box of a
/// key ends a recording any more.
fn an_instruction_on_the_hold_and_no_end(platform: KeyPlatform) -> AppSettings {
    let mut settings = with_lists(platform, PLAIN, |settings| {
        settings.start_keys = vec![start("start", "ctrl+space")];
        settings.hold_keys = vec![end("x", "ctrl+x")];
        settings.end_keys = Vec::new();
        settings.instruction_keys = vec![end("instruction", "ctrl+x")];
    });
    let ends = |exit: &Exit| {
        matches!(exit.on, On::Press | On::Release)
            && (exit.steps.iter()).any(|step| step.action == Action::StopRecording)
            && !(exit.steps.iter()).any(|step| step.action == Action::StartInstruction)
    };
    while let Some(exit) = exits_of(&settings, platform).into_iter().find(ends) {
        settings = without(&settings, &[exit.id], platform).expect("the page takes it");
    }
    settings
}

/// Pressed while the text before is worked on, held past its hold time, up
/// again by then or not: the next recording starts with an offer of its own,
/// a click on the last one's does nothing to it, and once it ended no
/// microphone opens by itself.
#[test]
fn a_press_during_the_work_on_a_text_starts_with_an_offer_of_its_own() {
    for platform in SYSTEMS {
        for up_before in [true, false] {
            let name = format!("{platform:?}, up before: {up_before}");
            let settings = without_its_end(platform, PLAIN);
            let running = Running::with(applying(&settings, platform, "default"));
            running.at_work_after_x();
            running.x(true);
            std::thread::sleep(PAST_HOLD);
            if up_before {
                running.x(false);
                std::thread::sleep(APART);
            }
            running.coordinator.insert_recording(1);
            running.nothing_more();
            running.coordinator.notify_processing_finished();
            assert_eq!(running.next(), Told::Offer(Some(2), true), "{name}");
            assert_eq!(running.next(), Told::Start, "{name}");
            running.coordinator.insert_recording(1);
            running.nothing_more();
            if !up_before {
                running.x(false);
                std::thread::sleep(APART);
            }
            running.nothing_more();
            running.inserts(2, &name);
            running.coordinator.notify_processing_finished();
            running.nothing_more();
        }
    }
}

/// A cancel during the work on a text takes the press that waits with it: no
/// microphone opens once that work is over, whether the key is up by then or
/// goes up later.
#[test]
fn a_cancel_during_the_work_leaves_no_press_that_records_unseen() {
    for platform in SYSTEMS {
        for up_before in [true, false] {
            let name = format!("{platform:?}, up before: {up_before}");
            let settings = without_its_end(platform, PLAIN);
            let running = Running::with(applying(&settings, platform, "default"));
            running.at_work_after_x();
            running.x(true);
            std::thread::sleep(PAST_HOLD);
            if up_before {
                running.x(false);
                std::thread::sleep(APART);
            }
            running.coordinator.cancel();
            assert_eq!(running.next(), Told::Dropped, "{name}");
            running.coordinator.notify_processing_finished();
            running.nothing_more();
            if !up_before {
                running.x(false);
            }
            running.nothing_more();
            // The next one is as ever.
            running.x(true);
            assert_eq!(running.next(), Told::Offer(Some(2), true), "{name}");
            assert_eq!(running.next(), Told::Start, "{name}");
            running.inserts(2, &name);
        }
    }
}

/// Another profile's keys apply since the press that waited: they say whether
/// a key ends the recording it starts, as the ones registered then.
#[test]
fn a_profile_that_changed_during_the_work_has_its_say_in_the_offer() {
    for platform in SYSTEMS {
        let ends = applying(&a_start_and_a_hold(platform, PLAIN), platform, "default");
        let none = applying(&without_its_end(platform, PLAIN), platform, "work");
        // ⌃Space ends it in the profile it was pressed in, nothing does in
        // the one that applies.
        let running = Running::with(ends.clone());
        running.tap("ctrl+space");
        assert_eq!(running.next(), Told::Start);
        running.tap("ctrl+space");
        assert!(matches!(running.next(), Told::Stop(_)));
        running.tap("ctrl+space");
        running.turn_into(&none);
        running.nothing_more();
        running.coordinator.notify_processing_finished();
        assert_eq!(running.next(), Told::Offer(Some(1), true), "{platform:?}");
        assert_eq!(running.next(), Told::Start);
        running.nothing_more();
        running.inserts(1, &format!("{platform:?}"));
        // The other way round.
        let running = Running::with(none);
        running.at_work_after_x();
        running.x(true);
        std::thread::sleep(PAST_HOLD);
        running.x(false);
        std::thread::sleep(APART);
        running.turn_into(&ends);
        running.coordinator.notify_processing_finished();
        assert_eq!(running.next(), Told::Start, "{platform:?}: ⌃Space ends it");
        running.nothing_more();
        running.tap("ctrl+space");
        assert!(matches!(running.next(), Told::Stop(EndChoice::Key(_))));
    }
}

/// ⌃X goes down in a profile that ends the recording with its release, and up
/// in one that doesn't: up while the text before is still worked on, what
/// runs then is offered.
#[test]
fn a_key_let_go_of_in_another_profile_during_the_work_leaves_its_recording_offered() {
    for platform in SYSTEMS {
        let whole = applying(&a_hold_alone(platform, PLAIN), platform, "default");
        let gone = applying(&without_its_end(platform, PLAIN), platform, "work");
        for up_before in [true, false] {
            let name = format!("{platform:?}, up before: {up_before}");
            let running = Running::with(gone.clone());
            running.at_work_after_x();
            running.turn_into(&whole);
            running.x(true);
            std::thread::sleep(PAST_HOLD);
            running.turn_into(&gone);
            if up_before {
                running.x(false);
                std::thread::sleep(APART);
            }
            running.coordinator.notify_processing_finished();
            if up_before {
                assert_eq!(running.next(), Told::Offer(Some(2), true), "{name}");
                assert_eq!(running.next(), Told::Start, "{name}");
                running.nothing_more();
                running.inserts(2, &name);
            } else {
                // Its release still ends it with its text.
                assert_eq!(running.next(), Told::Start, "{name}");
                running.nothing_more();
                running.x(false);
                let end = Told::Stop(EndChoice::Held("x".to_string()));
                assert_eq!(running.next(), end, "{name}");
            }
        }
    }
}

/// The spoken instruction on the hold shortcut keeps the offer of the
/// recording it cut: "Insert" ends both, once.
#[test]
fn an_instruction_on_the_hold_shortcut_keeps_the_offer() {
    for platform in SYSTEMS {
        for (held, name) in [(true, "held"), (false, "tapped")] {
            let name = format!("{platform:?}, {name}");
            let settings = an_instruction_on_the_hold_and_no_end(platform);
            let running = Running::with(applying(&settings, platform, "default"));
            running.tap("ctrl+space");
            assert_eq!(running.next(), Told::Offer(Some(1), true), "{name}");
            assert_eq!(running.next(), Told::Start, "{name}");
            for pressed in [true, false] {
                running.coordinator.send_instruction_key(
                    "instruction",
                    "ctrl+x",
                    pressed,
                    Duration::from_millis(HOLD_MS),
                    Instant::now(),
                );
                std::thread::sleep(if held { PAST_HOLD } else { APART });
            }
            assert_eq!(running.next(), Told::Instruction, "{name}");
            running.nothing_more();
            running.inserts(1, &name);
            running.coordinator.insert_recording(1);
            running.coordinator.notify_processing_finished();
            running.nothing_more();
        }
    }
}

/// The coordinator starts over after a panic in the middle of a start that
/// was offered: the microphone is closed, the offer goes, and the next
/// recording's number is a new one, so that a late click on the old one does
/// nothing to it.
#[test]
fn a_start_that_breaks_takes_its_offer_along() {
    let settings = without_its_end(KeyPlatform::Macos, PLAIN);
    let running = Running::with(applying(&settings, KeyPlatform::Macos, "default"));
    running.breaks.store(true, Ordering::SeqCst);
    running.x(true);
    assert_eq!(running.next(), Told::Offer(Some(1), true));
    assert_eq!(running.next(), Told::Dropped);
    assert_eq!(running.next(), Told::Offer(None, false));
    running.x(false);
    std::thread::sleep(APART);
    running.nothing_more();
    running.x(true);
    assert_eq!(running.next(), Told::Offer(Some(2), true));
    assert_eq!(running.next(), Told::Start);
    running.coordinator.insert_recording(1);
    running.nothing_more();
    running.inserts(2, "after it");
}

/// A microphone that doesn't open leaves neither a recording nor an offer.
#[test]
fn a_start_that_fails_takes_its_offer_along() {
    let settings = without_its_end(KeyPlatform::Linux, PLAIN);
    let running = Running::with(applying(&settings, KeyPlatform::Linux, "default"));
    running.fails.store(true, Ordering::SeqCst);
    running.x(true);
    assert_eq!(running.next(), Told::Offer(Some(1), true));
    assert_eq!(running.next(), Told::Start);
    assert_eq!(running.next(), Told::Offer(None, false));
    running.coordinator.insert_recording(1);
    running.nothing_more();
}
