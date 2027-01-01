use super::*;
use crate::app_profiles::{dictation_profile, DictationProfile};
use crate::context_collection::NoCollection;
use crate::dictation_snapshot::{build, SnapshotInputs};
use crate::end_keys::{EndChoice, PLAIN_ID, POST_PROCESS_ID};
use crate::profiles::{ensure_profiles, profile_for_test, ProfileValues, DEFAULT_PROFILE_ID};
use crate::prompt_library::PromptOrderEntry;
use crate::settings::PostProcessMode;

mod changed_since;
mod drawn_ends;

const OUTLOOK: &str = "com.microsoft.Outlook";
const NOTES: &str = "com.apple.Notes";
const MAIL: &str = "profile_1795300000001";
const CHAT: &str = "profile_1795300000002";
const FORMAL: &str = "prompt_1797000000001";
const ENGLISH: &str = "prompt_1797000000002";

/// Settings as JSON, to compare them whole.
fn json(settings: &AppSettings) -> serde_json::Value {
    serde_json::to_value(settings).expect("settings as JSON")
}

fn library() -> Vec<LLMPrompt> {
    vec![
        LLMPrompt {
            id: FORMAL.to_string(),
            name: "Formal".to_string(),
            prompt: "Write it as a formal mail.".to_string(),
        },
        LLMPrompt {
            id: ENGLISH.to_string(),
            name: "Auf Englisch".to_string(),
            prompt: "Translate into English.".to_string(),
        },
    ]
}

/// The end `id` of `values`, changed by `change`.
fn change_end(values: &mut ProfileValues, id: &str, change: impl FnOnce(&mut EndKey)) {
    let end = values
        .end_keys
        .iter_mut()
        .find(|end| end.id == id)
        .expect("a built-in end");
    change(end);
}

/// The defaults in use; "Mail" for Outlook post-processes with its own
/// provider, model, effort, prompts, context limits and end; "Chat" has
/// no application.
fn settings() -> AppSettings {
    let mut settings = crate::end_keys::with_builtin_ends(crate::settings::get_default_settings());
    settings.post_process_prompts.extend(library());
    ensure_profiles(&mut settings);
    settings.profile_auto_by_app = true;
    let mut mail = profile_for_test(&settings, MAIL, "Mail", |values| {
        values.post_process_mode = PostProcessMode::Always;
        values.post_process_provider_id = "anthropic".to_string();
        values
            .post_process_models
            .insert("anthropic".to_string(), "claude-mail".to_string());
        values
            .post_process_efforts
            .insert("anthropic".to_string(), "high".to_string());
        values.post_process_prompt_order = vec![
            PromptOrderEntry {
                id: FORMAL.to_string(),
                active: true,
            },
            PromptOrderEntry {
                id: ENGLISH.to_string(),
                active: false,
            },
        ];
        values.context_max_entries = 7;
        values.context_char_budget = 1234;
        change_end(values, POST_PROCESS_ID, |end| {
            end.post_processes = true;
            end.prompt_id = ENGLISH.to_string();
            end.send_context = true;
            end.send_collected_context = false;
        });
    });
    mail.apps = vec![OUTLOOK.to_string()];
    let chat = profile_for_test(&settings, CHAT, "Chat", |_| {});
    settings.profiles.push(mail);
    settings.profiles.push(chat);
    settings
}

fn recorded(id: &str) -> RecordedEnd {
    RecordedEnd {
        id: id.to_string(),
        name: String::new(),
        shortcut: "ctrl+e".to_string(),
        prompt_id: String::new(),
        ended_through: None,
    }
}

#[test]
fn the_menu_offers_the_profile_the_application_is_assigned_to() {
    let settings = settings();
    assert_eq!(
        offered(&settings, Some(OUTLOOK)).map(|profile| profile.id.as_str()),
        Some(MAIL)
    );
}

