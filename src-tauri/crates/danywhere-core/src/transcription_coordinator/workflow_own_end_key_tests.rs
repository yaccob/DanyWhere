//! A box a person draws in a circle of a recording on a key of its own, as
//! the page does it: a new circle whose way back is "like" an end there is.
//! Changed, stored, registered and pressed as in the app, with the keyboard
//! free and held by another app, each such key does what its box says, and
//! no recording runs that a drawn end can't end.

use std::hash::{Hash, Hasher};

use super::*;
use crate::workflow::edit::Target;
use crate::workflow::tests::random_lists::{random_values, Numbers};
use crate::workflow::{phases_of, Action, Exit, Origin, Phase, Step};

const WORK: &str = "profile_1795300000001";

/// Every key pressed here: the lists' and those of the boxes drawn.
const KEYS: [&str; 10] = [
    "ctrl+space",
    "ctrl+x",
    "ctrl+return",
    "ctrl+shift+return",
    "tab",
    "ctrl+f8",
    "ctrl+f9",
    "ctrl+f10",
    "ctrl+f11",
    "ctrl+f12",
];

/// What a drawn box does, by the box of the lists it is like.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Like {
    /// It ends as the end on this key.
    End(&'static str),
    /// It ends as the release of the hold shortcut on this key.
    Release(&'static str),
    /// It goes on to the instruction, in a new circle which ends by ⌃↩ and
    /// by [`SPOKEN_END`], a key of its own there too.
    Instruction,
    /// It ends a spoken instruction as the end on this key.
    SpokenEnd(&'static str),
}

const SPOKEN_END: &str = "ctrl+f9";

/// A new circle: the key at rest that starts into it, and its boxes.
type Circle = (&'static str, Vec<(&'static str, Like)>);

fn lists(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    let mut lists = stored_on(platform, library);
    lists.start_keys = vec![start("start", "ctrl+space")];
    lists.hold_keys = vec![end("x", "ctrl+x")];
    let mut enter = end("enter", "ctrl+return");
    enter.append_text = "\n".to_string();
    lists.end_keys = vec![
        end("press", "ctrl+space"),
        enter,
        end("quote", "ctrl+shift+return"),
    ];
    settled(lists, platform)
}

fn kept_of(settings: &AppSettings, platform: KeyPlatform) -> Arc<Kept> {
    workflow_for(
        rules_decide(),
        settings,
        platform,
        settings.keyboard_implementation,
    )
}

/// The box of `kept`'s workflow `like` names.
fn like_box(kept: &Kept, like: Like) -> Exit {
    let workflow = &kept.made.workflow;
    let phases = phases_of(workflow);
    let found = workflow.exits.iter().find(|exit| {
        let phase = phases.get(&exit.from);
        let spoken = phase == Some(&Phase::Instruction);
        let of_a_text = !spoken && !matches!(phase, None | Some(Phase::Idle | Phase::Secret));
        let on = |how: On, key: &str| exit.on == how && exit.keys.as_deref() == Some(key);
        let origin = kept.made.origins.get(&exit.id);
        let ends = matches!(origin, Some(Origin::Ends(_)));
        match like {
            Like::End(key) => of_a_text && ends && on(On::Press, key),
            Like::Release(key) => of_a_text && ends && on(On::Release, key),
            Like::SpokenEnd(key) => spoken && ends && on(On::Press, key),
            Like::Instruction => {
                let instructs = matches!(origin, Some(Origin::Instructs { .. }));
                of_a_text && instructs && exit.on == On::Press
            }
        }
    });
    found
        .unwrap_or_else(|| panic!("a box like {like:?}"))
        .clone()
}

/// What the page asks for to draw `circles` beside `kept`'s workflow.
fn drawing(kept: &Kept, circles: &[Circle]) -> Edit {
    let press = |from, key: &str, to, steps, like| Edit::AddExit {
        from,
        on: On::Press,
        keys: Some(key.to_string()),
        ms: None,
        to,
        steps,
        like,
    };
    let rest = Target::Circle(REST);
    let mut edits = Vec::new();
    for (new, (start, boxes)) in (1..).zip(circles) {
        let begin = vec![Step::of(Action::StartRecording)];
        edits.push(press(rest, start, Target::New(new), begin, None));
        for (at, (key, like)) in (0..).zip(boxes) {
            let to = match like {
                Like::Instruction => Target::New(10 * new + at),
                _ => rest,
            };
            let box_ = like_box(kept, *like);
            edits.push(press(Target::New(new), key, to, box_.steps, Some(box_.id)));
            if *like == Like::Instruction {
                let end = like_box(kept, Like::SpokenEnd("ctrl+return"));
                for key in ["ctrl+return", SPOKEN_END] {
                    let (steps, id) = (end.steps.clone(), Some(end.id.clone()));
                    edits.push(press(to, key, rest, steps, id));
                }
            }
        }
    }
    // A new box has no rule for the pieces: the one of the box it is like,
    // where that has one. The new boxes are w1, w2 and so on.
    let rules: Vec<Edit> = (1..)
        .zip(&edits)
        .filter_map(|(new, edit)| {
            let Edit::AddExit {
                like: Some(like), ..
            } = edit
            else {
                return None;
            };
            let mut exits = kept.made.workflow.exits.iter();
            let pieces = exits.find(|exit| &exit.id == like)?.pieces.clone()?;
            Some(Edit::SetPieces {
                exit: format!("w{new}"),
                pieces: Some(pieces),
            })
        })
        .collect();
    edits.extend(rules);
    Edit::Several { edits }
}

/// `edit` in `layer`, stored as the page stores it.
fn edited(
    settings: &AppSettings,
    layer: &str,
    edit: &Edit,
    platform: KeyPlatform,
) -> Result<AppSettings, String> {
    let mut settings = settings.clone();
    stored::edit_layer(&mut settings, layer, edit, platform)
        .map_err(|refused| format!("{refused:?}"))?;
    stored::settle(&mut settings, platform, None);
    Ok(settings)
}

fn with_circles(settings: &AppSettings, circles: &[Circle], platform: KeyPlatform) -> AppSettings {
    let drawing = drawing(&kept_of(settings, platform), circles);
    edited(settings, DEFAULT_PROFILE_ID, &drawing, platform)
        .unwrap_or_else(|why| panic!("{platform:?}, {circles:?}: {why}"))
}

/// The settings with the values of `layer`, whose keys apply.
fn in_layer(settings: &AppSettings, layer: &str) -> AppSettings {
    let profile = settings.profiles.iter().find(|one| one.id == layer);
    crate::app_profiles::with_values(settings, profile.map(|one| &one.values))
}

fn stops(kept: &Kept, exit: &Exit) -> String {
    match kept.made.origins.get(&exit.id) {
        Some(Origin::Ends(end)) => format!("stop_recording as {end:?}"),
        other => panic!("{} stands for {other:?}", exit.id),
    }
}

impl Keyboard {
    /// The keys `to` was made with apply from now on, a recording that runs
    /// goes on.
    fn switch_to(&mut self, to: &Self) {
        self.settings = to.settings.clone();
        self.kept = to.kept.clone();
        self.at_rest = to.at_rest.clone();
        self.recording = to.recording.clone();
        self.layer = to.layer;
    }

    fn let_go_of_all(&mut self) {
        for down in self.down.clone() {
            self.release(&down.combo);
        }
    }

    /// The boxes that end the recording that shows now by a key, out of the
    /// circle it is in; `None` where the run is out of step with it.
    fn ends_drawn_here(&self) -> Option<Vec<Exit>> {
        let circle = self.state.follow.circle()?;
        let workflow = &self.kept.made.workflow;
        let ends = workflow
            .exits_from(circle)
            .filter(|exit| exit.on == On::Press && exit.keys.as_deref() != Some(OTHER_KEY))
            .filter(|exit| matches!(self.kept.made.origins.get(&exit.id), Some(Origin::Ends(_))))
            .cloned()
            .collect();
        Some(ends)
    }

    /// Presses each end drawn in the circle the recording is in once every
    /// key is up: one that comes to DanyWhere here ends it as its box says.
    /// How many did, and what went wrong.
    fn try_the_ends_drawn(&self, what: &str, wrong: &mut Vec<String>) -> usize {
        let mut up = self.clone();
        up.let_go_of_all();
        if up.phase() != (true, true) {
            return 0;
        }
        let mut ended = 0;
        let drawn = up.ends_drawn_here();
        let out_of_step = drawn.is_none();
        let drawn = drawn.unwrap_or_default();
        if drawn.is_empty() && !out_of_step {
            // A circle that only goes on to the instruction.
            return 0;
        }
        for exit in &drawn {
            let keys = exit.keys.as_deref().unwrap_or_default();
            let grey = up.hears(keys).is_none();
            if grey && up.platform == KeyPlatform::Linux {
                continue;
            }
            let mut keyboard = up.clone();
            keyboard.did.clear();
            keyboard.press(keys);
            keyboard.release(keys);
            if grey || keyboard.did != [stops(&up.kept, exit)] || keyboard.phase().0 {
                wrong.push(format!(
                    "{what}: {keys} in circle {} is{} grey and did {:?}",
                    exit.from,
                    if grey { "" } else { "n't" },
                    keyboard.did
                ));
            } else {
                ended += 1;
            }
        }
        if out_of_step && up.platform != KeyPlatform::Linux {
            // Out of step after a change of the profile: the keys of the one
            // in use now end it, each as its shortcut or its box does.
            let ends = up
                .recording
                .iter()
                .filter(|one| crate::end_keys::end_id_of(&one.id).is_some());
            for keys in ends.map(|one| &one.current_binding) {
                let mut keyboard = up.clone();
                keyboard.press(keys);
                keyboard.release(keys);
                if keyboard.phase().0 {
                    wrong.push(format!("{what}: {keys} doesn't end it, out of step"));
                } else {
                    ended += 1;
                }
            }
        }
        if ended == 0 && up.platform != KeyPlatform::Linux {
            wrong.push(format!("{what}: no key ends it, drawn are {drawn:?}"));
        }
        ended
    }
}

/// The free keyboard, and on macOS the one another app holds.
fn keyboards(
    settings: &AppSettings,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<(&'static str, Keyboard)> {
    let mut all = vec![("free", Keyboard::new(settings, platform, library))];
    if platform == KeyPlatform::Macos && library == KeyboardImplementation::HandyKeys {
        all.push(("held by another app", Keyboard::locked(settings)));
    }
    all
}

/// What a person may draw: a key of its own in one circle and in two, the
/// same and others, several for one end, a key that means something else in
/// another circle, and an end as a release's.
fn drawings() -> Vec<Vec<Circle>> {
    use Like::{End, Instruction, Release};
    let enter = End("ctrl+return");
    let quote = End("ctrl+shift+return");
    vec![
        vec![("ctrl+f11", vec![("ctrl+f12", enter)])],
        vec![(
            "ctrl+f11",
            vec![("ctrl+f12", enter), ("ctrl+f10", enter), ("ctrl+f9", enter)],
        )],
        vec![
            ("ctrl+f11", vec![("ctrl+f12", enter)]),
            ("ctrl+f8", vec![("ctrl+f12", enter)]),
        ],
        vec![
            ("ctrl+f11", vec![("ctrl+f12", enter)]),
            ("ctrl+f8", vec![("ctrl+f10", enter)]),
        ],
        vec![
            ("ctrl+f11", vec![("ctrl+f12", enter)]),
            ("ctrl+f8", vec![("ctrl+f12", quote)]),
        ],
        vec![
            ("ctrl+f11", vec![("ctrl+f12", enter)]),
            (
                "ctrl+f8",
                vec![("ctrl+f12", Instruction), ("ctrl+f10", enter)],
            ),
        ],
        vec![
            (
                "ctrl+f11",
                vec![("ctrl+f12", Instruction), ("ctrl+f10", enter)],
            ),
            ("ctrl+f8", vec![("ctrl+f12", enter)]),
        ],
        vec![(
            "ctrl+f11",
            vec![("ctrl+return", Instruction), ("ctrl+f12", enter)],
        )],
        vec![("ctrl+f11", vec![("tab", enter), ("ctrl+f12", quote)])],
        vec![("ctrl+f11", vec![("ctrl+f12", Release("ctrl+x"))])],
        vec![("ctrl+f11", vec![("ctrl+f12", enter), ("ctrl+f8", enter)])],
        vec![
            ("ctrl+f11", vec![("ctrl+f8", enter)]),
            ("ctrl+f8", vec![("ctrl+f11", quote)]),
        ],
    ]
}

/// Goes through every drawing on every system and library here.
fn each_drawing(mut each: impl FnMut(&str, &[Circle], &AppSettings, KeyPlatform)) {
    for platform in systems_changed_here() {
        for library in LIBRARIES {
            let lists = lists(platform, library);
            for circles in drawings() {
                let what = format!(
                    "{} with {}, {circles:?}",
                    system_name(platform),
                    library_name(library)
                );
                each(
                    &what,
                    &circles,
                    &with_circles(&lists, &circles, platform),
                    platform,
                );
            }
        }
    }
}

/// Start, then the box's key, the start key let go of before or after it:
/// the recording ends, or goes on to the instruction, as its box says. All
/// of these boxes run, but on Linux, which registers no key of a recording's
/// besides those at rest: such a box doesn't, nor a start without another.
#[test]
fn a_key_of_its_own_does_what_its_box_says() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    let (mut pressed, mut wrong) = (0, Vec::new());
    each_drawing(|what, circles, settings, platform| {
        let library = settings.keyboard_implementation;
        let kept = kept_of(settings, platform);
        let workflow = &kept.made.workflow;
        let at_rest = |key: &str| {
            let mut exits = workflow.exits_from(REST);
            exits.find(|exit| exit.on == On::Press && exit.keys.as_deref() == Some(key))
        };
        // Linux hears the keys at rest alone.
        let unheard = |key: &str| platform == KeyPlatform::Linux && at_rest(key).is_none();
        for (start, boxes) in circles {
            let Some(begins) = at_rest(start) else {
                assert!(boxes.iter().all(|(key, _)| unheard(key)), "{what}: {start}");
                for (held_by, mut keyboard) in keyboards(settings, platform, library) {
                    keyboard.press(start);
                    keyboard.release(start);
                    pressed += 1;
                    if !keyboard.did.is_empty() {
                        let did = &keyboard.did;
                        wrong.push(format!("{what}, keys {held_by}, {start}: did {did:?}"));
                    }
                }
                continue;
            };
            let circle = begins.to;
            for (key, like) in boxes {
                let exit = workflow
                    .exits_from(circle)
                    .find(|exit| exit.keys.as_deref() == Some(*key));
                let unheard = unheard(key);
                let does = match like {
                    Like::Instruction => "start_instruction".to_string(),
                    _ if unheard => String::new(),
                    _ => stops(&kept, exit.expect("the new box")),
                };
                for (held_by, keyboard) in keyboards(settings, platform, library) {
                    for (start_held, key_ms) in [(false, 0), (true, 0), (false, HOLD_MS + 50)] {
                        let mut keyboard = keyboard.clone();
                        keyboard.press(start);
                        if !start_held {
                            keyboard.release(start);
                        }
                        keyboard.press(key);
                        keyboard.until(keyboard.now + key_ms);
                        keyboard.release(key);
                        if start_held {
                            keyboard.release(start);
                        }
                        pressed += 1;
                        let mut expected = vec!["start_recording".to_string()];
                        expected.extend((!unheard).then(|| does.clone()));
                        let goes_on = unheard || *like == Like::Instruction;
                        if *like == Like::Instruction && !unheard && keyboard.phase().0 {
                            // Held or tapped, its release ends nothing here,
                            // and the instruction ends by its own key.
                            let mut wrong_there = Vec::new();
                            let ended = keyboard.try_the_ends_drawn(what, &mut wrong_there);
                            let both = platform == KeyPlatform::Linux || ended == 2;
                            wrong.extend(wrong_there);
                            wrong.extend((!both).then(|| format!("{what}: {ended} spoken ends")));
                        }
                        if keyboard.did != expected || keyboard.phase().0 != goes_on {
                            wrong.push(format!(
                                "{what}, keys {held_by}, {start} {}, {key}: did {:?}, not {expected:?}",
                                if start_held { "held" } else { "tapped" },
                                keyboard.did
                            ));
                        }
                    }
                }
            }
        }
    });
    none_wrong("keys of their own", pressed, &wrong);
}

/// Another app takes the keyboard while a recording runs that a key without
/// Ctrl, Alt or ⌘ began: the system's shortcuts don't take such a key at
/// rest, but its box, or another one's, ends the recording all the same.
#[test]
fn it_ends_after_another_app_took_the_keyboard() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    if !systems_changed_here().contains(&platform) {
        return;
    }
    let lists = lists(platform, library);
    for (start, end) in [("f9", "f9"), ("f9", "f10"), ("f9", "ctrl+return")] {
        let circles = [(start, vec![(end, Like::End("ctrl+return"))])];
        let settings = with_circles(&lists, &circles, platform);
        for taken in [false, true] {
            let mut keyboard = Keyboard::new(&settings, platform, library);
            keyboard.press(start);
            keyboard.release(start);
            if taken {
                let locked = Keyboard::locked(&settings);
                keyboard.switch_to(&locked);
                keyboard.library = locked.library;
            }
            keyboard.press(end);
            keyboard.release(end);
            let ended = format!(
                "stop_recording as {:?}",
                EndChoice::Key("enter".to_string())
            );
            assert_eq!(
                keyboard.did,
                ["start_recording".to_string(), ended],
                "{start}, {end}, taken by another app: {taken}"
            );
            assert!(!keyboard.phase().0);
        }
    }
}

