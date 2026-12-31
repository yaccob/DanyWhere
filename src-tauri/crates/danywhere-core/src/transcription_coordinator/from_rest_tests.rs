//! A spoken instruction from rest: a workflow, built by hand, whose exit at
//! rest starts the recording as the instruction from its first moment
//! (A8 at rest). The coordinator carries it out as the run decides, its
//! instruction keys do nothing during it, and Escape cancels it as any
//! recording. `from_lists` never makes such an exit.

use std::sync::Arc;

use super::*;
use crate::profiles::ProfileValues;
use crate::workflow::{Action, Exit, Kept, Made, On, Origin, Step as WorkflowStep, Workflow};

const BINDING: &str = "start_key:instruction";
const END: &str = "end_1";
const HOLD: &str = "hold_1";
const THRESHOLD: Duration = Duration::from_millis(300);

fn exit(id: &str, from: u32, on: On, keys: &str, to: u32, steps: Vec<WorkflowStep>) -> Exit {
    Exit {
        id: id.to_string(),
        from,
        on,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        steps,
        pieces: None,
        extra: Default::default(),
    }
}

/// F8 starts the spoken instruction at rest: tapped, its next press sends
/// it; held, its release does; the command `toggle` starts and sends it.
/// Every exit that starts or ends stands for an entry.
fn workflow() -> Arc<Kept> {
    workflow_sent_by(EndChoice::Held(HOLD.to_string()))
}

/// [`workflow`], whose release after a hold sends as `held` does.
fn workflow_sent_by(held: EndChoice) -> Arc<Kept> {
    let send = || {
        [
            Action::StopRecording,
            Action::Recognize,
            Action::PostProcessWithInstruction,
            Action::History,
            Action::Insert,
        ]
        .into_iter()
        .map(WorkflowStep::of)
        .collect::<Vec<_>>()
    };
    let start = || vec![WorkflowStep::of(Action::StartInstruction)];
    let mut workflow = Workflow::new(THRESHOLD.as_millis() as u64);
    workflow.exits = vec![
        exit("i1", 0, On::Press, "f8", 1, start()),
        exit("i2", 1, On::Release, "f8", 2, vec![]),
        exit("i3", 1, On::Time, "f8", 3, vec![]),
        exit("i4", 2, On::Press, "f8", 0, send()),
        exit("i5", 3, On::Release, "f8", 0, send()),
        exit("c1", 0, On::Command, crate::workflow::TOGGLE, 4, start()),
        exit("c2", 4, On::Command, crate::workflow::TOGGLE, 0, send()),
    ];
    let starts = Origin::Starts {
        binding_id: BINDING.to_string(),
    };
    let made = Made {
        workflow,
        left_out: Vec::new(),
        not_carried_out: Default::default(),
        registered_by: (
            crate::append_text::KeyPlatform::Macos,
            crate::settings::KeyboardImplementation::HandyKeys,
        ),
        origins: [
            ("i1", starts.clone()),
            ("c1", starts),
            ("i4", Origin::Ends(EndChoice::Key(END.to_string()))),
            ("i5", Origin::Ends(held)),
            (
                "c2",
                Origin::Ends(EndChoice::Start("instruction".to_string())),
            ),
        ]
        .into_iter()
        .map(|(id, origin)| (id.to_string(), origin))
        .collect(),
    };
    assert_eq!(
        crate::workflow::errors(&crate::workflow::check(
            &made.workflow,
            &crate::workflow::CheckContext::new(
                crate::append_text::KeyPlatform::Macos,
                crate::settings::KeyboardImplementation::HandyKeys,
            ),
        )),
        Vec::<&crate::workflow::Problem>::new()
    );
    Arc::new(Kept::of(made, true, ProfileValues::default(), None))
}

/// What the runner was asked to do, in order.
struct Recorder {
    kept: Arc<Kept>,
    did: Vec<String>,
    /// Whether a start of the instruction begins.
    begins: bool,
}

