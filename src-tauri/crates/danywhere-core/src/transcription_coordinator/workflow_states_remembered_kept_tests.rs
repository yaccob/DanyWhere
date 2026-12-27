//! A start remembered while a dictation is at work, into a profile that lacks
//! boxes the person took away there: the one for letting go of the key, the
//! commands' ones. Whatever is pressed and whichever profile applies when, a
//! recording has an end, none is dropped, and no key stays behind.
//!
//! Not here: a workflow with a circle that no key ends. The page takes the
//! last such box away as long as a command from outside ends the recording
//! there; held in that very profile, the key then starts a recording that
//! goes on until that command, Escape or the overlay, which is what is drawn.
//! So the profile without the box for letting go has an end key of its own.

use super::super::workflow_taken_down::{end, start};
use super::*;
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::TOGGLE;

/// Starts and holds, as the factory's key does: a tap of it runs on.
const EITHER: &str = "ctrl+space";
/// Holds only.
const HOLDS: &str = "ctrl+x";
/// Ends a recording where letting go of a key doesn't; it starts one too,
/// since Linux registers no key for a recording alone.
const ENDS: &str = "ctrl+f9";

/// The defaults, and [`WORK`] without the boxes [`EITHER`] and [`HOLDS`] end
/// a recording with as they go up, and those the command from outside ends
/// one with, where they are `gone`. [`ENDS`] is there where the first are.
fn lacking(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    gone: (bool, bool),
) -> AppSettings {
    let mut settings = factory(platform, library);
    settings.start_keys = vec![start("either", EITHER)];
    settings.hold_keys = vec![end("either_held", EITHER), end("holds", HOLDS)];
    settings.end_keys = vec![end("either_ends", EITHER)];
    if gone.0 {
        settings.start_keys.push(start("other", ENDS));
        settings.end_keys.push(end("other_ends", ENDS));
    }
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    settings.profiles.retain(|one| one.id != WORK);
    stored::settle(&mut settings, platform, None);
    let work = crate::profiles::profile_for_test(&settings, WORK, "Work", |_| {});
    settings.profiles.push(work);
    stored::settle(&mut settings, platform, None);
    let taken = exits(&settings, platform).into_iter().filter(|exit| {
        let ends = |step: &crate::workflow::Step| step.action == Action::StopRecording;
        let release = exit.on == On::Release
            && (exit.keys.as_deref() == Some(EITHER) || exit.keys.as_deref() == Some(HOLDS));
        let command = exit.on == On::Command && exit.keys.as_deref() == Some(TOGGLE);
        exit.steps.iter().any(ends) && ((release && gone.0) || (command && gone.1))
    });
    let edits: Vec<Edit> = taken
        .map(|exit| Edit::RemoveExit { exit: exit.id })
        .collect();
    assert_eq!(edits.is_empty(), gone == (false, false), "the boxes");
    if edits.is_empty() {
        return settings;
    }
    edited(&settings, WORK, edits, platform)
}

/// The desk of [`lacking`], both of whose workflows are made: making them
/// takes far longer than playing them, so each case plays a copy.
fn desk_lacking(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    gone: (bool, bool),
) -> Desk {
    let mut desk = Desk::new(&lacking(platform, library, gone), platform, library);
    desk.profile(Some(WORK));
    desk.profile(None);
    desk
}

/// A dictation of the profile that applies is at work.
fn at_work(desk: &mut Desk) {
    desk.busy = true;
    desk.commanded(TOGGLE);
    desk.commanded(TOGGLE);
    assert!(desk.state.stage == Stage::Processing);
    desk.did();
}

/// What is wrong with what happened: a recording ends once, with its text or
/// cancelled, before another starts.
fn unsound(did: &[String]) -> Option<String> {
    let mut runs = false;
    for one in did {
        let starts = one == STARTS || one == "start_secret";
        let ends = one.starts_with("stop_recording") || one == "cancel the recording";
        if one == "discard_recording" || (starts && runs) || (ends && !runs) {
            return Some(format!("{one} in {did:?}"));
        }
        runs = (runs || starts) && !ends;
    }
    None
}

