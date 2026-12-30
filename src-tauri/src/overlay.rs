use crate::app_events::overlay::{
    HideOverlay, MicLevel, OverlayDictationContext, OverlayDictationInstruction,
    OverlayDictationProfile, OverlayNotice, OverlayReady, ProfileSwitchShown, RecordingReady,
    ShowOverlay,
};
use danywhere_core::app_profiles::OverlayProfile;
use danywhere_core::dictation_state::notice_return::{
    AfterNotice, NoticeEnd, NoticeTicket, OverlayLook, OverlayNow, RecordingLook,
};
use danywhere_core::key_lock::KeyLockHint;
use danywhere_core::notices::Notice;
use danywhere_core::settings::{OverlayPosition, OverlayStyle};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};
#[cfg(target_os = "windows")]
use tauri::{PhysicalPosition, PhysicalSize};
use tauri_specta::Event;

#[cfg(not(target_os = "macos"))]
use log::debug;

#[cfg(not(target_os = "macos"))]
use tauri::WebviewWindowBuilder;

#[cfg(target_os = "macos")]
use tauri::WebviewUrl;

#[cfg(target_os = "macos")]
use tauri_nspanel::{tauri_panel, CollectionBehavior, PanelBuilder, PanelLevel, StyleMask};

#[cfg(target_os = "linux")]
use danywhere_platform::utils;

#[cfg(target_os = "linux")]
use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

#[cfg(target_os = "macos")]
tauri_panel! {
    panel!(RecordingOverlayPanel {
        config: {
            can_become_key_window: false,
            is_floating_panel: true
        }
    })
}

// Native overlay window sizes (logical points). One window is reused for every
// state and resized in `show_overlay_state`; each size need only be at least as
// large as the card it hosts (the `--ov-*` vars in RecordingOverlay.css). The
// card is CSS-anchored flush to the screen edge, so window height doesn't move
// where the card sits — only OVERLAY_TOP_OFFSET / OVERLAY_BOTTOM_OFFSET do. Keep
// these in sync with the CSS card geometry.
//
// On Windows these sizes are additionally multiplied by the accessibility text
// scale (see windows_text_scale_factor), which WebView2 applies as a zoom.
//
// Compact overlay (Minimal / transcribing / processing): the 40h pill animates
// width from 172 (--ov-rest-w) to 216 (--ov-work-w) and expands from center, so
// the window must fit the widest state plus a little slack. DanyWhere: from two
// profiles on, the pill also names the dictation's profile and grows with it
// (src/lib/overlayProfile.ts); 320 lets the working pill keep a 90px name next
// to "Transcribing...". Handy's 266 left 215px for a notice title, the limit
// AGENTS.md still names.
const OVERLAY_WIDTH: f64 = 320.0;
const OVERLAY_HEIGHT: f64 = 50.0;

// Actual is 394x118, just a little extra
const OVERLAY_STREAM_WIDTH: f64 = 400.0;
/// Wide enough for the "on the clipboard" notice text.
const OVERLAY_NOTICE_WIDTH: f64 = 340.0;
const OVERLAY_STREAM_HEIGHT: f64 = 120.0;
/// DanyWhere: room for what a recording says under its row while another app
/// holds the keys (`.slock`, two texts of up to two lines each); the card is
/// as wide as the open Live panel then.
const OVERLAY_KEY_LOCK_HEIGHT: f64 = 80.0;

mod follow;
pub mod lent;
pub mod needed;
mod owner;
pub mod preview_hint;
mod screen;
pub use follow::at_the_end;
use owner::{overlay_now_of, owns_overlay};
use screen::{overlay_monitor, screen_of};

const NOTICE_STATE: &str = "notice";
/// DanyWhere: what a press that came to nothing says (`key_hints`).
const KEY_HINT_STATE: &str = "key_hint";
/// Room for its sentence on up to two lines of a pill as wide as the open
/// Live panel (`src/overlay/KeyHintPill.tsx`, `keyHintPill`); what a
/// shortcut of the collected context says shows in the same pill.
const OVERLAY_KEY_HINT_HEIGHT: f64 = 66.0;
/// DanyWhere: what a removal of pieces took, with "Undo"
/// (`src/overlay/UndoPill.tsx`), on up to three lines.
const COLLECTED_UNDO_STATE: &str = "collected_undo";
/// DanyWhere: the state the workflow is in now (`circle_sign`).
const CIRCLE_STATE: &str = "circle";
const LIVE_NOTICE_STATE: &str = "live_notice";

/// How long a notice holds before the overlay fades it.
const NOTICE_HOLD: Duration = Duration::from_secs(4);

fn is_live_state(state: &str) -> bool {
    state == "streaming" || state == LIVE_NOTICE_STATE
}

/// DanyWhere: what the overlay takes on with `state`, for what follows a
/// notice (`danywhere_core::dictation_state::notice_return`); `session` is
/// the recording session current now.
fn look_of(state: &str, session: u64) -> OverlayLook {
    match state {
        "recording" | "streaming" => OverlayLook::Recording(RecordingLook {
            session,
            live: state == "streaming",
        }),
        NOTICE_STATE | LIVE_NOTICE_STATE => OverlayLook::Notice,
        _ => OverlayLook::Other,
    }
}

/// The notice form that matches the session it replaces, so the window never
/// changes size for one. A notice with no session gets the compact form.
fn notice_state(session_is_live: bool) -> &'static str {
    if session_is_live {
        LIVE_NOTICE_STATE
    } else {
        NOTICE_STATE
    }
}

/// Overlay window size (logical) for a given UI state.
fn overlay_dimensions(state: &str) -> (f64, f64) {
    if is_live_state(state) {
        (OVERLAY_STREAM_WIDTH, OVERLAY_STREAM_HEIGHT)
    } else if matches!(
        state,
        "clipboard" | "ready" | "not_ready" | "one_profile" | "profile" | CIRCLE_STATE
    ) {
        (OVERLAY_NOTICE_WIDTH, OVERLAY_HEIGHT)
    } else if matches!(state, KEY_HINT_STATE | "collected" | COLLECTED_UNDO_STATE) {
        (OVERLAY_STREAM_WIDTH, OVERLAY_KEY_HINT_HEIGHT)
    } else {
        (OVERLAY_WIDTH, OVERLAY_HEIGHT)
    }
}

/// DanyWhere: [`overlay_dimensions`] with room for what a recording says
/// under its row, where it has such a line to show: another app holds the
/// keys, the preview's model is missing, or no key ends it
/// ([`needed::says_more`]).
fn overlay_window_size(state: &str, says_more: bool) -> (f64, f64) {
    let (width, height) = overlay_dimensions(state);
    if says_more && matches!(state, "recording" | "streaming") {
        (OVERLAY_STREAM_WIDTH, height + OVERLAY_KEY_LOCK_HEIGHT)
    } else {
        (width, height)
    }
}

static LAST_MIC_LEVEL_EMIT: AtomicU64 = AtomicU64::new(0);
const EMIT_THROTTLE_MS: u64 = 33; // ~30 FPS

#[cfg(target_os = "macos")]
const OVERLAY_TOP_OFFSET: f64 = 46.0;
#[cfg(any(target_os = "windows", target_os = "linux"))]
const OVERLAY_TOP_OFFSET: f64 = 4.0;

#[cfg(target_os = "macos")]
const OVERLAY_BOTTOM_OFFSET: f64 = 15.0;

#[cfg(any(target_os = "windows", target_os = "linux"))]
const OVERLAY_BOTTOM_OFFSET: f64 = 40.0;

/// Configures the edge and offset of a GTK layer surface. gtk-layer-shell
/// commits anchor and margin changes itself, including while the surface is
/// mapped, so changing position does not require a manual hide/show cycle.
#[cfg(target_os = "linux")]
fn configure_layer_shell_position(gtk_window: &gtk::ApplicationWindow, position: OverlayPosition) {
    let (edge, opposite_edge, margin) = match position {
        OverlayPosition::Top => (Edge::Top, Edge::Bottom, OVERLAY_TOP_OFFSET),
        OverlayPosition::Bottom => (Edge::Bottom, Edge::Top, OVERLAY_BOTTOM_OFFSET),
    };

    gtk_window.set_anchor(edge, true);
    gtk_window.set_anchor(opposite_edge, false);
    gtk_window.set_layer_shell_margin(edge, margin.round() as i32);
    gtk_window.set_layer_shell_margin(opposite_edge, 0);
}

/// Configures a GTK layer surface before it is shown.
///
/// Tauri's normal `set_size` path calls `gtk_window_resize`, but layer surfaces
/// derive their dimensions from GTK's size request. gtk-layer-shell documents
/// the `set_size_request` + `resize(1, 1)` sequence for forcing a new size.
#[cfg(target_os = "linux")]
fn configure_layer_shell_surface(
    gtk_window: &gtk::ApplicationWindow,
    position: OverlayPosition,
    width: f64,
    height: f64,
) {
    use gtk::prelude::{GtkWindowExt, WidgetExt};

    configure_layer_shell_position(gtk_window, position);

    gtk_window.set_size_request(
        width.round().max(1.0) as i32,
        height.round().max(1.0) as i32,
    );
    gtk_window.resize(1, 1);
}

/// DanyWhere: whether the overlay shows through the compositor's layer
/// shell: not when the user switched it off (`DANYWHERE_NO_GTK_LAYER_SHELL`),
/// else as `supported` says, which is asked only then. The one place that
/// decides it, for the overlay's window ([`init_gtk_layer_shell`]) and for
/// the settings' factory overlay ([`layer_shell_found`]). `supported` is
/// GTK's answer in the app and a stand-in in tests.
#[cfg(any(target_os = "linux", test))]
fn layer_shell_usable(switched_off: bool, supported: impl FnOnce() -> bool) -> bool {
    !switched_off && supported()
}