const START: &str = "start_recording";
const ENTER: &str = "stop_recording as Key(\"enter\")";
const QUOTE: &str = "stop_recording as Key(\"quote\")";

/// What `keys`, tapped one after the other, do beside `circles` where the
/// rules decide, with either library on macOS and Windows; Linux hears no such
/// key during a recording. A whole picture with an end on a key of its own is
/// played with the others (`every_box_of_the_picture_does_what_it_says_in_every_circle`).
fn taps_do(circles: &[Circle], keys: &str, expected: &[&str]) {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows] {
        for library in LIBRARIES {
            let settings = with_circles(&lists(platform, library), circles, platform);
            let mut keyboard = Keyboard::new(&settings, platform, library);
            for key in keys.split(' ') {
                keyboard.press(key);
                keyboard.release(key);
            }
            let on = (system_name(platform), library_name(library));
            assert_eq!(keyboard.did, expected, "{keys}, {on:?}");
            assert!(!keyboard.phase().0, "{keys}, {on:?}: a recording runs on");
        }
    }
}

/// Which end it is like decides what becomes of the text, not its key, and
/// several keys may stand for one.
#[test]
fn an_end_on_a_key_of_its_own_ends_as_the_one_it_is_like() {
    let enter = Like::End("ctrl+return");
    let ends = vec![("ctrl+f12", enter), ("ctrl+f10", enter)];
    let two = [("ctrl+f11", ends)];
    taps_do(&two, "ctrl+f11 ctrl+f12", &[START, ENTER]);
    taps_do(&two, "ctrl+f11 ctrl+f10", &[START, ENTER]);
    let release = [("ctrl+f11", vec![("ctrl+f12", Like::Release("ctrl+x"))])];
    let held = "stop_recording as Held(\"x\")";
    taps_do(&release, "ctrl+f11 ctrl+f12", &[START, held]);
}

