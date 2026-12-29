//! A workflow a person drew, with states and boxes no list can make, and
//! then each setting that comes to it through the lists of keys or the
//! choice when a dictation is post-processed: the change is in it
//! afterwards, and nothing it doesn't name is any other. Where it can't be
//! said in the drawing, the change is refused and nothing is stored.

use super::*;
use crate::end_keys::{EndChoice, EndKey};
use crate::settings::PostProcessMode;
use crate::workflow::checks::phases_of;
use crate::workflow::complete::changing::older;
use crate::workflow::edit::HOLD_MS_MIN;
use crate::workflow::tests::users_keys::users_keys;
use crate::workflow::{Exit, TOGGLE};

mod complete_too;
mod unasked;

const D: &str = DEFAULT_PROFILE_ID;

fn scope_of(id: &str) -> Scope {
    match id {
        D => Scope::Defaults,
        id => Scope::Profile { id: id.to_string() },
    }
}

/// The settings with the user's keys in the defaults, some hold keys fewer
/// (each doubles the states), with an instruction
/// key only where `instruction`, and the profiles of [`three_profiles_before`].
fn with_keys(mode: PostProcessMode, instruction: bool) -> MemoryFile {
    let mut keys = users_keys();
    let few = ["hold_ctrl_space", "hold_space", "hold_ctrl_return"];
    keys.hold_keys
        .retain(|hold| few.contains(&hold.id.as_str()));
    with_these(keys, mode, instruction)
}

fn with_these(mut keys: ProfileValues, mode: PostProcessMode, instruction: bool) -> MemoryFile {
    let memory = MemoryFile::holding(serde_json::to_value(three_profiles_before()).unwrap());
    let _ = crate::settings::load(&memory);
    keys.post_process_mode = mode;
    if !instruction {
        keys.instruction_keys.clear();
    }
    let keys = serde_json::to_value(keys).unwrap();
    crate::settings::update(&memory, |settings| {
        for field in LISTS.iter().chain(&["post_process_mode"]) {
            put(settings, D, field, &keys[*field]);
        }
        Ok(())
    })
    .unwrap();
    memory
}

/// Gives `field` of layer `id` the value `value`, as its own command does,
/// but for what Linux asks of a list there: these keys are a Mac's.
fn put(settings: &mut AppSettings, id: &str, field: &str, value: &Value) {
    let with = |values: &ProfileValues| -> ProfileValues {
        let mut fields = serde_json::to_value(values).unwrap();
        fields[field] = value.clone();
        serde_json::from_value(fields).unwrap()
    };
    let mut defaults = settings.default_values.clone().unwrap();
    if id == D {
        defaults = with(&defaults);
        settings.default_values = Some(defaults);
    } else {
        let mut profiles = settings.profiles.iter_mut();
        let profile = profiles.find(|profile| profile.id == id).unwrap();
        profile.values = with(&profile.values);
        crate::profile_layers::own_where_different(profile, &defaults, field);
    }
    crate::profile_layers::propagate(settings);
}

/// Draws in layer `id` what no list can say: two states of their own
/// between recordings, one behind the other, with names; a recording that
/// starts out of the second one, by a key and by a command from outside; a
/// name for the state it leads to; a box with a hold time of its own; and
/// the end `space` puts the text onto the clipboard.
fn draw(memory: &MemoryFile, id: &str) {
    let workflow = workflow_of(&layer(&crate::settings::load(memory), id));
    let start = workflow
        .exits_from(REST)
        .find(|exit| exit.on == On::Command && exit.steps[0].action == Action::StartRecording)
        .unwrap()
        .clone();
    let into = |to: Target, from: Target, on: On, keys: &str, steps: Vec<Step>| Edit::AddExit {
        from,
        on,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        like: (!steps.is_empty()).then(|| start.id.clone()),
        steps,
    };
    let rest = Target::Circle(REST);
    let text = Target::Circle(start.to);
    let record = || start.steps.clone();
    let name = |circle: Target, name: &str| Edit::SetCircleName {
        circle,
        name: Some(name.to_string()),
    };
    change_stored(
        memory,
        id,
        Edit::Several {
            edits: vec![
                into(Target::New(1), rest, On::Press, "f9", vec![]),
                into(Target::New(2), Target::New(1), On::Press, "f10", vec![]),
                into(rest, Target::New(1), On::Press, "f9", vec![]),
                into(rest, Target::New(2), On::Press, "f9", vec![]),
                into(text, Target::New(2), On::Press, "f8", record()),
                into(text, Target::New(2), On::Command, TOGGLE, record()),
                name(Target::New(1), "Desk"),
                name(Target::New(2), "Second level"),
                name(text, "Dictating"),
            ],
        },
    );
    let timed = workflow.exits.iter().find(|exit| exit.on == On::Time);
    let timed = timed.unwrap().id.clone();
    let ms = Some(HOLD_MS_MIN + 7);
    change_stored(memory, id, Edit::SetExitMs { exit: timed, ms });
    let settings = crate::settings::load(memory);
    let (made, _) = what_runs(&settings, id);
    let space = made.workflow.exits.iter().find(|exit| {
        exit.from == start.to && made.origins.get(&exit.id) == Some(&ends_with("space"))
    });
    let mut steps = space.expect("setup: the end").steps.clone();
    for step in &mut steps {
        if step.action == Action::Insert {
            step.action = Action::Clipboard;
        }
    }
    steps.retain(|step| step.action != Action::TypeText);
    let exit = space.unwrap().id.clone();
    change_stored(memory, id, Edit::SetStepsOfEnd { exit, steps });
    let settings = crate::settings::load(memory);
    assert_eq!(what_runs(&settings, id).1, Source::Stored, "setup: runs");
    assert!(!note(&settings, id).lossless, "setup: the lists say it");
}