/// The user's switch that keeps the overlay off the layer shell.
#[cfg(target_os = "linux")]
fn layer_shell_switched_off() -> bool {
    danywhere_core::env_vars::env_flag_enabled("DANYWHERE_NO_GTK_LAYER_SHELL")
}

/// DanyWhere: whether the overlay will show through the layer shell, for the
/// facts the settings' defaults take from this system
/// (`settings_store::system_facts_here`). Asks GTK, so only once GTK runs
/// and on its main thread: from `setup`.
#[cfg(target_os = "linux")]
pub fn layer_shell_found() -> bool {
    layer_shell_usable(layer_shell_switched_off(), gtk_layer_shell::is_supported)
}

/// DanyWhere: whether the overlay's window is a layer surface, once
/// [`create_recording_overlay`] made it; false until then and off Linux.
pub fn layer_shell_active() -> bool {
    #[cfg(target_os = "linux")]
    {
        LAYER_SHELL_ACTIVE.load(Ordering::SeqCst)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Initializes GTK layer shell for Linux overlay window
/// Returns true if layer shell was successfully initialized, false otherwise
#[cfg(target_os = "linux")]
fn init_gtk_layer_shell(overlay_window: &tauri::webview::WebviewWindow) -> bool {
    let switched_off = layer_shell_switched_off();
    if switched_off {
        debug!("Skipping GTK layer shell init (DANYWHERE_NO_GTK_LAYER_SHELL is enabled)");
    }
    if !layer_shell_usable(switched_off, gtk_layer_shell::is_supported) {
        return false;
    }

    // Try to get the GTK window from the Tauri webview
    if let Ok(gtk_window) = overlay_window.gtk_window() {
        gtk_window.init_layer_shell();
        gtk_window.set_layer(Layer::Overlay);
        gtk_window.set_keyboard_mode(KeyboardMode::None);
        gtk_window.set_exclusive_zone(0);

        let overlay_position = crate::app_ports::dictation_state(overlay_window.app_handle())
            .overlay_look()
            .current(|| crate::settings_store::get_settings(overlay_window.app_handle()))
            .position;
        configure_layer_shell_surface(&gtk_window, overlay_position, OVERLAY_WIDTH, OVERLAY_HEIGHT);

        let initialized = gtk_window.is_layer_window();
        if !initialized {
            // DanyWhere: `layer_shell_found` told the settings otherwise.
            log::warn!(
                "The overlay's window is no layer surface although the layer shell was found; it shows as an ordinary window"
            );
        }
        LAYER_SHELL_ACTIVE.store(initialized, Ordering::SeqCst);
        return initialized;
    }
    false
}

/// Forces a window to be topmost using Win32 API (Windows only)
/// This is more reliable than Tauri's set_always_on_top which can be overridden
#[cfg(target_os = "windows")]
fn force_overlay_topmost(overlay_window: &tauri::webview::WebviewWindow) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    };

    // Clone because run_on_main_thread takes 'static
    let overlay_clone = overlay_window.clone();

    // Make sure the Win32 call happens on the UI thread
    let _ = overlay_clone.clone().run_on_main_thread(move || {
        if let Ok(hwnd) = overlay_clone.hwnd() {
            unsafe {
                // Force Z-order: make this window topmost without changing size/pos or stealing focus
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    });
}

/// Returns overlay position in logical coordinates (points on macOS).
///
/// The Bottom anchor uses the macOS work area (visibleFrame) so the overlay
/// tracks the Dock — above it when shown, at the screen edge when hidden.
/// This relies on tauri 2.11's work_area.position.y fix (#14655), the same
/// bug that led PR #969 to abandon work_area for full monitor bounds. Top and
/// the other platforms keep full monitor bounds plus the fixed offsets
/// (work_area is unreliable on Wayland; Windows' offset clears the taskbar).
///
/// We must use LogicalPosition (not PhysicalPosition) because Tauri/tao
/// converts PhysicalPosition using the scale factor of the monitor the window
/// is *currently* on, which is wrong when moving cross-monitor. Windows uses
/// `place_windows_overlay` instead (no single logical space across mixed DPI).
#[cfg(not(target_os = "windows"))]
fn calculate_overlay_position(
    app_handle: &AppHandle,
    monitor: &tauri::Monitor,
    width: f64,
    height: f64,
) -> (f64, f64) {
    let scale = monitor.scale_factor();
    let monitor_x = monitor.position().x as f64 / scale;
    let monitor_y = monitor.position().y as f64 / scale;
    let monitor_width = monitor.size().width as f64 / scale;

    // DanyWhere: the dictation's profile's position (`overlay_look`).
    let x = monitor_x + (monitor_width - width) / 2.0;
    let y = match crate::app_ports::dictation_state(app_handle)
        .overlay_look()
        .current(|| crate::settings_store::get_settings(app_handle))
        .position
    {
        OverlayPosition::Top => monitor_y + OVERLAY_TOP_OFFSET,
        OverlayPosition::Bottom => {
            // work_area.position shares monitor.position's global coordinate
            // space, so no monitor offset is added.
            #[cfg(target_os = "macos")]
            let bottom = {
                let wa = monitor.work_area();
                (wa.position.y as f64 + wa.size.height as f64) / scale
            };
            #[cfg(not(target_os = "macos"))]
            let bottom = monitor_y + monitor.size().height as f64 / scale;

            bottom - height - OVERLAY_BOTTOM_OFFSET
        }
    };

    (x, y)
}

/// Current overlay window size in logical units (points), for repositioning
/// without assuming a fixed size (compact vs. streaming).
#[cfg(not(target_os = "windows"))]
fn current_overlay_logical_size(window: &tauri::webview::WebviewWindow) -> Option<(f64, f64)> {
    let size = window.inner_size().ok()?;
    let scale = window.scale_factor().ok()?;
    Some((size.width as f64 / scale, size.height as f64 / scale))
}

#[cfg(target_os = "windows")]
static WINDOWS_OVERLAY_IS_STREAMING: AtomicBool = AtomicBool::new(false);

/// Windows accessibility text size (Settings > Accessibility > Text size), a
/// separate axis from display scaling that WebView2 applies as a document zoom.
#[cfg(target_os = "windows")]
fn windows_text_scale_factor() -> f64 {
    // Absent until the user moves the slider off 100%; stored as a percentage.
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Accessibility")
        .and_then(|key| key.get_value::<u32, _>("TextScaleFactor"))
        .map(|percent| (percent as f64 / 100.0).clamp(1.0, 2.25))
        .unwrap_or(1.0)
}

/// Overlay rectangle in the destination monitor's physical pixels, so nothing
/// is converted through the window's previous-monitor DPI.
#[cfg(target_os = "windows")]
fn windows_overlay_bounds(
    monitor_position: PhysicalPosition<i32>,
    monitor_size: PhysicalSize<u32>,
    scale: f64,
    text_scale: f64,
    logical_width: f64,
    logical_height: f64,
    overlay_position: OverlayPosition,
) -> (i32, i32, i32, i32) {
    // Grow the window with the text scale; offsets stay DPI-only since the
    // card sits flush against the window's screen-edge side.
    let content_scale = scale * text_scale;
    let width = (logical_width * content_scale).round().max(1.0) as i32;
    let height = (logical_height * content_scale).round().max(1.0) as i32;
    let x = (monitor_position.x as f64 + (monitor_size.width as f64 - width as f64) / 2.0).round()
        as i32;
    let y = match overlay_position {
        OverlayPosition::Top => {
            (monitor_position.y as f64 + OVERLAY_TOP_OFFSET * scale).round() as i32
        }
        OverlayPosition::Bottom => (monitor_position.y as f64 + monitor_size.height as f64
            - height as f64
            - OVERLAY_BOTTOM_OFFSET * scale)
            .round() as i32,
    };

    (x, y, width, height)
}

/// Moves and sizes the overlay in one native SetWindowPos, bypassing tao's
/// current-DPI logical conversion that mislands cross-monitor moves.
#[cfg(target_os = "windows")]
fn place_windows_overlay(
    app_handle: &AppHandle,
    monitor: Option<&tauri::Monitor>,
    overlay_window: &tauri::webview::WebviewWindow,
    logical_width: f64,
    logical_height: f64,
) -> Result<(), String> {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};

    let monitor = monitor.ok_or_else(|| "failed to determine the overlay's monitor".to_string())?;
    let text_scale = windows_text_scale_factor();
    let (x, y, width, height) = windows_overlay_bounds(
        *monitor.position(),
        *monitor.size(),
        monitor.scale_factor(),
        text_scale,
        logical_width,
        logical_height,
        crate::app_ports::dictation_state(app_handle)
            .overlay_look()
            .current(|| crate::settings_store::get_settings(app_handle))
            .position,
    );
    let hwnd = overlay_window
        .hwnd()
        .map_err(|error| format!("failed to get overlay window handle: {error}"))?;

    unsafe {
        SetWindowPos(
            hwnd,
            None,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
        .map_err(|error| format!("failed to set overlay bounds: {error}"))?;
    }

    log::debug!(
        "windows overlay bounds: x={} y={} width={} height={} scale={} text_scale={}",
        x,
        y,
        width,
        height,
        monitor.scale_factor(),
        text_scale
    );
    Ok(())
}

/// Creates the recording overlay window and keeps it hidden by default
#[cfg(not(target_os = "macos"))]
pub fn create_recording_overlay(app_handle: &AppHandle) {
    // On Linux (Wayland), monitor detection often fails, but we don't need exact coordinates
    // for Layer Shell as we use anchors. On other platforms, we require a monitor.
    #[cfg(not(target_os = "linux"))]
    {
        if overlay_monitor(app_handle).is_none() {
            debug!("Failed to determine overlay position, not creating overlay window");
            return;
        }
    }

    // On X11 the overlay must stay resizable. tao turns resizing off on the
    // first map, and GTK then sizes a non-resizable window to its content's
    // natural size, which WebKitWebView reports as 200px tall. The window
    // grew past the 50px its position was computed for, and the card, anchored
    // to the window's bottom edge, was drawn below the screen (#1950). The
    // window has no decorations, so this offers the user nothing new.
    #[cfg(target_os = "linux")]
    let resizable = !utils::is_wayland();
    #[cfg(not(target_os = "linux"))]
    let resizable = false;

    // Position starts unset — update_overlay_position() sets the correct
    // LogicalPosition before the overlay is shown.
    let mut builder = WebviewWindowBuilder::new(
        app_handle,
        "recording_overlay",
        tauri::WebviewUrl::App("src/overlay/index.html".into()),
    )
    .title("Recording")
    .resizable(resizable)
    .inner_size(OVERLAY_WIDTH, OVERLAY_HEIGHT)
    .shadow(false)
    .maximizable(false)
    .minimizable(false)
    .closable(false)
    .accept_first_mouse(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .transparent(true)
    .focusable(false)
    .focused(false)
    .visible(false);

    if let Some(data_dir) = crate::portable::data_dir() {
        builder = builder.data_directory(data_dir.join("webview"));
    }

    #[allow(unused_variables)]
    match builder.build() {
        Ok(window) => {
            #[cfg(target_os = "linux")]
            {
                // Try to initialize GTK layer shell, ignore errors if compositor doesn't support it
                if init_gtk_layer_shell(&window) {
                    debug!("GTK layer shell initialized for overlay window");
                } else {
                    debug!("GTK layer shell not available, falling back to regular window");
                    // X11 fallback: otherwise the WM activates the overlay on map and steals focus (#2316)
                    if let Ok(gtk_window) = window.gtk_window() {
                        use gtk::prelude::GtkWindowExt;
                        gtk_window.set_focus_on_map(false);
                    }
                }
            }

            debug!("Recording overlay window created successfully (hidden)");
        }
        Err(e) => {
            debug!("Failed to create recording overlay window: {}", e);
        }
    }
}

/// Creates the recording overlay panel and keeps it hidden by default (macOS)
#[cfg(target_os = "macos")]
pub fn create_recording_overlay(app_handle: &AppHandle) {
    if let Some(monitor) = overlay_monitor(app_handle) {
        let (x, y) =
            calculate_overlay_position(app_handle, &monitor, OVERLAY_WIDTH, OVERLAY_HEIGHT);
        // PanelBuilder creates a Tauri window then converts it to NSPanel.
        // The window remains registered, so get_webview_window() still works.
        match PanelBuilder::<_, RecordingOverlayPanel>::new(app_handle, "recording_overlay")
            .url(WebviewUrl::App("src/overlay/index.html".into()))
            .title("Recording")
            .position(tauri::Position::Logical(tauri::LogicalPosition { x, y }))
            .level(PanelLevel::Status)
            .size(tauri::Size::Logical(tauri::LogicalSize {
                width: OVERLAY_WIDTH,
                height: OVERLAY_HEIGHT,
            }))
            .has_shadow(false)
            .transparent(true)
            .no_activate(true)
            .corner_radius(0.0)
            .style_mask(StyleMask::empty().borderless().nonactivating_panel())
            .with_window(|w| w.decorations(false).transparent(true).focusable(false))
            .collection_behavior(
                CollectionBehavior::new()
                    .can_join_all_spaces()
                    .full_screen_auxiliary(),
            )
            .build()
        {
            Ok(panel) => {
                panel.hide();
            }
            Err(e) => {
                log::error!("Failed to create recording overlay panel: {}", e);
            }
        }
    }
}

fn show_overlay_state(app_handle: &AppHandle, state: &str) {
    // Whether the overlay shows at all is governed by overlay_style; position
    // only chooses Top vs Bottom placement. Checked here (off the main thread)
    // so the common overlay-disabled case never pays for a main-thread hop.
    // DanyWhere: the dictation's profile's style (`overlay_look`).
    if crate::app_ports::dictation_state(app_handle)
        .overlay_look()
        .current(|| crate::settings_store::get_settings(app_handle))
        .style
        == OverlayStyle::None
    {
        return;
    }
    OVERLAY_SESSION_SHOWING.store(true, Ordering::SeqCst);
    OVERLAY_SESSION_LIVE.store(is_live_state(state), Ordering::SeqCst);

    // The rest queries monitors and the cursor and mutates window geometry. On
    // Linux the monitor/cursor lookups hit GDK/Xlib on the process's shared X11
    // connection, which is only safe from the GTK main thread — running them on
    // a background thread corrupts the connection and hard-crashes the app
    // (issue #227). Hop to the main thread on every platform to keep the
    // geometry path uniform (a no-op cost on Windows, and it also keeps macOS's
    // NSScreen access main-thread-correct). run_on_main_thread runs the closure
    // inline when already on the main thread, so this never deadlocks.
    let handle = app_handle.clone();
    let state = state.to_string();
    let _ = app_handle.run_on_main_thread(move || {
        show_overlay_state_on_main(&handle, &state);
    });
}

/// Shows `state` on the overlay, on the main thread; the ticket of the
/// show, which a notice keeps for its end. The core holds every other
/// change of the overlay off while it is placed and told, so a hide from
/// another thread comes after it and takes it down (`NoticeReturn::show`).
fn show_overlay_state_on_main(app_handle: &AppHandle, state: &str) -> NoticeTicket {
    let dictation = crate::app_ports::dictation_state(app_handle);
    let look = look_of(state, dictation.sessions().current());
    dictation.notice_return().show(look, || {
        place_overlay_on_main(app_handle, state);
        if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
            let _ = ShowOverlay(state.to_string()).emit(&overlay_window);
        }
    })
}

/// Sizes, places and shows the overlay's window for `state`, on the main
/// thread; what it shows the caller tells the overlay.
fn place_overlay_on_main(app_handle: &AppHandle, state: &str) {
    // Size the overlay for this state (compact vs. streaming), then position it.
    let (width, height) = overlay_window_size(state, needed::says_more(app_handle));
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        // Invalidate any delayed hide still in flight from a previous session
        // (see `hide_recording_overlay`).
        OVERLAY_SHOW_GENERATION.fetch_add(1, Ordering::SeqCst);
        // DanyWhere: whatever shows now, an earlier dictation's text no
        // longer stays (`live_text_end`).
        crate::app_ports::dictation_state(app_handle)
            .text_on_screen()
            .forget();

        #[cfg(target_os = "linux")]
        let shown_with_layer_shell = if LAYER_SHELL_ACTIVE.load(Ordering::SeqCst) {
            let position = crate::app_ports::dictation_state(app_handle)
                .overlay_look()
                .current(|| crate::settings_store::get_settings(app_handle))
                .position;
            match overlay_window.gtk_window() {
                Ok(gtk_window) => {
                    configure_layer_shell_surface(&gtk_window, position, width, height)
                }
                Err(error) => log::error!("Failed to access GTK overlay window: {error}"),
            }
            let _ = overlay_window.show();
            true
        } else {
            false
        };
        #[cfg(not(target_os = "linux"))]
        let shown_with_layer_shell = false;

        // DanyWhere: the screen it goes to, which the poll that has it
        // follow the screen with the focus begins from (`follow`); none
        // under the layer shell, which places it itself.
        let mut placed_on = None;
        if !shown_with_layer_shell {
            let size_started = std::time::Instant::now();
            #[cfg(not(target_os = "windows"))]
            let _ =
                overlay_window.set_size(tauri::Size::Logical(tauri::LogicalSize { width, height }));
            #[cfg(target_os = "windows")]
            WINDOWS_OVERLAY_IS_STREAMING.store(is_live_state(state), Ordering::Relaxed);
            let size_elapsed = size_started.elapsed();

            let pos_started = std::time::Instant::now();
            let monitor = overlay_monitor(app_handle);
            placed_on = monitor.as_ref().map(screen_of);
            #[cfg(not(target_os = "windows"))]
            let set_pos_elapsed = if let Some(monitor) = &monitor {
                let (x, y) = calculate_overlay_position(app_handle, monitor, width, height);
                let set_pos_started = std::time::Instant::now();
                let _ = overlay_window
                    .set_position(tauri::Position::Logical(tauri::LogicalPosition { x, y }));
                set_pos_started.elapsed()
            } else {
                std::time::Duration::ZERO
            };
            #[cfg(target_os = "windows")]
            let set_pos_elapsed = {
                let set_pos_started = std::time::Instant::now();
                if let Err(error) = place_windows_overlay(
                    app_handle,
                    monitor.as_ref(),
                    &overlay_window,
                    width,
                    height,
                ) {
                    log::error!("Failed to place recording overlay: {error}");
                }
                set_pos_started.elapsed()
            };
            let pos_calc_elapsed = pos_started.elapsed() - set_pos_elapsed;

            let show_started = std::time::Instant::now();
            let _ = overlay_window.show();
            let show_elapsed = show_started.elapsed();

            // On Windows, aggressively re-assert "topmost" in the native Z-order after showing
            #[cfg(target_os = "windows")]
            force_overlay_topmost(&overlay_window);

            // Re-assert bounds after show(): the pre-show move crosses the DPI
            // boundary, and tao's WM_DPICHANGED reflow clobbers the first placement.
            #[cfg(target_os = "windows")]
            if let Err(error) =
                place_windows_overlay(app_handle, monitor.as_ref(), &overlay_window, width, height)
            {
                log::error!("Failed to re-assert recording overlay position: {error}");
            }

            log::debug!(
                "overlay '{}': set_size={:?} pos_calc={:?} set_pos={:?} show={:?}",
                state,
                size_elapsed,
                pos_calc_elapsed,
                set_pos_elapsed,
                show_elapsed
            );
        }
        let_clicks_through(&overlay_window, state == CIRCLE_STATE);
        follow::placed(app_handle, state, placed_on);
    }
}

/// DanyWhere: whether clicks on the overlay's window go to the application
/// below it now.
static CLICKS_GO_THROUGH: AtomicBool = AtomicBool::new(false);

/// DanyWhere: lets clicks on the overlay through to what lies below it, or
/// takes them again. After the show: GTK has a window to do it on only
/// then. Asked of the system only where it changes, so an overlay that never
/// says a state is never touched.
fn let_clicks_through(overlay_window: &tauri::webview::WebviewWindow, through: bool) {
    if !system_is_told(CLICKS_GO_THROUGH.swap(through, Ordering::SeqCst), through) {
        return;
    }
    if let Err(error) = overlay_window.set_ignore_cursor_events(through) {
        log::warn!("Failed to have clicks go through the overlay ({through}): {error}");
    }
}

/// Whether the system is told that clicks go `through`, where they went
/// `before` or didn't.
fn system_is_told(before: bool, through: bool) -> bool {
    before != through
}

/// DanyWhere: the overlay, which shows `state`, follows the screen with
/// the focus to `monitor` (`follow`): placed there at once, at the same
/// size, without a show; on Windows twice, as after a show, since tao
/// converts the first placement on a screen of another scale
/// (`WM_DPICHANGED`).
fn move_overlay_on_main(app_handle: &AppHandle, state: &str, monitor: &tauri::Monitor) {
    let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") else {
        return;
    };
    let (width, height) = overlay_window_size(state, needed::says_more(app_handle));
    #[cfg(not(target_os = "windows"))]
    {
        let (x, y) = calculate_overlay_position(app_handle, monitor, width, height);
        let _ =
            overlay_window.set_position(tauri::Position::Logical(tauri::LogicalPosition { x, y }));
    }
    #[cfg(target_os = "windows")]
    for _ in 0..2 {
        if let Err(error) =
            place_windows_overlay(app_handle, Some(monitor), &overlay_window, width, height)
        {
            log::error!("Failed to move the recording overlay: {error}");
        }
    }
    log::debug!("The overlay follows the focus to another screen ('{state}')");
}

