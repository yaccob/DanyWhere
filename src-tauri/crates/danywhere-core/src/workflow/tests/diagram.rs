//! The workflow unfolded by the keys down, as the page draws it.

use super::super::diagram::{diagram, WorkflowDiagram, WorkflowMoves, WorkflowTransition};
use super::super::*;
use super::{ending, exit};

/// A transition as one line: `<from> <on> <keys> -> <to or rest>: <steps>`,
/// each state as its circle and keys down.
fn lines(diagram: &WorkflowDiagram) -> Vec<String> {
    let state = |at: Option<u32>| match at {
        None => "rest".to_string(),
        Some(at) => {
            let state = &diagram.states[at as usize];
            format!("{}[{}]", state.circle, state.held.join(" "))
        }
    };
    diagram
        .transitions
        .iter()
        .map(|transition: &WorkflowTransition| {
            let on = match transition.on {
                WorkflowMoves::Press => "press",
                WorkflowMoves::Release => "release",
                WorkflowMoves::Time => "time",
            };
            let steps: Vec<&str> = transition
                .steps
                .iter()
                .map(|step| step.action.as_str())
                .collect();
            format!(
                "{} {on} {} -> {}: {}",
                state(Some(transition.from)),
                transition.keys,
                state(transition.to),
                steps.join(" · ")
            )
        })
        .collect()
}

fn sorted(mut lines: Vec<String>) -> Vec<String> {
    lines.sort();
    lines
}

/// Space starts a recording that runs while it is held; ↩ ends it, Space's
/// release discards it before the hold time and ends it after.
fn hold_space() -> Workflow {
    hold_space_for(300)
}

/// [`hold_space`] with a hold time of `hold_ms`.
fn hold_space_for(hold_ms: u64) -> Workflow {
    let mut workflow = Workflow::new(hold_ms);
    workflow.exits = vec![
        exit(
            "start",
            0,
            On::Press,
            Some("space"),
            1,
            vec![Step::of(Action::StartRecording)],
        ),
        exit("again", 1, On::Press, Some("space"), 1, vec![]),
        exit("end", 1, On::Press, Some("return"), 0, ending()),
        exit("short", 1, On::Release, Some("space"), 0, {
            vec![Step::of(Action::DiscardRecording)]
        }),
        exit("long", 1, On::Time, Some("space"), 2, vec![]),
        exit("done", 2, On::Release, Some("space"), 0, ending()),
        exit("end_held", 2, On::Press, Some("return"), 0, ending()),
        exit(
            "toggle",
            0,
            On::Command,
            Some(TOGGLE),
            1,
            vec![Step::of(Action::StartRecording)],
        ),
    ];
    workflow
}

#[test]
fn a_workflow_unfolds_by_the_keys_down_and_ends_at_rest() {
    let diagram = diagram(&hold_space());
    assert_eq!(diagram.states[0].circle, REST);
    assert!(diagram.states[0].held.is_empty());
    assert_eq!(
        sorted(lines(&diagram)),
        sorted(vec![
            "0[] press space -> 1[space]: start_recording".to_string(),
            "1[space] press return -> rest: stop_recording · recognize · history · insert"
                .to_string(),
            "1[space] release space -> rest: discard_recording".to_string(),
            "1[space] time space -> 2[space]: ".to_string(),
            "2[space] release space -> rest: stop_recording · recognize · history · insert"
                .to_string(),
            "2[space] press return -> rest: stop_recording · recognize · history · insert"
                .to_string(),
        ])
    );
}

/// The shortest hold time the settings offer (100 ms) is drawn as a longer
/// one: a tap and a key pressed while it runs are ways out as well.
#[test]
fn the_shortest_hold_time_is_drawn_as_a_longer_one() {
    for hold_ms in [100, 101, 102] {
        assert_eq!(
            sorted(lines(&diagram(&hold_space_for(hold_ms)))),
            sorted(lines(&diagram(&hold_space()))),
            "hold time {hold_ms} ms"
        );
    }
}

#[test]
fn a_press_that_does_nothing_and_a_command_from_outside_are_not_drawn() {
    let diagram = diagram(&hold_space());
    assert!(diagram
        .transitions
        .iter()
        .all(|transition| transition.exit.as_deref() != Some("again")
            && transition.exit.as_deref() != Some("toggle")));
}

#[test]
fn a_key_its_circle_waits_for_no_release_of_goes_up_all_the_same() {
    let mut workflow = Workflow::new(300);
    workflow.exits = vec![
        exit(
            "start",
            0,
            On::Press,
            Some("ctrl+space"),
            1,
            vec![Step::of(Action::StartRecording)],
        ),
        exit("end", 1, On::Press, Some("return"), 0, ending()),
    ];
    let diagram = diagram(&workflow);
    assert_eq!(
        sorted(lines(&diagram)),
        sorted(vec![
            "0[] press ctrl+space -> 1[ctrl+space]: start_recording".to_string(),
            "1[ctrl+space] press return -> rest: stop_recording · recognize · history · insert"
                .to_string(),
            "1[ctrl+space] release ctrl+space -> 1[]: ".to_string(),
            "1[] press return -> rest: stop_recording · recognize · history · insert".to_string(),
        ])
    );
    let up = diagram
        .transitions
        .iter()
        .find(|transition| transition.on == WorkflowMoves::Release)
        .unwrap();
    assert_eq!(up.exit, None);
}

