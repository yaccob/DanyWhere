//! The name a person gives a circle: stored with the workflow, gone with
//! the circle, back with undo, and nothing in a file without one.

use super::*;

/// A key at rest that switches to a new circle and back, the circle named.
fn switching(name: Option<&str>) -> Edit {
    let switch = |from, to| Edit::AddExit {
        from,
        on: On::Press,
        keys: Some("ctrl+f9".to_string()),
        ms: None,
        to,
        steps: Vec::new(),
        like: None,
    };
    Edit::Several {
        edits: vec![
            switch(Target::Circle(REST), Target::New(1)),
            switch(Target::New(1), Target::Circle(REST)),
            Edit::SetCircleName {
                circle: Target::New(1),
                name: name.map(str::to_string),
            },
        ],
    }
}

fn change(settings: &mut AppSettings, edit: &Edit) -> Result<Done, Refused> {
    let done = edit_layer(settings, DEFAULT_PROFILE_ID, edit, platform())?;
    settle(settings, platform(), None);
    Ok(done)
}

fn now(settings: &AppSettings) -> Workflow {
    workflow_of(&layer(settings, DEFAULT_PROFILE_ID))
}

/// The circle the switching key leads to.
fn switched_to(workflow: &Workflow) -> u32 {
    workflow
        .exits_from(REST)
        .find(|exit| exit.keys.as_deref() == Some("ctrl+f9"))
        .unwrap()
        .to
}

#[test]
fn a_circles_name_is_stored_and_read_and_an_empty_one_is_none() {
    let mut settings = three_profiles();
    change(&mut settings, &switching(Some("  Englisch "))).unwrap();
    let workflow = now(&settings);
    let circle = switched_to(&workflow);
    assert_eq!(workflow.circle_name(circle), Some("Englisch"));
    let editing = crate::workflow::page::editing(&settings, &Scope::Defaults, platform()).unwrap();
    assert_eq!(editing.circle_names.len(), 1);
    assert_eq!(editing.circle_names[0].circle, circle);
    assert_eq!(editing.circle_names[0].name, "Englisch");

    for blank in [Some(""), Some("   "), None] {
        let mut settings = settings.clone();
        let edit = Edit::SetCircleName {
            circle: Target::Circle(circle),
            name: blank.map(str::to_string),
        };
        change(&mut settings, &edit).unwrap();
        assert_eq!(now(&settings).circle_name(circle), None);
        let file = layer(&settings, DEFAULT_PROFILE_ID).workflow.unwrap();
        assert!(file.get("circle_names").is_none(), "{file}");
    }
}

/// A name in the file that is empty or of blanks is none either.
#[test]
fn a_blank_name_in_the_file_is_no_name() {
    let mut workflow = now(&three_profiles());
    workflow.circle_names.insert(1, " ".to_string());
    workflow.circle_names.insert(2, "Two".to_string());
    let read = Workflow::from_json(&workflow.to_json()).unwrap();
    assert_eq!(read, workflow);
    assert_eq!(read.circle_name(1), None);
    assert_eq!(read.circle_name(2), Some("Two"));
}

#[test]
fn a_name_that_cant_be_is_refused_and_nothing_changes() {
    let mut settings = three_profiles();
    change(&mut settings, &switching(None)).unwrap();
    let circle = switched_to(&now(&settings));
    let before = serde_json::to_value(&settings).unwrap();
    let long = "ä".repeat(crate::workflow::edit::CIRCLE_NAME_MAX);
    for (circle, name, code) in [
        (REST, "Rest", "circle-name-of-rest"),
        (99, "Nowhere", "circle-not-found:99"),
        (circle, &format!("{long}ä"), "circle-name-too-long:40"),
    ] {
        let edit = Edit::SetCircleName {
            circle: Target::Circle(circle),
            name: Some(name.to_string()),
        };
        assert_eq!(change(&mut settings, &edit).unwrap_err().code, code);
        assert_eq!(serde_json::to_value(&settings).unwrap(), before);
    }
    let edit = Edit::SetCircleName {
        circle: Target::Circle(circle),
        name: Some(long.clone()),
    };
    change(&mut settings, &edit).unwrap();
    assert_eq!(now(&settings).circle_name(circle), Some(long.as_str()));
}

/// The name goes with its circle, so the next circle of that number gets
/// none, and undo brings both back.
#[test]
fn a_name_goes_with_its_circle_and_comes_back_with_undo() {
    let mut settings = three_profiles();
    change(&mut settings, &switching(Some("Englisch"))).unwrap();
    let named = now(&settings);
    let circle = switched_to(&named);
    let switch = named
        .exits_from(REST)
        .find(|exit| exit.to == circle)
        .unwrap()
        .id
        .clone();
    let done = change(&mut settings, &Edit::RemoveExit { exit: switch }).unwrap();
    assert!(now(&settings).circle_names.is_empty());
    let mut again = settings.clone();
    change(&mut again, &switching(None)).unwrap();
    assert_eq!(switched_to(&now(&again)), circle);
    assert_eq!(now(&again).circle_name(circle), None);

    change(&mut settings, &done.undo.unwrap()).unwrap();
    assert_eq!(now(&settings).circle_name(circle), Some("Englisch"));
}

/// The lists can't say a name: a workflow that differs from theirs in a
/// name alone is a person's, and keeps it.
#[test]
fn a_name_alone_makes_the_workflow_a_persons_own() {
    let mut settings = three_profiles();
    let edit = Edit::SetCircleName {
        circle: Target::Circle(1),
        name: Some("Diktat".to_string()),
    };
    change(&mut settings, &edit).unwrap();
    assert!(!note(&settings, DEFAULT_PROFILE_ID).lossless);
    let (made, source) = what_runs(&settings, DEFAULT_PROFILE_ID);
    assert_eq!(source, Source::Stored);
    assert_eq!(made.workflow.circle_name(1), Some("Diktat"));
}