/// Notify the visible recording overlay that the input stream has delivered its
/// first sample chunk. Audio feedback uses the same backend readiness signal,
/// but this targeted event is skipped when overlays are disabled.
pub fn emit_recording_ready(app_handle: &AppHandle) {
    let state = crate::app_ports::dictation_state(app_handle);
    state
        .offered_recording()
        .is_ready(state.sessions().current());
    if !crate::app_ports::dictation_state(app_handle)
        .overlay_look()
        .enabled(OVERLAY_ENABLED.load(Ordering::Relaxed))
    {
        return;
    }

    // Showing the overlay is also queued onto the main thread. Queue readiness
    // there as well so a very fast always-on stream cannot overtake show-overlay
    // and then get reset back to the arming state by the frontend.
    let handle = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || {
        let _ = RecordingReady.emit_to(&handle, "recording_overlay");
    });
}

/// Shows the recording overlay window with fade-in animation
pub fn show_recording_overlay(app_handle: &AppHandle) {
    show_overlay_state(app_handle, "recording");
}

/// Shows the larger streaming overlay that displays live transcription text
pub fn show_streaming_overlay(app_handle: &AppHandle) {
    show_overlay_state(app_handle, "streaming");
}

/// Shows the transcribing overlay window
pub fn show_transcribing_overlay(app_handle: &AppHandle) {
    show_overlay_state(app_handle, "transcribing");
}

