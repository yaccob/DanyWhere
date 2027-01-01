//! DanyWhere: the end of a key held and let go of when the profile changed
//! during its recording (the application in front changed,
//! `app_profiles::choose_at_end`). What counts is what this key means in
//! the profile it ends in, as the workflow's run follows a key into the
//! same state of the other profile's workflow (`workflow::same_state`),
//! never an end that happens to have the same id there; where the key
//! means nothing there, the recording ends all the same, as the profile it
//! ends in says for letting go or for a press by no key of it (A526, A569;
//! `app_profiles::settle_at_end`). A recording never stays hanging, and no
//! text gets lost.

use super::EndChoice;
use crate::key_sides::same_press;
use crate::profiles::ProfileValues;
use crate::workflow::{edit::own_end, phases_of, stored::check_names::MadeBy, Exit, Origin};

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

/// How `end`, made by the keys of `read`, ends a recording in the
/// profile of `own`: a released hold or instruction shortcut, or a pressed end
/// or start shortcut, as the one of the same press there, and `None` where that
/// key means nothing there; every other choice was made by no key, and stays as
/// it is.
///
/// A release is what a hold or instruction shortcut means: a key that is
/// only a start shortcut in `own` means nothing by its release there. It ends
/// the recording all the same, as the workflow's run does, which goes on
/// in `read`'s workflow where `own`'s has no circle that means the same
/// (`workflow::same_state`); what becomes of the text is `own`'s to say
/// (`transcription_coordinator`'s test
/// `a_held_key_that_only_starts_in_the_profile_switched_to_ends_as_the_start_shortcut_there`).
pub fn followed(read: &ProfileValues, own: &ProfileValues, end: &EndChoice) -> Option<EndChoice> {
    let same = |one: &str, keys: &str| !one.trim().is_empty() && same_press(one, keys);
    let (here, there, id, of): (_, _, _, fn(String) -> EndChoice) = match end {
        EndChoice::Held(id) => (&read.hold_keys, &own.hold_keys, id, EndChoice::Held),
        EndChoice::Key(id) => (&read.end_keys, &own.end_keys, id, EndChoice::Key),
        EndChoice::Instruction(id) => {
            let (here, there) = (&read.instruction_keys, &own.instruction_keys);
            (here, there, id, EndChoice::Instruction)
        }
        // Followed as what it says, and still made by no key.
        EndChoice::ByNoKey(said) => return followed(read, own, said).map(EndChoice::by_no_key),
        EndChoice::Start(id) => {
            let keys = &read.start_keys.iter().find(|key| key.id == *id)?.shortcut;
            let mut starts = own.start_keys.iter();
            let there = starts.find(|one| same(&one.shortcut, keys))?;
            return Some(EndChoice::Start(there.id.clone()));
        }
        // A box the other workflow doesn't have, or whose number is another
        // end there.
        EndChoice::OfBox(exit) if is_another(read, own, exit) => return None,
        _ => return Some(end.clone()),
    };
    // Not a key of that profile: found by its id.
    let Some(key) = here.iter().find(|key| key.id == *id) else {
        return Some(end.clone());
    };
    let mut there = there.iter();
    let there = there.find(|one| same(&one.shortcut, &key.shortcut))?;
    Some(of(there.id.clone()))
}

