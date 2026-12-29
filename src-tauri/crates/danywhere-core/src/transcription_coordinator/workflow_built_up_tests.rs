//! Workflows built up from nothing, one step after the other, and taken
//! down again until nothing is left, in several orders: what the picture
//! shows is what happens after every step, by the whole way of the app
//! ([`as_drawn`]): the change, the settings stored and read again, the
//! shortcuts registered, the coordinator that hears them with the run
//! beside it, and the steps a dictation's end carries out. What is expected
//! comes from the picture (`view`), never from the lists of keys. On every
//! system with every keyboard library; on Linux its own only
//! (`systems_changed_here`).
//!
//! There are two ways to a workflow, and both start without any key here:
//! - the lists of keys ([`parts`]), as the setup, a template and a
//!   profile's file write them;
//! - the boxes of the page "Workflow" ([`boxes`]). The page adds none to a
//!   workflow without any, since a key that ends has to do what a key that
//!   is there does ([`the_page_puts_no_key_that_ends_into_an_empty_workflow`]),
//!   so its boxes go on top of the first keys of the lists.
//!
//! What of the picture isn't so today stands in a table by name
//! ([`GREY_THOUGH_FREE`]), where a mended one makes its test fail until its
//! line is gone, and in the tests that are ignored, each with what is
//! missing.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::workflow_proof::{facts, library_name, system_name, LIBRARIES};
use super::workflow_states::app::{rules_decide, workflow_for};
use super::workflow_taken_down::*;
use crate::append_text::KeyPlatform;
use crate::dictation_snapshot::{build_followed_spoken, DictationSnapshot, SnapshotInputs};
use crate::end_keys::EndChoice;
use crate::key_combo::Hotkey;
use crate::key_sides::identical_press;
use crate::profile_layers::Scope;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::diagram::WorkflowMoves;
use crate::workflow::edit::{bare, Edit, Refused, Target};
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::view::WorkflowView;
use crate::workflow::{
    phases_of, registration, stored, Action, Exit, Followed, Kept, On, Origin, Phase, Step,
    OTHER_KEY, REST,
};

/// A computer a workflow runs on.
type Machine = (KeyPlatform, KeyboardImplementation);

fn machines() -> Vec<Machine> {
    systems_changed_here()
        .into_iter()
        .flat_map(|system| LIBRARIES.map(|library| (system, library)))
        .collect()
}

fn machine_name((platform, library): Machine) -> String {
    format!("{} with {}", system_name(platform), library_name(library))
}

// ---- What is so after every step --------------------------------------------

/// What was looked at, and what isn't as drawn.
#[derive(Default)]
struct Looks {
    steps: usize,
    boxes: usize,
    grey: usize,
    ends: usize,
    wrong: Vec<String>,
    /// The boxes drawn grey whose key this system could register.
    grey_though_free: BTreeSet<String>,
    /// What the lists refused, each with its code.
    refused: BTreeSet<String>,
}

/// `look` on every machine, each on a thread of its own, and what they saw
/// together.
fn on_each_machine(look: impl Fn(Machine, &RefCell<Looks>) + Sync) -> Looks {
    let look = &look;
    let each: Vec<Looks> = std::thread::scope(|scope| {
        let running: Vec<_> = machines()
            .into_iter()
            .map(|on| {
                scope.spawn(move || {
                    let looks = RefCell::new(Looks::default());
                    look(on, &looks);
                    looks.into_inner()
                })
            })
            .collect();
        running
            .into_iter()
            .map(|one| one.join().expect("its looks"))
            .collect()
    });
    let mut all = Looks::default();
    for one in each {
        all.steps += one.steps;
        all.boxes += one.boxes;
        all.grey += one.grey;
        all.ends += one.ends;
        all.wrong.extend(one.wrong);
        all.grey_though_free.extend(one.grey_though_free);
        all.refused.extend(one.refused);
    }
    all
}

impl Looks {
    fn finish(&self, what: &str) {
        eprintln!(
            "{what}: {} boxes pressed, {} of them grey, {} ends",
            self.boxes, self.grey, self.ends
        );
        none_wrong(what, self.steps, &self.wrong);
    }
}

fn kept_of(settings: &AppSettings, platform: KeyPlatform) -> std::sync::Arc<Kept> {
    workflow_for(
        rules_decide(),
        settings,
        platform,
        settings.keyboard_implementation,
    )
}

/// The settings' workflow of the defaults, as stored.
fn workflow_stored(settings: &AppSettings) -> Option<&Value> {
    settings.default_values.as_ref()?.workflow.as_ref()
}

fn lists_of(settings: &AppSettings) -> Value {
    json!([
        settings.start_keys,
        settings.hold_keys,
        settings.end_keys,
        settings.instruction_keys
    ])
}

/// The combinations registered for the settings `shown`, at rest or while a
/// recording shows.
fn combos(shown: &Shown, recording: bool) -> Vec<String> {
    let start = &shown.start;
    let registered = if recording {
        &start.recording
    } else {
        &start.at_rest
    };
    let mut combos: Vec<String> = registered
        .iter()
        .map(|binding| binding.current_binding.clone())
        .collect();
    combos.sort();
    combos
}

/// Whether `keys` is an instruction key of `made` with more modifiers, those
/// of a key that is held.
fn instructs_while_held(made: &crate::workflow::Made, keys: &str) -> bool {
    let Ok(pressed) = keys.parse::<Hotkey>() else {
        return false;
    };
    let exits = made.workflow.exits.iter();
    exits
        .filter(|exit| matches!(made.origins.get(&exit.id), Some(Origin::Instructs { .. })))
        .filter_map(|exit| exit.keys.as_deref()?.parse::<Hotkey>().ok())
        .any(|key| {
            key.key.is_some() && key.key == pressed.key && pressed.modifiers.contains(key.modifiers)
        })
}

