//! What comes of each dictation when keys are pressed, said in words, so that a
//! test names the keys and what a person gets from them.

use std::sync::{Arc, OnceLock};

use super::always::broken;
use super::new::New;
use super::play::played;
use super::sequences::sequence;
use super::{setups, Seen, Sequence, Setup, What};
use crate::append_text::KeyPlatform::{Macos, Windows};
use crate::settings::KeyboardImplementation::{HandyKeys, Tauri};

/// Why a case is there, the keys, and what comes of each dictation.
pub(super) type Case = (&'static str, &'static str, &'static str);

/// ⌃F1 starts; F1 and F2 hold; ⇧F1 and ⇧F2 end; F3 instructs. With our library,
/// which can hold a key back; the same with a state between recordings; and with
/// the system's shortcuts, where each key has Ctrl ([`spoken_on`]).
/// Made once: that takes longer than the cases.
pub(super) fn keyboards() -> &'static [Arc<Setup>; 3] {
    static MADE: OnceLock<[Arc<Setup>; 3]> = OnceLock::new();
    MADE.get_or_init(|| {
        let ours = setups::many_keys(Macos, HandyKeys);
        let with_a_state = setups::and_a_state(&ours);
        let the_system_s = setups::many_keys_with_ctrl(Windows, Tauri);
        [ours, with_a_state, the_system_s]
    })
}

/// `keys` as `setup` has them.
fn spoken_on(setup: &Setup, keys: &str) -> String {
    if setup.name.starts_with("many-keys-with-ctrl") {
        format!("ctrl+{}", keys.replace("ctrl+", "alt+"))
    } else {
        keys.to_string()
    }
}

/// `words` with the keys of `setup`; "tap" is down for 60 ms.
fn spoken(setup: &Arc<Setup>, words: &str) -> Sequence {
    let each = words.split(", ").map(|one| match one.split_once(" tap ") {
        Some((at, keys)) => {
            let up = at.parse::<u64>().expect("a moment") + 60;
            format!("{at} press {keys}, {up} release {keys}")
        }
        None => one.to_string(),
    });
    let mut sequence = sequence(setup, words, &each.collect::<Vec<_>>().join(", "));
    for event in &mut sequence.events {
        if let What::Press(keys) | What::Release(keys) | What::ReleaseLost(keys) = &mut event.what {
            *keys = spoken_on(setup, keys);
        }
    }
    sequence
}

/// The keys taken from the app in front a second after `words`.
pub(super) fn taken(setup: &Arc<Setup>, words: &str) -> Vec<String> {
    let moments = played::<New>(&spoken(setup, words));
    moments.last().expect("a moment").stands.keys.clone()
}

/// What comes of `words` on `setup`: for each dictation the moment it began,
/// what became of it, and the moment of the event that did it, or that came
/// while a release that did it waited.
pub(super) fn came(setup: &Arc<Setup>, words: &str) -> String {
    let sequence = spoken(setup, words);
    let moments = played::<New>(&sequence);
    let mut told: Vec<String> = Vec::new();
    let (mut runs, mut what) = (None, "text");
    for moment in &moments {
        let at = sequence.events[moment.event].at;
        for seen in &moment.seen {
            let over = match seen {
                Seen::Begins(_) => {
                    (runs, what) = (Some(at), "text");
                    continue;
                }
                Seen::GoesOn => {
                    what = "instruction";
                    continue;
                }
                Seen::Ends(_) => what,
                Seen::Dropped | Seen::BrokeOff => "dropped",
                Seen::Cancelled {
                    recording: true, ..
                } => "cancelled",
                _ => continue,
            };
            let began = runs.take().expect("one runs");
            told.push(format!("{began} {over} {at}"));
        }
    }
    told.extend(runs.map(|began| format!("{began} {what} runs")));
    told.extend(broken(&sequence.events, &moments));
    told.join(", ")
}

/// Plays `cases` on each of `setups`; every one comes out as it says.
pub(super) fn all_come(setups: &[Arc<Setup>], cases: &[Case]) {
    let mut wrong = Vec::new();
    for setup in setups {
        for (why, words, comes) in cases {
            let came = came(setup, words);
            if came != *comes {
                let on = &setup.name;
                wrong.push(format!(
                    "{why}, {on}: {words}\n    came {came}\n    not  {comes}"
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
