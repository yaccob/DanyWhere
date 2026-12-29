//! The keys on loan with the threads a press goes through, each of which hangs
//! in turn: the coordinator's, the shortcuts' and one that stands in for
//! handy-keys'; and the main thread, which none of these keys needs.

use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;
use crate::shortcut::backend::fake::{binding, CallLog, RecordingBackend};
use crate::shortcut::lifecycle::{forget_cancel, reconcile_cancel};
use danywhere_core::transcription_coordinator::{
    Cancelling, DecidedBy, DictationPhase, EffectRunner, RecordingPhase,
};
use danywhere_core::workflow::decide::binding_of_other;

/// How long a test waits for what should come, and for what shouldn't: past
/// the two seconds after which the keys are given back.
const PATIENCE: Duration = Duration::from_secs(20);
const LONG_ENOUGH: Duration = Duration::from_millis(3_500);

/// A coordinator that records nothing.
struct Idle;

impl EffectRunner for Idle {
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
    fn roles(&mut self, _binding_id: &str) -> danywhere_core::start_keys::Roles {
        Default::default()
    }
}

/// A thread that runs what it is handed.
fn thread() -> Sender<Answer> {
    let (tasks, handed) = mpsc::channel::<Answer>();
    std::thread::spawn(move || handed.into_iter().for_each(|task| task()));
    tasks
}

/// The keys the library takes, by their bindings.
type Taken = Arc<Mutex<BTreeSet<String>>>;

struct Library(Taken);

impl ShortcutBackend for Library {
    fn implementation(&self) -> KeyboardImplementation {
        KeyboardImplementation::HandyKeys
    }
    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.0.lock().unwrap().insert(binding.id.clone());
        Ok(())
    }
    fn register_as(&self, binding: &ShortcutBinding, _how: How) -> Result<(), String> {
        self.register(binding)
    }
    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.0.lock().unwrap().remove(&binding.id);
        Ok(())
    }
}

/// The threads, and the way to them.
#[derive(Clone)]
struct Threads {
    flow: Arc<TranscriptionCoordinator>,
    work: Arc<ShortcutWork>,
    keyboard: Sender<Answer>,
    taken: Taken,
    back: Sender<Vec<ShortcutBinding>>,
}

impl Way for Threads {
    fn ask(&self, part: Part, answer: Answer) {
        match part {
            Part::Flow => self.flow.ask(answer),
            Part::Registration => self.work.send("say that it goes on", answer),
            Part::Keyboard => {
                let _ = self.keyboard.send(answer);
            }
        }
    }
    fn let_go(&self, keys: &[ShortcutBinding]) -> bool {
        let mut taken = self.taken.lock().unwrap();
        for key in keys {
            taken.remove(&key.id);
        }
        true
    }
    fn back(&self, keys: Vec<ShortcutBinding>) {
        let _ = self.back.send(keys);
    }
}

impl Threads {
    fn start() -> (Self, Receiver<Vec<ShortcutBinding>>) {
        let (back, comes_back) = mpsc::channel();
        let threads = Self {
            flow: Arc::new(TranscriptionCoordinator::decided_by(DecidedBy::Rules, Idle)),
            work: Arc::new(ShortcutWork::start("test-shortcuts").unwrap()),
            keyboard: thread(),
            taken: Taken::default(),
            back,
        };
        (threads, comes_back)
    }

    /// `part` hangs until what this gives back is dropped.
    fn hangs(&self, part: Part) -> Sender<()> {
        let (goes_on, waits) = mpsc::channel::<()>();
        self.ask(
            part,
            Box::new(move || {
                let _ = waits.recv();
            }),
        );
        goes_on
    }

    fn taken(&self) -> Vec<String> {
        self.taken.lock().unwrap().iter().cloned().collect()
    }

