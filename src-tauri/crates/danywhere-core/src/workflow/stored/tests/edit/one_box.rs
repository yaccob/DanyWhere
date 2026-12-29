//! A change of a box changes that box alone, and what is stored runs: every
//! change at every box of the three templates, through the real core. With
//! `DANYWHERE_TEST_LAYER` naming a file, only the layer in it: its lists and
//! choices (`values`), its `workflow`, and the settings' `hold_threshold_ms` and
//! `keyboard_implementation`.

use super::*;
use crate::end_keys::EndChoice;
use crate::workflow::checks::Phase;
use crate::workflow::complete::changing::waits;
use crate::workflow::edit::LIKE;
use crate::workflow::happening::happening;
use crate::workflow::kept::Kept;
use crate::workflow::model::PiecesOverride;
use crate::workflow::templates::Template;
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::walk::Walk;
use crate::workflow::Exit;
use std::collections::{BTreeMap, BTreeSet};

mod played;

/// The settings with the workflow of `template` in the defaults.
fn with_template(template: Template) -> AppSettings {
    let mut settings = three_profiles();
    crate::workflow::stored::apply_template(
        &mut settings,
        DEFAULT_PROFILE_ID,
        template,
        platform(),
    )
    .expect("the template");
    settle(&mut settings, platform(), None);
    settings
}

/// The settings with the layer of the file `path` as the defaults.
fn with_layer_of(path: &str) -> AppSettings {
    let text = std::fs::read_to_string(path).expect("the layer's file");
    let own: Value = serde_json::from_str(&text).expect("its JSON");
    let mut settings = three_profiles();
    let mut values = serde_json::to_value(settings.default_values.as_ref().unwrap()).unwrap();
    for (field, value) in own["values"].as_object().expect("its values") {
        values[field] = value.clone();
    }
    values["workflow"] = own["workflow"].clone();
    settings.default_values = Some(serde_json::from_value(values).unwrap());
    settings.hold_threshold_ms = own["hold_threshold_ms"].as_u64().unwrap();
    let library = own["keyboard_implementation"].clone();
    settings.keyboard_implementation = serde_json::from_value(library).unwrap();
    settle(&mut settings, platform(), None);
    assert_eq!(what_runs(&settings, DEFAULT_PROFILE_ID).1, Source::Stored);
    assert!(!note(&settings, DEFAULT_PROFILE_ID).lossless, "the lists'");
    settings
}

fn layer_file() -> Option<String> {
    std::env::var("DANYWHERE_TEST_LAYER").ok()
}

/// The settings to go through, each with the layer changed in it.
fn all_settings() -> Vec<(String, AppSettings, String)> {
    let id = || DEFAULT_PROFILE_ID.to_string();
    if let Some(path) = layer_file() {
        return vec![("the file's".to_string(), with_layer_of(&path), id())];
    }
    let all = Template::ALL.into_iter();
    all.map(|template| (format!("{template:?}"), with_template(template), id()))
        .collect()
}

fn is_stop(exit: &Exit) -> bool {
    let mut steps = exit.steps.iter();
    steps.any(|step| step.action == Action::StopRecording)
}

/// Every change of what `exit` does: each action taken away, all of them, a
/// text typed after, a key pressed after, the post-processing added, and the
/// pieces kept back.
fn changes_of_steps(exit: &Exit) -> Vec<(String, Edit)> {
    let steps = |name: &str, steps: Vec<Step>| {
        let exit = exit.id.clone();
        (name.to_string(), Edit::SetStepsOfEnd { exit, steps })
    };
    let mut all = Vec::new();
    for (at, step) in exit.steps.iter().enumerate() {
        let mut without = exit.steps.clone();
        without.remove(at);
        all.push(steps(&format!("- {}", step.action.name()), without));
    }
    if !is_stop(exit) {
        return all;
    }
    all.push(steps("- all", Vec::new()));
    let with = |step: Step| [exit.steps.clone(), vec![step]].concat();
    let mut text = Step::of(Action::TypeText);
    text.text = Some("!".to_string());
    all.push(steps("+ type_text", with(text)));
    all.push(steps(
        "+ send_key",
        with(Step::with_key(Action::SendKey, "Enter")),
    ));
    let recognized = |step: &Step| step.action == Action::Recognize;
    let spoken = |step: &Step| {
        matches!(
            step.action,
            Action::PostProcess | Action::PostProcessWithInstruction
        )
    };
    if let Some(at) = exit.steps.iter().position(recognized) {
        if !exit.steps.iter().any(spoken) {
            let mut with = exit.steps.clone();
            with.insert(at + 1, Step::of(Action::PostProcess));
            all.push(steps("+ post_process", with));
        }
    }
    let pieces: PiecesOverride =
        serde_json::from_value(json!({ "text": { "along": false } })).unwrap();
    let exit = exit.id.clone();
    let pieces = Some(pieces);
    all.push(("pieces".to_string(), Edit::SetPiecesOfEnd { exit, pieces }));
    all
}

