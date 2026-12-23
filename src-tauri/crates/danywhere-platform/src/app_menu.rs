//! DanyWhere: the items of the app's menu bar by their keys, on macOS.

use objc2::rc::Retained;
use objc2_app_kit::{NSEventModifierFlags, NSMenu, NSMenuItem};

/// The item on `key` with `modifiers` in `menu` or one of its submenus.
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
