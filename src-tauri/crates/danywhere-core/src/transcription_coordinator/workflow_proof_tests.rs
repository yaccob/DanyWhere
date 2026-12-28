//! The proof that the workflow decides what today's coordinator decides
//! (the plan of the workflows, 2c, probe 1), over every sequence of keys a
//! hand can make, up to a length: each of the profile's combinations
//! pressed while its main key is up and released while it is down (at
//! most three down at once), another key, Escape and the two commands from
//! outside, the time between two events shorter (90 ms) or longer
//! (400 ms) than the hold time (300 ms) while a key's hold time runs, or
//! ending exactly where the first hold time still running runs out (a
//! release then counts as held), never shorter than 90 ms, since the
//! 50 ms after a release and the 30 ms of a bounce lie outside the
//! workflow; the longer one is the time running out. Both come to the same
//! [`Did`]s, each end with all its values ([`super::today::Outcome`]), on
//! each system with each keyboard library, for:
//!
//! - the factory's keys of each system, as a new installation has them
//!   and as variant b had them before 2026-12-16;
//! - the keys of `workflow_tests.rs` and the user's keys
//!   (`workflow::tests::users_keys`);
//! - the defaults and each profile of every settings file of
//!   `danywhere-storage/settings-files/`;
//! - lists made at random with a fixed seed (`workflow::tests::random_lists`).
//!
//! The length is the largest, up to [`LONGEST`], at which a case has at
//! most [`ALWAYS`] sequences; [`every_sequence_up_to_the_longest`], run
//! on purpose, takes up to [`ON_PURPOSE`]. What today's coordinator does
//! with them is kept as files beside the workflow's tests, which the
//! workflow's run is held to once the coordinator is gone: for every case
//! its length, its number of sequences and the SHA-256 of their lines, and
//! for the factory's keys the lines themselves
//! (`today_sequences.txt`, `today_sequences_long.txt`). With
//! `DANYWHERE_WRITE_SEQUENCES=1` a test writes its file anew.

use std::path::{Path, PathBuf};

use super::runner::{workflows_of, Runner};
use super::sha::Sha256;
use super::today::{Did, Key, Leave, Outcome, Today, HOLD_MS};
use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::{KeyboardImplementation, SystemFacts};
use crate::workflow::{TOGGLE, TOGGLE_POST_PROCESS};

/// The time between two events shorter than the hold time, and longer.
const SHORT: u64 = 90;
const LONG: u64 = 400;
/// At most this many combinations down at once.
const MOST_DOWN: usize = 3;
/// The longest sequence.
const LONGEST: usize = 8;
/// At most this many sequences per case in the test that always runs: for
/// the keys every case of the file is about (the factory's, variant b's,
/// the user's and those of `workflow_tests.rs`), and for the others.
pub(super) const ALWAYS: [usize; 2] = [20_000, 800];
/// At most this many in the test run on purpose.
const ON_PURPOSE: [usize; 2] = [600_000, 20_000];
/// The factory's lines go into the file up to this length.
const WHOLE_LENGTH: usize = 3;

pub(super) const SYSTEMS: [KeyPlatform; 3] =
    [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];
pub(super) const LIBRARIES: [KeyboardImplementation; 2] = [
    KeyboardImplementation::HandyKeys,
    KeyboardImplementation::Tauri,
];

/// The differences between today's coordinator and the workflow that the
/// card of the proof reports, each by its name, in the order of
/// [`Leave::of`]'s bits. A sequence whose two sides differ counts as the
/// smallest set of them (in the order of their masks) without which today
/// comes to what the workflow does; where none does, it is unexplained,
/// which fails the proof.
pub(super) const KNOWN: [&str; 3] = [
    "end-on-unregistered",
    "key-after-command",
    "library-refuses",
];

/// The differences of [`KNOWN`] decided as today (A239: "end-on-unregistered"
/// and "library-refuses"), by their bits: the workflow does what today's
/// coordinator does there, so none of them may count.
const DECIDED_AS_TODAY: u8 = 0b101;

/// Every set of [`KNOWN`] but the empty one, smaller ones first.
fn known_sets() -> Vec<u8> {
    let mut masks: Vec<u8> = (1..(1u8 << KNOWN.len())).collect();
    masks.sort_by_key(|mask| (mask.count_ones(), *mask));
    masks
}

/// The names of the set `mask`.
pub(super) fn known_name(mask: u8) -> String {
    KNOWN
        .iter()
        .enumerate()
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .map(|(_, name)| *name)
        .collect::<Vec<_>>()
        .join("+")
}

/// One profile's keys on one system with one keyboard library.
pub(super) struct Case {
    pub name: String,
    pub platform: KeyPlatform,
    pub library: KeyboardImplementation,
    pub values: ProfileValues,
    /// Its lines go into the file whole (the factory's keys).
    pub whole: bool,
    /// It gets the larger budget of [`ALWAYS`] and [`ON_PURPOSE`].
    pub main: bool,
}

