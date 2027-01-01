use super::*;
use crate::history_versions::{test_entry, test_version};
use crate::profiles::{ensure_profiles, DEFAULT_PROFILE_ID};
use crate::settings::LLMPrompt;
use crate::word_lists::WordList;

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

fn order_entry(id: &str, active: bool) -> crate::prompt_library::PromptOrderEntry {
    crate::prompt_library::PromptOrderEntry::new(id, active)
}

/// "formal" instead of "clean".
fn formal(t: &mut ProfileValues) {
    t.post_process_prompt_order = vec![order_entry("formal", true), order_entry("clean", false)];
}

/// The default profile (active) and "mail", a copy of it assigned to
/// Mail; tests change mail's values.
fn settings_with_mail() -> AppSettings {
    let mut settings = AppSettings {
        selected_model: "parakeet".to_string(),
        post_process_mode: crate::settings::PostProcessMode::WithInstructionKey,
        post_process_provider_id: "anthropic".to_string(),
        post_process_prompts: vec![
            LLMPrompt {
                id: "clean".to_string(),
                name: "Clean".to_string(),
                prompt: "Clean it up.".to_string(),
            },
            LLMPrompt {
                id: "formal".to_string(),
                name: "Formal".to_string(),
                prompt: "Make it formal.".to_string(),
            },
        ],
        post_process_prompt_order: vec![order_entry("clean", true), order_entry("formal", false)],
        word_lists: vec![
            WordList {
                id: "names".to_string(),
                name: "Names".to_string(),
                words: strings(&["Sayuri"]),
            },
            WordList {
                id: "places".to_string(),
                name: "Places".to_string(),
                words: strings(&["Grüningen"]),
            },
        ],
        active_word_list_id: Some("names".to_string()),
        end_keys: crate::end_keys::builtin(" ", false),
        ..Default::default()
    };
    settings
        .post_process_models
        .insert("anthropic".to_string(), "claude-haiku".to_string());
    ensure_profiles(&mut settings);
    let mut mail = crate::profiles::profile_for_test(&settings, "mail", "Mail", |_| {});
    mail.apps = strings(&["com.apple.mail"]);
    settings.profiles.push(mail);
    settings
}

fn default_values(settings: &AppSettings) -> ProfileValues {
    ProfileValues::from_settings(settings)
}

/// The end a dictation ended with, appending a space: the second
/// built-in one (`second`) or the first.
fn end_with(second: bool) -> EndKey {
    crate::end_keys::builtin(" ", false)[usize::from(second)].clone()
}

fn redo(change: impl FnOnce(&mut ProfileValues), requested: bool) -> RedoFrom {
    redo_all(|_| {}, change, |_| {}, requested)
}

/// [`redo`] where the end shortcut of the same id differs in the target
/// as `change_end` says.
fn redo_ending(
    change: impl FnOnce(&mut ProfileValues),
    change_end: impl FnOnce(&mut EndKey),
    requested: bool,
) -> RedoFrom {
    redo_all(|_| {}, change, change_end, requested)
}

/// [`redo`] on settings changed by `library` first, e.g. their prompts.
fn redo_on(
    library: impl FnOnce(&mut AppSettings),
    change: impl FnOnce(&mut ProfileValues),
    requested: bool,
) -> RedoFrom {
    redo_all(library, change, |_| {}, requested)
}

/// [`redo`] with all three changes; `requested`: an instruction key was
/// pressed during the dictation, which then post-processed.
fn redo_all(
    library: impl FnOnce(&mut AppSettings),
    change: impl FnOnce(&mut ProfileValues),
    change_end: impl FnOnce(&mut EndKey),
    requested: bool,
) -> RedoFrom {
    let mut settings = settings_with_mail();
    library(&mut settings);
    let made = default_values(&settings);
    let mut target = made.clone();
    change(&mut target);
    let made_end = end_with(requested);
    let mut target_end = made_end.clone();
    change_end(&mut target_end);
    redo_from_with_instruction(&settings, &made, &target, &made_end, &target_end, requested)
}

// DanyWhere (strand Z1): a dictation with a spoken instruction.

/// Variant b (user, 2026-11-26): the profile's mode decides, with the
/// instruction key of the dictation; the end and the old switch don't.
#[test]
fn whether_a_redo_post_processes_follows_the_profiles_mode() {
    use crate::settings::PostProcessMode::*;
    let settings = settings_with_mail();
    let mut values = default_values(&settings);
    for (mode, without, with) in [
        (Never, false, false),
        (WithInstructionKey, false, true),
        (Always, true, true),
    ] {
        values.post_process_mode = mode;
        assert_eq!(
            post_processes_in(&settings, &values, false, &EndKey::default()),
            without,
            "{mode:?}"
        );
        assert_eq!(
            post_processes_in(&settings, &values, true, &EndKey::default()),
            with,
            "{mode:?}"
        );
    }
}

/// The box "Post-process" (user, 2026-12-06, question 1 (a) of sidecar
/// qa 2026-12-06_0545): a redo takes the box of the end the dictation
/// ended with, as that end is in the target profile.
#[test]
fn a_redo_takes_the_box_of_the_end_in_the_target() {
    let settings = settings_with_mail();
    let made = default_values(&settings);
    let target = made.clone();
    let made_end = end_with(false);
    let boxed = EndKey {
        post_processes: true,
        ..made_end.clone()
    };
    assert!(post_processes_in(&settings, &made, false, &boxed));
    assert!(!post_processes_in(&settings, &made, false, &made_end));
    assert_eq!(
        redo_from_with_instruction(&settings, &made, &target, &made_end, &boxed, false),
        RedoFrom::PostProcessing,
        "the end has the box in the target only"
    );
    assert_eq!(
        redo_from_with_instruction(&settings, &made, &target, &boxed, &made_end, false),
        RedoFrom::PostProcessing,
        "the end had the box where it was dictated only"
    );
    assert_eq!(
        redo_from_with_instruction(&settings, &made, &target, &boxed, &boxed, false),
        RedoFrom::Nothing
    );
}

#[test]
fn a_redo_into_a_profile_that_never_post_processes_undoes_it() {
    use crate::settings::PostProcessMode::*;
    let settings = settings_with_mail();
    let mut made = default_values(&settings);
    made.post_process_mode = WithInstructionKey;
    let mut target = made.clone();
    target.post_process_mode = Never;
    let end = end_with(false);
    assert_eq!(
        redo_from_with_instruction(&settings, &made, &target, &end, &end, true),
        RedoFrom::PostProcessing
    );
    assert_eq!(
        redo_from_with_instruction(&settings, &made, &target, &end, &end, false),
        RedoFrom::Nothing,
        "without the instruction key neither post-processes"
    );
}

