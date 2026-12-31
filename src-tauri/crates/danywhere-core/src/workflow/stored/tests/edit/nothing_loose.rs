//! What is deleted leaves nothing loose, whichever way it goes: on the page, or
//! from the lists a workflow a person changed stands beside. Every way here is
//! one somebody has who uses DanyWhere: the pages for the lists are gone, the
//! entries an older version wrote aren't.

use super::*;
use crate::profile_layers::taken_back::{take_all_back, TakenValues};
use crate::workflow::checks::phases_of;
use crate::workflow::complete::{circles_of, COMPLETE};
use crate::workflow::edit::bare;
use crate::workflow::page;
use crate::workflow::planned::{replaced_by, PlannedChange};
use crate::workflow::templates::Template;

const SECOND: &str = "end_1795307930035";

fn scope_of(id: &str) -> Scope {
    match id {
        DEFAULT_PROFILE_ID => Scope::Defaults,
        id => Scope::Profile { id: id.to_string() },
    }
}

/// The factory's lists in the defaults and a second end, F6, in the list of `of`,
/// as an older version wrote it, and then the workflow of the profile that
/// follows the defaults' lists changed by hand: its press end is on F5, and the
/// state of its recording has a name.
fn second_end_of(of: &str) -> MemoryFile {
    let memory = MemoryFile::holding(serde_json::to_value(three_profiles_before()).unwrap());
    let _ = crate::settings::load(&memory);
    crate::settings::update(&memory, |settings| {
        page::start_over(
            settings,
            &Scope::Defaults,
            &page::factory_values(),
            platform(),
        )
    })
    .unwrap();
    crate::settings::update(&memory, |settings| {
        let mut ends = layer(settings, of).end_keys;
        let mut second = ends[0].clone();
        second.id = SECOND.to_string();
        second.shortcut = "f6".to_string();
        ends.push(second);
        let ends = serde_json::to_value(ends).unwrap();
        crate::profile_layers::set_value(settings, &scope_of(of), "end_keys", ends)
    })
    .unwrap();
    let end = press_end(&crate::settings::load(&memory), FOLLOWS);
    let edits = vec![
        Edit::SetCircleName {
            circle: Target::Circle(end.from),
            name: Some("Text".to_string()),
        },
        Edit::SetEvent {
            exit: end.id,
            on: On::Press,
            keys: Some("f5".to_string()),
        },
    ];
    change_stored(&memory, FOLLOWS, Edit::Several { edits });
    let settings = crate::settings::load(&memory);
    assert!(
        !note(&settings, FOLLOWS).lossless,
        "setup: the lists say it"
    );
    assert_eq!(what_runs(&settings, FOLLOWS).1, Source::Stored);
    assert_eq!(loose(&drawn(&settings)), Vec::<u32>::new(), "setup");
    memory
}

/// The changed workflow of the profile, without its notes.
fn drawn(settings: &AppSettings) -> Workflow {
    bare(&workflow_of(&layer(settings, FOLLOWS)))
}

/// The states `workflow` names in a box, by a name or in its mark, that one
/// doesn't get to from rest.
fn loose(workflow: &Workflow) -> Vec<u32> {
    let reached = phases_of(workflow);
    let mut named = workflow.circle_numbers();
    named.extend(workflow.circle_names.keys());
    named.extend(workflow.extra.get(COMPLETE).and_then(circles_of).unwrap());
    named.retain(|circle| reached.get(circle).is_none());
    named
}

/// The change that deletes every box of layer `id` on `keys`, as the page's
/// button hands it over.
fn deletion(settings: &AppSettings, id: &str, keys: &str) -> Value {
    let on_it = exits_on(settings, id, keys).into_iter();
    // The release in the state the press leads to goes along.
    let exits = workflow_of(&layer(settings, id)).exits;
    let presses = |id: &String| exits.iter().any(|e| e.id == *id && e.on == On::Press);
    let edits = on_it.filter(presses).map(|exit| Edit::RemoveExit { exit });
    let edits: Vec<Edit> = edits.collect();
    assert!(!edits.is_empty(), "setup: {id} has boxes on {keys}");
    serde_json::to_value(Edit::Several { edits }).unwrap()
}

/// What deleting F6 in the diagram of the profile itself leaves there; its own
/// undo brings back what was, by sign.
fn deleted_there(memory: &MemoryFile) -> Workflow {
    let was = crate::settings::load(memory);
    let edit = deletion(&was, FOLLOWS, "f6");
    let (_, after) = crate::settings::update(memory, |settings| {
        page::edit(settings, &scope_of(FOLLOWS), &edit, platform()).map(|_| ())
    })
    .unwrap();
    let mut now = was.clone();
    let done = page::edit(&mut now, &scope_of(FOLLOWS), &edit, platform()).unwrap();
    settle(&mut now, platform(), None);
    let undo = done.undo.unwrap();
    page::edit(&mut now, &scope_of(FOLLOWS), &undo, platform()).unwrap();
    settle(&mut now, platform(), None);
    assert_eq!(of_layer(&now, FOLLOWS), of_layer(&was, FOLLOWS));
    drawn(&after)
}

