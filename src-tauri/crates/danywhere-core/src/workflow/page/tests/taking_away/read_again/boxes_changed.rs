//! Boxes that are there already, changed by every change the field at a box
//! offers (`BoxField.tsx`): after each the workflow is the one before with
//! exactly what the change names made otherwise, field by field, the other
//! settings are as they were, and undo brings every byte back; what is
//! refused changes no byte.

use std::collections::BTreeMap;

use super::*;
use crate::key_sides::identical_press;
use crate::workflow::checks::phases_of;
use crate::workflow::complete::changing::{older, InPlace};
use crate::workflow::diagram::WorkflowMoves;
use crate::workflow::edit::of_end::{ended_as, ENDED_AS};
use crate::workflow::edit::{as_carried_out, delivers, read_as, LIKE, STANDS_FOR};
use crate::workflow::model::{Action, Step};
use crate::workflow::numbers::drawn;

/// A combination the factory's workflows name nowhere.
const FREE_KEY: &str = "ctrl+f6";

/// A change the field at a box offers.
struct Offered {
    /// Its kind and what it does, for a finding.
    what: String,
    change: Value,
}

/// What was played, by the changes' kind.
#[derive(Default)]
struct Tally {
    made: BTreeMap<String, usize>,
    unchanged: usize,
    refused: BTreeMap<String, usize>,
    /// The changed box itself went along, since it could happen no more.
    box_went: BTreeMap<String, usize>,
    found: Vec<String>,
}

impl Tally {
    fn with(mut self, other: Tally) -> Tally {
        self.unchanged += other.unchanged;
        for (into, from) in [
            (&mut self.made, other.made),
            (&mut self.refused, other.refused),
            (&mut self.box_went, other.box_went),
        ] {
            for (name, count) in from {
                *into.entry(name).or_default() += count;
            }
        }
        self.found.extend(other.found);
        self
    }

    fn told(self, what: &str) {
        eprintln!(
            "{what}: {} made {:?}, {} unchanged, {} refused {:?}, the box itself went {:?}",
            self.made.values().sum::<usize>(),
            self.made,
            self.unchanged,
            self.refused.values().sum::<usize>(),
            self.refused,
            self.box_went,
        );
        none(&self.found);
    }
}

/// The boxes of the picture, each with the exits it stands for: one state of
/// the file is drawn once, whichever keys are down in it, and so are its boxes
/// (`mergedGraph` of `src/lib/workflowDiagram/draw.ts`, with the fields of
/// `graphOf`).
fn boxes(page: &Page) -> Vec<Vec<EditableExit>> {
    let view = view(&page.settings, &page.scope, page.platform, false).unwrap();
    let now = page.reads();
    let states = &view.diagram.states;
    let pieces = |exit: &Option<String>| {
        let own = view.exit_pieces.iter();
        let mut own = own.filter(|own| Some(&own.exit) == exit.as_ref());
        own.next().map(|own| format!("{:?}", own.pieces))
    };
    // A circle's name stands at its state with the fewest keys down.
    let mut names = vec![0; states.len()];
    for (nr, name) in now.circle_names.iter().enumerate() {
        let of = (0..states.len()).filter(|at| states[*at].circle == name.circle);
        if let Some(at) = of.min_by_key(|at| states[*at].held.len()) {
            names[at] = nr + 1;
        }
    }
    let does: Vec<String> = view
        .diagram
        .transitions
        .iter()
        .map(|way| {
            let muted = matches!(way.on, WorkflowMoves::Press)
                && way
                    .exit
                    .as_ref()
                    .is_some_and(|exit| view.unregistered.contains(exit));
            let (on, steps) = (json!(way.on), json!(way.steps));
            format!("{on} {} {steps} {:?} {muted}", way.keys, pieces(&way.exit))
        })
        .collect();
    let numbered = |of: Vec<String>| -> Vec<usize> {
        let mut known: HashMap<String, usize> = HashMap::new();
        of.into_iter()
            .map(|one| {
                let next = known.len();
                *known.entry(one).or_insert(next)
            })
            .collect()
    };
    let count = |block: &[usize]| block.iter().collect::<HashSet<_>>().len();
    let circles = states.iter().map(|state| state.circle);
    let named = names.iter().zip(circles);
    let mut block = numbered(named.map(|of| format!("{of:?}")).collect());
    let way_of = |block: &[usize], at: usize| {
        let to = view.diagram.transitions[at].to;
        format!("{} -> {:?}", does[at], to.map(|to| block[to as usize]))
    };
    loop {
        let next = (0..states.len()).map(|state| {
            let ways = view.diagram.transitions.iter().enumerate();
            let from = ways.filter(|(_, way)| way.from as usize == state);
            let mut ways: Vec<String> = from.map(|(at, _)| way_of(&block, at)).collect();
            ways.sort();
            format!("{} {ways:?}", block[state])
        });
        let next = numbered(next.collect());
        let done = count(&next) == count(&block);
        block = next;
        if done {
            break;
        }
    }
    let mut found: Vec<(String, BTreeSet<String>)> = Vec::new();
    for (at, way) in view.diagram.transitions.iter().enumerate() {
        let Some(exit) = way.exit.clone() else {
            continue;
        };
        let of = format!("{} {}", block[way.from as usize], way_of(&block, at));
        match found.iter_mut().find(|(known, _)| *known == of) {
            Some((_, exits)) => {
                exits.insert(exit);
            }
            None => found.push((of, BTreeSet::from([exit]))),
        }
    }
    let of = |ids: &BTreeSet<String>| {
        let exits = now.exits.iter().filter(|exit| ids.contains(&exit.id));
        exits.cloned().collect::<Vec<EditableExit>>()
    };
    let found = found.iter().map(|(_, ids)| of(ids));
    found.filter(|exits| !exits.is_empty()).collect()
}

