//! The way back: a workflow changed and stored while the run by the rules
//! decided, complete therefore ([`crate::workflow::complete`]), is read again
//! by the coordinator, on the same computer or in a build of its own. It does
//! with it, in every sequence, what it does with the same change stored by
//! itself: it reads the workflow without the circles that only wait
//! (`workflow::complete::changing::older`), which it doesn't know.

use std::sync::Arc;

use super::super::workflow_proof::{LIBRARIES, SYSTEMS};
use super::super::workflow_states::{
    doing, edited, ending, exit, exits, factory, known, REST_, THREE, TWO,
};
use super::play::{played, settled, Moment};
use super::today::Today;
use super::{files, sequences, setups, told};
use super::{Event, Flow, Seen, Sequence, Setup};
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::start_keys::StartKey;
use crate::transcription_coordinator::DecidedBy::{self, Coordinator, Rules};
use crate::workflow::complete::changing::older;
use crate::workflow::complete::testing::waiting_in_order;
use crate::workflow::complete::{complete, is_marked};
use crate::workflow::edit::{Edit, Target};
use crate::workflow::stored::{self, Source};
use crate::workflow::{make, Action, Exit, On, Workflow, REST};

/// The layers of `settings` that hold a workflow of their own.
fn layers(settings: &AppSettings) -> Vec<String> {
    let profiles = settings.profiles.iter().map(|profile| profile.id.clone());
    std::iter::once(DEFAULT_PROFILE_ID.to_string())
        .chain(profiles.filter(|id| stored::holds_own(settings, id) && id != DEFAULT_PROFILE_ID))
        .collect()
}

fn workflow_of(settings: &AppSettings, layer: &str) -> Workflow {
    Workflow::from_json(stored::of_layer(settings, layer).unwrap()).unwrap()
}

/// `settings` as `who` stores them once a person gave a recording's state in
/// each workflow a name: a change that does nothing else, and that no list
/// can say, so that the workflow stays as it was stored.
fn named_where(who: DecidedBy, settings: &AppSettings, platform: KeyPlatform) -> AppSettings {
    who.while_it_decides(|| {
        let mut settings = settings.clone();
        for layer in layers(&settings) {
            let workflow = workflow_of(&settings, &layer);
            let idle = crate::workflow::without_recording(&workflow);
            let into = workflow.exits.iter().map(|exit| exit.to);
            let Some(records) = into.filter(|to| !idle.contains(to)).min() else {
                continue;
            };
            let edits = vec![Edit::SetCircleName {
                circle: Target::Circle(records),
                name: Some("Named by a person".to_string()),
            }];
            settings = edited(&settings, &layer, edits, platform);
        }
        settings
    })
}

/// `settings` as the coordinator's app has them after it read the file.
fn read_by_the_coordinator(settings: &AppSettings, platform: KeyPlatform) -> AppSettings {
    Coordinator.while_it_decides(|| {
        let file = serde_json::to_string(settings).unwrap();
        let mut read: AppSettings = serde_json::from_str(&file).unwrap();
        stored::settle(&mut read, platform, None);
        read
    })
}

/// The same change stored by the coordinator and by the rules, both read by
/// the coordinator.
struct Both {
    before: Arc<Setup>,
    after: Arc<Setup>,
}

impl Both {
    fn of(setup: &Setup) -> Self {
        let platform = setup.platform;
        let here = named_where(Coordinator, &setup.settings, platform);
        let there = named_where(Rules, &setup.settings, platform);
        let name = &setup.name;
        let back = read_by_the_coordinator(&there, platform);
        assert_eq!(json(&back), json(&there), "{name}: the file stays");
        for layer in layers(&here) {
            let (stays, completed) = (workflow_of(&here, &layer), workflow_of(&back, &layer));
            assert!(!is_marked(&stays), "{name}, {layer}");
            // One without an exit has nothing to complete.
            let empty = stays.exits.is_empty();
            assert_eq!(is_marked(&completed), !empty, "{name}, {layer}");
            let runs = |settings: &AppSettings| runs(settings, &layer, setup);
            assert_eq!(runs(&back), runs(&here), "{name}, {layer}: which one runs");
        }
        let desk = |settings| Coordinator.while_it_decides(|| of(name, setup, settings));
        Self {
            before: desk(here),
            after: desk(back),
        }
    }
}

