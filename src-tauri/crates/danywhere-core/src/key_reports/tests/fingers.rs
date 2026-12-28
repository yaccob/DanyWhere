//! Fingers at random on three keys, reported as each system reports them, and
//! a workflow at random that answers each event. What the fingers did is known
//! here, so it is all there is to compare with; no rule is told again.

use super::by_chance::{end_of, reports_at_random, runs, smallest, Numbers, EVERY_WAY, KEYS};
use super::*;

/// How a system reports a key that is held.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Repeats {
    /// Releases and presses in pairs, up to 49 ms apart, at once where a modifier
    /// changed (X11).
    Pairs,
    /// Presses, unmarked (Windows, macOS).
    Presses,
    /// Presses, marked (macOS).
    Marked,
    /// None (a library that leaves them out).
    None,
}

/// Each key with the combinations its repeats may come as once a modifier
/// went up or was added.
const FINGERS: [(&str, &str); 3] = [
    ("ctrl+shift+space", "ctrl+space"),
    ("f9", "shift+f9"),
    ("alt_right", "alt_left"),
];

/// What three fingers do for some seconds, and what the system reports of it:
/// a key is up for 50 ms at least, the last one pressed repeats.
fn fingers_at_random(numbers: &mut Numbers, repeats: Repeats) -> (Vec<Report>, Vec<String>) {
    let mut given: Vec<Report> = Vec::new();
    let mut did: Vec<String> = Vec::new();
    let mut since = [None::<u64>; 3];
    let mut up_at = [None::<u64>; 3];
    let mut last = None;
    let mut now = 0;
    for _ in 0..3 + numbers.below(10) {
        let next = now + [1, 7, 30, 50, 120, 299, 300, 900][numbers.below(8) as usize];
        if let Some(index) = last {
            repeat_until(&mut given, numbers, repeats, FINGERS[index], now, next);
        }
        now = next;
        let index = numbers.below(3) as usize;
        let name = FINGERS[index].0;
        if let Some(pressed) = since[index] {
            // A finger is on a key for 30 ms at least.
            if now < pressed + 30 {
                continue;
            }
            // The main key goes up last, or together with a modifier.
            let keys = [name, FINGERS[index].1][numbers.below(2) as usize];
            given.push(up(now, keys));
            did.push(format!("{now} release {name}"));
            since[index] = None;
            up_at[index] = Some(now);
            last = last.filter(|repeats| *repeats != index);
        } else if up_at[index].is_none_or(|at| now >= at + GRACE_MS) {
            given.push(match repeats {
                Repeats::None => fresh(now, name),
                _ => down(now, name),
            });
            did.push(format!("{now} press {name}"));
            since[index] = Some(now);
            last = Some(index);
        }
    }
    for (index, since) in since.iter().enumerate() {
        if since.is_some() {
            now += 60;
            given.push(up(now, FINGERS[index].0));
            did.push(format!("{now} release {}", FINGERS[index].0));
        }
    }
    (given, did)
}

/// The repeats of a key that is held between `from` and `to`.
fn repeat_until(
    given: &mut Vec<Report>,
    numbers: &mut Numbers,
    repeats: Repeats,
    keys: (&str, &str),
    from: u64,
    to: u64,
) {
    let mut at = from + 31;
    while at + GRACE_MS < to {
        let pressed = keys.0;
        let keys = [keys.0, keys.1][numbers.below(2) as usize];
        match repeats {
            Repeats::Pairs => {
                given.push(up(at, keys));
                // One that comes as another combination comes at once.
                let gaps = match keys == pressed || !keys.contains('+') {
                    true => [0, 1, 4, 45, 49],
                    false => [0, 0, 1, 1, 2],
                };
                at += gaps[numbers.below(5) as usize];
                given.push(down(at, keys));
            }
            Repeats::Presses => given.push(down(at, keys)),
            Repeats::Marked => given.push(repeat(at, keys)),
            Repeats::None => {}
        }
        at += 1 + numbers.below(60);
    }
}

#[test]
fn the_workflow_hears_what_the_fingers_did_on_every_system() {
    let mut numbers = Numbers(0x0808);
    let mut presses = 0;
    for _ in 0..runs() {
        for repeats in [
            Repeats::Pairs,
            Repeats::Presses,
            Repeats::Marked,
            Repeats::None,
        ] {
            let (given, did) = fingers_at_random(&mut numbers, repeats);
            for lost_release in EVERY_WAY {
                let mut heard = events_with(lost_release, &given);
                heard.retain(|event| !event.contains(" hold "));
                assert!(
                    heard == did,
                    "{repeats:?} {given:#?}\ndid   {did:?}\nheard {heard:?}"
                );
            }
            presses += did.len() / 2;
        }
    }
    assert!(presses > 4 * runs(), "the fingers pressed keys: {presses}");
}

