//! Values reset and defaults replaced, and all of it taken back among other
//! changes, made at random with a fixed seed: once everything is taken back,
//! the settings are those of a person who made the same other changes and
//! never reset a value nor replaced a default.

use super::*;
use crate::workflow::tests::random_lists::Numbers;

const PLAIN: [&str; 3] = [
    "context_age_limit_minutes",
    "context_max_entries",
    "post_process_mode",
];
const ENTRIES: [(&str, &str); 7] = [
    ("word_lists", "a"),
    ("word_lists", "b"),
    ("word_lists", "x"),
    ("word_lists", "y"),
    ("end_keys", "end_1"),
    ("end_keys", "end_2"),
    ("post_process_models", "openai"),
];

struct Two {
    undoes: MemoryFile,
    never: MemoryFile,
    /// What can still be taken back, in the order it was done.
    pending: Vec<TakenValues>,
    /// For each of them, the workflows of those taken back since.
    owed: Vec<Vec<TakenWorkflow>>,
    made: usize,
    taken: usize,
    said: Vec<String>,
}

type Key = (Scope, String, Option<String>);

fn keys(taken: &TakenValues) -> Vec<Key> {
    let key = |item: &TakenItem| (item.scope.clone(), item.field.clone(), item.entry.clone());
    taken.items.iter().map(key).collect()
}

impl Two {
    fn new() -> Self {
        Self {
            undoes: stored(),
            never: stored(),
            pending: Vec::new(),
            owed: Vec::new(),
            made: 0,
            taken: 0,
            said: Vec::new(),
        }
    }

    /// Values of their own, and by the seed a workflow a person changed in
    /// Work or in the defaults.
    fn begin(&mut self, seed: u64) {
        let end = json!({ "id": "end_1", "name": "", "shortcut": "f6" });
        self.both("own values".into(), &|s| {
            for id in [WORK, HOME] {
                set_value(s, &profile(id), "context_max_entries", json!(3))?;
                set_entry(s, &profile(id), "word_lists", "x", list("x", &[id]))?;
            }
            remove_entry(s, &profile(HOME), "word_lists", "b")?;
            set_entry(s, &work(), "end_keys", "end_1", end.clone())
        });
        for (scope, bit) in [(work(), 1), (Scope::Defaults, 2)] {
            if seed & bit != 0 {
                let edit = json!({ "op": "set_hold_ms", "ms": 400 + bit });
                self.both(format!("hold time in {scope:?}"), &|s| {
                    crate::workflow::page::edit(s, &scope, &edit, system_platform()).map(|_| ())
                });
            }
        }
    }

    /// Makes `change` in both, where both take it.
    fn both(&mut self, say: String, change: Change) {
        let tried = |memory: &MemoryFile| {
            let before = now(memory);
            let mut next = before.clone();
            change(&mut next).is_ok()
                && crate::workflow::stored::refusal(&before, &next, system_platform()).is_none()
        };
        if tried(&self.undoes) && tried(&self.never) {
            self.said.push(say);
            make(&self.undoes, change);
            make(&self.never, change);
        }
    }

    /// Whether something is pending for the value in the defaults: another
    /// one set there since stays, and so do the profiles that follow it.
    fn default_pending(&self, field: &str, entry: Option<&str>) -> bool {
        let entry = entry.map(str::to_string);
        let key = (Scope::Defaults, field.to_string(), entry);
        self.pending.iter().any(|taken| keys(taken).contains(&key))
    }

    /// Whether the change pending for the entry took a workflow too: it isn't
    /// offered any more once the entry is set anew, and the workflow stays
    /// among the states before, where a person who never made it has it still.
    fn workflow_pending(&self, scope: &Scope, field: &str, entry: &str) -> bool {
        let key = (scope.clone(), field.to_string(), Some(entry.to_string()));
        let mut pending = self.pending.iter();
        pending.any(|taken| !taken.workflows.is_empty() && keys(taken).contains(&key))
    }

    fn take(&mut self, say: String, change: Change) {
        let orders = self.pending.iter().flat_map(|taken| taken.orders.clone());
        let orders: Vec<ListOrder> = orders.collect();
        let Ok((before, after)) = settings::update(&self.undoes, change) else {
            return;
        };
        let taken = TakenValues::between(&before, &after, &orders, system_platform());
        if !taken.is_empty() {
            self.said.push(say);
            self.taken += 1;
            let sent = through_the_window(serde_json::to_value(&taken).unwrap());
            self.pending.push(serde_json::from_value(sent).unwrap());
            self.owed.push(Vec::new());
        }
    }

    /// Takes one back that the window offers: of each value the last.
    fn undo(&mut self, numbers: &mut Numbers) {
        let waits = |index: &usize| {
            let mine = keys(&self.pending[*index]);
            let mut later = self.pending[index + 1..].iter().flat_map(keys);
            later.any(|key| mine.contains(&key))
        };
        let offered: Vec<usize> = (0..self.pending.len()).filter(|i| !waits(i)).collect();
        let index = offered[numbers.below(offered.len())];
        let (taken, owed) = (self.pending.remove(index), self.owed.remove(index));
        self.said.push(format!("UNDO of {:?}", keys(&taken)));
        make(&self.undoes, |s| {
            take_back(s, &taken, &owed, system_platform())
        });
        for others in &mut self.owed {
            others.extend(owed.iter().chain(&taken.workflows).cloned());
        }
    }

