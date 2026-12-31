//! The next dictation right after one, while the release that ends that one
//! still waits for a bounce: the order in which the fingers did it counts. On
//! the app's whole way with the run by the rules deciding, where a key is heard
//! only once a pass of the shortcuts has registered it, with every keyboard
//! library by the rules of every system.

use super::super::workflow_proof::{library_name, system_name, LIBRARIES, SYSTEMS};
use super::super::workflow_states::{drawn_on_the_page as edited, SWITCH};
use super::*;
use crate::workflow::Step;

/// A tap of it starts a recording, and its next release ends it.
const TAP: &str = "ctrl+f7";
/// Holds a recording that shows from its press on.
const HOLD: &str = "ctrl+f8";
/// Holds one that begins secretly.
const SECRET: &str = "ctrl+f10";
/// Its release ends what a tap of [`TAP`] started; it starts nothing.
const END: &str = "ctrl+f6";
/// The user's, held.
const USER_S: &str = "ctrl+space";
/// Ends what that one holds, and holds a recording of its own at rest.
const RETURN: &str = "return";

/// How long a pass of the shortcuts takes: with the 50 ms before it, the 61 to
/// 73 ms measured in the app.
const PASS_MS: u64 = 15;
/// How long after the release the next key goes down.
const GAPS: [u64; 4] = [0, 20, 50, 100];
/// When the system repeats a key that is held, and how often.
const REPEATS_AFTER_MS: u64 = 400;
const REPEATS_EVERY_MS: u64 = 40;

/// Drawn on the page, an end as `end` is one.
fn workflow(end: &Exit) -> Vec<Edit> {
    let at = |number: u32| Target::New(number - 1);
    let ends = |from: Target, keys: &str| Edit::AddExit {
        from,
        on: On::Release,
        keys: Some(keys.to_string()),
        ms: None,
        to: REST_,
        steps: end.steps.clone(),
        like: None,
    };
    let starts =
        |keys: &str, to: Target, does: Action| doing(exit(REST_, On::Press, keys, to), &[does]);
    vec![
        starts(TAP, at(1), Action::StartRecording),
        exit(at(1), On::Release, TAP, at(2)),
        exit(at(2), On::Press, TAP, at(3)),
        ends(at(3), TAP),
        exit(at(2), On::Press, END, at(4)),
        ends(at(4), END),
        starts(HOLD, at(5), Action::StartRecording),
        ends(at(5), HOLD),
        starts(SECRET, at(6), Action::StartSecret),
        doing(
            exit(at(6), On::Time, SECRET, at(7)),
            &[Action::RevealRecording],
        ),
        Edit::AddExit {
            from: at(6),
            on: On::Release,
            keys: Some(SECRET.to_string()),
            ms: None,
            to: REST_,
            steps: vec![
                Step::of(Action::DiscardRecording),
                Step::with_key(Action::PassKey, SECRET),
            ],
            like: None,
        },
        ends(at(7), SECRET),
    ]
}

/// The gaps in which `next` begins a dictation: at once, unless it ends the
/// one before as long as that isn't over.
fn gaps(next: &str) -> &'static [u64] {
    match next {
        RETURN => &GAPS[2..],
        _ => &GAPS,
    }
}

/// The first dictation, just before the release of the key that ends it: that
/// key, down for so long.
fn about_to_end(desk: &Desk, by: &str, down_ms: u64) -> Desk {
    let mut desk = desk.clone();
    if [HOLD, SECRET, USER_S].contains(&by) {
        desk.press_after(100, by);
        desk.until(desk.now + 600);
    } else {
        desk.press_after(100, TAP);
        desk.release_after(80, TAP);
        desk.press_after(400, by);
        desk.until(desk.now + down_ms);
    }
    assert!(desk.records(), "{by}");
    desk.did();
    desk
}

/// `keys` stay down until `until`, repeated as the system does.
fn held_until(desk: &mut Desk, keys: &str, pressed: u64, until: u64) {
    let mut at = pressed + REPEATS_AFTER_MS;
    while at < until {
        if at >= desk.now {
            desk.until(at);
            desk.comes_again(keys);
        }
        at += REPEATS_EVERY_MS;
    }
    desk.until(until);
}

/// How many recordings began and how many ended with their text since asked
/// last.
fn came(desk: &mut Desk) -> (usize, usize) {
    let did = desk.did();
    let count = |what: &str| did.iter().filter(|did| did.starts_with(what)).count();
    let starts = count("start_recording") + count("start_secret");
    (starts, count("stop_recording"))
}

