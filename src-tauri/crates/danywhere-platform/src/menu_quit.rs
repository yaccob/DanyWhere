//! DanyWhere: quitting as the app menu's Quit does (⌘Q), for a caller that
//! isn't a person's key press, on macOS.
//!
//! ⌘Q reaches the app menu's Quit item from AppKit's event dispatch. The
//! item is DanyWhere's own (`danywhere_core::menu_bar`), whose action hands
//! the app a menu event; where the menu bar couldn't be put up it is Tauri's,
//! whose action, `terminate:`, ends the app through
//! `applicationWillTerminate:`, where tao hands the app `LoopDestroyed`
//! (Tauri's `RunEvent::Exit`). tao holds the lock of its event handler while
//! it runs a handler, and takes it again for `LoopDestroyed`, so `terminate:`
//! sent from inside a handler (a task of Tauri's `run_on_main_thread`, a menu
//! or tray event) never ends (`tests/menu_quit.rs`).

#[cfg(target_os = "macos")]
use objc2::MainThreadMarker;

/// The app's menu has no Quit item on ⌘Q: nothing was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoQuitItem;

impl std::fmt::Display for NoQuitItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the app menu has no Quit item on ⌘Q")
    }
}

impl std::error::Error for NoQuitItem {}

/// Sends the action of the app menu's item on ⌘Q, as a press of ⌘Q does,
/// from the main run loop once the caller's turn on the main thread is over;
/// callable from inside any handler of the event loop.
#[cfg(target_os = "macos")]
pub fn quit_as_the_menu_does(mtm: MainThreadMarker) -> Result<(), NoQuitItem> {
    use objc2_app_kit::{NSApplication, NSEventModifierFlags};

    use objc2_foundation::NSRunLoop;

    let menu = NSApplication::sharedApplication(mtm)
        .mainMenu()
        .ok_or(NoQuitItem)?;
    let item =
        crate::app_menu::item_on(&menu, "q", NSEventModifierFlags::Command).ok_or(NoQuitItem)?;
    let action = item.action().ok_or(NoQuitItem)?;
    let target = item.target();
    // The menu sends it from AppKit's dispatch, never from inside a handler
    // of tao's: so does the main run loop, once this handler is over.
    let send = block2::RcBlock::new(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let sender: &objc2::runtime::AnyObject = &item;
        // SAFETY: the action, its target and its sender are the menu item's
        // own, as the menu sends them; this runs on the main thread.
        unsafe {
            NSApplication::sharedApplication(mtm).sendAction_to_from(
                action,
                target.as_deref(),
                Some(sender),
            );
        }
    });
    // SAFETY: the block runs on the main thread, whose run loop this is.
    unsafe { NSRunLoop::mainRunLoop().performBlock(&send) };
    Ok(())
}