/// A key is registered once for all recordings: the one that runs says what
/// it means.
#[test]
fn the_same_key_does_in_each_recording_what_is_drawn_there() {
    let (enter, quote) = (Like::End("ctrl+return"), Like::End("ctrl+shift+return"));
    let ends = [
        ("ctrl+f11", vec![("ctrl+f12", enter)]),
        ("ctrl+f8", vec![("ctrl+f12", quote)]),
    ];
    let both = "ctrl+f11 ctrl+f12 ctrl+f8 ctrl+f12";
    taps_do(&ends, both, &[START, ENTER, START, QUOTE]);
    let speaks = [
        ("ctrl+f11", vec![("ctrl+f12", Like::Instruction)]),
        ("ctrl+f8", vec![("ctrl+f12", enter)]),
    ];
    let spoken = format!("ctrl+f11 ctrl+f12 {SPOKEN_END} ctrl+f8 ctrl+f12");
    let does = [START, "start_instruction", ENTER, START, ENTER];
    taps_do(&speaks, &spoken, &does);
}

/// It is registered in a recording it isn't drawn in too, and must not end
/// that one.
#[test]
fn a_key_of_one_recording_ends_no_other() {
    let circles = [("ctrl+f11", vec![("ctrl+f12", Like::End("ctrl+return"))])];
    let keys = "ctrl+space ctrl+f12 ctrl+shift+return";
    taps_do(&circles, keys, &[START, QUOTE]);
}