impl EffectRunner for Recorder {
    fn start(&mut self, binding_id: &str, _hotkey: &str) -> bool {
        self.did.push(format!("start {binding_id}"));
        true
    }
    fn start_instruction(&mut self, binding_id: &str, hotkey: &str) -> bool {
        self.did
            .push(format!("start instruction {binding_id} ({hotkey})"));
        self.begins
    }
    fn stop(&mut self, binding_id: &str, _hotkey: &str, end: &EndChoice) {
        self.did.push(format!("stop {binding_id} {end:?}"));
    }
    fn discard(&mut self, binding_id: &str) {
        self.did.push(format!("discard {binding_id}"));
    }
    fn phase(&mut self, phase: RecordingPhase) {
        self.did.push(format!("{phase:?}"));
    }
    fn phase_changed(&mut self, _from: DictationPhase, _to: DictationPhase) {}
    fn cancel(&mut self, cancelling: &Cancelling) {
        self.did.push(format!("cancel {}", cancelling.recording));
    }
    fn roles(&mut self, binding_id: &str) -> crate::start_keys::Roles {
        self.kept.roles.get(binding_id).cloned().unwrap_or_default()
    }
    fn begin_instruction(
        &mut self,
        binding_id: &str,
        instruction_id: &str,
        _pressed_at: Instant,
    ) -> bool {
        self.did
            .push(format!("cut {binding_id} to {instruction_id}"));
        true
    }
    fn workflow(&mut self) -> Option<Arc<Kept>> {
        Some(self.kept.clone())
    }
}

/// The coordinator's thread with the recorder, its state, and the moment
/// its first key went down.
struct Thread {
    runner: Recorder,
    state: CoordinatorState,
    reported: Reported,
    t0: Instant,
}

impl Thread {
    fn new() -> Self {
        Self::with(workflow())
    }

    fn with(kept: Arc<Kept>) -> Self {
        Self {
            runner: Recorder {
                kept,
                did: Vec::new(),
                begins: true,
            },
            state: CoordinatorState::new(),
            reported: Reported::default(),
            t0: Instant::now(),
        }
    }

    fn step(&mut self, step: Step) {
        handle_step(&mut self.runner, &mut self.state, &mut self.reported, step);
    }

    /// F8 goes down or up `ms` after the first key.
    fn key(&mut self, is_pressed: bool, ms: u64) {
        let at = self.t0 + Duration::from_millis(ms);
        self.step(Step::Command(Command::Input(InputEvent {
            binding_id: BINDING.to_string(),
            hotkey_string: "f8".to_string(),
            is_pressed,
            hold_threshold: THRESHOLD,
            external: None,
            received_at: at,
            roles: crate::start_keys::Roles::default(),
        })));
        if !is_pressed {
            self.step(Step::GraceExpired);
        }
    }

    /// The command `--toggle-transcription` as the app sends it for this
    /// workflow (`workflow::commands::command`).
    fn command(&mut self) {
        let made = &self.runner.kept.made;
        let command = crate::workflow::commands::read(made, crate::workflow::TOGGLE);
        let binding_id = command.binding_id.clone().expect("it starts");
        self.step(Step::Command(Command::Input(InputEvent {
            binding_id,
            hotkey_string: "toggle".to_string(),
            is_pressed: true,
            hold_threshold: THRESHOLD,
            external: Some(External::Command(command)),
            received_at: Instant::now(),
            roles: crate::start_keys::Roles::default(),
        })));
    }

    fn did(&mut self) -> Vec<String> {
        std::mem::take(&mut self.runner.did)
    }

    fn in_step(&self) {
        assert_eq!(
            self.state.follow.differed, 0,
            "{:?}",
            self.state.follow.last_difference
        );
    }
}

fn started() -> Vec<String> {
    vec![
        format!("start instruction {BINDING} (f8)"),
        "Started".to_string(),
    ]
}

#[test]
fn tapped_it_starts_the_instruction_and_the_next_press_sends_it() {
    let mut thread = Thread::new();
    thread.key(true, 0);
    assert_eq!(thread.did(), started());
    assert_eq!(thread.state.stage, Stage::Instruction(BINDING.to_string()));
    assert_eq!(
        thread.state.phase(),
        DictationPhase::Recording {
            locked: false,
            shown: true
        }
    );
    thread.key(false, 100);
    assert_eq!(thread.did(), ["Locked"]);
    thread.key(true, 2_000);
    assert_eq!(
        thread.did(),
        [
            format!("stop {BINDING} Key(\"{END}\")"),
            "Stopped".to_string()
        ]
    );
    assert_eq!(thread.state.stage, Stage::Processing);
    thread.in_step();
}

#[test]
fn held_its_release_sends_it() {
    let mut thread = Thread::new();
    thread.key(true, 0);
    assert_eq!(thread.did(), started());
    thread.key(false, 900);
    assert_eq!(
        thread.did(),
        [
            format!("stop {BINDING} Held(\"{HOLD}\")"),
            "Stopped".to_string()
        ]
    );
    thread.in_step();
}

