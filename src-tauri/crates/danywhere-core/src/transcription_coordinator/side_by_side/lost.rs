//! A key goes up and nobody says so, or only late: sleep, the lock screen, or
//! a library that missed it. No dictation is lost by it, none begins by
//! itself, and each ends by the key a person ends it with. Beside it: what
//! counts first where a release and another key come within the 50 ms a release
//! is waited for.
//!
//! Most cases were faults of the run by the rules once (#841, #858, #839).

use std::sync::Arc;

use super::came::{all_come, keyboards, Case};
use super::new::New;
use super::play::played;
use super::sequences::sequence;
use super::{setups, Setup};
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;

/// The key that holds a recording went up unheard: the recording runs on, and
/// what ends it is the end key a person presses then. On the same main key it
/// counts as that key goes up, since the press may be the held key's own.
#[test]
fn a_recording_whose_key_went_up_unheard_ends_by_an_end_key() {
    const CASES: [Case; 6] = [
        ("long after", "0 press f2, 700 lose the release of f2, 300000 tap shift+f2, 301000 finished", "0 text 300060"),
        ("soon after", "0 press f2, 700 lose the release of f2, 1000 tap shift+f2, 2000 finished", "0 text 1060"),
        ("behind the lock screen", "0 press f2, 700 away, 900 lose the release of f2, 60000 away, 61000 tap shift+f2, 62000 finished", "0 text 61060"),
        ("in the instruction", "0 press f2, 700 lose the release of f2, 1000 tap f3, 300000 tap shift+f2, 301000 finished", "0 instruction 300060"),
        ("the instruction key's release is lost too", "0 press f2, 700 press f3, 1400 lose the release of f2, 1500 lose the release of f3, 300000 tap shift+f2, 301000 finished", "0 instruction 300060"),
        ("heard right before the end key", "0 press f2, 700 release f2, 750 tap shift+f2, 2000 finished", "0 text 700"),
    ];
    all_come(keyboards(), &CASES);
}

/// A key that only starts holds nothing: whatever became of its release, the
/// recording runs until an end key goes down, and on the same main key up again.
#[test]
fn a_start_key_whose_release_was_lost_holds_no_recording() {
    const CASES: [Case; 4] = [
        ("an end key on the same main key", "0 press ctrl+f1, 700 lose the release of ctrl+f1, 300000 tap shift+f1, 303000 finished", "0 text 300060"),
        ("another end key", "0 press ctrl+f1, 700 lose the release of ctrl+f1, 300000 tap shift+f2, 303000 finished", "0 text 300000"),
        ("lost right after a tap", "0 press ctrl+f1, 60 lose the release of ctrl+f1, 300000 tap shift+f1, 303000 finished", "0 text 300060"),
        ("heard after the recording is over", "0 press ctrl+f1, 700 tap shift+f2, 1000 release ctrl+f1, 1500 finished", "0 text 700"),
    ];
    all_come(keyboards(), &CASES);
}

/// The end key's release was lost: the next start counts all the same, at rest
/// and while the last dictation is worked on, and none begins without a press.
#[test]
fn the_next_dictation_begins_though_the_end_key_s_release_was_lost() {
    const CASES: [Case; 5] = [
        ("a hold key", "0 tap ctrl+f1, 1000 press shift+f2, 1060 lose the release of shift+f2, 1500 finished, 2000 press f2, 2700 release f2, 3000 finished", "0 text 1000, 2000 text 2700"),
        ("the start key on it", "0 tap ctrl+f1, 1000 press shift+f1, 1060 lose the release of shift+f1, 1500 finished, 2000 tap ctrl+f1, 3000 tap shift+f2, 4000 finished", "0 text 1000, 2000 text 3000"),
        ("the start key while the last one is worked on", "0 tap ctrl+f1, 1000 press shift+f1, 1060 lose the release of shift+f1, 1500 tap ctrl+f1, 3000 finished", "0 text 1000, 3000 text runs"),
        ("a hold key while the last one is worked on", "0 tap ctrl+f1, 1000 press shift+f2, 1060 lose the release of shift+f2, 1500 press f2, 3000 finished, 4000 release f2, 5000 finished", "0 text 1000, 3000 text 4000"),
        ("the start key twice takes the waiting one back", "0 tap ctrl+f1, 1000 press shift+f2, 1060 lose the release of shift+f2, 1500 tap ctrl+f1, 2000 tap ctrl+f1, 3000 finished", "0 text 1000"),
    ];
    all_come(keyboards(), &CASES);
}

