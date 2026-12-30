//! Random sequences over three profiles and the defaults, compared after
//! each step with a second description of what each layer has: its own
//! workflow with its content, or the defaults'. The description is kept by
//! rules about who a step may reach, never by the code under test.

use std::collections::{BTreeMap, BTreeSet};

use super::sequences::Random;
use super::*;
use crate::settings::AppSettings;

/// What a layer does, by what the file, the page, the registered keys and
/// the steps at the end say.
#[derive(Debug, Clone, PartialEq)]
struct Does {
    follows: bool,
    hold_ms: u32,
    /// Each key's exits with their steps, circles left out.
    exits: BTreeSet<String>,
    keys: BTreeSet<String>,
    check: bool,
}

impl Does {
    fn same_workflow(&self, other: &Self) -> bool {
        (self.hold_ms, &self.exits, &self.keys) == (other.hold_ms, &other.exits, &other.keys)
    }

    /// What it does beside `given`, the keys of the ends a step gave back or
    /// changed, and beside the check of the names where `check` says that
    /// the step gave that back: each key's exits, without the commands from
    /// outside, which end as the list's first end does.
    fn beside(&self, given: &BTreeSet<String>, check: bool) -> (u32, BTreeSet<String>) {
        let exits = self
            .exits
            .iter()
            .filter(|exit| !exit.starts_with("command "))
            .filter(|exit| !given.iter().any(|key| exit.contains(&format!("{key:?}"))))
            .map(|exit| match check {
                true => {
                    let step = r#"{"do":"check_names"}"#;
                    let exit = exit.replace(&format!(",{step}"), "");
                    exit.replace(&format!("{step},"), "").replace(step, "")
                }
                false => exit.clone(),
            });
        (self.hold_ms, exits.collect())
    }
}

fn scope(id: &str) -> Scope {
    match id {
        "default" => Scope::Defaults,
        id => Scope::Profile { id: id.to_string() },
    }
}

fn does(settings: &AppSettings, id: &str, what: &str) -> Does {
    let page = editing(settings, &scope(id), platform()).unwrap();
    assert!(page.runs, "{id} runs after {what}");
    let seen = crate::workflow::view::view(settings, &scope(id), platform(), false).unwrap();
    // What a dictation with this layer in use runs.
    let values = values_of(settings, &scope(id)).unwrap();
    let now = crate::app_profiles::with_values(settings, Some(&values));
    let library = settings.keyboard_implementation;
    let kept = crate::workflow::KeptWorkflows::new().of(&now, platform(), library);
    assert!(kept.runs);
    let of_page: BTreeSet<String> = page
        .exits
        .iter()
        .map(|exit| {
            let steps = &exit.steps;
            format!(
                "{} {:?} {:?} {steps} {}",
                exit.on, exit.keys, exit.ms, exit.pieces
            )
        })
        .collect();
    let of_run: BTreeSet<String> = kept
        .made
        .workflow
        .exits
        .iter()
        .map(|exit| {
            let steps = serde_json::to_value(&exit.steps).unwrap();
            let pieces = exit.pieces.as_ref();
            let pieces = pieces.map_or(Value::Null, |p| serde_json::to_value(p).unwrap());
            format!(
                "{} {:?} {:?} {steps} {pieces}",
                exit.on.name(),
                exit.keys,
                exit.ms
            )
        })
        .collect();
    // The page shows the boxes that don't run, too.
    let unseen: Vec<_> = of_run.difference(&of_page).collect();
    assert!(unseen.is_empty(), "{id} runs {unseen:?} after {what}");
    assert_eq!(u64::from(page.hold_ms), kept.made.workflow.hold_ms);
    let starting = crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys);
    let registered = crate::workflow::registration::registered_now(
        starting,
        &now,
        true,
        crate::workflow::REST,
        platform(),
        library,
        &kept,
    );
    let keys: BTreeSet<String> = registered
        .values()
        .map(|binding| binding.current_binding.clone())
        .collect();
    Does {
        follows: seen.follows_defaults,
        hold_ms: page.hold_ms,
        exits: of_page,
        keys,
        check: values.word_list_llm_check,
    }
}