/// Runs `check` for every key that ends and every one that starts, and says
/// every case that went wrong.
fn each(check: impl Fn(&Desk, &str, &str) -> Vec<String>) {
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let factory_s = factory(platform, library);
            let drawn = workflow(&known(&factory_s, platform).end);
            let drawn = edited(&factory_s, DEFAULT_PROFILE_ID, drawn, platform);
            let user_s = the_user_s(factory_s, platform);
            // The user's hold keys end a recording as well, and Return types.
            let types = (platform, library) == (KeyPlatform::Macos, LIBRARIES[0]);
            let mut user_s_starts = vec!["ctrl+return"];
            user_s_starts.extend(types.then_some(RETURN));
            // Linux registers no key that a recording alone has.
            let mut ends = vec![TAP, HOLD, SECRET];
            ends.extend((platform != KeyPlatform::Linux).then_some(END));
            let both = [
                (drawn, ends, vec![TAP, HOLD, SECRET]),
                (user_s, vec![USER_S], user_s_starts),
            ];
            for (settings, ends, starts) in both {
                let desk = Desk::new(&settings, platform, library).by_rules();
                desk.shared.app().pass_takes_ms = PASS_MS;
                for by in &ends {
                    for next in starts.iter().filter(|next| *next != by) {
                        let name = format!(
                            "{} with {}, {next} after {by}",
                            system_name(platform),
                            library_name(library)
                        );
                        let found = check(&desk, by, next).into_iter();
                        wrong.extend(found.map(|found| format!("{name}: {found}")));
                    }
                }
            }
        }
    }
    wrong.iter().for_each(|wrong| println!("{wrong}"));
    assert_eq!(wrong.len(), 0, "went wrong");
}

/// What went wrong from the press of `next`, `pressed`, on, which began a
/// dictation: it ends with its release where it holds one.
fn ends_as_it_should(desk: &mut Desk, next: &str, pressed: u64) -> Result<(), String> {
    held_until(desk, next, pressed, pressed + 700);
    if !desk.records() {
        return Err("it is over while its key is held".to_string());
    }
    desk.release_after(0, next);
    desk.until(desk.now + 100);
    if next == TAP {
        if !desk.records() {
            return Err("a tap ends it".to_string());
        }
        desk.press_after(200, TAP);
        desk.release_after(80, TAP);
        desk.until(desk.now + 100);
    }
    has_ended(desk)
}

/// Exactly one ended, and none began.
fn has_ended(desk: &mut Desk) -> Result<(), String> {
    match (desk.records(), came(desk)) {
        (false, (0, 1)) => Ok(()),
        (true, _) => Err("its release ends nothing".to_string()),
        (_, came) => Err(format!("{came:?} began and ended")),
    }
}

/// The next dictation begins with the press of its key, however soon that
/// follows the release that ends the one before, and ends as ever.
#[test]
fn a_key_pressed_after_the_release_that_ends_starts_at_once() {
    each(|desk, by, next| {
        let ends = about_to_end(desk, by, 200);
        let after = |gap: u64| {
            let mut desk = ends.clone();
            desk.release_after(0, by);
            desk.press_after(gap, next);
            let pressed = desk.now;
            match came(&mut desk) {
                (1, 1) => ends_as_it_should(&mut desk, next, pressed),
                came => Err(format!("{came:?} began and ended at the press")),
            }
        };
        let wrong = |gap: u64| after(gap).err().map(|err| format!("{gap} ms: {err}"));
        gaps(next).iter().filter_map(|gap| wrong(*gap)).collect()
    });
}

/// Pressed before that release and held on, it begins nothing, whatever the
/// system repeats, and its next press does.
#[test]
fn a_key_pressed_before_the_release_that_ends_starts_nothing() {
    each(|desk, by, next| {
        let before = |gap: u64| {
            let mut desk = about_to_end(desk, by, 200 - gap);
            desk.press_after(0, next);
            let pressed = desk.now;
            desk.release_after(gap, by);
            held_until(&mut desk, next, pressed, pressed + 1_000);
            desk.release_after(0, next);
            desk.until(desk.now + 100);
            match came(&mut desk) {
                (0, 1) if !desk.records() => {}
                came => return Err(format!("{came:?} began and ended while it was down")),
            }
            desk.press_after(300, next);
            let pressed = desk.now;
            match came(&mut desk) {
                (1, 0) => ends_as_it_should(&mut desk, next, pressed),
                _ => Err("its next press starts none".to_string()),
            }
        };
        let wrong = |gap: u64| before(gap).err().map(|err| format!("-{gap} ms: {err}"));
        GAPS[1..].iter().filter_map(|gap| wrong(*gap)).collect()
    });
}

