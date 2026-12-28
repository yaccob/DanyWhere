//! The question of [`super`] put to a few steps written by hand, stored
//! through the settings file as the app does, with "Undo" pressed only where
//! the window offers it.

use super::*;
use crate::append_text::KeyPlatform;

/// The settings of `app()` with `change` made, in a window, and the hold time
/// changed in the diagram of the profiles `drawn` after that: each a change of
/// its own, as the page makes them, so that the workflow has the keys.
fn window(change: impl FnOnce(&mut AppSettings), drawn: &[(&str, u64)]) -> (Window, AppSettings) {
    let mut window = Window::new(true);
    let set_up = |s: &mut AppSettings| {
        change(s);
        Ok(())
    };
    window.store(set_up).unwrap();
    for (id, ms) in drawn {
        let edit = json!({ "op": "set_hold_ms", "ms": ms });
        let draw = |s: &mut AppSettings| {
            crate::workflow::page::edit(s, &scope(id), &edit, system_platform()).map(|_| ())
        };
        window.store(draw).unwrap();
    }
    window.watch();
    let before = window.settings.clone();
    (window, before)
}

fn key(id: &str, shortcut: &str) -> Value {
    json!({ "id": id, "name": "", "shortcut": shortcut })
}

/// A key that starts and ends a dictation, `own_2`, in profile `id`.
fn start_and_end(s: &mut AppSettings, id: &str) {
    set_entry(s, id, "end_keys", "end_of_2", key("end_of_2", "f10"));
    set_entry(s, id, "start_keys", "own_2", key("own_2", "f10"));
}

impl Window {
    /// "Change the Default Instead"; the notice's number.
    fn adopt(&mut self, id: &str, field: &str, entry: Option<&str>) -> usize {
        let made = self.made;
        self.take(
            format!("ADOPT {field} {entry:?} of {id}"),
            |s| match entry {
                Some(entry) => adopt_entry_as_default(s, id, field, entry),
                None => adopt_as_default(s, id, field),
            },
        );
        assert_eq!(self.made, made + 1, "{:?}", self.said);
        self.made
    }

    /// "Change the Default Instead" for Play's start shortcut; the numbers of
    /// its notices, the last one first. On Linux a layer takes a start
    /// shortcut only beside an end one with the same combination, so Play's
    /// end goes to the defaults before it there.
    fn adopt_start_of_play(&mut self) -> Vec<usize> {
        let mut numbers = Vec::new();
        if system_platform() == KeyPlatform::Linux {
            let alone = self.store(|s| adopt_entry_as_default(s, PLAY, "start_keys", "own_2"));
            assert_eq!(alone.unwrap_err(), "start-key-cannot-end:own_2");
            numbers.push(self.adopt(PLAY, "end_keys", Some("end_of_2")));
        }
        numbers.push(self.adopt(PLAY, "start_keys", Some("own_2")));
        numbers.reverse();
        numbers
    }

    fn reset(&mut self, id: &str, fields: &[&str]) -> usize {
        let made = self.made;
        let all: Vec<String> = fields.iter().map(|field| field.to_string()).collect();
        self.take(format!("RESET {fields:?} in {id}"), |s| {
            reset_values(s, id, &all)
        });
        assert_eq!(self.made, made + 1, "{:?}", self.said);
        self.made
    }

    fn gone(&mut self, id: &str) -> usize {
        self.delete(id);
        self.made
    }

    /// Presses the "Undo" of notice `number`, which the window offers.
    fn press(&mut self, number: usize) {
        let mut notices = self.notices.iter();
        let index = notices.position(|(one, _)| *one == number).unwrap();
        assert!(self.offered().contains(&index), "{number}: {:?}", self.said);
        assert!(self.undo(index), "{number}: {:?}", self.said);
    }

    /// Presses the "Undo" of notice `number` where the window offers it: a
    /// profile that kept what the change would have taken has it already.
    fn press_where_offered(&mut self, number: usize) {
        let mut notices = self.notices.iter();
        let index = notices.position(|(one, _)| *one == number).unwrap();
        match self.offered().contains(&index) {
            true => self.press(number),
            false => drop(self.notices.remove(index)),
        }
    }

    fn press_all(&mut self, numbers: &[usize]) {
        for number in numbers {
            self.press(*number);
        }
    }

    /// Everything is taken back: is every changed workflow there, or one
    /// press away?
    fn all_there(&self, before: &AppSettings) {
        assert!(self.notices.is_empty(), "{:?}", self.said);
        let lost = lost(self, before);
        assert!(lost.is_empty(), "{lost:?}\n{}", self.said.join("\n"));
    }
}

