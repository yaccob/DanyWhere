use super::*;
use crate::append_text::KeyPlatform;
use crate::own_keys::{Edge, FocusedWindow, Heard, Place, SameWindow, RETURN_WITHIN};

const DOWN: Edge = Edge::Down;
const UP: Edge = Edge::Up;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

// How a key goes out: the calls in their order, not the clock.

use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Window,
    Modifiers,
    AskReach,
    Pause(Duration),
    TakeOff(AppendKey),
    Key,
    TakeOffModifiers(crate::key_combo::Modifiers),
    Press(AppendKey, bool),
    PutBack,
}
use Call::*;

/// Answers in turn: each call takes the first, the last stays.
#[derive(Clone)]
struct Turns<T: Clone>(Rc<RefCell<Vec<T>>>);

impl<T: Clone> Turns<T> {
    fn of(answers: &[T]) -> Self {
        Self(Rc::new(RefCell::new(answers.to_vec())))
    }
    fn next(&self) -> T {
        let mut answers = self.0.borrow_mut();
        if answers.len() > 1 {
            answers.remove(0)
        } else {
            answers[0].clone()
        }
    }
}

fn chat() -> Option<FrontWindow> {
    Some(FrontWindow::named("chat"))
}

fn mail() -> Option<FrontWindow> {
    Some(FrontWindow::named("mail"))
}

/// The browser, its window `focused` with the keyboard focus (`None`:
/// the browser didn't answer).
fn browser(focused: Option<&str>) -> Option<FrontWindow> {
    Some(FrontWindow {
        front: "browser".into(),
        focused: focused.map(FocusedWindow::named),
    })
}

/// The system, answering as a test sets it up, writing each call down.
#[derive(Clone)]
struct Script {
    calls: Rc<RefCell<Vec<Call>>>,
    /// `modifiers_held` says yes this many times.
    held: Rc<RefCell<usize>>,
    /// The person holds the very key that is to go out for this many pauses.
    key_held: Rc<RefCell<usize>>,
    reaches: Turns<Reach>,
    windows: Turns<Option<FrontWindow>>,
    no_mark: bool,
    press_fails: bool,
    take_off_fails: bool,
    /// Whether a shortcut is on the key, to be taken off.
    in_the_way: bool,
    /// The key's events carry only their own modifiers (macOS).
    own_flags: bool,
    /// The shortcuts hear the key's modifiers alone (handy-keys on Linux
    /// with dotool or ydotool).
    modifiers_heard: bool,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            calls: Rc::default(),
            held: Rc::default(),
            key_held: Rc::default(),
            reaches: Turns::of(&[Reach::Taken]),
            windows: Turns::of(&[chat()]),
            no_mark: false,
            press_fails: false,
            take_off_fails: false,
            in_the_way: true,
            own_flags: false,
            modifiers_heard: false,
        }
    }
}

impl Script {
    fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }
    fn note(&self, call: Call) {
        self.calls.borrow_mut().push(call);
    }
    fn held_for(self, times: usize) -> Self {
        *self.held.borrow_mut() = times;
        self
    }
    fn windows(mut self, windows: &[Option<FrontWindow>]) -> Self {
        self.windows = Turns::of(windows);
        self
    }
    fn reaches(mut self, reaches: &[Reach]) -> Self {
        self.reaches = Turns::of(reaches);
        self
    }
}

impl KeySender for Script {
    fn keys_here(&mut self) -> KeysHere {
        KeysHere::by_place(KeyPlatform::Macos)
    }
    fn reach(&mut self) -> Reach {
        self.note(AskReach);
        self.reaches.next()
    }
    fn front_window(&mut self) -> Option<FrontWindow> {
        self.note(Window);
        self.windows.next()
    }
    fn can_mark(&mut self) -> bool {
        !self.no_mark
    }
    fn modifiers_heard(&mut self) -> bool {
        self.modifiers_heard
    }
    fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String> {
        self.note(Press(key, marked));
        if self.press_fails {
            Err("refused".into())
        } else {
            Ok(())
        }
    }
    fn modifiers_held(&mut self) -> bool {
        self.note(Modifiers);
        let mut held = self.held.borrow_mut();
        let now = *held > 0;
        *held = held.saturating_sub(1);
        now
    }
    fn held_modifiers_join(&mut self) -> bool {
        !self.own_flags
    }
    fn pause(&mut self, time: Duration) {
        self.note(Pause(time));
        let mut held = self.key_held.borrow_mut();
        *held = held.saturating_sub(1);
    }
}

/// The step aside of the same script.
struct Aside(Script);

impl StepAside for Aside {
    fn held(&mut self, _going: Going) -> bool {
        let held = *self.0.key_held.borrow() > 0;
        if held {
            self.0.note(Key);
        }
        held
    }
    fn take_off(&mut self, key: AppendKey) -> Result<bool, String> {
        self.0.note(TakeOff(key));
        if self.0.take_off_fails {
            Err("busy".into())
        } else {
            Ok(self.0.in_the_way)
        }
    }
    fn take_off_modifiers(
        &mut self,
        _own: Option<&OwnKeys>,
        modifiers: crate::key_combo::Modifiers,
    ) -> Result<bool, String> {
        self.0.note(TakeOffModifiers(modifiers));
        if self.0.take_off_fails {
            Err("busy".into())
        } else {
            Ok(self.0.in_the_way)
        }
    }
    fn put_back(&mut self) {
        self.0.note(PutBack);
    }
}

const PACE: Pace = Pace::WORKER;

fn send_with(
    script: &Script,
    own: &OwnKeys,
    keys: &[AppendKey],
    reach: Reach,
) -> Result<(), Unsent> {
    let mut sender = script.clone().reaches(&[reach]);
    let mut aside = Aside(script.clone());
    // The window when the text went in, asked of the same system.
    let window = sender.front_window();
    own.send(keys, window, &mut sender, &mut aside, PACE)
}

#[test]
fn a_taken_key_has_its_shortcuts_step_aside_for_the_moment_of_the_key() {
    let script = Script::default();
    let own = OwnKeys::new();
    assert_eq!(
        send_with(&script, &own, &[AppendKey::Enter], Reach::Taken),
        Ok(())
    );
    assert_eq!(
        script.calls(),
        vec![
            Window,
            Modifiers,
            AskReach,
            TakeOff(AppendKey::Enter),
            Press(AppendKey::Enter, true),
            Pause(PACE.settle),
            PutBack,
        ]
    );
}