/// Shows the processing overlay window
pub fn show_processing_overlay(app_handle: &AppHandle) {
    show_overlay_state(app_handle, "processing");
}

/// Shows `notice` in place of the session's overlay. After [`NOTICE_HOLD`],
/// unless something newer has shown, the recording it covered comes back
/// while that still runs, else the overlay fades
/// (`danywhere_core::dictation_state::notice_return`). With the overlay
/// off, it still hides the session's overlay in case the setting changed
/// mid-session.
pub fn show_overlay_notice(app_handle: &AppHandle, notice: &Notice) {
    if !crate::app_ports::dictation_state(app_handle)
        .overlay_look()
        .enabled(OVERLAY_ENABLED.load(Ordering::Relaxed))
    {
        hide_recording_overlay(app_handle);
        return;
    }
    OVERLAY_SESSION_SHOWING.store(false, Ordering::SeqCst);

    let state = notice_state(OVERLAY_SESSION_LIVE.load(Ordering::SeqCst));
    let handle = app_handle.clone();
    let notice = notice.clone();
    // On the main thread for the same reason as show_overlay_state.
    let _ = app_handle.run_on_main_thread(move || {
        let _ = OverlayNotice(notice).emit_to(&handle, "recording_overlay");
        let ticket = show_overlay_state_on_main(&handle, state);
        std::thread::spawn(move || {
            std::thread::sleep(NOTICE_HOLD);
            let on_main = handle.clone();
            let _ = handle.run_on_main_thread(move || {
                notice_over_on_main(&on_main, NoticeEnd::TimeUp(ticket));
            });
        });
    });
}

/// The person closed the notice: the recording it covered comes back at
/// once while that still runs, else the overlay goes; nothing changes
/// where no notice shows.
pub fn dismiss_overlay_notice(app_handle: &AppHandle) {
    let handle = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || {
        notice_over_on_main(&handle, NoticeEnd::Closed);
    });
}

/// A notice is over: carries out what the core decides
/// (`NoticeReturn::notice_over`). On the main thread, where every show
/// runs, so no show comes between the decision and its look; a hide from
/// another thread waits for the recording's look to be shown, and then
/// takes it down.
fn notice_over_on_main(app_handle: &AppHandle, end: NoticeEnd) {
    let now = overlay_now(app_handle);
    let after = crate::app_ports::dictation_state(app_handle)
        .notice_return()
        .notice_over(end, now, |live| give_back_on_main(app_handle, live));
    match after {
        AfterNotice::Leave => {}
        AfterNotice::Hide => hide_recording_overlay(app_handle),
        AfterNotice::Return { live } => log::debug!(
            "The notice is over; the recording's {} is back",
            if live { "Live panel" } else { "pill" }
        ),
    }
}

/// The overlay as a notice's end asks about it: the session, the
/// coordinator's phase and whether the overlay is on.
fn overlay_now(app_handle: &AppHandle) -> OverlayNow {
    overlay_now_of(
        &crate::app_ports::dictation_state(app_handle),
        &crate::app_surface::phase_board(app_handle),
        OVERLAY_ENABLED.load(Ordering::Relaxed),
    )
}

/// Whether a recording or its work owns the overlay, so a short message
/// keeps away: its overlay shows, or a notice in its place will give the
/// overlay back to it (`NoticeReturn::holds_overlay`).
pub fn session_owns_overlay<R: tauri::Runtime>(app_handle: &tauri::AppHandle<R>) -> bool {
    owns_overlay(
        is_session_showing(),
        &crate::app_ports::dictation_state(app_handle),
        &crate::app_surface::phase_board(app_handle),
        OVERLAY_ENABLED.load(Ordering::Relaxed),
    )
}

/// Shows the running recording's pill or Live panel again in place of a
/// notice, as the recording left it: its time, its words and what its
/// pill shows stay (`OverlayGivenBack`).
fn give_back_on_main(app_handle: &AppHandle, live: bool) {
    let state = if live { "streaming" } else { "recording" };
    OVERLAY_SESSION_SHOWING.store(true, Ordering::SeqCst);
    OVERLAY_SESSION_LIVE.store(live, Ordering::SeqCst);
    place_overlay_on_main(app_handle, state);
    let given_back = crate::app_events::OverlayGivenBack { live };
    if let Err(error) = tauri_specta::Event::emit_to(&given_back, app_handle, "recording_overlay") {
        log::warn!("Failed to give the recording's overlay back: {error}");
    }
}

/// A test's stand-in for a session's overlay that shows or is hidden.
#[cfg(test)]
pub(crate) fn set_session_showing_for_test(showing: bool) {
    OVERLAY_SESSION_SHOWING.store(showing, Ordering::SeqCst);
}

pub fn is_session_showing() -> bool {
    OVERLAY_SESSION_SHOWING.load(Ordering::SeqCst)
}

/// Updates the overlay window position based on current settings
pub fn update_overlay_position(app_handle: &AppHandle) {
    // Positioning queries monitors/cursor (GDK/Xlib on Linux) and moves the
    // window, so it must run on the main thread — see show_overlay_state.
    let handle = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || update_overlay_position_on_main(&handle));
}

fn update_overlay_position_on_main(app_handle: &AppHandle) {
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        #[cfg(target_os = "linux")]
        if LAYER_SHELL_ACTIVE.load(Ordering::SeqCst) {
            let position = crate::app_ports::dictation_state(app_handle)
                .overlay_look()
                .current(|| crate::settings_store::get_settings(app_handle))
                .position;
            match overlay_window.gtk_window() {
                Ok(gtk_window) => configure_layer_shell_position(&gtk_window, position),
                Err(error) => log::error!("Failed to access GTK overlay window: {error}"),
            }
            return;
        }

        #[cfg(target_os = "windows")]
        {
            let state = if WINDOWS_OVERLAY_IS_STREAMING.load(Ordering::Relaxed) {
                "streaming"
            } else {
                "recording"
            };
            let (width, height) = overlay_window_size(state, needed::says_more(app_handle));
            let monitor = overlay_monitor(app_handle);
            if let Err(error) =
                place_windows_overlay(app_handle, monitor.as_ref(), &overlay_window, width, height)
            {
                log::error!("Failed to update recording overlay position: {error}");
            }
            follow::placed_again(app_handle, monitor.as_ref().map(screen_of));
        }

        #[cfg(not(target_os = "windows"))]
        {
            // Use the window's current size so centering stays correct whether the
            // overlay is in compact or streaming layout.
            let (width, height) = current_overlay_logical_size(&overlay_window)
                .unwrap_or((OVERLAY_WIDTH, OVERLAY_HEIGHT));
            if let Some(monitor) = overlay_monitor(app_handle) {
                let (x, y) = calculate_overlay_position(app_handle, &monitor, width, height);
                let _ = overlay_window
                    .set_position(tauri::Position::Logical(tauri::LogicalPosition { x, y }));
                follow::placed_again(app_handle, Some(screen_of(&monitor)));
            }
        }
    }
}