/// The states nothing but releases that do nothing lead out of, to rest or to
/// another such: those the page takes for part of the way there (`onlyWaits`).
fn waits_by_form(workflow: &Workflow) -> Vec<u32> {
    let mut found: Vec<u32> = Vec::new();
    loop {
        let more = workflow.circle_numbers().into_iter().find(|circle| {
            let mut out = workflow.exits_from(*circle).peekable();
            let idle = |exit: &Exit| {
                exit.on == On::Release
                    && exit.steps.is_empty()
                    && (exit.to == REST || found.contains(&exit.to))
            };
            *circle != REST && !found.contains(circle) && out.peek().is_some() && out.all(idle)
        });
        match more {
            Some(circle) => found.push(circle),
            None => return found,
        }
    }
}

/// Every other change of `exit` of `workflow`: led to other states and to a new
/// one, another key, and taken away.
fn other_changes(workflow: &Workflow, exit: &Exit) -> Vec<(String, Edit)> {
    let id = || exit.id.clone();
    let waits = waits_by_form(workflow);
    let mut all: Vec<(String, Edit)> = workflow
        .circle_numbers()
        .into_iter()
        .filter(|circle| *circle != exit.to && !waits.contains(circle))
        // A large workflow of a person's has thousands: rest, and a few others.
        .filter(|circle| {
            let at = workflow.exits.iter().position(|one| one.id == exit.id);
            let nr = *circle as usize + at.unwrap_or_default();
            layer_file().is_none() || *circle == REST || nr.is_multiple_of(13)
        })
        .map(Target::Circle)
        .chain([Target::New(1)])
        .map(|to| ("target".to_string(), Edit::SetTarget { exit: id(), to }))
        .collect();
    if exit.on != On::Command {
        let on = exit.on.clone();
        let keys = Some("f5".to_string());
        let edit = Edit::SetEvent {
            exit: id(),
            on,
            keys,
        };
        all.push(("key".to_string(), edit));
    }
    all.push(("remove".to_string(), Edit::RemoveExit { exit: id() }));
    all
}

/// One box more on a key of its own beside `exit` of `workflow`: one that does
/// the same as it, and, once for each state, one that does nothing and leads to
/// rest, to a new state or stays.
fn boxes_more(workflow: &Workflow, exit: &Exit) -> Vec<(String, Edit)> {
    let more = |name: &str, on: On, to: Target, steps: Vec<Step>, like: Option<String>| {
        let edit = Edit::AddExit {
            from: Target::Circle(exit.from),
            on,
            keys: Some("f6".to_string()),
            ms: None,
            to,
            steps,
            like,
        };
        (format!("add {name}"), edit)
    };
    let mut all = Vec::new();
    if exit.on == On::Press {
        let to = match waits_by_form(workflow).contains(&exit.to) {
            true => Target::Circle(REST),
            false => Target::Circle(exit.to),
        };
        let like = Some(exit.id.clone());
        all.push(more("like it", On::Press, to, exit.steps.clone(), like));
    }
    let first = workflow.exits_from(exit.from).next();
    if first.is_some_and(|first| first.id == exit.id) {
        let to = [
            Target::Circle(REST),
            Target::Circle(exit.from),
            Target::New(1),
        ];
        all.extend(to.map(|to| more("idle", On::Press, to, Vec::new(), None)));
    }
    all
}

/// A box as it stands in the file and as it runs.
#[derive(Clone, PartialEq, Debug)]
struct AsTold {
    /// Its event, key and time, what it does and which end it stands for.
    says: String,
    from: u32,
    /// The state it leads to, past one that only waits for a release.
    to: u32,
    /// Whether one that only waits lies between.
    waits: bool,
    /// What a dictation's end carries out that it ends.
    carries: Option<crate::end_steps::ExitSteps>,
}

