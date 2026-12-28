//! One question: once everything is taken back that the window offers to, does
//! each profile still have the workflow a person changed in it, or does one
//! press of "Previous State" on its page "Workflow" bring it back?
//!
//! [`Window`] does what the settings window does with the answers of the
//! backend (`src/stores/profileUndoCoupling.ts`, `src/stores/valueUndoStore.ts`,
//! `src/components/settings/wordRemoval.ts`): which notice waits for which,
//! and what one that is taken back tells the others.

use super::*;
use crate::profile_layers::taken_back::{
    adopt_entry_as_default, can_take_back, take_all_back, TakenWorkflow,
};
use crate::profile_layers::{adopt_as_default, reset_entry, reset_profile, reset_values};
use crate::settings::{system_platform, update_made};
use crate::settings_access::SettingsAccess as _;
use crate::word_lists::{remove_word, restore_words, RemovedWords, WordsOf};
use crate::workflow::planned::{self, PlannedChange};
use crate::workflow::stored::{
    keep_changed, lossless, previous, same_workflow, settle_after_change, Kept, MadeBy,
};
use crate::workflow::tests::random_lists::Numbers;

mod crossed;
mod steps;

const PROFILES: [&str; 3] = [WORK, HOME, PLAY];
/// The lists a workflow is made from.
const KEYS: [&str; 4] = ["start_keys", "hold_keys", "end_keys", "instruction_keys"];
/// Values taken as a whole.
const PLAIN: [&str; 4] = [
    "word_list_llm_check",
    "post_process_mode",
    "custom_words",
    "context_max_entries",
];

/// A profile's value the defaults had got, or a value reset.
struct Values {
    taken: TakenValues,
    owed: Vec<TakenWorkflow>,
    /// The words removed before it, by their notice, as they were noted.
    words: Vec<(usize, RemovedWords)>,
}

enum Notice {
    Values(Values),
    Profile(Box<DeletedProfile>),
    Words(RemovedWords),
}

struct Window {
    /// Stores through the settings file, with what is kept beside it.
    app: Option<FakeApp>,
    /// The layers whose changed workflow the window names before an "Undo".
    asked: Vec<String>,
    /// The profiles that had a changed workflow, and the steps it went at.
    had: std::collections::BTreeSet<&'static str>,
    went: std::collections::BTreeMap<&'static str, String>,
    settings: AppSettings,
    /// What is offered back, the last one last, by its number.
    notices: Vec<(usize, Notice)>,
    made: usize,
    said: Vec<String>,
}

type Place = (Scope, String, Option<String>);

fn places(taken: &TakenValues) -> Vec<Place> {
    let place =
        |item: &taken_back::TakenItem| (item.scope.clone(), item.field.clone(), item.entry.clone());
    taken.items.iter().map(place).collect()
}

fn place_of(removed: &RemovedWords) -> Place {
    let (field, entry) = match &removed.of {
        WordsOf::CustomWords => ("custom_words", None),
        WordsOf::ProfileWords => ("profile_words", None),
        WordsOf::List { id } => ("word_lists", Some(id.clone())),
    };
    (removed.scope.clone(), field.to_string(), entry)
}

/// The words of the list in `scope`; `None` where it or the profile is gone.
fn words_in(s: &AppSettings, scope: &Scope, of: &WordsOf) -> Option<Vec<String>> {
    let values = match scope {
        Scope::Defaults => crate::profiles::default_values(s),
        Scope::Profile { id } => s.profiles.iter().find(|p| p.id == *id)?.values.clone(),
    };
    match of {
        WordsOf::CustomWords => Some(values.custom_words),
        WordsOf::ProfileWords => Some(values.profile_words),
        WordsOf::List { id } => {
            let mut lists = values.word_lists.into_iter();
            lists.find(|list| list.id == *id).map(|list| list.words)
        }
    }
}

fn follows_in(profile: &Profile, (_, field, entry): &Place) -> bool {
    match entry {
        None => !profile.own.contains(field),
        Some(id) => {
            let held = profile.own_entries.get(field);
            !held.is_some_and(|held| held.own.contains(id) || held.off.contains(id))
        }
    }
}

