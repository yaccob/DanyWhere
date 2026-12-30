//! A file with a box that doesn't run: it stays the one that runs, without
//! that box, and never gives way to the lists for it. Only what can't be read
//! for sure does that.

use super::older_file::{older_with, runs_on, LIBRARY};
use super::*;
use crate::profile_layers::Scope;
use crate::workflow::checks::{check, CheckContext};
use crate::workflow::complete::complete;
use crate::workflow::tests::{ending, exit};
use crate::workflow::{make, Action, Exit, On, Step, REST};

const MAC: KeyPlatform = KeyPlatform::Macos;

/// The factory's workflow, complete, which a person changed: `more` beside it,
/// out of the circle where a recording runs on.
fn file(more: impl FnOnce(u32) -> Vec<Exit>) -> AppSettings {
    let settings = crate::settings::loaded_for(&facts(MAC), json!({}));
    let change = |made: &mut Made| {
        made.workflow = complete(&made.workflow);
        let free = runs_on(&made.workflow.exits);
        made.workflow.exits.extend(more(free));
    };
    older_with(settings, MAC, Some(change))
}

fn of(settings: &AppSettings) -> (Made, Source) {
    let values = settings.default_values.as_ref().unwrap();
    runs(values, settings.hold_threshold_ms, MAC, LIBRARY)
}

#[test]
fn the_lists_step_in_only_for_what_cant_be_read() {
    let press = |keys, to, steps| move |free| vec![exit("x", free, On::Press, keys, to, steps)];
    let on = |on, keys| move |free| vec![exit("x", free, on, Some(keys), free, Vec::new())];
    let at_rest = |steps| move |_| vec![exit("x", REST, On::Press, Some("f9"), REST, steps)];
    let step = |action| vec![Step::of(action)];
    type More = Box<dyn FnOnce(u32) -> Vec<Exit>>;
    let cases: Vec<(&str, Source, More)> = vec![
        ("unreachable", Source::Stored, {
            Box::new(|_| vec![exit("x", 90, On::Press, Some("f9"), 91, ending())])
        }),
        (
            "release-without-press",
            Source::Stored,
            Box::new(on(On::Release, "f9")),
        ),
        (
            "time-where-none-runs",
            Source::Stored,
            Box::new(on(On::Time, "f9")),
        ),
        ("recording-left-running", Source::Stored, {
            Box::new(press(Some("f9"), REST, Vec::new()))
        }),
        ("step-needs", Source::Stored, Box::new(at_rest(ending()))),
        (
            "step-needs",
            Source::Stored,
            Box::new(at_rest(step(Action::Recognize))),
        ),
        (
            "check-names-place",
            Source::Stored,
            Box::new(at_rest(step(Action::CheckNames))),
        ),
        ("phase-conflict", Source::Stored, {
            Box::new(|free| vec![exit("x", REST, On::Press, Some("f9"), free, Vec::new())])
        }),
        ("key-twice", Source::Lists, {
            Box::new(|free| {
                let one = |id| exit(id, free, On::Press, Some("f9"), free, Vec::new());
                vec![one("x"), one("y")]
            })
        }),
        ("exit-twice", Source::Lists, {
            Box::new(|free| {
                let one = |keys| exit("x", free, On::Press, Some(keys), free, Vec::new());
                vec![one("f9"), one("f10")]
            })
        }),
        (
            "missing-key",
            Source::Lists,
            Box::new(press(None, REST, Vec::new())),
        ),
        (
            "unreadable-key",
            Source::Lists,
            Box::new(on(On::Press, "no such key")),
        ),
        (
            "unknown-command",
            Source::Lists,
            Box::new(on(On::Command, "dance")),
        ),
        ("unknown-event", Source::Lists, {
            Box::new(on(On::Unknown("dance".to_string()), "f9"))
        }),
        ("unknown-step", Source::Lists, {
            Box::new(at_rest(step(Action::Unknown("dance".to_string()))))
        }),
    ];
    let mut wrong = Vec::new();
    for (code, source, more) in cases {
        let settings = file(more);
        let stored = Workflow::from_json(settings.workflow.as_ref().unwrap()).unwrap();
        let problems = check(&stored, &CheckContext::new(MAC, LIBRARY));
        let codes: Vec<_> = problems.iter().map(|problem| problem.code()).collect();
        assert!(codes.contains(&code), "{code}: {codes:?}");
        let (made, runs) = of(&settings);
        let is_drawn = made.workflow.exits.iter().any(|exit| exit.id == "x");
        if runs != source || is_drawn != (source == Source::Stored) {
            wrong.push((code, source, runs));
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
}

#[test]
fn a_box_that_runs_nowhere_is_in_the_picture_and_not_in_the_run() {
    let start = || vec![Step::of(Action::StartRecording)];
    let settings = file(|_| vec![exit("x", REST, On::Press, Some("f9"), 90, start())]);
    let (made, _) = of(&settings);
    let has_it = |workflow: &Workflow| workflow.exits.iter().any(|exit| exit.id == "x");
    assert!(has_it(&made.workflow), "the file and the picture have it");
    let values = settings.default_values.as_ref().unwrap();
    let kept = make(values, settings.hold_threshold_ms, MAC, LIBRARY);
    assert!(kept.runs);
    assert!(!has_it(&kept.made.workflow), "the run hasn't");
    assert_eq!(
        kept.made.workflow.exits.len() + 1,
        made.workflow.exits.len(),
        "it has every other one"
    );
    let view = crate::workflow::view::view(&settings, &Scope::Defaults, MAC, false).unwrap();
    let told: Vec<_> = view.not_running.iter().map(|box_| &box_.id).collect();
    assert_eq!(told, ["x"], "the picture says so");
}
