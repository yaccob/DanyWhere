use super::*;
use crate::key_combo::key_codes::{pressed_for, Code};
use crate::key_combo::key_labels::Keyboard;
use crate::key_combo::keys_here::tests::{grabbed, under_x11};

const DOWN: Edge = Edge::Down;
const UP: Edge = Edge::Up;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A ledger in which `key` went out at `at`.
fn sent(key: AppendKey, at: Instant) -> OwnKeys {
    let own = OwnKeys::new();
    own.sending(key).went_out(at);
    own
}

#[test]
fn a_key_sent_comes_back_once_and_its_next_press_is_the_persons() {
    let t0 = Instant::now();
    let own = sent(AppendKey::Enter, t0);
    assert!(own.is_own("enter", DOWN, t0 + ms(5)), "DanyWhere's Enter");
    assert!(own.is_own("enter", UP, t0 + ms(6)), "and its release");
    assert!(
        !own.is_own("enter", DOWN, t0 + ms(40)),
        "the person's Enter"
    );
    assert!(!own.is_own("enter", UP, t0 + ms(120)), "and its release");
}

#[test]
fn two_keys_sent_let_two_presses_pass_and_no_third() {
    let t0 = Instant::now();
    let own = OwnKeys::new();
    own.sending(AppendKey::Enter).went_out(t0);
    own.sending(AppendKey::Enter).went_out(t0 + ms(30));
    assert!(own.is_own("enter", DOWN, t0 + ms(31)));
    assert!(own.is_own("enter", UP, t0 + ms(31)));
    assert!(own.is_own("enter", DOWN, t0 + ms(32)));
    assert!(own.is_own("enter", UP, t0 + ms(32)));
    assert!(!own.is_own("enter", DOWN, t0 + ms(33)));
}

#[test]
fn nothing_sent_nothing_is_own() {
    let own = OwnKeys::new();
    let now = Instant::now();
    assert!(!own.is_own("enter", DOWN, now));
    assert!(!own.is_own("enter", Edge::Held, now));
    assert!(!own.is_own("enter", UP, now));
}

#[test]
fn each_key_comes_back_by_the_names_both_backends_give_it() {
    // handy-keys reports the stored combination, Tauri's plugin its
    // own accelerator ("shift+control+alt+super+<Code>").
    let names: [(AppendKey, &[&str]); 5] = [
        (AppendKey::Enter, &["enter", "return", "Enter"]),
        (AppendKey::Tab, &["tab", "Tab"]),
        (AppendKey::ShiftEnter, &["shift+enter", "shift+Enter"]),
        (
            AppendKey::CtrlEnter,
            &["ctrl+enter", "control+Enter", "ctrl_left+enter"],
        ),
        (
            AppendKey::CmdEnter,
            &["command+enter", "super+enter", "super+Enter", "cmd+return"],
        ),
    ];
    for (key, combinations) in names {
        for combination in combinations {
            let t0 = Instant::now();
            let own = sent(key, t0);
            assert!(
                own.is_own(combination, DOWN, t0 + ms(2)),
                "{key:?} as {combination}"
            );
        }
    }
}

#[test]
fn a_key_sent_is_not_another_combination() {
    let t0 = Instant::now();
    let own = sent(AppendKey::Enter, t0);
    for other in [
        "shift+enter",
        "ctrl+enter",
        "command+enter",
        "tab",
        "ctrl+space",
    ] {
        assert!(!own.is_own(other, DOWN, t0 + ms(2)), "{other}");
    }
    assert!(own.is_own("enter", DOWN, t0 + ms(3)), "still waiting");

    let own = sent(AppendKey::CtrlEnter, t0);
    assert!(!own.is_own("enter", DOWN, t0 + ms(2)));
    assert!(
        !own.is_own("ctrl_right+enter", DOWN, t0 + ms(2)),
        "Enigo's Control is the left one"
    );
    assert!(own.is_own("ctrl+enter", DOWN, t0 + ms(3)));
}

