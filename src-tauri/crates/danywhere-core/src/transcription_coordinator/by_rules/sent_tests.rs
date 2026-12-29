//! What of a recording goes to a server, and what of it becomes text, where
//! it is cut to its instruction around the hold time of the key that began
//! it. Played with the user's keys on every system with every keyboard
//! library, each of the two that may decide at a desk of its own ([`Both`]),
//! and counted in milliseconds of audio from the words the app is told
//! ([`Word`]).
//!
//! The cut itself sends the text before it, whoever decides: the flow has it
//! transcribed at once and ends the live preview
//! (`dictation_flow::instruction::begin`), whatever was held back until then.
//! What is told of held-back audio afterwards
//! ([`EffectRunner::server_audio_may_go`]), at once by the rules and at the
//! hold time by the coordinator, finds nothing to send any more.

use super::told::Word;
use super::*;

/// One recording, from its start to its end, in ms on the desk's clock.
#[derive(Debug, Clone, Default, PartialEq)]
struct Take {
    from: u64,
    /// When what was held back went, or at once: with the start, or, where
    /// that was secret, as it showed.
    went: Option<u64>,
    /// When it was cut to its instruction.
    cut: Option<u64>,
    to: u64,
    end: End,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum End {
    /// It becomes text.
    Text,
    /// A key let go of, or tapped, dropped it.
    Dropped,
    /// A person dropped it: Escape, the cross.
    Cancelled,
    #[default]
    Runs,
}

impl Take {
    /// Ms of audio a server got at most: all that becomes text; else the text
    /// before the cut, or, uncut, everything once nothing was held back.
    fn at_the_server(&self) -> u64 {
        match (self.end, self.cut) {
            (End::Text, _) => self.to - self.from,
            (_, Some(cut)) => cut - self.from,
            (_, None) if self.went.is_some() => self.to - self.from,
            _ => 0,
        }
    }

    /// Whether it went before its key was held long enough.
    fn went_early(&self) -> bool {
        self.went.is_some_and(|went| went < self.from + HOLD)
    }

