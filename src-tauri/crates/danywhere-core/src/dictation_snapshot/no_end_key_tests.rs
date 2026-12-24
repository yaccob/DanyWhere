//! A workflow a person changed until no end shortcut has a box in it: the
//! page takes every box away one by one or together (`Edit::RemoveExit`), and
//! nothing refuses the last one, since Escape and the commands from outside
//! still lead to rest. The ends no key makes (the overlay's button "Insert",
//! "Copy Last Transcript" during a recording and the services) and the
//! command `--toggle-transcription` then follow the boxes of the hold
//! shortcuts, and where no key's box says it the text goes in as it was
//! spoken (`workflow::stored::no_exit`).

use super::no_exit_tests::{as_held, edited};
use super::*;
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::profiles::{ensure_profiles, DEFAULT_PROFILE_ID};
use crate::settings::{
    get_default_settings_for, KeyboardImplementation, PostProcessMode, SystemFacts,
};
use crate::workflow::edit::Edit;
use crate::workflow::stored::check_names::{at_any_end, at_end, End, MadeBy};
use crate::workflow::stored::{runs, Source};
use crate::workflow::{
    from_lists, Action, Exit, On, Origin, PiecesOverride, RuleOverride, Step, Workflow, REST,
    TOGGLE,
};

const START: &str = "start_key:start";
const HOLD: &str = "hold_1795300000003";

const MODES: [PostProcessMode; 3] = [
    PostProcessMode::Never,
    PostProcessMode::WithInstructionKey,
    PostProcessMode::Always,
];

/// An instruction shortcut that can go down while any other key is held, which
/// not every system's own can.
fn instruction_key() -> EndKey {
    EndKey {
        id: "instruction_1795300000004".to_string(),
        shortcut: "ctrl+option+i".to_string(),
        ..EndKey::default()
    }
}

/// A new installation in `mode` once its first setup is finished, with
/// [`instruction_key`].
fn factory(mode: PostProcessMode) -> AppSettings {
    as_held(AppSettings {
        instruction_keys: vec![instruction_key()],
        ..super::no_exit_tests::factory(mode)
    })
}

/// The factory's start and end shortcuts with a hold shortcut on a
/// combination of its own, which post-processes on request where `asks`, and
/// [`instruction_key`].
fn with_own_hold(mode: PostProcessMode, asks: bool) -> AppSettings {
    let mut settings = crate::end_keys::with_builtin_ends(crate::settings::get_default_settings());
    settings.post_process_mode = mode;
    settings.hold_keys = vec![EndKey {
        id: HOLD.to_string(),
        shortcut: "ctrl+option+h".to_string(),
        post_processes: asks,
        send_context: true,
        ..EndKey::default()
    }];
    settings.instruction_keys = vec![instruction_key()];
    settings.end_keys.iter_mut().for_each(|end| {
        end.send_context = false;
    });
    as_held(settings)
}

fn is_post_processing(step: &Step) -> bool {
    crate::workflow::step_values::post_processes(&step.action)
}

fn remove(exit: &Exit) -> Option<Edit> {
    Some(Edit::RemoveExit {
        exit: exit.id.clone(),
    })
}

fn with_steps(exit: &Exit, change: impl Fn(&mut Vec<Step>)) -> Option<Edit> {
    let mut steps = exit.steps.clone();
    change(&mut steps);
    (steps != exit.steps).then(|| Edit::SetStepsOfEnd {
        exit: exit.id.clone(),
        steps,
    })
}

fn without_post_processing(exit: &Exit) -> Option<Edit> {
    with_steps(exit, |steps| steps.retain(|step| !is_post_processing(step)))
}

/// The context stays behind at every exit of the end `exit` belongs to.
fn without_context(exit: &Exit) -> Edit {
    Edit::SetPiecesOfEnd {
        exit: exit.id.clone(),
        pieces: Some(PiecesOverride {
            context: Some(RuleOverride {
                along: Some(false),
                ..RuleOverride::default()
            }),
            ..PiecesOverride::default()
        }),
    }
}

/// Whether an exit that stands for `end` is a box of an end shortcut.
fn is_end_box(exit: &Exit, end: Option<&EndChoice>) -> bool {
    exit.on != On::Command && matches!(end, Some(EndChoice::Key(_)))
}

