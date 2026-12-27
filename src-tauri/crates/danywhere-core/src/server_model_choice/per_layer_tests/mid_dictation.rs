//! The server lets the person in while a dictation runs that goes into
//! another profile: the person's own choice stays theirs, in that dictation
//! and after it.

use super::*;
use crate::app_profiles::{choose_at_end, choose_at_start};
use crate::tray_state::TrayIconState;

const MAIL: &str = "org.example.mail";
const EDITOR: &str = "org.example.editor";

/// Waiting to be let in, with a choice of the person's in Work, which is for
/// the mail application; the defaults, in use, are nobody's choice.
fn with_work_for_mail() -> FakeApp {
    let app = waiting();
    choose(&app, WORK, ALSO_HERE);
    change(&app, |s| {
        s.profile_auto_by_app = true;
        let work = s.profiles.iter_mut().find(|p| p.id == WORK);
        work.expect("Work").apps = vec![MAIL.to_string()];
        Ok(())
    });
    app
}

/// The model of a dictation that starts in `start` and ends in `end`, the
/// link opening once it runs; and whether it is transcribed with other
/// values than it started with.
fn dictated(app: &FakeApp, start: &str, end: &str) -> (String, bool) {
    app.surface.set_phase(TrayIconState::Recording);
    let own = choose_at_start(&app.settings(), Some(start)).own;
    link_opens(app);
    let settings = app.settings();
    let change = choose_at_end(&settings, own.as_ref(), Some(end));
    let differs = change.as_ref().is_some_and(|c| c.transcription_differs);
    let own = change.map_or(own, |change| change.own);
    app.surface.set_phase(TrayIconState::Idle);
    let model = own.map_or(settings.selected_model, |own| own.values.selected_model);
    (model, differs)
}

#[test]
fn a_dictation_that_moves_into_a_profile_with_a_choice_takes_it() {
    let app = with_work_for_mail();
    let (model, differs) = dictated(&app, EDITOR, MAIL);
    assert_eq!(model, app_id(ALSO_HERE));
    assert!(
        differs,
        "what was decoded with the defaults' model is not used"
    );
    dictates_with(&app, WORK, ALSO_HERE);
    dictates_with(&app, DEFAULTS, SERVER);
    use_each(&app);
    dictates_with(&app, WORK, ALSO_HERE);
}

#[test]
fn a_dictation_in_a_profile_with_a_choice_stays_with_it_when_the_server_lets_in() {
    let app = with_work_for_mail();
    assert_eq!(dictated(&app, MAIL, MAIL).0, app_id(ALSO_HERE));
    // Out of it, it is the defaults', which nobody chose a model for.
    let app = with_work_for_mail();
    assert_eq!(dictated(&app, MAIL, EDITOR).0, app_id(SERVER));
    use_each(&app);
    dictates_with(&app, WORK, ALSO_HERE);
}

/// By hand the profile in use changes only after the dictation: the refused
/// switch moves no choice into another layer.
#[test]
fn a_switch_by_hand_during_a_dictation_takes_no_choice_along() {
    for choice_during_it in [false, true] {
        let app = with_work_for_mail();
        app.surface.set_phase(TrayIconState::Recording);
        profiles::switch_stored(&app, WORK).expect_err("a dictation runs");
        if choice_during_it {
            choose(&app, DEFAULTS, HERE);
        }
        link_opens(&app);
        let defaults = if choice_during_it { HERE } else { SERVER };
        dictates_with(&app, DEFAULTS, defaults);
        app.surface.set_phase(TrayIconState::Idle);
        profiles::switch_stored(&app, WORK).expect("no dictation runs");
        link_opens(&app);
        dictates_with(&app, WORK, ALSO_HERE);
        dictates_with(&app, DEFAULTS, defaults);
        assert!(!app.settings().server_model_switch_due);
    }
}
