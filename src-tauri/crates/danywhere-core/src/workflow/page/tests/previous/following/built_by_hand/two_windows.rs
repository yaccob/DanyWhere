//! Two windows show the page at once, each with an "Undo" and a "Previous
//! State" of its own: what a person built in one of them stays one press of
//! "Previous State" away whatever the other one still offers, and a state it
//! shows that is no longer the previous one brings back no other.

use super::*;

/// What the first window did last, before the person built in the second.
#[derive(Debug, Clone, Copy, PartialEq)]
enum First {
    HoldTime,
    EndKey,
    Template,
    PreviousState,
}

/// What the person builds in the second window.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Second {
    HoldTime,
    EndKey,
    EndInTheList,
    Name,
}

/// What they press in the first one then.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pressed {
    Undo,
    PreviousStateItShows,
}

/// Presses "Undo" of a change, `undo`; refused is as good: nothing changes.
fn undone(memory: &MemoryFile, first: First, undo: &Value) -> Result<(), String> {
    let scope = profile_scope();
    let whole = matches!(first, First::Template | First::PreviousState);
    crate::settings::update_made(memory, MadeBy::TakenBack, |settings| match whole {
        true => undo_template(settings, undo).map(drop),
        false => crate::workflow::page::edit(settings, &scope, undo, platform()).map(drop),
    })
    .map(drop)
}

/// "Previous State" as a window sends it that shows `state`.
fn pressed(memory: &MemoryFile, state: &str) -> Result<(), String> {
    crate::settings::update_made(memory, MadeBy::Restored, |settings| {
        let kept = crate::settings::kept_workflows(memory);
        let scope = profile_scope();
        previous::restore(settings, kept.as_ref(), &scope, state, platform()).map(drop)
    })
    .map(drop)
}

/// What became of what was built in the second window; `None` where it runs
/// or one press brings it back, or where an "Undo" took back its own change
/// alone and left what the second window gave, a name.
fn lost(over_a_template: bool, first: First, second: Second, press: Pressed) -> Option<String> {
    let memory = with_profile();
    let scope = profile_scope();
    built(&memory, &scope, 700);
    if over_a_template || first == First::PreviousState {
        template(&memory, &scope, Template::SeparateKeys);
    }
    let end_key = |keys: &str| {
        let end = end_in(&memory, &scope);
        edited(&memory, &scope, key_of(&end, keys)).undo.unwrap()
    };
    let was = workflow_in(&memory, &scope);
    let undo = match first {
        First::HoldTime => hold_ms(&memory, &scope, 800).undo.unwrap(),
        First::EndKey => end_key("f7"),
        First::Template => template(&memory, &scope, Template::OneKeyAsSpoken),
        First::PreviousState => brought_back(&memory, &scope).unwrap(),
    };
    let shows = offered(&memory, &scope).unwrap().id;
    match second {
        Second::HoldTime => drop(hold_ms(&memory, &scope, 900)),
        Second::EndKey => drop(end_key("f8")),
        Second::EndInTheList => end_in_the_list(&memory, &scope, "end_1795307930036", "f9"),
        Second::Name => named(&memory, &scope, "Mine"),
    }
    let own = has(&memory, &scope);
    let own_runs = || {
        let now = has(&memory, &scope);
        same(&now.0, &own.0) && now.1 == own.1
    };
    let done = match press {
        Pressed::Undo => undone(&memory, first, &undo),
        Pressed::PreviousStateItShows => pressed(&memory, &shows),
    };
    if own_runs() {
        return None;
    }
    let taken_alone = press == Pressed::Undo
        && second == Second::Name
        && same(&workflow_in(&memory, &scope), &was)
        && name_of(&memory, &scope) == own.1;
    if taken_alone {
        return None;
    }
    if done.is_err() {
        return Some(format!("refused, {done:?}, and yet changed"));
    }
    match brought_back(&memory, &scope) {
        Ok(_) if own_runs() => None,
        came => Some(format!("another came back: {:?}", came.map(drop))),
    }
}

const FIRSTS: [First; 4] = [
    First::HoldTime,
    First::EndKey,
    First::Template,
    First::PreviousState,
];

const SECONDS: [Second; 4] = [
    Second::HoldTime,
    Second::EndKey,
    Second::EndInTheList,
    Second::Name,
];

/// Whether what was built first is a template's with one change, what the
/// first window did, what was built in the second, and what is pressed then.
type Row = (bool, First, Second, Pressed);

fn none_is_lost(rows: impl IntoIterator<Item = Row>) {
    let mut all = Vec::new();
    for (over, first, second, press) in rows {
        if let Some(why) = lost(over, first, second, press) {
            all.push(format!("{over} {first:?}, {second:?}, {press:?}: {why}"));
        }
    }
    assert!(all.is_empty(), "{} lost:\n{}", all.len(), all.join("\n"));
}

/// Each thing the first window did beside each one built in the second, with
/// one of the two presses in turn, so that each press meets each of either
/// side twice. Left out, and only in the whole table below: the other press,
/// and the same over a template.
#[test]
fn what_was_built_in_one_window_outlives_what_the_other_one_takes_back() {
    let mut rows = Vec::new();
    for (n, first) in FIRSTS.into_iter().enumerate() {
        for (m, second) in SECONDS.into_iter().enumerate() {
            let press = match (n + m) % 2 {
                0 => Pressed::Undo,
                _ => Pressed::PreviousStateItShows,
            };
            rows.push((false, first, second, press));
        }
    }
    none_is_lost(rows);
}

/// The whole table, 64 rows.
#[test]
#[ignore = "takes half a minute"]
fn whatever_was_built_in_one_window_outlives_whatever_the_other_one_takes_back() {
    let mut all = Vec::new();
    for over in [false, true] {
        for first in FIRSTS {
            for second in SECONDS {
                let presses = [Pressed::Undo, Pressed::PreviousStateItShows];
                all.extend(presses.map(|press| (over, first, second, press)));
            }
        }
    }
    none_is_lost(all);
}