#[test]
fn the_menu_offers_nothing_where_the_application_has_the_profile_in_use() {
    let mut settings = settings();
    // Without an assignment, the profile in use.
    assert_eq!(offered(&settings, Some(NOTES)), None);
    // Assigned to the profile in use.
    settings.active_profile_id = MAIL.to_string();
    assert_eq!(offered(&settings, Some(OUTLOOK)), None);
}

#[test]
fn the_menu_offers_nothing_without_an_application_or_choosing_by_application() {
    let mut settings = settings();
    assert_eq!(offered(&settings, None), None);
    assert_eq!(offered(&settings, Some("")), None);
    settings.profile_auto_by_app = false;
    assert_eq!(offered(&settings, Some(OUTLOOK)), None);
}

#[test]
fn a_job_runs_with_the_settings_a_dictation_into_the_application_gets_today() {
    let stored = settings();
    let run = resolve(
        &stored,
        Some(OUTLOOK),
        MAIL,
        Some(&recorded(POST_PROCESS_ID)),
        false,
    )
    .expect("runs");
    // A dictation into Outlook now, ended with the same end shortcut.
    let own = dictation_profile(&stored, Some(OUTLOOK)).map(|profile| DictationProfile {
        id: profile.id.clone(),
        values: profile.values.clone(),
    });
    let dictation = build(SnapshotInputs {
        recording_began_ms: 0,
        stored: &stored,
        own_profile: own,
        end: &EndChoice::Key(POST_PROCESS_ID.to_string()),
        binding_id: "start_key:start",
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &NoCollection,
    });
    assert_eq!(run.profile_id, MAIL);
    assert_eq!(run.profile_name, "Mail");
    assert_eq!(json(&run.settings), json(&dictation.settings));
    assert_eq!(run.end.as_ref(), Some(&dictation.end));
    assert_eq!(run.with_context(false), dictation.with_context);
    assert!(!run.sends_pieces());
    let library = &stored.post_process_prompts;
    assert_eq!(
        run.request_instruction(Some(&recorded(POST_PROCESS_ID)), library, "hallo", None),
        crate::end_steps::request_instruction(&dictation.end, library, "hallo", None)
    );
    assert_eq!(
        run.request_instruction(Some(&recorded(POST_PROCESS_ID)), library, "hallo", None),
        Some("Translate into English.".to_string())
    );
    // The profile's values, not those in use.
    assert_eq!(run.settings.post_process_provider_id, "anthropic");
    assert_eq!(run.settings.dictation_context.max_entries, 7);
    assert_eq!(run.settings.active_profile_id, DEFAULT_PROFILE_ID);
}

#[test]
fn without_the_end_in_that_profile_the_entry_keeps_what_it_had() {
    let stored = settings();
    let mut kept = recorded("end_1797000000009");
    kept.prompt_id = FORMAL.to_string();
    let run = resolve(&stored, Some(OUTLOOK), MAIL, Some(&kept), false).expect("runs");
    assert_eq!(run.end, None);
    assert!(run.with_context(true));
    assert!(!run.with_context(false));
    assert!(run.sends_pieces());
    assert_eq!(
        run.request_instruction(Some(&kept), &stored.post_process_prompts, "hallo", None),
        Some("Write it as a formal mail.".to_string())
    );
    // An entry that kept no end has none in the profile either.
    let run = resolve(&stored, Some(OUTLOOK), MAIL, None, false).expect("runs");
    assert_eq!(run.end, None);
}

#[test]
fn the_end_with_the_same_id_takes_its_boxes_from_that_profile() {
    let stored = settings();
    // "plain" in Mail: no box, so no prompt and no context, the pieces go.
    let mut kept = recorded(PLAIN_ID);
    kept.prompt_id = FORMAL.to_string();
    let run = resolve(&stored, Some(OUTLOOK), MAIL, Some(&kept), false).expect("runs");
    assert_eq!(run.end.as_ref().map(|end| end.id.as_str()), Some(PLAIN_ID));
    assert!(!run.with_context(true));
    assert!(run.sends_pieces());
    assert_eq!(
        run.request_instruction(
            Some(&kept),
            &stored.post_process_prompts,
            "hallo",
            Some("kürzer")
        ),
        Some("kürzer".to_string())
    );
}