#[test]
fn a_dictation_with_an_instruction_post_processes_again_whatever_its_end_says() {
    let settings = settings_with_mail();
    let made = default_values(&settings);
    let mut target = made.clone();
    formal(&mut target);
    let end = end_with(false);
    assert_eq!(
        redo_from(&settings, &made, &target, &end, &end),
        RedoFrom::Nothing
    );
    assert_eq!(
        redo_from_with_instruction(&settings, &made, &target, &end, &end, true),
        RedoFrom::PostProcessing
    );
    assert_eq!(
        redo_from_with_instruction(&settings, &made, &made.clone(), &end, &end, true),
        RedoFrom::Nothing,
        "the same profile redoes nothing"
    );
}

// DanyWhere (strand W6): a redo runs through its ports, without the app.

/// Settings with "mail" assigned to Mail and choosing by application on;
/// `change` changes mail's values.
fn choosing_mail(change: impl FnOnce(&mut ProfileValues)) -> AppSettings {
    let mut settings = settings_with_mail();
    settings.profile_auto_by_app = true;
    let mail = settings
        .profiles
        .iter_mut()
        .find(|profile| profile.id == "mail")
        .expect("mail");
    change(&mut mail.values);
    settings
}

/// The last dictation, `entry_id`, made in the defaults with `end`.
fn made_in_defaults(
    settings: &AppSettings,
    entry_id: i64,
    end: EndKey,
    instruction_key: bool,
) -> MadeWith {
    MadeWith {
        entry_id,
        profile_id: DEFAULT_PROFILE_ID.to_string(),
        values: default_values(settings),
        end,
        instruction_key,
        misheard: false,
        session: None,
        pause: false,
        choice: None,
        spoken: false,
        ended_through: None,
        post_processed: None,
    }
}

/// What `show` was told, in order.
fn shown_while(run: impl FnOnce(&dyn Fn(Working))) -> Vec<Working> {
    let shown = std::cell::RefCell::new(Vec::new());
    run(&|working| shown.borrow_mut().push(working));
    shown.into_inner()
}

#[test]
fn a_redo_post_processes_again_for_the_profile_of_the_application_in_front() {
    use testing::{FakeRedo, RedoCall};
    let settings = choosing_mail(formal);
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let mut insert = None;
    let shown = shown_while(|show| insert = for_insert(&ports, &e, &settings, show));
    let first = insert.take().expect("choosing by application");
    assert_eq!(first.text.as_deref(), Some("POLISHED"));
    assert_eq!(first.post_process_failure, None);
    // Its text goes by the end of the profile it goes to.
    assert!(first.other_profile);
    assert_eq!(shown, vec![Working::PostProcessing]);
    assert_eq!(ports.front.asked(), 1);
    let calls = ports.take();
    assert!(
        matches!(
            calls.as_slice(),
            [
                RedoCall::PostProcess { transcription, post_process: true, instruction: None, .. },
                RedoCall::Store { text, .. },
                RedoCall::Remember { profile_id, .. },
            ] if transcription == "hallo" && text == "POLISHED" && profile_id == "mail"
        ),
        "{calls:?}"
    );
    // The overlay's pills show the profile it goes to.
    assert!(ports.surface.take().iter().any(|call| matches!(
        call,
        crate::surface::testing::SurfaceCall::DictationProfile(Some(_))
    )));
    // What it made is remembered: inserting it there again redoes nothing.
    let shown = shown_while(|show| insert = for_insert(&ports, &e, &settings, show));
    assert_eq!(insert.expect("choosing").text, None);
    assert!(shown.is_empty());
    assert!(ports.take().is_empty());
}

/// DanyWhere: post-processed again, the dictation goes with the
/// language its entry was transcribed in; transcribed again, with the
/// language the new transcription names (`local_models::prompt_choice`).
#[test]
fn a_redo_goes_with_the_dictations_language() {
    use testing::FakeRedo;
    let settings = choosing_mail(formal);
    let mut e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    e.language = Some("de".to_string());
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {});
    assert!(insert.is_some());
    assert_eq!(ports.languages_sent(), [Some("de".to_string())]);

    let settings = choosing_mail(|mail| {
        mail.selected_model = "whisper".to_string();
    });
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    ports.heard_language = Some("es".to_string());
    let insert = for_insert(&ports, &e, &settings, &|_| {});
    assert!(insert.is_some());
    assert_eq!(ports.languages_sent(), [Some("es".to_string())]);
}

/// DanyWhere: a dictation transcribed again for the other profile keeps
/// what a DanyWhere server had to do with the new transcription
/// (`history_versions::VersionStep::server`).
#[test]
fn a_redo_that_transcribes_again_keeps_what_the_server_had_to_do_with_it() {
    use crate::history_versions::{ServerPart, StepServer};
    use testing::FakeRedo;
    let settings = choosing_mail(|mail| {
        mail.selected_model = "whisper".to_string();
    });
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let part = StepServer::here(
        Some("trooper-frankfurt".to_string()),
        ServerPart::NotOffered,
        false,
    );
    let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    ports.heard_by = Some(part.clone());
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    assert_eq!(ports.servers_kept(), [Some(part)]);
}

/// DanyWhere: a redo whose transcription gave no text, because it failed
/// or heard no speech, keeps that a server got the recording all the same
/// (`sent_recording`): History's line "Sent" names it.
#[test]
fn a_redo_whose_transcription_gave_no_text_keeps_where_the_recording_went() {
    use crate::failed_request::{Reached, RequestKind};
    use crate::history_versions::{ServerPart, StepServer};
    use testing::FakeRedo;
    for fails in [true, false] {
        let settings = choosing_mail(|mail| {
            mail.selected_model = "whisper".to_string();
        });
        let e = entry(vec![
            transcription("hallo"),
            test_version("Hallo.", VersionAuthor::Ai),
        ]);
        let made = made_in_defaults(&settings, e.id, end_with(false), true);
        let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        ports.heard_by = Some(StepServer::here(
            Some("trooper-frankfurt".to_string()),
            ServerPart::Failed,
            true,
        ));
        if fails {
            ports.transcription_fails = true;
        } else {
            ports.heard = String::new();
        }
        for_insert(&ports, &e, &settings, &|_| {});
        let kept = ports.failed_requests_kept();
        assert_eq!(kept.len(), 1, "fails: {fails}");
        let (id, request) = &kept[0];
        assert_eq!(*id, e.id);
        assert_eq!(request.kind, RequestKind::Recording);
        assert!(!request.from_history);
        let server = request.server.as_ref().expect("the server");
        assert_eq!(server.name.as_deref(), Some("trooper-frankfurt"));
        assert_eq!(server.reached, Reached::Yes);
    }
}

