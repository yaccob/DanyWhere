//! What the reports of keys come to: each rule by itself, the ways the rules'
//! own cases play ([`rules`]), and at random against a second description of
//! the same rules ([`second`]).

use super::*;

mod by_chance;
mod fingers;
mod invented;
mod pressed_again;
mod rules;
mod second;
mod twice;

/// The hold time the workflow waits for in these tests, wherever it is.
const HOLD: u64 = 300;

fn report(at_ms: u64, keys: &str, what: What) -> Report {
    Report {
        keys: keys.to_string(),
        at_ms,
        what,
        own: false,
    }
}

fn pressed(at_ms: u64, keys: &str, repeat: Repeat) -> Report {
    let down = Down {
        repeat,
        held_back: false,
        hold_reported: false,
    };
    report(at_ms, keys, What::Down(down))
}

/// A press of which nothing says whether it is a repeat.
fn down(at_ms: u64, keys: &str) -> Report {
    pressed(at_ms, keys, Repeat::Unknown)
}

/// A press that is none for sure.
fn fresh(at_ms: u64, keys: &str) -> Report {
    pressed(at_ms, keys, Repeat::No)
}

/// A repeat the system marks.
fn repeat(at_ms: u64, keys: &str) -> Report {
    pressed(at_ms, keys, Repeat::Yes)
}

/// A press the library holds back, whose hold time it measures.
fn held_back(at_ms: u64, keys: &str) -> Report {
    let down = Down {
        repeat: Repeat::No,
        held_back: true,
        hold_reported: true,
    };
    report(at_ms, keys, What::Down(down))
}

fn up(at_ms: u64, keys: &str) -> Report {
    report(at_ms, keys, What::Up)
}

fn held(at_ms: u64, keys: &str) -> Report {
    report(at_ms, keys, What::Held)
}

fn unheard(at_ms: u64, keys: &str) -> Report {
    report(at_ms, keys, What::Unheard)
}

fn own(report: Report) -> Report {
    Report {
        own: true,
        ..report
    }
}

/// An event as a line: "300 hold space".
fn line(event: &KeyEvent) -> String {
    let on = match event.on {
        KeyOn::Press => "press",
        KeyOn::Hold => "hold",
        KeyOn::Release => "release",
        KeyOn::Again => "again",
    };
    let lost = if event.lost { " (lost)" } else { "" };
    format!("{} {on} {}{lost}", event.at_ms, event.keys)
}

/// Every event there is by `now`, where `hold` is waited for.
fn take(reports: &mut KeyReports, now: u64, hold: Option<u64>) -> Vec<String> {
    std::iter::from_fn(|| reports.next(now, |_| hold))
        .map(|event| line(&event))
        .collect()
}

/// The events of `given`, asked for whenever [`KeyReports::next_due`] says
/// so, each with the moment it came out.
fn in_time(lost_release: LostRelease, given: &[Report], until: u64) -> Vec<(u64, String)> {
    let mut reports = KeyReports::new(lost_release);
    let mut out = Vec::new();
    let mut given = given.iter().peekable();
    loop {
        let due = reports.next_due(|_| Some(HOLD));
        let next = given.peek().map(|report| report.at_ms);
        let now = match (due, next) {
            (Some(due), Some(next)) => due.min(next),
            (Some(now), None) | (None, Some(now)) => now,
            (None, None) => return out,
        };
        if now > until {
            return out;
        }
        while let Some(report) = given.next_if(|report| report.at_ms <= now) {
            reports.report(report.clone());
        }
        out.extend(
            take(&mut reports, now, Some(HOLD))
                .into_iter()
                .map(|line| (now, line)),
        );
    }
}

/// The events of `given`, all handed in at once and asked for at `until`.
fn all_at_once(lost_release: LostRelease, given: &[Report], until: u64) -> Vec<String> {
    let mut reports = KeyReports::new(lost_release);
    for report in given {
        reports.report(report.clone());
    }
    take(&mut reports, until, Some(HOLD))
}

