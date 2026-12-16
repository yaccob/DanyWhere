//! DanyWhere: the input level of this computer's microphones, by the
//! recorder's id of the device, `<host>:<device>` (cpal's `DeviceId`), the
//! same ways "Mute While Recording" reaches the output
//! (`output_mute::system`):
//!
//! - macOS, `coreaudio:<UID>`: Core Audio's input volume of the device
//!   (`macos.rs`), the main one or each channel's;
//! - Windows, `wasapi:<endpoint id>`: the capture endpoint's
//!   `IAudioEndpointVolume` (`windows.rs`), each channel's;
//! - Linux, `pulseaudio:<source>` (PulseAudio, and PipeWire through its
//!   pulse server, the host the recorder takes wherever one runs): the
//!   source's volume per channel through `pactl`; `alsa:<PCM>`: the
//!   control `Capture` of the PCM's card through `amixer` (`linux.rs`).
//!   `wpctl`, which the output's mute takes where there is no `pactl`,
//!   names a source by its node number only, not by the name the recorder
//!   knows.
//!
//! Anything else (a device without an id, another host, a test's fake)
//! has no level. The parsing of the ids and of the programs' answers is
//! here, without `cfg`, so its tests run on every system.

use super::InputLevel;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(windows)]
mod windows;

/// This computer's microphones.
pub struct SystemLevel;