/// `edits` as the page sends them.
fn several(mut edits: Vec<Value>) -> Value {
    match edits.len() {
        1 => edits.remove(0),
        _ => json!({ "op": "several", "edits": edits }),
    }
}

/// The steps the box's field can make of `steps`, each with what it does.
fn other_steps(steps: &[Value]) -> Vec<(String, Vec<Value>)> {
    let is = |step: &Value| Step::from(step).action;
    let with = |at: usize, name: &str, value: Value| {
        let mut next = steps.to_vec();
        next[at][name] = value;
        next
    };
    let mut found = Vec::new();
    for (at, step) in steps.iter().enumerate() {
        let action = is(step);
        let name = step["do"].as_str().unwrap().to_string();
        let free = delivers(&action);
        if free || matches!(action, Action::PostProcess | Action::CheckNames) {
            let mut next = steps.to_vec();
            next.remove(at);
            found.push((format!("steps: {name} away"), next));
        }
        if free && steps.get(at + 1).is_some_and(|step| delivers(&is(step))) {
            let mut next = steps.to_vec();
            next.swap(at, at + 1);
            found.push((format!("steps: {name} one on"), next));
        }
        let mut own = |name: &str, value: Value| {
            let mut values = step.get("values").cloned().unwrap_or(json!({}));
            values[name] = value;
            found.push((format!("steps: own {name}"), with(at, "values", values)));
        };
        match &action {
            Action::StartRecording | Action::StartSecret | Action::RevealRecording => {
                own("mute_while_recording", json!(true));
            }
            Action::StopRecording => own("audio_feedback_volume", json!(0.4)),
            Action::Recognize => own("translate_to_english", json!(true)),
            Action::Insert => own("clipboard_notice_ms", json!(2500)),
            Action::PostProcess | Action::PostProcessWithInstruction => {
                own("context_max_entries", json!(3));
                let next = with(at, "earlier_dictations", json!(true));
                found.push(("steps: earlier dictations".to_string(), next));
                let next = with(at, "prompt_id", json!("default_improve_transcriptions"));
                found.push(("steps: prompt".to_string(), next));
            }
            Action::TypeText => {
                let next = with(at, "text", json!("abc"));
                found.push(("steps: text".to_string(), next));
            }
            Action::SendKey | Action::PassKey => {
                let next = with(at, "key", json!("Shift+Enter"));
                found.push((format!("steps: key of {name}"), next));
            }
            _ => {}
        }
        if action == Action::Recognize {
            let added = |new: Value| {
                let mut next = steps.to_vec();
                next.insert(at + 1, new);
                next
            };
            let has = |one: Action| steps.iter().any(|step| is(step) == one);
            if !has(Action::PostProcess) && !has(Action::PostProcessWithInstruction) {
                let new = added(json!({ "do": "post_process" }));
                found.push(("steps: post_process new".to_string(), new));
                if !has(Action::CheckNames) {
                    let new = added(json!({ "do": "check_names" }));
                    found.push(("steps: check_names new".to_string(), new));
                }
            }
            for new in [
                json!({ "do": "type_text", "text": " " }),
                json!({ "do": "send_key", "key": "Enter" }),
            ] {
                let mut next = steps.to_vec();
                let what = format!("steps: {} new", new["do"].as_str().unwrap());
                next.push(new);
                found.push((what, next));
            }
        }
    }
    found
}

