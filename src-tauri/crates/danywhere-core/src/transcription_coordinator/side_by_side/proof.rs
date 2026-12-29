//! Today's flow and the new one, played side by side.
//!
//! The files beside this one hold what today's does; the test that needs one
//! writes it anew with `DANYWHERE_WRITE_SEQUENCES=1`. With
//! `DANYWHERE_FLOW_PART` from 1 to 3 only the sequences of the parts up to
//! that one are compared; with `DANYWHERE_COMPUTER` from 1 to 6 fast hands and
//! chance play on that one alone (macOS, Windows, Linux, each with our library and with the
//! system's shortcuts), and hold no file. `DANYWHERE_SHORTEN=1` makes the
//! sequence told of each kind of difference as short as it gets.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::super::sha::Sha256;
use super::super::workflow_proof::{library_name, system_name, LIBRARIES, SYSTEMS};
use super::always::{a_key_ends_it, broken, dead};
use super::meant::MEANT;
use super::new::{Mistake, New, Second, MISTAKES};
use super::play::{differences, part, played, played_by, Moment, Of, Player};
use super::sequences::{Group, Whose};
use super::today::Today;
use super::{files, places, reached, sequences, setups, told};
use super::{Event, Flow, Part, Seen, Sequence, Setup, Shown, What, HOLD_MS};
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation::{self, HandyKeys};
use crate::workflow::{TOGGLE, TOGGLE_POST_PROCESS};

/// What a comparison came to.
#[derive(Default)]
struct Compared {
    sequences: usize,
    /// How many there are from each part on.
    from_part: BTreeMap<Part, usize>,
    /// How many differ as each of [`MEANT`].
    meant: BTreeMap<&'static str, usize>,
    /// Each of those too, with its number.
    as_meant: Vec<(&'static str, Wrong)>,
    wrong: Vec<Wrong>,
}

/// A difference nobody meant: its kind, in words without a moment, and the
/// sequence it was found in.
struct Wrong {
    kind: String,
    name: String,
    setup: Arc<Setup>,
    events: Vec<Event>,
}

impl Wrong {
    fn told(&self) -> String {
        let events = told::written(&self.events);
        format!("{} on {}: {events}", self.name, self.setup.name)
    }

    /// The sequence without whatever isn't needed for this kind of difference:
    /// an event is left out, a press with its release, as long as it stays.
    fn shortened(&self) -> Vec<Event> {
        let kind = |kind: &str| {
            kind.split_once(" flow at ")
                .map_or(kind, |_| kind.rsplit(": ").next().unwrap_or(kind))
                .to_string()
        };
        let stays = |events: &[Event]| {
            let sequence = Sequence {
                name: String::new(),
                setup: self.setup.clone(),
                events: events.to_vec(),
                at_once: false,
            };
            let mut compared = Compared::default();
            compared.plays(&sequence);
            let mut wrong = compared.wrong.iter();
            wrong.any(|one| kind(&one.kind) == kind(&self.kind))
        };
        let mut events = self.events.clone();
        let mut at = events.len();
        while at > 0 {
            at -= 1;
            if at >= events.len() {
                continue;
            }
            let mut without = events.clone();
            if let What::Press(keys) = without.remove(at).what {
                let up = |event: &Event| matches!(&event.what, What::Release(up) | What::ReleaseLost(up) if *up == keys);
                if let Some(up) = without[at..].iter().position(up) {
                    without.remove(at + up);
                }
            }
            if !without.is_empty() && stays(&without) {
                events = without;
            }
        }
        events
    }
}

impl Compared {
    /// Takes a sequence both flows played.
    fn takes(&mut self, name: &str, setup: &Arc<Setup>, events: &[Event], both: [&[Moment]; 2]) {
        let [today, new] = both;
        let from = part(events, today);
        self.sequences += 1;
        *self.from_part.entry(from).or_default() += 1;
        let wrong = |kind: String| Wrong {
            kind,
            name: name.to_string(),
            setup: setup.clone(),
            events: events.to_vec(),
        };
        if from as u8 <= last_part() {
            for one in differences(setup, events, today, new) {
                let words = |moment: &Option<Moment>| match moment {
                    None => "nothing more".to_string(),
                    Some(moment) => told::moment(moment, None).join("; "),
                };
                // Without the keys taken, unless those differ, and without the
                // moment: what is left names the kind.
                let short = |words: String| match one.of {
                    Of::Dictation | Of::Said => words.split("; keys:").next().map(str::to_string),
                    Of::Keys => Some(words),
                };
                let at = told::written(&events[one.event..=one.event]);
                let at = at.split_once(' ').map_or(at.as_str(), |(_, at)| at);
                let kind = format!(
                    "{:?} at {at}\n    today {}\n    new   {}",
                    one.of,
                    short(words(&one.today)).unwrap_or_default(),
                    short(words(&one.new)).unwrap_or_default(),
                );
                let found = wrong(kind);
                match one.meant {
                    Some(meant) => {
                        *self.meant.entry(meant.nr).or_default() += 1;
                        self.as_meant.push((meant.nr, found));
                    }
                    None => self.wrong.push(found),
                }
            }
            let flows = [("today's", today), ("the new", new)];
            for (flow, moments) in flows {
                for what in broken(events, moments) {
                    self.wrong.push(wrong(format!("{flow} flow at {what}")));
                }
            }
        }
    }

    fn plays(&mut self, sequence: &Sequence) -> Vec<Moment> {
        let today = played::<Today>(sequence);
        if told::writes() {
            // The files hold what today's flow does, and nothing else.
            return today;
        }
        let new = played::<New>(sequence);
        let both = [today.as_slice(), new.as_slice()];
        self.takes(&sequence.name, &sequence.setup, &sequence.events, both);
        today
    }

