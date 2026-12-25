//! Prompts deleted and changed, and all of it taken back among other
//! changes, made at random with a fixed seed: once everything is taken back,
//! the settings are those of a person who made the same other changes and
//! never deleted or changed one.

use super::*;
use crate::workflow::tests::random_lists::Numbers;

enum Done {
    Deleted(DeletedPrompt),
    Updated(UpdatedPrompt),
}

impl Done {
    fn id(&self) -> &str {
        match self {
            Done::Deleted(deleted) => &deleted.prompt.id,
            Done::Updated(updated) => &updated.before.id,
        }
    }
}

struct Two {
    undoes: AppSettings,
    never: AppSettings,
    /// What can still be taken back, in the order it was done.
    pending: Vec<Done>,
    /// Profiles that followed the defaults anew while a prompt was gone:
    /// what they had chosen for it is remembered, so they choose nothing
    /// again before it is back.
    follows_anew: Vec<String>,
    made: i64,
    said: Vec<String>,
}

fn place_of(scope: &Scope) -> &str {
    match scope {
        Scope::Defaults => DEFAULT_PROFILE_ID,
        Scope::Profile { id } => id,
    }
}

fn order_of(s: &AppSettings, scope: &Scope) -> Vec<PromptOrderEntry> {
    let values = profiles::values_of(s, place_of(scope)).unwrap();
    values.post_process_prompt_order
}

impl Two {
    fn new() -> Self {
        Self {
            undoes: stored(),
            never: stored(),
            pending: Vec::new(),
            follows_anew: Vec::new(),
            made: 0,
            said: Vec::new(),
        }
    }

    fn both(&mut self, say: String, change: impl Fn(&mut AppSettings)) {
        self.said.push(say);
        change(&mut self.undoes);
        change(&mut self.never);
    }

    fn any_gone(&self) -> bool {
        let gone = |done: &Done| matches!(done, Done::Deleted(_));
        self.pending.iter().any(gone)
    }

    fn change(&mut self, id: &str) {
        let made = self.made;
        self.said.push(format!("CHANGE {id} to name {made}"));
        let (name, text) = (format!("name {made}"), format!("text {made}"));
        let updated = update(&mut self.undoes, id, &name, &text).unwrap();
        self.pending.push(Done::Updated(updated));
    }

    fn delete(&mut self, id: &str) {
        if self.undoes.post_process_prompts.len() < 2 {
            return;
        }
        let earlier = self.pending.iter().rev().find_map(|done| match done {
            Done::Deleted(deleted) => Some(deleted.before.clone()),
            Done::Updated(_) => None,
        });
        self.said.push(format!("DELETE {id}"));
        let deleted = delete(&mut self.undoes, id, earlier.as_ref()).unwrap();
        self.pending.push(Done::Deleted(deleted));
    }

    /// Takes one back that the window offers: of each prompt the last.
    fn undo(&mut self, numbers: &mut Numbers) {
        let last = |index: &usize| {
            let id = self.pending[*index].id();
            !self.pending[index + 1..].iter().any(|done| done.id() == id)
        };
        let offered: Vec<usize> = (0..self.pending.len()).filter(last).collect();
        let done = self.pending.remove(offered[numbers.below(offered.len())]);
        self.said.push(format!("UNDO of {}", done.id()));
        match done {
            Done::Deleted(deleted) => restore(&mut self.undoes, &deleted),
            Done::Updated(updated) => take_back_update(&mut self.undoes, &updated).unwrap(),
        }
        if !self.any_gone() {
            self.follows_anew.clear();
        }
    }

    fn step(&mut self, numbers: &mut Numbers) {
        let at = ["work", "home"][numbers.below(2)].to_string();
        let scope = match numbers.below(3) {
            0 => Scope::Defaults,
            _ => profile(&at),
        };
        let library = &self.undoes.post_process_prompts;
        let id = library[numbers.below(library.len())].id.clone();
        self.made += 1;
        let made = self.made;
        let may_choose = scope == Scope::Defaults || !self.follows_anew.contains(&at);
        match numbers.below(12) {
            0 => self.both(format!("add {made}"), |s| {
                add(s, &format!("made {made}"), "New.", made).unwrap();
            }),
            1 | 2 if may_choose => self.both(format!("tick {id} in {scope:?}"), |s| {
                let mut next = order_of(s, &scope);
                for entry in next.iter_mut().filter(|entry| entry.id == id) {
                    entry.active = !entry.active;
                }
                choose(s, &scope, &next);
            }),
            // Where a prompt that is gone belongs among moved ones nobody
            // can say; `what_changed_meanwhile_stays` has such a case.
            3 if may_choose && !self.any_gone() => {
                self.both(format!("{id} to the front in {scope:?}"), |s| {
                    let mut next = order_of(s, &scope);
                    next.sort_by_key(|entry| entry.id != id);
                    choose(s, &scope, &next);
                })
            }
            4 => {
                self.both(format!("{at} follows"), |s| {
                    profile_layers::reset_values(s, &at, &[ORDER.to_string()]).unwrap()
                });
                if self.any_gone() {
                    self.follows_anew.push(at);
                }
            }
            5 | 6 => self.both(format!("use {scope:?}"), |s| {
                profiles::switch_to(s, place_of(&scope), false).unwrap();
            }),
            7 | 8 => self.change(&id),
            9 | 10 => self.delete(&id),
            11 if !self.pending.is_empty() => self.undo(numbers),
            _ => {}
        }
    }
}

const RUNS: usize = 300;

#[test]
fn everything_taken_back_is_as_if_it_had_never_been_done() {
    let mut numbers = Numbers(0x0691_2026_1224);
    let (mut wrong, mut undone) = (Vec::new(), 0);
    for run in 0..RUNS {
        let mut two = Two::new();
        for _ in 0..6 + numbers.below(24) {
            two.step(&mut numbers);
        }
        while !two.pending.is_empty() {
            two.undo(&mut numbers);
        }
        undone += two.said.iter().filter(|s| s.starts_with("UNDO")).count();
        if all(&two.undoes) != all(&two.never) {
            wrong.push((run, two));
        }
    }
    assert!(undone > 2 * RUNS, "{undone}");
    wrong.sort_by_key(|(_, two)| two.said.len());
    let state = |s: &AppSettings| {
        let orders = [Scope::Defaults, profile("work"), profile("home")].map(|at| order(s, &at));
        format!("{:?} {orders:?}", library(s))
    };
    let told = wrong.iter().take(3).map(|(run, two)| {
        let (got, want) = (state(&two.undoes), state(&two.never));
        format!(
            "--- {run}: {}\n got {got}\nwant {want}",
            two.said.join("; ")
        )
    });
    let told: Vec<String> = told.collect();
    assert!(
        wrong.is_empty(),
        "{} of {RUNS} differ:\n{}",
        wrong.len(),
        told.join("\n")
    );
}
