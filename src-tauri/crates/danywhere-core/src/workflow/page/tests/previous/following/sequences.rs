//! Random sequences of what a person does with the workflows of two
//! profiles and of the defaults, each step compared with what is expected.

use std::collections::BTreeMap;

use super::*;
use crate::settings::AppSettings;

const OTHER: &str = "profile_1795300000009";
const LAYERS: [&str; 3] = ["default", PROFILE, OTHER];
/// The first is the lists', so that a change back to it is among them.
const HOLD_MS: [u32; 4] = [300, 400, 600, 900];
const END_KEYS: [&str; 3] = ["f8", "f9", "f10"];

fn scope_of(id: &str) -> Scope {
    match id {
        "default" => Scope::Defaults,
        id => Scope::Profile { id: id.to_string() },
    }
}

/// xorshift64*: the same numbers on every system and every run.
pub(super) struct Random(pub(super) u64);

impl Random {
    pub(super) fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }
    pub(super) fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

/// What a person sees of a layer's workflow, read from the page alone.
#[derive(Debug, Clone, PartialEq)]
struct Seen {
    hold_ms: u32,
    end_key: Option<String>,
    types_enter: bool,
}

fn seen(settings: &AppSettings, id: &str) -> Seen {
    let page = editing(settings, &scope_of(id), platform()).unwrap();
    let end = press_end(&page);
    Seen {
        hold_ms: page.hold_ms,
        end_key: end.keys,
        types_enter: end
            .steps
            .as_array()
            .unwrap()
            .iter()
            .any(|step| step["do"] == json!("send_key")),
    }
}

fn follows(settings: &AppSettings, id: &str) -> bool {
    crate::workflow::view::view(settings, &scope_of(id), platform(), false)
        .unwrap()
        .follows_defaults
}

/// What is expected of a layer: its own (the defaults always), or theirs.
type Expected = Option<Seen>;

/// One of the page's undos, with what the layer was before the change.
struct Undo {
    edit: Value,
    before: Expected,
    /// What the defaults were then: a profile that followed them has that
    /// back where it keeps the lists it had beside other defaults since.
    theirs: Seen,
    /// What the layer was once the change was made.
    left: (PostProcessMode, Value),
}

#[derive(Default)]
struct Counts {
    changes: usize,
    undos: usize,
    restored: usize,
    started_over: usize,
    defaults_changed: usize,
    to_the_lists: usize,
}

struct Model {
    memory: MemoryFile,
    expected: BTreeMap<&'static str, Expected>,
    undos: BTreeMap<&'static str, Vec<Undo>>,
}

impl Model {
    fn new() -> Self {
        let memory = with_profile();
        crate::settings::update(&memory, |settings| {
            let values = settings.default_values.clone().unwrap();
            settings
                .profiles
                .push(crate::profiles::Profile::new(OTHER, "Other", values));
            Ok(())
        })
        .unwrap();
        let mut expected: BTreeMap<&'static str, Expected> =
            [(PROFILE, None), (OTHER, None)].into_iter().collect();
        expected.insert(
            "default",
            Some(seen(&crate::settings::load(&memory), "default")),
        );
        Self {
            memory,
            expected,
            undos: BTreeMap::new(),
        }
    }

    fn now(&self, id: &str) -> Seen {
        self.expected[id]
            .clone()
            .or_else(|| self.expected["default"].clone())
            .unwrap()
    }

    fn check(&self, step: &str) {
        let settings = crate::settings::load(&self.memory);
        for id in LAYERS {
            assert_eq!(seen(&settings, id), self.now(id), "{id} after {step}");
            assert_eq!(
                follows(&settings, id),
                self.expected[id].is_none(),
                "whether {id} follows after {step}"
            );
        }
    }

    /// The layers that lose a workflow of their own by `planned`, of which
    /// the window asks before: they follow the defaults afterwards.
    fn asked_about(&mut self, planned: PlannedChange) {
        let asked = replaced_by(
            &crate::settings::load(&self.memory),
            crate::settings::kept_workflows(&self.memory).as_ref(),
            &[planned],
            platform(),
        );
        for id in LAYERS {
            if asked.layers.iter().any(|layer| layer == id) {
                self.expected.insert(id, None);
            }
            if asked.holds.iter().any(|layer| layer == id) {
                for undo in self.undos.entry(id).or_default() {
                    undo.before.get_or_insert_with(|| undo.theirs.clone());
                }
            }
        }
    }

    fn change(&mut self, random: &mut Random, id: &'static str, counts: &mut Counts) -> String {
        let scope = scope_of(id);
        let mut next = self.now(id);
        let end = press_end(&page_of(&self.memory, &scope));
        let edit = match random.below(3) {
            0 => {
                next.hold_ms = random.of(&HOLD_MS);
                json!({ "op": "set_hold_ms", "ms": next.hold_ms })
            }
            1 => {
                let key = random.of(&END_KEYS);
                next.end_key = Some(key.to_string());
                key_of(&end, key)
            }
            _ => {
                next.types_enter = !next.types_enter;
                json!({ "op": "set_steps_of_end", "exit": end.id,
                    "steps": steps_with_key(&end.steps, next.types_enter) })
            }
        };
        let step = format!("{edit} in {id}");
        self.asked_about(PlannedChange::EditWorkflow {
            scope: scope.clone(),
            edit: edit.clone(),
        });
        let done = edited(&self.memory, &scope, edit);
        assert_eq!(
            done.told == Told::Unchanged,
            next == self.now(id),
            "what is told of {step}"
        );
        if done.told == Told::Unchanged {
            return step;
        }
        counts.changes += 1;
        counts.defaults_changed += usize::from(id == "default");
        counts.to_the_lists += usize::from(id != "default" && next.hold_ms == HOLD_MS[0]);
        let (left, theirs) = (self.stands(id), self.now("default"));
        self.undos.entry(id).or_default().push(Undo {
            edit: done.undo.unwrap(),
            before: self.expected[id].clone(),
            theirs,
            left,
        });
        self.expected.insert(id, Some(next));
        step
    }