/// Generation counter bumped every time the overlay is shown. The delayed
/// `hide()` below only unmaps the window if no show happened after it was
/// scheduled, so a hide left over from a finished transcription can never
/// take down the overlay of a session that started in the meantime — e.g. a
/// press the coordinator remembered while the pipeline was busy and started
/// the instant it drained, well inside the 300 ms hide delay.
static OVERLAY_SHOW_GENERATION: AtomicU64 = AtomicU64::new(0);

/// Shows the "on the clipboard" notice for `duration`, then hides the overlay
/// unless something else (e.g. a new recording) has shown it in the meantime.
/// Unlike the recording states it ignores the overlay style: the notice tells
/// the user where the text went, which matters even with the overlay off.
pub fn show_clipboard_notice(app_handle: &AppHandle, duration: std::time::Duration) {
    show_timed_state(app_handle, "clipboard", duration);
}

/// The show generation of the latest "ready to insert" notice; it's on screen
/// while this matches `OVERLAY_SHOW_GENERATION`.
static READY_NOTICE_GENERATION: AtomicU64 = AtomicU64::new(u64::MAX);

/// Shows "Ready – <keys> to insert" for `duration` after a dictation that
/// waits for the "Insert Last Dictation" service; `keys` is its shortcut, if
/// it has one. Like the clipboard notice it ignores the overlay style.
pub fn show_ready_notice(
    app_handle: &AppHandle,
    keys: Option<String>,
    duration: std::time::Duration,
) {
    // Sent before the state, so the overlay has the keys when it renders.
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        let _ = OverlayReady { keys }.emit(&overlay_window);
    }
    // The show below bumps the generation by one.
    READY_NOTICE_GENERATION.store(
        OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst) + 1,
        Ordering::SeqCst,
    );
    show_timed_state(app_handle, "ready", duration);
}

/// Hides the "ready to insert" notice once the dictation was inserted, unless
/// something else has taken the overlay since.
pub fn hide_ready_notice(app_handle: &AppHandle) {
    if READY_NOTICE_GENERATION.load(Ordering::SeqCst)
        == OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst)
    {
        hide_recording_overlay(app_handle);
    }
}

/// Shows "Not ready yet" for `duration`, when the service is called while a
/// dictation is still in progress and the overlay doesn't show it.
pub fn show_not_ready_notice(app_handle: &AppHandle, duration: std::time::Duration) {
    show_timed_state(app_handle, "not_ready", duration);
}

/// DanyWhere: says that "Switch Profile" found no other profile
/// (`danywhere_core::app_keys`), for `duration`, like the clipboard notice.
/// The caller skips it while a recording or transcription owns the overlay.
pub fn show_one_profile_notice(app_handle: &AppHandle, duration: std::time::Duration) {
    show_timed_state(app_handle, "one_profile", duration);
}

/// DanyWhere: what a shortcut of the collected context did
/// (`danywhere_core::context_keys`), for `duration`, like the profile
/// notice; the caller skips it while a dictation runs. The notice names an
/// application and lengths, never a text or a window's title. With
/// `removal`, "Undo" beside it brings back what that removal took; a click
/// on it takes no keys from the application in front, as on every button of
/// the overlay.
pub fn show_collected_notice(
    app_handle: &AppHandle,
    notice: &danywhere_core::context_keys::CollectedNotice,
    removal: Option<u32>,
    duration: std::time::Duration,
) {
    // Sent before the state, so the overlay has the notice when it renders.
    let event = crate::app_events::CollectedContextNotice {
        notice: notice.clone(),
        removal,
    };
    if let Err(error) = tauri_specta::Event::emit(&event, app_handle) {
        log::warn!("Failed to send the collected context's notice: {error}");
    }
    let state = match removal {
        Some(_) => COLLECTED_UNDO_STATE,
        None => "collected",
    };
    show_timed_state(app_handle, state, duration);
}

/// DanyWhere: whether the overlay shows now: the dictation's style while
/// one applies, else the settings in use.
pub fn overlay_shows(app_handle: &AppHandle) -> bool {
    crate::app_ports::dictation_state(app_handle)
        .overlay_look()
        .enabled(OVERLAY_ENABLED.load(Ordering::Relaxed))
}

/// DanyWhere: says `hint` for its time (`danywhere_core::key_hints`), like
/// the profile notice. The caller asked whether the overlay shows and
/// whether a dictation has it.
pub fn show_key_hint(app_handle: &AppHandle, hint: danywhere_core::key_hints::KeyHint) {
    // Sent before the state, so the overlay has the hint when it renders.
    if let Err(error) =
        tauri_specta::Event::emit(&crate::app_events::KeyHintShown { hint }, app_handle)
    {
        log::warn!("Failed to send the overlay's key hint: {error}");
    }
    show_timed_state(app_handle, KEY_HINT_STATE, hint.shown_for());
}

/// DanyWhere: whether a notice or a recording has the overlay, so that a
/// state of the workflow waits (`danywhere_core::circle_sign`).
pub fn overlay_taken(app_handle: &AppHandle) -> bool {
    session_owns_overlay(app_handle)
        || crate::app_ports::dictation_state(app_handle)
            .notice_return()
            .notice_shows()
}

/// The show generation of the workflow's state on the overlay; it's on
/// screen while this matches `OVERLAY_SHOW_GENERATION`.
static CIRCLE_GENERATION: AtomicU64 = AtomicU64::new(u64::MAX);

/// DanyWhere: says which state the workflow is in now for its time
/// (`danywhere_core::circle_sign`). On the main thread, where the caller
/// asked whether the overlay is free, so no recording's show comes between.
pub fn show_circle_on_main(app_handle: &AppHandle, sign: &danywhere_core::circle_sign::CircleSign) {
    // Sent before the state, so the overlay has the name when it renders.
    send_circle(app_handle, sign);
    show_overlay_state_on_main(app_handle, CIRCLE_STATE);
    CIRCLE_GENERATION.store(
        OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst),
        Ordering::SeqCst,
    );
    if let Some(duration) = sign.shown_for() {
        hide_unless_newer(app_handle, duration);
    }
}

fn send_circle(app_handle: &AppHandle, sign: &danywhere_core::circle_sign::CircleSign) {
    let event = crate::app_events::CircleShown { sign: sign.clone() };
    if let Err(error) = event.emit_to(app_handle, "recording_overlay") {
        log::warn!("Failed to send the overlay the workflow's state: {error}");
    }
}

/// Whether the workflow's state was the last thing shown on the overlay.
fn circle_shows() -> bool {
    CIRCLE_GENERATION.load(Ordering::SeqCst) == OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst)
}

/// DanyWhere: the state on the overlay has another name now, its number in
/// a picture drawn since: said in its place, for no longer than it stands
/// anyway. On the main thread.
pub fn rename_circle_on_main(
    app_handle: &AppHandle,
    sign: &danywhere_core::circle_sign::CircleSign,
) {
    if circle_shows() {
        send_circle(app_handle, sign);
    }
}

/// Takes the workflow's state off the overlay where it still shows. On the
/// main thread.
pub fn hide_circle_on_main(app_handle: &AppHandle) {
    if circle_shows() {
        hide_recording_overlay(app_handle);
    }
}

/// DanyWhere: hides what shows now after `duration`, unless something else
/// has shown by then. Called and hidden on the main thread, where every
/// show runs, so none comes between the question and the hide.
fn hide_unless_newer(app_handle: &AppHandle, duration: Duration) {
    let shown = OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst);
    let handle = app_handle.clone();
    std::thread::spawn(move || {
        std::thread::sleep(duration);
        let on_main = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            if OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst) == shown {
                hide_recording_overlay(&on_main);
            }
        });
    });
}

/// DanyWhere: shows a profile for `duration`, as the glyph of choosing the
/// profile by application and the profile's name, like the clipboard notice:
/// after a switch in the sidebar or the tray, and after the switch's shortcut
/// (`app_profiles`). The caller skips it while a recording or transcription
/// owns the overlay.
pub fn show_profile_notice(
    app_handle: &AppHandle,
    profile: OverlayProfile,
    duration: std::time::Duration,
) {
    // Sent before the state, so the overlay has the profile when it renders.
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        let _ = ProfileSwitchShown(profile).emit(&overlay_window);
    }
    show_timed_state(app_handle, "profile", duration);
}

/// DanyWhere: the profile a dictation runs with and the glyph of choosing
/// the profile by application, shown next to its waveform and its working
/// label (`app_profiles`); `None` (a single profile) shows neither. Sent at
/// the start of every dictation. `look` are the settings its pills take
/// their place and style from, its profile's values over the stored ones;
/// `run` is the run the overlay's signs are about, its audio and its text
/// (`danywhere_core::server_sign::told`); `None` keeps the run they are
/// about.
pub fn set_dictation_profile(
    app_handle: &AppHandle,
    look: &danywhere_core::settings::AppSettings,
    profile: Option<OverlayProfile>,
    run: Option<danywhere_core::server_sign::SignRun<'_>>,
) {
    // Its pills take its profile's position and style from here on, and
    // the signs of its run are told where an overlay shows; the profile
    // goes only there, with a run through the board of signs, which shows
    // the newest dictation's (`SignPort::show_profile`).
    let with_run = run.is_some();
    if !crate::app_ports::dictation_state(app_handle).dictation_profile(
        look,
        profile.as_ref(),
        run,
        &crate::dictation_place::sign_port(app_handle),
    ) || with_run
    {
        return;
    }
    show_dictation_profile(app_handle, profile);
}

