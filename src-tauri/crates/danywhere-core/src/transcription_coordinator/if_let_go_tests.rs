//! What the key that holds the recording would make if it were let go of
//! ([`PhaseBoard::end_if_let_go`]) against what its release then makes: over
//! random sequences of keys while the profile in use changes
//! (`workflow_today_tests.rs`), and with a workflow changed on the page
//! "Workflow", up to the profile the dictation ends in and the one the pill
//! names meanwhile.

use std::sync::Arc;

use super::*;
use crate::app_profiles::{shown_if_it_ended_now, CurrentDictation, OverlayProfile, ProfileMode};
use crate::append_text::KeyPlatform;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::surface::testing::RecordingSurface;
use crate::workflow::edit::{Edit, Target};
use crate::workflow::stored::{edit_layer, settle, Source};
use crate::workflow::{Action, Exit, On, Origin, REST};

const MAC: KeyPlatform = KeyPlatform::Macos;
const LIBRARY: KeyboardImplementation = KeyboardImplementation::HandyKeys;
const MAIL: &str = "com.apple.mail";
const HOLD: Duration = Duration::from_millis(300);
const LONG: Duration = Duration::from_millis(900);

/// The workflow `values` make on macOS with handy-keys.
fn kept(values: &ProfileValues) -> Arc<Kept> {
    let kept = crate::workflow::make(values, 300, MAC, LIBRARY);
    assert!(kept.runs);
    Arc::new(kept)
}

/// The user's keys in the defaults, whose workflow is changed: letting go
/// of ⌃Space held ends as ⌃↩'s hold does, not as its own. Choosing by
/// application: Mail has all of the defaults' hold shortcuts but `without`,
/// and starts on F5.
pub(in crate::transcription_coordinator) fn changed(without: &[&str]) -> AppSettings {
    let facts = crate::settings::SystemFacts {
        platform: Some(MAC),
        ..crate::settings::SystemFacts::default()
    };
    let mut settings = crate::settings::get_default_settings_for(&facts);
    crate::workflow::tests::users_keys::users_keys().apply_to(&mut settings);
    settings.profile_auto_by_app = true;
    settings.keyboard_implementation = LIBRARY;
    settings.hold_threshold_ms = 300;
    crate::profiles::ensure_profiles(&mut settings);
    let mut mail = crate::profiles::profile_for_test(&settings, "mail", "Mail", |values| {
        values
            .hold_keys
            .retain(|hold| !without.contains(&hold.id.as_str()));
        values.start_keys[0].shortcut = "f5".to_string();
    });
    mail.apps = vec![MAIL.to_string()];
    mail.own.insert("post_process_mode".to_string());
    mail.own_entries.insert(
        "hold_keys".to_string(),
        crate::profile_layers::OwnEntries {
            own: Default::default(),
            off: without.iter().map(|id| id.to_string()).collect(),
            gone: Default::default(),
        },
    );
    settings.profiles.push(mail);
    settle(&mut settings, MAC, None);

    let values = ProfileValues::from_settings(&settings);
    let made = kept(&values).made.clone();
    let release_of = |keys: &str| -> Exit {
        made.workflow
            .exits
            .iter()
            .find(|exit| {
                exit.on == On::Release
                    && crate::workflow::complete::testing::rests(&made.workflow.exits, exit.to)
                    && exit.steps.first().map(|step| &step.action) == Some(&Action::StopRecording)
                    && exit
                        .keys
                        .as_deref()
                        .is_some_and(|of| crate::key_sides::identical_press(of, keys))
                    && matches!(
                        made.origins.get(&exit.id),
                        Some(Origin::Ends(EndChoice::Held(_)))
                    )
            })
            .unwrap_or_else(|| panic!("a release of {keys} that ends"))
            .clone()
    };
    let (own, other) = (release_of("ctrl+space"), release_of("ctrl+return"));
    edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::Several {
            edits: vec![
                Edit::RemoveExit {
                    exit: own.id.clone(),
                },
                Edit::AddExit {
                    from: Target::Circle(own.from),
                    on: On::Release,
                    keys: own.keys.clone(),
                    ms: None,
                    to: Target::Circle(REST),
                    steps: other.steps.clone(),
                    like: Some(other.id.clone()),
                },
            ],
        },
        MAC,
    )
    .expect("the change goes in");
    settle(&mut settings, MAC, None);
    let (_, source) =
        crate::workflow::stored::runs(&ProfileValues::from_settings(&settings), 300, MAC, LIBRARY);
    assert_eq!(source, Source::Stored, "the changed workflow runs");
    assert_ne!(
        kept(&ProfileValues::from_settings(&settings)).made.workflow,
        made.workflow
    );
    settings
}

/// The coordinator with ⌃Space held in the defaults' workflow since `t0`,
/// told on `board` as its thread tells it.
fn holding(settings: &AppSettings, board: &PhaseBoard, t0: Instant) -> CoordinatorState {
    let kept = kept(&ProfileValues::from_settings(settings));
    let mut state = CoordinatorState::new();
    state
        .follow
        .offer_in(Some(kept.clone()), Some("default".to_string()), Some(t0));
    let binding_id = kept
        .made
        .workflow
        .exits_from(REST)
        .filter(|exit| exit.keys.as_deref() == Some("ctrl+space"))
        .find_map(|exit| match kept.made.origins.get(&exit.id) {
            Some(Origin::Starts { binding_id }) => Some(binding_id.clone()),
            _ => None,
        })
        .expect("⌃Space starts");
    let press = edge(&kept, &binding_id, true, t0);
    let effect = state.on_input(press, t0).expect("a start");
    state.follow.saw(&effect);
    state.on_start_result(&binding_id, true);
    state.settle_follow();
    board.keep_held(&state);
    state
}

