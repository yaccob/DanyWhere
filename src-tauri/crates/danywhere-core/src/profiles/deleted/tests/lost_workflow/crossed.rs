//! Every two changes that touch what a workflow is made from, or delete a
//! profile, taken back in the order they were made ("crossed") and the last
//! first; and three of them at random.

use super::*;

#[derive(Debug, Clone, Copy)]
enum Change {
    /// "Change the Default Instead" for a value or an entry of a list.
    Adopt(&'static str, &'static str, Option<&'static str>),
    Reset(&'static str, &'static str, Option<&'static str>),
    ResetAll(&'static str),
    Delete(&'static str),
}

const VALUES: [(&str, Option<&str>); 5] = [
    ("start_keys", Some("own_2")),
    ("end_keys", Some("end_of_2")),
    ("hold_keys", Some("own_1")),
    ("post_process_mode", None),
    ("word_list_llm_check", None),
];

fn changes() -> Vec<Change> {
    let mut all = Vec::new();
    for id in [PLAY, HOME] {
        for (field, entry) in VALUES {
            all.extend([
                Change::Adopt(id, field, entry),
                Change::Reset(id, field, entry),
            ]);
        }
    }
    all.push(Change::Adopt(WORK, "hold_keys", Some("mine")));
    all.push(Change::Reset(WORK, "hold_keys", Some("mine")));
    all.extend(PROFILES.map(Change::ResetAll));
    all.extend(PROFILES.map(Change::Delete));
    all
}

/// Every profile with a workflow a person changed; Play with values of its
/// own, and with `copy` Home with the same, as a copy of a profile has them.
fn start(copy: bool, through_the_file: bool) -> Window {
    let key = |id: &str, shortcut: &str| json!({ "id": id, "name": "", "shortcut": shortcut });
    let mut window = Window::new(through_the_file);
    let set_up = |s: &mut AppSettings| {
        for id in [PLAY, HOME].into_iter().take(1 + usize::from(copy)) {
            set_entry(s, id, "end_keys", "end_of_2", key("end_of_2", "f10"));
            set_entry(s, id, "start_keys", "own_2", key("own_2", "f10"));
            set_entry(s, id, "hold_keys", "own_1", key("own_1", "f7"));
            set(s, id, "post_process_mode", json!("always"));
            set(s, id, "word_list_llm_check", json!(false));
        }
        Ok(())
    };
    window.store(set_up).unwrap();
    for (id, ms) in [(WORK, 450), (HOME, 470), (PLAY, 490)] {
        let edit = json!({ "op": "set_hold_ms", "ms": ms });
        let change = |s: &mut AppSettings| {
            crate::workflow::page::edit(s, &scope(id), &edit, system_platform()).map(|_| ())
        };
        window.store(change).unwrap();
    }
    window.watch();
    window
}

impl Window {
    /// The number of its notice; `None` where it takes nothing.
    fn make(&mut self, change: Change) -> Option<usize> {
        let made = self.made;
        let say = format!("{change:?}");
        match change {
            Change::Adopt(id, field, Some(entry)) => {
                self.take(say, |s| adopt_entry_as_default(s, id, field, entry))
            }
            Change::Adopt(id, field, None) => self.take(say, |s| adopt_as_default(s, id, field)),
            Change::Reset(id, field, Some(entry)) => {
                self.take(say, |s| reset_entry(s, id, field, entry))
            }
            Change::Reset(id, field, None) => {
                self.take(say, |s| reset_values(s, id, &[field.to_string()]))
            }
            Change::ResetAll(id) => self.take(say, |s| reset_profile(s, id)),
            Change::Delete(id) if self.there().iter().any(|there| there == id) => self.delete(id),
            Change::Delete(_) => {}
        }
        (self.made > made).then_some(self.made)
    }

    /// Presses the "Undo" of notice `number` where the window offers it.
    fn try_press(&mut self, number: usize) -> bool {
        let mut notices = self.notices.iter();
        let index = notices.position(|(one, _)| *one == number);
        index.is_some_and(|index| self.offered().contains(&index) && self.undo(index))
    }
}

/// What a sequence lost; `None` where it can't be made or taken back so.
type Outcome = Option<(Vec<Lost>, Vec<String>)>;

fn two(copy: bool, pair: [Change; 2], crossed: bool, through_the_file: bool) -> Outcome {
    let mut window = start(copy, through_the_file);
    let before = window.settings.clone();
    let mut numbers = [window.make(pair[0])?, window.make(pair[1])?];
    if !crossed {
        numbers.reverse();
    }
    let done = numbers.iter().all(|number| window.try_press(*number));
    done.then(|| (lost(&window, &before), window.said))
}

fn three(seed: u64, through_the_file: bool) -> Outcome {
    let mut numbers = Numbers(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut window = start(numbers.below(2) == 0, through_the_file);
    let before = window.settings.clone();
    let all = changes();
    while window.made < 3 {
        window.make(all[numbers.below(all.len())]);
        let offered = window.offered();
        if numbers.below(3) == 0 && !offered.is_empty() {
            window.undo(offered[numbers.below(offered.len())]);
        }
    }
    let mut refused = 0;
    while !window.notices.is_empty() && refused < 20 {
        let offered = window.offered();
        let worked = !offered.is_empty() && window.undo(offered[numbers.below(offered.len())]);
        refused = if worked { 0 } else { refused + 1 };
    }
    Some((lost(&window, &before), window.said))
}

/// Makes `runs` four at a time; those after which a profile lacks its workflow
/// once more through the settings file, where it is there or a press away.
fn judge<T: Copy + Sync + Send>(name: &str, runs: &[T], run: impl Fn(T, bool) -> Outcome + Sync) {
    let run = &run;
    let done: Vec<(T, Outcome)> = std::thread::scope(|scope| {
        let part = |at: usize| runs.iter().copied().skip(at).step_by(4);
        let threads: Vec<_> = (0..4)
            .map(|at| scope.spawn(move || part(at).map(|one| (one, run(one, false))).collect()))
            .collect();
        let done = threads.into_iter().map(|one| one.join().unwrap());
        done.flat_map(|one: Vec<_>| one).collect()
    });
    let made = done.iter().filter(|(_, outcome)| outcome.is_some()).count();
    let mut kinds = std::collections::BTreeMap::<String, Vec<String>>::new();
    let (mut lacking, mut wrong) = (0, 0);
    for (one, outcome) in done {
        if outcome.is_none_or(|(lost, _)| lost.is_empty()) {
            continue;
        }
        lacking += 1;
        let (lost, said) = run(one, true).unwrap();
        wrong += usize::from(!lost.is_empty());
        let deleted = said.iter().any(|step| step.starts_with("DELETE"));
        for lost in lost {
            let how = (lost.how, lost.asked, lost.kept);
            let kind = format!("{how:?}, a profile deleted: {deleted}");
            kinds.entry(kind).or_default().push(said.join("\n    "));
        }
    }
    let shown: Vec<String> = kinds
        .iter_mut()
        .map(|(kind, all)| {
            all.sort_by_key(String::len);
            let made = all.iter().map(|said| {
                let steps = said.split("\n    ");
                let made = steps.filter(|step| !step.starts_with([' ', 'U']));
                made.collect::<Vec<_>>().join(", ")
            });
            let made: std::collections::BTreeSet<String> = made.collect();
            let made: Vec<String> = made.into_iter().take(20).collect();
            format!(
                "{} x {kind}\n    {}\n  all: {}",
                all.len(),
                all[0],
                made.join("\n       ")
            )
        })
        .collect();
    eprintln!(
        "{name}: {made} of {} could be made, {lacking} with a workflow not there, {wrong} lost one",
        runs.len()
    );
    assert_eq!(wrong, 0, "{name}: of {made}\n{}", shown.join("\n"));
}

fn pairs() -> Vec<(bool, [Change; 2])> {
    let all = changes();
    let with = |copy: bool| {
        let all = all.clone();
        let seconds = all.clone();
        let pairs = all.into_iter().flat_map(move |a| {
            let seconds = seconds.clone();
            seconds.into_iter().map(move |b| (copy, [a, b]))
        });
        pairs.collect::<Vec<_>>()
    };
    [with(false), with(true)].concat()
}

#[test]
#[ignore = "takes minutes"]
fn two_changes_taken_back_the_last_first_lose_no_workflow() {
    judge("the last first", &pairs(), |(copy, pair), file| {
        two(copy, pair, false, file)
    });
}

#[test]
#[ignore = "takes minutes"]
fn two_changes_taken_back_in_the_order_they_were_made_lose_no_workflow() {
    judge("crossed", &pairs(), |(copy, pair), file| {
        two(copy, pair, true, file)
    });
}

#[test]
#[ignore = "takes minutes"]
fn three_changes_taken_back_in_any_order_lose_no_workflow() {
    let seeds: Vec<u64> = (0..1500).collect();
    judge("three", &seeds, three);
}

/// Home and Play with the same values, given to the defaults or given up one
/// after the other and taken back in that order: of all pairs those that cost
/// a workflow before it was kept.
#[test]
fn the_same_value_given_up_in_two_profiles_and_taken_back_crossed_loses_no_workflow() {
    let pairs: Vec<_> = VALUES
        .into_iter()
        .flat_map(|(field, entry)| {
            [
                [
                    Change::Adopt(PLAY, field, entry),
                    Change::Adopt(HOME, field, entry),
                ],
                [
                    Change::Adopt(PLAY, field, entry),
                    Change::Reset(HOME, field, entry),
                ],
            ]
        })
        .collect();
    judge("the same value", &pairs, |pair, file| {
        two(true, pair, true, file)
    });
}