/// A key that starts, pressed while a recording it does nothing in goes on, and
/// held past its end, begins nothing, though it is registered again by then:
/// handy-keys knows a repeat from a press. Let go of and pressed again, it does.
/// The recording ends with the press of its key, or is canceled.
#[test]
fn a_key_held_past_the_end_of_another_recording_starts_nothing() {
    let library = KeyboardImplementation::HandyKeys;
    let at = |number: u32| Target::New(number - 1);
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        let factory_s = factory(platform, library);
        let ends = |from: Target, on: On, keys: &str, to: Target| Edit::AddExit {
            from,
            on,
            keys: Some(keys.to_string()),
            ms: None,
            to,
            steps: known(&factory_s, platform).end.steps.clone(),
            like: None,
        };
        let starts = |keys: &str, to: Target| {
            let start = exit(REST_, On::Press, keys, to);
            doing(start, &[Action::StartRecording])
        };
        let drawn = vec![
            starts(TAP, at(1)),
            exit(at(1), On::Release, TAP, at(2)),
            ends(at(2), On::Press, TAP, at(3)),
            exit(at(3), On::Release, TAP, REST_),
            starts(HOLD, at(4)),
            ends(at(4), On::Release, HOLD, REST_),
        ];
        let drawn = edited(&factory_s, DEFAULT_PROFILE_ID, drawn, platform);
        let desk = Desk::new(&drawn, platform, library).by_rules();
        desk.shared.app().pass_takes_ms = PASS_MS;
        for (canceled, before) in [(false, 60), (false, 700), (true, 60), (true, 700)] {
            let mut desk = desk.clone();
            desk.press_after(100, TAP);
            desk.release_after(80, TAP);
            desk.press_after(400, HOLD);
            let pressed = desk.now;
            held_until(&mut desk, HOLD, pressed, pressed + before);
            let name = format!("{}, {canceled}, {before} ms", system_name(platform));
            assert_eq!(came(&mut desk), (1, 0), "{name}");
            assert!(desk.records(), "{name}");
            if canceled {
                desk.escape();
            } else {
                desk.press_after(0, TAP);
                desk.release_after(80, TAP);
            }
            held_until(&mut desk, HOLD, pressed, pressed + before + 1_500);
            let while_down = (came(&mut desk), desk.records());
            if while_down != ((0, usize::from(!canceled)), false) {
                wrong.push(format!("{name}: {while_down:?} while it was down"));
                continue;
            }
            desk.release_after(0, HOLD);
            desk.until(desk.now + 100);
            desk.press_after(300, HOLD);
            let pressed = desk.now;
            let next = match came(&mut desk) {
                (1, 0) => ends_as_it_should(&mut desk, HOLD, pressed),
                came => Err(format!("{came:?} began and ended at its next press")),
            };
            wrong.extend(next.err().map(|err| format!("{name}: {err}")));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// One that begins secretly holds nothing by a tap, also where nothing is held
/// back because the last recording still shows.
#[test]
fn a_tap_of_a_key_that_begins_secretly_leaves_no_dictation() {
    each(|desk, by, next| {
        let holds = [SECRET, RETURN, "ctrl+return"].contains(&next);
        let mut wrong = Vec::new();
        for gap in gaps(next).iter().filter(|_| holds) {
            let mut desk = about_to_end(desk, by, 200);
            desk.release_after(0, by);
            desk.press_after(*gap, next);
            desk.release_after(80, next);
            desk.until(desk.now + 500);
            let came = came(&mut desk);
            if came != (1, 1) || desk.records() {
                wrong.push(format!("{gap} ms: {came:?} began and ended"));
            }
        }
        wrong
    });
}

/// A key that ends a dictation and bounces ends it once and begins none.
#[test]
fn a_key_that_ends_and_bounces_does_nothing_twice() {
    each(|desk, by, _| {
        let bounces = |gap: u64| {
            let mut desk = about_to_end(desk, by, 200);
            for _ in 0..2 {
                desk.release_after(4, by);
                desk.press_after(gap, by);
            }
            desk.release_after(4, by);
            desk.until(desk.now + 200);
            let did = desk.did();
            // One held back begins nothing anybody sees before its hold time.
            let twice = |did: &&String| {
                ["start_recording", "reveal_recording", "stop_recording"]
                    .iter()
                    .any(|what| did.starts_with(what))
            };
            let seen: Vec<&String> = did.iter().filter(twice).collect();
            match &seen[..] {
                [one] if one.starts_with("stop_recording") && !desk.records() => None,
                _ => Some(format!("{gap} ms: {seen:?}")),
            }
        };
        [0, 3, 10, 20, 45].into_iter().filter_map(bounces).collect()
    });
}

/// The release that ends a dictation waits 50 ms and not a moment longer.
#[test]
fn a_dictation_is_over_50_ms_after_the_release_that_ends_it() {
    each(|desk, by, _| {
        let mut desk = about_to_end(desk, by, 200);
        desk.release_after(0, by);
        desk.until(desk.now + 50);
        let is_over = !desk.records() && came(&mut desk) == (0, 1);
        (!is_over)
            .then(|| "still records".to_string())
            .into_iter()
            .collect()
    });
}

/// What handy-keys reports is taken up to 10 ms after the key moved, and counts
/// from when it did: a tap whose key bounces is one tap, whatever else is heard
/// meanwhile, and a press once the release counts is a second one. So is one
/// within a millisecond: that is how the library makes up for a lost release.
#[test]
fn a_tap_that_bounces_is_one_however_late_it_is_heard() {
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        let library = LIBRARIES[0];
        let factory_s = factory(platform, library);
        let drawn = workflow(&known(&factory_s, platform).end);
        let drawn = edited(&factory_s, DEFAULT_PROFILE_ID, drawn, platform);
        let mut tapped = Desk::new(&drawn, platform, library).by_rules();
        tapped.press_after(100, TAP);
        tapped.until(tapped.now + 120);
        for (gap, ended) in [(1, 1), (2, 0), (8, 0), (14, 0), (16, 1), (25, 1)] {
            for (late, beside) in [(0, false), (5, false), (10, false), (10, true)] {
                let mut desk = tapped.clone();
                desk.release_after(0, TAP);
                desk.until(desk.now + gap + late);
                if beside {
                    // The end of a dictation nobody works on any more.
                    desk.finish();
                }
                desk.press_heard_late(TAP, late);
                desk.until(desk.now + 6);
                desk.release_heard_late(TAP, late);
                let came = came(&mut desk);
                if came != (1, ended) || desk.records() != (ended == 0) {
                    let name = system_name(platform);
                    wrong.push(format!("{name}, {gap} ms, {late} late, {beside}: {came:?}"));
                }
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// A key that starts is down while another one ends the dictation, goes up 30 ms
/// after that one and bounces 14 ms later, which is reported only once the
/// dictation is over: it begins none, and its next press does.
#[test]
fn a_key_that_bounces_as_the_dictation_ends_starts_nothing() {
    let library = LIBRARIES[0];
    for platform in SYSTEMS {
        let factory_s = factory(platform, library);
        let drawn = workflow(&known(&factory_s, platform).end);
        let drawn = edited(&factory_s, DEFAULT_PROFILE_ID, drawn, platform);
        let desk = Desk::new(&drawn, platform, library).by_rules();
        desk.shared.app().pass_takes_ms = PASS_MS;
        let mut desk = about_to_end(&desk, HOLD, 0);
        let name = system_name(platform);
        desk.press_after(100, TAP);
        desk.release_after(200, HOLD);
        desk.release_after(30, TAP);
        desk.until(desk.now + 24);
        assert_eq!(came(&mut desk), (0, 1), "{name}: it is over");
        desk.press_heard_late(TAP, 10);
        desk.until(desk.now + 500);
        assert_eq!(came(&mut desk), (0, 0), "{name}: a bounce");
        desk.release_after(0, TAP);
        desk.press_after(100, TAP);
        assert_eq!(came(&mut desk), (1, 0), "{name}: its next press");
    }
}

/// Nor does it where the next key went down between.
#[test]
fn a_key_that_bounces_beside_the_next_one_leaves_that_alone() {
    each(|desk, by, next| {
        if next == RETURN {
            return Vec::new();
        }
        let mut desk = about_to_end(desk, by, 200);
        desk.release_after(0, by);
        desk.press_after(4, next);
        let pressed = desk.now;
        desk.press_after(4, by);
        desk.release_after(3, by);
        let went = match came(&mut desk) {
            (1, 1) => ends_as_it_should(&mut desk, next, pressed),
            came => Err(format!("{came:?} began and ended")),
        };
        went.err().into_iter().collect()
    });
}

/// A key that does something in the recording does that until the release
/// counts, as while the key that holds it is down: the user's Return ends it
/// with Return's end, and held on it begins no dictation. ⌃Return does nothing
/// there, so it begins the next one at once.
#[test]
fn a_key_that_ends_the_recording_ends_it_until_the_release_counts() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let settings = the_user_s(factory(platform, library), platform);
            let desk = Desk::new(&settings, platform, library).by_rules();
            desk.shared.app().pass_takes_ms = PASS_MS;
            let name = format!("{} with {}", system_name(platform), library_name(library));
            let ends = about_to_end(&desk, USER_S, 0);
            let goes_up = |mut desk: Desk, pressed: u64| {
                held_until(&mut desk, RETURN, pressed, pressed + 700);
                desk.release_after(0, RETURN);
                desk.until(desk.now + 100);
                assert!(!desk.records(), "{name}");
                desk.did()
            };
            let mut held = ends.clone();
            held.press_after(0, RETURN);
            let pressed = held.now;
            // Linux registers no Return.
            let is_linux = platform == KeyPlatform::Linux;
            assert_eq!(held.records(), is_linux, "{name}");
            held.release_after(20, USER_S);
            let held = goes_up(held, pressed);
            assert_eq!(held.len(), 1, "{name}: {held:?}");
            for gap in [1, 20, 49] {
                let pressed = |next: &str| {
                    let mut desk = ends.clone();
                    desk.release_after(0, USER_S);
                    desk.press_after(gap, next);
                    desk
                };
                let name = format!("{name}, {gap} ms");
                let desk = pressed(RETURN);
                let at = desk.now;
                assert_eq!(desk.records(), is_linux, "{name}");
                assert_eq!(goes_up(desk, at), held, "{name}");
                let mut desk = pressed("ctrl+return");
                let at = desk.now;
                assert_eq!(came(&mut desk), (1, 1), "{name}");
                assert_eq!(ends_as_it_should(&mut desk, "ctrl+return", at), Ok(()));
            }
        }
    }
}

/// A tap that drops the recording it began loses no dictation that begins
/// right after it.
#[test]
fn a_key_pressed_after_a_tap_that_drops_starts_at_once() {
    each(|desk, by, next| {
        let after = |gap: u64| {
            let mut desk = desk.clone();
            desk.press_after(100, SECRET);
            desk.release_after(80, SECRET);
            desk.press_after(gap, next);
            let pressed = desk.now;
            match came(&mut desk) {
                (2, 0) => ends_as_it_should(&mut desk, next, pressed),
                came => Err(format!("{came:?} began and ended at the press")),
            }
        };
        let wrong = |gap: u64| after(gap).err().map(|err| format!("{gap} ms: {err}"));
        let gaps = GAPS.into_iter().filter(|_| by == SECRET);
        gaps.filter_map(wrong).collect()
    });
}

/// While the text of the one before is worked on, the next one begins once it
/// can, and ends as ever.
#[test]
fn a_key_pressed_while_the_text_is_worked_on_starts_once_it_can() {
    each(|desk, by, next| {
        let mut ends = about_to_end(desk, by, 200);
        ends.busy = true;
        let after = |gap: u64| {
            let mut desk = ends.clone();
            desk.release_after(0, by);
            desk.press_after(gap, next);
            let pressed = desk.now;
            if next == TAP {
                desk.release_after(80, TAP);
            }
            held_until(&mut desk, next, pressed, pressed + 300);
            match came(&mut desk) {
                (0, 1) if !desk.records() => desk.finish(),
                came => return Err(format!("{came:?} began and ended before it could")),
            }
            match came(&mut desk) {
                (1, 0) if next == TAP => {
                    desk.press_after(200, TAP);
                    desk.release_after(80, TAP);
                    desk.until(desk.now + 100);
                    has_ended(&mut desk)
                }
                (1, 0) => ends_as_it_should(&mut desk, next, pressed),
                came => Err(format!("{came:?} began and ended once it could")),
            }
        };
        let wrong = |gap: u64| after(gap).err().map(|err| format!("{gap} ms: {err}"));
        gaps(next).iter().filter_map(|gap| wrong(*gap)).collect()
    });
}

/// The text of the one before comes only once the next key is up again: the
/// start that waited for it goes with that key, held or tapped, and leaves
/// nothing behind.
#[test]
fn a_key_let_go_of_before_the_text_is_there_starts_nothing() {
    each(|desk, by, next| {
        // A tap of that one starts a dictation that goes on without it.
        if next == TAP {
            return Vec::new();
        }
        let mut ends = about_to_end(desk, by, 200);
        ends.busy = true;
        let after = |gap: u64, down_ms: u64| {
            let mut desk = ends.clone();
            desk.release_after(0, by);
            desk.press_after(gap, next);
            let pressed = desk.now;
            held_until(&mut desk, next, pressed, pressed + down_ms);
            desk.release_after(0, next);
            desk.until(desk.now + 500);
            desk.finish();
            desk.until(desk.now + 500);
            match came(&mut desk) {
                (0, 1) if !desk.records() && desk.circle() == REST => {}
                came => return Err(format!("{came:?} began and ended by the text")),
            }
            desk.press_after(100, next);
            let pressed = desk.now;
            match came(&mut desk) {
                (1, 0) => ends_as_it_should(&mut desk, next, pressed),
                came => Err(format!("{came:?} began and ended at its next press")),
            }
        };
        let mut wrong = Vec::new();
        for gap in gaps(next) {
            for down_ms in [80, 600] {
                let went = after(*gap, down_ms).err();
                wrong.extend(went.map(|err| format!("{gap} ms, down for {down_ms}: {err}")));
            }
        }
        wrong
    });
}

/// The key a start waits with goes up, and another one asks for a dictation
/// before that release counts: that asks anew and takes nothing back.
#[test]
fn another_key_asks_anew_once_the_one_a_start_waits_with_is_up() {
    each(|desk, by, first| {
        // The start of a tap waits on without its key, and this one starts none.
        if first == TAP || by == END {
            return Vec::new();
        }
        let mut ends = about_to_end(desk, by, 200);
        ends.busy = true;
        let after = |gap: u64| {
            let mut desk = ends.clone();
            desk.release_after(0, by);
            desk.press_after(100, first);
            let pressed = desk.now;
            held_until(&mut desk, first, pressed, pressed + 600);
            desk.release_after(0, first);
            desk.press_after(gap, by);
            let pressed = desk.now;
            held_until(&mut desk, by, pressed, pressed + 300);
            match came(&mut desk) {
                (0, 1) if !desk.records() => desk.finish(),
                came => return Err(format!("{came:?} began and ended before it could")),
            }
            match came(&mut desk) {
                (1, 0) => ends_as_it_should(&mut desk, by, pressed),
                came => Err(format!("{came:?} began and ended once it could")),
            }
        };
        let wrong = |gap: u64| after(gap).err().map(|err| format!("{gap} ms: {err}"));
        [1, 20, 49, 100].into_iter().filter_map(wrong).collect()
    });
}

/// A person types while a key holds the recording: a key that types starts a
/// dictation where that leads, does nothing in it, and goes to the app in
/// front, also where the start is one that rest holds back. With no recording
/// it starts one as ever.
#[test]
fn a_key_a_person_types_reaches_the_app_in_front_while_a_recording_is_held() {
    const TYPED: [&str; 5] = ["space", "return", "tab", "a", "shift+a"];
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let name = format!("{} with {}", system_name(platform), library_name(library));
            let factory_s = factory(platform, library);
            let end = known(&factory_s, platform).end;
            let ends = |from: Target, keys: &str, to: Target| Edit::AddExit {
                from,
                on: On::Release,
                keys: Some(keys.to_string()),
                ms: None,
                to,
                steps: end.steps.clone(),
                like: None,
            };
            let starts = |from: Target, keys: &str, to: Target, does: Action| {
                doing(exit(from, On::Press, keys, to), &[does])
            };
            // Any system takes a key alone in another state than rest.
            let (holds, waits) = (Target::New(0), Target::New(1));
            let mut drawn = vec![
                starts(REST_, HOLD, holds, Action::StartRecording),
                ends(holds, HOLD, waits),
            ];
            for (nr, keys) in (2..).zip(TYPED) {
                drawn.push(starts(waits, keys, Target::New(nr), Action::StartRecording));
                drawn.push(ends(Target::New(nr), keys, REST_));
            }
            let mut played = vec![(drawn, HOLD, TYPED.to_vec())];
            if (platform, library) == (KeyPlatform::Macos, LIBRARIES[0]) {
                let (secret, shown) = (Target::New(7), Target::New(8));
                let mut drawn = workflow(&end);
                drawn.extend([
                    starts(REST_, "space", secret, Action::StartSecret),
                    doing(
                        exit(secret, On::Time, "space", shown),
                        &[Action::RevealRecording],
                    ),
                    ends(shown, "space", REST_),
                    Edit::AddExit {
                        from: secret,
                        on: On::Release,
                        keys: Some("space".to_string()),
                        ms: None,
                        to: REST_,
                        steps: vec![
                            Step::of(Action::DiscardRecording),
                            Step::with_key(Action::PassKey, "space"),
                        ],
                        like: None,
                    },
                ]);
                played.push((drawn.clone(), HOLD, vec!["space"]));
                played.push((drawn, SECRET, vec!["space"]));
            }
            for (drawn, by, typed) in played {
                let settings = edited(&factory_s, DEFAULT_PROFILE_ID, drawn, platform);
                let desk = Desk::new(&settings, platform, library).by_rules();
                desk.shared.app().pass_takes_ms = PASS_MS;
                for keys in typed {
                    let name = format!("{name}, {keys} beside {by}");
                    let mut desk = about_to_end(&desk, by, 0);
                    desk.reached();
                    for _ in 0..2 {
                        desk.press_after(100, keys);
                        desk.release_after(60, keys);
                    }
                    desk.until(desk.now + 500);
                    assert_eq!(desk.reached(), [keys, keys], "{name}");
                    assert_eq!(desk.did(), Vec::<String>::new(), "{name}");
                    assert!(desk.records(), "{name}: it goes on");
                    desk.release_after(0, by);
                    desk.until(desk.now + 200);
                    assert_eq!(came(&mut desk), (0, 1), "{name}");
                    desk.press_after(0, keys);
                    let pressed = desk.now;
                    assert_eq!(came(&mut desk), (1, 0), "{name}: at rest");
                    let went = ends_as_it_should(&mut desk, keys, pressed);
                    assert_eq!(went, Ok(()), "{name}");
                }
            }
        }
    }
}

