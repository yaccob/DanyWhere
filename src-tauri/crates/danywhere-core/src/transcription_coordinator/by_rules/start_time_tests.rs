//! How long the coordinator's thread takes from a key that goes down to the
//! call that opens the microphone, by the real clock: with the coordinator
//! deciding, with the rules reckoning beside it, and with the rules
//! deciding. What the app does in that call is the same for all three, a
//! link to a server that refuses or never answers included; what a server
//! changes here is when the last dictation is worked through, so the start
//! that waits for that is measured too.

use std::sync::mpsc::{channel, Receiver, Sender};

use super::*;
use crate::append_text::KeyPlatform;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::{Action, Kept, KeptWorkflows, On, Origin, REST};

/// What the rules may take longer.
const MAY_TAKE_LONGER: Duration = Duration::from_millis(5);

/// What the thread asked the app to do, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    Start,
    Stop,
}

struct App {
    settings: AppSettings,
    kept: KeptWorkflows,
    asked: Sender<(Asked, Instant)>,
    /// Told where the workflow stands, with which its keys are registered.
    stands: Sender<()>,
}

impl EffectRunner for App {
    fn stands(&mut self, _: &Standing) {
        let _ = self.stands.send(());
    }
    fn start(&mut self, _: &str, _: &str) -> bool {
        self.asked.send((Asked::Start, Instant::now())).unwrap();
        true
    }
    fn stop(&mut self, _: &str, _: &str, _: &EndChoice) {
        self.asked.send((Asked::Stop, Instant::now())).unwrap();
    }
    fn discard(&mut self, _: &str) {}
    fn cancel(&mut self, _: &Cancelling) {}
    fn phase(&mut self, _: RecordingPhase) {}
    fn phase_changed(&mut self, _: DictationPhase, _: DictationPhase) {}
    fn roles(&mut self, binding_id: &str) -> Roles {
        let kept = self.workflow().unwrap();
        crate::workflow::roles::roles(&kept, &self.settings, binding_id)
    }
    fn workflow(&mut self) -> Option<Arc<Kept>> {
        let library = self.settings.keyboard_implementation;
        Some(self.kept.of(&self.settings, KeyPlatform::Macos, library))
    }
}

/// A hand at the key that starts and one that ends, and what is asked for.
struct Hand {
    coordinator: TranscriptionCoordinator,
    asked: Receiver<(Asked, Instant)>,
    start: (String, String),
    end: (String, String),
}

/// Long enough for a release to count and for a press not to bounce.
const REST_BETWEEN: Duration = Duration::from_millis(80);

impl Hand {
    fn new(who: DecidedBy, settings: &AppSettings, prepared: bool) -> Self {
        let (tx, asked) = channel();
        let (stands, told) = channel();
        let kept = KeptWorkflows::default();
        let made = kept.of(
            settings,
            KeyPlatform::Macos,
            settings.keyboard_implementation,
        );
        let made = &made.made;
        let presses = |from: u32, does: Action| {
            let exits = made.workflow.exits.iter();
            exits.filter_map(move |exit| {
                let id = match made.origins.get(&exit.id)? {
                    Origin::Starts { binding_id } => binding_id.clone(),
                    Origin::Ends(EndChoice::Key(id)) => id.clone(),
                    _ => return None,
                };
                let does = |step: &crate::workflow::Step| step.action == does;
                (exit.on == On::Press && exit.from == from && exit.steps.iter().any(does))
                    .then(|| (id, exit.keys.clone().unwrap(), exit.to))
            })
        };
        // A key whose tap goes on recording, and one that ends it.
        let tapped = |keys: &String, held: u32| {
            let mut exits = made.workflow.exits.iter();
            exits.find(|exit| {
                exit.from == held && exit.on == On::Release && exit.keys.as_ref() == Some(keys)
            })
        };
        let mut starts = presses(REST, Action::StartRecording);
        let found = starts.find_map(|(id, keys, held)| {
            let recorded = tapped(&keys, held)?.to;
            let (end, ends, _) = presses(recorded, Action::StopRecording).next()?;
            Some(((id, keys), (end, ends)))
        });
        let (start, end) = found.expect("a key that starts and one that ends");
        // The app works the workflows out as it starts and tells the rules
        // which one applies, before a key is registered.
        let kept = KeptWorkflows::default();
        if prepared {
            kept.of(
                settings,
                KeyPlatform::Macos,
                settings.keyboard_implementation,
            );
        }
        let app = App {
            settings: settings.clone(),
            kept,
            asked: tx,
            stands,
        };
        let coordinator = TranscriptionCoordinator::decided_by(who, app);
        if prepared && coordinator.goes_by_rules() {
            let began = Instant::now();
            coordinator.workflow_changed();
            let told = told.recv_timeout(Duration::from_secs(5));
            told.expect("its keys are registered");
            println!("  the workflow is taken up in {:?}", began.elapsed());
        }
        Self {
            coordinator,
            asked,
            start,
            end,
        }
    }