#[test]
fn a_renamed_profile_runs_under_its_new_name() {
    let mut stored = settings();
    stored
        .profiles
        .iter_mut()
        .find(|profile| profile.id == MAIL)
        .unwrap()
        .name = "Post".to_string();
    let run = resolve(&stored, Some(OUTLOOK), MAIL, None, false).expect("runs");
    assert_eq!(
        (run.profile_id.as_str(), run.profile_name.as_str()),
        (MAIL, "Post")
    );
}

#[test]
fn a_reassigned_application_runs_with_the_profile_it_has_now() {
    let mut stored = settings();
    for profile in &mut stored.profiles {
        profile.apps = if profile.id == CHAT {
            vec![OUTLOOK.to_string()]
        } else {
            Vec::new()
        };
    }
    let run = resolve(&stored, Some(OUTLOOK), MAIL, None, false).expect("runs");
    assert_eq!(run.profile_id, CHAT);
    assert_eq!(run.profile_name, "Chat");
    // Assigned to nothing now: the profile in use, as a dictation gets.
    for profile in &mut stored.profiles {
        profile.apps.clear();
    }
    let run = resolve(&stored, Some(OUTLOOK), MAIL, None, false).expect("runs");
    assert_eq!(run.profile_id, DEFAULT_PROFILE_ID);
    assert_eq!(json(&run.settings), json(&stored));
}

#[test]
fn a_deleted_profile_runs_nothing() {
    let mut stored = settings();
    stored.profiles.retain(|profile| profile.id != MAIL);
    assert_eq!(
        resolve(&stored, Some(OUTLOOK), MAIL, None, false).err(),
        Some(NotRun::ProfileGone)
    );
}

#[test]
fn the_stored_settings_are_left_as_they_are() {
    let stored = settings();
    let before = stored.clone();
    let _ = resolve(
        &stored,
        Some(OUTLOOK),
        MAIL,
        Some(&recorded(POST_PROCESS_ID)),
        false,
    );
    assert_eq!(json(&stored), json(&before));
}

/// Where the job goes follows that profile, as a dictation's does
/// (`post_process_place`): a DanyWhere server that hands its provider on,
/// the provider from this computer, the local model.
#[test]
fn the_job_goes_where_that_profile_post_processes() {
    use crate::post_process_job::JobModel;
    use crate::post_process_place::{own_model, place_for, OwnModel, Place, ServerPostProcessing};
    use crate::server_protocol::PostProcessOffer;
    use crate::settings::LOCAL_MODEL_PROVIDER_ID;

    let mut stored = settings();
    for profile in &mut stored.profiles {
        if profile.id == MAIL {
            profile
                .values
                .post_process_api_keys
                .insert("anthropic".to_string(), "test-key-mail".to_string());
        }
    }
    let run =
        |stored: &AppSettings| resolve(stored, Some(OUTLOOK), MAIL, None, false).expect("runs");

    // A provider, asked from this computer without a server.
    assert_eq!(place_for(&run(&stored).settings, None), Place::Here);
    assert_eq!(
        run(&stored)
            .settings
            .active_post_process_provider()
            .map(|p| p.id.clone()),
        Some("anthropic".to_string())
    );

    // A DanyWhere server that hands the profile's provider on.
    stored.server_address = "wss://server.invalid".to_string();
    stored.server_enabled = true;
    stored.server_post_processing = ServerPostProcessing::Forward;
    let offer = PostProcessOffer {
        forwards: vec!["anthropic".to_string(), "openai".to_string()],
        ..Default::default()
    };
    match place_for(&run(&stored).settings, Some(&offer)) {
        Place::Server(JobModel::Forwarded {
            provider, model, ..
        }) => {
            assert_eq!(
                (provider.as_str(), model.as_str()),
                ("anthropic", "claude-mail")
            );
        }
        other => panic!("not handed on: {other:?}"),
    }

    // The local model.
    stored.server_post_processing = ServerPostProcessing::Off;
    for profile in &mut stored.profiles {
        if profile.id == MAIL {
            profile.values.post_process_provider_id = LOCAL_MODEL_PROVIDER_ID.to_string();
        }
    }
    assert_eq!(own_model(&run(&stored).settings), Some(OwnModel::Local));
    assert_eq!(own_model(&stored), None);
}

