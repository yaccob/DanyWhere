//! Measures the section after a spoken instruction's key in which nothing
//! was said: the instruction's own sound, heard in a room, with a noise
//! under it (keys, a click, breath, a door, steps, a cough), and short real
//! commands said there with the same sounds and noises, against today's
//! decision (`with_instruction::finish_with_instruction`) and the
//! candidate rules of `candidates.rs`. Writes one line of numbers per case
//! (to `DANYWHERE_MEASURE_TABLES`, `/tmp` without it), never a text, and
//! with `DANYWHERE_MEASURE_OUT` some cases as WAV files for a recognizer
//! run by hand. Measured 2026-12-17: no candidate catches enough without
//! losing a real command, so the flow is unchanged; the tables are on the
//! card. Not run by `cargo test`; build it once and start the test binary
//! itself, which needs no cargo while it runs (an hour and more):
//!
//! ```text
//! CARGO_PROFILE_TEST_OPT_LEVEL=2 cargo test -p danywhere-audio --lib --no-run
//! DANYWHERE_NOISES=<folder> DANYWHERE_COMMANDS=<folder> <the test binary> \
//!     own_sound::instruction_measure --ignored --nocapture --test-threads=1
//! ```
//!
//! The noises and the commands are WAV files of anybody's (the noises of
//! ESC-50, the commands of Lingua Libre and Google's Speech Commands);
//! they aren't part of the repository, and only their file names are
//! written. `DANYWHERE_NO_VOICING` leaves the slowest candidate out.

use std::io::Write;
use std::path::{Path, PathBuf};

use super::scenes::{add, at_level, bundled, heard_in, recorded, room, Room};
use super::{rule, voice_by, OwnSoundPlace, RATE};
use crate::audio_toolkit::decode_audio_file;
use danywhere_core::dictation_flow::ports::Recording;

/// The WAV files in the folder `var` names, by name.
fn wavs(var: &str) -> Vec<(String, Vec<f32>)> {
    let Some(folder) = std::env::var_os(var) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .expect("the folder")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "wav"))
        .collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|file| {
            let audio = decode_audio_file(&file).ok()?;
            let name = file.file_stem()?.to_string_lossy().into_owned();
            Some((name, audio))
        })
        .collect()
}

/// `audio` from its first to its last stretch within 40 dB of its loudest,
/// with 20 ms around it, at most `most_ms`.
fn trimmed(audio: &[f32], most_ms: usize) -> Vec<f32> {
    let floor = audio.iter().fold(0f32, |m, x| m.max(x.abs())) * 0.01;
    let first = audio.iter().position(|x| x.abs() > floor).unwrap_or(0);
    let last = audio.iter().rposition(|x| x.abs() > floor).unwrap_or(0);
    let pad = 20 * RATE / 1000;
    let from = first.saturating_sub(pad);
    let to = (last + pad)
        .min(audio.len())
        .min(from + most_ms * RATE / 1000);
    audio[from..to].to_vec()
}

/// What today's flow decides of an instruction's section heard with
/// `sound` (`with_instruction::finish_with_instruction`).
fn today(recording: &Recording, sound: &[f32]) -> (bool, Option<usize>) {
    let sound_ms = sound.len() * 1000 / RATE;
    let of_sound = if recording.speech
        && recording.timeline.judged_by_detector()
        && recording.could_be_only_own_sound(sound_ms)
    {
        voice_by(&recording.samples, sound, rule(OwnSoundPlace::Instruction))
    } else {
        None
    };
    (recording.speech_beside_own_sound(of_sound), of_sound)
}

/// `samples` as a 16-bit WAV file at 16 kHz.
fn write_wav(path: &Path, samples: &[f32]) {
    let mut out = std::fs::File::create(path).expect("the file");
    let data: Vec<u8> = samples
        .iter()
        .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32_767.0) as i16).to_le_bytes())
        .collect();
    let mut head = Vec::new();
    head.extend(b"RIFF");
    head.extend(((36 + data.len()) as u32).to_le_bytes());
    head.extend(b"WAVEfmt ");
    head.extend(16u32.to_le_bytes());
    head.extend(1u16.to_le_bytes());
    head.extend(1u16.to_le_bytes());
    head.extend((RATE as u32).to_le_bytes());
    head.extend((RATE as u32 * 2).to_le_bytes());
    head.extend(2u16.to_le_bytes());
    head.extend(16u16.to_le_bytes());
    head.extend(b"data");
    head.extend((data.len() as u32).to_le_bytes());
    out.write_all(&head).expect("written");
    out.write_all(&data).expect("written");
}

