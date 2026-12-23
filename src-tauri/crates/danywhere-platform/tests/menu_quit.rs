//! DanyWhere: the app menu's Quit sent by `menu_quit` ends a real event loop
//! of tao, the one Tauri runs, also when it is sent from inside one of its
//! handlers, as a task of Tauri's `run_on_main_thread` is run. A program of
//! its own without the test harness, since the event loop needs the main
//! thread; a watchdog fails it where the loop doesn't end.
//!
//! Before: `[NSApp terminate:]` from inside the handler waited for ever on
//! tao's lock, which the handler held (the update try-out's `terminate`, seen
//! on 2026-12-18 with `sample`).
//!
//! And every key of the menu bar's own items outlasts the opening of their
//! menu, which ⌘?, the key macOS has for its Help menu, doesn't.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    // tao's application first, as Tauri makes it: its class and delegate.
    let event_loop = tao::event_loop::EventLoopBuilder::<()>::with_user_event().build();
    macos::without_a_quit_item_nothing_is_sent();
    macos::the_menu_bar_s_keys_outlast_an_opened_menu();
    macos::the_quit_from_inside_a_handler_ends_the_loop(event_loop);
}

#[cfg(target_os = "macos")]
mod macos {
    use std::io::Write as _;
    use std::time::Duration;

    use danywhere_core::menu_bar::Own;
    use danywhere_platform::menu_quit::{quit_as_the_menu_does, NoQuitItem};
    use objc2::rc::Retained;
    use objc2::{msg_send, sel, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem};
    use objc2_foundation::{ns_string, NSString};
    use tao::event::{Event, StartCause};
    use tao::event_loop::{ControlFlow, EventLoop};

    /// Longer than any Quit takes without a lock in the way.
    const WATCHDOG: Duration = Duration::from_secs(30);

    fn main_thread() -> MainThreadMarker {
        MainThreadMarker::new().expect("runs on the main thread")
    }

    /// An app menu as Tauri's default one on macOS: the app's submenu, its
    /// Quit item on ⌘Q with the action `terminate:`.
    fn app_menu(mtm: MainThreadMarker, with_quit: bool) -> Retained<NSMenu> {
        let bar = NSMenu::new(mtm);
        let app_item = NSMenuItem::new(mtm);
        let submenu = NSMenu::new(mtm);
        let hide = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                ns_string!("Hide"),
                Some(sel!(hide:)),
                ns_string!("h"),
            )
        };
        submenu.addItem(&hide);
        if with_quit {
            let quit = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    ns_string!("Quit"),
                    Some(sel!(terminate:)),
                    ns_string!("q"),
                )
            };
            quit.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
            submenu.addItem(&quit);
        }
        app_item.setSubmenu(Some(&submenu));
        bar.addItem(&app_item);
        bar
    }

    pub fn without_a_quit_item_nothing_is_sent() {
        let mtm = main_thread();
        let app = NSApplication::sharedApplication(mtm);
        app.setMainMenu(Some(&app_menu(mtm, false)));
        assert_eq!(quit_as_the_menu_does(mtm), Err(NoQuitItem));
        app.setMainMenu(None);
        assert_eq!(quit_as_the_menu_does(mtm), Err(NoQuitItem));
        println!("test without_a_quit_item_nothing_is_sent ... ok");
    }

    /// What an item on `key`, as `Own::key` writes one, has left of it once
    /// AppKit did to its menu what it does right after `menuWillOpen:`: it
    /// takes the key of "Show Help menu" (symbolic hot key 98, ⇧⌘/) from
    /// each item there. A menu can't be opened without a screen.
    fn key_after_opening(mtm: MainThreadMarker, key: &str) -> String {
        let menu = NSMenu::new(mtm);
        let (modifiers, character) = key.rsplit_once('+').expect("a key with ⌘");
        let mut mask = NSEventModifierFlags::empty();
        for modifier in modifiers.split('+') {
            mask |= match modifier {
                "Cmd" => NSEventModifierFlags::Command,
                "Shift" => NSEventModifierFlags::Shift,
                other => panic!("{other} in {key}"),
            };
        }
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                ns_string!("Item"),
                None,
                &NSString::from_str(&character.to_lowercase()),
            )
        };
        item.setKeyEquivalentModifierMask(mask);
        menu.addItem(&item);
        let _: () = unsafe { msg_send![&*menu, suppressMenuCommandKeys: false] };
        item.keyEquivalent().to_string()
    }

    pub fn the_menu_bar_s_keys_outlast_an_opened_menu() {
        let mtm = main_thread();
        let known: bool = unsafe {
            msg_send![&*NSMenu::new(mtm), respondsToSelector: sel!(suppressMenuCommandKeys:)]
        };
        if !known {
            println!(
                "test the_menu_bar_s_keys_outlast_an_opened_menu ... not here: another AppKit"
            );
            return;
        }
        // The key macOS takes, unless the person gave "Show Help menu"
        // another one.
        println!(
            "⌘? after its menu was open: {:?}",
            key_after_opening(mtm, "Cmd+?")
        );
        for own in Own::ALL {
            if let Some(key) = own.key() {
                assert!(!key_after_opening(mtm, key).is_empty(), "{own:?}: {key}");
            }
        }
        println!("test the_menu_bar_s_keys_outlast_an_opened_menu ... ok");
    }

    pub fn the_quit_from_inside_a_handler_ends_the_loop(event_loop: EventLoop<()>) {
        let mtm = main_thread();
        NSApplication::sharedApplication(mtm).setMainMenu(Some(&app_menu(mtm, true)));
        let proxy = event_loop.create_proxy();
        std::thread::spawn(|| {
            std::thread::sleep(WATCHDOG);
            println!(
                "test the_quit_from_inside_a_handler_ends_the_loop ... FAILED: \
                 the event loop still runs {} s after the Quit",
                WATCHDOG.as_secs()
            );
            let _ = std::io::stdout().flush();
            // Not `exit`: its handlers may wait for the main thread's lock.
            unsafe { libc::_exit(1) };
        });
        let mut asked = false;
        event_loop.run(move |event, _, control_flow| {
            *control_flow = ControlFlow::Wait;
            match event {
                Event::NewEvents(StartCause::Init) => {
                    // As Tauri's `run_on_main_thread` from another thread.
                    proxy.send_event(()).expect("the loop runs");
                }
                Event::UserEvent(()) if !asked => {
                    asked = true;
                    quit_as_the_menu_does(main_thread()).expect("the menu has its Quit");
                }
                Event::LoopDestroyed => {
                    assert!(asked, "the loop ended before the Quit");
                    println!("test the_quit_from_inside_a_handler_ends_the_loop ... ok");
                    let _ = std::io::stdout().flush();
                }
                _ => {}
            }
        });
    }
}