/// `settings` with every end shortcut's box gone, and `change` at the boxes
/// of the hold shortcuts.
fn without_end_boxes(settings: &AppSettings, hold: impl Fn(&Exit) -> Option<Edit>) -> AppSettings {
    let changed = edited(settings, |exit, end| match end {
        _ if is_end_box(exit, end) => remove(exit),
        Some(EndChoice::Held(_)) if exit.on != On::Command => hold(exit),
        _ => None,
    });
    let (made, source) = what_runs(&changed);
    assert_eq!(source, Source::Stored);
    assert!(!made
        .origins
        .values()
        .any(|origin| matches!(origin, Origin::Ends(EndChoice::Key(_)))));
    changed
}

fn what_runs(settings: &AppSettings) -> (crate::workflow::Made, Source) {
    runs(
        &ProfileValues::from_settings(settings),
        settings.hold_threshold_ms,
        KeyPlatform::current(),
        settings.keyboard_implementation,
    )
}

/// An end that isn't a key's, by the way it is called by.
fn ends_without_a_key(settings: &AppSettings) -> Vec<(&'static str, EndChoice)> {
    let values = ProfileValues::from_settings(settings);
    let service = crate::start_keys::service_end(&values, false).expect("a start shortcut");
    vec![
        ("the button", EndChoice::InsertOnly),
        ("a copy, tapped", service.by_no_key()),
        (
            "a copy, held",
            EndChoice::Held(settings.hold_keys[0].id.clone()).by_no_key(),
        ),
        ("the command", command(settings, false)),
    ]
}

fn command(settings: &AppSettings, with: bool) -> EndChoice {
    crate::start_keys::remote_toggle(&ProfileValues::from_settings(settings), with)
        .expect("a command ends a recording")
        .1
}

struct OnePiece;

impl CollectedPieces for OnePiece {
    fn context_pieces(&self) -> Result<Vec<ContextPiece>, String> {
        Ok(vec![ContextPiece {
            text: "Kranichzug".to_string(),
            app: None,
        }])
    }
    fn tally(&self) -> Result<Tally, String> {
        Ok(Tally::default())
    }
}

fn ended(settings: &AppSettings, end: &EndChoice, spoken: bool) -> DictationSnapshot {
    let snapshot = build_followed_spoken(
        SnapshotInputs {
            stored: settings,
            own_profile: None,
            end,
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &OnePiece,
            recording_began_ms: 0,
        },
        None,
        spoken,
    );
    if spoken {
        snapshot.with_spoken_instruction(false)
    } else {
        snapshot
    }
}

fn delivered(snapshot: &DictationSnapshot) -> Vec<Action> {
    snapshot
        .carried
        .iter()
        .flatten()
        .map(|step| step.action.clone())
        .filter(|action| {
            matches!(
                action,
                Action::Insert | Action::Clipboard | Action::TypeText | Action::SendKey
            )
        })
        .collect()
}

// ---- The page takes such a workflow ----------------------------------------

/// On every system, with both keyboard libraries, in every mode: every box of
/// an end shortcut goes, together and one by one, and the workflow runs.
#[test]
fn the_page_takes_every_end_shortcut_s_box_away() {
    let libraries = [
        KeyboardImplementation::HandyKeys,
        KeyboardImplementation::Tauri,
    ];
    let mut tried = 0;
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        for library in libraries {
            for mode in MODES {
                for builtin in [false, true] {
                    let mut settings = get_default_settings_for(&SystemFacts {
                        platform: Some(platform),
                        ..SystemFacts::default()
                    });
                    if builtin {
                        settings = crate::end_keys::with_builtin_ends(settings);
                    }
                    settings.keyboard_implementation = library;
                    settings.post_process_mode = mode;
                    settings.default_values = Some(ProfileValues::from_settings(&settings));
                    ensure_profiles(&mut settings);
                    crate::workflow::stored::settle(&mut settings, platform, None);
                    for together in [true, false] {
                        removes_every_end_box(settings.clone(), platform, together);
                        tried += 1;
                    }
                }
            }
        }
    }
    assert_eq!(tried, 72);
}

