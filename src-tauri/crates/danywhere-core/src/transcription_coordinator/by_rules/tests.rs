//! The coordinator and the run by the rules on the app's whole way
//! ([`Desk`]): every short sequence of what a hand can do, on every system
//! with every keyboard library, twice: with the run by the rules reckoning
//! beside the coordinator, and with each of the two deciding at a desk of its
//! own, held against each other by what is carried out, what reaches the app
//! in front and the circle the workflow is in.

use std::collections::{BTreeMap, BTreeSet};

use super::super::by_rules::beside::Beside;
use super::super::by_rules::control::Control;
use super::workflow_states::{
    doing, edited, ending, everywhere, exit, exits, factory, known, staying, App, Desk, Shared,
    REST_, THREE, TWO, WORK,
};
use super::*;
use crate::append_text::KeyPlatform;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::edit::{Edit, Target};
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::{stored, Action, Exit, On, OTHER_KEY, REST, TOGGLE, TOGGLE_POST_PROCESS};

#[path = "told_tests.rs"]
pub(super) mod told;

#[path = "sent_tests.rs"]
mod sent;

impl Desk {
    /// The same desk, still at rest, where the run by the rules decides.
    pub(super) fn by_rules(mut self) -> Self {
        let app = self.shared.app().clone().by_rules();
        let runner = Shared::of(app);
        self.board = PhaseBoard::default();
        self.control = Some(Box::new(Control::new(runner, self.board.clone())));
        // As the app tells it at its start (`profile_sync::tell_the_rules`).
        self.command(Command::WorkflowChanged);
        self
    }

    /// A release's grace runs out, unless the hands are fast.
    pub(super) fn settles(&mut self) {
        if !self.fast {
            self.until(self.now + RELEASE_GRACE.as_millis() as u64 + 1);
        }
    }

    pub(super) fn phase(&self) -> DictationPhase {
        match &self.control {
            Some(control) => control.phase(),
            None => self.state.phase(),
        }
    }

    pub(super) fn next_deadline(&self) -> Option<(Instant, Step)> {
        match &self.control {
            Some(control) => control.rules.next_due().map(|at| (at, Step::TimePassed)),
            None => self.state.next_deadline(),
        }
    }
}

/// One thing a hand does.
#[derive(Debug, Clone, PartialEq)]
enum Does {
    /// So many ms pass, where hands are fast.
    Gap(u64),
    Press(String),
    Release(String),
    /// Nothing, past every hold time.
    Wait,
    Escape,
    /// The cross on the overlay.
    Cancel,
    Command(&'static str),
    /// The button of a field of DanyWhere's that dictates into itself.
    Field,
    /// The dictation at work is worked through.
    Worked,
    /// The way back to rest, from the tray's menu.
    ToRest,
    /// The application in front changes to one of the other profile, or back.
    Switch,
    /// The dictation at work goes on to its post-processing.
    PostProcesses,
    /// It hands its text to be put in and is done, before that is.
    HandsOver,
    /// A text handed over is in.
    PutIn,
    /// An update's install holds starts off, or lets them go again.
    Installs,
    /// The step at the next key panics.
    Breaks,
}

/// What the sequences may hold beside the keys.
#[derive(Clone, Copy, Default)]
struct With {
    escape: bool,
    command: bool,
    /// The other command as well.
    commands: bool,
    field: bool,
    /// Every dictation is worked on until it is said to be done.
    busy: bool,
    switch: bool,
    /// A dictation is worked on in its steps, and its text put in after it.
    steps: bool,
    /// An update may be being installed.
    installs: bool,
}

/// The sequences through both, and where they differ.
#[derive(Default)]
struct Compared {
    sequences: usize,
    alike: u32,
    /// By what each of the two did, the shortest sequence and how many.
    differ: BTreeMap<String, (usize, Vec<Does>)>,
    /// What the app was told otherwise, though the same was done.
    told: told::Found,
}

impl Compared {
    fn differs(&mut self, what: String, done: &[Does]) {
        let entry = self.differ.entry(what).or_insert((0, done.to_vec()));
        entry.0 += 1;
        if done.len() < entry.1.len() {
            entry.1 = done.to_vec();
        }
    }

    fn total(&self) -> usize {
        let did: usize = self.differ.values().map(|(times, _)| times).sum();
        did + self.told.total()
    }

    fn told(&self) -> String {
        let mut lines: Vec<String> = Vec::new();
        for (what, (times, shortest)) in &self.differ {
            lines.push(format!("{times} x {what}\n    {shortest:?}"));
        }
        format!(
            "{} sequences, {} effects alike, {} differ\n{}\n{}",
            self.sequences,
            self.alike,
            self.total(),
            lines.join("\n"),
            self.told.told()
        )
    }
}

/// The same keyboard at two desks.
struct Both {
    /// The coordinator decides, the rules reckon along.
    old: Desk,
    /// The rules decide.
    new: Desk,
    /// Where the app was told otherwise already, on the way here.
    known: BTreeSet<told::Kind>,
    /// A start waited for the end of the dictation at work.
    waited: bool,
}

impl Both {
    fn at(desk: &Desk, with: With) -> Self {
        let mut old = desk.on_its_own_board();
        old.busy = with.busy;
        old.may_be_taken_off = true;
        old.reported.beside = Beside::new(true);
        let new = old.clone().by_rules();
        let known = Default::default();
        let waited = false;
        Self {
            old,
            new,
            known,
            waited,
        }
    }

    fn each(&mut self, does: impl Fn(&mut Desk)) {
        does(&mut self.old);
        does(&mut self.new);
    }

    fn does(&mut self, does: &Does) {
        if matches!(does, Does::Worked | Does::HandsOver) {
            self.waited |= self.old.state.pending_press.is_some();
        }
        self.happens(does);
        self.each(told::asks);
    }

    fn happens(&mut self, does: &Does) {
        match does {
            Does::Gap(ms) => self.each(|desk| desk.until(desk.now + ms)),
            Does::Press(keys) => self.each(|desk| desk.press(keys)),
            Does::Release(keys) => self.each(|desk| desk.release(keys)),
            Does::Wait => self.each(|desk| desk.until(desk.now + 400)),
            Does::Escape => self.each(Desk::escape),
            Does::ToRest => self.each(|desk| desk.command(Command::ToRest)),
            Does::Cancel => self.each(|desk| {
                desk.until(desk.now + 60);
                desk.command(Command::Cancel);
            }),
            Does::Field => self.each(|desk| {
                desk.until(desk.now + 90);
                desk.toggled(TOGGLE);
            }),
            Does::Command(name) => self.each(|desk| {
                desk.until(desk.now + 90);
                desk.commanded(name);
            }),
            Does::Switch => self.each(|desk| {
                desk.until(desk.now + 60);
                let layer = desk.shared.app().front.clone();
                desk.profile(layer.is_none().then_some(WORK));
            }),
            Does::Worked => self.each(|desk| {
                desk.until(desk.now + if desk.fast { 0 } else { 90 });
                if matches!(desk.phase(), DictationPhase::Processing { .. }) {
                    desk.finish();
                }
            }),
            Does::PostProcesses => self.each(|desk| {
                desk.command(Command::FlowStep(FlowStep::PostProcessing));
            }),
            Does::HandsOver => self.each(|desk| {
                desk.command(Command::Inserting);
                desk.until(desk.now + 20);
                desk.finish();
            }),
            Does::Installs => self.each(|desk| {
                if desk.board.starts_held() {
                    desk.board.release_starts();
                } else {
                    desk.board.hold_starts_if_idle();
                }
            }),
            Does::Breaks => self.each(|desk| desk.shared.app().breaks = Some("workflow")),
            Does::PutIn => self.each(|desk| {
                desk.until(desk.now + 20);
                desk.command(Command::Inserted);
            }),
        }
    }