fn drawn(id: &str, mode: PostProcessMode, instruction: bool) -> MemoryFile {
    let memory = with_keys(mode, instruction);
    draw(&memory, id);
    memory
}

fn ends_with(id: &str) -> Origin {
    Origin::Ends(EndChoice::Key(id.to_string()))
}

/// What runs in layer `id`, which has to be the stored workflow, as the
/// person drew it: without the circles that wait for a release where it is
/// complete, which are what completing the drawing makes.
fn runs_drawn(memory: &MemoryFile, id: &str) -> Made {
    let (made, source) = what_runs(&crate::settings::load(memory), id);
    assert_eq!(source, Source::Stored, "the lists' workflow runs in {id}");
    let workflow = older(&made.workflow);
    assert!(
        same_shape(&made.workflow, &workflow),
        "{id}: a circle that waits doesn't fit what leads there"
    );
    Made { workflow, ..made }
}

fn stored(memory: &MemoryFile, id: &str) -> Value {
    of_layer(&crate::settings::load(memory), id)
        .unwrap()
        .clone()
}

/// How a workflow differs from the one before a change.
#[derive(Default)]
struct Differs {
    /// The boxes changed, before and after.
    changed: Vec<(Exit, Exit)>,
    added: Vec<Exit>,
    removed: Vec<Exit>,
}

/// What of layer `id` another workflow is than in `before`, box by box;
/// everything beside the boxes has to be the same.
fn differs(before: &Made, now: &Made) -> Differs {
    let beside = |made: &Made| {
        let mut workflow = crate::workflow::edit::bare(&made.workflow);
        workflow.exits.clear();
        workflow
    };
    assert_eq!(beside(before), beside(now), "names, times or defaults");
    let of = |made: &Made, id: &str| {
        let mut exits = made.workflow.exits.iter();
        exits.find(|exit| exit.id == id).cloned()
    };
    let mut told = Differs::default();
    for exit in &before.workflow.exits {
        match of(now, &exit.id) {
            None => told.removed.push(exit.clone()),
            Some(is) if is != *exit => told.changed.push((exit.clone(), is)),
            Some(_) => {}
        }
        if of(now, &exit.id).is_some() {
            assert_eq!(
                before.origins.get(&exit.id),
                now.origins.get(&exit.id),
                "{} stands for something else",
                exit.id
            );
        }
    }
    let exits = now.workflow.exits.iter();
    told.added = exits
        .filter(|exit| of(before, &exit.id).is_none())
        .cloned()
        .collect();
    told
}

fn post_processes(exit: &Exit) -> bool {
    exit.steps.iter().any(|step| {
        matches!(
            step.action,
            Action::PostProcess | Action::PostProcessWithInstruction
        )
    })
}

/// `exit` without its post-processing.
fn without_post_processing(exit: &Exit) -> Exit {
    let mut exit = exit.clone();
    exit.steps.retain(|step| step.action != Action::PostProcess);
    exit
}

fn set(memory: &MemoryFile, id: &str, field: &str, value: Value) -> Result<(), String> {
    crate::settings::update(memory, |settings| {
        put(settings, id, field, &value);
        Ok(())
    })
    .map(|_| ())
}

fn set_mode(memory: &MemoryFile, id: &str, mode: PostProcessMode) -> Result<(), String> {
    set(
        memory,
        id,
        "post_process_mode",
        serde_json::to_value(mode).unwrap(),
    )
}

/// Layer `id`'s own entries of `list` as `change` leaves them.
fn change_list(
    memory: &MemoryFile,
    id: &str,
    list: &str,
    change: impl FnOnce(&mut Vec<Value>),
) -> Result<(), String> {
    let values = serde_json::to_value(layer(&crate::settings::load(memory), id)).unwrap();
    let mut entries = values[list].as_array().unwrap().clone();
    change(&mut entries);
    set(memory, id, list, Value::Array(entries))
}

