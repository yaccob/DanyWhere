use crate::managers::audio::AudioRecordingManager;
use crate::managers::transcription::TranscriptionManager;
use crate::shortcut;
use crate::surface::Surface;
use crate::TranscriptionCoordinator;
use log::info;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

// Re-export all utility modules for easy access
// pub use crate::audio_feedback::*;
pub use crate::clipboard::*;
// DanyWhere: only for the dictation ports' app side (`dictation_flow` and
// `dictation_start`, `app_ports.rs`), until it lives in the app layer.
pub use crate::overlay::{
    emit_recording_ready, hide_recording_overlay, show_processing_overlay, show_recording_overlay,
    show_streaming_overlay, show_transcribing_overlay,
};

/// Preserve diagnostic text in development builds, but redact it in releases.
/// Do not use for secrets such as API keys, which must always be redacted.
pub fn redact_text(text: &str) -> &str {
    if cfg!(debug_assertions) {
        text
    } else {
        "[REDACTED]"
    }
}

/// Main window's opening and minimum page size, in logical pixels.
pub const MAIN_WINDOW_SIZE: (f64, f64) = (720.0, 600.0);

/// Title bar height in logical pixels (macOS draws it inside the inner size).
/// Call on the main thread.
#[cfg(target_os = "macos")]
pub fn measure_title_bar(window: &tauri::WebviewWindow) -> f64 {
    let Ok(ptr) = window.ns_window() else {
        return 0.0;
    };
    // SAFETY: `ns_window` is the live NSWindow behind `window`, and this runs
    // on the main thread.
    let ns_window = unsafe { &*(ptr as *const objc2_app_kit::NSWindow) };
    (ns_window.frame().size.height - ns_window.contentLayoutRect().size.height).max(0.0)
}

#[cfg(any(test, all(target_os = "windows", target_arch = "x86_64")))]
const IMAGE_FILE_MACHINE_ARM64: u16 = 0xaa64;

#[cfg(any(test, all(target_os = "windows", target_arch = "x86_64")))]
fn native_machine_is_arm64(native_machine: Option<u16>) -> bool {
    native_machine == Some(IMAGE_FILE_MACHINE_ARM64)
}

/// Whether this is the x64 Windows build running under emulation on Windows ARM64.
///
/// Only that exact process/host pairing disables the transcribe.cpp GPU path.
/// Detection is deliberately fail-open: a native x64 host, an older Windows
/// version without `IsWow64Process2`, or any API error leaves existing behavior
/// unchanged.
pub fn is_windows_x64_emulated_on_arm64() -> bool {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        use std::sync::OnceLock;

        static DETECTED: OnceLock<bool> = OnceLock::new();
        *DETECTED.get_or_init(|| native_machine_is_arm64(native_windows_machine()))
    }

    #[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
    {
        false
    }
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
fn native_windows_machine() -> Option<u16> {
    use windows::core::{s, w, BOOL};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::System::Threading::GetCurrentProcess;

    type IsWow64Process2 = unsafe extern "system" fn(HANDLE, *mut u16, *mut u16) -> BOOL;

    // Resolve IsWow64Process2 dynamically so merely starting Handy never raises
    // the minimum Windows version. Windows-on-ARM versions provide this API,
    // while a missing symbol or failed query safely preserves the x64 behavior.
    unsafe {
        let kernel32 = GetModuleHandleW(w!("kernel32.dll")).ok()?;
        let address = GetProcAddress(kernel32, s!("IsWow64Process2"))?;
        // SAFETY: GetProcAddress returned the documented IsWow64Process2 symbol;
        // function pointers have the same representation on supported Windows.
        let is_wow64_process2: IsWow64Process2 = std::mem::transmute(address);
        let mut process_machine = 0u16;
        let mut native_machine = 0u16;
        is_wow64_process2(
            GetCurrentProcess(),
            &mut process_machine,
            &mut native_machine,
        )
        .as_bool()
        .then_some(native_machine)
    }
}

/// What Windows said about the integrity level of the focused window's process.
#[cfg(any(test, target_os = "windows"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ForegroundIntegrity {
    Level(u32),
    /// Windows refused the query. It does that for a process that is elevated
    /// under another account, which Handy can't send input to either.
    Denied,
    /// No focused window, or the query failed for another reason.
    Unknown,
}