/// The boxes of layer `id` a person drew or can draw at: without those out of
/// a state that only waits for a release, which comes and goes with the box
/// before it.
fn boxes(settings: &AppSettings, id: &str) -> (Workflow, BTreeMap<String, AsTold>) {
    let (made, source) = what_runs(settings, id);
    let waiting = waits(&made.workflow);
    let phases = crate::workflow::checks::phases_of(&made.workflow);
    let made_with = (
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    let workflow = made.workflow.clone();
    let runs = source == Source::Stored;
    let kept = Kept::of(made, runs, layer(settings, id), Some(made_with));
    let carries = |exit: &Exit| {
        let Some(Origin::Ends(end)) = kept.made.origins.get(&exit.id) else {
            return None;
        };
        let spoken = phases.get(&exit.from) == Some(&Phase::Instruction);
        let carried = crate::workflow::stored::end_steps_in(&kept, end, spoken);
        Some(carried.unwrap_or_else(|| crate::end_steps::ExitSteps {
            steps: crate::workflow::edit::as_carried_out(&exit.steps).to_vec(),
            pieces: exit.pieces.clone(),
        }))
    };
    let told = |exit: &Exit| {
        let waits = waiting.contains(&exit.to);
        // Nothing but a release that does nothing leads on from there.
        let mut after = workflow.exits_from(exit.to).filter(|_| waits);
        assert!(after.all(|after| after.on == On::Release && after.steps.is_empty()));
        AsTold {
            says: json!([
                exit.on,
                exit.keys,
                exit.ms,
                exit.steps,
                exit.pieces,
                exit.extra.get(LIKE),
                kept.made.origins.get(&exit.id)
            ])
            .to_string(),
            from: exit.from,
            to: played::past_waiting(&workflow, &waiting, exit.to),
            waits,
            carries: carries(exit),
        }
    };
    let exits = workflow.exits.iter();
    let drawn = exits.filter(|exit| !waiting.contains(&exit.from));
    let all = drawn.map(|exit| (exit.id.clone(), told(exit))).collect();
    (workflow, all)
}

/// The states of `workflow` no way leads to. The core runs none that has one
/// (`stored::runs`), so there is none before a change; and a change may leave
/// none behind, or the lists' would run after it.
fn nobody_comes(workflow: &Workflow) -> BTreeSet<u32> {
    let walk = Walk::of(workflow);
    let come_to: BTreeSet<u32> = walk.states.iter().map(|state| state.circle).collect();
    let circles: BTreeSet<u32> = workflow.circle_numbers().into_iter().collect();
    &circles - &come_to
}

/// The circles of `workflow` only the exits `its` lead to from rest.
fn only_through(workflow: &Workflow, its: &BTreeSet<String>) -> BTreeSet<u32> {
    let mut others = BTreeSet::from([REST]);
    loop {
        let known = others.len();
        let ways = workflow.exits.iter();
        let ways = ways.filter(|exit| !its.contains(&exit.id) && others.contains(&exit.from));
        let to: Vec<u32> = ways.map(|exit| exit.to).collect();
        others.extend(to);
        if others.len() == known {
            break;
        }
    }
    let circles: BTreeSet<u32> = workflow.circle_numbers().into_iter().collect();
    &circles - &others
}

/// The entries of the file beside those `changed`, as they stand in it: those
/// that came, went and lead to another state by number, all of them. Out of a
/// state only the changed box leads to they are its own (the state that waits
/// for the keys it leaves down); where another box leads there too, they are
/// others' and count.
#[derive(Default, Clone, Debug)]
struct Moved {
    came: Vec<String>,
    went: Vec<String>,
    led: Vec<String>,
    /// Those that went and were told, so the button names them, by why: they
    /// can't happen any more, or never could before.
    never_more: Vec<String>,
    never_did: Vec<String>,
}

impl Moved {
    fn between(before: &Workflow, after: &Workflow, exit: &str, gone: &[String]) -> Self {
        let changed: &BTreeSet<String> = &gone.iter().cloned().chain([exit.to_string()]).collect();
        let behind_it = only_through(before, &BTreeSet::from([exit.to_string()]));
        let from = |id: &String| before.exits.iter().find(|one| one.id == *id);
        let along = gone.iter().filter(|id| id.as_str() != exit);
        let along = along.filter(|id| from(id).is_some_and(|one| !behind_it.contains(&one.from)));
        let happened = happening(before).unwrap_or_default();
        let (never_more, never_did) = along.cloned().partition(|id| happened.contains(id));
        let of = |workflow: &Workflow| -> BTreeMap<String, u32> {
            let others = workflow
                .exits
                .iter()
                .filter(|exit| !changed.contains(&exit.id));
            others.map(|exit| (exit.id.clone(), exit.to)).collect()
        };
        let (was, is) = (of(before), of(after));
        let only_in = |some: &Workflow, others: &BTreeMap<String, u32>| {
            let its_own = only_through(some, changed);
            let only = some.exits.iter().filter(|exit| {
                let known = others.contains_key(&exit.id) || changed.contains(&exit.id);
                !known && !its_own.contains(&exit.from)
            });
            only.map(|exit| exit.id.clone()).collect::<Vec<_>>()
        };
        // An end only the changed box leads to waits for the keys it leaves.
        let its_own = only_through(after, changed);
        let exits = after.exits.iter();
        let behind = exits.filter(|exit| its_own.contains(&exit.from));
        let behind: BTreeSet<&String> = behind.map(|exit| &exit.id).collect();
        let led = was
            .iter()
            .filter(|(id, to)| !behind.contains(id) && is.get(*id).is_some_and(|now| now != *to));
        Self {
            came: only_in(after, &was),
            went: only_in(before, &is),
            led: led.map(|(id, _)| id.clone()).collect(),
            never_more,
            never_did,
        }
    }
}

/// What a change came to at another box than its own.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Beside {
    /// A state that only waits for a release came or went between it and where
    /// it leads, and played, the same comes of it ([`played::apart`]).
    Waits,
    /// A command from outside asks a language model for less, as the key's box
    /// it ends as does (`no_exit::command_as_its_key`).
    CommandAsksLess,
}

