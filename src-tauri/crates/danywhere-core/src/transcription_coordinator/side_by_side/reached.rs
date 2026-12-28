//! Sequences for the lines of today's flow that no other sequence reaches,
//! as `scripts/flow-coverage.ts` told them, each as short as was found, on
//! the workflow it needs. And a way to try others without a build
//! ([`from_file`]).

use std::sync::{Arc, OnceLock};

use serde_json::{json, Value};

use super::super::workflow_proof::{library_name, system_name, LIBRARIES, SYSTEMS};
use super::sequences::{nr, sequence, Group};
use super::setups::*;
use super::{Sequence, Setup};
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation::{self, HandyKeys};
use crate::workflow::{stored, Exit};

type Make = fn(KeyPlatform, KeyboardImplementation) -> Arc<Setup>;

/// The workflows by the names the files call them.
const SETUPS: &[(&str, Make)] = &[
    ("factory", as_new),
    ("changes-app", |platform, library| {
        changes_app(&as_new(platform, library))
    }),
    ("users", users),
    ("option-space-and-back", option_space),
    ("option-space-and-space", option_and_space),
    ("f9-and-t", f9_and_t),
    ("while-down", while_down),
    ("two-ways-in", two_ways_in),
    ("starts-at-release", starts_at_release),
    ("instructs-once-held", instructs_once_held),
    ("f8-in-the-instruction", f8_in_the_instruction),
    ("with-an-error", with_an_error),
    ("secret", secret),
    ("hold-runs-on", hold_runs_on),
    ("no-key-ends", no_key_ends),
    ("never-shows", never_shows),
    ("tap-undrawn", tap_undrawn),
    ("drawn-open", drawn_open),
    ("starts-openly", starts_openly),
    ("ends-if-tapped", ends_if_tapped),
    ("hold-instructs", hold_instructs),
    ("drawn-secret", drawn_secret),
    ("held-elsewhere", held_elsewhere),
];