/// A workflow at random that answers each event with another state: what a
/// lost release means there, which keys it waits for and which it lets go of.
/// What it does depends on the event alone, never on when it hears of it.
struct Answers {
    seed: u64,
    waits: [Option<u64>; 3],
}

impl Answers {
    fn hold_of(&self, keys: &str) -> Option<u64> {
        let index = KEYS.iter().position(|key| *key == keys)?;
        self.waits[index]
    }

    fn take(&mut self, event: &KeyEvent, reports: &mut KeyReports) {
        let mut numbers = Numbers(self.seed ^ (event.at_ms + 1) << 8 ^ event.keys.len() as u64);
        for _ in 0..3 {
            numbers.below(2);
        }
        reports.set_lost_release(EVERY_WAY[numbers.below(2) as usize]);
        for waits in &mut self.waits {
            *waits = [None, Some(100), Some(300)][numbers.below(3) as usize];
        }
        match numbers.below(6) {
            0 => reports.let_go_all(),
            1 => reports.let_go(KEYS[numbers.below(3) as usize]),
            _ => {}
        }
    }
}

/// The events of `given` answered by the workflow of `seed`, asked for at
/// every moment `asks` names besides those that are due.
fn answered_at(seed: u64, given: &[Report], late: bool) -> Vec<String> {
    let mut reports = KeyReports::new(LostRelease::ReleaseFirst);
    let mut answers = Answers {
        seed,
        waits: [Some(300); 3],
    };
    let mut out = Vec::new();
    let mut given = given.iter().peekable();
    let end = end_of(&given.clone().cloned().collect::<Vec<_>>());
    loop {
        let due = reports.next_due(|keys| answers.hold_of(keys));
        let next = given.peek().map(|report| report.at_ms);
        let now = match late {
            true => end,
            false => due.into_iter().chain(next).min().unwrap_or(end),
        };
        while let Some(report) = given.next_if(|report| report.at_ms <= now) {
            reports.report(report.clone());
        }
        while let Some(event) = reports.next(now, |keys| answers.hold_of(keys)) {
            answers.take(&event, &mut reports);
            out.push(line(&event));
        }
        if now >= end || (next.is_none() && due.is_none()) {
            return out;
        }
    }
}

#[test]
fn a_workflow_that_answers_hears_the_same_however_late_it_asks() {
    let mut numbers = Numbers(0x0809);
    let mut told = 0;
    for _ in 0..runs() {
        let given = reports_at_random(&mut numbers);
        let seed = numbers.below(1 << 30);
        let differs =
            |given: &[Report]| answered_at(seed, given, false) != answered_at(seed, given, true);
        if differs(&given) {
            let given = smallest(given, differs);
            panic!(
                "{given:#?}\nin time {:?}\nlate    {:?}",
                answered_at(seed, &given, false),
                answered_at(seed, &given, true)
            );
        }
        told += answered_at(seed, &given, false).len();
    }
    assert!(told > 2 * runs(), "the reports come to something: {told}");
}

/// Reports whose stamps, and a clock that itself, jump: every key is up soon
/// after the last finger, by the clock there is then.
#[test]
fn no_jump_of_the_clock_keeps_a_key_down() {
    let mut numbers = Numbers(0x080A);
    for _ in 0..runs() {
        let given = reports_at_random(&mut numbers);
        let mut reports = KeyReports::new(EVERY_WAY[numbers.below(2) as usize]);
        let mut clock = 5_000_000;
        let mut before = 0;
        for report in given {
            clock += report.at_ms - before;
            before = report.at_ms;
            // Sleep, or a clock set right.
            match numbers.below(8) {
                0 => clock += 3_600_000,
                1 => clock -= clock.min(4_000_000),
                _ => {}
            }
            let stamped = match numbers.below(8) {
                0 => clock + 3_600_000,
                1 => clock.saturating_sub(3_600_000),
                _ => clock,
            };
            reports.report(Report {
                at_ms: stamped,
                ..report
            });
            while let Some(event) = reports.next(clock, |_| Some(HOLD)) {
                assert!(event.at_ms <= clock, "{event:?} at {clock}");
            }
        }
        for keys in KEYS {
            reports.report(up(clock, keys));
        }
        while reports.next(clock + GRACE_MS, |_| Some(HOLD)).is_some() {}
        assert_eq!(reports.down(), Vec::<&str>::new());
        assert_eq!(reports.next_due(|_| Some(HOLD)), None);
    }
}
