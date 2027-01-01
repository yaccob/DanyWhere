//! A command from outside that ends a recording whose profile changed, during it or while
//! its start waited.

use super::*;
use crate::workflow::TOGGLE;

/// What a recording that a command ends was begun by.
#[derive(Debug, Clone, Copy, PartialEq)]
enum BegunBy {
    Command,
    Tap,
    /// A key that is still down as the command comes.
    Hold,
}

/// A command from outside is no key that could mean nothing in the profile in front: it
/// brings the text as it was spoken, as both profiles say. In both the start shortcut asks
/// a language model and the hold shortcut on the same key does not, whether that is one key
/// in both or two, under the same ids or not, and whether their workflows were changed on
/// the page or are as the lists make them.
#[test]
fn a_command_is_no_key_of_the_profile_in_front() {
    let ways = [Some(WORK), None];
    let mut wrong = Vec::new();
    for library in LIBRARIES {
        for (key, id) in [(HERE, ""), (ELSEWHERE, ""), (ELSEWHERE, "_there")] {
            for changed in [false, true] {
                let settings = spoken_by_both(library, key, id, changed);
                for waits in [false, true] {
                    for by in [BegunBy::Command, BegunBy::Tap, BegunBy::Hold] {
                        for who in [DecidedBy::Rules, DecidedBy::Coordinator] {
                            let found = who.while_it_decides(|| {
                                let (desk, began) =
                                    commanded_into(&settings, library, by, ways, waits);
                                let snapshot = ends_with(&desk, began, None);
                                let (profile, end, asks, _) = does(&snapshot);
                                let to = sent(&desk, [began, None, None]).to;
                                (profile.to_string(), end.to_string(), asks, to)
                            });
                            let hold = &values(&settings, None).hold_keys[0].id;
                            let profile = DEFAULT_PROFILE_ID.to_string();
                            if found != (profile, format!("hold:{hold}"), false, vec![]) {
                                wrong.push(format!(
                                    "{}, {who:?}, {by:?}, on {key}, ids{id}, changed: {changed}, \
                                     waited: {waits}: {found:?}",
                                    library_name(library)
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// The two profiles, [`WORK`] with the dictation on [`HERE`], the defaults with it on `key`
/// under ids that end in `id`, both with a workflow changed on the page or neither.
fn spoken_by_both(
    library: KeyboardImplementation,
    key: &str,
    id: &str,
    changed: bool,
) -> AppSettings {
    let in_front = |values: &mut ProfileValues| {
        spoken_by_its_hold(values, key);
        values.start_keys[0].id.push_str(id);
        values.hold_keys[0].id.push_str(id);
    };
    // The recording runs under the id of the factory's start shortcut (`ends_by`).
    let settings = two_profiles(library, in_front, |values| {
        spoken_by_its_hold(values, HERE);
        for own in [&mut values.start_keys[0].id, &mut values.hold_keys[0].id] {
            *own = own.trim_end_matches(id).to_string();
        }
    });
    let own = || match changed {
        true => vec![Edit::SetHoldMs { ms: HOLD_MS + 50 }],
        false => Vec::new(),
    };
    drawn_in(settings, [Some(WORK), None], [own(), own()])
}

/// The one start shortcut and the one hold shortcut on `keys`, of which only the press
/// asks a language model, as in a new installation.
fn spoken_by_its_hold(values: &mut ProfileValues, keys: &str) {
    Asks::only_by(false).set(values);
    values.hold_keys.truncate(1);
    values.start_keys[0].shortcut = keys.to_string();
    values.hold_keys[0].shortcut = keys.to_string();
    values.end_keys[0].shortcut = keys.to_string();
}

/// A recording asked for in `ways[0]` `by` that, and ended by a command with `ways[1]` in
/// front, which came there during it or, where it `waits`, before it began; with the
/// profile it began in.
fn commanded_into<'a>(
    settings: &AppSettings,
    library: KeyboardImplementation,
    by: BegunBy,
    ways: [Option<&'a str>; 2],
    waits: bool,
) -> (Desk, Option<&'a str>) {
    let platform = KeyPlatform::current();
    let mut desk = match waits {
        true => while_one_is_worked_on(settings, platform, library),
        false => Desk::new(settings, platform, library),
    };
    desk.profile(ways[0]);
    match by {
        BegunBy::Command => desk.commanded(TOGGLE),
        BegunBy::Tap => desk.tap(HERE),
        BegunBy::Hold => desk.press(HERE),
    }
    desk.until(desk.now + 2 * HOLD_MS);
    desk.profile(ways[1]);
    if waits {
        desk.finish();
    }
    assert!(desk.records(), "it began nothing");
    desk.commanded(TOGGLE);
    assert!(!desk.records(), "it runs on");
    (desk, ways[usize::from(waits)])
}