/// Workflows drawn on an empty page, by the names the files call them: a box
/// each, the state it leaves, what it is on, the state it leads to and what
/// it does ([`steps`]). 0 is rest.
const DRAWN: &[(&str, &str)] = &[
    (
        "f8-taps",
        "0 press ctrl+f8 1 starts; 1 press ctrl+f8 0 ends",
    ),
    (
        "f8-or-f7-holds",
        "0 press ctrl+f8 1 starts; 1 release ctrl+f8 0 ends; \
         0 press ctrl+f7 2 starts; 2 release ctrl+f7 0 ends",
    ),
    (
        "f8-holds-f7-too-and-cuts",
        "0 press ctrl+f8 1 starts; 1 release ctrl+f8 0 ends; 1 press ctrl+f7 2 cuts; \
         2 release ctrl+f7 0 sends; 0 press ctrl+f7 3 starts; 3 release ctrl+f7 0 ends",
    ),
    (
        "f7-cuts-or-ends",
        "0 press ctrl+f8 1 starts; 1 release ctrl+f8 2; 1 press ctrl+f7 3 cuts; \
         2 press ctrl+f7 0 ends; 3 press ctrl+f7 0 sends",
    ),
    (
        "f7-ends-or-cuts",
        "0 press ctrl+f8 1 starts; 1 release ctrl+f8 2; 1 press ctrl+f7 0 ends; \
         2 press ctrl+f7 3 cuts; 3 release ctrl+f7 4; 4 press ctrl+f7 0 sends; \
         3 press ctrl+f6 0 sends",
    ),
    (
        "f7-instructs",
        "0 press ctrl+f7 1 instructs; 1 press ctrl+f7 0 sends",
    ),
    (
        "f7-or-a-command-instructs",
        "0 command toggle 1 instructs; 1 command toggle 0 sends; \
         0 press ctrl+f7 1 instructs; 1 press ctrl+f7 0 sends",
    ),
    ("j-ends", "0 press ctrl+f8 1 starts; 1 press j 0 ends"),
    (
        "j-ends-f7-cuts",
        "0 press ctrl+f8 1 starts; 1 press j 0 ends; 1 press ctrl+f7 2 cuts; 2 press j 0 sends",
    ),
    (
        "in-a-state-f8-holds",
        "0 press ctrl+f9 1; 1 press ctrl+f9 0; 1 press ctrl+f8 2 starts; 2 release ctrl+f8 1 ends",
    ),
    (
        "in-a-state-f7-ends",
        "0 press ctrl+f9 1; 1 press ctrl+f9 0; 1 press ctrl+f8 2 starts; 2 press ctrl+f7 1 ends",
    ),
    (
        "in-a-state-f8-ends-f7-cuts",
        "0 press ctrl+f9 1; 1 press ctrl+f9 0; 1 press ctrl+f8 2 starts; \
         2 press ctrl+f8 1 ends; 2 press ctrl+f7 3 cuts; 3 press ctrl+f8 1 sends",
    ),
    (
        "in-a-state-f8-instructs",
        "0 press ctrl+f9 1; 1 press ctrl+f9 0; 1 press ctrl+f8 2 instructs; \
         2 release ctrl+f8 1 sends",
    ),
    (
        "in-a-state-fn",
        "0 press ctrl+f9 1; 1 press ctrl+f9 0; 1 press fn+f8 2 starts; 2 press ctrl+f9 1 ends",
    ),
    (
        "held-into-a-state",
        "0 press ctrl+f9 1; 1 time ctrl+f9 2; 1 release ctrl+f9 0; 2 press ctrl+f9 0; \
         2 press ctrl+f8 3 starts; 3 press ctrl+f8 2 ends",
    ),
    (
        "starts-once-held",
        "0 press ctrl+f9 1; 1 time ctrl+f9 2 starts; 1 release ctrl+f9 0; \
         2 release ctrl+f9 0 ends",
    ),
    (
        "instructs-from-rest-once-held",
        "0 press ctrl+f9 1; 1 time ctrl+f9 2 instructs; 1 release ctrl+f9 0; \
         2 release ctrl+f9 0 sends",
    ),
    (
        "modifiers-lead-back",
        "0 press ctrl+shift+f8 1; 1 release ctrl+shift 0; 1 press ctrl+f7 2 starts; \
         2 press ctrl+f7 0 ends",
    ),
];

/// The workflow [`DRAWN`] calls "j-ends".
pub(super) fn a_letter_ends(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    setup_named("j-ends", platform, library)
}

/// The sequences of a group, each with its name.
type Named = &'static [(&'static str, &'static str)];

