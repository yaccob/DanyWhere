//! The same with handy-keys' own thread in between, as the app has it: the
//! taking off goes through `handy_keys::unregister_through`, which gives up
//! waiting for that thread after its limit, while the thread, as handy-keys'
//! does, first reports what the person pressed and let go of meanwhile and
//! only then takes the shortcut off. A taking off given up on counts as
//! done only once that thread did it: the person's release reaches the
//! coordinator, and only once.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use danywhere_core::key_combo::Modifiers;
use danywhere_core::own_keys::{Edge, Heard, OwnKeys, Release};
use danywhere_core::settings::{KeyboardImplementation, ShortcutBinding};

use super::{binding, next, paste_with, Handy, Keyboard, Shortcuts, CTRL, PATIENCE, QUIET};
use crate::shortcut::backend::{ShortcutBackend, Unregistered};
use crate::shortcut::handy_keys::{
    answer_unregister, register_through, unregister_through, ManagerCommand,
};

/// How long a taking off waits for handy-keys' thread here before it gives
/// up: shorter than the shortcuts' thread is waited for (`LIMIT`), as in
/// the app.
const GIVE_UP: Duration = Duration::from_millis(100);

/// What reaches handy-keys' thread from the keyboard.
enum Input {
    /// The person pressed or let go of a modifier.
    Edge { modifier: Modifiers, down: bool },
    /// The thread runs a shortcut's action that waits until `gate` is sent
    /// to or dropped, after it said so on `started`.
    Busy {
        gate: Receiver<()>,
        started: Sender<()>,
    },
}

/// handy-keys' thread as the app's (`HandyKeysState::manager_thread`):
/// reports what came from the keyboard first, each report handled on that
/// thread as the app's handler does, and only then takes a command, so a
/// press that waited while the thread ran an action comes before the
/// taking off asked meanwhile.
struct Manager {
    keyboard: Keyboard,
    own: OwnKeys,
    input: Sender<Input>,
    commands: Arc<Mutex<Sender<ManagerCommand>>>,
    /// The press of a modifier the person makes right before the backend
    /// asks the thread to take a shortcut off (after the keyboard was read
    /// for it), with the action it sets off then waiting on the gate kept
    /// in `busy`.
    press_at_unregister: Arc<Mutex<Option<Modifiers>>>,
    busy: Arc<Mutex<Option<Sender<()>>>>,
    thread: Option<JoinHandle<()>>,
}

impl Manager {
    fn start(bindings: &[(&str, &str)]) -> (Self, Receiver<(String, Edge)>) {
        let keyboard = Keyboard::default();
        let own = OwnKeys::new();
        own.read_keyboards_with(Arc::new(keyboard.clone()));
        let (reach, reached) = mpsc::channel();
        let (input, inputs) = mpsc::channel();
        let (commands, received) = mpsc::channel();
        let thread_own = own.clone();
        let thread = std::thread::spawn(move || run(inputs, received, thread_own, reach));
        let manager = Self {
            keyboard,
            own,
            input,
            commands: Arc::new(Mutex::new(commands)),
            press_at_unregister: Arc::default(),
            busy: Arc::default(),
            thread: Some(thread),
        };
        let backend = manager.backend();
        for (id, keys) in bindings {
            backend.register(&binding(id, keys)).unwrap();
        }
        (manager, reached)
    }

    fn backend(&self) -> Through {
        Through {
            keyboard: self.keyboard.clone(),
            input: self.input.clone(),
            commands: self.commands.clone(),
            press_at_unregister: self.press_at_unregister.clone(),
            busy: self.busy.clone(),
        }
    }

    /// The person presses or lets go of `modifier`: the kernel's state at
    /// once, what handy-keys reports of it once its thread comes to it.
    fn person(&self, modifier: Modifiers, down: bool) {
        person(&self.keyboard, &self.input, modifier, down);
    }

