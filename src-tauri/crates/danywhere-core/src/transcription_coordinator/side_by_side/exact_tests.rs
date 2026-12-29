//! The numbers told by their cause and by exactly what differs cover that and
//! nothing beside it: with something else gone wrong at the same place, or the
//! same without the cause, a difference is left that nothing means.

use std::sync::Arc;

use super::new::New;
use super::play::{differences, played, settled, Difference, Moment};
use super::sequences::{self, sequence};
use super::setups::{instruction_on_f5, waits_for_a_release};
use super::today::Today;
use super::{Recorded, Seen, Sequence, Setup};
use crate::append_text::KeyPlatform::{Macos, Windows};
use crate::settings::KeyboardImplementation::{HandyKeys, Tauri};

/// A sequence with what both flows make of it, the new one's to be changed.
struct Both {
    sequence: Sequence,
    today: Vec<Moment>,
    new: Vec<Moment>,
}

impl Both {
    fn of(sequence: Sequence) -> Self {
        Self {
            today: settled(&played::<Today>(&sequence)),
            new: settled(&played::<New>(&sequence)),
            sequence,
        }
    }

    /// The sequence that shows `nr`.
    fn showing(nr: &str) -> Self {
        let mut all = sequences::meant(Macos, HandyKeys).into_iter();
        Self::of(all.find(|(one, _)| *one == nr).unwrap().1)
    }

    fn playing(setup: &Arc<Setup>, words: &str) -> Self {
        Self::of(sequence(setup, "", words))
    }

    fn differences(&self) -> Vec<Difference> {
        let Sequence { setup, events, .. } = &self.sequence;
        differences(setup, events, &self.today, &self.new)
    }

    fn numbers(&self) -> Vec<Option<&'static str>> {
        let differences = self.differences();
        let numbers = differences.iter().map(|one| one.meant.map(|one| one.nr));
        numbers.collect()
    }

    /// All that differs is `nr`, and which keys a recording takes.
    fn shows(&self, nr: &str) {
        let numbers = self.numbers();
        assert!(numbers.contains(&Some(nr)), "{nr}: {numbers:?}");
        let only = |one: &Option<&str>| one.is_some_and(|one| one == nr || one == "5");
        assert!(numbers.iter().all(only), "{nr}: {numbers:?}");
    }

    /// With `mistake` made at the last moment of event `nr` in the new flow,
    /// something is found that nothing means.
    fn finds(&self, nr: usize, mistake: impl Fn(&mut Moment)) {
        let at = self.new.iter().rposition(|one| one.event == nr);
        self.finds_at(nr, at.unwrap(), mistake);
    }

    /// The same with the mistake made at once, before any time passes.
    fn finds_at_once(&self, nr: usize, mistake: impl Fn(&mut Moment)) {
        let at = self.new.iter().position(|one| one.event == nr);
        self.finds_at(nr, at.unwrap(), mistake);
    }

    fn finds_at(&self, nr: usize, at: usize, mistake: impl Fn(&mut Moment)) {
        let mut new = self.new.clone();
        mistake(&mut new[at]);
        let planted = Self {
            sequence: self.sequence.clone(),
            today: self.today.clone(),
            new,
        };
        let unmeant = |of: &Self| of.numbers().iter().filter(|one| one.is_none()).count();
        let numbers = planted.numbers();
        assert!(
            unmeant(&planted) > unmeant(self),
            "at {nr}: only {numbers:?}"
        );
    }
}

fn takes(keys: &'static str) -> impl Fn(&mut Moment) {
    move |one| one.stands.keys.push(keys.to_string())
}

fn ends_by_itself(one: &mut Moment) {
    one.seen.push(Seen::Dropped);
    one.stands.records = None;
}

fn begins(one: &mut Moment) {
    one.seen.push(Seen::Begins(Recorded::Text));
    one.stands.records = Some(Recorded::Text);
}

#[test]
fn held_no_more_covers_no_other_state_and_no_other_recording() {
    let both = Both::showing("27");
    both.shows("27");
    both.finds(0, |one| one.stands.state = Some("elsewhere".to_string()));
    both.finds(0, |one| {
        one.stands.records = Some(Recorded::Instruction);
    });
    both.finds(0, ends_by_itself);
    both.finds(1, ends_by_itself);
}

#[test]
fn keys_that_work_before_a_release_cover_no_other_key() {
    let setup = waits_for_a_release(Macos, HandyKeys);
    let words = "0 press ctrl+f9, 500 press v, 560 release v, 1000 release ctrl+f9, 1500 to rest";
    let both = Both::playing(&setup, words);
    both.shows("28");
    both.finds(0, takes("f12"));
    both.finds(1, begins);
    both.finds(3, takes("ctrl+f7"));
    // What the key of the state behind does is as if the other were up.
    let both = Both::showing("28");
    both.shows("28");
}