impl From<&Value> for Step {
    fn from(step: &Value) -> Self {
        serde_json::from_value(step.clone()).unwrap()
    }
}

/// Every change the field at the box of `exits` offers.
fn offered(page: &Page, exits: &[EditableExit]) -> Vec<Offered> {
    let now = page.reads();
    let first = &exits[0];
    let mut found: Vec<Offered> = Vec::new();
    let mut offer = |what: String, change: Value| found.push(Offered { what, change });
    let each = |edit: &dyn Fn(&EditableExit) -> Value| several(exits.iter().map(edit).collect());
    if let (Some(keys), true) = (&first.keys, first.on != "command") {
        let of = |here: bool| {
            let others = now.exits.iter().filter(|exit| exit.on != "command");
            let mut others = others.filter(|exit| (exit.from == first.from) == here);
            others.find_map(|exit| {
                let other = exit.keys.clone()?;
                (other != OTHER_KEY && !identical_press(&other, keys)).then_some(other)
            })
        };
        for (whose, to) in [
            ("a free key", Some(FREE_KEY.to_string())),
            ("a key of the circle", of(true)),
            ("a key of another circle", of(false)),
        ] {
            if let Some(to) = to {
                let change = json!({ "op": "rename_key", "from": keys, "to": to });
                offer(format!("rename: to {whose}"), change);
            }
        }
    }
    if first.on == "time" {
        let ms = |ms: Value| {
            each(&|exit| json!({ "op": "set_exit_ms", "exit": exit.id, "ms": ms.clone() }))
        };
        offer("exit_ms: its own".to_string(), ms(json!(700)));
        offer("exit_ms: none".to_string(), ms(json!(null)));
        offer(
            "hold_ms: for all".to_string(),
            json!({ "op": "set_hold_ms", "ms": 450 }),
        );
    }
    let steps = first.steps.as_array().cloned().unwrap_or_default();
    for (what, next) in other_steps(&steps) {
        let change = json!({ "op": "set_steps_of_end", "exit": first.id, "steps": next });
        offer(what, change);
    }
    for circle in &now.circles {
        let to = json!({ "circle": circle });
        offer(
            "target".to_string(),
            each(&|exit| json!({ "op": "set_target", "exit": exit.id, "to": to.clone() })),
        );
    }
    for on in ["press", "release", "time"] {
        offer(
            format!("event: {on}"),
            each(
                &|exit| json!({ "op": "set_event", "exit": exit.id, "on": on, "keys": exit.keys }),
            ),
        );
    }
    if first.end.is_some() {
        for pieces in [
            json!({ "text": { "along": false } }),
            json!({ "context": { "after": "kept" } }),
            json!(null),
        ] {
            let change = json!({ "op": "set_pieces_of_end", "exit": first.id, "pieces": pieces });
            offer("pieces".to_string(), change);
        }
    }
    let circle = json!({ "circle": first.from });
    for name in [json!("Waiting"), json!(null)] {
        let change = json!({ "op": "set_circle_name", "circle": circle, "name": name });
        offer("name".to_string(), change);
    }
    for value in [true, false] {
        let change = json!({ "op": "set_earlier_dictations", "value": value });
        offer("default: earlier dictations".to_string(), change);
    }
    let whole = |after: &str| {
        let rule = |along: bool| json!({ "along": along, "after": after });
        json!({ "op": "set_default_pieces",
                "pieces": { "text": rule(true), "context": rule(false) } })
    };
    offer("default: pieces".to_string(), whole("removed"));
    found
}

