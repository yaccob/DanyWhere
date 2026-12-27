//! Words removed among other changes, made at random with a fixed seed, of
//! which only some are taken back; the others' time runs out. The lists hold
//! then what they hold for a person who made the same changes and only the
//! removals that weren't taken back.

use super::*;
use crate::workflow::tests::random_lists::Numbers;

#[derive(Clone, Debug)]
enum Step {
    Remove(Scope, String),
    Add(Scope, String),
    /// "Change the Default Instead", offered right after a change that made
    /// the list the profile's own.
    Adopt(String),
}

fn own(settings: &AppSettings, scope: &Scope, of: &WordsOf) -> bool {
    match scope {
        Scope::Defaults => false,
        Scope::Profile { id } => !follows(profile_of(settings, id).unwrap(), of),
    }
}

fn adopt(settings: &mut AppSettings, id: &str, of: &WordsOf) {
    if !own(settings, &profile(id), of) {
        return;
    }
    let list = list_of(settings, &profile(id), of).unwrap();
    store(settings, &Scope::Defaults, of, &list).unwrap();
    match of {
        WordsOf::List { id: list } => profile_layers::reset_entry(settings, id, LISTS, list),
        WordsOf::CustomWords => profile_layers::reset_values(settings, id, &[CUSTOM.to_string()]),
        WordsOf::ProfileWords => profile_layers::reset_values(settings, id, &[PROFILE.to_string()]),
    }
    .unwrap();
}

/// The removals of one notice, with the numbers of their steps.
type Notice = (RemovedWords, Vec<usize>);

struct Window {
    settings: AppSettings,
    of: WordsOf,
    notices: Vec<Notice>,
}

impl Window {
    fn without(&self, word: &str) -> Vec<String> {
        let profiles = self.settings.profiles.iter();
        let lacking = profiles.filter(|one| {
            let there = words(&self.settings, &profile(&one.id), &self.of);
            follows(one, &self.of) && !there.iter().any(|w| w == word)
        });
        lacking.map(|one| one.id.clone()).collect()
    }

    /// What the window notes once it reads the settings (`allThere` and
    /// `noted` in `src/components/settings/wordRemoval.ts`).
    fn note(&mut self) {
        let mut notices = std::mem::take(&mut self.notices);
        notices.retain(|(removed, _)| {
            let there = words(&self.settings, &removed.scope, &self.of);
            !removed.words.iter().all(|one| there.contains(&one.word))
        });
        for (removed, _) in &mut notices {
            let adopted = match &removed.scope {
                Scope::Defaults => false,
                Scope::Profile { id } => {
                    let mut lost = removed.words.iter().map(|one| self.without(&one.word));
                    if removed.followed.is_none() || !lost.any(|lost| lost.contains(id)) {
                        continue;
                    }
                    true
                }
            };
            for one in &mut removed.words {
                let now = self.without(&one.word);
                if adopted {
                    one.followers = now;
                } else {
                    let new = now.into_iter().filter(|id| !one.followers.contains(id));
                    let new: Vec<String> = new.collect();
                    one.followers.extend(new);
                }
            }
            if adopted {
                removed.scope = Scope::Defaults;
                removed.followed = None;
            }
        }
        self.notices = notices;
    }

    fn undo(&mut self, removed: &RemovedWords) {
        restore_words(&mut self.settings, removed).unwrap();
        self.note();
    }

    /// Whether the profile followed defaults that changed since it removed a
    /// word: what it adds then goes to the list without that change.
    fn behind(&self, scope: &Scope, steps: &[Step]) -> bool {
        let of = |(removed, _): &&Notice| &removed.scope == scope && removed.followed.is_some();
        let Some((_, of_steps)) = self.notices.iter().find(of) else {
            return false;
        };
        steps[of_steps[0]..].iter().any(|step| match step {
            Step::Remove(at, _) | Step::Add(at, _) => at == &Scope::Defaults,
            Step::Adopt(_) => true,
        })
    }
}