    /// Lets the action the thread runs (`press_at_unregister`) end.
    fn free(&self) {
        self.busy.lock().unwrap().take();
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        self.free();
        let _ = self.commands.lock().unwrap().send(ManagerCommand::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn person(keyboard: &Keyboard, input: &Sender<Input>, modifier: Modifiers, down: bool) {
    {
        let mut held = keyboard.0.lock().unwrap();
        if down {
            held.modifiers |= modifier;
        } else {
            held.modifiers &= !modifier;
        }
    }
    let _ = input.send(Input::Edge { modifier, down });
}

/// The thread's loop.
fn run(
    inputs: Receiver<Input>,
    commands: Receiver<ManagerCommand>,
    own: OwnKeys,
    reach: Sender<(String, Edge)>,
) {
    let mut handy = Handy::default();
    loop {
        while let Ok(input) = inputs.try_recv() {
            match input {
                Input::Edge { modifier, down } => {
                    for (keys, edge) in handy.edge(modifier, down) {
                        handle(&own, &reach, &keys, edge);
                    }
                }
                Input::Busy { gate, started } => {
                    let _ = started.send(());
                    let _ = gate.recv();
                }
            }
        }
        match commands.recv_timeout(Duration::from_millis(5)) {
            Ok(ManagerCommand::Register {
                binding_id,
                hotkey_string,
                response,
                ..
            }) => {
                handy.unregister(&binding_id);
                handy.register(&binding_id, &hotkey_string);
                let _ = response.send(Ok(()));
            }
            Ok(ManagerCommand::Unregister {
                binding_id,
                response,
                done,
            }) => {
                handy.unregister(&binding_id);
                answer_unregister(Ok(()), response, done);
            }
            Ok(ManagerCommand::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

/// The app's shortcut handler, on handy-keys' thread: the ledger decides,
/// the person's edges reach the coordinator, a release held back reaches it
/// once due.
fn handle(own: &OwnKeys, reach: &Sender<(String, Edge)>, keys: &str, edge: Edge) {
    let release: Release = {
        let (reach, keys) = (reach.clone(), keys.to_string());
        Box::new(move || {
            let _ = reach.send((keys, Edge::Up));
        })
    };
    if own.heard_then(keys, edge, Instant::now(), release) == Heard::Persons {
        let _ = reach.send((keys.to_string(), edge));
    }
}

/// The handy-keys backend through the thread, as `HandyKeysState` is: a
/// registration waits for its answer as long as a test may, a taking off
/// [`GIVE_UP`].
#[derive(Clone)]
struct Through {
    keyboard: Keyboard,
    input: Sender<Input>,
    commands: Arc<Mutex<Sender<ManagerCommand>>>,
    press_at_unregister: Arc<Mutex<Option<Modifiers>>>,
    busy: Arc<Mutex<Option<Sender<()>>>>,
}

impl Through {
    /// The person's press of `press_at_unregister`, if one is due: handy-keys'
    /// thread reports it and then runs the action it sets off, which waits.
    fn press_if_due(&self) {
        let Some(modifier) = self.press_at_unregister.lock().unwrap().take() else {
            return;
        };
        person(&self.keyboard, &self.input, modifier, true);
        let (gate_open, gate) = mpsc::channel();
        let (started, has_started) = mpsc::channel();
        *self.busy.lock().unwrap() = Some(gate_open);
        let _ = self.input.send(Input::Busy { gate, started });
        has_started.recv_timeout(PATIENCE).unwrap();
    }
}

impl ShortcutBackend for Through {
    fn implementation(&self) -> KeyboardImplementation {
        KeyboardImplementation::HandyKeys
    }

    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        register_through(
            &self.commands,
            &binding.id,
            &binding.current_binding,
            None,
            PATIENCE,
        )
    }

    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.unregister_noting(binding).map(|_| ())
    }

    fn unregister_noting(&self, binding: &ShortcutBinding) -> Result<Unregistered, String> {
        self.press_if_due();
        unregister_through(&self.commands, &binding.id, GIVE_UP)
    }
}

/// handy-keys' thread runs an action longer than a taking off waits for
/// it, and the person presses the hold shortcut on Ctrl alone in that time
/// and lets go after the shortcut was taken off and registered again: the
/// release reaches the coordinator, though handy-keys never reports it.
#[test]
fn a_hold_pressed_while_handy_keys_takes_its_shortcut_off_late_ends_at_the_persons_release() {
    let bindings = [("hold", "ctrl")];
    let (manager, reached) = Manager::start(&bindings);
    let mut shortcuts = Shortcuts::new(&manager.backend(), &bindings);
    // handy-keys' thread runs an action that waits.
    let (gate_open, gate) = mpsc::channel();
    let (started, has_started) = mpsc::channel();
    manager.input.send(Input::Busy { gate, started }).unwrap();
    has_started.recv_timeout(PATIENCE).unwrap();
    paste_with(&manager.own, &mut shortcuts);
    // The taking off was given up on and the paste went; the person presses
    // before handy-keys' thread comes to the taking off.
    manager.person(CTRL, true);
    drop(gate_open);
    assert_eq!(next(&reached, PATIENCE), Some(("ctrl".into(), Edge::Down)));
    shortcuts.settled();
    manager.person(CTRL, false);
    assert_eq!(
        next(&reached, PATIENCE),
        Some(("ctrl".into(), Edge::Up)),
        "the release reaches the coordinator"
    );
    assert_eq!(next(&reached, QUIET), None, "once");
}

/// The person's press came right after the keyboard was read for the
/// taking off, and the action it set off keeps handy-keys' thread longer
/// than the taking off waits; the person lets go meanwhile, which handy-keys
/// reports itself once its thread is free, before it takes the shortcut
/// off: the release reaches the coordinator once, and the next press is
/// the person's.
#[test]
fn a_release_handy_keys_reports_before_its_late_taking_off_comes_once() {
    let bindings = [("hold", "ctrl")];
    let (manager, reached) = Manager::start(&bindings);
    let mut shortcuts = Shortcuts::new(&manager.backend(), &bindings);
    *manager.press_at_unregister.lock().unwrap() = Some(CTRL);
    paste_with(&manager.own, &mut shortcuts);
    assert_eq!(next(&reached, PATIENCE), Some(("ctrl".into(), Edge::Down)));
    manager.person(CTRL, false);
    // Whatever would hand on a release by itself had time to.
    std::thread::sleep(QUIET);
    manager.free();
    assert_eq!(
        next(&reached, PATIENCE),
        Some(("ctrl".into(), Edge::Up)),
        "the release reaches the coordinator"
    );
    assert_eq!(next(&reached, QUIET), None, "once");
    shortcuts.settled();
    manager.person(CTRL, true);
    assert_eq!(
        next(&reached, PATIENCE),
        Some(("ctrl".into(), Edge::Down)),
        "the next press is the person's"
    );
}
