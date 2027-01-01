//! Whom History asks for a dictation whose end names a provider of its own, once
//! something about that end changed: the one its end names today where there is
//! one still, on whatever key, else the profile's. Each change against each kind
//! of end, as one table.

use super::*;
use crate::append_text::KeyPlatform;
use crate::dictation_record::DictationRecord;
use crate::dictation_snapshot::{build_followed_spoken, DictationSnapshot};
use crate::history_versions::{test_entry, test_version, VersionAuthor};
use crate::profile_layers::{set_value, Scope};
use crate::profile_redo::testing::{FakeRedo, RedoCall};
use crate::start_keys::StartKey;
use crate::workflow::edit::{Edit, Target};
use crate::workflow::stored::{change_layer, edit_layer, keep_changed, settle, STAYS};
use crate::workflow::templates::Template;
use crate::workflow::{page, Action, Exit, Followed, KeptWorkflows, On, Origin, Step, REST};
use std::sync::Arc;

/// The provider of the profile in use, Mail's, the one the end names as the
/// dictation is made, and the one an end names since.
const IN_USE: &str = "openai";
const MAIL_S: &str = "anthropic";
const OWN: &str = "groq";
const SINCE: &str = "openrouter";
/// The provider of the profile of another application.
const CHAT_S: &str = "cerebras";
/// The key an end is put on since.
const ELSEWHERE: &str = "f11";

/// The kind of end a dictation took.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// An end shortcut of the lists.
    Listed,
    /// A hold shortcut of the lists.
    Held,
    /// An instruction shortcut of the lists.
    Instruction,
    /// One a person drew, which stands for no entry of the lists.
    Drawn,
}

const KINDS: [Kind; 4] = [Kind::Listed, Kind::Held, Kind::Instruction, Kind::Drawn];

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Kind::Listed => "f9",
            Kind::Held => "f7",
            Kind::Instruction => "f8",
            Kind::Drawn => "f6",
        }
    }

    /// Whether `end` is one of this kind here.
    fn is(self, end: &EndChoice) -> bool {
        match self {
            Kind::Listed => *end == EndChoice::Key("end".to_string()),
            Kind::Held => *end == EndChoice::Held("hold".to_string()),
            Kind::Instruction => *end == EndChoice::Instruction("say".to_string()),
            Kind::Drawn => matches!(end, EndChoice::OfBox(_)),
        }
    }
}

fn platform() -> KeyPlatform {
    KeyPlatform::current()
}

/// The workflow a dictation in `layer` follows, as it runs.
fn kept(settings: &AppSettings, layer: &str) -> Arc<crate::workflow::Kept> {
    let values = values_of(settings, layer).expect("the profile");
    let there = crate::app_profiles::with_values(settings, Some(&values));
    let library = settings.keyboard_implementation;
    KeptWorkflows::default().of(&there, platform(), library)
}

/// The boxes of `layer` that are the end of `kind`, a command's too.
fn boxes(settings: &AppSettings, layer: &str, kind: Kind) -> Vec<Exit> {
    let kept = kept(settings, layer);
    let exits = kept.made.workflow.exits.iter();
    let its = exits.filter(|exit| match kept.made.origins.get(&exit.id) {
        Some(Origin::Ends(end)) => kind.is(end),
        _ => false,
    });
    its.cloned().collect()
}

type Changed = Result<AppSettings, String>;

/// `settings` with `edits` made in `layer`, as the page makes them.
fn with(settings: &AppSettings, layer: &str, edits: Vec<Edit>) -> Changed {
    let mut now = settings.clone();
    let edit = Edit::Several { edits };
    change_layer(&mut now, layer, &edit, platform()).map_err(|refused| refused.code)?;
    settle(&mut now, platform(), None);
    Ok(now)
}

/// `steps` with a language model asked at `provider`.
fn asking(steps: &[Step], provider: &str) -> Vec<Step> {
    let asks = |step: &Step| crate::workflow::step_values::post_processes(&step.action);
    let mut steps = steps.to_vec();
    if !steps.iter().any(asks) {
        let heard = steps
            .iter()
            .position(|step| step.action == Action::Recognize);
        let asks = Step::of(Action::PostProcess);
        steps.insert(heard.expect("it recognizes") + 1, asks);
    }
    for step in steps.iter_mut().filter(|step| asks(step)) {
        let named = ("post_process_provider_id".to_string(), provider.into());
        step.values = [named].into();
    }
    steps
}

