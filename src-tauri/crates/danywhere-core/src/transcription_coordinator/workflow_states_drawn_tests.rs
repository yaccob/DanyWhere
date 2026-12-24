//! Workflows drawn at random, with circles without a recording beside rest,
//! and keys in any order, against a second description of what a workflow
//! does: [`Drawn`] reads the boxes as they are drawn and nothing else of the
//! app, neither the run nor the coordinator. It says for every key what
//! happens, which circle applies after it, whether a recording runs and
//! which keys the app in front gets.

use super::*;
use crate::workflow::tests::random_lists::Numbers;
use std::collections::BTreeSet;

/// One workflow as it is drawn.
struct Graph {
    kept: Arc<Kept>,
    /// The circles no recording runs in, by a walk of its own.
    idle: BTreeSet<u32>,
    /// The boxes whose keys come to DanyWhere, the others are grey.
    heard: std::collections::HashSet<String>,
}

fn does(exit: &Exit, action: &Action) -> bool {
    exit.steps.iter().any(|step| step.action == *action)
}

fn starts(exit: &Exit) -> bool {
    [
        Action::StartRecording,
        Action::StartInstruction,
        Action::StartSecret,
    ]
    .iter()
    .any(|action| does(exit, action))
}

impl Graph {
    fn of(kept: Arc<Kept>, platform: KeyPlatform, library: KeyboardImplementation) -> Self {
        let (mut idle, mut records) = (BTreeSet::from([REST]), BTreeSet::new());
        let mut open = vec![(REST, false)];
        while let Some((circle, recording)) = open.pop() {
            for exit in kept.made.workflow.exits.iter() {
                if exit.from != circle {
                    continue;
                }
                let stops =
                    does(exit, &Action::StopRecording) || does(exit, &Action::DiscardRecording);
                let after = starts(exit) || recording && !stops;
                let set = if after { &mut records } else { &mut idle };
                if set.insert(exit.to) {
                    open.push((exit.to, after));
                }
            }
        }
        assert!(idle.is_disjoint(&records));
        let heard =
            crate::workflow::registration::heard(&kept.values, &kept.made, platform, library);
        Self { kept, idle, heard }
    }

    fn exit(&self, circle: u32, on: On, key: &str) -> Option<&Exit> {
        self.kept.made.workflow.exits.iter().find(|exit| {
            exit.from == circle
                && exit.on == on
                && exit
                    .keys
                    .as_deref()
                    .is_some_and(|keys| identical_press(keys, key))
        })
    }

    /// The keys of `circle` drawn as heard.
    fn keys(&self, circle: u32) -> BTreeSet<String> {
        let exits = self.kept.made.workflow.exits.iter();
        exits
            .filter(|exit| exit.from == circle && exit.on == On::Press)
            .filter(|exit| self.heard.contains(&exit.id))
            .filter_map(|exit| exit.keys.clone())
            .collect()
    }
}

struct KeyDown {
    key: String,
    since: u64,
    passed: bool,
    /// Its press came to DanyWhere.
    heard: bool,
}

/// What the drawing says, one key after the other.
struct Drawn {
    /// The defaults' workflow and the other profile's.
    graphs: [Graph; 2],
    layer: usize,
    /// The circle without a recording each of them is in, or its recording
    /// came from.
    home: [u32; 2],
    /// The circle of the recording that runs, and whether it shows.
    recording: Option<(u32, bool)>,
    down: Vec<KeyDown>,
    opens: bool,
    did: Vec<String>,
    /// The keys the app in front gets, while no recording runs.
    reached: Vec<String>,
}

impl Drawn {
    fn graph(&self) -> &Graph {
        &self.graphs[self.layer]
    }

    fn circle(&self) -> u32 {
        self.recording.map_or(self.home[self.layer], |(at, _)| at)
    }

