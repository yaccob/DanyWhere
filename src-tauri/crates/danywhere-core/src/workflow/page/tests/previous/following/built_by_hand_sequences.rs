//! Random sequences of building, templates, "Undo", "Previous State",
//! changes of the defaults and restarts in two profiles, against a second
//! description that knows two things of each profile: what the last press of
//! "Previous State" replaced, which the next press brings back, and what the
//! person built last. That runs, or one press brings it back.

use std::collections::BTreeMap;

use super::sequences::Random;
use super::*;
use crate::settings::AppSettings;
use crate::workflow::stored::lossless;
use crate::workflow::templates::Template;

mod wider;

const OTHER: &str = "profile_1795300000009";
const PROFILES: [&str; 2] = [PROFILE, OTHER];
const KEYS: [&str; 5] = ["f4", "f6", "f8", "f9", "f10"];
/// Why a press may be refused, as the page says before: a key isn't one the
/// library of now takes, or an exit's shortcut is gone from the defaults.
const REFUSED: [&str; 2] = ["previous-key-not-taken", "previous-stands-for-nothing"];
const MODES: [PostProcessMode; 3] = [
    PostProcessMode::Never,
    PostProcessMode::WithInstructionKey,
    PostProcessMode::Always,
];

fn scope_of(id: &str) -> Scope {
    Scope::Profile { id: id.to_string() }
}

/// What stands in a profile: its workflow, beside the shortcuts and the mode
/// without their names.
fn stands_in(settings: &AppSettings, id: &str) -> Value {
    let values = values_of(settings, &scope_of(id)).unwrap();
    let mut lists = json!([
        values.start_keys,
        values.hold_keys,
        values.end_keys,
        values.instruction_keys,
        values.post_process_mode
    ]);
    for list in lists.as_array_mut().unwrap() {
        for entry in list.as_array_mut().into_iter().flatten() {
            entry.as_object_mut().unwrap().remove("name");
        }
    }
    let profile = settings.profiles.iter().find(|p| p.id == id).unwrap();
    let follows = !profile.own.contains(crate::profiles::WORKFLOW_FIELD);
    json!({ "workflow": values.workflow, "lists": lists, "follows": follows })
}

/// Whether two of [`stands_in`] are the same to a person: both follow the
/// defaults, their workflows are the same, or the same shortcuts make both.
/// What those make takes the hold time and the keyboard library of now.
fn alike(a: &Value, b: &Value) -> bool {
    let by_lists = |one: &Value| lossless(&one["workflow"]);
    (a["follows"] == json!(true) && b["follows"] == json!(true))
        || same(&a["workflow"], &b["workflow"])
        || (by_lists(a) && by_lists(b) && a["lists"] == b["lists"])
}

/// What a person built: as they left it, and as it is since the defaults
/// changed. One drawn comes back as it is since, one their own shortcuts
/// make as they left it.
#[derive(Debug, Clone, PartialEq)]
struct Built {
    left: Value,
    now: Value,
}

impl Built {
    fn is(&self, one: &Value) -> bool {
        alike(&self.left, one) || alike(&self.now, one)
    }
}

/// The last press of "Previous State", until anything else changes the
/// profile's workflow.
#[derive(Debug, Clone, PartialEq)]
struct Pressed {
    replaced: Value,
    replaced_instead: bool,
    brought: Value,
}

/// What the second description knows of a profile.
#[derive(Debug, Clone, Default, PartialEq)]
struct Known {
    /// What the person built last.
    built: Option<Built>,
    pressed: Option<Pressed>,
    /// The lists' workflow stands in the place of the one built last: what
    /// they make then isn't built.
    instead: bool,
}

/// One of the page's undos, with what was known before its change.
struct Undo {
    whole: bool,
    change: Value,
    before: Known,
}

/// The settings and what is kept beside them, without the other profiles,
/// and what is known.
type Asked = (Value, Value, Known);

struct Model {
    memory: MemoryFile,
    /// What each profile's answer hung on when it was asked last.
    asked: std::cell::RefCell<BTreeMap<&'static str, Asked>>,
    known: BTreeMap<&'static str, Known>,
    /// All they built there and still can get to.
    ever: BTreeMap<&'static str, Vec<Value>>,
    undos: BTreeMap<&'static str, Vec<Undo>>,
    ends: usize,
    counts: BTreeMap<&'static str, usize>,
}

