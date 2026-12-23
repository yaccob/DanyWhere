//! DanyWhere: the workflow's own defaults (the page "Workflow", "Defaults":
//! whether earlier dictations, the collected text and the collected context
//! go along, and what becomes of the two afterwards), each seen in the
//! request a language model gets or in what the collection holds after the
//! dictation, on every layer: as the factory has it, changed in the
//! defaults with a profile that follows them, and in a profile with a
//! workflow of its own that says otherwise than the defaults.

use super::super::changed_workflow::{
    as_held, changed_with, context, edited, exit_context, factory_keys, in_mode,
};
use super::super::collected_context_flow::with_boxes;
use super::piece_rules_flow::{where_is, Left};
use super::*;
use danywhere_core::profiles::{profile_for_test, values_of};
use danywhere_core::settings::PostProcessMode;
use danywhere_core::workflow::edit::Edit;
use danywhere_core::workflow::{After, PiecesOverride, RuleOverride};

/// The profile beside the defaults.
const MAIL_PROFILE: &str = "profile_1795300000001";

/// What was dictated before in the same window, and what the provider
/// answered to it.
const EARLIER: &str = "the first one";
const EARLIER_REPLY: &str = r#"{"choices":[{"message":{"content":"the first one"}}]}"#;

/// The factory's keys with a profile that follows the defaults. No exit says
/// itself what goes along: macOS's factory ends send earlier dictations by
/// their own box, which goes before the workflow's default.
fn with_profile(url: &str) -> AppSettings {
    let mut settings = as_held(with_boxes(
        factory_keys(url, PostProcessMode::Always),
        false,
        true,
    ));
    let profile = profile_for_test(&settings, MAIL_PROFILE, "Mail", |_| {});
    settings.profiles.push(profile);
    as_held(settings)
}

/// `edit` in a workflow that says more than the lists beside it (a hold
/// time of its own), so a profile holds it as its own whatever `edit` says.
fn own(edit: Edit) -> Edit {
    Edit::Several {
        edits: vec![Edit::SetHoldMs { ms: 730 }, edit],
    }
}

/// What a dictation did.
struct Did {
    /// The request that went out last, its messages as one text.
    request: String,
    text: Left,
    context: Left,
}

/// Dictates in the layer `layer` of `settings`, ended as `end`, with one
/// text piece and one context piece collected, after another dictation in
/// the same window.
fn dictated_as(url_settings: impl Fn(&str) -> AppSettings, layer: &str, end: &EndChoice) -> Did {
    let (url, requests) = llm_server(vec![("200 OK", EARLIER_REPLY), ("200 OK", REPLY)]);
    let stored = url_settings(&url);
    let snapshot = |collection: &dyn danywhere_core::context_collection::CollectedPieces| {
        build(SnapshotInputs {
            recording_began_ms: BEGAN,
            stored: &stored,
            own_profile: (layer != stored.active_profile_id).then(|| {
                danywhere_core::app_profiles::DictationProfile {
                    id: layer.to_string(),
                    values: values_of(&stored, layer).expect("the layer"),
                }
            }),
            end,
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: collection,
        })
    };
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(
        dir.path(),
        &[
            (PARAGRAPH, Role::Text, BEGAN - 5_000),
            (CONTEXT_MAIL, Role::Context, BEGAN - 4_000),
        ],
    );
    let ports = FakePorts::new(Script {
        transcription: Ok(EARLIER.to_string()),
        window: Some(notes_window().into()),
        ..Script::default()
    })
    .with_collection(collection.clone());
    finish(
        &ports,
        snapshot(&danywhere_core::context_collection::NoCollection),
    );
    ports.set_script(Script {
        window: Some(notes_window().into()),
        ..Script::default()
    });
    finish(&ports, snapshot(collection.as_ref()));
    let request = requests.try_iter().last().expect("a request");
    Did {
        request: messages_of(&request),
        text: where_is(&collection, PARAGRAPH, Role::Text),
        context: where_is(&collection, CONTEXT_MAIL, Role::Context),
    }
}

/// [`dictated_as`] ended with the first end shortcut.
fn dictated(settings: impl Fn(&str) -> AppSettings, layer: &str) -> Did {
    let first = factory_keys("", PostProcessMode::Always).end_keys[0]
        .id
        .clone();
    dictated_as(settings, layer, &EndChoice::Key(first))
}

