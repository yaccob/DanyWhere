//! One box of an end shortcut changed in the diagram, and then a new end
//! shortcut in the settings: the new one does everywhere what the settings say
//! of it, and the changed box stays what the person made of it.

use super::*;
use crate::end_keys::EndChoice;
use crate::end_steps::ExitSteps;
use crate::workflow::edit::as_carried_out;
use crate::workflow::stored::{end_steps, replaced_by};

/// The choice when a dictation is post-processed, and whether the new end
/// asks for it.
const MODES: [(PostProcessMode, bool); 3] = [
    (PostProcessMode::WithInstructionKey, false),
    (PostProcessMode::WithInstructionKey, true),
    (PostProcessMode::Always, false),
];

/// The layer changed, and whether a recording of the person's own is drawn in
/// it.
const WHERE: [(&str, bool); 3] = [
    (DEFAULT_PROFILE_ID, false),
    (DEFAULT_PROFILE_ID, true),
    (WORK, true),
];

fn copy_of(rig: &Rig) -> Rig {
    Rig {
        settings: rig.settings.clone(),
        kept: rig.kept.clone(),
        platform: rig.platform,
    }
}

/// The lists of a new installation on `platform` (`factory`), or two ends
/// beside each other; with `library`.
fn rig_with(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    factory: bool,
    mode: PostProcessMode,
) -> Rig {
    let mut rig = Rig::on(platform);
    rig.store(|settings| {
        settings.keyboard_implementation = library;
        if factory {
            use crate::start_keys::{factory_hold_keys_on, factory_start_keys_on};
            let ends = crate::end_keys::factory_end_keys_on(platform);
            let instructions = crate::instruction_keys::factory_instruction_keys_on(platform);
            let lists = [
                ("start_keys", json!(factory_start_keys_on(platform))),
                ("hold_keys", json!(factory_hold_keys_on(platform))),
                ("end_keys", json!(ends)),
                ("instruction_keys", json!(instructions)),
            ];
            set_default_values(settings, &lists)?;
        }
        set_default_values(settings, &[("post_process_mode", json!(mode))])
    })
    .unwrap();
    rig.kept = Kept::default();
    rig.restart();
    rig
}

fn ends_with_the_new(rig: &Rig, id: &str, post_processes: bool) -> Value {
    let new = EndKey {
        append_text: "{Tab}".to_string(),
        post_processes,
        ..end("new", NEW)
    };
    with(&rig.values(id), "end_keys", json!(new))
}

/// The boxes of the lists' end shortcuts in layer `id`.
fn boxes_of_ends(rig: &Rig, id: &str) -> Vec<Exit> {
    let made = rig.runs(id);
    let of_a_key = |exit: &&Exit| {
        let origin = made.origins.get(&exit.id);
        exit.on == On::Press && matches!(origin, Some(Origin::Ends(EndChoice::Key(_))))
    };
    let exits = made.workflow.exits.iter();
    exits.filter(of_a_key).cloned().collect()
}

/// `steps` with the text put onto the clipboard and nothing after it.
fn onto_the_clipboard(steps: &[Step]) -> Vec<Step> {
    let mut steps = steps.to_vec();
    for step in &mut steps {
        if step.action == Action::Insert {
            step.action = Action::Clipboard;
        }
    }
    steps.retain(|step| !matches!(step.action, Action::TypeText | Action::SendKey));
    steps
}

/// What the boxes on [`NEW`] do in layer `id`, by the phase of the recording
/// they end; the same in every state of one phase.
fn says_of_the_new(rig: &Rig, id: &str, name: &str) -> Vec<(Phase, ExitSteps)> {
    let workflow = rig.runs(id).workflow;
    let phases = phases_of(&workflow);
    let mut says: Vec<(Phase, ExitSteps)> = Vec::new();
    for exit in &workflow.exits {
        if exit.on != On::Press || exit.keys.as_deref() != Some(NEW) {
            continue;
        }
        let phase = phases[&exit.from];
        let does = ExitSteps {
            steps: exit.steps.clone(),
            pieces: exit.pieces.clone(),
        };
        match says.iter().find(|(other, _)| *other == phase) {
            Some((_, others)) => assert!(does == *others, "{name}: {phase:?} differs"),
            None => says.push((phase, does)),
        }
    }
    says
}

/// What a dictation in layer `id` that ends at the box `exit` carries out;
/// `None` where that is what the settings say of its end.
fn carried_out_at(rig: &Rig, id: &str, exit: &Exit, spoken: bool) -> Option<ExitSteps> {
    let made = rig.runs(id);
    let Some(Origin::Ends(choice)) = made.origins.get(&exit.id) else {
        panic!("{} ends nothing", exit.id);
    };
    let settings = &rig.settings;
    let (ms, library) = (settings.hold_threshold_ms, settings.keyboard_implementation);
    end_steps(&rig.values(id), choice, spoken, ms, rig.platform, library)
}

