//! A start remembered while a dictation is at work, into a profile that lacks
//! boxes the person took away there: the one for letting go of the key, the
//! commands' ones. Whatever is pressed and whichever profile applies when, a
//! recording has an end, none is dropped, and no key stays behind.

use super::*;
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::TOGGLE;

/// The defaults, and [`WORK`] without the boxes the factory's start and hold
/// key ends a recording with as it goes up, and those the command from
/// outside ends one with, where they are `gone`.
fn lacking(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    gone: (bool, bool),
) -> (AppSettings, String) {
    let settings = factory(platform, library);
    let key = known(&settings, platform).key;
    let taken = exits(&settings, platform).into_iter().filter(|exit| {
        let ends = |step: &crate::workflow::Step| step.action == Action::StopRecording;
        let release = exit.on == On::Release && exit.keys.as_ref() == Some(&key);
        let command = exit.on == On::Command && exit.keys.as_deref() == Some(TOGGLE);
        exit.steps.iter().any(ends) && ((release && gone.0) || (command && gone.1))
    });
    let edits: Vec<Edit> = taken
        .map(|exit| Edit::RemoveExit { exit: exit.id })
        .collect();
    assert_eq!(edits.is_empty(), gone == (false, false), "the boxes");
    if edits.is_empty() {
        return (settings, key);
    }
    (edited(&settings, WORK, edits, platform), key)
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
        let starts = one == STARTS;
        let ends = one.starts_with("stop_recording") || one == "cancel the recording";
        if one == "discard_recording" || (starts && runs) || (ends && !runs) {
            return Some(format!("{one} in {did:?}"));
        }
        runs = (runs || starts) && !ends;
    }
    None
}

/// Held past its hold time, the key goes up in the other profile, before or
/// after the recording it asked for began in it.
#[test]
fn a_remembered_hold_into_a_profile_without_the_release_box_runs_on_until_an_end() {
    let wrong = std::cell::RefCell::new(Vec::new());
    let ran_on = std::cell::Cell::new(0);
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        for gone in [(false, false), (true, false), (false, true), (true, true)] {
            let (settings, key) = lacking(platform, library, gone);
            for (switched_at_work, commanded) in
                [(true, false), (false, false), (true, true), (false, true)]
            {
                let mut desk = Desk::new(&settings, platform, library);
                at_work(&mut desk);
                desk.press(&key);
                if switched_at_work {
                    desk.profile(Some(WORK));
                }
                desk.busy = false;
                desk.finish();
                desk.profile(Some(WORK));
                desk.until(desk.now + 2 * HOLD_MS);
                desk.release(&key);
                let runs_on = desk.records();
                if runs_on {
                    ran_on.set(ran_on.get() + 1);
                }
                let say = |what: String| {
                    wrong.borrow_mut().push(format!(
                        "{name}, gone {gone:?}, switched at work {switched_at_work}, \
                         commanded {commanded}: {what}"
                    ));
                };
                if runs_on && !gone.0 {
                    say(format!(
                        "runs on without its key: {:?}",
                        desk.shared.app().did
                    ));
                }
                if runs_on && commanded {
                    desk.commanded(TOGGLE);
                    if desk.records() != gone.1 {
                        say(format!("the command, drawn {}, isn't heard so", !gone.1));
                    }
                }
                if desk.records() && !a_key_ends_it(&desk) {
                    say("no key ends it".to_string());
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
                if let Some(what) = unsound(&did) {
                    say(what);
                }
                for layer in [Some(WORK), None] {
                    desk.profile(layer);
                    desk.tap(&key);
                    let began = desk.records();
                    desk.tap(&key);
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
    assert!(ran_on.get() > 0, "no case ran on");
}

/// Keys, commands, profiles and ends of the work before it in any order.
#[test]
fn no_order_of_keys_and_profiles_leaves_a_recording_without_an_end() {
    let wrong = std::cell::RefCell::new(Vec::new());
    let started = std::cell::Cell::new(0);
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        for gone in [(true, false), (false, true), (true, true)] {
            let (settings, key) = lacking(platform, library, gone);
            for seed in 0..60 {
                let mut numbers = Numbers(1_000_003 * (seed + 1));
                let mut desk = Desk::new(&settings, platform, library);
                let mut layer = None;
                let mut steps = Vec::new();
                let mut all = Vec::new();
                for _ in 0..16 {
                    let down = desk.down.iter().any(|down| down.combo == key);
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
                        "press" => desk.press(&key),
                        "release" => desk.release(&key),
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
                if desk.down.iter().any(|down| down.combo == key) {
                    desk.release(&key);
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
                desk.tap(&key);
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
    assert!(started.get() > 1000, "only {} recordings", started.get());
}
