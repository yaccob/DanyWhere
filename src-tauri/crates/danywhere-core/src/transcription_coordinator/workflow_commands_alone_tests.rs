//! Someone who dictates with the commands from outside alone (Wayland, a
//! script): whatever the page draws for them happens, and nothing else, also
//! in a dictation begun while the one before was at work.

use super::*;
use crate::workflow::commands::Command as Toggled;

/// The commands of `exits`, played by the boxes alone.
struct Boxes {
    exits: Vec<Exit>,
    circle: u32,
    records: bool,
    /// A dictation is at work.
    at_work: bool,
    /// The circle the start remembered leads to.
    remembered: Option<u32>,
}

impl Boxes {
    fn does(&self, from: u32, name: &str) -> Option<(u32, Option<Action>)> {
        let mut exits = self.exits.iter().filter(|exit| exit.from == from);
        let exit = exits.find(|e| e.on == On::Command && e.keys.as_deref() == Some(name))?;
        Some((exit.to, exit.steps.first().map(|step| step.action.clone())))
    }

    fn command(&mut self, name: &str, stays_at_work: bool) {
        if let Some(circle) = self.remembered {
            if self.does(circle, name).is_some() {
                self.remembered = None;
            }
        } else if self.at_work {
            self.remembered = self.does(REST, name).map(|(to, _)| to);
        } else if let Some((to, action)) = self.does(self.circle, name) {
            self.circle = to;
            match action {
                Some(Action::StartRecording) => self.records = true,
                Some(Action::StopRecording) => {
                    self.records = false;
                    self.at_work = stays_at_work;
                }
                _ => {}
            }
        }
    }

    fn finish(&mut self) {
        self.at_work = false;
        if let Some(circle) = self.remembered.take() {
            (self.circle, self.records) = (circle, true);
        }
    }
}

/// A command's box as the page adds it: a start, or an end like `end`.
fn command_box(from: Target, name: &str, to: Target, end: Option<&Exit>) -> Edit {
    let steps = match end {
        Some(end) => end.steps.clone(),
        None => vec![WorkflowStep::of(Action::StartRecording)],
    };
    Edit::AddExit {
        from,
        on: On::Command,
        keys: Some(name.to_string()),
        ms: None,
        to,
        steps,
        like: end.map(|end| end.id.clone()),
    }
}

/// The commands of `settings` at rest lead into two circles of their own,
/// each with a key back to rest, one with a key let go of too, and `drawn`
/// says of each circle whether it has the first and the second command.
fn into_own_circles(
    settings: &AppSettings,
    platform: KeyPlatform,
    drawn: [[bool; 2]; 3],
) -> AppSettings {
    let known = known(settings, platform);
    let boxes = exits(settings, platform);
    let of = |name: &str, from: u32| {
        let mut boxes = boxes.iter().filter(|exit| exit.from == from);
        boxes.find(|e| e.on == On::Command && e.keys.as_deref() == Some(name))
    };
    let mut edits = vec![
        ending(TWO, &known.key, REST_, &known.end),
        ending(THREE, &known.key, REST_, &known.end),
        exit(THREE, On::Press, "ctrl+f8", THREE),
        letting_go(THREE, "ctrl+f8", REST_, &known.end),
    ];
    for (nr, name) in NAMES.into_iter().enumerate() {
        let own = [TWO, THREE][nr];
        let start = of(name, REST).expect("a start").id.clone();
        edits.push(Edit::SetTarget {
            exit: start,
            to: own,
        });
        let end = of(name, known.free).expect("an end");
        for (circle, drawn) in [TWO, THREE].into_iter().zip(drawn) {
            if drawn[nr] {
                edits.push(command_box(circle, name, REST_, Some(end)));
            }
        }
        if !drawn[2][nr] {
            edits.push(Edit::RemoveExit {
                exit: end.id.clone(),
            });
        }
    }
    edited(settings, DEFAULT_PROFILE_ID, edits, platform)
}