    fn take(&mut self, exit: &Exit) {
        let before = self.recording;
        let graph = &self.graphs[self.layer];
        let cuts = before.is_some() && does(exit, &Action::StartInstruction);
        let mut refused = false;
        let mut shows = before.is_some_and(|(_, shows)| shows);
        for step in &exit.steps {
            match step.action {
                Action::StartRecording | Action::StartInstruction | Action::StartSecret => {
                    if cuts && step.action == Action::StartRecording {
                        continue;
                    }
                    let name = match step.action {
                        Action::StartRecording => STARTS,
                        Action::StartInstruction => "start_instruction",
                        _ => "start_secret",
                    };
                    self.did.push(name.to_string());
                    shows = step.action != Action::StartSecret;
                    if !cuts && !self.opens {
                        self.did.push(REFUSED.to_string());
                        refused = true;
                    }
                }
                Action::RevealRecording => {
                    self.did.push("reveal_recording".to_string());
                    shows = true;
                }
                Action::StopRecording if !cuts => {
                    let Some(crate::workflow::Origin::Ends(end)) =
                        graph.kept.made.origins.get(&exit.id)
                    else {
                        panic!("an end without an end: {exit:?}");
                    };
                    self.did.push(format!("stop_recording as {end:?}"));
                }
                Action::DiscardRecording => self.did.push("discard_recording".to_string()),
                _ => {}
            }
        }
        if refused {
            self.recording = None;
        } else if graph.idle.contains(&exit.to) {
            self.recording = None;
            self.home[self.layer] = exit.to;
        } else {
            self.recording = Some((exit.to, shows));
        }
    }

    /// The hold times that pass until `now`.
    fn time(&mut self, now: u64) {
        loop {
            let circle = self.circle();
            let due = self
                .down
                .iter()
                .enumerate()
                .filter(|(_, down)| down.heard && !down.passed)
                .filter_map(|(at, down)| {
                    let exit = self.graph().exit(circle, On::Time, &down.key)?;
                    let ms = self.graph().kept.made.workflow.hold_ms_of(exit);
                    Some((down.since + ms, at, exit.clone()))
                })
                .min_by_key(|(due, ..)| *due);
            let Some((due, at, exit)) = due.filter(|(due, ..)| *due <= now) else {
                return;
            };
            let _ = due;
            self.down[at].passed = true;
            self.take(&exit);
        }
    }

    /// `key` goes down at `now`; `came` where a key no box here has came to
    /// DanyWhere all the same.
    fn press(&mut self, key: &str, now: u64, came: bool) {
        self.time(now);
        let circle = self.circle();
        let exit = self.graph().exit(circle, On::Press, key).cloned();
        let exit = exit.filter(|exit| self.graph().heard.contains(&exit.id));
        if exit.is_none() && self.recording.is_none() {
            self.reached.push(key.to_string());
        }
        self.down.push(KeyDown {
            key: key.to_string(),
            since: now,
            passed: false,
            heard: exit.is_some() || came,
        });
        if let Some(exit) = exit {
            self.take(&exit);
        }
    }

    /// Letting go of `key` leads on every circle that waits for it: the one
    /// that applies, the one the recording came from, and the other
    /// profile's.
    fn release(&mut self, key: &str, now: u64) {
        self.time(now);
        let at = self.down.iter().position(|down| down.key == key).unwrap();
        if !self.down.remove(at).heard {
            return;
        }
        for layer in 0..2 {
            if layer == self.layer && self.recording.is_none() {
                continue;
            }
            let exit = self.graphs[layer].exit(self.home[layer], On::Release, key);
            if let Some(exit) = exit.filter(|exit| exit.steps.is_empty()) {
                self.home[layer] = exit.to;
            }
        }
        if let Some(exit) = self.graph().exit(self.circle(), On::Release, key).cloned() {
            self.take(&exit);
        }
    }

    fn escape(&mut self) {
        match self.recording {
            Some((_, true)) => {
                self.did.push("cancel the recording".to_string());
                self.recording = None;
            }
            _ => self.reached.push("escape".to_string()),
        }
    }

    fn command(&mut self, name: &str) {
        let circle = self.circle();
        let exits = self.graph().kept.made.workflow.exits.iter();
        let exit = exits
            .filter(|exit| exit.from == circle && exit.on == On::Command)
            .find(|exit| exit.keys.as_deref() == Some(name))
            .cloned();
        if let Some(exit) = exit {
            self.take(&exit);
        }
    }
}