/// A new end shortcut, with what is appended as the end `like` has it.
fn new_end(shortcut: &str, append_text: &str, post_processes: bool) -> Value {
    serde_json::to_value(EndKey {
        id: "added".to_string(),
        shortcut: shortcut.to_string(),
        append_text: append_text.to_string(),
        post_processes,
        ..EndKey::default()
    })
    .unwrap()
}

/// Refused, and the settings as they were.
fn refused(memory: &MemoryFile, what: &str, change: impl FnOnce() -> Result<(), String>) {
    let before = serde_json::to_value(crate::settings::load(memory)).unwrap();
    assert!(change().is_err(), "{what} isn't refused");
    let after = serde_json::to_value(crate::settings::load(memory)).unwrap();
    assert!(before == after, "{what} is refused and changed something");
}

/// The defaults, a profile that follows them, and a profile with a drawing
/// of its own whose lists follow the defaults: each as (where it was drawn,
/// where it is changed, where it is read).
const PLACES: [(&str, &str, &str); 5] = [
    (D, D, D),
    (D, D, FOLLOWS),
    (FOLLOWS, FOLLOWS, FOLLOWS),
    (FOLLOWS, D, FOLLOWS),
    (D, FOLLOWS, FOLLOWS),
];

use PostProcessMode::{Always, Never, WithInstructionKey};

// ---- when a dictation is post-processed ---------------------------------------

#[test]
fn always_adds_the_post_processing_to_the_ends_without_it_and_changes_nothing_else() {
    for (at, change, read) in PLACES {
        let memory = drawn(at, WithInstructionKey, true);
        let before = runs_drawn(&memory, read);
        set_mode(&memory, change, Always).unwrap();
        let now = runs_drawn(&memory, read);
        let told = differs(&before, &now);
        assert!(told.added.is_empty() && told.removed.is_empty(), "{read}");
        assert!(!told.changed.is_empty(), "nothing post-processes more");
        for (was, is) in &told.changed {
            assert!(!post_processes(was) && post_processes(is), "{}", was.id);
            assert_eq!(without_post_processing(is), *was, "{}", was.id);
        }
        for exit in &now.workflow.exits {
            if matches!(now.origins.get(&exit.id), Some(Origin::Ends(_))) {
                assert!(post_processes(exit), "{} doesn't", exit.id);
            }
        }
    }
}

#[test]
fn on_request_takes_only_the_post_processing_away_that_always_brought() {
    for (at, change, read) in PLACES {
        let memory = drawn(at, WithInstructionKey, true);
        let before = runs_drawn(&memory, read);
        set_mode(&memory, change, Always).unwrap();
        set_mode(&memory, change, WithInstructionKey).unwrap();
        let told = differs(&before, &runs_drawn(&memory, read));
        assert!(told.changed.is_empty(), "{read}: {}", told.changed.len());
        assert!(told.added.is_empty() && told.removed.is_empty());
    }
}

#[test]
fn never_takes_every_post_processing_away_where_no_spoken_instruction_is_drawn() {
    for (at, change, read) in PLACES {
        let memory = drawn(at, WithInstructionKey, false);
        let before = runs_drawn(&memory, read);
        set_mode(&memory, change, Never).unwrap();
        let now = runs_drawn(&memory, read);
        let told = differs(&before, &now);
        assert!(told.added.is_empty() && told.removed.is_empty(), "{read}");
        assert!(!now.workflow.exits.iter().any(post_processes));
        for (was, is) in &told.changed {
            assert_eq!(without_post_processing(was), *is, "{}", was.id);
        }
    }
}

/// "Never" takes no spoken instruction: the states that record one would go.
#[test]
fn never_is_refused_where_a_spoken_instruction_is_drawn() {
    for (at, change) in [(D, D), (FOLLOWS, FOLLOWS), (D, FOLLOWS)] {
        let memory = drawn(at, WithInstructionKey, true);
        refused(&memory, at, || set_mode(&memory, change, Never));
    }
}

/// A profile whose own drawing doesn't take a change of the defaults keeps
/// what it has, its keys and its choice too, as its own.
#[test]
fn a_profile_whose_drawing_doesn_t_take_a_change_of_the_defaults_keeps_what_it_has() {
    let memory = drawn(FOLLOWS, WithInstructionKey, true);
    let before = runs_drawn(&memory, FOLLOWS);
    set_mode(&memory, D, Never).unwrap();
    let told = differs(&before, &runs_drawn(&memory, FOLLOWS));
    assert!(told.changed.is_empty() && told.added.is_empty() && told.removed.is_empty());
    let settings = crate::settings::load(&memory);
    assert_eq!(layer(&settings, D).post_process_mode, Never);
    assert_eq!(
        layer(&settings, FOLLOWS).post_process_mode,
        WithInstructionKey
    );
    let profile = settings.profiles.iter().find(|p| p.id == FOLLOWS).unwrap();
    assert!(profile.own.contains("post_process_mode"));
    // And it stays so with the next change there.
    set_mode(&memory, D, Always).unwrap();
    let told = differs(&before, &runs_drawn(&memory, FOLLOWS));
    assert!(told.changed.is_empty() && told.added.is_empty() && told.removed.is_empty());
}