/// Whether `is`, once `was`, is another box than the changed one still the
/// same; else what is known of it, or what is wrong.
fn beside(was: &AsTold, is: &AsTold, command: bool) -> Result<Option<Beside>, String> {
    if was == is {
        return Ok(None);
    }
    let but_for_waiting = AsTold {
        waits: was.waits,
        ..is.clone()
    };
    if *was == but_for_waiting {
        return Ok(Some(Beside::Waits));
    }
    let asks = |told: &AsTold| {
        let steps = told.carries.iter().flat_map(|carries| &carries.steps);
        let (mut model, mut rest) = (0, Vec::new());
        for step in steps {
            match step.action {
                Action::PostProcess | Action::PostProcessWithInstruction => model += 2,
                Action::CheckNames => model += 1,
                _ => rest.push(step.clone()),
            }
        }
        (model, rest)
    };
    let but_for_the_end = AsTold {
        carries: was.carries.clone(),
        ..is.clone()
    };
    let ((had, rest), (has, left)) = (asks(was), asks(is));
    if command && *was == but_for_the_end && has <= had && rest == left {
        return Ok(Some(Beside::CommandAsksLess));
    }
    let (says, now): (Vec<Value>, Vec<Value>) = (
        serde_json::from_str(&was.says).unwrap(),
        serde_json::from_str(&is.says).unwrap(),
    );
    let names = ["on", "keys", "ms", "steps", "pieces", "like", "end"];
    let mut what = Vec::new();
    for (name, (was, is)) in names.iter().zip(says.iter().zip(&now)) {
        if was != is {
            what.push(format!("{name} {was} -> {is}"));
        }
    }
    let asked_of = |told: &AsTold| {
        let steps = told.carries.iter().flat_map(|carries| &carries.steps);
        let names: Vec<_> = steps.map(|step| step.action.name().to_string()).collect();
        names.join(" ")
    };
    for (field, was, is) in [
        ("from", was.from.to_string(), is.from.to_string()),
        ("to", was.to.to_string(), is.to.to_string()),
        ("waits", was.waits.to_string(), is.waits.to_string()),
        ("carries", asked_of(was), asked_of(is)),
    ] {
        if was != is {
            what.push(format!("{field} {was} -> {is}"));
        }
    }
    let kind = if command { "command" } else { "box" };
    Err(format!("({kind}) {}", what.join("; ")))
}

/// What came of a change at a box.
enum Outcome {
    Refused(String),
    /// The lists can say it, whose workflow numbers its boxes itself.
    ByTheLists,
    Stored(Vec<Beside>, played::Ways, played::Dictations, Moved),
}