/// Longer than any wait for a modifier key: it goes out right after.
#[test]
fn a_key_the_person_holds_waits_until_it_is_up_however_long() {
    let script = Script::default();
    let pauses = 5_000;
    *script.key_held.borrow_mut() = pauses;
    let own = OwnKeys::new();
    let sent = send_with(&script, &own, &[AppendKey::Enter], Reach::Taken);
    assert_eq!(sent, Ok(()));
    let calls = script.calls();
    let waited = calls.iter().filter(|call| **call == Key).count();
    assert_eq!(waited, pauses);
    let after = calls.iter().rposition(|call| *call == Key).unwrap();
    assert_eq!(
        calls[after + 1..],
        [
            Pause(MODIFIER_POLL),
            Modifiers,
            AskReach,
            TakeOff(AppendKey::Enter),
            Window,
            Press(AppendKey::Enter, true),
            Pause(PACE.settle),
            PutBack,
        ]
    );
}

/// Pressed again while a modifier was waited for.
#[test]
fn a_key_pressed_again_during_the_wait_for_a_modifier_is_waited_for_too() {
    struct Again(Script);
    impl StepAside for Again {
        fn held(&mut self, _going: Going) -> bool {
            // Down from the look at the modifiers on, for one pause.
            let calls = self.0.calls();
            matches!(calls.as_slice(), [.., Modifiers])
                && calls.iter().filter(|call| **call == Modifiers).count() == 2
        }
        fn take_off(&mut self, key: AppendKey) -> Result<bool, String> {
            Aside(self.0.clone()).take_off(key)
        }
        fn put_back(&mut self) {}
    }
    let script = Script::default().held_for(1);
    let own = OwnKeys::new();
    let (mut sender, mut aside) = (script.clone(), Again(script.clone()));
    let sent = own.send(&[AppendKey::Enter], chat(), &mut sender, &mut aside, PACE);
    assert_eq!(sent, Ok(()));
    let poll = Pause(MODIFIER_POLL);
    assert_eq!(
        script.calls()[..6],
        [
            Modifiers,
            poll.clone(),
            Modifiers,
            poll,
            Modifiers,
            AskReach
        ]
    );
}

/// The sender gives the wait up: neither that key nor one after it goes out.
#[test]
fn a_dictation_cancelled_while_its_key_waits_sends_none() {
    struct Cancelled(Script);
    impl KeySender for Cancelled {
        fn reach(&mut self) -> Reach {
            self.0.reach()
        }
        fn keys_here(&mut self) -> KeysHere {
            self.0.keys_here()
        }
        fn front_window(&mut self) -> Option<FrontWindow> {
            self.0.front_window()
        }
        fn can_mark(&mut self) -> bool {
            false
        }
        fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String> {
            self.0.press(key, marked)
        }
        fn modifiers_held(&mut self) -> bool {
            false
        }
        fn held_modifiers_join(&mut self) -> bool {
            true
        }
        fn pause(&mut self, time: Duration) {
            self.0.pause(time);
        }
        fn wait_while(&mut self, held: &mut dyn FnMut() -> bool) -> Result<(), Why> {
            if held() {
                Err(Why::Cancelled)
            } else {
                Ok(())
            }
        }
    }
    let script = Script::default();
    *script.key_held.borrow_mut() = 1;
    let keys = [AppendKey::Tab, AppendKey::Enter];
    let (mut sender, mut aside) = (Cancelled(script.clone()), Aside(script.clone()));
    let sent = OwnKeys::new().send(&keys, chat(), &mut sender, &mut aside, PACE);
    let unsent = sent.expect_err("cancelled");
    assert_eq!((unsent.keys, unsent.why), (keys.to_vec(), Why::Cancelled));
    let pressed = |call: &Call| matches!(call, Press(..) | TakeOff(_));
    assert!(!script.calls().iter().any(pressed), "{:?}", script.calls());
}

/// The system is never asked for it: under Wayland another window could get it.
#[test]
fn a_key_that_cant_be_sent_here_stops_the_keys_there() {
    // Modifiers alone go out on no system.
    let alone = AppendKey::Other("option".parse().expect("modifiers"));
    for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
        let script = Script::default();
        let keys = [AppendKey::Tab, alone, AppendKey::Enter];
        let unsent = send_with(&script, &OwnKeys::new(), &keys, reach).expect_err("one can't");
        assert_eq!(unsent.keys, keys[1..], "{reach:?}");
        assert!(matches!(unsent.why, Why::Failed(_)), "{:?}", unsent.why);
        let calls = script.calls().into_iter();
        let pressed = calls.filter_map(|call| match call {
            Press(key, _) | TakeOff(key) => Some(key),
            _ => None,
        });
        assert!(pressed.eq(match reach {
            Reach::Taken => vec![AppendKey::Tab; 2],
            _ => vec![AppendKey::Tab],
        }));
    }
}

#[test]
fn a_key_that_waited_for_the_person_goes_only_into_the_same_window() {
    for (after, sent) in [
        (chat(), Ok(())),
        (mail(), Err(Why::WindowChanged)),
        (None, Err(Why::WindowChanged)),
    ] {
        let script = Script::default().windows(&[chat(), after]);
        *script.key_held.borrow_mut() = 1;
        let own = OwnKeys::new();
        let went = send_with(&script, &own, &[AppendKey::Enter], Reach::Taken);
        assert_eq!(went.map_err(|unsent| unsent.why), sent);
    }
}

#[test]
fn each_taken_key_has_a_moment_of_its_own() {
    let script = Script::default();
    let own = OwnKeys::new();
    send_with(
        &script,
        &own,
        &[AppendKey::Tab, AppendKey::Enter],
        Reach::Taken,
    )
    .unwrap();
    assert_eq!(
        script.calls(),
        vec![
            Window,
            Modifiers,
            AskReach,
            TakeOff(AppendKey::Tab),
            Press(AppendKey::Tab, true),
            Pause(PACE.settle),
            PutBack,
            Pause(PACE.gap),
            Modifiers,
            AskReach,
            TakeOff(AppendKey::Enter),
            Press(AppendKey::Enter, true),
            Pause(PACE.settle),
            PutBack,
        ],
        "the gap lies outside the moments"
    );
}

#[test]
fn the_shortcuts_come_back_after_a_failed_press() {
    let script = Script {
        press_fails: true,
        ..Script::default()
    };
    let own = OwnKeys::new();
    assert_eq!(
        send_with(
            &script,
            &own,
            &[AppendKey::Enter, AppendKey::Tab],
            Reach::Taken
        ),
        Err(Unsent {
            keys: vec![AppendKey::Enter, AppendKey::Tab],
            why: Why::Failed("refused".into()),
        })
    );
    assert_eq!(
        script.calls(),
        vec![
            Window,
            Modifiers,
            AskReach,
            TakeOff(AppendKey::Enter),
            Press(AppendKey::Enter, true),
            Pause(PACE.settle),
            PutBack,
        ],
        "and nothing after it goes out"
    );
}