    /// How the two went apart, once whatever waits came to its end.
    fn differ(&self) -> Option<String> {
        let mut last = self.clone();
        last.each(|desk| desk.until(desk.now + 5_000));
        let mut old = last.old;
        old.command(Command::FlowStep(FlowStep::Transcribing));
        old.now += 1_000;
        old.command(Command::FlowStep(FlowStep::Transcribing));
        let beside = &old.reported.beside;
        if beside.differed > 0 {
            return beside.last.clone().map(|last| format!("beside: {last}"));
        }
        let mut new = last.new;
        assert_eq!(new.control.as_ref().unwrap().rules.torn, 0);
        let (circles, did) = ((old.circle(), new.circle()), (old.did(), new.did()));
        if did.0 != did.1 {
            return Some(format!(
                "did: the coordinator {:?}, the rules {:?}",
                did.0, did.1
            ));
        }
        // What showed once its key was held is never dropped but by a person.
        let showed = did.1.iter().position(|did| did == "reveal_recording");
        let dropped = showed.is_some_and(|at| {
            let mut next = did.1[at..].iter();
            next.find(|did| did.starts_with("discard") || did.starts_with("stop"))
                .is_some_and(|did| did.starts_with("discard"))
        });
        if dropped {
            return Some(format!("dropped though it showed: {:?}", did.1));
        }
        // The rules take only what does something now, today every key that
        // does something in some recording: more reaches the app, never less.
        let reached = (old.reached(), new.reached());
        let mut more = reached.1.iter();
        if !reached.0.iter().all(|key| more.any(|one| one == key)) {
            return Some(format!(
                "reached the app: the coordinator {:?}, the rules {:?}",
                reached.0, reached.1
            ));
        }
        (circles.0 != circles.1).then(|| format!("circles {circles:?}"))
    }
}

/// Every sequence of up to `longest` things over `keys`, from where `desk` is.
fn every(desk: &Desk, keys: &[String], longest: usize, with: With, found: &mut Compared) {
    let start = Both::at(desk, with);
    let mut done = Vec::new();
    go(
        start,
        keys,
        longest,
        with,
        &mut done,
        &mut Vec::new(),
        found,
    );
}

fn go(
    mut desk: Both,
    keys: &[String],
    longest: usize,
    with: With,
    done: &mut Vec<Does>,
    down: &mut Vec<String>,
    found: &mut Compared,
) {
    if !done.is_empty() {
        found.sequences += 1;
        if let Some(what) = desk.differ() {
            found.differs(what, done);
            return;
        }
        found.alike = found.alike.max(desk.old.reported.beside.alike);
        found.told.hold(&mut desk, done);
    }
    if done.len() == longest {
        return;
    }
    let mut next: Vec<Does> = Vec::new();
    if down.len() < 2 {
        let free = |key: &&String| !down.iter().any(|down| main(down) == main(key));
        next.extend(keys.iter().filter(free).cloned().map(Does::Press));
    }
    next.extend(down.iter().cloned().map(Does::Release));
    if !down.is_empty() && done.last() != Some(&Does::Wait) {
        next.push(Does::Wait);
    }
    if with.escape {
        next.push(Does::Escape);
        next.push(Does::Cancel);
    }
    if with.field {
        next.push(Does::Field);
    }
    if with.command {
        next.push(Does::Command(TOGGLE));
    }
    if with.commands {
        next.push(Does::Command(TOGGLE_POST_PROCESS));
    }
    if with.switch {
        next.push(Does::Switch);
    }
    if matches!(desk.old.phase(), DictationPhase::Processing { .. }) {
        next.push(Does::Worked);
        if with.steps {
            next.push(Does::PostProcesses);
            next.push(Does::HandsOver);
        }
    }
    if with.installs && !done.contains(&Does::Installs) {
        next.push(Does::Installs);
    }
    if with.steps && done.contains(&Does::HandsOver) && !done.contains(&Does::PutIn) {
        next.push(Does::PutIn);
    }
    for does in next {
        let mut desk = desk.clone();
        let before = down.clone();
        desk.does(&does);
        match &does {
            Does::Press(keys) => down.push(keys.clone()),
            Does::Release(keys) => down.retain(|down| down != keys),
            _ => {}
        }
        done.push(does);
        go(desk, keys, longest, with, done, down, found);
        done.pop();
        *down = before;
    }
}

/// The times between two things a fast hand does.
const GAPS: [u64; 6] = [5, 20, 40, 60, 100, 300];

/// How many sequences of two keys are played on one desk.
const MOST_OF_TWO: usize = 6_500;

/// `count` sequences by chance from `seed` of three to seven things over
/// `keys`, with any of [`GAPS`] between two, up to three keys down at once;
/// and every one of two keys with every gap, or a choice of about
/// [`MOST_OF_TWO`] of them.
fn fast(desk: &Desk, keys: &[String], with: With, seed: u64, count: usize, found: &mut Compared) {
    let mut start = Both::at(desk, with);
    start.each(|desk| desk.fast = true);
    let mut plays = |sequence: &[(u64, Does)]| {
        let mut both = start.clone();
        for (gap, does) in sequence {
            both.each(|desk| desk.until(desk.now + gap));
            both.does(does);
        }
        found.sequences += 1;
        let done: Vec<Does> = sequence
            .iter()
            .flat_map(|(gap, does)| [Does::Gap(*gap), does.clone()])
            .collect();
        match both.differ() {
            Some(what) => {
                found.differs(what, &done);
                found.told.what_went_is_kept(&both.new, &done);
            }
            None => found.told.hold(&mut both, &done),
        }
    };
    let mut numbers = Numbers(seed);
    let of_two = keys.len().pow(2) * GAPS.len().pow(3) * 3;
    let one_of = of_two.div_ceil(MOST_OF_TWO);
    for (a, b) in keys.iter().flat_map(|a| keys.iter().map(move |b| (a, b))) {
        for gaps in 0..GAPS.len().pow(3) {
            let gap = |at: u32| GAPS[gaps / GAPS.len().pow(at) % GAPS.len()];
            let (down, up) = (
                |keys: &String| Does::Press(keys.clone()),
                |keys: &String| Does::Release(keys.clone()),
            );
            let mut orders = vec![[down(a), up(a), down(b), up(b)]];
            if main(a) != main(b) {
                orders.push([down(a), down(b), up(a), up(b)]);
                orders.push([down(a), down(b), up(b), up(a)]);
            }
            for order in orders {
                if numbers.below(one_of) != 0 {
                    continue;
                }
                let mut sequence: Vec<(u64, Does)> = Vec::new();
                for (at, does) in order.into_iter().enumerate() {
                    let gap = if at == 0 { 50 } else { gap(at as u32 - 1) };
                    sequence.push((gap, does));
                }
                plays(&sequence);
            }
        }
    }
    for _ in 0..count {
        let mut down: Vec<String> = Vec::new();
        let mut sequence = Vec::new();
        for _ in 0..3 + numbers.below(5) {
            let gap = GAPS[numbers.below(GAPS.len())];
            let mut next: Vec<Does> = down.iter().cloned().map(Does::Release).collect();
            if down.len() < 3 {
                let free = |key: &&String| !down.iter().any(|down| main(down) == main(key));
                next.extend(keys.iter().filter(free).cloned().map(Does::Press));
            }
            if with.escape {
                next.push(Does::Escape);
            }
            if with.busy {
                next.push(Does::Worked);
            }
            let does = next.swap_remove(numbers.below(next.len()));
            match &does {
                Does::Press(keys) => down.push(keys.clone()),
                Does::Release(keys) => down.retain(|down| down != keys),
                _ => {}
            }
            sequence.push((gap, does));
        }
        plays(&sequence);
    }
}

fn main(keys: &str) -> &str {
    keys.rsplit('+').next().unwrap_or(keys)
}

/// Step 4: fast hands. What they do beyond this is not played: more than two
/// keys with every gap, and the sequences by chance are a choice.
fn compare_fast(with: With, made: impl Fn(AppSettings, KeyPlatform) -> AppSettings) -> usize {
    const SEED: u64 = 0x0799_2027_1227;
    let what = format!("fast, by seed {SEED:#x}");
    on_each(&what, made, |desk, found| {
        fast(desk, &keys_of(desk), with, SEED, 1_500, found)
    })
}

/// Not in every run: what is meant to differ at a few milliseconds shows here
/// too, and `side_by_side::proof::fast_hands_*` sorts it out.
#[test]
#[ignore = "for a look at the words the app is told; side_by_side compares fast hands"]
fn fast_hands_on_the_factory_s_keys() {
    let with = With {
        escape: true,
        busy: true,
        ..KEYS_ALONE
    };
    println!("{} apart", compare_fast(with, |settings, _| settings));
}

/// The combinations the workflow of `desk` presses, and one it doesn't know.
fn keys_of(desk: &Desk) -> Vec<String> {
    let kept = desk.shared.app().kept();
    let mut keys: Vec<String> = Vec::new();
    for exit in &kept.made.workflow.exits {
        let Some(named) = exit.keys.as_ref().filter(|_| exit.on == On::Press) else {
            continue;
        };
        if named != OTHER_KEY && !keys.contains(named) {
            keys.push(named.clone());
        }
    }
    keys.push("ctrl+f7".to_string());
    keys
}

/// The desk of each system with each library, whose settings `made` makes.
fn desks(made: impl Fn(AppSettings, KeyPlatform) -> AppSettings) -> Vec<(String, Desk)> {
    let desks = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        let settings = made(factory(platform, library), platform);
        let desk = Desk::new(&settings, platform, library);
        desks.borrow_mut().push((name.to_string(), desk));
    });
    desks.into_inner()
}

