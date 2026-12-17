//! Probe: what the voice detector makes of the app's own feedback sounds
//! picked up by the microphone at the start of a recording, and of short
//! words spoken right after the start, as the text section before a spoken
//! instruction's key.
//!
//! Each case is a recording made up of room noise (pink, at a level), the
//! sound as the speaker gives it (one bundled file, at a level at the
//! microphone, its pitch shifted, with or without a room's echo) from a
//! moment after the microphone's first audio, and, with a folder of words,
//! a word at a moment and a level. It goes through the recording's own
//! sink and detector (`CaptureSink`, Earshot with the recording's
//! smoothing), is cut at the key's moment as the spoken instruction cuts
//! it, and the text section is judged as the dictation judges it
//! (`Recording::heard_before_instruction`).
//!
//! cargo run -p danywhere-audio --example start_sound_probe -- <resources dir> [words dir]
//!
//! The words are any WAV files (the file name is printed); they aren't part
//! of the repository.

use danywhere_audio::audio_toolkit::audio::{CaptureSink, CaptureVad};
use danywhere_audio::audio_toolkit::decode_audio_file;
use danywhere_audio::audio_toolkit::vad::{
    frames_for_duration_ms, VAD_OFFLINE_HANGOVER_MS, VAD_STREAMING_HANGOVER_MS,
};
use danywhere_audio::recorder::create_smoothed_detector;
use danywhere_core::decode_policy::VadPolicy;
use danywhere_core::dictation_flow::ports::{
    HeardBefore, Recording, LEAST_VOICE_BESIDE_OWN_SOUND_MS as LEAST,
};
use handy_recorder::{AudioChunk, Sink};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};

const RATE: usize = 16_000;
const FRAME: usize = 256;

fn db(gain_db: f32) -> f32 {
    10f32.powf(gain_db / 20.0)
}

/// Pink-ish noise (a sum of three one-pole filtered white noises), scaled
/// to `rms_db` dBFS, the same on every run.
fn room(len: usize, rms_db: f32, seed: u32) -> Vec<f32> {
    let mut state = seed;
    let (mut a, mut b, mut c) = (0f32, 0f32, 0f32);
    let mut out: Vec<f32> = (0..len)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = (state >> 8) as f32 / (1 << 24) as f32 - 0.5;
            a = 0.997 * a + 0.03 * white;
            b = 0.96 * b + 0.15 * white;
            c = 0.5 * c + 0.5 * white;
            a + b + c
        })
        .collect();
    let rms = (out.iter().map(|x| x * x).sum::<f32>() / len as f32).sqrt();
    let gain = db(rms_db) / rms.max(1e-9);
    out.iter_mut().for_each(|x| *x *= gain);
    out
}

/// `sound` played `semitones` higher, as rodio's `speed` does: read
/// faster, so higher and shorter.
#[allow(dead_code)]
fn shifted(sound: &[f32], semitones: f32) -> Vec<f32> {
    let speed = 2f32.powf(semitones / 12.0);
    let len = (sound.len() as f32 / speed) as usize;
    (0..len)
        .map(|i| {
            let at = i as f32 * speed;
            let j = at as usize;
            let f = at - j as f32;
            let a = sound.get(j).copied().unwrap_or(0.0);
            let b = sound.get(j + 1).copied().unwrap_or(0.0);
            a + (b - a) * f
        })
        .collect()
}

/// A room's echo: the direct sound and a tail of decaying noise with
/// `rt60_ms`, the tail as loud as the direct sound in energy.
fn echoed(sound: &[f32], rt60_ms: usize) -> Vec<f32> {
    if rt60_ms == 0 {
        return sound.to_vec();
    }
    let tail_len = rt60_ms * RATE / 1000;
    let mut state = 0x2468_ace1u32;
    let mut ir: Vec<f32> = (0..tail_len)
        .map(|i| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = (state >> 8) as f32 / (1 << 24) as f32 - 0.5;
            // -60 dB over rt60
            white * 10f32.powf(-3.0 * i as f32 / tail_len as f32)
        })
        .collect();
    let energy = ir.iter().map(|x| x * x).sum::<f32>().sqrt();
    ir.iter_mut().for_each(|x| *x /= energy.max(1e-9));
    // Sparse convolution: every 4th tap, scaled, is plenty for a probe.
    let mut out = vec![0f32; sound.len() + tail_len];
    out[..sound.len()].copy_from_slice(sound);
    for (k, tap) in ir.iter().enumerate().step_by(4) {
        let tap = tap * 2.0;
        if tap == 0.0 {
            continue;
        }
        for (i, s) in sound.iter().enumerate() {
            out[i + k + 1] += s * tap;
        }
    }
    out
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0f32, |m, x| m.max(x.abs()))
}

fn mix_in(into: &mut [f32], what: &[f32], at: usize, peak_db: f32) {
    let gain = db(peak_db) / peak(what).max(1e-9);
    for (i, s) in what.iter().enumerate() {
        if let Some(slot) = into.get_mut(at + i) {
            *slot += s * gain;
        }
    }
}

