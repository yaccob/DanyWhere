//! DanyWhere: the compute devices the speech helper sees.
//!
//! The helper `danywhere-live-host --info` lists the devices of each of its
//! providers (Metal on macOS, Vulkan elsewhere, and the CPU), one object per
//! device under `devices` ([`devices_of_info`]). This is what the app knows
//! of this computer's GPUs without transcribe.cpp: whether it has one that
//! computes speech (the machine's tier, which the models' recommendations
//! and the onboarding's first choice follow), the log's line at the start
//! and `--list-devices`. The list is read once and kept ([`HelperDevices`]).
//!
//! What counts as a GPU is what the helper's own "auto" tries
//! (`src-live-host/DeviceChoice.cs`): a discrete or an integrated GPU. A
//! virtual one, such as Mesa's llvmpipe on a system without a graphics
//! driver, computes on the CPU and is no GPU.
//!
//! Which device a load asks the helper for follows the application's
//! choice "Hardware Acceleration" on the Debug page ([`helper_device`]):
//! "Auto" leaves it to the helper, "CPU" asks for the CPU, and a GPU of the
//! helper's ([`accelerators`]) is asked for by its index and kept in the
//! setting `transcribe_gpu_device` by its name ([`choice_key`]), so that a
//! GPU chosen before, with transcribe.cpp's list, is kept as well
//! ([`adopted_choice`]). The same for the live preview, a dictation's own
//! stream and its whole recordings; transcribe.cpp's worker gets the same
//! GPU by its name until it leaves the package.

use crate::engine_supervisor::DeviceInfo;
pub use crate::speech_host::HelperDevice;
use crate::transcription::{AvailableAccelerators, GpuDeviceOption};
use danywhere_core::settings::TranscribeAcceleratorSetting;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

/// How long `--info` may take. It loads no model: on an M1 Pro it answers
/// within a second; a first start after an update opens the GPU's driver.
pub const INFO_LIMIT: Duration = Duration::from_secs(60);

/// Sharplight's device kinds (`Sharplight.Runtime.DeviceKind`); a kind this
/// app doesn't know yet is `Other`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum SpeechDeviceKind {
    DiscreteGpu,
    IntegratedGpu,
    VirtualGpu,
    Cpu,
    #[serde(other)]
    Other,
}

/// One device as the helper lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SpeechDevice {
    /// The provider that lists it ("metal", "vulkan", "cpu"): the name a
    /// load asks the helper for.
    pub provider: String,
    /// Its position in that provider's list.
    pub index: u32,
    pub name: String,
    pub kind: SpeechDeviceKind,
    /// Its own memory in MiB (the system's memory for a CPU); 0 when the
    /// driver doesn't say.
    pub memory_mb: u64,
}

impl SpeechDevice {
    /// Whether it is a GPU that computes speech: a discrete or an
    /// integrated one, never a virtual GPU or the CPU.
    pub fn is_gpu(&self) -> bool {
        matches!(
            self.kind,
            SpeechDeviceKind::DiscreteGpu | SpeechDeviceKind::IntegratedGpu
        )
    }

    /// Its line in `--list-devices`, in the form that list has had since
    /// before the helper (the package checks read `kind=`): `kind` is the
    /// provider.
    pub fn list_line(&self) -> String {
        format!(
            "index={} kind={} name={} vram={}MB",
            self.index, self.provider, self.name, self.memory_mb
        )
    }
}

/// The devices of the helper's `--info` answer `stdout`: the `devices` of
/// its line `{"event":"info",…}`. A helper from before that field lists
/// none; an answer without that line is an error.
pub fn devices_of_info(stdout: &str) -> Result<Vec<SpeechDevice>, String> {
    #[derive(Deserialize)]
    struct Info {
        event: String,
        #[serde(default)]
        devices: Vec<SpeechDevice>,
    }
    stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<Info>(line.trim()).ok())
        .find(|info| info.event == "info")
        .map(|info| info.devices)
        .ok_or_else(|| "the helper's --info gave no info line".to_string())
}

/// What the app tells the frontend of the speech devices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct SpeechDevices {
    /// Every device the helper lists, in its order.
    pub devices: Vec<SpeechDevice>,
    /// Whether this computer has a GPU that computes speech. Never on a
    /// host whose GPU the app doesn't use (`gpu_disabled`: a Windows x64
    /// build emulated on ARM64).
    pub gpu: bool,
}

