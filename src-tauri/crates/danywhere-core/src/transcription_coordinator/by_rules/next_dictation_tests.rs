//! The next dictation right after one, while the release that ends that one
//! still waits for a bounce: the order in which the fingers did it counts. On
//! the app's whole way with the run by the rules deciding, where a key is heard
//! only once a pass of the shortcuts has registered it, with every keyboard
//! library by the rules of every system.

use super::super::workflow_proof::{library_name, system_name, LIBRARIES, SYSTEMS};
use super::super::workflow_states::drawn_on_the_page as edited;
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
            user_s_starts.extend(types.then_some("return"));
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
            return Err("a tap runs on".to_string());
        }
        desk.press_after(200, TAP);
        desk.release_after(80, TAP);
        desk.until(desk.now + 100);
    }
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
        GAPS.into_iter().filter_map(wrong).collect()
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

/// One that begins secretly holds nothing by a tap, also where nothing is held
/// back because the last recording still shows.
#[test]
fn a_tap_of_a_key_that_begins_secretly_leaves_no_dictation() {
    each(|desk, by, next| {
        let holds = [SECRET, "return", "ctrl+return"].contains(&next);
        let mut wrong = Vec::new();
        for gap in GAPS.into_iter().filter(|_| holds) {
            let mut desk = about_to_end(desk, by, 200);
            desk.release_after(0, by);
            desk.press_after(gap, next);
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

/// Nor does it where the next key went down between.
#[test]
fn a_key_that_bounces_beside_the_next_one_leaves_that_alone() {
    each(|desk, by, next| {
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