/// DanyWhere: what became of the context from earlier dictations goes
/// with the entry at every post-processing a redo runs, whether or not
/// the target's end sends context (History says why none went along).
#[test]
fn a_redo_stores_what_became_of_the_context() {
    use crate::dictation_context::ContextScope;
    use testing::{FakeRedo, RedoCall};
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    // Whether a post-processing ran among the requests since.
    let post_processed = |ports: &FakeRedo| {
        ports.take().iter().any(|call| match call {
            RedoCall::PostProcess { post_process, .. } => *post_process,
            _ => false,
        })
    };

    // Post-processed again for the other profile, whose end sends no
    // context.
    let settings = choosing_mail(formal);
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    assert!(!made.end.send_context);
    let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    ports.context_outcome = Some(EntryContextOutcome::NotAsked);
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    assert!(post_processed(&ports));
    assert_eq!(
        ports.outcomes_kept(),
        [(e.id, Some(EntryContextOutcome::NotAsked))]
    );

    // Transcribed again for it, and post-processed.
    let sent = EntryContextOutcome::Sent {
        scope: ContextScope::Window,
        count: 2,
        oldest_at: Some(100),
    };
    let settings = choosing_mail(|mail| {
        mail.selected_model = "whisper".to_string();
    });
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    ports.context_outcome = Some(sent.clone());
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    assert!(post_processed(&ports));
    assert_eq!(ports.outcomes_kept(), [(e.id, Some(sent))]);

    // Transcribed again without post-processing: no context was looked
    // for, and an outcome the entry had goes.
    let settings = choosing_mail(|mail| {
        mail.selected_model = "whisper".to_string();
        mail.post_process_mode = crate::settings::PostProcessMode::Never;
    });
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    ports.context_outcome = Some(EntryContextOutcome::NotAsked);
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    assert!(!post_processed(&ports));
    assert_eq!(ports.outcomes_kept(), [(e.id, None)]);
}

#[test]
fn the_profile_it_was_made_in_redoes_nothing() {
    use testing::FakeRedo;
    let settings = choosing_mail(formal);
    let e = entry(vec![transcription("hallo")]);
    let made = made_in_defaults(&settings, e.id, end_with(false), false);
    // An application without a profile of its own: the defaults.
    let ports = FakeRedo::new(settings.clone(), Some("com.example.notes"), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| panic!("nothing runs"))
        .expect("choosing by application");
    assert_eq!(insert.text, None);
    // Its own profile: the text goes by the exit the dictation ended
    // through, not by an end looked up again.
    assert!(!insert.other_profile);
    assert!(ports.take().is_empty());
    assert!(ports.surface.take().is_empty());
}

#[test]
fn without_choosing_by_application_the_application_in_front_is_not_asked() {
    use testing::FakeRedo;
    let mut settings = choosing_mail(formal);
    settings.profile_auto_by_app = false;
    let e = entry(vec![transcription("hallo")]);
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    assert_eq!(for_insert(&ports, &e, &settings, &|_| {}), None);
    assert_eq!(ports.front.asked(), 0);
    assert!(ports.take().is_empty());
}

#[test]
fn an_unknown_dictation_takes_the_targets_end_and_redoes_nothing() {
    use testing::FakeRedo;
    let settings = choosing_mail(formal);
    let e = entry(vec![transcription("hallo")]);
    // After a restart the last dictation is unknown.
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), None);
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert_eq!(insert.text, None);
    let mail = values_of(&settings, "mail").expect("mail");
    assert_eq!(insert.end, crate::end_keys::fallback_end(&mail));
    assert!(insert.other_profile);
    assert!(ports.take().is_empty());
}

#[test]
fn outside_a_dictation_the_overlay_shows_the_redo_and_goes_away() {
    use crate::surface::testing::SurfaceCall;
    use testing::FakeRedo;
    let settings = choosing_mail(formal);
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let ports = FakeRedo::new(settings, Some("com.apple.mail"), Some(made));
    let insert = for_insert_outside_dictation(&ports, &e).expect("choosing");
    assert_eq!(insert.text.as_deref(), Some("POLISHED"));
    let surface = ports.surface.take();
    assert!(
        surface.contains(&SurfaceCall::ShowProcessing),
        "{surface:?}"
    );
    assert_eq!(surface.last(), Some(&SurfaceCall::HideOverlay));
    assert!(ports.notices.take().is_empty());
}

#[test]
fn outside_a_dictation_a_failed_post_processing_raises_its_notice() {
    use crate::notice_board::testing::NoticeCall;
    use crate::surface::testing::SurfaceCall;
    use testing::FakeRedo;
    let settings = choosing_mail(formal);
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let mut ports = FakeRedo::new(settings, Some("com.apple.mail"), Some(made.clone()));
    ports.post_processed = Err(PostProcessFailure::unknown());
    let insert = for_insert_outside_dictation(&ports, &e).expect("choosing");
    // The transcript goes in, and the notice says why.
    assert_eq!(insert.text.as_deref(), Some("hallo"));
    let notice = PostProcessFailure::unknown()
        .notice(NoticeCode::PostProcessFailed, NoticeSource::Dictation);
    assert_eq!(
        ports.notices.take(),
        vec![NoticeCall::Raise(notice.clone())]
    );
    assert!(!ports.surface.take().contains(&SurfaceCall::HideOverlay));
    // Nothing redone is remembered.
    assert!(!ports
        .take()
        .iter()
        .any(|call| matches!(call, testing::RedoCall::Remember { .. })));
    // While a dictation runs, the notice leaves its overlay alone.
    ports
        .surface
        .set_phase(crate::tray_state::TrayIconState::Recording);
    for_insert_outside_dictation(&ports, &e).expect("choosing");
    assert_eq!(
        ports.notices.take(),
        vec![NoticeCall::RaiseWithoutOverlay(notice)]
    );
}

/// An instruction alone on pieces has no transcript: a redo of it for the
/// application in front that fails, or whose profile never post-processes,
/// would put in nothing, over what is selected there. Its first result
/// goes in instead, and no notice speaks of a text left as it was.
#[test]
fn an_instruction_alone_whose_redo_gives_no_text_keeps_its_first_result() {
    use crate::surface::testing::SurfaceCall;
    use testing::FakeRedo;
    let never: fn(&mut ProfileValues) = |mail| {
        mail.post_process_mode = crate::settings::PostProcessMode::Never;
    };
    for (case, mail) in [
        ("fails", formal as fn(&mut ProfileValues)),
        ("never", never),
    ] {
        let settings = choosing_mail(mail);
        let mut e = entry(vec![
            transcription(""),
            test_version("Could you send it to me?", VersionAuthor::Ai),
        ]);
        e.spoken_instruction = Some("make it polite".to_string());
        let made = made_in_defaults(&settings, e.id, end_with(false), true);
        let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        ports.post_processed = Err(PostProcessFailure::unknown());

        let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
        assert_eq!(insert.text, None, "{case}");
        assert_eq!(insert.post_process_failure, None, "{case}");
        ports.take();
        ports.surface.take();

        let insert = for_insert_outside_dictation(&ports, &e).expect("choosing");
        assert_eq!(insert.text, None, "{case}, outside a dictation");
        assert_eq!(ports.notices.take(), [], "{case}");
        let surface = ports.surface.take();
        assert_eq!(
            surface.contains(&SurfaceCall::ShowProcessing),
            surface.contains(&SurfaceCall::HideOverlay),
            "{case}: {surface:?}"
        );
    }
}

