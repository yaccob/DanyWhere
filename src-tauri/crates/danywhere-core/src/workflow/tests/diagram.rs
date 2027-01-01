//! The workflow unfolded by the keys down, as the page draws it.

use super::super::diagram::{
    diagram, that_happens, WorkflowDiagram, WorkflowMoves, WorkflowTransition,
};
use super::super::templates::Template;
use super::super::view::that_runs;
use super::super::*;
use super::ignored_presses::{ignored, settings_of};
use super::users_keys::users_keys;
use super::{ending, exit};
use crate::append_text::KeyPlatform::{Linux, Macos, Windows};
use crate::profile_layers::Scope;
use crate::settings::KeyboardImplementation::{HandyKeys, Tauri};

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
            // Where only a command leads to it, Space can go down.
            "1[space] press space -> 1[space]: ".to_string(),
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

/// Every entry of `workflow` stands in the picture, once at least, and nothing
/// else does: by its key, its event, its actions and where it leads. The
/// commands from outside alone are left out, but not the states they leave and
/// lead to. The entries that do nothing and stay are returned.
fn every_entry_is_drawn(workflow: &Workflow, name: &str) -> usize {
    let diagram = diagram(workflow);
    let circle = |at: Option<u32>| at.map_or(REST, |at| diagram.states[at as usize].circle);
    let drawn = diagram.transitions.iter().map(|way| {
        let more = way.more.iter().map(|combo| combo.keys.clone());
        let keys: Vec<String> = [way.keys.clone()].into_iter().chain(more).collect();
        let on = match way.on {
            WorkflowMoves::Press => On::Press,
            WorkflowMoves::Release => On::Release,
            WorkflowMoves::Time => On::Time,
        };
        let steps: Vec<String> = way.steps.iter().map(|step| step.action.clone()).collect();
        let id = way.exit.clone().unwrap_or_default();
        (id, circle(Some(way.from)), on, keys, steps, circle(way.to))
    });
    let drawn: Vec<_> = drawn.collect();
    let stored = workflow.exits.iter().filter(|exit| exit.on != On::Command);
    let stored: Vec<_> = stored
        .map(|exit| {
            let keys = exit.triggers().filter_map(|key| key.keys);
            let keys: Vec<String> = keys.map(str::to_string).collect();
            let steps = exit.steps.iter().map(|step| step.action.name().to_string());
            let on = exit.on.clone();
            (
                exit.id.clone(),
                exit.from,
                on,
                keys,
                steps.collect(),
                exit.to,
            )
        })
        .collect();
    for entry in &stored {
        assert!(drawn.contains(entry), "{name}: not drawn: {entry:?}");
    }
    for way in &drawn {
        assert!(stored.contains(way), "{name}: no entry: {way:?}");
    }
    for circle in workflow.exits.iter().flat_map(|exit| [exit.from, exit.to]) {
        let mut states = diagram.states.iter();
        let is_drawn = circle == REST || states.any(|state| state.circle == circle);
        assert!(is_drawn, "{name}: no state for {circle}");
    }
    ignored(workflow).len()
}

#[test]
fn every_entry_of_the_file_stands_in_the_picture_and_nothing_else_does() {
    use Template::{OneKeyAsSpoken, OneKeyTapPostProcesses, SeparateKeys};
    let templates = [
        None,
        Some(OneKeyAsSpoken),
        Some(OneKeyTapPostProcesses),
        Some(SeparateKeys),
    ];
    let mut ignored = 0;
    for platform in [Macos, Windows, Linux] {
        for library in [HandyKeys, Tauri] {
            for template in templates {
                let settings = settings_of(template, platform, library);
                let (_, made) = that_runs(&settings, &Scope::Defaults, platform).unwrap();
                let name = format!("{template:?} on {platform:?} with {library:?}");
                ignored += every_entry_is_drawn(&made.workflow, &name);
            }
        }
    }
    let made = from_lists(&users_keys(), 300, Macos, HandyKeys);
    let users = every_entry_is_drawn(&made.workflow, "the user's keys");
    every_entry_is_drawn(&hold_space(), "by hand");
    for (name, workflow) in complete::tests::in_files() {
        every_entry_is_drawn(&complete::as_it_runs(&workflow), &name);
    }
    // Those that do nothing and stay are among them.
    assert!(ignored > 0 && users > 0, "{ignored}, {users}");
}