#[test]
fn a_key_already_down_isn_t_pressed_again_whatever_its_modifiers() {
    let mut workflow = Workflow::new(300);
    workflow.exits = vec![
        exit(
            "start",
            0,
            On::Press,
            Some("ctrl+tab"),
            1,
            vec![Step::of(Action::StartRecording)],
        ),
        exit("tab", 1, On::Press, Some("tab"), 0, ending()),
        exit("up", 1, On::Release, Some("ctrl+tab"), 0, ending()),
    ];
    let diagram = diagram(&workflow);
    assert!(lines(&diagram)
        .iter()
        .all(|line| !line.contains("press tab")));
}

#[test]
fn the_user_s_keys_unfold_into_states_the_drawing_can_number() {
    let workflow = from_lists(
        &super::users_keys::users_keys(),
        300,
        crate::append_text::KeyPlatform::Macos,
        crate::settings::KeyboardImplementation::HandyKeys,
    )
    .workflow;
    let diagram = diagram(&workflow);
    let states = diagram.states.len() as u32;
    assert!(diagram
        .transitions
        .iter()
        .all(|transition| transition.from < states && transition.to.is_none_or(|to| to < states)));
    // Every state but rest is reached, and every state has a way out.
    for at in 1..states {
        assert!(diagram.transitions.iter().any(|t| t.to == Some(at)), "{at}");
    }
    for at in 0..states {
        assert!(diagram.transitions.iter().any(|t| t.from == at), "{at}");
    }
    // Every exit of a key is drawn somewhere, but the presses that do
    // nothing: the user's keys have no circle the run never reaches.
    let drawn_or_nothing = |exit: &Exit| {
        exit.on == On::Command
            || (exit.on == On::Press && exit.to == exit.from && exit.steps.is_empty())
            || diagram
                .transitions
                .iter()
                .any(|t| t.exit.as_deref() == Some(exit.id.as_str()))
    };
    let not_drawn: Vec<&Exit> = workflow
        .exits
        .iter()
        .filter(|exit| !drawn_or_nothing(exit))
        .collect();
    assert!(not_drawn.is_empty(), "{not_drawn:#?}");
}

// The drawing against the run: every drawn exit goes so in `run::step`, and
// every exit the run takes is drawn, but for what the rules at the top of
// `diagram.rs` leave out. The keys are played as a keyboard has them: a
// combination's modifiers are down while its main key is, a key pressed
// then reaches the run with them, and a modifier goes up alone only as an
// event of its own, which the run is asked about like any other.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use super::super::diagram::WorkflowStep;
use super::super::keys::same_key;
use super::super::run::{next_due, step, Event, Position, Ran};
use crate::key_combo::{Hotkey, Modifiers};

/// A key no workflow names, for "any other key".
const ANOTHER_KEY: &str = "f19";
/// The modifiers that may go up alone, by the names a release reports.
const MODIFIERS: [&str; 5] = ["ctrl", "shift", "option", "command", "fn"];
/// The drawing's limit of keys down at once (`diagram::MOST_HELD`).
const MOST_HELD: usize = 6;
/// The run's moments: far from zero, so a hold time can lie behind one.
const NOW_MS: u64 = 1_000_000;
/// Pairs of a drawn state and a run looked at, per workflow at most.
const MOST_PAIRS: usize = 400_000;

fn hotkey(combo: &str) -> Option<Hotkey> {
    combo.trim().parse::<Hotkey>().ok()
}

fn modifiers_of(combo: &str) -> Modifiers {
    hotkey(combo).map_or(Modifiers::empty(), |hotkey| hotkey.modifiers)
}

/// A run from rest, as the comparison plays it: its position, which of its
/// keys down went on to the app in front (the drawing follows them no
/// further), the modifiers that went up alone while their main key stays
/// down, and the moment of its last event.
#[derive(Clone, Debug)]
struct Played {
    position: Position,
    gone: Vec<bool>,
    up: Modifiers,
    now: u64,
}

impl Played {
    fn rest() -> Self {
        Self {
            position: Position::rest(),
            gone: Vec::new(),
            up: Modifiers::empty(),
            now: NOW_MS,
        }
    }

    /// What the drawing shows of it: the circle and the keys down it
    /// follows, by the names the workflow gives them, sorted.
    fn seen(&self) -> (u32, Vec<String>) {
        let mut held: Vec<String> = self.followed().map(|held| held.named.clone()).collect();
        held.sort();
        (self.position.circle, held)
    }

    fn followed(&self) -> impl Iterator<Item = &super::super::run::Held> {
        self.position
            .held
            .iter()
            .zip(&self.gone)
            .filter(|(_, gone)| !**gone)
            .map(|(held, _)| held)
    }

    /// The modifiers down: those of the keys down it follows, but the ones
    /// that went up alone.
    fn modifiers_down(&self) -> Modifiers {
        self.followed()
            .fold(Modifiers::empty(), |down, held| {
                down | modifiers_of(&held.keys)
            })
            .difference(self.up)
    }

    /// The modifiers down that may go up alone: those of a combination with
    /// a main key, but not one that is a key down of its own (⌥ right, Fn).
    fn modifiers_to_lift(&self) -> Modifiers {
        let (mut with_main, mut alone) = (Modifiers::empty(), Modifiers::empty());
        for held in self.followed() {
            match hotkey(&held.keys) {
                Some(hotkey) if hotkey.key.is_some() => with_main |= hotkey.modifiers,
                Some(hotkey) => alone |= hotkey.modifiers,
                None => {}
            }
        }
        let lift = with_main.difference(self.up);
        MODIFIERS
            .iter()
            .map(|name| modifiers_of(name))
            .filter(|kind| lift.intersects(*kind) && !alone.intersects(*kind))
            .fold(Modifiers::empty(), |all, kind| all | (lift & kind))
    }