/// DanyWhere: a redo for the application's profile whose post-processing
/// gave no text keeps whom its request went to, for History's line "Sent";
/// one that gave its text keeps none.
#[test]
fn a_redo_whose_post_processing_failed_keeps_whom_its_request_went_to() {
    use testing::FakeRedo;
    let settings = choosing_mail(formal);
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let done = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made.clone()));
    for_insert_outside_dictation(&done, &e).expect("choosing");
    assert_eq!(done.failed_requests_kept(), vec![]);
    let mut ports = FakeRedo::new(settings, Some("com.apple.mail"), Some(made));
    ports.post_processed = Err(PostProcessFailure::unknown());
    for_insert_outside_dictation(&ports, &e).expect("choosing");
    assert_eq!(
        ports.failed_requests_kept(),
        vec![(e.id, testing::sent_to_provider())]
    );
}

/// DanyWhere: that redo also keeps its step as the entry's last failed
/// one, in the profile it ran in and as History's; one that gave its text
/// keeps none.
#[test]
fn a_redo_whose_post_processing_failed_keeps_its_step() {
    use testing::FakeRedo;
    let settings = choosing_mail(formal);
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let done = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made.clone()));
    for_insert_outside_dictation(&done, &e).expect("choosing");
    assert_eq!(done.failed_steps_kept(), vec![]);
    let mut ports = FakeRedo::new(settings, Some("com.apple.mail"), Some(made));
    ports.post_processed = Err(PostProcessFailure::unknown());
    for_insert_outside_dictation(&ports, &e).expect("choosing");
    let kept = ports.failed_steps_kept();
    assert_eq!(kept.len(), 1);
    let (id, step) = &kept[0];
    assert_eq!(*id, e.id);
    assert_eq!(step.step.provider.as_deref(), Some("openai"));
    assert_eq!(step.step.took_ms, Some(412));
    assert!(step.step.added_later);
    assert_eq!(
        step.step
            .profile
            .as_ref()
            .map(|profile| profile.name.as_str()),
        Some("Mail")
    );
}

/// DanyWhere (review of 2026-11-26, finding 1): an entry with a spoken
/// instruction, inserted into an application whose profile has another
/// model and never post-processes: it is transcribed again, and nothing
/// is asked of a provider, its instruction neither. That nothing then
/// leaves the computer is the app's half (`app_ports::redo`).
#[test]
fn transcribing_again_for_a_profile_set_to_never_sends_nothing() {
    use testing::{FakeRedo, RedoCall};
    let settings = choosing_mail(|mail| {
        mail.selected_model = "whisper".to_string();
        mail.post_process_mode = crate::settings::PostProcessMode::Never;
    });
    let mut made_end = end_with(false);
    made_end.send_context = true;
    let mut e = entry(vec![transcription("hallo")]);
    e.spoken_instruction = Some("translate it into Polish".to_string());
    let made = made_in_defaults(&settings, e.id, made_end, false);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let mut insert = None;
    let shown = shown_while(|show| insert = for_insert(&ports, &e, &settings, show));
    assert_eq!(insert.expect("choosing").text.as_deref(), Some("hallo"));
    assert_eq!(shown, vec![Working::Transcribing]);
    let calls = ports.take();
    assert_eq!(
        calls[..4],
        [
            RedoCall::Transcribe("whisper".to_string()),
            RedoCall::PostProcess {
                transcription: "hallo".to_string(),
                post_process: false,
                with_context: false,
                instruction: Some("translate it into Polish".to_string()),
            },
            RedoCall::UpdateTranscription {
                entry_id: e.id,
                transcription: "hallo".to_string(),
                post_processed: None,
                post_process_requested: false,
                text_pieces: 0,
            },
            RedoCall::RecordContext {
                entry_id: e.id,
                context_entry_ids: None,
            },
        ],
        "{calls:?}"
    );
    assert!(matches!(
        &calls[4..],
        [RedoCall::Remember { profile_id, .. }] if profile_id == "mail"
    ));
}

/// DanyWhere: an entry dictated with context and a selection, from
/// `transcript`, with `instruction` spoken.
fn selected_entry(transcript: &str, instruction: Option<&str>) -> HistoryEntry {
    let mut entry = test_entry(vec![crate::history_versions::HistoryVersion::transcribed(
        transcript, None,
    )]);
    entry.window_context.window_app_id = Some("com.apple.mail".to_string());
    entry.window_context.window_title = Some("Kaffee".to_string());
    entry.window_context.context_requested = true;
    entry.spoken_instruction = instruction.map(str::to_string);
    entry.selection = Some(crate::history_entry::EntrySelection {
        text: "Hättest du Donnerstag Zeit?".to_string(),
        chars: 27,
        truncated: false,
        app_name: Some("Mail".to_string()),
        sent_at: Some(5),
    });
    entry
}

/// The selection an entry from a build before kept goes along as the last
/// piece with its application, where the target's end sends context, and
/// History notes it as sent; where it doesn't, neither goes, and a rework
/// goes the same way. No request names `selected_text`.
#[test]
fn the_redo_for_another_profile_sends_the_selection_as_a_piece() {
    use testing::{FakeRedo, RedoCall};
    let kept = crate::collected_context::ContextPiece {
        text: "Hättest du Donnerstag Zeit?".to_string(),
        app: Some("Mail".to_string()),
    };
    for (transcript, instruction) in [
        ("ja Donnerstag passt mir", None),
        ("", Some("mach das höflicher")),
    ] {
        for sends in [true, false] {
            let mut settings = choosing_mail(formal);
            for profile in &mut settings.profiles {
                for end in &mut profile.values.end_keys {
                    end.send_context = sends;
                }
            }
            let e = selected_entry(transcript, instruction);
            let made = made_in_defaults(&settings, e.id, end_with(false), true);
            let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
            for_insert(&ports, &e, &settings, &|_| {}).expect("a text");
            let expected = if sends {
                vec![kept.clone()]
            } else {
                Vec::new()
            };
            assert_eq!(ports.pieces_sent(), [expected], "{instruction:?}, {sends}");
            assert_eq!(
                ports
                    .take()
                    .iter()
                    .any(|call| matches!(call, RedoCall::MarkSelectionSent(id) if *id == e.id)),
                sends,
                "{instruction:?}, {sends}"
            );
        }
    }
}

