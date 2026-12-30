//! The workflow's own defaults at a dictation's start and end: whether
//! earlier dictations and the collected pieces go along where an exit says
//! nothing itself, and what becomes of the pieces, are what the workflow the
//! dictation runs with says (`workflow::Defaults`), the one its recording
//! followed from its start on.

use std::sync::Arc;

use super::no_exit_tests::{as_held, factory};
use super::*;
use crate::append_text::KeyPlatform;
use crate::profiles::{profile_for_test, values_of, DEFAULT_PROFILE_ID};
use crate::settings::PostProcessMode;
use crate::workflow::edit::Edit;
use crate::workflow::{Followed, PiecesOverride, RuleOverride};

/// The factory start shortcut as registered (`start_keys`).
const START: &str = "start_key:start";
/// A profile that follows the defaults' workflow.
const FOLLOWS: &str = "profile_1795300000001";

/// No exit says itself what goes along: macOS's factory ends send earlier
/// dictations by their own box, which goes before the workflow's default.
fn with_profile() -> AppSettings {
    let mut settings = factory(PostProcessMode::Always);
    for end in settings
        .end_keys
        .iter_mut()
        .chain(&mut settings.hold_keys)
        .chain(&mut settings.instruction_keys)
    {
        end.send_context = false;
    }
    settings = as_held(settings);
    let profile = profile_for_test(&settings, FOLLOWS, "Mail", |_| {});
    settings.profiles.push(profile);
    as_held(settings)
}

fn edited(settings: &AppSettings, layer: &str, edit: Edit) -> AppSettings {
    let mut settings = settings.clone();
    crate::workflow::stored::edit_layer(&mut settings, layer, &edit, KeyPlatform::current())
        .expect("the page takes the change");
    crate::workflow::stored::settle(&mut settings, KeyPlatform::current(), None);
    settings
}

/// Earlier dictations go along (`earlier`), the text pieces and the context
/// as `pieces` says.
fn defaults(earlier: bool, pieces: bool) -> Edit {
    let along = |along| {
        Some(RuleOverride {
            along: Some(along),
            ..RuleOverride::default()
        })
    };
    Edit::Several {
        edits: vec![
            Edit::SetEarlierDictations { value: earlier },
            Edit::SetDefaultPieces {
                pieces: PiecesOverride {
                    text: along(pieces),
                    context: along(pieces),
                    ..PiecesOverride::default()
                },
            },
        ],
    }
}

/// The dictation in layer `layer` of `stored` that ends with the first end
/// shortcut, after `followed`, the workflow its recording followed.
fn ended(stored: &AppSettings, layer: &str, followed: Option<&Followed>) -> DictationSnapshot {
    build_followed(
        SnapshotInputs {
            stored,
            own_profile: (layer != stored.active_profile_id).then(|| {
                crate::app_profiles::DictationProfile {
                    id: layer.to_string(),
                    values: values_of(stored, layer).expect("the layer"),
                }
            }),
            end: &EndChoice::Key(stored.end_keys[0].id.clone()),
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &crate::context_collection::NoCollection,
            recording_began_ms: 0,
        },
        followed,
    )
}

/// The workflow a recording in layer `layer` of `settings` follows now.
fn followed_in(settings: &AppSettings, layer: &str) -> Followed {
    let values = crate::workflow::stored::followed(settings, values_of(settings, layer).unwrap());
    Followed {
        layer: layer.to_string(),
        kept: Arc::new(crate::workflow::make(
            &values,
            settings.hold_threshold_ms,
            KeyPlatform::current(),
            settings.keyboard_implementation,
        )),
        ended: None,
    }
}

/// Earlier dictations, the context and the text go along.
fn goes(snapshot: &DictationSnapshot) -> (bool, bool, bool) {
    (
        snapshot.with_context,
        snapshot.pieces_go(),
        snapshot.text_goes(),
    )
}

#[test]
fn a_running_dictation_keeps_the_defaults_it_began_with() {
    for layer in [DEFAULT_PROFILE_ID, FOLLOWS] {
        for began_with in [false, true] {
            let before = edited(
                &with_profile(),
                DEFAULT_PROFILE_ID,
                defaults(began_with, began_with),
            );
            let followed = followed_in(&before, layer);
            // Changed the other way while it records.
            let now = edited(
                &before,
                DEFAULT_PROFILE_ID,
                defaults(!began_with, !began_with),
            );
            let expected = (began_with, began_with, began_with);
            assert_eq!(goes(&ended(&now, layer, Some(&followed))), expected);
            // The next one takes what holds now, and so does one whose
            // recording followed another layer's workflow.
            let expected = (!began_with, !began_with, !began_with);
            assert_eq!(goes(&ended(&now, layer, None)), expected);
            let other = Followed {
                layer: "profile_1795300000009".to_string(),
                ..followed
            };
            assert_eq!(goes(&ended(&now, layer, Some(&other))), expected);
        }
    }
}

/// Changed while a recording runs that began with the workflow the lists
/// make: the factory's defaults hold until its end.
#[test]
fn a_dictation_begun_with_the_lists_workflow_keeps_the_factory_s_defaults() {
    let before = with_profile();
    let followed = followed_in(&before, DEFAULT_PROFILE_ID);
    let now = edited(&before, DEFAULT_PROFILE_ID, defaults(true, false));
    assert_eq!(
        goes(&ended(&now, DEFAULT_PROFILE_ID, Some(&followed))),
        (false, true, true)
    );
}

/// What the overlay shows before the end is what the end does: at the
/// start, once the key counts as tapped, and at the instruction's key.
#[test]
fn the_overlay_s_signs_follow_the_defaults_too() {
    use crate::dictation_flow::instruction::{
        goes_from_rest, sends_collected_at_the_cut, sends_context_at_the_cut,
    };
    use crate::dictation_start::{plan_start, plan_tapped};
    for (earlier, pieces) in [(true, false), (false, true)] {
        let stored = edited(
            &with_profile(),
            DEFAULT_PROFILE_ID,
            defaults(earlier, pieces),
        );
        for layer in [DEFAULT_PROFILE_ID, FOLLOWS] {
            let values = values_of(&stored, layer).unwrap();
            let settings = crate::app_profiles::with_values(&stored, Some(&values));
            let values = ProfileValues::from_settings(&settings);
            let hold = crate::start_keys::hold_binding_id(&stored.hold_keys[0].id);
            for binding in [START, hold.as_str()] {
                let plan = plan_start(&settings, &values, binding, false);
                assert_eq!(
                    (plan.sends_context, plan.sends_collected, plan.text_goes),
                    (earlier, pieces, pieces),
                    "{layer} {binding}"
                );
            }
            let plan = plan_tapped(&settings, &values, START);
            assert_eq!(
                (plan.sends_context, plan.sends_collected, plan.text_goes),
                (earlier, pieces, pieces),
                "{layer}"
            );
            let key = &stored.instruction_keys[0].id;
            assert_eq!(sends_context_at_the_cut(&settings, &values, key), earlier);
            assert_eq!(sends_collected_at_the_cut(&settings, &values, key), pieces);
            let made = followed_in(&stored, layer);
            let at_rest = goes_from_rest(&values, &made.kept.made.workflow.default_pieces());
            assert_eq!((at_rest.text, at_rest.context), (pieces, pieces));
        }
    }
}