    /// `combo` as the system reports its press now: with the modifiers down.
    fn reported(&self, combo: &str) -> String {
        match hotkey(combo) {
            Some(pressed) => Hotkey {
                modifiers: pressed.modifiers | self.modifiers_down(),
                key: pressed.key,
            }
            .to_handy_string_for(true),
            None => combo.trim().to_string(),
        }
    }

    /// The same run with its moments moved so that two runs that differ
    /// only in when their keys went down are one: the running hold times
    /// keep their order, and one that passed by now (in a circle that
    /// doesn't wait for it) stays passed. The workflow has one hold time.
    fn canonical(mut self, hold_ms: u64) -> Self {
        let mut running: Vec<usize> = (0..self.position.held.len())
            .filter(|at| !self.position.held[*at].passed)
            .collect();
        running.sort_by_key(|at| self.position.held[*at].since_ms);
        let count = running.len() as u64;
        for (rank, at) in running.into_iter().enumerate() {
            let held = &mut self.position.held[at];
            let overdue = held.since_ms + hold_ms <= self.now;
            // A hold time still running went down a moment ago, so that it
            // passes only once the run plays it, however short it is.
            held.since_ms = if overdue {
                NOW_MS - hold_ms - 100 + rank as u64
            } else {
                NOW_MS - count + rank as u64
            };
        }
        for held in self.position.held.iter_mut().filter(|held| held.passed) {
            held.since_ms = 0;
        }
        self.now = NOW_MS;
        self
    }

    fn key(&self) -> String {
        format!("{:?}|{:?}|{:?}", self.position, self.gone, self.up)
    }
}

/// An event of the comparison.
#[derive(Clone, Debug, PartialEq)]
enum Ev {
    /// A key goes down, reported with the modifiers down.
    Press(String),
    /// A key down goes up, as it was reported.
    Release(String),
    /// A modifier goes up alone while its main key stays down.
    ModifierUp(&'static str),
    /// The next hold time passes.
    Tick,
}

/// One `event` in `played`, as the run takes it.
fn play_one<'w>(workflow: &'w Workflow, played: &Played, event: &Ev) -> (Ran<'w>, Played) {
    let now = played.now + 1;
    let (ran, now, pressed) = match event {
        Ev::Press(combo) => {
            let reported = played.reported(combo);
            let ran = step(workflow, &played.position, Event::Press(&reported), now);
            (ran, now, true)
        }
        Ev::Release(combo) => (
            step(workflow, &played.position, Event::Release(combo), now),
            now,
            false,
        ),
        Ev::ModifierUp(name) => (
            step(workflow, &played.position, Event::Release(name), now),
            now,
            false,
        ),
        Ev::Tick => {
            let due = next_due(workflow, &played.position).unwrap_or(played.now);
            let at = due.max(played.now);
            (step(workflow, &played.position, Event::Tick, at), at, false)
        }
    };
    let old = &played.position.held;
    let was = |held: &super::super::run::Held| {
        old.iter()
            .position(|before| before.keys == held.keys && before.since_ms == held.since_ms)
    };
    let mut gone: Vec<bool> = ran
        .position
        .held
        .iter()
        .map(|held| was(held).is_some_and(|at| played.gone[at]))
        .collect();
    for exit in &ran.taken {
        if exit.on == On::Press && exit.keys.as_deref() == Some(OTHER_KEY) {
            for (at, held) in ran.position.held.iter().enumerate() {
                if was(held).is_none() {
                    gone[at] = true;
                }
            }
        }
        for step in &exit.steps {
            let Some(key) = step
                .key
                .as_deref()
                .filter(|key| step.action == Action::PassKey && *key != OTHER_KEY)
            else {
                continue;
            };
            for (at, held) in ran.position.held.iter().enumerate() {
                if same_key(&held.named, key) {
                    gone[at] = true;
                }
            }
        }
    }
    let mut up = played.up;
    match event {
        Ev::ModifierUp(name) => up |= modifiers_of(name),
        Ev::Press(combo) if pressed => up = up.difference(modifiers_of(combo)),
        _ => {}
    }
    let mut after = Played {
        position: ran.position.clone(),
        gone,
        up,
        now,
    };
    // A modifier no key down has any more is simply up.
    let down = after.followed().fold(Modifiers::empty(), |down, held| {
        down | modifiers_of(&held.keys)
    });
    after.up = after.up.intersection(down);
    (ran, after)
}

/// `events` in `played` one after the other: the exits taken by all, and
/// the run after the last.
fn play<'w>(workflow: &'w Workflow, played: &Played, events: &[Ev]) -> (Ran<'w>, Played) {
    let mut played = played.clone();
    let mut taken = Vec::new();
    let mut refused = None;
    let mut last = None;
    for event in events {
        let (ran, after) = play_one(workflow, &played, event);
        taken.extend(ran.taken.iter().copied());
        refused = refused.or(ran.refused);
        last = Some(ran.position.clone());
        played = after;
    }
    (
        Ran {
            taken,
            refused,
            position: last.unwrap_or_else(|| played.position.clone()),
        },
        played,
    )
}

/// A press of `combo` as it can come in `played`: a key that went on to the
/// app in front and is the same key goes up unseen first (the drawing
/// follows it no further; what its release takes counts with the press).
fn press(played: &Played, combo: &str) -> Vec<Ev> {
    let mut events: Vec<Ev> = played
        .position
        .held
        .iter()
        .zip(&played.gone)
        .filter(|(held, gone)| **gone && same_key(&held.keys, combo))
        .map(|(held, _)| Ev::Release(held.keys.clone()))
        .collect();
    events.push(Ev::Press(combo.to_string()));
    events
}

