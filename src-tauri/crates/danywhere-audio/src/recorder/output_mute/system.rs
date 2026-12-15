//! DanyWhere: this computer's output devices as "Mute While Recording"
//! mutes them, by an id of DanyWhere's own, `<way>:<device>`, which the
//! note of a mute keeps:
//!
//! - macOS, `coreaudio:<UID>`: the device's main mute in Core Audio's
//!   output scope (`macos.rs`), found again by its UID however the
//!   default changes; `osascript:default` where the default output has
//!   no main mute (some HDMI and USB outputs): the system's output mute
//!   through AppleScript, which only knows the default output;
//! - Windows, `wasapi:<endpoint id>`: the render endpoint's
//!   `IAudioEndpointVolume` mute (`windows.rs`), found again by its id; an
//!   endpoint that isn't active (unplugged) is away;
//! - Linux, `pulseaudio:<sink>`: the sink's mute through `pactl`, by its
//!   name (PulseAudio, and PipeWire through its pulse server); where there
//!   is no `pactl`, `wpctl:default` (PipeWire's `wpctl`, which names a sink
//!   by its node number only, which can change, so the default sink's) and
//!   `alsa:Master` (the default card's control `Master` through `amixer`),
//!   both of the default only (`linux.rs`).
//!
//! On all three the mute is the device's, not the process's: it stays when
//! DanyWhere ends, which is why the note is there. A device reached only
//! as "the default" can't be told away: its sound comes back on whatever
//! is the default then. The parsing of the ids and of the programs'
//! answers is here, without `cfg`, so its tests run on every system.

use super::OutputDevices;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux::default_output as default_here;
#[cfg(target_os = "macos")]
use macos::default_output as default_here;
#[cfg(windows)]
use windows::default_output as default_here;
#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
fn default_here() -> Option<String> {
    None
}

/// This computer's output devices.
pub struct SystemOutput;