/// The events of `given`, the same however late they are asked for.
fn events_with(lost_release: LostRelease, given: &[Report]) -> Vec<String> {
    let until = 100_000;
    let events: Vec<String> = in_time(lost_release, given, until)
        .into_iter()
        .map(|(_, line)| line)
        .collect();
    assert_eq!(
        events,
        all_at_once(lost_release, given, until),
        "asked late"
    );
    events
}

fn events(given: &[Report]) -> Vec<String> {
    events_with(LostRelease::ReleaseFirst, given)
}

#[test]
fn a_press_its_hold_time_and_its_release_are_told_once_each() {
    assert_eq!(
        events(&[down(0, "ctrl+space"), up(1000, "ctrl+space")]),
        [
            "0 press ctrl+space",
            "300 hold ctrl+space",
            "1000 release ctrl+space"
        ]
    );
    assert_eq!(
        events(&[down(0, "f9"), up(299, "f9")]),
        ["0 press f9", "299 release f9"]
    );
    // It passes at the very millisecond it reaches.
    assert_eq!(
        events(&[down(0, "f9"), up(300, "f9")]),
        ["0 press f9", "300 hold f9", "300 release f9"]
    );
}

#[test]
fn a_press_is_told_at_once_and_a_release_once_its_grace_is_over() {
    let told = in_time(
        LostRelease::ReleaseFirst,
        &[down(0, "f9"), up(100, "f9")],
        100_000,
    );
    assert_eq!(
        told,
        [
            (0, "0 press f9".to_string()),
            (150, "100 release f9".to_string())
        ]
    );
}

#[test]
fn a_combination_ends_with_its_main_key_whatever_its_modifiers_do() {
    // ⌃⇧Space, ⇧ goes up first: X11 repeats Space as ⌃Space from then on.
    assert_eq!(
        events(&[
            down(0, "ctrl+shift+space"),
            down(100, "ctrl+space"),
            down(130, "ctrl+space"),
            up(200, "ctrl+space"),
        ]),
        ["0 press ctrl+shift+space", "200 release ctrl+shift+space"]
    );
    // A modifier that goes up alone is no key that is down.
    assert_eq!(
        events(&[
            down(0, "ctrl+space"),
            up(100, "ctrl"),
            up(200, "ctrl+space")
        ]),
        ["0 press ctrl+space", "200 release ctrl+space"]
    );
}

#[test]
fn modifiers_alone_are_a_key_of_their_own_on_either_side() {
    assert_eq!(
        events(&[
            down(0, "ctrl_left"),
            down(50, "ctrl+space"),
            up(100, "ctrl_right"),
            up(200, "ctrl+space"),
        ]),
        [
            "0 press ctrl_left",
            "50 press ctrl+space",
            "100 release ctrl_left",
            "200 release ctrl+space"
        ]
    );
}

#[test]
fn a_release_the_system_reports_with_a_modifier_waits_for_the_main_key() {
    // macOS's own shortcuts: ⌃ goes up at 100, Space at 400.
    let mut reports = KeyReports::new(LostRelease::ReleaseFirst);
    reports.report(fresh(0, "ctrl+space"));
    reports.report(unheard(100, "ctrl+space"));
    assert_eq!(take(&mut reports, 100, None), ["0 press ctrl+space"]);
    assert_eq!(reports.to_read(), ["ctrl+space"]);
    assert_eq!(reports.next_due(|_| None), Some(100 + READ_EVERY_MS));
    // ⌃ pressed again while Space is still down: Space held on.
    reports.report(fresh(250, "ctrl+space"));
    assert_eq!(take(&mut reports, 250, None), Vec::<String>::new());
    reports.report(up(400, "ctrl+space"));
    // Heard, though it may still bounce: no more to read.
    assert_eq!(take(&mut reports, 400, None), Vec::<String>::new());
    assert_eq!(reports.to_read(), Vec::<&str>::new());
    reports.report(unheard(410, "ctrl+space"));
    assert_eq!(take(&mut reports, 410, None), Vec::<String>::new());
    assert_eq!(reports.to_read(), Vec::<&str>::new());
    assert_eq!(take(&mut reports, 450, None), ["400 release ctrl+space"]);
    assert_eq!(reports.to_read(), Vec::<&str>::new());
    assert_eq!(reports.next_due(|_| None), None);
}

