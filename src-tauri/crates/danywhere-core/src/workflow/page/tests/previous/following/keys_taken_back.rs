//! A key renamed on the page and taken back. What counts is the workflow: at
//! every step, and after the next start of the app, the keys registered and
//! what each of them does are those the page shows, in every layer, and a
//! renamed key does what the old one did. The lists name the new key too
//! wherever they can; where they can't, they stay at the last state they
//! could say. What was there before the change is there again after its undo,
//! or once the state before it is brought back.

use std::collections::{BTreeMap, BTreeSet};

use super::sequences::Random;
use super::undone_in_defaults::{made, scope_of, undone};
use super::*;
use crate::settings::AppSettings;
use crate::start_keys::bindings_to_register;
use crate::workflow::model::{On, Workflow, OTHER_KEY};
use crate::workflow::registration::registered_now;
use crate::workflow::states::has_states;
use crate::workflow::stored::LISTS;
use crate::workflow::templates::Template;
use crate::workflow::view::view;
use crate::workflow::{KeptWorkflows, REST};

const IDS: [&str; 2] = [DEFAULT_PROFILE_ID, PROFILE];

/// The defaults, a profile that follows them, or one with keys of its own:
/// the layer whose lists hold the keys, and the one whose page is changed.
const LAYERS: [(&str, &str); 3] = [
    (DEFAULT_PROFILE_ID, DEFAULT_PROFILE_ID),
    (DEFAULT_PROFILE_ID, PROFILE),
    (PROFILE, PROFILE),
];
/// The lists one key stands in, in the order they take it.
type Lists = &'static [&'static str];
/// On Linux a start shortcut needs an end on its key, an instruction shortcut
/// a start or hold shortcut on its.
const ON_A_KEY: [Lists; 7] = [
    &["start_keys"],
    &["hold_keys"],
    &["end_keys"],
    &["instruction_keys"],
    &["end_keys", "start_keys"],
    &["hold_keys", "instruction_keys"],
    &["end_keys", "start_keys", "hold_keys"],
];
/// Before F6 and F7 in the order the lists number their keys, and after.
const NEW: [&str; 4] = ["f1", "f10", "alt+d", "shift+f12"];

/// "Post Processing" of the defaults; under "Never" no instruction shortcut
/// counts.
fn choose(memory: &MemoryFile, mode: &str) {
    crate::settings::update(memory, |settings| {
        let set = crate::profile_layers::set_value;
        set(settings, &Scope::Defaults, "post_process_mode", json!(mode))
    })
    .unwrap();
}

/// `keys` as entry `nr` more of `list` in layer `id`, each with a text of its
/// own at the end, so that one key's end is told from another's.
fn add(memory: &MemoryFile, id: &str, list: &str, nr: usize, keys: &str) -> Result<(), String> {
    crate::settings::update(memory, |settings| {
        let values = json!(values_of(settings, &scope_of(id)).unwrap());
        let mut new = match list {
            "start_keys" => json!({}),
            _ => values["end_keys"][0].clone(),
        };
        new["id"] = json!(format!("{list}_17953079300{nr:02}"));
        new["shortcut"] = json!(keys);
        if list != "start_keys" {
            new["name"] = json!("");
            new["append_text"] = json!(format!("-{nr}-"));
        }
        let mut now = values[list].clone();
        now.as_array_mut().unwrap().push(new);
        crate::profile_layers::set_value(settings, &scope_of(id), list, now)
    })
    .map(|_| ())
}

/// `keys` more in each of `lists` of layer `id`; `false` where this system
/// doesn't take it there.
fn on_a_key(memory: &MemoryFile, id: &str, lists: &[&str], nr: usize, keys: &str) -> bool {
    lists
        .iter()
        .all(|list| add(memory, id, list, nr, keys).is_ok())
}

