//! A profile whose dictations stay as they were spoken, and an end key of the
//! defaults, which sends them to a language model, put onto the keys of the
//! profile's own: from the page's change through the file to what the end of
//! the next dictation does, on every system with each library.

use super::*;
use crate::profile_layers::{set_default_values, set_profile_values, Scope};
use crate::prompt_library::{requested, PromptOrderEntry};
use crate::settings::{on_system, testing::MemoryFile, update};
use crate::workflow::page;

/// The defaults' end key and the one it is put onto, the profile's own.
const THEIRS: &str = HERE;
const OWN: &str = ELSEWHERE;

/// What the profile has of its own.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Own {
    /// An end key in its lists, in a file without a workflow.
    ListedEnd,
    /// An end drawn on the page, its lists the defaults'.
    DrawnEnd,
    /// The defaults' end key, without the post-processing.
    EndVerbatim,
    /// Nothing but that it never post-processes.
    Never,
    /// Nothing but its prompt.
    Prompt,
}

const EVERY: [Own; 5] = [
    Own::ListedEnd,
    Own::DrawnEnd,
    Own::EndVerbatim,
    Own::Never,
    Own::Prompt,
];

/// The system, the library, and the factory's start key there.
struct At {
    platform: KeyPlatform,
    library: KeyboardImplementation,
    start: String,
}

fn end_key(id: &str, keys: &str, post_processes: bool) -> crate::end_keys::EndKey {
    crate::end_keys::EndKey {
        id: id.to_string(),
        shortcut: keys.to_string(),
        post_processes,
        ..Default::default()
    }
}

/// The settings as 0.11.1 wrote them: the lists, and no workflow.
fn before_the_workflow(settings: &AppSettings) -> MemoryFile {
    let mut file = serde_json::to_value(settings).unwrap();
    for values in ["", "/default_values", "/profiles/0/values"] {
        let values = file.pointer_mut(values).unwrap().as_object_mut();
        values.unwrap().remove("workflow");
    }
    MemoryFile::holding(file)
}

fn page_changes(memory: &MemoryFile, scope: &Scope, edit: &Edit, platform: KeyPlatform) {
    let edit = serde_json::to_value(edit).unwrap();
    update(memory, |settings| {
        page::edit(settings, scope, &edit, platform).map(|_| ())
    })
    .unwrap_or_else(|code| panic!("{scope:?}, {edit}: {code}"));
}

fn load(memory: &MemoryFile) -> AppSettings {
    crate::settings::load(memory)
}