/// A device by the recorder's id.
#[derive(Debug, PartialEq, Eq)]
pub enum Device<'a> {
    /// Core Audio's UID.
    CoreAudio(&'a str),
    /// The endpoint's id.
    Wasapi(&'a str),
    /// The source's name.
    Pulse(&'a str),
    /// The PCM's card (its number or name); `None`: the default card.
    Alsa(Option<&'a str>),
    /// Nothing whose level is known.
    Other,
}

impl<'a> Device<'a> {
    pub fn of(id: &'a str) -> Self {
        let Some((host, device)) = id.split_once(':') else {
            return Self::Other;
        };
        if device.is_empty() {
            return Self::Other;
        }
        match host {
            "coreaudio" => Self::CoreAudio(device),
            "wasapi" => Self::Wasapi(device),
            "pulseaudio" if !device.ends_with(".monitor") => Self::Pulse(device),
            "alsa" if device != "null" => Self::Alsa(alsa_card(device)),
            _ => Self::Other,
        }
    }
}

/// The card of an ALSA PCM: `hw:CARD=PCH,DEV=0` and `sysdefault:CARD=PCH`
/// name it, `hw:1,0` and `plughw:1` by number; `default` and the like are
/// the default card's.
fn alsa_card(pcm: &str) -> Option<&str> {
    let (_, arguments) = pcm.split_once(':')?;
    let first = arguments.split(',').next()?;
    let card = first.strip_prefix("CARD=").unwrap_or(first);
    (!card.is_empty() && !card.contains('=')).then_some(card)
}

/// PulseAudio's volume of 100 % (`PA_VOLUME_NORM`).
pub const PULSE_NORM: f32 = 65536.0;

/// The volumes `pactl get-source-volume` prints, per channel, as levels:
/// `Volume: front-left: 32768 /  50% / -18.06 dB,   front-right: …`.
pub fn pulse_levels(output: &str) -> Option<Vec<f32>> {
    let line = output
        .lines()
        .find(|line| line.trim_start().starts_with("Volume:"))?;
    let levels: Option<Vec<f32>> = line
        .split(',')
        .map(|channel| {
            let (before_slash, _) = channel.split_once('/')?;
            let raw = before_slash.rsplit(':').next()?.trim();
            raw.parse::<u32>().ok().map(|raw| raw as f32 / PULSE_NORM)
        })
        .collect();
    levels.filter(|levels| !levels.is_empty())
}

/// The arguments of `pactl set-source-volume` for `levels`.
pub fn pulse_volumes(levels: &[f32]) -> Vec<String> {
    levels
        .iter()
        .map(|level| ((level * PULSE_NORM).round().max(0.0) as u32).to_string())
        .collect()
}

/// The control's range and steps per channel that `amixer sget Capture`
/// prints: `Limits: Capture 0 - 63` and `Front Left: Capture 30 [48%] …`.
#[derive(Debug, PartialEq)]
pub struct AlsaCapture {
    pub min: i64,
    pub max: i64,
    pub steps: Vec<i64>,
}

impl AlsaCapture {
    pub fn parse(output: &str) -> Option<Self> {
        let mut limits = None;
        let mut steps = Vec::new();
        for line in output.lines().map(str::trim) {
            if let Some(range) = line.strip_prefix("Limits: Capture ") {
                let (min, max) = range.split_once(" - ")?;
                limits = Some((min.trim().parse().ok()?, max.trim().parse().ok()?));
            } else if let Some((_, rest)) = line.split_once(": Capture ") {
                if let Some(step) = rest.split_whitespace().next() {
                    if let Ok(step) = step.parse() {
                        steps.push(step);
                    }
                }
            }
        }
        let (min, max): (i64, i64) = limits?;
        (max > min && !steps.is_empty()).then_some(Self { min, max, steps })
    }

    pub fn levels(&self) -> Vec<f32> {
        let range = (self.max - self.min) as f32;
        self.steps
            .iter()
            .map(|step| ((step - self.min) as f32 / range).clamp(0.0, 1.0))
            .collect()
    }

    /// The argument of `amixer sset Capture` for `levels`: the steps, one
    /// per channel, separated by commas.
    pub fn steps_for(&self, levels: &[f32]) -> String {
        let range = (self.max - self.min) as f32;
        levels
            .iter()
            .map(|level| (self.min + (level * range).round() as i64).to_string())
            .collect::<Vec<_>>()
            .join(",")
    }
}

impl InputLevel for SystemLevel {
    fn read(&self, device: &str) -> Option<Vec<f32>> {
        match Device::of(device) {
            #[cfg(target_os = "macos")]
            Device::CoreAudio(uid) => macos::read(uid),
            #[cfg(windows)]
            Device::Wasapi(id) => windows::read(id),
            #[cfg(target_os = "linux")]
            Device::Pulse(source) => linux::read_pulse(source),
            #[cfg(target_os = "linux")]
            Device::Alsa(card) => linux::read_alsa(card),
            _ => None,
        }
    }

    fn set(&self, device: &str, levels: &[f32]) -> bool {
        match Device::of(device) {
            #[cfg(target_os = "macos")]
            Device::CoreAudio(uid) => macos::set(uid, levels),
            #[cfg(windows)]
            Device::Wasapi(id) => windows::set(id, levels),
            #[cfg(target_os = "linux")]
            Device::Pulse(source) => linux::set_pulse(source, levels),
            #[cfg(target_os = "linux")]
            Device::Alsa(card) => linux::set_alsa(card, levels),
            _ => {
                let _ = levels;
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_devices_id_names_its_system() {
        assert_eq!(
            Device::of("coreaudio:BuiltInMicrophoneDevice"),
            Device::CoreAudio("BuiltInMicrophoneDevice")
        );
        assert_eq!(
            Device::of("wasapi:{0.0.1.00000000}.{6c9f6a0e-1111-2222-3333-444455556666}"),
            Device::Wasapi("{0.0.1.00000000}.{6c9f6a0e-1111-2222-3333-444455556666}")
        );
        assert_eq!(
            Device::of("pulseaudio:alsa_input.usb-Example_Mic-00.mono-fallback"),
            Device::Pulse("alsa_input.usb-Example_Mic-00.mono-fallback")
        );
        assert_eq!(
            Device::of("alsa:hw:CARD=PCH,DEV=0"),
            Device::Alsa(Some("PCH"))
        );
        assert_eq!(
            Device::of("alsa:sysdefault:CARD=Mic"),
            Device::Alsa(Some("Mic"))
        );
        assert_eq!(Device::of("alsa:plughw:1,0"), Device::Alsa(Some("1")));
        assert_eq!(Device::of("alsa:default"), Device::Alsa(None));
    }

    #[test]
    fn what_has_no_level_is_another_device() {
        for id in [
            "fake:mic",
            "USB Mic#1",
            "coreaudio:",
            "pulseaudio:alsa_output.pci.analog-stereo.monitor",
            "alsa:null",
            "jack:system",
        ] {
            assert_eq!(Device::of(id), Device::Other, "{id}");
        }
    }

    #[test]
    fn pactl_s_volumes_read_per_channel() {
        let stereo = "Volume: front-left: 17695 /  27% / -34.12 dB,   front-right: 32768 /  50% / -18.06 dB\n        balance 0.30\n";
        assert_eq!(pulse_levels(stereo), Some(vec![17695.0 / PULSE_NORM, 0.5]));
        let mono = "Volume: mono: 65536 / 100% / 0.00 dB\n";
        assert_eq!(pulse_levels(mono), Some(vec![1.0]));
        assert_eq!(
            pulse_levels("Failed to get source volume: No such entity\n"),
            None
        );
        assert_eq!(pulse_levels(""), None);
    }

    #[test]
    fn pactl_gets_its_volumes_as_whole_numbers() {
        assert_eq!(pulse_volumes(&[0.75, 0.5]), vec!["49152", "32768"]);
        let back = pulse_levels("Volume: mono: 49152 /  75% / -7.50 dB").unwrap();
        assert_eq!(pulse_volumes(&back), vec!["49152"]);
    }

    #[test]
    fn amixer_s_capture_reads_per_channel() {
        let output = "Simple mixer control 'Capture',0\n  Capabilities: cvolume cswitch\n  Capture channels: Front Left - Front Right\n  Limits: Capture 0 - 63\n  Front Left: Capture 17 [27%] [-4.50dB] [on]\n  Front Right: Capture 63 [100%] [30.00dB] [on]\n";
        let capture = AlsaCapture::parse(output).expect("a control");
        assert_eq!(
            capture,
            AlsaCapture {
                min: 0,
                max: 63,
                steps: vec![17, 63]
            }
        );
        assert_eq!(capture.levels(), vec![17.0 / 63.0, 1.0]);
        assert_eq!(capture.steps_for(&[0.75, 1.0]), "47,63");
        let mono = "  Limits: Capture 0 - 80\n  Mono: Capture 40 [50%] [0.00dB] [on]\n";
        assert_eq!(AlsaCapture::parse(mono).unwrap().levels(), vec![0.5]);
        // A switch without a volume.
        let switch_only =
            "Simple mixer control 'Capture',0\n  Capabilities: cswitch\n  Front Left: Capture [on]\n";
        assert_eq!(AlsaCapture::parse(switch_only), None);
        assert_eq!(
            AlsaCapture::parse("amixer: Unable to find simple control 'Capture',0\n"),
            None
        );
    }
}