#[test]
fn a_key_that_never_came_back_waits_no_longer_than_return_within() {
    let t0 = Instant::now();
    let own = sent(AppendKey::Enter, t0);
    assert!(!own.is_own("enter", DOWN, t0 + RETURN_WITHIN + ms(1)));
    assert!(!own.is_own("enter", DOWN, t0 + RETURN_WITHIN + ms(2)));

    let own = sent(AppendKey::Enter, t0);
    assert!(own.is_own("enter", DOWN, t0 + RETURN_WITHIN));
}

#[test]
fn a_key_still_going_out_waits_however_long_it_takes() {
    let t0 = Instant::now();
    let own = OwnKeys::new();
    let outgoing = own.sending(AppendKey::Tab);
    assert!(own.is_own("tab", DOWN, t0 + RETURN_WITHIN * 5));
    outgoing.went_out(t0 + RETURN_WITHIN * 5);
    assert!(!own.is_own("tab", DOWN, t0 + RETURN_WITHIN * 5));
}

#[test]
fn a_key_dropped_on_its_way_out_went_out_then() {
    let own = OwnKeys::new();
    drop(own.sending(AppendKey::Enter));
    let now = Instant::now();
    assert!(own.is_own("enter", DOWN, now));
    let own = OwnKeys::new();
    drop(own.sending(AppendKey::Enter));
    assert!(!own.is_own("enter", DOWN, now + RETURN_WITHIN + ms(50)));
}

#[test]
fn a_tap_through_report_of_an_own_press_is_own_to_its_release() {
    let t0 = Instant::now();
    let own = sent(AppendKey::ShiftEnter, t0);
    assert!(own.is_own("shift+enter", DOWN, t0 + ms(1)));
    assert!(own.is_own("shift+enter", Edge::Held, t0 + ms(2)));
    assert!(own.is_own("shift+enter", UP, t0 + ms(3)));
    assert!(!own.is_own("shift+enter", Edge::Held, t0 + ms(4)));
    assert!(!own.is_own("shift+enter", UP, t0 + ms(5)));
}

#[test]
fn a_combination_no_backend_names_is_the_persons() {
    let t0 = Instant::now();
    let own = sent(AppendKey::Enter, t0);
    assert!(!own.is_own("", DOWN, t0));
    assert!(!own.is_own("enter+tab", DOWN, t0));
    assert!(own.is_own("enter", DOWN, t0));
}

#[test]
fn clones_share_the_ledger() {
    let t0 = Instant::now();
    let own = OwnKeys::new();
    own.clone().sending(AppendKey::Enter).went_out(t0);
    assert!(own.clone().is_own("enter", DOWN, t0));
    assert!(!own.is_own("enter", DOWN, t0));
}

// The notice of a key that wasn't sent, while a recording has the
// overlay.

#[test]
fn a_notice_raised_while_a_recording_runs_is_owed_to_the_overlay() {
    let own = OwnKeys::new();
    assert!(!own.notice_owed());
    assert_eq!(own.not_sent(true), Tell::WithoutOverlay);
    assert!(own.notice_owed(), "a restart now would never show it");
    assert!(!own.overlay_free(true), "not while a recording has it");
    assert!(own.notice_owed());
    assert!(own.overlay_free(false), "once the overlay is free");
    assert!(!own.notice_owed(), "shown");
    assert!(!own.overlay_free(false), "once");
}

#[test]
fn a_notice_raised_without_a_recording_takes_the_overlay_at_once() {
    let own = OwnKeys::new();
    assert_eq!(own.not_sent(false), Tell::OnOverlay);
    assert!(!own.notice_owed(), "nothing owed");
    assert!(!own.overlay_free(false), "nothing owed");
}