/// Where mail's workflow was changed on the page, what goes along is what a
/// dictation into the application would take along: its exit's word, else
/// the workflow's own default.
#[test]
fn what_goes_along_follows_that_profile_s_workflow() {
    use crate::append_text::KeyPlatform;
    use crate::workflow::edit::Edit;
    use crate::workflow::{Origin, PiecesOverride, RuleOverride, Workflow};
    let context = |along| PiecesOverride {
        context: Some(RuleOverride {
            along: Some(along),
            ..RuleOverride::default()
        }),
        ..PiecesOverride::default()
    };
    let mut held = settings();
    held.default_values = Some(ProfileValues::from_settings(&held));
    crate::workflow::stored::settle(&mut held, KeyPlatform::current(), None);
    let mail = |settings: &AppSettings| {
        let values = crate::profiles::values_of(settings, MAIL).expect("mail");
        crate::workflow::stored::followed(settings, values)
    };
    let change = |edit: Edit| {
        let mut changed = held.clone();
        crate::workflow::stored::edit_layer(&mut changed, MAIL, &edit, KeyPlatform::current())
            .expect("the page takes the change");
        crate::workflow::stored::settle(&mut changed, KeyPlatform::current(), None);
        changed
    };
    let run = |settings: &AppSettings, spoken| {
        resolve(
            settings,
            Some(OUTLOOK),
            MAIL,
            Some(&recorded(PLAIN_ID)),
            spoken,
        )
        .expect("runs")
    };
    for spoken in [false, true] {
        // As the lists make it: no earlier dictations, the pieces go.
        assert!(!run(&held, spoken).with_context(true));
        assert!(run(&held, spoken).sends_pieces());
        // The workflow's own defaults.
        let changed = change(Edit::Several {
            edits: vec![
                Edit::SetEarlierDictations { value: true },
                Edit::SetDefaultPieces {
                    pieces: context(false),
                },
            ],
        });
        assert!(run(&changed, spoken).with_context(false));
        assert!(!run(&changed, spoken).sends_pieces());
        // The exit's own word.
        let values = mail(&held);
        let made = crate::workflow::from_lists(
            &values,
            held.hold_threshold_ms,
            KeyPlatform::current(),
            held.keyboard_implementation,
        );
        let workflow = Workflow::from_json(values.workflow.as_ref().unwrap()).unwrap();
        let plain = Origin::Ends(EndChoice::Key(PLAIN_ID.to_string()));
        let changed = change(Edit::Several {
            edits: workflow
                .exits
                .iter()
                .filter(|exit| made.origins.get(&exit.id) == Some(&plain))
                .map(|exit| Edit::SetPieces {
                    exit: exit.id.clone(),
                    pieces: Some(context(false)),
                })
                .collect(),
        });
        assert!(!run(&changed, spoken).sends_pieces());
    }
}

/// Where F9 out of two states ends a text and a spoken instruction alike, an
/// entry's job takes the prompt of the one its dictation took.
mod of_the_transition_taken {
    use super::*;
    use crate::dictation_snapshot::build_followed_spoken;
    use crate::workflow::edit::Edit;
    use crate::workflow::stored::taken::testing::{
        edited, exit, followed, states, two_states, END,
    };
    use crate::workflow::{Action, On};

