//! The person's hold shortcut while DanyWhere's own modifiers are out, on
//! Linux under handy-keys with a key that goes through a uinput device
//! (dotool, ydotool), against a stand-in of handy-keys that behaves as the
//! pinned one does (`src/manager.rs`, `process_event`): one state of the
//! modifiers for every keyboard, ours included, a shortcut reported
//! "Released" once its modifiers no longer match and then gone from the
//! list of pressed ones, so that the person's own release later reports
//! nothing. The person's keyboard is read apart from that state
//! ([`Keyboards`]).

use super::*;
use std::cell::RefCell;
use std::sync::mpsc;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// handy-keys as the pinned fork processes key events: each shortcut
/// registered under an id of its own, a new one at each registration, and
/// the ids of the shortcuts pressed, which an unregistration leaves as
/// they are (`unregister` takes a shortcut off `hotkeys` only), so the
/// release of a shortcut pressed before it was taken off and registered
/// again reports nothing.
struct HandyKeys {
    /// The modifiers of every keyboard together, ours too.
    modifiers: Modifiers,
    registered: Vec<(u32, &'static str, Hotkey)>,
    pressed: Vec<u32>,
    next_id: u32,
}

impl HandyKeys {
    fn with(combinations: &[&'static str]) -> Self {
        let mut handy = Self {
            modifiers: Modifiers::empty(),
            registered: Vec::new(),
            pressed: Vec::new(),
            next_id: 0,
        };
        for name in combinations {
            handy.register(name);
        }
        handy
    }

    fn register(&mut self, name: &'static str) {
        self.registered
            .push((self.next_id, name, name.parse().unwrap()));
        self.next_id += 1;
    }

    fn unregister(&mut self, name: &str) {
        self.registered
            .retain(|(_, registered, _)| *registered != name);
    }

    /// A modifier key of any keyboard goes down or up: what handy-keys
    /// reports.
    fn modifier(&mut self, modifier: Modifiers, down: bool) -> Vec<(&'static str, Edge)> {
        if down {
            self.modifiers |= modifier;
        } else {
            self.modifiers &= !modifier;
        }
        self.event(None, down)
    }

    /// A key that is no modifier goes down or up.
    fn key(&mut self, key: Key, down: bool) -> Vec<(&'static str, Edge)> {
        self.event(Some(key), down)
    }

    fn event(&mut self, key: Option<Key>, down: bool) -> Vec<(&'static str, Edge)> {
        let mut reported = Vec::new();
        for (id, name, hotkey) in &self.registered {
            let is_pressed = self.pressed.contains(id);
            if down {
                if hotkey.modifiers.matches(self.modifiers) && hotkey.key == key && !is_pressed {
                    self.pressed.push(*id);
                    reported.push((*name, Edge::Down));
                }
            } else if is_pressed
                && ((key.is_some() && hotkey.key == key)
                    || (key.is_none() && !hotkey.modifiers.matches(self.modifiers)))
            {
                self.pressed.retain(|pressed| pressed != id);
                reported.push((*name, Edge::Up));
            }
        }
        reported
    }
}

/// The app's shortcuts stepping aside on handy-keys: those taken off are
/// unregistered, and registered again at `put_back`.
struct HandyAside<'a> {
    handy: &'a RefCell<HandyKeys>,
    off: Vec<&'static str>,
    /// What happens on the shortcuts' thread before anything is taken off,
    /// after the person's keyboard was read for it.
    before: Option<Box<dyn FnOnce() + 'a>>,
    /// The shortcuts' thread answers only after the caller stopped waiting:
    /// the taking off runs right before the putting back.
    answers_late: bool,
    /// The backend refuses to take this one off, and the taking off breaks
    /// off there.
    refuses: Option<&'static str>,
    /// A taking off the shortcuts' thread is still to run.
    pending: Option<(Option<OwnKeys>, Modifiers)>,
}

impl<'a> HandyAside<'a> {
    fn new(handy: &'a RefCell<HandyKeys>, before: Option<Box<dyn FnOnce() + 'a>>) -> Self {
        Self {
            handy,
            off: Vec::new(),
            before,
            answers_late: false,
            refuses: None,
            pending: None,
        }
    }

    /// The taking off on the shortcuts' thread, as the app's
    /// (`profile_sync::Following::take_off`): one after the other, in the
    /// order registered, until the backend refuses one.
    fn take_off_now(
        &mut self,
        own: Option<&OwnKeys>,
        modifiers: Modifiers,
    ) -> Result<bool, String> {
        modifiers_step_aside(own, modifiers, |aside| {
            let names: Vec<&'static str> = self
                .handy
                .borrow()
                .registered
                .iter()
                .map(|(_, name, _)| *name)
                .filter(|name| aside.takes_off(name))
                .collect();
            let mut taken = TakenOff::default();
            for name in names {
                if let Some(before) = self.before.take() {
                    before();
                }
                if self.refuses == Some(name) {
                    taken.refused = Some(format!("{name}: refused"));
                    break;
                }
                self.handy.borrow_mut().unregister(name);
                self.off.push(name);
                taken.combinations.push(name.to_string());
            }
            taken
        })
    }
}

impl StepAside for HandyAside<'_> {
    fn take_off(&mut self, _key: AppendKey) -> Result<bool, String> {
        Ok(false)
    }

    fn take_off_modifiers(
        &mut self,
        own: Option<&OwnKeys>,
        modifiers: Modifiers,
    ) -> Result<bool, String> {
        if self.answers_late {
            self.pending = Some((own.cloned(), modifiers));
            return Err("the shortcuts' thread didn't answer in time".to_string());
        }
        self.take_off_now(own, modifiers)
    }

    fn put_back(&mut self) {
        if let Some((own, modifiers)) = self.pending.take() {
            let _ = self.take_off_now(own.as_ref(), modifiers);
        }
        let mut handy = self.handy.borrow_mut();
        for name in self.off.drain(..) {
            handy.register(name);
        }
    }
}

/// The person's keyboard as the kernel holds its keys; `None`: it can't be
/// read.
#[derive(Clone, Default)]
struct PersonsKeyboard(Arc<Mutex<Option<HeldKeys>>>);

impl Keyboards for PersonsKeyboard {
    fn held(&self) -> Option<HeldKeys> {
        self.0.lock().unwrap().clone()
    }
}