#[test]
fn a_key_still_down_after_an_end_covers_no_other_key_and_nothing_once_it_is_up() {
    let both = Both::showing("29");
    both.shows("29");
    both.finds(2, takes("f12"));
    both.finds(2, |one| one.stands.keys.clear());
    both.finds(3, takes("ctrl+space"));
    both.finds(3, begins);
    // The same of a key whose release was lost before the end, until heard.
    let words = "0 press ctrl+space, 60 release ctrl+space, 500 press tab, \
                 1000 lose the release of tab, 2000 press ctrl+space, 2060 release ctrl+space, \
                 3000 finished";
    let both = Both::playing(&both.sequence.setup, words);
    both.shows("29");
    both.finds(6, takes("f12"));
}

#[test]
fn the_keys_of_a_recording_cover_no_other_key_and_nothing_else() {
    let both = Both::showing("5");
    both.shows("5");
    both.finds(0, takes("f12"));
    both.finds(1, |one| one.stands.keys.retain(|keys| keys != "escape"));
    both.finds(2, ends_by_itself);
    both.finds(3, |one| one.seen.push(Seen::ToApp("f7".to_string())));
    both.finds(6, |one| one.stands.keys.clear());
}

#[test]
fn another_combination_on_a_key_down_covers_no_other_key() {
    let both = Both::showing("33");
    let numbers = both.numbers();
    assert!(numbers.contains(&Some("33")), "{numbers:?}");
    both.finds(0, takes("f12"));
    both.finds(0, takes("ctrl+alt+return"));
    both.finds(1, takes("shift+f6"));
    both.finds(0, ends_by_itself);
}

#[test]
fn insert_offered_covers_only_what_a_command_began() {
    let both = Both::showing("30");
    both.shows("30");
    both.finds(0, ends_by_itself);
    both.finds(0, |one| one.stands.records = Some(Recorded::Instruction));
    both.finds(2, |one| one.stands.offers = true);
    // The same recording, begun by its key: today's offers it already.
    let words = "0 press ctrl+space, 60 release ctrl+space, 1000 service ends it, 1500 finished";
    let both = Both::playing(&both.sequence.setup, words);
    assert_eq!(both.numbers(), []);
    both.finds(0, |one| one.stands.offers = !one.stands.offers);
}

/// The instruction's key ends its own instruction today only where the start
/// had waited, and only while that key's release still waits.
#[test]
fn an_instruction_right_after_a_release_covers_no_other_one() {
    let both = Both::showing("32");
    let numbers = both.numbers();
    assert!(numbers.contains(&Some("32")), "{numbers:?}");
    assert!(numbers.iter().all(Option::is_some), "{numbers:?}");
    let setup = &both.sequence.setup;
    let at_work = "0 press $key, 60 release $key, 1000 press $ends, 1060 release $ends, 1200 press $key, 2000 finished";
    let later = format!("{at_work}, 3000 release $key, 3060 press tab, 3120 release tab");
    let at_rest = "0 press $key, 1000 release $key, 1019 press tab, 1080 release tab";
    for words in [later.as_str(), at_rest] {
        let numbers = Both::playing(setup, words).numbers();
        assert!(!numbers.contains(&Some("32")), "{words}: {numbers:?}");
        assert!(numbers.iter().all(Option::is_some), "{words}: {numbers:?}");
    }
    let both = Both::playing(setup, &later);
    both.finds(7, |one| one.stands.records = Some(Recorded::Secret));
}

/// A recording that begins without a press of a start key is never meant, nor
/// one the new flow loses.
#[test]
fn a_start_that_is_kept_covers_none_that_begins_by_itself() {
    let both = Both::showing("34");
    let numbers = both.numbers();
    assert!(numbers.contains(&Some("34")), "{numbers:?}");
    assert!(numbers.iter().all(Option::is_some), "{numbers:?}");
    let users = &both.sequence.setup;
    // The same without the start key: nothing asked for it.
    let words = "0 press return, 700 release return, 1000 press return, 1700 release return, \
                 2200 press shift+return, 2260 release shift+return, 3000 finished";
    let other = Both::playing(users, words);
    assert!(!other.numbers().contains(&Some("34")));
    other.finds(6, begins);
    // And with a moment between.
    let words = words.replace(
        "2200 press",
        "1900 press ctrl+space, 1960 release ctrl+space, 2200 press",
    );
    let other = Both::playing(users, &words);
    assert!(!other.numbers().contains(&Some("34")));
    other.finds(8, |one| {
        begins(one);
        one.seen.push(Seen::Dropped);
    });
    // Nor a start in a state the new flow stayed in though the key that leads
    // out of it was pressed.
    let states = super::setups::and_a_state(users);
    let words = "0 press return, 700 release return, 1000 press space, 1140 release space, \
                 1141 press alt+space, 1300 release alt+space, 2500 finished, \
                 3000 press ctrl+space";
    assert!(!Both::playing(&states, words)
        .numbers()
        .contains(&Some("34")));
}