type All = BTreeMap<String, Does>;

fn all(memory: &MemoryFile, what: &str) -> All {
    let settings = crate::settings::load(memory);
    // The file says the same as the page: a profile's own is stored, a
    // following one holds no copy.
    let file = memory.stored().unwrap();
    let mut all = All::new();
    for id in ids(&settings) {
        let does = does(&settings, &id, what);
        if id != "default" {
            let stored = file["profiles"].as_array().unwrap();
            let stored = stored
                .iter()
                .find(|profile| profile["id"] == json!(id))
                .unwrap();
            assert_eq!(
                does.follows,
                stored["values"]["workflow"].is_null(),
                "{id} {what}"
            );
            let own = stored["own"]
                .as_array()
                .unwrap()
                .contains(&json!("workflow"));
            assert_eq!(does.follows, !own, "{id} {what}");
        }
        all.insert(id, does);
    }
    for (id, one) in &all {
        if one.follows {
            assert!(
                one.same_workflow(&all["default"]),
                "{id} does as the defaults after {what}"
            );
        }
    }
    all
}

fn ids(settings: &AppSettings) -> Vec<String> {
    let profiles = settings.profiles.iter().map(|profile| profile.id.clone());
    std::iter::once("default".to_string())
        .chain(profiles)
        .collect()
}

#[derive(Debug, Default)]
struct Asked {
    replaced: Vec<String>,
    follows: Vec<String>,
}

struct Undo {
    edit: Value,
    before: Does,
    /// Nothing else was done since that reaches the layer.
    fresh: bool,
}

/// The keys of the ends that are in one of the two lists of layer `id` and
/// not in the other as they are, but for their names.
fn ends_changed(before: &AppSettings, after: &AppSettings, id: &str) -> BTreeSet<String> {
    let ends = |settings: &AppSettings| {
        let mut ends = values_of(settings, &scope(id)).unwrap().end_keys;
        ends.iter_mut().for_each(|end| end.name.clear());
        ends
    };
    let (was, is) = (ends(before), ends(after));
    let gone = was.iter().filter(|end| !is.contains(end));
    gone.chain(is.iter().filter(|end| !was.contains(end)))
        .map(|end| end.shortcut.clone())
        .collect()
}

struct Run {
    /// How many kinds of steps there are to choose from: the last ones came
    /// later, and the runs of before go on as they went.
    kinds: usize,
    now: All,
    memory: MemoryFile,
    undos: BTreeMap<String, Vec<Undo>>,
    found: BTreeMap<String, (usize, String)>,
    next_id: i64,
    counts: BTreeMap<&'static str, usize>,
}

const KEYS: [&str; 5] = ["f6", "f7", "f9", "f10", "f11"];

impl Run {
    fn note(&mut self, kind: &str, detail: String) {
        self.found.entry(kind.to_string()).or_insert((0, detail)).0 += 1;
    }

    /// The layers the window asks about before `planned`, or brings back with
    /// its undo: whose changed workflow goes, takes the change or keeps its
    /// lists, and which follow the defaults' from then on.
    fn asked(&self, planned: PlannedChange) -> Asked {
        let kept = crate::settings::kept_workflows(&self.memory);
        let asked = replaced_by(
            &crate::settings::load(&self.memory),
            kept.as_ref(),
            &[planned],
            platform(),
        );
        Asked {
            replaced: [asked.layers, asked.carried, asked.holds].concat(),
            follows: asked.follows.into_iter().map(|one| one.profile).collect(),
        }
    }