/// Run 1090: Home, whose workflow was changed, is deleted while the defaults
/// have Play's end shortcut, and comes back while they have its start one.
#[test]
fn a_profile_back_beside_another_start_shortcut_keeps_its_workflow() {
    let (mut window, before) = window(|s| start_and_end(s, PLAY), &[(HOME, 470)]);
    let end = window.adopt(PLAY, "end_keys", Some("end_of_2"));
    let home = window.gone(HOME);
    window.press(end);
    let start = window.adopt_start_of_play();
    window.press(home);
    window.press_all(&start);
    window.all_there(&before);
}

/// Run 1090 without its first change.
#[test]
fn a_profile_deleted_before_the_defaults_change_keeps_its_workflow() {
    let (mut window, before) = window(|s| start_and_end(s, PLAY), &[(HOME, 470)]);
    let home = window.gone(HOME);
    let start = window.adopt_start_of_play();
    window.press(home);
    window.press_all(&start);
    window.all_there(&before);
}

/// Home deleted while the defaults have Play's shortcut, back before or after
/// that is taken back.
#[test]
fn a_profile_deleted_after_the_defaults_change_keeps_its_workflow() {
    for start in [false, true] {
        for profile_first in [false, true] {
            let (mut window, before) = window(|s| start_and_end(s, PLAY), &[(HOME, 470)]);
            let given = match start {
                true => window.adopt_start_of_play(),
                false => vec![window.adopt(PLAY, "end_keys", Some("end_of_2"))],
            };
            let home = window.gone(HOME);
            if profile_first {
                window.press(home);
            }
            window.press_all(&given);
            if !profile_first {
                window.press(home);
            }
            window.all_there(&before);
        }
    }
}

/// Home and Play with the same hold shortcut of their own, as a copy of a
/// profile has it; both workflows are changed after that ([`BOTH`]).
fn a_pair(s: &mut AppSettings) {
    for id in [HOME, PLAY] {
        set_entry(s, id, "hold_keys", "own_2", key("own_2", "f5"));
    }
    set(s, PLAY, "word_list_llm_check", json!(false));
}

const BOTH: [(&str, u64); 2] = [(HOME, 420), (PLAY, 470)];

/// Run 951 whole.
#[test]
fn two_profiles_that_gave_the_same_shortcut_keep_their_workflows() {
    let (mut window, before) = window(a_pair, &BOTH);
    let check = window.adopt(PLAY, "word_list_llm_check", None);
    let of_play = window.adopt(PLAY, "hold_keys", Some("own_2"));
    let of_home = window.adopt(HOME, "hold_keys", Some("own_2"));
    window.press(of_play);
    let play = window.gone(PLAY);
    window.press(play);
    window.press(check);
    window.press_where_offered(of_home);
    window.all_there(&before);
}

/// Run 951 without the profile deleted and the switch of the names' check:
/// the shortcut goes to the defaults from Play, Home gives up its own of the
/// same, and the two are taken back in the order they were made, or the
/// last first.
#[test]
fn a_shortcut_given_to_the_defaults_and_given_up_elsewhere_costs_no_workflow() {
    for in_order in [false, true] {
        for reset in [false, true] {
            let (mut window, before) = window(a_pair, &BOTH);
            let of_play = window.adopt(PLAY, "hold_keys", Some("own_2"));
            let of_home = match reset {
                true => window.reset(HOME, &["hold_keys"]),
                false => window.adopt(HOME, "hold_keys", Some("own_2")),
            };
            let order = match in_order {
                true => [of_play, of_home],
                false => [of_home, of_play],
            };
            for number in order {
                window.press_where_offered(number);
            }
            window
                .said
                .push(format!("in order {in_order}, reset {reset}"));
            window.all_there(&before);
        }
    }
}

/// Run 523 in short: what stood beside Play's workflow is reset and comes back
/// while the defaults have a shortcut more, which goes while Play is there, or
/// gone.
#[test]
fn a_reset_taken_back_beside_another_default_costs_no_workflow() {
    for deleted in [false, true] {
        let (mut window, before) = window(
            |s| set(s, PLAY, "post_process_mode", json!("always")),
            &[(PLAY, 470)],
        );
        let mode = window.reset(PLAY, &["post_process_mode"]);
        let hold = window.adopt(WORK, "hold_keys", Some("mine"));
        window.press(mode);
        if deleted {
            let play = window.gone(PLAY);
            window.press(hold);
            window.press(play);
        } else {
            window.press(hold);
        }
        window.said.push(format!("deleted {deleted}"));
        window.all_there(&before);
    }
}
