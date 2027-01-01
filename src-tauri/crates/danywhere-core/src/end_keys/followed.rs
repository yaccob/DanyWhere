//! DanyWhere: the end of a key held and let go of when the profile changed
//! during its recording (the application in front changed,
//! `app_profiles::choose_at_end`). What counts is what this key means in
//! the profile it ends in, as the workflow's run follows a key into the
//! same state of the other profile's workflow (`workflow::same_state`),
//! never an end that happens to have the same id there; where the key
//! means nothing there, the recording ends all the same (A239, 4), as the
//! profile it ends in says for an end no key makes
//! (`app_profiles::settle_at_end`). A recording never stays hanging, and no
//! text gets lost.

use super::EndChoice;
use crate::key_sides::same_press;
use crate::profiles::ProfileValues;
use crate::workflow::commands::is_command;
use crate::workflow::edit::own_end;

/// How a recording that began with `start`'s values and ends with `end`'s
/// ends by `choice`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Followed {
    /// By this end in the profile it ends in.
    In(EndChoice),
    /// The key it ends by means nothing in that profile: by `choice` in the
    /// profile it began in.
    Began(EndChoice),
}

/// Whether `keys` mean something in `values` while they hold a recording:
/// a start or hold shortcut of the same press, whose release the system
/// reports there (`shortcut::profile_sync` registers them all along).
pub fn means_something(values: &ProfileValues, keys: &str) -> bool {
    let same = |shortcut: &str| !shortcut.trim().is_empty() && same_press(shortcut, keys);
    values.hold_keys.iter().any(|hold| same(&hold.shortcut))
        || values.start_keys.iter().any(|start| same(&start.shortcut))
}

/// Whether `keys`, an instruction key that cut a recording, mean something
/// in `values`: an instruction key of the same press, whose release sends
/// the dictation there.
pub fn instruction_means_something(values: &ProfileValues, keys: &str) -> bool {
    values
        .instruction_keys
        .iter()
        .any(|key| !key.shortcut.trim().is_empty() && same_press(&key.shortcut, keys))
}

/// How `choice`, made by `keys` of `start`, ends a recording in the
/// profile of `end`: a released hold or instruction shortcut as the hold or
/// instruction shortcut of the same press there, else in `start`; every
/// other choice was made by a key of the profile in use when it was
/// pressed, or by no key, and stays as it is. So does a command from outside
/// (`keys` its name), whatever end it is drawn like: how it ends a recording is
/// the profile in front's to say (`workflow::commands::command`), and it is no key
/// that could mean something else there, or nothing.
///
/// A release is what a hold or instruction shortcut means: a key that is
/// only a start shortcut in `end` means nothing by its release there. It ends
/// the recording by `start`'s end, as the workflow's run does, which goes on
/// in `start`'s workflow where `end`'s has no circle that means the same
/// (`workflow::same_state`); what becomes of the text is `end`'s to say
/// (`transcription_coordinator`'s test
/// `a_held_key_that_only_starts_in_the_profile_switched_to_ends_as_it_began`).
pub fn followed(
    start: &ProfileValues,
    end: &ProfileValues,
    choice: &EndChoice,
    keys: &str,
) -> Followed {
    if is_command(keys) {
        return Followed::In(choice.clone());
    }
    let same_key = |list_start: &[super::EndKey], list_end: &[super::EndKey], id: &str| {
        let keys = &list_start.iter().find(|key| key.id == id)?.shortcut;
        Some(
            list_end
                .iter()
                .find(|key| !key.shortcut.trim().is_empty() && same_press(&key.shortcut, keys))
                .map(|key| key.id.clone()),
        )
    };
    match choice {
        EndChoice::Held(id) => {
            match same_key(&start.hold_keys, &end.hold_keys, id) {
                Some(Some(there)) => Followed::In(EndChoice::Held(there)),
                Some(None) => Followed::Began(choice.clone()),
                // Not a key of the start's profile: found by its id as before.
                None => Followed::In(choice.clone()),
            }
        }
        EndChoice::Instruction(id) => {
            match same_key(&start.instruction_keys, &end.instruction_keys, id) {
                Some(Some(there)) => Followed::In(EndChoice::Instruction(there)),
                Some(None) => Followed::Began(choice.clone()),
                None => Followed::In(choice.clone()),
            }
        }
        // A box the other workflow doesn't have, or whose number is another
        // end there, ends it as it says in the one it began in.
        EndChoice::OfBox(exit) => {
            if is_another(start, end, exit) {
                Followed::Began(choice.clone())
            } else {
                Followed::In(choice.clone())
            }
        }
        // Followed as what it says, and still made by no key.
        EndChoice::ByNoKey(said) => match followed(start, end, said, keys) {
            Followed::In(there) => Followed::In(there.by_no_key()),
            Followed::Began(said) => Followed::Began(said.by_no_key()),
        },
        _ => Followed::In(choice.clone()),
    }
}

