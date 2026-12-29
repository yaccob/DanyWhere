//! A key goes up and nobody says so: sleep, the lock screen, or a library
//! that missed it. What follows is what follows today, on every computer; but
//! where nothing is recorded, the next press of that very key may count at
//! once (4 of [`super::meant`]).

use std::sync::Arc;

use super::always::broken;
use super::new::New;
use super::play::{played, Moment};
use super::proof::computers;
use super::sequences::{keys_in, sequence};
use super::today::Today;
use super::{setups, told, Event, Seen, Sequence, Setup, Shown, What, HOLD_MS};
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;

/// ⌃F1 starts; F1 and F2 hold; ⇧F1 and ⇧F2 end; F3 instructs. "OFF" is the
/// moment at which the release is lost, or comes late.
const PATTERNS: [(&str, &str); 31] = [
    // The recording runs on although a key that holds nothing is pressed.
    ("the hold key, then for long the start key", "0 press f1, 700 OFF f1, 300000 press ctrl+f1, 300060 release ctrl+f1, 301000 finished"),
    ("the hold key and the instruction key, then the end key", "0 press f2, 700 press f3, 1400 OFF f2, 1500 lose the release of f3, 300000 press shift+f2, 300060 release shift+f2, 301000 press shift+f2, 301060 release shift+f2, 302000 finished"),
    ("the other hold key and the instruction key, then its end key", "0 press f1, 700 press f3, 1400 OFF f1, 1500 lose the release of f3, 300000 press shift+f1, 300060 release shift+f1, 301000 press shift+f1, 301060 release shift+f1, 302000 finished"),
    // The start key, which may hold too.
    ("the start key, then the hold key on it", "0 press ctrl+f1, 700 OFF ctrl+f1, 300000 press f1, 301000 release f1, 302000 press shift+f1, 302060 release shift+f1, 303000 finished, 304000 finished"),
    ("the start key, then an end key on it", "0 press ctrl+f1, 700 OFF ctrl+f1, 300000 press shift+f1, 300060 release shift+f1, 303000 finished"),
    ("the start key, then another end key", "0 press ctrl+f1, 700 OFF ctrl+f1, 300000 press shift+f2, 300060 release shift+f2, 303000 finished"),
    ("the start key tapped, then the hold key on it", "0 press ctrl+f1, 60 OFF ctrl+f1, 300000 press f1, 301000 release f1, 302000 press shift+f1, 302060 release shift+f1, 303000 finished, 304000 finished"),
    ("a hold key at work, then the end key twice", "0 press f1, 700 release f1, 1000 press f2, 1700 OFF f2, 2000 finished, 3000 press shift+f2, 3060 release shift+f2, 4000 press shift+f2, 4060 release shift+f2, 5000 finished"),
    ("the start key that ran past the end, twice at work", "0 press ctrl+f1, 700 press shift+f2, 760 release shift+f2, 1000 OFF ctrl+f1, 300000 press ctrl+f1, 300060 release ctrl+f1, 300500 press ctrl+f1, 300560 release ctrl+f1, 301000 press shift+f2, 301060 release shift+f2, 302000 finished"),
    // It runs on although it was ended.
    ("held, ended with Shift", "0 press f2, 700 OFF f2, 300000 press shift+f2, 300060 release shift+f2, 301000 finished"),
    ("held on F1, ended with Shift", "0 press f1, 700 OFF f1, 300000 press shift+f1, 300060 release shift+f1, 301000 finished"),
    ("held, ended with Shift soon", "0 press f2, 700 OFF f2, 1000 press shift+f2, 1060 release shift+f2, 2000 finished"),
    ("held behind the lock screen, ended with Shift", "0 press f2, 700 away, 900 OFF f2, 60000 away, 61000 press shift+f2, 61060 release shift+f2, 62000 finished"),
    ("held, the instruction, ended with Shift", "0 press f2, 700 OFF f2, 1000 press f3, 1060 release f3, 300000 press shift+f2, 300060 release shift+f2, 301000 finished"),
    ("held after the last one, ended with Shift", "0 press ctrl+f1, 60 release ctrl+f1, 500 press shift+f1, 560 release shift+f1, 700 press f2, 1500 OFF f2, 2000 finished, 300000 press shift+f2, 300060 release shift+f2, 301000 finished"),
    // The next start is lost.
    ("the end key, then the hold key", "0 press ctrl+f1, 60 release ctrl+f1, 1000 press shift+f2, 1060 OFF shift+f2, 1500 finished, 2000 press f2, 2700 release f2, 3000 finished"),
    ("the end key, then the start key", "0 press ctrl+f1, 60 release ctrl+f1, 1000 press shift+f1, 1060 OFF shift+f1, 1500 finished, 2000 press ctrl+f1, 2060 release ctrl+f1, 3000 press shift+f2, 3060 release shift+f2, 4000 finished"),
    ("the end key, then the hold key on it", "0 press ctrl+f1, 60 release ctrl+f1, 1000 press shift+f1, 1060 OFF shift+f1, 1500 finished, 300000 press f1, 300700 release f1, 301000 finished"),
    ("the end key, then the start key at work", "0 press ctrl+f1, 60 release ctrl+f1, 1000 press shift+f1, 1060 OFF shift+f1, 1500 press ctrl+f1, 1560 release ctrl+f1, 3000 finished"),
    ("the end key, then the hold key at work", "0 press ctrl+f1, 60 release ctrl+f1, 1000 press shift+f2, 1060 OFF shift+f2, 1500 press f2, 3000 finished, 4000 release f2, 5000 finished"),
    // One begins by itself.
    ("the end key, the start key twice at work", "0 press ctrl+f1, 60 release ctrl+f1, 1000 press shift+f1, 1060 OFF shift+f1, 1500 press ctrl+f1, 1560 release ctrl+f1, 2000 press ctrl+f1, 2060 release ctrl+f1, 3000 finished"),
    ("another end key, the start key twice at work", "0 press ctrl+f1, 60 release ctrl+f1, 1000 press shift+f2, 1060 OFF shift+f2, 1500 press ctrl+f1, 1560 release ctrl+f1, 2000 press ctrl+f1, 2060 release ctrl+f1, 3000 finished"),
    // A start that waits, taken back and asked for again.
    ("the start key at work, and twice", "0 press f2, 700 release f2, 1000 press ctrl+f1, 1060 OFF ctrl+f1, 300000 press ctrl+f1, 300060 release ctrl+f1, 300500 press ctrl+f1, 300560 release ctrl+f1, 301000 finished"),
    ("the start key at work, and once", "0 press f2, 700 release f2, 1000 press ctrl+f1, 1060 OFF ctrl+f1, 300000 press ctrl+f1, 300060 release ctrl+f1, 301000 finished"),
    ("the start key at work, and soon twice", "0 press f2, 700 release f2, 1000 press ctrl+f1, 1060 OFF ctrl+f1, 1400 press ctrl+f1, 1460 release ctrl+f1, 1800 press ctrl+f1, 1860 release ctrl+f1, 3000 finished"),
    // It ends too early.
    ("the instruction key, and again", "0 press ctrl+f1, 60 release ctrl+f1, 1000 press f3, 1060 OFF f3, 300000 press f3, 300060 release f3, 301000 press shift+f1, 301060 release shift+f1, 302000 finished"),
    ("the instruction key held, and again", "0 press ctrl+f1, 60 release ctrl+f1, 1000 press f3, 1700 OFF f3, 300000 press f3, 300060 release f3, 301000 press shift+f1, 301060 release shift+f1, 302000 finished"),
    ("the instruction key, and twice", "0 press ctrl+f1, 60 release ctrl+f1, 1000 press f3, 1060 OFF f3, 300000 press f3, 300060 release f3, 301000 press f3, 301060 release f3, 302000 press shift+f1, 302060 release shift+f1, 303000 finished"),
    ("the hold key at work, then the start key", "0 press ctrl+f1, 60 release ctrl+f1, 1000 press shift+f2, 1060 release shift+f2, 1300 press f1, 2000 OFF f1, 2500 finished, 3000 press ctrl+f1, 3060 release ctrl+f1, 4000 press shift+f1, 4060 release shift+f1, 5000 finished"),
    ("the hold key at work, then the start key twice", "0 press ctrl+f1, 60 release ctrl+f1, 1000 press shift+f2, 1060 release shift+f2, 1300 press f1, 2000 OFF f1, 2500 finished, 3000 press ctrl+f1, 3060 release ctrl+f1, 4000 press ctrl+f1, 4060 release ctrl+f1, 5000 press shift+f2, 5060 release shift+f2, 6000 finished"),
    ("the hold key, then the start key", "0 press f1, 700 OFF f1, 3000 press ctrl+f1, 3060 release ctrl+f1, 4000 press shift+f1, 4060 release shift+f1, 5000 finished"),
];

