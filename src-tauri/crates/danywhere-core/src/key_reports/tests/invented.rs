//! Ways thought up by somebody who didn't write the module: what each system
//! reports of a finger, keys that cross, and a workflow that lets go of keys
//! or changes its state exactly while a release or a hold time is due.

use super::*;

const NOTHING: Vec<String> = Vec::new();

/// Takes the events by `now` one at a time, as a workflow does, which may
/// answer each before the next one is asked for.
fn answered(
    reports: &mut KeyReports,
    now: u64,
    mut answer: impl FnMut(&KeyEvent, &mut KeyReports),
) -> Vec<String> {
    let mut out = Vec::new();
    while let Some(event) = reports.next(now, |_| Some(HOLD)) {
        answer(&event, reports);
        out.push(line(&event));
    }
    out
}

/// The end of a recording changes what a lost release means, and the press
/// that is waiting behind that end is judged by the state after it.
#[test]
fn a_press_is_judged_by_the_state_the_release_before_it_led_to() {
    let mut reports = KeyReports::new(LostRelease::StillHeld);
    // The release of F10 was lost; F9 records until it is let go of.
    for given in [fresh(0, "f10"), fresh(100, "f9")] {
        reports.report(given);
    }
    take(&mut reports, 500, Some(HOLD));
    reports.report(up(1000, "f9"));
    assert_eq!(take(&mut reports, 1000, Some(HOLD)), NOTHING);
    reports.report(fresh(1020, "f10"));
    let heard = answered(&mut reports, 1020, |event, reports| {
        if event.on == KeyOn::Release && event.keys == "f9" {
            reports.set_lost_release(LostRelease::ReleaseFirst);
        }
    });
    assert_eq!(
        heard,
        [
            "1000 release f9",
            "1020 release f10 (lost)",
            "1020 press f10"
        ]
    );
}

/// Two releases a third key made count; the first one's event lets go of
/// every key.
#[test]
fn a_key_let_go_of_with_its_release_settled_still_bounces() {
    let mut reports = KeyReports::new(LostRelease::ReleaseFirst);
    for given in [
        down(0, "f9"),
        down(1, "f10"),
        up(2, "f10"),
        up(3, "f9"),
        down(8, "f11"),
        down(12, "f9"),
        up(14, "f9"),
    ] {
        reports.report(given);
    }
    let heard = answered(&mut reports, 20, |event, reports| {
        if event.on == KeyOn::Release {
            reports.let_go_all();
        }
    });
    assert_eq!(
        heard,
        ["0 press f9", "1 press f10", "2 release f10", "8 press f11"]
    );
}

/// The finger stays on after a press that only bounced: the system's repeats
/// of it are no press either.
#[test]
fn the_repeats_after_a_bounce_are_no_press() {
    assert_eq!(
        events(&[
            down(0, "f9"),
            up(5, "f9"),
            down(8, "f10"),
            down(12, "f9"),
            up(100, "f10"),
            down(512, "f9"),
            down(545, "f9"),
            up(600, "f9"),
            down(700, "f9"),
            up(800, "f9"),
        ]),
        [
            "0 press f9",
            "5 release f9",
            "8 press f10",
            "100 release f10",
            "700 press f9",
            "800 release f9"
        ]
    );
}

/// The 30 ms go on counting from the press, not from its bounce.
#[test]
fn a_press_after_the_quiet_of_the_first_one_counts_though_it_bounced() {
    assert_eq!(
        events(&[
            down(0, "f9"),
            up(5, "f9"),
            down(8, "f10"),
            down(12, "f9"),
            fresh(35, "f9"),
            up(100, "f9"),
            up(200, "f10"),
        ]),
        [
            "0 press f9",
            "5 release f9",
            "8 press f10",
            "35 press f9",
            "100 release f9",
            "200 release f10"
        ]
    );
}

/// A library that no longer hears the key doesn't measure its hold time
/// either: without the clock a key held for seconds would end as a tap.
#[test]
fn the_clock_counts_where_the_library_stops_hearing_a_held_key() {
    assert_eq!(
        events(&[
            held_back(0, "space"),
            unheard(100, "space"),
            up(3000, "space")
        ]),
        ["0 press space", "300 hold space", "3000 release space"]
    );
    // It passed before: once per press.
    assert_eq!(
        events(&[
            held_back(0, "space"),
            held(280, "space"),
            unheard(290, "space"),
            up(3000, "space"),
        ]),
        ["0 press space", "280 hold space", "3000 release space"]
    );
}

/// Its shortcut stays registered while a key is down, so somebody has to be
/// told to look again once it is up.
#[test]
fn a_key_let_go_of_that_goes_up_is_not_down_for_ever() {
    let mut reports = KeyReports::new(LostRelease::ReleaseFirst);
    reports.report(down(0, "f9"));
    take(&mut reports, 0, Some(HOLD));
    reports.let_go_all();
    reports.report(up(1000, "f9"));
    assert_eq!(take(&mut reports, 1000, Some(HOLD)), NOTHING);
    assert_eq!(reports.next_due(|_| Some(HOLD)), Some(1050));
    assert_eq!(take(&mut reports, 1050, Some(HOLD)), NOTHING);
    assert_eq!(reports.down(), Vec::<&str>::new());
    assert_eq!(reports.next_due(|_| Some(HOLD)), None);
}

/// One report stamped an hour ahead must not keep the next ones waiting for
/// that hour.
#[test]
fn a_report_from_the_future_counts_now() {
    const HOUR: u64 = 3_600_000;
    let mut reports = KeyReports::new(LostRelease::ReleaseFirst);
    reports.report(down(0, "f9"));
    take(&mut reports, 0, None);
    reports.report(up(HOUR, "f9"));
    assert_eq!(take(&mut reports, 100, None), NOTHING);
    assert_eq!(reports.next_due(|_| None), Some(150));
    assert_eq!(take(&mut reports, 150, None), ["100 release f9"]);
    reports.report(down(200, "f9"));
    reports.report(up(260, "f9"));
    assert_eq!(
        take(&mut reports, 310, None),
        ["200 press f9", "260 release f9"]
    );
}

/// The clock itself goes back an hour: what is under way keeps its length.
#[test]
fn a_clock_that_goes_back_keeps_no_key_down() {
    const HOUR: u64 = 3_600_000;
    let mut reports = KeyReports::new(LostRelease::ReleaseFirst);
    reports.report(down(HOUR, "f9"));
    assert_eq!(take(&mut reports, HOUR + 100, Some(HOLD)).len(), 1);
    // 100 ms of its hold time were over by then.
    assert_eq!(take(&mut reports, 1000, Some(HOLD)), NOTHING);
    assert_eq!(reports.next_due(|_| Some(HOLD)), Some(1200));
    assert_eq!(take(&mut reports, 1200, Some(HOLD)), ["1200 hold f9"]);
    reports.report(up(1500, "f9"));
    assert_eq!(take(&mut reports, 1500, Some(HOLD)), NOTHING);
    assert_eq!(take(&mut reports, 1550, Some(HOLD)), ["1500 release f9"]);
    // Nor does the quiet after a press last for that hour.
    reports.report(down(HOUR, "f9"));
    reports.report(up(HOUR + 10, "f9"));
    assert_eq!(take(&mut reports, HOUR + 60, None).len(), 2);
    reports.report(down(3000, "f9"));
    assert_eq!(take(&mut reports, 3000, None), ["3000 press f9"]);
}
