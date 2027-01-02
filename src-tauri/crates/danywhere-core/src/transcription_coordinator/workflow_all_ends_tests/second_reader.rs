//! Cases of a second reader: in the profile in front one key ends the dictation and the
//! spoken instruction as two ends of their own, and only one of them asks a language
//! model. Whichever workflow the run was in, the end is the one of the state the recording
//! is in, whatever numbers the two have.

use super::*;

/// Which of the ends of a key ask a language model: out of the dictation, out of the
/// instruction; `None` where the key ends nothing there.
type AskIn = [Option<bool>; 2];

/// How a person gives the ends of a key what they ask.
#[derive(Debug, Clone, Copy, PartialEq)]
enum How {
    /// Nothing of it is changed.
    No,
    /// Each box drawn anew, those of the instruction first where `turned`, and `later`
    /// boxes of another key before them, which move the numbers.
    Anew { turned: bool, later: usize },
    /// The actions of the boxes that are there are changed.
    Changed,
}

/// The ends at `on` of `key` in `layer` drawn anew , that ask as `asks` says.
fn by_state(
    settings: &AppSettings,
    layer: Option<&str>,
    (on, key): &(On, &str),
    asks: AskIn,
    how: How,
) -> Vec<Edit> {
    let (turned, later) = match how {
        How::No => return Vec::new(),
        How::Anew { turned, later } => (turned, later),
        How::Changed => (false, 0),
    };
    let (platform, library) = (KeyPlatform::current(), settings.keyboard_implementation);
    let made = &app::workflow_for(rules(), &keys_of(settings, layer), platform, library).made;
    let is_end = |exit: &&Exit| {
        let ends = matches!(made.origins.get(&exit.id), Some(Origin::Ends(_)));
        ends && exit.on == *on && exit.keys.as_deref() == Some(key)
    };
    let has = |exit: &Exit, action: Action| exit.steps.iter().any(|step| step.action == action);
    let spoken = |exit: &Exit| has(exit, Action::PostProcessWithInstruction);
    let mut ends: Vec<_> = made.workflow.exits.iter().filter(is_end).collect();
    assert!(
        ends.iter().any(|exit| spoken(exit)),
        "one of the instruction"
    );
    assert!(
        ends.iter().any(|exit| !spoken(exit)),
        "one of the dictation"
    );
    ends.sort_by_key(|exit| spoken(exit) != turned);
    let does = |exit: &Exit, asks: bool| -> Vec<WorkflowStep> {
        let model = match spoken(exit) {
            true => Action::PostProcessWithInstruction,
            false => Action::PostProcess,
        };
        let does = [
            Some(Action::StopRecording),
            Some(Action::Recognize),
            asks.then_some(model),
            Some(Action::History),
            Some(Action::Insert),
        ];
        does.into_iter().flatten().map(WorkflowStep::of).collect()
    };
    if how == How::Changed {
        let changed = ends.iter().map(|exit| Edit::SetSteps {
            exit: exit.id.clone(),
            steps: does(
                exit,
                asks[usize::from(spoken(exit))].expect("it ends there"),
            ),
        });
        return changed.collect();
    }
    let drawn = |exit: &Exit, keys: &str, asks: bool| Edit::AddExit {
        from: Target::Circle(exit.from),
        on: if keys == *key { on.clone() } else { On::Press },
        keys: Some(keys.to_string()),
        ms: None,
        to: Target::Circle(exit.to),
        steps: does(exit, asks),
        like: None,
    };
    let moves = ["ctrl+f5", "ctrl+f6", "ctrl+f7"];
    let moved = moves[..later]
        .iter()
        .map(|keys| drawn(ends[0], keys, false));
    let own = ends.iter().filter_map(|exit| {
        let asks = asks[usize::from(spoken(exit))]?;
        Some(drawn(exit, key, asks))
    });
    let gone = ends.iter().map(|exit| Edit::RemoveExit {
        exit: exit.id.clone(),
    });
    moved.chain(own).chain(gone).collect()
}

/// What a recording ended as: in which workflow the run took the end, and whether its text
/// goes to a language model of the profile in front.
#[derive(Debug, PartialEq)]
struct Ended {
    in_a: bool,
    asks: bool,
    /// The end it is in the profile in front, as History names it.
    by: String,
}