#[test]
fn a_key_whose_shortcuts_cant_step_aside_is_not_sent_at_all() {
    let script = Script {
        take_off_fails: true,
        ..Script::default()
    };
    let own = OwnKeys::new();
    assert_eq!(
        send_with(&script, &own, &[AppendKey::Enter], Reach::Taken),
        Err(Unsent {
            keys: vec![AppendKey::Enter],
            why: Why::ShortcutsStay("busy".into()),
        })
    );
    assert_eq!(
        script.calls(),
        vec![
            Window,
            Modifiers,
            AskReach,
            TakeOff(AppendKey::Enter),
            PutBack
        ],
        "what was taken off before the error comes back; no key"
    );
    assert!(
        !own.is_own("enter", DOWN, Instant::now()),
        "nothing waits for a key that didn't go out"
    );
}

#[test]
fn the_shortcuts_come_back_after_a_panic_too() {
    struct Panics;
    impl KeySender for Panics {
        fn keys_here(&mut self) -> KeysHere {
            KeysHere::by_place(KeyPlatform::Macos)
        }
        fn reach(&mut self) -> Reach {
            Reach::Taken
        }
        fn front_window(&mut self) -> Option<FrontWindow> {
            chat()
        }
        fn can_mark(&mut self) -> bool {
            false
        }
        fn press(&mut self, _: AppendKey, _: bool) -> Result<(), String> {
            panic!("the platform panicked");
        }
        fn modifiers_held(&mut self) -> bool {
            false
        }
        fn held_modifiers_join(&mut self) -> bool {
            true
        }
        fn pause(&mut self, _: Duration) {}
    }
    let script = Script::default();
    let own = OwnKeys::new();
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut sender = Panics;
        let mut aside = Aside(script.clone());
        own.send(
            &[AppendKey::Enter],
            sender.front_window(),
            &mut sender,
            &mut aside,
            PACE,
        )
    }));
    assert!(caught.is_err());
    assert_eq!(script.calls(), vec![TakeOff(AppendKey::Enter), PutBack]);
}

#[test]
fn a_marked_key_goes_out_marked_and_nothing_steps_aside() {
    let script = Script::default();
    let own = OwnKeys::new();
    send_with(&script, &own, &[AppendKey::Enter], Reach::Marked).unwrap();
    assert_eq!(
        script.calls(),
        vec![Window, Modifiers, AskReach, Press(AppendKey::Enter, true)]
    );
    assert!(
        !own.is_own("enter", DOWN, Instant::now()),
        "the person's Enter right after is the person's"
    );
}

#[test]
fn a_key_that_cant_carry_the_mark_never_goes_out_plainly_past_the_shortcuts() {
    let script = Script {
        no_mark: true,
        ..Script::default()
    };
    let own = OwnKeys::new();
    send_with(&script, &own, &[AppendKey::Enter], Reach::Marked).unwrap();
    assert_eq!(
        script.calls(),
        vec![
            Window,
            Modifiers,
            AskReach,
            TakeOff(AppendKey::Enter),
            Press(AppendKey::Enter, false),
            Pause(PACE.settle),
            PutBack,
        ],
        "its shortcuts step aside, as for Tauri's"
    );
    assert!(
        own.is_own("enter", DOWN, Instant::now()),
        "and the ledger knows it, in case it still comes back"
    );
}

#[test]
fn an_unheard_key_goes_out_plainly_and_nothing_waits_for_it() {
    let script = Script::default();
    let own = OwnKeys::new();
    send_with(&script, &own, &[AppendKey::Enter], Reach::Unheard).unwrap();
    assert_eq!(
        script.calls(),
        vec![Window, Modifiers, AskReach, Press(AppendKey::Enter, false)]
    );
    assert!(!own.is_own("enter", DOWN, Instant::now()));
}

#[test]
fn a_key_waits_for_the_modifiers_to_go_up() {
    for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
        let script = Script::default().held_for(2);
        let own = OwnKeys::new();
        send_with(&script, &own, &[AppendKey::Enter], reach).unwrap();
        let calls = script.calls();
        assert_eq!(
            calls[..7],
            [
                Window,
                Modifiers,
                Pause(MODIFIER_POLL),
                Modifiers,
                Pause(MODIFIER_POLL),
                Modifiers,
                AskReach,
            ],
            "{reach:?}: the window before the wait, the way after it"
        );
        assert!(
            matches!(calls[7], TakeOff(_) | Window),
            "{reach:?}: then the key"
        );
    }
}

#[test]
fn a_modifier_still_held_keeps_the_key_and_those_after_it_from_going_out() {
    for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
        let script = Script::default().held_for(usize::MAX);
        let own = OwnKeys::new();
        assert_eq!(
            send_with(&script, &own, &[AppendKey::Enter, AppendKey::Tab], reach),
            Err(Unsent {
                keys: vec![AppendKey::Enter, AppendKey::Tab],
                why: Why::ModifiersHeld
            }),
            "{reach:?}"
        );
        let calls = script.calls();
        let polls = (PACE.modifiers_wait.as_millis() / MODIFIER_POLL.as_millis()) as usize;
        assert_eq!(
            calls
                .iter()
                .filter(|call| **call == Pause(MODIFIER_POLL))
                .count(),
            polls,
            "{reach:?}: it waited modifiers_wait"
        );
        assert!(
            calls
                .iter()
                .all(|call| matches!(call, Window | Modifiers | Pause(_))),
            "{reach:?}: nothing taken off, nothing pressed: {calls:?}"
        );
    }
}

#[test]
fn on_the_main_thread_a_held_modifier_keeps_the_key_at_once() {
    let script = Script::default().held_for(1).reaches(&[Reach::Marked]);
    let own = OwnKeys::new();
    let mut sender = script.clone();
    let mut aside = CannotStepAside("on the main thread");
    assert_eq!(
        own.send(
            &[AppendKey::Enter],
            sender.front_window(),
            &mut sender,
            &mut aside,
            Pace::MAIN_THREAD
        ),
        Err(Unsent {
            keys: vec![AppendKey::Enter],
            why: Why::ModifiersHeld
        })
    );
    assert_eq!(script.calls(), vec![Window, Modifiers]);
}

#[test]
fn where_nothing_can_step_aside_no_key_goes_out() {
    let script = Script::default();
    let own = OwnKeys::new();
    let mut sender = script.clone();
    let mut aside = CannotStepAside("on the main thread");
    assert_eq!(
        own.send(
            &[AppendKey::Tab, AppendKey::Enter],
            sender.front_window(),
            &mut sender,
            &mut aside,
            PACE
        ),
        Err(Unsent {
            keys: vec![AppendKey::Tab, AppendKey::Enter],
            why: Why::ShortcutsStay("on the main thread".into())
        })
    );
    assert_eq!(script.calls(), vec![Window, Modifiers, AskReach]);
}