fn removes_every_end_box(mut settings: AppSettings, platform: KeyPlatform, together: bool) {
    let hold_ms = settings.hold_threshold_ms;
    let library = settings.keyboard_implementation;
    let values = ProfileValues::from_settings(&settings);
    let made = from_lists(&values, hold_ms, platform, library);
    let mut boxes: Vec<Edit> = made
        .workflow
        .exits
        .iter()
        .filter(|exit| {
            matches!(
                made.origins.get(&exit.id),
                Some(Origin::Ends(EndChoice::Key(_)))
            )
        })
        .filter_map(remove)
        .collect();
    assert!(!boxes.is_empty(), "{platform:?} {library:?}: no box");
    if together {
        boxes = vec![Edit::Several { edits: boxes }];
    }
    for edit in &boxes {
        let taken =
            crate::workflow::stored::edit_layer(&mut settings, DEFAULT_PROFILE_ID, edit, platform);
        assert!(taken.is_ok(), "{platform:?} {library:?}: {taken:?}");
        crate::workflow::stored::settle(&mut settings, platform, None);
    }
    let (runs, source) = runs(
        &ProfileValues::from_settings(&settings),
        hold_ms,
        platform,
        library,
    );
    assert_eq!(source, Source::Stored, "{platform:?} {library:?}");
    assert!(!runs
        .origins
        .values()
        .any(|origin| matches!(origin, Origin::Ends(EndChoice::Key(_)))));
    // The lists keep their last end shortcut, so the workflow says it alone.
    assert!(!settings.end_keys.is_empty());
}

// ---- Nothing goes to a model that no key's box sends ------------------------

#[test]
fn no_text_goes_to_a_model_where_no_key_s_box_is_left_that_sends_it() {
    let always = PostProcessMode::Always;
    for stored in [factory(always), with_own_hold(always, true)] {
        for (how, hold) in [
            ("gone", remove as fn(&Exit) -> Option<Edit>),
            ("without it", without_post_processing),
        ] {
            let changed = without_end_boxes(&stored, hold);
            for (who, end) in ends_without_a_key(&changed) {
                for spoken in [false, true] {
                    let before = ended(&stored, &end, spoken);
                    assert!(before.post_process, "{who}: before the change");
                    let snapshot = ended(&changed, &end, spoken);
                    assert!(
                        !snapshot.post_process,
                        "{who}, the hold's box {how}, spoken {spoken}: the text goes to a model"
                    );
                    assert!(!snapshot.pieces_go(), "{who} {how} {spoken}");
                    // Where it goes stays the end's own.
                    assert_eq!(snapshot.end, before.end, "{who} {how} {spoken}");
                    assert_eq!(delivered(&snapshot)[0], Action::Insert, "{who} {how}");
                }
            }
        }
    }
}

/// In a held recording after a spoken instruction the command has an exit
/// that stands for the hold shortcut, and no key has: the copy follows the
/// end shortcut's box there all the same.
#[test]
fn a_copy_of_a_held_recording_after_an_instruction_follows_the_keys() {
    // The factory's command ends as letting go of its hold shortcut.
    let stored = factory(PostProcessMode::Always);
    let copy = EndChoice::Held(stored.hold_keys[0].id.clone()).by_no_key();
    let spoken_ends = |steps: &[Step]| {
        steps
            .iter()
            .any(|step| step.action == Action::PostProcessWithInstruction)
    };
    let changed = edited(&stored, |exit, end| match end {
        Some(EndChoice::Held(_)) if exit.on != On::Command && spoken_ends(&exit.steps) => {
            remove(exit)
        }
        Some(EndChoice::Key(_)) if spoken_ends(&exit.steps) => without_post_processing(exit),
        _ => None,
    });
    assert!(ended(&stored, &copy, true).post_process);
    assert!(!ended(&changed, &copy, true).post_process);
    // The recording without an instruction still follows its own box.
    assert!(ended(&changed, &copy, false).post_process);
}

/// What a hold shortcut's box gave the command goes with that box.
#[test]
fn a_prompt_left_at_the_command_s_exit_sends_nothing_once_its_box_is_gone() {
    let stored = factory(PostProcessMode::Always);
    let named = edited(&stored, |exit, end| {
        (exit.on != On::Command && matches!(end, Some(EndChoice::Held(_))))
            .then(|| {
                with_steps(exit, |steps| {
                    for step in steps.iter_mut().filter(|step| is_post_processing(step)) {
                        step.prompt_id = Some("prompt_1797000000001".to_string());
                    }
                })
            })
            .flatten()
    });
    let end = command(&named, false);
    let with_box = ended(&named, &end, false);
    assert_eq!(
        with_box.taken.prompt_id.as_deref(),
        Some("prompt_1797000000001")
    );
    let changed = without_end_boxes(&named, remove);
    for (who, end) in ends_without_a_key(&changed) {
        assert!(!ended(&changed, &end, false).post_process, "{who}");
    }
}