/// DanyWhere: the overlay shows `profile`: the newest dictation's on the
/// board of signs, else the newest redo's
/// (`danywhere_core::server_sign::SignPort::show_profile`).
pub fn show_dictation_profile(app_handle: &AppHandle, profile: Option<OverlayProfile>) {
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        let _ = OverlayDictationProfile(profile).emit(&overlay_window);
    }
}

/// DanyWhere: whether the dictation in progress sends context, shown as a
/// speech bubble next to its profile (`send_context`). Sent at the start of
/// every dictation, as its start shortcut's default end would decide, and
/// once more when it stops, with the end it took (`end_keys`).
pub fn set_dictation_context(app_handle: &AppHandle, sends: bool) {
    if !crate::app_ports::dictation_state(app_handle)
        .overlay_look()
        .enabled(OVERLAY_ENABLED.load(Ordering::Relaxed))
    {
        return;
    }
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        let _ = OverlayDictationContext(sends).emit(&overlay_window);
    }
}

/// DanyWhere: how many keys typed during the dictation in progress wait for
/// its text ("Forward typed keys"), shown beside its speech bubble; 0 shows
/// none. A typed event; only the overlay listens.
pub fn set_waiting_keys(app_handle: &AppHandle, keys: u32) {
    if !crate::app_ports::dictation_state(app_handle)
        .overlay_look()
        .enabled(OVERLAY_ENABLED.load(Ordering::Relaxed))
    {
        return;
    }
    let event = crate::app_events::WaitingKeysChanged { keys };
    if let Err(e) = event.emit(app_handle) {
        log::debug!("Failed to send WaitingKeysChanged: {e}");
    }
}

/// DanyWhere: the collected context in the pill of the dictation in
/// progress (`danywhere_core::collected_pill`), beside its speech bubble;
/// `None` shows none. A typed event of numbers only; only the overlay
/// listens.
pub fn set_dictation_pieces(
    app_handle: &AppHandle,
    pieces: Option<danywhere_core::collected_pill::DictationPieces>,
) {
    if !crate::app_ports::dictation_state(app_handle)
        .overlay_look()
        .enabled(OVERLAY_ENABLED.load(Ordering::Relaxed))
    {
        return;
    }
    let event = crate::app_events::DictationPiecesChanged { shown: pieces };
    if let Err(e) = event.emit(app_handle) {
        log::debug!("Failed to send DictationPiecesChanged: {e}");
    }
}

/// DanyWhere: whether the overlay has a [`KeyLockHint`] to show, so its
/// window has the room.
static KEY_LOCK_HINT_SHOWN: AtomicBool = AtomicBool::new(false);

/// DanyWhere: whether the overlay says anything under a recording's row, one
/// hint at a time, so its window has the room.
fn hint_shown() -> bool {
    KEY_LOCK_HINT_SHOWN.load(Ordering::SeqCst) || preview_hint::shown()
}

/// DanyWhere: what the overlay says under a recording's row while another
/// app holds the keys (`danywhere_core::key_lock`); `None`: nothing any
/// more. The window grows for it and shrinks again. A typed event, sent from
/// the main thread, so after the recording's own show; `None` goes out with
/// the overlay off too, so that no hint is left for a later recording.
pub fn set_key_lock_hint(app_handle: &AppHandle, hint: Option<KeyLockHint>) {
    KEY_LOCK_HINT_SHOWN.store(hint.is_some(), Ordering::SeqCst);
    if hint.is_some() && !overlay_shows(app_handle) {
        return;
    }
    let handle = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || {
        resize_for_hint_on_main(&handle);
        if let Err(e) = (crate::app_events::KeyLockHintChanged { hint }).emit(&handle) {
            log::debug!("Failed to send KeyLockHintChanged: {e}");
        }
    });
}

/// Gives the session's overlay the room its hint takes now.
pub(crate) fn resize_for_hint_on_main(app_handle: &AppHandle) {
    if !is_session_showing() {
        return;
    }
    // The layer shell keeps the size a surface asked for, so it is asked
    // again; it places the surface itself.
    #[cfg(target_os = "linux")]
    if LAYER_SHELL_ACTIVE.load(Ordering::SeqCst) {
        if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
            let position = crate::app_ports::dictation_state(app_handle)
                .overlay_look()
                .current(|| crate::settings_store::get_settings(app_handle))
                .position;
            preview_hint::resize_layer_shell_on_main(&overlay_window, position);
        }
        return;
    }
    // Windows sizes and places in one step.
    #[cfg(not(target_os = "windows"))]
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        let state = if OVERLAY_SESSION_LIVE.load(Ordering::SeqCst) {
            "streaming"
        } else {
            "recording"
        };
        let (width, height) = overlay_window_size(state, needed::says_more(app_handle));
        let _ = overlay_window.set_size(tauri::Size::Logical(tauri::LogicalSize { width, height }));
        if let Some(monitor) = overlay_monitor(app_handle) {
            let (x, y) = calculate_overlay_position(app_handle, &monitor, width, height);
            let _ = overlay_window
                .set_position(tauri::Position::Logical(tauri::LogicalPosition { x, y }));
            follow::placed_again(app_handle, Some(screen_of(&monitor)));
        }
    }
    #[cfg(target_os = "windows")]
    update_overlay_position_on_main(app_handle);
}

/// DanyWhere: the dictation in progress went on to a spoken instruction
/// (`dictation_flow::instruction`), as the overlay shows it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DictationInstruction {
    /// The text before the instruction is transcribed: a check mark.
    pub text_ready: bool,
    /// The instruction as heard, once it is: the live overlay's line
    /// "Instruction: …".
    pub heard: Option<String>,
}

/// DanyWhere: shows that the dictation in progress records a spoken
/// instruction: its pill says "Instruction" (`RecordingOverlay.tsx`). A new
/// recording, and hiding the overlay, end it in the overlay itself.
pub fn set_dictation_instruction(
    app_handle: &AppHandle,
    instruction: Option<DictationInstruction>,
) {
    if !crate::app_ports::dictation_state(app_handle)
        .overlay_look()
        .enabled(OVERLAY_ENABLED.load(Ordering::Relaxed))
    {
        return;
    }
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        let _ = OverlayDictationInstruction(instruction).emit(&overlay_window);
    }
}

/// Shows `state` for `duration`, then hides the overlay unless something else
/// has shown it in the meantime.
fn show_timed_state(app_handle: &AppHandle, state: &'static str, duration: std::time::Duration) {
    let (main, show, hide) = (app_handle.clone(), app_handle.clone(), app_handle.clone());
    show_for(
        move |work| {
            let _ = main.run_on_main_thread(work);
        },
        &OVERLAY_SHOW_GENERATION,
        duration,
        move || {
            show_overlay_state_on_main(&show, state);
        },
        move || hide_recording_overlay(&hide),
    );
}

/// Work for the main thread.
type OnMain = Box<dyn FnOnce() + Send>;

/// Runs `show` through `on_main`, and `hide`, too, once `duration` is over
/// unless something else has shown since, which `shows` counts. Counted on
/// the main thread, where every show runs: one that waited there behind
/// another still finds its own number, and none comes between the question
/// and the hide.
fn show_for(
    on_main: impl Fn(OnMain) + Clone + Send + 'static,
    shows: &'static AtomicU64,
    duration: Duration,
    show: impl FnOnce() + Send + 'static,
    hide: impl FnOnce() + Send + 'static,
) {
    let then = on_main.clone();
    on_main(Box::new(move || {
        show();
        let shown = shows.load(Ordering::SeqCst);
        std::thread::spawn(move || {
            std::thread::sleep(duration);
            then(Box::new(move || {
                if shows.load(Ordering::SeqCst) == shown {
                    hide();
                }
            }));
        });
    }));
}

/// Set while the overlay shows a recording or transcribing session.
static OVERLAY_SESSION_SHOWING: AtomicBool = AtomicBool::new(false);

/// Whether the overlay's current session uses the Live window. The style alone
/// can't say: a model that doesn't stream gets the compact pill under Live too.
static OVERLAY_SESSION_LIVE: AtomicBool = AtomicBool::new(false);

/// DanyWhere: hides the recording overlay after `linger`'s delay, as
/// [`hide_recording_overlay`] does, unless anything showed in it or hid
/// it meanwhile: the next dictation, a notice, an error, a cancel, each of
/// which takes the overlay at once (`danywhere_core::live_text_end`).
/// Returns at once. Asked and hidden on the main thread, where every show
/// runs (`show_overlay_state_on_main`), so a show can't come between the
/// question and the hide.
pub fn hide_recording_overlay_after(
    app_handle: &AppHandle,
    linger: danywhere_core::live_text_end::Linger,
) {
    let handle = app_handle.clone();
    std::thread::spawn(move || {
        std::thread::sleep(linger.delay);
        let on_main = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            if crate::app_ports::dictation_state(&on_main)
                .text_on_screen()
                .due(linger)
            {
                hide_recording_overlay(&on_main);
            } else {
                log::debug!(
                    "The overlay was taken since; the finished dictation's text went with it"
                );
            }
        });
    });
}

