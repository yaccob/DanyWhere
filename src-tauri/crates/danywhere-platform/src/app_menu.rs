//! DanyWhere: the items of the app's menu bar by their keys, on macOS, and
//! what muda's items (Tauri's menus) can't say themselves ([`settle`]).
//! Nothing on the other systems, which have no menu bar.

#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSEventModifierFlags, NSMenu, NSMenuItem};

/// After the menu bar was put up, on the main thread:
///
/// - ⌘+ is on "+", whichever key types it. muda has a "+" for the number
///   pad's key only, and marks the item as one of that;
/// - the item on ⌘= doesn't show, and its key goes on working: it says what
///   the one on ⌘+ says, for the keyboards whose "+" needs Shift.
pub fn settle() {
    #[cfg(target_os = "macos")]
    if let Some(bar) = objc2::MainThreadMarker::new()
        .and_then(|mtm| objc2_app_kit::NSApplication::sharedApplication(mtm).mainMenu())
    {
        settle_in(&bar);
    }
}

/// [`settle`] in `bar`.
#[cfg(target_os = "macos")]
pub fn settle_in(bar: &NSMenu) {
    let command = NSEventModifierFlags::Command;
    if let Some(plus) = item_on(bar, "+", command | NSEventModifierFlags::NumericPad) {
        plus.setKeyEquivalentModifierMask(command);
    }
    if let Some(equals) = item_on(bar, "=", command) {
        equals.setHidden(true);
        equals.setAllowsKeyEquivalentWhenHidden(true);
    }
}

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