/// Draws in layer `id` what no choice makes: the end `return` post-processes
/// with a value of its own, `shift_space` not at all, and where the profile
/// post-processes on request, `hold_ctrl_space` does, which asks for none.
fn draw_post_processing(memory: &MemoryFile, id: &str) {
    let change = |origin: Origin, change: &dyn Fn(&mut Vec<Step>)| {
        let made = runs_drawn(memory, id);
        let phases = crate::workflow::checks::phases_of(&made.workflow);
        let exit = made.workflow.exits.iter().find(|exit| {
            made.origins.get(&exit.id) == Some(&origin)
                && phases.get(&exit.from) == Some(&crate::workflow::checks::Phase::Text)
        });
        let exit = exit.expect("setup: the end").clone();
        let mut steps = exit.steps.clone();
        change(&mut steps);
        if steps != exit.steps {
            change_stored(
                memory,
                id,
                Edit::SetStepsOfEnd {
                    exit: exit.id,
                    steps,
                },
            );
        }
    };
    let held = Origin::Ends(EndChoice::Held("hold_ctrl_space".to_string()));
    let mode = layer(&crate::settings::load(memory), id).post_process_mode;
    if mode != Never {
        change(ends_with("return"), &|steps| {
            let step = steps
                .iter_mut()
                .find(|step| step.action == Action::PostProcess);
            step.unwrap().earlier_dictations = Some(true);
        });
        change(ends_with("shift_space"), &|steps| {
            steps.retain(|step| step.action != Action::PostProcess)
        });
        change(held, &|steps| {
            if !steps.iter().any(|step| step.action == Action::PostProcess) {
                steps.insert(2, Step::of(Action::PostProcess));
            }
        });
    }
}

/// The choices one after the other, and back to the first.
const CHOICES: [&[PostProcessMode]; 7] = [
    &[Never, WithInstructionKey, Always, Never],
    &[Never, Always, WithInstructionKey, Never],
    &[WithInstructionKey, Always, WithInstructionKey],
    &[WithInstructionKey, Never, WithInstructionKey],
    &[WithInstructionKey, Never, Always, WithInstructionKey],
    &[Always, Never, WithInstructionKey, Always],
    &[Always, WithInstructionKey, Never, Always],
];

/// However many choices follow each other, all that is drawn stays, and with
/// the choice of before everything is as it was.
fn back_and_as_it_was(
    memory: &MemoryFile,
    id: &str,
    change: &str,
    read: &str,
    choices: &[PostProcessMode],
) {
    draw_post_processing(memory, id);
    let before = runs_drawn(memory, read);
    let was = workflow_of(&layer(&crate::settings::load(memory), read));
    for mode in &choices[1..] {
        set_mode(memory, change, *mode).unwrap();
        let now = runs_drawn(memory, read);
        let told = differs(&before, &now);
        assert!(told.added.is_empty() && told.removed.is_empty());
        for (was, is) in &told.changed {
            let (was, is) = (without_post_processing(was), without_post_processing(is));
            assert_eq!(was, is, "{mode:?}");
        }
        // With the first choice again an end does as it was drawn beside it.
        let exits = now.workflow.exits.iter().filter(|_| *mode != choices[0]);
        for exit in exits {
            if matches!(now.origins.get(&exit.id), Some(Origin::Ends(_))) {
                let does = post_processes(exit);
                assert!(*mode != Always || does, "{exit:?} doesn't");
                assert!(*mode != Never || !does, "{} does", exit.id);
            }
        }
    }
    let now = workflow_of(&layer(&crate::settings::load(memory), read));
    let bare = crate::workflow::edit::bare;
    assert!(bare(&now) == bare(&was), "{read} after {choices:?}");
}

#[test]
fn one_choice_after_the_other_and_back_leaves_everything_drawn() {
    for (at, change, read) in PLACES {
        for choices in CHOICES {
            let memory = drawn(at, choices[0], false);
            back_and_as_it_was(&memory, at, change, read, choices);
        }
    }
}

/// The large workflow it was found with, with all the user's keys.
#[test]
fn a_large_drawn_workflow_is_as_it_was_after_every_choice() {
    let memory = with_these(users_keys(), Never, false);
    draw(&memory, D);
    back_and_as_it_was(&memory, D, D, D, CHOICES[0]);
}

