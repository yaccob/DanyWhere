//! DanyWhere: the app's own windows as Tauri's: how each is made and shown,
//! its size, its title bar and its place on a screen. Which window shows
//! what is `app_ports::windows`' (`danywhere_core::places`).

#[cfg(target_os = "macos")]
use crate::cli::CliArgs;
use danywhere_core::app_windows::{self, AppWindow, OwnWindow};
use danywhere_core::window_fit::{self, Rect, Screen};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalRect, PhysicalSize};

/// The opening page size of a window of the app's own, in logical pixels:
/// room for History's list beside an entry, and for a page of the settings
/// beside the sidebar. A screen too small for it gets a smaller window
/// ([`fit`]), never below [`WINDOW_MIN_SIZE`].
pub const WINDOW_OPENING_SIZE: (f64, f64) = (960.0, 680.0);

/// The smallest page size of a window of the app's own, in logical pixels.
pub const WINDOW_MIN_SIZE: (f64, f64) = (720.0, 600.0);

/// The manual window's: narrower, so that it finds room beside the settings
/// on a small screen; its chapters are behind a button then.
pub const MANUAL_MIN_SIZE: (f64, f64) = (480.0, 480.0);

/// The editor window's, and what it opens with: a sheet beside the
/// application one writes for.
pub const EDITOR_MIN_SIZE: (f64, f64) = (360.0, 280.0);
pub const EDITOR_OPENING_SIZE: (f64, f64) = (640.0, 520.0);

/// The smallest page size of `window`, in logical pixels.
fn min_size(window: AppWindow) -> (f64, f64) {
    match window {
        AppWindow::Main | AppWindow::Settings => WINDOW_MIN_SIZE,
        AppWindow::Manual => MANUAL_MIN_SIZE,
        AppWindow::Editor => EDITOR_MIN_SIZE,
    }
}

/// The page size `window` opens with, in logical pixels.
fn opening_size(window: AppWindow) -> (f64, f64) {
    match window {
        AppWindow::Main | AppWindow::Settings | AppWindow::Manual => WINDOW_OPENING_SIZE,
        AppWindow::Editor => EDITOR_OPENING_SIZE,
    }
}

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

/// How high the title bar inside a window's inner size is, in logical
/// pixels, as the start measured it on the main window (macOS; 0 elsewhere):
/// the same for every window, kept in Tauri's state.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TitleBar(pub(crate) f64);

/// The builder of a window of the app's own, the same for each: its sizes,
/// and in the portable version WebView2's cache in the folder Data (every
/// window of a process has to name the same one).
pub(crate) fn builder<'a>(
    app: &'a AppHandle,
    window: AppWindow,
    title: &str,
) -> tauri::WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let (min_width, min_height) = min_size(window);
    let (width, height) = opening_size(window);
    let builder =
        tauri::WebviewWindowBuilder::new(app, window.label(), tauri::WebviewUrl::App("/".into()))
            .title(title)
            .inner_size(width, height)
            .min_inner_size(min_width, min_height)
            .resizable(true)
            .maximizable(true)
            .visible(false);
    match crate::portable::data_dir() {
        Some(data_dir) => builder.data_directory(data_dir.join("webview")),
        None => builder,
    }
}

/// What a window of the app's own gets once it is made, before it shows.
/// `bar`: how high macOS's title bar is, which it draws inside the inner
/// size; the window and its smallest size grow to fit it.
pub(crate) fn finish(app: &AppHandle, window: &tauri::WebviewWindow, which: AppWindow, bar: f64) {
    if bar > 0.0 {
        let (min_width, min_height) = min_size(which);
        let (width, height) = opening_size(which);
        let _ = window.set_min_size(Some(tauri::LogicalSize::new(min_width, min_height + bar)));
        let _ = window.set_size(tauri::LogicalSize::new(width, height + bar));
    }

    // Disable WebView2 browser accelerators (F5, F6, Ctrl+F, F12, ...).
    // A settings window has no use for them, and pressing F6 while
    // recording a shortcut was reported to turn the whole window white
    // (cjpais/Handy#1940), likely by triggering WebView2 focus cycling.
    // DevTools stays enabled; only the F12 accelerator is lost.
    #[cfg(target_os = "windows")]
    {
        let _ = window.with_webview(|webview| unsafe {
            use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
            use windows::core::Interface;

            let result = webview
                .controller()
                .CoreWebView2()
                .and_then(|core| core.Settings())
                .and_then(|settings| settings.cast::<ICoreWebView2Settings3>())
                .and_then(|settings| settings.SetAreBrowserAcceleratorKeysEnabled(false));

            if let Err(error) = result {
                log::warn!("Failed to disable WebView2 browser accelerators: {error}");
            }
        });
    }

    super::window_zoom::apply(app, window);

    // Apply the persisted appearance theme to the native title bar before
    // the window is shown, so it matches the in-app palette without a flash
    // of the wrong theme. See `apply_window_theme` for what this does per
    // platform.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    crate::shortcut::apply_window_theme(app, crate::settings_store::get_settings(app).theme);
}

/// Makes the main window at the app's start, hidden, on the main thread.
/// Built by the app rather than by its configuration, so that the portable
/// version can say where WebView2 keeps its data.
pub(crate) fn make(app: &AppHandle) -> tauri::Result<()> {
    let title = danywhere_core::variant::main_window_title(&app.package_info().name);
    let window = builder(app, AppWindow::Main, &title).build()?;
    #[cfg(target_os = "macos")]
    let bar = measure_title_bar(&window);
    #[cfg(not(target_os = "macos"))]
    let bar = 0.0;
    app.manage(TitleBar(bar));
    #[cfg(target_os = "macos")]
    super::window_space::watch(app);
    finish(app, &window, AppWindow::Main, bar);
    if bar > 0.0 {
        let _ = window.center();
    }
    Ok(())
}