/// A device by DanyWhere's id.
#[derive(Debug, PartialEq, Eq)]
pub enum Device<'a> {
    /// Core Audio's UID.
    CoreAudio(&'a str),
    /// The default output through AppleScript.
    OsaScript,
    /// The render endpoint's id.
    Wasapi(&'a str),
    /// The sink's name.
    Pulse(&'a str),
    /// PipeWire's default sink through `wpctl`.
    WpctlDefault,
    /// The default card's `Master`.
    AlsaMaster,
    /// Nothing known.
    Other,
}

impl<'a> Device<'a> {
    pub fn of(id: &'a str) -> Self {
        let Some((way, device)) = id.split_once(':') else {
            return Self::Other;
        };
        match (way, device) {
            (_, "") => Self::Other,
            ("coreaudio", uid) => Self::CoreAudio(uid),
            ("osascript", "default") => Self::OsaScript,
            ("wasapi", endpoint) => Self::Wasapi(endpoint),
            ("pulseaudio", sink) => Self::Pulse(sink),
            ("wpctl", "default") => Self::WpctlDefault,
            ("alsa", "Master") => Self::AlsaMaster,
            _ => Self::Other,
        }
    }
}

/// The default sink's name that `pactl info` prints:
/// `Default Sink: alsa_output.pci-0000_00_1f.3.analog-stereo`.
pub fn pulse_default_sink(output: &str) -> Option<&str> {
    output
        .lines()
        .find_map(|line| line.trim().strip_prefix("Default Sink:"))
        .map(str::trim)
        .filter(|sink| !sink.is_empty() && *sink != "@DEFAULT_SINK@")
}

/// The mute `pactl get-sink-mute` prints: `Mute: yes` or `Mute: no`.
pub fn pulse_mute(output: &str) -> Option<bool> {
    match output.trim().strip_prefix("Mute:")?.trim() {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

/// The mute `wpctl get-volume` prints: `Volume: 0.40 [MUTED]` when muted.
pub fn wpctl_mute(output: &str) -> Option<bool> {
    output
        .trim()
        .starts_with("Volume:")
        .then(|| output.contains("[MUTED]"))
}

/// The mute `amixer get Master` prints: `[off]` for a muted channel,
/// `[on]` otherwise.
pub fn amixer_mute(output: &str) -> Option<bool> {
    if output.contains("[off]") {
        Some(true)
    } else if output.contains("[on]") {
        Some(false)
    } else {
        None
    }
}

/// What `osascript -e "output muted of (get volume settings)"` prints.
pub fn osascript_mute(output: &str) -> Option<bool> {
    match output.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

impl OutputDevices for SystemOutput {
    fn default_output(&self) -> Option<String> {
        default_here()
    }

    fn read(&self, device: &str) -> Option<bool> {
        match Device::of(device) {
            #[cfg(target_os = "macos")]
            Device::CoreAudio(uid) => macos::read(uid),
            #[cfg(target_os = "macos")]
            Device::OsaScript => macos::read_osascript(),
            #[cfg(windows)]
            Device::Wasapi(id) => windows::read(id),
            #[cfg(target_os = "linux")]
            Device::Pulse(sink) => linux::read_pulse(sink),
            #[cfg(target_os = "linux")]
            Device::WpctlDefault => linux::read_wpctl(),
            #[cfg(target_os = "linux")]
            Device::AlsaMaster => linux::read_alsa(),
            _ => None,
        }
    }

    fn set(&self, device: &str, muted: bool) -> bool {
        match Device::of(device) {
            #[cfg(target_os = "macos")]
            Device::CoreAudio(uid) => macos::set(uid, muted),
            #[cfg(target_os = "macos")]
            Device::OsaScript => macos::set_osascript(muted),
            #[cfg(windows)]
            Device::Wasapi(id) => windows::set(id, muted),
            #[cfg(target_os = "linux")]
            Device::Pulse(sink) => linux::set_pulse(sink, muted),
            #[cfg(target_os = "linux")]
            Device::WpctlDefault => linux::set_wpctl(muted),
            #[cfg(target_os = "linux")]
            Device::AlsaMaster => linux::set_alsa(muted),
            _ => {
                let _ = muted;
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_devices_id_names_its_way() {
        assert_eq!(
            Device::of("coreaudio:AppleHDAEngineOutput:1B,0,1,1:0"),
            Device::CoreAudio("AppleHDAEngineOutput:1B,0,1,1:0")
        );
        assert_eq!(Device::of("osascript:default"), Device::OsaScript);
        assert_eq!(
            Device::of("wasapi:{0.0.0.00000000}.{6c9f6a0e-1111-2222-3333-444455556666}"),
            Device::Wasapi("{0.0.0.00000000}.{6c9f6a0e-1111-2222-3333-444455556666}")
        );
        assert_eq!(
            Device::of("pulseaudio:alsa_output.pci-0000_00_1f.3.analog-stereo"),
            Device::Pulse("alsa_output.pci-0000_00_1f.3.analog-stereo")
        );
        assert_eq!(Device::of("wpctl:default"), Device::WpctlDefault);
        assert_eq!(Device::of("alsa:Master"), Device::AlsaMaster);
        for other in [
            "",
            "fake:speakers",
            "coreaudio:",
            "wpctl:42",
            "alsa:PCM",
            "x",
        ] {
            assert_eq!(Device::of(other), Device::Other, "{other}");
        }
    }

    #[test]
    fn pactl_names_the_default_sink() {
        let info = "Server String: /run/user/1000/pulse/native\nServer Name: PulseAudio (on PipeWire 1.0.5)\nDefault Sink: alsa_output.usb-Headset-00.analog-stereo\nDefault Source: alsa_input.usb-Headset-00.mono-fallback\n";
        assert_eq!(
            pulse_default_sink(info),
            Some("alsa_output.usb-Headset-00.analog-stereo")
        );
        assert_eq!(pulse_default_sink("Default Sink: \n"), None);
        assert_eq!(pulse_default_sink("Server Name: pulseaudio\n"), None);
    }

    #[test]
    fn the_programs_answers_read_as_a_mute() {
        assert_eq!(pulse_mute("Mute: yes\n"), Some(true));
        assert_eq!(pulse_mute("Mute: no\n"), Some(false));
        assert_eq!(
            pulse_mute("Failed to get sink mute: No such entity\n"),
            None
        );
        assert_eq!(wpctl_mute("Volume: 0.40 [MUTED]\n"), Some(true));
        assert_eq!(wpctl_mute("Volume: 0.40\n"), Some(false));
        assert_eq!(
            wpctl_mute("Translate ID error: '@DEFAULT_AUDIO_SINK@'\n"),
            None
        );
        assert_eq!(
            amixer_mute("  Front Left: Playback 40 [62%] [-25.50dB] [off]\n"),
            Some(true)
        );
        assert_eq!(
            amixer_mute("  Mono: Playback 40 [62%] [-25.50dB] [on]\n"),
            Some(false)
        );
        assert_eq!(amixer_mute("  Mono: Playback 40 [62%]\n"), None);
        assert_eq!(osascript_mute("true\n"), Some(true));
        assert_eq!(osascript_mute("false\n"), Some(false));
        assert_eq!(osascript_mute("missing value\n"), None);
    }
}
