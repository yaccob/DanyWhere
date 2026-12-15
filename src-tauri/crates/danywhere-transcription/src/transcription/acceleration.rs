//! Where a model is loaded on this computer: what the setting "Hardware
//! Acceleration" says, and where the GPU can't be used at all. For both
//! engines of this computer: the worker gets it as its load's target, the
//! helper as the CPU or not.

use super::emulation;
use crate::engine_supervisor::DeviceSelector;
use crate::engine_types::Accelerator;
use danywhere_core::settings::{AppSettings, TranscribeAcceleratorSetting};
use serde::Serialize;
use specta::Type;

/// Map the accelerator setting to where the worker loads a model
/// ([`Accelerator`]).
///
/// `Auto` lets the library pick the best device (with CPU fallback), while
/// `Cpu` forces strict CPU. An emulated x64 process on Windows ARM64 forces
/// strict CPU for every setting.
fn select_transcribe_backend_for_host(
    setting: TranscribeAcceleratorSetting,
    gpu_disabled: bool,
) -> Accelerator {
    match effective_transcribe_accelerator(setting, gpu_disabled) {
        TranscribeAcceleratorSetting::Cpu => Accelerator::Cpu,
        TranscribeAcceleratorSetting::Auto => Accelerator::Auto,
    }
}

/// Where the worker loads a model: on the device the command line names
/// (`--device-index`, a measuring tool that is never stored), else as the
/// stored "Hardware Acceleration" says, "Auto" or "CPU". Since the user's
/// 358 b no particular card comes from the settings, as for the Sharplight
/// helper (`speech_devices::helper_on_cpu`).
pub(super) fn worker_load_target(
    settings: &AppSettings,
    device_index: Option<usize>,
    gpu_disabled: bool,
) -> (Accelerator, DeviceSelector) {
    match device_index {
        Some(index) => (Accelerator::Auto, DeviceSelector::Index(index)),
        None => (
            select_transcribe_backend_for_host(settings.transcribe_accelerator, gpu_disabled),
            DeviceSelector::Auto,
        ),
    }
}

pub(super) fn transcribe_gpu_disabled_for_host() -> bool {
    emulation::is_windows_x64_emulated_on_arm64()
}

fn effective_transcribe_accelerator(
    setting: TranscribeAcceleratorSetting,
    gpu_disabled: bool,
) -> TranscribeAcceleratorSetting {
    if gpu_disabled {
        TranscribeAcceleratorSetting::Cpu
    } else {
        setting
    }
}

/// What "Hardware Acceleration" offers: "Auto" and "CPU", and only "CPU"
/// where the GPU can't be used.
fn available_transcribe_accelerators(gpu_disabled: bool) -> Vec<String> {
    if gpu_disabled {
        vec!["cpu".to_string()]
    } else {
        vec!["auto".to_string(), "cpu".to_string()]
    }
}

#[derive(Serialize, Clone, Debug, Type)]
pub struct AvailableAccelerators {
    pub transcribe: Vec<String>,
}

/// Return the accelerators available to this process on its current host.
pub fn get_available_accelerators() -> AvailableAccelerators {
    AvailableAccelerators {
        transcribe: available_transcribe_accelerators(transcribe_gpu_disabled_for_host()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings as a store with "Hardware Acceleration" at `accelerator`
    /// and, where given, a particular card is read (before its migrations).
    fn stored_acceleration(accelerator: &str, card: Option<&str>) -> AppSettings {
        let mut raw = serde_json::json!({ "transcribe_accelerator": accelerator });
        if let Some(card) = card {
            raw["transcribe_gpu_device"] = serde_json::json!(card);
        }
        serde_json::from_value(raw).expect("a store parses")
    }

    /// The user's 358 b: the worker never loads on a card the settings
    /// name; "Auto" lets it choose, as the Sharplight helper does.
    #[test]
    fn the_worker_never_gets_a_card_from_the_settings() {
        let settings = stored_acceleration("gpu", Some("[\"vulkan\",\"id\",\"0000:01:00.0\"]"));
        assert_eq!(
            worker_load_target(&settings, None, false),
            (Accelerator::Auto, DeviceSelector::Auto)
        );
        assert_eq!(
            worker_load_target(&stored_acceleration("auto", None), None, false),
            (Accelerator::Auto, DeviceSelector::Auto)
        );
        assert_eq!(
            worker_load_target(&stored_acceleration("cpu", None), None, false),
            (Accelerator::Cpu, DeviceSelector::Auto)
        );
        // Where the GPU can't be used, every setting is the CPU.
        assert_eq!(
            worker_load_target(&settings, None, true),
            (Accelerator::Cpu, DeviceSelector::Auto)
        );
    }

    /// `--device-index` stays a measuring tool of the command line, for
    /// transcribe.cpp only, and is never stored.
    #[test]
    fn the_command_lines_device_index_still_names_the_workers_device() {
        assert_eq!(
            worker_load_target(&stored_acceleration("cpu", None), Some(1), false),
            (Accelerator::Auto, DeviceSelector::Index(1))
        );
    }

    /// The Debug page's row offers "Auto" and "CPU", and only "CPU" where
    /// the GPU can't be used.
    #[test]
    fn the_page_offers_auto_and_cpu_only() {
        assert_eq!(available_transcribe_accelerators(false), ["auto", "cpu"]);
        assert_eq!(available_transcribe_accelerators(true), ["cpu"]);
    }

    #[test]
    fn normal_hosts_preserve_every_transcribe_accelerator_setting() {
        for setting in [
            TranscribeAcceleratorSetting::Auto,
            TranscribeAcceleratorSetting::Cpu,
        ] {
            assert_eq!(effective_transcribe_accelerator(setting, false), setting);
        }
        assert_eq!(available_transcribe_accelerators(false), ["auto", "cpu"]);
        assert_eq!(
            select_transcribe_backend_for_host(TranscribeAcceleratorSetting::Auto, false),
            Accelerator::Auto
        );
        assert_eq!(
            select_transcribe_backend_for_host(TranscribeAcceleratorSetting::Cpu, false),
            Accelerator::Cpu
        );
    }

    #[test]
    fn emulated_x64_on_arm64_forces_every_transcribe_setting_to_cpu() {
        for setting in [
            TranscribeAcceleratorSetting::Auto,
            TranscribeAcceleratorSetting::Cpu,
        ] {
            assert_eq!(
                effective_transcribe_accelerator(setting, true),
                TranscribeAcceleratorSetting::Cpu
            );
            assert_eq!(
                select_transcribe_backend_for_host(setting, true),
                Accelerator::Cpu
            );
        }
        assert_eq!(available_transcribe_accelerators(true), ["cpu"]);
    }
}
