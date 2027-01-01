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

/// Where the profile in front has the dictation, which lies on [`HERE`] in the other one.
#[derive(Debug, Clone, Copy, PartialEq)]
enum There {
    SameKey,
    OtherKey,
    OtherKeyAndIds,
    /// On another key, and on [`HERE`] a hold shortcut that asks a language model.
    OtherKeyBesideAHold,
    /// On another key, and the command drawn to end a recording as a press of that key.
    OtherKeyAndDrawn,
}

use There::*;

/// As in a new installation: the start shortcut asks a language model, the hold shortcut
/// on its key does not.
const NEW: Asks = asks(true, false);

const fn asks(press: bool, hold: bool) -> Asks {
    Asks { hold, end: press }
}

/// What the profile the recording was asked for in and the one in front ask: each of the
/// two everything there is, beside one of a new installation.
const ASKED: [[Asks; 2]; 7] = [
    [NEW, NEW],
    [asks(false, false), NEW],
    [asks(false, true), NEW],
    [asks(true, true), NEW],
    [NEW, asks(false, false)],
    [NEW, asks(false, true)],
    [NEW, asks(true, true)],
];

/// A command from outside is no key that could mean nothing in the profile in front or
/// something else: it ends a recording as it ends one that was all in that profile,
/// whatever the profile says that it was asked for in. By the lists that is as it was
/// spoken, where the start shortcut or the hold shortcut on its key asks no language
/// model; where a person drew it, as drawn.
#[test]
fn a_command_is_no_key_of_the_profile_in_front() {
    let mut wrong = Vec::new();
    for library in LIBRARIES {
        for there in [SameKey, OtherKey, OtherKeyAndIds, OtherKeyBesideAHold, OtherKeyAndDrawn] {
            for (asked, changed) in ASKED.iter().flat_map(|asked| [(asked, false), (asked, true)]) {
                let settings = both(library, there, *asked, changed);
                for by in [BegunBy::Command, BegunBy::Tap, BegunBy::Hold] {
                    for who in [DecidedBy::Rules, DecidedBy::Coordinator] {
                        who.while_it_decides(|| {
                            let ended = |ways, waits| ended(&settings, library, by, ways, waits);
                            let expected = ended([None, None], false);
                            let Asks { hold, end: press } = asked[1];
                            let to_a_model = press && (hold || there == OtherKeyAndDrawn);
                            assert_eq!(expected.1, to_a_model, "{there:?}, {asked:?}, {by:?}");
                            for waits in [false, true] {
                                let found = ended([Some(WORK), None], waits);
                                if found != expected {
                                    wrong.push(format!(
                                        "{}, {who:?}, {by:?}, {there:?}, {asked:?}, changed: \
                                         {changed}, waited: {waits}: {found:?}, not {expected:?}",
                                        library_name(library)
                                    ));
                                }
                            }
                        });
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// The two profiles, [`WORK`] with the dictation on [`HERE`], the defaults with it where
/// `there` says, asking what `asked` says; with workflows `changed` on the page or neither.
fn both(
    library: KeyboardImplementation,
    there: There,
    asked: [Asks; 2],
    changed: bool,
) -> AppSettings {
    let (key, id) = match there {
        SameKey => (HERE, ""),
        OtherKeyAndIds => (ELSEWHERE, "_there"),
        _ => (ELSEWHERE, ""),
    };
    let in_front = |values: &mut ProfileValues| {
        on_one_key(values, key, asked[1]);
        values.start_keys[0].id.push_str(id);
        values.hold_keys[0].id.push_str(id);
        if there == OtherKeyBesideAHold {
            let mut hold = values.hold_keys[0].clone();
            (hold.id, hold.shortcut) = ("another".to_string(), HERE.to_string());
            hold.post_processes = true;
            values.hold_keys.push(hold);
        }
    };
    // The recording runs under the id of the factory's start shortcut (`ends_by`).
    let settings = two_profiles(library, in_front, |values| {
        on_one_key(values, HERE, asked[0]);
        for own in [&mut values.start_keys[0].id, &mut values.hold_keys[0].id] {
            *own = own.trim_end_matches(id).to_string();
        }
    });
    let own = || match changed {
        true => vec![Edit::SetHoldMs { ms: HOLD_MS + 50 }],
        false => Vec::new(),
    };
    let settings = drawn_in(asking_apart(settings), [Some(WORK), None], [own(), own()]);
    match there {
        OtherKeyAndDrawn => with_the_command_drawn(&settings),
        _ => settings,
    }
}

/// The one start shortcut and the one hold shortcut on `keys`, asking what `asks` says.
fn on_one_key(values: &mut ProfileValues, keys: &str, asks: Asks) {
    asks.set(values);
    values.hold_keys.truncate(1);
    values.start_keys[0].shortcut = keys.to_string();
    values.hold_keys[0].shortcut = keys.to_string();
    values.end_keys[0].shortcut = keys.to_string();
}

/// `settings` with the command drawn in the defaults to end every recording as a press of
/// the dictation's key does.
fn with_the_command_drawn(settings: &AppSettings) -> AppSettings {
    let platform = KeyPlatform::current();
    let like = known(settings, platform).end;
    let mut edits = Vec::new();
    for command in exits(settings, platform) {
        if command.from == REST || !crate::workflow::commands::is_for(&command, TOGGLE) {
            continue;
        }
        edits.push(Edit::RemoveExit { exit: command.id });
        edits.push(Edit::AddExit {
            from: Target::Circle(command.from),
            on: On::Command,
            keys: Some(TOGGLE.to_string()),
            ms: None,
            to: Target::Circle(command.to),
            steps: like.steps.clone(),
            like: Some(like.id.clone()),
        });
    }
    edited(settings, DEFAULT_PROFILE_ID, edits, platform)
}

/// The end a command makes of a recording asked for in `ways[0]` `by` that, with `ways[1]`
/// in front, which came there during it or, where it `waits`, before it began: the
/// profile with the end, whether that asks a language model, and whose the text went to.
fn ended(
    settings: &AppSettings,
    library: KeyboardImplementation,
    by: BegunBy,
    ways: [Option<&str>; 2],
    waits: bool,
) -> (String, bool, Vec<String>) {
    let platform = KeyPlatform::current();
    let mut desk = match waits {
        true => while_one_is_worked_on(settings, platform, library),
        false => Desk::new(settings, platform, library),
    };
    desk.profile(ways[0]);
    let key = values(settings, ways[0]).start_keys[0].shortcut.clone();
    match by {
        BegunBy::Command => desk.commanded(TOGGLE),
        BegunBy::Tap => desk.tap(&key),
        BegunBy::Hold => desk.press(&key),
    }
    desk.until(desk.now + 2 * HOLD_MS);
    desk.profile(ways[1]);
    if waits {
        desk.finish();
    }
    assert!(desk.records(), "it began nothing");
    desk.commanded(TOGGLE);
    assert!(!desk.records(), "it runs on");
    let began = ways[usize::from(waits)];
    let snapshot = ends_with(&desk, began, ways[1]);
    let (profile, end, asks, _) = does(&snapshot);
    let to = sent(&desk, [began, ways[1], ways[1]]).to;
    (format!("{profile} {end}"), asks, to)
}