#[test]
fn a_redo_takes_the_entrys_instruction_along() {
    let mut e = entry(vec![transcription("a")]);
    assert_eq!(instruction_of(&e), None);
    e.spoken_instruction = Some("translate it into Polish".to_string());
    assert_eq!(instruction_of(&e), Some("translate it into Polish"));
}

#[test]
fn the_same_values_redo_nothing() {
    assert_eq!(redo(|_| {}, true), RedoFrom::Nothing);
    assert_eq!(redo(|_| {}, false), RedoFrom::Nothing);
}

#[test]
fn another_append_text_only_swaps_it() {
    assert_eq!(
        redo_ending(|_| {}, |e| e.append_text = "\\n{Enter}".to_string(), true),
        RedoFrom::Append
    );
}

#[test]
fn another_model_or_language_transcribes_again() {
    assert_eq!(
        redo(|t| t.selected_model = "whisper".to_string(), false),
        RedoFrom::Transcription
    );
    assert_eq!(
        redo(|t| t.selected_language = "de".to_string(), false),
        RedoFrom::Transcription
    );
    assert_eq!(
        redo(|t| t.translate_to_english = true, false),
        RedoFrom::Transcription
    );
    // Ahead of every later step.
    assert_eq!(
        redo(
            |t| {
                t.selected_model = "whisper".to_string();
                formal(t);
            },
            true
        ),
        RedoFrom::Transcription
    );
}

#[test]
fn only_the_word_list_in_use_counts() {
    assert_eq!(
        redo(
            |t| t.active_word_list_id = Some("places".to_string()),
            false
        ),
        RedoFrom::Transcription
    );
    assert_eq!(
        redo(|t| t.profile_words = strings(&["Grüezi"]), false),
        RedoFrom::Transcription
    );
    // A list that isn't in use changes nothing.
    assert_eq!(
        redo(|t| t.word_lists[1].words = strings(&["Zürich"]), false),
        RedoFrom::Nothing
    );
}

#[test]
fn filler_words_transcribe_again() {
    assert_eq!(
        redo(
            |t| t.filler_word_removal_enabled = !t.filler_word_removal_enabled,
            false
        ),
        RedoFrom::Transcription
    );
}

/// `change` applied to the target through serde names.
fn redo_with(extra: serde_json::Value, requested: bool) -> RedoFrom {
    redo(
        |target| *target = crate::profiles::testing::values_with(target, extra),
        requested,
    )
}

#[test]
fn other_words_or_long_audio_handling_transcribe_again() {
    assert_eq!(
        redo_with(serde_json::json!({ "custom_words": ["Grüezi"] }), false),
        RedoFrom::Transcription
    );
    let chunking = settings_with_mail().long_form_chunking;
    assert_eq!(
        redo_with(
            serde_json::json!({ "long_form_chunking": !chunking }),
            false
        ),
        RedoFrom::Transcription
    );
}

#[test]
fn another_custom_endpoint_post_processes_again() {
    let settings = settings_with_mail();
    let mut providers = serde_json::to_value(&settings.post_process_providers).expect("serializes");
    for provider in providers.as_array_mut().unwrap() {
        if provider["id"] == "anthropic" {
            provider["base_url"] = serde_json::json!("https://proxy.example.com/v1");
        }
    }
    assert_eq!(
        redo_with(
            serde_json::json!({ "post_process_providers": providers.clone() }),
            true
        ),
        RedoFrom::PostProcessing
    );
    // Without post-processing it makes no difference.
    assert_eq!(
        redo_with(
            serde_json::json!({ "post_process_providers": providers }),
            false
        ),
        RedoFrom::Nothing
    );
}

#[test]
fn what_changes_no_text_redoes_nothing() {
    assert_eq!(
        redo_with(
            serde_json::json!({
                "selected_microphone": "AirPods",
                "audio_feedback": true,
                "overlay_position": "top",
                "paste_method": "direct",
                "post_process_api_keys": { "anthropic": "sk-other" },
                "post_process_timeout_secs": 5,
            }),
            true
        ),
        RedoFrom::Nothing
    );
}

#[test]
fn another_prompt_post_processes_again_while_post_processing() {
    assert_eq!(redo(formal, true), RedoFrom::PostProcessing);
    // Without post-processing the prompt plays no part.
    assert_eq!(redo(formal, false), RedoFrom::Nothing);
    // The same prompt text under another id is the same.
    assert_eq!(
        redo_on(
            |s| s.post_process_prompts[1].prompt = "Clean it up.".to_string(),
            formal,
            true
        ),
        RedoFrom::Nothing
    );
}

// DanyWhere: the prompt library (`prompt_library`): the texts of the
// active prompts count, in their order.
#[test]
fn another_active_prompt_or_order_post_processes_again() {
    let both = |t: &mut ProfileValues| {
        t.post_process_prompt_order = vec![order_entry("clean", true), order_entry("formal", true)]
    };
    assert_eq!(redo(both, true), RedoFrom::PostProcessing);
    let reversed = |s: &mut AppSettings| {
        s.post_process_prompt_order = vec![order_entry("clean", true), order_entry("formal", true)]
    };
    assert_eq!(
        redo_on(
            reversed,
            |t| {
                t.post_process_prompt_order =
                    vec![order_entry("formal", true), order_entry("clean", true)]
            },
            true
        ),
        RedoFrom::PostProcessing
    );
    // Where an inactive prompt stands changes nothing.
    assert_eq!(
        redo(
            |t| {
                t.post_process_prompt_order =
                    vec![order_entry("formal", false), order_entry("clean", true)]
            },
            true
        ),
        RedoFrom::Nothing
    );
}

#[test]
fn switching_post_processing_on_or_off_post_processes_again() {
    assert_eq!(
        redo(
            |t| t.post_process_mode = crate::settings::PostProcessMode::Never,
            true
        ),
        RedoFrom::PostProcessing
    );
    // No instruction key was pressed: neither post-processes.
    assert_eq!(
        redo(
            |t| t.post_process_mode = crate::settings::PostProcessMode::Never,
            false
        ),
        RedoFrom::Nothing
    );
    // A target that always post-processes does it without one.
    assert_eq!(
        redo(
            |t| t.post_process_mode = crate::settings::PostProcessMode::Always,
            false
        ),
        RedoFrom::PostProcessing
    );
}

