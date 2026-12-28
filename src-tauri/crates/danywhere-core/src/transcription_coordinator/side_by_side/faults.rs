//! Known faults of the new flow, each by its shortest sequence: what today's
//! flow does with it is asked of the new one. None of them is meant, so none
//! has a number in [`super::meant`]; each is ignored until it is put right.

use super::files::by_hand_on;
use super::new::New;
use super::play::{played, Moment};
use super::sequences::sequence;
use super::today::Today;
use super::{Recorded, Seen};
use crate::append_text::KeyPlatform::Macos;
use crate::settings::KeyboardImplementation::HandyKeys;

/// The moments of the events at which a recording that shows begins.
fn begins(moments: &[Moment]) -> Vec<usize> {
    let shows = |seen: &Seen| *seen == Seen::Begins(Recorded::Text);
    let begun = moments.iter().filter(|one| one.seen.iter().any(shows));
    begun.map(|one| one.event).collect()
}

/// macOS with our library: ⌃Return is held back and records secretly, and ⌃G,
/// a start key drawn at rest, goes down before the hold time is over. ⌃Return
/// is then a tap and goes to the app in front, and ⌃G begins a dictation. The
/// new flow has ⌃G not registered at that moment, so the app in front gets it
/// too.
#[test]
#[ignore = "known fault, #858"]
fn a_start_key_pressed_while_another_is_held_back_begins_its_dictation() {
    let name = "byHand.json large, after change 5";
    let setup = &by_hand_on(Macos, HandyKeys, |one| one == name)[0];
    for held in ["ctrl+return", "return", "space"] {
        let words = format!(
            "0 press {held}, 90 press ctrl+g, 150 release ctrl+g, 200 release {held}, \
             1000 press ctrl+g, 1060 release ctrl+g"
        );
        let sequence = sequence(setup, "", &words);
        assert_eq!(begins(&played::<Today>(&sequence)), [1], "today: {words}");
        assert_eq!(begins(&played::<New>(&sequence)), [1], "new: {words}");
    }
}
