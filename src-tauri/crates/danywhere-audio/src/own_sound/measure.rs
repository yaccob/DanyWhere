//! Measures ways to take the own sound out against each other, on both
//! sides at once: starts with nothing but the sound in a room (how many
//! count as said) and short words said beside it (how many are lost), and
//! what each way costs in time. Not run by `cargo test`:
//!
//! ```text
//! CARGO_PROFILE_TEST_OPT_LEVEL=2 cargo test -p danywhere-audio --lib \
//!     own_sound::measure -- --ignored --nocapture --test-threads=1
//! ```
//!
//! `DANYWHERE_OWN_SOUND_WORDS=<folder>` adds the WAV files in it to the
//! made-up words (recordings of people aren't part of the repository; the
//! file's name is printed, nothing of its audio). Prints numbers only.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use super::scenes::{
    add, at_level, bundled, heard_in, louder, made_up_words, recorded, room, said, Room, KEY_AT,
    SOUND_AT,
};
use super::{at_pitch, rule, voice_by, Judge, Limits, OwnSoundPlace, Rule, RATE};
use crate::audio_toolkit::decode_audio_file;
use danywhere_core::dictation_flow::ports::HeardBefore;

/// The ways compared: today's, longer fits, and a voice counted only
/// outside the bands the sound fills.
fn rules() -> Vec<(&'static str, Rule)> {
    let free = |below_sound_db| Rule {
        taps_after: rule(OwnSoundPlace::Instruction).taps_after,
        judge: Judge::Free(Limits {
            below_sound_db,
            over_floor: super::OVER_FLOOR,
        }),
    };
    vec![
        (
            "first rule",
            Rule {
                taps_after: rule(OwnSoundPlace::Instruction).taps_after,
                judge: Judge::Detector,
            },
        ),
        ("free 36 dB", free(36.0)),
        ("free 39 dB", free(39.0)),
        ("free 42 dB", free(42.0)),
    ]
}

const SOUNDS: [&str; 4] = [
    "marimba_e4.wav",
    "pop_e4.wav",
    "marimba_b4.wav",
    "pop_b4.wav",
];
const PITCHES: [f32; 3] = [-5.0, 0.0, 5.0];

/// The rooms: echoes in the sound's fundamental and the measured room.
fn rooms() -> Vec<Room> {
    let mut rooms: Vec<Room> = [50, 100, 200, 300]
        .into_iter()
        .map(|echo_ms| Room::Fundamental { echo_ms })
        .collect();
    rooms.push(Room::Measured);
    rooms
}

/// The microphone's gain over all of it, dB.
const GAINS: [f32; 4] = [0.0, -12.0, -24.0, 12.0];

/// The levels of the sound's loudest frame, dBFS: the measured starts'.
const LEVELS: [f32; 7] = [-27.0, -24.0, -21.0, -18.0, -15.0, -12.0, -9.0];

fn table(title: &str, columns: &[&str], rows: &BTreeMap<String, Vec<usize>>) {
    println!("\n### {title}\n");
    println!("| {} |", columns.join(" | "));
    println!("|{}", "---|".repeat(columns.len()));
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
fn the_sound_alone_by_rule() {
    let rules = rules();
    let mut columns = vec!["", "cases", "detector alone"];
    columns.extend(rules.iter().map(|(name, _)| *name));
    let mut by_level = BTreeMap::new();
    let mut by_room = BTreeMap::new();
    let mut by_gain = BTreeMap::new();
    for file in SOUNDS {
        let bands = super::bands_of(&bundled(file));
        println!(
            "{file}: free share 450 Hz to 4 kHz {:.2}",
            super::free_share(&bands)
        );
        for semitones in PITCHES {
            let sound = at_pitch(&bundled(file), semitones);
            for room_kind in rooms() {
                for level in LEVELS {
                    let heard = heard_in(&sound, room_kind, level, KEY_AT);
                    for gain in GAINS {
                        let recording = recorded(&louder(&heard, gain), KEY_AT);
                        let mut counts = vec![
                            1,
                            usize::from(
                                recording.heard_before_instruction() == HeardBefore::Speech,
                            ),
                        ];
                        counts.extend(
                            rules
                                .iter()
                                .map(|(_, rule)| usize::from(said(&recording, &sound, *rule))),
                        );
                        count(&mut by_gain, format!("{file} gain {gain:+.0}"), &counts);
                        if gain == 0.0 {
                            count(&mut by_level, format!("{level:+.0}"), &counts);
                            count(&mut by_room, format!("{file} {room_kind:?}"), &counts);
                        }
                    }
                }
            }
        }
    }
    columns[0] = "sound's loudest frame (dBFS)";
    table(
        "Only the sound in a room, every sound, pitch and room: counted as said",
        &columns,
        &by_level,
    );
    columns[0] = "sound, room";
    table("The same by sound and room", &columns, &by_room);
    columns[0] = "sound, microphone's gain";
    table("The same by the microphone's gain", &columns, &by_gain);
}

/// The words: the made-up ones and those in `DANYWHERE_OWN_SOUND_WORDS`,
/// each from its first to its last stretch within 40 dB of its loudest.
fn words() -> Vec<(String, Vec<f32>)> {
    let mut words = made_up_words();
    if let Some(folder) = std::env::var_os("DANYWHERE_OWN_SOUND_WORDS") {
        let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
            .expect("the words' folder")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "wav"))
            .collect();
        files.sort();
        for file in files {
            let Ok(word) = decode_audio_file(&file) else {
                continue;
            };
            let floor = word.iter().fold(0f32, |m, x| m.max(x.abs())) * 0.01;
            let first = word.iter().position(|x| x.abs() > floor).unwrap_or(0);
            let last = word.iter().rposition(|x| x.abs() > floor).unwrap_or(0);
            let pad = 20 * RATE / 1000;
            let word = word[first.saturating_sub(pad)..(last + pad).min(word.len())].to_vec();
            let name = file
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            words.push((name, word));
        }
    }
    words
}

