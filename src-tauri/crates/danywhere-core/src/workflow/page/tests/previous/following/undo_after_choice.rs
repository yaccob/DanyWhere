//! "Undo" on the page Workflow after when a dictation is post-processed was
//! chosen since, wherever that was: what was changed comes back, the choice
//! stays, and an ordinary dictation goes to a language model exactly where
//! the button "Post Processing" says so. The window may send it before it has
//! read the choice.

use super::undone_in_defaults::scope_of;
use super::*;
use crate::dictation_snapshot::{carried_post_processes, wants_post_processing};
use crate::end_keys::EndChoice;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::AppSettings;
use crate::workflow::templates::Template;

const MODES: [&str; 3] = ["never", "with_instruction_key", "always"];

/// What is taken back.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Changed {
    Key,
    KeyThenHoldTime,
    Template,
    PreviousState,
}

const CHANGES: [Changed; 4] = [
    Changed::Key,
    Changed::KeyThenHoldTime,
    Changed::Template,
    Changed::PreviousState,
];

fn mode_in(settings: &AppSettings, id: &str) -> String {
    let values = values_of(settings, &scope_of(id)).unwrap();
    let mode = serde_json::to_value(values.post_process_mode).unwrap();
    mode.as_str().unwrap().to_string()
}

fn choose(memory: &MemoryFile, id: &str, mode: &str) {
    crate::settings::update(memory, |settings| {
        let value = json!(mode);
        crate::profile_layers::set_value(settings, &scope_of(id), "post_process_mode", value)
    })
    .unwrap();
}

/// The ends without an instruction where a dictation does otherwise than the
/// layer's choice and the end's box say.
fn against_the_choice(settings: &AppSettings, id: &str) -> Vec<String> {
    let values = values_of(settings, &scope_of(id)).unwrap();
    let followed = crate::workflow::stored::followed(settings, values.clone());
    let taps = values.end_keys.iter();
    let taps = taps.map(|end| (EndChoice::Key(end.id.clone()), end));
    let holds = values.hold_keys.iter();
    let holds = holds.map(|end| (EndChoice::Held(end.id.clone()), end));
    let ends: Vec<_> = taps.chain(holds).collect();
    assert!(ends.len() > 1);
    let mut against = Vec::new();
    for (choice, end) in ends {
        let steps = crate::workflow::stored::end_steps(
            &followed,
            &choice,
            false,
            settings.hold_threshold_ms,
            platform(),
            settings.keyboard_implementation,
        );
        let goes = match steps {
            Some(steps) => carried_post_processes(&steps.steps, &values),
            None => wants_post_processing(&values, false, end.post_processes),
        };
        if goes != values.post_process_mode.post_processes(end.post_processes) {
            against.push(format!("{choice:?} goes: {goes}"));
        }
    }
    against
}

fn template(memory: &MemoryFile, id: &str, by: MadeBy) -> Value {
    let mut undo = None;
    crate::settings::update_made(memory, by, |settings| {
        let template = Template::SeparateKeys;
        undo = Some(apply_template(
            settings,
            &scope_of(id),
            template,
            platform(),
        )?);
        Ok(())
    })
    .unwrap();
    undo.unwrap()
}

/// Makes the change in layer `id`; answers what takes it back. A previous
/// state is brought back over a template, which gave the layer a choice of its
/// own.
fn change(memory: &MemoryFile, id: &str, changed: Changed) -> Value {
    let scope = scope_of(id);
    let edit = |edit: Value| edited(memory, &scope, edit).undo.unwrap();
    match changed {
        Changed::Key => edit(renamed("f6", "f9")),
        Changed::KeyThenHoldTime => {
            edit(renamed("f6", "f9"));
            edit(json!({ "op": "set_hold_ms", "ms": 600 }))
        }
        Changed::Template => template(memory, id, MadeBy::Anew),
        Changed::PreviousState => {
            edit(renamed("f6", "f9"));
            template(memory, id, MadeBy::Anew);
            let state = offered(memory, &scope).unwrap().id;
            let mut undo = None;
            crate::settings::update_made(memory, MadeBy::Restored, |settings| {
                let kept = crate::settings::kept_workflows(memory);
                let kept = kept.as_ref();
                undo = Some(previous::restore(
                    settings,
                    kept,
                    &scope,
                    &state,
                    platform(),
                )?);
                Ok(())
            })
            .unwrap();
            undo.unwrap()
        }
    }
}

fn take_back(memory: &MemoryFile, id: &str, undo: &Value) -> Result<(), String> {
    let edit = undo.get("op").is_some();
    crate::settings::update_made(memory, MadeBy::TakenBack, |settings| match edit {
        true => edit_anywhere(settings, &scope_of(id), undo).map(|_| ()),
        false => undo_template(settings, undo),
    })
    .map(|_| ())
}