/// What a test says lies on each key, writing each question down.
struct Lies(Script, Option<bool>);

impl ShortcutsOnKey for Lies {
    fn on_key(&mut self, key: AppendKey) -> Option<bool> {
        self.0.note(TakeOff(key));
        self.1
    }
}

fn send_from_main_thread(script: &Script, own: &OwnKeys, lies: Option<bool>) -> Result<(), Unsent> {
    let mut sender = script.clone();
    let mut aside = StayPut {
        why: "on the main thread",
        shortcuts: Lies(script.clone(), lies),
    };
    own.send(
        &[AppendKey::Enter],
        sender.front_window(),
        &mut sender,
        &mut aside,
        Pace::MAIN_THREAD,
    )
}

#[test]
fn on_the_main_thread_a_taken_key_no_shortcut_lies_on_goes_out() {
    // "Reliable Paste" with Tauri's shortcuts or under Secure Input: the
    // way is Taken, nothing can be taken off, and nothing needs to be.
    let script = Script::default();
    let own = OwnKeys::new();
    assert_eq!(send_from_main_thread(&script, &own, Some(false)), Ok(()));
    assert_eq!(
        script.calls(),
        vec![
            Window,
            Modifiers,
            AskReach,
            TakeOff(AppendKey::Enter),
            Press(AppendKey::Enter, true),
            Pause(Pace::MAIN_THREAD.settle),
        ]
    );
    assert!(
        own.is_own("enter", DOWN, Instant::now()),
        "a shortcut registered meanwhile that takes it is told"
    );
}

#[test]
fn on_the_main_thread_a_key_a_shortcut_lies_on_is_not_sent() {
    for lies in [Some(true), None] {
        let script = Script::default();
        let own = OwnKeys::new();
        let unsent = send_from_main_thread(&script, &own, lies).unwrap_err();
        assert!(
            matches!(&unsent.why, Why::ShortcutsStay(why) if why.contains("on the main thread")),
            "{lies:?}: {unsent}"
        );
        assert!(
            !script.calls().iter().any(|call| matches!(call, Press(..))),
            "{lies:?}"
        );
    }
}

#[test]
fn where_a_keys_events_carry_only_their_own_modifiers_a_held_one_keeps_nothing() {
    // macOS: Enigo sets each event's flags itself, so the next dictation's
    // Ctrl, held already, doesn't make the Enter a Ctrl+Enter.
    for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
        let script = Script {
            own_flags: true,
            in_the_way: false,
            ..Script::default()
        }
        .held_for(usize::MAX)
        .windows(&[mail()]);
        let own = OwnKeys::new();
        let mut sender = script.clone().reaches(&[reach]);
        let mut aside = Aside(script.clone());
        assert_eq!(
            own.send(
                &[AppendKey::Enter, AppendKey::Tab],
                chat(),
                &mut sender,
                &mut aside,
                PACE
            ),
            Ok(()),
            "{reach:?}"
        );
        let calls = script.calls();
        assert!(
            !calls.contains(&Modifiers) && !calls.contains(&Window),
            "{reach:?}: nothing waited for, no window asked: {calls:?}"
        );
        assert_eq!(
            calls
                .iter()
                .filter(|call| matches!(call, Press(..)))
                .count(),
            2,
            "{reach:?}"
        );
    }
}

// The window: the key goes only where the text went.

#[test]
fn a_key_goes_out_only_into_the_window_the_text_went_into() {
    for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
        // The person switches windows (⌘Tab) while holding the
        // modifier the key waits for.
        let script = Script::default().held_for(1).windows(&[chat(), mail()]);
        let own = OwnKeys::new();
        assert_eq!(
            send_with(&script, &own, &[AppendKey::Enter, AppendKey::Tab], reach),
            Err(Unsent {
                keys: vec![AppendKey::Enter, AppendKey::Tab],
                why: Why::WindowChanged
            }),
            "{reach:?}"
        );
        let calls = script.calls();
        assert!(
            !calls.iter().any(|call| matches!(call, Press(..))),
            "{reach:?}: nothing pressed: {calls:?}"
        );
        assert_eq!(
            calls
                .iter()
                .filter(|call| **call == TakeOff(AppendKey::Enter))
                .count(),
            calls.iter().filter(|call| **call == PutBack).count(),
            "{reach:?}: whatever stepped aside came back"
        );
        assert!(
            !own.is_own("enter", DOWN, Instant::now()),
            "{reach:?}: nothing waits for a key that didn't go out"
        );
    }
}

#[test]
fn a_window_switch_between_two_keys_keeps_the_second() {
    // Chat at the start and for Tab, mail for Enter; a modifier held
    // before Tab, so each key looks at the window.
    let script = Script::default()
        .held_for(1)
        .windows(&[chat(), chat(), mail()]);
    let own = OwnKeys::new();
    assert_eq!(
        send_with(
            &script,
            &own,
            &[AppendKey::Tab, AppendKey::Enter],
            Reach::Unheard
        ),
        Err(Unsent {
            keys: vec![AppendKey::Enter],
            why: Why::WindowChanged
        })
    );
    assert_eq!(
        script
            .calls()
            .iter()
            .filter(|call| matches!(call, Press(..)))
            .count(),
        1,
        "Tab went out"
    );
}

#[test]
fn a_window_no_longer_known_is_another_window() {
    let script = Script::default().held_for(1).windows(&[chat(), None]);
    let own = OwnKeys::new();
    assert_eq!(
        send_with(&script, &own, &[AppendKey::Enter], Reach::Marked),
        Err(Unsent {
            keys: vec![AppendKey::Enter],
            why: Why::WindowChanged
        })
    );
}

#[test]
fn where_the_system_doesnt_say_the_window_a_key_goes_out_if_nothing_waited() {
    for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
        let script = Script {
            in_the_way: false,
            ..Script::default()
        }
        .windows(&[None]);
        let own = OwnKeys::new();
        assert_eq!(
            send_with(&script, &own, &[AppendKey::Tab, AppendKey::Enter], reach),
            Ok(()),
            "{reach:?}"
        );
        assert_eq!(
            script
                .calls()
                .iter()
                .filter(|call| matches!(call, Press(..)))
                .count(),
            2,
            "{reach:?}"
        );
    }
}

