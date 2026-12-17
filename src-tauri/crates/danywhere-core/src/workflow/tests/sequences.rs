//! Sequences of keys with their times, played through the workflow of real
//! lists: what today's coordinator does with them, or, where the approved
//! drawing and the user's later words differ from today, what they say.

use super::super::run::{next_due, step, Event, Position};
use super::super::*;
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::profiles::ProfileValues;
use crate::settings::{KeyboardImplementation, PostProcessMode, SystemFacts};
use crate::start_keys::StartKey;

/// A key reported down or up at a time in ms, a command from outside, or
/// the application in front changing to one whose profile has the
/// workflow of that index.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Key {
    Down(u64, &'static str),
    Up(u64, &'static str),
    Command(u64, &'static str),
    Switch(u64, usize),
}

/// One exit taken on the way: its steps and where it led.
#[derive(Debug, Clone)]
pub(crate) struct Taken {
    pub steps: Vec<Step>,
    pub to: u32,
}

/// The workflows a sequence plays through, the first one's from the start.
pub(crate) struct Player<'a>(&'a [Workflow]);

impl<'a> Player<'a> {
    pub(crate) fn new(workflows: &'a [Workflow]) -> Self {
        Self(workflows)
    }
}

/// Plays `keys` through the workflows from rest, as the app will: each
/// event at its moment, a tick at each hold time that passes between two
/// events, and at a change of the application the same state in the other
/// workflow ([`same_state`]). Every exit taken, in its order.
pub(crate) fn play(player: &Player, keys: &[Key]) -> Vec<Taken> {
    let mut workflow = &player.0[0];
    let mut position = Position::rest();
    let mut taken = Vec::new();
    for key in keys {
        let at = match *key {
            Key::Down(at, _) | Key::Up(at, _) | Key::Command(at, _) | Key::Switch(at, _) => at,
        };
        while let Some(due) = next_due(workflow, &position).filter(|due| *due < at) {
            let ran = step(workflow, &position, Event::Tick, due);
            assert_eq!(ran.refused, None);
            taken.extend(ran.taken.iter().map(|exit| Taken {
                steps: exit.steps.clone(),
                to: exit.to,
            }));
            position = ran.position;
        }
        let event = match *key {
            Key::Down(_, combo) => Event::Press(combo),
            Key::Up(_, combo) => Event::Release(combo),
            Key::Command(_, name) => Event::Command(name),
            Key::Switch(_, to) => {
                let next = &player.0[to];
                position = same_state(workflow, &position, next).unwrap_or_else(|| {
                    panic!("no circle in the other workflow means {position:?}")
                });
                workflow = next;
                continue;
            }
        };
        let ran = step(workflow, &position, event, at);
        assert_eq!(ran.refused, None);
        taken.extend(ran.taken.iter().map(|exit| Taken {
            steps: exit.steps.clone(),
            to: exit.to,
        }));
        position = ran.position;
    }
    taken
}

/// [`play`] through one workflow.
pub(crate) fn play1(workflow: &Workflow, keys: &[Key]) -> Vec<Taken> {
    play(&Player::new(std::slice::from_ref(workflow)), keys)
}

/// The steps of the end the keys came to, if they ended.
pub(crate) fn end_of(taken: &[Taken]) -> Option<Vec<Step>> {
    taken
        .iter()
        .find(|taken| {
            taken.to == REST
                && taken
                    .steps
                    .iter()
                    .any(|step| step.action == Action::StopRecording)
        })
        .map(|taken| taken.steps.clone())
}

fn actions(steps: &[Step]) -> Vec<Action> {
    steps.iter().map(|step| step.action.clone()).collect()
}

/// A new installation's values on `platform`.
fn factory(platform: KeyPlatform) -> ProfileValues {
    let facts = SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    ProfileValues::from_settings(&crate::settings::get_default_settings_for(&facts))
}

fn workflow_of(values: &ProfileValues, platform: KeyPlatform) -> Workflow {
    from_lists(values, 300, platform, KeyboardImplementation::HandyKeys).workflow
}

fn end(id: &str, shortcut: &str, append_text: &str, post_processes: bool) -> EndKey {
    EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        append_text: append_text.to_string(),
        post_processes,
        ..EndKey::default()
    }
}

