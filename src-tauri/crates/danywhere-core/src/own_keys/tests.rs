use super::*;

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
    assert_eq!(own.not_sent(true), Tell::WithoutOverlay);
    assert!(!own.overlay_free(true), "not while a recording has it");
    assert!(own.overlay_free(false), "once the overlay is free");
    assert!(!own.overlay_free(false), "once");
}

#[test]
fn a_notice_raised_without_a_recording_takes_the_overlay_at_once() {
    let own = OwnKeys::new();
    assert_eq!(own.not_sent(false), Tell::OnOverlay);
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

#[test]
fn only_dotool_and_ydotool_go_through_an_input_device() {
    assert!(KeyWay::Dotool.through_input_device());
    assert!(KeyWay::Ydotool.through_input_device());
    assert!(!KeyWay::Wtype.through_input_device());
    assert!(!KeyWay::Xdotool.through_input_device());
    assert!(!KeyWay::Enigo.through_input_device());
}
