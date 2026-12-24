//! DanyWhere: the compute devices the speech helper sees.
//!
//! The helper `danywhere-live-host --info` lists the devices of each of its
//! providers (Metal on macOS, Vulkan elsewhere, and the CPU), one object per
//! device under `devices` ([`devices_of_info`]). This is what the app knows
//! of this computer's GPUs: whether it has one that
//! computes speech (the machine's tier, which the models' recommendations
//! and the onboarding's first choice follow), the log's line at the start
//! and `--list-devices`. The list is read once and kept ([`HelperDevices`]).
//!
//! What counts as a GPU is what the helper's own "auto" tries
//! (`src-live-host/DeviceChoice.cs`): a discrete or an integrated GPU. A
//! virtual one, such as Mesa's llvmpipe on a system without a graphics
//! driver, computes on the CPU and is no GPU.
//!
//! Which provider a load asks the helper for follows the application's
//! setting `transcribe_accelerator` ([`helper_on_cpu`]): "CPU" asks for the
//! CPU, "Auto" leaves the choice to the helper. A particular card can't be
//! chosen (the user's 358 b).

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

/// Whether one of `devices` is a GPU that computes speech.
pub fn has_gpu(devices: &[SpeechDevice]) -> bool {
    devices.iter().any(SpeechDevice::is_gpu)
}

/// The report of `devices` for the frontend.
pub fn report(devices: Vec<SpeechDevice>, gpu_disabled: bool) -> SpeechDevices {
    let gpu = !gpu_disabled && has_gpu(&devices);
    SpeechDevices { devices, gpu }
}

/// Whether a load asks the helper for the CPU: with the setting "CPU", and
/// on a host whose GPU the app doesn't use. "Auto" leaves the device to the
/// helper.
pub fn helper_on_cpu(setting: TranscribeAcceleratorSetting, gpu_disabled: bool) -> bool {
    gpu_disabled || setting == TranscribeAcceleratorSetting::Cpu
}

/// What "Hardware Acceleration" offers on this host: "Auto" and "CPU", and
/// only "CPU" where the app leaves the GPU alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct AvailableAccelerators {
    pub transcribe: Vec<String>,
}

/// [`AvailableAccelerators`] of a host whose GPU the app does or doesn't use
/// (`gpu_disabled`, [`gpu_disabled_for_host`]).
pub fn available_accelerators(gpu_disabled: bool) -> AvailableAccelerators {
    let offered: &[&str] = if gpu_disabled {
        &["cpu"]
    } else {
        &["auto", "cpu"]
    };
    AvailableAccelerators {
        transcribe: offered.iter().map(|name| name.to_string()).collect(),
    }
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

    /// The devices as `devices`, read already: for a test of what follows
    /// from them.
    pub fn of(devices: Vec<SpeechDevice>) -> Self {
        Self {
            read: Mutex::new(Some(devices)),
            ..Self::new(None, None)
        }
    }

    /// The devices if they were read before. Never waits, not for a read
    /// under way either.
    pub fn known(&self) -> Option<Vec<SpeechDevice>> {
        self.read.try_lock().ok()?.clone()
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

    /// The Debug page's row offers "Auto" and "CPU", and only "CPU" where
    /// the GPU can't be used.
    #[test]
    fn the_page_offers_auto_and_cpu_only() {
        assert_eq!(available_accelerators(false).transcribe, ["auto", "cpu"]);
        assert_eq!(available_accelerators(true).transcribe, ["cpu"]);
    }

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

    #[test]
    fn only_the_setting_cpu_or_a_host_without_gpu_sends_a_load_to_the_cpu() {
        use TranscribeAcceleratorSetting::*;
        assert!(!helper_on_cpu(Auto, false));
        assert!(helper_on_cpu(Cpu, false));
        for setting in [Auto, Cpu] {
            assert!(helper_on_cpu(setting, true), "{setting:?}");
        }
    }

    #[cfg(unix)]
    mod with_a_process {
        use super::*;

        use std::os::unix::fs::PermissionsExt;

        fn helper(folder: &Path, script: &str) -> PathBuf {
            let path = folder.join("danywhere-live-host");
            danywhere_core::test_program::write(&path, &format!("#!/bin/sh\n{script}\n"));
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
            assert_eq!(devices.known(), None, "nobody read them yet");
            let first = devices.get().unwrap();
            assert_eq!(first.len(), 2);
            assert_eq!(devices.known(), Some(first.clone()));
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
                Some(helper(other.path(), "sleep 60")),
                None,
                Duration::from_millis(200),
            );
            let started = Instant::now();
            assert!(hanging.get().is_err());
            assert!(started.elapsed() < Duration::from_secs(30));
        }

        #[test]
        fn without_a_helper_there_are_no_devices() {
            assert!(HelperDevices::new(None, None).get().is_err());
        }
    }
}