#[test]
fn no_names_go_to_a_model_where_no_key_s_box_is_left_that_checks_them() {
    let mut stored = with_own_hold(PostProcessMode::WithInstructionKey, false);
    stored.word_list_llm_check = true;
    let stored = as_held(stored);
    let by = MadeBy::of(&stored);
    for hold in [
        remove as fn(&Exit) -> Option<Edit>,
        (|exit| {
            with_steps(exit, |steps| {
                steps.retain(|step| step.action != Action::CheckNames)
            })
        }) as fn(&Exit) -> Option<Edit>,
    ] {
        let changed = without_end_boxes(&stored, hold);
        let values = ProfileValues::from_settings(&changed);
        for (who, end) in ends_without_a_key(&changed) {
            assert_eq!(
                at_end(&values, End::Choice(&end), false, &by),
                Some(false),
                "{who}"
            );
            let snapshot = ended(&changed, &end, false);
            assert!(!snapshot.values.word_list_llm_check, "{who}");
            // "Transcribe Again" asks by the id its entry keeps.
            assert_eq!(
                at_end(&values, End::Id(&snapshot.end.id), false, &by),
                Some(false),
                "{who}: {}",
                snapshot.end.id
            );
        }
        // Nor does the tray's line say that any end checks them, once the
        // command that names post-processing is the only other end.
        assert_eq!(at_any_end(&values, &by), Some(false));
    }
}

/// With the hold shortcut's box gone too, no exit stands for the end the
/// entry of a held recording's copy keeps, and every end left, a command's
/// or an instruction's, post-processes: nobody was asked for its text, and
/// "Transcribe Again" asks nobody for its names, whatever the switch says.
#[test]
fn transcribed_again_no_names_go_out_of_an_entry_whose_text_went_to_nobody() {
    for mut stored in [
        factory(PostProcessMode::Always),
        with_own_hold(PostProcessMode::Always, false),
        with_own_hold(PostProcessMode::Always, true),
    ] {
        stored.word_list_llm_check = true;
        let changed = without_end_boxes(&as_held(stored), remove);
        let values = ProfileValues::from_settings(&changed);
        let by = MadeBy::of(&changed);
        for (who, end) in ends_without_a_key(&changed) {
            for spoken in [false, true] {
                let snapshot = ended(&changed, &end, spoken);
                assert!(!snapshot.post_process, "{who} {spoken}");
                assert!(!snapshot.values.word_list_llm_check, "{who} {spoken}");
                assert_eq!(
                    at_end(&values, End::Id(&snapshot.end.id), spoken, &by),
                    Some(false),
                    "{who} {spoken}: {}",
                    snapshot.end.id
                );
            }
        }
    }
}

// ---- The hold shortcuts' boxes come after the end shortcuts' ----------------

#[test]
fn without_an_end_shortcut_s_box_the_hold_shortcut_s_counts() {
    let secs = crate::settings::get_default_settings().post_process_timeout_secs + 7;
    for stored in [
        factory(PostProcessMode::Always),
        with_own_hold(PostProcessMode::Always, true),
    ] {
        let changed = without_end_boxes(&stored, |exit| {
            let steps = with_steps(exit, |steps| {
                for step in steps.iter_mut().filter(|step| is_post_processing(step)) {
                    step.prompt_id = Some("prompt_1797000000001".to_string());
                    step.values.insert(
                        "post_process_timeout_secs".to_string(),
                        serde_json::json!(secs),
                    );
                }
            });
            Some(Edit::Several {
                edits: steps.into_iter().chain([without_context(exit)]).collect(),
            })
        });
        for (who, end) in ends_without_a_key(&changed) {
            for spoken in [false, true] {
                let snapshot = ended(&changed, &end, spoken);
                assert!(snapshot.post_process, "{who} {spoken}");
                assert_eq!(
                    snapshot.taken.prompt_id.as_deref(),
                    Some("prompt_1797000000001"),
                    "{who} {spoken}"
                );
                assert_eq!(snapshot.settings.post_process_timeout_secs, secs, "{who}");
                assert!(!snapshot.pieces_go(), "{who} {spoken}");
            }
        }
    }
}

