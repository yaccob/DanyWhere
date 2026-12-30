//! A box changed on the page "Workflow", which stores it as it is drawn, and
//! then the choice when a dictation is post-processed: it changes how the ends
//! post-process and nothing else, also where a state isn't come to any more or
//! a box doesn't run, and the choice of before brings the same file back.

use super::*;
use crate::settings::PostProcessMode::{self, Always, WithInstructionKey};
use crate::workflow::edit::bare;
use crate::workflow::page;
use crate::workflow::tests::users_keys::users_keys;
use crate::workflow::view::END_NOT_ON_LINUX;

const D: &str = DEFAULT_PROFILE_ID;

/// The factory's workflow in the defaults, and one of many keys with a spoken
/// instruction, each with the choices it takes.
fn bases() -> Vec<(&'static str, AppSettings, Vec<PostProcessMode>)> {
    let factory = three_profiles();
    let mut keys = users_keys();
    keys.hold_keys.truncate(1);
    keys.post_process_mode = WithInstructionKey;
    let mut many = three_profiles_before();
    let defaults = many.default_values.as_mut().unwrap();
    defaults.start_keys = keys.start_keys;
    defaults.hold_keys = keys.hold_keys;
    defaults.end_keys = keys.end_keys;
    defaults.instruction_keys = keys.instruction_keys;
    defaults.post_process_mode = keys.post_process_mode;
    crate::profile_layers::propagate(&mut many);
    settle(&mut many, platform(), None);
    vec![
        ("the factory's", factory, vec![Always, WithInstructionKey]),
        ("many keys", many, vec![Always]),
    ]
}

const FEW: [&str; 3] = [
    "a start taken away",
    "an end led to rest",
    "an end led to a new state",
];

/// The changes a person makes at one box, as the page sends them.
fn changes(settings: &AppSettings) -> Vec<(&'static str, Value)> {
    let read = page::editing(settings, &Scope::Defaults, platform()).unwrap();
    let presses = || read.exits.iter().filter(|exit| exit.on == "press");
    let does = |exit: &page::EditableExit, action: &str| {
        let mut steps = exit.steps.as_array().unwrap().iter();
        steps.any(|step| step["do"] == json!(action))
    };
    let starts: Vec<_> = presses()
        .filter(|exit| exit.from == REST && does(exit, "start_recording"))
        .collect();
    let end = presses()
        .find(|exit| exit.from != REST && does(exit, "stop_recording"))
        .unwrap();
    let gone = |id: &str| json!({ "op": "remove_exit", "exit": id });
    let all_gone: Vec<Value> = starts.iter().map(|exit| gone(&exit.id)).collect();
    let key = |id: &str| json!({ "op": "set_event", "exit": id, "on": "press", "keys": "f15" });
    vec![
        ("a start taken away", gone(&starts[0].id)),
        (
            "every start taken away",
            json!({ "op": "several", "edits": all_gone }),
        ),
        ("another key for a start", key(&starts[0].id)),
        ("another key for an end", key(&end.id)),
        ("an end taken away", gone(&end.id)),
        (
            "an end led to rest",
            json!({ "op": "set_target", "exit": end.id, "to": { "circle": REST } }),
        ),
        (
            "an end led to a new state",
            json!({ "op": "several", "edits": [
                { "op": "set_target", "exit": end.id, "to": { "new": 0 } },
                { "op": "add_exit", "from": { "new": 0 }, "on": "press", "keys": "f16",
                  "to": { "circle": REST }, "steps": [], "like": null },
            ]}),
        ),
    ]
}

fn stored(memory: &MemoryFile) -> Workflow {
    workflow_of(&layer(&crate::settings::load(memory), D))
}

fn choose(memory: &MemoryFile, mode: PostProcessMode) -> Result<(), String> {
    let mode = serde_json::to_value(mode).unwrap();
    let field = "post_process_mode";
    crate::settings::update(memory, |settings| {
        crate::profile_layers::set_value(settings, &Scope::Defaults, field, mode)
    })
    .map(|_| ())
}

/// `workflow` without how its boxes post-process.
fn without_post_processing(workflow: &Workflow) -> Workflow {
    let mut workflow = bare(workflow);
    for exit in &mut workflow.exits {
        exit.steps.retain(|step| {
            use Action::{CheckNames, PostProcess, PostProcessWithInstruction};
            let of_it = [PostProcess, PostProcessWithInstruction, CheckNames];
            !of_it.contains(&step.action)
        });
        exit.pieces = None;
    }
    workflow
}

/// The ends of `workflow` that don't post-process.
fn plain_ends(workflow: &Workflow) -> usize {
    let does = |exit: &crate::workflow::Exit, action| exit.steps.iter().any(|s| s.action == action);
    let ends = workflow
        .exits
        .iter()
        .filter(|exit| does(exit, Action::StopRecording) && does(exit, Action::Recognize));
    ends.filter(|exit| {
        !does(exit, Action::PostProcess) && !does(exit, Action::PostProcessWithInstruction)
    })
    .count()
}

#[test]
fn a_choice_beside_a_changed_box_changes_no_other_and_comes_back() {
    changes_no_other("the factory's", |_| true);
}

#[test]
fn a_choice_beside_a_changed_box_of_a_large_workflow_changes_no_other() {
    changes_no_other("many keys", |what| FEW.contains(&what));
}

fn changes_no_other(which: &str, asked: impl Fn(&str) -> bool) {
    let mut told = Vec::new();
    for (base, settings, modes) in bases() {
        if base != which {
            continue;
        }
        // As many as the lists leave so with the choice, where nothing is drawn.
        let plain = |mode: PostProcessMode| {
            let memory = MemoryFile::holding(serde_json::to_value(&settings).unwrap());
            choose(&memory, mode).unwrap();
            plain_ends(&stored(&memory))
        };
        for (what, change) in changes(&settings) {
            if !asked(what) {
                continue;
            }
            for mode in &modes {
                let place = format!("{base}, {what}, then {mode:?}");
                let memory = MemoryFile::holding(serde_json::to_value(&settings).unwrap());
                let edited = crate::settings::update(&memory, |settings| {
                    page::edit(settings, &Scope::Defaults, &change, platform()).map(|_| ())
                });
                match edited {
                    Ok(_) => {}
                    // Such an end would never be heard on Linux.
                    Err(code) if code.starts_with(END_NOT_ON_LINUX) => continue,
                    Err(code) => panic!("setup: {base}, {what}: {code}"),
                }
                let drawn = stored(&memory);
                let first = layer(&crate::settings::load(&memory), D).post_process_mode;
                if let Err(code) = choose(&memory, *mode) {
                    told.push(format!("{place}: refused, {code}"));
                    continue;
                }
                let now = stored(&memory);
                if without_post_processing(&now) != without_post_processing(&drawn) {
                    told.push(format!("{place}: another drawing"));
                }
                if *mode == Always && plain_ends(&now) > plain(*mode) {
                    told.push(format!("{place}: {} ends don't", plain_ends(&now)));
                }
                choose(&memory, first).unwrap_or_else(|code| panic!("{place}, back: {code}"));
                if stored(&memory) != drawn {
                    told.push(format!("{place}, and back: another file"));
                }
            }
        }
    }
    assert!(told.is_empty(), "{} wrong: {told:#?}", told.len());
}