/// A workflow drawn at random on top of the factory's: one or two circles
/// without a recording, keys that lead between them, by a press, while held
/// or after a hold time, and dictations and instructions out of any of them
/// into any of them. `None` where the page doesn't take it.
fn random_workflow(
    numbers: &mut Numbers,
    settings: &AppSettings,
    platform: KeyPlatform,
) -> Option<(String, AppSettings)> {
    let known = known(settings, platform);
    let spoken = spoken_end(settings, platform)?;
    let pool = [
        SWITCH,
        "ctrl+f8",
        "ctrl+f7",
        "ctrl+alt+j",
        "t",
        "e",
        &known.key,
    ];
    let idle = [REST_, Target::New(1), Target::New(2)];
    let circles = 2 + numbers.below(2);
    let mut next = 10;
    let mut edits = Vec::new();
    // What a circle of a recording waits for: (circle, key) once each.
    let mut releases: BTreeSet<(usize, &str)> = BTreeSet::new();
    if numbers.below(4) == 0 {
        edits.push(Edit::SetTarget {
            exit: known.end.id.clone(),
            to: idle[1 + numbers.below(circles - 1)],
        });
    }
    for at in 0..circles {
        for key in pool {
            // Rest has the factory's keys, and no letter alone.
            if at == 0 && (key == known.key || key.len() == 1) || numbers.below(3) == 0 {
                continue;
            }
            let to = idle[numbers.below(circles)];
            next += 1;
            let new = Target::New(next);
            match numbers.below(8) {
                0..=2 => edits.push(exit(idle[at], On::Press, key, to)),
                3 => {
                    let other = (at + 1 + numbers.below(circles - 1)) % circles;
                    if !releases.insert((other, key)) {
                        continue;
                    }
                    edits.push(exit(idle[at], On::Press, key, idle[other]));
                    edits.push(exit(idle[other], On::Release, key, idle[at]));
                }
                4 => {
                    edits.push(doing(
                        exit(idle[at], On::Press, key, new),
                        &[Action::StartRecording],
                    ));
                    let first = numbers.below(pool.len());
                    for more in 0..1 + numbers.below(2) {
                        let end = pool[(first + more) % pool.len()];
                        let to = idle[numbers.below(circles)];
                        edits.push(ending(new, end, to, &known.end));
                    }
                }
                5 => edits.push(doing(
                    exit(idle[at], On::Press, key, Target::Circle(known.free)),
                    &[Action::StartRecording],
                )),
                6 => {
                    edits.push(doing(
                        exit(idle[at], On::Press, key, new),
                        &[Action::StartInstruction],
                    ));
                    let end = pool[numbers.below(pool.len())];
                    edits.push(ending(new, end, to, &spoken));
                }
                _ => {
                    let Edit::AddExit {
                        from,
                        keys,
                        ms,
                        to,
                        steps,
                        like,
                        ..
                    } = ending(new, key, to, &known.end)
                    else {
                        unreachable!()
                    };
                    if numbers.below(2) == 0 {
                        // Recorded while it is held.
                        edits.push(doing(
                            exit(idle[at], On::Press, key, new),
                            &[Action::StartRecording],
                        ));
                        edits.push(Edit::AddExit {
                            from,
                            on: On::Release,
                            keys,
                            ms,
                            to,
                            steps,
                            like,
                        });
                    } else {
                        // A tap leads back, held for long it leads on.
                        edits.push(exit(idle[at], On::Press, key, new));
                        edits.push(exit(new, On::Release, key, idle[at]));
                        edits.push(Edit::AddExit {
                            from: new,
                            on: On::Time,
                            keys: Some(key.to_string()),
                            ms: None,
                            to: idle[numbers.below(circles)],
                            steps: Vec::new(),
                            like: None,
                        });
                    }
                }
            }
        }
    }
    let named = format!("{edits:?}");
    let mut drawn = settings.clone();
    let edit = Edit::Several { edits };
    stored::edit_layer(&mut drawn, DEFAULT_PROFILE_ID, &edit, platform).ok()?;
    // Stored, and read again.
    stored::settle(&mut drawn, platform, None);
    let file = serde_json::to_string(&drawn).unwrap();
    let mut read: AppSettings = serde_json::from_str(&file).unwrap();
    stored::settle(&mut read, platform, None);
    let kept = KeptWorkflows::default().of(&read, platform, read.keyboard_implementation);
    (kept.runs && kept.has_states()).then_some((named, read))
}

/// The keys registered on `desk`.
fn registered(desk: &Desk) -> BTreeSet<String> {
    desk.keys().into_iter().collect()
}