/// What was drawn beside the first choice is there again also where the
/// person changed something else in the diagram meanwhile.
#[test]
fn a_change_of_the_diagram_between_two_choices_loses_nothing_drawn_before() {
    let memory = drawn(D, WithInstructionKey, false);
    draw_post_processing(&memory, D);
    let before = runs_drawn(&memory, D);
    set_mode(&memory, D, Always).unwrap();
    let renamed = |from: &str, to: &str| Edit::RenameKey {
        from: from.to_string(),
        to: to.to_string(),
    };
    change_stored(&memory, D, renamed("f9", "f11"));
    set_mode(&memory, D, Never).unwrap();
    change_stored(&memory, D, renamed("f11", "f9"));
    set_mode(&memory, D, WithInstructionKey).unwrap();
    let told = differs(&before, &runs_drawn(&memory, D));
    assert!(told.changed.is_empty() && told.added.is_empty() && told.removed.is_empty());
}

/// What the person draws after a choice is theirs: the choice of before
/// doesn't take it back.
#[test]
fn a_box_drawn_anew_after_a_choice_stays_as_it_is_drawn_then() {
    let memory = drawn(D, WithInstructionKey, false);
    draw_post_processing(&memory, D);
    set_mode(&memory, D, Never).unwrap();
    set_mode(&memory, D, Always).unwrap();
    let made = runs_drawn(&memory, D);
    let exits = || made.workflow.exits.iter();
    let of_it = |exit: &&Exit| made.origins.get(&exit.id) == Some(&ends_with("return"));
    let exit = exits().find(of_it).unwrap().clone();
    let mut steps = exit.steps.clone();
    let step = steps
        .iter_mut()
        .find(|step| step.action == Action::PostProcess);
    step.unwrap().earlier_dictations = Some(false);
    let edit = Edit::SetStepsOfEnd {
        exit: exit.id.clone(),
        steps: steps.clone(),
    };
    change_stored(&memory, D, edit);
    set_mode(&memory, D, WithInstructionKey).unwrap();
    let now = runs_drawn(&memory, D);
    let now = now.workflow.exits.iter().find(|other| other.id == exit.id);
    assert_eq!(now.unwrap().steps, steps);
}

/// What of `workflow`'s boxes is remembered beside a choice.
fn remembered_at(memory: &MemoryFile, id: &str) -> Vec<String> {
    let noted = &stored(memory, id)[crate::workflow::stored::BESIDE_CHOICE];
    let boxes = noted.as_object().into_iter().flatten();
    boxes.map(|(id, _)| id.clone()).collect()
}

/// The memory is no second source: it goes with its box, and with another
/// drawing of it, and neither the run, the checks nor the page read it.
#[test]
fn what_is_remembered_goes_with_its_box_and_nothing_but_a_choice_reads_it() {
    let memory = drawn(D, WithInstructionKey, false);
    draw_post_processing(&memory, D);
    set_mode(&memory, D, Never).unwrap();
    let remembered = remembered_at(&memory, D);
    assert!(remembered.len() > 1, "setup: {remembered:?}");
    // Without it everything runs and shows the same.
    let settings = crate::settings::load(&memory);
    let mut without = settings.clone();
    let defaults = without.default_values.as_mut().unwrap();
    let workflow = defaults.workflow.as_mut().unwrap().as_object_mut();
    let field = crate::workflow::stored::BESIDE_CHOICE;
    assert!(workflow.unwrap().remove(field).is_some());
    let runs = |settings: &AppSettings| {
        let (made, source) = what_runs(settings, D);
        (
            crate::workflow::edit::bare(&made.workflow),
            made.origins,
            source,
        )
    };
    assert_eq!(runs(&settings), runs(&without));
    let view =
        |settings| crate::workflow::view::view(settings, &Scope::Defaults, platform(), false);
    assert!(view(&settings) == view(&without));

    // Removed boxes, and one that ends otherwise.
    let made = runs_drawn(&memory, D);
    let of = |id: &str| {
        let mut exits = made
            .workflow
            .exits
            .iter()
            .filter(|exit| remembered.contains(&exit.id));
        let key = Some(EndChoice::Key(id.to_string()));
        let exit = exits.find(|exit| {
            made.origins.get(&exit.id) == Some(&ends_with(id))
                || crate::workflow::edit::of_end::ended_as(exit) == key
        });
        exit.unwrap().clone()
    };
    let (gone, other) = (of("return"), of("shift_space"));
    change_stored(
        &memory,
        D,
        Edit::RemoveExit {
            exit: gone.id.clone(),
        },
    );
    let mut steps = other.steps.clone();
    steps.push(Step::with_key(Action::SendKey, "Tab"));
    let exit = other.id.clone();
    change_stored(&memory, D, Edit::SetStepsOfEnd { exit, steps });
    let left = remembered_at(&memory, D);
    assert!(!left.contains(&gone.id), "a removed box is remembered");
    assert!(
        !left.contains(&other.id),
        "a box that ends otherwise is remembered"
    );
}