    fn ends(self, what: &str) {
        eprintln!(
            "{what}: {} sequences, from part {:?}, meant {:?}",
            self.sequences, self.from_part, self.meant
        );
        for nr in self.meant.keys() {
            let of_it = self.as_meant.iter().filter(|(one, _)| one == nr);
            let (kinds, told) = by_kind(of_it.map(|(_, one)| one), false);
            eprintln!("{what}: as {nr}, of {kinds} kinds:\n{told}");
        }
        let shortens = std::env::var_os("DANYWHERE_SHORTEN").is_some();
        let (kinds, told) = by_kind(self.wrong.iter(), shortens);
        assert!(
            self.wrong.is_empty(),
            "{what}: {} wrong, of {kinds} kinds:\n{told}",
            self.wrong.len(),
        );
    }
}

/// How many kinds `found` is of, and each with its number and the shortest
/// sequence it was found in, the most frequent first; that one as short as it
/// gets too, where `shortens` says so.
fn by_kind<'w>(found: impl Iterator<Item = &'w Wrong>, shortens: bool) -> (usize, String) {
    let mut kinds: BTreeMap<&str, Vec<&Wrong>> = BTreeMap::new();
    for one in found {
        kinds.entry(&one.kind).or_default().push(one);
    }
    let mut kinds: Vec<(&str, Vec<&Wrong>)> = kinds.into_iter().collect();
    kinds.sort_by_key(|(_, all)| std::cmp::Reverse(all.len()));
    let mut told = String::new();
    for (kind, all) in &kinds {
        let least = all.iter().min_by_key(|one| one.events.len()).unwrap();
        told += &format!("{} x {kind}\n    in {}\n", all.len(), least.told());
        if shortens {
            told += &format!("    shortened: {}\n", told::written(&least.shortened()));
        }
    }
    (kinds.len(), told)
}

/// The last part compared.
fn last_part() -> u8 {
    let set = std::env::var("DANYWHERE_FLOW_PART").ok();
    set.map_or(4, |part| {
        part.parse().expect("DANYWHERE_FLOW_PART is 1 to 4")
    })
}

const HEAD: &str = "\
# What today's flow does, as src-tauri/crates/danywhere-core/src/transcription_coordinator/side_by_side/
# plays it; its tests write this file anew with DANYWHERE_WRITE_SEQUENCES=1.
# A paragraph per sequence: its events, each with its moment in ms, what
# followed it, in brackets what is shown and in which state the workflow is,
# and the keys taken from the app in front, both only where they changed.
# \"from part\": from which of the four parts of the new flow on it has to come
# out alike.
";

// ---- What is written out --------------------------------------------------------

/// Plays the groups `of` gives on every system with every library, and tells
/// each sequence once for all those on which it comes to the same.
fn told_everywhere(
    compared: &mut Compared,
    of: impl Fn(KeyPlatform, KeyboardImplementation) -> &'static [Group],
) -> String {
    let mut text = HEAD.to_string();
    let computers = computers();
    for (nr, group) in of(computers[0].0, computers[0].1).iter().enumerate() {
        text.push_str(&format!("\n\n# {}\n", group.name));
        for (at, sequence) in group.sequences.iter().enumerate() {
            // Each telling, with the computers it is of.
            let mut tellings: Vec<(String, Vec<String>)> = Vec::new();
            for (platform, library) in &computers {
                let there = &of(*platform, *library)[nr].sequences[at];
                let moments = compared.plays(there);
                let from = part(&there.events, &moments);
                let telling = told::paragraph("", from, &there.events, &moments);
                let on = format!("{} with {}", system_name(*platform), library_name(*library));
                match tellings.iter_mut().find(|(other, _)| *other == telling) {
                    Some((_, computers)) => computers.push(on),
                    None => tellings.push((telling, vec![on])),
                }
            }
            let workflow = sequence.setup.name.split(" on ").next().unwrap_or_default();
            for (telling, on) in tellings {
                text.push_str(&format!(
                    "\n{}, {workflow}\n  on {}",
                    sequence.name,
                    on.join(", ")
                ));
                text.push_str(&telling);
            }
        }
    }
    text
}

/// `DANYWHERE_CHANCE`: how many sequences by chance fast hands play on each
/// computer.
fn by_chance_each() -> Option<usize> {
    let count = std::env::var("DANYWHERE_CHANCE").ok();
    count.map(|count| count.parse().expect("DANYWHERE_CHANCE is a number"))
}

/// The computers played on.
pub(super) fn computers() -> Vec<(KeyPlatform, KeyboardImplementation)> {
    let on = |platform| LIBRARIES.map(|library| (platform, library));
    let all = SYSTEMS.into_iter().flat_map(on);
    let one = std::env::var("DANYWHERE_COMPUTER").ok();
    let one = one.map(|one| one.parse::<usize>().expect("DANYWHERE_COMPUTER is 1 to 6"));
    all.enumerate()
        .filter(|(at, _)| one.is_none_or(|one| one == at + 1))
        .map(|(_, computer)| computer)
        .collect()
}

/// What was promised to stay, and what is tried first.
#[test]
fn what_was_promised_and_comes_first_is_alike_and_as_told() {
    let mut compared = Compared::default();
    let text = told_everywhere(&mut compared, sequences::first);
    told::hold_to_file("first.txt", &text);
    compared.ends("what comes first");
}

/// Fast hands with the keys of `whose`: what is written out, and any keys in
/// any order with 5 to 300 ms between two events, by chance from a fixed
/// beginning, since more than two events in every order with every time
/// between them are too many to play.
fn fast_hands(whose: Whose, file: &str) {
    const SEED: u64 = 0xfa57_0803;
    let mut compared = Compared::default();
    let mut text = told_everywhere(&mut compared, |platform, library| {
        sequences::fast(whose, platform, library)
    });
    text.push_str(&format!(
        "\n\n# by chance, begun at {SEED:#x}: the first three, and the SHA-256 of the lines of all\n"
    ));
    let computers = computers();
    let count = by_chance_each().unwrap_or(200);
    for computer in &computers {
        let mut lines = Lines::new();
        let chance = sequences::fast_by_chance(whose, *computer, count, SEED);
        for (nr, sequence) in chance.iter().enumerate() {
            let moments = compared.plays(sequence);
            lines.add(&told::line(&sequence.events, &moments), nr < 3);
        }
        text.push_str(&lines.told(&chance[0].setup.name));
    }
    if computers.len() > 1 && by_chance_each().is_none() {
        told::hold_to_file(file, &text);
    }
    compared.ends(&format!("fast hands, {whose:?}"));
}