/// Runs `check` on a dictation of every layer, with whether the change
/// `edit` of a default is in force there (else the factory's rule, `back`,
/// is): nothing set; the defaults changed, with a profile that follows
/// them; a profile with a workflow of its own, which says otherwise than
/// the defaults, either way round.
fn on_every_layer(edit: &Edit, back: &Edit, check: impl Fn(&Did, bool, &str)) {
    let defaults = |url: &str| edited(with_profile(url), DEFAULT_PROFILE_ID, edit.clone());
    let profile = |url: &str| edited(with_profile(url), MAIL_PROFILE, own(edit.clone()));
    let otherwise = |url: &str| edited(defaults(url), MAIL_PROFILE, own(back.clone()));
    type Settings<'a> = &'a dyn Fn(&str) -> AppSettings;
    let cases: [(&str, Settings, &str, bool); 8] = [
        ("factory", &with_profile, DEFAULT_PROFILE_ID, false),
        (
            "factory, in the profile",
            &with_profile,
            MAIL_PROFILE,
            false,
        ),
        ("defaults changed", &defaults, DEFAULT_PROFILE_ID, true),
        (
            "defaults changed, the profile follows",
            &defaults,
            MAIL_PROFILE,
            true,
        ),
        ("the profile's own", &profile, MAIL_PROFILE, true),
        (
            "beside the profile's own",
            &profile,
            DEFAULT_PROFILE_ID,
            false,
        ),
        (
            "the profile's own as the factory",
            &otherwise,
            MAIL_PROFILE,
            false,
        ),
        (
            "beside the profile's as the factory",
            &otherwise,
            DEFAULT_PROFILE_ID,
            true,
        ),
    ];
    for (name, settings, layer, applies) in cases {
        check(&dictated(settings, layer), applies, name);
    }
}

fn pieces(text: Option<RuleOverride>, context: Option<RuleOverride>) -> Edit {
    Edit::SetDefaultPieces {
        pieces: PiecesOverride {
            text,
            context,
            ..PiecesOverride::default()
        },
    }
}

fn factory_pieces() -> Edit {
    Edit::SetDefaultPieces {
        pieces: PiecesOverride::factory(),
    }
}

fn along(along: bool) -> Option<RuleOverride> {
    Some(RuleOverride {
        along: Some(along),
        ..RuleOverride::default()
    })
}

fn after(after: After) -> Option<RuleOverride> {
    Some(RuleOverride {
        after: Some(after),
        ..RuleOverride::default()
    })
}

#[test]
fn earlier_dictations_go_along_as_the_workflow_s_default_says() {
    on_every_layer(
        &Edit::SetEarlierDictations { value: true },
        &Edit::SetEarlierDictations { value: false },
        |did, applies, name| {
            assert_eq!(did.request.contains(EARLIER), applies, "{name}");
        },
    );
}

#[test]
fn the_collected_text_goes_along_as_the_workflow_s_default_says() {
    on_every_layer(
        &pieces(along(false), None),
        &factory_pieces(),
        |did, applies, name| {
            assert_eq!(did.request.contains(PARAGRAPH), !applies, "{name}");
            // Left behind, it stays new.
            let left = if applies { Left::New } else { Left::Disabled };
            assert_eq!(did.text, left, "{name}");
            assert!(did.request.contains(CONTEXT_MAIL), "{name}");
        },
    );
}

#[test]
fn the_collected_text_is_afterwards_as_the_workflow_s_default_says() {
    for (then, left) in [(After::Removed, Left::Gone), (After::Kept, Left::New)] {
        on_every_layer(
            &pieces(after(then), None),
            &factory_pieces(),
            |did, applies, name| {
                assert!(did.request.contains(PARAGRAPH), "{name}");
                let left = if applies { left } else { Left::Disabled };
                assert_eq!(did.text, left, "{name}");
            },
        );
    }
}

#[test]
fn the_context_goes_along_as_the_workflow_s_default_says() {
    on_every_layer(
        &pieces(None, along(false)),
        &factory_pieces(),
        |did, applies, name| {
            assert_eq!(did.request.contains(CONTEXT_MAIL), !applies, "{name}");
            assert_eq!(did.context, Left::New, "{name}");
            assert!(did.request.contains(PARAGRAPH), "{name}");
        },
    );
}

#[test]
fn the_context_is_afterwards_as_the_workflow_s_default_says() {
    for (then, left) in [
        (After::Removed, Left::Gone),
        (After::Disabled, Left::Disabled),
    ] {
        on_every_layer(
            &pieces(None, after(then)),
            &factory_pieces(),
            |did, applies, name| {
                assert!(did.request.contains(CONTEXT_MAIL), "{name}");
                let left = if applies { left } else { Left::New };
                assert_eq!(did.context, left, "{name}");
            },
        );
    }
}

