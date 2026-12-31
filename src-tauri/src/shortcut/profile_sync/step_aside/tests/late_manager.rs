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
use danywhere_core::own_keys::{with_modifiers_aside, Edge, Heard, OwnKeys, Release};
use danywhere_core::settings::{KeyboardImplementation, ShortcutBinding};

use super::{binding, next, paste_with, Handy, Keyboard, Shortcuts, CTRL, PATIENCE, QUIET};
use crate::shortcut::backend::{ShortcutBackend, Unregistered};
use crate::shortcut::handy_keys::{
    after_late_release, answer_unregister, register_through, report_waiting, unregister_through,
    ManagerCommand,
};

/// How long a taking off waits for handy-keys' thread here before it gives
/// up: shorter than the shortcuts' thread is waited for (`LIMIT`), as in
/// the app.
const GIVE_UP: Duration = Duration::from_millis(100);

/// How long handy-keys' thread runs an action in the tests where it hangs
/// past the paste: longer than [`RETURN_WITHIN`](danywhere_core::own_keys::RETURN_WITHIN).
const HANG: Duration = Duration::from_millis(400);

/// What reaches handy-keys' thread from the keyboard.
enum Input {
    /// The person pressed or let go of a modifier.
    Edge { modifier: Modifiers, down: bool },
    /// DanyWhere's own modifier went down or up through dotool's or
    /// ydotool's device: handy-keys hears it in its one state of the
    /// modifiers, the person's keyboard doesn't hold it.
    Own { modifier: Modifiers, down: bool },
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
    /// How long a registration waits for the thread before it gives up:
    /// as long as a test may, unless a test plays one given up on.
    register_limit: Arc<Mutex<Duration>>,
    /// A key repeat of this modifier the person holds, which reaches the
    /// thread right after it carried out a registration: in the moment
    /// between a registration given up on and the release sent after it.
    repeat_after_register: Arc<Mutex<Option<Modifiers>>>,
    /// What has the shortcuts' thread register again once a release sent
    /// after a registration given up on is done ([`Manager::shortcuts`]).
    follow: Follow,
    thread: Option<JoinHandle<()>>,
}

/// The app's `profile_sync::sync_now`, once a test's shortcuts are there.
type Follow = Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>;

impl Manager {
    fn start(bindings: &[(&str, &str)]) -> (Self, Receiver<(String, Edge)>) {
        let keyboard = Keyboard::default();
        let own = OwnKeys::new();
        own.read_keyboards_with(Arc::new(keyboard.clone()));
        let (reach, reached) = mpsc::channel();
        let (input, inputs) = mpsc::channel();
        let (commands, received) = mpsc::channel();
        let thread_own = own.clone();
        let repeat_after_register: Arc<Mutex<Option<Modifiers>>> = Arc::default();
        let thread = {
            let (repeat, input) = (repeat_after_register.clone(), input.clone());
            std::thread::spawn(move || run(inputs, received, thread_own, reach, repeat, input))
        };
        let manager = Self {
            keyboard,
            own,
            input,
            commands: Arc::new(Mutex::new(commands)),
            press_at_unregister: Arc::default(),
            busy: Arc::default(),
            register_limit: Arc::new(Mutex::new(PATIENCE)),
            repeat_after_register,
            follow: Arc::default(),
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
            register_limit: self.register_limit.clone(),
            own: self.own.clone(),
            follow: self.follow.clone(),
        }
    }

    /// The shortcuts through this thread, as a test's: a release sent after
    /// a registration given up on has them register again once it is done.
    fn shortcuts(&self, bindings: &[(&str, &str)]) -> Shortcuts<Through> {
        let shortcuts = Shortcuts::new(&self.backend(), bindings);
        *self.follow.lock().unwrap() = Some(shortcuts.sync_later());
        shortcuts
    }