/// `noted` of `wordRemoval.ts`.
fn noted(s: &AppSettings, removed: &RemovedWords) -> Option<RemovedWords> {
    let place = place_of(removed);
    let without = |word: &str| -> Vec<String> {
        let lacks = |p: &&Profile| {
            follows_in(p, &place)
                && words_in(s, &scope(&p.id), &removed.of)
                    .is_some_and(|words| words.iter().all(|one| one != word))
        };
        let lacking = s.profiles.iter().filter(lacks);
        lacking.map(|p| p.id.clone()).collect()
    };
    let mut next = removed.clone();
    if let Scope::Profile { id } = &removed.scope {
        removed.followed.as_ref()?;
        let gone = |one: &crate::word_lists::RemovedWord| without(&one.word).contains(id);
        if !removed.words.iter().any(gone) {
            return None;
        }
        next.scope = Scope::Defaults;
        next.followed = None;
        for one in &mut next.words {
            one.followers = without(&one.word);
        }
        return Some(next);
    }
    for one in &mut next.words {
        for id in without(&one.word) {
            if !one.followers.contains(&id) {
                one.followers.push(id);
            }
        }
    }
    (next != *removed).then_some(next)
}

impl Window {
    fn new(through_the_file: bool) -> Self {
        let app = app();
        let mut window = Self {
            settings: app.settings(),
            app: through_the_file.then_some(app),
            asked: Vec::new(),
            had: Default::default(),
            went: Default::default(),
            notices: Vec::new(),
            made: 0,
            said: Vec::new(),
        };
        let words = json!(["Ana", "Bo", "Cy"]);
        let set = |s: &mut AppSettings| {
            profile_layers::set_value(s, &Scope::Defaults, "custom_words", words)
        };
        window.store(set).unwrap();
        window
    }

    /// Stores `change` as `settings::update` does, but for the file, whose
    /// every read and write works all the workflows out: the settings before
    /// and after it.
    fn store(
        &mut self,
        change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
    ) -> Result<(AppSettings, AppSettings), String> {
        self.store_made(MadeBy::Changed, change)
    }

    /// [`Self::store`] with how the app's command says the change is made.
    fn store_made(
        &mut self,
        made: MadeBy,
        change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
    ) -> Result<(AppSettings, AppSettings), String> {
        if let Some(app) = &self.app {
            let (before, after) = update_made(&*app.settings_file(), made, change)?;
            // Its workflows settled, which `after` isn't yet.
            self.settings = app.settings();
            return Ok((before, after));
        }
        let before = self.settings.clone();
        let mut after = before.clone();
        change(&mut after)?;
        profile_layers::route_flat(&mut after);
        keep_changed(&before, &mut after, system_platform());
        settle_after_change(&mut after, system_platform(), None);
        self.settings = after.clone();
        Ok((before, after))
    }

    fn there(&self) -> Vec<String> {
        ids(&self.settings)
    }

    /// Whether the words wait for a value of their list taken since.
    fn words_wait(&self, number: usize, removed: &RemovedWords) -> bool {
        self.notices.iter().any(|(other, notice)| {
            matches!(notice, Notice::Values(values)
                if *other > number && places(&values.taken).contains(&place_of(removed)))
        })
    }

    /// What the window notes about removed words after each change.
    fn note_words(&mut self) {
        self.watch();
        let settings = self.settings.clone();
        let all_there = |removed: &RemovedWords| {
            words_in(&settings, &removed.scope, &removed.of)
                .is_some_and(|now| removed.words.iter().all(|one| now.contains(&one.word)))
        };
        let over: Vec<usize> = self
            .notices
            .iter()
            .filter(|(number, notice)| {
                matches!(notice, Notice::Words(removed)
                    if !self.words_wait(*number, removed) && all_there(removed))
            })
            .map(|(number, _)| *number)
            .collect();
        self.notices.retain(|(number, _)| !over.contains(number));
        for (_, notice) in &mut self.notices {
            if let Notice::Words(removed) = notice {
                if let Some(now) = noted(&settings, removed) {
                    *removed = now;
                }
            }
        }
    }

    fn show(&mut self, notice: Notice) {
        self.made += 1;
        self.notices.push((self.made, notice));
    }