/// ⌃Space holds a recording, and ⇧ is tapped meanwhile: the system reports
/// ⌃⇧Space down and up, and ⌃Space as it goes up itself. Where its release
/// ends nothing the first one of the two is as good as the other.
#[test]
fn another_combination_on_a_key_that_holds_a_recording_ends_nothing() {
    for (waits, up_at) in [(Waits::Long, 1_050), (Waits::Short, 615)] {
        let mut reports = KeyReports::new(LostRelease::StillHeld);
        reports.report(down(100, "ctrl+space"));
        assert_eq!(take(&mut reports, 100, None).len(), 1);
        reports.set_waits([("ctrl+space", waits)]);
        reports.report(down(500, "ctrl+shift+space"));
        reports.report(up(600, "ctrl+shift+space"));
        assert!(take(&mut reports, 610, None).is_empty(), "{waits:?}");
        if waits == Waits::Long {
            assert_eq!(reports.down(), ["ctrl+space"]);
            reports.report(up(1_000, "ctrl+space"));
        }
        assert!(take(&mut reports, up_at - 1, None).is_empty(), "{waits:?}");
        let released = take(&mut reports, up_at, None);
        assert_eq!(released.len(), 1, "{waits:?}: {released:?}");
        assert!(reports.down().is_empty(), "{waits:?}");
    }
}

#[test]
fn a_shortcut_registered_anew_while_its_key_is_down_reports_a_repeat() {
    // Unregistered at 100, registered again at 200: the library reports the
    // next repeat of the held key as a press, and then hears its release.
    assert_eq!(
        events(&[
            down(0, "f9"),
            unheard(100, "f9"),
            down(230, "f9"),
            up(260, "f9"),
        ]),
        ["0 press f9", "260 release f9"]
    );
}

#[test]
fn a_repeat_is_no_event_marked_or_not() {
    assert_eq!(
        events(&[
            down(0, "f9"),
            repeat(35, "f9"),
            down(70, "f9"),
            up(200, "f9"),
        ]),
        ["0 press f9", "200 release f9"]
    );
    // One that comes after the release is no press either.
    assert_eq!(
        events(&[
            down(0, "f9"),
            up(100, "f9"),
            repeat(180, "f9"),
            up(190, "f9"),
        ]),
        ["0 press f9", "100 release f9"]
    );
}

#[test]
fn a_key_that_bounces_or_repeats_as_releases_and_presses_is_one_press() {
    assert_eq!(
        events(&[
            down(0, "f9"),
            up(4, "f9"),
            down(9, "f9"),
            up(200, "f9"),
            fresh(206, "f9"),
            up(210, "f9"),
        ]),
        ["0 press f9", "210 release f9"]
    );
    // An X11 repeat: the hold time goes on counting from the press.
    assert_eq!(
        events(&[down(0, "f9"), up(290, "f9"), down(310, "f9"), up(500, "f9"),]),
        ["0 press f9", "300 hold f9", "500 release f9"]
    );
}

#[test]
fn the_same_key_twice_within_30_to_80_ms_is_two_presses_where_it_was_up_for_50() {
    assert_eq!(
        events(&[down(0, "f9"), up(10, "f9"), down(59, "f9"), up(80, "f9")]),
        ["0 press f9", "80 release f9"]
    );
    assert_eq!(
        events(&[down(0, "f9"), up(10, "f9"), down(60, "f9"), up(80, "f9")]),
        [
            "0 press f9",
            "10 release f9",
            "60 press f9",
            "80 release f9"
        ]
    );
}