#[test]
fn where_the_system_doesnt_say_the_window_a_key_that_waited_isnt_sent() {
    for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
        let script = Script::default().windows(&[None]).held_for(1);
        let own = OwnKeys::new();
        assert_eq!(
            send_with(&script, &own, &[AppendKey::Enter], reach),
            Err(Unsent {
                keys: vec![AppendKey::Enter],
                why: Why::WindowUnknown
            }),
            "{reach:?}"
        );
        assert!(
            !script.calls().iter().any(|call| matches!(call, Press(..))),
            "{reach:?}"
        );
    }
}

#[test]
fn a_later_key_that_waited_isnt_sent_where_the_window_is_unknown() {
    // The modifier comes down between Tab and Enter.
    let script = Script::default().windows(&[None]);
    let own = OwnKeys::new();
    let sender = script.clone().reaches(&[Reach::Unheard]);
    struct HeldLater(Script, usize);
    impl KeySender for HeldLater {
        fn keys_here(&mut self) -> KeysHere {
            KeysHere::by_place(KeyPlatform::Macos)
        }
        fn reach(&mut self) -> Reach {
            self.0.reach()
        }
        fn front_window(&mut self) -> Option<FrontWindow> {
            self.0.front_window()
        }
        fn can_mark(&mut self) -> bool {
            self.0.can_mark()
        }
        fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String> {
            self.0.press(key, marked)
        }
        fn modifiers_held(&mut self) -> bool {
            self.1 += 1;
            self.0.note(Modifiers);
            self.1 == 2
        }
        fn held_modifiers_join(&mut self) -> bool {
            true
        }
        fn pause(&mut self, time: Duration) {
            self.0.pause(time)
        }
    }
    let mut held_later = HeldLater(sender, 0);
    let mut aside = Aside(script.clone());
    assert_eq!(
        own.send(
            &[AppendKey::Tab, AppendKey::Enter],
            held_later.front_window(),
            &mut held_later,
            &mut aside,
            PACE
        ),
        Err(Unsent {
            keys: vec![AppendKey::Enter],
            why: Why::WindowUnknown
        })
    );
}

// The way: decided for each key once its wait is over.

#[test]
fn the_way_is_decided_after_the_wait_for_the_modifiers() {
    // Carbon's hot keys still held when the keys were handed over, let
    // go of while the person held Shift: the key goes out marked.
    let script = Script::default().held_for(1);
    let own = OwnKeys::new();
    let mut sender = script.clone().reaches(&[Reach::Marked]);
    let mut aside = Aside(script.clone());
    own.send(
        &[AppendKey::Enter],
        sender.front_window(),
        &mut sender,
        &mut aside,
        PACE,
    )
    .unwrap();
    let calls = script.calls();
    let asked = calls.iter().position(|call| *call == AskReach).unwrap();
    let last_wait = calls.iter().rposition(|call| *call == Modifiers).unwrap();
    assert!(last_wait < asked, "asked after the wait: {calls:?}");
    assert_eq!(calls.last(), Some(&Press(AppendKey::Enter, true)));
}

#[test]
fn each_key_takes_the_way_of_its_own_moment() {
    // The Carbon hot keys come (Secure Input on) between Tab and Enter.
    let script = Script::default().reaches(&[Reach::Marked, Reach::Taken]);
    let own = OwnKeys::new();
    let mut sender = script.clone();
    let mut aside = Aside(script.clone());
    own.send(
        &[AppendKey::Tab, AppendKey::Enter],
        sender.front_window(),
        &mut sender,
        &mut aside,
        PACE,
    )
    .unwrap();
    let calls = script.calls();
    assert_eq!(
        calls
            .iter()
            .filter(|call| matches!(call, TakeOff(_)))
            .collect::<Vec<_>>(),
        vec![&TakeOff(AppendKey::Enter)],
        "only Enter's shortcuts stepped aside: {calls:?}"
    );
    assert!(own.is_own("enter", DOWN, Instant::now()));
    assert!(!own.is_own("tab", DOWN, Instant::now()));
}

#[test]
fn a_taken_key_that_comes_back_all_the_same_is_said_to_be_taken() {
    let own = OwnKeys::new();
    let script = Script::default();
    send_with(&script, &own, &[AppendKey::Enter], Reach::Taken).unwrap();
    let now = Instant::now();
    assert_eq!(
        own.heard("enter", DOWN, now),
        Heard::OwnTaken(AppendKey::Enter)
    );
    assert_eq!(own.heard("enter", UP, now), Heard::Own);
    assert_eq!(own.heard("enter", DOWN, now), Heard::Persons, "once");
}

#[test]
fn the_persons_press_after_return_within_is_the_persons() {
    let own = OwnKeys::new();
    let script = Script::default();
    send_with(&script, &own, &[AppendKey::Enter], Reach::Taken).unwrap();
    let later = Instant::now() + RETURN_WITHIN + ms(1);
    assert_eq!(own.heard("enter", DOWN, later), Heard::Persons);
}

// The window is the one the text went into, handed over as a value.

#[test]
fn the_window_is_the_one_the_text_went_into_not_the_one_when_the_keys_go() {
    // The person switched to the mail between the paste and the keys,
    // holding the modifier the key waited for.
    for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
        let script = Script::default().held_for(1).windows(&[mail()]);
        let own = OwnKeys::new();
        let mut sender = script.clone().reaches(&[reach]);
        let mut aside = Aside(script.clone());
        assert_eq!(
            own.send(&[AppendKey::Enter], chat(), &mut sender, &mut aside, PACE),
            Err(Unsent {
                keys: vec![AppendKey::Enter],
                why: Why::WindowChanged
            }),
            "{reach:?}"
        );
        assert!(
            !script.calls().iter().any(|call| matches!(call, Press(..))),
            "{reach:?}: {:?}",
            script.calls()
        );
    }
}

#[test]
fn a_window_unknown_when_the_text_went_in_lets_no_key_out_after_a_wait() {
    let script = Script::default().held_for(1).reaches(&[Reach::Marked]);
    let own = OwnKeys::new();
    let mut sender = script.clone();
    let mut aside = Aside(script.clone());
    assert_eq!(
        own.send(&[AppendKey::Enter], None, &mut sender, &mut aside, PACE),
        Err(Unsent {
            keys: vec![AppendKey::Enter],
            why: Why::WindowUnknown
        })
    );
}

#[test]
fn after_a_wait_the_same_window_as_when_the_text_went_in_gets_the_key() {
    let script = Script::default().held_for(1).reaches(&[Reach::Marked]);
    let own = OwnKeys::new();
    let mut sender = script.clone();
    let mut aside = Aside(script.clone());
    assert_eq!(
        own.send(&[AppendKey::Enter], chat(), &mut sender, &mut aside, PACE),
        Ok(())
    );
    assert_eq!(
        script.calls(),
        vec![
            Modifiers,
            Pause(MODIFIER_POLL),
            Modifiers,
            AskReach,
            Window,
            Press(AppendKey::Enter, true)
        ],
        "the window isn't asked before the keys, only after the wait"
    );
}