/// Every sequence on the desk of each system with each library, whose
/// settings `made` makes; how many went apart.
fn compare(
    longest: usize,
    with: With,
    made: impl Fn(AppSettings, KeyPlatform) -> AppSettings,
) -> usize {
    let more = std::env::var("DANYWHERE_LONGER").ok();
    let longest = longest + more.and_then(|more| more.parse().ok()).unwrap_or(0);
    let what = format!("up to {longest} long");
    on_each(&what, made, |desk, found| {
        every(desk, &keys_of(desk), longest, with, found)
    })
}

/// How many desks play beside each other.
const AT_ONCE: usize = 3;

/// `plays` on the desk of each system with each library, beside each other;
/// how many sequences went apart. With `DANYWHERE_ON` set only where the name
/// holds it: "macos with handy-keys", or "linux" for both.
fn on_each(
    what: &str,
    made: impl Fn(AppSettings, KeyPlatform) -> AppSettings,
    plays: impl Fn(&Desk, &mut Compared) + Sync,
) -> usize {
    let only = std::env::var("DANYWHERE_ON").unwrap_or_default();
    let mut desks = desks(made);
    desks.retain(|(name, _)| name.contains(&only));
    let mut all: Vec<(String, Compared)> = Vec::new();
    while !desks.is_empty() {
        let few: Vec<_> = desks.drain(..desks.len().min(AT_ONCE)).collect();
        all.extend(std::thread::scope(|scope| {
            let plays = &plays;
            let each = few.into_iter().map(|(name, desk)| {
                scope.spawn(move || {
                    let mut found = Compared::default();
                    plays(&desk, &mut found);
                    (name, found)
                })
            });
            let each: Vec<_> = each.collect();
            each.into_iter()
                .map(|one| one.join().unwrap())
                .collect::<Vec<_>>()
        }));
    }
    let mut told = String::new();
    let (mut played, mut differ) = (0, 0);
    for (name, found) in &all {
        told += &format!("{what}, {name}: {}\n", found.told());
        played += found.sequences;
        differ += found.total();
    }
    println!("{told}{what}: {played} sequences played, {differ} apart");
    differ
}

fn on_the_defaults(
    edits: impl Fn(&AppSettings, KeyPlatform) -> Vec<Edit>,
) -> impl Fn(AppSettings, KeyPlatform) -> AppSettings {
    move |settings, platform| {
        let edits = edits(&settings, platform);
        edited(&settings, DEFAULT_PROFILE_ID, edits, platform)
    }
}

const KEYS_ALONE: With = With {
    escape: false,
    command: false,
    commands: false,
    field: false,
    busy: false,
    switch: false,
    steps: false,
    installs: false,
};

/// Step 1: a key that switches to a named state and back, and the others.
#[test]
fn step_1_a_key_that_only_switches() {
    let switching = on_the_defaults(|_, _| {
        const KEY: &str = "alt+f9";
        vec![
            exit(REST_, On::Press, KEY, TWO),
            exit(TWO, On::Press, KEY, REST_),
        ]
    });
    assert_eq!(compare(3, KEYS_ALONE, switching), 0);
}

/// Step 2: a dictation out of a state a key leads to, back in that state.
#[test]
fn step_2_a_dictation_out_of_another_state() {
    let staying = on_the_defaults(|settings, platform| {
        let known = known(settings, platform);
        staying(&known, "f8", "f8")
    });
    assert_eq!(compare(4, KEYS_ALONE, staying), 0);
}

/// Step 3: the factory's workflow, instruction and all.
#[test]
fn step_3_the_factory_s_workflow() {
    assert_eq!(compare(4, KEYS_ALONE, |settings, _| settings), 0);
}