/// Looks at the settings `shown` after a step (`name`): they read again as
/// they were stored; every key of the picture does what it shows and no
/// other of `keys` does anything (`played`); at rest and during a recording
/// exactly the keys the boxes there need are registered; and every end
/// carries out the steps its box says.
fn as_drawn(looks: &mut Looks, name: &str, shown: &Shown, keys: &[&str], on: Machine) {
    let (platform, library) = on;
    let settings: &AppSettings = &shown.start.settings;
    looks.steps += 1;
    let mut wrong: Vec<String> = Vec::new();
    let read = crate::settings::loaded_for(
        &facts(platform),
        serde_json::to_value(settings).expect("the settings as stored"),
    );
    if lists_of(&read) != lists_of(settings) || workflow_stored(&read) != workflow_stored(settings)
    {
        wrong.push("read again, the settings are others".to_string());
    }
    let keys: BTreeSet<String> = keys.iter().map(|keys| keys.to_string()).collect();
    let played = played_in(shown, &keys);
    looks.boxes += played.boxes;
    looks.grey += played.grey;
    wrong.extend(played.wrong);
    wrong.extend(
        played
            .after_a_command
            .iter()
            .map(|keys| format!("{keys} is held back in a recording and does nothing")),
    );
    let kept = &shown.start.kept;
    let unregistered = &shown.view.unregistered;
    let phases = phases_of(&kept.made.workflow);
    let shows = |circle: u32| !matches!(phases[&circle], Phase::Idle | Phase::Secret);
    // The presses heard, at rest and in a recording that shows.
    let heard = |recording: bool| -> Vec<&str> {
        let exits = kept.made.workflow.exits.iter();
        exits
            .filter(|exit| exit.on == On::Press && !unregistered.contains(&exit.id))
            .filter(|exit| exit.from == REST || recording && shows(exit.from))
            .filter_map(|exit| exit.keys.as_deref())
            .filter(|keys| *keys != OTHER_KEY)
            .collect()
    };
    for recording in [false, true] {
        let registered = combos(shown, recording);
        let needed = heard(recording);
        let when = if recording { "a recording" } else { "rest" };
        for keys in &registered {
            // An instruction key is registered with a held key's modifiers
            // too (`registration`).
            let instructs = recording && instructs_while_held(&kept.made, keys);
            if !instructs && !needed.iter().any(|other| identical_press(other, keys)) {
                wrong.push(format!(
                    "{keys} is registered at {when} and no box needs it"
                ));
            }
        }
        for keys in needed {
            if !registered.iter().any(|other| identical_press(other, keys)) {
                wrong.push(format!("a box needs {keys} at {when}: not registered"));
            }
        }
    }
    for exit in &kept.made.workflow.exits {
        let press = exit.on == On::Press && exit.keys.as_deref() != Some(OTHER_KEY);
        let drawn = !exit.steps.is_empty() || exit.to != exit.from;
        if press
            && drawn
            && unregistered.contains(&exit.id)
            && registration::registers(&kept.made.workflow, exit, platform, library)
        {
            let keys = exit.keys.as_deref().unwrap_or_default();
            looks.grey_though_free.insert(keys.to_string());
        }
    }
    // A dictation's end reads the system it runs on.
    if platform == crate::settings::system_platform() {
        // What each end does, worked out once for all the boxes that take it.
        let mut done: Vec<((&EndChoice, bool), Vec<String>)> = Vec::new();
        for exit in &kept.made.workflow.exits {
            let Some(Origin::Ends(end)) = kept.made.origins.get(&exit.id) else {
                continue;
            };
            looks.ends += 1;
            let says = said_at_the_end(&exit.steps);
            let end = (end, phases[&exit.from] == Phase::Instruction);
            let at = done.iter().position(|(known, _)| *known == end);
            let at = at.unwrap_or_else(|| {
                done.push((end, done_at_the_end(settings, kept, end.0, end.1)));
                done.len() - 1
            });
            let does = &done[at].1;
            if says != *does {
                wrong.push(format!(
                    "{:?} {:?} out of circle {} says {says:?}, but its end does {does:?}",
                    exit.on, exit.keys, exit.from
                ));
            }
        }
    }
    looks.wrong.extend(
        wrong
            .into_iter()
            .map(|one| format!("{}, {name}: {one}", machine_name(on))),
    );
}

/// What `steps` say happens to a dictation's text, in words.
fn said_at_the_end(steps: &[Step]) -> Vec<String> {
    let with = |step: &Step, value: &Option<String>| {
        format!(
            "{} {}",
            step.action.name(),
            value.as_deref().unwrap_or_default()
        )
    };
    steps
        .iter()
        .filter_map(|step| match step.action {
            Action::PostProcess | Action::PostProcessWithInstruction => {
                Some(format!("post_process {:?}", step.prompt_id))
            }
            Action::Insert | Action::Clipboard => Some(step.action.name().to_string()),
            Action::TypeText => Some(with(step, &step.text)),
            Action::SendKey => Some(with(step, &step.key)),
            _ => None,
        })
        .collect()
}

/// What the end `end` of a dictation, after a spoken instruction or not,
/// does with its text, as [`said_at_the_end`] says it.
fn done_at_the_end(
    settings: &AppSettings,
    kept: &std::sync::Arc<Kept>,
    end: &EndChoice,
    spoken: bool,
) -> Vec<String> {
    let followed = Followed {
        layer: DEFAULT_PROFILE_ID.to_string(),
        kept: kept.clone(),
    };
    let snapshot: DictationSnapshot = build_followed_spoken(
        SnapshotInputs {
            stored: settings,
            own_profile: None,
            end,
            binding_id: "start_key:one",
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &crate::context_collection::NoCollection,
            recording_began_ms: 0,
        },
        Some(&followed),
        spoken,
    );
    let snapshot = if spoken {
        snapshot.with_spoken_instruction(false)
    } else {
        snapshot
    };
    let mut done = Vec::new();
    if snapshot.post_process {
        let prompt = snapshot.taken.prompt_id.clone();
        done.push(format!("post_process {prompt:?}"));
    }
    let delivery = snapshot
        .carried
        .clone()
        .unwrap_or_else(|| crate::end_steps::delivery_steps(&snapshot.end, KeyPlatform::current()));
    done.extend(
        said_at_the_end(&delivery)
            .into_iter()
            .filter(|step| !step.starts_with("post_process")),
    );
    done
}

/// The picture in words, whatever its circles are numbered and its exits
/// called: each box with the keys down before and after it and what it
/// does, grey or not. The same for two workflows that do the same.
fn picture(view: &WorkflowView) -> Vec<String> {
    let states = &view.diagram.states;
    let mut boxes: Vec<String> = view
        .diagram
        .transitions
        .iter()
        .zip(0u32..)
        .map(|(one, index)| {
            let steps: Vec<String> = one
                .steps
                .iter()
                .map(|step| format!("{} {:?} {:?}", step.action, step.key, step.text))
                .collect();
            format!(
                "{:?} {:?} {} {steps:?} {:?} {}",
                states[one.from as usize].held,
                one.on,
                one.keys,
                one.to.map(|to| &states[to as usize].held),
                view.unreached_transitions.contains(&index)
            )
        })
        .collect();
    boxes.sort();
    boxes
}

/// Settings without any key that starts, holds, ends or instructs.
fn nothing(on: Machine) -> AppSettings {
    let mut settings = stored_on(on.0, on.1);
    // As after the first setup, so that a dictation's end post-processes
    // where it says so (`not_set_up_notice`).
    settings.onboarding_completed = true;
    settings.start_keys.clear();
    settings.hold_keys.clear();
    settings.end_keys.clear();
    settings.instruction_keys.clear();
    settled(settings, on.0)
}

/// A change of the order of `len` things, by `numbers`.
fn shuffled(len: usize, numbers: &mut Numbers) -> Vec<usize> {
    let mut order: Vec<usize> = (0..len).collect();
    for at in (1..len).rev() {
        order.swap(at, numbers.below(at + 1));
    }
    order
}

// ---- The lists of keys ------------------------------------------------------

/// One entry of the lists.
struct Part {
    name: &'static str,
    list: &'static str,
    id: &'static str,
    keys: &'static str,
    post_processes: bool,
}

/// The entries the lists are built up of, the simplest workflow first: one
/// key that starts and the same that ends. Linux registers no key of its
/// own during a recording, so its end that post-processes and its
/// instruction lie on a start and a hold shortcut; the end on a key of its
/// own is grey there.
fn parts(platform: KeyPlatform) -> Vec<Part> {
    let linux = platform == KeyPlatform::Linux;
    let part = |name, list, id, keys, post_processes| Part {
        name,
        list,
        id,
        keys,
        post_processes,
    };
    let post_end = if linux { "ctrl+f10" } else { "ctrl+f7" };
    let instruction = if linux { "ctrl+f8" } else { "ctrl+f6" };
    let mut parts = vec![
        part(
            "the end on the start key",
            "end_keys",
            "one_end",
            "ctrl+f9",
            false,
        ),
        part("the start key", "start_keys", "one", "ctrl+f9", false),
        part(
            "an end that post-processes",
            "end_keys",
            "post",
            post_end,
            true,
        ),
        part("a second start key", "start_keys", "two", "ctrl+f10", false),
        part("a hold key", "hold_keys", "held", "ctrl+f8", false),
        part("an end on its own key", "end_keys", "own", "ctrl+f4", false),
        part(
            "an instruction",
            "instruction_keys",
            "say",
            instruction,
            true,
        ),
    ];
    // A hold key that takes over from another: on macOS a typed key, whose
    // recording is secret until its hold time.
    if platform == KeyPlatform::Macos {
        parts.push(part("a typed hold key", "hold_keys", "typed", "j", false));
        parts.push(part(
            "another typed hold key",
            "hold_keys",
            "typed2",
            "k",
            false,
        ));
    } else {
        parts.push(part(
            "a second hold key",
            "hold_keys",
            "held2",
            "ctrl+f5",
            false,
        ));
    }
    parts
}