/// Makes `edit` at box `exit` of layer `id`, or says what went wrong.
fn made_at(
    settings: &AppSettings,
    id: &str,
    (before, was): &(Workflow, BTreeMap<String, AsTold>),
    exit: &str,
    edit: &Edit,
) -> Result<Outcome, String> {
    let mut next = settings.clone();
    let told = match edit_layer(&mut next, id, edit, platform()) {
        Err(refused) => {
            let code: Vec<_> = refused.code.split(':').collect();
            let of_check = usize::from(code[0] == "breaks");
            return Ok(Outcome::Refused(code[..=of_check].join(":")));
        }
        Ok(done) => done.told,
    };
    settle(&mut next, platform(), None);
    if what_runs(&next, id).1 != Source::Stored {
        return Err("NOT RUN: the lists' workflow runs".to_string());
    }
    if note(&next, id).lossless {
        return Ok(Outcome::ByTheLists);
    }
    let (after, is) = boxes(&next, id);
    let stored = layer(&next, id).workflow.clone().expect("a workflow");
    let stored = Workflow::from_json(&stored).expect("it reads");
    if stored.exits != after.exits {
        return Err("NOT RUN: other exits than those stored".to_string());
    }
    let left = nobody_comes(&after);
    if !left.is_empty() {
        return Err(format!("UNREACHABLE: {left:?}"));
    }
    let new = is.keys().find(|id| !was.contains_key(*id)).cloned();
    let added = new.filter(|_| matches!(edit, Edit::AddExit { .. }));
    let exit = added.as_deref().unwrap_or(exit);
    let gone: Vec<String> = match told {
        super::Told::RemovedWith { exits, .. } => exits,
        _ => Vec::new(),
    };
    let mut known = Vec::new();
    for one in was.keys().filter(|one| *one != exit) {
        let command = before
            .exits
            .iter()
            .any(|exit| exit.id == *one && exit.on == On::Command);
        match is.get(one) {
            Some(now) => {
                known.extend(beside(&was[one], now, command).map_err(|why| format!("{one} {why}"))?)
            }
            None if gone.contains(one) => {}
            None => return Err(format!("{one} went untold")),
        }
    }
    if let Some(new) = is.keys().find(|id| !was.contains_key(*id) && *id != exit) {
        return Err(format!("{new} came"));
    }
    let played = {
        let changed: BTreeSet<String> = gone.iter().cloned().chain([exit.to_string()]).collect();
        played::apart(before, &after, &changed).map_err(|why| format!("PLAYED: {why}"))?
    };
    let changed: BTreeSet<String> = gone.iter().cloned().chain([exit.to_string()]).collect();
    let moved = Moved::between(before, &after, exit, &gone);
    if !matches!(edit, Edit::RemoveExit { .. }) && !moved.never_did.is_empty() {
        return Err(format!(
            "WENT though it only now happens: {:?}",
            moved.never_did
        ));
    }
    let dictations = played::dictations_alike(before, &after, &changed);
    let dictations = dictations.map_err(|why| format!("DICTATION: {why}"))?;
    let now = is.get(exit);
    if let Edit::SetTarget {
        to: Target::Circle(to),
        ..
    } = edit
    {
        let its = after.exits.iter().find(|one| one.id == exit);
        let stored = its.ok_or("TARGET: the box went")?.to;
        let on_the_way = *to == REST && now.is_some_and(|now| now.waits && now.to == REST);
        if stored != *to && !on_the_way {
            return Err(format!("TARGET: asked {to}, stored {stored}"));
        }
    }
    match edit {
        Edit::SetStepsOfEnd { steps, .. } => {
            let now = now.ok_or("the box went")?;
            let says: Value = serde_json::from_str(&now.says).unwrap();
            if says[3] != serde_json::to_value(steps).unwrap() {
                return Err("the box doesn't say what was asked".to_string());
            }
            // The dictation's end carries out what the box says.
            let asked = crate::workflow::edit::as_carried_out(steps);
            if now.carries.as_ref().is_some_and(|now| now.steps != asked) {
                return Err(format!("the end carries out {:?}", now.carries));
            }
        }
        Edit::SetTarget {
            to: Target::Circle(to),
            ..
        } if now.is_none_or(|now| now.to != *to) => {
            return Err(format!("led to {to}, it is {now:?}"));
        }
        _ => {}
    }
    known.sort();
    known.dedup();
    Ok(Outcome::Stored(known, played, dictations, moved))
}

/// What came of the changes gone through.
#[derive(Default)]
struct Tally {
    made: usize,
    by_the_lists: usize,
    /// By what was asked and the reason: each refusal, with where and what.
    refused: BTreeMap<String, Vec<String>>,
    known: BTreeMap<(String, Beside), usize>,
    wrong: Vec<String>,
    ways: played::Ways,
    dictations: played::Dictations,
    /// How many entries beside the changed box came, went and lead elsewhere,
    /// and how many changes did each.
    moved: [(usize, usize); 5],
    /// Those changes, each with the entries.
    told: Vec<String>,
    /// The changes after which a key a box ignores goes on to the app in front, or
    /// no more (`played::Ways::ignored`).
    ignored: Vec<String>,
}

impl Tally {
    fn moves(&mut self, at: &str, moved: &Moved) {
        let told = [&moved.never_more, &moved.never_did];
        let columns = [&moved.came, &moved.went, &moved.led, told[0], told[1]].map(Vec::len);
        for (all, count) in self.moved.iter_mut().zip(columns) {
            all.0 += count;
            all.1 += usize::from(count > 0);
        }
        if columns != [0; 5] {
            self.told.push(format!("{at}: {moved:?}"));
        }
    }