#[test]
fn fast_hands_with_the_user_s_keys_are_alike() {
    fast_hands(Whose::Users, "fast_users.txt");
}

#[test]
fn fast_hands_with_the_user_s_example_are_alike() {
    fast_hands(Whose::Example, "fast_example.txt");
}

#[test]
fn fast_hands_with_the_factory_s_keys_are_alike() {
    fast_hands(Whose::Factory, "fast_factory.txt");
}

/// Where a modifier goes up first and the system reports the key still down
/// as pressed without it, however often, the new flow begins nothing until
/// the key itself went up.
#[test]
fn nothing_begins_by_itself_while_a_key_is_still_down() {
    let first = |sequence: &&Sequence| sequence.name.contains("goes up first");
    let mut played_there = 0;
    for (platform, library) in computers() {
        let groups = sequences::fast(Whose::Example, platform, library);
        for sequence in groups
            .iter()
            .flat_map(|group| &group.sequences)
            .filter(first)
        {
            let up = |event: &Event| matches!(event.what, What::Release(_));
            let up = sequence.events.iter().position(up).unwrap();
            let moments = played::<New>(sequence);
            let begins = |one: &Moment| one.seen.iter().any(|seen| matches!(seen, Seen::Begins(_)));
            let before = moments.iter().filter(|one| one.event < up);
            let events = told::written(&sequence.events);
            assert!(!before.clone().any(begins), "{events}");
            assert!(
                moments.iter().any(begins),
                "Space begins one then: {events}"
            );
            played_there += 1;
        }
    }
    eprintln!("{played_there} sequences");
    assert!(played_there >= 12, "only {played_there}");
}

/// Every recording the new flow begins was asked for: by a press of a key
/// that was up, whose very combination starts one in some state of a workflow
/// that was in front, or with a modifier another key down brought along; and
/// each press begins one at most.
#[test]
fn every_recording_was_asked_for_by_a_press_of_its_own() {
    const SEED: u64 = 0xa5ed_0803;
    let count = by_chance_each().unwrap_or(40);
    let (mut sequences_played, mut begun, mut wrong) = (0, 0, Vec::new());
    for (platform, library) in computers() {
        for whose in [Whose::Users, Whose::Example, Whose::Factory] {
            let fixed = sequences::fast(whose, platform, library).iter();
            let fixed = fixed.flat_map(|group| group.sequences.iter().cloned());
            let chance = sequences::fast_by_chance(whose, (platform, library), count, SEED);
            for sequence in fixed.chain(chance) {
                let moments = played::<New>(&sequence);
                let (begins, unasked) = begun_unasked(&sequence, &moments);
                sequences_played += 1;
                begun += begins;
                let on = &sequence.setup.name;
                let told = || format!("{on}: {}", told::written(&sequence.events));
                wrong.extend(unasked.into_iter().map(|at| format!("{at} in {}", told())));
            }
        }
    }
    eprintln!("{sequences_played} sequences, {begun} recordings");
    assert!(begun > 100, "only {begun}");
    wrong.sort_by_key(|one| one.len());
    let first = &wrong[..wrong.len().min(12)];
    assert!(
        wrong.is_empty(),
        "{} begin by themselves: {first:#?}",
        wrong.len()
    );
}

/// How many recordings began, and the moments of those no press asked for.
fn begun_unasked(sequence: &Sequence, moments: &[Moment]) -> (usize, Vec<u64>) {
    let setup = &sequence.setup;
    let main = |keys: &str| keys.rsplit('+').next().unwrap_or(keys).to_string();
    let modifiers = |keys: &str| -> Vec<String> {
        let mut parts: Vec<String> = keys.split('+').map(str::to_string).collect();
        parts.pop();
        parts.sort();
        parts
    };
    let starts: Vec<&str> = setup
        .app
        .fresh
        .values()
        .flat_map(|kept| &kept.made.workflow.exits)
        .filter(|exit| exit.on == crate::workflow::On::Press)
        .filter(|exit| {
            use crate::workflow::Action::{StartRecording, StartSecret};
            let mut steps = exit.steps.iter();
            steps.any(|step| matches!(step.action, StartRecording | StartSecret))
        })
        .filter_map(|exit| exit.keys.as_deref())
        .collect();
    let (mut down, mut asked): (Vec<&String>, usize) = (Vec::new(), 0);
    let (mut begun, mut unasked, mut at_work) = (0, Vec::new(), 0usize);
    for (nr, event) in sequence.events.iter().enumerate() {
        match &event.what {
            What::Press(keys) => {
                let brought = |modifier: &String| {
                    let mut held = down.iter();
                    held.any(|one| modifiers(one).contains(modifier))
                };
                let names = |exit: &&&str| {
                    let (own, more) = (modifiers(exit), modifiers(keys));
                    main(exit) == main(keys)
                        && own.iter().all(|one| more.contains(one))
                        && more.iter().all(|one| own.contains(one) || brought(one))
                };
                let was_up = !down.iter().any(|one| main(one) == main(keys));
                asked += usize::from(was_up && starts.iter().any(|one| names(&one)));
                down.push(keys);
            }
            What::Release(keys) => down.retain(|one| main(one) != main(keys)),
            What::Finished => at_work = at_work.saturating_sub(1),
            _ => {}
        }
        for moment in moments.iter().filter(|one| one.event == nr) {
            let begins = |one: &&Seen| matches!(one, Seen::Begins(_));
            for _ in moment.seen.iter().filter(begins) {
                begun += 1;
                match asked.checked_sub(1) {
                    Some(left) => asked = left,
                    None => unasked.push(event.at),
                }
            }
            let ends = |one: &&Seen| matches!(one, Seen::Ends(_));
            at_work += moment.seen.iter().filter(ends).count();
        }
        // Only while a dictation is worked on does a start wait, and only one.
        asked = asked.min(usize::from(at_work > 0));
    }
    (begun, unasked)
}

