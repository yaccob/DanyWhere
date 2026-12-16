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
use std::sync::mpsc;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// handy-keys as the pinned fork processes key events.
struct HandyKeys {
    /// The modifiers of every keyboard together, ours too.
    modifiers: Modifiers,
    registered: Vec<(&'static str, Hotkey)>,
    pressed: Vec<&'static str>,
}

impl HandyKeys {
    fn with(combinations: &[&'static str]) -> Self {
        Self {
            modifiers: Modifiers::empty(),
            registered: combinations
                .iter()
                .map(|name| (*name, name.parse().unwrap()))
                .collect(),
            pressed: Vec::new(),
        }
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
        for (name, hotkey) in &self.registered {
            let is_pressed = self.pressed.contains(name);
            if down {
                if hotkey.modifiers.matches(self.modifiers) && hotkey.key == key && !is_pressed {
                    self.pressed.push(name);
                    reported.push((*name, Edge::Down));
                }
            } else if is_pressed
                && ((key.is_some() && hotkey.key == key)
                    || (key.is_none() && !hotkey.modifiers.matches(self.modifiers)))
            {
                self.pressed.retain(|pressed| pressed != name);
                reported.push((*name, Edge::Up));
            }
        }
        reported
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
}

/// handy-keys, the person's keyboard and the ledger, with what reaches the
/// coordinator in its order: a shortcut's edges the person made.
struct Desk {
    handy: HandyKeys,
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
            handy: HandyKeys::with(combinations),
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
        let reported = self.handy.modifier(modifier, down);
        self.report(reported, at);
    }

    /// Our uinput device presses or lets go of `modifier` at `at`.
    fn ours(&mut self, modifier: Modifiers, down: bool, at: Instant) {
        let reported = self.handy.modifier(modifier, down);
        self.report(reported, at);
    }

    /// Our Ctrl+Enter's events from `at` on, its Ctrl going up at
    /// `at + ctrl_up`.
    fn our_ctrl_enter(&mut self, at: Instant, ctrl_up: Duration) -> Outgoing {
        let outgoing = self.own.sending_heard(AppendKey::CtrlEnter);
        self.ours(Modifiers::CTRL_LEFT, true, at);
        let reported = self.handy.key(Key::Return, true);
        self.report(reported, at);
        let reported = self.handy.key(Key::Return, false);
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