#[test]
fn only_the_providers_own_model_and_effort_count() {
    assert_eq!(
        redo(
            |t| {
                t.post_process_models
                    .insert("anthropic".to_string(), "claude-opus".to_string());
            },
            true
        ),
        RedoFrom::PostProcessing
    );
    assert_eq!(
        redo(
            |t| {
                t.post_process_efforts
                    .insert("anthropic".to_string(), "high".to_string());
            },
            true
        ),
        RedoFrom::PostProcessing
    );
    assert_eq!(
        redo(
            |t| {
                t.post_process_models
                    .insert("openai".to_string(), "gpt".to_string());
            },
            true
        ),
        RedoFrom::Nothing
    );
    assert_eq!(
        redo(|t| t.post_process_provider_id = "openai".to_string(), true),
        RedoFrom::PostProcessing
    );
}

#[test]
fn context_counts_while_post_processing() {
    assert_eq!(
        redo_ending(|_| {}, |e| e.send_context = !e.send_context, true),
        RedoFrom::PostProcessing
    );
    assert_eq!(
        redo_ending(|_| {}, |e| e.send_context = !e.send_context, false),
        RedoFrom::Nothing
    );
}

// DanyWhere: where earlier dictations come from is part of the context
// (`dictation_context::ContextScope`).
#[test]
fn the_context_scope_counts_while_context_goes_along() {
    use crate::dictation_context::ContextScope;
    let settings = settings_with_mail();
    let made = default_values(&settings);
    let mut target = made.clone();
    target.context_scope = ContextScope::App;
    // With "Send Context" on in both: another place, another context.
    let mut with_context = end_with(true);
    with_context.send_context = true;
    assert_eq!(
        redo_from_with_instruction(
            &settings,
            &made,
            &target,
            &with_context,
            &with_context,
            true
        ),
        RedoFrom::PostProcessing
    );
    // Without context the place changes nothing.
    let mut without_context = end_with(true);
    without_context.send_context = false;
    assert_eq!(
        redo_from_with_instruction(
            &settings,
            &made,
            &target,
            &without_context,
            &without_context,
            true
        ),
        RedoFrom::Nothing
    );
}

#[test]
fn the_target_takes_its_end_shortcut_of_the_same_id_if_it_has_one() {
    let settings = settings_with_mail();
    let mut target = default_values(&settings);
    target.end_keys[1].append_text = "\\n\\n".to_string();
    let made_end = end_with(true);
    assert_eq!(
        end_in(&target, &made_end, None)
            .expect("the end")
            .append_text,
        "\\n\\n"
    );
    let own = EndKey {
        id: "send".to_string(),
        name: "Send".to_string(),
        append_text: "{Enter}".to_string(),
        ..EndKey::default()
    };
    assert_eq!(end_in(&target, &own, None), None);
}

#[test]
fn a_dictation_ended_by_holding_takes_the_targets_hold_shortcut() {
    let settings = settings_with_mail();
    let made = default_values(&settings);
    let hold = crate::start_keys::HOLD_SPACE_ID;
    let made_end = crate::end_keys::resolve(
        &made,
        &crate::end_keys::EndChoice::Held(hold.to_string()),
        "hold_key:hold_space",
    );
    assert_eq!(made_end.id, format!("hold:{hold}"));
    let mut target = default_values(&settings);
    let there = target
        .hold_keys
        .iter_mut()
        .find(|key| key.id == hold)
        .expect("the factory hold shortcut");
    there.append_text = "{Tab}".to_string();
    there.send_context = true;
    let there = end_in(&target, &made_end, None).expect("the end");
    assert_eq!(there.append_text, "{Tab}");
    assert!(there.send_context);
}

/// An entry from before hold shortcuts (`held:<start binding>`) ends as
/// the target's first, or second, hold shortcut (variant b's two; a new
/// installation has one since 2026-12-16).
#[test]
fn an_older_entry_ended_by_holding_takes_the_targets_hold_shortcut_alike() {
    let settings = settings_with_mail();
    let mut target = default_values(&settings);
    target.hold_keys =
        crate::start_keys::variant_b_hold_keys_on(crate::settings::system_platform());
    let old = |id: &str| crate::end_keys::EndKey {
        id: id.to_string(),
        ..Default::default()
    };
    assert_eq!(
        end_in(&target, &old("held:transcribe"), None)
            .expect("the end")
            .id,
        "hold:hold_space"
    );
    assert_eq!(
        end_in(&target, &old("held:transcribe_with_post_process"), None)
            .expect("the end")
            .id,
        "hold:hold_no_space"
    );
    // Anything else: none, and the end it ended with applies.
    assert_eq!(end_in(&target, &old("held:gone"), None), None);
}

#[test]
fn the_target_is_the_profile_of_the_app_in_front_while_choosing_by_app() {
    let mut settings = settings_with_mail();
    settings.profiles[0].values.end_keys[0].append_text = "\\n".to_string();
    let (id, values) = target_for(&settings, Some("com.apple.mail")).expect("mail");
    assert_eq!(id, "mail");
    assert_eq!(values.end_keys[0].append_text, "\\n");
    // An app without a profile gets the defaults in use, with their
    // latest values from the flat fields.
    settings.end_keys[0].append_text = "  ".to_string();
    let (id, values) = target_for(&settings, Some("com.apple.TextEdit")).expect("default");
    assert_eq!(id, DEFAULT_PROFILE_ID);
    assert_eq!(values.end_keys[0].append_text, "  ");
}

#[test]
fn no_target_while_choosing_by_app_is_off_unused_or_the_app_unknown() {
    let mut settings = settings_with_mail();
    assert!(target_for(&settings, None).is_none());
    settings.profile_auto_by_app = false;
    assert!(target_for(&settings, Some("com.apple.mail")).is_none());
    settings.profile_auto_by_app = true;
    settings.profiles[0].apps.clear();
    assert!(target_for(&settings, Some("com.apple.mail")).is_none());
}

fn transcription(text: &str) -> HistoryVersion {
    HistoryVersion::transcription(text)
}

#[test]
fn only_the_versions_a_dictation_made_are_redone() {
    assert!(redoable(&[transcription("a")]));
    assert!(redoable(&[
        transcription("a"),
        test_version("A", VersionAuthor::Ai)
    ]));
    assert!(!redoable(&[
        transcription("a"),
        test_version("A", VersionAuthor::User)
    ]));
    assert!(!redoable(&[
        transcription("a"),
        test_version("A", VersionAuthor::Ai),
        test_version("AA", VersionAuthor::Ai)
    ]));
    assert!(!redoable(&[]));
}