    fn take(&mut self, say: String, change: impl FnOnce(&mut AppSettings) -> Result<(), String>) {
        let orders = self.notices.iter().filter_map(|(_, notice)| match notice {
            Notice::Values(values) => Some(values.taken.orders.clone()),
            _ => None,
        });
        let orders: Vec<_> = orders.flatten().collect();
        let words = self
            .notices
            .iter()
            .filter_map(|(number, notice)| match notice {
                Notice::Words(removed) => Some((*number, removed.clone())),
                _ => None,
            });
        let words = words.collect();
        let Ok((before, after)) = self.store(change) else {
            return;
        };
        let taken = TakenValues::between(&before, &after, &orders, system_platform());
        if !taken.is_empty() {
            self.said.push(say);
            self.show(Notice::Values(Values {
                taken,
                owed: Vec::new(),
                words,
            }));
        }
        self.note_words();
    }

    fn delete(&mut self, id: &str) {
        let last = self
            .notices
            .iter()
            .rev()
            .find_map(|(_, notice)| match notice {
                Notice::Profile(deleted) => Some(deleted.order.clone()),
                _ => None,
            });
        self.said.push(format!("DELETE {id}"));
        let earlier = last.unwrap_or_default();
        let deleted = match &self.app {
            Some(app) => {
                let deleted = delete_stored(app, id, &earlier).unwrap();
                self.settings = app.settings();
                deleted
            }
            None => {
                let mut deleted = None;
                let delete = |s: &mut AppSettings| {
                    deleted = Some(delete_to_undo(s, id, false, &earlier)?);
                    Ok(())
                };
                self.store(delete).unwrap();
                deleted.unwrap()
            }
        };
        self.show(Notice::Profile(Box::new(deleted)));
        self.note_words();
    }

    fn remove(&mut self, scope: Scope, of: WordsOf, which: usize) {
        let words = words_in(&self.settings, &scope, &of).unwrap_or_default();
        let Some(word) = words.get(which) else {
            return;
        };
        let same = |removed: &RemovedWords| removed.scope == scope && removed.of == of;
        let at = self
            .notices
            .iter()
            .position(|(_, notice)| matches!(notice, Notice::Words(one) if same(one)));
        let earlier = at.map(|at| match &self.notices[at].1 {
            Notice::Words(removed) => removed.clone(),
            _ => unreachable!(),
        });
        let mut removed = None;
        let remove = |s: &mut AppSettings| {
            removed = Some(remove_word(s, &scope, &of, word, earlier)?);
            Ok(())
        };
        self.store(remove).unwrap();
        self.said
            .push(format!("REMOVE {word} of {of:?} in {scope:?}"));
        let removed = Notice::Words(removed.unwrap());
        match at {
            Some(at) => self.notices[at].1 = removed,
            None => self.show(removed),
        }
        self.note_words();
    }

    /// The notices whose "Undo" the window shows, by their places.
    fn offered(&self) -> Vec<usize> {
        let settings = self.settings.clone();
        let can: Vec<bool> = self
            .notices
            .iter()
            .map(|(number, notice)| match notice {
                Notice::Values(values) => can_take_back(&settings, &values.taken),
                Notice::Profile(_) => true,
                Notice::Words(removed) => {
                    let now = words_in(&settings, &removed.scope, &removed.of);
                    let lacks = |now: &Vec<String>| {
                        let mut words = removed.words.iter();
                        words.any(|one| !now.contains(&one.word))
                    };
                    !self.words_wait(*number, removed) && now.as_ref().is_some_and(lacks)
                }
            })
            .collect();
        let waits = |index: &usize| {
            let Notice::Values(values) = &self.notices[*index].1 else {
                return false;
            };
            let mine = places(&values.taken);
            (index + 1..self.notices.len()).any(|later| match &self.notices[later].1 {
                Notice::Values(other) if can[later] => {
                    places(&other.taken).iter().any(|one| mine.contains(one))
                }
                _ => false,
            })
        };
        (0..self.notices.len())
            .filter(|index| can[*index] && !waits(index))
            .collect()
    }

