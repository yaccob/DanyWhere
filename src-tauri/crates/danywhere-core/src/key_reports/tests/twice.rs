//! The same key pressed twice quickly, and a key that slips or bounces
//! (`bounce`): what a release that ends a recording waits for, and any other.

use super::*;

/// The events of `given` where the release of ⌥Space, Space or F9 ends a
/// recording (`ends`) or not.
fn events_where(ends: bool, given: &[Report]) -> Vec<String> {
    let mut reports = KeyReports::new(LostRelease::StillHeld);
    let waits = if ends { Waits::Long } else { Waits::Short };
    reports.set_waits(["space", "f9"].map(|keys| (keys, waits)));
    for report in given {
        reports.report(report.clone());
    }
    let end = given.last().map_or(0, |report| report.at_ms) + 1_000;
    std::iter::from_fn(|| reports.next(end, |_| None))
        .map(|event| line(&event))
        .collect()
}

const TWICE: [&str; 4] = ["press", "release", "press", "release"];

fn kinds(events: &[String]) -> Vec<&str> {
    let kind = |event| str::split(event, ' ').nth(1).unwrap_or_default();
    events.iter().map(|event| kind(event)).collect()
}

#[test]
fn a_key_pressed_again_after_20_ms_counts_twice_unless_its_release_ends_something() {
    for gap in [15, 20, 40, 60, 100] {
        let again = [
            down(0, "space"),
            up(30, "space"),
            down(30 + gap, "space"),
            up(60 + gap, "space"),
        ];
        assert_eq!(kinds(&events_where(false, &again)), TWICE, "{gap} ms");
        let slipped = kinds(&events_where(true, &again)).len() == 2;
        assert_eq!(slipped, gap < 50, "{gap} ms where it ends a recording");
    }
}

#[test]
fn another_combination_on_the_key_is_a_press_of_its_own_once_the_key_was_up() {
    for ends in [false, true] {
        for gap in [5, 10, 15, 20, 40, 60, 100] {
            let next = [
                down(0, "alt+space"),
                up(30, "alt+space"),
                down(30 + gap, "space"),
                up(60 + gap, "space"),
            ];
            assert_eq!(
                events_where(ends, &next),
                [
                    "0 press alt+space".to_string(),
                    "30 release alt+space".to_string(),
                    format!("{} press space", 30 + gap),
                    format!("{} release space", 60 + gap),
                ],
                "{gap} ms, {ends}"
            );
        }
    }
}

/// ⌥ goes up first, and Space stays down for a while: its repeats come as
/// Space alone, as presses (Windows) or as releases and presses at once (X11).
#[test]
fn a_modifier_that_goes_up_presses_nothing_while_the_key_is_down() {
    for ends in [false, true] {
        for stays in [0, 10, 40, 100, 700] {
            for pairs in [false, true] {
                let mut given = vec![down(0, "alt+space")];
                for at in (31..30 + stays).step_by(30) {
                    given.extend(pairs.then(|| up(at, "space")));
                    given.push(down(at, "space"));
                }
                given.push(up(30 + stays, "space"));
                let release = format!("{} release alt+space", 30 + stays);
                assert_eq!(
                    events_where(ends, &given),
                    ["0 press alt+space".to_string(), release],
                    "{stays} ms, pairs {pairs}, {ends}"
                );
            }
        }
    }
}

#[test]
fn a_bounce_is_no_second_press_whatever_the_release_does() {
    for ends in [false, true] {
        for gap in [2, 5, 10] {
            let at_the_press = [
                down(0, "f9"),
                up(3, "f9"),
                down(3 + gap, "f9"),
                up(200, "f9"),
            ];
            let at_the_release = [
                down(0, "f9"),
                up(200, "f9"),
                down(200 + gap, "f9"),
                up(202 + gap, "f9"),
            ];
            for given in [at_the_press, at_the_release] {
                let events = events_where(ends, &given);
                assert_eq!(kinds(&events), ["press", "release"], "{gap} ms, {ends}");
            }
        }
    }
}

/// F9 goes up 30 ms after F1, whose release ends the recording, and counts with
/// that at the latest. What is reported of it only then counts by its own time,
/// too: pressed again within 15 ms it only bounced.
#[test]
fn a_bounce_reported_after_the_release_counted_with_the_end_is_no_press() {
    for (again, is_press) in [(1_044, false), (1_045, true)] {
        let mut reports = KeyReports::new(LostRelease::StillHeld);
        reports.comes_within(TAKEN_EVERY_MS);
        reports.set_waits([("f1", Waits::Long), ("f9", Waits::Short)]);
        for report in [
            down(0, "f1"),
            down(100, "f9"),
            up(1_000, "f1"),
            up(1_030, "f9"),
        ] {
            reports.report(report);
        }
        assert_eq!(take(&mut reports, 1_049, None).len(), 2, "{again}");
        let both = ["1030 release f9", "1000 release f1"];
        assert_eq!(take(&mut reports, 1_050, None), both, "{again}");
        reports.report(down(again, "f9"));
        let mut events = take(&mut reports, 1_054, None);
        reports.report(up(1_500, "f9"));
        events.extend(take(&mut reports, 2_000, None));
        let expected = match is_press {
            true => vec![format!("{again} press f9"), "1500 release f9".to_string()],
            false => Vec::new(),
        };
        assert_eq!(events, expected, "{again}");
        assert_eq!(reports.down(), Vec::<&str>::new(), "{again}");
    }
}

/// ⌃Space, whose release ends the recording, and ⇥ as fast hands move them.
#[test]
fn a_release_that_ends_a_recording_waits_whatever_another_key_does() {
    let mut reports = KeyReports::new(LostRelease::StillHeld);
    reports.set_waits([("ctrl+space", Waits::Long), ("tab", Waits::No)]);
    for report in [
        down(0, "ctrl+space"),
        up(400, "ctrl+space"),
        down(405, "tab"),
        up(420, "tab"),
        // The instruction key bounces as it goes up.
        down(425, "tab"),
        up(430, "tab"),
    ] {
        reports.report(report);
    }
    let events: Vec<String> = std::iter::from_fn(|| reports.next(1_000, |_| None))
        .map(|event| line(&event))
        .collect();
    assert_eq!(
        events,
        [
            "0 press ctrl+space",
            "405 press tab",
            "420 release tab",
            "400 release ctrl+space",
        ]
    );
}
