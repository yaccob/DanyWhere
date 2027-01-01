//! Who hears a recording, whichever way it ends: a server or this computer alone.
//! What the page shows decides, which is the speech model of each key's box and the
//! profile's where a box names none. An end the page shows no model for (a command, the
//! overlay's button, a service) is recognized on this computer where the key's box is
//! that says what it does, never the other way round; and while it is spoken nothing
//! goes out of a recording that any end may keep here.

use super::*;
use crate::app_profiles::with_values;
use crate::model_choice::{on_this_computer, only_here};
use crate::step_models::stays_while_spoken;
use crate::workflow::ends::ends_a_recording;
use crate::workflow::{Action, On, Step, Workflow};

/// The speech model a box names, or a profile.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Names {
    /// None: the profile's counts.
    Nothing,
    Here,
    Server,
}

impl Names {
    fn model(self) -> Option<String> {
        let of = |name| crate::catalog::app_model_id(name).expect("in the catalog");
        match self {
            Self::Nothing => None,
            Self::Here => Some(on_this_computer(of("whisper-large-v3-turbo"))),
            Self::Server => Some(of("parakeet-ultra").to_string()),
        }
    }
}

/// Who recognizes what in both profiles.
#[derive(Debug, Clone, Copy)]
struct Models {
    profile: Names,
    /// The boxes of a key pressed.
    press: Names,
    /// That of [`RETURN`], where it names another one than those do.
    on_return: Option<Names>,
    /// Those of a key let go of.
    hold: Names,
    /// What the file still says at the commands, which the page doesn't show, and
    /// whether the plain command asks a language model there.
    commands: Names,
    commands_ask: bool,
}

/// The profile's model is the server's, and no box names one.
const NONE: Models = Models {
    profile: Names::Server,
    press: Names::Nothing,
    on_return: None,
    hold: Names::Nothing,
    commands: Names::Nothing,
    commands_ask: false,
};
/// Every box of a key recognizes on this computer.
const ALL: Models = Models {
    press: Names::Here,
    hold: Names::Here,
    ..NONE
};
const PRESS: Models = Models {
    press: Names::Here,
    ..NONE
};
const HOLD: Models = Models {
    hold: Names::Here,
    ..NONE
};

/// The boxes of `layer` name `models`, as the page sets them.
fn boxes(settings: &AppSettings, layer: Option<&str>, models: Models) -> Vec<Edit> {
    let layer = layer.unwrap_or(DEFAULT_PROFILE_ID);
    let workflow = crate::workflow::stored::of_layer(settings, layer).expect("a workflow");
    let workflow = Workflow::from_json(workflow).expect("it reads");
    let of_keys = workflow.exits.iter().filter(|exit| exit.on != On::Command);
    let edits = of_keys.filter(|exit| ends_a_recording(exit));
    let edits = edits.filter_map(|exit| {
        let of_return = models
            .on_return
            .filter(|_| exit.keys.as_deref() == Some(RETURN));
        let names = match exit.on {
            On::Press => of_return.unwrap_or(models.press),
            _ => models.hold,
        };
        let model = names.model()?;
        let mut steps = exit.steps.clone();
        for step in steps
            .iter_mut()
            .filter(|step| step.action == Action::Recognize)
        {
            let own = ("selected_model".to_string(), model.clone().into());
            step.values.extend([own]);
        }
        let exit = exit.id.clone();
        Some(Edit::SetStepsOfEnd { exit, steps })
    });
    let edits: Vec<Edit> = edits.collect();
    match edits.is_empty() {
        true => edits,
        false => vec![Edit::Several { edits }],
    }
}

/// Linux hears an instruction shortcut only on the combination of a start or hold
/// shortcut, as a new installation has it there (`instruction_keys`): each profile of
/// `settings` whose lists make its workflow gets such a hold shortcut, its last one.
fn hear_the_instruction(settings: &mut AppSettings, [a, b]: [Has; 2]) {
    let hold = |values: &mut ProfileValues| {
        let mut hold = values.hold_keys[0].clone();
        hold.id = "instructs".to_string();
        hold.shortcut = values.instruction_keys[0].shortcut.clone();
        values.hold_keys.push(hold);
    };
    if a.drawn == Drawn::No {
        let work = settings.profiles.iter_mut().find(|one| one.id == WORK);
        hold(&mut work.expect("the other profile").values);
    }
    if b.drawn == Drawn::No {
        let mut values = ProfileValues::from_settings(settings);
        hold(&mut values);
        values.apply_to(settings);
        settings.default_values = Some(ProfileValues::from_settings(settings));
    }
}