fn with_part(
    settings: &AppSettings,
    part: &Part,
    platform: KeyPlatform,
) -> Result<AppSettings, String> {
    let mut settings = settings.clone();
    let entry = if part.list == "start_keys" {
        serde_json::to_value(start(part.id, part.keys))
    } else {
        serde_json::to_value(crate::end_keys::EndKey {
            post_processes: part.post_processes,
            ..end(part.id, part.keys)
        })
    };
    let entry = entry.expect("the entry");
    crate::profile_layers::set_entry(&mut settings, &Scope::Defaults, part.list, part.id, entry)?;
    stored::settle(&mut settings, platform, None);
    Ok(settings)
}

fn without_part(
    settings: &AppSettings,
    part: &Part,
    platform: KeyPlatform,
) -> Result<AppSettings, String> {
    let mut settings = settings.clone();
    crate::profile_layers::remove_entry(&mut settings, &Scope::Defaults, part.list, part.id)?;
    stored::settle(&mut settings, platform, None);
    Ok(settings)
}

/// The refusals of the lists on the way up and down, by their codes.
fn refused_by_the_lists() -> &'static [&'static str] {
    match crate::settings::system_platform() {
        KeyPlatform::Linux => &[
            "adding a second start key: start-key-cannot-end:two",
            "adding an instruction: instruction-key-needs-start-or-hold:say",
            "adding the start key: start-key-cannot-end:one",
            "taking an end: end-key-last",
            "taking an end: start-key-cannot-end:one",
            "taking an end: start-key-cannot-end:two",
            "taking a start or hold key: start-key-last",
        ],
        _ => &[
            "taking an end: end-key-last",
            "taking a start or hold key: start-key-last",
        ],
    }
}

/// A picture, and the keys registered at rest and during a recording.
type Seen = (Vec<String>, [Vec<String>; 2]);

/// Built up of the lists in their order and in others, and taken down in
/// yet others, each step looked at: nothing at first; the same entries make
/// the same picture and register the same keys whichever way they came
/// together, also after more came and went again. The last start and the last
/// end stay, by the lists' rules; the page takes them away.
#[test]
fn the_lists_built_up_from_nothing_and_taken_down_do_what_the_picture_shows() {
    let looks = on_each_machine(|on, looks| {
        let platform = on.0;
        let parts = parts(platform);
        let keys: Vec<&str> = parts.iter().map(|part| part.keys).collect();
        let mut numbers = Numbers(0x5eed_2026_1223);
        // The picture and the registered keys by the entries there are.
        let mut known: BTreeMap<BTreeSet<&str>, Seen> = BTreeMap::new();
        for round in 0..5 {
            let mut settings = nothing(on);
            let mut there: BTreeSet<&str> = BTreeSet::new();
            let mut look = |settings: &AppSettings, there: &BTreeSet<&'static str>| {
                let shown = Shown::of(settings, platform, on.1);
                let now = (
                    picture(&shown.view),
                    [false, true].map(|recording| combos(&shown, recording)),
                );
                match known.get(there) {
                    Some(before) if *before != now => looks.borrow_mut().wrong.push(format!(
                        "{}, {there:?} in round {round}: another picture or other keys than before",
                        machine_name(on)
                    )),
                    Some(_) => {}
                    None => {
                        as_drawn(
                            &mut looks.borrow_mut(),
                            &format!("{there:?}"),
                            &shown,
                            &keys,
                            on,
                        );
                        known.insert(there.clone(), now);
                    }
                }
            };
            look(&settings, &there);
            let len = parts.len();
            let (up, down) = match round {
                0 => ((0..len).collect(), (0..len).rev().collect()),
                1 => ((0..len).rev().collect(), (0..len).collect::<Vec<_>>()),
                _ => (shuffled(len, &mut numbers), shuffled(len, &mut numbers)),
            };
            for (adding, order) in [(true, up), (false, down)] {
                let mut waiting: Vec<usize> = order;
                // An entry refused waits until another one came or went.
                loop {
                    let before = waiting.len();
                    let mut still: Vec<usize> = Vec::new();
                    for index in waiting {
                        let part = &parts[index];
                        let (changed, what) = if adding {
                            let what = format!("adding {}", part.name);
                            (with_part(&settings, part, platform), what)
                        } else {
                            let kind = match part.list {
                                "end_keys" => "an end",
                                _ => "a start or hold key",
                            };
                            (
                                without_part(&settings, part, platform),
                                format!("taking {kind}"),
                            )
                        };
                        match changed {
                            Ok(changed) => {
                                settings = changed;
                                if adding {
                                    there.insert(part.name);
                                } else {
                                    there.remove(part.name);
                                }
                                look(&settings, &there);
                            }
                            Err(code) => {
                                looks.borrow_mut().refused.insert(format!("{what}: {code}"));
                                still.push(index);
                            }
                        }
                    }
                    waiting = still;
                    if waiting.len() == before || waiting.is_empty() {
                        break;
                    }
                }
                assert!(!adding || waiting.is_empty(), "{waiting:?} never came");
            }
            // One that starts or holds and one that ends are left.
            for exit in ids_out_of_rest(&settings, platform) {
                settings = without_box(&settings, &exit, platform);
            }
            assert!(kept_of(&settings, platform).made.workflow.exits.is_empty());
            as_drawn(
                &mut looks.borrow_mut(),
                "nothing left",
                &Shown::of(&settings, platform, on.1),
                &keys,
                on,
            );
        }
        eprintln!("{}: {} sets of entries", machine_name(on), known.len());
    });
    looks.finish("the lists built up and taken down");
    assert_eq!(looks.grey_though_free, BTreeSet::new());
    let expected: BTreeSet<String> = refused_by_the_lists()
        .iter()
        .map(|code| code.to_string())
        .collect();
    assert_eq!(looks.refused, expected);
}

/// The exits at rest, the commands from outside too.
fn ids_out_of_rest(settings: &AppSettings, platform: KeyPlatform) -> Vec<String> {
    let kept = kept_of(settings, platform);
    let exits = kept.made.workflow.exits_from(REST);
    exits.map(|exit| exit.id.clone()).collect()
}

// ---- The boxes of the page --------------------------------------------------

/// A box, or what belongs together of several, a person adds on the page.
struct Added {
    name: &'static str,
    /// Its key; every box with it is the addition's.
    keys: &'static str,
    edit: fn(&Drawn) -> Edit,
}

/// The workflow a person adds to, as the page has it.
struct Drawn {
    exits: Vec<Exit>,
    phases: std::collections::HashMap<u32, Phase>,
}

const HOME: Target = Target::Circle(REST);
/// The key the simplest workflow starts and ends with.
const FIRST: &str = "ctrl+f9";