/// `before` with `change` made at exactly what it names, written apart from
/// the core's own way.
fn meant(before: &Workflow, change: &Value) -> Workflow {
    let mut next = before.clone();
    let named = change["exit"].as_str().unwrap_or_default();
    let at = |exit: &&mut Exit| exit.id == named;
    fn of<T: serde::de::DeserializeOwned>(value: &Value) -> T {
        serde_json::from_value(value.clone()).unwrap()
    }
    match change["op"].as_str().unwrap() {
        "several" => {
            for one in change["edits"].as_array().unwrap() {
                next = meant(&next, one);
            }
        }
        "rename_key" => {
            let (from, to) = (change["from"].as_str().unwrap(), change["to"].as_str());
            let same = |keys: &Option<String>| {
                let keys = keys.as_deref();
                keys.is_some_and(|keys| identical_press(keys, from))
            };
            for exit in &mut next.exits {
                if exit.on != On::Command && same(&exit.keys) {
                    exit.keys = to.map(str::to_string);
                }
                for step in &mut exit.steps {
                    if step.action == Action::PassKey && same(&step.key) {
                        step.key = to.map(str::to_string);
                    }
                }
            }
        }
        "set_event" => {
            let exit = next.exits.iter_mut().find(at).unwrap();
            exit.on = of(&change["on"]);
            exit.keys = of(&change["keys"]);
            if exit.on != On::Time {
                exit.ms = None;
            }
        }
        "set_target" => {
            next.exits.iter_mut().find(at).unwrap().to = of(&change["to"]["circle"]);
        }
        "set_exit_ms" => next.exits.iter_mut().find(at).unwrap().ms = of(&change["ms"]),
        "set_hold_ms" => next.hold_ms = of(&change["ms"]),
        "set_steps_of_end" => {
            next.exits.iter_mut().find(at).unwrap().steps = of(&change["steps"]);
        }
        "set_pieces_of_end" => {
            next.exits.iter_mut().find(at).unwrap().pieces = of(&change["pieces"]);
        }
        "set_earlier_dictations" => next.defaults.earlier_dictations = of(&change["value"]),
        "set_default_pieces" => next.defaults.pieces = of(&change["pieces"]),
        "set_circle_name" => {
            let circle: u32 = of(&change["circle"]["circle"]);
            match change["name"].as_str() {
                Some(name) => next.circle_names.insert(circle, name.to_string()),
                None => next.circle_names.remove(&circle),
            };
        }
        other => panic!("{other}"),
    }
    next
}

/// The boxes of `expected`, made of `before`, that get an end of their own:
/// those that do something else now than they did and than another box of
/// their end (`ends`, as the page names them). Each is like no other box any
/// more and keeps which end it was, which `after` has to say. A command from
/// outside has no end of its own.
fn ends_of_their_own(
    before: &Workflow,
    expected: &mut Workflow,
    after: &Workflow,
    ends: &HashMap<String, String>,
    found: &mut Vec<String>,
) -> HashSet<String> {
    let says = |exit: &Exit| (as_carried_out(&exit.steps).to_vec(), exit.pieces.clone());
    let phases = phases_of(before);
    let had: HashMap<&str, &Exit> = before
        .exits
        .iter()
        .map(|exit| (exit.id.as_str(), exit))
        .collect();
    let apart = |exit: &&Exit| {
        let end = ends.get(&exit.id);
        let mut others = expected.exits.iter();
        exit.on != On::Command
            && end.is_some()
            && had
                .get(exit.id.as_str())
                .is_some_and(|had| says(had) != says(exit))
            && others.any(|other| ends.get(&other.id) == end && says(other) != says(exit))
    };
    let own = expected.exits.iter().filter(apart);
    let own: HashSet<String> = own.map(|exit| exit.id.clone()).collect();
    for exit in &mut expected.exits {
        if !own.contains(&exit.id) {
            continue;
        }
        exit.extra.remove(LIKE);
        let is = after.exits.iter().find(|one| one.id == exit.id);
        let was = is.and_then(ended_as);
        let was = was.map(|end| format!("{:?}", read_as(&end, phases.get(&exit.from))));
        if was.as_ref() != ends.get(&exit.id) {
            found.push(format!("{} says it was {was:?}", exit.id));
        }
        if let Some(noted) = is.and_then(|is| is.extra.get(ENDED_AS)) {
            exit.extra.insert(ENDED_AS.to_string(), noted.clone());
        }
    }
    own
}

/// Where `a` and `b` differ, by the path to it.
fn differences(a: &Value, b: &Value, path: &str, found: &mut Vec<(String, Value, Value)>) {
    match (a, b) {
        (Value::Object(one), Value::Object(other)) => {
            let names: BTreeSet<&String> = one.keys().chain(other.keys()).collect();
            for name in names {
                let (a, b) = (one.get(name), other.get(name));
                let (a, b) = (a.unwrap_or(&Value::Null), b.unwrap_or(&Value::Null));
                differences(a, b, &format!("{path}/{name}"), found);
            }
        }
        (Value::Array(one), Value::Array(other)) if one.len() == other.len() => {
            for (at, (a, b)) in one.iter().zip(other).enumerate() {
                differences(a, b, &format!("{path}/{at}"), found);
            }
        }
        _ if a != b => found.push((path.to_string(), a.clone(), b.clone())),
        _ => {}
    }
}

