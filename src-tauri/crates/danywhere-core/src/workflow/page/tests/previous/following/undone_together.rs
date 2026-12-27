//! Prompts and word lists deleted, prompts and workflows changed, all at
//! once and each taken back by its own "Undo" in whatever order the window
//! offers them, among changes that stay: at the end the settings are those
//! of a person who made the same other changes and never did what was taken
//! back.

use super::sequences::Random;
use super::undone_in_defaults::{
    any_change, difference, held, made, scope_of, undone, OTHER, SWITCH,
};
use super::*;
use crate::profile_layers as layers;
use crate::profiles::{self, DEFAULT_PROFILE_ID};
use crate::prompt_library::{
    self, restore, take_back_update, DeletedPrompt, PromptOrderEntry, PromptOrders, UpdatedPrompt,
};
use crate::settings::{AppSettings, LLMPrompt};
use crate::word_lists::{delete_list, restore_list, DeletedWordList, WordList};
use crate::workflow::stored::since::CHANGED_SINCE;

const ORDER: &str = "post_process_prompt_order";
const LAYERS: [&str; 3] = [DEFAULT_PROFILE_ID, PROFILE, OTHER];

/// What the window offers to take back.
enum Done {
    Prompt(DeletedPrompt),
    Text(UpdatedPrompt),
    List(DeletedWordList),
    /// One of the page's undos, which takes the last one of its layer back.
    Workflow(&'static str, Value),
}

impl Done {
    fn prompt(&self) -> Option<&str> {
        match self {
            Done::Prompt(deleted) => Some(&deleted.prompt.id),
            Done::Text(updated) => Some(&updated.before.id),
            _ => None,
        }
    }