    /// Presses the "Undo" at `index`; whether it worked.
    fn undo(&mut self, index: usize) -> bool {
        let (number, notice) = self.notices.remove(index);
        let worked = match &notice {
            Notice::Values(values) => {
                self.said
                    .push(format!("UNDO of {:?}", places(&values.taken)));
                self.ask(&values.taken);
                let taken = std::slice::from_ref(&values.taken);
                let back =
                    |s: &mut AppSettings| take_all_back(s, taken, &values.owed, system_platform());
                let worked = self.store_made(MadeBy::TakenBack, back).is_ok();
                if worked {
                    self.values_came_back(values);
                }
                worked
            }
            Notice::Profile(deleted) => {
                self.said.push(format!("UNDO of {}", deleted.profile.id));
                match &self.app {
                    Some(app) => {
                        restore_stored(app, deleted).unwrap();
                        self.settings = app.settings();
                    }
                    None => {
                        let back = |s: &mut AppSettings| {
                            restore(s, deleted, false);
                            Ok(())
                        };
                        self.store(back).unwrap();
                    }
                }
                true
            }
            Notice::Words(removed) => {
                self.said.push(format!("UNDO of {:?}", place_of(removed)));
                let worked = self.store(|s| restore_words(s, removed)).is_ok();
                if worked {
                    self.words_came_back(removed);
                }
                worked
            }
        };
        if !worked {
            self.said.push("(refused)".to_string());
            self.notices.insert(index, (number, notice));
        }
        self.note_words();
        worked
    }

    /// `wordsAsBefore`, `takenBack` and `valuesCameBack` of the window.
    fn values_came_back(&mut self, back: &Values) {
        let taken = places(&back.taken);
        for (number, notice) in &mut self.notices {
            match notice {
                Notice::Words(removed) => {
                    let then = back.words.iter().find(|(other, _)| other == number);
                    let Some((_, then)) = then else { continue };
                    if then.words.len() == removed.words.len() && taken.contains(&place_of(then)) {
                        *removed = then.clone();
                    }
                }
                Notice::Values(values) => {
                    let owed = back.owed.iter().chain(&back.taken.workflows);
                    values.owed.extend(owed.cloned());
                }
                Notice::Profile(deleted) => {
                    let id = deleted.profile.id.as_str();
                    if back.taken.layers().contains(&id) {
                        deleted.taken.push(back.taken.clone());
                    }
                }
            }
        }
    }

    /// `loseWithDefaults` of the window.
    fn words_came_back(&mut self, back: &RemovedWords) {
        let (Scope::Profile { id }, Some(followed)) = (&back.scope, &back.followed) else {
            return;
        };
        for (_, notice) in &mut self.notices {
            let Notice::Words(removed) = notice else {
                continue;
            };
            if removed.scope != Scope::Defaults || removed.of != back.of {
                continue;
            }
            for one in &mut removed.words {
                if followed.words.contains(&one.word) && !one.followers.contains(id) {
                    one.followers.push(id.clone());
                }
            }
        }
    }

