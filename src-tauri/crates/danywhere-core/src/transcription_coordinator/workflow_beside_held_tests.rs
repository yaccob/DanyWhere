//! The instruction's key pressed while the key that started the recording is
//! still down, with that key's modifiers: with which of them it goes on to the
//! instruction, and beside which other start it is the app's in front. Both
//! runs are played with the same fingers, and the one by the rules has to do
//! what the coordinator does, whose keys are those of the lists
//! (`registration::holding_in_lists`).

use super::workflow_proof::{library_name, system_name, LIBRARIES, SYSTEMS};
use super::workflow_states::*;
use crate::append_text::KeyPlatform;
use crate::key_combo::Hotkey;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::edit::{Edit, Target};
use crate::workflow::keys::same_key;
use crate::workflow::tests::{by_hand, holding};
use crate::workflow::{Action, Exit, On, REST};

/// Longer than the hold time.
const LONG: u64 = 1_000;

fn has(exit: &Exit, action: Action) -> bool {
    exit.steps.iter().any(|step| step.action == action)
}

/// `other` as it is reported while `key` is down.
fn beside(key: &str, other: &str, platform: KeyPlatform) -> String {
    let read = |keys: &str| keys.parse::<Hotkey>().unwrap();
    let mut pressed = read(other);
    pressed.modifiers |= read(key).modifiers;
    crate::key_sides::recorded_string(pressed, platform)
}

/// One finger's move: how long after the last, whether down, and the key.
type Move = (u64, bool, String);

/// What `moves` do from where `desk` is, line by line.
fn plays(desk: &mut Desk, moves: &[Move]) -> Vec<String> {
    let mut told = Vec::new();
    let mut tell = |desk: &mut Desk, what: &str| {
        let (did, reached) = (desk.did(), desk.reached());
        told.push(format!(
            "{what}: did {did:?}, the app {reached:?}, records {}",
            desk.records()
        ));
    };
    for (ms, is_down, key) in moves {
        desk.until(desk.now + ms);
        match is_down {
            true => desk.press(key),
            false => desk.release(key),
        }
        let edge = if *is_down { "down" } else { "up" };
        tell(desk, &format!("{key} {edge}"));
    }
    desk.until(desk.now + LONG);
    tell(desk, "at the end");
    told
}

/// Today's flow and the one by the rules, at rest.
fn both(
    settings: &AppSettings,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> [Desk; 2] {
    use crate::workflow::complete::testing::{switched_off, switched_on};
    let new = || Desk::new(settings, platform, library);
    let desks = [
        switched_off(new),
        switched_on(|| Desk::new(settings, platform, library).by_rules()),
    ];
    desks.map(|mut desk| {
        desk.may_be_taken_off = true;
        desk
    })
}

// ---- A start drawn by hand ---------------------------------------------------

/// Where a start is drawn by hand.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    AtRest,
    /// In a state ⌃F9 leads to.
    InAState,
}

/// What the release of a start drawn by hand does.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Release {
    HasNoBox,
    LeadsOn,
    Ends,
    /// It ends after the hold time, before it it leads on.
    EndsHeld,
}

/// `settings` with a dictation on `key` drawn, and the instruction's key.
fn drawn(
    settings: &AppSettings,
    platform: KeyPlatform,
    place: Place,
    key: &str,
    release: Release,
) -> (AppSettings, String) {
    let known = known(settings, platform);
    let boxes = exits(settings, platform);
    let cuts = |exit: &&Exit| {
        exit.from == known.free && exit.on == On::Press && has(exit, Action::StartInstruction)
    };
    let cut = boxes.iter().find(cuts).expect("a cut").clone();
    let cut_key = cut.keys.clone().unwrap();
    let spoken = spoken_end(settings, platform).expect("an end of the instruction");
    let mut next = 0;
    let mut new = || {
        next += 1;
        Target::New(next)
    };
    let mut edits = Vec::new();
    let home = match place {
        Place::AtRest => REST_,
        Place::InAState => {
            let two = new();
            edits.push(exit(REST_, On::Press, SWITCH, two.clone()));
            edits.push(exit(two.clone(), On::Press, SWITCH, REST_));
            two
        }
    };
    let down = new();
    edits.push(doing(
        exit(home.clone(), On::Press, key, down.clone()),
        &[Action::StartRecording],
    ));
    let mut recordings = vec![down.clone()];
    match release {
        Release::HasNoBox => edits.push(ending(down.clone(), key, home.clone(), &known.end)),
        Release::Ends => edits.push(letting_go(down.clone(), key, home.clone(), &known.end)),
        Release::LeadsOn | Release::EndsHeld => {
            let up = new();
            edits.push(exit(down.clone(), On::Release, key, up.clone()));
            edits.push(ending(up.clone(), key, home.clone(), &known.end));
            recordings.push(up);
            if release == Release::EndsHeld {
                let held = new();
                edits.push(exit(down.clone(), On::Time, key, held.clone()));
                edits.push(letting_go(held.clone(), key, home.clone(), &known.end));
                recordings.push(held);
            }
        }
    }
    let instruction = new();
    for recording in recordings {
        edits.push(ending(recording, &cut_key, instruction.clone(), &cut));
    }
    edits.push(ending(instruction, key, home, &spoken));
    let settings = edited(settings, DEFAULT_PROFILE_ID, edits, platform);
    (settings, cut_key)
}

