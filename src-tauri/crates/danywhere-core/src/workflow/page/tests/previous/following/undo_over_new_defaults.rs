//! "Undo" of a template in a profile, after the defaults got another choice
//! of when to post-process or other shortcuts: the workflow the person had
//! made there comes back as it was, or the undo is turned down and nothing
//! changes. It never comes back as what the defaults make by now, which
//! would take the person's changes away for good and may send a dictation to
//! a language model at an end that was set not to.

use std::collections::BTreeMap;

use super::*;
use crate::dictation_snapshot::{carried_post_processes, wants_post_processing};
use crate::end_keys::EndChoice;
use crate::workflow::stored::since::CHANGED_SINCE;
use crate::workflow::templates::Template;

const MODES: [&str; 3] = ["never", "with_instruction_key", "always"];

/// What the person changed in the profile's workflow before the template.
#[derive(Debug, Clone, Copy, PartialEq)]
enum ByHand {
    Key,
    HoldTime,
    NoLanguageModel,
    WithoutEnd,
}

const BY_HAND: [ByHand; 4] = [
    ByHand::Key,
    ByHand::HoldTime,
    ByHand::NoLanguageModel,
    ByHand::WithoutEnd,
];

/// What changed in the defaults since the template.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Since {
    Nothing,
    Mode(&'static str),
    AnotherEnd,
    EndRenamed,
    EndGone,
}

fn choose(memory: &MemoryFile, mode: &str) {
    crate::settings::update(memory, |settings| {
        let (field, value) = ("post_process_mode", json!(mode));
        crate::profile_layers::set_value(settings, &Scope::Defaults, field, value)
    })
    .unwrap();
}

fn by_hand(memory: &MemoryFile, change: ByHand) {
    let scope = profile_scope();
    let end = || {
        let exits = page_of(memory, &scope).exits;
        let on_f6 = |exit: &EditableExit| exit.keys.as_deref() == Some("f6");
        exits.into_iter().find(on_f6).unwrap()
    };
    let edit = match change {
        ByHand::Key => renamed("f6", "f9"),
        ByHand::HoldTime => json!({ "op": "set_hold_ms", "ms": 650 }),
        ByHand::NoLanguageModel => {
            let end = end();
            let mut steps = end.steps.as_array().unwrap().clone();
            steps.retain(|step| step["do"] != json!("post_process"));
            steps.push(json!({ "do": "send_key", "key": "Enter" }));
            json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps })
        }
        ByHand::WithoutEnd => json!({ "op": "remove_exit", "exit": end().id }),
    };
    edited(memory, &scope, edit);
}

fn since(memory: &MemoryFile, change: Since) {
    let defaults = &Scope::Defaults;
    match change {
        Since::Nothing => {}
        Since::Mode(mode) => choose(memory, mode),
        Since::AnotherEnd => end_in_the_list(memory, defaults, "end_1795307930047", "f4"),
        Since::EndRenamed => drop(edited(memory, defaults, renamed("f6", "f3"))),
        Since::EndGone => crate::settings::update(memory, |settings| {
            crate::profile_layers::remove_entry(settings, defaults, "end_keys", SECOND_END)
        })
        .map(|_| ())
        .unwrap(),
    }
}

/// Which of the profile's ends send a dictation to a language model.
fn sends(memory: &MemoryFile) -> BTreeMap<String, bool> {
    let settings = crate::settings::load(memory);
    let values = values_of(&settings, &profile_scope()).unwrap();
    let followed = crate::workflow::stored::followed(&settings, values.clone());
    let ends = values.end_keys.iter().map(|end| {
        let steps = crate::workflow::stored::end_steps(
            &followed,
            &EndChoice::Key(end.id.clone()),
            false,
            settings.hold_threshold_ms,
            platform(),
            settings.keyboard_implementation,
        );
        let goes = match steps {
            Some(steps) => carried_post_processes(&steps.steps, &values),
            None => wants_post_processing(&values, false, end.post_processes),
        };
        (end.shortcut.clone(), goes)
    });
    ends.collect()
}

fn undone_since(then: &str, change: ByHand, later: Since) -> Option<String> {
    let scope = profile_scope();
    let memory = with_second_end();
    choose(&memory, then);
    by_hand(&memory, change);
    let (had, sent) = (workflow_in(&memory, &scope), sends(&memory));
    let mut undo = None;
    crate::settings::update_made(&memory, MadeBy::Anew, |settings| {
        let template = Template::SeparateKeys;
        undo = Some(apply_template(settings, &scope, template, platform())?);
        Ok(())
    })
    .unwrap();
    since(&memory, later);
    let all = || (state_of(&memory), crate::settings::kept_workflows(&memory));
    let before = all();
    let done = crate::settings::update_made(&memory, MadeBy::TakenBack, |settings| {
        undo_template(settings, undo.as_ref().unwrap())
    })
    .map(|_| ());
    let (back, after) = (same(&had, &workflow_in(&memory, &scope)), sends(&memory));
    // A new key alone the lists say too: it is back, and what is made of it
    // goes by the choice of now.
    let as_chosen = change == ByHand::Key
        && after.keys().eq(sent.keys())
        && matches!(later, Since::Mode(mode) if after.values().all(|goes| *goes == (mode == "always")));
    let right = match &done {
        Ok(()) => back && after == sent || as_chosen,
        Err(code) => code == CHANGED_SINCE && later != Since::Nothing && all() == before,
    };
    // Turned down, "Previous State" still has it, unless the profile's
    // workflow was replaced since, whose state comes first.
    let kept = brought_back(&memory, &scope).is_ok() && same(&had, &workflow_in(&memory, &scope));
    let case = format!("{then}, {change:?}, {later:?}");
    let told = format!("{case}: {done:?}, back {back}, kept {kept}, sent {sent:?}, now {after:?}");
    let replaced = matches!(later, Since::AnotherEnd | Since::EndGone);
    (!right || done.is_err() && !kept && !replaced).then_some(told)
}

/// Every change by hand and every one of the defaults since, with `then` as
/// the choice before.
fn all_since(then: &'static str) -> Vec<String> {
    let others = MODES.into_iter().filter(|mode| *mode != then);
    let since = [
        Since::Nothing,
        Since::AnotherEnd,
        Since::EndRenamed,
        Since::EndGone,
    ];
    let since: Vec<Since> = others.map(Since::Mode).chain(since).collect();
    let cases = since
        .into_iter()
        .flat_map(|later| BY_HAND.map(|change| (change, later)));
    cases
        .filter_map(|(change, later)| undone_since(then, change, later))
        .collect()
}

#[test]
fn a_template_taken_back_after_the_defaults_changed_leaves_what_the_person_made() {
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let threads = MODES.map(|then| scope.spawn(move || all_since(then)));
        let wrong = threads.into_iter().flat_map(|one| one.join().unwrap());
        wrong.collect()
    });
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