/// F6, F7 and so on, `count` of them, each in `lists` of layer `id`, where
/// every list counts; `None` where this system doesn't take them there.
fn with_more(id: &str, lists: &[&str], count: usize) -> Option<MemoryFile> {
    let memory = with_profile();
    choose(&memory, "always");
    let mut keys = (0..count).map(|nr| (nr, format!("f{}", 6 + nr)));
    let taken = keys.all(|(nr, keys)| on_a_key(&memory, id, lists, nr, &keys));
    let linux = platform() == KeyPlatform::Linux;
    assert!(taken || linux, "{lists:?} refused");
    taken.then_some(memory)
}

fn rename(id: &str, from: &str, to: &str) -> PlannedChange {
    PlannedChange::EditWorkflow {
        scope: scope_of(id),
        edit: renamed(from, to),
    }
}

fn hold_time(id: &str, ms: u64) -> PlannedChange {
    PlannedChange::EditWorkflow {
        scope: scope_of(id),
        edit: json!({ "op": "set_hold_ms", "ms": ms }),
    }
}

/// Each key pressed at rest (`true`) or during a recording, with the steps it
/// takes there.
type Presses = BTreeSet<(bool, String, String)>;

fn presses(of: impl Iterator<Item = (u32, Option<String>, Value)>) -> Presses {
    of.filter_map(|(from, keys, steps)| Some((from == REST, keys?, steps.to_string())))
        .filter(|(_, keys, _)| keys != OTHER_KEY)
        .collect()
}

/// The keys of `list` that count: under "Never" no instruction shortcut does.
fn counts(values: &Value, list: &str) -> bool {
    list != "instruction_keys" || values["post_process_mode"] != json!("never")
}

/// A layer as its page shows it, and its lists.
struct Layer {
    /// Whether it has a workflow of its own; else it is the defaults'.
    own: bool,
    lists: Vec<Value>,
    pressed: BTreeSet<String>,
    presses: Presses,
    runs: bool,
    /// Whether its lists make another workflow: they stay at the last state
    /// they could say then.
    beside: bool,
    workflow: Value,
}

fn layer(settings: &AppSettings, id: &str) -> Layer {
    let scope = scope_of(id);
    let lists = values_of(settings, &scope).unwrap();
    let values = json!(lists);
    let (hold_ms, library) = (settings.hold_threshold_ms, settings.keyboard_implementation);
    let made = crate::workflow::from_lists(&lists, hold_ms, platform(), library);
    let page = editing(settings, &scope, platform()).unwrap();
    let profile = settings.profiles.iter().find(|profile| profile.id == id);
    let exits = page.exits.iter().filter(|exit| exit.on != "command");
    let pressed = exits.filter_map(|exit| exit.keys.clone());
    let press = page.exits.iter().filter(|exit| exit.on == "press");
    Layer {
        own: profile.is_none_or(|profile| profile.own.contains("workflow")),
        lists: LISTS.iter().map(|list| values[*list].clone()).collect(),
        pressed: pressed.filter(|keys| keys != OTHER_KEY).collect(),
        presses: presses(press.map(|exit| (exit.from, exit.keys.clone(), exit.steps.clone()))),
        runs: page.runs,
        beside: !same(&json!(made.workflow), &values["workflow"]),
        workflow: values["workflow"].clone(),
    }
}

/// Everything of the settings, and each layer as it is seen.
struct Seen {
    state: Value,
    layers: [Layer; 2],
}

fn seen(memory: &MemoryFile) -> Seen {
    let settings = crate::settings::load(memory);
    Seen {
        layers: IDS.map(|id| layer(&settings, id)),
        state: json!(settings),
    }
}

/// The key of a combination that isn't a modifier.
fn main_key(keys: &str) -> &str {
    keys.rsplit('+').next().unwrap()
}