/// The groups, each a workflow with its sequences.
const REACHED: &[(&str, &str, Named)] = &[
    (
        "another app holds the keys",
        "users",
        &[
            (
                "tapped, then the end key, then the start's",
                "0 press ctrl+space, 60 release ctrl+space, 500 keys taken by another app, 1000 press return, 1060 release return, 1500 press ctrl+space, 1560 release ctrl+space, 2000 finished, 2500 keys free again, 3000 press ctrl+space, 3060 release ctrl+space",
            ),
            (
                "held, its release reported",
                "0 press ctrl+space, 500 keys taken by another app, 1000 release ctrl+space, 1500 finished",
            ),
            (
                "held, its release lost, and pressed again",
                "0 press ctrl+space, 500 keys taken by another app, 1000 lose the release of ctrl+space, 2000 press ctrl+space, 2060 release ctrl+space, 3000 finished",
            ),
            (
                "a plain hold key, its release lost, and the keys free again",
                "0 press space, 500 keys taken by another app, 1000 lose the release of space, 2000 keys free again, 3000 press space, 3060 release space, 4000 finished",
            ),
            (
                "taken at rest, a tap, a tap",
                "0 keys taken by another app, 500 press ctrl+space, 560 release ctrl+space, 1500 press ctrl+space, 1560 release ctrl+space, 2500 finished",
            ),
            (
                "taken while one is worked on, and a tap",
                "0 press ctrl+space, 60 release ctrl+space, 1000 press return, 1060 release return, 1100 keys taken by another app, 1200 press ctrl+space, 1260 release ctrl+space, 2000 finished, 2500 press ctrl+space, 2560 release ctrl+space, 3000 finished",
            ),
        ],
    ),
    (
        "releases nobody reports, and sleep",
        "users",
        &[
            (
                "asleep while it records",
                "0 press ctrl+space, 60 release ctrl+space, 500 away, 5000 press return, 5060 release return, 6000 finished",
            ),
            (
                "asleep while a key holds, its release lost",
                "0 press ctrl+space, 500 away, 600 lose the release of ctrl+space, 5000 press ctrl+space, 5060 release ctrl+space, 6000 press return, 6060 release return, 7000 finished",
            ),
            (
                "a plain hold key's release lost, and the end key",
                "0 press space, 1000 lose the release of space, 2000 press return, 2060 release return, 3000 finished",
            ),
            (
                "the end key's release lost, and the next dictation",
                "0 press ctrl+space, 60 release ctrl+space, 1000 press return, 1060 lose the release of return, 2000 finished, 3000 press ctrl+space, 3060 release ctrl+space, 4000 press return, 4060 release return, 5000 finished",
            ),
            (
                "the instruction's key's release lost, and the end key",
                "0 press ctrl+space, 60 release ctrl+space, 500 press tab, 1000 lose the release of tab, 2000 press return, 2060 release return, 3000 finished",
            ),
        ],
    ),
    (
        "services beside the keys",
        "users",
        &[
            (
                "a service starts one while one is worked on",
                "0 press ctrl+space, 60 release ctrl+space, 1000 press return, 1060 release return, 1200 service starts one, 2000 finished, 3000 press return, 3060 release return, 4000 finished",
            ),
            (
                "a service ends one a key holds",
                "0 press ctrl+space, 1000 service ends it, 1500 release ctrl+space, 2000 finished, 3000 press ctrl+space, 3060 release ctrl+space",
            ),
            (
                "a service starts one, a key ends it",
                "0 service starts one, 1000 press return, 1060 release return, 1500 finished",
            ),
            (
                "a service starts one, the start's key",
                "0 service starts one, 1000 press ctrl+space, 1060 release ctrl+space, 1500 finished",
            ),
            (
                "a service while a start waits",
                "0 press ctrl+space, 60 release ctrl+space, 1000 press return, 1060 release return, 1200 press ctrl+space, 1260 release ctrl+space, 1500 service ends it, 2000 finished",
            ),
        ],
    ),
    (
        "a field of DanyWhere's own beside the keys",
        "users",
        &[
            (
                "its button while a key holds",
                "0 press ctrl+space, 500 field's button, 1000 release ctrl+space, 1500 finished",
            ),
            (
                "its button while one is worked on, and the end key",
                "0 press ctrl+space, 60 release ctrl+space, 1000 press return, 1060 release return, 1200 field's button, 2000 finished, 3000 press return, 3060 release return, 4000 finished",
            ),
            (
                "its button twice",
                "0 field's button, 1000 field's button, 1500 finished",
            ),
            (
                "another app in front",
                "0 field's button, 500 profile other keys, 1000 field's button, 1500 finished",
            ),
        ],
    ),
    (
        "a cut that is refused",
        "users",
        &[
            (
                "held, let go of",
                "0 cut fails, 100 press ctrl+space, 600 press tab, 700 release tab, 1500 release ctrl+space, 2000 finished",
            ),
            (
                "tapped, the instruction's key held, the end key",
                "0 cut fails, 100 press ctrl+space, 160 release ctrl+space, 600 press tab, 1500 release tab, 2000 press return, 2060 release return, 2500 finished",
            ),
        ],
    ),
    (
        "what holds a start or its end, and what goes in later",
        "factory",
        &[
            (
                "an update holds the start, the next one begins",
                "0 update holds starts, 100 press $key, 160 release $key, 500 update lets go, 1000 press $key, 1060 release $key",
            ),
            (
                "an update comes while a recording runs",
                "0 press $key, 500 update holds starts, 1000 release $key, 1500 finished",
            ),
            (
                "a cancel while the text goes in",
                "0 press $key, 60 release $key, 1000 press $ends, 1060 release $ends, 1200 text goes in, 1300 finished, 1400 cancel, 1500 text is in",
            ),
            (
                "the dictation goes on to its post-processing",
                "0 press $key, 60 release $key, 1000 press $ends, 1060 release $ends, 1200 post-processes, 1500 finished, 2000 post-processes",
            ),
        ],
    ),
    (
        "the services and buttons that start and end",
        "factory",
        &[
            (
                "a service ends the recording",
                "0 press $key, 60 release $key, 500 service ends it, 1000 finished",
            ),
            (
                "a service ends nothing",
                "0 service ends it",
            ),
            (
                "a service starts one, once",
                "0 service starts one, 500 service starts one, 1000 service ends it, 1500 finished",
            ),
            (
                "Copy Last Transcript ends the recording",
                "0 press $key, 60 release $key, 500 copy last ends it, 1000 finished",
            ),
            (
                "the overlay's button ends it",
                "0 press $key, 60 release $key, 500 overlay's button, 1000 finished",
            ),
            (
                "a command, read in another profile",
                "0 press $key, 500 profile other keys, 700 command toggle, 1000 release $key, 1500 finished",
            ),
        ],
    ),
    (
        "the pill that names the end",
        "factory",
        &[
            (
                "the key held, then in its grace",
                "0 press $key, 500 look at the pill, 1000 release $key, 1020 look at the pill, 1500 finished",
            ),
            (
                "the instruction's key held",
                "0 press $key, 500 press $spoken, 900 look at the pill, 1000 release $spoken, 1100 release $key, 1500 finished",
            ),
            (
                "no key held",
                "0 press $key, 60 release $key, 500 look at the pill, 1000 press $ends, 1060 release $ends, 1500 finished",
            ),
        ],
    ),
    (
        "back to rest while something runs, and a crash",
        "factory",
        &[
            (
                "in a recording, there and back between two profiles",
                "0 press $key, 60 release $key, 500 profile other end, 600 to rest, 700 profile defaults, 800 to rest, 1000 press $ends, 1060 release $ends, 1500 finished",
            ),
            (
                "a waiting press goes, its key just up",
                "0 press $key, 60 release $key, 1000 press $ends, 1060 release $ends, 1200 press $key, 1700 release $key, 1720 to rest, 2000 finished",
            ),
            (
                "the same, and the dictation is done at once",
                "0 press $key, 60 release $key, 1000 press $ends, 1060 release $ends, 1200 press $key, 1700 release $key, 1720 to rest, 1740 finished",
            ),
            (
                "a waiting key is pressed again without going up",
                "0 press $key, 60 release $key, 1000 press $ends, 1060 release $ends, 1200 press $key, 1500 press $key, 2000 finished",
            ),
            (
                "a crash while a key is down, and a cancel",
                "0 press $key, 500 breaks, 600 cancel, 1000 release $key, 1500 press $key, 1560 release $key",
            ),
            (
                "a crash while it records",
                "0 press $key, 60 release $key, 500 breaks, 1000 press $key, 1060 release $key",
            ),
        ],
    ),
    (
        "after a cut that failed the keys go by the lists",
        "factory",
        &[
            (
                "the start's key again",
                "0 cut fails, 100 press $key, 500 press $spoken, 600 release $spoken, 700 press $key, 1000 release $key, 1500 finished",
            ),
            (
                "a second cut, with both keys down",
                "0 cut fails, 100 press $key, 500 press $spoken, 600 release $spoken, 700 cut works, 800 press $spoken, 900 press $key, 1000 release $key, 1200 release $spoken, 1600 finished",
            ),
            (
                "a second cut, and a command",
                "0 cut fails, 100 press $key, 160 release $key, 500 press $spoken, 560 release $spoken, 700 cut works, 800 press $spoken, 860 release $spoken, 1000 command toggle, 1500 finished",
            ),
        ],
    ),
    (
        "a secret start an update holds",
        "secret",
        &[
            (
                "held on",
                "0 update holds starts, 100 press ctrl+x, 1000 release ctrl+x",
            ),
            (
                "tapped, the next one begins",
                "0 update holds starts, 100 press ctrl+x, 200 release ctrl+x, 500 update lets go, 1000 press ctrl+x, 2000 release ctrl+x, 2500 finished",
            ),
        ],
    ),
    (
        "a secret start drawn on macOS, elsewhere",
        "drawn-secret",
        &[
            (
                "another key before the hold time",
                "0 press ctrl+x, 100 press ctrl+space, 160 release ctrl+space, 1000 release ctrl+x, 1500 press ctrl+space, 1560 release ctrl+space, 2000 finished",
            ),
        ],
    ),
    (
        "a hold key that is another entry in the other profile",
        "held-elsewhere",
        &[
            (
                "changed while it holds",
                "0 press ctrl+x, 500 profile other end, 1000 release ctrl+x, 1500 finished",
            ),
            (
                "changed before its hold time",
                "0 press ctrl+x, 100 profile other end, 1000 release ctrl+x, 1500 finished",
            ),
        ],
    ),
    (
        "one key starts and ends, and no command",
        "f8-taps",
        &[
            (
                "the field's button at work",
                "0 press ctrl+f8, 60 release ctrl+f8, 1000 press ctrl+f8, 1060 release ctrl+f8, 1200 field's button, 1500 finished",
            ),
            (
                "a command at work",
                "0 press ctrl+f8, 60 release ctrl+f8, 1000 press ctrl+f8, 1060 release ctrl+f8, 1200 command toggle, 1500 finished",
            ),
            (
                "Copy Last Transcript ends it",
                "0 press ctrl+f8, 60 release ctrl+f8, 500 copy last ends it, 1000 finished",
            ),
        ],
    ),
    (
        "two hold keys",
        "f8-or-f7-holds",
        &[
            (
                "let go of right after each other",
                "0 press ctrl+f8, 500 press ctrl+f7, 1000 release ctrl+f8, 1020 release ctrl+f7, 1500 finished",
            ),
        ],
    ),
    (
        "a hold key that cuts another's recording",
        "f8-holds-f7-too-and-cuts",
        &[
            (
                "both go up at once",
                "0 press ctrl+f8, 500 press ctrl+f7, 1000 release ctrl+f7, 1020 release ctrl+f8, 1500 finished",
            ),
        ],
    ),
    (
        "a key that cuts while the first is down, and ends else",
        "f7-cuts-or-ends",
        &[
            (
                "it ends",
                "0 press ctrl+f8, 60 release ctrl+f8, 500 press ctrl+f7, 560 release ctrl+f7, 1000 finished",
            ),
        ],
    ),
    (
        "a key that ends while the first is down, and cuts else",
        "f7-ends-or-cuts",
        &[
            (
                "it cuts, and ends once pressed again",
                "0 press ctrl+f8, 60 release ctrl+f8, 500 press ctrl+f7, 1000 release ctrl+f7, 1500 press ctrl+f7, 1560 release ctrl+f7, 2000 finished",
            ),
        ],
    ),
    (
        "a key that starts the instruction",
        "f7-instructs",
        &[
            (
                "an update holds it",
                "0 update holds starts, 100 press ctrl+f7, 160 release ctrl+f7",
            ),
            (
                "the microphone fails",
                "0 microphone fails, 100 press ctrl+f7, 160 release ctrl+f7",
            ),
        ],
    ),
    (
        "the same with a command",
        "f7-or-a-command-instructs",
        &[
            (
                "pressed at work, then a command",
                "0 press ctrl+f7, 60 release ctrl+f7, 500 press ctrl+f7, 560 release ctrl+f7, 800 press ctrl+f7, 860 release ctrl+f7, 1000 command toggle_post_process, 1500 finished",
            ),
        ],
    ),
    (
        "another app holds the keys, and the end is a letter",
        "j-ends",
        &[
            (
                "the start's key ends it",
                "0 press ctrl+f8, 60 release ctrl+f8, 500 keys taken by another app, 1000 press ctrl+f8, 1060 release ctrl+f8, 1500 finished",
            ),
        ],
    ),
    (
        "the same after a cut that failed",
        "j-ends-f7-cuts",
        &[
            (
                "the start's key ends it",
                "0 cut fails, 100 press ctrl+f8, 160 release ctrl+f8, 500 press ctrl+f7, 560 release ctrl+f7, 700 keys taken by another app, 1000 press ctrl+f8, 1060 release ctrl+f8, 1500 finished",
            ),
        ],
    ),
    (
        "an end key of its own in a state",
        "in-a-state-f7-ends",
        &[
            (
                "it ends",
                "0 press ctrl+f9, 60 release ctrl+f9, 500 press ctrl+f8, 560 release ctrl+f8, 1000 press ctrl+f7, 1060 release ctrl+f7, 1500 finished",
            ),
        ],
    ),
    (
        "a cut that failed in a state",
        "in-a-state-f8-ends-f7-cuts",
        &[
            (
                "the key that started ends it",
                "0 cut fails, 100 press ctrl+f9, 160 release ctrl+f9, 500 press ctrl+f8, 560 release ctrl+f8, 1000 press ctrl+f7, 1060 release ctrl+f7, 1500 press ctrl+f8, 1560 release ctrl+f8, 2000 finished",
            ),
        ],
    ),
    (
        "an instruction that starts in a state",
        "in-a-state-f8-instructs",
        &[
            (
                "pressed at work",
                "0 press ctrl+f9, 60 release ctrl+f9, 500 press ctrl+f8, 1000 release ctrl+f8, 1200 press ctrl+f8, 1500 finished, 2000 release ctrl+f8, 2500 finished",
            ),
        ],
    ),
    (
        "a key with fn in a state",
        "in-a-state-fn",
        &[
            (
                "where fn is reported and where it isn't",
                "0 press ctrl+f9, 60 release ctrl+f9, 500 press fn+f8, 560 release fn+f8",
            ),
        ],
    ),
    (
        "a hold time between recordings",
        "held-into-a-state",
        &[
            (
                "it leads on",
                "0 press ctrl+f9, 1000 release ctrl+f9, 1500 press ctrl+f8, 1560 release ctrl+f8, 2000 press ctrl+f8, 2060 release ctrl+f8, 2500 finished",
            ),
        ],
    ),
    (
        "a hold time that starts a recording",
        "starts-once-held",
        &[
            (
                "held",
                "0 press ctrl+f9, 1000 release ctrl+f9, 1500 finished",
            ),
            (
                "held again at work",
                "0 press ctrl+f9, 1000 release ctrl+f9, 1200 press ctrl+f9, 1900 finished, 2500 release ctrl+f9, 3000 finished",
            ),
        ],
    ),
    (
        "a hold time that starts the instruction",
        "instructs-from-rest-once-held",
        &[
            (
                "held",
                "0 press ctrl+f9, 1000 release ctrl+f9, 1500 finished",
            ),
        ],
    ),
    (
        "modifiers that go up lead back to rest",
        "modifiers-lead-back",
        &[
            (
                "only they go up",
                "0 press ctrl+shift+f8, 500 release ctrl+shift, 1000 press ctrl+f7, 1060 release ctrl+f7, 1500 press ctrl+f7, 1560 release ctrl+f7, 2000 finished",
            ),
        ],
    ),
];