/// Fail-open: when either level is unknown, Handy pastes as usual.
#[cfg(any(test, target_os = "windows"))]
fn integrity_blocks_input(foreground: ForegroundIntegrity, ours: Option<u32>) -> bool {
    match foreground {
        ForegroundIntegrity::Level(theirs) => ours.is_some_and(|ours| theirs > ours),
        ForegroundIntegrity::Denied => true,
        ForegroundIntegrity::Unknown => false,
    }
}

/// Whether the focused window drops the keystrokes Handy sends it.
///
/// Windows blocks input sent to a process at a higher integrity level, such as
/// an app started with "Run as administrator", and `SendInput` isn't documented
/// to report it. Always `false` on other platforms. See issue #434.
pub fn foreground_window_is_elevated() -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::System::Threading::GetCurrentProcess;

        // SAFETY: the pseudo-handle from GetCurrentProcess is always valid and
        // needs no closing.
        let ours = unsafe { process_integrity_level(GetCurrentProcess()) }.ok();
        let foreground = foreground_integrity();
        log::debug!("Integrity levels: foreground {foreground:?}, Handy {ours:?}");
        integrity_blocks_input(foreground, ours)
    }

    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

#[cfg(target_os = "windows")]
fn foreground_integrity() -> ForegroundIntegrity {
    use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    // SAFETY: every handle is checked before use, and the process handle is
    // closed before returning.
    let level = unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return ForegroundIntegrity::Unknown;
        }
        let mut process_id = 0u32;
        if GetWindowThreadProcessId(window, Some(&mut process_id)) == 0 {
            return ForegroundIntegrity::Unknown;
        }
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id).and_then(|process| {
            let level = process_integrity_level(process);
            let _ = CloseHandle(process);
            level
        })
    };

    match level {
        Ok(level) => ForegroundIntegrity::Level(level),
        Err(e) if e.code() == E_ACCESSDENIED => ForegroundIntegrity::Denied,
        Err(e) => {
            log::debug!("Couldn't read the focused window's integrity level: {e}");
            ForegroundIntegrity::Unknown
        }
    }
}

/// The integrity level of `process`, e.g. `0x2000` for a normal app and
/// `0x3000` for one run as administrator.
///
/// # Safety
/// `process` must be a valid handle with `PROCESS_QUERY_LIMITED_INFORMATION`.
#[cfg(target_os = "windows")]
unsafe fn process_integrity_level(
    process: windows::Win32::Foundation::HANDLE,
) -> windows::core::Result<u32> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel,
        TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::OpenProcessToken;

    let mut token = HANDLE::default();
    OpenProcessToken(process, TOKEN_QUERY, &mut token)?;

    // A TOKEN_MANDATORY_LABEL followed by the SID it points to; a SID is at
    // most 68 bytes. u64 elements keep the buffer aligned for the struct.
    let mut buffer = [0u64; 16];
    let mut written = 0u32;
    let queried = GetTokenInformation(
        token,
        TokenIntegrityLevel,
        Some(buffer.as_mut_ptr().cast()),
        std::mem::size_of_val(&buffer) as u32,
        &mut written,
    );
    let _ = CloseHandle(token);
    queried?;

    // The level is the SID's last sub-authority.
    let sid = (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
    let count = u32::from(*GetSidSubAuthorityCount(sid));
    Ok(*GetSidSubAuthority(sid, count.saturating_sub(1)))
}

/// Centralized cancellation function that can be called from anywhere in the app.
/// Handles cancelling both recording and transcription operations and updates UI state.
pub fn cancel_current_operation(app: &AppHandle) {
    cancel_operation(app, true);
}

/// DanyWhere: drops the running recording as a cancel does, for the
/// transcription coordinator itself (a hold shortcut alone released before
/// the hold threshold, `start_keys`): it already went idle, so it is not
/// told again.
pub fn discard_current_recording(app: &AppHandle) {
    cancel_operation(app, false);
}

