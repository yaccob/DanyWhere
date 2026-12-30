//! What the tray, the windows' bar and the overlay say while a password
//! field holds the keys on macOS, over a whole day of it: fields entered and
//! left, states, profiles, recordings and the bar closed, in any order,
//! against a plain description of what each key means.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::circle_tests::with_dictations;
use super::*;
use danywhere_core::events::SecureInputStatus;
use danywhere_core::key_combo::rules::heard_under_secure_input;
use danywhere_core::key_lock::bar::Bar;
use danywhere_core::key_lock::{KeyLock, KeyLockHint, Teller, SHOWN_FOR};
use danywhere_core::workflow::{Followed, REST};

type Keys = BTreeSet<String>;

/// A combination, and whether a password field keeps it from DanyWhere.
type Key = (&'static str, bool);

/// No two of them are the same press.
const KEYS: [Key; 14] = [
    ("t", true),
    ("shift+z", true),
    ("7", true),
    ("keypad1", true),
    ("section", true),
    ("j", true),
    ("shift+j", true),
    ("fn+v", true),
    ("fn+f8", true),
    ("option+t", true),
    ("f7", false),
    ("left", false),
    ("ctrl+option+j", false),
    ("cmd+shift+7", false),
];

const LAYERS: [&str; 2] = ["one", "two"];
const HOLDERS: [Option<&str>; 3] = [Some("Google Chrome"), Some("Terminal"), None];

/// The keys of the dictations of one state.
#[derive(Debug, Clone, PartialEq)]
struct Dictation {
    starts: Key,
    ends: Key,
    cuts: Option<Key>,
}

struct Any(u64);

impl Any {
    fn below(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % below
    }

    fn key(&mut self) -> Key {
        KEYS[self.below(KEYS.len())]
    }

    /// The dictations of up to three states, a key that ends one often
    /// cutting another.
    fn dictations(&mut self) -> Vec<Dictation> {
        let mut all: Vec<_> = (0..=self.below(3)).map(|_| self.dictation()).collect();
        for at in 1..all.len() {
            let ends = all[at - 1].ends;
            if self.below(3) == 0 && ends != all[at].ends {
                all[at].cuts = Some(ends);
            }
        }
        all
    }

    fn dictation(&mut self) -> Dictation {
        let starts = self.key();
        // Often one that comes through, so that only the cut doesn't.
        let ends = match self.below(4) {
            0 => starts,
            1 | 2 => KEYS[10 + self.below(4)],
            _ => self.key(),
        };
        let cuts = Some(self.key()).filter(|cuts| *cuts != ends && self.below(3) > 0);
        Dictation { starts, ends, cuts }
    }
}

/// Where the person is. State 0 is rest, whose factory keys all come
/// through; `states` has the state of each profile.
#[derive(Debug, Clone, Default)]
struct Now {
    profile: usize,
    states: [usize; 2],
    /// The profile and state the recording that runs began in.
    recording: Option<(usize, usize)>,
    /// Who holds the keys, by its place in [`HOLDERS`].
    held_by: Option<usize>,
}

/// The plain description: which keys mean something now, and don't come
/// through: those that start, end and cut.
fn stopped(now: &Now, profiles: &[Vec<Dictation>; 2]) -> [Keys; 3] {
    let kept = |keys: Vec<Key>| -> Keys {
        let kept = keys.into_iter().filter(|(_, kept)| *kept);
        kept.map(|(keys, _)| keys.to_string()).collect()
    };
    let here = &profiles[now.profile];
    let of_state = |state: usize| state.checked_sub(1).map(|at| here[at].clone());
    let recorded: Vec<Dictation> = match now.recording {
        None => {
            let starts = of_state(now.states[now.profile]).map(|one| one.starts);
            return [kept(starts.into_iter().collect()), Keys::new(), Keys::new()];
        }
        // Another profile's keys: whichever of its recordings they belong to.
        Some((profile, _)) if profile != now.profile => here.clone(),
        Some((_, state)) => of_state(state).into_iter().collect(),
    };
    let ends = kept(recorded.iter().map(|one| one.ends).collect());
    let cuts = kept(recorded.iter().filter_map(|one| one.cuts).collect());
    [Keys::new(), ends, cuts]
}

/// What the app would do: what it asks the fallback for, which keeps back
/// what doesn't come through, and the lock those make.
fn lock_in_the_app(
    now: &Now,
    profiles: &[(AppSettings, Vec<u32>); 2],
    workflows: &KeptWorkflows,
) -> KeyLock {
    let kept: Vec<Arc<Kept>> = profiles
        .iter()
        .map(|(s, _)| workflows.of(s, KeyPlatform::Macos, KeyboardImplementation::HandyKeys))
        .collect();
    let circle = |profile: usize| match now.states[profile] {
        0 => REST,
        state => profiles[profile].1[state - 1],
    };
    let circles = (0..2).map(|at| (kept[at].clone(), circle(at))).collect();
    workflows.stand(Standing::in_circles(circles, &[]));
    workflows.follow(now.recording.map(|(profile, _)| Followed {
        layer: LAYERS[profile].to_string(),
        kept: kept[profile].clone(),
        ended: None,
    }));
    let (settings, layer) = (&profiles[now.profile].0, LAYERS[now.profile]);
    let asked = shadows_in(settings, layer, now.recording.is_some(), true, workflows);
    let stopped: Vec<String> = asked
        .into_values()
        .filter(|one| !heard_under_secure_input(&one.current_binding))
        .map(|one| one.id)
        .collect();
    let holder = now.held_by.and_then(|at| HOLDERS[at]);
    locked_keys(settings, layer, true, workflows).lock(&stopped, holder)
}

fn status(now: &Now) -> SecureInputStatus {
    SecureInputStatus {
        enabled: now.held_by.is_some(),
        sustained: now.held_by.is_some(),
        culprit_pid: None,
        culprit_name: now.held_by.and_then(|at| HOLDERS[at]).map(str::to_string),
        fallback_active: false,
        covered_bindings: Vec::new(),
        degraded_bindings: Vec::new(),
        uncovered_bindings: Vec::new(),
        recorder_blocked: false,
    }
}

fn set(keys: &[String]) -> Keys {
    keys.iter().cloned().collect()
}

/// Names the holder and the keys, and since when the bar is closed: what the
/// bar said since the field was entered, each time it showed, and how much
/// of that it had said when it was closed last.
#[derive(Default)]
struct Bars {
    said: Vec<Keys>,
    closed_after: usize,
}

impl Bars {
    /// Whether it shows `says`: anything in it wasn't said before it was
    /// closed.
    fn shows(&self, says: &Keys) -> bool {
        says.iter().any(|one| {
            let before = &self.said[..self.closed_after];
            !before.iter().any(|said| said.contains(one))
        })
    }
}

fn play(seed: u64, steps: usize) -> [usize; 4] {
    let mut any = Any(seed);
    let mut dictations: [Vec<Dictation>; 2] = Default::default();
    while dictations[0] == dictations[1] {
        dictations = [any.dictations(), any.dictations()];
    }
    let profiles = [0, 1].map(|at: usize| {
        let keys: Vec<_> = dictations[at]
            .iter()
            .map(|one| (one.starts.0, one.ends.0, one.cuts.map(|cuts| cuts.0)))
            .collect();
        with_dictations(KeyPlatform::Macos, &keys)
    });
    let workflows = KeptWorkflows::new();
    let (mut bar, mut teller) = (Bar::default(), Teller::default());
    let (mut now, mut bars) = (Now::default(), Bars::default());
    // What the overlay says, and which keys it said for a moment.
    let (mut overlay, mut told): (Option<KeyLockHint>, Keys) = (None, Keys::new());
    let mut clock = Instant::now();
    let mut done = Vec::new();
    let mut counts = [0; 4];
    for _ in 0..steps {
        let does = any.below(9);
        match does {
            0 if now.held_by.is_some() => now.held_by = None,
            0 | 1 => now.held_by = Some(any.below(HOLDERS.len())),
            2 | 3 if now.recording.is_none() => {
                now.states[now.profile] = any.below(dictations[now.profile].len() + 1);
            }
            4 => now.profile = 1 - now.profile,
            5 | 6 if now.recording.is_some() => now.recording = None,
            5 | 6 => now.recording = Some((now.profile, now.states[now.profile])),
            _ => {}
        }
        done.push((does, now.clone()));
        let told_as = format!("seed {seed}: {dictations:?}, {done:?}");

        let status = status(&now);
        bar.follow(&status);
        let Some(holder) = now.held_by else {
            assert_eq!(
                bar.now(&status, lock_in_the_app(&now, &profiles, &workflows)),
                None
            );
            (bars, told) = (Bars::default(), Keys::new());
            overlay = teller.keys(false, None, false, clock).unwrap_or(overlay);
            assert_eq!(overlay, None, "{told_as}");
            continue;
        };
        let lock = lock_in_the_app(&now, &profiles, &workflows);
        let [starts, ends, cuts] = stopped(&now, &dictations);

        // Counted and named is the same, by the tray and by the bar.
        let every = [&starts, &ends, &cuts].into_iter().flatten().cloned();
        let every: Keys = every.collect();
        assert_eq!(set(&lock.keys()), every, "{told_as}");
        let listed = [&lock.ends, &lock.instructions, &lock.others].map(Vec::len);
        assert_eq!(listed.iter().sum::<usize>(), every.len(), "{told_as}");
        let (ends, cuts) = match now.recording {
            None => (ends, cuts),
            Some((profile, _)) if profile == now.profile => {
                assert_eq!(set(&lock.ends), ends, "{told_as}");
                assert_eq!(set(&lock.instructions), cuts, "{told_as}");
                (ends, cuts)
            }
            // Another profile's keys: a key may end one of its recordings
            // and cut another, and which of them it is told as is open.
            Some(_) => {
                assert!(set(&lock.ends).is_subset(&ends), "{told_as}");
                assert!(set(&lock.instructions).is_subset(&cuts), "{told_as}");
                (set(&lock.ends), set(&lock.instructions))
            }
        };

        // The bar.
        let mut says = every.clone();
        if !every.is_empty() {
            says.extend(HOLDERS[holder].map(str::to_string));
        }
        let shown = bar.now(&status, lock.clone());
        assert_eq!(shown.is_some(), bars.shows(&says), "{told_as}");
        if let Some(shown) = shown {
            assert_eq!(set(&shown.lock.keys()), every, "{told_as}");
            bars.said.push(says);
            counts[0] += 1;
            if does >= 7 {
                bar.close();
                bars.closed_after = bars.said.len();
                assert_eq!(bar.now(&status, lock.clone()), None, "{told_as}");
            }
        } else if !every.is_empty() {
            counts[1] += 1;
        }

        // The overlay.
        clock += Duration::from_secs(60);
        let runs = now.recording.is_some();
        overlay = teller
            .keys(true, lock.felt(), runs, clock)
            .unwrap_or(overlay);
        match &overlay {
            Some(KeyLockHint::Ends(lock)) => {
                assert!(runs && !ends.is_empty(), "{told_as}");
                assert_eq!(set(&lock.ends), ends, "{told_as}");
                assert_eq!(set(&lock.instructions), cuts, "{told_as}");
                told.extend(cuts);
                counts[2] += 1;
            }
            Some(KeyLockHint::ForAMoment(lock)) => {
                assert!(runs && ends.is_empty(), "{told_as}");
                assert!(!cuts.is_subset(&told), "{told_as}");
                assert_eq!(set(&lock.instructions), cuts, "{told_as}");
                told.extend(cuts);
                counts[3] += 1;
            }
            Some(KeyLockHint::Elevated) => panic!("{told_as}"),
            None => assert!(
                !runs || ends.is_empty() && cuts.is_subset(&told),
                "{told_as}"
            ),
        }
        overlay = teller.again(clock + SHOWN_FOR).unwrap_or(overlay);
        let stays = matches!(overlay, Some(KeyLockHint::Ends(_)));
        assert!(stays || overlay.is_none(), "{told_as}");
    }
    counts
}

/// Fields entered and left, states and profiles switched, recordings begun
/// and ended and the bar closed, in any order: what is named is what means
/// something and doesn't come through, the bar shows only what it hadn't
/// said before it was closed, and the overlay says each instruction shortcut
/// once.
#[test]
fn what_is_said_over_a_day_with_password_fields() {
    let mut counts = [0; 4];
    for seed in 0..12 {
        let played = play(683 + seed, 60);
        for (sum, one) in counts.iter_mut().zip(played) {
            *sum += one;
        }
    }
    // Shown, kept closed, a stopped end told, an instruction shortcut told.
    assert!(counts.iter().all(|count| *count > 5), "{counts:?}");
}
