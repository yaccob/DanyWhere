//! Random sequences of building, templates, "Undo", "Previous State",
//! changes of the defaults and restarts in two profiles, against a second
//! description that knows one thing: what the person built last in each
//! profile. That runs, or one press of "Previous State" brings it back.

use std::collections::BTreeMap;

use super::sequences::Random;
use super::*;
use crate::workflow::templates::Template;

mod wider;

const OTHER: &str = "profile_1795300000009";
const PROFILES: [&str; 2] = [PROFILE, OTHER];
const KEYS: [&str; 5] = ["f4", "f6", "f8", "f9", "f10"];
const MODES: [PostProcessMode; 3] = [
    PostProcessMode::Never,
    PostProcessMode::WithInstructionKey,
    PostProcessMode::Always,
];

fn scope_of(id: &str) -> Scope {
    Scope::Profile { id: id.to_string() }
}

/// One of the page's undos, with what was built last before its change.
enum Undo {
    Edit(Value, Option<Value>),
    Whole(Value, Option<Value>),
}

struct Model {
    memory: MemoryFile,
    /// What the person built last in each profile.
    built: BTreeMap<&'static str, Option<Value>>,
    /// All they built there and still can get to.
    ever: BTreeMap<&'static str, Vec<Value>>,
    undos: BTreeMap<&'static str, Vec<Undo>>,
    ends: usize,
    counts: BTreeMap<&'static str, usize>,
}

impl Model {
    fn new() -> Self {
        let memory = with_profile();
        crate::settings::update(&memory, |settings| {
            let values = settings.default_values.clone().unwrap();
            let other = crate::profiles::Profile::new(OTHER, "Other", values);
            settings.profiles.push(other);
            Ok(())
        })
        .unwrap();
        Self {
            memory,
            built: PROFILES.into_iter().map(|id| (id, None)).collect(),
            ever: BTreeMap::new(),
            undos: BTreeMap::new(),
            ends: 0,
            counts: BTreeMap::new(),
        }
    }

    fn count(&mut self, what: &'static str) {
        *self.counts.entry(what).or_default() += 1;
    }

    fn now(&self, id: &str) -> Value {
        workflow_in(&self.memory, &scope_of(id))
    }

    /// The person built what profile `id` runs now.
    fn builds(&mut self, id: &'static str) {
        let now = self.now(id);
        self.ever.entry(id).or_default().push(now.clone());
        self.built.insert(id, Some(now));
    }