    /// Outlook's profile follows the defaults' workflow, where F9 out of the
    /// first state post-processes with `prompt`.
    fn stored(prompt: &str) -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.post_process_mode = PostProcessMode::WithInstructionKey;
        settings.post_process_prompts.extend(library());
        ensure_profiles(&mut settings);
        let mut settings = with_prompt(&two_states(settings, true), prompt);
        settings.profile_auto_by_app = true;
        let mut mail = profile_for_test(&settings, MAIL, "Mail", |_| {});
        mail.apps = vec![OUTLOOK.to_string()];
        settings.profiles.push(mail);
        settings
    }

    /// `settings` where F9 out of the first state names `prompt`.
    fn with_prompt(settings: &AppSettings, prompt: &str) -> AppSettings {
        let (first, _) = states(settings);
        let mut taken = exit(settings, first, On::Press, "f9");
        for step in &mut taken.steps {
            if step.action == Action::PostProcessWithInstruction {
                step.prompt_id = Some(prompt.to_string());
            }
        }
        let (exit, steps) = (taken.id, taken.steps);
        edited(settings, vec![Edit::SetStepsOfEnd { exit, steps }])
    }

    /// The end History keeps of a dictation F9 ended out of the first state,
    /// after a spoken instruction.
    fn kept(settings: &AppSettings) -> RecordedEnd {
        let (first, _) = states(settings);
        let taken = exit(settings, first, On::Press, "f9");
        let inputs = SnapshotInputs {
            stored: settings,
            own_profile: None,
            end: &EndChoice::Key(END.to_string()),
            binding_id: "start_key:start",
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &NoCollection,
            recording_began_ms: 0,
        };
        let snapshot =
            build_followed_spoken(inputs, Some(&followed(settings)), true, Some(&taken.id));
        snapshot.with_spoken_instruction(false).recorded_end()
    }

    /// The prompt the job goes with for `recorded` with what is stored now.
    fn prompt(stored: &AppSettings, recorded: &RecordedEnd) -> String {
        let run = resolve(stored, Some(OUTLOOK), MAIL, Some(recorded), true).expect("runs");
        run.end.expect("the end is there").prompt_id
    }

    #[test]
    fn a_job_goes_with_the_prompt_of_the_transition_the_dictation_took() {
        let stored = stored(FORMAL);
        assert_eq!(prompt(&stored, &kept(&stored)), FORMAL);
    }

    /// An entry from before doesn't say it: its end alone does, by which the
    /// second state's F9 is read, which asks nobody and names no prompt.
    #[test]
    fn an_entry_from_before_goes_by_its_end() {
        let stored = stored(FORMAL);
        let before =
            format!(r#"{{"id":"{END}","name":"","shortcut":"f9","prompt_id":"{FORMAL}"}}"#);
        let before: RecordedEnd = serde_json::from_str(&before).expect("it reads");
        let now = kept(&stored);
        assert_eq!(before.ended_through, None);
        assert_eq!(
            RecordedEnd {
                ended_through: None,
                ..now
            },
            before
        );
        assert_eq!(prompt(&stored, &before), "");
    }

    #[test]
    fn an_entry_whose_transition_does_something_else_now_goes_by_its_end() {
        let kept = kept(&stored(FORMAL));
        assert_eq!(prompt(&stored(ENGLISH), &kept), "");
    }

    /// What History keeps of it: read as it was written, and nothing of what
    /// the transition types.
    #[test]
    fn the_entry_keeps_the_transition_without_its_texts() {
        let stored = stored(FORMAL);
        let kept = kept(&stored);
        let json = serde_json::to_value(&kept).expect("as JSON");
        let taken = json["ended_through"].as_str().expect("the transition");
        assert_eq!(taken.len(), 64);
        assert!(taken.chars().all(|c| c.is_ascii_hexdigit()), "{taken}");
        assert_eq!(serde_json::from_value::<RecordedEnd>(json).unwrap(), kept);
    }
}