// Where nothing was waited for, a key goes out as it did before
// DanyWhere compared windows; after a wait, the window with the
// keyboard focus decides.

#[test]
fn where_nothing_was_waited_for_a_key_goes_out_without_a_look_at_the_window() {
    // Chrome's address bar: the paste opened the list of suggestions, a
    // window of its own in front, and the window list says another
    // window. Nothing waited: no modifier held, no shortcut on the key.
    for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
        let script = Script {
            in_the_way: false,
            ..Script::default()
        }
        .windows(&[mail()]);
        let own = OwnKeys::new();
        let mut sender = script.clone().reaches(&[reach]);
        let mut aside = Aside(script.clone());
        assert_eq!(
            own.send(
                &[AppendKey::Tab, AppendKey::Enter],
                chat(),
                &mut sender,
                &mut aside,
                PACE
            ),
            Ok(()),
            "{reach:?}"
        );
        let calls = script.calls();
        assert!(
            !calls.contains(&Window),
            "{reach:?}: the window isn't asked: {calls:?}"
        );
        assert_eq!(
            calls
                .iter()
                .filter(|call| matches!(call, Press(..)))
                .count(),
            2,
            "{reach:?}: {calls:?}"
        );
    }
}

#[test]
fn a_shortcut_taken_off_is_no_wait() {
    // Taking a shortcut off takes a few milliseconds: no time to switch
    // windows. Another window in front, as a list of suggestions the paste
    // opened would be, doesn't keep the key.
    let script = Script::default().windows(&[mail()]);
    let own = OwnKeys::new();
    let mut sender = script.clone().reaches(&[Reach::Taken]);
    let mut aside = Aside(script.clone());
    assert_eq!(
        own.send(&[AppendKey::Enter], chat(), &mut sender, &mut aside, PACE),
        Ok(())
    );
    assert_eq!(
        script.calls(),
        vec![
            Modifiers,
            AskReach,
            TakeOff(AppendKey::Enter),
            Press(AppendKey::Enter, true),
            Pause(PACE.settle),
            PutBack
        ],
        "the window isn't asked"
    );
}

#[test]
fn where_the_system_doesnt_say_the_window_a_shortcut_taken_off_doesnt_keep_the_key() {
    // Wayland with Tauri's shortcuts: the person's end shortcut on Enter,
    // the next recording running. The window is unknown, and nothing but
    // the shortcut was in the way.
    let script = Script::default().windows(&[None]);
    let own = OwnKeys::new();
    assert_eq!(
        send_with(
            &script,
            &own,
            &[AppendKey::Enter, AppendKey::Tab],
            Reach::Taken
        ),
        Ok(())
    );
    assert_eq!(
        script
            .calls()
            .iter()
            .filter(|call| matches!(call, Press(..)))
            .count(),
        2
    );
    assert!(own.is_own("enter", DOWN, Instant::now()), "in the ledger");
}

#[test]
fn where_the_window_is_unknown_only_a_modifier_waited_for_keeps_a_key_and_says_so() {
    // The shortcut taken off and a modifier waited for: the modifier is
    // what keeps it, and the log says a modifier was waited for.
    let script = Script::default().windows(&[None]).held_for(1);
    let own = OwnKeys::new();
    let unsent = send_with(&script, &own, &[AppendKey::Enter], Reach::Taken).unwrap_err();
    assert_eq!(unsent.why, Why::WindowUnknown);
    assert!(
        unsent.to_string().contains("a modifier key was waited for"),
        "{unsent}"
    );
}

#[test]
fn after_a_wait_a_list_of_suggestions_leaves_the_focused_window_and_the_key_goes() {
    // The list, a tooltip or a palette doesn't take the keyboard focus.
    for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
        let script = Script::default()
            .held_for(1)
            .windows(&[browser(Some("search"))]);
        let own = OwnKeys::new();
        let mut sender = script.clone().reaches(&[reach]);
        let mut aside = Aside(script.clone());
        assert_eq!(
            own.send(
                &[AppendKey::Enter],
                browser(Some("search")),
                &mut sender,
                &mut aside,
                PACE
            ),
            Ok(()),
            "{reach:?}"
        );
    }
}

#[test]
fn after_a_wait_another_window_of_the_same_application_keeps_the_key() {
    // ⌘` to the browser's other window while a modifier was held.
    for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
        let script = Script::default()
            .held_for(1)
            .windows(&[browser(Some("other"))]);
        let own = OwnKeys::new();
        let mut sender = script.clone().reaches(&[reach]);
        let mut aside = Aside(script.clone());
        assert_eq!(
            own.send(
                &[AppendKey::Enter],
                browser(Some("search")),
                &mut sender,
                &mut aside,
                PACE
            ),
            Err(Unsent {
                keys: vec![AppendKey::Enter],
                why: Why::WindowChanged
            }),
            "{reach:?}"
        );
        assert!(
            !script.calls().iter().any(|call| matches!(call, Press(..))),
            "{reach:?}"
        );
    }
}

#[test]
fn after_a_wait_an_application_that_doesnt_answer_is_compared_by_its_process() {
    let cases = [
        (browser(Some("search")), browser(None), Ok(())),
        (browser(None), browser(Some("search")), Ok(())),
        (browser(None), browser(None), Ok(())),
        (
            browser(None),
            mail(),
            Err(Unsent {
                keys: vec![AppendKey::Enter],
                why: Why::WindowChanged,
            }),
        ),
    ];
    for (then, now, sent) in cases {
        let script = Script::default()
            .held_for(1)
            .windows(std::slice::from_ref(&now))
            .reaches(&[Reach::Marked]);
        let own = OwnKeys::new();
        let mut sender = script.clone();
        let mut aside = Aside(script.clone());
        assert_eq!(
            own.send(
                &[AppendKey::Enter],
                then.clone(),
                &mut sender,
                &mut aside,
                PACE
            ),
            sent,
            "{then:?} then, {now:?} now"
        );
    }
}

#[test]
fn the_same_place_is_the_same_front_and_the_same_focused_window_where_known() {
    let place = |front: &str, focused: Option<&str>| FrontWindow {
        front: front.into(),
        focused: focused.map(FocusedWindow::named),
    };
    let table = [
        (place("a", Some("1")), place("a", Some("1")), true),
        (place("a", Some("1")), place("a", Some("2")), false),
        (place("a", Some("1")), place("b", Some("1")), false),
        (place("a", Some("1")), place("a", None), true),
        (place("a", None), place("a", Some("1")), true),
        (place("a", None), place("a", None), true),
        (place("a", None), place("b", None), false),
    ];
    for (then, now, same) in table {
        assert_eq!(then.still(&now), same, "{then:?} then, {now:?} now");
    }
}

