//! Profiles deleted and taken back among other changes, made at random with
//! a fixed seed: once every deleted profile is back, the settings are those
//! of a person who made the same changes and never deleted one.

use super::*;
use crate::workflow::tests::random_lists::Numbers;

/// The two persons: one deletes and undoes, the other never did.
struct Two {
    deletes: AppSettings,
    never: AppSettings,
    /// What can still be taken back, in the order it was deleted.
    pending: Vec<DeletedProfile>,
    made: usize,
    said: Vec<String>,
}

impl Two {
    fn new() -> Self {
        // Without the file, whose every write works all the workflows out.
        let settings = app().settings();
        Self {
            deletes: settings.clone(),
            never: settings,
            pending: Vec::new(),
            made: 0,
            said: Vec::new(),
        }
    }

    fn both(&mut self, say: String, make: impl Fn(&mut AppSettings)) {
        self.said.push(say);
        make(&mut self.deletes);
        make(&mut self.never);
    }

    fn there(&self) -> Vec<String> {
        ids(&self.deletes)
    }

    fn fresh(&mut self) -> usize {
        self.made += 1;
        self.made
    }

    fn step(&mut self, numbers: &mut Numbers) {
        let mut layers = self.there();
        layers.push(DEFAULT_PROFILE_ID.to_string());
        let at = layers[numbers.below(layers.len())].clone();
        let is_profile = at != DEFAULT_PROFILE_ID;
        let n = self.fresh();
        match numbers.below(14) {
            0 => {
                let field = ["selected_language", "selected_model"][numbers.below(2)];
                self.both(format!("{field} {n} in {at}"), |s| {
                    set(s, &at, field, json!(format!("v{n}")))
                });
            }
            1 => self.both(format!("mode in {at}"), |s| {
                let mode = ["always", "never", "with_instruction_key"][n % 3];
                set(s, &at, "post_process_mode", json!(mode))
            }),
            2 => {
                let id = ["names", "code", "work", "more"][numbers.below(4)];
                self.both(format!("list {id} {n} in {at}"), |s| {
                    set_entry(s, &at, "word_lists", id, list(id, &[&format!("w{n}")]))
                });
            }
            3 => {
                let name = format!("n{n}");
                self.both(format!("new {name}"), |s| {
                    crate::profiles::duplicate(s, &at, &name, 1_795_400_000_000 + n as i64)
                        .unwrap();
                });
            }
            4 if is_profile => self.both(format!("rename {at}"), |s| {
                crate::profiles::rename(s, &at, &format!("n{n}")).unwrap()
            }),
            5 if is_profile => self.both(format!("app{n} for {at}"), |s| {
                crate::app_profiles::set_apps(s, &at, vec![format!("app{n}")]).unwrap()
            }),
            // The defaults chosen while the one in use is gone can't be told
            // from the defaults its deleting put in use.
            6 | 7 if is_profile || !self.pending.iter().any(|gone| gone.in_use) => {
                self.both(format!("use {at}"), |s| {
                    switch_to(s, &at, false).unwrap();
                });
            }
            8 if is_profile => self.both(format!("reset {at}"), |s| {
                profile_layers::reset_profile(s, &at).unwrap()
            }),
            9..=11 if is_profile && self.pending.len() < 3 => {
                // Only the first of two in use is known to have been it.
                let in_use = self.deletes.active_profile_id == at;
                if in_use && self.pending.iter().any(|gone| gone.in_use) {
                    return;
                }
                let earlier = self.pending.last().map(|gone| gone.order.clone());
                self.said.push(format!("DELETE {at}"));
                let earlier = earlier.unwrap_or_default();
                let gone = delete_to_undo(&mut self.deletes, &at, false, &earlier);
                self.pending.push(gone.unwrap());
            }
            12 | 13 if !self.pending.is_empty() => self.undo(numbers.below(self.pending.len())),
            _ => {}
        }
    }

    fn undo(&mut self, index: usize) {
        let gone = self.pending.remove(index);
        self.said.push(format!("UNDO {}", gone.profile.id));
        restore(&mut self.deletes, &gone, false);
    }
}

const RUNS: usize = 40;

#[test]
fn every_profile_taken_back_is_as_if_it_had_never_been_deleted() {
    let mut numbers = Numbers(0x5eed_2026_1225);
    let (mut wrong, mut undone) = (Vec::new(), 0);
    for run in 0..RUNS {
        let mut two = Two::new();
        for _ in 0..4 + numbers.below(12) {
            two.step(&mut numbers);
        }
        while !two.pending.is_empty() {
            two.undo(numbers.below(two.pending.len()));
        }
        undone += two.said.iter().filter(|s| s.starts_with("UNDO")).count();
        let [got, want] = [&two.deletes, &two.never].map(|s| serde_json::to_value(s).unwrap());
        if got != want {
            wrong.push((run, two.said.clone(), differing("", &got, &want)));
        }
    }
    assert!(undone > RUNS, "{undone}");
    wrong.sort_by_key(|(_, said, _)| said.len());
    let shortest: Vec<String> = wrong
        .iter()
        .take(4)
        .map(|(run, said, at)| format!("--- {run}: {}\n{}", said.join("; "), at.join("\n")))
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {RUNS} differ:\n{}",
        wrong.len(),
        shortest.join("\n")
    );
}

/// Where `got` isn't `want`, a line each.
pub(super) fn differing(at: &str, got: &Value, want: &Value) -> Vec<String> {
    match (got, want) {
        (Value::Object(a), Value::Object(b)) if a.keys().eq(b.keys()) => a
            .iter()
            .flat_map(|(key, value)| differing(&format!("{at}/{key}"), value, &b[key]))
            .collect(),
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => (0..a.len())
            .flat_map(|i| differing(&format!("{at}/{i}"), &a[i], &b[i]))
            .collect(),
        _ if got == want => Vec::new(),
        _ => vec![format!("{at}\n  got  {got}\n  want {want}")],
    }
}