    fn tap(&self, starts: bool) -> Instant {
        std::thread::sleep(REST_BETWEEN);
        let (id, keys) = if starts { &self.start } else { &self.end };
        let hold = Duration::from_millis(300);
        let at = Instant::now();
        for is_pressed in [true, false] {
            let now = Instant::now();
            // A key that starts too ends as one of the keys that start.
            if starts || *keys == self.start.1 {
                let id = &self.start.0;
                self.coordinator.send_input(id, keys, is_pressed, hold, now);
            } else {
                let end = Command::EndKey {
                    end_id: id.clone(),
                    key: keys.clone(),
                    is_pressed,
                    hold_threshold: hold,
                    received_at: now,
                };
                self.coordinator.tx.send(end).unwrap();
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        at
    }

    fn waits_for(&self, what: Asked) -> Instant {
        let asked = self.asked.recv_timeout(Duration::from_secs(5));
        let (asked, at) = asked.unwrap_or_else(|_| panic!("no {what:?}"));
        assert_eq!(asked, what);
        at
    }

    fn worked(&self) -> Instant {
        let at = Instant::now();
        self.coordinator
            .tx
            .send(Command::ProcessingFinished)
            .unwrap();
        at
    }
}

/// From the press, or from the end of the last dictation, to the start.
#[derive(Default)]
struct Took {
    /// The first dictation after the app's start.
    first: Vec<Duration>,
    /// One whose key comes before the app is through with its start.
    early: Vec<Duration>,
    /// The next one, whose server refused the last one at once.
    refused: Vec<Duration>,
    /// One that waited for a dictation whose server never answered, until
    /// that was given up on.
    given_up: Vec<Duration>,
}

/// Where [`Took::early`] is among what [`took`] gives.
const EARLY: usize = 1;

fn middle(of: &mut [Duration]) -> Duration {
    of.sort();
    of[of.len() / 2]
}

fn took(who: DecidedBy, settings: &AppSettings) -> [Duration; 4] {
    let mut took = Took::default();
    for _ in 0..7 {
        let hand = Hand::new(who, settings, false);
        let pressed = hand.tap(true);
        took.early.push(hand.waits_for(Asked::Start) - pressed);
        let hand = Hand::new(who, settings, true);
        let pressed = hand.tap(true);
        took.first.push(hand.waits_for(Asked::Start) - pressed);
        for _ in 0..3 {
            hand.tap(false);
            hand.waits_for(Asked::Stop);
            hand.worked();
            let pressed = hand.tap(true);
            took.refused.push(hand.waits_for(Asked::Start) - pressed);
        }
        hand.tap(false);
        hand.waits_for(Asked::Stop);
        hand.tap(true);
        std::thread::sleep(Duration::from_millis(200));
        assert!(hand.asked.try_recv().is_err(), "it waits");
        let over = hand.worked();
        took.given_up.push(hand.waits_for(Asked::Start) - over);
    }
    [
        middle(&mut took.first),
        middle(&mut took.early),
        middle(&mut took.refused),
        middle(&mut took.given_up),
    ]
}

#[test]
#[ignore = "by the real clock: run on purpose, alone, with --ignored"]
fn a_dictation_begins_as_soon_by_the_rules() {
    use super::workflow_states::factory;
    let library = KeyboardImplementation::Tauri;
    let as_new = factory(KeyPlatform::Macos, library);
    let mut late = Vec::new();
    for (name, settings) in [
        ("the factory's keys", as_new.clone()),
        (
            "the user's keys",
            super::beside_the_rules::the_user_s(as_new, KeyPlatform::Macos),
        ),
    ] {
        let today = took(DecidedBy::Coordinator, &settings);
        println!(
            "{name}: first, before the app was through, after a refusal, after a silent server"
        );
        println!("  the coordinator decides    {today:?}");
        for who in [DecidedBy::CoordinatorBesideRules, DecidedBy::Rules] {
            let took = took(who, &settings);
            println!("  {who:<26?} {took:?}");
            for (at, (took, today)) in took.iter().zip(&today).enumerate() {
                // The app is through before a key is registered.
                if at == EARLY {
                    continue;
                }
                if *took > *today + MAY_TAKE_LONGER {
                    late.push(format!("{name}, {who:?}: {took:?}, today {today:?}"));
                }
            }
        }
    }
    assert!(late.is_empty(), "{late:#?}");
}