/// Every start key a person types, or types with, taken at once without a hold
/// time: `check` gets the desk, the recording [`HOLD`] holds about to end, and
/// says what went wrong with that key.
fn each_typed(check: impl Fn(&Desk, &str) -> Vec<String>) {
    let machines = SYSTEMS.map(|platform| LIBRARIES.map(|library| (platform, library)));
    let mut wrong = Vec::new();
    for (platform, library) in machines.into_iter().flatten() {
        let factory_s = factory(platform, library);
        let end = known(&factory_s, platform).end;
        let ends = |from: Target, keys: &str, to: Target| Edit::AddExit {
            from,
            on: On::Release,
            keys: Some(keys.to_string()),
            ms: None,
            to,
            steps: end.steps.clone(),
            like: None,
        };
        let starts = |from: Target, keys: &str, to: Target| {
            doing(exit(from, On::Press, keys, to), &[Action::StartRecording])
        };
        // Any system takes a key alone in another state than rest, macOS at
        // rest, too, but for the system's shortcuts, which need a modifier.
        let mut played = vec![("space", false), ("a", false)];
        if platform == KeyPlatform::Macos {
            played.push(("alt+space", true));
            played.extend((library == LIBRARIES[0]).then_some(("space", true)));
        }
        for (next, at_rest) in played {
            // The states are numbered as they come.
            let (holds, waits, dictates) = match at_rest {
                true => (Target::New(0), REST_, Target::New(1)),
                false => (Target::New(0), Target::New(1), Target::New(2)),
            };
            let drawn = vec![
                starts(REST_, HOLD, holds),
                ends(holds, HOLD, waits),
                starts(waits, next, dictates),
                ends(dictates, next, REST_),
            ];
            let settings = edited(&factory_s, DEFAULT_PROFILE_ID, drawn, platform);
            let desk = Desk::new(&settings, platform, library).by_rules();
            desk.shared.app().pass_takes_ms = PASS_MS;
            let mut desk = about_to_end(&desk, HOLD, 0);
            desk.reached();
            let machine = (system_name(platform), library_name(library));
            let name = format!("{machine:?}, {next}, at rest: {at_rest}");
            let found = check(&desk, next).into_iter();
            wrong.extend(found.map(|found| format!("{name}: {found}")));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// A key a person types starts the next dictation at once, too, though it is the
/// app's in front as long as the recording is held: it is taken from the release
/// that ends on, so not before a pass of the shortcuts is done ([`PASS_MS`]).
#[test]
fn a_key_a_person_types_pressed_after_the_release_that_ends_starts_at_once() {
    each_typed(|ends, next| {
        let after = |gap: u64| {
            let mut desk = ends.clone();
            desk.release_after(0, HOLD);
            desk.press_after(gap, next);
            let pressed = desk.now;
            match came(&mut desk) {
                (1, 1) => ends_as_it_should(&mut desk, next, pressed),
                came => Err(format!("{came:?} began and ended at the press")),
            }
        };
        let wrong = |gap: u64| after(gap).err().map(|err| format!("{gap} ms: {err}"));
        GAPS[1..].iter().filter_map(|gap| wrong(*gap)).collect()
    });
}

/// What a person types reaches the app in front as long as a key holds the
/// recording, also once that key slipped for a moment, and up to the release
/// that ends it. Pressed before that and held on, such a key starts nothing
/// with handy-keys.
#[test]
fn what_a_person_types_until_the_release_that_ends_reaches_the_app_in_front() {
    each_typed(|holds, typed| {
        let mut desk = holds.clone();
        let mut wrong = Vec::new();
        for slip in [None, Some(5), Some(20), Some(45)] {
            if let Some(slip) = slip {
                desk.release_after(100, HOLD);
                desk.press_after(slip, HOLD);
            }
            for _ in 0..6 {
                desk.press_after(60, typed);
                desk.release_after(40, typed);
            }
            let reached = desk.reached();
            if reached != [typed; 6] || !desk.did().is_empty() || !desk.records() {
                wrong.push(format!("a slip of {slip:?}: {} of 6", reached.len()));
            }
        }
        // The desk's system shortcuts take a repeat for a press.
        let (_, library) = desk.shared.app().machine();
        let gaps: &[u64] = if library == LIBRARIES[0] {
            &[1, 10, 30]
        } else {
            &[]
        };
        for gap in gaps {
            let mut desk = desk.clone();
            desk.press_after(100, typed);
            let pressed = desk.now;
            desk.release_after(*gap, HOLD);
            held_until(&mut desk, typed, pressed, pressed + 1_000);
            desk.release_after(0, typed);
            desk.until(desk.now + 100);
            let reached = desk.reached();
            if came(&mut desk) != (0, 1) || desk.records() || reached.is_empty() {
                wrong.push(format!("down {gap} ms before: {reached:?}"));
            }
        }
        wrong
    });
}

/// A key a person types that is held back at rest, on macOS alone, is the app's
/// in front until the release counts: nothing is held back while a recording
/// shows, and its tap would reach nobody. Taken at once, it starts at once.
#[test]
fn a_typed_key_held_back_is_the_apps_in_front_until_the_release_counts() {
    let library = KeyboardImplementation::HandyKeys;
    let (holds, waits) = (Target::New(0), Target::New(1));
    let (secret, shown) = (Target::New(2), Target::New(3));
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        let factory_s = factory(platform, library);
        let end = known(&factory_s, platform).end;
        let up = |from: Target, keys: &str, to: Target, steps: &[Step]| Edit::AddExit {
            from,
            on: On::Release,
            keys: Some(keys.to_string()),
            ms: None,
            to,
            steps: steps.to_vec(),
            like: None,
        };
        let drops = [
            Step::of(Action::DiscardRecording),
            Step::with_key(Action::PassKey, "a"),
        ];
        let drawn = vec![
            doing(
                exit(REST_, On::Press, HOLD, holds),
                &[Action::StartRecording],
            ),
            up(holds, HOLD, waits, &end.steps),
            doing(exit(waits, On::Press, "a", secret), &[Action::StartSecret]),
            doing(
                exit(secret, On::Time, "a", shown),
                &[Action::RevealRecording],
            ),
            up(secret, "a", REST_, &drops),
            up(shown, "a", REST_, &end.steps),
        ];
        let settings = edited(&factory_s, DEFAULT_PROFILE_ID, drawn, platform);
        let desk = Desk::new(&settings, platform, library).by_rules();
        desk.shared.app().pass_takes_ms = PASS_MS;
        let mut ends = about_to_end(&desk, HOLD, 0);
        ends.reached();
        for gap in [20, 50] {
            let mut desk = ends.clone();
            desk.release_after(0, HOLD);
            desk.press_after(gap, "a");
            let pressed = desk.now;
            let went = if platform == KeyPlatform::Macos {
                desk.release_after(80, "a");
                desk.until(desk.now + 500);
                match (came(&mut desk), desk.reached()) {
                    ((0, 1), reached) if reached == ["a"] => Ok(()),
                    went => Err(format!("{went:?}")),
                }
            } else {
                match came(&mut desk) {
                    (1, 1) => ends_as_it_should(&mut desk, "a", pressed),
                    came => Err(format!("{came:?} began and ended at the press")),
                }
            };
            let name = system_name(platform);
            wrong.extend(went.err().map(|err| format!("{name}, {gap} ms: {err}")));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// One way leads into a state with a recording and one without: whether the
/// next key is heard there goes by the recording, not by the state. The key
/// that holds it ends it there, and leads to rest or stays in that state, which
/// is then the one without.
#[test]
fn the_next_dictation_starts_at_once_in_a_state_entered_with_and_without_a_recording() {
    let either = Target::New(0);
    let drawn = |end: &Exit, to: Target| {
        let ends = |from: Target, keys: &str, to: Target| Edit::AddExit {
            from,
            on: On::Release,
            keys: Some(keys.to_string()),
            ms: None,
            to,
            steps: end.steps.clone(),
            like: None,
        };
        let starts = |from: Target, keys: &str, to: Target| {
            doing(exit(from, On::Press, keys, to), &[Action::StartRecording])
        };
        vec![
            starts(REST_, HOLD, either),
            exit(REST_, On::Press, SWITCH, Target::New(1)),
            exit(Target::New(1), On::Release, SWITCH, either),
            ends(either, HOLD, to),
            starts(REST_, TAP, Target::New(2)),
            starts(either, TAP, Target::New(2)),
            ends(Target::New(2), TAP, REST_),
        ]
    };
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let name = format!("{} with {}", system_name(platform), library_name(library));
            let factory_s = factory(platform, library);
            let end = known(&factory_s, platform).end;
            for to in [REST_, either] {
                let edits = drawn(&end, to);
                let settings = edited(&factory_s, DEFAULT_PROFILE_ID, edits, platform);
                let desk = Desk::new(&settings, platform, library).by_rules();
                desk.shared.app().pass_takes_ms = PASS_MS;
                // Held for a while: it ends with its release.
                let dictates = |mut desk: Desk, begins: (usize, usize)| {
                    let began = came(&mut desk);
                    let pressed = desk.now;
                    held_until(&mut desk, TAP, pressed, pressed + 700);
                    let runs = desk.records();
                    desk.release_after(0, TAP);
                    desk.until(desk.now + 100);
                    let ended = came(&mut desk);
                    let is_over = !desk.records() && desk.circle() == REST;
                    let went = (began, runs, ended, is_over);
                    (went != (begins, true, (0, 1), true)).then(|| format!("{went:?}"))
                };
                let mut without = desk.clone();
                without.press_after(100, SWITCH);
                without.release_after(80, SWITCH);
                without.until(without.now + 100);
                assert_ne!(without.circle(), REST, "{name}: entered without one");
                without.press_after(100, TAP);
                let went = dictates(without, (1, 0));
                wrong.extend(went.map(|went| format!("{name}, {to:?}, without: {went}")));
                for gap in GAPS {
                    let mut with = about_to_end(&desk, HOLD, 0);
                    with.release_after(0, HOLD);
                    with.press_after(gap, TAP);
                    let went = dictates(with, (1, 1));
                    wrong.extend(went.map(|went| format!("{name}, {to:?}, {gap} ms: {went}")));
                }
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// Another profile came to the front while the key held the recording, and
/// knows nothing of that key: that stays registered as it is until it is up,
/// also where it is held back, and the next dictation is that profile's.
#[test]
fn the_next_dictation_is_of_the_profile_in_front() {
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let factory_s = factory(platform, library);
            let end = known(&factory_s, platform).end;
            // There the key that starts holds the recording.
            let held = vec![
                doing(
                    exit(REST_, On::Press, TAP, Target::New(0)),
                    &[Action::StartRecording],
                ),
                Edit::AddExit {
                    from: Target::New(0),
                    on: On::Release,
                    keys: Some(TAP.to_string()),
                    ms: None,
                    to: REST_,
                    steps: end.steps.clone(),
                    like: None,
                },
            ];
            let settings = edited(&factory_s, WORK, held, platform);
            let settings = edited(&settings, DEFAULT_PROFILE_ID, workflow(&end), platform);
            let desk = Desk::new(&settings, platform, library).by_rules();
            desk.shared.app().pass_takes_ms = PASS_MS;
            let name = format!("{} with {}", system_name(platform), library_name(library));
            let cases = [HOLD, SECRET]
                .into_iter()
                .flat_map(|by| GAPS.map(|gap| (by, gap)));
            for (by, gap) in cases {
                let mut desk = about_to_end(&desk, by, 0);
                // How often the key was registered under the name it has.
                let registered = |desk: &Desk| {
                    let app = desk.shared.app();
                    let mut all = app.registered.values();
                    let one = all.find(|one| one.current_binding == by)?;
                    app.anew.get(&one.id).copied()
                };
                let was = registered(&desk);
                desk.profile(Some(WORK));
                desk.until(desk.now + 200);
                if registered(&desk) != was {
                    wrong.push(format!("{name}, {gap} ms: {by} is registered anew"));
                    continue;
                }
                desk.release_after(0, by);
                desk.press_after(gap, TAP);
                let began = came(&mut desk);
                desk.until(desk.now + 300);
                desk.release_after(0, TAP);
                desk.until(desk.now + 100);
                let ended = came(&mut desk);
                if (began, ended) != ((1, 1), (0, 1)) || desk.records() {
                    wrong.push(format!("{name}, {gap} ms after {by}: {began:?}, {ended:?}"));
                }
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}