#[test]
fn keys_that_go_out_later_leave_a_notice_never_shown_owed() {
    // Dictation 1's Enter isn't sent while dictation 2 records; dictation
    // 2's Enter goes out before the overlay is free.
    let own = OwnKeys::new();
    own.not_sent(true);
    assert!(!own.went_out(), "the notice stays");
    assert!(
        own.overlay_free(false),
        "and shows once the overlay is free"
    );
    assert!(own.went_out(), "keys after that end it");
}

fn key_notice(app: &crate::fake_app::FakeApp) -> bool {
    notices::active(&app.notices)
        .iter()
        .any(|notice| notice.source == NoticeSource::Keys)
}

#[test]
fn keys_that_go_out_leave_the_notice_still_owed_to_the_overlay() {
    use crate::notices::{Notice, NoticeCode};
    let app = crate::fake_app::FakeApp::default();
    let own = OwnKeys::new();
    notices::raise_without_overlay(
        &app,
        Notice::new(NoticeCode::KeyNotSent, NoticeSource::Keys),
    );
    own.not_sent(true);
    own.keys_went_out(&app);
    assert!(key_notice(&app), "never shown: it stays");
    assert!(own.overlay_free(false));
    own.keys_went_out(&app);
    assert!(!key_notice(&app), "shown: keys that go out end it");
}

#[test]
fn keys_that_go_out_end_a_notice_already_shown() {
    let own = OwnKeys::new();
    own.not_sent(false);
    assert!(own.went_out());
    assert!(own.went_out(), "and with nothing raised");
}

#[test]
fn each_backend_has_its_reach_on_each_system() {
    use KeyPlatform::{Linux, Macos, Windows};
    use KeyboardImplementation::{HandyKeys, None as NoShortcuts, Tauri};
    let table = [
        (HandyKeys, Macos, Reach::Marked),
        (HandyKeys, Windows, Reach::Marked),
        (HandyKeys, Linux, Reach::Unheard),
        (Tauri, Macos, Reach::Taken),
        (Tauri, Windows, Reach::Taken),
        (Tauri, Linux, Reach::Taken),
        (NoShortcuts, Macos, Reach::Unheard),
        (NoShortcuts, Windows, Reach::Unheard),
        (NoShortcuts, Linux, Reach::Unheard),
    ];
    for (implementation, platform, reach) in table {
        assert_eq!(
            Reach::of(implementation, platform),
            reach,
            "{implementation:?} on {platform:?}"
        );
    }
}

#[test]
fn while_carbon_hot_keys_may_hold_the_shortcuts_a_marked_key_is_taken() {
    assert_eq!(Reach::Marked.with_carbon_hot_keys(true), Reach::Taken);
    assert_eq!(Reach::Marked.with_carbon_hot_keys(false), Reach::Marked);
    for reach in [Reach::Unheard, Reach::Taken] {
        assert_eq!(reach.with_carbon_hot_keys(true), reach);
        assert_eq!(reach.with_carbon_hot_keys(false), reach);
    }
}

#[test]
fn heard_by_follows_the_shortcuts_rule() {
    let here = KeysHere::by_place(KeyPlatform::current());
    let heard_by = |combination, key| heard_by(combination, key, &here);
    assert!(heard_by("enter", AppendKey::Enter));
    assert!(heard_by("Enter", AppendKey::Enter));
    assert!(!heard_by("shift+enter", AppendKey::Enter));
    assert!(heard_by("shift+enter", AppendKey::ShiftEnter));
    assert!(!heard_by("ctrl+space", AppendKey::Enter));
    assert!(!heard_by("", AppendKey::Enter));
}

#[test]
fn handy_keys_on_linux_hears_a_key_that_comes_through_an_input_device() {
    use KeyWay::{Dotool, Enigo, Wtype, Xdotool, Ydotool};
    let linux = KeyPlatform::Linux;
    let handy = KeyboardImplementation::HandyKeys;
    // Its listener reads every keyboard under /dev/input, the uinput
    // devices of dotool and ydotoold among them.
    for ways in [
        &[Dotool, Enigo][..],
        &[Ydotool, Enigo],
        &[Wtype, Dotool, Ydotool, Enigo],
    ] {
        assert_eq!(Reach::of_ways(handy, linux, ways), Reach::Taken, "{ways:?}");
    }
    // The virtual-keyboard protocol and XTest go to the display server.
    for ways in [&[Enigo][..], &[Wtype, Enigo], &[Xdotool, Enigo]] {
        assert_eq!(
            Reach::of_ways(handy, linux, ways),
            Reach::Unheard,
            "{ways:?}"
        );
    }
}