/// What the dictation makes of the text section of `audio` cut at
/// `key_at`, and of the instruction section after it: (heard before,
/// voice ms before, instruction section counts as speech).
fn judge(audio: &[f32], key_at: usize) -> (HeardBefore, usize, usize, Vec<f32>, Vec<f32>) {
    let smoothed = create_smoothed_detector().expect("detector");
    let vad = CaptureVad::new(
        Box::new(smoothed),
        frames_for_duration_ms(VAD_OFFLINE_HANGOVER_MS, FRAME),
        frames_for_duration_ms(VAD_STREAMING_HANGOVER_MS, FRAME),
    );
    let (ready, _ready_rx) = mpsc::channel();
    let mut sink = CaptureSink::new(
        vad,
        VadPolicy::Offline,
        Arc::new(|_| {}),
        Arc::new(|_: &[f32]| {}),
        ready,
    );
    let sections = sink.sections();
    let mut text = None;
    for (i, frame) in audio.chunks(FRAME).enumerate() {
        if text.is_none() && i * FRAME >= key_at {
            text = sections.split();
        }
        let mut whole = [0f32; FRAME];
        whole[..frame.len()].copy_from_slice(frame);
        sink.process_chunk(AudioChunk {
            samples: &whole,
            sample_rate: RATE as u32,
            channels: 1,
            valid_frames: frame.len(),
        });
    }
    let text = text.or_else(|| sections.split()).expect("cut");
    let rest = sink.finish();
    let text_samples = text.samples.clone();
    let recording = Recording {
        samples: text.samples,
        input_silent: text.input_silent,
        speech: text.heard_speech,
        timeline: text.timeline,
    };
    let voiced = if recording.speech {
        recording.timeline.voiced_samples().unwrap_or(0) * 1000 / RATE
    } else {
        0
    };
    (
        recording.heard_before_instruction(),
        voiced,
        if rest.heard_speech && !rest.samples.is_empty() {
            rest.timeline.voiced_samples().unwrap_or(0) * 1000 / RATE
        } else {
            0
        },
        text_samples,
        rest.samples,
    )
}

