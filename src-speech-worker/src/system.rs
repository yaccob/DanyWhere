//! What the worker asks of the computer it runs on. The one module with
//! code per system.

/// The GPU provider of this system: Metal on macOS, Vulkan elsewhere, as in
/// the helpers `danywhere-live-host` and `danywhere-llm-host`.
pub fn gpu_provider() -> &'static str {
    if cfg!(target_os = "macos") {
        "metal"
    } else {
        "vulkan"
    }
}

/// The system as .NET names it, which the helper tells in `hello`:
/// `osx-arm64`, `linux-x64`, `win-x64`, …
pub fn runtime() -> String {
    runtime_of(std::env::consts::OS, std::env::consts::ARCH)
}

fn runtime_of(os: &str, arch: &str) -> String {
    let os = match os {
        "macos" => "osx",
        "windows" => "win",
        other => other,
    };
    let arch = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    format!("{os}-{arch}")
}

/// The process's memory footprint in MB as Activity Monitor counts it; -1
/// where it can't be read (only macOS tells it this way).
pub fn footprint_mb() -> f64 {
    footprint::megabytes()
}

#[cfg(target_os = "macos")]
mod footprint {
    use std::ffi::c_void;

    extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut c_void) -> i32;
    }

    /// `rusage_info_v4`.
    const FLAVOR: i32 = 4;

    pub fn megabytes() -> f64 {
        // 512 bytes, aligned for the 64-bit fields: more than
        // `rusage_info_v4` takes.
        let mut usage = [0u64; 64];
        // SAFETY: the buffer is larger than the structure the flavor names,
        // and the system writes nothing beyond that structure.
        let status = unsafe {
            proc_pid_rusage(std::process::id() as i32, FLAVOR, usage.as_mut_ptr().cast())
        };
        if status != 0 {
            return -1.0;
        }
        // A 16-byte uuid, then 64-bit fields; `ri_phys_footprint` is field 7.
        let bytes = usage[2 + 7];
        (bytes as f64 / 1_048_576.0 * 10.0).round() / 10.0
    }
}

#[cfg(not(target_os = "macos"))]
mod footprint {
    pub fn megabytes() -> f64 {
        -1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_is_named_as_dotnet_names_it() {
        assert_eq!(runtime_of("macos", "aarch64"), "osx-arm64");
        assert_eq!(runtime_of("linux", "x86_64"), "linux-x64");
        assert_eq!(runtime_of("linux", "aarch64"), "linux-arm64");
        assert_eq!(runtime_of("windows", "x86_64"), "win-x64");
        assert_eq!(runtime_of("windows", "aarch64"), "win-arm64");
    }

    #[test]
    fn the_footprint_is_megabytes_on_macos_and_unknown_elsewhere() {
        let megabytes = footprint_mb();
        if cfg!(target_os = "macos") {
            // A test process holds more than a megabyte and far less than
            // a hundred gigabytes.
            assert!(megabytes > 1.0 && megabytes < 100_000.0, "{megabytes}");
        } else {
            assert_eq!(megabytes, -1.0);
        }
    }

    #[test]
    fn the_gpu_provider_is_metal_on_macos_and_vulkan_elsewhere() {
        let expected = if cfg!(target_os = "macos") {
            "metal"
        } else {
            "vulkan"
        };
        assert_eq!(gpu_provider(), expected);
    }
}
