//! Cases of a second reader: a spoken instruction begun in A goes on with B in front, whose
//! workflow has no state for one. It ends once, by a key that counts in front, nothing of
//! it is dropped, and its text goes to no language model the way doesn't name.

use super::*;
use Do::*;

/// What a person does, one after the other.
#[derive(Debug, Clone, Copy)]
enum Do {
    Down(&'static str),
    Up(&'static str),
    Tap(&'static str),
    /// Time for a key down to count as held, or for a pause between words.
    Wait,
    ToA,
    ToB,
    /// The dictation before is done: the start that waited begins.
    Done,
}

/// The dictation in A is tapped or held on [`HERE`], the instruction lies on
/// [`INSTRUCT_HERE`]; B dictates on [`ELSEWHERE`] and never asks a language model. Only
/// letting go of a hold shortcut of B presses an Enter.
const A: Has = returns(on(HERE, [false, true]), true);
const B: Has = returns(enters(never(on(ELSEWHERE, YES))), false);
/// The same with a language model on request, and no instruction shortcut to ask it by.
const ON_REQUEST: Has = returns(enters(uninstructed(on(ELSEWHERE, NO))), false);

/// A way through both, whether another dictation is worked on at its begin, which step
/// of it (the last one but for what follows the end) ends the recording, and what becomes
/// of the text.
struct Way {
    name: &'static str,
    at_work: bool,
    does: &'static [Do],
    /// What is still done once it ended, which ends and starts nothing.
    after: &'static [Do],
    /// The profile it ends in, the one it began in, and what becomes of its text.
    in_front: Option<&'static str>,
    began: Option<&'static str>,
    to: To,
}

const fn way(name: &'static str, does: &'static [Do], after: &'static [Do], to: To) -> Way {
    Way {
        name,
        at_work: false,
        does,
        after,
        in_front: None,
        began: Some(WORK),
        to,
    }
}

const BACK_IN_A: Option<&str> = Some(WORK);

#[rustfmt::skip]
fn ways() -> Vec<Way> {
    use To::*;
    vec![
        Way { in_front: BACK_IN_A, ..way("there and back, ended by A's key",
            &[Tap(HERE), Wait, Tap(INSTRUCT_HERE), Wait, ToB, Wait, ToA, Wait, Down(HERE)], &[Up(HERE)], ModelOfA) },
        Way { in_front: BACK_IN_A, ..way("held, there and back, let go of in A",
            &[Down(HERE), Wait, Tap(INSTRUCT_HERE), Wait, ToB, ToA, Wait, Up(HERE)], &[], ModelOfA) },
        way("there, back and there again, ended by B's key",
            &[Tap(HERE), Wait, Tap(INSTRUCT_HERE), Wait, ToB, Wait, ToA, Wait, ToB, Wait, Down(ELSEWHERE)], &[Up(ELSEWHERE)], Nobody),
        way("there and back before the instruction, there again in it, ended by B's Return",
            &[Tap(HERE), ToB, Wait, ToA, Tap(INSTRUCT_HERE), Wait, ToB, Wait, Down(RETURN)], &[Up(RETURN)], Nobody),
        way("the instruction shortcut still holds it as B's key is tapped, and ends it as it goes up",
            &[Tap(HERE), Wait, Down(INSTRUCT_HERE), Wait, ToB, Wait, Tap(ELSEWHERE), Wait, Up(INSTRUCT_HERE)], &[], AndEnter(&Nobody)),
        way("the instruction shortcut down and held, let go of in B",
            &[Tap(HERE), Wait, Down(INSTRUCT_HERE), Wait, ToB, Wait, Up(INSTRUCT_HERE)], &[], AndEnter(&Nobody)),
        way("the instruction shortcut tapped into B, ended by B's key",
            &[Tap(HERE), Wait, Down(INSTRUCT_HERE), ToB, Up(INSTRUCT_HERE), Wait, Down(ELSEWHERE)], &[Up(ELSEWHERE)], Nobody),
        Way { at_work: true, ..way("the start waited in A, its instruction goes on in B",
            &[Tap(HERE), Wait, Done, Wait, Tap(INSTRUCT_HERE), Wait, ToB, Wait, Down(ELSEWHERE)], &[Up(ELSEWHERE)], Nobody) },
        Way { at_work: true, ..way("the start waited there and back, its instruction goes on in B",
            &[Tap(HERE), ToB, Wait, ToA, Done, Wait, Tap(INSTRUCT_HERE), Wait, ToB, Down(RETURN)], &[Up(RETURN)], Nobody) },
        Way { in_front: BACK_IN_A, ..way("the instruction shortcut tapped into B, back in A pressed again",
            &[Tap(HERE), Wait, Down(INSTRUCT_HERE), ToB, Up(INSTRUCT_HERE), Wait, ToA, Wait, Tap(INSTRUCT_HERE), Wait, Down(HERE)], &[Up(HERE)], ModelOfA) },
    ]
}

/// The start waited and its key is down still, so the recording is in A's workflow while B
/// is in front: both rules at once.
#[rustfmt::skip]
fn ways_held() -> Vec<Way> {
    use To::*;
    let waited = |name, does, after, to| Way { at_work: true, began: None, ..way(name, does, after, to) };
    vec![
        waited("held since it waited, an instruction, let go of",
            &[Down(HERE), Wait, ToB, Done, Wait, Tap(INSTRUCT_HERE), Wait, Up(HERE)], &[], AndEnter(&Nobody)),
        waited("held since it waited, an instruction, ended by Return",
            &[Down(HERE), Wait, ToB, Done, Wait, Tap(INSTRUCT_HERE), Wait, Down(RETURN)], &[Up(RETURN), Up(HERE)], Nobody),
        waited("held since it waited, an instruction in A, let go of in B",
            &[Down(HERE), Wait, Done, Wait, Tap(INSTRUCT_HERE), Wait, ToB, Wait, Up(HERE)], &[], AndEnter(&Nobody)),
    ]
}

fn does(desk: &mut Desk, one: Do) {
    match one {
        Down(key) => desk.press(key),
        Up(key) => desk.release(key),
        Tap(key) => desk.tap(key),
        Wait => desk.until(desk.now + 2 * HOLD_MS),
        ToA => desk.profile(Some(WORK)),
        ToB => desk.profile(None),
        Done => desk.finish(),
    }
}

/// Plays `way`, then a dictation all in the profile in front: what is wrong with it.
fn wrong_with(settings: &AppSettings, way: &Way) -> Option<String> {
    let (platform, library) = (KeyPlatform::current(), settings.keyboard_implementation);
    let mut desk = match way.at_work {
        true => while_one_is_worked_on(settings, platform, library),
        false => Desk::new(settings, platform, library),
    };
    desk.profile(Some(WORK));
    desk.did();
    let before = desk.shared.app().ended.len();
    let ended = |desk: &Desk| desk.shared.app().ended.len() - before;
    let (last, earlier) = way.does.split_last().expect("something is done");
    for one in earlier {
        does(&mut desk, *one);
        if ended(&desk) > 0 {
            return Some(format!("ended by {one:?} already"));
        }
    }
    if !desk.records() {
        return Some("it doesn't record".to_string());
    }
    does(&mut desk, *last);
    if desk.records() || ended(&desk) != 1 {
        let all = ended(&desk);
        return Some(format!("records: {}, ended: {all}", desk.records()));
    }
    let cuts = {
        let app = desk.shared.app();
        let cut = |what: &&String| what.starts_with("start_instruction");
        app.did.iter().filter(cut).count()
    };
    if cuts > 1 || cuts == 0 && !way.at_work {
        return Some(format!("{cuts} instructions begun"));
    }
    let spoken = cuts == 1;
    let found = {
        let app = desk.shared.app();
        let ended = app.ended.last().cloned().expect("an end");
        let snapshot = ends_by(&app.settings, ended, [way.began, way.in_front], spoken);
        let snapshot = match spoken {
            true => snapshot.with_spoken_instruction(false),
            false => snapshot,
        };
        let provider = snapshot.settings.post_process_provider_id.as_str();
        let to = match snapshot.post_process {
            false => &To::Nobody,
            true if provider == provider_of(Some(WORK)) => &To::ModelOfA,
            true => &To::ModelOfB,
        };
        match presses_a_key(&snapshot, spoken) {
            true => To::AndEnter(to),
            false => *to,
        }
    };
    for one in way.after {
        does(&mut desk, *one);
    }
    let did = desk.did();
    let dropped = did
        .iter()
        .any(|what| what.contains("discard") || what.contains("cancel"));
    if desk.records() || ended(&desk) != 1 || dropped {
        return Some(format!("afterwards: records {}, {did:?}", desk.records()));
    }
    // The next one begins and ends as ever.
    desk.finish();
    desk.until(desk.now + 2 * HOLD_MS);
    let key = way.in_front.map_or(ELSEWHERE, |_| HERE);
    desk.tap(key);
    desk.until(desk.now + 2 * HOLD_MS);
    let began = desk.records();
    desk.tap(key);
    if !began || desk.records() || ended(&desk) != 2 {
        return Some(format!("the next: began {began}, ended {}", ended(&desk)));
    }
    let asked = spoken && values(settings, None).post_process_mode != Never;
    let to = match way.to {
        To::Nobody if asked => To::ModelOfB,
        To::AndEnter(_) if asked => To::AndEnter(&To::ModelOfB),
        to => to,
    };
    (found != to).then(|| format!("{found:?}, not {to:?}, spoken: {spoken}"))
}

fn all_right(pairs: &[(&str, Has, Has)], ways: &[Way]) {
    if KeyPlatform::current() == KeyPlatform::Linux {
        return;
    }
    let mut wrong = Vec::new();
    for (drawn, a, b) in pairs {
        let settings = profiles(*a, *b);
        for way in ways {
            if let Some(why) = wrong_with(&settings, way) {
                wrong.push(format!("{drawn}, {}: {why}", way.name));
            }
        }
    }
    let all = wrong.len();
    assert!(wrong.is_empty(), "{all}:\n{}", wrong.join("\n"));
}

const PAIRS: [(&str, Has, Has); 7] = [
    ("lists", A, B),
    ("B changed", A, changed(B)),
    ("A changed", changed(A), B),
    (
        "both changed, ids of B's own",
        changed(A),
        changed(own_ids(B)),
    ),
    ("on request", A, ON_REQUEST),
    ("on request, changed", A, changed(ON_REQUEST)),
    (
        "on request, both changed",
        changed(A),
        changed(own_ids(ON_REQUEST)),
    ),
];

#[test]
fn an_instruction_ends_once_by_a_key_in_front_that_has_no_state_for_it() {
    all_right(&PAIRS, &ways());
}

#[test]
fn an_instruction_held_since_its_start_waited_ends_as_the_profile_in_front_says() {
    all_right(&PAIRS, &ways_held());
}

/// Held in A, and the same key is B's instruction shortcut: nothing was asked, so letting
/// go of it is letting go of a key B doesn't dictate by, and no language model hears of it.
#[test]
fn a_dictation_held_into_a_profile_that_instructs_by_its_key_is_no_instruction() {
    let (a, b) = (on(HERE, NO), on(ELSEWHERE, NO));
    let ways = [Some(WORK), None];
    let mut wrong = Vec::new();
    for drawn in [false, true] {
        let library = KeyboardImplementation::HandyKeys;
        let in_front = |values: &mut ProfileValues| {
            b.set(values);
            values.instruction_keys[0].shortcut = HERE.to_string();
        };
        let settings = two_profiles(library, in_front, |values| a.set(values));
        let changed = match drawn {
            true => vec![Edit::SetHoldMs { ms: HOLD_MS + 50 }],
            false => Vec::new(),
        };
        let settings = drawn_in(asking_apart(settings), ways, [Vec::new(), changed]);
        let during: &[Do] = &[Down(HERE), Wait, ToB, Wait, Up(HERE)];
        let waited: &[Do] = &[Down(HERE), Wait, ToB, Done, Wait, Up(HERE)];
        for (at_work, all) in [(false, during), (true, waited)] {
            let mut desk = match at_work {
                true => while_one_is_worked_on(&settings, KeyPlatform::current(), library),
                false => Desk::new(&settings, KeyPlatform::current(), library),
            };
            desk.profile(ways[0]);
            desk.did();
            all.iter().for_each(|one| does(&mut desk, *one));
            let app = desk.shared.app();
            let cut = app
                .did
                .iter()
                .any(|what| what.starts_with("start_instruction"));
            let last = app.ended.last().cloned().expect("an end");
            let began = if at_work { None } else { ways[0] };
            let end = last.0.clone();
            let snapshot = ends_by(&app.settings, last, [began, None], false);
            if cut || snapshot.post_process || snapshot.instruction_key {
                let to = &snapshot.end.id;
                wrong.push(format!(
                    "changed {drawn}, waited {at_work}: cut {cut}, {end:?} as {to}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Return ends a dictation [`HERE`] holds otherwise than any other, and another hold
/// shortcut of B has the lower state. After a start that waited the recording is in A's
/// workflow while its key is down, and Return ends it as B's lowest state says: that is how
/// it is, not how it is meant.
#[test]
fn return_ends_as_the_key_held_says_but_after_a_start_that_waited() {
    if KeyPlatform::current() == KeyPlatform::Linux {
        return;
    }
    let mut wrong = Vec::new();
    for asks in [false, true] {
        let b = returns(and_holds(on(ELSEWHERE, NO), false), false);
        let settings = profiles(returns(on(HERE, NO), !asks), b);
        let library = settings.keyboard_implementation;
        let platform = KeyPlatform::current();
        let made = &app::workflow_for(rules(), &keys_of(&settings, None), platform, library).made;
        let exits = || made.workflow.exits.iter();
        let is = |exit: &Exit, on: On, key: &str| {
            let ends = matches!(made.origins.get(&exit.id), Some(Origin::Ends(_)));
            ends && exit.on == on && exit.keys.as_deref() == Some(key)
        };
        let holds: Vec<_> = exits().filter(|exit| is(exit, On::Release, HERE)).collect();
        let mut edits = Vec::new();
        for exit in exits().filter(|exit| is(exit, On::Press, RETURN)) {
            let held = holds.iter().any(|hold| hold.from == exit.from);
            let model = match exit
                .steps
                .iter()
                .any(|step| step.action == Action::PostProcessWithInstruction)
            {
                true => Action::PostProcessWithInstruction,
                false => Action::PostProcess,
            };
            let model = (held == asks).then_some(model);
            let first = [Action::StopRecording, Action::Recognize];
            let does = first
                .into_iter()
                .chain(model)
                .chain([Action::History, Action::Insert]);
            edits.push(Edit::AddExit {
                from: Target::Circle(exit.from),
                on: On::Press,
                keys: Some(RETURN.to_string()),
                ms: None,
                to: Target::Circle(exit.to),
                steps: does.map(WorkflowStep::of).collect(),
                like: None,
            });
        }
        for exit in exits().filter(|exit| is(exit, On::Press, RETURN)) {
            edits.push(Edit::RemoveExit {
                exit: exit.id.clone(),
            });
        }
        let settings = drawn_in(settings, [Some(WORK), None], [Vec::new(), edits]);
        for comes in [Comes::During, Comes::Waiting] {
            let found = played(&settings, Begun::Held, comes, End::Press(RETURN));
            let of_another = comes == Comes::Waiting;
            let to = if asks != of_another {
                To::ModelOfB
            } else {
                To::Nobody
            };
            if found != to {
                wrong.push(format!("{comes:?}: {found:?}, not {to:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