/// The settings without the workflow of `page`'s layer.
fn beside(page: &Page) -> Value {
    let mut all = serde_json::to_value(&page.settings).unwrap();
    // The values in effect, a second time.
    all.as_object_mut().unwrap().remove("workflow");
    let held = match &page.scope {
        Scope::Defaults => all["default_values"].as_object_mut(),
        Scope::Profile { id } => {
            let mut profiles = all["profiles"].as_array_mut().unwrap().iter_mut();
            let own = profiles.find(|one| one["id"] == json!(id)).unwrap();
            own["values"].as_object_mut()
        }
    };
    held.unwrap().remove("workflow");
    all
}

/// The fields of `workflow` that note what it was made from, left out, and
/// the numbers its picture shows: what is meant there is asked of the picture.
fn without_notes(workflow: &Workflow) -> Value {
    let mut all = workflow.to_json();
    let all_of = all.as_object_mut().unwrap();
    all_of.remove(STANDS_FOR);
    all_of.remove(stored::FROM_LISTS);
    all_of.remove("exits");
    all_of.remove(drawn::DRAWN);
    all
}

/// `workflow` without the circles that wait and `change` doesn't draw at, and
/// the change as it is made ([`InPlace`]).
fn drawn(workflow: &Workflow, change: &Value) -> (Workflow, Value) {
    let edit = serde_json::from_value(change.clone()).unwrap();
    match InPlace::of(workflow, &edit) {
        Some(made) => (made.older, serde_json::to_value(made.edit).unwrap()),
        None => (workflow.clone(), change.clone()),
    }
}