/// One sequence through both flows, told in full: `DANYWHERE_PLAY` names whose
/// keys ("Users", "UsersState", "Example", "ShiftEnds", "ByRelease", "F9AndT", "Secret",
/// "Many", "Factory", or one of the tests' files without its spaces) and the
/// events, as the files have them, on the computer of `DANYWHERE_COMPUTER`;
/// several, with "; " between them.
#[test]
#[ignore = "plays what DANYWHERE_PLAY says"]
fn one_sequence_is_told_in_full() {
    let play = std::env::var("DANYWHERE_PLAY").expect("DANYWHERE_PLAY is set");
    let (whose, words) = play.split_once(' ').expect("whose keys, and the events");
    for (platform, library) in computers() {
        let setup = match whose {
            "Users" => setups::users_and_factory(platform, library),
            "Example" => setups::option_and_space(platform, library),
            "ShiftEnds" => setups::shift_space_ends(platform, library),
            "ByRelease" => setups::starts_at_release(platform, library),
            "F9AndT" => setups::f9_and_t(platform, library),
            "Secret" => setups::secret(platform, library),
            "UsersState" => setups::and_a_state(&setups::users(platform, library)),
            "Many" => setups::many_keys(platform, library),
            "Factory" => setups::as_new(platform, library),
            // Those drawn on macOS run on each computer.
            name if name.starts_with("byHand") => {
                let there = |one: &str| one.replace(' ', "") == name;
                files::by_hand_on(platform, library, there).remove(0)
            }
            // One of the tests' files, by its name without its spaces.
            name => {
                let mut all = files::workflows_of_files().into_iter();
                let there = |one: &Arc<Setup>| {
                    let same = (one.platform, one.library) == (platform, library);
                    same && one.name.replace(' ', "").starts_with(name)
                };
                match all.find(there) {
                    Some(setup) => setup,
                    None => continue,
                }
            }
        };
        for words in words.split("; ") {
            let sequence = sequences::sequence(&setup, "", words);
            let events = &sequence.events;
            let flows = [
                ("today", played::<Today>(&sequence)),
                ("new", played::<New>(&sequence)),
            ];
            for (flow, moments) in flows {
                let from = part(events, &moments);
                let name = format!("{flow}, {}", setup.name);
                eprintln!("{}", told::paragraph(&name, from, events, &moments));
            }
        }
    }
}

#[test]
fn the_dangerous_places_come_out_alike_and_as_told() {
    let mut compared = Compared::default();
    let text = told_everywhere(&mut compared, sequences::dangerous);
    told::hold_to_file("dangerous.txt", &text);
    compared.ends("the dangerous places");
}

/// The lines of today's flow that nothing else here reaches.
#[test]
fn what_leads_to_the_lines_left_is_alike_and_as_told() {
    let mut compared = Compared::default();
    let text = told_everywhere(&mut compared, reached::reached);
    told::hold_to_file("reached.txt", &text);
    compared.ends("the lines left");
}

/// Plays the sequences of the file `DANYWHERE_PLAY` names, and prints what
/// today's flow does with them: `bun scripts/flow-coverage.ts --play <file>`.
#[test]
#[ignore = "plays what a file says: run on purpose, with --ignored"]
fn plays_the_sequences_of_a_file() {
    let path = std::env::var("DANYWHERE_PLAY").expect("DANYWHERE_PLAY names a file");
    for sequence in reached::from_file(&path) {
        let moments = played::<Today>(&sequence);
        let from = part(&sequence.events, &moments);
        let name = &sequence.setup.name;
        println!(
            "{}",
            told::paragraph(name, from, &sequence.events, &moments)
        );
        for wrong in broken(&sequence.events, &moments) {
            println!("  wrong at {wrong}");
        }
    }
}

/// Every place of the rules and of today's flow, with what was played there.
#[test]
fn every_place_is_listed_with_what_was_played() {
    told::hold_to_file("places.tsv", &places::listed());
}

/// Each difference that is meant, by the shortest sequence that shows it.
#[test]
fn what_is_meant_to_differ_is_told_as_today_has_it() {
    let mut compared = Compared::default();
    let mut text = HEAD.to_string();
    let mut shown = Vec::new();
    for (nr, sequence) in sequences::meant(KeyPlatform::Macos, HandyKeys) {
        let one = MEANT.iter().find(|one| one.nr == nr).unwrap();
        // The last two break what always holds, in today's flow.
        let moments = match nr {
            "16" | "20" => played::<Today>(&sequence),
            _ => compared.plays(&sequence),
        };
        let from = part(&sequence.events, &moments);
        let name = format!("{}, {}", sequence.name, sequence.setup.name);
        text.push_str(&format!(
            "\n\n# {nr}. {}\n# today: {}\n# then:  {}\n\n{}",
            one.name,
            one.today,
            one.then,
            told::paragraph(&name, from, &sequence.events, &moments)
        ));
        for wrong in broken(&sequence.events, &moments) {
            text.push_str(&format!("  wrong at {wrong}\n"));
        }
        for (nr, event) in sequence.events.iter().enumerate() {
            let stands = &moments.iter().rfind(|one| one.event == nr).unwrap().stands;
            if dead(stands) {
                text.push_str(&format!("  wrong at {}: no key does anything\n", event.at));
            }
        }
        shown.push(nr);
    }
    told::hold_to_file("meant.txt", &text);
    let numbers: Vec<&str> = MEANT.iter().map(|one| one.nr).collect();
    shown.sort_unstable();
    let mut numbers = numbers;
    numbers.sort_unstable();
    assert_eq!(shown, numbers, "each has its sequence");
    compared.ends("what is meant");
}

