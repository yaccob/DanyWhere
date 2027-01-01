//! Which end of a profile an entry's is: one drawn in the diagram the one on the
//! key the dictation ended by, or that does what its own did, whatever its number,
//! also where the profile follows the defaults' workflow; one of the lists the one
//! with its id.

use super::*;
use crate::append_text::KeyPlatform;
use crate::dictation_record::DictationRecord;
use crate::history_versions::{test_entry, StepProfile};
use crate::workflow::edit::{Edit, Target};
use crate::workflow::stored::{edit_layer, settle, TakenExit};
use crate::workflow::{Action, On, Step, Workflow, REST};
use serde_json::json;

/// The key of the dictation, and another one.
const HERE: &str = "ctrl+f9";
const ELSEWHERE: &str = "ctrl+f10";
/// A provider no profile asks, and its time limit at the step that names it.
const OWN: &str = "groq";
const OWN_SECS: u64 = 77;

/// [`settings`], in which "Chat" has Notes and follows the defaults' workflow.
fn undrawn() -> AppSettings {
    let mut settings = settings();
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    let chat = settings.profiles.iter_mut().find(|one| one.id == CHAT);
    chat.expect("Chat").apps = vec![NOTES.to_string()];
    settle(&mut settings, KeyPlatform::current(), None);
    let chat = values_of(&settings, CHAT).expect("Chat");
    assert_eq!(chat.workflow, None, "it follows the defaults");
    settings
}

fn change(settings: &mut AppSettings, layer: &str, edit: &Edit) {
    let platform = KeyPlatform::current();
    edit_layer(settings, layer, edit, platform).expect("the page takes it");
    settle(settings, platform, None);
}

fn exits(settings: &AppSettings, layer: &str) -> Vec<crate::workflow::Exit> {
    let values = followed(settings, values_of(settings, layer).expect("a profile"));
    let workflow = Workflow::from_json(&values.workflow.expect("a workflow"));
    workflow.expect("it reads").exits
}

/// The post-processing with `prompt` and earlier dictations, by [`OWN`].
fn asks(prompt: &str) -> Step {
    let named = [
        ("post_process_provider_id", json!(OWN)),
        ("post_process_timeout_secs", json!(OWN_SECS)),
    ];
    Step {
        prompt_id: Some(prompt.to_string()),
        earlier_dictations: Some(true),
        values: named.map(|(name, value)| (name.to_string(), value)).into(),
        ..Step::of(Action::PostProcess)
    }
}

/// Holding `key` in `layer` records, and letting go of it is an end drawn there that
/// [`asks`] with `prompt`; the id History keeps of it.
fn draw(settings: &mut AppSettings, layer: &str, key: &str, prompt: &str) -> String {
    let add = |from, on, to, steps| Edit::AddExit {
        from,
        on,
        keys: Some(key.to_string()),
        ms: None,
        to,
        steps,
        like: None,
    };
    let (rest, records) = (Target::Circle(REST), Target::New(0));
    let start = vec![Step::of(Action::StartRecording)];
    let mut ends = [
        Action::StopRecording,
        Action::Recognize,
        Action::History,
        Action::Insert,
    ]
    .map(Step::of)
    .to_vec();
    ends.insert(2, asks(prompt));
    let edits = vec![
        add(rest, On::Press, records, start),
        add(records, On::Release, rest, ends),
    ];
    change(settings, layer, &Edit::Several { edits });
    let mut exits = exits(settings, layer).into_iter();
    let end = exits.find(|exit| exit.on == On::Release && exit.keys.as_deref() == Some(key));
    format!("box:{}", end.expect("the end").id)
}

/// What History keeps of a dictation with `layer` that ended through `end` as `keys`
/// went up.
fn dictated(settings: &AppSettings, layer: &str, end: &EndChoice, keys: &str) -> RecordedEnd {
    let snapshot = build(SnapshotInputs {
        recording_began_ms: 0,
        stored: settings,
        own_profile: Some(DictationProfile {
            id: layer.to_string(),
            values: values_of(settings, layer).expect("a profile"),
        }),
        end,
        binding_id: "start_key:start",
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &NoCollection,
    });
    snapshot.ended_by(keys, Default::default()).recorded_end()
}