/// The templates' key sends at its release as the instruction shortcut's
/// release does, an end no hold shortcut has.
#[test]
fn held_its_release_sends_it_as_an_instruction_shortcut_s_does() {
    let end = EndChoice::Instruction("instruction_tab".to_string());
    let mut thread = Thread::with(workflow_sent_by(end.clone()));
    thread.key(true, 0);
    assert_eq!(thread.did(), started());
    thread.key(false, 900);
    assert_eq!(
        thread.did(),
        [format!("stop {BINDING} {end:?}"), "Stopped".to_string()]
    );
    thread.in_step();
    // Tapped, it runs on until its next press.
    let mut thread = Thread::with(workflow_sent_by(end));
    thread.key(true, 0);
    thread.did();
    thread.key(false, 100);
    assert_eq!(thread.did(), ["Locked"]);
    thread.key(true, 2_000);
    assert_eq!(thread.did().len(), 2);
    thread.in_step();
}

#[test]
fn a_command_starts_it_and_the_next_command_sends_it() {
    let mut thread = Thread::new();
    thread.command();
    assert_eq!(
        thread.did(),
        [
            format!("start instruction {BINDING} (toggle)"),
            "Started".to_string(),
            "Locked".to_string(),
        ]
    );
    thread.command();
    assert_eq!(
        thread.did(),
        [
            format!("stop {BINDING} Start(\"instruction\")"),
            "Stopped".to_string()
        ]
    );
    thread.in_step();
}

#[test]
fn escape_cancels_it_as_any_recording() {
    let mut thread = Thread::new();
    thread.key(true, 0);
    thread.key(false, 100);
    thread.did();
    thread.step(Step::Command(Command::Cancel));
    assert_eq!(thread.did(), ["cancel true", "Cancelled"]);
    assert_eq!(thread.state.stage, Stage::Idle);
    // The next press starts afresh.
    thread.key(true, 3_000);
    assert_eq!(thread.did(), started());
}

#[test]
fn the_instruction_keys_do_nothing_during_it() {
    let mut thread = Thread::new();
    thread.key(true, 0);
    thread.key(false, 100);
    thread.did();
    for is_pressed in [true, false] {
        thread.step(Step::Command(Command::InstructionKey {
            instruction_id: "instruction_1795300000001".to_string(),
            key: "tab".to_string(),
            is_pressed,
            hold_threshold: THRESHOLD,
            received_at: thread.t0 + Duration::from_millis(1_000),
        }));
    }
    assert_eq!(thread.did(), Vec::<String>::new());
    assert_eq!(thread.state.stage, Stage::Instruction(BINDING.to_string()));
    // F8 still sends it.
    thread.key(true, 2_000);
    assert_eq!(
        thread.did(),
        [
            format!("stop {BINDING} Key(\"{END}\")"),
            "Stopped".to_string()
        ]
    );
}

#[test]
fn a_start_that_didn_t_begin_leaves_the_coordinator_at_rest() {
    let mut thread = Thread::new();
    thread.runner.begins = false;
    thread.key(true, 0);
    assert_eq!(
        thread.did(),
        [
            format!("start instruction {BINDING} (f8)"),
            "StartFailed".to_string()
        ]
    );
    assert_eq!(thread.state.stage, Stage::Idle);
    thread.key(false, 100);
    thread.runner.begins = true;
    thread.key(true, 2_000);
    assert_eq!(thread.did(), started());
}

#[test]
fn a_press_remembered_while_a_dictation_is_at_work_starts_the_instruction() {
    let mut thread = Thread::new();
    thread.key(true, 0);
    thread.key(false, 100);
    thread.key(true, 2_000);
    thread.key(false, 2_100);
    thread.did();
    // Pressed and let go of while the last one is processed: a tap.
    thread.key(true, 3_000);
    thread.key(false, 3_100);
    assert_eq!(thread.did(), Vec::<String>::new());
    thread.step(Step::Command(Command::ProcessingFinished));
    assert_eq!(
        thread.did(),
        [started(), vec!["Locked".to_string()]].concat()
    );
    assert_eq!(thread.state.stage, Stage::Instruction(BINDING.to_string()));
}

/// The workflow has a hold time of its own, longer than the settings': let
/// go of in between, the key was tapped, while the last dictation was
/// processed or once the instruction runs.
#[test]
fn a_remembered_instruction_goes_by_its_workflow_s_hold_time() {
    for (ms, is_hold) in [(600, false), (1_200, true)] {
        for during in [true, false] {
            let mut made = workflow().made.clone();
            made.workflow.hold_ms = 900;
            let kept = Kept::of(made, true, ProfileValues::default(), None);
            let mut thread = Thread::with(Arc::new(kept));
            thread.key(true, 0);
            thread.key(false, 100);
            thread.key(true, 2_000);
            thread.key(false, 2_100);
            thread.key(true, 3_000);
            if during {
                thread.key(false, 3_000 + ms);
                thread.step(Step::Command(Command::ProcessingFinished));
            } else {
                thread.step(Step::Command(Command::ProcessingFinished));
                thread.key(false, 3_000 + ms);
            }
            let stage = match (is_hold, during) {
                (false, _) => Stage::Instruction(BINDING.to_string()),
                (true, true) => Stage::Idle,
                (true, false) => Stage::Processing,
            };
            assert_eq!(thread.state.stage, stage, "{ms} ms, during: {during}");
        }
    }
}