    /// Ms that become the text and the instruction.
    fn becomes_text(&self) -> (u64, u64) {
        if self.end != End::Text {
            return (0, 0);
        }
        let cut = self.cut.unwrap_or(self.to);
        (cut - self.from, self.to - cut)
    }
}

/// The recordings `words` tell of.
fn takes(words: &[(u64, Word)]) -> Vec<Take> {
    let mut takes: Vec<Take> = Vec::new();
    let mut held_back = false;
    for (ms, word) in words {
        let running = takes.last_mut().filter(|take| take.end == End::Runs);
        match (word, running) {
            (Word::HoldBack(held), _) => held_back = *held,
            (Word::MayGo, Some(take)) => take.went = take.went.or(Some(*ms)),
            (Word::Does(what), running) => match (what.as_str(), running) {
                ("start_instruction", Some(take)) => take.cut = Some(*ms),
                ("reveal_recording", Some(take)) => take.went = Some(*ms),
                (what, Some(take)) => {
                    let end = match what {
                        "discard_recording" => End::Dropped,
                        "cancel the recording" => End::Cancelled,
                        what if what.starts_with("stop_recording") => End::Text,
                        _ => continue,
                    };
                    (take.end, take.to) = (end, *ms);
                }
                ("start_recording" | "start_secret" | "start_instruction", None) => {
                    let at_once = what != "start_secret" && !held_back;
                    takes.push(Take {
                        from: *ms,
                        went: at_once.then_some(*ms),
                        cut: (what == "start_instruction").then_some(*ms),
                        ..Take::default()
                    });
                }
                _ => {}
            },
            _ => {}
        }
    }
    takes
}

/// What a hand does, each at its moment.
type Plays = Vec<(u64, Does)>;

/// How long [`Both::happens`] lets pass before it does `does`.
fn before(does: &Does) -> u64 {
    match does {
        Does::Escape => 40,
        Does::Cancel | Does::Switch => 60,
        _ => 0,
    }
}

const HOLD: u64 = super::super::today::HOLD_MS;

/// Where the cut falls, and where the key that began the recording goes up.
const CUTS: [u64; 6] = [70, 100, 180, HOLD - 10, HOLD - 1, HOLD + 10];
const RELEASES: [u64; 11] = [
    80,
    150,
    HOLD - 50,
    HOLD - 10,
    HOLD - 1,
    HOLD,
    HOLD + 1,
    HOLD + 20,
    HOLD + 50,
    HOLD + 51,
    HOLD + 200,
];

/// Every way to cut around the hold time of `held`, or not, with `cuts`.
fn ways(held: &str, cuts: &str) -> Vec<Plays> {
    let down = |keys: &str| Does::Press(keys.to_string());
    let up = |keys: &str| Does::Release(keys.to_string());
    let mut ways: Vec<Plays> = Vec::new();
    for release in RELEASES {
        ways.push(vec![(0, down(held)), (release, up(held))]);
        for cut in CUTS {
            let begins = [(0, down(held)), (cut, down(cuts))];
            let ends = |cut_up: u64| [(release, up(held)), (cut_up, up(cuts))];
            let mut way = |more: &[(u64, Does)]| {
                let mut way = [&begins[..], more].concat();
                way.sort_by_key(|(at, _)| *at);
                ways.push(way);
            };
            let late = release.max(cut) + 200;
            // The instruction's key held, and tapped.
            way(&ends(late));
            way(&ends(cut + 30));
            // Tapped twice: the second press takes nothing back.
            let again = [(cut + 60, down(cuts)), (cut + 90, up(cuts))];
            way(&[&ends(cut + 30)[..], &again].concat());
            // Given up right after the cut, by Escape or the cross.
            for after in [1, 40, 120, 260] {
                way(&[&ends(late)[..], &[(cut + after, Does::Escape)]].concat());
                way(&[&ends(cut + 30)[..], &[(cut + after, Does::Cancel)]].concat());
            }
            // Another application comes to the front around the cut.
            for at in [cut - 5, cut + 1, cut + 40] {
                way(&[&ends(late)[..], &[(at, Does::Switch)]].concat());
                way(&[&ends(cut + 30)[..], &[(at, Does::Switch)]].concat());
            }
        }
    }
    ways
}

/// What came of the ways at one desk.
#[derive(Default)]
struct Counted {
    played: usize,
    recordings: usize,
    cut: usize,
    /// By what it is, how often, and the first way.
    found: BTreeMap<&'static str, (usize, String)>,
}

impl Counted {
    fn finds(&mut self, what: &'static str, way: &Plays, how: String) {
        let steps = |way: &Plays| {
            let steps = way.iter().map(|(at, does)| format!("{at} {does:?}"));
            steps.collect::<Vec<_>>().join(", ")
        };
        let entry = self.found.entry(what);
        entry
            .or_insert_with(|| (0, format!("{}\n      {how}", steps(way))))
            .0 += 1;
    }

