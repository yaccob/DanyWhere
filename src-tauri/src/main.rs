// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use clap::Parser;
use danywhere_app_lib::CliArgs;

fn main() {
    // The keyboard library starts this program once more as its watchman, a
    // second process that gives the keyboard back when this one stands still;
    // in that process the call never returns. First, so that nothing of the
    // app runs there. Without it the library takes no keyboard on Linux, and
    // the shortcuts' keys reach the application in front too.
    #[cfg(target_os = "linux")]
    handy_keys::run_watchman_if_asked();

    // Let users pick GTK's display backend even inside the AppImage, whose
    // launch hook forces GDK_BACKEND=x11 over the user's own value (#1729,
    // #2034; hook workaround for tauri-apps/tauri#8541), and give the
    // AppImage native Wayland on a Wayland session, so the window follows the
    // compositor's scaling (yaccob/DanyWhere#1). Runs first so GTK never sees
    // the forced value.
    #[cfg(target_os = "linux")]
    danywhere_platform::utils::apply_handy_gdk_backend();

    danywhere_platform::webkit_renderer::apply();

    #[cfg(target_os = "windows")]
    {
        // Avoid overlay/capture layer crashes (#2049). Set before backend
        // initialization, preserving user overrides.
        if std::env::var_os("VK_LOADER_LAYERS_DISABLE").is_none()
            && !danywhere_core::env_vars::env_flag_enabled("DANYWHERE_KEEP_VULKAN_IMPLICIT_LAYERS")
        {
            std::env::set_var("VK_LOADER_LAYERS_DISABLE", "~implicit~");
        }
    }

    #[cfg(target_os = "linux")]
    danywhere_platform::utils::disable_gamescope_wsi_layer();

    let cli_args = CliArgs::parse();
    danywhere_app_lib::run(cli_args)
}