    fn build(&mut self, random: &mut Random, id: &'static str) -> String {
        let scope = scope_of(id);
        let end = end_in(&self.memory, &scope);
        let edit = match random.below(3) {
            0 => json!({ "op": "set_hold_ms", "ms": random.of(&[400, 600, 900, 1200]) }),
            1 => key_of(&end, random.of(&["f1", "f2", "f3"])),
            _ => {
                let typed = random.below(2) == 0;
                let steps = steps_with_key(&end.steps, typed);
                json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps })
            }
        };
        let step = format!("built in {id}: {edit}");
        let before = self.built[id].clone();
        let done = edited(&self.memory, &scope, edit);
        if done.told != Told::Unchanged {
            self.count("built");
            self.undos
                .entry(id)
                .or_default()
                .push(Undo::Edit(done.undo.unwrap(), before));
            self.builds(id);
        }
        step
    }

    fn template(&mut self, random: &mut Random, id: &'static str) -> String {
        let template = random.of(&Template::ALL);
        let scope = scope_of(id);
        let mut undo = None;
        let before = self.built[id].clone();
        crate::settings::update_made(&self.memory, MadeBy::Anew, |settings| {
            undo = Some(apply_template(settings, &scope, template, platform())?);
            Ok(())
        })
        .unwrap();
        self.undos
            .entry(id)
            .or_default()
            .push(Undo::Whole(undo.unwrap(), before));
        self.count("templates");
        format!("{template:?} in {id}")
    }

    fn start_over(&mut self, id: &'static str) -> String {
        started_over(&self.memory, &scope_of(id));
        self.undos.remove(id);
        self.count("starting pictures");
        format!("the starting picture in {id}")
    }

    fn undo(&mut self, id: &'static str) -> String {
        let step = format!("undo in {id}");
        let Some(undo) = self.undos.entry(id).or_default().pop() else {
            return step;
        };
        let scope = scope_of(id);
        let done =
            crate::settings::update_made(&self.memory, MadeBy::TakenBack, |settings| match &undo {
                Undo::Edit(edit, _) => edit_anywhere(settings, &scope, edit).map(|_| ()),
                Undo::Whole(whole, _) => undo_template(settings, whole),
            });
        let (Undo::Edit(_, before) | Undo::Whole(_, before)) = undo;
        match done {
            Ok(_) => {
                self.count("undos");
                self.built.insert(id, before);
            }
            Err(code) => {
                assert_eq!(code, "changed-since", "{step}");
                self.undos.remove(id);
            }
        }
        step
    }

    fn previous(&mut self, id: &'static str) -> String {
        let step = format!("the previous state in {id}");
        let scope = scope_of(id);
        if offered(&self.memory, &scope).is_none() {
            return step;
        }
        let before = self.built[id].clone();
        let undo = brought_back(&self.memory, &scope).unwrap_or_else(|c| panic!("{step}: {c}"));
        let undos = self.undos.entry(id).or_default();
        undos.push(Undo::Whole(undo, before));
        self.count("states brought back");
        // One they built is the last one again by being brought back.
        let now = self.now(id);
        let ever = self.ever.entry(id).or_default();
        if ever.iter().any(|built| same(built, &now)) {
            self.built.insert(id, Some(now));
        }
        step
    }

    /// A change of the defaults. A workflow it only carries along, as the
    /// app says before it by not naming the profile, is still the person's.
    fn defaults(&mut self, random: &mut Random) -> String {
        let ran: Vec<&'static str> = PROFILES
            .into_iter()
            .filter(|id| {
                let built = self.built[id].as_ref();
                built.is_some_and(|built| same(built, &self.now(id)))
            })
            .collect();
        let before = crate::settings::load(&self.memory);
        let ends = crate::profiles::default_values(&before).end_keys;
        let added = ends.iter().filter(|end| end.id.starts_with("end_1795"));
        let added: Vec<String> = added.map(|end| end.id.clone()).collect();
        let what = match random.below(4) {
            0 | 1 if added.len() < 3 => {
                self.ends += 1;
                let id = format!("end_1795307{:06}", self.ends);
                let used: Vec<_> = ends.iter().map(|end| end.shortcut.as_str()).collect();
                let free = KEYS.into_iter().find(|key| !used.contains(key)).unwrap();
                end_in_the_list(&self.memory, &Scope::Defaults, &id, free);
                format!("a new end on {free}")
            }
            0..=2 if !added.is_empty() => {
                let id = &added[random.below(added.len())];
                crate::settings::update(&self.memory, |settings| {
                    let scope = Scope::Defaults;
                    crate::profile_layers::remove_entry(settings, &scope, "end_keys", id)
                })
                .unwrap();
                format!("{id} removed")
            }
            _ => {
                let mode = random.of(&MODES);
                crate::settings::update(&self.memory, |settings| {
                    let value = serde_json::to_value(mode).unwrap();
                    let scope = Scope::Defaults;
                    crate::profile_layers::set_value(settings, &scope, "post_process_mode", value)
                })
                .unwrap();
                format!("{mode:?}")
            }
        };
        self.count("changes of the defaults");
        let after = crate::settings::load(&self.memory);
        for id in ran {
            let changed = |settings: &crate::settings::AppSettings| {
                let values = values_of(settings, &scope_of(id)).unwrap();
                !crate::workflow::stored::lossless(&values.workflow.unwrap())
            };
            let own = |settings: &crate::settings::AppSettings| {
                let profile = settings.profiles.iter().find(|p| p.id == id).unwrap();
                profile.own.contains(crate::profiles::WORKFLOW_FIELD)
            };
            if own(&after) && changed(&before) == changed(&after) {
                self.builds(id);
            } else {
                self.count("built ones the defaults replaced");
            }
        }
        format!("the defaults: {what}")
    }

    fn check(&self, done: &[String], seed: u64) {
        for id in PROFILES {
            let Some(built) = &self.built[id] else {
                continue;
            };
            if same(built, &self.now(id)) {
                continue;
            }
            let trial = copy_of(&self.memory);
            assert!(
                offered(&trial, &scope_of(id)).is_some(),
                "nothing in {id}, seed {seed}: {done:#?}"
            );
            if let Err(code) = brought_back(&trial, &scope_of(id)) {
                panic!("{code} in {id}, seed {seed}: {done:#?}");
            }
            assert!(
                same(&workflow_in(&trial, &scope_of(id)), built),
                "another one in {id}, seed {seed}: {done:#?}"
            );
        }
    }
}

#[test]
fn what_was_built_last_runs_or_is_one_press_away() {
    look_at(1..=4, 2);
}

#[test]
#[ignore = "takes minutes"]
fn what_was_built_last_runs_or_is_one_press_away_in_many_more() {
    look_at(5..=40, 10);
}

/// The sequences `seeds`, in which each kind of step is made `at_least` as
/// often.
fn look_at(seeds: std::ops::RangeInclusive<u64>, at_least: usize) {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for seed in seeds {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut model = Model::new();
        let mut done = Vec::new();
        for _ in 0..30 {
            let id = random.of(&PROFILES);
            done.push(match random.below(12) {
                0..=2 => model.build(&mut random, id),
                3 | 4 => model.template(&mut random, id),
                5 => model.undo(id),
                6 => model.previous(id),
                7 => model.start_over(id),
                8..=10 => model.defaults(&mut random),
                _ => {
                    model.memory = restarted(&model.memory);
                    "a restart".to_string()
                }
            });
            model.check(&done, seed);
        }
        for (what, count) in model.counts {
            *counts.entry(what).or_default() += count;
        }
    }
    // No change of the defaults replaces one a person built.
    assert_eq!(counts.get("built ones the defaults replaced"), None);
    assert_eq!(counts.len(), 6, "{counts:?}");
    for (what, count) in counts {
        assert!(count >= at_least, "only {count} {what}");
    }
}