fn of(name: &str, setup: &Setup, settings: AppSettings) -> Arc<Setup> {
    setups::setup(name, setup.platform, setup.library, settings)
}

fn json(settings: &AppSettings) -> serde_json::Value {
    serde_json::to_value(settings).unwrap()
}

/// Whether the workflow `layer` stores is the one that runs.
fn runs(settings: &AppSettings, layer: &str, setup: &Setup) -> Source {
    let profile = settings.profiles.iter().find(|one| one.id == layer);
    let defaults = || settings.default_values.clone().unwrap();
    let values = profile.map_or_else(defaults, |one| one.values.clone());
    let hold_ms = settings.hold_threshold_ms;
    Coordinator.while_it_decides(|| stored::runs(&values, hold_ms, setup.platform, setup.library).1)
}

// ---- What is played ---------------------------------------------------------

fn users_keys(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let values = crate::workflow::tests::users_keys::users_keys();
    setups::of_lists("the user's keys", platform, library, &values)
}

/// The user's example: ⌥Space tapped and back, and there Space alone
/// dictates.
fn users_example(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let settings = factory(platform, library);
    let known = known(&settings, platform);
    let of_it = |exit: &Exit| {
        let same = |keys: &str| crate::key_sides::same_press(keys, "alt+space");
        exit.from == REST && exit.keys.as_deref().is_some_and(same)
    };
    let gone = exits(&settings, platform).into_iter().filter(of_it);
    let mut edits: Vec<Edit> = gone
        .map(|exit| Edit::RemoveExit { exit: exit.id })
        .collect();
    edits.extend([
        exit(REST_, On::Press, "alt+space", TWO),
        exit(TWO, On::Press, "alt+space", REST_),
        doing(
            exit(TWO, On::Press, "space", THREE),
            &[Action::StartRecording],
        ),
        ending(THREE, "space", TWO, &known.end),
    ]);
    let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
    setups::setup("the user's example", platform, library, settings)
}

type Make = fn(KeyPlatform, KeyboardImplementation) -> Arc<Setup>;

/// The workflows built for the comparison, beside the three played at length.
const BUILT: [Make; 14] = [
    setups::option_space,
    setups::f9_and_t,
    setups::while_down,
    setups::two_ways_in,
    setups::starts_at_release,
    setups::f8_in_the_instruction,
    setups::secret,
    setups::hold_runs_on,
    setups::no_key_ends,
    setups::never_shows,
    setups::tap_undrawn,
    setups::starts_openly,
    setups::ends_if_tapped,
    setups::hold_instructs,
];

/// `setup` as `platform` reads its file.
fn elsewhere(setup: &Setup, platform: KeyPlatform) -> Arc<Setup> {
    let mut settings = setup.settings.clone();
    stored::settle(&mut settings, platform, None);
    let name = setup.name.split(" on ").next().unwrap();
    setups::setup(name, platform, setup.library, settings)
}

// ---- The comparison -----------------------------------------------------------

/// How many sequences were played, and those that differ.
#[derive(Default)]
struct Found {
    sequences: usize,
    differ: usize,
    shortest: Option<(usize, String)>,
}

impl Found {
    fn takes(&mut self, setup: &Setup, events: &[Event], [before, after]: [&[Moment]; 2]) {
        self.sequences += 1;
        let (before, after) = (settled(before), settled(after));
        if before == after {
            return;
        }
        self.differ += 1;
        if self
            .shortest
            .as_ref()
            .is_some_and(|(length, _)| *length <= events.len())
        {
            return;
        }
        let at = (0..).find(|at| before.get(*at) != after.get(*at)).unwrap();
        let words = |moments: &[Moment]| match moments.get(at) {
            None => "nothing more".to_string(),
            Some(moment) => told::moment(moment, None).join("; "),
        };
        let told = format!(
            "{}: {}\n  before {}\n  after  {}",
            setup.name,
            told::written(events),
            words(&before),
            words(&after)
        );
        self.shortest = Some((events.len(), told));
    }

    fn plays(&mut self, both: &Both, sequence: &Sequence) {
        let on = |setup: &Arc<Setup>| {
            played::<Today>(&Sequence {
                setup: setup.clone(),
                ..sequence.clone()
            })
        };
        let (before, after) = (on(&both.before), on(&both.after));
        self.takes(&both.after, &sequence.events, [&before, &after]);
    }