/// A step of a sequence: its profile, and the random numbers it goes by.
type Step = (&'static str, u64);

/// Plays `steps` and says what was done, and how it failed.
fn play(
    steps: &[Step],
    each: &mut dyn FnMut(&mut Random, &'static str) -> Result<String, String>,
) -> Result<(), String> {
    let mut done = String::new();
    for (id, random) in steps {
        match each(&mut Random(*random), id) {
            Ok(step) => done += &format!("\n    {step}"),
            Err(why) => return Err(format!("{why}, after{done}")),
        }
    }
    Ok(())
}

/// The failing `steps` without those it fails the same way without, played.
fn shortest(mut steps: Vec<Step>, fails: &dyn Fn(&[Step]) -> Result<(), String>) -> String {
    let kind = |why: &str| why.split(" in ").next().unwrap_or_default().to_string();
    let mut why = fails(&steps).unwrap_err();
    let mut fewer = true;
    while std::mem::take(&mut fewer) {
        for at in (0..steps.len()).rev() {
            let mut without = steps.clone();
            without.remove(at);
            match fails(&without) {
                Err(now) if kind(&now) == kind(&why) => (steps, why, fewer) = (without, now, true),
                _ => {}
            }
        }
    }
    let last = steps.last().map(|(id, _)| *id).unwrap_or_default();
    format!("--- {} steps, the last in {last}: {why}", steps.len())
}

impl Model {
    fn step(&mut self, random: &mut Random, id: &'static str) -> Result<String, String> {
        Ok(match random.below(12) {
            0..=2 => self.build(random, id),
            3 | 4 => self.template(random, id),
            5 => self.undo(id)?,
            6 => self.previous(id)?,
            7 => self.start_over(id),
            8..=10 => self.defaults(random),
            _ => {
                self.memory = restarted(&self.memory);
                "a restart".to_string()
            }
        })
    }

    /// [`Self::check`] in both; the codes a press was refused with.
    fn asks(&self) -> Result<Vec<String>, String> {
        let asked = PROFILES.into_iter().filter(|id| self.to_ask(id));
        let refused: Result<Vec<_>, _> = asked.map(|id| self.check(id)).collect();
        Ok(refused?.into_iter().flatten().collect())
    }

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
            asked: Default::default(),
            known: PROFILES.map(|id| (id, Known::default())).into(),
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
        stands_in(&crate::settings::load(&self.memory), id)
    }

    fn knows(&mut self, id: &str) -> &mut Known {
        self.known.get_mut(id).unwrap()
    }

    fn runs_built(&self, id: &str) -> bool {
        let built = self.known[id].built.as_ref();
        built.is_some_and(|built| built.is(&self.now(id)))
    }

    /// The person built what profile `id` runs now.
    fn builds(&mut self, id: &'static str) {
        let now = self.now(id);
        self.ever.entry(id).or_default().push(now.clone());
        let left = now.clone();
        self.knows(id).built = Some(Built { left, now });
    }

    /// A change elsewhere made another workflow of the built one in `id`.
    fn carries(&mut self, id: &'static str) {
        let now = self.now(id);
        self.ever.entry(id).or_default().push(now.clone());
        let built = self.knows(id).built.as_mut().unwrap();
        if !lossless(&now["workflow"]) {
            built.left = now.clone();
        }
        built.now = now;
    }

    /// Something else than a press or an undo changed what `id` runs.
    fn changed(&mut self, id: &str) {
        self.knows(id).pressed = None;
        for undo in self.undos.get_mut(id).into_iter().flatten() {
            undo.before.pressed = None;
        }
    }

    /// Whether `id` keeps as many states as it may: one more pushes one out.
    fn full(&self, id: &str) -> bool {
        let kept = self.memory.kept().unwrap_or_default();
        let states = kept["layers"][id]["before"].as_array();
        states.is_some_and(|states| states.len() == STATES_KEPT)
    }

    /// The change just made in `id` can be undone.
    fn can_undo(&mut self, id: &'static str, whole: bool, change: Value) {
        let mut before = self.known[id].clone();
        if self.full(id) {
            // What the press replaced may be the one that went.
            before.pressed = None;
        }
        let undo = Undo {
            whole,
            change,
            before,
        };
        self.undos.entry(id).or_default().push(undo);
        let known = self.knows(id);
        (known.pressed, known.instead) = (None, false);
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
        let done = edited(&self.memory, &scope, edit);
        if done.told != Told::Unchanged {
            self.count("built");
            self.can_undo(id, false, done.undo.unwrap());
            self.builds(id);
        }
        step
    }

    fn template(&mut self, random: &mut Random, id: &'static str) -> String {
        let template = random.of(&Template::ALL);
        let scope = scope_of(id);
        let mut undo = None;
        crate::settings::update_made(&self.memory, MadeBy::Anew, |settings| {
            undo = Some(apply_template(settings, &scope, template, platform())?);
            Ok(())
        })
        .unwrap();
        self.can_undo(id, true, undo.unwrap());
        self.count("templates");
        format!("{template:?} in {id}")
    }

    fn start_over(&mut self, id: &'static str) -> String {
        started_over(&self.memory, &scope_of(id));
        self.undos.remove(id);
        let known = self.knows(id);
        (known.pressed, known.instead) = (None, false);
        self.count("starting pictures");
        format!("the starting picture in {id}")
    }

    fn undo(&mut self, id: &'static str) -> Result<String, String> {
        let step = format!("undo in {id}");
        let Some(undo) = self.undos.entry(id).or_default().pop() else {
            return Ok(step);
        };
        let scope = scope_of(id);
        let done = crate::settings::update_made(&self.memory, MadeBy::TakenBack, |settings| {
            match undo.whole {
                true => undo_template(settings, &undo.change),
                false => crate::workflow::page::edit(settings, &scope, &undo.change, platform())
                    .map(|_| ()),
            }
        });
        match done {
            Ok(_) => {
                self.count("undos");
                self.known.insert(id, undo.before);
            }
            // Something changed since: a value of the layer, or the keyboard
            // library, which makes other exits of the lists.
            Err(code) if code == "changed-since" => {
                self.undos.remove(id);
            }
            Err(code) => return Err(format!("undo {code}")),
        }
        Ok(step)
    }

    fn previous(&mut self, id: &'static str) -> Result<String, String> {
        let step = format!("the previous state in {id}");
        let scope = scope_of(id);
        if offered(&self.memory, &scope).is_none() {
            return Ok(step);
        }
        let replaced = self.now(id);
        let undo = match brought_back(&self.memory, &scope) {
            Ok(undo) => undo,
            Err(code) if REFUSED.iter().any(|why| code.starts_with(why)) => {
                return Ok(format!("{step}: {code}"))
            }
            Err(code) => return Err(format!("press {code}")),
        };
        let was = self.known[id].clone();
        self.can_undo(id, true, undo);
        self.count("states brought back");
        // One they built is the last one again by being brought back.
        let brought = self.now(id);
        let ever = self.ever.entry(id).or_default();
        if ever.iter().any(|built| alike(built, &brought)) {
            let (left, now) = (brought.clone(), brought.clone());
            self.knows(id).built = Some(Built { left, now });
        }
        let known = self.knows(id);
        known.instead = was.pressed.is_some_and(|pressed| pressed.replaced_instead);
        known.pressed = Some(Pressed {
            replaced,
            replaced_instead: was.instead,
            brought,
        });
        Ok(step)
    }

    /// A change of the defaults. A workflow it only carries along, as the
    /// app says before it by not naming the profile, is still the person's.
    fn defaults(&mut self, random: &mut Random) -> String {
        let ran = PROFILES.map(|id| (id, self.runs_built(id), self.now(id)));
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
        for (id, ran, was) in ran {
            if !alike(&was, &self.now(id)) {
                self.changed(id);
            }
            if !ran {
                continue;
            }
            let changed = |settings: &crate::settings::AppSettings| {
                let values = values_of(settings, &scope_of(id)).unwrap();
                !lossless(&values.workflow.unwrap())
            };
            let own = |settings: &crate::settings::AppSettings| {
                let profile = settings.profiles.iter().find(|p| p.id == id).unwrap();
                profile.own.contains(crate::profiles::WORKFLOW_FIELD)
            };
            if own(&after) && changed(&before) == changed(&after) {
                self.carries(id);
            } else {
                self.count("built ones the defaults replaced");
            }
        }
        format!("the defaults: {what}")
    }

    /// Whether something changed since this was asked last that the answer
    /// for profile `id` hangs on: a step in the other profile changes nothing
    /// here.
    fn to_ask(&self, id: &'static str) -> bool {
        let mut stored = self.memory.stored().unwrap();
        let mut kept = self.memory.kept().unwrap_or_default();
        for other in PROFILES.into_iter().filter(|other| *other != id) {
            let profiles = stored["profiles"].as_array_mut().unwrap();
            profiles.retain(|profile| profile["id"] != json!(other));
            if let Some(layers) = kept["layers"].as_object_mut() {
                layers.remove(other);
            }
        }
        let now = (stored, kept, self.known[id].clone());
        self.asked.borrow_mut().insert(id, now.clone()) != Some(now)
    }

    /// What one press in `id` has to bring: right after a press what that one
    /// replaced, else what was built last, unless it runs.
    fn expected(&self, id: &str) -> Option<Built> {
        let (known, now) = (&self.known[id], self.now(id));
        let pressed = known.pressed.as_ref();
        let to_and_fro = pressed.filter(|p| alike(&p.brought, &now) && !alike(&p.replaced, &now));
        match to_and_fro {
            Some(pressed) => Some(Built {
                left: pressed.replaced.clone(),
                now: pressed.replaced.clone(),
            }),
            None => known.built.clone().filter(|built| !built.is(&now)),
        }
    }

    /// One press in a copy of `id`; the code it was refused with where a key
    /// isn't one the library of now takes, or another shortcut's by now.
    fn check(&self, id: &'static str) -> Result<Option<String>, String> {
        let Some(expected) = self.expected(id) else {
            return Ok(None);
        };
        let trial = copy_of(&self.memory);
        if offered(&trial, &scope_of(id)).is_none() {
            return Err(format!("nothing in {id}"));
        }
        match brought_back(&trial, &scope_of(id)) {
            Ok(_) => {}
            Err(code) if REFUSED.iter().any(|why| code.starts_with(why)) => return Ok(Some(code)),
            Err(code) => return Err(format!("refused {code} in {id}")),
        }
        let came = stands_in(&crate::settings::load(&trial), id);
        match expected.is(&came) {
            true => Ok(None),
            false => Err(format!(
                "another in {id}: {}",
                self.told(id, &expected, &came)
            )),
        }
    }

    /// What is kept in `id`, newest first, each other workflow by a letter.
    fn told(&self, id: &str, expected: &Built, came: &Value) -> String {
        let mut letters: Vec<Value> = Vec::new();
        let mut letter = |one: &Value| {
            let at = letters.iter().position(|known| alike(known, one));
            let at = at.unwrap_or_else(|| {
                letters.push(one.clone());
                letters.len() - 1
            });
            let by = match (&one["follows"], lossless(&one["workflow"])) {
                (Value::Bool(true), _) => "follows",
                (_, true) => "lists",
                _ => "drawn",
            };
            format!("{}({by})", (b'A' + at as u8) as char)
        };
        let pressed = self.known[id].pressed.is_some();
        let mut told = format!(
            "expected {}/{}, came {}, now {}, pressed {pressed}; kept",
            letter(&expected.left),
            letter(&expected.now),
            letter(came),
            letter(&self.now(id)),
        );
        let kept = self.memory.kept().unwrap_or_default();
        let layer = &kept["layers"][id];
        for state in layer["before"].as_array().into_iter().flatten() {
            let its = &state["state"];
            let lists = &its["lists"];
            let mut lists = json!([
                lists["start_keys"],
                lists["hold_keys"],
                lists["end_keys"],
                lists["instruction_keys"],
                lists["post_process_mode"]
            ]);
            for entry in lists.as_array_mut().unwrap().iter_mut() {
                for entry in entry.as_array_mut().into_iter().flatten() {
                    entry.as_object_mut().unwrap().remove("name");
                }
            }
            let one = json!({
                "workflow": its["workflow"], "lists": lists, "follows": its["workflow"].is_null(),
            });
            let set = ["made_anew", "by_restore", "replaced_whole", "after_a_gap"];
            let set: Vec<_> = set
                .into_iter()
                .filter(|flag| state[*flag] == json!(true))
                .collect();
            told += &format!(" | {} {} {set:?}", letter(&one), state["whose"]);
        }
        if !layer["earlier"].is_null() {
            let one = json!({
                "workflow": layer["earlier"]["workflow"], "lists": [], "follows": false,
            });
            told += &format!("; replaced by the lists {}", letter(&one));
        }
        let now = &layer["whose_now"];
        told + &format!("; now {} made anew {}", now["whose"], now["made_anew"])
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
    let mut lost = Vec::new();
    for seed in seeds {
        let mut steps = Vec::new();
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut model = Model::new();
        for _ in 0..30 {
            let id = random.of(&PROFILES);
            steps.push((id, random.0));
            if model
                .step(&mut random, id)
                .and_then(|_| model.asks())
                .is_err()
            {
                lost.push(shortest(steps, &|steps| {
                    let mut model = Model::new();
                    play(steps, &mut |random, id| {
                        let step = model.step(random, id);
                        step.and_then(|step| match model.asks() {
                            Ok(_) => Ok(step),
                            Err(why) => Err(format!("{why}, by {step}")),
                        })
                    })
                }));
                break;
            }
        }
        for (what, count) in model.counts {
            *counts.entry(what).or_default() += count;
        }
    }
    assert!(lost.is_empty(), "{} lost\n{}", lost.len(), lost.join("\n"));
    // No change of the defaults replaces one a person built.
    assert_eq!(counts.get("built ones the defaults replaced"), None);
    assert_eq!(counts.len(), 6, "{counts:?}");
    for (what, count) in counts {
        assert!(count >= at_least, "only {count} {what}");
    }
}