/// The cancel; `notify_coordinator` tells the transcription coordinator.
fn cancel_operation(app: &AppHandle, notify_coordinator: bool) {
    info!("Initiating operation cancellation...");

    // Unregister the cancel shortcut asynchronously
    shortcut::unregister_cancel_shortcut(app);

    // Cancel any ongoing recording
    let audio_manager = app.state::<Arc<AudioRecordingManager>>();
    let recording_was_active = audio_manager.is_recording();
    // DanyWhere: whether a dictation was running at all (the tray records
    // every start, finish and cancel), for the cancel sound below.
    let dictation_was_running = recording_was_active || app.dictation_in_progress();
    audio_manager.cancel_recording();
    // DanyWhere: a spoken instruction the recording went on to goes with it
    // (`dictation_flow::instruction`), its text's transcription too.
    crate::dictation_flow::instruction::discard_pending();

    // DanyWhere: a cancel the user asked for sounds, the lowest of the
    // sounds (user, 2026-11-27): after the output muted while recording is
    // back, as the stop sound, and with the dictation's profile's sounds,
    // before its profile ends below. A hold shortcut released too early
    // (`discard_current_recording`) is no cancel and stays silent.
    if dictation_was_running {
        audio_manager.remove_mute();
        if notify_coordinator {
            info!("Cancelled; playing the cancel sound.");
            crate::audio_feedback::play_feedback_sound(
                app,
                &app.state::<crate::app_profiles::CurrentDictation>()
                    .settings(&crate::settings::get_settings(app)),
                crate::audio_feedback::SoundType::Cancel,
            );
        }
    }

    // Abandon any live streaming transcription, and stop a transcription
    // already in progress
    let tm = app.state::<Arc<TranscriptionManager>>();
    tm.cancel_stream();
    tm.cancel_transcription();

    // DanyWhere: the dictation's own profile ends with it.
    app.state::<crate::app_profiles::CurrentDictation>().end();

    // Update tray icon and hide overlay
    app.set_tray_state(crate::tray_state::TrayIconState::Idle);
    app.hide_overlay();

    // Unload model if immediate unload is enabled. Done before notifying the
    // coordinator, so a recording started next always loads afresh; it
    // doesn't wait for the cancelled work, so it never blocks this thread.
    tm.maybe_unload_immediately("cancellation");

    // Notify coordinator so it can keep lifecycle state coherent.
    if let (true, Some(coordinator)) = (
        notify_coordinator,
        app.try_state::<TranscriptionCoordinator>(),
    ) {
        coordinator.notify_cancel(recording_was_active);
    }

    info!("Operation cancellation completed - returned to idle state");
}

/// Check if using the Wayland display server protocol
#[cfg(target_os = "linux")]
pub fn is_wayland() -> bool {
    std::env::var("WAYLAND_DISPLAY").is_ok()
        || std::env::var("XDG_SESSION_TYPE")
            .map(|v| v.to_lowercase() == "wayland")
            .unwrap_or(false)
}

/// Check if running on KDE Plasma desktop environment
#[cfg(target_os = "linux")]
pub fn is_kde_plasma() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP")
        .map(|v| v.to_uppercase().contains("KDE"))
        .unwrap_or(false)
        || std::env::var("KDE_SESSION_VERSION").is_ok()
}

/// Check if running on KDE Plasma with Wayland
#[cfg(target_os = "linux")]
pub fn is_kde_wayland() -> bool {
    is_wayland() && is_kde_plasma()
}

/// Check if running on GNOME desktop environment
#[cfg(target_os = "linux")]
pub fn is_gnome() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP")
        .map(|v| v.to_uppercase().contains("GNOME"))
        .unwrap_or(false)
}

/// Check if running on GNOME with Wayland
#[cfg(target_os = "linux")]
pub fn is_gnome_wayland() -> bool {
    is_wayland() && is_gnome()
}

/// DanyWhere: its environment variables start with `DANYWHERE_`. Up to 0.6.2
/// they started with `HANDY_`, the names DanyWhere inherited from Handy. The
/// old name still counts when the new one isn't set, so launchers, desktop
/// entries and scripts written for an older DanyWhere keep working.
pub const ENV_PREFIX: &str = "DANYWHERE_";
/// The prefix up to 0.6.2 (see [`ENV_PREFIX`]).
const LEGACY_ENV_PREFIX: &str = "HANDY_";

/// The name DanyWhere's variable `name` (`DANYWHERE_…`) had up to 0.6.2;
/// `None` for a name without [`ENV_PREFIX`].
pub fn legacy_env_name(name: &str) -> Option<String> {
    name.strip_prefix(ENV_PREFIX)
        .map(|rest| format!("{LEGACY_ENV_PREFIX}{rest}"))
}