/// The profiles `a` and `b` with those models, A as [`WORK`], B the defaults; where the
/// recording goes on to an instruction (`instructs`), with its shortcut heard.
fn with_models([a, b]: [(Has, Models); 2], instructs: bool) -> AppSettings {
    let mut settings = profiles(a.0, b.0);
    if instructs && KeyPlatform::current() == KeyPlatform::Linux {
        hear_the_instruction(&mut settings, [a.0, b.0]);
    }
    crate::workflow::stored::settle(&mut settings, KeyPlatform::current(), None);
    let drawn = [
        boxes(&settings, Some(WORK), a.1),
        boxes(&settings, None, b.1),
    ];
    settings = drawn_in(settings, [Some(WORK), None], drawn);
    let model = a.1.profile.model().expect("a profile has one");
    settings.selected_model = model.clone();
    let held = settings.default_values.as_mut().expect("the defaults");
    held.selected_model = model.clone();
    settings.workflow = held.workflow.clone();
    for profile in &mut settings.profiles {
        profile.values.selected_model = model.clone();
    }
    let work = settings.profiles.iter_mut().find(|one| one.id == WORK);
    let work = work.and_then(|one| one.values.workflow.as_mut());
    if let Some(model) = a.1.commands.model() {
        let mut workflow =
            Workflow::from_json(work.as_deref().expect("its own")).expect("it reads");
        let commands = workflow
            .exits
            .iter_mut()
            .filter(|exit| exit.on == On::Command);
        for exit in commands {
            let mut steps = exit.steps.iter();
            let Some(at) = steps.position(|step| step.action == Action::Recognize) else {
                continue;
            };
            let own = ("selected_model".to_string(), model.clone().into());
            exit.steps[at].values.extend([own]);
            if a.1.commands_ask && exit.keys.as_deref() == Some(TOGGLE) {
                exit.steps.insert(at + 1, Step::of(Action::PostProcess));
            }
        }
        *work.expect("its own") = serde_json::to_value(workflow).expect("JSON");
    }
    settings
}

/// Who hears a recording.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hears {
    /// This computer alone.
    Here,
    /// A server may.
    Server,
    /// Nobody yet: the recording runs on.
    Nobody,
}

fn hears(here: bool) -> Hears {
    match here {
        true => Hears::Here,
        false => Hears::Server,
    }
}

/// While it is spoken, and after its end.
type Heard = [Hears; 2];

fn heard(settings: &AppSettings, begun: Begun, comes: Comes, end: End) -> Heard {
    let played = play(settings, begun, comes, end);
    let [began, front] = played.ways;
    let spoken = with_values(settings, Some(&values(settings, began)));
    let after = match (played.desk.records(), played.ended) {
        (true, 0) => Hears::Nobody,
        (false, 1) => {
            let ended = ends_with(&played.desk, began, front);
            hears(only_here(&ended.settings.selected_model))
        }
        other => panic!("{end:?}: {other:?}"),
    };
    [hears(stays_while_spoken(&spoken)), after]
}