fn stories(key: &str, cut: &str, platform: KeyPlatform) -> Vec<(&'static str, Vec<Move>)> {
    let with = beside(key, cut, platform);
    let down = |ms: u64, key: &str| (ms, true, key.to_string());
    let up = |ms: u64, key: &str| (ms, false, key.to_string());
    let first = down(0, key);
    let all = vec![
        ("tapped", vec![first.clone(), up(50, key)]),
        ("held", vec![first.clone(), up(LONG, key)]),
        (
            "tapped, instruction beside",
            vec![first.clone(), down(50, &with), up(50, &with), up(50, key)],
        ),
        (
            "held, instruction beside",
            vec![
                first.clone(),
                down(LONG, &with),
                up(50, &with),
                up(LONG, key),
            ],
        ),
        (
            "tapped, instruction after",
            vec![first, up(50, key), down(LONG, cut), up(50, cut)],
        ),
    ];
    let and_an_end = |(name, mut moves): (&'static str, Vec<Move>)| {
        moves.extend([down(LONG, key), up(50, key)]);
        (name, moves)
    };
    all.into_iter().map(and_an_end).collect()
}

/// Beside ⌥F8, which no hold shortcut has the modifiers of, ⌥⇥ stays the app's
/// in front, wherever that start is drawn and whatever its release does; ⌃⇥
/// counts beside ⌃F8, as it does beside ⌃Space.
#[test]
fn a_start_drawn_by_hand_does_what_it_does_today() {
    let mut differ = Vec::new();
    let (mut played, mut to_the_app, mut cut) = (0, 0, 0);
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let machine = format!("{} with {}", system_name(platform), library_name(library));
            let factory = factory(platform, library);
            for place in [Place::AtRest, Place::InAState] {
                for key in ["ctrl+f8", "alt+f8"] {
                    for release in [
                        Release::HasNoBox,
                        Release::LeadsOn,
                        Release::Ends,
                        Release::EndsHeld,
                    ] {
                        let (settings, cuts) = drawn(&factory, platform, place, key, release);
                        let mut desks = both(&settings, platform, library);
                        if place == Place::InAState {
                            for desk in &mut desks {
                                desk.tap(SWITCH);
                                desk.until(desk.now + LONG);
                                desk.did();
                                desk.reached();
                            }
                        }
                        let with = beside(key, &cuts, platform);
                        for (story, moves) in stories(key, &cuts, platform) {
                            let [today, now] = desks.clone().map(|mut desk| {
                                let told = plays(&mut desk, &moves);
                                told
                            });
                            played += 1;
                            let pressed = today.iter().find(|one| {
                                story.contains("beside") && one.starts_with(&format!("{with} down"))
                            });
                            if let Some(pressed) = pressed {
                                to_the_app +=
                                    usize::from(pressed.contains(&format!("the app [\"{with}\"]")));
                                cut += usize::from(pressed.contains("instruction"));
                            }
                            if today != now {
                                differ.push(format!(
                                    "{machine}, {place:?}, {key}, {release:?}, {story}:\n  \
                                     today {today:#?}\n  now {now:#?}"
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(played, 480);
    assert!(to_the_app > 0 && cut > 0, "{to_the_app}, {cut}");
    assert!(
        differ.is_empty(),
        "{} of {played} differ:\n{}",
        differ.len(),
        differ.join("\n")
    );
}

// ---- Boxes taken away --------------------------------------------------------

/// ⌃⇥ goes on to the instruction beside ⌃Space, in both runs, once the boxes
/// of its release are gone, and where only a state of its own still starts with
/// it. (Linux has no key for a recording alone.)
#[test]
fn beside_a_hold_shortcut_the_instruction_s_key_counts_whatever_box_is_gone() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows] {
        for library in LIBRARIES {
            let machine = format!("{} with {}", system_name(platform), library_name(library));
            let factory = factory(platform, library);
            let known = known(&factory, platform);
            let boxes = exits(&factory, platform);
            let start = boxes
                .iter()
                .find(|exit| {
                    exit.from == REST
                        && exit.on == On::Press
                        && exit.keys.as_ref() == Some(&known.key)
                })
                .unwrap();
            let goes = |exit: &&Exit| exit.from == start.to && exit.on == On::Release;
            let releases = boxes.iter().filter(goes);
            let remove = |exit: &Exit| Edit::RemoveExit {
                exit: exit.id.clone(),
            };
            let no_release: Vec<Edit> = releases.map(remove).collect();
            assert!(!no_release.is_empty(), "{machine}");
            let elsewhere = vec![
                exit(REST_, On::Press, SWITCH, TWO),
                exit(TWO, On::Press, SWITCH, REST_),
                doing(
                    exit(TWO, On::Press, &known.key, Target::Circle(start.to)),
                    &[Action::StartRecording],
                ),
                remove(start),
            ];
            for (what, edits, first) in [
                ("no release", no_release, None),
                ("no start at rest", elsewhere, Some(SWITCH)),
            ] {
                let settings = edited(&factory, DEFAULT_PROFILE_ID, edits, platform);
                let with = beside(&known.key, "tab", platform);
                let told = both(&settings, platform, library).map(|mut desk| {
                    if let Some(first) = first {
                        desk.tap(first);
                        desk.until(desk.now + LONG);
                    }
                    let moves = [(0, true, known.key.clone()), (50, true, with.clone())];
                    plays(&mut desk, &moves)
                });
                assert_eq!(told[0], told[1], "{machine}, {what}");
                let pressed = &told[0][1];
                assert!(
                    pressed.contains("instruction"),
                    "{machine}, {what}: {told:#?}"
                );
            }
        }
    }
}

// ---- Every workflow there is -------------------------------------------------

/// The instruction's key beside every start at rest, at once and once it is
/// held, in the workflows DanyWhere brings along, those of the kept settings
/// files and those of the page's tests: as today, but that a press that does
/// nothing there reaches the app in front, which today is taken from it (5 in
/// `side_by_side/meant.rs`).
#[test]
fn beside_every_start_the_instruction_s_key_does_what_it_does_today() {
    let mut all = holding::settings_of_templates_and_files();
    let drawn = by_hand::settings_after_each_change().into_iter();
    all.extend(drawn.map(|(name, settings)| (name, settings, KeyPlatform::Macos)));
    let (mut played, mut cut, mut given_back, mut differ) = (0, 0, 0, Vec::new());
    for (name, settings, platform) in &all {
        for library in LIBRARIES {
            let mut settings = settings.clone();
            settings.keyboard_implementation = library;
            let layers = settings.profiles.iter().map(|one| Some(one.id.clone()));
            for layer in std::iter::once(None).chain(layers) {
                let keys = {
                    let profiles = &mut settings.profiles.iter();
                    let of = profiles.find(|one| Some(&one.id) == layer.as_ref());
                    crate::app_profiles::with_values(&settings, of.map(|one| &one.values))
                };
                let kept = app::workflow_for(false, &keys, *platform, library);
                if !kept.runs {
                    continue;
                }
                let presses = kept.made.workflow.exits.iter();
                let presses: Vec<&Exit> = presses.filter(|exit| exit.on == On::Press).collect();
                let of = |is: &dyn Fn(&&&Exit) -> bool| -> std::collections::BTreeSet<String> {
                    let some = presses.iter().filter(is);
                    some.filter_map(|exit| exit.keys.clone()).collect()
                };
                let starts = of(&|exit| exit.from == REST && !kept.idle.contains(&exit.to));
                let cuts = of(&|exit| exit.from != REST && has(exit, Action::StartInstruction));
                let readable = |keys: &&String| keys.parse::<Hotkey>().is_ok();
                let mut desks = both(&settings, *platform, library);
                for desk in &mut desks {
                    desk.profile(layer.as_deref());
                }
                for start in starts.iter().filter(readable) {
                    // A finger can't press what is down already.
                    let free = |keys: &&String| !same_key(start, keys);
                    for cuts_with in cuts.iter().filter(readable).filter(free) {
                        let with = beside(start, cuts_with, *platform);
                        for ms in [50, LONG] {
                            let moves = [(0, true, start.clone()), (ms, true, with.clone())];
                            // What the first press does is no matter here.
                            let told = desks.clone().map(|mut desk| {
                                let told = plays(&mut desk, &moves);
                                told[1].clone()
                            });
                            played += 1;
                            cut += usize::from(told[0].contains("instruction"));
                            let nothing = format!("{with} down: did [], the app []");
                            let theirs = format!("{with} down: did [], the app [\"{with}\"]");
                            if told[0].starts_with(&nothing) && told[1].starts_with(&theirs) {
                                given_back += 1;
                            } else if told[0] != told[1] {
                                differ.push(format!(
                                    "{name}, {platform:?}, {library:?}, {layer:?}, {start}, {ms} \
                                     ms:\n  today {}\n  now   {}",
                                    told[0], told[1]
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(
        cut > 100 && given_back < played / 10,
        "{played}, {cut}, {given_back}"
    );
    assert!(
        differ.is_empty(),
        "{} of {played} differ:\n{}",
        differ.len(),
        differ.join("\n")
    );
}

// ---- A command from outside --------------------------------------------------

/// A dictation begun by a key while the one before was at work, which the
/// coordinator's run doesn't follow: `toggle` ends it where the state it is in
/// has the command, also where no box waits for its key's release, which is
/// down in that state and up in it (`workflow::commands::drawn_in`). Only
/// whether the hold time passed while the key is down it can't tell, as ever:
/// there either state's command ends it.
#[test]
fn a_command_ends_a_recording_that_waited_where_its_state_has_the_command() {
    use crate::workflow::TOGGLE;
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let key = "alt+f8";
    let factory = factory(platform, library);
    let known = known(&factory, platform);
    let boxes = exits(&factory, platform);
    let commands = |exit: &&Exit| exit.on == On::Command && exit.from != REST;
    let toggles = |exit: &&Exit| exit.keys.as_deref() == Some(TOGGLE);
    let ends = boxes.iter().filter(commands).find(toggles).unwrap();
    let mut ended = 0;
    for (release, states) in [
        (Release::HasNoBox, 1),
        (Release::LeadsOn, 2),
        (Release::Ends, 1),
        (Release::EndsHeld, 3),
    ] {
        for drawn in 0_u32..1 << states {
            // The state while the key is down, once it is up, and held.
            let [down, up, held] = [1, 2, 3].map(Target::New);
            let has_it = |state: u32| drawn & (1 << state) != 0;
            let mut edits = vec![doing(
                exit(REST_, On::Press, key, down.clone()),
                &[Action::StartRecording],
            )];
            match release {
                Release::HasNoBox => edits.push(ending(down.clone(), key, REST_, &known.end)),
                Release::Ends => edits.push(letting_go(down.clone(), key, REST_, &known.end)),
                Release::LeadsOn | Release::EndsHeld => {
                    edits.push(exit(down.clone(), On::Release, key, up.clone()));
                    edits.push(ending(up.clone(), key, REST_, &known.end));
                }
            }
            if release == Release::EndsHeld {
                edits.push(exit(down.clone(), On::Time, key, held.clone()));
                edits.push(letting_go(held.clone(), key, REST_, &known.end));
            }
            for (state, target) in (0..states).zip([down, up, held]) {
                let mut command = ending(target, TOGGLE, REST_, ends);
                if let Edit::AddExit { on, .. } = &mut command {
                    *on = On::Command;
                }
                edits.extend(has_it(state).then_some(command));
            }
            // The factory's own recordings have none, which would say so too.
            edits.extend(boxes.iter().filter(commands).map(|exit| Edit::RemoveExit {
                exit: exit.id.clone(),
            }));
            let settings = edited(&factory, DEFAULT_PROFILE_ID, edits, platform);
            for (goes_up, wait) in [(false, 50), (false, LONG), (true, 50)] {
                if goes_up && release == Release::Ends {
                    continue;
                }
                let is_long = wait == LONG;
                let state = match release {
                    Release::LeadsOn | Release::EndsHeld if goes_up => 1,
                    Release::EndsHeld if is_long => 2,
                    _ => 0,
                };
                let cant_tell = release == Release::EndsHeld && !goes_up;
                let expected = [
                    has_it(state) || cant_tell && (has_it(0) || has_it(2)),
                    has_it(state),
                ];
                let told = both(&settings, platform, library).map(|mut desk| {
                    desk.busy = true;
                    desk.tap(&known.key);
                    desk.until(desk.now + LONG);
                    desk.tap(&known.key);
                    desk.until(desk.now + 200);
                    desk.press(key);
                    desk.until(desk.now + 40);
                    if goes_up {
                        desk.release(key);
                        desk.until(desk.now + 40);
                    }
                    desk.finish();
                    desk.until(desk.now + wait);
                    assert!(desk.records(), "{release:?}");
                    desk.commanded(TOGGLE);
                    !desk.records()
                });
                let what = format!("{release:?}, {drawn:b}, up {goes_up}, {wait} ms");
                assert_eq!(told, expected, "{what}: today, by the rules");
                ended += usize::from(told[0]);
            }
        }
    }
    assert!(ended > 20, "{ended}");
}