/// Makes `offer` at the box of `exits` on a copy of `page` and holds all
/// against what was meant. The page after it, with what takes it back, where
/// it went in.
fn changed(
    page: &Page,
    exits: &[EditableExit],
    offer: &Offered,
    what: &str,
    tally: &mut Tally,
) -> Option<(Page, Value)> {
    let ids: Vec<&str> = exits.iter().map(|exit| exit.id.as_str()).collect();
    let what = format!("{what}, [{} at {ids:?}]: ", offer.what);
    let kind = offer.what.split(':').next().unwrap().to_string();
    let mut found: Vec<String> = Vec::new();
    let mut next = page.copy();
    let done = match next.make(&offer.change) {
        Ok(done) => done,
        Err(code) => {
            if next.bytes() != page.bytes() {
                found.push(format!("refused with {code}, and other bytes"));
            }
            let code = code.split(':').next().unwrap().to_string();
            *tally.refused.entry(format!("{kind} {code}")).or_default() += 1;
            tally
                .found
                .extend(found.iter().map(|one| format!("{what}{one}")));
            return None;
        }
    };
    // Held against what is drawn: a circle that waits for a release belongs to
    // the boxes that lead there.
    let (before, change) = drawn(&page.workflow(), &offer.change);
    let after = older(&next.workflow());
    let (had, has) = (page.reads(), next.reads());
    let ends = had.exits.iter();
    let ends = ends.filter_map(|exit| Some((exit.id.clone(), exit.end.clone()?)));
    let ends: HashMap<String, String> = ends.collect();
    let mut expected = meant(&before, &change);
    let own = ends_of_their_own(&before, &mut expected, &after, &ends, &mut found);
    if done.told == Told::Unchanged {
        tally.unchanged += 1;
        if next.bytes() != page.bytes() || done.undo.is_some() {
            found.push("told unchanged, and other bytes".to_string());
        }
        if expected != before {
            found.push("told unchanged, though something else was meant".to_string());
        }
        tally
            .found
            .extend(found.iter().map(|one| format!("{what}{one}")));
        return None;
    }
    *tally.made.entry(kind.clone()).or_default() += 1;

    // What the program says it took along.
    let (circles, went) = match &done.told {
        Told::RemovedWith { circles, exits, .. } => (circles.clone(), exits.clone()),
        _ => (Vec::new(), Vec::new()),
    };
    // Told only what stood in the picture before, and not any more.
    let shown_of = page.workflow();
    let (drawn, shows) = (page.drawn(), next.drawn());
    let stood = |id: &&String| shown_of.exits.iter().any(|exit| exit.id == **id);
    if let Some(id) = went.iter().find(|id| !stood(id)) {
        found.push(format!("told {id}, which wasn't there"));
    }
    if let Some(id) = went
        .iter()
        .find(|id| shows.contains(*id) && drawn.contains(*id))
    {
        found.push(format!("told {id}, which is still shown"));
    }
    // A state that waits is made by the program, so nobody meant it.
    let waits = crate::workflow::complete::changing::waits(&shown_of);
    let waiting = |id: &String| {
        let mut exits = shown_of
            .exits
            .iter()
            .filter(|exit| waits.contains(&exit.from));
        exits.any(|exit| exit.id == *id)
    };
    let went: Vec<String> = went.into_iter().filter(|id| !waiting(id)).collect();
    let gone: Vec<Exit> = expected
        .exits
        .iter()
        .filter(|exit| went.contains(&exit.id))
        .cloned()
        .collect();
    if gone.len() != went.len() {
        found.push(format!("took along {went:?}, of which some aren't there"));
    }
    if went.iter().any(|id| ids.contains(&id.as_str())) {
        *tally.box_went.entry(kind.clone()).or_default() += 1;
    }
    // Asked of the workflow that runs: there no end leads to rest with its key
    // down, as it does in what is drawn.
    let of_it = |exit: &&Exit| went.contains(&exit.id);
    let goes: Vec<&Exit> = shown_of.exits.iter().filter(of_it).collect();
    let too_far = went_too_far(&shown_of, &next.workflow(), &goes);
    found.extend(too_far);
    expected.exits.retain(|exit| !went.contains(&exit.id));
    expected
        .circle_names
        .retain(|circle, _| !circles.contains(circle));

    // Each state that is still there is called what it was.
    let moved = drawn::testing::moved(&page.workflow(), &next.workflow());
    if !moved.is_empty() {
        found.push(format!("states called otherwise: {moved:?}"));
    }
    // The workflow, field by field.
    let mut other = Vec::new();
    differences(
        &without_notes(&expected),
        &without_notes(&after),
        "",
        &mut other,
    );
    for (path, meant, is) in other {
        found.push(format!("workflow field {path} is {is}, meant {meant}"));
    }
    for exit in &expected.exits {
        match after.exits.iter().find(|one| one.id == exit.id) {
            None => found.push(format!("exit lost {exit:?}")),
            Some(is) if is != exit => {
                let mut other = Vec::new();
                differences(&json!(exit), &json!(is), "", &mut other);
                found.push(format!("exit otherwise {}: {other:?}", exit.id));
            }
            _ => {}
        }
    }
    let new = |exit: &&Exit| !expected.exits.iter().any(|one| one.id == exit.id);
    for exit in after.exits.iter().filter(new) {
        found.push(format!("exit new {exit:?}"));
    }
    let order = |workflow: &Workflow| -> Vec<String> {
        workflow.exits.iter().map(|exit| exit.id.clone()).collect()
    };
    if found.is_empty() && order(&expected) != order(&after) {
        found.push("order of the exits is another".to_string());
    }
    // The entry of the lists each exit keeps its name in, but one that stands
    // for none any more.
    for exit in has.exits.iter().filter(|exit| !own.contains(&exit.id)) {
        let was = had.exits.iter().find(|one| one.id == exit.id);
        if let Some(was) = was.filter(|was| was.entry != exit.entry) {
            found.push(format!(
                "entry of {}: {:?}, was {:?}",
                exit.id, exit.entry, was.entry
            ));
        }
    }
    if had.runs && !has.runs {
        found.push("runs no more".to_string());
    }
    // The box itself is one still: each of its exits does what the first does.
    let of_box: Vec<&Exit> = after
        .exits
        .iter()
        .filter(|exit| ids.contains(&exit.id.as_str()))
        .collect();
    let as_first = |exit: &&&Exit| {
        exit.steps != of_box[0].steps
            || exit.on != of_box[0].on
            || exit.keys != of_box[0].keys
            || exit.ms != of_box[0].ms
    };
    if let Some(exit) = of_box.iter().find(as_first) {
        found.push(format!("box apart: {exit:?} beside {:?}", of_box[0]));
    }
    // The settings beside the workflow.
    let mut other = Vec::new();
    differences(&beside(page), &beside(&next), "", &mut other);
    let renamed = |a: &Value, b: &Value| {
        let (from, to) = (offer.change["from"].as_str(), offer.change["to"].as_str());
        match (a.as_str(), b.as_str(), from) {
            (Some(a), Some(_), Some(from)) => identical_press(a, from) && b.as_str() == to,
            _ => false,
        }
    };
    for (path, was, is) in other.iter().filter(|(_, was, is)| !renamed(was, is)) {
        found.push(format!("settings beside {path}: {is}, was {was}"));
    }
    let mut other = Vec::new();
    let stored = serde_json::to_value(&next.settings).unwrap();
    differences(&stored, &next.read_again(), "", &mut other);
    if !other.is_empty() {
        found.push(format!("read again it is another: {other:?}"));
    }
    // And back.
    let undo = done.undo.unwrap();
    let mut back = next.copy();
    match back.make(&undo) {
        Err(code) => found.push(format!("undo refused with {code}")),
        Ok(_) if back.bytes() != page.bytes() => {
            let mut other = Vec::new();
            let all = |page: &Page| serde_json::to_value(&page.settings).unwrap();
            differences(&all(page), &all(&back), "", &mut other);
            found.push(format!("undone, other bytes: {other:?}"));
        }
        Ok(_) => {}
    }
    tally.found.extend(found.iter().map(|one| {
        let cut: String = one.chars().take(700).collect();
        format!("{what}{cut}")
    }));
    Some((next, undo))
}