/// Presses and lets go, in this order.
type Way = Vec<(bool, String)>;

/// The ways into a recording by the start and the instruction shortcut.
fn ways(values: &ProfileValues) -> Vec<Way> {
    let press = |keys: &str| (true, keys.to_string());
    let release = |keys: &str| (false, keys.to_string());
    let start = &values.start_keys[0].shortcut;
    let tapped = vec![press(start), release(start)];
    let mut ways = vec![tapped.clone()];
    for key in &values.instruction_keys {
        let mut held = tapped.clone();
        held.push(press(&key.shortcut));
        ways.push(held.clone());
        held.push(release(&key.shortcut));
        ways.push(held);
    }
    ways
}

/// One dictation after the other.
struct Played {
    workflow: Workflow,
    position: Position,
    now: u64,
}

impl Played {
    fn of(workflow: Workflow) -> Self {
        Self {
            workflow,
            position: Position::rest(),
            now: 0,
        }
    }

    /// The boxes `way` takes.
    fn takes(&mut self, way: &[(bool, String)]) -> Vec<Exit> {
        let mut taken = Vec::new();
        for (press, keys) in way {
            let event = match press {
                true => Event::Press(keys),
                false => Event::Release(keys),
            };
            self.now += 50;
            let ran = run::step(&self.workflow, &self.position, event, self.now);
            taken.extend(ran.taken.iter().map(|exit| exit.exit.clone()));
            self.position = ran.position;
        }
        taken
    }

    /// A tap of `keys` and every key let go that is still down, after which
    /// nothing runs any more.
    fn ends_by(&mut self, keys: &str, name: &str) -> Exit {
        let tap = [(true, keys.to_string()), (false, keys.to_string())];
        let mut taken = self.takes(&tap);
        let held = self.position.held.iter();
        let down: Way = held.map(|held| (false, held.keys.clone())).collect();
        taken.extend(self.takes(&down));
        assert_eq!(self.position.circle, 0, "{name}: at rest after {keys}");
        self.now += 10_000;
        let ends: Vec<&Exit> = taken.iter().filter(|exit| is_end(exit)).collect();
        assert_eq!(ends.len(), 1, "{name}: ends by {keys}");
        ends[0].clone()
    }
}

/// Every end's boxes in turn, one changed alone, then the new end; whether it
/// was played too.
fn one_box_and_then_the_new_end(rig: &Rig, id: &str, asks: bool, name: &str) -> usize {
    let mut played = 0;
    let expected = {
        let mut plain = copy_of(rig);
        let list = ends_with_the_new(&plain, id, asks);
        set(&mut plain, id, "end_keys", list).unwrap_or_else(|code| panic!("{name}: {code}"));
        says_of_the_new(&plain, id, name)
    };
    let boxes = boxes_of_ends(rig, id);
    assert!(boxes.len() > 1, "{name}: setup: several boxes");
    for one in boxes {
        let name = format!("{name}, {} out of {}", one.id, one.from);
        let mut rig = copy_of(rig);
        let edit = Edit::SetStepsOfEnd {
            exit: one.id.clone(),
            steps: onto_the_clipboard(&one.steps),
        };
        rig.edit(id, &edit)
            .unwrap_or_else(|code| panic!("{name}: {code}"));
        let state = |rig: &Rig| (rig.values(id).end_keys, rig.runs(id).workflow);
        let before = state(&rig);
        let find = |workflow: &Workflow| {
            let mut exits = workflow.exits.iter();
            exits.find(|exit| exit.id == one.id).cloned().unwrap()
        };
        let changed = find(&before.1);
        assert!(changed.steps != one.steps, "{name}: setup: changed");

        let list = ends_with_the_new(&rig, id, asks);
        let undo = replaced_by(&rig.settings, rig.platform, &[id], |next| match id {
            DEFAULT_PROFILE_ID => set_default_values(next, &[("end_keys", list.clone())]),
            id => set_profile_values(next, id, &[("end_keys", list.clone())]),
        })
        .undo;
        set(&mut rig, id, "end_keys", list.clone()).unwrap_or_else(|code| panic!("{name}: {code}"));
        rig.restart();

        // The new end is everywhere, as the settings say, and nothing else is
        // another.
        assert_eq!(not_ended_by(&rig, id, NEW), Vec::<u32>::new(), "{name}");
        let says = says_of_the_new(&rig, id, &name);
        for (phase, does) in &says {
            let listed = expected.iter().find(|(other, _)| other == phase);
            assert!(
                listed.is_some_and(|(_, listed)| listed == does),
                "{name}: {phase:?}"
            );
        }
        assert!(says.len() == expected.len(), "{name}: phases");
        let older = crate::workflow::complete::changing::older;
        let now = rig.runs(id).workflow;
        let (was, is) = (older(&before.1), older(&now));
        for exit in &was.exits {
            assert!(is.exits.contains(exit), "{name}: {exit:?}");
        }
        for exit in &is.exits {
            let added = !was.exits.contains(exit);
            assert!(!added || exit.keys.as_deref() == Some(NEW), "{name}");
        }

        // A dictation by the new end, one by the changed box, and a third.
        for way in ways(&rig.values(id)) {
            let mut dictations = Played::of(now.clone());
            let began = dictations.takes(&way);
            if dictations.position.circle != one.from {
                continue;
            }
            played += 1;
            let spoken = phases_of(&now)[&one.from] == Phase::Instruction;
            let phase = [Phase::Text, Phase::Instruction][usize::from(spoken)];
            let (_, listed) = expected.iter().find(|(other, _)| *other == phase).unwrap();
            let by_the_new = dictations.ends_by(NEW, &name);
            assert_eq!(by_the_new.steps, listed.steps, "{name}");
            assert_eq!(by_the_new.pieces, listed.pieces, "{name}");
            let does = carried_out_at(&rig, id, &by_the_new, spoken);
            assert!(does.is_none(), "{name}: the new end does {does:?}");

            assert!(dictations.takes(&way) == began, "{name}: the second");
            let by_the_changed = dictations.ends_by(changed.keys.as_deref().unwrap(), &name);
            assert_eq!(by_the_changed.id, one.id, "{name}");
            let does = carried_out_at(&rig, id, &by_the_changed, spoken);
            let drawn = ExitSteps {
                steps: as_carried_out(&changed.steps).to_vec(),
                pieces: changed.pieces.clone(),
            };
            // On Linux one whose key begins nothing doesn't run.
            let (running, _) = crate::workflow::stored::what_runs(rig.runs(id));
            let mut running = running.workflow.exits.iter();
            let runs = running.any(|exit| exit.id == one.id);
            assert!(runs || rig.platform == KeyPlatform::Linux, "{name}");
            assert!(
                !runs || does.as_ref() == Some(&drawn),
                "{name}: the changed box does {does:?}"
            );

            assert!(dictations.takes(&way) == began, "{name}: the third");
        }

        rig.store_made(MadeBy::TakenBack, |settings| {
            crate::workflow::page::undo_template(settings, &undo)
        })
        .unwrap_or_else(|code| panic!("{name}: {code}"));
        assert!(state(&rig) == before, "{name}: undone");
    }
    played
}

