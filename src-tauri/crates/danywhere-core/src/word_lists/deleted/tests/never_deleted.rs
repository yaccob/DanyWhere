//! Lists deleted and taken back among other changes, made at random with a
//! fixed seed: once every deleted list is back, the settings are those of a
//! person who made the same changes and never deleted one.

use super::*;
use crate::workflow::tests::random_lists::Numbers;

/// The two persons: one deletes and undoes, the other never did.
struct Two {
    deletes: AppSettings,
    never: AppSettings,
    /// What can still be taken back, in the order it was deleted.
    pending: Vec<DeletedWordList>,
    made: usize,
    said: Vec<String>,
}

impl Two {
    fn new() -> Self {
        let settings = stored();
        Self {
            deletes: settings.clone(),
            never: settings,
            pending: Vec::new(),
            made: 0,
            said: Vec::new(),
        }
    }

    fn both(&mut self, say: String, change: impl Fn(&mut AppSettings)) {
        self.said.push(say);
        change(&mut self.deletes);
        change(&mut self.never);
    }

    fn scopes(&self) -> Vec<Scope> {
        let profiles = self.deletes.profiles.iter().map(|p| profile(&p.id));
        [Scope::Defaults].into_iter().chain(profiles).collect()
    }

    fn fresh(&mut self, what: &str) -> String {
        self.made += 1;
        format!("{what}_{}", self.made)
    }

    fn lists_somewhere(&self) -> Vec<(Scope, String)> {
        let of = |scope: Scope| {
            let held = ids(&self.deletes, &scope);
            held.into_iter().map(move |id| (scope.clone(), id))
        };
        self.scopes().into_iter().flat_map(of).collect()
    }

    fn pending_in(&self, scope: &Scope) -> impl Iterator<Item = &DeletedWordList> {
        let scope = scope.clone();
        self.pending.iter().filter(move |d| d.scope == scope)
    }

    fn make(&mut self) {
        let scope = Scope::Defaults;
        self.make_in(scope);
    }

    fn make_in(&mut self, scope: Scope) {
        let id = self.fresh("word_list");
        self.both(format!("make {id} in {scope:?}"), |s| {
            set_list(s, &scope, list(&id, &id, &[]))
        });
    }

    fn rewrite(&mut self, scope: Scope, id: String) {
        // Changed in the defaults while a profile that followed it there can
        // take its own deleting back: the profile would get the older words
        // if the defaults lost the list too and gave it back last.
        let followed = |d: &DeletedWordList| d.followed && d.list.id == id;
        if scope == Scope::Defaults && self.pending.iter().any(followed) {
            return;
        }
        let name = self.fresh("name");
        self.both(format!("rewrite {id} as {name} in {scope:?}"), |s| {
            set_list(s, &scope, list(&id, &name, &[&name, "word"]))
        });
    }

    fn switch_on(&mut self, scope: Scope, id: String) {
        if active(&self.deletes, &scope).as_ref() != Some(&id) {
            self.both(format!("switch on {id} in {scope:?}"), |s| {
                choose(s, &scope, Some(&id))
            });
        }
    }

    fn drop_profile(&mut self, scope: Scope) {
        let Scope::Profile { id } = &scope else {
            return;
        };
        if self.deletes.profiles.len() < 2 {
            return;
        }
        self.pending.retain(|d| d.scope != scope);
        self.both(format!("delete profile {id}"), |s| {
            profiles::delete(s, id, false).unwrap();
        });
    }

    fn copy_profile(&mut self, scope: Scope) {
        let source = match &scope {
            Scope::Defaults => DEFAULT_PROFILE_ID,
            // One that switched a list off has nothing that says so while
            // the list is gone, and its copy neither.
            Scope::Profile { id } => {
                let off = |d: &DeletedWordList| d.off_in.contains(id);
                if self.pending.iter().any(off) || self.pending_in(&scope).next().is_some() {
                    return;
                }
                id
            }
        };
        self.made += 1;
        let at = 1_795_400_000_000 + self.made as i64;
        self.both(format!("copy {source}"), |s| {
            profiles::duplicate(s, source, "Copy", at).unwrap();
        });
    }