    fn step(&mut self, random: &mut Random, log: &mut Vec<String>) {
        let settings = crate::settings::load(&self.memory);
        let ids = ids(&settings);
        let id = ids[random.below(ids.len())].clone();
        let before = std::mem::take(&mut self.now);
        let mut kind: &str;
        let mut asked = Asked::default();
        let mut said = String::new();
        // Whether the step may give or take the layer's own workflow, and
        // whether it changes the lists its followers and it are made of.
        let mut lists = false;
        let mut lifecycle = false;
        let mut undone: Option<Undo> = None;
        match random.below(self.kinds) {
            0..=4 => {
                kind = "page";
                let page = editing(&settings, &scope(&id), platform()).unwrap();
                let ends: Vec<EditableExit> = page
                    .exits
                    .iter()
                    .filter(|exit| {
                        exit.on == "press"
                            && exit.from != 0
                            && rests(&page.exits, exit.to)
                            && exit.steps[0]["do"] == json!("stop_recording")
                    })
                    .cloned()
                    .collect();
                let Some(end) = ends.get(random.below(ends.len().max(1))).cloned() else {
                    self.now = before;
                    return;
                };
                let edit = match random.below(5) {
                    0 | 1 => json!({ "op": "set_hold_ms", "ms": random.of(&[300, 400, 600]) }),
                    2 => {
                        let typed = end
                            .steps
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|s| s["do"] == json!("send_key"));
                        json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps_with_key(&end.steps, !typed) })
                    }
                    3 => json!({ "op": "rename_key", "from": end.keys, "to": random.of(&KEYS) }),
                    _ => json!({ "op": "remove_exit", "exit": end.id }),
                };
                said = format!("{edit}");
                asked = self.asked(PlannedChange::EditWorkflow {
                    scope: scope(&id),
                    edit: edit.clone(),
                });
                let mut out = None;
                let result =
                    crate::settings::update_made(&self.memory, made_by(&edit), |settings| {
                        out = Some(super::edit(settings, &scope(&id), &edit, platform())?);
                        Ok(())
                    });
                match result {
                    Err(code) => {
                        said += &format!(" refused {code}");
                        kind = "refused";
                    }
                    Ok(_) => {
                        let out = out.unwrap();
                        said += &format!(" told {:?}", out.told);
                        if let Some(edit) = out.undo {
                            self.undos.entry(id.clone()).or_default().push(Undo {
                                edit,
                                before: before[&id].clone(),
                                fresh: true,
                            });
                            lists = id == "default";
                        } else {
                            kind = "unchanged";
                        }
                    }
                }
            }
            5 | 6 => {
                kind = "undo";
                if let Some(undo) = self.undos.entry(id.clone()).or_default().pop() {
                    asked = self.asked(PlannedChange::EditWorkflow {
                        scope: scope(&id),
                        edit: undo.edit.clone(),
                    });
                    lists = id == "default";
                    let edit = undo.edit.clone();
                    let result =
                        crate::settings::update_made(&self.memory, MadeBy::TakenBack, |settings| {
                            super::edit(settings, &scope(&id), &edit, platform()).map(|_| ())
                        });
                    match result {
                        Err(code) => {
                            if undo.fresh {
                                self.note("a fresh undo is refused", format!("{code} {log:#?}"));
                            }
                            kind = "refused";
                        }
                        Ok(_) => undone = Some(undo),
                    }
                } else {
                    kind = "unchanged";
                }
            }
            7..=9 => {
                kind = "list";
                lists = true;
                let ends = values_of(&settings, &scope(&id)).unwrap().end_keys;
                let end = ends[random.below(ends.len().max(1))].clone();
                let planned = match random.below(5) {
                    0 | 1 => {
                        self.next_id += 1;
                        let entry_id = format!("end_{}", self.next_id);
                        let mut new = ends[0].clone();
                        new.id = entry_id.clone();
                        new.shortcut = random.of(&KEYS).to_string();
                        PlannedChange::SetEntry {
                            scope: scope(&id),
                            field: "end_keys".into(),
                            entry_id,
                            entry: serde_json::to_value(new).unwrap(),
                        }
                    }
                    2 => PlannedChange::RemoveEntry {
                        scope: scope(&id),
                        field: "end_keys".into(),
                        entry_id: end.id,
                    },
                    3 => {
                        let mut new = end.clone();
                        new.name = format!("Name {}", random.below(3));
                        PlannedChange::SetEntry {
                            scope: scope(&id),
                            field: "end_keys".into(),
                            entry_id: end.id,
                            entry: serde_json::to_value(new).unwrap(),
                        }
                    }
                    _ if id != "default" => {
                        kind = "entry reset";
                        PlannedChange::ResetEntry {
                            id: id.clone(),
                            field: "end_keys".into(),
                            entry_id: end.id,
                        }
                    }
                    _ => PlannedChange::SetValue {
                        scope: scope(&id),
                        field: "post_process_mode".into(),
                        value: json!(random.of(&["never", "with_instruction_key"])),
                    },
                };
                said = format!("{planned:?}");
                asked = self.asked(planned.clone());
                let result = crate::settings::update(&self.memory, |settings| match planned {
                    PlannedChange::SetEntry {
                        scope,
                        field,
                        entry_id,
                        entry,
                    } => {
                        crate::profile_layers::set_entry(settings, &scope, &field, &entry_id, entry)
                    }
                    PlannedChange::RemoveEntry {
                        scope,
                        field,
                        entry_id,
                    } => crate::profile_layers::remove_entry(settings, &scope, &field, &entry_id),
                    PlannedChange::ResetEntry {
                        id,
                        field,
                        entry_id,
                    } => crate::profile_layers::reset_entry(settings, &id, &field, &entry_id),
                    PlannedChange::SetValue {
                        scope,
                        field,
                        value,
                    } => crate::profile_layers::set_value(settings, &scope, &field, value),
                    _ => unreachable!(),
                });
                if let Err(code) = result {
                    said += &format!(" refused {code}");
                    kind = "refused";
                }
            }
            10 => {
                kind = "switch";
                let value = json!(!before[&id].check);
                let planned = PlannedChange::SetValue {
                    scope: scope(&id),
                    field: "word_list_llm_check".into(),
                    value: value.clone(),
                };
                asked = self.asked(planned);
                crate::settings::update(&self.memory, |settings| {
                    crate::profile_layers::set_value(
                        settings,
                        &scope(&id),
                        "word_list_llm_check",
                        value,
                    )
                })
                .unwrap();
            }
            11 => {
                kind = "previous";
                match offered(&self.memory, &scope(&id)) {
                    Some(state) if state.blocked.is_none() => {
                        asked = self.asked(PlannedChange::RestorePrevious {
                            scope: scope(&id),
                            state: state.id,
                        });
                        lists = id == "default";
                        if let Err(code) = brought_back(&self.memory, &scope(&id)) {
                            self.note("an offered state is refused", format!("{code} {log:#?}"));
                        }
                    }
                    _ => kind = "unchanged",
                }
            }
            12 => {
                kind = "start over";
                lists = id == "default";
                asked = self.asked(PlannedChange::StartOver { scope: scope(&id) });
                started_over(&self.memory, &scope(&id));
            }
            13 => {
                kind = "lifecycle";
                lifecycle = true;
                self.next_id += 1;
                let now = 1_795_400_000_000 + self.next_id;
                let copy = ids.len() < 5;
                let mut new = None;
                crate::settings::update(&self.memory, |settings| {
                    if copy {
                        new = Some(crate::profiles::duplicate(settings, &id, "Copy", now)?.id);
                    } else if id != "default" {
                        crate::profiles::delete(settings, &id, false)?;
                    }
                    Ok(())
                })
                .unwrap();
                said = format!("new {new:?}");
                if let Some(new) = new {
                    let after = all(&self.memory, "a copy");
                    let source = &before[&id];
                    let follows = id == "default" || source.follows;
                    if after[&new].follows != follows || !after[&new].same_workflow(source) {
                        self.note(
                            "a copy isn't its source",
                            format!(
                                "source {id}: {source:#?}\ncopy {:#?}\n{log:#?} {said}",
                                after[&new]
                            ),
                        );
                    }
                } else {
                    self.undos.remove(&id);
                }
            }
            14 => {
                kind = "lifecycle";
                lifecycle = true;
                said = "in use, or renamed".to_string();
                crate::settings::update(&self.memory, |settings| {
                    if id != "default" && random.below(2) == 0 {
                        crate::profiles::rename(settings, &id, "Other name")?;
                    }
                    crate::profiles::switch_to(settings, &id, false).map(|_| ())
                })
                .unwrap();
            }
            15 => {
                kind = "lifecycle";
                lifecycle = true;
                said = "restart".to_string();
                self.memory = restarted(&self.memory);
            }
            _ if id == "default" => kind = "unchanged",
            _ => {
                kind = "give back";
                let fields = match random.below(3) {
                    0 => vec!["end_keys".to_string()],
                    1 => vec!["word_list_llm_check".to_string()],
                    _ => vec!["end_keys".to_string(), "word_list_llm_check".to_string()],
                };
                said = format!("{fields:?}");
                let planned = PlannedChange::ResetValues {
                    id: id.clone(),
                    fields: fields.clone(),
                };
                asked = self.asked(planned);
                let result = crate::settings::update(&self.memory, |settings| {
                    crate::profile_layers::reset_values(settings, &id, &fields)
                });
                if let Err(code) = result {
                    assert!(code.starts_with(crate::workflow::stored::STAYS), "{code}");
                    said += &format!(" refused {code}");
                    kind = "refused";
                }
            }
        }
        *self
            .counts
            .entry(match kind {
                "page" => "page",
                "undo" => "undo",
                "list" => "list",
                "entry reset" => "entry reset",
                "switch" => "switch",
                "give back" => "give back",
                "previous" => "previous",
                "start over" => "start over",
                "lifecycle" => "lifecycle",
                _ => "nothing",
            })
            .or_default() += 1;
        log.push(format!("{kind} in {id}: {said}; asked {asked:?}"));
        let what = format!("{log:#?}");
        let after = all(&self.memory, &what);
        self.now = after.clone();
        let deep = |one: &Does| {
            format!(
                "{} {} {:?} check {}",
                one.follows, one.hold_ms, one.keys, one.check
            )
        };
        for (layer, was) in &before {
            let Some(is) = after.get(layer) else { continue };
            let told = asked.replaced.contains(layer) || asked.follows.contains(layer);
            let detail = || format!("{layer}: {} -> {}\n{what}", deep(was), deep(is));
            let reached = *layer == id;
            let content = !is.same_workflow(was);
            if lifecycle || kind == "refused" || kind == "unchanged" {
                if was != is {
                    self.note(&format!("{kind} changed a layer"), detail());
                }
                continue;
            }
            if reached {
                match kind {
                    "page" if layer != "default" && is.follows => {
                        self.note("a page change left it following", detail())
                    }
                    "start over" if layer != "default" && !is.follows => {
                        self.note("the starting picture doesn't follow", detail())
                    }
                    "undo" => {
                        let undo = undone.as_ref().unwrap();
                        if undo.fresh
                            && (undo.before.follows != is.follows
                                || (!is.follows && !undo.before.same_workflow(is)))
                        {
                            self.note(
                                "a fresh undo isn't the state before",
                                format!("wanted {}, {}", deep(&undo.before), detail()),
                            );
                        }
                    }
                    // What made its workflow its own was taken away, or its
                    // lists changed: asked wherever something else of its
                    // own goes along, and only there.
                    "list" | "entry reset" | "switch" | "give back" => {
                        let let_go = !was.follows && is.follows;
                        let now = crate::settings::load(&self.memory);
                        let given = ends_changed(&settings, &now, layer);
                        let check = was.check != is.check;
                        // What a person changed in the defaults' diagram is
                        // all that comes from there beside the lists.
                        let theirs = now.default_values.as_ref().unwrap().workflow.as_ref();
                        let by_hand = theirs.unwrap()["from_lists"]["lossless"] == json!(false);
                        let lost = was.beside(&given, check) != is.beside(&given, check);
                        if let_go {
                            *self
                                .counts
                                .entry(match (told, lost) {
                                    (true, _) => "let go, asked",
                                    (false, _) => "let go, nothing lost",
                                })
                                .or_default() += 1;
                        }
                        if !told && let_go && lost {
                            self.note(&format!("{kind} took its own, unasked"), detail());
                        } else if !told && is.hold_ms != was.hold_ms {
                            self.note(
                                &format!("{kind} took the hold time and doesn't follow"),
                                detail(),
                            );
                        } else if asked.follows.contains(layer)
                            && (!let_go || !(by_hand || asked.replaced.contains(layer)))
                        {
                            self.note(&format!("{kind}: asked, and nothing goes"), detail());
                        }
                    }
                    _ => {}
                }
                continue;
            }
            // Another layer.
            if id != "default" {
                if was != is {
                    self.note(
                        &format!("{kind} in a profile reached another layer"),
                        detail(),
                    );
                }
                continue;
            }
            if told {
                continue;
            }
            if was.follows != is.follows {
                self.note(
                    &format!(
                        "{kind} in the defaults: follows {} -> {} unasked",
                        was.follows, is.follows
                    ),
                    detail(),
                );
            } else if !was.follows
                && (is.hold_ms != was.hold_ms || (content && !lists && kind != "switch"))
            {
                self.note(
                    &format!("{kind} in the defaults changed a profile's own unasked"),
                    detail(),
                );
            }
        }
        // What was done since reaches a layer's undos.
        for (layer, undos) in &mut self.undos {
            let touched = *layer == id
                && !lifecycle
                && !["undo", "page", "unchanged", "refused"].contains(&kind);
            let by_defaults = id == "default" && layer != "default" && (lists || kind == "switch");
            if touched
                || by_defaults
                || (undone.as_ref().is_some_and(|undo| !undo.fresh) && *layer == id)
            {
                undos.iter_mut().for_each(|undo| undo.fresh = false);
            }
        }
    }
}