#[test]
fn another_key_counts_right_after_a_press_and_settles_a_release() {
    // Today no key counts for 30 ms after a press, whichever it is.
    assert_eq!(
        events(&[
            down(0, "f9"),
            down(10, "f10"),
            up(100, "f9"),
            up(200, "f10")
        ]),
        [
            "0 press f9",
            "10 press f10",
            "100 release f9",
            "200 release f10"
        ]
    );
    let told = in_time(
        LostRelease::ReleaseFirst,
        &[down(0, "f9"), up(100, "f9"), down(120, "f10")],
        250,
    );
    assert_eq!(
        told,
        [
            (0, "0 press f9".to_string()),
            (120, "100 release f9".to_string()),
            (120, "120 press f10".to_string()),
        ]
    );
}

#[test]
fn a_bounce_after_another_key_settled_the_release_is_no_press() {
    assert_eq!(
        events(&[
            down(0, "f9"),
            up(5, "f9"),
            down(8, "f10"),
            down(12, "f9"),
            up(100, "f9"),
            up(200, "f10"),
        ]),
        [
            "0 press f9",
            "5 release f9",
            "8 press f10",
            "200 release f10"
        ]
    );
}

#[test]
fn two_keys_let_go_of_together_go_up_in_their_order() {
    assert_eq!(
        events(&[
            down(0, "f9"),
            down(100, "f10"),
            up(200, "f10"),
            up(210, "f9"),
        ]),
        [
            "0 press f9",
            "100 press f10",
            "200 release f10",
            "210 release f9"
        ]
    );
    // The first one only bounced: it stays down.
    assert_eq!(
        events(&[
            down(0, "f9"),
            down(100, "f10"),
            up(200, "f10"),
            up(210, "f9"),
            down(220, "f10"),
            up(290, "f10"),
        ]),
        [
            "0 press f9",
            "100 press f10",
            "210 release f9",
            "290 release f10"
        ]
    );
}

#[test]
fn hold_times_come_before_what_follows_them_the_earliest_first() {
    assert_eq!(
        events(&[
            down(0, "f9"),
            down(100, "f10"),
            down(500, "f11"),
            up(600, "f9"),
            up(650, "f10"),
            up(700, "f11"),
        ]),
        [
            "0 press f9",
            "100 press f10",
            "300 hold f9",
            "400 hold f10",
            "500 press f11",
            "600 release f9",
            "650 release f10",
            "700 release f11"
        ]
    );
}

#[test]
fn a_state_that_waits_for_the_hold_time_later_still_gets_it() {
    let mut reports = KeyReports::new(LostRelease::ReleaseFirst);
    reports.report(down(0, "f9"));
    reports.report(down(400, "f10"));
    assert_eq!(reports.next(400, |_| None).unwrap().at_ms, 0);
    assert_eq!(reports.next(400, |_| None).unwrap().at_ms, 400);
    // The press of F10 led to a state that waits for F9 held.
    let waits = |keys: &str| (keys == "f9").then_some(HOLD);
    let hold = reports.next(400, waits).unwrap();
    assert_eq!(line(&hold), "400 hold f9");
    // Once per press.
    assert_eq!(reports.next(9000, waits), None);
}

#[test]
fn a_hold_time_waits_for_a_release_before_it_to_be_settled() {
    let given = [
        down(0, "f9"),
        down(10, "f10"),
        up(295, "f9"),
        up(900, "f10"),
    ];
    assert_eq!(
        events(&given),
        [
            "0 press f9",
            "10 press f10",
            "295 release f9",
            "310 hold f10",
            "900 release f10"
        ]
    );
    let told = in_time(LostRelease::ReleaseFirst, &given, 345);
    assert_eq!(told.last().unwrap(), &(345, "310 hold f10".to_string()));
}

