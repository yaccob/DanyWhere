//! Workflows with many keys, as a person adds them on the page.

use super::super::edit::{Edit, EditContext, Target};
use super::*;
use crate::end_keys::EndKey;
use crate::profiles::ProfileValues;
use crate::start_keys::StartKey;
use crate::workflow::change::apply;

/// What is added for each key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Adds {
    /// A start key like the first one.
    Starts,
    /// A key that ends as the first one does.
    Ends,
    /// A key that records while it is held.
    Holds,
    /// A key to tap or to hold.
    TapsOrHolds,
    /// A start key with a recording and an end of its own.
    OwnEnds,
    /// One after the other of all these.
    Mixed,
    /// The same after a hold key that is a modifier of all the others.
    BesideAModifier,
}

pub(crate) const KINDS: [Adds; 7] = [
    Adds::Starts,
    Adds::Ends,
    Adds::Holds,
    Adds::TapsOrHolds,
    Adds::OwnEnds,
    Adds::Mixed,
    Adds::BesideAModifier,
];

/// The key the simplest workflow starts and ends with.
const FIRST: &str = "ctrl+space";

/// The added key number `index`.
fn key(index: usize) -> String {
    let with = ["ctrl", "ctrl+shift", "ctrl+option"][index / 12];
    format!("{with}+f{}", index % 12 + 1)
}

/// The simplest workflow: one key that starts and ends.
fn simplest(context: &CheckContext) -> Made {
    let mut values = ProfileValues::from_settings(&crate::settings::get_default_settings());
    values.start_keys = vec![StartKey {
        id: "one".to_string(),
        shortcut: FIRST.to_string(),
    }];
    values.end_keys = vec![EndKey {
        id: "one_end".to_string(),
        shortcut: FIRST.to_string(),
        ..EndKey::default()
    }];
    values.hold_keys.clear();
    values.instruction_keys.clear();
    from_lists(&values, 300, context.platform, context.library)
}

fn adds(from: Target, on: On, keys: &str, to: Target, like: Option<&Exit>) -> Edit {
    Edit::AddExit {
        from,
        on,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        steps: like.map(|exit| exit.steps.clone()).unwrap_or_default(),
        like: like.map(|exit| exit.id.clone()),
    }
}

/// The change that adds the key number `index` to `workflow`.
fn addition(workflow: &Workflow, kind: Adds, index: usize) -> Edit {
    let keys = key(index);
    match kind {
        Adds::Mixed => added(workflow, KINDS[index % 5], &keys),
        Adds::BesideAModifier if index == 0 => added(workflow, Adds::Holds, "ctrl_right"),
        Adds::BesideAModifier => added(workflow, KINDS[index % 5], &keys),
        kind => added(workflow, kind, &keys),
    }
}

/// The change that adds `keys` to `workflow`.
fn added(workflow: &Workflow, kind: Adds, keys: &str) -> Edit {
    const HOME: Target = Target::Circle(REST);
    let (new, long) = (Target::New(1), Target::New(2));
    let press = |from: u32| {
        workflow
            .exits_from(from)
            .find(|exit| exit.on == On::Press && exit.keys.as_deref() == Some(FIRST))
            .expect("the first key")
    };
    let begin = press(REST);
    let finish = press(begin.to);
    let text = Target::Circle(begin.to);
    let edits = match kind {
        Adds::Starts => vec![adds(HOME, On::Press, keys, text, Some(begin))],
        Adds::Ends => vec![adds(text, On::Press, keys, HOME, Some(finish))],
        Adds::Holds | Adds::TapsOrHolds => vec![
            adds(HOME, On::Press, keys, new, Some(begin)),
            if kind == Adds::Holds {
                Edit::AddExit {
                    from: new,
                    on: On::Release,
                    keys: Some(keys.to_string()),
                    ms: None,
                    to: HOME,
                    steps: vec![Step::of(Action::DiscardRecording)],
                    like: None,
                }
            } else {
                adds(new, On::Release, keys, text, None)
            },
            adds(new, On::Time, keys, long, None),
            adds(long, On::Release, keys, HOME, Some(finish)),
        ],
        Adds::OwnEnds => vec![
            adds(HOME, On::Press, keys, new, Some(begin)),
            adds(new, On::Press, keys, HOME, Some(finish)),
        ],
        Adds::Mixed | Adds::BesideAModifier => unreachable!("made of the others"),
    };
    Edit::Several { edits }
}

/// The simplest workflow, then with one key more each, up to `most`.
pub(crate) fn growing(kind: Adds, most: usize, context: &CheckContext) -> Vec<Workflow> {
    let lists = simplest(context);
    let context = EditContext {
        checks: context.clone(),
        lists: &lists,
    };
    let mut all = vec![lists.workflow.clone()];
    for index in 0..most {
        let before = &all[index];
        let edited = apply(before, &addition(before, kind, index), &context)
            .unwrap_or_else(|why| panic!("{kind:?} {index}: {why:?}"));
        all.push(edited.workflow);
    }
    all
}

/// The workflow the lists make with `keys` keys: a key that starts and
/// ends, one that instructs, and hold, end and start keys in turn.
pub(crate) fn listed(keys: usize, context: &CheckContext) -> Workflow {
    let entry = |id: String, shortcut: String| EndKey {
        id,
        shortcut,
        ..EndKey::default()
    };
    let mut values = ProfileValues::from_settings(&crate::settings::get_default_settings());
    let start = |id: String, shortcut: String| StartKey { id, shortcut };
    values.start_keys = vec![start("one".to_string(), FIRST.to_string())];
    values.end_keys = vec![entry("one_end".to_string(), FIRST.to_string())];
    values.hold_keys.clear();
    values.instruction_keys = vec![entry("tab".to_string(), "tab".to_string())];
    for index in 0..keys.saturating_sub(2) {
        let (id, keys) = (format!("added{index}"), key(index));
        match index % 3 {
            0 => values.hold_keys.push(entry(id, keys)),
            1 => values.end_keys.push(entry(id, keys)),
            _ => values.start_keys.push(start(id, keys)),
        }
    }
    from_lists(&values, 300, context.platform, context.library).workflow
}