/// Plays `check` on every system with each library at once, beside each other.
fn on_machines(check: impl Fn(KeyPlatform, KeyboardImplementation) -> Tally + Sync) -> Tally {
    std::thread::scope(|scope| {
        let machines = SYSTEMS
            .into_iter()
            .flat_map(|system| LIBRARIES.map(|library| (system, library)));
        let check = &check;
        let running: Vec<_> = machines
            .map(|(system, library)| scope.spawn(move || check(system, library)))
            .collect();
        let each = running.into_iter().map(|one| one.join().unwrap());
        each.fold(Tally::default(), Tally::with)
    })
}

/// The factory's workflow and the drawn branch on one machine.
fn small(platform: KeyPlatform, library: KeyboardImplementation) -> Vec<(String, Page)> {
    let mut found = workflows(platform, library);
    found.retain(|(name, _)| name == "factory" || name == "branch");
    found
}

#[test]
fn every_change_of_a_box_changes_what_was_meant_and_comes_back() {
    let tally = on_machines(|platform, library| {
        let mut tally = Tally::default();
        for (name, page) in small(platform, library) {
            let what = format!("{name} on {platform:?} {library:?}");
            for exits in boxes(&page) {
                for offer in offered(&page, &exits) {
                    changed(&page, &exits, &offer, &what, &mut tally);
                }
            }
        }
        tally
    });
    assert!(tally.made.values().sum::<usize>() > 1000);
    tally.told("every change once");
}

/// Ends whose exits do different things before anybody changed one.
#[test]
fn the_exits_of_an_end_do_the_same_before_the_first_change() {
    for platform in SYSTEMS {
        for (name, page) in with_templates(platform, LIBRARIES[0]) {
            let workflow = page.workflow();
            let mut ends: BTreeMap<String, Vec<&Exit>> = BTreeMap::new();
            for exit in page.reads().exits {
                let stored = workflow.exits.iter().find(|one| one.id == exit.id);
                if let (Some(end), Some(stored)) = (exit.end, stored) {
                    ends.entry(end).or_default().push(stored);
                }
            }
            for (end, exits) in ends {
                let first = exits[0];
                let other = exits.iter().find(|exit| {
                    as_carried_out(&exit.steps) != as_carried_out(&first.steps)
                        || exit.pieces != first.pieces
                });
                if let Some(other) = other {
                    panic!("{name} on {platform:?}, {end}: {first:?} and {other:?}");
                }
            }
        }
    }
}

/// [`small`] and the workflow of every template.
fn with_templates(platform: KeyPlatform, library: KeyboardImplementation) -> Vec<(String, Page)> {
    let mut found = small(platform, library);
    for template in [
        Template::OneKeyAsSpoken,
        Template::OneKeyTapPostProcesses,
        Template::SeparateKeys,
    ] {
        let mut page = Page::new(platform, library);
        // One keeps a key that needs another here.
        if apply_template(&mut page.settings, &DEFAULTS, template, platform).is_ok() {
            stored::settle(&mut page.settings, platform, None);
            found.push((format!("{template:?}"), page));
        }
    }
    found
}

/// A box of the picture is one entry of the file, so a change of it is one of
/// that entry.
#[test]
fn a_box_of_the_picture_is_one_exit() {
    let mut boxes_seen = 0;
    for platform in SYSTEMS {
        for library in LIBRARIES {
            for (name, page) in with_templates(platform, library) {
                for exits in boxes(&page) {
                    boxes_seen += 1;
                    let ids: Vec<&String> = exits.iter().map(|exit| &exit.id).collect();
                    assert_eq!(ids.len(), 1, "{name} on {platform:?} {library:?}: {ids:?}");
                }
            }
        }
    }
    assert!(boxes_seen > 100, "{boxes_seen}");
}