#[test]
fn the_ways_change_nothing_where_the_backend_doesnt_read_input_devices() {
    use KeyPlatform::{Linux, Macos, Windows};
    use KeyboardImplementation::{HandyKeys, None as NoShortcuts, Tauri};
    let all = [
        KeyWay::Wtype,
        KeyWay::Dotool,
        KeyWay::Ydotool,
        KeyWay::Xdotool,
        KeyWay::Enigo,
    ];
    for (implementation, platform) in [
        (HandyKeys, Macos),
        (HandyKeys, Windows),
        (Tauri, Macos),
        (Tauri, Windows),
        (Tauri, Linux),
        (NoShortcuts, Linux),
        (NoShortcuts, Macos),
    ] {
        for ways in [&all[..], &[KeyWay::Enigo]] {
            assert_eq!(
                Reach::of_ways(implementation, platform, ways),
                Reach::of(implementation, platform),
                "{implementation:?} on {platform:?} by {ways:?}"
            );
        }
    }
}

/// The person's keyboards, read as holding `held` all the while.
struct Holding(HeldKeys);

impl Keyboards for Holding {
    fn held(&self) -> Option<HeldKeys> {
        Some(self.0.clone())
    }
}

/// A ledger that reads the person's keyboards as holding `modifiers` and
/// `keys`: a press while our modifiers are out is ours only where the
/// keyboard doesn't hold it (where it can't be read, it is the person's).
fn reading(own: OwnKeys, modifiers: Modifiers, keys: &[Key]) -> OwnKeys {
    own.read_keyboards_with(Arc::new(Holding(HeldKeys {
        modifiers,
        keys: keys.to_vec(),
    })));
    own
}

#[test]
fn only_dotool_and_ydotool_go_through_an_input_device() {
    assert!(KeyWay::Dotool.through_input_device());
    assert!(KeyWay::Ydotool.through_input_device());
    assert!(!KeyWay::Wtype.through_input_device());
    assert!(!KeyWay::Xdotool.through_input_device());
    assert!(!KeyWay::Enigo.through_input_device());
}

/// The Ctrl of a Ctrl+Enter DanyWhere sends through a uinput device
/// (dotool, ydotool) reaches handy-keys on Linux as a press of Ctrl: a
/// start shortcut on Ctrl alone mustn't start a recording.
#[test]
fn the_modifier_of_a_key_sent_starts_no_shortcut_on_that_modifier_alone() {
    let t0 = Instant::now();
    let own = reading(OwnKeys::new(), Modifiers::empty(), &[]);
    let outgoing = own.sending_heard(AppendKey::CtrlEnter);
    assert!(own.is_own("ctrl", DOWN, t0 + ms(1)), "our Ctrl's press");
    assert!(own.is_own("ctrl", UP, t0 + ms(3)), "and its release");
    outgoing.went_out(t0 + ms(35));
    assert!(own.is_own("ctrl_left", DOWN, t0 + ms(40)));
    assert!(own.is_own("ctrl_left", UP, t0 + ms(41)));
    // The key Enter itself still comes back once, as before.
    assert!(own.is_own("ctrl+enter", DOWN, t0 + ms(42)));
    // Once the key is out and RETURN_WITHIN over, Ctrl is the person's.
    assert!(!own.is_own("ctrl", DOWN, t0 + ms(36) + RETURN_WITHIN));
    assert!(!own.is_own("ctrl", UP, t0 + ms(37) + RETURN_WITHIN));
}

