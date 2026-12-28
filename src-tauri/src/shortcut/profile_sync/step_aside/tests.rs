//! The person's hold shortcut on modifiers alone while the shortcuts step
//! aside for DanyWhere's modifiers (dotool or ydotool under handy-keys on
//! Linux), with the shortcuts' thread, the table of what is registered and
//! the ledger as the app has them, and a stand-in of handy-keys that, as
//! the pinned one, never reports the release of a press made before its
//! shortcut was taken off and registered again. However the taking off
//! went (in time, late, or broken off after one shortcut), the person's
//! release reaches the coordinator.

use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use danywhere_core::append_text::AppendKey;
use danywhere_core::key_combo::{Hotkey, Modifiers};
use danywhere_core::own_keys::{
    with_modifiers_aside, Edge, Heard, HeldKeys, Keyboards, OwnKeys, Release, StepAside,
};
use danywhere_core::settings::{KeyboardImplementation, ShortcutBinding};

use super::super::{lock, Following, Target};
use super::{put_back_on, take_off_modifiers_on};
use crate::shortcut::backend::ShortcutBackend;
use crate::shortcut::work::ShortcutWork;

mod late_manager;

/// How long the tests' shortcuts' thread is waited for: short, so a test
/// that plays a thread answering late is quick.
const LIMIT: Duration = Duration::from_millis(200);

/// How long a test waits for a release that is to come.
const PATIENCE: Duration = Duration::from_secs(3);

/// How long a test waits for a release that is not to come (again).
const QUIET: Duration = Duration::from_millis(300);

const CTRL: Modifiers = Modifiers::CTRL_LEFT;

fn binding(id: &str, keys: &str) -> ShortcutBinding {
    ShortcutBinding {
        id: id.to_string(),
        name: String::new(),
        description: String::new(),
        default_binding: keys.to_string(),
        current_binding: keys.to_string(),
    }
}

/// The person's keyboard as the kernel holds its keys.
#[derive(Clone, Default)]
struct Keyboard(Arc<Mutex<HeldKeys>>);

impl Keyboards for Keyboard {
    fn held(&self) -> Option<HeldKeys> {
        Some(self.0.lock().unwrap().clone())
    }
}

/// handy-keys as the pinned fork keeps its shortcuts: each registration
/// under a new id, the ids pressed kept through an unregistration, so the
/// release of a shortcut pressed before it was registered again reports
/// nothing. What it reports goes to the app's handler as the app's does
/// (`shortcut::handler::handle_shortcut_event`, through the ledger).
struct Handy {
    modifiers: Modifiers,
    registered: Vec<(u32, String, String)>,
    pressed: Vec<u32>,
    next_id: u32,
}

impl Default for Handy {
    fn default() -> Self {
        Self {
            modifiers: Modifiers::empty(),
            registered: Vec::new(),
            pressed: Vec::new(),
            next_id: 0,
        }
    }
}

impl Handy {
    /// Registers `keys` as `id`, under a new id of its own.
    fn register(&mut self, id: &str, keys: &str) {
        let own_id = self.next_id;
        self.next_id += 1;
        self.registered
            .push((own_id, id.to_string(), keys.to_string()));
    }

    /// Takes the shortcut `id` off; its ids pressed stay pressed.
    fn unregister(&mut self, id: &str) {
        self.registered
            .retain(|(_, registered, _)| registered != id);
    }

    /// The person pressed or let go of `modifier`: what it reports, each
    /// shortcut's combination with its edge.
    fn edge(&mut self, modifier: Modifiers, down: bool) -> Vec<(String, Edge)> {
        if down {
            self.modifiers |= modifier;
        } else {
            self.modifiers &= !modifier;
        }
        let now = self.modifiers;
        let mut reported = Vec::new();
        for (id, _, keys) in self.registered.clone() {
            let hotkey: Hotkey = keys.parse().unwrap();
            let matches = hotkey.key.is_none() && hotkey.modifiers.matches(now);
            let is_pressed = self.pressed.contains(&id);
            if down && matches && !is_pressed {
                self.pressed.push(id);
                reported.push((keys, Edge::Down));
            } else if !down && is_pressed && !matches {
                self.pressed.retain(|pressed| *pressed != id);
                reported.push((keys, Edge::Up));
            }
        }
        reported
    }
}