/// A key given the name of one that is taken, and renamed back: how often it
/// takes others along (undo doesn't, it puts the whole workflow back).
#[test]
fn a_key_renamed_to_a_taken_one_and_back() {
    let (mut made, mut other, mut example) = (0, 0, String::new());
    for platform in SYSTEMS {
        for (name, page) in with_templates(platform, LIBRARIES[0]) {
            for exits in boxes(&page) {
                let renames = offered(&page, &exits).into_iter();
                for offer in renames.filter(|offer| offer.what.starts_with("rename: to a key")) {
                    let mut next = page.copy();
                    if next.make(&offer.change).is_err() {
                        continue;
                    }
                    made += 1;
                    let (from, to) = (&offer.change["from"], &offer.change["to"]);
                    let back = next.make(&json!({ "op": "rename_key", "from": to, "to": from }));
                    if back.is_err() || next.workflow().exits != page.workflow().exits {
                        other += 1;
                        let told = back.map(|done| done.told);
                        example =
                            format!("{name} on {platform:?}: {from} to {to} and back, {told:?}");
                    }
                }
            }
        }
    }
    eprintln!(
        "renamed to a taken key: {made}, not as before once renamed back: {other}; {example}"
    );
}

/// Rows of ten changes from any of the workflows, from lists made at random
/// and in a profile, each held against what was meant; then all taken back.
fn at_random(rows: usize) -> Tally {
    on_machines(|platform, library| {
        let mut tally = Tally::default();
        let start = with_templates(platform, library);
        for row in 0..rows {
            let mut numbers = Numbers(0x5eed_0824 + 7919 * (row + rows * library as usize) as u64);
            let (name, page) = &start[row % start.len()];
            let mut page = page.copy();
            if row % 4 == 1 {
                let base = page.settings.default_values.clone().unwrap();
                page.settings.default_values = Some(random_values(&mut numbers, &base));
                crate::profile_layers::propagate(&mut page.settings);
                stored::settle(&mut page.settings, platform, None);
                // As a file is read: no build stores the side of a key that has
                // another one with it, and these lists may name one.
                page.settings = serde_json::from_value(page.read_again()).unwrap();
            }
            if row % 3 == 0 {
                let values = page.settings.default_values.clone().unwrap();
                let own = crate::profiles::Profile::new("work", "work", values);
                page.settings.profiles.push(own);
                stored::settle(&mut page.settings, platform, None);
                page.scope = Scope::Profile {
                    id: "work".to_string(),
                };
            }
            if row % 2 == 0 {
                built_up(&mut page, &mut numbers);
            }
            let mut undone = Vec::new();
            for turn in 0..60 {
                let boxes = boxes(&page);
                if undone.len() == 10 || boxes.is_empty() {
                    break;
                }
                let exits = &boxes[numbers.below(boxes.len())];
                let mut offers = offered(&page, exits);
                let kind = |offer: &Offered| offer.what.split(':').next().unwrap().to_string();
                let kinds: BTreeSet<String> = offers.iter().map(kind).collect();
                let chosen = kinds.iter().nth(numbers.below(kinds.len())).unwrap();
                offers.retain(|offer| kind(offer) == *chosen);
                let offer = &offers[numbers.below(offers.len())];
                let what = format!("row {row}, turn {turn}, {name} on {platform:?} {library:?}");
                if let Some((next, undo)) = changed(&page, exits, offer, &what, &mut tally) {
                    undone.push((page.bytes(), undo));
                    page = next;
                }
            }
            *tally.box_went.entry("rows".to_string()).or_default() += 1;
            while let Some((bytes, undo)) = undone.pop() {
                let left = undone.len();
                let what =
                    format!("row {row}, {name} on {platform:?} {library:?}, [{left} left]: ");
                match page.make(&undo) {
                    Err(code) => tally
                        .found
                        .push(format!("{what}undo in the row refused with {code}")),
                    Ok(_) if page.bytes() != bytes => {
                        tally
                            .found
                            .push(format!("{what}undo in the row, other bytes"));
                    }
                    Ok(_) => continue,
                }
                break;
            }
        }
        tally
    })
}

#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn rows_of_ten_changes_change_what_was_meant_and_come_back() {
    at_random(5).told("rows of ten");
}