    /// What was counted, before anything is claimed of it.
    fn told(&self) {
        let [came, went, led, never_more, never_did] = self.moved;
        println!(
            "beside the changed box, (entries, changes): came {came:?}, went {went:?}, led \
             elsewhere {led:?}; told, can't happen any more {never_more:?}, never could {never_did:?}"
        );
        for one in &self.told {
            println!("MOVED {one}");
        }
        println!("{} changes after which an ignored key goes elsewhere", self.ignored.len());
        for one in &self.ignored {
            println!("IGNORED {one}");
        }
        for (what, refused) in &self.refused {
            println!("REFUSED {} {what}", refused.len());
            for one in refused.iter().take(40) {
                println!("  AT {one}");
            }
        }
        for one in &self.wrong {
            println!("WRONG {}", one.chars().take(420).collect::<String>());
        }
    }

    /// Nothing went wrong, and no entry of the file beside the changed box
    /// came, went or leads elsewhere.
    fn moves_none_beside(&self) {
        self.told();
        assert!(self.wrong.is_empty(), "{} wrong", self.wrong.len());
        assert_eq!(self.moved[..3], [(0, 0); 3], "came, went, led elsewhere");
    }

    fn played(&mut self, more: played::Ways, dictations: played::Dictations) {
        self.dictations.to_rest += dictations.to_rest;
        for (without, ways) in dictations.changed {
            let all = self.dictations.changed.entry(without).or_default();
            all.extend(ways);
        }
        self.ways.events += more.events;
        self.ways.to_rest += more.to_rest;
        self.ways.begun += more.begun;
        self.ways.ignored += more.ignored;
    }

    fn note(&mut self, at: &str, what: &str, came: Result<Outcome, String>) {
        match came {
            Ok(Outcome::Stored(beside, played, dictations, moved)) => {
                self.moves(at, &moved);
                if played.ignored > 0 {
                    self.ignored.push(format!("{at}: {} times", played.ignored));
                }
                self.played(played, dictations);
                self.made += 1;
                for one in beside {
                    *self.known.entry((what.to_string(), one)).or_default() += 1;
                }
            }
            Ok(Outcome::ByTheLists) => {
                self.made += 1;
                self.by_the_lists += 1;
            }
            Ok(Outcome::Refused(code)) => {
                let refused = self.refused.entry(format!("{what}: {code}"));
                refused.or_default().push(at.to_string());
            }
            Err(why) => self.wrong.push(why),
        }
    }

    fn add(&mut self, other: Self) {
        self.played(other.ways, other.dictations);
        self.made += other.made;
        for (all, more) in self.moved.iter_mut().zip(other.moved) {
            all.0 += more.0;
            all.1 += more.1;
        }
        self.told.extend(other.told);
        self.ignored.extend(other.ignored);
        self.by_the_lists += other.by_the_lists;
        for (what, refused) in other.refused {
            self.refused.entry(what).or_default().extend(refused);
        }
        for (what, count) in other.known {
            *self.known.entry(what).or_default() += count;
        }
        self.wrong.extend(other.wrong);
    }
}

/// Goes through `changes` at every box of every workflow, and says how many
/// were made, refused by which code, and what is known to come to other boxes.
fn go_through(changes: fn(&Workflow, &Exit) -> Vec<(String, Edit)>) -> Tally {
    let threads = 3;
    let mut all = Tally::default();
    let mut entries = 0;
    for (name, settings, id) in all_settings() {
        let its = boxes(&settings, &id);
        entries += its.1.len();
        let (all_told, to_rest) = played::count_dictations(&its.0);
        println!("{name}: {all_told} ordinary dictations, {to_rest} to rest");
        assert!(
            to_rest * 2 > all_told,
            "{name}: few ordinary dictations end at rest"
        );
        assert_eq!(
            nobody_comes(&its.0),
            BTreeSet::new(),
            "{name}, before any change"
        );
        let drawn = its.0.exits.iter().filter(|one| its.1.contains_key(&one.id));
        let every: Vec<(&Exit, String, Edit)> = drawn
            .flat_map(|exit| {
                let command = if exit.on == On::Command {
                    "command "
                } else {
                    ""
                };
                let of_it = changes(&its.0, exit).into_iter();
                of_it.map(move |(what, edit)| (exit, format!("{command}{what}"), edit))
            })
            .collect();
        let part = |thread: usize| {
            let mut tally = Tally::default();
            for (exit, what, edit) in every.iter().skip(thread).step_by(threads) {
                let came = made_at(&settings, &id, &its, &exit.id, edit);
                let to = match edit {
                    Edit::SetTarget { to, .. } => format!(" to {to:?}"),
                    _ => String::new(),
                };
                tally.note(
                    &format!("{name}, {what} at {}{to}", exit.id),
                    what,
                    came.map_err(|why| format!("{name}, {} {what}: {why}", exit.id)),
                );
            }
            tally
        };
        std::thread::scope(|scope| {
            let runs: Vec<_> = (0..threads)
                .map(|at| {
                    let part = &part;
                    scope.spawn(move || part(at))
                })
                .collect();
            for run in runs {
                all.add(run.join().expect("a part"));
            }
        });
    }
    let refused: usize = all.refused.values().map(Vec::len).sum();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for one in &all.wrong {
        let words = one.split(' ').filter(|word| !word.starts_with('x'));
        let kind = words.collect::<Vec<_>>().join(" ");
        *kinds.entry(kind.chars().take(230).collect()).or_default() += 1;
    }
    println!(
        "played beside each other: {:?}, {} dictations to rest",
        all.ways, all.dictations.to_rest
    );
    for (without, ways) in &all.dictations.changed {
        println!("DICTATIONS WITHOUT {without}: {}", ways.len());
        for way in ways.iter().collect::<BTreeSet<_>>() {
            println!("  BY {way}");
        }
    }
    println!("wrong, by kind: {kinds:#?}");
    println!(
        "{entries} entries: made {}, {} of them the lists', refused {refused}, wrong {}\n\
         beside: {:#?}",
        all.made,
        all.by_the_lists,
        all.wrong.len(),
        all.known
    );
    all
}

