//! What becomes of what was typed during a recording whose profile changed:
//! the profile in front says it, as it says everything about the text but that
//! the recording ends, whether the recording ran already as the profile changed
//! or its start still waited.

use super::*;

/// When the profile changes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Changes {
    /// While the recording runs, before its key's hold time passed or after.
    Early,
    Late,
    /// While its start waits for the dictation before.
    WhileItWaits,
}

const CHANGES: [Changes; 3] = [Changes::Early, Changes::Late, Changes::WhileItWaits];

/// `key` held records, and letting go of it is an end of its own that appends
/// what was typed or, beside the lists' ends, which all do, throws it away.
fn held_and(key: &str, appends: bool) -> Vec<Edit> {
    let mut edits = held(key, false);
    if let (true, Some(Edit::AddExit { steps, .. })) = (appends, edits.last_mut()) {
        steps.push(WorkflowStep::of(Action::AppendTyped));
    }
    edits
}

/// `settings`, where the ends of `layer` on [`HERE`] throw away what was typed.
fn throwing_away(
    settings: &AppSettings,
    platform: KeyPlatform,
    layer: Option<&str>,
) -> AppSettings {
    let library = settings.keyboard_implementation;
    let kept = app::workflow_for(rules(), &keys_of(settings, layer), platform, library);
    let ends = kept
        .made
        .workflow
        .exits
        .iter()
        .filter(|exit| exit.keys.as_deref() == Some(HERE) && exit.appends_typed());
    let mut edits: Vec<_> = ends
        .map(|exit| {
            let mut steps = exit.steps.clone();
            crate::end_steps::append_typed(&mut steps, false);
            let exit = exit.id.clone();
            Edit::SetSteps { exit, steps }
        })
        .collect();
    let id = layer.unwrap_or(DEFAULT_PROFILE_ID);
    // The run has boxes the page doesn't show.
    edits.retain(|edit| stored::edit_layer(&mut settings.clone(), id, edit, platform).is_ok());
    assert!(!edits.is_empty(), "no end to change");
    edited(settings, id, edits, platform)
}

/// `key` held in `began` and let go of with `front` in front, which came there
/// at `changes`: whether the end throws away what was typed.
fn thrown_away(
    settings: &AppSettings,
    platform: KeyPlatform,
    key: &str,
    [began, front]: [Option<&str>; 2],
    changes: Changes,
) -> bool {
    let library = settings.keyboard_implementation;
    let waits = changes == Changes::WhileItWaits;
    let mut desk = match waits {
        true => while_one_is_worked_on(settings, platform, library),
        false => Desk::new(settings, platform, library),
    };
    desk.profile(began);
    desk.press(key);
    let pressed = desk.now;
    let changed = match changes {
        Changes::Early => 100,
        _ => 2 * HOLD_MS,
    };
    desk.until(pressed + changed);
    desk.profile(front);
    if waits {
        desk.finish();
    }
    desk.until(pressed + 3 * HOLD_MS);
    desk.release(key);
    assert!(!desk.records(), "it runs on");
    assert_eq!(desk.differed(), 0);
    let kept = desk.shared.app().kept.last().cloned().expect("it ended");
    // A start that waited is a dictation of the profile it begins in.
    let snapshot = ends_with(&desk, if waits { front } else { began }, front);
    snapshot.ended_by(key, kept).dropped_typed().is_some()
}

/// What is wrong by the rules of each system with each library, whichever of
/// the two profiles is in front: `settings` with what `expected` says of each
/// time the profile changes at.
fn by_every_rule(
    settings: impl Fn(KeyPlatform, KeyboardImplementation, [Option<&str>; 2]) -> AppSettings,
    expected: impl Fn(Changes) -> bool,
) -> Vec<String> {
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        for library in LIBRARIES {
            for ways in [[None, Some(WORK)], [Some(WORK), None]] {
                let settings = settings(platform, library, ways);
                for changes in CHANGES {
                    let found = thrown_away(&settings, platform, HERE, ways, changes);
                    if found != expected(changes) {
                        let library = library_name(library);
                        wrong.push(format!("{platform:?}, {library}, {ways:?}, {changes:?}"));
                    }
                }
            }
        }
    }
    wrong
}

/// The profiles `here` and `there` are drawn in.
fn drawn_here_and_there(
    (platform, library): (KeyPlatform, KeyboardImplementation),
    ways: [Option<&str>; 2],
    drawn: [Vec<Edit>; 2],
) -> AppSettings {
    let settings = two_profiles_on(platform, library, |_| {}, |_| {});
    drawn_on(platform, settings, ways, drawn)
}