/// Another app comes to the front while a key holds the recording, and the
/// key is let go of soon after: what becomes of the recording, by the time
/// between, the profile there and the system.
#[test]
fn another_app_in_front_while_a_key_holds_is_as_told() {
    use setups::{LONGER, LONGER_MS, OTHER_END, OTHER_KEYS, SAME};
    let mut compared = Compared::default();
    let mut text = format!(
        "# A key goes down at 0, another app comes to the front, the key goes up. What\n\
         # today's flow makes of it, as side_by_side/proof.rs plays it, which writes this\n\
         # file anew with DANYWHERE_WRITE_SEQUENCES=1. The hold time is {HOLD_MS} ms, that of\n\
         # the profile \"longer hold time\" {LONGER_MS} ms. \"text\": the dictation ends with its\n\
         # text; \"runs on\": it still records a second later; \"dropped\": nothing comes of it.\n"
    );
    let afters = [20, 100, 200, 199, 201, 299, 301, 600];
    for (key, of_keys) in [
        ("the factory's key", false),
        ("a key that only holds", true),
    ] {
        for change in [1_000, 100] {
            text.push_str(&format!(
                "\n## {key}, the change at {change}, up after it by\n"
            ));
            let head = afters.map(|after| format!("{after:>8}")).concat();
            text.push_str(&format!("{:<44}{head}\n", "profile there"));
            for (name, id) in setups::PROFILES {
                if ![SAME, OTHER_END, LONGER, OTHER_KEYS].contains(&id) {
                    continue;
                }
                for platform in SYSTEMS {
                    let of = match of_keys {
                        true => setups::secret(platform, HandyKeys),
                        false => setups::as_new(platform, HandyKeys),
                    };
                    let setup = setups::changes_app(&of);
                    let pressed = match (of_keys, platform) {
                        (true, _) => "ctrl+x",
                        (false, KeyPlatform::Linux) => "ctrl+alt+space",
                        _ => "ctrl+space",
                    };
                    let mut row = String::new();
                    for after in afters {
                        let up = change + after;
                        let words = format!(
                            "0 press {pressed}, {change} profile {name}, {up} release {pressed}"
                        );
                        let moments =
                            compared.plays(&sequences::sequence(&setup, "change", &words));
                        let seen: Vec<&Seen> = moments.iter().flat_map(|one| &one.seen).collect();
                        let ends = seen.iter().any(|one| matches!(one, Seen::Ends(_)));
                        let runs = moments.last().unwrap().stands.records.is_some();
                        let came = match (ends, runs) {
                            (true, false) => "text",
                            (false, true) => "runs on",
                            (false, false) => "dropped",
                            (true, true) => "both?",
                        };
                        row.push_str(&format!("{came:>8}"));
                    }
                    let system = system_name(platform);
                    text.push_str(&format!("{:<44}{row}\n", format!("{name}, {system}")));
                }
            }
        }
    }
    told::hold_to_file("another_app.txt", &text);
    compared.ends("another app while a key holds");
}

// ---- Kept elsewhere --------------------------------------------------------------

#[test]
fn every_way_of_the_rules_comes_out_alike_and_as_told() {
    let mut compared = Compared::default();
    let mut text = HEAD.to_string();
    let mut later = Vec::new();
    let (ways, left_out) = files::ways_of_the_rules();
    text.push_str(&format!(
        "# {} ways of workflow/tests/rules_cases.json. \"the rules\": where they say that\n\
         # something else is recorded after an event. Not played:\n",
        ways.len()
    ));
    for one in &left_out {
        text.push_str(&format!("# - {one}\n"));
    }
    let reports = files::reports_of_the_rules();
    for way in ways.iter().chain(&reports) {
        let sequence = &way.sequence;
        let moments = compared.plays(sequence);
        let from = part(&sequence.events, &moments);
        // These events come with the last part, and a report of the rules
        // counts by its rule: the factory's end post-processes.
        let of_the_rest = |event: &Event| matches!(event.what, What::ToRest | What::Changed);
        let early = !sequence.events.iter().any(of_the_rest);
        if early && from as u64 > way.step.max(3) {
            later.push(format!(
                "{}: {from:?}, the rules say {}",
                sequence.name, way.step
            ));
        }
        let name = format!("{}, {}", sequence.name, sequence.setup.name);
        text.push('\n');
        text.push_str(&told::paragraph(&name, from, &sequence.events, &moments));
        for (nr, says) in way.records.iter().enumerate() {
            let Some(says) = says else { continue };
            // What a release comes to the next moment of a report says.
            let waits = |event: &Event| event.what == What::Waits;
            if sequence.events.get(nr + 1).is_some_and(waits)
                && matches!(sequence.events[nr].what, What::Release(_))
            {
                continue;
            }
            let of_it = |moment: &&Moment| moment.event == nr;
            let then = moments.iter().find(of_it).unwrap();
            let records = recorded(then);
            if records != says {
                let event = told::written(&sequence.events[nr..=nr]);
                text.push_str(&format!(
                    "  the rules: {says} after {event}, today {records}\n"
                ));
            }
        }
    }
    told::hold_to_file("rules.txt", &text);
    assert!(later.is_empty(), "played from a later part on: {later:#?}");
    compared.ends("the ways of the rules");
}

/// What is recorded at `moment`, as `rules_cases.json` writes it.
fn recorded(moment: &Moment) -> &'static str {
    match moment.stands.records {
        None => "none",
        Some(super::Recorded::Secret) => "secret",
        Some(super::Recorded::Text) => "text",
        Some(super::Recorded::Instruction) => "instruction",
    }
}