#[test]
fn what_a_box_does_changes_for_it_alone_and_runs() {
    let tally = go_through(|_, exit| changes_of_steps(exit));
    assert!(tally.made > 0);
    tally.moves_none_beside();
}

#[test]
fn where_a_box_leads_its_key_and_its_going_leave_the_others_as_they_are() {
    let tally = go_through(other_changes);
    assert!(tally.made > 0);
    tally.moves_none_beside();
}

#[test]
fn a_box_more_leaves_the_others_as_they_are() {
    let tally = go_through(boxes_more);
    assert!(tally.made > 0);
    tally.moves_none_beside();
}

/// Two changes at random, one upon the other, at any boxes: the second leaves
/// every other entry as the first left it, and every ordinary dictation comes to
/// rest as before, and another begins there.
#[test]
fn a_second_change_leaves_the_others_as_the_first_left_them() {
    const PAIRS: usize = 120;
    let mut numbers = Numbers(0x5eed_2026_1229);
    for (name, settings, id) in all_settings() {
        let mut tally = Tally::default();
        let mut pick = |its: &(Workflow, BTreeMap<String, AsTold>)| {
            let (workflow, told) = its;
            let mut drawn = workflow.exits.clone();
            drawn.retain(|one| told.contains_key(&one.id));
            let exit = drawn[numbers.below(drawn.len())].clone();
            let mut all = changes_of_steps(&exit);
            all.extend(other_changes(workflow, &exit));
            all.extend(boxes_more(workflow, &exit));
            let (what, edit) = all[numbers.below(all.len())].clone();
            (exit.id, what, edit)
        };
        let its = boxes(&settings, &id);
        let mut tries = 0;
        while tally.made < PAIRS && tries < 40 * PAIRS {
            tries += 1;
            let (at, what, edit) = pick(&its);
            let mut next = settings.clone();
            if edit_layer(&mut next, &id, &edit, platform()).is_err() {
                continue;
            }
            settle(&mut next, platform(), None);
            if note(&next, &id).lossless {
                continue;
            }
            let first = format!("{name}, {what} at {at}");
            let its = boxes(&next, &id);
            let (at, what, edit) = pick(&its);
            let came = made_at(&next, &id, &its, &at, &edit);
            let row = format!("{first}, then {what} at {at}");
            tally.note(&row, &what, came.map_err(|why| format!("{row}: {why}")));
        }
        println!("{name}: {} pairs made of {tries}", tally.made);
        assert!(tally.made * 2 > PAIRS, "{name}: {} pairs", tally.made);
        tally.moves_none_beside();
    }
}