// ---- Never more than before -------------------------------------------------

/// The command's exit, which the page can't change, stays the ceiling: a hold
/// shortcut's box that post-processes makes no end do so that didn't.
#[test]
fn a_hold_shortcut_s_box_makes_no_end_post_process_that_did_not() {
    let stored = with_own_hold(PostProcessMode::WithInstructionKey, true);
    let changed = without_end_boxes(&stored, |_| None);
    for (who, end) in ends_without_a_key(&changed) {
        let own_box =
            matches!(&end, EndChoice::ByNoKey(inner) if matches!(**inner, EndChoice::Held(_)));
        assert_eq!(
            ended(&changed, &end, false).post_process,
            own_box,
            "{who}: its own box alone counts"
        );
    }
}

#[test]
fn nothing_goes_along_from_a_hold_shortcut_s_box_that_did_not_before() {
    let mut stored = with_own_hold(PostProcessMode::Always, true);
    for end in &mut stored.end_keys {
        end.send_collected_context = false;
    }
    let stored = as_held(stored);
    // The hold shortcut sends both along, the first end shortcut, as which
    // the command ends, neither.
    let changed = without_end_boxes(&stored, |_| None);
    for (who, end) in ends_without_a_key(&changed) {
        let snapshot = ended(&changed, &end, false);
        assert!(snapshot.post_process, "{who}");
        let own_box = who == "a copy, held";
        assert_eq!(snapshot.with_context, own_box, "{who}: earlier dictations");
        assert_eq!(snapshot.pieces_go(), own_box, "{who}: the context");
    }
}

/// Only a hold shortcut is left in the diagram, no start or instruction
/// shortcut and no command: the button's text went to no model there, and still doesn't,
/// though the hold's box sends its own. With a start shortcut the page keeps
/// the commands or an end shortcut, since nothing else leads to rest.
#[test]
fn with_a_hold_shortcut_alone_the_button_still_inserts_as_spoken() {
    let stored = with_own_hold(PostProcessMode::Always, true);
    let start = stored.start_keys[0].shortcut.clone();
    let changed = edited(&stored, |exit, end| {
        // At rest, and where macOS records in secret while the hold
        // shortcut's key may still be typed.
        let starts = exit.keys.as_deref() == Some(start.as_str())
            && exit
                .steps
                .iter()
                .any(|step| step.action == Action::StartRecording);
        let instructs = exit
            .steps
            .iter()
            .any(|step| step.action == Action::StartInstruction);
        (exit.on == On::Command || is_end_box(exit, end) || starts || instructs)
            .then(|| remove(exit))
            .flatten()
    });
    assert_eq!(what_runs(&changed).1, Source::Stored);
    let snapshot = ended(&changed, &EndChoice::InsertOnly, false);
    assert!(!snapshot.post_process);
    assert_eq!(delivered(&snapshot), [Action::Insert]);
    let released = EndChoice::Held(HOLD.to_string());
    assert!(ended(&changed, &released, false).post_process);
}

#[test]
fn the_command_that_names_post_processing_keeps_its_meaning() {
    let changed = without_end_boxes(&factory(PostProcessMode::Always), remove);
    let named = command(&changed, true);
    assert!(ended(&changed, &named, false).post_process);
}

/// With the keyboard switched off no key ends a recording, the commands do,
/// and what they do is theirs to say, whatever keys the changed workflow keeps
/// for the day a library is chosen again.
#[test]
fn with_no_keys_at_all_the_command_does_as_before() {
    let stored = as_held(AppSettings {
        keyboard_implementation: KeyboardImplementation::None,
        ..factory(PostProcessMode::Always)
    });
    let changed = edited(&stored, |exit, _| {
        (exit.from == REST && exit.keys.as_deref() == Some(TOGGLE))
            .then_some(Edit::SetHoldMs { ms: 730 })
    });
    let held = changed.default_values.as_ref().unwrap();
    let workflow = Workflow::from_json(held.workflow.as_ref().unwrap()).unwrap();
    assert!(workflow.exits.iter().any(|exit| exit.on == On::Command));
    assert!(workflow.exits.iter().any(|exit| exit.on != On::Command));
    for (who, end) in ends_without_a_key(&changed) {
        let snapshot = ended(&changed, &end, false);
        assert!(snapshot.post_process, "{who}");
        assert!(snapshot.pieces_go(), "{who}");
    }
}