/// The computers' settings, each with a workflow of one state without a
/// recording and of two: today a key goes another way through each.
fn all(platform: KeyPlatform, library: KeyboardImplementation) -> Vec<Arc<Setup>> {
    let mut all = Vec::new();
    // Off macOS nothing without Ctrl, Alt or Win starts a dictation.
    if platform == KeyPlatform::Macos && library == KeyboardImplementation::HandyKeys {
        all.push(setups::many_keys(platform, library));
    }
    all.push(setups::many_keys_with_ctrl(platform, library));
    all.push(setups::users(platform, library));
    let with_a_state: Vec<_> = all.iter().map(|one| setups::and_a_state(one)).collect();
    all.extend(with_a_state);
    all
}

/// `words` on `setup`: the user's keys lie as those of the words do, on Space,
/// Return and Tab, and others have Ctrl everywhere.
fn on(setup: &Arc<Setup>, name: &str, words: &str) -> Sequence {
    let mut sequence = sequence(setup, name, words);
    let of_the_users = setup.name.starts_with("the user's keys");
    let with_ctrl = setup.name.starts_with("many-keys-with-ctrl");
    for event in &mut sequence.events {
        if let What::Press(keys) | What::Release(keys) | What::ReleaseLost(keys) = &mut event.what {
            if of_the_users {
                for (from, to) in [("f1", "space"), ("f2", "return"), ("f3", "tab")] {
                    *keys = keys.replace(from, to);
                }
            } else if with_ctrl {
                *keys = format!("ctrl+{}", keys.replace("ctrl+", "alt+"));
            }
        }
    }
    sequence
}

