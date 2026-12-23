//! DanyWhere: the items of the app's menu bar by their keys, on macOS: for
//! what Tauri's menus can't say.

#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSEventModifierFlags, NSMenu, NSMenuItem};

/// The item on `key` with `modifiers` in `menu` or one of its submenus.
#[cfg(target_os = "macos")]
pub(crate) fn item_on(
    menu: &NSMenu,
    key: &str,
    modifiers: NSEventModifierFlags,
) -> Option<Retained<NSMenuItem>> {
    for item in menu.itemArray() {
        let held =
            item.keyEquivalentModifierMask() & NSEventModifierFlags::DeviceIndependentFlagsMask;
        if item.keyEquivalent().to_string() == key && held == modifiers {
            return Some(item);
        }
        if let Some(found) = item
            .submenu()
            .and_then(|submenu| item_on(&submenu, key, modifiers))
        {
            return Some(found);
        }
    }
    None
}

/// Puts the item on ⇧⌘/ on ⌘?, the key of every app's help: Tauri knows keys
/// by their place on an English keyboard only, where "?" is Shift and "/",
/// while macOS finds the character wherever a keyboard has it (Shift and "ß"
/// in German). Whether there was one. On the main thread; elsewhere, and on
/// other systems, it does nothing.
#[cfg(target_os = "macos")]
pub fn help_on_question_mark() -> bool {
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return false;
    };
    let item = objc2_app_kit::NSApplication::sharedApplication(mtm)
        .mainMenu()
        .and_then(|menu| {
            item_on(
                &menu,
                "/",
                NSEventModifierFlags::Shift | NSEventModifierFlags::Command,
            )
        });
    let Some(item) = item else {
        return false;
    };
    item.setKeyEquivalent(objc2_foundation::ns_string!("?"));
    item.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
    true
}

#[cfg(not(target_os = "macos"))]
pub fn help_on_question_mark() -> bool {
    false
}