/// A key that starts at rest ends the recording it is drawn in, and starts
/// none there.
#[test]
fn the_start_of_one_recording_may_end_another() {
    let circles = [
        ("ctrl+f11", vec![("ctrl+f8", Like::End("ctrl+return"))]),
        (
            "ctrl+f8",
            vec![("ctrl+f11", Like::End("ctrl+shift+return"))],
        ),
    ];
    let keys = "ctrl+f11 ctrl+f8 ctrl+f8 ctrl+f11";
    taps_do(&circles, keys, &[START, ENTER, START, QUOTE]);
}

/// A key a person types with, which handy-keys may hold back for a hold, ends
/// at once, though Tab means a spoken instruction in the recording beside it.
#[test]
fn tab_ends_the_recording_it_is_drawn_in() {
    let circles = [("ctrl+f11", vec![("tab", Like::End("ctrl+return"))])];
    taps_do(&circles, "ctrl+f11 tab", &[START, ENTER]);
}

/// The steps the dictation's end carries out are those drawn at the box
/// whose key ended it, also where a person changed them.
#[test]
fn it_ends_with_the_steps_drawn() {
    for platform in systems_changed_here() {
        for library in LIBRARIES {
            // Linux hears no key that ends a recording alone.
            let key = match platform {
                KeyPlatform::Linux => "ctrl+f11",
                _ => "ctrl+f12",
            };
            let circles = [("ctrl+f11", vec![(key, Like::End("ctrl+return"))])];
            let settings = with_circles(&lists(platform, library), &circles, platform);
            let own = |settings: &AppSettings| {
                let kept = kept_of(settings, platform);
                let exits = kept.made.workflow.exits.iter();
                let mut own = exits.filter(|exit| {
                    exit.from != REST && exit.on == On::Press && exit.keys.as_deref() == Some(key)
                });
                (own.next().expect("the box").clone(), kept.clone())
            };
            let (exit, _) = own(&settings);
            let mut fewer = exit.steps.clone();
            fewer.pop();
            assert_ne!(exit.steps, fewer);
            let edit = Edit::SetStepsOfEnd {
                exit: exit.id.clone(),
                steps: fewer.clone(),
            };
            let settings = edited(&settings, DEFAULT_PROFILE_ID, &edit, platform)
                .expect("the page takes the steps");
            let (exit, kept) = own(&settings);
            assert_eq!(exit.steps, fewer);
            let Some(Origin::Ends(end)) = kept.made.origins.get(&exit.id) else {
                panic!("the box ends");
            };
            let carried_out = stored::end_steps_in(&kept, end, false, None).expect("changed steps");
            assert_eq!(carried_out.steps, fewer, "{platform:?} {library:?}");
            for (_, mut keyboard) in keyboards(&settings, platform, library) {
                for key in ["ctrl+f11", key] {
                    keyboard.press(key);
                    keyboard.release(key);
                }
                assert_eq!(
                    keyboard.did,
                    ["start_recording".to_string(), stops(&kept, &exit)]
                );
            }
        }
    }
}