#[test]
fn a_focused_window_of_another_kind_is_another_window() {
    struct Other;
    impl SameWindow for Other {
        fn same_as(&self, _: &dyn SameWindow) -> bool {
            true
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }
    assert!(!FocusedWindow::named("1").same_as(&FocusedWindow::new(Other)));
}

// A pause of the text's way (the receipt-sequenced paste's wait for the
// reads, "Forward Typed Keys", the input method's answer) counts as a wait:
// the key goes only where the text went, also where no modifier key is
// waited for (macOS).

#[test]
fn after_a_pause_of_the_texts_way_a_key_goes_only_into_the_same_window() {
    for own_flags in [true, false] {
        for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
            let script = Script {
                own_flags,
                ..Script::default()
            }
            .windows(&[mail()]);
            let own = OwnKeys::new();
            let mut sender = script.clone().reaches(&[reach]);
            let mut aside = Aside(script.clone());
            assert_eq!(
                own.send(
                    &[AppendKey::Enter, AppendKey::Tab],
                    Place::before_a_pause(chat()),
                    &mut sender,
                    &mut aside,
                    PACE
                ),
                Err(Unsent {
                    keys: vec![AppendKey::Enter, AppendKey::Tab],
                    why: Why::WindowChanged
                }),
                "{reach:?}, own flags {own_flags}"
            );
            let calls = script.calls();
            assert!(
                !calls.iter().any(|call| matches!(call, Press(..))),
                "{reach:?}, own flags {own_flags}: nothing pressed: {calls:?}"
            );
            assert_eq!(
                calls
                    .iter()
                    .filter(|call| matches!(call, TakeOff(..)))
                    .count(),
                calls.iter().filter(|call| **call == PutBack).count(),
                "{reach:?}: whatever stepped aside came back"
            );
        }
    }
}

#[test]
fn after_a_pause_the_same_window_gets_the_key_and_was_looked_at() {
    for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
        let script = Script {
            own_flags: true,
            ..Script::default()
        }
        .windows(&[chat()]);
        let own = OwnKeys::new();
        let mut sender = script.clone().reaches(&[reach]);
        let mut aside = Aside(script.clone());
        assert_eq!(
            own.send(
                &[AppendKey::Enter],
                Place::before_a_pause(chat()),
                &mut sender,
                &mut aside,
                PACE
            ),
            Ok(()),
            "{reach:?}"
        );
        let calls = script.calls();
        let window = calls.iter().position(|call| *call == Window);
        let press = calls.iter().position(|call| matches!(call, Press(..)));
        assert!(
            matches!((window, press), (Some(w), Some(p)) if w < p),
            "{reach:?}: the window is looked at before the key: {calls:?}"
        );
    }
}

#[test]
fn after_a_pause_a_window_the_system_doesnt_name_lets_no_key_out() {
    let script = Script {
        own_flags: true,
        ..Script::default()
    }
    .reaches(&[Reach::Marked]);
    let own = OwnKeys::new();
    let mut sender = script.clone();
    let mut aside = Aside(script.clone());
    assert_eq!(
        own.send(
            &[AppendKey::Enter],
            Place::before_a_pause(None),
            &mut sender,
            &mut aside,
            PACE
        ),
        Err(Unsent {
            keys: vec![AppendKey::Enter],
            why: Why::WindowUnknown
        })
    );
}

// A paste script of the person's own runs as long as it takes: its time is
// such a pause where the system names the window, and where it doesn't
// (Wayland) the key goes out at once after it, as before.

#[test]
fn after_an_own_script_a_key_goes_only_into_the_window_the_text_went_into() {
    for (now, sent) in [(mail(), Err(Why::WindowChanged)), (chat(), Ok(()))] {
        let script = Script {
            own_flags: true,
            ..Script::default()
        }
        .windows(&[now]);
        let own = OwnKeys::new();
        let mut sender = script.clone().reaches(&[Reach::Marked]);
        let mut aside = Aside(script.clone());
        assert_eq!(
            own.send(
                &[AppendKey::Enter],
                Place::before_a_script(chat()),
                &mut sender,
                &mut aside,
                PACE
            ),
            sent.clone().map_err(|why| Unsent {
                keys: vec![AppendKey::Enter],
                why
            }),
        );
        assert!(script.calls().contains(&Window), "the window was looked at");
    }
}

#[test]
fn after_an_own_script_a_window_the_system_doesnt_name_lets_the_key_out_as_before() {
    let script = Script {
        own_flags: true,
        ..Script::default()
    }
    .reaches(&[Reach::Marked]);
    let own = OwnKeys::new();
    let mut sender = script.clone();
    let mut aside = Aside(script.clone());
    assert_eq!(
        own.send(
            &[AppendKey::Enter],
            Place::before_a_script(None),
            &mut sender,
            &mut aside,
            PACE
        ),
        Ok(())
    );
    let calls = script.calls();
    assert!(!calls.contains(&Window), "nothing to look at: {calls:?}");
    assert!(calls.iter().any(|call| matches!(call, Press(..))));
}

#[test]
fn right_before_the_paste_and_without_a_wait_a_key_goes_out_without_a_look() {
    // The plain case: the paste may itself have opened a list of
    // suggestions in front; nothing is compared.
    for reach in [Reach::Marked, Reach::Unheard, Reach::Taken] {
        let script = Script {
            own_flags: true,
            ..Script::default()
        }
        .windows(&[mail()]);
        let own = OwnKeys::new();
        let mut sender = script.clone().reaches(&[reach]);
        let mut aside = Aside(script.clone());
        assert_eq!(
            own.send(
                &[AppendKey::Enter],
                Place::right_before(chat()),
                &mut sender,
                &mut aside,
                PACE
            ),
            Ok(()),
            "{reach:?}"
        );
        assert!(
            !script.calls().contains(&Window),
            "{reach:?}: {:?}",
            script.calls()
        );
    }
}