/// The presses of layer `id`'s page in the circles `kept` leads to, but for boxes
/// that say they don't run: on Linux an end on a key that starts nothing.
fn running_presses(settings: &AppSettings, id: &str, kept: &Workflow) -> Presses {
    let mut come_to = BTreeSet::from([REST]);
    loop {
        let on = kept
            .exits
            .iter()
            .filter(|exit| come_to.contains(&exit.from));
        let on: BTreeSet<u32> = on.map(|exit| exit.to).collect();
        if on.is_subset(&come_to) {
            break;
        }
        come_to.extend(on);
    }
    let scope = scope_of(id);
    let view = view(settings, &scope, platform(), false).unwrap();
    let stopped: BTreeSet<&String> = view.not_running.iter().map(|one| &one.id).collect();
    let page = editing(settings, &scope, platform()).unwrap();
    let press = page.exits.iter().filter(|exit| exit.on == "press");
    let press = press.filter(|exit| !stopped.contains(&exit.id) && come_to.contains(&exit.from));
    presses(press.map(|exit| (exit.from, exit.keys.clone(), exit.steps.clone())))
}

/// What the app takes up with layer `id` in use, where that is something
/// else than its `page` shows: the workflow it runs, the keys registered at
/// rest and those registered during a recording.
fn counts_otherwise(settings: &AppSettings, id: &str, page: &Layer) -> Vec<String> {
    let mut now = settings.clone();
    crate::profiles::switch_to(&mut now, id, false).unwrap();
    let library = now.keyboard_implementation;
    let kept = KeptWorkflows::default().of(&now, platform(), library);
    if kept.runs != page.runs {
        return vec![format!("runs {}, page {}", kept.runs, page.runs)];
    }
    // The lists' keys count beside a workflow with an error.
    if !kept.runs {
        return Vec::new();
    }
    let mut wrong = Vec::new();
    let exits = kept.made.workflow.exits.iter();
    let press = exits.filter(|exit| exit.on == On::Press);
    let runs = presses(press.map(|exit| (exit.from, exit.keys.clone(), json!(exit.steps))));
    let shown_to_run = running_presses(settings, id, &kept.made.workflow);
    // What nothing leads to any more is in nobody's way.
    if !shown_to_run.is_subset(&runs) || !runs.is_subset(&page.presses) {
        wrong.push(format!("runs {runs:?}, page {shown_to_run:?}"));
    }
    for recording in [false, true] {
        let starting = bindings_to_register(&now.start_keys, &now.hold_keys);
        let platform = platform();
        let registered = registered_now(starting, &now, recording, REST, platform, library, &kept);
        let registered = registered.into_values();
        let registered: BTreeSet<_> = registered.map(|one| one.current_binding).collect();
        // On Linux a recording registers no key more, but the ends and the cuts
        // of a workflow with states of its own (`registration::has_states`).
        let linux = platform == KeyPlatform::Linux;
        let shown_with = |all: bool| -> BTreeSet<_> {
            let shown = shown_to_run.iter().filter(|(rest, ..)| all || *rest);
            shown.map(|(_, keys, _)| keys.clone()).collect()
        };
        let shown = shown_with(recording && !linux);
        let more = shown_with(recording && (!linux || has_states(&kept.made.workflow)));
        // An instruction key is registered with a held key's modifiers too.
        let known = |keys: &String| more.iter().any(|one| main_key(one) == main_key(keys));
        if !shown.is_subset(&registered) || !registered.iter().all(known) {
            wrong.push(format!(
                "recording {recording}: registered {registered:?}, page {shown:?}"
            ));
        }
    }
    wrong
}

/// Keys renamed on the page, the old and the new one, in turn.
type Renames = Vec<(String, String)>;

/// Whether the lists of layer `id`, each key that counts renamed as in
/// `since` and all of them set together, are taken and make its workflow.
fn lists_say(memory: &MemoryFile, id: &str, since: &Renames) -> bool {
    let mut settings = crate::settings::load(memory);
    let values = json!(values_of(&settings, &scope_of(id)).unwrap());
    let mut changes = Vec::new();
    for list in LISTS.into_iter().filter(|list| counts(&values, list)) {
        let mut entries = values[list].clone();
        for entry in entries.as_array_mut().unwrap() {
            for (from, to) in since {
                if entry["shortcut"] == json!(from) {
                    entry["shortcut"] = json!(to);
                }
            }
        }
        if entries != values[list] {
            changes.push((list, entries));
        }
    }
    let set = match id == DEFAULT_PROFILE_ID {
        true => crate::profile_layers::set_default_values(&mut settings, &changes),
        false => crate::profile_layers::set_profile_values(&mut settings, id, &changes),
    };
    let (hold_ms, library) = (settings.hold_threshold_ms, settings.keyboard_implementation);
    let lists = values_of(&settings, &scope_of(id)).unwrap();
    let made = crate::workflow::from_lists(&lists, hold_ms, platform(), library);
    set.is_ok() && same(&json!(made.workflow), &values["workflow"])
}