    /// A value of a person's own; a refused one changes nothing.
    fn begin(&mut self, numbers: &mut Numbers) {
        let layers = [DEFAULT_PROFILE_ID, WORK, HOME, PLAY];
        let at = scope(layers[numbers.below(layers.len())]);
        let (kind, which) = (numbers.below(11), numbers.below(3));
        let list_field = KEYS[numbers.below(KEYS.len())];
        let there = list_ids(&self.settings, &at, list_field);
        let n = numbers.below(8);
        let made = self.store(|s| match kind {
            0 | 1 => profile_layers::set_value(s, &at, "word_list_llm_check", json!(which == 0)),
            2 => {
                let mode = ["never", "with_instruction_key", "always"][which];
                profile_layers::set_value(s, &at, "post_process_mode", json!(mode))
            }
            3 | 4 => {
                let (id, shortcut) = (format!("own_{which}"), format!("f{}", 5 + n));
                // Linux wants the end of a start and the hold of an
                // instruction shortcut beside it.
                let beside = match list_field {
                    "start_keys" => Some(("end_keys", format!("end_of_{which}"))),
                    "instruction_keys" => Some(("hold_keys", format!("hold_of_{which}"))),
                    _ => None,
                };
                let entry = |id: &str| json!({ "id": id, "name": "", "shortcut": shortcut });
                if let Some((other, id)) = beside {
                    profile_layers::set_entry(s, &at, other, &id, entry(&id))?;
                }
                profile_layers::set_entry(s, &at, list_field, &id, entry(&id))
            }
            5 => match there.get(which) {
                Some(id) => profile_layers::remove_entry(s, &at, list_field, id),
                None => Err("nothing there".to_string()),
            },
            6 | 7 => {
                let edit = json!({ "op": "set_hold_ms", "ms": 400 + 10 * which });
                crate::workflow::page::edit(s, &at, &edit, system_platform()).map(|_| ())
            }
            8 => {
                let words = json!(["Ana", format!("w{n}"), "Bo"]);
                profile_layers::set_value(s, &at, "custom_words", words)
            }
            9 => {
                let id = ["names", "code", "work"][which];
                let entry = list(id, &["Rust", &format!("w{n}"), "Sayuri"]);
                profile_layers::set_entry(s, &at, "word_lists", id, entry)
            }
            _ => profile_layers::set_value(s, &at, "context_max_entries", json!(n)),
        });
        self.said.push(format!(
            "{at:?} {kind} {which} {list_field} {n} {}",
            made.is_ok()
        ));
    }

    /// One thing that can be taken back; a change that takes nothing is tried
    /// anew.
    fn step(&mut self, numbers: &mut Numbers) {
        let said = self.said.len();
        for _ in 0..8 {
            self.try_step(numbers);
            if self.said.len() > said {
                return;
            }
        }
    }

    fn try_step(&mut self, numbers: &mut Numbers) {
        let there = self.there();
        if there.is_empty() {
            return;
        }
        let id = there[numbers.below(there.len())].clone();
        let id = id.as_str();
        let settings = self.settings.clone();
        let profile = settings.profiles.iter().find(|p| p.id == id).unwrap();
        let own = PLAIN.iter().filter(|field| profile.own.contains(**field));
        let own: Vec<&str> = own.copied().collect();
        let plain = match own.is_empty() {
            true => PLAIN[0],
            false => own[numbers.below(own.len())],
        };
        let (field, entry) = {
            let mut own = Vec::new();
            for (field, held) in &profile.own_entries {
                if field == "word_lists" || KEYS.contains(&field.as_str()) {
                    let mut all = held.own.iter().chain(&held.off);
                    own.extend(all.by_ref().map(|entry| (field.clone(), entry.clone())));
                }
            }
            match own.is_empty() {
                true => ("word_lists".to_string(), "names".to_string()),
                false => own.swap_remove(numbers.below(own.len())),
            }
        };
        match numbers.below(12) {
            0 => self.take(format!("RESET {plain} in {id}"), |s| {
                reset_values(s, id, &[plain.to_string()])
            }),
            1 => self.take(format!("RESET {field}/{entry} in {id}"), |s| {
                reset_entry(s, id, &field, &entry)
            }),
            2 => self.take(format!("RESET {field} and {plain} in {id}"), |s| {
                reset_values(s, id, &[field.clone(), plain.to_string()])
            }),
            3 => self.take(format!("RESET all in {id}"), |s| reset_profile(s, id)),
            4 | 5 => self.take(format!("ADOPT {plain} of {id}"), |s| {
                adopt_as_default(s, id, plain)
            }),
            6 | 7 => self.take(format!("ADOPT {field}/{entry} of {id}"), |s| {
                adopt_entry_as_default(s, id, &field, &entry)
            }),
            8 => {
                let at = [DEFAULT_PROFILE_ID, id][numbers.below(2)];
                let of = match numbers.below(3) {
                    0 => WordsOf::CustomWords,
                    1 => WordsOf::List { id: "names".into() },
                    _ => WordsOf::List { id: "code".into() },
                };
                self.remove(scope(at), of, numbers.below(3));
            }
            _ => self.delete(id),
        }
    }
}