impl PersonsKeyboard {
    fn readable() -> Self {
        Self(Arc::new(Mutex::new(Some(HeldKeys::default()))))
    }
    fn unreadable() -> Self {
        Self::default()
    }
    fn set(&self, modifier: Modifiers, down: bool) {
        if let Some(held) = self.0.lock().unwrap().as_mut() {
            if down {
                held.modifiers |= modifier;
            } else {
                held.modifiers &= !modifier;
            }
        }
    }
    fn set_key(&self, key: Key, down: bool) {
        if let Some(held) = self.0.lock().unwrap().as_mut() {
            held.keys.retain(|held| *held != key);
            if down {
                held.keys.push(key);
            }
        }
    }
}

/// handy-keys, the person's keyboard and the ledger, with what reaches the
/// coordinator in its order: a shortcut's edges the person made.
struct Desk {
    handy: RefCell<HandyKeys>,
    keyboard: PersonsKeyboard,
    own: OwnKeys,
    reached: mpsc::Receiver<(&'static str, Edge)>,
    reach: mpsc::Sender<(&'static str, Edge)>,
}

impl Desk {
    fn new(combinations: &[&'static str], keyboard: PersonsKeyboard) -> Self {
        let own = OwnKeys::by_hand();
        own.read_keyboards_with(Arc::new(keyboard.clone()));
        let (reach, reached) = mpsc::channel();
        Self {
            handy: RefCell::new(HandyKeys::with(combinations)),
            keyboard,
            own,
            reached,
            reach,
        }
    }

    /// Hands what handy-keys reported to the ledger, as the app's shortcut
    /// handler does: the person's goes on at once, a release held back
    /// goes on once the ledger lets it.
    fn report(&self, reported: Vec<(&'static str, Edge)>, at: Instant) {
        for (name, edge) in reported {
            let later = self.reach.clone();
            let release: Release = Box::new(move || {
                later.send((name, Edge::Up)).unwrap();
            });
            if self.own.heard_then(name, edge, at, release) == Heard::Persons {
                self.reach.send((name, edge)).unwrap();
            }
        }
    }

    /// The person presses or lets go of `modifier` at `at`.
    fn person(&mut self, modifier: Modifiers, down: bool, at: Instant) {
        self.keyboard.set(modifier, down);
        let reported = self.handy.borrow_mut().modifier(modifier, down);
        self.report(reported, at);
    }

    /// The person presses or lets go of the key `key` at `at`.
    fn person_key(&mut self, key: Key, down: bool, at: Instant) {
        self.keyboard.set_key(key, down);
        let reported = self.handy.borrow_mut().key(key, down);
        self.report(reported, at);
    }

    /// Our uinput device presses or lets go of `modifier` at `at`.
    fn ours(&mut self, modifier: Modifiers, down: bool, at: Instant) {
        let reported = self.handy.borrow_mut().modifier(modifier, down);
        self.report(reported, at);
    }

    /// Our Ctrl+Enter's events from `at` on, its Ctrl going up at
    /// `at + ctrl_up`.
    fn our_ctrl_enter(&mut self, at: Instant, ctrl_up: Duration) -> Outgoing {
        let outgoing = self.own.sending_heard(AppendKey::CtrlEnter);
        self.ours(Modifiers::CTRL_LEFT, true, at);
        let reported = self.handy.borrow_mut().key(Key::Return, true);
        self.report(reported, at);
        let reported = self.handy.borrow_mut().key(Key::Return, false);
        self.report(reported, at);
        self.ours(Modifiers::CTRL_LEFT, false, at + ctrl_up);
        outgoing
    }

    /// The ledger looks after what it held back at `at`.
    fn look(&self, at: Instant) {
        for release in self.own.releases_due(at) {
            release();
        }
    }

    fn reached(&self) -> Vec<(&'static str, Edge)> {
        self.reached.try_iter().collect()
    }
}

const DOWN: Edge = Edge::Down;
const UP: Edge = Edge::Up;
const CTRL: Modifiers = Modifiers::CTRL_LEFT;

/// The stand-in reports as the pinned handy-keys does: our Ctrl's release
/// ends the person's hold on Ctrl in the one state, and their own release
/// later reports nothing.
#[test]
fn the_stand_in_keeps_one_state_and_forgets_a_released_shortcut() {
    let mut handy = HandyKeys::with(&["ctrl"]);
    assert_eq!(handy.modifier(CTRL, true), [("ctrl", DOWN)], "the person");
    assert_eq!(handy.modifier(CTRL, true), [], "our Ctrl adds nothing");
    assert_eq!(
        handy.modifier(CTRL, false),
        [("ctrl", UP)],
        "our Ctrl's release"
    );
    assert_eq!(handy.modifier(CTRL, false), [], "the person's: nothing");
}

/// The bug: the person holds the hold shortcut on Ctrl for the next
/// dictation while our Ctrl+Enter goes out, and lets go after it within
/// [`RETURN_WITHIN`]: the hold ends then.
#[test]
fn a_hold_let_go_of_within_the_moment_after_our_key_ends() {
    let t0 = Instant::now();
    let mut desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    desk.person(CTRL, true, t0);
    let outgoing = desk.our_ctrl_enter(t0 + ms(10), ms(20));
    outgoing.went_out(t0 + ms(40));
    desk.look(t0 + ms(45));
    assert_eq!(desk.reached(), [("ctrl", DOWN)], "the person still holds");
    desk.person(CTRL, false, t0 + ms(60));
    desk.look(t0 + ms(80));
    assert_eq!(desk.reached(), [("ctrl", UP)], "the hold ends");
    desk.look(t0 + ms(500));
    assert_eq!(desk.reached(), [], "once");
}

#[test]
fn a_hold_let_go_of_long_after_our_key_ends() {
    let t0 = Instant::now();
    let mut desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    desk.person(CTRL, true, t0);
    desk.our_ctrl_enter(t0 + ms(10), ms(20))
        .went_out(t0 + ms(40));
    for at in [50, 200, 1000, 3000] {
        desk.look(t0 + ms(at));
    }
    assert_eq!(desk.reached(), [("ctrl", DOWN)], "held all the while");
    desk.person(CTRL, false, t0 + ms(3100));
    desk.look(t0 + ms(3120));
    assert_eq!(desk.reached(), [("ctrl", UP)]);
}

/// The person lets go while our Ctrl is still down: handy-keys reports
/// nothing then (our Ctrl holds the state), and our Ctrl's release looks
/// like the end of the hold.
#[test]
fn a_hold_let_go_of_during_our_key_ends() {
    let t0 = Instant::now();
    let mut desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    desk.person(CTRL, true, t0);
    let outgoing = desk.own.sending_heard(AppendKey::CtrlEnter);
    desk.ours(CTRL, true, t0 + ms(10));
    desk.person(CTRL, false, t0 + ms(15));
    desk.ours(CTRL, false, t0 + ms(20));
    outgoing.went_out(t0 + ms(30));
    desk.look(t0 + ms(35));
    assert_eq!(desk.reached(), [("ctrl", DOWN), ("ctrl", UP)]);
}

/// Let go of before our key: as without it.
#[test]
fn a_hold_let_go_of_before_our_key_ends_at_once() {
    let t0 = Instant::now();
    let mut desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    desk.person(CTRL, true, t0);
    desk.person(CTRL, false, t0 + ms(5));
    desk.our_ctrl_enter(t0 + ms(10), ms(20))
        .went_out(t0 + ms(40));
    desk.look(t0 + ms(200));
    assert_eq!(desk.reached(), [("ctrl", DOWN), ("ctrl", UP)]);
}

/// A tool that hangs for seconds with our Ctrl on its way: the person's
/// release in that time ends the hold when it comes, read from their
/// keyboard, not seconds later.
#[test]
fn a_hold_let_go_of_while_a_tool_hangs_ends_when_let_go_of() {
    let t0 = Instant::now();
    let mut desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    desk.person(CTRL, true, t0);
    let outgoing = desk.own.sending_heard(AppendKey::CtrlEnter);
    desk.ours(CTRL, true, t0 + ms(10));
    desk.ours(CTRL, false, t0 + ms(20));
    desk.look(t0 + ms(500));
    assert_eq!(desk.reached(), [("ctrl", DOWN)]);
    desk.person(CTRL, false, t0 + ms(1000));
    desk.look(t0 + ms(1020));
    assert_eq!(desk.reached(), [("ctrl", UP)], "while the tool still hangs");
    outgoing.went_out(t0 + ms(4000));
    desk.look(t0 + ms(4200));
    assert_eq!(desk.reached(), []);
}

/// Where the keyboard can't be read, the hold ends once our key is out
/// and its moment over: a recording the person may believe over doesn't
/// go on. This is the error that is taken where one can't be avoided:
/// a person who still holds loses the hold early.
#[test]
fn where_the_keyboard_cant_be_read_the_hold_ends_after_our_key() {
    let t0 = Instant::now();
    let mut desk = Desk::new(&["ctrl"], PersonsKeyboard::unreadable());
    desk.person(CTRL, true, t0);
    let outgoing = desk.own.sending_heard(AppendKey::CtrlEnter);
    desk.ours(CTRL, true, t0 + ms(10));
    desk.ours(CTRL, false, t0 + ms(20));
    desk.look(t0 + ms(2000));
    assert_eq!(desk.reached(), [("ctrl", DOWN)], "not while it hangs");
    outgoing.went_out(t0 + ms(3000));
    desk.look(t0 + ms(3000) + RETURN_WITHIN / 2);
    assert_eq!(desk.reached(), []);
    desk.look(t0 + ms(3010) + RETURN_WITHIN);
    assert_eq!(desk.reached(), [("ctrl", UP)]);
}

/// What the rule is for: our Ctrl starts no recording, and its release is
/// ours too, now and later.
#[test]
fn our_ctrl_alone_starts_and_ends_nothing() {
    let t0 = Instant::now();
    let mut desk = Desk::new(&["ctrl", "ctrl+space"], PersonsKeyboard::readable());
    desk.our_ctrl_enter(t0, ms(20)).went_out(t0 + ms(40));
    for at in [45, 200, 2000] {
        desk.look(t0 + ms(at));
    }
    assert_eq!(desk.reached(), []);
}

/// A hold on Shift the person keeps: our Ctrl's press ends its match in
/// handy-keys' one state and its release starts it again. Neither reaches
/// the coordinator; the person's release does, once.
#[test]
fn a_hold_on_another_modifier_is_neither_ended_nor_started_again() {
    let t0 = Instant::now();
    let shift = Modifiers::SHIFT_LEFT;
    let mut desk = Desk::new(&["shift"], PersonsKeyboard::readable());
    desk.person(shift, true, t0);
    let outgoing = desk.own.sending_heard(AppendKey::CtrlEnter);
    desk.ours(CTRL, true, t0 + ms(10));
    desk.ours(CTRL, false, t0 + ms(20));
    outgoing.went_out(t0 + ms(30));
    desk.look(t0 + ms(40));
    desk.look(t0 + ms(300));
    assert_eq!(desk.reached(), [("shift", DOWN)]);
    desk.person(shift, false, t0 + ms(400));
    desk.look(t0 + ms(420));
    assert_eq!(desk.reached(), [("shift", UP)]);
}

/// The paste's Ctrl+V through dotool: the same as a key's Ctrl.
#[test]
fn a_hold_through_the_paste_keys_ends_when_let_go_of() {
    let t0 = Instant::now();
    let mut desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    desk.person(CTRL, true, t0);
    let outgoing = desk.own.modifiers_going(CTRL);
    desk.ours(CTRL, true, t0 + ms(10));
    desk.ours(CTRL, false, t0 + ms(20));
    outgoing.went_out(t0 + ms(25));
    desk.person(CTRL, false, t0 + ms(50));
    desk.look(t0 + ms(60));
    assert_eq!(desk.reached(), [("ctrl", DOWN), ("ctrl", UP)]);
}

/// Where the modifiers of a key aren't heard as the person's (Tauri's
/// shortcuts, which need a main key; handy-keys with the mark or without
/// a uinput way), a release while it is out is the person's, at once.
#[test]
fn where_our_modifiers_arent_heard_no_release_is_held_back() {
    let t0 = Instant::now();
    let own = OwnKeys::by_hand();
    let outgoing = own.sending(AppendKey::CtrlEnter);
    assert_eq!(own.heard("ctrl+space", UP, t0 + ms(5)), Heard::Persons);
    assert_eq!(own.heard("shift+f13", UP, t0 + ms(6)), Heard::Persons);
    assert_eq!(own.heard("ctrl", DOWN, t0 + ms(7)), Heard::Persons);
    outgoing.went_out(t0 + ms(10));
    // The key itself still comes back once, as before.
    assert!(matches!(
        own.heard("ctrl+enter", DOWN, t0 + ms(12)),
        Heard::OwnTaken(AppendKey::CtrlEnter)
    ));
}

/// The ledger looks after a release it held back on a thread of its own:
/// nobody has to ask.
#[test]
fn a_release_held_back_is_handed_on_without_being_asked() {
    let keyboard = PersonsKeyboard::readable();
    let own = OwnKeys::new();
    own.read_keyboards_with(Arc::new(keyboard.clone()));
    let (reach, reached) = mpsc::channel();
    keyboard.set(CTRL, true);
    assert_eq!(own.heard("ctrl", DOWN, Instant::now()), Heard::Persons);
    let outgoing = own.sending_heard(AppendKey::CtrlEnter);
    let release: Release = Box::new(move || reach.send(Instant::now()).unwrap());
    assert_eq!(
        own.heard_then("ctrl", UP, Instant::now(), release),
        Heard::Own
    );
    outgoing.went_out(Instant::now());
    std::thread::sleep(RETURN_WITHIN * 2);
    assert!(reached.try_recv().is_err(), "held all the while");
    let let_go = Instant::now();
    keyboard.set(CTRL, false);
    let came = reached
        .recv_timeout(Duration::from_secs(5))
        .expect("the release");
    assert!(came.duration_since(let_go) < Duration::from_millis(500));
}

#[test]
fn a_combination_is_held_where_its_modifiers_match_and_its_key_is_down() {
    let held = HeldKeys {
        modifiers: Modifiers::CTRL_RIGHT,
        keys: vec![Key::Space],
    };
    assert!(held.hold(&"ctrl".parse().unwrap()));
    assert!(held.hold(&"ctrl+space".parse().unwrap()));
    assert!(!held.hold(&"ctrl_left+space".parse().unwrap()));
    assert!(!held.hold(&"ctrl+shift+space".parse().unwrap()));
    assert!(!held.hold(&"ctrl+f13".parse().unwrap()));
    assert!(held.hold(&"ctrl_right".parse().unwrap()));
}

#[test]
fn only_handy_keys_on_linux_with_a_uinput_way_hears_our_modifiers() {
    use crate::append_text::KeyPlatform::{Linux, Macos, Windows};
    use crate::settings::KeyboardImplementation::{HandyKeys as Handy, None as NoKeys, Tauri};
    use KeyWay::{Dotool, Enigo, Wtype, Xdotool, Ydotool};
    assert!(Reach::modifiers_heard(Handy, Linux, &[Dotool, Enigo]));
    assert!(Reach::modifiers_heard(
        Handy,
        Linux,
        &[Wtype, Ydotool, Enigo]
    ));
    assert!(!Reach::modifiers_heard(
        Handy,
        Linux,
        &[Wtype, Xdotool, Enigo]
    ));
    for platform in [Linux, Macos, Windows] {
        for implementation in [Tauri, NoKeys] {
            assert!(!Reach::modifiers_heard(
                implementation,
                platform,
                &[Dotool, Ydotool, Enigo]
            ));
        }
    }
    assert!(!Reach::modifiers_heard(Handy, Macos, &[Dotool, Enigo]));
    assert!(!Reach::modifiers_heard(Handy, Windows, &[Ydotool, Enigo]));
}

/// The person's end shortcut while our paste's Ctrl is out (dotool's
/// Ctrl+V while the next recording runs): their keyboard holds the whole
/// combination, so the press is theirs and ends the recording.
#[test]
fn a_persons_press_while_our_ctrl_is_out_is_theirs() {
    let t0 = Instant::now();
    let alt = Modifiers::OPT_LEFT;
    let mut desk = Desk::new(&["ctrl+alt+space"], PersonsKeyboard::readable());
    let outgoing = desk.own.modifiers_going(CTRL);
    desk.ours(CTRL, true, t0);
    desk.person(CTRL, true, t0 + ms(5));
    desk.person(alt, true, t0 + ms(6));
    desk.person_key(Key::Space, true, t0 + ms(7));
    assert_eq!(desk.reached(), [("ctrl+alt+space", DOWN)], "the press");
    desk.person_key(Key::Space, false, t0 + ms(30));
    desk.ours(CTRL, false, t0 + ms(40));
    outgoing.went_out(t0 + ms(40));
    assert_eq!(desk.reached(), [("ctrl+alt+space", UP)], "its release");
}

/// The same combination made of our Ctrl and the person's Alt+Space is
/// not theirs: their keyboard doesn't hold the Ctrl.
#[test]
fn a_press_only_our_ctrl_completes_stays_ours() {
    let t0 = Instant::now();
    let alt = Modifiers::OPT_LEFT;
    let mut desk = Desk::new(&["ctrl+alt+space"], PersonsKeyboard::readable());
    let outgoing = desk.own.modifiers_going(CTRL);
    desk.ours(CTRL, true, t0);
    desk.person(alt, true, t0 + ms(6));
    desk.person_key(Key::Space, true, t0 + ms(7));
    desk.person_key(Key::Space, false, t0 + ms(30));
    desk.ours(CTRL, false, t0 + ms(40));
    outgoing.went_out(t0 + ms(40));
    desk.look(t0 + ms(300));
    assert_eq!(desk.reached(), []);
}

/// Where the keyboard can't be read, a press while our Ctrl is out is the
/// person's: in doubt the recording ends.
#[test]
fn where_the_keyboard_cant_be_read_a_press_is_the_persons() {
    let t0 = Instant::now();
    let own = OwnKeys::by_hand();
    own.read_keyboards_with(Arc::new(PersonsKeyboard::unreadable()));
    let _outgoing = own.modifiers_going(CTRL);
    assert_eq!(own.heard("ctrl+alt+space", DOWN, t0), Heard::Persons);
    // Without a reader at all, the same.
    let own = OwnKeys::by_hand();
    let _outgoing = own.modifiers_going(CTRL);
    assert_eq!(own.heard("ctrl+alt+space", DOWN, t0), Heard::Persons);
}

/// Only the combination's own keys have to be down for a hold to count as
/// held: an extra Shift, or a remapper's virtual keyboard read together
/// with the real one (keyd: the real Alt, the virtual Ctrl), keeps it.
#[test]
fn a_hold_is_held_with_an_extra_modifier_or_a_remappers_keys() {
    let held = HeldKeys {
        modifiers: Modifiers::CTRL_LEFT | Modifiers::SHIFT_LEFT,
        keys: vec![Key::Space],
    };
    assert!(held.hold(&"ctrl+space".parse().unwrap()));
    assert!(held.hold(&"ctrl".parse().unwrap()));
    let remapped = HeldKeys {
        modifiers: Modifiers::CTRL_LEFT | Modifiers::OPT_LEFT,
        keys: vec![Key::CapsLock],
    };
    assert!(remapped.hold(&"ctrl".parse().unwrap()));
    assert!(!remapped.hold(&"shift".parse().unwrap()));
    assert!(!remapped.hold(&"ctrl+space".parse().unwrap()));

    let t0 = Instant::now();
    let mut desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    desk.person(CTRL, true, t0);
    // A Shift on the keyboard handy-keys doesn't hear in its one state
    // (say, a key the remapper turned into it).
    desk.keyboard.set(Modifiers::SHIFT_LEFT, true);
    desk.our_ctrl_enter(t0 + ms(10), ms(20))
        .went_out(t0 + ms(40));
    desk.look(t0 + ms(200));
    assert_eq!(desk.reached(), [("ctrl", DOWN)], "still held");
    desk.person(CTRL, false, t0 + ms(300));
    desk.look(t0 + ms(320));
    assert_eq!(desk.reached(), [("ctrl", UP)]);
}

/// A release the person made while our modifiers are out goes on at once,
/// with its own time, where their keyboard no longer holds the
/// combination: a tap of 200 ms stays a tap.
#[test]
fn a_release_the_keyboard_no_longer_holds_goes_on_at_once() {
    let t0 = Instant::now();
    let keyboard = PersonsKeyboard::readable();
    let own = OwnKeys::by_hand();
    own.read_keyboards_with(Arc::new(keyboard.clone()));
    let _outgoing = own.modifiers_going(CTRL);
    keyboard.set(CTRL, true);
    keyboard.set_key(Key::Space, true);
    assert_eq!(own.heard("ctrl+space", DOWN, t0), Heard::Persons);
    keyboard.set_key(Key::Space, false);
    let (reach, reached) = mpsc::channel();
    let release: Release = Box::new(move || reach.send(()).unwrap());
    assert_eq!(
        own.heard_then("ctrl+space", UP, t0 + ms(200), release),
        Heard::Persons,
        "handed on by the caller at once, at its own time"
    );
    assert!(own.releases_due(t0 + ms(400)).is_empty());
    assert!(reached.try_recv().is_err(), "and not a second time");

    // Still held on the keyboard: held back, as before.
    keyboard.set_key(Key::Space, true);
    assert_eq!(own.heard("ctrl+space", DOWN, t0 + ms(500)), Heard::Persons);
    let release: Release = Box::new(|| {});
    assert_eq!(
        own.heard_then("ctrl+space", UP, t0 + ms(510), release),
        Heard::Own
    );
}

/// A keyboards' reader that counts what it is asked.
#[derive(Clone, Default)]
struct Counted {
    reads: Arc<Mutex<usize>>,
    let_go: Arc<Mutex<usize>>,
}

impl Keyboards for Counted {
    fn held(&self) -> Option<HeldKeys> {
        *self.reads.lock().unwrap() += 1;
        Some(HeldKeys::default())
    }
    fn let_go(&self) {
        *self.let_go.lock().unwrap() += 1;
    }
}

/// The keyboards stay open while a release waits, and are let go of once
/// nothing waits any more; nothing reads them while no modifier of ours
/// is out.
#[test]
fn the_keyboards_are_read_only_while_ours_are_out_and_let_go_of_after() {
    let t0 = Instant::now();
    let keyboards = Counted::default();
    let own = OwnKeys::by_hand();
    own.read_keyboards_with(Arc::new(keyboards.clone()));
    assert_eq!(own.heard("ctrl+space", DOWN, t0), Heard::Persons);
    assert_eq!(own.heard("ctrl+space", UP, t0 + ms(1)), Heard::Persons);
    assert_eq!(*keyboards.reads.lock().unwrap(), 0, "nothing of ours out");
    let outgoing = own.modifiers_going(CTRL);
    own.heard("ctrl+alt+space", DOWN, t0 + ms(2));
    assert_eq!(*keyboards.reads.lock().unwrap(), 1, "one read per edge");
    assert_eq!(*keyboards.let_go.lock().unwrap(), 0, "ours still out");
    outgoing.went_out(t0 + ms(3));
    own.heard("ctrl+alt+space", UP, t0 + ms(3) + RETURN_WITHIN * 2);
    assert_eq!(*keyboards.let_go.lock().unwrap(), 1, "nothing waits now");
}

impl Desk {
    /// Our paste's Ctrl+V through dotool from `at` on, as the platform
    /// sends it (`clipboard::send_paste_chord`): the shortcuts on Ctrl
    /// alone step aside on handy-keys ([`with_modifiers_aside`]), and the
    /// Ctrl counts as ours while it goes out.
    fn our_paste(&self, at: Instant) {
        self.our_paste_meeting(at, None);
    }

    /// [`Desk::our_paste`], with `before` happening on the shortcuts'
    /// thread after the person's keyboard was read for the step aside and
    /// before anything is taken off.
    fn our_paste_meeting<'a>(&'a self, at: Instant, before: Option<Box<dyn FnOnce() + 'a>>) {
        self.our_paste_through(at, &mut HandyAside::new(&self.handy, before));
    }

    /// [`Desk::our_paste`], with the shortcuts stepping aside through
    /// `aside`.
    fn our_paste_through(&self, at: Instant, aside: &mut HandyAside<'_>) {
        with_modifiers_aside(
            Some(&self.own),
            aside,
            CTRL,
            |_| {},
            || {
                let outgoing = self.own.modifiers_going(CTRL);
                let reported = self.handy.borrow_mut().modifier(CTRL, true);
                self.report(reported, at);
                let reported = self.handy.borrow_mut().key(Key::V, true);
                self.report(reported, at);
                let reported = self.handy.borrow_mut().key(Key::V, false);
                self.report(reported, at);
                let reported = self.handy.borrow_mut().modifier(CTRL, false);
                self.report(reported, at + ms(10));
                outgoing.went_out(at + ms(10));
            },
        );
    }
}

/// The stand-in's unregistration as the pinned handy-keys' (`unregister`,
/// `register` with a new id): the release of a shortcut pressed before it
/// was taken off and registered again reports nothing.
#[test]
fn the_stand_in_forgets_the_release_of_a_shortcut_registered_again() {
    let mut handy = HandyKeys::with(&["ctrl"]);
    assert_eq!(handy.modifier(CTRL, true), [("ctrl", DOWN)]);
    handy.unregister("ctrl");
    handy.register("ctrl");
    assert_eq!(handy.modifier(CTRL, false), [], "the release is lost");
}

/// The person holds the hold shortcut on Ctrl alone for the next dictation
/// while our paste's Ctrl+V goes out through dotool: it doesn't step aside
/// (handy-keys would never report its release once registered again), and
/// the person's release ends the hold.
#[test]
fn a_hold_on_ctrl_alone_the_person_holds_through_our_paste_ends_at_their_release() {
    let t0 = Instant::now();
    let mut desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    desk.person(CTRL, true, t0);
    assert_eq!(desk.reached(), [("ctrl", DOWN)]);
    desk.our_paste(t0 + ms(10));
    for at in [40, 200, 1000] {
        desk.look(t0 + ms(at));
    }
    assert_eq!(desk.reached(), [], "held all the while");
    desk.person(CTRL, false, t0 + ms(1100));
    desk.look(t0 + ms(1120));
    assert_eq!(desk.reached(), [("ctrl", UP)], "the hold ends");
}

/// The same where the person's keyboard can't be read: whether they hold
/// it can't be told, so it doesn't step aside, and the hold ends (once our
/// keys are out, as any hold whose keyboard can't be read).
#[test]
fn a_hold_on_ctrl_alone_through_our_paste_ends_where_the_keyboard_cant_be_read() {
    let t0 = Instant::now();
    let mut desk = Desk::new(&["ctrl"], PersonsKeyboard::unreadable());
    desk.person(CTRL, true, t0);
    desk.our_paste(t0 + ms(10));
    desk.person(CTRL, false, t0 + ms(1100));
    desk.look(t0 + ms(1120));
    assert_eq!(desk.reached(), [("ctrl", DOWN), ("ctrl", UP)]);
}

/// Where the person holds nothing, the shortcut on Ctrl alone steps aside
/// for the paste and comes back: our Ctrl sets nothing off, and a later
/// press and release of the person's reach the coordinator.
#[test]
fn a_shortcut_on_ctrl_alone_nobody_holds_steps_aside_for_our_paste() {
    let t0 = Instant::now();
    let mut desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    let mut aside = HandyAside::new(&desk.handy, None);
    assert_eq!(aside.take_off_modifiers(Some(&desk.own), CTRL), Ok(true));
    aside.put_back();
    drop(aside);
    desk.our_paste(t0);
    desk.look(t0 + ms(200));
    assert_eq!(desk.reached(), [], "our Ctrl sets nothing off");
    desk.person(CTRL, true, t0 + ms(300));
    desk.person(CTRL, false, t0 + ms(500));
    desk.look(t0 + ms(520));
    assert_eq!(desk.reached(), [("ctrl", DOWN), ("ctrl", UP)]);
}

/// Which shortcuts step aside for our modifiers: one they set off by
/// themselves, unless the person holds it or whether they do can't be told.
#[test]
fn a_shortcut_steps_aside_for_our_modifiers_only_where_the_person_doesnt_hold_it() {
    let held = |modifiers: Modifiers| ModifiersAside {
        modifiers: CTRL,
        held: Some(HeldKeys {
            modifiers,
            keys: Vec::new(),
        }),
    };
    assert!(held(Modifiers::empty()).takes_off("ctrl"));
    assert!(!held(CTRL).takes_off("ctrl"));
    assert!(!held(Modifiers::CTRL_RIGHT).takes_off("ctrl"));
    assert!(held(Modifiers::CTRL_RIGHT).takes_off("ctrl_left"));
    assert!(held(Modifiers::SHIFT_LEFT).takes_off("ctrl"));
    assert!(!held(Modifiers::empty()).takes_off("ctrl+v"));
    let unread = ModifiersAside {
        modifiers: CTRL,
        held: None,
    };
    assert!(!unread.takes_off("ctrl"));
}

impl Desk {
    /// The person presses or lets go of `modifier` at `at`, from a thread
    /// that holds the desk shared.
    fn person_meanwhile(&self, modifier: Modifiers, down: bool, at: Instant) {
        self.keyboard.set(modifier, down);
        let reported = self.handy.borrow_mut().modifier(modifier, down);
        self.report(reported, at);
    }
}

/// The person presses the hold shortcut on Ctrl alone in the moment
/// between the read of their keyboard for our paste and the shortcut's
/// taking off (the shortcuts' thread may still be busy for seconds): the
/// press starts the recording, the shortcut is taken off and registered
/// again under a new id, and handy-keys never reports its release. The
/// release reaches the coordinator all the same once their keyboard lets
/// go.
#[test]
fn a_hold_pressed_between_the_read_and_the_step_aside_ends_at_the_persons_release() {
    let t0 = Instant::now();
    let desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    desk.our_paste_meeting(
        t0 + ms(10),
        Some(Box::new(|| desk.person_meanwhile(CTRL, true, t0 + ms(5)))),
    );
    assert_eq!(
        desk.reached(),
        [("ctrl", DOWN)],
        "the press is the person's"
    );
    for at in [40, 200, 1000] {
        desk.look(t0 + ms(at));
    }
    assert_eq!(desk.reached(), [], "held all the while");
    desk.person_meanwhile(CTRL, false, t0 + ms(1100));
    assert_eq!(
        desk.handy.borrow().pressed.len(),
        1,
        "handy-keys keeps the old id"
    );
    desk.look(t0 + ms(1120));
    assert_eq!(desk.reached(), [("ctrl", UP)], "the hold ends");
    desk.look(t0 + ms(2000));
    assert_eq!(desk.reached(), [], "once");
}

/// The shortcuts' thread answers the taking off only after our paste
/// stopped waiting for it, and the person pressed the hold shortcut on Ctrl
/// alone in the meantime: the late taking off reads their keyboard then,
/// leaves the shortcut they hold, and its release ends the hold.
#[test]
fn a_hold_pressed_before_a_late_step_aside_ends_at_the_persons_release() {
    let t0 = Instant::now();
    let desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    let mut aside = HandyAside::new(&desk.handy, None);
    aside.answers_late = true;
    // The paste's own part, without the putting back.
    let mut late = aside;
    let taken = late.take_off_modifiers(Some(&desk.own), CTRL);
    assert!(taken.is_err(), "not in time");
    desk.person_meanwhile(CTRL, true, t0 + ms(5));
    assert_eq!(desk.reached(), [("ctrl", DOWN)]);
    late.put_back();
    assert_eq!(late.off, Vec::<&str>::new(), "the shortcut held stays");
    desk.person_meanwhile(CTRL, false, t0 + ms(1100));
    desk.look(t0 + ms(1120));
    assert_eq!(desk.reached(), [("ctrl", UP)], "the hold ends");
}

/// The same with the press in the moment of the late taking off itself,
/// after the keyboard was read for it: the shortcut goes and comes back
/// under a new id, and the release reaches the coordinator from the ledger
/// once the person lets go.
#[test]
fn a_hold_pressed_during_a_late_step_aside_ends_at_the_persons_release() {
    let t0 = Instant::now();
    let desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    let mut aside = HandyAside::new(
        &desk.handy,
        Some(Box::new(|| desk.person_meanwhile(CTRL, true, t0 + ms(5)))),
    );
    aside.answers_late = true;
    desk.our_paste_through(t0 + ms(10), &mut aside);
    assert_eq!(desk.reached(), [("ctrl", DOWN)]);
    for at in [40, 200, 1000] {
        desk.look(t0 + ms(at));
    }
    assert_eq!(desk.reached(), [], "held all the while");
    desk.person_meanwhile(CTRL, false, t0 + ms(1100));
    desk.look(t0 + ms(1120));
    assert_eq!(desk.reached(), [("ctrl", UP)], "the hold ends");
    desk.look(t0 + ms(2000));
    assert_eq!(desk.reached(), [], "once");
}

/// The taking off breaks off after one shortcut, which the person pressed
/// in its moment: the one that went gets its release from the ledger, the
/// one that stayed from handy-keys, each once.
#[test]
fn a_hold_pressed_during_a_step_aside_that_breaks_off_ends_at_the_persons_release() {
    let t0 = Instant::now();
    let desk = Desk::new(&["ctrl", "ctrl_left"], PersonsKeyboard::readable());
    let mut aside = HandyAside::new(
        &desk.handy,
        Some(Box::new(|| desk.person_meanwhile(CTRL, true, t0 + ms(5)))),
    );
    aside.refuses = Some("ctrl_left");
    desk.our_paste_through(t0 + ms(10), &mut aside);
    assert_eq!(desk.reached(), [("ctrl", DOWN), ("ctrl_left", DOWN)]);
    desk.look(t0 + ms(200));
    assert_eq!(desk.reached(), [], "held all the while");
    desk.person_meanwhile(CTRL, false, t0 + ms(1100));
    desk.look(t0 + ms(1120));
    let mut ups = desk.reached();
    ups.sort_by_key(|(name, _)| *name);
    assert_eq!(ups, [("ctrl", UP), ("ctrl_left", UP)], "both end");
    desk.look(t0 + ms(2000));
    assert_eq!(desk.reached(), [], "once each");
}

/// What the taking off for our modifiers says: whether one went, and the
/// refusal where it broke off, with the ones before it gone all the same.
#[test]
fn the_step_aside_for_our_modifiers_says_what_went_and_where_it_broke_off() {
    let keyboard = PersonsKeyboard::readable();
    let own = OwnKeys::by_hand();
    own.read_keyboards_with(Arc::new(keyboard.clone()));
    let nothing = modifiers_step_aside(Some(&own), CTRL, |_| TakenOff::default());
    assert_eq!(nothing, Ok(false));
    let some = modifiers_step_aside(Some(&own), CTRL, |aside| {
        assert!(aside.takes_off("ctrl"), "nobody holds it");
        TakenOff {
            combinations: vec!["ctrl".into()],
            on_their_way: Vec::new(),
            refused: None,
        }
    });
    assert_eq!(some, Ok(true));
    keyboard.set(CTRL, true);
    let broken = modifiers_step_aside(Some(&own), CTRL, |aside| {
        assert!(!aside.takes_off("ctrl"), "read right before: held");
        TakenOff {
            combinations: vec!["shift".into()],
            on_their_way: Vec::new(),
            refused: Some("ctrl_left: refused".into()),
        }
    });
    assert_eq!(broken, Err("ctrl_left: refused".to_string()));
    let unread = modifiers_step_aside(None, CTRL, |aside| {
        assert!(
            !aside.takes_off("ctrl"),
            "no keyboard to read: nothing goes"
        );
        TakenOff::default()
    });
    assert_eq!(unread, Ok(false));
}

/// A press and release of the person's that came and went before our
/// paste leave nothing behind: the shortcut steps aside, and no release
/// reaches the coordinator a second time.
#[test]
fn a_press_released_before_our_paste_gets_no_second_release() {
    let t0 = Instant::now();
    let desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    desk.person_meanwhile(CTRL, true, t0);
    desk.person_meanwhile(CTRL, false, t0 + ms(100));
    assert_eq!(desk.reached(), [("ctrl", DOWN), ("ctrl", UP)]);
    desk.our_paste(t0 + ms(200));
    desk.look(t0 + ms(400));
    desk.look(t0 + ms(2000));
    assert_eq!(desk.reached(), []);
}

/// Where the keyboard can't be read, the shortcut on Ctrl alone stays for
/// our paste (whether the person holds it can't be told), and our own
/// Ctrl, which it hears, starts no recording.
#[test]
fn where_the_keyboard_cant_be_read_our_paste_starts_no_recording() {
    let t0 = Instant::now();
    let desk = Desk::new(&["ctrl"], PersonsKeyboard::unreadable());
    desk.our_paste(t0);
    desk.look(t0 + ms(20));
    desk.look(t0 + ms(2000));
    assert_eq!(desk.reached(), [], "our Ctrl is ours");
    // A press our modifiers can't make alone is the person's, in doubt.
    let _outgoing = desk.own.modifiers_going(CTRL);
    assert_eq!(
        desk.own.heard("ctrl+alt+space", DOWN, t0 + ms(2100)),
        Heard::Persons
    );
    assert_eq!(
        desk.own.heard("ctrl+shift", DOWN, t0 + ms(2100)),
        Heard::Persons
    );
    assert_eq!(desk.own.heard("ctrl", DOWN, t0 + ms(2100)), Heard::Own);
}

/// A taking off whose backend gave up waiting for it tells the ledger only
/// once the backend carried it out: a press the backend reported before
/// then gets its release from the ledger, and one whose release the backend
/// reported itself before then gets none from it.
#[test]
fn a_taking_off_on_its_way_tells_the_ledger_once_it_is_done() {
    type Then = Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>;
    fn on_its_way(then: &Then) -> TakenOff {
        let slot = then.clone();
        TakenOff {
            on_their_way: vec![OnItsWay {
                combination: "ctrl".into(),
                when_off: Box::new(move |done| *slot.lock().unwrap() = Some(done)),
            }],
            ..TakenOff::default()
        }
    }
    let keyboard = PersonsKeyboard::readable();
    let own = OwnKeys::by_hand();
    own.read_keyboards_with(Arc::new(keyboard.clone()));
    let (reach, reached) = mpsc::channel();
    let release = |reach: &mpsc::Sender<&'static str>| -> Release {
        let reach = reach.clone();
        Box::new(move || reach.send("released by the ledger").unwrap())
    };

    // Pressed while the taking off is on its way, let go after it was done.
    let then = Then::default();
    let went = modifiers_step_aside(Some(&own), CTRL, |aside| {
        assert!(aside.takes_off("ctrl"), "nobody holds it");
        on_its_way(&then)
    });
    assert_eq!(went, Ok(true), "on its way counts as gone for the caller");
    keyboard.set(CTRL, true);
    let heard = own.heard_then("ctrl", Edge::Down, Instant::now(), release(&reach));
    assert_eq!(heard, Heard::Persons);
    let done = then.lock().unwrap().take().expect("handed to the backend");
    done();
    keyboard.set(CTRL, false);
    for due in own.releases_due(Instant::now()) {
        due();
    }
    assert_eq!(reached.try_recv(), Ok("released by the ledger"));

    // Pressed and let go while the taking off is on its way: the backend
    // reports both itself, and the ledger adds nothing once it is done.
    let then = Then::default();
    modifiers_step_aside(Some(&own), CTRL, |_| on_its_way(&then)).unwrap();
    keyboard.set(CTRL, true);
    let down = own.heard_then("ctrl", Edge::Down, Instant::now(), release(&reach));
    keyboard.set(CTRL, false);
    let up = own.heard_then("ctrl", Edge::Up, Instant::now(), release(&reach));
    assert_eq!((down, up), (Heard::Persons, Heard::Persons));
    (then.lock().unwrap().take().unwrap())();
    for due in own.releases_due(Instant::now()) {
        due();
    }
    assert_eq!(reached.try_recv(), Err(mpsc::TryRecvError::Empty), "once");
}

/// handy-keys' thread hung past our paste and reports our Ctrl only a
/// second after it went out: as long as that thread hasn't handed on what
/// it heard until [`RETURN_WITHIN`] after it, it is ours, whatever the
/// clock says, and sets nothing off; once it has, the person's press is
/// theirs.
#[test]
fn our_ctrl_a_hung_thread_reports_late_stays_ours() {
    let t0 = Instant::now();
    let mut desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    desk.own.all_heard_until(t0);
    let outgoing = desk.own.modifiers_going(CTRL);
    outgoing.went_out(t0 + ms(10));
    desk.ours(CTRL, true, t0 + ms(1000));
    desk.ours(CTRL, false, t0 + ms(1000));
    assert_eq!(desk.reached(), [], "nobody pressed anything");
    desk.own.all_heard_until(t0 + ms(1001));
    desk.person(CTRL, true, t0 + ms(1100));
    assert_eq!(desk.reached(), [("ctrl", DOWN)], "the person's press");
}

/// The same while the person holds the hold shortcut on Ctrl alone: the
/// release our late Ctrl makes handy-keys report waits for the person's.
#[test]
fn a_hold_through_our_ctrl_a_hung_thread_reports_late_ends_at_the_persons_release() {
    let t0 = Instant::now();
    let mut desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
    desk.own.all_heard_until(t0);
    desk.person(CTRL, true, t0);
    let outgoing = desk.own.modifiers_going(CTRL);
    outgoing.went_out(t0 + ms(10));
    desk.ours(CTRL, true, t0 + ms(1000));
    desk.ours(CTRL, false, t0 + ms(1000));
    desk.own.all_heard_until(t0 + ms(1001));
    desk.look(t0 + ms(1010));
    assert_eq!(desk.reached(), [("ctrl", DOWN)], "the person still holds");
    desk.person(CTRL, false, t0 + ms(1200));
    desk.look(t0 + ms(1220));
    assert_eq!(desk.reached(), [("ctrl", UP)], "the hold ends");
}

/// Where no thread says how far it heard (Tauri's shortcuts, or once
/// handy-keys' thread ended), our modifiers count as ours by the clock, as
/// before: a press reported a second after them is the person's.
#[test]
fn without_a_thread_that_says_how_far_it_heard_our_modifiers_go_by_the_clock() {
    for ended in [false, true] {
        let t0 = Instant::now();
        let mut desk = Desk::new(&["ctrl"], PersonsKeyboard::readable());
        if ended {
            desk.own.all_heard_until(t0);
            desk.own.heard_without_queue();
        }
        let outgoing = desk.own.modifiers_going(CTRL);
        outgoing.went_out(t0 + ms(10));
        desk.ours(CTRL, true, t0 + ms(1000));
        desk.ours(CTRL, false, t0 + ms(1000));
        assert_eq!(
            desk.reached(),
            [("ctrl", DOWN), ("ctrl", UP)],
            "ended: {ended}"
        );
    }
}

/// The person holds a shortcut whose release the ledger holds back since it
/// stepped aside; handy-keys registers it again and matches the person's
/// hold once more, and the shortcut steps aside again before the person
/// lets go: the release reaches the coordinator once they do.
#[test]
fn a_hold_matched_again_keeps_its_release_through_another_stepping_aside() {
    let keyboard = PersonsKeyboard::readable();
    let own = OwnKeys::by_hand();
    own.read_keyboards_with(Arc::new(keyboard.clone()));
    let (reach, reached) = mpsc::channel();
    let release = |reach: &mpsc::Sender<&'static str>| -> Release {
        let reach = reach.clone();
        Box::new(move || reach.send("released").unwrap())
    };
    keyboard.set(CTRL, true);
    let down = own.heard_then("ctrl", Edge::Down, Instant::now(), release(&reach));
    assert_eq!(down, Heard::Persons);
    own.stepped_aside(|combination| combination == "ctrl");
    let again = own.heard_then("ctrl", Edge::Down, Instant::now(), release(&reach));
    assert_eq!(again, Heard::Own, "matched again: goes nowhere");
    own.stepped_aside(|combination| combination == "ctrl");
    for due in own.releases_due(Instant::now()) {
        due();
    }
    assert_eq!(reached.try_recv(), Err(mpsc::TryRecvError::Empty), "held");
    keyboard.set(CTRL, false);
    for due in own.releases_due(Instant::now()) {
        due();
    }
    assert_eq!(reached.try_recv(), Ok("released"));
    assert_eq!(reached.try_recv(), Err(mpsc::TryRecvError::Empty), "once");
}
