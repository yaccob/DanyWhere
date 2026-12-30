//! A key renamed everywhere, as the page's button does it
//! ([`Edit::RenameKey`]): every dictation begins and ends with the new key as
//! it did with the old one, and leaves the workflow where it left it. A state
//! that only waits for the renamed key to go up is on the way to rest as
//! before (`workflow::change::still_waiting`); taken for one a person stays
//! in, the overlay and the tray would name it after a dictation, and Linux
//! would register other keys during a recording.

use std::sync::Arc;

use super::new::New;
use super::play::{played, settled};
use super::{sequences, setups, told, Setup, Stands};
use crate::append_text::KeyPlatform::{self, Linux, Macos, Windows};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::KeyboardImplementation::HandyKeys;
use crate::workflow::edit::Edit;
use crate::workflow::stored;

const START: &str = "ctrl+space";
const END: &str = "return";

/// Each is where a key goes up last that another key's end or a command left
/// down, or where one is down as the next dictation begins.
const PLAYED: [&str; 7] = [
    "0 press K, 1500 release K, 2000 finished",
    "0 press K, 800 press E, 900 release E, 1500 release K, 1600 press K, 1660 release K",
    "0 press K, 800 command toggle, 1500 release K, 1600 press K, 1660 release K",
    "0 press K, 800 escape, 1500 release K, 1550 press K, 1600 release K",
    "0 press K, 60 release K, 1000 press E, 1060 release E, 2000 finished, 2500 press K, 2560 release K",
    "0 press K, 60 release K, 1000 press E, 1100 press K, 1160 release K, 1300 release E",
    "0 press K, 60 release K, 1000 press K, 1060 release K, 1100 press K, 1160 release K",
];

/// What is seen of `words`, step by step, and how things stand, but for the
/// keys that are registered; `start` and `end` called by what they are.
fn does(setup: &Arc<Setup>, words: &str, [start, end]: [&str; 2]) -> Vec<(Vec<String>, Stands)> {
    let words = words.replace('K', "<K>").replace('E', "<E>");
    let words = words.replace("<K>", start).replace("<E>", end);
    let sequence = sequences::sequence(setup, "", &words);
    let called = |text: String| text.replace(start, "K").replace(end, "E");
    let moments = settled(&played::<New>(&sequence)).into_iter();
    let step = moments.map(|moment| {
        let seen = moment.seen.iter().map(|seen| called(told::seen(seen)));
        let keys = Vec::new();
        let stands = Stands {
            keys,
            ..moment.stands
        };
        (seen.collect(), stands)
    });
    step.collect()
}

fn renamed(setup: &Setup, from: &str, to: &str) -> Arc<Setup> {
    let mut settings = setup.settings.clone();
    let edit = Edit::RenameKey {
        from: from.to_string(),
        to: to.to_string(),
    };
    let platform = setup.platform;
    stored::change_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform).unwrap();
    stored::settle(&mut settings, platform, None);
    setups::setup("renamed", platform, setup.library, settings)
}

#[test]
fn with_a_key_renamed_every_dictation_is_as_before() {
    let start: (&str, [&str; 2]) = (START, ["ctrl+f11", END]);
    let end: (&str, [&str; 2]) = (END, [START, "f12"]);
    let cases: [(KeyPlatform, &[_]); 3] = [
        (Macos, &[start, end]),
        (Windows, &[start]),
        // Return begins nothing there without a modifier, and so ends nothing.
        (Linux, &[start]),
    ];
    let mut otherwise = Vec::new();
    for (platform, renames) in cases {
        let values = crate::workflow::tests::users_keys::users_keys();
        let before = setups::of_lists("the user's keys", platform, HandyKeys, &values);
        for (from, keys) in renames {
            let to = if *from == START { keys[0] } else { keys[1] };
            let after = renamed(&before, from, to);
            for words in PLAYED {
                let (was, is) = (
                    does(&before, words, [START, END]),
                    does(&after, words, *keys),
                );
                assert!(was.iter().any(|(seen, _)| !seen.is_empty()), "{words}");
                if let Some(at) = (0..was.len()).find(|at| was.get(*at) != is.get(*at)) {
                    let (was, is) = (&was[at], is.get(at));
                    otherwise.push(format!(
                        "{}, {from} is {to}: {words}\n  before {was:?}\n  after  {is:?}",
                        before.name
                    ));
                }
            }
        }
    }
    let count = otherwise.len();
    assert!(otherwise.is_empty(), "{count}\n{}", otherwise.join("\n"));
}