/// Where the shortcuts hear a key's modifiers alone (handy-keys on Linux
/// with dotool or ydotool), a shortcut on those modifiers alone steps
/// aside for the key too: handy-keys would keep its Ctrl from the
/// application, which then gets a plain Enter. The modifiers themselves
/// count as ours only on the way that sends them, which the platform
/// notes ([`OwnKeys::key_modifiers_going`]), never for the whole list of
/// ways.
#[test]
fn where_a_keys_modifiers_are_heard_the_shortcuts_on_them_alone_step_aside() {
    use crate::key_combo::Modifiers;
    for heard in [false, true] {
        let own = OwnKeys::new();
        let script = Script {
            modifiers_heard: heard,
            ..Script::default()
        };
        own.send(
            &[AppendKey::CtrlEnter],
            Place::default(),
            &mut script.clone(),
            &mut Aside(script.clone()),
            PACE,
        )
        .unwrap();
        let calls = script.calls();
        let taken_off = calls.contains(&TakeOffModifiers(Modifiers::CTRL_LEFT));
        assert_eq!(taken_off, heard, "heard: {heard}: {calls:?}");
        if heard {
            let at = |call: &Call| calls.iter().position(|c| c == call).unwrap();
            assert!(
                at(&TakeOffModifiers(Modifiers::CTRL_LEFT))
                    < at(&Press(AppendKey::CtrlEnter, true))
            );
            assert!(at(&Press(AppendKey::CtrlEnter, true)) < at(&PutBack));
        }
        let now = Instant::now();
        assert!(!own.is_own("ctrl", DOWN, now), "heard: {heard}");
        assert!(!own.is_own("ctrl+space", UP, now), "heard: {heard}");
    }
    // A key without modifiers takes nothing off for them.
    let own = OwnKeys::new();
    let script = Script {
        modifiers_heard: true,
        ..Script::default()
    };
    own.send(
        &[AppendKey::Enter],
        Place::default(),
        &mut script.clone(),
        &mut Aside(script.clone()),
        PACE,
    )
    .unwrap();
    assert!(!script
        .calls()
        .iter()
        .any(|call| matches!(call, TakeOffModifiers(_))));
}

/// Where the shortcuts on the key's modifiers can't step aside, the key
/// isn't sent, as where those on the key itself can't.
#[test]
fn a_key_whose_modifiers_shortcuts_cant_step_aside_is_not_sent() {
    let own = OwnKeys::new();
    let script = Script {
        modifiers_heard: true,
        ..Script::default()
    };
    struct Refuses(Script);
    impl StepAside for Refuses {
        fn take_off(&mut self, key: AppendKey) -> Result<bool, String> {
            self.0.note(TakeOff(key));
            Ok(false)
        }
        fn take_off_modifiers(
            &mut self,
            _own: Option<&OwnKeys>,
            modifiers: crate::key_combo::Modifiers,
        ) -> Result<bool, String> {
            self.0.note(TakeOffModifiers(modifiers));
            Err("busy".into())
        }
        fn put_back(&mut self) {
            self.0.note(PutBack);
        }
    }
    let sent = own.send(
        &[AppendKey::CtrlEnter],
        Place::default(),
        &mut script.clone(),
        &mut Refuses(script.clone()),
        PACE,
    );
    assert!(
        matches!(
            sent,
            Err(Unsent {
                why: Why::ShortcutsStay(_),
                ..
            })
        ),
        "{sent:?}"
    );
    assert!(!script.calls().iter().any(|call| matches!(call, Press(..))));
    assert_eq!(script.calls().last(), Some(&PutBack));
}

/// What steps aside for DanyWhere's modifiers alone: a shortcut on
/// modifiers only, each of which is among them.
#[test]
fn a_shortcut_on_modifiers_alone_is_set_off_by_ours_where_each_is_among_them() {
    use crate::key_combo::Modifiers;
    use crate::own_keys::set_off_by_modifiers;
    let ctrl = Modifiers::CTRL_LEFT;
    assert!(set_off_by_modifiers("ctrl", ctrl));
    assert!(set_off_by_modifiers("ctrl_left", ctrl));
    assert!(!set_off_by_modifiers("ctrl_right", ctrl));
    assert!(!set_off_by_modifiers("ctrl+space", ctrl));
    assert!(!set_off_by_modifiers("shift", ctrl));
    assert!(!set_off_by_modifiers("ctrl+shift", ctrl));
    assert!(set_off_by_modifiers("ctrl", ctrl | Modifiers::SHIFT_LEFT));
    assert!(set_off_by_modifiers(
        "ctrl+shift",
        ctrl | Modifiers::SHIFT_LEFT
    ));
    assert!(!set_off_by_modifiers("ctrl", Modifiers::empty()));
    assert!(!set_off_by_modifiers("not a key", ctrl));
}

/// The paste's and the typing's modifiers: the shortcuts on them alone
/// step aside while `send` runs, [`Pace::settle`] is waited after it, and
/// they come back, also where none could be taken off (the paste goes
/// all the same then).
#[test]
fn shortcuts_on_modifiers_alone_step_aside_around_a_send() {
    use crate::key_combo::Modifiers;
    use crate::own_keys::with_modifiers_aside;
    let script = Script::default();
    let sent = with_modifiers_aside(
        None,
        &mut Aside(script.clone()),
        Modifiers::CTRL_LEFT,
        |time| script.note(Pause(time)),
        || {
            script.note(Press(AppendKey::Enter, false));
            7
        },
    );
    assert_eq!(sent, 7);
    assert_eq!(
        script.calls(),
        [
            TakeOffModifiers(Modifiers::CTRL_LEFT),
            Press(AppendKey::Enter, false),
            Pause(PACE.settle),
            PutBack
        ]
    );

    let script = Script {
        take_off_fails: true,
        ..Script::default()
    };
    with_modifiers_aside(
        None,
        &mut Aside(script.clone()),
        Modifiers::CTRL_LEFT,
        |time| script.note(Pause(time)),
        || script.note(Press(AppendKey::Enter, false)),
    );
    assert_eq!(
        script.calls(),
        [
            TakeOffModifiers(Modifiers::CTRL_LEFT),
            Press(AppendKey::Enter, false),
            PutBack
        ]
    );
}

/// The log says how many weren't sent and why, never which key.
#[test]
fn what_the_log_says_of_keys_not_sent_names_none() {
    let f9 = AppendKey::sent_as("f9", KeyPlatform::Linux, false).unwrap();
    for (why, says) in [
        (Why::ModifiersHeld, "a modifier key was held"),
        (Why::ShortcutsStay("busy".into()), "busy"),
        (Why::WindowChanged, "another window came to the front"),
        (Why::WindowUnknown, "doesn't say whether the same window"),
        (Why::PasteFailed(None), "the text isn't in"),
        (Why::Cancelled, "the dictation was cancelled"),
        (Why::Failed("refused".into()), "refused"),
    ] {
        let keys = vec![AppendKey::Enter, f9, AppendKey::Tab];
        let line = Unsent { keys, why }.to_string();
        assert!(line.starts_with("3 keys not sent: "), "{line}");
        assert!(line.contains(says), "{line}");
        for named in ["Enter", "Tab", "F9", "f9", "Other"] {
            assert!(!line.contains(named), "{named} in {line}");
        }
    }
}
