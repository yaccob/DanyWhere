//! Measures what still lets the sound alone count as said by the rule of
//! the energy outside its bands without the section's own floor
//! (`Limits::over_floor`), and what the floor mends, on both sides: starts
//! with nothing but the sound in rooms of several noise levels, and short
//! words said beside it. Not run by `cargo test`:
//!
//! ```text
//! CARGO_PROFILE_TEST_OPT_LEVEL=2 cargo test -p danywhere-audio --lib \
//!     own_sound::floor_measure -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Prints numbers only.

use std::collections::BTreeMap;

use super::scenes::{
    add, at_level, bundled, heard_in, made_up_words, recorded, room, said, Room, KEY_AT, SOUND_AT,
};
use super::{
    at_pitch, bands_of, free_levels, free_share, section_floor, sound_db, taken_out, Judge, Limits,
    Rule, BESIDE_INSTRUCTION, HEARD_SHARE, IN_A_DICTATION, LEAST_FRAMES, LEAST_FREE_SHARE,
    OVER_FLOOR, RATE, TAPS_AFTER,
};
use danywhere_core::dictation_flow::ports::HeardBefore;

/// Each place's limits without the floor (as the rule was before it), with it,
/// and with stricter factors for comparison.
const FACTORS: [f32; 4] = [0.0, OVER_FLOOR, 2.5, 3.0];

fn rules() -> Vec<(String, Rule)> {
    let mut rules = Vec::new();
    for (name, limits) in [("instr", BESIDE_INSTRUCTION), ("dict", IN_A_DICTATION)] {
        for over_floor in FACTORS {
            rules.push((
                format!("{name} >{over_floor}× floor"),
                Rule {
                    taps_after: TAPS_AFTER,
                    judge: Judge::Free(Limits {
                        over_floor,
                        ..limits
                    }),
                },
            ));
        }
    }
    rules
}

const SOUNDS: [&str; 4] = [
    "marimba_e4.wav",
    "marimba_b4.wav",
    "marimba_gsharp5.wav",
    "pop_e4.wav",
];
const LEVELS: [f32; 7] = [-27.0, -24.0, -21.0, -18.0, -15.0, -12.0, -9.0];
/// A room's own noise added, pinkish, RMS dBFS; `None` for the scenes'.
const NOISES: [Option<f32>; 5] = [None, Some(-70.0), Some(-65.0), Some(-60.0), Some(-55.0)];

fn noise_name(noise: Option<f32>) -> String {
    noise.map_or("scene's only".into(), |db| format!("{db:+.0} dBFS"))
}

fn table(title: &str, first: &str, names: &[String], rows: &BTreeMap<String, Vec<usize>>) {
    println!("\n### {title}\n");
    println!("| {first} | cases | {} |", names.join(" | "));
    println!("|{}", "---|".repeat(names.len() + 2));
    for (row, counts) in rows {
        let counts: Vec<String> = counts.iter().map(usize::to_string).collect();
        println!("| {row} | {} |", counts.join(" | "));
    }
}

fn count(into: &mut BTreeMap<String, Vec<usize>>, key: String, counts: &[usize]) {
    let row = into.entry(key).or_insert_with(|| vec![0; counts.len()]);
    row.iter_mut().zip(counts).for_each(|(r, c)| *r += c);
}