    fn every_short(&mut self, both: &Both, longest: usize, most: usize) {
        let after = Today::begin(&both.after);
        super::proof::every_short(
            &both.before,
            after,
            None,
            longest,
            most,
            &mut |events, one, other| self.takes(&both.after, events, [one, other]),
        );
    }

    fn are_alike(self, name: &str, at_least: usize) {
        let Self {
            sequences,
            differ,
            shortest,
        } = self;
        eprintln!("the way back, {name}: {sequences} sequences, {differ} differ");
        assert!(sequences >= at_least, "{name}: only {sequences}");
        if let Some((_, shortest)) = shortest {
            panic!("{name}: {differ} of {sequences} differ, the shortest\n{shortest}");
        }
    }
}

/// The keys most dictations are made with, every short sequence and some by
/// chance: `longest` events, `most` sequences, `by_chance` of them.
fn the_keys_in_use(found: &mut Found, longest: usize, most: usize, by_chance: usize) {
    for make in [setups::as_new as Make, users_keys, users_example] {
        for platform in SYSTEMS {
            for library in LIBRARIES {
                let both = Both::of(&make(platform, library));
                found.every_short(&both, longest, most);
                for sequence in sequences::by_chance(&both.before, by_chance, 24, 0x5eed_0818) {
                    found.plays(&both, &sequence);
                }
            }
        }
    }
}

/// The dangerous places on one computer, or each `nth` of them.
fn the_dangerous_places(
    found: &mut Found,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    nth: usize,
) {
    // Beside each other, those of one workflow made once.
    let mut known: Vec<(Arc<Setup>, Both)> = Vec::new();
    let first = sequences::first(platform, library).iter();
    let places = first.chain(sequences::dangerous(platform, library));
    for sequence in places.flat_map(|one| &one.sequences).step_by(nth) {
        let setup = &sequence.setup;
        let at = known.iter().position(|(of, _)| Arc::ptr_eq(of, setup));
        let at = at.unwrap_or_else(|| {
            known.push((setup.clone(), Both::of(setup)));
            known.len() - 1
        });
        found.plays(&known[at].1, sequence);
    }
}

#[test]
fn the_keys_in_use_and_the_dangerous_places_do_as_before() {
    let mut found = Found::default();
    the_keys_in_use(&mut found, 2, 40, 2);
    found.are_alike("the keys in use", 700);
    let mut found = Found::default();
    for (platform, library) in SYSTEMS.into_iter().zip(LIBRARIES.into_iter().cycle()) {
        the_dangerous_places(&mut found, platform, library, NTH);
    }
    found.are_alike("the dangerous places", 300 / NTH);
}

/// ⌃F1 begins a dictation, ⌃F2 is a hold key and ends one that runs on, as
/// the user's Return. With ⌃, since most systems register no start without a
/// modifier (`key_combo::registration`).
fn f1_and_f2(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let mut values = ProfileValues::from_settings(&crate::settings::get_default_settings());
    values.start_keys = vec![StartKey {
        id: "start".to_string(),
        shortcut: "ctrl+f1".to_string(),
    }];
    let f2 = |id: &str| EndKey {
        id: id.to_string(),
        shortcut: "ctrl+f2".to_string(),
        ..EndKey::default()
    };
    values.hold_keys = vec![f2("hold")];
    values.end_keys = vec![f2("end")];
    values.instruction_keys = Vec::new();
    setups::of_lists("⌃F1 and ⌃F2", platform, library, &values)
}

/// The shortest way in which a circle that waits would be missed: ⌃F2 ended a
/// dictation and is still down, where only its release leads on. The next
/// dictation begins all the same, by its key and by a command from outside.
#[test]
fn with_the_key_that_ended_still_down_the_next_dictation_begins() {
    let ended = "0 press ctrl+f1, 60 release ctrl+f1, 1000 press ctrl+f2";
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let both = Both::of(&f1_and_f2(platform, library));
            // The last one is worked through before, or the next one waits.
            for rest in [", 1500 finished, 2000 NEXT", ", 2000 NEXT, 2500 finished"] {
                for next in ["press ctrl+f1", "command toggle"] {
                    let words = format!("{ended}{}", rest.replace("NEXT", next));
                    let sequence = sequences::sequence(&both.after, "⌃F2 stays down", &words);
                    let mut found = Found::default();
                    found.plays(&both, &sequence);
                    found.are_alike(&format!("{}, {words}", both.after.name), 1);
                    let seen: Vec<Seen> = played::<Today>(&sequence)
                        .into_iter()
                        .flat_map(|moment| moment.seen)
                        .collect();
                    let begins = seen.iter().filter(|one| matches!(one, Seen::Begins(_)));
                    assert_eq!(begins.count(), 2, "{words}: {seen:?}");
                    let to_app = seen.iter().any(|one| matches!(one, Seen::ToApp(_)));
                    assert!(!to_app, "{words}: {seen:?}");
                }
            }
        }
    }
}