/// The steps of a box that does what `word` says.
fn steps(word: &str) -> Value {
    let names: &[&str] = match word {
        "" => &[],
        "starts" => &["start_recording"],
        "instructs" => &["start_instruction"],
        "cuts" => &["stop_recording", "recognize", "start_instruction"],
        "ends" => &["stop_recording", "recognize", "history", "insert"],
        "sends" => &[
            "stop_recording",
            "recognize",
            "post_process_with_instruction",
            "history",
            "insert",
        ],
        _ => panic!("no box {word}"),
    };
    names.iter().map(|name| json!({ "do": name })).collect()
}

/// The boxes `drawn` says, as [`DRAWN`] writes them.
fn boxes(drawn: &str) -> Vec<Exit> {
    let one = |(nr, words): (usize, &str)| {
        let words: Vec<&str> = words.split_whitespace().collect();
        let [from, on, keys, to, ref does @ ..] = words[..] else {
            panic!("not a box: {words:?}");
        };
        let exit = json!({
            "id": format!("x{nr}"),
            "from": from.parse::<u32>().unwrap(),
            "on": on,
            "keys": keys,
            "to": to.parse::<u32>().unwrap(),
            "steps": steps(does.first().unwrap_or(&"")),
        });
        serde_json::from_value(exit).unwrap()
    };
    drawn.split(';').enumerate().map(one).collect()
}