// ---- the end shortcuts --------------------------------------------------------

#[test]
fn a_new_end_comes_where_the_other_ends_are_drawn_and_nothing_else_changes() {
    for (at, change, read) in PLACES {
        let memory = with_keys(WithInstructionKey, true);
        // All ends of the lists are alike in what they do with the text.
        draw(&memory, at);
        undraw_the_clipboard(&memory, at);
        let before = runs_drawn(&memory, read);
        change_list(&memory, change, "end_keys", |ends| {
            ends.push(new_end("f7", "{Tab}", false))
        })
        .unwrap();
        let now = runs_drawn(&memory, read);
        let told = differs(&before, &now);
        assert!(told.changed.is_empty() && told.removed.is_empty(), "{read}");
        let states = |made: &Made, of: &dyn Fn(&Origin) -> bool| {
            let exits =
                made.workflow.exits.iter().filter(|exit| {
                    exit.on == On::Press && made.origins.get(&exit.id).is_some_and(of)
                });
            let states: std::collections::BTreeSet<(u32, u32)> =
                exits.map(|exit| (exit.from, exit.to)).collect();
            states
        };
        let ends = |origin: &Origin| matches!(origin, Origin::Ends(EndChoice::Key(_)));
        assert!(!told.added.is_empty());
        assert_eq!(
            states(&now, &|origin| *origin == ends_with("added")),
            states(&before, &ends),
            "{read}"
        );
        for exit in &told.added {
            assert_eq!(exit.keys.as_deref(), Some("f7"));
            let last = exit.steps.last().unwrap();
            assert_eq!(last.action, Action::SendKey, "its own key after the text");
        }
        assert_eq!(told.added.len(), states(&before, &ends).len());
    }
}

/// Puts the end `space` back to inserting, as the others do.
fn undraw_the_clipboard(memory: &MemoryFile, id: &str) {
    let made = runs_drawn(memory, id);
    let exit = made.workflow.exits.iter().find(|exit| {
        exit.steps
            .iter()
            .any(|step| step.action == Action::Clipboard)
    });
    let exit = exit.unwrap().clone();
    let mut steps = exit.steps;
    for step in &mut steps {
        if step.action == Action::Clipboard {
            step.action = Action::Insert;
        }
    }
    steps.push(Step::type_text(" "));
    change_stored(
        memory,
        id,
        Edit::SetStepsOfEnd {
            exit: exit.id,
            steps,
        },
    );
}

/// One end was drawn otherwise than the others: a new one does in every phase
/// what the lists say of it, and takes nothing over from what was drawn.
#[test]
fn a_new_end_does_as_the_lists_say_where_the_ends_there_do_different_things() {
    for (at, change, read) in PLACES {
        let add = |memory: &MemoryFile| {
            change_list(memory, change, "end_keys", |ends| {
                ends.push(new_end("f7", "{Tab}", false))
            })
            .unwrap()
        };
        let undrawn = with_keys(WithInstructionKey, true);
        add(&undrawn);
        let (listed, _) = what_runs(&crate::settings::load(&undrawn), read);
        let listed_in = phases_of(&listed.workflow);

        let memory = drawn(at, WithInstructionKey, true);
        let before = runs_drawn(&memory, read);
        add(&memory);
        let now = runs_drawn(&memory, read);
        let told = differs(&before, &now);
        assert!(told.changed.is_empty() && told.removed.is_empty(), "{read}");
        assert!(!told.added.is_empty(), "{read}");
        let phases = phases_of(&now.workflow);
        for exit in &told.added {
            assert_eq!(now.origins.get(&exit.id), Some(&ends_with("added")));
            let mut its = listed.workflow.exits.iter().filter(|other| {
                other.on == On::Press
                    && listed.origins.get(&other.id) == Some(&ends_with("added"))
                    && listed_in.get(&other.from) == phases.get(&exit.from)
            });
            let its = its.next().unwrap();
            assert_eq!(exit.steps, its.steps, "{read}");
            assert_eq!(exit.pieces, its.pieces, "{read}");
        }
    }
}