/// Any order of the commands alone, with dictations that stay at work, does
/// what the boxes say, whichever circles have them.
#[test]
fn with_the_commands_alone_everything_goes_as_drawn() {
    let numbers = std::cell::RefCell::new(Numbers(65_701));
    let begun_at_work = std::cell::Cell::new(0);
    with_keys(|platform, settings, system| {
        let mut wrong = Vec::new();
        for of in 0..64_usize {
            let bit = |nr: usize| of >> nr & 1 == 1;
            let drawn = [[bit(0), bit(1)], [bit(2), bit(3)], [bit(4), bit(5)]];
            let changed = into_own_circles(settings, platform, drawn);
            let mut desk = Desk::new(&changed, platform, changed.keyboard_implementation);
            let mut boxes = Boxes {
                exits: exits(&changed, platform),
                circle: REST,
                records: false,
                at_work: false,
                remembered: None,
            };
            let mut said = Vec::new();
            for _ in 0..40 {
                let mut numbers = numbers.borrow_mut();
                if numbers.below(4) == 0 {
                    begun_at_work
                        .set(begun_at_work.get() + usize::from(boxes.remembered.is_some()));
                    if boxes.at_work {
                        desk.finish();
                        boxes.finish();
                    }
                    said.push("finished");
                } else {
                    let name = NAMES[numbers.below(2)];
                    // The desk is done with a dictation at work at once
                    // where it isn't busy.
                    let busy = boxes.at_work || numbers.below(2) == 0;
                    desk.busy = busy;
                    desk.commanded(name);
                    boxes.command(name, busy);
                    said.push(name);
                }
                if desk.records() != boxes.records {
                    wrong.push(format!("{drawn:?}: {said:?}, records: {}", desk.records()));
                    break;
                }
            }
        }
        let some = wrong.first();
        assert!(some.is_none(), "{system}: {} of 64, {some:?}", wrong.len());
    });
    assert!(begun_at_work.get() > 100);
}

/// In a workflow nobody changed each circle of a recording has both
/// commands, whatever the lists hold: no dictation there is without its end.
#[test]
fn every_recording_the_lists_make_has_both_commands() {
    let mut numbers = Numbers(65_702);
    let mut circles = 0;
    for case in workflow_proof::cases() {
        let random =
            crate::workflow::tests::random_lists::random_values(&mut numbers, &case.values);
        for values in [case.values, random] {
            let made = crate::workflow::from_lists(&values, HOLD_MS, case.platform, case.library);
            let starts = |exit: &Exit| exit.from == REST && exit.on == On::Command;
            if !made.workflow.exits.iter().any(starts) {
                continue; // no start shortcut, so no command either, as ever
            }
            let idle = crate::workflow::without_recording(&made.workflow);
            let all: std::collections::BTreeSet<u32> =
                made.workflow.exits.iter().map(|exit| exit.from).collect();
            for circle in all.into_iter().filter(|circle| !idle.contains(circle)) {
                circles += 1;
                for name in NAMES {
                    let is = |exit: &Exit| crate::workflow::commands::is_for(exit, name);
                    let has = made.workflow.exits_from(circle).any(is);
                    assert!(has, "{}: {name} in circle {circle}", case.name);
                }
            }
        }
    }
    assert!(circles > 500, "{circles}");
}

/// The button of DanyWhere's own field is no command from outside: it
/// starts and ends its dictation whatever the page has for the commands,
/// and in every circle without a recording, which stays the one it was.
#[test]
fn the_button_of_a_field_dictates_whatever_is_drawn_for_the_commands() {
    fn button(desk: &mut Desk) {
        let toggle = {
            let mut app = desk.shared.app();
            let (kept, keys) = (app.kept(), app.keys());
            crate::workflow::commands::remote(&kept, &ProfileValues::from_settings(&keys), false)
        };
        if let Some(toggle) = toggle {
            desk.comes_from_outside(toggle.binding_id, "field", External::Own(toggle.end));
        }
    }
    with_keys(|platform, settings, system| {
        let known = known(settings, platform);
        let staying = staying(&known, "ctrl+f8", &known.key);
        let mut wrong = Vec::new();
        for (what, changed, switched) in [
            ("as made", settings.clone(), false),
            (
                "no start",
                without(settings, platform, TOGGLE, |from| from == REST),
                false,
            ),
            (
                "no end",
                without(settings, platform, TOGGLE, |from| from != REST),
                false,
            ),
            (
                "neither",
                without(settings, platform, TOGGLE, |_| true),
                false,
            ),
            (
                "another state",
                edited(settings, DEFAULT_PROFILE_ID, staying, platform),
                true,
            ),
        ] {
            let mut desk = Desk::new(&changed, platform, changed.keyboard_implementation);
            if switched {
                desk.tap(SWITCH);
            }
            let circle = desk.circle();
            for _ in 0..2 {
                button(&mut desk);
                let began = desk.records();
                button(&mut desk);
                if !began || desk.records() || desk.circle() != circle {
                    wrong.push((what, began, desk.records(), desk.circle()));
                }
            }
        }
        assert!(wrong.is_empty(), "{system}: {wrong:?}");
    });
}