/// A box taken away again lets go of its key at once, and undone and done
/// again the same keys are registered as before.
#[test]
fn a_box_taken_away_lets_go_of_its_key_and_undoing_brings_it_back() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    let platform = match crate::settings::system_platform() {
        KeyPlatform::Linux => return,
        platform => platform,
    };
    for library in LIBRARIES {
        let enter = Like::End("ctrl+return");
        let circles = [(
            "ctrl+f11",
            vec![("ctrl+f12", enter), ("ctrl+f10", enter), ("ctrl+f9", enter)],
        )];
        let plain = lists(platform, library);
        let drawn = with_circles(&plain, &circles, platform);
        let during = |settings: &AppSettings| -> Vec<Vec<ShortcutBinding>> {
            keyboards(settings, platform, library)
                .iter()
                .map(|(_, keyboard)| keyboard.recording.to_vec())
                .collect()
        };
        let has = |settings: &AppSettings, key: &str| {
            during(settings)
                .iter()
                .all(|all| all.iter().any(|one| one.current_binding == key))
        };
        for key in ["ctrl+f12", "ctrl+f10", "ctrl+f9"] {
            assert!(has(&drawn, key), "{library:?}: {key} isn't registered");
            let kept = kept_of(&drawn, platform);
            let mut exits = kept.made.workflow.exits.iter();
            let exit = exits.find(|exit| exit.keys.as_deref() == Some(key));
            let removal = Edit::RemoveExit {
                exit: exit.expect("the box").id.clone(),
            };
            let without = edited(&drawn, DEFAULT_PROFILE_ID, &removal, platform)
                .expect("the page takes it away");
            for bindings in during(&without) {
                assert!(
                    bindings.iter().all(|one| one.current_binding != key),
                    "{library:?}: {key} stays registered"
                );
            }
            for (_, mut keyboard) in keyboards(&without, platform, library) {
                keyboard.press("ctrl+f11");
                keyboard.release("ctrl+f11");
                keyboard.press(key);
                keyboard.release(key);
                assert_eq!(keyboard.reached, [key], "{library:?}: the key is free");
                assert!(keyboard.phase().0);
            }
            let back_to = |settings: &AppSettings| Edit::Replace {
                workflow: stored::of_layer(settings, DEFAULT_PROFILE_ID)
                    .expect("stored")
                    .clone(),
                entries: Vec::new(),
                follows: false,
                noted: Default::default(),
            };
            let undone = edited(&without, DEFAULT_PROFILE_ID, &back_to(&drawn), platform)
                .expect("the page undoes it");
            assert_eq!(during(&undone), during(&drawn), "{library:?}: undone");
        }
        let kept = kept_of(&drawn, platform);
        let mut removed = Vec::new();
        for exit in kept.made.workflow.exits_from(REST) {
            if exit.keys.as_deref() == Some("ctrl+f11") {
                removed.push(Edit::RemoveExit {
                    exit: exit.id.clone(),
                });
            }
        }
        let gone = Edit::Several { edits: removed };
        let gone = edited(&drawn, DEFAULT_PROFILE_ID, &gone, platform).expect("the circle goes");
        assert_eq!(during(&gone), during(&plain), "{library:?}: all taken away");
    }
}