/// The layer, by its place in [`IDS`], and the two keys of a renamed one.
fn rename_of(planned: &PlannedChange) -> Option<(usize, String, String)> {
    let PlannedChange::EditWorkflow { scope, edit } = planned else {
        return None;
    };
    let key = |name: &str| edit[name].as_str().map(str::to_string);
    Some((
        usize::from(*scope != Scope::Defaults),
        key("from")?,
        key("to")?,
    ))
}

impl Seen {
    /// Where a key does something else than in `before`, after `from` was
    /// renamed `to` in layer `nr`, whose lists called it `listed` until then.
    fn does_otherwise(
        &self,
        before: &Seen,
        nr: usize,
        (listed, from, to): (&str, &str, &str),
    ) -> Vec<String> {
        // A tap of a hold key hands the key itself to the application.
        let passed = |keys: &str| json!({ "do": "pass_key", "key": keys }).to_string();
        let renamed = |presses: &Presses, from: &str| -> Presses {
            let one = |(rest, keys, steps): &(bool, String, String)| {
                let keys = if keys == from { to } else { keys.as_str() };
                let steps = steps.replace(&passed(from), &passed(to));
                (*rest, keys.to_string(), steps)
            };
            presses.iter().map(one).collect()
        };
        let mut wrong = Vec::new();
        for (at, id) in IDS.into_iter().enumerate() {
            let (was, is) = (&before.layers[at], &self.layers[at].presses);
            let along = *is == renamed(&was.presses, from);
            let right = match (at == nr, nr) {
                (true, _) => along,
                (false, 1) => *is == was.presses,
                // A profile's own workflow goes along or stays; which of two
                // ends counts on a key it had already isn't asked here.
                _ => {
                    let by_lists = *is == renamed(&was.presses, listed);
                    along || by_lists || *is == was.presses || was.pressed.contains(to)
                }
            };
            if !right {
                wrong.push(format!("{id}: did {:?}, does {is:?}", was.presses));
            }
        }
        wrong
    }

    /// Whether all is as in `before`; where a workflow was beside its lists,
    /// which may have come nearer to it since, what the layers run.
    fn is(&self, before: &Seen) -> bool {
        let beside = before.layers.iter().any(|layer| layer.beside);
        let mut layers = self.layers.iter().zip(&before.layers);
        self.state == before.state
            || (beside && layers.all(|(now, then)| same(&now.workflow, &then.workflow)))
    }
}

/// Rows of changes made and taken back: every one of them, or, since that
/// takes minutes, one in `every`.
struct Rows {
    every: usize,
    /// How many were left out since the last one.
    nr: usize,
    /// The settings a row begins with, by the layer, the lists and how many
    /// keys.
    starts: BTreeMap<(&'static str, Lists, usize), Option<MemoryFile>>,
    /// How many changes were made and taken back, or refused.
    taken_back: usize,
    refused: usize,
    /// How often the lists couldn't say a change.
    behind: usize,
    wrong: Vec<String>,
}

impl Rows {
    fn one_in(every: usize) -> Self {
        Self {
            every,
            nr: 0,
            starts: BTreeMap::new(),
            taken_back: 0,
            refused: 0,
            behind: 0,
            wrong: Vec::new(),
        }
    }

    /// [`with_more`] for the next row; `None` where it isn't one of these.
    fn start(&mut self, holds: &'static str, lists: Lists, count: usize) -> Option<MemoryFile> {
        self.nr += 1;
        if self.nr < self.every {
            return None;
        }
        self.nr = 0;
        let start = self.starts.entry((holds, lists, count));
        let start = start.or_insert_with(|| with_more(holds, lists, count));
        start.as_ref().map(copy_of)
    }