fn list_ids(s: &AppSettings, at: &Scope, field: &str) -> Vec<String> {
    let values = match at {
        Scope::Defaults => crate::profiles::default_values(s),
        Scope::Profile { id } => s
            .profiles
            .iter()
            .find(|p| p.id == *id)
            .unwrap()
            .values
            .clone(),
    };
    let values = serde_json::to_value(values).unwrap();
    let entries = values[field].as_array().unwrap().iter();
    entries
        .map(|entry| entry["id"].as_str().unwrap().to_string())
        .collect()
}

impl Window {
    /// Notes which changed workflows the window names in its question before
    /// the "Undo" of `taken` (`get_workflows_replaced_by`).
    fn ask(&mut self, taken: &TakenValues) {
        let kept = self.app.as_ref().and_then(|app| app.file.kept());
        let kept = kept.and_then(|kept| Kept::read(&kept));
        let planned = PlannedChange::TakeBackValues {
            taken: vec![taken.clone()],
        };
        let replaced =
            planned::replaced_by(&self.settings, kept.as_ref(), &[planned], system_platform());
        for layer in replaced.layers {
            self.said.push(format!("  (asks first: {layer})"));
            self.asked.push(layer);
        }
    }

    /// Notes at which step a profile that is there lost the workflow a person
    /// changed in it, until it has one again.
    fn watch(&mut self) {
        for id in PROFILES {
            if !self.settings.profiles.iter().any(|p| p.id == id) {
                continue;
            }
            if changed_in(&self.settings, id).is_some() {
                self.had.insert(id);
                self.went.remove(id);
            } else if self.had.remove(id) {
                let mut steps = self.said.iter().rev();
                let step = steps.find(|step| !step.starts_with(' ')).cloned();
                self.went.insert(id, step.unwrap_or_default());
                self.said.push(format!("  (its workflow goes: {id})"));
            }
        }
    }

    /// How "Previous State" on the page "Workflow" of profile `id`, pressed
    /// again and again, brings the workflow `lost` back; `None` where one
    /// press does.
    fn kept_of(&self, id: &str, lost: &Value) -> Option<String> {
        let Some(app) = &self.app else {
            return Some("not looked at".to_string());
        };
        let kept = || app.file.kept().and_then(|kept| Kept::read(&kept));
        // The check of the names asks a language model: a state brought back
        // leaves its switch as it is now, and its ends follow that.
        let lost = without_the_check(lost);
        let is_it = |one: &Value| same_workflow(&without_the_check(one), &lost);
        let mut seen = Vec::new();
        for press in 1..=6 {
            let settings = app.settings();
            let Some(found) = previous(&settings, kept().as_ref(), id, system_platform()) else {
                break;
            };
            let back = update_made(&*app.settings_file(), MadeBy::Restored, |s| {
                let kept = kept();
                let kept = kept.as_ref();
                crate::workflow::stored::restore(s, kept, id, &found.id, system_platform())
                    .map(|_| ())
                    .map_err(|refused| format!("{refused:?}"))
            });
            if let Err(why) = back {
                seen.push(format!("refused: {why}"));
                break;
            }
            let now = changed_in(&app.settings(), id);
            if now.as_ref().is_some_and(is_it) {
                return (press > 1).then(|| format!("previous state, press {press}"));
            }
            seen.push(now.map_or("none".to_string(), |now| now["hold_ms"].to_string()));
        }
        let layer = kept().and_then(|kept| kept.layers.get(id).cloned());
        let in_file = layer.is_some_and(|layer| {
            let states = layer.before.iter().map(|one| &one.state["workflow"]);
            let replaced = layer.earlier.iter().chain(&layer.older);
            let mut all = states.chain(replaced.map(|one| &one.workflow));
            all.any(is_it)
        });
        Some(format!(
            "not by the button ({}), in the file: {in_file}",
            seen.join(", ")
        ))
    }
}

/// `stored` with the check of the names in none of its ends.
fn without_the_check(stored: &Value) -> Value {
    let mut stored = stored.clone();
    let exits = stored["exits"].as_array_mut();
    for exit in exits.into_iter().flatten() {
        if let Some(steps) = exit["steps"].as_array_mut() {
            steps.retain(|step| step["do"] != "check_names");
        }
    }
    stored
}