fn one(seed: u64, kinds: usize) -> Run {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let memory = with_second_end();
    crate::settings::update(&memory, |settings| {
        for n in 0..2 {
            crate::profiles::duplicate(settings, "default", "More", 1_795_300_000_100 + n)?;
        }
        Ok(())
    })
    .unwrap();
    let mut run = Run {
        kinds,
        now: all(&memory, "the start"),
        memory,
        undos: BTreeMap::new(),
        found: BTreeMap::new(),
        next_id: 0,
        counts: BTreeMap::new(),
    };
    let mut log = vec![format!("seed {seed}")];
    for _ in 0..30 {
        run.step(&mut random, &mut log);
    }
    run
}

#[test]
fn no_step_takes_or_gives_a_workflow_nobody_was_asked_about() {
    let mut found: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    // Each a run of its own; 16 and 26 once found a profile that followed
    // though nobody was asked. Those of 19 kinds also give back everything of
    // one kind a profile holds: 2 and 16 once found one that lost more with
    // it unasked, in 11 nothing more goes, and in 8 the window asks.
    let of = [
        (1, 16),
        (2, 16),
        (16, 16),
        (26, 16),
        (2, 19),
        (11, 19),
        (16, 19),
        (8, 19),
    ];
    let runs: Vec<Run> = std::thread::scope(|scope| {
        let runs = of.map(|(seed, kinds)| scope.spawn(move || one(seed, kinds)));
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    });
    for run in runs {
        for (kind, (n, detail)) in run.found {
            let slot = found.entry(kind).or_insert((0, detail.clone()));
            slot.0 += n;
            if detail.len() < slot.1.len() {
                slot.1 = detail;
            }
        }
        for (kind, n) in run.counts {
            *counts.entry(kind).or_default() += n;
        }
    }
    assert!(found.is_empty(), "{found:#?}");
    for kind in [
        "page",
        "undo",
        "list",
        "switch",
        "previous",
        "start over",
        "lifecycle",
        "give back",
        "let go, asked",
        "let go, nothing lost",
    ] {
        let count = counts.get(kind).copied().unwrap_or_default();
        assert!(count >= 1, "only {count} steps of {kind}: {counts:?}");
    }
}