/// The profiles with their models, how the recording begins and ends, who hears it, and
/// what the row is about.
type HeardRow = ([(Has, Models); 2], Begun, Comes, End, Heard, &'static str);

/// Plays `rows`, and says which of them go elsewhere than they say. Where the key of the
/// end isn't heard ([`is_heard`]), the recording runs on; that of an instruction is
/// ([`hear_the_instruction`]).
fn check(rows: &[HeardRow]) {
    let mut wrong = Vec::new();
    for (profiles, begun, comes, end, said, why) in rows {
        let instructs = matches!(end, End::Instruction(_));
        let found = heard(&with_models(*profiles, instructs), *begun, *comes, *end);
        let said = match is_heard(*end) || instructs {
            true => *said,
            false => [said[0], Hears::Nobody],
        };
        if found != said {
            wrong.push(format!(
                "{why} ({begun:?}, {end:?}): {found:?}, not {said:?}"
            ));
        }
    }
    let (all, no) = (rows.len(), wrong.len());
    assert!(wrong.is_empty(), "{no} of {all}:\n{}", wrong.join("\n"));
}

const STAYS: Heard = [Hears::Here, Hears::Here];
const GOES: Heard = [Hears::Server, Hears::Server];
/// Nothing goes out before the end, which is the server's.
const AFTER: Heard = [Hears::Here, Hears::Server];

const TOGGLES: End = End::Command(TOGGLE);
const REWORKS: End = End::Command(TOGGLE_POST_PROCESS);

#[rustfmt::skip]
#[test]
fn a_recording_stays_here_however_it_ends_where_every_key_s_box_recognizes_here() {
    use {Begun::*, Comes::*, End::*};
    let all = [(returns(NEW, true), ALL); 2];
    check(&[
        (all, Tapped, Alone, Press(HERE), STAYS, "pressed again"),
        (all, Held, Alone, LetGo, STAYS, "let go of"),
        (all, Tapped, Alone, Press(RETURN), STAYS, "an end shortcut"),
        (all, Tapped, Alone, Instruction(INSTRUCT_HERE), STAYS, "an instruction"),
        (all, Tapped, Alone, TOGGLES, STAYS, "the command"),
        (all, Held, Alone, TOGGLES, STAYS, "the command, the key still down"),
        (all, ByCommand, Alone, TOGGLES, STAYS, "the command, begun by it"),
        (all, Tapped, Alone, REWORKS, STAYS, "the command that asks by itself"),
        (all, Held, Alone, REWORKS, STAYS, "the same, the key still down"),
        (all, Tapped, Alone, Button, STAYS, "the button"),
        (all, Tapped, Alone, Copy, STAYS, "copied"),
        (all, Tapped, Alone, Service(false), STAYS, "a service"),
        (all, Tapped, Alone, Service(true), STAYS, "the service that asks by itself"),
        (all, Tapped, Alone, MicrophoneClosed, STAYS, "the microphone closed by itself"),
    ]);
}

#[rustfmt::skip]
#[test]
fn an_end_the_page_shows_no_model_for_follows_the_key_s_box_that_says_what_it_does() {
    use {Begun::*, Comes::*, End::*};
    let (press, hold, none) = ([(NEW, PRESS); 2], [(NEW, HOLD); 2], [(NEW, NONE); 2]);
    let no_start = [(only_holds(NEW), HOLD); 2];
    // In NEW the command inserts the plain text, as letting go does; the button ends as
    // the first end shortcut, which is a press.
    check(&[
        (press, Tapped, Alone, Press(HERE), STAYS, "only a press is here: pressed"),
        (press, Held, Alone, LetGo, AFTER, "only a press is here: let go of"),
        (press, Tapped, Alone, TOGGLES, AFTER, "only a press is here: the command"),
        // The command that asks by itself ends as a press of the first start shortcut,
        // without one as letting go of the first hold shortcut (`remote_toggle`).
        (press, Tapped, Alone, REWORKS, STAYS, "only a press is here: the command that asks by itself"),
        (hold, Tapped, Alone, REWORKS, AFTER, "only letting go is here: the same"),
        (no_start, ByCommand, Alone, REWORKS, STAYS, "only letting go is here, no start shortcut: the same"),
        (press, Tapped, Alone, Button, STAYS, "only a press is here: the button"),
        (press, Tapped, Alone, Copy, STAYS, "only a press is here: copied"),
        (hold, Held, Alone, LetGo, STAYS, "only letting go is here: let go of"),
        (hold, Tapped, Alone, Press(HERE), AFTER, "only letting go is here: pressed"),
        (hold, Tapped, Alone, TOGGLES, STAYS, "only letting go is here: the command"),
        (hold, Tapped, Alone, Button, AFTER, "only letting go is here: the button"),
        (press, Tapped, Alone, Instruction(INSTRUCT_HERE), AFTER, "only a press is here: an instruction let go of"),
        (hold, Tapped, Alone, Instruction(INSTRUCT_HERE), STAYS, "only letting go is here: the same"),
        (none, Tapped, Alone, Press(HERE), GOES, "no box is here: pressed"),
        (none, Tapped, Alone, TOGGLES, GOES, "no box is here: the command"),
        (none, Tapped, Alone, Button, GOES, "no box is here: the button"),
        // Nobody chose how it ends: here as long as any key's end may be.
        (press, Tapped, Alone, MicrophoneClosed, STAYS, "only a press is here: the microphone closed by itself"),
        (hold, Tapped, Alone, MicrophoneClosed, STAYS, "only letting go is here: the same"),
        (none, Tapped, Alone, MicrophoneClosed, GOES, "no box is here: the same"),
    ]);
}

#[rustfmt::skip]
#[test]
fn a_command_sends_nothing_out_that_it_keeps_here_itself() {
    use {Begun::*, Comes::*, End::*};
    let here = Models { profile: Names::Here, ..NONE };
    let at_server = Models { press: Names::Server, hold: Names::Server, ..here };
    let left_there = Models { commands: Names::Server, ..here };
    let left_here = Models { commands: Names::Here, ..NONE };
    let asks_here = Models { commands_ask: true, ..left_here };
    let plain = changed(on(HERE, NO));
    check(&[
        ([(NEW, here); 2], Tapped, Alone, TOGGLES, STAYS, "the profile is here"),
        ([(NEW, at_server); 2], Tapped, Alone, Press(HERE), AFTER, "the profile is here, the keys' boxes at the server: pressed"),
        ([(NEW, at_server); 2], Tapped, Alone, TOGGLES, STAYS, "the same: the command, which names no model"),
        ([(plain, left_there); 2], Tapped, Alone, TOGGLES, STAYS, "the profile is here, the file names the server at the command"),
        ([(plain, left_here); 2], Tapped, Alone, TOGGLES, STAYS, "the file names this computer at the command alone"),
        ([(plain, left_here); 2], Tapped, Alone, Press(HERE), AFTER, "the same: pressed"),
        ([(plain, asks_here); 2], Tapped, Alone, TOGGLES, STAYS, "the same, and asks more than any key"),
        ([(NEW, NONE), (THERE, ALL)], Tapped, During, TOGGLES, [Hears::Server, Hears::Here], "the profile in front is all here"),
        ([(NEW, ALL), (THERE, NONE)], Tapped, During, TOGGLES, AFTER, "the profile in front is none here"),
    ]);
}

/// How the instruction goes on as the command comes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Spoken {
    /// Its key is still down.
    Held,
    Tapped,
}