/// The sounds: the instruction's of both themes, and none (headphones).
fn sounds() -> Vec<(&'static str, Vec<f32>)> {
    vec![
        ("marimba", bundled("marimba_b4.wav")),
        ("pop", bundled("pop_b4.wav")),
        ("none", Vec::new()),
    ]
}

/// The section's length after the key: the real one's, 2.9 s.
const LEN_MS: usize = 2_900;

/// One section: the room, the sound (`late_ms` later than usual), and
/// `under` from `at_ms` on.
fn section(
    sound: &[f32],
    room_kind: Room,
    sound_level: f32,
    late_ms: usize,
    under: &[(Vec<f32>, usize)],
    len_ms: usize,
) -> Vec<f32> {
    let len = len_ms * RATE / 1000;
    let mut heard = room(len, -70.0);
    if !sound.is_empty() {
        let mut played = heard_in(sound, room_kind, sound_level, len);
        // `heard_in` brings its own quiet noise: only its sound counts.
        played.truncate(len);
        let late = late_ms * RATE / 1000;
        let mut shifted = vec![0f32; len];
        add(&mut shifted, &played, late);
        add(&mut heard, &shifted, 0);
    }
    for (what, at_ms) in under {
        add(&mut heard, what, at_ms * RATE / 1000);
    }
    heard
}

/// The room's name in the table.
fn room_name(room_kind: Room) -> String {
    match room_kind {
        Room::Measured => "measured".into(),
        Room::Fundamental { echo_ms } => format!("echo{echo_ms}"),
    }
}

/// The candidate rules' numbers of a case, the same columns for every one.
fn line(out: &mut impl Write, case: &str, heard: &[f32], sound: &[f32], wav: Option<&Path>) {
    let recording = recorded(heard, heard.len());
    let (said_today, of_sound) = if sound.is_empty() {
        (recording.speech, None)
    } else {
        today(&recording, sound)
    };
    let features = super::candidates::features(&recording, sound);
    writeln!(
        out,
        "{case}\t{}\t{}\t{}\t{}\t{}",
        u8::from(recording.speech),
        recording_voice_ms(&recording),
        of_sound.map_or(-1, |v| v as isize),
        u8::from(said_today),
        features.columns(),
    )
    .expect("written");
    if let Some(wav) = wav {
        write_wav(wav, heard);
    }
}

/// The voice the recording's detector heard in it, ms.
fn recording_voice_ms(recording: &Recording) -> usize {
    if recording.speech {
        recording.timeline.voiced_samples().unwrap_or(0) * 1000 / RATE
    } else {
        0
    }
}

/// Where the cases of `kind` go as WAV files, if anywhere.
fn out_dir(kind: &str) -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("DANYWHERE_MEASURE_OUT")?).join(kind);
    std::fs::create_dir_all(&dir).expect("the folder");
    Some(dir)
}

/// The table `name`.
fn table_file(name: &str) -> std::fs::File {
    let dir = PathBuf::from(
        std::env::var_os("DANYWHERE_MEASURE_TABLES").unwrap_or_else(|| "/tmp".into()),
    );
    std::fs::File::create(dir.join(name)).expect("the table")
}