/// The keys in use and the dangerous places at length, and every workflow
/// built for the tests or in one of their files, on every system.
#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn every_workflow_does_as_before_at_length() {
    let mut found = Found::default();
    the_keys_in_use(&mut found, 3, 600, 25);
    found.are_alike("the keys in use", 10_000);
    let mut found = Found::default();
    for platform in SYSTEMS {
        for library in LIBRARIES {
            the_dangerous_places(&mut found, platform, library, 1);
        }
    }
    found.are_alike("the dangerous places", 1_000);
    let mut found = Found::default();
    everywhere(1, |setup| {
        let both = Both::of(setup);
        found.every_short(&both, 2, 20);
        for sequence in sequences::by_chance(&both.before, 2, 14, 0x5eed_0820) {
            found.plays(&both, &sequence);
        }
    });
    found.are_alike("every workflow of the tests", 5_000);
    let (own, of_lists) = read_and_changed(1);
    assert!(own > 500 && of_lists > 100, "{own}, {of_lists}");
}

/// Of the dangerous places and of the workflows of the tests, every so many
/// are played or read in every run, the others at length only; no system and
/// no library comes round with it.
const NTH: usize = 5;

/// Whether the lists of the defaults of `settings` say all of its workflow.
fn is_the_lists(settings: &AppSettings) -> bool {
    let stored = stored::of_layer(settings, DEFAULT_PROFILE_ID).unwrap();
    stored[stored::FROM_LISTS]["lossless"] == true
}

/// Every workflow played here, or each `nth` of them, those of the files each
/// on one system; one after the other, since together they fill a gigabyte.
fn everywhere(nth: usize, mut each: impl FnMut(&Setup)) {
    let mut nr = 0;
    let mut each = |of: &dyn Fn() -> Arc<Setup>| {
        if nr % nth == 0 {
            // As a file has them that the rules never stored.
            each(&Coordinator.while_it_decides(of));
        }
        nr += 1;
    };
    for platform in SYSTEMS {
        for library in LIBRARIES {
            for make in BUILT {
                each(&|| make(platform, library));
            }
            for make in [setups::as_new as Make, users_keys, users_example] {
                each(&|| make(platform, library));
            }
        }
    }
    for (nr, setup) in files::workflows_of_files().iter().enumerate() {
        each(&|| elsewhere(setup, SYSTEMS[nr % SYSTEMS.len()]));
    }
}

/// `settings` with their start key `from` renamed on the page, `None` where
/// the page turns that down.
fn renamed(settings: &AppSettings, from: &str, platform: KeyPlatform) -> Option<AppSettings> {
    let mut settings = settings.clone();
    settings.workflow = None;
    settings.default_values.as_mut().unwrap().workflow = None;
    stored::settle(&mut settings, platform, None);
    let edit = Edit::RenameKey {
        from: from.to_string(),
        to: "ctrl+alt+f11".to_string(),
    };
    stored::edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform).ok()?;
    stored::settle(&mut settings, platform, None);
    Some(settings)
}

/// The workflow of `layer` as the page and the run have it now.
fn in_use(settings: &AppSettings, layer: &str) -> serde_json::Value {
    let mut one = settings.default_values.clone().unwrap();
    one.workflow = stored::of_layer(settings, layer).cloned();
    let mut workflow = stored::followed(settings, one).workflow.unwrap();
    // The note says from which values it was made, the lists' or changed.
    workflow.as_object_mut().unwrap().remove(stored::FROM_LISTS);
    whichever_numbers(workflow)
}