/// `name`'s value as `lookup` finds it, else the value of its old name.
fn env_var_os_with(
    name: &str,
    lookup: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<std::ffi::OsString> {
    lookup(name).or_else(|| legacy_env_name(name).and_then(|old| lookup(&old)))
}

/// The value of DanyWhere's variable `name` (`DANYWHERE_…`), or of its old
/// `HANDY_…` name when `name` isn't set. A set `name` wins even when empty.
pub fn env_var_os(name: &str) -> Option<std::ffi::OsString> {
    env_var_os_with(name, |n| std::env::var_os(n))
}

/// [`env_var_os`] as a string; `None` too when the value isn't Unicode.
pub fn env_var(name: &str) -> Option<String> {
    env_var_os(name).and_then(|value| value.into_string().ok())
}

/// Whether `value` is a truthy flag (e.g. "1", "true", "yes", "on").
/// "0", "false", "no", "off" and the empty string are falsy
/// (case-insensitive), and so is no value.
fn flag_value_enabled(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "" | "0" | "false" | "no" | "off"
        )
    })
}

/// Returns true when DanyWhere's variable `name` (`DANYWHERE_…`, or its old
/// `HANDY_…` name, see [`env_var_os`]) is set to a truthy value (e.g. "1",
/// "true", "yes", "on"). "0", "false", "no", "off" and empty string are
/// treated as falsy (case-insensitive). Returns false when it is not set.
pub fn env_flag_enabled(name: &str) -> bool {
    flag_value_enabled(env_var(name).as_deref())
}

#[cfg(target_os = "linux")]
static GAMESCOPE_WSI_DISABLED_BY_HANDY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Only set `DISABLE_GAMESCOPE_WSI` when the user hasn't set it (even to empty).
#[cfg(target_os = "linux")]
fn should_disable_gamescope_wsi(existing: Option<&std::ffi::OsStr>) -> bool {
    existing.is_none()
}

/// Disable the Gamescope WSI layer, which aborts during Vulkan device creation
/// on SteamOS (#2264). Handy only uses Vulkan for compute, so it isn't needed.
#[cfg(target_os = "linux")]
pub fn disable_gamescope_wsi_layer() {
    let existing = std::env::var_os("DISABLE_GAMESCOPE_WSI");
    if should_disable_gamescope_wsi(existing.as_deref()) {
        std::env::set_var("DISABLE_GAMESCOPE_WSI", "1");
        GAMESCOPE_WSI_DISABLED_BY_HANDY.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// True when [`disable_gamescope_wsi_layer`] set the variable itself.
#[cfg(target_os = "linux")]
pub fn gamescope_wsi_disabled_by_handy() -> bool {
    GAMESCOPE_WSI_DISABLED_BY_HANDY.load(std::sync::atomic::Ordering::Relaxed)
}

/// The `GDK_BACKEND` value requested through `DANYWHERE_GDK_BACKEND`, if any.
/// Empty or whitespace-only values count as unset.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn requested_gdk_backend(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

/// What DanyWhere puts into `GDK_BACKEND` before GTK starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
enum GdkBackendOverride<'a> {
    /// The user's `DANYWHERE_GDK_BACKEND` (or its old name).
    Requested(&'a str),
    /// Native Wayland with X11 as fallback, for the AppImage on a Wayland
    /// session.
    AppImageOnWayland,
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl<'a> GdkBackendOverride<'a> {
    /// The value for `GDK_BACKEND`.
    fn value(self) -> &'a str {
        match self {
            GdkBackendOverride::Requested(backend) => backend,
            // GTK tries the backends in order, so X11 stays the fallback.
            GdkBackendOverride::AppImageOnWayland => "wayland,x11",
        }
    }
}

/// The `GDK_BACKEND` value to set before GTK starts, if any.
///
/// Inputs are the environment as DanyWhere finds it: `DANYWHERE_GDK_BACKEND`,
/// `GDK_BACKEND`, whether it runs from the AppImage (`APPIMAGE` or `APPDIR`
/// set) and `WAYLAND_DISPLAY`.
///
/// `DANYWHERE_GDK_BACKEND` always wins. Without it, the AppImage on a Wayland
/// session replaces the `x11` its GTK hook forces with native Wayland:
/// under Xwayland GTK only learns an integer scale from the X11 side, so the
/// window misses the compositor's (fractional) scaling and comes out too
/// small or blurry (yaccob/DanyWhere#1). The deb and rpm have no such hook
/// and already run on Wayland there.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn gdk_backend_override<'a>(
    handy_gdk_backend: Option<&'a str>,
    gdk_backend: Option<&str>,
    in_appimage: bool,
    wayland_display: Option<&str>,
) -> Option<GdkBackendOverride<'a>> {
    if let Some(backend) = requested_gdk_backend(handy_gdk_backend) {
        return Some(GdkBackendOverride::Requested(backend));
    }
    let hook_forced_x11 = in_appimage && gdk_backend.map(str::trim) == Some("x11");
    let wayland_session = wayland_display.is_some_and(|d| !d.trim().is_empty());
    (hook_forced_x11 && wayland_session).then_some(GdkBackendOverride::AppImageOnWayland)
}

