//! What the page "Workflow" does to a workflow ([`apply`]): it adds a box,
//! makes one another or takes it away, names a state, or puts back what a
//! workflow was (undo). Nothing else (user, 2026-12-29): no box is added, led
//! elsewhere, joined with another or taken away beside the one the person
//! changed, also where something is missing around it then, as the release of a
//! key that is down at rest, and where nothing leads to a state any more. What
//! is missing the picture says, and such a box doesn't run. Only a deletion
//! takes along what was possible only by what goes (user, 2026-12-31,
//! [`leave_possible`]).
//!
//! A box that ends a recording and does something else now stands for itself
//! ([`of_end::untie`]); every other note of the file stays as it is.
//!
//! Refused is only what can't be read in one way alone ([`refused`]). Every other
//! box is stored, also one that can't run as it stands: it alone doesn't
//! ([`edit::named`]) and says why.
//!
//! What a template adds is built by it, with the releases
//! (`stored::edit_layer`). What the lists of keys would change in a workflow so
//! that a box of it can't run any more isn't made ([`brings_a_fault`]): nobody
//! drew that.

use std::collections::{HashMap, HashSet};

use super::checks::{faults, phases_of, same_event, same_key_of, twice, unclear, Problem};
use super::complete::changing::puts_back;
use super::complete::{circles_of, COMPLETE};
use super::edit::{
    self, change_keys, keep_origins_of_its_exits, of_end, times_in_range, with_origins, Edit,
    EditContext, Edited, News, Refused, Told,
};
use super::from_lists::Made;
use super::happening::happening;
use super::model::{Exit, On, Trigger, Workflow};
use super::numbers::drawn;
use super::rules::rules;
use super::stored::{forget_changed, what_runs};

/// `workflow` with `edit` made to it, or why it isn't. Both name the entry of
/// the lists each box stands for ([`with_origins`]).
pub fn apply(workflow: &Workflow, edit: &Edit, context: &EditContext) -> Result<Edited, Refused> {
    let workflow = &with_origins(workflow, context.lists);
    let taken = drawn::beside_circles(workflow);
    let mut news = News {
        made: HashMap::new(),
        taken: &taken,
    };
    let mut changed = workflow.clone();
    edit::change(&mut changed, edit, &mut news)?;
    let back = puts_back(edit);
    // What is put back brings its own marks.
    if !back {
        still_waiting(workflow, &mut changed);
    }
    if only_removes(edit) {
        leave_possible(workflow, &mut changed);
    }
    if !back {
        in_place_of_ignored(workflow, &mut changed);
        of_end::untie(workflow, &mut changed, context.lists);
    }
    changed = with_origins(&changed, context.lists);
    keep_origins_of_its_exits(&mut changed);
    forget_changed(workflow, &mut changed, back);
    if !back && changed != *workflow {
        drawn::keep_seen(workflow, &mut changed);
    }
    times_in_range(&[workflow, &context.lists.workflow], &changed)?;
    // What is put back was there before.
    if !back {
        refused(workflow, &changed, context)?;
    }
    Ok(told(workflow, changed))
}

/// Whether `edit` takes boxes away and does nothing else.
fn only_removes(edit: &Edit) -> bool {
    match edit {
        Edit::Several { edits } => !edits.is_empty() && edits.iter().all(only_removes),
        _ => matches!(edit, Edit::RemoveExit { .. }),
    }
}

/// Leaves of `workflow`, which is `before` with something deleted, what is
/// possible without that:
///
/// - of the keys that wait for a release or a hold time, all but those that could
///   come `before` and can't any more ([`happening`]). One that couldn't come
///   before stays, as the release of a key that was changed since, and so does
///   each where there are too many ways to look through;
/// - of the boxes, those one gets to from rest, by a command from outside too:
///   every other one goes, also one that was loose before, with the names of the
///   states that go and their numbers in the mark ([`COMPLETE`]), which a state
///   drawn later may get.
pub(super) fn leave_possible(before: &Workflow, workflow: &mut Workflow) {
    if let (Some(could), Some(can)) = (happening(before), happening(workflow)) {
        let never = &could - &can;
        without(workflow, |key| {
            matches!(key.on, On::Release | On::Time) && never.contains(&*key.name())
        });
    }
    let reached = phases_of(workflow);
    let stays = |circle: &u32| reached.get(circle).is_some();
    workflow.exits.retain(|exit| stays(&exit.from));
    workflow.circle_names.retain(|circle, _| stays(circle));
    if let Some(mut marked) = workflow.extra.get(COMPLETE).and_then(circles_of) {
        marked.retain(stays);
        workflow.extra.insert(COMPLETE.to_string(), marked.into());
    }
}

/// Takes each key of `workflow` that `goes` from its box, the box too where it
/// was the last.
pub(super) fn without(workflow: &mut Workflow, goes: impl Fn(&Trigger) -> bool) {
    for exit in workflow.exits.clone() {
        let (went, stay): (Vec<Trigger>, Vec<Trigger>) = exit.triggers().partition(&goes);
        let keys = stay.iter().filter_map(|key| key.keys);
        let keys: Vec<String> = keys.map(str::to_string).collect();
        if stay.is_empty() {
            workflow.exits.retain(|other| other.id != exit.id);
        } else if !went.is_empty() {
            let _ = change_keys(workflow, &[exit.id], |exit| exit.set_keys(keys.clone()));
        }
    }
}