/// The report of `devices` for the frontend.
pub fn report(devices: Vec<SpeechDevice>, gpu_disabled: bool) -> SpeechDevices {
    let gpu = !gpu_disabled && devices.iter().any(SpeechDevice::is_gpu);
    SpeechDevices { devices, gpu }
}

/// What the setting `transcribe_gpu_device` stores for `device`, a GPU of
/// the helper's: its name, as `{"name": …}`. A name, since the helper's
/// index may change with a driver or a GPU plugged in; a JSON object, so
/// that it never reads as the key transcribe.cpp stored up to 0.9.9
/// (`["vulkan","id","0000:01:00.0"]`, an array).
pub fn choice_key(device: &SpeechDevice) -> String {
    serde_json::json!({ "name": device.name }).to_string()
}

/// The name of the GPU the stored choice `stored` names ([`choice_key`]);
/// `None` for transcribe.cpp's older key or anything else.
pub fn chosen_name(stored: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Chosen {
        name: String,
    }
    serde_json::from_str::<Chosen>(stored)
        .ok()
        .map(|chosen| chosen.name)
}

/// The compute device a load asks the helper for, by the application's
/// choice "Hardware Acceleration" (`setting` and the GPU `stored` for it):
///
/// - the CPU on a host whose GPU the app leaves alone (`gpu_disabled`);
/// - the GPU `pinned` for a run without a window (`--device-index`),
///   whatever the settings say;
/// - the CPU with the setting "CPU";
/// - with a GPU chosen, the helper's GPU of that name (the first, should
///   two share it), by its index; a name the helper doesn't list as a GPU
///   counts as "Auto", as transcribe.cpp's older key does until its name
///   is adopted ([`adopted_choice`]);
/// - else "Auto": the helper picks.
///
/// `devices` is asked only with a GPU chosen: reading them may start the
/// helper once.
pub fn helper_device(
    setting: TranscribeAcceleratorSetting,
    stored: Option<&str>,
    gpu_disabled: bool,
    pinned: Option<u32>,
    devices: impl FnOnce() -> Vec<SpeechDevice>,
) -> HelperDevice {
    if gpu_disabled {
        return HelperDevice::Cpu;
    }
    if let Some(index) = pinned {
        return HelperDevice::Gpu(index);
    }
    match setting {
        TranscribeAcceleratorSetting::Cpu => HelperDevice::Cpu,
        TranscribeAcceleratorSetting::Auto => HelperDevice::Auto,
        TranscribeAcceleratorSetting::Gpu => {
            let Some(name) = stored.and_then(chosen_name) else {
                return HelperDevice::Auto;
            };
            devices()
                .iter()
                .find(|device| device.is_gpu() && device.name.trim() == name.trim())
                .map_or(HelperDevice::Auto, |device| HelperDevice::Gpu(device.index))
        }
    }
}

/// What the choice "Hardware Acceleration" offers: "Auto", the helper's
/// GPUs and "CPU", or the CPU alone on a host whose GPU the app leaves
/// alone. A virtual GPU and the CPU are no GPU to choose.
pub fn accelerators(devices: &[SpeechDevice], gpu_disabled: bool) -> AvailableAccelerators {
    let gpu_devices = if gpu_disabled {
        Vec::new()
    } else {
        devices
            .iter()
            .filter(|device| device.is_gpu())
            .map(|device| GpuDeviceOption {
                id: choice_key(device),
                name: device.name.clone(),
                total_vram_mb: usize::try_from(device.memory_mb).unwrap_or(usize::MAX),
            })
            .collect()
    };
    AvailableAccelerators {
        transcribe: crate::transcription::available_transcribe_accelerators(gpu_disabled),
        gpu_devices,
    }
}

/// A GPU chosen before the list came from the helper, by the name of the
/// device that transcribe.cpp's key `stored` names among the worker's
/// devices `worker` (its label: the name a GPU's driver gives it, as the
/// helper does). `None` where there is nothing to adopt: a choice that is
/// the helper's already, a key the worker doesn't list now, or no GPU's.
pub fn adopted_choice(stored: &str, worker: &[DeviceInfo]) -> Option<String> {
    if chosen_name(stored).is_some() {
        return None;
    }
    worker
        .iter()
        .find(|device| device.is_gpu() && device.key == stored)
        .map(|device| serde_json::json!({ "name": device.label().trim() }).to_string())
}