fn run(numbers: &mut Numbers) -> Result<usize, String> {
    let of = every_list()[numbers.below(3)].clone();
    let mut window = Window {
        settings: stored(),
        of: of.clone(),
        notices: Vec::new(),
    };
    let mut steps: Vec<Step> = Vec::new();
    let mut undone: Vec<usize> = Vec::new();
    let mut offered: Option<String> = None;
    for number in 0..4 + numbers.below(6) {
        let scope = [Scope::Defaults, profile(WORK), profile(HOME)][numbers.below(3)].clone();
        let adoptable = offered.take();
        let was_own = own(&window.settings, &scope, &of);
        match numbers.below(8) {
            0 | 1 if !window.behind(&scope, &steps) => {
                let word = format!("New{number}");
                add(&mut window.settings, &scope, &of, &word);
                steps.push(Step::Add(scope.clone(), word));
            }
            2 | 3 if adoptable.is_some() => {
                let id = adoptable.unwrap();
                adopt(&mut window.settings, &id, &of);
                steps.push(Step::Adopt(id));
            }
            4 if !window.notices.is_empty() => {
                let index = numbers.below(window.notices.len());
                let (removed, of_steps) = window.notices.remove(index);
                if numbers.below(3) > 0 {
                    window.undo(&removed);
                    undone.extend(of_steps);
                }
            }
            _ => {
                let there = words(&window.settings, &scope, &of);
                // The same word removed in two places comes back where "Undo"
                // is pressed, which no person without a removal has.
                let elsewhere = |word: &String| {
                    let mut removed = steps.iter();
                    removed.any(|step| matches!(step, Step::Remove(_, one) if one == word))
                };
                let left: Vec<&String> = there.iter().filter(|word| !elsewhere(word)).collect();
                if left.is_empty() {
                    continue;
                }
                let word = left[numbers.below(left.len())].clone();
                let at = window.notices.iter().position(|(r, _)| r.scope == scope);
                let (earlier, mut of_steps) = match at.map(|at| window.notices.remove(at)) {
                    Some((earlier, of_steps)) => (Some(earlier), of_steps),
                    None => (None, Vec::new()),
                };
                let settings = &mut window.settings;
                let removed = remove_word(settings, &scope, &of, &word, earlier).unwrap();
                of_steps.push(steps.len());
                steps.push(Step::Remove(scope.clone(), word));
                window.notices.push((removed, of_steps));
            }
        }
        if let Scope::Profile { id } = &scope {
            if !was_own && own(&window.settings, &scope, &of) {
                offered = Some(id.clone());
            }
        }
        window.note();
    }
    while let Some((removed, of_steps)) = window.notices.pop() {
        if numbers.below(3) > 0 {
            window.undo(&removed);
            undone.extend(of_steps);
        }
    }

    let mut want = stored();
    for (number, step) in steps.iter().enumerate() {
        match step {
            Step::Remove(..) if undone.contains(&number) => {}
            Step::Remove(scope, word) => {
                // Gone already where the defaults took the list over.
                let _ = remove_word(&mut want, scope, &of, word, None);
            }
            Step::Add(scope, word) => add(&mut want, scope, &of, word),
            Step::Adopt(id) => adopt(&mut want, id, &of),
        }
    }
    for scope in [Scope::Defaults, profile(WORK), profile(HOME)] {
        let [got, want] = [&window.settings, &want].map(|settings| {
            let mut words = words(settings, &scope, &of);
            words.sort();
            (words, own(settings, &scope, &of))
        });
        if got != want {
            return Err(format!(
                "{of:?} {scope:?}: {got:?}, not {want:?}\n  {steps:?}\n  taken back: {undone:?}"
            ));
        }
    }
    Ok(undone.len())
}

const RUNS: usize = 100;

#[test]
fn only_what_was_not_taken_back_stays_removed() {
    let mut numbers = Numbers(0x5eed_2026_1226);
    let runs: Vec<_> = (0..RUNS).map(|_| run(&mut numbers)).collect();
    let undone: usize = runs.iter().flatten().sum();
    assert!(undone > RUNS / 2, "{undone}");
    let mut wrong: Vec<String> = runs.into_iter().filter_map(Result::err).collect();
    wrong.sort_by_key(String::len);
    let shortest = wrong.iter().take(4).cloned().collect::<Vec<_>>().join("\n");
    assert!(wrong.is_empty(), "{} of {RUNS}:\n{shortest}", wrong.len());
}