    /// Keeps the thread running an action until the returned sender is
    /// dropped or sent to.
    fn busy(&self) -> Sender<()> {
        let (gate_open, gate) = mpsc::channel();
        let (started, has_started) = mpsc::channel();
        self.input.send(Input::Busy { gate, started }).unwrap();
        has_started.recv_timeout(PATIENCE).unwrap();
        gate_open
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
    repeat_after_register: Arc<Mutex<Option<Modifiers>>>,
    input: Sender<Input>,
) {
    let mut handy = Handy::default();
    loop {
        report_waiting(
            || inputs.try_recv().ok(),
            |_, _| false,
            |input| match input {
                Input::Edge { modifier, down } | Input::Own { modifier, down } => {
                    for (keys, edge) in handy.edge(modifier, down) {
                        handle(&own, &reach, &keys, edge);
                    }
                }
                Input::Busy { gate, started } => {
                    let _ = started.send(());
                    let _ = gate.recv();
                }
            },
            Some(&own),
        );
        match commands.recv_timeout(Duration::from_millis(5)) {
            Ok(ManagerCommand::Register {
                binding_id,
                hotkey_string,
                response,
                ..
            }) => {
                handy.unregister(&binding_id);
                handy.register(&binding_id, &hotkey_string);
                if let Some(modifier) = repeat_after_register.lock().unwrap().take() {
                    let _ = input.send(Input::Edge {
                        modifier,
                        down: true,
                    });
                }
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
    register_limit: Arc<Mutex<Duration>>,
    own: OwnKeys,
    follow: Follow,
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
            *self.register_limit.lock().unwrap(),
            {
                let follow = self.follow.lock().unwrap().clone();
                after_late_release(
                    Some(self.own.clone()),
                    binding.current_binding.clone(),
                    move || {
                        if let Some(follow) = follow {
                            follow();
                        }
                    },
                )
            },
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
    let mut shortcuts = manager.shortcuts(&bindings);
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
    let mut shortcuts = manager.shortcuts(&bindings);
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

/// The paste's Ctrl+V through dotool: the shortcuts on Ctrl alone step
/// aside, and our Ctrl goes down and up through dotool's device, which
/// handy-keys hears whenever its thread comes to it.
fn paste_through_dotool(manager: &Manager, shortcuts: &mut Shortcuts<Through>) {
    let (own, input) = (manager.own.clone(), manager.input.clone());
    with_modifiers_aside(Some(&own), shortcuts, CTRL, std::thread::sleep, || {
        let outgoing = own.modifiers_going(CTRL);
        for down in [true, false] {
            input
                .send(Input::Own {
                    modifier: CTRL,
                    down,
                })
                .unwrap();
        }
        outgoing.went_out(Instant::now());
    });
}

/// handy-keys' thread runs an action longer than a taking off waits for it
/// and reports our Ctrl only after it, later than our modifiers count as
/// ours by the clock: nobody pressed anything, and nothing reaches the
/// coordinator; the person's next press does.
#[test]
fn our_ctrl_handy_keys_reports_after_a_hang_sets_nothing_off() {
    let bindings = [("hold", "ctrl")];
    let (manager, reached) = Manager::start(&bindings);
    let mut shortcuts = manager.shortcuts(&bindings);
    let free = manager.busy();
    paste_through_dotool(&manager, &mut shortcuts);
    std::thread::sleep(HANG);
    drop(free);
    shortcuts.settled();
    assert_eq!(next(&reached, QUIET), None, "our Ctrl is nobody's press");
    manager.person(CTRL, true);
    assert_eq!(
        next(&reached, PATIENCE),
        Some(("ctrl".into(), Edge::Down)),
        "the person's next press is theirs"
    );
}

/// The person presses the hold shortcut on Ctrl alone right after the
/// keyboard was read for the taking off, and the action that press sets
/// off keeps handy-keys' thread past the paste: the release our Ctrl makes
/// handy-keys report after the hang ends nothing while the person still
/// holds; the person's own release does, once.
#[test]
fn a_hold_the_person_keeps_through_our_late_reported_ctrl_ends_at_their_release() {
    let bindings = [("hold", "ctrl")];
    let (manager, reached) = Manager::start(&bindings);
    let mut shortcuts = manager.shortcuts(&bindings);
    *manager.press_at_unregister.lock().unwrap() = Some(CTRL);
    paste_through_dotool(&manager, &mut shortcuts);
    assert_eq!(next(&reached, PATIENCE), Some(("ctrl".into(), Edge::Down)));
    std::thread::sleep(HANG);
    manager.free();
    shortcuts.settled();
    assert_eq!(next(&reached, QUIET), None, "the person still holds");
    manager.person(CTRL, false);
    assert_eq!(
        next(&reached, PATIENCE),
        Some(("ctrl".into(), Edge::Up)),
        "the person's release ends it"
    );
    assert_eq!(next(&reached, QUIET), None, "once");
}

/// handy-keys' thread hangs through the taking off and both tries of
/// putting the shortcut back, each of which sends a release after it once
/// given up on: once the thread is free again, the shortcut is registered,
/// and the person's next press reaches the coordinator.
#[test]
fn a_shortcut_put_back_while_handy_keys_hangs_is_registered_once_it_is_free() {
    let bindings = [("hold", "ctrl")];
    let (manager, reached) = Manager::start(&bindings);
    *manager.register_limit.lock().unwrap() = GIVE_UP;
    let mut shortcuts = manager.shortcuts(&bindings);
    let free = manager.busy();
    paste_with(&manager.own, &mut shortcuts);
    // Both registrations were given up on.
    shortcuts.settled();
    drop(free);
    std::thread::sleep(QUIET);
    shortcuts.settled();
    manager.person(CTRL, true);
    assert_eq!(
        next(&reached, PATIENCE),
        Some(("ctrl".into(), Edge::Down)),
        "the shortcut is back"
    );
}

/// The person holds the hold shortcut through a late taking off, which
/// holds its release back; handy-keys' thread then carries out a
/// registration given up on, matches the person's Ctrl again at a key
/// repeat, and takes the shortcut off once more with the release sent
/// after that registration: the person's release still reaches the
/// coordinator, once.
#[test]
fn a_hold_matched_again_before_the_release_sent_after_a_late_registration_ends_at_the_persons_release(
) {
    let bindings = [("hold", "ctrl")];
    let (manager, reached) = Manager::start(&bindings);
    *manager.register_limit.lock().unwrap() = GIVE_UP;
    let mut shortcuts = manager.shortcuts(&bindings);
    *manager.press_at_unregister.lock().unwrap() = Some(CTRL);
    paste_with(&manager.own, &mut shortcuts);
    assert_eq!(next(&reached, PATIENCE), Some(("ctrl".into(), Edge::Down)));
    // Both registrations were given up on.
    shortcuts.settled();
    *manager.repeat_after_register.lock().unwrap() = Some(CTRL);
    manager.free();
    std::thread::sleep(QUIET);
    shortcuts.settled();
    assert_eq!(next(&reached, QUIET), None, "the person still holds");
    manager.person(CTRL, false);
    assert_eq!(
        next(&reached, PATIENCE),
        Some(("ctrl".into(), Edge::Up)),
        "the person's release ends it"
    );
    assert_eq!(next(&reached, QUIET), None, "once");
}