/// The helper's GPU of index `index` among `devices`, for `--device-index`.
pub fn pinned_gpu(devices: &[SpeechDevice], index: usize) -> Result<&SpeechDevice, String> {
    devices
        .iter()
        .find(|device| device.is_gpu() && usize::try_from(device.index).ok() == Some(index))
        .ok_or_else(|| {
            format!("the speech helper lists no GPU with index {index} (see --list-devices)")
        })
}

/// Whether the app leaves this host's GPU alone: a Windows x64 build
/// emulated on an ARM64 host.
pub fn gpu_disabled_for_host() -> bool {
    crate::transcription::emulation::is_windows_x64_emulated_on_arm64()
}

/// Asks `helper --info` for its devices, with `home` as its Sharplight's
/// folder, and gives up after `limit`.
pub fn read(
    helper: &Path,
    home: Option<&Path>,
    limit: Duration,
) -> Result<Vec<SpeechDevice>, String> {
    let mut command = Command::new(helper);
    command
        .arg("--info")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(home) = home {
        command.env("SHARPLIGHT_HOME", home);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window beside the app (CREATE_NO_WINDOW).
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("couldn't start {}: {error}", helper.display()))?;
    let mut stdout = child.stdout.take();
    let reader = thread::spawn(move || {
        let mut text = String::new();
        if let Some(stdout) = stdout.as_mut() {
            let _ = stdout.read_to_string(&mut text);
        }
        text
    });
    let until = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < until => thread::sleep(Duration::from_millis(20)),
            // The reader is left to end by itself: a process the helper
            // started may hold its output open after the helper has ended.
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{} --info took longer than {limit:?}",
                    helper.display()
                ));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("lost {} --info: {error}", helper.display()));
            }
        }
    };
    let text = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(format!("{} --info ended with {status}", helper.display()));
    }
    devices_of_info(&text)
}

/// The helper's devices, read once and kept: the helper is the one in the
/// app's package and doesn't change while the app runs. A read that failed
/// is tried again at the next ask.
pub struct HelperDevices {
    helper: Option<PathBuf>,
    home: Option<PathBuf>,
    limit: Duration,
    read: Mutex<Option<Vec<SpeechDevice>>>,
}

impl HelperDevices {
    /// The devices of `helper` (`None`: this computer has no helper, so no
    /// devices), with `home` as its Sharplight's folder.
    pub fn new(helper: Option<PathBuf>, home: Option<PathBuf>) -> Self {
        Self::within(helper, home, INFO_LIMIT)
    }

    fn within(helper: Option<PathBuf>, home: Option<PathBuf>, limit: Duration) -> Self {
        Self {
            helper,
            home,
            limit,
            read: Mutex::new(None),
        }
    }