/// 4 has the end key on the key whose release was lost, and no other key.
#[test]
fn a_lost_release_covers_only_the_key_it_was_lost_of() {
    let setup = super::setups::many_keys(Macos, HandyKeys);
    let words = "0 press ctrl+f1, 60 release ctrl+f1, 500 press shift+f1, 560 release shift+f1, \
                 700 press f2, 1500 lose the release of f2, 2000 finished, 3000 press shift+f1, \
                 3060 release shift+f1, 4000 finished";
    let both = Both::playing(&setup, words);
    let numbers = both.numbers();
    assert!(!numbers.contains(&Some("4")), "{numbers:?}");
    both.finds(7, |one| {
        one.seen.push(Seen::Dropped);
        one.stands.records = Some(Recorded::Instruction);
    });
}

/// An end key whose release was lost ends the next dictation; in the one that
/// ran already as it was lost it counts as held on.
#[test]
fn a_lost_release_covers_no_end_without_one() {
    let setup = super::setups::as_new(Macos, HandyKeys);
    let words = "0 press $key, 60 release $key, 1000 press $key, 1060 release $key, \
                 1500 finished, 2000 press $key, 2060 release $key, 2500 press v, 2560 release v";
    let both = Both::playing(&setup, words);
    assert_eq!(both.numbers(), []);
    both.finds(7, ends_by_itself);
    let words = "0 press $key, 100 lose the release of $key, 1000 press v, 1060 release v";
    let both = Both::playing(&setup, words);
    assert_eq!(both.numbers(), []);
    both.finds(2, ends_by_itself);
}

/// Only told right before the end key does the start key's release count for
/// it; with a moment between them both flows end the instruction.
#[test]
fn a_release_told_late_covers_no_end_key_after_it() {
    let both = Both::showing("31");
    let numbers = both.numbers();
    assert!(numbers.contains(&Some("31")), "{numbers:?}");
    assert!(numbers.iter().all(Option::is_some), "{numbers:?}");
    let words = "0 press ctrl+space, 200 press tab, 260 release tab, 900 release ctrl+space, \
                 1001 press shift+space, 1100 release shift+space, 2500 finished";
    let both = Both::playing(&both.sequence.setup, words);
    let numbers = both.numbers();
    assert!(!numbers.contains(&Some("31")), "{numbers:?}");
    assert!(numbers.iter().all(Option::is_some), "{numbers:?}");
    both.finds(4, |one| one.stands.records = Some(Recorded::Text));
    both.finds(4, begins);
}

/// What was seen at event `nr`, and what is recorded after it.
fn at_the_press(moments: &[Moment], nr: usize) -> (Vec<Seen>, Option<Recorded>) {
    let of = moments.iter().filter(|one| one.event == nr);
    let records = of.clone().next_back().unwrap().stands.records;
    let seen = of.flat_map(|one| one.seen.clone());
    (seen.collect(), records)
}

fn goes_on(one: &mut Moment) {
    one.seen = vec![Seen::GoesOn];
    one.stands.records = Some(Recorded::Instruction);
}

#[test]
fn the_instruction_s_box_on_another_key_covers_that_key_beside_a_hold_shortcut_alone() {
    let words = "0 press ctrl+space, 1000 press ctrl+f5, 1060 release ctrl+f5, \
                 1500 release ctrl+space, 2000 finished";
    for (platform, library) in [
        (Macos, HandyKeys),
        (Macos, Tauri),
        (Windows, HandyKeys),
        (Windows, Tauri),
    ] {
        let both = Both::playing(&instruction_on_f5(platform, library, None), words);
        both.shows("A");
        let theirs = vec![Seen::ToApp("ctrl+f5".to_string())];
        assert_eq!(at_the_press(&both.today, 1), (theirs, Some(Recorded::Text)));
        let cut = (vec![Seen::GoesOn], Some(Recorded::Instruction));
        assert_eq!(at_the_press(&both.new, 1), cut);
        both.finds(0, takes("f12"));
        both.finds(0, takes("ctrl+f6"));
        both.finds(0, takes("alt+f5"));
        both.finds_at_once(1, ends_by_itself);
        both.finds_at_once(1, |one| one.stands.records = Some(Recorded::Text));
    }
    // Beside a start that is no hold shortcut the key stays the app's.
    let setup = instruction_on_f5(Macos, HandyKeys, Some("alt+f8"));
    let words = "0 press alt+f8, 1000 press alt+f5, 1060 release alt+f5, 1500 release alt+f8, \
                 2000 press alt+f8, 2060 release alt+f8, 2500 finished";
    let both = Both::playing(&setup, words);
    let theirs = vec![Seen::ToApp("alt+f5".to_string())];
    for moments in [&both.today, &both.new] {
        let pressed = at_the_press(moments, 1);
        assert_eq!(pressed, (theirs.clone(), Some(Recorded::Text)));
    }
    assert!(!both.numbers().contains(&Some("A")), "{:?}", both.numbers());
    both.finds_at_once(1, goes_on);
    // The key the lists have goes on to the instruction in both.
    let both = Both::playing(
        &super::setups::as_new(Macos, HandyKeys),
        "0 press ctrl+space, 1000 press ctrl+tab, 1060 release ctrl+tab, \
         1500 release ctrl+space, 2000 finished",
    );
    assert!(!both.numbers().contains(&Some("A")), "{:?}", both.numbers());
    both.finds_at_once(1, |one| one.stands.records = Some(Recorded::Text));
}