/// The workflow a person changed that profile `id`, or the defaults, hold as
/// their own.
fn changed_in(settings: &AppSettings, id: &str) -> Option<Value> {
    if id == DEFAULT_PROFILE_ID {
        let stored = settings.default_values.as_ref()?.workflow.as_ref()?;
        return (!lossless(stored)).then(|| stored.clone());
    }
    let profile = settings.profiles.iter().find(|p| p.id == id)?;
    let own = profile.own.contains(super::super::super::WORKFLOW_FIELD);
    let stored = profile.values.workflow.as_ref().filter(|_| own)?;
    (!lossless(stored)).then(|| stored.clone())
}

/// A workflow a person changed that a profile doesn't have any more, and one
/// press doesn't bring back.
#[derive(Debug)]
#[allow(dead_code)] // Read by the failure's message alone.
struct Lost {
    id: &'static str,
    /// `gone`: none a person changed is there; `another`: a changed one with
    /// another hold time; `otherwise`: the person's, but not as it was.
    how: &'static str,
    /// The window named it in its question before an "Undo".
    asked: bool,
    /// The step it went at.
    went: String,
    kept: String,
}

fn lost(window: &Window, before: &AppSettings) -> Vec<Lost> {
    let look = |id: &&'static str| {
        let was = changed_in(before, id)?;
        let how = match changed_in(&window.settings, id) {
            None => "gone",
            Some(now) if same_workflow(&now, &was) => return None,
            Some(now) if now["hold_ms"] != was["hold_ms"] => "another",
            Some(_) => "otherwise",
        };
        Some(Lost {
            id,
            how,
            asked: window.asked.iter().any(|asked| asked == id),
            went: window.went.get(id).cloned().unwrap_or_default(),
            kept: window.kept_of(id, &was)?,
        })
    };
    let layers = PROFILES.iter().chain(&[DEFAULT_PROFILE_ID]);
    layers.filter_map(look).collect()
}

/// Changes a value none of the runs takes in a layer that is there.
fn change_by_hand(window: &mut Window, numbers: &mut Numbers) {
    let mut layers = window.there();
    layers.push(DEFAULT_PROFILE_ID.to_string());
    let id = layers.swap_remove(numbers.below(layers.len()));
    let (kind, n) = (numbers.below(3), numbers.below(9));
    let made = window.store(|s| match kind {
        0 => {
            let language = ["de", "fr", "it"][n % 3];
            profile_layers::set_value(s, &scope(&id), "selected_language", json!(language))
        }
        1 => {
            let volume = json!(0.1 * n as f32);
            profile_layers::set_value(s, &scope(&id), "audio_feedback_volume", volume)
        }
        _ => {
            let own = format!("later_{n}");
            let entry = list(&own, &["Linz", &format!("w{n}")]);
            profile_layers::set_entry(s, &scope(&id), "word_lists", &own, entry)
        }
    });
    window
        .said
        .push(format!("BY HAND {kind} {n} in {id} {}", made.is_ok()));
}

/// What a run came to.
struct Run {
    made: usize,
    /// Everything offered was taken back.
    all_back: bool,
    /// The workflows a person changed it began with.
    began_with: usize,
    lost: Vec<Lost>,
    said: Vec<String>,
}