/// `workflow` without the numbers its picture showed a state by that is drawn
/// a second time (`workflow::numbers::drawn`): where the rules decide, the
/// circles that wait have taken the next ones.
fn whichever_numbers(mut workflow: serde_json::Value) -> serde_json::Value {
    workflow.as_object_mut().unwrap().remove("drawn_numbers");
    workflow
}

#[test]
fn what_is_read_and_changed_on_the_way_back_is_as_if_the_rules_never_decided() {
    let (own, of_lists) = read_and_changed(NTH);
    assert!(own > 500 / NTH && of_lists > 100 / NTH, "{own}, {of_lists}");
}

/// Of each `nth` workflow: what is read is what the coordinator would have
/// stored, letter for letter, and a change made on the way back stores what
/// it would have too; also of a workflow that is what the lists say, where a
/// key is renamed. How many were read, and how many are the lists'.
fn read_and_changed(nth: usize) -> (usize, usize) {
    let (mut own, mut of_lists, mut turned_down) = (0, 0, 0);
    everywhere(nth, |setup| {
        let platform = setup.platform;
        let [here, there] =
            [Coordinator, Rules].map(|who| named_where(who, &setup.settings, platform));
        let read = read_by_the_coordinator(&there, platform);
        Coordinator.while_it_decides(|| {
            for layer in layers(&here) {
                let name = format!("{}, {layer}", setup.name);
                assert_eq!(in_use(&read, &layer), in_use(&here, &layer), "{name}");
                own += 1;
            }
            // The defaults' alone is changed: a profile's own stays complete.
            let [is, was] = [&read, &here].map(|settings| {
                let edit = vec![Edit::SetHoldMs { ms: 700 }];
                let changed = edited(settings, DEFAULT_PROFILE_ID, edit, platform);
                let stored = stored::of_layer(&changed, DEFAULT_PROFILE_ID).cloned();
                stored.map(whichever_numbers)
            });
            assert_eq!(is, was, "{}, changed", setup.name);
        });
        let values = setup.settings.default_values.as_ref().unwrap();
        let Some(start) = values.start_keys.first() else {
            return;
        };
        if !is_the_lists(&setup.settings) {
            return;
        }
        let [here, there] = [Coordinator, Rules].map(|who| {
            who.while_it_decides(|| renamed(&setup.settings, &start.shortcut, platform))
        });
        let (Some(here), Some(there)) = (here, there) else {
            turned_down += 1;
            return;
        };
        let there = read_by_the_coordinator(&there, platform);
        Coordinator.while_it_decides(|| {
            let [is, was] = [&there, &here].map(|one| in_use(one, DEFAULT_PROFILE_ID));
            assert_eq!(is, was, "{}, renamed", setup.name);
        });
        assert_eq!(is_the_lists(&there), is_the_lists(&here), "{}", setup.name);
        of_lists += 1;
    });
    eprintln!(
        "{own} workflows read back, {of_lists} of the lists with a key renamed, \
         {turned_down} where the page renames none"
    );
    (own, of_lists)
}

/// Where the rules decide they complete what they run by themselves; the
/// page, the checks and the picture have that very workflow, and where the
/// coordinator decides the one the file has.
#[test]
fn what_is_shown_is_what_runs_whoever_decides() {
    everywhere(NTH, |setup| {
        let settings = &setup.settings;
        let values = settings.default_values.as_ref().unwrap();
        let hold_ms = settings.hold_threshold_ms;
        let shown = |who: DecidedBy| {
            who.while_it_decides(|| make(values, hold_ms, setup.platform, setup.library))
        };
        let (by_rules, before) = (shown(Rules), shown(Coordinator));
        let runs = complete(&by_rules.made.workflow);
        assert_eq!(by_rules.made.workflow, runs, "{}", setup.name);
        let stored = workflow_of(settings, DEFAULT_PROFILE_ID);
        // Stored where the rules decide by default, it is complete already.
        let stored = match is_marked(&stored) {
            true => older(&stored),
            false => stored,
        };
        if before.runs {
            assert_eq!(before.made.workflow.exits, stored.exits, "{}", setup.name);
        }
        eprintln!(
            "RAW same {} {}",
            complete(&before.made.workflow).exits == runs.exits,
            setup.name
        );
        // The circles that wait keep the numbers they were stored with there.
        assert_eq!(
            waiting_in_order(&complete(&before.made.workflow)).exits,
            waiting_in_order(&runs).exits,
            "{}",
            setup.name
        );
    });
}