/// Circles drawn at random.
fn random_circles(numbers: &mut Numbers) -> Vec<Circle> {
    let likes = [
        Like::End("ctrl+return"),
        Like::End("ctrl+shift+return"),
        Like::End("ctrl+space"),
        Like::Release("ctrl+x"),
        Like::Instruction,
    ];
    let starts = ["ctrl+f8", "ctrl+f9", "ctrl+f11"];
    let mut circles: Vec<Circle> = Vec::new();
    for start in starts.into_iter().take(1 + numbers.below(3)) {
        let mut boxes: Vec<(&'static str, Like)> = Vec::new();
        for _ in 0..1 + numbers.below(3) {
            let key = KEYS[numbers.below(KEYS.len())];
            if boxes.iter().all(|(other, _)| *other != key) {
                boxes.push((key, likes[numbers.below(likes.len())]));
            }
        }
        circles.push((start, boxes));
    }
    circles
}

/// Drawings at random in the defaults and in a profile, keys pressed and
/// let go of at random, quick or past the hold time, with the profile
/// changing in between: whenever a recording shows, each end drawn in its
/// circle ends it, and there is always one, but on Linux.
#[test]
fn no_recording_runs_that_a_drawn_end_can_t_end() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    let (mut drawings, mut refused, mut events, mut ended) = (0, 0, 0, 0);
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    for platform in systems_changed_here() {
        for library in LIBRARIES {
            let mut numbers = Numbers(0x5eed_2026_1224);
            let mut settings = lists(platform, library);
            let work = crate::profiles::profile_for_test(&settings, WORK, "Work", |values| {
                values.end_keys.swap(1, 2);
            });
            settings.profiles.push(work);
            stored::settle(&mut settings, platform, None);
            for round in 0..8 {
                let mut drawn = settings.clone();
                for layer in [DEFAULT_PROFILE_ID, WORK] {
                    let circles = random_circles(&mut numbers);
                    let kept = kept_of(&in_layer(&drawn, layer), platform);
                    match edited(&drawn, layer, &drawing(&kept, &circles), platform) {
                        Ok(taken) => {
                            drawn = taken;
                            drawings += 1;
                        }
                        // A circle no key leads out of, say.
                        Err(why) => {
                            refused += 1;
                            let why = why.split('"').nth(1).unwrap_or_default();
                            let why = why.split(':').next().unwrap_or_default().to_string();
                            *reasons.entry(why).or_default() += 1;
                        }
                    }
                }
                let of = |layer: &'static str| {
                    let mut all = keyboards(&in_layer(&drawn, layer), platform, library);
                    for (_, keyboard) in &mut all {
                        keyboard.layer = layer;
                    }
                    all
                };
                for ((held_by, defaults), (_, work)) in
                    of(DEFAULT_PROFILE_ID).into_iter().zip(of(WORK))
                {
                    let mut keyboard = defaults.clone();
                    let mut before: Vec<String> = Vec::new();
                    for _ in 0..24 {
                        events += 1;
                        let wait = [0, 0, HOLD_MS + 50][numbers.below(3)];
                        keyboard.until(keyboard.now + wait);
                        let which = numbers.below(KEYS.len() + 1);
                        let Some(key) = KEYS.get(which) else {
                            let to = match keyboard.layer {
                                WORK => &defaults,
                                _ => &work,
                            };
                            keyboard.switch_to(to);
                            keyboard.edge();
                            before.push(format!("to {}", to.layer));
                            continue;
                        };
                        if keyboard.down.iter().any(|down| down.combo == *key) {
                            keyboard.release(key);
                            before.push(format!("{wait} ms, {key} up"));
                        } else {
                            keyboard.press(key);
                            before.push(format!("{wait} ms, {key}"));
                        }
                        let what = format!(
                            "{platform:?} {library:?}, drawing {round}, keys {held_by}, {:?}",
                            &before[before.len().saturating_sub(8)..]
                        );
                        ended += keyboard.try_the_ends_drawn(&what, &mut wrong);
                    }
                }
            }
        }
    }
    eprintln!(
        "{drawings} drawings, {refused} refused {reasons:?}, {ended} recordings ended by a drawn key"
    );
    assert!(ended > 0);
    none_wrong("a drawn end", events, &wrong);
}