/// The entry of a dictation in the defaults that ended by an end drawn there on
/// [`HERE`] with the prompt [`FORMAL`], and that end's id.
fn formal() -> (RecordedEnd, String) {
    let mut then = undrawn();
    let id = draw(&mut then, DEFAULT_PROFILE_ID, HERE, FORMAL);
    let end = EndChoice::OfBox(id["box:".len()..].to_string());
    let mut kept = dictated(&then, DEFAULT_PROFILE_ID, &end, HERE);
    assert_eq!((&kept.id, &*kept.prompt_id), (&id, FORMAL));
    let drawn = values_of(&then, DEFAULT_PROFILE_ID).expect("the defaults");
    let drawn = Workflow::from_json(&drawn.workflow.expect("a workflow")).expect("it reads");
    kept.ended_through = TakenExit::in_workflow(&drawn, &id["box:".len()..]);
    assert!(kept.ended_through.is_some());
    (kept, id)
}

/// The prompt the wand's item for `app`'s profile `layer` goes with, and whether
/// earlier dictations go along.
fn wand(now: &AppSettings, app: &str, layer: &str, kept: &RecordedEnd) -> (String, bool) {
    let run = resolve(now, Some(app), layer, Some(kept), false).expect("runs");
    let library = &now.post_process_prompts;
    let prompt = run.request_instruction(Some(kept), library, "hallo", None);
    (prompt.unwrap_or_default(), run.with_context(false))
}

const AS_FORMAL: &str = "Write it as a formal mail.";
const IN_ENGLISH: &str = "Translate into English.";

/// The end is drawn in the defaults, which "Chat" follows without a copy of it: what
/// is drawn there now counts, not what the entry kept.
#[test]
fn a_profile_that_follows_the_defaults_has_the_end_drawn_there() {
    let (kept, id) = formal();
    let mut now = undrawn();
    assert_eq!(draw(&mut now, DEFAULT_PROFILE_ID, HERE, ENGLISH), id);
    let found = wand(&now, NOTES, CHAT, &kept);
    assert_eq!(found, (IN_ENGLISH.to_string(), true));
}

#[test]
fn another_end_drawn_in_the_profile_counts_only_on_the_entry_s_key() {
    let (kept, id) = formal();
    for (key, expected) in [
        (HERE, (IN_ENGLISH.to_string(), true)),
        // None of this profile's: the entry's own applies.
        (ELSEWHERE, (AS_FORMAL.to_string(), false)),
    ] {
        let mut now = undrawn();
        assert_eq!(draw(&mut now, MAIL, key, ENGLISH), id, "the same number");
        assert_eq!(wand(&now, OUTLOOK, MAIL, &kept), expected, "{key}");
    }
}

/// The same where the profile follows the defaults and the number is another key's
/// there.
#[test]
fn an_end_on_another_key_in_the_defaults_is_none_of_a_profile_that_follows_them() {
    let (kept, id) = formal();
    let mut now = undrawn();
    assert_eq!(draw(&mut now, DEFAULT_PROFILE_ID, ELSEWHERE, ENGLISH), id);
    let found = wand(&now, NOTES, CHAT, &kept);
    assert_eq!(found, (AS_FORMAL.to_string(), false));
}

/// The provider and its time limit a job asks for an entry dictated with `layer`
/// that keeps `kept`; `None`: the ones it runs with anyway.
fn asked(now: &AppSettings, layer: &str, kept: &RecordedEnd) -> Option<(String, u64)> {
    let mut entry = test_entry(Vec::new());
    entry.dictation = Some(DictationRecord {
        profile: Some(StepProfile {
            id: layer.to_string(),
            name: String::new(),
        }),
        end: Some(kept.clone()),
        ..Default::default()
    });
    let mut run = now.clone();
    let as_its_end = ask_as_its_end(&mut run, now, &entry, None);
    if as_its_end.is_none() {
        assert_eq!(json(&run), json(now), "it stays as it is");
    }
    as_its_end.map(|()| (run.post_process_provider_id, run.post_process_timeout_secs))
}