/// Whether the end of a box's own `exit` of `start` isn't one of `other`,
/// though that may have another of its number.
fn is_another(start: &ProfileValues, other: &ProfileValues, exit: &str) -> bool {
    own_end::is_in(start, exit) && !own_end::is_same_in(start, other, exit)
}

/// `choice`, an end in the ids of `now` (the workflow's run decided it in
/// the workflow of the profile whose keys apply now), in the ids of
/// `start`, the profile the recording began in, as the dictation's end
/// takes it: the one [`followed`] makes `choice` again. A released hold or
/// instruction shortcut is the same press's in `start`, else its id as it
/// is where `start` has no entry of that id; `None` where no choice of
/// `start` follows into `choice` (an id of `start` on another key, and the
/// key no entry there). A box's own end whose number is another end of `start`
/// has no name there: the text goes in as it was spoken, to no language model,
/// unless the dictation ends in the profile of `now`, where the exit it took
/// says the end itself (`dictation_snapshot::build_at_end`). Every other choice
/// stays as it is, and so does a command's (`keys` its name).
pub fn as_begun(
    start: &ProfileValues,
    now: &ProfileValues,
    choice: &EndChoice,
    keys: &str,
) -> Option<EndChoice> {
    let (list_start, list_now, id): (&[super::EndKey], &[super::EndKey], &String) = match choice {
        EndChoice::Held(id) => (&start.hold_keys, &now.hold_keys, id),
        EndChoice::Instruction(id) => (&start.instruction_keys, &now.instruction_keys, id),
        EndChoice::OfBox(exit) if is_another(start, now, exit) => return Some(EndChoice::AsSpoken),
        _ => return Some(choice.clone()),
    };
    let wrap = |id: String| match choice {
        EndChoice::Instruction(_) => EndChoice::Instruction(id),
        _ => EndChoice::Held(id),
    };
    let follows = |candidate: &EndChoice| {
        followed(start, now, candidate, keys) == Followed::In(choice.clone())
    };
    let keys = list_now
        .iter()
        .find(|key| &key.id == id)
        .map(|key| &key.shortcut);
    let same_press_there = keys
        .filter(|keys| !keys.trim().is_empty())
        .and_then(|keys| {
            list_start
                .iter()
                .find(|key| !key.shortcut.trim().is_empty() && same_press(&key.shortcut, keys))
        })
        .map(|key| wrap(key.id.clone()));
    same_press_there
        .into_iter()
        .chain(std::iter::once(choice.clone()))
        .find(follows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::append_text::KeyPlatform;
    use crate::settings::SystemFacts;
    use crate::workflow::{TOGGLE, TOGGLE_POST_PROCESS};

    fn mac_factory() -> ProfileValues {
        let facts = SystemFacts {
            platform: Some(KeyPlatform::Macos),
            ..SystemFacts::default()
        };
        ProfileValues::from_settings(&crate::settings::get_default_settings_for(&facts))
    }

    fn hold_on(values: &ProfileValues, keys: &str) -> String {
        values
            .hold_keys
            .iter()
            .find(|hold| crate::key_sides::identical_press(&hold.shortcut, keys))
            .map(|hold| hold.id.clone())
            .unwrap_or_else(|| panic!("a hold shortcut on {keys}"))
    }

    #[test]
    fn a_held_key_ends_as_the_hold_shortcut_of_its_keys_in_the_profile_switched_to() {
        // The case of the proof: macOS's factory holds on ⌃Space as
        // `hold_space`, the user's keys have `hold_space` on Space and
        // `hold_ctrl_space` on ⌃Space.
        let a = mac_factory();
        let b = crate::workflow::tests::users_keys::users_keys();
        let held = hold_on(&a, "ctrl+space");
        let there = hold_on(&b, "ctrl+space");
        assert_ne!(held, there, "the case needs two ids");
        assert_eq!(
            followed(&a, &b, &EndChoice::Held(held), ""),
            Followed::In(EndChoice::Held(there))
        );
    }

    #[test]
    fn a_held_key_that_means_nothing_in_the_profile_switched_to_ends_as_it_began() {
        let a = mac_factory();
        let mut b = a.clone();
        b.hold_keys
            .retain(|hold| !same_press(&hold.shortcut, "ctrl+space"));
        b.start_keys.clear();
        let held = hold_on(&a, "ctrl+space");
        assert_eq!(
            followed(&a, &b, &EndChoice::Held(held.clone()), ""),
            Followed::Began(EndChoice::Held(held))
        );
    }

    #[test]
    fn a_held_key_that_only_starts_in_the_profile_switched_to_ends_as_it_began() {
        // Its release means nothing in `b`, whose start shortcut on the
        // same press ends by a press, not a release.
        let a = mac_factory();
        let mut b = a.clone();
        b.hold_keys.clear();
        b.start_keys[0].id = "start_there".to_string();
        assert!(same_press(&b.start_keys[0].shortcut, "ctrl+space"));
        let held = hold_on(&a, "ctrl+space");
        assert_eq!(
            followed(&a, &b, &EndChoice::Held(held.clone()), ""),
            Followed::Began(EndChoice::Held(held))
        );
        assert!(means_something(&b, "ctrl+space"));
        b.start_keys.clear();
        assert!(!means_something(&b, "ctrl+space"));
    }

    #[test]
    fn a_held_instruction_key_follows_its_keys_too() {
        let a = mac_factory();
        let mut b = a.clone();
        let Some(first) = a.instruction_keys.first().cloned() else {
            panic!("the factory has an instruction shortcut");
        };
        for key in &mut b.instruction_keys {
            key.id = format!("{}_there", key.id);
        }
        assert_eq!(
            followed(&a, &b, &EndChoice::Instruction(first.id.clone()), ""),
            Followed::In(EndChoice::Instruction(format!("{}_there", first.id)))
        );
        b.instruction_keys.clear();
        assert_eq!(
            followed(&a, &b, &EndChoice::Instruction(first.id.clone()), ""),
            Followed::Began(EndChoice::Instruction(first.id))
        );
    }

    /// Where the other profile has the key of that hold shortcut for another, or for none.
    #[test]
    fn a_command_ends_as_the_hold_shortcut_it_is_read_as() {
        let a = mac_factory();
        let b = crate::workflow::tests::users_keys::users_keys();
        let mut none = b.clone();
        none.hold_keys.clear();
        let held = EndChoice::Held(hold_on(&a, "ctrl+space"));
        for other in [&b, &none] {
            assert_ne!(
                followed(&a, other, &held, "ctrl+space"),
                Followed::In(held.clone())
            );
            for name in [TOGGLE, TOGGLE_POST_PROCESS] {
                let stays = Followed::In(held.clone());
                assert_eq!(followed(&a, other, &held, name), stays);
                assert_eq!(as_begun(other, &a, &held, name), Some(held.clone()));
            }
        }
    }

    #[test]
    fn a_pressed_end_and_the_ways_without_a_key_stay_as_they_are() {
        let a = mac_factory();
        let b = crate::workflow::tests::users_keys::users_keys();
        for choice in [
            EndChoice::Key("end_1".to_string()),
            EndChoice::Start("start".to_string()),
            EndChoice::InsertOnly,
            EndChoice::Held("a_hold_neither_has".to_string()),
        ] {
            assert_eq!(followed(&a, &b, &choice, ""), Followed::In(choice.clone()));
        }
    }

    /// "Copy Last Transcript" during a recording a held key began: followed
    /// as that key's release, and still an end no key made.
    #[test]
    fn an_end_no_key_made_is_followed_as_what_it_says() {
        let a = mac_factory();
        let b = crate::workflow::tests::users_keys::users_keys();
        for hold in &a.hold_keys {
            let said = EndChoice::Held(hold.id.clone());
            let expected = match followed(&a, &b, &said, "") {
                Followed::In(there) => Followed::In(EndChoice::ByNoKey(Box::new(there))),
                Followed::Began(said) => Followed::Began(EndChoice::ByNoKey(Box::new(said))),
            };
            assert_eq!(followed(&a, &b, &said.by_no_key(), ""), expected);
        }
        let start = EndChoice::Start("start".to_string()).by_no_key();
        assert_eq!(followed(&a, &b, &start, ""), Followed::In(start.clone()));
    }

    #[test]
    fn an_end_in_the_ids_of_the_profile_switched_to_is_taken_back_to_the_one_it_began_in() {
        // macOS's factory holds on ⌃Space as `hold_space`; the user's keys
        // as `hold_ctrl_space`, and on Space as `hold_space`.
        let a = crate::workflow::tests::users_keys::users_keys();
        let b = mac_factory();
        let there = EndChoice::Held(hold_on(&b, "ctrl+space"));
        let begun = as_begun(&a, &b, &there, "");
        assert_eq!(begun, Some(EndChoice::Held("hold_ctrl_space".to_string())));
        assert_eq!(
            followed(&a, &b, &begun.unwrap_or(EndChoice::InsertOnly), ""),
            Followed::In(there.clone())
        );
        // A key with no hold shortcut where it began, whose id names
        // another key there: nothing follows into it.
        let mut c = a.clone();
        c.hold_keys
            .retain(|hold| !same_press(&hold.shortcut, "ctrl+space"));
        assert_eq!(as_begun(&c, &b, &there, ""), None);
        // Its id unknown where it began: as it is.
        c.hold_keys.retain(|hold| hold.id != "hold_space");
        assert_eq!(as_begun(&c, &b, &there, ""), Some(there.clone()));
        // Another kind of end stays.
        let key = EndChoice::Key("return".to_string());
        assert_eq!(as_begun(&a, &b, &key, ""), Some(key));
        // The same profile: as it is.
        assert_eq!(as_begun(&b, &b, &there, ""), Some(there));
    }
}