impl Drawn {
    fn of(settings: &AppSettings, platform: KeyPlatform) -> Self {
        Self::by(&kept_of(settings, platform))
    }

    fn by(kept: &Kept) -> Self {
        Self {
            exits: kept.made.workflow.exits.clone(),
            phases: phases_of(&kept.made.workflow),
        }
    }

    fn press(&self, from: u32, keys: &str) -> &Exit {
        self.exits
            .iter()
            .find(|exit| {
                exit.from == from && exit.on == On::Press && exit.keys.as_deref() == Some(keys)
            })
            .unwrap_or_else(|| panic!("{keys} out of circle {from}"))
    }

    /// The box the first key starts with.
    fn begin(&self) -> &Exit {
        self.press(REST, FIRST)
    }

    /// The box the first key ends that recording with.
    fn finish(&self) -> &Exit {
        self.press(self.begin().to, FIRST)
    }

    /// The box the first key sends a spoken instruction with, where there
    /// is one.
    fn send(&self) -> Option<&Exit> {
        self.exits.iter().find(|exit| {
            self.phases.get(&exit.from) == Some(&Phase::Instruction)
                && exit.on == On::Press
                && crate::workflow::complete::testing::rests(&self.exits, exit.to)
                && exit.keys.as_deref() == Some(FIRST)
        })
    }

    fn text(&self) -> Target {
        Target::Circle(self.begin().to)
    }
}

/// A new box that does what box `like` does, as the page adds one
/// (`NewExitField.tsx`: its steps and `like`), or nothing.
fn adds(from: Target, on: On, keys: &str, to: Target, like: Option<&Exit>) -> Edit {
    Edit::AddExit {
        from,
        on,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        steps: like.map(|exit| exit.steps.clone()).unwrap_or_default(),
        like: like.map(|exit| exit.id.clone()),
    }
}

/// [`adds`] with steps of its own.
fn does(from: Target, on: On, keys: &str, to: Target, action: Action) -> Edit {
    Edit::AddExit {
        from,
        on,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        steps: vec![Step::of(action)],
        like: None,
    }
}

fn together(edits: Vec<Edit>) -> Edit {
    Edit::Several { edits }
}

fn second_start(drawn: &Drawn) -> Edit {
    adds(
        HOME,
        On::Press,
        "ctrl+f1",
        drawn.text(),
        Some(drawn.begin()),
    )
}

fn second_end(drawn: &Drawn) -> Edit {
    let finish = Some(drawn.finish());
    adds(drawn.text(), On::Press, "ctrl+f2", HOME, finish)
}

fn third_end(drawn: &Drawn) -> Edit {
    let finish = Some(drawn.finish());
    adds(drawn.text(), On::Press, "ctrl+f3", HOME, finish)
}

/// A key that records while it is held: let go of too soon, `short` says
/// what happens; after its hold time its release does what the first key's
/// press ends with.
fn holds(drawn: &Drawn, keys: &str, short: Edit) -> Edit {
    let (new, long) = (Target::New(1), Target::New(2));
    together(vec![
        adds(HOME, On::Press, keys, new, Some(drawn.begin())),
        short,
        adds(new, On::Time, keys, long, None),
        adds(long, On::Release, keys, HOME, Some(drawn.finish())),
    ])
}

fn hold_only(drawn: &Drawn) -> Edit {
    let short = Action::DiscardRecording;
    let short = does(Target::New(1), On::Release, "ctrl+f12", HOME, short);
    holds(drawn, "ctrl+f12", short)
}

fn tap_or_hold(drawn: &Drawn) -> Edit {
    let short = adds(Target::New(1), On::Release, "ctrl+f11", drawn.text(), None);
    holds(drawn, "ctrl+f11", short)
}

fn discard(drawn: &Drawn) -> Edit {
    let action = Action::DiscardRecording;
    does(drawn.text(), On::Press, "ctrl+f13", HOME, action)
}

/// A spoken instruction from rest, sent by its key's next press as the first
/// key sends one.
fn instruction(drawn: &Drawn) -> Edit {
    let new = Target::New(1);
    together(vec![
        does(HOME, On::Press, "ctrl+f14", new, Action::StartInstruction),
        adds(new, On::Press, "ctrl+f14", HOME, drawn.send()),
    ])
}

/// What is added on the page, in an order a person might take.
fn boxes(whole: bool) -> Vec<Added> {
    let added = |name, keys, edit| Added { name, keys, edit };
    let mut boxes = vec![
        added(
            "a second start key",
            "ctrl+f1",
            second_start as fn(&Drawn) -> Edit,
        ),
        added("a hold key", "ctrl+f12", hold_only),
        added("a key to tap or hold", "ctrl+f11", tap_or_hold),
        added("a second end key", "ctrl+f2", second_end),
        added("a third end key", "ctrl+f3", third_end),
        added("a key that discards", "ctrl+f13", discard),
    ];
    if whole {
        boxes.push(added("an instruction from rest", "ctrl+f14", instruction));
    }
    boxes
}

/// The keys drawn grey though this system registers such a key: what the
/// app registers during a recording stands for an entry of the lists, so a
/// key that discards, which stands for none, isn't registered. None on
/// Linux, which registers no key of its own during a recording.
const GREY_THOUGH_FREE: [&str; 1] = ["ctrl+f13"];

/// `settings` after `edit` on the page, with the change that undoes it.
fn changed(
    settings: &AppSettings,
    edit: &Edit,
    platform: KeyPlatform,
) -> Result<(AppSettings, Edit), Refused> {
    let mut settings = settings.clone();
    let done = stored::edit_layer(&mut settings, DEFAULT_PROFILE_ID, edit, platform)?;
    stored::settle(&mut settings, platform, None);
    Ok((settings, done.undo.expect("something changed")))
}

/// The entries of [`parts`] with `which` of their ids, put into the lists.
fn entries(on: Machine, which: impl Fn(&str) -> bool) -> AppSettings {
    let parts = parts(on.0);
    let some = parts.iter().filter(|part| which(part.id));
    some.fold(nothing(on), |settings, part| {
        with_part(&settings, part, on.0).expect("the lists take it")
    })
}

/// The first keys of the lists: the simplest workflow, or every entry of
/// [`parts`].
fn first_keys(on: Machine, whole: bool) -> AppSettings {
    entries(on, |id| whole || ["one_end", "one"].contains(&id))
}

/// A workflow with nothing in it but what it does: its boxes, without what
/// it was made from.
fn plain(settings: &AppSettings) -> crate::workflow::Workflow {
    let stored = workflow_stored(settings).expect("the workflow");
    bare(&crate::workflow::Workflow::from_json(stored).expect("it reads"))
}

/// What the boxes are put onto.
#[derive(Clone, Copy)]
enum Onto {
    /// The simplest workflow.
    OneKey,
    /// The simplest one with an instruction, which the box that begins one
    /// from rest ends as, and with the entries of [`parts`] of these ids.
    InstructionAnd(&'static [&'static str]),
    /// Every entry of [`parts`]; on macOS one of the two typed hold keys,
    /// each of which makes the workflow twice as large.
    EveryEntry,
}

impl Onto {
    fn name(self) -> String {
        match self {
            Onto::OneKey => "one key".to_string(),
            Onto::InstructionAnd(ids) => format!("one key, an instruction and {ids:?}"),
            Onto::EveryEntry => "every entry".to_string(),
        }
    }