fn label(heard: HeardBefore) -> &'static str {
    match heard {
        HeardBefore::Speech => "SPEECH",
        HeardBefore::Pause { .. } => "pause",
        HeardBefore::Nothing => "nothing",
        HeardBefore::NotJudged => "not judged",
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let resources = PathBuf::from(args.get(1).expect("resources dir"));
    let words = args.get(2).map(PathBuf::from);
    let only_words = args.get(3).is_some_and(|a| a == "words");

    // (file, the sound the app looks for: the same one)
    let sounds = [
        "marimba_e4.wav",
        "pop_e4.wav",
        "marimba_b4.wav",
        "pop_b4.wav",
        "marimba_b3.wav",
        "pop_double_gsharp5.wav",
    ];
    // The sound starts this long after the microphone's first audio (40 ms
    // and as measured on a MacBook Pro, 230 ms), or after the key.
    let delays = [230usize];
    let key_ms = [1260usize];
    let noises = [-75f32, -45.0];
    let levels = [-40f32, -30.0, -24.0, -18.0, -12.0, -6.0];
    let echoes = [0usize, 400];
    let pitches = [0f32, 5.0];

    if !only_words {
        println!("# Sounds alone: before | after (voice ms, verdict)");
        println!("sound | pitch | delay | noise | echo | peak | key | before ms | before | after ms | after | instr before | instr after ms");
        let mut counts = [0usize; 5];
        let only = std::env::var("PROBE_SOUND").ok();
        for sound_name in sounds {
            if only.as_deref().is_some_and(|only| only != sound_name) {
                continue;
            }
            let sound = decode_audio_file(&resources.join(sound_name)).expect("sound");
            for pitch in pitches {
                let pitched = danywhere_audio::own_sound::at_pitch(&sound, pitch);
                for echo in echoes {
                    let heard_sound = echoed(&pitched, echo);
                    for noise in noises {
                        for level in levels {
                            for delay in delays {
                                let sound_at = delay * RATE / 1000;
                                for key in key_ms {
                                    let key_at = key * RATE / 1000;
                                    let mut audio = room(key_at + RATE, noise, 0x1357_9bdf);
                                    mix_in(&mut audio, &heard_sound, sound_at, level);
                                    let (heard, voice, _, text, _) = judge(&audio, key_at);
                                    let of = danywhere_audio::own_sound::voice_of(
                                        &text,
                                        &pitched,
                                        danywhere_audio::own_sound::OwnSoundPlace::Instruction,
                                    );
                                    let after_ms = voice.saturating_sub(of.unwrap_or(0));
                                    let after = if heard == HeardBefore::Speech && after_ms < LEAST
                                    {
                                        "pause"
                                    } else {
                                        label(heard)
                                    };
                                    // The instruction section: the sound after the key, nothing said.
                                    let mut later = room(key_at + 2 * RATE, noise, 0x2357_9bdf);
                                    mix_in(&mut later, &heard_sound, key_at + sound_at, level);
                                    let (_, _, instr_ms, _, said) = judge(&later, key_at);
                                    let instr = instr_ms > 0;
                                    let instr_after = if instr {
                                        instr_ms.saturating_sub(
                                            danywhere_audio::own_sound::voice_of(
                                                &said,
                                                &pitched,
                                                danywhere_audio::own_sound::OwnSoundPlace::Instruction,
                                            )
                                            .unwrap_or(0),
                                        )
                                    } else {
                                        0
                                    };
                                    counts[0] += 1;
                                    counts[1] += usize::from(heard == HeardBefore::Speech);
                                    counts[2] += usize::from(after == "SPEECH");
                                    counts[3] += usize::from(instr);
                                    counts[4] += usize::from(instr && instr_after >= LEAST);
                                    println!("{sound_name} | {pitch} | {delay} | {noise} | {echo} | {level} | {key} | {voice} | {} | {after_ms} | {after} | {instr_ms} | {instr_after}", label(heard));
                                }
                            }
                        }
                    }
                }
            }
        }
        println!("# cases {}: before speech {}, after speech {}; instruction section speech before {}, after {}", counts[0], counts[1], counts[2], counts[3], counts[4]);
    }

    let Some(words) = words else {
        return;
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(&words)
        .expect("words dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "wav"))
        .collect();
    files.sort();
    println!("# Words, key 300 ms after the word's end");
    println!("word | sound in mic | word peak | word at ms | noise | before ms | before | after ms | after");
    let marimba = decode_audio_file(&resources.join("marimba_e4.wav")).expect("sound");
    let pop = decode_audio_file(&resources.join("pop_e4.wav")).expect("sound");
    let (mut said_before, mut said_after, mut total) = (0, 0, 0);
    let mut lost = Vec::new();
    for file in &files {
        let recorded = trimmed(&decode_audio_file(file).expect("word"));
        for voice_shift in [0f32, -4.0, 4.0] {
            let word = danywhere_audio::own_sound::at_pitch(&recorded, voice_shift);
            // "none": headphones, the app played marimba but the microphone didn't hear it.
            for (sound_label, heard_sound, looked_for) in [
                ("none", None, &marimba),
                ("marimba", Some(&marimba), &marimba),
                ("pop", Some(&pop), &pop),
            ] {
                for word_level in [-30f32, -18.0, -6.0] {
                    for word_at_ms in [100usize, 300] {
                        for noise in [-75f32, -45.0] {
                            let sound_at = 230 * RATE / 1000;
                            let word_at = word_at_ms * RATE / 1000;
                            let key_at = word_at + word.len() + 300 * RATE / 1000;
                            let mut audio = room(key_at + RATE / 2, noise, 0x1357_9bdf);
                            if let Some(sound) = heard_sound {
                                mix_in(&mut audio, sound, sound_at, -18.0);
                            }
                            mix_in(&mut audio, &word, word_at, word_level);
                            let (heard, voice, _, text, _) = judge(&audio, key_at);
                            let of = danywhere_audio::own_sound::voice_of(
                                &text,
                                looked_for,
                                danywhere_audio::own_sound::OwnSoundPlace::Instruction,
                            );
                            let after_ms = voice.saturating_sub(of.unwrap_or(0));
                            let said = heard == HeardBefore::Speech;
                            let said_now = said && after_ms >= LEAST;
                            total += 1;
                            said_before += usize::from(said);
                            said_after += usize::from(said_now);
                            if said && !said_now {
                                lost.push(format!("{}{voice_shift:+} {sound_label} {word_level} {word_at_ms} {noise}", name(file)));
                            }
                            println!(
                            "{}{voice_shift:+} | {sound_label} | {word_level} | {word_at_ms} | {noise} | {voice} | {} | {after_ms} | {}",
                            name(file),
                            label(heard),
                            if said_now { "SPEECH" } else if said { "pause (lost)" } else { label(heard) }
                        );
                        }
                    }
                }
            }
        }
    }
    println!(
        "# words counted as said: before {said_before} of {total}, after {said_after} of {total}"
    );
    for l in lost {
        println!("# lost: {l}");
    }
}

fn name(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The word without the silence a recording has around it: from 20 ms
/// before the first to 20 ms after the last stretch within 40 dB of its
/// peak.
fn trimmed(word: &[f32]) -> Vec<f32> {
    let floor = peak(word) * db(-40.0);
    let first = word.iter().position(|x| x.abs() > floor).unwrap_or(0);
    let last = word
        .iter()
        .rposition(|x| x.abs() > floor)
        .unwrap_or(word.len());
    let pad = 20 * RATE / 1000;
    word[first.saturating_sub(pad)..(last + pad).min(word.len())].to_vec()
}
