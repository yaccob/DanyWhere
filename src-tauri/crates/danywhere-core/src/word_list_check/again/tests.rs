use super::*;
use crate::dictation_record::RecordedEnd;
use crate::history_versions::StepProfile;
use crate::profiles::{Profile, DEFAULT_PROFILE_ID};
use crate::word_list_check::testing::check_settings;
use crate::workflow::edit::{Edit, Target};
use crate::workflow::stored::check_names::testing::checking_at;
use crate::workflow::stored::taken::testing::drawn;
use crate::workflow::stored::{change_layer, of_layer, settle, TakenExit};
use crate::workflow::{Action, Exit, On, Step, REST};

const PLAIN: &str = "plain";
/// The other end, which doesn't post-process either unless asked.
const OTHER: &str = "post_process";
const MAIL: &str = "profile_1795300000001";

/// Settings whose switch says `switch`, with a second profile whose own
/// switch says `mail`; the defaults are in use.
fn stored(switch: bool, mail: bool) -> AppSettings {
    let mut settings = crate::end_keys::with_two_ends(check_settings("http://localhost", true));
    settings.word_list_llm_check = switch;
    crate::profiles::ensure_profiles(&mut settings);
    let mut profile = Profile::new(MAIL, "Mail", crate::profiles::default_values(&settings));
    profile.values.word_list_llm_check = mail;
    if mail != switch {
        profile.own.insert("word_list_llm_check".to_string());
    }
    settings.profiles.push(profile);
    settle(
        &mut settings,
        MadeBy::of(&check_settings("", true)).platform,
        None,
    );
    settings
}

/// An entry dictated with profile `profile` through its end `end`.
fn entry(profile: &str, end: &str) -> DictationRecord {
    DictationRecord {
        profile: Some(StepProfile {
            id: profile.to_string(),
            name: String::new(),
        }),
        end: Some(RecordedEnd {
            id: end.to_string(),
            name: String::new(),
            shortcut: String::new(),
            prompt_id: String::new(),
            ended_through: None,
        }),
        ..Default::default()
    }
}

#[test]
fn an_entry_is_checked_as_the_end_it_was_dictated_through() {
    for switch in [false, true] {
        let mut settings = stored(switch, switch);
        checking_at(&mut settings, DEFAULT_PROFILE_ID, &[PLAIN]);
        let again =
            |end: &str| checked_again(&settings, Some(&entry(DEFAULT_PROFILE_ID, end)), false);
        assert!(again(PLAIN), "{switch}");
        assert!(!again(OTHER), "{switch}");
        // An end that is gone checks where every end does.
        assert!(!again("end_gone"), "{switch}");
        let run = settings_again(&settings, Some(&entry(DEFAULT_PROFILE_ID, OTHER)), false);
        assert!(!run.word_list_llm_check);
        // A profile that follows the defaults' workflow follows this too.
        assert!(checked_again(&settings, Some(&entry(MAIL, PLAIN)), false));
        assert!(!checked_again(&settings, Some(&entry(MAIL, OTHER)), false));
    }
}

#[test]
fn an_entry_without_its_end_goes_by_the_switch_while_an_end_checks() {
    for switch in [false, true] {
        let mut settings = stored(switch, switch);
        let old = DictationRecord::default();
        assert_eq!(checked_again(&settings, None, false), switch);
        assert_eq!(checked_again(&settings, Some(&old), false), switch);
        checking_at(&mut settings, DEFAULT_PROFILE_ID, &[PLAIN]);
        assert_eq!(checked_again(&settings, None, false), switch);
        // Every check taken away: nothing goes out any more.
        checking_at(&mut settings, DEFAULT_PROFILE_ID, &[]);
        let ends = [PLAIN, OTHER];
        assert!(!ends.iter().any(|end| checked_again(
            &settings,
            Some(&entry(DEFAULT_PROFILE_ID, end)),
            false
        )));
    }
    // With no check left anywhere.
    let mut settings = stored(false, false);
    checking_at(&mut settings, DEFAULT_PROFILE_ID, &[PLAIN]);
    checking_at(&mut settings, DEFAULT_PROFILE_ID, &[]);
    assert!(!checked_again(&settings, None, false));
}

#[test]
fn an_entry_of_another_profile_is_checked_only_where_both_check() {
    for (here, mail) in [(false, true), (true, false), (true, true), (false, false)] {
        let settings = stored(here, mail);
        assert_eq!(
            checked_again(&settings, Some(&entry(MAIL, PLAIN)), false),
            here && mail,
            "{here} {mail}"
        );
        // One of the profile in use, or of one gone since, as that one's.
        for profile in [DEFAULT_PROFILE_ID, "profile_gone"] {
            assert_eq!(
                checked_again(&settings, Some(&entry(profile, PLAIN)), false),
                here
            );
        }
    }
}

