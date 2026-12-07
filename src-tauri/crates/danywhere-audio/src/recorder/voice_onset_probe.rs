//! DanyWhere: a probe, not a check. When does a recording's voice detection
//! open for a recorded sentence, how much audio does its first pass carry
//! (the pre-roll), and when does it close in a pause? What a live preview
//! that is fed the voice-passed frames has to live with.
//!
//!     DANYWHERE_VOICE_PROBE=<16 kHz mono wav> cargo test --workspace --lib -- \
//!         --ignored --nocapture voice_onset_probe
//!
//! `DANYWHERE_VOICE_PROBE_LEAD_MS` (1000) is the room noise before the
//! sentence, `DANYWHERE_VOICE_PROBE_NOISE` (0.001) its amplitude.

use super::*;
use crate::audio_toolkit::audio::decode_audio_file;
use crate::audio_toolkit::constants;
use crate::audio_toolkit::vad::{VadFrame, VoiceActivityDetector};

/// Noise between -1 and 1 that is the same in every run.
fn noise(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0
}

#[test]
#[ignore = "a probe: needs DANYWHERE_VOICE_PROBE=<16 kHz mono wav>"]
fn voice_onset_probe() {
    let path = std::env::var("DANYWHERE_VOICE_PROBE").expect("DANYWHERE_VOICE_PROBE names a wav");
    let number = |name: &str, default: f32| {
        std::env::var(name)
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(default)
    };
    let lead_ms = number("DANYWHERE_VOICE_PROBE_LEAD_MS", 1000.0);
    let level = number("DANYWHERE_VOICE_PROBE_NOISE", 0.001);
    let speech = decode_audio_file(std::path::Path::new(&path)).expect("the file decodes");
    let first_sound = speech.iter().position(|x| x.abs() >= 0.02).unwrap_or(0);
    let last_sound = speech.iter().rposition(|x| x.abs() >= 0.02).unwrap_or(0);
    let rate = constants::WHISPER_SAMPLE_RATE as f32;
    let lead = (lead_ms / 1000.0 * rate) as usize;
    let mut seed = 20_261_207;
    let mut audio: Vec<f32> = (0..lead).map(|_| noise(&mut seed) * level).collect();
    audio.extend_from_slice(&speech);
    audio
        .extend((0..constants::WHISPER_SAMPLE_RATE as usize * 2).map(|_| noise(&mut seed) * level));
    let speech_begins = (lead + first_sound) as f32 / rate;
    let speech_ends = (lead + last_sound) as f32 / rate;
    println!(
        "PROBE {path}: {:.2} s, sound from {:.3} s to {:.3} s of the stream",
        speech.len() as f32 / rate,
        speech_begins,
        speech_ends
    );

    let silero = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../resources/models/silero-vad-v6.2-F32.gguf"
    );
    let detectors: [(&str, Box<dyn VoiceActivityDetector>); 2] = [
        (
            "Silero",
            Box::new(SileroVad::new(silero, SILERO_VAD_THRESHOLD).expect("the bundled model")),
        ),
        (
            "Earshot",
            Box::new(EarshotVad::new(EARSHOT_VAD_THRESHOLD).expect("earshot")),
        ),
    ];
    for (name, detector) in detectors {
        let mut vad = smooth(detector);
        let frame = vad.frame_samples();
        let mut open = false;
        let mut opened = 0;
        for (index, chunk) in audio.chunks_exact(frame).enumerate() {
            let now = ((index + 1) * frame) as f32 / rate;
            match vad.push_frame(chunk).expect("the detector scores") {
                VadFrame::Speech(passed) if !open => {
                    open = true;
                    opened += 1;
                    println!(
                        "PROBE {name}: opens at {now:.3} s ({:+.3} s from the first sound), \
                         passing {:.3} s at once",
                        now - speech_begins,
                        passed.len() as f32 / rate
                    );
                }
                VadFrame::Noise if open => {
                    open = false;
                    println!(
                        "PROBE {name}: closes at {now:.3} s ({:+.3} s from the last sound)",
                        now - speech_ends
                    );
                }
                _ => {}
            }
        }
        println!("PROBE {name}: opened {opened} times, frames of {frame} samples");
    }
}