/// Shows the main window as the person asked for it (a click in a notice,
/// an update's news): a use of the window, which holds a restart for a
/// package replaced on disk off for a while.
pub(crate) fn show_main_window(app: &AppHandle) {
    super::windows::opened_by_person(app);
    show_main_window_by_app(app);
}

/// Shows the main window as DanyWhere does by itself (at the start, for a
/// permission or an offer the page asks for): nobody opened it.
pub(crate) fn show_main_window_by_app(app: &AppHandle) {
    if !show(app, AppWindow::Main) {
        log::error!(
            "Main window not found. Webview labels: {:?}",
            app.webview_windows().keys().collect::<Vec<_>>()
        );
    }
}

/// Shows a window of the app's own in front, with the focus; whether there
/// is one yet.
pub(crate) fn show(app: &AppHandle, window: AppWindow) -> bool {
    let Some(shown) = app.get_webview_window(window.label()) else {
        return false;
    };
    log::info!("Showing the window {}", window.label());
    // DanyWhere: a window the person is looking at stays where it is,
    // as does a maximized or full-screen one; any other coming from
    // hidden or minimized is fitted into a screen's free part first,
    // after `unminimize` gave back its real place and state.
    let looked_at = on_screen(app, window);
    super::window_space::come(app, &shown);
    if let Err(e) = shown.unminimize() {
        log::error!("Failed to unminimize webview window: {}", e);
    }
    let state = window_fit::WindowState {
        looked_at,
        // A state the system doesn't tell counts as the one that leaves
        // the window alone.
        maximized: shown.is_maximized().unwrap_or(true),
        full_screen: shown.is_fullscreen().unwrap_or(true),
    };
    let placed = window_fit::fits_before_showing(state)
        .then(|| fit(app, &shown, window))
        .flatten();
    if let Err(e) = shown.show() {
        log::error!("Failed to show webview window: {}", e);
    }
    // X11: a window manager may choose a new window's place itself as it
    // first shows it, and takes ours from then on.
    #[cfg(target_os = "linux")]
    if let (AppWindow::Manual, Some((x, y))) = (window, placed) {
        let _ = shown.set_position(tauri::LogicalPosition::new(x, y));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = placed;
    if let Err(e) = shown.set_focus() {
        log::error!("Failed to focus webview window: {}", e);
    }
    #[cfg(target_os = "macos")]
    super::window_space::arrived(app, &shown);
    super::window_close::show_in_dock(app, true);
    super::windows::shown(app, window);
    true
}

/// The labels of the app's own windows there are now, shown or not
/// (`danywhere_core::app_windows`): never the recording overlay.
pub(crate) fn own_labels(app: &AppHandle) -> Vec<String> {
    app.webview_windows()
        .into_keys()
        .filter(|label| app_windows::is_own(label))
        .collect()
}

/// The app's own windows as the system shows them now. Asked off the main
/// thread it waits for it.
pub(crate) fn own_windows(app: &AppHandle) -> Vec<OwnWindow> {
    app.webview_windows()
        .into_iter()
        .filter(|(label, _)| app_windows::is_own(label))
        .map(|(label, window)| own_window(label, &window))
        .collect()
}

/// `window` as the system shows it now.
fn own_window(label: String, window: &tauri::WebviewWindow) -> OwnWindow {
    OwnWindow {
        label,
        visible: window.is_visible().unwrap_or(false),
        minimized: window.is_minimized().unwrap_or(false),
        focused: window.is_focused().unwrap_or(false),
    }
}

/// Whether `window` is on the screen now (`OwnWindow::on_screen`).
pub(crate) fn on_screen(app: &AppHandle, window: AppWindow) -> bool {
    app.get_webview_window(window.label())
        .is_some_and(|shown| own_window(window.label().to_string(), &shown).on_screen())
}

/// Whether the person has a window of DanyWhere's in front, whichever.
pub(crate) fn any_in_front(app: &AppHandle) -> bool {
    app_windows::in_front(&own_windows(app))
}

/// Choose the macOS activation policy the process *launches* with.
///
/// Must run between `build()` and `run()`: that is the only point where
/// `App::set_activation_policy` sets tao's initial policy, which
/// `applicationDidFinishLaunching` then applies directly. Calling the
/// `AppHandle` variant from `setup` (which Tauri runs on `RunEvent::Ready`,
/// i.e. after launch) is instead a runtime Regular → Accessory demotion of an
/// already-activated foreground app — the transition Apple documents as
/// unreliable, and what left a Dock icon behind for start-hidden and
/// login-item launches on macOS 26+ (#1787). Launching as Accessory avoids the
/// transition entirely; showing the window later promotes to Regular, which is
/// the supported direction.
///
/// Mirrors the show-window decision in `setup`: the app launches without a
/// Dock icon only when it will start hidden (setting or `--start-hidden`), a
/// tray icon is available (setting and not `--no-tray`) and the person didn't
/// choose the Dock for good (`danywhere_core::window_close::in_dock`). With no
/// tray the Dock icon stays as the only way back into the app (#903). Headless
/// one-shot runs are left alone.
#[cfg(target_os = "macos")]
pub(crate) fn apply_startup_activation_policy(app: &mut tauri::App, headless_mode: bool) {
    if headless_mode {
        return;
    }

    let cli_args = app.state::<CliArgs>().inner().clone();
    let settings = crate::settings_store::get_settings(app.handle());

    let should_hide = cli_args.starts_hidden(settings.start_hidden);
    let tray_available = super::window_close::tray_icon_on(app.handle(), &settings);
    let window_opens = !should_hide || !tray_available;

    if !danywhere_core::window_close::in_dock(settings.show_in_dock, tray_available, window_opens) {
        log::info!("Starting hidden with tray available: launching as Accessory (no Dock icon)");
        app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    }
}

#[allow(unused_variables)]
pub(crate) fn should_force_show_permissions_window(app: &AppHandle) -> bool {
    #[cfg(target_os = "windows")]
    {
        let model_manager =
            app.state::<std::sync::Arc<danywhere_transcription::model::ModelManager>>();
        let has_downloaded_models = model_manager
            .get_available_models()
            .iter()
            .any(|model| model.is_downloaded);

        if !has_downloaded_models {
            return false;
        }

        let status = crate::commands::audio::get_windows_microphone_permission_status();
        if status.supported
            && status.overall_access == crate::commands::audio::PermissionAccess::Denied
        {
            log::info!(
                "Windows microphone permissions are denied; forcing main window visible for onboarding"
            );
            return true;
        }
    }

    false
}

/// DanyWhere: whether this system's windows and screens are compared in
/// physical pixels (Windows, where each screen keeps its own pixels and a
/// window moves between them as one) or in points (macOS and Linux, where tao
/// multiplies each screen's origin and size in points by that screen's scale;
/// see `overlay::monitor_bounds`).
const PHYSICAL_SPACE: bool = cfg!(target_os = "windows");

/// A screen's free part (`work_area`: without taskbar, Dock, menu bar or
/// panels, as the system reports it) in the rule's space.
fn screen_in_space(work_area: &PhysicalRect<i32, u32>, scale: f64, physical: bool) -> Screen {
    let divisor = if physical || scale <= 0.0 { 1.0 } else { scale };
    Screen {
        free: Rect::new(
            work_area.position.x as f64 / divisor,
            work_area.position.y as f64 / divisor,
            work_area.size.width as f64 / divisor,
            work_area.size.height as f64 / divisor,
        ),
        scale: if physical { scale } else { 1.0 },
    }
}

/// What the system tells of the borders it doesn't draw: on Windows the
/// outer rectangle (`GetWindowRect`, tao's outer place and size) holds
/// invisible borders to grip for resizing, about 7 pixels left, right and
/// below at 100 %, which may lie under the taskbar or beside the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
// Each system builds only some of the variants; all are tested on every
// system.
#[allow(dead_code)]
enum InvisibleBorders {
    /// The system has none (macOS, Linux).
    None,
    /// The outer rectangle and the visible one inside it (DWM's extended
    /// frame bounds), each as left, top, right and bottom in physical pixels.
    Measured { outer: [i32; 4], visible: [i32; 4] },
    /// The system has them, but couldn't say how wide they are.
    Unmeasured,
}

/// The invisible part of the outer rectangle on each side, in the rule's
/// space.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Margins {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

/// What the window is now, in the rule's space: its outer place (`None` where
/// the system doesn't tell it, as on Wayland), its outer size, the frame
/// around its inner size in logical pixels, and the invisible borders of its
/// outer rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
struct WindowNow {
    place: Option<(f64, f64)>,
    outer: (f64, f64),
    frame_logical: (f64, f64),
    invisible: Margins,
}

fn window_in_space(
    position: Option<PhysicalPosition<i32>>,
    outer: PhysicalSize<u32>,
    inner: PhysicalSize<u32>,
    scale: f64,
    physical: bool,
    borders: InvisibleBorders,
) -> WindowNow {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let divisor = if physical { 1.0 } else { scale };
    WindowNow {
        place: position.map(|p| (p.x as f64 / divisor, p.y as f64 / divisor)),
        outer: (outer.width as f64 / divisor, outer.height as f64 / divisor),
        frame_logical: (
            outer.width.saturating_sub(inner.width) as f64 / scale,
            outer.height.saturating_sub(inner.height) as f64 / scale,
        ),
        invisible: invisible_margins(borders, outer, inner, divisor),
    }
}

/// The invisible borders in the rule's space (`divisor` turns physical pixels
/// into it). A visible rectangle that reaches past the outer one on a side
/// counts as none there. Where the system couldn't measure them, they are
/// taken as half the frame's width left, right and below, as wide as a
/// window's invisible border and its one visible pixel: what shows may then
/// be off by that pixel, and a snapped window isn't moved.
fn invisible_margins(
    borders: InvisibleBorders,
    outer: PhysicalSize<u32>,
    inner: PhysicalSize<u32>,
    divisor: f64,
) -> Margins {
    let px = |value: i32| value.max(0) as f64 / divisor;
    match borders {
        InvisibleBorders::None => Margins::default(),
        InvisibleBorders::Measured { outer, visible } => Margins {
            left: px(visible[0] - outer[0]),
            top: px(visible[1] - outer[1]),
            right: px(outer[2] - visible[2]),
            bottom: px(outer[3] - visible[3]),
        },
        InvisibleBorders::Unmeasured => {
            let side = outer.width.saturating_sub(inner.width) as f64 / 2.0 / divisor;
            Margins {
                left: side,
                top: 0.0,
                right: side,
                bottom: side,
            }
        }
    }
}

/// What to change about the window, in the rule's space: its outer place
/// and its inner size, each `None` where it stays.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fitting {
    place: Option<(f64, f64)>,
    inner: Option<(f64, f64)>,
}