/// The stand-in, the person's keyboard and the ledger, and what reached the
/// coordinator.
#[derive(Clone)]
struct Desk {
    handy: Arc<Mutex<Handy>>,
    keyboard: Keyboard,
    own: OwnKeys,
    reach: Sender<(String, Edge)>,
    /// Ids whose unregistration the backend refuses.
    refused: Arc<Vec<String>>,
    /// The person presses this modifier right before the backend takes the
    /// shortcut with this id off: after the keyboard was read for it.
    press_at_unregister: Arc<Mutex<Option<(String, Modifiers)>>>,
}

impl Desk {
    fn new(bindings: &[(&str, &str)], refused: &[&str]) -> (Self, Receiver<(String, Edge)>) {
        let keyboard = Keyboard::default();
        let own = OwnKeys::new();
        own.read_keyboards_with(Arc::new(keyboard.clone()));
        let (reach, reached) = mpsc::channel();
        let desk = Self {
            handy: Arc::default(),
            keyboard,
            own,
            reach,
            refused: Arc::new(refused.iter().map(|id| id.to_string()).collect()),
            press_at_unregister: Arc::default(),
        };
        for (id, keys) in bindings {
            desk.register(&binding(id, keys)).unwrap();
        }
        (desk, reached)
    }

    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.handy
            .lock()
            .unwrap()
            .register(&binding.id, &binding.current_binding);
        Ok(())
    }

    /// The person presses or lets go of `modifier`: the kernel's state,
    /// then what handy-keys reports of it.
    fn person(&self, modifier: Modifiers, down: bool) {
        {
            let mut held = self.keyboard.0.lock().unwrap();
            if down {
                held.modifiers |= modifier;
            } else {
                held.modifiers &= !modifier;
            }
        }
        let reported = self.handy.lock().unwrap().edge(modifier, down);
        for (keys, edge) in reported {
            self.handle(&keys, edge);
        }
    }

    /// The app's shortcut handler: the ledger decides, the person's edges
    /// reach the coordinator, a release held back reaches it once due.
    fn handle(&self, keys: &str, edge: Edge) {
        let release: Release = {
            let (reach, keys) = (self.reach.clone(), keys.to_string());
            Box::new(move || {
                let _ = reach.send((keys, Edge::Up));
            })
        };
        if self.own.heard_then(keys, edge, Instant::now(), release) == Heard::Persons {
            let _ = self.reach.send((keys.to_string(), edge));
        }
    }
}

impl ShortcutBackend for Desk {
    fn implementation(&self) -> KeyboardImplementation {
        KeyboardImplementation::HandyKeys
    }

    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        Desk::register(self, binding)
    }

    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        let press = {
            let mut press = self.press_at_unregister.lock().unwrap();
            match press.as_ref() {
                Some((id, _)) if *id == binding.id => press.take(),
                _ => None,
            }
        };
        if let Some((_, modifier)) = press {
            self.person(modifier, true);
        }
        if self.refused.contains(&binding.id) {
            return Err(format!("{} refused", binding.id));
        }
        self.handy.lock().unwrap().unregister(&binding.id);
        Ok(())
    }
}

/// The app's shortcuts as the paste meets them, on a shortcuts' thread of
/// the test's own with a table of its own, through the backend `desk`.
struct Shortcuts<B = Desk> {
    work: Arc<ShortcutWork>,
    following: &'static Mutex<Following>,
    desk: B,
    wanted: Vec<(String, String)>,
}