/// The provider the end names is waited for as long as its step says, also where the
/// profile the entry was dictated with follows the defaults.
#[test]
fn the_provider_an_end_names_comes_with_its_time_limit() {
    let (kept, _) = formal();
    for layer in [DEFAULT_PROFILE_ID, CHAT] {
        let mut now = undrawn();
        draw(&mut now, DEFAULT_PROFILE_ID, HERE, FORMAL);
        let found = asked(&now, layer, &kept);
        assert_eq!(found, Some((OWN.to_string(), OWN_SECS)), "{layer}");
    }
    // On another key it is that end while it does the same; an entry from before
    // doesn't say what its own did, and goes by the key.
    let before = RecordedEnd {
        ended_through: None,
        ..kept.clone()
    };
    for (prompt, same) in [(FORMAL, true), (ENGLISH, false)] {
        let mut now = undrawn();
        draw(&mut now, DEFAULT_PROFILE_ID, ELSEWHERE, prompt);
        for layer in [DEFAULT_PROFILE_ID, CHAT] {
            let found = asked(&now, layer, &kept);
            let expected = same.then(|| (OWN.to_string(), OWN_SECS));
            assert_eq!(found, expected, "{layer}, {prompt}");
            assert_eq!(asked(&now, layer, &before), None, "{layer}, {prompt}");
        }
    }
}

/// The exits on `key` in the defaults.
fn exits_on(settings: &AppSettings, key: &str) -> Vec<crate::workflow::Exit> {
    let mut exits = exits(settings, DEFAULT_PROFILE_ID);
    exits.retain(|exit| exit.keys.as_deref() == Some(key));
    exits
}

/// A hold shortcut of the lists stays the end it is when it is put on another key;
/// one a profile doesn't have names nobody there.
#[test]
fn an_end_of_the_lists_names_its_provider_on_whichever_key() {
    let mut then = undrawn();
    let values = values_of(&then, DEFAULT_PROFILE_ID).expect("the defaults");
    let hold = values.hold_keys.first().expect("a hold shortcut").clone();
    let ends = |exit: &crate::workflow::Exit| {
        let first = exit.steps.first().map(|step| &step.action);
        exit.on == On::Release && first == Some(&Action::StopRecording)
    };
    let held = exits_on(&then, &hold.shortcut);
    let end = held.into_iter().find(ends).expect("its release");
    let (exit, mut steps) = (end.id, end.steps);
    steps.retain(|step| step.action != Action::PostProcess);
    let recognizes = steps
        .iter()
        .position(|step| step.action == Action::Recognize);
    steps.insert(recognizes.expect("it recognizes") + 1, asks(FORMAL));
    let edit = Edit::SetStepsOfEnd { exit, steps };
    change(&mut then, DEFAULT_PROFILE_ID, &edit);
    let put_on = |settings: &mut AppSettings, from: &str, keys: &str| {
        let exits = exits_on(settings, from).into_iter();
        let edit = Edit::ChangeKey {
            exits: exits.map(|exit| exit.id).collect(),
            keys: keys.to_string(),
        };
        change(settings, DEFAULT_PROFILE_ID, &edit);
    };
    put_on(&mut then, &hold.shortcut, HERE);
    let choice = EndChoice::Held(hold.id.clone());
    let kept = dictated(&then, DEFAULT_PROFILE_ID, &choice, HERE);
    let id = format!("hold:{}", hold.id);
    assert_eq!((&*kept.id, &*kept.shortcut), (&*id, HERE));

    let mut now = then.clone();
    put_on(&mut now, HERE, ELSEWHERE);
    for settings in [&then, &now] {
        for layer in [DEFAULT_PROFILE_ID, CHAT] {
            let provider = asked(settings, layer, &kept).map(|(provider, _)| provider);
            let on: Vec<_> = [HERE, ELSEWHERE]
                .into_iter()
                .filter(|key| exits_on(settings, key).iter().any(ends))
                .collect();
            assert_eq!(provider.as_deref(), Some(OWN), "{layer}, on {on:?}");
        }
    }

    let gone = RecordedEnd {
        id: "hold:nowhere".to_string(),
        ..kept
    };
    assert_eq!(asked(&now, DEFAULT_PROFILE_ID, &gone), None);
}