/// The person holds a hold shortcut on Ctrl for the next dictation while
/// DanyWhere's Ctrl+Enter goes out: the release of our Ctrl ends no hold
/// now, and a shortcut on Ctrl with another modifier the person holds
/// doesn't start on our Ctrl either. handy-keys reports no second release
/// once the person lets go: the one held back here goes on then
/// (`hold_tests`).
#[test]
fn the_release_of_a_modifier_sent_ends_no_hold_the_person_began() {
    let t0 = Instant::now();
    // The person holds Ctrl+Space: the releases handy-keys reports of it
    // are held back, not handed on.
    let own = reading(OwnKeys::by_hand(), Modifiers::CTRL_LEFT, &[Key::Space]);
    assert!(!own.is_own("ctrl", DOWN, t0), "the person's hold begins");
    let outgoing = own.sending_heard(AppendKey::CtrlEnter);
    assert!(own.is_own("ctrl", UP, t0 + ms(20)), "our Ctrl went up");
    assert!(own.is_own("ctrl+shift", DOWN, t0 + ms(21)));
    assert!(own.is_own("ctrl+shift", Edge::Held, t0 + ms(22)));
    assert!(
        own.is_own("ctrl+shift", UP, t0 + ms(23)),
        "its press was ours"
    );
    assert!(own.is_own("ctrl+space", UP, t0 + ms(24)));
    outgoing.went_out(t0 + ms(30));
    assert_eq!(own.ledger().held_back.len(), 2, "ctrl and ctrl+space");
}

/// Our Shift's press joined to a Shift the person holds makes Ctrl+Shift
/// no hold of theirs: a shortcut whose modifiers the person holds alone
/// loses its match through our Ctrl, and that release is ours too.
#[test]
fn a_modifier_sent_releases_no_shortcut_on_other_modifiers() {
    let t0 = Instant::now();
    let own = OwnKeys::new();
    let _outgoing = own.sending_heard(AppendKey::CtrlEnter);
    assert!(own.is_own("shift", UP, t0 + ms(2)));
    // A press on a modifier we don't send is the person's.
    assert!(!own.is_own("shift", DOWN, t0 + ms(3)));
    assert!(!own.is_own("alt+space", DOWN, t0 + ms(4)));
    // Our left Ctrl isn't the right one.
    assert!(!own.is_own("ctrl_right", DOWN, t0 + ms(5)));
}

/// A key without a modifier lends none: a shortcut on Ctrl stays the
/// person's while an Enter goes out.
#[test]
fn a_key_without_modifiers_lends_none() {
    let t0 = Instant::now();
    let own = OwnKeys::new();
    let _outgoing = own.sending_heard(AppendKey::Enter);
    assert!(!own.is_own("ctrl", DOWN, t0 + ms(1)));
    assert!(!own.is_own("ctrl", UP, t0 + ms(2)));
    assert!(!own.is_own("shift+space", UP, t0 + ms(3)));
}

/// The paste's Ctrl+V through dotool or ydotool: its modifiers count as
/// ours while it is out, as a key's.
#[test]
fn the_modifiers_of_the_paste_keys_count_as_ours_while_they_are_out() {
    let t0 = Instant::now();
    let own = reading(OwnKeys::new(), Modifiers::empty(), &[]);
    let outgoing = own.modifiers_going(Modifiers::CTRL_LEFT | Modifiers::SHIFT_LEFT);
    assert!(own.is_own("ctrl", DOWN, t0 + ms(1)));
    assert!(own.is_own("shift", DOWN, t0 + ms(2)));
    assert!(own.is_own("ctrl", UP, t0 + ms(3)));
    // No key of ours: the person's V or Enter is theirs.
    assert!(!own.is_own("enter", DOWN, t0 + ms(4)));
    outgoing.went_out(t0 + ms(10));
    assert!(!own.is_own("ctrl", DOWN, t0 + ms(11) + RETURN_WITHIN));
}