    fn first_keys(self, on: Machine) -> AppSettings {
        match self {
            Onto::OneKey => first_keys(on, false),
            Onto::InstructionAnd(ids) => entries(on, |id| {
                // On Linux an instruction lies on a hold key, and the second
                // start key on an end.
                let needed = id == "held" || id == "post" && ids.contains(&"two");
                ["one_end", "one", "say"].contains(&id)
                    || ids.contains(&id)
                    || needed && on.0 == KeyPlatform::Linux
            }),
            Onto::EveryEntry => entries(on, |id| id != "typed2"),
        }
    }

    fn boxes(self) -> Vec<Added> {
        boxes(!matches!(self, Onto::OneKey))
    }
}

/// Boxes by their places in [`Onto::boxes`]: the order they are added in,
/// and the one they are taken away in.
type Order = (Vec<usize>, Vec<usize>);

/// Orders of all `len` boxes: their own and back, the last one first both
/// ways, and two at random.
fn orders(len: usize) -> [Order; 4] {
    let mut numbers = Numbers(0x5eed_2026_1224);
    let mut at_random = || (shuffled(len, &mut numbers), shuffled(len, &mut numbers));
    [
        ((0..len).collect(), (0..len).rev().collect()),
        ((0..len).rev().collect(), (0..len).rev().collect()),
        at_random(),
        at_random(),
    ]
}

/// The page's boxes put onto the first keys in each of `orders`, one after
/// the other, each looked at; then taken away again, box by box, until the
/// picture, the lists and the registered keys are those from before; and
/// each addition undone at once is as if it had never been.
fn added_and_taken_away(looks: &mut Looks, on: Machine, onto: Onto, orders: &[Order]) {
    let (platform, library) = on;
    let (boxes, entries) = (onto.boxes(), parts(platform));
    let keys: Vec<&str> = boxes
        .iter()
        .map(|added| added.keys)
        .chain(entries.iter().map(|part| part.keys))
        .collect();
    let first = Shown::of(&onto.first_keys(on), platform, library);
    let onto = onto.name();
    // What was looked at on the way down, by the settings as stored: the
    // same ones come again where the boxes before them went.
    let mut seen: Vec<(Value, Shown)> = Vec::new();
    for (up, down) in orders {
        let mut settings = AppSettings::clone(&first.start.settings);
        let mut kept = first.start.kept.clone();
        let mut there: Vec<&str> = Vec::new();
        for added in up.iter().map(|index| &boxes[*index]) {
            let edit = (added.edit)(&Drawn::by(&kept));
            let (next, undo) = match changed(&settings, &edit, platform) {
                Ok(changed) => changed,
                Err(code) => {
                    let what = format!("{} onto {onto} is refused: {code}", added.name);
                    looks.wrong.push(what);
                    continue;
                }
            };
            let (back, _) = changed(&next, &undo, platform).expect("undo");
            if plain(&back) != plain(&settings) || lists_of(&back) != lists_of(&settings) {
                looks
                    .wrong
                    .push(format!("{} undone is another workflow", added.name));
            }
            there.push(added.name);
            let shown = Shown::of(&next, platform, library);
            as_drawn(looks, &format!("{there:?} onto {onto}"), &shown, &keys, on);
            (settings, kept) = (next, shown.start.kept);
        }
        let mut last = 0;
        for added in down.iter().map(|index| &boxes[*index]) {
            let mut known = None;
            while let Some(exit) = kept
                .made
                .workflow
                .exits
                .iter()
                .find(|exit| exit.keys.as_deref() == Some(added.keys))
            {
                settings = without_box(&settings, &exit.id, platform);
                let stored = serde_json::to_value(&settings).expect("the settings as stored");
                known = seen.iter().position(|(one, _)| *one == stored);
                kept = match known {
                    Some(at) => seen[at].1.start.kept.clone(),
                    None => kept_of(&settings, platform),
                };
            }
            there.retain(|name| *name != added.name);
            last = known.unwrap_or_else(|| {
                let name = format!("{} gone, {there:?} onto {onto}", added.name);
                let shown = Shown::by(Keyboard::with(&settings, kept.clone(), platform, library));
                as_drawn(looks, &name, &shown, &keys, on);
                let stored = serde_json::to_value(&settings).expect("the settings as stored");
                seen.push((stored, shown));
                seen.len() - 1
            });
        }
        let last = &seen[last].1;
        let same = picture(&last.view) == picture(&first.view)
            && lists_of(&settings) == lists_of(&first.start.settings)
            && [false, true]
                .into_iter()
                .all(|recording| combos(last, recording) == combos(&first, recording));
        if !same {
            looks
                .wrong
                .push(format!("{up:?} onto {onto} all gone, and not as before"));
        }
    }
}

/// [`added_and_taken_away`] on every machine; the key that discards has to
/// be among the boxes.
fn boxes_do_what_the_picture_shows(onto: Onto, orders: &[Order]) {
    let looks = on_each_machine(|on, looks| {
        added_and_taken_away(&mut looks.borrow_mut(), on, onto, orders);
    });
    looks.finish(&format!("boxes onto {} and away again", onto.name()));
    let expected: BTreeSet<String> = match crate::settings::system_platform() {
        KeyPlatform::Linux => BTreeSet::new(),
        _ => GREY_THOUGH_FREE.map(str::to_string).into(),
    };
    assert_eq!(looks.grey_though_free, expected);
}

/// The boxes of the page added and taken away do what the picture shows.
///
/// All of them come together on one key and beside each entry of the lists,
/// in several orders, and one by one on every entry at once. All of them on
/// every entry at once would take long: the checks of a workflow go through
/// every set of keys that can be down (`workflow::walk`), so each key more
/// takes them about twice as long.
mod the_boxes_added_and_taken_away_do_what_the_picture_shows {
    use super::*;

    fn onto_one_key(order: usize) {
        boxes_do_what_the_picture_shows(Onto::OneKey, &orders(6)[order..=order]);
    }

    #[test]
    fn onto_one_key_in_their_order() {
        onto_one_key(0);
    }

    #[test]
    fn onto_one_key_the_last_first() {
        onto_one_key(1);
    }

    #[test]
    fn onto_one_key_at_random() {
        onto_one_key(2);
    }

    #[test]
    fn onto_one_key_at_random_again() {
        onto_one_key(3);
    }

    fn beside(ids: &'static [&'static str], order: usize) {
        boxes_do_what_the_picture_shows(Onto::InstructionAnd(ids), &orders(7)[order..=order]);
    }

    #[test]
    fn beside_an_instruction() {
        beside(&[], 2);
    }

    #[test]
    fn beside_an_end_that_post_processes() {
        beside(&["post"], 0);
    }

    #[test]
    fn beside_a_second_start_key() {
        beside(&["two"], 1);
    }

    #[test]
    fn beside_a_hold_key() {
        beside(&["held"], 2);
    }

    #[test]
    fn beside_an_end_on_its_own_key() {
        beside(&["own"], 3);
    }

    /// On macOS two typed ones, of which one takes over from the other.
    #[test]
    fn beside_further_hold_keys() {
        beside(&["typed", "typed2", "held2"], 3);
    }

    #[test]
    fn one_by_one_onto_every_entry() {
        let each: Vec<Order> = (0..7).map(|one| (vec![one], vec![one])).collect();
        boxes_do_what_the_picture_shows(Onto::EveryEntry, &each);
    }
}

// ---- States without a recording ---------------------------------------------

/// The key that leads into a state without a recording.
const SWITCH: &str = "ctrl+f15";
/// A key only such a state has a box for.
const THERE: &str = "ctrl+f16";