/// Makes `change`, one the window asks about before, of settings whose
/// defaults have the second end, and holds what the profile's changed workflow
/// is then against what deleting the end there leaves, and "Undo".
fn goes_as_if_deleted_there(
    planned: PlannedChange,
    change: impl Fn(&mut AppSettings) -> Result<(), String>,
) {
    let memory = second_end_of(DEFAULT_PROFILE_ID);
    let before = crate::settings::load(&memory);
    let replaced = replaced_by(&before, None, &[planned], platform());
    assert_eq!(replaced.carried, [FOLLOWS], "{replaced:?}");
    crate::settings::update(&memory, |settings| change(settings)).unwrap();
    let after = drawn(&crate::settings::load(&memory));
    assert_eq!(loose(&after), Vec::<u32>::new());
    assert_eq!(after, deleted_there(&second_end_of(DEFAULT_PROFILE_ID)));

    crate::settings::update(&memory, |settings| {
        page::undo_template(settings, &replaced.undo)
    })
    .unwrap();
    let back = crate::settings::load(&memory);
    for id in [FOLLOWS, DEFAULT_PROFILE_ID] {
        assert_eq!(of_layer(&back, id), of_layer(&before, id), "{id}");
    }
}

#[test]
fn an_end_deleted_in_the_defaults_diagram_leaves_nothing_loose_in_a_profiles_own() {
    let settings = crate::settings::load(&second_end_of(DEFAULT_PROFILE_ID));
    let edit = deletion(&settings, DEFAULT_PROFILE_ID, "f6");
    let planned = PlannedChange::EditWorkflow {
        scope: Scope::Defaults,
        edit: edit.clone(),
    };
    goes_as_if_deleted_there(planned, |settings| {
        page::edit(settings, &Scope::Defaults, &edit, platform()).map(|_| ())
    });
}

#[test]
fn a_template_for_the_defaults_leaves_nothing_loose_in_a_profiles_own() {
    let template = Template::OneKeyTapPostProcesses;
    let planned = PlannedChange::ApplyTemplate {
        scope: Scope::Defaults,
        template,
    };
    goes_as_if_deleted_there(planned, |settings| {
        page::apply_template(settings, &Scope::Defaults, template, platform()).map(|_| ())
    });
}

/// "Reset" at an end of the profile's own, on the profile's overview.
#[test]
fn an_end_of_a_profile_that_is_reset_leaves_nothing_loose_in_its_diagram() {
    let memory = second_end_of(FOLLOWS);
    let (before, after) = crate::settings::update(&memory, |settings| {
        crate::profile_layers::reset_entry(settings, FOLLOWS, "end_keys", SECOND)
    })
    .unwrap();
    let taken = TakenValues::between(&before, &after, &[], platform());
    let now = drawn(&crate::settings::load(&memory));
    assert_eq!(loose(&now), Vec::<u32>::new());
    assert_eq!(now, deleted_there(&second_end_of(FOLLOWS)));

    crate::settings::update(&memory, |settings| {
        take_all_back(settings, std::slice::from_ref(&taken), &[], platform())
    })
    .unwrap();
    let back = crate::settings::load(&memory);
    assert_eq!(of_layer(&back, FOLLOWS), of_layer(&before, FOLLOWS));
}

/// A number that got free is no state's that only waits: a state drawn with it
/// later is one like any other.
#[test]
fn a_number_that_got_free_is_marked_as_waiting_no_more() {
    let memory = second_end_of(DEFAULT_PROFILE_ID);
    let marked = |workflow: &Workflow| workflow.extra.get(COMPLETE).and_then(circles_of).unwrap();
    let was = drawn(&crate::settings::load(&memory));
    let edit = deletion(&crate::settings::load(&memory), DEFAULT_PROFILE_ID, "f6");
    crate::settings::update(&memory, |settings| {
        page::edit(settings, &Scope::Defaults, &edit, platform()).map(|_| ())
    })
    .unwrap();
    let now = drawn(&crate::settings::load(&memory));
    let mut gone = was.circle_numbers();
    gone.retain(|circle| !now.circle_numbers().contains(circle));
    assert!(!gone.is_empty(), "a state went");
    assert!(gone.iter().all(|circle| marked(&was).contains(circle)));
    assert!(!marked(&now).iter().any(|circle| gone.contains(circle)));
}