/// The settings with `values` as the defaults.
fn with_values(values: ProfileValues, settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    let mut settings = AppSettings {
        default_values: None,
        profiles: Vec::new(),
        ..settings
    };
    values.apply_to(&mut settings);
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    crate::profiles::ensure_profiles(&mut settings);
    stored::settle(&mut settings, platform, None);
    settings
}

pub(super) fn the_user_s(settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    let mut values = crate::workflow::tests::users_keys::users_keys();
    values.workflow = None;
    with_values(values, settings, platform)
}

/// Step 3: the user's keys.
#[test]
fn step_3_the_user_s_keys() {
    assert_eq!(compare(3, KEYS_ALONE, the_user_s), 0);
}

/// Step 4: the user's keys, cancelling and a command from outside.
#[test]
fn step_4_the_user_s_keys_and_cancelling() {
    let with = With {
        escape: true,
        command: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(3, with, the_user_s), 0);
}

/// Step 4: the user's keys while the last dictation is worked on.
#[test]
fn step_4_the_user_s_keys_while_a_dictation_is_worked_on() {
    let with = With {
        escape: true,
        busy: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(3, with, the_user_s), 0);
}

/// The user's keys as the defaults, and a profile with the factory's.
fn the_user_s_and_the_factory_s(settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    let values = ProfileValues::from_settings(&settings);
    let mut settings = the_user_s(settings, platform);
    let other = |values_of: &mut ProfileValues| *values_of = values.clone();
    let work = crate::profiles::profile_for_test(&settings, WORK, "Work", other);
    settings.profiles.push(work);
    stored::settle(&mut settings, platform, None);
    settings
}

/// Step 4: the user's keys, and the other profile has the factory's.
#[test]
fn step_4_the_user_s_keys_and_another_profile() {
    let with = With {
        switch: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(3, with, the_user_s_and_the_factory_s), 0);
}

const TAPPED: &str = "alt+space";

/// Step 1 and 2: the user's example, ⌥Space tapped and back, and there Space
/// alone dictates.
#[test]
fn step_2_the_user_s_example() {
    assert_eq!(compare(4, KEYS_ALONE, on_the_defaults(the_example)), 0);
}

fn the_example(settings: &AppSettings, platform: KeyPlatform) -> Vec<Edit> {
    let known = known(settings, platform);
    let mut edits = without_key(settings, platform, TAPPED);
    edits.extend(vec![
        exit(REST_, On::Press, TAPPED, TWO),
        exit(TWO, On::Press, TAPPED, REST_),
        doing(
            exit(TWO, On::Press, "space", THREE),
            &[Action::StartRecording],
        ),
        ending(THREE, "space", TWO, &known.end),
    ]);
    edits
}

/// The same key as a start that shows, ended by its next press.
#[test]
fn step_2_the_user_s_example_as_a_start() {
    let example = on_the_defaults(|settings, platform| {
        let known = known(settings, platform);
        let mut edits = without_key(settings, platform, TAPPED);
        edits.extend(vec![
            doing(
                exit(REST_, On::Press, TAPPED, TWO),
                &[Action::StartRecording],
            ),
            ending(TWO, TAPPED, REST_, &known.end),
        ]);
        edits
    });
    assert_eq!(compare(4, KEYS_ALONE, example), 0);
}

/// The edits that take every exit at rest away that `keys` presses.
fn without_key(settings: &AppSettings, platform: KeyPlatform, keys: &str) -> Vec<Edit> {
    let of_it = |exit: &Exit| {
        let named = exit.keys.as_deref();
        exit.from == REST && named.is_some_and(|named| crate::key_sides::same_press(named, keys))
    };
    let exits = exits(settings, platform).into_iter();
    exits
        .filter(of_it)
        .map(|exit| Edit::RemoveExit { exit: exit.id })
        .collect()
}

/// Step 4: the button of a field of DanyWhere's own.
#[test]
fn step_4_the_field_that_dictates_into_itself() {
    let with = With {
        field: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(3, with, |settings, _| settings), 0);
}

/// Step 4: Escape and a command from outside.
#[test]
fn step_4_cancelling_and_commands() {
    let with = With {
        escape: true,
        command: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(3, with, |settings, _| settings), 0);
}

/// Step 2 and 4: keys while the last dictation is worked on.
#[test]
fn step_4_while_a_dictation_is_worked_on() {
    let with = With {
        escape: true,
        busy: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(4, with, |settings, _| settings), 0);
}

/// Step 4: only commands from outside, while the last dictation is worked on.
#[test]
fn step_4_commands_while_a_dictation_is_worked_on() {
    let with = With {
        command: true,
        commands: true,
        busy: true,
        ..KEYS_ALONE
    };
    let differ = on_each(
        "commands alone",
        |settings, _| settings,
        |desk, found| every(desk, &[], 7, with, found),
    );
    assert_eq!(differ, 0);
}

/// A dictation, which is worked on from then on: F1 held and let go of, or,
/// where the system can't hand a held key back that types, ⌃F1 and a command.
fn after_a_dictation(desk: &Desk, with: With) -> Both {
    let mut both = Both::at(desk, with);
    let ways: [&str; 2] = ["+f1 wait -f1", "ctrl+f1 toggle"];
    for does in read(ways[usize::from(!holds_f_keys(desk))]) {
        both.does(&does);
    }
    both.each(|desk| assert!(matches!(desk.phase(), DictationPhase::Processing { .. })));
    both
}

/// Whether F1 and F2 alone are hold shortcuts at `desk`.
fn holds_f_keys(desk: &Desk) -> bool {
    let app = desk.shared.app();
    let mut registered = app.registered.values();
    registered.any(|one| one.current_binding == "f1")
}

/// How `line`, words apart by blanks, is played: a key goes down (`+f1`), up
/// (`-f1`) or is tapped, or `wait`, `toggle`, `worked`, `switch` and `rest`.
fn read(line: &str) -> Vec<Does> {
    let one = |word: &str| match word {
        "wait" => vec![Does::Wait],
        "toggle" => vec![Does::Command(TOGGLE)],
        "worked" => vec![Does::Worked],
        "switch" => vec![Does::Switch],
        "rest" => vec![Does::ToRest],
        word if word.starts_with('+') => vec![Does::Press(word[1..].into())],
        word if word.starts_with('-') => vec![Does::Release(word[1..].into())],
        word => vec![Does::Press(word.into()), Does::Release(word.into())],
    };
    line.split(' ').flat_map(one).collect()
}