/// The layer changed, where the choice is made, what is changed, and the
/// choice before and since.
type Case = (
    &'static str,
    &'static str,
    Changed,
    &'static str,
    &'static str,
);

/// What is wrong once the change is taken back; `None` where `since` is no
/// other choice.
fn taken_back(case: Case) -> Option<Vec<String>> {
    let (layer, chosen_in, changed, then, since) = case;
    let memory = with_second_end();
    choose(&memory, chosen_in, then);
    let undo = change(&memory, layer, changed);
    if mode_in(&crate::settings::load(&memory), chosen_in) == since {
        return None;
    }
    choose(&memory, chosen_in, since);
    let done = take_back(&memory, layer, &undo);
    let settings = crate::settings::load(&memory);
    let shown = mode_in(&settings, layer);
    // The template's choice is the profile's own: the defaults' is none there.
    let own = changed == Changed::PreviousState && layer != chosen_in;
    let stays = if own { "with_instruction_key" } else { since };
    let against = against_the_choice(&settings, layer);
    let right = done.is_ok() && shown == stays && against.is_empty();
    let wrong = format!("{case:?}: {done:?}, shows {shown}, {against:?}");
    Some(if right { Vec::new() } else { vec![wrong] })
}

fn all_taken_back(cases: &[Case]) {
    let found: Vec<Vec<String>> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4)
            .map(|first| {
                let some = cases.iter().skip(first).step_by(4);
                scope.spawn(move || {
                    some.filter_map(|case| taken_back(*case))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let done = threads.into_iter().flat_map(|one| one.join().unwrap());
        done.collect()
    });
    let wrong: Vec<String> = found.iter().flatten().cloned().collect();
    let said = wrong.join("\n");
    assert!(
        !found.is_empty() && wrong.is_empty(),
        "{} of {}:\n{said}",
        wrong.len(),
        found.len()
    );
}

const LAYERS: [(&str, &str); 3] = [
    (DEFAULT_PROFILE_ID, DEFAULT_PROFILE_ID),
    (PROFILE, PROFILE),
    (PROFILE, DEFAULT_PROFILE_ID),
];

#[test]
fn an_undo_after_another_choice_leaves_the_choice_and_sends_nothing_against_it() {
    let mut cases: Vec<Case> = Vec::new();
    for (layer, chosen_in) in LAYERS {
        for (changed, then, since) in [
            (Changed::Key, "always", "with_instruction_key"),
            (Changed::Key, "always", "never"),
            (Changed::Key, "with_instruction_key", "always"),
            (Changed::Template, "always", "never"),
            (Changed::PreviousState, "always", "never"),
        ] {
            cases.push((layer, chosen_in, changed, then, since));
        }
    }
    all_taken_back(&cases);
}

/// Every change, layer and pair of choices, by hand:
/// `cargo test … -- --ignored`.
#[test]
#[ignore = "takes a minute"]
fn every_undo_after_every_other_choice_leaves_the_choice() {
    let mut cases: Vec<Case> = Vec::new();
    for (layer, chosen_in) in LAYERS {
        for changed in CHANGES {
            for (then, since) in MODES.iter().flat_map(|a| MODES.map(|b| (*a, b))) {
                cases.push((layer, chosen_in, changed, then, since));
            }
        }
    }
    all_taken_back(&cases);
}

/// A template gives the profile a choice of its own, which is made the
/// defaults' too: the page's button says the same all along. Taken back, the
/// profile follows the defaults again.
#[test]
fn a_template_taken_back_after_its_choice_became_the_defaults_goes_by_it() {
    let mut wrong = Vec::new();
    let then = "always";
    for by_hand in [false, true] {
        let memory = with_second_end();
        choose(&memory, DEFAULT_PROFILE_ID, then);
        if by_hand {
            edited(
                &memory,
                &scope_of(PROFILE),
                json!({ "op": "set_hold_ms", "ms": 600 }),
            );
        }
        let undo = change(&memory, PROFILE, Changed::Template);
        crate::settings::update(&memory, |settings| {
            crate::profile_layers::adopt_as_default(settings, PROFILE, "post_process_mode")
        })
        .unwrap();
        let done = take_back(&memory, PROFILE, &undo);
        let settings = crate::settings::load(&memory);
        let against = against_the_choice(&settings, PROFILE);
        if done.is_err() || !against.is_empty() {
            let shown = mode_in(&settings, PROFILE);
            wrong.push(format!(
                "{then}, own workflow {by_hand}: {done:?}, shows {shown}, {against:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