/// A box at rest that leads, without a step, into a state where nothing is
/// recorded, and back; there the first key, which starts at rest, only
/// leads back.
fn a_switch(_: &Drawn) -> Edit {
    let there = Target::New(1);
    together(vec![
        adds(HOME, On::Press, SWITCH, there, None),
        adds(there, On::Press, SWITCH, HOME, None),
        adds(there, On::Press, FIRST, HOME, None),
    ])
}

/// A prefix: the switch, then a key that starts a recording and so leads
/// out of the state again; at rest that key does nothing.
fn a_prefix(drawn: &Drawn) -> Edit {
    let there = Target::New(1);
    together(vec![
        adds(HOME, On::Press, SWITCH, there, None),
        adds(there, On::Press, SWITCH, HOME, None),
        adds(there, On::Press, THERE, drawn.text(), Some(drawn.begin())),
    ])
}

/// A state that stays over dictations: the first key records there too, but
/// its end leads back into the state, until a key leads out of it.
fn a_state_that_stays(drawn: &Drawn) -> Edit {
    let (there, recording) = (Target::New(1), Target::New(2));
    together(vec![
        adds(HOME, On::Press, SWITCH, there, None),
        adds(there, On::Press, SWITCH, HOME, None),
        adds(there, On::Press, THERE, HOME, None),
        adds(there, On::Press, FIRST, recording, Some(drawn.begin())),
        adds(recording, On::Press, FIRST, there, Some(drawn.finish())),
    ])
}

/// An end that leads into such a state instead of to rest.
fn an_end_into_a_state(drawn: &Drawn) -> Edit {
    let there = Target::New(1);
    together(vec![
        adds(there, On::Press, SWITCH, HOME, None),
        Edit::SetTarget {
            exit: drawn.finish().id.clone(),
            to: there,
        },
    ])
}

/// The first key's workflow with `edit` on the page.
fn with_state(on: Machine, edit: fn(&Drawn) -> Edit) -> AppSettings {
    let first = first_keys(on, false);
    let edit = edit(&Drawn::of(&first, on.0));
    changed(&first, &edit, on.0).expect("the page takes it").0
}

/// Taps `keys` one after the other and tells of each what it did, or that
/// it reached the app in front.
fn taps(settings: &AppSettings, on: Machine, keys: &[&str]) -> Vec<String> {
    let mut keyboard = Keyboard::new(settings, on.0, on.1);
    keys.iter()
        .map(|combo| {
            keyboard.did.clear();
            keyboard.reached.clear();
            keyboard.press(combo);
            keyboard.release(combo);
            if keyboard.reached.is_empty() {
                keyboard.did.join(", ")
            } else {
                "to the app".to_string()
            }
        })
        .collect()
}

const STARTS: &str = "start_recording";
const ENDS: &str = "stop_recording as Key(\"one_end\")";
const TO_THE_APP: &str = "to the app";

/// `edit`'s picture beside the keys, and `keys` tapped with what each does.
fn a_state_works(what: &str, edit: fn(&Drawn) -> Edit, tapped: &[(&str, &str)]) {
    let looks = on_each_machine(|on, looks| {
        let settings = with_state(on, edit);
        let mut looks = looks.borrow_mut();
        let (keys, expected): (Vec<&str>, Vec<&str>) = tapped.iter().copied().unzip();
        let did = taps(&settings, on, &keys);
        if did != expected {
            looks.wrong.push(format!(
                "{}: {keys:?} did {did:?}, not {expected:?}",
                machine_name(on)
            ));
        }
        let shown = Shown::of(&settings, on.0, on.1);
        as_drawn(&mut looks, what, &shown, &[FIRST, SWITCH, THERE], on);
        let grey = std::mem::take(&mut looks.grey_though_free);
        if !grey.is_empty() {
            looks
                .wrong
                .push(format!("{}: {grey:?} drawn grey", machine_name(on)));
        }
    });
    looks.finish(what);
}

#[test]
fn a_box_switches_into_a_state_without_a_recording_and_back() {
    a_state_works(
        "a switch",
        a_switch,
        &[
            (SWITCH, ""),
            (SWITCH, ""),
            (FIRST, STARTS),
            (FIRST, ENDS),
            (SWITCH, ""),
            // There it only leads back.
            (FIRST, ""),
            (FIRST, STARTS),
            (FIRST, ENDS),
        ],
    );
}

#[test]
fn a_prefix_gives_the_next_key_another_meaning_once() {
    a_state_works(
        "a prefix",
        a_prefix,
        &[
            (THERE, TO_THE_APP),
            (SWITCH, ""),
            (THERE, STARTS),
            (FIRST, ENDS),
            (THERE, TO_THE_APP),
        ],
    );
}

#[test]
fn a_state_stays_over_two_dictations_until_a_key_leads_out_of_it() {
    a_state_works(
        "a state that stays",
        a_state_that_stays,
        &[
            (THERE, TO_THE_APP),
            (SWITCH, ""),
            (FIRST, STARTS),
            (FIRST, ENDS),
            (FIRST, STARTS),
            (FIRST, ENDS),
            // Still there: at rest this key goes to the app.
            (THERE, ""),
            (THERE, TO_THE_APP),
        ],
    );
}

/// The key that begins that recording has no box for its release there: the
/// picture has a place for it instead and names no key down, while it is still
/// down for the run. Pressed again as it is, it ends nothing; let go of at that
/// place, it changes nothing, and its next press ends the recording.
#[test]
fn a_key_goes_up_at_the_place_of_its_release_before_its_next_press_ends() {
    for on in machines() {
        let what = machine_name(on);
        let settings = with_state(on, a_state_that_stays);
        let Shown { start, view } = Shown::of(&settings, on.0, on.1);
        let after = |from: u32, keys: &str| {
            let mut ways = view.diagram.transitions.iter();
            let way = ways
                .find(|way| way.from == from && way.on == WorkflowMoves::Press && way.keys == keys);
            way.and_then(|way| way.to).expect("a state")
        };
        let recording = after(after(0, SWITCH), FIRST);
        let held = &view.diagram.states[recording as usize].held;
        assert!(held.is_empty(), "{what}: {held:?}");
        let places = view.diagram.missing_ends.iter();
        let places = places.filter(|place| place.from == recording);
        let places: Vec<&str> = places.map(|place| place.keys.as_str()).collect();
        assert_eq!(places, [FIRST], "{what}");

        let mut keyboard = start;
        keyboard.press(SWITCH);
        keyboard.release(SWITCH);
        keyboard.press(FIRST);
        assert_eq!(keyboard.did, [STARTS], "{what}");
        assert_eq!(keyboard.down_for_the_run(), [FIRST], "{what}");
        keyboard.did.clear();
        let mut again = keyboard.clone();
        again.press(FIRST);
        assert!(again.did.is_empty(), "{what}: {:?}", again.did);
        assert_eq!(again.phase(), (true, true), "{what}");

        keyboard.release(FIRST);
        assert!(keyboard.did.is_empty(), "{what}: {:?}", keyboard.did);
        assert_eq!(keyboard.phase(), (true, true), "{what}");
        assert!(keyboard.down_for_the_run().is_empty(), "{what}");
        keyboard.press(FIRST);
        assert_eq!(keyboard.did, [ENDS], "{what}");
        assert_eq!(keyboard.phase(), (false, false), "{what}");
    }
}

#[test]
fn an_end_may_lead_into_a_state_without_a_recording() {
    a_state_works(
        "an end into a state",
        an_end_into_a_state,
        &[
            (SWITCH, TO_THE_APP),
            (FIRST, STARTS),
            (FIRST, ENDS),
            (SWITCH, ""),
            (SWITCH, TO_THE_APP),
        ],
    );
}

