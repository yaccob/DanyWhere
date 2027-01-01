//! Whichever way a recording ends, its text goes where the profile in front says: one
//! table, a row for each way that can go wrong for a reason of its own, with what comes
//! of it written out.
//!
//! What can make a difference, each with a row of its own: what ends it; whether its key
//! is down still, since the keys registered stay A's then; whether the profile in front
//! has that key, another one or another shortcut on it, and under which ids; whether its
//! workflow was changed, where an end without an exit is looked up otherwise; and when
//! the profile comes to the front. Nothing A says makes one, so A says the opposite.

use super::*;
use crate::start_keys::{service_end, service_start_binding};
use crate::workflow::{TOGGLE, TOGGLE_POST_PROCESS};
use PostProcessMode::{Always, Never, WithInstructionKey};

/// The key of an end shortcut beside the dictation's own.
const RETURN: &str = "return";
/// The instruction shortcut of a profile whose dictation lies on [`HERE`], and of one
/// that has it [`ELSEWHERE`].
const INSTRUCT_HERE: &str = "ctrl+f11";
const INSTRUCT_ELSEWHERE: &str = "ctrl+f12";

/// The shortcuts of a profile and whether they ask a language model.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Has {
    /// Where the dictation lies; pressed again it asks a model where `press`, held and
    /// let go of where `hold`.
    key: &'static str,
    press: bool,
    hold: bool,
    /// What its ids end with: two profiles have the same ones, or each its own.
    ids: &'static str,
    /// An end shortcut on [`RETURN`], and whether that asks.
    return_asks: Option<bool>,
    /// Whether that is the first of the end shortcuts.
    return_first: bool,
    /// A hold shortcut on the key of the other profile, and whether that asks.
    hold_on_other: Option<bool>,
    no_start: bool,
    no_hold: bool,
    /// Where its hold shortcut lies, which is `key` but in one that only starts with that.
    holds_on: &'static str,
    mode: PostProcessMode,
    /// Whether the workflow is one changed on the page, else the lists' own.
    changed: bool,
}

/// The dictation on `key`, by the lists.
const fn on(key: &'static str, [press, hold]: [bool; 2]) -> Has {
    Has {
        key,
        press,
        hold,
        ids: "",
        return_asks: None,
        return_first: false,
        hold_on_other: None,
        no_start: false,
        no_hold: false,
        holds_on: key,
        mode: WithInstructionKey,
        changed: false,
    }
}

impl Has {
    fn set(self, values: &mut ProfileValues) {
        let (hold, end) = (self.hold, self.press);
        Asks { hold, end }.set(values);
        values.post_process_mode = self.mode;
        values.hold_keys.truncate(1);
        values.end_keys.truncate(1);
        values.start_keys[0].shortcut = self.key.to_string();
        values.end_keys[0].shortcut = self.key.to_string();
        values.hold_keys[0].shortcut = self.holds_on.to_string();
        let other = match self.key {
            HERE => ELSEWHERE,
            _ => HERE,
        };
        let mut own = values.end_keys[0].clone();
        if let Some(asks) = self.return_asks {
            (own.id, own.shortcut) = ("return".to_string(), RETURN.to_string());
            own.post_processes = asks;
            let at = if self.return_first { 0 } else { 1 };
            values.end_keys.insert(at, own);
        }
        if let Some(asks) = self.hold_on_other {
            let mut hold = values.hold_keys[0].clone();
            (hold.id, hold.shortcut) = ("another".to_string(), other.to_string());
            hold.post_processes = asks;
            values.hold_keys.push(hold);
        }
        values.instruction_keys.truncate(1);
        values.instruction_keys[0].shortcut = match self.key {
            HERE => INSTRUCT_HERE,
            _ => INSTRUCT_ELSEWHERE,
        }
        .to_string();
        if self.no_start {
            values.start_keys.clear();
        }
        if self.no_hold {
            values.hold_keys.clear();
        }
        let ends = values.hold_keys.iter_mut().chain(&mut values.end_keys);
        let ids = ends.map(|key| &mut key.id);
        let ids = ids.chain(values.start_keys.iter_mut().map(|key| &mut key.id));
        for id in ids.chain(values.instruction_keys.iter_mut().map(|key| &mut key.id)) {
            id.push_str(self.ids);
        }
    }
}