pub(super) fn system_name(platform: KeyPlatform) -> &'static str {
    match platform {
        KeyPlatform::Macos => "macos",
        KeyPlatform::Windows => "windows",
        KeyPlatform::Linux => "linux",
    }
}

pub(super) fn library_name(library: KeyboardImplementation) -> &'static str {
    match library {
        KeyboardImplementation::HandyKeys => "handy-keys",
        KeyboardImplementation::Tauri => "tauri",
        KeyboardImplementation::None => "none",
    }
}

pub(super) fn facts(platform: KeyPlatform) -> SystemFacts {
    SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    }
}

/// A new installation's values on `platform`.
fn factory(platform: KeyPlatform) -> ProfileValues {
    ProfileValues::from_settings(&crate::settings::get_default_settings_for(&facts(platform)))
}

/// The values of an installation from before 2026-12-16 on `platform`,
/// with variant b's ends and hold shortcuts.
fn variant_b(platform: KeyPlatform) -> ProfileValues {
    let mut values = factory(platform);
    values.end_keys = crate::end_keys::variant_b_end_keys_on(
        platform,
        &crate::end_keys::FactoryEndNames::for_locale("en"),
    );
    values.hold_keys = crate::start_keys::variant_b_hold_keys_on(platform);
    values
}

/// The layers of every settings file kept since 0.8.0, as the app opens
/// it on `platform`: the defaults, then each profile.
fn settings_files(platform: KeyPlatform) -> Vec<(String, ProfileValues)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../danywhere-storage/settings-files");
    let mut versions: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
        .filter(|name| folder.join(name).join("settings_store.json").is_file())
        .collect();
    versions.sort();
    assert!(
        versions.len() >= 9,
        "only {versions:?} in {}",
        folder.display()
    );
    let mut layers = Vec::new();
    for version in versions {
        let text =
            std::fs::read_to_string(folder.join(&version).join("settings_store.json")).unwrap();
        let stored: serde_json::Value = serde_json::from_str(&text).unwrap();
        let settings = crate::settings::loaded_for(&facts(platform), stored["settings"].clone());
        let defaults = settings
            .default_values
            .clone()
            .unwrap_or_else(|| ProfileValues::from_settings(&settings));
        layers.push((format!("file {version} defaults"), defaults));
        for profile in &settings.profiles {
            layers.push((
                format!("file {version} profile {}", profile.id),
                profile.values.clone(),
            ));
        }
    }
    layers
}

/// Every case, in a fixed order.
pub(super) fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    let mut add = |name: String, platform, library, values: ProfileValues, weight: u8| {
        cases.push(Case {
            name: format!(
                "{name} on {} with {}",
                system_name(platform),
                library_name(library)
            ),
            platform,
            library,
            values,
            whole: weight == 2,
            main: weight >= 1,
        });
    };
    for platform in SYSTEMS {
        for library in LIBRARIES {
            add("factory".into(), platform, library, factory(platform), 2);
            add(
                "variant b".into(),
                platform,
                library,
                variant_b(platform),
                1,
            );
            add(
                "the keys of workflow_tests".into(),
                platform,
                library,
                super::workflow::values(),
                1,
            );
            add(
                "the user's keys".into(),
                platform,
                library,
                crate::workflow::tests::users_keys::users_keys(),
                1,
            );
        }
    }
    for library in LIBRARIES {
        add(
            "the macOS keys of workflow_tests".into(),
            KeyPlatform::Macos,
            library,
            super::workflow::mac_values(),
            1,
        );
    }
    for platform in SYSTEMS {
        for library in LIBRARIES {
            for (name, values) in settings_files(platform) {
                add(name, platform, library, values, 0);
            }
        }
    }
    use crate::workflow::tests::random_lists::{random_values, Numbers};
    let base = ProfileValues::from_settings(&crate::settings::get_default_settings_for(&facts(
        KeyPlatform::Linux,
    )));
    let mut numbers = Numbers(0x0218_5eed_2026_1217);
    for index in 0..60 {
        let values = random_values(&mut numbers, &base);
        let platform = SYSTEMS[index % 3];
        let library = LIBRARIES[(index / 3) % 2];
        add(
            format!("random lists {index}"),
            platform,
            library,
            values,
            0,
        );
    }
    cases
}

/// The combinations a hand can press for `values` on `platform`: every
/// entry's of the four lists, and an instruction key's with a hold
/// shortcut's modifiers, which the system reports while that one is held;
/// each once.
fn combinations(values: &ProfileValues, platform: KeyPlatform) -> Vec<&'static str> {
    let mut combos: Vec<String> = Vec::new();
    let lists = values
        .start_keys
        .iter()
        .map(|key| key.shortcut.clone())
        .chain(values.hold_keys.iter().map(|key| key.shortcut.clone()))
        .chain(values.end_keys.iter().map(|key| key.shortcut.clone()))
        .chain(
            values
                .instruction_keys
                .iter()
                .map(|key| key.shortcut.clone()),
        )
        .chain(
            crate::instruction_keys::bindings_while_holding_on(
                &values.instruction_keys,
                &values.hold_keys,
                platform,
            )
            .into_iter()
            .map(|binding| binding.current_binding),
        );
    for combo in lists {
        let combo = combo.trim().to_string();
        if combo.is_empty()
            || combos
                .iter()
                .any(|other| crate::key_sides::identical_press(other, &combo) || *other == combo)
        {
            continue;
        }
        combos.push(combo);
    }
    // Test code: each case's few names live as long as the test.
    combos
        .into_iter()
        .map(|combo| &*Box::leak(combo.into_boxed_str()))
        .collect()
}

