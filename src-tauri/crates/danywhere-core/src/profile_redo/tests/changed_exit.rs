//! A redo for another profile reads the exit that stands for the
//! dictation's end in that profile's workflow, where a person changed it:
//! whether the text is post-processed there and how it goes in follow that
//! exit's steps, not the profile's entry of the lists. And the redo starts
//! from what the dictation's own exit decided, not from what its entry
//! would have.

use super::*;
use crate::append_text::KeyPlatform;
use crate::end_keys::{EndChoice, PLAIN_ID};
use crate::workflow::{Action, Origin, Step};
use testing::{FakeRedo, RedoCall};

fn plain() -> EndChoice {
    EndChoice::Key(PLAIN_ID.to_string())
}

/// `settings` with the workflow of profile `id` changed by `change` at
/// every exit of a text recording that stands for [`plain`], stored as the
/// profile's own: a changed workflow that runs.
fn with_changed_exit(
    mut settings: AppSettings,
    id: &str,
    change: impl Fn(&mut Vec<Step>),
) -> AppSettings {
    let values = values_of(&settings, id).expect("the profile");
    let hold_ms = settings.hold_threshold_ms;
    let platform = KeyPlatform::current();
    let library = settings.keyboard_implementation;
    let kept = crate::workflow::make(&values, hold_ms, platform, library);
    let mut workflow = crate::workflow::edit::with_origins(&kept.made.workflow, &kept.made);
    let mut changed = 0;
    for exit in &mut workflow.exits {
        let stands_for = kept.made.origins.get(&exit.id) == Some(&Origin::Ends(plain()));
        let in_instruction = exit
            .steps
            .iter()
            .any(|step| step.action == Action::PostProcessWithInstruction);
        if stands_for && !in_instruction {
            change(&mut exit.steps);
            changed += 1;
        }
    }
    assert!(changed > 0, "no exit stands for the end");
    let sha = crate::workflow::stored::checksum(&values, hold_ms, platform, library);
    let stored = crate::workflow::stored::stored_form(&workflow, &sha, false);
    let profile = settings
        .profiles
        .iter_mut()
        .find(|profile| profile.id == id)
        .expect("the profile");
    profile.values.workflow = Some(stored);
    profile.own.insert("workflow".to_string());
    // The workflow runs: its end reads the changed exit.
    assert!(
        exit_of(&settings, id).is_some(),
        "the changed workflow doesn't run"
    );
    settings
}

/// The steps of the changed exit that stands for [`plain`] in profile
/// `id`'s workflow, as a dictation's end there reads them.
fn exit_of(settings: &AppSettings, id: &str) -> Option<Vec<Step>> {
    let values = values_of(settings, id).expect("the profile");
    crate::workflow::stored::end_steps(
        &values,
        &plain(),
        false,
        settings.hold_threshold_ms,
        KeyPlatform::current(),
        settings.keyboard_implementation,
    )
    .map(|exit| exit.steps)
}

/// The dictation, made in the defaults, ended with [`plain`].
fn made_through_plain(settings: &AppSettings, entry_id: i64) -> MadeWith {
    MadeWith {
        choice: Some(plain()),
        ..made_in_defaults(settings, entry_id, end_with(false), false)
    }
}

#[test]
fn a_redo_for_another_profile_post_processes_as_its_changed_exit_says() {
    // Mail's entry doesn't post-process (on request, no box); its exit
    // does.
    let settings = with_changed_exit(choosing_mail(|_| {}), "mail", |steps| {
        let at = steps
            .iter()
            .position(|step| step.action == Action::Recognize)
            .expect("an end recognizes");
        steps.insert(at + 1, Step::of(Action::PostProcess));
    });
    let e = entry(vec![transcription("hallo")]);
    let made = made_through_plain(&settings, e.id);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert_eq!(insert.text.as_deref(), Some("POLISHED"));
    assert!(insert.other_profile);
    assert!(
        ports.take().iter().any(|call| matches!(
            call,
            RedoCall::PostProcess {
                post_process: true,
                ..
            }
        )),
        "nothing was post-processed"
    );
    assert_eq!(insert.carried, exit_of(&settings, "mail"));
}