#[test]
fn a_key_its_circle_waits_for_no_release_of_makes_no_state_of_its_own() {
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
            "0[] press ctrl+space -> 1[]: start_recording".to_string(),
            "1[] press return -> rest: stop_recording · recognize · history · insert".to_string(),
        ])
    );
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
    assert!(lines(&diagram(&workflow))
        .iter()
        .any(|line| line.contains("press tab")));
    assert!(lines(&that_happens(&workflow, false))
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

// The drawing against a run, as the evaluator takes it: every drawn exit
// goes so, and every exit the run takes is drawn, but for what the rules at
// the top of `diagram.rs` leave out. The drawing asks for the exits of each
// state; here the keys are played as a keyboard has them: a combination's
// modifiers are down while its main key is, a key pressed then reaches the
// run with them, and a modifier goes up alone only as an event of its own,
// which the run is asked about like any other.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use super::super::diagram::WorkflowStep;
use super::super::evaluator::{Down, Evaluator, Happening, Place};
use super::super::keys::kinds;
use super::super::keys::same_key;
use super::super::run::{Held, Position, Ran};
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

/// A run from rest, as the comparison plays it: its position, the modifiers that went up alone while their main key stays
/// down, and the moment of its last event.
#[derive(Clone, Debug)]
struct Played {
    position: Position,
    up: Modifiers,
    now: u64,
}

impl Played {
    fn rest() -> Self {
        Self {
            position: Position::rest(),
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
        self.position.held.iter()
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
            // A modifier pressed as a key of its own is reported with those
            // that were down before, which aren't it.
            with_main |= modifiers_of(&held.keys);
            if hotkey(&held.named).is_some_and(|named| named.key.is_none()) {
                alone |= modifiers_of(&held.named);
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
        format!("{:?}|{:?}", self.position, self.up)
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

/// A workflow with its evaluator, which takes the keys down as the
/// comparison has them.
struct Rules<'w> {
    workflow: &'w Workflow,
    evaluator: Evaluator,
}

impl<'w> Rules<'w> {
    fn of(workflow: &'w Workflow) -> Self {
        Self {
            workflow,
            evaluator: Evaluator::of(workflow),
        }
    }

    fn place(&self, played: &Played) -> Place {
        let down = played.position.held.iter().map(|held| Down {
            keys: held.named.clone(),
            reported: held.keys.clone(),
            since_ms: held.since_ms,
            held: held.passed,
            other: false,
            held_back: false,
            began: false,
            shows: false,
        });
        let phases = crate::workflow::phases_of(self.workflow);
        Place {
            state: played.position.circle,
            recording: phases.of(played.position.circle)[0].into(),
            down: down.collect(),
            modifiers: kinds(played.modifiers_down()),
            ..Place::rest()
        }
    }

    fn next_due(&self, played: &Played) -> Option<u64> {
        let next = self.evaluator.next_hold(&self.place(played))?;
        Some(next.at_ms)
    }

    /// `event` at `now`; a key down for any other key is the app's in front.
    fn step(&self, played: &Played, event: Happening, now: u64) -> Ran<'w> {
        let answer = self.evaluator.step(&self.place(played), &event, now);
        let exit_of = |id: &String| {
            let mut exits = self.workflow.triggers();
            exits.find(|exit| exit.id == *id).unwrap()
        };
        let held = |down: &Down| Held {
            keys: down.reported.clone(),
            named: down.keys.clone(),
            since_ms: down.since_ms,
            passed: down.held,
        };
        let down = answer.place.down.iter().filter(|down| !down.other);
        Ran {
            taken: answer.taken.iter().map(exit_of).collect(),
            refused: answer.refused.as_ref().map(exit_of),
            position: Position {
                circle: answer.place.state,
                held: down.map(held).collect(),
            },
        }
    }
}

/// One `event` in `played`, as the run takes it.
fn play_one<'w>(rules: &Rules<'w>, played: &Played, event: &Ev) -> (Ran<'w>, Played) {
    let now = played.now + 1;
    let (event_told, now, pressed) = match event {
        Ev::Press(combo) => (Happening::Press(played.reported(combo)), now, true),
        Ev::Release(combo) => (Happening::Release(combo.clone()), now, false),
        Ev::ModifierUp(name) => (Happening::Release(name.to_string()), now, false),
        Ev::Tick => {
            let due = rules.next_due(played).unwrap_or(played.now);
            (Happening::TimePassed, due.max(played.now), false)
        }
    };
    let ran = rules.step(played, event_told, now);
    let mut up = played.up;
    match event {
        Ev::ModifierUp(name) => up |= modifiers_of(name),
        Ev::Press(combo) if pressed => up = up.difference(modifiers_of(combo)),
        _ => {}
    }
    let mut after = Played {
        position: ran.position.clone(),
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
fn play<'w>(rules: &Rules<'w>, played: &Played, events: &[Ev]) -> (Ran<'w>, Played) {
    let mut played = played.clone();
    let mut taken = Vec::new();
    let mut refused = None;
    let mut last = None;
    for event in events {
        let (ran, after) = play_one(rules, &played, event);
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

/// The ways a drawn press of `combo` can come: with the modifiers down, or
/// with those of them it doesn't name let go of first, one by one.
fn drawn_press(played: &Played, combo: &str) -> Vec<Vec<Ev>> {
    let press = || Ev::Press(combo.to_string());
    let mut ways = vec![vec![press()]];
    let extra = played.modifiers_to_lift().difference(modifiers_of(combo));
    if !extra.is_empty() {
        let mut way: Vec<Ev> = MODIFIERS
            .iter()
            .filter(|name| extra.intersects(modifiers_of(name)))
            .map(|name| Ev::ModifierUp(name))
            .collect();
        way.push(press());
        ways.push(way);
    }
    ways
}

/// The events the comparison tries in `played`: a press of every key the
/// circle names and of every combination the system registers there (macOS
/// with handy-keys, the most), and of any other key, each with the
/// modifiers down; the release of every key down the drawing follows and
/// of each modifier down alone; and the next hold time.
fn events(rules: &Rules, played: &Played) -> Vec<Vec<Ev>> {
    let workflow = rules.workflow;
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
            add(vec![Ev::Press(combo)]);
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
    if rules.next_due(played).is_some() {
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

/// Whether the state `at` of the drawing shows what is `seen` of a run: its
/// circle, with every key down it names and beside them only those that may be
/// up already or down still: a box there is for their release, or none of that
/// circle is.
fn shows(diagram: &WorkflowDiagram, at: u32, seen: &(u32, Vec<String>)) -> bool {
    let (circle, held) = drawn_seen(diagram, Some(at));
    let boxes = diagram.transitions.iter();
    let releases: Vec<_> = boxes
        .filter(|way| way.on == WorkflowMoves::Release)
        .filter(|way| diagram.states[way.from as usize].circle == circle)
        .collect();
    let may_be_up = |keys: &String| {
        let mut on_it = releases.iter().filter(|way| same_key(&way.keys, keys));
        on_it.clone().next().is_none() || on_it.any(|way| way.from == at)
    };
    circle == seen.0
        && held.iter().all(|keys| seen.1.contains(keys))
        && seen
            .1
            .iter()
            .all(|keys| held.contains(keys) || may_be_up(keys))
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

/// `diagram` of `workflow` against the evaluator, both ways.
fn against_run(workflow: &Workflow, diagram: &WorkflowDiagram) -> Found {
    let hold_ms = workflow.hold_ms;
    let rules = &Rules::of(workflow);
    let next = |after: Played| after.canonical(hold_ms);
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
    // A state may show several sets of keys down: a box of it is right where
    // one of them takes it, but a hold time wherever its key is down.
    let mut sets: HashMap<u32, HashSet<(u32, Vec<String>)>> = HashMap::new();
    let mut taken_at: HashSet<(u32, usize)> = HashSet::new();
    let mut failed: Vec<(u32, usize, bool, String)> = Vec::new();
    while let Some((at, played)) = todo.pop_front() {
        if !seen.insert((at, played.key())) {
            continue;
        }
        assert!(seen.len() <= MOST_PAIRS, "too many runs to compare");
        reached[at as usize] = true;
        sets.entry(at).or_default().insert(played.seen());
        // A key without a box for its release goes up and does nothing.
        let mut releases = ways[at as usize].iter();
        let releases: Vec<_> = releases
            .by_ref()
            .filter(|way| way.on == WorkflowMoves::Release)
            .collect();
        let has_box = |named: &str| releases.iter().any(|way| same_key(&way.keys, named));
        for up in played.followed().filter(|held| !has_box(&held.named)) {
            let (ran, after) = play(rules, &played, &[Ev::Release(up.keys.clone())]);
            if ran.taken.is_empty() {
                todo.push_back((at, next(after)));
            }
        }
        for (index, transition) in ways[at as usize].iter().enumerate() {
            let mut down = played.followed();
            let holds = transition.on == WorkflowMoves::Time
                && down.any(|held| same_key(&held.named, &transition.keys));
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
                failed.push((at, index, holds, line(what.to_string())));
                continue;
            }
            let expected: Vec<&str> = transition.exit.iter().map(String::as_str).collect();
            let mut first_wrong = None;
            let mut right = None;
            for events in &tries {
                let (ran, after) = play(rules, &played, events);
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
                    || transition.exit.is_none()
                {
                    Some("other steps than the exit's".to_string())
                } else {
                    let lands = match transition.to {
                        None => after.position.circle == REST,
                        Some(to) => shows(diagram, to, &after.seen()),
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
                (None, _) => {
                    failed.push((at, index, holds, line(first_wrong.unwrap_or_default())));
                }
                (Some(after), to) => {
                    taken_at.insert((at, index));
                    todo.extend(to.map(|to| (to, next(after))));
                }
            }
        }
    }
    for (at, index, holds, line) in failed {
        if holds || sets[&at].len() == 1 || !taken_at.contains(&(at, index)) {
            say(&mut found.drawn_not_run, &mut said, line);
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
        for events in events(rules, &played) {
            let (ran, after) = play(rules, &played, &events);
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
                // A key went up where its circle waits for no release: a place
                // of the same state.
                if shows(diagram, at, &after.seen()) {
                    todo.push_back((at, next(after)));
                } else {
                    say(
                        &mut found.run_not_drawn,
                        &mut said,
                        format!("{} {what}: no place", spell(&played.seen())),
                    );
                }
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
                Some(to) if shows(diagram, to, &after.seen()) => {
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
        let found = against_run(&workflow, &that_happens(&workflow, false));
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
        let found = against_run(&workflow, &drawn);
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
                    let keys = exit.keys.as_deref().unwrap_or_default();
                    walk.states.iter().any(|state| {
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
    let right = that_happens(&workflow, false);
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

/// ⌃ going up while ⌃Space is down is no event by the rules, "whatever ⌃
/// does": a box that waits for it is never taken there, and the picture says so.
#[test]
fn a_box_for_a_modifier_that_goes_up_under_its_key_never_happens() {
    let mut workflow = Workflow::new(300);
    let start = vec![Step::of(Action::StartRecording)];
    workflow.exits = vec![
        exit("start", 0, On::Press, Some("ctrl+space"), 1, start),
        exit("up", 1, On::Release, Some("ctrl+space"), 2, vec![]),
        exit("ctrl_up", 1, On::Release, Some("ctrl"), 2, vec![]),
        exit("enter_after", 2, On::Press, Some("return"), 0, ending()),
    ];
    let drawing = that_happens(&workflow, false);
    let drawn = lines(&drawing);
    assert_eq!(
        drawn,
        [
            "0[] press ctrl+space -> 1[ctrl+space]: start_recording",
            "1[ctrl+space] release ctrl+space -> 2[]: ",
            "2[] press return -> rest: stop_recording · recognize · history · insert",
        ]
    );
    let found = against_run(&workflow, &drawing);
    assert!(found.is_empty(), "{found:?}");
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

/// ↩ and ⇧↩ lead to one state, which has a release for each: the picture shows
/// it once with each key down, and there the release of that one alone, whichever
/// is drawn first. So the compact picture has a tap of each.
#[test]
fn two_combinations_on_one_key_each_have_their_own_release() {
    let mut releases = ["return", "shift+return"];
    for _ in 0..2 {
        let mut workflow = Workflow::new(300);
        let start = vec![Step::of(Action::StartRecording)];
        workflow.exits = vec![
            exit("start", 0, On::Press, Some("f8"), 1, start),
            exit("a", 1, On::Press, Some("return"), 2, vec![]),
            exit("b", 1, On::Press, Some("shift+return"), 2, vec![]),
        ];
        let up = |keys: &&str| exit(keys, 2, On::Release, Some(keys), 0, ending());
        workflow.exits.extend(releases.iter().map(up));
        let drawn = diagram(&workflow);
        let found = against_run(&workflow, &drawn);
        assert!(found.is_empty(), "{found:?}");
        let end = "stop_recording · recognize · history · insert";
        let expected = [
            "0[] press f8 -> 1[]: start_recording".to_string(),
            "1[] press return -> 2[return]: ".to_string(),
            "1[] press shift+return -> 2[shift+return]: ".to_string(),
            format!("2[return] release return -> rest: {end}"),
            format!("2[shift+return] release shift+return -> rest: {end}"),
        ];
        assert_eq!(sorted(lines(&drawn)), expected, "{releases:?}");
        let taps = super::super::diagram::taps(&workflow, &drawn, &[]);
        let keys = |at: u32| drawn.transitions[at as usize].keys.as_str();
        let mut taps: Vec<_> = taps
            .iter()
            .map(|tap| (keys(tap.presses[0]), keys(tap.release)))
            .collect();
        taps.sort();
        let each = [("return", "return"), ("shift+return", "shift+return")];
        assert_eq!(taps, each, "{releases:?}");
        releases.reverse();
    }
}