// ---- What the page refuses ---------------------------------------------------

/// The page takes every box away, the commands' too, and the settings then
/// hold a workflow without any. A recording is built up from there with an
/// end that says itself what it does, but not with one like a box that is
/// gone. Undo brings the last box back, and a template makes a workflow anew.
#[test]
fn a_workflow_is_built_up_from_nothing() {
    for on in machines() {
        let platform = on.0;
        let first = first_keys(on, false);
        let drawn = Drawn::of(&first, platform);
        let mut empty = first.clone();
        let mut undo = None;
        for exit in ids_out_of_rest(&first, platform) {
            let (next, back) =
                changed(&empty, &Edit::RemoveExit { exit }, platform).expect("it goes");
            empty = next;
            undo = Some(back);
        }
        assert_eq!(plain(&empty).exits, []);
        let onto_nothing = |like: Option<&Exit>| {
            let new = Target::New;
            let mut ends = adds(new(2), On::Press, FIRST, new(3), Some(drawn.finish()));
            if let Edit::AddExit { like: of, .. } = &mut ends {
                *of = like.map(|exit| exit.id.clone());
            }
            let begins = does(
                HOME,
                On::Press,
                FIRST,
                Target::New(1),
                Action::StartRecording,
            );
            let up = |from: Target, to: Target| adds(from, On::Release, FIRST, to, None);
            let edits = vec![begins, up(new(1), new(2)), ends, up(new(3), HOME)];
            changed(&empty, &together(edits), platform).map(|(next, _)| next)
        };
        let from_nothing = onto_nothing(None).expect("an end of its own");
        // "That part of the workflow isn't there any more …"
        let gone = onto_nothing(Some(drawn.finish()))
            .expect_err("refused")
            .code;
        assert!(gone.starts_with("exit-not-found:"), "{gone}");
        let (back, _) = changed(&empty, &undo.expect("the last one's"), platform).expect("undo");
        assert!(!plain(&back).exits.is_empty());
        let mut anew = empty.clone();
        stored::apply_template(
            &mut anew,
            DEFAULT_PROFILE_ID,
            crate::workflow::templates::Template::OneKeyAsSpoken,
            platform,
        )
        .expect("a template");
        stored::settle(&mut anew, platform, None);
        let mut looks = Looks::default();
        let shown = Shown::of(&anew, platform, on.1);
        as_drawn(&mut looks, "a template onto nothing", &shown, &[FIRST], on);
        looks.finish("a template onto nothing");
        let mut looks = Looks::default();
        let shown = Shown::of(&from_nothing, platform, on.1);
        as_drawn(&mut looks, "built up from nothing", &shown, &[FIRST], on);
        looks.finish("built up from nothing");
    }
}

/// The page's own refusals while building up, each with its code: an end of
/// another's entry that alone post-processes, and an end that leaves the recording running.
#[test]
fn the_page_refuses_what_the_app_can_t_carry_out() {
    for on in machines() {
        let first = first_keys(on, false);
        let drawn = Drawn::of(&first, on.0);
        let finish = drawn.finish();
        let mut post_processed = finish.steps.clone();
        post_processed.insert(2, Step::of(Action::PostProcess));
        let end = |steps: &[Step], like: Option<&Exit>| Edit::AddExit {
            from: drawn.text(),
            on: On::Press,
            keys: Some("ctrl+f2".to_string()),
            ms: None,
            to: HOME,
            steps: steps.to_vec(),
            like: like.map(|exit| exit.id.clone()),
        };
        let cases = [
            ("breaks:recording-left-running", end(&[], None)),
            (
                "breaks:key-twice",
                adds(HOME, On::Press, FIRST, drawn.text(), Some(drawn.begin())),
            ),
        ];
        for (code, edit) in cases {
            let refused = changed(&first, &edit, on.0).expect_err(code);
            assert!(refused.code.starts_with(code), "{code}: {refused}");
        }
        // An end that does something else than the one it was drawn like, and
        // a state without a way out of it, go in.
        let without_a_way = together(vec![
            adds(HOME, On::Press, SWITCH, Target::New(1), None),
            adds(Target::New(1), On::Release, SWITCH, Target::New(2), None),
        ]);
        for edit in [end(&post_processed, Some(finish)), without_a_way] {
            changed(&first, &edit, on.0).expect("it goes in");
        }
    }
}

/// The end of the first key changed on the page, for every box of that end
/// at once: post-processed, with a text and a key after it; each change is
/// what the end then carries out, and undone it is as before.
#[test]
fn an_end_changed_on_the_page_carries_out_what_its_box_says() {
    let looks = on_each_machine(|on, looks| {
        let mut looks = looks.borrow_mut();
        let mut settings = first_keys(on, false);
        let hold = hold_only(&Drawn::of(&settings, on.0));
        settings = changed(&settings, &hold, on.0).expect("a hold key").0;
        let mut undone = Vec::new();
        let post_process = Step::of(Action::PostProcess);
        let enter = Step::with_key(Action::SendKey, "Enter");
        for (what, at, step) in [
            ("post-processed", 2, post_process),
            ("a text after it", 5, Step::type_text("\n")),
            ("a key after that", 6, enter),
        ] {
            let finish = Drawn::of(&settings, on.0).finish().clone();
            let mut steps = finish.steps;
            steps.insert(at, step);
            let exit = finish.id;
            let edit = Edit::SetStepsOfEnd { exit, steps };
            let (next, undo) = changed(&settings, &edit, on.0).expect(what);
            undone.push((settings, undo));
            settings = next;
            let shown = Shown::of(&settings, on.0, on.1);
            as_drawn(&mut looks, what, &shown, &[FIRST, "ctrl+f12"], on);
        }
        while let Some((before, undo)) = undone.pop() {
            settings = changed(&settings, &undo, on.0).expect("undo").0;
            if plain(&settings) != plain(&before) {
                looks.wrong.push("an end undone is another".to_string());
            }
        }
    });
    looks.finish("an end changed on the page");
}

/// Escape drops a recording whichever key of the picture began it, held or
/// not, and the first key starts anew; it lies outside the workflow and is
/// in no box. The keys that begin one are those of the page's boxes on one
/// key, and those of every entry with the box that needs an instruction
/// there.
#[test]
fn a_recording_cancelled_leaves_every_key_as_at_rest() {
    let looks = on_each_machine(|on, looks| {
        let mut looks = looks.borrow_mut();
        for (whole, boxes) in [(false, boxes(false)), (true, boxes(true).split_off(6))] {
            let mut settings = first_keys(on, whole);
            for added in boxes {
                let edit = (added.edit)(&Drawn::of(&settings, on.0));
                settings = changed(&settings, &edit, on.0).expect(added.name).0;
            }
            let start = Keyboard::new(&settings, on.0, on.1);
            let at_rest = start.kept.made.workflow.exits_from(REST);
            for exit in at_rest.filter(|exit| exit.on == On::Press) {
                let keys = exit.keys.as_deref().unwrap_or_default();
                for held in [false, true] {
                    let mut keyboard = start.clone();
                    keyboard.press(keys);
                    if !held {
                        keyboard.release(keys);
                    }
                    let began = keyboard.phase().0;
                    keyboard.cancel();
                    let after = keyboard.phase();
                    if held {
                        keyboard.release(keys);
                    }
                    keyboard.did.clear();
                    keyboard.press(FIRST);
                    keyboard.release(FIRST);
                    looks.steps += 1;
                    if after != (false, false) || keyboard.did != [STARTS] {
                        looks.wrong.push(format!(
                            "{}: {keys}, held {held}, began a recording: {began}; cancelled it is \
                             {after:?}, and then {FIRST} did {:?}",
                            machine_name(on),
                            keyboard.did
                        ));
                    }
                }
            }
        }
    });
    none_wrong("a recording cancelled", looks.steps, &looks.wrong);
}