#[test]
fn a_redo_for_another_profile_goes_in_as_its_changed_exit_says() {
    // Mail's exit presses Enter after the text, which its entry doesn't
    // append.
    let settings = with_changed_exit(choosing_mail(|_| {}), "mail", |steps| {
        let at = steps
            .iter()
            .position(|step| step.action == Action::Insert)
            .expect("an end inserts");
        steps.insert(at + 1, Step::with_key(Action::SendKey, "Enter"));
    });
    let e = entry(vec![transcription("hallo")]);
    let made = made_through_plain(&settings, e.id);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert!(insert.other_profile);
    let carried = insert.carried.expect("the text goes by mail's exit");
    assert!(carried
        .iter()
        .any(|step| step.action == Action::SendKey && step.key.as_deref() == Some("Enter")));
}

#[test]
fn a_redo_starts_from_what_the_dictation_s_own_exit_decided() {
    // Every dictation post-processes in both profiles by their entries;
    // the dictation's own exit, one a person changed, didn't, so mail
    // post-processes its text.
    let mut settings = choosing_mail(|values| {
        values.post_process_mode = crate::settings::PostProcessMode::Always;
    });
    settings.post_process_mode = crate::settings::PostProcessMode::Always;
    let e = entry(vec![transcription("hallo")]);
    let made = MadeWith {
        post_processed: Some(false),
        ..made_through_plain(&settings, e.id)
    };
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert_eq!(insert.text.as_deref(), Some("POLISHED"));
    // Mail's exits are the lists': its text goes by its entry.
    assert_eq!(insert.carried, None);
}

#[test]
fn a_redo_for_a_profile_whose_workflow_the_lists_make_is_as_before() {
    let settings = choosing_mail(formal);
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let made = MadeWith {
        choice: Some(plain()),
        ..made_in_defaults(&settings, e.id, end_with(false), true)
    };
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert_eq!(insert.text.as_deref(), Some("POLISHED"));
    assert_eq!(insert.carried, None);
}

/// `steps` with a post-processing step after the recognition, naming
/// `prompt` where given.
fn post_process_after_recognizing(steps: &mut Vec<Step>, prompt: Option<&str>) {
    let at = steps
        .iter()
        .position(|step| step.action == Action::Recognize)
        .expect("an end recognizes");
    let mut step = Step::of(Action::PostProcess);
    step.prompt_id = prompt.map(str::to_string);
    steps.insert(at + 1, step);
}

/// What a dictation in profile `id` that ended with [`plain`] remembers
/// as entry `entry_id`, as its snapshot says (`DictationSnapshot::made_with`).
fn made_by_snapshot_in(settings: &AppSettings, id: &str, entry_id: i64) -> MadeWith {
    let end = plain();
    let snapshot = crate::dictation_snapshot::build(crate::dictation_snapshot::SnapshotInputs {
        stored: settings,
        own_profile: Some(crate::app_profiles::DictationProfile {
            id: id.to_string(),
            values: values_of(settings, id).expect("the profile"),
        }),
        end: &end,
        binding_id: "transcribe",
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &crate::context_collection::NoCollection,
        recording_began_ms: 0,
    });
    assert!(snapshot.post_process, "the changed exit post-processes");
    snapshot.made_with(entry_id)
}

#[test]
fn a_dictation_post_processed_by_its_changed_exit_is_not_post_processed_again_in_its_own_profile() {
    // Mail's entry post-processes with "clean"; its exit, which a person
    // changed, with "formal". The dictation in mail went to the provider
    // with "formal" once; inserted into mail it is what mail makes.
    let settings = with_changed_exit(
        choosing_mail(|values| {
            let plain = values
                .end_keys
                .iter_mut()
                .find(|end| end.id == PLAIN_ID)
                .expect("the plain end");
            plain.post_processes = true;
            plain.prompt_id = "clean".to_string();
        }),
        "mail",
        |steps| {
            steps.retain(|step| step.action != Action::PostProcess);
            post_process_after_recognizing(steps, Some("formal"));
        },
    );
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo, formal.", VersionAuthor::Ai),
    ]);
    let made = made_by_snapshot_in(&settings, "mail", e.id);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    let calls = ports.take();
    assert!(
        !calls
            .iter()
            .any(|call| matches!(call, RedoCall::PostProcess { .. })),
        "post-processed a second time: {calls:?}"
    );
    assert_eq!(insert.text, None);
}

