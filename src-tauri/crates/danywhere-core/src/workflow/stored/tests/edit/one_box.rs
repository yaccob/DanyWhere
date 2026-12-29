//! A change of a box changes that box alone, and what is stored runs: every
//! change at every box of the three templates, through the real core. With
//! `DANYWHERE_TEST_WORKFLOWS` naming a settings file, its layers too.

use super::*;
use crate::end_keys::EndChoice;
use crate::workflow::edit::{origins_of, LIKE};
use crate::workflow::model::PiecesOverride;
use crate::workflow::templates::Template;
use crate::workflow::Exit;
use std::collections::{BTreeMap, HashMap};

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

/// The settings to go through, each with the layer changed in it.
fn all_settings() -> Vec<(String, AppSettings, String)> {
    let mut all: Vec<(String, AppSettings, String)> = Template::ALL
        .into_iter()
        .map(|template| {
            let settings = with_template(template);
            let id = DEFAULT_PROFILE_ID.to_string();
            (format!("{template:?}"), settings, id)
        })
        .collect();
    if let Ok(path) = std::env::var("DANYWHERE_TEST_WORKFLOWS") {
        let text = std::fs::read_to_string(path).expect("the settings file");
        let value: Value = serde_json::from_str(&text).expect("its JSON");
        let memory = MemoryFile::holding(value.get("settings").cloned().unwrap_or(value));
        let settings = crate::settings::load(&memory);
        let mut ids = vec![DEFAULT_PROFILE_ID.to_string()];
        ids.extend(settings.profiles.iter().map(|profile| profile.id.clone()));
        for (at, id) in ids.into_iter().enumerate() {
            if what_runs(&settings, &id).1 == Source::Stored {
                all.push((format!("layer {at}"), settings.clone(), id));
            }
        }
    }
    all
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

/// Every other change of `exit` of `workflow`: led to other states and to a new
/// one, another key, and taken away.
fn other_changes(workflow: &Workflow, exit: &Exit) -> Vec<(String, Edit)> {
    let id = || exit.id.clone();
    let mut all: Vec<(String, Edit)> = workflow
        .circle_numbers()
        .into_iter()
        .filter(|circle| *circle != exit.to)
        // Rest, its own state and a few more: every state would be hours.
        .filter(|circle| *circle == REST || *circle == exit.from || circle % 7 == 3)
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

/// What a box is, whatever it is numbered: its event, key and time, what it
/// does and which end it stands for.
fn told_of(exit: &Exit, origins: &HashMap<String, Origin>) -> String {
    json!([exit.on, exit.keys, exit.ms, exit.steps, exit.pieces, exit.extra.get(LIKE),
        origins.get(&exit.id)])
    .to_string()
}

/// The boxes of layer `id` a person drew or can draw at: without those out of
/// a state that only waits for a release, which comes and goes with the box
/// before it.
fn boxes(settings: &AppSettings, id: &str) -> (Workflow, BTreeMap<String, String>) {
    let (made, _) = what_runs(settings, id);
    let waits = crate::workflow::complete::changing::waits(&made.workflow);
    let origins = origins_of(&made.workflow, &made);
    let exits = made.workflow.exits.iter();
    let told = exits
        .filter(|exit| !waits.contains(&exit.from))
        .map(|exit| (exit.id.clone(), told_of(exit, &origins)))
        .collect();
    (made.workflow, told)
}

/// Makes `edit` at box `exit` of layer `id`: the code it is refused with, or
/// what went wrong.
fn made_at(
    settings: &AppSettings,
    id: &str,
    (before, was): &(Workflow, BTreeMap<String, String>),
    exit: &str,
    edit: &Edit,
) -> Result<Option<String>, String> {
    let mut next = settings.clone();
    let told = match edit_layer(&mut next, id, edit, platform()) {
        Err(refused) => {
            return Ok(Some(
                refused.code.split(':').take(2).collect::<Vec<_>>().join(":"),
            ))
        }
        Ok(done) => done.told,
    };
    settle(&mut next, platform(), None);
    let (made, source) = what_runs(&next, id);
    if source != Source::Stored {
        return Err("stored, but the lists' workflow runs".to_string());
    }
    let (_, is) = boxes(&next, id);
    // Where the lists say it the boxes may have other names.
    if note(&next, id).lossless {
        return Ok(None);
    }
    let gone: Vec<String> = match told {
        Told::RemovedWith { exits, .. } => exits,
        _ => Vec::new(),
    };
    let drawn: Vec<&Exit> = before.exits.iter().filter(|one| was.contains_key(&one.id)).collect();
    for one in drawn.iter().filter(|one| one.id != exit) {
        match is.get(&one.id) {
            Some(now) if *now == was[&one.id] => {}
            Some(now) => return Err(format!("{} is {now}, was {}", one.id, was[&one.id])),
            None if gone.contains(&one.id) => {}
            None => return Err(format!("{} went untold", one.id)),
        }
    }
    let new = is.keys().find(|id| !was.contains_key(*id));
    if let Some(new) = new {
        return Err(format!("{new} came"));
    }
    let ends = made.workflow.exits.iter().find(|one| one.id == exit);
    let steps = match edit {
        Edit::SetStepsOfEnd { steps, .. } => steps,
        _ => return Ok(None),
    };
    let Some(ends) = ends.filter(|one| one.steps == *steps) else {
        return Err("the box doesn't say what was asked".to_string());
    };
    // The dictation's end carries out what the box says.
    if let Some(Origin::Ends(end)) = made.origins.get(exit) {
        let phases = crate::workflow::checks::phases_of(&made.workflow);
        let phase = phases.get(&ends.from);
        let spoken = phase == Some(&crate::workflow::checks::Phase::Instruction);
        let carried = end_steps(
            &layer(&next, id),
            end,
            spoken,
            next.hold_threshold_ms,
            platform(),
            next.keyboard_implementation,
        );
        let says = crate::workflow::edit::as_carried_out(&ends.steps);
        if carried.map(|carried| carried.steps) != Some(says.to_vec()) {
            return Err(format!("the end as {end:?} carries out something else"));
        }
    }
    Ok(None)
}

/// Goes through `changes` at every box of every workflow; how many were made
/// and how many refused, by their code.
fn go_through(changes: fn(&Workflow, &Exit) -> Vec<(String, Edit)>) -> (usize, usize) {
    let (mut made, mut wrong) = (0, Vec::new());
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    for (name, settings, id) in all_settings() {
        let all = boxes(&settings, &id);
        let (workflow, drawn) = &all;
        for exit in workflow.exits.iter().filter(|one| drawn.contains_key(&one.id)) {
            let command = if exit.on == On::Command { "command " } else { "" };
            for (what, edit) in changes(workflow, exit) {
                match made_at(&settings, &id, &all, &exit.id, &edit) {
                    Ok(None) => made += 1,
                    Ok(Some(code)) => {
                        *refused.entry(format!("{command}{what}: {code}")).or_default() += 1;
                    }
                    Err(why) => wrong.push(format!("{name}, {} {command}{what}: {why}", exit.id)),
                }
            }
        }
    }
    let count: usize = refused.values().sum();
    println!("made {made}, refused {count}: {refused:#?}");
    let shown: Vec<&String> = wrong.iter().take(25).collect();
    assert!(wrong.is_empty(), "{} wrong: {shown:#?}", wrong.len());
    (made, count)
}

#[test]
fn what_a_box_does_changes_for_it_alone_and_runs() {
    let (made, _) = go_through(|_, exit| changes_of_steps(exit));
    assert!(made > 0);
}

#[test]
fn where_a_box_leads_its_key_and_its_going_leave_the_others_as_they_are() {
    let (made, _) = go_through(other_changes);
    assert!(made > 0);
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
        let was_alone = !made
            .origins
            .iter()
            .any(|(id, end)| *id != exit.id && Some(end) == made.origins.get(&exit.id));
        let own = Origin::Ends(EndChoice::OfBox(exit.id.clone()));
        if !was_alone {
            assert_eq!(now.origins.get(&exit.id), Some(&own));
        }
    }
}
