//! Where another key or another profile leads on: a box for any other key,
//! with one of the key's own in the state behind it, a command from outside
//! once another app is in front, and the instruction's box on another key.

use super::lost::came_of;
use super::new::New;
use super::play::{played, Moment};
use super::proof::computers;
use super::sequences::sequence;
use super::today::Today;
use super::{setups, told, Seen, Sequence};

/// What becomes of the dictations of `sequence`, and how it all stands at its
/// end: recorded, the microphone, and the state.
fn comes_to<F: super::Flow>(sequence: &Sequence) -> String {
    let moments = played::<F>(sequence);
    let came = came_of(&sequence.events, &moments);
    let last = &moments.last().expect("something was played").stands;
    let (records, state) = (last.records, last.state.as_deref().unwrap_or("rest"));
    format!(
        "{came:?}, then {records:?}, microphone {}, {state}",
        last.microphone
    )
}

/// The keys that reached the app in front.
fn reached(moments: &[Moment]) -> Vec<&str> {
    let seen = moments.iter().flat_map(|one| &one.seen);
    let keys = seen.filter_map(|seen| match seen {
        Seen::ToApp(keys) => Some(keys.as_str()),
        _ => None,
    });
    keys.collect()
}

/// ⌃X records, secretly or not, any other key leads out of that to a state in
/// which ⌃G has a box of its own, and letting go of ⌃X leads there too or to
/// rest. Out of a secret recording ⌃G does what it does where letting go of ⌃X
/// leads (`other` in `workflow-rules.json`), out of one that shows it only ends
/// it; and every computer does what it does today.
#[test]
fn another_key_does_out_of_a_secret_recording_what_it_does_where_a_tap_leads() {
    let mut otherwise = Vec::new();
    let (mut count, mut more) = (0, 0);
    for (platform, library) in computers() {
        let made = |secret| setups::with_a_box_behind(platform, library, secret);
        for setup in made(true).iter().chain(&made(false)) {
            for words in [
                "0 press ctrl+x, 60 press ctrl+g, 120 release ctrl+g, 180 release ctrl+x",
                "0 press ctrl+x, 60 press ctrl+g, 120 release ctrl+x, 180 release ctrl+g",
                "0 press ctrl+x, 60 press ctrl+g, 600 release ctrl+g, 660 release ctrl+x",
                "0 press ctrl+x, 500 press ctrl+g, 560 release ctrl+g, 620 release ctrl+x",
                "0 press ctrl+x, 60 release ctrl+x, 120 press ctrl+g, 180 release ctrl+g",
            ] {
                let sequence = sequence(setup, "", &format!("{words}, 1500 finished"));
                let (today, new) = (comes_to::<Today>(&sequence), comes_to::<New>(&sequence));
                count += 1;
                let (old_moments, moments) = (played::<Today>(&sequence), played::<New>(&sequence));
                let (old_front, front) = (reached(&old_moments), reached(&moments));
                // Once ⌃X is held, ⌃G does nothing, and is the app's in front
                // (`taken`); today nobody gets it.
                let held = words.contains("500 press");
                if held || !setup.name.starts_with("secret") {
                    more += usize::from(front != old_front);
                } else if front != old_front {
                    otherwise.push(format!(
                        "{}: {words}: in front today {old_front:?}, new {front:?}",
                        setup.name
                    ));
                }
                if new != today {
                    otherwise.push(format!(
                        "{}: {words}\n  today {today}\n  new   {new}",
                        setup.name
                    ));
                }
            }
        }
    }
    println!("{count} sequences, {more} meant to reach the app in front otherwise");
    let told = otherwise.join("\n");
    assert!(
        otherwise.is_empty(),
        "{} of {count} otherwise\n{told}",
        otherwise.len()
    );
}

/// The user's keys record, an app with the factory's comes to the front, and a
/// command from outside ends the recording there, or the other way round: the
/// text comes out as it does today, with the same prompt and the same keys
/// after it.
#[test]
fn a_command_in_another_profile_ends_as_today() {
    let ends = |moments: Vec<Moment>| -> Vec<String> {
        let seen = moments.iter().flat_map(|one| &one.seen);
        let ends = seen.filter(|one| matches!(one, Seen::Ends(_)));
        ends.map(told::seen).collect()
    };
    let factory = setups::FACTORY.0;
    let mut otherwise = Vec::new();
    let mut count = 0;
    for (platform, library) in computers() {
        let setup = setups::users_and_factory(platform, library);
        let start = match platform {
            crate::append_text::KeyPlatform::Linux => "ctrl+alt+space",
            _ => "ctrl+space",
        };
        for command in ["toggle", "toggle_post_process"] {
            for words in [
                format!("0 press ctrl+space, 60 release ctrl+space, 1000 profile {factory}"),
                format!("0 press ctrl+space, 1000 profile {factory}"),
                format!("0 press ctrl+return, 1000 profile {factory}"),
                format!("0 command {command}, 1000 profile {factory}"),
                format!("0 press ctrl+space, 60 release ctrl+space, 500 press tab, 560 release tab, 1000 profile {factory}"),
                format!("0 profile {factory}, 100 press {start}, 160 release {start}, 1000 profile defaults"),
                format!("0 profile {factory}, 100 press {start}, 1000 profile defaults"),
                format!("0 profile {factory}, 100 command {command}, 1000 profile defaults"),
            ] {
                let words = format!("{words}, 1500 command {command}");
                let sequence = sequence(&setup, "", &words);
                let today = ends(played::<Today>(&sequence));
                let new = ends(played::<New>(&sequence));
                count += 1;
                if new != today {
                    otherwise.push(format!(
                        "{platform:?} {library:?}: {words}\n  today {today:?}\n  new   {new:?}"
                    ));
                }
            }
        }
    }
    println!("{count} sequences, {} otherwise", otherwise.len());
    let told = otherwise.join("\n");
    assert!(
        otherwise.is_empty(),
        "{} of {count} otherwise\n{told}",
        otherwise.len()
    );
}