/// [`hold_runs_on`], drawn on macOS with handy-keys, where a recording is
/// secret until its hold time passed.
fn drawn_secret(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let there = hold_runs_on(KeyPlatform::Macos, HandyKeys);
    settled_on("drawn-secret", platform, library, &there)
}

/// The workflow of `there`, opened on another computer.
fn settled_on(
    name: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    there: &Setup,
) -> Arc<Setup> {
    let mut settings = there.settings.clone();
    stored::settle(&mut settings, platform, None);
    setup(name, platform, library, settings)
}

/// ⌃X holds here ([`secret`]) and in the profile with another end, where it
/// is another entry of the list.
fn held_elsewhere(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let mut settings = secret(platform, library).settings.clone();
    let mut profiles = settings.profiles.iter_mut();
    let profile = profiles.find(|one| one.id == OTHER_END).unwrap();
    profile.values.hold_keys[0].id = "hold_elsewhere".to_string();
    profile.values.workflow = None;
    stored::settle(&mut settings, platform, None);
    setup("held-elsewhere", platform, library, settings)
}

/// The workflow of that name, or `boxes` and its boxes as [`DRAWN`] has them.
/// Where the page takes no such box here, for its key can't be registered,
/// it was drawn on macOS.
fn setup_named(name: &str, platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    if let Some((_, make)) = SETUPS.iter().find(|(one, _)| *one == name) {
        return make(platform, library);
    }
    let known = DRAWN.iter().find(|(one, _)| *one == name);
    let drawn = known.map(|(_, drawn)| *drawn);
    let drawn = drawn
        .or_else(|| name.strip_prefix("boxes "))
        .unwrap_or_else(|| panic!("no workflow {name}"));
    let name = known.map_or("boxes", |(name, _)| *name);
    let drawn = boxes(drawn);
    of_boxes(name, platform, library, &drawn).unwrap_or_else(|_| {
        let there = of_boxes(name, KeyPlatform::Macos, HandyKeys, &drawn);
        let there = there.unwrap_or_else(|why| panic!("the page refuses {name}: {why}"));
        settled_on(name, platform, library, &there)
    })
}