/// How the recording was begun, in the profile A with its key [`HERE`].
#[derive(Debug, Clone, Copy, PartialEq)]
enum Begun {
    Tapped,
    /// Its key is still down as the recording ends.
    Held,
    ByCommand,
    /// By a service of the system, so the recording belongs to no workflow.
    ByService,
}

/// When the profile B comes to the front.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Comes {
    /// Not at all: A is in front all along.
    Alone,
    During,
    /// While the instruction shortcut that ends the recording is down.
    WhileDown,
    /// During the recording, and the run hears of it only after the end.
    Unheard,
    /// Before the recording begins, whose start waits for the dictation at work.
    Waiting,
}

/// What ends the recording.
#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    /// [`HERE`] goes up.
    LetGo,
    Press(&'static str),
    /// An instruction shortcut held and let go of.
    Instruction(&'static str),
    Command(&'static str),
    /// The overlay's button, and a start shortcut while another app holds the keys.
    Button,
    /// "Copy Last Transcript".
    Copy,
    /// A service of the system, with post-processing or without.
    Service(bool),
    /// The microphone is found closed while the recording shows.
    MicrophoneClosed,
    /// The microphone is found open while nothing is recorded: what it holds is ended.
    MicrophoneOpen,
}

/// What becomes of the text.
#[derive(Debug, Clone, Copy, PartialEq)]
enum To {
    /// It goes in as it was spoken, to no language model.
    Nobody,
    /// The language model of A or of B makes what goes in.
    ModelOfA,
    ModelOfB,
    /// That of B, by the entry of its instruction shortcut.
    InstructionOfB,
    /// The recording goes on: that ends none.
    RunsOn,
    /// Whatever else.
    Otherwise,
}

type Row = (Has, Has, Begun, Comes, End, To, &'static str);

/// The profiles A and B as [`WORK`] and the defaults.
fn profiles(a: Has, b: Has) -> AppSettings {
    let library = KeyboardImplementation::HandyKeys;
    // Each of its own making: a profile is made from the defaults, here B.
    let factory = std::cell::OnceCell::new();
    let in_front = |values: &mut ProfileValues| {
        factory.get_or_init(|| values.clone());
        b.set(values);
    };
    let settings = two_profiles(library, in_front, |values| {
        let factory = factory.get().expect("the defaults come first");
        values.start_keys = factory.start_keys.clone();
        values.hold_keys = factory.hold_keys.clone();
        values.end_keys = factory.end_keys.clone();
        values.instruction_keys = factory.instruction_keys.clone();
        a.set(values);
    });
    let change = |has: Has| match has.changed {
        true => vec![Edit::SetHoldMs { ms: HOLD_MS + 50 }],
        false => Vec::new(),
    };
    drawn_in(
        asking_apart(settings),
        [Some(WORK), None],
        [change(a), change(b)],
    )
}

/// A recording played to its end.
struct Played {
    desk: Desk,
    /// The profile it began in, and the one in front at its end.
    ways: [Option<&'static str>; 2],
    /// How many recordings that ended.
    ended: usize,
}

/// A recording begun and ended so.
fn play(settings: &AppSettings, begun: Begun, comes: Comes, end: End) -> Played {
    let (platform, library) = (KeyPlatform::current(), settings.keyboard_implementation);
    let (a, b) = (Some(WORK), None);
    let mut desk = match comes {
        Comes::Waiting => while_one_is_worked_on(settings, platform, library),
        _ => Desk::new(settings, platform, library),
    };
    desk.profile(a);
    if end != End::MicrophoneOpen {
        match begun {
            Begun::Tapped => desk.tap(HERE),
            Begun::Held => desk.press(HERE),
            Begun::ByCommand => desk.commanded(TOGGLE),
            Begun::ByService => desk.command(Command::StartLocked {
                binding_id: service_start_binding(&values(settings, a), false).expect("a start"),
            }),
        }
    }
    desk.until(desk.now + 2 * HOLD_MS);
    match comes {
        Comes::Alone | Comes::WhileDown => {}
        Comes::During => desk.profile(b),
        Comes::Unheard => {
            let mut app = desk.shared.app();
            app.front = b.map(str::to_string);
            app.follow_keys();
        }
        Comes::Waiting => {
            desk.profile(b);
            desk.finish();
        }
    }
    let front = if comes == Comes::Alone { a } else { b };
    let began = if comes == Comes::Waiting { b } else { a };
    assert_eq!(desk.records(), end != End::MicrophoneOpen, "it began");
    let before = desk.shared.app().ended.len();
    match end {
        End::LetGo => desk.release(HERE),
        End::Press(key) => desk.press(key),
        End::Instruction(key) => {
            desk.press(key);
            desk.until(desk.now + 2 * HOLD_MS);
            if comes == Comes::WhileDown {
                desk.profile(b);
            }
            desk.release(key);
        }
        End::Command(name) => desk.commanded(name),
        End::Button => desk.command(Command::Finish {
            end: Some(EndChoice::InsertOnly),
        }),
        End::Copy => desk.command(Command::Finish { end: None }),
        End::Service(reworks) => {
            let end = service_end(&values(settings, front), reworks);
            desk.command(Command::Finish { end });
        }
        End::MicrophoneClosed | End::MicrophoneOpen => {
            desk.shared.app().microphone = Some(end == End::MicrophoneOpen);
            desk.command(Command::WorkflowChanged);
            desk.shared.app().microphone = None;
        }
    }
    let ended = desk.shared.app().ended.len() - before;
    Played {
        desk,
        ways: [began, front],
        ended,
    }
}

/// What becomes of the text of a recording begun and ended so.
fn played(settings: &AppSettings, begun: Begun, comes: Comes, end: End) -> To {
    let Played {
        desk,
        ways: [began, front],
        ended,
    } = play(settings, begun, comes, end);
    let (a, b) = (Some(WORK), None);
    match (desk.records(), ended) {
        (true, 0) => To::RunsOn,
        (false, 1) => {
            let Sent { to, reworked } = sent(&desk, [began, front, front]);
            let instruction = &values(settings, b).instruction_keys[0].id;
            let by = ends_with(&desk, began, front).end.id;
            let by_it = by == format!("instruction:{instruction}");
            match (to.as_slice(), reworked) {
                ([], false) => To::Nobody,
                ([to], true) if to == provider_of(a) => To::ModelOfA,
                ([to], true) if to == provider_of(b) && by_it => To::InstructionOfB,
                ([to], true) if to == provider_of(b) => To::ModelOfB,
                _ => To::Otherwise,
            }
        }
        _ => To::Otherwise,
    }
}

/// Whether DanyWhere hears the key of `end`: on Linux only what starts a dictation is
/// registered during a recording, and no [`RETURN`] and no instruction shortcut here does.
fn is_heard(end: End) -> bool {
    let starts = !matches!(end, End::Press(RETURN) | End::Instruction(_));
    starts || KeyPlatform::current() != KeyPlatform::Linux
}

/// Plays `rows`, and says which of them go elsewhere than they say. Where the key isn't
/// heard, the recording runs on.
fn check(rows: &[Row]) {
    let mut wrong = Vec::new();
    for (a, b, begun, comes, end, to, why) in rows {
        let found = played(&profiles(*a, *b), *begun, *comes, *end);
        let to = if is_heard(*end) { to } else { &To::RunsOn };
        if found != *to {
            let row = format!("{begun:?}, {comes:?}, {end:?}");
            wrong.push(format!("{why} ({row}): {found:?}, not {to:?}"));
        }
    }
    let all = rows.len();
    assert!(
        wrong.is_empty(),
        "{} of {all}:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

const YES_NO: [bool; 2] = [true, false];
const NO: [bool; 2] = [false, false];
const YES: [bool; 2] = [true, true];

const fn changed(has: Has) -> Has {
    Has {
        changed: true,
        ..has
    }
}

const fn own_ids(has: Has) -> Has {
    Has {
        ids: "_there",
        ..has
    }
}

const fn never(has: Has) -> Has {
    Has { mode: Never, ..has }
}

const fn and_holds(has: Has, asks: bool) -> Has {
    Has {
        hold_on_other: Some(asks),
        ..has
    }
}

/// With an end shortcut on [`RETURN`].
const fn returns(has: Has, asks: bool) -> Has {
    Has {
        return_asks: Some(asks),
        ..has
    }
}

/// Without a start shortcut.
const fn only_holds(has: Has) -> Has {
    Has {
        no_start: true,
        ..has
    }
}

const fn always(has: Has) -> Has {
    Has {
        mode: Always,
        ..has
    }
}

/// As in a new installation: a press asks a language model, letting go doesn't.
const NEW: Has = on(HERE, YES_NO);
/// The same on the other key.
const THERE: Has = on(ELSEWHERE, YES_NO);
/// The opposite.
const TURNED: Has = on(HERE, [false, true]);

#[rustfmt::skip]
#[test]
fn a_key_ends_as_the_profile_in_front_says() {
    use {Begun::*, Comes::*, End::*, To::*};
    let raw = on(ELSEWHERE, NO);
    let asks = on(ELSEWHERE, YES);
    let only_starts = Has { holds_on: ELSEWHERE, ..NEW };
    let only_presses = Has { no_hold: true, ..asks };
    check(&[
        (NEW, NEW, Tapped, Alone, Press(HERE), ModelOfA, "alone, a press asks"),
        (NEW, NEW, Held, Alone, LetGo, Nobody, "alone, letting go doesn't"),
        (on(HERE, NO), NEW, Tapped, Alone, Instruction(INSTRUCT_HERE), ModelOfA, "alone, an instruction asks by itself"),
        (TURNED, NEW, Tapped, During, Press(HERE), ModelOfB, "the same key pressed, B asks and A doesn't"),
        (NEW, TURNED, Tapped, During, Press(HERE), Nobody, "the same key pressed, A asks and B doesn't"),
        (NEW, TURNED, Held, During, LetGo, ModelOfB, "the same key let go of, B asks and A doesn't"),
        (TURNED, NEW, Held, During, LetGo, Nobody, "the same key let go of, A asks and B doesn't"),
        (TURNED, changed(own_ids(NEW)), Held, During, LetGo, Nobody, "the same under ids of B's own, changed"),
        (on(HERE, YES), only_starts, Held, During, LetGo, Nobody, "letting go ends nothing in B: as its first hold shortcut, not as a press of the key (A569)"),
        (on(HERE, YES), THERE, Held, During, LetGo, Nobody, "no key of B: as its first hold shortcut, not as a press (A569)"),
        (on(HERE, YES), changed(THERE), Held, During, LetGo, Nobody, "no key of B, changed (A569)"),
        (on(HERE, NO), changed(own_ids(on(ELSEWHERE, [false, true]))), Held, During, LetGo, ModelOfB, "no key of B, whose first hold shortcut asks and whose start doesn't, changed (A569)"),
        (on(HERE, YES), THERE, Held, Unheard, LetGo, Nobody, "no key of B, and the run hears of B only later (A569)"),
        (on(HERE, NO), only_presses, Held, During, LetGo, ModelOfB, "no key of B, which has no hold shortcut: as a press of its first start shortcut (A569)"),
        (on(HERE, NO), changed(only_presses), Held, During, LetGo, ModelOfB, "no key of B, which has no hold shortcut, changed (A569)"),
        (on(HERE, NO), asks, Tapped, During, Press(HERE), RunsOn, "no key of B pressed: the recording runs on"),
        (on(HERE, NO), THERE, Tapped, During, Press(ELSEWHERE), ModelOfB, "B's own key pressed asks, though letting go of it doesn't (A569)"),
        (returns(on(HERE, NO), false), THERE, Held, During, Press(RETURN), ModelOfB, "an end shortcut B doesn't have pressed: as a press of its first start shortcut, not as its hold shortcut (A569)"),
        (on(HERE, YES), and_holds(asks, false), Held, During, LetGo, Nobody, "another hold shortcut of B on the key doesn't"),
        (on(HERE, NO), raw, Tapped, During, Instruction(INSTRUCT_ELSEWHERE), InstructionOfB, "B's instruction"),
        (on(HERE, NO), raw, Held, During, Instruction(INSTRUCT_HERE), ModelOfB, "A's instruction while A's key is down"),
        (on(HERE, NO), own_ids(on(HERE, NO)), ByService, WhileDown, Instruction(INSTRUCT_HERE), InstructionOfB, "begun by a service: A's instruction, whose key is B's under another id"),
        (on(HERE, NO), raw, ByService, WhileDown, Instruction(INSTRUCT_HERE), ModelOfB, "begun by a service: A's instruction, whose id is another key in B"),
        (NEW, never(asks), Tapped, During, Instruction(INSTRUCT_ELSEWHERE), RunsOn, "B never asks and has no instruction"),
        (returns(on(HERE, NO), true), own_ids(returns(asks, false)), Tapped, During, Press(RETURN), Nobody, "B's end shortcut on a key A has one on, too"),
        (returns(on(HERE, NO), true), own_ids(returns(asks, false)), Held, During, Press(RETURN), Nobody, "the same while A's key is down, whose keys are registered still"),
        (returns(on(HERE, NO), false), changed(own_ids(returns(raw, true))), Held, During, Press(RETURN), ModelOfB, "the same, B asks, changed"),
        (NEW, TURNED, Held, Waiting, LetGo, ModelOfB, "the start waited: the dictation is B's"),
        (on(HERE, YES), THERE, Held, Waiting, LetGo, Nobody, "the start waited, no key of B: as where it ran already (A559, A569)"),
        (on(HERE, YES), changed(THERE), Held, Waiting, LetGo, Nobody, "the start waited, no key of B, changed (A559, A569)"),
    ]);
}

#[rustfmt::skip]
#[test]
fn a_command_ends_as_the_profile_in_front_says() {
    use {Begun::*, Comes::*, To::*};
    let toggle = End::Command(TOGGLE);
    let reworks = End::Command(TOGGLE_POST_PROCESS);
    let (a, raw, asks) = (on(HERE, YES), on(ELSEWHERE, NO), on(ELSEWHERE, YES));
    check(&[
        (NEW, NEW, Tapped, Alone, toggle, Nobody, "alone: the plain text, though a press asks"),
        (NEW, NEW, Held, Alone, toggle, Nobody, "alone, the key still down"),
        (a, NEW, Tapped, Alone, toggle, ModelOfA, "alone, nothing on the key is plain"),
        (on(HERE, NO), NEW, Tapped, Alone, reworks, ModelOfA, "alone, the command that asks by itself"),
        (a, NEW, Held, During, toggle, Nobody, "the same key"),
        (a, THERE, Tapped, During, toggle, Nobody, "another key, tapped"),
        (a, THERE, Held, During, toggle, Nobody, "another key, still held"),
        (a, changed(THERE), ByCommand, During, toggle, Nobody, "another key, changed, begun by a command"),
        (a, changed(THERE), Tapped, During, toggle, Nobody, "another key, changed, tapped"),
        (a, changed(THERE), Held, During, toggle, Nobody, "another key, changed, still held"),
        (a, changed(own_ids(THERE)), Tapped, During, toggle, Nobody, "another key, changed, ids of its own, tapped"),
        (a, changed(own_ids(THERE)), Held, During, toggle, Nobody, "another key, changed, ids of its own, still held"),
        (a, and_holds(THERE, true), Held, During, toggle, Nobody, "B has a hold shortcut that asks on A's key, still held"),
        (a, changed(and_holds(THERE, true)), Tapped, During, toggle, Nobody, "B has a hold shortcut that asks on A's key, changed, tapped"),
        (a, changed(THERE), Tapped, Unheard, toggle, Nobody, "the run hears of B only later"),
        (a, THERE, Held, Unheard, toggle, Nobody, "the run hears of B only later, still held"),
        (a, changed(THERE), Tapped, Waiting, toggle, Nobody, "the start waited"),
        (a, changed(THERE), Held, Waiting, toggle, Nobody, "the start waited, still held"),
        (on(HERE, NO), changed(asks), Held, During, toggle, ModelOfB, "nothing on B's key is plain, changed, still held"),
        (on(HERE, NO), raw, Held, During, reworks, ModelOfB, "the command that asks by itself, still held"),
        (on(HERE, NO), changed(raw), Tapped, During, reworks, ModelOfB, "the command that asks by itself, changed"),
        (NEW, never(asks), Tapped, During, reworks, Nobody, "B never asks"),
    ]);
}

#[rustfmt::skip]
#[test]
fn an_end_without_a_key_ends_as_the_profile_in_front_says() {
    use {Begun::*, Comes::*, End::*, To::*};
    let (a, raw, asks) = (on(HERE, YES), on(ELSEWHERE, NO), on(ELSEWHERE, YES));
    let plain = on(HERE, NO);
    let return_first = Has { return_asks: Some(false), return_first: true, ..asks };
    check(&[
        (NEW, NEW, Tapped, Alone, Button, Nobody, "alone, the button: the lists leave it to the mode"),
        (changed(NEW), NEW, Tapped, Alone, Button, ModelOfA, "alone, the button, changed: as the first end shortcut"),
        (always(a), asks, Tapped, During, Button, Nobody, "the button, A always asks"),
        (plain, always(raw), Tapped, During, Button, ModelOfB, "the button, B always asks"),
        (plain, changed(asks), Held, During, Button, ModelOfB, "the button, changed, A's key still down"),
        (changed(a), changed(raw), Tapped, During, Button, Nobody, "the button, both changed, A asks and B doesn't"),
        (a, changed(return_first), Tapped, During, Button, Nobody, "the button, changed: B's first end shortcut, not its dictation's key"),
        (plain, asks, Tapped, During, Copy, ModelOfB, "copied: as a press of B's start shortcut"),
        (a, changed(raw), Held, During, Copy, Nobody, "copied, changed, A's key still down"),
        (plain, own_ids(return_first), Tapped, During, Copy, ModelOfB, "copied, ids of B's own: as a press of its start shortcut, not by its first end shortcut"),
        (only_holds(a), on(ELSEWHERE, [false, true]), Held, During, Copy, Nobody, "copied, A only holds: not as the hold shortcut of the same id on B's key"),
        (only_holds(plain), own_ids(and_holds(raw, true)), Held, During, Copy, ModelOfB, "copied, A only holds: as B's hold shortcut on that key"),
        (only_holds(plain), own_ids(and_holds(raw, true)), Held, Waiting, Copy, ModelOfB, "the same, the start waited"),
        (plain, asks, Tapped, During, Service(false), ModelOfB, "a service: as a press of B's start shortcut"),
        (a, changed(raw), Tapped, During, Service(false), Nobody, "a service, changed"),
        (plain, raw, Held, During, Service(true), ModelOfB, "the service that asks by itself"),
        (a, and_holds(only_holds(raw), true), Tapped, During, Service(false), Nobody, "a service where B only holds: as its first hold shortcut, not the one on A's key"),
        (plain, changed(and_holds(only_holds(asks), false)), Tapped, During, Service(false), ModelOfB, "the same, B asks, changed"),
        (plain, changed(asks), Tapped, During, MicrophoneClosed, Nobody, "the microphone closed by itself: no end says that a model is asked"),
        (plain, always(asks), Tapped, During, MicrophoneOpen, Nobody, "the microphone open without a recording, B always asks"),
    ]);
}

#[path = "workflow_who_hears_tests.rs"]
mod who_hears;