/// While a dictation is worked on, a start waits, and what asks for it again
/// takes it back: its key, which ends nothing in this workflow, as well as the
/// command. And the recording that began ends with that key's release, where it
/// was held. Each with how many recordings begin.
#[test]
fn a_start_that_waits_is_taken_back_by_what_asks_for_it_again() {
    const LINES: [(&str, usize); 21] = [
        ("ctrl+f1 worked", 1),
        ("ctrl+f1 ctrl+f1 worked", 0),
        ("ctrl+f1 +ctrl+f1 worked", 0),
        ("ctrl+f1 +ctrl+f1 worked -ctrl+f1", 0),
        ("ctrl+f1 ctrl+f1 ctrl+f1 worked", 1),
        ("ctrl+f1 ctrl+f9 ctrl+f1 worked", 0),
        ("ctrl+f1 f2 ctrl+f1 worked", 0),
        ("toggle +ctrl+f1 worked", 0),
        ("toggle ctrl+f1 worked", 0),
        ("toggle +ctrl+f1 toggle worked", 1),
        ("toggle ctrl+f1 ctrl+f1 worked", 1),
        ("ctrl+f1 toggle worked", 0),
        ("+f2 wait -f2 worked", 0),
        ("+f2 wait worked", 1),
        ("ctrl+f1 +f2 wait -f2 worked", 1),
        // The last dictation's key is on the same main key.
        ("worked +ctrl+f1 ctrl+f3 wait -ctrl+f1", 1),
        ("worked +ctrl+f1 f3 wait -ctrl+f1", 1),
        ("worked +ctrl+f1 wait -ctrl+f1", 1),
        ("+ctrl+f1 wait worked -ctrl+f1", 1),
        ("+ctrl+f1 wait worked ctrl+f3 -ctrl+f1", 1),
        ("+ctrl+f1 wait -ctrl+f1 worked", 1),
    ];
    let differ = on_each(
        "a start that waits",
        super::by_state::many_keys,
        |desk, found| {
            let with = With {
                busy: true,
                ..KEYS_ALONE
            };
            for (line, begins) in LINES {
                let mut both = after_a_dictation(desk, with);
                both.each(|desk| {
                    desk.did();
                });
                let done = read(line);
                done.iter().for_each(|does| both.does(does));
                found.sequences += 1;
                let began = |desk: &Desk| {
                    let did = desk.clone().did();
                    let starts =
                        |did: &&String| matches!(did.as_str(), "start_recording" | "start_secret");
                    did.iter().filter(starts).count()
                };
                if holds_f_keys(desk) || !line.contains("+f2") {
                    assert_eq!(began(&both.old), begins, "today: {line}");
                }
                if let Some(what) = both.differ() {
                    found.differs(what, &done);
                }
            }
        },
    );
    assert_eq!(differ, 0);
}

/// The user's keys: a dictation held on Space, or where the system can't hand
/// that back on ⌃Space, then one on ⌃Space with an instruction, which ends as
/// it goes up. The key of the one before is on the same main key.
#[test]
fn a_dictation_held_on_the_main_key_of_the_one_before_ends_with_its_release() {
    let ends = "+ctrl+space tab wait -ctrl+space worked";
    let lines = [
        format!("worked {ends}"),
        format!("worked {}", ends.replace("tab", "ctrl+tab")),
        format!("worked {}", ends.replace(" tab", "")),
        format!("worked {}", ends.replace("tab wait", "wait tab")),
        "+ctrl+space wait worked tab wait -ctrl+space worked".to_string(),
        "+ctrl+space worked tab wait -ctrl+space worked".to_string(),
        "+ctrl+space tab wait worked -ctrl+space worked".to_string(),
        "+ctrl+space wait worked -ctrl+space worked".to_string(),
        "+ctrl+space worked wait -ctrl+space worked".to_string(),
        "worked +ctrl+return tab wait -ctrl+return worked".to_string(),
    ];
    let differ = on_each("held on the same main key", the_user_s, |desk, found| {
        let with = With {
            busy: true,
            ..KEYS_ALONE
        };
        for before in [
            "+space wait -space",
            "+return wait -return",
            "ctrl+space space",
        ] {
            for line in &lines {
                let mut both = Both::at(desk, with);
                read(before).iter().for_each(|does| both.does(does));
                let done = read(line);
                done.iter().for_each(|does| both.does(does));
                found.sequences += 1;
                if let Some(what) = both.differ() {
                    let done = [read(before), done].concat();
                    found.differs(what, &done);
                }
            }
        }
    });
    assert_eq!(differ, 0);
}

/// A service starts a dictation, which belongs to no workflow: ⌃⇥ goes on to
/// its instruction as ⇥ does, where ⌃Space holds one, and the keys end it that
/// end any.
#[test]
fn a_service_s_dictation_hears_the_keys_of_one_in_the_workflow() {
    const LINES: [&str; 8] = [
        "ctrl+tab space",
        "+ctrl+tab wait -ctrl+tab",
        "tab ctrl+tab return",
        "shift+tab shift+return",
        "alt+tab space",
        "ctrl+space ctrl+f7 space",
        "ctrl+return space",
        "return worked ctrl+space ctrl+tab space",
    ];
    let differ = on_each("a service's dictation", the_user_s, |desk, found| {
        for line in LINES {
            let mut both = Both::at(desk, KEYS_ALONE);
            both.each(|desk| {
                desk.until(desk.now + 90);
                desk.command(Command::StartLocked {
                    binding_id: "start_key:start".to_string(),
                });
            });
            let done = read(line);
            done.iter().for_each(|does| both.does(does));
            found.sequences += 1;
            if let Some(what) = both.differ() {
                found.differs(format!("{what}, {line}"), &done);
            }
        }
    });
    assert_eq!(differ, 0);
}