/// The key of a start that waits went up unheard: its next press is one more,
/// and takes the start back; the one after it asks for it again.
#[test]
fn a_waiting_start_whose_release_was_lost_is_taken_back_and_asked_for_again() {
    const CASES: [Case; 2] = [
        ("once more", "0 press f2, 700 release f2, 1000 press ctrl+f1, 1060 lose the release of ctrl+f1, 300000 tap ctrl+f1, 301000 finished", "0 text 700"),
        ("twice more", "0 press f2, 700 release f2, 1000 press ctrl+f1, 1060 lose the release of ctrl+f1, 1400 tap ctrl+f1, 1800 tap ctrl+f1, 3000 finished", "0 text 700, 3000 text runs"),
    ];
    all_come(keyboards(), &CASES);
}

/// The instruction key's release was lost: pressed again it ends nothing.
#[test]
fn an_instruction_whose_key_went_up_unheard_goes_on_to_its_end_key() {
    const CASES: [Case; 3] = [
        ("tapped", "0 tap ctrl+f1, 1000 press f3, 1060 lose the release of f3, 300000 tap f3, 301000 tap shift+f1, 302000 finished", "0 instruction 301000"),
        ("held", "0 tap ctrl+f1, 1000 press f3, 1700 lose the release of f3, 300000 tap f3, 301000 tap shift+f1, 302000 finished", "0 instruction 301000"),
        ("twice more", "0 tap ctrl+f1, 1000 press f3, 1060 lose the release of f3, 300000 tap f3, 301000 tap f3, 302000 tap shift+f1, 303000 finished", "0 instruction 302000"),
    ];
    all_come(keyboards(), &CASES);
}

/// Of two keys let go of the first counts first, though the release of one that
/// holds waits 50 ms: a start key holds nothing, so the recording outlives it
/// and the instruction goes on. A hold key's own release counts only once it has
/// waited, so the instruction ends where the other key is up by then.
#[test]
fn of_two_keys_let_go_of_the_first_counts_first() {
    const CASES: [Case; 4] = [
        ("within the wait", "500 press ctrl+f1, 960 press f3, 1013 release ctrl+f1, 1048 release f3, 3000 tap shift+f2, 4000 finished", "500 instruction 3000"),
        ("after the wait", "500 press ctrl+f1, 960 press f3, 1013 release ctrl+f1, 1073 release f3, 3000 tap shift+f2, 4000 finished", "500 instruction 3000"),
        ("a hold key, within the wait", "500 press f1, 960 press f3, 1013 release f1, 1048 release f3, 3000 tap shift+f2, 4000 finished", "500 instruction 1048"),
        ("a hold key, after the wait", "500 press f1, 960 press f3, 1013 release f1, 1073 release f3, 3000 tap shift+f2, 4000 finished", "500 instruction 3000"),
    ];
    all_come(keyboards(), &CASES);
}