#[test]
fn of_one_moment_the_hold_time_comes_before_the_release_of_another_key() {
    // F9's release holds both up until 330.
    assert_eq!(
        events(&[
            down(0, "f10"),
            down(20, "f9"),
            down(30, "f11"),
            up(280, "f9"),
            up(300, "f11"),
            up(400, "f10"),
        ]),
        [
            "0 press f10",
            "20 press f9",
            "30 press f11",
            "280 release f9",
            "300 hold f10",
            "300 release f11",
            "400 release f10"
        ]
    );
}

#[test]
fn where_the_library_reports_the_hold_no_clock_counts() {
    assert_eq!(
        events(&[held_back(0, "space"), up(900, "space")]),
        ["0 press space", "900 release space"]
    );
    assert_eq!(
        events(&[
            held_back(0, "space"),
            held(280, "space"),
            held(290, "space"),
            up(900, "space"),
        ]),
        ["0 press space", "280 hold space", "900 release space"]
    );
    // While its holding back is paused it reports the hold with the press:
    // then the clock counts.
    let paused = Down {
        repeat: Repeat::No,
        held_back: true,
        hold_reported: false,
    };
    assert_eq!(
        events(&[
            report(0, "space", What::Down(paused)),
            held(0, "space"),
            up(900, "space"),
        ]),
        ["0 press space", "300 hold space", "900 release space"]
    );
}

#[test]
fn a_key_held_back_goes_up_without_waiting_and_presses_again_at_once() {
    let told = in_time(
        LostRelease::ReleaseFirst,
        &[
            held_back(0, "space"),
            up(15, "space"),
            held_back(25, "space"),
            up(40, "space"),
        ],
        1000,
    );
    assert_eq!(
        told,
        [
            (0, "0 press space".to_string()),
            (15, "15 release space".to_string()),
            (25, "25 press space".to_string()),
            (40, "40 release space".to_string()),
        ]
    );
}

#[test]
fn what_a_held_back_key_does_settles_a_release_before_it() {
    let told = in_time(
        LostRelease::ReleaseFirst,
        &[
            down(0, "f9"),
            held_back(80, "space"),
            up(100, "f9"),
            up(120, "space"),
        ],
        1000,
    );
    assert_eq!(told[2], (120, "100 release f9".to_string()));
    assert_eq!(told[3], (120, "120 release space".to_string()));
}

#[test]
fn a_lost_release_comes_first_and_then_the_press() {
    assert_eq!(
        events(&[fresh(0, "f9"), fresh(1000, "f9"), up(1100, "f9")]),
        [
            "0 press f9",
            "300 hold f9",
            "1000 release f9 (lost)",
            "1000 press f9",
            "1100 release f9"
        ]
    );
    // Another combination on the same main key is the same key.
    assert_eq!(
        events(&[
            fresh(0, "ctrl+space"),
            fresh(200, "space"),
            up(290, "space")
        ]),
        [
            "0 press ctrl+space",
            "200 release ctrl+space (lost)",
            "200 press space",
            "290 release space"
        ]
    );
}

#[test]
fn a_key_whose_release_was_lost_can_count_as_still_held() {
    // As dictating always did: the recording goes on, and what is said while
    // the key is held again is in it.
    let given = [
        fresh(0, "f9"),
        fresh(1000, "f9"),
        up(2000, "f9"),
        fresh(3000, "f9"),
        up(3100, "f9"),
    ];
    assert_eq!(
        events_with(LostRelease::StillHeld, &given),
        [
            "0 press f9",
            "300 hold f9",
            "2000 release f9",
            "3000 press f9",
            "3100 release f9"
        ]
    );
}

#[test]
fn what_a_lost_release_means_may_change_with_the_state() {
    let mut reports = KeyReports::new(LostRelease::StillHeld);
    for at in [0, 1000] {
        reports.report(fresh(at, "f9"));
    }
    assert_eq!(take(&mut reports, 1000, None), ["0 press f9"]);
    reports.set_lost_release(LostRelease::ReleaseFirst);
    reports.report(fresh(2000, "f9"));
    assert_eq!(
        take(&mut reports, 2000, None),
        ["2000 release f9 (lost)", "2000 press f9"]
    );
}