/// Today's flow has no such workflow, so the new one is held to what the rules
/// say is recorded after each event: above all, the key drawn to end a
/// recording ends it.
#[test]
fn a_workflow_without_a_way_back_records_what_the_rules_say() {
    if super::new::today_alone() {
        return;
    }
    let ways = files::ways_without_a_way_back();
    assert_eq!(ways.len(), 8);
    for way in &ways {
        let events = &way.sequence.events;
        let moments = played::<New>(&way.sequence);
        for (nr, says) in way.records.iter().enumerate() {
            let Some(says) = says else { continue };
            // Once all of the event is carried out.
            let then = moments.iter().rfind(|moment| moment.event == nr);
            let name = &way.sequence.name;
            let after = told::written(&events[..=nr]);
            assert_eq!(recorded(then.unwrap()), says, "{name}: after {after}");
        }
    }
}

/// The player here and the one of the proof of today's workflow
/// (`workflow_today_tests.rs`), made apart from each other, see today's
/// flow do the same with the sequences that proof keeps: every third here,
/// all of them on purpose.
#[test]
fn every_kept_sequence_does_what_its_file_says() {
    kept_sequences_do_what_their_file_says(3);
}

#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn every_kept_sequence_does_what_its_file_says_without_exception() {
    kept_sequences_do_what_their_file_says(1);
}

fn kept_sequences_do_what_their_file_says(every: usize) {
    let mut compared = Compared::default();
    let mut wrong = Vec::new();
    let kept = files::kept_sequences();
    assert!(kept.len() > 5_000, "only {}", kept.len());
    for one in kept.iter().step_by(every) {
        let moments = compared.plays(&one.sequence);
        let did: Vec<String> = moments
            .iter()
            .flat_map(|moment| &moment.seen)
            .filter_map(as_kept)
            .collect();
        // Which keys reach the app is told there only of one held back.
        let says = one.did.iter().filter(|did| !did.starts_with("pass "));
        let says: Vec<String> = says.cloned().collect();
        if did != says {
            wrong.push(format!(
                "{} {}\n  file {says:?}\n  here {did:?}",
                one.sequence.name,
                told::written(&one.sequence.events)
            ));
        }
    }
    let first: Vec<&String> = wrong.iter().take(8).collect();
    assert!(
        first.is_empty(),
        "{} of {}: {first:#?}",
        wrong.len(),
        kept.len()
    );
    compared.ends("the kept sequences");
}

/// What is seen, as the proof's file writes it.
fn as_kept(seen: &Seen) -> Option<String> {
    use super::super::today::Did;
    use super::Recorded;
    let did = match seen {
        Seen::Begins(Recorded::Text) => Did::Start,
        Seen::Begins(Recorded::Secret) => Did::StartSecret,
        Seen::Shows => Did::Reveal,
        Seen::GoesOn => Did::Instruction,
        Seen::Dropped => Did::Discard,
        Seen::Cancelled { .. } => Did::Cancel,
        Seen::Ends(outcome) => Did::End(outcome.clone()),
        _ => return None,
    };
    Some(super::super::workflow_proof::did_text(&did))
}

// ---- Every short sequence ----------------------------------------------------------

/// Everything a hand can do next, each with its moment: `down` are the keys
/// down, each since when. Where there is `other`, a profile, its app comes to
/// the front or goes again, instead of what cancels and the commands.
fn next(
    setup_keys: &[String],
    down: &[(String, u64)],
    done: &[Event],
    at_work: bool,
    other: Option<&'static str>,
) -> Vec<Event> {
    let now = done.last().map(|event| event.at);
    let front = done.iter().rev().find_map(|event| match event.what {
        What::Profile(front) => Some(front),
        _ => None,
    });
    let moments = match now {
        None => vec![0],
        Some(now) => {
            // Shorter or longer than the hold time, where one runs.
            let runs = down.iter().any(|(_, since)| since + HOLD_MS > now);
            if runs {
                vec![now + 90, now + 400]
            } else {
                vec![now + 90]
            }
        }
    };
    let names: Vec<String> = down.iter().map(|(keys, _)| keys.clone()).collect();
    let mut all = Vec::new();
    for at in moments {
        let mut add = |what: What| all.push(Event { at, what });
        for keys in setup_keys {
            if names.len() < 2 && !sequences::shares_a_key(&names, keys) {
                add(What::Press(keys.clone()));
            }
        }
        for keys in &names {
            add(What::Release(keys.clone()));
        }
        if other.is_some() {
            let is_there = front.flatten().is_some();
            add(What::Profile(other.filter(|_| !is_there)));
        } else {
            add(What::Escape);
            add(What::Cancel);
            add(What::Command(TOGGLE));
            add(What::Command(TOGGLE_POST_PROCESS));
        }
        if at_work {
            add(What::Finished);
        }
    }
    all
}

/// Both flows somewhere in a sequence.
struct At<N> {
    events: Vec<Event>,
    /// The keys down, each since when.
    down: Vec<(String, u64)>,
    today: Player<Today>,
    new: Player<N>,
}

impl<N: Flow> At<N> {
    fn then(&self, event: Event) -> Self {
        let mut then = Self {
            events: self.events.clone(),
            down: self.down.clone(),
            today: self.today.clone(),
            new: self.new.clone(),
        };
        match &event.what {
            What::Press(keys) => then.down.push((keys.clone(), event.at)),
            What::Release(keys) => then.down.retain(|(one, _)| one != keys),
            _ => {}
        }
        then.today.event(&event);
        then.new.event(&event);
        then.events.push(event);
        then
    }
}

/// Told of a sequence, and of what today's flow and the new one made of it.
type Visit<'v> = &'v mut dyn FnMut(&[Event], &[Moment], &[Moment]);