/// Every way a dictation ends in a profile with the factory's keys.
fn every_way() -> Vec<(&'static str, EndChoice)> {
    let settings = factory_keys("", PostProcessMode::Always);
    let values = ProfileValues::from_settings(&settings);
    let command = |post_process| {
        danywhere_core::start_keys::remote_toggle(&values, post_process)
            .expect("a command")
            .1
    };
    vec![
        (
            "an end shortcut",
            EndChoice::Key(settings.end_keys[0].id.clone()),
        ),
        (
            "a hold shortcut",
            EndChoice::Held(settings.hold_keys[0].id.clone()),
        ),
        (
            "a copy or a service, as the start shortcut again",
            EndChoice::Start(settings.start_keys[0].id.clone()).by_no_key(),
        ),
        (
            "an instruction shortcut",
            EndChoice::Instruction(settings.instruction_keys[0].id.clone()),
        ),
        // Also the instruction field's dictation in History.
        ("the command from outside", command(false)),
        ("the command with post-processing", command(true)),
        ("the overlay's button", EndChoice::InsertOnly),
    ]
}

#[test]
fn the_defaults_hold_however_the_dictation_ends() {
    for (name, end) in every_way() {
        let nothing_along = |url: &str| {
            edited(
                with_profile(url),
                DEFAULT_PROFILE_ID,
                pieces(along(false), along(false)),
            )
        };
        let did = dictated_as(nothing_along, MAIL_PROFILE, &end);
        assert!(!did.request.contains(CONTEXT_MAIL), "{name}");
        assert!(!did.request.contains(PARAGRAPH), "{name}");
        assert!(!did.request.contains(EARLIER), "{name}");
        let earlier = |url: &str| {
            edited(
                with_profile(url),
                DEFAULT_PROFILE_ID,
                Edit::SetEarlierDictations { value: true },
            )
        };
        let did = dictated_as(earlier, MAIL_PROFILE, &end);
        assert!(did.request.contains(EARLIER), "{name}");
        // And with the workflow the lists make as ever.
        let did = dictated_as(with_profile, MAIL_PROFILE, &end);
        assert!(did.request.contains(CONTEXT_MAIL), "{name}");
        assert!(did.request.contains(PARAGRAPH), "{name}");
        assert!(!did.request.contains(EARLIER), "{name}");
    }
}

#[test]
fn an_exit_that_says_so_itself_goes_before_the_default() {
    for goes in [true, false] {
        // The exits say one thing, the defaults the other.
        let did = dictated(
            |url| {
                changed_with(
                    factory_keys(url, PostProcessMode::Always),
                    vec![Edit::SetDefaultPieces {
                        pieces: context(!goes),
                    }],
                    |exit| exit_context(exit, goes),
                )
            },
            DEFAULT_PROFILE_ID,
        );
        assert_eq!(did.request.contains(CONTEXT_MAIL), goes);
        let did = dictated(
            |url| {
                changed_with(
                    factory_keys(url, PostProcessMode::Always),
                    vec![Edit::SetEarlierDictations { value: !goes }],
                    |exit| {
                        let mut steps = exit.steps.clone();
                        for step in &mut steps {
                            if super::super::changed_workflow::post_processes(step) {
                                step.earlier_dictations = Some(goes);
                            }
                        }
                        Some(Edit::SetSteps {
                            exit: exit.id.clone(),
                            steps,
                        })
                    },
                )
            },
            DEFAULT_PROFILE_ID,
        );
        assert_eq!(did.request.contains(EARLIER), goes);
    }
}

/// The box of an end shortcut that keeps the context back is what the lists
/// make of its exit; once the page set that exit back to "Default", the
/// default counts, as the page shows it.
#[test]
fn an_exit_set_back_to_the_default_follows_the_default() {
    for goes in [true, false] {
        let did = dictated_as(
            |url| {
                let mut settings = in_mode(url, PostProcessMode::Always);
                for end in &mut settings.end_keys {
                    end.send_collected_context = false;
                }
                changed_with(
                    settings,
                    vec![Edit::SetDefaultPieces {
                        pieces: context(goes),
                    }],
                    |exit| {
                        exit.pieces.is_some().then(|| Edit::SetPieces {
                            exit: exit.id.clone(),
                            pieces: None,
                        })
                    },
                )
            },
            DEFAULT_PROFILE_ID,
            &EndChoice::Key(PLAIN.to_string()),
        );
        assert_eq!(did.request.contains(CONTEXT_MAIL), goes);
    }
}