#[test]
fn a_release_is_lost_while_another_key_is_held() {
    let given = [
        fresh(0, "f9"),
        fresh(100, "f10"),
        fresh(200, "f10"),
        up(260, "f10"),
        up(290, "f9"),
    ];
    assert_eq!(
        events(&given),
        [
            "0 press f9",
            "100 press f10",
            "200 release f10 (lost)",
            "200 press f10",
            "260 release f10",
            "290 release f9"
        ]
    );
}

#[test]
fn a_key_let_go_of_is_up_until_its_next_press() {
    let mut reports = KeyReports::new(LostRelease::ReleaseFirst);
    reports.report(down(0, "f9"));
    reports.report(down(10, "f10"));
    assert_eq!(take(&mut reports, 100, Some(HOLD)).len(), 2);
    reports.let_go("f9");
    // Its repeats and its release go nowhere, its hold time doesn't pass, and
    // it stays registered while a finger is on it.
    reports.report(down(200, "f9"));
    reports.report(repeat(230, "f9"));
    assert_eq!(take(&mut reports, 320, Some(HOLD)), ["310 hold f10"]);
    assert_eq!(reports.down(), ["f9", "f10"]);
    reports.let_go_all();
    reports.report(up(400, "f9"));
    reports.report(up(410, "f10"));
    assert_eq!(take(&mut reports, 500, Some(HOLD)), Vec::<String>::new());
    assert_eq!(reports.down(), Vec::<&str>::new());
    reports.report(down(600, "f9"));
    assert_eq!(take(&mut reports, 600, Some(HOLD)), ["600 press f9"]);
}

#[test]
fn a_key_let_go_of_whose_release_is_lost_presses_without_one() {
    for lost_release in [LostRelease::StillHeld, LostRelease::ReleaseFirst] {
        let mut reports = KeyReports::new(lost_release);
        reports.report(fresh(0, "f9"));
        take(&mut reports, 0, None);
        reports.let_go_all();
        reports.report(fresh(500, "f9"));
        assert_eq!(take(&mut reports, 500, None), ["500 press f9"]);
    }
}

#[test]
fn a_key_let_go_of_while_its_release_waits_still_bounces() {
    let mut reports = KeyReports::new(LostRelease::ReleaseFirst);
    reports.report(down(0, "f9"));
    reports.report(up(100, "f9"));
    assert_eq!(take(&mut reports, 100, None), ["0 press f9"]);
    reports.let_go_all();
    reports.report(down(110, "f9"));
    reports.report(up(200, "f9"));
    assert_eq!(take(&mut reports, 1000, None), Vec::<String>::new());
    assert_eq!(reports.next_due(|_| None), None);
}

#[test]
fn a_key_danywhere_sends_itself_is_no_event() {
    assert_eq!(
        events(&[
            down(0, "return"),
            own(fresh(100, "return")),
            own(up(105, "return")),
            own(fresh(120, "f9")),
            own(up(125, "f9")),
            up(250, "return"),
        ]),
        ["0 press return", "250 release return"]
    );
}

#[test]
fn what_is_no_combination_and_what_nothing_pressed_come_to_nothing() {
    assert_eq!(
        events(&[
            down(0, "banana"),
            up(10, "f9"),
            held(20, "f9"),
            unheard(30, "f9"),
        ]),
        Vec::<String>::new()
    );
}

#[test]
fn a_moment_never_lies_before_the_one_told_last() {
    // Two ways to listen stamp their reports by different clocks.
    assert_eq!(
        events(&[down(100, "f9"), up(90, "f9")]),
        ["100 press f9", "100 release f9"]
    );
    let mut reports = KeyReports::new(LostRelease::ReleaseFirst);
    reports.report(down(0, "f9"));
    assert_eq!(take(&mut reports, 310, Some(HOLD)).len(), 2);
    reports.report(up(290, "f9"));
    assert_eq!(take(&mut reports, 400, Some(HOLD)), ["300 release f9"]);
}