pub(super) fn reached(platform: KeyPlatform, library: KeyboardImplementation) -> &'static [Group] {
    static MADE: [OnceLock<Vec<Group>>; 6] = [const { OnceLock::new() }; 6];
    MADE[nr(platform, library)].get_or_init(|| {
        let group = |(name, setup, rows): &(&'static str, &str, &[(&str, &str)])| {
            let setup = setup_named(setup, platform, library);
            let one = |(name, words): &(&str, &str)| sequence(&setup, name, words);
            Group {
                name,
                sequences: rows.iter().map(one).collect(),
            }
        };
        REACHED.iter().map(group).collect()
    })
}

/// The sequences of a file, one a line: a workflow by its name, or `boxes`
/// and its boxes as [`DRAWN`] writes them; a system or `all`, and a library
/// or `all`, each as the files beside this one name them; and the events. A
/// tab stands between them.
pub(super) fn from_file(path: &str) -> Vec<Sequence> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut all = Vec::new();
    for line in text.lines().filter(|line| !line.is_empty()) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [name, system, through, words] = fields[..] else {
            panic!("not four fields: {line}");
        };
        for platform in SYSTEMS {
            for library in LIBRARIES {
                if (system == "all" || system == system_name(platform))
                    && (through == "all" || through == library_name(library))
                {
                    let setup = setup_named(name, platform, library);
                    all.push(sequence(&setup, name, words));
                }
            }
        }
    }
    assert!(!all.is_empty(), "{path} has no sequence");
    all
}