/// The ways a drawn press of `combo` can come: with the modifiers down, or
/// with those of them it doesn't name let go of first, one by one.
fn drawn_press(played: &Played, combo: &str) -> Vec<Vec<Ev>> {
    let mut ways = vec![press(played, combo)];
    let extra = played.modifiers_to_lift().difference(modifiers_of(combo));
    if !extra.is_empty() {
        let mut way: Vec<Ev> = MODIFIERS
            .iter()
            .filter(|name| extra.intersects(modifiers_of(name)))
            .map(|name| Ev::ModifierUp(name))
            .collect();
        way.extend(press(played, combo));
        ways.push(way);
    }
    ways
}

/// The events the comparison tries in `played`: a press of every key the
/// circle names and of every combination the system registers there (macOS
/// with handy-keys, the most), and of any other key, each with the
/// modifiers down; the release of every key down the drawing follows and
/// of each modifier down alone; and the next hold time.
fn events(workflow: &Workflow, played: &Played) -> Vec<Vec<Ev>> {
    let circle = played.position.circle;
    let mut events: Vec<Vec<Ev>> = Vec::new();
    let mut add = |event: Vec<Ev>| {
        if !events.contains(&event) {
            events.push(event);
        }
    };
    if played.seen().1.len() < MOST_HELD {
        let mut combos: Vec<String> = workflow
            .exits_from(circle)
            .filter(|exit| exit.on == On::Press)
            .map(|exit| exit.keys.as_deref().unwrap_or_default().trim().to_string())
            .map(|keys| {
                if keys == OTHER_KEY {
                    ANOTHER_KEY.to_string()
                } else {
                    keys
                }
            })
            .collect();
        combos.extend(
            super::super::registration::registered_in(
                workflow,
                circle,
                crate::append_text::KeyPlatform::Macos,
                crate::settings::KeyboardImplementation::HandyKeys,
            )
            .into_iter()
            .map(|registered| registered.combo),
        );
        combos.push(ANOTHER_KEY.to_string());
        for combo in combos {
            add(press(played, &combo));
        }
    }
    for held in played.followed() {
        add(vec![Ev::Release(held.keys.clone())]);
    }
    let down = played.modifiers_to_lift();
    for name in MODIFIERS {
        if down.intersects(modifiers_of(name)) {
            add(vec![Ev::ModifierUp(name)]);
        }
    }
    if next_due(workflow, &played.position).is_some() {
        add(vec![Ev::Tick]);
    }
    events
}

/// What the comparison found.
#[derive(Debug, Default)]
struct Found {
    /// A drawn exit the run doesn't take so.
    drawn_not_run: Vec<String>,
    /// A drawn state no run from rest along the drawing reaches.
    drawn_not_reached: Vec<String>,
    /// An exit the run takes that isn't drawn.
    run_not_drawn: Vec<String>,
}

impl Found {
    fn is_empty(&self) -> bool {
        self.drawn_not_run.is_empty()
            && self.drawn_not_reached.is_empty()
            && self.run_not_drawn.is_empty()
    }
}

fn spell(seen: &(u32, Vec<String>)) -> String {
    format!("{}[{}]", seen.0, seen.1.join(" "))
}

fn drawn_seen(diagram: &WorkflowDiagram, to: Option<u32>) -> (u32, Vec<String>) {
    match to {
        None => (REST, Vec::new()),
        Some(at) => {
            let state = &diagram.states[at as usize];
            let mut held = state.held.clone();
            held.sort();
            (state.circle, held)
        }
    }
}

fn steps_alike(drawn: &[WorkflowStep], exit: &Exit) -> bool {
    drawn.len() == exit.steps.len()
        && drawn.iter().zip(&exit.steps).all(|(drawn, step)| {
            drawn.action == step.action.name()
                && drawn.prompt_id == step.prompt_id
                && drawn.earlier_dictations == step.earlier_dictations
                && drawn.text == step.text
                && drawn.key == step.key
        })
}