impl Fitting {
    const NONE: Fitting = Fitting {
        place: None,
        inner: None,
    };
}

/// What shows of the window `now`: its outer rectangle without the invisible
/// borders; `None` where its place isn't known.
fn shown_rect(now: &WindowNow) -> Option<Rect> {
    let invisible = now.invisible;
    now.place.map(|(x, y)| {
        Rect::new(
            x + invisible.left,
            y + invisible.top,
            (now.outer.0 - invisible.left - invisible.right).max(0.0),
            (now.outer.1 - invisible.top - invisible.bottom).max(0.0),
        )
    })
}

/// Asks `window_fit::beside` where the window `now` goes beside `anchor`,
/// another window of the app's own, as [`fitting`] asks where it fits; `None`
/// where it stays. A window the system hasn't laid out yet has no place and no
/// frame of its own: it gets one like `anchor`'s.
fn beside(
    now: WindowNow,
    anchor: &WindowNow,
    min_inner: (f64, f64),
    screens: &[Screen],
    primary: usize,
) -> Option<Fitting> {
    let anchor_rect = shown_rect(anchor)?;
    let scale = screens[window_fit::screen_for(&anchor_rect, screens, primary)?].scale;
    let now = if now.place.is_some() {
        now
    } else {
        WindowNow {
            outer: (
                now.outer.0 + anchor.frame_logical.0 * scale,
                now.outer.1 + anchor.frame_logical.1 * scale,
            ),
            frame_logical: anchor.frame_logical,
            invisible: anchor.invisible,
            ..now
        }
    };
    let across = now.invisible.left + now.invisible.right;
    let down = now.invisible.top + now.invisible.bottom;
    let shown = (now.outer.0 - across, now.outer.1 - down);
    let min_shown = (
        min_inner.0 + now.frame_logical.0 - across / scale,
        min_inner.1 + now.frame_logical.1 - down / scale,
    );
    let place = shown_rect(&now).map(|rect| (rect.x, rect.y));
    let result = window_fit::beside(
        (place, shown.0, shown.1),
        &anchor_rect,
        min_shown,
        screens,
        primary,
    )?;
    Some(Fitting {
        place: Some((result.x - now.invisible.left, result.y - now.invisible.top)),
        inner: ((result.width, result.height) != shown).then_some((
            result.width + across - now.frame_logical.0 * scale,
            result.height + down - now.frame_logical.1 * scale,
        )),
    })
}