/// What the key of `taken`, an exit of another profile's workflow, ends a recording
/// as in the workflow of `own` at the same event. Of several there first as one that ends
/// what is recorded, the instruction where `spoken`, then as the one of the lowest state;
/// a dictation never as an instruction nobody spoke. `None` where it ends none there.
/// This is for a run that stays in the workflow it began in: one that goes on in `own`'s
/// (`counterpart` in `transcription_coordinator/by_rules/switch.rs`) ends by the same rule
/// as the state it stands in says.
pub fn at_event(own: &ProfileValues, taken: &Exit, spoken: bool, by: &MadeBy) -> Option<EndChoice> {
    let made = crate::workflow::make(own, by.hold_ms, by.platform, by.library).made;
    let phases = phases_of(&made.workflow);
    let key = taken.keys.as_deref()?;
    let same_key = |one: &Exit| one.keys.as_deref().is_some_and(|it| same_press(it, key));
    let of_another = |one: &Exit| !phases.ended_by(one).contains(&spoken);
    let same = |one: &&Exit| one.on == taken.on && same_key(one) && (spoken || !of_another(one));
    let ends = |one: &Exit| match made.origins.get(&one.id)? {
        Origin::Ends(end) => Some(((of_another(one), one.from), end.clone())),
        _ => None,
    };
    let there = made.workflow.exits.iter().filter(same).filter_map(ends);
    Some(there.min_by_key(|(comes, _)| *comes)?.1)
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
/// has no name there: the text goes in as it was spoken, to no language model.
/// Every other choice stays as it is.
pub fn as_begun(
    start: &ProfileValues,
    now: &ProfileValues,
    choice: &EndChoice,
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
    let follows = |candidate: &EndChoice| followed(start, now, candidate).as_ref() == Some(choice);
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

    fn mac_factory() -> ProfileValues {
        let facts = SystemFacts {
            platform: Some(KeyPlatform::Macos),
            ..SystemFacts::default()
        };
        ProfileValues::from_settings(&crate::settings::get_default_settings_for(&facts))
    }

    #[test]
    fn a_pressed_end_shortcut_is_the_one_of_the_same_press_in_the_profile_switched_to() {
        let on = |ends: &[(&str, &str)]| {
            let mut values = mac_factory();
            let ends = ends.iter().map(|(id, keys)| crate::end_keys::EndKey {
                id: id.to_string(),
                shortcut: keys.to_string(),
                ..Default::default()
            });
            values.end_keys = ends.collect();
            values
        };
        let key = |id: &str| EndChoice::Key(id.to_string());
        let read = on(&[("press", "ctrl+space"), ("return", "return")]);
        let own = on(&[("return", "ctrl+space"), ("there", "return")]);
        assert_eq!(followed(&read, &own, &key("return")), Some(key("there")));
        assert_eq!(followed(&read, &own, &key("press")), Some(key("return")));
        // No end shortcut there, though one has its id.
        let own = on(&[("return", "ctrl+space")]);
        assert_eq!(followed(&read, &own, &key("return")), None);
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
            followed(&a, &b, &EndChoice::Held(held)),
            Some(EndChoice::Held(there))
        );
    }

    #[test]
    fn a_held_key_that_means_nothing_in_the_profile_switched_to_is_followed_to_no_end() {
        let a = mac_factory();
        let mut b = a.clone();
        b.hold_keys
            .retain(|hold| !same_press(&hold.shortcut, "ctrl+space"));
        b.start_keys.clear();
        let held = hold_on(&a, "ctrl+space");
        assert_eq!(followed(&a, &b, &EndChoice::Held(held.clone())), None);
    }

    #[test]
    fn a_held_key_that_only_starts_in_the_profile_switched_to_is_followed_to_no_end() {
        // Its release means nothing in `b`, whose start shortcut on the
        // same press ends by a press, not a release.
        let a = mac_factory();
        let mut b = a.clone();
        b.hold_keys.clear();
        b.start_keys[0].id = "start_there".to_string();
        assert!(same_press(&b.start_keys[0].shortcut, "ctrl+space"));
        let held = hold_on(&a, "ctrl+space");
        assert_eq!(followed(&a, &b, &EndChoice::Held(held.clone())), None);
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
            followed(&a, &b, &EndChoice::Instruction(first.id.clone())),
            Some(EndChoice::Instruction(format!("{}_there", first.id)))
        );
        b.instruction_keys.clear();
        assert_eq!(
            followed(&a, &b, &EndChoice::Instruction(first.id.clone())),
            None
        );
    }

    #[test]
    fn a_pressed_end_and_the_ways_without_a_key_stay_as_they_are() {
        let a = mac_factory();
        let b = crate::workflow::tests::users_keys::users_keys();
        for choice in [
            EndChoice::Key("end_1".to_string()),
            EndChoice::InsertOnly,
            EndChoice::Held("a_hold_neither_has".to_string()),
        ] {
            assert_eq!(followed(&a, &b, &choice), Some(choice.clone()));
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
            let there = followed(&a, &b, &said);
            let expected = there.map(|there| EndChoice::ByNoKey(Box::new(there)));
            assert_eq!(followed(&a, &b, &said.by_no_key()), expected);
        }
    }

    /// The same where a press began it: the start shortcut of that press there, and
    /// none that only has its id.
    #[test]
    fn a_press_of_a_start_shortcut_is_followed_by_its_keys() {
        let on = |starts: &[(&str, &str)]| {
            let mut values = mac_factory();
            let starts = starts.iter().map(|(id, keys)| crate::start_keys::StartKey {
                id: id.to_string(),
                shortcut: keys.to_string(),
            });
            values.start_keys = starts.collect();
            values
        };
        let start = |id: &str| EndChoice::Start(id.to_string()).by_no_key();
        let read = on(&[("start", "ctrl+space")]);
        let there = on(&[("start", "f5"), ("another", "ctrl+space")]);
        assert_eq!(
            followed(&read, &there, &start("start")),
            Some(start("another"))
        );
        assert_eq!(
            followed(&read, &on(&[("start", "f5")]), &start("start")),
            None
        );
    }

    #[test]
    fn an_end_in_the_ids_of_the_profile_switched_to_is_taken_back_to_the_one_it_began_in() {
        // macOS's factory holds on ⌃Space as `hold_space`; the user's keys
        // as `hold_ctrl_space`, and on Space as `hold_space`.
        let a = crate::workflow::tests::users_keys::users_keys();
        let b = mac_factory();
        let there = EndChoice::Held(hold_on(&b, "ctrl+space"));
        let begun = as_begun(&a, &b, &there);
        assert_eq!(begun, Some(EndChoice::Held("hold_ctrl_space".to_string())));
        assert_eq!(
            followed(&a, &b, &begun.unwrap_or(EndChoice::InsertOnly)),
            Some(there.clone())
        );
        // A key with no hold shortcut where it began, whose id names
        // another key there: nothing follows into it.
        let mut c = a.clone();
        c.hold_keys
            .retain(|hold| !same_press(&hold.shortcut, "ctrl+space"));
        assert_eq!(as_begun(&c, &b, &there), None);
        // Its id unknown where it began: as it is.
        c.hold_keys.retain(|hold| hold.id != "hold_space");
        assert_eq!(as_begun(&c, &b, &there), Some(there.clone()));
        // Another kind of end stays.
        let key = EndChoice::Key("return".to_string());
        assert_eq!(as_begun(&a, &b, &key), Some(key));
        // The same profile: as it is.
        assert_eq!(as_begun(&b, &b, &there), Some(there));
    }
}