/// A box the change of `before` drew takes the place of the entry that says that
/// its state ignores the key, which no picture shows.
fn in_place_of_ignored(before: &Workflow, changed: &mut Workflow) {
    let is_new = |exit: &&Exit| !before.exits.contains(exit);
    let new: Vec<Exit> = changed.exits.iter().filter(is_new).cloned().collect();
    changed.exits.retain(|exit| {
        let ignored = exit.on == On::Press && rules().ignores(exit) && !is_new(&exit);
        let on_it = |new: &Exit| new.from == exit.from && same_event(new, exit);
        !(ignored && new.iter().any(on_it))
    });
}

/// `changed`, made of `workflow`, with whether it is another one.
fn told(workflow: &Workflow, changed: Workflow) -> Edited {
    let told = match changed == *workflow {
        true => Told::Unchanged,
        false => Told::Changed,
    };
    Edited {
        workflow: changed,
        told,
    }
}

/// Leaves in the mark of `changed` ([`COMPLETE`]) the states that only wait for
/// a release and that the change of `before` didn't draw at: where a person
/// drew, the state is one like any other, and so is one that leads there. One
/// that waits for another key now, as with a key renamed, still only waits.
fn still_waiting(before: &Workflow, changed: &mut Workflow) {
    let Some(marked) = changed.extra.get(COMPLETE).and_then(circles_of) else {
        return;
    };
    let mut waiting = marked.clone();
    let boxes = |workflow: &Workflow, circle: u32| -> Vec<Exit> {
        let mut exits: Vec<Exit> = workflow.exits_from(circle).cloned().collect();
        for exit in &mut exits {
            exit.set_keys(None);
        }
        exits
    };
    waiting.retain(|circle| {
        boxes(before, *circle) == boxes(changed, *circle)
            && before.circle_names.get(circle) == changed.circle_names.get(circle)
    });
    loop {
        let still = waiting.clone();
        let drawn_at = |circle: &u32| marked.contains(circle) && !still.contains(circle);
        waiting.retain(|circle| {
            let mut out = changed.exits_from(*circle);
            !out.any(|exit| drawn_at(&exit.to))
        });
        if waiting == still {
            break;
        }
    }
    changed.extra.insert(COMPLETE.to_string(), waiting.into());
}

/// Refuses `changed`, made of `workflow`, where it says something that can't be
/// read in one way alone ([`unclear`]) and that `workflow` doesn't say of the same
/// box, by the code the page has a sentence for: `key-in-state:<exit>` names the
/// exit that has the key there already.
fn refused(workflow: &Workflow, changed: &Workflow, context: &EditContext) -> Result<(), Refused> {
    let had = unclear(workflow, &context.checks);
    let mut brought = unclear(changed, &context.checks);
    let same = |now: &Problem, had: &Problem| match now {
        Problem::KeyTwice { .. } => now == had,
        _ => (now.code(), now.exit()) == (had.code(), had.exit()),
    };
    brought.retain(|now| !had.iter().any(|had| same(now, had)));
    let Some(first) = brought.first() else {
        return Ok(());
    };
    let Problem::KeyTwice { exits, .. } = first else {
        return Err(Refused::new(format!("breaks:{}", first.code())));
    };
    let mut twice = twice(changed).into_iter();
    let keys = twice.find(|keys| keys.map(|key| &key.exit.id) == exits.each_ref());
    let was_there = |key: &Trigger| {
        let mut before = workflow.triggers();
        before.any(|before| {
            (&before.id, before.from, &before.on) == (&key.id, key.from, &key.on)
                && same_key_of(before, *key)
        })
    };
    let there = keys.into_iter().flatten().find(was_there);
    let there = there.map_or(&exits[0], |key| &key.exit.id);
    Err(Refused::new(format!("key-in-state:{there}")))
}

/// Whether `changed`, made of `workflow` by a change of the lists, has a box at
/// fault by itself that would run otherwise ([`faults`]), or two on one key: such
/// a change can't be said in the drawing. What was so before stays the person's
/// to mend. Each beside its own lists.
pub(super) fn brings_a_fault(
    (workflow, then): (&Workflow, &EditContext),
    (changed, now): (&Workflow, &EditContext),
) -> bool {
    let at_fault = |workflow: &Workflow, context: &EditContext| -> HashSet<String> {
        let workflow = workflow.clone();
        let (Made { workflow, .. }, _) = what_runs(Made {
            workflow,
            ..context.lists.clone()
        });
        let twice = twice(&workflow).into_iter();
        let twice = twice.map(|[key, _]| key.name().into_owned());
        let faults = faults(&workflow, &context.checks).into_keys();
        faults.chain(twice).collect()
    };
    !at_fault(changed, now).is_subset(&at_fault(workflow, then))
}