/// What the lists say of one end changes at its boxes alone, and only the
/// part that is another.
#[test]
fn another_text_after_an_end_changes_its_boxes_alone() {
    for (at, change, read) in PLACES {
        let memory = drawn(at, WithInstructionKey, true);
        let before = runs_drawn(&memory, read);
        change_list(&memory, change, "end_keys", |ends| {
            let end = ends.iter_mut().find(|end| end["id"] == "return").unwrap();
            end["append_text"] = json!("{Tab}");
        })
        .unwrap();
        let now = runs_drawn(&memory, read);
        let told = differs(&before, &now);
        assert!(told.added.is_empty() && told.removed.is_empty(), "{read}");
        assert!(!told.changed.is_empty());
        for (was, is) in &told.changed {
            assert_eq!(now.origins.get(&is.id), Some(&ends_with("return")));
            assert_eq!(is.steps.last().unwrap().key.as_deref(), Some("Tab"));
            let but_the_last = |exit: &Exit| exit.steps[..exit.steps.len() - 1].to_vec();
            assert_eq!(but_the_last(was), but_the_last(is));
        }
    }
}

#[test]
fn another_text_after_an_end_drawn_onto_the_clipboard_is_refused() {
    let memory = drawn(D, WithInstructionKey, true);
    refused(&memory, "the text", || {
        change_list(&memory, D, "end_keys", |ends| {
            let end = ends.iter_mut().find(|end| end["id"] == "space").unwrap();
            end["append_text"] = json!("{Tab}");
        })
    });
}

#[test]
fn an_end_taken_away_takes_its_boxes_along_and_nothing_else() {
    for (at, change, read) in PLACES {
        let memory = drawn(at, WithInstructionKey, true);
        let before = runs_drawn(&memory, read);
        change_list(&memory, change, "end_keys", |ends| {
            ends.retain(|end| end["id"] != "return")
        })
        .unwrap();
        let told = differs(&before, &runs_drawn(&memory, read));
        assert!(told.changed.is_empty() && told.added.is_empty(), "{read}");
        assert!(!told.removed.is_empty());
        for exit in &told.removed {
            assert_eq!(before.origins.get(&exit.id), Some(&ends_with("return")));
        }
    }
}

/// An end the person drew otherwise goes only in the drawing.
#[test]
fn an_end_drawn_otherwise_never_goes_with_the_list() {
    let memory = drawn(D, WithInstructionKey, true);
    refused(&memory, "the end", || {
        change_list(&memory, D, "end_keys", |ends| {
            ends.retain(|end| end["id"] != "space")
        })
    });
}

#[test]
fn another_key_for_an_end_changes_the_key_at_its_boxes_alone() {
    for (at, change, read) in PLACES {
        let memory = drawn(at, WithInstructionKey, true);
        let before = runs_drawn(&memory, read);
        change_list(&memory, change, "end_keys", |ends| {
            let end = ends.iter_mut().find(|end| end["id"] == "shift_return");
            end.unwrap()["shortcut"] = json!("f6");
        })
        .unwrap();
        let told = differs(&before, &runs_drawn(&memory, read));
        assert!(told.added.is_empty() && told.removed.is_empty(), "{read}");
        assert!(!told.changed.is_empty());
        for (was, is) in &told.changed {
            assert_eq!(is.keys.as_deref(), Some("f6"));
            let mut as_before = is.clone();
            as_before.keys = was.keys.clone();
            assert_eq!(as_before, *was);
        }
    }
}

// ---- the other lists ----------------------------------------------------------

#[test]
fn another_text_after_a_hold_or_an_instruction_key_changes_its_boxes_alone() {
    let of_hold = Origin::Ends(EndChoice::Held("hold_ctrl_return".to_string()));
    let of_instruction = Origin::Ends(EndChoice::Instruction("tab".to_string()));
    for (list, id, origin) in [
        ("hold_keys", "hold_ctrl_return", of_hold),
        ("instruction_keys", "tab", of_instruction),
    ] {
        for (at, change, read) in PLACES {
            let memory = drawn(at, WithInstructionKey, true);
            let before = runs_drawn(&memory, read);
            change_list(&memory, change, list, |entries| {
                let entry = entries.iter_mut().find(|entry| entry["id"] == id);
                entry.unwrap()["append_text"] = json!("{Tab}");
            })
            .unwrap();
            let now = runs_drawn(&memory, read);
            let told = differs(&before, &now);
            assert!(told.added.is_empty() && told.removed.is_empty(), "{read}");
            assert!(!told.changed.is_empty(), "{list}");
            for (_, is) in &told.changed {
                assert_eq!(now.origins.get(&is.id), Some(&origin));
                assert_eq!(is.steps.last().unwrap().key.as_deref(), Some("Tab"));
            }
        }
    }
}