/// A command from outside ends a recording by an entry of the lists it shares
/// with others, so what it does can't change for itself. The refusal says that
/// it is the command's, and nothing is stored.
#[test]
fn what_a_command_does_is_refused_by_a_code_of_its_own() {
    let mut refused = 0;
    for (name, settings, id) in all_settings() {
        let (made, _) = what_runs(&settings, &id);
        let groups = crate::workflow::edit::of_end::end_groups(&made.workflow, &made);
        let commands = made
            .workflow
            .exits
            .iter()
            .filter(|exit| exit.on == On::Command);
        for exit in commands.filter(|exit| groups.contains_key(&exit.id)) {
            let mut others = groups.iter().filter(|(other, _)| **other != exit.id);
            let shared = others.any(|(_, group)| Some(group) == groups.get(&exit.id));
            let mut steps = exit.steps.clone();
            steps.push(Step::type_text("!"));
            let edit = Edit::SetStepsOfEnd {
                exit: exit.id.clone(),
                steps,
            };
            let mut next = settings.clone();
            let done = edit_layer(&mut next, &id, &edit, platform());
            let code = done.err().map(|refused| refused.code);
            let own = format!("command-actions:{}", exit.id);
            assert_eq!(code, shared.then_some(own), "{name}");
            if shared {
                refused += 1;
                assert_eq!(
                    serde_json::to_value(&next).unwrap(),
                    serde_json::to_value(&settings).unwrap()
                );
            }
        }
    }
    assert!(refused > 0);
}

/// Two boxes of one end, by the lists: a text typed after at one of them, and
/// that one has an end of its own, with the other as it was.
#[test]
fn one_of_two_boxes_of_an_end_gets_an_end_of_its_own() {
    let settings = with_template(Template::OneKeyTapPostProcesses);
    let (made, _) = what_runs(&settings, DEFAULT_PROFILE_ID);
    let ends = |made: &Made| -> Vec<Exit> {
        let exits = made.workflow.exits.iter();
        exits
            .filter(|exit| exit.on != On::Command)
            .filter(|exit| matches!(made.origins.get(&exit.id), Some(Origin::Ends(_))))
            .cloned()
            .collect()
    };
    for exit in ends(&made) {
        let mut next = settings.clone();
        let mut steps = exit.steps.clone();
        let mut text = Step::of(Action::TypeText);
        text.text = Some("!".to_string());
        steps.push(text);
        let id = exit.id.clone();
        let edit = Edit::SetStepsOfEnd { exit: id, steps };
        edit_layer(&mut next, DEFAULT_PROFILE_ID, &edit, platform()).unwrap();
        let (now, source) = what_runs(&next, DEFAULT_PROFILE_ID);
        assert_eq!(source, Source::Stored);
        let groups = crate::workflow::edit::of_end::end_groups(&now.workflow, &now);
        let mine = groups.get(&exit.id);
        assert!(mine.is_some());
        let alike = groups.values().filter(|group| Some(*group) == mine).count();
        assert_eq!(alike, 1, "{} is coupled with another", exit.id);
        // Read apart from the same end after a spoken instruction.
        let were = crate::workflow::edit::of_end::end_groups(&made.workflow, &made);
        let with_it = were.values().filter(|one| Some(*one) == were.get(&exit.id));
        let own = Origin::Ends(EndChoice::OfBox(exit.id.clone()));
        if with_it.count() > 1 {
            assert_eq!(now.origins.get(&exit.id), Some(&own));
        }
    }
}

/// A file made by hand, with a state nothing leads to: one box more, out of a
/// state of its own. As it is loaded the lists' workflow runs in its place, and
/// the file stays as it was.
#[test]
fn a_file_with_a_state_nothing_leads_to() {
    for (name, settings, id) in all_settings() {
        let (made, _) = what_runs(&settings, &id);
        let end = made.workflow.exits.iter().find(|exit| {
            exit.on == On::Press && matches!(made.origins.get(&exit.id), Some(Origin::Ends(_)))
        });
        let end = end.expect("an end").clone();
        let steps = [end.steps.clone(), vec![Step::type_text("!")]].concat();
        let exit = end.id.clone();
        let mut next = settings.clone();
        edit_layer(
            &mut next,
            &id,
            &Edit::SetStepsOfEnd { exit, steps },
            platform(),
        )
        .unwrap();
        settle(&mut next, platform(), None);
        assert_eq!(what_runs(&next, &id).1, Source::Stored);
        let values = next.default_values.as_mut().unwrap();
        let stored = values.workflow.as_mut().unwrap();
        let exits = stored["exits"].as_array_mut().unwrap();
        let mut more = exits
            .iter()
            .find(|exit| exit["id"] == json!(end.id))
            .unwrap()
            .clone();
        more["id"] = json!("x900");
        more["from"] = json!(90);
        more["keys"] = json!("f9");
        exits.push(more);
        let by_hand = stored.clone();
        settle(&mut next, platform(), None);
        let (runs, source) = what_runs(&next, &id);
        let kept = layer(&next, &id).workflow == Some(by_hand);
        let there = runs.workflow.exits.iter().any(|exit| exit.id == "x900");
        assert_eq!(
            (source, kept, there),
            (Source::Lists, true, false),
            "{name}"
        );
    }
}