/// Both flows on every sequence of up to `longest` events, or the first
/// `most` of them, shorter ones first, each handed to `visit` with what the
/// two did; `other` as [`next`] has it.
pub(super) fn every_short<N: Flow>(
    setup: &Arc<Setup>,
    new: N,
    other: Option<&'static str>,
    longest: usize,
    most: usize,
    visit: Visit,
) {
    /// The sequences `more` events longer than `one`: only one way from the
    /// beginning is kept at a time, since a flow with its settings is large.
    fn longer<N: Flow>(
        one: At<N>,
        more: usize,
        (keys, other): (&[String], Option<&'static str>),
        left: &mut usize,
        visit: Visit,
    ) {
        if *left == 0 {
            return;
        }
        if more == 0 {
            *left -= 1;
            let (today, new) = (one.today.plays_on(), one.new.plays_on());
            visit(&one.events, &today.moments, &new.moments);
            return;
        }
        for event in next(keys, &one.down, &one.events, one.today.at_work > 0, other) {
            longer(one.then(event), more - 1, (keys, other), left, visit);
        }
    }
    let keys = sequences::keys_in(setup);
    let mut left = most;
    for length in 1..=longest {
        let first = At {
            events: Vec::new(),
            down: Vec::new(),
            today: Player::new(Today::begin(setup), false),
            new: Player::new(new.clone(), false),
        };
        longer(first, length, (&keys, other), &mut left, visit);
    }
}

/// The sum of lines, as `sha256sum` gives it.
struct Lines {
    sum: Sha256,
    count: usize,
    kept: String,
}

impl Lines {
    fn new() -> Self {
        Self {
            sum: Sha256::new(),
            count: 0,
            kept: String::new(),
        }
    }

    fn add(&mut self, line: &str, keeps: bool) {
        self.sum.update(line.as_bytes());
        self.sum.update(b"\n");
        self.count += 1;
        if keeps {
            self.kept.push_str(line);
            self.kept.push('\n');
        }
    }

    fn told(self, name: &str) -> String {
        format!(
            "\n## {name}\n{} sequences, sha256 {}\n{}",
            self.count,
            self.sum.hex(),
            self.kept
        )
    }
}

const LINES_HEAD: &str = "\
# What today's flow does, as src-tauri/crates/danywhere-core/src/transcription_coordinator/side_by_side/
# plays it; its tests write this file anew with DANYWHERE_WRITE_SEQUENCES=1.
# A line per sequence: its events, each with its moment in ms, what followed,
# and in brackets what is shown a second later. Of many only the number and the
# SHA-256 of their lines are kept.
";

#[test]
fn every_short_sequence_of_the_factory_s_keys_comes_out_alike() {
    let text = short_of(
        setups::as_new,
        3,
        usize::MAX,
        "every sequence up to three events",
    );
    told::hold_to_file("factory.txt", &text);
}

/// The first three hundred sequences of the user's keys on each system with
/// each library.
#[test]
fn every_short_sequence_of_the_user_s_keys_comes_out_alike() {
    let what = "the user's keys, every sequence up to three events";
    let text = short_of(setups::users, 3, 300, what);
    told::hold_to_file("users_keys.txt", &text);
}

/// The user's keys, with an app in front now and then whose profile has the
/// factory's: every sequence of up to three events in which it comes.
#[test]
fn the_user_s_keys_and_another_profile_come_out_alike() {
    let mut compared = Compared::default();
    let comes = |event: &Event| matches!(event.what, What::Profile(Some(_)));
    for (platform, library) in computers() {
        let setup = setups::users_and_factory(platform, library);
        let other = Some(setups::FACTORY.1);
        let new = New::begin(&setup);
        every_short(
            &setup,
            new,
            other,
            3,
            usize::MAX,
            &mut |events, today, new| {
                if events.iter().any(comes) {
                    compared.takes("another profile", &setup, events, [today, new]);
                }
            },
        );
    }
    compared.ends("the user's keys and another profile");
}

/// Longer ones, two hundred thousand on each system with each library.
#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn every_longer_sequence_of_the_factory_s_keys_comes_out_alike() {
    short_of(
        setups::as_new,
        5,
        200_000,
        "every sequence up to five events",
    );
}

fn short_of(
    keys: fn(KeyPlatform, KeyboardImplementation) -> Arc<Setup>,
    longest: usize,
    most: usize,
    what: &str,
) -> String {
    let mut text = LINES_HEAD.to_string();
    let mut compared = Compared::default();
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let setup = keys(platform, library);
            let mut lines = Lines::new();
            every_short(
                &setup,
                New::begin(&setup),
                None,
                longest,
                most,
                &mut |events, today, new| {
                    compared.takes(what, &setup, events, [today, new]);
                    lines.add(&told::line(events, today), events.len() <= 2);
                },
            );
            text.push_str(&lines.told(&setup.name));
        }
    }
    compared.ends(what);
    text
}

/// Every workflow of the tests' files: the first short sequences of each,
/// and a few by chance.
#[test]
fn every_workflow_of_the_tests_files_comes_out_alike() {
    let mut compared = Compared::default();
    let mut text = LINES_HEAD.to_string();
    let setups = files::workflows_of_files();
    assert!(setups.len() > 250, "only {}", setups.len());
    for setup in &setups {
        let mut lines = Lines::new();
        every_short(
            setup,
            New::begin(setup),
            None,
            2,
            30,
            &mut |events, today, new| {
                compared.takes(&setup.name, setup, events, [today, new]);
                lines.add(&told::line(events, today), false);
            },
        );
        for sequence in sequences::by_chance(setup, 2, 14, 0x5eed_2026_1227) {
            let moments = compared.plays(&sequence);
            lines.add(&told::line(&sequence.events, &moments), false);
        }
        text.push_str(&lines.told(&setup.name));
    }
    told::hold_to_file("files.txt", &text);
    compared.ends("the workflows of the tests' files");
}

// ---- By chance ------------------------------------------------------------------------

/// The workflows the sequences by chance are played on, on `platform`.
fn chances(platform: KeyPlatform) -> Vec<Arc<Setup>> {
    let mut all = vec![
        setups::as_new(platform, HandyKeys),
        setups::f9_and_t(platform, HandyKeys),
        setups::while_down(platform, HandyKeys),
        setups::secret(platform, HandyKeys),
        setups::users(platform, HandyKeys),
    ];
    all.push(setups::starts_at_release(platform, HandyKeys));
    all.push(setups::hold_runs_on(platform, HandyKeys));
    all.push(setups::no_key_ends(platform, HandyKeys));
    all
}