    /// Whether `later` has to be taken back first.
    fn waits_for(&self, later: &Done) -> bool {
        match (self, later) {
            (Done::Workflow(..), Done::Workflow(..)) => true,
            _ => self.prompt().is_some() && self.prompt() == later.prompt(),
        }
    }
}

fn value<T: serde::Serialize>(of: T) -> Value {
    serde_json::to_value(of).unwrap()
}

/// Prompts, word lists and two profiles beside the defaults, which have two
/// end shortcuts more, one with prompts and an active list of its own.
fn stored() -> MemoryFile {
    let memory = with_second_end();
    end_in_the_list(&memory, &Scope::Defaults, "end_1795307930041", "f5");
    crate::settings::update(&memory, |settings| {
        let prompt = |id: &str| LLMPrompt {
            id: id.to_string(),
            name: format!("Prompt {id}"),
            prompt: format!("Text {id}."),
        };
        settings.post_process_prompts = ["a", "b", "c", "d"].map(prompt).to_vec();
        let entry = |(id, active)| PromptOrderEntry::new(id, active);
        let order = |of: [(&'static str, bool); 4]| value(of.map(entry));
        let values = settings.default_values.clone().unwrap();
        let other = profiles::Profile::new(OTHER, "Other", values);
        settings.profiles.push(other);
        let defaults = &Scope::Defaults;
        let theirs = order([("a", true), ("b", true), ("c", false), ("d", false)]);
        layers::set_value(settings, defaults, ORDER, theirs)?;
        let own = order([("c", true), ("b", true), ("a", false), ("d", false)]);
        layers::set_value(settings, &scope_of(OTHER), ORDER, own)?;
        let list = |id: &str| WordList {
            id: id.to_string(),
            name: format!("List {id}"),
            words: vec![format!("word of {id}")],
        };
        let lists = value(["x", "y", "z"].map(list));
        layers::set_value(settings, defaults, "word_lists", lists)?;
        layers::set_value(settings, defaults, "active_word_list_id", json!("x"))?;
        layers::set_value(
            settings,
            &scope_of(OTHER),
            "active_word_list_id",
            json!("y"),
        )
    })
    .unwrap();
    end_in_the_list(&memory, &scope_of(OTHER), "end_1795307930036", "f7");
    memory
}

/// Everything but the workflows, which `held` compares by what they do.
fn everything_else(memory: &MemoryFile) -> Value {
    let mut all = value(crate::settings::load(memory));
    let object = all.as_object_mut().unwrap();
    for field in ["workflow", "profiles", "default_values"] {
        object.remove(field);
    }
    all
}

struct Two {
    undoes: MemoryFile,
    never: MemoryFile,
    pending: Vec<Done>,
    /// The layers whose workflow was changed and taken back.
    touched: Vec<&'static str>,
    said: Vec<String>,
    /// Of each kind, and undos of a workflow turned down after another choice.
    undone: [usize; 5],
}

impl Two {
    fn new() -> Self {
        Self {
            undoes: stored(),
            never: stored(),
            pending: Vec::new(),
            touched: Vec::new(),
            said: Vec::new(),
            undone: [0; 5],
        }
    }

    fn settings(&self) -> AppSettings {
        crate::settings::load(&self.undoes)
    }

    fn both(
        &mut self,
        what: String,
        change: impl Fn(&mut AppSettings) -> Result<(), String>,
    ) -> bool {
        let done = [&self.undoes, &self.never]
            .map(|memory| crate::settings::update(memory, |s| change(s)).map(|_| ()));
        assert_eq!(done[0], done[1], "{what} after {:#?}", self.said);
        let ok = done[0].is_ok();
        if ok {
            self.said.push(what);
        }
        ok
    }

    fn workflow_pending(&self) -> Option<&'static str> {
        self.pending.iter().find_map(|done| match done {
            Done::Workflow(layer, _) => Some(*layer),
            _ => None,
        })
    }

    /// Every deleted prompt remembers who uses it, kept up as
    /// `promptOrderCoupling.ts` does.
    fn orders(&mut self, change: impl Fn(&mut PromptOrders)) {
        for done in &mut self.pending {
            if let Done::Prompt(deleted) = done {
                change(&mut deleted.before);
            }
        }
    }

    fn delete_prompt(&mut self, id: &str) {
        let earlier = self.pending.iter().rev().find_map(|done| match done {
            Done::Prompt(deleted) => Some(deleted.before.clone()),
            _ => None,
        });
        let mut deleted = None;
        let done = crate::settings::update(&self.undoes, |s| {
            deleted = Some(prompt_library::delete(s, id, earlier.as_ref())?);
            Ok(())
        });
        if done.is_ok() {
            self.said.push(format!("DELETE prompt {id}"));
            self.pending.push(Done::Prompt(deleted.unwrap()));
        }
    }

    fn update_prompt(&mut self, id: &str, nr: usize) {
        let (name, text) = (format!("Name {nr}"), format!("Text {nr}."));
        let mut updated = None;
        crate::settings::update(&self.undoes, |s| {
            updated = Some(prompt_library::update(s, id, &name, &text)?);
            Ok(())
        })
        .unwrap();
        self.said.push(format!("CHANGE prompt {id}"));
        self.pending.push(Done::Text(updated.unwrap()));
    }

    fn delete_word_list(&mut self, random: &mut Random, layer: &'static str) {
        let scope = scope_of(layer);
        let values = values_of(&self.settings(), &scope).unwrap();
        if values.word_lists.is_empty() {
            return;
        }
        let id = values.word_lists[random.below(values.word_lists.len())]
            .id
            .clone();
        // Two that were active one after the other: whichever comes back
        // first is active (`never_deleted.rs`).
        let active = values.active_word_list_id.as_ref() == Some(&id);
        let there = |done: &Done| match done {
            Done::List(deleted) if deleted.scope == scope => Some(deleted.clone()),
            _ => None,
        };
        let earlier: Vec<DeletedWordList> = self.pending.iter().filter_map(there).collect();
        // Nor one the profile had switched off, back there before it is in the
        // defaults: it is the profile's own from then on.
        let off_there = |done: &Done| match done {
            Done::List(deleted) => {
                deleted.list.id == id && deleted.off_in.iter().any(|at| at == layer)
            }
            _ => false,
        };
        let after_another = active && earlier.iter().any(|deleted| deleted.active);
        if after_another || self.pending.iter().any(off_there) {
            return;
        }
        let order = earlier.last().map(|deleted| deleted.order.clone());
        let mut deleted = None;
        crate::settings::update(&self.undoes, |s| {
            deleted = Some(delete_list(
                s,
                &scope,
                &id,
                &order.clone().unwrap_or_default(),
            )?);
            Ok(())
        })
        .unwrap();
        self.said.push(format!("DELETE list {id} in {layer}"));
        self.pending.push(Done::List(deleted.unwrap()));
    }

    fn change_workflow(&mut self, random: &mut Random, nr: usize) {
        // The page's undo lives as long as the page shows its layer.
        let layer = self
            .workflow_pending()
            .unwrap_or_else(|| random.of(&LAYERS));
        let change = any_change(random, &self.settings(), layer, nr);
        let what = format!("WORKFLOW {change:?}");
        let trial = copy_of(&self.undoes);
        if let Ok(Some(undo)) = made(&trial, change) {
            self.undoes = trial;
            self.said.push(what);
            self.pending.push(Done::Workflow(layer, undo));
        }
    }

    fn undo(&mut self, random: &mut Random) {
        let free = |index: &usize| {
            let done = &self.pending[*index];
            !self.pending[index + 1..].iter().any(|l| done.waits_for(l))
        };
        let offered: Vec<usize> = (0..self.pending.len()).filter(free).collect();
        let done = self.pending.remove(random.of(&offered));
        let update = |change: &dyn Fn(&mut AppSettings) -> Result<(), String>| {
            crate::settings::update(&self.undoes, |s| change(s)).unwrap();
        };
        let (what, kind) = match &done {
            Done::Prompt(deleted) => {
                update(&|s| {
                    restore(s, deleted);
                    Ok(())
                });
                (format!("prompt {}", deleted.prompt.id), 0)
            }
            Done::Text(updated) => {
                update(&|s| take_back_update(s, updated));
                (format!("the change of {}", updated.before.id), 1)
            }
            Done::List(deleted) => {
                update(&|s| restore_list(s, deleted));
                (format!("list {}", deleted.list.id), 2)
            }
            Done::Workflow(layer, undo) => {
                undone(&self.undoes, &scope_of(layer), undo)
                    .unwrap_or_else(|code| panic!("{code} after {:#?}", self.said));
                self.touched.push(layer);
                (format!("the workflow of {layer}"), 3)
            }
        };
        self.said.push(format!("UNDO {what}"));
        self.undone[kind] += 1;
    }

    /// When `scope` post-processes, chosen anew where the window asks
    /// nothing first; else it would have an "Undo" of its own. The button
    /// of what is chosen does nothing.
    fn choose_mode(&mut self, scope: &Scope, mode: &str) {
        let now = values_of(&self.settings(), scope).unwrap();
        if value(now.post_process_mode) == json!(mode) {
            return;
        }
        let change = PlannedChange::SetValue {
            scope: scope.clone(),
            field: "post_process_mode".to_string(),
            value: json!(mode),
        };
        let trials = [&self.undoes, &self.never].map(copy_of);
        if trials.each_ref().map(|memory| made(memory, change.clone())) == [Ok(None), Ok(None)] {
            if self.turned_down_in(&trials[0]) {
                return;
            }
            [self.undoes, self.never] = trials;
            self.said.push(format!("{mode} in {scope:?}"));
        }
    }

    /// Whether one of the page's undos is overtaken by a choice made in
    /// `trial`, played there newest first, and beside it without the choice:
    /// it is turned down, and nothing changes, exactly where the choice in
    /// its layer is another one, or would be with a workflow a person
    /// changed that it brings back. The sequence goes on without that
    /// choice, since the change would stay with it.
    fn turned_down_in(&mut self, trial: &MemoryFile) -> bool {
        let mode = |memory: &MemoryFile, layer| {
            let settings = crate::settings::load(memory);
            values_of(&settings, &scope_of(layer))
                .unwrap()
                .post_process_mode
        };
        let owns = |memory: &MemoryFile, layer, field| {
            let profiles = crate::settings::load(memory).profiles;
            let mut profiles = profiles.iter();
            profiles.any(|profile| profile.id == layer && profile.own.contains(field))
        };
        let (with, without) = (copy_of(trial), copy_of(&self.undoes));
        for done in self.pending.iter().rev() {
            let Done::Workflow(layer, undo) = done else {
                continue;
            };
            let (layer, scope) = (*layer, scope_of(layer));
            let another = mode(&with, layer) != mode(&without, layer);
            assert_eq!(undone(&without, &scope, undo), Ok(()), "{:#?}", self.said);
            let follows = !owns(&without, layer, "post_process_mode");
            let beside_another = follows
                && mode(&with, DEFAULT_PROFILE_ID) != mode(&without, DEFAULT_PROFILE_ID)
                && owns(&without, layer, "workflow")
                && page_of(&without, &scope).changed;
            let before = value(crate::settings::load(&with));
            let done = undone(&with, &scope, undo);
            if !another && !beside_another {
                assert_eq!(done, Ok(()), "{:#?}", self.said);
                continue;
            }
            let refused = Err(CHANGED_SINCE.to_string());
            assert_eq!(done, refused, "{undo} after {:#?}", self.said);
            assert_eq!(value(crate::settings::load(&with)), before);
            self.undone[4] += 1;
            return true;
        }
        false
    }

    /// A change that stays.
    fn other(&mut self, random: &mut Random, nr: usize) {
        let layer = random.of(&LAYERS);
        let scope = scope_of(layer);
        let library = self.settings().post_process_prompts;
        let id = library[random.below(library.len())].id.clone();
        let is_profile = layer != DEFAULT_PROFILE_ID;
        let lists_gone = self.pending.iter().any(|d| matches!(d, Done::List(_)));
        match random.below(11) {
            9 | 10 => {
                let mode = random.of(&["never", "with_instruction_key", "always"]);
                self.choose_mode(&scope, mode);
            }
            0 | 1 => {
                self.both(format!("use {layer}"), |s| {
                    profiles::switch_to(s, layer, false).map(|_| ())
                });
            }
            2 | 3 => {
                self.both(format!("tick {id} in {layer}"), |s| {
                    let mut order = values_of(s, &scope).unwrap().post_process_prompt_order;
                    for entry in order.iter_mut().filter(|entry| entry.id == id) {
                        entry.active = !entry.active;
                    }
                    layers::set_value(s, &scope, ORDER, value(order))
                });
            }
            4 => {
                self.both(format!("add prompt {nr}"), |s| {
                    prompt_library::add(s, &format!("New {nr}"), "New.", nr as i64).map(|_| ())
                });
            }
            5 if is_profile => {
                let done = self.both(format!("{layer} takes the defaults' prompts"), |s| {
                    layers::reset_values(s, layer, &[ORDER.to_string()])
                });
                assert!(done);
                self.orders(|orders| {
                    let defaults = orders.defaults.clone();
                    orders.profiles.insert(layer.to_string(), defaults);
                });
            }
            6 if is_profile => {
                let settings = self.settings();
                let done = self.both(format!("the defaults take {layer}'s prompts"), |s| {
                    layers::adopt_as_default(s, layer, ORDER)
                });
                assert!(done);
                let follow = settings.profiles.iter().filter(|p| !p.own.contains(ORDER));
                let follow: Vec<String> = follow.map(|p| p.id.clone()).collect();
                self.orders(|orders| {
                    let taken = orders.profiles[layer].clone();
                    for id in &follow {
                        orders.profiles.insert(id.clone(), taken.clone());
                    }
                    orders.defaults = taken;
                });
            }
            7 => {
                self.both(format!("a value in {layer}"), |s| {
                    let on = values_of(s, &scope).unwrap().translate_to_english;
                    layers::set_value(s, &scope, "translate_to_english", json!(!on))
                });
            }
            8 if is_profile && !lists_gone && self.workflow_pending().is_none() => {
                let done = self.both(format!("{layer} follows in everything"), |s| {
                    layers::reset_profile(s, layer)
                });
                if done {
                    self.orders(|orders| {
                        let defaults = orders.defaults.clone();
                        orders.profiles.insert(layer.to_string(), defaults);
                    });
                }
            }
            _ => {}
        }
    }

    fn step(&mut self, random: &mut Random, nr: usize) {
        match random.below(12) {
            0..=3 => self.other(random, nr),
            4 | 5 => {
                let library = self.settings().post_process_prompts;
                let id = library[random.below(library.len())].id.clone();
                if random.below(3) == 0 {
                    self.update_prompt(&id, nr);
                } else {
                    self.delete_prompt(&id);
                }
            }
            6 | 7 => {
                let layer = random.of(&LAYERS);
                self.delete_word_list(random, layer);
            }
            8 | 9 => self.change_workflow(random, nr),
            _ if !self.pending.is_empty() => self.undo(random),
            _ => {}
        }
    }

    fn differs(&self) -> Vec<String> {
        let mut want = held(&self.never);
        let got = held(&self.undoes);
        // The page's undo of a change in a profile may leave what its lists
        // make noted as changed there.
        for (id, want) in &mut want {
            let is = &got[id];
            if self.touched.contains(&id.as_str()) && same(&want.workflow, &is.workflow) {
                want.lossless = is.lossless;
            }
        }
        let mut found = difference(&want, &got);
        for (id, want) in &want {
            for (name, value) in want.rest["values"].as_object().unwrap() {
                let is = &got[id].rest["values"][name];
                if is != value && name != SWITCH {
                    found.push(format!("{id} {name}:\n  got {is}\n want {value}"));
                }
            }
        }
        let (got, want) = (everything_else(&self.undoes), everything_else(&self.never));
        for (name, value) in want.as_object().unwrap() {
            if &got[name] != value {
                found.push(format!("{name}:\n  got {}\n want {value}", got[name]));
            }
        }
        found
    }
}

fn sequence(seed: u64, steps: usize) -> (Two, Vec<String>) {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let mut two = Two::new();
    for nr in 0..steps {
        two.step(&mut random, nr);
    }
    while !two.pending.is_empty() {
        two.undo(&mut random);
    }
    let found = two.differs();
    (two, found)
}

fn sequences(seeds: std::ops::Range<u64>, steps: usize) -> [usize; 5] {
    let mut undone = [0; 5];
    let mut wrong = Vec::new();
    let all = seeds.end - seeds.start;
    std::thread::scope(|scope| {
        let part = |first: usize| {
            let seeds = seeds.clone().skip(first).step_by(4);
            scope.spawn(move || seeds.map(|seed| (seed, sequence(seed, steps))).collect())
        };
        for part in [0, 1, 2, 3].map(part) {
            let part: Vec<(u64, (Two, Vec<String>))> = part.join().unwrap();
            for (seed, (two, found)) in part {
                (0..5).for_each(|kind| undone[kind] += two.undone[kind]);
                if !found.is_empty() {
                    wrong.push((two.said.len(), seed, two.said, found));
                }
            }
        }
    });
    wrong.sort_by_key(|one| one.0);
    let shown = &wrong[..wrong.len().min(4)];
    assert!(
        wrong.is_empty(),
        "{} of {all} differ: {shown:#?}",
        wrong.len()
    );
    undone
}

#[test]
fn whatever_is_taken_back_in_whatever_order_is_as_if_it_had_never_been_done() {
    let undone = sequences(1..5, 14);
    assert!(undone[..4].iter().all(|undone| *undone > 0), "{undone:?}");
}

/// The same for longer, by hand: `cargo test … -- --ignored`.
#[test]
#[ignore = "takes minutes"]
fn whatever_is_taken_back_in_whatever_order_for_long() {
    let undone = sequences(1000..1200, 30);
    println!("{undone:?} undone");
    assert!(undone.iter().all(|undone| *undone > 0), "{undone:?}");
}

/// What of a layer its page says: when it post-processes, and whether what
/// runs is what its lists make by that choice.
fn as_chosen(memory: &MemoryFile, scope: &Scope) -> (PostProcessMode, bool) {
    let settings = crate::settings::load(memory);
    let values = values_of(&settings, scope).unwrap();
    let made = crate::workflow::from_lists(
        &values,
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    let runs = same(
        &workflow_in(memory, scope),
        &crate::workflow::stored::stored_form(&made.workflow, "", true),
    );
    (values.post_process_mode, runs)
}

/// The change of `scope`'s choice to `mode`, which replaces no workflow a
/// person changed: the window asks nothing and has no "Undo" for it.
fn choose_without_a_question(memory: &MemoryFile, scope: &Scope, mode: &str) {
    let change = PlannedChange::SetValue {
        scope: scope.clone(),
        field: "post_process_mode".to_string(),
        value: json!(mode),
    };
    assert_eq!(made(memory, change), Ok(None));
}

/// What is wrong where `undo` of a change in `scope` comes after another
/// choice: it is turned down, and what the page shows goes on.
fn turned_down_after_a_choice(memory: &MemoryFile, scope: &Scope, undo: &Value) -> Vec<String> {
    let (chosen, before) = (as_chosen(memory, scope), held(memory));
    let done = undone(memory, scope, undo);
    let mut wrong = difference(&before, &held(memory));
    if done != Err(CHANGED_SINCE.to_string()) {
        wrong.push(format!("{done:?}"));
    }
    if !chosen.1 || as_chosen(memory, scope) != chosen {
        wrong.push(format!("{chosen:?}, then {:?}", as_chosen(memory, scope)));
    }
    wrong
}

#[test]
fn undoing_a_key_s_new_name_is_turned_down_after_another_choice() {
    let mut wrong = Vec::new();
    for (layer, before, since) in [
        (DEFAULT_PROFILE_ID, "with_instruction_key", "always"),
        (PROFILE, "always", "with_instruction_key"),
        (OTHER, "always", "never"),
    ] {
        let scope = scope_of(layer);
        let memory = stored();
        choose_without_a_question(&memory, &scope, before);
        let undo = edited(&memory, &scope, renamed("f6", "f9")).undo.unwrap();
        choose_without_a_question(&memory, &scope, since);
        for one in turned_down_after_a_choice(&memory, &scope, &undo) {
            wrong.push(format!("{layer}, {before}, then {since}: {one}"));
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
}

#[test]
fn undoing_a_state_brought_back_is_turned_down_after_another_choice() {
    let mut wrong = Vec::new();
    for (layer, before, since) in [
        (DEFAULT_PROFILE_ID, "with_instruction_key", "always"),
        (OTHER, "always", "never"),
    ] {
        let scope = scope_of(layer);
        let memory = stored();
        choose_without_a_question(&memory, &scope, before);
        hold_ms(&memory, &scope, 600);
        let undo = brought_back(&memory, &scope).unwrap();
        choose_without_a_question(&memory, &scope, since);
        for one in turned_down_after_a_choice(&memory, &scope, &undo) {
            wrong.push(format!("{layer}, {before}, then {since}: {one}"));
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
}