/// The key that has to be up for `combo` to go down.
fn main_key(combo: &str) -> &str {
    combo.rsplit('+').next().unwrap_or(combo).trim()
}

/// Every sequence of up to `longest` events over `combos`, each handed to
/// `visit` as it is made, shorter ones before the longer ones they begin.
fn each_sequence(combos: &[&'static str], longest: usize, visit: &mut dyn FnMut(&[Key])) {
    fn go(
        combos: &[&'static str],
        longest: usize,
        keys: &mut Vec<Key>,
        down: &mut Vec<(&'static str, u64)>,
        now: u64,
        visit: &mut dyn FnMut(&[Key]),
    ) {
        if !keys.is_empty() {
            visit(keys);
        }
        if keys.len() == longest {
            return;
        }
        // The first hold time that runs out after now: the gap that ends
        // there exactly, where it is neither of the two and not shorter
        // than the shorter one, so that no gap comes within the 50 ms of
        // `RELEASE_GRACE` or the 30 ms of `DEBOUNCE`, which lie outside the
        // workflow (`workflow.rs`, "Outside the workflow").
        let due = down
            .iter()
            .map(|(_, since)| since + HOLD_MS)
            .filter(|due| *due > now)
            .min();
        let mut gaps: Vec<u64> = if keys.is_empty() {
            vec![0]
        } else if due.is_some() {
            vec![SHORT, LONG]
        } else {
            vec![SHORT]
        };
        if let Some(exact) = due.map(|due| due - now) {
            if !keys.is_empty() && exact >= SHORT && !gaps.contains(&exact) {
                gaps.push(exact);
            }
        }
        for gap in gaps {
            let at = now + gap;
            let mut next: Vec<Key> = Vec::new();
            if down.len() < MOST_DOWN {
                for &combo in combos {
                    if !down
                        .iter()
                        .any(|(held, _)| main_key(held) == main_key(combo))
                    {
                        next.push(Key::Down(at, combo));
                    }
                }
            }
            for &(held, _) in down.iter() {
                next.push(Key::Up(at, held));
            }
            next.push(Key::Other(at));
            next.push(Key::Escape(at));
            next.push(Key::Command(at, TOGGLE));
            next.push(Key::Command(at, TOGGLE_POST_PROCESS));
            for key in next {
                let before = down.clone();
                match key {
                    Key::Down(_, combo) => down.push((combo, at)),
                    Key::Up(_, combo) => down.retain(|(held, _)| *held != combo),
                    _ => {}
                }
                keys.push(key);
                go(combos, longest, keys, down, at, visit);
                keys.pop();
                *down = before;
            }
        }
    }
    go(combos, longest, &mut Vec::new(), &mut Vec::new(), 0, visit);
}

/// How many sequences of up to `longest` events there are over `combos`.
fn count(combos: &[&'static str], longest: usize) -> usize {
    let mut n = 0;
    each_sequence(combos, longest, &mut |_| n += 1);
    n
}

/// The longest length up to [`LONGEST`] with at most `most` sequences.
fn length_within(combos: &[&'static str], most: usize) -> usize {
    let mut length = 1;
    while length < LONGEST && count(combos, length + 1) <= most {
        length += 1;
    }
    length
}

fn key_text(key: &Key) -> String {
    match *key {
        Key::Down(at, combo) => format!("{at} down {combo}"),
        Key::Up(at, combo) => format!("{at} up {combo}"),
        Key::Command(at, name) => format!("{at} command {name}"),
        Key::Switch(at, to) => format!("{at} switch {to}"),
        Key::Escape(at) => format!("{at} escape"),
        Key::Other(at) => format!("{at} other"),
    }
}

fn outcome_text(outcome: &Outcome) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(post) = &outcome.post {
        let mut text = "post".to_string();
        if post.instruction {
            text.push_str("+instruction");
        }
        if let Some(prompt) = &post.prompt {
            text.push_str(&format!("+prompt:{prompt}"));
        }
        if post.earlier {
            text.push_str("+earlier");
        }
        if post.context {
            text.push_str("+context");
        }
        parts.push(text);
    }
    parts.push(
        if outcome.insert {
            "insert"
        } else {
            "clipboard"
        }
        .to_string(),
    );
    if !outcome.text.is_empty() {
        parts.push(format!(
            "text:{}",
            serde_json::to_string(&outcome.text).unwrap()
        ));
    }
    for key in &outcome.keys {
        parts.push(format!("key:{key}"));
    }
    if outcome.text_pieces {
        parts.push(format!("text-pieces:{}", outcome.text_after));
    } else {
        parts.push("text-pieces:stay".to_string());
    }
    parts.push(format!("context:{}", outcome.context_after));
    format!("end({})", parts.join(" "))
}

pub(super) fn did_text(did: &Did) -> String {
    match did {
        Did::Start => "start".to_string(),
        Did::StartSecret => "secret".to_string(),
        Did::Reveal => "reveal".to_string(),
        Did::Instruction => "instruction".to_string(),
        Did::Discard => "discard".to_string(),
        Did::Pass(key) => format!("pass {key}"),
        Did::Cancel => "cancel".to_string(),
        Did::End(outcome) => outcome_text(outcome),
    }
}

/// A sequence and what it did, as the files write it.
pub(super) fn line(keys: &[Key], did: &[Did]) -> String {
    let keys: Vec<String> = keys.iter().map(key_text).collect();
    let did: Vec<String> = did.iter().map(did_text).collect();
    let did = if did.is_empty() {
        "nothing".to_string()
    } else {
        did.join(", ")
    };
    format!("{} => {did}", keys.join(", "))
}

/// What a case came to.
pub(super) struct Proved {
    pub(super) length: usize,
    pub(super) sequences: usize,
    pub(super) sum: String,
    /// The lines, where the case keeps them whole.
    pub(super) lines: Vec<String>,
    /// The sequences whose two sides differ unexplained, the first few.
    pub(super) differ: Vec<String>,
    pub(super) differing: usize,
    /// How many differ as each set of [`KNOWN`] says, by its mask.
    pub(super) known: std::collections::BTreeMap<u8, usize>,
    /// The sequences whose last key the run of the workflow inside today's
    /// coordinator (`transcription_coordinator::follow`) decided otherwise,
    /// the first few, and how many.
    pub(super) follow_differ: Vec<String>,
    pub(super) follow_differing: usize,
}

/// Every sequence of `case` up to the length with at most `most` of them,
/// through today's coordinator and through the workflow, each side going
/// on from the sequence it begins with.
fn prove(case: &Case, most: usize) -> Proved {
    let values = std::slice::from_ref(&case.values);
    prove_with(
        case,
        most,
        workflows_of(values, case.platform, case.library),
    )
}

/// [`prove`] with the workflow's side running `workflows` (one, the
/// case's), not the one its lists make: the stored one of settings the
/// workflow moved into (`workflow_moved_tests.rs`).
pub(super) fn prove_with(
    case: &Case,
    most: usize,
    workflows: Vec<crate::workflow::Made>,
) -> Proved {
    let combos = combinations(&case.values, case.platform);
    let length = length_within(&combos, most);
    let values = std::slice::from_ref(&case.values);
    let mut proved = Proved {
        length,
        sequences: 0,
        sum: String::new(),
        lines: Vec::new(),
        differ: Vec::new(),
        differing: 0,
        known: Default::default(),
        follow_differ: Vec::new(),
        follow_differing: 0,
    };
    let mut sha = Sha256::new();
    let today = Today::starting(
        case.values.clone(),
        case.platform,
        case.library,
        Leave::default(),
    );
    let runner = Runner::starting(&workflows, case.platform, case.library);
    let mut visit = |keys: &[Key], today: &Today, runner: &Runner| {
        if let Some(difference) = today.follow_difference() {
            proved.follow_differing += 1;
            if proved.follow_differ.len() < 12 {
                proved.follow_differ.push(format!(
                    "{}: {}\n  {difference}",
                    case.name,
                    keys.iter().map(key_text).collect::<Vec<_>>().join(" ")
                ));
            }
        }
        let (today, workflow) = (today.finished(), runner.finished());
        let text = line(keys, &today);
        let explained = (workflow != today)
            .then(|| {
                known_sets().into_iter().find(|mask| {
                    let leave = Leave::of(*mask);
                    Today::run_leaving(values, case.platform, case.library, leave, keys) == workflow
                })
            })
            .flatten();
        if workflow != today {
            let differ = format!(
                "{}{}:\n  today    {text}\n  workflow {}",
                case.name,
                explained.map_or(String::new(), |mask| format!(" ({})", known_name(mask))),
                line(keys, &workflow)
            );
            if let Some(path) = std::env::var_os("DANYWHERE_SEQUENCES_DIFFER") {
                use std::io::Write;
                let mut file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .unwrap();
                writeln!(file, "{differ}").unwrap();
            }
            if let Some(mask) = explained {
                *proved.known.entry(mask).or_default() += 1;
            } else {
                proved.differing += 1;
                if proved.differ.len() < 12 {
                    proved.differ.push(differ);
                }
            }
        }
        sha.update(text.as_bytes());
        sha.update(b"\n");
        if case.whole && keys.len() <= WHOLE_LENGTH {
            proved.lines.push(text);
        }
        proved.sequences += 1;
    };
    walk(&combos, length, today, runner, values, &mut visit);
    proved.sum = sha.hex();
    proved
}

/// [`each_sequence`] with both sides along: each sequence handed to
/// `visit` with today's coordinator and the workflow's run after it.
fn walk<'w>(
    combos: &[&'static str],
    longest: usize,
    today: Today,
    runner: Runner<'w>,
    profiles: &[ProfileValues],
    visit: &mut dyn FnMut(&[Key], &Today, &Runner<'w>),
) {
    let mut states: Vec<(Today, Runner<'w>)> = vec![(today, runner)];
    each_sequence(combos, longest, &mut |keys| {
        // `each_sequence` goes depth first: the states of the sequence's
        // beginning are those of the shorter keys before it.
        states.truncate(keys.len());
        let (mut today, mut runner) = states[keys.len() - 1].clone();
        let key = keys[keys.len() - 1];
        today.feed(key, profiles);
        runner.feed(key);
        visit(keys, &today, &runner);
        // A difference of the run inside the coordinator counts once, at
        // the key that made it.
        today.forget_follow_difference();
        states.push((today, runner));
    });
}

pub(super) fn file_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/workflow/tests")
        .join(name)
}

const FILE_HEAD: &str = "\
# What today's coordinator does with every sequence of keys a hand can make,
# up to a length, for each case of
# src-tauri/crates/danywhere-core/src/transcription_coordinator/workflow_proof_tests.rs,
# which makes this file: with DANYWHERE_WRITE_SEQUENCES=1 its test writes it anew.
# Per case: its name, the length, the number of sequences and the SHA-256 of
# their lines, each line ending in a newline, in the order the test makes them
# (sha256sum of those lines gives the same); for the factory's keys the lines
# follow. A line: the events, each with its time in ms, then \"=>\" and what
# happened. \"known difference\": how many of the case's sequences the
# workflow does otherwise, as the test's KNOWN names it.
";

/// The file of `proved`, as `name` keeps it.
fn file_text(proved: &[(&Case, Proved)], title: &str) -> String {
    let mut text = String::from(FILE_HEAD);
    text.push_str(&format!("# {title}\n"));
    for (case, proved) in proved {
        text.push_str(&format!(
            "\n## {}\nlength {}, {} sequences, sha256 {}\n",
            case.name, proved.length, proved.sequences, proved.sum
        ));
        for (mask, count) in &proved.known {
            text.push_str(&format!(
                "known difference {}: {count} sequences\n",
                known_name(*mask)
            ));
        }
        for line in &proved.lines {
            text.push_str(line);
            text.push('\n');
        }
    }
    text
}

/// Holds `text` to the file `name`, or writes it there with
/// `DANYWHERE_WRITE_SEQUENCES=1`.
fn hold_to_file(name: &str, text: &str) {
    let path = file_path(name);
    if std::env::var_os("DANYWHERE_WRITE_SEQUENCES").is_some_and(|value| value == "1") {
        std::fs::write(&path, text).unwrap();
        return;
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    if kept != text {
        let first = kept
            .lines()
            .zip(text.lines())
            .position(|(a, b)| a != b)
            .unwrap_or(kept.lines().count().min(text.lines().count()));
        panic!(
            "{} doesn't hold what today's coordinator does; first other line {}:\n  file  {}\n  today {}\n\
             (DANYWHERE_WRITE_SEQUENCES=1 writes it anew, where the change is meant)",
            path.display(),
            first + 1,
            kept.lines().nth(first).unwrap_or("<none>"),
            text.lines().nth(first).unwrap_or("<none>"),
        );
    }
}

/// Proves every case with at most `most` sequences each and holds today's
/// side to the file `name`.
fn prove_all(most: [usize; 2], name: &str, title: &str) {
    let started = std::time::Instant::now();
    // For a look at one case at another length: neither is held to a
    // file.
    let only = std::env::var("DANYWHERE_SEQUENCES_CASE").ok();
    let most_now = std::env::var("DANYWHERE_SEQUENCES_MOST")
        .ok()
        .and_then(|most| most.parse().ok());
    let looking = only.is_some() || most_now.is_some();

    let cases: Vec<Case> = cases()
        .into_iter()
        .filter(|case| only.as_deref().is_none_or(|only| case.name.contains(only)))
        .collect();
    // The cases are independent of each other: each thread takes the next
    // one not taken, and the results go back into the cases' order, so the
    // file is the same however many threads there are.
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut done: Vec<(usize, Proved)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(case) = cases.get(index) else {
                            return done;
                        };
                        let budget = most_now.unwrap_or(if case.main { most[0] } else { most[1] });
                        done.push((index, prove(case, budget)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap())
            .collect()
    });
    done.sort_by_key(|(index, _)| *index);
    let mut proved = Vec::new();
    let (mut differ, mut differing, mut sequences) = (Vec::new(), 0, 0);
    let (mut follow_differ, mut follow_differing) = (Vec::new(), 0);
    for (index, mut done) in done {
        follow_differing += done.follow_differing;
        follow_differ.append(&mut done.follow_differ);
        differing += done.differing;
        sequences += done.sequences;
        differ.append(&mut done.differ);
        proved.push((&cases[index], done));
    }
    eprintln!(
        "{} cases, {sequences} sequences, compared in {:.1} s on {threads} threads",
        cases.len(),
        started.elapsed().as_secs_f64()
    );
    assert!(
        follow_differing == 0,
        "in {follow_differing} of {sequences} sequences the workflow's run inside the \
         coordinator decided otherwise at the last key; the first ones:\n{}",
        follow_differ
            .into_iter()
            .take(40)
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(
        differing == 0,
        "{differing} of {sequences} sequences differ; the first ones:\n{}",
        differ.into_iter().take(40).collect::<Vec<_>>().join("\n")
    );
    // The registration follows the workflow, which registers an end on a
    // start or hold shortcut's combination this system doesn't register
    // (A) and counts a combination the library refuses as not registered
    // (D), as today: neither may explain a difference any more.
    let as_today: Vec<String> = proved
        .iter()
        .flat_map(|(case, proved)| {
            proved
                .known
                .iter()
                .filter(|(mask, _)| **mask & DECIDED_AS_TODAY != 0)
                .map(move |(mask, count)| format!("{}: {} {count}", case.name, known_name(*mask)))
        })
        .collect();
    assert!(
        as_today.is_empty(),
        "differences decided as today remain:\n{}",
        as_today.join("\n")
    );
    if looking {
        for (case, proved) in &proved {
            eprintln!(
                "{}: length {}, {} sequences",
                case.name, proved.length, proved.sequences
            );
        }
    } else {
        hold_to_file(name, &file_text(&proved, title));
    }
}

#[test]
fn every_sequence_of_every_case_is_alike_today_and_in_the_workflow() {
    prove_all(
        ALWAYS,
        "today_sequences.txt",
        &format!(
            "At most {} sequences per case of the factory's, variant b's, the user's and \
             workflow_tests' keys, {} per other case (the test that always runs).",
            ALWAYS[0], ALWAYS[1]
        ),
    );
}

#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn every_sequence_up_to_the_longest() {
    prove_all(
        ON_PURPOSE,
        "today_sequences_long.txt",
        &format!(
            "At most {} sequences per case of the factory's, variant b's, the user's and \
             workflow_tests' keys, {} per other case (the test run on purpose).",
            ON_PURPOSE[0], ON_PURPOSE[1]
        ),
    );
}

#[test]
fn the_sequences_are_every_one_a_hand_can_make() {
    // ⌃Space alone: down, then up, other, Escape and the two commands, at
    // each step; two lengths of time while it is down.
    let combos = ["ctrl+space"];
    assert_eq!(count(&combos, 1), 5);
    // After the press: 3 times (shorter, longer, the hold time exactly) ×
    // (up, other, escape, 2 commands); after anything else (nothing
    // down): 1 × (down, other, escape, 2 commands).
    assert_eq!(count(&combos, 2), 5 + 15 + 4 * 5);
    // The third time ends where the hold time runs out: a release exactly
    // then, right after the press and after one or two shorter times;
    // after three the rest (30 ms) would be shorter than the shorter one,
    // and no time is.
    let mut exact: Vec<usize> = Vec::new();
    each_sequence(&combos, 5, &mut |keys| {
        let mut before = 0;
        for key in keys {
            assert!(key.at() == 0 || key.at() - before >= SHORT, "{keys:?}");
            before = key.at();
        }
        if let [Key::Down(0, _), .., Key::Up(HOLD_MS, _)] = keys {
            exact.push(keys.len());
        }
    });
    exact.sort();
    exact.dedup();
    assert_eq!(exact, [2, 3, 4]);
    // Only what is up goes down, only what is down goes up, and ⌃⇥ and ⇥
    // share their main key.
    each_sequence(&["ctrl+space", "ctrl+tab", "tab"], 4, &mut |keys| {
        let mut down: Vec<&str> = Vec::new();
        for key in keys {
            match *key {
                Key::Down(_, combo) => {
                    assert!(
                        !down.iter().any(|held| main_key(held) == main_key(combo)),
                        "{keys:?}"
                    );
                    down.push(combo);
                }
                Key::Up(_, combo) => {
                    assert!(down.contains(&combo), "{keys:?}");
                    down.retain(|held| *held != combo);
                }
                _ => {}
            }
        }
    });
}

/// What the system registers as the workflow says, at rest and during a
/// recording (what `shortcut::profile_sync` asks for then, without what
/// the keyboard library refuses), is what today's registration registers,
/// in every case, by combination and binding: the ends on a start or hold
/// shortcut's combination this system doesn't register (A) and the
/// combinations the library refuses (D) as today.
#[test]
fn the_keys_registered_are_today_s_in_every_case() {
    use crate::workflow::registration::{library_takes, recording_bindings, registered_in};
    use crate::workflow::{from_lists, REST};
    let mut differ = Vec::new();
    for case in cases() {
        let (platform, library) = (case.platform, case.library);
        let (rest_today, during_today) =
            super::today::registered_lines(&case.values, platform, library);
        let workflow = from_lists(&case.values, HOLD_MS, platform, library).workflow;
        let dictation = crate::start_keys::bindings_to_register(
            &case.values.start_keys,
            &case.values.hold_keys,
        );
        let rest: Vec<String> = registered_in(&workflow, REST, platform, library)
            .iter()
            .map(|registered| {
                let id = dictation
                    .iter()
                    .find(|binding| {
                        crate::key_sides::identical_press(
                            &binding.current_binding,
                            &registered.combo,
                        )
                    })
                    .map_or("?", |binding| binding.id.as_str());
                format!("{} {id}", registered.combo.trim().to_lowercase())
            })
            .collect();
        let during: Vec<String> = recording_bindings(&case.values, &workflow, platform, library)
            .iter()
            .filter(|binding| library_takes(&binding.current_binding, library))
            .map(|binding| {
                let id = match crate::instruction_keys::instruction_id_of(&binding.id) {
                    Some(id) => crate::instruction_keys::binding_id(id),
                    None => binding.id.clone(),
                };
                format!("{} {id}", binding.current_binding.trim().to_lowercase())
            })
            .collect();
        // Registered is a set: what was registered first kept its
        // combination above, the order of registering no longer counts.
        let sorted = |mut lines: Vec<String>| {
            lines.sort();
            lines
        };
        let (rest, rest_today) = (sorted(rest), sorted(rest_today));
        let (during, during_today) = (sorted(during), sorted(during_today));
        if rest != rest_today {
            differ.push(format!(
                "{}: at rest\n  today    {rest_today:?}\n  workflow {rest:?}",
                case.name
            ));
        }
        if during != during_today {
            differ.push(format!(
                "{}: recording\n  today    {during_today:?}\n  workflow {during:?}",
                case.name
            ));
        }
    }
    assert!(
        differ.is_empty(),
        "{} differ:\n{}",
        differ.len(),
        differ.into_iter().take(20).collect::<Vec<_>>().join("\n")
    );
}

/// The overlay's sign of the end that is expected may ask the workflow
/// (`workflow::ends::when_tapped`) instead of the lists
/// (`end_keys::expected_end`): for every start shortcut of every case of
/// the proof whose next tap ends the recording, both say the same. Where
/// it doesn't, each case says why ([`why_not_by_its_tap`]): every one of
/// them is a start shortcut whose press does nothing in the recording,
/// since end shortcuts on other keys end it; there the lists name the end
/// "as a press of its key", which the key never takes.
#[test]
fn the_end_a_tapped_start_key_is_expected_to_take_is_the_workflow_s() {
    use crate::workflow::ends::{when_tapped, EndOf};
    let (mut compared, mut not_by_its_tap) = (0, 0);
    let mut why_not = std::collections::BTreeMap::<&str, usize>::new();
    let mut differ = Vec::new();
    for case in cases() {
        let made = crate::workflow::from_lists(&case.values, HOLD_MS, case.platform, case.library);
        let values = &case.values;
        for start in &values.start_keys {
            let binding = crate::start_keys::start_binding_id(&start.id);
            let end = crate::end_keys::expected_end(values, &binding);
            let post = values.post_process_mode.post_processes(end.post_processes);
            let append = crate::append_text::for_value(&end.append_text);
            let lists = EndOf {
                post_processes: post,
                prompt_id: (post && end.post_processes && !end.prompt_id.trim().is_empty())
                    .then(|| end.prompt_id.trim().to_string()),
                earlier_dictations: post && end.send_context,
                context_along: post && end.send_collected_context,
                text: (!append.text.is_empty()).then(|| append.text.clone()),
                keys: append
                    .keys
                    .iter()
                    .map(|key| key.name(case.platform))
                    .collect(),
            };
            let Some(workflow) = when_tapped(&made.workflow, &start.shortcut) else {
                *why_not
                    .entry(why_not_by_its_tap(&made.workflow, &start.shortcut))
                    .or_insert(0) += 1;
                not_by_its_tap += 1;
                continue;
            };
            compared += 1;
            if workflow != lists {
                differ.push(format!(
                    "{} {}: lists {lists:?}\n  workflow {workflow:?}",
                    case.name, start.shortcut
                ));
            }
        }
    }
    assert!(
        differ.is_empty(),
        "{} differ:\n{}",
        differ.len(),
        differ.join("\n")
    );
    assert_eq!((compared, not_by_its_tap), (39, 247));
    assert_eq!(
        why_not.into_iter().collect::<Vec<_>>(),
        [("its next tap does nothing in the recording", 247)]
    );
}

/// The commands from outside start and end with what the workflow's exits
/// stand for, in every case: the same as the lists said
/// (`start_keys::remote_toggle`), which the app no longer asks while the
/// workflow runs (`workflow::commands::command`).
#[test]
fn the_commands_from_outside_are_the_workflow_s_in_every_case() {
    use crate::workflow::commands::{name_of, toggle, Toggle};
    let (mut compared, mut differ) = (0, Vec::new());
    // Each case as it is, and with its first start shortcut's combination
    // empty or unreadable, which registers nothing but still takes the
    // commands (the desktop's shortcuts on Wayland run them).
    let variants = cases().into_iter().flat_map(|case| {
        let mut variants = vec![(String::new(), case.values.clone())];
        if !case.values.start_keys.is_empty() {
            for shortcut in ["", "!!??"] {
                let mut values = case.values.clone();
                values.start_keys[0].shortcut = shortcut.to_string();
                variants.push((format!(" start {shortcut:?}"), values));
            }
        }
        variants.into_iter().map(move |(variant, values)| {
            (
                format!("{}{variant}", case.name),
                values,
                case.platform,
                case.library,
            )
        })
    });
    for (name, values, platform, library) in variants {
        let made = crate::workflow::from_lists(&values, HOLD_MS, platform, library);
        for post_process in [false, true] {
            let lists = crate::start_keys::remote_toggle(&values, post_process)
                .map(|(binding_id, end)| Toggle { binding_id, end });
            let workflow = toggle(&made, name_of(post_process));
            compared += 1;
            if workflow != lists {
                differ.push(format!(
                    "{name} {post_process}: lists {lists:?}\n  workflow {workflow:?}"
                ));
            }
        }
    }
    assert!(
        differ.is_empty(),
        "{} differ:\n{}",
        differ.len(),
        differ.join("\n")
    );
    assert!(compared > 100, "{compared}");
}

/// Why a tap of `combo` at rest, then its next tap, doesn't end a
/// recording in `workflow`, replayed step by step.
fn why_not_by_its_tap(workflow: &crate::workflow::Workflow, combo: &str) -> &'static str {
    use crate::workflow::run::{step, Event, Position};
    use crate::workflow::REST;
    let pressed = step(workflow, &Position::rest(), Event::Press(combo), 0);
    if pressed.taken.is_empty() {
        return "its press begins nothing";
    }
    if pressed.position.circle == REST {
        return "its press ends at rest";
    }
    let released = step(workflow, &pressed.position, Event::Release(combo), 10);
    if released.position.circle == REST {
        return "its release ends the recording";
    }
    let again = step(workflow, &released.position, Event::Press(combo), 20);
    if again.taken.is_empty() {
        return "its next press takes nothing";
    }
    let up = step(workflow, &again.position, Event::Release(combo), 30);
    if up.position.circle == REST {
        return "its next press goes on, its release ends";
    }
    let does_nothing = |taken: &[&crate::workflow::Exit]| {
        taken
            .iter()
            .all(|exit| exit.steps.is_empty() && exit.to == released.position.circle)
    };
    if does_nothing(&again.taken) && up.taken.is_empty() {
        // In the recording the start key's press is no end: end shortcuts
        // on other keys end it (the settings files' ⌃⌥⇧R beside their
        // ends, the user's ⌃Space beside Space and Return).
        return "its next tap does nothing in the recording";
    }
    "its next tap leaves the recording running otherwise"
}

/// What a press of each registered start or hold binding is, the
/// coordinator's `Roles`, read from the workflow (`workflow::roles`) is
/// what the lists said (`start_keys::roles_for`) in every case of the
/// proof, also with the first start shortcut's combination empty or
/// unreadable. Where a combination cuts to an instruction, its end is
/// never asked (the coordinator takes the cut first), so the lists' end
/// beside it doesn't count.
#[test]
fn what_a_press_is_comes_from_the_workflow_as_the_lists_said_in_every_case() {
    let (mut compared, mut differ) = (0, Vec::new());
    for case in cases() {
        if case.library == KeyboardImplementation::None {
            continue;
        }
        let mut variants = vec![(String::new(), case.values.clone())];
        if !case.values.start_keys.is_empty() {
            for shortcut in ["", "!!??"] {
                let mut values = case.values.clone();
                values.start_keys[0].shortcut = shortcut.to_string();
                variants.push((format!(" start {shortcut:?}"), values));
            }
        }
        for (variant, values) in variants {
            let made = crate::workflow::from_lists(&values, HOLD_MS, case.platform, case.library);
            let taken = values.post_process_mode.allows();
            let worked_out = crate::workflow::roles::all(&made);
            let bindings =
                crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys);
            for binding in bindings {
                if !crate::workflow::registration::library_takes(
                    &binding.current_binding,
                    case.library,
                ) {
                    continue;
                }
                let mut lists = crate::start_keys::roles_of(&values, &binding.id, taken);
                if lists.instruction.is_some() {
                    lists.end = None;
                }
                let workflow = worked_out.get(&binding.id).cloned().unwrap_or_default();
                compared += 1;
                if workflow != lists {
                    differ.push(format!(
                        "{}{variant} {}: lists {lists:?}\n  workflow {workflow:?}",
                        case.name, binding.id
                    ));
                }
            }
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {compared} differ:\n{}",
        differ.len(),
        differ.join("\n")
    );
    assert!(compared > 100, "{compared}");
}

#[path = "workflow_rules_tests.rs"]
mod by_rules;
