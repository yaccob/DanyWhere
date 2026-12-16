//! DanyWhere: the output's mute on Linux through `pactl` (a sink by its
//! name; PulseAudio, and PipeWire through its pulse server), else
//! PipeWire's `wpctl` or ALSA's `amixer` on the default output. `LC_ALL=C`
//! keeps their answers in the form `super` parses.

use std::process::Command;

use super::{amixer_mute, pulse_default_sink, pulse_mute, wpctl_mute};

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

fn flag(muted: bool) -> &'static str {
    if muted {
        "1"
    } else {
        "0"
    }
}

pub(super) fn default_output() -> Option<String> {
    if let Some(info) = answer("pactl", &["info"]) {
        if let Some(sink) = pulse_default_sink(&info) {
            return Some(format!("pulseaudio:{sink}"));
        }
    }
    if read_wpctl().is_some() {
        return Some("wpctl:default".to_string());
    }
    read_alsa().map(|_| "alsa:Master".to_string())
}

pub(super) fn read_pulse(sink: &str) -> Option<bool> {
    pulse_mute(&answer("pactl", &["get-sink-mute", sink])?)
}

pub(super) fn set_pulse(sink: &str, muted: bool) -> bool {
    succeeds("pactl", &["set-sink-mute", sink, flag(muted)])
}

pub(super) fn read_wpctl() -> Option<bool> {
    wpctl_mute(&answer("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])?)
}

pub(super) fn set_wpctl(muted: bool) -> bool {
    succeeds("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", flag(muted)])
}

pub(super) fn read_alsa() -> Option<bool> {
    amixer_mute(&answer("amixer", &["get", "Master"])?)
}

pub(super) fn set_alsa(muted: bool) -> bool {
    let state = if muted { "mute" } else { "unmute" };
    succeeds("amixer", &["set", "Master", state])
}