#[test]
fn a_stack_the_user_rearranged_is_not_redone() {
    // The transcription moved up, or deleted under the user's text.
    assert!(!redoable(&[
        test_version("A", VersionAuthor::Ai),
        transcription("a")
    ]));
    assert!(!redoable(&[
        test_version("mine", VersionAuthor::User),
        test_version("A", VersionAuthor::Ai)
    ]));
    assert!(!redoable(&[test_version("A", VersionAuthor::Ai)]));
    // Transcribed again from History.
    assert!(!redoable(&[transcription("a"), transcription("b")]));
    // The transcription changed in place by the user.
    let mut edited = transcription("a, mine");
    edited.steps = vec![
        crate::history_versions::VersionStep {
            by: VersionAuthor::Transcription,
            at: None,
            prompt_name: None,
            model: None,
            spoken_instruction: false,
            prompts: Vec::new(),
            profile: None,
            provider: None,
            instruction: None,
            selection: None,
            request: None,
            server: None,
            text_pieces: 0,
            added_later: false,
            took_ms: None,
            replaced: None,
        },
        crate::history_versions::VersionStep {
            by: VersionAuthor::User,
            at: Some(1),
            prompt_name: None,
            model: None,
            spoken_instruction: false,
            prompts: Vec::new(),
            profile: None,
            provider: None,
            instruction: None,
            selection: None,
            request: None,
            server: None,
            text_pieces: 0,
            added_later: false,
            took_ms: None,
            replaced: None,
        },
    ];
    assert!(!redoable(&[edited]));
}

#[test]
fn the_transcript_is_found_by_its_step() {
    let moved = entry(vec![
        test_version("A", VersionAuthor::Ai),
        transcription("a"),
    ]);
    assert_eq!(transcript_text(&moved), "a");
    let deleted = entry(vec![test_version("A", VersionAuthor::Ai)]);
    assert_eq!(transcript_text(&deleted), "A");
}

fn entry(versions: Vec<HistoryVersion>) -> HistoryEntry {
    test_entry(versions)
}

#[test]
fn nothing_or_append_keeps_the_text() {
    let e = entry(vec![
        transcription("a"),
        test_version("A", VersionAuthor::Ai),
    ]);
    assert_eq!(plan(RedoFrom::Nothing, &e, true), RedoPlan::Keep);
    assert_eq!(plan(RedoFrom::Append, &e, true), RedoPlan::Keep);
}

#[test]
fn post_processing_again_replaces_the_dictations_own_or_goes_on_top() {
    let processed = entry(vec![
        transcription("a"),
        test_version("A", VersionAuthor::Ai),
    ]);
    assert_eq!(
        plan(RedoFrom::PostProcessing, &processed, true),
        RedoPlan::PostProcess(PostProcessTarget::InPlaceOfAiTop)
    );
    let bare = entry(vec![transcription("a")]);
    assert_eq!(
        plan(RedoFrom::PostProcessing, &bare, true),
        RedoPlan::PostProcess(PostProcessTarget::OnTop)
    );
}

#[test]
fn a_target_without_post_processing_takes_the_transcription() {
    let processed = entry(vec![
        transcription("a"),
        test_version("A", VersionAuthor::Ai),
    ]);
    assert_eq!(
        plan(RedoFrom::PostProcessing, &processed, false),
        RedoPlan::UseTranscription
    );
    let bare = entry(vec![transcription("a")]);
    assert_eq!(plan(RedoFrom::PostProcessing, &bare, false), RedoPlan::Keep);
}

#[test]
fn another_transcription_transcribes_again_while_the_recording_exists() {
    let processed = entry(vec![
        transcription("a"),
        test_version("A", VersionAuthor::Ai),
    ]);
    assert_eq!(
        plan(RedoFrom::Transcription, &processed, true),
        RedoPlan::Transcribe
    );
    let mut gone = processed.clone();
    gone.recording_removed = true;
    assert_eq!(
        plan(RedoFrom::Transcription, &gone, true),
        RedoPlan::PostProcess(PostProcessTarget::InPlaceOfAiTop)
    );
    assert_eq!(
        plan(RedoFrom::Transcription, &gone, false),
        RedoPlan::UseTranscription
    );
}

#[test]
fn an_entry_the_user_changed_is_kept() {
    let edited = entry(vec![
        transcription("a"),
        test_version("A", VersionAuthor::User),
    ]);
    assert_eq!(plan(RedoFrom::Transcription, &edited, true), RedoPlan::Keep);
    assert_eq!(
        plan(RedoFrom::PostProcessing, &edited, true),
        RedoPlan::Keep
    );
}

#[test]
fn only_the_last_dictation_is_remembered() {
    let settings = settings_with_mail();
    let made = |entry_id| MadeWith {
        entry_id,
        profile_id: "mail".to_string(),
        values: default_values(&settings),
        end: end_with(true),
        instruction_key: false,
        misheard: false,
        session: None,
        pause: false,
        choice: None,
        spoken: false,
        ended_through: None,
        post_processed: None,
    };
    let last = LastDictation::default();
    last.remember(made(41));
    last.remember(made(42));
    assert_eq!(last.made_with(42), Some(made(42)));
    assert_eq!(last.made_with(41), None);
}

#[test]
fn two_owners_remember_their_own_last_dictation() {
    let settings = settings_with_mail();
    let made = |entry_id| MadeWith {
        entry_id,
        profile_id: "mail".to_string(),
        values: default_values(&settings),
        end: end_with(true),
        instruction_key: false,
        misheard: false,
        session: None,
        pause: false,
        choice: None,
        spoken: false,
        ended_through: None,
        post_processed: None,
    };
    let one = LastDictation::default();
    let other = LastDictation::default();
    one.remember(made(43));
    assert_eq!(one.made_with(43), Some(made(43)));
    assert_eq!(other.made_with(43), None, "the other owner knows nothing");
}

// DanyWhere: stage 1 of the workflows, session 3 (user, 2026-12-11, 271 a
// and 272 a): the prompt an end post-processes with goes along with a redo,
// in a spoken instruction's place, as the end in the target has it.

const ENGLISH: &str = "prompt_1797000000001";

/// The prompt "Auf Englisch" in the library of `settings`.
fn with_english(settings: &mut AppSettings) {
    settings.post_process_prompts.push(LLMPrompt {
        id: ENGLISH.to_string(),
        name: "Auf Englisch".to_string(),
        prompt: "Translate into English.".to_string(),
    });
}

/// The end in `values` with the id of `end_with(false)` post-processes with
/// `prompt_id`.
fn first_end_with_prompt(values: &mut ProfileValues, prompt_id: &str) {
    let id = end_with(false).id;
    let end = values
        .end_keys
        .iter_mut()
        .find(|end| end.id == id)
        .expect("the first built-in end");
    end.post_processes = true;
    end.prompt_id = prompt_id.to_string();
}