/// What of `desk` isn't as `drawn` says after a step.
fn differs(desk: &mut Desk, drawn: &mut Drawn, busy: bool) -> Option<String> {
    let (did, says) = (desk.did(), std::mem::take(&mut drawn.did));
    if did != says {
        return Some(format!("did {did:?}, drawn is {says:?}"));
    }
    if desk.records() != drawn.recording.is_some() {
        return Some(format!(
            "a recording: {}, drawn: {:?}",
            desk.records(),
            drawn.recording
        ));
    }
    let (reached, says) = (desk.reached(), std::mem::take(&mut drawn.reached));
    let circle = drawn.circle();
    if drawn.recording.is_none() {
        if desk.circle() != circle {
            return Some(format!("in circle {}, drawn is {circle}", desk.circle()));
        }
        if reached != says {
            return Some(format!("the app in front got {reached:?}, not {says:?}"));
        }
        let is = registered(desk);
        let keys = drawn.graph().keys(circle);
        let missing: Vec<_> = keys
            .iter()
            .filter(|key| !is.iter().any(|other| identical_press(other, key)))
            .collect();
        let beside: Vec<_> = is
            .iter()
            .filter(|key| !keys.iter().any(|other| identical_press(other, key)))
            .filter(|key| {
                !drawn
                    .down
                    .iter()
                    .any(|down| identical_press(&down.key, key))
            })
            .collect();
        if !missing.is_empty() || !beside.is_empty() {
            return Some(format!(
                "circle {circle}, busy {busy}: {missing:?} isn't registered, {beside:?} is"
            ));
        }
    } else if drawn.recording.is_some_and(|(_, shows)| shows) {
        let is = registered(desk);
        let keys = drawn.graph().keys(circle);
        let missing: Vec<_> = keys
            .iter()
            .filter(|key| !is.iter().any(|other| identical_press(other, key)))
            .collect();
        if !missing.is_empty() {
            return Some(format!(
                "in the recording {circle}: {missing:?} isn't registered"
            ));
        }
        if keys.is_empty() && !drawn.down.iter().any(|down| down.heard) {
            return Some(format!("no key of the recording {circle} is heard"));
        }
    }
    None
}

/// The keys of `graph` drawn grey that a circle without a recording, or the
/// end of a recording, needs.
fn greys(graph: &Graph) -> Vec<String> {
    let exits = graph.kept.made.workflow.exits.iter();
    exits
        .filter(|exit| exit.on == On::Press && !graph.heard.contains(&exit.id))
        .filter(|exit| exit.keys.as_deref() != Some(crate::workflow::OTHER_KEY))
        .filter(|exit| exit.from != REST && !does(exit, &Action::DiscardRecording))
        .map(|exit| format!("{:?} in {}", exit.keys, exit.from))
        .collect()
}