/// Asks `window_fit::fit` with what shows of the window now (its outer
/// rectangle without the invisible borders) and its smallest inner size
/// (`min_inner`, logical pixels); the outer place and the inner size it
/// returns have the borders added back. A window whose place nobody can tell
/// (Wayland, where the compositor places it) is fitted by its size alone, as
/// if it stood in the main screen's upper left corner, and isn't moved.
fn fitting(now: WindowNow, min_inner: (f64, f64), screens: &[Screen], primary: usize) -> Fitting {
    let unchanged = Fitting::NONE;
    let invisible = now.invisible;
    let origin = match now.place {
        Some((x, y)) => (x + invisible.left, y + invisible.top),
        None => match screens.get(primary).or(screens.first()) {
            Some(screen) => (screen.free.x, screen.free.y),
            None => return unchanged,
        },
    };
    let across = invisible.left + invisible.right;
    let down = invisible.top + invisible.bottom;
    let wanted = Rect::new(
        origin.0,
        origin.1,
        (now.outer.0 - across).max(0.0),
        (now.outer.1 - down).max(0.0),
    );
    let Some(index) = window_fit::screen_for(&wanted, screens, primary) else {
        return unchanged;
    };
    let scale = screens[index].scale;
    // The rule's smallest size is in logical pixels; the borders are in its
    // space, at this screen's scale.
    let min_shown = (
        (min_inner.0 + now.frame_logical.0 - across / scale).max(0.0),
        (min_inner.1 + now.frame_logical.1 - down / scale).max(0.0),
    );
    let result = window_fit::fit(wanted, min_shown, screens, primary);
    Fitting {
        place: (now.place.is_some() && (result.x, result.y) != (wanted.x, wanted.y))
            .then_some((result.x - invisible.left, result.y - invisible.top)),
        inner: (result.width != wanted.width || result.height != wanted.height).then_some((
            result.width + across - now.frame_logical.0 * scale,
            result.height + down - now.frame_logical.1 * scale,
        )),
    }
}

/// The window's invisible borders as Windows tells them: the outer
/// rectangle (`GetWindowRect`, as tao's outer place and size) and the visible
/// one (`DWMWA_EXTENDED_FRAME_BOUNDS`), both in physical pixels, since the
/// app is aware of each screen's scale.
#[cfg(windows)]
fn invisible_borders(window: &tauri::WebviewWindow) -> InvisibleBorders {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

    let Ok(hwnd) = window.hwnd() else {
        return InvisibleBorders::Unmeasured;
    };
    let mut outer = RECT::default();
    let mut visible = RECT::default();
    // SAFETY: `hwnd` is the live window; both calls only write the RECT
    // they are handed, whose size is passed along.
    let measured = unsafe {
        GetWindowRect(hwnd, &mut outer).is_ok()
            && DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&mut visible as *mut RECT).cast(),
                std::mem::size_of::<RECT>() as u32,
            )
            .is_ok()
    };
    if !measured {
        return InvisibleBorders::Unmeasured;
    }
    InvisibleBorders::Measured {
        outer: [outer.left, outer.top, outer.right, outer.bottom],
        visible: [visible.left, visible.top, visible.right, visible.bottom],
    }
}

/// macOS and Linux draw no borders they don't show.
#[cfg(not(windows))]
fn invisible_borders(_window: &tauri::WebviewWindow) -> InvisibleBorders {
    InvisibleBorders::None
}