// This and the two functions below compile everywhere, so builds on other
// platforms check them too; only Linux calls them.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
static GDK_BACKEND_SET_BY: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// Set `GDK_BACKEND` from `DANYWHERE_GDK_BACKEND`, or to native Wayland for the
/// AppImage on a Wayland session (see [`gdk_backend_override`]).
///
/// The AppImage's `apprun-hooks/linuxdeploy-plugin-gtk.sh` unconditionally
/// runs `export GDK_BACKEND=x11` (a workaround for tauri-apps/tauri#8541) after
/// the user's environment, so `GDK_BACKEND=wayland ./Handy.AppImage` never
/// reaches Handy. The hook cannot overwrite a variable it does not know about,
/// so `DANYWHERE_GDK_BACKEND=x11 ./DanyWhere.AppImage` keeps X11 and
/// `DANYWHERE_GDK_BACKEND=wayland` forces Wayland (cjpais/Handy#1729, #2034;
/// Handy's `HANDY_GDK_BACKEND`, which still counts, see [`env_var_os`]).
/// Must run before GTK initializes.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn apply_handy_gdk_backend() {
    let env = |name: &str| std::env::var(name).ok();
    let in_appimage = ["APPIMAGE", "APPDIR"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()));
    let requested = env_var("DANYWHERE_GDK_BACKEND");
    let current = env("GDK_BACKEND");
    let wayland_display = env("WAYLAND_DISPLAY");
    if let Some(choice) = gdk_backend_override(
        requested.as_deref(),
        current.as_deref(),
        in_appimage,
        wayland_display.as_deref(),
    ) {
        std::env::set_var("GDK_BACKEND", choice.value());
        let _ = GDK_BACKEND_SET_BY.set(match choice {
            GdkBackendOverride::Requested(_) => "DANYWHERE_GDK_BACKEND",
            GdkBackendOverride::AppImageOnWayland => "AppImage on Wayland",
        });
    }
}