#[test]
fn whatever_happens_comes_out_alike_and_what_always_holds_holds() {
    let text = by_chance(15, "by chance");
    if computers().len() > 1 {
        told::hold_to_file("chance.txt", &text);
    }
}

#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn whatever_happens_comes_out_alike_at_length() {
    by_chance(2_000, "by chance, at length");
}

fn by_chance(count: usize, what: &str) -> String {
    let mut compared = Compared::default();
    let mut dead_after: BTreeMap<String, usize> = BTreeMap::new();
    let mut text = LINES_HEAD.to_string();
    let computers = computers();
    let with_ours = computers
        .iter()
        .filter(|(_, library)| *library == HandyKeys);
    for platform in with_ours.map(|(platform, _)| *platform) {
        for setup in chances(platform) {
            let mut lines = Lines::new();
            for (nr, sequence) in
                sequences::by_chance(&setup, count, 24, 0x5eed_0803 ^ platform as u64)
                    .iter()
                    .enumerate()
            {
                let today = played_by(Today::begin(&setup), sequence);
                let new = played_by(New::begin(&setup), sequence);
                let both = [today.moments.as_slice(), new.moments.as_slice()];
                compared.takes(&sequence.name, &setup, &sequence.events, both);
                lines.add(&told::line(&sequence.events, &today.moments), nr < 3);
                if today
                    .moments
                    .last()
                    .is_some_and(|moment| dead(&moment.stands))
                {
                    *dead_after.entry(setup.name.clone()).or_default() += 1;
                }
                let ends = [
                    ("today's", ends_by_a_key(today, sequence)),
                    ("the new", ends_by_a_key(new, sequence)),
                ];
                for (flow, _) in ends.iter().filter(|(_, ends)| !ends) {
                    compared.wrong.push(Wrong {
                        kind: format!("{flow} flow: no key ends the recording"),
                        name: sequence.name.clone(),
                        setup: setup.clone(),
                        events: sequence.events.clone(),
                    });
                }
            }
            text.push_str(&lines.told(&setup.name));
        }
    }
    // Known of today's flow: `meant.txt`, 1 and 19.
    eprintln!("{what}: no key does anything at the end of {dead_after:?}");
    let known = |name: &&String| name.starts_with("starts-at-release");
    let unknown: Vec<&String> = dead_after.keys().filter(|name| !known(name)).collect();
    assert!(unknown.is_empty(), "no key does anything on {unknown:?}");
    compared.ends(what);
    text
}

/// Every key is up and nothing is worked on any more: some key ends what is
/// recorded still.
fn ends_by_a_key<F: Flow>(mut player: Player<F>, sequence: &Sequence) -> bool {
    let mut now = sequence.events.last().map_or(0, |event| event.at) + 2_000;
    while player.at_work > 0 {
        let what = What::Finished;
        player.event(&Event { at: now, what });
        now += 100;
    }
    player.until(now);
    a_key_ends_it(&player, now)
}

// ---- The comparison itself ---------------------------------------------------------------

/// A mistake built in on purpose is found, as a difference nothing means.
#[test]
fn a_mistake_is_found() {
    let platform = KeyPlatform::Macos;
    let groups = sequences::dangerous(platform, HandyKeys);
    for mistake in MISTAKES {
        let mut found = Vec::new();
        for sequence in groups.iter().flat_map(|group| &group.sequences) {
            let today = played::<Today>(sequence);
            let new = played_by(Second::with(&sequence.setup, mistake), sequence).moments;
            let differs = differences(&sequence.setup, &sequence.events, &today, &new);
            if differs
                .iter()
                .any(|one| one.of != Of::Keys && one.meant.is_none())
            {
                found.push(format!("{}, {}", sequence.name, sequence.setup.name));
            }
        }
        eprintln!(
            "{mistake:?} is found by {} sequences: {found:#?}",
            found.len()
        );
        let one = match mistake {
            Mistake::ForgetsAtWork => "a tap starts once it is worked through",
            Mistake::DeafAfterEscape => "hold, escape, the prefix, let go of both",
            Mistake::KeepsTheProfile => "tap, another end there",
            Mistake::HidesTheInstruction => "escape in the instruction, its key held",
        };
        assert!(
            found.iter().any(|name| name.starts_with(one)),
            "{mistake:?} isn't found by {one:?}: {found:#?}"
        );
    }
}

/// What always holds is looked at: a microphone left open is told.
#[test]
fn a_microphone_left_open_is_found() {
    let setup = setups::as_new(KeyPlatform::Macos, HandyKeys);
    let words = "0 press $key, 60 release $key, 1000 press $key, 1060 release $key, 2000 finished";
    let sequence = sequences::sequence(&setup, "tap and tap", words);
    let mut moments = played::<Today>(&sequence);
    assert!(broken(&sequence.events, &moments).is_empty());
    moments.last_mut().unwrap().stands.microphone = true;
    assert!(!broken(&sequence.events, &moments).is_empty(), "left open");
    let mut moments = played::<Today>(&sequence);
    moments[2].stands.microphone = false;
    assert_eq!(moments[2].stands.shown, Shown::Records);
    assert!(!broken(&sequence.events, &moments).is_empty(), "shut");
    let mut moments = played::<Today>(&sequence);
    for moment in &mut moments {
        moment.seen.retain(|seen| !matches!(seen, Seen::Ends(_)));
    }
    assert!(!broken(&sequence.events, &moments).is_empty(), "never ends");
}

#[test]
fn an_event_s_words_are_read_as_they_are_written() {
    for platform in SYSTEMS {
        for group in sequences::dangerous(platform, HandyKeys) {
            for sequence in &group.sequences {
                let words = told::written(&sequence.events);
                assert_eq!(told::read(&words), sequence.events, "{words}");
            }
        }
    }
}