/// A start, hold or instruction key has states of its own, or shares the
/// ones drawn: where the new one leads nobody says.
#[test]
fn a_start_hold_or_instruction_key_added_or_taken_away_is_refused() {
    let key = |id: &str| json!({ "id": id, "shortcut": "f7" });
    for list in ["start_keys", "hold_keys", "instruction_keys"] {
        let memory = drawn(D, WithInstructionKey, true);
        refused(&memory, &format!("one more of {list}"), || {
            change_list(&memory, D, list, |entries| {
                let mut one = entries[0].clone();
                one["id"] = key("one_more")["id"].clone();
                one["shortcut"] = key("one_more")["shortcut"].clone();
                entries.push(one);
            })
        });
    }
    for list in ["hold_keys", "instruction_keys"] {
        let memory = drawn(D, WithInstructionKey, true);
        refused(&memory, &format!("one less of {list}"), || {
            change_list(&memory, D, list, |entries| drop(entries.pop()))
        });
    }
}

// ---- the way back -------------------------------------------------------------

fn planned(id: &str, field: &str, value: Value) -> crate::workflow::planned::PlannedChange {
    crate::workflow::planned::PlannedChange::SetValue {
        scope: scope_of(id),
        field: field.to_string(),
        value,
    }
}

/// The values of layer `id`, and its workflow apart where the lists make it,
/// whose circles come back under other numbers with a box they had lost: one
/// a person drew has to come back as it was, numbers and all.
fn without_lists_numbers(settings: &AppSettings, id: &str) -> (ProfileValues, Value) {
    let mut values = layer(settings, id);
    let by_lists = values.workflow.as_ref().is_some_and(lossless);
    let workflow = by_lists.then(|| values.workflow.take()).flatten();
    (values, workflow.unwrap_or_default())
}

/// One undo brings the workflow, the lists and the choice back, wherever the
/// change was made and whoever it reached.
#[test]
fn one_undo_brings_each_of_these_changes_back() {
    // Keys every system's lists take: Linux wants an end on the start key and
    // a hold on the instruction key.
    let mut keys = users_keys();
    keys.hold_keys.truncate(2);
    let beside = |id: &str, shortcut: &str| EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        ..EndKey::default()
    };
    keys.end_keys.push(beside("start_ends", "ctrl+space"));
    keys.hold_keys.push(beside("hold_tab", "tab"));
    for (at, change, read) in PLACES {
        let memory = with_these(keys.clone(), WithInstructionKey, true);
        draw(&memory, at);
        let values = serde_json::to_value(layer(&crate::settings::load(&memory), change)).unwrap();
        let mut fewer = values["end_keys"].clone();
        fewer
            .as_array_mut()
            .unwrap()
            .retain(|end| end["id"] != "return");
        for (field, value) in [("post_process_mode", json!("always")), ("end_keys", fewer)] {
            let before = crate::settings::load(&memory);
            let undo = crate::workflow::planned::replaced_by(
                &before,
                None,
                &[planned(change, field, value.clone())],
                platform(),
            )
            .undo;
            set(&memory, change, field, value).unwrap();
            assert_ne!(
                of_layer(&crate::settings::load(&memory), read),
                of_layer(&before, read)
            );
            crate::settings::update_made(&memory, MadeBy::TakenBack, |settings| {
                crate::workflow::page::undo_template(settings, &undo)
            })
            .unwrap();
            let after = crate::settings::load(&memory);
            for id in [D, WORK, NEVER, FOLLOWS] {
                let (is, was) = (
                    without_lists_numbers(&after, id),
                    without_lists_numbers(&before, id),
                );
                assert!(is.0 == was.0, "{field} in {id}");
                assert!(
                    same_workflow(&is.1, &was.1),
                    "{field}: the workflow of {id}"
                );
                let held = |settings: &AppSettings| {
                    let mut profiles = settings.profiles.iter();
                    let profile = profiles.find(|profile| profile.id == id)?;
                    let mut entries = profile.own_entries.clone();
                    entries.retain(|_, held| !held.is_empty());
                    Some((profile.own.clone(), entries))
                };
                assert_eq!(held(&after), held(&before), "{field} in {id}");
            }
        }
    }
}

/// An older app reads the lists and the choice alone: they say what was set.
#[test]
fn the_lists_an_older_app_reads_say_what_was_set() {
    let memory = drawn(D, WithInstructionKey, true);
    undraw_the_clipboard(&memory, D);
    change_list(&memory, D, "end_keys", |ends| {
        ends.push(new_end("f7", "{Tab}", false))
    })
    .unwrap();
    set_mode(&memory, D, Always).unwrap();
    let file = without_workflows(memory.stored().unwrap());
    let older = &file["default_values"];
    assert_eq!(older["post_process_mode"], "always");
    let ends = older["end_keys"].as_array().unwrap();
    assert!(ends.iter().any(|end| end["shortcut"] == "f7"));
    // Back here, unchanged there, the drawing is there again.
    let was = stored(&memory, D);
    let back = MemoryFile::holding(file);
    crate::settings::SettingsFile::keep_workflows(&back, memory.kept().unwrap());
    assert_eq!(stored(&back, D), was);
}