/// What made [`apply_handy_gdk_backend`] set `GDK_BACKEND`, for the log.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn gdk_backend_set_by() -> &'static str {
    GDK_BACKEND_SET_BY.get().copied().unwrap_or("nothing")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_integrity_level_blocks_input() {
        const MEDIUM: u32 = 0x2000;
        const HIGH: u32 = 0x3000;
        use ForegroundIntegrity::*;

        assert!(integrity_blocks_input(Level(HIGH), Some(MEDIUM)));
        assert!(!integrity_blocks_input(Level(MEDIUM), Some(MEDIUM)));
        // Handy itself running as administrator can paste anywhere.
        assert!(!integrity_blocks_input(Level(HIGH), Some(HIGH)));
        assert!(!integrity_blocks_input(Level(MEDIUM), Some(HIGH)));
        assert!(integrity_blocks_input(Denied, Some(MEDIUM)));
        assert!(!integrity_blocks_input(Unknown, Some(MEDIUM)));
        assert!(!integrity_blocks_input(Level(HIGH), None));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gamescope_wsi_is_disabled_only_when_the_user_set_nothing() {
        use std::ffi::OsStr;
        assert!(should_disable_gamescope_wsi(None));
        assert!(!should_disable_gamescope_wsi(Some(OsStr::new("1"))));
        assert!(!should_disable_gamescope_wsi(Some(OsStr::new("0"))));
        assert!(!should_disable_gamescope_wsi(Some(OsStr::new(""))));
    }

    #[test]
    fn requested_gdk_backend_ignores_unset_and_blank() {
        assert_eq!(requested_gdk_backend(None), None);
        assert_eq!(requested_gdk_backend(Some("")), None);
        assert_eq!(requested_gdk_backend(Some("  ")), None);
    }

    #[test]
    fn requested_gdk_backend_keeps_the_value() {
        assert_eq!(requested_gdk_backend(Some("wayland")), Some("wayland"));
        assert_eq!(requested_gdk_backend(Some(" x11 ")), Some("x11"));
        assert_eq!(
            requested_gdk_backend(Some("wayland,x11")),
            Some("wayland,x11")
        );
    }

    // The AppImage's GTK hook always exports GDK_BACKEND=x11; under Xwayland
    // the window then misses the compositor's scaling (yaccob/DanyWhere#1).
    const HOOK_X11: Option<&str> = Some("x11");
    const WAYLAND: Option<&str> = Some("wayland-0");

    #[test]
    fn appimage_on_wayland_gets_native_wayland_with_x11_fallback() {
        let choice = gdk_backend_override(None, HOOK_X11, true, WAYLAND);
        assert_eq!(choice, Some(GdkBackendOverride::AppImageOnWayland));
        assert_eq!(choice.map(|c| c.value()), Some("wayland,x11"));
    }

    #[test]
    fn blank_handy_gdk_backend_leaves_the_appimage_rule_in_charge() {
        assert_eq!(
            gdk_backend_override(Some("  "), HOOK_X11, true, WAYLAND),
            Some(GdkBackendOverride::AppImageOnWayland)
        );
    }

    #[test]
    fn handy_gdk_backend_wins_over_the_appimage_rule() {
        assert_eq!(
            gdk_backend_override(Some("x11"), HOOK_X11, true, WAYLAND),
            Some(GdkBackendOverride::Requested("x11"))
        );
        assert_eq!(
            gdk_backend_override(Some(" wayland "), None, false, None),
            Some(GdkBackendOverride::Requested("wayland"))
        );
    }

    #[test]
    fn appimage_rule_needs_a_wayland_session() {
        assert_eq!(gdk_backend_override(None, HOOK_X11, true, None), None);
        assert_eq!(gdk_backend_override(None, HOOK_X11, true, Some("")), None);
    }

    #[test]
    fn appimage_rule_only_replaces_the_hooks_x11() {
        // Nothing forced, or a future hook that keeps the user's value.
        assert_eq!(gdk_backend_override(None, None, true, WAYLAND), None);
        assert_eq!(
            gdk_backend_override(None, Some("wayland"), true, WAYLAND),
            None
        );
    }

    #[test]
    fn deb_and_rpm_keep_the_users_gdk_backend() {
        // Without the AppImage, GDK_BACKEND=x11 is the user's own choice.
        assert_eq!(gdk_backend_override(None, HOOK_X11, false, WAYLAND), None);
        assert_eq!(gdk_backend_override(None, None, false, WAYLAND), None);
    }

    #[test]
    fn arm64_native_machine_is_the_only_match() {
        assert!(native_machine_is_arm64(Some(IMAGE_FILE_MACHINE_ARM64)));
        assert!(!native_machine_is_arm64(Some(0x8664))); // AMD64
        assert!(!native_machine_is_arm64(Some(0x014c))); // I386
        assert!(!native_machine_is_arm64(None)); // API unavailable or failed
    }

    #[test]
    fn env_flag_enabled_true_for_truthy_values() {
        for value in ["1", "true", "TRUE", "yes", "on", " 1 "] {
            std::env::set_var("DANYWHERE_TEST_FLAG_TRUTHY", value);
            assert!(env_flag_enabled("DANYWHERE_TEST_FLAG_TRUTHY"), "{value:?}");
        }
        std::env::remove_var("DANYWHERE_TEST_FLAG_TRUTHY");
    }

    #[test]
    fn env_flag_enabled_false_for_falsy_or_unset() {
        assert!(!env_flag_enabled("DANYWHERE_TEST_FLAG_UNSET"));

        for value in ["0", "false", "FALSE", "no", "off", ""] {
            std::env::set_var("DANYWHERE_TEST_FLAG_FALSY", value);
            assert!(!env_flag_enabled("DANYWHERE_TEST_FLAG_FALSY"), "{value:?}");
        }
        std::env::remove_var("DANYWHERE_TEST_FLAG_FALSY");
    }

    // DanyWhere: `DANYWHERE_*`, with the old `HANDY_*` names as fallback.
    #[test]
    fn a_variables_old_name_is_its_handy_name() {
        assert_eq!(
            legacy_env_name("DANYWHERE_GDK_BACKEND").as_deref(),
            Some("HANDY_GDK_BACKEND")
        );
        assert_eq!(
            legacy_env_name("DANYWHERE_DISABLE_UPDATER").as_deref(),
            Some("HANDY_DISABLE_UPDATER")
        );
        // Names that aren't DanyWhere's have no old name.
        assert_eq!(legacy_env_name("GDK_BACKEND"), None);
        assert_eq!(legacy_env_name("HANDY_GDK_BACKEND"), None);
    }

    fn lookup_in<'a>(
        vars: &'a [(&'a str, &'a str)],
    ) -> impl Fn(&str) -> Option<std::ffi::OsString> + 'a {
        move |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| std::ffi::OsString::from(value))
        }
    }

    #[test]
    fn the_new_name_wins_over_the_old_one() {
        let vars = [
            ("DANYWHERE_GDK_BACKEND", "wayland"),
            ("HANDY_GDK_BACKEND", "x11"),
        ];
        assert_eq!(
            env_var_os_with("DANYWHERE_GDK_BACKEND", lookup_in(&vars)),
            Some("wayland".into())
        );
    }

    #[test]
    fn the_old_name_counts_when_the_new_one_is_not_set() {
        let vars = [("HANDY_GDK_BACKEND", "x11")];
        assert_eq!(
            env_var_os_with("DANYWHERE_GDK_BACKEND", lookup_in(&vars)),
            Some("x11".into())
        );
    }

    #[test]
    fn a_new_name_set_to_nothing_still_wins() {
        let vars = [("DANYWHERE_GDK_BACKEND", ""), ("HANDY_GDK_BACKEND", "x11")];
        assert_eq!(
            env_var_os_with("DANYWHERE_GDK_BACKEND", lookup_in(&vars)),
            Some("".into())
        );
    }

    #[test]
    fn neither_name_set_is_none() {
        let vars = [("GDK_BACKEND", "x11")];
        assert_eq!(
            env_var_os_with("DANYWHERE_GDK_BACKEND", lookup_in(&vars)),
            None
        );
    }

    #[test]
    fn a_flag_set_by_its_old_name_counts_and_the_new_name_overrides_it() {
        let new = "DANYWHERE_TEST_FLAG_LEGACY";
        let old = "HANDY_TEST_FLAG_LEGACY";
        std::env::remove_var(new);
        std::env::set_var(old, "1");
        assert!(env_flag_enabled(new));
        std::env::set_var(new, "0");
        assert!(!env_flag_enabled(new));
        std::env::remove_var(new);
        std::env::remove_var(old);
    }

    /// Every place that reads or sets one of DanyWhere's variables uses its
    /// `DANYWHERE_*` name and goes through [`env_var_os`] (or build.rs's own
    /// fallback); a read of a `HANDY_*` name would skip the new name.
    #[test]
    fn no_code_reads_a_variable_by_its_old_name() {
        // A variable's old name passed to a reader or setter, named in a
        // `rerun-if-env-changed`, or kept in a constant (`LEGACY_ENV_PREFIX`
        // itself, "HANDY_" alone, is no name).
        let direct_use = regex::Regex::new(concat!(
            r#"\b(var|var_os|env|env_flag_enabled|env_path|set_var|remove_var)\("HANDY_[A-Z0-9]"#,
            r#"|env-changed=HANDY_[A-Z0-9]"#,
            r#"|: &str = "HANDY_[A-Z0-9]"#,
        ))
        .unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = vec![root.join("build.rs")];
        let mut dirs = vec![root.join("src")];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    files.push(path);
                }
            }
        }
        let mut found = Vec::new();
        for file in &files {
            let text = std::fs::read_to_string(file).unwrap();
            for (number, line) in text.lines().enumerate() {
                if direct_use.is_match(line) {
                    found.push(format!(
                        "{}:{}: {}",
                        file.strip_prefix(root).unwrap().display(),
                        number + 1,
                        line.trim()
                    ));
                }
            }
        }
        assert!(
            found.is_empty(),
            "{} uses of an old HANDY_* name:\n{}",
            found.len(),
            found.join("\n")
        );
    }
}