    /// Whether `ids` are taken within `limit`.
    fn come_to(&self, ids: &[&str], limit: Duration) -> bool {
        let until = Instant::now() + limit;
        while Instant::now() < until {
            if self.taken() == ids {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }
}

/// What a recording that ends on any other key takes, by the ids' order.
fn keys() -> Vec<ShortcutBinding> {
    vec![
        binding("cancel", "escape"),
        binding("start_key:transcribe", "ctrl+space"),
        binding("workflow_state:key:return", "return"),
        binding(&binding_of_other(1), "e"),
    ]
}

fn all_ids(keys: &[ShortcutBinding]) -> Vec<&str> {
    keys.iter().map(|key| key.id.as_str()).collect()
}

#[test]
fn whichever_thread_hangs_a_person_types_again_soon_and_the_recording_gets_its_keys_back() {
    for part in [Part::Flow, Part::Registration, Part::Keyboard] {
        let (threads, comes_back) = Threads::start();
        let backend = Leased {
            backend: Box::new(Library(threads.taken.clone())),
            lease: KeyLease::new(threads.clone()),
        };
        let keys = keys();
        for key in &keys {
            backend.register(key).unwrap();
        }
        assert!(threads.come_to(&all_ids(&keys), PATIENCE), "{part:?}");

        let goes_on = threads.hangs(part);
        let start = ["start_key:transcribe"];
        assert!(threads.come_to(&start, PATIENCE), "{part:?}: given back");
        // A pass meanwhile takes none of them again, nor finds one to let go of.
        assert!(backend.register(&keys[3]).is_err(), "{part:?}");
        assert!(backend.unregister(&keys[0]).is_ok(), "{part:?}");
        assert_eq!(threads.taken(), start, "{part:?}");
        assert!(comes_back.try_recv().is_err(), "{part:?}: it hangs still");

        drop(goes_on);
        let given = comes_back.recv_timeout(PATIENCE).expect("all answer again");
        assert_eq!(given.len(), 3, "{part:?}");
        for key in &given {
            backend.register(key).unwrap();
        }
        assert_eq!(threads.taken(), all_ids(&keys), "{part:?}: taken anew");
    }
}

/// Escape, which is asked for as the recording begins to show: whether it was
/// among the keys given back or was turned down while they were, it is there
/// once all answer again.
#[test]
fn escape_is_there_again_whenever_it_was_asked_for() {
    for asked_before in [true, false] {
        let (threads, comes_back) = Threads::start();
        let backend = Leased {
            backend: Box::new(Library(threads.taken.clone())),
            lease: KeyLease::new(threads.clone()),
        };
        let (escape, other) = (binding("cancel", "escape"), &keys()[3]);
        let mut registered = false;
        let mut wanted = |given_back: &[ShortcutBinding]| {
            forget_cancel(given_back, &mut registered);
            reconcile_cancel(&backend, &escape, true, &mut registered);
            registered
        };
        if asked_before {
            assert!(wanted(&[]));
        }
        backend.register(other).unwrap();
        let goes_on = threads.hangs(Part::Flow);
        assert!(threads.come_to(&[], PATIENCE), "given back");
        if !asked_before {
            assert!(!wanted(&[]), "turned down for now");
        }
        drop(goes_on);
        let given = comes_back.recv_timeout(PATIENCE).expect("all answer again");
        assert!(wanted(&given), "asked before: {asked_before}");
        assert_eq!(threads.taken(), ["cancel"]);
    }
}

/// The main thread stands still, as while a menu is open: these keys don't
/// need it, so none is given back and nothing is lost.
#[test]
fn the_main_thread_may_stand_still() {
    let (threads, comes_back) = Threads::start();
    let main = thread();
    let (says, said) = mpsc::channel();
    let (goes_on, waits) = mpsc::channel::<()>();
    let stands_still = move || {
        says.send(std::thread::current().id()).unwrap();
        let _ = waits.recv();
    };
    main.send(Box::new(stands_still)).unwrap();
    threads.work.never_waits(said.recv().unwrap());
    let backend = Leased {
        backend: Box::new(Library(threads.taken.clone())),
        lease: KeyLease::new(threads.clone()),
    };
    let keys = keys();
    for key in &keys {
        backend.register(key).unwrap();
    }
    std::thread::sleep(LONG_ENOUGH);
    assert_eq!(threads.taken(), all_ids(&keys));
    assert!(comes_back.try_recv().is_err());
    // And they are let go of as ever.
    for key in &keys {
        backend.unregister(key).unwrap();
    }
    assert_eq!(threads.taken(), Vec::<String>::new());
    drop(goes_on);
}

/// Whatever a backend says of a key taken as any other key, whoever hears it
/// from here learns neither its number nor its name.
#[test]
fn an_error_about_any_other_key_names_none() {
    let id = binding_of_other(1024);
    let (threads, _comes_back) = Threads::start();
    let library = RecordingBackend::new(KeyboardImplementation::HandyKeys, &CallLog::default());
    let library = library.refusing_register(&id).refusing_unregister(&id);
    let other = binding(&id, "e");
    let leased = |library: &RecordingBackend| Leased {
        backend: Box::new(library.clone()),
        lease: KeyLease::by_hand(threads.clone()),
    };
    let backend = leased(&library);
    let errors = [backend.register(&other), backend.unregister(&other)];
    for error in errors.map(|done| done.expect_err("refused")) {
        assert_eq!(error, "a key taken as any other key");
    }
    // One given up on is told from a refused one still, and tried again.
    let library = RecordingBackend::new(KeyboardImplementation::HandyKeys, &CallLog::default());
    let error = leased(&library.giving_up_once_on(&id)).register(&other);
    let error = error.expect_err("no answer");
    assert!(
        handy_keys::gave_up(&error) && !error.contains("1024"),
        "{error}"
    );
    // Any other binding's error stays as it is.
    let library = RecordingBackend::new(KeyboardImplementation::HandyKeys, &CallLog::default());
    let own = leased(&library.refusing_register("own")).register(&binding("own", "return"));
    assert_eq!(own, Err("own refused".to_string()));
}