/// The words' loudest frame, dBFS, and where each begins beside the
/// sound's start, ms.
const WORD_LEVELS: [f32; 4] = [-45.0, -35.0, -25.0, -15.0];
const WORD_ONSETS_MS: [isize; 4] = [-150, 0, 150, 300];
const SOUND_LEVELS: [f32; 3] = [-21.0, -15.0, -9.0];

#[test]
#[ignore = "a measurement: run it by hand, see the module's comment"]
fn words_beside_the_sound_by_rule() {
    let rules = rules();
    let words = words();
    println!("{} words", words.len());
    let mut by_word: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut by_level: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut by_onset: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut by_gain: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let sounds: Vec<(&str, Vec<f32>)> = ["marimba_e4.wav", "pop_e4.wav", "marimba_b4.wav"]
        .iter()
        .map(|file| (*file, bundled(file)))
        .collect();
    for (name, word) in &words {
        let kind = name.rsplit('-').next().unwrap_or(name).to_lowercase();
        let kind = if name.starts_with("low-") || name.starts_with("high-") {
            format!("made up {}", name.split('-').next().unwrap_or(""))
        } else {
            kind
        };
        for word_level in WORD_LEVELS {
            let word = at_level(word, word_level);
            for onset in WORD_ONSETS_MS {
                let at = (SOUND_AT as isize + onset * RATE as isize / 1000) as usize;
                let key_at = KEY_AT.max(at + word.len() + 300 * RATE / 1000);
                let mut alone = room(key_at, -70.0);
                add(&mut alone, &word, at);
                for gain in [0.0, -12.0, -24.0] {
                    // Said alone: the detector hears it without the sound
                    // (headphones, sounds off).
                    if recorded(&louder(&alone, gain), key_at).heard_before_instruction()
                        != HeardBefore::Speech
                    {
                        continue;
                    }
                    for (_, sound) in &sounds {
                        for room_kind in [Room::Measured] {
                            for sound_level in SOUND_LEVELS {
                                let mut heard = alone.clone();
                                add(
                                    &mut heard,
                                    &heard_in(sound, room_kind, sound_level, key_at),
                                    0,
                                );
                                let recording = recorded(&louder(&heard, gain), key_at);
                                let mut counts = vec![1];
                                counts.extend(
                                    rules.iter().map(|(_, rule)| {
                                        usize::from(!said(&recording, sound, *rule))
                                    }),
                                );
                                count(&mut by_gain, format!("gain {gain:+.0}"), &counts);
                                if gain == 0.0 {
                                    count(&mut by_word, kind.clone(), &counts);
                                    count(&mut by_level, format!("{word_level:+.0}"), &counts);
                                    count(&mut by_onset, format!("{onset:+} ms"), &counts);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let mut columns = vec!["", "cases said alone"];
    columns.extend(rules.iter().map(|(name, _)| *name));
    let mut total = vec![0; columns.len() - 1];
    for counts in by_level.values() {
        total.iter_mut().zip(counts).for_each(|(t, c)| *t += c);
    }
    by_level.insert("all".into(), total);
    columns[0] = "word";
    table(
        "Words said beside the start sound: lost",
        &columns,
        &by_word,
    );
    columns[0] = "word's loudest frame (dBFS)";
    table("The same by the word's level", &columns, &by_level);
    columns[0] = "word begins after the sound";
    table("The same by where the word begins", &columns, &by_onset);
    columns[0] = "microphone's gain";
    table("The same by the microphone's gain", &columns, &by_gain);
}

#[test]
#[ignore = "a measurement: run it by hand, see the module's comment"]
fn what_each_rule_costs() {
    let sound = bundled("marimba_e4.wav");
    println!("\n| rule | 1 s (ms) | 2 s (ms) |\n|---|---|---|");
    for (name, rule) in rules() {
        let mut row = Vec::new();
        for seconds in [1, 2] {
            let heard = heard_in(&sound, Room::Measured, -15.0, seconds * RATE);
            let mut times: Vec<u128> = (0..5)
                .map(|_| {
                    let start = Instant::now();
                    std::hint::black_box(voice_by(&heard, &sound, rule));
                    start.elapsed().as_millis()
                })
                .collect();
            times.sort();
            row.push(times[2].to_string());
        }
        println!("| {name} | {} |", row.join(" | "));
    }
}
