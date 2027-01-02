//! Another profile comes to the front around the moment a key goes up that holds the
//! recording, or while it is down: the end is that of this key there, and as long as it
//! is down nothing says that no key ends the recording.

use super::*;
use Do::*;

#[derive(Debug, Clone, Copy)]
enum Do {
    Down(&'static str),
    Up(&'static str),
    /// Up, and what its release waits for is still to come.
    UpJustNow(&'static str),
    Tap(&'static str),
    Wait,
    Short,
    ToA,
    ToB,
    Escape,
    Toggle,
    Done,
}

fn does(desk: &mut Desk, one: Do) {
    match one {
        Down(key) => desk.press(key),
        Up(key) => desk.release(key),
        UpJustNow(key) => desk.release_after(5, key),
        Tap(key) => desk.tap(key),
        Wait => desk.until(desk.now + 2 * HOLD_MS),
        Short => desk.until(desk.now + 20),
        ToA => desk.profile(Some(WORK)),
        ToB => desk.profile(None),
        Escape => desk.escape(),
        Toggle => desk.commanded(TOGGLE),
        Done => desk.finish(),
    }
}

const fn only_starts(has: Has) -> Has {
    Has {
        no_hold: true,
        ..has
    }
}

/// Plays `steps` from A in front: whether it records after each, how often it ended and
/// what of it was asked.
fn plays(a: Has, b: Has, at_work: bool, steps: &[Do]) -> (Vec<(bool, usize)>, String, Desk) {
    plays_in(profiles(a, b), at_work, steps)
}

fn plays_in(
    settings: AppSettings,
    at_work: bool,
    steps: &[Do],
) -> (Vec<(bool, usize)>, String, Desk) {
    let (platform, library) = (KeyPlatform::current(), settings.keyboard_implementation);
    let mut desk = match at_work {
        true => while_one_is_worked_on(&settings, platform, library),
        false => Desk::new(&settings, platform, library),
    };
    desk.profile(Some(WORK));
    desk.did();
    let before = desk.shared.app().ended.len();
    let mut after = Vec::new();
    let mut front = Some(WORK);
    for one in steps {
        does(&mut desk, *one);
        match one {
            ToA => front = Some(WORK),
            ToB => front = None,
            _ => {}
        }
        let ended = desk.shared.app().ended.len() - before;
        after.push((desk.records(), ended));
    }
    let did = desk.shared.app().did.clone();
    let spoken = did.iter().any(|did| did.starts_with("start_instruction"));
    let last = desk.shared.app().ended.last().cloned();
    let came = after.last().is_some_and(|(_, ended)| *ended > 0);
    let to = last.filter(|_| came).map(|last| {
        let end = last.0.clone();
        let through = last.1.as_ref().map(|(one, _)| one.layer.clone());
        let snapshot = ends_by(&settings, last, [Some(WORK), front], spoken);
        let snapshot = match spoken {
            true => snapshot.with_spoken_instruction(false),
            false => snapshot,
        };
        let asks = snapshot.post_process;
        let of = snapshot.settings.post_process_provider_id.clone();
        format!(
            "ended as {end:?} in {through:?}; end {}, asks {asks} ({of}), spoken {spoken}",
            snapshot.end.id
        )
    });
    (after, format!("{}; {did:?}", to.unwrap_or_default()), desk)
}

/// The key goes up, and while its release still waits for a bounce B comes to the front: the
/// end is that of the key in B, which B's first hold shortcut isn't.
#[test]
fn a_key_let_go_of_ends_as_that_key_in_a_profile_that_comes_right_after() {
    let mut found = Vec::new();
    for (asks, as_return) in [(false, false), (true, false), (false, true), (true, true)] {
        let b = and_holds(on(ELSEWHERE, [!asks, !asks]), asks);
        let (a, b) = (returns(on(HERE, [!asks, !asks]), !asks), returns(b, !asks));
        let a = if as_return {
            drawn(a, Drawn::LetGoAsReturn)
        } else {
            a
        };
        for (name, steps) in [
            ("before", &[Down(HERE), Wait, ToB, Wait, Up(HERE), Wait][..]),
            (
                "right after",
                &[Down(HERE), Wait, UpJustNow(HERE), ToB, Wait],
            ),
            (
                "20 ms after",
                &[Down(HERE), Wait, UpJustNow(HERE), Short, ToB, Wait],
            ),
        ] {
            let (after, what, _) = plays(a, b, false, steps);
            let asked = what.contains("asks true");
            let in_a = what.contains(&format!("in Some({WORK:?})"));
            assert_eq!(in_a, name != "before", "{name}: {after:?} {what}");
            if after.last() != Some(&(false, 1)) || asked != asks {
                found.push(format!(
                    "{name}, B's key asks {asks}, A's as Return {as_return}: {after:?} {what}"
                ));
            }
        }
    }
    assert!(found.is_empty(), "{}:\n{}", found.len(), found.join("\n"));
}

/// Every way ends once, by its last step but what waits, and the next dictation begins.
#[test]
fn every_way_there_and_back_ends_once_and_the_next_dictation_begins() {
    let ways: &[(&str, bool, &[Do])] = &[
        (
            "B's instruction tapped, let go",
            false,
            &[
                Down(HERE),
                Wait,
                ToB,
                Tap(INSTRUCT_ELSEWHERE),
                Wait,
                Up(HERE),
                Wait,
            ],
        ),
        (
            "B's instruction tapped, back in A, let go",
            false,
            &[
                Down(HERE),
                Wait,
                ToB,
                Tap(INSTRUCT_ELSEWHERE),
                Wait,
                ToA,
                Wait,
                Up(HERE),
                Wait,
            ],
        ),
        (
            "B's instruction, A, B, let go",
            false,
            &[
                Down(HERE),
                Wait,
                ToB,
                Tap(INSTRUCT_ELSEWHERE),
                Wait,
                ToA,
                Wait,
                ToB,
                Wait,
                Up(HERE),
                Wait,
            ],
        ),
        (
            "B's instruction held, A's key up, then that",
            false,
            &[
                Down(HERE),
                Wait,
                ToB,
                Down(INSTRUCT_ELSEWHERE),
                Wait,
                Up(HERE),
                Wait,
                Up(INSTRUCT_ELSEWHERE),
                Wait,
            ],
        ),
        (
            "B's instruction held, A, A's key up, then that",
            false,
            &[
                Down(HERE),
                Wait,
                ToB,
                Down(INSTRUCT_ELSEWHERE),
                Wait,
                ToA,
                Up(HERE),
                Wait,
                Up(INSTRUCT_ELSEWHERE),
                Wait,
            ],
        ),
        (
            "both of A down, one up in B, the other in A",
            false,
            &[
                Down(HERE),
                Wait,
                Down(INSTRUCT_HERE),
                Wait,
                ToB,
                Up(HERE),
                Wait,
                ToA,
                Up(INSTRUCT_HERE),
                Wait,
            ],
        ),
        (
            "both of A down, the instruction up in B, the other in B",
            false,
            &[
                Down(HERE),
                Wait,
                Down(INSTRUCT_HERE),
                Wait,
                ToB,
                Up(INSTRUCT_HERE),
                Wait,
                Up(HERE),
                Wait,
            ],
        ),
        (
            "both of A down, the instruction up in B, the other in A",
            false,
            &[
                Down(HERE),
                Wait,
                Down(INSTRUCT_HERE),
                Wait,
                ToB,
                Up(INSTRUCT_HERE),
                Wait,
                ToA,
                Up(HERE),
                Wait,
            ],
        ),
        (
            "there and back, let go",
            false,
            &[Down(HERE), Wait, ToB, Wait, ToA, Wait, Up(HERE), Wait],
        ),
        (
            "there and back and there, let go",
            false,
            &[
                Down(HERE),
                Wait,
                ToB,
                Wait,
                ToA,
                Wait,
                ToB,
                Wait,
                Up(HERE),
                Wait,
            ],
        ),
        (
            "the command while held in B, let go",
            false,
            &[Down(HERE), Wait, ToB, Wait, Toggle, Wait, Up(HERE), Wait],
        ),
        (
            "waits, B, begins, let go",
            true,
            &[Down(HERE), Wait, ToB, Wait, Done, Wait, Up(HERE), Wait],
        ),
        (
            "waits, B, A, begins, B, let go",
            true,
            &[
                Down(HERE),
                Wait,
                ToB,
                Wait,
                ToA,
                Done,
                Wait,
                ToB,
                Wait,
                Up(HERE),
                Wait,
            ],
        ),
        (
            "waits, begins, B, B's instruction, let go",
            true,
            &[
                Down(HERE),
                Wait,
                Done,
                Wait,
                ToB,
                Tap(INSTRUCT_ELSEWHERE),
                Wait,
                Up(HERE),
                Wait,
            ],
        ),
    ];
    let mut found = Vec::new();
    for (b_name, b) in [
        ("raw", on(ELSEWHERE, NO)),
        ("never", never(on(ELSEWHERE, YES))),
        ("same keys", on(HERE, NO)),
    ] {
        for (name, at_work, steps) in ways {
            if b.key == HERE && steps.iter().any(|one| format!("{one:?}").contains("f12")) {
                continue;
            }
            let (after, what, mut desk) = plays(on(HERE, [true, true]), b, *at_work, steps);
            let line = format!("B {b_name}, {name}: {after:?} {what}");
            let mut wrong = after.last() != Some(&(false, 1));
            desk.finish();
            desk.until(desk.now + 2 * HOLD_MS);
            let front = steps.iter().rev().find_map(|one| match one {
                ToA => Some(HERE),
                ToB => Some(b.key),
                _ => None,
            });
            let key = front.unwrap_or(HERE);
            desk.tap(key);
            desk.until(desk.now + 2 * HOLD_MS);
            let began = desk.records();
            desk.tap(key);
            desk.until(desk.now + 2 * HOLD_MS);
            wrong |= !began || desk.records();
            if wrong {
                found.push(format!(
                    "{line}; next began {began}, runs on {}",
                    desk.records()
                ));
            }
        }
    }
    assert!(found.is_empty(), "{}:\n{}", found.len(), found.join("\n"));
}

/// Cancelled in B while A's key is down, its release does nothing, and the next one begins.
#[test]
fn cancelled_while_a_key_of_another_profile_holds_it_its_release_does_nothing() {
    let mut found = Vec::new();
    for b in [on(ELSEWHERE, NO), on(HERE, NO), only_starts(on(HERE, NO))] {
        for back in [false, true] {
            let mut steps = vec![Down(HERE), Wait, ToB, Wait, Escape, Wait, Up(HERE), Wait];
            if back {
                steps.push(ToA);
            }
            let key = if back { HERE } else { b.key };
            steps.extend([Tap(key), Wait]);
            let (after, what, _) = plays(on(HERE, NO), b, false, &steps);
            if after[4] != (false, 0) || after[7] != (false, 0) || after.last() != Some(&(true, 0))
            {
                found.push(format!("B {b:?}, back {back}: {after:?} {what}"));
            }
        }
    }
    assert!(found.is_empty(), "{}:\n{}", found.len(), found.join("\n"));
}

/// Two profiles with the same keys: two combinations that each start and hold, of which the
/// first asks a language model where the second, [`HERE`], doesn't, or the other way round.
fn the_same_two(asks: bool) -> AppSettings {
    let set = |values: &mut ProfileValues| {
        and_holds(on(ELSEWHERE, [!asks, !asks]), asks).set(values);
        values.start_keys.truncate(1);
        let mut start = values.start_keys[0].clone();
        (start.id, start.shortcut) = ("another".to_string(), HERE.to_string());
        values.start_keys.push(start);
    };
    asking_apart(two_profiles(KeyboardImplementation::HandyKeys, set, set))
}

/// [`HERE`] is held and let go of: it ends as that key whether the other profile comes before
/// its release, while that still waits for a bounce, or never.
#[test]
fn the_second_of_two_keys_ends_as_itself_in_a_profile_with_the_same_two() {
    let mut found = Vec::new();
    for asks in [false, true] {
        for (name, steps) in [
            ("never", &[Down(HERE), Wait, Up(HERE), Wait][..]),
            ("before", &[Down(HERE), Wait, ToB, Wait, Up(HERE), Wait]),
            (
                "right after",
                &[Down(HERE), Wait, UpJustNow(HERE), ToB, Wait],
            ),
            (
                "20 ms after",
                &[Down(HERE), Wait, UpJustNow(HERE), Short, ToB, Wait],
            ),
        ] {
            let (after, what, _) = plays_in(the_same_two(asks), false, steps);
            let asked = what.contains("asks true");
            if name != "never" && name != "before" {
                assert_eq!(after[2], (true, 0), "the release still waits: {after:?}");
            }
            if after.last() != Some(&(false, 1)) || asked != asks {
                found.push(format!("{name}, the key asks {asks}: {after:?} {what}"));
            }
        }
    }
    assert!(found.is_empty(), "{}:\n{}", found.len(), found.join("\n"));
}

/// Whether the recording counts as locked while A's key still holds it.
#[test]
fn a_recording_a_key_of_another_profile_holds_is_not_locked() {
    let mut found = Vec::new();
    for (name, steps) in [
        ("there", &[Down(HERE), Wait, ToB, Wait][..]),
        (
            "there, an instruction tapped",
            &[Down(HERE), Wait, ToB, Tap(INSTRUCT_ELSEWHERE), Wait],
        ),
    ] {
        let (_, what, desk) = plays(on(HERE, NO), on(ELSEWHERE, NO), false, steps);
        if desk.phase().locked() {
            found.push(format!("{name}: {:?} {what}", desk.phase()));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// B only holds, on another key, and asks a language model: while A's key is down, whose
/// release ends the recording, no "Insert" is offered as if no key did.
#[test]
fn no_insert_is_offered_while_a_key_of_another_profile_holds_it() {
    // Each of its own making: a profile is made from the defaults, here B.
    let factory = std::cell::OnceCell::new();
    let a = |values: &mut ProfileValues| {
        let made: &ProfileValues = factory.get().expect("the defaults come first");
        values.start_keys = made.start_keys.clone();
        values.end_keys = made.end_keys.clone();
        values.instruction_keys = made.instruction_keys.clone();
        on(HERE, NO).set(values);
    };
    let b = |values: &mut ProfileValues| {
        factory.get_or_init(|| values.clone());
        on(ELSEWHERE, YES).set(values);
        values.start_keys.clear();
        values.end_keys.clear();
        values.instruction_keys.clear();
    };
    let settings = asking_apart(two_profiles(KeyboardImplementation::HandyKeys, b, a));
    let steps = [Down(HERE), Wait, ToB, Wait];
    let (after, _, mut desk) = plays_in(settings.clone(), false, &steps);
    let offer = desk.offer();
    desk.release(HERE);
    desk.until(desk.now + 2 * HOLD_MS);
    assert!(!desk.records(), "letting go ends it: {after:?}");
    let (_, what, _) = plays_in(
        settings,
        false,
        &[Down(HERE), Wait, ToB, Wait, Up(HERE), Wait],
    );
    assert_eq!(offer, None, "offered, though letting go: {what}");
}