impl<B: ShortcutBackend + Clone + 'static> Shortcuts<B> {
    fn new(desk: &B, bindings: &[(&str, &str)]) -> Self {
        let mut following = Following::new();
        for (id, keys) in bindings {
            following.note_registered(&binding(id, keys));
        }
        Self {
            work: Arc::new(ShortcutWork::start("test-shortcuts").unwrap()),
            following: Box::leak(Box::new(Mutex::new(following))),
            desk: desk.clone(),
            wanted: bindings
                .iter()
                .map(|(id, keys)| (id.to_string(), keys.to_string()))
                .collect(),
        }
    }

    /// Keeps the shortcuts' thread busy until the returned sender is
    /// dropped or sent to.
    fn busy(&self) -> Sender<()> {
        let (free, freed) = mpsc::channel::<()>();
        self.work.send("busy", move || {
            let _ = freed.recv();
        });
        free
    }

    fn wanted_bindings(&self) -> BTreeMap<String, ShortcutBinding> {
        self.wanted
            .iter()
            .map(|(id, keys)| (id.clone(), binding(id, keys)))
            .collect()
    }

    /// What has the shortcuts' thread register what is wanted, without
    /// waiting for it, as the app's `profile_sync::sync_now`.
    fn sync_later(&self) -> Arc<dyn Fn() + Send + Sync> {
        let (work, following, desk, wanted) = (
            self.work.clone(),
            self.following,
            self.desk.clone(),
            self.wanted_bindings(),
        );
        Arc::new(move || {
            let (desk, wanted) = (desk.clone(), wanted.clone());
            work.send("follow", move || {
                lock(following).sync(&desk, || Target {
                    how: Default::default(),
                    wanted,
                    frozen: Vec::new(),
                    held: Vec::new(),
                    label: "the active profile".to_string(),
                });
            });
        })
    }

    /// Waits until the shortcuts' thread did what was asked of it so far.
    fn settled(&self) {
        let (done, finished) = mpsc::channel();
        self.work.send("settled", move || {
            let _ = done.send(());
        });
        finished.recv_timeout(PATIENCE).unwrap();
    }
}

impl<B: ShortcutBackend + Clone + 'static> StepAside for Shortcuts<B> {
    fn take_off(&mut self, _key: AppendKey) -> Result<bool, String> {
        Ok(false)
    }

    fn take_off_modifiers(
        &mut self,
        own: Option<&OwnKeys>,
        modifiers: Modifiers,
    ) -> Result<bool, String> {
        let desk = self.desk.clone();
        take_off_modifiers_on(
            &self.work,
            self.following,
            LIMIT,
            move || Box::new(desk),
            own.cloned(),
            modifiers,
        )
    }

    fn put_back(&mut self) {
        let desk = self.desk.clone();
        let wanted = self.wanted_bindings();
        put_back_on(&self.work, self.following, LIMIT, move |following| {
            let mut table = lock(following);
            table.put_back();
            table.sync(&desk, || Target {
                how: Default::default(),
                wanted,
                frozen: Vec::new(),
                held: Vec::new(),
                label: "the active profile".to_string(),
            });
        });
    }
}

/// The paste's Ctrl+V through dotool, as the platform sends it
/// (`clipboard::send_paste_chord`): the shortcuts on Ctrl alone step aside,
/// and the Ctrl counts as ours while it goes out.
fn paste(desk: &Desk, shortcuts: &mut Shortcuts) {
    paste_with(&desk.own, shortcuts);
}

/// [`paste`] with the ledger `own` and the shortcuts through any backend.
fn paste_with(own: &OwnKeys, shortcuts: &mut impl StepAside) {
    with_modifiers_aside(Some(own), shortcuts, CTRL, std::thread::sleep, || {
        let outgoing = own.modifiers_going(CTRL);
        outgoing.went_out(Instant::now());
    });
}

fn next(reached: &Receiver<(String, Edge)>, within: Duration) -> Option<(String, Edge)> {
    reached.recv_timeout(within).ok()
}

/// The stand-in as the pinned handy-keys: a shortcut taken off and
/// registered again never reports the release of the press before.
#[test]
fn the_stand_in_forgets_the_release_of_a_shortcut_registered_again() {
    let (desk, reached) = Desk::new(&[("hold", "ctrl")], &[]);
    desk.person(CTRL, true);
    assert_eq!(next(&reached, PATIENCE), Some(("ctrl".into(), Edge::Down)));
    ShortcutBackend::unregister(&desk, &binding("hold", "ctrl")).unwrap();
    Desk::register(&desk, &binding("hold", "ctrl")).unwrap();
    desk.person(CTRL, false);
    assert_eq!(next(&reached, QUIET), None, "the release is lost");
}