/// A recording whose instruction is being spoken when `command` ends it.
fn heard_with_an_instruction(settings: &AppSettings, by: Spoken, command: &str) -> Heard {
    let (platform, library) = (KeyPlatform::current(), settings.keyboard_implementation);
    let (a, mut desk) = (Some(WORK), Desk::new(settings, platform, library));
    desk.profile(a);
    desk.tap(HERE);
    desk.until(desk.now + 2 * HOLD_MS);
    match by {
        Spoken::Held => desk.press(INSTRUCT_HERE),
        Spoken::Tapped => desk.tap(INSTRUCT_HERE),
    }
    desk.until(desk.now + 2 * HOLD_MS);
    assert!(desk.records(), "the instruction is being spoken");
    desk.commanded(command);
    let ended = desk.shared.app().ended.clone();
    assert_eq!((desk.records(), ended.len()), (false, 1), "{command}");
    let ended = ends_by(settings, ended[0].clone(), [a, a], true);
    let spoken = with_values(settings, Some(&values(settings, a)));
    [
        hears(stays_while_spoken(&spoken)),
        hears(only_here(&ended.settings.selected_model)),
    ]
}

#[test]
fn a_command_while_the_instruction_is_spoken_keeps_it_here_where_the_boxes_do() {
    let here = Models {
        profile: Names::Here,
        ..NONE
    };
    let mut wrong = Vec::new();
    for (models, said) in [(ALL, STAYS), (here, STAYS), (NONE, GOES)] {
        let settings = with_models([(returns(NEW, true), models); 2], true);
        for by in [Spoken::Held, Spoken::Tapped] {
            for command in [TOGGLE, TOGGLE_POST_PROCESS] {
                let found = heard_with_an_instruction(&settings, by, command);
                if found != said {
                    wrong.push(format!(
                        "{models:?}, {by:?}, {command}: {found:?}, not {said:?}"
                    ));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of 12:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The box of [`RETURN`], an end Linux never hears, is drawn there all the same. What the
/// other boxes keep here stays here beside one that asks the server; the overlay's button
/// goes by it where it is the first end shortcut, and by it alone.
#[rustfmt::skip]
#[test]
fn an_end_linux_never_hears_sends_out_nothing_another_box_keeps_here() {
    use {Begun::*, Comes::*, End::*};
    let but_return = Models { on_return: Some(Names::Nothing), ..ALL };
    let return_alone = Models { on_return: Some(Names::Here), ..NONE };
    let first = Has { return_first: true, ..returns(NEW, true) };
    let [beside, before] = [returns(NEW, true), first].map(|has| [(has, but_return); 2]);
    let alone = [(returns(NEW, true), return_alone); 2];
    check(&[
        (beside, Tapped, Alone, Press(RETURN), AFTER, "all but Return's box is here: an end shortcut"),
        (beside, Tapped, Alone, Press(HERE), STAYS, "the same: pressed again"),
        (beside, Held, Alone, LetGo, STAYS, "the same: let go of"),
        (beside, Tapped, Alone, TOGGLES, STAYS, "the same: the command"),
        (beside, ByCommand, Alone, REWORKS, STAYS, "the same: the command that asks by itself"),
        (beside, Tapped, Alone, Button, STAYS, "the same: the button"),
        (beside, Tapped, Alone, Copy, STAYS, "the same: copied"),
        (beside, Tapped, Alone, MicrophoneClosed, STAYS, "the same: the microphone closed by itself"),
        (before, Tapped, Alone, Button, AFTER, "the same, Return the first end shortcut: the button"),
        (before, Tapped, Alone, Press(HERE), STAYS, "the same, Return the first: pressed again"),
        (before, Tapped, Alone, TOGGLES, STAYS, "the same, Return the first: the command"),
        (before, Tapped, Alone, MicrophoneClosed, STAYS, "the same, Return the first: the microphone closed by itself"),
        (alone, Tapped, Alone, Press(HERE), AFTER, "only Return's box is here: pressed again"),
        (alone, Tapped, Alone, MicrophoneClosed, STAYS, "the same: the microphone closed by itself"),
    ]);
}