    fn step(&mut self, numbers: &mut Numbers) {
        self.made += 1;
        let made = self.made;
        let id = [WORK, HOME][numbers.below(2)];
        let in_defaults = numbers.below(3) == 0;
        let scope = if in_defaults {
            Scope::Defaults
        } else {
            profile(id)
        };
        let field = PLAIN[numbers.below(PLAIN.len())];
        let (list_field, entry) = ENTRIES[numbers.below(ENTRIES.len())];
        let plain = match field {
            "post_process_mode" => json!(["always", "never", "with_instruction_key"][made % 3]),
            _ => json!(made),
        };
        let whole = match list_field {
            "word_lists" => list(entry, &[&format!("word {made}")]),
            "end_keys" => {
                let key = ["f6", "f7", "f8", "f9"][made % 4];
                json!({ "id": entry, "name": format!("name {made}"), "shortcut": key })
            }
            _ => json!(format!("model-{made}")),
        };
        match numbers.below(19) {
            0 | 1 if !(in_defaults && self.default_pending(field, None)) => self
                .both(format!("{field} = {plain} in {scope:?}"), &|s| {
                    set_value(s, &scope, field, plain.clone())
                }),
            2..=4
                if !(in_defaults && self.default_pending(list_field, Some(entry)))
                    && !self.workflow_pending(&scope, list_field, entry) =>
            {
                self.both(
                    format!("{list_field}/{entry} = {whole} in {scope:?}"),
                    &|s| set_entry(s, &scope, list_field, entry, whole.clone()),
                )
            }
            5 if !in_defaults => self
                .both(format!("without {list_field}/{entry} in {scope:?}"), &|s| {
                    remove_entry(s, &scope, list_field, entry)
                }),
            6 => self.both(format!("use {id}"), &|s| {
                s.active_profile_id = id.to_string();
                let _ = propagate(s);
                Ok(())
            }),
            7 | 12 => self.take(format!("RESET {field} in {id}"), &|s| {
                reset_values(s, id, &[field.to_string()])
            }),
            8 | 9 | 13 => self.take(format!("RESET {list_field}/{entry} in {id}"), &|s| {
                reset_entry(s, id, list_field, entry)
            }),
            10 | 14 => self.take(format!("ADOPT {field} of {id}"), &|s| {
                adopt_as_default(s, id, field)
            }),
            11 | 15 => self.take(format!("ADOPT {list_field}/{entry} of {id}"), &|s| {
                adopt_entry_as_default(s, id, list_field, entry)
            }),
            // A page's or the whole profile's, which the window shows as one.
            16 => self.take(format!("RESET some in {id}"), &|s| {
                reset_values(s, id, &[field.to_string(), list_field.to_string()])
            }),
            17 => self.take(format!("RESET all in {id}"), &|s| reset_profile(s, id)),
            _ => {}
        }
    }
}

/// What the layers hold otherwise in `a` than in `b`; of two workflows what
/// they do.
fn difference(a: &AppSettings, b: &AppSettings) -> Option<String> {
    for (a, b) in layers(a).iter().zip(&layers(b)) {
        for field in field_names() {
            let same = match (a.workflow(), b.workflow()) {
                (Some(a), Some(b)) if field == WORKFLOW_FIELD => same_workflow(a, b),
                _ => a.fields[&field] == b.fields[&field],
            };
            if !same {
                let (has, not) = (&a.fields[&field], &b.fields[&field]);
                return Some(format!("{:?} {field}: {has} not {not}", a.scope));
            }
        }
        let own = |layer: &Layer| {
            layer
                .profile
                .map(|p| (p.own.clone(), p.own_entries.clone()))
        };
        if own(a) != own(b) {
            return Some(format!("{:?}: {:?} not {:?}", a.scope, own(a), own(b)));
        }
    }
    (a.active_profile_id != b.active_profile_id).then(|| "in use".to_string())
}

#[test]
fn once_everything_is_taken_back_nothing_was_ever_taken() {
    let mut taken = 0;
    for seed in 1..=12u64 {
        let mut numbers = Numbers(seed * 7919);
        let mut two = Two::new();
        two.begin(seed);
        for _ in 0..24 {
            two.step(&mut numbers);
            if !two.pending.is_empty() && numbers.below(4) == 0 {
                two.undo(&mut numbers);
            }
        }
        while !two.pending.is_empty() {
            two.undo(&mut numbers);
        }
        taken += two.taken;
        if let Some(other) = difference(&now(&two.undoes), &now(&two.never)) {
            panic!("seed {seed}: {other}\n{}", two.said.join("\n"));
        }
    }
    assert!(taken > 40, "only {taken}");
}