/// Workflows nobody changed, of the factory, the templates and lists at
/// random, with keys pressed at random: with the key an end shortcut came
/// as handed on, every key does what it did where only the shortcut's name
/// was.
#[test]
fn in_a_workflow_nobody_changed_every_key_does_what_it_did() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    let mut said = std::collections::hash_map::DefaultHasher::new();
    let (mut events, mut stopped) = (0, 0);
    for platform in systems_changed_here() {
        for library in LIBRARIES {
            let mut numbers = Numbers(0x5eed_2026_1224);
            let mut all: Vec<AppSettings> = cases(platform, library)
                .into_iter()
                .map(|(_, settings)| settings)
                .collect();
            let stored = stored_on(platform, library);
            let base = ProfileValues::from_settings(&stored);
            for _ in 0..30 {
                let mut settings = stored.clone();
                random_values(&mut numbers, &base).apply_to(&mut settings);
                all.push(settled(settings, platform));
            }
            for settings in &all {
                let mut keys: Vec<String> =
                    keys_of_the_lists(settings, platform).into_iter().collect();
                keys.push("f20".to_string());
                for (_, keyboard) in keyboards(settings, platform, library) {
                    for _ in 0..6 {
                        let mut now = keyboard.clone();
                        let mut by_name = Keyboard {
                            by_name: true,
                            ..keyboard.clone()
                        };
                        for _ in 0..30 {
                            events += 1;
                            let wait = [0, 0, HOLD_MS + 50][numbers.below(3)];
                            let key = &keys[numbers.below(keys.len())];
                            let down = now.down.iter().any(|down| down.combo == *key);
                            for keyboard in [&mut now, &mut by_name] {
                                keyboard.until(keyboard.now + wait);
                                if down {
                                    keyboard.release(key);
                                } else {
                                    keyboard.press(key);
                                }
                            }
                            assert_eq!(now.did, by_name.did, "{platform:?} {library:?}");
                            assert_eq!(now.reached, by_name.reached);
                            assert_eq!(now.phase(), by_name.phase());
                        }
                        stopped += now.did.iter().filter(|did| did.contains("stop")).count();
                        (&now.did, &now.reached).hash(&mut said);
                    }
                    for one in keyboard.at_rest.iter().chain(keyboard.recording.iter()) {
                        (&one.id, &one.current_binding).hash(&mut said);
                    }
                }
            }
        }
    }
    eprintln!(
        "{events} keys, {stopped} recordings ended, all of it is {:x}",
        said.finish()
    );
    assert!(stopped > 0);
}

#[path = "workflow_own_end_key_told_tests.rs"]
mod told;