// ---- an ordinary start added at rest ----------------------------------------

/// The factory's workflow on macOS with handy-keys, with F9 added at rest
/// as a start of its own (`workflow:<exit>`), which its next press ends as
/// the factory's press end does: a change of the page, checked.
fn with_own_start() -> (Arc<Kept>, EndChoice) {
    use crate::append_text::KeyPlatform;
    use crate::settings::KeyboardImplementation;
    use crate::workflow::change::apply;
    use crate::workflow::edit::{origins_of, Edit, EditContext, Target};
    let facts = crate::settings::SystemFacts {
        platform: Some(KeyPlatform::Macos),
        ..crate::settings::SystemFacts::default()
    };
    let values = crate::settings::loaded_for(&facts, serde_json::json!({}))
        .default_values
        .unwrap();
    let lists = crate::workflow::from_lists(
        &values,
        THRESHOLD.as_millis() as u64,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    let press_end = lists
        .workflow
        .exits
        .iter()
        .find(|exit| {
            exit.on == On::Press
                && exit.from != 0
                && crate::workflow::complete::testing::rests(&lists.workflow.exits, exit.to)
                && exit.steps.first().map(|step| &step.action) == Some(&Action::StopRecording)
        })
        .unwrap()
        .clone();
    let Some(Origin::Ends(end)) = lists.origins.get(&press_end.id).cloned() else {
        panic!("the press end stands for an end");
    };
    let edit = Edit::Several {
        edits: vec![
            Edit::AddExit {
                from: Target::Circle(0),
                on: On::Press,
                keys: Some("f9".to_string()),
                ms: None,
                to: Target::New(1),
                steps: vec![WorkflowStep::of(Action::StartRecording)],
                like: None,
            },
            Edit::AddExit {
                from: Target::New(1),
                on: On::Press,
                keys: Some("f9".to_string()),
                ms: None,
                to: Target::Circle(0),
                steps: press_end.steps.clone(),
                like: Some(press_end.id.clone()),
            },
        ],
    };
    let context = EditContext {
        checks: crate::workflow::CheckContext::new(
            KeyPlatform::Macos,
            KeyboardImplementation::HandyKeys,
        ),
        lists: &lists,
    };
    let edited = apply(&lists.workflow, &edit, &context).unwrap().workflow;
    let made = Made {
        origins: origins_of(&edited, &lists),
        workflow: edited,
        left_out: Vec::new(),
        not_carried_out: Default::default(),
        registered_by: (
            crate::append_text::KeyPlatform::Macos,
            crate::settings::KeyboardImplementation::HandyKeys,
        ),
    };
    (Arc::new(Kept::of(made, true, values, None)), end)
}

#[test]
fn an_ordinary_start_added_at_rest_starts_and_ends_through_the_coordinator() {
    let (kept, end) = with_own_start();
    let binding = crate::workflow::decide::binding_of_exit(
        &kept
            .made
            .workflow
            .exits
            .iter()
            .find(|exit| exit.from == 0 && exit.keys.as_deref() == Some("f9"))
            .unwrap()
            .id,
    );
    let roles = kept.roles.get(&binding).cloned().unwrap_or_default();
    let mut thread = Thread::with(kept);
    let key = |thread: &mut Thread, is_pressed: bool, ms: u64| {
        let at = thread.t0 + Duration::from_millis(ms);
        thread.step(Step::Command(Command::Input(InputEvent {
            binding_id: binding.clone(),
            hotkey_string: "f9".to_string(),
            is_pressed,
            hold_threshold: THRESHOLD,
            external: None,
            received_at: at,
            roles: roles.clone(),
        })));
        if !is_pressed {
            thread.step(Step::GraceExpired);
        }
    };
    key(&mut thread, true, 0);
    // A start without a hold of its own is locked from its press, as a
    // start shortcut of the lists is.
    assert_eq!(
        thread.did(),
        [
            format!("start {binding}"),
            "Started".to_string(),
            "Locked".to_string()
        ]
    );
    key(&mut thread, false, 100);
    assert_eq!(thread.did(), Vec::<String>::new());
    key(&mut thread, true, 2_000);
    assert_eq!(
        thread.did(),
        [format!("stop {binding} {end:?}"), "Stopped".to_string()]
    );
    assert_eq!(thread.state.stage, Stage::Processing);
    thread.in_step();
}
