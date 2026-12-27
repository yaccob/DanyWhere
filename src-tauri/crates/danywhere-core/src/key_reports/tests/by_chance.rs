//! Reports at random, on three keys, against [`super::second`], and what
//! always holds of the events whatever was reported.

use super::*;

/// xorshift64*: the same numbers on every system and every run.
pub(super) struct Numbers(pub(super) u64);

impl Numbers {
    pub(super) fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) % n
    }
}

pub(super) const EVERY_WAY: [LostRelease; 2] = [LostRelease::StillHeld, LostRelease::ReleaseFirst];

pub(super) const KEYS: [&str; 3] = ["f9", "ctrl+space", "alt_left"];

/// How many runs each test here plays: more with
/// `DANYWHERE_KEY_REPORTS_RUNS=200000`.
pub(super) fn runs() -> usize {
    let asked = std::env::var("DANYWHERE_KEY_REPORTS_RUNS").ok();
    asked.and_then(|runs| runs.parse().ok()).unwrap_or(3000)
}

/// The gaps between two reports: around every limit there is.
const GAPS: [u64; 16] = [
    0, 1, 5, 10, 20, 29, 30, 31, 49, 50, 51, 80, 249, 300, 301, 700,
];

/// Up to a dozen reports, as fingers and faulty systems make them.
pub(super) fn reports_at_random(numbers: &mut Numbers) -> Vec<Report> {
    let mut at = 0;
    // The library that holds keys back does so for the last key alone.
    let holds_back = numbers.below(2) == 0;
    (0..2 + numbers.below(11))
        .map(|_| {
            at += GAPS[numbers.below(GAPS.len() as u64) as usize];
            let index = numbers.below(KEYS.len() as u64) as usize;
            let held_back = holds_back && index == 2;
            let repeat = match numbers.below(5) {
                0 => Repeat::Yes,
                1 | 2 => Repeat::No,
                _ => Repeat::Unknown,
            };
            let what = match numbers.below(16) {
                0 => What::Unheard,
                1 => What::Held,
                2..=8 => What::Up,
                _ => What::Down(Down {
                    repeat,
                    held_back,
                    hold_reported: held_back && numbers.below(4) > 0,
                }),
            };
            Report {
                own: numbers.below(20) == 0,
                ..report(at, KEYS[index], what)
            }
        })
        .collect()
}

/// Without the reports `given` can do without, `differs` staying true: the
/// smallest case of what was found.
pub(super) fn smallest(mut given: Vec<Report>, differs: impl Fn(&[Report]) -> bool) -> Vec<Report> {
    let mut index = 0;
    while index < given.len() {
        let mut fewer = given.clone();
        fewer.remove(index);
        if differs(&fewer) {
            given = fewer;
            index = 0;
        } else {
            index += 1;
        }
    }
    given
}

pub(super) fn end_of(given: &[Report]) -> u64 {
    given.last().map_or(0, |report| report.at_ms) + 2 * HOLD
}

#[test]
fn reports_at_random_come_to_what_the_second_description_says() {
    let mut numbers = Numbers(0x0801);
    let mut told = 0;
    for _ in 0..runs() {
        let given = reports_at_random(&mut numbers);
        for lost_release in EVERY_WAY {
            let second = |given: &[Report]| second::told(lost_release, &KEYS, given, end_of(given));
            let first = |given: &[Report]| -> Vec<String> {
                let asked = in_time(lost_release, given, end_of(given));
                asked.into_iter().map(|(_, line)| line).collect()
            };
            let late = |given: &[Report]| all_at_once(lost_release, given, end_of(given));
            let differs =
                |given: &[Report]| first(given) != second(given) || late(given) != second(given);
            if differs(&given) {
                let given = smallest(given, differs);
                panic!(
                    "{lost_release:?} {given:#?}\nin time {:?}\nlate    {:?}\nsecond  {:?}",
                    first(&given),
                    late(&given),
                    second(&given)
                );
            }
            told += first(&given).len();
        }
    }
    assert!(told > 5 * runs(), "the reports come to something: {told}");
}

#[test]
fn every_press_has_one_release_and_time_never_goes_back() {
    let mut numbers = Numbers(0x0802);
    let mut let_go = 0;
    for _ in 0..runs() {
        let lost_release = EVERY_WAY[numbers.below(2) as usize];
        let mut given = reports_at_random(&mut numbers);
        // In the end every finger is lifted, and heard to be.
        let end = given.last().unwrap().at_ms + 100;
        given.extend(KEYS.map(|keys| up(end, keys)));
        let mut reports = KeyReports::new(lost_release);
        let mut down: Vec<(String, bool)> = Vec::new();
        let mut last = 0;
        for report in &given {
            reports.report(report.clone());
            let now = report.at_ms;
            // Sometimes nobody asks, as behind a busy thread.
            if numbers.below(3) == 0 {
                continue;
            }
            while let Some(event) = reports.next(now, |_| Some(HOLD)) {
                follow(&mut down, &mut last, &event, &given);
            }
            if numbers.below(12) == 0 {
                reports.let_go_all();
                let_go += down.len();
                down.clear();
            }
        }
        while let Some(event) = reports.next(end + 1000, |_| Some(HOLD)) {
            follow(&mut down, &mut last, &event, &given);
        }
        assert!(down.is_empty(), "{down:?} never went up: {given:#?}");
        assert_eq!(reports.down(), Vec::<&str>::new(), "{given:#?}");
        assert_eq!(reports.next_due(|_| Some(HOLD)), None, "{given:#?}");
    }
    assert!(let_go > runs() / 20, "keys were let go of: {let_go}");
}

/// Takes `event` as a workflow does: a key is pressed only while it is up,
/// held once, and released only while it is down.
fn follow(down: &mut Vec<(String, bool)>, last: &mut u64, event: &KeyEvent, given: &[Report]) {
    assert!(event.at_ms >= *last, "{event:?} after {last}: {given:#?}");
    *last = event.at_ms;
    let index = down.iter().position(|(keys, _)| *keys == event.keys);
    match (event.on, index) {
        (KeyOn::Press, None) => down.push((event.keys.clone(), false)),
        (KeyOn::Hold, Some(index)) if !down[index].1 => down[index].1 = true,
        (KeyOn::Release, Some(index)) => {
            down.remove(index);
        }
        _ => panic!("{event:?} with {down:?} down: {given:#?}"),
    }
}