/// Another profile applies in the middle of a dictation and has the command
/// in no recording: the recording goes on, and back in the first profile the
/// command ends it.
#[test]
fn a_dictation_that_met_a_profile_without_the_command_ends_back_in_its_own() {
    with_keys(|platform, settings, system| {
        let boxes = exits(settings, platform);
        let is = |exit: &&Exit| {
            exit.on == On::Command && exit.keys.as_deref() == Some(TOGGLE) && exit.from != REST
        };
        let removed = |exit: &Exit| Edit::RemoveExit {
            exit: exit.id.clone(),
        };
        let edits = boxes.iter().filter(is).map(removed).collect();
        let changed = edited(settings, WORK, edits, platform);
        for busy in [false, true] {
            let mut desk = Desk::new(&changed, platform, changed.keyboard_implementation);
            if busy {
                desk.busy = true;
                desk.commanded(TOGGLE);
                desk.commanded(TOGGLE);
            }
            desk.commanded(TOGGLE);
            if busy {
                desk.finish();
            }
            assert!(desk.records(), "{system}");
            desk.profile(Some(WORK));
            desk.commanded(TOGGLE);
            assert!(desk.records(), "{system}: not drawn there");
            desk.profile(None);
            desk.commanded(TOGGLE);
            assert!(!desk.records(), "{system}: ends, begun at work: {busy}");
        }
    });
}

/// Where no key comes to DanyWhere, the commands that end a recording may be
/// taken away as every box may: the recording is offered then, and "Cancel"
/// in the tray's menu ends it.
#[test]
fn without_keys_the_commands_that_end_a_recording_go_too() {
    everywhere(|platform, library, system| {
        if library != KeyboardImplementation::None {
            return;
        }
        let settings = factory(platform, library);
        let page = crate::workflow::page::editing(
            &settings,
            &crate::profile_layers::Scope::Defaults,
            platform,
        )
        .unwrap();
        let ends = page.exits.into_iter();
        let ends = ends.filter(|exit| exit.on == "command" && exit.from != REST);
        let edits: Vec<Edit> = ends
            .map(|exit| Edit::RemoveExit { exit: exit.id })
            .collect();
        assert!(!edits.is_empty(), "{system}");
        let mut changed = settings.clone();
        let edit = Edit::Several { edits };
        let said = stored::edit_layer(&mut changed, DEFAULT_PROFILE_ID, &edit, platform);
        assert!(said.is_ok(), "{system}: {said:?}");
        stored::settle(&mut changed, platform, None);
        let mut desk = Desk::new(&changed, platform, library);
        desk.commanded(TOGGLE);
        assert!(desk.records(), "{system}: it starts");
        desk.escape();
        assert!(!desk.records(), "{system}: and is cancelled");
    });
}

/// A command drawn as the instruction key's press leads to where that key is
/// down, and each end there waits for it to go up: with no key down no way
/// leads to rest, so the box doesn't run. The recording goes on as if nothing
/// had come, and the key ends it.
#[test]
fn a_command_that_would_wait_for_a_key_nobody_holds_does_nothing_and_the_key_still_ends() {
    let platform = KeyPlatform::Macos;
    let settings = factory(platform, KeyboardImplementation::HandyKeys);
    let known = known(&settings, platform);
    let boxes = exits(&settings, platform);
    let begins = |step: &WorkflowStep| step.action == Action::StartInstruction;
    let mut presses = boxes.iter().filter(|exit| exit.on == On::Press);
    let key = presses.find(|exit| exit.from == known.free && exit.steps.iter().any(begins));
    let key = key.expect("an instruction key");
    let changed = command_changed(&settings, &known, platform, Some(key), key.to);
    let mut desk = Desk::new(&changed, platform, changed.keyboard_implementation);
    for _ in 0..3 {
        desk.commanded(TOGGLE);
    }
    assert_eq!(desk.did(), ["start_recording"]);
    desk.tap(&known.key);
    assert!(!desk.records(), "the key ends it");
}