    /// What is seen now, noting where the next start of the app has another
    /// state, or takes up something else than the page shows.
    fn after_a_start(&mut self, memory: &MemoryFile, what: &str) -> Seen {
        let now = seen(memory);
        let next = restarted(memory);
        if state_of(&next) != now.state {
            self.wrong
                .push(format!("{what}: another state after the next start"));
        }
        let settings = crate::settings::load(&next);
        for (id, page) in IDS.into_iter().zip(&now.layers) {
            let found = counts_otherwise(&settings, id, page).into_iter();
            self.wrong
                .extend(found.map(|one| format!("{what}: {id} {one}")));
        }
        now
    }

    /// Notes where lists that could name the keys of the workflow don't, by
    /// the keys renamed `since` they last did, and where those of layer `nr`,
    /// where a key was renamed, are neither that nor as `before`.
    fn lists_follow(
        &mut self,
        memory: &MemoryFile,
        (before, now): (&Seen, &Seen),
        (nr, since): (Option<usize>, &mut [Renames; 2]),
        what: &str,
    ) {
        for (at, id) in IDS.into_iter().enumerate() {
            let layer = &now.layers[at];
            if !layer.own {
                continue;
            }
            if !layer.beside {
                since[at].clear();
                continue;
            }
            self.behind += 1;
            let wrong = if lists_say(memory, id, &since[at]) {
                "could name"
            } else if nr == Some(at) && layer.lists != before.layers[at].lists {
                "changed and don't name"
            } else {
                continue;
            };
            let (keys, lists) = (&layer.pressed, &layer.lists);
            self.wrong
                .push(format!("{what}: {id}: lists {wrong} {keys:?}: {lists:?}"));
        }
    }

    /// Makes the changes of `row` in turn, then takes them back, the last
    /// first.
    fn there_and_back(&mut self, memory: &MemoryFile, row: &[PlannedChange], what: &str) {
        let mut undos = Vec::new();
        let mut now = seen(memory);
        let mut since: [Renames; 2] = Default::default();
        for (nr, planned) in row.iter().enumerate() {
            let scope = match planned {
                PlannedChange::EditWorkflow { scope, .. }
                | PlannedChange::ApplyTemplate { scope, .. } => scope.clone(),
                _ => unreachable!(),
            };
            match made(memory, planned.clone()) {
                Ok(Some(undo)) => {
                    let what = format!("{what}, change {nr}");
                    let next = self.after_a_start(memory, &what);
                    if let Some((at, from, to)) = rename_of(planned) {
                        // A profile without its own had the defaults'.
                        if !now.layers[at].own {
                            since[at] = since[0].clone();
                        }
                        let earlier = since[at].iter().rev();
                        let listed = earlier.fold(from.clone(), |keys, (old, new)| {
                            if *new == keys {
                                old.clone()
                            } else {
                                keys
                            }
                        });
                        let found = next.does_otherwise(&now, at, (&listed, &from, &to));
                        self.wrong
                            .extend(found.into_iter().map(|one| format!("{what}: {one}")));
                        since[at].push((from, to));
                    }
                    let at = rename_of(planned).map(|(at, ..)| at);
                    self.lists_follow(memory, (&now, &next), (at, &mut since), &what);
                    undos.push((nr, scope, std::mem::replace(&mut now, next), undo));
                }
                // The name the key has already, or one that is refused.
                Ok(None) | Err(_) => {
                    assert!(state_of(memory) == now.state, "{what}: changed {nr}");
                    self.refused += 1;
                }
            }
        }
        while let Some((nr, scope, before, undo)) = undos.pop() {
            let what = format!("{what}, undo {nr}");
            if let Err(code) = undone(memory, &scope, &undo) {
                self.wrong.push(format!("{what}: refused, {code}"));
                break;
            }
            self.taken_back += 1;
            let now = self.after_a_start(memory, &what);
            if !now.is(&before) {
                let layers = before.layers.iter().zip(&now.layers);
                let other = layers.map(|(was, is)| {
                    let lost = was.presses.difference(&is.presses).collect::<Vec<_>>();
                    let new = is.presses.difference(&was.presses).collect::<Vec<_>>();
                    format!("lost {lost:?}, new {new:?}")
                });
                let other: Vec<_> = other.collect();
                self.wrong.push(format!("{what}: not as before: {other:?}"));
            }
        }
    }