    fn use_profile(&mut self, scope: Scope) {
        let id = match &scope {
            Scope::Defaults => DEFAULT_PROFILE_ID,
            Scope::Profile { id } => id,
        };
        self.both(format!("use {id}"), |s| {
            s.active_profile_id = id.to_string();
            profile_layers::propagate(s);
        });
    }

    fn delete(&mut self, scope: Scope, id: String) {
        let is_active = active(&self.deletes, &scope).as_ref() == Some(&id);
        // Two that were active one after the other: whichever is undone
        // first is switched on.
        let after_another = is_active && self.pending_in(&scope).any(|d| d.active);
        // A profile that had the list switched off, and made it its own
        // before the defaults have it back.
        let off_there = |d: &DeletedWordList| match &scope {
            Scope::Profile { id: at } => d.list.id == id && d.off_in.contains(at),
            Scope::Defaults => false,
        };
        if after_another || self.pending.iter().any(off_there) {
            return;
        }
        let earlier = self.pending_in(&scope).last();
        let earlier = earlier.map(|d| d.order.clone()).unwrap_or_default();
        self.said.push(format!("DELETE {id} in {scope:?}"));
        let deleted = delete_list(&mut self.deletes, &scope, &id, &earlier).unwrap();
        self.pending.push(deleted);
    }

    fn undo(&mut self, index: usize) {
        let deleted = self.pending.remove(index);
        let said = format!("UNDO {} in {:?}", deleted.list.id, deleted.scope);
        self.said.push(said);
        restore_list(&mut self.deletes, &deleted).unwrap();
    }

    fn step(&mut self, numbers: &mut Numbers) {
        let scopes = self.scopes();
        let scope = scopes[numbers.below(scopes.len())].clone();
        let lists = self.lists_somewhere();
        let some = (!lists.is_empty()).then(|| lists[numbers.below(lists.len())].clone());
        match (numbers.below(12), some) {
            (0, _) => self.make(),
            (1, _) => self.make_in(scope),
            (2, Some((at, id))) => self.rewrite(at, id),
            (3 | 4, Some((at, id))) => self.switch_on(at, id),
            (5, _) => self.drop_profile(scope),
            (6, _) => self.copy_profile(scope),
            (7, _) => self.use_profile(scope),
            (8..=10, Some((at, id))) if self.pending.len() < 4 => self.delete(at, id),
            (11, _) if !self.pending.is_empty() => self.undo(numbers.below(self.pending.len())),
            _ => {}
        }
    }
}

const RUNS: usize = 200;

#[test]
fn every_list_taken_back_is_as_if_it_had_never_been_deleted() {
    let mut numbers = Numbers(0x5eed_2026_1224);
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
        let (got, want) = (layers(&two.deletes), layers(&two.never));
        let flat = |s: &AppSettings| (s.word_lists.clone(), s.active_word_list_id.clone());
        if got != want || flat(&two.deletes) != flat(&two.never) {
            wrong.push((run, two));
        }
    }
    assert!(undone > RUNS, "{undone}");
    wrong.sort_by_key(|(_, two)| two.said.len());
    let shortest: Vec<String> = wrong
        .iter()
        .take(4)
        .map(|(run, two)| told(*run, two))
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {RUNS} differ:\n{}",
        wrong.len(),
        shortest.join("\n")
    );
}

/// A run that ended differently: its steps, and each layer that differs.
fn told(run: usize, two: &Two) -> String {
    let mut lines = vec![format!("--- {run}: {}", two.said.join("; "))];
    for scope in two.scopes() {
        let [got, want] = [&two.deletes, &two.never].map(|s| {
            let own = match &scope {
                Scope::Profile { id } => {
                    let at = profile_of(s, id).unwrap();
                    format!("{:?} {:?}", at.own, at.own_entries)
                }
                Scope::Defaults => String::new(),
            };
            let names = values_of(s, &scope).unwrap().word_lists;
            let names: Vec<_> = names
                .into_iter()
                .map(|l| format!("{}={}", l.id, l.name))
                .collect();
            format!("{names:?} active {:?} {own}", active(s, &scope))
        });
        if got != want {
            lines.push(format!("{scope:?}\n  got  {got}\n  want {want}"));
        }
    }
    lines.join("\n")
}