/// What the app hands over of a command names what it starts and ends with
/// after its boxes were taken away and added again.
#[test]
fn a_command_taken_away_and_added_again_starts_and_ends_as_before() {
    with_keys(|platform, settings, system| {
        let boxes = exits(settings, platform);
        let known = known(settings, platform);
        let mut edits = Vec::new();
        for exit in boxes.iter().filter(|exit| exit.on == On::Command) {
            edits.push(Edit::RemoveExit {
                exit: exit.id.clone(),
            });
        }
        for name in NAMES {
            edits.push(command_box(REST_, name, Target::Circle(known.free), None));
            let free = Target::Circle(known.free);
            edits.push(command_box(free, name, REST_, Some(&known.end)));
        }
        let changed = edited(settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&changed, platform, changed.keyboard_implementation);
        let read = |desk: &Desk, name| -> Toggled {
            crate::workflow::commands::read(&desk.shared.app().kept().made, name)
        };
        for name in NAMES {
            let read = read(&desk, name);
            assert!(
                read.binding_id.is_some() && read.end.is_some(),
                "{system}: {read:?}"
            );
            for busy in [false, true, false] {
                desk.busy = busy;
                desk.commanded(name);
                assert!(desk.records(), "{system}: {name}");
                desk.commanded(name);
                assert!(!desk.records(), "{system}: {name}");
                if busy {
                    desk.commanded(name);
                    desk.finish();
                    assert!(desk.records(), "{system}: {name}, remembered");
                    desk.busy = false;
                    desk.commanded(name);
                    assert!(!desk.records(), "{system}: {name}, remembered");
                }
            }
        }
    });
}

/// `settings` with the command that ends the recording in the free circle
/// drawn anew: it does what `like` does, nothing without one, and
/// leads to `to`.
fn command_changed(
    settings: &AppSettings,
    known: &Factory,
    platform: KeyPlatform,
    like: Option<&Exit>,
    to: u32,
) -> AppSettings {
    let gone = toggle_in(&exits(settings, platform), known.free).id.clone();
    let edits = vec![
        Edit::RemoveExit { exit: gone },
        Edit::AddExit {
            from: Target::Circle(known.free),
            on: On::Command,
            keys: Some(TOGGLE.to_string()),
            ms: None,
            to: Target::Circle(to),
            steps: like.map(|like| like.steps.clone()).unwrap_or_default(),
            like: like.map(|like| like.id.clone()),
        },
    ];
    drawn_on_the_page(settings, DEFAULT_PROFILE_ID, edits, platform)
}

fn toggle_in(boxes: &[Exit], circle: u32) -> &Exit {
    let is = |exit: &&Exit| exit.from == circle && crate::workflow::commands::is_for(exit, TOGGLE);
    boxes.iter().find(is).expect("the command is drawn")
}

/// What the page is told of a command's box in a recording is what happens:
/// `EditableExit::end` where it is drawn to end it, and among those that don't
/// run where nothing leads on from there. The page says by the first that no
/// command from outside ends the recording (`noCommandEnds` in
/// `src/components/settings/workflow/circleFacts.ts`).
#[test]
fn a_command_ends_a_recording_where_the_page_says_so_and_its_box_runs() {
    let platform = KeyPlatform::Macos;
    let settings = factory(platform, KeyboardImplementation::HandyKeys);
    let known = known(&settings, platform);
    let boxes = exits(&settings, platform);
    let mut starts = boxes.iter().filter(|exit| exit.on == On::Press);
    let held = starts.find(|exit| exit.from == REST).expect("a start").to;
    let to = |like, to| command_changed(&settings, &known, platform, like, to);
    for (what, changed, is_end, runs) in [
        ("as made", settings.clone(), true, true),
        (
            "leads on in the recording",
            to(None, known.free),
            false,
            true,
        ),
        (
            "ends where a recording has to run",
            to(Some(&known.end), held),
            true,
            false,
        ),
    ] {
        let scope = crate::profile_layers::Scope::Defaults;
        let page = crate::workflow::page::editing(&changed, &scope, platform).expect("a page");
        let mut said = page.exits.iter().filter(|exit| exit.from == known.free);
        let said = said.find(|exit| exit.on == "command" && exit.keys.as_deref() == Some(TOGGLE));
        let said = said.expect("it stands there");
        assert_eq!(said.end.is_some(), is_end, "{what}");
        let mut desk = Desk::new(&changed, platform, changed.keyboard_implementation);
        let kept = desk.shared.app().kept();
        let mut left_out = kept.runnable.not_running().iter();
        assert_eq!(left_out.all(|one| one.id != said.id), runs, "{what}");
        desk.commanded(TOGGLE);
        assert!(desk.records(), "{what}: it starts");
        desk.commanded(TOGGLE);
        assert_eq!(!desk.records(), is_end && runs, "{what}");
        if desk.records() {
            desk.tap(&known.key);
            assert!(!desk.records(), "{what}: the key ends it");
        }
    }
}