/// The end of the factory's instruction key ⇥, held and released.
fn instruction_end_steps(values: &ProfileValues, platform: KeyPlatform) -> Vec<Action> {
    let mut steps = vec![
        Action::StopRecording,
        Action::Recognize,
        Action::PostProcessWithInstruction,
        Action::History,
        Action::Insert,
    ];
    let end = crate::instruction_keys::instruction_end(values, crate::instruction_keys::FACTORY_ID)
        .unwrap();
    let append = crate::append_text::for_value(&end.append_text);
    if !append.text.is_empty() {
        steps.push(Action::TypeText);
    }
    steps.extend(append.keys.iter().map(|_| Action::SendKey));
    let _ = platform;
    steps
}

const MAC_WIN: [KeyPlatform; 2] = [KeyPlatform::Macos, KeyPlatform::Windows];

#[test]
fn the_held_key_s_release_ends_only_its_own_combination() {
    // ⌃Space held, ⇥ pressed (⌃⇥), Space up at 200, ⇥ up later: ⇥ held
    // past the hold time sends with its own values (user, 519 a).
    for platform in MAC_WIN {
        let values = factory(platform);
        let w = workflow_of(&values, platform);
        let taken = play1(
            &w,
            &[
                Key::Down(0, "ctrl+space"),
                Key::Down(50, "ctrl+tab"),
                Key::Up(200, "ctrl+space"),
                Key::Up(600, "ctrl+tab"),
            ],
        );
        let end = end_of(&taken).unwrap_or_else(|| panic!("{platform:?}: no end: {taken:?}"));
        assert_eq!(
            actions(&end),
            instruction_end_steps(&values, platform),
            "{platform:?}"
        );
        // Space up once ⇥'s hold time passed: still ⇥'s end, at ⇥'s release.
        let late = play1(
            &w,
            &[
                Key::Down(0, "ctrl+space"),
                Key::Down(50, "ctrl+tab"),
                Key::Up(500, "ctrl+space"),
            ],
        );
        assert!(end_of(&late).is_none(), "{platform:?}: {late:?}");
    }
}

#[test]
fn the_hold_time_belongs_to_the_press_not_to_the_circle() {
    // ⌃Space held long, ⌃⇥ down at 1000, ⌃Space up at 1200, ⌃⇥ up at
    // 1350: ⌃⇥ was down 350 ms, held, and sends.
    for platform in MAC_WIN {
        let values = factory(platform);
        let w = workflow_of(&values, platform);
        let taken = play1(
            &w,
            &[
                Key::Down(0, "ctrl+space"),
                Key::Down(1000, "ctrl+tab"),
                Key::Up(1200, "ctrl+space"),
                Key::Up(1350, "ctrl+tab"),
            ],
        );
        let end = end_of(&taken).unwrap_or_else(|| panic!("{platform:?}: no end: {taken:?}"));
        assert_eq!(
            actions(&end),
            instruction_end_steps(&values, platform),
            "{platform:?}"
        );
    }
}

#[test]
fn the_instruction_key_with_a_hold_key_s_modifiers_works_in_a_free_recording() {
    // ⌃ held, ⌃Space tapped, ⌃⇥ tapped: the instruction begins, as
    // `instruction_keys::bindings_while_holding` registers ⌃⇥ for every
    // recording.
    for platform in MAC_WIN {
        let w = workflow_of(&factory(platform), platform);
        let taken = play1(
            &w,
            &[
                Key::Down(0, "ctrl+space"),
                Key::Up(100, "ctrl+space"),
                Key::Down(1000, "ctrl+tab"),
                Key::Up(1100, "ctrl+tab"),
            ],
        );
        assert!(
            taken.iter().any(|taken| taken
                .steps
                .iter()
                .any(|step| step.action == Action::StartInstruction)),
            "{platform:?}: {taken:?}"
        );
    }
}

/// Keys in the way of the user's: ⌃Space starts and holds, ⌃F8 holds, ↩
/// ends, right ⌥ ends.
fn with_ends() -> ProfileValues {
    let mut values = factory(KeyPlatform::Windows);
    values.post_process_mode = PostProcessMode::WithInstructionKey;
    values.start_keys = vec![StartKey {
        id: "start".to_string(),
        shortcut: "ctrl+space".to_string(),
    }];
    values.hold_keys = vec![
        end("hold_ctrl_space", "ctrl+space", " ", false),
        end("hold_ctrl_f8", "ctrl+f8", " ", false),
    ];
    values.end_keys = vec![
        end("return", "return", "{Enter}", false),
        end("option_right", "option_right", "\\n\\n", false),
    ];
    values
}