#[test]
#[ignore = "a measurement: run it by hand, see the module's comment"]
fn nothing_said_after_the_key() {
    let noises: Vec<(String, Vec<f32>)> = wavs("DANYWHERE_NOISES")
        .into_iter()
        .map(|(name, audio)| (name, trimmed(&audio, 2_400)))
        .collect();
    println!("{} noises", noises.len());
    let mut out = table_file("nothing_said.tsv");
    let wav_dir = out_dir("nothing");
    for (sound_name, sound) in sounds() {
        let rooms: &[Room] = if sound.is_empty() {
            &[Room::Measured]
        } else {
            &[Room::Measured, Room::Fundamental { echo_ms: 300 }]
        };
        for room_kind in rooms {
            for sound_level in [-24.0f32, -15.0] {
                if sound.is_empty() && sound_level != -24.0 {
                    continue;
                }
                for late_ms in [0usize, 250] {
                    // The sound alone.
                    let case = format!(
                        "alone\t-\t{sound_name}\t{}\t{sound_level}\t{late_ms}\t-\t-",
                        room_name(*room_kind)
                    );
                    let heard = section(&sound, *room_kind, sound_level, late_ms, &[], LEN_MS);
                    line(&mut out, &case, &heard, &sound, None);
                    for (noise_name, noise) in &noises {
                        for noise_level in [-35.0f32, -20.0] {
                            for at_ms in [100usize, 700] {
                                let case = format!(
                                    "noise\t{noise_name}\t{sound_name}\t{}\t{sound_level}\t{late_ms}\t{noise_level}\t{at_ms}",
                                    room_name(*room_kind)
                                );
                                let under = [(at_level(noise, noise_level), at_ms)];
                                let heard = section(
                                    &sound,
                                    *room_kind,
                                    sound_level,
                                    late_ms,
                                    &under,
                                    LEN_MS,
                                );
                                // One file per noise for the recognizer: the
                                // marimba in the measured room, as loud as a
                                // MacBook's, the noise at −20 dBFS from 100 ms.
                                let wav = wav_dir.as_ref().filter(|_| {
                                    sound_name == "marimba"
                                        && matches!(room_kind, Room::Measured)
                                        && sound_level == -15.0
                                        && late_ms == 0
                                        && noise_level == -20.0
                                        && at_ms == 100
                                });
                                let wav = wav.map(|dir| dir.join(format!("{noise_name}.wav")));
                                line(&mut out, &case, &heard, &sound, wav.as_deref());
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
#[ignore = "a measurement: run it by hand, see the module's comment"]
fn commands_said_after_the_key() {
    let mut commands: Vec<(String, Vec<f32>)> = wavs("DANYWHERE_COMMANDS")
        .into_iter()
        .map(|(name, audio)| (name, trimmed(&audio, 2_000)))
        .collect();
    // Two words of one language after each other, 120 ms apart: "auf
    // Deutsch", "shorter list".
    let pairs: Vec<(String, Vec<f32>)> = commands
        .iter()
        .zip(commands.iter().skip(3))
        .filter(|((a, _), (b, _))| a.get(..8) == b.get(..8))
        .step_by(2)
        .map(|((a, x), (b, y))| {
            let mut both = x.clone();
            both.extend(vec![0f32; 120 * RATE / 1000]);
            both.extend(at_level(y, super::scenes::loudest_db(x)));
            (format!("{a}+{b}"), both)
        })
        .filter(|(_, both)| both.len() < 2_200 * RATE / 1000)
        .collect();
    commands.extend(pairs);
    println!("{} commands", commands.len());
    let noises: Vec<(String, Vec<f32>)> = wavs("DANYWHERE_NOISES")
        .into_iter()
        .map(|(name, audio)| (name, trimmed(&audio, 2_400)))
        .collect();
    // Under the commands: no noise, and the first noise of each kind.
    let mut under: Vec<(String, Vec<f32>)> = vec![("-".into(), Vec::new())];
    for (name, noise) in &noises {
        let kind = name.split("__").next().unwrap_or(name);
        if !under.iter().any(|(n, _)| n.starts_with(kind)) {
            under.push((name.clone(), noise.clone()));
        }
    }
    let mut out = table_file("commands.tsv");
    let wav_dir = out_dir("commands");
    for (command_name, command) in &commands {
        for command_level in [-45.0f32, -35.0, -15.0] {
            let said = at_level(command, command_level);
            for onset_ms in [300usize, 900] {
                let len_ms = LEN_MS.max(onset_ms + said.len() * 1000 / RATE + 400);
                for (sound_name, sound) in sounds() {
                    let rooms: &[Room] = if sound.is_empty() {
                        &[Room::Measured]
                    } else {
                        &[Room::Measured, Room::Fundamental { echo_ms: 300 }]
                    };
                    for room_kind in rooms {
                        for sound_level in [-24.0f32, -15.0] {
                            if sound.is_empty() && sound_level != -24.0 {
                                continue;
                            }
                            for late_ms in [0usize, 250] {
                                for (noise_name, noise) in &under {
                                    let plain = sound_level == -15.0
                                        && late_ms == 0
                                        && matches!(room_kind, Room::Measured);
                                    if !noise.is_empty() && !plain {
                                        continue;
                                    }
                                    let mut parts = vec![(said.clone(), onset_ms)];
                                    if !noise.is_empty() {
                                        parts.push((at_level(noise, -35.0), 100));
                                    }
                                    let case = format!(
                                        "command\t{command_name}\t{sound_name}\t{}\t{sound_level}\t{late_ms}\t{command_level}\t{onset_ms}\t{noise_name}",
                                        room_name(*room_kind)
                                    );
                                    let heard = section(
                                        &sound,
                                        *room_kind,
                                        sound_level,
                                        late_ms,
                                        &parts,
                                        len_ms,
                                    );
                                    let wav = wav_dir.as_ref().filter(|_| {
                                        sound_name == "marimba"
                                            && matches!(room_kind, Room::Measured)
                                            && sound_level == -15.0
                                            && late_ms == 0
                                            && command_level == -35.0
                                            && onset_ms == 300
                                            && noise_name == "-"
                                    });
                                    let wav =
                                        wav.map(|dir| dir.join(format!("{command_name}.wav")));
                                    line(&mut out, &case, &heard, &sound, wav.as_deref());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