fn edge(kept: &Kept, binding_id: &str, is_pressed: bool, at: Instant) -> InputEvent {
    InputEvent {
        binding_id: binding_id.to_string(),
        hotkey_string: "ctrl+space".to_string(),
        is_pressed,
        hold_threshold: HOLD,
        external: None,
        received_at: at,
        roles: kept.roles.get(binding_id).cloned().unwrap_or_default(),
    }
}

fn keys(kept: Arc<Kept>, layer: &str) -> KeysNow {
    KeysNow {
        workflow: Some(kept),
        layer: Some(layer.to_string()),
        hold_threshold: HOLD,
    }
}

/// ⌃Space let go of at `at`: the end it really makes.
fn let_go(mut state: CoordinatorState, keys: &KeysNow, at: Instant) -> EndChoice {
    state
        .follow
        .offer_in(keys.workflow.clone(), keys.layer.clone(), Some(at));
    let binding_id = state.recording_binding().expect("a recording").to_string();
    let release = edge(keys.workflow.as_ref().unwrap(), &binding_id, false, at);
    let effect = state
        .on_input(release, at)
        .or_else(|| state.on_grace_expired());
    match effect {
        Some(Effect::Stop { end, .. }) => end,
        other => panic!("the release ends the recording: {other:?}"),
    }
}

/// The id of the profile the dictation ends in and the one its pill names
/// right before, `None` for the defaults: ⌃Space held in the profile in
/// use, let go of in Mail.
fn ends_and_names(settings: &AppSettings) -> (Option<String>, Option<OverlayProfile>) {
    let (board, t0) = (PhaseBoard::default(), Instant::now());
    let state = holding(settings, &board, t0);
    // ⌃Space means nothing in Mail, so the keys stay those of the profile
    // it began in (`HeldKey::keys_settings`).
    let held = crate::app_profiles::HeldKey::default();
    let began = ProfileValues::from_settings(settings);
    assert!(held.holds("ctrl+space", began.clone()));
    let in_mail = crate::app_profiles::settings_now(settings, Some(MAIL));
    let keys_now = held.keys_settings(settings, in_mail);
    let keys_now = keys(kept(&ProfileValues::from_settings(&keys_now)), "default");

    let at = t0 + LONG;
    let would = board.end_if_let_go(|| keys_now.clone(), at);
    let named = shown_if_it_ended_now(settings, None, Some(MAIL));

    let end = let_go(state, &keys_now, at);
    let would = would.map(|(end, _)| end);
    assert_eq!(would, Some(end.clone()), "asked before, it said its end");
    let current = CurrentDictation::default();
    crate::app_profiles::settle_at_end(
        settings,
        &current,
        Some(MAIL),
        &RecordingSurface::default(),
        &|_| {},
        &end,
        None,
        false,
    );
    (current.own().map(|own| own.id), named)
}

#[test]
fn with_a_changed_workflow_the_pill_names_the_profile_the_held_key_s_end_goes_to() {
    // Letting go of ⌃Space ends as ⌃↩'s hold, which Mail has: the
    // dictation ends in Mail, although ⌃Space itself means nothing there.
    let settings = changed(&["hold_ctrl_space"]);
    let (ends_in, named) = ends_and_names(&settings);
    assert_eq!(ends_in, Some("mail".to_string()));
    assert_eq!(
        named,
        Some(OverlayProfile {
            name: "Mail".to_string(),
            mode: ProfileMode::Auto,
        })
    );
}

#[test]
fn with_a_changed_workflow_whose_end_means_nothing_in_front_the_pill_names_the_one_in_front() {
    // Mail has neither: it ends as in the profile it began in, for Mail.
    let settings = changed(&["hold_ctrl_space", "hold_ctrl_return"]);
    let (ends_in, named) = ends_and_names(&settings);
    assert_eq!(ends_in, Some("mail".to_string()));
    assert_eq!(named.map(|named| named.name), Some("Mail".to_string()));
}

#[test]
fn a_tap_a_lock_and_no_recording_end_nothing_by_a_release() {
    let settings = changed(&[]);
    let (board, t0) = (PhaseBoard::default(), Instant::now());
    let unasked = || -> KeysNow { panic!("no key holds, so the keys aren't asked") };
    assert_eq!(board.end_if_let_go(unasked, t0), None);

    let state = holding(&settings, &board, t0);
    let now = keys(kept(&ProfileValues::from_settings(&settings)), "default");
    // Let go of before the hold time it would be a tap.
    let early = t0 + Duration::from_millis(100);
    assert_eq!(board.end_if_let_go(|| now.clone(), early), None);
    assert!(board.end_if_let_go(|| now.clone(), t0 + LONG).is_some());
    // Asking let go of nothing.
    assert!(board.end_if_let_go(|| now.clone(), t0 + LONG).is_some());

    let mut state = state;
    state.hold.as_mut().expect("held").locked = true;
    board.keep_held(&state);
    assert_eq!(board.end_if_let_go(unasked, t0 + LONG), None, "locked");
    state.on_cancel();
    board.keep_held(&state);
    assert_eq!(board.end_if_let_go(unasked, t0 + LONG), None, "cancelled");
}