#[test]
fn another_prompt_at_the_end_post_processes_again() {
    let with_prompt = |end: &mut EndKey| {
        end.post_processes = true;
        end.prompt_id = ENGLISH.to_string();
    };
    assert_eq!(
        redo_all(with_english, |_| {}, with_prompt, true),
        RedoFrom::PostProcessing
    );
    // A prompt the library doesn't hold is none, on both sides alike.
    assert_eq!(
        redo_all(
            |_| {},
            |_| {},
            |end| {
                end.post_processes = true;
                end.prompt_id = "prompt_gone".to_string();
            },
            true
        ),
        RedoFrom::Nothing
    );
}

#[test]
fn a_redo_post_processes_again_with_the_prompt_of_the_targets_end() {
    use testing::{FakeRedo, RedoCall};
    let mut settings = choosing_mail(|mail| {
        formal(mail);
        first_end_with_prompt(mail, ENGLISH);
    });
    with_english(&mut settings);
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing by application");
    assert_eq!(insert.text.as_deref(), Some("POLISHED"));
    let calls = ports.take();
    assert!(
        matches!(
            calls.first(),
            Some(RedoCall::PostProcess { transcription, post_process: true, instruction, .. })
                if transcription == "hallo"
                    && instruction.as_deref() == Some("Translate into English.")
        ),
        "{calls:?}"
    );
}

#[test]
fn a_redo_that_transcribes_again_takes_the_prompt_of_the_targets_end() {
    use testing::{FakeRedo, RedoCall};
    let mut settings = choosing_mail(|mail| {
        mail.selected_model = "whisper".to_string();
        first_end_with_prompt(mail, ENGLISH);
    });
    with_english(&mut settings);
    let mut e = entry(vec![transcription("hallo")]);
    e.spoken_instruction = Some("kürzer".to_string());
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing by application");
    assert_eq!(insert.text.as_deref(), Some("POLISHED"));
    let calls = ports.take();
    assert!(
        matches!(
            calls.get(1),
            Some(RedoCall::PostProcess { post_process: true, instruction, .. })
                if instruction.as_deref() == Some("Translate into English.\n\nkürzer")
        ),
        "{calls:?}"
    );
}

/// DanyWhere: what the entry of a dictation keeps of the collected context
/// that went along with it.
fn kept_pieces() -> Vec<crate::collected_context::ContextPiece> {
    vec![
        crate::collected_context::ContextPiece {
            text: "Die Fähre nach Juist fährt um 9:40".to_string(),
            app: Some("Fahrplan".to_string()),
        },
        crate::collected_context::ContextPiece {
            text: "Zimmer 12, zweiter Stock".to_string(),
            app: None,
        },
    ]
}

/// DanyWhere: the redo for another application's profile sends the
/// collected context the entry keeps, as the target's end says, whether it
/// post-processes again or transcribes again first; an entry without any
/// sends none.
#[test]
fn the_redo_for_another_profile_sends_the_pieces_the_entry_keeps() {
    use testing::FakeRedo;
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    // Post-processed again, then transcribed again first.
    let again = choosing_mail(formal);
    let anew = choosing_mail(|mail| {
        formal(mail);
        mail.selected_model = "whisper".to_string();
    });
    for (way, settings) in [("again", again), ("anew", anew)] {
        for (target_sends, entry_keeps) in [(true, true), (true, false), (false, true)] {
            let mut settings = settings.clone();
            for profile in &mut settings.profiles {
                for end in &mut profile.values.end_keys {
                    end.send_collected_context = target_sends;
                }
            }
            let made = made_in_defaults(&settings, e.id, end_with(false), true);
            let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
            if entry_keeps {
                ports.entry_pieces = kept_pieces();
            }
            let insert = for_insert(&ports, &e, &settings, &|_| {});
            assert!(insert.is_some());
            let expected = if target_sends && entry_keeps {
                kept_pieces()
            } else {
                Vec::new()
            };
            assert_eq!(
                ports.pieces_sent(),
                [expected],
                "{way}: target sends {target_sends}, entry keeps {entry_keeps}"
            );
        }
    }
}

// DanyWhere: the text pieces an entry's dictation put in with what was
// spoken.
mod text_pieces;

// DanyWhere: the word lists' names when the redo transcribes again
// (`word_list_check::Names`).
mod names;
// DanyWhere: a redo whose entry isn't in History yet.
mod insert_now;
mod on_its_way;
mod sign;
mod sign_cases;

// DanyWhere: the target profile's changed exit, and the dictation's own.
mod changed_exit;
// DanyWhere: the transition the dictation took, where several end alike.
mod taken_exit;

/// A new installation's end goes in as dictated without a setup once the
/// notice was told (`not_set_up_notice::stays_quiet`): a redo for another
/// profile, "Paste Last" in another application among them, decides the
/// same, and doesn't say "not set up" each time.
#[test]
fn a_new_installations_end_without_a_setup_stays_quiet_in_a_redo() {
    let mut settings = crate::settings::get_default_settings();
    settings.onboarding_completed = true;
    settings.not_set_up_told = true;
    let values = default_values(&settings);
    let press = crate::end_keys::factory_end_keys_on(crate::settings::system_platform()).remove(0);
    assert_eq!(press.id, crate::end_keys::PRESS_ID);
    assert!(press.post_processes);
    assert!(!post_processes_in(&settings, &values, false, &press));
    assert!(
        post_processes_in(&settings, &values, true, &press),
        "an instruction still asks"
    );
    settings.not_set_up_told = false;
    assert!(
        post_processes_in(&settings, &values, false, &press),
        "the first time it asks, and says it"
    );
}

/// DanyWhere: an instruction after a pause, whose pause wasn't transcribed
/// (`MadeWith::pause`): the redo for a profile with another speech model
/// doesn't hear the recording again, which would make a word of the pause;
/// it post-processes what the entry has. Without the pause it hears it.
#[test]
fn a_pause_before_the_instruction_isnt_heard_again_by_the_redo() {
    use testing::{FakeRedo, RedoCall};
    let settings = choosing_mail(|mail| {
        mail.selected_model = "whisper".to_string();
    });
    let e = entry(vec![
        transcription(""),
        test_version("Liebe Anna.", VersionAuthor::Ai),
    ]);
    for pause in [false, true] {
        let made = made_in_defaults(&settings, e.id, end_with(false), true).with_pause(pause);
        let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        for_insert(&ports, &e, &settings, &|_| {});
        let heard = ports
            .take()
            .iter()
            .any(|call| matches!(call, RedoCall::Transcribe(_)));
        assert_eq!(heard, !pause, "pause {pause}");
    }
}