    /// Plays `way` at both desks, and ends what still runs.
    fn plays(&mut self, start: &Both, way: &Plays) {
        let mut both = start.clone();
        let begins = both.old.now + 50;
        for (at, does) in way {
            both.each(|desk| desk.until((begins + at).saturating_sub(before(does))));
            both.does(does);
        }
        both.each(|desk| desk.until(desk.now + 1_000));
        both.each(|desk| {
            for _ in 0..2 {
                if desk.records() {
                    desk.tap("return");
                    desk.until(desk.now + 500);
                }
            }
            if desk.records() {
                desk.command(Command::Finish { end: None });
            }
            desk.until(desk.now + 5_000);
        });
        self.played += 1;
        let (old, new) = (takes(&both.old.words()), takes(&both.new.words()));
        let how = || format!("today {old:?}\n      new {new:?}");
        self.recordings += new.len();
        self.cut += new.iter().filter(|take| take.cut.is_some()).count();
        if old.iter().chain(&new).any(|take| take.end == End::Runs) {
            self.finds("a recording never ends", way, how());
        }
        if old.len() != new.len() {
            self.finds("other recordings than today", way, how());
        }
        for (old, new) in old.iter().zip(&new) {
            let dropped = matches!(new.end, End::Dropped | End::Cancelled);
            if dropped && new.at_the_server() > old.at_the_server() && new.went_early() {
                self.finds(SENT, way, how());
            }
            if new.end == End::Dropped && new.went.is_some() {
                self.finds("let go, and dropped by a key all the same", way, how());
            }
            match (old.end, new.end) {
                (End::Dropped, End::Text) => self.finds("today a key drops it", way, how()),
                (End::Text, End::Dropped) => self.finds(MISSING, way, how()),
                (old, new) if old != new => self.finds("ends otherwise", way, how()),
                _ if old.becomes_text() != new.becomes_text() => {
                    let switches = way.iter().any(|(_, does)| *does == Does::Switch);
                    let what = match switches {
                        true => "other audio in the text, another app in front",
                        false => "other audio in the text",
                    };
                    self.finds(what, way, how());
                }
                _ => {}
            }
        }
    }
}

/// What was dropped had gone to a server, though today it had not.
const SENT: &str = "dropped, and more of it at a server than today";
/// What becomes text today is dropped.
const MISSING: &str = "dropped, though it becomes text today";

/// The keys that begin a recording at `desk`, each with what cuts it: the
/// instruction key as the system reports it with that one's modifiers down,
/// and alone.
fn keys(desk: &Desk) -> Vec<(String, String)> {
    let mut keys = Vec::new();
    for held in keys_of(desk) {
        let mut tries = Both::at(desk, KEYS_ALONE);
        tries.does(&Does::Press(held.clone()));
        if !tries.new.records() && !tries.old.records() {
            continue;
        }
        keys.push((held.clone(), "tab".to_string()));
        if let Some((modifiers, _)) = held.rsplit_once('+') {
            keys.push((held.clone(), format!("{modifiers}+tab")));
        }
    }
    keys
}

/// Of all the ways only every so manieth is played, other ones for each key;
/// `DANYWHERE_ONE_OF` says how many, `1` plays them all, for hours.
const ONE_OF: usize = 241;

/// The user's keys, and another profile whose keys are the factory's, which
/// takes the user's instruction key not.
fn start(desk: &Desk) -> Both {
    let mut start = Both::at(desk, KEYS_ALONE);
    // Both decide here; what the rules would reckon beside the coordinator
    // takes as long again.
    start.old.reported.beside = Beside::new(false);
    start.each(|desk| {
        desk.fast = true;
        desk.shared.app().front_cuts = true;
    });
    // Both workflows are worked out once, not for every way anew.
    start.does(&Does::Switch);
    start.does(&Does::Switch);
    start
}

/// Nothing that is dropped has gone to a server where today it hadn't, and
/// nothing is dropped that becomes text today.
#[test]
fn a_cut_around_the_hold_time_sends_nothing_dropped_and_loses_nothing() {
    let one_of = std::env::var("DANYWHERE_ONE_OF").ok();
    let one_of = one_of.and_then(|one_of| one_of.parse().ok());
    let one_of: usize = one_of.unwrap_or(ONE_OF);
    let what = "cut around the hold time";
    let differ = on_each(what, the_user_s_and_the_factory_s, |desk, found| {
        let mut counted = Counted::default();
        let start = start(desk);
        for (nr, (held, cuts)) in keys(desk).iter().enumerate() {
            let ways = ways(held, cuts).into_iter();
            for way in ways.skip(nr % one_of).step_by(one_of) {
                counted.plays(&start, &way);
            }
        }
        assert!(counted.recordings > 0, "nothing was recorded");
        // Linux registers no key for a recording alone.
        let linux = desk.shared.app().platform == KeyPlatform::Linux;
        assert_eq!(counted.cut == 0, linux, "{} cut", counted.cut);
        found.sequences = counted.played;
        let mut told = format!("{} cut", counted.cut);
        for (what, (times, first)) in &counted.found {
            told += &format!("\n  {times} x {what}:\n      {first}");
        }
        for what in [SENT, MISSING] {
            if let Some((times, _)) = counted.found.get(what) {
                found.differ.insert(told.clone(), (*times, Vec::new()));
            }
        }
        println!("{:?}: {told}", desk.shared.app().machine());
    });
    assert_eq!(differ, 0);
}

/// A key let go of before its hold time is a tap also where another one, which
/// does nothing, goes up a moment later: another application came to the
/// front whose profile takes the instruction key not, so the app cuts nothing.
#[test]
#[ignore = "a known fault: by the rules the recording goes to a server and becomes text"]
fn a_tap_stays_one_beside_an_instruction_key_that_cuts_nothing() {
    let down = |keys: &str| Does::Press(keys.to_string());
    let up = |keys: &str| Does::Release(keys.to_string());
    let way = vec![
        (0, down("ctrl+return")),
        (200, Does::Switch),
        (270, down("tab")),
        (280, up("ctrl+return")),
        (310, up("tab")),
    ];
    let differ = on_each("a tap", the_user_s_and_the_factory_s, |desk, found| {
        let mut counted = Counted::default();
        counted.plays(&start(desk), &way);
        found.sequences = counted.played;
        for (what, (times, first)) in counted.found {
            found
                .differ
                .insert(format!("{what}: {first}"), (times, Vec::new()));
        }
    });
    assert_eq!(differ, 0);
}