/// Random run `seed`: values of a person's own, then changes the window offers
/// back, all of them taken back; with `by_hand` other values changed between.
fn run(seed: u64, by_hand: bool, through_the_file: bool) -> Run {
    let mut numbers = Numbers(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut window = Window::new(through_the_file);
    for _ in 0..6 + numbers.below(10) {
        window.begin(&mut numbers);
    }
    let at = scope(PROFILES[numbers.below(PROFILES.len())]);
    let edit = json!({ "op": "set_hold_ms", "ms": 470 });
    window
        .store(|s| crate::workflow::page::edit(s, &at, &edit, system_platform()).map(|_| ()))
        .unwrap();
    window.said.push(format!("{at:?} hold time"));
    window.said.push("---".to_string());
    let before = window.settings.clone();
    window.asked.clear();
    window.watch();
    let undo_one = |window: &mut Window, numbers: &mut Numbers| {
        let offered = window.offered();
        !offered.is_empty() && window.undo(offered[numbers.below(offered.len())])
    };
    for _ in 0..2 + numbers.below(5) {
        window.step(&mut numbers);
        if by_hand {
            if numbers.below(2) == 0 {
                change_by_hand(&mut window, &mut numbers);
            }
            if numbers.below(3) == 0 {
                undo_one(&mut window, &mut numbers);
            }
        } else if numbers.below(4) == 0 {
            undo_one(&mut window, &mut numbers);
        }
    }
    // One refused is offered again, and fits once others are back.
    let mut refused = 0;
    while !window.notices.is_empty() && refused < 20 {
        refused = match undo_one(&mut window, &mut numbers) {
            true => 0,
            false => refused + 1,
        };
    }
    let began_with = PROFILES
        .iter()
        .filter(|id| changed_in(&before, id).is_some());
    Run {
        made: window.made,
        all_back: window.notices.is_empty(),
        began_with: began_with.count(),
        lost: lost(&window, &before),
        said: window.said,
    }
}

/// The runs `seeds`, four at a time; those after which a profile lacks its
/// workflow are made once more through the settings file, for what is kept
/// beside it.
fn look_at(seeds: Vec<u64>, by_hand: bool) {
    let runs = seeds.len();
    let part = |at: usize| seeds.iter().copied().skip(at).step_by(4);
    let done: Vec<(u64, Run)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4)
            .map(|at| {
                let seeds = part(at);
                scope.spawn(move || {
                    seeds
                        .map(|seed| (seed, run(seed, by_hand, false)))
                        .collect()
                })
            })
            .collect();
        let done = threads.into_iter().map(|one| one.join().unwrap());
        done.flat_map(|one: Vec<_>| one).collect()
    });
    let made: usize = done.iter().map(|(_, one)| one.made).sum();
    assert!(made >= runs, "only {made}");
    let began: usize = done.iter().map(|(_, one)| one.began_with).sum();
    let left = done.iter().filter(|(_, one)| !one.all_back).count();
    let mut wrong: Vec<(u64, Run)> = done
        .into_iter()
        .filter(|(_, one)| !one.lost.is_empty())
        .map(|(seed, _)| (seed, run(seed, by_hand, true)))
        .collect();
    let lacking = wrong.len();
    wrong.retain(|(_, one)| !one.lost.is_empty());
    let steps = |said: &[String]| said.iter().skip_while(|one| *one != "---").count();
    wrong.sort_by_key(|(seed, one)| (steps(&one.said), *seed));
    let mut kinds = std::collections::BTreeMap::<String, Vec<u64>>::new();
    for (seed, one) in &wrong {
        let deleted = one.said.iter().any(|said| said.starts_with("DELETE"));
        for lost in &one.lost {
            let kind = format!(
                "{}, asked before an Undo {}, a profile deleted {deleted}, {}",
                lost.how, lost.asked, lost.kept
            );
            kinds.entry(kind).or_default().push(*seed);
        }
    }
    let shown: Vec<String> = wrong
        .iter()
        .take(14)
        .map(|(seed, one)| format!("--- {seed}: {:?}\n{}", one.lost, one.said.join("\n")))
        .collect();
    eprintln!(
        "{runs} runs, {made} changes, {began} changed workflows, {left} with a notice left, \
         {lacking} with a workflow not there, {} of them lost",
        wrong.len()
    );
    assert!(
        wrong.is_empty(),
        "{} of {runs} lost a workflow:\n{kinds:#?}\n{}",
        wrong.len(),
        shown.join("\n")
    );
}

/// Runs that cost a workflow before it was kept, or came close to it.
#[test]
fn the_runs_named_in_the_review_lose_no_workflow() {
    look_at(vec![523, 1090, 951, 1354, 656, 1180, 786, 83], true);
}

#[test]
fn a_few_runs_taken_back_in_any_order_lose_no_workflow() {
    look_at((1500..1530).collect(), false);
    look_at((1500..1530).collect(), true);
}

#[test]
#[ignore = "takes minutes"]
fn everything_taken_back_in_any_order_loses_no_workflow() {
    look_at((0..1500).collect(), false);
}

#[test]
#[ignore = "takes minutes"]
fn everything_taken_back_with_changes_by_hand_loses_no_workflow() {
    look_at((0..1500).collect(), true);
}
