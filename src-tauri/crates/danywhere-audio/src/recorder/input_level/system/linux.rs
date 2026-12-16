//! DanyWhere: a microphone's input level on Linux, through the programs
//! "Mute While Recording" uses for the output (`output_mute::system`):
//! `pactl` for a PulseAudio source, also on PipeWire through its pulse server, and
//! `amixer` for an ALSA card. A computer without them, or a source or card
//! without a volume, has no level. `LC_ALL=C` keeps their answers in the
//! form `super` parses.

use std::process::Command;

use super::{pulse_levels, pulse_volumes, AlsaCapture};

/// What `program` prints with `arguments`, when it succeeded.
fn answer(program: &str, arguments: &[&str]) -> Option<String> {
    let output = Command::new(program)
        .env("LC_ALL", "C")
        .args(arguments)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn succeeds(program: &str, arguments: &[&str]) -> bool {
    answer(program, arguments).is_some()
}

pub(super) fn read_pulse(source: &str) -> Option<Vec<f32>> {
    pulse_levels(&answer("pactl", &["get-source-volume", source])?)
}

pub(super) fn set_pulse(source: &str, levels: &[f32]) -> bool {
    let volumes = pulse_volumes(levels);
    let mut arguments = vec!["set-source-volume", source];
    arguments.extend(volumes.iter().map(String::as_str));
    succeeds("pactl", &arguments)
}

/// `amixer`'s arguments for the control `Capture` of `card`, then `rest`.
fn amixer_arguments<'a>(card: Option<&'a str>, rest: &[&'a str]) -> Vec<&'a str> {
    let mut arguments = Vec::new();
    if let Some(card) = card {
        arguments.extend(["-c", card]);
    }
    arguments.extend(rest);
    arguments
}

fn capture(card: Option<&str>) -> Option<AlsaCapture> {
    AlsaCapture::parse(&answer(
        "amixer",
        &amixer_arguments(card, &["sget", "Capture"]),
    )?)
}

pub(super) fn read_alsa(card: Option<&str>) -> Option<Vec<f32>> {
    Some(capture(card)?.levels())
}

pub(super) fn set_alsa(card: Option<&str>, levels: &[f32]) -> bool {
    let Some(capture) = capture(card) else {
        return false;
    };
    if capture.steps.len() != levels.len() {
        return false;
    }
    let steps = capture.steps_for(levels);
    succeeds(
        "amixer",
        &amixer_arguments(card, &["sset", "Capture", &steps]),
    )
}