/// The instruction's box lies on F5, the lists still have ⇥ for it. Once the
/// start key is up, F5 with its modifiers is no key of the workflow, as today:
/// it reaches the app in front, and the text is recorded on; F5 alone goes on to
/// the instruction. (While the start key is held it counts with them, as drawn:
/// A in [`super::meant`].)
#[test]
fn an_instruction_s_box_on_another_key_counts_with_no_modifiers_of_a_key_that_is_up() {
    let mut otherwise = Vec::new();
    let mut count = 0;
    for (platform, library) in computers() {
        let key = match platform {
            crate::append_text::KeyPlatform::Linux => "ctrl+alt+space",
            _ => "ctrl+space",
        };
        let with = key.replace("space", "f5");
        for start in [None, Some("alt+f8")] {
            let setup = setups::instruction_on_f5(platform, library, start);
            for first in std::iter::once(key).chain(start) {
                for (at, cuts) in [
                    (150, &with),
                    (300, &with),
                    (1000, &with),
                    (1000, &"f5".into()),
                ] {
                    let mut words = format!(
                        "0 press {first}, 100 release {first}, {at} press {cuts}, {} release {cuts}",
                        at + 60
                    );
                    // F8 does nothing in the instruction, which is 5.
                    if *cuts == with || first == key {
                        words +=
                            &format!(", 2000 press {first}, 2060 release {first}, 2500 finished");
                    }
                    let sequence = sequence(&setup, "", &words);
                    let of = |moments: Vec<Moment>| {
                        let last = moments.last().map(|last| last.stands.records);
                        let seen = moments.iter().flat_map(|one| &one.seen);
                        (seen.map(told::seen).collect::<Vec<_>>(), last)
                    };
                    let today = of(played::<Today>(&sequence));
                    let new = of(played::<New>(&sequence));
                    count += 1;
                    if new != today {
                        otherwise.push(format!(
                            "{}: {words}\n  today {today:?}\n  new   {new:?}",
                            setup.name
                        ));
                    }
                }
            }
        }
    }
    println!("{count} sequences, {} otherwise", otherwise.len());
    let told = otherwise.join("\n");
    assert!(
        otherwise.is_empty(),
        "{} of {count} otherwise\n{told}",
        otherwise.len()
    );
}

/// In the instruction its key does nothing, and reaches no app either, where it
/// would leave the field the text is for: neither alone nor with the modifiers of
/// the start key, held still or tapped long ago.
#[test]
fn the_instruction_s_key_pressed_again_reaches_no_app() {
    let mut otherwise = Vec::new();
    let mut count = 0;
    for (platform, library) in computers() {
        let linux = platform == crate::append_text::KeyPlatform::Linux;
        let factory = (setups::as_new(platform, library), "ctrl+space", "ctrl+tab");
        let users = setups::users_and_factory(platform, library);
        let users = [
            (users.clone(), "ctrl+space", "ctrl+tab"),
            (users, "ctrl+shift+return", "ctrl+shift+tab"),
        ];
        // Linux has no instruction key of the factory's.
        let all = users.into_iter().chain((!linux).then_some(factory));
        for (setup, start, with) in all {
            for words in [
                format!("0 press {start}, 1000 press {with}, 1060 release {with}, 1500 press {with}, 1560 release {with}, 2500 release {start}"),
                format!("0 press {start}, 60 release {start}, 1000 press tab, 1060 release tab, 1500 press {with}, 1560 release {with}"),
                format!("0 press {start}, 1000 press {with}, 1060 release {with}, 1200 release {start}, 1500 press {with}, 1560 release {with}"),
                format!("0 press {start}, 1000 press {with}, 1060 release {with}, 1500 press tab, 1560 release tab, 2500 release {start}"),
            ] {
                let sequence = sequence(&setup, "", &format!("{words}, 3000 finished"));
                let (today, new) = (played::<Today>(&sequence), played::<New>(&sequence));
                count += 1;
                if reached(&today) != reached(&new) {
                    otherwise.push(format!(
                        "{}: {words}\n  today {:?}\n  new   {:?}",
                        setup.name,
                        reached(&today),
                        reached(&new)
                    ));
                }
            }
        }
    }
    println!("{count} sequences, {} otherwise", otherwise.len());
    let told = otherwise.join("\n");
    assert!(
        otherwise.is_empty(),
        "{} of {count} otherwise\n{told}",
        otherwise.len()
    );
}