#[test]
#[ignore = "a measurement: run it by hand, see the module's comment"]
fn starts_with_the_sound_alone() {
    let rules = rules();
    let names: Vec<String> = rules.iter().map(|(n, _)| n.clone()).collect();
    let (mut by_level, mut by_noise, mut by_sound) =
        (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    // Why today's rule calls a start said: the frames above the limit lie
    // within the sound and its first 200 ms, or after; and the section's
    // floor lies above the limit or below it.
    let mut why: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for file in SOUNDS {
        for semitones in [-5.0, 0.0, 5.0] {
            let sound = at_pitch(&bundled(file), semitones);
            for room_kind in [
                Room::Measured,
                Room::Fundamental { echo_ms: 100 },
                Room::Fundamental { echo_ms: 300 },
            ] {
                for level in LEVELS {
                    for noise in NOISES {
                        let mut heard = heard_in(&sound, room_kind, level, KEY_AT);
                        if let Some(db) = noise {
                            add(&mut heard, &room(KEY_AT, db), 0);
                        }
                        let recording = recorded(&heard, KEY_AT);
                        if recording.heard_before_instruction() != HeardBefore::Speech {
                            continue;
                        }
                        let mut counts = vec![1];
                        counts.extend(
                            rules
                                .iter()
                                .map(|(_, rule)| usize::from(said(&recording, &sound, *rule))),
                        );
                        count(&mut by_level, format!("{level:+.0}"), &counts);
                        count(&mut by_noise, noise_name(noise), &counts);
                        count(&mut by_sound, format!("{file} {semitones:+}"), &counts);
                        if counts[1] == 1 || counts[1 + FACTORS.len()] == 1 {
                            why_said(&mut why, &recording.samples, &sound, level, noise);
                        }
                    }
                }
            }
        }
    }
    table(
        "Only the sound: counted as said, by its level",
        "sound (dBFS)",
        &names,
        &by_level,
    );
    table("The same by the room's noise", "noise", &names, &by_noise);
    table("The same by the sound", "sound", &names, &by_sound);
    println!("\n### Why today's rule (39 dB or 42 dB) calls them said\n");
    println!("| case | count |\n|---|---|");
    for (row, counts) in why {
        println!("| {row} | {} |", counts[0]);
    }
}

fn why_said(
    why: &mut BTreeMap<String, Vec<usize>>,
    samples: &[f32],
    sound: &[f32],
    level: f32,
    noise: Option<f32>,
) {
    let samples = &samples[..samples
        .len()
        .min(super::SEARCH + sound.len() + super::AFTER)];
    let taken = taken_out(samples, sound, TAPS_AFTER);
    if taken.share < HEARD_SHARE {
        count(why, "sound not heard (share)".into(), &[1]);
        return;
    }
    let bands = bands_of(sound);
    if free_share(&bands) < LEAST_FREE_SHARE {
        count(why, "Pop: the detector judges".into(), &[1]);
        return;
    }
    let limit = (sound_db(samples, sound, taken.place) - BESIDE_INSTRUCTION.below_sound_db)
        .min(super::HIGHEST_LIMIT_DBFS);
    let levels = free_levels(samples, &bands);
    let floor_db = 10.0 * section_floor(&levels).max(1e-15).log10();
    let end = (taken.place.max(0) as usize + sound.len() + 200 * RATE / 1000) / super::HOP;
    let (inside, after) =
        levels
            .iter()
            .enumerate()
            .filter(|(_, l)| **l > limit)
            .fold(
                (0, 0),
                |(i, a), (k, _)| if k < end { (i + 1, a) } else { (i, a + 1) },
            );
    let place = if after >= LEAST_FRAMES {
        "after the sound"
    } else if inside >= LEAST_FRAMES {
        "within the sound"
    } else {
        "both"
    };
    let floor = if floor_db > limit {
        "floor above limit"
    } else {
        "floor below limit"
    };
    count(
        why,
        format!(
            "{place}, {floor}, sound {level:+.0}, noise {}",
            noise_name(noise)
        ),
        &[1],
    );
}

#[test]
#[ignore = "a measurement: run it by hand, see the module's comment"]
fn words_beside_the_sound() {
    let rules = rules();
    let names: Vec<String> = rules.iter().map(|(n, _)| n.clone()).collect();
    let (mut by_level, mut by_noise, mut by_sound_level) =
        (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let sounds: Vec<Vec<f32>> = ["marimba_e4.wav", "marimba_b4.wav"]
        .iter()
        .map(|f| bundled(f))
        .collect();
    for (_, word) in made_up_words() {
        for word_level in [-45.0, -35.0, -25.0, -15.0] {
            let word = at_level(&word, word_level);
            for onset in [-150isize, 0, 150, 300, 700] {
                let at = (SOUND_AT as isize + onset * RATE as isize / 1000) as usize;
                let key_at = KEY_AT.max(at + word.len() + 300 * RATE / 1000);
                for noise in NOISES {
                    let mut alone = room(key_at, -70.0);
                    if let Some(db) = noise {
                        add(&mut alone, &room(key_at, db), 0);
                    }
                    add(&mut alone, &word, at);
                    if recorded(&alone, key_at).heard_before_instruction() != HeardBefore::Speech {
                        continue;
                    }
                    for sound in &sounds {
                        for sound_level in [-27.0, -21.0, -15.0, -9.0] {
                            let mut heard = alone.clone();
                            add(
                                &mut heard,
                                &heard_in(sound, Room::Measured, sound_level, key_at),
                                0,
                            );
                            let recording = recorded(&heard, key_at);
                            let mut counts = vec![1];
                            counts.extend(
                                rules
                                    .iter()
                                    .map(|(_, rule)| usize::from(!said(&recording, sound, *rule))),
                            );
                            count(&mut by_level, format!("{word_level:+.0}"), &counts);
                            count(&mut by_noise, noise_name(noise), &counts);
                            count(&mut by_sound_level, format!("{sound_level:+.0}"), &counts);
                        }
                    }
                }
            }
        }
    }
    let mut all = vec![0; names.len() + 1];
    for counts in by_level.values() {
        all.iter_mut().zip(counts).for_each(|(a, c)| *a += c);
    }
    by_level.insert("all".into(), all);
    table(
        "Words said beside the sound: lost, by the word's level",
        "word (dBFS)",
        &names,
        &by_level,
    );
    table("The same by the room's noise", "noise", &names, &by_noise);
    table(
        "The same by the sound's level",
        "sound (dBFS)",
        &names,
        &by_sound_level,
    );
}