    /// The devices, read now unless they were read before. Without a helper
    /// an error that says so.
    pub fn get(&self) -> Result<Vec<SpeechDevice>, String> {
        let mut read = self
            .read
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(devices) = read.as_ref() {
            return Ok(devices.clone());
        }
        let helper = self
            .helper
            .as_deref()
            .ok_or_else(|| "this computer has no speech helper".to_string())?;
        let devices = self::read(helper, self.home.as_deref(), self.limit)?;
        *read = Some(devices.clone());
        Ok(devices)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(
        provider: &str,
        index: u32,
        name: &str,
        kind: SpeechDeviceKind,
        memory_mb: u64,
    ) -> SpeechDevice {
        SpeechDevice {
            provider: provider.to_string(),
            index,
            name: name.to_string(),
            kind,
            memory_mb,
        }
    }

    /// The answer of a helper on a Mac with Apple silicon, as `--info`
    /// writes it.
    const MAC: &str = r#"{"event":"info","t_ms":0.1,"protocol":1,"sharplight":"0.6.0-alpha.1721+d55c8e77","os":"osx-arm64","providers":{"metal":["metal:0 Apple M1 Pro (IntegratedGpu, 21845 MiB)"],"cpu":["cpu:0 Arm64 CPU (Cpu, 16384 MiB)"]},"devices":[{"provider":"metal","index":0,"name":"Apple M1 Pro","kind":"IntegratedGpu","memory_mb":21845},{"provider":"cpu","index":0,"name":"Arm64 CPU","kind":"Cpu","memory_mb":16384}]}"#;

    #[test]
    fn the_devices_come_from_the_info_line_in_their_order() {
        let stdout = format!("{MAC}\n");
        assert_eq!(
            devices_of_info(&stdout).unwrap(),
            vec![
                device(
                    "metal",
                    0,
                    "Apple M1 Pro",
                    SpeechDeviceKind::IntegratedGpu,
                    21845
                ),
                device("cpu", 0, "Arm64 CPU", SpeechDeviceKind::Cpu, 16384),
            ]
        );
    }

    #[test]
    fn a_kind_the_app_doesnt_know_is_other() {
        let stdout = r#"{"event":"info","devices":[{"provider":"npu","index":0,"name":"X","kind":"NeuralEngine","memory_mb":0}]}"#;
        assert_eq!(
            devices_of_info(stdout).unwrap(),
            vec![device("npu", 0, "X", SpeechDeviceKind::Other, 0)]
        );
    }

    #[test]
    fn a_helper_from_before_the_devices_field_lists_none() {
        let stdout = r#"{"event":"info","protocol":1,"providers":{"cpu":["cpu:0 X64 CPU (Cpu, 16378 MiB)"]}}"#;
        assert_eq!(devices_of_info(stdout).unwrap(), Vec::new());
    }

    #[test]
    fn an_answer_without_the_info_line_is_an_error() {
        assert!(devices_of_info("").is_err());
        assert!(devices_of_info(r#"{"event":"error","message":"no Vulkan"}"#).is_err());
    }

    #[test]
    fn only_a_discrete_or_an_integrated_gpu_counts_as_a_gpu() {
        let counts = |kind| device("vulkan", 0, "d", kind, 0).is_gpu();
        assert!(counts(SpeechDeviceKind::DiscreteGpu));
        assert!(counts(SpeechDeviceKind::IntegratedGpu));
        assert!(!counts(SpeechDeviceKind::VirtualGpu));
        assert!(!counts(SpeechDeviceKind::Cpu));
        assert!(!counts(SpeechDeviceKind::Other));
    }

    #[test]
    fn a_device_lists_as_the_package_checks_read_it() {
        assert_eq!(
            device(
                "metal",
                0,
                "Apple M1 Pro",
                SpeechDeviceKind::IntegratedGpu,
                21845
            )
            .list_line(),
            "index=0 kind=metal name=Apple M1 Pro vram=21845MB"
        );
        assert_eq!(
            device("cpu", 0, "X64 CPU", SpeechDeviceKind::Cpu, 16378).list_line(),
            "index=0 kind=cpu name=X64 CPU vram=16378MB"
        );
    }

    #[test]
    fn the_report_says_gpu_only_with_a_real_gpu_and_never_on_a_host_without_one() {
        let mac = devices_of_info(MAC).unwrap();
        assert!(report(mac.clone(), false).gpu);
        assert!(!report(mac, true).gpu);
        let llvmpipe = vec![
            device(
                "vulkan",
                0,
                "llvmpipe (LLVM 20.1.2, 256 bits)",
                SpeechDeviceKind::VirtualGpu,
                15701,
            ),
            device(
                "cpu",
                0,
                "Intel(R) Xeon(R) 6975P-C",
                SpeechDeviceKind::Cpu,
                15701,
            ),
        ];
        let on_llvmpipe = report(llvmpipe.clone(), false);
        assert!(!on_llvmpipe.gpu);
        assert_eq!(on_llvmpipe.devices, llvmpipe);
    }

    // The choice "Hardware Acceleration" of the Debug page: a GPU of the
    // helper's, kept by its name.

    fn two_gpus() -> Vec<SpeechDevice> {
        vec![
            device(
                "vulkan",
                0,
                "Intel(R) UHD Graphics 770",
                SpeechDeviceKind::IntegratedGpu,
                8000,
            ),
            device(
                "vulkan",
                1,
                "NVIDIA GeForce RTX 4060 Laptop GPU",
                SpeechDeviceKind::DiscreteGpu,
                8188,
            ),
            device(
                "vulkan",
                2,
                "llvmpipe (LLVM 20.1.2, 256 bits)",
                SpeechDeviceKind::VirtualGpu,
                15701,
            ),
            device("cpu", 0, "X64 CPU", SpeechDeviceKind::Cpu, 16378),
        ]
    }

    #[test]
    fn a_chosen_gpu_is_kept_by_its_name_and_an_older_key_names_none() {
        let gpus = two_gpus();
        let key = choice_key(&gpus[1]);
        assert_eq!(
            chosen_name(&key).as_deref(),
            Some("NVIDIA GeForce RTX 4060 Laptop GPU")
        );
        // transcribe.cpp's keys, as releases up to 0.9.9 stored them.
        assert_eq!(chosen_name(r#"["vulkan","id","0000:01:00.0"]"#), None);
        assert_eq!(chosen_name(r#"["metal","name","MTL0"]"#), None);
        assert_eq!(chosen_name(""), None);
    }

    #[test]
    fn the_choice_offers_the_helpers_gpus_by_name_and_memory() {
        let gpus = two_gpus();
        let offered = accelerators(&gpus, false);
        assert_eq!(offered.transcribe, ["auto", "cpu", "gpu"]);
        let names: Vec<_> = offered
            .gpu_devices
            .iter()
            .map(|gpu| (gpu.name.as_str(), gpu.total_vram_mb))
            .collect();
        // Neither the software renderer nor the CPU is a GPU to choose.
        assert_eq!(
            names,
            [
                ("Intel(R) UHD Graphics 770", 8000),
                ("NVIDIA GeForce RTX 4060 Laptop GPU", 8188)
            ]
        );
        assert_eq!(offered.gpu_devices[1].id, choice_key(&gpus[1]));
        // A host whose GPU the app leaves alone offers the CPU only.
        let emulated = accelerators(&gpus, true);
        assert_eq!(emulated.transcribe, ["cpu"]);
        assert!(emulated.gpu_devices.is_empty());
    }

    #[test]
    fn a_load_asks_the_helper_for_the_chosen_gpu_by_its_index() {
        use TranscribeAcceleratorSetting::*;
        let gpus = two_gpus();
        let nvidia = choice_key(&gpus[1]);
        let intel = choice_key(&gpus[0]);
        let ask = |setting, stored: Option<&str>| {
            helper_device(setting, stored, false, None, || two_gpus())
        };
        assert_eq!(ask(Gpu, Some(&nvidia)), HelperDevice::Gpu(1));
        assert_eq!(ask(Gpu, Some(&intel)), HelperDevice::Gpu(0));
        assert_eq!(ask(Auto, None), HelperDevice::Auto);
        assert_eq!(ask(Cpu, None), HelperDevice::Cpu);
    }

    #[test]
    fn a_gpu_the_helper_doesnt_list_counts_as_auto() {
        use TranscribeAcceleratorSetting::*;
        let ask = |stored: &str| helper_device(Gpu, Some(stored), false, None, || two_gpus());
        assert_eq!(
            ask(r#"{"name":"AMD Radeon RX 7600"}"#),
            HelperDevice::Auto
        );
        // The software renderer is listed, but no GPU to choose.
        assert_eq!(
            ask(&choice_key(&two_gpus()[2])),
            HelperDevice::Auto
        );
        // An older key whose name was never adopted.
        assert_eq!(
            ask(r#"["vulkan","id","0000:01:00.0"]"#),
            HelperDevice::Auto
        );
        assert_eq!(
            helper_device(Gpu, None, false, None, || two_gpus()),
            HelperDevice::Auto
        );
    }

    #[test]
    fn the_devices_are_asked_for_only_when_a_gpu_is_chosen() {
        use TranscribeAcceleratorSetting::*;
        let asked = std::cell::Cell::new(0);
        let devices = || {
            asked.set(asked.get() + 1);
            two_gpus()
        };
        helper_device(Auto, Some(r#"{"name":"X"}"#), false, None, devices);
        helper_device(Cpu, Some(r#"{"name":"X"}"#), false, None, devices);
        assert_eq!(asked.get(), 0);
        helper_device(Gpu, Some(r#"{"name":"X"}"#), false, None, devices);
        assert_eq!(asked.get(), 1);
    }

    #[test]
    fn a_host_without_gpu_loads_on_the_cpu_and_a_pinned_gpu_wins_over_the_setting() {
        use TranscribeAcceleratorSetting::*;
        let nvidia = choice_key(&two_gpus()[1]);
        for setting in [Auto, Cpu, Gpu] {
            assert_eq!(
                helper_device(setting, Some(&nvidia), true, Some(0), || two_gpus()),
                HelperDevice::Cpu,
                "{setting:?}"
            );
            // `--device-index`, for one run without a window.
            assert_eq!(
                helper_device(setting, Some(&nvidia), false, Some(0), || two_gpus()),
                HelperDevice::Gpu(0),
                "{setting:?}"
            );
        }
    }

    #[test]
    fn device_index_takes_a_gpu_of_the_helpers_by_its_index() {
        let gpus = two_gpus();
        assert_eq!(
            pinned_gpu(&gpus, 1).unwrap().name,
            "NVIDIA GeForce RTX 4060 Laptop GPU"
        );
        // The software renderer and an index nobody lists are refused, each
        // with a word on --list-devices.
        for index in [2, 7] {
            let error = pinned_gpu(&gpus, index).unwrap_err();
            assert!(error.contains("--list-devices"), "{error}");
        }
    }

    fn worker_device(
        description: &str,
        device_type: transcribe_cpp::DeviceType,
        device_id: Option<&str>,
    ) -> DeviceInfo {
        DeviceInfo {
            name: "Vulkan0".to_string(),
            description: description.to_string(),
            kind: "vulkan".to_string(),
            device_type,
            device_id: device_id.map(str::to_string),
            memory_total: 8 << 30,
            index: Some(1),
            key: crate::engine_supervisor::device_key(
                "vulkan",
                device_id,
                "Vulkan0",
            ),
        }
    }

    #[test]
    fn a_gpu_chosen_before_is_adopted_by_the_name_transcribe_cpp_gave_it() {
        use transcribe_cpp::DeviceType;
        let worker = vec![
            worker_device(
                "NVIDIA GeForce RTX 4060 Laptop GPU",
                DeviceType::Gpu,
                Some("0000:01:00.0"),
            ),
            worker_device("X64 CPU", DeviceType::Cpu, None),
        ];
        let stored = r#"["vulkan","id","0000:01:00.0"]"#;
        let adopted = adopted_choice(stored, &worker).unwrap();
        assert_eq!(
            chosen_name(&adopted).as_deref(),
            Some("NVIDIA GeForce RTX 4060 Laptop GPU")
        );
        // A key the worker doesn't list now, a key of no GPU, and a choice
        // that is the helper's already are left as they are.
        assert_eq!(adopted_choice(r#"["vulkan","id","0000:02:00.0"]"#, &worker), None);
        assert_eq!(adopted_choice(&worker[1].key, &worker), None);
        assert_eq!(adopted_choice(&adopted, &worker), None);
    }

    #[cfg(unix)]
    mod with_a_process {
        use super::*;

        use std::os::unix::fs::PermissionsExt;

        fn helper(folder: &Path, script: &str) -> PathBuf {
            let path = folder.join("danywhere-live-host");
            crate::test_program::write(&path, &format!("#!/bin/sh\n{script}\n"));
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        }

        #[test]
        fn the_devices_are_read_from_the_helper_once_and_kept() {
            let folder = tempfile::tempdir().unwrap();
            let count = folder.path().join("count");
            let script = format!(
                "[ \"$1\" = --info ] || exit 9\necho x >> '{}'\necho '{MAC}'",
                count.display()
            );
            let devices = HelperDevices::new(Some(helper(folder.path(), &script)), None);
            let first = devices.get().unwrap();
            assert_eq!(first.len(), 2);
            assert_eq!(devices.get().unwrap(), first);
            assert_eq!(std::fs::read_to_string(&count).unwrap(), "x\n");
        }

        #[test]
        fn a_helper_that_fails_or_hangs_gives_an_error_and_is_asked_again() {
            let folder = tempfile::tempdir().unwrap();
            let count = folder.path().join("count");
            let script = format!("echo x >> '{}'\nexit 3", count.display());
            let failing = HelperDevices::new(Some(helper(folder.path(), &script)), None);
            assert!(failing.get().is_err());
            assert!(failing.get().is_err());
            assert_eq!(std::fs::read_to_string(&count).unwrap(), "x\nx\n");
            let other = tempfile::tempdir().unwrap();
            let hanging = HelperDevices::within(
                Some(helper(other.path(), "sleep 30")),
                None,
                Duration::from_millis(200),
            );
            let started = Instant::now();
            assert!(hanging.get().is_err());
            assert!(started.elapsed() < Duration::from_secs(10));
        }

        #[test]
        fn without_a_helper_there_are_no_devices() {
            assert!(HelperDevices::new(None, None).get().is_err());
        }
    }
}