/// The notice of keys not sent, owed to the overlay and dismissed by the
/// person in the window meanwhile: it waits no more.
#[test]
fn a_notice_owed_and_dismissed_waits_no_more() {
    let own = OwnKeys::new();
    own.not_sent(true);
    let t0 = Instant::now();
    assert!(own.notice_owed_while(
        |source, code| {
            source == NoticeSource::Keys && code == crate::notices::NoticeCode::KeyNotSent
        },
        t0
    ));
    assert!(
        own.notice_owed_while(|_, _| false, t0),
        "missing a moment only: maybe not raised yet"
    );
    assert!(
        !own.notice_owed_while(
            |_, _| false,
            t0 + crate::dictation_state::NOTICE_RAISED_WITHIN
        ),
        "dismissed"
    );
    assert!(!own.notice_owed(), "forgotten");
    assert!(!own.overlay_free(false));
}

/// The restart's look asks whether the notice is owed in the moment
/// between its being owed and its being raised (`tell_not_sent` owes it
/// with `not_sent`, then raises it): the notices don't hold it yet, and
/// the question must not forget it, or it never shows on the overlay and
/// the next keys that go out end it unseen.
#[test]
fn a_question_before_the_notice_is_raised_keeps_it_owed() {
    use crate::notices::{Notice, NoticeCode};
    let app = crate::fake_app::FakeApp::default();
    let own = OwnKeys::new();
    // `tell_not_sent`, first half: owed while a recording has the overlay.
    own.not_sent(true);
    // The look of a restart for a replaced package, on its own thread,
    // with the notices as they are now.
    let active = notices::active(&app.notices);
    let _ = own.notice_owed_while(
        |source, code| {
            active
                .iter()
                .any(|notice| notice.source == source && notice.code == code)
        },
        Instant::now(),
    );
    // `tell_not_sent`, second half.
    notices::raise_without_overlay(
        &app,
        Notice::new(NoticeCode::KeyNotSent, NoticeSource::Keys),
    );
    assert!(own.notice_owed(), "still owed to the overlay");
    assert!(!own.went_out(), "keys that go out don't end it unseen");
    assert!(own.overlay_free(false), "shown once the overlay is free");
}

/// The key that ended a dictation is still down as the same one follows the
/// text.
#[test]
fn the_real_key_going_up_after_ours_went_out_is_the_persons() {
    let (own, t0) = (OwnKeys::new(), Instant::now());
    let space = AppendKey::sent_as("space", KeyPlatform::Linux, false).unwrap();
    assert_eq!(own.heard("space", Edge::Down, t0), Heard::Persons);
    own.sending(space).went_out(t0 + ms(30));
    assert_eq!(own.heard("space", Edge::Up, t0 + ms(60)), Heard::Persons);
}

/// Tauri's shortcuts under X11 as global-hotkey registers them: each at the key
/// code its sign is found at, which hears whatever is pressed there; and the
/// application in front, which gets the rest.
struct X11<'a> {
    own: &'a OwnKeys,
    /// The server's own list, and what DanyWhere could read of it.
    keyboard: Keyboard,
    here: KeysHere,
    registered: Vec<&'static str>,
    aside: Vec<&'static str>,
    /// Whether the shortcuts only seem to go: the system still hands them the
    /// key.
    stay: bool,
    heard: Vec<(&'static str, Heard)>,
    /// The key codes the application got.
    app: Vec<u16>,
}

impl<'a> X11<'a> {
    fn german(own: &'a OwnKeys, read: bool, registered: &[&'static str]) -> Self {
        let keyboard = under_x11("German", 0);
        let here = KeysHere::new(
            KeyPlatform::Linux,
            KeyboardImplementation::Tauri,
            read.then(|| keyboard.clone()),
        );
        Self {
            own,
            keyboard,
            here,
            registered: registered.to_vec(),
            aside: Vec::new(),
            stay: false,
            heard: Vec::new(),
            app: Vec::new(),
        }
    }

    /// DanyWhere sends `keys`.
    fn sends(&mut self, keys: &str) {
        let key = AppendKey::sent_as(keys, KeyPlatform::Linux, false).expect("a key");
        let desk = std::cell::RefCell::new(self);
        let own = desk.borrow().own.clone();
        let (mut sender, mut aside) = (OnX11(&desk), OnX11(&desk));
        let window = Some(FrontWindow::named("chat"));
        let sent = own.send(&[key], window, &mut sender, &mut aside, Pace::WORKER);
        assert_eq!(sent, Ok(()));
    }
}