/// Hides the recording overlay window with fade-out animation
pub fn hide_recording_overlay(app_handle: &AppHandle) {
    // DanyWhere: a notice's end leaves the hidden overlay alone
    // (`notice_return`).
    crate::app_ports::dictation_state(app_handle)
        .notice_return()
        .showed(OverlayLook::Hidden);
    OVERLAY_SESSION_SHOWING.store(false, Ordering::SeqCst);
    // DanyWhere: it no longer follows the screen with the focus (`follow`).
    follow::stop(app_handle);
    // DanyWhere: a text that was to stay goes now (`live_text_end`).
    crate::app_ports::dictation_state(app_handle)
        .text_on_screen()
        .forget();
    // DanyWhere: what shows next follows the settings in use.
    crate::app_ports::dictation_state(app_handle)
        .overlay_look()
        .end();
    OVERLAY_SESSION_LIVE.store(false, Ordering::SeqCst);
    // Always hide the overlay regardless of settings - if setting was changed while recording,
    // we still want to hide it properly
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        // Snapshot before doing anything observable, so any show that lands
        // after this point invalidates the delayed hide below.
        let scheduled_at = OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst);
        // Emit event to trigger fade-out animation
        let _ = HideOverlay.emit(&overlay_window);
        // Hide the window after a short delay to allow animation to complete,
        // unless a newer session has shown the overlay again by then.
        let window_clone = overlay_window.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            if OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst) != scheduled_at {
                log::debug!("Skipping stale overlay hide: a newer session is showing the overlay");
                return;
            }
            let _ = window_clone.hide();
        });
    }
    // DanyWhere: a notice of a key that wasn't sent, which a recording kept
    // from the overlay, shows now (`own_keys`).
    crate::app_ports::own_keys::overlay_hidden(app_handle);
    // DanyWhere: so does an older dictation's notice that a newer session
    // kept from it (`overlay_turn`).
    crate::app_ports::dictation_flow::overlay_hidden(app_handle);
    // DanyWhere: and a state of the workflow it couldn't say meanwhile
    // (`circle_sign`), after those notices.
    crate::app_ports::workflow_circle::overlay_hidden(app_handle);
}

// Cached "overlay is enabled" flag, kept in sync with overlay_style. Avoids
// reading the Tauri store on every audio callback (~24 Hz during recording).
// Defaults to false so the audio path doesn't emit until lib.rs::setup
// populates the cache from initial settings.
static OVERLAY_ENABLED: AtomicBool = AtomicBool::new(false);