/// Held past its hold time, the key goes up in the other profile, before or
/// after the recording it asked for began in it: that ends it with its text,
/// where the other profile has no box for it too, since the press is of the
/// profile it was made in. A command from outside in between, heard or not,
/// leaves it to end once.
#[test]
fn a_remembered_hold_ends_with_its_key_where_the_other_profile_has_no_box_for_it() {
    let wrong = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        for gone in [(false, false), (true, false), (false, true), (true, true)] {
            let at_rest = desk_lacking(platform, library, gone);
            let ways = [(true, false), (false, false), (true, true), (false, true)];
            let all = [EITHER, HOLDS]
                .into_iter()
                .flat_map(|key| ways.map(|way| (key, way)));
            for (key, (switched_at_work, commanded)) in all {
                let mut desk = at_rest.clone();
                at_work(&mut desk);
                desk.press(key);
                if switched_at_work {
                    desk.profile(Some(WORK));
                }
                desk.busy = false;
                desk.finish();
                desk.profile(Some(WORK));
                desk.until(desk.now + 2 * HOLD_MS);
                let began = desk.records();
                if commanded {
                    desk.commanded(TOGGLE);
                }
                desk.release(key);
                let say = |what: String| {
                    wrong.borrow_mut().push(format!(
                        "{name}, {key}, gone {gone:?}, switched at work {switched_at_work}, \
                         commanded {commanded}: {what}"
                    ));
                };
                if !began {
                    say("held, it doesn't record".to_string());
                }
                if desk.records() {
                    say("its key is up, and it runs on".to_string());
                }
                if desk.records() {
                    desk.command(Command::Cancel);
                }
                if !desk.state.follow.standing().held.is_empty() {
                    say(format!(
                        "still held: {:?}",
                        desk.state.follow.standing().held
                    ));
                }
                let did = desk.did();
                let texts = did.iter().filter(|one| one.starts_with("stop_recording"));
                if texts.count() != 1 {
                    say(format!("not one text: {did:?}"));
                }
                if let Some(what) = unsound(&did) {
                    say(what);
                }
                for layer in [Some(WORK), None] {
                    desk.profile(layer);
                    desk.tap(EITHER);
                    let began = desk.records();
                    desk.tap(EITHER);
                    if !began || desk.records() {
                        say(format!("the next one in {layer:?}: {:?}", desk.did()));
                    }
                    desk.did();
                }
            }
        }
    });
    let wrong = wrong.into_inner();
    assert!(
        wrong.is_empty(),
        "{} wrong: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(12)]
    );
}

/// Keys, commands, profiles and ends of the work before it in any order.
#[test]
fn no_order_of_keys_and_profiles_leaves_a_recording_without_an_end() {
    let wrong = std::cell::RefCell::new(Vec::new());
    let started = std::cell::Cell::new(0);
    let sequences = std::cell::Cell::new(0);
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        for gone in [(true, false), (false, true), (true, true)] {
            let at_rest = desk_lacking(platform, library, gone);
            for seed in 0..60 {
                sequences.set(sequences.get() + 1);
                let mut numbers = Numbers(1_000_003 * (seed + 1));
                let mut desk = at_rest.clone();
                let mut layer = None;
                let mut steps = Vec::new();
                let mut all = Vec::new();
                for _ in 0..16 {
                    let down = desk.down.iter().any(|down| down.combo == EITHER);
                    let step = match numbers.below(8) {
                        0 | 1 if !down => "press",
                        0 | 1 => "release",
                        2 => "short",
                        3 => "long",
                        4 => "profile",
                        5 => "command",
                        6 => "busy",
                        _ => "finish",
                    };
                    match step {
                        "press" => desk.press(EITHER),
                        "release" => desk.release(EITHER),
                        "short" => desk.until(desk.now + HOLD_MS / 4),
                        "long" => desk.until(desk.now + 2 * HOLD_MS),
                        "profile" => {
                            layer = if layer.is_none() { Some(WORK) } else { None };
                            desk.profile(layer);
                        }
                        "command" => desk.commanded(TOGGLE),
                        "busy" => desk.busy = true,
                        _ => {
                            desk.busy = false;
                            if desk.state.stage == Stage::Processing {
                                desk.finish();
                            }
                        }
                    }
                    steps.push(step);
                    all.extend(desk.did());
                    let what = if desk.records() && !a_key_ends_it(&desk) {
                        Some("no key ends it".to_string())
                    } else {
                        unsound(&all)
                    };
                    if let Some(what) = what {
                        wrong.borrow_mut().push(format!(
                            "{name}, gone {gone:?}, seed {seed}, {steps:?}: {what}"
                        ));
                        break;
                    }
                }
                started.set(started.get() + all.iter().filter(|one| *one == STARTS).count());
                desk.busy = false;
                if desk.down.iter().any(|down| down.combo == EITHER) {
                    desk.release(EITHER);
                }
                desk.until(desk.now + 2 * HOLD_MS);
                if desk.state.stage == Stage::Processing {
                    desk.finish();
                }
                if desk.records() {
                    desk.command(Command::Cancel);
                }
                if desk.state.stage == Stage::Processing {
                    desk.finish();
                }
                let held = desk.state.follow.standing().held;
                desk.did();
                desk.tap(EITHER);
                if !held.is_empty() || !desk.records() {
                    wrong.borrow_mut().push(format!(
                        "{name}, gone {gone:?}, seed {seed}, {steps:?}: held {held:?}, the next \
                         press {:?}",
                        desk.did()
                    ));
                }
            }
        }
    });
    let wrong = wrong.into_inner();
    assert!(
        wrong.is_empty(),
        "{} wrong: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(8)]
    );
    // Per sequence: `everywhere` runs for one system on Linux and for more
    // elsewhere.
    assert!(
        started.get() > sequences.get(),
        "only {} recordings in {} sequences",
        started.get(),
        sequences.get()
    );
}