    /// Fails where something was wrong, or where nothing was tried.
    fn done(self) {
        let (count, tried) = (self.wrong.len(), self.taken_back);
        let undos = self.wrong.iter().filter(|one| one.contains(", undo "));
        let undos = undos.count();
        let some = &self.wrong[..count.min(12)];
        assert!(
            count == 0,
            "{count} wrong, {undos} of them after an undo, in {tried} taken back: {some:#?}"
        );
        assert!(tried + self.refused > 0, "nothing tried");
    }
}

/// One key renamed, beside none, one or two others.
fn one_key(rows: &mut Rows) {
    for (holds, id) in LAYERS {
        for lists in ON_A_KEY {
            for (count, from) in [(1, 6), (2, 6), (2, 7), (3, 7)] {
                for to in NEW {
                    let Some(memory) = rows.start(holds, lists, count) else {
                        continue;
                    };
                    let from = format!("f{from}");
                    let what = format!("{count} {lists:?} of {holds}, {id}: {from} to {to}");
                    rows.there_and_back(&memory, &[rename(id, &from, to)], &what);
                }
            }
        }
    }
}

/// Several renamed one after the other.
fn several_keys(rows: &mut Rows) {
    let renames: [&[(&str, &str)]; 6] = [
        // One key twice, two keys, and each past the other.
        &[("f6", "f10"), ("f10", "f1")],
        &[("f6", "f10"), ("f7", "f1")],
        &[("f7", "f10"), ("f8", "f5"), ("f6", "f9")],
        // Two keys change places, over a third.
        &[("f6", "f10"), ("f7", "f6"), ("f10", "f7")],
        &[("f8", "alt+d"), ("f6", "f8"), ("alt+d", "f6")],
        // Three change places.
        &[("f6", "f1"), ("f7", "f6"), ("f8", "f7"), ("f1", "f8")],
    ];
    for (holds, id) in LAYERS {
        for lists in ON_A_KEY {
            for row in renames {
                let Some(memory) = rows.start(holds, lists, 3) else {
                    continue;
                };
                let what = format!("{lists:?} of {holds}, {id}: {row:?}");
                let row: Vec<_> = row.iter().map(|(from, to)| rename(id, from, to)).collect();
                rows.there_and_back(&memory, &row, &what);
            }
        }
    }
}

/// While the workflow has what no list says, a hold time of its own, the
/// lists stay as they are; once that is gone they take all its keys at once,
/// also where two changed places from one list to another.
fn from_list_to_list(rows: &mut Rows) {
    for (holds, id) in LAYERS {
        for lists in ON_A_KEY {
            for others in ON_A_KEY {
                let Some(memory) = rows.start(holds, lists, 1) else {
                    continue;
                };
                if !on_a_key(&memory, holds, others, 9, "f9") {
                    continue;
                }
                let theirs = crate::settings::load(&memory).hold_threshold_ms;
                let row = [
                    hold_time(id, 600),
                    rename(id, "f6", "f10"),
                    rename(id, "f9", "f6"),
                    rename(id, "f10", "f9"),
                    hold_time(id, theirs),
                ];
                let what = format!("{lists:?} and {others:?} of {holds}, {id}");
                rows.there_and_back(&memory, &row, &what);
            }
        }
    }
}

/// A hold time or a template after the renamed key.
fn before_another_change(rows: &mut Rows) {
    for (holds, id) in LAYERS {
        for lists in ON_A_KEY {
            for from in ["f6", "f7"] {
                let template = PlannedChange::ApplyTemplate {
                    scope: scope_of(id),
                    template: Template::SeparateKeys,
                };
                for (then, change) in [("hold time", hold_time(id, 600)), ("template", template)] {
                    let Some(memory) = rows.start(holds, lists, 2) else {
                        continue;
                    };
                    let what = format!("{lists:?} of {holds}, {id}: {from}, then {then}");
                    rows.there_and_back(&memory, &[rename(id, from, "f10"), change], &what);
                }
            }
        }
    }
}

/// "Previous State" after the last renamed key, by the next start of the
/// app, and what it replaced with its undo.
fn brought_back_after_a_start(rows: &mut Rows) {
    let renames: [&[(&str, &str)]; 4] = [
        &[("f6", "f10")],
        &[("f7", "f1")],
        &[("f6", "f10"), ("f7", "f1")],
        &[("f6", "f10"), ("f7", "f6"), ("f10", "f7")],
    ];
    for (holds, id) in LAYERS {
        for lists in ON_A_KEY {
            for row in renames {
                let Some(memory) = rows.start(holds, lists, 2) else {
                    continue;
                };
                let what = format!("{lists:?} of {holds}, {id}: {row:?}");
                let (mut before, mut now) = (None, state_of(&memory));
                for (from, to) in row {
                    if made(&memory, rename(id, from, to)).is_ok() {
                        before = Some(std::mem::replace(&mut now, state_of(&memory)));
                    }
                }
                // Linux refuses an end on a key of its own.
                let Some(before) = before else {
                    rows.refused += 1;
                    continue;
                };
                let memory = restarted(&memory);
                let undo = brought_back(&memory, &scope_of(id));
                let undo = undo.unwrap_or_else(|code| panic!("{what}: {code}"));
                let what = format!("{what}, brought back");
                let back = rows.after_a_start(&memory, &what);
                if back.state != before {
                    rows.wrong.push(format!("{what}: not as before"));
                }
                undone(&memory, &scope_of(id), &undo).unwrap();
                let what = format!("{what}, undo of it");
                if rows.after_a_start(&memory, &what).state != now {
                    rows.wrong.push(format!("{what}: not as before"));
                }
                rows.taken_back += 1;
            }
        }
    }
}

/// Random rows of renamed keys: every list, both layers, new names and ones
/// there are, and now and then a hold time the lists don't say, or theirs
/// again.
fn at_random(rows: &mut Rows, seeds: std::ops::Range<u64>) {
    let layers = [(DEFAULT_PROFILE_ID, 0), (PROFILE, 1)];
    let pool = [
        "f1", "f2", "f3", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "alt+d", "ctrl+f3",
    ];
    for seed in seeds {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let Some(memory) = rows.start(DEFAULT_PROFILE_ID, &["end_keys"], 2) else {
            continue;
        };
        choose(&memory, random.of(&["always", "never"]));
        for nr in 10..10 + random.below(6) {
            let ((id, _), lists) = (random.of(&layers), random.of(&ON_A_KEY));
            on_a_key(&memory, id, lists, nr, random.of(&pool));
        }
        let theirs = crate::settings::load(&memory).hold_threshold_ms;
        let start = seen(&memory);
        assert!(
            start.layers.iter().all(|layer| !layer.beside),
            "seed {seed}"
        );
        let mut row = Vec::new();
        for _ in 0..2 + random.below(5) {
            let (id, layer) = random.of(&layers);
            if random.below(4) == 0 {
                row.push(hold_time(id, random.of(&[600, theirs])));
                continue;
            }
            let keys = start.layers[layer].pressed.iter();
            let keys: Vec<&str> = keys.map(String::as_str).collect();
            row.push(rename(id, random.of(&keys), random.of(&pool)));
        }
        rows.there_and_back(&memory, &row, &format!("seed {seed}"));
    }
}

fn some_of(every: usize, tried: fn(&mut Rows)) {
    let mut rows = Rows::one_in(every);
    tried(&mut rows);
    rows.done();
}

#[test]
fn a_renamed_key_taken_back_is_the_old_one_in_the_lists_too() {
    some_of(23, one_key);
}

#[test]
fn a_row_of_renamed_keys_goes_back_step_by_step() {
    some_of(17, several_keys);
}

#[test]
fn keys_that_changed_places_between_lists_stand_in_them_once_they_say_all_again() {
    some_of(23, from_list_to_list);
}

#[test]
fn a_renamed_key_before_a_hold_time_or_a_template_comes_back() {
    some_of(11, before_another_change);
}

#[test]
fn the_state_before_a_renamed_key_is_brought_back_with_its_lists() {
    some_of(11, brought_back_after_a_start);
}

#[test]
fn random_rows_of_renamed_keys_go_back_step_by_step() {
    some_of(1, |rows| at_random(rows, 1..9));
}

/// The new name of an end is an instruction shortcut already, one of the
/// profile's own, or one that doesn't count under "Never": the workflow has
/// it, the lists refuse it. On Linux an end and an instruction shortcut need
/// a key that does something at rest too, so there only a profile's own is
/// left of it, beside its own hold shortcut.
#[test]
fn lists_that_can_t_name_a_renamed_key_stay_as_they_were() {
    let in_recordings: [Lists; 2] = [&["end_keys"], &["instruction_keys"]];
    let at_rest: [Lists; 2] = [
        &["end_keys", "start_keys"],
        &["hold_keys", "instruction_keys"],
    ];
    let linux = platform() == KeyPlatform::Linux;
    let mut rows = Rows::one_in(1);
    let mut tried = 0;
    for ([renamed, theirs], holds, id, mode) in [
        (in_recordings, PROFILE, DEFAULT_PROFILE_ID, "always"),
        (
            in_recordings,
            DEFAULT_PROFILE_ID,
            DEFAULT_PROFILE_ID,
            "never",
        ),
        (in_recordings, DEFAULT_PROFILE_ID, PROFILE, "never"),
        (at_rest, PROFILE, DEFAULT_PROFILE_ID, "always"),
        (at_rest, PROFILE, DEFAULT_PROFILE_ID, "never"),
    ] {
        let what = format!("{holds} has it in {theirs:?}, {id}, {mode}");
        let memory = rows.start(DEFAULT_PROFILE_ID, renamed, 2).unwrap();
        if !on_a_key(&memory, holds, theirs, 9, "f10") {
            assert!(linux && theirs == in_recordings[1], "{what}: refused");
            continue;
        }
        choose(&memory, mode);
        let mut row = vec![rename(id, "f6", "f10")];
        // The profile's lists would follow the defaults' second new name.
        if (holds, id) != (PROFILE, DEFAULT_PROFILE_ID) {
            row.push(rename(id, "f10", "f1"));
        }
        rows.there_and_back(&memory, &row, &what);
        tried += 1;
    }
    assert_eq!(tried, if linux { 2 } else { 5 });
    assert_eq!(rows.behind, tried, "the second name can be said again");
    rows.done();
}

/// All of them, for a change of how the lists follow the workflow.
#[test]
#[ignore = "takes minutes"]
fn every_row_of_renamed_keys_goes_back_step_by_step() {
    let all: [fn(&mut Rows); 8] = [
        one_key,
        several_keys,
        from_list_to_list,
        before_another_change,
        brought_back_after_a_start,
        |rows| at_random(rows, 1000..1100),
        |rows| at_random(rows, 1100..1200),
        |rows| at_random(rows, 1200..1300),
    ];
    std::thread::scope(|scope| {
        for tried in all {
            scope.spawn(move || some_of(1, tried));
        }
    });
}

/// Two keys never become one by it.
#[test]
fn a_key_renamed_to_one_there_is_is_refused() {
    let memory = with_more(DEFAULT_PROFILE_ID, &["end_keys"], 2).unwrap();
    let before = state_of(&memory);
    let settings = crate::settings::load(&memory);
    let start = &crate::profiles::default_values(&settings).start_keys[0].shortcut;
    for id in [DEFAULT_PROFILE_ID, PROFILE] {
        for (from, to) in [("f6", "f7"), ("f7", "f6"), ("f6", start)] {
            assert!(made(&memory, rename(id, from, to)).is_err(), "{from} {to}");
            assert!(state_of(&memory) == before, "{from} {to}");
        }
    }
}
