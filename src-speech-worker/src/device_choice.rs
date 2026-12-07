//! Which of a provider's devices a load may try, as the helper
//! `danywhere-live-host` chooses (`src-live-host/DeviceChoice.cs`).

use crate::engine::{Device, DeviceKind};

/// The devices of `provider` that a load asked for as `wanted` (`auto` or a
/// provider's name) may try, graphics cards of their own before integrated
/// ones and otherwise in the order given.
///
/// `auto` passes over a GPU provider's software devices. On a system
/// without a graphics driver Vulkan lists llvmpipe, Mesa's renderer on the
/// CPU, and Sharplight's own CPU provider is far faster than Vulkan on top
/// of it (measured for the helper on GitHub's runners: first words after 3.2
/// to 6.1 s on llvmpipe, 1.4 s on the CPU provider). So `auto` leaves such a
/// system to the CPU provider without trying.
///
/// A provider asked for by name keeps every device: who names Vulkan gets
/// its software renderer too.
pub fn candidates(wanted: &str, provider: &str, devices: Vec<Device>) -> Vec<Device> {
    let mut kept: Vec<Device> = devices
        .into_iter()
        .filter(|device| !(wanted == "auto" && provider != "cpu" && device.kind == DeviceKind::Cpu))
        .collect();
    // Stable: devices of one kind keep the engine's order.
    kept.sort_by_key(|device| match device.kind {
        DeviceKind::DiscreteGpu => 0,
        DeviceKind::IntegratedGpu => 1,
        DeviceKind::VirtualGpu | DeviceKind::Other => 2,
        DeviceKind::Cpu => 3,
    });
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str, kind: DeviceKind) -> Device {
        Device {
            id: format!("{name}:0"),
            name: name.to_string(),
            kind,
        }
    }

    fn discrete() -> Device {
        device("Radeon RX 7800", DeviceKind::DiscreteGpu)
    }

    fn integrated() -> Device {
        device("Intel Iris Xe", DeviceKind::IntegratedGpu)
    }

    fn llvmpipe() -> Device {
        device("llvmpipe (LLVM 19.1.1, 256 bits)", DeviceKind::Cpu)
    }

    fn processor() -> Device {
        device("CPU", DeviceKind::Cpu)
    }

    fn tried(wanted: &str, provider: &str, devices: &[Device]) -> Vec<String> {
        candidates(wanted, provider, devices.to_vec())
            .into_iter()
            .map(|device| device.name)
            .collect()
    }

    #[test]
    fn auto_leaves_a_system_whose_only_vulkan_device_is_a_software_renderer_to_the_cpu_provider() {
        assert!(tried("auto", "vulkan", &[llvmpipe()]).is_empty());
    }

    #[test]
    fn auto_keeps_the_graphics_cards_and_passes_over_a_software_renderer_among_them() {
        assert_eq!(
            tried("auto", "vulkan", &[discrete(), llvmpipe(), integrated()]),
            [discrete().name, integrated().name]
        );
    }

    #[test]
    fn a_graphics_card_of_its_own_is_tried_before_an_integrated_one() {
        assert_eq!(
            tried("auto", "vulkan", &[integrated(), discrete()]),
            [discrete().name, integrated().name]
        );
        assert_eq!(
            tried("vulkan", "vulkan", &[llvmpipe(), integrated(), discrete()]),
            [discrete().name, integrated().name, llvmpipe().name]
        );
    }

    #[test]
    fn a_gpu_provider_asked_for_by_name_may_use_its_software_renderer() {
        assert_eq!(tried("vulkan", "vulkan", &[llvmpipe()]), [llvmpipe().name]);
        assert_eq!(
            tried("vulkan", "vulkan", &[discrete(), llvmpipe()]),
            [discrete().name, llvmpipe().name]
        );
    }

    #[test]
    fn the_cpu_provider_keeps_its_device_under_auto_and_by_name() {
        assert_eq!(tried("auto", "cpu", &[processor()]), [processor().name]);
        assert_eq!(tried("cpu", "cpu", &[processor()]), [processor().name]);
    }

    #[test]
    fn a_provider_without_a_device_has_none_to_try() {
        assert!(tried("auto", "vulkan", &[]).is_empty());
        assert!(tried("metal", "metal", &[]).is_empty());
    }
}