/// The window's outer place and size as the system tells them, or, for a
/// window it hasn't laid out yet, its inner size and no place: on Linux GTK
/// lays a window out as it first shows it, and until then tao reports an
/// outer size of 0 × 0 at (0, 0) beside the inner size the window opens in.
/// The system then places it as it shows it.
fn outer_as_laid_out(
    place: Option<PhysicalPosition<i32>>,
    outer: PhysicalSize<u32>,
    inner: PhysicalSize<u32>,
) -> (Option<PhysicalPosition<i32>>, PhysicalSize<u32>) {
    if outer.width < inner.width || outer.height < inner.height {
        (None, inner)
    } else {
        (place, outer)
    }
}

/// `window` as the system tells it now, in the rule's space.
fn as_told(window: &tauri::WebviewWindow) -> Option<WindowNow> {
    let (Ok(outer), Ok(inner), Ok(scale)) = (
        window.outer_size(),
        window.inner_size(),
        window.scale_factor(),
    ) else {
        return None;
    };
    let (place, outer) = outer_as_laid_out(window.outer_position().ok(), outer, inner);
    Some(window_in_space(
        place,
        outer,
        inner,
        scale,
        PHYSICAL_SPACE,
        invisible_borders(window),
    ))
}

/// The window the manual is read beside: the settings, else History, where
/// it is on the screen and its place is known. Wayland tells no place, and
/// takes none.
fn read_beside(app: &AppHandle) -> Option<WindowNow> {
    #[cfg(target_os = "linux")]
    if danywhere_platform::utils::is_wayland() {
        return None;
    }
    [AppWindow::Settings, AppWindow::Main]
        .into_iter()
        .find(|window| on_screen(app, *window))
        .and_then(|window| as_told(&app.get_webview_window(window.label())?))
}