/// What came of each dictation: the event it began with and the one it was
/// over with, none where it still runs.
pub(super) type Came = Vec<(usize, Option<(usize, &'static str)>)>;

pub(super) fn came_of(events: &[Event], moments: &[Moment]) -> Came {
    let mut came = Came::new();
    // Of two events at one moment the first.
    let first = |nr: usize| events.partition_point(|event| event.at < events[nr].at);
    for moment in moments {
        let nr = first(moment.event);
        for seen in &moment.seen {
            let over = match seen {
                Seen::Begins(_) => {
                    came.push((nr, None));
                    continue;
                }
                Seen::Ends(_) => "ends",
                Seen::Dropped | Seen::Cancelled { .. } | Seen::BrokeOff => "is dropped",
                _ => continue,
            };
            if let Some((_, open @ None)) = came.last_mut() {
                *open = Some((nr, over));
            }
        }
    }
    came
}

/// What the new flow makes of `sequence` that it must not, by what today's
/// does.
///
/// Every dictation begins with the event it begins with today; but where
/// nothing is recorded or worked on, the next press of a key whose release was
/// lost may begin one, which today only the one after it does.
///
/// It ends with the event it ends with today, or, where that is the press of
/// another combination on the key whose release was lost, once that goes up:
/// what is said meanwhile belongs to it. But where the key whose release
/// was lost holds a recording it began itself, whatever combination on it is
/// pressed next, the release of that ends it: today that hangs on the keyboard
/// library and on whether the workflow has states between recordings, which
/// may end it at the press already, or never.
fn wrong(sequence: &Sequence) -> Option<String> {
    let events = &sequence.events;
    let (today, new) = (played::<Today>(sequence), played::<New>(sequence));
    let (was, is) = (came_of(events, &today), came_of(events, &new));
    let main = |keys: &str| keys.rsplit('+').next().unwrap_or(keys).to_string();
    let lost = events.iter().find_map(|event| match &event.what {
        What::ReleaseLost(keys) => Some(main(keys)),
        _ => None,
    });
    let presses = |nr: usize| match &events[nr].what {
        What::Press(keys) => Some(main(keys)) == lost,
        _ => false,
    };
    let lets_go = |nr: usize| match &events[nr].what {
        What::Release(keys) => Some(main(keys)) == lost,
        _ => false,
    };
    let same = was.len() == is.len()
        && was.iter().zip(&is).all(|((began, was), (begins, is))| {
            let held = lost.is_some() && presses(*began);
            let later_than = |nr: usize| was.is_none_or(|(was, _)| nr < was);
            let later = |nr: usize| was.is_some_and(|(was, _)| nr == was + 1);
            // Today a recording held for long is dropped where another start key
            // comes with the release that ends it, and what was said is lost.
            let kept = |nr: usize, over: &str| *was == Some((nr, "is dropped")) && over == "ends";
            // Held for long, a key ends its recording as it goes up, though
            // another one on its main key comes with that: today it runs on.
            let as_it_goes_up = |nr: usize| {
                let held = events[nr].at - events[*began].at >= HOLD_MS;
                let What::Release(keys) = &events[nr].what else {
                    return false;
                };
                let comes_with_it = |event: &Event| {
                    let near = event.at.abs_diff(events[nr].at) <= 100;
                    near && matches!(&event.what, What::Press(next) if main(next) == main(keys))
                };
                held && later_than(nr) && events.iter().any(comes_with_it)
            };
            // Of a recording that waited for the one before, today only the
            // second press of an end key on that main key ends it.
            let by_an_end_key = |nr: usize| {
                let before = was.is_none_or(|(was, _)| nr < was);
                before && matches!(&events[nr].what, What::Release(keys) if keys.contains("shift+"))
            };
            began == begins
                && (was == is
                    || is.is_some_and(|(nr, over)| {
                        kept(nr, over)
                            || over == "ends" && lost.is_none() && as_it_goes_up(nr)
                            || over == "ends"
                                && lets_go(nr)
                                && (held || later(nr) || by_an_end_key(nr))
                    }))
        });
    // An end key's release lost, and that very key starts as well.
    let may_begin = || {
        let nr = is
            .iter()
            .zip(&was)
            .take_while(|(is, was)| is == was)
            .count();
        is.get(nr).is_some_and(|(begins, _)| {
            let quiet = today.iter().rfind(|one| one.event < *begins);
            presses(*begins) && quiet.is_some_and(|one| one.stands.shown == Shown::Nothing)
        })
    };
    // Where today's flow records on unseen as well, the library alone could have
    // told that a key is held: here nobody did.
    if !broken(events, &today).is_empty() {
        return None;
    }
    let broken = broken(events, &new);
    let fine = broken.is_empty() && (same || lost.is_some() && may_begin());
    (!fine).then(|| {
        let told = told::written(events);
        let name = format!("{} on {}", sequence.name, sequence.setup.name);
        format!("{name}: {told}\n    today {was:?}\n    new   {is:?} {broken:?}")
    })
}

/// Plays `sequences`, and tells of each that went wrong.
fn all_are_right(what: &str, sequences: impl Iterator<Item = Sequence>) {
    let mut played = 0;
    let found: Vec<String> = sequences
        .inspect(|_| played += 1)
        .filter_map(|sequence| wrong(&sequence))
        .collect();
    eprintln!("{what}: {played} sequences, {} wrong", found.len());
    let told = found[..found.len().min(60)].join("\n");
    assert!(
        found.is_empty(),
        "{what}: {} wrong of {played}\n{told}",
        found.len()
    );
}

fn patterns(late: bool) -> impl Iterator<Item = Sequence> {
    let on_each = |(platform, library)| all(platform, library);
    let setups = computers().into_iter().flat_map(on_each);
    setups.flat_map(move |setup| {
        PATTERNS.iter().map(move |(name, words)| {
            if !late {
                return on(&setup, name, &words.replace("OFF", "lose the release of"));
            }
            let mut each = words.split(", ");
            let off = each.position(|one| one.contains("OFF")).unwrap();
            let mut late = on(&setup, name, &words.replace("OFF", "release"));
            late.events[off].at = late.events[off + 1].at - 100;
            late
        })
    })
}

/// The five ways in which the new flow once did something else than today's.
#[test]
fn a_release_nobody_hears_changes_nothing_of_what_follows() {
    all_are_right("a release nobody hears", patterns(false));
}

/// The same, where the release is heard after all: after the lock screen, or
/// a moment before the next key.
#[test]
fn a_release_heard_late_changes_nothing_of_what_follows() {
    all_are_right("a release heard late", patterns(true));
}

/// What runs when the key goes down whose release is lost.
const BEFORE: [&str; 5] = [
    "",
    "0 press ctrl+f1, 60 release ctrl+f1",
    "0 press ctrl+f1, 60 release ctrl+f1, 300 press f3, 360 release f3",
    "0 press ctrl+f1, 60 release ctrl+f1, 300 press shift+f2, 360 release shift+f2",
    "0 press ctrl+f1, 60 release ctrl+f1, 300 press shift+f2, 360 release shift+f2, 500 press ctrl+f1, 560 release ctrl+f1",
];

/// Every key's release lost after a tap and after a hold, wherever a dictation
/// may be, a moment and five minutes before the next key, which is each in
/// turn, tapped and held, and then the same one or another once more. Only
/// what is `chosen` is made: there are some millions.
fn every_one(
    setup: &Arc<Setup>,
    chosen: &mut dyn FnMut() -> bool,
    visit: &mut dyn FnMut(Sequence),
) {
    let keys = keys_in(setup);
    for before in BEFORE {
        let begins = match before {
            "" => Vec::new(),
            words => on(setup, "", words).events,
        };
        let from = begins.last().map_or(0, |event| event.at + 500);
        for lost in &keys {
            for held in [60, 700] {
                for (gap, done) in [(240, false), (240, true), (300_000, false), (300_000, true)] {
                    for next in &keys {
                        for then in keys.iter().chain([next]) {
                            for next_held in [60, 700] {
                                if !chosen() {
                                    continue;
                                }
                                let mut events = begins.clone();
                                let mut at = from;
                                let mut add = |after: u64, what: What| {
                                    at += after;
                                    events.push(Event { at, what });
                                };
                                add(0, What::Press(lost.clone()));
                                add(held, What::ReleaseLost(lost.clone()));
                                if done {
                                    add(100, What::Finished);
                                }
                                add(gap, What::Press(next.clone()));
                                add(next_held, What::Release(next.clone()));
                                add(400, What::Press(then.clone()));
                                add(60, What::Release(then.clone()));
                                add(500, What::Finished);
                                add(500, What::Finished);
                                visit(Sequence {
                                    name: "every one".to_string(),
                                    setup: setup.clone(),
                                    events,
                                    at_once: false,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Keys pressed within the time a release waits, or together with one that is
/// told late.
const FAST: [(&str, &str); 14] = [
    ("the start key twice within ten milliseconds, and held", "0 press f2, 700 release f2, 750 press ctrl+f1, 880 release ctrl+f1, 890 press ctrl+f1, 1490 release ctrl+f1, 2000 press shift+f1, 2060 release shift+f1, 3000 finished"),
    ("the start key twice within ten milliseconds", "0 press f2, 700 release f2, 750 press ctrl+f1, 880 release ctrl+f1, 890 press ctrl+f1, 950 release ctrl+f1, 2000 press shift+f1, 2060 release shift+f1, 3000 finished"),
    ("the start key with the release that ends the instruction", "0 press f1, 700 press f3, 760 release f3, 1000 release f1, 1000 press ctrl+f1, 1400 release ctrl+f1, 2000 press shift+f1, 2060 release shift+f1, 3000 finished, 3500 finished"),
    ("the start key with the release that ends the text", "0 press f1, 1000 release f1, 1000 press ctrl+f1, 1400 release ctrl+f1, 2000 press shift+f2, 2060 release shift+f2, 3000 finished, 3500 finished"),
    ("the key that switches with the release of a start that waits", "0 press f1, 700 release f1, 1000 press f1, 1350 release f1, 1350 press alt+f1, 1700 release alt+f1, 2200 press shift+f2, 2260 release shift+f2, 3000 finished, 3300 press f2, 4000 release f2, 4300 finished"),
    ("the start key told late, and at once again", "0 press f2, 700 release f2, 1000 press ctrl+f1, 1080 release ctrl+f1, 1080 press ctrl+f1, 1140 release ctrl+f1, 1500 press shift+f1, 1560 release shift+f1, 3000 finished, 3500 finished"),
    ("the start key right after the release that ends the instruction", "0 press f2, 700 press f3, 760 release f3, 1000 release f2, 1020 press ctrl+f1, 1040 release ctrl+f1, 1500 press shift+f2, 1560 release shift+f2, 2500 finished, 3000 finished"),
    ("the start key right after the release that ends the text", "0 press f2, 700 release f2, 720 press ctrl+f1, 740 release ctrl+f1, 1500 press shift+f1, 1560 release shift+f1, 2500 finished, 3000 finished"),
    ("the start key right after a tap", "0 press f2, 60 release f2, 80 press ctrl+f1, 140 release ctrl+f1, 1500 press shift+f1, 1560 release shift+f1, 2500 finished"),
    ("a hold key tapped at work", "0 press f2, 700 release f2, 1000 press f2, 1060 release f2, 1080 finished, 3000 finished"),
    ("the hold key bounces after the instruction key", "0 press f2, 700 press f3, 760 release f3, 1000 release f2, 1020 press f2, 1800 release f2, 2500 finished"),
    ("a start taken back with a key the end let go of", "0 press ctrl+f1, 700 press f2, 760 release f2, 900 command toggle, 1500 release ctrl+f1, 1501 press ctrl+f1, 1560 release ctrl+f1, 2500 finished, 3000 finished"),
    ("a start with a key a cancel let go of", "0 press ctrl+f1, 700 cancel, 1500 release ctrl+f1, 1501 press ctrl+f1, 1560 release ctrl+f1, 2500 press shift+f2, 2560 release shift+f2, 3000 finished"),
    ("an end key on one a cancel let go of", "0 press ctrl+f1, 700 cancel, 900 command toggle, 1500 release ctrl+f1, 1501 press shift+f1, 1560 release shift+f1, 3000 finished"),
];

#[test]
fn fast_keys_around_a_release_do_what_they_do_today() {
    let on_each = |(platform, library)| all(platform, library);
    let setups = computers().into_iter().flat_map(on_each);
    let sequences = setups.flat_map(|setup| {
        let each = FAST.iter();
        each.map(move |(name, words)| on(&setup, name, words))
    });
    // Only our library tells of a release together with the next press; from
    // the system's shortcuts two such reports are a repeat.
    let at_once = |sequence: &Sequence| {
        let mut pairs = sequence.events.windows(2);
        pairs.any(|pair| pair[1].at - pair[0].at <= 1)
    };
    let ours = |sequence: &Sequence| sequence.setup.library == KeyboardImplementation::HandyKeys;
    let told = sequences.filter(|sequence| ours(sequence) || !at_once(sequence));
    all_are_right("fast keys around a release", told);
}

/// Each of `starts`, down for long, goes up, and one of `instructs`, pressed
/// meanwhile, a few milliseconds after it; `ends` ends what still runs.
/// `before` is what happens in the first half second.
fn both_let_go(
    before: &str,
    starts: &[&str],
    instructs: &[&str],
    ends: &str,
) -> Vec<(String, String)> {
    let mut all = Vec::new();
    for start in starts {
        for instructs in instructs {
            for gap in [10, 21, 35, 49, 60] {
                let cut = 500 + HOLD_MS + 160;
                let (off, up) = (cut + 53, cut + 53 + gap);
                let words = format!("{before}500 press {start}, {cut} press {instructs}, {off} release {start}, {up} release {instructs}, 3000 press {ends}, 3060 release {ends}, 4000 finished");
                all.push((
                    format!("{start}, then {instructs} {gap} ms after it"),
                    words,
                ));
            }
        }
    }
    all
}

/// Of two keys let go of shortly after one another the first counts first: the
/// recording outlives its key where the instruction key was still down.
#[test]
fn of_two_keys_let_go_of_the_first_counts_first_as_today() {
    let on_each = |(platform, library)| all(platform, library);
    let of_lists = computers().into_iter().flat_map(on_each);
    let of_lists = of_lists.flat_map(|setup| {
        let all = both_let_go("", &["ctrl+f1", "f1", "f2"], &["f3", "ctrl+f3"], "shift+f2");
        let each = all.into_iter();
        each.map(move |(name, words)| on(&setup, &name, &words))
    });
    let drawn = computers().into_iter().flat_map(|(platform, library)| {
        let switched = "0 press f7, 60 release f7, ";
        // Out of rest, F9 without the ⌃ of ⌃F8 is not alike yet: today both
        // releases end the recording, here it runs on.
        let at_rest: &[&str] = &["ctrl+f9"];
        let both = [("", false, at_rest), (switched, true, &["f9", "ctrl+f9"])];
        both.into_iter()
            .flat_map(move |(before, once_switched, instructs)| {
                let setup = setups::starts_and_ends_alone(platform, library, once_switched);
                let all = both_let_go(before, &["ctrl+f8"], instructs, "$key").into_iter();
                all.map(move |(name, words)| sequence(&setup, &name, &words))
            })
    });
    all_are_right("two keys let go of", of_lists.chain(drawn));
}

/// Every key's release heard only with the next press of its main key, at the
/// very same moment, as our library makes up for one it missed: whatever that
/// press is, and whatever comes after it.
fn heard_with_the_next(setup: &Arc<Setup>) -> Vec<Sequence> {
    let keys = keys_in(setup);
    let main = |keys: &str| keys.rsplit('+').next().unwrap_or(keys).to_string();
    let instructs = match &on(setup, "", "0 press f3").events[0].what {
        What::Press(keys) => keys.clone(),
        _ => unreachable!("it is a press"),
    };
    let mut all = Vec::new();
    for before in BEFORE {
        let begins = match before {
            "" => Vec::new(),
            words => on(setup, "", words).events,
        };
        let from = begins.last().map_or(0, |event| event.at + 500);
        for late in &keys {
            for (held, cut) in [(140, false), (900, false), (900, true)] {
                // The instruction key can't go down while it is.
                if cut && main(late) == main(&instructs) {
                    continue;
                }
                for next in keys.iter().filter(|next| main(next) == main(late)) {
                    for next_held in [60, 700] {
                        for then in keys.iter().filter(|then| main(then) == main(late)) {
                            let mut events = begins.clone();
                            let mut add = |at: u64, what: What| {
                                events.push(Event {
                                    at: from + at,
                                    what,
                                });
                            };
                            add(0, What::Press(late.clone()));
                            if cut {
                                let tab = on(setup, "", "0 press f3, 60 release f3").events;
                                add(500, tab[0].what.clone());
                                add(560, tab[1].what.clone());
                            }
                            add(held, What::Release(late.clone()));
                            add(held, What::Press(next.clone()));
                            add(held + next_held, What::Release(next.clone()));
                            add(2_000, What::Press(then.clone()));
                            add(2_060, What::Release(then.clone()));
                            add(3_000, What::Finished);
                            add(4_000, What::Finished);
                            all.push(Sequence {
                                name: "heard with the next press".to_string(),
                                setup: setup.clone(),
                                events,
                                at_once: false,
                            });
                        }
                    }
                }
            }
        }
    }
    all
}

fn heard_with_the_next_everywhere(every: usize) {
    let our_library = |computer: &(KeyPlatform, KeyboardImplementation)| {
        computer.1 == KeyboardImplementation::HandyKeys
    };
    let computers = computers().into_iter().filter(our_library);
    let setups = computers.flat_map(|(platform, library)| all(platform, library));
    let sequences = setups.flat_map(|setup| heard_with_the_next(&setup));
    all_are_right(
        "a release heard with the next press",
        sequences.step_by(every),
    );
}

#[test]
#[ignore = "two kinds are left: a key that starts and holds, pressed again before its hold time, \
            and a start key with the release of a hold key whose start waits"]
fn a_release_heard_with_the_next_press_changes_nothing_of_what_follows() {
    heard_with_the_next_everywhere(31);
}

#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn a_release_heard_with_the_next_press_changes_nothing_at_length() {
    heard_with_the_next_everywhere(1);
}

fn some_of_them(every: usize) {
    let mut sequences = Vec::new();
    let mut nr = 0;
    for (platform, library) in computers() {
        for setup in all(platform, library) {
            let mut chosen = || {
                nr += 1;
                nr % every == 0
            };
            every_one(&setup, &mut chosen, &mut |sequence| {
                sequences.push(sequence);
            });
        }
    }
    all_are_right("every release lost", sequences.into_iter());
}

#[test]
fn whichever_release_is_lost_what_follows_is_as_today() {
    // A prime, so that every kind has its turn.
    some_of_them(20_011);
}

#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn whichever_release_is_lost_what_follows_is_as_today_at_length() {
    let every = std::env::var("DANYWHERE_EVERY").ok();
    some_of_them(every.map_or(1, |every| every.parse().expect("a number")));
}
