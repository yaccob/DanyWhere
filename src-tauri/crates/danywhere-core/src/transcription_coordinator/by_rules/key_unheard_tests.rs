//! A key nobody heard go down, or that is up where a state waits for it, on the
//! app's whole way: another profile takes up the recording meanwhile, or the key
//! is held on past the end.

use super::super::workflow_proof::{library_name, system_name, LIBRARIES};
use super::*;

/// It holds a state open, out of which [`SECOND`] starts.
const LAYER: &str = "ctrl+f1";
const SECOND: &str = "ctrl+f2";
/// A key nobody ever presses.
const NEVER: &str = "ctrl+f3";
const END: &str = "ctrl+f7";
/// What ends a recording in the other profile.
const THERE: &str = "ctrl+f6";

/// One row of keys: `+` presses one, `-` lets go of it, `*` is the system
/// repeating it, a name alone taps it.
struct Row {
    desk: Desk,
    did: Vec<String>,
    /// What began though nobody pressed a key.
    unasked: Vec<String>,
}

impl Row {
    fn of(
        settings: &AppSettings,
        platform: KeyPlatform,
        library: KeyboardImplementation,
        row: &str,
    ) -> Self {
        let mut desk = Desk::new(settings, platform, library).by_rules();
        // A release that isn't registered any more is none to the library.
        desk.may_be_taken_off = true;
        let mut played = Self {
            desk,
            did: Vec::new(),
            unasked: Vec::new(),
        };
        row.split_whitespace().for_each(|word| played.does(word));
        played
    }

    fn does(&mut self, word: &str) {
        let desk = &mut self.desk;
        let mut presses = false;
        match (word, word.split_at(1)) {
            ("escape", _) => desk.escape(),
            ("work", _) => desk.profile(Some(WORK)),
            ("back", _) => desk.profile(None),
            (_, ("+", keys)) => {
                presses = true;
                desk.press(keys);
            }
            (_, ("-", keys)) => desk.release(keys),
            (_, ("*", keys)) => {
                for _ in 0..4 {
                    desk.until(desk.now + 90);
                    desk.comes_again(keys);
                }
            }
            _ => {
                presses = true;
                desk.press(word);
                desk.release(word);
            }
        }
        desk.until(desk.now + 60);
        let did = desk.did();
        if !presses && did.iter().any(|did| did.starts_with("start_")) {
            self.unasked.push(format!("{word}: {did:?}"));
        }
        self.did.extend(did);
    }

    fn count(&self, what: &str) -> usize {
        self.did.iter().filter(|did| did.starts_with(what)).count()
    }
}

/// The factory's settings, and a profile whose workflow has [`THERE`] beside.
fn with_another_profile(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    let mut settings = factory(platform, library);
    let own = |values: &mut ProfileValues| {
        values.end_keys = vec![crate::end_keys::EndKey {
            id: "there".to_string(),
            shortcut: THERE.to_string(),
            ..Default::default()
        }];
    };
    settings.profiles.retain(|profile| profile.id != WORK);
    let work = crate::profiles::profile_for_test(&settings, WORK, "Work", own);
    settings.profiles.push(work);
    stored::settle(&mut settings, platform, None);
    settings
}

/// The state a recording began in is led on, as its key goes up, to one that
/// waits for a key nobody pressed; the recording goes on in another profile,
/// ends or is cancelled there, and back again the next one begins.
#[test]
fn a_state_left_during_a_recording_waits_for_no_key_that_is_up() {
    let mut wrong = Vec::new();
    // Linux has the factory's keys without the state the other one goes on in.
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows] {
        for library in LIBRARIES {
            let settings = with_another_profile(platform, library);
            let known = known(&settings, platform);
            let four = Target::New(3);
            let edits = vec![
                exit(REST_, On::Press, LAYER, TWO),
                doing(
                    exit(TWO, On::Press, SECOND, THREE),
                    &[Action::StartRecording],
                ),
                ending(THREE, END, REST_, &known.end),
                exit(TWO, On::Release, LAYER, four.clone()),
                exit(four, On::Release, NEVER, REST_),
            ];
            let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
            let key = &known.key;
            for (row, ends) in [
                (format!("+{LAYER} {SECOND} -{LAYER} {END}"), 2),
                (format!("+{LAYER} {SECOND} -{LAYER} escape"), 1),
                (format!("+{LAYER} {SECOND} -{LAYER} work {THERE} back"), 2),
                (format!("+{LAYER} {SECOND} -{LAYER} work escape back"), 1),
                (format!("+{LAYER} {SECOND} work -{LAYER} {THERE} back"), 2),
            ] {
                let row = format!("{row} {key} {key}");
                let played = Row::of(&settings, platform, library, &row);
                let came = (played.count("start_"), played.count("stop_"));
                if came != (2, ends) {
                    let (system, library) = (system_name(platform), library_name(library));
                    let (circle, did) = (played.desk.circle(), &played.did);
                    wrong.push(format!(
                        "{system} with {library}: {row}: {came:?} in {circle}: {did:?}"
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