#[test]
fn a_held_key_s_modifier_may_go_up_before_an_end_is_pressed() {
    // ⌃Space held, ⌃ up, ↩ pressed: ↩ ends (519 a: only the main key's
    // release ends a combination, so ⌃Space is still held).
    let values = with_ends();
    let w = workflow_of(&values, KeyPlatform::Windows);
    let taken = play1(&w, &[Key::Down(0, "ctrl+space"), Key::Down(1000, "return")]);
    let end = end_of(&taken).unwrap_or_else(|| panic!("no end: {taken:?}"));
    assert_eq!(end.last().unwrap().key.as_deref(), Some("Enter"));
    // ⌃F8 held, right ⌥ as an end shortcut of modifiers only.
    let taken = play1(
        &w,
        &[Key::Down(0, "ctrl+f8"), Key::Down(1000, "option_right")],
    );
    let end = end_of(&taken).unwrap_or_else(|| panic!("no end: {taken:?}"));
    assert_eq!(end.last().unwrap().text.as_deref(), Some("\n\n"));
}

#[test]
fn a_short_hold_with_an_instruction_runs_on_as_today() {
    // ⌃Space down, ⌃⇥ tapped, Space up, all within the hold time: the
    // instruction runs on, as today; the approved drawing sends there
    // (table "drawing, today, model"; `SHORT_HOLD_WITH_INSTRUCTION_SENDS`).
    let platform = KeyPlatform::Macos;
    let values = factory(platform);
    let w = workflow_of(&values, platform);
    let taken = play1(
        &w,
        &[
            Key::Down(0, "ctrl+space"),
            Key::Down(50, "ctrl+tab"),
            Key::Up(80, "ctrl+tab"),
            Key::Up(100, "ctrl+space"),
        ],
    );
    assert!(end_of(&taken).is_none(), "{taken:?}");
    const { assert!(!SHORT_HOLD_WITH_INSTRUCTION_SENDS) };
}

#[test]
fn an_end_and_an_instruction_key_on_one_combination_are_the_end_s() {
    // A store from before with the end shortcut ⇥, to which the factory's
    // instruction key ⇥ came: the end is registered first and keeps it.
    for platform in MAC_WIN {
        let mut values = factory(platform);
        values
            .end_keys
            .push(end("tab_end", "tab", "{Enter}", false));
        let made = from_lists(&values, 300, platform, KeyboardImplementation::HandyKeys);
        assert_eq!(made.left_out, vec![], "{platform:?}");
        let w = made.workflow;
        let taken = play1(
            &w,
            &[
                Key::Down(0, "ctrl+space"),
                Key::Up(100, "ctrl+space"),
                Key::Down(1000, "tab"),
            ],
        );
        let end = end_of(&taken).unwrap_or_else(|| panic!("{platform:?}: no end: {taken:?}"));
        assert_eq!(end.last().unwrap().key.as_deref(), Some("Enter"));
    }
}

#[test]
fn a_prompt_goes_along_only_with_the_end_s_post_processing_box() {
    // "Always" post-processes an end without its box, but without its
    // prompt (`end_steps::steps_of`).
    let platform = KeyPlatform::Windows;
    let mut values = with_ends();
    values.post_process_mode = PostProcessMode::Always;
    values.end_keys[0].prompt_id = "mail_reply".to_string();
    let w = workflow_of(&values, platform);
    let taken = play1(
        &w,
        &[
            Key::Down(0, "ctrl+space"),
            Key::Up(100, "ctrl+space"),
            Key::Down(1000, "return"),
        ],
    );
    let end = end_of(&taken).unwrap_or_else(|| panic!("no end: {taken:?}"));
    let post = end
        .iter()
        .find(|step| step.action == Action::PostProcess)
        .expect("post-processes");
    assert_eq!(post.prompt_id, None);
    // With the box it goes along.
    values.end_keys[0].post_processes = true;
    let w = workflow_of(&values, platform);
    let end = end_of(&play1(
        &w,
        &[
            Key::Down(0, "ctrl+space"),
            Key::Up(100, "ctrl+space"),
            Key::Down(1000, "return"),
        ],
    ))
    .unwrap();
    let post = end
        .iter()
        .find(|step| step.action == Action::PostProcess)
        .unwrap();
    assert_eq!(post.prompt_id.as_deref(), Some("mail_reply"));
}