#[test]
fn a_dictation_whose_changed_exit_sends_earlier_dictations_is_not_post_processed_again() {
    // Mail's entry has no box but sends earlier dictations; its exit
    // post-processes without a prompt of its own.
    let settings = with_changed_exit(
        choosing_mail(|values| {
            let plain = values
                .end_keys
                .iter_mut()
                .find(|end| end.id == PLAIN_ID)
                .expect("the plain end");
            plain.post_processes = false;
            plain.send_context = true;
        }),
        "mail",
        |steps| post_process_after_recognizing(steps, None),
    );
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let made = made_by_snapshot_in(&settings, "mail", e.id);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    let calls = ports.take();
    assert!(
        !calls
            .iter()
            .any(|call| matches!(call, RedoCall::PostProcess { .. })),
        "post-processed a second time: {calls:?}"
    );
    assert_eq!(insert.text, None);
}

#[test]
fn a_redo_for_another_profile_sends_the_prompt_of_its_changed_exit() {
    // Mail's entry has no box; its exit post-processes with "formal", as
    // a dictation in mail would.
    let settings = with_changed_exit(choosing_mail(|_| {}), "mail", |steps| {
        post_process_after_recognizing(steps, Some("formal"));
    });
    let e = entry(vec![transcription("hallo")]);
    let made = made_through_plain(&settings, e.id);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert_eq!(insert.text.as_deref(), Some("POLISHED"));
    let instructions: Vec<Option<String>> = ports
        .take()
        .into_iter()
        .filter_map(|call| match call {
            RedoCall::PostProcess { instruction, .. } => Some(instruction),
            _ => None,
        })
        .collect();
    assert_eq!(instructions, vec![Some("Make it formal.".to_string())]);
}

/// `settings` with profile `id`'s workflow changed at its own defaults only
/// (the page "Workflow", "Defaults"), as the profile's own.
fn with_changed_defaults(
    settings: AppSettings,
    id: &str,
    change: impl Fn(&mut crate::workflow::Defaults),
) -> AppSettings {
    let mut settings = with_changed_exit(settings, id, |steps| {
        // A change beside the end, so that it runs as a changed one.
        steps.push(Step::type_text("."));
    });
    let profile = settings
        .profiles
        .iter_mut()
        .find(|profile| profile.id == id)
        .expect("the profile");
    let stored = profile.values.workflow.take().expect("a workflow");
    let mut workflow = crate::workflow::Workflow::from_json(&stored).expect("readable");
    for exit in &mut workflow.exits {
        exit.steps.retain(|step| *step != Step::type_text("."));
    }
    change(&mut workflow.defaults);
    profile.values.workflow = Some(workflow.to_json());
    settings
}

/// What goes along where the exit says nothing is the target's workflow's
/// default, as a dictation there takes it.
#[test]
fn a_redo_for_another_profile_takes_along_what_its_workflow_s_defaults_say() {
    for goes in [false, true] {
        let settings = with_changed_defaults(
            choosing_mail(|values| {
                values.post_process_mode = crate::settings::PostProcessMode::Always;
            }),
            "mail",
            |defaults| {
                defaults.earlier_dictations = goes;
                defaults.pieces.context = Some(crate::workflow::RuleOverride {
                    along: Some(goes),
                    ..Default::default()
                });
            },
        );
        let mut e = entry(vec![transcription("hallo")]);
        e.window_context.window_app_id = Some("com.apple.mail".to_string());
        e.window_context.window_title = Some("Kaffee".to_string());
        let made = made_through_plain(&settings, e.id);
        let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        ports.entry_pieces = kept_pieces();
        for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
        let asked: Vec<bool> = ports
            .take()
            .into_iter()
            .filter_map(|call| match call {
                RedoCall::PostProcess { with_context, .. } => Some(with_context),
                _ => None,
            })
            .collect();
        assert_eq!(asked, [goes]);
        let pieces = if goes { kept_pieces() } else { Vec::new() };
        assert_eq!(ports.pieces_sent(), [pieces]);
    }
}

/// A dictation in mail took along what mail's defaults say: inserted into
/// mail it is what mail makes, so nothing is asked again.
#[test]
fn a_dictation_by_its_workflow_s_defaults_is_not_post_processed_again_in_its_own_profile() {
    let settings = with_changed_defaults(
        choosing_mail(|values| {
            values.post_process_mode = crate::settings::PostProcessMode::Always;
        }),
        "mail",
        |defaults| defaults.earlier_dictations = true,
    );
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let made = made_by_snapshot_in(&settings, "mail", e.id);
    assert!(made.end.send_context, "the default counts for its end");
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    let calls = ports.take();
    assert!(
        !calls
            .iter()
            .any(|call| matches!(call, RedoCall::PostProcess { .. })),
        "post-processed a second time: {calls:?}"
    );
    assert_eq!(insert.text, None);
}