/// With the rules of `platform`, whichever system the test runs on.
fn on(platform: KeyPlatform) {
    crate::settings::on_system(platform, || with_its_lists(platform));
}

fn with_its_lists(platform: KeyPlatform) {
    for library in [
        KeyboardImplementation::HandyKeys,
        KeyboardImplementation::Tauri,
    ] {
        for factory in [false, true] {
            for (mode, asks) in MODES {
                for (id, draws) in WHERE {
                    let name = format!("{library:?}, factory: {factory}, {mode:?}, {asks}, {id}");
                    let check = |name: &str| {
                        let mut rig = rig_with(platform, library, factory, mode);
                        if draws {
                            rig.edit(id, &drawing(Ends::PressedAgain, "start_recording", &[]))
                                .unwrap();
                        }
                        let played = one_box_and_then_the_new_end(&rig, id, asks, name);
                        assert!(played > 0, "{name}: nothing played");
                    };
                    switched_off(|| check(&format!("{name}, drawn: {draws}, as it is")));
                    switched_on(|| check(&format!("{name}, drawn: {draws}, complete")));
                }
            }
        }
    }
}

#[test]
fn a_new_end_comes_beside_one_changed_box_on_macos() {
    on(KeyPlatform::Macos);
}

#[test]
fn a_new_end_comes_beside_one_changed_box_on_windows() {
    on(KeyPlatform::Windows);
}

#[test]
fn a_new_end_comes_beside_one_changed_box_on_linux() {
    on(KeyPlatform::Linux);
}

/// A spoken instruction only the person drew, with no shortcut of the lists
/// that leads to one: they say nothing of an end there, so the new one comes
/// to every other recording and leaves this one as it is drawn.
#[test]
fn a_new_end_leaves_an_instruction_alone_the_lists_have_no_shortcut_for() {
    everywhere(|rig, id, name| {
        let mut rig = rig();
        rig.edit(id, &drawing(Ends::PressedAgain, "start_instruction", &[]))
            .unwrap_or_else(|code| panic!("{name}: setup: {code}"));
        add_new_end(&mut rig, id).unwrap_or_else(|code| panic!("{name}: {code}"));
        let phases = phases_of(&rig.runs(id).workflow);
        let left = not_ended_by(&rig, id, NEW);
        assert!(!left.is_empty(), "{name}: setup: an instruction");
        for circle in left {
            assert_eq!(phases[&circle], Phase::Instruction, "{name}: {circle}");
        }
        assert!(!plays_an_end(&rig, id, NEW, false), "{name}");
        assert!(plays_an_end(&rig, id, DRAWN, false), "{name}: its own end");
    });
}