/// A workflow drawn on macOS, where ⌃X records secretly until its hold time
/// passed: where the key isn't held back its recording shows at once, and
/// another key meanwhile neither drops it nor starts another one.
#[test]
fn a_recording_drawn_secret_that_shows_is_not_dropped_by_another_key() {
    const LINES: [&str; 6] = [
        "+ctrl+x ctrl+space -ctrl+x",
        "+ctrl+x ctrl+space wait -ctrl+x",
        "+ctrl+x ctrl+f7 wait -ctrl+x",
        "+ctrl+x tab wait -ctrl+x",
        "+ctrl+x wait ctrl+space -ctrl+x",
        "ctrl+x ctrl+space ctrl+space",
    ];
    let mut settings = factory(KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let hold = crate::end_keys::EndKey {
        id: "x".to_string(),
        shortcut: "ctrl+x".to_string(),
        ..Default::default()
    };
    settings.hold_keys = vec![hold];
    let values = ProfileValues::from_settings(&settings);
    let drawn = with_values(values, settings, KeyPlatform::Macos);
    // A change of one's own, so that it stays elsewhere as it is drawn.
    let edits = vec![
        exit(REST_, On::Press, "ctrl+alt+f9", TWO),
        exit(TWO, On::Press, "ctrl+alt+f9", REST_),
    ];
    let drawn = edited(&drawn, DEFAULT_PROFILE_ID, edits, KeyPlatform::Macos);
    let made = |settings: AppSettings, platform| {
        let mut there = AppSettings {
            keyboard_implementation: settings.keyboard_implementation,
            ..drawn.clone()
        };
        stored::settle(&mut there, platform, None);
        there
    };
    let differ = on_each("drawn secret", made, |desk, found| {
        for line in LINES {
            let mut both = Both::at(desk, KEYS_ALONE);
            let done = read(line);
            done.iter().for_each(|does| both.does(does));
            found.sequences += 1;
            if let Some(what) = both.differ() {
                found.differs(what, &done);
            }
        }
    });
    assert_eq!(differ, 0);
}

/// The way back to rest, asked for while a start waits, takes that back, whether
/// a key or a command asked for it, its key is up, down or just let go of.
#[test]
fn no_start_that_waited_begins_once_the_way_back_to_rest_was_asked_for() {
    const LINES: [&str; 8] = [
        "key key key rest worked",
        "key key +key wait -key rest worked",
        "key key +key wait rest worked -key",
        "key key +key rest -key worked",
        "key key toggle rest worked",
        "key key key rest key worked",
        "key key rest key worked key",
        "key rest key worked",
    ];
    for made in [|settings: AppSettings, _| settings, the_user_s] {
        let differ = on_each("the way back to rest", made, |desk, found| {
            let with = With {
                busy: true,
                ..KEYS_ALONE
            };
            let app = desk.shared.app();
            let start = app.keys().start_keys[0].shortcut.clone();
            drop(app);
            for line in LINES {
                let mut both = Both::at(desk, with);
                both.each(|desk| desk.fast = true);
                let done = read(&line.replace("key", &start));
                for does in &done {
                    both.each(|desk| desk.until(desk.now + 60));
                    both.does(does);
                }
                found.sequences += 1;
                if let Some(what) = both.differ() {
                    found.differs(what, &done);
                }
            }
        });
        assert_eq!(differ, 0);
    }
}

/// While a key holds a recording, the system reports another combination on it
/// down and up, as with ⇧ tapped meanwhile: only the key's own release ends it.
/// Where the other one is a key of the workflow too (the factory's on Linux),
/// today's flow forgets which key holds, and the recording runs on. Our own
/// library reports nothing of a combination on a key that is down.
#[test]
fn another_combination_on_the_key_that_holds_ends_nothing() {
    const PAIRS: [(&str, &str); 3] = [
        ("ctrl+return", "ctrl+shift+return"),
        ("ctrl+space", "ctrl+shift+space"),
        ("ctrl+alt+space", "ctrl+alt+shift+space"),
    ];
    const LINES: [&str; 3] = [
        "+held wait +other -other -held",
        "+held wait +other -other wait -held",
        "+held +other -other wait -held",
    ];
    for made in [|settings: AppSettings, _| settings, the_user_s] {
        let differ = on_each("another combination", made, |desk, found| {
            let (platform, library) = desk.shared.app().machine();
            let on = format!("{platform:?} with {library:?}");
            let ours = library == KeyboardImplementation::HandyKeys;
            for (held, other) in PAIRS {
                for line in LINES {
                    let mut both = Both::at(desk, KEYS_ALONE);
                    let line = match ours {
                        true => line.replace("+other -other ", ""),
                        false => line.replace("other", other),
                    };
                    let line = line.replace("held", held);
                    let done = read(&line);
                    let (last, before) = done.split_last().unwrap();
                    before.iter().for_each(|does| both.does(does));
                    let [today, new] = [&both.old, &both.new].map(|desk| desk.records());
                    assert_eq!(new, today, "{on}, until then: {line}");
                    both.does(last);
                    assert!(!both.new.records(), "{on}, it ends: {line}");
                    found.sequences += 1;
                    let runs_on = new && both.old.records();
                    assert!(!runs_on || other == "ctrl+alt+shift+space", "{on}: {line}");
                    if let Some(what) = both.differ().filter(|_| !runs_on) {
                        found.differs(what, &done);
                    }
                }
            }
        });
        assert_eq!(differ, 0);
    }
}

/// ⌥F9 leads to a state that waits for its release, which leads on to a named
/// one, so ⌥F9 is held where nothing is recorded.
fn a_switch_with_its_own_release(_: &AppSettings, _: KeyPlatform) -> Vec<Edit> {
    const KEY: &str = "alt+f9";
    vec![
        exit(REST_, On::Press, KEY, TWO),
        exit(TWO, On::Release, KEY, THREE),
        exit(THREE, On::Press, KEY, REST_),
    ]
}

/// The user's keys with [`a_switch_with_its_own_release`].
fn the_user_s_with_a_switch(settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    on_the_defaults(a_switch_with_its_own_release)(the_user_s(settings, platform), platform)
}

/// The key that goes on to the instruction, with the modifier of a key that is
/// held where nothing is recorded, is another key: in a recording it does
/// nothing. Only the modifiers of a key that holds a recording count.
#[test]
fn the_modifier_of_a_key_that_only_switches_goes_with_no_instruction() {
    const LINES: [&str; 5] = [
        "+ctrl+space alt+tab wait -ctrl+space",
        "ctrl+space alt+tab space",
        "ctrl+return alt+tab wait return",
        "ctrl+space ctrl+tab space",
        "alt+f9 alt+tab alt+f9",
    ];
    let made = the_user_s_with_a_switch;
    let differ = on_each("the modifier of a switch", made, |desk, found| {
        for line in LINES {
            let mut both = Both::at(desk, KEYS_ALONE);
            let done = read(line);
            done.iter().for_each(|does| both.does(does));
            found.sequences += 1;
            if let Some(what) = both.differ() {
                found.differs(format!("{what}, {line}"), &done);
            }
        }
    });
    assert_eq!(differ, 0);
}

/// `keys` with the modifiers of `down` taken off, where it has them all.
fn without_modifiers_of(down: &str, keys: &str) -> Option<String> {
    let mut parts: Vec<&str> = keys.split('+').collect();
    let main = parts.pop()?;
    let (modifiers, _) = down.rsplit_once('+')?;
    for modifier in modifiers.split('+') {
        let at = parts.iter().position(|part| *part == modifier)?;
        parts.remove(at);
    }
    parts.push(main);
    Some(parts.join("+"))
}

/// During a recording, whatever began it and whatever was pressed since, no
/// combination is registered that is neither drawn nor registered today: it
/// would do something nobody drew, and the app in front would miss it. One
/// drawn with the modifiers of a combination still down is as good as drawn.
#[test]
fn a_recording_registers_no_combination_nobody_drew() {
    let same = crate::key_sides::identical_press;
    for made in [
        |settings: AppSettings, _| settings,
        the_user_s_with_a_switch,
    ] {
        let differ = on_each("nobody drew", made, |desk, found| {
            let drawn = keys_of(desk);
            let mut look = |both: &Both, down: &[&str], way: &str| {
                found.sequences += 1;
                if !(both.old.records() && both.new.records()) {
                    return;
                }
                let today = both.old.keys();
                let is_known = |combo: &str| {
                    let mut known = drawn.iter().chain(&today);
                    known.any(|one| same(one, combo))
                };
                let foreign = both.new.keys();
                let foreign = foreign.iter().filter(|combo| {
                    let mut plain = down
                        .iter()
                        .filter_map(|down| without_modifiers_of(down, combo));
                    !is_known(combo) && !plain.any(|plain| is_known(&plain))
                });
                for combo in foreign {
                    found.differs(format!("{combo}, nobody drew it"), &read(way));
                }
            };
            for first in &drawn {
                let begins = [
                    (format!("+{first}"), vec![first.as_str()]),
                    (first.clone(), vec![]),
                    (format!("toggle {first}"), vec![]),
                ];
                for (begin, down) in begins {
                    let mut both = Both::at(desk, KEYS_ALONE);
                    read(&begin).iter().for_each(|does| both.does(does));
                    look(&both, &down, &begin);
                    for next in drawn.iter().filter(|next| *next != first) {
                        let mut both = both.clone();
                        both.does(&Does::Press(next.clone()));
                        let mut down = down.clone();
                        down.push(next);
                        look(&both, &down, &format!("{begin} +{next}"));
                        both.does(&Does::Release(next.clone()));
                        down.pop();
                        look(&both, &down, &format!("{begin} {next}"));
                    }
                }
            }
        });
        assert_eq!(differ, 0);
    }
}

/// Two start keys while a dictation is worked on, the factory's and one drawn:
/// the first one's start waits, and the other one does nothing.
#[test]
fn of_two_start_keys_the_first_one_waits() {
    const SECOND: &str = "ctrl+alt+f8";
    const LINES: [&str; 8] = [
        "start start second first worked",
        "start start first second worked",
        "start start second second worked",
        "start start second first first worked",
        "start start second first second worked",
        "start start second worked first",
        "start start first second first worked",
        "start start second toggle worked",
    ];
    let made = on_the_defaults(|settings, platform| {
        let free = Target::Circle(known(settings, platform).free);
        let start = exit(REST_, On::Press, SECOND, free);
        vec![doing(start, &[Action::StartRecording])]
    });
    let differ = on_each("two start keys", made, |desk, found| {
        let with = With {
            busy: true,
            ..KEYS_ALONE
        };
        let platform = desk.shared.app().platform;
        let key = known(&desk.shared.app().settings.clone(), platform).key;
        for line in LINES {
            let mut both = Both::at(desk, with);
            let line = line.replace("second", SECOND).replace("start", &key);
            let done = read(&line.replace("first", &key));
            done.iter().for_each(|does| both.does(does));
            found.sequences += 1;
            if let Some(what) = both.differ() {
                found.differs(what, &done);
            }
        }
    });
    assert_eq!(differ, 0);
}

/// ⌃X starts a dictation while the last one is worked on, and goes up with
/// another app in front, in whose profile it starts one too, whose recording
/// its release doesn't end: what its release means there counts.
#[test]
fn a_start_that_waits_goes_by_the_profile_in_front_if_that_knows_its_key() {
    const LINES: [&str; 7] = [
        "+ctrl+x wait switch -ctrl+x worked",
        "+ctrl+x switch wait -ctrl+x worked",
        "+ctrl+x wait switch worked -ctrl+x",
        "+ctrl+x wait switch switch -ctrl+x worked",
        "switch +ctrl+x wait switch -ctrl+x worked",
        "switch +ctrl+x wait -ctrl+x worked",
        "switch +ctrl+x wait switch worked -ctrl+x",
    ];
    let made = |settings: AppSettings, platform: KeyPlatform| {
        let mut values = ProfileValues::from_settings(&settings);
        let key = |id: &str, shortcut: &str| crate::end_keys::EndKey {
            id: id.to_string(),
            shortcut: shortcut.to_string(),
            ..Default::default()
        };
        values.hold_keys = vec![key("x", "ctrl+x")];
        values.end_keys = vec![key("press", "ctrl+space"), key("enter", "return")];
        let settings = with_values(values, settings, platform);
        let mut all = exits(&settings, platform).into_iter();
        let ends = all.find(|exit| {
            let mut steps = exit.steps.iter();
            exit.on == On::Release
                && exit.keys.as_deref() == Some("ctrl+x")
                && steps.any(|step| step.action == Action::StopRecording)
        });
        let exit = ends.expect("its release ends it").id;
        let mut with_work = settings.clone();
        let work = crate::profiles::profile_for_test(&settings, WORK, "Work", |_| {});
        with_work.profiles.push(work);
        edited(&with_work, WORK, vec![Edit::RemoveExit { exit }], platform)
    };
    let differ = on_each("the profile in front", made, |desk, found| {
        let with = With {
            busy: true,
            ..KEYS_ALONE
        };
        for line in LINES {
            let mut both = Both::at(desk, with);
            let done = read(&format!("+ctrl+x wait -ctrl+x {line}"));
            done.iter().for_each(|does| both.does(does));
            found.sequences += 1;
            if let Some(what) = both.differ() {
                found.differs(what, &done);
            }
        }
    });
    assert_eq!(differ, 0);
}

/// A start waits for the dictation at work, and an app of another profile comes
/// to the front: its keys are registered, as today, not those of the workflow
/// the start was asked for in, where it begins all the same.
#[test]
fn while_a_start_waits_the_keys_of_the_profile_in_front_are_registered() {
    const MINE: &str = "ctrl+space";
    const LINES: [&str; 9] = [
        "mine switch",
        "mine switch switch",
        "toggle switch",
        "+mine switch",
        "+mine wait switch",
        "+mine wait switch -mine",
        "switch other switch",
        "switch toggle switch",
        "mine switch mine",
    ];
    let made = the_user_s_and_the_factory_s;
    let differ = on_each("the keys in front", made, |desk, found| {
        let with = With {
            busy: true,
            ..KEYS_ALONE
        };
        let platform = desk.shared.app().platform;
        // The start key of the profile in front after a switch.
        let other = match platform {
            KeyPlatform::Linux => "ctrl+alt+space",
            _ => MINE,
        };
        for line in LINES {
            let mut both = Both::at(desk, with);
            let line = line.replace("mine", MINE).replace("other", other);
            let done = read(&format!("+{MINE} wait -{MINE} {line}"));
            done.iter().for_each(|does| both.does(does));
            both.each(|desk| {
                desk.until(desk.now + 90);
                assert!(matches!(desk.phase(), DictationPhase::Processing { .. }));
            });
            found.sequences += 1;
            let [today, new] = [&both.old, &both.new].map(|desk| desk.keys());
            if today != new {
                let only = |a: &[String], b: &[String]| {
                    let only = a.iter().filter(|key| !b.contains(key));
                    only.cloned().collect::<Vec<_>>()
                };
                let (gone, mut more) = (only(&today, &new), only(&new, &today));
                // Today the key that is down takes the place of the one the
                // lists of the profile in front have under the same name.
                let is_down = line.starts_with(&format!("+{MINE}")) && !line.contains('-');
                more.retain(|key| !is_down || key != other);
                if !gone.is_empty() || !more.is_empty() {
                    found.differs(format!("{line}: without {gone:?}, with {more:?}"), &done);
                }
            }
            both.does(&Does::Worked);
            if let Some(what) = both.differ() {
                found.differs(format!("{line}, worked: {what}"), &done);
            }
        }
    });
    assert_eq!(differ, 0);
}

/// A start waited, its key is down still and holds the recording that began,
/// and only then an app of another profile comes to the front: what the keys do
/// is what they do today.
#[test]
fn a_recording_that_waited_goes_on_in_the_profile_that_comes_to_the_front_then() {
    const LINES: [&str; 8] = [
        "+ctrl+space wait worked switch -ctrl+space",
        "+ctrl+space worked switch wait -ctrl+space",
        "+ctrl+space worked switch -ctrl+space",
        "+ctrl+space wait worked switch return -ctrl+space",
        "+ctrl+space wait worked switch space -ctrl+space",
        "+ctrl+space wait worked switch tab -ctrl+space",
        "+ctrl+space wait worked switch switch return -ctrl+space",
        "+ctrl+space wait switch worked switch return -ctrl+space",
    ];
    let made = the_user_s_and_the_factory_s;
    let differ = on_each("another profile then", made, |desk, found| {
        let with = With {
            busy: true,
            ..KEYS_ALONE
        };
        for line in LINES {
            let mut both = Both::at(desk, with);
            let done = read(&format!("+ctrl+space wait -ctrl+space {line}"));
            done.iter().for_each(|does| both.does(does));
            found.sequences += 1;
            if let Some(what) = both.differ() {
                found.differs(format!("{line}: {what}"), &done);
            }
        }
    });
    assert_eq!(differ, 0);
}

/// A key holds the recording, and an app of another profile comes to the front:
/// of the combinations on that key's main key those are taken that are today,
/// so that Space, which only the profile before ends with, stays the app's.
#[test]
fn in_another_profile_the_held_key_takes_no_other_combination_with_it() {
    const HELD: [&str; 2] = ["ctrl+space", "ctrl+return"];
    const LINES: [&str; 4] = [
        "+held wait switch",
        "+held switch",
        "held switch",
        "+held wait",
    ];
    let made = |settings: AppSettings, platform: KeyPlatform| {
        let mut settings = the_user_s(settings, platform);
        let other = |values: &mut ProfileValues| {
            values.end_keys = vec![crate::end_keys::EndKey {
                id: "other_end".to_string(),
                shortcut: "f6".to_string(),
                ..Default::default()
            }];
        };
        let work = crate::profiles::profile_for_test(&settings, WORK, "Work", other);
        settings.profiles.push(work);
        stored::settle(&mut settings, platform, None);
        settings
    };
    let differ = on_each("on the key held", made, |desk, found| {
        for held in HELD {
            for line in LINES {
                let mut both = Both::at(desk, KEYS_ALONE);
                let done = read(&line.replace("held", held));
                done.iter().for_each(|does| both.does(does));
                found.sequences += 1;
                let on_it = |desk: &Desk| {
                    let mut keys = desk.keys();
                    keys.retain(|keys| crate::workflow::keys::same_key(keys, held));
                    keys
                };
                let (today, new) = (on_it(&both.old), on_it(&both.new));
                if today != new {
                    found.differs(format!("{held}, {line}: {today:?}, then {new:?}"), &done);
                }
            }
        }
    });
    assert_eq!(differ, 0);
}

/// Another app holds the keys, and no end key gets through: a start shortcut
/// ends the recording and inserts the text (`key_lock`), whether the workflow
/// draws the key there as one it ignores or not at all; not while a key holds
/// the recording. The same key starts the next one.
#[test]
fn a_start_shortcut_is_the_way_out_where_no_end_key_gets_through() {
    // With how many recordings end so.
    const LINES: [(&str, usize); 12] = [
        ("start start", 1),
        ("start wait start", 1),
        ("toggle start", 1),
        ("toggle wait start wait start", 1),
        ("+start wait start2 -start", 0),
        ("start tab start", 1),
        ("start switch start", 1),
        ("start switch switch start", 1),
        ("toggle switch start", 1),
        ("start start worked start start worked", 2),
        ("start start start worked start", 2),
        ("start wait start worked", 1),
    ];
    type Made = fn(AppSettings, KeyPlatform) -> AppSettings;
    let bases: [(&str, Made); 2] = [
        ("ctrl+f1", super::by_state::many_keys),
        ("ctrl+space", the_user_s),
    ];
    let mut differ = 0;
    for (start, base) in bases {
        let made = |settings: AppSettings, platform: KeyPlatform| {
            let mut settings = base(settings, platform);
            let work = crate::profiles::profile_for_test(&settings, WORK, "Work", |values| {
                values.hold_keys.clear();
            });
            settings.profiles.push(work);
            stored::settle(&mut settings, platform, None);
            settings
        };
        differ += on_each(&format!("the way out by {start}"), made, |desk, found| {
            let with = With {
                busy: true,
                ..KEYS_ALONE
            };
            for (line, ends) in LINES {
                let mut both = Both::at(desk, with);
                both.each(|desk| desk.shared.app().way_out = true);
                let line = line.replace("start2", "ctrl+f7").replace("start", start);
                let done = read(&line);
                done.iter().for_each(|does| both.does(does));
                found.sequences += 1;
                let ended = |desk: &Desk| {
                    let did = desk.clone().did();
                    did.iter().filter(|did| did.ends_with("InsertOnly")).count()
                };
                assert_eq!(ended(&both.old), ends, "today: {line}");
                if let Some(what) = both.differ() {
                    found.differs(what, &done);
                }
            }
        });
    }
    assert_eq!(differ, 0);
}

/// Step 4: whatever follows a dictation that is worked on, with a start that
/// ends nothing, a hold shortcut, an instruction's key pressed with the
/// modifier that is down, and a command.
#[test]
fn step_4_whatever_follows_a_dictation() {
    let with = With {
        busy: true,
        command: true,
        ..KEYS_ALONE
    };
    let differ = on_each(
        "after a dictation",
        super::by_state::many_keys,
        |desk, found| {
            let start = after_a_dictation(desk, with);
            let keys = |keys: &[&str]| -> Vec<String> {
                keys.iter().map(|keys| keys.to_string()).collect()
            };
            let mut plays = |keys: Vec<String>, longest, with| {
                let (mut done, mut down) = (Vec::new(), Vec::new());
                go(
                    start.clone(),
                    &keys,
                    longest,
                    with,
                    &mut done,
                    &mut down,
                    found,
                );
            };
            plays(keys(&["ctrl+f1", "f2", "ctrl+f9"]), 3, with);
            let alone = With {
                command: false,
                ..with
            };
            plays(keys(&["ctrl+f1", "ctrl+f3"]), 5, alone);
            plays(keys(&["ctrl+f1", "f3"]), 5, alone);
        },
    );
    assert_eq!(differ, 0);
}

/// Step 4: another profile's keys, the same ones and others.
#[test]
fn step_4_another_profile_in_front() {
    let with = With {
        switch: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(3, with, |settings, _| settings), 0);
    let other_keys = |settings: AppSettings, platform: KeyPlatform| {
        let known = known(&settings, platform);
        edited(&settings, WORK, staying(&known, "f8", "f8"), platform)
    };
    assert_eq!(compare(3, with, other_keys), 0);
}