/// A recording begun by two boxes added alone, into a state nothing leads out
/// of: it runs on, and Escape ends it.
#[test]
fn escape_ends_a_recording_in_a_state_without_an_end() {
    for on in machines() {
        let what = machine_name(on);
        let first = first_keys(on, false);
        let steps = Drawn::of(&first, on.0).begin().steps.clone();
        let adds = |from: Target, event: On, to: Target, steps: &[Step]| Edit::AddExit {
            from,
            on: event,
            keys: Some(SWITCH.to_string()),
            ms: None,
            to,
            steps: steps.to_vec(),
            like: None,
        };
        let edit = together(vec![
            adds(HOME, On::Press, Target::New(1), &steps),
            adds(Target::New(1), On::Release, Target::New(2), &[]),
        ]);
        let (settings, _) = changed(&first, &edit, on.0).expect("it goes in");
        let mut keyboard = Keyboard::new(&settings, on.0, on.1);
        keyboard.press(SWITCH);
        keyboard.release(SWITCH);
        assert!(keyboard.phase().0, "{what}: it records");
        keyboard.cancel();
        assert_eq!(keyboard.phase(), (false, false), "{what}");
        keyboard.did.clear();
        keyboard.press(FIRST);
        keyboard.release(FIRST);
        assert_eq!(keyboard.did, [STARTS], "{what}");
    }
}

/// A hold key pressed while another one's hold time still runs: the first
/// recording is dropped and `start`'s, a box at rest, begins.
fn takes_over(drawn: &Drawn, start: &Exit) -> Edit {
    let held = drawn.press(REST, "ctrl+f12");
    Edit::AddExit {
        from: Target::Circle(held.to),
        on: On::Press,
        keys: start.keys.clone(),
        ms: None,
        to: Target::Circle(start.to),
        steps: vec![
            Step::of(Action::DiscardRecording),
            Step::of(Action::StartRecording),
        ],
        like: Some(start.id.clone()),
    }
}

/// Today the coordinator carries out ends and cuts of a key pressed during
/// a recording that shows (`press_as_ruled`), not a recording dropped for
/// another; only a typed hold key on macOS is taken over, whose recording is
/// still secret, which the lists' tests above play.
#[test]
#[ignore = "a recording that shows is never dropped for another key's: the press does nothing, though the box is drawn as heard"]
fn a_key_takes_over_from_a_hold_key() {
    let looks = on_each_machine(|on, looks| {
        let mut settings = first_keys(on, false);
        for edit in [hold_only as fn(&Drawn) -> Edit, tap_or_hold] {
            let edit = edit(&Drawn::of(&settings, on.0));
            settings = changed(&settings, &edit, on.0).expect("a hold key").0;
        }
        let drawn = Drawn::of(&settings, on.0);
        // The key of a start of its own can't: such a start is one at rest.
        let own = takes_over(&drawn, drawn.press(REST, "ctrl+f11"));
        let refused = changed(&settings, &own, on.0).expect_err("refused").code;
        assert!(refused.starts_with("unnamed:"), "{refused}");
        let first = takes_over(&drawn, drawn.begin());
        settings = changed(&settings, &first, on.0).expect("the first key").0;
        let keys = [FIRST, "ctrl+f11", "ctrl+f12"];
        let shown = Shown::of(&settings, on.0, on.1);
        as_drawn(&mut looks.borrow_mut(), "a take-over", &shown, &keys, on);
    });
    looks.finish("a key that takes over");
}

/// How the recording ends of a key at rest, `keys`, pressed while the
/// dictation before it is still at work and let go of long after: the
/// coordinator starts it once that one is done, outside the run.
fn held_while_busy(kept: &std::sync::Arc<Kept>, keys: &str) -> Option<crate::end_keys::EndChoice> {
    use super::*;
    let mut rest = kept.made.workflow.exits_from(REST);
    let exit = rest.find(|exit| exit.keys.as_deref() == Some(keys))?;
    let Some(Origin::Starts { binding_id }) = kept.made.origins.get(&exit.id) else {
        return None;
    };
    let t0 = Instant::now();
    let edge = |pressed: bool, after: u64| InputEvent {
        binding_id: binding_id.clone(),
        hotkey_string: keys.to_string(),
        is_pressed: pressed,
        hold_threshold: Duration::from_millis(300),
        external: None,
        received_at: t0 + Duration::from_millis(after),
        roles: kept.roles.get(binding_id).cloned().unwrap_or_default(),
    };
    let mut state = CoordinatorState::new();
    state.stage = Stage::Processing;
    let at = |after| Some(t0 + Duration::from_millis(after));
    state.follow.offer_in(Some(kept.clone()), None, at(0));
    assert_eq!(state.on_input(edge(true, 0), t0), None);
    state.settle_follow();
    match state.on_processing_finished()? {
        Effect::Start { binding_id, .. } => state.on_start_result(&binding_id, true),
        other => panic!("{keys}: {other:?}"),
    }
    state.settle_follow();
    state.follow.offer_in(Some(kept.clone()), None, at(2_000));
    let up = edge(false, 2_000);
    let effect = state.on_input(up, t0 + Duration::from_millis(2_000));
    match effect.or_else(|| state.on_grace_expired())? {
        Effect::Stop { end, .. } => Some(end),
        other => panic!("{keys}: {other:?}"),
    }
}

/// A key drawn to record while it is held, its release like any end there
/// is, pressed while the dictation before it is still at work: it ends as
/// the box of its release says.
#[test]
fn a_key_held_while_a_dictation_is_at_work_ends_as_its_box_says() {
    let looks = on_each_machine(|on, looks| {
        let mut looks = looks.borrow_mut();
        let settings = first_keys(on, true);
        let drawn = Drawn::of(&settings, on.0);
        let text = drawn.begin().to;
        let ends = drawn.exits.iter().filter(|exit| {
            let stops = exit.steps.first().map(|step| &step.action) == Some(&Action::StopRecording);
            exit.from == text
                && exit.on == On::Press
                && crate::workflow::complete::testing::rests(&drawn.exits, exit.to)
                && stops
        });
        for finish in ends {
            let (new, long, keys) = (Target::New(1), Target::New(2), "ctrl+f12");
            let short = does(new, On::Release, keys, HOME, Action::DiscardRecording);
            let edit = together(vec![
                adds(HOME, On::Press, keys, new, Some(drawn.begin())),
                short,
                adds(new, On::Time, keys, long, None),
                adds(long, On::Release, keys, HOME, Some(finish)),
            ]);
            let (settings, _) = changed(&settings, &edit, on.0).expect("the page takes it");
            let kept = kept_of(&settings, on.0);
            let says = kept.made.origins.get(&finish.id);
            let does = held_while_busy(&kept, keys);
            looks.steps += 1;
            if does.clone().map(Origin::Ends).as_ref() != says {
                let name = machine_name(on);
                looks.wrong.push(format!(
                    "{name}, like {:?}: {says:?}, {does:?}",
                    finish.keys
                ));
            }
        }
    });
    assert!(looks.steps >= 4, "only {} looked at", looks.steps);
    none_wrong("a key held while busy", looks.steps, &looks.wrong);
}