/// A recording begun in A with [`HERE`], `held` all along or tapped, that goes on to a
/// spoken instruction where `spoken`, and ends by `end` with B in front.
fn ended(settings: &AppSettings, held: bool, comes: Comes, spoken: bool, end: End) -> Ended {
    let (platform, library) = (KeyPlatform::current(), settings.keyboard_implementation);
    let (a, b) = (Some(WORK), None);
    let mut desk = match comes {
        Comes::Waiting => while_one_is_worked_on(settings, platform, library),
        _ => Desk::new(settings, platform, library),
    };
    desk.profile(a);
    desk.press(HERE);
    if !held {
        desk.release(HERE);
    }
    desk.until(desk.now + 2 * HOLD_MS);
    if matches!(comes, Comes::During | Comes::Waiting) {
        desk.profile(b);
    }
    if comes == Comes::Waiting {
        desk.finish();
        desk.until(desk.now + 2 * HOLD_MS);
    }
    assert!(desk.records(), "it began");
    if spoken {
        // The keys of the profile in front apply, whatever is held.
        let front = if comes == Comes::Unheard { a } else { b };
        desk.tap(&values(settings, front).instruction_keys[0].shortcut);
        desk.until(desk.now + 2 * HOLD_MS);
    }
    if comes == Comes::Unheard {
        let mut app = desk.shared.app();
        app.front = b.map(str::to_string);
        app.follow_keys();
    }
    let before = desk.shared.app().ended.len();
    match end {
        End::LetGo => desk.release(HERE),
        End::Press(key) => desk.press(key),
        _ => unreachable!("only a key"),
    }
    assert!(
        !desk.records(),
        "{held}, {comes:?}, {spoken}, {end:?}: it runs on"
    );
    let app = desk.shared.app();
    assert_eq!(app.ended.len(), before + 1, "once");
    let last = app.ended.last().cloned().expect("an end");
    let in_a = (last.1.as_ref()).is_some_and(|(ran, _)| ran.layer == WORK);
    let began = if comes == Comes::Waiting { b } else { a };
    let snapshot = ends_by(&app.settings, last, [began, b], spoken);
    let snapshot = match spoken {
        true => snapshot.with_spoken_instruction(false),
        false => snapshot,
    };
    assert_eq!(snapshot.profile_id, DEFAULT_PROFILE_ID, "the one in front");
    Ended {
        in_a,
        asks: snapshot.post_process,
        by: snapshot.end.id,
    }
}