fn file(at: &At, own: Own) -> MemoryFile {
    let platform = at.platform;
    let mut settings = factory(platform, at.library);
    settings.onboarding_completed = true;
    settings.profile_auto_by_app = true;
    settings.profiles.retain(|profile| profile.id == WORK);
    settings.profiles[0].apps = vec![WORKS_APP.to_string()];
    let mut prompt = settings.post_process_prompts[0].clone();
    (prompt.id, prompt.name) = ("second".to_string(), "Second".to_string());
    settings.post_process_prompts.push(prompt);
    let memory = before_the_workflow(&settings);
    let library = load(&memory).post_process_prompts;
    assert_eq!(library.len(), 2);
    let only = |nr: usize| {
        let prompts = library.iter().enumerate();
        let order = prompts.map(|(at, prompt)| PromptOrderEntry::new(&prompt.id, at == nr));
        serde_json::json!(order.collect::<Vec<_>>())
    };
    // On Linux, which registers nothing during a recording, a key ends one only
    // where it starts one, too.
    let starts = |settings: &AppSettings, layer: Option<&str>, id: &str, keys: &str| {
        let mut starts = values(settings, layer).start_keys;
        if platform == KeyPlatform::Linux {
            starts.push(crate::start_keys::StartKey {
                id: id.to_string(),
                shortcut: keys.to_string(),
            });
        }
        serde_json::json!(starts)
    };
    let ends = |settings: &AppSettings, end| {
        let mut ends = values(settings, None).end_keys;
        ends.retain(|key| key.id != "theirs");
        ends.push(end);
        serde_json::json!(ends)
    };
    update(&memory, |settings| {
        let ends = ends(settings, end_key("theirs", THEIRS, true));
        let on_request = serde_json::json!(PostProcessMode::WithInstructionKey);
        let changes = [
            ("start_keys", starts(settings, None, "theirs_too", THEIRS)),
            ("post_process_mode", on_request),
            ("post_process_prompt_order", only(0)),
            ("end_keys", ends),
        ];
        set_default_values(settings, &changes)
    })
    .unwrap();
    let set_all = |changes: &[(&str, serde_json::Value)]| {
        update(&memory, |settings| {
            set_profile_values(settings, WORK, changes)
        })
        .unwrap();
    };
    let set = |field: &str, value: serde_json::Value| set_all(&[(field, value)]);
    match own {
        Own::ListedEnd => {
            let settings = load(&memory);
            let mut ends = values(&settings, Some(WORK)).end_keys;
            ends.push(end_key("own", OWN, false));
            let starts = starts(&settings, Some(WORK), "own_too", OWN);
            set_all(&[
                ("start_keys", starts),
                ("end_keys", serde_json::json!(ends)),
            ]);
        }
        Own::DrawnEnd => {
            let runs = Target::Circle(runs_on(&load(&memory), at));
            // As the page draws one: down it ends, and up it is at rest again.
            let down = Target::New(1);
            let mut end = drawn_end(runs, On::Press, OWN, false);
            if let Edit::AddExit { to, .. } = &mut end {
                *to = down;
            }
            let mut edits = vec![end, exit(down, On::Release, OWN, REST_)];
            if platform == KeyPlatform::Linux {
                let started = Target::New(2);
                let start = exit(REST_, On::Press, OWN, started);
                edits.push(doing(start, &[Action::StartRecording]));
                edits.push(exit(started, On::Release, OWN, runs));
            }
            let scope = Scope::Profile { id: WORK.into() };
            page_changes(&memory, &scope, &Edit::Several { edits }, platform);
        }
        Own::EndVerbatim => {
            let settings = load(&memory);
            set(
                "end_keys",
                ends(&settings, end_key("theirs", THEIRS, false)),
            );
        }
        Own::Never => set(
            "post_process_mode",
            serde_json::json!(PostProcessMode::Never),
        ),
        Own::Prompt => set("post_process_prompt_order", only(1)),
    }
    match own {
        Own::DrawnEnd => memory,
        _ => before_the_workflow(&load(&memory)),
    }
}

/// The recording a tap of the start key leaves running in the defaults.
fn runs_on(settings: &AppSettings, at: &At) -> u32 {
    use crate::workflow::run::{step, Event, Position};
    let workflow = drawn_in_the_defaults(settings);
    let down = Event::Press(&at.start);
    let down = step(&workflow, &Position::rest(), down, 0).position;
    let up = step(&workflow, &down, Event::Release(&at.start), 1);
    up.position.circle
}

fn drawn_in_the_defaults(settings: &AppSettings) -> crate::workflow::Workflow {
    let values = values(settings, None);
    crate::workflow::Workflow::from_json(&values.workflow.unwrap()).unwrap()
}

/// What a dictation in a profile does that `key` ends: the end, whether a
/// language model gets the text, with which prompts, and the end's steps;
/// `None` where it runs on.
type Ends = Option<(String, bool, Vec<String>, Vec<Action>)>;

fn ends_by(settings: &AppSettings, at: &At, layer: Option<&str>, key: &str) -> Ends {
    let mut desk = Desk::new(settings, at.platform, at.library);
    desk.profile(layer);
    desk.tap(&at.start);
    desk.until(desk.now + 500);
    assert!(desk.records(), "{layer:?}: it records");
    desk.tap(key);
    desk.until(desk.now + 500);
    assert_eq!(desk.differed(), 0);
    if desk.records() {
        return None;
    }
    let snapshot = ends_with(&desk, layer, layer);
    let prompts = requested(&snapshot.settings).into_iter();
    let steps = snapshot.carried.iter().flatten();
    Some((
        snapshot.end.id.clone(),
        snapshot.post_process,
        prompts.map(|prompt| prompt.id.clone()).collect(),
        steps.map(|step| step.action.clone()).collect(),
    ))
}

/// The boxes on [`OWN`] in the profile's workflow.
fn boxes(settings: &AppSettings, at: &At) -> Vec<String> {
    let keys = keys_of(settings, Some(WORK));
    let kept = app::workflow_for(rules(), &keys, at.platform, at.library);
    let exits = kept.made.workflow.exits.iter();
    let on_it = exits.filter(|exit| exit.keys.as_deref() == Some(OWN));
    let told = on_it.map(|exit| {
        let steps = serde_json::to_string(&exit.steps).unwrap();
        let (from, on, to) = (exit.from, &exit.on, exit.to);
        format!("{from} {on:?} {to} {steps} {:?}", exit.pieces)
    });
    told.collect()
}