/// `settings` where the end of `kind` in `layer` names `provider`.
fn naming(settings: &AppSettings, layer: &str, kind: Kind, provider: &str) -> Changed {
    let edits = boxes(settings, layer, kind).into_iter();
    let edits = edits.map(|exit| Edit::SetSteps {
        steps: asking(&exit.steps, provider),
        exit: exit.id,
    });
    let edits = edits.collect();
    let mut now = settings.clone();
    edit_layer(&mut now, layer, &Edit::Several { edits }, platform())
        .map_err(|refused| refused.code)?;
    settle(&mut now, platform(), None);
    Ok(now)
}

/// `settings` where `key` held in `layer` records and letting go of it is an end of
/// its own that asks `provider`.
fn drawing(settings: &AppSettings, layer: &str, key: &str, provider: &str) -> Changed {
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
    let ends = [
        Action::StopRecording,
        Action::Recognize,
        Action::History,
        Action::Insert,
    ];
    let ends = asking(&ends.map(Step::of), provider);
    let starts = vec![Step::of(Action::StartRecording)];
    let edits = vec![
        add(rest, On::Press, records, starts),
        add(records, On::Release, rest, ends),
    ];
    with(settings, layer, edits)
}

/// `settings` where the key of the instruction begins one from rest in `layer` too:
/// Linux hears the key of an end only where it begins something at rest.
fn from_rest(settings: &AppSettings, layer: &str) -> Changed {
    let key = Kind::Instruction.key();
    let kept = kept(settings, layer);
    let instructs = |step: &Step| step.action == Action::StartInstruction;
    let mut exits = kept.made.workflow.exits.iter();
    let goes_on = exits
        .find(|exit| exit.keys.as_deref() == Some(key) && exit.steps.iter().any(instructs))
        .ok_or("nothing begins an instruction")?;
    let edit = Edit::AddExit {
        from: Target::Circle(REST),
        on: On::Press,
        keys: Some(key.to_string()),
        ms: None,
        to: Target::Circle(goes_on.to),
        steps: vec![Step::of(Action::StartInstruction)],
        like: None,
    };
    let mut now = settings.clone();
    edit_layer(&mut now, layer, &edit, platform()).map_err(|refused| refused.code)?;
    settle(&mut now, platform(), None);
    Ok(now)
}

/// The defaults in use and Mail, Outlook's profile, whose workflow is the defaults'
/// where it `follows`: its end of `kind` names [`OWN`].
fn stored(kind: Kind, follows: bool) -> AppSettings {
    let mut settings = crate::settings::get_default_settings();
    let of = |id: &str, kind: Kind| EndKey {
        id: id.to_string(),
        shortcut: kind.key().to_string(),
        ..EndKey::default()
    };
    settings.onboarding_completed = true;
    settings.profile_auto_by_app = true;
    settings.post_process_mode = PostProcessMode::WithInstructionKey;
    settings.post_process_provider_id = IN_USE.to_string();
    settings.start_keys = vec![StartKey {
        id: "start".to_string(),
        shortcut: Kind::Listed.key().to_string(),
    }];
    settings.end_keys = vec![of("end", Kind::Listed)];
    settings.hold_keys = vec![of("hold", Kind::Held)];
    settings.instruction_keys = vec![of("say", Kind::Instruction)];
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    settle(&mut settings, platform(), None);
    let mut mail = profile_for_test(&settings, MAIL, "Mail", |values| {
        values.post_process_provider_id = MAIL_S.to_string();
    });
    mail.apps = vec![OUTLOOK.to_string()];
    settings.profiles.push(mail);
    settle(&mut settings, platform(), None);
    let layer = if follows { DEFAULT_PROFILE_ID } else { MAIL };
    let named = match kind {
        Kind::Drawn => drawing(&settings, layer, kind.key(), OWN),
        Kind::Instruction => {
            from_rest(&settings, layer).and_then(|now| naming(&now, layer, kind, OWN))
        }
        _ => naming(&settings, layer, kind, OWN),
    };
    named.expect("the page takes it")
}