/// A press after the 50 ms a release waits, or within them after a key that
/// waits no longer, is a press of its own. One that comes while the release that
/// ends an instruction still waits belongs to that and begins nothing, as in
/// today's flow.
#[test]
fn a_key_pressed_right_after_a_release_counts() {
    const CASES: [Case; 8] = [
        ("the start key after the end of the text", "0 press f2, 700 release f2, 760 tap ctrl+f1, 1500 tap shift+f1, 2500 finished, 3000 finished", "0 text 700, 2500 text runs"),
        ("the start key after the end of the instruction", "0 press f2, 700 tap f3, 1000 release f2, 1060 tap ctrl+f1, 2500 finished", "0 instruction 1000, 2500 text runs"),
        ("the start key with the end of the instruction", "0 press f2, 700 tap f3, 1000 release f2, 1020 tap ctrl+f1, 2500 finished", "0 instruction 1020"),
        ("the start key twice within ten milliseconds", "0 press f2, 700 release f2, 750 press ctrl+f1, 880 release ctrl+f1, 890 press ctrl+f1, 950 release ctrl+f1, 3000 finished", "0 text 700"),
        ("the hold key bounces after the instruction key", "0 press f2, 700 tap f3, 1000 release f2, 1020 press f2, 1800 release f2, 2500 finished", "0 instruction 1800"),
        ("a hold key tapped while the last one is worked on", "0 press f2, 700 release f2, 1000 press f2, 1060 release f2, 1120 finished, 3000 finished", "0 text 700"),
        ("a start with a key a cancel let go of", "0 press ctrl+f1, 700 cancel, 1500 release ctrl+f1, 1520 tap ctrl+f1, 2500 tap shift+f2, 3000 finished", "0 cancelled 700, 1520 text 2500"),
        ("an end key on one a cancel let go of", "0 press ctrl+f1, 700 cancel, 900 command toggle, 1500 release ctrl+f1, 1520 tap shift+f1, 3000 finished", "0 cancelled 700, 900 text 1520"),
    ];
    all_come(keyboards(), &CASES);
}

/// Whether a dictation runs once `words` were played on `setup`.
fn records_after(setup: &Arc<Setup>, words: &str) -> bool {
    let moments = played::<New>(&sequence(setup, "", words));
    moments
        .last()
        .is_some_and(|one| one.stands.records.is_some())
}

/// Space ends, and its release is lost. ⌃Space right after that may be Space
/// still held, with ⌃ now, and begins nothing; it does once the key was quiet
/// for `QUIET_MS`, and so does the next press of it.
#[test]
fn a_start_on_a_key_whose_release_was_lost_counts_once_the_key_was_quiet() {
    for platform in [KeyPlatform::Macos] {
        let setup = setups::users(platform, KeyboardImplementation::HandyKeys);
        for (records, starts) in [
            (false, "860 press ctrl+space, 920 release ctrl+space"),
            (true, "920 press ctrl+space, 980 release ctrl+space"),
            (true, "860 press ctrl+space, 920 release ctrl+space, 1200 press ctrl+space, 1260 release ctrl+space"),
        ] {
            let words = format!("0 press ctrl+space, 60 release ctrl+space, 560 press space, 620 lose the release of space, {starts}, 1880 finished");
            assert_eq!(records_after(&setup, &words), records, "{platform:?}: {starts}");
        }
    }
}

/// A start that waits for the dictation at work is taken back where its key
/// goes up after its hold time, also where only the release of another
/// combination on it is heard; let go of before that, it begins.
#[test]
fn a_waiting_start_held_for_long_is_taken_back_by_any_release_of_its_key() {
    for platform in [KeyPlatform::Macos] {
        let setup = setups::users(platform, KeyboardImplementation::HandyKeys);
        let setup = setups::and_a_state(&setup);
        for (records, goes_up) in [
            (true, "960 press alt+space, 1020 release alt+space"),
            (false, "1160 press alt+space, 1220 release alt+space"),
        ] {
            let words = format!("0 press ctrl+space, 60 release ctrl+space, 300 press shift+return, 360 release shift+return, 860 press ctrl+space, 920 lose the release of ctrl+space, {goes_up}, 2180 finished");
            assert_eq!(
                records_after(&setup, &words),
                records,
                "{platform:?}: {goes_up}"
            );
        }
    }
}