/// Where F9 out of two states ends alike and only one of them checks, the one
/// the dictation took says it.
#[test]
fn an_entry_is_checked_as_the_transition_it_was_dictated_through() {
    use crate::workflow::stored::taken::testing::{edited, exit, states, two_states, END};

    let mut settings = check_settings("http://localhost", true);
    settings.word_list_llm_check = false;
    let settings = two_states(settings, false);
    let (first, second) = states(&settings);
    let mut taken = exit(&settings, second, On::Press, "f9");
    for step in &mut taken.steps {
        if step.action == Action::PostProcessWithInstruction {
            *step = Step::of(Action::CheckNames);
        }
    }
    let (exits, steps) = (taken.id.clone(), taken.steps.clone());
    let settings = edited(&settings, vec![Edit::SetStepsOfEnd { exit: exits, steps }]);
    let through = |from: Option<u32>| {
        let mut entry = entry(DEFAULT_PROFILE_ID, END);
        let taken = from.map(|from| exit(&settings, from, On::Press, "f9").id);
        let workflow = drawn(&settings);
        let end = entry.end.as_mut().expect("its end");
        end.ended_through = taken.and_then(|id| TakenExit::in_workflow(&workflow, &id));
        checked_again(&settings, Some(&entry), true)
    };
    assert!(through(Some(second)));
    assert!(!through(Some(first)));
    // One that doesn't say it goes by its end: by the state that records the
    // instruction alone.
    assert!(through(None));
}

/// `settings` with `edits` made in the defaults' workflow, as the page makes them.
fn changed(settings: &AppSettings, edits: Vec<Edit>) -> AppSettings {
    let mut settings = settings.clone();
    let platform = MadeBy::of(&settings).platform;
    let edit = Edit::Several { edits };
    change_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform).expect("the page takes it");
    settle(&mut settings, platform, None);
    settings.workflow = of_layer(&settings, DEFAULT_PROFILE_ID).cloned();
    settings
}

/// `settings` where `key` held records and letting go of it is an end of its own,
/// without post-processing, which `checks` the names or doesn't.
fn held_on(settings: &AppSettings, key: &str, checks: bool) -> AppSettings {
    let add = |from, on, to, steps: Vec<Action>| Edit::AddExit {
        from,
        on,
        keys: Some(key.to_string()),
        ms: None,
        to,
        steps: steps.into_iter().map(Step::of).collect(),
        like: None,
    };
    let mut ends = vec![
        Action::StopRecording,
        Action::Recognize,
        Action::History,
        Action::Insert,
    ];
    if checks {
        ends.insert(2, Action::CheckNames);
    }
    let (rest, records) = (Target::Circle(REST), Target::New(0));
    let starts = add(rest, On::Press, records, vec![Action::StartRecording]);
    changed(
        settings,
        vec![starts, add(records, On::Release, rest, ends)],
    )
}

/// The boxes of the defaults' workflow on `key`.
fn boxes_on(settings: &AppSettings, key: &str) -> Vec<Exit> {
    let exits = drawn(settings).exits.into_iter();
    exits
        .filter(|exit| exit.keys.as_deref() == Some(key))
        .collect()
}

/// The number of the end letting go of `key` is.
fn end_on(settings: &AppSettings, key: &str) -> String {
    let mut boxes = boxes_on(settings, key).into_iter();
    let end = boxes.find(|exit| exit.on == On::Release);
    end.expect("the end").id
}

/// A box's own end has a number that is given again once it is gone. Another end of
/// that number, on another key, says nothing of a dictation the first one ended: its
/// entry goes by the switch, as that of any end that is gone. The same end put on
/// another key says it still.
#[test]
fn an_entry_isn_t_checked_as_another_end_of_the_number_of_its_own() {
    for checks in [false, true] {
        let settings = held_on(&stored(false, false), "f6", checks);
        let number = end_on(&settings, "f6");
        let mut made = entry(DEFAULT_PROFILE_ID, &format!("box:{number}"));
        let end = made.end.as_mut().expect("its end");
        end.shortcut = "f6".to_string();
        end.ended_through = TakenExit::in_workflow(&drawn(&settings), &number);
        let again = |now: &AppSettings| checked_again(now, Some(&made), false);
        assert_eq!(again(&settings), checks, "nothing changed");

        let boxes = boxes_on(&settings, "f6").into_iter();
        let boxes: Vec<String> = boxes.map(|exit| exit.id).collect();
        let moves = Edit::ChangeKey {
            exits: boxes.clone(),
            keys: "f11".to_string(),
        };
        let moved = changed(&settings, vec![moves]);
        assert_eq!(again(&moved), checks, "on another key");

        let goes = boxes.into_iter().map(|exit| Edit::RemoveExit { exit });
        let gone = changed(&settings, goes.collect());
        assert!(!again(&gone), "gone, it checked: {checks}");
        let anew = held_on(&gone, "f11", !checks);
        assert_eq!(end_on(&anew, "f11"), number, "its number");
        assert!(!again(&anew), "another end, it checked: {checks}");
    }
}
