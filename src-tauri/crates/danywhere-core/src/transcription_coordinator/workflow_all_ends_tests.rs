//! Whichever way a recording ends, its text goes where the profile in front says: one
//! table, a row for each way that can go wrong for a reason of its own, with what comes
//! of it written out.
//!
//! What can make a difference, each with a row of its own: what ends it; whether its key
//! is down still, since A's workflow says then that letting go of it ends the recording;
//! whether the profile in front
//! has that key, another one or another shortcut on it, and under which ids; whether its
//! workflow was changed, where an end without an exit is looked up otherwise; and when
//! the profile comes to the front. Nothing A says makes one, so A says the opposite.

use super::*;
use crate::start_keys::{service_end, service_start_binding};
use crate::workflow::step_values::post_processes;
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
    no_instruction: bool,
    /// Where its hold shortcut lies, which is `key` but in one that only starts with that.
    holds_on: &'static str,
    /// Whether its hold shortcuts append an Enter; nothing else of it does.
    hold_enters: bool,
    mode: PostProcessMode,
    drawn: Drawn,
}

/// What of its workflow a person changed on the page.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drawn {
    /// Nothing: it is the lists' own.
    No,
    /// Only the hold time, so every end is where the lists have it.
    HoldTime,
    /// Letting go of its key ends as its end shortcut on [`RETURN`] does.
    LetGoAsReturn,
    /// [`RETURN`] pressed while its key is down ends as letting go of that does.
    ReturnAsLetGo,
    /// Letting go of [`HERE`] is an end of its own, which asks a language model; the second
    /// one in a profile that dictates on another key, and so of another number.
    OwnLetGo,
    /// One key has an end of its own in each of two states.
    InEachState(OwnEnds),
}

/// What one key says in two states.
#[derive(Debug, Clone, Copy, PartialEq)]
struct OwnEnds {
    apart: Apart,
    /// Whether it asks a language model in the first state and in the second; in the
    /// first with earlier dictations, in the second without.
    asks: [bool; 2],
    numbers: Numbers,
}

/// What tells the two states of [`OwnEnds`] apart.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Apart {
    /// Letting go of [`HERE`] while the text is spoken, and while the instruction is.
    Spoken,
    /// [`RETURN`] pressed while [`HERE`] is down, and once it is up.
    KeyDown,
}