struct OnX11<'d, 'x, 'a>(&'d std::cell::RefCell<&'x mut X11<'a>>);

impl KeySender for OnX11<'_, '_, '_> {
    fn reach(&mut self) -> Reach {
        Reach::Taken
    }
    fn keys_here(&mut self) -> KeysHere {
        self.0.borrow().here.clone()
    }
    fn front_window(&mut self) -> Option<FrontWindow> {
        Some(FrontWindow::named("chat"))
    }
    fn can_mark(&mut self) -> bool {
        false
    }
    fn press(&mut self, key: AppendKey, _marked: bool) -> Result<(), String> {
        let mut desk = self.0.borrow_mut();
        let sent = combination_of(key);
        let codes = pressed_for(&sent, &desk.here).expect("its codes");
        let Some(Code::Place(code)) = codes.last().copied() else {
            panic!("X11 is sent key codes");
        };
        let keymap = desk.keyboard.keymap.clone().expect("a list");
        let taker = desk.registered.iter().copied().find(|combination| {
            let bound: Hotkey = combination.parse().expect("a combination");
            let name = bound.key.expect("a key").to_string();
            grabbed(&keymap, &name) == Some(code) && bound.modifiers.matches(sent.modifiers)
        });
        match taker {
            Some(taker) => {
                let heard = desk.own.heard(taker, DOWN, Instant::now());
                desk.heard.push((taker, heard));
            }
            None => desk.app.push(code),
        }
        Ok(())
    }
    fn modifiers_held(&mut self) -> bool {
        false
    }
    fn held_modifiers_join(&mut self) -> bool {
        true
    }
    fn pause(&mut self, _time: Duration) {}
}

impl StepAside for OnX11<'_, '_, '_> {
    fn take_off(&mut self, key: AppendKey) -> Result<bool, String> {
        let mut desk = self.0.borrow_mut();
        let here = desk.here.clone();
        let registered = std::mem::take(&mut desk.registered);
        let (off, on): (Vec<_>, Vec<_>) = registered
            .into_iter()
            .partition(|combination| heard_by(combination, key, &here));
        let any = !off.is_empty();
        desk.registered = on;
        if desk.stay {
            desk.registered.extend(off);
        } else {
            desk.aside = off;
        }
        Ok(any)
    }
    fn put_back(&mut self) {
        let mut desk = self.0.borrow_mut();
        let aside = std::mem::take(&mut desk.aside);
        desk.registered.extend(aside);
    }
}

/// The start key is on the key that says Y, which has the place of Z.
#[test]
fn a_z_sent_on_a_german_keyboard_starts_no_dictation_on_the_y() {
    for start in ["ctrl+y", "ctrl+z"] {
        let own = OwnKeys::new();
        let mut desk = X11::german(&own, true, &[start]);
        desk.sends("ctrl+z");
        assert_eq!(desk.heard, [], "{start}");
        assert_eq!(desk.app, [29], "the key that says Z, with {start}");
        assert_eq!(desk.registered, [start]);
    }
    let own = OwnKeys::new();
    let mut desk = X11::german(&own, true, &["ctrl+y"]);
    desk.sends("ctrl+z");
    let persons = own.heard("ctrl+y", DOWN, Instant::now());
    assert_eq!(persons, Heard::Persons, "the person's own Y");
}