/// A dictation into Outlook that took the end of `kind`; why it can't be made.
fn dictated(settings: &AppSettings, kind: Kind) -> Result<DictationSnapshot, String> {
    let kept = kept(settings, MAIL);
    let phases = crate::workflow::phases_of(&kept.made.workflow);
    let spoken = kind == Kind::Instruction;
    let mut its = boxes(settings, MAIL, kind).into_iter();
    let its = its.find(|exit| exit.on != On::Command && phases.spoken(exit.from) == [spoken]);
    let its = its.ok_or("no key's box is that end")?;
    let Some(Origin::Ends(end)) = kept.made.origins.get(&its.id).cloned() else {
        unreachable!()
    };
    let followed = Followed {
        layer: MAIL.to_string(),
        kept,
    };
    let inputs = SnapshotInputs {
        stored: settings,
        own_profile: Some(DictationProfile {
            id: MAIL.to_string(),
            values: values_of(settings, MAIL).expect("Mail"),
        }),
        end: &end,
        binding_id: "start_key:start",
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &NoCollection,
        recording_began_ms: 0,
    };
    let made = build_followed_spoken(inputs, Some(&followed), spoken, Some(&its.id));
    assert!(made.post_process, "{kind:?}: it post-processes");
    let asked = &made.settings.post_process_provider_id;
    assert_eq!(asked, OWN, "{kind:?}: the dictation");
    Ok(made)
}