/// Which numbers the ends of [`OwnEnds`] get.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Numbers {
    /// The same ones in two profiles with the same keys.
    Alike,
    /// Each that of the other.
    Swapped,
    /// Others, since another end came first.
    Apart,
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
        no_instruction: false,
        holds_on: key,
        hold_enters: false,
        mode: WithInstructionKey,
        drawn: Drawn::No,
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
        if self.hold_enters {
            let holds = values.hold_keys.iter_mut();
            holds.for_each(|hold| hold.append_text = " {Enter}".to_string());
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
        if self.no_instruction {
            values.instruction_keys.clear();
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

/// The changes that make `has` of the workflow of the profile `layer`.
fn changes(settings: &AppSettings, layer: Option<&str>, has: Has) -> Vec<Edit> {
    let (platform, library) = (KeyPlatform::current(), settings.keyboard_implementation);
    let made = &app::workflow_for(rules(), &keys_of(settings, layer), platform, library).made;
    let ends = |exit: &&Exit, on: On, key: &str| {
        let ends = matches!(made.origins.get(&exit.id), Some(Origin::Ends(_)));
        ends && exit.on == on && exit.keys.as_deref() == Some(key)
    };
    let key = match has.drawn {
        Drawn::OwnLetGo | Drawn::InEachState(_) => HERE,
        _ => has.holds_on,
    };
    let exits = || made.workflow.exits.iter();
    let let_go = || exits().filter(|exit| ends(exit, On::Release, key));
    let of_return = || exits().find(|exit| ends(exit, On::Press, RETURN));
    let adds = |from: &Exit, on: On, key: &str, like: Option<&Exit>| Edit::AddExit {
        from: Target::Circle(from.from),
        on,
        keys: Some(key.to_string()),
        ms: None,
        to: Target::Circle(from.to),
        steps: match like {
            Some(like) => like.steps.clone(),
            None => REWORKED[..5]
                .iter()
                .cloned()
                .map(WorkflowStep::of)
                .collect(),
        },
        like: like.map(|like| like.id.clone()),
    };
    let instead = |like: Option<&Exit>| {
        let gone = let_go().map(|exit| Edit::RemoveExit {
            exit: exit.id.clone(),
        });
        let new = let_go().map(|exit| adds(exit, On::Release, key, like));
        new.chain(gone).collect::<Vec<_>>()
    };
    let edits = match has.drawn {
        Drawn::No => return Vec::new(),
        Drawn::HoldTime => vec![Edit::SetHoldMs { ms: HOLD_MS + 50 }],
        Drawn::LetGoAsReturn => instead(Some(of_return().expect("an end shortcut on it"))),
        Drawn::ReturnAsLetGo => let_go()
            .map(|exit| adds(exit, On::Press, RETURN, Some(exit)))
            .collect(),
        Drawn::OwnLetGo => {
            let first = let_go().filter(|_| has.key != HERE);
            let first = first.map(|exit| adds(exit, On::Press, "ctrl+f7", None));
            first.chain(instead(None)).collect()
        }
        Drawn::InEachState(OwnEnds {
            apart,
            asks,
            numbers,
        }) => {
            let phases = crate::workflow::phases_of(&made.workflow);
            let instructed = |exit: &Exit| phases.spoken(exit.from) == [true];
            let states = crate::workflow::diagram::diagram(&made.workflow).states;
            let held = |exit: &Exit| {
                let mut states = states.iter().filter(|state| state.circle == exit.from);
                states.any(|state| state.held.iter().any(|held| held == HERE))
            };
            let (on, key) = match apart {
                Apart::Spoken => (On::Release, HERE),
                Apart::KeyDown => (On::Press, RETURN),
            };
            let is_second = |exit: &Exit| match apart {
                Apart::Spoken => instructed(exit),
                Apart::KeyDown => !held(exit),
            };
            let listed = || {
                let of_key = exits().filter(|exit| ends(exit, on.clone(), key));
                of_key.filter(|exit| apart == Apart::Spoken || !instructed(exit))
            };
            let says = |exit: &Exit, edit: &mut Edit| {
                let Edit::AddExit { steps, .. } = edit else {
                    unreachable!()
                };
                let second = is_second(exit);
                steps
                    .retain(|step| asks[usize::from(second)] || step.action != Action::PostProcess);
                let asking = steps.iter_mut();
                for step in asking.filter(|step| step.action == Action::PostProcess) {
                    step.earlier_dictations = Some(!second);
                    // An end after an instruction has a step of its own, or it doesn't run.
                    if instructed(exit) {
                        step.action = Action::PostProcessWithInstruction;
                    }
                }
            };
            let own = listed().map(|exit| {
                let mut edit = adds(exit, on.clone(), key, None);
                says(exit, &mut edit);
                edit
            });
            let mut own: Vec<_> = own.collect();
            let second = listed().filter(|exit| is_second(exit)).count();
            assert!(second > 0 && second < own.len(), "one in each state");
            if numbers == Numbers::Swapped {
                own.reverse();
            }
            let first = listed().filter(|_| numbers == Numbers::Apart);
            let first = first.map(|exit| adds(exit, On::Press, "ctrl+f7", None));
            let gone = listed().map(|exit| Edit::RemoveExit {
                exit: exit.id.clone(),
            });
            first.chain(own).chain(gone).collect()
        }
    };
    assert!(!edits.is_empty(), "nothing to change for {:?}", has.drawn);
    edits
}

/// How the recording was begun, in the profile A with its key [`HERE`].
#[derive(Debug, Clone, Copy, PartialEq)]
enum Begun {
    Tapped,
    /// Tapped while the start waits, and its key goes up with B in front already.
    TappedInto,
    /// Its key is still down as the recording ends.
    Held,
    /// Tapped, and then the instruction shortcut of A too: an instruction is recorded.
    Instructed,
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
    /// An instruction shortcut tapped, and then [`HERE`] goes up.
    LetGoInstructed(&'static str),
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
    /// One of these, and an Enter is pressed after the text.
    AndEnter(&'static To),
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
    let ways = [Some(WORK), None];
    let drawn = [
        changes(&settings, ways[0], a),
        changes(&settings, ways[1], b),
    ];
    drawn_in(asking_apart(settings), ways, drawn)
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
            Begun::Held | Begun::TappedInto => desk.press(HERE),
            Begun::Instructed => {
                desk.tap(HERE);
                desk.until(desk.now + 2 * HOLD_MS);
                desk.tap(INSTRUCT_HERE);
            }
            Begun::ByCommand => desk.commanded(TOGGLE),
            Begun::ByService => desk.command(Command::StartLocked {
                binding_id: service_start_binding(&values(settings, a), false).expect("a start"),
            }),
        }
    }
    if begun != Begun::TappedInto {
        desk.until(desk.now + 2 * HOLD_MS);
    }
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
            if begun == Begun::TappedInto {
                desk.release(HERE);
            }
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
        End::LetGoInstructed(key) => {
            desk.tap(key);
            desk.until(desk.now + 2 * HOLD_MS);
            assert!(desk.records(), "the instruction is being spoken");
            desk.release(HERE);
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
            let b_s = values(settings, b).instruction_keys;
            let instruction = b_s.first().map(|key| format!("instruction:{}", key.id));
            let snapshot = ends_with(&desk, began, front);
            let by_it = instruction.is_some_and(|id| snapshot.end.id == id);
            let to = match (to.as_slice(), reworked) {
                ([], false) => &To::Nobody,
                ([to], true) if to == provider_of(a) => &To::ModelOfA,
                ([to], true) if to == provider_of(b) && by_it => &To::InstructionOfB,
                ([to], true) if to == provider_of(b) => &To::ModelOfB,
                _ => &To::Otherwise,
            };
            match presses_a_key(&snapshot, matches!(end, End::Instruction(_))) {
                true => To::AndEnter(to),
                false => *to,
            }
        }
        _ => To::Otherwise,
    }
}

/// Whether a key is pressed after the text, which ended after a `spoken` instruction or
/// without: as the steps drawn say, else as the entry of its end.
fn presses_a_key(snapshot: &DictationSnapshot, spoken: bool) -> bool {
    let drawn = match spoken {
        true => &snapshot.carried_after_instruction,
        false => &snapshot.carried,
    };
    let listed = || crate::end_steps::delivery_steps(&snapshot.end, KeyPlatform::current());
    let steps = drawn.clone().unwrap_or_else(listed);
    steps.iter().any(|step| step.action == Action::SendKey)
}

/// Whether DanyWhere hears the key of `end`: on Linux only what starts a dictation is
/// registered during a recording, and no [`RETURN`] and no instruction shortcut here does.
fn is_heard(end: End) -> bool {
    let starts = !matches!(
        end,
        End::Press(RETURN) | End::Instruction(_) | End::LetGoInstructed(_)
    );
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
    drawn(has, Drawn::HoldTime)
}

const fn drawn(has: Has, drawn: Drawn) -> Has {
    Has { drawn, ..has }
}

/// Whose hold shortcuts append an Enter.
const fn enters(has: Has) -> Has {
    Has {
        hold_enters: true,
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

/// Without an instruction shortcut.
const fn uninstructed(has: Has) -> Has {
    Has {
        no_instruction: true,
        ..has
    }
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
    let only_ends = Has { no_start: true, no_hold: true, ..asks };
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
        (returns(on(HERE, NO), false), THERE, Held, During, Press(RETURN), RunsOn, "an end shortcut B doesn't have pressed: B's keys apply"),
        (on(HERE, YES), and_holds(asks, false), Held, During, LetGo, Nobody, "another hold shortcut of B on the key doesn't"),
        (on(HERE, NO), raw, Tapped, During, Instruction(INSTRUCT_ELSEWHERE), InstructionOfB, "B's instruction"),
        (on(HERE, NO), raw, Held, During, Instruction(INSTRUCT_HERE), RunsOn, "an instruction shortcut B doesn't have, while A's key is down: B's keys apply"),
        (on(HERE, NO), own_ids(on(HERE, NO)), ByService, WhileDown, Instruction(INSTRUCT_HERE), InstructionOfB, "begun by a service: A's instruction, whose key is B's under another id"),
        (on(HERE, NO), raw, ByService, WhileDown, Instruction(INSTRUCT_HERE), ModelOfB, "begun by a service: A's instruction, whose id is another key in B"),
        (NEW, never(asks), Tapped, During, Instruction(INSTRUCT_ELSEWHERE), RunsOn, "B never asks and has no instruction"),
        (returns(on(HERE, NO), true), own_ids(returns(asks, false)), Tapped, During, Press(RETURN), Nobody, "B's end shortcut on a key A has one on, too"),
        (returns(on(HERE, NO), true), own_ids(returns(asks, false)), Held, During, Press(RETURN), Nobody, "the same while A's key is down, whose keys are registered still"),
        (returns(on(HERE, NO), false), changed(own_ids(returns(raw, true))), Held, During, Press(RETURN), ModelOfB, "the same, B asks, changed"),
        (NEW, TURNED, Held, Waiting, LetGo, ModelOfB, "the start waited: the dictation is B's"),
        (on(HERE, YES), THERE, Held, Waiting, LetGo, Nobody, "the start waited, no key of B: as where it ran already (A559, A569)"),
        (on(HERE, YES), changed(THERE), Held, Waiting, LetGo, Nobody, "the start waited, no key of B, changed (A559, A569)"),
        (on(HERE, NO), only_ends, Held, During, LetGo, ModelOfB, "no key of B, which has neither a start nor a hold shortcut: as its first end shortcut"),
        (returns(on(HERE, NO), false), changed(THERE), Held, During, Press(RETURN), RunsOn, "an end shortcut B doesn't have pressed, changed: B's keys apply"),
    ]);
}

/// A recording that went on to an instruction in A, and B's workflow has no state that records
/// one: every key that ends a recording in B ends it, by what B says.
#[rustfmt::skip]
#[test]
fn an_instruction_ends_by_the_keys_of_a_profile_without_one() {
    use {Begun::*, Comes::*, End::*, To::*};
    let a = on(HERE, NO);
    let asks = returns(on(ELSEWHERE, YES), true);
    let (silent, bare) = (never(asks), uninstructed(asks));
    check(&[
        (a, silent, Instructed, During, Press(ELSEWHERE), Nobody, "B never asks: its dictation key"),
        (a, changed(silent), Instructed, During, Press(ELSEWHERE), Nobody, "the same, changed"),
        (a, silent, Instructed, During, Press(RETURN), Nobody, "B never asks: its end shortcut"),
        (a, changed(silent), Instructed, During, Press(RETURN), Nobody, "the same, changed"),
        (a, silent, Instructed, During, Button, Nobody, "B never asks: the button"),
        (a, bare, Instructed, During, Press(ELSEWHERE), ModelOfB, "B has no instruction shortcut: its dictation key"),
        (a, changed(bare), Instructed, During, Press(ELSEWHERE), ModelOfB, "the same, changed"),
        (a, bare, Instructed, During, Press(RETURN), ModelOfB, "B has no instruction shortcut: its end shortcut"),
        (a, changed(bare), Instructed, During, Press(RETURN), ModelOfB, "the same, changed"),
        (a, asks, Instructed, During, Press(ELSEWHERE), ModelOfB, "B has one: its dictation key"),
        (a, silent, Instructed, During, Press(HERE), RunsOn, "no key of B"),
        (a, only_holds(asks), Instructed, During, Press(RETURN), ModelOfB, "B only holds: its end shortcut"),
        (a, only_holds(bare), Instructed, During, Press(RETURN), ModelOfB, "B only holds and has no instruction shortcut: its end shortcut"),
        (a, only_holds(bare), Tapped, During, Press(RETURN), ModelOfB, "the text, B only holds: its end shortcut"),
    ]);
}

/// What the key does says the transition it took, whatever end that is like: let go of is
/// let go of, pressed is pressed, and in B it is what B has at the same event of that key.
#[rustfmt::skip]
#[test]
fn a_key_drawn_otherwise_ends_by_what_the_key_did() {
    use {Begun::*, Comes::*, End::*, To::*};
    let raw = on(HERE, NO);
    let as_return = drawn(returns(raw, false), Drawn::LetGoAsReturn);
    let as_let_go = drawn(raw, Drawn::ReturnAsLetGo);
    let own = drawn(raw, Drawn::OwnLetGo);
    let own_later = drawn(and_holds(on(ELSEWHERE, NO), false), Drawn::OwnLetGo);
    check(&[
        (as_return, NEW, Held, Alone, LetGo, Nobody, "alone, let go of as Return ends, which asks nobody"),
        (as_return, returns(THERE, true), Held, During, LetGo, Nobody, "let go of as A's Return ends, no key of B: as B's first hold shortcut, not as B's Return"),
        (as_return, changed(returns(THERE, true)), Held, During, LetGo, Nobody, "the same, B changed"),
        (as_return, returns(NEW, true), Held, Waiting, LetGo, Nobody, "the start waited, let go of as A's Return ends: as letting go of that key in B, not as B's Return"),
        (as_let_go, THERE, Held, During, Press(RETURN), RunsOn, "pressed as letting go ends in A, no key of B: B's keys apply"),
        (as_let_go, returns(THERE, true), Held, During, Press(RETURN), ModelOfB, "pressed as letting go ends in A: as B's end shortcut on that key"),
        (own, own_later, Held, Waiting, LetGo, ModelOfB, "the start waited, an end of its own in both, under another number in B"),
        (raw, own_later, Held, Waiting, LetGo, ModelOfB, "the start waited, an end of its own only in B"),
        (own, and_holds(on(ELSEWHERE, NO), true), Held, Waiting, LetGo, ModelOfB, "the start waited, an end of its own only in A: as B's hold shortcut on that key, not its first"),
    ]);
}

/// Letting go of a key B doesn't have does all that letting go says in B, an Enter after the
/// text too, by the lists and drawn alike (A578); an end without any key presses none. The
/// command from outside ends as letting go does, and what it presses is its own.
#[rustfmt::skip]
#[test]
fn letting_go_of_a_key_presses_the_enter_a_hold_shortcut_appends() {
    use {Begun::*, Comes::*, End::*, To::*};
    let (raw, toggle) = (on(HERE, NO), End::Command(TOGGLE));
    let (there, alone) = (enters(THERE), enters(NEW));
    let by_instruction = enters(on(ELSEWHERE, NO));
    check(&[
        (alone, NEW, Held, Alone, LetGo, AndEnter(&Nobody), "alone, let go of"),
        (changed(alone), NEW, Held, Alone, LetGo, AndEnter(&Nobody), "alone, let go of, changed"),
        (raw, there, Held, During, LetGo, AndEnter(&Nobody), "no key of B"),
        (raw, changed(there), Held, During, LetGo, AndEnter(&Nobody), "no key of B, changed"),
        (returns(raw, false), there, Held, During, Press(RETURN), RunsOn, "pressed, no key of B: B's keys apply"),
        (returns(raw, false), changed(there), Held, During, Press(RETURN), RunsOn, "the same, changed"),
        (raw, by_instruction, Held, During, Instruction(INSTRUCT_HERE), RunsOn, "an instruction shortcut B doesn't have, let go of: B's keys apply"),
        (raw, changed(by_instruction), Held, During, Instruction(INSTRUCT_HERE), RunsOn, "the same, changed"),
        (alone, NEW, Held, Alone, Button, Nobody, "alone, the button"),
        (changed(alone), NEW, Held, Alone, Button, ModelOfA, "alone, the button, changed"),
        (alone, NEW, Held, Alone, Copy, ModelOfA, "alone, copied"),
        (changed(alone), NEW, Held, Alone, Copy, ModelOfA, "alone, copied, changed"),
        (alone, NEW, Held, Alone, Service(false), ModelOfA, "alone, a service"),
        (changed(alone), NEW, Held, Alone, Service(false), ModelOfA, "alone, a service, changed"),
        (alone, NEW, Held, Alone, toggle, AndEnter(&Nobody), "alone, a command"),
        (changed(alone), NEW, Held, Alone, toggle, AndEnter(&Nobody), "alone, a command, changed"),
    ]);
}

/// Whether the recording begun in A asks a language model at its `end` in B, after an
/// instruction or without, and whether by an end that lets earlier dictations go along, as
/// only one of its own does.
fn asks_at(a: Has, b: Has, (begun, comes): (Begun, Comes), end: End) -> Option<bool> {
    let settings = profiles(a, b);
    let Played { desk, ways, ended } = play(&settings, begun, comes, end);
    assert_eq!((desk.records(), ended), (false, 1), "it ended");
    let instructs = |did: &String| did == "start_instruction";
    let spoken = desk.shared.app().did.iter().any(instructs);
    let is_to_be = matches!(end, End::LetGoInstructed(_));
    assert_eq!(spoken, is_to_be, "an instruction began: {a:?}, {b:?}");
    let last = desk.shared.app().ended.last().cloned();
    let snapshot = ends_by(&settings, last.expect("an end"), ways, spoken);
    let snapshot = match spoken {
        true => snapshot.with_spoken_instruction(false),
        false => snapshot,
    };
    let mut steps = snapshot.carried.iter().flatten();
    let asking = steps.find(|step| post_processes(&step.action));
    let earlier = asking.and_then(|step| step.earlier_dictations);
    snapshot.post_process.then_some(earlier == Some(true))
}

/// Plays one key, which says one thing in the first of two states and another in the
/// second: what counts is what B says for the state the recording is in, whichever numbers
/// its ends have and whatever A says. `lists`: profiles that leave it to the lists, and what
/// these say in each.
fn check_states(
    apart: Apart,
    lists: &[(Has, [Option<bool>; 2])],
    ways: &[(Begun, Comes, End, bool)],
) {
    let plain = lists[0].0;
    let own = |asks, numbers| {
        let ends = OwnEnds {
            apart,
            asks,
            numbers,
        };
        drawn(plain, Drawn::InEachState(ends))
    };
    let mut rows = lists.to_vec();
    for asks in [[true, false], [false, true], [true, true], [false, false]] {
        for numbers in [Numbers::Alike, Numbers::Swapped, Numbers::Apart] {
            let says = [true, false].map(|first| asks[usize::from(!first)].then_some(first));
            rows.push((own(asks, numbers), says));
        }
    }
    let begun_in = [
        plain,
        own([true, false], Numbers::Alike),
        own([false, true], Numbers::Alike),
    ];
    let (mut wrong, mut all) = (Vec::new(), 0);
    for (b, says) in rows {
        for a in begun_in {
            for (begun, comes, end, second) in ways.iter().filter(|way| is_heard(way.2)) {
                all += 1;
                let found = asks_at(a, b, (*begun, *comes), *end);
                let says = says[usize::from(*second)];
                if found != says {
                    let (a, b) = (a.drawn, b.drawn);
                    let row = format!("{begun:?}, {comes:?}, {end:?}, A {a:?}, B {b:?}");
                    wrong.push(format!("{row}: {found:?}, not {says:?}"));
                }
            }
        }
    }
    let no = wrong.len();
    assert!(wrong.is_empty(), "{no} of {all}:\n{}", wrong.join("\n"));
}

#[test]
fn a_key_let_go_of_ends_as_what_is_spoken_says() {
    use {Begun::*, Comes::*, End::*};
    let (raw, asks) = (on(HERE, NO), TURNED);
    // By the lists an instruction always asks.
    let lists = [
        (raw, [None, Some(false)]),
        (asks, [Some(false), Some(false)]),
    ];
    let ways = [
        (Held, During, LetGo, false),
        (Held, During, LetGoInstructed(INSTRUCT_HERE), true),
        (Held, Unheard, LetGo, false),
        (Held, Waiting, LetGo, false),
        (Held, Waiting, LetGoInstructed(INSTRUCT_HERE), true),
    ];
    check_states(Apart::Spoken, &lists, &ways);
}

/// The same where the run hears of B only after the end.
#[test]
fn a_key_let_go_of_ends_as_what_is_spoken_says_where_the_run_hears_later() {
    let way = (
        Begun::Held,
        Comes::Unheard,
        End::LetGoInstructed(INSTRUCT_HERE),
        true,
    );
    check_states(
        Apart::Spoken,
        &[(on(HERE, NO), [None, Some(false)])],
        &[way],
    );
}

#[test]
fn an_end_shortcut_ends_as_the_key_still_down_or_up_says() {
    use {Begun::*, Comes::*, End::*};
    let raw = on(HERE, NO);
    let (plain, asks) = (returns(raw, false), returns(raw, true));
    let lists = [(plain, [None, None]), (asks, [Some(false), Some(false)])];
    let ways = [
        (Held, During, Press(RETURN), false),
        (Tapped, During, Press(RETURN), true),
        (Held, Unheard, Press(RETURN), false),
        (Tapped, Unheard, Press(RETURN), true),
        (Held, Waiting, Press(RETURN), false),
        (Tapped, Waiting, Press(RETURN), true),
        (TappedInto, Waiting, Press(RETURN), true),
    ];
    check_states(Apart::KeyDown, &lists, &ways);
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
        (plain, own_ids(Has { key: HERE, holds_on: HERE, ..return_first }), TappedInto, Waiting, Copy, ModelOfB, "copied, the start waited and its key went up in B, ids of B's own: as B's start shortcut on that key, not by its first end shortcut"),
        (plain, asks, Tapped, During, Service(false), ModelOfB, "a service: as a press of B's start shortcut"),
        (a, changed(raw), Tapped, During, Service(false), Nobody, "a service, changed"),
        (plain, raw, Held, During, Service(true), ModelOfB, "the service that asks by itself"),
        (a, and_holds(only_holds(raw), true), Tapped, During, Service(false), Nobody, "a service where B only holds: as its first hold shortcut, not the one on A's key"),
        (plain, changed(and_holds(only_holds(asks), false)), Tapped, During, Service(false), ModelOfB, "the same, B asks, changed"),
        (plain, changed(asks), Tapped, During, MicrophoneClosed, Nobody, "the microphone closed by itself: no end says that a model is asked"),
        (plain, always(asks), Tapped, During, MicrophoneOpen, Nobody, "the microphone open without a recording, B always asks"),
    ]);
}

#[path = "workflow_all_ends_tests/around_the_change.rs"]
mod around_the_change;
#[path = "workflow_all_ends_tests/second_reader.rs"]
mod second_reader;
#[path = "workflow_all_ends_tests/second_reader_no_state.rs"]
mod second_reader_no_state;
#[path = "workflow_who_hears_tests.rs"]
mod who_hears;