/// Tracks whether gtk-layer-shell was successfully initialized (Linux only).
/// Used to skip layer-shell calls when the window is a regular fallback.
#[cfg(target_os = "linux")]
static LAYER_SHELL_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Update the cached overlay-enabled flag. Called from `lib.rs` at
/// startup after settings load, and from `change_overlay_style_setting`
/// whenever the user changes whether the overlay is shown.
pub fn update_overlay_enabled_cache(enabled: bool) {
    OVERLAY_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn emit_levels(app_handle: &AppHandle, levels: &[f32]) {
    // Skip emission when the overlay is disabled. The recording_overlay
    // window is created at boot regardless of overlay_style, so without this
    // guard a hidden overlay's WebKit subprocess still
    // processes every event. Each event drives some kind of WebKit
    // C++ allocation that accumulates without bound (mechanism not
    // directly characterized; see issue #1279 for the investigation).
    // For users with `overlay_style: none` (Linux's default where the
    // overlay is an ordinary window, and every Linux's until 2026-12-07) this skip
    // eliminates the upstream driver of that accumulation.
    if !crate::app_ports::dictation_state(app_handle)
        .overlay_look()
        .enabled(OVERLAY_ENABLED.load(Ordering::Relaxed))
    {
        return;
    }

    // Throttle to ~30 FPS. Even with the overlay enabled, the raw audio
    // callback fires far faster than the UI needs; capping emission rate
    // cuts the per-frame `eval_script`/IPC volume that drives the wry
    // memory growth in issue #1279 (upstream tauri-apps/wry#1489).
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let last = LAST_MIC_LEVEL_EMIT.load(Ordering::Relaxed);
    if now.saturating_sub(last) < EMIT_THROTTLE_MS {
        return;
    }
    LAST_MIC_LEVEL_EMIT.store(now, Ordering::Relaxed);

    // Target only the overlay window. In Tauri 2 both `AppHandle::emit`
    // and `WebviewWindow::emit` broadcast to all webviews; Tauri's
    // listener filter then skips webviews with no registered listener
    // for the event, so the settings webview never received `mic-level`.
    // But the previous dual-call pattern still produced two `eval_script`
    // calls to the overlay per audio callback (one from each .emit()).
    // `emit_to` with the overlay's window label produces a single
    // eval_script call per callback, cutting the per-callback WebKit
    // dispatch work in half.
    let _ = MicLevel(levels.to_vec()).emit_to(app_handle, "recording_overlay");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DanyWhere: every hide of the recording overlay hands a `KeyNotSent`
    /// that a recording kept from it to the overlay
    /// (`app_ports::own_keys::overlay_hidden`, by the core's
    /// `OwnKeys::overlay_free`). The hide needs a window, so this reads the
    /// function's own text: the call is there, after the window is hidden.
    #[test]
    fn every_hide_of_the_recording_overlay_hands_it_an_owed_notice() {
        let source = include_str!("overlay.rs");
        let start = source
            .find("pub fn hide_recording_overlay(app_handle: &AppHandle) {")
            .expect("hide_recording_overlay");
        let body = &source[start..];
        let body = &body[..body.find("\n}\n").expect("its end")];
        let call = body
            .find("crate::app_ports::own_keys::overlay_hidden(app_handle);")
            .expect("hide_recording_overlay hands an owed notice to the overlay");
        let hidden = body.find("HideOverlay.emit(").expect("the hide itself");
        assert!(hidden < call, "after the overlay is hidden");
    }

    /// The body of the function that starts with `head`.
    fn body_of(head: &str) -> &'static str {
        let source = include_str!("overlay.rs");
        let start = source.find(head).expect(head);
        let body = &source[start..];
        &body[..body.find("\n}\n").expect("its end")]
    }

    /// The functions at the left edge of `source`, each with its name and its
    /// own text, whoever may call it (`fn`, `pub fn`, `pub(crate) fn`, …).
    fn functions_in(source: &str) -> Vec<(&str, &str)> {
        let mut functions = Vec::new();
        let mut start = 0;
        for line in source.split_inclusive('\n') {
            let text = &source[start..];
            start += line.len();
            let Some((before, name)) = line.split_once("fn ") else {
                continue;
            };
            let begins = before.is_empty()
                || before.ends_with(' ') && before.starts_with(|c: char| c.is_ascii_lowercase());
            if begins {
                let name = name.split(['(', '<']).next().unwrap_or_default();
                functions.push((name, &text[..text.find("\n}\n").unwrap_or(text.len())]));
            }
        }
        functions
    }

    #[test]
    fn a_function_s_text_is_its_own_whoever_may_call_it() {
        let source = "/// Not this fn either\nfn own() {\n    one();\n}\n\n\
            pub fn open<R>(r: R) {\n    fn inner() {}\n}\n\n\
            #[cfg(unix)]\npub(crate) fn shared() {\n    three();\n}\n\n\
            pub(super) async fn above() {\n    four();\n}\n";
        let read = functions_in(source);
        let names: Vec<_> = read.iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["own", "open", "shared", "above"]);
        let texts: Vec<_> = read.iter().map(|(_, text)| *text).collect();
        for (at, call) in ["one()", "inner()", "three()", "four()"].iter().enumerate() {
            for (other, text) in texts.iter().enumerate() {
                assert_eq!(text.contains(call), at == other, "{call} in {text}");
            }
        }
    }

    #[test]
    fn the_overlay_s_states_are_the_looks_a_notice_s_end_asks_about() {
        let live = RecordingLook {
            session: 7,
            live: true,
        };
        assert_eq!(look_of("streaming", 7), OverlayLook::Recording(live));
        assert_eq!(
            look_of("recording", 7),
            OverlayLook::Recording(RecordingLook {
                live: false,
                ..live
            })
        );
        for notice in [NOTICE_STATE, LIVE_NOTICE_STATE] {
            assert_eq!(look_of(notice, 7), OverlayLook::Notice);
        }
        for other in [
            "transcribing",
            "processing",
            "clipboard",
            "ready",
            "not_ready",
            "one_profile",
            "profile",
            "collected",
            COLLECTED_UNDO_STATE,
            CIRCLE_STATE,
        ] {
            assert_eq!(look_of(other, 7), OverlayLook::Other, "{other}");
        }
    }

    /// DanyWhere: the state of the workflow may stand on the overlay for long,
    /// and what lies below it takes the clicks all the while: the system is
    /// told at each show of it, since a window that was hidden may have
    /// forgotten it (Wayland), and never where no state was said.
    #[test]
    fn clicks_go_through_at_each_show_of_the_state() {
        assert!(system_is_told(false, true));
        assert!(system_is_told(true, true));
        assert!(system_is_told(true, false));
        assert!(!system_is_told(false, false));
        let place = body_of("fn place_overlay_on_main(");
        let told = place
            .find("let_clicks_through(&overlay_window, state == CIRCLE_STATE);")
            .expect("each show says whether clicks go through");
        assert!(told > place.rfind("overlay_window.show()").expect("the show"));
    }

    /// DanyWhere: the end of a notice, by its time or by the person's
    /// close, asks the core (`notice_return`) instead of hiding the
    /// overlay; every hide and every show tell it their look, and the
    /// recording's look comes back without a show that would tell it
    /// again under its lock. The window is needed for the rest, so this
    /// reads the functions' own text.
    #[test]
    fn a_notice_s_end_is_decided_by_the_core_and_carried_out_here() {
        let notice = body_of("pub fn show_overlay_notice(");
        assert!(notice.contains("notice_over_on_main(&on_main, NoticeEnd::TimeUp(ticket))"));
        assert!(!notice.contains("hide_recording_overlay(&handle)"));
        let dismiss = body_of("pub fn dismiss_overlay_notice(");
        assert!(dismiss.contains("notice_over_on_main(&handle, NoticeEnd::Closed)"));
        assert!(!dismiss.contains("hide_recording_overlay"));

        let hide = body_of("pub fn hide_recording_overlay(app_handle: &AppHandle) {");
        let told = hide
            .find(".showed(OverlayLook::Hidden)")
            .expect("a hide tells the core");
        assert!(told < hide.find("HideOverlay.emit(").expect("the hide itself"));
        let show = body_of("fn show_overlay_state_on_main(");
        let placed = show
            .find(".show(look, || {")
            .expect("a show tells the core while it places the window");
        assert!(placed < show.find("place_overlay_on_main(").expect("the window"));
        assert!(placed < show.find("ShowOverlay(").expect("the look"));
        assert!(!show.contains(".showed("));

        let give_back = body_of("fn give_back_on_main(");
        assert!(give_back.contains("OverlayGivenBack { live }"));
        assert!(give_back.contains("Event::emit_to(&given_back"));
        assert!(!give_back.contains("show_overlay_state_on_main"));
        assert!(!give_back.contains(".showed("));
    }

    /// DanyWhere: the poll that has the overlay follow the screen with the
    /// focus (`follow`) hears of every placement and every hide: each show
    /// and the recording given back go through `place_overlay_on_main`,
    /// which tells it the look and the screen after the window is placed,
    /// every other placement (the place chosen in the settings, the room for
    /// a hint's lines) tells it the screen, and a hide ends it before
    /// the window goes. The window is needed for
    /// the rest, so this reads the functions' own text; what the follower
    /// does with them is `danywhere_core::overlay_follow`'s tests.
    #[test]
    fn every_placement_and_every_hide_reach_the_poll() {
        let place = body_of("fn place_overlay_on_main(");
        let told = place
            .find("follow::placed(app_handle, state, placed_on);")
            .expect("a placement tells the poll");
        assert!(told > place.find("overlay_window.show()").expect("the show"));
        for show in ["fn show_overlay_state_on_main(", "fn give_back_on_main("] {
            assert!(body_of(show).contains("place_overlay_on_main("), "{show}");
        }
        let hide = body_of("pub fn hide_recording_overlay(app_handle: &AppHandle) {");
        let stopped = hide
            .find("follow::stop(app_handle);")
            .expect("a hide ends the poll");
        assert!(stopped < hide.find("HideOverlay.emit(").expect("the hide itself"));
        // Nothing else places the window as it shows, or hides it: a
        // function that places it tells the poll where, or is the poll's own
        // move, or makes the window at the app's start.
        let source = include_str!("overlay.rs");
        let source = &source[..source.find("mod tests {").expect("the tests")];
        let mut placing = Vec::new();
        for (name, body) in functions_in(source) {
            let places = body.contains(".set_position(")
                || body.contains("place_windows_overlay(app_handle");
            if places {
                placing.push(name);
                let told =
                    body.contains("follow::placed(") || body.contains("follow::placed_again(");
                assert!(told || name == "move_overlay_on_main", "{name}");
            }
            if body.contains(".hide()") {
                assert!(
                    ["hide_recording_overlay", "create_recording_overlay"].contains(&name),
                    "{name} hides the overlay past the poll"
                );
            }
        }
        for name in [
            "place_overlay_on_main",
            "move_overlay_on_main",
            "update_overlay_position_on_main",
            "resize_for_hint_on_main",
        ] {
            assert!(placing.contains(&name), "{name} places it: {placing:?}");
        }
        // The dictation's end: the poll names nothing from before the end
        // chooses the profile (`OverlayFollow::at_the_end`).
        let actions = include_str!("actions.rs");
        let end = actions
            .find("crate::overlay::at_the_end(app, current_recording_session(app), &stored, || {")
            .expect("the end goes through the poll's end");
        let settle = actions[end..]
            .find("settle_at_end(")
            .expect("the end's choice inside it");
        assert!(
            actions[end..end + settle].lines().count() < 12,
            "right inside it"
        );
    }

    #[test]
    fn a_notice_keeps_the_size_of_its_session() {
        for (session, live) in [("streaming", true), ("recording", false)] {
            assert_eq!(
                overlay_dimensions(notice_state(is_live_state(session))),
                overlay_dimensions(session)
            );
            assert_eq!(is_live_state(session), live);
        }
    }

    /// DanyWhere: what a shortcut of the collected context says is as long
    /// as a key hint's sentence, so it has the same room; the other short
    /// messages keep theirs.
    #[test]
    fn the_collected_notice_has_the_room_of_a_key_hint() {
        let two_lines = (OVERLAY_STREAM_WIDTH, OVERLAY_KEY_HINT_HEIGHT);
        assert_eq!(overlay_dimensions(KEY_HINT_STATE), two_lines);
        assert_eq!(overlay_dimensions("collected"), two_lines);
        for state in ["clipboard", "ready", "not_ready", "one_profile", "profile"] {
            assert_eq!(
                overlay_dimensions(state),
                (OVERLAY_NOTICE_WIDTH, OVERLAY_HEIGHT),
                "{state}"
            );
        }
    }

    /// DanyWhere: what a recording says while another app holds the keys
    /// needs a window as wide as the Live panel and taller; nothing else
    /// grows.
    #[test]
    fn a_recording_with_a_key_lock_hint_gets_the_room_for_it() {
        for state in ["recording", "streaming"] {
            let (_, height) = overlay_dimensions(state);
            assert_eq!(
                overlay_window_size(state, true),
                (OVERLAY_STREAM_WIDTH, height + OVERLAY_KEY_LOCK_HEIGHT),
                "{state}"
            );
        }
        for state in ["transcribing", "notice", "live_notice", "profile"] {
            assert_eq!(
                overlay_window_size(state, true),
                overlay_dimensions(state),
                "{state}"
            );
        }
    }

    /// DanyWhere: the layer shell is used where GTK finds it, unless the
    /// user switched it off.
    #[test]
    fn the_layer_shell_is_used_where_gtk_finds_it_unless_switched_off() {
        assert!(layer_shell_usable(false, || true));
        assert!(!layer_shell_usable(false, || false));
        assert!(!layer_shell_usable(true, || true));
        assert!(!layer_shell_usable(true, || false));
    }

    /// A broken copy of the library is a reason to switch the layer shell
    /// off (docs/troubleshooting): GTK must not be asked then.
    #[test]
    fn a_switched_off_layer_shell_is_not_asked_of_gtk() {
        let asked = std::cell::Cell::new(false);
        let usable = layer_shell_usable(true, || {
            asked.set(true);
            true
        });
        assert!(!usable);
        assert!(!asked.get());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_overlay_bounds_use_destination_monitor_scale() {
        let monitor_position = PhysicalPosition::new(1920, 0);
        let monitor_size = PhysicalSize::new(3840, 2160);

        assert_eq!(
            windows_overlay_bounds(
                monitor_position,
                monitor_size,
                1.5,
                1.0,
                OVERLAY_WIDTH,
                OVERLAY_HEIGHT,
                OverlayPosition::Bottom,
            ),
            (3600, 2025, 480, 75)
        );
        assert_eq!(
            windows_overlay_bounds(
                monitor_position,
                monitor_size,
                1.5,
                1.0,
                OVERLAY_WIDTH,
                OVERLAY_HEIGHT,
                OverlayPosition::Top,
            ),
            (3600, 6, 480, 75)
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_overlay_bounds_support_negative_monitor_origins() {
        assert_eq!(
            windows_overlay_bounds(
                PhysicalPosition::new(-2560, -200),
                PhysicalSize::new(2560, 1440),
                1.25,
                1.0,
                OVERLAY_STREAM_WIDTH,
                OVERLAY_STREAM_HEIGHT,
                OverlayPosition::Bottom,
            ),
            (-1530, 1040, 500, 150)
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_overlay_bounds_grow_with_text_scale_without_moving_the_anchored_edge() {
        let monitor_position = PhysicalPosition::new(-2560, -200);
        let monitor_size = PhysicalSize::new(2560, 1440);

        let (x, y, width, height) = windows_overlay_bounds(
            monitor_position,
            monitor_size,
            1.25,
            1.1,
            OVERLAY_STREAM_WIDTH,
            OVERLAY_STREAM_HEIGHT,
            OverlayPosition::Bottom,
        );
        // 400x120 logical at 1.25 DPI x 1.1 text, still centered horizontally.
        assert_eq!((x, y, width, height), (-1555, 1025, 550, 165));
        // Bottom edge unchanged from the 1.0 case above (1040 + 150).
        assert_eq!(y + height, 1190);

        let (_, top_y, _, _) = windows_overlay_bounds(
            monitor_position,
            monitor_size,
            1.25,
            1.1,
            OVERLAY_STREAM_WIDTH,
            OVERLAY_STREAM_HEIGHT,
            OverlayPosition::Top,
        );
        // Top offset rides the DPI scale alone, so the top edge doesn't move.
        assert_eq!(top_y, -195);
    }

    /// Two notices while the main thread is busy, as after two quick presses
    /// of "Remove Last Piece", each of which draws the tray again: the
    /// second one goes, too, once its time is over.
    #[test]
    fn a_notice_shown_late_by_a_busy_main_thread_still_goes() {
        use std::sync::{mpsc, Arc, Mutex};
        static SHOWS: AtomicU64 = AtomicU64::new(0);
        let (queue, main) = mpsc::channel::<OnMain>();
        let hidden = Arc::new(Mutex::new(Vec::new()));
        for notice in ["first", "second"] {
            let (queue, hidden) = (queue.clone(), hidden.clone());
            show_for(
                move |work| queue.send(work).expect("the main thread"),
                &SHOWS,
                Duration::from_millis(200),
                || {
                    SHOWS.fetch_add(1, Ordering::SeqCst);
                },
                move || hidden.lock().unwrap().push(notice),
            );
        }
        drop(queue);
        // The main thread, free again, until nothing can come any more.
        for work in main {
            work();
        }
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(*hidden.lock().unwrap(), ["second"]);
    }
}