/// Its entry in History.
fn entry(settings: &AppSettings, made: &DictationSnapshot) -> HistoryEntry {
    let mut entry = test_entry(vec![
        test_version("hallo", VersionAuthor::Transcription),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let end = made.recorded_end();
    let record = DictationRecord::of_recorded_end(&settings.profiles, MAIL, end, None, None);
    entry.dictation = Some(record);
    entry.spoken_instruction = made.spoken.then(|| "as a mail".to_string());
    entry
}

/// Whom the wand and "Transcribe Again" ask for `entry` with `now` stored.
fn asked(now: &AppSettings, entry: &HistoryEntry) -> String {
    let mut run = now.clone();
    ask_as_its_end(&mut run, now, entry, None);
    run.post_process_provider_id
}

/// `entry` as a file from before keeps it, which doesn't say what its end did.
fn from_before(entry: &HistoryEntry) -> HistoryEntry {
    let mut entry = entry.clone();
    let end = entry.dictation.as_mut().and_then(|made| made.end.as_mut());
    end.expect("its end").ended_through = None;
    entry
}

/// The providers the boxes of `layer` name.
fn named(settings: &AppSettings, layer: &str) -> Vec<String> {
    let Some(values) = values_of(settings, layer) else {
        return Vec::new();
    };
    let drawn = followed(settings, values).workflow.expect("a workflow");
    let drawn = crate::workflow::Workflow::from_json(&drawn).expect("it reads");
    let steps = drawn.exits.iter().flat_map(|exit| &exit.steps);
    let named = steps.filter_map(|step| step.values.get("post_process_provider_id"));
    named
        .filter_map(|name| Some(name.as_str()?.to_string()))
        .collect()
}

/// Whom its text asks as it goes into `app` later, if anybody.
fn asked_put_in(
    now: &AppSettings,
    app: &str,
    entry: &HistoryEntry,
    made: &DictationSnapshot,
) -> String {
    let ports = FakeRedo::new(now.clone(), Some(app), Some(made.made_with(entry.id)));
    let insert = crate::profile_redo::for_insert(&ports, entry, &made.settings, &|_| {});
    let asks = |call: &RedoCall| {
        matches!(
            call,
            RedoCall::PostProcess {
                post_process: true,
                ..
            }
        )
    };
    let again = ports.take().iter().any(asks);
    let values = insert.filter(|_| again).map(|insert| insert.values);
    values.map_or("nobody".to_string(), |values| {
        values.post_process_provider_id
    })
}

/// The boxes of `layer` on the key of `kind`, each by its number.
fn on_its_key(settings: &AppSettings, layer: &str, kind: Kind) -> Vec<String> {
    let kept = kept(settings, layer);
    let exits = kept.made.workflow.exits.iter();
    let on_it = exits.filter(|exit| exit.keys.as_deref() == Some(kind.key()));
    on_it.map(|exit| exit.id.clone()).collect()
}

/// `settings` where every box on the key of `kind` in `layer` lies on [`ELSEWHERE`].
fn moved(settings: &AppSettings, layer: &str, kind: Kind) -> Changed {
    let edit = Edit::ChangeKey {
        exits: on_its_key(settings, layer, kind),
        keys: ELSEWHERE.to_string(),
    };
    with(settings, layer, vec![edit])
}

/// `settings` where the lists of Mail are as `change` leaves them, stored as every
/// change of them is (`settings::update`): a drawn workflow is told it.
fn listed(settings: &AppSettings, change: impl FnOnce(&mut ProfileValues)) -> Changed {
    let mut now = settings.clone();
    let mut values = values_of(settings, MAIL).expect("Mail");
    change(&mut values);
    let lists = serde_json::to_value(&values).expect("it is written");
    for list in ["start_keys", "end_keys", "hold_keys", "instruction_keys"] {
        set_value(&mut now, &mail(), list, lists[list].clone())?;
    }
    let blocked = keep_changed(settings, &mut now, platform()).blocked;
    if !blocked.is_empty() {
        return Err(STAYS.to_string());
    }
    settle(&mut now, platform(), None);
    Ok(now)
}

/// `settings` without the boxes that are the end of `kind` in `layer`; a drawn one
/// goes with the start drawn for it, so that one drawn anew has its number.
fn without(settings: &AppSettings, layer: &str, kind: Kind) -> Changed {
    let mut now = settings.clone();
    if kind == Kind::Drawn {
        let boxes = on_its_key(settings, layer, kind).into_iter();
        let goes = boxes.map(|exit| Edit::RemoveExit { exit });
        return with(settings, layer, goes.collect());
    }
    // One at a time: what only one of them reached goes with it.
    while let Some(exit) = boxes(&now, layer, kind).pop() {
        now = with(&now, layer, vec![Edit::RemoveExit { exit: exit.id }])?;
    }
    Ok(now)
}

/// What a person changed since the dictation, and whom its text asks then; `None`:
/// it can't happen to an end of this kind.
type Row = (
    &'static str,
    bool,
    fn(&AppSettings, Kind) -> Option<Changed>,
    fn(Kind) -> &'static str,
);

fn mail() -> Scope {
    Scope::Profile {
        id: MAIL.to_string(),
    }
}

const ROWS: [Row; 19] = [
    ("nothing", false, |then, _| Some(Ok(then.clone())), |_| OWN),
    (
        "its key",
        false,
        |then, kind| Some(moved(then, MAIL, kind)),
        |_| OWN,
    ),
    (
        "its key, in the lists",
        false,
        |then, kind| {
            (kind != Kind::Drawn).then(|| {
                let now = listed(then, |values| {
                    let of = |keys: &mut Vec<EndKey>| keys[0].shortcut = ELSEWHERE.to_string();
                    match kind {
                        Kind::Held => of(&mut values.hold_keys),
                        Kind::Instruction => of(&mut values.instruction_keys),
                        _ => {
                            of(&mut values.end_keys);
                            values.start_keys[0].shortcut = ELSEWHERE.to_string();
                        }
                    }
                });
                // The box that begins the instruction from rest is none of the lists'.
                match kind {
                    Kind::Instruction => now.and_then(|now| moved(&now, MAIL, kind)),
                    _ => now,
                }
            })
        },
        |_| OWN,
    ),
    (
        "its key and whom it names",
        false,
        |then, kind| {
            let now = moved(then, MAIL, kind);
            Some(now.and_then(|now| naming(&now, MAIL, kind, SINCE)))
        },
        // A drawn one can't be told from one drawn anew.
        |kind| if kind == Kind::Drawn { IN_USE } else { SINCE },
    ),
    (
        "whom it names",
        false,
        |then, kind| Some(naming(then, MAIL, kind, SINCE)),
        |_| SINCE,
    ),
    (
        "whom it names, of the key's box alone",
        false,
        |then, kind| {
            let its = boxes(then, MAIL, kind).into_iter();
            let edits = its.filter(|exit| exit.on != On::Command);
            let edits = edits.map(|exit| Edit::SetStepsOfEnd {
                steps: asking(&exit.steps, SINCE),
                exit: exit.id,
            });
            Some(with(then, MAIL, edits.collect()))
        },
        |_| SINCE,
    ),
    (
        "its event",
        false,
        |then, kind| {
            let its = boxes(then, MAIL, kind).into_iter();
            let edits = its.filter(|exit| exit.on != On::Command);
            let edits = edits.map(|exit| Edit::SetEvent {
                on: match exit.on {
                    On::Press => On::Release,
                    _ => On::Press,
                },
                keys: exit.keys,
                exit: exit.id,
            });
            Some(with(then, MAIL, edits.collect()))
        },
        |_| OWN,
    ),
    (
        "gone",
        false,
        |then, kind| Some(without(then, MAIL, kind)),
        |_| IN_USE,
    ),
    (
        "gone, in the lists",
        false,
        |then, kind| {
            (kind != Kind::Drawn).then(|| {
                listed(then, |values| match kind {
                    Kind::Held => values.hold_keys.clear(),
                    Kind::Instruction => values.instruction_keys.clear(),
                    _ => values.end_keys[0].id = "another".to_string(),
                })
            })
        },
        |_| IN_USE,
    ),
    (
        "gone, another drawn on another key",
        false,
        |then, kind| {
            let now = without(then, MAIL, kind);
            Some(now.and_then(|now| drawing(&now, MAIL, ELSEWHERE, SINCE)))
        },
        |_| IN_USE,
    ),
    (
        "another drawn on its key",
        false,
        |then, kind| {
            let now = without(then, MAIL, kind);
            Some(now.and_then(|now| drawing(&now, MAIL, kind.key(), SINCE)))
        },
        // It has the number of the one drawn before, and can't be told from it.
        |kind| if kind == Kind::Drawn { SINCE } else { IN_USE },
    ),
    (
        "a template over it",
        false,
        |then, _| {
            let mut now = then.clone();
            let done = page::apply_template(&mut now, &mail(), Template::SeparateKeys, platform());
            Some(done.map(|_| now))
        },
        |_| IN_USE,
    ),
    (
        "a template, taken back",
        false,
        |then, _| {
            let mut now = then.clone();
            let done = page::apply_template(&mut now, &mail(), Template::SeparateKeys, platform());
            Some(
                done.and_then(|undo| page::undo_template(&mut now, &undo))
                    .map(|()| now),
            )
        },
        |_| OWN,
    ),
    (
        "the workflow started over",
        false,
        |then, _| {
            let mut now = then.clone();
            let factory = page::factory_values();
            Some(page::start_over(&mut now, &mail(), &factory, platform()).map(|()| now))
        },
        |_| IN_USE,
    ),
    (
        "the profile gone",
        false,
        |then, _| {
            let mut now = then.clone();
            now.profiles.retain(|profile| profile.id != MAIL);
            Some(Ok(now))
        },
        |_| IN_USE,
    ),
    (
        "the profile renamed",
        false,
        |then, _| {
            let mut now = then.clone();
            let mut profiles = now.profiles.iter_mut();
            let mail = profiles.find(|profile| profile.id == MAIL);
            mail.expect("Mail").name = "Post".to_string();
            Some(Ok(now))
        },
        |_| OWN,
    ),
    (
        "nothing, the profile follows the defaults",
        true,
        |then, _| Some(Ok(then.clone())),
        |_| OWN,
    ),
    (
        "its key in the defaults the profile follows",
        true,
        |then, kind| Some(moved(then, DEFAULT_PROFILE_ID, kind)),
        |_| OWN,
    ),
    (
        "gone in the defaults the profile no longer follows",
        true,
        |then, kind| {
            let now = with(then, MAIL, vec![Edit::SetHoldMs { ms: 321 }]);
            Some(now.and_then(|now| without(&now, DEFAULT_PROFILE_ID, kind)))
        },
        |_| OWN,
    ),
];

/// What the page refuses, each by the change and the kind of end: a box on a key its
/// state has already, where what begins at rest lies on it.
const REFUSED: [(&str, Kind); 3] = [
    ("another drawn on its key", Kind::Listed),
    ("another drawn on its key", Kind::Held),
    ("another drawn on its key", Kind::Instruction),
];

#[test]
fn a_text_asks_whom_its_end_names_today_wherever_that_lies() {
    let (mut table, mut wrong) = (Vec::new(), 0);
    for (since, follows, change, expected) in ROWS {
        for kind in KINDS {
            let then = stored(kind, follows);
            let made = match dictated(&then, kind) {
                Ok(made) => made,
                Err(why) => {
                    wrong += 1;
                    table.push(format!("WRONG  {since} | {kind:?} | not dictated: {why}"));
                    continue;
                }
            };
            let entry = entry(&then, &made);
            let end = &made.end.id;
            let now = match change(&then, kind) {
                Some(Ok(now)) => now,
                Some(Err(code)) => {
                    let known = REFUSED.contains(&(since, kind));
                    let known = known && code.starts_with("key-in-state:");
                    // What the app refuses changes nothing; that a hold key moves, it takes.
                    let moves = since.starts_with("its key") && kind == Kind::Held;
                    let right = known || code == STAYS && !moves;
                    wrong += usize::from(!right);
                    table.push(format!(
                        "{} {since} | {kind:?} {end} | refused: {code}",
                        if right { "      " } else { "WRONG " },
                    ));
                    continue;
                }
                None => continue,
            };
            if kind == Kind::Drawn && since.contains("another drawn") {
                let anew = boxes(&now, MAIL, kind);
                assert_eq!(*end, format!("box:{}", anew[0].id), "{since}: its number");
            }
            let old = asked(&now, &from_before(&entry));
            // A box on an event that can't happen there, or on a key no system hears there,
            // doesn't run, as if it were gone.
            let by_key = |exit: &Exit| exit.on != On::Command;
            let may_stop =
                since == "its event" || since == "its key, in the lists" && kind != Kind::Held;
            let runs = !may_stop || boxes(&now, MAIL, kind).iter().any(by_key);
            let expected = if runs { expected(kind) } else { IN_USE };
            let asked = asked(&now, &entry);
            let put_in = asked_put_in(&now, OUTLOOK, &entry, &made);
            // A file from before knows a drawn one by its key alone.
            let moved = kind == Kind::Drawn && since.starts_with("its key");
            let right_old = old == if moved { IN_USE } else { expected };
            // Nobody the profile and its boxes don't name.
            let names = named(&now, MAIL);
            let known = |one: &String| {
                [IN_USE, MAIL_S, "nobody"].contains(&one.as_str()) || names.contains(one)
            };
            let known = [&asked, &old, &put_in].into_iter().all(known);
            let end = made.recorded_end();
            let there = resolve(&now, Some(OUTLOOK), MAIL, Some(&end), made.spoken);
            let there = there.map(|run| run.end.is_some());
            // One that is gone gives a job in the application's profile nothing either;
            // the lists keep their entry where only its boxes went.
            let went = kind == Kind::Drawn || since.contains("in the lists");
            let went = went && since.starts_with("gone") && !follows;
            let mistaken = went && there == Ok(true);
            // One that is there still is that profile's, also in the defaults it follows.
            let same = since.starts_with("nothing") || since.starts_with("its key");
            let mistaken = mistaken || same && expected != IN_USE && there != Ok(true);
            let drawn = !REFUSED.contains(&(since, kind));
            let right = asked == expected && right_old && known && !mistaken && drawn;
            wrong += usize::from(!right);
            table.push(format!(
                "{} {since} | {kind:?} {} | asks {asked}, from before {old}, expected {expected} | put in: {put_in} | there: {there:?}",
                if right { "      " } else { "WRONG " },
                end.id,
            ));
        }
    }
    println!("{}", table.join("\n"));
    assert_eq!(wrong, 0, "ask somebody else:\n{}", table.join("\n"));
}

/// The profile of another application, whose own end drawn on `key` asks `named`,
/// beside what `settings` have; a dictation there always asks a language model.
fn with_chat(settings: &AppSettings, key: &str, named: &str) -> AppSettings {
    let mut settings = settings.clone();
    let mut chat = profile_for_test(&settings, CHAT, "Chat", |values| {
        values.post_process_mode = PostProcessMode::Always;
        values.post_process_provider_id = CHAT_S.to_string();
    });
    chat.apps = vec![NOTES.to_string()];
    settings.profiles.push(chat);
    settle(&mut settings, platform(), None);
    drawing(&settings, CHAT, key, named).expect("the page takes it")
}

/// Another end that happens to do the same is none of the dictation's: the text asks
/// nobody that neither the profile nor a box of it names. By its number it may be
/// taken for it only where it names that provider itself.
#[test]
fn another_end_that_does_the_same_asks_nobody_its_profile_doesn_t_name() {
    for kind in KINDS {
        let then = stored(kind, false);
        let made = dictated(&then, kind).expect("it ends");
        let entry = entry(&then, &made);
        // Of another number: drawn before the dictation's went.
        let beside = drawing(&then, MAIL, ELSEWHERE, OWN).expect("beside it");
        let its = boxes(&then, MAIL, kind).into_iter().map(|exit| exit.id);
        let now = its.fold(beside, |now, exit| {
            with(&now, MAIL, vec![Edit::RemoveExit { exit }]).expect("it goes")
        });
        assert!(named(&now, MAIL).contains(&OWN.to_string()), "{kind:?}");
        for entry in [&entry, &from_before(&entry)] {
            assert_eq!(asked(&now, entry), IN_USE, "{kind:?}: another number");
        }
        let put_in = asked_put_in(&now, OUTLOOK, &entry, &made);
        assert_ne!(put_in, OWN, "{kind:?}: another number, put in");
    }
    // Of the same number: drawn anew after the dictation's went.
    let then = stored(Kind::Drawn, false);
    let made = dictated(&then, Kind::Drawn).expect("it ends");
    let entry = entry(&then, &made);
    let now = without(&then, MAIL, Kind::Drawn).expect("it goes");
    let now = drawing(&now, MAIL, ELSEWHERE, OWN).expect("drawn anew");
    let anew = boxes(&now, MAIL, Kind::Drawn);
    assert_eq!(made.end.id, format!("box:{}", anew[0].id), "its number");
    assert_eq!(asked(&now, &entry), OWN, "as its box says today");
    assert_eq!(asked(&now, &from_before(&entry)), IN_USE);
}

/// The same with the end in another profile: picked in the wand's menu, and put in
/// into its application.
#[test]
fn an_end_of_another_profile_asks_nobody_that_profile_doesn_t_name() {
    let then = stored(Kind::Drawn, false);
    let made = dictated(&then, Kind::Drawn).expect("it ends");
    let entry = entry(&then, &made);
    for (key, names, now, before) in [
        (Kind::Drawn.key(), OWN, OWN, OWN),
        (Kind::Drawn.key(), SINCE, SINCE, SINCE),
        (ELSEWHERE, OWN, OWN, CHAT_S),
        (ELSEWHERE, SINCE, CHAT_S, CHAT_S),
    ] {
        let stored = with_chat(&then, key, names);
        let there = boxes(&stored, CHAT, Kind::Drawn);
        assert_eq!(made.end.id, format!("box:{}", there[0].id), "its number");
        let values = values_of(&stored, CHAT).expect("Chat");
        for (entry, expected) in [(&entry, now), (&from_before(&entry), before)] {
            let mut run = crate::app_profiles::with_values(&stored, Some(&values));
            ask_as_its_end(&mut run, &stored, entry, Some(CHAT));
            let asked = run.post_process_provider_id;
            assert_eq!(asked, expected, "on {key}, naming {names}");
        }
        let put_in = asked_put_in(&stored, NOTES, &entry, &made);
        // Where the end there is the dictation's, by its key or by what it does, it asks
        // whom it names, or nobody again; another one on another key says nothing, and
        // the text asks the profile's.
        let right = match key != ELSEWHERE || names == OWN {
            true => [names, "nobody"].contains(&put_in.as_str()),
            false => put_in == CHAT_S,
        };
        assert!(right, "on {key}, naming {names}, put in: {put_in}");
    }
}