/// `workflows` drawn at random for each system and library, `steps` keys
/// each: the differences to the drawing, and how many steps were looked at.
fn at_random(seed: u64, workflows: usize, steps: usize) -> (usize, Vec<String>) {
    let count = std::cell::Cell::new(0);
    let wrong = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let mut numbers = Numbers(seed ^ ((platform as u64) << 32) ^ ((library as u64) << 40));
        let settings = factory(platform, library);
        let own = vec![Edit::SetHoldMs { ms: 700 }];
        let settings = edited(&settings, WORK, own, platform);
        let known = known(&settings, platform);
        let (mut found, mut tried) = (0, 0);
        while found < workflows {
            tried += 1;
            assert!(tried < 400 * workflows, "{name}: the page took {found}");
            let Some((edits, settings)) = random_workflow(&mut numbers, &settings, platform) else {
                continue;
            };
            found += 1;
            let locked = (platform, library)
                == (KeyPlatform::Macos, KeyboardImplementation::HandyKeys)
                && numbers.below(3) == 0;
            let mut desk = if locked {
                Desk::locked(&settings)
            } else {
                Desk::new(&settings, platform, library)
            };
            let through = desk.shared.app().machine().1;
            let kept = |layer: Option<&str>| {
                let desk = Desk::new(&settings, platform, library);
                desk.profile_of(layer)
            };
            let mut drawn = Drawn {
                graphs: [
                    Graph::of(kept(None), platform, through),
                    Graph::of(kept(Some(WORK)), platform, through),
                ],
                layer: 0,
                home: [REST; 2],
                recording: None,
                down: Vec::new(),
                opens: true,
                did: Vec::new(),
                reached: Vec::new(),
            };
            let what = format!("{name}{}", if locked { ", locked" } else { "" });
            let grey = greys(&drawn.graphs[0]);
            if !grey.is_empty() {
                wrong
                    .borrow_mut()
                    .push(format!("{what}: grey {grey:?} in {edits}"));
                continue;
            }
            let keys = [
                SWITCH,
                "ctrl+f8",
                "ctrl+f7",
                "ctrl+alt+j",
                "t",
                "e",
                known.key.as_str(),
            ];
            let mut said = Vec::new();
            for _ in 0..steps {
                let key = keys[numbers.below(keys.len())];
                let is_down = drawn.down.iter().any(|down| down.key == key);
                let at_work = desk.state.stage == Stage::Processing;
                let now = desk.now;
                match numbers.below(24) {
                    0..=11 if !is_down => {
                        // A start pressed while a dictation is at work is
                        // remembered, which the tests after this one look at.
                        let circle = drawn.circle();
                        let started = drawn.graph().exit(circle, On::Press, key);
                        if at_work && started.is_some_and(starts) {
                            continue;
                        }
                        said.push(format!("{key} down"));
                        desk.press(key);
                        let came = desk.binding_of(key).is_some();
                        drawn.press(key, now + 40, came);
                    }
                    0..=15 if is_down => {
                        said.push(format!("{key} up"));
                        desk.release(key);
                        drawn.release(key, now + 5);
                    }
                    16 => {
                        said.push("time".into());
                        desk.until(now + HOLD_MS + 10);
                    }
                    17 if drawn.recording.is_none() => {
                        drawn.time(now);
                        drawn.layer = 1 - drawn.layer;
                        let to = (drawn.layer == 1).then_some(WORK);
                        said.push(format!("profile {to:?}"));
                        desk.profile(to);
                    }
                    18 => {
                        said.push("escape".into());
                        drawn.time(now + 40);
                        desk.escape();
                        drawn.escape();
                    }
                    19 => {
                        drawn.opens = !drawn.opens;
                        desk.shared.app().opens = drawn.opens;
                        said.push(format!("the microphone opens: {}", drawn.opens));
                    }
                    20 | 21 if at_work => {
                        said.push("finished".into());
                        desk.finish();
                    }
                    20 => {
                        desk.busy = !desk.busy;
                        said.push(format!("busy {}", desk.busy));
                    }
                    22 if !at_work => {
                        let name = [
                            crate::workflow::TOGGLE,
                            crate::workflow::TOGGLE_POST_PROCESS,
                        ][numbers.below(2)];
                        said.push(format!("command {name}"));
                        drawn.time(now + 40);
                        desk.from_outside(name);
                        drawn.command(name);
                    }
                    _ => continue,
                }
                drawn.time(desk.now);
                count.set(count.get() + 1);
                if let Some(differs) = differs(&mut desk, &mut drawn, at_work) {
                    wrong
                        .borrow_mut()
                        .push(format!("{what}: {said:?}: {differs}\n    in {edits}"));
                    break;
                }
            }
        }
    });
    (count.get(), wrong.into_inner())
}

impl Desk {
    /// The workflow of `layer` as the app has it.
    fn profile_of(&self, layer: Option<&str>) -> Arc<Kept> {
        let mut app = self.shared.app();
        app.layer = layer.map(str::to_string);
        app.kept()
    }
}

/// Every key does what is drawn in the circle one is in, and only that,
/// whatever was drawn and pressed before.
#[test]
fn any_workflow_and_any_keys_do_as_drawn() {
    let (looked, wrong) = at_random(0x1224_2026_0646, 12, 60);
    eprintln!("{looked} steps, {} differ", wrong.len());
    let some: Vec<_> = wrong.iter().take(6).collect();
    assert!(wrong.is_empty(), "{} of {looked}: {some:#?}", wrong.len());
}

/// The same, many more of them.
#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn any_workflow_and_any_keys_do_as_drawn_at_length() {
    let (looked, wrong) = at_random(0x0646_1224_2026, 400, 80);
    eprintln!("{looked} steps, {} differ", wrong.len());
    let some: Vec<_> = wrong.iter().take(6).collect();
    assert!(wrong.is_empty(), "{} of {looked}: {some:#?}", wrong.len());
}
