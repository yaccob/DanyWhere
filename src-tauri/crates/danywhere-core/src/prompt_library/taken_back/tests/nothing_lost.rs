//! Prompts deleted, changed and taken back among others that take their names
//! and ids meanwhile, made at random with a fixed seed. What holds then
//! needs no second settings: every prompt there was has its text again and
//! its name (with a number where another prompt had that name as it came
//! back), and nothing that came meanwhile is gone.

use super::*;
use crate::workflow::tests::random_lists::Numbers;

const NAMES: [&str; 5] = ["Diktat", "Absätze", "Mail", "Brief", "Fax"];

enum Done {
    Deleted(DeletedPrompt),
    Updated(UpdatedPrompt),
}

fn id_of(done: &Done) -> &str {
    match done {
        Done::Deleted(deleted) => &deleted.prompt.id,
        Done::Updated(updated) => &updated.before.id,
    }
}

/// Takes one back that the window offers: of each prompt the last.
fn undo(s: &mut AppSettings, pending: &mut Vec<Done>, numbers: &mut Numbers) -> String {
    let last = |at: &usize| {
        let mut later = pending[at + 1..].iter();
        later.all(|done| id_of(done) != id_of(&pending[*at]))
    };
    let offered: Vec<usize> = (0..pending.len()).filter(last).collect();
    let done = pending.remove(offered[numbers.below(offered.len())]);
    match &done {
        Done::Deleted(deleted) => restore(s, deleted),
        Done::Updated(updated) => take_back_update(s, updated).unwrap(),
    }
    format!("undo {}", id_of(&done))
}

/// What is wrong with `s` once everything is taken back.
fn wrong(s: &AppSettings, came: &[String]) -> Option<String> {
    let now = library(s);
    for (_, name, text) in library(&stored()) {
        let Some((_, is, _)) = now.iter().find(|(_, _, there)| *there == text) else {
            return Some(format!("the text of {name} is gone"));
        };
        let numbered = is
            .strip_prefix(name)
            .is_some_and(|rest| rest.starts_with(" ("));
        if *is != name && !numbered {
            return Some(format!("{name} is called {is}"));
        }
    }
    let gone = came
        .iter()
        .find(|text| now.iter().all(|(_, _, there)| there != text));
    gone.map(|text| format!("{text} is gone"))
}

#[test]
fn whatever_takes_a_name_or_an_id_meanwhile() {
    const RUNS: usize = 2000;
    let mut numbers = Numbers(0x0691_2026_1225);
    let mut failed = Vec::new();
    for run in 0..RUNS {
        let mut s = stored();
        let (mut pending, mut said, mut came) = (Vec::new(), Vec::new(), Vec::new());
        for step in 0..4 + numbers.below(12) {
            let at = numbers.below(s.post_process_prompts.len());
            let LLMPrompt { id, name, prompt } = s.post_process_prompts[at].clone();
            let other = NAMES[numbers.below(NAMES.len())];
            let text = format!("Text {step}.");
            match numbers.below(8) {
                0 if add(&mut s, other, &text, step as i64).is_ok() => {
                    said.push(format!("add {other}"));
                    came.push(text);
                }
                1..=3 => {
                    let name = if numbers.below(3) == 0 { &name } else { other };
                    let text = if numbers.below(3) == 0 {
                        &prompt
                    } else {
                        &text
                    };
                    if let Ok(updated) = update(&mut s, &id, name, text) {
                        said.push(format!("update {id} to {name}, {text}"));
                        pending.push(Done::Updated(updated));
                    }
                }
                4 | 5 => {
                    if let Ok(deleted) = delete(&mut s, &id, None) {
                        said.push(format!("delete {id}"));
                        pending.push(Done::Deleted(deleted));
                    }
                }
                6 => {
                    let id = ["a", "b", "c"][numbers.below(3)];
                    let file = [LLMPrompt {
                        id: id.to_string(),
                        name: other.to_string(),
                        prompt: text.clone(),
                    }];
                    said.push(format!("import {id} as {other}, {text}"));
                    import_prompts(&mut s, &file, &[entry(id, true)], &[], "Office");
                    came.push(text);
                }
                _ if !pending.is_empty() => said.push(undo(&mut s, &mut pending, &mut numbers)),
                _ => {}
            }
        }
        while !pending.is_empty() {
            said.push(undo(&mut s, &mut pending, &mut numbers));
        }
        if let Some(what) = wrong(&s, &came) {
            failed.push((said.len(), format!("{run}: {what}: {}", said.join("; "))));
        }
    }
    failed.sort();
    let told: Vec<&str> = failed.iter().take(3).map(|(_, run)| run.as_str()).collect();
    let count = failed.len();
    assert!(failed.is_empty(), "{count} of {RUNS}:\n{}", told.join("\n"));
}