    /// When layer `id` post-processes, and its workflow.
    fn stands(&self, id: &str) -> (PostProcessMode, Value) {
        let settings = crate::settings::load(&self.memory);
        let values = values_of(&settings, &scope_of(id)).unwrap();
        let workflow = workflow_in(&self.memory, &scope_of(id));
        (values.post_process_mode, workflow)
    }

    fn undo(&mut self, id: &'static str, counts: &mut Counts) -> String {
        let step = format!("undo in {id}");
        let Some(undo) = self.undos.entry(id).or_default().pop() else {
            return step;
        };
        self.asked_about(PlannedChange::EditWorkflow {
            scope: scope_of(id),
            edit: undo.edit.clone(),
        });
        // One of a layer that is another by now, by its lists or by when it
        // post-processes, is turned down, and with it the page drops those
        // before it.
        let (left, now) = (undo.left, self.stands(id));
        if left.0 != now.0 || !same(&left.1, &now.1) {
            let done = crate::settings::update_made(&self.memory, MadeBy::TakenBack, |settings| {
                edit(settings, &scope_of(id), &undo.edit, platform()).map(|_| ())
            });
            assert_eq!(done.err().as_deref(), Some("changed-since"), "{step}");
            self.undos.remove(id);
            return step;
        }
        edited(&self.memory, &scope_of(id), undo.edit);
        counts.undos += 1;
        self.expected.insert(id, undo.before);
        step
    }

    fn start_over(&mut self, id: &'static str, counts: &mut Counts) -> String {
        self.asked_about(PlannedChange::StartOver {
            scope: scope_of(id),
        });
        started_over(&self.memory, &scope_of(id));
        self.undos.remove(id);
        counts.started_over += 1;
        // The same from wherever it is asked for. It lists its exits in the
        // system's own order, which a fresh install's needn't be.
        let factory = {
            let memory = fresh();
            started_over(&memory, &scope_of("default"));
            Some(seen(&crate::settings::load(&memory), "default"))
        };
        self.expected
            .insert(id, if id == "default" { factory } else { None });
        format!("the starting picture of {id}")
    }

    fn restore(&mut self, id: &'static str, counts: &mut Counts) -> String {
        let step = format!("the previous state of {id}");
        let settings = crate::settings::load(&self.memory);
        let kept = crate::settings::kept_workflows(&self.memory);
        let previous = crate::workflow::stored::previous(&settings, kept.as_ref(), id, platform());
        let Some(state) = previous else {
            return step;
        };
        // What it says it brings back, read before it does.
        let back = state.workflow().map(|stored| {
            let Ok(workflow) = Workflow::from_json(stored) else {
                panic!("{step} doesn't read");
            };
            workflow
        });
        self.asked_about(PlannedChange::RestorePrevious {
            scope: scope_of(id),
            state: state.id.clone(),
        });
        brought_back(&self.memory, &scope_of(id)).unwrap_or_else(|code| panic!("{step}: {code}"));
        self.undos.remove(id);
        counts.restored += 1;
        let expected = back.map(|workflow| {
            let now = seen(&crate::settings::load(&self.memory), id);
            assert_eq!(u64::from(now.hold_ms), workflow.hold_ms, "{step}");
            assert!(
                same(
                    &workflow.to_json(),
                    &workflow_in(&self.memory, &scope_of(id))
                ),
                "{step}"
            );
            now
        });
        self.expected.insert(id, expected);
        step
    }
}

#[test]
fn no_profile_comes_to_follow_or_to_its_own_but_by_what_was_done() {
    let mut counts = Counts::default();
    for seed in 1..=12u64 {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut model = Model::new();
        let mut done = Vec::new();
        model.check("the start");
        for _ in 0..30 {
            let id = random.of(&LAYERS);
            done.push(match random.below(10) {
                0..=4 => model.change(&mut random, id, &mut counts),
                5 | 6 => model.undo(id, &mut counts),
                7 => model.start_over(id, &mut counts),
                8 => model.restore(id, &mut counts),
                _ => {
                    model.memory = restarted(&model.memory);
                    "a restart".to_string()
                }
            });
            model.check(&format!("seed {seed}, {done:#?}"));
        }
    }
    for (what, count) in [
        ("changes", counts.changes),
        ("undos", counts.undos),
        ("states brought back", counts.restored),
        ("starting pictures", counts.started_over),
        ("changes of the defaults", counts.defaults_changed),
        ("profiles set to the lists' hold time", counts.to_the_lists),
    ] {
        assert!(count >= 15, "only {count} {what}");
    }
}