/// The profile in front doesn't know the key: letting go of it there is an end
/// without a key, which appends what was typed, whatever the end drawn where the
/// recording began says and whatever those on the other keys in front do.
#[test]
fn what_was_typed_comes_where_the_key_held_is_none_in_front() {
    for appends_here in [false, true] {
        for appends_there in [true, false] {
            let wrong = by_every_rule(
                |platform, library, ways| {
                    let there = held_and(ELSEWHERE, appends_there);
                    let drawn = [held_and(HERE, appends_here), there];
                    drawn_here_and_there((platform, library), ways, drawn)
                },
                |_| false,
            );
            let name = format!("{appends_here}, there {appends_there}");
            assert_eq!(wrong, Vec::<String>::new(), "{name}");
        }
    }
}

/// The key ends one in front too: its end there says it alone, in both
/// directions.
#[test]
fn what_was_typed_goes_as_the_end_of_the_key_in_front_says() {
    for [appends_here, appends_there] in [[true, false], [false, true]] {
        let wrong = by_every_rule(
            |platform, library, ways| {
                let drawn = [appends_here, appends_there].map(|appends| held_and(HERE, appends));
                drawn_here_and_there((platform, library), ways, drawn)
            },
            |_| !appends_there,
        );
        assert_eq!(
            wrong,
            Vec::<String>::new(),
            "{appends_here} to {appends_there}"
        );
    }
}

/// No end in front appends what was typed, so nothing is held back there and its
/// ends say nothing about it: it comes, though the end where the recording began
/// would have thrown it away.
#[test]
fn what_was_typed_comes_where_nothing_is_held_back_in_front() {
    for appends_here in [false, true] {
        let wrong = by_every_rule(
            |platform, library, ways| {
                let mut settings = two_profiles_on(platform, library, |_| {}, |_| {});
                stored::at_every_end(&mut settings, false, platform);
                let drawn = [held_and(HERE, appends_here), held_and(HERE, false)];
                let settings = drawn_on(platform, settings, ways, drawn);
                let another = [held_and(ELSEWHERE, true), Vec::new()];
                let settings = drawn_on(platform, settings, ways, another);
                let holds = ways.map(|layer| {
                    let keys = keys_of(&settings, layer);
                    app::workflow_for(rules(), &keys, platform, library).holds_typed()
                });
                assert_eq!(holds, [true, false]);
                settings
            },
            |_| false,
        );
        assert_eq!(wrong, Vec::<String>::new(), "{appends_here}");
    }
}

/// The same of a hold shortcut of the lists on one key in both, whose end one of
/// the two profiles changed.
#[test]
fn what_was_typed_goes_as_the_hold_shortcut_in_front_says() {
    for throws_in_front in [false, true] {
        let wrong = by_every_rule(
            |platform, library, ways| {
                let on_here = |values: &mut ProfileValues| {
                    values.hold_keys.truncate(1);
                    values.hold_keys[0].shortcut = HERE.to_string();
                };
                let settings = two_profiles_on(platform, library, on_here, on_here);
                // Else it would follow the defaults' workflow.
                let own = vec![Edit::SetHoldMs { ms: HOLD_MS + 50 }];
                let settings = edited(&settings, WORK, own, platform);
                let layer = ways[usize::from(throws_in_front)];
                throwing_away(&settings, platform, layer)
            },
            |_| throws_in_front,
        );
        assert_eq!(wrong, Vec::<String>::new(), "{throws_in_front}");
    }
}

/// Without a change of the profile the end drawn says it, as ever.
#[test]
fn what_was_typed_goes_as_drawn_where_the_profile_stays() {
    for appends in [false, true] {
        for platform in SYSTEMS {
            for library in LIBRARIES {
                for layer in [None, Some(WORK)] {
                    let drawn = [held_and(HERE, appends), Vec::new()];
                    let other = layer.map_or(Some(WORK), |_| None);
                    let settings = drawn_here_and_there((platform, library), [layer, other], drawn);
                    for changes in CHANGES {
                        let found = thrown_away(&settings, platform, HERE, [layer; 2], changes);
                        assert_eq!(found, !appends, "{platform:?}, {layer:?}, {changes:?}");
                    }
                }
            }
        }
    }
}
