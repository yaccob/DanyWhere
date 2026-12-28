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

/// A command drawn to go on to the spoken instruction, as an instruction
/// key's box: what the page takes happens, and the command drawn there ends
/// it.
#[test]
fn a_command_drawn_as_an_instruction_key_never_leaves_a_recording_without_an_end() {
    with_keys(|platform, settings, system| {
        let boxes = exits(settings, platform);
        let known = known(settings, platform);
        let cuts = |exit: &&Exit| {
            let starts = |step: &WorkflowStep| step.action == Action::StartInstruction;
            exit.from == known.free && exit.on == On::Press && exit.steps.iter().any(starts)
        };
        let Some(cut) = boxes.iter().find(cuts) else {
            return;
        };
        let is = |exit: &&Exit| {
            exit.from == known.free
                && exit.on == On::Command
                && exit.keys.as_deref() == Some(TOGGLE)
        };
        let end = boxes.iter().find(is).expect("an end");
        let edits = vec![
            Edit::SetSteps {
                exit: end.id.clone(),
                steps: cut.steps.clone(),
            },
            Edit::SetTarget {
                exit: end.id.clone(),
                to: Target::Circle(cut.to),
            },
        ];
        let mut changed = settings.clone();
        let edit = Edit::Several { edits };
        let said = stored::edit_layer(&mut changed, DEFAULT_PROFILE_ID, &edit, platform);
        let Ok(_) = said else {
            println!("{system}: refused {said:?}");
            return;
        };
        stored::settle(&mut changed, platform, None);
        let mut desk = Desk::new(&changed, platform, changed.keyboard_implementation);
        for _ in 0..3 {
            desk.commanded(TOGGLE);
        }
        println!("{system}: {:?}", desk.did());
        assert!(!desk.records(), "{system}");
    });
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

/// What the page is told of a command's box is what happens: whatever the
/// box does and wherever it leads, `EditableExit::end` names an end exactly
/// where the command ends the recording of that circle. The page says by it
/// that no command from outside ends the recording there (`noCommandEnds`
/// in `src/components/settings/workflow/circleFacts.ts`).
#[test]
fn the_page_is_told_which_commands_end_the_recording_of_their_circle() {
    let (taken, refused) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
    let told = std::cell::RefCell::new(std::collections::BTreeSet::new());
    with_keys(|platform, settings, system| {
        let bare = without(settings, platform, TOGGLE, |from| from != REST);
        let bare = without(&bare, platform, TOGGLE_POST_PROCESS, |from| from != REST);
        let boxes = exits(&bare, platform);
        let targets: std::collections::BTreeSet<u32> = boxes.iter().map(|exit| exit.to).collect();
        let mut wrong = Vec::new();
        for (circle, _) in in_each_circle(&bare, platform) {
            // What the form offers: nothing, or what an exit of the circle does.
            let likes = boxes.iter().filter(|exit| exit.from == circle).map(Some);
            for like in likes.chain([None]) {
                for to in &targets {
                    let edit = Edit::AddExit {
                        from: Target::Circle(circle),
                        on: On::Command,
                        keys: Some(TOGGLE.to_string()),
                        ms: None,
                        to: Target::Circle(*to),
                        steps: like.map(|like| like.steps.clone()).unwrap_or_default(),
                        like: like.map(|like| like.id.clone()),
                    };
                    let mut changed = bare.clone();
                    let said =
                        stored::edit_layer(&mut changed, DEFAULT_PROFILE_ID, &edit, platform);
                    if said.is_err() {
                        refused.set(refused.get() + 1);
                        continue;
                    }
                    taken.set(taken.get() + 1);
                    stored::settle(&mut changed, platform, None);
                    let scope = crate::profile_layers::Scope::Defaults;
                    let page = crate::workflow::page::editing(&changed, &scope, platform)
                        .expect("the defaults");
                    assert!(page.runs, "{system}: the workflow runs");
                    let says = page.exits.iter().any(|exit| {
                        exit.from == circle && exit.on == "command" && exit.end.is_some()
                    });
                    let mut desks = in_each_circle(&changed, platform);
                    let desk = desks.get_mut(&circle).expect("still reached");
                    desk.commanded(TOGGLE);
                    let ends = !desk.records();
                    told.borrow_mut().insert(says);
                    if says != ends {
                        wrong.push(format!(
                            "in {circle} to {to} like {:?}: says {says}, ends {ends}, {:?}",
                            like.map(|like| &like.steps),
                            desk.did()
                        ));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{system}: {wrong:#?}");
    });
    println!("{} boxes taken, {} refused", taken.get(), refused.get());
    assert!(taken.get() > 20 && told.borrow().len() == 2);
}

/// However the boxes were changed one after the other, also into circles
/// that go on in the recording or that had other steps before: of each
/// circle a recording comes to the page is told of both commands what they
/// do there, so its sentence that none ends the recording is true.
#[test]
fn after_any_changes_the_page_is_told_which_commands_end_a_recording() {
    let numbers = std::cell::RefCell::new(Numbers(71_201));
    let (changed_by, none_ends) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
    with_keys(|platform, settings, system| {
        let mut numbers = numbers.borrow_mut();
        let bare = without(settings, platform, TOGGLE, |from| from != REST);
        let bare = without(&bare, platform, TOGGLE_POST_PROCESS, |from| from != REST);
        let mut wrong = Vec::new();
        for case in 0..40 {
            // Every other time no recording has a command at first.
            let mut changed = [settings, &bare][case % 2].clone();
            let mut said = Vec::new();
            for _ in 0..12 {
                let boxes = exits(&changed, platform);
                let mut any = || &boxes[numbers.below(boxes.len())];
                let (one, other, third) = (any(), any(), any());
                let id = one.id.clone();
                let command = On::Command;
                let edit = match numbers.below(6) {
                    0 | 1 => Edit::AddExit {
                        from: Target::Circle(one.from),
                        on: command,
                        keys: Some(NAMES[numbers.below(2)].to_string()),
                        ms: None,
                        to: Target::Circle(third.from),
                        steps: other.steps.clone(),
                        like: Some(other.id.clone()),
                    },
                    2 if one.on == command => Edit::RemoveExit { exit: id },
                    3 if one.from != REST => Edit::RemoveExit { exit: id },
                    4 => Edit::SetSteps {
                        exit: id,
                        steps: other.steps.clone(),
                    },
                    _ => Edit::SetTarget {
                        exit: id,
                        to: Target::Circle(other.from),
                    },
                };
                let mut next = changed.clone();
                if stored::edit_layer(&mut next, DEFAULT_PROFILE_ID, &edit, platform).is_ok() {
                    stored::settle(&mut next, platform, None);
                    said.push(edit);
                    changed = next;
                }
            }
            changed_by.set(changed_by.get() + said.len());
            let scope = crate::profile_layers::Scope::Defaults;
            let page = crate::workflow::page::editing(&changed, &scope, platform).unwrap();
            assert!(page.runs, "{system} {case}: {said:?}");
            for (circle, desk) in in_each_circle(&changed, platform) {
                let of = |name: &str| {
                    page.exits.iter().any(|exit| {
                        (exit.from, exit.on.as_str()) == (circle, "command")
                            && exit.keys.as_deref() == Some(name)
                            && exit.end.is_some()
                    })
                };
                let ends = NAMES.map(|name| {
                    let mut desk = desk.clone();
                    desk.commanded(name);
                    !desk.records()
                });
                none_ends.set(none_ends.get() + usize::from(ends == [false, false]));
                if NAMES.map(of) != ends {
                    wrong.push(format!(
                        "case {case}, circle {circle}: said {:?}, ends {ends:?}, after {said:?}",
                        NAMES.map(of)
                    ));
                }
            }
        }
        let some = wrong.first();
        assert!(some.is_none(), "{system}: {} wrong, {some:?}", wrong.len());
    });
    println!("{} changes, {} circles", changed_by.get(), none_ends.get());
    assert!(changed_by.get() > 200 && none_ends.get() > 20);
}