/// "[" is on the key of the 8 there: another name, the same key.
#[test]
fn a_shortcut_on_the_very_key_steps_aside_whatever_it_is_called() {
    for stay in [false, true] {
        let own = OwnKeys::new();
        let mut desk = X11::german(&own, true, &["ctrl+[", "ctrl+-"]);
        desk.stay = stay;
        desk.sends("ctrl+8");
        if stay {
            let key = AppendKey::sent_as("ctrl+8", KeyPlatform::Linux, false).expect("a key");
            assert_eq!(desk.heard, [("ctrl+[", Heard::OwnTaken(key))]);
        } else {
            assert_eq!((desk.heard, desk.app), (vec![], vec![17]));
        }
    }
}

/// The key goes by its place, where any shortcut may lie: each steps aside, and
/// one that hears it all the same knows it for DanyWhere's.
#[test]
fn on_a_keyboard_that_cannot_be_read_no_shortcut_takes_our_key_for_the_persons() {
    for stay in [false, true] {
        let own = OwnKeys::new();
        let mut desk = X11::german(&own, false, &["ctrl+y", "ctrl+f5"]);
        desk.stay = stay;
        desk.sends("ctrl+z");
        if stay {
            let key = AppendKey::sent_as("ctrl+z", KeyPlatform::Linux, false).expect("a key");
            assert_eq!(desk.heard, [("ctrl+y", Heard::OwnTaken(key))]);
        } else {
            assert_eq!((desk.heard, desk.app), (vec![], vec![52]));
        }
    }
}

/// The keys down, and whether they can be read.
struct Down(&'static [Key], bool);

impl crate::main_key::KeyState for Down {
    fn down(&self, key: Key) -> Option<bool> {
        self.1.then(|| self.0.contains(&key))
    }
}

/// What waits while the person holds `down` with shortcuts on Ctrl+Alt+Space
/// and F9: a text, an Enter, an F9.
fn waiting(
    down: Down,
    platform: KeyPlatform,
    implementation: KeyboardImplementation,
    modifier: bool,
) -> [bool; 3] {
    let held = MainKeyReleases::by_hand(Some(Arc::new(down)));
    if implementation == KeyboardImplementation::Tauri {
        held.registers("ctrl+alt+space");
        held.registers("f9");
    }
    let here = KeysHere::new(platform, implementation, None);
    let f9 = AppendKey::Other("f9".parse().unwrap());
    [Going::Text, Going::Key(AppendKey::Enter), Going::Key(f9)]
        .map(|going| held_down(&held, going, &here, || modifier))
}

/// One rule for everything DanyWhere sends: with Tauri's shortcuts under X11
/// it waits for any shortcut's key, elsewhere a key of ours for that very one.
#[test]
fn what_goes_out_waits_for_a_key_it_would_be_lost_to() {
    use KeyPlatform::{Linux, Macos, Windows};
    use KeyboardImplementation::{HandyKeys, Tauri};
    let space = || Down(&[Key::Space], true);
    assert_eq!(waiting(space(), Linux, Tauri, false), [true; 3]);
    for platform in [Macos, Windows] {
        assert_eq!(waiting(space(), platform, Tauri, false), [false; 3]);
        let f9 = Down(&[Key::F9], true);
        let waits = waiting(f9, platform, Tauri, true);
        assert_eq!(waits, [false, false, true], "{platform:?}: as it was");
    }
    for platform in [Linux, Macos, Windows] {
        let waits = waiting(
            Down(&[Key::Space, Key::F9], true),
            platform,
            HandyKeys,
            true,
        );
        assert_eq!(waits, [false; 3], "{platform:?}: no key of ours is there");
    }
    let other = || Down(&[Key::A], true);
    assert_eq!(waiting(other(), Linux, Tauri, false), [false; 3]);
    // A key of ours waits for the modifiers by itself, and not for ever.
    assert_eq!(waiting(other(), Linux, Tauri, true), [true, false, false]);
    let unread = Down(&[Key::Space], false);
    assert_eq!(waiting(unread, Linux, Tauri, false), [false; 3]);
}
