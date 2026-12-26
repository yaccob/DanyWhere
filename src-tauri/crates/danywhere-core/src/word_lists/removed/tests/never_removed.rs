//! Words removed and taken back among other changes, made at random with a
//! fixed seed: once every removed word is back, the settings are those of a
//! person who made the same changes and never removed one.

use super::*;
use crate::workflow::tests::random_lists::Numbers;

struct Two {
    removes: AppSettings,
    never: AppSettings,
    /// What can still be taken back: per list one, as the window holds it.
    pending: Vec<RemovedWords>,
    /// Profiles' lists that were their own only for a word that could still
    /// come back when the defaults lost one: nobody notes that they will
    /// have followed them there (`RemovedWord::followers`).
    unnoted: Vec<(Scope, WordsOf)>,
    /// The words that came back once.
    back: Vec<(WordsOf, String)>,
    made: usize,
    said: Vec<String>,
}

impl Two {
    fn new() -> Self {
        Self {
            removes: stored(),
            never: stored(),
            pending: Vec::new(),
            unnoted: Vec::new(),
            back: Vec::new(),
            made: 0,
            said: Vec::new(),
        }
    }

    fn fresh(&mut self) -> String {
        self.made += 1;
        format!("New{}", self.made)
    }

    fn pending_at(&self, scope: &Scope, of: &WordsOf) -> Option<usize> {
        let same = |one: &RemovedWords| &one.scope == scope && &one.of == of;
        self.pending.iter().position(same)
    }

    fn both(&mut self, say: String, change: impl Fn(&mut AppSettings)) {
        self.said.push(say);
        change(&mut self.removes);
        change(&mut self.never);
    }

    /// Whether the profile followed defaults that changed since it removed a
    /// word: it holds the list by itself meanwhile, so what it changes there
    /// next is made to the list without what came to the defaults.
    fn behind(&self, scope: &Scope, of: &WordsOf) -> bool {
        if self
            .unnoted
            .iter()
            .any(|(at, list)| at == scope && list == of)
        {
            return true;
        }
        let before = self
            .pending_at(scope, of)
            .and_then(|at| self.pending[at].followed.as_ref());
        before.is_some_and(|before| {
            let now = list_of(&self.removes, &Scope::Defaults, of).unwrap();
            now.words != before.words || now.name != before.name
        })
    }

    fn add(&mut self, scope: &Scope, of: &WordsOf) {
        if self.behind(scope, of) {
            return;
        }
        let word = self.fresh();
        self.both(format!("add {word} to {of:?} in {scope:?}"), |s| {
            add(s, scope, of, &word)
        });
    }

    fn rename(&mut self, scope: &Scope) {
        if self.behind(scope, &names()) {
            return;
        }
        let name = self.fresh();
        self.both(format!("rename to {name} in {scope:?}"), |s| {
            let mut list = list_of(s, scope, &names()).unwrap();
            list.name = name.clone();
            store(s, scope, &names(), &list).unwrap();
        });
    }

    fn use_profile(&mut self, scope: &Scope) {
        let id = match scope {
            Scope::Defaults => DEFAULT_PROFILE_ID,
            Scope::Profile { id } => id,
        };
        self.both(format!("use {id}"), |s| {
            s.active_profile_id = id.to_string();
            profile_layers::propagate(s);
        });
    }

    fn remove(&mut self, scope: &Scope, of: &WordsOf, index: usize) {
        let there = words(&self.removes, scope, of);
        if there.is_empty() {
            return;
        }
        let word = &there[index % there.len()];
        // The same word removed in a profile and in the defaults: the first
        // of the two "Undo"s has to bring it back where it was pressed, so
        // the profile can't just follow the defaults again.
        let elsewhere = |one: &RemovedWords| {
            &one.of == of && &one.scope != scope && one.words.iter().any(|w| &w.word == word)
        };
        if self.pending.iter().any(elsewhere) {
            return;
        }
        if scope == &Scope::Defaults {
            let own_for_now = |one: &&RemovedWords| &one.of == of && one.followed.is_some();
            let own_for_now = self.pending.iter().filter(own_for_now);
            let own_for_now = own_for_now.map(|one| (one.scope.clone(), of.clone()));
            let own_for_now: Vec<_> = own_for_now.collect();
            // Such a list may have got the word from the defaults when it
            // came back, and would hold it alone once they lose it again.
            let again = self.back.iter().any(|(at, one)| at == of && one == word);
            if again && !own_for_now.is_empty() {
                return;
            }
            self.unnoted.extend(own_for_now);
        }
        let at = self.pending_at(scope, of);
        let earlier = at.map(|at| self.pending.remove(at));
        self.said
            .push(format!("REMOVE {word} from {of:?} in {scope:?}"));
        let removed = remove_word(&mut self.removes, scope, of, word, earlier).unwrap();
        self.pending.push(removed);
    }

    fn undo(&mut self, index: usize) {
        let removed = self.pending.remove(index);
        self.said
            .push(format!("UNDO {:?} in {:?}", removed.of, removed.scope));
        restore_words(&mut self.removes, &removed).unwrap();
        let words = removed.words.into_iter();
        let words = words.map(|one| (removed.of.clone(), one.word));
        self.back.extend(words);
    }

    fn step(&mut self, numbers: &mut Numbers) {
        let scopes = [Scope::Defaults, profile(WORK), profile(HOME)];
        let scope = &scopes[numbers.below(3)];
        let of = &every_list()[numbers.below(3)];
        match numbers.below(9) {
            0 | 1 => self.add(scope, of),
            2 => self.rename(scope),
            3 => self.use_profile(scope),
            4..=7 => self.remove(scope, of, numbers.below(20)),
            _ if !self.pending.is_empty() => self.undo(numbers.below(self.pending.len())),
            _ => {}
        }
    }
}

const RUNS: usize = 200;

#[test]
fn every_word_taken_back_is_as_if_it_had_never_been_removed() {
    let mut numbers = Numbers(0x5eed_2026_1225);
    let (mut wrong, mut undone) = (Vec::new(), 0);
    for run in 0..RUNS {
        let mut two = Two::new();
        for _ in 0..4 + numbers.below(14) {
            two.step(&mut numbers);
        }
        while !two.pending.is_empty() {
            two.undo(numbers.below(two.pending.len()));
        }
        undone += two.said.iter().filter(|s| s.starts_with("UNDO")).count();
        if layers(&two.removes) != layers(&two.never)
            || merged_vocabulary(&two.removes) != merged_vocabulary(&two.never)
        {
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

/// A run that ended differently: its steps, and each list that differs.
fn told(run: usize, two: &Two) -> String {
    let mut lines = vec![format!("--- {run}: {}", two.said.join("; "))];
    for scope in [Scope::Defaults, profile(WORK), profile(HOME)] {
        for of in every_list() {
            let [got, want] = [&two.removes, &two.never].map(|s| {
                let own = match &scope {
                    Scope::Profile { id } => !follows(profile_of(s, id).unwrap(), &of),
                    Scope::Defaults => false,
                };
                format!("{:?} own {own}", list_of(s, &scope, &of).unwrap())
            });
            if got != want {
                lines.push(format!("{scope:?} {of:?}\n  got  {got}\n  want {want}"));
            }
        }
    }
    lines.join("\n")
}