/// The shortcuts' thread answers the taking off only after the paste gave
/// up waiting for it, and the person presses the hold shortcut on Ctrl
/// alone in that time, before the taking off runs: the release reaches the
/// coordinator once the person lets go.
#[test]
fn a_hold_pressed_before_a_late_step_aside_ends_at_the_persons_release() {
    let bindings = [("hold", "ctrl")];
    let (desk, reached) = Desk::new(&bindings, &[]);
    let mut shortcuts = Shortcuts::new(&desk, &bindings);
    let free = shortcuts.busy();
    paste(&desk, &mut shortcuts);
    // The paste gave up on both answers and went; the work runs later.
    desk.person(CTRL, true);
    assert_eq!(next(&reached, PATIENCE), Some(("ctrl".into(), Edge::Down)));
    drop(free);
    shortcuts.settled();
    desk.person(CTRL, false);
    assert_eq!(
        next(&reached, PATIENCE),
        Some(("ctrl".into(), Edge::Up)),
        "the release reaches the coordinator"
    );
    assert_eq!(next(&reached, QUIET), None, "once");
}

/// The same with the press in the moment of the late taking off itself,
/// after the keyboard was read for it and before the shortcut went: the
/// release reaches the coordinator once the person lets go.
#[test]
fn a_hold_pressed_during_a_late_step_aside_ends_at_the_persons_release() {
    let bindings = [("hold", "ctrl")];
    let (desk, reached) = Desk::new(&bindings, &[]);
    let mut shortcuts = Shortcuts::new(&desk, &bindings);
    *desk.press_at_unregister.lock().unwrap() = Some(("hold".into(), CTRL));
    let free = shortcuts.busy();
    paste(&desk, &mut shortcuts);
    drop(free);
    shortcuts.settled();
    assert_eq!(next(&reached, PATIENCE), Some(("ctrl".into(), Edge::Down)));
    desk.person(CTRL, false);
    assert_eq!(
        next(&reached, PATIENCE),
        Some(("ctrl".into(), Edge::Up)),
        "the release reaches the coordinator"
    );
    assert_eq!(next(&reached, QUIET), None, "once");
}

/// The taking off breaks off after one shortcut (the backend refuses the
/// next), and the person pressed the first in the moment it went: the
/// release reaches the coordinator once the person lets go.
#[test]
fn a_hold_pressed_during_a_step_aside_that_breaks_off_ends_at_the_persons_release() {
    let bindings = [("a_hold", "ctrl"), ("b_other", "ctrl_left")];
    let (desk, reached) = Desk::new(&bindings, &["b_other"]);
    let mut shortcuts = Shortcuts::new(&desk, &bindings);
    *desk.press_at_unregister.lock().unwrap() = Some(("a_hold".into(), CTRL));
    paste(&desk, &mut shortcuts);
    shortcuts.settled();
    let mut downs = vec![
        next(&reached, PATIENCE).unwrap(),
        next(&reached, PATIENCE).unwrap(),
    ];
    downs.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        downs,
        [
            ("ctrl".to_string(), Edge::Down),
            ("ctrl_left".to_string(), Edge::Down)
        ]
    );
    desk.person(CTRL, false);
    let mut ups = vec![
        next(&reached, PATIENCE).unwrap(),
        next(&reached, PATIENCE).unwrap(),
    ];
    ups.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        ups,
        [
            ("ctrl".to_string(), Edge::Up),
            ("ctrl_left".to_string(), Edge::Up)
        ],
        "every press the person made ends"
    );
    assert_eq!(next(&reached, QUIET), None, "once each");
}

/// In time and whole, as before: a hold pressed in the moment of the
/// taking off ends at the person's release, and our Ctrl sets nothing off.
#[test]
fn a_hold_pressed_during_a_step_aside_in_time_ends_at_the_persons_release() {
    let bindings = [("hold", "ctrl")];
    let (desk, reached) = Desk::new(&bindings, &[]);
    let mut shortcuts = Shortcuts::new(&desk, &bindings);
    *desk.press_at_unregister.lock().unwrap() = Some(("hold".into(), CTRL));
    paste(&desk, &mut shortcuts);
    assert_eq!(next(&reached, PATIENCE), Some(("ctrl".into(), Edge::Down)));
    desk.person(CTRL, false);
    assert_eq!(next(&reached, PATIENCE), Some(("ctrl".into(), Edge::Up)));
    assert_eq!(next(&reached, QUIET), None, "once");
}