/// Fits a window into the free part of a screen before it is shown
/// (`danywhere_core::window_fit`): at the start, as it is made, and when it
/// comes back from the tray or the Dock; the manual beside the settings.
/// Returns the place it was given, if any. Nothing happens where the system
/// tells no screens.
fn fit(app: &AppHandle, window: &tauri::WebviewWindow, which: AppWindow) -> Option<(f64, f64)> {
    let monitors = match window.available_monitors() {
        Ok(monitors) if !monitors.is_empty() => monitors,
        _ => return None,
    };
    let now = as_told(window)?;
    let primary_monitor = window.primary_monitor().ok().flatten();
    let primary = primary_monitor
        .and_then(|main| {
            monitors
                .iter()
                .position(|m| m.position() == main.position() && m.size() == main.size())
        })
        .unwrap_or(0);
    let screens: Vec<Screen> = monitors
        .iter()
        .map(|m| screen_in_space(m.work_area(), m.scale_factor(), PHYSICAL_SPACE))
        .collect();
    let bar = app.try_state::<TitleBar>().map_or(0.0, |bar| bar.0);
    let (min_width, min_height) = min_size(which);
    let min = (min_width, min_height + bar);
    let fitting = (which == AppWindow::Manual)
        .then(|| read_beside(app))
        .flatten()
        .and_then(|anchor| beside(now, &anchor, min, &screens, primary))
        .unwrap_or_else(|| fitting(now, min, &screens, primary));
    // Only the numbers of the window and the screens, which hold nothing of
    // the person's.
    if fitting != Fitting::NONE {
        log::info!(
            "Window {} fitted into a screen's free part: {:?} of {} screen(s), was {:?}",
            window.label(),
            fitting,
            screens.len(),
            now
        );
    }
    if let Some((width, height)) = fitting.inner {
        let result = if PHYSICAL_SPACE {
            window.set_size(tauri::PhysicalSize::new(
                width.round() as u32,
                height.round() as u32,
            ))
        } else {
            window.set_size(tauri::LogicalSize::new(width, height))
        };
        if let Err(e) = result {
            log::warn!("Failed to fit the window's size: {e}");
        }
    }
    if let Some((x, y)) = fitting.place {
        let result = if PHYSICAL_SPACE {
            window.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32))
        } else {
            window.set_position(tauri::LogicalPosition::new(x, y))
        };
        if let Err(e) = result {
            log::warn!("Failed to fit the window's place: {e}");
        }
    }
    fitting.place
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The settings as Linux and macOS tell them: 960 × 680 with a title bar
    /// of 28 at `x`, 100.
    fn settings_at(x: f64) -> WindowNow {
        WindowNow {
            place: Some((x, 100.0)),
            outer: (960.0, 708.0),
            frame_logical: (0.0, 28.0),
            invisible: Margins::default(),
        }
    }

    fn screen(width: f64, scale: f64) -> [Screen; 1] {
        [Screen {
            free: Rect::new(0.0, 0.0, width, 1000.0 * scale),
            scale,
        }]
    }

    #[test]
    fn the_manual_opens_beside_the_settings_and_is_narrowed_to_the_room_there() {
        // Never shown yet: no place, no frame.
        let fresh = WindowNow {
            place: None,
            outer: WINDOW_OPENING_SIZE,
            frame_logical: (0.0, 0.0),
            invisible: Margins::default(),
        };
        let opens = |width| {
            beside(
                fresh,
                &settings_at(0.0),
                MANUAL_MIN_SIZE,
                &screen(width, 1.0),
                0,
            )
        };
        assert_eq!(
            opens(1920.0),
            Some(Fitting {
                place: Some((960.0, 100.0)),
                inner: None
            })
        );
        assert_eq!(
            opens(1600.0),
            Some(Fitting {
                place: Some((960.0, 100.0)),
                inner: Some((640.0, 680.0))
            })
        );
        // Without room it keeps the smallest size.
        assert_eq!(opens(1000.0).unwrap().inner, Some((480.0, 680.0)));
    }

    #[test]
    fn the_manual_opened_again_stays_where_it_covers_no_settings() {
        let at = |x| WindowNow {
            place: Some((x, 100.0)),
            ..settings_at(0.0)
        };
        let again = |x| {
            beside(
                at(x),
                &settings_at(0.0),
                MANUAL_MIN_SIZE,
                &screen(2000.0, 1.0),
                0,
            )
        };
        assert_eq!(again(1000.0), None);
        assert_eq!(again(28.0).unwrap().place, Some((960.0, 100.0)));
        let unknown = WindowNow {
            place: None,
            ..settings_at(0.0)
        };
        assert_eq!(
            beside(at(0.0), &unknown, MANUAL_MIN_SIZE, &screen(2000.0, 1.0), 0),
            None,
            "the settings' place isn't told"
        );
    }

    /// Windows at 150 %: the windows touch as they show, their invisible
    /// borders lie over each other.
    #[test]
    fn the_manual_touches_the_settings_as_both_show_on_windows() {
        let invisible = Margins {
            left: 11.0,
            top: 0.0,
            right: 11.0,
            bottom: 11.0,
        };
        let settings = WindowNow {
            place: Some((-11.0, 0.0)),
            outer: (1464.0, 1077.0),
            frame_logical: (16.0, 38.0),
            invisible,
        };
        let manual = WindowNow {
            place: Some((30.0, 30.0)),
            ..settings
        };
        let fitting = beside(manual, &settings, MANUAL_MIN_SIZE, &screen(2560.0, 1.5), 0).unwrap();
        // The settings show from 0 to 1442.
        assert_eq!(fitting.place, Some((1442.0 - 11.0, 0.0)));
        // 1118 are left, with 22 of invisible borders and 24 of frame.
        assert_eq!(fitting.inner, Some((1118.0 + 22.0 - 24.0, 1077.0 - 57.0)));
    }

    fn work_area(x: i32, y: i32, width: u32, height: u32) -> PhysicalRect<i32, u32> {
        PhysicalRect {
            position: PhysicalPosition::new(x, y),
            size: PhysicalSize::new(width, height),
        }
    }

    /// The window as it opens, at `place`, with `frame` around its page on a
    /// screen of 100 %, fitted into `free`: its outer place and its page's
    /// size as they are then.
    fn opened(
        place: (i32, i32),
        frame: (u32, u32),
        free: PhysicalRect<i32, u32>,
    ) -> ((f64, f64), (f64, f64)) {
        let (width, height) = WINDOW_OPENING_SIZE;
        let now = window_in_space(
            Some(PhysicalPosition::new(place.0, place.1)),
            PhysicalSize::new(width as u32 + frame.0, height as u32 + frame.1),
            PhysicalSize::new(width as u32, height as u32),
            1.0,
            true,
            InvisibleBorders::None,
        );
        let screens = [screen_in_space(&free, 1.0, true)];
        let fitting = fitting(now, WINDOW_MIN_SIZE, &screens, 0);
        (
            fitting
                .place
                .unwrap_or((f64::from(place.0), f64::from(place.1))),
            fitting.inner.unwrap_or(WINDOW_OPENING_SIZE),
        )
    }

    #[test]
    fn window_opens_larger_than_its_smallest_size() {
        assert_eq!(WINDOW_OPENING_SIZE, (960.0, 680.0));
        assert_eq!(WINDOW_MIN_SIZE, (720.0, 600.0));
    }

    #[test]
    fn window_opens_in_its_full_size_where_the_screen_has_the_room() {
        // 1366 × 768 with a taskbar of 48: 976 × 719 with its frame, moved up
        // above the taskbar.
        assert_eq!(
            opened((195, 24), (16, 39), work_area(0, 0, 1366, 720)),
            ((195.0, 1.0), (960.0, 680.0))
        );
    }

    #[test]
    fn window_opens_smaller_on_a_small_screen_never_below_its_smallest_size() {
        // 1024 × 700 free: as high as the free part, as wide as it opens.
        assert_eq!(
            opened((24, 0), (16, 39), work_area(0, 0, 1024, 700)),
            ((24.0, 0.0), (960.0, 661.0))
        );
        // 800 × 640 free: as wide and as high as the free part.
        assert_eq!(
            opened((0, 0), (16, 39), work_area(0, 0, 800, 640)),
            ((0.0, 0.0), (784.0, 601.0))
        );
        // 640 × 480 free: the smallest size, its upper left corner showing.
        assert_eq!(
            opened((-160, -100), (16, 39), work_area(0, 0, 640, 480)),
            ((0.0, 0.0), (720.0, 600.0))
        );
    }

    #[test]
    fn window_not_laid_out_yet_is_fitted_by_the_size_it_opens_in() {
        // Linux before the first show: outside 0 × 0 at (0, 0), inside the
        // size it opens in. On 900 × 640 it becomes that large, and the
        // system places it.
        for scale in [1.0, 2.0] {
            let px = |points: f64| (points * scale) as u32;
            let inner = PhysicalSize::new(px(WINDOW_OPENING_SIZE.0), px(WINDOW_OPENING_SIZE.1));
            let (place, outer) = outer_as_laid_out(
                Some(PhysicalPosition::new(0, 0)),
                PhysicalSize::new(0, 0),
                inner,
            );
            let now = window_in_space(place, outer, inner, scale, false, InvisibleBorders::None);
            let free = work_area(0, 27, px(900.0), px(640.0));
            let screens = [screen_in_space(&free, scale, false)];
            assert_eq!(
                fitting(now, WINDOW_MIN_SIZE, &screens, 0),
                Fitting {
                    place: None,
                    inner: Some((900.0, 640.0))
                },
                "at {scale}"
            );
        }
    }

    #[test]
    fn window_laid_out_keeps_its_outer_place_and_size() {
        let place = Some(PhysicalPosition::new(30, 40));
        // Without a frame (macOS, Wayland) and with one (Windows, X11).
        for (outer, inner) in [((720, 628), (720, 628)), ((976, 719), (960, 680))] {
            let outer = PhysicalSize::new(outer.0, outer.1);
            let inner = PhysicalSize::new(inner.0, inner.1);
            assert_eq!(outer_as_laid_out(place, outer, inner), (place, outer));
        }
    }

    #[test]
    fn window_report_from_windows_is_moved_above_the_taskbar_and_not_resized() {
        // Windows at 1024 × 768, 100 %: the window from x 130, y 129 to x 866,
        // y 768, the taskbar from y 720 on.
        let screens = [screen_in_space(&work_area(0, 0, 1024, 720), 1.0, true)];
        let now = window_in_space(
            Some(PhysicalPosition::new(130, 129)),
            PhysicalSize::new(736, 639),
            PhysicalSize::new(720, 600),
            1.0,
            true,
            InvisibleBorders::None,
        );
        let fitting = fitting(now, WINDOW_MIN_SIZE, &screens, 0);
        assert_eq!(
            fitting,
            Fitting {
                place: Some((130.0, 81.0)),
                inner: None
            }
        );
    }

    #[test]
    fn window_that_fits_is_not_touched() {
        let screens = [screen_in_space(&work_area(0, 0, 1920, 1040), 1.0, true)];
        let now = window_in_space(
            Some(PhysicalPosition::new(130, 129)),
            PhysicalSize::new(736, 639),
            PhysicalSize::new(720, 600),
            1.0,
            true,
            InvisibleBorders::None,
        );
        assert_eq!(
            fitting(now, WINDOW_MIN_SIZE, &screens, 0),
            Fitting {
                place: None,
                inner: None
            }
        );
    }

    #[test]
    fn window_on_a_retina_screen_is_compared_in_points() {
        // macOS: a 1440 × 900 point screen at 2, its menu bar 25 points and a
        // Dock of 70 at the bottom; tao reports both in pixels.
        let screens = [screen_in_space(&work_area(0, 50, 2880, 1610), 2.0, false)];
        assert_eq!(screens[0].free, Rect::new(0.0, 25.0, 1440.0, 805.0));
        assert_eq!(screens[0].scale, 1.0);
        // The window wants 720 × 628 at (360, 0): under the menu bar.
        let now = window_in_space(
            Some(PhysicalPosition::new(720, 0)),
            PhysicalSize::new(1440, 1256),
            PhysicalSize::new(1440, 1256),
            2.0,
            false,
            InvisibleBorders::None,
        );
        assert_eq!(
            fitting(now, (720.0, 628.0), &screens, 0),
            Fitting {
                place: Some((360.0, 25.0)),
                inner: None
            }
        );
    }

    #[test]
    fn window_too_tall_at_150_percent_is_made_smaller_by_its_inner_size() {
        // Windows: 1366 × 768 at 150 %, a taskbar of 48 physical pixels; a
        // window from a larger screen, its frame 16 × 39 logical.
        let screens = [screen_in_space(&work_area(0, 0, 1366, 720), 1.5, true)];
        let now = window_in_space(
            Some(PhysicalPosition::new(100, 40)),
            PhysicalSize::new(1104, 1000),
            PhysicalSize::new(1080, 941),
            1.5,
            true,
            InvisibleBorders::None,
        );
        assert_eq!(now.frame_logical, (16.0, 39.333333333333336));
        let fitting = fitting(now, WINDOW_MIN_SIZE, &screens, 0);
        // Its smallest outer height there is (600 + 39⅓) × 1.5 = 959 > 720:
        // the corner shows, the height is the smallest.
        assert_eq!(fitting.place, Some((100.0, 0.0)));
        let (width, height) = fitting.inner.expect("made smaller");
        assert_eq!(width, 1080.0);
        assert!((height - 900.0).abs() < 1e-9, "{height}");
    }

    #[test]
    fn window_without_a_known_place_is_fitted_by_its_size_alone() {
        // Wayland: no place, a screen of 1024 × 768 without panels known.
        let screens = [screen_in_space(&work_area(0, 0, 1024, 768), 1.0, false)];
        let now = window_in_space(
            None,
            PhysicalSize::new(1200, 900),
            PhysicalSize::new(1200, 900),
            1.0,
            false,
            InvisibleBorders::None,
        );
        assert_eq!(
            fitting(now, WINDOW_MIN_SIZE, &screens, 0),
            Fitting {
                place: None,
                inner: Some((1024.0, 768.0))
            }
        );
    }

    #[test]
    fn window_with_no_screens_told_is_not_touched() {
        let now = window_in_space(
            Some(PhysicalPosition::new(-5000, 0)),
            PhysicalSize::new(736, 639),
            PhysicalSize::new(720, 600),
            1.0,
            true,
            InvisibleBorders::None,
        );
        assert_eq!(
            fitting(now, WINDOW_MIN_SIZE, &[], 0),
            Fitting {
                place: None,
                inner: None
            }
        );
    }

    /// A window on Windows as tao and DWM tell it: its outer place and size,
    /// its inner size and the visible rectangle inside the outer one (left,
    /// top, right, bottom), all in physical pixels.
    fn windows_window(
        outer: (i32, i32, u32, u32),
        inner: (u32, u32),
        scale: f64,
        borders: Option<[i32; 4]>,
    ) -> WindowNow {
        let (x, y, width, height) = outer;
        window_in_space(
            Some(PhysicalPosition::new(x, y)),
            PhysicalSize::new(width, height),
            PhysicalSize::new(inner.0, inner.1),
            scale,
            true,
            match borders {
                Some(visible) => InvisibleBorders::Measured {
                    outer: [x, y, x + width as i32, y + height as i32],
                    visible,
                },
                None => InvisibleBorders::Unmeasured,
            },
        )
    }

    const UNCHANGED: Fitting = Fitting {
        place: None,
        inner: None,
    };

    #[test]
    fn window_snapped_to_the_left_half_at_100_percent_is_not_touched() {
        // 1920 × 1080, a taskbar of 48: Win+Left puts the outer rectangle at
        // x -7 and 7 pixels below the free part; what shows is the half.
        let screens = [screen_in_space(&work_area(0, 0, 1920, 1032), 1.0, true)];
        let now = windows_window(
            (-7, 0, 974, 1039),
            (958, 1000),
            1.0,
            Some([0, 0, 960, 1032]),
        );
        assert_eq!(fitting(now, WINDOW_MIN_SIZE, &screens, 0), UNCHANGED);
    }

    #[test]
    fn window_at_the_left_edge_at_100_percent_is_not_touched() {
        let screens = [screen_in_space(&work_area(0, 0, 1024, 720), 1.0, true)];
        let now = windows_window((-7, 50, 736, 639), (720, 600), 1.0, Some([0, 50, 722, 682]));
        assert_eq!(fitting(now, WINDOW_MIN_SIZE, &screens, 0), UNCHANGED);
    }

    #[test]
    fn window_really_under_the_taskbar_at_100_percent_shows_above_it() {
        // The report's window: what shows ends at y 761, the taskbar starts
        // at 720; only the invisible border may stay under it.
        let screens = [screen_in_space(&work_area(0, 0, 1024, 720), 1.0, true)];
        let now = windows_window(
            (130, 129, 736, 639),
            (720, 600),
            1.0,
            Some([137, 129, 859, 761]),
        );
        assert_eq!(
            fitting(now, WINDOW_MIN_SIZE, &screens, 0),
            Fitting {
                place: Some((130.0, 88.0)),
                inner: None
            }
        );
    }

    #[test]
    fn window_snapped_to_the_left_half_at_150_percent_is_not_touched() {
        // 1920 × 1080 at 150 %, a taskbar of 72: the borders are 11 pixels.
        let screens = [screen_in_space(&work_area(0, 0, 1920, 1008), 1.5, true)];
        let now = windows_window(
            (-11, 0, 982, 1019),
            (958, 960),
            1.5,
            Some([0, 0, 960, 1008]),
        );
        assert_eq!(fitting(now, WINDOW_MIN_SIZE, &screens, 0), UNCHANGED);
    }

    #[test]
    fn window_at_the_left_edge_at_150_percent_is_not_touched() {
        let screens = [screen_in_space(&work_area(0, 0, 1920, 1008), 1.5, true)];
        let now = windows_window(
            (-11, 20, 1104, 958),
            (1080, 900),
            1.5,
            Some([0, 20, 1082, 967]),
        );
        assert_eq!(fitting(now, WINDOW_MIN_SIZE, &screens, 0), UNCHANGED);
    }

    #[test]
    fn window_really_under_the_taskbar_at_150_percent_shows_above_it() {
        let screens = [screen_in_space(&work_area(0, 0, 1920, 1008), 1.5, true)];
        let now = windows_window(
            (200, 150, 1104, 958),
            (1080, 900),
            1.5,
            Some([211, 150, 1293, 1097]),
        );
        assert_eq!(
            fitting(now, WINDOW_MIN_SIZE, &screens, 0),
            Fitting {
                place: Some((200.0, 61.0)),
                inner: None
            }
        );
    }

    #[test]
    fn window_too_tall_is_made_smaller_by_what_shows() {
        // What shows is 893 high in a free part of 720: it becomes 720, the
        // outer rectangle 727 with the border below, the inner 727 − 39.
        let screens = [screen_in_space(&work_area(0, 0, 1024, 720), 1.0, true)];
        let now = windows_window(
            (100, 0, 900, 900),
            (884, 861),
            1.0,
            Some([107, 0, 993, 893]),
        );
        assert_eq!(
            fitting(now, WINDOW_MIN_SIZE, &screens, 0),
            Fitting {
                place: None,
                inner: Some((884.0, 688.0))
            }
        );
    }

    #[test]
    fn window_snapped_while_dwm_tells_nothing_is_not_touched() {
        // Without DWM's word the borders are taken as half the frame's
        // width, left, right and below: the overhang of a snapped window.
        let screens = [screen_in_space(&work_area(0, 0, 1920, 1032), 1.0, true)];
        let now = windows_window((-7, 0, 974, 1039), (958, 1000), 1.0, None);
        assert_eq!(fitting(now, WINDOW_MIN_SIZE, &screens, 0), UNCHANGED);
    }

    #[test]
    fn window_under_the_taskbar_while_dwm_tells_nothing_still_moves() {
        let screens = [screen_in_space(&work_area(0, 0, 1024, 720), 1.0, true)];
        let now = windows_window((130, 129, 736, 639), (720, 600), 1.0, None);
        assert_eq!(
            fitting(now, WINDOW_MIN_SIZE, &screens, 0),
            Fitting {
                place: Some((130.0, 89.0)),
                inner: None
            }
        );
    }
}