/// The defaults' end key put onto the other one as on the page: "Change key" at
/// the box that ends the recording, with the release behind it, then the button
/// for every other box on the old key.
fn put_onto(settings: &AppSettings, at: &At, from: &str, to: &str) -> [Edit; 2] {
    let runs_on = runs_on(settings, at);
    let exits = drawn_in_the_defaults(settings).exits;
    let on_it = |exit: &&Exit| exit.keys.as_deref() == Some(from);
    let mut ends = exits.iter().filter(on_it);
    let press = ends.find(|exit| exit.from == runs_on && exit.on == On::Press);
    let press = press.expect("it ends");
    let behind = exits.iter().filter(on_it);
    let behind = behind.filter(|exit| exit.from == press.to && exit.on == On::Release);
    let changed = [press].into_iter().chain(behind);
    [
        Edit::ChangeKey {
            exits: changed.map(|exit| exit.id.clone()).collect(),
            keys: to.to_string(),
        },
        Edit::RenameKey {
            from: from.to_string(),
            to: to.to_string(),
        },
    ]
}

/// What is wrong in the profile after any step there and back.
fn wrong_beside(at: &At, own: Own) -> Vec<String> {
    let memory = file(at, own);
    let ends = |layer: Option<&str>| {
        let settings = load(&memory);
        assert!(settings.keyboard_implementation == at.library);
        [THEIRS, OWN].map(|key| ends_by(&settings, at, layer, key))
    };
    let sends = |end: &Ends| end.as_ref().is_some_and(|(_, sends, ..)| *sends);
    let (theirs, before) = (ends(None), ends(Some(WORK)));
    let drawn = boxes(&load(&memory), at);
    let has_its_own = matches!(own, Own::ListedEnd | Own::DrawnEnd);
    let verbatim = matches!(own, Own::EndVerbatim | Own::Never);
    assert!(sends(&theirs[0]) && theirs[1].is_none(), "{theirs:?}");
    assert!(before[0].is_some() && !sends(&before[1]), "{before:?}");
    assert_eq!(sends(&before[0]), !verbatim, "{before:?}");
    assert_eq!(before[1].is_some(), has_its_own, "{before:?}");

    let mut wrong = Vec::new();
    for (from, to) in [(THEIRS, OWN), (OWN, THEIRS)] {
        for edit in put_onto(&load(&memory), at, from, to) {
            page_changes(&memory, &Scope::Defaults, &edit, at.platform);
            let now = ends(Some(WORK));
            let stays = now[1] == before[1] && boxes(&load(&memory), at) == drawn;
            if has_its_own && !stays {
                wrong.push(format!("onto {to}: its own end: {now:?}"));
            }
            if verbatim && now.iter().any(sends) {
                wrong.push(format!("onto {to}: a text is sent: {now:?}"));
            }
            let prompts = |end: &Ends| end.as_ref().map(|(_, _, prompts, _)| prompts.clone());
            let mut now = now.iter().filter_map(prompts);
            if now.any(|prompts| Some(prompts) != before[0].as_ref().map(|end| end.2.clone())) {
                wrong.push(format!("onto {to}: other prompts"));
            }
        }
        // The defaults' own dictations end on the key it was put onto alone.
        let mut expected = theirs.clone();
        if to == OWN {
            expected.reverse();
        }
        assert_eq!(ends(None), expected, "{own:?}, onto {to}");
    }
    let after = ends(Some(WORK));
    if after != before {
        wrong.push(format!("back again: was {before:?}, is {after:?}"));
    }
    wrong
}

fn stay_as_they_were_on(platform: KeyPlatform) {
    let mut wrong = Vec::new();
    for library in LIBRARIES {
        let start = known(&factory(platform, library), platform).key;
        let at = At {
            platform,
            library,
            start,
        };
        for own in EVERY {
            let told = on_system(platform, || wrong_beside(&at, own));
            let name = library_name(library);
            wrong.extend(told.iter().map(|what| format!("{name}, {own:?}, {what}")));
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_profile_s_dictations_stay_as_they_were_beside_a_renamed_end_on_macos() {
    stay_as_they_were_on(KeyPlatform::Macos);
}

#[test]
fn a_profile_s_dictations_stay_as_they_were_beside_a_renamed_end_on_windows() {
    stay_as_they_were_on(KeyPlatform::Windows);
}

#[test]
fn a_profile_s_dictations_stay_as_they_were_beside_a_renamed_end_on_linux() {
    stay_as_they_were_on(KeyPlatform::Linux);
}