fn spell_events(events: &[Ev]) -> String {
    events
        .iter()
        .map(|event| match event {
            Ev::Press(keys) => format!("press {keys}"),
            Ev::Release(keys) => format!("release {keys}"),
            Ev::ModifierUp(name) => format!("release {name} alone"),
            Ev::Tick => "time".to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn spell_taken(ran: &Ran, after: &Played) -> String {
    let ids: Vec<&str> = ran.taken.iter().map(|exit| exit.id.as_str()).collect();
    let to = if after.position.circle == REST {
        "rest".to_string()
    } else {
        spell(&after.seen())
    };
    format!("[{}] -> {to}", ids.join(", "))
}

/// Whether a release or a hold time of `keys`, down in `circle`, can still
/// be asked for on a way from there, before it is pressed anew and before
/// rest, where a drawn way ends.
fn still_asked_for(workflow: &Workflow, circle: u32, keys: &str) -> bool {
    let (mut seen, mut todo) = (HashSet::from([circle]), vec![circle]);
    while let Some(at) = todo.pop() {
        for exit in workflow.exits_from(at) {
            let its = exit.keys.as_deref().is_some_and(|own| same_key(own, keys));
            if its && matches!(exit.on, On::Release | On::Time) {
                return true;
            }
            let anew = its && exit.on == On::Press;
            if !anew && exit.to != REST && seen.insert(exit.to) {
                todo.push(exit.to);
            }
        }
    }
    false
}

/// `diagram` of `workflow` against `run::step`, both ways.
fn against_run(workflow: &Workflow, diagram: &WorkflowDiagram) -> Found {
    against_runs(workflow, diagram, false)
}

/// [`against_run`]; with `forgetting`, for workflows of many keys, the runs
/// forget a key handed on to the app in front that nothing asks for any
/// more ([`still_asked_for`]), or there would be too many of them.
fn against_runs(workflow: &Workflow, diagram: &WorkflowDiagram, forgetting: bool) -> Found {
    let hold_ms = workflow.hold_ms;
    let mut asked: HashMap<(u32, String), bool> = HashMap::new();
    let mut next = |mut after: Played| {
        if forgetting {
            let circle = after.position.circle;
            let kept: Vec<bool> = after
                .position
                .held
                .iter()
                .zip(&after.gone)
                .map(|(held, gone)| {
                    !gone
                        || *asked
                            .entry((circle, held.keys.clone()))
                            .or_insert_with(|| still_asked_for(workflow, circle, &held.keys))
                })
                .collect();
            let mut at = kept.iter();
            after.position.held.retain(|_| at.next() == Some(&true));
            let mut at = kept.iter();
            after.gone.retain(|_| at.next() == Some(&true));
        }
        after.canonical(hold_ms)
    };
    assert!(
        hold_ms >= 100,
        "the comparison's moments need a hold time of 100 ms at least"
    );
    assert!(
        workflow
            .exits
            .iter()
            .all(|exit| workflow.hold_ms_of(exit) == hold_ms),
        "the comparison takes one hold time"
    );
    let mut found = Found::default();
    let ways: Vec<Vec<&WorkflowTransition>> = (0..diagram.states.len() as u32)
        .map(|at| {
            diagram
                .transitions
                .iter()
                .filter(|transition| transition.from == at)
                .collect()
        })
        .collect();
    let exit_of = |id: &str| workflow.exits.iter().find(|exit| exit.id == id);
    let say = |list: &mut Vec<String>, said: &mut HashSet<String>, line: String| {
        if said.insert(line.clone()) {
            list.push(line);
        }
    };

    // Each drawn exit, played from runs along the drawing.
    let mut reached = vec![false; diagram.states.len()];
    let mut said: HashSet<String> = HashSet::new();
    let mut seen: HashSet<(u32, String)> = HashSet::new();
    let mut todo = VecDeque::from([(0u32, Played::rest())]);
    while let Some((at, played)) = todo.pop_front() {
        if !seen.insert((at, played.key())) {
            continue;
        }
        assert!(seen.len() <= MOST_PAIRS, "too many runs to compare");
        reached[at as usize] = true;
        for transition in &ways[at as usize] {
            let line = |what: String| {
                let to = match transition.to {
                    None => "rest".to_string(),
                    Some(to) => spell(&drawn_seen(diagram, Some(to))),
                };
                let on = match transition.on {
                    WorkflowMoves::Press => "press",
                    WorkflowMoves::Release => "release",
                    WorkflowMoves::Time => "time",
                };
                format!(
                    "{} {on} {} -> {to}: {what}",
                    spell(&played.seen()),
                    transition.keys
                )
            };
            let tries: Vec<Vec<Ev>> = match transition.on {
                WorkflowMoves::Press if transition.keys == OTHER_KEY => {
                    drawn_press(&played, ANOTHER_KEY)
                }
                WorkflowMoves::Press => drawn_press(&played, &transition.keys),
                WorkflowMoves::Release => match played
                    .followed()
                    .find(|held| same_key(&held.named, &transition.keys))
                {
                    Some(held) => vec![vec![Ev::Release(held.keys.clone())]],
                    // A modifier that goes up alone and is waited for.
                    None => MODIFIERS
                        .iter()
                        .find(|name| {
                            **name == transition.keys.trim()
                                && played.modifiers_to_lift().intersects(modifiers_of(name))
                        })
                        .map(|name| vec![vec![Ev::ModifierUp(name)]])
                        .unwrap_or_default(),
                },
                WorkflowMoves::Time => {
                    let runs = played
                        .followed()
                        .any(|held| !held.passed && same_key(&held.named, &transition.keys));
                    if runs {
                        vec![vec![Ev::Tick]]
                    } else {
                        Vec::new()
                    }
                }
            };
            if tries.is_empty() {
                let what = match transition.on {
                    WorkflowMoves::Time => "the run has no hold time of it running",
                    _ => "the run has no such key down",
                };
                say(&mut found.drawn_not_run, &mut said, line(what.to_string()));
                continue;
            }
            let expected: Vec<&str> = transition.exit.iter().map(String::as_str).collect();
            let mut first_wrong = None;
            let mut right = None;
            for events in &tries {
                let (ran, after) = play(workflow, &played, events);
                let taken: Vec<&str> = ran.taken.iter().map(|exit| exit.id.as_str()).collect();
                let wrong = if taken != expected {
                    Some(format!(
                        "{} takes {}",
                        spell_events(events),
                        spell_taken(&ran, &after)
                    ))
                } else if transition
                    .exit
                    .as_deref()
                    .and_then(exit_of)
                    .is_some_and(|exit| !steps_alike(&transition.steps, exit))
                    || (transition.exit.is_none() && !transition.steps.is_empty())
                {
                    Some("other steps than the exit's".to_string())
                } else {
                    let lands = match transition.to {
                        None => after.position.circle == REST,
                        Some(to) => after.seen() == drawn_seen(diagram, Some(to)),
                    };
                    (!lands).then(|| {
                        format!(
                            "{} comes to {}",
                            spell_events(events),
                            spell_taken(&ran, &after)
                        )
                    })
                };
                match wrong {
                    Some(what) => {
                        first_wrong.get_or_insert(what);
                    }
                    None => {
                        right = Some(after);
                        break;
                    }
                }
            }
            match (right, transition.to) {
                (None, _) => say(
                    &mut found.drawn_not_run,
                    &mut said,
                    line(first_wrong.unwrap_or_default()),
                ),
                (Some(after), Some(to)) => todo.push_back((to, next(after))),
                (Some(_), None) => {}
            }
        }
    }
    for (at, reached) in reached.iter().enumerate() {
        if !reached {
            found
                .drawn_not_reached
                .push(spell(&drawn_seen(diagram, Some(at as u32))));
        }
    }

    // Each exit the run takes, looked for in the drawing.
    let mut seen: HashSet<(u32, String)> = HashSet::new();
    let mut said: HashSet<String> = HashSet::new();
    let mut todo = VecDeque::from([(0u32, Played::rest())]);
    while let Some((at, played)) = todo.pop_front() {
        if !seen.insert((at, played.key())) {
            continue;
        }
        assert!(seen.len() <= MOST_PAIRS, "too many runs to compare");
        for events in events(workflow, &played) {
            let (ran, after) = play(workflow, &played, &events);
            if ran.refused.is_some() {
                continue;
            }
            let what = spell_events(&events);
            let is_press = matches!(events.last(), Some(Ev::Press(_)));
            if ran.taken.is_empty() {
                if after.seen() == played.seen() {
                    // Nothing the drawing shows changed: a modifier went up
                    // alone and ended nothing, or a press did nothing.
                    if !is_press {
                        todo.push_back((at, next(after)));
                    }
                    continue;
                }
                if is_press {
                    // A press that does nothing isn't drawn.
                    continue;
                }
                // A key went up where its circle waits for no release.
                let drawn = ways[at as usize].iter().find(|transition| {
                    transition.on == WorkflowMoves::Release
                        && transition.exit.is_none()
                        && drawn_seen(diagram, transition.to) == after.seen()
                });
                match drawn.and_then(|transition| transition.to) {
                    Some(to) => todo.push_back((to, next(after))),
                    None if drawn.is_some() => {}
                    None => say(
                        &mut found.run_not_drawn,
                        &mut said,
                        format!(
                            "{} {what} -> {}: not drawn",
                            spell(&played.seen()),
                            spell(&after.seen())
                        ),
                    ),
                }
                continue;
            }
            // A press that leaves its circle as it is and does nothing.
            if ran
                .taken
                .iter()
                .all(|exit| exit.on == On::Press && exit.to == exit.from && exit.steps.is_empty())
            {
                continue;
            }
            let mut cur = Some(at);
            let mut missing = None;
            for exit in &ran.taken {
                let Some(from) = cur else {
                    missing = Some(format!("{} after rest", exit.id));
                    break;
                };
                match ways[from as usize]
                    .iter()
                    .find(|transition| transition.exit.as_deref() == Some(exit.id.as_str()))
                {
                    Some(transition) => cur = transition.to,
                    None => {
                        missing = Some(exit.id.clone());
                        break;
                    }
                }
            }
            let line = |end: String| {
                format!(
                    "{} {what} -> {}: {end}",
                    spell(&played.seen()),
                    spell_taken(&ran, &after)
                )
            };
            if let Some(exit) = missing {
                say(
                    &mut found.run_not_drawn,
                    &mut said,
                    line(format!("exit {exit} not drawn here")),
                );
                continue;
            }
            match cur {
                None if after.position.circle == REST => {}
                None => say(
                    &mut found.run_not_drawn,
                    &mut said,
                    line("drawn to rest".to_string()),
                ),
                Some(_) if after.position.circle == REST => {}
                Some(to) if drawn_seen(diagram, Some(to)) == after.seen() => {
                    todo.push_back((to, next(after)));
                }
                Some(to) => say(
                    &mut found.run_not_drawn,
                    &mut said,
                    line(format!(
                        "drawn to {}",
                        spell(&drawn_seen(diagram, Some(to)))
                    )),
                ),
            }
        }
    }
    found
}

/// The workflows the comparison runs on: the user's keys, the factory's on
/// every system with every keyboard library, and the random lists.
fn workflows_to_compare() -> Vec<(String, Workflow)> {
    use crate::append_text::KeyPlatform;
    use crate::profiles::ProfileValues;
    use crate::settings::{KeyboardImplementation, SystemFacts};
    let mut workflows = vec![(
        "the user's keys".to_string(),
        from_lists(
            &super::users_keys::users_keys(),
            300,
            KeyPlatform::Macos,
            KeyboardImplementation::HandyKeys,
        )
        .workflow,
    )];
    for context in super::every_context() {
        let facts = SystemFacts {
            platform: Some(context.platform),
            ..SystemFacts::default()
        };
        let values =
            ProfileValues::from_settings(&crate::settings::get_default_settings_for(&facts));
        workflows.push((
            format!(
                "the factory's keys on {:?} with {:?}",
                context.platform, context.library
            ),
            from_lists(&values, 300, context.platform, context.library).workflow,
        ));
    }
    // The shortest hold time the settings offer.
    workflows.push((
        "the user's keys with a hold time of 100 ms".to_string(),
        from_lists(
            &super::users_keys::users_keys(),
            100,
            KeyPlatform::Macos,
            KeyboardImplementation::HandyKeys,
        )
        .workflow,
    ));
    workflows.push((
        "the factory's keys on macOS with a hold time of 100 ms".to_string(),
        from_lists(
            &ProfileValues::from_settings(&crate::settings::get_default_settings_for(
                &SystemFacts {
                    platform: Some(KeyPlatform::Macos),
                    ..SystemFacts::default()
                },
            )),
            100,
            KeyPlatform::Macos,
            KeyboardImplementation::HandyKeys,
        )
        .workflow,
    ));
    let base = ProfileValues::from_settings(&crate::settings::get_default_settings());
    let contexts = super::every_context();
    let mut numbers = super::random_lists::Numbers(0x5eed_2026_1217);
    for case in 0..RANDOM_LISTS {
        let values = super::random_lists::random_values(&mut numbers, &base);
        let context = contexts[numbers.below(contexts.len())].clone();
        workflows.push((
            format!("random lists {case}"),
            from_lists(&values, 300, context.platform, context.library).workflow,
        ));
    }
    workflows
}

/// How many of the random lists the comparison runs on: all of
/// `random_lists`' cases, with the same seed.
const RANDOM_LISTS: usize = 600;

#[test]
fn every_drawn_exit_is_the_run_s_and_every_exit_the_run_takes_is_drawn() {
    // `DANYWHERE_DIAGRAM_REPORT` lists every difference, not only the first.
    let whole = std::env::var_os("DANYWHERE_DIAGRAM_REPORT").is_some();
    let mut report = Vec::new();
    let (mut workflows, mut differing) = (0, 0);
    let (mut drawn_not_run, mut drawn_not_reached, mut run_not_drawn) = (0, 0, 0);
    for (name, workflow) in workflows_to_compare() {
        workflows += 1;
        let found = against_run(&workflow, &diagram(&workflow));
        if found.is_empty() {
            continue;
        }
        differing += 1;
        drawn_not_run += found.drawn_not_run.len();
        drawn_not_reached += found.drawn_not_reached.len();
        run_not_drawn += found.run_not_drawn.len();
        report.push(format!(
            "{name}: {} drawn exits the run doesn't take so, {} drawn states it never reaches, \
             {} exits it takes that aren't drawn",
            found.drawn_not_run.len(),
            found.drawn_not_reached.len(),
            found.run_not_drawn.len()
        ));
        if whole || differing <= 12 {
            let shown = if whole { usize::MAX } else { 6 };
            for (what, lines) in [
                ("drawn, not run", &found.drawn_not_run),
                ("drawn, not reached", &found.drawn_not_reached),
                ("run, not drawn", &found.run_not_drawn),
            ] {
                report.extend(
                    lines
                        .iter()
                        .take(shown)
                        .map(|line| format!("  {what}: {line}")),
                );
            }
        }
    }
    assert!(
        differing == 0,
        "{differing} of {workflows} workflows are drawn otherwise than they run: \
         {drawn_not_run} drawn exits the run doesn't take so, {drawn_not_reached} drawn states \
         it never reaches, {run_not_drawn} exits it takes that aren't drawn\n{}",
        report.join("\n")
    );
}

/// With so many keys in the lists the drawing once gave up before it had
/// followed every run, and showed states no way tells apart.
#[test]
fn a_drawing_of_many_keys_is_the_run_s_and_has_the_ways_of_the_walk() {
    use super::super::walk::Walk;
    for keys in [15, 25] {
        let workflow = super::many_keys::listed(keys, &super::on_macos());
        let drawn = diagram(&workflow);
        let found = against_runs(&workflow, &drawn, true);
        assert!(found.is_empty(), "{keys} keys: {found:#?}");

        // Which exit leaves which circle: each drawn one is one of the
        // walk's, and the other way round.
        let circles: BTreeSet<u32> = drawn.states.iter().map(|state| state.circle).collect();
        let shown: BTreeSet<(u32, &str)> = drawn
            .transitions
            .iter()
            .filter_map(|way| {
                let circle = drawn.states[way.from as usize].circle;
                Some((circle, way.exit.as_deref()?))
            })
            .collect();
        let walk = Walk::of(&workflow);
        let walked: BTreeSet<u32> = walk.states.iter().map(|state| state.circle).collect();
        assert!(circles == walked, "{keys} keys: {circles:?}, {walked:?}");
        let taken: BTreeSet<(u32, &str)> = workflow
            .exits
            .iter()
            .filter(|exit| walked.contains(&exit.from))
            .filter(|exit| match exit.on {
                On::Press => {
                    let nothing = exit.to == exit.from && exit.steps.is_empty();
                    let keys = exit.keys.as_deref().unwrap_or_default();
                    !nothing
                        && walk.states.iter().any(|state| {
                            state.circle == exit.from
                                && !state.keys().iter().any(|down| same_key(down, keys))
                        })
                }
                On::Release => walk.released.contains(&exit.id),
                On::Time => walk.states.iter().any(|state| {
                    let keys = exit.keys.as_deref().unwrap_or_default();
                    state.circle == exit.from
                        && state.timing().iter().any(|down| same_key(down, keys))
                }),
                _ => false,
            })
            .map(|exit| (exit.from, exit.id.as_str()))
            .collect();
        let only_drawn: Vec<_> = shown.difference(&taken).collect();
        let only_walked: Vec<_> = taken.difference(&shown).collect();
        assert!(
            only_drawn.is_empty() && only_walked.is_empty(),
            "{keys} keys: only drawn {only_drawn:?}, only walked {only_walked:?}"
        );
    }
}

#[test]
fn the_comparison_finds_a_drawing_that_differs_from_the_run() {
    let workflow = hold_space();
    let right = diagram(&workflow);
    let found = against_run(&workflow, &right);
    assert!(found.is_empty(), "{found:?}");
    let index = |exit: &str| {
        right
            .transitions
            .iter()
            .position(|transition| transition.exit.as_deref() == Some(exit))
            .unwrap()
    };
    // An exit led elsewhere.
    let mut wrong = right.clone();
    wrong.transitions[index("long")].to = None;
    let found = against_run(&workflow, &wrong);
    assert!(
        !found.drawn_not_run.is_empty() && !found.run_not_drawn.is_empty(),
        "{found:?}"
    );
    // An exit left out.
    let mut wrong = right.clone();
    wrong.transitions.remove(index("end"));
    let found = against_run(&workflow, &wrong);
    assert!(
        found.drawn_not_run.is_empty() && !found.run_not_drawn.is_empty(),
        "{found:?}"
    );
    // A step left out.
    let mut wrong = right.clone();
    wrong.transitions[index("done")].steps.pop();
    let found = against_run(&workflow, &wrong);
    assert!(!found.drawn_not_run.is_empty(), "{found:?}");
    // An exit drawn where the run doesn't take it: the hold time at rest.
    let mut wrong = right.clone();
    let mut extra = wrong.transitions[index("short")].clone();
    extra.on = WorkflowMoves::Time;
    extra.from = 0;
    extra.exit = Some("long".to_string());
    extra.steps = Vec::new();
    wrong.transitions.insert(0, extra);
    let found = against_run(&workflow, &wrong);
    assert!(!found.drawn_not_run.is_empty(), "{found:?}");
}

/// A circle that waits for ⌃ going up alone: the run takes that release
/// (`run::step` finds an exit for the modifier it names), so ↩ after it is
/// pressed in another circle. The drawing follows the run and doesn't draw
/// ↩ in the first circle as if ⌃ could go up there and leave it as it is;
/// a drawing that does is found.
#[test]
fn a_press_that_needs_a_modifier_up_first_is_drawn_only_where_the_run_takes_it() {
    let mut workflow = Workflow::new(300);
    workflow.exits = vec![
        exit(
            "start",
            0,
            On::Press,
            Some("ctrl+space"),
            1,
            vec![Step::of(Action::StartRecording)],
        ),
        exit("up", 1, On::Release, Some("ctrl+space"), 2, vec![]),
        exit("ctrl_up", 1, On::Release, Some("ctrl"), 2, vec![]),
        exit("enter_after", 2, On::Press, Some("return"), 0, ending()),
    ];
    let right = diagram(&workflow);
    let found = against_run(&workflow, &right);
    assert!(found.is_empty(), "{found:?}");
    let drawn = lines(&right);
    assert!(
        drawn
            .iter()
            .any(|line| line == "1[ctrl+space] release ctrl -> 2[ctrl+space]: "),
        "{drawn:#?}"
    );
    assert!(
        drawn
            .iter()
            .all(|line| !line.starts_with("1[ctrl+space] press return")),
        "{drawn:#?}"
    );
    // ↩ drawn in the first circle, as a drawing by rules of its own would.
    let mut wrong = right.clone();
    let mut extra = wrong
        .transitions
        .iter()
        .find(|transition| transition.exit.as_deref() == Some("enter_after"))
        .unwrap()
        .clone();
    extra.from = wrong
        .transitions
        .iter()
        .find(|transition| transition.exit.as_deref() == Some("ctrl_up"))
        .unwrap()
        .from;
    wrong.transitions.push(extra);
    let found = against_run(&workflow, &wrong);
    assert!(
        found
            .drawn_not_run
            .iter()
            .any(|line| line.starts_with("1[ctrl+space] press return")),
        "{found:?}"
    );
}

/// One circle with Space down, reached once while Space's hold time runs
/// and once after it passed: the two show the same, but only the first has
/// the hold time as a way out, so they are two states.
#[test]
fn a_circle_reached_before_and_after_its_hold_time_is_two_states() {
    let mut workflow = Workflow::new(300);
    workflow.exits = vec![
        exit(
            "start",
            0,
            On::Press,
            Some("space"),
            1,
            vec![Step::of(Action::StartRecording)],
        ),
        exit("long", 1, On::Time, Some("space"), 2, vec![]),
        exit("back", 2, On::Press, Some("tab"), 1, vec![]),
        exit("end", 1, On::Release, Some("space"), 0, ending()),
        exit("end_long", 2, On::Release, Some("space"), 0, ending()),
    ];
    let drawn = diagram(&workflow);
    let found = against_run(&workflow, &drawn);
    assert!(found.is_empty(), "{found:?}");
    let alike: Vec<u32> = (0..drawn.states.len() as u32)
        .filter(|at| {
            let state = &drawn.states[*at as usize];
            state.circle == 1 && state.held == ["space"]
        })
        .collect();
    assert_eq!(alike.len(), 2, "{:#?}", lines(&drawn));
    let timed = |at: u32| {
        drawn
            .transitions
            .iter()
            .any(|t| t.from == at && t.on == WorkflowMoves::Time)
    };
    assert!(timed(alike[0]) != timed(alike[1]), "{:#?}", lines(&drawn));
    // Drawn as one state, the hold time is found where it can't pass.
    let mut one = drawn.clone();
    let (keep, gone) = (alike[0], alike[1]);
    for transition in &mut one.transitions {
        if transition.from == gone {
            transition.from = keep;
        }
        if transition.to == Some(gone) {
            transition.to = Some(keep);
        }
    }
    let found = against_run(&workflow, &one);
    assert!(!found.drawn_not_run.is_empty(), "{found:?}");
}