/// Every way `key` can end a recording in B, drawn there to ask as `there` says, while A
/// has the same key and asks the opposite: what goes wrong, and how many ended in A's
/// workflow.
fn wrong_ends(key: &(On, &'static str), end: End, there: AskIn, press: bool) -> (Vec<String>, u32) {
    let here = own_ids(returns(on(HERE, [!press, true]), true));
    let there_has = returns(on(HERE, [press, false]), false);
    let (mut wrong, mut in_a) = (Vec::new(), 0);
    let anew = [false, true].map(|turned| (0..=3).map(move |later| How::Anew { turned, later }));
    let changed = there.iter().all(Option::is_some).then_some(How::Changed);
    let drawn = anew.into_iter().flatten().chain(changed);
    let first = How::Anew {
        turned: false,
        later: 0,
    };
    for (a_drawn, b_drawn) in drawn.flat_map(|b| [How::No, first, How::Changed].map(|a| (a, b))) {
        let settings = profiles(here, there_has);
        let ways = [Some(WORK), None];
        let of_b = by_state(&settings, None, key, there, b_drawn);
        let opposite = there.map(|asks| Some(!asks.unwrap_or(press)));
        let of_a = by_state(&settings, ways[0], key, opposite, a_drawn);
        let settings = drawn_in(settings, ways, [of_a, of_b]);
        for (held, comes) in [
            (true, Comes::Waiting),
            (true, Comes::During),
            (true, Comes::Unheard),
            (false, Comes::During),
            (false, Comes::Unheard),
        ] {
            for spoken in [false, true] {
                // Where it ends nothing in front, the recording runs on.
                let Some(asks) = there[usize::from(spoken)] else {
                    continue;
                };
                // Linux registers no instruction shortcut during a recording.
                let unheard = spoken && !is_heard(End::Instruction(INSTRUCT_HERE));
                if unheard || (!held && end == End::LetGo) {
                    continue;
                }
                let found = ended(&settings, held, comes, spoken, end);
                in_a += u32::from(found.in_a);
                if found.asks != asks {
                    wrong.push(format!(
                        "A {a_drawn:?}, B {b_drawn:?}, held {held}, {comes:?}, in the instruction \
                         {spoken}: {found:?}, not {asks}"
                    ));
                }
            }
        }
    }
    (wrong, in_a)
}

fn all_right(key: &(On, &'static str), end: End, there: AskIn, press: bool) {
    if !is_heard(end) {
        return;
    }
    let (wrong, in_a) = wrong_ends(key, end, there, press);
    assert!(in_a > 0, "none ended in the other workflow");
    let all = wrong.len();
    assert!(
        wrong.is_empty(),
        "{all} wrong, {in_a} in A:\n{}",
        wrong.join("\n")
    );
}

const BY_RETURN: (On, &str) = (On::Press, RETURN);
const BY_LETTING_GO: (On, &str) = (On::Release, HERE);

#[test]
fn return_asks_only_in_the_instruction_in_front() {
    all_right(
        &BY_RETURN,
        End::Press(RETURN),
        [Some(false), Some(true)],
        false,
    );
}

#[test]
fn return_asks_only_in_the_dictation_in_front() {
    all_right(
        &BY_RETURN,
        End::Press(RETURN),
        [Some(true), Some(false)],
        false,
    );
}

#[test]
fn letting_go_asks_only_in_the_instruction_in_front() {
    all_right(&BY_LETTING_GO, End::LetGo, [Some(false), Some(true)], false);
}

#[test]
fn letting_go_asks_only_in_the_dictation_in_front() {
    all_right(&BY_LETTING_GO, End::LetGo, [Some(true), Some(false)], false);
}

/// The key ends only the instruction in front: a dictation runs on
/// (`a_dictation_runs_on_where_return_ends_only_the_instruction_in_front`).
#[test]
fn return_ends_only_the_instruction_in_front() {
    all_right(&BY_RETURN, End::Press(RETURN), [None, Some(true)], false);
}

/// The profile in front with each end of [`RETURN`] drawn anew: it asks a language model
/// where `asks` says so of the keys down in its circle, whose release that waits for, and of
/// whether an instruction is spoken there, and is gone where that says nothing.
pub(super) fn with_returns(
    settings: AppSettings,
    asks: impl Fn(&[&str], bool) -> Option<bool>,
) -> AppSettings {
    let (platform, library) = (KeyPlatform::current(), settings.keyboard_implementation);
    let made = &app::workflow_for(rules(), &keys_of(&settings, None), platform, library).made;
    let exits = || made.workflow.exits.iter();
    let ends = exits().filter(|exit| {
        let ends = matches!(made.origins.get(&exit.id), Some(Origin::Ends(_)));
        ends && exit.on == On::Press && exit.keys.as_deref() == Some(RETURN)
    });
    let (mut drawn, mut gone) = (Vec::new(), Vec::new());
    for exit in ends {
        let goes_up = exits().filter(|one| one.from == exit.from && one.on == On::Release);
        let down: Vec<_> = goes_up.filter_map(|one| one.keys.as_deref()).collect();
        let mut steps = exit.steps.iter();
        let spoken = steps.any(|step| step.action == Action::PostProcessWithInstruction);
        let model = match spoken {
            true => Action::PostProcessWithInstruction,
            false => Action::PostProcess,
        };
        if let Some(asks) = asks(&down, spoken) {
            let first = [Action::StopRecording, Action::Recognize];
            let does = first.into_iter().chain(asks.then_some(model));
            let does = does.chain([Action::History, Action::Insert]);
            drawn.push(Edit::AddExit {
                from: Target::Circle(exit.from),
                on: On::Press,
                keys: Some(RETURN.to_string()),
                ms: None,
                to: Target::Circle(exit.to),
                steps: does.map(WorkflowStep::of).collect(),
                like: None,
            });
        }
        gone.push(Edit::RemoveExit {
            exit: exit.id.clone(),
        });
    }
    drawn.append(&mut gone);
    drawn_in(settings, [Some(WORK), None], [Vec::new(), drawn])
}

/// Return ends a recording in B otherwise while B's key is down than while none is, and A's
/// key that began it means nothing in B. So none of B's keys is down, whether A's is or not,
/// and what counts is the end of B's state without one: no language model is asked that it
/// doesn't name, and none is left out.
fn ends_as_with_no_key_down(ways: &[(bool, Comes, bool)]) {
    if KeyPlatform::current() == KeyPlatform::Linux {
        return;
    }
    let (mut wrong, mut all) = (Vec::new(), 0);
    for asks in [false, true] {
        let there = returns(on(ELSEWHERE, NO), false);
        let settings = profiles(returns(on(HERE, NO), !asks), there);
        let states = std::cell::RefCell::new(Vec::new());
        let settings = with_returns(settings, |down, spoken| {
            let none = down.is_empty();
            states.borrow_mut().push((spoken, none));
            Some(none == asks)
        });
        for state in [(false, false), (false, true), (true, false), (true, true)] {
            assert!(states.borrow().contains(&state), "{state:?}: no such end");
        }
        for (held, comes, spoken) in ways {
            all += 1;
            let found = ended(&settings, *held, *comes, *spoken, End::Press(RETURN));
            if found.asks != asks {
                let of = if found.in_a { "A" } else { "B" };
                wrong.push(format!(
                    "held {held}, {comes:?}, in the instruction {spoken}: as {}, taken in {of}'s \
                     workflow, which asks {}; B's state with no key down asks {asks}",
                    found.by, found.asks
                ));
            }
        }
    }
    let no = wrong.len();
    assert!(wrong.is_empty(), "{no} of {all}:\n{}", wrong.join("\n"));
}

#[test]
fn return_ends_as_the_state_in_front_says_which_doesn_t_know_the_key_held() {
    ends_as_with_no_key_down(&[
        (true, Comes::During, false),
        (true, Comes::During, true),
        (true, Comes::Waiting, false),
        (true, Comes::Waiting, true),
        (false, Comes::During, false),
        (false, Comes::Waiting, false),
    ]);
}

/// The same where the run hears of B only after the end.
#[test]
fn return_ends_as_the_state_in_front_says_where_the_run_hears_later() {
    ends_as_with_no_key_down(&[
        (true, Comes::Unheard, false),
        (true, Comes::Unheard, true),
        (false, Comes::Unheard, false),
        (false, Comes::Unheard, true),
    ]);
}
